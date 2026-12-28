use super::*;

impl assistant::AssistantBackend for GatedAssistant {
    fn answer(
        &self,
        _system: &str,
        _history: &[assistant::AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        let call = {
            let mut calls = self.calls.lock().expect("call count");
            let current = *calls;
            *calls += 1;
            current
        };
        if call == 0 {
            let (entered, entered_ready) = &*self.entered;
            *entered.lock().expect("entered flag") = true;
            entered_ready.notify_all();
            let (release, released) = &*self.release;
            let mut done = release.lock().expect("release flag");
            while !*done {
                done = released.wait(done).expect("release wait");
            }
            return Ok("Initial partial output.".to_owned());
        }
        Ok("Steered answer.".to_owned())
    }
}

/// Deterministic backend returning queued replies and recording every prompt.
pub(super) struct ScriptedAssistant {
    pub(super) replies:
        std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<Result<String, String>>>>,
    pub(super) calls: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
}

impl ScriptedAssistant {
    pub(super) fn new(
        replies: Vec<Result<String, String>>,
    ) -> (
        Self,
        std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<Result<String, String>>>>,
        std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
    ) {
        let replies = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from(
            replies,
        )));
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        (
            Self {
                replies: std::sync::Arc::clone(&replies),
                calls: std::sync::Arc::clone(&calls),
            },
            replies,
            calls,
        )
    }
}

impl assistant::AssistantBackend for ScriptedAssistant {
    fn answer(
        &self,
        system: &str,
        _history: &[assistant::AssistantMessage],
        prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        self.calls
            .lock()
            .expect("call log")
            .push((system.to_owned(), prompt.to_owned()));
        self.replies
            .lock()
            .expect("reply queue")
            .pop_front()
            .unwrap_or_else(|| Err("no scripted reply left".to_owned()))
    }
}

/// Returns main answers immediately and parks watcher wakes until released.
pub(super) struct BlockingWatcherAssistant {
    pub(super) watcher_started: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub(super) release: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
}

impl assistant::AssistantBackend for BlockingWatcherAssistant {
    fn answer(
        &self,
        system: &str,
        _history: &[assistant::AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        if system.contains("Watch supervisor role") {
            self.watcher_started
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let (lock, ready) = &*self.release;
            let mut released = lock.lock().expect("release flag");
            while !*released {
                released = ready.wait(released).expect("release wait");
            }
            return Ok(
                "{\"verdict\":\"complete\",\"rationale\":\"done\",\"findings\":[]}".to_owned(),
            );
        }
        Ok("Main answer done.".to_owned())
    }
}

/// Answers by role/prompt so detached watcher wakes can overlap queued turns.
pub(super) struct QueueFifoAssistant {
    pub(super) calls: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
}

impl assistant::AssistantBackend for QueueFifoAssistant {
    fn answer(
        &self,
        system: &str,
        _history: &[assistant::AssistantMessage],
        prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        self.calls
            .lock()
            .expect("call log")
            .push((system.to_owned(), prompt.to_owned()));
        if system.contains("Watch supervisor role") {
            let rationale = if system.contains("Watcher wat_a") {
                "done A"
            } else {
                "done B"
            };
            return Ok(format!(
                "{{\"verdict\":\"complete\",\"rationale\":\"{rationale}\",\"findings\":[]}}"
            ));
        }
        if prompt.contains("Keep A going") {
            Ok("A continued.".to_owned())
        } else if prompt.contains("Keep B going") {
            Ok("B continued.".to_owned())
        } else {
            Ok("Mock assistant reply.".to_owned())
        }
    }
}

/// Releases a parked watcher backend even when a test assertion panics.
pub(super) struct WatcherReleaseGuard {
    pub(super) release: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
}

impl WatcherReleaseGuard {
    pub(super) fn release(&self) {
        let (lock, ready) = &*self.release;
        *lock.lock().expect("release flag") = true;
        ready.notify_all();
    }
}

impl Drop for WatcherReleaseGuard {
    fn drop(&mut self) {
        self.release();
    }
}

/// Backend that first attempts a mutation tool, then returns a final verdict.
pub(super) struct ToolAttemptAssistant {
    pub(super) step: std::sync::atomic::AtomicUsize,
    pub(super) advertised: std::sync::Mutex<Vec<String>>,
}

impl ToolAttemptAssistant {
    pub(super) fn reply(&self, tools: &[Value]) -> assistant::BackendReply {
        let rendered = serde_json::to_string(tools).unwrap_or_default();
        self.advertised
            .lock()
            .expect("advertised log")
            .push(rendered);
        if self.step.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            assistant::BackendReply::ToolCalls {
                reasoning: None,
                text: "Trying to edit.".to_owned(),
                calls: vec![assistant::NativeToolCall {
                    id: "call-write".to_owned(),
                    name: "workspace.write_file".to_owned(),
                    arguments: json!({
                        "path": "watcher-should-not-write.txt",
                        "content": "mutated",
                    }),
                }],
            }
        } else {
            assistant::BackendReply::Text {
                text: "{\"verdict\":\"complete\",\"rationale\":\"nothing to do\",\
                           \"findings\":[]}"
                    .to_owned(),
                reasoning: None,
            }
        }
    }
}

