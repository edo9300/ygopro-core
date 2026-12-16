//! A compact binary encoding of the typed interface, for hosts that cross a byte boundary (the WebAssembly shim).
//!
//! Integers are little-endian. A [`Response`] is a tag byte and its fields. A [`Progress`] is
//!
//! ```text
//! kind u8 (0 = prompt, 1 = finished)
//! event count u32, then per event: length u32, the message as the core frames it (id byte + payload)
//! prompt only: player u8, length u32, the prompt message
//! ```
//!
//! Events and the prompt use the engine's own message layouts, so a host that already reads those needs nothing new.
//! The limits of a prompt are not sent: they follow from its message, and the engine validates every answer.

use crate::message::Message;
use crate::protocol::{Progress, Request, Response, RpsHand, ZoneChoice, ZoneKind};

/// Why a buffer could not be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WireError {
    /// The buffer ended early.
    #[error("the buffer is shorter than its contents")]
    Truncated,
    /// The buffer has bytes left over.
    #[error("the buffer has trailing bytes")]
    Trailing,
    /// A tag or value that no variant has.
    #[error("unknown tag or value {0}")]
    Unknown(u8),
    /// A message that does not decode, or a prompt that is not a prompt.
    #[error("an embedded message is not valid")]
    BadMessage,
}

struct In<'a>(&'a [u8]);

impl<'a> In<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        if self.0.len() < n {
            return Err(WireError::Truncated);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }
    fn u8(&mut self) -> Result<u8, WireError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, WireError> {
        Ok(u16::from_le_bytes(
            self.take(2)?.try_into().expect("two bytes"),
        ))
    }
    fn u32(&mut self) -> Result<u32, WireError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }
    fn u64(&mut self) -> Result<u64, WireError> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("eight bytes"),
        ))
    }
    fn index(&mut self) -> Result<usize, WireError> {
        Ok(self.u32()? as usize)
    }
    fn list<T>(
        &mut self,
        mut one: impl FnMut(&mut Self) -> Result<T, WireError>,
    ) -> Result<Vec<T>, WireError> {
        let n = self.u16()?;
        (0..n).map(|_| one(self)).collect()
    }
    fn done(&self) -> Result<(), WireError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(WireError::Trailing)
        }
    }
}

fn put_u32(out: &mut Vec<u8>, v: usize) {
    out.extend_from_slice(&u32::try_from(v).expect("fits u32").to_le_bytes());
}

fn put_list<T>(out: &mut Vec<u8>, items: &[T], mut one: impl FnMut(&mut Vec<u8>, &T)) {
    out.extend_from_slice(&u16::try_from(items.len()).expect("fits u16").to_le_bytes());
    for item in items {
        one(out, item);
    }
}

