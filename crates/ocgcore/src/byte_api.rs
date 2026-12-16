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
