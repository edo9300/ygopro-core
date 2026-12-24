//! The typed interface of a duel: what the engine asks a player ([`Request`]), what the player answers ([`Response`]), and
//! [`Duel::next`] / [`Duel::answer`] to drive it.
//!
//! A prompt is reported as a [`Request`] that lists every legal choice, so a UI or an AI never decodes bit fields or builds
//! response bytes: it picks from the lists in the request and passes the index (or indices) back. [`Request::encode`]
//! validates the answer against the request, then produces exactly the bytes the processor parses.
//!
//! The processor still validates every answer itself: an answer that passes [`Request::encode`] but breaks a rule only the
//! processor knows (the exact-sum rule of `Request::Sum`, a card code the host does not know) comes back as a retry event
//! followed by the same request again.

use crate::api::Duel;
use crate::message::Message;

/// A zone a player can be asked to choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ZoneChoice {
    /// Whose zone (absolute player id, 0 or 1).
    pub controller: u8,
    /// Which zone.
    pub zone: ZoneKind,
}

/// A field zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZoneKind {
    /// Monster Zone `0..=6` (5 and 6 are the Extra Monster Zones).
    Monster(u8),
    /// Spell & Trap Zone `0..=7` (6 and 7 are the Pendulum Zones).
    Spell(u8),
}

/// A hand in Rock-Paper-Scissors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RpsHand {
    /// Scissors (wire value 1).
    Scissors = 1,
    /// Rock (wire value 2).
    Rock = 2,
    /// Paper (wire value 3).
    Paper = 3,
}

/// What the engine asks a player. Lists keep the order the processor numbers its choices in; the prompt message itself is
/// kept as `message` so every field the engine sent (cards, descriptions, hints) is available to a UI.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The player who answers.
    pub player: u8,
    /// What kind of answer is expected and the limits on it.
    pub shape: Shape,
    /// The prompt message as the engine emitted it.
    pub message: Message,
}

/// The answer a request expects, reduced to what validation needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    /// Main-phase menu: `Summon`, `SpecialSummon`, `Reposition`, `MonsterSet`, `SpellSet`, `Activate` (with the list
    /// lengths), `ToBattle`, `ToEnd`, `Shuffle`.
    Idle {
        /// Lengths of the six lists, in the order summon, special summon, reposition, monster set, spell set, activate.
        counts: [usize; 6],
        /// The Battle Phase can be entered.
        to_battle: bool,
        /// The turn can be ended.
        to_end: bool,
        /// The hand can be shuffled.
        shuffle: bool,
    },
    /// Battle-phase menu: `Activate`, `Attack`, `ToMain2`, `ToEnd`.
    Battle {
        /// Number of activatable effects.
        activate: usize,
        /// Number of attackers.
        attack: usize,
        /// Main Phase 2 can be entered.
        to_main2: bool,
        /// The turn can be ended.
        to_end: bool,
    },
    /// Chain window: `Index` of one option, or `Pass` unless forced.
    Chain {
        /// Number of options.
        options: usize,
        /// Passing is not allowed.
        forced: bool,
    },
    /// `Bool`.
    YesNo,
    /// `Index` of one of `n` choices.
    Choice {
        /// Number of choices.
        n: usize,
    },
    /// `Cards`: `min..=max` of `n` candidates, optionally `Cancel`.
    Cards {
        /// Number of candidates.
        n: usize,
        /// Fewest cards.
        min: u32,
        /// Most cards.
        max: u32,
        /// `Cancel` is allowed.
        cancelable: bool,
        /// Per-candidate worth for a tribute selection (`min` is then a sum of worths); empty otherwise.
        worth: Vec<u32>,
    },
    /// One at a time: `Pick(i)` over `selectable` then `selected`, `Finish`.
    Unselect {
        /// Cards that can be added.
        selectable: usize,
        /// Cards that can be taken back.
        selected: usize,
        /// `Finish` is allowed.
        finishable: bool,
        /// `Finish` cancels.
        cancelable: bool,
    },
    /// `Cards` over `params.len()` candidates whose sum values (two per card: low and high half) must reach `target`.
    Sum {
        /// The value to reach.
        target: i32,
        /// Fewest cards (exact mode).
        min: i32,
        /// Most cards; 0 is the mode where no chosen card may be superfluous.
        max: i32,
        /// The forced cards' sum values.
        must: Vec<u32>,
        /// The candidates' sum values.
        params: Vec<u32>,
    },
    /// `Zones`: `count` of the `available` zones.
    Zones {
        /// How many.
        count: usize,
        /// The free zones.
        available: Vec<ZoneChoice>,
    },
    /// `Position`: one bit of `positions`.
    Position {
        /// The allowed positions.
        positions: u32,
    },
    /// `Counters`: how many to take from each holder, `total` altogether.
    Counters {
        /// The most each holder can give.
        holders: Vec<u16>,
        /// The total to remove.
        total: u32,
    },
    /// `Order` (a permutation of `n`) or `KeepOrder`.
    Order {
        /// Number of cards.
        n: usize,
    },
    /// `Mask`: `count` bits, all inside `available`.
    Mask {
        /// How many bits.
        count: u32,
        /// The bits that can be chosen.
        available: u64,
        /// The mask is 32 bits wide (attributes) instead of 64 (races).
        narrow: bool,
    },
    /// `Code`.
    Code,
    /// `Hand`.
    Hand,
}

