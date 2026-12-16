//! Saving and restoring a duel by replay.
//!
//! A duel is deterministic: its state is a pure function of the seed, the flags, the player settings and the sequence of
//! calls that fed it (scripts loaded, cards created, responses given), given a host that answers the same way. So a
//! [`DuelRecord`] of those inputs is a complete save: [`Duel::restore`] builds a fresh duel and feeds the inputs back.
//! Restoring costs the time of playing the duel again (milliseconds), not memory for a copy of the interpreter; the same
//! call makes a fork for look-ahead (restore the record into a second duel).
//!
//! The record holds no card data and no card scripts: the host provides them again, and must provide the same ones.

use crate::api::{BuildError, Duel, Host, NewCard, PlayerConfig};
use crate::types::{Location, Player, Position};
use std::sync::Arc;

/// One call that changed a duel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// `Duel::load_script`.
    LoadScript {
        /// The script's name.
        name: String,
        /// Its source.
        source: Arc<[u8]>,
    },
    /// `Duel::new_card`.
    NewCard(NewCard),
    /// `Duel::start`.
    Start,
    /// `Duel::respond` (or an `answer`, which encodes to one).
    Respond(Vec<u8>),
    /// `Duel::next_random`.
    Random {
        /// Lower bound.
        lo: i32,
        /// Upper bound.
        hi: i32,
    },
}

/// Everything needed to rebuild a duel: see the [module](self) docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuelRecord {
    /// The RNG seed.
    pub seed: [u64; 4],
    /// The duel option flags.
    pub flags: u64,
    /// The two players' settings.
    pub players: [PlayerConfig; 2],
    /// The calls, in order.
    pub inputs: Vec<Input>,
}

/// Why a record could not be restored or decoded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RestoreError {
    /// The bytes are not a record.
    #[error("malformed record: {0}")]
    Malformed(&'static str),
    /// The duel could not be rebuilt.
    #[error("{0}")]
    Build(#[from] BuildError),
    /// Replaying the inputs failed (a different host, or an engine change since the record was made).
    #[error("replay failed: {0}")]
    Replay(String),
}

const MAGIC: &[u8; 4] = b"OCGR";
const VERSION: u8 = 1;

impl DuelRecord {
    /// A compact binary form of the record (little endian).
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut v = MAGIC.to_vec();
        v.push(VERSION);
        for s in self.seed {
            v.extend_from_slice(&s.to_le_bytes());
        }
        v.extend_from_slice(&self.flags.to_le_bytes());
        for p in &self.players {
            for n in [p.life_points, p.starting_draw, p.draw_per_turn] {
                v.extend_from_slice(&n.to_le_bytes());
            }
        }
        v.extend_from_slice(&(self.inputs.len() as u32).to_le_bytes());
        for input in &self.inputs {
            match input {
                Input::LoadScript { name, source } => {
                    v.push(0);
                    put_bytes(&mut v, name.as_bytes());
                    put_bytes(&mut v, source);
                }
                Input::NewCard(c) => {
                    v.push(1);
                    v.extend_from_slice(&[c.team.id(), c.duelist, c.controller.id()]);
                    v.extend_from_slice(&c.code.to_le_bytes());
                    v.push(c.location.bits());
                    v.extend_from_slice(&c.sequence.to_le_bytes());
                    v.push(c.position.bits());
                }
                Input::Start => v.push(2),
                Input::Respond(b) => {
                    v.push(3);
                    put_bytes(&mut v, b);
                }
                Input::Random { lo, hi } => {
                    v.push(4);
                    v.extend_from_slice(&lo.to_le_bytes());
                    v.extend_from_slice(&hi.to_le_bytes());
                }
            }
        }
        v
    }

    /// Reads a record written by [`encode`](Self::encode).
    ///
    /// # Errors
    /// [`RestoreError::Malformed`] if the bytes are not a record of this version.
    pub fn decode(bytes: &[u8]) -> Result<Self, RestoreError> {
        let mut r = Reader { b: bytes };
        if r.take(4)? != MAGIC || r.u8()? != VERSION {
            return Err(RestoreError::Malformed("not a duel record of this version"));
        }
        let seed = [r.u64()?, r.u64()?, r.u64()?, r.u64()?];
        let flags = r.u64()?;
        let mut players = [PlayerConfig::default(); 2];
        for p in &mut players {
            *p = PlayerConfig {
                life_points: r.u32()?,
                starting_draw: r.u32()?,
                draw_per_turn: r.u32()?,
            };
        }
        let n = r.u32()? as usize;
        let mut inputs = Vec::with_capacity(n.min(1 << 16));
        for _ in 0..n {
            inputs.push(match r.u8()? {
                0 => {
                    let name = String::from_utf8(r.bytes()?.to_vec())
                        .map_err(|_| RestoreError::Malformed("script name is not UTF-8"))?;
                    Input::LoadScript {
                        name,
                        source: Arc::from(r.bytes()?),
                    }
                }
                1 => {
                    let player = |id: u8| {
                        Player::from_id(id).ok_or(RestoreError::Malformed("player is not 0 or 1"))
                    };
                    let (team, duelist, controller) = (player(r.u8()?)?, r.u8()?, player(r.u8()?)?);
                    Input::NewCard(NewCard {
                        team,
                        duelist,
                        controller,
                        code: r.u32()?,
                        location: Location::from_bits_retain(r.u8()?),
                        sequence: r.u32()?,
                        position: Position::from_bits_retain(r.u8()?),
                    })
                }
                2 => Input::Start,
                3 => Input::Respond(r.bytes()?.to_vec()),
                4 => Input::Random {
                    lo: r.u32()? as i32,
                    hi: r.u32()? as i32,
                },
                _ => return Err(RestoreError::Malformed("unknown input")),
            });
        }
        if !r.b.is_empty() {
            return Err(RestoreError::Malformed("trailing bytes"));
        }
        Ok(Self {
            seed,
            flags,
            players,
            inputs,
        })
    }
}

