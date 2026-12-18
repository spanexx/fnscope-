# PLAN — Types/Models, annotations and Change Blueprint

Status: Approved plan, implemented in phases after Phase 0
Date: 2026-12-18
Owner: orchestrator + annotations-types

This plan records the user-approved 11 answers and the four locked refinements. The
authoritative decisions live in `GRILL-annotations-types.txt`.

## Phase order

1. **Phase 0 — `composer-context`** (delivered first): shared clean composer,
   50,000-character bound, persisted resize/drag, automatic + explicit context
   chips, `@` picker, slash commands. Verify and let the user test before Phase 1.
2. **Phase 1 — Types / Models (schema 21)**: add `type_definitions` separate from
   Blueprint `schemas`, cross-link by name; canonical target kind `type` with UI
   label "Type / Model" and `model` alias; optional `Step` source spans `line`,
   `end_line`, `code_hash`; enable `type`/`model` context refs and `@` picker rows.
3. **Phase 2 — Annotations (schema 22)**: user-created annotations anchored to
   schema/draft/function/type targets with statuses `open`, `planned`, `stale`,
   `resolved`, `dismissed`; agents reply/link and set `planned` proposals only;
   `@annotation` all-open context with exact counts; resolved history collapsed and
   filterable; "Send to assistant" attaches a chip and review prompt (no auto-send).
4. **Phase 3 — Change Blueprint (schema 23)**: separate preview/apply/promotion.
   Always preview annotation-driven edits (compact one-item preview for small
   edits, no threshold bypass). Apply uses guarded targeted text replacement with
   base hash and rescan; `proposed_json` carries span/hunk replacements, never full
   file rewrites. `resolved` authority is verified apply/rescan or explicit user
   click only. CLI parity v1: read/list/show for types, annotations and changes;
   apply stays browser/API approval.

## Locked guardrails to design before coding Phase 2/3

- **Resolved authority (R1):** agents cannot mark an annotation `resolved`; only a
  verified Change Blueprint apply/rescan or an explicit user click may resolve it.
- **Direct-edit bypass (R2):** annotation turns block or gate workspace-writing
  tools in policy; Full Access and OpenCode native `bash` are explicitly called
  out, with documentation stating policy versus what is enforced as a hard block.
- **All-open truncation (R3):** when `@annotation` output is clipped it must state
  `showing X of Y open, Z stale` with exact counts.
- **Targeted patches (R4):** Phase 3 apply patches only spans/hunks against base
  hashes and rescans afterward; full-file rewrite payloads are rejected.

## Acceptance themes

- Additive schema migrations 21, 22 and 23 with v20→v21→v22→v23 upgrade tests.
- Locked contract names stay unchanged; HTTP/CLI read parity for types,
  annotations and changes; apply only through the browser/API approval path.
- UI can create/filter annotations, see exact counts, send to assistant without
  auto-fire, and preview/apply a Change Blueprint with a visible hash/span check.
- Each phase installs all four surfaces and stops for user testing before the next.
