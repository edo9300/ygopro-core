# Verification: memory safety and performance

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
