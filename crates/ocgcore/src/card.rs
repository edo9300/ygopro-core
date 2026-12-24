//! A card in a duel: its data and current placement, and the query encoding.
//!
//! **Scope of this slice:** every getter below follows the C++ rule for a card that no
//! effect applies to. Cards whose script registers effects are rejected at creation
//! (effects registered by scripts make `Duel::process` refuse to run), so that assumption holds for every card that exists. Each getter
//! is where effect-modified values will be added once the effect system is ported.

use crate::api::CardData;
use crate::types::constants as c;
use crate::types::Player;
use crate::wire::Writer;

/// Index of a card in the duel's card arena. Order equals creation order (the C++ `cardid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CardId(pub(crate) u32);

// Constants used below, as `u32` (all fit).
macro_rules! u32c {
    ($($name:ident),*) => {$(
        #[allow(clippy::cast_possible_truncation)]
        const $name: u32 = c::$name as u32;
    )*};
}
u32c!(
    TYPE_MONSTER,
    TYPE_XYZ,
    TYPE_LINK,
    TYPE_FUSION,
    TYPE_PENDULUM,
    STATUS_NO_LEVEL,
    POS_FACEUP,
    QUERY_CODE,
    QUERY_POSITION,
    QUERY_ALIAS,
    QUERY_TYPE,
    QUERY_LEVEL,
    QUERY_RANK,
    QUERY_ATTRIBUTE,
    QUERY_RACE,
    QUERY_ATTACK,
    QUERY_DEFENSE,
    QUERY_BASE_ATTACK,
    QUERY_BASE_DEFENSE,
    QUERY_REASON,
    QUERY_REASON_CARD,
    QUERY_EQUIP_CARD,
    QUERY_TARGET_CARD,
    QUERY_OVERLAY_CARD,
    QUERY_COUNTERS,
    QUERY_OWNER,
    QUERY_STATUS,
    QUERY_IS_PUBLIC,
    QUERY_LSCALE,
    QUERY_RSCALE,
    QUERY_LINK,
    QUERY_IS_HIDDEN,
    QUERY_COVER,
    LINK_MARKER_BOTTOM_LEFT,
    LINK_MARKER_BOTTOM,
    LINK_MARKER_BOTTOM_RIGHT,
    LINK_MARKER_RIGHT,
    LINK_MARKER_TOP_RIGHT,
    LINK_MARKER_TOP,
    LINK_MARKER_TOP_LEFT,
    LINK_MARKER_LEFT
);
/// Fork extension (`ocgapi_constants.h`): `u8`, 1 = a face-up Monster Zone monster that effects forbid to attack.
/// Upstream (fork): `card::STAT_UNSEEN`.
pub(crate) const STAT_UNSEEN: i32 = i32::MIN;
pub(crate) const QUERY_CANNOT_ATTACK: u32 = 0x0400_0000;
/// Fork extension (md A9): `u32`, the card's status flags as the md client's card info icons number them
/// ([`crate::api::card_flags`]). Upstream (fork): none.
pub const QUERY_EFFECT_FLAGS: u32 = 0x0800_0000;
const QUERY_END: u32 = 0x8000_0000; // `c::QUERY_END` does not fit the macro's cast lint-free; same value.
#[allow(clippy::cast_possible_truncation)]
const LOCATION_MZONE: u8 = c::LOCATION_MZONE as u8;
#[allow(clippy::cast_possible_truncation)]

/// The code whose script a card loads: its alias when that is within 10 of its own code
/// (alternate prints share a script), otherwise its own code.
///
/// Upstream: the alias test in `interpreter::register_card`.
#[must_use]
pub fn script_code(data: &CardData) -> u32 {
    if data.alias != 0
        && data.alias < data.code.saturating_add(10)
        && data.code < data.alias.saturating_add(10)
    {
        data.alias
    } else {
        data.code
    }
}

