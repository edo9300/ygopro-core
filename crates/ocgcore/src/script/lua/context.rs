//! Lending the host's mutable state (later: the `Duel`) to native functions.
//!
//! Plan section 4.3: a Rust->Lua call lends `&mut T` to the script layer for its
//! duration, and script functions get it back through their [`Cx`]. Soundness argument:
//!
//! * [`State::lend`] takes `&mut T`, so for the whole call nothing else can touch `T`.
//! * [`Cx::context`] hands out `&mut T` tied to `&mut Cx`, so only one such reference exists
//!   at a time, and [`Cx::exec`] (re-entering Lua) needs `&mut Cx` too: the borrow checker forces
//!   any context reference to be dead before a native calls back into Lua.
//! * `lend` saves and restores the previous context (also on panic), so lends nest.

use super::{ffi, Cx, LuaError, State};
use std::any::TypeId;
use std::ffi::{c_void, CString};

/// A type-erased lent context.
#[derive(Debug, Clone, Copy)]
pub(super) struct Lent {
    ptr: *mut c_void,
    type_id: TypeId,
}

impl Lent {
    pub(super) fn new(ptr: *mut c_void, type_id: TypeId) -> Self {
        Self { ptr, type_id }
    }
}

impl State {
    /// Runs `f` with `ctx` lent to every native function called during it.
    ///
    /// The previous context, if any, is restored afterwards, even if `f` panics.
    pub fn lend<T: 'static, R>(&mut self, ctx: &mut T, f: impl FnOnce(&mut State) -> R) -> R {
        struct Restore<'a>(&'a std::cell::Cell<Option<Lent>>, Option<Lent>);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.set(self.1);
            }
        }
        let cell: *const std::cell::Cell<Option<Lent>> = &raw const self.data.context;
        // SAFETY: `cell` points into the boxed `StateData`, which `f`'s `&mut State` cannot move
        // or free; the guard only runs `Cell::set` before this function returns or unwinds.
        let guard = Restore(unsafe { &*cell }, self.data.context.get());
        self.data.context.set(Some(Lent { ptr: std::ptr::from_mut(ctx).cast(), type_id: TypeId::of::<T>() }));
        let r = f(self);
        drop(guard);
        r
    }
}

