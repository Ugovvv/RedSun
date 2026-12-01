# ADR 0006: asset content verification

Status: accepted, 2026-12-01

## Decision

When a project is loaded for validation, read every asset referenced by a scene and verify its bytes against the scene's required `sha256:<lowercase-hex>` digest. Use the RustCrypto `sha2` crate for SHA-256.

## Rationale

Project files must be inspectable, portable, and safe for offline use. A recorded hash is only useful if the loader checks it before tools rely on the asset. Verification catches a changed, missing, or incorrectly copied asset before later stages such as import or rendering produce misleading results.

## Dependency record

| Item | Detail |
| --- | --- |
| Purpose | Standard SHA-256 digest calculation for referenced asset bytes |
| License | MIT OR Apache-2.0, compatible with the project |
| Performance | Initial implementation reads each referenced asset once during validation; streaming and cache measurements are deferred until real asset budgets exist |
| Portability | Pure Rust, compatible with the Windows and Linux targets |
| Alternatives | Calling external checksum programs was rejected because validation must be self-contained; a handwritten SHA-256 implementation was rejected for security and maintenance risk |

Versions are pinned in `Cargo.lock` and updated through review and tests.
