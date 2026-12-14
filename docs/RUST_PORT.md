# The Rust port: layout, build, tests, the effect gate

This describes the Rust port as it is now. It is **not finished and is not a drop-in replacement** for the C++ core.
`RUST_PORT_PLAN.md` is the plan, `PORT_STATUS.md` is the slice-by-slice record (what was ported, what was compared with the
C++ oracle and what was not), `docs/VERIFICATION.md` has the memory-safety and benchmark runs, `docs/upstream-coverage.md`
is the generated list of C++ items no `/// Upstream:` tag names. Where this file and `PORT_STATUS.md` disagree, `PORT_STATUS.md` wins.

## Workspace layout

| Path | What it is |
|---|---|
| `crates/ocgcore` | The Rust core: `api.rs` (the `Duel` type, builder, queries, the native-function context), `processor/` (the state machine: turns, phases, summons, battle, chains), `effects.rs` / `effect_logic.rs` / `chain.rs` (effect registration, availability, chains, the support gate), `field.rs` / `zones.rs` / `card.rs` (state), `message/` and `wire.rs` (message framing), `rng.rs` (xoshiro256**), `script/` (Lua bridge over the bundled Lua 5.4: `lua/` is the only module with `unsafe`; `card.rs`, `duel.rs`, `effect.rs`, `group.rs`, `debug.rs` are the script libraries; `names.rs` lists every upstream script function). |
| `crates/ocg-harness` | Test support and the differential tests. `src/oracle.rs` loads the C++ build (`libocgcore.so`) with `dlopen`; `src/rust_core.rs` hosts the Rust duel over the card corpus; `src/driver.rs` and `src/prompt.rs` are the seeded responder and the prompt decoder; `tests/` holds the tests; `src/bin/` holds `oracle_run` and `dump_rust_constants`. |
| `oracle/` | The original C++ sources, unchanged, plus `build.sh` (builds `oracle/build/libocgcore.so`). The old build files and the upstream multi-platform workflow were moved under `oracle/` too. |
| `lua/` | The Lua submodule (`lua/src`, pinned) and `luaconf-customize.h`. Both the oracle and the Rust core compile it. |
| `tools/` | `fetch_corpus.sh` (pinned card scripts and card database into `corpus/`), `check_constants.sh` (all generated constants against the C++ compiler), `check_upstream_coverage.py` (writes `docs/upstream-coverage.md`; `--ratchet` fails when a C++ item appears that no tag names and is not in `tools/uncovered_baseline.txt`), `gen_*.py`. |
| `corpus/` | Not tracked. `tools/fetch_corpus.sh` fills it (ProjectIgnis CardScripts and BabelCDB at pinned commits). |

## Building

Needed once: the Lua submodule, the C++ oracle and the corpus. The harness tests **fail** (they do not skip) when the oracle or
the corpus is missing; set `OCG_SKIP_ORACLE_TESTS=1` to skip them on purpose.

```
git submodule update --init lua/src      # Lua 5.4.8
bash oracle/build.sh                     # C++ core -> oracle/build/libocgcore.so (needs g++ with C++17)
bash tools/fetch_corpus.sh               # corpus/CardScripts and corpus/BabelCDB
cargo build --release --workspace
```

On NixOS get missing tools with `nix-shell -p <package> --run "<cmd>"`; the repository tracks no `devenv.nix` or flake (a local devenv setup, if present, is untracked).

## Running tests

```
cargo test --release --workspace                         # unit tests + every differential test (the gate for a change)
bash tools/check_constants.sh                            # constants match the C++ headers
python3 tools/check_upstream_coverage.py --ratchet       # the ratchet CI runs; then `git diff --exit-code docs/upstream-coverage.md`
```

Test files in `crates/ocg-harness/tests` (each compares the Rust core with the oracle unless noted):

