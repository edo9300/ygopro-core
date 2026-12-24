# Verification: memory safety and performance

> **Historical record.** The C++ core (`oracle/`) and everything that depended on it (the differential harness, `tools/check_constants.sh`, `tools/check_upstream_coverage.py`, `docs/upstream-coverage.md`) were removed after the port reached the point where it no longer needed a reference. References below to the oracle, `oracle/build.sh` or those tools describe how the port was verified at the time; the sources are in git history (the commit before the one that removed `oracle/`). The Valgrind and benchmark numbers compare against the oracle build and cannot be reproduced from the current tree.

Measured on branch `rust-port-continued` at `865743b` plus the harness changes in this document
(machine: 14 cores, NixOS, rustc 1.99.1 stable, Valgrind 3.27.1, `rustc 1.102.0-nightly (fb83c26bd 2026-12-12)` with Miri).
Nothing in `crates/ocgcore` was changed. Everything below is what was actually run; the "not run" sections say what was not.

## 1. Memory and safety checks

### 1.1 Valgrind memcheck

All binaries are the release test binaries (`cargo test --release --workspace --no-run`), run as
`valgrind --leak-check=full --errors-for-leak-kinds=definite,indirect --error-exitcode=99 <binary> --test-threads=1`.
Valgrind covers the Rust core, the vendored Lua it embeds, the C++ oracle (`libocgcore.so`, loaded with `dlopen`) and the oracle's Lua.

| Binary | Result under Valgrind |
|---|---|
| `ocgcore` unit tests (88 tests, includes every Lua FFI test: coroutines, yields, error/longjmp paths, GC of script objects) | 88 pass, 0 errors, 0 definite/indirect leaks |
| `oracle_smoke` (7) | pass, 0 errors, 0 leaks |
| `script_vs_oracle` (10) | pass, 0 errors, 0 leaks |
| `oracle_duel` (3) | pass, 0 errors, 0 leaks (the cross-process test spawns `oracle_run` as a child, which Valgrind did not trace) |
| `response_fuzz` (1, random and garbage responses to both cores) | pass, 0 errors, 0 leaks |
| `lua_constants` (1) | pass, 0 errors, 0 leaks |
| `opening_vs_oracle` (6 of 7, the ignored one was not run) | pass, 0 errors, 0 leaks |
| `effects_vs_oracle` (282, the whole differential scenario suite) | 282 pass, **0 memory errors** (no invalid read/write, no use of uninitialised values); 49 "definitely lost" records, 32,700 bytes. See below |
| `real_cards_diff` (the differential probe over real card scripts), `DIFF_ALL=2/4/33 DIFF_LIMIT=15 DIFF_SEEDS=1 DIFF_RESPONSES=60` | pass, 0 errors, 0 leaks; masks 2 and 4 all agree, mask 33: 14 agree, 1 card refused by the effect gate (a documented unported feature, not a fault) |
| `real_cards_diff`, `DIFF_ALL=2/4/33 DIFF_LIMIT=60 DIFF_SEEDS=2 DIFF_RESPONSES=60` | see the table in 1.4 |

