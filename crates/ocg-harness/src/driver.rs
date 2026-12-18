//! Drives any [`Core`] through a duel with a seeded, biased random player.

use crate::prompt::{self, Prompt};
use ocgcore::rng::Xoshiro256StarStar;
use ocgcore::types::constants as c;

/// A seeded random player. Its randomness is separate from the duel's own RNG.
#[derive(Clone)]
pub struct Responder {
    rng: Xoshiro256StarStar,
}

impl Responder {
    /// Creates a responder from a seed.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        // SplitMix64 expands the seed into a non-zero xoshiro state.
        let mut z = seed;
        let mut next = || {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = z;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^ (x >> 31)
        };
        Self {
            rng: Xoshiro256StarStar::new([next(), next(), next(), next() | 1]),
        }
    }

    /// A uniform number below `n` from the responder's stream.
    pub fn below(&mut self, n: u32) -> u32 {
        u32::try_from(
            self.rng
                .next_in_range(0, i32::try_from(n).unwrap_or(i32::MAX) - 1),
        )
        .unwrap_or(0)
    }

    /// Chooses a response. Biased towards doing things (summons, attacks) rather than passing.
    ///
    /// # Panics
    /// On a prompt the harness does not handle yet, naming its message id.
    pub fn answer(&mut self, p: &Prompt) -> Vec<u8> {
        match *p {
            Prompt::Idle {
                summon,
                mset,
                to_bp,
                to_ep,
                ..
            } => {
                // 0 = summon, 3 = set a monster, 6 = to battle, 7 = to end
                let mut options: Vec<(u32, u32, u32)> = Vec::new(); // (command, index, weight)
                if summon > 0 {
                    options.push((0, self.below(summon), 6));
                }
                if mset > 0 {
                    options.push((3, self.below(mset), 2));
                }
                if to_bp {
                    options.push((6, 0, 3));
                }
                if to_ep {
                    options.push((7, 0, 1));
                }
                let total: u32 = options.iter().map(|o| o.2).sum();
                assert!(total > 0, "idle prompt with no legal command");
                let mut roll = self.below(total);
                for (cmd, idx, w) in options {
                    if roll < w {
                        return prompt::command_response(cmd, idx);
                    }
                    roll -= w;
                }
                unreachable!()
            }
            Prompt::Battle {
                activate,
                attackers,
                to_m2,
                to_ep,
                ..
            } => {
                if attackers > 0 && self.below(10) < 8 {
                    prompt::command_response(1, self.below(attackers))
                } else if to_m2 {
                    prompt::command_response(2, 0)
                } else if to_ep {
                    prompt::command_response(3, 0)
                } else if attackers > 0 {
                    // a forced attack (`EFFECT_MUST_ATTACK`): neither phase change is offered, so the only way out is to attack
                    prompt::command_response(1, self.below(attackers))
                } else {
                    assert!(activate > 0, "battle prompt with no way out");
                    prompt::command_response(0, self.below(activate))
                }
            }
            Prompt::Place {
                player,
                count,
                flag,
            } => {
                // set bits are unavailable zones; low 16 bits are the chooser's side
                let free = !flag;
                let mut zones = Vec::new();
                let mut used = flag;
                for _ in 0..count {
                    let free = !used & !flag | free & !used;
                    let pick = (0..7)
                        .find(|s| free & (1 << s) != 0)
                        .map(|s| (player, c::LOCATION_MZONE as u8, s as u8))
                        .or_else(|| {
                            (0..8)
                                .find(|s| free & (1 << (s + 8)) != 0)
                                .map(|s| (player, c::LOCATION_SZONE as u8, s as u8))
                        })
                        // the opponent's side (the high half of the mask)
                        .or_else(|| {
                            (0..7)
                                .find(|s| free & (1 << (s + 16)) != 0)
                                .map(|s| (1 - player, c::LOCATION_MZONE as u8, s as u8))
                        })
                        .or_else(|| {
                            (0..8)
                                .find(|s| free & (1 << (s + 24)) != 0)
                                .map(|s| (1 - player, c::LOCATION_SZONE as u8, s as u8))
                        });
                    let (p, l, s) = pick.expect("no free zone offered");
                    used |= 1
                        << (u32::from(s)
                            + if l == c::LOCATION_SZONE as u8 { 8 } else { 0 }
                            + if p == player { 0 } else { 16 });
                    zones.push((p, l, s));
                }
                prompt::place_response(&zones)
            }
            Prompt::Position { positions, .. } => {
                let bits: Vec<u8> = (0..4)
                    .map(|i| 1u8 << i)
                    .filter(|b| positions & b != 0)
                    .collect();
                let pick = bits[self.below(u32::try_from(bits.len()).unwrap()) as usize];
                u32::from(pick).to_le_bytes().to_vec()
            }
            Prompt::Cards {
                cancelable,
                min,
                max,
                candidates,
                ..
            } => {
                let want = min.max(1).min(max).min(candidates);
                if want == 0 && cancelable {
                    return (-1i32).to_le_bytes().to_vec();
                }
                let mut pool: Vec<u8> = (0..candidates.min(255)).map(|i| i as u8).collect();
                let len = pool.len();
                self.rng.shuffle_prefix(&mut pool, len);
                let mut chosen = pool[..want as usize].to_vec();
                chosen.sort_unstable();
                prompt::cards_response(&chosen)
            }
            Prompt::Chain {
                forced, options, ..
            } => {
                // Pass whenever allowed; if forced, take the first option.
                let choice: i32 = if forced && options > 0 { 0 } else { -1 };
                choice.to_le_bytes().to_vec()
            }
            Prompt::YesNo { .. } => 1i32.to_le_bytes().to_vec(),
            Prompt::Other { id } => panic!("harness does not handle prompt message id {id} yet"),
        }
    }
}

