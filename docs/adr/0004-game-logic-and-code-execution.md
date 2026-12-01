# ADR 0004: game logic and executable content

Status: accepted, 2026-12-01

## Decision

Data-driven rules, behavior graphs, and state machines are the normal game-logic path. Precompiled WebAssembly modules are an optional path for advanced game logic. Packages never execute arbitrary native code and a player never requires a compiler.

WASM hosts must expose an explicit capability list and enforce memory and execution budgets. Physics, rendering, audio mixing, animation evaluation, and high-volume simulation stay native engine systems.

## Consequences

The WASM runtime is deferred until the operation and package systems exist. Selecting an implementation requires an ADR covering 32-bit availability, interpreter/JIT behavior, sandboxing, size, and benchmarks.
