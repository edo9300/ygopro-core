//! Deterministic random numbers, bit-for-bit compatible with the C++ core.
//!
//! Upstream: `RNG/Xoshiro256.hpp`, `duel::get_next_integer`.
//! Copyright (c) 2020 Dylam De La Torre (`DyXel`);
//! Copyright (c) 2020-2024 Edoardo Lolletti (edo9300).
//!
//! The integer casts below reproduce the C++ `static_cast`s on purpose.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]

/// The xoshiro256** generator.
///
/// Upstream: `RNG::Xoshiro256StarStar`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Xoshiro256StarStar {
    s: [u64; 4],
}

impl Xoshiro256StarStar {
    /// Creates a generator from its four-word state.
    #[must_use]
    pub const fn new(state: [u64; 4]) -> Self {
        Self { s: state }
    }

    /// Returns the next 64-bit value.
    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// Returns an integer in `lo..=hi` using the same rejection sampling as
    /// the C++ core, so the same seed yields the same draws.
    ///
    /// Note the C++ rejects `n <= lim` (not `<`); that is preserved.
    ///
    /// Upstream: `duel::get_next_integer`.
    ///
    /// # Panics
    /// Panics if `lo > hi`.
    pub fn next_in_range(&mut self, lo: i32, hi: i32) -> i32 {
        assert!(lo <= hi, "empty range");
        let range = (i64::from(hi) - i64::from(lo) + 1) as u64;
        let lim = u64::MAX % range;
        let n = loop {
            let n = self.next_u64();
            if n > lim {
                break n;
            }
        };
        // Truncation to i32 matches `static_cast<int32_t>` upstream.
        ((n % range) as i64 + i64::from(lo)) as i32
    }

    /// Fisher–Yates shuffle of `items[..upper]` exactly as `field::shuffle`
    /// does: for each `i < upper - 1`, swap with `r` in `i..=upper-1`.
    pub fn shuffle_prefix<T>(&mut self, items: &mut [T], upper: usize) {
        if upper <= 1 {
            return;
        }
        for i in 0..upper - 1 {
            let r = self.next_in_range(i as i32, upper as i32 - 1) as usize;
            items.swap(i, r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_reference_xoshiro256starstar() {
        // Reference values computed from the canonical C implementation
        // (prng.di.unimi.it) with state {1, 2, 3, 4}.
        let mut r = Xoshiro256StarStar::new([1, 2, 3, 4]);
        assert_eq!(r.next_u64(), 11520);
        assert_eq!(r.next_u64(), 0);
        assert_eq!(r.next_u64(), 1_509_978_240);
        assert_eq!(r.next_u64(), 1_215_971_899_390_074_240);
    }

    #[test]
    fn range_stays_in_bounds() {
        let mut r = Xoshiro256StarStar::new([1, 2, 3, 4]);
        for _ in 0..1000 {
            let v = r.next_in_range(-3, 7);
            assert!((-3..=7).contains(&v));
        }
    }

    #[test]
    fn shuffle_is_a_permutation() {
        let mut r = Xoshiro256StarStar::new([9, 8, 7, 6]);
        let mut v: Vec<u32> = (0..40).collect();
        r.shuffle_prefix(&mut v, 40);
        let mut s = v.clone();
        s.sort_unstable();
        assert_eq!(s, (0..40).collect::<Vec<_>>());
    }
}
