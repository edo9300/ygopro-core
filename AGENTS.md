# AGENTS.md

Guidance for AI agents working in this repository.

## What this project is

A Rust port of the EDOPro fork of ygopro-core (the Yu-Gi-Oh! duel engine: state machine + Lua card-script processor). The original C++ sources were removed after the port reached parity where it no longer needed a reference (they live in git history, before the commit that removed `oracle/`).

**The port is unfinished and is not a drop-in replacement.** Unported effect shapes make the core stop with a loud panic (the effect-support gate) or a script error instead of guessing; a few unported script functions are silent stubs that only record the call.

Authoritative documents, in order of precedence:

- `PORT_STATUS.md` — slice-by-slice record of what is ported and what is not. **Keep it current with every change.** Where it disagrees with other docs, it wins.
- `docs/RUST_PORT.md` — workspace layout, build, tests, the effect gate.
- `docs/VERIFICATION.md` — Valgrind/Miri runs and benchmark history (largely historical; the oracle comparison cannot be reproduced from the current tree).
- `RUST_PORT_PLAN.md` — the original port plan (historical; its oracle-based verification strategy no longer applies).

## Workspace layout

| Path | What it is |
|---|---|
| `crates/ocgcore` | The Rust core: `api.rs` (`Duel`, builder, queries, native-function context), `processor/` (state machine), `effects.rs` / `effect_logic.rs` / `chain.rs` / `gate.rs` (effect registration, chains, the support gate), `field.rs` / `zones.rs` / `card.rs` (state), `message/` + `wire.rs` (framing), `rng.rs`, `script/` (Lua bridge; `script/lua/` is the only module with `unsafe`), `script/names.rs` (every upstream script function) |
| `crates/ocg-harness` | Test support: `corpus.rs` (card corpus), `rust_core.rs`, `driver.rs` / `prompt.rs` (seeded responder, prompt decoder), `src/bin/duelbench` (benchmark/golden driver), `tests/`, `golden/` (recorded transcripts) |
| `crates/ocgcore-wasm` | The wasm shim |
| `lua/` | Lua submodule (`lua/src`, pinned); `crates/ocgcore/build.rs` compiles it as C |
| `corpus/` | Not tracked; `tools/fetch_corpus.sh` fills it (ProjectIgnis CardScripts + BabelCDB at pinned commits) |
| `tools/` | `fetch_corpus.sh`, `gen_constants.py`, `gen_upstream_map.py` |
| `scripts/` | wasm build scripts (`build-wasm.sh`, `build-wasm-freestanding.sh`) |

## Build and test

The repo uses devenv/direnv (`.envrc` → `use devenv`); it provides git, emscripten, valgrind and a self-consistent fenix nightly Rust toolchain (cargo, clippy, rustfmt, miri — the nixpkgs `clippy`/`rustfmt` are built against a different rustc and fail with E0460 when mixed with the profile toolchain). Inside `devenv shell` that toolchain shadows the profile's cargo. This is a NixOS machine: get any missing tool with `nix-shell -p <pkg> --run "<cmd>"` (never pacman/sudo installs).

```
git submodule update --init lua/src      # Lua 5.4.8 (pinned); required to build
bash tools/fetch_corpus.sh               # corpus/ for the harness tests and duelbench
cargo build --release --workspace
cargo test --release --workspace
```

Notes:

- Unit tests for the core live in `crates/ocgcore`. `crates/ocg-harness/tests/` contains `lua_constants` and ignored tests that need `corpus/` (`real_cards_probe`, `hand_place`, benchmark probes).
- Ignored/long probes are driven by env vars, e.g. `OCG_SHOW_LOGS=1`, `OCG_PROBE_PRINT=1`, `OCG_TRACE_FRAMES=1`, `OCG_BENCH_SEEDS`, `DIFF_ALL`/`DIFF_LIMIT`/`DIFF_SEEDS`, `PROBE_CODES`, `TYPED`/`PSEEDS`/`SNAP`. Grep for `env::var` / `OCG_` before adding a new probe.
- Tests that create a `Duel` (hence a Lua state) carry `#[cfg_attr(miri, ignore = ...)]` because Miri cannot execute the C Lua library. Keep that pattern for new such tests.
- `lua-apicheck` feature builds the embedded Lua with `LUA_USE_APICHECK`; run `cargo test --release -p ocg-harness --features lua-apicheck` when touching the Lua FFI layer.
- Release profile is tuned (fat LTO, `codegen-units = 1`); panics must keep unwinding (`catch_unwind` around natives). Don't change that casually.

