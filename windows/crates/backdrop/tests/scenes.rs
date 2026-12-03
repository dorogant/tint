mod common;

use common::{Stage, frames};
use tint_backdrop::{BackgroundAnimator, BackgroundConfiguration, BackgroundKind};
use tint_signal::SpectrumFrame;

#[test]
fn the_scenes_are_distinct_reactive_and_still_after_coasting() {
    let mut stage = Stage::new(220, 128);
    let loud = frames("loud");
    let mut previous = Vec::new();
    for kind in [BackgroundKind::Beams, BackgroundKind::Rain, BackgroundKind::Highway] {
        let mut playing = BackgroundAnimator::new();
        playing.configure(BackgroundConfiguration { kind, ..Default::default() }, false);
        let mut quiet = BackgroundAnimator::new();
        quiet.configure(playing.configuration().clone(), false);
        for frame in loud.iter().take(90) { playing.advance(1.0 / 30.0, frame); quiet.advance(1.0 / 30.0, &SpectrumFrame::QUIET); }
        let image = stage.render(&playing);
        assert!(image.mean_luma() > 0.008, "blank {kind:?}");
        assert!(previous.iter().all(|other| other != &image.bytes));
        assert_ne!(image.bytes.as_slice(), stage.render(&quiet).bytes.as_slice(), "audio should affect {kind:?}");
        previous.push(image.bytes);
        for _ in 0..180 { playing.coast(1.0 / 30.0); }
        assert!(playing.is_at_rest());
        let settled = stage.render(&playing);
        playing.coast(1.0 / 30.0);
        assert!(settled.bytes == stage.render(&playing).bytes);
    }
}
