# The Rust port: layout, build, tests, the effect gate

This describes the Rust port as it is now. It is **not finished and is not a drop-in replacement** for the upstream C++ core.
The C++ sources and the differential harness that compared against them were removed; they are in git history (the commit
before the one that removed `oracle/`). `RUST_PORT_PLAN.md` is the original plan, `PORT_STATUS.md` the slice-by-slice record
(what was ported and what had been compared with the C++ core), `docs/VERIFICATION.md` the memory-safety and benchmark runs
(measured against the C++ build at the time). Where this file and `PORT_STATUS.md` disagree, `PORT_STATUS.md` wins.

## Workspace layout

| Path | What it is |
|---|---|
| `crates/ocgcore` | The Rust core: `api.rs` (the `Duel` type, builder, queries, the native-function context), `processor/` (the state machine: turns, phases, summons, battle, chains), `effects.rs` / `effect_logic.rs` / `chain.rs` (effect registration, availability, chains, the support gate), `field.rs` / `zones.rs` / `card.rs` (state), `message/` and `wire.rs` (message framing), `rng.rs` (xoshiro256**), `script/` (Lua bridge over the bundled Lua 5.4: `lua/` is the only module with `unsafe`; `card.rs`, `duel.rs`, `effect.rs`, `group.rs`, `debug.rs` are the script libraries; `names.rs` lists every upstream script function). |
| `crates/ocg-harness` | Test support. `src/corpus.rs` loads the card corpus; `src/rust_core.rs` hosts the Rust duel over it; `src/driver.rs` and `src/prompt.rs` are the seeded responder and the prompt decoder; `src/bin/` holds `duelbench`; `tests/` holds `lua_constants` and the `real_cards_probe` probe. |
| `crates/ocgcore-wasm` | The wasm shim. |
| `lua/` | The Lua submodule (`lua/src`, pinned) and `luaconf-customize.h`; `crates/ocgcore/build.rs` compiles it as C. |
| `tools/` | `fetch_corpus.sh` (pinned card scripts and card database into `corpus/`), `gen_*.py` (generated constants and `docs/upstream-map.md`). |
| `corpus/` | Not tracked. `tools/fetch_corpus.sh` fills it (ProjectIgnis CardScripts and BabelCDB at pinned commits). |

## Building and testing

```
git submodule update --init lua/src      # Lua 5.4.8
bash tools/fetch_corpus.sh               # corpus/CardScripts and corpus/BabelCDB
cargo build --release --workspace
cargo test --release --workspace
```

On NixOS get missing tools with `nix-shell -p <package> --run "<cmd>"`.

`crates/ocgcore` has the unit tests. In `crates/ocg-harness/tests`, `lua_constants` checks the constants visible to Lua and
`real_cards_probe` (ignored) runs real card scripts through the Rust core. `duelbench` is the benchmark/soak driver
(`cargo run --release -p ocg-harness --bin duelbench`).

## The effect-support gate

The Rust processor does not model every shape an effect can take. At the start of every `Duel::process` call each registered effect
passes through `effect_is_supported` (`crates/ocgcore/src/chain.rs`). An effect the gate does not admit makes `process` **panic** with
`an effect (type .., code ..) uses features the effect-aware processor does not port yet (...)`. The panic is deliberate: a duel
that uses such an effect stops instead of silently diverging from the C++ core. Several unported paths inside admitted features also
`assert!` or return a script error (for example `xyz material effects are not ported yet`). Effects registered *while* a duel is
running are not seen by the start-of-`process` check; their consumers have to refuse by themselves, so silent divergences may remain.

`PORT_STATUS.md` lists the shapes that were still refused when it was last updated (the set-procedure machinery, Xyz-material
effects in the trigger path, `EFFECT_TYPE_GRANT`, several effect codes, Trap Monster details). The live answer is
`effect_is_supported` itself. Script functions that are stubs are **not** a panic: they record the call in
`Duel::unported_calls()` and return nothing, so a script that depends on one behaves differently from C++.

## Known non-reproducible divergences from upstream

- **Pointer-ordered containers.** The C++ core orders some containers by pointer, so the order of `MSG_CARD_HINT` frames for two
  effects reacting to one event can vary between runs there. The Rust core uses a deterministic order.
- **Out-of-bounds reads in C++.** Outside `process`, `core.reason_player` is `PLAYER_NONE` (2) and functions such as
  `Card.IsSummonable`/`IsMSetable` index two-player arrays with it (undefined behaviour in C++); the Rust core answers `false`.
  Deck functions with player > 1 raise a parameter error in Rust.
- **Dead upstream items.** A set of upstream functions with no caller (for example `card::filter_single_effect`,
  `duel::delete_card`, the empty `field::save_lp_cost`/`restore_lp_cost`) is deliberately not ported; `Debug.ReloadFieldBegin/End`
  are not registered either. The reachability analysis is in `PORT_STATUS.md` (slice Y1).