/// A card in the duel.
#[derive(Debug, Clone)]
pub struct Card {
    pub(crate) data: CardData,
    pub(crate) owner: Player,
    /// `None` until the card is placed. Upstream: `current.controler == PLAYER_NONE`.
    pub(crate) controller: Option<Player>,
    /// Raw location bit; 0 when not placed. Upstream: `current.location`.
    pub(crate) location: u8,
    pub(crate) sequence: u32,
    /// Raw position value. Upstream: `current.position`.
    pub(crate) position: u32,
    /// Upstream: `current.pzone`: a Spell-zone card that sits in the Pendulum Zone.
    pub(crate) pzone: bool,
    pub(crate) reason: u32,
    pub(crate) status: u32,
    pub(crate) cover: u32,
    /// Where the card was before its last move. Upstream: `previous`.
    pub(crate) previous: Previous,
    /// Upstream: `temp.sequence`, the zone chosen for a pending move to the field.
    pub(crate) temp_sequence: u32,
    /// Upstream: `announce_count`: attacks announced this turn.
    pub(crate) announce_count: u32,
    /// Upstream: `attack_announce_count`, `attacked_count`.
    pub(crate) attack_announce_count: u32,
    /// Upstream: `equiping_target`, `pre_equip_target`, `equiping_cards` (ordered by card id).
    pub(crate) equiping_target: Option<crate::ids::CardId>,
    pub(crate) pre_equip_target: Option<crate::ids::CardId>,
    pub(crate) equiping_cards: Vec<crate::ids::CardId>,
    /// Upstream: `card::immune_effect`, refreshed only by `refresh_disable_status`.
    pub(crate) immune_effect: Vec<crate::ids::EffectId>,
    /// Upstream: `unique_pos`, `unique_code`, `unique_location` (`SetUniqueOnField` with a code).
    pub(crate) unique_pos: [u8; 2],
    pub(crate) unique_code: u32,
    /// Upstream: `unique_function` (`unique_code` is 1 then): the registry handle of the predicate `SetUniqueOnField` was given.
    pub(crate) unique_function: i32,
    pub(crate) unique_location: u32,
    /// Upstream: `unique_fieldid` (0: alone, `u32::MAX`: violates a uniqueness rule, else the field id of the card it conflicts with) and `unique_effect`.
    pub(crate) unique_fieldid: u32,
    pub(crate) unique_effect: Option<crate::ids::EffectId>,
    pub(crate) attacked_count: u32,
    /// Upstream: `attacked_cards`, `battled_cards`.
    pub(crate) attacked_cards: AttackerMap,
    /// Upstream: `announced_cards`, `direct_attackable`, `attack_controler`.
    pub(crate) announced_cards: AttackerMap,
    /// Upstream: `indestructable_effects` (effect id to times used).
    pub(crate) indestructable_effects: std::collections::BTreeMap<u32, i32>,
    pub(crate) direct_attackable: bool,
    /// Upstream: `spsummon_code` (`Card.SetSPSummonOnce`).
    pub(crate) spsummon_code: u32,
    /// Upstream: `card::spsummon_counter` and `spsummon_counter_rst`: the Special Summons counted per player for the
    /// `EFFECT_SPSUMMON_COUNT_LIMIT` effects this card owns.
    pub(crate) spsummon_counter: [u16; 2],
    pub(crate) spsummon_counter_rst: [u16; 2],
    /// Upstream: `attack_all_target` (`EFFECT_ATTACK_ALL` validity).
    pub(crate) attack_all_target: bool,
    /// Upstream: `assume` (`Card.AssumeProperty`), keyed by `ASSUME_*`.
    pub(crate) assume: std::collections::BTreeMap<u32, u64>,
    pub(crate) attack_controler: Option<Player>,
    pub(crate) battled_cards: AttackerMap,
    /// The effects registered on this card.
    pub(crate) effects: crate::effects::CardEffects,
    /// Upstream: `fieldid`, taken from the shared counter when the card enters the field.
    pub(crate) fieldid: u32,
    /// Upstream: `fieldid_r`.
    pub(crate) fieldid_r: u32,
    /// Upstream: `turnid`, the turn the card was last placed on the field.
    pub(crate) turnid: u32,
    /// Upstream: `previous.code` and friends, recorded when the card leaves the field.
    pub(crate) prev_state: PrevState,
    /// Upstream: `turn_counter`, set by `Card:SetTurnCounter`.
    pub(crate) turn_counter: u32,
    /// Upstream: `card::counters` (type -> [without-permit count, permitted count]).
    pub(crate) counters: std::collections::BTreeMap<u16, [u16; 2]>,
    /// The card's Lua object (strong reference). Upstream: `lua_obj::ref_handle`.
    pub(crate) lua: crate::script::lua::ObjHandle,
    /// Upstream: `summon.player`.
    pub(crate) summon_player: Option<Player>,
    /// Upstream: `sendto_param`.
    pub(crate) sendto: crate::processor::SendToParam,
    /// Upstream: `temp.reason`, `temp.reason_effect`, `temp.reason_player`: saved by `send_to`.
    pub(crate) temp_reason: (u32, Option<crate::ids::EffectId>, u8),
    /// Not upstream: the `fieldid` with which the card is being destroyed as a replacement. `reason` alone does not tell,
    /// because it outlives the destruction: `Duel.Equip` from the Graveyard leaves it as it was.
    pub(crate) replace_destroy_fieldid: Option<u32>,
    /// Upstream: `temp.code`: the value being computed while an effect function runs (so a
    /// re-entrant read sees the base value), `u32::MAX` when nothing is being computed.
    pub(crate) temp_code: u32,
    /// Upstream: `temp.type`.
    pub(crate) temp_type: u32,
    /// Upstream: `temp.attribute`.
    pub(crate) temp_attribute: u64,
    /// Upstream: `temp.race`.
    pub(crate) temp_race: u64,
    /// Upstream: `temp.level`.
    pub(crate) temp_level: u32,
    /// Upstream: `temp.rank`.
    pub(crate) temp_rank: u32,
    /// Upstream: `temp.lscale` / `temp.rscale`.
    pub(crate) temp_scale: [u32; 2],
    /// Upstream: `card::temp.link` / `temp.link_marker` (re-entrancy guards of `get_link` / `get_link_marker`).
    pub(crate) temp_link: u32,
    pub(crate) temp_link_marker: u32,
    /// Upstream: `temp.base_attack`, `temp.attack`, `temp.base_defense`, `temp.defense`; -1 when
    /// unset (upstream's `UINT32_MAX`).
    pub(crate) temp_stats: [i32; 4],
    /// Upstream: `temp.position`; `u32::MAX` until the attack procedure records it.
    pub(crate) temp_position: u32,
    /// Upstream: `summon.type`.
    pub(crate) summon_type: u32,
    /// Last ATK/DEF reported to the host (`stat_reported`); `STAT_UNSEEN` outside the Monster Zone. Fork extension.
    pub(crate) stat_reported: [i32; 2],
    /// Upstream: `release_param`: how many Tributes the card counts as for the Summon being prepared.
    pub(crate) release_param: u32,
    /// Upstream: `summon.location`.
    pub(crate) summon_location: u8,
    /// Upstream: `summon.pzone` (the card was summoned from a Pendulum Zone).
    pub(crate) summon_pzone: bool,
    /// Upstream: `summon.sequence`.
    pub(crate) summon_sequence: u32,
    /// Upstream: `spsummon_param`: `(player << 24) | (nocheck << 16) | (nolimit << 8) | positions`.
    pub(crate) spsummon_param: u32,
    /// Upstream: `current.reason_player`.
    pub(crate) reason_player: u8,
    /// Upstream: `current.reason_effect`.
    pub(crate) reason_effect: Option<crate::ids::EffectId>,
    /// Upstream: `current.reason_card`, the card that caused the reason (battle opponent, summoned card).
    pub(crate) reason_card: Option<crate::ids::CardId>,
    /// Upstream: `relate_effect`: effects (by chain id) this card is related to.
    pub(crate) relate_effect: std::collections::HashSet<(crate::ids::EffectId, u16)>,
    /// Upstream: `relations`: cards this card is related to, with the reset flags (`Card:CreateRelation`).
    /// Upstream: `material_cards`, in card order.
    pub(crate) material_cards: Vec<crate::ids::CardId>,
    pub(crate) relations: std::collections::HashMap<crate::ids::CardId, u32>,
    /// Upstream: `xyz_materials` (in overlay order), `overlay_target` and `pre_overlay_target`.
    pub(crate) xyz_materials: Vec<crate::ids::CardId>,
    pub(crate) overlay_target: Option<crate::ids::CardId>,
    pub(crate) pre_overlay_target: Option<crate::ids::CardId>,
    /// The overlay target's controller, location and sequence, refreshed before each unit step.
    pub(crate) ov_loc: Option<(Option<Player>, u8, u32)>,
    /// Upstream: `effect_target_cards`, in card order.
    pub(crate) target_cards: Vec<crate::ids::CardId>,
    /// Upstream: `effect_target_owner`, in card order.
    pub(crate) target_owner: Vec<crate::ids::CardId>,
}

