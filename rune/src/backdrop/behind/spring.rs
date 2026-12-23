//! A spring, for the versions that have something go to where it is wanted.

use std::f32::consts::TAU;

/// What changes less than that in a second stands still.
const STILL: f32 = 0.004;

/// Something that goes to where it is wanted as if a spring drew it there.
#[derive(Clone, Copy, Default)]
pub(super) struct Spring {
    pub at: f32,
    pub pace: f32,
}

impl Spring {
    pub fn at(at: f32) -> Spring {
        Spring { at, pace: 0.0 }
    }

    /// Goes on by `dt` seconds towards `to`, and is true while it isn't there. `takes` is how many seconds it
    /// has for a swing, and `bounce` how much of that is left after one: 0 for none.
    pub fn step(&mut self, to: f32, takes: f32, bounce: f32, dt: f32) -> bool {
        let own = TAU / takes;
        let slows = (1.0 - bounce) * own;
        let fast = own * (1.0 - (1.0 - bounce).powi(2)).max(1e-4).sqrt();
        let ((sin, cos), left) = ((fast * dt).sin_cos(), (-slows * dt).exp());
        let off = self.at - to;
        let along = (self.pace + slows * off) / fast;
        self.at = to + left * (off * cos + along * sin);
        self.pace = left * ((along * fast - slows * off) * cos - (off * fast + slows * along) * sin);
        self.pace.abs() > STILL || (self.at - to).abs() > STILL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    #[test]
    fn a_spring_comes_to_rest_where_it_is_wanted_however_long_a_frame_takes() {
        for (bounce, dt) in [(0.0, FRAME), (0.2, FRAME), (0.55, FRAME), (0.55, 0.2), (0.55, 0.001)] {
            let mut spring = Spring::default();
            let (mut most, mut steps) = (0.0f32, 0);
            while spring.step(1.0, 0.9, bounce, dt) {
                most = most.max(spring.at);
                steps += 1;
                assert!(steps < 20_000, "it never rests");
            }
            assert!((spring.at - 1.0).abs() < 0.01 && most < 1.0 + bounce, "{bounce} {dt}: {most}");
        }
    }
}
