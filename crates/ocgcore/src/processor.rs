//! The processor: a stack of units, each a small step machine.
//!
//! Upstream: `field::process()` (`processor_visit.cpp`) and the handlers in `processor.cpp`,
//! `operations.cpp`, `playerop.cpp`. Step numbers are kept as in the C++ so that traces can be
//! compared.
//!
//! Only the effect-free path exists so far: event raising is elided (no effects can exist, see
//! `BuildError::ScriptedCard`), so units whose only job is to look for triggered effects
//! (`PointEvent`, `PhaseEvent`, `RefreshRelay`, `Adjust`) are not emplaced.

// The generated constants are `u64`; the values used here are small flags and message ids that
// fit the narrower wire fields they are written to.
#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]

/// Declares the named states of a unit's step machine. Variants are in step order; a step number past the last one
/// is the last variant (upstream's `default:` arm), and `Flow::goto` jumps to a state by name.
macro_rules! steps {
    ($(#[$meta:meta])* $name:ident { $($variant:ident $(= $n:literal)?),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum $name {
            $($variant $(= $n)?),+
        }

        impl Step for $name {
            const ALL: &'static [Self] = &[$(Self::$variant),+];

            fn index(self) -> u16 {
                self as u16
            }
        }
    };
}

/// A unit's named states, see `steps!`.
pub(crate) trait Step: Copy + 'static {
    /// Every state, in step order.
    const ALL: &'static [Self];

    /// The step number of this state.
    fn index(self) -> u16;

    /// The state at numeric `step`; a number no state has is the last state (the `default:` arm).
    fn at(step: u16) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|s| s.index() == step)
            .unwrap_or(Self::ALL[Self::ALL.len() - 1])
    }
}

mod battle;
mod cards;
mod control;
mod destroy;
mod hand_place;
pub(crate) mod restrict;
pub(crate) use cards::{sum_selection_ok, ReturnCards, SendToParam};
mod ops;
pub(crate) use ops::is_declarable as is_declarable_card;
mod spsummon;
mod summon;
mod trigger;

use std::collections::VecDeque;

use crate::api::Duel;
use crate::card::CardId;
use crate::field::{HAND, MZONE};
use crate::types::constants as c;
use crate::types::Player;
use crate::wire::{push_frame, Writer};

/// `TIMING_*` hint bits. Upstream: `field.h`.
pub(crate) mod timing {
    pub const DRAW_PHASE: u32 = 0x1;
    pub const STANDBY_PHASE: u32 = 0x2;
    pub const BATTLE_START: u32 = 0x8;
    pub const BATTLE_END: u32 = 0x10;
    pub const ATTACK: u32 = 0x1000;
    pub const DAMAGE: u32 = 0x2_0000;
    pub const RECOVER: u32 = 0x4_0000;
    pub const DESTROY: u32 = 0x8_0000;
    pub const BATTLE_PHASE: u32 = 0x100_0000;
    pub const BATTLED: u32 = 0x800_0000;
    pub const BATTLE_STEP_END: u32 = 0x400_0000;
    pub const MAIN_END: u32 = 0x4;
    pub const END_PHASE: u32 = 0x20;
    pub const DAMAGE_STEP: u32 = 0x2000;
    pub const DAMAGE_CAL: u32 = 0x4000;
    pub const SSET: u32 = 0x400;
    pub const EQUIP: u32 = 0x200_0000;
    pub const TOGRAVE: u32 = 0x80_0000;
    pub const SUMMON: u32 = 0x40;
    pub const MSET: u32 = 0x200;
    pub const FLIPSUMMON: u32 = 0x100;
    pub const SPSUMMON: u32 = 0x80;
    pub const POS_CHANGE: u32 = 0x800;
    pub const DRAW: u32 = 0x10000;
    pub const TOHAND: u32 = 0x20_0000;
    pub const REMOVE: u32 = 0x10_0000;
    pub const TODECK: u32 = 0x40_0000;
    pub const CHAIN_END: u32 = 0x8000;
}

/// What `Duel::process` reports. Upstream: `OCG_DuelStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The duel is over.
    End,
    /// A prompt was produced; call `respond`, then `process` again.
    Awaiting,
    /// More work is queued; messages may have been produced.
    Continue,
}

/// One processor unit. Upstream: the `Processors::*` types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unit {
    Startup,
    Turn {
        turn_player: Player,
        has_performed_second_battle_phase: bool,
    },
    Draw {
        player: Player,
        count: u32,
        reason: u32,
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
        drawn_set: Vec<CardId>,
    },
    IdleCommand {
        phase_to_change_to: u32,
        /// Upstream: `card_to_reposition`, the face-down attack monster whose new position is being asked.
        card_to_reposition: Option<CardId>,
    },
    SelectIdleCmd {
        player: Player,
    },
    PhaseEvent {
        phase: u32,
        is_opponent: bool,
        priority_passed: bool,
    },
    PointEvent {
        skip_trigger: bool,
        skip_freechain: bool,
        skip_new: bool,
    },
    QuickEffect {
        skip_freechain: bool,
        priority_player: Player,
        is_opponent: bool,
    },
    SelectChain {
        player: Player,
        spe_count: u8,
        forced: bool,
    },
    SelectEffectYesNo {
        player: Player,
        description: u64,
        card: CardId,
    },
    SelectYesNo {
        player: Player,
        description: u64,
    },
    /// `Duel.SelectOption` (the options are in `core.selection.select_options`).
    SelectOption {
        player: Player,
    },
    /// `Processors::SortCard` over `core.selection.select_cards`.
    SortCard {
        player: Player,
        is_chain: bool,
    },
    /// `Processors::SortChain`: orders `core.chains.tpchain` / `core.chains.ntpchain` through a `SortCard` prompt.
    SortChain {
        player: Player,
    },
    /// `Processors::SelectFusion` (`Duel.SelectFusionMaterial`).
    SelectFusion {
        player: Player,
        fusion_materials: Option<crate::ids::GroupId>,
        chkf: u64,
        forced_materials: Option<crate::ids::GroupId>,
        card: CardId,
    },
    /// Upstream: `Processors::RefreshRelay`: a relay duelist who was replaced hands over to the next one.
    RefreshRelay,
    /// `Duel.AnnounceRace` / `AnnounceAttribute` (`bool` selects the attribute form).
    AnnounceMask {
        player: Player,
        count: u8,
        available: u64,
        attribute: bool,
    },
    /// `Duel.AnnounceNumber` over `core.selection.select_options`.
    AnnounceNumber {
        player: Player,
    },
    /// `Duel.RockPaperScissors`: `asking` is the player the current prompt waits for.
    RockPaperScissors {
        repeat: bool,
        hand0: u8,
        asking: Player,
    },
    /// `Duel.AnnounceCard` over the opcode list in `core.selection.select_options`.
    AnnounceCard {
        player: Player,
    },
    /// `Duel.Overlay`: attaches `materials` to `target`.
    RemoveOverlay {
        reason: u32,
        group: Option<Vec<CardId>>,
        rplayer: u8,
        own: bool,
        oppo: bool,
        min: u16,
        max: u16,
        used_replace: bool,
        replaced: i32,
    },
    AttackDisable,
    Equip {
        equip_player: u8,
        equip_card: CardId,
        target: CardId,
        faceup: bool,
        is_step: bool,
    },
    XyzOverlay {
        target: CardId,
        materials: Vec<CardId>,
        send_materials_to_grave: bool,
    },
    /// One pick of a select-or-unselect prompt over `core.selection.select_cards` and `core.selection.unselect_cards`.
    SelectUnselectCard {
        player: Player,
        cancelable: bool,
        min: u16,
        max: u16,
        finishable: bool,
    },
    /// `Duel.SelectReleaseGroup` over `core.selection.release_cards`, `release_cards_ex` and `release_cards_ex_oneof`
    /// (`must` is upstream's `must_choose_one`, `extra_release_nonsum_effect` the `EFFECT_EXTRA_RELEASE_NONSUM` effect of the chosen one-of card).
    SelectRelease {
        player: Player,
        cancelable: bool,
        min: u16,
        max: u16,
        check_field: bool,
        to_check: Option<CardId>,
        toplayer: u8,
        zone: u32,
        must: Option<Vec<CardId>>,
        extra_release_nonsum_effect: Option<crate::ids::EffectId>,
    },
    /// `Duel.SelectCardsFromCodes` over `core.selection.select_cards_codes`.
    SelectCardCodes {
        player: Player,
        cancelable: bool,
        min: u16,
        max: u16,
    },
    /// `Duel.TossCoin`.
    TossCoin {
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
        player: u8,
        count: u8,
    },
    /// `Duel.TossDice`.
    TossDice {
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
        player: u8,
        count1: u8,
        count2: u8,
    },
    /// `Duel.SortDecktop` / `Duel.SortDeckbottom`.
    SortDeck {
        sort_player: Player,
        target_player: Player,
        count: u16,
        bottom: bool,
    },
    FlipSummon {
        player: Player,
        target: CardId,
    },
    ChangePos {
        targets: Vec<(CardId, u32)>,
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
        enable: bool,
        oppo_selection: bool,
    },
    SummonRule {
        player: Player,
        target: CardId,
        zone: u32,
        ignore_count: bool,
        proc_effect: Option<crate::ids::EffectId>,
        min_tribute: u32,
        extra: Option<crate::ids::EffectId>,
        max_allowed: u32,
    },
    /// Upstream: `Processors::SpSummonRule` (without the `EFFECT_SPSUMMON_PROC_G` steps).
    SpSummonRule {
        sumplayer: u8,
        target: CardId,
        summon_type: u32,
        proc_effect: Option<crate::ids::EffectId>,
        is_mid_chain: bool,
        group: Option<crate::ids::GroupId>,
        it: usize,
    },
    /// Upstream: `Processors::SpSummonRuleGroup` (`Duel.PendulumSummon`, `Duel.ProcedureSummonGroup`).
    SpSummonRuleGroup {
        sumplayer: u8,
        summon_type: u32,
    },
    /// Upstream: `Processors::SpSummon`.
    SpSummon {
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
        targets: crate::ids::GroupId,
        zone: u32,
    },
    /// Upstream: `Processors::SpSummonStep`; `targets` is `None` for `Duel.SpecialSummonStep`.
    SpSummonStep {
        targets: Option<crate::ids::GroupId>,
        target: CardId,
        zone: u32,
    },
    /// Upstream: `Processors::MonsterSet`; `max_allowed` is `max_allowed_tributes`, `extra` the chosen `EFFECT_EXTRA_SET_COUNT`.
    MonsterSet {
        player: Player,
        target: CardId,
        zone: u32,
        ignore_count: bool,
        proc_effect: Option<crate::ids::EffectId>,
        min_tribute: u32,
        extra: Option<crate::ids::EffectId>,
        max_allowed: u32,
    },
    BattleCommand {
        phase_to_change_to: u32,
        is_replaying_attack: bool,
        attack_announce_failed: bool,
        forced_attack: bool,
        forced_attack_done: bool,
        repeat_battle_phase: bool,
        second_battle_phase_is_optional: bool,
    },
    /// `Duel.ForceAttack`: runs a forced attack as its own Battle Phase.
    ForcedBattle {
        backup_phase: u32,
    },
    /// `Duel.CalculateDamage`: a damage step started by an effect.
    DamageStep {
        attacker: Option<CardId>,
        attack_target: Option<CardId>,
        new_attack: bool,
        backup_phase: u32,
    },
    Destroy {
        targets: Vec<CardId>,
        group: Option<crate::ids::GroupId>,
        reason_effect: Option<crate::ids::EffectId>,
        reason: u32,
        reason_player: u8,
    },
    /// Upstream: `Processors::DestroyReplace` (the non-battle form).
    DestroyReplace {
        group: crate::ids::GroupId,
        target: CardId,
        battle: bool,
    },
    /// Upstream: `Processors::SendToReplace`.
    SendToReplace {
        group: crate::ids::GroupId,
        target: CardId,
    },
    /// Upstream: `Processors::OperationReplace`: `target` is `None` for the group form (steps 5 to 8).
    OperationReplace {
        effect: Option<crate::ids::EffectId>,
        group: Option<crate::ids::GroupId>,
        target: Option<CardId>,
        is_destroy: bool,
    },
    /// Upstream: `Processors::Damage` and `Processors::Recover` (`Duel.Damage` / `Duel.Recover`, not the battle path).
    LpChange {
        player: Player,
        amount: u32,
        recover: bool,
        reason: u32,
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
        is_step: bool,
        reflected: bool,
        reason_card: Option<CardId>,
    },
    /// `Duel.PayLPCost` (upstream `Processors::PayLPCost`; `EFFECT_LPCOST_CHANGE`/`REPLACE` are not ported).
    PayLpCost {
        player: Player,
        cost: u32,
    },
    /// `Duel.DiscardHand` after the candidates were stored in `select_cards`.
    DiscardHand {
        player: Player,
        min: u16,
        max: u16,
        reason: u32,
    },
    /// `Card:RemoveCounter` (upstream `Processors::RemoveCounter` with a card; replacement effects are not ported).
    /// With `card: None` it removes from the field's cards (`Duel.RemoveCounter`) after a `SelectCounter`.
    RemoveCounter {
        card: Option<CardId>,
        rplayer: u8,
        own: bool,
        opponent: bool,
        countertype: u16,
        count: u16,
        reason: u32,
    },
    /// `Processors::SelectCounter`: which of the field's cards give up how many counters.
    SelectCounter {
        player: Player,
        countertype: u16,
        count: u16,
        own: bool,
        opponent: bool,
    },
    Adjust,
    /// `Processors::RefreshLoc`: rebuilds the disabled zones, asking for the zones that `EFFECT_DISABLE_FIELD` and the extra-zone
    /// effects leave open. `disfield`, `extra_mzone` and `extra_szone` are upstream's `core.disfield_effects`,
    /// `core.extra_mzone_effects` and `core.extra_szone_effects`.
    RefreshLoc {
        previously_disabled: u32,
        current: Option<crate::ids::EffectId>,
        dis_count: u8,
        disfield: Vec<crate::ids::EffectId>,
        extra_mzone: Vec<crate::ids::EffectId>,
        extra_szone: Vec<crate::ids::EffectId>,
    },
    /// `Processors::TrapMonsterAdjust`: `to_grave` is upstream's `to_grave_set`.
    TrapMonsterAdjust {
        to_grave: Vec<CardId>,
        oppo_selection: bool,
    },
    /// `Processors::SelfDestroy`: destroys the cards of `core.adjust.self_destroy_set` one by one.
    SelfDestroy,
    /// `Processors::SelfToGrave`.
    SelfToGrave,
    /// `Processors::SelfDestroyUnique`.
    SelfDestroyUnique {
        unique_card: CardId,
        playerid: u8,
    },
    SelectBattleCmd {
        player: Player,
    },
    SelectCard {
        player: Player,
        cancelable: bool,
        min: u8,
        max: u8,
    },
    /// `Processors::SelectSum` over `core.selection.select_cards` with the values in `core.selection.sum_params`.
    SelectSum {
        player: Player,
        acc: u32,
        min: i32,
        max: i32,
    },
    SelectTribute {
        player: Player,
        cancelable: bool,
        min: u8,
        max: u8,
        zone: u32,
        target: Option<CardId>,
        toplayer: u8,
        must: Vec<CardId>,
        extra_release_effect: Option<crate::ids::EffectId>,
    },
    SelectTributeP {
        player: Player,
        cancelable: bool,
        min: u8,
        max: u8,
    },
    DiscardDeck {
        player: Player,
        count: u16,
        reason: u32,
    },
    SwapControl {
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
        targets1: Vec<CardId>,
        targets2: Vec<CardId>,
        reset_phase: u16,
        reset_count: u8,
        self_selected_sequence: u8,
        index: usize,
    },
    GetControl {
        reason_effect: Option<crate::ids::EffectId>,
        chose_player: u8,
        targets: Vec<CardId>,
        player: Player,
        reset_phase: u16,
        reset_count: u8,
        zone: u32,
        destroy_set: Vec<CardId>,
        index: usize,
    },
    Release {
        targets: Vec<CardId>,
        group: Option<crate::ids::GroupId>,
        reason_effect: Option<crate::ids::EffectId>,
        reason: u32,
        reason_player: Option<Player>,
    },
    /// Upstream: `Processors::ReleaseReplace`.
    ReleaseReplace {
        group: crate::ids::GroupId,
        target: CardId,
    },
    SendTo {
        targets: Vec<CardId>,
        reason_effect: Option<crate::ids::EffectId>,
        reason: u32,
        reason_player: Option<Player>,
        cv: Vec<CardId>,
        cvit: usize,
        leave_field: Vec<CardId>,
        leave_grave: Vec<CardId>,
        detach: Vec<CardId>,
        selfdes: bool,
        group: Option<crate::ids::GroupId>,
        predirect: Option<crate::ids::EffectId>,
        decktop: [bool; 2],
    },
    SpellSet {
        setplayer: Player,
        toplayer: Player,
        target: CardId,
    },
    /// `Duel.SSet` (upstream `Processors::SpellSetGroup`); `pre_set`, `done`, `used_zones` and `seqs` are
    /// upstream's `core.set_group_*`.
    SpellSetGroup {
        setplayer: Player,
        toplayer: Player,
        targets: Vec<CardId>,
        confirm: bool,
        reason_effect: Option<crate::ids::EffectId>,
        set_cards: Vec<CardId>,
        pre_set: Vec<CardId>,
        done: Vec<CardId>,
        used_zones: u32,
        seqs: Vec<u8>,
    },
    MoveToField {
        target: CardId,
        move_player: Player,
        player: Player,
        location: u8,
        positions: u32,
        enable: bool,
        zone: u32,
        confirm: bool,
        ret: u8,
        location_reason: u32,
        pzone: bool,
        rule: bool,
    },
    SelectPlace {
        player: Player,
        flag: u32,
        count: u8,
        disable_field: bool,
    },
    SelectPosition {
        player: Player,
        code: u32,
        positions: u32,
    },
    AddChain,
    SolveChain {
        skip_trigger: bool,
        skip_freechain: bool,
        skip_new: bool,
    },
    ExecuteCost {
        effect: crate::ids::EffectId,
        player: u8,
    },
    ExecuteOperation {
        effect: crate::ids::EffectId,
        player: u8,
    },
    /// `Duel.Activate`.
    ActivateEffect {
        effect: crate::ids::EffectId,
    },
    ExecuteTarget {
        effect: crate::ids::EffectId,
        player: u8,
    },
    SolveContinuous {
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
    },
}

impl Core {
    /// A fresh `core`: no reason effect, `PLAYER_NONE` as reason player.
    pub(crate) fn new() -> Self {
        Self {
            reason_player: crate::chain::PLAYER_NONE,
            chains: ChainState {
                conti_player: crate::chain::PLAYER_NONE,
                ..ChainState::default()
            },
            adjust: AdjustState {
                win_player: 5,
                ..AdjustState::default()
            },
            triggers: TriggerState {
                nil_event: crate::chain::TEvent {
                    event_player: crate::chain::PLAYER_NONE,
                    reason_player: crate::chain::PLAYER_NONE,
                    ..Default::default()
                },
                ..TriggerState::default()
            },
            ..Self::default()
        }
    }
}

impl Unit {
    /// A fresh `Processors::SendTo`.
    pub(crate) fn send_to(
        targets: Vec<CardId>,
        reason_effect: Option<crate::ids::EffectId>,
        reason: u32,
        reason_player: Option<Player>,
    ) -> Self {
        Self::SendTo {
            targets,
            reason_effect,
            reason,
            reason_player,
            cv: Vec::new(),
            cvit: 0,
            leave_field: Vec::new(),
            leave_grave: Vec::new(),
            detach: Vec::new(),
            selfdes: false,
            group: None,
            predirect: None,
            decktop: [false; 2],
        }
    }

    /// The player a prompt unit asks.
    fn asks(&self) -> Option<Player> {
        match self {
            Self::SelectIdleCmd { player }
            | Self::SelectChain { player, .. }
            | Self::SelectEffectYesNo { player, .. }
            | Self::SelectYesNo { player, .. }
            | Self::SelectOption { player }
            | Self::SortCard { player, .. }
            | Self::AnnounceMask { player, .. }
            | Self::AnnounceNumber { player }
            | Self::RockPaperScissors { asking: player, .. }
            | Self::AnnounceCard { player }
            | Self::SelectUnselectCard { player, .. }
            | Self::SelectCardCodes { player, .. }
            | Self::SelectPlace { player, .. }
            | Self::SelectPosition { player, .. }
            | Self::SelectCard { player, .. }
            | Self::SelectSum { player, .. }
            | Self::SelectCounter { player, .. }
            | Self::SelectBattleCmd { player }
            | Self::SelectTributeP { player, .. } => Some(*player),
            _ => None,
        }
    }

    /// Upstream: `needs_answer`.
    fn needs_answer(&self) -> bool {
        matches!(
            self,
            Self::SelectIdleCmd { .. }
                | Self::SelectChain { .. }
                | Self::SelectEffectYesNo { .. }
                | Self::SelectYesNo { .. }
                | Self::SelectOption { .. }
                | Self::SortCard { .. }
                | Self::AnnounceMask { .. }
                | Self::AnnounceNumber { .. }
                | Self::RockPaperScissors { .. }
                | Self::AnnounceCard { .. }
                | Self::SelectUnselectCard { .. }
                | Self::SelectCardCodes { .. }
                | Self::SelectPlace { .. }
                | Self::SelectPosition { .. }
                | Self::SelectCard { .. }
                | Self::SelectSum { .. }
                | Self::SelectCounter { .. }
                | Self::SelectBattleCmd { .. }
                | Self::SelectTributeP { .. }
        )
    }
}

/// Where a simple prompt unit is: it has not asked yet, or it has asked and handles the answer (the answer handler runs
/// again after a `MSG_RETRY`, so every step from the second on is `Answer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PromptState {
    /// Emit the question.
    Ask,
    /// Check the answer.
    Answer,
}

impl PromptState {
    /// The state of a unit at the numeric `step` the processor counts.
    pub(crate) fn at(step: u16) -> Self {
        if step == 0 {
            Self::Ask
        } else {
            Self::Answer
        }
    }
}

/// The two stages of a unit that does its work, queues events, and finishes once those events have resolved
/// (draw, coin and dice tosses, destroy/send checks and the like).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Do the work and queue the events.
    Run,
    /// The events have resolved: report the result and finish.
    Settle,
}

impl Stage {
    /// The stage of a unit at the numeric `step` the processor counts.
    pub(crate) fn at(step: u16) -> Self {
        if step == 0 {
            Self::Run
        } else {
            Self::Settle
        }
    }
}

/// Where a `RockPaperScissors` unit is. A bad hand retries the question that was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RpsState {
    /// Ask the first player.
    AskFirst,
    /// Take the first player's hand and ask the second.
    TakeFirst,
    /// Take the second player's hand and decide.
    TakeSecond,
}

impl RpsState {
    pub(crate) fn at(step: u16) -> Self {
        match step {
            0 => Self::AskFirst,
            1 => Self::TakeFirst,
            _ => Self::TakeSecond,
        }
    }
}

/// Where a `SelectFusion` unit is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FusionState {
    /// Collect the fusion effects and, if there are several, ask which.
    Collect,
    /// Run the chosen effect's operation.
    Run,
    /// Nothing left to do.
    Finish,
}

impl FusionState {
    pub(crate) fn at(step: u16) -> Self {
        match step {
            0 => Self::Collect,
            1 => Self::Run,
            _ => Self::Finish,
        }
    }
}

/// Where a `SortChain` unit is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortChainState {
    /// Ask for an order of the chain links.
    Ask,
    /// Apply the order that was given.
    Apply,
}

impl SortChainState {
    pub(crate) fn at(step: u16) -> Self {
        if step == 0 {
            Self::Ask
        } else {
            Self::Apply
        }
    }
}

steps! {
    /// `RemoveCounter`: choose how to pay (the counters or a replace effect), take the counters, raise the event.
    RemoveCounter { Plan, Pick, Pay, Raise, Finish }
}

steps! {
    /// `Startup`: raise the startup event, then deal the opening hands.
    StartupStep { Raise, DealHands, Finish }
}