/// Upstream: the printed-value half of `previous` (`card_state::code`, `code2`, `setcodes`, `type`, ...).
#[derive(Debug, Clone, Default)]
pub(crate) struct PrevState {
    pub(crate) code: u32,
    pub(crate) code2: u32,
    pub(crate) setcodes: Vec<u16>,
    pub(crate) card_type: u32,
    pub(crate) level: u32,
    pub(crate) rank: u32,
    pub(crate) attribute: u32,
    pub(crate) race: u64,
    pub(crate) attack: i32,
    pub(crate) defense: i32,
}

/// Upstream: the `previous` placement of a card.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Previous {
    pub(crate) controller: Option<Player>,
    pub(crate) location: u8,
    pub(crate) sequence: u32,
    pub(crate) position: u32,
    /// Upstream: `previous.pzone`, set when the card left the Pendulum Zone.
    #[allow(dead_code)] // read once Pendulum-zone moves are ported
    pub(crate) pzone: bool,
}

impl Default for Previous {
    /// A fresh card's `previous` state is all zero upstream, which names player 0 (it is not
    /// `PLAYER_NONE` until a move records a card that had no controller).
    fn default() -> Self {
        Self {
            controller: Some(Player::One),
            location: 0,
            sequence: 0,
            position: 0,
            pzone: false,
        }
    }
}

