# Plan: porting ygopro-core (ocgcore) from C++ to Rust

> **Historical record.** The C++ core (`oracle/`) and everything that depended on it (the differential harness, `tools/check_constants.sh`, `tools/check_upstream_coverage.py`, `docs/upstream-coverage.md`) were removed after the port reached the point where it no longer needed a reference. References below to the oracle, `oracle/build.sh` or those tools describe how the port was verified at the time; the sources are in git history (the commit before the one that removed `oracle/`). This plan is kept as written; its oracle-based verification strategy no longer applies.

Base commit: `e7f3e9b` (v11.0-106). All counts below were measured on that commit.

## 1. What is being ported

| Area | Files | Lines | Notes |
|---|---|---|---|
| Public C API | `ocgapi.{h,cpp}`, `ocgapi_types.h`, `ocgapi_constants.h` | ~900 | 13 `OCG_*` functions, API version 11.0; replaced by a Rust API |
| Duel container, RNG, buffers | `duel.{h,cpp}`, `RNG/Xoshiro256.hpp`, `progressivebuffer.h`, `bit.h` | ~500 | Owns cards, effects, groups, message queue |
| Lua embedding | `interpreter.{h,cpp}`, `scriptlib.{h,cpp}`, `lua_obj.h`, `function_array_helper.h` | ~1,600 | Registry refs, coroutines, weak table, parameter marshalling |
| Lua script API | `libcard.cpp`, `libduel.cpp`, `libeffect.cpp`, `libgroup.cpp`, `libdebug.cpp` | ~8,000 | **636 functions** (266 Card, 243 Duel, 61 Effect, 52 Group, 14 Debug); 57 yield sites |
| Game model | `card.{h,cpp}`, `effect.{h,cpp}`, `group.h`, `field.{h,cpp}`, `effect_constants.h`, `common.h` | ~10,000 | Queries, predicates, effect filtering |
| State machine | `processor.cpp`, `operations.cpp`, `playerop.cpp`, `processor_unit.h`, `processor_visit.cpp` | ~13,500 | **82 `field::process(...)` handlers** over a `std::variant` of ~84 unit types; ~207 explicit step jumps |
| Build and CI | `premake5.lua`, `meson.build`, `Android.mk`, `scripts/`, workflow | | MSVC (incl. XP toolset), MinGW, musl, macOS/iOS, Android |

Total: about 34,500 lines of C++17, plus Lua (C, submodule pinned at `6e22fedb`, not checked out in this working copy).

There are **no tests in the repository**. Correctness today is defined by the behaviour of the C++ binary against the external script corpus. This fact shapes the whole plan.

## 2. Goals and non-goals

**Goals**

1. An idiomatic Rust library crate, `ocgcore`, consumed directly by another Rust project. Idiomatic applies to the internals as well as the public API (conventions in 4.7). There is no C ABI.
2. Identical behaviour: for the same options, seed, cards, scripts and responses, the Rust core emits the same messages, query results, log calls and status codes as the C++ core. Messages and queries are typed in Rust; each type has an encoder to the C++ wire format, and the comparison is done on those bytes.
3. The Lua script API is unchanged, so the existing card script corpus runs unmodified.
4. No undefined behaviour reachable from scripts or from player responses.
5. The port can keep following upstream (`edo9300/ygopro-core`), which changes often for new cards.

**Non-goals for the first release**

- Rewriting Lua in Rust. Lua stays C; scripts depend on exact Lua semantics.
- A C ABI, a shared library, or support for the EDOPro client. Windows XP and i486 targets are dropped.
- A line-by-line translation. The C++ is the specification of behaviour, not of structure.
- Rule or behaviour fixes. Bugs are ported, logged, and fixed later in separate changes.
- Performance gains. The target is no regression above 10% in duels per second on the harness.

## 3. Strategy

**Parallel implementation, verified against the C++ core as an oracle.** The C++ core stays in the repository as the reference the Rust core is compared against, during the port and afterwards for upstream syncs.

Two alternatives were rejected:

- *Incremental mixed-language build (cxx / bindgen, file by file).* `card`, `effect`, `field`, `duel` and `interpreter` call each other in every direction and share mutable state through raw pointers. Every intermediate step would need a wide, throwaway FFI boundary over template-heavy headers. The cost is higher than the port.
- *Automatic translation (c2rust).* It handles C, not C++17 with templates, `std::variant` and lambdas.

