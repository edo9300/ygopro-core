/// One of the two duelists.
///
/// Upstream: `uint8_t playerid` (values 0 and 1; `PLAYER_NONE` is `Option::None`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Player {
    /// The first player (id 0).
    One,
    /// The second player (id 1).
    Two,
}

impl Player {
    /// Converts a raw player id; anything but 0 or 1 is `None`.
    #[must_use]
    pub const fn from_id(id: u8) -> Option<Self> {
        match id {
            0 => Some(Self::One),
            1 => Some(Self::Two),
            _ => None,
        }
    }

    /// The raw player id used on the wire and in scripts.
    #[must_use]
    pub const fn id(self) -> u8 {
        match self {
            Self::One => 0,
            Self::Two => 1,
        }
    }

    /// The other player. Upstream: `1 - playerid`.
    #[must_use]
    pub const fn opponent(self) -> Self {
        match self {
            Self::One => Self::Two,
            Self::Two => Self::One,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for id in 0..=1 {
            assert_eq!(Player::from_id(id).unwrap().id(), id);
        }
        assert_eq!(Player::from_id(2), None);
        assert_eq!(Player::One.opponent(), Player::Two);
    }
}
