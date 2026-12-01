# Initial budgets and measurement plan

These are guardrails, not measured claims. They become enforced budgets only after reference-machine measurements are committed with hardware and build metadata.

| Area | Initial Phase 1 guardrail | Status / measurement needed |
| --- | ---: | --- |
| Empty headless process RSS | 64 MiB ceiling | unmeasured; record Linux and Windows debug/release values |
| Core operation apply | under 1 ms for a 1,000-entity synthetic state | unmeasured; add benchmark after persistent loading |
| Deterministic tick | 16.67 ms at 60 Hz; simulation gets a bounded fraction | design target; needs reference scene |
| Baseline distribution | under 250 MiB before factory games and toolchains | provisional; measure after renderer/asset runtime |
| Portable 32 GB bundle | all selected content must fit with 15% free space | future Phase 8 content budget |

Reference hardware candidate: Intel i7-7500U, Intel HD 620, 8 GiB RAM. Its OS, driver version, storage type, and actual availability must be recorded before it becomes the baseline. School machines are an open compatibility-validation item, not a design blocker.
