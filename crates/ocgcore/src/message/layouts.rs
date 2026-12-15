//! Wire layouts shared by the typed messages: the C++ `duel_message::write` encodings of
//! `loc_info`, of card lists and of the compound records the select prompts carry.
//!
//! Every type reads and writes exactly the bytes upstream writes with `message->write<T>(...)`.

use super::DecodeError;
use crate::types::Player;
use crate::wire::{Reader, Writer};

/// A value with a fixed wire layout.
pub trait Wire: Sized {
    /// Reads one value.
    ///
    /// # Errors
    /// [`DecodeError`] when the bytes are short or hold an impossible value.
    fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError>;
    /// Appends the value.
    fn write(&self, w: &mut Writer);
}

macro_rules! wire_prim {
    ($($t:ident),*) => {$(
        impl Wire for $t {
            fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
                Ok(r.$t()?)
            }
            fn write(&self, w: &mut Writer) {
                w.$t(*self);
            }
        }
    )*};
}
wire_prim!(u8, u16, u32, u64);

impl Wire for Player {
    fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let b = r.u8()?;
        Self::from_id(b).ok_or(DecodeError::BadPlayer(b))
    }
    fn write(&self, w: &mut Writer) {
        w.u8(self.id());
    }
}

/// Rejects a count that cannot fit in the bytes left (every element takes at least a byte), so a
/// corrupt count never triggers a huge allocation.
fn bounded(n: usize, r: &Reader<'_>) -> Result<usize, DecodeError> {
    if n > r.rest().len() {
        Err(DecodeError::Truncated)
    } else {
        Ok(n)
    }
}

/// A list prefixed with a `u32` count (`message->write<uint32_t>(size)` then the elements).
impl<T: Wire> Wire for Vec<T> {
    fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let n = bounded(r.u32()? as usize, r)?;
        (0..n).map(|_| T::read(r)).collect()
    }
    fn write(&self, w: &mut Writer) {
        w.u32(u32::try_from(self.len()).expect("list fits u32"));
        self.iter().for_each(|e| e.write(w));
    }
}

/// A list prefixed with a `u8` count (the option lists and coin/dice results).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List8<T>(pub Vec<T>);

impl<T: Wire> Wire for List8<T> {
    fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let n = bounded(usize::from(r.u8()?), r)?;
        Ok(Self((0..n).map(|_| T::read(r)).collect::<Result<_, _>>()?))
    }
    fn write(&self, w: &mut Writer) {
        w.u8(u8::try_from(self.0.len()).expect("list fits u8"));
        self.0.iter().for_each(|e| e.write(w));
    }
}

macro_rules! wire_struct {
    ($($(#[$m:meta])* $name:ident { $($f:ident : $t:ty),* $(,)? })*) => {$(
        $(#[$m])*
        #[allow(missing_docs)]
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $name { $(pub $f: $t),* }
        impl Wire for $name {
            fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
                Ok(Self { $($f: <$t as Wire>::read(r)?),* })
            }
            fn write(&self, w: &mut Writer) {
                $(self.$f.write(w);)*
            }
        }
    )*};
}

wire_struct! {
    /// Upstream `loc_info`: controller, location, sequence, position.
    Loc { controller: u8, location: u8, sequence: u32, position: u32 }
    /// A card code with its `loc_info` (select lists).
    CardLoc { code: u32, loc: Loc }
    /// A card code and place with a 32-bit sequence (idle lists, confirmations).
    CardPlace { code: u32, controller: u8, location: u8, sequence: u32 }
    /// A card code and place with an 8-bit sequence (repositionable cards).
    CardSlot8 { code: u32, controller: u8, location: u8, sequence: u8 }
    /// A card code and position (draws, hands).
    CodePos { code: u32, position: u32 }
    /// An activatable effect in the idle and battle prompts.
    CmdChain { code: u32, controller: u8, location: u8, sequence: u32, description: u64, mode: u8 }
    /// An activatable effect in `MSG_SELECT_CHAIN`.
    ChainChoice { code: u32, loc: Loc, description: u64, mode: u8 }
    /// A card that can attack.
    Attackable { code: u32, controller: u8, location: u8, sequence: u8, direct: u8 }
    /// A tribute candidate.
    TributeCard { code: u32, controller: u8, location: u8, sequence: u32, release_param: u8 }
    /// An entry of `MSG_SORT_CARD` / `MSG_SORT_CHAIN` (a 32-bit location).
    SortEntry { code: u32, controller: u8, location: u32, sequence: u32 }
    /// A counter holder in `MSG_SELECT_COUNTER`.
    CounterCard { code: u32, controller: u8, location: u8, sequence: u8, counters: u16 }
    /// A candidate of `MSG_SELECT_SUM`.
    SumCard { code: u32, loc: Loc, param: u32 }
    /// A chain link in `MSG_RELOAD_FIELD`.
    ReloadChain { code: u32, loc: Loc, controller: u8, location: u8, sequence: u32, description: u64 }
    /// One side of `MSG_BATTLE`: the card, its attack and defense, and whether it is destroyed.
    BattleSide { loc: Loc, attack: u32, defense: u32, destroyed: u8 }
}

/// The moves of `MSG_SHUFFLE_SET_CARD`: a `u8` count, the old places, then the new ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetMoves {
    /// Places before the shuffle.
    pub from: Vec<Loc>,
    /// Places after the shuffle (same length).
    pub to: Vec<Loc>,
}