steps! {
    /// `LpChange`: run replace effects, apply the change, report the amount (or 0 when it was replaced).
    LpChangeStep { Begin, Apply, Succeed, Fail }
}

steps! {
    /// `PayLpCost`: offer cost-change effects, then pay.
    PayLpStep { Plan, Pick, Finish }
}

steps! {
    /// `ActivateEffect`: announce the activation, then settle the chain link.
    ActivateEffectStep { Begin, Finish }
}

steps! {
    /// `SwapControl`: pair up the cards, swap each pair (asking for a zone when needed), then report.
    SwapControlStep { Validate, NextPair, TakeZone, Swap, Settle, Succeed, Fail = 10, Finish }
}

steps! {
    /// `GetControl`: filter the targets, take control of each, destroy the ones that must go, report.
    GetControlStep { Filter, Prune, Reset, Loop, Take, Reason, Destroy, Finish }
}

steps! {
    /// `TrapMonsterAdjust`: send Trap Monsters with no free zone to the Graveyard.
    TrapAdjustStep { Begin, Count, AfterSelect, AfterSend, Finish }
}

steps! {
    /// `DestroyReplace`: offer and run destroy-replace effects (per card, per group, and the battle variants).
    DestroyReplaceStep { Check, Confirm, Operate, Pop, Group = 5, GroupCheck, GroupOperate, GroupPop, BattleCheck = 10, BattleApply, BattleCheckB, BattleApplyB, Deferred = 15, DeferredPop, Finish }
}

steps! {
    /// `Destroy`: find substitutes and replacements, then send the survivors to the Graveyard.
    DestroyStep { Begin, Replace, Cancel, Check, Send, BattleBegin = 10, BattleReplace, BattleCancel, Finish }
}

steps! {
    /// `Equip`: check, equip, report.
    EquipStep { Check, Equip, Succeed, Fail }
}

steps! {
    /// `RemoveOverlay`: offer replace effects, choose the materials, send them to the Graveyard.
    RemoveOverlayStep { Plan, Pick, Choose, Send, Report, Finish }
}

steps! {
    /// `XyzOverlay`: detach the materials, then attach them.
    XyzOverlayStep { Detach, Attach }
}

steps! {
    /// `SelectRelease`: choose cards to release.
    SelectReleaseStep { Plan, Choose, Confirm, Settle }
}

steps! {
    /// `SpellSet`: check, move to the field, finish.
    SpellSetStep { Check, Move, Finish }
}

steps! {
    /// `SpellSetGroup`: Set several cards, choosing a zone for each.
    SpellSetGroupStep { Collect, Pick, Record, Place, Commit, Confirm, Count, Raise, Finish }
}

steps! {
    /// `DiscardDeck`.
    DiscardDeckStep { Check, Discard, Finish }
}

steps! {
    /// `Release`: find replacements, then release.
    ReleaseStep { Begin, Replace, Check, Cost, Send, Finish }
}

steps! {
    /// `SelectTribute`.
    SelectTributeStep { Plan, Choose, Confirm, Settle }
}

steps! {
    /// `MoveToField`: pick the zone, place the card.
    MoveToFieldStep { Begin, Choose, Place, Fail = 4, Succeed }
}

steps! {
    /// `SendTo`: find replacements, then move each card and raise the events.
    SendToStep { Begin, Replace, Check, Disable, Order, Next, Verify, Zone, Move, DeckTop, Events, Report, Finish }
}

steps! {
    /// `SpSummonStep`.
    SpSummonSingleStep { Check, Cost, Move, Succeed, Fail = 5, Finish }
}

steps! {
    /// `SpSummon`: summon a group.
    SpSummonStep { Plan, Prune, Announce, Events, Raise, Report }
}

steps! {
    /// `SpSummonRuleGroup`.
    SpSummonRuleGroupStep { Choose, Run, Finish }
}

steps! {
    /// `FlipSummon`.
    FlipSummonStep { Check, Count, Negated, Resolve, Counter, Finish }
}

steps! {
    /// `TossCoin` and `TossDice`. `Chosen` follows `Toss` when an effect chose the results; it then goes to `Settle`.
    TossStep { Toss, Settle, Chosen }
}

steps! {
    /// `ChangePosition`.
    ChangePosStep { Filter, Ask, Collect, Repeat, Apply, Finish }
}

steps! {
    /// `MonsterSet`.
    MonsterSetStep { Check, Extras, Choice, Tributes, Confirm, Release, Procedure, Run, Break, Place, Control, Finish }
}

steps! {
    /// `ForcedBattle`.
    ForcedBattleStep { Begin, Finish }
}

steps! {
    /// `DamageStep`.
    DamageStepStep { Begin, Calc, Damage, Finish }
}

steps! {
    /// `SelfDestroyUnique`.
    UniqueDestroyStep { Check, Select, Finish }
}

steps! {
    /// `IdleCommand`.
    IdleStep { Begin, Choose, Chain, FreeChain, EndAnnounce = 10, Leave, ChangePhase, Reposition, Invalid }
}

steps! {
    /// `PhaseEvent`.
    PhaseStep { Begin, Adjust, Ask, Chain, Resolve, CheckEnd = 20, DiscardHand, Settle, Reset = 25, Clear, Finish }
}

steps! {
    /// `PointEvent`.
    PointStep { Begin, Gate, Forced, ForcedAnswer, Optional, OptionalCount, OptionalAnswer, Clear, Chain = 9, Cleanup, FreeChainA = 30, FreeChainAnswerA, FreeChainB, FreeChainAnswerB, Finish }
}

steps! {
    /// `QuickEffect`.
    QuickStep { Begin, Choose, Gate, Run, Finish }
}

steps! {
    /// `AddChain`: put the next pending effect on the chain.
    AddChainStep { Begin, Check, Activate, Limit, Reserve, Pick, Cost, Target, Announce, Continuous = 10, Loop, Finish }
}

steps! {
    /// `SolveContinuous`.
    SolveContinuousStep { Begin, Wait, Select, Resolve, Clean, Finish }
}

steps! {
    /// `RefreshLoc`: ask which zones to disable.
    RefreshLocStep { Begin, Ask, Take, Extra, TakeExtra, Spell, TakeSpell, Finish }
}

steps! {
    /// `SolveChain`: resolve the top chain link, then close the chain.
    SolveChainStep { Begin, Disable, Handler, Operate, Cleanup, Finish, Solved = 10, LeaveConfirm, Events, ChainEnd, Done }
}

steps! {
    /// `Summon` by rule.
    SummonRuleStep { Check, Extras, Choice, Tributes, Procedure, Pay, Release, Run, Depth, Position, Gemini, Count, Control, Window, Summoning, Negated, Oath, Summoned, Counter, Finish }
}

steps! {
    /// `SpSummonRule`.
    SpSummonRuleStep { Begin, Choice, Check, Prepare, Materials, Shuffle, Pay, Window, Summoning = 10, Negated, Oath = 15, Summoned, Counter, GroupBegin = 20, GroupLoop, GroupCheck, GroupCost, GroupNext, GroupPick, GroupRun, GroupApply, GroupFinish, Finish }
}

steps! {
    /// `BattleCommand`: the Battle Phase.
    BattleStep { Begin, Choose, Chain, Attacker, Target, DirectAnswer, Confirm, Declare, Announce, SkipCheck, SkipAnswer, Check, ReplayAnswer, Store, Costs, FreeChain, FreeChainPick, DamageBegin = 19, DamageStart, AttackCheckA, RaiseDamage, AttackCheckB, Preview, AttackCheckC, Calculate, AfterCalc, Destroyed, Kept, Mark, Battled, BattledWindow, Cleanup, End, Finish = 39, ClearChain, EndStep, PhaseCheck, PhaseChoice, Done }
}

steps! {
    /// `Turn`: one turn, phase by phase.
    TurnStep { PreDraw, Recharge, DrawCheck, Draw, DrawWindow, Standby, StandbyEvent, Main1, Main1Window, Main1Idle, Main1Answer, Main1Chain, BattleStep, BattleDone, BattleChain, Main2, End, EndChain, EndEvent, TurnEnd, NextTurn, Unported }
}

steps! {
    /// `Adjust`: re-check the field: disables, control, grants, equips, positions.
    AdjustStep { Begin, Disable, TrapMonsters, Control, Grant, SelfDestroy, EquipCheck, Position, Finish }
}

/// What a handler decided. Upstream: the `bool` the handlers return.
pub(crate) enum Flow {
    /// Unit finished (`TRUE`): pop it.
    Done,
    /// Run the next step next time (`FALSE`).
    Next,
    /// `arg.step = n; return FALSE`: the step after `n` runs next time.
    Jump(u16),
    /// `arg.step = Processors::restart; return FALSE`: step 0 runs next time.
    Restart,
}

impl Flow {
    /// Run `state` next time (`arg.step = n; return FALSE` where the step after `n` is `state`).
    pub(crate) fn goto<S: Step>(state: S) -> Self {
        Self::Jump(state.index().wrapping_sub(1))
    }
}

#[derive(Debug, Clone)]
struct Frame {
    unit: Unit,
    step: u16,
}

/// The unit stack. Upstream: `processor::units` / `subunits`.
#[derive(Debug, Default)]
pub(crate) struct Processor {
    units: VecDeque<Frame>,
    /// Units emplaced during the current step; spliced in front at the start of the next one.
    subunits: Vec<Frame>,
    awaiting: Option<Player>,
}

impl Processor {
    /// Upstream: `field::emplace_process`.
    pub(crate) fn emplace(&mut self, unit: Unit) {
        self.subunits.push(Frame { unit, step: 0 });
    }

    /// Upstream: `std::move(core.subunits.back()); core.subunits.pop_back()`.
    pub(crate) fn pop_subunit(&mut self) -> Option<Unit> {
        self.subunits.pop().map(|f| f.unit)
    }

    /// `emplace_process<..>(Step{ n }, ..)`: the unit starts at step `n`.
    pub(crate) fn emplace_at(&mut self, unit: Unit, step: u16) {
        self.subunits.push(Frame { unit, step });
    }
}

/// Upstream: `processor::action_value_t`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ActionValue {
    pub(crate) function: i32,
    pub(crate) amount: [u16; 2],
}

/// The slot of `ActivityType` 1..=5 (summon .. attack) and 7 (chain) in [`Core::custom_counters`].
pub(crate) fn counter_index(activity: u8) -> Option<usize> {
    match activity {
        1..=5 => Some(usize::from(activity) - 1),
        7 => Some(5),
        _ => None,
    }
}

/// A function limiting what may be chained. Upstream: `field::chain_limit_t`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ChainLimit {
    pub(crate) function: i32,
    pub(crate) player: u8,
}

/// Turn/phase bookkeeping. Upstream: `field::infos`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Infos {
    pub(crate) turn_id: u32,
    /// Upstream: `infos.turn_id_by_player` (`Duel.GetTurnCount(player)`).
    pub(crate) turn_id_by_player: [i16; 2],
    pub(crate) turn_player: Player,
    pub(crate) phase: u32,
    pub(crate) can_shuffle: bool,
    /// Upstream: `infos.event_id`.
    pub(crate) event_id: u32,
    /// Upstream: `infos.copy_id` (starts at 1).
    pub(crate) copy_id: u16,
}

impl Default for Infos {
    fn default() -> Self {
        Self {
            turn_id: 0,
            turn_id_by_player: [0; 2],
            turn_player: Player::One,
            phase: 0,
            can_shuffle: true,
            event_id: 0,
            copy_id: 1,
        }
    }
}

/// Indices into `Core::activity`.
pub(crate) const ACT_SUMMON: usize = 0;
pub(crate) const ACT_NORMALSUMMON: usize = 1;
pub(crate) const ACT_SPSUMMON: usize = 2;
pub(crate) const ACT_FLIPSUMMON: usize = 3;
pub(crate) const ACT_ATTACK: usize = 4;
pub(crate) const ACT_BATTLE_PHASE: usize = 5;

/// A script parameter pushed by a caller ahead of `ExecuteTarget`/`ExecuteOperation`.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ProcParam {
    Card(CardId),
    /// `None` is pushed as nil.
    Group(Option<crate::ids::GroupId>),
    Int(i64),
    Bool(bool),
    /// `None` is pushed as nil.
    Effect(Option<crate::ids::EffectId>),
}

/// Cards, options and effects a prompt is choosing from, and what it returned.
#[derive(Debug, Default)]
pub(crate) struct Selection {
    pub(crate) select_cards: Vec<CardId>,
    /// Upstream: `core.selection.unselect_cards`.
    pub(crate) unselect_cards: Vec<CardId>,
    /// Upstream: `core.selection.release_cards`, `release_cards_ex` (`EFFECT_EXTRA_RELEASE`), `release_cards_ex_oneof` (`EFFECT_EXTRA_RELEASE_NONSUM` / `_SUM`), each in `cardid` order.
    pub(crate) release_cards: Vec<CardId>,
    pub(crate) release_cards_ex: Vec<CardId>,
    pub(crate) release_cards_ex_oneof: Vec<CardId>,
    /// Upstream: `core.selection.dec_count_reserve`: the count-limited extra-release effects spent when the Release step 4 runs.
    pub(crate) dec_count_reserve: Vec<crate::ids::EffectId>,
    /// Upstream: `core.selection.select_cards_codes` as (code, 1-based index), and `field::return_card_codes`.
    pub(crate) select_cards_codes: Vec<(u32, u32)>,
    pub(crate) return_card_codes: (bool, Vec<(u32, u32)>),
    /// Upstream: `card::sum_param` of the cards of a `SelectSum`, and `core.selection.must_select_cards`.
    pub(crate) sum_params: std::collections::HashMap<CardId, u32>,
    pub(crate) must_select_cards: Vec<CardId>,
    /// Upstream: `core.selection.select_options`.
    pub(crate) select_options: Vec<u64>,
    /// Upstream: `core.selection.must_use_mats`, `only_use_mats`: the forced materials of a procedure summon.
    pub(crate) must_use_mats: Option<crate::ids::GroupId>,
    pub(crate) only_use_mats: Option<crate::ids::GroupId>,
    /// Upstream: `core.selection.forced_summon_minc`, `forced_summon_maxc`.
    pub(crate) forced_summon_minc: u32,
    pub(crate) forced_summon_maxc: u32,
    /// Upstream: `core.selection.fusion_materials` (`Duel.SetFusionMaterial`).
    pub(crate) fusion_materials: Vec<CardId>,
    /// Upstream: `core.selection.select_effects`.
    pub(crate) select_effects: Vec<crate::ids::EffectId>,
    /// Upstream: `core.selection.select_effects` of `PayLPCost` / `RemoveOverlay`, where a null entry is the ordinary payment / removal.
    pub(crate) select_effects_opt: Vec<Option<crate::ids::EffectId>>,
    /// Upstream: `core.selection.coin_results` / `core.selection.dice_results`.
    pub(crate) coin_results: Vec<bool>,
    pub(crate) dice_results: Vec<u8>,
    /// Upstream: `core.selection.operated_set`.
    pub(crate) operated_set: Vec<CardId>,
    /// Upstream: `core.triggers.delayed_quick` and `delayed_quick_tmp`.
    /// Upstream: `core.selection.discarded_set`.
    pub(crate) discarded_set: Vec<CardId>,
}

/// The Battle Phase: attacker, target, damage and the phase-skip flags.
#[derive(Debug, Default)]
pub(crate) struct BattleState {
    /// Upstream: `core.battle.battled_count`.
    pub(crate) battled_count: [u32; 2],
    pub(crate) to_bp: bool,
    pub(crate) to_ep: bool,
    /// Upstream: `core.attackable_cards`.
    pub(crate) attackable: Vec<CardId>,
    pub(crate) to_m2: bool,
    /// Upstream: `core.battle.attacker`, `core.battle.attack_target`.
    pub(crate) attacker: Option<CardId>,
    /// Upstream: `core.battle.pre_field` (the field ids of the attacker and target when the attack was declared;
    /// nothing sets them until the attack-replay state is ported).
    pub(crate) pre_field: [u32; 2],
    /// Upstream: `core.battle.attack_rollback`, `core.battle.opp_mzone` (the opponent's field ids when the attack was declared),
    /// `core.battle.chain_attack`, `core.battle.chain_attacker_id`, `core.battle.chain_attack_target`, `core.battle.attack_player`.
    pub(crate) attack_rollback: bool,
    pub(crate) opp_mzone: std::collections::BTreeSet<u32>,
    pub(crate) chain_attack: bool,
    pub(crate) chain_attacker_id: u32,
    pub(crate) chain_attack_target: Option<CardId>,
    pub(crate) attack_player: bool,
    pub(crate) attack_target: Option<CardId>,
    pub(crate) attack_cancelable: bool,
    /// Upstream: `core.battle.battle_damage`.
    pub(crate) battle_damage: [u32; 2],
    /// The card `calculate_battle_damage` blames for the damage (upstream `Processors::BattleCommand::reason_card`).
    pub(crate) battle_reason_card: Option<crate::ids::CardId>,
    /// Upstream: the `damage_change_effect` of `calculate_battle_damage`, and the copy `BattleCommand` keeps in its argument.
    pub(crate) battle_damage_change: Option<crate::ids::EffectId>,
    pub(crate) battle_damage_arg: Option<crate::ids::EffectId>,
    /// Upstream: `core.battle.attack_cost_paid`, `core.battle.damage_calculated`.
    pub(crate) attack_cost_paid: u8,
    pub(crate) damage_calculated: bool,
    /// Upstream: `BattleCommand::cards_destroyed_by_battle`.
    pub(crate) battle_destroyed: Vec<CardId>,
    pub(crate) skip_m2: bool,
    /// Upstream: `core.battle.force_turn_end` (relay duels: the turn ends when a duelist is replaced).
    pub(crate) force_turn_end: bool,
    /// Upstream: `core.battle.effect_damage_step` (0 none, 1 calculation started by `Duel.CalculateDamage`, 2 finishing).
    pub(crate) effect_damage_step: u8,
    pub(crate) battle_destroy_rep: Vec<CardId>,
    pub(crate) battle_destroyed_group: Option<crate::ids::GroupId>,
    /// Upstream: the `must_attack_map` of `get_attack_target`.
    pub(crate) must_attack_map: Vec<(crate::ids::EffectId, CardId)>,
    /// Upstream: `core.battle.set_forced_attack`, `forced_attacker`, `forced_attack_target` (`Duel.ForceAttack`).
    pub(crate) set_forced_attack: bool,
    pub(crate) forced_attacker: Option<CardId>,
    pub(crate) forced_attack_target: Option<CardId>,
    /// Upstream: `core.battle.attack_target->temp.position & POS_FACEDOWN` as recorded when the battle step starts.
    pub(crate) attack_target_was_facedown: bool,
}

/// Summons in progress: tributes, choices, costs and what can be summoned.
#[derive(Debug, Default)]
pub(crate) struct SummonState {
    /// Upstream: `core.summoning.special_summoning`: cards of `Duel.SpecialSummonStep` waiting for `Complete`.
    pub(crate) special_summoning: Vec<CardId>,
    /// Upstream: `core.summoning.equiping_cards`: cards equipped by `Duel.Equip(.., step = true)` and not yet completed.
    pub(crate) equiping_cards: Vec<CardId>,
    /// Upstream: `core.summoning.ss_tograve_set`: cards that found no zone and go to the Graveyard.
    pub(crate) ss_tograve_set: Vec<CardId>,
    pub(crate) summon_count: [u32; 2],
    /// Upstream: `core.summoning.spsummon_state_count_rst`: the part of the Special Summon count added by the chain link being built.
    pub(crate) spsummon_state_count_rst: [u8; 2],
    pub(crate) extra_summon: [bool; 2],
    /// Upstream: `core.summoning.spsummon_once_map`, keyed by `Card.SetSPSummonOnce` code.
    pub(crate) spsummon_once_map: [std::collections::BTreeMap<u32, u32>; 2],
    /// Upstream: `core.spsummonable_cards`.
    pub(crate) spsummonable: Vec<CardId>,
    /// Upstream: the `spsummon_cost_effects` of the summon units (`EFFECT_SPSUMMON_COST` effects of the card being summoned).
    pub(crate) spsummon_cost_effects: Vec<crate::ids::EffectId>,
    /// Upstream: `SummonRule::tributes` (one Summon or Set at a time without effects).
    pub(crate) tributes: Vec<CardId>,
    /// Upstream: `core.summoning.summon_cancelable`.
    pub(crate) summon_cancelable: bool,
    /// Upstream: `core.summoning.summon_depth`: nesting of `SummonRule` (a Summon started by a summon procedure's operation).
    pub(crate) summon_depth: u8,
    /// Upstream: `core.selection.select_effects` of `SummonRule`: the ordinary Summon (`None`) and the summon procedures on offer.
    pub(crate) summon_choices: Vec<Option<crate::ids::EffectId>>,
    /// Upstream: `SummonRule::summon_cost_effects` (the `EFFECT_SUMMON_COST` effects of the card being summoned).
    pub(crate) summon_cost_effects: Vec<crate::ids::EffectId>,
    /// Upstream: `ChangePos::to_grave_set`: Trap Monsters that cannot return to the Spell/Trap Zone.
    pub(crate) pos_to_grave: Vec<CardId>,
    /// Upstream: `core.summoning.summoning_card`.
    pub(crate) summoning_card: Option<CardId>,
    /// Upstream: `core.summoning.summoning_proc_group_type`.
    pub(crate) summoning_proc_group_type: u32,
    pub(crate) summonable: Vec<CardId>,
    pub(crate) repositionable: Vec<CardId>,
    pub(crate) msetable: Vec<CardId>,
    pub(crate) ssetable: Vec<CardId>,
}

/// The chain and the continuous effects being resolved.
#[derive(Debug, Default)]
pub(crate) struct ChainState {
    /// Upstream: `tpchain` / `ntpchain`; only the triggering effects of the entries are modelled.
    pub(crate) tpchain: Vec<crate::ids::EffectId>,
    pub(crate) ntpchain: Vec<crate::ids::EffectId>,
    /// Upstream: `core.chains.current_chain`, `new_chains`, `select_chains`, `real_chain_count`.
    pub(crate) current_chain: Vec<crate::chain::Chain>,
    pub(crate) new_chains: Vec<crate::chain::Chain>,
    pub(crate) select_chains: Vec<crate::chain::Chain>,
    pub(crate) real_chain_count: i32,
    /// Upstream: `core.chains.chain_solving`.
    pub(crate) chain_solving: bool,
    /// Upstream: `core.chains.sub_solving_continuous`, `solving_continuous`, `continuous_chain`,
    /// `delayed_continuous_tp`, `delayed_continuous_ntp`, `conti_solving`, `conti_player`.
    pub(crate) sub_solving_continuous: Vec<crate::chain::Chain>,
    pub(crate) solving_continuous: Vec<crate::chain::Chain>,
    pub(crate) continuous_chain: Vec<crate::chain::Chain>,
    /// Upstream: `core.chains.destroy_canceled`.
    pub(crate) destroy_canceled: Vec<CardId>,
    /// Upstream: `core.chains.desrep_chain`, `core.battle.battle_destroy_rep`, and `cards_destroyed_by_battle` of the Damage Step.
    pub(crate) desrep_chain: Vec<crate::chain::Chain>,
    pub(crate) delayed_continuous_tp: Vec<crate::chain::Chain>,
    pub(crate) delayed_continuous_ntp: Vec<crate::chain::Chain>,
    pub(crate) conti_solving: bool,
    pub(crate) conti_player: u8,
    /// Upstream: `core.chains.chain_limit`, `core.chains.chain_limit_p` (the second lasts till the chain ends).
    pub(crate) chain_limit: Vec<ChainLimit>,
    pub(crate) chain_limit_p: Vec<ChainLimit>,
    /// Upstream: `core.chains.just_sent_cards`, `core.chains.leave_confirmed`.
    pub(crate) just_sent_cards: Vec<CardId>,
    pub(crate) leave_confirmed: Vec<CardId>,
    /// Upstream: `Processors::AddChain::is_activated_effect`, kept here because the unit has no fields.
    pub(crate) is_activated_effect: bool,
}

