//! Glue to run the Rust core with the same card data and scripts as the oracle.

use crate::corpus::{CardRow, Corpus};
use ocgcore::api::{CardData, Host};
use std::borrow::Cow;

/// A [`Host`] backed by the harness corpus.
pub struct CorpusHost<'a>(pub &'a Corpus);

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

impl Host for CorpusHost<'_> {
    fn card_data(&mut self, code: u32) -> Option<CardData> {
        self.0.card(code).map(CardData::from)
    }
    fn load_script(&mut self, name: &str) -> Option<Cow<'_, [u8]>> {
        self.0.script(name).map(Cow::Owned)
    }
}
