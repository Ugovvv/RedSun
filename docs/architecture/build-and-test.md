# Build and test plan

## Local gates

Run these before a change is considered verified:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Platform matrix

| Platform | CI evidence | Release evidence |
| --- | --- | --- |
| Linux x86-64 | Build, lint, unit tests on Ubuntu; Fedora developer smoke test | Execution on supported Fedora version |
| Windows x86-64 | Build, lint, unit tests on Windows runner | Execution on a real supported Windows 10+ machine |
| x86 / ARM64 | Compile-only investigation when scheduled | Explicit hardware test before any support claim |

Wine is allowed for a smoke experiment only. It is never proof that Windows graphics or networking work.

## Test layers

Unit and property-style invariant tests protect IDs, operations, serialization, and deterministic simulation. Integration tests will apply valid, conflicting, and hostile package fixtures. Renderer tests will compare captured images with tolerances. Network and driver claims require a dated physical-machine test record.