**Idiomatic from the first line, behaviour-preserving throughout.** The code is designed as Rust: domain types, enums for states, `Option` and `Result`, modules by game concept. It is not translated first and cleaned up later, because that means writing the engine twice. What is preserved exactly is *observable behaviour*, and one rule protects it:

> Within any operation, the order of observable side effects is the same as in the C++: random numbers drawn, messages emitted, script functions called, ids allocated.

Everything else (names, file boundaries, data layout, control-flow shape) is free.

This has a cost against goal 5. An upstream diff no longer maps to Rust by position. Section 8 describes how the mapping is kept instead.

**Work proceeds in vertical slices.** Unported handlers and Lua functions are `todo!()` stubs that fail loudly. Each slice makes a larger class of duels run end to end and match the oracle.

## 4. Key design decisions

### 4.1 Lua binding: raw FFI with trampolines

All `unsafe` Lua access sits behind a small safe wrapper module, `script::lua`, with the raw C API underneath. The rest of the crate never sees a `lua_State`. `mlua` would be the idiomatic default, so Phase 2 starts with a two-day spike to test it against the list below; the plan assumes it fails at least one item and the crate carries its own wrapper. The core needs:

- integer registry references stored in game structs (`effect.condition`, `card.ref_handle`, ...),
- `lua_yieldk` with continuations from native functions (57 sites),
- manual coroutine threads keyed by function reference (`call_coroutine`),
- userdata that holds a handle which the core later overwrites with a "deleted" sentinel,
- the duel pointer in `lua_getextraspace`,
- exact error message text.

**Lua is compiled as C** by `build.rs` with the `cc` crate, from the existing `lua/src` submodule, with `luaconf-customize.h` force-included (keeps the api-check hook and the Android locale fix). Supporting 5.3–5.5 is not needed any more: the build pins one version.

**Error handling changes.** The C++ core builds Lua as C++ so that `luaL_error` unwinds as an exception and runs destructors (`check_lua_stack_unwinding`). In Rust, Lua errors and yields are `longjmp`s, and a `longjmp` over a Rust frame that owns values is undefined behaviour. The rule is therefore:

- Script-facing functions are ordinary typed Rust functions. Arguments are extracted by a `FromLua` trait and results pushed by `IntoLua`, so a function reads as its signature:
  `fn get_attack(cx: &mut ScriptCx, card: CardId) -> ScriptResult<i32>`.
  Optional and variadic script arguments are `Option<T>` and `Variadic<T>`. A function that must suspend returns `Suspend::then(|cx| ...)` instead of a value.
- A macro generates the `extern "C-unwind"` trampoline. It recovers the duel from the extra space, extracts the arguments, calls the function inside `catch_unwind`, lets every Rust value drop, and only then calls `lua_error` or `lua_yieldk` as its last action.
- The wrapper exposes only non-raising calls. Raising ones (`luaL_checkstack`, `lua_gettable` with metamethods, `luaL_ref` on allocation failure) are replaced by checking variants that return `Result`, or by raw access.
- Rust→Lua calls always go through `lua_pcall` / `lua_resume`, as `interpreter::call_lua` already does.
- A Rust panic never crosses a Lua C frame: trampolines catch it and turn it into a Lua error. Once back in Rust, the public API reports it as an `Err`.

`LUA_FUNCTION` / `LUA_STATIC_FUNCTION` / `LUA_FUNCTION_ALIAS` and the `__COUNTER__` registration trick become one registration macro per library that lists script name → Rust function and generates the trampolines.

The `FromLua` implementations replace `lua_get<T>` / `check_param<T>`. Their conversion rules (integer truncation to `u8`/`u16`, float rounding, boolean leniency, defaults) must match `scriptlib.h` exactly, because scripts rely on them.

### 4.2 Object model: arenas and typed ids

`card*`, `effect*`, `group*` become `CardId`, `EffectId`, `GroupId`.

