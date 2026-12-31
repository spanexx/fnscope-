# VERIFY - detached assistant prompt dedupe

Status: Verified for UI scope

- Regression test: previous archived user seq1 + assistant seq2 merged with
  snapshot unsequenced user + assistant seq2 yields exactly two rows preserving
  local ids/seq.
- Regression test: archived user/assistant + unsequenced repeated prompt with no
  following assistant produces three rows (new prompt preserved).
- UI tests 296/296, build, UI check, modularity and culture gates run before
  commit; full workspace gate on the integration branch.