impl Card {
    pub(crate) fn new(data: CardData, owner: Player) -> Self {
        Self {
            data,
            owner,
            controller: None,
            location: 0,
            sequence: 0,
            position: 0,
            pzone: false,
            reason: 0,
            status: 0,
            cover: 0,
            previous: Previous::default(),
            temp_sequence: 0,
            announce_count: 0,
            attack_announce_count: 0,
            equiping_target: None,
            pre_equip_target: None,
            equiping_cards: Vec::new(),
            immune_effect: Vec::new(),
            unique_pos: [0; 2],
            unique_code: 0,
            unique_function: 0,
            unique_location: 0,
            unique_fieldid: 0,
            unique_effect: None,
            attacked_count: 0,
            attacked_cards: AttackerMap::default(),
            announced_cards: AttackerMap::default(),
            indestructable_effects: std::collections::BTreeMap::new(),
            direct_attackable: false,
            spsummon_code: 0,
            spsummon_counter: [0; 2],
            spsummon_counter_rst: [0; 2],
            attack_all_target: true,
            assume: std::collections::BTreeMap::new(),
            attack_controler: None,
            battled_cards: AttackerMap::default(),
            effects: crate::effects::CardEffects::default(),
            fieldid: 0,
            fieldid_r: 0,
            turnid: 0,
            prev_state: PrevState::default(),
            turn_counter: 0,
            counters: std::collections::BTreeMap::new(),
            lua: crate::script::lua::ObjHandle::default(),
            summon_player: None,
            reason_player: 0,
            reason_effect: None,
            reason_card: None,
            relate_effect: std::collections::HashSet::new(),
            relations: std::collections::HashMap::new(),
            target_cards: Vec::new(),
            target_owner: Vec::new(),
            xyz_materials: Vec::new(),
            overlay_target: None,
            pre_overlay_target: None,
            ov_loc: None,
            material_cards: Vec::new(),
            sendto: crate::processor::SendToParam::default(),
            temp_reason: (0, None, 0),
            replace_destroy_fieldid: None,
            temp_code: u32::MAX,
            temp_type: u32::MAX,
            temp_attribute: u64::MAX,
            temp_race: u64::MAX,
            temp_level: u32::MAX,
            temp_rank: u32::MAX,
            temp_scale: [u32::MAX; 2],
            temp_link: u32::MAX,
            temp_link_marker: u32::MAX,
            temp_stats: [-1; 4],
            temp_position: u32::MAX,
            summon_type: 0,
            stat_reported: [STAT_UNSEEN; 2],
            release_param: 1,
            summon_location: 0,
            summon_pzone: false,
            summon_sequence: 0,
            spsummon_param: 0,
        }
    }