/// A player's answer to a [`Request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    /// Idle: Normal Summon the `n`th card of the summon list.
    Summon(usize),
    /// Idle: Special Summon the `n`th card.
    SpecialSummon(usize),
    /// Idle: change the position of the `n`th card.
    Reposition(usize),
    /// Idle: Set the `n`th monster.
    MonsterSet(usize),
    /// Idle: Set the `n`th Spell or Trap.
    SpellSet(usize),
    /// Idle or battle: activate the `n`th effect.
    Activate(usize),
    /// Idle: go to the Battle Phase.
    ToBattle,
    /// Battle: attack with the `n`th monster.
    Attack(usize),
    /// Battle: go to Main Phase 2.
    ToMain2,
    /// End the turn.
    ToEnd,
    /// Shuffle the hand.
    Shuffle,
    /// Chain, option or number declaration: the `n`th choice.
    Index(usize),
    /// Chain: do not chain anything.
    Pass,
    /// Yes (`true`) or no.
    Bool(bool),
    /// Card selection: indices into the request's card list.
    Cards(Vec<usize>),
    /// Card selection: cancel.
    Cancel,
    /// Unselect: `n` over `selectable` followed by `selected`.
    Pick(usize),
    /// Unselect: done (or cancel when only cancelable).
    Finish,
    /// Zone selection.
    Zones(Vec<ZoneChoice>),
    /// Position selection (a single position bit).
    Position(u32),
    /// Counter removal: how many from each holder.
    Counters(Vec<u16>),
    /// Sort: the new order as indices.
    Order(Vec<usize>),
    /// Sort: keep the order.
    KeepOrder,
    /// Race or attribute declaration.
    Mask(u64),
    /// Card declaration.
    Code(u32),
    /// Rock-Paper-Scissors hand.
    Hand(RpsHand),
}

/// An answer that does not fit its request.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidResponse {
    /// There is no request to answer.
    #[error("there is no pending request")]
    NoRequest,
    /// The answer is of another kind than the request.
    #[error("a {response} response does not answer this request")]
    WrongKind {
        /// The answer's kind.
        response: &'static str,
    },
    /// The answer breaks a rule of the request.
    #[error("{0}")]
    Illegal(String),
}

fn illegal<T>(why: impl Into<String>) -> Result<T, InvalidResponse> {
    Err(InvalidResponse::Illegal(why.into()))
}

/// What a [`Duel::next`] call produced.
#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    /// A player must answer. `events` happened since the previous prompt.
    Prompt {
        /// The events before the prompt.
        events: Vec<Message>,
        /// The question.
        request: Request,
    },
    /// The duel is over.
    Finished {
        /// The events before the end.
        events: Vec<Message>,
    },
}

/// The engine produced output the typed interface cannot represent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    /// The duel reached a rule the engine does not model; the duel is stopped.
    #[error("unsupported: {0}")]
    Unsupported(#[from] crate::api::DuelError),
    /// A framing or decoding problem.
    #[error("protocol error: {0}")]
    Protocol(String),
}

/// Whether `card` can be declared under the opcode `filter` of a [`Request::DeclareCard`]-style prompt (`Shape::Code`;
/// the filter is in `Request::message`). A host uses it to list the legal codes.
#[must_use]
pub fn is_declarable(card: &crate::api::CardData, filter: &[u64]) -> bool {
    crate::processor::is_declarable_card(card, filter)
}

