//! Decoding of the `MSG_SELECT_*` prompts a player must answer, and their response encodings.
//! Only the prompts reached so far are decoded; others are reported as [`Prompt::Other`].

use ocgcore::types::constants as c;
use ocgcore::wire::{Reader, Truncated};

/// A decoded prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prompt {
    /// `MSG_SELECT_IDLECMD`.
    Idle {
        /// Player to answer.
        player: u8,
        /// Number of normal-summonable cards.
        summon: u32,
        /// Number of special-summonable cards.
        spsummon: u32,
        /// Number of repositionable cards.
        reposition: u32,
        /// Number of Set-able monsters.
        mset: u32,
        /// Number of Set-able spells/traps.
        sset: u32,
        /// Number of activatable effects.
        activate: u32,
        /// Can go to the Battle Phase.
        to_bp: bool,
        /// Can go to the End Phase.
        to_ep: bool,
        /// Can shuffle the hand.
        shuffle: bool,
    },
    /// `MSG_SELECT_BATTLECMD`.
    Battle {
        /// Player to answer.
        player: u8,
        /// Number of activatable effects.
        activate: u32,
        /// Number of cards that can attack.
        attackers: u32,
        /// Can go to Main Phase 2.
        to_m2: bool,
        /// Can go to the End Phase.
        to_ep: bool,
    },
    /// `MSG_SELECT_PLACE` / `MSG_SELECT_DISFIELD`.
    Place {
        /// Player to answer.
        player: u8,
        /// Zones to choose.
        count: u8,
        /// Unavailable-zone bit mask.
        flag: u32,
    },
    /// `MSG_SELECT_POSITION`.
    Position {
        /// Player to answer.
        player: u8,
        /// Allowed position bits.
        positions: u8,
    },
    /// `MSG_SELECT_CARD` / `MSG_SELECT_TRIBUTE` (the same leading fields).
    Cards {
        /// Player to answer.
        player: u8,
        /// Whether the selection can be cancelled.
        cancelable: bool,
        /// Minimum number to pick.
        min: u32,
        /// Maximum number to pick.
        max: u32,
        /// Number of candidates.
        candidates: u32,
    },
    /// `MSG_SELECT_CHAIN`.
    Chain {
        /// Player to answer.
        player: u8,
        /// Whether the chain is forced (passing is not allowed).
        forced: bool,
        /// Number of activatable effects.
        options: u32,
    },
    /// `MSG_SELECT_YESNO` / `MSG_SELECT_EFFECTYN`.
    YesNo {
        /// Player to answer.
        player: u8,
    },
    /// A prompt this harness does not decode yet.
    Other {
        /// Message id.
        id: u8,
    },
}

/// True for message ids that are prompts awaiting a response.
#[must_use]
pub fn is_select(id: u8) -> bool {
    matches!(
        u64::from(id),
        c::MSG_SELECT_BATTLECMD
            | c::MSG_SELECT_IDLECMD
            | c::MSG_SELECT_EFFECTYN
            | c::MSG_SELECT_YESNO
            | c::MSG_SELECT_OPTION
            | c::MSG_SELECT_CARD
            | c::MSG_SELECT_CHAIN
            | c::MSG_SELECT_PLACE
            | c::MSG_SELECT_POSITION
            | c::MSG_SELECT_TRIBUTE
            | c::MSG_SORT_CHAIN
            | c::MSG_SELECT_COUNTER
            | c::MSG_SELECT_SUM
            | c::MSG_SELECT_DISFIELD
            | c::MSG_SORT_CARD
            | c::MSG_SELECT_UNSELECT_CARD
            | c::MSG_ANNOUNCE_RACE
            | c::MSG_ANNOUNCE_ATTRIB
            | c::MSG_ANNOUNCE_CARD
            | c::MSG_ANNOUNCE_NUMBER
            | c::MSG_ROCK_PAPER_SCISSORS
    )
}

fn skip_list(r: &mut Reader<'_>, entry: usize) -> Result<u32, Truncated> {
    let n = r.u32()?;
    for _ in 0..n as usize * entry {
        r.u8()?;
    }
    Ok(n)
}

