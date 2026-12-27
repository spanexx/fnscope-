# Assistant message queueing and steering

Status: Implemented as part of `docs/features/session-runtime/` (see its GRILL,
PRD-TRD and IMPL). This file remains the original deferred placeholder.

## Purpose

Keep this as a standalone feature pack for letting the human queue messages while
an assistant turn is running and steer the assistant from those queued messages.
The turn controller provides server-owned turns and watcher auto-continue queueing,
but human messages still wait for the active turn to finish: the composer blocks
while busy and an overlapping human request returns `409 Conflict`.

## Scope to grill and lock

- Human message queueing while a conversation has an active turn, with FIFO
  delivery and clear visibility of queued state.
- UI visuals for the composer, transcript and queue: queued badges/cards, remove
  or reorder if desired, and the transition from queued to sent/running.
- Steering semantics: whether a queued message can interrupt/steer the active turn
  or simply waits for it to finish, and how the server decides between them.
- Stop/cancel behaviour: whether stopping the active turn preserves, clears or
  promotes queued messages.
- Durability and ownership: server-owned turn queue rows versus an ephemeral UI
  queue, including restart and multi-window behaviour.
- Interaction with watcher auto-continue queueing, human preemption, turn IDs,
  SSE turn correlation and the existing legacy cancel route.

## Entry criteria

Run the feature grill before implementation. No code or locked decisions exist
yet; this folder is only the feature placeholder so it does not remain coupled
to the turn-controller work.