    /// The card's printed data.
    #[must_use]
    pub fn data(&self) -> &CardData {
        &self.data
    }

    pub(crate) fn is_monster_by_data(&self) -> bool {
        self.data.card_type & TYPE_MONSTER != 0
    }

    /// Upstream: `card::is_extra_deck_monster`, with `get_extra_deck_types` for the given rules.
    pub(crate) fn is_extra_deck_monster(&self, extra_deck_types: u32) -> bool {
        self.is_monster_by_data() && self.data.card_type & extra_deck_types != 0
    }

    // ---- getters (no-effect case) ----

    /// Upstream: `card::get_level`.
    pub(crate) fn level(&self) -> u32 {
        let t = self.data.card_type;
        // No EFFECT_RANK_LEVEL effects exist, so an Xyz monster has no level.
        if t & TYPE_XYZ != 0
            || t & TYPE_LINK != 0
            || self.status & STATUS_NO_LEVEL != 0
            || t & TYPE_MONSTER == 0
        {
            return 0;
        }
        // A monster's level is at least 1 (EFFECT_ALLOW_NEGATIVE does not apply).
        self.data.level.max(1)
    }

    /// Upstream: `card::get_rank`.
    pub(crate) fn rank(&self) -> u32 {
        let t = self.data.card_type;
        if t & TYPE_XYZ == 0 || self.status & STATUS_NO_LEVEL != 0 || t & TYPE_LINK != 0 {
            return 0;
        }
        self.data.level
    }

    /// Upstream: `card::get_attack` / `get_base_attack`. Outside the monster zone both return the
    /// printed value; stat effects only apply in the monster zone, and none exist yet.
    ///
    /// In the monster zone the value goes through the effect pipeline, which clamps a negative
    /// printed value ("?") to 0 even with no effects. (The summoning statuses that bypass this are
    /// not reachable yet.)
    pub(crate) fn attack(&self) -> i32 {
        if !self.is_monster_by_data() {
            return 0;
        }
        if self.is_in_mzone() {
            self.data.attack.max(0)
        } else {
            self.data.attack
        }
    }

    /// Upstream: `card::get_defense` / `get_base_defense`.
    pub(crate) fn defense(&self) -> i32 {
        if self.data.card_type & TYPE_LINK != 0 || !self.is_monster_by_data() {
            return 0;
        }
        if self.is_in_mzone() {
            self.data.defense.max(0)
        } else {
            self.data.defense
        }
    }

    /// Upstream: `card::rotate(link_marker)`: the markers of a card in defense position on the field.
    pub(crate) fn rotate_link_marker(mut m: u32) -> u32 {
        let bit = |from: u32, to: u32| if m & from != 0 { to } else { 0 };
        m = bit(LINK_MARKER_BOTTOM_LEFT, LINK_MARKER_BOTTOM_RIGHT)
            | bit(LINK_MARKER_BOTTOM, LINK_MARKER_RIGHT)
            | bit(LINK_MARKER_BOTTOM_RIGHT, LINK_MARKER_TOP_RIGHT)
            | bit(LINK_MARKER_RIGHT, LINK_MARKER_TOP)
            | bit(LINK_MARKER_TOP_RIGHT, LINK_MARKER_TOP_LEFT)
            | bit(LINK_MARKER_TOP, LINK_MARKER_LEFT)
            | bit(LINK_MARKER_TOP_LEFT, LINK_MARKER_BOTTOM_LEFT)
            | bit(LINK_MARKER_LEFT, LINK_MARKER_BOTTOM);
        m
    }

    /// Upstream: the `is_public` expression in `card::get_infos` with no effects.
    fn is_public(&self, related_to_chains: bool) -> bool {
        self.position & POS_FACEUP != 0 || related_to_chains
    }

