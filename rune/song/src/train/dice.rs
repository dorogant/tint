//! Chances that come out the same every time and on every machine: what stands beside the line is
//! worked out from where it stands, and never kept.

/// A run of chances from a seed (xorshift).
#[derive(Clone, Debug)]
pub(crate) struct Dice(u32);

impl Dice {
    pub fn new(seed: u32) -> Dice {
        Dice(seed.max(1))
    }

    /// From 0 up to 1.
    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / 4_294_967_296.0
    }

    pub fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.next()
    }
}

/// The same number for the same place every time, from 0 up to 1.
pub(crate) fn chance(place: i64, which: i64) -> f64 {
    let mut h = (place as u32).wrapping_mul(0x9E37_79B1) ^ (which as u32).wrapping_add(0x7F4A_7C15).wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    f64::from(h) / 4_294_967_296.0
}

/// A line that wanders between 0 and 1, and turns once in every step of `x`.
pub(crate) fn wander(x: f64, seed: i64) -> f64 {
    let (whole, part) = (x.floor(), x - x.floor());
    let share = part * part * (3.0 - 2.0 * part);
    mix(chance(whole as i64, seed), chance(whole as i64 + 1, seed), share)
}

pub(crate) fn mix(a: f64, b: f64, share: f64) -> f64 {
    a + (b - a) * share
}

pub(crate) fn ease(low: f64, high: f64, x: f64) -> f64 {
    let t = ((x - low) / (high - low)).max(0.0).min(1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers the trees and the houses were chosen with, one by one. With others each would be another one.
    #[test]
    fn a_place_has_its_own_number() {
        let mut dice = Dice::new(8);
        assert_eq!([dice.next(), dice.next(), dice.next()], [0.0005036015063524246, 0.12503338046371937, 0.6499539709184319]);
        assert_eq!([chance(0, 0), chance(-3, 13), chance(712, 1004)], [0.6998891811817884, 0.11458541359752417, 0.5458613198716193]);
        assert!((wander(3.4, 77) - 0.6346140726190059).abs() < 1e-12);
    }
}
