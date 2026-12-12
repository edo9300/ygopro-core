//! Messages the core emits, typed where ported and carried as raw bytes otherwise.
//!
//! Every message re-encodes to exactly the bytes it was decoded from, so the
//! differential harness can compare cores on the wire format while handlers
//! are ported one at a time.

use crate::types::constants as c;
use crate::types::Player;
use crate::wire::{Reader, Truncated, Writer};

/// A core output message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// `MSG_RETRY`: the last response was invalid.
    Retry,
    /// `MSG_WIN`.
    Win {
        /// Winning player id as sent on the wire.
        player: u8,
        /// Win reason code.
        reason: u8,
    },
    /// `MSG_NEW_TURN`.
    NewTurn {
        /// The turn player.
        player: Player,
    },
    /// `MSG_NEW_PHASE`.
    NewPhase {
        /// Phase bit.
        phase: u16,
    },
    /// `MSG_DAMAGE`.
    Damage {
        /// Affected player.
        player: Player,
        /// Life points.
        amount: u32,
    },
    /// `MSG_RECOVER`.
    Recover {
        /// Affected player.
        player: Player,
        /// Life points.
        amount: u32,
    },
    /// `MSG_LPUPDATE`.
    LpUpdate {
        /// Affected player.
        player: Player,
        /// New life points.
        lp: u32,
    },
    /// `MSG_PAY_LPCOST`.
    PayLpCost {
        /// Affected player.
        player: Player,
        /// Life points.
        amount: u32,
    },
    /// Any message whose handler is not typed yet; bytes after the id.
    Raw {
        /// Message id.
        id: u8,
        /// Bytes following the id.
        payload: Vec<u8>,
    },
}

/// Why a payload could not be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// Payload shorter than the message requires.
    Truncated,
    /// Payload was empty (no message id).
    Empty,
    /// A player byte was not 0 or 1.
    BadPlayer(u8),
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

fn player(r: &mut Reader<'_>) -> Result<Player, DecodeError> {
    let b = r.u8()?;
    Player::from_id(b).ok_or(DecodeError::BadPlayer(b))
}

impl Message {
    /// Decodes one frame payload (message id first).
    ///
    /// Typed messages with trailing bytes fall back to [`Message::Raw`] so
    /// re-encoding is always lossless.
    ///
    /// # Errors
    /// See [`DecodeError`].
    pub fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let (&mid, body) = payload.split_first().ok_or(DecodeError::Empty)?;
        let mut r = Reader::new(body);
        let typed = (|| -> Result<Option<Self>, DecodeError> {
            Ok(Some(match u64::from(mid) {
                c::MSG_RETRY => Self::Retry,
                c::MSG_WIN => Self::Win { player: r.u8()?, reason: r.u8()? },
                c::MSG_NEW_TURN => Self::NewTurn { player: player(&mut r)? },
                c::MSG_NEW_PHASE => Self::NewPhase { phase: r.u16()? },
                c::MSG_DAMAGE => Self::Damage { player: player(&mut r)?, amount: r.u32()? },
                c::MSG_RECOVER => Self::Recover { player: player(&mut r)?, amount: r.u32()? },
                c::MSG_LPUPDATE => Self::LpUpdate { player: player(&mut r)?, lp: r.u32()? },
                c::MSG_PAY_LPCOST => Self::PayLpCost { player: player(&mut r)?, amount: r.u32()? },
                _ => return Ok(None),
            }))
        })();
        match typed {
            Ok(Some(m)) if r.is_empty() => Ok(m),
            Ok(_) | Err(DecodeError::BadPlayer(_)) => Ok(Self::Raw { id: mid, payload: body.to_vec() }),
            Err(e) => Err(e),
        }
    }

    /// Encodes to the C++ payload format (message id first, no frame header).
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        match self {
            Self::Retry => w.u8(id(c::MSG_RETRY)),
            Self::Win { player, reason } => w.u8(id(c::MSG_WIN)).u8(*player).u8(*reason),
            Self::NewTurn { player } => w.u8(id(c::MSG_NEW_TURN)).u8(player.id()),
            Self::NewPhase { phase } => w.u8(id(c::MSG_NEW_PHASE)).u16(*phase),
            Self::Damage { player, amount } => w.u8(id(c::MSG_DAMAGE)).u8(player.id()).u32(*amount),
            Self::Recover { player, amount } => w.u8(id(c::MSG_RECOVER)).u8(player.id()).u32(*amount),
            Self::LpUpdate { player, lp } => w.u8(id(c::MSG_LPUPDATE)).u8(player.id()).u32(*lp),
            Self::PayLpCost { player, amount } => w.u8(id(c::MSG_PAY_LPCOST)).u8(player.id()).u32(*amount),
            Self::Raw { id, payload } => w.u8(*id).bytes(payload),
        };
        w.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_fit_in_a_byte() {
        assert!(c::MSG_REMOVE_CARDS < 256 && c::MSG_CUSTOM_MSG < 256);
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
        for _ in 0..20_000 {
            let len = (next() % 12) as usize;
            let mut payload: Vec<u8> = (0..len).map(|_| next().to_le_bytes()[0]).collect();
            if let Some(first) = payload.first_mut() {
                // bias the id toward the typed messages so every branch is reached
                if next() % 2 == 0 {
                    *first = [1_u8, 2, 3, 4, 5, 6, 7, 8][(next() % 8) as usize].min(255);
                }
            }
            if let Ok(m) = Message::decode(&payload) {
                assert_eq!(m.encode(), payload, "payload {payload:02x?}");
            }
        }
    }

    #[test]
    fn typed_messages_round_trip() {
        let msgs = [
            Message::Retry,
            Message::Win { player: 1, reason: 4 },
            Message::NewTurn { player: Player::Two },
            Message::NewPhase { phase: 0x80 },
            Message::Damage { player: Player::One, amount: 1500 },
            Message::LpUpdate { player: Player::Two, lp: 8000 },
        ];
        for m in msgs {
            assert_eq!(Message::decode(&m.encode()).unwrap(), m);
        }
    }

    #[test]
    fn unknown_and_malformed_players_stay_lossless() {
        let bytes = [id(c::MSG_DAMAGE), 7, 1, 0, 0, 0];
        let m = Message::decode(&bytes).unwrap();
        assert!(matches!(m, Message::Raw { .. }));
        assert_eq!(m.encode(), bytes);
        let unknown = [200u8, 1, 2, 3];
        assert_eq!(Message::decode(&unknown).unwrap().encode(), unknown);
    }

    #[test]
    fn truncated_typed_message_is_an_error() {
        assert_eq!(Message::decode(&[id(c::MSG_NEW_PHASE), 1]), Err(DecodeError::Truncated));
        assert_eq!(Message::decode(&[]), Err(DecodeError::Empty));
    }
}