impl Response {
    /// The compact binary form of this answer.
    #[must_use]
    pub fn to_wire(&self) -> Vec<u8> {
        let mut o = Vec::new();
        match self {
            Self::Summon(n) => {
                o.push(0);
                put_u32(&mut o, *n)
            }
            Self::SpecialSummon(n) => {
                o.push(1);
                put_u32(&mut o, *n)
            }
            Self::Reposition(n) => {
                o.push(2);
                put_u32(&mut o, *n)
            }
            Self::MonsterSet(n) => {
                o.push(3);
                put_u32(&mut o, *n)
            }
            Self::SpellSet(n) => {
                o.push(4);
                put_u32(&mut o, *n)
            }
            Self::Activate(n) => {
                o.push(5);
                put_u32(&mut o, *n)
            }
            Self::ToBattle => o.push(6),
            Self::Attack(n) => {
                o.push(7);
                put_u32(&mut o, *n)
            }
            Self::ToMain2 => o.push(8),
            Self::ToEnd => o.push(9),
            Self::Shuffle => o.push(10),
            Self::Index(n) => {
                o.push(11);
                put_u32(&mut o, *n)
            }
            Self::Pass => o.push(12),
            Self::Bool(b) => {
                o.push(13);
                o.push(u8::from(*b))
            }
            Self::Cards(v) => {
                o.push(14);
                put_list(&mut o, v, |o, n| put_u32(o, *n))
            }
            Self::Cancel => o.push(15),
            Self::Pick(n) => {
                o.push(16);
                put_u32(&mut o, *n)
            }
            Self::Finish => o.push(17),
            Self::Zones(v) => {
                o.push(18);
                put_list(&mut o, v, |o, z| {
                    let (kind, seq) = match z.zone {
                        ZoneKind::Monster(s) => (0, s),
                        ZoneKind::Spell(s) => (1, s),
                    };
                    o.extend_from_slice(&[z.controller, kind, seq]);
                });
            }
            Self::Position(p) => {
                o.push(19);
                o.extend_from_slice(&p.to_le_bytes())
            }
            Self::Counters(v) => {
                o.push(20);
                put_list(&mut o, v, |o, n| o.extend_from_slice(&n.to_le_bytes()))
            }
            Self::Order(v) => {
                o.push(21);
                put_list(&mut o, v, |o, n| put_u32(o, *n))
            }
            Self::KeepOrder => o.push(22),
            Self::Mask(m) => {
                o.push(23);
                o.extend_from_slice(&m.to_le_bytes())
            }
            Self::Code(c) => {
                o.push(24);
                o.extend_from_slice(&c.to_le_bytes())
            }
            Self::Hand(h) => {
                o.push(25);
                o.push(*h as u8)
            }
        }
        o
    }

    /// Reads an answer written by [`to_wire`](Self::to_wire).
    ///
    /// # Errors
    /// [`WireError`] for a short buffer, trailing bytes or an unknown tag.
    pub fn from_wire(bytes: &[u8]) -> Result<Self, WireError> {
        let mut r = In(bytes);
        let response = match r.u8()? {
            0 => Self::Summon(r.index()?),
            1 => Self::SpecialSummon(r.index()?),
            2 => Self::Reposition(r.index()?),
            3 => Self::MonsterSet(r.index()?),
            4 => Self::SpellSet(r.index()?),
            5 => Self::Activate(r.index()?),
            6 => Self::ToBattle,
            7 => Self::Attack(r.index()?),
            8 => Self::ToMain2,
            9 => Self::ToEnd,
            10 => Self::Shuffle,
            11 => Self::Index(r.index()?),
            12 => Self::Pass,
            13 => match r.u8()? {
                0 => Self::Bool(false),
                1 => Self::Bool(true),
                v => return Err(WireError::Unknown(v)),
            },
            14 => Self::Cards(r.list(In::index)?),
            15 => Self::Cancel,
            16 => Self::Pick(r.index()?),
            17 => Self::Finish,
            18 => Self::Zones(r.list(|r| {
                let controller = r.u8()?;
                let kind = r.u8()?;
                let seq = r.u8()?;
                let zone = match kind {
                    0 => ZoneKind::Monster(seq),
                    1 => ZoneKind::Spell(seq),
                    v => return Err(WireError::Unknown(v)),
                };
                Ok(ZoneChoice { controller, zone })
            })?),
            19 => Self::Position(r.u32()?),
            20 => Self::Counters(r.list(In::u16)?),
            21 => Self::Order(r.list(In::index)?),
            22 => Self::KeepOrder,
            23 => Self::Mask(r.u64()?),
            24 => Self::Code(r.u32()?),
            25 => Self::Hand(match r.u8()? {
                1 => RpsHand::Scissors,
                2 => RpsHand::Rock,
                3 => RpsHand::Paper,
                v => return Err(WireError::Unknown(v)),
            }),
            v => return Err(WireError::Unknown(v)),
        };
        r.done()?;
        Ok(response)
    }
}

