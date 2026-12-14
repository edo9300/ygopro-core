// Constant values are single-byte masks (asserted in the tests below).
#![allow(clippy::cast_possible_truncation)]

use super::constants as c;
use bitflags::bitflags;

bitflags! {
    /// Where a card can be. Values are the script-visible `LOCATION_*` constants.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct Location: u8 {
        /// `LOCATION_DECK`
        const DECK = c::LOCATION_DECK as u8;
        /// `LOCATION_HAND`
        const HAND = c::LOCATION_HAND as u8;
        /// `LOCATION_MZONE`
        const MZONE = c::LOCATION_MZONE as u8;
        /// `LOCATION_SZONE`
        const SZONE = c::LOCATION_SZONE as u8;
        /// `LOCATION_GRAVE`
        const GRAVE = c::LOCATION_GRAVE as u8;
        /// `LOCATION_REMOVED`
        const REMOVED = c::LOCATION_REMOVED as u8;
        /// `LOCATION_EXTRA`
        const EXTRA = c::LOCATION_EXTRA as u8;
        /// `LOCATION_OVERLAY`
        const OVERLAY = c::LOCATION_OVERLAY as u8;
        /// `LOCATION_ONFIELD`
        const ONFIELD = c::LOCATION_ONFIELD as u8;
    }
}

bitflags! {
    /// Card position. Values are the script-visible `POS_*` constants.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct Position: u8 {
        /// `POS_FACEUP_ATTACK`
        const FACEUP_ATTACK = c::POS_FACEUP_ATTACK as u8;
        /// `POS_FACEDOWN_ATTACK`
        const FACEDOWN_ATTACK = c::POS_FACEDOWN_ATTACK as u8;
        /// `POS_FACEUP_DEFENSE`
        const FACEUP_DEFENSE = c::POS_FACEUP_DEFENSE as u8;
        /// `POS_FACEDOWN_DEFENSE`
        const FACEDOWN_DEFENSE = c::POS_FACEDOWN_DEFENSE as u8;
        /// `POS_FACEUP`
        const FACEUP = c::POS_FACEUP as u8;
        /// `POS_FACEDOWN`
        const FACEDOWN = c::POS_FACEDOWN as u8;
        /// `POS_ATTACK`
        const ATTACK = c::POS_ATTACK as u8;
        /// `POS_DEFENSE`
        const DEFENSE = c::POS_DEFENSE as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onfield_is_mzone_and_szone() {
        assert_eq!(Location::ONFIELD, Location::MZONE | Location::SZONE);
        assert_eq!(Position::FACEUP.bits(), 0x5);
        assert_eq!(Position::DEFENSE.bits(), 0xc);
    }
}

#[cfg(test)]
mod constant_tests {
    use super::super::constants as c;

    /// C octal literals must survive generation (regression: `0200` read as decimal).
    #[test]
    fn octal_link_markers_are_octal() {
        assert_eq!(c::LINK_MARKER_LEFT, 8);
        assert_eq!(c::LINK_MARKER_TOP, 128);
    }
}