impl Request {
    /// The request a prompt message carries; `None` for any other message.
    #[must_use]
    pub fn from_message(m: &Message) -> Option<Self> {
        let (player, shape) = shape_of(m)?;
        Some(Self {
            player,
            shape,
            message: m.clone(),
        })
    }

    /// Checks `response` against this request and returns the bytes the processor parses.
    ///
    /// # Errors
    /// [`InvalidResponse::WrongKind`] if the response is for another kind of request, [`InvalidResponse::Illegal`] if it
    /// breaks the request's lists or limits.
    pub fn encode(&self, response: &Response) -> Result<Vec<u8>, InvalidResponse> {
        encode(&self.shape, response)
    }
}

fn shape_of(m: &Message) -> Option<(u8, Shape)> {
    use Message as M;
    Some(match m {
        M::SelectIdleCmd {
            player,
            summonable,
            spsummonable,
            repositionable,
            msetable,
            ssetable,
            activatable,
            to_bp,
            to_ep,
            shuffle,
        } => (
            *player,
            Shape::Idle {
                counts: [
                    summonable.len(),
                    spsummonable.len(),
                    repositionable.len(),
                    msetable.len(),
                    ssetable.len(),
                    activatable.len(),
                ],
                to_battle: *to_bp != 0,
                to_end: *to_ep != 0,
                shuffle: *shuffle != 0,
            },
        ),
        M::SelectBattleCmd {
            player,
            activatable,
            attackable,
            to_m2,
            to_ep,
        } => (
            *player,
            Shape::Battle {
                activate: activatable.len(),
                attack: attackable.len(),
                to_main2: *to_m2 != 0,
                to_end: *to_ep != 0,
            },
        ),
        M::SelectChain {
            player,
            forced,
            chains,
            ..
        } => (
            *player,
            Shape::Chain {
                options: chains.len(),
                forced: *forced != 0,
            },
        ),
        M::SelectYesNo { player, .. } | M::SelectEffectYn { player, .. } => (*player, Shape::YesNo),
        M::SelectOption { player, options } => (*player, Shape::Choice { n: options.0.len() }),
        M::SelectCard {
            player,
            cancelable,
            min,
            max,
            cards,
        } => (
            *player,
            Shape::Cards {
                n: cards.len(),
                min: *min,
                max: *max,
                cancelable: *cancelable != 0,
                worth: Vec::new(),
            },
        ),
        M::SelectTribute {
            player,
            cancelable,
            min,
            max,
            cards,
        } => (
            *player,
            Shape::Cards {
                n: cards.len(),
                min: *min,
                max: *max,
                cancelable: *cancelable != 0,
                worth: cards.iter().map(|c| u32::from(c.release_param)).collect(),
            },
        ),
        M::SelectUnselectCard {
            player,
            finishable,
            cancelable,
            cards,
            unselect,
            ..
        } => (
            *player,
            Shape::Unselect {
                selectable: cards.len(),
                selected: unselect.len(),
                finishable: *finishable != 0,
                cancelable: *cancelable != 0,
            },
        ),
        M::SelectSum {
            player,
            exact,
            target,
            min,
            max,
            must,
            cards,
        } => {
            // the message carries `exact = (max == 0)` and `max = max(max, min)`
            let max = if *exact != 0 { 0 } else { *max as i32 };
            (
                *player,
                Shape::Sum {
                    target: *target as i32,
                    min: *min as i32,
                    max,
                    must: must.iter().map(|c| c.param).collect(),
                    params: cards.iter().map(|c| c.param).collect(),
                },
            )
        }
        M::SelectPlace {
            player,
            count,
            flag,
        }
        | M::SelectDisfield {
            player,
            count,
            flag,
        } => (
            *player,
            Shape::Zones {
                count: usize::from(*count),
                available: free_zones(*player, *flag),
            },
        ),
        M::SelectPosition {
            player, positions, ..
        } => (
            *player,
            Shape::Position {
                positions: u32::from(*positions),
            },
        ),
        M::SelectCounter {
            player,
            count,
            cards,
            ..
        } => (
            *player,
            Shape::Counters {
                holders: cards.iter().map(|c| c.counters).collect(),
                total: u32::from(*count),
            },
        ),
        M::SortCard { player, cards } | M::SortChain { player, cards } => {
            (*player, Shape::Order { n: cards.len() })
        }
        M::AnnounceRace {
            player,
            count,
            available,
        } => (
            *player,
            Shape::Mask {
                count: u32::from(*count),
                available: *available,
                narrow: false,
            },
        ),
        M::AnnounceAttrib {
            player,
            count,
            available,
        } => (
            *player,
            Shape::Mask {
                count: u32::from(*count),
                available: u64::from(*available),
                narrow: true,
            },
        ),
        M::AnnounceCard { player, .. } => (*player, Shape::Code),
        M::AnnounceNumber { player, options } => (*player, Shape::Choice { n: options.0.len() }),
        M::RockPaperScissors { player } => (*player, Shape::Hand),
        _ => return None,
    })
}