## Golden transcripts (the oracle-free safety net)

`crates/ocg-harness/golden/transcripts.txt` records outcomes and FNV-1a hashes of everything a host sees for 6 seeds of each deck in `golden/decks/` plus 6 vanilla duels. After any change to rule evaluation, messages, ordering or RNG use:

```
cargo build --release -p ocg-harness --bin duelbench
target/release/duelbench golden check    # exits 1 and lists the transcripts that differ
```

- A changed hash means behaviour changed. Decide whether that is intended.
- Re-record with `duelbench golden write` **only when the change is meant to alter behaviour**, and say so in the commit.
- `duelbench deck <deck.txt>` benchmarks; `TYPED=1 PSEEDS=2 CAP=300 duelbench probe all` audits every scripted card (`golden/README.md` has details).

## Core conventions

- **Lints (workspace):** `unsafe_code = "deny"` (the `script::lua` module opts out — keep all raw FFI there), `missing_docs = "warn"`, clippy `pedantic` as warn. Run clippy/rustfmt before finishing; the history has `style: apply rustfmt` commits.
- **Behaviour fidelity:** within any operation, the order of observable side effects (RNG draws, messages, script calls, id allocation) follows the upstream C++ core. The C++ is the specification of behaviour, not of structure. When in doubt about intended behaviour, check git history for the removed C++ (`oracle/`) sources.
- **The effect-support gate:** `effect_is_supported` (in `chain.rs`) decides which effect shapes the processor can run; unadmitted shapes make `Duel::process` panic with a "not ported yet" message. Unported paths inside admitted features also `assert!` or raise script errors. When porting a new feature, extend the gate deliberately and keep unported shapes loud — never guess or silently diverge. Unported script natives are stubs recorded in `Duel::unported_calls()`; `Duel::process` panics if one was called, so a scenario can never pass by silently skipping a native.
- **Lua FFI rules:** a `longjmp` must never cross a Rust frame that owns values; natives raise only via `lua_error`/`lua_yieldk` as their last action after every Rust value drops; panics are caught and turned into Lua errors. `script/lua/balance.rs` checks stack balance in debug builds.
- **Typed ids:** cards/effects/groups are `CardId`/`EffectId`/`GroupId` slot-map ids, never raw pointers; userdata hold a kind and an id, so scripts cannot dangle.
- **Generated code:** `types/constants.rs` and `docs/upstream-map.md` are generated (`tools/gen_constants.py`, `tools/gen_upstream_map.py`); regenerate rather than hand-edit.

## Commit style

Descriptive sentence subjects, not conventional commits (a few `fix:`/`style:` prefixes exist). Patterns seen in history:

- `Port the effects and moves the remaining cards need`
- `Honour EFFECT_CANNOT_TURN_SET when an effect turns a monster face-down`
- `Fork extension (md A19): report a hand summon search with no candidate`
- `fix: a duel that refused a card can be restored`

Work lands via PRs on `master` from feature branches (`md/...`, `fix/...`, `feat/...`, `perf/...`); merge commits append `(#N)`. `PORT_STATUS.md` updates ride along with the change they describe.

## Fork extensions

This fork ("md") carries extensions over upstream ygopro-core: stat-change handler, `QUERY_CANNOT_ATTACK`, summon type/summoner on the three summon messages, `QUERY_EFFECT_FLAGS`, `MSG_BATTLE_STEP`, hand place query, player query with extra summons, `MSG_NO_CANDIDATE` reporting, save/restore (`DuelRecord` encode/decode). `PORT_STATUS.md` ("Fork extensions" section) lists them; keep new ones documented there too.