/// Trigger collection: pending trigger and quick effects by priority.
#[derive(Debug, Default)]
pub(crate) struct TriggerState {
    /// Upstream: `BattleCommand::previous_point_event_had_any_trigger_to_resolve` (DUEL_6_STEP_BATLLE_STEP).
    pub(crate) prev_point_event_had_trigger: bool,
    /// Upstream: `field::nil_event`, a persistent event the idle and phase code mutate.
    pub(crate) nil_event: crate::chain::TEvent,
    /// Upstream: `core.triggers.new_fchain`, `new_ochain` and their `_s` (sorted for the window) and `_h`
    /// (non-public) variants.
    pub(crate) new_fchain: Vec<crate::chain::Chain>,
    pub(crate) new_ochain: Vec<crate::chain::Chain>,
    /// Flip triggers raised during the damage step wait here until it ends (upstream `new_fchain_b` / `new_ochain_b`).
    pub(crate) new_fchain_b: Vec<crate::chain::Chain>,
    pub(crate) new_ochain_b: Vec<crate::chain::Chain>,
    pub(crate) new_fchain_s: Vec<crate::chain::Chain>,
    pub(crate) new_ochain_s: Vec<crate::chain::Chain>,
    pub(crate) new_ochain_h: Vec<crate::chain::Chain>,
    /// Scratch buffers of `process_instant_event` (kept empty between calls, only to keep their capacity).
    pub(crate) scratch_tp: Vec<crate::chain::Chain>,
    pub(crate) scratch_ntp: Vec<crate::chain::Chain>,
    /// Upstream: `core.triggers.quick_f_chain` (a map keyed by effect, here in effect-id order).
    pub(crate) quick_f_chain: Vec<(crate::ids::EffectId, crate::chain::Chain)>,
    /// Upstream: `core.triggers.delayed_enable_set`.
    pub(crate) delayed_enable_set: Vec<CardId>,
    pub(crate) delayed_quick: Vec<(crate::ids::EffectId, crate::chain::TEvent)>,
    pub(crate) delayed_quick_tmp: Vec<(crate::ids::EffectId, crate::chain::TEvent)>,
    /// Upstream: `core.triggers.ignition_priority_chains`.
    pub(crate) ignition_priority_chains: Vec<crate::chain::Chain>,
    /// Upstream: `core.triggers.spe_effect`.
    pub(crate) spe_effect: [i32; 2],
    /// Upstream: `infos.priorities`.
    pub(crate) priorities: [bool; 2],
}

/// Per-turn and per-duel counters (effect use counts, activity, custom counters, copy resets).
#[derive(Debug, Default)]
pub(crate) struct CountState {
    /// Activity counters read by `Duel.GetActivityCount`: summon, normal summon, flip summon,
    /// special summon, attack, battle phase. Cleared at the start of each turn.
    pub(crate) activity: [[u32; 6]; 2],
    /// Upstream: `core.counts.effect_count_code`, `effect_count_code_duel`, `effect_count_code_chain`.
    pub(crate) effect_count_code: std::collections::HashMap<u64, u32>,
    pub(crate) effect_count_code_duel: std::collections::HashMap<u64, u32>,
    pub(crate) effect_count_code_chain: std::collections::HashMap<u64, u32>,
    /// Upstream: `core.summon_counter` .. `core.chain_counter`, indexed by [`counter_index`]: the custom
    /// activity counters, as `(counter id, filter function, amount per player)` in registration order.
    pub(crate) custom_counters: [Vec<(u32, ActionValue)>; 6],
    /// Upstream: `core.counts.copy_reset`, `core.counts.copy_reset_count`.
    pub(crate) copy_reset: u32,
    pub(crate) copy_reset_count: u16,
    /// Upstream: `duel::uncopy`: uncopyable effects registered while copying, deleted afterwards.
    pub(crate) uncopy: Vec<crate::ids::EffectId>,
}

/// State the Adjust procedure and the shuffle/win checks keep between calls.
#[derive(Debug, Default)]
pub(crate) struct AdjustState {
    /// Upstream: `core.adjust.re_adjust`.
    pub(crate) re_adjust: bool,
    /// Upstream: `core.adjust.readjust_map`, the per-card `Duel.Readjust` counters.
    pub(crate) readjust_map: std::collections::HashMap<crate::ids::CardId, u32>,
    /// Upstream: `field::temp_card`, created on first use.
    pub(crate) temp_card: Option<CardId>,
    pub(crate) hand_adjusted: bool,
    /// Upstream: `core.adjust.overdraw`.
    pub(crate) overdraw: [bool; 2],
    /// Upstream: `core.adjust.win_player` (5 = nobody yet) and `core.adjust.win_reason`.
    pub(crate) win_player: u8,
    pub(crate) win_reason: u32,
    /// Upstream: `core.adjust.trap_monster_adjust_set`: the Trap Monsters `EFFECT_DISABLE_TRAPMONSTER` sends back to the Spell/Trap Zone.
    pub(crate) trap_monster_adjust_set: [Vec<CardId>; 2],
    /// Upstream: `core.adjust.check_level` and the shuffle checks.
    pub(crate) check_level: i32,
    pub(crate) shuffle_check_disabled: bool,
    /// Upstream: `core.adjust.selfdes_disabled`; only stored (the self-destroy adjustment is not ported).
    pub(crate) selfdes_disabled: bool,
    /// Upstream: `core.adjust.self_destroy_set`.
    pub(crate) self_destroy_set: std::collections::BTreeSet<CardId>,
    /// Upstream: `core.adjust.self_tograve_set` and `GLOBALFLAG_SELF_TOGRAVE`.
    pub(crate) self_tograve_set: std::collections::BTreeSet<CardId>,
    pub(crate) self_tograve_flag: bool,
    /// Upstream: `GLOBALFLAG_DETACH_EVENT`, set when an `EVENT_DETACH_MATERIAL` effect is registered.
    pub(crate) detach_event: bool,
    /// Upstream: `GLOBALFLAG_BRAINWASHING_CHECK`, `core.adjust.remove_brainwashing` and `core.adjust.last_control_changed_id`.
    pub(crate) brainwashing_check: bool,
    /// Upstream: `GLOBALFLAG_DECK_REVERSE_CHECK` and `core.adjust.deck_reversed`.
    pub(crate) deck_reverse_check: bool,
    pub(crate) deck_reversed: bool,
    pub(crate) remove_brainwashing: bool,
    pub(crate) last_control_changed_id: u32,
    /// Upstream: `core.adjust.unique_cards` and `core.adjust.unique_destroy_set`.
    pub(crate) unique_cards: [std::collections::BTreeSet<CardId>; 2],
    pub(crate) assumes: std::collections::BTreeSet<CardId>,
    pub(crate) unique_destroy_set: std::collections::BTreeSet<CardId>,
    pub(crate) shuffle_check_was_disabled: Vec<bool>,
    /// Upstream: `core.adjust.flip_delayed`.
    pub(crate) flip_delayed: bool,
    pub(crate) shuffle_hand_check: [bool; 2],
    pub(crate) shuffle_deck_check: [bool; 2],
}

/// The parts of `processor` the supported units read, grouped by what they belong to. Upstream: `field::core`.
#[derive(Debug, Default)]
pub(crate) struct Core {
    /// Cards, options and effects a prompt is choosing from, and what it returned.
    pub(crate) selection: Selection,
    /// The Battle Phase: attacker, target, damage and the phase-skip flags.
    pub(crate) battle: BattleState,
    /// Summons in progress: tributes, choices, costs and what can be summoned.
    pub(crate) summoning: SummonState,
    /// The chain and the continuous effects being resolved.
    pub(crate) chains: ChainState,
    /// Trigger collection: pending trigger and quick effects by priority.
    pub(crate) triggers: TriggerState,
    /// Per-turn and per-duel counters (effect use counts, activity, custom counters, copy resets).
    pub(crate) counts: CountState,
    /// State the Adjust procedure and the shuffle/win checks keep between calls.
    pub(crate) adjust: AdjustState,
    /// Upstream: `core.hint_timing`.
    pub(crate) hint_timing: [u32; 2],
    /// Upstream: `processor::recover_damage_reserve`: step-form damage/recover units awaiting `Duel.RDComplete`.
    pub(crate) recover_damage_reserve: Vec<Unit>,
    /// Upstream: the parameters a caller pushes (`lua->add_param`) before `ExecuteTarget`/`ExecuteOperation`;
    /// they follow the event parameters in the function's argument list.
    pub(crate) proc_params: Vec<ProcParam>,
    /// Upstream: `core.reserved`: a summon started inside a chain, run when the chain resolves.
    pub(crate) reserved: Option<Unit>,
    /// The step the reserved unit resumes at (0 for a summon, 2 for a `DamageStep`).
    pub(crate) reserved_step: u16,
    pub(crate) phase_action: bool,
    pub(crate) current_player: Option<Player>,
    /// Fork extension (md): the `chain_id` of the solving link `MSG_NO_CANDIDATE` has reported,
    /// cleared when the link finishes.
    pub(crate) no_candidate_sent: Option<u16>,
    /// Upstream: `core.reason_effect`, `core.reason_player` (`PLAYER_NONE` when none).
    pub(crate) reason_effect: Option<crate::ids::EffectId>,
    pub(crate) reason_player: u8,
}

/// Appends one framed message to a bare buffer, without numbering it or reporting stat changes (see `emit!`).
/// Upstream: `duel::new_message` + `generate_buffer`.
pub(crate) fn emit(out: &mut Vec<u8>, build: impl FnOnce(&mut Writer)) {
    let mut w = Writer::new();
    build(&mut w);
    push_frame(out, &w.finish());
}

/// The inputs of `effect_is_supported` for one effect: kind, code, flags, range, reset, operation, condition, handler, handler card type.
///
/// Packed into five words (bit 63 of the first is always set, so an all-zero entry means "not verified yet") so the
/// per-`process` comparison over every effect is a handful of integer compares.
pub(crate) type GateSig = [u64; 5];

impl Duel {
    /// Queues the startup sequence. Upstream: `OCG_StartDuel`.
    pub fn start(&mut self) {
        self.record_input(crate::record::Input::Start);
        self.started = true;
        self.proc.emplace(Unit::Startup);
    }

    /// Records that the duel reached something the processor does not model, which poisons the duel: the first reason is
    /// kept, and the processor stops (`try_process` returns it, `process` panics with it).
    pub(crate) fn unsupported(&mut self, what: impl Into<String>) {
        if self.error.is_none() {
            self.error = Some(crate::api::DuelError::Unsupported(what.into()));
        }
    }

    /// `unsupported(what)` unless `ok`.
    pub(crate) fn require(&mut self, ok: bool, what: &str) {
        if !ok {
            self.unsupported(what);
        }
    }

    /// The error that stopped the duel, if any. A duel with an error does nothing more.
    #[must_use]
    pub fn error(&self) -> Option<&crate::api::DuelError> {
        self.error.as_ref()
    }

    /// Runs the duel until it has output or needs input. A rule the processor does not model is an error. After an
    /// error the duel is poisoned: every later call returns the same error.
    ///
    /// # Errors
    /// [`DuelError::Unsupported`](crate::api::DuelError::Unsupported) with the reason.
    pub(crate) fn process_inner(&mut self) -> Result<Status, crate::api::DuelError> {
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        // running on leaves the prompt `next` returned, answered or not
        self.pending_request = None;
        let status = self.process_checked();
        self.ran_since_input = true;
        match &self.error {
            Some(e) => Err(e.clone()),
            None => Ok(status),
        }
    }

    fn process_checked(&mut self) -> Status {
        // The support gate is a pure function of the fields in `GateSig` (and the handler's card type): an effect whose
        // signature matches the one already verified is not re-judged. Keep `GateSig` in step with `effect_is_supported`.
        if self.gate_gen != self.effects.generation() {
            self.gate_scan();
            self.gate_gen = self.effects.generation();
        }
        // (debug builds cross-check the skipped effects against the full gate)
        #[cfg(debug_assertions)]
        if self.error.is_none() {
            self.gate_cross_check();
        }
        // `PointEvent` step 8 / `QuickEffect` step 2: the obsolete-ignition rulings need ignition
        // effects and are not ported.
        let plain = self.field.effects.ignition.is_empty()
            || !(self.field.is_flag(c::DUEL_OCG_OBSOLETE_IGNITION)
                || self.field.is_flag(c::DUEL_TCG_FAST_EFFECT_IGNITION));
        self.require(plain, "ignition effects with DUEL_OCG_OBSOLETE_IGNITION or DUEL_TCG_FAST_EFFECT_IGNITION are not ported yet");
        if self.error.is_some() {
            return Status::End;
        }
        let generated = self.out_generated.min(self.out.len());
        self.out.drain(..generated);
        self.out_generated = 0;
        // no native function is running here, so no id read from a script argument is in use
        self.free_collected_groups();
        let status = self.process_loop();
        self.out_generated = self.out.len();
        // fork: `OCG_DuelProcess` ends with `report_stat_changes()`
        self.report_stat_changes();
        status
    }

    /// The per-`process` support gate: re-judges every effect whose `GateSig` changed since it was verified.
    fn gate_scan(&mut self) {
        if self.gate_sig.len() < self.effects.len() {
            self.gate_sig.resize(self.effects.len(), [0; 5]);
        }
        let sig_of = |e: &crate::script::effect::EffectData,
                      cards: &[crate::card::Card]|
         -> Option<GateSig> {
            let h = e.handler?;
            Some([
                (1 << 63) | u64::from(e.kind) | u64::from(e.range) << 16 | u64::from(h.0) << 32,
                u64::from(e.code) | u64::from(e.operation as u32) << 32,
                u64::from(e.flag[0]) | u64::from(e.flag[1]) << 32,
                u64::from(e.reset_flag) | u64::from(e.condition as u32) << 32,
                u64::from(cards[h.0 as usize].data.card_type),
            ])
        };
        let differs = |e: &crate::script::effect::EffectData, old: &GateSig, cards: &[_]| {
            sig_of(e, cards).is_some_and(|sig| {
                (old[0] ^ sig[0])
                    | (old[1] ^ sig[1])
                    | (old[2] ^ sig[2])
                    | (old[3] ^ sig[3])
                    | (old[4] ^ sig[4])
                    != 0
            })
        };
        // the effects written since the last scan, or all of them after a write that did not say which
        let changed: Vec<usize> = match self.effects.take_dirty() {
            Some(dirty) => dirty
                .into_iter()
                .filter(|&i| differs(&self.effects[i], &self.gate_sig[i], &self.cards))
                .collect(),
            None => self
                .effects
                .iter()
                .zip(&self.gate_sig)
                .enumerate()
                .filter(|(_, (e, old))| differs(e, old, &self.cards))
                .map(|(i, _)| i)
                .collect(),
        };
        for i in changed {
            let sig =
                sig_of(&self.effects[i], &self.cards).expect("a changed effect has a handler");
            if !self.effect_is_supported(crate::ids::EffectId(
                u32::try_from(i).expect("effect count fits u32"),
            )) {
                let e = &self.effects[i];
                let what = format!(
                    "an effect (type {:#x}, code {}) uses features the effect-aware processor does not port yet (flag {:#x}/{:#x}, range {:#x}, reset {:#x})",
                    e.kind, e.code, e.flag[0], e.flag[1], e.range, e.reset_flag
                );
                self.unsupported(what);
                return;
            }
            self.gate_sig[i] = sig;
        }
        // (debug builds re-judge every cached verdict)
        #[cfg(debug_assertions)]
        for i in 0..self.effects.len() {
            if self.effects[i].handler.is_some() {
                debug_assert!(
                    self.effect_is_supported(crate::ids::EffectId(i as u32)),
                    "cached gate verdict is stale"
                );
            }
        }
    }

    /// Debug check of the generation shortcut: nothing the gate reads may differ from the verified signatures, and every verdict holds.
    #[cfg(debug_assertions)]
    fn gate_cross_check(&mut self) {
        let sig_of = |e: &crate::script::effect::EffectData,
                      cards: &[crate::card::Card]|
         -> Option<GateSig> {
            let h = e.handler?;
            Some([
                (1 << 63) | u64::from(e.kind) | u64::from(e.range) << 16 | u64::from(h.0) << 32,
                u64::from(e.code) | u64::from(e.operation as u32) << 32,
                u64::from(e.flag[0]) | u64::from(e.flag[1]) << 32,
                u64::from(e.reset_flag) | u64::from(e.condition as u32) << 32,
                u64::from(cards[h.0 as usize].data.card_type),
            ])
        };
        for i in 0..self.effects.len() {
            if let Some(sig) = sig_of(&self.effects[i], &self.cards) {
                debug_assert_eq!(
                    self.gate_sig[i], sig,
                    "effect {i} changed without bumping the effect generation"
                );
            }
        }
    }

    fn process_loop(&mut self) -> Status {
        loop {
            if !self.unported_calls.is_empty() {
                let calls = format!("{:?}", self.unported_calls);
                self.unsupported(format!(
                    "a script called functions that are not ported yet: {calls}"
                ));
            }
            if self.error.is_some() {
                return Status::End;
            }
            let status = self.process_once();
            if !(self.out.is_empty() && status == Status::Continue) {
                return status;
            }
        }
    }

    /// The player whose answer the front unit waits for, after `process` returned `Awaiting`.
    pub(crate) fn awaited_player(&self) -> Option<Player> {
        // the unit that asked has already advanced its step but is still at the front
        self.proc.units.front().and_then(|f| f.unit.asks())
    }

    /// The framed messages produced so far, which are cleared. Upstream: `OCG_DuelGetMessage`.
    /// Upstream: `duel::generate_buffer`, `duel::write_buffer` (the framed messages are the buffer).
    pub(crate) fn drain_output(&mut self) -> Vec<u8> {
        self.out_generated = 0;
        std::mem::take(&mut self.out)
    }

    /// Upstream: `field::process()`.
    fn process_once(&mut self) -> Status {
        let sub = std::mem::take(&mut self.proc.subunits);
        for frame in sub.into_iter().rev() {
            self.proc.units.push_front(frame);
        }
        // The front frame is moved out (a cheap placeholder stays) instead of cloned: handlers only push to `subunits`,
        // nothing reads the front frame while the unit runs, and it is written back below.
        let Some(front) = self.proc.units.front_mut() else {
            return Status::End;
        };
        let step = front.step;
        let mut unit = std::mem::replace(&mut front.unit, Unit::RefreshRelay);
        self.sync_overlay_locs();
        let flow = self.run(&mut unit, step);
        if matches!(flow, Flow::Done) {
            // the finished unit is dropped, not written back
            self.proc.units.pop_front();
            return Status::Continue;
        }
        let front = self
            .proc
            .units
            .front_mut()
            .expect("front unit is still there: handlers only emplace into subunits");
        let needs_answer = unit.needs_answer();
        front.unit = unit;
        front.step = match flow {
            Flow::Jump(n) => n.wrapping_add(1),
            Flow::Restart => 0,
            _ => step + 1,
        };
        if needs_answer {
            Status::Awaiting
        } else {
            Status::Continue
        }
    }

    /// Stores the answer to the pending prompt. Upstream: `OCG_DuelSetResponse`.
    /// Upstream: `duel::set_response`.
    pub(crate) fn push_response(&mut self, bytes: &[u8]) {
        self.record
            .inputs
            .push(crate::record::Input::Respond(bytes.to_vec()));
        self.pending_request = None;
        self.returns = bytes.to_vec();
        self.ran_since_input = false;
    }

    /// `returns.at<int32_t>(0)`: zero when the buffer is shorter than four bytes (`progressivebuffer::at`).
    pub(crate) fn returns_i32(&self) -> i32 {
        match self.returns.first_chunk::<4>() {
            Some(b) => i32::from_le_bytes(*b),
            None => 0,
        }
    }

    pub(crate) fn set_returns_i32(&mut self, v: i32) {
        self.returns = v.to_le_bytes().to_vec();
    }