/// The zones a place prompt offers: the clear bits of `flag` (own Monster Zones 0-6, own Spell Zones 8-15, then the
/// opponent's at +16).
fn free_zones(player: u8, flag: u32) -> Vec<ZoneChoice> {
    let mut v = Vec::new();
    for (shift, controller) in [(0u32, player), (16, 1 - player.min(1))] {
        for seq in 0..7u8 {
            if flag & (1 << (u32::from(seq) + shift)) == 0 {
                v.push(ZoneChoice {
                    controller,
                    zone: ZoneKind::Monster(seq),
                });
            }
        }
        for seq in 0..8u8 {
            if flag & (1 << (u32::from(seq) + 8 + shift)) == 0 {
                v.push(ZoneChoice {
                    controller,
                    zone: ZoneKind::Spell(seq),
                });
            }
        }
    }
    v
}

fn encode(shape: &Shape, response: &Response) -> Result<Vec<u8>, InvalidResponse> {
    let i32le = |v: i32| v.to_le_bytes().to_vec();
    let command = |cmd: u32, index: usize| -> Result<Vec<u8>, InvalidResponse> {
        let index = u32::try_from(index)
            .ok()
            .filter(|i| *i <= 0xffff)
            .ok_or_else(|| InvalidResponse::Illegal("index out of range".into()))?;
        Ok(((index << 16) | cmd).to_le_bytes().to_vec())
    };
    let in_list = |index: usize, len: usize, what: &str| {
        if index < len {
            Ok(())
        } else {
            illegal(format!("{what} index {index} is out of range (0..{len})"))
        }
    };
    let wrong = || {
        Err(InvalidResponse::WrongKind {
            response: response.kind(),
        })
    };
    match (shape, response) {
        (Shape::Idle { counts, .. }, Response::Summon(i)) => {
            in_list(*i, counts[0], "summon").and_then(|()| command(0, *i))
        }
        (Shape::Idle { counts, .. }, Response::SpecialSummon(i)) => {
            in_list(*i, counts[1], "special summon").and_then(|()| command(1, *i))
        }
        (Shape::Idle { counts, .. }, Response::Reposition(i)) => {
            in_list(*i, counts[2], "reposition").and_then(|()| command(2, *i))
        }
        (Shape::Idle { counts, .. }, Response::MonsterSet(i)) => {
            in_list(*i, counts[3], "monster set").and_then(|()| command(3, *i))
        }
        (Shape::Idle { counts, .. }, Response::SpellSet(i)) => {
            in_list(*i, counts[4], "spell set").and_then(|()| command(4, *i))
        }
        (Shape::Idle { counts, .. }, Response::Activate(i)) => {
            in_list(*i, counts[5], "activation").and_then(|()| command(5, *i))
        }
        (Shape::Idle { to_battle, .. }, Response::ToBattle) => {
            if *to_battle {
                command(6, 0)
            } else {
                illegal("the Battle Phase cannot be entered")
            }
        }
        (Shape::Idle { to_end, .. }, Response::ToEnd) => {
            if *to_end {
                command(7, 0)
            } else {
                illegal("the turn cannot be ended")
            }
        }
        (Shape::Idle { shuffle, .. }, Response::Shuffle) => {
            if *shuffle {
                command(8, 0)
            } else {
                illegal("the hand cannot be shuffled")
            }
        }
        (Shape::Battle { activate, .. }, Response::Activate(i)) => {
            in_list(*i, *activate, "activation").and_then(|()| command(0, *i))
        }
        (Shape::Battle { attack, .. }, Response::Attack(i)) => {
            in_list(*i, *attack, "attacker").and_then(|()| command(1, *i))
        }
        (Shape::Battle { to_main2, .. }, Response::ToMain2) => {
            if *to_main2 {
                command(2, 0)
            } else {
                illegal("Main Phase 2 cannot be entered")
            }
        }
        (Shape::Battle { to_end, .. }, Response::ToEnd) => {
            if *to_end {
                command(3, 0)
            } else {
                illegal("the turn cannot be ended")
            }
        }
        (Shape::Chain { options, .. }, Response::Index(i)) => {
            in_list(*i, *options, "chain option").map(|()| i32le(*i as i32))
        }
        (Shape::Chain { forced, .. }, Response::Pass) => {
            if *forced {
                illegal("this chain window is forced")
            } else {
                Ok(i32le(-1))
            }
        }
        (Shape::YesNo, Response::Bool(b)) => Ok(i32le(i32::from(*b))),
        (Shape::Choice { n }, Response::Index(i)) => {
            in_list(*i, *n, "choice").map(|()| i32le(*i as i32))
        }
        (
            Shape::Cards {
                n, min, max, worth, ..
            },
            Response::Cards(sel),
        ) => {
            distinct(sel, *n, "card")?;
            if worth.is_empty() {
                let count = sel.len() as u64;
                if count < u64::from(*min) || count > u64::from(*max) {
                    return illegal(format!(
                        "{count} cards selected, between {min} and {max} required"
                    ));
                }
            } else {
                let value: u32 = sel.iter().map(|&i| worth[i]).sum();
                if sel.len() as u64 > u64::from(*max) || value < *min {
                    return illegal(format!("{} cards worth {value} selected: at most {max} cards worth at least {min} required", sel.len()));
                }
            }
            Ok(card_indices(sel))
        }
        (
            Shape::Sum {
                target,
                min,
                max,
                must,
                params,
            },
            Response::Cards(sel),
        ) => {
            distinct(sel, params.len(), "card")?;
            let all: Vec<u32> = must
                .iter()
                .copied()
                .chain(sel.iter().map(|&i| params[i]))
                .collect();
            if !crate::processor::sum_selection_ok(&all, sel.len(), *target, *min, *max) {
                return illegal(format!("the selected cards do not make {target}"));
            }
            Ok(card_indices(sel))
        }
        (
            Shape::Cards {
                cancelable, min, ..
            },
            Response::Cancel,
        ) => {
            if *cancelable || *min == 0 {
                Ok(i32le(-1))
            } else {
                illegal("this selection cannot be canceled")
            }
        }
        (
            Shape::Unselect {
                selectable,
                selected,
                ..
            },
            Response::Pick(i),
        ) => {
            in_list(*i, selectable + selected, "card")?;
            let mut v = i32le(1);
            v.extend_from_slice(&i32le(*i as i32));
            Ok(v)
        }
        (
            Shape::Unselect {
                finishable,
                cancelable,
                ..
            },
            Response::Finish,
        ) => {
            if *finishable || *cancelable {
                Ok(i32le(-1))
            } else {
                illegal("the selection cannot be finished yet")
            }
        }
        (Shape::Zones { count, available }, Response::Zones(zones)) => {
            if zones.len() != *count {
                return illegal(format!("{} zones chosen, {count} required", zones.len()));
            }
            let mut bytes = Vec::with_capacity(zones.len() * 3);
            for (n, z) in zones.iter().enumerate() {
                if !available.contains(z) || zones[..n].contains(z) {
                    return illegal(format!("zone {z:?} is not available"));
                }
                let (loc, seq) = match z.zone {
                    ZoneKind::Monster(s) => (0x04u8, s),
                    ZoneKind::Spell(s) => (0x08u8, s),
                };
                bytes.extend_from_slice(&[z.controller, loc, seq]);
            }
            Ok(bytes)
        }
        (Shape::Position { positions }, Response::Position(p)) => {
            if p.count_ones() == 1 && positions & p != 0 {
                Ok(p.to_le_bytes().to_vec())
            } else {
                illegal(format!("position {p:#x} is not allowed"))
            }
        }
        (Shape::Counters { holders, total }, Response::Counters(per)) => {
            if per.len() != holders.len() {
                return illegal(format!(
                    "{} counts for {} holders",
                    per.len(),
                    holders.len()
                ));
            }
            if per.iter().zip(holders).any(|(n, h)| n > h) {
                return illegal("more counters than a holder has");
            }
            let sum: u32 = per.iter().map(|n| u32::from(*n)).sum();
            if sum != *total {
                return illegal(format!("{sum} counters removed, {total} required"));
            }
            Ok(per.iter().flat_map(|n| n.to_le_bytes()).collect())
        }
        (Shape::Order { n }, Response::Order(order)) => {
            if order.len() != *n || *n > 127 {
                return illegal("the order must list every card once");
            }
            distinct(order, *n, "card")?;
            Ok(order.iter().map(|&i| i as u8).collect())
        }
        (Shape::Order { .. }, Response::KeepOrder) => Ok(vec![0xff]),
        (
            Shape::Mask {
                count,
                available,
                narrow,
            },
            Response::Mask(m),
        ) => {
            if m & !available != 0 {
                return illegal("a declared value is not available");
            }
            if m.count_ones() != *count {
                return illegal(format!(
                    "{} values declared, {count} required",
                    m.count_ones()
                ));
            }
            Ok(if *narrow {
                (*m as u32).to_le_bytes().to_vec()
            } else {
                m.to_le_bytes().to_vec()
            })
        }
        (Shape::Code, Response::Code(code)) => Ok(code.to_le_bytes().to_vec()),
        (Shape::Hand, Response::Hand(h)) => Ok(i32le(*h as i32)),
        _ => wrong(),
    }
}