| File | What it compares |
|---|---|
| `oracle_smoke`, `oracle_duel`, `lua_constants` | The oracle harness itself, determinism across processes, constants visible to Lua. |
| `state_vs_oracle`, `opening_vs_oracle` | Starting-state queries; the opening, turn ends, summons/sets/positions, attacks and the hand-limit discard on script-free decks. `scale_whole_duels_match_the_oracle` (ignored) runs `OCG_DUELS` whole duels. |
| `script_vs_oracle`, `script_coverage_vs_oracle` | Lua natives: probe scripts run in both cores over the same cards, every `Debug.Message` and error log line must match (no `process`). |
| `effects_vs_oracle` | About 280 synthetic-card scenarios (chains, triggers, quick effects, costs, resets, battle, equips, redirects, ...) with scripted responses; every `process` call must give the same status and bytes. |
| `summons_vs_oracle` | Ritual, Fusion, Xyz and Pendulum summons with real card scripts and the real `utility.lua`. |
| `battle_coverage_vs_oracle` | Extra battle scenarios (`EFFECT_ATTACK_ALL`). |
| `response_fuzz`, `response_fuzz_scripted` | Random and garbage responses sent to both cores (the second one with real Normal Spells/Traps, valid and garbage answers mixed, and every query path compared at each prompt). |
| `real_cards_diff` (ignored) | The probe over real card scripts: `DIFF_ALL=<type mask>`, `DIFF_CODES`, `DIFF_SEEDS`, `DIFF_RESPONSES`, `DIFF_FUZZ`, `DIFF_OPP`, `DIFF_TRACE`, `DIFF_SCRIPT_FILE`, `DIFF_PZONE`. |
| `real_cards_probe`, `oracle_debug`, `bench_vs_oracle`, `bench_effects` | Probes and benchmarks (ignored). |

Differential method: the same cards, the same seed and the same scripted responses go to the oracle and to the Rust core; at every
`process` call the status, the message bytes and the log lines must be identical. Scenarios also name message ids the oracle must
produce, so a scenario that exercises nothing fails.

## The effect-support gate