| C++ | Rust |
|---|---|
| `unordered_set<card*> cards`, never freed before duel end | `Vec<Card>`, `CardId` = index |
| `unordered_set<effect*> effects`, freed by `delete_effect` | generational slot map, `EffectId` |
| `unordered_set<group*> groups`, freed by Lua `__gc` | generational slot map, `GroupId` |
| `lua_obj` base class + `LuaParam` tag | `enum ObjRef { Card(CardId), Effect(EffectId), Group(GroupId), Deleted }` stored in the userdata |
| `owned_lua<group>` (ref-count that pins the Lua object) | `PinnedGroup`, a ref-counted handle whose `Drop` pushes the id onto a shared release queue; the script layer drains the queue at safe points. No manual release calls |
| `card_set = std::set<card*, card_sort>` (ordered by `cardid`) | `CardSet`, a newtype over `BTreeSet<CardId>`; `CardId` order equals `cardid` order |
| `effect_container = multimap<u32, effect*>` + `effect_indexer` of iterators | `BTreeMap<(code, insertion_seq), EffectId>` + `HashMap<EffectId, (code, insertion_seq)>`; preserves the multimap's insertion order among equal keys |
| `std::list<chain>`, `std::list<tevent>`, `std::list<processor_unit>` | `VecDeque`; sites that keep iterators across mutation are rewritten with indices or `retain` |
| `ProgressiveBuffer returns` (untyped scratch bytes for answers) | `enum Answer { Int(i32), Cards(Vec<CardId>), Zones(..), ... }` set by the selection that produced it |
| `int32_t` used as boolean, `TRUE` / `FALSE` | `bool` |
| null pointers, `PLAYER_NONE`, `0` as "no function" | `Option<CardId>`, `Option<Player>`, `Option<FnRef>` |
| out-parameters (`card_set* cset`, `uint32_t* list`, `int32_t* should_continue`) | return values and small result structs |

### 4.3 Ownership and borrowing

In C++ a `card` method reaches the field, the field reaches the interpreter, the script calls back into `Duel.*`, which mutates the field while `field::process` is still on the stack. The Rust design has to make that legal rather than hide it.

- `Duel` owns two parts: `State` (cards, effects, groups, field, chains, processor queue) and `Script` (the Lua state and reference tables).
- Pure reads are methods on `&State` or on light view types (`state.card(id).controller()`); they can be combined freely with iterators.
- Anything that may evaluate an effect's script function needs both parts and is a method on `&mut Duel` (`duel.attack_of(card)`). In this engine that is most rule queries, because effect values are often Lua functions. The type signature therefore tells the reader whether a call can run script code, which the C++ never did.
- No borrow into `State` is held across a call that can reach Lua; ids are collected first (`let hand: SmallVec<_> = state.hand(p).collect()`).
- Each Rust→Lua call lends `&mut Duel` to the script layer for its duration; script functions receive it back as `ScriptCx`. The parent borrow is unused while the child is live, so this is sound, and the unsafe part is confined to `script::lua`.
- `Rc<RefCell<...>>` is not used: re-entrancy is normal here and would become runtime panics.

**Audit item.** Where the C++ iterates a `std::set` or `multimap` that a script can modify during the loop, collecting ids first changes which elements are visited. Each such loop is classified while porting: (a) cannot be modified, collecting is safe; (b) can be modified, the C++ visiting order is reproduced with a cursor that re-looks-up after each call. Class (b) sites get a comment and a targeted test.

### 4.4 The processor state machine

The C++ engine is a stack of resumable procedures: 82 `process` handlers, each a `switch` over a numeric `step`, with ~207 jumps written as `arg.step = N`. The Rust form:

- `enum Process { Draw(Draw), Summon(Summon), SelectCard(SelectCard), ... }`, one variant per procedure.
- Each procedure is a struct of its inputs plus **its own state enum with named states that carry the data live in that state**, replacing numeric steps and fields that are only meaningful in some steps:

  ```rust
  enum DrawState { Start, RaiseEvents { drawn: CardSet }, Done }
  ```
- A `Procedure` trait: `fn step(&mut self, duel: &mut Duel) -> Flow`, with
  `enum Flow { Continue, Await, Finished, Replaced }`. `Await` replaces the `needs_answer` constant; `Replaced` covers the three places where the running procedure is parked elsewhere (`core.reserved`, `recover_damage_reserve`).
- The scheduler pops the front procedure by value, steps it, and pushes it back unless finished; sub-procedures queued during the step run first. This is the same order as `processor_visit.cpp`, and popping by value gives `&mut Duel` and `&mut self` without aliasing.
- Sub-procedure results are typed (`Answer`, see 4.2) and read by the state that asked for them.
- Long handlers are split into one method per state. A jump is an assignment of the next state.
- For debugging against the oracle, every state enum implements `fn upstream_step(&self) -> u16`, the C++ step number it corresponds to. The process trace (6.1) is printed in those terms on both sides.