/// `[i32 type = 2][u32 count][u8 index...]` (type 1 with `u16` indices past 255 candidates).
fn card_indices(sel: &[usize]) -> Vec<u8> {
    let wide = sel.iter().any(|&i| i > 255);
    let mut v = (if wide { 1i32 } else { 2 }).to_le_bytes().to_vec();
    v.extend_from_slice(&(sel.len() as u32).to_le_bytes());
    for &i in sel {
        if wide {
            v.extend_from_slice(&(i as u16).to_le_bytes());
        } else {
            v.push(i as u8);
        }
    }
    v
}

fn distinct(sel: &[usize], len: usize, what: &str) -> Result<(), InvalidResponse> {
    for (n, &i) in sel.iter().enumerate() {
        if i >= len {
            return illegal(format!("{what} index {i} is out of range (0..{len})"));
        }
        if sel[..n].contains(&i) {
            return illegal(format!("{what} {i} is selected twice"));
        }
    }
    Ok(())
}

impl Response {
    /// A short name of the variant, for error messages.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Summon(_) => "Summon",
            Self::SpecialSummon(_) => "SpecialSummon",
            Self::Reposition(_) => "Reposition",
            Self::MonsterSet(_) => "MonsterSet",
            Self::SpellSet(_) => "SpellSet",
            Self::Activate(_) => "Activate",
            Self::ToBattle => "ToBattle",
            Self::Attack(_) => "Attack",
            Self::ToMain2 => "ToMain2",
            Self::ToEnd => "ToEnd",
            Self::Shuffle => "Shuffle",
            Self::Index(_) => "Index",
            Self::Pass => "Pass",
            Self::Bool(_) => "Bool",
            Self::Cards(_) => "Cards",
            Self::Cancel => "Cancel",
            Self::Pick(_) => "Pick",
            Self::Finish => "Finish",
            Self::Zones(_) => "Zones",
            Self::Position(_) => "Position",
            Self::Counters(_) => "Counters",
            Self::Order(_) => "Order",
            Self::KeepOrder => "KeepOrder",
            Self::Mask(_) => "Mask",
            Self::Code(_) => "Code",
            Self::Hand(_) => "Hand",
        }
    }
}