    /// Encodes the card for a query. Upstream: `card::get_infos`.
    ///
    /// Each requested field is `u16 size, u32 flag, value`; `IS_PUBLIC` and the terminating
    /// `QUERY_END` are always written.
    pub(crate) fn write_infos(
        &self,
        flags: u32,
        related_to_chains: bool,
        reason_card: Option<&Card>,
        equip_target: Option<&Card>,
        card_type: u32,
        props: (u32, u64, [u32; 2], u32, (u32, u32, u8)),
        stats: Option<[i32; 6]>,
        cannot_attack: bool,
        effect_flags: u32,
        targets: &[&Card],
        materials: &[u32],
        w: &mut Writer,
    ) {
        let field32 = |w: &mut Writer, flag: u32, v: u32| {
            if flags & flag != 0 {
                w.u16(8).u32(flag).u32(v);
            }
        };
        field32(w, QUERY_CODE, self.data.code);
        field32(w, QUERY_POSITION, self.position);
        field32(w, QUERY_ALIAS, props.3);
        field32(w, QUERY_TYPE, card_type);
        // `stats`: level, rank, attack, defense, base attack and base defense after the stat effects
        field32(
            w,
            QUERY_LEVEL,
            stats.map_or_else(|| self.level(), |s| s[0].cast_unsigned()),
        );
        field32(
            w,
            QUERY_RANK,
            stats.map_or_else(|| self.rank(), |s| s[1].cast_unsigned()),
        );
        field32(w, QUERY_ATTRIBUTE, props.0);
        if flags & QUERY_RACE != 0 {
            w.u16(12).u32(QUERY_RACE).u64(props.1);
        }
        // Signed stats are written as the C++ `static_cast<uint32_t>` does.
        field32(
            w,
            QUERY_ATTACK,
            stats
                .map_or_else(|| self.attack(), |s| s[2])
                .cast_unsigned(),
        );
        field32(
            w,
            QUERY_DEFENSE,
            stats
                .map_or_else(|| self.defense(), |s| s[3])
                .cast_unsigned(),
        );
        field32(
            w,
            QUERY_BASE_ATTACK,
            stats
                .map_or_else(|| self.attack(), |s| s[4])
                .cast_unsigned(),
        );
        field32(
            w,
            QUERY_BASE_DEFENSE,
            stats
                .map_or_else(|| self.defense(), |s| s[5])
                .cast_unsigned(),
        );
        field32(w, QUERY_REASON, self.reason);
        field32(w, QUERY_COVER, self.cover);
        if flags & QUERY_REASON_CARD != 0 {
            w.u16(14).u32(QUERY_REASON_CARD);
            match reason_card {
                Some(k) => k.write_info_location(w),
                None => {
                    w.u16(0).u64(0);
                }
            }
        }
        // Equip card: nothing set, so a zeroed location entry.
        if flags & QUERY_EQUIP_CARD != 0 {
            w.u16(14).u32(QUERY_EQUIP_CARD);
            match equip_target {
                Some(t) => t.write_info_location(w),
                None => {
                    w.u16(0).u64(0);
                }
            }
        }
        if flags & QUERY_TARGET_CARD != 0 {
            w.u16((8 + targets.len() * 10) as u16)
                .u32(QUERY_TARGET_CARD)
                .u32(targets.len() as u32);
            for t in targets {
                t.write_info_location(w);
            }
        }
        // Overlay materials: always empty.
        if flags & QUERY_OVERLAY_CARD != 0 {
            w.u16((8 + materials.len() * 4) as u16)
                .u32(QUERY_OVERLAY_CARD)
                .u32(materials.len() as u32);
            for code in materials {
                w.u32(*code);
            }
        }
        if flags & QUERY_COUNTERS != 0 {
            w.u16((8 + self.counters.len() * 4) as u16)
                .u32(QUERY_COUNTERS)
                .u32(self.counters.len() as u32);
            for (&kind, n) in &self.counters {
                w.u32(u32::from(kind) + ((u32::from(n[0]) + u32::from(n[1])) << 16));
            }
        }
        if flags & QUERY_OWNER != 0 {
            w.u16(5).u32(QUERY_OWNER).u8(self.owner.id());
        }
        field32(w, QUERY_STATUS, self.status);
        // Always written (the C++ has a "to remove once servers are updated" hack for this).
        w.u16(5)
            .u32(QUERY_IS_PUBLIC)
            .u8(u8::from(self.is_public(related_to_chains)));
        field32(w, QUERY_LSCALE, props.2[0]);
        field32(w, QUERY_RSCALE, props.2[1]);
        if flags & QUERY_LINK != 0 {
            w.u16(12).u32(QUERY_LINK).u32(props.4 .0).u32(props.4 .1);
        }
        if flags & QUERY_CANNOT_ATTACK != 0 {
            w.u16(5)
                .u32(QUERY_CANNOT_ATTACK)
                .u8(u8::from(cannot_attack));
        }
        field32(w, QUERY_EFFECT_FLAGS, effect_flags);
        if flags & QUERY_IS_HIDDEN != 0 {
            w.u16(5).u32(QUERY_IS_HIDDEN).u8(props.4 .2);
        }
        w.u16(4).u32(QUERY_END);
    }

