# IMPL — contextual assistant mentions (prototype)

## UI

- `ui/src/assistant/askContext.tsx` adds `AssistantActionsProvider` and `useAssistantActions`.
  `mention(id, label, detail)` is exposed to deep panels.
- `AssistantPanel` becomes a right-side dock with explicit `open`/`onClose`; it keeps a list of
  `AssistantMention` chips, focuses the composer on mention, and adds the focus note to the sent
  question. Sent user turns retain their chips.
- `AppShell` adds the `ws-assistant-dock` side slot.
- `App` owns `assistantOpen`, the current mention, and mutual exclusion with the invoke drawer.
- `TopBar` gets an Assistant toggle; the function header gets a compact sparkle-only Ask action.
- `Panels` and `StepList` add hover/focus-only mention buttons for inputs, callers and steps.
- `input.css` styles the dock and hides it when closed.

## Decisions

- **Mention, not prompt.** The user writes the question; chips carry the object.
- **Closed by default.** The canvas owns the screen until the assistant is requested.
- **One right panel.** Assistant and Invoke never compete for width.
- **Hover-only affordances.** The default reading surface stays quiet.
- **Client-side focus note.** No server contract change in this prototype.

## Scope

Merged to `main` and released in `0.8.0`. The next phase adds on-demand graph tools.
