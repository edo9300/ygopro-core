//! Messages the core emits, typed where ported and carried as raw bytes otherwise.
//!
//! Every message re-encodes to exactly the bytes it was decoded from, so the
//! differential harness can compare cores on the wire format while handlers
//! are ported one at a time.
//!
//! Every message the upstream core writes with `new_message(MSG_...)` has a typed variant, with
//! the layout read off its `message->write<T>(...)` call sites (see [`layouts`] for the shared
//! records). A frame that does not match its layout exactly (short, trailing bytes, an
//! impossible value) decodes to [`Message::Raw`], so encoding is always lossless. The ids upstream
//! never emits through the core (`MSG_START`, `MSG_WAITING`, `MSG_UPDATE_DATA`, `MSG_UPDATE_CARD`,
//! `MSG_REQUEST_DECK`, `MSG_REFRESH_DECK`, `MSG_UNEQUIP`, `MSG_CREATE_RELATION`,
//! `MSG_RELEASE_RELATION`, `MSG_BE_CHAIN_TARGET`, `MSG_CUSTOM_MSG`: host-side messages) stay `Raw`.

pub mod layouts;

use crate::types::constants as c;
use crate::types::Player;
use crate::wire::{Reader, Truncated, Writer};
pub use layouts::{
    Attackable, BattleSide, CardLoc, CardPlace, CardSlot8, ChainChoice, CmdChain, CodePos,
    CounterCard, List8, Loc, ReloadBody, ReloadChain, ReloadPlayer, SetMoves, SortEntry, SumCard,
    TagLists, Text, TributeCard, Wire, ZoneSlot,
};

/// Why a payload could not be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// Payload shorter than the message requires.
    Truncated,
    /// Payload was empty (no message id).
    Empty,
    /// A player byte was not 0 or 1.
    BadPlayer(u8),
    /// A byte held a value its field cannot take (a flag other than 0 or 1, a missing terminator).
    Invalid,
}

impl From<Truncated> for DecodeError {
    fn from(_: Truncated) -> Self {
        Self::Truncated
    }
}

/// Message ids are all below 256 (checked by `ids_fit_in_a_byte`).
#[allow(clippy::cast_possible_truncation)]
const fn id(v: u64) -> u8 {
    v as u8
}