impl Wire for SetMoves {
    fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let n = usize::from(r.u8()?);
        bounded(n * 20, r)?;
        let from = (0..n).map(|_| Loc::read(r)).collect::<Result<_, _>>()?;
        let to = (0..n).map(|_| Loc::read(r)).collect::<Result<_, _>>()?;
        Ok(Self { from, to })
    }
    fn write(&self, w: &mut Writer) {
        w.u8(u8::try_from(self.from.len()).expect("fits u8"));
        self.from.iter().chain(&self.to).for_each(|l| l.write(w));
    }
}

/// The body of `MSG_TAG_SWAP` after the player: the zone sizes, the top-of-deck code and the
/// hand and extra deck contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagLists {
    /// Main deck size.
    pub main: u32,
    /// Face-up Pendulum cards in the Extra Deck.
    pub extra_p: u32,
    /// Code of the revealed deck top (0 when the deck is not reversed).
    pub top: u32,
    /// The hand.
    pub hand: Vec<CodePos>,
    /// The Extra Deck.
    pub extra: Vec<CodePos>,
}

impl Wire for TagLists {
    fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let main = r.u32()?;
        let extra_n = r.u32()? as usize;
        let extra_p = r.u32()?;
        let hand_n = r.u32()? as usize;
        let top = r.u32()?;
        bounded(hand_n.saturating_add(extra_n).saturating_mul(8), r)?;
        let hand = (0..hand_n)
            .map(|_| CodePos::read(r))
            .collect::<Result<_, _>>()?;
        let extra = (0..extra_n)
            .map(|_| CodePos::read(r))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            main,
            extra_p,
            top,
            hand,
            extra,
        })
    }
    fn write(&self, w: &mut Writer) {
        let n = |v: &Vec<CodePos>| u32::try_from(v.len()).expect("fits u32");
        w.u32(self.main)
            .u32(n(&self.extra))
            .u32(self.extra_p)
            .u32(n(&self.hand))
            .u32(self.top);
        self.hand.iter().chain(&self.extra).for_each(|c| c.write(w));
    }
}

/// A text of `MSG_SHOW_HINT` / `MSG_AI_NAME`: `u16` length, the bytes, a terminating zero byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text(pub Vec<u8>);

impl Wire for Text {
    fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let n = usize::from(r.u16()?);
        let bytes = r.bytes(n)?.to_vec();
        if r.u8()? != 0 {
            return Err(DecodeError::Invalid);
        }
        Ok(Self(bytes))
    }
    fn write(&self, w: &mut Writer) {
        w.u16(u16::try_from(self.0.len()).expect("text fits u16"))
            .bytes(&self.0)
            .u8(0);
    }
}

/// One occupied or empty zone of `MSG_RELOAD_FIELD`: a presence byte, then the position and the
/// number of Xyz Materials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneSlot(pub Option<(u8, u32)>);

impl Wire for ZoneSlot {
    fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        match r.u8()? {
            0 => Ok(Self(None)),
            1 => Ok(Self(Some((r.u8()?, r.u32()?)))),
            _ => Err(DecodeError::Invalid),
        }
    }
    fn write(&self, w: &mut Writer) {
        match self.0 {
            None => {
                w.u8(0);
            }
            Some((position, overlays)) => {
                w.u8(1).u8(position).u32(overlays);
            }
        }
    }
}

/// One player's part of `MSG_RELOAD_FIELD`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReloadPlayer {
    /// Life points.
    pub lp: u32,
    /// The seven monster zones.
    pub mzone: Vec<ZoneSlot>,
    /// The eight spell and trap zones.
    pub szone: Vec<ZoneSlot>,
    /// Deck, hand, Graveyard, banished and Extra Deck sizes, then the face-up Pendulum count.
    pub counts: [u32; 6],
}

impl Wire for ReloadPlayer {
    fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let lp = r.u32()?;
        let mzone = (0..7)
            .map(|_| ZoneSlot::read(r))
            .collect::<Result<_, _>>()?;
        let szone = (0..8)
            .map(|_| ZoneSlot::read(r))
            .collect::<Result<_, _>>()?;
        let mut counts = [0; 6];
        for c in &mut counts {
            *c = r.u32()?;
        }
        Ok(Self {
            lp,
            mzone,
            szone,
            counts,
        })
    }
    fn write(&self, w: &mut Writer) {
        w.u32(self.lp);
        self.mzone
            .iter()
            .chain(&self.szone)
            .for_each(|z| z.write(w));
        self.counts.iter().for_each(|c| {
            w.u32(*c);
        });
    }
}

/// The body of `MSG_RELOAD_FIELD`: the duel options, both players, and the current chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReloadBody {
    /// Duel option flags (low 32 bits).
    pub options: u32,
    /// Player 0 then player 1.
    pub players: [ReloadPlayer; 2],
    /// The chain links.
    pub chain: Vec<ReloadChain>,
}

impl Wire for ReloadBody {
    fn read(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let options = r.u32()?;
        let players = [ReloadPlayer::read(r)?, ReloadPlayer::read(r)?];
        let chain = Vec::<ReloadChain>::read(r)?;
        Ok(Self {
            options,
            players,
            chain,
        })
    }
    fn write(&self, w: &mut Writer) {
        w.u32(self.options);
        self.players.iter().for_each(|p| p.write(w));
        self.chain.write(w);
    }
}
