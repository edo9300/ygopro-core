//! The byte-level API: the shape of upstream's `OCG_DuelProcess` / `OCG_DuelGetMessage` / `OCG_DuelSetResponse`.
//!
//! The typed API ([`Duel::next`] and [`Duel::answer`]) is the way to drive a duel. This module exists for the
//! differential harness, which compares the engine with the C++ core on the wire bytes, and for the `OCG_*` C ABI shim.
//! It is compiled only with the `byte-api` feature (and in this crate's own tests).

use crate::api::{Duel, DuelError, Step};
use crate::processor::Status;

impl Duel {
    /// Runs the duel until it has output or needs input. Upstream: `OCG_DuelProcess`.
    ///
    /// # Panics
    /// If the duel meets a rule the processor does not model (see [`try_process`](Self::try_process)): continuing would
    /// silently diverge from the C++ core.
    pub fn process(&mut self) -> Status {
        match self.process_inner() {
            Ok(status) => status,
            Err(e) => panic!("{e}"),
        }
    }

    /// Like [`process`](Self::process), but a rule the processor does not model is an error instead of a panic. After an
    /// error the duel is poisoned: every later call returns the same error.
    ///
    /// # Errors
    /// [`DuelError::Unsupported`] with the reason.
    pub fn try_process(&mut self) -> Result<Status, DuelError> {
        self.process_inner()
    }

    /// The framed messages produced so far, which are cleared. Upstream: `OCG_DuelGetMessage`.
    pub fn take_messages(&mut self) -> Vec<u8> {
        self.drain_output()
    }

    /// Stores the answer to the pending prompt. Upstream: `OCG_DuelSetResponse`.
    pub fn respond(&mut self, bytes: &[u8]) {
        self.push_response(bytes);
    }

    /// Advances the engine until it has messages for the host or needs an answer; answer with
    /// [`respond`](Self::respond) before advancing again.
    ///
    /// # Panics
    /// If the processor meets a rule that is not ported yet.
    pub fn advance(&mut self) -> Step {
        match self.advance_inner() {
            Ok(step) => step,
            Err(e) => panic!("{e}"),
        }
    }

    /// Like [`advance`](Self::advance), but an unsupported rule is an error instead of a panic.
    ///
    /// # Errors
    /// [`DuelError::Unsupported`], and from then on every call.
    pub fn try_advance(&mut self) -> Result<Step, DuelError> {
        self.advance_inner()
    }
}

#[cfg(test)]
mod tests {
    use crate::api::{CardData, Duel, Host, NewCard, PlayerConfig};
    use crate::types::{constants as c, Location, Player, Position};
    use crate::Status;
    use std::borrow::Cow;

    struct Vanilla;
    impl Host for Vanilla {
        fn card_data(&mut self, code: u32) -> Option<CardData> {
            Some(CardData {
                code,
                card_type: 0x11,
                level: 4,
                ..CardData::default()
            })
        }
        fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
            None
        }
    }

    /// Runs to the next prompt and returns the kinds of the messages before it.
    fn run(d: &mut Duel) -> Vec<u8> {
        let mut kinds = Vec::new();
        for _ in 0..1000 {
            let status = d.process();
            let bytes = d.take_messages();
            let mut rest = &bytes[..];
            while let Some((len, tail)) = rest.split_first_chunk::<4>() {
                kinds.push(tail[0]);
                rest = &tail[u32::from_le_bytes(*len) as usize..];
            }
            match status {
                Status::Continue => {}
                Status::Awaiting => return kinds,
                Status::End => panic!("the duel ended: {kinds:?}"),
            }
        }
        panic!("no prompt after 1000 steps: {kinds:?}");
    }

    /// The turn player holds eight cards and ends the turn: a `MSG_SELECT_CARD` for two of the eight.
    fn hand_limit_prompt() -> Duel {
        let deck = [Player::One, Player::Two].into_iter().flat_map(|p| {
            (0..12).map(move |sequence| NewCard {
                team: p,
                duelist: 0,
                controller: p,
                code: 1000,
                location: Location::DECK,
                sequence,
                position: Position::FACEDOWN_DEFENSE,
            })
        });
        let config = PlayerConfig {
            life_points: 8000,
            starting_draw: 8,
            draw_per_turn: 0,
        };
        let mut b = Duel::builder(Vanilla)
            .seed([1, 2, 3, 4])
            .player(Player::One, config)
            .player(Player::Two, config);
        for card in deck {
            b = b.card(card);
        }
        let mut d = b.build().unwrap();
        d.start();
        assert_eq!(run(&mut d).last(), Some(&(c::MSG_SELECT_IDLECMD as u8)));
        d.respond(&7u32.to_le_bytes());
        let mut prompt = run(&mut d).last().copied();
        for _ in 0..10 {
            if prompt != Some(c::MSG_SELECT_CHAIN as u8) {
                break;
            }
            d.respond(&(-1i32).to_le_bytes());
            prompt = run(&mut d).last().copied();
        }
        assert_eq!(prompt, Some(c::MSG_SELECT_CARD as u8));
        d
    }

    /// A script asks for one or two of three codes (`Duel.SelectCardsFromCodes`).
    fn codes_prompt() -> Duel {
        let mut d = Duel::builder(Vanilla).seed([1, 2, 3, 4]).build().unwrap();
        // EFFECT_TYPE_FIELD | EFFECT_TYPE_CONTINUOUS on EVENT_STARTUP
        assert!(d.load_script(
            "=codes",
            b"local e = Effect.GlobalEffect(); e:SetType(0x802); e:SetCode(1000)
              e:SetOperation(function() a, b = Duel.SelectCardsFromCodes(0, 1, 2, false, false, 11, 22, 33) end)
              Duel.RegisterEffect(e, 0)"
        ));
        d.start();
        assert_eq!(run(&mut d).last(), Some(&(c::MSG_SELECT_CARD as u8)));
        d
    }

    /// `[i32 type][u32 count][index bytes...]`
    fn indices(ty: i32, count: u32, rest: &[u8]) -> Vec<u8> {
        [&ty.to_le_bytes()[..], &count.to_le_bytes()[..], rest].concat()
    }

    /// Missing index bytes read as 0, a valid index, so without a bound the engine lists 2^32 - 1 picks (16 GiB of card
    /// ids, 32 GiB of codes) before it refuses the answer.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_huge_card_count_is_refused_at_once() {
        let mut d = hand_limit_prompt();
        for ty in 0..3 {
            d.respond(&indices(ty, u32::MAX, &[]));
            assert_eq!(run(&mut d), [c::MSG_RETRY as u8], "type {ty}");
        }
        d.respond(&indices(2, 2, &[3, 5]));
        assert!(!run(&mut d).contains(&(c::MSG_RETRY as u8)));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_huge_code_count_is_refused_at_once() {
        let mut d = codes_prompt();
        for ty in 0..3 {
            d.respond(&indices(ty, u32::MAX, &[]));
            assert_eq!(run(&mut d), [c::MSG_RETRY as u8], "type {ty}");
        }
        // the same code twice is a legal answer here
        d.respond(&indices(2, 2, &[1, 1]));
        assert!(!run(&mut d).contains(&(c::MSG_RETRY as u8)));
        assert_eq!(
            (d.script_global_integer("a"), d.script_global_integer("b")),
            (Some(22), Some(22))
        );
    }
}
