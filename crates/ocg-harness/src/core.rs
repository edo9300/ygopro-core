//! The interface every core under test implements, so drivers run against either.

use crate::oracle::{Duel, Status};

/// A duel engine: the C++ oracle today, the Rust core later.
pub trait Core {
    /// Advances the engine. Upstream: `OCG_DuelProcess`.
    fn process(&mut self) -> Status;
    /// Drains framed output messages. Upstream: `OCG_DuelGetMessage`.
    fn take_messages(&mut self) -> Vec<u8>;
    /// Answers the pending prompt. Upstream: `OCG_DuelSetResponse`.
    fn respond(&mut self, bytes: &[u8]);
    /// Encoded query of the whole field. Upstream: `OCG_DuelQueryField`.
    fn query_field(&mut self) -> Vec<u8>;
    /// Log lines emitted so far.
    fn logs(&self) -> Vec<String>;
}

impl Core for Duel<'_> {
    fn process(&mut self) -> Status {
        Duel::process(self)
    }
    fn take_messages(&mut self) -> Vec<u8> {
        self.messages()
    }
    fn respond(&mut self, bytes: &[u8]) {
        self.set_response(bytes);
    }
    fn query_field(&mut self) -> Vec<u8> {
        Duel::query_field(self)
    }
    fn logs(&self) -> Vec<String> {
        Duel::logs(self)
    }
}