/// Decodes a prompt frame (payload starting with the message id).
///
/// # Errors
/// [`Truncated`] if the frame is shorter than its layout requires.
pub fn decode(frame: &[u8]) -> Result<Prompt, Truncated> {
    let (&id, body) = frame.split_first().ok_or(Truncated)?;
    let mut r = Reader::new(body);
    Ok(match u64::from(id) {
        c::MSG_SELECT_IDLECMD => {
            let player = r.u8()?;
            let summon = skip_list(&mut r, 10)?;
            let spsummon = skip_list(&mut r, 10)?;
            let reposition = skip_list(&mut r, 7)?;
            let mset = skip_list(&mut r, 10)?;
            let sset = skip_list(&mut r, 10)?;
            let activate = skip_list(&mut r, 19)?;
            Prompt::Idle {
                player,
                summon,
                spsummon,
                reposition,
                mset,
                sset,
                activate,
                to_bp: r.u8()? != 0,
                to_ep: r.u8()? != 0,
                shuffle: r.u8()? != 0,
            }
        }
        c::MSG_SELECT_BATTLECMD => {
            let player = r.u8()?;
            let activate = skip_list(&mut r, 19)?;
            let attackers = skip_list(&mut r, 8)?;
            Prompt::Battle {
                player,
                activate,
                attackers,
                to_m2: r.u8()? != 0,
                to_ep: r.u8()? != 0,
            }
        }
        c::MSG_SELECT_PLACE | c::MSG_SELECT_DISFIELD => Prompt::Place {
            player: r.u8()?,
            count: r.u8()?,
            flag: r.u32()?,
        },
        c::MSG_SELECT_POSITION => {
            let player = r.u8()?;
            let _code = r.u32()?;
            Prompt::Position {
                player,
                positions: r.u8()?,
            }
        }
        c::MSG_SELECT_CARD | c::MSG_SELECT_TRIBUTE => {
            let player = r.u8()?;
            let cancelable = r.u8()? != 0;
            Prompt::Cards {
                player,
                cancelable,
                min: r.u32()?,
                max: r.u32()?,
                candidates: r.u32()?,
            }
        }
        c::MSG_SELECT_CHAIN => {
            let player = r.u8()?;
            let _spe_count = r.u8()?;
            let forced = r.u8()? != 0;
            let (_, _) = (r.u32()?, r.u32()?);
            Prompt::Chain {
                player,
                forced,
                options: r.u32()?,
            }
        }
        c::MSG_SELECT_YESNO | c::MSG_SELECT_EFFECTYN => Prompt::YesNo { player: r.u8()? },
        _ => Prompt::Other { id },
    })
}

impl Prompt {
    /// The player who must answer, when known.
    #[must_use]
    pub fn player(&self) -> Option<u8> {
        match self {
            Self::Idle { player, .. }
            | Self::Battle { player, .. }
            | Self::Place { player, .. }
            | Self::Position { player, .. }
            | Self::Cards { player, .. }
            | Self::Chain { player, .. }
            | Self::YesNo { player } => Some(*player),
            Self::Other { .. } => None,
        }
    }
}

/// Response for `SELECT_IDLECMD` / `SELECT_BATTLECMD`: low 16 bits the command, high 16 the index.
#[must_use]
pub fn command_response(command: u32, index: u32) -> Vec<u8> {
    ((index << 16) | command).to_le_bytes().to_vec()
}

/// Response selecting cards by index (`type 2`: one byte per index).
#[must_use]
pub fn cards_response(indices: &[u8]) -> Vec<u8> {
    let mut v = 2i32.to_le_bytes().to_vec();
    v.extend_from_slice(&u32::try_from(indices.len()).unwrap_or(0).to_le_bytes());
    v.extend_from_slice(indices);
    v
}

/// Response for `SELECT_PLACE`: `[player, location, sequence]` for each zone.
#[must_use]
pub fn place_response(zones: &[(u8, u8, u8)]) -> Vec<u8> {
    zones.iter().flat_map(|&(p, l, s)| [p, l, s]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_responses_like_the_core_parses_them() {
        assert_eq!(command_response(7, 0), [7, 0, 0, 0]);
        assert_eq!(command_response(0, 2), [0, 0, 2, 0]);
        assert_eq!(cards_response(&[1, 3]), [2, 0, 0, 0, 2, 0, 0, 0, 1, 3]);
        assert_eq!(place_response(&[(0, 4, 2)]), [0, 4, 2]);
    }

    #[test]
    fn decodes_an_idle_prompt_with_no_options() {
        // player 0; six empty lists; bp=0 ep=1 shuffle=0
        let mut f = vec![c::MSG_SELECT_IDLECMD as u8, 0];
        for _ in 0..6 {
            f.extend_from_slice(&0u32.to_le_bytes());
        }
        f.extend_from_slice(&[0, 1, 0]);
        assert_eq!(
            decode(&f).unwrap(),
            Prompt::Idle {
                player: 0,
                summon: 0,
                spsummon: 0,
                reposition: 0,
                mset: 0,
                sset: 0,
                activate: 0,
                to_bp: false,
                to_ep: true,
                shuffle: false
            }
        );
        assert_eq!(decode(&f[..5]), Err(Truncated));
    }
}