The Rust processor does not model every shape an effect can take. At the start of every `Duel::process` call each registered effect
passes through `effect_is_supported` (`crates/ocgcore/src/chain.rs`). An effect the gate does not admit makes `process` **panic** with
`an effect (type .., code ..) uses features the effect-aware processor does not port yet (...)`. The panic is deliberate: a duel
that uses such an effect stops instead of silently diverging from the C++ core. Several unported paths inside admitted features also
`assert!` or return a script error (for example `xyz material effects are not ported yet`, and the unported set procedures below).
Effects registered *while* a duel is running (from an operation) are not seen by the start-of-`process` check; their consumers have to
refuse by themselves, and one such silent divergence (Fantastic Striborg's redirect) was found and fixed, so others may remain.

Shapes that PORT_STATUS.md lists as still refused or asserted at the time of writing (derived from the tail of that file, not
exhaustive; the file is the authority):

- `EFFECT_SET_PROC` (code 36) and the whole monster-set-procedure machinery (`filter_set_procedure`, `check_set_procedure`, `EFFECT_MSET_COST`, `EFFECT_LIMIT_SET_PROC`); `EFFECT_SSET_COST` asserts.
- Xyz-material effects (`EFFECT_TYPE_XMATERIAL`) in the trigger path, including `EFFECT_SET_POSITION` as an `XMATERIAL | FIELD` effect.
- Effect codes named as refused in the latest slices (slice 127 and after): 23, 32, 334 and a custom-code field effect (seen on 43577607, 97574404, 80230510, 81481818, 34267821). Older slices list many more codes as not done; several of those have been admitted since, so the live answer is `effect_is_supported` itself (the `real_cards_diff` probe prints the refused code for a card).
- `EFFECT_TYPE_GRANT` effects (global-flag and grant registration).
- Trap Monsters: `ReturnToField`, `EFFECT_REMOVE_BRAINWASHING` and `unique_code` cards in swaps are not done; the `SelectDisField` simple-AI path and `DUEL_SIMPLE_AI` place validation are not ported.
- Ritual Summon with Xyz overlay units as material; face-up Pendulums pre-placed by `OCG_DuelNewCard` (upstream adds them with `pzone = false`, the scenarios build that state in play).
- Query of Xyz overlay materials: `OCG_DuelQuery` with `LOCATION_OVERLAY` never resolves a card upstream (it looks the holder up with the location `0x80`, which `get_field_card` never matches), so "nothing" is the faithful answer; the materials of a holder are reported inside the holder's own query (`QUERY_OVERLAY_CARD`). Compared with the oracle in `messages_x3_vs_oracle.rs`.
- `Card.GetCardID` / `Duel.GetCardFromCardID`: upstream assigns ids lazily when a Lua object is first pushed, which the Rust arena order does not reproduce.
- Script functions: every upstream native is registered except a few introspection helpers (`GetLuaRef`, `FromLuaRef`, `IsDeleted`, `Duel.GetCard`) and some `Debug` helpers listed in `docs/upstream-coverage.md`. A name that is a stub is **not** a panic: it records the call in `Duel::unported_calls()` and returns nothing, so a script that depends on it behaves differently from C++. 123 C++ items are in the coverage backlog baseline (`tools/uncovered_baseline.txt`); `docs/upstream-coverage.md` names them. "Registered" is not "verified": the differential tests cover most natives but not all, and many are only checked on the shapes the tests use.

## Upstream items that are dead in this build (kept in the coverage baseline)

Slice Y1 re-verified each of the 12 entries of `tools/uncovered_baseline.txt` by grepping every definition and every use (word match) in `oracle/*.cpp` and `oracle/*.h` (the whole upstream build: `ocgapi.cpp`, `lib*.cpp` registration tables, `processor*.cpp`, macros, function pointers) and the Lua-visible names in `corpus/CardScripts` (23029 scripts, 0 hits for any of the names or their PascalCase spellings). Method: `grep -n -w <name> oracle/*.cpp oracle/*.h`. Result: all 12 are unreachable from `OCG_*` and from any script, so nothing is ported. (Earlier text said `check_matching_table` was "never defined"; it is defined, but only dead code calls it.)

| Item | Definition | Callers | Why a script or `OCG_*` cannot reach it |
|---|---|---|---|
| `Card.lua_name` | `oracle/libcard.cpp:2156-2157` (`#define CARD_INFO_FUNC(lua_name,attr)` / `LUA_FUNCTION(lua_name)`); same pattern `libduel.cpp:4197` | none | `lua_name` is a macro parameter, substituted by `Code` / `Alias` (`libcard.cpp:2165-2166`); no function or `luaL_Reg` entry is named `lua_name`. |
| `Processors::ControlAdjust` | `oracle/processor_unit.h:581`, `operations.cpp:1339` (`field::process`), `field.h:653`, variant slot `processor_unit.h:759` | no `emplace_process<Processors::ControlAdjust>` anywhere (only 4 mentions, all declarations) | `Adjust` step 4 (`processor.cpp:4796-4823`) fills `core.control_adjust_set` and calls `get_control(...)` directly (`processor.cpp:4822-4823`); `emplace_process` (`field.h:562-567`) is only ever instantiated with a literal type. |
| `card::filter_single_effect` | decl `card.h:298`, def `card.cpp:2442` | none (grep finds only decl + def) | Effect lookup uses `filter_effect` / `get_effect` / direct `single_effect.equal_range`; no `Card.*` native maps to it. |
| `card::is_destructable_by_battle` | decl `card.h:336`, def `card.cpp:3464` | none | `Card.IsDestructable` (`libcard.cpp:1358`) calls only `is_destructable_by_effect` (`libcard.cpp:1363`). |
| `duel::clear_buffer` | decl `duel.h:101`, def `duel.cpp:125` | none | `ocgapi.cpp` has no message-buffer API that calls it; messages drain through `generate_buffer`. |
| `duel::delete_card` | decl `duel.h:95`, def `duel.cpp:90` | none | Cards are freed when the duel is destroyed; no script native removes a card object. |
| `effect::is_activate_check` | decl `effect.h:77`, def `effect.cpp:415` | none | Every caller uses `is_activateable` / `is_activate_ready`. |
| `effect::is_player_effect_target` | decl `effect.h:81`, def `effect.cpp:490` | none | Player effects are filtered with `is_target_player` / `is_available`. |
| `field::save_lp_cost` | `field.h:511` is an empty inline `{}`; the `.cpp` body (`field.cpp:2393-2399`) is inside the `/* ... */` block at `field.cpp:2392-2407` | ~20 call sites (e.g. `effect.cpp:290`, `card.cpp:2791`, `processor.cpp:1561`, `libduel.cpp:3890`) call the empty inline | The only definition that compiles does nothing, so there is no behaviour to port (the call sites are ported as no-ops). |
| `field::restore_lp_cost` | `field.h:512` empty inline `{}`; commented `.cpp` body `field.cpp:2400-2406` | ~35 call sites (e.g. `effect.cpp:302`, `card.cpp:3137`, `field.cpp:2833`, `libduel.cpp:3897`) | Same: no-op. |
| `interpreter::check_matching_table` | decl `interpreter.h:95`, def `interpreter.cpp:464` | none (every `check_matching` hit in `libgroup.cpp` / `field.cpp` is the non-table variant at `interpreter.cpp:451`) | Not registered in any Lua table and not used by C++; dead. |
| `interpreter::pushExpandedTable` | decl `interpreter.h:112`, def `interpreter.cpp:675` | only `interpreter.cpp:470`, inside the dead `check_matching_table` | Reachable only through a dead function. |

## Upstream functions with no Rust counterpart on purpose

One further item is not in the baseline because the Rust core has no Debug library:

- `field::reload_field_info`: only `Debug.ReloadFieldEnd` calls it (puzzle loading, together with `Debug.ReloadFieldBegin` and `duel::clear`); neither Debug native is registered in the Rust core. No card script or duel flow reaches it.

## Known non-reproducible divergences

- **Pointer-ordered containers.** The C++ core orders some containers by pointer (effects, cards in sets). When two effects react to the same event the order of their `MSG_CARD_HINT` frames can depend on heap addresses and varies from run to run in the oracle itself. The Rust core uses a deterministic order. Cards seen: 26357901, 9267769, 25700114, 21501961, 26434972; they sometimes agree when run alone.
- **Out-of-bounds reads in C++.** Outside `process`, `core.reason_player` is `PLAYER_NONE` (2) and functions such as `Card.IsSummonable`/`IsMSetable` index two-player arrays with it, which is undefined behaviour in C++. The oracle's answer is incidental (observed `true`); the Rust core answers `false`. Deck functions with player > 1 read out of bounds in C++ and raise a parameter error in Rust.
- **Test-only logs.** The known `c425934` / `oldf` log lines (a filler card's "attempt to call an error function", present in both cores; `SetUniqueOnField` with a function argument now matches) and the `EFFECT_TYPE_GRANT` rows of the card probe differ and are listed in `PORT_STATUS.md`.

## Verification results

`docs/VERIFICATION.md` has the full write-up. In short: Valgrind memcheck over the release test binaries found no memory error and no leak in the core, Lua or oracle (the only definite leaks are the tests' own `Box::leak`); Miri passed 22 pure-Rust unit tests (the Lua FFI layer is **not** covered by an aliasing checker); ASan and Clippy were not available. On effect-heavy duels with identical transcripts the Rust core ran 1.12x to 1.77x the oracle's time, so the plan's 10% target is not met and nothing was optimised. The differential test counts above are the evidence for correctness; they are not a proof: only behaviour the scenarios and probes reach was compared.