impl assistant::AssistantBackend for ToolAttemptAssistant {
    fn answer(
        &self,
        _system: &str,
        _history: &[assistant::AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        Err("native tool path expected".to_owned())
    }

    fn answer_with_tools_with_images(
        &self,
        _system: &str,
        _history: &[assistant::AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
        tools: &[Value],
        _images: &[String],
    ) -> Result<assistant::BackendReply, String> {
        Ok(self.reply(tools))
    }

    fn answer_with_tools_streaming_with_images(
        &self,
        _system: &str,
        _history: &[assistant::AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
        tools: &[Value],
        _images: &[String],
        _on_delta: &mut dyn FnMut(&str),
    ) -> Result<assistant::BackendReply, String> {
        Ok(self.reply(tools))
    }
}

/// Builds one stored watcher profile for the watcher integration tests.
pub(super) fn watcher_profile(
    id: &str,
    engine_id: &str,
    mode: &str,
    max_consecutive_turns: i64,
) -> fnscope_store::WatcherProfile {
    fnscope_store::WatcherProfile {
        id: id.to_owned(),
        name: format!("Watcher {id}"),
        enabled: true,
        engine_id: engine_id.to_owned(),
        model: None,
        thinking: None,
        instructions: "Keep the goal on track.".to_owned(),
        allowed_tools_json: "[]".to_owned(),
        mode: mode.to_owned(),
        countdown_seconds: 20,
        presence_aware: true,
        max_consecutive_turns,
        session_policy: "persistent".to_owned(),
        created_at: String::new(),
        updated_at: String::new(),
    }
}

/// Stores a watcher profile and enables it for one project scope.
pub(super) fn seed_watcher(
    state: &Arc<AppState>,
    project_scope: &str,
    profile: &fnscope_store::WatcherProfile,
) {
    let store = state.registry.store().expect("store");
    store
        .create_watcher_profile(profile)
        .expect("create watcher");
    store
        .set_watcher_scope_enabled(project_scope, &profile.id, true)
        .expect("enable watcher");
}

pub(super) async fn wait_for_queued_turns(
    state: &AppState,
    project_key: &str,
    owner_key: &str,
    count: usize,
) {
    for _ in 0..300 {
        if state.turns.status(project_key, owner_key).queued.len() >= count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {count} queued turn(s)");
}

/// Reads the JSON body for a GET request.
pub(super) async fn get_json(app: Router, uri: &str) -> (StatusCode, Value) {
    let response = call(
        app,
        Request::builder()
            .uri(uri)
            .body(Body::empty())
            .expect("valid GET request"),
    )
    .await;
    let status = response.status();
    (status, body_json(response).await)
}
