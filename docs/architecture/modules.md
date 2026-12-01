# Module architecture

Dependencies point downward only. A crate may not depend on a product/UI crate to implement engine behavior.

```text
Studio / Agent API / Package CLI / Player
                 |
       operation registry + queries
                 |
   project model + resources + ECS + scheduler
                 |
 renderer / audio / physics / network / asset pipeline
                 |
      platform abstraction and backend adapters
```

Initial crates:

- `redsun-core`: IDs, revisions, project state, operations, validation, deterministic primitives.
- `redsun-cli`: headless automation boundary. It may depend on `redsun-core`; `redsun-core` never depends on it.

Planned crates are created only when their boundary is implementable and testable: `redsun-project`, `redsun-ecs`, `redsun-assets`, `redsun-ops`, `redsun-platform`, `redsun-gfx`, then product crates.

Invariants:

- Persistent references use stable IDs, never memory addresses or filenames.
- Observable collections use a specified deterministic order.
- An operation either changes all targeted state or leaves it unchanged.
- Every mutating operation has a tested inverse before it becomes public. Undo restores semantic content; revisions remain monotonic so stale writes cannot become valid again.
- `unsafe` is forbidden in the workspace until a measured need and an invariant-focused review justify it.