fn put_bytes(v: &mut Vec<u8>, b: &[u8]) {
    v.extend_from_slice(&(b.len() as u32).to_le_bytes());
    v.extend_from_slice(b);
}

struct Reader<'a> {
    b: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], RestoreError> {
        if self.b.len() < n {
            return Err(RestoreError::Malformed("truncated"));
        }
        let (head, rest) = self.b.split_at(n);
        self.b = rest;
        Ok(head)
    }
    fn u8(&mut self) -> Result<u8, RestoreError> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, RestoreError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }
    fn u64(&mut self) -> Result<u64, RestoreError> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("8 bytes"),
        ))
    }
    fn bytes(&mut self) -> Result<&'a [u8], RestoreError> {
        let n = self.u32()? as usize;
        self.take(n)
    }
}

impl Duel {
    /// The inputs that made this duel, enough to rebuild it with [`restore`](Self::restore).
    #[must_use]
    pub fn record(&self) -> &DuelRecord {
        &self.record
    }

    /// Rebuilds a duel from a record by feeding its inputs again. The `host` must answer card-data and script requests as
    /// the original host did. The duel ends up where the original was when its last input was made: call
    /// [`next`](Self::next) (or `process`) to get on to the prompt it was waiting at.
    ///
    /// # Errors
    /// [`RestoreError::Build`] or [`RestoreError::Replay`] if the inputs cannot be applied.
    pub fn restore(record: &DuelRecord, host: impl Host + 'static) -> Result<Self, RestoreError> {
        let mut b = Duel::builder(host).seed(record.seed).flags(record.flags);
        b = b
            .player(Player::One, record.players[0])
            .player(Player::Two, record.players[1]);
        let mut duel = b.build()?;
        for input in &record.inputs {
            match input {
                Input::LoadScript { name, source } => {
                    // a script that failed the first time fails again: the record keeps the call, not the result
                    duel.load_script(name, source);
                }
                Input::NewCard(c) => duel.new_card(*c)?,
                Input::Start => duel.start(),
                Input::Respond(bytes) => {
                    // the duel must be waiting for it: run it up to its prompt, keeping the typed request for a `Retry`
                    duel.next()
                        .map_err(|e| RestoreError::Replay(e.to_string()))?;
                    duel.pending_request = None;
                    duel.push_response(bytes);
                }
                Input::Random { lo, hi } => {
                    duel.next_random(*lo, *hi);
                }
            }
        }
        Ok(duel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> DuelRecord {
        DuelRecord {
            seed: [1, 2, 3, 4],
            flags: 0x100_0000,
            players: [PlayerConfig {
                life_points: 8000,
                starting_draw: 5,
                draw_per_turn: 1,
            }; 2],
            inputs: vec![
                Input::LoadScript {
                    name: "constant.lua".into(),
                    source: Arc::from(&b"X = 1"[..]),
                },
                Input::NewCard(NewCard {
                    team: Player::Two,
                    duelist: 0,
                    controller: Player::Two,
                    code: 89631139,
                    location: Location::DECK,
                    sequence: 3,
                    position: Position::FACEDOWN_DEFENSE,
                }),
                Input::Start,
                Input::Respond(vec![1, 0, 0, 0]),
                Input::Random { lo: -3, hi: 9 },
            ],
        }
    }

    #[test]
    fn a_record_survives_a_byte_round_trip() {
        let r = sample();
        assert_eq!(DuelRecord::decode(&r.encode()).unwrap(), r);
    }

    #[test]
    fn damaged_records_are_errors() {
        let bytes = sample().encode();
        assert!(
            DuelRecord::decode(&bytes[..bytes.len() - 1]).is_err(),
            "truncated"
        );
        let mut bad = bytes.clone();
        bad[0] = b'X';
        assert!(DuelRecord::decode(&bad).is_err(), "magic");
        let mut extra = bytes;
        extra.push(0);
        assert!(DuelRecord::decode(&extra).is_err(), "trailing bytes");
    }
}
