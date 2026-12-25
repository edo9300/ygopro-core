# Rust port status

Branch `rust-port`. Plan: `RUST_PORT_PLAN.md`. This file records what is true *now*;
keep it current with every slice.

> **Historical record.** The C++ core (`oracle/`) and everything that depended on it (the differential harness, `tools/check_constants.sh`, `tools/check_upstream_coverage.py`, `docs/upstream-coverage.md`) were removed after the port reached the point where it no longer needed a reference. References below to the oracle, `oracle/build.sh` or those tools describe how the port was verified at the time; the sources are in git history (the commit before the one that removed `oracle/`). 

Reproduce the environment:

```
git submodule update --init lua/src      # Lua 5.4.8 (pinned)
tools/fetch_corpus.sh                    # CardScripts + BabelCDB at pinned commits
cargo test --workspace
```

## Verified against the C++ oracle (byte/string identical)

| Area | How |
|---|---|
| All 774 constants (`types/constants.rs`) | `tools/check_constants.sh` (C++ compiler vs generated Rust) |
| RNG stream incl. `get_next_integer` ranges | 300 `Duel.GetRandomNumber` draws vs `Xoshiro256StarStar::next_in_range` |
| Script argument errors (`Int`/`boolean`/`Group`/`Effect` names, count check, position prefix) | `parameter_errors_are_identical_in_oracle_and_rust` |
| `load_script` error text, `check_action_permission` | `action_guard_message_and_load_errors_match_the_oracle` |
| Lua sandbox: which globals/libs exist, members of string/table/math | `sandbox_globals_match_the_oracle` |
| Message framing/decoding on real oracle output (lossless) | `oracle_is_deterministic_for_a_seed` |
| Starting-state queries: 400 random script-free cards over DECK/HAND/MZONE/SZONE/GRAVE/REMOVED/EXTRA, card/location/field queries, 3 flag sets (672 buffers) byte-identical | `starting_state_queries_match_the_oracle` |
| The opening: Startup, initial draws, Turn 1 to Main Phase 1, draw/standby phases (7 flag sets x 15 random effect-free decks), the chain windows after draws, and the `SELECT_IDLECMD` content (summon/set lists), call by call; plus field/hand queries at the first idle prompt | `the_opening_up_to_the_first_prompt_matches_the_oracle` |
| Ending the turn from the idle prompt (EP answer, opponent chain window, End Phase, turn change, next draw) for up to 12 turns, incl. no-standby, inverted-priority and 2-draw rules | `turns_ending_at_the_idle_prompt_match_the_oracle` |
| Shuffle the hand and set Spells/Traps from the idle prompt (SELECT_PLACE, MSG_MOVE, MSG_SET, chain windows, hint timing), 227 sets over random decks; field/hand queries at the end. Card scripts are hidden from both cores in these tests so real Spells/Traps (all scripted in the corpus) are inert | `summoning_and_setting_matches_the_oracle` (also covers normal Summon and monster Set without tributes, incl. face-up-defense option and unlimited summons; ~750 actions) |
| Reposition (face-up attack/defense) and Flip Summon from the idle prompt (`ChangePos`, `FlipSummon` units, MSG_POS_CHANGE/FLIPSUMMONING/FLIPSUMMONED); ~190 actions | `summoning_and_setting_matches_the_oracle` |
| Advance Summon and Advance Set (SelectTribute/SelectTributeP, Release, SendTo with release reasons, Pendulum-to-Extra-Deck rule on leaving the field); 56 tribute prompts, only when the Summoner's field is not full | `summoning_and_setting_matches_the_oracle` |
| Entering the Battle Phase (BattleCommand, SelectBattleCmd with the attackable/direct-attack lists), leaving it for Main Phase 2 or the End Phase, Main Phase 2 idle prompt; 331 battle prompts. Attacks are ported too: target selection, direct attacks, flipping a face-down target, the Damage Step with its chain windows, `calculate_battle_damage`, MSG_BATTLE/MSG_DAMAGE, battle destruction (incl. Pendulums to the Extra Deck), the win check on LP (91 attacks, 66 damage events; the test stops at the first MSG_WIN because the oracle keeps re-announcing it at every adjust) | `summoning_and_setting_matches_the_oracle` |
| Win by deck-out (`overdraw` + Adjust win check) and `adjust_all` at every ported site, so MSG_WIN is announced at the same call as the oracle | `drawing_from_an_empty_deck_loses_like_the_oracle` |
| Typed `Duel::advance` (messages decoded to `Message`, `Awaiting(player)` after the prompt's messages) up to the first prompt | `typed_advance_carries_the_oracle_messages` |
| End-phase hand-limit discard (SelectCard with all response encodings parsed, SendTo to the Graveyard incl. tokens) and Field Spell replacement via SendTo; 111 discards, 17 replacements | `the_end_phase_hand_limit_discard_matches_the_oracle`, `summoning_and_setting_matches_the_oracle` |
| Oracle determinism across processes (ASLR on): 3 seed sets x 4 processes give identical transcript hashes | `oracle_transcripts_are_identical_across_processes` (`oracle_run` bin) |

## Fork extensions (md fork of ocgcore)

`oracle/` now carries the md fork's patches (stat-change handler, `QUERY_CANNOT_ATTACK`, summon type appended to
`MSG_SUMMONING` / `MSG_SPSUMMONING` / `MSG_FLIPSUMMONING`), so `oracle/build.sh` builds the patched core and every oracle test
compares the port with it. The port implements the same three: `Duel::set_stat_change_handler` (raised before each message
is created, via the `emit!` macro, and at the end of `process`; `Card::stat_reported` is reset in `Field::add_card` /
`remove_card`), `QUERY_CANNOT_ATTACK` in the card query, and the `u32` summon type after the place in the three messages.

| Area | How |
|---|---|
| Stat-change events (order, message serials, baseline on entering the zone) of both cores, every scenario of every `run_full` test, call by call | `tests/common/mod.rs` (`run_full`), `fork_extensions_vs_oracle.rs` |
| `QUERY_CANNOT_ATTACK` (`EFFECT_CANNOT_ATTACK`, `ATTACK_DISABLED`, `FORBIDDEN`; face-up/face-down, attack/defense, hand) | all location queries at every prompt use flags `0x07ffffff`; `fork_extensions_vs_oracle.rs` |
| Summon type on the three summon messages | every summon / special summon / flip scenario (the messages are compared byte for byte) |
| Own procedure on `MSG_SPSUMMONING` (md A1): a `u32` after the summon type, which of the card's own `EFFECT_SPSUMMON_PROC` effects (owner is the card, from 1, registration order) summoned it at the summon-rule site, 0 at the effect and group sites; port only (no oracle side) | ocg-harness transcripts re-recorded (outcomes unchanged, the hashes of the decks with Special Summons change, vanilla unchanged); md-session `procedure_effect` |
| Summoner on the three summon messages (md): one byte at the end of `MSG_SUMMONING` / `MSG_SPSUMMONING` / `MSG_FLIPSUMMONING`, the card's `summon_player` (2 if none); differs from the controller for a summon to the opponent's field; port only | ocg-harness transcripts re-recorded (outcomes unchanged, every hash changes: all decks summon); md-session `summoner` tests |
| Player query (`Duel::query_player`, `OCG_DuelQueryPlayer`): `IsPlayerCanSummon` / `CanPlayerSetMonster` / `IsPlayerCanSpecialSummon` and the Normal Summons left; read-only, port only (no oracle side) | `the_player_query_reads_the_player_effects`, `a_duel_runs_through_the_c_abi`; md-session `the_player_query_does_not_change_the_duel` |
| Player query, additional summon (md): `PlayerQuery::extra_summons`, 1 while this turn's `EFFECT_EXTRA_SUMMON_COUNT` summon is unused and a hand / Monster Zone card of the player is affected by one; `OCG_DuelQueryPlayerEx(duel, team, out, n)` writes the five words (the four-word `OCG_DuelQueryPlayer` is unchanged); port only | `the_player_query_reads_the_player_effects`, `a_duel_runs_through_the_c_abi`; md-session `player_query` |
| `QUERY_EFFECT_FLAGS` (`0x08000000`, md A9): a `u32` of the md client's card info status icons (`api::card_flags`: negated or `EFFECT_CANNOT_TRIGGER`, revive limit unmet in GY / banished / S&T Zone, last move as Fusion / Synchro Material, cannot attack, temporarily banished, disclosed hand card, destroyed by battle); read-only, written only when asked; port only | `the_effect_flags_query_follows_the_card_state`; md-session `effect_flags` |
| `MSG_BATTLE_STEP` (id 200, md): one `u8` at the Battle Phase steps the upstream messages leave unmarked: Damage Step before damage calculation (2), damage calculation (3), after damage calculation (4), end of the Damage Step (5), End Step (6); port only | ocg-harness transcripts re-recorded (every outcome unchanged; every hash changes: each golden duel attacks); `every_typed_id_has_a_distinct_variant`; md-session `battle_steps` |
| Hand place query (md A17, `Duel::query_hand_place`, wasm `OCG_DuelQueryHandPlace`): while a player answers `MSG_SELECT_IDLECMD`, the `MSG_SELECT_PLACE` flag a hand card's command (response value `kind | index << 16`; Normal Summon, Special Summon by procedure, monster Set, Spell / Trap Set, activation) would carry (and a `MSG_SELECT_BATTLECMD` activation, kind 0), with how it relates to the prompt (`HandPlaceKind`: exact; fixed zone, no prompt; superset over Tribute candidates or several ways; from the current field when a script runs first). The move step's flag is computed by the same functions (`place_zone_count`, `pzone_place_flag`, `encode_place_flag`, `symbolic_destination`), the count options by `summon_count_choices`; read-only; port only | `PLACEQ=1 duelbench golden check` (`the_hand_place_query_matches_the_place_prompts`, ignored: needs `corpus/`): transcripts unchanged with every hand command queried at every idle and battle prompt, each chosen command's place prompt compared; `a_duel_runs_through_the_c_abi` |

`EFFECT_UNSTOPPABLE_ATTACK` (code 404, a single effect) is now admitted by the effect-support gate (its consumers in battle were
already ported). Upstream creates `MSG_MOVE` before the card changes place and fills it in afterwards; the port builds it
afterwards, so the move sites call `Duel::begin_msg` (report + number) at the point upstream creates the message.
Other sites that build a message after the state change are not audited beyond what the scenarios cover.

## Harness (oracle side)

- `Core` trait, prompt decoder, seeded biased `Responder` (idle, battle, place, position, card,
  chain, yes/no), `play()` driver, vanilla-deck duel builder.
- Vanilla duels play to `MSG_WIN` on the oracle (~500-600 responses); 25 seeds finish with no
  `MSG_RETRY` and no logged errors. Hosts stop at `MSG_WIN`: the core keeps running turns after it.
- Caveat: vanilla decks have no effects, so the cross-process self-check exercises few of the
  pointer-ordered containers. Repeat it with real-effect decks before trusting it fully.

## Verified only by our own tests (not compared with the oracle)

- Native-function trampoline: error/yield/panic drop order, coroutines, yields with continuations
  (chained, erroring), resume values, yield outside a coroutine, stack-overflow safety.
- Context lending (`State::lend`, `Cx::context`, `Cx::exec`): nested native->Lua->native re-entry,
  nested lends, restore on panic, wrong-type/no-context.
- Object registry: userdata payload, deleted marker, weak group table, pin/unpin, `__gc` queue.
- `load_card_script` class-table construction.
- Typed `Message` variants round trip (8 of ~95 message types typed; the rest are `Raw`).
- `Host` / `DuelBuilder` validation.

## Not started

Effects, groups, chains (Phases 3-4, 7), most of the processor (Phases 5-8: only Startup, Turn up to
Main 1, Draw, PhaseEvent/PointEvent/QuickEffect/SelectChain and SelectIdleCmd's prompt exist; they are
the effect-free paths), answering `SELECT_IDLECMD` except End Phase (six-step Battle Step / single-chain Damage Step flags, replays and attack cancelation, face-down-attack reposition prompt, tribute selection with a full field via SelectUnselectCard, optional tributes via SelectYesNo, battle phase panic with `unimplemented!`) the 636 script functions, typed `Duel::advance` beyond the prompts covered so far
(is `todo!()`; the byte-level `start`/`process`/`respond`/`take_messages` API is what the harness uses), `Core` impl for the Rust duel, trace patch.
Done so far in the data model: `Card` (effect-free getters), `Field` placement (`add_card`, sequences,
zone conflicts), `Duel::new_card` + card/location/field queries. Scripted cards are rejected
(`BuildError::ScriptedCard`, alias-aware via `card::script_code`) until effects exist.

## Known gaps / debts

- Typed `FromLua`/`IntoLua`, `Variadic` and `lua_fn!` exist (`script/lua/typed.rs`, own tests only);
  `CardId`/`EffectId`/`GroupId` arguments exist (kind check, deleted-object error, optional form);
  object results (`Cx::push_object`) and `State::register_library` exist; the library function tables themselves are not written.
- `Cx::exec` is the only re-entry point so far; typed calls (condition/filter/value/operation)
  that a native makes into Lua still need writing and will go through the same borrow rule.
- Oracle self-check across separate processes with ASLR is not done (same-process only).
- No trace patch in the oracle yet.

## Next

1. Native-function contract, remaining: `Duel` owns a Lua `State`, `Duel::load_script` runs scripts, every card gets a Lua object (own unit tests only); the duel is lent to natives through `DuelHandle`/`DuelAccess` (`Duel::run_script`), and `Debug.Message` is the first ported library function (unit-tested; `Debug.Message` of tables/userdata prints a placeholder because `__tostring` could raise); `Group.CreateGroup/FromCards/GetCount/Clone/KeepAlive/DeleteGroup` are ported (unit-tested; groups collected by Lua are not yet freed, table arguments to CreateGroup are not yet accepted); effects exist as `EffectData` with Lua objects, and `Effect.CreateEffect/SetDescription/SetCode/SetRange/SetTargetRange/SetAbsoluteRange/SetType/SetProperty/SetCategory/SetHintTiming/GetCode/GetRange/GetTargetRange/GetType/GetProperty/GetOwner` are ported (unit-tested; `effect_owner` is PLAYER_NONE because `core.reason_player` is not ported); `SetCondition/SetTarget/SetCost/SetOperation/SetValue/SetOwnerPlayer/GetDescription` too (registry references; `SetValue` of a number outside 32 bits raises an explicit not-supported error; effect function refs are never released when an effect is freed); `SetLabel/GetLabel` (table or stack arguments via `Cx::for_each_table_or_stack`); `GetCategory/GetFieldID/GetHintTiming/GetHandler/GetOwnerPlayer/GetHandlerPlayer/IsHasProperty/IsHasCategory/IsHasType` (`GetHandler` is nil until registered; no `real_handler` since chains are not ported; `GetHandlerPlayer` on an unregistered effect segfaults upstream and returns PLAYER_NONE here); `GetCondition/GetTarget/GetCost/GetOperation/GetValue` (registry values via `Cx::push_ref`); `SetCountLimit/GetCountLimit/SetReset/GetReset` (stored only; registering oath and count-limit effects now works (`effects.oath/rechargeable/pheff/cheff` are filled; client-hint and copy-inherit effects still raise not-supported); a `{code}` table with a non-numeric element reads as 0 where upstream raises); `Effect:Clone` (unregistered copy, duplicated function refs; the majestic-copy variant is core-only and not ported); `SetLabelObject/GetLabelObject` (registry reference to a card, effect, group or table; nil clears; anything else raises the upstream parameter error; the reference is not released when an effect is freed); `Group` mutation, iteration and comparison (`AddCard/Merge/RemoveCard/Sub/GetFirst/GetNext/TakeatPos/IsContains/Equal/__len/__eq/__lt/__le/__sub`; the C++ `card_set` orders by card id, which the Rust container reproduces; `Match/Remove/Split/SearchCard/GetSum/GetBitwiseAnd/GetBitwiseOr/GetMinGroup/GetMaxGroup` and `Filter/FilterCount/IsExists/Clear/Includes` via `Cx::check_matching` (filter errors are logged and count as no match; `Clear` does not check read-only groups); upstream has no `__add`/`__band`; the select, sum-check, class-count and random-select functions are not yet); `Card` getters for plain state (`GetCode/OriginalCode/Type/OriginalType/Level/Rank/Attribute/Race/Attack/Defense/Owner/Controler/Reason/Position/Location/Sequence` and the previous-* ones; they return printed values and refuse summon-context arguments, and must be re-pointed at effect-aware versions when effect registration lands); the shared `field_id` counter and card `fieldid`/`fieldid_r` are tracked at `add_card`, Flip Summon, face-down-to-face-up repositions and token sends (the control-swap sites are not ported), with `GetFieldID/GetRealFieldID`; `GetOriginalAttribute/Race/Level/Rank/LeftScale/RightScale`, `GetBaseAttack/Defense`, `GetLink/LinkMarker` (printed values; `GetCardID`/`GetTurnID` wait for `temp_card`'s id offset and turn tracking); property predicates `IsCode/IsLevel/IsRank/IsLink/IsAttack/IsDefense/IsOriginalCode/IsType/IsRace/IsAttribute/IsOriginalType/IsOriginalRace/IsOriginalAttribute` (table or argument-list forms; `IsCode` ignores `EFFECT_ADD_CODE` and the summon-context arguments of `IsType/IsRace/IsAttribute` are refused); plain-state predicates `IsFaceup/IsFacedown/IsPublic/IsAttackPos/IsDefensePos/IsPosition/IsPreviousPosition/IsControler/IsPreviousControler/IsOnField/IsLocation/IsPreviousLocation/IsReason/IsStatus/IsForbidden/IsLevel|Rank|Link Below|Above` (printed values, no pendulum zone); `Card.RegisterEffect` over per-card effect containers and the field's effect registry (`crates/ocgcore/src/effects.rs`): single/equip/target/xmaterial/field types, ids from the shared counter, range check; oath/count-limit/client-hint/copy flags, grants, global-flag codes and level/stat replacement raise explicit not-supported errors; disable checks are not tracked, and effects follow cards: `place_card`/`unplace_card` apply and cancel field effects (`card::apply/cancel_field_effect`), and `enable_field_effect` (with its id renumbering) is called at the ported Draw, Summon, Set, Flip Summon, SendTo, MoveToField and reposition sites; not ported: unique cards, the disable bookkeeping, the forced `enable` reposition, and the control-swap and tag/next-player sites; scripted cards are no longer rejected at build time: `new_card` registers the card's Lua object, loads `c<code>.lua` through the host (class table, metatable), and runs `initial_effect` with `STATUS_INITIALIZING` (a missing function is logged only for non-Normal or Pendulum cards, as upstream), so cards can register effects; because the effect-aware processor is not ported, `Duel::process` now asserts that no effect is registered (a duel with effect cards builds and can be inspected from scripts, but cannot be advanced); gaps: no error stack-trace log lines, no `temp_card` (the C++ consumes card id 1 for it), `Host` lifetimes erased in `DuelHandle`; calling registry functions from the core (`State::call_value_function`, `Param`) and `effect::get_value` in all its overloads (`Duel::effect_get_value[s]`, parameters ordered effect, card, extras as upstream; unit-tested, not oracle-checked); effect availability and filtering: `effect::is_available`, `is_target`, `card::is_affect_by_effect` (immune list not modelled), `card::filter_effect` over single and field effects (equip/target/Xyz-material sources not modelled), `Card.IsHasEffect` (no check-player filter), `card_state::is_location` with symbolic zones; core-initiated Lua calls now go through a copyable `LuaRef` that runs on the thread that is running, so conditions, targets and values can be evaluated from inside a native (unit-tested, not oracle-checked); the `Duel` library is started (`crates/ocgcore/src/script/duel.rs`): `GetLP/SetLP` (emits `MSG_LPUPDATE`), `GetTurnPlayer/IsTurnPlayer/GetTurnCount` (no per-player form: `turn_id_by_player` is not tracked), `GetCurrentPhase/IsMainPhase`, `GetFieldGroup/GetFieldGroupCount` over `Duel::filter_field_card` (unit-tested; no pendulum zone); `GetMatchingGroup/GetMatchingGroupCount/GetFirstMatchingCard/IsExistingMatchingCard` over `Duel::matching_candidates` (upstream's `filter_matching_card` order and per-zone status filters; exception may be a card or a group; oracle-checked; no pendulum zone); `GetFieldCard/GetDecktopGroup/GetDeckbottomGroup/GetExtraTopGroup` (oracle-checked; `GetExtraTopGroup` assumes no pendulum cards in the extra deck; deck functions raise a parameter error for player > 1 where upstream reads out of bounds); `GetLocationCount` over `crates/ocgcore/src/zones.rs` (`filter_player_effect`, `get_mzone_limit/szone_limit/forced_zones/tofield_count/useable_count_other`, with `EFFECT_MAX_MZONE/MAX_SZONE/MUST_USE_MZONE` effects; oracle-checked incl. function values and operations; `uplayer` defaults to PLAYER_NONE since `core.reason_player` is not ported; the Extra Deck / EMZ summon variants `GetLocationCountFromEx`, `GetMZoneCount` are not ported); `OCG_PROBE_PRINT=1` prints each probe's oracle log; `Duel.LoadScript` (with the load-status cache); effect-aware `GetCode/GetType/GetAttribute/GetRace/GetLevel/GetRank/GetAttack/GetDefense/GetBaseAttack/GetBaseDefense` and `IsCode/IsType/IsRace/IsAttribute/IsLevel/IsRank/IsAttack/IsDefense` plus the bound predicates, built on `card_filter_effect`/`effect_get_value` with upstream's `temp.*` recursion guards (`crates/ocgcore/src/card_props.rs`; summon-context arguments are still refused; `ASSUME_*`, the equip/target/Xyz effect sources and the pendulum zone are not modelled); registering a single stat-setting effect now removes the effects it overrides (`card_remove_single_effect`); **script-layer oracle check:** `crates/ocg-harness/tests/script_vs_oracle.rs` runs probe scripts in the C++ oracle and the Rust core over the same real cards (no `process()` needed) and diffs every log line; it covers the card getters/predicates, groups, effects and the Duel functions above, and found a wrong `previous.controler` default, wrong `Function` error text and wrong `Split`/`Match`/`Remove` exception handling; `OCG_PROBE_LINES=n` truncates probes to bisect a crash; next the rest of the Debug/Effect/Group/Card/Duel tables (extend the probes with each), then the Debug/Effect/Group/Card function tables.
2. Harness remaining: oracle trace patch (`(unit, step)` per dispatch), location queries, real-effect
   decks for the self-check, `Core` impl for the Rust duel.
3. First engine target: Rust query bytes == oracle after adding decks (Phase 3 exit).


## Effect-aware processor: first vertical slice (ignition effect -> chain -> Duel.Draw)

- `crates/ocgcore/src/chain.rs`: `Chain`, `TEvent`, event queues (`raise_event`, `raise_single_event`,
  `process_instant_event`, `process_single_event`: they assert that no effect listens to a raised event
  code, since triggers are not ported), `effect::is_activateable` / `is_activate_ready` / `is_action_check`,
  `get_speed`, `check_count_limit` (no count codes), and the units `AddChain` (non-ACTIVATE path),
  `SolveChain`, `ExecuteCost`, `ExecuteOperation` (coroutines resumed across `process` calls through
  `LuaRef::call_coroutine`, keyed by the registry function like upstream), `ExecuteTarget` (not ported).
- The idle command lists and activates ignition effects (`SelectIdleCmd` activation list, step 2 solves
  the chain), `Draw` now carries the reason effect/player, raises its events and returns the count, and
  `Duel.Draw` yields to the processor like upstream (`Flow::YieldThen`).
- `Duel::process` no longer refuses every effect: it refuses any registered effect that
  `effect_is_supported` does not admit (plain ignition effects without count limits, targets flags or
  resets). Everything else the activation path would touch asserts with a "not ported yet" message.
- Verified by `crates/ocg-harness/tests/effects_vs_oracle.rs`: a synthetic card script is served to both
  cores, identical responses are fed, and every `process` byte stream must match; each scenario names
  the message ids the oracle must produce (`ignition_effect_draws_a_card`: idle, CHAINING, CHAINED,
  CHAIN_SOLVING, DRAW, CHAIN_SOLVED, CHAIN_END). `OCG_ORACLE_ONLY=1` dumps the oracle's per-call stream.
- Not yet: triggers and `SELECT_CHAIN` with options, quick effects, `EFFECT_TYPE_ACTIVATE`, negation,
  count limits and resets, chain targets/operation infos, chain limits, continuous event effects.

## Hardening the ignition slice (advisor holes 1 and 2)

- **Unported-native stubs.** Every upstream script function that no Rust library registers is a Lua stub calling
  `__unported("Table.Name")` (`script/names.rs`). `Duel::process` panics if one was called, so a scenario can never
  pass by silently skipping a native.
- **Rig.** `RecordingHost` captures log lines; the process rig now requires equal log lines, `query_field`, and
  per-location counts/queries at every prompt, and can assert the number of activations the first idle prompt offers.
  Real `utility.lua` is still not loaded (needs global effects, `Duel.RegisterEffect`, `Duel.IsDuelType`).
- **Fidelity fixes the new scenarios found:** `nil_event` has `reason_player = PLAYER_NONE` and the turn player as event
  player (cost/target `rp` was 0); Lua message handler (`call_lua`) prints the stack traceback before the error;
  card chunks are named without `=` like the oracle host (`[string "c123.lua"]`); `Adjust` step 12 (hand positions
  become face-down unless public, hand shuffle) ported; `shuffle_hand` resets `shuffle_hand_check`; `query_field`
  writes the chain list; `Effect.CreateEffect` / `Duel.GetLocationCount` default to `core.reason_player`.
- **Scenarios against the oracle** (`effects_vs_oracle.rs`): condition false, cost false at `chk==0`, cost/target/operation
  parameters and two yields, hand effect (hand shuffle), two effects reused in one turn, error after a yield, deck-out.
- Still open: Adjust steps other than 1 (win check) and 12 (hand positions); step 11 (`EFFECT_SET_POSITION`) is not ported; `MSG_MISSED_EFFECT`; triggers (`PointEvent`,
  `QuickEffect`, `SelectChain`) are the next slice.
- Debt: stack tracebacks reach the host as `LogKind::Error`; upstream logs them as `OCG_LOG_TYPE_FOR_DEBUG`.
- `nil_event` is now a persistent `Core` field mutated by the phase event and the idle command; the battle-command
  sites (`EVENT_FREE_CHAIN` at upstream 1454/1792) are not mirrored yet.

## Triggers: PointEvent / QuickEffect / SelectChain and field triggers on EVENT_DRAW

- `processor/trigger.rs` is a transliteration of `PointEvent` (steps 0-10, forced and optional triggers, SEGOC),
  `QuickEffect`, `SelectChain` (real option list, simple-AI path), `SelectEffectYesNo`, plus `is_chainable`,
  `is_condition_check`, `check_trigger_effect`, `check_nonpublic_trigger`, `check_spself_from_hand_trigger`.
  It landed first as a pure refactor (suites unchanged), then `process_instant_event` started queueing field
  `TRIGGER_F` / `TRIGGER_O` effects into `new_fchain` / `new_ochain`.
- Admitted by `effect_is_supported`: field `TRIGGER_F` / `TRIGGER_O` effects on `EVENT_DRAW` only (its single raise
  site, `Draw`, is ported), without count limit, card target, limit zone, event-player, delay or single-range flags.
- Event groups (`eg`) now carry a Lua object so scripts can see them; they are registered strongly and never freed
  (debt: upstream frees them with the event).
- Oracle scenarios (byte-identical, log lines and state per prompt): forced trigger after an effect draw; several
  forced triggers ordered per player (select index 0 and 1); optional trigger yes / no; two optional triggers with
  a `SELECT_CHAIN` list; optional triggers of both players.
- Not yet: quick effects and `EFFECT_TYPE_ACTIVATE` (`QuickEffect` step 2 asserts empty registries), single-card
  triggers, delayed triggers (`EFFECT_FLAG_DELAY`), `MSG_MISSED_EFFECT`, `quick_f_chain` is ordered by effect id (upstream:
  by pointer), more event codes (each needs all raise sites restored first), the draw-phase draw (the rig draws 0).

### Measurement for choosing the next slice (23006 corpus card scripts, scripts mentioning each native)

Most used still-unported natives: `Duel.SetOperationInfo` 16084, `Duel.Hint` 14852, `Duel.SelectMatchingCard` 9081,
`Duel.SelectTarget` 6245, `Duel.SpecialSummon` 6235, `Duel.GetFirstTarget` 6048, `Duel.IsExistingTarget` 6005,
`Duel.Destroy` 4369, `Duel.SendtoHand` 4034, `Duel.ConfirmCards` 3760, `Duel.RegisterEffect` 3560 (also needed by
`utility.lua`), `Duel.SendtoGrave` 3221, `Duel.BreakEffect` 3025, `Duel.GetChainInfo` 3021, `Duel.SelectYesNo` 2581.
Already ported: `IsExistingMatchingCard`, `GetLocationCount`, `GetMatchingGroup`, `Draw`. Almost every card is an
`EFFECT_TYPE_ACTIVATE` effect with operation info and targets, so the next slice is: `EFFECT_TYPE_ACTIVATE` in
`AddChain`/`is_activateable`, chain targets and operation info, `SelectTarget`/`SelectMatchingCard`, then the
sendto/destroy operations, then `Duel.RegisterEffect` and global effects (unblocks real `utility.lua`).

## EFFECT_TYPE_ACTIVATE: Normal Spells from the hand or set in the Spell/Trap Zone

- `effect_is_activateable` has the `EFFECT_TYPE_ACTIVATE` branch (`activate_card_checks`: controller, Damage Step
  phases, Spell/Trap Zone count via `useable_count_other`, hand / set-turn `EFFECT_*_ACT_IN_*` ecodes, forbidden,
  `EFFECT_CANNOT_TRIGGER`). The idle command lists `activate` effects on `EVENT_FREE_CHAIN`.
- `AddChain` steps 0/1/2/10/11 are ported: the activation sub-routine, `STATUS_ACT_FROM_HAND`, `change_position`
  (set card) or `move_to_field` into the Spell/Trap Zone (`MSG_SELECT_PLACE`), `set_triggering_state` after the move.
  `SolveChain` enables the field effect, step 8 registers the card in `leave_confirmed`, step 11 sends it to the
  Graveyard (`send_to_grave` now takes an optional reason player, `None` = `PLAYER_NONE`).
- `is_public` in queries now follows `card::is_related_to_chains` (a chain link that relates to the card), not just
  `STATUS_CHAINING`; this was a bug the first activation scenario exposed.
- Admitted: Normal Spells only (card type exactly `TYPE_SPELL`), no flag2 bits. Their speed is 1, so `is_chainable`
  refuses them; that is why the free-chain, phase and event windows can keep ignoring the `activate` registry.
  Quick-Play, Traps, Field, Equip, Continuous, Pendulum cards, `EFFECT_FLAG_LIMIT_ZONE`, `get_cteffect` are not
  ported (each is asserted or refused).
- Oracle scenarios (byte-identical, log lines and state): hand activation with condition/cost/target/operation, a
  set spell flipped by activating, false condition, false cost, full Spell/Trap Zones, a face-up spell, an
  operation error.
- Next: chain targets and operation info (`SetOperationInfo`, `SelectTarget`, `GetFirstTarget`), `SelectMatchingCard`,
  `Hint`, sendto/destroy operations, then `Duel.RegisterEffect` and global effects.

## Chain targets, operation info and card selection natives

- New natives (all verified against the oracle in `effects_vs_oracle.rs`): `Duel.Hint`, `GetCurrentChain`,
  `SetOperationInfo`, `GetOperationInfo`, `ClearOperationInfo`, `SelectMatchingCard`, `SelectTarget`,
  `IsExistingTarget`, `GetFirstTarget`, `SetTargetCard`, `SetTargetPlayer`, `SetTargetParam`,
  `Card.IsRelateToEffect`, `Card.IsRelateToChain`. `EFFECT_FLAG_CARD_TARGET` effects are admitted.
- `AddChain` step 8 raises `EVENT_BECOME_TARGET` (single and group) for `CARD_TARGET` effects; `SolveChain` step 10
  releases the target relations; `is_capable_be_effect_target` is ported (the two `EFFECT_CANNOT_*_TARGET` lookups
  assert that no such effect exists).
- Operation infos are stored; their only consumers upstream (special summon counters under
  `DUEL_CANNOT_SUMMON_OATH_OLD` / `DUEL_SPSUMMON_ONCE_OLD_NEGATE`) assert when those flags are set.
- Debts: the groups made for operation infos are strongly registered and never freed; targets of continuous effects
  and `get_chain` for continuous chains are not ported; `SetPossibleOperationInfo` and `GetTargetCards` are still stubs.
- Next: `GetChainInfo`, then sendto / destroy / special summon operations, `ConfirmCards`, `SelectYesNo`,
  `BreakEffect`, `Duel.RegisterEffect`.

- `Duel.GetChainInfo` is ported for every flag whose value is tracked (the card snapshot in `chain.state`); the
  summon-location/type, set codes, link and scale flags record an unported call. `chain_set_triggering_state` now
  takes `&mut self` and reads the card's effective code, type, level, stats.
- Bug found by `chain_ids_follow_the_shared_field_id_counter`: `Duel::new_card` only set `STATUS_EFFECT_ENABLED`
  instead of calling `enable_field_effect(true)`, so effect ids were not renumbered and every later chain id was
  off by the number of in-range effects. Fixed.

## SendTo and Destroy (effect-free)

- `SendTo` is a full effect-free port: leave-field/leave-grave/to-grave/discard/release/destroyed/move events,
  `temp_reason`, `operated_set`, returned count. `Duel.SendtoGrave` and `Duel.Destroy` natives are verified against the
  oracle (`sendtograve`, `destroy` scenarios, including repeating on an already-moved card and a hand discard).
- `Unit::Destroy` is generalised (reason effect/reason/player); battle destruction enters it at step 3 as before.
  Indestructible / substitute / replace lookups find nothing because no admitted effect shape can answer them.
- Debts: `previous.*` snapshots in SendTo step 2; hand, deck and banished destinations (`SendtoHand`/`SendtoDeck`/
  `Remove` need the hint effect and reset machinery); `Destroy` to those destinations asserts.
- Next: `Duel.Remove`, `SendtoHand`/`SendtoDeck`, `SpecialSummon`, `ConfirmCards`, `SelectYesNo`, `BreakEffect`,
  `Duel.RegisterEffect`.

The port as a whole is still unfinished.

## BreakEffect and yes/no prompts

- `Duel.BreakEffect` (clears timing hints and sent cards, raises `EVENT_BREAK_EFFECT`), `Duel.SelectYesNo` and
  `Duel.SelectEffectYesNo` with the new `Unit::SelectYesNo`; oracle scenarios `breakeffect` and `yesno`.
- The summon tribute prompt that asserted "needs SelectYesNo" can now be unblocked.
- Next: `Duel.Remove`, `SendtoHand`/`SendtoDeck`, `SpecialSummon`, `ConfirmCards`, `Duel.RegisterEffect`.
  The port is still unfinished.

- `Duel.ConfirmCards` (single card, group, empty group; raises `EVENT_CONFIRM` and `EVENT_TOHAND_CONFIRM`); oracle
  scenario `confirm`. Still unfinished: `Duel.Remove`, `SendtoHand`/`SendtoDeck`, `SpecialSummon`, `Duel.RegisterEffect`.

## Reset machinery and flag effects

- Ported: `effect::reset` (all five reset types, `RESET_PHASE` counting by turn owner), `card::reset` (tracked state:
  relate effects, announce count, effect removal), a general `card::remove_effect`, `field::reset_phase` and
  `field::reset_chain` (the two `cheff.is_empty()` asserts are gone).
- Call sites wired where the Rust code is ported: SendTo (token and field departure `RESET_LEAVE`, `RESET_TOGRAVE`),
  ChangePos face-down (`RESET_TURN_SET`), `PhaseEvent` step 25, `IdleCommand` "no chain" step, SolveChain step 12,
  PointEvent step 10.
- `Card.RegisterFlagEffect`, `GetFlagEffect`, `ResetFlagEffect`, `SetFlagEffectLabel`, `GetFlagEffectLabel`,
  `Card.ResetEffect`. Flag effects are an admitted effect shape.
- The support gate now admits `reset_flag != 0`, except `RESET_PHASE` flags naming a battle or damage phase (those
  `reset_phase` calls sit in battle steps that are not ported in full).
- Oracle scenarios: `flag reset event` (to-Graveyard, to-hand, no reset, standard reset, labels) and
  `flag reset phase` (end-phase resets with self/opponent/both counting over three turns; the third idle prompt offers
  the effects whose flags have expired).
- Harness: fails on `MSG_RETRY`; `OCG_SHOW_LOGS=1` prints script logs and idle activation counts.
- Debts: `previous.*` snapshots; battle-phase `reset_phase` sites; `RESET_DISABLE`/`RESET_CONTROL` consumers; counters
  and `reset_effect_count` (count-limited effects are still refused); `Duel.RegisterFlagEffect` (player flag effects).
- Next: `Duel.Remove`/`SendtoHand`/`SendtoDeck`, then `Duel.RegisterEffect` and global effects. The port is still
  unfinished.

## SendtoHand, SendtoDeck, Remove

- `Duel.SendtoHand`, `Duel.SendtoDeck`, `Duel.Remove` over a general `field::send_to` (`send_to_cards`); `SendTo` steps 6, 9
  and 10 now handle the hand, deck, Extra Deck and banished destinations: the timing hints, `STATUS_PROC_COMPLETE`, the
  `RESET_TOHAND`/`RESET_TODECK`/`RESET_REMOVE`/`RESET_TEMP_REMOVE` resets, the two hand-arrival hint effects (descriptions 67
  and 225) and `EVENT_TO_HAND`/`EVENT_TO_DECK`/`EVENT_REMOVE`.
- `EFFECT_FLAG_CLIENT_HINT` is supported: `MSG_CARD_HINT` on add and on removal, and hand shuffles re-send the hints.
  Hint effects (single, code 0) are an admitted shape.
- `field::move_card` is ported except for moves inside the monster and spell zones: deck reorders (top, bottom, shuffle
  flag), hand to the other player's hand, Graveyard/banished/Extra Deck reorders. `add_card` now sets `sendto_param.position`
  as upstream does; `place_card`/`unplace_card` set the deck and hand shuffle checks and `just_sent_cards`.
- `shuffle_deck` is ported (called at the end of a resolving effect); the hand shuffle re-sends card hints.
- Startup clears the shuffle checks (new cards flag them upstream too).
- Oracle scenario `sendto hand deck remove` walks one card MZONE -> hand -> banished -> deck top -> owner's hand -> deck
  bottom -> Graveyard -> face-down banished -> Graveyard, logging location, controller, sequence, position and flag
  effects after each move.
- Known ordering hazard: upstream iterates `card::indexer`, an `unordered_map` keyed by pointer, when a reset removes several
  effects at once; the Rust port removes in registration order, so two hint removals in one reset (descriptions 67 and 225
  together) can emit their `MSG_CARD_HINT` in a different order. The scenario avoids it.
- Debts: `previous.*` snapshots; `SendtoDeck` with sequence -2; `Duel.DiscardDeck`, `Duel.SendtoExtraP`, `Duel.Sendto`;
  deck-top visibility messages (`GLOBALFLAG_DECK_REVERSE_CHECK`).
- Next: `Duel.SpecialSummon`, `Duel.RegisterEffect` and global effects. The port is still unfinished.

- Reset call sites added after review: `MoveToField` step 1 (`RESET_TOFIELD`/`RESET_LEAVE`/`RESET_MSCHANGE` on the move
  and `clear_relate_effect` off the field) and `Draw` (`RESET_TOHAND`; the foreign-card hint effect, description 67, is now
  created instead of asserting). Scenario `flag reset tofield`: a Normal Summon expires the `RESET_TOFIELD` flag effect only.

### Reset call-site map (upstream `reset_phase` / `reset_chain` / `reseted_effects`)
- `reset_phase`, wired: `PhaseEvent` end (processor.cpp:563), `IdleCommand` "no chain" (1486/1491 area), Turn step 5 with
  `DUEL_NO_STANDBY_PHASE` (3410; added now, plus `adjust_all`). `reset_chain`: `SolveChain` step 12 (865), `PointEvent`
  (4340).
- `reset_phase`, not wired: the battle and damage phase sites (1805, 1811, 2228, 2392, 2503, 2721, 2739, 2789-2791,
  2825-2838, 3474-3476) belong to unported units; the effect gate refuses `RESET_PHASE` naming those phases. Turn steps
  0/1 skip-turn and skip-phase branches (3340-3342, 3361, 3576) need `EFFECT_SKIP_*` and are not ported.
- `reset(RESET_DISABLE, RESET_EVENT)` after summoning (operations.cpp 2305, 2403, 3219, 3448): needs negation
  (`STATUS_DISABLED`), so it cannot fire yet. `reset(RESET_CONTROL, ...)` (1142, 1300, 1414, 1430): control-change units are
  unported.
- `reseted_effects`: drained in Turn step 0, which now also clears `used_event`; scripts holding a reset effect then see
  "Attempting to access deleted object". `effect_count_code` is not ported.
- Scenario `foreign draw and same-location moves` runs the `Draw` foreign-card hint with `RESET_TOHAND`, deck top/bottom
  reorders, and `SendtoDeck`/`SendtoGrave` on a card already there (the oracle returns 0 for those).

### Measured worklist for real scripts (probe `real_cards_probe`, ignored test; `PROBE_CODES=<codes>`)
- `Effect.GlobalEffect` (lazy temp card, owner player 0), `Duel.IsDuelType`, `Duel.GetDuelType` ported. `field::is_flag`
  now tests all bits (`(options & flag) == flag`) as upstream does; it tested any bit before.
- Loading the real `utility.lua` (and the `proc_*.lua`/`chain.lua` it pulls in) next needs `Duel.RegisterEffect` and
  `Duel.GetReasonEffect`. The scripts register global continuous effects at load (`EVENT_CHAIN_END`, `EVENT_CHAIN_SOLVING`,
  `EVENT_STARTUP`) and an `EFFECT_EXTRA_FUSION_MATERIAL` aura, so continuous effects (`process_instant_event` continuous
  loop, `SolveContinuous`, count limits) must be ported before any real card runs. That is the next slice.
- After utility loads, Pot of Greed needed `Duel.IsPlayerCanDraw`; with it the real Pot of Greed matches the oracle (scenario `real pot of greed`, real `utility.lua` loaded in both cores via `run_with`).

### Global effects and continuous effects (this slice)
- `Duel.RegisterEffect`, `Duel.GetReasonEffect`, `Effect.Reset` ported over `field_add_effect_for` /
  `field_remove_global_effect`: a handler-less effect becomes a field-only effect owned by the player (id from the shared
  `field_id` counter), with the oath, `pheff`, `cheff`, `rechargeable` registries and the `MSG_PLAYER_HINT` add/remove pair.
  `reset_phase`/`reset_chain` now remove field-only effects (they asserted before). `effect_get_owner_player` falls back to
  the owner's controller as upstream does.
- `process_instant_event` runs the continuous loop (turn player's chains first, `EVENT_PLAYER` override, delayed lists);
  the `SolveContinuous` unit (steps 0-4, count-limit check, `ExecuteTarget`/`ExecuteOperation`, `dec_count`) is ported.
  Startup raises `EVENT_STARTUP` and processes it; `Turn` step 1 recharges the rechargeable effects.
- **Gate by raise site.** A global continuous effect is admitted only on events whose every raise site in a ported unit is
  wired: `EVENT_STARTUP`, `EVENT_CHAINING`, `EVENT_CHAIN_ACTIVATING`, `EVENT_CHAIN_SOLVING`, `EVENT_CHAIN_SOLVED`,
  `EVENT_CHAIN_END` (`CONTINUOUS_EVENTS` in `chain.rs`). Not wired although the unit exists, so refused: `EVENT_SUMMON`,
  `EVENT_SUMMON_SUCCESS`, `EVENT_MSET`, `EVENT_SSET`, `EVENT_CHANGE_POS`, `EVENT_FLIP*` (the summon/set/position units),
  `EVENT_PREDRAW`, `EVENT_PHASE_START + n` and `EVENT_PHASE + n` (`Turn`, `PhaseEvent`), `EVENT_TURN_END` (Turn step 19),
  `EVENT_ADJUST`, `EVENT_MOVE` from every site but `SendTo`, `EVENT_RECOVER`, `EVENT_PAY_LPCOST`, `EVENT_DAMAGE`. Wired and
  admitted by the trigger gate only: `EVENT_DRAW`. Global auras: only `EFFECT_EXTRA_FUSION_MATERIAL` (no ported consumer
  reads it). Still refused: `EFFECT_FLAG_DELAY`, `EVENT_PLAYER`, count codes, continuous effects owned by a card.
- The other readers of `continuous_effect` (processor.cpp 328, 409, 879, 909, 1517, 1832; field.cpp 2426, 2946, 2965) key
  on `EVENT_FREE_CHAIN`, phase events or counter codes, none of which the gate admits.
- Scenarios `global continuous` and `global count limits` (oracle-checked): startup, chaining, solving, solved and chain-end
  effects for both players with all eight parameters logged, a count limit recharged across turns, turn-player-first
  ordering, `e:Reset()` inside an operation and the freed object seen from the next turn (deleted-object error).

### Real `utility.lua` now loads and runs (this slice, continued)
- The real `utility.lua` (with `chain.lua`, `proc_*.lua`) loads in the Rust core with no unported call. Its global effects:
  continuous on `EVENT_STARTUP`, `CHAIN_SOLVING`, `CHAIN_END`, `DISCARD` (count limit 1), `CHANGE_POS`, `MSET`, `SUMMON_SUCCESS`,
  `SPSUMMON_SUCCESS`; auras `EFFECT_EXTRA_FUSION_MATERIAL`, `EFFECT_FORCE_SPSUMMON_POSITION`, `EFFECT_FORCE_MZONE`. All are
  admitted by the gate (`CONTINUOUS_EVENTS`, `AURA_CODES` in `chain.rs`).
- To make the event list honest the summon units now raise their events, as upstream: `SummonRule` (steps 12, 14, 17, 18:
  `EVENT_SUMMON`, `EVENT_SUMMON_SUCCESS`, the single/instant event passes, the conditional `PointEvent`), `MonsterSet`
  (`EVENT_MSET`), `FlipSummon` (`EVENT_FLIP_SUMMON`, `EVENT_FLIP`, `EVENT_FLIP_SUMMON_SUCCESS`, `EVENT_CHANGE_POS`), `ChangePos`
  (`EVENT_FLIP`/`EVENT_CHANGE_POS`, now carrying the reason player) and `SpellSet` (`EVENT_SSET`).
- `EVENT_SPSUMMON_SUCCESS` and `EFFECT_FORCE_SPSUMMON_POSITION` are admitted although no ported unit raises or reads them:
  the special-summon slice must wire the former and read the latter (operations.cpp 179, 219, 3102, 3319; field.cpp 2856).
- Natives: `Duel.IsPlayerCanDraw`. Harness: `run_with(scenario, utility, real_card)`; `real_cards_probe` dumps every effect
  registered at load and the first stop of a real card (`PROBE_CODES=...`, ignored test).

## Count limits with codes (EFFECT_COUNT_CODE_*)

Ported `effect_check_count_limit/dec_count/inc_count(e, player)` with the three
upstream count maps (general: cleared at Turn step 0; chain: cleared in
`reset_chain`; duel: never). Key is `code<<32 | hopt<<16 | flag<<8 | player`;
`EFFECT_COUNT_CODE_SINGLE` keys on the handler's fieldid. `card_reset` ports
`reset_effect_count`. Natives: `Effect.CheckCountLimit/UseCountLimit/RestoreCountLimit`.
Oracle scenario "count codes" (shared hard code, soft count, oath, recharge on
turn change) matches the oracle message for message.
Still open: card-owned continuous effects, DELAY/EVENT_PLAYER continuous effects.

## Natives added after the 2000-card probe

`Card.IsSetCard` (current setcodes incl. EFFECT_ADD_SETCODE, alias and second code; summon-context
arguments refused), `Duel.CheckLPCost` (LPCOST_CHANGE/REPLACE effects assert as unported),
`Duel.IsPhase`; oracle scenario "phase and lp cost". Note: the probe's "no activation offered"
bucket (586 of 2000) is mostly cards whose cost/target is legitimately unmet in an empty duel, so
it is not a port gap by itself; real signal needs oracle comparison per card.
Remaining probe leaders: Duel.GetFusionMaterial (47), AddCustomActivityCounter (37),
GetReleaseGroup (23), GetActivityCount, GetFlagEffect, IsAbleToRemove/Hand, IsAbleToEnterBP.

## More natives (oracle-checked scenarios for each)

- `Card.IsAbleToHand/Grave/Remove`: only the unrestricted case; any CANNOT_TO_* card or player effect
  raises a script error ("not ported yet") instead of guessing.
- Player flag effects: `Duel.RegisterFlagEffect/GetFlagEffect/ResetFlagEffect/SetFlagEffectLabel/
  GetFlagEffectLabel` (field-only effects owned by the temp card; the support gate admits codes with
  bit 0x10000000 as global auras).
- `Duel.GetActivityCount` with summon/normal/flip/attack/battle-phase state counts (`Core::activity`,
  cleared each turn). Special-summon count and the custom/chain counters (`AddCustomActivityCounter`,
  `check_card_counter`, `check_chain_counter`) are NOT ported yet; ACTIVITY_SPSUMMON stays 0 until
  `Duel.SpecialSummon` exists.
- `Duel.IsAbleToEnterBP`.
Next on the probe list: GetFusionMaterial (47), AddCustomActivityCounter (37), GetReleaseGroup (23),
Duel.Damage/Recover, GetPlayerEffect.

## Damage, recover and player-effect queries

`Duel.Damage` / `Duel.Recover` (non-step form; `Unit::LpChange`, raises EVENT_DAMAGE/EVENT_RECOVER,
global continuous effects on those events admitted); REVERSE/REFLECT/CHANGE_DAMAGE, REVERSE_RECOVER and
CANNOT_LOSE_LP assert as unported; the `is_step` form errors. `Duel.IsPlayerAffectedByEffect` and
`Duel.GetPlayerEffect` return effect objects. All have oracle scenarios.

Next large slice: `Duel.SpecialSummon` (+ `SpecialSummonStep/Complete`, EVENT_SPSUMMON_SUCCESS,
ACTIVITY_SPSUMMON, FORCE_SPSUMMON_POSITION), then GetFusionMaterial / GetReleaseGroup, custom
activity counters, quick effects, single/delayed triggers, negation, hardening, `Core`.

## Special Summon by effect (`processor/spsummon.rs`)

`Duel.SpecialSummon`, `SpecialSummonStep`, `SpecialSummonComplete`, `Card.IsCanBeSpecialSummoned`,
`Card.GetSummonType/Location/Player`, `Duel.GetOperatedGroup`; units `SpSummon` and `SpSummonStep`;
`is_player_can_spsummon` calls player-effect target functions with mixed effect/card/int arguments
(`check_condition_args`), so the real utility.lua's FORCE_SPSUMMON_POSITION aura works. Raises
MSG_SPSUMMONING/MSG_SPSUMMONED and EVENT_SPSUMMON_SUCCESS (single and instant), counts
ACTIVITY_SPSUMMON once per player per summon batch, and sends cards that find no zone to the
Graveyard. Oracle scenarios: hand summon, step + complete on a full field (overflow goes to the
Graveyard), real-utility summon.
Asserted unported (panic instead of diverging): DUEL_CANNOT_SUMMON_OATH_OLD (DUEL_EMZONE is ported, see Slice EMZ),
SPSUMMON_COST, DEVINE_LIGHT, special-summon count limits,
unique-on-field, summon materials / `EVENT_BE_MATERIAL`, custom activity counters, the
SpSummonRule (summon procedure) path.

## Single-card triggers and continuous effects (`process_single_event`)

`process_single_event` is ported: a card's own `EFFECT_TYPE_SINGLE` trigger (O/F) or continuous effect
keyed by a raised event is queued (`new_fchain` / `new_ochain`) or solved (`SolveContinuous`), including
the card-owned branch of `effect::is_activateable` for continuous effects. The gate admits them for
`EVENT_SUMMON_SUCCESS`, `EVENT_FLIP_SUMMON_SUCCESS` and `EVENT_SPSUMMON_SUCCESS` (`EFFECT_FLAG_DELAY` is now admitted; the
delayed paths were already ported and a delayed forced/optional summon trigger matches the oracle. Single
triggers on `EVENT_TO_GRAVE`, `EVENT_LEAVE_FIELD` and `EVENT_MOVE` are admitted too, verified by a card that
sends itself to the Graveyard (forced, delayed forced, delayed optional). `EVENT_DESTROYED`, `EVENT_REMOVE`, `EVENT_TO_HAND` and `EVENT_TO_DECK` too (Destroy/Remove/SendtoHand/
SendtoDeck scenarios). The hand/deck trigger branch of `QuickEffect` step 2 (`new_ochain_h`, offered via
SELECT_CHAIN) is ported. Normal summons now record
`summon.type`/`location`/`sequence`. Oracle scenarios: forced and optional single trigger plus a single
continuous effect on a Normal Summon (event groups are nil for single events in both cores).
Not modelled: Xyz materials' effects, `flip_delayed`, `EFFECT_DISABLE_EFFECT` on a queued trigger.

### Raise-site audit for single triggers (battle, move to field)
A review of the gate found events admitted without all their raise sites. Fixed: `MoveToField` now raises
`EVENT_LEAVE_GRAVE`/`EVENT_MOVE` (single and group) like upstream, and `BattleCommand` step 34 raises
`EVENT_BATTLE_DESTROYING`/`EVENT_BATTLE_DESTROYED`/`EVENT_DESTROYED`/`EVENT_DAMAGE_STEP_END`. Battle destruction now
records `reason_card` (queried through `QUERY_REASON_CARD`) and the `Adjust` attack-cancel check sets
`STATUS_ATTACK_CANCELED` when the attacker or target left the Monster Zone (the field-id, control-change and
attack-rollback conditions need the attack-replay state `pre_field`/`attack_controler`/`opp_mzone`, still unported).
Still missing raise sites for `EVENT_MOVE`: `GetControl`, `SwapControl`, `ControlAdjust`, `DiscardDeck`,
`Duel.SwapSequence`/`MoveSequence`/`ChangePosition`-family natives (those natives are not ported either).

### Quick effects (`QUICK_O`, `QUICK_F`)
Ported: the `PhaseEvent` window (quick effect listing, `check_hint_timing`, activation, solve-and-restart), the
free-chain quick lists of `IdleCommand` and `BattleCommand` (with battle-command activations and the
`SelectBattleCmd` activation list), the event-keyed, delayed and free-chain quick lists of `QuickEffect` step 2
(`delayed_quick` entries are erased when chosen), and `process_instant_event`'s `quick_f` map and delayed
`quick_o` set. The gate admits a quick effect of a card on the field: `QUICK_O` on `EVENT_FREE_CHAIN`, or either
kind on a `CONTINUOUS_EVENTS` code. Oracle scenarios: free-chain quick effect through the phase windows and the
idle list, both players' quick effects chaining on each other, hint timings (`spe_count`), count limits,
activation inside a phase window, the Damage Step flag restrictions during an attack, and event-keyed
`QUICK_O` (plain and delayed) and `QUICK_F` on a Normal Summon.
Still refused/asserted: continuous effects on `EVENT_FREE_CHAIN` or a phase event, trigger effects keyed by a
phase event, `pheff` `EFFECT_SET_CONTROL` entries in the phase window, the obsolete ignition priority, chain limits
(`SetChainLimit`), `check_cteffect_hint` (Continuous Traps), and quick effects with field-only/global
registration.

### Negation
`SolveChain` now handles negated links (`CHAIN_DISABLE_ACTIVATE`: oath effects of the link are removed, a
code-counted oath is restored, pending `EVENT_CHAINING` triggers of the link are dropped, `EVENT_CHAIN_NEGATED`
is raised) and disabled links (`EVENT_CHAIN_DISABLED`, `MSG_CHAIN_DISABLED`; the operation is skipped). Added
`field::negate_chain`/`disable_chain`/`is_chain_negatable`/`is_chain_disablable`/`is_chain_disabled`,
`remove_oath_effect`/`release_oath_relation` (card effects now register in `effects.oath` with their reason effect,
as upstream), and the natives `Duel.NegateActivation`, `Duel.NegateEffect`, `Duel.IsChainNegatable`,
`Duel.IsChainDisablable`. Oracle scenarios: a `QUICK_O` on `EVENT_CHAINING` negating or disabling an
opponent's activation, and an oath-counted effect usable again after its activation was negated.
`Duel.ChangeChainOperation` (`replace_op`, with `backed_up_operation` restored at step 4) and
`Duel.NegateRelatedChain` (the `EFFECT_DISABLE_CHAIN` mark, admitted by the support gate) are ported and oracle-checked.
Not ported: restoring chain counters, field effects with
`EFFECT_CANNOT_INACTIVATE`/`EFFECT_CANNOT_DISEFFECT` (asserted absent).

### Chain limits
`Duel.SetChainLimit` and `Duel.SetChainLimitTillChainEnd` are ported: `Core.chain_limit`/`chain_limit_p` hold
`(function, reason_player)`, `effect_is_chainable` evaluates them with `(effect, limit player, chaining player)`,
and every upstream clear site (chain start, resolution, phase/battle windows, `reset_chain` for the till-end list)
releases the function handles. Oracle scenario: a limit set from a target function stops the opponent's
chaining quick effect, for both variants.

### Custom activity counters
`Duel.AddCustomActivityCounter` / `Duel.GetCustomActivityCount` are ported (`Core.custom_counters`, one list per
activity kind in registration order). `check_card_counter` runs at the summon, flip summon, set, Special Summon
(`SpSummonStep`, `SpSummon`) and attack sites that are ported; `check_chain_counter` runs in `AddChain` and
`restore_chain_counter` when a negated link is resolved. Counters reset at the start of each turn.
Not ported: the Special Summon sites reached only by summon procedures (`SpSummonRule`, `SpSummonProc`), the
second attack-announce site (attack replay), and `GetActivityCount` for `ACTIVITY_CHAIN` is not defined upstream either.

### State-query natives
`Duel.IsChainSolving`, `CheckPhaseActivity`, `GetReasonPlayer`, `IsBattlePhase`, `GetAttacker`, `GetAttackTarget` and
`GetBattleMonster` are ported and oracle-checked inside a battle-destruction trigger. About 170 `Duel` natives are
still unregistered (summons by procedure, `Sendto*`, `Release`, counters, announce/select helpers, dice/coin,
overlay, fusion/ritual/tribute material helpers, `GetControl`/`SwapControl`, `DiscardDeck`, `MoveSequence` ...);
`GetBattledCount`, `IsAttackCostPaid`, `IsDamageCalculated` and `GetStartingHand` need state the Rust core does
not track yet.

### Release
`Processors::Release` is ported in full (steps 0-4 as upstream, with `reason_effect`; replace effects are refused by
the gate) and `Duel.Release` is registered. The summon-tribute path now goes through the same checks.
Oracle scenario: releasing an opponent's monster by effect (return value, operated group, reason `0x42`, a second
release returning 0). Release restrictions (`EFFECT_CANNOT_RELEASE`, `EFFECT_UNRELEASABLE_*`) assert if present.

### ChangePosition
`Processors::ChangePos` now handles a group of targets with a reason effect (immunity check, `NO_FLIP_EFFECT` flag
as event value, flip/change-position raises in upstream order, `enable` with `core.delayed_enable_set`
consumed in `SolveChain` step 10) and `Duel.ChangePosition` is registered. The rule position changes (idle
command, battle flip, Set Spell activation) use the same unit. Oracle scenarios: face-up attack, face-down
defense and face-up defense targets, with the four-position argument selection.
Not ported: turning trap monsters face-down (needs `SELECT` of Spell/Trap zones and `move_to_field`),
unequipping, `EFFECT_CANNOT_TURN_SET` (the gate keeps them out).
`EFFECT_CANNOT_CHANGE_POS_E` is ported (unit tests `change_pos_tests` in `processor/summon.rs`; written after the oracle was
removed, so not oracle-checked).

### DiscardDeck and shuffles
`Processors::DiscardDeck` (Graveyard destination; redirect effects and the deck-reverse check are refused by the
gate) and the natives `Duel.DiscardDeck`, `ShuffleDeck`, `ShuffleExtra`, `ShuffleHand` are ported, with
`field::shuffle(LOCATION_EXTRA)`. DiscardDeck pops the deck itself upstream, so it does not request a deck shuffle;
the port restores `shuffle_deck_check` after `move_card`. Oracle scenario: discarding 2 and then more than the
remaining cards, plus the three shuffles (including empty zones).

### Sendto and RemoveCards
`Duel.Sendto` (any non-field destination, the `ignore` position rules) and `Duel.RemoveCards` are registered on
top of the existing `SendTo` unit. Oracle scenario: banishing face-down, sending to the opponent's hand, and
dropping a card off the field. Sending to the field through `Duel.Sendto` is a no-op, as upstream.

### Small Duel natives
`Duel.GetRandomNumber` (same rejection sampling and seed stream as upstream, oracle-checked values),
`Duel.CheckLocation`, `Duel.GetPlayersCount` (always 1). `Card:GetCardID` and `Duel.GetCardFromCardID` are not ported:
upstream assigns `cardid` lazily when a card's Lua object is first pushed (`interpreter.cpp:160`), which the
Rust arena order does not reproduce.

### Group selection natives, and the native backlog (measured against `corpus/CardScripts`, 23 029 scripts)
`Group:Select`, `FilterSelect`, `RandomSelect` (RNG draws and `MSG_RANDOM_SELECTED` as upstream) and `GetClassCount` are
ported and oracle-checked (select, cancel, random).

`Card:EnableUnsummonable`, `EnableReviveLimit`, `CompleteProcedure` and `IsSummonableCard` are ported, with the revive-limit and
`EFFECT_SPSUMMON_CONDITION` (value function, five arguments) checks in `is_can_be_special_summoned` and the special summon step, and
`EFFECT_UNSUMMONABLE_CARD` in `is_summonable_card`. The support gate admits these three single effects. Oracle scenario: hand and
Graveyard revive limits with and without `nocheck`/`nolimit`, the condition arguments, and `CompleteProcedure`.

Field triggers (`EFFECT_TYPE_FIELD` + `TRIGGER_F`/`TRIGGER_O`, range on the field) are now admitted for every event in the single-trigger list
(summon, flip, special summon success, to-grave, leave-field, move, destroyed, remove, to-hand, to-deck) as well as `EVENT_DRAW`. Oracle scenario:
forced and optional delayed field triggers on summon success and move. Hand/deck-range field triggers still need `new_ochain_h`.

Control change: `Duel.GetControl` (single card or group, `reset_phase`/`reset_count`, `zone`, `chose_player`), `Card:IsAbleToChangeControler`,
`Card:IsControlerCanBeChanged`, `field::set_control`, `refresh_control_status` and `Adjust` step 4 (a card whose controller no longer matches
its `EFFECT_SET_CONTROL` goes back) are ported. `move_card` now moves a monster or spell between zones and controllers (`MoveToField` counts the
free zones with `LOCATION_REASON::CONTROL`). `EVENT_CONTROL_CHANGED` is admitted for single and field triggers. The end phase now follows upstream:
`EVENT_PHASE_START+PHASE_END`, the step-17 `PointEvent`, the trigger clears, `EVENT_TURN_END`, and `PhaseEvent`'s scan for a non-permanent
`EFFECT_SET_CONTROL` ("until the End Phase": it is removed at the start of the End Phase's window, which is when the card goes back).
Oracle scenarios: take until the End Phase and watch it return (with an `EVENT_CONTROL_CHANGED` trigger), and a full field (the target is destroyed by rule).
Not ported: `Duel.SwapControl`, `ControlAdjust`, `EFFECT_REMOVE_BRAINWASHING`, trap monsters, `unique_code` cards, conditional or field
`EFFECT_SET_CONTROL`, the other phases' `EVENT_PHASE_START`/`PointEvent` steps, and the `SelectCard` overflow branch is ported but not oracle-tested.

Registered-versus-declared counts (names in `script/names.rs` versus `("Name", fn)` registrations):
Duel 92/242, Card 90/265, Effect 51/60, Group 38/51, Debug 2/13. Ordered by the number of corpus scripts that use them,
the biggest unregistered natives are:
- Duel: `HintSelection` (2449 scripts), `SetPossibleOperationInfo` (1493), `DiscardHand` (798), `GetMZoneCount` (630),
  `GetLocationCountFromEx` (597), `Equip` (512), `IsPlayerCanSpecialSummonMonster` (504), `SSet` (492), `PayLPCost` (424),
  `CreateToken` (415), `IsPlayerCanDiscardDeck` (385), `Overlay` (382), `MoveToField` (365), `SelectOption` (330).
- Card: `EnableReviveLimit` (3772), `IsAbleToGraveAsCost` (1252), `IsRelateToBattle` (981), `IsAbleToRemoveAsCost` (812),
  `GetBattleTarget` (767), `IsAbleToDeck` (745), `IsDestructable` (635), `IsImmuneToEffect` (592),
  `IsCanBeEffectTarget` (581), `GetEquipTarget` (542), `IsSSetable` (495), `CompleteProcedure` (397), `AddCounter` (369).
- Group: `SelectUnselect`, `CheckWithSumEqual`/`SelectWithSumEqual`, `GetBinClassCount`, `GetClass`, `...SumGreater`.
- Effect: `IsActiveType` (323), `IsActivated` (165), `IsActivatable` (54).

### Hint and info natives (corpus-ranked batch)
`Duel.HintSelection` (2449 corpus scripts), `SetPossibleOperationInfo`/`GetPossibleOperationInfo` (`chain::possibleopinfos`),
`ConfirmDecktop` and `DisableShuffleCheck` are registered; oracle scenario checks the messages (`MSG_CARD_SELECTED`,
`MSG_BECOME_TARGET`, `MSG_CONFIRM_DECKTOP`) and the returned values. Duel is now 97/242 registered.

### Phase-keyed effects (Turn / PhaseEvent)
Turn steps now raise `EVENT_PHASE_START+phase` / `EVENT_PHASE+phase` and run `PhaseEvent` with keyed scanning:
`EVENT_PHASE` field continuous effects (`solve_continuous_effect`), forced (`trigger_f`) and optional (`trigger_o`)
field triggers, the SET_CONTROL pheff scan (returns control at End Phase), and the End Phase clears / `TURN_END`.
The `effect_is_supported` gate admits phase codes on global continuous effects and card-registered
FIELD|ACTIONS|CONTINUOUS effects. Oracle scenario `phase_keyed_continuous_and_trigger_effects` (draw optional,
standby forced, main1 start, end phase, next turn) matches frames and logs. Still not ported: `EVENT_PHASE` for
PHASE_BATTLE, hand/deck-range field triggers, `Duel.SwapControl`, `ControlAdjust`. The port remains unfinished.

### Cost-check natives
`Card:IsAbleToGraveAsCost` and `Card:IsAbleToRemoveAsCost` are registered (token, pendulum-on-field, same-location checks, then the
`IsAbleTo*` restriction path). A `EFFECT_CANNOT_USE_AS_COST`, `CANNOT_TO_GRAVE_AS_COST` or redirect effect makes them raise an
explicit not-supported error. Oracle scenario `able_to_cost_checks_gate_an_activation` matches. Card is now 92/265 registered.

`Duel.PayLPCost` (`Unit::PayLpCost`: `MSG_PAY_LPCOST`, `EVENT_PAY_LPCOST`; `EFFECT_LPCOST_CHANGE`/`REPLACE` assert as unported). Oracle scenario
`pay_lp_cost_pays_and_refuses` (pay, too much, zero, bad player) matches. Duel is now 98/242.

`Card:IsAbleToDeck` and `Card:IsAbleToExtra` (leave-confirmed, Extra Deck monster, pendulum checks; any `EFFECT_CANNOT_TO_DECK` effect raises an explicit
not-supported error). Oracle scenario `able_to_deck_and_extra_gate_an_activation` matches. Card is now 94/265.

`Duel.DiscardHand` (`Unit::DiscardHand`: HINT_SELECTMSG 501/504, `SelectCard`, then send to the Graveyard with the current reason player; the filter, exception and extra
arguments follow `filter_matching_card`). Oracle scenario `discard_hand_selects_and_discards` (filter with extra argument, nothing matching) matches. Duel is now 99/242.

`Duel.SelectOption` (`Unit::SelectOption`, `core.select_options`, `MSG_SELECT_OPTION`, `HINT_OPSELECTED` unless the hint flag is false; table or argument-list options).
Oracle scenario `select_option_chooses_with_and_without_hint` matches. Duel is now 100/242.

`Card:IsCanBeEffectTarget([effect])` (the `chain.rs` check now takes the effect) and `Card:IsDestructable([effect])` (plain form complete; the effect form checks
`is_affect_by_effect`, and any `EFFECT_INDESTRUCTABLE*` effect raises an explicit not-supported error; Xyz overlays are not modelled). Oracle scenario
`destructable_and_effect_target_checks` matches over hand, deck and field cards. Card is now 96/265.

`Duel.GetMZoneCount` (card or group excluded from the used-zone bitmap, then `useable_count_other`; the 3-column default bitmap is honoured). Oracle scenario
`mzone_count_excludes_cards_and_groups` (plain, card, group, opponent, zone mask, nil exclusion with another player) matches. `GetLocationCountFromEx` is not ported: it
needs `temp_card`, the EMZONE rule-4 count and the Extra Deck summon variants. Duel is now 101/242.

`Duel.IsPlayerCanDiscardDeck` and `IsPlayerCanDiscardDeckAsCost` (deck size, `EFFECT_CANNOT_DISCARD_DECK`, the top-card cost check through the grave-as-cost path; any
`EFFECT_TO_GRAVE_REDIRECT` field effect raises an explicit not-supported error). Oracle scenario `player_can_discard_deck_checks` matches. Duel is now 103/242.
`IsPlayerCanSpecialSummonMonster` is next but needs the token/stat-override path of `is_player_can_spsummon_monster`.

`Card:IsRelateToBattle` (reads `core.pre_field`, a new field nothing sets until the attack-replay state is ported, so it is only correct outside battle) and
`Card:GetBattleTarget` (`core.attacker`/`attack_target`). Oracle scenario `battle_relation_natives_without_a_battle` matches (no attack in progress). Card is now 98/265.

`Card:IsImmuneToEffect` (`!is_affect_by_effect`: the summoning-status rule; an `EFFECT_IMMUNE_EFFECT` effect raises an explicit not-supported error because the
`immune_effect` list is not modelled). Oracle scenario `immune_to_effect_without_immunity_effects` matches. Card is now 99/265.

`Card:IsSSetable` (`is_setable_szone`: free Spell/Trap zone through `useable_count_other`, monster, forbidden status; `EFFECT_MONSTER_SSET`, `EFFECT_CANNOT_SSET` and
`EFFECT_SSET_COST` raise explicit not-supported errors). Oracle scenario `ssetable_checks` matches over hand and field cards. Card is now 100/265.

`Duel.SSet` (`Unit::SpellSetGroup`): the whole upstream flow for Spell/Trap cards, including a `SelectPlace` prompt per card, the lowest-used-zone placement quirk,
`MSG_SET`, `MSG_CONFIRM_CARDS`, `MSG_SHUFFLE_SET_CARD` (old locations, then the chosen sequences are swapped in), `EVENT_SSET` over the group and the `PointEvent`. Monsters
(`EFFECT_MONSTER_SSET`) and `EFFECT_CANNOT_SSET`/`SSET_COST` assert as unported. Oracle scenario `duel_sset_sets_a_group_with_place_prompts` (two hand cards, two prompts, repeat,
empty group) matches frame for frame. Duel is now 104/242.

`Duel.CreateToken` (`duel::new_card`: card data from the host, owner and controller set, no location, the Lua object registered and the script's `initial_effect` run when the
code is non-zero, nested inside the running native). A missing forced `initial_effect` now logs the stack trace first as `ret_fail` does (empty outside a running native).
Oracle scenario `create_token_makes_an_unplaced_card` matches frames and logs. Not ported: the shared `infos.card_id` counter (`cardid`), and the token's later summon. Duel is now 105/242.

`Duel.IsPlayerCanSpecialSummonMonster` (card data from the host overridden by setcodes/type/ATK/DEF/level/race/attribute, checked through `is_player_can_spsummon` against the
temporary card, which is the same lazily created code-0 card `Effect.GlobalEffect` uses). Oracle scenario `player_can_special_summon_monster_checks` (link/face-down position
narrowing, `pos` 0, other player, bad player, token type) matches. Duel is now 106/242.

Card counters: `Card:EnableCounterPermit`, `SetCounterLimit`, `IsCanAddCounter`, `AddCounter`, `GetCounter`, `GetAllCounters`, `HasCounters` over `Card::counters`
(`MSG_ADD_COUNTER`, `EVENT_ADD_COUNTER+type` single event, `MSG_REMOVE_COUNTER` when the permit effect goes away, the `QUERY_COUNTERS` block, counters cleared by the
leave/to-field resets). The permit and limit effects are native single effects without a Lua handle (admitted by the support gate). Not ported: `RemoveCounter`,
`RemoveAllCounters`, `IsCanRemoveCounter`, the `Duel` counter functions, `EFFECT_CANNOT_PLACE_COUNTER` (explicit error), the `RESET_DISABLE` counter pass (asserts).
Oracle scenario `card_counters_are_permitted_limited_and_added` (limit, singly, permit for another type, location override) matches. Card is now 107/265.

`Card:RemoveCounter` (`Unit::RemoveCounter`, the card path of `Processors::RemoveCounter`: step 3's event is skipped as upstream), `RemoveAllCounters`, `IsCanRemoveCounter`.
`EFFECT_RCOUNTER_REPLACE` effects assert or raise as unported. The counters oracle scenario now covers them (remove some, too many, an absent type, remove all). Card is now 110/265.

## Summon/reason/status getters

- `Card.IsSummonLocation`, `IsSummonPlayer`, `IsDisabled`, `GetReasonCard`, `CancelToGrave`; `Effect.GetActiveType`, `IsActiveType`. Oracle scenario `summon_reason_and_status_getters` matches.
- Fix found by the oracle: a never-summoned card's summon player is 0 upstream (zero-initialised), not `PLAYER_NONE`; `GetSummonPlayer` had the same bug.
- Card is now 116/265 by count of registered natives; the port is still unfinished.

## IsCanTurnSet / IsCanChangePosition / IsDiscardable

- `Card.IsCanTurnSet`, `IsCanChangePosition`, `IsDiscardable`; oracle scenario `turn_set_position_and_discardable_checks` matches. `EFFECT_CANNOT_TURN_SET` is read by `IsCanTurnSet` and by `ChangePos` (card and player forms, as `card::is_capable_turn_set`). `EFFECT_CANNOT_DISCARD_HAND` effects raise a "not ported yet" error (their condition callbacks are not run).
- Card is now 119/265; the port is still unfinished.

## Duel.IsEnvironment

- `Duel.IsEnvironment(code[, player[, location]])` over face-up, effect-enabled field cards; oracle scenario `is_environment_checks_field_cards` matches. An available `EFFECT_CHANGE_ENVIRONMENT` effect (only consulted when no Field Spell is enabled) raises a "not ported yet" error.
- Duel is now 107/242; the port is still unfinished.

## Duel.SortDecktop / SortDeckbottom

- New units `SortCard` (MSG_SORT_CARD, retry on a bad permutation, SIMPLE_AI skip) and `SortDeck`; natives `Duel.SortDecktop`, `Duel.SortDeckbottom`. Oracle scenario `sort_decktop_and_deckbottom_reorder_the_deck` matches frames and logs, including the invalid-count and opponent-deck calls.
- The MSG_MOVE emitted by a deck sort carries code 0 (upstream writes a literal 0), so `emit_move_pair` now takes the code explicitly. The `GLOBALFLAG_DECK_REVERSE_CHECK` MSG_DECK_TOP branch is omitted (reverse-deck effects are refused at registration).
- Duel is now 109/242; the port is still unfinished.

## Duel.TossCoin / TossDice / GetCoinResult / GetDiceResult

- New units `TossCoin` and `TossDice` (MSG_TOSS_COIN/DICE, `EVENT_TOSS_*_NEGATE` then `EVENT_TOSS_*`), `Core.coin_results` / `dice_results`. Oracle scenario `toss_coin_and_dice_roll_and_report` matches frames, logs and the random sequence, including the count clamp (coins > 5) and the invalid-player/zero-count early returns.
- `EFFECT_TOSS_COIN/DICE_REPLACE` and `_CHOOSE` effects are ported from `field::process(Processors::TossCoin&)` / `TossDice&` (unit tests `toss_tests` in `processor/ops.rs`; written after the oracle was removed, so not oracle-checked). A replaced toss sends no message, raises no event and draws no random number; a chosen one is reported like a toss.
- Duel is now 113/242; the port is still unfinished.

## Duel.RaiseEvent / RaiseSingleEvent / CheckEvent; custom events

- `Duel.RaiseEvent` (card or group), `Duel.RaiseSingleEvent`, `Duel.CheckEvent` (plain and the seven-value info form). Oracle scenario `raise_event_and_check_event_reach_continuous_effects` matches (a global continuous effect on `EVENT_CUSTOM + 7` sees the group, players, value, reason effect, reason and reason player; `CheckEvent` is true only while the event is pending).
- The support gate now admits single triggers, field triggers, field continuous and global continuous effects keyed by `EVENT_CUSTOM + n`, because every raise site of such a code is a Lua native that is ported. Quick effects on custom events are still outside the gate.
- Duel is now 116/242; the port is still unfinished.

## Overlay getters (no Xyz materials yet)

- `Card.GetOverlayCount` / `GetOverlayGroup` / `GetOverlayTarget`, `Duel.GetOverlayCount` / `GetOverlayGroup`. They are exact only while no card can hold materials (`Duel.Overlay` and Xyz summon are unported, so none can). Oracle scenario `overlay_getters_without_xyz_materials` matches. Revisit when Xyz lands.
- The harness prints both cores' logs on a frame mismatch when `OCG_SHOW_LOGS` is set.
- Duel is now 118/242, Card 122/265; the port is still unfinished.

## Duel.MoveSequence

- `Duel.MoveSequence(card, sequence[, location])` on top of the existing same-zone `move_card`: location/sequence validation errors, the `is_affect_by_effect` gate, then `EVENT_MOVE` as a single and a group event. Oracle scenario `move_sequence_moves_within_a_zone` matches (same slot, occupied slot, success with previous sequence, Field Zone, error paths).
- Moving inside the Pendulum Zone (`LOCATION_PZONE`) raises "not ported yet"; the pzone flag is not tracked.
- Duel is now 119/242; the port is still unfinished.

## Duel.MoveToField

- `Duel.MoveToField(card, move_player, player, location, positions, enable[, zone])` for `LOCATION_MZONE`, `LOCATION_SZONE` and `LOCATION_FZONE` over the existing `MoveToField` unit. Oracle scenario `move_to_field_places_cards_with_prompts` matches frames, logs and every prompt-time state query (place and position prompts, single position skip, same-zone and non-field destinations returning early with the stale result).
- Fixes found on the way: the unit now honours `confirm` (a single allowed zone is still asked for unless the caller passed `confirm = false`; only `SpellSetGroup` does), and the native clears `STATUS_EFFECT_ENABLED` and bumps the event id even when the destination turns out not to be a field zone, as upstream does.
- Pendulum, main/extra monster zone destinations raise "not ported yet". `Duel.ReturnToField` is still unported.
- Harness: a query mismatch now reports the first differing byte with context.
- Duel is now 120/242; the port is still unfinished.

## Duel.SwapSequence

- `Duel.SwapSequence(card1, card2)` for two cards of one controller in the same Monster or Spell/Trap Zone: swaps the slots, records the previous place, writes `MSG_SWAP`, and raises `EVENT_MOVE` for each card and for the pair. Oracle scenario `swap_sequence_swaps_two_monsters` matches (cross-controller, cross-location and self swaps are no-ops).
- Duel is now 121/242; the port is still unfinished.

## Equip / card-target getters (no relations yet)

- `Card.GetEquipTarget`, `GetEquipGroup`, `GetCardTarget`, `GetFirstCardTarget`, `GetCardTargetCount`, `IsHasCardTarget`, `GetOwnerTarget`, `GetOwnerTargetCount`. They are exact only while no equip or card-target relation can exist: `Duel.Equip` and `Card.SetCardTarget` are unported, so none can. Oracle scenario `equip_and_target_getters_without_relations` matches. Revisit when either lands.
- Card is now 130/265; the port is still unfinished.

## Reason / scale / text-stat / destination getters

- `Card.GetReasonPlayer`, `GetReasonEffect`, `GetLeftScale`, `GetRightScale`, `GetTextAttack`, `GetTextDefense`, `GetDestination`, `GetEquipCount`, `GetPreviousEquipTarget`. Oracle scenario `reason_scale_text_and_destination_getters` matches, including the values after a `SendtoGrave` and a `SendtoDeck`.
- Oracle finding: an untouched card's reason player is 0 upstream (zero-initialised), not `PLAYER_NONE`.
- Scale getters return the printed scale (no pendulum zone, no scale effects yet).
- Card is now 139/265; the port is still unfinished.

## Player-level "can do" checks

- `Duel.IsPlayerCanRelease`, `IsPlayerCanRemove`, `IsPlayerCanSendtoHand`, `IsPlayerCanSendtoGrave`, `IsPlayerCanSendtoDeck`, `CanPlayerSetSpellTrap` in the player-only and per-card forms (an Extra Deck monster sent to hand also checks the deck restriction). Oracle scenario `player_can_do_checks_without_restrictions` matches. A restriction effect without a target function makes the answer false as upstream; one with a target function raises "not ported yet" (its condition would have to run).
- Duel is now 127/242; the port is still unfinished.

## Effect activation getters, Duel.CheckTiming / GetEnvironment

- `Effect.IsActivated`, `GetActivateLocation`, `GetActivateSequence`; `Duel.CheckTiming`, `Duel.GetEnvironment` (an available `EFFECT_CHANGE_ENVIRONMENT` effect raises "not ported yet"). Oracle scenario `timing_environment_and_activation_position_getters` matches, with the getters read in a condition and inside the resolving operation.
- Duel is now 129/242; the port is still unfinished. `Duel.GetDrawCount` is not done because the Rust duel has no per-player draw count yet.

## Group.GetClass / GetBinClassCount

- `Group:GetClass(f, ...)` (ascending table of distinct values) and `Group:GetBinClassCount(f, ...)` (popcount of the ORed values), built on the existing operation-value helper. Oracle scenario `group_class_and_bin_class_count` matches (extra arguments, empty groups).
- Group is now 40/51 natives registered by my count; the port is still unfinished.

## Group.CheckWithSumEqual / CheckWithSumGreater

- Ports of `field::check_with_sum_limit(_m)` and `check_with_sum_greater_limit(_m)` plus the two Lua checks (two-value cards in the high half of the value, `min`/`max` clamping, the "value function returned 0" error, extra arguments, the second `should_continue` result). Oracle scenario `group_sum_checks` matches across a dozen cases.
- The "must select" list (`Duel.SetSelectedCard` / `GrabSelectedCard`) is always empty because those natives are unported; the `Select*` forms (`SelectWithSumEqual`, `SelectWithSumGreater`) need the `SelectSum` prompt and are still unported.
- Group is now 42/51 natives registered; the port is still unfinished.

## Duel.SelectPosition

- `Duel.SelectPosition(player, card, positions)` over the existing `SelectPosition` unit (zero positions and single positions answer without a prompt). Oracle scenario `select_position_prompts_and_shortcuts` matches.
- Duel is now 130/242; the port is still unfinished. `Duel.Win` is blocked on match-end state (`win_player`) the Rust core does not model yet.

## Announce natives

- `Duel.AnnounceRace`, `AnnounceAttribute`, `AnnounceNumber` (stack or table), `AnnounceNumberRange` (also `AnnounceLevel`, an alias upstream), `AnnounceType`, `AnnounceCoin`. New units `AnnounceMask` (race/attribute) and `AnnounceNumber`; `AnnounceType` and `AnnounceCoin` ride on the existing `SelectOption` unit. Oracle scenario `announce_natives_prompt_and_report` matches frames and logs, including the swapped/excluded range, the empty range, count 0, and the invalid-race/attribute errors.
- `Duel.AnnounceCard` (the card-declaration opcode machine) is still unported.
- Duel is now 137/242; the port is still unfinished.

## Chain-info natives

`Duel.CheckChainUniqueness`, `Duel.GetChainEvent`, `Duel.GetOperationCount`, `Duel.ClearTargetCard` and `Duel.GetTargetCount` are ported and covered by the `chain_event_operation_count_and_target_count` oracle scenario (frames and logs match). Duel natives are now 142/242. The port is still unfinished.

`Duel.SetCoinResult` and `Duel.SetDiceResult` are ported (covered by the toss scenario). Duel natives are now 144/242. The port is still unfinished.

`Duel.GetStartingHand`, `Duel.CheckSummonedCount` and `Duel.IncreaseSummonedCount` are ported (scenario `summoned_count_and_starting_hand_getters`). An `EFFECT_EXTRA_SUMMON_COUNT` value call in IncreaseSummonedCount raises "not ported yet". Duel natives are now 147/242. The port is still unfinished.

`Duel.Win` is ported along with `core.win_player`/`win_reason` and the full `win_check` (including EFFECT_CANNOT_LOSE_LP/DECK/EFFECT), covered by `duel_win_reports_after_adjust`. Match-end handling is still not modelled. Duel natives are now 148/242. The port is still unfinished.

`Duel.IsPlayerCanSummon`, `CanPlayerSetMonster`, `IsPlayerCanFlipSummon`, `IsPlayerCanSpecialSummon`, `IsPlayerCanSpecialSummonCount` and `IsPlayerCanAdditionalSummon` are ported, including player-effect target conditions (scenario `player_can_summon_family_with_and_without_restrictions`). `EFFECT_LEFT_SPSUMMON_COUNT` asserts as not ported; spsummon count-limit effects are not modelled. Duel natives are now 154/242. The port is still unfinished.

Card natives `SetReason`, `SetReasonCard`, `SetReasonEffect`, `SetReasonPlayer` (0/1 only; PLAYER_NONE/ALL raise "not ported yet"), `IsSummonType` and `IsExactType` (without summon-context arguments) are ported (scenario `card_reason_setters_summon_type_and_exact_type`). The port is still unfinished.

`Card.GetSetCard` (no summon-context arguments), `GetOriginalSetCard` and `IsOriginalSetCard` are ported (covered by `is_set_card_matches_archetypes_and_sub_archetypes`). The previous-setcode natives need `previous.code`/`previous.setcodes`, which the port does not track yet. The port is still unfinished.

Link and column getters are ported (`card_link.rs`): `Card.IsLinkMarker`, `GetLinkedGroup`/`Count`/`Zone`, `GetFreeLinkedZone`, `GetMutualLinkedGroup`/`Count`/`Zone`, `IsLinked`, `IsExtraLinked`, `GetColumnGroup`/`Count`/`Zone` and `IsAllColumn`. Scenario `link_zone_column_and_linked_group_getters` uses real link monsters (the harness now maps any `Card.code` above 1 to that real card). Marker effects (`EFFECT_ADD/REMOVE/CHANGE_LINKMARKER`) are not applied by `link_marker()`, and `EFFECT_BECOME_LINKED_ZONE` asserts as not ported. The Extra Monster Zone paths run only under `DUEL_EMZONE`, which no scenario enables yet. The port is still unfinished.

Duel-level `GetLinkedGroup`, `GetLinkedGroupCount`, `GetLinkedZone` and `GetFreeLinkedZone` are ported on top of `field_linked_zone` (covered in the link scenario). Duel natives are now 158/242. The port is still unfinished.

Card `IsAbleToHandAsCost`, `IsAbleToDeckAsCost`, `IsAbleToExtraAsCost` and `IsAbleToDeckOrExtraAsCost` are ported (scenario `able_to_hand_deck_extra_as_cost`); like the grave/remove variants they raise "not ported yet" when a cost-restriction or redirect effect exists. The port is still unfinished.

Card `IsReleasable` and `IsReleasableByEffect` are ported (scenario `is_releasable_and_releasable_by_effect`); release-restriction effects raise "not ported yet". The port is still unfinished.

Card `GetTributeRequirement` is ported (scenario `get_tribute_requirement_by_level`); `EFFECT_DECREASE_TRIBUTE` effects raise "not ported yet". The port is still unfinished.

`Duel.GetReleaseGroup` and `Duel.GetReleaseGroupCount` are ported without the filter-function form of `get_release_list` (scenario `release_group_and_count`); release-restriction and `EFFECT_EXTRA_RELEASE*` effects raise "not ported yet". Duel natives are now 160/242. The port is still unfinished.

`Duel.GetTributeGroup` and `Duel.GetTributeCount` are ported (covered in `release_group_and_count`) without double/triple-tribute, extra-release, tribute-limit and add-extra-tribute effects (these raise "not ported yet"). Duel natives are now 162/242. The port is still unfinished.

`Duel.Readjust` (with the per-card `readjust_map`) and `Duel.AdjustInstantly` are ported (scenario `readjust_and_adjust_instantly_run_without_side_effects`). The fourth `Readjust` of one card, which upstream sends to the Graveyard, raises "not ported yet". Duel natives are now 164/242. The port is still unfinished.

Card `IsNotTuner`, `GetOriginalCodeRule` and `IsOriginalCodeRule` are ported (scenario `is_not_tuner_and_original_code_rule`); `EFFECT_NONTUNER` and `EFFECT_ADD_CODE` effects raise "not ported yet". The port is still unfinished.

Effect `IsActivatable` is ported on top of `effect_is_activateable` (scenario `effect_is_activatable_checks_conditions_and_locations`), so it inherits that function's supported-effect limits. The port is still unfinished.

`Group.SelectWithSumEqual` and `Group.SelectWithSumGreater` are ported with a `SelectSum` unit (`MSG_SELECT_SUM`, response validation and retry) and per-card sum parameters (scenario `group_select_with_sum_equal_and_greater`). `must_select_cards` is still always empty. Group natives: only `SelectUnselect` and the Lua-ref helpers remain unregistered. The port is still unfinished.

`Duel.SetSelectedCard`, `Duel.GrabSelectedCard` and `core.must_select_cards` are modelled: the `Group.CheckWithSum*`/`SelectWithSum*` natives and the `SelectSum` prompt now honour the must-select cards (`check_with_sum_limit_m` and its greater variant), covered in `group_select_with_sum_equal_and_greater`. Release-group selection does not use them yet. Duel natives are now 166/242. The port is still unfinished.

`Duel.ChangeTargetCard`, `ChangeTargetPlayer`, `ChangeTargetParam` and `CheckChainTarget` are ported (scenario `change_target_and_check_chain_target`, including the relation updates and `MSG_BECOME_TARGET`). Duel natives are now 170/242. The port is still unfinished.

`Duel.GetLocationCountFromEx` and `Duel.GetUsableMZoneCount` are ported with the Extra Deck summoning rules (`get_useable_count_fromex`, `get_spsummonable_count_fromex[_rule4]`, `get_rule_zone_fromex`, `check_extra_link`), including the temporary card and the excluded card/group forms. Scenarios `location_count_from_ex_and_usable_mzone_count` (no EMZ) and `location_count_from_ex_with_extra_monster_zones` (EMZONE + FSX_MMZONE, via the new `run_full` flags override) match the oracle. Duel natives are now 172/242. The port is still unfinished.

`Card.GetSynchroLevel`, `GetRitualLevel` and `IsXyzLevel` are ported with `EFFECT_SYNCHRO_LEVEL`, `EFFECT_RITUAL_LEVEL` and `EFFECT_XYZ_LEVEL` accepted by the effect-support gate (scenario `synchro_ritual_and_xyz_level_checks`; the oracle rejects a nil summoned card, so do we). The port is still unfinished.

`Card.GetCardID`, `GetTurnID`, `GetTurnCounter`, `SetTurnCounter` (with its `MSG_CARD_HINT`) and `GetBattlePosition` are ported (scenario `card_id_turn_id_and_turn_counter`). Two oracle-observed facts: card ids start at 2 because the temporary card takes id 1, and `temp.position` starts as `UINT32_MAX`, so `GetBattlePosition` returns that until the attack procedure is ported. The port is still unfinished.

The `previous.*` snapshot (code, second code, type, level, rank, attribute, race, attack, defense, added setcodes) is now recorded when a card leaves the field, in `SendTo` step 2 as upstream does, and `Card.GetPreviousCodeOnField`, `GetPreviousTypeOnField`, `GetPreviousLevelOnField`, `GetPreviousRankOnField`, `GetPreviousAttributeOnField`, `GetPreviousRaceOnField`, `GetPreviousAttackOnField`, `GetPreviousDefenseOnField`, `GetPreviousSetCard` and `IsPreviousSetCard` read it (scenario `previous_on_field_stats_and_setcodes`, covering face-up and face-down cards). The port is still unfinished.

`Card.SetStatus`, `GetCardEffect`, `GetOwnEffects` and `GetEffectCount` are ported (scenario `card_effect_queries_and_set_status`; `GetCardEffect` covers single, field and aura effects, not the unmodelled equip, target and Xyz-material sources). The port is still unfinished.

`Card.CreateRelation`, `ReleaseRelation`, `IsRelateToCard`, `CreateEffectRelation`, `ReleaseEffectRelation` and `ClearEffectRelation` are ported, with the card-to-card relations dropped on `RESET_EVENT` as upstream does (scenario `card_and_effect_relations`). The port is still unfinished.

`Card.SetMaterial`, `GetMaterial`, `GetMaterialCount` (the list is cleared by `SummonRule` and `MonsterSet` as upstream does), `IsGeminiState`, `EnableGeminiState` (its `EFFECT_GEMINI_STATUS` effect and client hint) and `GetActivateEffect` are ported (scenario `materials_gemini_state_and_activate_effect`). Known gap: engine-created effects such as the revive-limit and gemini markers have no Lua object yet, so `GetCardEffect`/`GetOwnEffects` would return nil for them. `Card.SetUniqueOnField`/`CheckUniqueOnField` were looked at and deferred: they need `unique_cards`, `adjust_self_destroy_set` and the `SelfDestroyUnique` prompt, and touch about fifteen placement sites. The port is still unfinished.

`Card.IsSummonable`, `IsMSetable` (default procedure only: a procedure effect, a minimum tribute count or a zone mask raises a "not ported yet" error) and `CanAttack` are ported on top of the effect-free summon rules the idle command already used, now with an `ignore_count` variant (scenario `is_summonable_is_msetable_and_can_attack`). The port is still unfinished.

`Duel.Summon` and `Duel.MSet` are ported for the default procedure (a procedure effect, minimum tribute count or zone mask raises a "not ported yet" error). Inside a chain the queued `SummonRule`/`MonsterSet` is held in `core.reserved` with `core.summoning_card` and released when the chain link resolves (`SolveChain` step 10) or the chain ends (step 12), as upstream does; the summon unit gained an `ignore_count` flag. Scenarios `duel_summon_runs_after_the_chain_resolves` and `duel_mset_runs_after_the_chain_resolves` match the oracle, including the zone prompt and every prompt-time query. The test harness also gained `OCG_TRACE_FRAMES=1` to print each frame id. Duel natives are now 174/242. The port is still unfinished.

`Duel.EnableGlobalFlag`, `GetDrawCount` (with `EFFECT_DRAW_COUNT`), `IsSummonCancelable`, `GetCounter`, `GetCardFromCardID` and `GetCardSetcodeFromCode` are ported (scenario `field_counters_draw_count_and_card_lookup_natives`). Duel natives are now 180/242. The draw phase still reads the draw-per-turn value directly instead of `get_draw_count`. The port is still unfinished.

`Duel.IsCanAddCounter`, `IsCanRemoveCounter` and `RemoveCounter` are ported, with the `SelectCounter` prompt unit (`MSG_SELECT_COUNTER`, per-card counts, retry on invalid answers) and the field path of `RemoveCounter` (select, remove, `EVENT_REMOVE_COUNTER`). `EFFECT_CANNOT_PLACE_COUNTER` and `EFFECT_RCOUNTER_REPLACE` effects still raise a "not ported yet" error. Scenario `duel_remove_counter_selects_counters_and_checks`. Duel natives are now 183/242. The port is still unfinished.

`Duel.SelectDisableField` (including the `all_field` form and the filter argument) and `Duel.SelectFieldZone` are ported on the existing `SelectPlace` unit (scenario `select_disable_field_and_field_zone`). A duel with `DUEL_PZONE` set stops with a "not ported yet" panic because the pendulum zones are not modelled. Duel natives are now 185/242. The port is still unfinished.

## Slice: Duel.ShuffleSetCard

- `Duel.ShuffleSetCard` ported (RNG shuffle of facedown set cards, `MSG_SHUFFLE_SET_CARD`, `EVENT_MOVE` per card and for the group); oracle scenario matches frames, logs and queries. Xyz-material trailer entries are always empty (overlays not modelled).
- `SwapDeckAndGrave` and `AnnounceCard` are still unported. The port is unfinished.

## Slice: Duel.SwapDeckAndGrave

- `Duel.SwapDeckAndGrave` ported (previous-location bookkeeping, field-effect cancel/apply, extra-deck monsters routed to the Extra Deck, `MSG_SWAP_GRAVE_DECK` with bit mask, deck shuffle, `EVENT_LEAVE_GRAVE` single and group). Oracle scenario matches.
- `AnnounceCard` and the other listed natives remain. The port is unfinished.

## Slice: Duel.AnnounceCard

- `Duel.AnnounceCard` ported with a new `Unit::AnnounceCard` and the opcode-stack `is_declarable` filter (cdb lookup, alias/token rules, retry on an invalid declaration, `HINT_CODE`). Oracle scenario covers type filter, default, `OPCODE_ISCODE`, a combined race expression and the invalid-parameter error.
- Remaining unported natives and larger pieces are unchanged. The port is unfinished.

## Slice: Duel.SelectCardsFromCodes

- `Duel.SelectCardsFromCodes` ported with `Unit::SelectCardCodes`, `core.select_cards_codes` and `return_card_codes`; supports index tables, cancel (nil), the `max == 0` shortcut and upstream's lenient boolean check on argument 5. Oracle scenario matches.
- Remaining unported natives and larger pieces are unchanged. The port is unfinished.

## Slice: Duel.CheckReleaseGroup(Ex) / SelectReleaseGroup(Ex)

- Ported with `Unit::SelectRelease` (hint 500, `SelectCard`, operated set, min check), the `check_field` zone/forced-zone accounting for `CheckReleaseGroup`, filters, exception card/group, `use_oppo`. Oracle scenario matches frames and logs.
- Not ported: extra-release effects (EFFECT_EXTRA_RELEASE*) and the `must_choose_one` SelectUnselect path (a `SelectReleaseGroup` with `check_field` that has to free a zone raises a "not ported" error). Tribute natives (`SelectTribute`, `CheckTribute`) still remain. The port is unfinished.

## Slice: Duel.CheckTribute / Duel.SelectTribute

- Ported. `CheckTribute` follows `field::check_tribute`; `SelectTribute` drives the existing `Unit::SelectTribute`, now taking a target, `toplayer` and `core.release_cards` (the Summon path is unchanged). Oracle scenario matches frames and logs.
- Not ported: tributes with double/triple-tribute or extra-release effects (script error), and a `SelectTribute` with no free zone (needs `SelectUnselectCard`; script error). The port is unfinished.

## Slice: Group.SelectUnselect and the full SelectRelease unit

- New `Unit::SelectUnselectCard` (`MSG_SELECT_UNSELECT_CARD`, retry rules, cancel/finish) and `Group:SelectUnselect`. `Unit::SelectRelease` now carries `check_field`/`to_check`/`toplayer`/`zone` and the `must_choose_one` flow (steps 2-3 with select/unselect), so `Duel.SelectReleaseGroup` that must free a monster zone works; the "not ported" error for it is gone. Oracle scenarios for both match frames and logs.
- Still unported: the `SelectTribute` full-field path (steps 1-3 of `Processors::SelectTribute`) and extra-release effects. The port is unfinished.

## Slice: Duel.SelectTribute with a full field

- `Processors::SelectTribute` steps 1-3 (must-free-a-zone flow over `SelectUnselectCard`) ported for the Lua `Duel.SelectTribute` path; the old "not ported" error is gone. Oracle scenario (five own monsters, level-8 target, cancel) matches frames and logs. The Summon rule still uses its own simplified first step.
- Extra-release and double/triple-tribute effects remain unported. The port is unfinished.

## Slice: card-target relations

- `Card.SetCardTarget`/`CancelCardTarget` and the real `GetCardTarget`, `GetFirstCardTarget`, `GetCardTargetCount`, `IsHasCardTarget`, `GetOwnerTarget`, `GetOwnerTargetCount`. `Card` gains `target_cards`/`target_owner`; `MSG_CARD_TARGET`/`MSG_CANCEL_TARGET` emitted; `QUERY_TARGET_CARD` now encodes the real list; `clear_card_target` runs where upstream calls it (leaving the field in SendTo steps 4 and 10, `MoveToField`, turning face-down), including removing owner-related single effects. Oracle scenario matches frames and logs.
- Equip relations (`Duel.Equip`, `EquipComplete`, unequip on leave, `GetEquip*`) are still unported, as are the xyz-material call site of `clear_card_target` and target-effect disable bookkeeping. The port is unfinished.

## Slice: Duel.ConfirmExtratop / Duel.DisableSelfDestroyCheck

- `Duel.ConfirmExtratop` (`MSG_CONFIRM_EXTRATOP`, returns the top extra-deck group; pendulum extra count is zero) and `Duel.DisableSelfDestroyCheck` (stores `core.selfdes_disabled`; defaults to true when called without an argument, as upstream's `lua_get<bool, true>` does). Oracle scenario matches.
- Equip (`Duel.Equip`) was investigated and deferred: it needs `EFFECT_EQUIP_LIMIT` support in the effect gate, the equip-check adjustment and `TYPE_EQUIP` activation handling. The port is unfinished.

## Slice: xyz overlay model / Duel.Overlay

- Cards carry `xyz_materials`, `overlay_target`, `pre_overlay_target`; `Duel.Overlay`, `Duel.GetOverlayCount/GetOverlayGroup`, `Card.GetOverlayCount/GetOverlayGroup/GetOverlayTarget` are real.
- Overlay materials report `LOCATION_OVERLAY` locations and are detached when sent elsewhere; field queries report overlay counts and card queries list material codes.
- Oracle scenario `overlay_attaches_and_detaches_materials` matches frames, logs and queries.
- Not modelled: `Duel/Card.CheckRemoveOverlayCard/RemoveOverlayCard`, EVENT_DETACH_MATERIAL, xmaterial effects, `OCG_DuelQuery` with an overlay location (needs an overlay_seq argument), detach on destroy/release paths other than SendTo.

## Slice: RemoveOverlayCard / CheckRemoveOverlayCard

- `Duel.CheckRemoveOverlayCard`, `Duel.RemoveOverlayCard`, `Card.CheckRemoveOverlayCard`, `Card.RemoveOverlayCard` and the `RemoveOverlay` unit (select materials, send to grave with the caller's reason) are ported.
- Oracle scenario `remove_overlay_cards_sends_selected_materials_to_grave` matches.
- Not modelled: `EFFECT_OVERLAY_REMOVE_REPLACE`; when such a continuous effect exists the natives raise a "not ported yet" script error rather than guessing.

## Slice: attack/battle bookkeeping getters

- Cards track `attack_announce_count`, `attacked_count`, `attacked_cards`, `battled_cards` (upstream `attacker_map`, keyed by `fieldid_r`, `0` = direct); the core tracks `battled_count`. They are updated in the effect-free battle command (announce, attack start, damage step) and reset on turn start and on the matching `Card::reset` events.
- `Card.GetAttackedGroup/GetAttackedGroupCount/GetAttackedCount/GetBattledGroup/GetBattledGroupCount/GetAttackAnnouncedCount/IsDirectAttacked` and `Duel.GetBattledCount` are ported; oracle scenario `attack_bookkeeping_getters_after_a_direct_attack` (direct attack) matches.
- Not modelled: the second Battle Phase and ForcedBattle resets, replayed attacks (`is_replaying_attack`), `attack_state_count`, and effect-bearing battle events such as `EVENT_BATTLED` (still refused by the effect gate).

## Slice: battle flag natives

- `Duel.AttackCostPaid`, `IsAttackCostPaid`, `IsDamageCalculated`, `GetBattleDamage`, `ChangeBattleDamage` are ported with `core.attack_cost_paid` and `core.damage_calculated` (set where upstream sets them in the battle command). Oracle scenario `battle_damage_and_flag_natives_during_a_direct_attack` matches.
- Not modelled: the "cancel the attack cost" branch of the attack announcement (needs effect-bearing battle), `NegateAttack`, `ChangeAttacker/ChangeAttackTarget`, `ForceAttack`, `CalculateDamage`, `ChainAttack`.

## Slice: unique-on-field (data, check and gate)

- `Card.SetUniqueOnField` (code form) stores `unique_pos/unique_code/unique_location` and registers the `EFFECT_UNIQUE_CHECK` marker; `Card.CheckUniqueOnField` runs the full `field::check_unique_onfield` card-vs-field check. Oracle scenario `check_unique_on_field_counts_matching_cards` matches.
- Deliberately not ported: the function form of `SetUniqueOnField` (script error), `core.unique_cards`, `adjust_self_destroy_set`/`SelfDestroyUnique`, and the `check_unique_onfield` call sites in summon/move/set paths. A unique card that would enter the field (or is already on it) is refused with an error from `card_apply_field_effect`/`set_unique_on_field`, so the gap fails loudly instead of diverging silently.

## Slice: Card.SetHint

- `Card.SetHint(type, value)` emits `MSG_CARD_HINT` (ignored for `type >= CHINT_DESC_ADD`); oracle scenario `card_set_hint_emits_card_hint` matches.
- `Card.ReverseInDeck` and `Card.SetSPSummonOnce` stay unported: both set global flags (`GLOBALFLAG_DECK_REVERSE_CHECK`, `GLOBALFLAG_SPSUMMON_ONCE`) whose consumers are still gated.

## Slice: Card.IsSummonCode, Card.GetUnionCount

- `Card.IsSummonCode(scard, sumtype, player, code...)` is ported for cards without conditional (operation-bearing) `EFFECT_ADD_CODE/REMOVE_CODE/CHANGE_CODE` effects; with one it raises a "not ported yet" error. `Card.GetUnionCount` returns `0, 0` because equip relations are never created (`Duel.Equip` is unported). Oracle scenario `is_summon_code_matches_card_names` matches.
- `Card.CheckEquipTarget/CheckUnionTarget` remain unported: they need `is_affected_by_effect(code, target)` with `EFFECT_EQUIP_LIMIT`/`EFFECT_UNION_LIMIT`.

## Slice: Card.CheckEquipTarget / CheckUnionTarget

- Added `card_is_affected_by_effect_for` (upstream `is_affected_by_effect(code, target)`: single and aura sources; the equip, target and Xyz-material sources are not modelled) and `Card.CheckEquipTarget/CheckUnionTarget` on top of it. The union-count conditions are trivially true while equip relations do not exist. `EFFECT_EQUIP_LIMIT`/`EFFECT_UNION_LIMIT` single effects now pass the support gate (they are read only here). Oracle scenario `check_equip_target_reads_the_equip_limit` matches.
- `Duel.Equip`/`EquipComplete` are still unported.

## Slice: Duel.Equip / EquipComplete and the equip relation

- Cards carry `equiping_target`, `pre_equip_target`, `equiping_cards`; the core carries `equiping_cards` (step-equipped cards). `Card::equip/unequip` (with `MSG_EQUIP`), the full `Equip` unit (target/zone checks, send-to-grave fallback, re-equip, move to the Spell/Trap Zone, the `EFFECT_ADD_TYPE`/`CHANGE_TYPE` type effect, `EVENT_EQUIP` raises), `Duel.Equip`, `Duel.EquipComplete`, `Card.GetEquipTarget/GetEquipGroup/GetEquipCount/GetPreviousEquipTarget`, real `GetUnionCount` and the union conditions of `CheckEquipTarget/CheckUnionTarget` are ported.
- Queries now report `QUERY_EQUIP_CARD` and the equip-adjusted card type (only unconditional plain-valued type effects with `CANNOT_DISABLE`, which the support gate now admits). The Adjust equip check (destroy an equip whose target fails `EFFECT_EQUIP_LIMIT`) and the equip-spell `STATUS_LEAVE_CONFIRMED` rule at chain solve are ported.
- Oracle scenario `equip_links_a_hand_card_to_a_monster` matches (frames, logs, queries).
- Not ported (asserted, so they fail loudly): the unequip and lost-target destroy paths when an equipped card or its target leaves, is turned face-down, or becomes Xyz material (`SendTo`, `MoveToField`, `ChangePos`, `XyzOverlay`). Equip-type effects (`EFFECT_TYPE_EQUIP`) are still refused by the support gate, and `Duel.Equip` for TYPE_EQUIP spells activated through a chain is untested because Normal-Spell-only activation is all the gate admits.

## Slice: equip leave paths (unequip and lost-target destroy)

- The unequip/lost-target logic is ported in `SendTo` step 10 (equip links, plus the holder's Xyz materials going to the Graveyard), `MoveToField` (after the move), `ChangePos` (face-down) and `XyzOverlay`; the earlier assertions are gone. Oracle scenarios `equipped_card_sent_away_unequips`, `equipped_monster_destroyed_destroys_its_equips` and `equipped_monster_set_face_down_destroys_its_equips` match (frames, logs, queries).
- Still not modelled: the `GetControl` equip handling, `EFFECT_TYPE_EQUIP` effects, equip spells activated through a chain (the support gate admits only Normal Spells), and the disable-check-list bookkeeping.

## Duel.NegateAttack and attack-announce events

- `Unit::AttackDisable` (upstream `Processors::AttackDisable`) and the `Duel.NegateAttack` native.
- Battle command steps 8-13 now raise `EVENT_BE_BATTLE_TARGET` / `EVENT_ATTACK_ANNOUNCE`, record `pre_field[0]`, honour a cancelled attack (the `EFFECT_ATTACK_DISABLED` marker is consumed, `MSG_ATTACK_DISABLED` emitted) and restart the battle command.
- Gate: the marker effect shape, plus the three events added to the continuous-event list.
- Oracle scenario `negate_attack_cancels_a_direct_attack` matches frames and logs.
- Still not ported: `core.attack_rollback` / opponent-field attack cancel, `chain_attack`, `ChangeAttackTarget`, `ChangeAttacker`, `ForceAttack`, `CalculateDamage`, `ChainAttack`. The port is unfinished.

## Card.IsCanBeDisabledByEffect and Card.IsCanBeBattleTarget

- Both natives ported (`card_can_be_disabled_by_effect`, `card_can_be_battle_target`); an `EFFECT_IMMUNE_EFFECT` effect makes the first fail loudly, as for `IsImmuneToEffect`.
- Oracle scenario `can_be_disabled_and_battle_target_checks` covers the default case only (no `CANNOT_DISABLE` / battle-target effects, as the support gate does not admit those shapes yet). The port is unfinished.

## Card.GetLeaveFieldDest

- Returns 0 for tokens and for cards with no leave-field redirect effects; with an `EFFECT_LEAVE_FIELD_REDIRECT` effect it raises a "not ported yet" script error (redirect effects are not ported anywhere). Covered by the existing `can_be_disabled_and_battle_target_checks` scenario. Port unfinished.

## Duel.SkipPhase (draw, standby, battle, end)

- `Duel.SkipPhase` creates the player-target `EFFECT_SKIP_DP/SP/BP/EP` effect (upstream `libduel.cpp`); the turn skips the phase and consumes the effect through `reset_phase` (draw: step 2, standby: step 5, end: step 16), and `PhaseEvent` step 0 skips its window. The effects were added to the gate's aura list.
- Main phases (`EFFECT_SKIP_M1/M2`, which need the idle-command option prompt), `EFFECT_SKIP_TURN` and `force_turn_end` are not ported: `SkipPhase` on a main phase raises a script error.
- Oracle scenario `skip_phase_skips_the_end_phase_once` matches on frames and logs. The port is unfinished.

## Duel.SwapControl

- `Unit::SwapControl` (upstream `Processors::SwapControl`) with `swap_card` for two monsters of different controllers (MSG_SWAP / MSG_MOVE pair), two select-place prompts per pair, `EFFECT_SET_CONTROL` via `set_control`, `EVENT_CONTROL_CHANGED` / `EVENT_MOVE`; the `Duel.SwapControl` native (card/card or group/group). `EVENT_CONTROL_CHANGED` joins the global continuous-event list (all its raise sites are ported).
- Not ported: trap monsters and unique-code cards in a swap (assert), `filter_disable_related_cards`, same-controller/other-location `swap_card` branches.
- Oracle scenario `swap_control_exchanges_two_monsters` (single swap, failing self-swap, group swap back) matches frames and logs. Full workspace run: all tests pass (186 in the effects-vs-oracle binary). Port unfinished.

## Card.ResetNegateEffect

- `Card:ResetNegateEffect(code, ...)` (arguments or table) calls the existing `reset(code, RESET_CARD)`. Oracle scenario `reset_negate_effect_removes_effects_owned_by_a_card_code` matches (logs show the effect count dropping to 0 only for the owning card's code). Workspace tests pass. Port unfinished.

## Duel.NegateSummon (Normal Summon)

- `Duel.NegateSummon` sets/clears the summoning statuses and raises `EVENT_SUMMON_NEGATED`; Summon steps 13 and 15 now implement the upstream negation path (`EFFECT_CANNOT_DISABLE_SUMMON` is honoured; a negated monster is sent to the Graveyard). `EVENT_SUMMON_NEGATED` joins the global continuous-event list.
- Not ported: negating a Flip Summon or Special Summon (the native errors out when it sees those events).
- Oracle scenario `negate_summon_sends_a_normal_summoned_monster_to_the_grave` matches: `EVENT_SUMMON_SUCCESS` never fires, the negation event reports reason `REASON_EFFECT` (64). Workspace tests all pass. Port unfinished.

## Duel.RockPaperScissors

- `Unit::RockPaperScissors` (upstream `Processors::RockPaperScissors`): per-step asking player, retry on invalid hands, `MSG_HAND_RES`, tie repeat; native returns 0/1/2 (tie). Oracle scenario `rock_paper_scissors_repeats_ties_and_reports_the_winner` matches (tie-repeat, tie without repeat, winner). Workspace tests pass. Port unfinished.

## Duel.ReturnToField

- `Duel.ReturnToField` and the `ret == 1` / `LOCATION_REASON::RETURN_TOFIELD` variant of `MoveToField` (owner check on the temporary-removal effect, the Graveyard fallback when the card cannot return or is forbidden, `REASON_TEMPORARY` cleared, field effects enabled for face-up cards, non-monster cards graved, failure result 0).
- Not ported: unique cards returning (assert), and the pendulum/trap-monster branches of `MoveToField`.
- Oracle scenario `return_to_field_brings_back_a_temporarily_banished_monster` matches (no-op without the temporary reason, return to the old zone, second call a no-op). Workspace tests pass. Port unfinished.

## Card.IsCanBe{Fusion,Synchro,Ritual,Xyz,Link,}Material

- Six natives over one `card_can_be_material` (upstream `card::is_can_be_*_material`, `is_can_be_material`). A card carrying any `EFFECT_CANNOT_BE_*MATERIAL` / `EFFECT_EXTRA_*_MATERIAL` effect raises a "not ported yet" script error instead of guessing; player-level extra-material effects are likewise not consulted.
- Oracle scenario `can_be_material_checks_without_restriction_effects` matches on all six checks (self-material, forbidden, non-monster, Xyz reason variants, generic dispatch by summon type). Workspace tests pass. Port unfinished.

## Battle command: attack replay, `get_attack_target`, attack cancel

- New state: `core.attack_rollback / opp_mzone / chain_attack / chain_attacker_id / chain_attack_target / attack_player`, `card.direct_attackable / attack_controler / announced_cards`, `BattleCommand { is_replaying_attack, attack_announce_failed }`.
- `get_attack_target` (upstream `field::get_attack_target`, plain case only: every attack-target restriction effect asserts), `confirm_attack_target`.
- Battle command steps 0-13 and 19 now follow upstream: selectable attackers use `get_attack_target`, the direct-attack yes/no prompt, the failed-announce and cancelled-selection paths, `MSG_ATTACK` target bookkeeping, the replay question (step 11/12) when the opponent's monster set changed, the replay restart (step 3/4), `announced_cards`, `attack_controler` / `pre_field` updates. `Adjust` step 14 (attack cancel) is complete (field-id, control and rollback conditions).
- Not ported: attack costs (`EFFECT_ATTACK_COST`, asserts), `EFFECT_MUST_ATTACK`, `EFFECT_ATTACK_ALL`/extra attacks, forced attacks, `Duel.ChangeAttackTarget` and friends (next).
- Oracle scenario `attack_replays_when_the_defender_gets_a_new_monster` (opponent special-summons a monster on attack announce; replay prompt, new target selection, attack on the new monster) matches frames and logs. All workspace tests pass. Port unfinished.

## Duel.ChangeAttackTarget

- `Duel.ChangeAttackTarget(target[, ignore])` over `get_attack_target` (rollback cleared, `opp_mzone` refreshed, `MSG_ATTACK` re-emitted, `EVENT_BE_BATTLE_TARGET` with `REASON_REPLACE`, `attack_player` for a direct redirect). Oracle scenario `change_attack_target_redirects_the_attack` matches (valid redirect, invalid redirect refused). Workspace tests pass. `ChangeAttacker`, `ForceAttack`, `CalculateDamage`, `ChainAttack` still not ported. Port unfinished.

## Slice: ChangeAttacker, ChainAttack, CanChainAttack, EVENT_BATTLED

- `Duel.ChangeAttacker`, `Duel.ChainAttack`, `Card.CanChainAttack` ported (`processor/battle.rs`); `is_capable_attack_announce` added (attack costs still refused loudly). The battle-command attacker filter now admits the chain attacker.
- Battle step 31 now raises `EVENT_BATTLED` (single events plus the group event) as upstream does; it was previously only a hint. `EVENT_BATTLED` added to the continuous-event gate.
- Oracle scenarios: `change_attacker_swaps_the_attacking_monster` (counts and attacker identity compared), `chain_attack_lets_the_attacker_attack_again` (matches the oracle, but `CanChainAttack` is false in that spot in both cores, so the success path of a real second attack is NOT exercised yet).
- Still unported: `ForceAttack`, `CalculateDamage`, attack restriction effects, summon procedures, etc. The port is unfinished.

## Slice: Card.SetSPSummonOnce

- `Card.SetSPSummonOnce` sets `spsummon_code`; `Core.spsummon_once_map` is counted at the special-summon success point (normal flag) or the group step (`DUEL_SPSUMMON_ONCE_OLD_NEGATE`), checked in `is_player_can_spsummon`, and cleared at turn start.
- Not ported: the `GLOBALFLAG_SPSUMMON_ONCE` consumers and `spsummon_once_map_rst` (only used by summon procedures, which are unported); the count in `SpecialSummonRule`.
- Oracle scenario: `set_sp_summon_once_blocks_a_second_summon_with_the_same_code`. The port is unfinished.

## Slice: Card.Setcode, Card.Cover

- Getter and setter forms ported; set codes are stored sorted and de-duplicated like upstream's `std::set`.
- Oracle scenario: `setcode_and_cover_read_and_write_printed_values`. The port is unfinished (see the earlier lists of remaining work).

## Slice: Card.GetAttackableTarget

- Uses the plain-case `get_attack_target` (restriction effects still refused loudly). Oracle scenario `get_attackable_target_lists_defenders_or_allows_a_direct_attack`. The port is unfinished.

## Slice: EFFECT_SELF_DESTROY (adjust_self_destroy_set / SelfDestroy)

- `adjust_self_destroy_set` (for `EFFECT_SELF_DESTROY` only) runs from `adjust_instant` and from the `Adjust` unit (new step before the equip check); `Unit::SelfDestroy` destroys the set one card at a time with `reason_player = PLAYER_SELFDES`.
- `SendTo` now carries a `selfdes` flag so the group events keep reason player 5, as upstream (`Option<Player>` cannot hold it).
- `EFFECT_SELF_DESTROY` single effects and `EVENT_DESTROYED` global listeners are admitted by the support gate.
- Still unported: `EFFECT_SELF_TOGRAVE`, `SelfDestroyUnique` and the `unique_cards` set (cards with `SetUniqueOnField` still cannot enter the field).
- Oracle scenario: `self_destroy_effect_destroys_the_card_when_its_condition_holds`. The port is unfinished.

## Slice: EFFECT_SELF_TOGRAVE

- Registering `EFFECT_SELF_TOGRAVE` sets the global flag; `adjust_self_destroy_set` now also fills `self_tograve_set` and runs `Unit::SelfToGrave`. `EVENT_TO_GRAVE` global listeners are admitted by the gate.
- Oracle scenario: `self_to_grave_effect_sends_the_card_to_the_graveyard_when_its_condition_holds`. Still unported: `SelfDestroyUnique`/`unique_cards`. The port is unfinished.

## Slice: SetUniqueOnField cards on the field (SelfDestroyUnique)

- `core.unique_cards`, `add_unique_card`/`remove_unique_card` (hooked into `apply_field_effect`/`cancel_field_effect`), `unique_fieldid` marking after field-id changes (place, move, flip, control change), the `unique_cards` loop of `check_unique_onfield`, `Card:SetUniqueOnField` on a card already on the field, `get_unique_target`, the unique part of `adjust_self_destroy_set` and `Unit::SelfDestroyUnique` (including its select prompt, hint 534).
- `Duel::new_card` now calls `adjust_instant` after `enable_field_effect(true)` like `OCG_DuelNewCard`; this also fixes the missing initial adjust for `EFFECT_SELF_DESTROY` cards loaded onto the field.
- Oracle scenario: `unique_on_field_destroys_all_but_one_copy` (the select prompt itself is not exercised: one candidate is flagged, so it is chosen automatically). Still refused: `SetUniqueOnField` with a function, swaps of unique cards, removing the unique-check effect. The port is unfinished.

## Slice: Card.AssumeProperty, Duel.AssumeReset

- `Card.assume` map read first by `get_code/type/attack/attribute/race`, after the early-outs by `get_defense/level/rank` (as upstream); `Core.assumes` is what `AssumeReset` clears. Link and link-marker getters do not exist in Rust yet, so ASSUME_LINK/LINKMARKER are stored but unread.
- Oracle scenario: `assume_property_overrides_getters_until_reset`. The port is unfinished.

## Slice: Debug library helpers

- `Debug.SetPlayerInfo`, `PreSummon`, `PreAddCounter`, `SetAIName`, `ShowHint` ported (`script/debug.rs`). Not ported: `AddCard`, `PreEquip`, `PreSetTarget`, `ReloadFieldBegin/End`, `PrintStacktrace`, `CardToStringWrapper` (they build or rebuild the field and need the loader/xyz-material paths).
- Oracle scenario: `debug_helpers_set_summon_info_counters_and_messages` (frames and logs compared). The port is unfinished.

## Slice: attack-target restriction effects (get_attack_target in full)

- `get_attack_target` now follows upstream: `EFFECT_ONLY_BE_ATTACKED`, `ONLY_ATTACK_MONSTER`, `MUST_ATTACK_MONSTER` (atype 1-3), `EXTRA_ATTACK`/`EXTRA_ATTACK_MONSTER`, `ATTACK_ALL` (with `attack_all_target` and `attack_all_target_check`, called where upstream calls it), `DIRECT_ATTACK`, `CANNOT_DIRECT_ATTACK`, `IGNORE_BATTLE_TARGET`, `CANNOT_BE_BATTLE_TARGET`, `CANNOT_SELECT_BATTLE_TARGET` and `EFFECT_SELF_ATTACK` (global aura).
- The battle command's attackable filter no longer pre-filters on `announce_count` (that is `get_attack_target`'s job); this was needed for extra attacks.
- The gate admits these as single effects on a card (field-type card auras are still not supported); the harness now prints the battle command frame bytes under `OCG_TRACE_FRAMES`.
- Still refused: `EFFECT_PATRICIAN_OF_DARKNESS` and several distinct `MUST_ATTACK_MONSTER` effects at once (the opponent chooses; upstream step 15), `EFFECT_FIRST_ATTACK`, `EFFECT_MUST_ATTACK`, attack costs.
- Oracle scenarios: `only_be_attacked_limits_the_attack_targets`, `extra_attack_allows_a_second_attack_declaration`. `ATTACK_ALL`, `MUST_ATTACK_MONSTER` and the direct-attack effects are ported but not yet covered by a scenario. The port is unfinished.

## Slice: attack restriction scenario and select_target defaults

- Scenario `attack_restriction_effects_change_the_attackable_targets` covers DIRECT_ATTACK, CANNOT_DIRECT_ATTACK, CANNOT_BE_BATTLE_TARGET, MUST_ATTACK_MONSTER, ONLY_ATTACK_MONSTER and IGNORE_BATTLE_TARGET against the oracle.
- It found that `Card:GetAttackableTarget`, `Card:CanChainAttack`, the attackable filter, the replay check and `Duel.ChangeAttackTarget` call `get_attack_target` with upstream's default `select_target = true` (only `confirm_attack_target` passes false); fixed. `ChangeAttackTarget` also honours `EFFECT_CANNOT_DIRECT_ATTACK` now. `EFFECT_ATTACK_ALL` still has no scenario. The port is unfinished.

## Slice: EFFECT_FIRST_ATTACK / EFFECT_MUST_ATTACK, attack and phase restrictions

- Battle command step 0 now follows upstream: `EFFECT_CANNOT_ATTACK_ANNOUNCE` empties the attackable set, `EFFECT_FIRST_ATTACK` narrows it, `EFFECT_MUST_ATTACK` and `EFFECT_CANNOT_M2` clear `to_m2`, and `EFFECT_MUST_ATTACK` clears `to_ep`.
- Idle command step 0 gained `EFFECT_BP_FIRST_TURN`, `EFFECT_CANNOT_BP`, `EFFECT_CANNOT_EP` and the must-attack rule for `to_ep`. `EFFECT_SKIP_M1/M2` assert (not ported).
- Gate: the new single and player effect codes are accepted. Oracle scenario `first_attack_and_must_attack_restrict_the_battle_command`; workspace: 326 passed, 0 failed.
- Still not ported: `core.force_turn_end` (no native sets it yet), attack costs, ForceAttack, CalculateDamage, Patrician of Darkness.

## Slice: EFFECT_SKIP_M1 / EFFECT_SKIP_M2

- Idle command step 0 ports the skip-main-phase branch: with both Battle Phase and End Phase available it asks `SelectOption(80, 81)` (new step 12 reads the answer); otherwise it jumps straight to the available phase. Gate accepts the two player effect codes.
- Oracle scenario `skip_main_phase_effects_jump_to_the_next_phase` (turn 1 skipped silently, turn 3 shows the option prompt, then the battle command). Workspace: 327 passed, 0 failed.
- `core.force_turn_end` is still not ported.

## Slice: EFFECT_ATTACK_COST

- `check_cost_condition` (card cost functions called with effect, card, player) gates `is_capable_attack_announce`; declaring an attack runs the cost effect's operation (`attack_cancelable = false`), then the existing cancel check at step 3 applies. Several simultaneous attack costs (needs `SortChain`) assert as not ported.
- Gate accepts `EFFECT_ATTACK_COST`. Oracle scenario `attack_cost_is_paid_when_an_attack_is_declared` (cost check, LP paid, announce sees `IsAttackCostPaid`). Workspace: 328 passed, 0 failed.
- `core.force_turn_end` is only set by the relay (tag) mechanics, so it stays unported until relay is.

## Slice: Debug.AddCard

- `Debug.AddCard(code, owner, player, location, sequence, position[, proc])` for deck, hand, extra, grave, banished, monster and spell zones (extra-deck position rule, `STATUS_PROC_COMPLETE` when `proc`, field effects enabled and `adjust_instant` for face-up cards). Invalid owner/player return nothing; the pendulum/field/main/extra zone aliases and overlaying onto an occupied zone came later, see "Slice: the remaining card gaps".
- Oracle scenario `debug_add_card_places_cards_in_zones`. Workspace: 329 passed, 0 failed.
- Registration audit against upstream (`LUA_FUNCTION`/`LUA_STATIC_FUNCTION` names) — natives still missing: Duel: Activate, CalculateDamage, ForceAttack, GetCard, GetChainMaterial, GetFusionMaterial, GetRitualMaterial, IsPlayerCanPendulumSummon, IsPlayerCanProcedureSummonGroup, LinkSummon, MajesticCopy, PendulumSummon, ProcedureSummon, ProcedureSummonGroup, RDComplete, ReleaseRitualMaterial, SelectFusionMaterial, SendtoExtraP, SetFusionMaterial, SpecialSummonRule, SynchroSummon, TagSwap, XyzSummon. Card: AddMonsterAttribute(+Complete), CheckActivateEffect, CheckFusionMaterial, CheckFusionSubstitute, CopyEffect, IsFusionSummonableCard, IsLinkSummonable, IsProcedureSummonable, IsSpecialSummonable, IsSynchroSummonable, IsXyzSummonable, Recreate, ReplaceEffect, ReverseInDeck. Debug: CardToStringWrapper, PreEquip, PreSetTarget, PrintStacktrace, ReloadFieldBegin/End.

## Slice: Debug.PreEquip / Debug.PreSetTarget

- `Debug.PreEquip` (location/position checks, equip link and target links without a message) and `Debug.PreSetTarget` (`add_card_target`, which sends `MSG_CARD_TARGET`). Oracle scenario `debug_pre_equip_and_pre_set_target_link_cards`.
- Debug natives still missing: CardToStringWrapper, PrintStacktrace, ReloadFieldBegin/End.

## Slice: Duel.Activate

- New `Unit::ActivateEffect` (upstream `Processors::ActivateEffect`): checks `is_activateable` with a free-chain event, builds the chain link, raises `AddChain` and the opponent's `QuickEffect` window, then clears chain limits and solves the chain. `Duel.Activate` enqueues it.
- Oracle scenario `duel_activate_chains_an_effect_from_a_script` (a phase-start continuous effect activates a hand Spell; place prompt, chain and resolution frames all match).
- Duel natives still missing now exclude `Activate` (see the previous list for the rest).

## Slice: Card.CopyEffect and effect copy ids

- Effects carry `copy_id`; `infos.copy_id` starts at 1, `core.copy_reset`/`copy_reset_count` and the `uncopy` list are tracked. `card_add_effect` now follows upstream while a card is copying (uncopyable effects are dropped, copies get the copy id and reset flags) and for `EFFECT_FLAG_COPY_INHERIT` effects (inherit copy id and resets from the reason effect). `RESET_COPY` compares copy ids.
- `Card.CopyEffect(code, reset[, count])` runs `c<code>.initial_effect(card)` through a new `LuaRef::call_code_function` (also adds EFFECT_ADD_TYPE for non-effect monsters). Limitation: the copied code's script class must already be loaded (a script error otherwise); upstream would load it on demand.
- Oracle scenario `copy_effect_registers_copies_that_reset_by_copy_id` (copies, uncopyable effect dropped, reset by copy id). Workspace: 332 passed, 0 failed.
- Still missing: `Card.ReplaceEffect` / `Card.Recreate`, which also need the `STATUS_EFFECT_REPLACED` handling at effect removal.

## Slice: Card.ReplaceEffect and Card.Recreate

- `Card.ReplaceEffect` (removes the card's initial and copy-inherit effects, re-runs `c<code>.initial_effect`, marks the card `STATUS_EFFECT_REPLACED`) and the restore step in `card_remove_effect`: removing the replacement's initial effect re-runs the card's own `initial_effect` (skipped for Normal non-Pendulum monsters). `Card.Recreate` overwrites printed data (alias, setcodes, type, level, attribute, race, ATK/DEF, scales, link marker) and optionally replaces effects.
- Same limitation as `CopyEffect`: the script class of `code` must already be loaded.
- Oracle scenarios `replace_effect_swaps_initial_effects_and_restores_them_on_reset` and `recreate_replaces_the_printed_card_data`. Workspace result below.

## Slice: Card.CheckActivateEffect

- `field::check_event_c` (free-chain activation, then point and instant events) and `Card.CheckActivateEffect(neglect_con, neglect_cost, copy_info)`, returning the effect and, for event effects with `copy_info`, the event information (stored into the top chain link when actions are allowed). Oracle scenario `check_activate_effect_reports_the_ready_activation`.

## Slice: Duel.ForceAttack and the forced Battle Phase

- `Unit::ForcedBattle` (upstream `Processors::ForcedBattle`) runs a forced attack as its own Battle Phase: it resets the attack counters, starts `BattleCommand` at step 1 with `forced_attack`, and restores the phase afterwards. `BattleCommand` gained `forced_attack`/`forced_attack_done` and their upstream branches (attacker taken from the forced attacker, steps 3/6/7/13/39 loop back through the command window with answer 2, end-of-phase path after the forced attack). `core.set_forced_attack` is consumed by the idle command (restart) and at the end of `PointEvent` step 10, as upstream.
- `Duel.ForceAttack(attacker, target)` sets the request and yields. Oracle scenario `force_attack_runs_a_forced_battle_phase` (activation from the idle command; announce in the Battle Step, `EVENT_BATTLED` in the Damage Step). Workspace: 336 passed, 0 failed.
- Not ported: the `core.force_turn_end` branch (relay only), `SolveChain`'s forced-attack hooks are commented out upstream.

## Duel.CalculateDamage

- `Unit::DamageStep` runs an effect-driven damage step (swap attacker/target, MSG_ATTACK, damage step start, battle sub-steps 26..32 via `BattleCommand` resumed with `emplace_at`).
- `core.effect_damage_step` and the reserved-unit resume (`release_reserved`) at SolveChain step 12 mirror upstream.
- BattleCommand step 31 returns early inside an effect damage step and otherwise falls through into step 32 without yielding (a split into two yielding steps shifted log timing and broke two oracle tests).
- Oracle scenario: `calculate_damage_runs_a_damage_step_from_an_effect`.
- Not ported: EVENT_PRE_DAMAGE_CALCULATE raising/gating, the step-24 pre-calculation. The port as a whole is still unfinished.

## Card.ReverseInDeck

- `DuelAccess::reverse_in_deck`: a deck card becomes face-up defense; MSG_DECK_TOP is emitted when it is the top card. `GLOBALFLAG_DECK_REVERSE_CHECK` is not modelled (only EFFECT_REVERSE_DECK uses it, and registration refuses that).
- Oracle scenario: `reverse_in_deck_turns_deck_cards_face_up` (also covers the no-op for a non-deck card).

## Card.AddMonsterAttribute / AddMonsterAttributeComplete

- `DuelAccess::add_monster_attribute` registers the PRE_MONSTER marker and the optional ADD_ATTRIBUTE, ADD_RACE, CHANGE_LEVEL, SET_BASE_ATTACK and SET_BASE_DEFENSE effects with upstream's reset flags. `AddMonsterAttributeComplete` is a no-op, as upstream.
- The support gate admits those six single-effect codes when they are plain-valued (no condition/operation/function value).
- Queries: attribute and race now include the ADD_* values when the card carries PRE_MONSTER (`query_props`). Query stats are otherwise still read from printed data (effect-aware level/attack/defense in queries is not ported; the gate keeps such effects out).
- Oracle scenario: `add_monster_attribute_registers_the_monster_properties`.

## EVENT_PRE_DAMAGE_CALCULATE

- BattleCommand step 24 now runs the damage preview (`damage_calculation(false)`: fills `battle_damage` only; statuses and MSG_BATTLE stay at step 26) and raises EVENT_PRE_DAMAGE_CALCULATE on the attacker, the target and globally before the hint-42 point event.
- The event is admitted by the support gate as a single-trigger and continuous event.
- Oracle scenario: `pre_damage_calculate_is_raised_before_the_damage_is_applied` (single and field effects reading `Duel.GetBattleDamage`).

## Debug.PrintStacktrace

- Logs the current Lua traceback as a debug-type message (`DuelAccess::log_debug`, `Cx::traceback`), as `interpreter::print_stacktrace` does.
- Oracle scenario: `debug_print_stacktrace_logs_the_lua_traceback`.
- Remaining Debug natives: `ReloadFieldBegin/End` (reloads the whole field state) and `CardToStringWrapper` (prints a pointer, so it cannot be compared).
- Scoping note for `Duel.SpecialSummonRule`/`Card.IsSpecialSummonable`: they need the whole special-summon-procedure path (EFFECT_SPSUMMON_PROC gate shape, idle-command listing, `SpSummonRule` unit, and an `ExecuteTarget`/`ExecuteOperation` variant that takes explicit script parameters). `SummonRule` here is effect-free, so that parameter mechanism does not exist yet.

## Special summon procedures (EFFECT_SPSUMMON_PROC), Duel.SpecialSummonRule, Card.IsSpecialSummonable

- `Core.proc_params` (`ProcParam`): the parameters a caller pushes before `ExecuteTarget`/`ExecuteOperation` (upstream `lua->add_param`), appended after the event parameters (and after `chk` for a target).
- `Unit::SpSummonRule` (steps 0-7, 10, 11, 15-17 of upstream): procedure selection (`SelectOption` when several), target/operation calls with `(card, must_use_mats, only_use_mats)`, `EFFECT_FORCE_SPSUMMON_POSITION`, move to the field, `MSG_SPSUMMONING`, `EVENT_BE_PRE_MATERIAL`, the `EVENT_SPSUMMON` negation window, `EVENT_BE_MATERIAL`, `EVENT_SPSUMMON_SUCCESS` and the counters.
- `card_filter_spsummon_procedure`, `card_is_spsummonable`, `card_is_special_summonable`; `is_player_can_spsummon_proc` carries the procedure effect to `EFFECT_CANNOT_SPECIAL_SUMMON` targets.
- The idle command now lists special-summonable cards (message section and response type 1).
- Gate: a field `EFFECT_SPSUMMON_PROC` on a card is admitted. Not ported: `EFFECT_SPSUMMON_PROC_G` (steps 18-30, `SpSummonRuleGroup`), `EFFECT_SPSUMMON_COST` (asserts), forced material groups (`must_use_mats`, `only_use_mats`, `forced_summon_minc/maxc` are passed as nil), oath count codes on a procedure (asserts).
- Oracle scenarios: `special_summon_procedure_summons_from_the_idle_command`, `special_summon_rule_native_summons_by_the_card_procedure`.

## Duel.SynchroSummon / XyzSummon / LinkSummon / ProcedureSummon

- Thin wrappers over `SpSummonRule`, as upstream's `spsummon_rule`: the optional forced materials (`must`, `materials`: a card or a group, copied into read-only groups), `minc`/`maxc` go to `core.must_use_mats`, `only_use_mats`, `forced_summon_minc/maxc`. The procedure's condition, target and operation receive `(…, must, only[, minc, maxc])` (`CArg::Group`, `ProcParam`); step 0 restores them after the filter, step 3 clears minc/maxc, step 4 clears the groups.
- Summon type constants (card.h): FUSION 0x43, RITUAL 0x45, SYNCHRO 0x46, XYZ 0x49, PENDULUM 0x4a, LINK 0x4c (high byte of `0x?X000000`).
- Oracle scenario: `synchro_summon_native_passes_the_forced_materials_to_the_procedure` (a hand procedure with `SUMMON_TYPE_SYNCHRO`; real Extra Deck sources are not exercised because the corpus script card is not an Extra Deck monster).
- Still missing: the group form (`Duel.PendulumSummon`, `ProcedureSummonGroup`, `EFFECT_SPSUMMON_PROC_G`, `SpSummonRuleGroup`), material/fusion natives, `Card.IsSynchroSummonable` and its siblings.

## Card.IsSynchroSummonable / IsXyzSummonable / IsLinkSummonable / IsProcedureSummonable

- `spsummonable_rule`: a card of another type returns nothing (nil); otherwise the forced materials are set around `card_is_special_summonable` and cleared again.
- Oracle scenario: `is_procedure_summonable_checks_type_and_forced_materials`.

## Group special summon procedures (EFFECT_SPSUMMON_PROC_G), Pendulum and ProcedureSummonGroup

- `SpSummonRule` steps 18-28 (a procedure fills a writable group in its operation; each card is moved to the field, then one `EVENT_SPSUMMON` window and one success event for the whole group) and `Unit::SpSummonRuleGroup` (procedure choice by `procedure_group_candidates`, then `SpSummonRule` resumed at step 20 with `is_mid_chain`).
- `card_filter_spsummon_procedure_g`; the idle command also lists `PROC_G` cards; `core.summoning_proc_group_type` makes `release_reserved` resume a group summon asked for during a chain.
- Natives: `Duel.PendulumSummon`, `Duel.ProcedureSummonGroup`, `Duel.IsPlayerCanPendulumSummon`, `Duel.IsPlayerCanProcedureSummonGroup`. `CArg::Bool` carries the `inchain` boolean to the procedure's condition.
- The gate admits a field `EFFECT_SPSUMMON_PROC_G` on a card. Still refused/asserting: `EFFECT_SPSUMMON_COST`, oath count codes on a procedure.
- Group order: a `Group` keeps insertion order here, upstream's `card_set` is ordered by card pointer/sort; scenarios with several cards in one summon may expose that.
- Oracle scenario: `group_procedure_summons_a_group_of_cards` (one card).

## Fusion material natives (slice)

- `Duel.GetFusionMaterial`, `Duel.SetFusionMaterial`, `Duel.GetChainMaterial` ported
  (`Core.fusion_materials`, `DuelAccess::fusion_material_cards` / `set_fusion_materials`).
- Oracle scenario `fusion_material_natives_collect_and_store_materials`; both cores log identical output.
- Correction to the group-procedure section: groups are sorted by CardId, which matches upstream's `card_set` order.
- Still unported: `GetRitualMaterial`, `ReleaseRitualMaterial`, `SelectFusionMaterial`, `RDComplete`,
  `SendtoExtraP`, `MajesticCopy`, `TagSwap`, `Debug.ReloadField*`, tag/relay duels, plan phases 9-10.
  The port is not complete.

## Duel.SendtoExtraP (slice)

- `Duel.SendtoExtraP` ported over `send_to`; send step 0 now applies upstream's
  `is_capable_send_to_extra` check (only Extra Deck monsters and Pendulum monsters may go).
  `EFFECT_CANNOT_TO_DECK` on such a send panics (not ported).
- Oracle scenario `sendto_extra_p_sends_a_monster_to_the_extra_deck` covers the refusal of a
  non-Pendulum monster; the success path for a Pendulum card is not exercised by a scenario yet.
- Still unported: `GetRitualMaterial`, `ReleaseRitualMaterial`, `SelectFusionMaterial`, `RDComplete`,
  `MajesticCopy`, `TagSwap`, `Debug.ReloadField*`, tag/relay duels, plan phases 9-10.

## Step-form Damage/Recover and Duel.RDComplete (slice)

- `Duel.Damage` / `Duel.Recover` with `is_step = true` now push the unit (at step 1) to
  `Core.recover_damage_reserve`; `Duel.RDComplete` moves the reserve onto the sub-unit stack in order.
- Oracle scenario `rd_complete_runs_the_reserved_step_damage_and_recover`: LP unchanged before, changed after; both cores agree.
- Reverse/reflect/change-damage effects and `EFFECT_CANNOT_LOSE_LP` still assert (unchanged).
- Still unported: `GetRitualMaterial`, `ReleaseRitualMaterial`, `SelectFusionMaterial`,
  `MajesticCopy`, `TagSwap`, `Debug.ReloadField*`, tag/relay duels, plan phases 9-10.

## Ritual material natives (slice)

- `Duel.GetRitualMaterial` (`field::get_ritual_material`) and `Duel.ReleaseRitualMaterial`
  (`field::ritual_release`: grave -> banish, extra/overlay/deck -> grave, rest released) ported.
  Release/removal restriction effects make `GetRitualMaterial` raise a script error (not ported).
- Oracle scenario `ritual_material_natives_collect_and_release_materials`; both cores agree on the groups and on the zone counts after releasing.
- Extra-material effects (`EFFECT_EXTRA_RITUAL_MATERIAL` on grave/deck/extra/overlay cards) are implemented but not exercised by a scenario.
- Still unported: `SelectFusionMaterial`, `MajesticCopy`, `TagSwap`, `Debug.ReloadField*`
  (needs a full duel `clear()`), `CardToStringWrapper`, tag/relay duels, plan phases 9-10.

## EFFECT_SPSUMMON_COST (slice)

- A single `EFFECT_SPSUMMON_COST` effect on a card is now accepted by the support gate and handled by
  the special summon units: the cost function is checked (`check_spsummon_cost_condition`, with the summon
  type as 4th argument) in `is_player_can_spsummon`, `is_can_be_special_summoned` and `is_special_summonable`;
  the operation runs in `SpSummonStep` (step 0), `SpSummonRule` (step 2) and the group procedure (step 21);
  oath relations are released on completion and removed on cancellation.
- The effects list lives on `Core.spsummon_cost_effects` (upstream keeps it per unit), overwritten per
  card as upstream does in the group procedure; a nested summon started from a cost operation could clobber it.
- Player-level `EFFECT_SPSUMMON_COST` effects are only checked for the cost condition, not run.
- Oracle scenario `spsummon_cost_effect_runs_its_operation_on_a_special_summon` (both cores agree on cost check, operation and result).
- Still unported: `SelectFusionMaterial`, `MajesticCopy`, `TagSwap`, `Debug.ReloadField*`,
  `CardToStringWrapper`, tag/relay duels, plan phases 9-10.

## Negation of Flip and Special Summons (slice)

- `Duel.NegateSummon` now raises `EVENT_FLIP_SUMMON_NEGATED` / `EVENT_SPSUMMON_NEGATED` (previously an error).
  The `FlipSummon` unit gained upstream's `EFFECT_CANNOT_DISABLE_FLIP_SUMMON` branch and the negation step 2
  (the monster is sent to the Graveyard by rule). The special summon procedure units already had their
  negation steps.
- `EVENT_FLIP_SUMMON`, `EVENT_FLIP_SUMMON_SUCCESS`, `EVENT_SPSUMMON`, `EVENT_FLIP_SUMMON_NEGATED` and
  `EVENT_SPSUMMON_NEGATED` join the global continuous-event list (all are raised by ported units).
- Oracle scenarios `negate_summon_cancels_a_flip_summon` and `negate_summon_cancels_a_special_summon_procedure`
  match frames and logs (negation reason 64, summon success never fires).
- Flip-summon cost effects (`EFFECT_FLIPSUMMON_COST`) are still not modelled.
- Still unported: `SelectFusionMaterial`, `MajesticCopy`, `TagSwap`, `Debug.ReloadField*`,
  `CardToStringWrapper`, tag/relay duels, plan phases 9-10.

## CI for the Rust port (plan phase 9, partial)

- `.github/workflows/rust.yml` builds the C++ oracle with `oracle/build.sh` and runs `cargo test --workspace`
  (unit tests plus the differential scenarios). Not run here (no CI host); the old C++ workflow is untouched.
- Phase 9 is otherwise not started: no long random-player runs, fuzzing, sanitizer runs, benchmarks,
  `docs/upstream-map.md` generator, or removal of the old build files.

## Upstream map generator (plan sections 8 and 9, partial)

- `tools/gen_upstream_map.py` collects the 466 `/// Upstream:` tags into `docs/upstream-map.md`.
  The CI check that fails when a C++ function has no Rust counterpart or exemption is not written.

## Several attack costs: SortChain (slice)

- `Processors::SortChain` and the chain-order variant of `SortCard` (`MSG_SORT_CHAIN`) ported; the battle command
  now sorts several `EFFECT_ATTACK_COST` operations (`core.tpchain`) and runs them in the chosen order (step 14).
  `core.ntpchain` exists for the opponent variant but nothing fills it yet.
- Oracle scenario `several_attack_costs_are_sorted_then_paid`: the chosen order (second cost first) is observed identically in both cores.
- Still unported: `SelectFusionMaterial`, `MajesticCopy`, `TagSwap`, `Debug.ReloadField*`,
  `CardToStringWrapper`, tag/relay duels, Patrician of Darkness / several MUST_ATTACK_MONSTER effects, plan phases 9-10.

## Patrician of Darkness and several MUST_ATTACK_MONSTER effects (slice)

- Battle command steps 4, 5 and 16 now follow upstream for `EFFECT_PATRICIAN_OF_DARKNESS` (the opponent chooses the
  attack target through `SelectCard`, or answers the direct-attack question through `SelectEffectYesNo`) and for
  `EFFECT_MUST_ATTACK_MONSTER` effects that affect several monsters (opponent picks, then the owner picks among that
  effect's monsters). `EFFECT_PATRICIAN_OF_DARKNESS` joins the aura codes accepted by the support gate.
- Oracle scenario `patrician_of_darkness_lets_the_opponent_choose_the_attack_target` matches frames and logs.
  The several-MUST_ATTACK_MONSTER branches (steps 15/16) have no scenario yet, and the direct-attack Patrician question is not exercised either.
- Still unported: `SelectFusionMaterial`, `MajesticCopy`, `TagSwap`, `Debug.ReloadField*`,
  `CardToStringWrapper`, tag/relay duels, `EFFECT_MUST_ATTACK`, plan phases 9-10.

## EFFECT_MUST_ATTACK in the attack replay (slice)

- The battle command's replay question (step 11) no longer asserts for a monster with `EFFECT_MUST_ATTACK`: the replay is
  answered "yes" without asking and the attack becomes non-cancelable, as upstream.
- Oracle scenario `must_attack_replays_without_asking` (the scenario drops the replay response the plain replay scenario needs).
- Still unported: `SelectFusionMaterial`, `MajesticCopy`, `TagSwap`, `Debug.ReloadField*`,
  `CardToStringWrapper`, tag/relay duels, plan phases 9-10.

## Tag duels: duelist extra lists, TagSwap (slice)

- `Duel::new_card` accepts `duelist != 0` (the other members of a tag team: deck and Extra Deck lists on
  `PlayerField::extra_lists_*`), `field::tag_swap` (swap deck/hand/Extra Deck, cancel and re-apply field effects,
  `MSG_TAG_SWAP`) and its turn-start call (not in relay mode), `Duel.TagSwap`, and a real `Duel.GetPlayersCount`.
- The harness encodes the duelist of a scenario card in bits 24-31 of its location.
  Oracle scenario `tag_swap_exchanges_the_deck_hand_and_extra_deck` matches frames and logs.
- Not ported: relay mode (`relay_check`, `next_player`, `DUEL_RELAY` turn handling), `tag_swap` with a reversed deck, the
  automatic turn-start swap is not exercised by a scenario.
- Still unported: `SelectFusionMaterial`, `MajesticCopy`, `Debug.ReloadField*`, `CardToStringWrapper`, relay duels, plan phases 9-10.

## Relay duels and force_turn_end (slice)

- `DUEL_RELAY`: `relay_check`, `next_player` (the replacement duelist takes the deck, hand and Extra Deck, life points
  reset to `start_lp`, `MSG_TAG_SWAP` + `MSG_LPUPDATE`), `Processors::RefreshRelay` at the start of each turn, the relay
  branch of the `Adjust` win check, and `core.force_turn_end` (reset at turn start; it skips Draw, Standby, Battle and
  Main phases and the Main Phase 2 prompt as upstream). `break_effect`'s win check is skipped while the turn is force-ended.
  `Debug.SetPlayerInfo` also sets `start_lp`.
- `tag_swap` and `next_player` share one exchange helper.
- Oracle scenario `relay_duel_replaces_a_defeated_duelist_at_the_next_turn` matches frames and logs (the defeated
  duelist is replaced at the next turn: deck 5 -> 2, life points back to 8000).
- Not covered by a scenario: both players defeated in the same check, the `BattleCommand`/`BP_TWICE` forms of force_turn_end.
- Still unported: `SelectFusionMaterial`, `MajesticCopy`, `Debug.ReloadField*`, `CardToStringWrapper`, plan phases 9-10.

## Duel.MajesticCopy (slice)

- `Duel.MajesticCopy(card, source[, reset, count])` ported: the source's initial effects (not plain flag/continuous
  singles, unless `EFFECT_FLAG2_MAJESTIC_MUST_COPY`) are cloned (`clone_effect_object`, shared with `Effect:Clone`), re-owned,
  recharged, with trigger/quick "F" types turned into "O", and registered on the target.
- The "majestic" branch of `effect::clone` only shares the label object instead of cloning its reference; a fresh
  reference is not observable, so it is not reproduced.
- Oracle scenario `majestic_copy_gives_a_card_the_initial_effects_of_another`: the copied ignition effect activates from the
  copy with owner = the copy; both cores agree.
- Still unported: `SelectFusionMaterial`, `Debug.ReloadField*`, `CardToStringWrapper`, plan phases 9-10.

## Slice 15: fusion material selection

- Processor: `SelectFusion` unit (`select_fusion`, `card_fusion_effects`): collects the card's `EFFECT_FUSION_MATERIAL` effects whose condition passes, asks `SelectOption` when several, then runs the chosen operation with `Duel.SetFusionMaterial` results.
- Natives: `Card.CheckFusionMaterial`, `Card.CheckFusionSubstitute`, `Card.IsFusionSummonableCard`, `Duel.SelectFusionMaterial`.
- Oracle scenario `fusion_material_checks_and_selection_follow_the_effect_condition` (360 workspace tests pass).
- Still open: `Debug.ReloadFieldBegin/End`, `Debug.CardToStringWrapper`, plan phases 9-10, `EFFECT_FLIPSUMMON_COST`, `ntpchain` fill, player-level `EFFECT_SPSUMMON_COST` operations.

## Slice 16: EFFECT_FLIPSUMMON_COST

- `is_can_be_flip_summoned` now checks `check_cost_condition(EFFECT_FLIPSUMMON_COST)`; flip summon step 0 runs the cost effects' operations; gate shape added in `chain.rs`.
- Oracle scenario `flip_summon_cost_effect_gates_and_runs_at_the_flip_summon` (361 workspace tests pass).
- Not ported: `check_unique_onfield` in flip summon step 0, `save_lp_cost`/`restore_lp_cost`.

## Phase 9 start: real-card differential probe (slice 17)

- `crates/ocg-harness/tests/real_cards_diff.rs` (ignored; `DIFF_ALL=<type mask>`, `DIFF_LIMIT`, `DIFF_SKIP`, `DIFF_SEEDS`,
  `DIFF_CODES`, `DIFF_RESPONSES`): puts one real card in hand with fillers on the field and in the decks, drives both cores in
  lockstep with a seeded random player biased to activate and chain, and compares every call's status, frames and log lines.
  Result per verdict class is printed. First run over all 1,155 Normal Spells x 2 seeds: ~1,900 of ~2,300 runs agree, the rest
  stop on effect shapes the processor does not port (listed by `(type, code)`), unanswered prompt ids, or real divergences.
- Divergences it found and this slice fixed: `Card.IsAbleTo*` raised on non-number optional arguments (upstream's
  `lua_get<T>(L, idx, default)` falls back to the default); `is_can_be_*_material` refused every card with a material
  restriction effect (now ported with `get_value` calls); `Group.__add` / `Group.__band` missing; summon-context arguments
  `(scard, sumtype, playerid)` of `GetType/GetRace/GetAttribute/GetCode/GetSetCard/IsType/IsExactType/IsRace/IsAttribute/IsSetCard`
  (summon-conditional `EFFECT_ADD/REMOVE/CHANGE_*` effects with an operation); `Card.GetCode` now returns the second name;
  `IsSetCard` iterates only argument 2.
- Oracle scenario `summon_context_getters_group_operators_and_lenient_defaults_match`.
- Still open: the per-shape processor gate (each `(type, code)` the probe lists), prompts 0x8c-0x8f and 0x19/0x1a in the harness
  responder, `IsSummonable` procedures with min tributes or zone masks, level-changing `RegisterEffect`.

## Slice 17: chain-info flags, Lua refs, 64-bit SetValue

- `Duel.GetChainInfo` flags 27–33 (summon location/type, proc complete, setcodes, link, scales) and lenient exception argument in the matching queries.
- `IsDeleted`, `GetLuaRef`, `FromLuaRef` (`script/refs.rs`) for cards, effects and groups.
- `Effect.SetValue` with a number outside 32 bits becomes a constant function, as upstream stores it.
- Removed the stale `EFFECT_UPDATE_LEVEL` registration refusal (`level_or_rank` already handles it).
- 362 tests pass. Probe still shows a few select-chain content diffs and gate shapes (codes 85, 270, destroy-replace). The port is not finished.

## Slice 18: hand limit, CANNOT_ATTACK auras, single stat effects through the gate

- End-phase discard now reads `EFFECT_HAND_LIMIT` (last effect's value) instead of a fixed 6.
- Gate: field-type `EFFECT_HAND_LIMIT` / `EFFECT_CANNOT_ATTACK` on cards, and single stat/level effects (`UPDATE/SET_ATTACK/DEFENSE`, swap, `UPDATE_LEVEL/RANK`, `CHANGE_*_FINAL`), whose consumers (`card_props`, `card_is_capable_attack`) were already ported.
- No dedicated oracle scenario yet; covered by the real-card probe (about 270 agreeing runs per sweep sample). The port is not finished: destroy-replace (50), cannot-activate (6), cannot-special-summon (22), events 1110/1140/1210 and codes 15/17/42/43/65/113/122 are still gated.

## Slice 19: EFFECT_CANNOT_ACTIVATE / ACTIVATE_COST action check

- `effect_is_action_check` now ports `effect::is_action_check` (cannot-activate value check, activate-cost target/cost check) instead of asserting.
- Gate admits field-type `EFFECT_CANNOT_ACTIVATE` and `EFFECT_CANNOT_SPECIAL_SUMMON` on cards (its consumers were already ported). `EFFECT_ACTIVATE_COST` stays gated: the chain-activation cost path (`chain.rs`) still asserts.
- Probe-covered only, no dedicated oracle scenario. 362 tests pass. The port is not finished (destroy-replace, events 1110/1140/1210, codes 15/17/42/113/122, phases 9/10).

## Slice 20: more gate shapes

- Events `EVENT_BATTLE_DESTROYED` (single and continuous) and `EVENT_TURN_END` (continuous): every raise site is ported.
- Plain single property effects (`ADD_CODE`, `CHANGE_RACE/ATTRIBUTE/CODE/SETCODE`, `REMOVE_*`) pass the gate; `card_props` reads them.
- Probe-only coverage (about 270–285 agreeing runs per sweep sample); 362 tests pass. Still gated: destroy-replace (50), codes 15/17/42/43/65, `EVENT_DRAW` single trigger (its raise site is not ported), events 1002/1012. The port is not finished.

## Slice 21: the Destroy unit with indestructible, substitute and replace effects

- New `processor/destroy.rs`: `Destroy` steps 0–5 (`EFFECT_INDESTRUCTABLE`, `_EFFECT`, `_COUNT` with the per-card use map, `EFFECT_DESTROY_SUBSTITUTE`, `EFFECT_DESTROY_REPLACE`), `DestroyReplace` (non-battle), `OperationReplace` (per-card steps 0–3, group steps 5–8), `operation_replace`, `card::is_destructable_by_effect` / `check_indestructable_by_effect` (so `Card.IsDestructable(effect)` works).
- The targets are shared with the sub-units through a read-only group, as upstream shares one `group*`.
- Gate admits single/field indestructible and substitute effects and single/field continuous `EFFECT_DESTROY_REPLACE`.
- The battle variant (`Destroy` step 10, `DestroyReplace` battle form, `desrep_chain`, `OperationReplace` steps 10+) is not ported: battle destruction asserts none of these effects exist. Send-replace is still asserted absent.
- Oracle scenario `destroy_honours_indestructible_count_and_destroy_replace_effects` (indestructible-by-effect, count limit, replace with target and operation, `IsDestructable`) matches logs and frames. 363 tests pass. The port is not finished.

## Slice 22: battle destroy variant

- `Destroy` steps 10–12, `DestroyReplace` (battle form), `OperationReplace` steps 10–13, 15, 16 with `core.desrep_chain` and `core.battle_destroy_rep`; the Damage Step (28, 29) now runs them, and the cards a replacement kept are dropped before the destroyed statuses are set. The battle-destruction assertion is gone.
- Oracle scenario `a_destroy_replace_effect_saves_a_card_from_battle_destruction` matches. Not covered: `EFFECT_BATTLE_DESTROY_REDIRECT`, send-replace. The port is not finished.

## Slice 23: stat effects in queries and battle, EFFECT_BATTLE_DESTROY_REDIRECT

- Bug found by a new oracle scenario: slice 18 admitted single stat effects through the gate, but `OCG_DuelQuery*` and the battle damage calculation still read printed ATK/DEF/level. Queries now report `card_get_level/rank/attack/defense/base_*` for cards that carry stat or level effects (`query_card`, `query_location` take `&mut self` now), and the battle calculation uses `card_get_attack/defense`.
- `EFFECT_BATTLE_DESTROY_REDIRECT` (destination and sequence from the effect value) in the Damage Step; `Destroy` step 4 falls back to the Graveyard when the redirected destination is refused (hand/deck/banish capability checks panic if a `CANNOT_TO_*` effect exists, as before).
- Oracle scenario `battle_destroy_redirect_sends_the_destroyed_monster_elsewhere`; the battle destroy-replace scenario now runs the whole battle. 365 tests pass. Send-replace is still not ported; the port is not finished.

## Slice 24: summon tribute count reads the effect-aware level

- `tribute_count` (ordinary Summon/Set) used the printed level; it now uses `card_get_level`, so level effects change the tributes needed. Oracle scenario `a_level_effect_changes_the_tributes_an_ordinary_summon_needs` matches. Audit: no other printed-stat reads remain outside `card_props`. The port is not finished.

## Slice 25: EFFECT_SEND_REPLACE

- `SendTo` now shares a group with its sub-units: step 0 builds it and runs `operation_replace(EFFECT_SEND_REPLACE)`, step 1 emplaces `SendToReplace` per card (new unit, including the already-at-destination drop). `Destroy` step 4 and `Release` step 3 build their own send group before entering `SendTo` at step 1, as upstream.
- Gate admits single/field/global continuous `EFFECT_SEND_REPLACE`. Oracle scenario `send_replace_effects_apply_to_send_to_grave_and_destroy` matches. `EFFECT_RELEASE_REPLACE` is still not ported. The port is not finished.

## Slice 26: EFFECT_RELEASE_REPLACE

- `Release` builds a shared group at step 0 and runs `operation_replace(EFFECT_RELEASE_REPLACE)`; step 1 emplaces the new `ReleaseReplace` unit per card. Gate admits the effect like the other replace effects. Oracle scenario `release_replace_effects_keep_a_card_on_the_field` matches. `core.dec_count_reserve` hints are still not ported. The port is not finished.

## Slice 27: summon-success trap scenarios, probe byte dump

- Added `DIFF_BYTES=1` to the real-card probe (hex dump of a differing message).
- Added scenarios for a CARD_TARGET trap on EVENT_SUMMON_SUCCESS, and for the real Chain Destruction (1248895) after a summon; both agree with the oracle and the chain prompt is really offered (frame 0x10 in both).
- Open: the probe still diverges for 1248895 at call 31 (oracle offers one chain option, Rust none). The script's opponent branch calls `Duel.GetCardTypeFromCode`, which neither the C++ core nor `utility.lua` in this tree defines, so the two cores differ in how they treat an undefined-function error inside a filter during the activation check. Not yet reproduced in a hand-built scenario; the port is unfinished.

## Slice 28: EFFECT_INDESTRUCTABLE_BATTLE

- Damage Step step 26 (`damage_calculation`) now asks `card_is_affected_by_effect_for(card, EFFECT_INDESTRUCTABLE_BATTLE, opponent)`; a hit emits `MSG_HINT(HINT_CARD)` for the effect owner and clears the battle result, as upstream `processor.cpp`.
- Gate: code 42 accepted as a single/field effect and as an aura code. Oracle scenario `indestructable_by_battle_keeps_the_monster_on_the_field` (value callback runs in both cores).
- Port still unfinished: codes 15, 17, 22, 43, 65 and the other open items above remain.

## Slice 29: release restrictions

- Ported `field::is_player_can_release` (`EFFECT_CANNOT_RELEASE` target function), `card::is_releasable_by_summon` (`EFFECT_UNRELEASABLE_SUM`, `EFFECT_TRIBUTE_LIMIT`), `is_releasable_by_nonsummon` (`EFFECT_UNRELEASABLE_NONSUM`) and `is_releasable_by_effect` (`EFFECT_UNRELEASABLE_EFFECT`); the Release unit, the Lua `Card.IsReleasable(reason, player)` / `IsReleasableByEffect(effect, player)` and `Duel.IsPlayerCanRelease(player[, card, reason, effect])` use them. The release-list helpers pass the upstream reasons.
- `Duel.IsPlayerCanX(player)` without a card is `is_player_can_action` (only a missing target function counts).
- Gate: codes 43, 44, 48, 154 (single/field) and 46 (field, player target).
- Oracle scenario `release_restrictions_agree_with_the_oracle` (real script output in both cores). Still refused: double/triple tribute, extra-release, `EFFECT_ADD_EXTRA_TRIBUTE`, `EFFECT_DECREASE_TRIBUTE`. Port unfinished.

## Slice 30: activation-timing markers and EFFECT_REMAIN_FIELD

- Gate: single effects `EFFECT_TRAP_ACT_IN_HAND`, `EFFECT_QP_ACT_IN_NTPHAND`, the two `_ACT_IN_SET_TURN` codes, `EFFECT_BECOME_QUICK` and `EFFECT_REMAIN_FIELD`; their readers were already ported (`can_activate_effect`, chain resolution). Oracle scenario `remain_field_keeps_a_resolved_spell_on_the_field`. Port unfinished.

## Slice 31: CANNOT_TO_GRAVE/HAND/DECK/REMOVE restrictions

- New `processor/restrict.rs`: `player_can_send_to`, `card_capable_send_to` (grave/hand/deck/extra), `card_removeable`, `card_can_go_to`, ported from `card::is_capable_send_to_*`, `is_removeable` and `field::is_player_can_send_to_*` / `is_player_can_remove` (note the upstream argument-order quirk: hand/deck pass `(reason_effect, reason)`, grave/remove `(reason, reason_effect)`).
- The SendTo unit (step 0) and the Destroy unit (step 4) now run the per-destination check upstream makes (previously only the Extra Deck). `Card.IsAbleToHand/Grave/Deck/Extra/Remove` take their player/reason/effect arguments; `Duel.IsPlayerCanSendtoHand/Grave/Deck/Remove(player, card, reason, effect)` call the player-level check. The default `pos` of `IsAbleToRemove(AsCost)` was 1; upstream's is `POS_FACEUP` (5), found by the oracle scenario.
- Cost variants now use `REASON_COST` (their redirect-effect handling is still refused).
- Gate: codes 64/65-family (`CANNOT_TO_HAND/GRAVE/DECK/REMOVE`) as single, card-field and player effects. Scenario `cannot_send_restrictions_agree_with_the_oracle` (including real `SendtoGrave`/`SendtoHand` calls). Normal Spell probe: 293 agree. Port unfinished.

## Slice 32: EVENT_DRAW single triggers and the global CANNOT_SPECIAL_SUMMON ban

- Gate: `EVENT_DRAW` joins the single-trigger events (its raise site in `Draw` already existed); `EFFECT_CANNOT_SPECIAL_SUMMON` joins the global aura codes (a `Duel.RegisterEffect` player ban).
- Scenario `a_global_summon_ban_and_a_draw_trigger_agree`: the ban is verified (`IsPlayerCanSpecialSummon` is false in both cores). The draw trigger's operation never ran in either core in this scenario, so the trigger path itself is not yet verified by script output. Port unfinished.

## Slice 33: continuous effects on DRAW/TO_HAND/REMOVE/LEAVE_FIELD_P

- Gate: `EVENT_LEAVE_FIELD_P` single triggers (both upstream raise sites, `SendTo` step 2, are ported); field continuous effects on `EVENT_DRAW`, `EVENT_TO_HAND`, `EVENT_REMOVE` and `EVENT_LEAVE_FIELD_P`.
- Evidence is the real-card probe (no dedicated scenario): Normal Spell 293→296 agree, Normal Trap 290→292, Quick-Play 276→282, with no new divergences. Remaining probe panics: codes 208, 248, 71, 51476410, EVENT_CHAIN_DISABLED (no Rust raise site), EVENT_LEAVE_GRAVE (field), EVENT_FREE_CHAIN with a QUICK_F/activate shape, a code-0 field effect. Port unfinished.

## Slice 34: RESET_CHAIN sweep order

- Card 5650082 (Storming Mirror Force) diverged: two cards returned to the hand carry a `RESET_CHAIN` hint effect (description 225); at chain end the oracle removes them (`MSG_CARD_HINT` remove) in the reverse of the order they were added, because upstream's `effects.cheff` is an `unordered_set<effect*>` and libstdc++ iterates distinct buckets newest first. `reset_chain` now iterates `cheff` newest first.
- This emulates the common case only; with bucket collisions the oracle's order depends on pointer values and cannot be reproduced exactly. Probe: Normal Trap 293 agree (1248895 is the only divergence), Quick-Play 282, Normal Spell 296. Port unfinished.

## Slice 35: Duel.GetCard<Attr>FromCode; Chain Destruction divergence resolved

- The long-open 1248895 divergence was a missing native: upstream generates `Duel.GetCardAlias/Type/Level/Attribute/Race/Attack/Defense/Rscale/Lscale/LinkMarkerFromCode` with an `INFO_FUNC_FROM_CODE` macro, which my earlier grep for the name could not find. All ten are ported; the Rust core raised a Lua error inside the activation check where the oracle ran the function. Scenario `card_attributes_by_code_agree_with_the_oracle` compares real cards (monster, pendulum, link, spell) and unknown codes.
- Harness fix: the oracle's card reader stamped the requested code into the data of an unknown card; a real host leaves it zero, and upstream `Recreate`/`GetCard*FromCode` then see code 0. The oracle reader now returns all zeros for an unknown card; `Card:Recreate` with an unknown code now gives code 0 as upstream (`duel::new_card`-style stamping stays for `Debug.AddCard`).
- Probe: Normal Trap 294 agree with no divergences, Quick-Play 282, Normal Spell 296. Port unfinished.

## Slice 36: Continuous Spell and Trap activations

- Gate: the activate effect of a Continuous Spell or Continuous Trap card is now supported (previously only Normal and Quick-Play cards, so every Continuous/Equip/Field card panicked). Refused on purpose, so the failure stays loud:
  - A Continuous Trap activation with no cost, target or operation on `EVENT_FREE_CHAIN` (`field::get_cteffect`: the card's own trigger/quick effects are offered at once; `AddChain` steps 3-5 and `check_cteffect_hint` are not ported). The probe found it: oracle offers `MSG_SELECT_EFFECTYN` (desc 94) after the chaining where Rust went straight on.
  - `EFFECT_PRE_MONSTER` on a Trap card (a Trap Monster): its Special Summon changes the disabled-location bits (`refresh_location_info_instant` → `MSG_FIELD_DISABLED`), which is not ported.
- Probe (all with zero divergences): Continuous Spell 170 agree (from 0), Continuous Trap 39 agree, Normal Spell 296, Normal Trap 294, Quick-Play 282. The rest panic loudly on gates not yet ported (field effects with codes 100, 71, 29, 12, 14, ...; equip and field spell types are still excluded from the activate gate). New probe env `DIFF_TRACE=1` (per-call frame ids) and `DIFF_LOG_FILE`. Port unfinished.

## Slice 37: Equip and Field Spell activations in the gate

- Gate: Equip (`TYPE_SPELL|TYPE_EQUIP`) and Field (`TYPE_SPELL|TYPE_FIELD`) Spell activate effects. Probe, zero message divergences: Field Spell 79 agree, Equip Spell 38 agree. The three Field Spell "log lines differ" cards are loud refusals (`registering an effect that sets a global flag or grants effects is not supported yet`, the oracle runs them). Activating a Field card from the hand still panics ("Field and Pendulum cards is not ported yet"), and `EFFECT_TYPE_EQUIP` effects (the equip bonus itself: codes 100, 101, 41, 42, 47, 85) are not in the gate, so most Equip Spells still panic. Port unfinished.

## Slice 38: field-type stat auras

- Gate: the stat/level effects accepted as single effects (`EFFECT_UPDATE_ATTACK`, `SET_ATTACK(_FINAL)`, `UPDATE_DEFENSE`, ..., `UPDATE_LEVEL`) are also accepted as `EFFECT_TYPE_FIELD` auras with a target range (`card_filter_effect` already walks the aura set). Probe, zero divergences: Continuous Spell 170→194, Field Spell 79→119; other sweeps unchanged. `Duel.RegisterEffect` stat auras (global) and `EFFECT_TYPE_EQUIP` bonuses are still outside the gate. Port unfinished.

## Slice 39: EFFECT_CANNOT_BE_EFFECT_TARGET / EFFECT_CANNOT_SELECT_EFFECT_TARGET

- `card_can_be_effect_target_by` now runs both effect families (`effect::get_value(peffect, 1)`: the value function gets `(this, reason effect, reason player)` or `(this, reason effect, card)`) instead of asserting that none exists. Gate: both codes as single and field effects and as global aura codes. Scenario `effect_target_restrictions_agree_with_the_oracle` (both value callbacks run in both cores). Note for scenario authors: `IsCanBeEffectTarget` with an unregistered effect crashes the C++ oracle (null handler).
- Probe, zero divergences: Normal Spell 298, Normal Trap 294, Quick-Play 282, Continuous Spell 197, Field Spell 131, Continuous Trap 42. Port unfinished.

## Slice 40: EFFECT_CANNOT_CHANGE_POSITION / EFFECT_CANNOT_FLIP_SUMMON
- `is_capable_change_position` honours card and player `CANNOT_CHANGE_POSITION`; `is_can_be_flip_summoned` now checks the player flip-summon ban, card `CANNOT_FLIP_SUMMON` and `CANNOT_CHANGE_POSITION`. Both codes admitted to the gate.
- Oracle scenario `cannot_change_position_agrees_with_the_oracle` passes, but its Lua-side `IsCanChangePosition` outputs were `true` in both cores before and after, so it only weakly exercises the new check.
- Not ported: flip-summon `check_unique_onfield`, `STATUS_FORBIDDEN`.

## Slice 41: global EFFECT_CANNOT_INACTIVATE / EFFECT_CANNOT_DISEFFECT
- `is_chain_negatable` / `is_chain_disablable` now run the global field-effect value loops (`field_effect_blocks_chain`) instead of asserting; both codes are admitted as `Duel.RegisterEffect` auras.
- Bug fixed: the Lua native `Duel.IsChainNegatable` is an always-true stub upstream; the Rust native called the real check. Found by the new oracle scenario `global_cannot_inactivate_blocks_the_negation` (both value functions fire and agree with the oracle; the negation is correctly blocked).
- Not ported: card-registered field effects with code 12 (probe still panics on card 18973184); the 3 Field Spell "log lines differ" refusals remain.

Slice 41b: card-registered (single/field) `EFFECT_CANNOT_INACTIVATE` / `EFFECT_CANNOT_DISEFFECT` admitted to the gate; probe card 18973184 now matches the oracle. Masks 131074, 131076, 262146 show no divergence lines; workspace tests green. No dedicated scenario beyond the global one in slice 41.

## Slice 42: field-type race/attribute/code changes; live query properties
- `monster_props` gate shape now also admits field-type effects (and, for field kind, conditions), so `EFFECT_CHANGE_RACE`/attribute/code auras on cards are accepted.
- Bug fixed: query race/attribute came from an approximation reading only single `ADD_*` effects; queries now use the live `card_get_race`/`card_get_attribute` as upstream does. Found by the new scenario `field_race_and_attribute_changes_agree_with_the_oracle` (query bytes differed).
- Probe card 3055018 (Field Spell) now stops on the separate, loud "Field and Pendulum activation not ported" refusal. All seven masks show no divergence except the 3 known Field Spell log refusals.

Slice 42b: field-type `EFFECT_CANNOT_SELECT_BATTLE_TARGET` / `EFFECT_CANNOT_BE_BATTLE_TARGET` admitted to the gate (their consumers already use `is_affected_by_effect`, which includes field effects). Probe card 1942635 matches the oracle, but the probe does not run a battle, so there is no scenario exercising the field form in combat: unverified in battle.

Slice 42c: scenario `field_battle_target_restrictions_change_the_attackable_targets` now exercises the field forms against the oracle (attackable-target lists). The field `CANNOT_SELECT_BATTLE_TARGET` filters targets identically in both cores; the field `CANNOT_BE_BATTLE_TARGET` value function was never invoked in either core, so that form is only shown to agree, not shown to take effect. Combat resolution with these effects is still not run.

## Slice 43: EFFECT_CANNOT_SSET
- New `sset_blocked` (card `CANNOT_SSET` plus `is_player_can_sset` target functions) applied in the idle Set list, `spell_set`, `SpellSetGroup` and `Card:IsSSetable`; code 24 admitted as a card/field effect and a global aura.
- Oracle scenario `cannot_sset_agrees_with_the_oracle` (player-target effect with a target function; `IsSSetable` and `Duel.SSet` both blocked, agree with the oracle). All seven probe masks: no divergence (3 known Field Spell refusals remain). Workspace tests green.
- Not ported: `EFFECT_MONSTER_SSET`, `EFFECT_SSET_COST`, the card-level `STATUS_FORBIDDEN` check in `is_setable_szone`.

## Slice 44: EVENT_BATTLE_DAMAGE
- The battle `Damage` unit now raises the single and group `EVENT_BATTLE_DAMAGE` (reason card = attacker) and runs `process_single_event`, as upstream does after `EVENT_DAMAGE`. The event is admitted as a single trigger and as a global continuous event.
- Oracle scenario `battle_damage_event_reaches_global_and_single_listeners`: both listeners fire and match the oracle. All seven probe masks: no divergence (3 known Field Spell refusals remain); workspace tests green.
- Loud refusal added: a lethal direct battle hit by a card with `EFFECT_MATCH_KILL` (MSG_MATCH_KILL) is not ported. The Damage unit is still battle-only (no `Duel.Damage` reflect/recover paths).

## Slice 45: Field Spell activation from the hand
- The activation step now moves a Field Spell activated from the hand into the Field Zone (Spell zone, sequence 5, as `LOCATION_FZONE`); Pendulum activation from the hand stays a loud refusal. The `DUEL_1_FACEUP_FIELD` branches stay refusals (asserted in `move_to_field_unit`).
- Verified by the real-card probe only (no dedicated scenario): mask 524290 (Field Spell) went from 131 agreeing card runs to 207 with no divergence; masks 2, 4, 65538, 131074, 131076 and 262146 still show no divergence (298, 294, 282, 213, 42, 44 agree). Workspace tests green.

## Slice 46: field triggers on EVENT_ATTACK_ANNOUNCE
- `EVENT_ATTACK_ANNOUNCE` admitted to the single/field trigger list (its raise site was already ported for continuous effects). Oracle scenario `a_forced_trigger_on_attack_announce_chains_and_resolves` (forced field trigger on a direct attack; fires and matches the oracle). Probe: mask 524290 219 agree (was 207), masks 2, 4, 65538, 131074 unchanged, no divergence.
- Only the forced (`TRIGGER_F`) form is scenario-checked; an optional (`TRIGGER_O`) prompt on attack announce is covered by the probe only, which does not battle.

## Slice 47: field triggers on EVENT_BE_BATTLE_TARGET, EVENT_CHAINING, EVENT_CHAIN_SOLVED
- Admitted to the single/field trigger list. Oracle scenario `forced_triggers_on_chaining_and_chain_solved_agree_with_the_oracle`: forced field triggers on chaining and chain-solved fire for both players' copies and the full prompt sequence matches the oracle. Probe: masks 524290 (234), 131074 (216), 131076 (45) gained agreeing runs; 262146, 2, 4, 65538 unchanged; no divergence anywhere.
- `EVENT_BE_BATTLE_TARGET` triggers are probe-only (the probe does not battle): unverified in combat.

## Slice 48: EVENT_RELEASE, EVENT_TOSS_COIN, EVENT_FLIP, EVENT_DAMAGE_STEP_END listeners
- Admitted as global continuous events (all four) and single/field triggers (all but TOSS_COIN); their raise sites were already ported.
- Oracle scenario `release_and_toss_coin_events_reach_global_listeners` (global continuous listeners on release and coin toss: both fire and match). It exposed a wrong error string: the card-or-group argument check said `"Card or Group"`; upstream says `"Card" or "Group"` (fixed in `duel.rs` and `card.rs`).
- Probe: 524290 243, 131074 219, 262146 47 agree (up from 234, 216, 44); no divergence in any mask.
- EVENT_FLIP, EVENT_DAMAGE_STEP_END and the trigger forms of RELEASE are probe-only (no scenario flips a card or runs a damage step with a listener).

## Slice 49: EFFECT_TYPE_EQUIP bonus effects (partial)
- The card effect lookups (`card_filter_effect`, `card_is_affected_by_effect`, `..._for`, `card_get_card_effect`) now include the `EFFECT_TYPE_EQUIP` effects of the cards equipped to the card (`equiping_cards` -> `equip_effect`), as upstream does.
- Gate: equip-type effects are admitted for the stat codes, the indestructible/restriction codes of `destroy_effect`, and `EFFECT_CANNOT_ATTACK`. Equip Spell probe (mask 262146): 174 agreeing runs (was 47), no divergence; the other masks unchanged.
- Oracle scenario `equip_type_effects_apply_to_the_equipped_monster`: cannot-attack and indestructible-by-effect apply identically in both cores (a Destroy is blocked). Note: the +700 `UPDATE_ATTACK` equip effect reported 0 attack in BOTH cores for the filler monster, so the attack bonus itself is not shown to work.
- Still refused: equip-type effects with other codes (probe: 2, 1, 127, 208, 122, 150, 194...). Target-effect and Xyz-material lookup loops are still not modelled.

Slice 49b: equip-type race/attribute/code changes and the equip forms of `EXTRA_ATTACK`, `EXTRA_ATTACK_MONSTER`, `ATTACK_ALL`, `DIRECT_ATTACK` admitted. Equip Spell probe: 183 agreeing runs (was 174), no divergence. The equip scenario now also registers an equip `CHANGE_RACE`; both cores report race 0 after the equip (as for the attack bonus, the bonus effects are not observably active in that setup), so those effects are shown to agree, not shown to take effect. Still refused for equips: codes 2 (DISABLE), 1 (IMMUNE_EFFECT), 208, 127/150 with conditions or function values, 196, 203.

## Slice 50: EVENT_BATTLE_START
- The damage step now raises the single (attacker, target) and group `EVENT_BATTLE_START` and processes them, as upstream step 20 does; admitted as a global continuous event and a single/field trigger. The 6-step battle flag (`DUEL_6_STEP_BATLLE_STEP`) now refuses loudly at this step.
- Oracle scenario `battle_start_event_reaches_global_and_single_listeners` (both listeners fire in a direct attack, matching the oracle). Probe: 524290 246 and 131074 222 agree (up from 243, 219); no divergence in any mask; workspace tests green.
- The existing simplified step 20 (always emits the event hint and point event) still ignores the non-6-step trigger-presence branch of upstream.

## Slice 51: battle damage modifiers (`calculate_battle_damage`)
- `damage_calculation` now calls a port of `field::calculate_battle_damage`: `EFFECT_DEFENSE_ATTACK`, `EFFECT_CHANGE_BATTLE_STAT`, `EFFECT_PIERCE` (incl. the double-damage test), `EFFECT_BOTH/ALSO/REFLECT/AVOID/NO_BATTLE_DAMAGE` and `EFFECT_CHANGE_BATTLE_DAMAGE` (card and player level, value functions called). Admitted to the gate for single/field/equip effects and, for the player-level ones, as global auras. `EFFECT_BATTLE_DAMAGE_TO_EFFECT` refuses loudly.
- Oracle scenario `battle_damage_modifiers_agree_with_the_oracle` (pierce, pierce + `DOUBLE_DAMAGE`, half and set damage, both, battle stat, reflect, also, no damage, player-level avoid): all agree with the oracle, including the upstream quirk that a plain `DOUBLE_DAMAGE` pierce value does not double. Probe: 524290 249, 131074 225, 262146 189, 4 296 agree; no divergence in any mask.
- Not covered by a scenario: avoid/reflect/also on the target card (the scenarios use direct attacks and defense-position pierce), and `damchange`/`reason_card` use by later steps (the damage unit still raises with the attacker as reason card).

## Slice 52: `EFFECT_FLAG_SINGLE_RANGE` for property-style single effects
- The gate admits `EFFECT_FLAG_SINGLE_RANGE` on single effects of the stat, monster-property and indestructible/restriction shapes (without condition or operation for the last); `effect_is_available` already models the range, enabled and face-up checks. Still refused: `SINGLE_RANGE` on every other shape (triggers, ignitions, quick effects, activation-related).
- Oracle scenario `single_range_property_effects_follow_the_range` (attack bonus and race change in the Monster Zone, a Spell-zone-ranged defense bonus on a monster): both cores report the same values. Probe: 524290 252, 131074 228, 262146 192 agree (up from 249, 225, 189); no divergence in any mask.

## Slice 53: EVENT_BATTLED, EVENT_BATTLE_DESTROYING, EVENT_CHANGE_POS listeners
- Admitted as single/field triggers (all three) and `EVENT_BATTLE_DESTROYING` as a global continuous event; their raise sites were already ported. Oracle scenario `change_position_events_reach_their_listeners` (global continuous listener fires and matches; the single trigger on the scripted card fires in neither core). Probe: 131074 231, 262146 213 agree (up from 228, 192); no divergence in any mask.
- Tried and reverted: `EVENT_LEAVE_FIELD` as a global/field continuous event. The probe caught a divergence (card 17787975: the oracle ran the listener where the Rust core did not), so some LEAVE_FIELD raise site is still missing in the Rust core; it stays refused. BATTLED and BATTLE_DESTROYING trigger forms are probe-only (no scenario fights with a listener).

## Slice 54: the disable / forbidden / immune subsystem

Ported: `card::refresh_disable_status`, `filter_immune_effect` (cached `Card::immune_effect`, refreshed only there, as upstream), `effect::is_immuned`, `field::{add_to,update,adjust}_disable_check_list` (iterating the live ordered set, `STATUS_TO_ENABLE` / `STATUS_TO_DISABLE`, `reset(RESET_DISABLE)`), `filter_disable_related_cards`, `filter_affected_cards`. `card_is_affected_by` is now `&mut self` and honours `EFFECT_FLAG_IGNORE_IMMUNE` and the immune list.

Hooks: `card_add_effect` / `card_remove_effect` (all five containers), equip / unequip, add / cancel / clear card target, global `Duel.RegisterEffect` add and remove, `enable_field_effect` (refresh, `RESET_DISABLE`, related cards), `adjust_instant`, Adjust step 2, chain solving (before `adjust_instant` and after `EVENT_CHAIN_SOLVED`), equip, send-to (step 3 and the per-card refresh), move-to-field, change position (refresh when not enabling), Xyz overlay.

Admitted: `EFFECT_IMMUNE_EFFECT`, `EFFECT_DISABLE`, `EFFECT_CANNOT_DISABLE`, `EFFECT_FORBIDDEN` as single, field, equip and global effects (including `SINGLE_RANGE`). `Card.IsImmuneToEffect` / `IsCanBeDisabledByEffect` no longer refuse.

Oracle scenarios: `disable_aura_sets_the_disabled_status_and_negates_effects`, `immune_and_forbidden_effects_agree_with_the_oracle`. Probe agreeing runs rose (131074: 231 -> 237, 262146: 213 -> 232); no new divergences.

Known gaps: `filter_affected_cards` goes through `filter_field_card`, which hides SUMMONING / SPSUMMON_STEP cards (upstream does not); the target-type and Xyz-material effect forms are still gated out; Xyz-material checks (`is_can_be_*_material`) and the card-counter `COUNTER_NEED_ENABLE` check are not ported; the `EVENT_LEAVE_FIELD` continuous divergence (probe card 17787975) is not yet re-examined.


## Slice 55: continuous EVENT_LEAVE_FIELD admitted; premature clear_card_target removed

The long-standing `EVENT_LEAVE_FIELD` continuous divergence (probe card 17787975) was a send-to ordering bug: the Rust step 8 cleared the leaving card's card-target links (`clear_card_target`) before the leave events were processed, but upstream clears them only in step 10 (the move-to-S/T-zone variant at operations.cpp:4565 is the only early one). Removed the early clear, re-admitted `EVENT_LEAVE_FIELD` as a continuous event (`CONTINUOUS_EVENTS` is now 43). Probe: Continuous Spell 237 -> 240, Continuous Trap 45 -> 72 agreeing runs, no divergences besides the 3 known Field Spell log refusals. Verified by the probe only (no dedicated scenario yet).

## Slice 56: single EFFECT_CANNOT_SPECIAL_SUMMON; conditional SINGLE_RANGE property effects

Admitted `EFFECT_CANNOT_SPECIAL_SUMMON` as a single effect (its consumers in the summon checks were already ported) and dropped the "no condition" restriction on `SINGLE_RANGE` destroy-style effects (the condition runs inside `effect_is_available`). Probe agreeing runs: Continuous Spell 240 -> 243, Field Spell 252 -> 255; no new divergences. Probe-verified only.

## Slice 57: field triggers with a hand range

The `new_ochain_h` path (hand triggers: `check_spself_from_hand_trigger`, the hand-chain bookkeeping in the trigger step) was already ported, but the gate still refused field triggers whose range includes `LOCATION_HAND`. Admitted them (deck and extra ranges stay refused). Effect-monster probe (`DIFF_ALL=33 DIFF_LIMIT=400`): 721 -> 755 agreeing runs, and the set of divergences is identical before and after (7 pre-existing "messages differ" entries, e.g. cards 402568, 5244497, 6967870, 6116731, 1371589: not yet investigated). Probe-verified only.

## Slice 58: battle damage is raised on the reason card

`Processors::Damage` takes the reason card from `calculate_battle_damage` (the stronger side: the target when the attacker is weaker), not always the attacker. The Rust damage unit used `core.attacker`, so `EVENT_DAMAGE` / `EVENT_BATTLE_DAMAGE` (single and global) went to the wrong card and `reason_player` was wrong. `core.battle_reason_card` now carries it. Effect-monster probe (`DIFF_ALL=33 DIFF_LIMIT=400`): 755 -> 757 agreeing, three divergences resolved (cards 6967870, 1371589 and one more). Still open there: cards 402568 / 2792265 / 5901497 (call 93), 5244497, 6116731 (Rust asks a yes/no where the oracle opens a chain window). `arg.reason_player`-based `EVENT_PRE_BATTLE_DAMAGE` and the `damchange` (`REASON_EFFECT`) damage form are still not ported. Probe-verified only.

## Next major slice (not started): the Normal Summon procedure (`EFFECT_SUMMON_PROC`, tributes)

Findings from reading upstream and the current port:
- The probe's biggest effect-monster refusal is `EFFECT_SUMMON_PROC` (code 32, 36 runs in `DIFF_ALL=33 DIFF_LIMIT=400`), followed by `EVENT_BE_MATERIAL` (1108), `EFFECT_EXTRA_SUMMON_COUNT` (29) and the tribute effects (`EFFECT_DOUBLE_TRIBUTE` 150, `EFFECT_DECREASE_TRIBUTE`, `EFFECT_ADD_EXTRA_TRIBUTE`, extra release).
- The current `summon_rule` (`processor/summon.rs`) takes only `(player, target, zone, ignore_count)` and the ordinary-summon checks in `processor.rs` (`is_can_be_summoned_ignoring`, `tribute_count`, `check_tribute`) are level-based and effect-free; they omit the `STATUS_FORBIDDEN`, `EFFECT_SUMMON_COST`, Gemini and `EFFECT_EXTRA_SUMMON_COUNT` branches of `card::is_can_be_summoned`.
- Needed from upstream: `card::filter_summon_procedure` / `check_summon_procedure` / `is_summonable` (card.cpp:2546-2644, 3143), the full `Processors::SummonRule` (operations.cpp:1775-2300: procedure choice by `SelectOption`, `SelectYesNo` 90, `select_tribute_cards`, `EFFECT_DECREASE_TRIBUTE` accounting with hints, `EFFECT_SUMMON_COST`, `ExecuteTarget` / `ExecuteOperation` of the procedure with `(card, min_tribute, zone, releasable, extra_effect)`), the matching Set rule (card.cpp:2645-2736, operations.cpp ~2507), `get_summon_release_list`, `check_tribute`, `get_summon_tribute_count`, and the Lua natives `Duel.CheckTribute`, `Duel.SelectTribute`, `Card.GetSummonTributeCount`.
- Suggested order: (1) card-level checks + `is_can_be_summoned` parity with `Card.IsSummonable`, behind an assertion in `summon_rule` when a procedure is selected; (2) the `SummonRule` steps with a procedure, tested with a scripted no-tribute procedure scenario; (3) tribute effects; (4) `EFFECT_EXTRA_SUMMON_COUNT`; (5) the Set rule.
- Unexplained probe divergences to look at first (they predate this): effect-monster cards 402568 / 2792265 / 5901497 (call 93), 5244497 (call 113), 6116731 (Rust asks the flip trigger's yes/no where the oracle opens a chain window; the script logs of `postg` are identical in both cores, so the difference is in trigger bookkeeping after a flip in the damage step).

## Phase 9 (started): decoder robustness test

`message::tests::arbitrary_payloads_decode_without_panicking_and_round_trip` feeds 20,000 deterministic pseudo-random payloads to `Message::decode` and checks that nothing panics and every decodable payload re-encodes byte for byte. This is a stand-in for the planned `cargo-fuzz` target, which needs a nightly toolchain and is not set up. The million-duel run, response fuzzing at every request, sanitizer builds, benchmarks, coverage report and the move of the C++ into `oracle/` have not started.

## Slice 59: MSG_SELECT_BATTLECMD direct-attack flag

The battle command frame wrote `opponent_monsters == 0` as each attacker's direct flag; upstream writes `card->direct_attackable` (which `EFFECT_DIRECT_ATTACK` sets even when the opponent has monsters). Fixed. Effect-monster probe (`DIFF_ALL=33 DIFF_LIMIT=400`): 757 -> 761 agreeing, and the call-93 divergences (cards 402568, 2792265, 5901497) are gone. Remaining there: 5244497 (call 113) and 6116731 (flip trigger prompt). Probe-verified only.

## Slice 60: damage-step flip delay and self-destroy suppression

Ported `core.flip_delayed` with `new_fchain_b` / `new_ochain_b`: flip triggers raised inside the damage step wait and move to the front of the pending chains when it ends (BattleCommand steps 31 and 34). Also set `core.selfdes_disabled` for the damage step (steps 19 -> 30 / 34; it was only stored before, so the self-destroy check ran inside the damage step) and added the missing `filter_disable_related_cards` for battle-destroyed cards (step 30). Effect-monster probe: 761 -> 762 agreeing; card 6116731 now agrees; the only divergence left there is 5244497 (agrees alone, differs in the 400-card run). Probe-verified only.

## Open probe divergences (400-card runs, found after slice 60)

- Equip Spell mask: card 71453557 was fixed in slice 61 (see below).
- Spell/Trap mask 4: card 26357901 and effect-monster card 5244497 agree alone but differ in the 400-card run (see slice 63).

## Slice 61: control is pinned on special summon

`SpSummonStep` step 3 skipped upstream's `set_control(target, current.controler, 0, 0)`. A monster special summoned to a field other than its owner's (Autonomous Action Unit pulls an opponent's graveyard monster) therefore had no `EFFECT_SET_CONTROL`, so the next adjust handed it back to its owner and Rust emitted an extra control-change prompt. Added the call. Equip Spell probe (`DIFF_ALL=262146 DIFF_LIMIT=400`): card 71453557 agrees; 698 cards agree and the rest are explicit unported-feature refusals or the script-registration refusal. Workspace tests pass. Probe-verified only.

## Slice 62: hand-shuffle hint order, assumed properties, Normal Summon location

- `shuffle_hand` re-sends `MSG_CARD_HINT` for each client-hint effect. Upstream walks `card::indexer`, an `unordered_map` keyed by effect pointer; with few effects libstdc++ yields the newest insertion first, so Rust now walks newest-effect-first (an approximation: pointer-hash bucket collisions can reorder it, which no port can reproduce). Card 21501961 agrees.
- `Card.AssumeProperty` values were never restored (only by `Duel.AssumeReset`). Upstream restores them when the outermost Lua call returns (`call_depth == 0`); `with_lua` now does this at its top-level entry. Card 67331360 agrees.
- The Normal Summon step reached by a plain summon set `summon_location = MZONE` and `summon_sequence`; upstream does that only in the Gemini step (10), so a plain Normal Summon keeps `summon.location = HAND`. This changed `Card.IsSummonLocation(LOCATION_HAND)` results (card 37654623 agrees).
- Probe masks (`DIFF_LIMIT=400`): Quick-Play and Continuous Spell have no frame differences; Field Spell has none. Open: 31036355, 9032529, 26357901 (masks 2/4) and 5244497 (mask 33). Probe-verified only; workspace tests pass.

## Slice 63: set_control on Normal Summon / Set, phase-reset order

- `MonsterSet` step 10 and `SummonRule` step 12 skipped upstream's `set_control(target, current.controler, 0, 0)`; a card summoned to a field other than its owner's was handed back on the next adjust (card 9032529 agrees).
- `reset_phase` walks `pheff` newest-first (`unordered_set<effect*>`, same approximation as `cheff`); card 31036355 agrees.
- Probe (`DIFF_LIMIT=400`): Normal Spell (1153) and Field Spell (761) have no frame differences, Normal Trap 1142 agree. The only frame differences left are 26357901 (mask 4) and 5244497 (mask 33); both agree when run alone and differ only inside a 400-card run, which points at an unordered-container ordering in the oracle that depends on earlier duels in the process, not at a Rust divergence (not proven).

## Slice 64: Normal Summon checks and summon materials

- `is_can_be_summoned_ignoring` now follows `card::is_can_be_summoned`: the `EXTRA_SUMMON_COUNT` / `extra_summon` count rule (a used extra summon with the count spent now fails; an unused one asserts as unported), `STATUS_FORBIDDEN`, `EFFECT_SUMMON_COST` cost conditions, `EFFECT_CANNOT_SUMMON` on the card and the player lock (`player_can_summon_card`), the unique-on-field check, and the Advance Summon lock (`SUMMON_TYPE_ADVANCE` forbidden leaves max tributes at 0). A card with `EFFECT_SUMMON_PROC` / `EFFECT_LIMIT_SUMMON_PROC` still asserts (the procedure is the next piece). `EFFECT_CANNOT_SUMMON` joined `AURA_CODES` (53).
- `SummonRule` step 6 now sets the summon location/type there (as upstream: `NORMAL`, `|= ADVANCE` after releasing tributes; step 8 no longer overwrites it), records the tributes as the summoned card's materials (`set_material`) and raises `EVENT_BE_PRE_MATERIAL` (step 12) and `EVENT_BE_MATERIAL` (step 17). The effect-driven special-summon step 3 raises `EVENT_BE_MATERIAL` for cards with materials. Both events are in `SINGLE_TRIGGER_EVENTS` (29).
- Effect-monster probe (`DIFF_ALL=33 DIFF_LIMIT=400`): 762 -> 786 agreeing; Quick-Play 1098 -> 1101, Continuous Spell 939 -> 944. Other masks unchanged; workspace tests pass. Probe-verified only.
- Still refused: `Card.IsSummonable` / `Duel.Summon` with a procedure effect, minimum tribute count or zone mask (tribute-effect scripts such as `EFFECT_ADD_EXTRA_TRIBUTE` need `get_summon_release_list` and the tribute selection with extra lists).

## Slice 65: summon-limit effects with a range

`EFFECT_SPSUMMON_CONDITION` / `EFFECT_REVIVE_LIMIT` / `EFFECT_UNSUMMONABLE_CARD` with `EFFECT_FLAG_SINGLE_RANGE` (the usual form on Extra Deck and Ritual monsters) are now accepted by the gate. Effect-monster probe: 786 -> 789 agreeing, no regressions in the other masks; workspace tests pass. Probe-verified only.

## Slice 66: EVENT_BATTLE_CONFIRM, battle position, attack-cancel checks

- The battle step now raises `EVENT_BATTLE_CONFIRM` (single events on attacker and target, then the global event) before the damage-step hint 41, and records `core.attack_target_was_facedown` for the facedown pre-field id.
- `Card.GetBattlePosition` returns the new `Card::temp_position`, which step 21 sets for attacker and target before a facedown target is flipped (it was a stub returning `UINT32_MAX`).
- Steps 21, 23 and 25 of the attack unit honour `STATUS_ATTACK_CANCELED` as upstream does (jump to step 33; step 25 also resets `PHASE_DAMAGE_CAL`). `Duel.CalculateDamage` from a `BATTLE_CONFIRM` trigger now follows the oracle (card 8687195).
- `EVENT_BATTLE_CONFIRM`, `EVENT_DAMAGE` and `EVENT_RECOVER` are accepted as trigger events (32 in `SINGLE_TRIGGER_EVENTS`).
- Effect-monster probe (`DIFF_LIMIT=400`): 789 -> 816 agreeing and no frame differences remain there (5244497 now agrees too). Other masks unchanged. Cards that register a `RESET_PHASE | PHASE_DAMAGE` flag effect (e.g. 2851070) still stop at the reset gate, as designed. Probe-verified only; workspace tests pass.

## Phase 9: scale run harness

`opening_vs_oracle::scale_whole_duels_match_the_oracle` (ignored) compares whole multi-turn duels with summons, sets and attacks frame by frame against the oracle. `OCG_DUELS` (default 200) and `OCG_FIRST_SEED` choose the range; flags rotate through no-hand-limit, face-up-defense summons and the default. Measured: 5,000 duels (seeds 20000-24999) in 178 s in release mode (~28 duels/s) all agree, so the planned one million duels is about 10 hours of one core. A later run of 50,000 duels (seeds 25000-74999, release mode, after slice 74) agreed in 742 s (~67 duels/s); a 1,000,000-duel run (seeds 75000 onward) finished afterwards (seeds 75000-1074999, release mode, 14,746 s): all 1,000,000 duels agree with the oracle frame by frame. These are script-free vanilla decks, so this says nothing about card-effect parity beyond what the `real_cards_diff` probe covers. The vanilla (script-free) decks do not exercise real card effects; that coverage comes from the `real_cards_diff` probe.

## Slice 67: end-of-Battle-Phase trigger

`EVENT_PHASE | PHASE_BATTLE` (the end of the Battle Phase, raised by `BattleCommand` step 41) is accepted as a phase trigger. Probe (`DIFF_LIMIT=400`): Effect Monster 816 -> 831 agreeing, Normal Spell 1153 -> 1155, Quick-Play 1101 -> 1106, Continuous Spell 953 -> 960. Card 21501961 (Quick-Play) differs again inside the 400-card run in the hand-shuffle hint order (agrees alone): that is the pointer-hash order of upstream's `unordered_map` that Rust approximates newest-first (see slice 62), so it can flip with unrelated state. Probe-verified only; workspace tests pass.

## Slice 68: single summon locks and ranged battle restrictions

Single `EFFECT_CANNOT_SUMMON` / `EFFECT_CANNOT_FLIP_SUMMON` (both read through `card_is_affected_by_effect`) and the single battle-restriction effects with `EFFECT_FLAG_SINGLE_RANGE` (`EFFECT_CANNOT_BE_BATTLE_TARGET` etc.) are accepted. Probe (`DIFF_LIMIT=400`): Effect Monster 831 -> 840 agreeing and no frame differences remain there; Quick-Play 1106 -> 1107; Equip Spell 704 -> 707. Probe-verified only; workspace tests pass.

## Slice 69: Eyes Restrict markers and material restrictions

The Eyes Restrict equip-limit markers (`89785779`, `89785779 + EFFECT_EQUIP_LIMIT`, read only by `utility.lua`) join the equip-limit shape, and single `EFFECT_CANNOT_BE_{FUSION,SYNCHRO,XYZ,LINK}_MATERIAL`, `EFFECT_CANNOT_BE_MATERIAL` and `EFFECT_MATERIAL_CHECK` effects are accepted (read by `card_can_be_material` and `card_set_material`, both ported). Probe (`DIFF_LIMIT=400`): Effect Monster 840 -> 861 agreeing with no frame differences; Normal Spell 1156, Normal Trap 1146 (only 26357901 differs), Quick-Play 1110, Continuous Spell 963, Field Spell 767. Probe-verified only; workspace tests pass.

## Slice 70: `get_cteffect` (Continuous Trap activations)

Ported `field::get_cteffect`, `get_cteffect_evt` and `check_cteffect_hint` (a Continuous Trap's plain activation may instead use one of its own trigger or quick effects) with the `AddChain` steps 3-5 that offer the Yes/No (description 94) and option prompts and swap the chosen effect into the chain (`EFFECT_TYPE_ACTIVATE` is added to the chosen effect, as upstream does, plus the description-65 `RESET_CHAIN` hint effect). The Damage Step activation check in `activate_card_checks` and the free-chain `spe_effect` counts (idle/phase windows and the quick-effect window) use it. The gate no longer refuses these activations.

Continuous Trap probe (`DIFF_ALL=131076 DIFF_LIMIT=400`): 268 -> 892 agreeing, no frame differences. Other masks unchanged except card 25700114 (Normal Trap), which differs only inside the 400-card run in the order of repeated `MSG_CARD_HINT` frames and agrees alone (the same unordered-container artefact as slices 62 and 67). Probe-verified only; workspace tests pass.

## Slice 71: ranged self-destroy effects

Single `EFFECT_SELF_DESTROY` / `EFFECT_SELF_TOGRAVE` with `EFFECT_FLAG_SINGLE_RANGE` are accepted (read by `adjust_self_destroy_set`, which honours the range). Probe (`DIFF_LIMIT=400`): Effect Monster 861 -> 864, Continuous Spell 963 -> 969, Continuous Trap 892 -> 918, Equip Spell 707 -> 713; the only frame differences left are the order-dependent cards 21501961, 25700114 (card-hint order) and 26357901. Probe-verified only; workspace tests pass.

## Slice 72: `EFFECT_SUMMON_PROC` (Normal Summon procedures)

Ported `card::filter_summon_procedure`, `check_summon_procedure` and `is_summonable`, and the procedure path of `SummonRule` (step 0 option list with `SelectOption` between the ordinary Summon and each procedure, step 4 procedure target, step 5 `EFFECT_SUMMON_COST` operations, step 7 summon type `(value & 0xfffffff) | NORMAL` and the procedure operation, `dec_count`, the `EFFECT_FLAG_SPSUM_PARAM` position and side, procedure effects on the summon events, and the oath bookkeeping on negation and completion). `SummonRule` step 8 now honours `ignore_count` and step 6 clears `reason_effect`, as upstream does. `Card:IsSummonable` / `IsMSetable` take the procedure effect (Summon only) and the minimum tribute count. The harness now decodes `MSG_SELECT_TRIBUTE`. The gate accepts single and field `EFFECT_SUMMON_PROC`.

Still asserting (fail loudly): `EFFECT_EXTRA_SUMMON_COUNT` after the count is used up, `EFFECT_LIMIT_SUMMON_PROC`, set procedures, `summon_depth` nesting, the optional-tribute Yes/No. Probe (`DIFF_LIMIT=400`): Effect Monster 816 -> 1012 agreeing with no frame differences; the other masks are unchanged (Normal Spell 1156, Normal Trap 1145, Quick-Play 1110, Continuous Spell 972, Continuous Trap 918, Equip Spell 713, Field Spell 770), the remaining differences being the known order-dependent 25700114 / 26357901 and cards using the unported `EFFECT_TYPE_GRANT`. Probe-verified only; workspace tests pass.

## Slice 73: `EFFECT_EXTRA_SUMMON_COUNT`, Set-with-tribute fix, harness prompts

`EFFECT_EXTRA_SUMMON_COUNT` (single, field and global) is ported through `card_filter_summon_procedure`, `card_check_summon_procedure`, `is_can_be_summoned_with` and `SummonRule` steps 1, 2, 4, 7 and 8 (the option between the ordinary count and each extra effect, `min_tribute`/`zone` carried in the unit, the card hint and operation when the extra count is used). Upstream quirk kept: step 2 reads `arg.min_tribute` and `arg.zone` once per call, so the ordinary tribute selection in that step sees the old values. `Duel.IncreaseSummonedCount` runs the extra effect's value. A release mask other than the default asserts. `Card:IsMSetable` honours the minimum tribute count (set procedures still error).

Bug fixed: `MonsterSet` step 5 did not set the summon location, summon player or material cards, nor the Advance bit, when Setting with tributes (a later Flip Summon then lacked `IsTributeSummoned`); its step 8 also ignored `ignore_count`. Found by card 8820526.

Harness: `MSG_SELECT_UNSELECT_CARD` is answered with the two-integer response the core expects (it was sending a bare index, which made both cores send `MSG_RETRY`), `MSG_SORT_CARD`, `MSG_ANNOUNCE_RACE` (64-bit mask) and `MSG_ANNOUNCE_ATTRIB` are answered, and the zone picker now uses the opponent's side. `MSG_ANNOUNCE_CARD` is still not answered.

Probe (`DIFF_LIMIT=400`): Effect Monster 1012 -> 1023, Normal Spell 1165, Normal Trap 1149, Quick-Play 1124, Continuous Spell 1000, Continuous Trap 923, Equip Spell 713, Field Spell 803 agreeing. Remaining differences: 26357901 (order-dependent), set-procedure `IsMSetable` (80921533), cards refused through the unported `EFFECT_TYPE_GRANT` registration, 9267769 and the `MSG_ANNOUNCE_CARD` prompt the harness cannot answer. Probe-verified only; workspace tests pass.

## Slice 74: `EFFECT_DISABLE_EFFECT`

A single `EFFECT_DISABLE_EFFECT` on a handler (the "negate the effects the card activates" marker) is accepted. When one of its effects is queued as a trigger (`process_single_event`) or put on the chain (`AddChain` step 2) the handler receives the `EFFECT_DISABLE_CHAIN` mark upstream adds (owned by the disabling effect's owner, valued with the chain id, reset by the disabling effect's value, plus `RESET_CHAIN` in the `AddChain` case); the two assertions that refused this are gone. Probe (`DIFF_LIMIT=400`): Effect Monster 1023 -> 1024, Normal Spell 1166, Normal Trap 1153, Quick-Play 1138, Continuous Trap 924, Equip Spell 715; no new differences. Probe-verified only; workspace tests pass.

## C++ moved into `oracle/`

The C++ core (`*.cpp`, `*.h`, `RNG/`) now lives in `oracle/` with its build recipe (`oracle/build.sh`); the old build files (`meson.*`, `premake5.lua`, `Android.mk`, `jni/`, `scripts/` and the upstream multi-platform workflow, now `oracle/ci/ygopro-core.yml`) were moved there too instead of being deleted, so an upstream merge still has them to apply to. The `lua/` submodule stays at the root because the Rust core compiles it as well. `tools/check_upstream_coverage.py` and `tools/check_constants.sh` read the new paths. CI (`.github/workflows/rust.yml`) now also runs the constants check and fails when `docs/upstream-coverage.md` is stale. It does NOT fail on uncovered items (167 remain), so the plan's "fail CI on an unmapped function" is still only partly done.

## Phase 9/10: upstream coverage report

`tools/check_upstream_coverage.py` writes `docs/upstream-coverage.md`: 895 of 1,064 C++ items (field/card/effect/duel/interpreter functions, processor units and Lua natives) are accounted for, 169 are listed. For Lua natives "accounted for" means the Rust side registers a native of that name (all five libraries are registered except a few internals; refusing an unported case is tracked here, not in the report); for engine functions it means some `/// Upstream:` tag names them, which undercounts: many ported functions (for example `card::add_counter`) are not tagged yet. `--strict` exits 1 when anything is uncovered, but it is not wired into CI and the untagged functions have not been audited, so the plan's "fail CI on an unmapped function" item is NOT done.

## Slice 75: harness answers MSG_ANNOUNCE_CARD

`real_cards_diff` now answers `MSG_ANNOUNCE_CARD` by declaring the lowest code that `ocgcore::api::is_declarable` (a public wrapper over the ported `is_declarable`) accepts. On 150 official scripts that call `Duel.AnnounceCard` (2 seeds each), 62 runs completed with no divergence; the rest fail loudly on unported effect shapes (codes 946, 10, 160, 1113, a type-0 effect). The port is still unfinished: the remaining items in the earlier lists are unchanged.

## Slice 76: EFFECT_PUBLIC

`EFFECT_PUBLIC` (single and field forms) is accepted by the effect gate and honoured where upstream reads it: a card entering the hand (`place_card`), a draw, and the `is_public` bit of card queries (hand and field). Step 12 of Adjust already used it. On the 22 official scripts that mention it, 58 of 66 probe runs agree and the rest stop on other unported effects (1027, 20, 86, 160 on one card). All eight 400-card masks re-run with no new divergence; card 25700114 differed once inside the batch run but agrees when run alone with and without this change, so it joins 26357901 as an order-dependent oracle result. The deck-reversed draw path (`EFFECT_REVERSE_DECK`) is still unported. The port is still unfinished.

## Slice 77: EFFECT_SET_POSITION

Adjust now runs upstream step 11: the last `EFFECT_SET_POSITION` effect on each non-Link monster forces its position through a `ChangePos` (setting `STATUS_CONTINUOUS_POS`/`STATUS_JUST_POS` as upstream), and the effect passes the gate in single and field form. On the 15 official scripts that mention it, 30 of 45 probe runs agree and the rest stop on other unported effects (946, 140 with a different type, 191, 23, 7). `EFFECT_CANNOT_CHANGE_POS_E` is read here; its use inside `ChangePos` still asserts. Workspace tests pass. The port is still unfinished.

## Slice 78: response fuzzing against the oracle

`tests/response_fuzz.rs` answers up to 300 requests per duel with random bytes (short, long, small integers, negative values, card-select shapes), sending the identical bytes to the oracle and the Rust core and requiring identical frames and status; the Rust core may not panic. It found one real divergence on the first run: `returns.at<int32_t>(0)` in C++ yields 0 when the response is shorter than four bytes, while the Rust core read the partial bytes. Fixed in `Duel::returns_i32`. After the fix 3,000 duels (896,117 `MSG_RETRY` frames) agree. Limits: the decks are script-free and the duels stay in the main phase, so effect prompts (chains, select-card with real cards, announce) are only fuzzed through the card-probe harness, not here. The port is still unfinished.

## Slice 79: fuzzed card probe, and the bugs it found

`real_cards_diff` gained `DIFF_FUZZ=1`: at about a third of the prompts it sends random garbage (0 to 13 bytes) to both cores and then resumes with the real answer; both must react identically (usually `MSG_RETRY`), and the unexpected-retry check is relaxed. `DIFF_TRACE=1` prints fuzz and answer bytes. Running all eight masks (6 seeds, ~16,000 runs) found four real bugs, all fixed:

- `BattleCommand` step 40 and `IdleCommand` step 10 were stubs that assumed no chain was open; a chain started in the Battle Phase or in the Battle/End Phase window was never resolved. Both now resolve it like upstream (`clear_chain_limit`, clear `STATUS_CHAINING`, emplace `SolveChain`, restart).
- `SelectUnselectCard` read the card index from a response shorter than eight bytes instead of treating it as 0 (`returns.at<int32_t>(1)`).
- `AnnounceRace`/`AnnounceAttribute` accepted a response shorter than its type instead of reading 0.

Remaining fuzzed rows: 21501961 and 25700114 differ in the order of two `MSG_CARD_HINT` frames (effects applied in an order that depends on C++ pointer ordering, the same class as 26357901), plus the known `EFFECT_TYPE_GRANT` log rows. Workspace tests pass. The port is still unfinished.

## Slice 80: throughput comparison

`tests/bench_vs_oracle.rs` (ignored) builds and advances 2,000 script-free openings (two 40-card decks, five-card hands, up to the first prompt) in each core. Release build, one run: oracle 20.3 s (99 per second), Rust 2.7 s (736 per second). The comparison is not like for like: the oracle's harness loads `constant.lua` and `utility.lua` into a fresh Lua state for every duel, and the Rust run does not include a card-script duel with effects. It shows no performance regression risk for the opening path, not a general speed claim. Benchmarks of effect-heavy duels, Criterion-style statistics and sanitizer builds are still not done. The port is still unfinished.

## Slice 81: warning-free build

The workspace now builds with no compiler warnings (`RUSTFLAGS=-D warnings cargo build --workspace --all-targets`), and CI runs that. `DuelAccess` (the native-function bridge trait) and `DuelHandle::duel` are crate-private, which removed 200+ missing-documentation warnings for an interface no outside crate uses; the structs still public got field docs. Dead code the privacy change exposed (unused getters, `Card::card_type`/`attribute`/`race`, four unused `DuelAccess` methods, a constant, two dead macros) was deleted. `cargo clippy` is not available in this devenv, so lint cleanliness beyond rustc warnings is unchecked. The port is still unfinished.

## Slice 82: `unsafe` audit (first pass)

A scan finds 150 `unsafe` occurrences in `crates/` (Lua FFI in `script/lua/`, the dynamic loader of the C++ oracle in `ocg-harness`). Every `unsafe` block already carried a `SAFETY` comment (some shared by several blocks in a function); the six `unsafe fn`s in `script/lua/handle.rs` lacked a `# Safety` section and now have one. This is a read-through, not a proof: it has not been checked with Miri or a sanitizer build (neither is set up here), and clippy's `undocumented_unsafe_blocks` lint is not available in this devenv. The port is still unfinished.

## Slice 83: Counter Traps pass the support gate

`EFFECT_TYPE_ACTIVATE` effects on Counter Traps (type `0x100004`) are accepted by the effect gate; the machinery they need (speed 3, `EVENT_CHAINING` raise, quick-effect windows) was already ported with the Normal Traps. On the 400 official scripts that mention `EVENT_CHAINING`, 599 of the runs now agree (503 before), and the 400-card Counter Trap mask has 234 agreeing runs. Caveat: the single-card probe never builds a chain a Counter Trap could answer, so these runs show that placing, setting and attempting to activate one matches the oracle, not that a counter-activation in a real chain does. That needs a two-card scenario (an opponent card that chains, a Counter Trap that answers), which does not exist yet. Card 29185231 stops loudly on an unported `Duel.SkipPhase`. The port is still unfinished.

## Slice 84: two-card chain scenarios, and `Duel.Destroy` to the banished zone

`real_cards_diff` takes `DIFF_OPP=<code>`: that card (with its script) is also Set face-down in the opponent's Spell/Trap Zone, so a chain started by the card under test can be answered. With Solemn Judgment (41420027) against the 400 Normal Spells (3 seeds): 880 runs agree and the rest stop on unported effects. This is the first scenario in which a Counter Trap is actually in a chain. It found one real gap: `destroy_cards` asserted on any destination other than the Graveyard, and the assert was swallowed as a Lua error (a panic inside a native function becomes the script error "panic in native function", which is what makes unported calls show up as log differences rather than crashes). `Duel.Destroy(card, reason, LOCATION_REMOVED)` (Nobleman of Extermination, 17449108) now sets the destination as upstream; the destroy processor already handled hand, deck and banished redirects. The port is still unfinished: only two opponent cards have been tried so far: Solemn Judgment (880 agreeing runs) and Solemn Warning (84749824: 876 agreeing runs, no divergence).

## Slice 85: wider two-card sweep

`DIFF_OPP` was run with eight more opponent cards (Mirror Force 44095762, Bottomless Trap Hole 29401950, Torrential Tribute 53582587, Raigeki Break 4178474, Mystical Space Typhoon 5318639, Magic Cylinder 62279055, Dimensional Prison 70342110, Ring of Destruction 83555666) against the first 150 Effect Monsters, Normal Spells and Normal Traps (2 seeds each; debug build). Every combination agreed apart from runs that stop on unported effect shapes (filtered from the table; the one distinct loud refusal was "effects that allow activating out of place are not ported yet", card 10045474). No divergence found. These opponent cards mostly never get to respond, because the probe's attacks and summons are limited, so this is weaker evidence than the Solemn runs. The port is still unfinished.

## Slice 86: the unmapped-function check can fail CI

`tools/check_upstream_coverage.py --ratchet` fails when a C++ function, processor unit or Lua native appears that no `/// Upstream:` tag names and that is not in `tools/uncovered_baseline.txt` (the 167 items accepted as backlog today), and when the baseline lists an item that has since been covered, so the backlog can only shrink. CI runs it. This is a ratchet, not the plan's "no unmapped function": the 167 uncovered items are still unported or untagged, and the next slices should drain the baseline. The port is still unfinished.

## Slice 87: the coverage tool reads doc lines that name a member

The coverage tool now also counts a doc line that names a C++ member in backticks (for example ``/// `card::add_counter`; ...``), not only lines starting `Upstream:`, and finds an `Upstream:` tag that follows other doc text. Covered items went from 897 to 932 of 1,064 and the ratchet baseline shrank to 132. This is looser bookkeeping, not new porting: a named member can still be partly ported (see the slice notes), and the tool cannot tell. Mapping a C++ item still does not mean it has been verified. The port is still unfinished.

## Slice 88: memory checking with Valgrind

An AddressSanitizer build is not possible here: the Nix `rustc` ships without the ASan runtime (`librustc-stable_rt.asan.a` is missing; the nightly route is not set up). As a substitute, the 88 `ocgcore` library tests (`cargo test -p ocgcore --lib`, debug build, `--test-threads=1`) ran under Valgrind 3.27 memcheck (`nix-shell -p valgrind`): all passed and memcheck reported no errors (exit code 0, no `==pid==` lines). That covers the bundled Lua C code and the Rust `unsafe` in the Lua bridge, for what those tests exercise. It does not cover the differential harness (it loads the C++ oracle), whole duels with card scripts, Miri's aliasing checks, or threads. The port is still unfinished.

## Slice 89: four more effect codes pass the gate

A histogram of the loud refusals over the eight 400-card masks (one seed) put these codes first: 250 `EFFECT_PRE_MONSTER` (Trap monsters, 24), 50 `EFFECT_DESTROY_REPLACE` (17), custom flag effects, 1002 `EVENT_FREE_CHAIN` as an effect code, 86 `EFFECT_CANNOT_ATTACK_ANNOUNCE`, 7 `EFFECT_CANNOT_TRIGGER`, 20 `EFFECT_CANNOT_SUMMON`, 85 `EFFECT_CANNOT_ATTACK`. The gate now accepts a card's field effect with `EFFECT_CANNOT_TRIGGER`, `EFFECT_CANNOT_SUMMON` or `EFFECT_CANNOT_ATTACK_ANNOUNCE` (their consumers already ran for global effects) and a single `EFFECT_CANNOT_ATTACK`. On the 250 official scripts that mention them (3 seeds): 548 runs agree, no divergence; the rest stop on other loud refusals (for example `Card.IsHasEffect` with a check player). Workspace tests and the Effect Monster mask are unchanged. The largest remaining refusals are Trap monsters and `EFFECT_DESTROY_REPLACE` forms. The port is still unfinished.

## Slice 90: destroy replacements on the card itself

A card's own `EFFECT_DESTROY_REPLACE` (type `EFFECT_TYPE_SINGLE | CONTINUOUS`, with `EFFECT_FLAG_SINGLE_RANGE`) now passes the gate; `destroy_replace_unit` and `operation_replace` were already ported and the gate's single-range rule was the only thing refusing it (the 0x809 shape: the type includes the actions and continuous bits, so the old `kind == EFFECT_TYPE_SINGLE` test never matched). On the 248 official scripts that mention it (3 seeds): 505 runs agree (367 before), none diverge; with Mirror Force or Dust Tornado Set on the opponent's side 506 and 508 agree. Equip (0x80c) and field (0x80a) forms are still refused. Caveat: the probe rarely drives a destruction that the replacement would catch, so the agreement mostly shows that these cards load, summon and idle identically, not that replacement outcomes are right. The port is still unfinished.

## Slice 91: destroy replacements from equips and targets

`card::filter_single_continuous_effect` is ported as `card_filter_single_continuous_effect` (own single effects, equip effects of the cards equipped to the target, target effects aimed at it, non-field Xyz-material effects, in effect-id order) and `DestroyReplace` uses it instead of the single list only. The equip form of `EFFECT_DESTROY_REPLACE` (type `0x80c`) now passes the gate: 535 of the 744 probe runs over the 248 official scripts agree (505 before), no divergence. The field form with a hand range (`0x80a`, card 24506253) is still refused, because hand-ranged field effects are not ported. The same caveat as slice 90 applies: the probe seldom makes a replacement fire. The port is still unfinished.

## Slice 92: script-defined marker effects

A plain single effect with a card-id-sized custom code (between 0x100000 and 0x10000000, no condition, no operation) passes the gate: nothing in the engine reads such a code, and `Card.IsHasEffect(code)` reaches it through the existing `card_is_affected_by_effect`. This is what `Auxiliary.DoubleSnareValidity` (code 3682106) registers. On the 103 official scripts that use it or code 51476410 (3 seeds): 220 runs agree, none diverge; the rest stop on other loud refusals. Code 946, the largest remaining single-effect refusal, is the Xyz procedure check (`chk1` in `proc_xyz.lua`): it needs the Xyz summon procedure, which is not ported. The port is still unfinished.

## Slice 93: README section for the Rust port

`README.md` now has a "Rust port (work in progress)" section: what is in `crates/`, `oracle/` and `tools/`, how to build the oracle and run the tests, the probe's environment variables, and a plain statement that the port is not finished and not a drop-in replacement. The final docs pass in the plan (rustdoc for the public API, a migration guide for hosts) is not done. The port is still unfinished.

## Slice 94: Duel.SkipPhase for main phases

`Duel.SkipPhase` now accepts PHASE_MAIN1 and PHASE_MAIN2 (EFFECT_SKIP_M1/M2); the processor already honoured those effects, only the Lua binding refused. Probe on five corpus scripts that call it: four agree, one (40785230) still refuses an unrelated effect (type 0x1a, code 1002). Whether the probe's random play actually reaches the skipped phase was not checked. The port is still unfinished.

## Slice 95: Pendulum Zone foundation (inert)

First step of the Pendulum Zone port: `Card.pzone` / `Previous.pzone` (upstream `current.pzone`/`previous.pzone`), a `pzone` argument on `field::add_card` (every caller passes `false`), `remove_card` and the draw path record it into `previous`, and `Card::is_location` understands `LOCATION_PZONE`. No card can be in the zone yet, so behaviour is unchanged (88 lib tests pass). Still to do for the zone: `get_pzone_index`, `get_field_card(LOCATION_PZONE)`, `is_location_useable` for pzone, activation from hand, scale getters, Pendulum Summon, queries/messages, and the `DUEL_PZONE` asserts in `api.rs`. The port is still unfinished.

## Slice 96: Pendulum Zone movement and activation paths (not yet oracle-verified)

Ported from upstream, building on slice 95: `field::get_pzone_index`/`is_location_useable(PZONE)` (`Field::pzone_index`, `pzone_useable`), `get_field_card(LOCATION_PZONE)`, `field::move_card(..., pzone)` and `add_card(..., pzone)` (via `place_card_z`), the `MoveToField` pzone branch (hint plus `SelectPlace` over the free Pendulum Zones), `Duel.MoveToField` to `LOCATION_PZONE`, `Duel.MoveSequence` inside/into the zone with the extra `MSG_MOVE`, `card::get_type` in the zone (`TYPE_PENDULUM|TYPE_SPELL`), `chain::set_triggering_state` reporting `LOCATION_PZONE`, the Pendulum branch of the activation check and of chain step 1 (activating from the hand moves into the zone). `DIFF_PZONE=1` makes the probe enable `DUEL_PZONE` in both cores.

What this does **not** have: oracle evidence. Every real Pendulum card registers `EFFECT_SPSUMMON_PROC_G` through `Pendulum.AddProcedure` (the Pendulum Summon procedure), which the gate still refuses, so the probe cannot reach the new code; the 300-card Effect Monster sweep with `DIFF_PZONE=1` shows 263 agree and the rest are the same refusals as before. Also unported: scale getters in the zone (`get_lscale/get_rscale` still return printed values; `chain::set_triggering_state` uses them), `Processors::PendulumSummon`/`SpSummonRuleGroup`, `SelectDisableField`/`SelectFieldZone` with `DUEL_PZONE` (still assert), `MSG_MOVE` for pzone-to-pzone swaps in `SwapSequence`, pzone checks in `is_player_can_*`/`filter_matching` location lists, previous-location queries. The port is still unfinished.

## Slice 97: effect-aware Pendulum scales

`card::get_lscale`/`get_rscale` are ported (`Duel::card_get_scale`, `temp_scale` guard): outside the Pendulum Zone the printed scale, inside it `EFFECT_UPDATE_*SCALE` / `EFFECT_CHANGE_*SCALE`. Used by `Card.GetLeftScale/GetRightScale`, queries (`QUERY_LSCALE/RSCALE`, which also report the zone's `TYPE_PENDULUM|TYPE_SPELL` type) and the triggering state of a chain link. The probe's Effect Monster sweep (300 cards, no zones) is unchanged. Zone behaviour still has no oracle evidence (see slice 96). The port is still unfinished.

## Slice 98: Pendulum Zone checked against the oracle (activation, scales, type, queries)

New scenario `pendulum_activation_moves_the_card_into_the_zone` (`effects_vs_oracle.rs`; a script marked `-- pendulum` stands in for a real Pendulum Effect Monster; `DUEL_PZONE` on): a Pendulum card is activated from the hand (free chain, `EFFECT_TYPE_ACTIVATE`, range hand), the `SelectPlace` prompt offers the free Pendulum Zones, the card lands in Spell zone 0 with `pzone` set, a ranged `EFFECT_UPDATE_LSCALE` (+3) applies, and an ignition effect with range `LOCATION_PZONE` is activated and logs location, sequence, type (`TYPE_PENDULUM|TYPE_SPELL`), both scales, `IsLocation(LOCATION_PZONE)` and `Duel.GetFieldCard(tp, LOCATION_PZONE, n)`. Frames, logs and the full location queries at every prompt agree with the C++ oracle.

Gate additions to reach it: an `EFFECT_TYPE_ACTIVATE` effect whose handler is a Pendulum monster, and the four scale effects (`EFFECT_UPDATE/CHANGE_L/RSCALE`) as single effects. `Duel.SelectDisableField` / `SelectFieldZone` no longer assert on `DUEL_PZONE` (their logic already followed upstream's `get_pzone_zones_flag`; not separately oracle-tested with the flag on). Real Pendulum cards are still refused because `Pendulum.AddProcedure` registers `EFFECT_SPSUMMON_PROC_G` (the Pendulum Summon, not ported), so the card probe does not reach the zone yet. The port is still unfinished.

## Slice 99: Pendulum Zone in card listings; real Pendulum cards reach the oracle

`field::filter_field_card` and `filter_matching_card` (the iteration behind `Duel.GetFieldGroup`, `GetMatchingGroup`, `IsExistingTarget`, `SelectTarget`, ...) now include `LOCATION_PZONE` (only cards with the zone flag; the matching form also skips `STATUS_ACTIVATE_DISABLED`). The scale effects were added to the gate's `single_range_ok` list as well, which let real Pendulum scripts through (their ranged `EFFECT_UPDATE_LSCALE` with a function value).

Probe evidence with `DIFF_PZONE=1` (the real Pendulum Summon is also in play, since `Pendulum.AddProcedure` registers `EFFECT_SPSUMMON_PROC_G`, which the port already had): Pendulum Normal monsters (mask 16777233) 105 agree, 0 differ; Pendulum Effect Monsters (mask 16777249) 690 agree, 0 differ, with three seeds and up to 1500 cards; the wider monster+Pendulum mask (16777217, 3000 cards) 2,670 agree and the only differences are the known `SetUniqueOnField` / `c425934` log rows. Two Dracoslayer-style cards that diverged before this slice (an ignition effect in the zone that targets `LOCATION_PZONE`) now agree. What the probe does not show is how often its random play actually performs a Pendulum Summon; no dedicated Pendulum Summon scenario exists yet. The port is still unfinished.

## Slice 100: Xyz check effect (code 946) and `Card.IsHasEffect` with a check player

`proc_xyz.lua` registers a plain single effect with code 946 (condition, target and operation, `EFFECT_FLAG_SET_AVAILABLE`) that is only ever used as the label object of the real `EFFECT_SPSUMMON_PROC`; the gate now admits it (`xyz_check`), which was the largest loud refusal in the Xyz sweeps. `Card:IsHasEffect(code, check_player)` now filters by `effect_check_count_limit(check_player)` as upstream (`proc_xyz.lua` uses it for `EFFECT_DOUBLE_XYZ_MATERIAL`).

Probe: Xyz monsters (mask 0x800001) 4 agree, 0 refused; Xyz Effect Monsters (mask 0x800021) 541 agree on one seed over up to 3,000 cards, 1082 on two seeds; the rest is a long tail of single refusals (codes 242, 191, 63, 74, 83 and others) plus four `SetUniqueOnField` / `c425934` known log rows. Only a handful of Xyz cards reach the probe at all (the probe does not drive the Extra Deck deliberately), so this is not yet evidence that Xyz Summons themselves are exercised; no dedicated Xyz Summon scenario exists. The port is still unfinished.

## Slice 101: a complete Xyz Summon agrees with the oracle; `reason_player` as a plain byte; messages queued before `process`

- New scenario `xyz_summon_from_the_extra_deck_with_two_level_4_materials` (`effects_vs_oracle.rs`): a real Xyz monster (`Xyz.AddProcedure(c,nil,4,2)`, real `proc_xyz.lua`/`utility.lua`) is Special Summoned from the Extra Deck with two Level 4 fillers as materials: the idle prompt, the two `SelectUnselectCard` prompts, the move, the zone and position prompts, `MSG_SPSUMMONING`/`SPSUMMONED`, the chain windows and every field query at each prompt agree with the C++ oracle frame by frame.
- It found a real gap: `proc_workaround.lua` calls `Card:SetReasonPlayer(rp)` with `PLAYER_NONE`, which the port refused (`Card.reason_player` was `Option<Player>`, so `PLAYER_NONE`/`PLAYER_ALL` and the fresh-card value 0 were conflated). `Card.reason_player` is now the upstream `uint8_t` (fresh card 0; every reader and writer in `processor/*` and the script getter updated; `SetReasonPlayer` accepts 0..=3 as upstream and ignores larger values).
- The widened probe found a long-standing bug: `process` cleared the whole output buffer, dropping messages queued before the first call (the `MSG_CARD_HINT`s a card's `EFFECT_FLAG_CLIENT_HINT` registration emits during `new_card`). Upstream clears only the already-generated `buff` (`OCG_DuelProcess`), so pending messages survive; `Duel::out_generated` models that. Card 76375976 (Mystic Mine) now agrees; it diverged on all three seeds before.
- Regression check: the eight-mask sweep after the `reason_player` change showed no new differences (only the known pointer-order and `c425934`/`SetUniqueOnField`/`oldf` log classes).

Not done: only one Xyz material shape is scenario-tested (no Synchro/Link/Fusion scenario, no Xyz material detach). The port is still unfinished.

## Slice 102: Link and Synchro Summons agree with the oracle

Two more whole-procedure scenarios in `effects_vs_oracle.rs`, built like the Xyz one (real scripts, real `utility.lua`, Extra Deck source, `SelectUnselectCard` for the materials, zone and position prompts, `MSG_SPSUMMONING`/`SPSUMMONED`, chain windows, queries at every prompt): `link_summon_from_the_extra_deck_with_two_materials` (Reprodocus, Link-2) and `synchro_summon_from_the_extra_deck_with_a_tuner` (a Level 5 Synchro with a Level 1 Tuner and a Level 4 filler). Both agree frame by frame with no code changes needed. Still without a scenario: Fusion/Ritual Summons by spell, Xyz material detach, Pendulum Summon by prompt (only the real-card probe reaches it), alternative procedures. The port is still unfinished.

## Slice 103: Fusion Summon by Polymerization agrees with the oracle

`fusion_summon_by_polymerization_with_two_hand_materials`: Polymerization (real script) activated from the hand, the Fusion monster chosen (`SelectCard`), both hand materials picked one at a time (`SelectUnselectCard`), the zone and position prompts, `MSG_SPSUMMONING`/`SPSUMMONED`, the material move to the Graveyard and the chain windows agree frame by frame with the oracle, no code changes needed. The scenario runner gained a `-- keep scripts: <codes>` marker that leaves only those real card scripts visible (the default hides every card script, and showing all of them pulls in fillers such as c425934 that the gate refuses). Not covered: Ritual Summon, Xyz material detach, Fusion with field materials or substitutes. The port is still unfinished.

## Slice 104: `EFFECT_SUMMON_COST` admitted; unported redirects now refuse loudly

- The gate's `flipsummon_cost` shape also admits `EFFECT_SUMMON_COST` (the processor already runs summon costs through `summon_cost_effects`/`check_cost_condition`). Probing the 60 corpus scripts that mention it: 24 agree; the rest are refusals for other unported shapes (codes 131, 36, 90, 91, 103).
- Found a silent divergence: Fantastic Striborg (79176962) registers `EFFECT_LEAVE_FIELD_REDIRECT` on its tributes from a material check, i.e. *while a duel is running*, so the start-of-`process` gate never sees it and the tribute went to the Graveyard instead of the hand. Redirect handling (`card::leave_field_redirect` / `destination_redirect`, `SendTo` step 3) is still not ported, so `send_to_unit` step 3 now asserts that no target has a leave-field, to-hand, to-deck, to-grave or banish redirect effect. 79176962 now panics instead of disagreeing.
- Regression check: workspace tests pass; the eight-mask sweep shows only the known pointer-order and `c425934`/`SetUniqueOnField`/`oldf` log classes (agree counts 816–1170 per mask).

Not done: redirect effects themselves (the next slice that unblocks 79176962-style cards), plus the backlog above. The port is still unfinished.

## Slice 105: `EFFECT_LEAVE_FIELD_REDIRECT` and the send-step redirects

- Ported `card::leave_field_redirect` and `card::destination_redirect` (`card_leave_field_redirect`, `card_destination_redirect` in `processor/cards.rs`) and `SendTo` step 3 (leave-field redirect first, banish forcing face-up, then the destination redirect, `REASON_REDIRECT`, deck sequence from the high half). Replaces the slice-104 assertion. `Card:GetLeaveFieldDest` returns the real value instead of refusing.
- The gate admits a single `EFFECT_LEAVE_FIELD_REDIRECT` effect. The `EFFECT_TO_*_REDIRECT` / `EFFECT_REMOVE_REDIRECT` codes stay refused at the gate (the deck-discard unit does not read them yet); the destination-redirect function is in place for when they are admitted.
- Oracle probe over the 277 corpus scripts mentioning `EFFECT_LEAVE_FIELD_REDIRECT`: 746 agree, no divergence (the rest are refusals for other shapes). 79176962 (Fantastic Striborg) now agrees. Eight-mask sweep: only the known 9267769 pointer-order case differs.

Not done: the other redirect effect codes at the gate, a dedicated scenario for a redirect, plus the earlier backlog. The port is still unfinished.

## Slice 106: conditional monster-property effects admitted

- The gate's `monster_props` shape (`EFFECT_CHANGE_LEVEL`, attribute/race/code/base-stat effects) no longer requires an empty condition on a single effect: `card_props` reads them through `card_filter_effect`, which already evaluates the condition like the stat effects do. This lifts the code-131 refusals (for example 13073850).
- Eight-mask sweep: agree counts equal or higher (mask 33: 1059 → 1064); only the known pointer-order (9267769, 25700114, 21501961) and `c425934`/`oldf` log classes differ.

Not done: the rest of the refusal backlog (codes 36, 90, 103, 150, 242, 243 and others), Trap monsters, redirect codes 61–64 at the gate. The port is still unfinished.

## Slice 107: function-valued monster-property effects admitted

- `monster_props` also admits a value function (`EFFECT_FLAG_FUNC_VALUE`): every consumer in `card_props` reads the value through `effect_get_value`, which already calls the function. Lifts the code-103 refusals (`EFFECT_SET_BASE_ATTACK` with a function, e.g. 6924874).
- Eight-mask sweep: agree counts equal or higher (mask 33: 1064 → 1067, 262146: 745 → 754); only known classes differ (9267769, 25700114 pointer-order, `c425934`/`oldf` logs).

Not done: the rest of the refusal backlog (36, 90, 150, 242, 243, ...), Trap monsters. The port is still unfinished.

## Slice 108: `EFFECT_ACTIVATE_COST` and field custom-code markers

- Chain step 1 (`AddChain`) now runs the player-level `EFFECT_ACTIVATE_COST` effects' operations (target check with the three upstream parameters, `ExecuteOperation` with the event and the pushed `(effect, triggering effect, player)`), replacing the assertion. The activation check (`effect_is_action_check`) was already ported. The gate admits `EFFECT_ACTIVATE_COST` as a field aura.
- The gate's `custom_marker` shape also admits a Field effect with a script-defined code and no operation (read only by `Duel.IsPlayerAffectedByEffect` / `Card.IsHasEffect`, which resolve auras through `filter_effect`).
- Probe over the 8 corpus scripts naming `EFFECT_ACTIVATE_COST`: 15 agree, 3 refuse on other shapes (codes 311, 55, 91 field). Eight-mask sweep: agree counts equal or higher (33: 1067→1073, 131074: 1036→1057, 524290: 821→854); only known classes differ.

Not done: multiple simultaneous activate-cost operations share one parameter list (upstream behaves the same way, untested), the remaining refusals (36, 150, 242, 243, ...), Trap monsters. The port is still unfinished.

## Slice 109: ranged and field level-override effects admitted

- `level_effect` (`EFFECT_SYNCHRO_LEVEL`, `EFFECT_RITUAL_LEVEL`, `EFFECT_XYZ_LEVEL`, `EFFECT_GEMINI_STATUS`) is now allowed with `EFFECT_FLAG_SINGLE_RANGE` and as a Field effect (the readers resolve auras through `card_filter_effect`).
- Probe over the 25 corpus scripts naming those codes: 52 → 64 agree, remaining refusals are code 236 and a few 242 shapes. Eight-mask sweep: only the known classes differ (33: 1073 → 1076).

Not done: codes 236, 36, 150, 243, 311, 55, Trap monsters. The port is still unfinished.

## Slice 110: field `EFFECT_CANNOT_BE_*_MATERIAL` admitted

- `material_marker` now also admits a Field effect for the `EFFECT_CANNOT_BE_{FUSION,SYNCHRO,XYZ,LINK}_MATERIAL` / `EFFECT_CANNOT_BE_MATERIAL` codes (not `EFFECT_MATERIAL_CHECK`); `card_can_be_material` reads them through `card_filter_effect`, which resolves auras. Lifts the code-236 refusals.
- Probe over the 198 corpus scripts naming these codes: 547 agree, no divergence. Eight-mask sweep: only the known pointer-order classes (9267769, 25700114, 21501961, which vary run to run) differ; agree counts equal or higher (131076: 1009 → 1012).

Not done: codes 36, 150, 243, 311, 55, 27, 63, 82, 73, 74 and others, Trap monsters. The port is still unfinished.

## Slice 111: field timing markers and direct-attack auras admitted

- `timing_marker` (`EFFECT_TRAP_ACT_IN_HAND`, `EFFECT_QP_ACT_IN_NTPHAND`, the set-turn pair, `EFFECT_BECOME_QUICK`) is now also admitted as a Field effect (not `EFFECT_REMAIN_FIELD`), and `EFFECT_DIRECT_ATTACK` / `EFFECT_CANNOT_DIRECT_ATTACK` as Field auras; their readers go through `card_filter_effect` / `card_is_affected_by_effect`, which resolve auras.
- Probe over the 395 corpus scripts naming those codes: 1042 agree, only the known `c425934` log class differs. Eight-mask sweep: agree counts equal or higher (33: 1076 → 1079, 524290: 854 → 866); only known classes differ.

Not done: damage-changing effects (code 82), codes 96, 250, 313, 36, 150, 243, Trap monsters. The port is still unfinished.

## Slice 112: damage- and recover-modifying player effects

- `lp_change` (`Duel.Damage` / `Duel.Recover`) now follows upstream `Processors::Damage` / `Recover`: `EFFECT_REVERSE_DAMAGE` / `EFFECT_REVERSE_RECOVER` start the opposite change (`REASON_RDAMAGE` / `REASON_RRECOVER`, jumping to the return-0 step), `EFFECT_REFLECT_DAMAGE` flips the target (the unit keeps an `is_reflected` flag; the event, message and LP change hit the other player), `EFFECT_CHANGE_DAMAGE` folds the amount and returns early on 0. The final return value is the amount, or 0 when reversed or reflected, as upstream.
- The four codes are admitted at the gate as field auras. Battle damage (`damage_unit`) is a separate effect-free unit that lacks upstream's reason card, so it asserts that none of these effects applies to the damaged player instead of silently ignoring them.
- New scenario `damage_modifying_player_effects_agree_with_the_oracle` (reflect, halve, reverse a recover; matches the oracle). Probe over the 111 corpus scripts naming these codes: 238 agree, 11 battle-damage refusals, no divergence. Eight-mask sweep: only known classes differ, plus two loud battle-damage refusals (4848423).

Not done: battle damage through those effects (needs `reason_card` in the Damage unit), `EFFECT_CANNOT_LOSE_LP`, codes 96, 250, 313, 36, 150, 243, Trap monsters. The port is still unfinished.

## Slice 113: `EFFECT_CANNOT_LOSE_LP` and `EFFECT_MATCH_KILL`

- Damage (both `lp_change` and the battle `damage_unit`) clamps negative LP to 0 for a player with `EFFECT_CANNOT_LOSE_LP`, as `Processors::Damage` step 1 does; `MSG_MATCH_KILL` is emitted for a lethal direct battle damage from a card with `EFFECT_MATCH_KILL` (and no `CANNOT_LOSE_LP`). Replaces two assertions. The win check already read `EFFECT_CANNOT_LOSE_LP`. Both codes are admitted at the gate (`CANNOT_LOSE_LP` as a player aura, `MATCH_KILL` as a battle single effect).
- New scenario `cannot_lose_lp_clamps_damage_and_blocks_the_win` matches the oracle. Eight-mask sweep: only the known classes and the 4848423 battle-damage refusal differ.

Not done: `MSG_MATCH_KILL` has no dedicated oracle scenario (no corpus card exercises it in the probe), battle damage through reverse/reflect/change effects, codes 96, 250, 313, 36, 150, 243, Trap monsters. The port is still unfinished.

## Slice 114: battle damage runs through the effect-aware damage unit

- The effect-free `damage_unit` is gone: battle damage is now `Unit::LpChange` with `REASON_BATTLE` and the attacker as `reason_card` (new field), so the reverse/reflect/change-damage effects see the card (`OptCard` parameter) as upstream's `Processors::Damage` does. Step 1 raises `EVENT_DAMAGE` with the card, emits `MSG_MATCH_KILL` for a card with `EFFECT_MATCH_KILL`, raises the single and group `EVENT_BATTLE_DAMAGE`, then clamps for `EFFECT_CANNOT_LOSE_LP`. The slice-112 battle-damage assertion is removed.
- Probe over the 111 corpus scripts naming the damage-modifying codes: the battle-damage refusals are gone (the rest are other shapes). Eight-mask sweep: only the known pointer-order class differs; 4848423 now agrees (mask 33: 1080 → 1082). Workspace tests pass.

Not done: the damage-change branch of battle step 27 (`damage_change_effect`), codes 96, 250, 313, 36, 150, 243, Trap monsters. The port is still unfinished.

## Slice 115: script-only effect codes admitted

- Found by scanning `oracle/*.cpp` for every `EFFECT_*` constant it never reads: 17 codes (`EFFECT_NO_EFFECT_DAMAGE`, `EFFECT_HAND_SYNCHRO`, `EFFECT_SYNCHRO_MATERIAL_CUSTOM`, `EFFECT_MUST_BE_*MATERIAL`, `EFFECT_SPIRIT_*`, `EFFECT_NECRO_VALLEY*`, `EFFECT_IRON_WALL`, ...) are read only by Lua scripts. The gate admits them (`SCRIPT_ONLY_CODES`) as Single or Field effects, with any condition/operation/value function, including as global effects: registering one changes nothing in the engine.
- Probe over the 103 corpus scripts naming them: 237 → 284 agree, no divergence. Eight-mask sweep: only known pointer-order classes differ (33: 1082 → 1085, 524290: 869 → 878). Workspace tests pass.

Not done: codes 36, 150, 243 (core-read), 1113-style event codes and the rest of the refusal backlog, Trap monsters. The port is still unfinished.

## Slice 116: Trap Monsters and the disabled-zone refresh

- `MoveToField` step 2, for a card that arrives in the Monster Zone: `EFFECT_MUST_USE_MZONE` effects whose forced zones contain the sequence spend a use (`must_use_mzone_spend`), and an `EFFECT_PRE_MONSTER` card becomes a monster for good (`pre_monster_to_monster`: an `EFFECT_CHANGE_TYPE`; a Trap Monster also gets the `EFFECT_USE_EXTRA_SZONE` effect that reserves the Spell/Trap Zone of its old sequence). The gate no longer refuses `EFFECT_PRE_MONSTER` on Traps and admits `EFFECT_DISABLE_FIELD` / `EFFECT_USE_EXTRA_MZONE` / `EFFECT_USE_EXTRA_SZONE` as auras.
- New `refresh_location_info(instant)` (upstream `refresh_location_info_instant` and the effect-only part of `Processors::RefreshLoc`): rebuilds both players' `disabled_location` from those effects and emits `MSG_FIELD_DISABLED` on a change. It runs in `Adjust` after the disable check and before `Equip` step 0, `ChangePos` and the Trap Monster return. Shapes that need a zone prompt (a disable-field effect with an operation, repeat or no value, or an extra-zone effect naming fewer zones than it asks for) assert.
- `ChangePos` now implements the face-down Trap Monster path: steps 1–3 check the Spell/Trap Zone space (the prompt for more Trap Monsters than zones asserts), step 4 returns the card to its Spell/Trap Zone with `MoveToField ret = 2` and raises `EVENT_SSET`; the ones that do not fit go to the Graveyard. The old assertion tested the printed type and never fired.
- Oracle probe over the 76 `AddMonsterAttribute` corpus scripts: 122 → 201 agree, no divergence (Metamorphortress 43959432 and Cyber Shadow Gardna 90440725 exercise the summon, equip and turn-set paths). Mask 131076 (Continuous Traps): 1024 → 1074 agree; the code-250 refusals are gone from the sweep. Workspace tests pass.

Not done: `EFFECT_DISABLE_TRAPMONSTER` (`Adjust` step 3 / `TrapMonsterAdjust`), trap monsters in control changes (still assert), `ReturnToField` and `DUEL_TRAP_MONSTERS_NOT_USE_ZONE` scenarios, `EFFECT_DISABLE_FIELD` zone prompts, `RefreshLoc`'s 3-column `used_location` step. The port is still unfinished.

## Slice 117: client-hint globals and direct-attack / pierce auras

- `aux.RegisterClientHint` registers a typeless (`type 0`, `code 0`) global effect with `EFFECT_FLAG_PLAYER_TARGET | EFFECT_FLAG_CLIENT_HINT`; the `MSG_PLAYER_HINT` pair of `add_effect` / `remove_effect` was already ported, so the gate now admits it (`global_hint`). `EFFECT_DIRECT_ATTACK`, `EFFECT_CANNOT_DIRECT_ATTACK` and `EFFECT_PIERCE` are admitted as global auras too.
- Probe over the seven cards that hit these (255998, 17418744, 14507213, 1372887, 38576155, 18482473, 2618725): 16 agree. Eight-mask sweep: agree counts up (33: 1085 → 1089, 2: 1170 → 1178); the one new difference (26434972, `MSG_CARD_HINT` order) is the known pointer-order class and agrees when run alone. Workspace tests pass.

Not done: the rest of the refusal backlog (1002/1113/1121/1040 event codes, 63, 23, 191, 183, 232 ...), codes 36, 150, 243. The port is still unfinished.

## Slice 118 — transient ACTIVATE bit on Continuous Trap quick effects
AddChain step 5 (a Continuous Trap's own quick/trigger effect replacing the activation) ORs `EFFECT_TYPE_ACTIVATE` into the effect's type until chain-solved step 10 clears it, exactly as upstream. The gate saw type 0x11a mid-chain and refused. `effect_is_supported` now judges IGNITION/QUICK/TRIGGER effects without that transient bit. The `process()` refusal message also prints flag/range/reset. Port is still unfinished (see the unported list above).

## Slice 119 — EFFECT_BATTLE_DESTROY_REDIRECT as a field aura
The battle-destroy redirect (code 204) was already ported for single effects; the gate now also admits it as a FIELD aura (12385638 agrees). Eight-mask sweep: only the known non-reproducible classes differ. Port still unfinished.

## Slice 120 — battle-target restriction auras as global effects
`EFFECT_CANNOT_SELECT_BATTLE_TARGET` / `EFFECT_CANNOT_BE_BATTLE_TARGET` added to `AURA_CODES` (global FIELD effects such as Duel.RegisterEffect in 4810585); consumers (`card_is_affected_by_effect_for`) were already ported. Port still unfinished.

## Slice 121 — EVENT_DESTROY and EVENT_PAY_LPCOST continuous/trigger effects
Both events are raised by ported sites (destroy.rs, `pay_lpcost`); the gate admits continuous field effects on them (`CONTINUOUS_EVENTS`), `EVENT_DESTROY` as a single trigger, and `EVENT_PAY_LPCOST` as a field trigger. 11501629 and 14318794 agree. Sweep: masks 65538/131074/131076/524290 gained 7/3/7/3 agreeing cards; the only new difference is 26434972 (known MSG_CARD_HINT pointer-order case). Port still unfinished.

## Slice 122 — single-range battle-damage effects
`battle_damage_effect` (e.g. `EFFECT_AVOID_BATTLE_DAMAGE` with `EFFECT_FLAG_SINGLE_RANGE`) now passes the single-range check; 6616912 agrees. `EFFECT_ADD_CODE` with a material-name operation (875572) is still refused (script/card.rs:1932). Port still unfinished.

## Slice 123 — field-level battle restriction auras
FIELD-kind `EFFECT_MUST_ATTACK`, `MUST_ATTACK_MONSTER`, `ONLY_ATTACK_MONSTER`, `EXTRA_ATTACK(_MONSTER)`, `ONLY_BE_ATTACKED`, `IGNORE_BATTLE_TARGET`, `FIRST_ATTACK` admitted (their consumers use the generic affected-by lookup). 8445808, 10497636, 1516510, 15419596 agree. Sweep gains: mask 33 +12, 4 +3, 131074 +3, 131076 +6, 524290 +6; only the known 9267769 differs. Port still unfinished.

## Slice 124 — field-level EFFECT_SELF_DESTROY / SELF_TOGRAVE
Admitted as FIELD auras (consumers use the generic affected-by lookup); 1953925 agrees. Sweep: mask 33 +3, 262146 +3, no new differences. Port still unfinished.

## Slice 125 — events 1024, 1025, 1028, 1040, 1108, 1113, 1121 admitted
- Raise-site audit against `oracle/*.cpp`: `EVENT_PREDRAW` (processor.cpp:3367), `EVENT_EQUIP` (operations.cpp:1752, libduel.cpp:1236), `EVENT_CHAIN_NEGATED` (4135), `EVENT_CHAIN_DISABLED` (4179), `EVENT_BECOME_TARGET` (3836/3839), `EVENT_BE_MATERIAL` (operations.cpp 2313, 3235, 3741) and `EVENT_CHAINING` (3895) were all ported already; they were only missing from the gate lists. `EVENT_ADJUST` was the one missing raise site: `Adjust` step 15 (after the attack-cancel step, before the re-adjust restart) now raises it with `PLAYER_NONE` and runs `process_instant_event`. Listeners for it never queue triggers (upstream skips `EVENT_ADJUST` after the continuous pass).
- The seven events are in `CONTINUOUS_EVENTS` and `SINGLE_TRIGGER_EVENTS` (`EVENT_CHAINING` was already in both). `EFFECT_FLAG_EVENT_PLAYER` is now admitted for `EVENT_BE_MATERIAL` effects (every consumer of the flag was already ported; the real corpus uses it for the Xyz-material grant effects). It stays refused for other codes.
- Probe over about 230 corpus cards naming these events: no new divergence caused by them. Remaining refusals in the probe are other shapes (deck-range triggers, codes 427, 263, 271, 332, 63, 1002, 1001). 33656832 diverges at call 71: its single `EVENT_BATTLE_DESTROYED` trigger is offered to a different player than the oracle does (the card goes to the Extra Deck), unrelated to the new events and not investigated further.

## Slice 126: Trap Monster paths, `RefreshLoc` zone prompts and `TrapMonsterAdjust`

- `EFFECT_DISABLE_TRAPMONSTER` and `Processors::TrapMonsterAdjust` are ported. `Adjust` is renumbered to upstream's order: step 1 (win check, disable check, `RefreshLoc`), step 2 (collects the Trap Monsters in the Monster Zone under `EFFECT_DISABLE_TRAPMONSTER` into `core.trap_monster_adjust_set`, sets `re_adjust`, emplaces `TrapMonsterAdjust`), step 3 control, then self destroy, equip, position. `TrapMonsterAdjust` is a unit with `to_grave` / `oppo_selection`: with `DUEL_TRAP_MONSTERS_NOT_USE_ZONE` it counts free Spell/Trap Zones per player (turn player first), asks which monsters stay (`SelectCard`, hint 502) when there are too few, sends the others to the Graveyard, and returns the rest with `MoveToField ret = 2`. The gate admits the code as a single effect, a card field aura and a global aura.
- `Processors::RefreshLoc` is now a real unit (`Unit::RefreshLoc`, `zones::refresh_loc_unit`) instead of the effect-only refresh that asserted. It asks for the zones of an `EFFECT_DISABLE_FIELD` with an operation (`ExecuteOperation`, the mask is the operation's return value), with no value or `EFFECT_FLAG_REPEAT` (default `0x80`), and of `EFFECT_USE_EXTRA_MZONE` / `EFFECT_USE_EXTRA_SZONE` effects that name fewer zones than they reserve (`SelectDisField`), and stores the choice in the effect's `value`. Step 0 also ORs `0x1111` into both players' `used_location` under `DUEL_3_COLUMNS_FIELD` (the 3-column step). `refresh_location_info_instant` keeps the no-prompt form used by the move, equip and position code.
- `card_reset` (`RESET_EVENT`) now forgets the chosen zones as upstream's `card::reset` does: `EFFECT_DISABLE_FIELD` values go to 0 and `EFFECT_USE_EXTRA_MZONE` / `EFFECT_USE_EXTRA_SZONE` values are masked to their count on leave / to-field / turn-set / control. A Trap Monster whose control changes therefore asks for its Spell/Trap Zone again.
- Control changes: `card_is_control_can_be_changed` and `GetControl` step 0 refuse a Trap Monster when the new controller has no free Spell/Trap Zone (unless `DUEL_TRAP_MONSTERS_NOT_USE_ZONE`); `SwapControl` has no Trap Monster handling upstream, so its assertion for Trap Monsters is gone (the `unique_code` assertion stays).
- `ChangePos` steps 1-3 are ported with their `oppo_selection` loop, including the `SelectCard` prompt for more face-down Trap Monsters than free zones (a unit field `oppo_selection`; the old assertion is gone).
- Queries: a card that is a monster only through a type effect (a Trap Monster) reports the monster level (at least 1), as `card::get_level` does; `query_stats` took the printed level before.
- Scenarios in `effects_vs_oracle.rs` (all agree with the oracle): disable-trapmonster back to the zone (own, opponent's, `NOT_USE_ZONE` with the zone prompt, full zones to the Graveyard, too few zones with the choice prompt), Trap Monster control change (free and full Spell/Trap Zones) and swap, `ChangePos` to face-down with the choice prompt, `EFFECT_DISABLE_FIELD` with an operation and with no value, extra monster / Spell/Trap zone prompts, and the 3-column `used_location`. Probe over the 126 corpus scripts naming `EFFECT_DISABLE_TRAPMONSTER` or `AddMonsterAttribute(.. TYPE_TRAP)`: 323 agree, no divergence (the remaining four are unrelated refusals and one battle prompt).

Not done: `ReturnToField` of a Trap Monster, `EFFECT_REMOVE_BRAINWASHING` and `unique_code` cards in swaps, the `SelectDisField` simple-AI path, the SelectPlace validation of `DUEL_SIMPLE_AI` players. The port is still unfinished.

## Slice 127 — single-effect shapes the gate refused (MONSTER_SSET, tributes, redirect callback, ...)

Each shape was ported from its upstream consumers, then admitted in `effect_is_supported`, and verified against the oracle with `real_cards_diff`.

- `EFFECT_MONSTER_SSET` (18): `spell_set`, `spell_set_group`, `is_setable_szone` (processor and `Card.IsSSetable`) accept a monster that has the effect, and step 2/4 add the `EFFECT_CHANGE_TYPE` it grants (`add_monster_sset_type`); the gate admits the marker and that exact type effect. 19 cards agree (`EFFECT_SSET_COST` still asserts).
- `EFFECT_DOUBLE_TRIBUTE` / `EFFECT_TRIPLE_TRIBUTE` (150/156), single, equip and field forms: cards carry `release_param` (`set_summon_release_param`, as `get_summon_release_list`). `check_tribute`, `SelectTribute`/`SelectTributeP` (weighted totals, per-card byte in `MSG_SELECT_TRIBUTE`, response check `sum >= min`), `Duel.GetTributeCount` and `Duel.CheckTribute` use the weights. The stock cards barely reach a tribute prompt, so the harness gained `DIFF_SCRIPT_FILE=<lua>` (replaces the card's script): a hand level 5/7 monster with a field-wide double or triple tribute aura agrees over 20 seeds.
- `EFFECT_TO_GRAVE_REDIRECT_CB` (313): `SendTo` step 3 records the check bit (`SendToParam::check_cb`), step 5 finds the effect and asks `SelectEffectYesNo` (description 97) when a Spell/Trap Zone is free, steps 7 and 8 select the zone, move the card face-up into the Spell/Trap Zone and run the redirect operation. The Yes path is exercised and agrees (17601919, 32710364, 68215963).
- `EFFECT_FUSION_SUBSTITUTE` (234) and `EFFECT_EXTRA_RITUAL_MATERIAL` (243), single and field: the consumers (`Card.CheckFusionSubstitute`, `ritual_material_cards`, `card_can_be_material`) were already ported; admitted.
- `EFFECT_CHANGE_ENVIRONMENT` (290): `Duel.GetEnvironment` and `Duel.IsEnvironment` now use the last available effect (by effect id) instead of refusing.

Still refused:
- `EFFECT_SET_PROC` (36): needs the whole set-procedure machinery (`filter_set_procedure`, `check_set_procedure`, `is_setable_mzone` with procedures, the procedure steps of `MonsterSet`, `EFFECT_MSET_COST`, `EFFECT_LIMIT_SET_PROC`); the Rust `monster_set` is the effect-free ordinary Set only.
- `EFFECT_SET_POSITION` (140) as an `EFFECT_TYPE_XMATERIAL | FIELD` effect (5205146): the Xyz-material effect mechanism is not ported (`xyz material effects are not ported yet`). The single and field shapes were already admitted.
- Unrelated refusals seen in the probes: code 334 (81481818), code 23 (43577607, 97574404), code 32 (80230510), a custom-code field effect (34267821).

The port is still unfinished.

## Slice 128 — summon-procedure differential scenarios (Ritual, Xyz, Fusion, Pendulum)
- New `crates/ocg-harness/tests/summons_vs_oracle.rs` (shared harness extracted to `tests/common/mod.rs`, reused by `effects_vs_oracle.rs`): Ritual Summon with a field material (Black Illusion Ritual), Ritual Summon with an extra material from the Deck (Advanced Ritual Art `extrafil`/`extraop`), Fusion Summon with field materials (Polymerization), Xyz Summon followed by a detach-as-cost ignition (King of the Feral Imps), and a Pendulum Summon (scales set by Pendulum Activation, one scale destroyed to put a Pendulum face-up in the Extra Deck, then a hand + Extra Deck summon). All five agree byte for byte with the oracle.
- Fix: `effect_is_supported` now admits the activation of a Ritual Spell (`TYPE_SPELL | TYPE_RITUAL`) like the other Spell types; the process gate refused code 1002 on Black Illusion Ritual.
- Not covered: a Ritual Summon that uses Xyz overlay units as material; face-up Pendulums cannot be pre-placed in the Extra Deck or Pendulum Zone by `OCG_DuelNewCard` (upstream adds them with `pzone = false`), so the scenario builds that state in play. Port still unfinished.

## Verification pass: Valgrind, Miri, effect-heavy benchmarks (no core changes)
Full write-up and exact commands: `docs/VERIFICATION.md`.
- Valgrind memcheck (release binaries, leak check on): `ocgcore` unit tests (88), `oracle_smoke`, `script_vs_oracle`, `oracle_duel`, `response_fuzz`, `lua_constants`, `opening_vs_oracle`, all 282 `effects_vs_oracle` scenarios, and the differential probe (`DIFF_ALL=2/4/33`, 60 cards x 2 seeds each) are clean: 0 memory errors. The only definite leaks (49 records, 32.7 kB) are the tests' own `Box::leak` calls in `effects_vs_oracle.rs`; there is no `ocgcore`/Lua/oracle frame in any of them. One 48-byte "possibly lost" block (libtest thread handle) appears everywhere.
- Miri (nightly via `nix-shell -p rustup`): 22 pure-Rust `ocgcore` unit tests pass (`card::`, `field::`, `message::`, `rng::`, `types::`, `wire::`). **Not run under Miri:** the other 66 unit tests and all harness tests (they need Lua/C FFI, the oracle, SQLite). The `script::lua` unsafe layer is therefore covered by Valgrind only, not by an aliasing checker. No ASan or Clippy available.
- Found and fixed a repo defect: `crates/ocg-harness/src/bin/*.rs` were never tracked (`.gitignore` had a bare `bin/`), so the harness tests did not build from a clean checkout (`CARGO_BIN_EXE_oracle_run`). Files added, `.gitignore` exception added.
- New ignored benchmark `crates/ocg-harness/tests/bench_effects.rs`: same scripted effect-heavy duels (identical transcripts in both cores, 400/400) timed separately. Rust is 1.12-1.14x the oracle's time on the baseline, 1.34-1.36x with 60 continuous global effects, 1.44-1.45x with 40 global + per-card auras, 1.75-1.77x on a chain-heavy scenario. This misses the plan's 10% target; not profiled, no optimisation done. Port still unfinished.

## Slice S1 — Set procedures (EFFECT_SET_PROC, EFFECT_LIMIT_SET_PROC, EFFECT_MSET_COST, EFFECT_EXTRA_SET_COUNT)
- Ported from `card.cpp` / `operations.cpp`: `card_filter_set_procedure`, `card_check_set_procedure`, `set_tribute_count` (`get_set_tribute_count`, with `EFFECT_DECREASE_TRIBUTE_SET`) and a full `card_is_setable_mzone` (`EFFECT_CANNOT_MSET`, `STATUS_FORBIDDEN`, `EFFECT_EXTRA_SET_COUNT`, `EFFECT_MSET_COST` cost check, procedure verdicts, the `EFFECT_STATUS_SUMMON_SELF` mark). `is_can_be_summoned_with` also gets the same summon-self mark (card.cpp:3174).
- `Unit::MonsterSet` now carries `proc_effect`, `min_tribute`, `extra` and `max_allowed` and runs upstream's steps 0-10: procedure / ordinary choice (`SelectOption`), extra-set-count choice, tribute selection, `EFFECT_MSET_COST` operations, procedure target and operation (with the `(c, minc, zone, releasable, exeffect)` parameters), `dec_count`, the extra-count hint and operation, `EFFECT_FLAG_SPSUM_PARAM` position / opponent field, `EVENT_MSET` raised with the procedure effect.
- Lua: `Duel.MSet` / `Duel.Summon` forward their effect, min-tribute and zone arguments to the units (they used to be refused); `Card.IsMSetable` passes effect and zone to `card_is_setable_mzone`.
- Gate: new `set_proc` shape (single or field `EFFECT_SET_PROC`, `EFFECT_LIMIT_SET_PROC`, `EFFECT_EXTRA_SET_COUNT`, `EFFECT_MSET_COST`; admitted with `SINGLE_RANGE`).
- Verification: probe over the stock SET_PROC cards (15066114 and others) agrees; remaining refusals there are unrelated codes (33, 91, 32). New `effects_vs_oracle.rs` scenarios `a_set_procedure_sets_a_high_level_monster_without_tributes` (SET_PROC with condition/operation, MSET_COST cost + operation, `IsMSetable` with effect/min/zone) and `a_limit_set_procedure_replaces_the_ordinary_set` (`aux.AddNormalSetProcedure` with a tribute selection) agree byte for byte.
- Not done: the ordinary-Set `check_tribute` still ignores zone, releasable mask and `POS_FACEDOWN_DEFENSE` (shared with the Summon path); `move_to_field` has no `LOCATION_REASON::SET`; `save_lp_cost` / `restore_lp_cost` around the cost check are unported (LP-cost effects are gated); the optional-tribute `SelectYesNo` (description 90, step 3) of `MonsterSet` is still an assertion. `Duel.Summon` with a procedure effect is now forwarded but only exercised through the existing SummonRule steps, not by a new scenario.

## Slice S5 — coverage backlog (script natives, fuzz, queries) and docs pass
New tests (all agree with the oracle after the two fixes below):
- `crates/ocg-harness/tests/script_coverage_vs_oracle.rs` (7 probes, same method as `script_vs_oracle.rs`) covers the registered natives that no harness test named: `Card.IsRank/IsLink/IsRankBelow/Above/IsLinkBelow/Above`, `IsPublic`, `IsPreviousPosition/Controler/Location`, `GetSummonPlayer`, `EnableUnsummonable`, `EnableGeminiState`, `EnableCounterPermit`, `SetCounterLimit`, `Effect.UseCountLimit/RestoreCountLimit` (plain and oath, player 0/1, `oath_only`), `Effect.SetAbsoluteRange`, `Group.KeepAlive/DeleteGroup`, `Duel.IsPlayerCanDraw`.
- `crates/ocg-harness/tests/response_fuzz_scripted.rs`: 40 duels by default (`OCG_FUZZ_DUELS`, `OCG_FUZZ_FIRST_SEED`) with real Normal Spells/Traps (Pot of Greed, Dark Hole, Raigeki, Mirror Force, Monster Reborn, MST, Heavy Storm, Fissure) in hands and decks, real `utility.lua`, a third of the answers random bytes and the rest from the harness responder; status, message bytes and log lines must agree at every `process`, and at every prompt all query paths (`query_field`, `query_count`, `query_location` with two flag sets, `query_card` for sequences 0-7, both players, nine locations) must be byte-identical. 600 duels (seeds 100-699): 600 agreed, 29,848 garbage answers, 29,302 `MSG_RETRY` frames, no divergence. This closes the "effect prompts are only fuzzed through the card probe" limit of slice 78 for these cards only.
- `crates/ocg-harness/tests/battle_coverage_vs_oracle.rs`: `EFFECT_ATTACK_ALL` (a second attack on another monster after the first; `GetAttackAnnouncedCount`, `CanChainAttack`) agrees. The status lines "ATTACK_ALL, MUST_ATTACK_MONSTER and the direct-attack effects are not yet covered" (slice on attack restrictions) were stale for `MUST_ATTACK_MONSTER` and `DIRECT_ATTACK`: `effects_vs_oracle.rs` already has them.

Divergences found and fixed (both against the C++ source):
- `Effect:GetTargetRange()` returned only the self range; upstream returns `s_range, o_range`. `Effect:GetProperty()` returned only `flag[0]`; upstream returns `flag[0], flag[1]`. Scripts that write `local s,o=e:GetTargetRange()` got `nil` for `o`. Fixed in `script/effect.rs`.
- Effects the core builds for a native (`EnableUnsummonable`, `EnableReviveLimit`, `EnableGeminiState`, `EnableCounterPermit`, `SetCounterLimit`) had no Lua object, so `GetOwnEffects`, `GetCardEffect` and `IsHasEffect` returned nil for them (while `GetEffectCount` counted them). They now get one (`give_lua_object` in `script/card.rs`; the context methods return the new `EffectId`). Effects built inside the processor (`processor/ops.rs`, `processor/control.rs`, `processor/cards.rs`, chain hint effects, unique-check and `add_monster_attribute` paths other than the ones above) were not audited for the same omission; a script can only reach them through the card's effect lists.

Divergence recorded, not fixed (undefined behaviour in C++): `Card.IsSummonable` / `IsMSetable` called outside `process` use `core.reason_player`, which is `PLAYER_NONE` there; the oracle indexes its two-player arrays with 2 and answers `true` for a monster in the Monster Zone, the Rust core answers `false`. Not reproducible on purpose; the probe leaves these two natives out (`unsummonable_flag_matches_the_oracle` has the note).

Not covered by this slice: `Duel.XyzSummon`, `LinkSummon`, `ProcedureSummon(Group)`, `SelectReleaseGroupEx`, `EquipComplete`, `SetTargetPlayer`, `SetTargetParam` have no direct probe (they need a procedure, a prompt or an open chain; the summon scenarios cover the first four only through the real procedure libraries). Typed message encoders: only 8 of ~95 message types are typed, the rest are `Raw`, so no round-trip test beyond the existing one was possible. Overlay (`LOCATION_OVERLAY`) queries are still unported. The fuzz uses only the eight listed cards; Effect Monsters and quick-effect chains are fuzzed only through `real_cards_diff` with `DIFF_FUZZ`.

Docs: new `docs/RUST_PORT.md` (workspace layout, build, test files and method, the effect-support gate and what is still refused, known non-reproducible divergences, verification results); the README Rust section points to it and its "Building" section is now titled for the C++ core. The refused-shape list in `docs/RUST_PORT.md` is taken from the "Still refused"/"Not done" lines of slices 126-128 and is not exhaustive. The port is still unfinished.

Also fixed: `tools/check_upstream_coverage.py --ratchet` was failing on the branch because eight items ported by earlier slices were still in `tools/uncovered_baseline.txt` (`Processors::RefreshLoc`, `Processors::TrapMonsterAdjust`, `card::destination_redirect`, `card::leave_field_redirect`, `field::filter_field_effect`, `field::get_pzone_index`, `field::get_summon_release_list`, `field::refresh_location_info_instant`). They are removed and `docs/upstream-coverage.md` regenerated: 941 of 1,064 C++ items are named by a tag, 123 remain uncovered (the README/status text elsewhere still says 167, which was true when written).

## Slice S4 — assertion-guarded gaps: ReturnToField, brainwashing, battle damage change, reverse deck, hand-range effects, simple AI

- `ReturnToField` (`MoveToField ret = 1`): the unique-card assertion is gone; step 0 now checks `check_unique_onfield` for a face-up return (the card goes to the Graveyard), `Duel.ReturnToField` calls `refresh_location_info_instant` first (as `libduel.cpp`), and step 1's `RESET_MSCHANGE` is left out for an `EFFECT_PRE_MONSTER` Trap and for `ret == 2` as upstream. Scenarios: a temporarily banished Trap Monster comes back as a plain Trap and goes to the Graveyard (own, opponent's, `DUEL_TRAP_MONSTERS_NOT_USE_ZONE`).
- `SwapControl`: unique cards are removed from and re-added to `unique_cards` (steps 0 and 4). `EFFECT_REMOVE_BRAINWASHING` is a global flag (`brainwashing_check`): `Adjust` has the new step 5 (`remove_brainwashing_adjust`), `refresh_control_status` honours `last_control_changed_id`, `set_control` skips affected cards, and the control adjustment keeps `reason_cards` / `readjust_map` (the conditional or field control effect assertion is gone). Admitted as a global aura. Scenarios: swap of a unique monster, stolen monster returned under brainwashing.
- Battle damage: `EFFECT_BATTLE_DAMAGE_TO_EFFECT` is ported (`calculate_battle_damage` keeps the change effect, step 27 deals the damage as `REASON_EFFECT` through it), step 26 raises `EVENT_PRE_BATTLE_DAMAGE` (single and group; gate lists extended), step 27 clears `chain_attack` and runs `reset_phase(PHASE_DAMAGE_CAL)`, and the reason card is nulled when both damages are 0.
- `EFFECT_REVERSE_DECK` / `Card.ReverseInDeck`: `GLOBALFLAG_DECK_REVERSE_CHECK` is modelled (`deck_reverse_check`, `deck_reversed`): `Adjust` step 13 (reverses both main decks, `MSG_REVERSE_DECK`, `MSG_DECK_TOP`), and the deck-top messages of Draw (plus the confirm and hand shuffle when reversed), ShuffleDeck, SortDeck, SendTo (steps 4, 6, 9), DiscardDeck, XyzOverlay, MoveToField step 2 and `Duel.ConfirmDecktop`.
- Field effects whose range includes the hand: continuous `EFFECT_TYPE_FIELD` effects on events are admitted (deck and extra stay refused). Scenario: `EVENT_DRAW` and a phase event with `SetRange(LOCATION_HAND)`.
- `DUEL_SIMPLE_AI`: the player-2 branches of `SelectCard`, `SelectCardCodes`, `SelectUnselectCard`, `SelectPlace` / `SelectDisField` and `SelectPosition` are ported (reachable through the public API with flag 0x40); the scenario drives them all through the script natives.

Not done: hand-range shapes beyond continuous field effects (field auras and destroy-replace with a hand range are still refused by the gate), `EFFECT_REMOVE_BRAINWASHING` as a single or card-field effect (only the global form is admitted), `filter_disable_related_cards` in `SwapControl` / `ControlAdjust`, the deck-reverse tag-swap messages (no tag duels). The port is still unfinished.

## Slice S3: performance profiling of the effect-heavy benchmark

- Profiled with callgrind (perf is blocked by `perf_event_paranoid`). Hot spots: the per-`process` effect support gate over all effects, linear-scan `EffectContainer::range`, per-step `sync_overlay_locs`.
- Fixes: binary-search `EffectContainer::slice`/`range`/`matching`; per-effect memo of the gate verdict in `process` (`GateSig`, keyed on the fields `effect_is_supported` reads; extend `GateSig` if that function starts reading more); allocation-free `sync_overlay_locs`. No behaviour change.
- Benchmark (Rust/oracle, same load): baseline 1.26x -> 0.98x, 60 global 1.49x -> 1.11x, auras 1.61x -> 0.99x, chain heavy 1.84x -> 1.44x. Chain heavy still misses the 10% target. Transcripts identical 100/100; `real_cards_diff` output identical; workspace tests green. Details in `docs/VERIFICATION.md` section 3.

## Slice S2 - refused effect shapes: Xyz-material effects, LIMIT_ZONE, CANNOT_MSET, battle-phase resets and more auras

Ported (each consumer read in `oracle/*.cpp` and checked with the `DIFF_ALL` corpus probe, masks 33 2 4 65538 131074 131076 262146 524290):
- Xyz-material effects (EFFECT_TYPE_XMATERIAL, including XMATERIAL|FIELD such as 5205146): `get_handler`/`get_real_handler`/`active_handler` helpers, field-kind material effects added/removed in xyz attach/detach, `in_range` as "handler has an overlay target", single-kind material triggers in `process_single_event`.
- LIMIT_ZONE activation (1002 variants) via `get_value` with the event arguments; CANNOT_MSET (23); SKIP_TURN and SKIP_BP branches; battle-phase resets; MAX_MZONE-aware `mzone_limit` in tribute checks.
- Auras/codes admitted: 334, 32 (global SUMMON_PROC), 63/61/62/64 card-owned, 183, 100, 263, 271, 427, 358; all reset flags now accepted.
- Hand-ranged continuous effects and CHAIN_END field triggers (24857466).
- Fixes: `is_location_useable` now handles Pendulum/Field zones (`is_location_useable_wide`; fixes the 33656832 Acrobatic Magician divergence); tribute checks honour MAX_MZONE (35059553).

Still refused: EFFECT_SET_PROC (36) and LIMIT_SUMMON_PROC (33) (set/summon procedure machinery unported; the largest group); EFFECT_SET_SUMMON_COUNT_LIMIT (28) (no Rust consumer); ATTACK_COST (96) on single effects with an operation; field-kind SET_CONTROL with conditions; EVENT_LEAVE_GRAVE, EVENT_TOHAND_CONFIRM and hand-ranged EVENT_CHAINING (unverified raise sites); DESTROY_REPLACE with hand range, OVERLAY_REMOVE_REPLACE, LPCOST_REPLACE, CHAIN_MATERIAL, field-kind MATERIAL_CHECK; custom-code effects with flag2 0x80000000 and custom field codes with a range (75402014, 84012625, 51476410); BP_TWICE remains asserted.

## Slice T1 - custom-code field effects, EFFECT_TYPE_GRANT, EFFECT_CANNOT_DISABLE_SUMMON

- Custom-code field effects with a range (84012625 `EFFECT_COST_REPLACE`): the gate refused them only because they carry an operation. A typeless `EFFECT_TYPE_FIELD` effect with a script-only code never has its operation run by the engine (`utility.lua` calls `eff:GetOperation()` itself), so the shape is admitted whatever its operation, range or condition; single custom effects keep the no-operation/no-condition rule.
- 51476410 and 75402014 (flag2 `0x80000000`, `EFFECT_FLAG2_MAJESTIC_MUST_COPY`) already agree on the probe at the start of this slice (3 seeds each); no gate change was needed for them. `Duel.MajesticCopy` (`clone(true)`) is still not ported.
- `EFFECT_TYPE_FIELD | EFFECT_TYPE_GRANT` (type 0x2002, global or card-owned): `field::add_effect` registers the grant entry, `remove_effect` runs `erase_grant_effect`, `Processors::Adjust` step 8 runs `adjust_grant_effect` (`filter_affected_cards`, `is_affect_by_effect`, `effect::clone` of the label-object effect, `card::add_effect` / `remove_effect`, card-id order). New `LuaRef::ref_object` / `clone_ref` read and duplicate the label object from the registry.
- Code 26 `EFFECT_CANNOT_DISABLE_SUMMON`, single and field: read only by the Normal Summon unit (step 13) and `is_affect_by_effect`, both already ported; admitted.
- Scenarios: `crates/ocg-harness/tests/shapes_t1_vs_oracle.rs` (6, all agree byte for byte). Probe over 30 stock `EFFECT_TYPE_GRANT` cards plus 84012625, 43034264, 47013502: no grant/26 refusals left (remaining refusals there are codes 115 and 96, unrelated).
- Still refused: code 158 `EFFECT_EXTRA_RELEASE_NONSUM` (59160188, 15717011, 52101615 ...). Upstream's release lists (`field::get_release_list` with `ex_list_oneof`, `core.release_cards_ex_oneof`, `dec_count_reserve`, the `SelectRelease` / `SelectTribute` steps with `extra_release_nonsum_effect`) are not ported: `release_list_lua` / `summon_release_list_lua` return `None` for such cards. Porting it means rewriting the release selection machinery, which this slice did not do. Majestic copy (`clone(true)`) and a granted effect that is itself a grant effect are untested.


## Slice T2 - replace and check shapes: OVERLAY_REMOVE_REPLACE, LPCOST_REPLACE/CHANGE, CHAIN_MATERIAL, MATERIAL_CHECK, SET_CONTROL, hand-range replace and auras

Ported (upstream read in `operations.cpp`, `field.cpp`, `card.cpp`, `libduel.cpp`; every shape verified against the oracle):
- `Processors::RemoveOverlay` is now the five steps of upstream: the offer of `EFFECT_OVERLAY_REMOVE_REPLACE` effects (plain removal option 12, `SelectEffectYesNo` 219 or `SelectOption`), `solve_continuous` of the chosen effect with `min + (max << 16)`, the reduced min/max (and `cancelable` when min reaches 0) for the card selection, and the returned count adding the replaced amount. `field::is_player_can_remove_overlay_card` (`Duel.CheckRemoveOverlayCard`, `Card.CheckRemoveOverlayCard`) asks `effect_replace_check`; the "not ported" errors of `Duel/Card.RemoveOverlayCard` are gone.
- `Processors::PayLPCost` and `field::check_lp_cost`: `EFFECT_LPCOST_CHANGE` (value function called with reason effect, player, cost) and `EFFECT_LPCOST_REPLACE` (options 11 / descriptions, `SelectEffectYesNo` 218 or `SelectOption`, `solve_continuous` with the changed cost). The unit now keeps the changed cost (`arg.cost = val`). New `Duel::effect_replace_check` / `activateable_replace_effects` (upstream `field::effect_replace_check` and the `equal_range` loops) and `core.select_effects_opt`.
- `EFFECT_CHAIN_MATERIAL` (aura; the only consumer is `Duel.GetChainMaterial`, already ported) and `EFFECT_MATERIAL_CHECK` in field kind (global or card-owned; read by `card_set_material` through `card_filter_effect`'s aura loop): admitted.
- `EFFECT_SET_CONTROL` in field kind, single kind with a condition or function value, and with `SINGLE_RANGE`: admitted. `card::reset(RESET_TURN_SET)` now freezes a field or conditional control effect into a plain single `EFFECT_SET_CONTROL` (card.cpp:2042) - the branch was missing.
- `EFFECT_DESTROY_REPLACE` / `SEND_REPLACE` / `RELEASE_REPLACE` with a hand range: admitted (deck and extra ranges stay refused).
- Field auras with a hand range: the gate already admitted them; the real divergence was `query_stats`, which only evaluated the stat getters when the card itself had a single stat effect, so a field aura (hand range or any other) was missing from the stat bytes of a query. It now also looks at the aura container and equip effects (fixes the query of a monster under any field stat aura).
- New `crates/ocg-harness/tests/shapes_t2_vs_oracle.rs` (13 scenarios, all agree byte for byte): overlay replacement partial / declined / complete, `Card.RemoveOverlayCard`, LP cost paid / replaced / two replacements / change + replace, chain material, field and card-owned material check, conditional field control (with and without a face-down freeze), destroy replacement and auras from the hand. Probes over the stock cards (13032689, 32999573, 85668449, 21862633, 51194046, 36975314 and DIFF_ALL 33 / 2 / 4) agree except the known pointer-order rows and unrelated refusals.

Not done / known: `save_lp_cost` / `restore_lp_cost` are commented out upstream and not needed. The freeze branch of `card_reset(RESET_TURN_SET)` is only reached by scenarios, not stock cards; the `RESET_DISABLE` permitted-counter reset in `card_reset` is still an assertion. Stock card 5267507 (`SetUniqueOnField`) differs in log text (pre-existing, unrelated). The port is still unfinished.

## Slice T3: further events, summon/attack effects, BP_TWICE

Ported and verified byte-identical against the oracle (`tests/shapes_t3_vs_oracle.rs`):
- Events admitted (single and continuous/trigger/quick listeners): LEAVE_GRAVE, TOHAND_CONFIRM, CONFIRM, DISCARD, MOVE, DRAW, TOSS_COIN/DICE (+NEGATE), LEVEL_UP (raise site added in `card_add_effect` for EFFECT_UPDATE_LEVEL), DETACH_MATERIAL (raised from SendTo steps 8/9 for holders still in MZONE; `core.detach_event` gate), TO_DECK, BE_PRE_MATERIAL, SSET.
- `phase_event_code`: EVENT_PHASE(+START)+MAIN1/MAIN2 (4100, 4608) are never raised upstream, so such effects are inert and admitted.
- EFFECT_LIMIT_SUMMON_PROC (33) in `card_filter_summon_procedure` (returns -1/-2); EFFECT_SET_SUMMON_COUNT_LIMIT (28) via effect-aware `summon_count_limit`; EFFECT_ATTACK_COST (96) as a single effect with an operation (card + player costs, sorted by effect id); EFFECT_BP_TWICE with the optional second Battle Phase (BattleCommand steps 41-43, Turn step 13).
- Harness: `AUTO_PASS` sentinel response in `tests/common/mod.rs` (passes chain windows, answers YesNo/Battle prompts, stops at the next Idle).

Remaining / refused:
- Hand-ranged EVENT_CHAINING and EVENT_PHASE+BATTLE (4224) field triggers stay refused: raise sites unverified.
- Corpus probe DIFF_ALL=33 still refuses effects (type 0x2 code 55, 56; type 0x1 code 113; type 0x20a code 4224); masks 2 and 4 show no refusals. Not investigated further in this slice.
- EVENT_SPSUMMON_COUNT_LIMIT and GRANT-effect detach listeners remain refused.

## Slice T4 - oracle scenarios for the S2 shapes, Set-path leftovers, Lua objects for processor-built effects

Scenarios (`crates/ocg-harness/tests/summon_paths_t4_vs_oracle.rs`, 20, all agree with the oracle): single and field Xyz-material effects (attach/detach, aura following the material, mandatory and optional XMATERIAL trigger through a chain), SKIP_BP (own and opponent) and SKIP_TURN, `Duel.Summon` with a procedure effect, LIMIT_ZONE activation (none allowed, set outside and inside the zone, from the hand with a place prompt), CANNOT_MSET (field and single) including Advance Set, Advance Set tribute selection (plain and full field), optional-tribute Set/Summon (`SelectYesNo` description 90) and unreleasable tributes.

Ported / fixed:
- `check_tribute` is now a faithful `field::check_tribute` (`check_tribute_full`, `get_summon_release_list`): zone masking, releasable mask, face-down-defense Set, `mzone_limit`, extra-release lists (EXTRA_RELEASE, EXTRA_RELEASE_SUM). Shared by the Summon and Set paths and `Card.IsSummonable`/`IsMSetable`. `card::get_summon_tribute_count` honours EFFECT_DECREASE_TRIBUTE (with count limits and the HINT_CARD spend); the gate admits DECREASE_TRIBUTE, DECREASE_TRIBUTE_SET and CANNOT_MSET.
- MonsterSet / SummonRule step 3: the optional-tribute `SelectYesNo` (description 90) replaces the assertion; tribute selection goes through `release_cards` (releasability honoured) and Summon tributes get `reason_card`.
- `move_to_field` receives `LOCATION_REASON_SUMMON` / `LOCATION_REASON_SET` (mapped to TOFIELD for the zone check as upstream does).
- `save_lp_cost`/`restore_lp_cost` are empty inline no-ops in upstream `field.h`; nothing to port.
- Lua objects: effects built inside the processor (`ops.rs`, `control.rs`, `cards.rs`, `chain.rs`) previously had no Lua object, so GetOwnEffects/GetCardEffect/IsHasEffect could not return them. They are now registered eagerly (`register_pushed_effect`, when the Lua state is present) and lazily (`effect_object`) otherwise.
- Divergences found by the scenarios and fixed: `card_filter_effect`, `card_is_affected_by_effect(_for)` and `card_get_card_effect` ignored Xyz-material and target-effect sources; `Effect:GetHandler/GetOwner` and the field-query chain info returned the raw handler instead of the Xyz monster; `query_stats` skipped stat computation for aura/equip/target/material sources.
- Segfault with `a_set_procedure...` / `a_limit_set_procedure...` run in parallel: NOT reproduced (about 150 sequential and 2400 parallel/loaded runs of `effects_vs_oracle`, before and after this slice). Hardening applied: the harness now loads the oracle shared object once per process (`OnceLock`) instead of dlopen/dlclose per scenario across parallel threads. If it reappears, capture a core with valgrind and compare against the per-scenario library handle.

Not done: EFFECT_ADD_EXTRA_TRIBUTE and `filter_inrange_cards` (the gate/`check_tribute_lua` return None for them), OPPO_CHOOSES_SPSUMMON_ZONE, EFFECT_LIMIT_SUMMON_PROC assertions.

## Slice U1 - divergences found by the wide sweep (DIFF_LIMIT=2000, masks 33 2 4 65538 131074 131076 262146 524290)

Triage (each card reproduced at the head, then built at 74370c0 in a second worktree and compared):
- 10505300, 19403423, 88851326 (call 43/61, 41/82, 96): `EFFECT_DRAW_COUNT` (271) is admitted by the gate but the Draw Phase (`Turn` step 3) still used the raw draw-per-turn setting. Upstream calls `field::get_draw_count` (`EFFECT_DRAW_COUNT` values, 0 stops the draw). At 74370c0 code 271 was still refused, so this is a regression caused by widening the gate without porting the consumer, not an old behaviour. Fix: `Duel::get_draw_count` (also behind `Duel.GetDrawCount`) now feeds Turn step 3. 88851326 (`GetDrawCount` > 0 condition and a zero-valued `EFFECT_DRAW_COUNT`) agrees as well.
- 58297729 (call 60/74): `Duel.RockPaperScissors()` demanded a parameter (`check_count(1)`) where upstream reads an optional bool (`lua_get<bool, true>`), so the script errored. Pre-existing (identical at 74370c0), newly exposed. Fix: optional argument. The harness (`real_cards_diff`) now answers `MSG_ROCK_PAPER_SCISSORS` so the rest of the run is compared; 6 seeds agree.
- 89027418 (call 103): `Card.Level` (and `Code`, `Alias`, `Type`, `Attribute`, `Race`, `Attack`, `Defense`, `Rscale`, `Lscale`, `LinkMarker`, upstream `CARD_INFO_FUNC`) were not registered as getter/setter functions; `token:Level(n)` hit a nil method. Pre-existing (identical at 74370c0). Fix: all eleven ported (setters write the card's data, getters return it).
- `GetTributeGroup` log difference (mask 33, e.g. 12800564 with `EFFECT_ADD_EXTRA_TRIBUTE`): the Rust native returned an error ("tribute and release restriction effects are not ported yet") whenever the card had `EFFECT_ADD_EXTRA_TRIBUTE`. Pre-existing gap newly exposed (the card errored at the gate at 74370c0: `EFFECT_LIMIT_SUMMON_PROC` was refused). Fix: `field::get_summon_release_list` is now a faithful port (`SummonReleaseList { release, ex_list, oneof, rcount }`, `filter_inrange_cards` for `EFFECT_ADD_EXTRA_TRIBUTE` with the `pos` mask, extra tributes outside the Monster Zone, `cardid` ordering). `Duel.GetTributeGroup` returns the union of the three lists, `Duel.GetTributeCount` returns upstream's return value (the one-of maximum included), `Duel.CheckTribute` and the Summon/Set paths pass `pos` (`POS_FACEUP` for Summon, `POS_FACEDOWN_DEFENSE` for Set) to `check_tribute`.

Not done: `Duel.SelectTribute`, and the SummonRule/MonsterSet tribute selection, still ignore the `EFFECT_EXTRA_RELEASE` / `EFFECT_EXTRA_RELEASE_SUM` lists (`release_cards_ex`, `release_cards_ex_oneof` machinery of `select_tribute_cards`); `Duel.SelectTribute` raises an explicit "not ported" error when such a list is non-empty, the Summon/Set procedures were already unchanged in that respect (see Slice T1).

## Slice V1 - release selection with extra-release effects (EXTRA_RELEASE, EXTRA_RELEASE_SUM, EXTRA_RELEASE_NONSUM)

Ported from `field.cpp` (`get_release_list`, `check_release_list`), `processor.cpp` / `operations.cpp` (`SelectRelease`, `SelectTribute`, `Release` steps 3-4) and `libduel.cpp`; every path verified against the oracle (`tests/release_v1_vs_oracle.rs`, 16 scenarios, all byte-identical).
- `core.release_cards_ex`, `release_cards_ex_oneof` and `dec_count_reserve` exist now (lists in `cardid` order, like upstream's `card_set`). `Processors::SelectRelease` (`ops.rs`) and `SelectTribute` (`cards.rs`) are faithful ports of all steps: the `allminimum` / `allmust` / `onlyself` shortcuts, the forced extra-release cards (`EFFECT_EXTRA_RELEASE`), at most one one-of card, `must_choose_one` with a full field, `extra_release_nonsum_effect` / `extra_release_effect` carried in the unit. A one-of `EFFECT_EXTRA_RELEASE_SUM` effect spends its count limit when the Tribute selection completes; a `EFFECT_EXTRA_RELEASE_NONSUM` effect goes into `dec_count_reserve`, which `Release` step 3 announces (`HINT_CARD`) and step 4 spends. The old `from_release_cards` flag and its full-field assertions of `SelectTribute` are gone (nothing used the false branch).
- `Duel.GetReleaseGroup` / `GetReleaseGroupCount` read the `reason` argument (default `REASON_COST`), return the union of the three lists and upstream's count (a one-of card counts once). `Duel.CheckReleaseGroup*` is `check_release_list` (extra-release lists merged, one-of card counted once, `core.must_select_cards` honoured and cleared, `check_field` through `get_useable_count`, so a Link / Extra Deck `to_check` is handled). `Duel.SelectReleaseGroup*`, `Duel.SelectTribute` and the SummonRule / MonsterSet tribute selection hand all three lists to the units. The "not ported" errors of `Duel.SelectTribute`, `release_list_lua` and the release candidate helpers are removed.
- Gate (`effect_is_supported`): codes 153, 155 and 158 as single or field effects (also global field effects); `GateSig` unchanged (only `kind`, `code`, `handler` are read).
- Probe: 59160188, 15717011, 52101615, 12800564 and the other cards naming the codes (35059553, 50281477, 68005187, 76869711, 77832858, 88696724, 91002901) agree on 6 seeds; 79844764 refuses a different effect (code 51476410, reset 0x70000200), unrelated.
- Not done: `Duel.ReleaseRitualMaterial` / `get_ritual_material` still only know `EFFECT_EXTRA_RELEASE` (as upstream); `Duel.Release` with `REASON_SUMMON` and no reason card crashes the oracle itself (null `reason_card`), so it is not exercised.

## Slice V4 - safety verification re-run (Valgrind, Miri, Helgrind/DRD, 20x suite); no core changes

- Valgrind memcheck over all 18 test binaries at `bb7d340` plus the wide probe (`DIFF_ALL=33/2/4 DIFF_LIMIT=60 DIFF_SEEDS=2`): 0 memory errors anywhere; the only definite leaks (211 records) are `Box::leak` in the scenario test files, no core/Lua/oracle frame. Probe: masks 2 and 4 all agree (120 each), mask 33: 114 agree, 3 cards refused by the effect gate.
- Miri (`-Zmiri-strict-provenance`): `ocgcore --lib` 23 pass + 65 ignored via `cfg_attr(miri, ignore)` (every one creates a Lua state, which Miri cannot run), `ocg-harness --lib` 4 pass. Miri on the Lua FFI layer is not feasible (a mock would have to be a Lua interpreter); that layer's aliasing validity is still unchecked by a tool.
- Set-procedure segfault: Helgrind and DRD on the two scenarios in parallel report only libtest/std/SQLite-init/libgcc-unwinder noise, nothing touching the oracle's or the core's data; 960 more runs and a small-stack experiment did not reproduce it. Still unexplained.
- Workspace suite 20x in parallel: 20/20 green (518 passed, 7 ignored per run).
- Only source change: `#[cfg_attr(miri, ignore)]` on 65 `ocgcore` unit tests. Details in `docs/VERIFICATION.md` section 4.

## Slice V2 - chain-heavy benchmark, second profiling pass

Callgrind (Rust `Duel::process`, chain heavy, 10 duels): 200.3M -> 112.4M instructions (-44%); C++ oracle 107.1M. Same-load wall-clock A/B (3 alternating runs): chain heavy 1.53-1.59x -> 0.88-0.90x of the oracle,
60-continuous 1.57-1.60x -> 1.03-1.06x, 40 global + auras 1.38-1.40x -> 1.16-1.18x, baseline 1.66-1.72x -> 1.26-1.29x (machine load 2-3; the unchanged code measured slower relative to the oracle in this session than in S3, so only before/after pairs compare).
Optimisations (no behaviour change; workspace tests green; `real_cards_diff` DIFF_ALL=2 DIFF_LIMIT=300 output identical before/after; benchmark transcripts 100/100 identical):
- Lua coroutine thread pool (`StateData::thread_pool`, `call_coroutine`): finished threads are reset with `lua_settop(0)` and reused; saves `lua_newthread` and its GC pressure (about 17% of the phase).
- `process`: gate signature packed into `[u64; 5]`, scanned with a zip/position loop; `process_once` moves the front frame out instead of cloning it and skips the write-back for finished units.
- `sync_overlay_locs` is a no-op until `card_xyz_add` has run once (`Duel::overlay_used`).
- `EffectContainer::slice` linear for <= 8 entries; `equip_source_effects` / `target_and_material_effects` return early when the card has no equips / targeters / materials.
- `solve_continuous` no longer clones the `Chain` three times per effect; `process_instant_event` keeps its tp/ntp buffers; `execute_function` allocates the Lua parameter list once.
Remaining / not done: the 10% target is still missed in the baseline (1.27x) and 40-global-aura (1.17x) scenarios of this session (not profiled here); `chain_set_triggering_state` (13 stat getters) is still about 8% of the chain-heavy phase; the per-`process` gate still costs about 15% of it (a sound dirty-tracking scheme would need every effect-field write site instrumented); `Unit` is 160 bytes and its moves are about 12% of the phase in memcpy.

## Slice V3 - wide sweep refusals (masks 33 2 4 65538 131074 131076 262146 524290, DIFF_LIMIT=2000)

Before: 82 "rust panicked" / harness rows over ~60 distinct shapes (card-owned and global custom marker codes, global triggers, equip-granted codes, counter events, `EFFECT_ADD_TYPE` and procedure auras, 75402014 / 1082946 single markers with a condition and operation, `EFFECT_CANNOT_ATTACK_ANNOUNCE`, `EFFECT_SSET_COST`, hand-ranged `EVENT_MSET`, `EFFECT_FLAG_EVENT_PLAYER`, code 4224, the out-of-place activation (98827725), prompt 0x17 (40703393, 86133013) and three "battle prompt with no way out"). After: 15 rows, all listed under "Remaining". The only other non-agree rows are the known 25700114 and 21501961.

Ported (faithful to upstream, oracle verified; scenarios in `crates/ocg-harness/tests/shapes_v3_vs_oracle.rs`, 8, all agree):
- Gate (`effect_is_supported`): custom marker codes (0x100000..0x10000000) may carry a condition and an operation (single) and may be global; global triggers (`Duel.RegisterEffect` of `TRIGGER_O/F`, the handler is the owner, `queue_trigger` already handles `FIELD_ONLY`); counter events (`EVENT_ADD_COUNTER/REMOVE_COUNTER + type`) as single, field and global listeners; `EVENT_MSET` field triggers; `EFFECT_FLAG_EVENT_PLAYER` for custom events, `EVENT_DRAW` and phase codes; field triggers and continuous effects whose range includes the Deck or Extra Deck (the deck rules live in `effect_is_activateable`); `V3_FIELD_CODES` (type adders, summon / set procedure and cost codes, `EFFECT_SPSUMMON_COST`, `EFFECT_SSET_COST`, discard / counter / turn-set restrictions, leave-field and battle-destruction redirects, the Normal / Special / Flip Summon disable guards, battle restrictions) for card-owned and global auras; `V3_EQUIP_CODES` for Equip Spells; single `EFFECT_CANNOT_ATTACK_ANNOUNCE`, `EFFECT_TO_GRAVE_REDIRECT`, `EFFECT_SYNCHRO_MATERIAL`; summon-property effects with `SINGLE_RANGE` (code 113 with a material-name operation, 875572). Codes 55, 56, 113 and 4224 are admitted; hand-ranged EVENT_CHAINING and EVENT_SPSUMMON_COUNT_LIMIT no longer appear in the sweep.
- `EFFECT_RCOUNTER_REPLACE`: `RemoveCounter` steps 0/1 (offer of the replacement, `SelectEffectYesNo` 220, `SelectOption`, `solve_continuous`, skip of the raise step), `is_player_can_remove_counter` for fields and cards (`Duel.IsCanRemoveCounter`, `Card.IsCanRemoveCounter` no longer raise "not ported").
- `EFFECT_DEVINE_LIGHT` (`EFFECT_LIGHT_OF_INTERVENTION`): the four special summon position rewrites, `is_can_be_special_summoned`, and Summon step 9 (also `EFFECT_NORMAL_SUMMON_FACEUP_DEFENSE`, which that step had skipped).
- `EFFECT_SSET_COST`: operations in `SpellSet` / `SpellSetGroup`, `card::check_cost_condition` in `is_setable_szone`.
- The out-of-place activation (`AddChain` steps 10/11: `EFFECT_TRAP_ACT_IN_HAND`, `QP_ACT_IN_NTPHAND`, the set-turn pair: options for allowances with a function value or count limit, `dec_count`, value call). 98827725 agrees on 5 seeds; the option/count branch is not reached by stock cards.
- `Card.IsDiscardable` (`EFFECT_CANNOT_DISCARD_HAND` target-function loop of `is_player_can_discard_hand`) and `Card.IsCanTurnSet` (`is_affected_by_effect`) no longer return "not ported"; card queries now report `get_type()` (aura and equip type effects included, they were missing from the type bytes).
- Harness: `MSG_SELECT_SUM` answers (`real_cards_diff`, exact subset search per upstream `select_sum_check`), and the driver's battle prompt now attacks / activates when neither phase change is offered (forced attack). Both were harness gaps (oracle and Rust agreed), not core bugs.

Remaining (refused, with reason):
- `EFFECT_EXTRA_RELEASE` (153), `EFFECT_EXTRA_RELEASE_SUM` (155), `EFFECT_EXTRA_RELEASE_NONSUM` (158): 13 rows (68005187, 79844764, 59160188, 91002901). Needs the release selection machinery (`get_release_list`, `release_cards_ex[_oneof]`, `dec_count_reserve`, `SelectRelease` / `SelectTribute` steps, Summon / MonsterSet tribute steps). Not started.
- Global `EVENT_FREE_CHAIN` continuous effects (85602018, 2 rows): upstream resolves them in PhaseEvent, PointEvent steps 29-33, IdleCommand and BattleCommand; the Rust units assert instead. Left refused.
- `EFFECT_FLAG_EVENT_PLAYER` on other events than custom, `EVENT_DRAW`, `EVENT_BE_MATERIAL` and phase codes stays refused (raise sites not verified).
- 25700114 and 21501961 are the known non-reproducible divergences.

## Slice W4 - baseline and 40-global-aura benchmark scenarios

Rust `Duel::process` over 10 baseline duels: 582M -> 417M instructions (oracle 418M). Same-session alternating A/B wall clock: baseline 1.27x / 1.26x -> 0.97x / 0.95x of the oracle, 40 global + auras 1.12x / 1.16x -> 0.93x / 0.91x (60-continuous and chain heavy also improved; load 5-27 from other jobs, see docs/VERIFICATION.md section 6). The 10% target is met in all four scenarios.
- `EffectContainer`: 128-bit Bloom filter of inserted codes; `range` / `slice` return immediately on a miss (the common case: 2.1M lookups per 10 duels, nearly all misses); `target_and_material_effects` inlined emptiness guard.
- `Duel::effects` is an `EffectStore` (`Deref` / `DerefMut` wrapper of the `Vec`) with a generation counter bumped by every mutable access; `process` skips the support-gate scan while the generation equals `gate_gen` (debug builds cross-check with `gate_cross_check`). The handler card type (the one gate input outside the store) calls `EffectStore::touch` where card data is rewritten (`recreate_card_data`, `overwrite_card_data`).
- Verified: `cargo test --release --workspace` green, `real_cards_diff` DIFF_ALL=2 DIFF_LIMIT=300 output identical before/after (900 agree), benchmark transcripts 100/100 identical in every scenario.
- Not done: boxing `Unit` (memcpy 4% of baseline), `chain_set_triggering_state` getters. Any new code that changes the gate inputs through something other than `self.effects[..]` (e.g. a new card-type rewrite) must call `self.effects.touch()`.

## Slice W2 - uncovered card / duel / interpreter / Debug items

Went through the `card::*`, `duel::*`, `interpreter::*`, `Debug.*`, `Card.lua_name` and `Group.__gc` entries of the coverage baseline (53 removed; 57 items remain in the baseline overall, 7 of them dead upstream and listed with reasons in `docs/RUST_PORT.md`).

Ported (oracle-compared in `crates/ocg-harness/tests/coverage_w2_vs_oracle.rs`, 8 tests):
- `Card.SetUniqueOnField` with a function argument. Cause of the c425934 / c5267507 divergence: Rust refused a function with a script error, upstream stores `unique_code = 1` plus the function handle and `card::check_unique_code` calls it. Now stored in `Card::unique_function` and evaluated by `card_check_unique_code` (`get_function_value_args`). The seven Earthbound / Kaiju / Malefic cards of `real_cards_diff` agree; the remaining "attempt to call an error function in CallCardFunction(c425934...)" log line is a filler card in both cores.
- Cost predicates `is_capable_cost_to_grave/hand/deck/extra`, `is_removeable_as_cost` (`card_capable_cost_to`: token/pendulum/location checks, `CANNOT_USE_AS_COST`, `CANNOT_TO_GRAVE_AS_COST`, redirect masks, the reason effect). `IsAbleTo*AsCost` now pass the reason effect and no longer raise errors.
- `card::is_not_tuner` (`Card.IsNotTuner(scard, player)`), and the summon-context type lookup (`card_get_type_ctx`) in the `IsCanBe*Material` predicates.
- `duel::delete_effect` / `interpreter::unregister_effect`: effects removed by `CopyEffect`, `ReplaceEffect` and `Recreate` are now deleted (script handles become deleted objects) at upstream's points.
- `Debug.ReloadFieldBegin` (`duel::clear`), `Debug.ReloadFieldEnd` (`field::reload_field_info`, yields when yieldable), `Debug.CardToStringWrapper`; `Duel::with_state` / `LuaRef::state_view` so `Debug.AddCard`, `CopyEffect` and friends no longer panic from a top-level script.

Mapped explicitly with `Upstream:` tags (already implemented under another name): `card::count_turn`, `clear_relate_effect`, `get_counter`, `get_union_count`, `get_old_union_count`, `is_can_be_*_material` (6), `is_capable_change_position_by_effect`, `is_capable_turn_set`, `is_capable_send_to_hand/extra`, `is_has_relation`, `release_relation`, `is_link_marker`, `recreate`, `replace_effect`, `reset_effect_count`, `set_material`; `duel::new_card`, `read_card`, `restore_assumes`, `set_response`, `generate_buffer`, `write_buffer`; `interpreter::call_function`, `get_function_value`, `push_param`, `push_weak_ref`, `strong_from_weak_ref`, `register_effect`, `register_group`, `release_function_handle`, `ret_fail` (messages go to the log callback; the printed stack trace is not reproduced); `Group.__gc`.

Not comparable: upstream card userdata freed by `duel::clear` is use-after-free in the oracle, so the reload test does not touch dropped cards.

## Slice W3 - global EVENT_FREE_CHAIN continuous effects, EFFECT_FLAG_EVENT_PLAYER audit, out-of-place activation option branch

Ported (oracle verified; scenarios in `crates/ocg-harness/tests/shapes_w3_vs_oracle.rs`, 7, all agree; `real_cards_diff` 85602018 agrees on 3 seeds):
- Continuous `EVENT_FREE_CHAIN` effects (field or global, `EFFECT_TYPE_FIELD | ACTIONS | CONTINUOUS`): listed for the effect's handler player (`get_handler_player`, so a global effect registered for the opponent shows in the opponent's windows) when `is_activateable` holds, in `IdleCommand` step 0, `BattleCommand` step 0 and `PhaseEvent` step 0 (inside the `!hand_adjusted` block, counted in `fc_count` only, no `spe_effect`, and given a fresh effect id like the other free-chain entries). Choosing one runs `solve_continuous`: idle step 1 jumps to the new step 3 (`adjust_instant`, `PointEvent`), battle step 1 to the new step 15 (the same), `PhaseEvent` step 2 already handled it. `PointEvent` steps 30-33 (turn player / opponent continuous free-chain windows) ported; note they are unreachable upstream (step 10 ends the unit and nothing sets `arg.step` to 29-33 except those steps themselves), so they are faithful dead code. The gate admits the shape (`CONTINUOUS_EVENTS`-style: `d.code == EVENT_FREE_CHAIN` in the field-continuous and global-continuous branches); no new effect field is read, so `GateSig` is unchanged.
- `EFFECT_FLAG_EVENT_PLAYER`: consumers are `effect::is_activateable` (field effect of the other player, chain.rs 1116), the trigger queueing and chain-building sites in `process_instant_event` / `queue_trigger` (chain.rs 1706-1957) and the two trigger-resolution checks in `PointEvent` (trigger.rs 237/320); all six upstream sites (processor.cpp 624, 705, 1191, 1240, 1266, 1289, 1374, 1422, effect.cpp 254) have a Rust counterpart. Audit of every `raise_event` / `raise_single_event` call (scripted extraction of the `event_player` argument per event code, both trees, compared): all event players agree (draw: the drawing player, summon / set / flip events: the summoning player, phase and `EVENT_PREDRAW` / `EVENT_TURN_END`: the turn player, battle target / attack announce / pre-battle damage as upstream, move / control / destroy / leave / to-grave family: 0 or the controller as upstream, counter events: the player). The restriction is lifted: every event is admitted with the flag. Scenario: global field triggers with the flag on `EVENT_SPSUMMON_SUCCESS`, `EVENT_TO_GRAVE` and `EVENT_MOVE`.
- Out-of-place activation (AddChain steps 10/11), option / count-limit branch: scenarios (a Normal Spell made quick with `EFFECT_BECOME_QUICK`, Set and activated the same turn, with `EFFECT_QP_ACT_IN_SET_TURN` allowances: plain + count-limited + function-valued with the three option answers, a single count-limited, a single function-valued, a single plain one). Message bytes, option prompt, `dec_count` and the value call arguments agree with the oracle; no divergence found, no code change needed.

Remaining: `EFFECT_FLAG_EVENT_PLAYER` is only exercised in the scenarios and by stock cards through `EVENT_BE_MATERIAL`, custom events, `EVENT_DRAW` and phase codes; other events are admitted on the strength of the raise-site audit, not on a stock card. The trap (`EFFECT_TRAP_ACT_IN_HAND`) and `EFFECT_QP_ACT_IN_NTPHAND` variants of the option branch run the same code and were not given separate scenarios (the harness picks a Spell for scripts with an Activate effect).

## Slice W1 - `field::*` / `effect::*` / `Processors::*` coverage backlog (51 entries examined, 45 now covered)

Method: each baseline entry was read against its upstream body in `oracle/*.cpp` and its callers. Result: 6 stay in the baseline as dead or debug-only (reasons in `docs/RUST_PORT.md`, "Upstream functions with no Rust counterpart on purpose"), 45 are now named by an `/// Upstream:` tag on code that really implements them. Of those 45, some were inlined or approximated and were made real, named functions (the Lua natives now call them), some were missing behaviour that was ported, the rest were already the upstream function and only needed the tag. Differential scenarios are in `crates/ocg-harness/tests/coverage_w1_vs_oracle.rs` (14 tests, oracle and Rust agree on message bytes, logs and visible state).

Ported (new behaviour, oracle verified):
- `field::set_spsummon_counter`, `field::check_spsummon_counter`, `field::is_player_can_spsummon_count`: `EFFECT_SPSUMMON_COUNT_LIMIT` (admitted by the gate, kept in `effects.spsummon_count_eff`, per-card `spsummon_counter` / `_rst`, reset at `card::apply_field_effect`, at the turn start unless `EFFECT_FLAG_NO_TURN_RESET`, and when a monster is Set; the three resets are not exercised by a scenario, the count, the limit and its refusal are) and `EFFECT_LEFT_SPSUMMON_COUNT` (was an assertion). All five Special Summon count points call `set_spsummon_counter`. The `DUEL_CANNOT_SUMMON_OATH_OLD` branches (`add == false`, `chain`) are ported but not exercised: the old-oath chain accounting (`SolveChain`, `AddChain`) still asserts.
- `field::is_player_can_place_counter`: the `EFFECT_CANNOT_PLACE_COUNTER` target-function loop (it used to refuse with "not ported"); `Card.IsCanAddCounter`, `Card.AddCounter` and `Duel.IsCanAddCounter` use it.
- `field::is_player_can_discard_deck_as_cost`: the `EFFECT_TO_GRAVE_REDIRECT` field-effect loop (it used to refuse with "not ported" whenever any such effect existed).
- `Card.RemoveCounter` dropped its `reason` argument (the `Processors::RemoveCounter` unit always ran with reason 0, so `EFFECT_RCOUNTER_REPLACE` conditions and `EVENT_REMOVE_COUNTER` saw 0). Fixed.
- `field::is_player_affected_by_effect` is the first effect in registration order (it was `filter_player_effect(..).first()`, sorted by effect id); used by `Duel.IsPlayerAffectedByEffect` and the battle code.

Mapped (existing logic, now named and callable under the upstream name; the call is also what the natives use): `effect::get_client_mode` (three prompt writers shared one inlined copy each), `effect::get_label_object`, `effect::is_fit_target_function`, `field::change_target_player` / `change_target_param`, `field::get_linked_cards`, `field::get_useable_count_fromex_rule4`, `field::is_flag`, `field::has_separate_pzone`, `field::get_pzone_zones_flag`, `field::is_field_location_valid` (`Debug.AddCard`), `field::reverse_deck`, `field::is_player_can_discard_hand`, `field::get_overlay_count`. Tagged where the code already was the upstream function: `is_player_can_draw`, `_discard_deck`, `_action`, `_summon`, `_mset`, `_flipsummon`, `_send_to_grave` / `_hand` / `_deck`, `check_lp_cost`, `is_able_to_enter_bp`, `swap_deck_and_grave`, and the thin process wrappers `summon`, `mset`, `special_summon_rule`, `special_summon_rule_group`, `equip`, `xyz_overlay`, `remove_counter`, `remove_overlay_card`, `select_tribute_cards`, `damage`, `recover` (their processors are `Unit::SummonRule`, `MonsterSet`, `SpSummonRule`, `SpSummonRuleGroup`, `Equip`, `XyzOverlay`, `RemoveCounter`, `RemoveOverlay`, `SelectTribute`, `LpChange`). `Processors::Recover` is `Unit::LpChange { recover: true }`; `Processors::RefreshRelay` is `Unit::RefreshRelay` (relay duel test in `effects_vs_oracle.rs`).

Dead or debug-only (stay in the baseline): `Processors::ControlAdjust`, `effect::is_activate_check`, `effect::is_player_effect_target`, `field::save_lp_cost`, `field::restore_lp_cost`, `field::reload_field_info`.

Not covered by the new scenarios (existing tests exercise them): `Duel.Summon` / `MSet` / `SpecialSummonRule` / `Equip` / `SelectTribute` / `RemoveOverlayCard` (summons_vs_oracle, summon_paths_t4, shapes_t2), `EFFECT_REVERSE_DECK` (effects_vs_oracle), relay duels (effects_vs_oracle). The tag on those functions says which Rust function implements them; "tagged" is not a proof that the whole upstream body is verified.

## Round 5 merge (W1-W4) - wide sweep

Merged head after W1-W4: workspace tests green (32 result lines ok), coverage ratchet 1052/1064. Wide debug sweep (DIFF_LIMIT=2000, 3 seeds): mask 33 6000/6000 agree; mask 2 3206/3207 (the one row is 89693655, the known pointer-order MSG_CARD_HINT case that agrees when run alone); masks 4, 65538, 131074, 131076, 262146, 524290 all agree. No panics, no refusals. Still open: EFFECT_EXTRA_RELEASE (153/155/158) is not exercised by the sweep sample but remains unported; 12 upstream functions uncovered; the Set-procedure segfault is unexplained; the Lua FFI layer has no memory-error tooling. The port is not finished.

## Slice X1 - EXTRA_RELEASE (153) / EXTRA_RELEASE_SUM (155) / EXTRA_RELEASE_NONSUM (158) verification and scenarios

Audit result: slice V1 already ported the whole release machinery (`get_release_list`, `release_cards_ex[_oneof]`, `dec_count_reserve`, `SelectRelease` / `SelectTribute`, Summon / MonsterSet tribute steps, `check_release_list`, the `Duel.*Release*` / `CheckTribute` natives) and admitted codes 153 / 155 / 158 in `effect_is_supported`; the "Remaining" entry of slice V3 for these codes is stale. `DIFF_CODES=68005187,79844764,59160188,91002901 DIFF_SEEDS=3` now gives 12 x agree (no refusals, no divergences); 79844764 agrees too. No core change was needed, `GateSig` unchanged.
- New `crates/ocg-harness/tests/release_x1_vs_oracle.rs` (11 tests, 20 scenarios, all byte-identical with the oracle): cost release through an activated ignition effect (nonsum card), count limits of 2 and a limit on a forced extra-release card, reason values (`REASON_COST` / `EFFECT` / `SUMMON`) for sum and nonsum, filter / exception arguments, `Duel.GetRitualMaterial` / `GetFusionMaterial` / `ReleaseRitualMaterial` with each of the three codes, `GetTributeCount` / `CheckTribute` for each code, `SelectTribute` with a sum card and a limit of 2, two-tribute Advance Summons with a sum card, and an Advance Summon where a nonsum card is not usable.

## Slice X3 - typed messages and overlay queries

- Message layer: `ocgcore::message::Message` now has a typed variant for 84 message ids (every id upstream writes through `new_message(MSG_...)`; layouts read off the `message->write<T>` sites, shared records in `message/layouts.rs`, decoder and encoder generated from one field list by the `messages!` macro). The 11 ids upstream never emits from the core (`MSG_START`, `WAITING`, `UPDATE_DATA`, `UPDATE_CARD`, `REQUEST_DECK`, `REFRESH_DECK`, `UNEQUIP`, `CREATE_RELATION`, `RELEASE_RELATION`, `BE_CHAIN_TARGET`, `CUSTOM_MSG`) stay `Raw`. A frame that does not fit its layout exactly (short, trailing bytes, bad flag) decodes to `Raw`, so `encode(decode(b)) == b` always; only the first eight typed messages keep the old "truncated is an error" behaviour. The raw byte path of the core is untouched.
- Evidence: `typed_messages_round_trip_over_oracle_output` captures about 62k frames from oracle runs (real scripts driven by a random player, plus a synthetic spell that provokes rare messages) and requires every frame of a typed id to decode typed and round-trip; 54 of the 84 typed ids occurred. The other 30 (e.g. coin/dice, announce, counters-select, confirm decktop, shuffle hand/extra, swap, summon-flip, tag swap, reload field) have layouts derived from the C++ only and are covered by a unit round trip plus a 200k-payload fuzz (`ocgcore` message tests), not by oracle bytes.
- Overlay queries: upstream `OCG_DuelQuery` with `LOCATION_OVERLAY` returns no card for any `overlay_seq` (quirk above), and `OCG_DuelQueryLocation` with the overlay bit returns an empty list; the Rust core already did both, now pinned by oracle tests including holders with materials (both players). Real gap fixed: `query_card` now resolves the zone aliases (`LOCATION_MMZONE`, `EMZONE`, `STZONE`, `FZONE`, `PZONE`) through `field_card_at` like `get_field_card` (it used to reject anything above 8 bits). New test file `crates/ocg-harness/tests/messages_x3_vs_oracle.rs` (3 tests) and `oracle::Duel::query_card_overlay`.
- Baseline: the five names (`Processors::ControlAdjust`, `effect::is_activate_check`, `effect::is_player_effect_target`, `field::save_lp_cost`, `field::restore_lp_cost`) were re-read against upstream: no callers (`is_activate_check`, `is_player_effect_target`), no `emplace_process<ControlAdjust>` (Adjust calls `get_control` directly), and the lp-cost pair are empty inline functions in `field.h`. All dead, already documented in `docs/RUST_PORT.md`; baseline unchanged (1052/1064 covered, 12 uncovered, `--ratchet` passes).

## Slice X2 - Set-procedure segfault investigation and Lua FFI safety audit

Details and commands in `docs/VERIFICATION.md` section 7.
- Segfault: still not reproduced (200 runs of the two scenarios with random `MALLOC_PERTURB_`/arena settings, 48 whole-binary parallel runs, memcheck clean). The oracle is **thread-safe by construction** (no mutable statics: one `.bss` symbol, constant `.data` only), so the harness does not need a global mutex and none was added; rebuilding the shared `.so` mid-run was also ruled out (ld unlinks; a `dlopen` mid-link fails with a loader error, not a crash). Verdict: unexplained, oracle-side data race excluded.
- New `lua-apicheck` cargo feature (Lua built with `LUA_USE_APICHECK`); the whole harness suite passes with it.
- New debug-only Lua stack-balance checks (`script/lua/balance.rs`) at the FFI entry points and in the native trampoline.
- Fixed: SIGSEGV when a script overwrites `Card`/`Group`/`Effect` (non-table metatable); stack overflow error path pushing past a full stack; core globals/fields access outside a protected call (raising `__index`/`__newindex` aborted the process; `load_card_script` wrote through nil); `LuaRef` was a `Copy` raw pointer (use-after-free in safe code) and `state_view` aliased the state's `Box` (now `Rc`, stale handle panics, `State` no longer `Send`).
- Verified: `cargo test --release --workspace` 577 passed, 0 failed, 7 ignored; `--features lua-apicheck` harness run green; memcheck of the `ocgcore` lib tests (debug, 95 tests) and of `script_vs_oracle` + the Set-procedure pair: 0 errors, 0 leaks.
- Not done: Tree Borrows / Miri cannot run these paths (C Lua); `luai_makeseed` and pointer-ordered oracle containers remain sources of run-to-run nondeterminism between solo and parallel runs.

## Slice X4 - debug assertion in MoveToField step 2

- Symptom: the debug profile failed `turning_trap_monsters_face_down_with_too_few_zones_asks_which_go_to_the_graveyard` on `debug_assert!(moved, "the chosen zone was validated by SelectPlace")` in `move_to_field_unit` step 2; release agreed with the oracle byte for byte.
- Predates round 5: yes. The assertion dates from 4844735 and the test from 10d4160; the same debug failure reproduces at 34ac8e4 (round 4 merge).
- Cause: not a Rust divergence. `TrapMonsterAdjust` case 4 calls `move_to_field(..., ret = 2)`; without `DUEL_TRAP_MONSTERS_NOT_USE_ZONE`, step 0 picks `previous.sequence` with no prompt (upstream does the same). In the scenario that Spell/Trap slot (1) is in `disabled_location` (extra-S/T-zone choice of `RefreshLoc`), so `is_location_useable` fails and `field::move_card` returns false. Upstream ignores the return value of `move_card` in step 2 (the card stays put, MSG_MOVE with unchanged locations is still written), and so does Rust.
- Fix: the assertion is replaced by a comment documenting that behaviour (`let _moved = ...`). No behaviour change. Debug and release `effects_vs_oracle` (308 tests) and debug `real_cards_diff` (900 agree) pass.

## Slice Y1: verification of the 12 dead baseline entries

- Re-checked all 12 entries of `tools/uncovered_baseline.txt` with `grep -n -w` over `oracle/*.cpp` and `oracle/*.h` and the Lua-visible names over `corpus/CardScripts` (23029 scripts, 0 hits). All 12 are unreachable (zero callers, only dead callers, empty inline bodies, or a macro parameter); nothing was ported and the baseline is unchanged.
- Corrections: `interpreter::check_matching_table` is defined (`interpreter.cpp:464`), not "never defined"; it has no callers, and its only callee `pushExpandedTable` is therefore dead too. `field::save_lp_cost` / `restore_lp_cost` do have ~55 call sites, but all call the empty inline in `field.h:511-512`.
- `docs/RUST_PORT.md` now has the file:line evidence table.

## Slice Y2 - oracle-verified layouts for the 30 uncaptured message ids

- New `crates/ocg-harness/tests/messages_y2_vs_oracle.rs` (25 tests): each runs a small synthetic script in the oracle and the Rust core with driven responses (typed-message-aware responder), asserts identical bytes per `process` call, that every captured frame of a typed id decodes typed (never `Raw`) and re-encodes byte for byte, and that the target ids appeared.
- The 30 ids the X3 capture never saw (computed from the X3 test's own "never produced" print) are now all oracle-verified: 1 RETRY, 5 WIN, 21 SORT_CHAIN (two `EFFECT_ATTACK_COST` operations on a direct attack; the only emitter), 22 SELECT_COUNTER (needs 2+ holders; `EnableCounterPermit`), 23 SELECT_SUM (equal and greater modes), 24 SELECT_DISFIELD, 25 SORT_CARD (`SortDecktop`), 26 SELECT_UNSELECT_CARD, 37 REVERSE_DECK, 38 DECK_TOP, 39 SHUFFLE_EXTRA (needs real Extra Deck monsters), 42 CONFIRM_EXTRATOP, 56 FIELD_DISABLED (`EFFECT_DISABLE_FIELD`), 64/65 FLIPSUMMONING/ED (idle reposition of a face-down card), 75/76 CHAIN_NEGATED/DISABLED (opponent quick effect), 80 CARD_SELECTED, 81 RANDOM_SELECTED, 102 REMOVE_COUNTER, 120 MISSED_EFFECT (non-delay optional trigger plus `BreakEffect`), 132/133 RPS and HAND_RES, 140-143 announce race/attribute/card/number, 160 CARD_HINT, 161 TAG_SWAP, 170 MATCH_KILL (direct attack with `EFFECT_MATCH_KILL`, also gives WIN).
- Result: no layout bug found; no change to the typed decoder or the core. Nothing remains unprovokable among the typed ids. The 11 ids upstream never emits stay `Raw` by design.

## Slice Z1 - shapes the full-corpus run refused, plus three bugs they exposed

- All 11 refused shapes are admitted in `effect_is_supported` (the `GateSig` inputs are unchanged) and every card agrees with the oracle over 3 seeds (`DIFF_ALL=33`): 94568601, 94145021, 89181134, 86489182, 49655592, 73734821, 43697559, 77625948, 79967395, 86466163, 44026393.
  - `EFFECT_SPSUMMON_COST` + `SINGLE_RANGE` (card 94568601): added to `single_range_ok` (consumers already read it through `card_filter_effect` -> `is_available`).
  - Quick effect / field trigger on a script-raised event (94145021 `EVENT_CUSTOM+id`, 73734821 card-id-sized code): new `script_event` = custom event or a code in `0x10_0000..0x1000_0000`; only `Duel.RaiseEvent` / `RaiseSingleEvent` raise them.
  - `EFFECT_TYPE_SINGLE|CONTINUOUS` events with `SINGLE_RANGE` (77625948, 43697559): `single_trigger` admitted with a range (`process_single_event_effect` -> `effect_is_activateable`).
  - Field `EFFECT_CHANGE_ATTRIBUTE` with an operation (89181134): `summon_property` now also for field-kind effects (`bitfield_property` already handles the summon context).
  - `EFFECT_DECREASE_TRIBUTE_SET` and `EFFECT_CANNOT_TO_GRAVE_AS_COST` as field auras (86489182, 49655592): added to `V3_FIELD_CODES` (consumers `get_set_tribute_count`, `card_capable_cost_to`).
  - `EFFECT_SWAP_ATTACK_FINAL` / `EFFECT_SWAP_DEFENSE_FINAL` (79967395): added to `stat_effect`.
  - Global (`FIELD_ONLY`) effects (86466163, 44026393, 43697559): `EFFECT_XYZ_LEVEL`, `SYNCHRO_LEVEL`, `RITUAL_LEVEL`, the `CANNOT_BE_*_MATERIAL` codes and the activation-timing markers (`TRAP_ACT_IN_HAND`, `QP_ACT_IN_NTPHAND`, `*_IN_SET_TURN`, `BECOME_QUICK`).
- Card 95943058 traceback: not an error-path ordering bug. The script calls `Duel.GetTurnCount(tp)`; Rust raised "Duel.GetTurnCount(player) is not supported yet" (an unported feature) and logged the Lua traceback line the interpreter writes for any script error, where upstream returns `infos.turn_id_by_player[player]`. Ported: `Infos::turn_id_by_player` (incremented in the `Turn` unit like upstream), `Duel.GetTurnCount(player)` (nothing for a player outside 0/1).
- Bugs found by the new scenarios (`crates/ocg-harness/tests/shapes_z1_vs_oracle.rs`, 12 tests):
  - `query_stats` did not look at `EFFECT_SWAP_ATTACK_FINAL` / `EFFECT_SWAP_DEFENSE_FINAL`, so a card query reported the printed ATK/DEF while `Card.GetAttack` was right.
  - `script::card::summon_ctx` read the optional `playerid` of `Card.GetAttribute/GetRace/GetType/GetCode/GetSetCard/IsExactType...` only when the argument list was one longer than upstream's `lua_gettop(L) > base + 1`, so a 4-argument call lost its player (summon-conditional effects saw `PLAYER_NONE`). Fixed (`IsSetCard` keeps its own handling).

## Round 6/7 merge - full-corpus run

Full corpus, release build, 3 seeds per card, before Z1: mask 33 14169 agree + 11 refused shapes + 1 log divergence (all fixed by Z1); mask 2 3206/3207 (89693655, pointer order); mask 4 3946/3948 (26434972, 25700114, pointer order); masks 65538, 131074, 131076, 262146, 524290 all agree. After Z1 (head efc3ed7): mask 33 full corpus 14199 agree, nothing else. Masks other than 33 are being re-run on the Z1 head. The earlier 2000-card sample sweeps hid the 11 shapes, so sampled agreement is not proof of corpus agreement. Still open: the Set-procedure segfault is unexplained (a race in the oracle was excluded, see Slice X2); a Lua allocation failure raises through Rust frames.

Full-corpus re-run on head efc3ed7 (release, 3 seeds): mask 33 14199 agree; mask 2 3206/3207 (89693655); mask 4 3948/3948; mask 65538 1691/1692 (21501961); masks 131074, 131076, 262146, 524290 all agree. The three non-agreeing rows are the known pointer-order MSG_CARD_HINT cases, which the oracle itself orders by heap address; they agree when run alone (89693655) or are address-dependent (21501961).

## Slice Z2 - Lua allocation failure and `lua_next` traversal (the two FFI gaps left by Slice X2)

- Upstream: `luaL_newstate` = `lua_newstate(l_alloc, NULL)` (`realloc`/`free`, NULL on failure) plus a panic function that prints `PANIC: unprotected error in call to Lua API (...)`, after which Lua calls `abort()`. So an allocation failure is a catchable `not enough memory` error under a script `pcall` (and a script error in an effect operation), and aborts in unprotected core code. No existing test or oracle comparison depends on Lua-level recovery from an out-of-memory in a native.
- Rust now (`script/lua/alloc.rs`, `ffi.rs`): the state is still made by `luaL_newstate` (same panic function, same warning setup) and then gets its allocator replaced with a Rust `lua_Alloc` over the same `realloc`/`free` that also counts bytes (`State::with_memory_limit`, `State::memory_used`, doc-hidden test hooks; the few blocks made before the swap are not counted). On failure it returns NULL exactly like `l_alloc` (Lua code under a protected call recovers, as upstream) except while a native (Rust) function is running: `native::run` marks that extent (`InNative`) and every protected call the core makes (`lua_pcallk`, `lua_resume`, `luaL_loadbufferx`, `lua_close` finalizers: wrappers in `ffi.rs`) lifts the mark (`Protected`), because Lua catches the error inside them. An allocation failure with the mark set prints `PANIC: out of memory in Lua while a native function was running ...` and `abort()`s before any longjmp can cross the native's frame. Core code outside natives and outside protected calls has no `errorJmp`, so Lua's own panic path aborts as upstream.
- Differences from upstream, failing path only: an OOM inside a native (and `__gc` natives) aborts instead of being a catchable `not enough memory`, and aborts without Lua's emergency full collection first.
- Finding: in this Lua `string.rep` refuses sizes above INT_MAX before allocating (`resulting string too large`, `MAXSIZE` is `INT_MAX` in lstrlib.c), so `pcall(string.rep, 'x', 1<<40)` gives `false, 'resulting string too large'` in BOTH cores (verified); it does not exercise the allocator. A real failure needs `string.rep('x', 0x7fffffff)` under an address-space limit.
- `for_each_table_or_stack_to` (table arguments, e.g. `Card:IsSetCard({...})`): the keys are first copied, in `lua_next` order, into a scratch table; each key's current value is read raw and a key whose value became nil is skipped, then the closure runs with key at -2 and value at -1 as before. A closure that clears the current key and inserts new keys (rehash) can no longer make `lua_next` raise `invalid key to next` over the Rust frame. Same visits and order as upstream whenever upstream does not fail (updated values of later keys are seen, cleared ones skipped); keys the closure adds are not visited (undefined upstream, where it may raise `invalid key to next`).
- Tests: `script/lua/native.rs` unit tests (traversal survives rewriting, sees changed / skips cleared fields, `pcall` of an allocation failure under a limit is `false, 'not enough memory'` also after a native ran, an unprotected failure is `LuaError::Memory` / a runtime error, an OOM inside a native aborts with SIGABRT and the message (child process)); new `crates/ocg-harness/tests/lua_z2_vs_oracle.rs` (5 tests, oracle compared: the memory scenarios re-run the test binary under `ulimit -v 1800000` so a 2 GiB `string.rep` really fails in both cores; `IsSetCard` with sequence / hash / holey / large tables). Verified: `cargo test --release --workspace`, `cargo test --release -p ocg-harness --features lua-apicheck`, debug `cargo test -p ocg-harness --test script_vs_oracle`: all green.
- Caveats: the memory scenarios need `sh` and a kernel that honours `ulimit -v`; the abort-in-native policy is not oracle-comparable (upstream has no such frames).

Full-corpus re-run on head 1f9b263 (after Z2, release, 3 seeds): mask 33 14199 agree; mask 2 3206/3207 (89693655); mask 4 3947/3948 (25700114); masks 65538, 131074, 131076, 262146, 524290 all agree. The non-agreeing row differs between runs (89693655, 21501961, 25700114, 26434972 take turns), consistent with the oracle's heap-address-dependent MSG_CARD_HINT ordering. Benchmarks after the Z2 allocator swap: baseline 0.95-0.98x, 60 continuous 0.88x, 40 global + auras 0.96-0.97x, chain heavy 0.77x; transcripts identical.

## Slice EMZ - Master Rule 5 / `DUEL_EMZONE` for Special Summon and `MoveToField`

- Removed the three assertions that stopped every MR5 duel: `special_summon` and `special_summon_step` ("the Extra Monster Zone rules are not ported yet") and `MoveToField` ("extra monster zone requests are not ported yet"). The zone counting itself (`get_tofield_count`, `get_useable_count_fromex[_rule4]`, `get_spsummonable_count_fromex[_rule4]`, `get_rule_zone_fromex`, `get_linked_zone`, `check_extra_link`, `get_mzone_limit`) was already ported (Slice 1 of the Link work); what was missing was its use by the processors.
- `get_useable_count` (the Extra Deck dispatch) is now one function, `Duel::useable_count_card`, and replaces `useable_count_other` at the upstream call sites that pass a card: `MoveToField` step 0, `SpSummonStep` step 0, `card::is_can_be_special_summoned`, the special-summon-procedure filter (`filter_spsummon_procedure`) and the control-change check. Before, a card from the Extra Deck was counted with the main-zone rule and the Extra Monster Zone bits of the `MSG_SELECT_PLACE` mask were blocked where the C core offers them (the 24 `MSG_SELECT_PLACE` divergences of the first ocg-diff run).
- `MoveToField` step 0: the `zone & 0x60` request (without `rule`) adds each free Extra Monster Zone to the count and clears its bit in the mask; `Unit::MoveToField` has the new `rule` field, set by the summon-procedure callers (`SpSummonRule`, `SpSummonRuleGroup`). Special Summons now pass `LOCATION_REASON::SPSUMMON` (`move_to_field_spsummon`) instead of 0, which only matters for `EFFECT_MUST_USE_MZONE` forced-zone callbacks (they received `CONTROL` before).
- `SpSummonStep` step 1 with a group (`Duel.SpecialSummon(group, ...)`): the Extra Deck / main zone split (`ct1`, `ct2`, `zone &= flag1/flag2`, the `~0x60` rule when the zone was not requested) as upstream.
- Not ported here: `EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE` (its effect shape is refused by the effect gate, so it cannot be tested; the zone prompt always goes to the summoning player), `Duel.MoveToField` to `LOCATION_EMZONE`/`MMZONE`/`STZONE` (`api.rs`), `DUEL_CANNOT_SUMMON_OATH_OLD` (MR3/MR4 only).
- Tests: `crates/ocg-harness/tests/emz_vs_oracle.rs`, 12 scenarios at MR5 and at the EMZ-only flags, each a Normal Spell summoning from the Extra Deck / hand / a group: free Extra Monster Zones, a Link marker pointing into the main zone, the extra-link rule, the opponent's mirrored zone, `zone` 0x20/0x40/0x60/0x61/0x7f, group and step summons, `EFFECT_MAX_MZONE` and `EFFECT_MUST_USE_MZONE`, and every count native. 10 of the 12 fail on the previous port (assertion, or a different zone mask); all pass now. `common/mod.rs` gained the response marker `[0xfd, which]` (answer a zone or position prompt with the oracle's first / last / first Extra Monster Zone free zone).
- Pre-existing failure, unrelated: `coverage_w2_vs_oracle::debug_card_to_string_wrapper_matches_the_oracle` (Lua stack unbalanced in `Debug.CardToString`), fails identically on master.

## Slice DIV - behavioural divergences found by `ocg-diff` (client-path differential, yugioh repo)

Four causes, each with a scenario in `crates/ocg-harness/tests/div_vs_oracle.rs` that fails before the fix and agrees after it:

- `SolveChain` step 5 (C `Processors::SolveChain` after `chain_solving = false`): the `delayed_continuous_tp/ntp` lists (continuous effects with `EFFECT_FLAG_DELAY` raised while a chain link resolves, or while a continuous effect resolves) were filled but nothing started them. Missing `MSG_ADD_COUNTER` (Mythical Beast Jackal King, Cerberus, Master Cerberus, Duston Mop), `MSG_RECOVER` (Solemn Wishes, Extra Net's draw), `MSG_DAMAGE` (the Time Wizard / Malefic World reports were this) all came from it.
- `DiscardDeck` ignored `destination_redirect`: Different Dimension Ground / Macro Cosmos now banish a milled card; step 1 handles hand, deck, Graveyard and banished destinations (events, resets, hint effects) like C.
- `is_can_be_flip_summoned` lacked `announce_count > 0`: a monster that attacked and was then turned face-down (Ghostrick Skeleton, Dark Blade, Odd-Eyes Phantasma Dragon, Rescue-ACE Preventer reports) was listed as repositionable in `MSG_SELECT_IDLECMD`.
- `effect::is_activateable` (activate branch): Counter Traps are exempt from the Damage Step / damage calculation restriction (`!(handler->data.type & TYPE_COUNTER)`); Solemn Strike was not offered in response to a Graveyard trigger chained in the Damage Step (Evening Twilight Knight report: empty `MSG_SELECT_CHAIN`).
- Harness: response marker `[0xfe]` in `tests/common/mod.rs` (pass chain windows until another prompt).
- Not port bugs: `MSG_CARD_HINT` order after a deck shuffle / `shuffle_hand` (Chiron the Mage, Ext Ryzeal, Ghost Knight of Jackal, The Transmigration Prophecy reports): C walks `card::indexer`, an `unordered_map` keyed by pointer (see slice 62).
- Still not ported (seen as gates by `ocg-diff`): `EFFECT_UNION_STATUS` (code 347), effect code 649, `EFFECT_CANNOT_DRAW`, a type 0x0 / code 0 shape and a type 0x4 / code 141 shape; `check_unique_onfield` in `is_can_be_flip_summoned`; `STATUS_FORBIDDEN`.

## Wave 2 - remaining divergences from `ocg-diff` (branch `wave2`, tests in `crates/ocg-harness/tests/wave2_vs_oracle.rs`)

Each fix has a differential scenario that fails without it (checked by stashing `crates/ocgcore`) and passes with it.

- `card::filter_effect(.., sort = TRUE)` sorts the whole effect set by effect id, not per code: `get_level`/`get_rank`/`get_code`/type/attribute/scale read several codes into one set (`UPDATE_LEVEL`, `CHANGE_LEVEL`, `CHANGE_LEVEL_FINAL`), so a later UPDATE after a CHANGE counts. New `card_filter_effects(card, &[(code, sort)])` (E Stranger Big Bang / King's Knight, pool193).
- Equip-type `EFFECT_SELF_DESTROY` (`EFFECT_TYPE_EQUIP`) passes the gate and runs the self-destroy adjustment on the equip card (Explossum).
- `move_card` redirects a Pendulum Monster to the Extra Deck only when `is_capable_send_to_extra` allows it (Symphonic Warrior Rockks, pool196); otherwise it goes to the Graveyard.
- `field::get_chain(0)` is the newest `continuous_chain` link while a continuous (replace) effect runs: `SetTargetCard`, `SelectTarget`, `GetFirstTarget`, `GetTargetCards` work inside `EFFECT_DESTROY_REPLACE` and friends; `SetTargetCard(group)` clears the container first (Muckraker From the Underworld, pool0/pool129).
- `Card.RegisterEffect` honours the `temp_card` owner and drops a non-forced registration when the card is immune to the reason effect (`reseted_effects`) (Dragunity Draft, pool90).
- `summon.pzone`: a Pendulum Special Summoned from the Pendulum Zone answers `IsSummonLocation(LOCATION_PZONE)` (Abyss Actor - Liberty Dramatist, pool139 seed 1200); `Debug.PreSummon` takes the 5th `pzone` argument.
- `Card.AddCounter` returns false when the card is immune to the reason effect (`is_affect_by_effect(core.reason_effect)`) (Maiden in Love).
- `field::check_event_c` (`Card.CheckActivateEffect`) runs the condition, cost and target of the checked effect with `core.reason_effect` as its `e` argument (upstream calls `peffect->is_activate_ready(core.reason_effect, ..)`); Traptrix Rafflesia no longer sees Traptrix Holeutea's Activate effect as activatable (`e:IsHasType(EFFECT_TYPE_ACTIVATE)` is false for the running ignition effect).
- `Duel.RockPaperScissors()` repeat defaults to true (`lua_get<bool, true>`); Transmission Gear loops on a tie like C. Every other `lua_get<bool, true>` default in `libduel.cpp`/`libcard.cpp` was compared with its Rust native: all already default to true.

- Gate: the Pendulum Scale `EFFECT_TYPE_ACTIVATE` effect (type 0x1a, code `EVENT_FREE_CHAIN`) is admitted on any monster handler, not only Pendulum Monsters: `Card.CopyEffect` of a Pendulum Monster puts the copy on a non-Pendulum one (Neo-Spacian Dark Panther; speed 0, range Hand, inert on the field).
- `AttackDisable` (`Duel.NegateAttack`) returns false while `core.effect_damage_step != 0` (a Damage Step started by `Duel.CalculateDamage`).
- Not changed: `save_lp_cost`/`restore_lp_cost` are empty in C; `core.summon_depth` (nested Normal Summon: `Summon` steps 0/8/10) is still unported and no game reached it; the PhaseEvent step 26 clearing (91852d7) has no discriminating differential scenario (seven designs reverted-fix tested, all identical in both cores).
- Census `--each` over all 13,851 admitted cards (3 copies, MR5): no Lua error, one gate shape (Dark Panther, fixed), one `expect("attacking")` assert in `BattleCommand` step 9 (nested `Duel.ForceAttack` battle clears `core.attacker`; upstream dereferences null there, so there is nothing to match). The remaining `not ported yet` script errors are unreachable from admitted cards.

Results (`ocg-diff --pool 200 --games 1 --raw`, the 13,851-card cache; "before" is the build at the start of the wave for seeds 300/600/900 and the build after the Pendulum/Muckraker fixes for seeds 1500/1800): seed 300 198 identical / 1 diverged / 1 selfcheck -> 200 / 0 / 0; seed 600 195/2/3 -> 196/0/4; seed 900 191/3/6 -> 198/0/2; seed 1200 -> 196/0/4; seed 1500 195/2/3 -> 197/0/3; seed 1800 197/1/2 -> 200/0/0; seed 2100 198/0/2. Pool 60 seed 1000: 60/60 identical; pool 100 seed 5000: 99 identical, 1 selfcheck. The remaining `selfcheck` games are C-vs-C disagreements (the `MSG_CARD_HINT` removal order of the pointer-keyed `card::indexer`), not port work.

Not reproducible from the census ids (pool differs from the census run, 13,851 vs 14,114 admitted cards) and found fine in single-card probes plus the sweeps above: pool39 Junk Collector, pool72 Blooming of the Darkest Rose, pool139 Meklord, pool16 Jurrac Aeolo, pool136 Gagaku-P.U.N.K. Wa Gon.

## Wave 4 (branch `port-wave4`, tests in `crates/ocg-harness/tests/wave4_vs_oracle.rs`)

- `core.summon_depth` (upstream edo9300 e7f3e9b4): `SummonRule` step 0 raises it (and clears `summon_cancelable` when it was already non-zero), steps 5 (early exits), 8 and 10 (Gemini) lower it, and a Summon nested in another one (started from a summon procedure's operation) returns at step 8 / 10 without placing the card, counting the summon or raising events. Port: `Duel::summon_depth_enter`, `core.summon_depth`. Test `a_summon_inside_a_summon_procedure_operation_is_nested` fails without the counter (the inner Summon was carried out in full).
- Link effects: `card::get_link` (`EFFECT_UPDATE_LINK`, `CHANGE_LINK`, `CHANGE_LINK_FINAL`, floor of 1, `temp.link` guard, assume 9) and `card::get_link_marker` (`ADD`/`REMOVE`/`CHANGE_LINKMARKER`, rotation in defense position, assume 10) are now `Duel::card_get_link` / `card_get_link_marker`; the card query (`QUERY_LINK`), the chain triggering state, `card_linked_zone` and the Lua natives (`GetLink`, `GetLinkMarker`, `IsLink`, `IsLinkBelow/Above`, `IsLinkMarker`) use them. They previously returned the data values and the gate refused these codes. The gate admits the six codes on cards and as global auras. Test `link_rating_and_markers_follow_their_effects`.
- `EFFECT_DARKNESS_HIDE`: `QUERY_IS_HIDDEN` is `is_affected_by_effect(EFFECT_DARKNESS_HIDE)` (was always 0); gate admits it (single, field aura). Test `darkness_hide_sets_the_hidden_flag_of_the_query` (the harness compares the location queries).
- `EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE` in `MoveToField` step 0 (Summon / SpSummon / Set reasons): each available player effect whose operation accepts hands the `MSG_SELECT_PLACE` to the other player and spends a use; the gate admits the code. Test `oppo_chooses_spsummon_zone_hands_the_zone_prompt_over` (fails without the processor change: different `MSG_SELECT_PLACE` player).
- Already ported, only untested before; now covered and agreeing with the oracle (no fix needed): `EFFECT_IMMUNE_EFFECT` (single and aura, value function, cached `immune_effect` refreshed on adjust: `IsImmuneToEffect`, `IsCanBeDisabledByEffect`, Destroy/AddCounter), `EFFECT_DECREASE_TRIBUTE` / `_SET` (`GetTributeRequirement`, `IsSummonable`, `IsMSetable`, plain vs count-limited), `EFFECT_CHANGE_ENVIRONMENT` (`GetEnvironment`, `IsEnvironment`), `EFFECT_CANNOT_PLACE_COUNTER` (`IsCanAddCounter`, `AddCounter`, `Duel.IsCanAddCounter`). The `Option`-returning DuelAccess methods behind the "... effects are not ported yet" script errors in `script/card.rs` / `script/duel.rs` always return `Some` now; those error strings are dead code.
- PhaseEvent step 26 (91852d7): discriminating scenario found. An `EVENT_ADJUST` continuous effect raises a custom event during the 1st/2nd/3rd adjust of the duel (the adjust passes at the end of the draw and standby phase); the event stays in `instant_event` after its continuous effect ran. A Main Phase 1 `EVENT_PHASE_START` effect calls `Duel.CheckEvent`: oracle false, port without the step 26 clearing true (the log lines differ at call 3 for raise_on 1, 2 and 3; verified by reverting the fix). Test `phase_event_step_26_discards_the_events_still_pending_when_a_phase_ends`.
- Method for item (2): every `EFFECT_*` name used in `oracle/*.cpp` was checked for any non-constant, non-gate use in `crates/ocgcore/src`; the only codes with no port use were the six link codes, `EFFECT_DARKNESS_HIDE` and `EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE` (all ported above). Codes the C++ never reads (`EFFECT_MUST_BE_ATTACKED`, `EFFECT_SCRAP_CHIMERA`, `EFFECT_TUNE_MAGICIAN_X`) have no behaviour to port.
- Still not ported (asserts / script errors that remain): `EFFECT_BECOME_LINKED_ZONE` (card_link.rs), `EFFECT_FLAG2_FORCE_ACTIVATE_LOCATION`, activating into the monster zone (chain.rs), `DUEL_1_FACEUP_FIELD`, `DUEL_CANNOT_SUMMON_OATH_OLD`, `DUEL_6_STEP_BATLLE_STEP`, oath count codes on procedures, the obsolete ignition priority *(resolved below)*, `Duel.Readjust` after the fourth call, `Duel.MoveToField` to pendulum/main/extra/spell-trap zone constants, `CopyEffect`/`ReplaceEffect` of cards whose script is not loaded, and the summon-context arguments of some getters. Not run: ocg-diff sweeps.
- Workspace note: this worktree has `corpus`, `oracle/build` and `lua/src` symlinked to the main checkout (not committed; `lua/src` shows as modified because git sees a symlink where the submodule is).

## Wave 5 (branch `port-wave5`, tests in `crates/ocg-harness/tests/wave5_vs_oracle.rs`)

Ported (each has a vs-oracle scenario; the former assert / script error is gone):
- `EFFECT_BECOME_LINKED_ZONE` in `field::get_linked_zone` (not `actually_linked`): each available aura's value adds `(value >> (16 * player)) & 0x7f`; the gate admits the code as an aura.
- `Duel.Readjust` from the fourth call per handler: `send_to(handler, nullptr, REASON_RULE, reason_player, PLAYER_NONE, LOCATION_GRAVE, 0, POS_FACEUP)` and the native yields (`lua_readjust` returns whether it queued the move).
- `DUEL_1_FACEUP_FIELD`: `MoveToField` step 0 destroys (REASON_RULE) instead of sending the old Field Spell to the Graveyard; the chain-link resolution disables the opponent's face-up Field Spell when a Field Spell activation starts to resolve (step 2) and destroys it when the link is done.
- `DUEL_6_STEP_BATLLE_STEP` in `BattleCommand`: the windows 40 and 41 open only when triggers are pending (`core.prev_point_event_had_trigger`), and the window 45 / `break_effect` after the damage calculation (step 30). `DUEL_SINGLE_CHAIN_IN_DAMAGE_SUBSTEP` is still asserted (not requested).
- Oath count codes on summon procedures: the negated-summon paths of `SummonRule`, `SpSummonRule` and the group procedure give the `EFFECT_COUNT_CODE_OATH` count back (`dec_oath_procedure_count`). The test uses an ignition effect that shares the count code to make the counter visible.
- `Duel.MoveToField` with `LOCATION_PZONE`, `FZONE`, `MMZONE`, `STZONE`, `EMZONE`: `Duel::move_to_field_symbolic` is `field::move_to_field` (early exits compare the destination as given, the zone mask is a `uint8_t`, the symbolic zones fix the mask). The old special cases in `move_to_field_lua` are gone.
- `EFFECT_FLAG2_FORCE_ACTIVATE_LOCATION` and activating into the Monster Zone: `AddChain` step 1 now follows the C++ (zone, `loc` = effect value / Pendulum Zone / Field Zone from the hand, `MoveToField` with POS_FACEUP_ATTACK for the Monster Zone); `is_activateable` counts free Monster Zones. Behaviour change: a Field Spell activated from a place other than the hand now goes to the Spell/Trap Zone with zone 0xff like upstream (before: always the Field Zone). A value of 0 ends the step without activating; the oracle then loops forever, so there is no test for it.
- `CopyEffect` / `ReplaceEffect` of a card whose script is not loaded: `call_code_function` creates the class and reads `c<code>.lua` (`Duel::ensure_card_class`); a missing script logs the upstream error and the copy still counts.
- Summon-context getter arguments: nothing was unported: every getter already took them (the refusing macro argument was always false and is removed). `getters_take_summon_context_arguments` agrees with the oracle.

Not changed: the obsolete ignition priority (`DUEL_OCG_OBSOLETE_IGNITION`, `DUEL_TCG_FAST_EFFECT_IGNITION`) was not in this wave's list and is still asserted. *(Ported in the "closing the remaining gaps" slice below.)*

Known environment failure (also at wave 4 HEAD, not caused by wave 5): `coverage_w2_vs_oracle::debug_card_to_string_wrapper_matches_the_oracle` ("native function left the Lua stack unbalanced") with the Lua checkout symlinked from the main worktree.


ocg-diff sweeps against the Rust backend (`--games 1` per deck pair; selfcheck = the C core disagrees with itself, noise):

| sweep | games | identical | gated | diverged | selfcheck |
|---|---|---|---|---|---|
| pool 200 seed 300 | 200 | 198 | 0 | 0 | 2 |
| pool 200 seed 900 | 200 | 194 | 0 | 1 | 5 |
| pool 200 seed 1500 | 200 | 194 | 0 | 0 | 6 |
| pool 200 seed 5000 | 200 | 196 | 0 | 0 | 4 |
| pool 100 seed 5000 | 100 | 99 | 0 | 0 | 1 |
| pool 80 seed 2000 `--flags 0` | 80 | 79 | 0 | 0 | 1 |

The one divergence (seed 900, pool150 vs pool151, Steel-Stringed Sacrifice) is C-vs-C noise: replayed with `OCG_DIFF_ONLY` it came out selfcheck every time (the C core itself differed from the C core, once at the same token); a real-card scenario with the card agrees with the oracle. No real divergence in the six sweeps.

## Slice: the remaining card gaps

Every official, pre-release, pre-errata and Skill script of the corpus now loads, and none of the Skill cards or the cards below stops a duel in random play. No oracle: read from the upstream source. Tests: `card_gap_tests.rs`.

- `Duel.SendtoDeck(c, p, -2, r)` takes the card out of the game (`send_to` with destination 0). It used to put the card in the Deck.
- Skill cards: `EVENT_STARTUP` listened to from the Deck, activation of a card with the Skill type bit, script markers whose code is a 300,000,000+ id, global ignition effects, global `EFFECT_DEFENSE_ATTACK`.
- Command Duel 11, 12, 13, JP2: activation of a Spell with the Token type bit.
- `EVENT_DESTROYED` listened to from the Deck (Dark Paladin - Wave-Motion); single `EFFECT_CANNOT_TURN_SET` (Ghostrick Master Alucard) and `EFFECT_TO_DECK_REDIRECT` (Madolche Chateau); a single continuous effect given to a player (Basiltrice).
- Single continuous effects of a card on `EVENT_MSET` and `EVENT_SPSUMMON_NEGATED` (Soul Crossing, Turbo-Tainted Hot Rod GT19, Speedroid Maliciousmagnet) are accepted and never run: upstream raises both events for the group only.
- The idle command on a face-down Attack Position monster asks for the new position.
- `Debug.AddCard`: the zone aliases, a material for the card of an occupied zone, and a face-up Pendulum Monster stays in the Extra Deck.
- Still refused: a start on `LOCATION_OVERLAY` or 0 in `Duel::new_card`. Upstream accepts it and leaves the card in no zone. *(Resolved below.)*

## Slice: closing the remaining gaps

Work following the audit of what is still missing (unported behaviour, verification gaps, plan phases 9/10). One entry per change; the standing gate for all of it is `cargo test --release --workspace`, `duelbench golden check` (re-recorded only for intended behaviour changes) and a `duelbench deck` performance comparison.

- `Duel::new_card` accepts a start on `LOCATION_OVERLAY` or 0 (and any other single location `is_location_useable` allows) like upstream `OCG_DuelNewCard`: the card is created and controlled but joins no zone list. The location whitelist error is gone; `field::add_card`'s unreachable arm became the upstream no-case. Test: `a_card_can_start_in_a_location_without_a_list`. Golden transcripts unchanged.
- `devenv.nix` gains `clippy` and `valgrind` (tooling for the verification gaps below).
- `DUEL_SINGLE_CHAIN_IN_DAMAGE_SUBSTEP` is ported: it was asserted in `BattleCommand`; upstream passes it as the `skip_new` of the six PointEvents inside the Damage Step (windows 40, 41, 42, 45 and the two 43 sites), which suppresses the activation window that follows a chain resolving in a substep (Goat Format). The `skip_new` machinery of `PointEvent`/`SolveChain` was already ported; the flag is now wired to those sites. The `record.rs` restore test that used the refused `LOCATION_OVERLAY` now uses the sequence-range errors. Test: `the_single_chain_damage_step_flag_runs_the_battle_either_way`. Golden transcripts unchanged.
- `ocgcore-wasm` sets `doctest = false`: it has no doctestable examples and rustdoc under `-Zbuild-std` fails to resolve the `ocgcore` extern for the doctest runner (E0463). The Emscripten build and its 3 ABI tests pass; the freestanding build and its node test script pass.
- The obsolete-ignition rulings are ported: `PointEvent` step 8 (`DUEL_OCG_OBSOLETE_IGNITION`: an ignition effect becomes a free-chain candidate after a chain end or a summon the turn player caused; `DUEL_TCG_FAST_EFFECT_IGNITION`: after any point event with an empty chain) fills `ignition_priority_chains` through the same chainable/activateable checks upstream applies, and `QuickEffect` step 2 swaps those chains to the head of the activation window (upstream `core.select_chains.swap(core.ignition_priority_chains)`). Both were refused up front (`process` and `QuickStep::Gate`); the refusals are gone. As upstream, the ruling re-offers the effect after every chain end, so one activation does not end the offering. Test: `an_ignition_effect_is_a_free_chain_candidate_under_its_flags` (both flags). Golden transcripts unchanged; `duelbench deck` timings within run-to-run noise of the baseline.
- `devenv.nix` gains `rustfmt` (same gap as clippy: the profile toolchain ships neither).
- The devenv toolchain is now fenix's `latest.toolchain` (pinned flake input in `devenv.yaml`, replacing the nixpkgs `clippy` / `rustfmt` above): those are built against a different rustc than the profile toolchain, so mixing them fails with E0460. One self-consistent nightly (cargo, clippy, rustfmt, miri) makes the linting and Miri runs AGENTS.md asks for reproducible. `cargo fmt --all -- --check` passes; a whole-workspace clippy shows only the pre-existing pedantic warnings, no errors.
- A `fuzz/` crate (outside the workspace, own lockfile) fuzzes `DuelRecord::decode`: the record reader is a pure bytes-to-`Result` function, so arbitrary bytes must never panic or read out of bounds. Target `fuzz/fuzz_targets/decode_record.rs`; run with `cargo +nightly fuzz run decode_record` (see `fuzz/README.md`).
- Full-corpus probe audit: `TYPED=1 PSEEDS=2 CAP=300 duelbench probe all` over all 13,456 corpus cards (2 seeds each) finishes exit 0 with every card `ok 2/2` and zero refusal reasons. The gate refuses nothing the corpus exercises; the recorded `golden/audit.txt` baseline is reproduced exactly (the only difference is the new run's final `OK:` summary line). This closes the last scoping question for the remaining gaps: no further effect shape needs porting to satisfy the corpus.
- `docs/MIGRATION.md` maps the upstream C API (`OCG_*`) to the Rust core: the three ways to drive a duel (typed protocol, the byte API behind the `byte-api` feature, the C ABI wasm shim), creating a duel, the message loop, queries, save/restore (`DuelRecord`) and the known behaviour differences (the gate, pointer-ordered hints, the C++ out-of-bounds queries). The README links to it.
- CI gains a `wasm` job that builds and tests the wasm target on every push/PR: the nightly rustup toolchain with the `wasm32-unknown-emscripten` target and `rust-src`, `emscripten-core/setup-emsdk` at the same version the devenv carries (6.0.9 — the embedded Lua is C, so cc-rs needs emcc and rustc links through it), and `RUST_LIB_SRC` pointed at the toolchain's own rust sources so no nix is needed. Validated locally: the script passes with the toolchain sources and emcc on PATH and fails cleanly without emcc.
- Memory check over all five golden decks (`duelbench deck`, release binary, `valgrind --leak-check=full --errors-for-leak-kinds=definite,indirect --error-exitcode=42`): 0 errors and no leaks on goat, branded, dracotail, phantom-knights and sky-striker. The one pre-suppression error on every deck is mimalloc's own process init (`_mi_auto_process_init` → `_mi_prim_mem_init` → `_mi_strnstr` → `_mi_strnlen`, all before `main`) reading uninitialised env/proc data; `tools/valgrind/mimalloc.supp` suppresses exactly that. Note the full-stack form with the `Memcheck:Cond` kind line is required: `fun:`-only entries do not match this error.
- Miri subset over the pure-Rust modules (`cargo miri test -p ocgcore --lib` filtered to `card::`, `field::`, `message::` (also matching `protocol_wire::`), `rng::`, `types::`, `wire::`): 27 tests, 0 failures, `-Zmiri-strict-provenance`, on the fenix nightly (rustc 1.103.0-nightly bd0fb336e), ~67 min. The `Duel`-creating tests stay excluded (`#[cfg_attr(miri, ignore)]` — Miri cannot execute the C Lua library).
