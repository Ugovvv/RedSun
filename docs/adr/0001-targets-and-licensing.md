# ADR 0001: targets and licensing

Status: accepted, 2026-12-01

## Decision

The primary targets are x86-64 Windows 10+ and x86-64 Linux (Fedora is a development target). Code must avoid pointer-size assumptions and platform-dependent on-disk formats. ARM64 remains a portability goal, not a release target. A 32-bit player-only distribution (RedSun Lite) is deferred until Phase 3 measurements.

The repository is dual-licensed MIT OR Apache-2.0. The core must not take GPL-only dependencies. Every new external dependency needs an ADR documenting purpose, license, performance, portability, and alternatives.

## Consequences

Windows 7/8, macOS, and x86 are not claimed as supported. The build must remain portable enough to assess them later. Cross-compilation is evidence that code compiles, not evidence of runtime compatibility.