`async` was considered for these procedures and rejected: procedures are moved, parked and inspected by other code (`core.reserved` is downcast to `DamageStep`), which pinned futures do not allow.

### 4.5 Determinism

- RNG: `Xoshiro256**` and `get_next_integer` (rejection sampling) are ported bit for bit. The shuffle in `field::shuffle` is hand-written Fisher–Yates over `get_next_integer`; it does not use `std::shuffle`, so it ports exactly.
- Integer behaviour: C++ relies on implicit narrowing (MSVC warning 4244 is disabled) and on wrap-around. Domain types remove most of it (a `Player` cannot be 7). Where a script-supplied number is narrowed, the conversion lives in one place, the `FromLua` impl, and truncates as C++ does. Arithmetic that can overflow in C++ uses `wrapping_*` or `saturating_*` chosen to match; test builds keep overflow checks on to find the places that need a decision.
- Wire encoding is explicit little-endian, in one module (`wire`), instead of `memcpy` of native integers.
- **Pointer-ordered containers.** 18 declarations key a container by `card*` or `effect*` (`std::set<effect*>`, `std::map<effect*, chain>`, `std::set<std::pair<effect*, tevent>>`, several `unordered_*`). Their iteration order depends on allocation addresses. If that order is observable, the C++ core is already non-deterministic across runs. Phase 0 measures this (see 6.1). In Rust these become id-ordered containers, and the oracle build is patched to the same order if a difference is observable.

### 4.6 Public API

```rust
pub trait Host {
    fn card_data(&mut self, code: CardCode) -> CardData;
    fn load_script(&mut self, name: &str) -> Option<Cow<'_, [u8]>>;
    fn log(&mut self, kind: LogKind, message: &str) {}
}

impl<H: Host> Duel<H> {
    pub fn builder(host: H) -> DuelBuilder<H>;       // seed, flags, players, cards
    pub fn advance(&mut self) -> Step<'_>;
    pub fn respond(&mut self, response: Response) -> Result<(), InvalidResponse>;
    pub fn view(&self) -> FieldView<'_>;             // typed queries
}

pub enum Step<'a> {
    Messages(&'a [Message]),
    Awaiting { player: Player, request: &'a Request },
    Finished(Outcome),
}
```

- Messages, requests, responses and queries are enums and structs. `Message::encode` / `Response::decode` in the `wire` module produce and read the C++ byte format; the harness uses them, and so can a network layer.
- Creation goes through a builder, so a duel cannot be advanced before its cards are added (`OCG_StartDuel` disappears as a separate step).
- The host returns script source instead of calling back into the duel, which removes the re-entrant `OCG_LoadScript`.
- Errors are `thiserror` enums. Nothing panics on bad input from scripts or players.
- `Duel` is `Send`, not `Sync`. `Drop` closes the Lua state.
- Licence stays AGPL-3.0-or-later, which also binds the project that links this crate. Files derived from the C++ keep the original copyright lines.

### 4.7 Conventions for idiomatic code