impl Duel {
    /// Runs the duel until a player must answer or the duel ends, returning the events and the question. While that
    /// question is unanswered, calling this again returns it again, with no events, and does not run the duel.
    ///
    /// # Errors
    /// [`EngineError::Protocol`] if the processor's output cannot be represented.
    pub fn next(&mut self) -> Result<Progress, EngineError> {
        if let (None, Some(request)) = (&self.error, &self.pending_request) {
            return Ok(Progress::Prompt {
                events: Vec::new(),
                request: request.clone(),
            });
        }
        let mut events = Vec::new();
        loop {
            match self.advance_inner().map_err(EngineError::Unsupported)? {
                crate::api::Step::Messages(m) => events.extend(m),
                crate::api::Step::Finished => return Ok(Progress::Finished { events }),
                crate::api::Step::Awaiting(_) => {
                    // After a `Retry` the processor asks the same question again without repeating the prompt message.
                    let request = match events.iter().rposition(|m| Request::from_message(m).is_some()) {
                        Some(at) => {
                            let request = Request::from_message(&events[at]).ok_or_else(|| EngineError::Protocol("unreachable".into()))?;
                            events.truncate(at);
                            request
                        }
                        None if matches!(events.last(), Some(Message::Retry)) && self.last_request.is_some() => self.last_request.clone().expect("checked"),
                        None => return Err(EngineError::Protocol(format!("a prompt was reported without a prompt message; the last event is {:?}", events.last()))),
                    };
                    self.last_request = Some(request.clone());
                    self.pending_request = Some(request.clone());
                    return Ok(Progress::Prompt { events, request });
                }
            }
        }
    }