impl Cx<'_> {
    /// The lent context, if one of type `T` is lent. Upstream: `lua_get<duel*>(L)`.
    pub fn context<T: 'static>(&mut self) -> Option<&mut T> {
        let lent = self.data().context.get()?;
        if lent.type_id != TypeId::of::<T>() {
            return None;
        }
        // SAFETY: `lend` stored a pointer derived from an exclusive `&mut T` that stays borrowed
        // until `lend` returns, and `&mut self` guarantees this is the only live reference to it
        // (see the module docs for why re-entry cannot alias).
        Some(unsafe { &mut *lent.ptr.cast::<T>() })
    }

    /// Compiles and runs `source` from inside a native function (a protected call), so the
    /// script can call back into native functions. Errors are returned, never raised.
    ///
    /// # Errors
    /// [`LuaError`] on a syntax or runtime error.
    pub fn exec(&mut self, source: &[u8], name: &str) -> Result<(), LuaError> {
        let cname = CString::new(name).unwrap_or_default();
        // SAFETY: valid state; the protected call catches Lua errors, and the stack is restored to
        // its height on entry (a failed load/call leaves one error value, popped below).
        unsafe {
            let _balanced = super::balance::Balanced::new(self.l, "Cx::exec");
            let top = ffi::lua_gettop(self.l);
            let mut st = ffi::luaL_loadbufferx(self.l, source.as_ptr().cast(), source.len(), cname.as_ptr(), std::ptr::null());
            if st == ffi::LUA_OK {
                st = ffi::lua_pcallk(self.l, 0, 0, 0, 0, None);
            }
            if st == ffi::LUA_OK {
                return Ok(());
            }
            let p = ffi::lua_tolstring(self.l, -1, std::ptr::null_mut());
            let msg = if p.is_null() { String::new() } else { std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned() };
            ffi::lua_settop(self.l, top);
            Err(match st {
                ffi::LUA_ERRSYNTAX => LuaError::Syntax(msg),
                ffi::LUA_ERRMEM => LuaError::Memory,
                _ => LuaError::Runtime(msg),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Flow, ScriptError};
    use super::*;

    #[derive(Default)]
    struct Log(Vec<String>);

    fn log(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let n = cx.integer(1).ok_or_else(|| ScriptError::new("need int"))?;
        let log = cx.context::<Log>().ok_or_else(|| ScriptError::new("no context"))?;
        log.0.push(format!("log {n}"));
        Ok(Flow::Return)
    }

    /// A native that mutates the context, re-enters Lua (which calls `log` again), then mutates again.
    fn nest(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        cx.context::<Log>().ok_or_else(|| ScriptError::new("no context"))?.0.push("enter".into());
        cx.exec(b"log(2); log(3)", "=inner").map_err(|e| ScriptError::new(e.to_string()))?;
        cx.context::<Log>().ok_or_else(|| ScriptError::new("no context"))?.0.push("leave".into());
        Ok(Flow::Return)
    }

    fn state() -> State {
        let mut s = State::new();
        s.register("log", log);
        s.register("nest", nest);
        s
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn natives_mutate_the_lent_context_and_the_caller_sees_it_after() {
        let mut s = state();
        let mut l = Log::default();
        s.lend(&mut l, |s| s.exec(b"log(1); log(4)", "=t")).unwrap();
        assert_eq!(l.0, ["log 1", "log 4"]);
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn nested_reentry_native_to_lua_to_native() {
        let mut s = state();
        let mut l = Log::default();
        s.lend(&mut l, |s| s.exec(b"log(1); nest(); log(9)", "=t")).unwrap();
        assert_eq!(l.0, ["log 1", "enter", "log 2", "log 3", "leave", "log 9"]);
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn no_context_or_wrong_type_is_reported_not_ub() {
        let mut s = state();
        match s.exec(b"log(1)", "=t") {
            Err(LuaError::Runtime(m)) => assert!(m.contains("no context"), "{m}"),
            other => panic!("{other:?}"),
        }
        let mut wrong = 5u32;
        match s.lend(&mut wrong, |s| s.exec(b"log(1)", "=t")) {
            Err(LuaError::Runtime(m)) => assert!(m.contains("no context"), "{m}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn lends_nest_and_restore_the_previous_context() {
        let mut s = state();
        let (mut outer, mut inner) = (Log::default(), Log::default());
        s.lend(&mut outer, |s| {
            s.exec(b"log(1)", "=t").unwrap();
            s.lend(&mut inner, |s| s.exec(b"log(2)", "=t")).unwrap();
            s.exec(b"log(3)", "=t").unwrap();
        });
        assert_eq!(outer.0, ["log 1", "log 3"]);
        assert_eq!(inner.0, ["log 2"]);
        // and outside any lend there is no context again
        assert!(s.exec(b"log(1)", "=t").is_err());
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn context_is_restored_when_the_closure_panics() {
        let mut s = state();
        let mut l = Log::default();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            s.lend(&mut l, |_| panic!("boom"));
        }));
        assert!(caught.is_err());
        assert!(s.exec(b"log(1)", "=t").is_err(), "context must not outlive the failed lend");
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn script_errors_inside_nested_calls_propagate_to_the_outer_script() {
        let mut s = state();
        let mut l = Log::default();
        s.register("nest_bad", |cx: &mut Cx<'_>| {
            cx.exec(b"error('inner failure')", "=inner").map_err(|e| ScriptError::new(e.to_string()))?;
            Ok(Flow::Return)
        });
        let r = s.lend(&mut l, |s| s.exec(b"nest_bad()", "=t"));
        assert!(matches!(r, Err(LuaError::Runtime(m)) if m.contains("inner failure")));
        // the state is still usable and balanced
        s.lend(&mut l, |s| s.exec(b"log(7)", "=t")).unwrap();
        assert_eq!(l.0, ["log 7"]);
    }
}

/// Which attack or defense value to compute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stat {
    /// `card::get_attack`.
    Attack,
    /// `card::get_defense`.
    Defense,
    /// `card::get_base_attack`.
    BaseAttack,
    /// `card::get_base_defense`.
    BaseDefense,
}

/// One value `Duel.GetChainInfo` reports.
#[derive(Debug, Clone)]
pub enum ChainInfo {
    /// An integer.
    Int(i64),
    /// An effect, or nil.
    Effect(Option<crate::ids::EffectId>),
    /// A group, or nil.
    Group(Option<crate::ids::GroupId>),
    /// A boolean.
    Bool(bool),
    /// A table of setcodes.
    Setcodes(Vec<u16>),
    /// A flag whose value is not tracked yet (the call is recorded as unported).
    Unsupported,
    /// A flag that is not a `CHAININFO_*` value.
    Invalid,
}

/// What native functions may do to the duel that is running them. Implemented by `Duel`; the
/// trait object keeps native functions non-generic over the host type.
/// The destination asked by `Card.IsAbleTo*`.
#[derive(Debug, Clone, Copy)]
pub enum SendTo {
    /// `Card.IsAbleToHand`.
    Hand,
    /// `Card.IsAbleToGrave`.
    Grave,
    /// `Card.IsAbleToRemove`.
    Remove,
}

/// The optional printed-data overrides of `Card.Recreate`.
#[derive(Debug, Default, Clone)]
pub struct CardDataPatch {
    /// New alias code.
    pub alias: Option<u32>,
    /// New archetype setcodes (empty keeps the old ones).
    pub setcodes: Vec<u16>,
    /// New type bits.
    pub card_type: Option<u32>,
    /// New level, rank or link rating.
    pub level: Option<u32>,
    /// New attribute.
    pub attribute: Option<u32>,
    /// New race.
    pub race: Option<u64>,
    /// New ATK.
    pub attack: Option<i32>,
    /// New DEF.
    pub defense: Option<i32>,
    /// New left pendulum scale.
    pub left_scale: Option<u32>,
    /// New right pendulum scale.
    pub right_scale: Option<u32>,
    /// New link markers.
    pub link_marker: Option<u32>,
}

pub(crate) trait DuelAccess {
    /// Sends a line to the host log. Upstream: `duel::handle_message`.
    fn log_from_script(&mut self, message: &str);
    /// Sends a debug-type line to the host log (`OCG_LOG_TYPE_FOR_DEBUG`).
    fn log_debug(&mut self, message: &str);
    /// Sends an error line to the host log.
    fn log_error(&mut self, message: &str);
    /// The source of a script the host provides; `None` if it has none by that name.
    fn script_source(&mut self, name: &str) -> Option<Vec<u8>>;
    /// Creates a group of these cards (kept in the C++ container order). Upstream: `new_group`.
    fn new_group(&mut self, cards: Vec<crate::ids::CardId>) -> crate::ids::GroupId;
    /// The cards of a group, in container order; empty for an unknown group.
    fn group_cards(&self, group: crate::ids::GroupId) -> Vec<crate::ids::CardId>;
    /// A group's data; `None` for an unknown group.
    fn group_mut(&mut self, group: crate::ids::GroupId) -> Option<&mut crate::script::GroupData>;
    /// Records the Lua object that represents the group.
    fn set_group_handle(&mut self, group: crate::ids::GroupId, handle: super::ObjHandle);
    /// Creates an effect owned by `owner`, with `effect_owner` set from the reason player.
    /// Upstream: `duel::new_effect`.
    fn new_effect(&mut self, owner: crate::ids::CardId) -> crate::ids::EffectId;
    /// An effect's data; `None` for an unknown effect.
    fn effect_mut(&mut self, effect: crate::ids::EffectId) -> Option<&mut crate::script::effect::EffectData>;
    /// Registers an effect on a card. Upstream: `card::add_effect`; returns the effect id.
    ///
    /// # Errors
    /// A message when the registration is not supported yet.
    fn register_effect(&mut self, card: crate::ids::CardId, effect: crate::ids::EffectId) -> Result<u32, String>;
    /// The effects of `code` that apply to the card, sorted by id. Upstream: `card::filter_effect`.
    fn reset_card(&mut self, card: crate::ids::CardId, id: u32, reset_type: u32);
    /// `Duel.RegisterEffect`. Upstream: `field::add_effect(effect, player)`.
    ///
    /// # Errors
    /// A message when the registration is not supported yet.
    fn register_global_effect(&mut self, effect: crate::ids::EffectId, player: u8) -> Result<(), String>;
    /// `Effect:CheckCountLimit(player)`.
    fn effect_check_count(&mut self, effect: crate::ids::EffectId, player: u8) -> bool;
    /// `Effect:UseCountLimit(player, count, oath_only)` (`restore` for `RestoreCountLimit`).
    fn effect_use_count(&mut self, effect: crate::ids::EffectId, player: u8, count: u32, oath_only: bool, restore: bool);
    /// `Effect:Reset()`.
    fn reset_effect_object(&mut self, effect: crate::ids::EffectId);
    /// Upstream: `core.reason_effect`.
    fn reason_effect(&self) -> Option<crate::ids::EffectId>;
    fn single_effects_with_code(&self, card: crate::ids::CardId, code: u32) -> Vec<crate::ids::EffectId>;
    fn filter_effect(&mut self, card: crate::ids::CardId, code: u32) -> Vec<crate::ids::EffectId>;
    /// Upstream: `effect::get_handler_player`.
    fn effect_handler_player(&self, effect: crate::ids::EffectId) -> u8;
    /// `effect::get_handler`: the Xyz monster for an Xyz-material effect, else the registered handler.
    fn effect_handler_card(&self, effect: crate::ids::EffectId) -> Option<crate::ids::CardId>;
    /// `effect::get_owner`: the Xyz monster for an Xyz-material effect, else the owner.
    fn effect_owner_card(&self, effect: crate::ids::EffectId) -> Option<crate::ids::CardId>;
    /// The Lua object of an effect.
    fn effect_handle(&self, effect: crate::ids::EffectId) -> super::ObjHandle;
    /// A player's life points; `None` unless the player is 0 or 1.
    /// `Card.IsAbleTo{Hand,Grave,Remove}`; `None` when a CANNOT_TO_* effect exists (not ported).
    fn card_able_to(&mut self, card: crate::ids::CardId, to: SendTo, player: Option<u8>, pos: u32) -> Option<bool>;
    fn card_able_to_args(&mut self, card: crate::ids::CardId, kind: u8, player: Option<u8>, pos: u32, reason: u32, re: Option<crate::ids::EffectId>) -> bool;
    fn card_able_to_cost(&mut self, card: crate::ids::CardId, to: SendTo, player: Option<u8>, pos: u32, re: Option<crate::ids::EffectId>) -> bool;
    /// `filter_player_effect` for one code (player flag effects).
    fn player_effects_with_code(&mut self, player: u8, code: u32) -> Vec<crate::ids::EffectId>;
    /// `field::is_player_affected_by_effect`: the first such effect.
    fn player_affected_by_effect(&mut self, player: u8, code: u32) -> Option<crate::ids::EffectId>;
    /// `field::get_player_effect`: every available aura effect for the player (any code when 0).
    fn player_effects_any_code(&mut self, player: u8, code: u32) -> Vec<crate::ids::EffectId>;
    /// `field::remove_effect` for a field-only effect.
    fn remove_global_effect(&mut self, effect: crate::ids::EffectId);
    /// `Duel.GetActivityCount` for one activity type; `None` for an invalid one.
    fn activity_count(&self, player: u8, activity: u8) -> Option<u32>;
    fn is_able_to_enter_bp(&mut self) -> bool;
    /// Queues `Duel.Damage` / `Duel.Recover`.
    fn pay_lp_cost(&mut self, player: u8, cost: u32);
    fn discard_hand(&mut self, player: u8, cards: Vec<crate::ids::CardId>, min: u16, max: u16, reason: u32);
    fn lp_change(&mut self, player: u8, amount: u32, recover: bool, reason: u32, reason_player: Option<u8>, is_step: bool);
    fn rd_complete(&mut self);
    /// `card::fusion_check`.
    fn card_fusion_check(&mut self, card: crate::ids::CardId, fusion: Option<crate::ids::GroupId>, forced: Option<crate::ids::GroupId>, chkf: u64) -> bool;
    /// `card::check_fusion_substitute`.
    fn card_check_fusion_substitute(&mut self, card: crate::ids::CardId, fcard: crate::ids::CardId) -> bool;
    /// `card::is_fusion_summonable_card`.
    fn card_is_fusion_summonable_card(&mut self, card: crate::ids::CardId, summon_type: u32) -> bool;
    /// Queues `Processors::SelectFusion`.
    fn queue_select_fusion(&mut self, player: u8, card: crate::ids::CardId, fusion: Option<crate::ids::GroupId>, forced: Option<crate::ids::GroupId>, chkf: u64);
    /// The materials the chosen fusion effect stored (`core.fusion_materials`).
    fn current_fusion_materials(&self) -> Vec<crate::ids::CardId>;
    /// The effects `Duel.MajesticCopy` copies from a card: its initial effects that are not plain single-card flag effects.
    fn majestic_source_effects(&mut self, card: crate::ids::CardId) -> Vec<crate::ids::EffectId>;
    /// Prepares a clone for `Duel.MajesticCopy` and registers it on `card`.
    fn majestic_register(&mut self, card: crate::ids::CardId, effect: crate::ids::EffectId, reset: u32, reset_count: u16) -> Result<(), String>;
    /// `field::get_player_count`.
    fn players_count(&self, player: u8) -> u32;
    /// `field::tag_swap`.
    fn tag_swap_native(&mut self, player: u8);
    /// `field::special_summon` (queued).
    #[allow(clippy::too_many_arguments)]
    fn special_summon(&mut self, cards: Vec<crate::ids::CardId>, sumtype: u32, sumplayer: u8, playerid: u8, nocheck: bool, nolimit: bool, positions: u32, zone: u32);
    /// `field::special_summon_step` (queued).
    #[allow(clippy::too_many_arguments)]
    fn special_summon_step(&mut self, card: crate::ids::CardId, sumtype: u32, sumplayer: u8, playerid: u8, nocheck: bool, nolimit: bool, positions: u32, zone: u32);
    /// `field::special_summon_complete` (queued); false when there is nothing to complete.
    fn special_summon_complete(&mut self) -> bool;
    /// `card::is_can_be_special_summoned`.
    #[allow(clippy::too_many_arguments)]
    fn card_can_be_special_summoned(&mut self, card: crate::ids::CardId, effect: crate::ids::EffectId, sumtype: u32, sumpos: u32, sumplayer: u8, toplayer: u8, nocheck: bool, nolimit: bool, zone: u32) -> bool;
    /// `(summon.type & 0xff00ffff, summon.location, summon.player)` of a card.
    fn card_summon_info(&self, card: crate::ids::CardId) -> (u32, u8, u8);
    /// `core.operated_set`.
    fn operated_cards(&self) -> Vec<crate::ids::CardId>;
    fn check_lp_cost(&mut self, player: u8, cost: u32) -> bool;
    /// `field::negate_chain`.
    fn negate_chain(&mut self, chaincount: u8) -> bool;
    /// `field::disable_chain`.
    fn disable_chain(&mut self, chaincount: u8) -> bool;
    /// `Duel.IsChainDisablable`: always true outside chain resolution.
    /// `core.chain_solving`, `core.phase_action`.
    /// `field::change_position` with `(au, ad, du, dd)` and the flag, as `Duel.ChangePosition` calls it.
    fn change_positions(&mut self, cards: Vec<crate::ids::CardId>, positions: [u8; 4], flag: u32);
    #[allow(clippy::too_many_arguments)]
    fn send_to_any(&mut self, cards: Vec<crate::ids::CardId>, destination: u8, reason: u32, player: u8, sequence: u32, position: u32, reason_player: Option<u8>);
    fn remove_cards(&mut self, cards: Vec<crate::ids::CardId>);
    fn random_in_range(&mut self, lo: i32, hi: i32) -> i32;
    fn location_useable(&self, player: u8, location: u16, sequence: u32) -> bool;
    /// `Group:RandomSelect`: draws from the duel RNG and emits `MSG_RANDOM_SELECTED`.
    fn random_select(&mut self, player: u8, cards: &[crate::ids::CardId], count: usize) -> Vec<crate::ids::CardId>;
    fn set_shuffle_check_disabled(&mut self, disabled: bool);
    /// `MSG_CARD_SELECTED` or `MSG_BECOME_TARGET` for `Duel.HintSelection`.
    fn hint_selection(&mut self, cards: &[crate::ids::CardId], selection: bool);
    /// `Duel.ConfirmDecktop`: emits the message and returns the revealed cards (the top `count`).
    fn confirm_extratop(&mut self, player: u8, count: u32);
    fn set_selfdes_disabled(&mut self, disabled: bool);
    fn confirm_decktop(&mut self, player: u8, count: u32) -> Vec<crate::ids::CardId>;
    fn discard_deck(&mut self, player: u8, count: u16, reason: u32);
    fn shuffle(&mut self, player: u8, location: u8);
    /// `Duel.GetControl`: `chose_player` is `None` for the default (the reason player).
    /// `Duel.ReturnToField`: `false` when the card is not temporarily banished (nothing is started).
    fn start_return_to_field(&mut self, card: crate::ids::CardId, position: Option<u8>, zone: u32) -> bool;
    /// `card::is_can_be_{fusion,synchro,ritual,xyz,link}_material` / `is_can_be_material`; `None` when a
    /// restriction effect (`EFFECT_CANNOT_BE_*_MATERIAL` and friends) would have to be evaluated.
    fn card_can_be_material(&mut self, card: crate::ids::CardId, kind: u8, scard: Option<crate::ids::CardId>, player: u8, summon_type: u64, reason: u32) -> Option<bool>;
    fn change_attack_target(&mut self, target: Option<crate::ids::CardId>, ignore: bool) -> bool;
    fn change_attacker(&mut self, new_attacker: crate::ids::CardId, ignore_count: bool);
    fn start_chain_attack(&mut self, target: Option<crate::ids::CardId>, set_target: bool);
    fn card_can_chain_attack(&mut self, card: crate::ids::CardId, ac: u8, monsters_only: bool) -> bool;
    fn set_spsummon_code(&mut self, card: crate::ids::CardId, code: u32);
    fn set_card_setcodes(&mut self, card: crate::ids::CardId, setcodes: Vec<u16>);
    fn set_card_cover(&mut self, card: crate::ids::CardId, cover: u32);
    fn card_attackable_targets(&mut self, card: crate::ids::CardId) -> (Vec<crate::ids::CardId>, bool);
    fn assume_property(&mut self, card: crate::ids::CardId, kind: u32, value: u64);
    fn assume_reset(&mut self);
    fn debug_set_player_info(&mut self, player: u8, lp: u32, start_count: u32, draw_count: u32);
    /// `Debug.AddCard` (deck, hand, extra, grave, banished, monster and spell zones only).
    fn debug_add_card(&mut self, code: u32, owner: u8, player: u8, location: u16, sequence: u16, position: u8, proc: bool) -> Result<Option<crate::ids::CardId>, String>;
    fn debug_pre_equip(&mut self, equip_card: crate::ids::CardId, target: crate::ids::CardId) -> bool;
    fn debug_pre_set_target(&mut self, card: crate::ids::CardId, target: crate::ids::CardId);
    /// `Duel.Activate`.
    fn activate_effect(&mut self, effect: crate::ids::EffectId);
    /// `Card.CopyEffect(code, reset, count)`.
    fn copy_effect(&mut self, card: crate::ids::CardId, code: u32, reset: u32, count: u8) -> Result<i32, String>;
    /// `Card.ReplaceEffect(code, reset[, count])` (and `Card.Recreate`'s effect replacement when `recreating`).
    fn replace_effect(&mut self, card: crate::ids::CardId, code: u32, reset: u32, count: u8, recreating: bool) -> Result<i32, String>;
    /// `duel::uncopy`: the Lua handles of the effects a copy refused to register, to be marked deleted.
    fn take_uncopied_effect_handles(&mut self) -> Vec<crate::script::lua::ObjHandle>;
    /// `card::recreate(code)`: reads the printed data of `code` into the card. False for code 0.
    fn recreate_card_data(&mut self, card: crate::ids::CardId, code: u32) -> bool;
    /// Overwrites printed data fields (`None` keeps the field).
    fn overwrite_card_data(&mut self, card: crate::ids::CardId, patch: CardDataPatch);
    /// `Card.Code(code)`: sets the card's current data code.
    fn set_card_code(&mut self, card: crate::ids::CardId, code: u32);
    /// `Card.CheckActivateEffect`: the first of the card's activation effects whose event is available and that is
    /// ready to activate, with that event. `apply_copy` is `copy_info && no_action == 0`.
    fn check_activate_effect(&mut self, card: crate::ids::CardId, neglect_con: bool, neglect_cost: bool, copy_info: bool, apply_copy: bool) -> Option<(crate::ids::EffectId, crate::chain::TEvent)>;
    /// `Duel.ForceAttack`.
    fn force_attack(&mut self, attacker: crate::ids::CardId, target: crate::ids::CardId);
    /// `Duel.CalculateDamage`.
    fn calculate_damage(&mut self, attacker: crate::ids::CardId, target: Option<crate::ids::CardId>, new_attack: bool);
    fn debug_pre_summon(&mut self, card: crate::ids::CardId, summon_type: u32, location: u8, sequence: u32, pzone: bool);
    /// `Debug.ReloadFieldBegin`: clears the duel; returns the Lua handles of the dropped cards and effects.
    fn debug_reload_field_begin(&mut self, flag: u64, rule: u8, build: bool) -> Vec<crate::script::lua::ObjHandle>;
    /// `Debug.ReloadFieldEnd` (before its yield).
    fn debug_reload_field_end(&mut self);
    fn debug_pre_add_counter(&mut self, card: crate::ids::CardId, countertype: u16, count: u16);
    fn debug_string_message(&mut self, message: u8, text: &[u8]);
    fn negate_summon(&mut self, cards: Vec<crate::ids::CardId>) -> Result<(), String>;
    fn swap_control(&mut self, cards1: Vec<crate::ids::CardId>, cards2: Vec<crate::ids::CardId>, reset_phase: u16, reset_count: u8);
    fn get_control(&mut self, cards: Vec<crate::ids::CardId>, player: u8, reset_phase: u16, reset_count: u8, zone: u32, chose_player: Option<u8>);
    fn release_cards(&mut self, cards: Vec<crate::ids::CardId>, reason: u32, reason_player: Option<u8>);
    fn chain_solving(&self) -> bool;
    fn phase_action(&self) -> bool;
    /// `core.attacker`, `core.attack_target`.
    fn card_can_be_disabled_by_effect(&mut self, card: crate::ids::CardId, effect: crate::ids::EffectId, is_monster_effect: bool) -> Option<bool>;
    fn card_can_be_battle_target(&mut self, card: crate::ids::CardId, attacker: crate::ids::CardId) -> bool;
    /// `card::leave_field_redirect(REASON_EFFECT)`; `None` when an `EFFECT_LEAVE_FIELD_REDIRECT` effect exists.
    fn card_leave_field_dest(&mut self, card: crate::ids::CardId) -> Option<u32>;
    fn card_immune_to_effect(&mut self, card: crate::ids::CardId, effect: crate::ids::EffectId) -> Option<bool>;
    fn card_setable_szone(&mut self, card: crate::ids::CardId, player: u8, ignore_fd: bool) -> Option<bool>;
    fn spell_set_group(&mut self, setplayer: u8, toplayer: u8, cards: Vec<crate::ids::CardId>, confirm: bool);
    fn create_token_card(&mut self, player: u8, code: u32) -> crate::ids::CardId;
    fn player_can_spsummon_monster(&mut self, player: u8, toplayer: u8, pos: u8, sumtype: u32, data: crate::api::CardData) -> bool;
    fn card_data_of_code(&mut self, code: u32) -> crate::api::CardData;
    fn swap_deck_and_grave(&mut self, player: u8);
    fn shuffle_set_cards(&mut self, group: crate::ids::GroupId);
    fn swap_sequence(&mut self, card1: crate::ids::CardId, card2: crate::ids::CardId);
    fn move_to_field_lua(&mut self, card: crate::ids::CardId, move_player: u8, player: u8, destination: u16, positions: u8, enable: bool, zone: u32) -> Result<(), String>;
    fn last_return_bool(&self) -> bool;
    /// `Card.GetLeftScale` / `GetRightScale`.
    fn card_scale(&mut self, card: crate::ids::CardId, left: bool) -> u32;

    fn card_data_of_card_code(&self, card: crate::ids::CardId) -> u32;
    fn last_return_value(&self) -> i32;
    fn move_sequence(&mut self, card: crate::ids::CardId, seq: u8, location: Option<u16>) -> Result<bool, String>;
    fn raise_event_lua(&mut self, cards: Vec<crate::ids::CardId>, code: u32, effect: Option<crate::ids::EffectId>, reason: u32, rp: u8, ep: u8, ev: u32);
    fn raise_single_event_lua(&mut self, card: crate::ids::CardId, code: u32, effect: Option<crate::ids::EffectId>, reason: u32, rp: u8, ep: u8, ev: u32);
    fn check_event(&self, code: u32) -> Option<crate::chain::TEvent>;
    fn toss_coin(&mut self, player: u8, count: u8);
    fn toss_dice(&mut self, player: u8, count1: u8, count2: u8);
    fn coin_results(&self) -> Vec<bool>;
    fn set_coin_results(&mut self, results: Vec<bool>);
    fn set_dice_results(&mut self, results: Vec<u8>);
    fn dice_results(&self) -> Vec<u8>;
    fn sort_deck(&mut self, sort_player: u8, target_player: u8, count: u16, bottom: bool);
    fn is_environment(&mut self, code: u32, player: u8, loc: u16) -> Option<bool>;
    fn card_can_turn_set(&mut self, card: crate::ids::CardId) -> Option<bool>;
    fn card_can_change_position_by_effect(&self, card: crate::ids::CardId) -> bool;
    fn card_discardable(&mut self, card: crate::ids::CardId, reason: u32, player: Option<u8>) -> Option<bool>;
    fn card_summon_is_location(&self, card: crate::ids::CardId, loc: u16) -> bool;
    fn card_set_reason(&mut self, card: crate::ids::CardId, reason: u32, add: bool);
    fn card_set_reason_card(&mut self, card: crate::ids::CardId, reason_card: crate::ids::CardId);
    fn card_set_reason_effect(&mut self, card: crate::ids::CardId, effect: crate::ids::EffectId);
    fn card_set_reason_player(&mut self, card: crate::ids::CardId, player: u8) -> bool;
    fn card_reason_card(&self, card: crate::ids::CardId) -> Option<crate::ids::CardId>;
    fn set_leave_confirmed(&mut self, card: crate::ids::CardId, cancel: bool);
    fn effect_active_type(&mut self, effect: crate::ids::EffectId) -> u32;
    fn card_data_type(&self, card: crate::ids::CardId) -> u32;
    fn start_remove_counter(&mut self, card: crate::ids::CardId, rplayer: u8, kind: u16, count: u16, reason: u32);
    fn card_remove_all_counters(&mut self, card: crate::ids::CardId) -> u32;
    fn card_can_remove_counter(&mut self, player: u8, card: crate::ids::CardId, kind: u16, count: u16, reason: u32) -> bool;
    fn card_counter(&self, card: crate::ids::CardId, kind: u16) -> u32;
    fn card_all_counters(&self, card: crate::ids::CardId) -> Vec<(u16, u32)>;
    fn add_counter_effect(&mut self, card: crate::ids::CardId, code: u64, value: i32, target: i32) -> crate::ids::EffectId;
    fn card_can_add_counter(&mut self, card: crate::ids::CardId, player: u8, countertype: u16, count: u16, singly: bool, loc: u32) -> Option<bool>;
    fn card_add_counter(&mut self, card: crate::ids::CardId, player: u8, countertype: u16, count: u16, singly: bool) -> Option<bool>;
    fn card_relate_to_battle(&self, card: crate::ids::CardId) -> bool;
    /// `(attack_cost_paid, damage_calculated, battle_damage)`.
    fn battle_flags(&self) -> (u8, bool, [u32; 2]);
    fn set_attack_cost_paid(&mut self, paid: u8);
    fn set_battle_damage(&mut self, player: u8, amount: u32);
    /// `Card:SetUniqueOnField` with a code (`function` is 0) or a function (`code` is 1 and `function` its registry handle): stores the uniqueness data and registers the
    /// `EFFECT_UNIQUE_CHECK` marker. Errors when the card is already on the matching location.
    fn set_unique_on_field(&mut self, card: crate::ids::CardId, pos: [u8; 2], code: u32, function: i32, location: u32) -> Result<(), String>;
    /// `field::check_unique_onfield` as a boolean (`true` when a uniqueness effect is violated).
    fn check_unique_onfield(&mut self, card: crate::ids::CardId, controller: u8, location: u32, ignore: Option<crate::ids::CardId>) -> bool;
    /// `Duel.SpecialSummonRule`: queues the procedure summon (resumed after the chain when one is open).
    fn queue_special_summon_rule(&mut self, player: u8, card: crate::ids::CardId, summon_type: u32);
    /// `Duel.SynchroSummon`/`XyzSummon`/`LinkSummon`/`ProcedureSummon`: a procedure summon with forced materials.
    #[allow(clippy::too_many_arguments)]
    fn queue_procedure_summon(&mut self, player: u8, card: crate::ids::CardId, summon_type: u32, must: Option<Vec<crate::ids::CardId>>, only: Option<Vec<crate::ids::CardId>>, minc: u32, maxc: u32);
    /// `Card:IsSynchroSummonable` and siblings (`spsummonable_rule`): the card type must match.
    #[allow(clippy::too_many_arguments)]
    fn card_is_procedure_summonable(&mut self, card: crate::ids::CardId, card_type: u32, summon_type: u32, must: Option<Vec<crate::ids::CardId>>, only: Option<Vec<crate::ids::CardId>>, minc: u32, maxc: u32) -> Option<bool>;
    /// `Duel.PendulumSummon` / `Duel.ProcedureSummonGroup`: a group procedure summon.
    fn queue_procedure_summon_group(&mut self, player: u8, summon_type: u32);
    /// `Duel.IsPlayerCanProcedureSummonGroup`: some group procedure of the type can be used.
    fn is_player_can_procedure_summon_group(&mut self, player: u8, summon_type: u32) -> bool;
    /// `field::get_fusion_material`: the cards a Fusion Summon may use as materials.
    fn fusion_material_cards(&mut self, player: u8) -> Vec<crate::ids::CardId>;
    /// `field::get_ritual_material`; `None` when a release or removal restriction effect is in play.
    fn ritual_material_cards(&mut self, player: u8, check_level: bool) -> Option<Vec<crate::ids::CardId>>;
    /// `field::ritual_release`.
    fn ritual_release(&mut self, cards: Vec<crate::ids::CardId>, release_deck: bool);
    /// `Duel.SetFusionMaterial`.
    fn set_fusion_materials(&mut self, cards: Vec<crate::ids::CardId>);
    /// `Card:IsSpecialSummonable(sumtype)` for the current reason player.
    fn card_is_special_summonable_by_rule(&mut self, card: crate::ids::CardId, summon_type: u32) -> bool;
    /// `Card:AddMonsterAttribute`: registers the pre-monster and property effects.
    fn add_monster_attribute(&mut self, card: crate::ids::CardId, kind: u32, attribute: u32, race: u64, level: u32, attack: i32, defense: i32) -> Result<(), String>;
    /// `Card:ReverseInDeck`: turns a deck card face-up (MSG_DECK_TOP when it is on top).
    fn reverse_in_deck(&mut self, card: crate::ids::CardId);
    /// `Card:SetHint`: emits `MSG_CARD_HINT`.
    fn card_hint(&mut self, card: crate::ids::CardId, hint: u8, value: u64);
    /// Whether an `EFFECT_ADD_CODE`/`REMOVE_CODE`/`CHANGE_CODE` effect with an operation applies to the card.
    fn card_is_summon_code_set(&mut self, card: crate::ids::CardId, scard: Option<crate::ids::CardId>, sumtype: u64, player: u8) -> Vec<u32>;
    /// `Card:CheckEquipTarget` / `CheckUnionTarget`: `limit_code` is `EFFECT_EQUIP_LIMIT` or `EFFECT_UNION_LIMIT`.
    fn card_check_equip_like(&mut self, card: crate::ids::CardId, target: crate::ids::CardId, limit_code: u32) -> bool;
    fn start_equip(&mut self, player: u8, equip_card: crate::ids::CardId, target: crate::ids::CardId, faceup: bool, is_step: bool);
    /// `Duel.EquipComplete`: returns whether anything was completed (a yield is then needed).
    fn equip_complete(&mut self) -> bool;
    /// `(equiping_target, pre_equip_target, equiping_cards)`.
    fn card_equip_info(&self, card: crate::ids::CardId) -> (Option<crate::ids::CardId>, Option<crate::ids::CardId>, Vec<crate::ids::CardId>);
    /// `(get_union_count, get_old_union_count)`.
    fn card_union_counts(&mut self, card: crate::ids::CardId) -> (u32, u32);
    fn start_attack_disable(&mut self);
    fn battle_cards(&self) -> (Option<crate::ids::CardId>, Option<crate::ids::CardId>);
    /// The controller of a card, if it is on the field or in a zone.
    fn card_controller(&self, card: crate::ids::CardId) -> u8;
    /// A value-less single effect with `code` (`EFFECT_UNSUMMONABLE_CARD`, `EFFECT_REVIVE_LIMIT`) that cannot be
    /// disabled or copied. Upstream: the effects `Card:EnableReviveLimit` builds.
    /// `Card:IsSummonableCard`.
    fn is_capable_change_control(&mut self, card: crate::ids::CardId) -> bool;
    fn is_control_can_be_changed(&mut self, card: crate::ids::CardId, ignore_mzone: bool, zone: u32) -> bool;
    fn is_summonable_card(&mut self, card: crate::ids::CardId) -> bool;
    fn add_marker_effect(&mut self, card: crate::ids::CardId, code: u64) -> crate::ids::EffectId;
    /// Upstream: `card::set_status`.
    fn set_card_status(&mut self, card: crate::ids::CardId, status: u32, enabled: bool);
    fn add_custom_counter(&mut self, id: u32, activity: u8, function: i32) -> bool;
    fn custom_counter_value(&self, id: u32, player: u8, activity: u8) -> u16;
    fn add_chain_limit(&mut self, function: i32, till_chain_end: bool);
    fn change_chain_effect(&mut self, chaincount: u8, replacement: i32);
    fn negate_related_chain(&mut self, card: crate::ids::CardId, reset_flag: u32) -> Result<(), String>;
    fn is_chain_disablable(&mut self, chaincount: u8) -> bool;
    fn life_points(&self, player: u8) -> Option<i32>;
    /// Upstream: `field::temp_card`, the code-0 card that owns global effects.
    fn temp_card(&self) -> Option<crate::ids::CardId>;
    /// `core.reseted_effects.insert(effect)`.
    fn push_reseted_effect(&mut self, effect: crate::ids::EffectId);
    /// The id the next created card gets.
    fn next_card_id(&self) -> crate::ids::CardId;
    /// Creates the temporary card with its Lua object.
    fn add_temp_card(&mut self, handle: super::ObjHandle) -> crate::ids::CardId;
    /// The `DUEL_*` flags. Upstream: `core.duel_options`.
    fn duel_flags(&self) -> u64;
    /// Sets life points (callers clamp at 0) and emits the update message.
    fn set_life_points(&mut self, player: u8, lp: i32);
    /// `(turn_player, turn_id, phase)`.
    fn turn_state(&self) -> (u8, u32, u32);
    /// Upstream: `infos.turn_id_by_player[player]`.
    fn turn_id_by_player(&self, player: u8) -> i16;
    /// The cards matching a field query, as `field::filter_field_card` selects them.
    fn field_cards(&self, player: u8, location1: u16, location2: u16) -> Vec<crate::ids::CardId>;
    /// The card's current name, type and second name (effects applied).
    fn card_get_code(&mut self, card: crate::ids::CardId) -> u32;
    /// See `card_get_code`.
    fn card_get_level(&mut self, card: crate::ids::CardId) -> u32;
    /// See `card_get_code`.
    fn card_get_rank(&mut self, card: crate::ids::CardId) -> u32;
    fn card_get_link(&mut self, card: crate::ids::CardId) -> u32;
    fn card_get_link_marker(&mut self, card: crate::ids::CardId) -> u32;
    /// See `card_get_code`.
    fn card_get_stat(&mut self, card: crate::ids::CardId, stat: Stat) -> i32;
    /// See `card_get_code`.
    fn card_get_another_code(&mut self, card: crate::ids::CardId) -> u32;
    /// Current archetype setcodes (upstream `card::get_set_card`).
    fn card_get_set_card(&mut self, card: crate::ids::CardId) -> Vec<u16>;
    /// See `card_get_code`.
    fn card_get_type(&mut self, card: crate::ids::CardId) -> u32;
    /// `card::get_type(scard, sumtype, playerid)`.
    fn card_get_type_ctx(&mut self, card: crate::ids::CardId, scard: Option<crate::ids::CardId>, sumtype: u64, player: u8) -> u32;
    /// `card::get_race(scard, sumtype, playerid)`.
    fn card_get_race_ctx(&mut self, card: crate::ids::CardId, scard: Option<crate::ids::CardId>, sumtype: u64, player: u8) -> u64;
    /// `card::get_attribute(scard, sumtype, playerid)`.
    fn card_get_attribute_ctx(&mut self, card: crate::ids::CardId, scard: Option<crate::ids::CardId>, sumtype: u64, player: u8) -> u32;
    /// `card::get_summon_set_card`.
    fn card_get_summon_set_card(&mut self, card: crate::ids::CardId, scard: Option<crate::ids::CardId>, sumtype: u64, player: u8) -> Vec<u16>;
    /// `card::get_summon_code`.
    fn card_get_summon_codes(&mut self, card: crate::ids::CardId, scard: Option<crate::ids::CardId>, sumtype: u64, player: u8) -> Vec<u32>;
    /// The candidates of a matching query in upstream's order. See `Duel::matching_candidates`.
    fn matching_candidates(&self, player: u8, location1: u16, location2: u16) -> Vec<crate::ids::CardId>;
    /// The card at a location and sequence (`Duel::field_card_at`), none while it is being summoned.
    fn field_card_at(&self, player: u8, location: u16, sequence: u32) -> Option<crate::ids::CardId>;
    /// A player's main or extra deck, bottom first.
    fn deck_list(&self, player: u8, extra: bool) -> Vec<crate::ids::CardId>;
    /// Free zones for `Duel.GetLocationCount`: `(count, zone mask)`. See `Duel::useable_count_other`.
    fn mzone_count_excluding(&mut self, player: u8, exclude: Option<&[crate::ids::CardId]>, uplayer: u8, reason: u32, zone: u32) -> (i32, u32);
    fn useable_count(&mut self, player: u8, location: u8, uplayer: u8, reason: u32, zone: u32) -> (i32, u32);
    /// `Duel.GetLocationCountFromEx`: `card` is the summoned card, or the temporary card (`temp`:
    /// `Some(None)` for a plain one, `Some(Some(type))` with extra type bits).
    fn location_count_fromex(&mut self, player: u8, uplayer: u8, exclude: Option<&[crate::ids::CardId]>, card: crate::ids::CardId, temp: Option<Option<u32>>, zone: u32) -> (i32, u32);
    /// `Duel.GetUsableMZoneCount`.
    fn usable_mzone_count(&mut self, player: u8, uplayer: u8, temp: crate::ids::CardId) -> i32;
    /// Queues a draw for the running effect. Upstream: `field::draw(core.reason_effect, reason, core.reason_player, ...)`.
    fn draw_cards(&mut self, player: u8, count: u32, reason: u32);
    /// `Duel.IsPlayerCanDraw`: no `EFFECT_CANNOT_DRAW` applies and the deck holds `count` cards.
    fn player_can_discard_deck(&mut self, player: u8, count: u32, as_cost: bool) -> Option<bool>;
    fn chain_handler_codes(&mut self) -> Vec<u32>;
    fn starting_hand(&self, player: u8) -> u32;
    fn check_summoned_count(&mut self, card: Option<crate::ids::CardId>) -> bool;
    fn increase_summoned_count(&mut self, card: Option<crate::ids::CardId>) -> Result<(), String>;
    fn duel_win(&mut self, player: u8, reason: u32);
    fn player_can_action(&mut self, player: u8, code: u64) -> bool;
    fn player_can_summon_card(&mut self, sumtype: u32, player: u8, card: crate::ids::CardId, toplayer: u8, set: bool) -> bool;
    fn player_can_flip_summon_card(&mut self, player: u8, card: crate::ids::CardId) -> bool;
    fn player_can_spsummon_any(&mut self, player: u8) -> bool;
    fn player_can_spsummon_count(&mut self, player: u8, count: u32) -> bool;
    fn player_can_spsummon_card(&mut self, player: u8, sumtype: u32, sumpos: u32, toplayer: u8, card: crate::ids::CardId) -> bool;
    fn extra_summon_available(&self, player: u8) -> bool;
    fn card_column_zone(&mut self, card: crate::ids::CardId, loc: u16, left: u8, right: u8) -> u32;
    fn card_column_cards(&mut self, card: crate::ids::CardId, left: u8, right: u8) -> Vec<crate::ids::CardId>;
    fn card_is_all_column(&mut self, card: crate::ids::CardId) -> bool;
    fn card_linked_zone(&mut self, card: crate::ids::CardId, free: bool) -> u32;
    fn card_linked_cards(&mut self, card: crate::ids::CardId) -> Vec<crate::ids::CardId>;
    fn card_mutual_linked_zone(&mut self, card: crate::ids::CardId) -> u32;
    fn card_mutual_linked_cards(&mut self, card: crate::ids::CardId) -> Vec<crate::ids::CardId>;
    fn card_is_link_state(&mut self, card: crate::ids::CardId) -> bool;
    fn card_is_extra_link_state(&mut self, card: crate::ids::CardId) -> bool;
    fn field_linked_zone_lua(&mut self, player: u8, free: bool) -> u32;
    fn field_linked_cards_lua(&mut self, player: u8, location1: u8, location2: u8) -> Vec<crate::ids::CardId>;
    fn card_able_to_cost_zone(&mut self, card: crate::ids::CardId, kind: u8, player: Option<u8>, re: Option<crate::ids::EffectId>) -> bool;
    fn reason_player_value(&self) -> u8;
    fn player_can_release_lua(&mut self, player: u8, card: crate::ids::CardId, reason: u32, effect: Option<crate::ids::EffectId>) -> bool;
    fn player_can_send_to_lua(&mut self, kind: u8, player: u8, card: crate::ids::CardId, reason: u32, effect: Option<crate::ids::EffectId>) -> bool;
    fn reason_effect_value(&self) -> Option<crate::ids::EffectId>;
    fn card_releasable_lua(&mut self, card: crate::ids::CardId, player: u8, reason: u32, by_effect: Option<Option<crate::ids::EffectId>>) -> bool;
    fn card_summon_tribute_count(&mut self, card: crate::ids::CardId) -> Option<(u32, u32)>;
    /// `field::get_summon_release_list(target, ..., mg, ex)`: `(release_list, ex_list, ex_list_oneof, return value)`.
    fn summon_release_lists_lua(&mut self, target: crate::ids::CardId, mg: Option<Vec<crate::ids::CardId>>, ex: bool) -> (Vec<crate::ids::CardId>, Vec<crate::ids::CardId>, Vec<crate::ids::CardId>, u32);
    fn lua_readjust(&mut self) -> Result<bool, String>;
    fn lua_adjust_instantly(&mut self);
    /// `Card:SetTurnCounter`: stores the counter and emits `MSG_CARD_HINT` (`CHINT_TURN`).
    fn card_set_turn_counter(&mut self, card: crate::ids::CardId, count: u16);
    fn card_get_pre_set_card(&mut self, card: crate::ids::CardId) -> Vec<u16>;
    /// `Card:GetCardEffect(code)`, `Card:GetOwnEffects()` and `Card:GetEffectCount(code)`.
    fn card_get_card_effect(&mut self, card: crate::ids::CardId, code: u32) -> Vec<crate::ids::EffectId>;
    fn card_get_own_effects(&self, card: crate::ids::CardId) -> Vec<crate::ids::EffectId>;
    fn card_effect_count(&mut self, card: crate::ids::CardId, code: u32) -> usize;
    fn card_set_status(&mut self, card: crate::ids::CardId, status: u32, enable: bool);
    /// `Card:CreateRelation` / `ReleaseRelation` / `IsRelateToCard` (card to card).
    fn card_create_relation(&mut self, card: crate::ids::CardId, target: crate::ids::CardId, reset: u32);
    fn card_release_relation(&mut self, card: crate::ids::CardId, target: crate::ids::CardId);
    fn card_is_related_to_card(&self, card: crate::ids::CardId, target: crate::ids::CardId) -> bool;
    /// `Card:CreateEffectRelation` / `ReleaseEffectRelation` / `ClearEffectRelation`.
    fn card_create_effect_relation(&mut self, card: crate::ids::CardId, effect: crate::ids::EffectId);
    fn card_release_effect_relation(&mut self, card: crate::ids::CardId, effect: crate::ids::EffectId);
    fn card_clear_effect_relation(&mut self, card: crate::ids::CardId);
    /// `Card:SetMaterial`: stores the materials (sorted), points their reason card at `card` and
    /// runs the `EFFECT_MATERIAL_CHECK` effects.
    fn card_set_material(&mut self, card: crate::ids::CardId, materials: Vec<crate::ids::CardId>);
    /// `Card:EnableGeminiState`.
    fn card_enable_gemini_state(&mut self, card: crate::ids::CardId) -> crate::ids::EffectId;
    /// `Card:GetActivateEffect`: the card's `EFFECT_TYPE_ACTIVATE` effects.
    fn card_activate_effects(&self, card: crate::ids::CardId) -> Vec<crate::ids::EffectId>;
    fn card_is_gemini_state(&mut self, card: crate::ids::CardId) -> bool;
    /// `Card:IsSummonable(ignore_count)` / `Card:IsMSetable(ignore_count)` for the default procedure
    /// (no summon-procedure effect, no minimum tribute count, the default zones), as the reason player.
    fn card_is_summonable(&mut self, card: crate::ids::CardId, ignore_count: bool, set: bool, peffect: Option<crate::ids::EffectId>, min_tribute: u32, zone: u32) -> bool;
    /// `Card:CanAttack()`.
    fn card_is_capable_attack(&mut self, card: crate::ids::CardId) -> bool;
    /// `Duel.Summon` / `Duel.MSet` for the default procedure: queues the unit (held back until the
    /// chain resolves when the script runs inside one).
    fn queue_summon(&mut self, player: u8, card: crate::ids::CardId, ignore_count: bool, set: bool, peffect: Option<crate::ids::EffectId>, min_tribute: u32, zone: u32);
    /// `core.effect_damage_step != 0`.
    fn in_effect_damage_step(&self) -> bool;
    /// `Duel.GetDrawCount`: the draw-per-turn value, raised by `EFFECT_DRAW_COUNT` effects (0 stops it).
    fn draw_count(&mut self, player: u8) -> i32;
    /// `core.summon_cancelable`.
    fn summon_cancelable(&self) -> bool;
    /// `Duel.GetCounter`: the counters of one type over the monster and spell/trap zones.
    fn field_counter(&self, player: u8, own: bool, opponent: bool, kind: u16) -> u32;
    /// The card whose creation order number (`Card:GetCardID`) is `id`.
    fn card_by_card_id(&self, id: u32) -> Option<crate::ids::CardId>;
    /// `Duel.IsCanAddCounter` / `IsCanRemoveCounter`; `None` while the effects they consult exist.
    fn player_can_place_counter(&mut self, player: u8, kind: u16, count: u16, card: crate::ids::CardId) -> Option<bool>;
    fn player_can_remove_counter(&mut self, player: u8, own: bool, opponent: bool, kind: u16, count: u16, reason: u32) -> bool;
    /// `Duel.RemoveCounter`.
    fn start_remove_field_counter(&mut self, player: u8, own: bool, opponent: bool, kind: u16, count: u16, reason: u32);
    /// `Duel.SelectDisableField` (`all_field` is its sixth argument): queues the zone prompt, or returns
    /// false when no zone is selectable.
    fn start_select_disable_field(&mut self, player: u8, count: u8, location1: u16, location2: u16, filter: Option<u32>, all_field: bool) -> bool;
    /// `Duel.SelectFieldZone`: false when nothing could be chosen.
    fn start_select_field_zone(&mut self, player: u8, count: u8, location1: u16, location2: u16, filter: Option<u32>) -> bool;
    /// The zone mask a finished `SelectDisableField` / `SelectFieldZone` prompt returned.
    fn place_selection_mask(&self, player: u8, count: u8) -> u32;
    fn card_synchro_level(&mut self, card: crate::ids::CardId, scard: Option<crate::ids::CardId>) -> u32;
    fn card_ritual_level(&mut self, card: crate::ids::CardId, scard: Option<crate::ids::CardId>) -> u32;
    fn card_check_xyz_level(&mut self, card: crate::ids::CardId, xyz: Option<crate::ids::CardId>, lv: u32) -> bool;
    fn card_is_not_tuner(&mut self, card: crate::ids::CardId, scard: Option<crate::ids::CardId>, player: u8) -> bool;
    fn card_original_code_rule(&mut self, card: crate::ids::CardId) -> (u32, Option<u32>);
    fn effect_activatable_lua(&mut self, effect: crate::ids::EffectId, player: u8, neglect_loc: bool, neglect_target: bool) -> bool;
    fn lua_change_target_cards(&mut self, chaincount: u8, targets: Vec<crate::ids::CardId>);
    fn lua_change_target_player(&mut self, chaincount: u8, player: u8);
    fn lua_change_target_param(&mut self, chaincount: u8, param: i32);
    fn lua_check_chain_target(&mut self, chaincount: u8, card: crate::ids::CardId) -> bool;
    fn chain_event(&self, chain_count: u32) -> Option<crate::chain::TEvent>;
    fn chain_operation_count(&self, chain_count: u32) -> Option<usize>;
    fn clear_chain_target_cards(&mut self);
    fn start_announce_mask(&mut self, player: u8, count: u8, available: u64, attribute: bool);
    fn start_select_card_codes(&mut self, player: u8, min: u16, max: u16, cancelable: bool, codes: Vec<u32>);
    fn return_card_codes(&self) -> (bool, Vec<(u32, u32)>);
    /// The cards `field::get_release_list` considers before its filter function: `(card, extra)` where `extra` marks the
    /// opponent's monsters that only an extra-release effect can make available.
    fn release_candidates(&mut self, player: u8, use_hand: bool, use_oppo: bool, filtered: bool, exclude: &[crate::ids::CardId], reason: u32) -> Vec<(crate::ids::CardId, bool)>;
    /// The lists `field::get_release_list` builds from the candidates that passed the filter.
    fn release_lists_from(&mut self, cands: &[(crate::ids::CardId, bool)], reason: u32) -> crate::processor::SummonReleaseList;
    /// `field::check_release_list` over `lists`.
    #[allow(clippy::too_many_arguments)]
    fn check_release_list_lua(&mut self, player: u8, min: u16, lists: crate::processor::SummonReleaseList, check_field: bool, to_check: Option<crate::ids::CardId>, toplayer: u8, zone: u32) -> bool;
    #[allow(clippy::too_many_arguments)]
    fn start_select_release(&mut self, player: u8, cancelable: bool, min: u16, max: u16, lists: crate::processor::SummonReleaseList, check_field: bool, to_check: Option<crate::ids::CardId>, toplayer: u8, zone: u32);
    fn check_tribute_lua(&mut self, target: crate::ids::CardId, min: u16, max: u16, mg: Option<Vec<crate::ids::CardId>>, toplayer: u8, zone: u32) -> bool;
    fn start_select_tribute(&mut self, player: u8, cancelable: bool, min: u16, max: u16, toplayer: u8, zone: u32, target: crate::ids::CardId, lists: crate::processor::SummonReleaseList);
    fn start_select_unselect(&mut self, player: u8, cancelable: bool, min: u16, max: u16, finishable: bool, select: Vec<crate::ids::CardId>, unselect: Vec<crate::ids::CardId>);
    fn start_overlay(&mut self, target: crate::ids::CardId, materials: Vec<crate::ids::CardId>, send_materials_to_grave: bool);
    fn start_remove_overlay(&mut self, reason: u32, group: Option<Vec<crate::ids::CardId>>, rplayer: u8, own: bool, oppo: bool, min: u16, max: u16);
    /// Whether an `EFFECT_OVERLAY_REMOVE_REPLACE` effect is activateable for the removal (`field::is_player_can_remove_overlay_card`).
    /// `field::get_overlay_count`.
    fn get_overlay_count(&self, player: u8, own: bool, oppo: bool, group: Option<Vec<crate::ids::CardId>>) -> usize;
    fn remove_overlay_replace_available(&mut self, player: u8, min: u16, reason: u32) -> bool;
    /// `(attack_announce_count, attacked_count, attacked, attacked_count_of_groups, battled, battled_len, direct)`.
    fn card_attack_info(&self, card: crate::ids::CardId) -> AttackInfo;
    fn battled_count(&self, player: u8) -> u32;
    fn card_overlay_cards(&self, card: crate::ids::CardId) -> Vec<crate::ids::CardId>;
    fn card_overlay_target(&self, card: crate::ids::CardId) -> Option<crate::ids::CardId>;
    fn overlay_cards(&self, player: u8, own: bool, oppo: bool, group: Option<Vec<crate::ids::CardId>>) -> Vec<crate::ids::CardId>;
    fn card_set_card_target(&mut self, card: crate::ids::CardId, target: crate::ids::CardId);
    fn card_cancel_target(&mut self, card: crate::ids::CardId, target: crate::ids::CardId);
    fn card_target_cards(&self, card: crate::ids::CardId) -> Vec<crate::ids::CardId>;
    fn card_target_owners(&self, card: crate::ids::CardId) -> Vec<crate::ids::CardId>;
    fn start_announce_card(&mut self, player: u8, options: Vec<u64>);
    fn start_rock_paper_scissors(&mut self, repeat: bool);
    fn start_announce_number(&mut self, player: u8, options: Vec<u64>);
    fn last_return_u64(&self) -> u64;
    fn start_select_position(&mut self, player: u8, code: u32, positions: u8);
    fn hint_timing_hit(&self, mask: u32) -> bool;
    fn environment(&mut self) -> Option<(u32, u8)>;
    fn player_can_do(&mut self, player: u8, code: u64, card: Option<crate::ids::CardId>) -> Option<bool>;
    fn player_can_draw(&mut self, player: u8, count: u32) -> bool;
    /// `core.reason_player`.
    fn reason_player(&self) -> u8;
    /// `returns.at<int32_t>(0)`: the result a processor unit left for a yielded native.
    fn returns_i32(&self) -> i32;
    /// Emits `MSG_HINT`. Upstream: the body of `Duel.Hint`.
    fn emit_hint(&mut self, hint_type: u8, player: u8, description: u64);
    /// Whether `field::get_chain(chain_count)` finds a chain link.
    fn chain_exists(&self, chain_count: u32) -> bool;
    /// `chain.opinfos[category] = ...` on `get_chain(chain_count)`.
    fn set_operation_info(&mut self, chain_count: u32, category: u64, cards: Option<crate::ids::GroupId>, count: u8, player: u8, param: i32, possible: bool);
    /// `(cards, count, player, param)` of `get_chain(chain_count)->opinfos[category]`; the outer
    /// option is `None` without a chain link.
    #[allow(clippy::type_complexity)]
    fn get_operation_info(&self, chain_count: u32, category: u64, possible: bool) -> Option<Option<(Option<crate::ids::GroupId>, u8, u8, i32)>>;
    /// `get_chain(chain_count)->opinfos.clear()`.
    fn clear_operation_info(&mut self, chain_count: u32);
    /// Upstream: `card::is_capable_be_effect_target(core.reason_effect, core.reason_player)`.
    fn can_be_effect_target_by(&mut self, card: crate::ids::CardId, effect: Option<crate::ids::EffectId>) -> bool;
    fn card_destructable(&mut self, card: crate::ids::CardId, effect: Option<crate::ids::EffectId>) -> Option<bool>;
    fn can_be_effect_target(&mut self, card: crate::ids::CardId) -> bool;
    /// Queues `Processors::SelectCard` over `cards` (`core.select_cards`).
    fn start_select_sum(&mut self, player: u8, acc: u32, min: i32, max: i32, cards: Vec<(crate::ids::CardId, u32)>, mcount: usize);
    fn must_select_cards(&self) -> Vec<crate::ids::CardId>;
    fn set_must_select_cards(&mut self, cards: Vec<crate::ids::CardId>);
    fn start_select_cards(&mut self, player: u8, cancelable: bool, min: u16, max: u16, cards: Vec<crate::ids::CardId>);
    /// `(return_cards.canceled, return_cards.list)`.
    fn return_cards(&self) -> (bool, Vec<crate::ids::CardId>);
    /// The target bookkeeping of `Duel.SelectTarget` / `Duel.SetTargetCard` on `get_chain(0)`: adds the cards to the
    /// chain's targets, relates them to the link and announces them (`group`: the argument was a Group). `None` without a
    /// chain link; `Some(Some(group))` for a continuous effect, whose target group is what `SelectTarget` returns.
    fn add_chain_targets(&mut self, cards: &[crate::ids::CardId], one_message: bool, group: bool) -> Option<Option<crate::ids::GroupId>>;
    /// The cards of `get_chain(0)->target_cards`; `None` without a chain link.
    fn chain_target_cards(&self) -> Option<Vec<crate::ids::CardId>>;
    /// `get_chain(0)->target_player = ...` (`param == false`) or `target_param` (`true`).
    fn set_chain_target_value(&mut self, param: bool, value: i32);
    /// `card::is_has_relation(effect*)` (`chain_count == None`: any relation of the effect) or
    /// `is_has_relation(current_chain[chain_count - 1])` (the count is clamped as upstream does).
    fn card_has_relation(&self, card: crate::ids::CardId, effect: Option<crate::ids::EffectId>, chain_count: u8) -> bool;
    /// One `CHAININFO_*` value of `get_chain(chain_count)`.
    fn chain_info(&mut self, chain_count: u8, flag: i64) -> ChainInfo;
    /// Queues `field::send_to(cards, core.reason_effect, reason, reason_player, player,
    /// LOCATION_GRAVE, 0, POS_FACEUP)`; a `reason_player` of `None` means `core.reason_player`.
    fn break_effect(&mut self);
    fn confirm_cards(&mut self, player: u8, cards: Vec<crate::ids::CardId>);
    fn start_select_yes_no(&mut self, player: u8, description: u64, card: Option<crate::ids::CardId>);
    fn start_select_option(&mut self, player: u8, options: Vec<u64>);
    fn select_option_chosen(&self) -> (i32, Option<u64>);
    fn last_answer(&self) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn send_to(&mut self, cards: Vec<crate::ids::CardId>, destination: u8, reason: u32, player: u8, sequence: u32, position: u32, reason_player: Option<u8>);
    fn destroy(&mut self, cards: Vec<crate::ids::CardId>, reason: u32, dest: u16, reason_player: Option<u8>);
    fn send_to_grave(&mut self, cards: Vec<crate::ids::CardId>, reason: u32, player: u8, reason_player: Option<u8>);
    /// `core.current_chain.size()`, or `core.real_chain_count`.
    fn current_chain_count(&self, real: bool) -> i32;
    /// Records a call to an upstream script function that is not ported.
    fn note_unported(&mut self, name: &str);
    /// A card; `None` for an unknown card.
    fn card(&self, card: crate::ids::CardId) -> Option<&crate::card::Card>;
    /// The Lua object of a card.
    fn card_handle(&self, card: crate::ids::CardId) -> super::ObjHandle;
    /// The Lua object of the group (no reference if unknown).
    fn group_handle(&self, group: crate::ids::GroupId) -> super::ObjHandle;
}

/// The duel lent to native functions while a script runs ([`crate::api::Duel::run_script`]).
pub struct DuelHandle(*mut dyn DuelAccess);

impl DuelHandle {
    /// Wraps an exclusive borrow of the duel. The handle must not outlive the lend it is made
    /// for; `run_script` creates it, lends it, and drops it before returning.
    pub(crate) fn new<'a>(duel: &'a mut (dyn DuelAccess + 'a)) -> Self {
        let ptr: *mut (dyn DuelAccess + 'a) = std::ptr::from_mut(duel);
        // SAFETY: only the trait object's lifetime bound is erased (a raw pointer has no other
        // use for it). The handle is lent through `State::lend` and dropped before the borrow
        // `duel` ends (`run_script`), and it is only dereferenced through `DuelHandle::duel`,
        // so nothing observes the duel after its borrow is over.
        Self(unsafe { std::mem::transmute::<*mut (dyn DuelAccess + 'a), *mut (dyn DuelAccess + 'static)>(ptr) })
    }

    /// The duel. Taking `&mut self` keeps at most one reference alive at a time.
    pub(crate) fn duel(&mut self) -> &mut dyn DuelAccess {
        // SAFETY: `new` was given an exclusive borrow that `run_script` keeps unused for as long
        // as the handle is lent, and `&mut self` (reached only through `Cx::context`, itself
        // `&mut`) rules out a second live reference.
        unsafe { &mut *self.0 }
    }
}

/// The attack bookkeeping of one card (`attack_announce_count`, `attacked_count`,
/// `attacked_cards`, `battled_cards`).
#[derive(Debug, Clone, Default)]
pub struct AttackInfo {
    /// Attack declarations this turn.
    pub announce: u32,
    /// Cards attacked this turn (count).
    pub attacked_count: u32,
    /// Cards attacked.
    pub attacked: Vec<crate::ids::CardId>,
    /// Number of entries in `attacked`, as the script sees it.
    pub attacked_len: usize,
    /// Cards battled.
    pub battled: Vec<crate::ids::CardId>,
    /// Number of entries in `battled`, as the script sees it.
    pub battled_len: usize,
    /// Whether the card attacked directly.
    pub direct: bool,
}
