# ADR 0005: typed JSON serialization

Status: accepted, 2026-12-01

## Decision

Use `serde` with derive support and `serde_json` for RedSun v1 JSON scene documents and later package documents. The core controls its public data structures and performs semantic validation after syntax decoding; deserialization alone never grants validity.

## Rationale

The format contract already specifies JSON. `serde_json` has mature typed decoding and supports writing to byte buffers and streams, avoiding a custom JSON parser whose correctness and security would consume project time. `serde` avoids hand-written mapping boilerplate while keeping the public wire format under RedSun control.

## Dependency record

| Item | Detail |
| --- | --- |
| Purpose | Typed JSON encoding/decoding for structured persistent data |
| License | MIT OR Apache-2.0, compatible with the project |
| Performance | Allocation is proportional to decoded documents; measure large-scene loading before setting production budgets |
| Portability | Pure Rust; supports the Windows and Linux targets |
| Alternatives | Custom parser rejected for risk/cost; RON rejected because JSON is the public interoperability contract |

Versions remain pinned by `Cargo.lock` and are updated through review and tests.
