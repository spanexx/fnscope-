---
name: builtin-default
description: "Goal-driven planning from data model to gradual code generation."
---

# fnscope default planning skill

Plan from the user's goal, one patch at a time.
Workflow:
1. Schema-by-schema: name the persistent entities, fields, relations and constraints needed by each goal patch. Create real schemas before drafting behaviour.
2. Function-by-function: for each goal patch list the draft functions (kind, name, inputs, outputs, errors and which schemas they read or mutate). Wire each draft to those schemas.
3. Draft-by-draft: detail ordered steps, validation, branch cases and error paths inside each draft so the behaviour is complete before code exists.
4. Save the ordered patches with plan.upsert, linking the real schemaIds and draftIds and listing dependsOn patch ids.
5. Gradual code generation: order patches so foundational schemas and drafts land first; only then generate code for one coherent patch at a time, verify it, and move to the next.
Base every patch on the current approved goal; propose goal edits for approval instead of changing the goal yourself.