In every binary one "possibly lost" block of 48 bytes appears. Its stack is `std::thread::Thread::new` inside the libtest runner
(the main thread's handle), which is a property of the test harness, not of the port.

**The 49 definite leaks in `effects_vs_oracle` are in the test code, not the core.** Every record's stack ends in a test function
or in the helper `battle_damage_variant_ex` calling `malloc`/`realloc` directly: those are the `Box::leak(...)` calls the test file uses to
turn built scripts and card lists into `&'static` values (`effects_vs_oracle.rs`, `custom_trigger`, `optional_trigger`,
`battle_damage_variant_ex` and others). No record has an `ocgcore`, Lua or oracle frame. They were left as they are
(changing the tests to avoid deliberate leaks would only make Valgrind quieter).
No genuine leak or memory error was found, so nothing in the core was fixed.

### 1.2 Miri

Miri was obtainable: `rustup toolchain install nightly --profile minimal -c miri -c rust-src` inside `nix-shell -p rustup gcc`
(with `RUSTUP_HOME` in a scratch directory, nothing installed permanently).
Run: `MIRIFLAGS=-Zmiri-strict-provenance cargo miri test -p ocgcore --lib -- card:: field:: message:: rng:: types:: wire::`

- **22 tests pass, no undefined behaviour reported** (card property rules, field zone placement, message encode/decode round trips and
  the arbitrary-payload decode test, the RNG against the reference vectors, location/player types, wire framing). Took 182 s of interpreter time.
- **Not run under Miri: the other 66 `ocgcore` unit tests, and every harness test.** They create a `Duel`, which creates a Lua state, and Miri cannot
  execute foreign (C) functions. Lua FFI is covered only by Valgrind (above), which cannot check Rust aliasing rules. The harness tests need
  the C++ oracle, `dlopen` and SQLite, none of which Miri supports.
- Consequence: Stacked/Tree Borrows validity of the Lua binding layer (`script::lua`, the only module with `unsafe`; the workspace sets
  `unsafe_code = "deny"` and the module opts out) has **not** been checked by a tool.

### 1.3 Not run

- AddressSanitizer: not available. Valgrind was used instead.
- Clippy: not available.
- Valgrind on `real_cards_probe`, `state_vs_oracle`, `bench_vs_oracle` and the `oracle_debug` test (ignored/long probes), and Helgrind/DRD (the core is single-threaded).
- A debug-profile Valgrind run: only release binaries were used, so Rust `debug_assert!`/overflow checks were not active under Valgrind
  (they are active in a plain `cargo test` build, which is not part of the release gate).

### 1.4 Larger differential probe under Valgrind

Same binary, `DIFF_LIMIT=60 DIFF_SEEDS=2 DIFF_RESPONSES=60`, all under memcheck.

| `DIFF_ALL` mask | cards x seeds | agree | refused by the effect gate (the core panics with its "not ported yet" message, the probe's expected outcome for unported features) | Valgrind |
|---|---|---|---|---|
| 2 (Normal Spell) | 60 x 2 | 120 | 0 | 0 errors, 0 leaks (372 s) |
| 4 (Normal Trap) | 60 x 2 | 120 | 0 | 0 errors, 0 leaks (552 s) |
| 33 (Effect Monster) | 60 x 2 | 106 | 14 (7 cards: 875572, 564541, 1035143, 613013, 425934, 423705, 131182; effect codes 113, 150, 1028, 1027, 55, 1121, 4224) | 0 errors, 0 leaks (417 s) |

No run reported a message, log or status difference between the cores.

### 1.5 A defect found while doing this: the harness did not build from a clean checkout

`crates/ocg-harness/src/bin/oracle_run.rs` (used by the `oracle_duel` cross-process test through `CARGO_BIN_EXE_oracle_run`) and
`dump_rust_constants.rs` were never committed: the repository's `.gitignore` has a bare `bin/` rule, which matched `src/bin/`.
A fresh worktree therefore failed with `error: environment variable CARGO_BIN_EXE_oracle_run not defined`. The two files are now
tracked and `.gitignore` has an exception for `crates/ocg-harness/src/bin/`. (Separately, building also needs the `lua/src` submodule
and the git-ignored `oracle/build` and `corpus` directories, as documented in `RUST_PORT_PLAN.md`.)

## 2. Benchmarks: effect-heavy duels, Rust core against the C++ oracle

`crates/ocg-harness/tests/bench_effects.rs` (ignored test):

```
cargo test --release -p ocg-harness --test bench_effects -- --ignored --nocapture
OCG_BENCH_SEEDS=100 OCG_BENCH_RESPONSES=1500   # the numbers below; OCG_BENCH_ONLY=<name substring> picks one scenario
```

Each scenario serves one synthetic card script to both cores. Both players have a 30-card deck made of copies of that one card
(an ignition effect that draws, plus the scenario's effects), 5 cards drawn at the start, and the same seeded random player
(`Responder`, biased towards activating effects and chaining) plays each duel to the end or 1500 responses. The two cores are timed
**separately**, over the whole play phase (every `process` call, message drain, response), excluding duel creation, script load and card creation.
For every seed the benchmark also compares an FNV hash of everything the core emitted, plus the log lines: **all 400 duels
(4 scenarios x 100 seeds) produced identical transcripts in both cores**, so each side did the same work.

Scenarios:

1. *baseline*: one ignition effect per card (draws, once per turn). The floor: prompts, summons, draws, no extra effects.
2. *60 continuous global effects*: baseline plus 60 `Duel.RegisterEffect` continuous effects on `EVENT_CHAINING`, `CHAIN_SOLVING`, `CHAIN_SOLVED`, `DRAW` and two phase events; each runs a small Lua loop every time it fires.
3. *40 global + per-card auras*: baseline plus 40 global field effects (`EFFECT_CANNOT_SUMMON`, `CANNOT_ATTACK_ANNOUNCE`, `CANNOT_ACTIVATE`, with Lua target/value functions evaluated on every summon, attack declaration and activation) plus a `CANNOT_BE_BATTLE_TARGET` aura per monster in a zone.
4. *chain heavy*: baseline plus a forced `EVENT_DRAW` trigger on every card (which itself draws for the opponent, so each ignition starts a chain of triggers), a continuous `EVENT_CHAINING` listener per card, and 20 global chain listeners. Duels are short (about 65 responses) because the decks run out.

Three consecutive runs, 100 duels per scenario (total seconds for the 100 duels; the machine was shared with other builds, load average about 3-4, so absolute times vary by about +-30%, ratios less):

| Scenario | oracle (s) | Rust (s) | Rust / oracle |
|---|---|---|---|
| baseline | 0.91 / 0.70 / 0.91 | 1.03 / 0.79 / 1.03 | 1.13, 1.12, 1.14 |
| 60 continuous global effects | 1.38 / 1.07 / 1.15 | 1.87 / 1.46 / 1.53 | 1.35, 1.36, 1.34 |
| 40 global + per-card auras | 1.39 / 1.84 / 1.37 | 2.00 / 2.66 / 1.97 | 1.44, 1.45, 1.44 |
| chain heavy | 0.26 / 0.33 / 0.31 | 0.45 / 0.59 / 0.55 | 1.77, 1.76, 1.75 |

Reading: **in these scenarios the Rust core is 1.1x to 1.8x slower than the C++ oracle, and the gap grows with how much effect machinery
runs.** `RUST_PORT_PLAN.md` set the target "no regression above 10% in duels per second"; the effect-heavy scenarios miss it (the baseline is at the edge).
The cause has not been profiled; no optimisation was attempted in this change. Limits of the measurement: synthetic scripts using only
effect kinds the port currently admits (e.g. a global `EFFECT_UPDATE_ATTACK` aura is refused by the port and was left out), small duels,
random play, one machine.

The older `bench_vs_oracle` (opening only: build a duel and run to the first prompt, 2000 times) reported oracle 85.7 s (23/s) against Rust 12.3 s (162/s)
in one run here. It is not a like-for-like comparison: the oracle path loads and executes `constant.lua` and `utility.lua` in the Lua state for each duel, the Rust path in that
test does not, so that number mostly measures Lua startup, and is not evidence that Rust is faster.

## 3. Slice S3: profiling and optimising the effect-heavy scenarios

Profile (callgrind, `--toggle-collect` on `Duel::process`, line-table debug info; `perf` is unusable here, `perf_event_paranoid=2`). Hot spots of the Rust core, before:
`effect_is_supported` re-evaluated for every registered effect on every `process` call (about 24% of the chain-heavy play phase, 6% on its giant `shape` boolean alone),
`EffectContainer::range` doing a linear scan plus a `Vec` collect over the whole sorted multimap on every `card_filter_effect` / `card_is_affected_by_effect` / aura lookup (about 4-5%),
and `sync_overlay_locs` allocating a holder `Vec` and scanning all cards on every processor step (about 6.7%). Lua calls, `chain_set_triggering_state` and allocator traffic are the remainder.

Optimisations (behaviour unchanged): `EffectContainer::slice` uses binary search (the container is key-sorted) and `range` / the code-0-or-code `matching` helper use it;
`process` memoises the support verdict per effect keyed on the exact inputs the gate reads (kind, code, both flag words, range, reset flag, operation, condition, handler, handler card type;
a `debug_assert` re-checks cache hits); `sync_overlay_locs` no longer allocates. Chain-heavy play-phase instruction count fell from 863M to 664M (-23%).

Same-load A/B, 100 duels per scenario, 1500 responses, identical transcripts 100/100 in every scenario (seconds, oracle / Rust, ratio):

| Scenario | before | after |
|---|---|---|
| baseline | 0.867 / 1.095, 1.26x | 0.715 / 0.704, 0.98x |
| 60 continuous global effects | 1.292 / 1.922, 1.49x | 1.074 / 1.195, 1.11x |
| 40 global + per-card auras | 1.590 / 2.558, 1.61x | 1.381 / 1.373, 0.99x |
| chain heavy | 0.256 / 0.471, 1.84x | 0.236 / 0.341, 1.44x |

(The machine is shared and noisy: an earlier run of the unmodified code gave 1.35 / 1.34 / 1.59 / 1.72x.) The 10% target is met for three of four scenarios and **not** for
chain heavy (1.44x), where Lua coroutine calls, `chain_set_triggering_state` (13 stat getters per chain link), `card_filter_effect` and cloning of `Chain` / processor frames remain.
`real_cards_diff` (`DIFF_ALL=2 DIFF_LIMIT=300`) output is identical before and after (887 agree, same panics list); `cargo test --release --workspace` is green.

## 4. Slice V4: safety verification re-run at `bb7d340` (supersedes the numbers in 1.1 to 1.4 for the current head)

Same machine and tools as above (Valgrind 3.27.1, `rustc 1.102.0-nightly (fb83c26bd 2026-12-12)` with Miri). Nothing in `crates/ocgcore` logic was changed;
the only source change is `#[cfg_attr(miri, ignore = ...)]` on 65 unit tests (see 4.2). Every number below was produced by a command listed here.

### 4.1 Valgrind memcheck over the current head

Release test binaries, each run as `valgrind --leak-check=full --errors-for-leak-kinds=definite,indirect --error-exitcode=99 <binary> --test-threads=1`
(8 binaries at a time, the harness tests started from `crates/ocg-harness`). 18 binaries:

| Binary | Tests | Result |
|---|---|---|
| `ocgcore` unit tests | 88 | pass, 0 errors, 0 definite/indirect leaks |
| `oracle_smoke` (7), `script_vs_oracle` (10), `script_coverage_vs_oracle` (7), `battle_coverage_vs_oracle` (1), `lua_constants` (1), `oracle_duel` (3), `response_fuzz` (1), `response_fuzz_scripted` (1), `summons_vs_oracle` (5), `state_vs_oracle` (1, plus 1 ignored not run), `opening_vs_oracle` (6, plus 1 ignored not run), `real_cards_diff` (0, its probe is ignored: see below) | as listed | all pass, 0 errors, 0 leaks |
| `effects_vs_oracle` | 308 | pass, **0 memory errors**; 89 "definitely lost" records, 55,232 bytes (test code, see below) |
| `shapes_t1_vs_oracle` | 6 | pass, 0 memory errors; 3 definite records, 3,903 bytes |
| `shapes_t2_vs_oracle` | 13 | pass, 0 memory errors; 32 definite records, 17,354 bytes |
| `shapes_t3_vs_oracle` | 36 | pass, 0 memory errors; 68 definite records, 48,632 bytes (plus 173 indirect blocks hanging off them) |
| `summon_paths_t4_vs_oracle` | 20 | pass, 0 memory errors; 19 definite records, 14,101 bytes |

The wide probe, `real_cards_diff --ignored` with `DIFF_ALL=<mask> DIFF_LIMIT=60 DIFF_SEEDS=2` (60 responses per run, the default), one run per mask, all under memcheck:

| `DIFF_ALL` | cards x seeds | agree | refused by the effect gate ("not ported yet" panic, the probe's expected outcome) | Valgrind |
|---|---|---|---|---|
| 33 (Effect Monster) | 60 x 2 | 114 | 6 (3 cards: 875572 code 113, 425934 code 55, 131182 code 4224) | 0 errors, 0 leaks (357 s) |
| 2 (Normal Spell) | 60 x 2 | 120 | 0 | 0 errors, 0 leaks (352 s) |
| 4 (Normal Trap) | 60 x 2 | 120 | 0 | 0 errors, 0 leaks (353 s) |

(Compared with 1.4 the effect-monster refusals fell from 7 cards to 3.)

The definite leaks in the five scenario binaries are all in test code. They were classified mechanically: every loss record's stack
(211 records) was checked for frames in `ocgcore::`, the vendored Lua (`lua_*`, `luaL_*`, `luaM_*`...), `libocgcore` / oracle C++ and the harness's
oracle/Rust-core wrappers; none has one. Each ends in a scenario function (`<scenario_binary>::...::{closure}`), reached through `realloc`/`malloc`,
i.e. the `Box::leak(...)` the tests use to make `&'static` scripts and card lists (same cause as in 1.1). No memory error of any kind
(invalid read/write, uninitialised use, bad free) in any binary. The usual single "possibly lost" 48 bytes is the libtest main thread handle.

Not run under Valgrind: the ignored tests (`bench_*`, `oracle_debug`, `real_cards_probe`, the ignored cases of `opening_vs_oracle` / `state_vs_oracle`).
Still release-profile only (no `debug_assert!` under Valgrind).

### 4.2 Miri: what can and cannot run

`MIRIFLAGS=-Zmiri-strict-provenance cargo miri test -p ocgcore --lib` and `... -p ocg-harness --lib`, nightly installed as in 1.2.

| Run | Result |
|---|---|
| `ocgcore --lib` | **23 passed, 65 ignored, no UB reported** (186 s): the 22 of 1.2 plus `api::tests::zero_seed_is_rejected_like_the_c_api` (the builder rejects the seed before it creates a Lua state) |
| `ocg-harness --lib` | **4 passed, no UB reported**: `corpus::tests` (2) and `prompt::tests` (2), pure decoding code |

Every remaining `ocgcore` unit test (65: 26 in `api.rs` and 39 in `script/lua/*`) was tried one by one under Miri before being gated: each one stops at its first
foreign call (`can't call foreign function luaL_newstate`), because `Duel::builder().build()` and `State::new()` always create a Lua state, and Miri cannot execute the
C Lua library. These 65 tests now carry `#[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]`; nothing else about them changed
(no assertion weakened, ordinary `cargo test` still runs all 88), so `cargo miri test -p ocgcore --lib` is one command that runs exactly the tests that can run.

**Miri on the Lua FFI layer (`script::lua`, the only module with `unsafe`): not possible within reason, not done.** A pure-Rust mock of the C API would have to be a
Lua interpreter, not a stack mock: all 65 tests (and every use of a `Duel` in the unit tests) execute Lua source (`exec`, `load_script`, `c0:GetAttack()`,
`Group.CreateGroup(...)`, coroutines with `yield`/`resume`, `error()` caught by `pcall`, `__gc` metamethods at `lua_close`). A stack-and-table mock that cannot run source would make only
the Duel tests that never touch a script runnable (the only such test already runs), which is no coverage of the binding layer, and a mock written by the same author would prove little
about the real longjmp / yield behaviour the layer is designed around. The FFI layer therefore remains checked only by Valgrind (addresses and leaks, not aliasing rules) and by the
differential suites; Stacked/Tree Borrows validity of the context-lending (`State::lend` / `Cx::context`), handle and object-table code is still **not** checked by a tool.

### 4.3 The Set-procedure segfault: Helgrind and DRD

Reported: `cargo test --release -p ocg-harness --test effects_vs_oracle -- a_set_procedure a_limit_set_procedure` segfaulted once; slice T4 could not reproduce it in 2700 runs and
changed the harness to load the oracle `.so` once per process (`OnceLock`).

Run on the current binary (the two scenarios on two parallel test threads, the libtest default for two tests):
`valgrind --tool=helgrind` (35 s, both tests pass) and `valgrind --tool=drd` (both pass). Both tools exit with errors, 188 and 131 reports; each report was classified by the data
address and the frames of both stacks:

- **No report involves the oracle's own data or heap, the vendored Lua or the Rust core.** Helgrind: 63 race contexts; DRD: 48.
- The reports are: libtest internals (`set_output_capture`, the `mpmc` result channel, `stack_overflow::thread_info`, memmove into channel blocks); Rust's `OnceLock` for the oracle
  handle (`libloading::Library::get_impl` writing `ORACLE`; Helgrind and DRD do not model Rust's futex-based `Once`, so correctly ordered accesses are reported); SQLite's lazy global
  initialisation (`sqlite3_initialize` / `sqlite3_mutex_alloc` touching `sqlite3Config` while another thread initialises it, SQLite's double-checked init) when both scenarios call `Corpus::load`; and
  the libgcc unwinder's one-time `dwarf_reg_size_table` initialisation (reached from oracle frames: the oracle's Lua raises errors as C++ exceptions). None of these touches state that could corrupt the oracle or the core.
- So no data race in the harness or in the C++ oracle's global state was found. This is absence of evidence only: the crash was not reproduced, and each tool saw one interleaving.

Additional attempts to reproduce, all clean: 600 sequential runs of the two scenarios plus 6 concurrent loops of 60 (360 more runs) while other jobs loaded the machine
(0 failures, 0 signals); a stack-overflow hypothesis was ruled out by running the pair with `RUST_MIN_STACK` of 512, 256, 128, 64 and 32 KiB (all pass, so the 2 MiB default has more than 60x headroom).
Together with T4's 2700 runs the segfault has not recurred in about 3700 runs, and no mechanism for it was found; it stays unexplained. If it recurs, run it under memcheck with `--track-origins=yes` to get the faulting frame.

### 4.4 Full workspace test suite, 20 times

`cargo test --release --workspace` (parallel libtest, default threads), 20 consecutive runs: **20/20 exit 0, no failure, no flake** (518 passed, 0 failed, 7 ignored in every run; run 1 included the build, 276 s;
the others took 11 to 56 s, with other jobs sharing the machine). The run logs were searched for `FAILED`, `panicked`, signals and segfaults: none.

### 5. Slice V2: chain-heavy second profiling pass (follows section 3)

Callgrind of the chain-heavy play phase (10 duels, `--toggle-collect` on `Duel::process`, Rust core only), instructions before -> after: **200.3M -> 112.4M (-44%)**; the C++ oracle over the same
10 duels (`--toggle-collect=OCG_DuelProcess`) is 107.1M. Hot spots found, with their share of the 200.3M: Lua coroutine creation (`lua_newthread` 9.5% plus the GC steps its garbage triggers 7.3%; `call_coroutine`
total 18%), the per-`process` effect-support gate (about 20%: 2355 calls x about 200 effects), `card_filter_effect` / `card_is_affected_by_effect` / `EffectContainer::range` (about 8%, reached 100 times per
`chain_set_triggering_state`, 6.7%), `Frame` clone per processor step and `Chain` clones (about 5%), `sync_overlay_locs` scanning every card every step (about 5%), `Vec` growth in `process_instant_event`.

Changes (behaviour unchanged, transcripts identical): finished coroutine threads are pooled and reused instead of `lua_newthread` per call (errored threads are released as before); the gate signature is five packed
words compared in a tight zip scan; the front processor frame is moved out and back (and not written back when the unit is done) instead of cloned; `sync_overlay_locs` returns at once until a card has ever held an overlay material;
`EffectContainer::slice` uses one short scan for small containers; `card_filter_effect` & co skip the equip / target / Xyz-material lookups (and their `Vec` clones) when the card has none; `SolveContinuous` copies the scalars it
needs instead of cloning the whole `Chain` twice per effect; `process_instant_event` reuses its two chain buffers; the Lua parameter list is allocated once. Not done: removing the 13 stat getters of `chain_set_triggering_state`
(still 8% of the phase; they are the faithful `get_*` calls and each depends on the card's effects), shrinking `Unit` (160 bytes; moves are still about 12% in `memcpy`).

Same-load A/B (machine load average 2-3, other agents' builds in the background; old and new test binaries alternated, 100 duels per scenario, 1500 responses, identical transcripts 100/100 in every scenario; seconds oracle / Rust, ratio):

| Scenario | before (3 runs) | after (3 runs) |
|---|---|---|
| baseline | 1.72, 1.66, 1.66x | 1.28, 1.29, 1.26x |
| 60 continuous global effects | 1.60, 1.60, 1.57x | 1.03, 1.06, 1.06x |
| 40 global + per-card auras | 1.38, 1.39, 1.40x | 1.18, 1.18, 1.16x |
| chain heavy | 1.59, 1.58, 1.53x (0.377 / 0.379 / 0.372 s) | 0.90, 0.89, 0.88x (0.213 / 0.210 / 0.232 s) |

Chain heavy and 60-continuous now meet the 10% target. **Baseline (1.27x) and 40 global + auras (1.17x) do not**, in this session's measurement; note the "before" ratios here are higher than the S3
table above for the same code (S3 reported 0.98x for baseline), i.e. this machine/session shows the Rust side slower relative to the oracle by 1.3-1.7x on the unchanged code, so cross-session ratios are not comparable;
only the before/after pair of one session is. The baseline scenario was not profiled in this slice. `real_cards_diff` (`DIFF_ALL=2 DIFF_LIMIT=300`): output byte-identical before and after (898 agree, same panics list);
`cargo test --release --workspace` green.

### 6. Slice W4: baseline and 40-global-aura scenarios (follows section 5)

Callgrind (`--toggle-collect` on the Rust `Duel::process`, baseline scenario, 10 duels; the oracle's `OCG_DuelProcess` over the same duels is 418M instructions): Rust **582M -> 417M (-28%)**.
Hot spots of the 582M: the effect lookups (`card_filter_effect`, `card_is_affected_by_effect[_for]`, `target_and_material_effects`, `EffectContainer::range` / `slice`) about 35% inclusive,
reached about 2.1M times (most through `adjust_unit`, `card_refresh_disable_status`, `level_or_rank`, `get_summon_release_list`, `forced_zones`) and nearly always for a code the container does not hold (about 25 instructions each
of call, slice scan and `Vec` construction, 100M in `range` + `slice` alone); the per-`process` gate scan 34M (about 6%); `Unit` moves in `memcpy` 18M (3%); `process_loop` 25M. The 13 stat getters of
`chain_set_triggering_state` do not appear in these scenarios.

Changes (behaviour unchanged): `EffectContainer` carries a 128-bit Bloom filter of the codes ever inserted (`1 << (code & 127)`, stale bits after removals are harmless: it is a superset), and `range` / `slice` return at once on a miss (`range` is
`inline(always)`, the hit path is out of line); `slice` on large containers does one binary search plus a short walk instead of two; `target_and_material_effects` is an inlined emptiness check in front of the real function.
`Duel::effects` is now an `EffectStore` (a `Vec<EffectData>` behind `Deref` / `DerefMut`) whose generation counter is bumped by every mutable access (indexing for write, `push`, `iter_mut`); `process` runs the gate scan only when the
generation differs from the one it last verified (`gate_gen`), so no write site needed instrumenting and none can be missed. The handler card type, the one gate input that lives outside the store, bumps it through `EffectStore::touch` at the two
card-data rewrite sites (`recreate_card_data`, `overwrite_card_data`). Debug builds cross-check the skip (`gate_cross_check`: every effect's packed signature must equal the verified one).
Not done: shrinking / boxing `Unit` (memcpy is now 4% of the baseline phase), the stat getters of `chain_set_triggering_state`.

Same-session A/B (old and new test binaries alternated, 100 duels, 1500 responses, transcripts identical 100/100; oracle / Rust seconds and ratio). Machine load was 5 to 27 (other agents), so only the quiet pairs below are quoted:

| Scenario | before (2 runs) | after (2 runs) |
|---|---|---|
| baseline | 0.292 / 0.371 = 1.27x, 0.288 / 0.363 = 1.26x | 0.293 / 0.283 = 0.97x, 0.287 / 0.273 = 0.95x |
| 40 global + per-card auras | 0.598 / 0.667 = 1.12x, 0.572 / 0.664 = 1.16x | 0.572 / 0.532 = 0.93x, 0.582 / 0.528 = 0.91x |
| 60 continuous (loaded run, ratio only) | 1.09x, 1.05x, 1.02x | 0.81x, 0.83x, 0.78x |
| chain heavy (loaded run, ratio only) | 0.87x, 0.84x, 0.76x | 0.73x, 0.73x, 0.48x (heavily loaded) |

All four scenarios are now within the 10% target (at or below the oracle). `cargo test --release --workspace` green; `real_cards_diff` (`DIFF_ALL=2 DIFF_LIMIT=300`) output identical before and after (900 agree, same lines).

### 7. Slice X2: thread safety of the oracle, and the Lua FFI layer

**Set-procedure segfault (section 4.3): still not reproduced; the oracle as a source of a data race is ruled out, the Lua layer was fixed in three places that could corrupt memory but none of them is on the Set-procedure path.**
- The oracle `.so` has no mutable process-wide state: `nm -C oracle/build/libocgcore.so` lists one `.bss` symbol (`completed.0`, the C runtime's) and `.data` holds only constant tables (Lua's
  `luaT_typenames_`, `luaX_tokens`, library function arrays, the `scriptlib` function arrays, variant vtables); `grep` finds no non-`const` static in `oracle/*.cpp`. Every duel, Lua state, RNG and
  buffer is per-`OCG_Duel`, so concurrent `OCG_CreateDuel` / `OCG_DuelProcess` calls from several test threads are not a race in the oracle. The harness therefore does not serialise oracle access
  (`tests/common/mod.rs` shares one `OracleLib` through a `OnceLock`, and each scenario gets its own `Ctx` payload).
- Rebuilding `oracle/build/libocgcore.so` while tests run (`oracle/build` is shared between worktrees): GNU ld here unlinks and recreates the file (a running process keeps the old inode, `/proc/<pid>/maps`
  shows `(deleted)`), so a running test is safe; a process that `dlopen`s mid-link gets a loader error (`file too short`, 110 of 300 attempts in a race loop), never a crash (0 of 300). Not the cause.
- Stress, all clean: 200 runs of the two scenarios with random `MALLOC_PERTURB_` (1..254) and `MALLOC_ARENA_MAX` 1..4; 48 runs of the whole `effects_vs_oracle` binary (308 tests on parallel threads) in 4
  concurrent loops with random `MALLOC_PERTURB_`; valgrind memcheck `--track-origins=yes` on the two scenarios and on `script_vs_oracle` (0 errors, 0 leaks).
- Remaining candidates (unproven): the oracle's behaviour depends on heap addresses in a few places (pointer-ordered containers; the known `MSG_CARD_HINT` order case), and Lua's string hash seed
  (`luai_makeseed`) is address/time dependent in both Lua builds, so a parallel run can take a different path than a solo run. No crash was found on any path tried.

**Lua FFI audit (`crates/ocgcore/src/script/lua`).** Method: read every `unsafe` block and every call that can raise (metamethods, memory errors) against the rule that a `longjmp` must not cross a Rust frame
that owns a value; added checks; ran everything with the new `lua-apicheck` feature.
- New feature `lua-apicheck` (on `ocgcore` and `ocg-harness`): builds the embedded Lua with `LUA_USE_APICHECK` (and asserts on), so every C API misuse aborts with the failing check. Run:
  `cargo test --release -p ocg-harness --features lua-apicheck` (all 30 result lines green) and `cargo test -p ocgcore --features lua-apicheck --lib`.
- New debug-only stack-balance checks (`script/lua/balance.rs`): `Balanced` guards the entry height of `State::exec`, `load_script`, `call_card_function`, `Cx::exec`, `load_chunk`, `call_matching`,
  `LuaRef::{ref_object, clone_ref, call_value_function, call_condition, call_code_function}`; `native::run` compares a native's exit height with its entry height plus the results it pushed and, in
  debug builds, turns a mismatch into a Lua error ("internal error: a native function left the Lua stack unbalanced"). The debug (non-release) harness runs of `script_vs_oracle`,
  `script_coverage_vs_oracle` and `effects_vs_oracle` produce no such error, so every ported native is balanced.
- Bugs fixed, each with a regression test in `script/lua/mod.rs`:
  1. `Card = 5` / `Group = 'x'` / `Effect = print` in a script made `lua_getglobal` + `lua_setmetatable` read a non-table as a table pointer when the core created the next object (api_check is compiled out):
     SIGSEGV. `ffi::set_metatable_checked` substitutes nil. Same for the card class table (`c<code> = 7`).
  2. `native::run`'s error path pushed the message onto a full stack after a stack overflow (`lua_pushlstring: stack overflow` assertion under apicheck): it now `lua_settop`s back to the entry height
     first (an error discards the native's pushes anyway) and checks room.
  3. Core reads and writes of globals and of class / object fields ran outside any protected call: a script that gives `_G` a raising `__index` / `__newindex` (strict mode), or gives `Card.__index` a raising
     function, aborted the process (a Lua panic), and `load_card_script` then wrote through a nil when the class global could not be assigned (SIGSEGV). `ffi::{getglobal,getfield,setglobal,setfield}_p`
     are non-raising (a table without a metatable takes the plain path; everything else goes through `lua_pcall` of a tiny C function); `load_card_script` keeps the table on the stack and reports failure.
  4. Soundness of `LuaRef` / `state_view`: `LuaRef` was `Copy` over a raw pointer, so `let r = state.handle(); drop(state); r.call_*()` was a use-after-free in safe code, and `state_view` aliased the
     state's `Box` (and `ManuallyDrop::into_inner` would double free). `StateData` is now `Rc`-shared, `LuaRef` clones the `Rc`, the owner clears the running-thread pointer when it closes the state (a stale
     handle panics with a message instead of touching freed memory), `state_view` is `pub(crate)` and returns a non-owning `State`, and `State` is no longer `Send` (its handles share non-atomic cells).
- Audited, no bug: natives never raise from a Rust frame (`run` drops every Rust value, then calls `lua_error` / `lua_yieldk` last; `catch_unwind` turns panics into Lua errors); userdata hold only a
  kind and an id (no pointers), so a script that keeps an object past the duel's destruction cannot dangle, and `__gc` finalizers run by `lua_close` see live shared data (test exists).
- Known and left alone: a memory-allocation failure inside Lua raises through Rust frames (abort territory anyway); `lua_next` in `for_each_table_or_stack_to` can raise "invalid key to next" if the
  per-element closure modifies the table being traversed (the closures in the ported natives do not); `Cx::pin` of a weak object that Lua already collected stores `LUA_REFNIL` (-1) as the strong reference (harmless).
- Debug-profile `effects_vs_oracle` has one failing test, `turning_trap_monsters_face_down_with_too_few_zones_asks_which_go_to_the_graveyard` (`debug_assert!(moved, "the chosen zone was validated by SelectPlace")`
  in `processor/ops.rs`, no Lua frame involved; it passes in release). Not touched by this slice.

### 8. Third profiling pass: build settings, the effect gate, and the Lua boundary

Method: callgrind and `perf` on `duelbench deck` with the golden decks; user instructions are the accept/reject metric (the machine was shared, so times are noisy). Behaviour check: the transcript hashes of
480 duels (`SEEDS=80 duelbench golden write`, five decks plus vanilla) are identical before and after.

| Deck (8 duels, setup included) | Instructions before | after | |
|---|---|---|---|
| branded | 3508 M | 2888 M | -18% |
| dracotail | 2808 M | 2344 M | -17% |
| goat | 785 M | 655 M | -17% |
| phantom-knights | 6076 M | 4968 M | -18% |
| sky-striker | 2620 M | 2105 M | -20% |

- Build: fat LTO with one codegen unit, and Lua compiled as one translation unit (`crates/ocgcore/lua_unity.c`) at `-O3` (`-O2` on wasm). About 3 to 4%. A clean release build takes longer.
- `EffectStore` records which effects were written, so `gate_scan` re-judges those instead of every effect. A write that does not say which effect it touches still causes a full scan.
- `Duel::overlay_holders` lists the cards with materials, so `sync_overlay_locs` (run at every step) no longer walks every card.
- `card_filter_effect` and `card_is_affected_by_effect` return at once when no place they look at can hold the code.
- Calls into Lua push the message handler first instead of rotating it below the arguments; reading an object argument takes two API calls instead of three; new Lua blocks use `malloc` directly; the script cache
  hashes eight bytes at a time; `Group:GetCount`, `Includes` and the exception filters no longer copy groups.
- Debug builds check the effect gate and `overlay_holders` against a full recount; `duelbench golden check` in a debug build runs those checks on real decks.
- What is left is flat: mostly the Lua interpreter running the card scripts.