    /// `get_info_location` followed by the summon type: the tail of `MSG_SUMMONING`, `MSG_SPSUMMONING` and `MSG_FLIPSUMMONING`
    /// (fork extension, `operations.cpp`: `message->write<uint32_t>(target->summon.type)`).
    pub(crate) fn write_info_location_summon(&self, w: &mut Writer) {
        self.write_info_location(w);
        w.u32(self.summon_type);
    }

    /// Fork extension (md): the player who summoned the card, the last byte of `MSG_SUMMONING`, `MSG_SPSUMMONING` and
    /// `MSG_FLIPSUMMONING` (2 when none is recorded). It differs from the controller for a summon to the opponent's
    /// field; the md host uses it as the summoner of the success cut-in.
    pub(crate) fn write_summoner(&self, w: &mut Writer) {
        w.u8(self.summon_player.map_or(2, Player::id));
    }

    /// Upstream: `card::get_info_location`; an overlay material reports its target's place and its own index.
    pub(crate) fn write_info_location(&self, w: &mut Writer) {
        if let (Some(_), Some((ctl, loc, seq))) = (self.overlay_target, self.ov_loc) {
            w.u8(ctl.map_or(2, Player::id))
                .u8(loc | crate::types::constants::LOCATION_OVERLAY as u8)
                .u32(seq)
                .u32(self.sequence);
            return;
        }
        w.u8(self.controller.map_or(2, Player::id))
            .u8(self.location)
            .u32(self.sequence)
            .u32(self.position);
    }

    /// Upstream: `card_state::is_location(uint16_t)`: the plain location bits plus the symbolic
    /// zones (main/extra monster zone, spell/trap zone, field zone). The pendulum zone is not
    /// tracked yet, so `LOCATION_PZONE` never matches.
    pub(crate) fn is_location(&self, loc: u16) -> bool {
        let loc = u64::from(loc);
        if u64::from(self.location) & (loc & 0xff) != 0 {
            return true;
        }
        let (l, seq) = (u64::from(self.location), self.sequence);
        (loc & c::LOCATION_EMZONE != 0 && l == c::LOCATION_MZONE && seq >= 5)
            || (loc & c::LOCATION_MMZONE != 0 && l == c::LOCATION_MZONE && seq < 5)
            || (loc & c::LOCATION_STZONE != 0 && l == c::LOCATION_SZONE && seq < 5)
            || (loc & c::LOCATION_FZONE != 0 && l == c::LOCATION_SZONE && seq == 5)
            || (loc & c::LOCATION_PZONE != 0 && l == c::LOCATION_SZONE && self.pzone)
    }

    pub(crate) fn is_in_mzone(&self) -> bool {
        self.location == LOCATION_MZONE
    }

    pub(crate) fn is_fusion(&self) -> bool {
        self.data.card_type & TYPE_FUSION != 0
    }

