# `tools/recut/` — Hero Kit Crate Splitter

Splits monolithic `crates/dotaoss_world` into:
- **`crates/dotaoss_sim/`** (`dotaoss_sim`): core ECS world, match/session machine, systems, items, neutrals, and per-hero `KitCalls` dispatch table (`src/game/systems/kit_calls/<hero>.rs`) with explicit argument-passed `World::new(&KITS)` (zero `OnceLock`, zero `unsafe`).
- **`crates/kits/dotaoss_kit01/` … `crates/kits/dotaoss_kit10/`** (`dotaoss_kit01` … `dotaoss_kit10`, workspace member `"crates/kits/*"`): 10 balanced alphabetical hero kit crates covering all 128 heroes and their companion modules via `#[dotaoss_derive::kit(...)]`.
- **`crates/dotaoss_world/`** (`dotaoss_world`): thin `#![forbid(unsafe_code)]` facade exporting `pub static KITS: dotaoss_sim::KitCalls`, `SIM_ID`, `SIM_FINGERPRINT`, re-exports of `dotaoss_sim::*`, benches, and `tests/coverage_determinism.rs`.

## Usage

Run on a clean checkout or scratch copy:

```bash
python3 tools/recut/recut.py /path/to/dotaoss-checkout --kits 10 --query 30
```

Optional follow-up scripts:
- `python3 tools/recut/move_tests.py /path/to/dotaoss-checkout` — moves `crates/dotaoss_sim/src/game/tests` to the `crates/dotaoss_world` facade behind `dotaoss_sim`'s `testing` feature.
- `python3 tools/recut/static_checks.py --before /path/before --after /path/after` — compares gate static scripts before and after the split.

## Invariants

- All 10 hero kit crates live nested under `crates/kits/dotaoss_kit01/` … `crates/kits/dotaoss_kit10/`.
- Zero `#![allow(warnings)]`, zero global `OnceLock` kit registry, and zero `unsafe` init hooks.
- Verifies all 128 heroes and all scenario hero modules (including single-file hero scenarios such as `earthshaker.rs`, `jakiro.rs`, and `wraith_king.rs`) are mapped with zero drops.
- Preserves bit-identical world, view, and event fingerprints (`=`).
