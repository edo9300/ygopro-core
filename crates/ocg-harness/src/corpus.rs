//! Card database (BabelCDB, SQLite) and script lookup (CardScripts).

use rusqlite::{Connection, OpenFlags};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One row of the `datas` table, decoded into the core's card data layout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardRow {
    /// Card code (passcode).
    pub code: u32,
    /// Alias code.
    pub alias: u32,
    /// Setcodes, zero-terminated when handed to the core.
    pub setcodes: Vec<u16>,
    /// Type bits.
    pub typ: u32,
    /// Level / rank / link rating.
    pub level: u32,
    /// Attribute bits.
    pub attribute: u32,
    /// Race bits.
    pub race: u64,
    /// ATK.
    pub attack: i32,
    /// DEF (zero for Link monsters).
    pub defense: i32,
    /// Left pendulum scale.
    pub lscale: u32,
    /// Right pendulum scale.
    pub rscale: u32,
    /// Link markers.
    pub link_marker: u32,
}

const TYPE_LINK: u32 = 0x400_0000;

impl CardRow {
    /// Decodes a database row the way the EDOPro client does before calling the core.
    #[must_use]
    #[allow(
        clippy::too_many_arguments,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn from_db(
        code: u32,
        alias: u32,
        setcode: i64,
        typ: u32,
        atk: i32,
        def: i32,
        level: u32,
        race: u64,
        attribute: u32,
    ) -> Self {
        let mut row = Self {
            code,
            alias,
            typ,
            attack: atk,
            defense: def,
            race,
            attribute,
            ..Self::default()
        };
        // `setcode` packs four 16-bit sets, lowest first.
        let packed = setcode as u64;
        row.setcodes = (0..4)
            .map(|i| ((packed >> (16 * i)) & 0xffff) as u16)
            .filter(|&s| s != 0)
            .collect();
        row.level = level & 0xff;
        row.lscale = (level >> 24) & 0xff;
        row.rscale = (level >> 16) & 0xff;
        if typ & TYPE_LINK != 0 {
            row.link_marker = def as u32;
            row.defense = 0;
        }
        row
    }
}

/// Loaded databases and script directories.
#[derive(Debug, Default, Clone)]
pub struct Corpus {
    cards: std::sync::Arc<HashMap<u32, CardRow>>,
    script_dirs: Vec<PathBuf>,
    card_scripts_hidden: bool,
    overrides: HashMap<String, Vec<u8>>,
}

impl Corpus {
    /// Makes every per-card script (`c<code>.lua`) invisible, so that any card is inert in both
    /// cores. Lets effect-free duels use real Spells and Traps, which all have scripts.
    #[must_use]
    pub fn with_card_scripts_hidden(mut self) -> Self {
        self.card_scripts_hidden = true;
        self
    }

    /// Serves `source` under `name` (for instance `c123.lua`), even when card scripts are hidden:
    /// lets a test give one card a synthetic script.
    #[must_use]
    pub fn with_script(mut self, name: &str, source: &str) -> Self {
        self.overrides
            .insert(name.to_owned(), source.as_bytes().to_vec());
        self
    }

    /// Loads the given `.cdb` files (later files do not override earlier ones)
    /// and records the directories searched for scripts, in order.
    ///
    /// # Errors
    /// Returns any SQLite error.
    pub fn load(cdbs: &[&Path], script_dirs: Vec<PathBuf>) -> rusqlite::Result<Self> {
        let mut cards = HashMap::new();
        for path in cdbs {
            let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let mut st = db.prepare(
                "SELECT id, alias, setcode, type, atk, def, level, race, attribute FROM datas",
            )?;
            let rows = st.query_map([], |r| {
                Ok(CardRow::from_db(
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get::<_, i64>(7)? as u64,
                    r.get(8)?,
                ))
            })?;
            for row in rows {
                let row = row?;
                cards.entry(row.code).or_insert(row);
            }
        }
        Ok(Self {
            cards: std::sync::Arc::new(cards),
            script_dirs,
            card_scripts_hidden: false,
            overrides: HashMap::new(),
        })
    }

    /// Looks up a card.
    #[must_use]
    pub fn card(&self, code: u32) -> Option<&CardRow> {
        self.cards.get(&code)
    }

    /// All card codes loaded (unordered).
    pub fn codes(&self) -> impl Iterator<Item = u32> + '_ {
        self.cards.keys().copied()
    }

    /// Number of cards loaded.
    #[must_use]
    pub fn len(&self) -> usize {
        self.cards.len()
    }

    /// True when no cards are loaded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    /// Reads a script by the name the core asked for (`utility.lua`, `c123.lua`,
    /// or a `./script/...` path), searching each directory in turn.
    #[must_use]
    pub fn script(&self, name: &str) -> Option<Vec<u8>> {
        let name = name.strip_prefix("./script/").unwrap_or(name);
        if let Some(source) = self.overrides.get(name) {
            return Some(source.clone());
        }
        if name.contains("..") {
            return None;
        }
        if self.card_scripts_hidden
            && name.starts_with('c')
            && name.ends_with(".lua")
            && name[1..name.len() - 4].bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        self.script_dirs
            .iter()
            .find_map(|d| std::fs::read(d.join(name)).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_pendulum_scales_and_setcodes() {
        // level field: lscale 1 | rscale 8 | level 4
        let level = (1 << 24) | (8 << 16) | 4;
        let r = CardRow::from_db(1, 0, 0x0003_0002_0001, 0x1000001, 100, 200, level, 1, 1);
        assert_eq!((r.level, r.lscale, r.rscale), (4, 1, 8));
        assert_eq!(r.setcodes, vec![1, 2, 3]);
    }

    #[test]
    fn link_monsters_move_def_to_markers() {
        let r = CardRow::from_db(1, 0, 0, TYPE_LINK | 1, 1000, 0o202, 2, 1, 1);
        assert_eq!((r.defense, r.link_marker), (0, 0o202));
    }
}
