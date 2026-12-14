//! Glue to run the Rust core with the same card data and scripts as the oracle.

use crate::corpus::{CardRow, Corpus};
use ocgcore::api::{CardData, Host};
use std::borrow::Cow;

/// A [`Host`] backed by the harness corpus.
/// (A cheap clone of the corpus: the card table is shared.)
pub struct CorpusHost(pub Corpus);

impl From<&CardRow> for CardData {
    fn from(r: &CardRow) -> Self {
        Self {
            code: r.code,
            alias: r.alias,
            setcodes: r.setcodes.clone(),
            card_type: r.typ,
            level: r.level,
            attribute: r.attribute,
            race: r.race,
            attack: r.attack,
            defense: r.defense,
            left_scale: r.lscale,
            right_scale: r.rscale,
            link_marker: r.link_marker,
        }
    }
}

impl Host for CorpusHost {
    fn card_data(&mut self, code: u32) -> Option<CardData> {
        self.0.card(code).map(CardData::from)
    }
    fn load_script(&mut self, name: &str) -> Option<Cow<'_, [u8]>> {
        self.0.script(name).map(Cow::Owned)
    }
}

/// A [`CorpusHost`] that also records the log lines the core emits.
pub struct RecordingHost {
    /// The corpus host.
    pub inner: CorpusHost,
    /// Every log message, in order.
    pub log: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl Host for RecordingHost {
    fn card_data(&mut self, code: u32) -> Option<CardData> {
        self.inner.card_data(code)
    }
    fn load_script(&mut self, name: &str) -> Option<Cow<'_, [u8]>> {
        self.inner.load_script(name)
    }
    fn log(&mut self, _kind: ocgcore::api::LogKind, message: &str) {
        self.log.borrow_mut().push(message.to_owned());
    }
}