    fn run(&mut self, unit: &mut Unit, step: u16) -> Flow {
        match unit {
            Unit::Startup => self.startup(StartupStep::at(step)),
            Unit::AddChain => self.add_chain(AddChainStep::at(step)),
            Unit::SolveChain {
                skip_trigger,
                skip_freechain,
                skip_new,
            } => self.solve_chain(
                *skip_trigger,
                *skip_freechain,
                *skip_new,
                SolveChainStep::at(step),
            ),
            Unit::ExecuteCost { effect, player } => self.execute_cost(*effect, *player, step),
            Unit::ExecuteOperation { effect, player } => {
                self.execute_operation(*effect, *player, step)
            }
            Unit::ActivateEffect { effect } => {
                self.activate_effect_unit(*effect, ActivateEffectStep::at(step))
            }
            Unit::ExecuteTarget { effect, player } => self.execute_target(*effect, *player, step),
            Unit::SolveContinuous {
                reason_effect,
                reason_player,
            } => self.solve_continuous(reason_effect, reason_player, SolveContinuousStep::at(step)),
            Unit::Turn {
                turn_player,
                has_performed_second_battle_phase,
            } => self.turn(
                turn_player,
                has_performed_second_battle_phase,
                TurnStep::at(step),
            ),
            Unit::Draw {
                player,
                count,
                reason,
                reason_effect,
                reason_player,
                drawn_set,
            } => self.draw(
                *player,
                count,
                *reason,
                *reason_effect,
                *reason_player,
                drawn_set,
                Stage::at(step),
            ),
            Unit::IdleCommand {
                phase_to_change_to,
                card_to_reposition,
            } => self.idle_command(phase_to_change_to, card_to_reposition, IdleStep::at(step)),
            Unit::SelectIdleCmd { player } => self.select_idle_cmd(*player, PromptState::at(step)),
            Unit::PhaseEvent {
                phase,
                is_opponent,
                priority_passed,
            } => self.phase_event(*phase, is_opponent, priority_passed, PhaseStep::at(step)),
            Unit::PointEvent {
                skip_trigger,
                skip_freechain,
                skip_new,
            } => self.point_event(
                *skip_trigger,
                *skip_freechain,
                *skip_new,
                PointStep::at(step),
            ),
            Unit::QuickEffect {
                skip_freechain,
                priority_player,
                is_opponent,
            } => self.quick_effect(
                *skip_freechain,
                *priority_player,
                is_opponent,
                QuickStep::at(step),
            ),
            Unit::SelectChain {
                player,
                spe_count,
                forced,
            } => self.select_chain(*player, *spe_count, *forced, PromptState::at(step)),
            Unit::SelectEffectYesNo {
                player,
                description,
                card,
            } => self.select_effect_yes_no(*player, *description, *card, PromptState::at(step)),
            Unit::SelectOption { player } => self.select_option(*player, PromptState::at(step)),
            Unit::SortCard { player, is_chain } => {
                self.sort_card(*player, *is_chain, PromptState::at(step))
            }
            Unit::SortChain { player } => self.sort_chain(*player, SortChainState::at(step)),
            Unit::SelectFusion {
                player,
                fusion_materials,
                chkf,
                forced_materials,
                card,
            } => self.select_fusion(
                *player,
                *fusion_materials,
                *chkf,
                *forced_materials,
                *card,
                FusionState::at(step),
            ),
            Unit::RefreshRelay => {
                if step < 2 && self.field.players[usize::from(step as u8)].recharge {
                    self.next_player(step as u8);
                }
                if step < 1 {
                    Flow::Next
                } else {
                    Flow::Done
                }
            }
            Unit::AnnounceMask {
                player,
                count,
                available,
                attribute,
            } => self.announce_mask(
                *player,
                *count,
                *available,
                *attribute,
                PromptState::at(step),
            ),
            Unit::AnnounceNumber { player } => self.announce_number(*player, PromptState::at(step)),
            Unit::RockPaperScissors {
                repeat,
                hand0,
                asking,
            } => self.rock_paper_scissors(*repeat, hand0, asking, RpsState::at(step)),
            Unit::AnnounceCard { player } => self.announce_card(*player, PromptState::at(step)),
            Unit::RemoveOverlay {
                reason,
                group,
                rplayer,
                own,
                oppo,
                min,
                max,
                used_replace,
                replaced,
            } => self.remove_overlay(
                *reason,
                group,
                *rplayer,
                *own,
                *oppo,
                *min,
                *max,
                used_replace,
                replaced,
                RemoveOverlayStep::at(step),
            ),
            Unit::AttackDisable => self.attack_disable(Stage::at(step)),
            Unit::Equip {
                equip_player,
                equip_card,
                target,
                faceup,
                is_step,
            } => self.equip(
                *equip_player,
                *equip_card,
                *target,
                *faceup,
                *is_step,
                EquipStep::at(step),
            ),
            Unit::XyzOverlay {
                target,
                materials,
                send_materials_to_grave,
            } => self.xyz_overlay(
                *target,
                materials,
                *send_materials_to_grave,
                XyzOverlayStep::at(step),
            ),
            Unit::SelectUnselectCard {
                player,
                cancelable,
                min,
                max,
                finishable,
            } => self.select_unselect_card(
                *player,
                *cancelable,
                *min,
                *max,
                *finishable,
                PromptState::at(step),
            ),
            Unit::SelectRelease {
                player,
                cancelable,
                min,
                max,
                check_field,
                to_check,
                toplayer,
                zone,
                must,
                extra_release_nonsum_effect,
            } => self.select_release(
                *player,
                *cancelable,
                *min,
                *max,
                *check_field,
                *to_check,
                *toplayer,
                *zone,
                must,
                extra_release_nonsum_effect,
                SelectReleaseStep::at(step),
            ),
            Unit::SelectCardCodes {
                player,
                cancelable,
                min,
                max,
            } => self.select_card_codes(*player, *cancelable, min, max, PromptState::at(step)),
            Unit::TossCoin {
                reason_effect,
                reason_player,
                player,
                count,
            } => self.toss_coin(
                *reason_effect,
                *reason_player,
                *player,
                *count,
                TossStep::at(step),
            ),
            Unit::TossDice {
                reason_effect,
                reason_player,
                player,
                count1,
                count2,
            } => self.toss_dice(
                *reason_effect,
                *reason_player,
                *player,
                *count1,
                *count2,
                TossStep::at(step),
            ),
            Unit::SortDeck {
                sort_player,
                target_player,
                count,
                bottom,
            } => self.sort_deck(
                *sort_player,
                *target_player,
                *count,
                *bottom,
                Stage::at(step),
            ),
            Unit::SelectYesNo {
                player,
                description,
            } => self.select_yes_no(*player, *description, PromptState::at(step)),
            Unit::FlipSummon { player, target } => {
                self.flip_summon(*player, *target, FlipSummonStep::at(step))
            }
            Unit::ChangePos {
                targets,
                reason_effect,
                reason_player,
                enable,
                oppo_selection,
            } => self.change_pos(
                targets,
                *reason_effect,
                *reason_player,
                *enable,
                oppo_selection,
                ChangePosStep::at(step),
            ),
            Unit::SummonRule {
                player,
                target,
                zone,
                ignore_count,
                proc_effect,
                min_tribute,
                extra,
                max_allowed,
            } => self.summon_rule(
                *player,
                *target,
                zone,
                *ignore_count,
                proc_effect,
                min_tribute,
                extra,
                max_allowed,
                SummonRuleStep::at(step),
            ),
            Unit::SpSummonRule {
                sumplayer,
                target,
                summon_type,
                proc_effect,
                is_mid_chain,
                group,
                it,
            } => self.sp_summon_rule(
                *sumplayer,
                *target,
                *summon_type,
                proc_effect,
                *is_mid_chain,
                group,
                it,
                SpSummonRuleStep::at(step),
            ),
            Unit::SpSummonRuleGroup {
                sumplayer,
                summon_type,
            } => {
                self.sp_summon_rule_group(*sumplayer, *summon_type, SpSummonRuleGroupStep::at(step))
            }
            Unit::SpSummon {
                reason_effect,
                reason_player,
                targets,
                zone,
            } => self.sp_summon(
                *reason_effect,
                *reason_player,
                *targets,
                *zone,
                SpSummonStep::at(step),
            ),
            Unit::SpSummonStep {
                targets,
                target,
                zone,
            } => self.sp_summon_step(*targets, *target, *zone, SpSummonSingleStep::at(step)),
            Unit::MonsterSet {
                player,
                target,
                zone,
                ignore_count,
                proc_effect,
                min_tribute,
                extra,
                max_allowed,
            } => self.monster_set(
                *player,
                *target,
                zone,
                *ignore_count,
                proc_effect,
                min_tribute,
                extra,
                max_allowed,
                MonsterSetStep::at(step),
            ),
            Unit::SelectCard {
                player,
                cancelable,
                min,
                max,
            } => self.select_card(*player, *cancelable, min, max, PromptState::at(step)),
            Unit::SelectSum {
                player,
                acc,
                min,
                max,
            } => self.select_sum(*player, *acc, *min, *max, PromptState::at(step)),
            Unit::BattleCommand {
                phase_to_change_to,
                is_replaying_attack,
                attack_announce_failed,
                forced_attack,
                forced_attack_done,
                repeat_battle_phase,
                second_battle_phase_is_optional,
            } => self.battle_command(
                phase_to_change_to,
                is_replaying_attack,
                attack_announce_failed,
                *forced_attack,
                forced_attack_done,
                repeat_battle_phase,
                second_battle_phase_is_optional,
                BattleStep::at(step),
            ),
            Unit::ForcedBattle { backup_phase } => {
                self.forced_battle(backup_phase, ForcedBattleStep::at(step))
            }
            Unit::DamageStep {
                attacker,
                attack_target,
                new_attack,
                backup_phase,
            } => self.damage_step(
                attacker,
                attack_target,
                *new_attack,
                backup_phase,
                DamageStepStep::at(step),
            ),
            Unit::Destroy {
                targets,
                group,
                reason_effect,
                reason,
                reason_player,
            } => self.destroy_unit(
                targets,
                group,
                *reason_effect,
                *reason,
                *reason_player,
                DestroyStep::at(step),
            ),
            Unit::SendToReplace { group, target } => self.send_to_replace_unit(*group, *target),
            Unit::DestroyReplace {
                group,
                target,
                battle,
            } => self.destroy_replace_unit(*group, *target, *battle),
            Unit::OperationReplace {
                effect,
                group,
                target,
                is_destroy,
            } => self.operation_replace_unit(
                *effect,
                *group,
                *target,
                *is_destroy,
                DestroyReplaceStep::at(step),
            ),
            Unit::DiscardHand {
                player,
                min,
                max,
                reason,
            } => self.discard_hand(*player, *min, *max, *reason, Stage::at(step)),
            Unit::RemoveCounter {
                card,
                rplayer,
                own,
                opponent,
                countertype,
                count,
                reason,
            } => self.remove_counter_unit(
                *card,
                *rplayer,
                (*own, *opponent),
                *countertype,
                *count,
                *reason,
                RemoveCounter::at(step),
            ),
            Unit::SelectCounter {
                player,
                countertype,
                count,
                own,
                opponent,
            } => self.select_counter(
                *player,
                *countertype,
                *count,
                (*own, *opponent),
                PromptState::at(step),
            ),
            Unit::PayLpCost { player, cost } => {
                self.pay_lp_cost(*player, cost, PayLpStep::at(step))
            }
            Unit::LpChange {
                player,
                amount,
                recover,
                reason,
                reason_effect,
                reason_player,
                is_step,
                reflected,
                reason_card,
            } => self.lp_change(
                *player,
                amount,
                *recover,
                *reason,
                *reason_effect,
                *reason_player,
                *is_step,
                reflected,
                *reason_card,
                LpChangeStep::at(step),
            ),
            Unit::Adjust => self.adjust_unit(AdjustStep::at(step)),
            Unit::RefreshLoc {
                previously_disabled,
                current,
                dis_count,
                disfield,
                extra_mzone,
                extra_szone,
            } => self.refresh_loc_unit(
                previously_disabled,
                current,
                dis_count,
                disfield,
                extra_mzone,
                extra_szone,
                RefreshLocStep::at(step),
            ),
            Unit::TrapMonsterAdjust {
                to_grave,
                oppo_selection,
            } => self.trap_monster_adjust_unit(to_grave, oppo_selection, TrapAdjustStep::at(step)),
            Unit::SelfDestroy => self.self_destroy_unit(Stage::at(step)),
            Unit::SelfToGrave => self.self_to_grave_unit(Stage::at(step)),
            Unit::SelfDestroyUnique {
                unique_card,
                playerid,
            } => self.self_destroy_unique_unit(*unique_card, playerid, UniqueDestroyStep::at(step)),
            Unit::SelectBattleCmd { player } => {
                self.select_battle_cmd(*player, PromptState::at(step))
            }
            Unit::SelectTribute {
                player,
                cancelable,
                min,
                max,
                zone,
                target,
                toplayer,
                must,
                extra_release_effect,
            } => self.select_tribute(
                *player,
                *cancelable,
                *min,
                *max,
                *zone,
                *target,
                *toplayer,
                must,
                extra_release_effect,
                SelectTributeStep::at(step),
            ),
            Unit::SelectTributeP {
                player,
                cancelable,
                min,
                max,
            } => self.select_tribute_p(*player, *cancelable, min, max, PromptState::at(step)),
            Unit::DiscardDeck {
                player,
                count,
                reason,
            } => self.discard_deck_unit(*player, *count, *reason, DiscardDeckStep::at(step)),
            Unit::SwapControl {
                reason_effect,
                reason_player,
                targets1,
                targets2,
                reset_phase,
                reset_count,
                self_selected_sequence,
                index,
            } => self.swap_control_unit(
                *reason_effect,
                *reason_player,
                targets1,
                targets2,
                *reset_phase,
                *reset_count,
                self_selected_sequence,
                index,
                SwapControlStep::at(step),
            ),
            Unit::GetControl {
                reason_effect,
                chose_player,
                targets,
                player,
                reset_phase,
                reset_count,
                zone,
                destroy_set,
                index,
            } => self.get_control_unit(
                *reason_effect,
                *chose_player,
                targets,
                *player,
                *reset_phase,
                *reset_count,
                *zone,
                destroy_set,
                index,
                GetControlStep::at(step),
            ),
            Unit::Release {
                targets,
                group,
                reason_effect,
                reason,
                reason_player,
            } => self.release_unit(
                targets,
                group,
                *reason_effect,
                *reason,
                *reason_player,
                ReleaseStep::at(step),
            ),
            Unit::ReleaseReplace { group, target } => self.release_replace_unit(*group, *target),
            Unit::SendTo {
                targets,
                reason_effect,
                reason,
                reason_player,
                cv,
                cvit,
                leave_field,
                leave_grave,
                detach,
                selfdes,
                group,
                predirect,
                decktop,
            } => self.send_to_unit(
                targets,
                *reason_effect,
                *reason,
                *reason_player,
                *selfdes,
                cv,
                cvit,
                leave_field,
                leave_grave,
                detach,
                group,
                predirect,
                decktop,
                SendToStep::at(step),
            ),
            Unit::SpellSetGroup {
                setplayer,
                toplayer,
                targets,
                confirm,
                reason_effect,
                set_cards,
                pre_set,
                done,
                used_zones,
                seqs,
            } => self.spell_set_group(
                *setplayer,
                *toplayer,
                targets,
                *confirm,
                *reason_effect,
                set_cards,
                pre_set,
                done,
                used_zones,
                seqs,
                SpellSetGroupStep::at(step),
            ),
            Unit::SpellSet {
                setplayer,
                toplayer,
                target,
            } => self.spell_set(*setplayer, *toplayer, *target, SpellSetStep::at(step)),
            Unit::MoveToField {
                target,
                move_player,
                player,
                location,
                positions,
                enable,
                zone,
                confirm,
                ret,
                location_reason,
                pzone,
                rule,
            } => self.move_to_field_unit(
                *target,
                *move_player,
                *player,
                *location,
                *positions,
                *enable,
                *zone,
                *confirm,
                *ret,
                *location_reason,
                *pzone,
                *rule,
                MoveToFieldStep::at(step),
            ),
            Unit::SelectPlace {
                player,
                flag,
                count,
                disable_field,
            } => self.select_place(
                *player,
                *flag,
                *count,
                *disable_field,
                PromptState::at(step),
            ),
            Unit::SelectPosition {
                player,
                code,
                positions,
            } => self.select_position(*player, *code, *positions, PromptState::at(step)),
        }
    }

    /// Upstream: `field::process(Processors::Startup&)`.
    fn startup(&mut self, state: StartupStep) -> Flow {
        match state {
            StartupStep::Raise => {
                self.core.adjust.shuffle_hand_check = [false; 2];
                self.core.adjust.shuffle_deck_check = [false; 2];
                self.raise_event(None, c::EVENT_STARTUP as u32, None, 0, 0, 0, 0);
                self.process_instant_event();
                Flow::Next
            }
            StartupStep::DealHands => {
                self.core.adjust.shuffle_hand_check = [false; 2];
                self.core.adjust.shuffle_deck_check = [false; 2];
                for player in [Player::One, Player::Two] {
                    let count = self.players[usize::from(player.id())].starting_draw;
                    if count > 0 {
                        // `draw(nullptr, REASON_RULE, PLAYER_NONE, p, count)`
                        self.proc.emplace(Unit::Draw {
                            player,
                            count,
                            reason: c::REASON_RULE as u32,
                            reason_effect: None,
                            reason_player: crate::chain::PLAYER_NONE,
                            drawn_set: Vec::new(),
                        });
                    }
                }
                self.proc.emplace(Unit::Turn {
                    turn_player: Player::One,
                    has_performed_second_battle_phase: false,
                });
                Flow::Done
            }
            StartupStep::Finish => Flow::Done,
        }
    }

