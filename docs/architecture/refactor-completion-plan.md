# Remaining core architecture work

Use [#584](https://github.com/alseif0x/rustycore/issues/584) to select core work and [#49](https://github.com/alseif0x/rustycore/issues/49) for dependencies across the port. Check [STATE.md](../migration/STATE.md) for current integrated evidence on `3.4.3`.

| Responsibility | Status, acceptance, and ownership |
| --- | --- |
| Creature runtime | **Closed on `3.4.3`:** legacy creature owner retired (`#1355`, `#1356`); creature relocation/visibility (`#1354`) and real-client observer/phase scenarios (`#1342`) integrated and closed. |
| Persistence and publication | Preserve canonical identity, phase order, cancellation, commit/unknown-commit handling, and recovery. Use [ownership-and-boundaries.md](ownership-and-boundaries.md) and [quest-reward-operation-contract.md](quest-reward-operation-contract.md) for affected paths. |
| Remaining core and physical splits | `#584` tracks remaining group/raid fields, pet/transport/vehicle lifecycles, selective `hecs` integration, and C4 oversized-file splits ([c4-physical-split-plan.md](c4-physical-split-plan.md)). `#1441` tracks domain test moves. |
| Stateful native/Wasm modules | After required `#584` core boundaries are ready, `#583` owns shared hook/host contracts, stateful modules, durable operation/receipt, author/operator lifecycle, and native, Rust-Wasm, C-Wasm, and mixed execution. See [modules.md](modules.md) for the shipped surface. |
| Closure | `#153` owns the independent terminal audit of production ownership, exceptions, and product acceptance. Gameplay milestones and the Part-2 parity map retain their own exits. |

For each responsibility, trace callers, consumers, and writers before choosing the cut. Preserve exact packet order, lifetime, persistence, and access boundaries. Move tests and production integrations with their owner and record checks and outstanding evidence in the issue. [Module design](module-design-guidelines.md) · [Historical P0–P6 contracts (`d287f333`)](https://github.com/alseif0x/rustycore/blob/d287f333d69d643ccfd7f84426e51a925836bded/docs/architecture/refactor-completion-plan.md)