| Topic | Rule |
|---|---|
| Domain values | Newtypes and enums: `Player`, `Phase`, `Position`, `CardCode`, `Zone`, `Sequence`, `SummonType`. No bare `u8` / `u32` in signatures |
| Flag sets | `bitflags` types: `Location`, `Reason`, `CardType`, `Attribute`, `Race`, `EffectFlags`, `Status`, `Timing`, `Category`, `ResetFlags`. Script-facing integer values are unchanged; conversion happens at the script boundary |
| Effect codes | `EffectCode` newtype with associated constants (scripts can register arbitrary codes, so it is not a closed enum) |
| Absence and failure | `Option` and `Result`; no sentinels, no `0` as null |
| Collections | Iterators and adapters over index loops; return collections instead of filling out-parameters; newtypes (`CardSet`, `EffectIndex`) with methods rather than exposed containers |
| Structure | Modules by game concept, not by C++ file. No function over ~100 lines; large handlers split per state |
| Visibility | Fields private by default; invariants (zone occupancy, a card's location matching the list that holds it) enforced inside `field` |
| Unsafe | Only in `script::lua`; `#![forbid(unsafe_code)]` everywhere else; every block has a safety comment |
| Tooling | `rustfmt`, `clippy::pedantic` with a short documented allow-list, rustdoc on every public item, `#[must_use]` on results |
| Traceability | Each function derived from the C++ has a doc line `Upstream: field::get_useable_count` (see section 8) |

Constants are generated from the three C++ headers by a script, into the `bitflags` and newtype definitions, so no value is typed by hand.

## 5. Target layout

```
Cargo.toml                 workspace
crates/ocgcore/
  build.rs                 compiles lua/src as C
  src/
    lib.rs                 public API: Duel, DuelBuilder, Host, Step
    types/                 Player, Location, Position, Phase, Reason, flags (generated values)
    message/               Message, Request, Response, queries
    wire/                  encode/decode to the C++ byte format
    rng.rs
    card/                  Card, CardState, stats, predicates, relations, counters
    effect/                Effect, EffectIndex, filtering, count limits, reset
    group.rs
    field/                 zones, players, movement, link/column geometry
    chain/                 Chain, events, activation, resolution
    engine/                scheduler, Process, Flow, Procedure
      turn.rs summon.rs special_summon.rs battle.rs movement.rs
      selection.rs announce.rs adjust.rs cost.rs control.rs ...
    script/
      lua/                 the only unsafe module: state, refs, coroutines, trampolines
      convert.rs           FromLua / IntoLua
      api/{card,duel,effect,group,debug}.rs   the 636 script functions
crates/ocg-harness/        differential driver, random player, deck and puzzle loaders (dev only)
oracle/                    the C++ core and its build recipe
docs/upstream-map.md       C++ function -> Rust item (generated)
```

## 6. Verification

### 6.1 Differential harness (built first, before any port code)

A Rust binary that links the Rust core as a crate and loads the C++ oracle through its C API with `dlopen`. Both sit behind one `Core` trait, so every driver runs against either.

Inputs:

- **Card database and scripts**: ProjectIgnis `BabelCDB` (SQLite, read with `rusqlite`) and `CardScripts`, pinned by commit.
- **Random player** (main source of games): parses each `MSG_SELECT_*` and answers pseudo-randomly from its own seeded RNG, sometimes with an invalid answer to exercise `MSG_RETRY`. Two things make it useful rather than shallow:
  - *Real decks.* It plays `.ydk` deck lists, not random piles, so combos actually resolve. Sources: the `deck/` folder of any EDOPro install, and public deck-list sites; a few hundred lists across archetypes and eras is enough.
  - *Biased choices.* It prefers activating and summoning over passing, and says yes to optional effects most of the time. Otherwise most duels end with nothing happening.
- **Puzzles**: single-player puzzle scripts (ProjectIgnis publishes a set) that build a field through the `Debug` library. They need little of the engine and are the first end-to-end tests.
- **Hand-written scenario scripts** for whatever the coverage report (6.2) shows the above never reach.
- **Replays, optional.** EDOPro can save a `.yrpX` file after each duel into its `replay/` folder; the file holds seed, options, decks and every response. There is no public bulk archive that I know of, so the plan does not depend on them. If you play some duels yourself (or against the bundled bot) they are a cheap addition: real games reach interactions a random player rarely finds.

Compared after every advance: status, the encoded message buffer, the encoded field query, periodic location queries for every location, and the sequence of log calls.

**Process trace.** The oracle build carries one small patch in `processor_visit.cpp` that logs `(unit index, step)` for every dispatch, behind a define. The Rust core logs the same pair through `upstream_step()` (4.4). When message streams differ, the first differing trace line names the handler and step.

**Oracle self-check.** Before porting, run the C++ core twice per input with address-space randomisation on and compare. Any difference is pre-existing non-determinism (see 4.5) and must be understood first, otherwise it will later look like a port bug.

### 6.2 Other checks

- Unit tests for the pieces that can be tested alone: RNG vectors, wire encoding, `FromLua` conversions, `EffectIndex` ordering, response validation.
- A coverage report listing which of the 82 handlers × steps and which of the 636 Lua functions the corpus reached. Unreached items get a hand-written puzzle script.
- Fuzzing (`cargo-fuzz`) of `Response::decode` and of responses at every request: no panic, no hang.
- Property tests (`proptest`) on field invariants: after any accepted response, every card's recorded location matches the list that holds it and zone occupancy is consistent.
- AddressSanitizer build of the Rust core plus Lua over the corpus. (Miri cannot run code that calls into C.)
- The lint and `forbid(unsafe_code)` rules from 4.7 run in CI from Phase 1.

## 7. Phases

Effort figures are rough, for one engineer who knows both languages and the engine. They are higher than a literal translation would need, because every handler is redesigned as a typed state machine rather than transcribed. Each slice ends with a review against 4.7, so idiom debt is not carried forward.

### Phase 0 — Preparation (1–2 weeks)

- Check out the Lua submodule; record the Lua version it pins.
- `devenv.nix`: enable `languages.rust`, add `premake5` or `meson`, a C++ compiler, `sqlite`.
- Build the C++ core as `oracle/libocgcore.so`, with the trace patch.
- Build the harness against the oracle alone. Assemble the corpus. Run the oracle self-check.
- Settle the open decisions in section 9.

*Exit:* the random player and puzzles run on the oracle; self-check results are written down.

### Phase 1 — Foundations (2–3 weeks)

Workspace, lint configuration, the `types` module and its generator, `rng.rs`, `message` and `wire` (every message, request and response type with encoder/decoder), the `Host` trait and `DuelBuilder` wired to a `Duel` that does nothing yet.

*Exit:* the crate links into the harness; RNG vectors match the oracle; every message type round-trips, and decoding then re-encoding oracle output from Phase 0 reproduces it byte for byte.

### Phase 2 — Script layer (3–4 weeks)

`mlua` spike (4.1). `build.rs` for Lua; `script::lua` safe wrapper; trampoline and registration macro; `FromLua` / `IntoLua`, `Variadic`, `Suspend`; object registry (strong refs, weak-value table, deleted sentinel, `PinnedGroup`); everything `interpreter.cpp` does: object registration, script loading, typed calls into script functions (condition, filter, value, operation), coroutines, stack traces, GC steps.

*Exit:* scripts load; a test library with a few native functions exercises errors, yields with continuations, coroutine resume, group collection by the Lua GC, and panic containment.

### Phase 3 — Data model (3 weeks)

`Card`, `CardState`, `Effect`, `Group`, `Chain`, `Event`, player and field state, arenas, the collection newtypes from 4.2, the `engine` scheduler with `Process`, `Procedure` and `Flow`. Behaviour: card placement and movement with their invariants, and typed queries with their wire encoding. This phase fixes the type design the rest builds on, so it ends with a design review before Phase 4 starts.

*Exit:* after adding full decks, every query matches the oracle (with card scripts stubbed out on both sides).

### Phase 4 — Slice 1: cards with effects exist (4 weeks)

Script API for Effect (61), Group (52), Debug (14) and the part of Card needed by `initial_effect` and common filters; effect registration on cards and field; `EffectIndex`; effect filtering (`filter_effect`, `is_affected_by_effect`).

*Exit:* every script in `CardScripts` loads and runs `initial_effect` without error on both cores with identical logs; puzzle setups produce identical query output.

### Phase 5 — Slice 2: a turn runs (4 weeks)

Procedures `Startup`, `Turn`, `Draw`, `PhaseEvent`, `PointEvent`, `Adjust`, `RefreshLoc`, the idle and battle command selections and the generic selections from `playerop.cpp` (20 handlers); zone and location queries; event raising.

*Exit:* duels between decks of Normal Monsters that only pass turns match the oracle until deck-out.

### Phase 6 — Slice 3: summon, set, battle (5 weeks)

`SummonRule`, `MonsterSet`, `SpellSet`, `FlipSummon`, `ChangePos`, `BattleCommand`, `DamageStep`, `ForcedBattle`, `Destroy`, `Release`, `SendTo`, `MoveToField`, `Damage`, `Recover`, tribute selection, and the card predicates they call (`is_summonable`, `is_destructable*`, stat getters with effect application).

*Exit:* random-player duels with Normal Monster decks match the oracle.

### Phase 7 — Slice 4: chains and effects (7–8 weeks)

`AddChain`, `SolveChain`, `SolveContinuous`, `QuickEffect`, `IdleCommand`, `ActivateEffect`, `ExecuteCost/Target/Operation`, `SelectChain`, `SortChain`, replacement effects (`DestroyReplace`, `ReleaseReplace`, `SendToReplace`, `OperationReplace`), the bulk of the Duel (243) and Card (266) script API.

*Exit:* at least 80% of random-player duels with real decks match; the rest fail only on `todo!()`.

### Phase 8 — Slice 5: everything else (6 weeks)

Special summon procedures (`SpSummonRule`, `SpSummon`, `SpSummonStep`, group variants), Xyz overlay, Link zones and extra-link checks, Pendulum zones, Fusion selection, counters, control change, equip, self-destroy and unique checks, trap-monster adjust, coin and dice, rock-paper-scissors, announce handlers, tag and relay (`RefreshRelay`, `tag_swap`), deck sorting.

*Exit:* zero `todo!()`; all puzzles, scenario scripts and a 100,000-duel random-player run match.

### Phase 9 — Hardening and release (2–3 weeks)

- Long random-player runs (target: 1 million duels without divergence), response fuzzing, sanitizer runs.
- Close the coverage gaps: every handler step and Lua function reached at least once, or listed as unverified.
- Benchmarks against the oracle; fix regressions above 10%.
- CI: `cargo test` plus a short differential run on the platforms your project targets. The premake, meson, Android and deploy scripts are not carried over.
- Integrate into the consuming Rust project; adjust the public API from real use.
- Move the C++ sources to `oracle/` (still needed for upstream syncs) and remove the old build files from the root.
- Final pass against 4.7: public docs complete, lints clean, no function over the size limit, `unsafe` only in `script::lua`.

### Phase 10 — After parity

- Upstream sync routine (section 8).
- API refinements driven by the consuming project.
- A thin C ABI wrapper crate, only if a C consumer ever appears.

**Total: roughly 9–10 months for one engineer**, about half of it in phases 6–8.

## 8. Following upstream

Idiomatic structure means an upstream diff cannot be applied by position, so the link between the two code bases is kept explicitly.

- **Traceability tags.** Every Rust function derived from C++ carries `/// Upstream: <qualified C++ name>` (and the step numbers, for engine states). A script collects them into `docs/upstream-map.md` and fails CI if a C++ function in the oracle has no Rust counterpart or exemption.
- **Sync routine.** For each batch of upstream commits: merge into `oracle/`; list the changed C++ functions from the diff; look up their Rust items in the map; make the equivalent change; run the differential harness, which now compares against the updated oracle. `UPSTREAM_SYNC.md` records the last synced commit and any deliberate differences.
- **What upstream changes look like.** Most commits add or adjust a script function, a constant, or a condition inside one handler. Those stay cheap. Structural upstream refactors are the expensive case and are handled one by one.
- The oracle stays in the repository permanently: it is how a synced change is verified.

## 9. Decisions taken

1. **Old Windows targets (XP, i486):** dropped.
2. **Tracking upstream:** required. The C++ oracle is kept, and every Rust item is tagged with its upstream origin (section 8).
3. **Consumer:** another Rust project. No C ABI; Rust-native public API (4.6).
4. **Replays:** no corpus available. Verification rests on the random player with real decks, puzzles and scenario scripts; replays are an optional extra (6.1).
5. **Idiomatic Rust:** required for internals and API, from the start rather than as a later refactor (sections 3 and 4.7). Costs: about two more months, and upstream syncs go through a mapping instead of a side-by-side read.

## 10. Main risks

| Risk | Effect | Mitigation |
|---|---|---|
| Hidden dependence on pointer or hash iteration order | Oracle and port diverge with no bug on either side | Oracle self-check in Phase 0; id-ordered containers; patch the oracle to match |
| Loops that scripts mutate while they run | Subtly different visiting order | Per-loop classification (4.3), targeted tests |
| `longjmp` across Rust frames | Undefined behaviour, leaks | Trampoline rule, non-raising FFI wrapper, sanitizer runs |
| Narrowing and overflow differences | Wrong values in rare cases | Conversions centralised in `FromLua`, overflow-checked test builds, random player |
| No replay corpus: rare interactions never reached by random play | Unverified code ships | Real deck lists and biased choices in the random player; handler × step and Lua-function coverage report; hand-written scenario scripts |
| Upstream moves during the port; structure no longer mirrors C++ | Rework, missed changes | Batched syncs, traceability tags and generated map with a CI completeness check |
| Redesigned control flow reorders an observable side effect | Divergence from the oracle | The ordering rule in section 3; process trace in upstream step numbers; differential run on every slice |
| Type design from Phase 3 turns out wrong late | Wide rework | Design review at the end of Phase 3; first slices are small and exercise every core type |
| Size of `processor.cpp` and `operations.cpp` (11,400 lines of step machines) to redesign | Schedule | One procedure at a time behind the `Procedure` trait; process trace pinpoints divergences |