/// Declares [`Message`]: one variant per `(name, MSG_ id, fields)`, with the decoder and encoder
/// generated from the same field list so the two cannot disagree.
macro_rules! messages {
    ($($(#[$m:meta])* $name:ident = $id:ident $({ $($f:ident : $t:ty),* $(,)? })?),* $(,)?) => {
        /// A core output message.
        #[derive(Debug, Clone, PartialEq, Eq)]
        #[allow(missing_docs)]
        pub enum Message {
            $($(#[$m])* $name $({ $($f: $t),* })?,)*
            /// Any message that is not typed (or whose bytes do not fit its layout); bytes after the id.
            Raw {
                /// Message id.
                id: u8,
                /// Bytes following the id.
                payload: Vec<u8>,
            },
        }

        impl Message {
            /// The message ids that have a typed variant.
            pub const TYPED_IDS: &'static [u64] = &[$(c::$id),*];

            fn decode_typed(mid: u8, r: &mut Reader<'_>) -> Result<Option<Self>, DecodeError> {
                Ok(Some(match u64::from(mid) {
                    $(c::$id => Self::$name $({ $($f: <$t as Wire>::read(r)?),* })?,)*
                    _ => return Ok(None),
                }))
            }

            /// Appends the typed encoding; false for [`Message::Raw`].
            fn encode_typed(&self, w: &mut Writer) -> bool {
                match self {
                    $(Self::$name $({ $($f),* })? => {
                        w.u8(id(c::$id));
                        $($( Wire::write($f, w); )*)?
                    })*
                    Self::Raw { .. } => return false,
                }
                true
            }
        }
    };
}

messages! {
    /// `MSG_RETRY`: the last response was invalid.
    Retry = MSG_RETRY,
    /// `MSG_HINT`: a hint of the given kind for a player, with a 64-bit datum.
    Hint = MSG_HINT { kind: u8, player: u8, data: u64 },
    /// `MSG_WIN`.
    Win = MSG_WIN { player: u8, reason: u8 },
    /// `MSG_SELECT_BATTLECMD`: activatable effects, cards that can attack, then the Main Phase 2 and End Phase flags.
    SelectBattleCmd = MSG_SELECT_BATTLECMD { player: u8, activatable: Vec<CmdChain>, attackable: Vec<Attackable>, to_m2: u8, to_ep: u8 },
    /// `MSG_SELECT_IDLECMD`.
    SelectIdleCmd = MSG_SELECT_IDLECMD {
        player: u8,
        summonable: Vec<CardPlace>,
        spsummonable: Vec<CardPlace>,
        repositionable: Vec<CardSlot8>,
        msetable: Vec<CardPlace>,
        ssetable: Vec<CardPlace>,
        activatable: Vec<CmdChain>,
        to_bp: u8,
        to_ep: u8,
        shuffle: u8,
    },
    /// `MSG_SELECT_EFFECTYN`.
    SelectEffectYn = MSG_SELECT_EFFECTYN { player: u8, code: u32, loc: Loc, description: u64 },
    /// `MSG_SELECT_YESNO`.
    SelectYesNo = MSG_SELECT_YESNO { player: u8, description: u64 },
    /// `MSG_SELECT_OPTION`.
    SelectOption = MSG_SELECT_OPTION { player: u8, options: List8<u64> },
    /// `MSG_SELECT_CARD`.
    SelectCard = MSG_SELECT_CARD { player: u8, cancelable: u8, min: u32, max: u32, cards: Vec<CardLoc> },
    /// `MSG_SELECT_CHAIN`.
    SelectChain = MSG_SELECT_CHAIN { player: u8, special_count: u8, forced: u8, hint_timing: u32, hint_timing_opponent: u32, chains: Vec<ChainChoice> },
    /// `MSG_SELECT_PLACE`: zones to choose, with the unavailable-zone mask.
    SelectPlace = MSG_SELECT_PLACE { player: u8, count: u8, flag: u32 },
    /// `MSG_SELECT_POSITION`.
    SelectPosition = MSG_SELECT_POSITION { player: u8, code: u32, positions: u8 },
    /// `MSG_SELECT_TRIBUTE`.
    SelectTribute = MSG_SELECT_TRIBUTE { player: u8, cancelable: u8, min: u32, max: u32, cards: Vec<TributeCard> },
    /// `MSG_SORT_CHAIN`.
    SortChain = MSG_SORT_CHAIN { player: u8, cards: Vec<SortEntry> },
    /// `MSG_SELECT_COUNTER`.
    SelectCounter = MSG_SELECT_COUNTER { player: u8, counter_type: u16, count: u16, cards: Vec<CounterCard> },
    /// `MSG_SELECT_SUM`: the mode byte (0 when a maximum applies), the target, bounds, forced and optional cards.
    SelectSum = MSG_SELECT_SUM { player: u8, exact: u8, target: u32, min: u32, max: u32, must: Vec<SumCard>, cards: Vec<SumCard> },
    /// `MSG_SELECT_DISFIELD`.
    SelectDisfield = MSG_SELECT_DISFIELD { player: u8, count: u8, flag: u32 },
    /// `MSG_SORT_CARD`.
    SortCard = MSG_SORT_CARD { player: u8, cards: Vec<SortEntry> },
    /// `MSG_SELECT_UNSELECT_CARD`.
    SelectUnselectCard = MSG_SELECT_UNSELECT_CARD { player: u8, finishable: u8, cancelable: u8, min: u32, max: u32, cards: Vec<CardLoc>, unselect: Vec<CardLoc> },
    /// `MSG_CONFIRM_DECKTOP`.
    ConfirmDeckTop = MSG_CONFIRM_DECKTOP { player: u8, cards: Vec<CardPlace> },
    /// `MSG_CONFIRM_CARDS`.
    ConfirmCards = MSG_CONFIRM_CARDS { player: u8, cards: Vec<CardPlace> },
    /// `MSG_SHUFFLE_DECK`.
    ShuffleDeck = MSG_SHUFFLE_DECK { player: u8 },
    /// `MSG_SHUFFLE_HAND`: the codes in the new order.
    ShuffleHand = MSG_SHUFFLE_HAND { player: u8, codes: Vec<u32> },
    /// `MSG_SWAP_GRAVE_DECK`: the Extra Deck count and the bitmap of the cards that went to the Extra Deck.
    SwapGraveDeck = MSG_SWAP_GRAVE_DECK { player: u8, extra_count: u32, extra_mask: Vec<u8> },
    /// `MSG_SHUFFLE_SET_CARD`.
    ShuffleSetCard = MSG_SHUFFLE_SET_CARD { location: u8, moves: SetMoves },
    /// `MSG_REVERSE_DECK`.
    ReverseDeck = MSG_REVERSE_DECK,
    /// `MSG_DECK_TOP`.
    DeckTop = MSG_DECK_TOP { player: u8, sequence: u32, code: u32, position: u32 },
    /// `MSG_SHUFFLE_EXTRA`: the codes in the new order.
    ShuffleExtra = MSG_SHUFFLE_EXTRA { player: u8, codes: Vec<u32> },
    /// `MSG_NEW_TURN`.
    NewTurn = MSG_NEW_TURN { player: Player },
    /// `MSG_NEW_PHASE`.
    NewPhase = MSG_NEW_PHASE { phase: u16 },
    /// `MSG_CONFIRM_EXTRATOP`.
    ConfirmExtraTop = MSG_CONFIRM_EXTRATOP { player: u8, cards: Vec<CardPlace> },
    /// `MSG_MOVE`: a card moved between two places for a reason.
    Move = MSG_MOVE { code: u32, from: Loc, to: Loc, reason: u32 },
    /// `MSG_POS_CHANGE`.
    PosChange = MSG_POS_CHANGE { code: u32, controller: u8, location: u8, sequence: u8, previous_position: u8, position: u8 },
    /// `MSG_SET`.
    Set = MSG_SET { code: u32, loc: Loc },
    /// `MSG_SWAP`: two cards exchange places.
    Swap = MSG_SWAP { code1: u32, loc1: Loc, code2: u32, loc2: Loc },
    /// `MSG_FIELD_DISABLED`: the mask of disabled zones.
    FieldDisabled = MSG_FIELD_DISABLED { flags: u32 },
    /// `MSG_SUMMONING`.
    Summoning = MSG_SUMMONING { code: u32, loc: Loc, summon_type: u32, summoner: u8 },
    /// `MSG_SUMMONED`.
    Summoned = MSG_SUMMONED,
    /// `MSG_SPSUMMONING` (the code is 0 for a face-down card). `procedure` (fork extension, md A1): for a summon by
    /// one of the card's own procedures, which one, counted from 1 in registration order; 0 for any other summon.
    /// `summoner` (fork extension, md) on the three summon messages: the summoning player (2 if none).
    SpSummoning = MSG_SPSUMMONING { code: u32, loc: Loc, summon_type: u32, procedure: u32, summoner: u8 },
    /// `MSG_SPSUMMONED`.
    SpSummoned = MSG_SPSUMMONED,
    /// `MSG_FLIPSUMMONING`.
    FlipSummoning = MSG_FLIPSUMMONING { code: u32, loc: Loc, summon_type: u32, summoner: u8 },
    /// `MSG_FLIPSUMMONED`.
    FlipSummoned = MSG_FLIPSUMMONED,
    /// `MSG_CHAINING`: the handler, the triggering place, the effect description and the new chain length.
    Chaining = MSG_CHAINING { code: u32, loc: Loc, controller: u8, location: u8, sequence: u32, description: u64, chain_count: u32 },
    /// `MSG_CHAINED`.
    Chained = MSG_CHAINED { chain_count: u8 },
    /// `MSG_CHAIN_SOLVING`.
    ChainSolving = MSG_CHAIN_SOLVING { chain_count: u8 },
    /// `MSG_CHAIN_SOLVED`.
    ChainSolved = MSG_CHAIN_SOLVED { chain_count: u8 },
    /// `MSG_CHAIN_END`.
    ChainEnd = MSG_CHAIN_END,
    /// `MSG_CHAIN_NEGATED`.
    ChainNegated = MSG_CHAIN_NEGATED { chain_count: u8 },
    /// `MSG_CHAIN_DISABLED`.
    ChainDisabled = MSG_CHAIN_DISABLED { chain_count: u8 },
    /// `MSG_CARD_SELECTED`.
    CardSelected = MSG_CARD_SELECTED { cards: Vec<Loc> },
    /// `MSG_RANDOM_SELECTED`.
    RandomSelected = MSG_RANDOM_SELECTED { player: u8, cards: Vec<Loc> },
    /// `MSG_BECOME_TARGET`.
    BecomeTarget = MSG_BECOME_TARGET { cards: Vec<Loc> },
    /// `MSG_DRAW`: the drawn cards' codes and positions.
    Draw = MSG_DRAW { player: u8, cards: Vec<CodePos> },
    /// `MSG_DAMAGE`.
    Damage = MSG_DAMAGE { player: Player, amount: u32 },
    /// `MSG_RECOVER`.
    Recover = MSG_RECOVER { player: Player, amount: u32 },
    /// `MSG_EQUIP`: the equip card and its target.
    Equip = MSG_EQUIP { card: Loc, target: Loc },
    /// `MSG_LPUPDATE`.
    LpUpdate = MSG_LPUPDATE { player: Player, lp: u32 },
    /// `MSG_CARD_TARGET`.
    CardTarget = MSG_CARD_TARGET { card: Loc, target: Loc },
    /// `MSG_CANCEL_TARGET`.
    CancelTarget = MSG_CANCEL_TARGET { card: Loc, target: Loc },
    /// `MSG_PAY_LPCOST`.
    PayLpCost = MSG_PAY_LPCOST { player: Player, amount: u32 },
    /// `MSG_ADD_COUNTER`.
    AddCounter = MSG_ADD_COUNTER { counter_type: u16, controller: u8, location: u8, sequence: u8, count: u16 },
    /// `MSG_REMOVE_COUNTER`.
    RemoveCounter = MSG_REMOVE_COUNTER { counter_type: u16, controller: u8, location: u8, sequence: u8, count: u16 },
    /// `MSG_ATTACK`: the attacker and its target (an all-zero place for a direct attack).
    Attack = MSG_ATTACK { attacker: Loc, target: Loc },
    /// `MSG_BATTLE`: both sides' stats at damage calculation.
    Battle = MSG_BATTLE { attacker: BattleSide, target: BattleSide },
    /// `MSG_ATTACK_DISABLED`.
    AttackDisabled = MSG_ATTACK_DISABLED,
    /// `MSG_DAMAGE_STEP_START`.
    DamageStepStart = MSG_DAMAGE_STEP_START,
    /// `MSG_DAMAGE_STEP_END`.
    DamageStepEnd = MSG_DAMAGE_STEP_END,
    /// `MSG_MISSED_EFFECT`.
    MissedEffect = MSG_MISSED_EFFECT { loc: Loc, code: u32 },
    /// `MSG_TOSS_COIN`: the results (1 heads).
    TossCoin = MSG_TOSS_COIN { player: u8, results: List8<u8> },
    /// `MSG_TOSS_DICE`.
    TossDice = MSG_TOSS_DICE { player: u8, results: List8<u8> },
    /// `MSG_ROCK_PAPER_SCISSORS`.
    RockPaperScissors = MSG_ROCK_PAPER_SCISSORS { player: u8 },
    /// `MSG_HAND_RES`: both players' hands packed into one byte.
    HandRes = MSG_HAND_RES { hands: u8 },
    /// `MSG_ANNOUNCE_RACE`: how many to pick and the selectable race mask.
    AnnounceRace = MSG_ANNOUNCE_RACE { player: u8, count: u8, available: u64 },
    /// `MSG_ANNOUNCE_ATTRIB`.
    AnnounceAttrib = MSG_ANNOUNCE_ATTRIB { player: u8, count: u8, available: u32 },
    /// `MSG_ANNOUNCE_CARD`: the filter opcodes.
    AnnounceCard = MSG_ANNOUNCE_CARD { player: u8, options: List8<u64> },
    /// `MSG_ANNOUNCE_NUMBER`.
    AnnounceNumber = MSG_ANNOUNCE_NUMBER { player: u8, options: List8<u64> },
    /// `MSG_CARD_HINT`.
    CardHint = MSG_CARD_HINT { card: Loc, kind: u8, data: u64 },
    /// `MSG_TAG_SWAP`.
    TagSwap = MSG_TAG_SWAP { player: u8, lists: TagLists },
    /// `MSG_RELOAD_FIELD`.
    ReloadField = MSG_RELOAD_FIELD { body: ReloadBody },
    /// `MSG_AI_NAME` (`Debug.SetAIName`).
    AiName = MSG_AI_NAME { text: Text },
    /// `MSG_SHOW_HINT` (`Debug.ShowHint`).
    ShowHint = MSG_SHOW_HINT { text: Text },
    /// `MSG_PLAYER_HINT`.
    PlayerHint = MSG_PLAYER_HINT { player: u8, kind: u8, data: u64 },
    /// `MSG_MATCH_KILL`.
    MatchKill = MSG_MATCH_KILL { code: u32 },
    /// `MSG_REMOVE_CARDS`.
    RemoveCards = MSG_REMOVE_CARDS { cards: Vec<Loc> },
    /// `MSG_BATTLE_STEP` (fork extension, md): a Battle Phase step the upstream messages do not mark
    /// (`c::BATTLE_STEP_BEFORE_CALC` .. `c::BATTLE_STEP_END_STEP`).
    BattleStep = MSG_BATTLE_STEP { step: u8 },
    /// `MSG_NO_CANDIDATE` (fork extension, md): chain link `link` found no card in hand to
    /// Special Summon.
    NoCandidate = MSG_NO_CANDIDATE { link: u8 },
}

/// The messages that were typed first; a payload cut short is an error for these (every later one
/// falls back to [`Message::Raw`] instead, so a layout mistake can never panic a host).
const fn truncation_is_error(mid: u8) -> bool {
    matches!(
        mid as u64,
        c::MSG_WIN
            | c::MSG_NEW_TURN
            | c::MSG_NEW_PHASE
            | c::MSG_DAMAGE
            | c::MSG_RECOVER
            | c::MSG_LPUPDATE
            | c::MSG_PAY_LPCOST
    )
}

impl Message {
    /// Decodes one frame payload (message id first).
    ///
    /// A typed message whose bytes do not fit its layout exactly falls back to [`Message::Raw`] so
    /// re-encoding is always lossless.
    ///
    /// # Errors
    /// See [`DecodeError`].
    pub fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let (&mid, body) = payload.split_first().ok_or(DecodeError::Empty)?;
        let mut r = Reader::new(body);
        match Self::decode_typed(mid, &mut r) {
            Ok(Some(m)) if r.is_empty() => Ok(m),
            Err(DecodeError::Truncated) if truncation_is_error(mid) => Err(DecodeError::Truncated),
            Ok(_) | Err(_) => Ok(Self::Raw {
                id: mid,
                payload: body.to_vec(),
            }),
        }
    }

    /// Encodes to the C++ payload format (message id first, no frame header).
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        if !self.encode_typed(&mut w) {
            if let Self::Raw { id, payload } = self {
                w.u8(*id).bytes(payload);
            }
        }
        w.finish()
    }

    /// The message id on the wire.
    #[must_use]
    pub fn message_id(&self) -> u8 {
        self.encode()[0]
    }

    /// True for every variant except [`Message::Raw`].
    #[must_use]
    pub const fn is_typed(&self) -> bool {
        !matches!(self, Self::Raw { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_fit_in_a_byte() {
        assert!(c::MSG_REMOVE_CARDS < 256 && c::MSG_CUSTOM_MSG < 256 && c::MSG_BATTLE_STEP < 256);
        assert!(c::MSG_NO_CANDIDATE < 256);
    }

    /// A deterministic xorshift stream stands in for a fuzzer: arbitrary payloads never panic and,
    /// when they decode, re-encode to the same bytes (the `Raw` fallback keeps this lossless).
    #[test]
    fn arbitrary_payloads_decode_without_panicking_and_round_trip() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..200_000 {
            let len = (next() % 48) as usize;
            let mut payload: Vec<u8> = (0..len).map(|_| next().to_le_bytes()[0]).collect();
            // Small counts make the list layouts reachable.
            for b in &mut payload {
                if next() % 3 == 0 {
                    *b %= 3;
                }
            }
            if let Some(first) = payload.first_mut() {
                // bias the id toward the typed messages so every branch is reached
                if next() % 4 != 0 {
                    *first = u8::try_from(
                        Message::TYPED_IDS[(next() as usize) % Message::TYPED_IDS.len()],
                    )
                    .unwrap();
                }
            }
            if let Ok(m) = Message::decode(&payload) {
                assert_eq!(m.encode(), payload, "payload {payload:02x?}");
            }
        }
    }

    #[test]
    fn typed_messages_round_trip() {
        let loc = Loc {
            controller: 1,
            location: 4,
            sequence: 2,
            position: 8,
        };
        let msgs = [
            Message::Retry,
            Message::Win {
                player: 1,
                reason: 4,
            },
            Message::NewTurn {
                player: Player::Two,
            },
            Message::NewPhase { phase: 0x80 },
            Message::Damage {
                player: Player::One,
                amount: 1500,
            },
            Message::LpUpdate {
                player: Player::Two,
                lp: 8000,
            },
            Message::Move {
                code: 7,
                from: loc.clone(),
                to: Loc {
                    location: 16,
                    ..loc.clone()
                },
                reason: 0x40,
            },
            Message::SelectCard {
                player: 0,
                cancelable: 1,
                min: 1,
                max: 2,
                cards: vec![CardLoc {
                    code: 5,
                    loc: loc.clone(),
                }],
            },
            Message::SelectOption {
                player: 1,
                options: List8(vec![1, 2, 3]),
            },
            Message::ShowHint {
                text: Text(b"hi".to_vec()),
            },
            Message::ShuffleSetCard {
                location: 8,
                moves: SetMoves {
                    from: vec![loc.clone()],
                    to: vec![loc.clone()],
                },
            },
            Message::TagSwap {
                player: 0,
                lists: TagLists {
                    main: 3,
                    extra_p: 0,
                    top: 0,
                    hand: vec![CodePos {
                        code: 1,
                        position: 2,
                    }],
                    extra: vec![],
                },
            },
            Message::Battle {
                attacker: BattleSide {
                    loc: loc.clone(),
                    attack: 1,
                    defense: 2,
                    destroyed: 1,
                },
                target: BattleSide {
                    loc,
                    attack: 0,
                    defense: 0,
                    destroyed: 0,
                },
            },
        ];
        for m in msgs {
            assert!(m.is_typed());
            assert_eq!(Message::decode(&m.encode()).unwrap(), m);
        }
    }

    #[test]
    fn every_typed_id_has_a_distinct_variant() {
        let mut ids = Message::TYPED_IDS.to_vec();
        ids.sort_unstable();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n);
        assert_eq!(n, 86, "typed ids: {n}");
        // the fork's Battle Phase step (md): one byte after the id
        let step = Message::decode(&[id(c::MSG_BATTLE_STEP), c::BATTLE_STEP_CALC]).unwrap();
        assert_eq!(
            step,
            Message::BattleStep {
                step: c::BATTLE_STEP_CALC
            }
        );
        assert_eq!(step.encode(), [id(c::MSG_BATTLE_STEP), c::BATTLE_STEP_CALC]);
    }

    #[test]
    fn no_candidate_round_trips() {
        let m = Message::decode(&[id(c::MSG_NO_CANDIDATE), 2]).unwrap();
        assert_eq!(m, Message::NoCandidate { link: 2 });
        assert_eq!(m.encode(), [id(c::MSG_NO_CANDIDATE), 2]);
    }

    #[test]
    fn unknown_and_malformed_players_stay_lossless() {
        let bytes = [id(c::MSG_DAMAGE), 7, 1, 0, 0, 0];
        let m = Message::decode(&bytes).unwrap();
        assert!(matches!(m, Message::Raw { .. }));
        assert_eq!(m.encode(), bytes);
        let unknown = [250u8, 1, 2, 3];
        assert_eq!(Message::decode(&unknown).unwrap().encode(), unknown);
        // trailing bytes and a short body of a later-typed message fall back to Raw
        let long = [id(c::MSG_SHUFFLE_DECK), 0, 9];
        assert!(!Message::decode(&long).unwrap().is_typed());
        let short = [id(c::MSG_SELECT_YESNO), 0, 1];
        assert!(!Message::decode(&short).unwrap().is_typed());
    }

    #[test]
    fn truncated_typed_message_is_an_error() {
        assert_eq!(
            Message::decode(&[id(c::MSG_NEW_PHASE), 1]),
            Err(DecodeError::Truncated)
        );
        assert_eq!(Message::decode(&[]), Err(DecodeError::Empty));
    }
}
