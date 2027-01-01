# VERIFY - anchor answered questions in their asking turn

Status: Verified for UI scope; Rust check/test by orchestrator

- UI tests 296/296 assert event parser, projection, timeline routing, muted
  rendering and absence of the global bottom block.
- `cargo check -p fnscope-server --tests` verifies server event helper compiles.
- Store/server event integration verified by targeted tests and full workspace
  gate on the integration branch.