    /// Upstream: `field::process(Processors::Turn&)`, steps up to the Main Phase 1 prompt.
    fn turn(
        &mut self,
        turn_player_ref: &mut Player,
        has_performed_second_battle_phase: &mut bool,
        state: TurnStep,
    ) -> Flow {
        let turn_player = *turn_player_ref;
        match state {
            TurnStep::PreDraw => {
                // Pre Draw: the effects reset since the last turn are freed (scripts still
                // holding them see a deleted object); per-turn counters reset.
                self.events.used_event.clear();
                self.core.counts.effect_count_code.clear();
                let reseted = std::mem::take(&mut self.field.effects.reseted);
                for id in reseted {
                    let mut handle = std::mem::take(&mut self.effects[id.0 as usize].lua);
                    self.lua_mut().delete_object(&mut handle);
                }
                self.core.summoning.summon_count = [0; 2];
                self.core.battle.battled_count = [0; 2];
                self.core.counts.activity = [[0; 6]; 2];
                self.core.summoning.spsummon_state_count_rst = [0; 2];
                for counters in &mut self.core.counts.custom_counters {
                    counters.iter_mut().for_each(|(_, v)| v.amount = [0; 2]);
                }
                for e in self.field.effects.spsummon_count_eff.clone() {
                    if self.effects[e.0 as usize].flag[0] & crate::chain::eflag::NO_TURN_RESET == 0
                    {
                        if let Some(pcard) = self.effect_get_handler(e) {
                            let k = &mut self.cards[pcard.0 as usize];
                            k.spsummon_counter = [0; 2];
                            k.spsummon_counter_rst = [0; 2];
                        }
                    }
                }
                self.core.summoning.extra_summon = [false; 2];
                self.core.summoning.spsummon_once_map = Default::default();
                for p in 0..2 {
                    let pf = &self.field.players[p];
                    let on_field: Vec<CardId> = pf
                        .mzone
                        .iter()
                        .chain(pf.szone.iter())
                        .flatten()
                        .copied()
                        .collect();
                    for id in on_field {
                        let card = &mut self.cards[id.0 as usize];
                        card.status &= !(c::STATUS_SUMMON_TURN
                            | c::STATUS_FLIP_SUMMON_TURN
                            | c::STATUS_SPSUMMON_TURN
                            | c::STATUS_SET_TURN
                            | c::STATUS_FORM_CHANGED) as u32;
                        card.announce_count = 0;
                        card.attack_announce_count = 0;
                        card.attacked_count = 0;
                        card.attacked_cards.clear();
                        card.announced_cards.clear();
                        card.indestructable_effects.clear();
                        card.battled_cards.clear();
                        card.attack_all_target = true;
                    }
                }
                self.proc.emplace(Unit::RefreshRelay);
                Flow::Next
            }
            TurnStep::Recharge => {
                self.core.battle.force_turn_end = false;
                self.recharge_effects();
                self.core.adjust.hand_adjusted = false;
                self.infos.turn_id += 1;
                self.infos.turn_id_by_player[usize::from(turn_player.id())] += 1;
                self.field.turn_id = self.infos.turn_id;
                self.infos.turn_player = turn_player;
                emit!(self, |w| {
                    w.u8(c::MSG_NEW_TURN as u8).u8(turn_player.id());
                });
                if !self.field.is_flag(c::DUEL_RELAY) && self.infos.turn_id != 1 {
                    self.tag_swap(turn_player.id());
                }
                if !self
                    .filter_player_effect(turn_player.id(), c::EFFECT_SKIP_TURN)
                    .is_empty()
                {
                    self.reset_phase(c::PHASE_DRAW as u32);
                    self.reset_phase(c::PHASE_STANDBY as u32);
                    self.reset_phase(c::PHASE_END as u32);
                    self.adjust_all();
                    return Flow::goto(TurnStep::TurnEnd);
                }
                self.infos.phase = c::PHASE_DRAW as u32;
                self.core.phase_action = false;
                self.core.adjust.hand_adjusted = false;
                self.raise_event(
                    None,
                    (c::EVENT_PHASE_START + c::PHASE_DRAW) as u32,
                    None,
                    0,
                    0,
                    turn_player.id(),
                    0,
                );
                self.process_instant_event();
                self.adjust_all();
                Flow::Next
            }
            TurnStep::DrawCheck => {
                self.clear_pending_triggers();
                if !self
                    .filter_player_effect(turn_player.id(), c::EFFECT_SKIP_DP)
                    .is_empty()
                    || self.core.battle.force_turn_end
                {
                    self.reset_phase(c::PHASE_DRAW as u32);
                    self.adjust_all();
                    return Flow::goto(TurnStep::DrawWindow);
                }
                let phase = self.infos.phase as u16;
                emit!(self, |w| {
                    w.u8(c::MSG_NEW_PHASE as u8).u16(phase);
                });
                self.raise_event(
                    None,
                    c::EVENT_PREDRAW as u32,
                    None,
                    0,
                    0,
                    turn_player.id(),
                    0,
                );
                self.process_instant_event();
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_EVENT as u8)
                        .u8(turn_player.id())
                        .u64(27);
                });
                if !self.core.triggers.new_fchain.is_empty()
                    || !self.core.triggers.new_ochain.is_empty()
                {
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: true,
                        skip_new: false,
                    });
                }
                Flow::Next
            }
            TurnStep::Draw => {
                if self.field.is_flag(c::DUEL_1ST_TURN_DRAW) || self.infos.turn_id > 1 {
                    let hand = self.field.players[usize::from(turn_player.id())].hand.len() as u32;
                    let mut count = self.get_draw_count(turn_player.id()).max(0) as u32;
                    if count > 0 && self.field.is_flag(c::DUEL_DRAW_UNTIL_5) {
                        count = 5u32.saturating_sub(hand).max(count);
                    }
                    if count > 0 {
                        self.proc.emplace(Unit::Draw {
                            player: turn_player,
                            count,
                            reason: c::REASON_RULE as u32,
                            reason_effect: None,
                            reason_player: turn_player.id(),
                            drawn_set: Vec::new(),
                        });
                        self.proc.emplace(Unit::PointEvent {
                            skip_trigger: false,
                            skip_freechain: false,
                            skip_new: false,
                        });
                    }
                }
                self.proc.emplace(Unit::PhaseEvent {
                    phase: c::PHASE_DRAW as u32,
                    is_opponent: false,
                    priority_passed: false,
                });
                Flow::Next
            }
            TurnStep::DrawWindow => Flow::Next, // EVENT_PHASE_PRESTART was removed upstream
            TurnStep::Standby => {
                self.infos.phase = c::PHASE_STANDBY as u32;
                self.core.phase_action = false;
                self.clear_pending_triggers();
                if self.field.is_flag(c::DUEL_NO_STANDBY_PHASE)
                    || !self
                        .filter_player_effect(turn_player.id(), c::EFFECT_SKIP_SP)
                        .is_empty()
                    || self.core.battle.force_turn_end
                {
                    self.reset_phase(c::PHASE_STANDBY as u32);
                    self.adjust_all();
                    return Flow::goto(TurnStep::Main1);
                }
                let phase = self.infos.phase as u16;
                emit!(self, |w| {
                    w.u8(c::MSG_NEW_PHASE as u8).u16(phase);
                });
                self.raise_event(
                    None,
                    (c::EVENT_PHASE_START + c::PHASE_STANDBY) as u32,
                    None,
                    0,
                    0,
                    turn_player.id(),
                    0,
                );
                self.process_instant_event();
                Flow::Next
            }
            TurnStep::StandbyEvent => {
                // EVENT_PHASE_START + PHASE_STANDBY is a special case (c89642993)
                let last_is_standby = self.events.instant_event.last().is_some_and(|e| {
                    u64::from(e.event_code) == c::EVENT_PHASE_START + c::PHASE_STANDBY
                });
                if !self.core.triggers.new_fchain.is_empty()
                    || !self.core.triggers.new_ochain.is_empty()
                    || !last_is_standby
                {
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                self.proc.emplace(Unit::PhaseEvent {
                    phase: c::PHASE_STANDBY as u32,
                    is_opponent: false,
                    priority_passed: false,
                });
                Flow::Next
            }
            TurnStep::Main1 => {
                self.infos.phase = c::PHASE_MAIN1 as u32;
                self.core.phase_action = false;
                self.raise_event(
                    None,
                    (c::EVENT_PHASE_START + c::PHASE_MAIN1) as u32,
                    None,
                    0,
                    0,
                    turn_player.id(),
                    0,
                );
                self.process_instant_event();
                self.adjust_all();
                Flow::Next
            }
            TurnStep::Main1Window => Flow::Next,
            TurnStep::Main1Idle => {
                self.clear_pending_triggers();
                let phase = self.infos.phase as u16;
                emit!(self, |w| {
                    w.u8(c::MSG_NEW_PHASE as u8).u16(phase);
                });
                self.proc.emplace(Unit::IdleCommand {
                    phase_to_change_to: 0,
                    card_to_reposition: None,
                });
                Flow::Next
            }
            TurnStep::Main1Answer => {
                // `returns` holds the phase chosen in the idle command
                if self.returns_i32() == 7 {
                    return Flow::goto(TurnStep::End);
                }
                self.infos.phase = c::PHASE_BATTLE_START as u32;
                self.core.phase_action = false;
                self.core.counts.activity[self.infos.turn_player as usize][ACT_BATTLE_PHASE] += 1;
                self.clear_pending_triggers();
                emit!(self, |w| {
                    w.u8(c::MSG_NEW_PHASE as u8)
                        .u16(c::PHASE_BATTLE_START as u16);
                });
                if !self
                    .filter_player_effect(turn_player.id(), c::EFFECT_SKIP_BP)
                    .is_empty()
                    || self.core.battle.force_turn_end
                {
                    self.reset_phase(c::PHASE_BATTLE_START as u32);
                    self.reset_phase(c::PHASE_BATTLE_STEP as u32);
                    self.reset_phase(c::PHASE_BATTLE as u32);
                    self.adjust_all();
                    return Flow::goto(TurnStep::End);
                }
                self.raise_event(
                    None,
                    (c::EVENT_PHASE_START + c::PHASE_BATTLE_START) as u32,
                    None,
                    0,
                    0,
                    turn_player.id(),
                    0,
                );
                self.process_instant_event();
                self.adjust_all();
                Flow::Next
            }
            TurnStep::Main1Chain => {
                if !self.core.triggers.new_fchain.is_empty()
                    || !self.core.triggers.new_ochain.is_empty()
                {
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                self.proc.emplace(Unit::PhaseEvent {
                    phase: c::PHASE_BATTLE_START as u32,
                    is_opponent: false,
                    priority_passed: false,
                });
                Flow::Next
            }
            TurnStep::BattleStep => {
                self.infos.phase = c::PHASE_BATTLE_STEP as u32;
                self.clear_pending_triggers();
                self.core.phase_action = false;
                self.proc.emplace(Unit::BattleCommand {
                    phase_to_change_to: 0,
                    is_replaying_attack: false,
                    attack_announce_failed: false,
                    forced_attack: false,
                    forced_attack_done: false,
                    repeat_battle_phase: false,
                    second_battle_phase_is_optional: false,
                });
                Flow::Next
            }
            TurnStep::BattleDone => {
                if !*has_performed_second_battle_phase
                    && i32::from_le_bytes(
                        self.returns[4..8].try_into().expect("returns has 8 bytes"),
                    ) != 0
                {
                    // the second Battle Phase (`EFFECT_BP_TWICE`): the battle counters of every monster are cleared
                    *has_performed_second_battle_phase = true;
                    for p in 0..2 {
                        let on_field: Vec<CardId> = self.field.players[p]
                            .mzone
                            .iter()
                            .flatten()
                            .copied()
                            .collect();
                        for id in on_field {
                            let k = &mut self.cards[id.0 as usize];
                            k.attack_announce_count = 0;
                            k.announce_count = 0;
                            k.attacked_count = 0;
                            k.announced_cards.clear();
                            k.attacked_cards.clear();
                            k.battled_cards.clear();
                        }
                    }
                    return Flow::goto(TurnStep::Main1Answer);
                }
                *has_performed_second_battle_phase = false;
                if self.field.is_flag(c::DUEL_NO_MAIN_PHASE_2) {
                    self.adjust_all();
                    return Flow::goto(TurnStep::End);
                }
                self.core.battle.skip_m2 =
                    self.returns_i32() == 3 || self.core.battle.force_turn_end;
                self.infos.phase = c::PHASE_MAIN2 as u32;
                self.core.phase_action = false;
                self.raise_event(
                    None,
                    (c::EVENT_PHASE_START + c::PHASE_MAIN2) as u32,
                    None,
                    0,
                    0,
                    turn_player.id(),
                    0,
                );
                self.process_instant_event();
                self.adjust_all();
                Flow::Next
            }
            TurnStep::BattleChain => {
                if !self.core.triggers.new_fchain.is_empty()
                    || !self.core.triggers.new_ochain.is_empty()
                {
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                Flow::Next
            }
            TurnStep::Main2 => {
                self.clear_pending_triggers();
                let phase = self.infos.phase as u16;
                emit!(self, |w| {
                    w.u8(c::MSG_NEW_PHASE as u8).u16(phase);
                });
                self.infos.can_shuffle = true;
                self.proc.emplace(Unit::IdleCommand {
                    phase_to_change_to: 0,
                    card_to_reposition: None,
                });
                Flow::Next
            }
            TurnStep::End => {
                self.infos.phase = c::PHASE_END as u32;
                self.core.phase_action = false;
                if !self
                    .filter_player_effect(turn_player.id(), c::EFFECT_SKIP_EP)
                    .is_empty()
                {
                    self.reset_phase(c::PHASE_END as u32);
                    self.adjust_all();
                    return Flow::goto(TurnStep::TurnEnd);
                }
                emit!(self, |w| {
                    w.u8(c::MSG_NEW_PHASE as u8).u16(c::PHASE_END as u16);
                });
                self.raise_event(
                    None,
                    (c::EVENT_PHASE_START + c::PHASE_END) as u32,
                    None,
                    0,
                    0,
                    turn_player.id(),
                    0,
                );
                self.process_instant_event();
                self.adjust_all();
                Flow::Next
            }
            TurnStep::EndChain => {
                if !self.core.triggers.new_fchain.is_empty()
                    || !self.core.triggers.new_ochain.is_empty()
                {
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                Flow::Next
            }
            TurnStep::EndEvent => {
                self.clear_pending_triggers();
                self.proc.emplace(Unit::PhaseEvent {
                    phase: c::PHASE_END as u32,
                    is_opponent: false,
                    priority_passed: false,
                });
                Flow::Next
            }
            TurnStep::TurnEnd => {
                self.raise_event(
                    None,
                    c::EVENT_TURN_END as u32,
                    None,
                    0,
                    0,
                    turn_player.id(),
                    0,
                );
                self.process_instant_event();
                self.adjust_all();
                Flow::Next
            }
            TurnStep::NextTurn => {
                self.clear_pending_triggers();
                *turn_player_ref = turn_player.opponent();
                Flow::Restart
            }
            TurnStep::Unported => {
                self.unsupported(format!(
                    "Turn step {}: battle phase and second main phase are not ported yet",
                    state as u16
                ));
                Flow::Done
            }
        }
    }

    /// Upstream: `field::solve_continuous(playerid, peffect, e)`.
    pub(crate) fn solve_continuous_effect(
        &mut self,
        player: u8,
        effect: crate::ids::EffectId,
        evt: crate::chain::TEvent,
    ) {
        let mut ch = crate::chain::Chain::new(effect);
        ch.triggering_player = player;
        ch.evt = evt;
        self.core.chains.sub_solving_continuous.push(ch);
        self.proc.emplace(Unit::SolveContinuous {
            reason_effect: None,
            reason_player: 0,
        });
    }

    /// The four clears that open and close the end phase's trigger window (`Turn` steps 18 and 20).
    pub(crate) fn clear_pending_triggers_pub(&mut self) {
        self.clear_pending_triggers();
    }

    fn clear_pending_triggers(&mut self) {
        self.core.triggers.new_fchain.clear();
        self.core.triggers.new_ochain.clear();
        self.core.triggers.quick_f_chain.clear();
        self.core.triggers.delayed_quick_tmp.clear();
    }

    /// Upstream: `field::draw`: queues a `Draw` unit.
    pub(crate) fn draw_cards(
        &mut self,
        reason_effect: Option<crate::ids::EffectId>,
        reason: u32,
        reason_player: u8,
        player: Player,
        count: u32,
    ) {
        self.proc.emplace(Unit::Draw {
            player,
            count,
            reason,
            reason_effect,
            reason_player,
            drawn_set: Vec::new(),
        });
    }

    /// Upstream: `field::process(Processors::Damage&)` / `Recover&` for `Duel.Damage` and
    /// `Duel.Recover` (not the step form; reverse/reflect/change effects are not ported).
    #[allow(clippy::too_many_arguments)]
    fn lp_change(
        &mut self,
        player: Player,
        amount: &mut u32,
        recover: bool,
        reason: u32,
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
        is_step: bool,
        reflected: &mut bool,
        reason_card: Option<CardId>,
        state: LpChangeStep,
    ) -> Flow {
        use crate::effects::CArg;
        let rdamage = c::REASON_RDAMAGE as u32;
        let rrecover = c::REASON_RRECOVER as u32;
        match state {
            LpChangeStep::Begin => {
                self.set_returns_i32(*amount as i32);
                if *amount == 0 {
                    return Flow::Done;
                }
                let me = player.id();
                if recover {
                    if reason & rrecover == 0 {
                        for peff in self.filter_player_effect(me, c::EFFECT_REVERSE_RECOVER) {
                            let args = [
                                CArg::Effect(reason_effect),
                                CArg::Int(i64::from(reason)),
                                CArg::Int(i64::from(reason_player)),
                            ];
                            if self.effect_check_value_condition(peff, &args) {
                                self.proc.emplace(Unit::LpChange {
                                    player,
                                    amount: *amount,
                                    recover: false,
                                    reason: (reason & rdamage) | rrecover | c::REASON_EFFECT as u32,
                                    reason_effect,
                                    reason_player,
                                    is_step,
                                    reflected: false,
                                    reason_card,
                                });
                                return Flow::goto(LpChangeStep::Fail);
                            }
                        }
                    }
                    if is_step {
                        self.core.recover_damage_reserve.push(Unit::LpChange {
                            player,
                            amount: *amount,
                            recover,
                            reason,
                            reason_effect,
                            reason_player,
                            is_step,
                            reflected: false,
                            reason_card,
                        });
                        return Flow::Done;
                    }
                    return Flow::Next;
                }
                if reason & rdamage == 0 {
                    for peff in self.filter_player_effect(me, c::EFFECT_REVERSE_DAMAGE) {
                        let args = [
                            CArg::Effect(reason_effect),
                            CArg::Int(i64::from(reason)),
                            CArg::Int(i64::from(reason_player)),
                            CArg::OptCard(reason_card),
                        ];
                        if self.effect_check_value_condition(peff, &args) {
                            self.proc.emplace(Unit::LpChange {
                                player,
                                amount: *amount,
                                recover: true,
                                reason: (reason & rrecover) | rdamage | c::REASON_EFFECT as u32,
                                reason_effect,
                                reason_player,
                                is_step,
                                reflected: false,
                                reason_card,
                            });
                            return Flow::goto(LpChangeStep::Fail);
                        }
                    }
                }
                let mut target = me;
                for peff in self.filter_player_effect(me, c::EFFECT_REFLECT_DAMAGE) {
                    let args = [
                        CArg::Effect(reason_effect),
                        CArg::Int(i64::from(*amount)),
                        CArg::Int(i64::from(reason)),
                        CArg::Int(i64::from(reason_player)),
                        CArg::OptCard(reason_card),
                    ];
                    if self.effect_check_value_condition(peff, &args) {
                        target = 1 - me;
                        *reflected = true;
                        break;
                    }
                }
                let mut val = *amount;
                for peff in self.filter_player_effect(target, c::EFFECT_CHANGE_DAMAGE) {
                    let args = [
                        CArg::Effect(reason_effect),
                        CArg::Int(i64::from(val)),
                        CArg::Int(i64::from(reason)),
                        CArg::Int(i64::from(reason_player)),
                        CArg::OptCard(reason_card),
                    ];
                    val = self.effect_get_value_args(peff, &args) as u32;
                    self.set_returns_i32(val as i32);
                    if val == 0 {
                        return Flow::Done;
                    }
                }
                *amount = val;
                if is_step {
                    self.core.recover_damage_reserve.push(Unit::LpChange {
                        player,
                        amount: *amount,
                        recover,
                        reason,
                        reason_effect,
                        reason_player,
                        is_step,
                        reflected: *reflected,
                        reason_card,
                    });
                    return Flow::Done;
                }
                Flow::Next
            }
            LpChangeStep::Apply => {
                // a reflected damage hits the other player
                let target = if *reflected && !recover {
                    player.id() ^ 1
                } else {
                    player.id()
                };
                let p = usize::from(target);
                let amount = *amount;
                let jump;
                if recover {
                    jump = reason & rdamage != 0;
                    self.core.hint_timing[p] |= timing::RECOVER;
                    self.field.players[p].lp = self.field.players[p].lp.wrapping_add(amount as i32);
                    emit!(self, |w| {
                        w.u8(c::MSG_RECOVER as u8).u8(target).u32(amount);
                    });
                    self.raise_event(
                        None,
                        c::EVENT_RECOVER as u32,
                        reason_effect,
                        reason,
                        reason_player,
                        target,
                        amount,
                    );
                } else {
                    jump = *reflected || reason & rrecover != 0;
                    self.core.hint_timing[p] |= timing::DAMAGE;
                    self.field.players[p].lp = self.field.players[p].lp.wrapping_sub(amount as i32);
                    emit!(self, |w| {
                        w.u8(c::MSG_DAMAGE as u8).u8(target).u32(amount);
                    });
                    self.raise_event(
                        reason_card,
                        c::EVENT_DAMAGE as u32,
                        reason_effect,
                        reason,
                        reason_player,
                        target,
                        amount,
                    );
                    if let (true, Some(a)) = (reason == c::REASON_BATTLE as u32, reason_card) {
                        let cannot_lose = !self
                            .filter_player_effect(target, c::EFFECT_CANNOT_LOSE_LP)
                            .is_empty();
                        if self.field.players[p].lp <= 0
                            && self.core.battle.attack_target.is_none()
                            && !cannot_lose
                            && self
                                .card_is_affected_by_effect(a, c::EFFECT_MATCH_KILL as u32)
                                .is_some()
                        {
                            let code = self.cards[a.0 as usize].data.code;
                            emit!(self, |w| {
                                w.u8(c::MSG_MATCH_KILL as u8).u32(code);
                            });
                        }
                        self.raise_single_event(
                            a,
                            None,
                            c::EVENT_BATTLE_DAMAGE as u32,
                            None,
                            0,
                            reason_player,
                            target,
                            amount,
                        );
                        self.raise_event(
                            Some(a),
                            c::EVENT_BATTLE_DAMAGE as u32,
                            None,
                            0,
                            reason_player,
                            target,
                            amount,
                        );
                        self.process_single_event();
                    }
                    if !self
                        .filter_player_effect(target, c::EFFECT_CANNOT_LOSE_LP)
                        .is_empty()
                        && self.field.players[p].lp < 0
                    {
                        self.field.players[p].lp = 0;
                    }
                }
                self.process_instant_event();
                if jump {
                    Flow::goto(LpChangeStep::Fail)
                } else {
                    Flow::Next
                }
            }
            LpChangeStep::Succeed => {
                self.set_returns_i32(*amount as i32);
                Flow::Done
            }
            LpChangeStep::Fail => {
                self.set_returns_i32(0);
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::DiscardHand&)`.
    fn discard_hand(
        &mut self,
        player: Player,
        min: u16,
        max: u16,
        reason: u32,
        stage: Stage,
    ) -> Flow {
        match stage {
            Stage::Run => {
                let description = if reason & c::REASON_DISCARD as u32 != 0 {
                    501
                } else {
                    504
                };
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(player.id())
                        .u64(description);
                });
                self.proc.emplace(Unit::SelectCard {
                    player,
                    cancelable: false,
                    min: min as u8,
                    max: max as u8,
                });
                Flow::Next
            }
            Stage::Settle => {
                if self.return_cards.list.is_empty() {
                    self.set_returns_i32(0);
                } else {
                    let cards = self.return_cards.list.clone();
                    let (effect, rp) = (
                        self.core.reason_effect,
                        crate::types::Player::from_id(self.core.reason_player),
                    );
                    self.send_to_cards(
                        cards,
                        effect,
                        reason,
                        rp,
                        None,
                        c::LOCATION_GRAVE as u16 as u8,
                        0,
                        c::POS_FACEUP as u32,
                        false,
                    );
                }
                Flow::Done
            }
        }
    }

    /// `card::remove_counter`.
    pub(crate) fn card_remove_counter(&mut self, card: CardId, kind: u16, count: u16) -> bool {
        use crate::types::constants as c;
        let k = &mut self.cards[card.0 as usize];
        let Some(n) = k.counters.get_mut(&kind) else {
            return false;
        };
        if n[1] <= count {
            let remains = count - n[1];
            n[1] = 0;
            if n[0] <= remains {
                k.counters.remove(&kind);
            } else {
                n[0] -= remains;
            }
        } else {
            n[1] -= count;
        }
        let k = &self.cards[card.0 as usize];
        emit!(self, |w| {
            w.u8(c::MSG_REMOVE_COUNTER as u8)
                .u16(kind)
                .u8(k.controller.map_or(2, crate::types::Player::id))
                .u8(k.location)
                .u8(k.sequence as u8)
                .u16(count);
        });
        true
    }

    /// Upstream: `field::process(Processors::RemoveCounter&)`, with no `EFFECT_RCOUNTER_REPLACE`
    /// effect in play. The card path skips the `EVENT_REMOVE_COUNTER` step as upstream does.
    #[allow(clippy::too_many_arguments)]
    fn remove_counter_unit(
        &mut self,
        card: Option<CardId>,
        rplayer: u8,
        sides: (bool, bool),
        countertype: u16,
        count: u16,
        reason: u32,
        state: RemoveCounter,
    ) -> Flow {
        match state {
            RemoveCounter::Plan => {
                self.core.selection.select_options.clear();
                self.core.selection.select_effects_opt.clear();
                let available = match card {
                    Some(card) => self.card_counter_total(card, countertype) >= u32::from(count),
                    None => self.field_counter_total(rplayer, sides.0, sides.1, countertype) != 0,
                };
                if available {
                    self.core.selection.select_options.push(10);
                    self.core.selection.select_effects_opt.push(None);
                }
                let evt = crate::chain::TEvent {
                    event_cards: None,
                    event_player: rplayer,
                    event_value: u32::from(count),
                    reason,
                    reason_effect: self.core.reason_effect,
                    reason_player: rplayer,
                    ..Default::default()
                };
                for peff in self.activateable_replace_effects(
                    c::EFFECT_RCOUNTER_REPLACE as u32 + u32::from(countertype),
                    &evt,
                ) {
                    self.core
                        .selection
                        .select_options
                        .push(self.effects[peff.0 as usize].description);
                    self.core.selection.select_effects_opt.push(Some(peff));
                }
                self.set_returns_i32(0);
                if self.core.selection.select_options.is_empty() {
                    return Flow::Done;
                }
                let player = Player::from_id(rplayer).expect("rplayer is 0 or 1");
                if self.core.selection.select_options.len() == 1 {
                    self.set_returns_i32(0);
                } else if self.core.selection.select_effects_opt[0].is_none()
                    && self.core.selection.select_effects_opt.len() == 2
                {
                    let handler = self
                        .effect_get_handler(
                            self.core.selection.select_effects_opt[1].expect("an effect"),
                        )
                        .expect("a replace effect has a handler");
                    self.proc.emplace(Unit::SelectEffectYesNo {
                        player,
                        description: 220,
                        card: handler,
                    });
                } else {
                    self.proc.emplace(Unit::SelectOption { player });
                }
                Flow::Next
            }
            RemoveCounter::Pick => {
                let pick = usize::try_from(self.returns_i32()).unwrap_or(usize::MAX);
                if let Some(Some(peff)) = self.core.selection.select_effects_opt.get(pick).copied()
                {
                    let evt = crate::chain::TEvent {
                        event_cards: None,
                        event_player: rplayer,
                        event_value: u32::from(count),
                        reason,
                        reason_effect: self.core.reason_effect,
                        reason_player: rplayer,
                        ..Default::default()
                    };
                    self.solve_continuous_effect(rplayer, peff, evt);
                    return Flow::goto(RemoveCounter::Finish);
                }
                match card {
                    Some(card) => {
                        let removed = self.card_remove_counter(card, countertype, count);
                        self.set_returns_i32(i32::from(removed));
                        Flow::goto(RemoveCounter::Finish)
                    }
                    None => {
                        self.proc.emplace(Unit::SelectCounter {
                            player: Player::from_id(rplayer).expect("rplayer is 0 or 1"),
                            countertype,
                            count,
                            own: sides.0,
                            opponent: sides.1,
                        });
                        Flow::Next
                    }
                }
            }
            RemoveCounter::Pay => {
                for (i, id) in self
                    .core
                    .selection
                    .select_cards
                    .clone()
                    .into_iter()
                    .enumerate()
                {
                    let n = self
                        .returns
                        .get(2 * i..2 * i + 2)
                        .map_or(0, |b| i16::from_le_bytes([b[0], b[1]]));
                    if n > 0 {
                        self.card_remove_counter(id, countertype, n as u16);
                    }
                }
                Flow::Next
            }
            RemoveCounter::Raise => {
                let reason_effect = self.core.reason_effect;
                self.raise_event(
                    None,
                    (c::EVENT_REMOVE_COUNTER as u32).wrapping_add(u32::from(countertype)),
                    reason_effect,
                    reason,
                    rplayer,
                    rplayer,
                    u32::from(count),
                );
                self.process_instant_event();
                Flow::Next
            }
            RemoveCounter::Finish => {
                self.set_returns_i32(1);
                Flow::Done
            }
        }
    }

    fn card_counter_total(&self, card: CardId, kind: u16) -> u32 {
        self.cards[card.0 as usize]
            .counters
            .get(&kind)
            .map_or(0, |n| u32::from(n[0]) + u32::from(n[1]))
    }

    /// Upstream: `field::get_field_counter`.
    pub(crate) fn field_counter_total(
        &self,
        player: u8,
        own: bool,
        opponent: bool,
        kind: u16,
    ) -> u32 {
        let mut total = 0;
        for (i, wanted) in [
            (usize::from(player), own),
            (1 - usize::from(player), opponent),
        ] {
            if wanted {
                let pf = &self.field.players[i];
                total += pf
                    .mzone
                    .iter()
                    .chain(pf.szone.iter())
                    .flatten()
                    .map(|&id| self.card_counter_total(id, kind))
                    .sum::<u32>();
            }
        }
        total
    }

    /// Upstream: `field::process(Processors::SelectCounter&)`.
    fn select_counter(
        &mut self,
        player: Player,
        countertype: u16,
        count: u16,
        sides: (bool, bool),
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            if count == 0 {
                return Flow::Done;
            }
            let mut cards = Vec::new();
            let mut total = 0u32;
            for (i, wanted) in [
                (usize::from(player.id()), sides.0),
                (1 - usize::from(player.id()), sides.1),
            ] {
                if wanted {
                    let pf = &self.field.players[i];
                    for &id in pf.mzone.iter().chain(pf.szone.iter()).flatten() {
                        let n = self.card_counter_total(id, countertype);
                        if n != 0 {
                            cards.push(id);
                            total += n;
                        }
                    }
                }
            }
            let count = u32::from(count).min(total) as u16;
            if cards.len() == 1 {
                self.core.selection.select_cards = cards;
                self.returns = (count as i16).to_le_bytes().to_vec();
                return Flow::Done;
            }
            cards.sort_by(|&a, &b| self.card_operation_less(a, b));
            let infos = &self.cards;
            let counters = |id: CardId| {
                infos[id.0 as usize]
                    .counters
                    .get(&countertype)
                    .map_or(0, |n| n[0] + n[1])
            };
            emit!(self, |w| {
                w.u8(c::MSG_SELECT_COUNTER as u8)
                    .u8(player.id())
                    .u16(countertype)
                    .u16(count)
                    .u32(cards.len() as u32);
                for &id in &cards {
                    let k = &infos[id.0 as usize];
                    w.u32(k.data.code)
                        .u8(k.controller.map_or(2, Player::id))
                        .u8(k.location)
                        .u8(k.sequence as u8)
                        .u16(counters(id));
                }
            });
            self.core.selection.select_cards = cards;
            return Flow::Next;
        }
        let mut ct = 0u16;
        for (i, &id) in self.core.selection.select_cards.iter().enumerate() {
            let n = self
                .returns
                .get(2 * i..2 * i + 2)
                .map_or(0, |b| i16::from_le_bytes([b[0], b[1]]));
            if self.card_counter_total(id, countertype) < n as u32 {
                emit!(self, |w| {
                    w.u8(c::MSG_RETRY as u8);
                });
                return Flow::Next;
            }
            ct = ct.wrapping_add(n as u16);
        }
        if ct != count {
            emit!(self, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            return Flow::Next;
        }
        Flow::Done
    }

    /// Upstream: `field::process(Processors::PayLPCost&)`: `EFFECT_LPCOST_CHANGE` rewrites the cost, `EFFECT_LPCOST_REPLACE` effects are offered.
    fn pay_lp_cost(&mut self, player: Player, cost: &mut u32, state: PayLpStep) -> Flow {
        let p = usize::from(player.id());
        match state {
            PayLpStep::Plan => {
                let reason_effect = self.core.reason_effect;
                let mut val = *cost as i32;
                for peff in self.filter_player_effect(player.id(), c::EFFECT_LPCOST_CHANGE) {
                    val = self.effect_get_value_args(
                        peff,
                        &[
                            crate::effects::CArg::Effect(reason_effect),
                            crate::effects::CArg::Int(i64::from(player.id())),
                            crate::effects::CArg::Int(i64::from(val)),
                        ],
                    ) as i32;
                }
                if val <= 0 {
                    return Flow::Done;
                }
                *cost = val as u32;
                let evt = crate::chain::TEvent {
                    event_cards: None,
                    event_player: player.id(),
                    event_value: val as u32,
                    reason: 0,
                    reason_effect,
                    reason_player: player.id(),
                    ..Default::default()
                };
                self.core.selection.select_options.clear();
                self.core.selection.select_effects_opt.clear();
                if val <= self.field.players[p].lp {
                    self.core.selection.select_options.push(11);
                    self.core.selection.select_effects_opt.push(None);
                }
                for peff in self.activateable_replace_effects(c::EFFECT_LPCOST_REPLACE as u32, &evt)
                {
                    self.core
                        .selection
                        .select_options
                        .push(self.effects[peff.0 as usize].description);
                    self.core.selection.select_effects_opt.push(Some(peff));
                }
                if self.core.selection.select_options.is_empty() {
                    return Flow::Done;
                }
                if self.core.selection.select_options.len() == 1 {
                    self.set_returns_i32(0);
                } else if self.core.selection.select_effects_opt[0].is_none()
                    && self.core.selection.select_effects_opt.len() == 2
                {
                    let card = self
                        .effect_get_handler(
                            self.core.selection.select_effects_opt[1].expect("an effect"),
                        )
                        .expect("a replace effect has a handler");
                    self.proc.emplace(Unit::SelectEffectYesNo {
                        player,
                        description: 218,
                        card,
                    });
                } else {
                    self.proc.emplace(Unit::SelectOption { player });
                }
                Flow::Next
            }
            PayLpStep::Pick => {
                let pick = usize::try_from(self.returns_i32()).unwrap_or(usize::MAX);
                let peff = self.core.selection.select_effects_opt[pick];
                let reason_effect = self.core.reason_effect;
                let Some(peff) = peff else {
                    self.field.players[p].lp -= *cost as i32;
                    let paid = *cost;
                    emit!(self, |w| {
                        w.u8(c::MSG_PAY_LPCOST as u8).u8(player.id()).u32(paid);
                    });
                    self.raise_event(
                        None,
                        c::EVENT_PAY_LPCOST as u32,
                        reason_effect,
                        0,
                        player.id(),
                        player.id(),
                        paid,
                    );
                    self.process_instant_event();
                    return Flow::Done;
                };
                let evt = crate::chain::TEvent {
                    event_cards: None,
                    event_player: player.id(),
                    event_value: *cost,
                    reason: 0,
                    reason_effect,
                    reason_player: player.id(),
                    ..Default::default()
                };
                self.solve_continuous_effect(player.id(), peff, evt);
                Flow::Done
            }
            PayLpStep::Finish => Flow::Done,
        }
    }

    /// Upstream: `field::process(Processors::Draw&)`.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        player: Player,
        count: &mut u32,
        reason: u32,
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
        drawn_set: &mut Vec<CardId>,
        state: Stage,
    ) -> Flow {
        if state == Stage::Settle {
            self.core.selection.operated_set = std::mem::take(drawn_set);
            self.set_returns_i32(*count as i32);
            return Flow::Done;
        }
        let p = usize::from(player.id());
        if reason & c::REASON_RULE as u32 == 0 {
            // `is_player_can_draw`
            if self
                .is_player_affected_by_effect(player.id(), c::EFFECT_CANNOT_DRAW)
                .is_some()
            {
                self.set_returns_i32(0);
                return Flow::Done;
            }
        }
        if *count == 0 {
            self.set_returns_i32(0);
            return Flow::Done;
        }
        let mut drawn: Vec<CardId> = Vec::new();
        self.core.adjust.overdraw[p] = false;
        for _ in 0..*count {
            let Some(id) = self.field.players[p].main.pop() else {
                self.core.adjust.overdraw[p] = true; // the loss is decided by Adjust
                break;
            };
            // the card was popped, so the effect/field hooks below must not see it in the deck
            self.card_enable_field_effect(id, false);
            self.card_cancel_field_effect(id);
            if !self.core.chains.current_chain.is_empty() {
                self.core.chains.just_sent_cards.push(id);
            }
            let card = &mut self.cards[id.0 as usize];
            card.previous = crate::card::Previous {
                controller: card.controller,
                location: card.location,
                sequence: card.sequence,
                position: card.position,
                pzone: card.pzone,
            };
            card.controller = None;
            card.reason_effect = reason_effect;
            card.reason_player = reason_player;
            card.reason = reason | c::REASON_DRAW as u32;
            card.location = 0;
            let placed = self.place_card(player, id, HAND, 0);
            debug_assert!(placed);
            self.card_enable_field_effect(id, true);
            let public = self
                .card_is_affected_by_effect(id, c::EFFECT_PUBLIC as u32)
                .is_some();
            self.cards[id.0 as usize].position = if public {
                c::POS_FACEUP
            } else {
                c::POS_FACEDOWN
            } as u32;
            drawn.push(id);
            self.card_reset(id, c::RESET_TOHAND as u32, c::RESET_EVENT as u32);
        }
        self.core.hint_timing[p] |= timing::DRAW | timing::TOHAND;
        self.adjust_instant();
        *count = drawn.len() as u32;
        let mut set = drawn.clone();
        set.sort_unstable();
        set.dedup();
        *drawn_set = set;
        if !drawn.is_empty() {
            if self.core.adjust.deck_reverse_check {
                if let Some(&ptop) = self.field.players[p].main.last() {
                    self.emit_deck_top_if_visible(player.id(), drawn.len() as u32, ptop);
                }
            }
            let public_count = drawn
                .iter()
                .filter(|&&id| {
                    self.card_is_affected_by_effect(id, c::EFFECT_PUBLIC as u32)
                        .is_some()
                })
                .count();
            let cards = &self.cards;
            let n = drawn.len() as u32;
            emit!(self, |w| {
                w.u8(c::MSG_DRAW as u8).u8(player.id()).u32(n);
                for id in &drawn {
                    let card = &cards[id.0 as usize];
                    w.u32(card.data.code).u32(card.position);
                }
            });
            if self.core.adjust.deck_reversed && public_count < drawn.len() {
                let cards = &self.cards;
                let set = drawn_set.clone();
                emit!(self, |w| {
                    w.u8(c::MSG_CONFIRM_CARDS as u8)
                        .u8(1 - player.id())
                        .u32(set.len() as u32);
                    for id in &set {
                        let k = &cards[id.0 as usize];
                        w.u32(k.data.code)
                            .u8(k.controller.map_or(2, Player::id))
                            .u8(k.location)
                            .u32(k.sequence);
                    }
                });
                self.shuffle_hand(player);
            }
            for &id in drawn_set.iter() {
                if Some(self.cards[id.0 as usize].owner) != self.cards[id.0 as usize].controller {
                    self.add_hint_effect(id, 67, 0x1000 | 0x1fe_0000);
                }
                for code in [c::EVENT_DRAW, c::EVENT_TO_HAND, c::EVENT_MOVE] {
                    self.raise_single_event(
                        id,
                        None,
                        code as u32,
                        reason_effect,
                        reason,
                        reason_player,
                        player.id(),
                        0,
                    );
                }
            }
            self.process_single_event();
            for code in [c::EVENT_DRAW, c::EVENT_TO_HAND, c::EVENT_MOVE] {
                self.raise_event_cards(
                    Some(drawn_set.clone()),
                    code as u32,
                    reason_effect,
                    reason,
                    reason_player,
                    player.id(),
                    drawn.len() as u32,
                );
            }
            self.process_instant_event();
        }
        Flow::Next
    }

    /// Upstream: `field::process(Processors::IdleCommand&)` step 0, effect-free.
    fn idle_command(
        &mut self,
        phase_to_change_to: &mut u32,
        card_to_reposition: &mut Option<CardId>,
        state: IdleStep,
    ) -> Flow {
        match state {
            IdleStep::Begin => {
                let tp = self.infos.turn_player;
                if self.core.battle.set_forced_attack {
                    self.core.battle.set_forced_attack = false;
                    self.proc.emplace(Unit::ForcedBattle { backup_phase: 0 });
                    return Flow::Restart;
                }
                self.core.battle.to_bp = !(!self.field.is_flag(c::DUEL_ATTACK_FIRST_TURN)
                    && self.infos.turn_id == 1
                    && self
                        .filter_player_effect(tp.id(), c::EFFECT_BP_FIRST_TURN)
                        .is_empty()
                    || self.infos.phase == c::PHASE_MAIN2 as u32
                    || !self
                        .filter_player_effect(tp.id(), c::EFFECT_CANNOT_BP)
                        .is_empty()
                    || self.core.battle.force_turn_end);
                self.core.battle.to_ep = true;
                if self.infos.phase == c::PHASE_MAIN1 as u32 {
                    let mzone: Vec<CardId> = self.field.players[usize::from(tp.id())]
                        .mzone
                        .iter()
                        .flatten()
                        .copied()
                        .collect();
                    let mut must_attack = false;
                    for id in mzone {
                        if self.card_is_capable_attack(id)
                            && self
                                .card_is_affected_by_effect(id, c::EFFECT_MUST_ATTACK as u32)
                                .is_some()
                        {
                            must_attack = true;
                            break;
                        }
                    }
                    if self.core.battle.to_bp
                        && (must_attack
                            || !self
                                .filter_player_effect(tp.id(), c::EFFECT_CANNOT_EP)
                                .is_empty())
                    {
                        self.core.battle.to_ep = false;
                    }
                }
                let phase = self.infos.phase;
                if (phase == c::PHASE_MAIN1 as u32
                    && !self
                        .filter_player_effect(tp.id(), c::EFFECT_SKIP_M1)
                        .is_empty())
                    || (phase == c::PHASE_MAIN2 as u32
                        && !self
                            .filter_player_effect(tp.id(), c::EFFECT_SKIP_M2)
                            .is_empty())
                    || self.core.battle.force_turn_end
                {
                    if self.core.battle.to_bp && self.core.battle.to_ep {
                        self.core.selection.select_options = vec![80, 81];
                        self.proc.emplace(Unit::SelectOption { player: tp });
                        return Flow::goto(IdleStep::ChangePhase);
                    }
                    *phase_to_change_to = if self.core.battle.to_bp { 6 } else { 7 };
                    self.reset_phase(phase);
                    self.adjust_all();
                    return Flow::goto(IdleStep::Leave);
                }
                if self.infos.phase == c::PHASE_MAIN2 as u32 && self.core.battle.skip_m2 {
                    self.core.battle.skip_m2 = false;
                    self.set_returns_i32(7);
                    return Flow::Next;
                }
                self.core.chains.select_chains.clear();
                self.core.triggers.nil_event.event_code = c::EVENT_FREE_CHAIN as u32;
                let nil_event = self.core.triggers.nil_event.clone();
                let activates: Vec<crate::ids::EffectId> = self
                    .field
                    .effects
                    .activate
                    .range(c::EVENT_FREE_CHAIN as u32);
                for e in activates {
                    self.effect_set_activate_location(e);
                    if self.effect_is_activateable(e, tp.id(), &nil_event, [false; 5]) {
                        self.core
                            .chains
                            .select_chains
                            .push(crate::chain::Chain::new(e));
                    }
                }
                let quick: Vec<crate::ids::EffectId> =
                    self.field.effects.quick_o.range(c::EVENT_FREE_CHAIN as u32);
                for e in quick {
                    self.effect_set_activate_location(e);
                    if self.effect_is_activateable(e, tp.id(), &nil_event, [false; 5]) {
                        self.core
                            .chains
                            .select_chains
                            .push(crate::chain::Chain::new(e));
                    }
                }
                let continuous: Vec<crate::ids::EffectId> = self
                    .field
                    .effects
                    .continuous
                    .range(c::EVENT_FREE_CHAIN as u32);
                for e in continuous {
                    if self.effect_handler_player(e) == tp.id()
                        && self.effect_is_activateable(e, tp.id(), &nil_event, [false; 5])
                    {
                        self.core
                            .chains
                            .select_chains
                            .push(crate::chain::Chain::new(e));
                    }
                }
                let ignition: Vec<crate::ids::EffectId> = self
                    .field
                    .effects
                    .ignition
                    .0
                    .iter()
                    .map(|&(_, e)| e)
                    .collect();
                for e in ignition {
                    self.effect_set_activate_location(e);
                    if self.effect_is_activateable(e, tp.id(), &nil_event, [false; 5]) {
                        self.core
                            .chains
                            .select_chains
                            .push(crate::chain::Chain::new(e));
                    }
                }
                let hand = self.field.players[usize::from(tp.id())].hand.clone();
                let mut summonable: Vec<CardId> = hand
                    .iter()
                    .copied()
                    .filter(|&id| self.is_can_be_summoned(id, tp))
                    .collect();
                let on_field: Vec<CardId> = self.field.players[usize::from(tp.id())]
                    .mzone
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                summonable.extend(
                    on_field
                        .into_iter()
                        .filter(|&id| self.is_can_be_summoned(id, tp)),
                );
                self.core.summoning.summonable = summonable;
                self.core.summoning.spsummonable = self.spsummonable_cards_for_idle(tp.id());
                // Cards on the field that can be summoned again (Gemini) need effects.
                let mzone: Vec<CardId> = self.field.players[usize::from(tp.id())]
                    .mzone
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                self.core.summoning.repositionable = mzone
                    .into_iter()
                    .filter(|&id| {
                        let pos = self.cards[id.0 as usize].position;
                        (pos & (c::POS_FACEUP | c::POS_FACEDOWN_ATTACK) as u32 != 0
                            && self.is_capable_change_position(id))
                            || (pos & c::POS_FACEDOWN as u32 != 0
                                && self.is_can_be_flip_summoned(id))
                    })
                    .collect();
                self.core.summoning.msetable = hand
                    .iter()
                    .copied()
                    .filter(|&id| self.is_setable_mzone(id, tp))
                    .collect();
                let mut ssetable = Vec::new();
                for &id in &hand {
                    if self.is_setable_szone(id, tp) {
                        ssetable.push(id);
                    }
                }
                self.core.summoning.ssetable = ssetable;
                self.proc.emplace(Unit::SelectIdleCmd { player: tp });
                Flow::Next
            }
            IdleStep::Choose => {
                let choice = self.returns_i32();
                let ctype = choice & 0xffff;
                if ctype == 5 {
                    let sel = (choice >> 16) as usize;
                    let tp = self.infos.turn_player;
                    let mut newchain = self.core.chains.select_chains.remove(sel);
                    let e = newchain.triggering_effect;
                    if u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_CONTINUOUS != 0 {
                        self.core.chains.select_chains.clear();
                        let (player, evt) = (
                            self.effect_handler_player(e),
                            self.core.triggers.nil_event.clone(),
                        );
                        self.solve_continuous_effect(player, e, evt);
                        return Flow::goto(IdleStep::FreeChain);
                    }
                    let handler = self
                        .effect_get_handler(e)
                        .expect("an activated effect has a handler");
                    newchain.flag = 0;
                    newchain.chain_id =
                        u16::try_from(self.field.next_field_id() & 0xffff).expect("masked");
                    newchain.evt = crate::chain::TEvent {
                        event_code: self.effects[e.0 as usize].code,
                        event_player: crate::chain::PLAYER_NONE,
                        reason_player: crate::chain::PLAYER_NONE,
                        ..Default::default()
                    };
                    let mut st = newchain.clone();
                    self.chain_set_triggering_state(&mut st, handler);
                    newchain = st;
                    newchain.triggering_player = tp.id();
                    self.core.chains.new_chains.push(newchain);
                    self.cards[handler.0 as usize].status |= c::STATUS_CHAINING as u32;
                    self.effect_dec_count(e, tp.id());
                    self.core.chains.select_chains.clear();
                    self.proc.emplace(Unit::AddChain);
                    self.proc.emplace(Unit::QuickEffect {
                        skip_freechain: false,
                        priority_player: tp.opponent(),
                        is_opponent: false,
                    });
                    self.core.triggers.priorities = [false; 2];
                    return Flow::Next;
                }
                if ctype == 8 {
                    let tp = self.infos.turn_player;
                    self.shuffle_hand(tp);
                    self.infos.can_shuffle = false;
                    return Flow::Restart;
                }
                if ctype == 4 {
                    // `ssetable_cards[sel]`: set a Spell/Trap
                    let target = self.core.summoning.ssetable[(choice >> 16) as usize];
                    let controller = self.cards[target.0 as usize].controller.expect("in hand");
                    self.proc.emplace(Unit::SpellSet {
                        setplayer: controller,
                        toplayer: controller,
                        target,
                    });
                    return Flow::Restart;
                }
                if ctype == 1 {
                    self.core.summoning.summon_cancelable = true;
                    let target = self.core.summoning.spsummonable[(choice >> 16) as usize];
                    self.proc.emplace(Unit::SpSummonRule {
                        sumplayer: self.infos.turn_player.id(),
                        target,
                        summon_type: 0,
                        proc_effect: None,
                        is_mid_chain: false,
                        group: None,
                        it: 0,
                    });
                    return Flow::Restart;
                }
                if ctype == 0 {
                    self.core.summoning.summon_cancelable = true;
                    let target = self.core.summoning.summonable[(choice >> 16) as usize];
                    self.proc.emplace(Unit::SummonRule {
                        player: self.infos.turn_player,
                        target,
                        zone: 0x1f,
                        ignore_count: false,
                        proc_effect: None,
                        min_tribute: 0,
                        extra: None,
                        max_allowed: 0,
                    });
                    return Flow::Restart;
                }
                if ctype == 3 {
                    self.core.summoning.summon_cancelable = true;
                    let target = self.core.summoning.msetable[(choice >> 16) as usize];
                    let controller = self.cards[target.0 as usize].controller.expect("in hand");
                    self.proc.emplace(Unit::MonsterSet {
                        player: controller,
                        target,
                        zone: 0x1f,
                        ignore_count: false,
                        proc_effect: None,
                        min_tribute: 0,
                        extra: None,
                        max_allowed: 0,
                    });
                    return Flow::Restart;
                }
                if ctype == 2 {
                    // `repositionable_cards[sel]`
                    let target = self.core.summoning.repositionable[(choice >> 16) as usize];
                    let tp = self.infos.turn_player;
                    let pos = self.cards[target.0 as usize].position;
                    if pos == c::POS_FACEUP_ATTACK as u32 || pos == c::POS_FACEUP_DEFENSE as u32 {
                        self.core.phase_action = true;
                        let npos = if pos == c::POS_FACEUP_ATTACK as u32 {
                            c::POS_FACEUP_DEFENSE
                        } else {
                            c::POS_FACEUP_ATTACK
                        };
                        self.change_position_one(
                            target,
                            npos as u32,
                            self.infos.turn_player.id(),
                            false,
                        );
                        self.adjust_all();
                        self.proc.emplace(Unit::PointEvent {
                            skip_trigger: false,
                            skip_freechain: false,
                            skip_new: false,
                        });
                    } else if pos == c::POS_FACEDOWN_ATTACK as u32 {
                        // turned to face-down Defense Position or Flip Summoned: the player chooses
                        *card_to_reposition = Some(target);
                        let mut positions = 0;
                        if self.is_capable_change_position(target) {
                            positions |= c::POS_FACEDOWN_DEFENSE as u32;
                        }
                        if self.is_can_be_flip_summoned(target) {
                            positions |= c::POS_FACEUP_ATTACK as u32;
                        }
                        self.proc.emplace(Unit::SelectPosition {
                            player: tp,
                            code: self.cards[target.0 as usize].data.code,
                            positions,
                        });
                        return Flow::goto(IdleStep::Reposition);
                    } else {
                        let controller = self.cards[target.0 as usize].controller.unwrap_or(tp);
                        self.proc.emplace(Unit::FlipSummon {
                            player: controller,
                            target,
                        });
                    }
                    self.cards[target.0 as usize].status |= c::STATUS_FORM_CHANGED as u32;
                    return Flow::Restart;
                }
                if ctype < 6 {
                    self.unsupported(format!("idle command {ctype} is not ported yet"));
                    return Flow::Done;
                }
                // BP (6) or EP (7): the opponent gets a window first
                let tp = self.infos.turn_player;
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_EVENT as u8)
                        .u8(tp.opponent().id())
                        .u64(23);
                });
                self.core.hint_timing[usize::from(tp.id())] = timing::MAIN_END;
                self.proc.emplace(Unit::QuickEffect {
                    skip_freechain: false,
                    priority_player: tp.opponent(),
                    is_opponent: false,
                });
                self.core.triggers.priorities[usize::from(tp.id())] = true;
                self.core.triggers.priorities[usize::from(tp.opponent().id())] = false;
                *phase_to_change_to = ctype as u32;
                Flow::goto(IdleStep::EndAnnounce)
            }
            IdleStep::Chain => {
                self.clear_chain_limit();
                let chained: Vec<CardId> = self
                    .core
                    .chains
                    .current_chain
                    .iter()
                    .filter_map(|ch| self.effect_get_handler(ch.triggering_effect))
                    .collect();
                for h in chained {
                    self.cards[h.0 as usize].status &= !(c::STATUS_CHAINING as u32);
                }
                self.proc.emplace(Unit::SolveChain {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                Flow::Restart
            }
            IdleStep::FreeChain => {
                // after a continuous `EVENT_FREE_CHAIN` effect chosen from the idle list
                self.adjust_instant();
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                Flow::Restart
            }
            IdleStep::EndAnnounce => {
                // end announce: a chain started in the Battle/End Phase window is resolved first
                self.clear_chain_limit();
                if !self.core.chains.current_chain.is_empty() {
                    let chained: Vec<CardId> = self
                        .core
                        .chains
                        .current_chain
                        .iter()
                        .filter_map(|ch| self.effect_get_handler(ch.triggering_effect))
                        .collect();
                    for h in chained {
                        self.cards[h.0 as usize].status &= !(c::STATUS_CHAINING as u32);
                    }
                    self.proc.emplace(Unit::SolveChain {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                    return Flow::Restart;
                }
                self.reset_phase(self.infos.phase);
                self.adjust_all();
                Flow::Next
            }
            IdleStep::Leave => {
                self.set_returns_i32(*phase_to_change_to as i32);
                self.infos.can_shuffle = true;
                Flow::Done
            }
            IdleStep::ChangePhase => {
                *phase_to_change_to = if self.returns_i32() == 0 { 6 } else { 7 };
                self.reset_phase(self.infos.phase);
                self.adjust_all();
                Flow::goto(IdleStep::Leave)
            }
            IdleStep::Reposition => {
                let target = card_to_reposition
                    .take()
                    .expect("set by the step that asked for the position");
                let tp = self.infos.turn_player;
                if self.returns_i32() == c::POS_FACEUP_ATTACK as i32 {
                    let player = self.cards[target.0 as usize].controller.unwrap_or(tp);
                    self.proc.emplace(Unit::FlipSummon { player, target });
                } else {
                    self.core.phase_action = true;
                    let position = c::POS_FACEDOWN_DEFENSE as u32;
                    self.change_position_one(target, position, tp.id(), false);
                    self.adjust_all();
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                self.cards[target.0 as usize].status |= c::STATUS_FORM_CHANGED as u32;
                Flow::Restart
            }
            IdleStep::Invalid => {
                unreachable!("IdleCommand step {} needs effects or summons", state as u16)
            }
        }
    }

    /// Upstream: `field::process(Processors::ActivateEffect&)`.
    fn activate_effect_unit(&mut self, e: crate::ids::EffectId, state: ActivateEffectStep) -> Flow {
        match state {
            ActivateEffectStep::Begin => {
                let handler = self
                    .effect_get_handler(e)
                    .expect("an activated effect has a handler");
                let player = self.cards[handler.0 as usize]
                    .controller
                    .expect("on the field or in hand")
                    .id();
                self.core.triggers.nil_event.event_code = c::EVENT_FREE_CHAIN as u32;
                let nil_event = self.core.triggers.nil_event.clone();
                if !self.effect_is_activateable(e, player, &nil_event, [false; 5]) {
                    return Flow::Done;
                }
                let mut newchain = crate::chain::Chain::new(e);
                newchain.flag = 0;
                newchain.chain_id =
                    u16::try_from(self.field.next_field_id() & 0xffff).expect("masked");
                newchain.evt = crate::chain::TEvent {
                    event_code: self.effects[e.0 as usize].code,
                    event_player: crate::chain::PLAYER_NONE,
                    reason_player: crate::chain::PLAYER_NONE,
                    ..Default::default()
                };
                self.chain_set_triggering_state(&mut newchain, handler);
                newchain.triggering_player = player;
                self.core.chains.new_chains.push(newchain);
                self.cards[handler.0 as usize].status |= c::STATUS_CHAINING as u32;
                self.effect_dec_count(e, player);
                self.proc.emplace(Unit::AddChain);
                self.proc.emplace(Unit::QuickEffect {
                    skip_freechain: false,
                    priority_player: Player::from_id(player).expect("a player").opponent(),
                    is_opponent: false,
                });
                self.core.triggers.priorities = [false; 2];
                Flow::Next
            }
            ActivateEffectStep::Finish => {
                self.clear_chain_limit();
                let chained: Vec<CardId> = self
                    .core
                    .chains
                    .current_chain
                    .iter()
                    .filter_map(|ch| self.effect_get_handler(ch.triggering_effect))
                    .collect();
                for h in chained {
                    self.cards[h.0 as usize].status &= !(c::STATUS_CHAINING as u32);
                }
                self.proc.emplace(Unit::SolveChain {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::SelectIdleCmd&)` step 0.
    fn select_idle_cmd(&mut self, player: Player, state: PromptState) -> Flow {
        if state == PromptState::Answer {
            let r = self.returns_i32();
            let (t, sel) = ((r & 0xffff) as u32, (r >> 16) as u32 as usize);
            let hand = self.field.players[usize::from(player.id())].hand.len();
            let invalid = t > 8
                || (t == 0 && sel >= self.core.summoning.summonable.len())
                || (t == 1 && sel >= self.core.summoning.spsummonable.len())
                || (t == 2 && sel >= self.core.summoning.repositionable.len())
                || (t == 3 && sel >= self.core.summoning.msetable.len())
                || (t == 4 && sel >= self.core.summoning.ssetable.len())
                || (t == 5 && sel >= self.core.chains.select_chains.len())
                || (t == 6
                    && (self.infos.phase != c::PHASE_MAIN1 as u32 || !self.core.battle.to_bp))
                || (t == 7 && !self.core.battle.to_ep)
                || (t == 8 && !(self.infos.can_shuffle && hand > 1));
            if invalid {
                emit!(self, |w| {
                    w.u8(c::MSG_RETRY as u8);
                });
                return Flow::Next;
            }
            return Flow::Done;
        }
        let info = |cards: &[crate::card::Card], id: CardId, w: &mut Writer| {
            let card = &cards[id.0 as usize];
            w.u32(card.data.code)
                .u8(card.controller.map_or(2, Player::id))
                .u8(card.location);
            w.u32(card.sequence);
        };
        let (summon, spsummon, repos, mset, sset) = (
            self.core.summoning.summonable.clone(),
            self.core.summoning.spsummonable.clone(),
            self.core.summoning.repositionable.clone(),
            self.core.summoning.msetable.clone(),
            self.core.summoning.ssetable.clone(),
        );
        self.core
            .chains
            .select_chains
            .sort_by_key(|ch| self.effects[ch.triggering_effect.0 as usize].id);
        let activations: Vec<(u32, u8, u8, u32, u64, u8)> = self
            .core
            .chains
            .select_chains
            .iter()
            .map(|ch| {
                let d = &self.effects[ch.triggering_effect.0 as usize];
                let k = &self.cards[self
                    .effect_get_handler(ch.triggering_effect)
                    .expect("an activated effect has a handler")
                    .0 as usize];
                let mode = self.effect_get_client_mode(ch.triggering_effect);
                (
                    k.data.code,
                    k.controller.map_or(2, Player::id),
                    k.location,
                    k.sequence,
                    d.description,
                    mode,
                )
            })
            .collect();
        let cards = &self.cards;
        let to_bp = self.infos.phase == c::PHASE_MAIN1 as u32 && self.core.battle.to_bp;
        let to_ep = self.core.battle.to_ep;
        let shuffle =
            self.infos.can_shuffle && self.field.players[usize::from(player.id())].hand.len() > 1;
        emit!(self, |w| {
            w.u8(c::MSG_SELECT_IDLECMD as u8).u8(player.id());
            w.u32(summon.len() as u32);
            for &id in &summon {
                info(cards, id, w);
            }
            w.u32(spsummon.len() as u32);
            for &id in &spsummon {
                info(cards, id, w);
            }
            w.u32(repos.len() as u32);
            for &id in &repos {
                let card = &cards[id.0 as usize];
                w.u32(card.data.code)
                    .u8(card.controller.map_or(2, Player::id))
                    .u8(card.location)
                    .u8(card.sequence as u8);
            }
            w.u32(mset.len() as u32);
            for &id in &mset {
                info(cards, id, w);
            }
            w.u32(sset.len() as u32);
            for &id in &sset {
                info(cards, id, w);
            }
            w.u32(activations.len() as u32);
            for &(code, controler, location, sequence, description, mode) in &activations {
                w.u32(code)
                    .u8(controler)
                    .u8(location)
                    .u32(sequence)
                    .u64(description)
                    .u8(mode);
            }
            w.u8(u8::from(to_bp))
                .u8(u8::from(to_ep))
                .u8(u8::from(shuffle));
        });
        self.proc.awaiting = Some(player);
        Flow::Next
    }

    /// Upstream: `field::process(Processors::PhaseEvent&)`, effect-free: both players pass.
    fn phase_event(
        &mut self,
        phase: u32,
        is_opponent: &mut bool,
        priority_passed: &mut bool,
        state: PhaseStep,
    ) -> Flow {
        match state {
            PhaseStep::Begin => {
                let skip_code = match phase as u64 {
                    c::PHASE_DRAW => Some(c::EFFECT_SKIP_DP),
                    c::PHASE_STANDBY => Some(c::EFFECT_SKIP_SP),
                    c::PHASE_BATTLE_START | c::PHASE_BATTLE => Some(c::EFFECT_SKIP_BP),
                    c::PHASE_END => Some(c::EFFECT_SKIP_EP),
                    _ => None,
                };
                if skip_code.is_some_and(|code| {
                    self.core.battle.force_turn_end
                        || !self
                            .filter_player_effect(self.infos.turn_player.id(), code)
                            .is_empty()
                }) {
                    return Flow::goto(PhaseStep::Reset);
                }
                self.core.triggers.nil_event.event_code = c::EVENT_PHASE as u32 + phase;
                self.core.triggers.nil_event.event_player = self.infos.turn_player.id();
                if !self.core.adjust.hand_adjusted {
                    self.core.hint_timing[usize::from(self.infos.turn_player.id())] =
                        match phase as u64 {
                            c::PHASE_DRAW => timing::DRAW_PHASE,
                            c::PHASE_STANDBY => timing::STANDBY_PHASE,
                            c::PHASE_BATTLE_START => timing::BATTLE_START,
                            c::PHASE_BATTLE => timing::BATTLE_END,
                            _ => timing::END_PHASE,
                        };
                }
                let tp = self.infos.turn_player;
                let check_player = if *is_opponent { tp.opponent() } else { tp };
                self.core.chains.select_chains.clear();
                let phase_event = self.core.triggers.nil_event.event_code;
                let nil_event = self.core.triggers.nil_event.clone();
                let (mut tf_count, mut to_count) = (0, 0);
                for e in self.field.effects.trigger_f.range(phase_event) {
                    self.effect_set_activate_location(e);
                    if !self.effect_is_activateable(e, check_player.id(), &nil_event, [false; 5]) {
                        continue;
                    }
                    self.effects[e.0 as usize].id = self.field.next_field_id();
                    self.core
                        .chains
                        .select_chains
                        .push(crate::chain::Chain::new(e));
                    tf_count += 1;
                }
                let mut cn_count = 0;
                for e in self.field.effects.continuous.range(phase_event) {
                    // `effects.continuous_effect` may change in `is_activateable`
                    if self.effect_handler_player(e) != check_player.id()
                        || !self.effect_is_activateable(
                            e,
                            check_player.id(),
                            &nil_event,
                            [false; 5],
                        )
                    {
                        continue;
                    }
                    self.effects[e.0 as usize].id = self.field.next_field_id();
                    self.core
                        .chains
                        .select_chains
                        .push(crate::chain::Chain::new(e));
                    cn_count += 1;
                }
                let mut free_chain_count = 0;
                // all effects taking control non-permanently are only until End Phase, not until Turn end
                for e in self.field.effects.pheff.clone() {
                    let d = &self.effects[e.0 as usize];
                    if u64::from(d.code) != c::EFFECT_SET_CONTROL
                        || u64::from(d.reset_flag) & u64::from(phase) == 0
                    {
                        continue;
                    }
                    let (reset_flag, reset_count, handler) =
                        (u64::from(d.reset_flag), d.reset_count, d.handler);
                    let pid = self.effect_handler_player(e);
                    let tp = self.infos.turn_player.id();
                    if pid != check_player.id()
                        || !((reset_flag & c::RESET_SELF_TURN != 0 && pid == tp)
                            || (reset_flag & c::RESET_OPPO_TURN != 0 && pid != tp))
                        || reset_count != 1
                    {
                        continue;
                    }
                    let handler = handler.expect("a control effect has a handler");
                    if self.effect_get_value(e, Some(handler), &[])
                        != self.cards[handler.0 as usize]
                            .controller
                            .map_or(-1, |p| i64::from(p.id()))
                    {
                        continue;
                    }
                    self.core
                        .chains
                        .select_chains
                        .push(crate::chain::Chain::new(e));
                    cn_count += 1;
                }
                self.core.triggers.spe_effect[usize::from(check_player.id())] = 0;
                if !self.core.adjust.hand_adjusted {
                    for e in self.field.effects.trigger_o.range(phase_event) {
                        self.effect_set_activate_location(e);
                        if !self.effect_is_activateable(
                            e,
                            check_player.id(),
                            &nil_event,
                            [false; 5],
                        ) {
                            continue;
                        }
                        self.effects[e.0 as usize].id = self.field.next_field_id();
                        self.core
                            .chains
                            .select_chains
                            .push(crate::chain::Chain::new(e));
                        to_count += 1;
                        self.core.triggers.spe_effect[usize::from(check_player.id())] += 1;
                    }
                    // (the hint timing was set above)
                    let free_event = self.core.triggers.nil_event.clone();
                    let activates: Vec<crate::ids::EffectId> = self
                        .field
                        .effects
                        .activate
                        .range(c::EVENT_FREE_CHAIN as u32);
                    for e in activates {
                        self.effect_set_activate_location(e);
                        if !self.effect_is_chainable(e, check_player.id())
                            || !self.effect_is_activateable(
                                e,
                                check_player.id(),
                                &free_event,
                                [false; 5],
                            )
                        {
                            continue;
                        }
                        self.effects[e.0 as usize].id = self.field.next_field_id();
                        self.core
                            .chains
                            .select_chains
                            .push(crate::chain::Chain::new(e));
                        if self.check_hint_timing(e)
                            || self.check_cteffect_hint(e, check_player.id())
                        {
                            self.core.triggers.spe_effect[usize::from(check_player.id())] += 1;
                        }
                        free_chain_count += 1;
                    }
                    let quick: Vec<crate::ids::EffectId> =
                        self.field.effects.quick_o.range(c::EVENT_FREE_CHAIN as u32);
                    for e in quick {
                        self.effect_set_activate_location(e);
                        if !self.effect_is_chainable(e, check_player.id())
                            || !self.effect_is_activateable(
                                e,
                                check_player.id(),
                                &free_event,
                                [false; 5],
                            )
                        {
                            continue;
                        }
                        self.effects[e.0 as usize].id = self.field.next_field_id();
                        self.core
                            .chains
                            .select_chains
                            .push(crate::chain::Chain::new(e));
                        if self.check_hint_timing(e) {
                            self.core.triggers.spe_effect[usize::from(check_player.id())] += 1;
                        }
                        free_chain_count += 1;
                    }
                    let continuous: Vec<crate::ids::EffectId> = self
                        .field
                        .effects
                        .continuous
                        .range(c::EVENT_FREE_CHAIN as u32);
                    for e in continuous {
                        if self.effect_handler_player(e) != check_player.id()
                            || !self.effect_is_activateable(
                                e,
                                check_player.id(),
                                &free_event,
                                [false; 5],
                            )
                        {
                            continue;
                        }
                        self.effects[e.0 as usize].id = self.field.next_field_id();
                        self.core
                            .chains
                            .select_chains
                            .push(crate::chain::Chain::new(e));
                        free_chain_count += 1;
                    }
                }
                if self.core.chains.select_chains.is_empty() {
                    self.set_returns_i32(-1);
                    return Flow::goto(PhaseStep::Ask);
                }
                if tf_count == 0 && cn_count == 1 && to_count == 0 && free_chain_count == 0 {
                    self.set_returns_i32(0);
                    return Flow::goto(PhaseStep::Ask);
                }
                let hint = match self.infos.phase as u64 {
                    c::PHASE_DRAW => 20,
                    c::PHASE_STANDBY => 21,
                    c::PHASE_BATTLE_START => 28,
                    c::PHASE_BATTLE => 25,
                    _ => 26,
                };
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_EVENT as u8)
                        .u8(check_player.id())
                        .u64(hint);
                });
                if tf_count == 0 && to_count == 1 && free_chain_count == 0 && cn_count == 0 {
                    let handler =
                        self.handler_of(self.core.chains.select_chains[0].triggering_effect);
                    self.proc.emplace(Unit::SelectEffectYesNo {
                        player: check_player,
                        description: 0,
                        card: handler,
                    });
                    return Flow::Next;
                }
                let spe_count =
                    u8::try_from(self.core.triggers.spe_effect[usize::from(check_player.id())])
                        .unwrap_or(u8::MAX);
                self.proc.emplace(Unit::SelectChain {
                    player: check_player,
                    spe_count,
                    forced: tf_count + cn_count > 0,
                });
                Flow::goto(PhaseStep::Ask)
            }
            PhaseStep::Adjust => {
                self.set_returns_i32(self.returns_i32() - 1);
                Flow::Next
            }
            PhaseStep::Ask => {
                if self.returns_i32() == -1 {
                    if *priority_passed {
                        return Flow::goto(PhaseStep::CheckEnd);
                    }
                    *priority_passed = true;
                    *is_opponent = !*is_opponent;
                    return Flow::Restart;
                }
                *priority_passed = false;
                let sel = usize::try_from(self.returns_i32()).expect("a selected index");
                let e = self.core.chains.select_chains[sel].triggering_effect;
                let kind = u64::from(self.effects[e.0 as usize].kind);
                if kind & c::EFFECT_TYPE_ACTIONS == 0 {
                    // a control effect that lasts until this phase ends (see the `EFFECT_SET_CONTROL` scan in step 0)
                    let control =
                        u64::from(self.effects[e.0 as usize].code) == c::EFFECT_SET_CONTROL;
                    self.require(control, "hint effects in a phase window are not ported yet");
                    self.remove_swept_effect(e);
                    self.adjust_all();
                    return Flow::goto(PhaseStep::Resolve);
                }
                if kind & c::EFFECT_TYPE_CONTINUOUS != 0 {
                    self.core.chains.select_chains.clear();
                    let (player, evt) = (
                        self.effect_handler_player(e),
                        self.core.triggers.nil_event.clone(),
                    );
                    self.solve_continuous_effect(player, e, evt);
                    return Flow::goto(PhaseStep::Resolve);
                }
                let mut chain = self.core.chains.select_chains.remove(sel);
                let handler = self.handler_of(e);
                let tp = self.infos.turn_player;
                let check_player = if *is_opponent { tp.opponent() } else { tp };
                chain.flag = 0;
                chain.chain_id =
                    u16::try_from(self.field.next_field_id() & 0xffff).expect("masked");
                chain.evt = self.core.triggers.nil_event.clone();
                self.chain_set_triggering_state(&mut chain, handler);
                chain.triggering_player = check_player.id();
                self.core.chains.new_chains.push(chain);
                self.cards[handler.0 as usize].status |= c::STATUS_CHAINING as u32;
                self.effect_dec_count(e, check_player.id());
                self.core.chains.select_chains.clear();
                self.proc.emplace(Unit::AddChain);
                let quick_player = if self.field.is_flag(c::DUEL_INVERTED_QUICK_PRIORITY) {
                    check_player
                } else {
                    check_player.opponent()
                };
                self.proc.emplace(Unit::QuickEffect {
                    skip_freechain: false,
                    priority_player: quick_player,
                    is_opponent: false,
                });
                self.core.triggers.priorities = [false; 2];
                Flow::Next
            }
            PhaseStep::Chain => {
                self.clear_chain_limit();
                let chained: Vec<CardId> = self
                    .core
                    .chains
                    .current_chain
                    .iter()
                    .filter_map(|ch| self.effect_get_handler(ch.triggering_effect))
                    .collect();
                for h in chained {
                    self.cards[h.0 as usize].status &= !(c::STATUS_CHAINING as u32);
                }
                self.proc.emplace(Unit::SolveChain {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                Flow::Restart
            }
            PhaseStep::Resolve => {
                self.adjust_instant();
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                Flow::Restart
            }
            PhaseStep::CheckEnd => {
                if phase as u64 != c::PHASE_END {
                    return Flow::goto(PhaseStep::Reset);
                }
                let tp = self.infos.turn_player;
                let hand = self.field.players[usize::from(tp.id())].hand.clone();
                let mut limit = 6usize;
                if let Some(&last) = self
                    .filter_player_effect(tp.id(), c::EFFECT_HAND_LIMIT)
                    .last()
                {
                    limit =
                        usize::try_from(self.effect_get_value(last, None, &[]).max(0)).unwrap_or(0);
                }
                if hand.len() <= limit || self.field.is_flag(c::DUEL_NO_HAND_LIMIT) {
                    return Flow::goto(PhaseStep::Reset);
                }
                self.core.selection.select_cards = hand.clone();
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(tp.id())
                        .u64(501);
                });
                let to_discard = u8::try_from(hand.len() - limit).unwrap_or(u8::MAX);
                self.proc.emplace(Unit::SelectCard {
                    player: tp,
                    cancelable: false,
                    min: to_discard,
                    max: to_discard,
                });
                Flow::Next
            }
            PhaseStep::DiscardHand => {
                let tp = self.infos.turn_player;
                if !self.return_cards.list.is_empty() {
                    let list = self.return_cards.list.clone();
                    self.send_to_grave(
                        list,
                        (c::REASON_RULE | c::REASON_DISCARD | c::REASON_ADJUST) as u32,
                        Some(tp),
                        None,
                    );
                }
                Flow::Next
            }
            PhaseStep::Settle => {
                self.core.adjust.hand_adjusted = true;
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                *is_opponent = false;
                *priority_passed = false;
                Flow::Restart
            }
            PhaseStep::Reset => {
                self.core.hint_timing[usize::from(self.infos.turn_player.id())] = 0;
                self.reset_phase(phase);
                self.adjust_all();
                Flow::Next
            }
            PhaseStep::Clear => {
                self.core.triggers.quick_f_chain.clear();
                self.events.instant_event.clear();
                self.events.point_event.clear();
                self.events.delayed_activate_event.clear();
                self.events.full_event.clear();
                Flow::Done
            }
            PhaseStep::Finish => Flow::Next,
        }
    }

    /// The shared preamble of `field::get_cteffect` / `check_cteffect_hint`: the effect is the plain activation of a
    /// Continuous Trap (no cost, target or operation, on `EVENT_FREE_CHAIN`).
    fn is_cteffect_shape(&self, e: crate::ids::EffectId) -> bool {
        let d = &self.effects[e.0 as usize];
        d.handler.is_some_and(|h| {
            u64::from(self.cards[h.0 as usize].data.card_type) == c::TYPE_TRAP | c::TYPE_CONTINUOUS
        }) && u64::from(d.kind) & c::EFFECT_TYPE_ACTIVATE != 0
            && u64::from(d.code) == c::EVENT_FREE_CHAIN
            && d.cost == 0
            && d.target == 0
            && d.operation == 0
    }

    /// The events a Continuous Trap's own trigger / quick effect keyed by `code` can answer: the nil event for a free
    /// chain or phase code, otherwise the point and instant events with that code.
    fn cteffect_events(&mut self, code: u32) -> Vec<crate::chain::TEvent> {
        if u64::from(code) == c::EVENT_FREE_CHAIN
            || code == c::EVENT_PHASE as u32 + self.infos.phase
        {
            self.core.triggers.nil_event.event_code = code;
            vec![self.core.triggers.nil_event.clone()]
        } else {
            self.events
                .point_event
                .iter()
                .chain(self.events.instant_event.iter())
                .filter(|ev| ev.event_code == code)
                .cloned()
                .collect()
        }
    }

    /// The trigger and quick effects (in range) on the handler's field-effect list, keyed by event code.
    fn cteffect_candidates(&self, e: crate::ids::EffectId) -> Vec<(u32, crate::ids::EffectId)> {
        let handler = self
            .effect_get_handler(e)
            .expect("a Continuous Trap activation has a handler");
        let want = c::EFFECT_TYPE_TRIGGER_F | c::EFFECT_TYPE_TRIGGER_O | c::EFFECT_TYPE_QUICK_O;
        self.cards[handler.0 as usize]
            .effects
            .field
            .0
            .iter()
            .copied()
            .filter(|&(_, fe)| {
                u64::from(self.effects[fe.0 as usize].kind) & want != 0
                    && crate::effects::in_range(
                        &self.effects[fe.0 as usize],
                        &self.cards[handler.0 as usize],
                        false,
                    )
            })
            .collect()
    }

    /// Upstream: `field::get_cteffect_evt`.
    fn get_cteffect_evt(
        &mut self,
        fe: crate::ids::EffectId,
        player: u8,
        ev: &crate::chain::TEvent,
        store: bool,
    ) -> bool {
        if !self.effect_is_activateable(fe, player, ev, [false, false, false, false, true]) {
            return false;
        }
        if store {
            let mut ch = crate::chain::Chain::new(fe);
            ch.evt = ev.clone();
            self.core.chains.select_chains.push(ch);
            self.core
                .selection
                .select_options
                .push(self.effects[fe.0 as usize].description);
        }
        true
    }

    /// Upstream: `field::get_cteffect`: whether a Continuous Trap's activation may instead use one of its own trigger
    /// or quick effects; with `store` the candidates are left in `select_chains` / `select_options`.
    pub(crate) fn get_cteffect(
        &mut self,
        e: crate::ids::EffectId,
        player: u8,
        store: bool,
    ) -> bool {
        if !self.is_cteffect_shape(e) {
            return false;
        }
        if store {
            self.core.chains.select_chains.clear();
            self.core.selection.select_options.clear();
        }
        for (code, fe) in self.cteffect_candidates(e) {
            for ev in self.cteffect_events(code) {
                if self.get_cteffect_evt(fe, player, &ev, store) && !store {
                    return true;
                }
            }
        }
        store && !self.core.chains.select_chains.is_empty()
    }

    /// Upstream: `field::check_cteffect_hint`.
    pub(crate) fn check_cteffect_hint(&mut self, e: crate::ids::EffectId, player: u8) -> bool {
        if !self.is_cteffect_shape(e) {
            return false;
        }
        for (code, fe) in self.cteffect_candidates(e) {
            let free = u64::from(code) == c::EVENT_FREE_CHAIN
                || code == (c::EVENT_PHASE | u64::from(self.infos.phase)) as u32;
            for ev in self.cteffect_events(code) {
                if self.get_cteffect_evt(fe, player, &ev, false)
                    && (!free
                        || u64::from(code) != c::EVENT_FREE_CHAIN
                        || self.check_hint_timing(fe))
                {
                    return true;
                }
            }
        }
        false
    }

    /// Upstream: `field::check_hint_timing`.
    pub(crate) fn check_hint_timing(&self, e: crate::ids::EffectId) -> bool {
        let d = &self.effects[e.0 as usize];
        let ht = self.core.hint_timing;
        if self.effect_handler_player(e) == 0 {
            d.hint_timing[0] & ht[0] != 0 || d.hint_timing[1] & ht[1] != 0
        } else {
            d.hint_timing[0] & ht[1] != 0 || d.hint_timing[1] & ht[0] != 0
        }
    }

    /// Upstream: `field::shuffle(playerid, LOCATION_HAND)`.
    pub(crate) fn shuffle_hand(&mut self, player: Player) {
        let p = usize::from(player.id());
        if self.field.players[p].hand.is_empty() {
            return;
        }
        let all_faceup = self.field.players[p]
            .hand
            .iter()
            .all(|id| self.cards[id.0 as usize].position & c::POS_FACEUP as u32 != 0);
        if all_faceup {
            self.core.adjust.shuffle_hand_check[p] = false;
            return;
        }
        let len = self.field.players[p].hand.len();
        if len > 1 {
            for i in 0..len - 1 {
                let r = self.rng.next_in_range(
                    i32::try_from(i).expect("small"),
                    i32::try_from(len - 1).expect("small"),
                );
                self.field.players[p]
                    .hand
                    .swap(i, usize::try_from(r).expect("in range"));
            }
            self.field.reset_sequence(&mut self.cards, player, HAND);
        }
        self.core.adjust.shuffle_hand_check[p] = false;
        let codes: Vec<u32> = self.field.players[p]
            .hand
            .iter()
            .map(|id| self.cards[id.0 as usize].data.code)
            .collect();
        emit!(self, |w| {
            w.u8(c::MSG_SHUFFLE_HAND as u8)
                .u8(player.id())
                .u32(codes.len() as u32);
            for code in &codes {
                w.u32(*code);
            }
        });
        // the client forgets card hints when the hand is shuffled: re-send them
        let hand = self.field.players[p].hand.clone();
        for id in hand {
            let fx = self.cards[id.0 as usize].effects.clone();
            // upstream walks `card::indexer`, an `unordered_map` keyed by pointer: libstdc++ yields the newest
            // insertion first when the buckets do not collide, which newest-effect-first reproduces
            let mut all: Vec<_> = [&fx.single, &fx.field, &fx.equip, &fx.target, &fx.xmaterial]
                .into_iter()
                .flat_map(|k| k.0.iter().map(|&(_, e)| e))
                .collect();
            all.sort_by_key(|e| std::cmp::Reverse(e.0));
            for e in all {
                let d = &self.effects[e.0 as usize];
                if d.flag[0] & 0x0400_0000 != 0 && d.flag[0] & 0x0800 == 0 {
                    let (description, card) = (d.description, &self.cards[id.0 as usize]);
                    emit!(self, |w| {
                        w.u8(c::MSG_CARD_HINT as u8);
                        card.write_info_location(w);
                        w.u8(c::CHINT_DESC_ADD as u8).u64(description);
                    });
                }
            }
        }
    }

    /// Upstream: `field::shuffle(playerid, LOCATION_EXTRA)`: the face-down part of the Extra Deck.
    pub(crate) fn shuffle_extra(&mut self, player: Player) {
        let p = usize::from(player.id());
        let len = self.field.players[p].extra.len();
        let upper = len.saturating_sub(self.field.players[p].extra_p_count as usize);
        if len == 0 {
            return;
        }
        if !self.field.is_flag(c::DUEL_PSEUDO_SHUFFLE) && upper > 1 {
            for i in 0..upper - 1 {
                let r = self.rng.next_in_range(
                    i32::try_from(i).expect("small"),
                    i32::try_from(upper - 1).expect("small"),
                );
                self.field.players[p]
                    .extra
                    .swap(i, usize::try_from(r).expect("in range"));
            }
            self.field
                .reset_sequence(&mut self.cards, player, crate::field::EXTRA);
        }
        let codes: Vec<u32> = self.field.players[p]
            .extra
            .iter()
            .map(|id| self.cards[id.0 as usize].data.code)
            .collect();
        emit!(self, |w| {
            w.u8(c::MSG_SHUFFLE_EXTRA as u8)
                .u8(player.id())
                .u32(codes.len() as u32);
            for code in &codes {
                w.u32(*code);
            }
        });
    }

    /// Upstream: `field::shuffle(playerid, LOCATION_DECK)`.
    pub(crate) fn shuffle_deck(&mut self, player: Player) {
        let p = usize::from(player.id());
        let len = self.field.players[p].main.len();
        if len == 0 {
            return;
        }
        if !self.field.is_flag(c::DUEL_PSEUDO_SHUFFLE) && len > 1 {
            for i in 0..len - 1 {
                let r = self.rng.next_in_range(
                    i32::try_from(i).expect("small"),
                    i32::try_from(len - 1).expect("small"),
                );
                self.field.players[p]
                    .main
                    .swap(i, usize::try_from(r).expect("in range"));
            }
            self.field
                .reset_sequence(&mut self.cards, player, crate::field::DECK);
        }
        emit!(self, |w| {
            w.u8(c::MSG_SHUFFLE_DECK as u8).u8(player.id());
        });
        self.core.adjust.shuffle_deck_check[p] = false;
        if self.core.adjust.deck_reverse_check {
            if let Some(&ptop) = self.field.players[p].main.last() {
                self.emit_deck_top_if_visible(player.id(), 0, ptop);
            }
        }
    }

    // ---- effect-free rules used by the idle command ----

    /// Upstream: `card::is_summonable_card`.
    pub(crate) fn is_summonable_card(&mut self, id: CardId) -> bool {
        let t = self.cards[id.0 as usize].data.card_type as u64;
        t & c::TYPE_MONSTER != 0
            && t & (c::TYPE_RITUAL
                | c::TYPE_SPSUMMON
                | c::TYPE_FUSION
                | c::TYPE_SYNCHRO
                | c::TYPE_XYZ
                | c::TYPE_LINK
                | c::TYPE_TOKEN
                | c::TYPE_TRAPMONSTER)
                == 0
            && self
                .card_is_affected_by_effect(
                    id,
                    u32::try_from(c::EFFECT_UNSUMMONABLE_CARD).expect("fits"),
                )
                .is_none()
    }

    /// Upstream: `field::get_summon_count_limit`: 1, or the largest `EFFECT_SET_SUMMON_COUNT_LIMIT` value affecting the player.
    pub(crate) fn summon_count_limit(&mut self, player: u8) -> u32 {
        if self.field.is_flag(c::DUEL_UNLIMITED_SUMMONS) {
            return i32::MAX as u32 - 100;
        }
        let mut count = 1i32;
        for e in self.filter_player_effect(player, c::EFFECT_SET_SUMMON_COUNT_LIMIT) {
            count = count.max(self.effect_get_value(e, None, &[]) as i32);
        }
        count as u32
    }

    /// Tributes needed for an ordinary Summon/Set: `(min, max)`. Upstream: `card::get_summon_tribute_count`.
    pub(crate) fn tribute_count(&mut self, id: CardId) -> (u32, u32) {
        let (mut min, mut max): (i32, i32) = match self.card_get_level(id) {
            0..=4 => return (0, 0),
            5..=6 => (1, 1),
            _ => (2, 2),
        };
        let (mut minul, mut maxul) = (0i32, 0i32);
        for e in self.card_filter_effect(id, c::EFFECT_DECREASE_TRIBUTE as u32, true) {
            let dec = self.effect_get_value(e, Some(id), &[]) as i32;
            let d = &self.effects[e.0 as usize];
            if d.flag[0] & crate::chain::eflag::COUNT_LIMIT == 0 {
                minul = minul.max(dec & 0xffff);
                maxul = maxul.max(dec >> 16);
            } else if d.count_limit > 0 {
                min -= dec & 0xffff;
                max -= dec >> 16;
            }
        }
        min -= minul;
        max -= maxul;
        min = min.max(0);
        max = max.max(min);
        (min as u32, max as u32)
    }

    /// `SummonRule` step 6's Tribute shortfall: the `EFFECT_DECREASE_TRIBUTE` effects that made up for Tributes not paid
    /// (hints for the effects used, count-limited ones are spent).
    fn spend_decrease_tribute(&mut self, target: CardId, paid: usize) {
        let mut min = match self.card_get_level(target) {
            0..=4 => 0,
            5..=6 => 1,
            _ => 2,
        } - paid as i32;
        if min <= 0 {
            return;
        }
        let hint = |this: &mut Self, e: crate::ids::EffectId| {
            if let Some(h) = this.effects[e.0 as usize].handler {
                let code = this.cards[h.0 as usize].data.code;
                emit!(this, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_CARD as u8)
                        .u8(0)
                        .u64(u64::from(code));
                });
            }
        };
        let effects = self.card_filter_effect(target, c::EFFECT_DECREASE_TRIBUTE as u32, true);
        let limited = |this: &Self, e: crate::ids::EffectId| {
            this.effects[e.0 as usize].flag[0] & crate::chain::eflag::COUNT_LIMIT != 0
        };
        let (mut minul, mut pdec) = (0i32, None);
        for &e in &effects {
            if !limited(self, e) {
                let dec = self.effect_get_value(e, Some(target), &[]) as i32;
                if minul < (dec & 0xffff) {
                    minul = dec & 0xffff;
                    pdec = Some(e);
                }
            }
        }
        if let Some(e) = pdec {
            min -= minul;
            hint(self, e);
        }
        for with_target in [true, false] {
            for &e in &effects {
                let d = &self.effects[e.0 as usize];
                if limited(self, e) && d.count_limit > 0 && (d.target != 0) == with_target {
                    let dec = self.effect_get_value(e, Some(target), &[]) as i32;
                    min -= dec & 0xffff;
                    self.effect_dec_count(e, crate::chain::PLAYER_NONE);
                    hint(self, e);
                    if min <= 0 {
                        break;
                    }
                }
            }
        }
    }

    /// Upstream: the `release_param` assignment of `field::get_summon_release_list`: a card counts as three Tributes
    /// under `EFFECT_TRIPLE_TRIBUTE`, two under `EFFECT_DOUBLE_TRIBUTE` (both valued per `target`), else one.
    pub(crate) fn set_summon_release_param(&mut self, id: CardId, target: CardId) -> u32 {
        let param = if self
            .card_is_affected_by_effect_for(id, c::EFFECT_TRIPLE_TRIBUTE as u32, target)
            .is_some()
        {
            3
        } else if self
            .card_is_affected_by_effect_for(id, c::EFFECT_DOUBLE_TRIBUTE as u32, target)
            .is_some()
        {
            2
        } else {
            1
        };
        self.cards[id.0 as usize].release_param = param;
        param
    }

    /// Upstream: `field::get_summon_release_list`: the Tributable cards for `target` (own monsters, the opponent's
    /// when `ex`, cards named by `EFFECT_ADD_EXTRA_TRIBUTE` effects whose value matches `pos`), the `EFFECT_EXTRA_RELEASE`
    /// list, the `EFFECT_EXTRA_RELEASE_SUM` one-of list, and the Tribute total (largest one-of card included).
    /// Each list is in `cardid` order, like upstream's `card_set`.
    pub(crate) fn get_summon_release_list(
        &mut self,
        target: CardId,
        mg: Option<&[CardId]>,
        ex: bool,
        releasable: u32,
        pos: u32,
    ) -> SummonReleaseList {
        let p = self.cards[target.0 as usize]
            .controller
            .map_or(0, |q| usize::from(q.id()));
        let mut ex_tribute: Vec<CardId> = Vec::new();
        for peff in self.card_filter_effect(target, c::EFFECT_ADD_EXTRA_TRIBUTE as u32, true) {
            if self.effect_get_value(peff, None, &[]) as u32 & pos != 0 {
                ex_tribute.extend(self.filter_inrange_cards(peff));
            }
        }
        ex_tribute.sort_unstable();
        ex_tribute.dedup();
        let (mut release, mut ex_list, mut oneof, mut rcount, mut oneof_max) =
            (Vec::new(), Vec::new(), Vec::new(), 0u32, 0u32);
        let own: Vec<CardId> = self.field.players[p]
            .mzone
            .iter()
            .flatten()
            .copied()
            .collect();
        for id in own {
            let seq = self.cards[id.0 as usize].sequence;
            if (releasable >> seq) & 1 == 0
                || !self.card_is_releasable_by_summon(id, p as u8, Some(target))
            {
                continue;
            }
            if mg.is_some_and(|m| !m.contains(&id)) {
                continue;
            }
            release.push(id);
            rcount += self.set_summon_release_param(id, target);
        }
        let theirs: Vec<CardId> = self.field.players[1 - p]
            .mzone
            .iter()
            .flatten()
            .copied()
            .collect();
        for id in theirs {
            let seq = self.cards[id.0 as usize].sequence;
            if (releasable >> (seq + 16)) & 1 == 0
                || !self.card_is_releasable_by_summon(id, p as u8, Some(target))
            {
                continue;
            }
            if mg.is_some_and(|m| !m.contains(&id)) {
                continue;
            }
            let weight = self.set_summon_release_param(id, target);
            if self
                .card_is_affected_by_effect(id, c::EFFECT_EXTRA_RELEASE as u32)
                .is_some()
            {
                ex_list.push(id);
                rcount += weight;
            } else if ex || ex_tribute.contains(&id) {
                release.push(id);
                rcount += weight;
            } else if let Some(pe) =
                self.card_is_affected_by_effect(id, c::EFFECT_EXTRA_RELEASE_SUM as u32)
            {
                let d = &self.effects[pe.0 as usize];
                if d.flag[0] & crate::chain::eflag::COUNT_LIMIT != 0 && d.count_limit == 0 {
                    continue;
                }
                oneof.push(id);
                oneof_max = oneof_max.max(weight);
            }
        }
        for id in ex_tribute {
            if u64::from(self.cards[id.0 as usize].location) == c::LOCATION_MZONE
                || !self.card_is_releasable_by_summon(id, p as u8, Some(target))
            {
                continue;
            }
            release.push(id);
            rcount += self.set_summon_release_param(id, target);
        }
        release.sort_unstable();
        release.dedup();
        ex_list.sort_unstable();
        oneof.sort_unstable();
        SummonReleaseList {
            release,
            ex_list,
            oneof,
            rcount: rcount + oneof_max,
        }
    }

    /// Upstream: `field::check_tribute`: can `min..=max` Tributes (weighted by `release_param`) be found for `target`
    /// within `zone`, given the `releasable` mask and the position mask `pos` of `EFFECT_ADD_EXTRA_TRIBUTE`?
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn check_tribute_full(
        &mut self,
        target: CardId,
        min: i32,
        max: i32,
        mg: Option<&[CardId]>,
        toplayer: u8,
        zone: u32,
        releasable: u32,
        pos: u32,
    ) -> bool {
        let sumplayer = self.cards[target.0 as usize]
            .controller
            .map_or(0, |q| q.id());
        let ex = toplayer == 1 - sumplayer;
        let SummonReleaseList {
            release,
            ex_list,
            rcount: m,
            ..
        } = self.get_summon_release_list(target, mg, ex, releasable, pos);
        let max = max.min(m as i32);
        if min > max {
            return false;
        }
        let reason = crate::zones::LOCATION_REASON_TOFIELD;
        let zone = zone
            & 0x1f
            & self.forced_zones(
                Some(target),
                toplayer,
                c::LOCATION_MZONE as u8,
                sumplayer,
                reason,
            );
        let mut ct = self
            .tofield_count(
                Some(target),
                toplayer,
                c::LOCATION_MZONE as u8,
                sumplayer,
                reason,
                zone,
            )
            .0;
        if ct <= 0 && max <= 0 {
            return false;
        }
        let to_check = if !ex_list.is_empty() && ex_list.len() as i32 >= min {
            &ex_list
        } else {
            &release
        };
        let mut s = 0;
        for id in to_check {
            let k = &self.cards[id.0 as usize];
            if u64::from(k.location) == c::LOCATION_MZONE
                && k.controller.is_some_and(|q| q.id() == toplayer)
            {
                s += 1;
                if (zone >> k.sequence) & 1 != 0 {
                    ct += 1;
                }
            }
        }
        if ct <= 0 {
            return false;
        }
        let max = max - ex_list.len() as i32;
        let fcount = self.mzone_limit(toplayer, sumplayer, reason);
        if s < -fcount + 1 {
            return false;
        }
        let max = max.max(0);
        max >= -fcount + 1
    }

    /// `field::check_tribute(target, min, max, nullptr, controler, zone, releasable, pos)`.
    pub(crate) fn check_tribute(
        &mut self,
        target: CardId,
        player: Player,
        min: u32,
        max: u32,
        zone: u32,
        releasable: u32,
        pos: u32,
    ) -> bool {
        self.check_tribute_full(
            target,
            min as i32,
            max as i32,
            None,
            player.id(),
            zone,
            releasable,
            pos,
        )
    }

    /// Upstream: `card::is_can_be_summoned(playerid, FALSE, nullptr, 0)` without effects.
    fn is_can_be_summoned(&mut self, id: CardId, player: Player) -> bool {
        self.is_can_be_summoned_ignoring(id, player, false)
    }

    /// `card::is_can_be_summoned(playerid, ignore_count, nullptr, 0)` without effects.
    pub(crate) fn is_can_be_summoned_ignoring(
        &mut self,
        id: CardId,
        player: Player,
        ignore_count: bool,
    ) -> bool {
        self.is_can_be_summoned_with(id, player, ignore_count, None, 0, 0x1f)
    }

    /// Upstream: `card::is_can_be_summoned(playerid, ignore_count, peffect, min_tribute, zone)`.
    pub(crate) fn is_can_be_summoned_with(
        &mut self,
        id: CardId,
        player: Player,
        ignore_count: bool,
        peffect: Option<crate::ids::EffectId>,
        min_tribute: u32,
        zone: u32,
    ) -> bool {
        if !self.is_summonable_card(id) {
            return false;
        }
        if let Some(re) = self.core.reason_effect {
            if self.effects[re.0 as usize].handler == Some(id) {
                self.effects[re.0 as usize].status |= c::EFFECT_STATUS_SUMMON_SELF as u16;
            }
        }
        let p = usize::from(player.id());
        let extra_count = self
            .card_is_affected_by_effect(id, c::EFFECT_EXTRA_SUMMON_COUNT as u32)
            .is_some();
        if !ignore_count
            && (self.core.summoning.extra_summon[p] || !extra_count)
            && self.core.summoning.summon_count[p] >= self.summon_count_limit(p as u8)
        {
            return false;
        }
        if self.cards[id.0 as usize].status & c::STATUS_FORBIDDEN as u32 != 0 {
            return false;
        }
        if !self.check_cost_condition(id, c::EFFECT_SUMMON_COST as u32, player.id()) {
            return false;
        }
        if self.cards[id.0 as usize].location == MZONE {
            // a Gemini summon
            if self.cards[id.0 as usize].position & c::POS_FACEDOWN as u32 != 0 {
                return false;
            }
            if self
                .card_is_affected_by_effect(id, c::EFFECT_GEMINI_SUMMONABLE as u32)
                .is_none()
                || self
                    .card_is_affected_by_effect(id, c::EFFECT_GEMINI_STATUS as u32)
                    .is_some()
            {
                return false;
            }
            return self.player_can_summon_card(0x1200_0000, player.id(), id, player.id(), false)
                && self
                    .card_is_affected_by_effect(id, c::EFFECT_CANNOT_SUMMON as u32)
                    .is_none();
        }
        if self
            .card_is_affected_by_effect(id, c::EFFECT_CANNOT_SUMMON as u32)
            .is_some()
        {
            return false;
        }
        let (res, procs) =
            self.card_filter_summon_procedure(id, player, ignore_count, min_tribute, zone);
        if let Some(pe) = peffect {
            return res >= 0
                && self.card_check_summon_procedure(
                    id,
                    pe,
                    player,
                    ignore_count,
                    min_tribute,
                    zone,
                );
        }
        !procs.is_empty() || (res != 0 && res != -2)
    }

    /// Upstream: `card::is_capable_change_position` without effects.
    fn is_capable_change_position(&mut self, id: CardId) -> bool {
        let card = &self.cards[id.0 as usize];
        let s = card.status as u64;
        if s & c::STATUS_FORM_CHANGED != 0 {
            return false;
        }
        let summoned_turn =
            s & (c::STATUS_SUMMON_TURN | c::STATUS_FLIP_SUMMON_TURN | c::STATUS_SPSUMMON_TURN) != 0;
        if summoned_turn
            && (card.summon_player == card.controller
                || !self.field.is_flag(c::DUEL_CAN_REPOS_IF_NON_SUMPLAYER))
        {
            return false;
        }
        let t = u64::from(card.data.card_type);
        if (t & c::TYPE_LINK != 0 && t & c::TYPE_MONSTER != 0) || card.announce_count != 0 {
            return false;
        }
        // `STATUS_FORBIDDEN` is not modelled; the two effect checks come after it upstream
        if self
            .card_is_affected_by_effect(id, c::EFFECT_CANNOT_CHANGE_POSITION as u32)
            .is_some()
        {
            return false;
        }
        let controller = self.cards[id.0 as usize].controller.map_or(0, |p| p.id());
        self.filter_player_effect(controller, c::EFFECT_CANNOT_CHANGE_POSITION)
            .is_empty()
    }

    /// Upstream: `card::is_can_be_flip_summoned` without effects.
    fn is_can_be_flip_summoned(&mut self, id: CardId) -> bool {
        let card = &self.cards[id.0 as usize];
        let s = card.status as u64;
        if s & c::STATUS_FORM_CHANGED != 0 {
            return false;
        }
        let summoned_turn =
            s & (c::STATUS_SUMMON_TURN | c::STATUS_FLIP_SUMMON_TURN | c::STATUS_SPSUMMON_TURN) != 0;
        if summoned_turn
            && (card.summon_player == card.controller
                || !self.field.is_flag(c::DUEL_CAN_REPOS_IF_NON_SUMPLAYER))
        {
            return false;
        }
        if card.announce_count > 0 {
            return false;
        }
        if !(card.location == MZONE && card.position & c::POS_FACEDOWN as u32 != 0) {
            return false;
        }
        let Some(controller) = card.controller else {
            return true;
        };
        if self.check_unique_onfield(id, controller.id(), c::LOCATION_MZONE as u32, None) {
            return false;
        }
        if !self.player_can_flip_summon_card(controller.id(), id)
            || self.cards[id.0 as usize].status as u64 & c::STATUS_FORBIDDEN != 0
            || self
                .card_is_affected_by_effect(id, c::EFFECT_CANNOT_FLIP_SUMMON as u32)
                .is_some()
            || self
                .card_is_affected_by_effect(id, c::EFFECT_CANNOT_CHANGE_POSITION as u32)
                .is_some()
        {
            return false;
        }
        // `check_cost_condition(EFFECT_FLIPSUMMON_COST, playerid)`
        self.check_cost_condition(id, c::EFFECT_FLIPSUMMON_COST as u32, controller.id())
    }

    /// Upstream: `card::is_setable_mzone(playerid, FALSE, nullptr, 0)`.
    fn is_setable_mzone(&mut self, id: CardId, player: Player) -> bool {
        self.card_is_setable_mzone(id, player, false, None, 0, 0x1f)
    }

    /// The `EFFECT_CANNOT_SSET` part of `card::is_setable_szone` / `field::is_player_can_sset`:
    /// true when the card itself or a player-level effect forbids setting `id` as `player`.
    pub(crate) fn sset_blocked(&mut self, id: CardId, player: u8) -> bool {
        if self
            .card_is_affected_by_effect(id, c::EFFECT_CANNOT_SSET as u32)
            .is_some()
        {
            return true;
        }
        for e in self.filter_player_effect(player, c::EFFECT_CANNOT_SSET) {
            let target = self.effects[e.0 as usize].target;
            if target == 0 {
                return true;
            }
            let args = [
                crate::effects::CArg::Effect(Some(e)),
                crate::effects::CArg::Card(id),
                crate::effects::CArg::Int(i64::from(player)),
            ];
            if self.check_condition_args(target, &args) {
                return true;
            }
        }
        false
    }

    /// Upstream: `card::is_setable_szone(playerid, FALSE)`.
    fn is_setable_szone(&mut self, id: CardId, player: Player) -> bool {
        self.card_setable_szone(id, player.id(), false)
            .unwrap_or(false)
    }
}

/// The result of `field::get_summon_release_list` / `get_release_list`.
#[derive(Default, Clone)]
pub(crate) struct SummonReleaseList {
    /// `release_list`.
    pub(crate) release: Vec<CardId>,
    /// `ex_list` (`EFFECT_EXTRA_RELEASE`).
    pub(crate) ex_list: Vec<CardId>,
    /// `ex_list_oneof` (`EFFECT_EXTRA_RELEASE_SUM`).
    pub(crate) oneof: Vec<CardId>,
    /// The returned Tribute total.
    pub(crate) rcount: u32,
}
