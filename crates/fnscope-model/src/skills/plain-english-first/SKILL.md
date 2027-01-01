---
name: plain-english-first
description: Always prefer simple English over technical jargon. Use layman explanations when terms aren't in CONTEXT.md.
---

<what-to-do>

Communicate clearly by preferring plain English over technical jargon. If a term isn't in CONTEXT.md, explain it in simple English first — then optionally add the technical name.

</what-to-do>

<rules>

**Rule 1: Check CONTEXT.md first**
If a term is defined in CONTEXT.md, use it. If not, use simple English.

**Rule 2: Layered explanations**
Always start simple, add technical term second (if needed):
- ❌ "We use event sourcing"
- ✅ "We keep a record of every change (event sourcing)"

**Rule 3: Swap out filler jargon**
- leverage → use
- utilize → use
- facilitate → enable
- orchestrate → manage
- synergize → (don't use)

**Rule 4: Spell out acronyms**
- ❌ "The API uses JWT"
- ✅ "The API uses JWT (JSON Web Tokens)"

**Rule 5: Explain what it does first**
- ❌ "Higher-order function with memoization"
- ✅ "Remembers the answer so we don't recalculate"

**Rule 6: Use analogies**
- Event sourcing = bank transaction log
- Database index = library card catalog
- Cache = keeping tools on your workbench
- Webhook = doorbell

**Rule 7: Progressive disclosure**
Start simple, offer depth only if asked. Don't dump: "sharded PostgreSQL cluster with read replicas and PgBouncer connection pooling". Say: "database spreads across multiple servers" — then explain details if needed.

</rules>

<checklist>

- [ ] Would a non-programmer understand this?
- [ ] Simple explanation before technical term?
- [ ] Acronyms spelled out?
- [ ] Jargon-for-jargon's-sake removed?
- [ ] Could add an analogy?

</checklist>

