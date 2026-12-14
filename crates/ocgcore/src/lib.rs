//! Rust port of the ygopro-core (ocgcore) duel engine.
//!
//! The C++ implementation at the repository root is the behavioural
//! specification; see `RUST_PORT_PLAN.md` for the porting strategy.

/// Creates one message: `emit!(duel, |w| { w.u8(MSG_X as u8)...; })`. The payload is built first, then the duel reports stat
/// changes (fork), appends the frame and numbers it. Upstream: `duel::new_message`.
macro_rules! emit {
    ($duel:expr, |$w:ident| $body:block) => {{
        let mut writer = $crate::wire::Writer::new();
        {
            let $w = &mut writer;
            $body
        }
        $duel.send_msg(&writer.finish());
    }};
}

pub mod api;
pub mod card;
mod card_link;
mod card_props;
mod chain;
mod gate;
pub(crate) mod field;
pub mod effect_logic;
pub mod effects;
pub mod ids;
pub mod message;
pub mod protocol;
pub mod record;
mod processor;
mod zones;
pub use processor::Status;
pub mod rng;
pub mod script;
pub mod types;
pub mod wire;
