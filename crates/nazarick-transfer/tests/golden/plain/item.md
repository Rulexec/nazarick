---
format: nazarick-full
format_version: 1
id: 42
kind: task
slug: workforce-filter
title: Workforce filter
status: Implementation
project: demo_web_app
tags: [infra, search]
version: 7
source: null
fields:
  estimate: 3
  priority: High
created_at: 2026-11-26T10:00:00Z
updated_at: 2026-11-26T11:30:00Z
default_origin: human
relations:
  - to: 43
    type: has-plan
  - to: 57
    type: see-also
---

# Workforce filter
<!-- nz:a1b2c3d4 -->

The filter keeps the rows of the active teams.
<!-- nz:e5f6g7h8 -->

- read the spec
<!-- nz:h9i0j1k2 -->
- write the tests
<!-- nz:i0j1k2l3 -->
- check the nested item
<!-- nz:j1k2l3m4 -->
- [ ] run the export
<!-- nz:k2l3m4n5 -->
<!-- nz {"block": "k2l3m4n5", "gate": "export"} -->

| team | count |
| --- | --- |
| core | 3 |
| web | 2 |
<!-- nz-rows: ["m3n4o5p6","n4o5p6q7","o5p6q7r8"] -->

```rust
fn main() {}
```
<!-- nz:p6q7r8s9 -->

> Quoted paragraph.
<!-- nz:q7r8s9t0 -->

$$
x = y
$$
<!-- nz:r8s9t0u1 -->

<div>
Text.
</div>
<!-- nz:s9t0u1v2 -->

---
<!-- nz:t0u1v2w3 -->

Draft: the second approach.
<!-- nz:u1v2w3x4 -->
<!-- nz {"gate": "g1"} -->

The agent wrote this paragraph.
<!-- nz:v2w3x4y5 -->
<!-- nz {"origin": {"agent": "code", "workspace": "ws-one", "branch": "feature/x"}} -->

The import wrote this paragraph.
<!-- nz:w3x4y5z6 -->
<!-- nz {"origin": {"import": "work"}} -->

This paragraph has other times.
<!-- nz:x4y5z6a7 -->
<!-- nz {"created_at": "2026-11-26T10:30:00Z", "updated_at": "2026-11-26T11:00:00Z"} -->
<!-- nz-relations -->
## Relations

- has-plan → [Workforce plan](../plan/43-workforce-plan.md)
- parent-task ← [Do  the  work](../task/do%20the%20work.md)
- see-also → #57 doc: Infra overview
- blocks ← #60 ticket: Fix the login (deleted)