impl Progress {
    /// The compact binary form of this step of the duel.
    #[must_use]
    pub fn to_wire(&self) -> Vec<u8> {
        let (events, prompt) = match self {
            Self::Prompt { events, request } => (events, Some(request)),
            Self::Finished { events } => (events, None),
        };
        let mut o = vec![u8::from(prompt.is_none())];
        put_u32(&mut o, events.len());
        for e in events {
            let bytes = e.encode();
            put_u32(&mut o, bytes.len());
            o.extend_from_slice(&bytes);
        }
        if let Some(request) = prompt {
            o.push(request.player);
            let bytes = request.message.encode();
            put_u32(&mut o, bytes.len());
            o.extend_from_slice(&bytes);
        }
        o
    }

    /// Reads a step written by [`to_wire`](Self::to_wire).
    ///
    /// # Errors
    /// [`WireError`] for a short buffer, trailing bytes, an unknown kind or a message that does not decode.
    pub fn from_wire(bytes: &[u8]) -> Result<Self, WireError> {
        let mut r = In(bytes);
        let kind = r.u8()?;
        let message = |r: &mut In<'_>| -> Result<Message, WireError> {
            let n = r.index()?;
            Message::decode(r.take(n)?).map_err(|_| WireError::BadMessage)
        };
        let count = r.index()?;
        let events = (0..count)
            .map(|_| message(&mut r))
            .collect::<Result<Vec<_>, _>>()?;
        let progress = match kind {
            0 => {
                let player = r.u8()?;
                let prompt = message(&mut r)?;
                let mut request = Request::from_message(&prompt).ok_or(WireError::BadMessage)?;
                request.player = player;
                Self::Prompt { events, request }
            }
            1 => Self::Finished { events },
            v => return Err(WireError::Unknown(v)),
        };
        r.done()?;
        Ok(progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_response_round_trips() {
        let all = [
            Response::Summon(3),
            Response::SpecialSummon(0),
            Response::Reposition(7),
            Response::MonsterSet(1),
            Response::SpellSet(2),
            Response::Activate(9),
            Response::ToBattle,
            Response::Attack(4),
            Response::ToMain2,
            Response::ToEnd,
            Response::Shuffle,
            Response::Index(70_000),
            Response::Pass,
            Response::Bool(true),
            Response::Bool(false),
            Response::Cards(vec![0, 2, 5]),
            Response::Cancel,
            Response::Pick(1),
            Response::Finish,
            Response::Zones(vec![
                ZoneChoice {
                    controller: 0,
                    zone: ZoneKind::Monster(2),
                },
                ZoneChoice {
                    controller: 1,
                    zone: ZoneKind::Spell(7),
                },
            ]),
            Response::Position(4),
            Response::Counters(vec![1, 0, 3]),
            Response::Order(vec![2, 0, 1]),
            Response::KeepOrder,
            Response::Mask(1 << 40),
            Response::Code(89_631_139),
            Response::Hand(RpsHand::Rock),
        ];
        for r in all {
            assert_eq!(Response::from_wire(&r.to_wire()), Ok(r.clone()), "{r:?}");
        }
    }

    #[test]
    fn damaged_responses_are_refused() {
        assert_eq!(Response::from_wire(&[]), Err(WireError::Truncated));
        assert_eq!(Response::from_wire(&[0, 1]), Err(WireError::Truncated));
        assert_eq!(Response::from_wire(&[6, 0]), Err(WireError::Trailing));
        assert_eq!(Response::from_wire(&[200]), Err(WireError::Unknown(200)));
        assert_eq!(Response::from_wire(&[13, 2]), Err(WireError::Unknown(2)));
    }

    #[test]
    fn a_prompt_round_trips() {
        let message = Message::Retry;
        let finished = Progress::Finished {
            events: vec![message.clone()],
        };
        assert_eq!(Progress::from_wire(&finished.to_wire()), Ok(finished));
        assert_eq!(
            Progress::from_wire(&[9, 0, 0, 0, 0]),
            Err(WireError::Unknown(9))
        );
    }
}
