use fnscope_agent::CancelToken;
use fnscope_store::{Store, TurnRecord};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::oneshot;

use super::core::*;
use super::helpers::*;
use super::lease::TurnLease;

impl Drop for TurnLease {
    fn drop(&mut self) {
        let (status, error) = self
            .outcome
            .lock()
            .ok()
            .and_then(|outcome| outcome.clone())
            .unwrap_or_else(|| ("interrupted".to_owned(), None));
        if let Ok(bound) = self.bound_scope.lock() {
            if let Some((session_id, scope_id)) = bound.as_ref() {
                crate::agent::stream::unbind_scope_turn(session_id, scope_id);
            }
        }
        self.controller
            .release(&self.info, &status, error.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[tokio::test]
    async fn turn_info_exposes_owner_policy_and_subagent_owner_kind() {
        let controller = Arc::new(TurnController::new(None));
        let human = controller
            .acquire_queued("/project", "main", None, OwnerKind::Human)
            .await
            .expect("human");
        assert_eq!(human.info().queue_policy, "preempt_watchers");
        assert_eq!(human.info().interrupt_policy, "human_priority");
        let worker = controller
            .acquire_queued(
                "/project",
                "subagent:child-1",
                Some("subagent:child-1"),
                OwnerKind::Subagent,
            )
            .await
            .expect("subagent");
        assert_eq!(worker.info().owner_kind, "subagent");
        assert_eq!(worker.info().queue_policy, "queue");
        assert_eq!(worker.info().interrupt_policy, "parent_cancel");
        worker.finish("completed", None);
        drop(worker);
        human.finish("completed", None);
        drop(human);
    }

    #[tokio::test]
    async fn one_active_turn_per_conversation_and_fifo_queue() {
        let controller = Arc::new(TurnController::new(None));
        let first = controller
            .acquire_queued("/project", "main", Some("watcher:a"), OwnerKind::Watcher)
            .await
            .expect("first turn");
        assert_eq!(first.info().status, "running");
        let controller_clone = Arc::clone(&controller);
        let queued_a = tokio::spawn({
            let controller = Arc::clone(&controller_clone);
            async move {
                controller
                    .acquire_queued("/project", "main", Some("watcher:b"), OwnerKind::Watcher)
                    .await
            }
        });
        tokio::task::yield_now().await;
        let queue_second = {
            let controller = Arc::clone(&controller_clone);
            async move {
                controller
                    .acquire_queued("/project", "main", Some("watcher:c"), OwnerKind::Watcher)
                    .await
            }
        };
        let queued_c = tokio::spawn(queue_second);
        tokio::task::yield_now().await;
        let status = controller.status("/project", "main");
        assert_eq!(
            status
                .active_turn
                .as_ref()
                .map(|turn| turn.origin.as_deref()),
            Some(Some("watcher:a"))
        );
        assert_eq!(status.queued.len(), 2);

        first.finish("completed", None);
        drop(first);
        let second = queued_a.await.expect("join").expect("second turn");
        assert_eq!(second.origin(), Some("watcher:b"));
        second.finish("completed", None);
        drop(second);
        let third = queued_c.await.expect("join").expect("third turn");
        assert_eq!(third.origin(), Some("watcher:c"));
        third.finish("completed", None);
        drop(third);
        assert!(controller.status("/project", "main").active_turn.is_none());
    }

    #[tokio::test]
    async fn human_preempts_watcher_and_rejects_human_human() {
        let controller = Arc::new(TurnController::new(None));
        let watcher = controller
            .acquire_queued("/project", "main", Some("watcher:a"), OwnerKind::Watcher)
            .await
            .expect("watcher turn");
        let controller_clone = Arc::clone(&controller);
        let queued = tokio::spawn({
            let controller = Arc::clone(&controller_clone);
            async move {
                controller
                    .acquire_queued("/project", "main", Some("watcher:b"), OwnerKind::Watcher)
                    .await
            }
        });
        tokio::task::yield_now().await;
        let displaced = controller.preempt_watchers("/project", "main");
        assert_eq!(displaced, vec!["a".to_owned(), "b".to_owned()]);
        assert!(watcher.cancel_token().is_cancelled());
        match queued.await.expect("join") {
            Err(TurnCancelReason::Human) => {}
            _ => panic!("queued watcher should be cancelled by the human takeover"),
        }
        let controller_clone = Arc::clone(&controller);
        let human_wait = tokio::spawn({
            let controller = Arc::clone(&controller_clone);
            async move { controller.start_human("/project", "main", None).await }
        });
        tokio::task::yield_now().await;
        assert!(
            !human_wait.is_finished(),
            "human waits for cancelled watcher lease"
        );
        watcher.finish("interrupted", None);
        drop(watcher);
        let human = human_wait.await.expect("join").expect("human turn");
        let busy = controller
            .start_human("/project", "main", None)
            .await
            .err()
            .expect("second human is busy");
        assert_eq!(busy.active.id, human.id());
        human.finish("completed", None);
        drop(human);
    }

    #[tokio::test]
    async fn independent_conversations_and_turn_cancel() {
        let controller = Arc::new(TurnController::new(None));
        let watcher_a = controller
            .acquire_queued(
                "/project",
                "watcher:a",
                Some("watcher:a"),
                OwnerKind::Watcher,
            )
            .await
            .expect("watcher a");
        let watcher_b = controller
            .acquire_queued(
                "/project",
                "watcher:b",
                Some("watcher:b"),
                OwnerKind::Watcher,
            )
            .await
            .expect("watcher b");
        assert_ne!(watcher_a.id(), watcher_b.id());
        assert!(controller.cancel_turn(watcher_a.id()));
        assert!(watcher_a.cancel_token().is_cancelled());
        assert!(!watcher_b.cancel_token().is_cancelled());
        assert!(!controller.cancel_turn("trn_missing"));
        watcher_a.finish("interrupted", None);
        watcher_b.finish("completed", None);
        drop(watcher_a);
        drop(watcher_b);
    }

    #[tokio::test]
    async fn queued_turn_can_be_cancelled_before_it_starts() {
        let controller = Arc::new(TurnController::new(None));
        let active = controller
            .acquire_queued("/project", "main", None, OwnerKind::Human)
            .await
            .expect("active");
        let controller_clone = Arc::clone(&controller);
        let queued = tokio::spawn({
            let controller = Arc::clone(&controller_clone);
            async move {
                controller
                    .acquire_queued("/project", "main", Some("watcher:a"), OwnerKind::Watcher)
                    .await
            }
        });
        tokio::task::yield_now().await;
        let status = controller.status("/project", "main");
        let queued_id = status.queued[0].id.clone();
        assert!(controller.cancel_turn(&queued_id));
        match queued.await.expect("join") {
            Err(TurnCancelReason::User) => {}
            _ => panic!("queued turn should be cancelled by the user cancel route"),
        }
        active.finish("completed", None);
        drop(active);
        assert!(controller.status("/project", "main").active_turn.is_none());
    }
}