    pub(crate) fn is_pendulum(&self) -> bool {
        self.data.card_type & TYPE_PENDULUM != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(t: u32, level: u32) -> Card {
        Card::new(
            CardData {
                code: 100,
                card_type: t,
                level,
                attack: 1000,
                defense: 500,
                ..CardData::default()
            },
            Player::One,
        )
    }

    #[test]
    fn alternate_prints_use_the_alias_script_only_when_close() {
        let d = |code, alias| CardData {
            code,
            alias,
            ..CardData::default()
        };
        assert_eq!(script_code(&d(100, 0)), 100);
        assert_eq!(script_code(&d(100, 99)), 99);
        assert_eq!(script_code(&d(100, 109)), 109);
        assert_eq!(
            script_code(&d(100, 110)),
            100,
            "10 or more apart: own script"
        );
        assert_eq!(script_code(&d(100, 90)), 100);
        assert_eq!(script_code(&d(100, 91)), 91);
    }

    #[test]
    fn monster_level_is_at_least_one_and_non_monsters_have_none() {
        assert_eq!(card(TYPE_MONSTER, 0).level(), 1);
        assert_eq!(card(TYPE_MONSTER, 4).level(), 4);
        assert_eq!(card(0x2, 4).level(), 0); // spell
        assert_eq!(card(TYPE_MONSTER | TYPE_XYZ, 4).level(), 0);
        assert_eq!(card(TYPE_MONSTER | TYPE_XYZ, 4).rank(), 4);
        assert_eq!(card(TYPE_MONSTER | TYPE_LINK, 2).level(), 0);
    }

    #[test]
    fn negative_stats_read_as_zero_only_in_the_monster_zone() {
        let mut c = card(TYPE_MONSTER, 4);
        c.data.attack = -2;
        assert_eq!(c.attack(), -2);
        c.location = LOCATION_MZONE;
        assert_eq!(c.attack(), 0);
    }

    #[test]
    fn stats_follow_the_monster_and_link_rules() {
        assert_eq!(
            (
                card(TYPE_MONSTER, 4).attack(),
                card(TYPE_MONSTER, 4).defense()
            ),
            (1000, 500)
        );
        assert_eq!((card(0x2, 4).attack(), card(0x2, 4).defense()), (0, 0));
        assert_eq!(card(TYPE_MONSTER | TYPE_LINK, 2).defense(), 0);
    }

    #[test]
    fn query_always_ends_with_public_and_end_markers() {
        let mut w = Writer::new();
        card(TYPE_MONSTER, 4).write_infos(
            0,
            false,
            None,
            None,
            0,
            (0, 0, [0, 0], 0, (0, 0, 0)),
            None,
            false,
            0,
            &[],
            &[],
            &mut w,
        );
        // IS_PUBLIC (u16 5, u32 flag, u8) then QUERY_END (u16 4, u32 flag)
        assert_eq!(w.finish().len(), 7 + 6);
    }
}

/// Upstream: `card::attacker_map`: opponents a card attacked or battled, keyed by their `fieldid_r`
/// (`0` for a direct attack), each with how many times.
#[derive(Debug, Clone, Default)]
pub(crate) struct AttackerMap {
    entries: Vec<(u32, Option<crate::ids::CardId>, u32)>,
}

impl AttackerMap {
    pub(crate) fn add(&mut self, card: Option<(crate::ids::CardId, u32)>) {
        let fid = card.map_or(0, |(_, f)| f);
        if let Some(e) = self.entries.iter_mut().find(|e| e.0 == fid) {
            e.2 += 1;
        } else {
            self.entries.push((fid, card.map(|(c, _)| c), 1));
        }
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    /// Upstream: `findcard(card)`: how many times the card with this `fieldid_r` was added.
    pub(crate) fn find(&self, fid: u32) -> u32 {
        self.entries.iter().find(|e| e.0 == fid).map_or(0, |e| e.2)
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Upstream: `findcard(nullptr)` as a boolean.
    pub(crate) fn has_direct(&self) -> bool {
        self.entries.iter().any(|e| e.0 == 0)
    }

    pub(crate) fn cards(&self) -> Vec<crate::ids::CardId> {
        let mut v: Vec<_> = self.entries.iter().filter_map(|e| e.1).collect();
        v.sort_unstable();
        v
    }
}