    /// The request [`next`](Self::next) returned and that is not answered yet.
    #[must_use]
    pub fn pending_request(&self) -> Option<&Request> {
        self.pending_request.as_ref()
    }

    /// Answers the pending request.
    ///
    /// # Errors
    /// [`InvalidResponse`] if there is no pending request or the answer does not fit it (the request stays pending).
    pub fn answer(&mut self, response: &Response) -> Result<(), InvalidResponse> {
        let bytes = self
            .pending_request
            .as_ref()
            .ok_or(InvalidResponse::NoRequest)?
            .encode(response)?;
        self.push_response(&bytes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_commands_encode_like_the_processor_parses_them() {
        let s = Shape::Idle {
            counts: [3, 0, 0, 0, 0, 0],
            to_battle: true,
            to_end: false,
            shuffle: false,
        };
        assert_eq!(
            encode(&s, &Response::Summon(2)).unwrap(),
            (2u32 << 16).to_le_bytes()
        );
        assert_eq!(encode(&s, &Response::ToBattle).unwrap(), 6u32.to_le_bytes());
        assert!(encode(&s, &Response::Summon(3)).is_err(), "out of range");
        assert!(encode(&s, &Response::ToEnd).is_err(), "not offered");
        assert!(matches!(
            encode(&s, &Response::Bool(true)),
            Err(InvalidResponse::WrongKind { .. })
        ));
    }

    #[test]
    fn card_selection_is_validated_and_encoded_with_one_byte_indices() {
        let s = Shape::Cards {
            n: 4,
            min: 1,
            max: 2,
            cancelable: false,
            worth: vec![],
        };
        assert_eq!(
            encode(&s, &Response::Cards(vec![0, 3])).unwrap(),
            [2, 0, 0, 0, 2, 0, 0, 0, 0, 3]
        );
        assert!(encode(&s, &Response::Cards(vec![])).is_err(), "below min");
        assert!(
            encode(&s, &Response::Cards(vec![0, 1, 2])).is_err(),
            "above max"
        );
        assert!(
            encode(&s, &Response::Cards(vec![1, 1])).is_err(),
            "duplicate"
        );
        assert!(
            encode(&s, &Response::Cards(vec![4])).is_err(),
            "out of range"
        );
        assert!(encode(&s, &Response::Cancel).is_err(), "not cancelable");
    }

    #[test]
    fn tributes_are_counted_by_worth() {
        let s = Shape::Cards {
            n: 3,
            min: 2,
            max: 2,
            cancelable: false,
            worth: vec![1, 2, 1],
        };
        assert!(
            encode(&s, &Response::Cards(vec![1])).is_ok(),
            "one double tribute"
        );
        assert!(
            encode(&s, &Response::Cards(vec![0])).is_err(),
            "worth too little"
        );
    }

    #[test]
    fn place_prompts_list_free_zones_with_absolute_players() {
        // player 1 asks; own Monster Zones 0 and 1 and all own Spell Zones taken, the opponent's all taken but Monster Zone 3
        let flag = 0b11 | (0xff << 8) | (!(1u32 << (16 + 3)) & 0xffff_0000);
        let zones = free_zones(1, flag);
        assert!(zones.contains(&ZoneChoice {
            controller: 1,
            zone: ZoneKind::Monster(2)
        }));
        assert!(!zones.contains(&ZoneChoice {
            controller: 1,
            zone: ZoneKind::Monster(0)
        }));
        assert!(zones.contains(&ZoneChoice {
            controller: 0,
            zone: ZoneKind::Monster(3)
        }));
        let s = Shape::Zones {
            count: 1,
            available: zones,
        };
        let z = ZoneChoice {
            controller: 0,
            zone: ZoneKind::Monster(3),
        };
        assert_eq!(encode(&s, &Response::Zones(vec![z])).unwrap(), [0, 4, 3]);
        assert!(encode(
            &s,
            &Response::Zones(vec![ZoneChoice {
                controller: 1,
                zone: ZoneKind::Monster(0)
            }])
        )
        .is_err());
    }

    #[test]
    fn declarations_and_counters_are_checked() {
        let s = Shape::Mask {
            count: 1,
            available: 0b101,
            narrow: true,
        };
        assert_eq!(
            encode(&s, &Response::Mask(0b100)).unwrap(),
            4u32.to_le_bytes()
        );
        assert!(encode(&s, &Response::Mask(0b010)).is_err());
        assert!(encode(&s, &Response::Mask(0b101)).is_err());
        let s = Shape::Counters {
            holders: vec![2, 5],
            total: 3,
        };
        assert_eq!(
            encode(&s, &Response::Counters(vec![1, 2])).unwrap(),
            [1, 0, 2, 0]
        );
        assert!(
            encode(&s, &Response::Counters(vec![3, 0])).is_err(),
            "more than the holder has"
        );
        assert!(
            encode(&s, &Response::Counters(vec![1, 1])).is_err(),
            "wrong total"
        );
    }

    #[test]
    fn answering_without_a_request_is_an_error_not_a_panic() {
        struct NoHost;
        impl crate::api::Host for NoHost {
            fn card_data(&mut self, _: u32) -> Option<crate::api::CardData> {
                None
            }
            fn load_script(&mut self, _: &str) -> Option<std::borrow::Cow<'_, [u8]>> {
                None
            }
        }
        let mut d = Duel::builder(NoHost).seed([1, 2, 3, 4]).build().unwrap();
        assert_eq!(d.answer(&Response::Pass), Err(InvalidResponse::NoRequest));
    }

    /// A duel stopped at an optional chain prompt: player 0 has a Set Trap that can be activated at any time.
    fn duel_at_a_chain_prompt() -> (Duel, Request) {
        use crate::api::{CardData, Host, NewCard};
        use crate::types::{Location, Player, Position};
        struct OneTrap;
        impl Host for OneTrap {
            fn card_data(&mut self, code: u32) -> Option<CardData> {
                Some(CardData {
                    code,
                    card_type: if code == 2 { 0x4 } else { 0x11 },
                    ..CardData::default()
                })
            }
            fn load_script(&mut self, name: &str) -> Option<std::borrow::Cow<'_, [u8]>> {
                (name == "c2.lua").then_some(std::borrow::Cow::Borrowed(
                    b"function c2.initial_effect(c)
                        local e = Effect.CreateEffect(c)
                        e:SetType(0x10)
                        e:SetCode(1002)
                        c:RegisterEffect(e)
                    end",
                ))
            }
        }
        let card = |player, code, location| NewCard {
            team: player,
            duelist: 0,
            controller: player,
            code,
            location,
            sequence: 0,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut b =
            Duel::builder(OneTrap)
                .seed([1, 2, 3, 4])
                .card(card(Player::One, 2, Location::SZONE));
        for player in [Player::One, Player::Two] {
            for _ in 0..10 {
                b = b.card(card(player, 1, Location::DECK));
            }
        }
        let mut d = b.build().unwrap();
        d.start();
        let Progress::Prompt { request, .. } = d.next().unwrap() else {
            panic!("the duel ended")
        };
        let Shape::Chain { .. } = request.shape else {
            panic!("not a chain prompt: {request:?}")
        };
        (d, request)
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn next_repeats_an_unanswered_request_without_running_the_duel() {
        let (mut d, request) = duel_at_a_chain_prompt();
        for _ in 0..2 {
            let again = d.next().unwrap();
            assert_eq!(
                again,
                Progress::Prompt {
                    events: vec![],
                    request: request.clone()
                }
            );
        }
        d.answer(&Response::Pass).unwrap();
        let Progress::Prompt {
            request: after_pass,
            ..
        } = d.next().unwrap()
        else {
            panic!("the duel ended")
        };
        assert_ne!(after_pass, request, "an answered duel goes on");
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn next_goes_on_after_a_raw_response_or_a_raw_process() {
        let (mut d, request) = duel_at_a_chain_prompt();
        // an index out of range: the processor refuses it and asks again
        d.respond(&9i32.to_le_bytes());
        assert_eq!(d.pending_request(), None);
        assert_eq!(
            d.next().unwrap(),
            Progress::Prompt {
                events: vec![Message::Retry],
                request: request.clone()
            }
        );
        d.respond(&(-1i32).to_le_bytes());
        let Progress::Prompt { request: raw, .. } = d.next().unwrap() else {
            panic!("the duel ended")
        };
        assert_ne!(raw, request);

        let (mut d, _) = duel_at_a_chain_prompt();
        d.process();
        assert_eq!(d.pending_request(), None, "the duel has left that prompt");
    }
}
