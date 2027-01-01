# Plain English Quick Reference

## Jargon Swap-Out Table

| ❌ Jargon | ✅ Plain English |
|-----------|-----------------|
| leverage | use, apply |
| utilize | use |
| facilitate | enable, help |
| orchestrate | manage, coordinate, arrange |
| normalize | standardize, make consistent |
| synergize | (don't use) |
| decouple | separate, make independent |
| abstract | hide details, simplify interface |
| serialize | convert to text/bytes |
| deserialize | convert back to objects |
| instantiate | create |
| invoke | call |
| traverse | walk through, go over |
| iterate | go through, repeat for each |
| asynchronous | happens in the background / not waiting |
| synchronous | waits for result |
| concurrency | doing multiple things at once |
| parallel | running at the same time |
| atomic | all-or-nothing (either fully done or not at all) |
| idempotent | safe to repeat; same result each time |
| immutable | can't be changed |
| mutable | can be changed |
| ephemeral | temporary, goes away |
| persistent | stays around |
| latency | how long it takes to respond |
| throughput | how much you can do per second |
| payload | the actual data being sent |
| schema | structure, shape, blueprint |
| refactor | reorganize code (same behavior) |
| regression | something that used to work now breaks |
| brittle | breaks easily |
| resilient | handles problems well |
| graceful degradation | keeps working, just slower |
| circuit breaker | stop trying if something is broken |
| retry logic | try again if it fails |
| exponential backoff | wait longer each retry attempt |
| jitter | add randomness to timing |
| cache hit | found what you needed |
| cache miss | had to get it the slow way |
| hot path | the code that runs most often |
| cold start | first time something starts up (slow) |
| warm up | prepare for real load |

## Common Technical Explanations (Layman Version)

**Event Sourcing**
- "Record every change that happens (like a bank transaction log)"

**Microservices**
- "Split the system into small programs that talk to each other"

**API**
- "A way for programs to ask each other for information"

**Webhook**
- "A program calls you back when something happens"

**Caching**
- "Remember the answer so you don't have to recalculate it"

**Database Index**
- "A shortcut to find data faster (like a book's table of contents)"

**Load Balancing**
- "Spread the work across multiple servers so none of them get overwhelmed"

**Message Queue**
- "A mailbox where programs leave work for other programs to do"

**Pub/Sub**
- "A bulletin board where programs broadcast announcements, and others listen"

**Rate Limiting**
- "Only allow so many requests per second to prevent overload"

**Idempotency Key**
- "A unique ID so if you accidentally send the same request twice, we only process it once"

**Pagination**
- "Break results into pages so you don't get a million results at once"

**Snapshot**
- "A photo of what everything looked like at one moment in time"

**Transaction**
- "A group of operations that either all succeed or all fail together"

**Rollback**
- "Undo the changes and go back to how things were before"

**Deployment**
- "Move the code to the server where customers use it"

**Blue-Green Deployment**
- "Run both the old and new version, then switch everyone to the new one"

**Canary Deployment**
- "Send the new code to a small group first, then more people later"

## Checklist Before Hitting Send

- [ ] No jargon-for-jargon's sake?
- [ ] Layman explanation before technical term?
- [ ] Acronyms spelled out?
- [ ] Real-world analogy when possible?
- [ ] Short sentences?
- [ ] A smart non-programmer could understand this?
