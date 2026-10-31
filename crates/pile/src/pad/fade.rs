//! How the title bar's quiet controls (the week strip, back and forward) come up under the
//! pointer: from dim to full strength and back over a moment rather than at once. Driven by
//! frames asked for only while a fade runs; at rest nothing repaints.

use std::time::{Duration, Instant};

use gpui_kit::{Hsla, Rgba};

/// How long a control takes to brighten when the pointer comes onto it: quick, so it answers
/// the pointer at once.
const BRIGHTEN: Duration = Duration::from_millis(150);
/// How long it takes to dim again when the pointer leaves: a little slower, so passing over the
/// title bar on the way to the window's edge doesn't flicker it.
const DIM: Duration = Duration::from_millis(200);

/// A control's brightness on its way from `from` to `to` (0 dim, 1 full), since `at`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Fade {
    from: f32,
    to: f32,
    at: Option<Instant>,
}

impl Fade {
    /// How bright it is at `now`, and whether it's still changing. A fade covers its share of
    /// the whole way in that share of the time, so one turned back halfway takes half as long to
    /// undo. Brightening eases out (fast at first: it answers the pointer as it arrives); dimming
    /// eases in and out (it leaves gently and settles, so a pointer passing on its way elsewhere
    /// barely stirs it).
    pub(super) fn level(&self, now: Instant) -> (f32, bool) {
        let span = (self.to - self.from).abs();
        let Some(at) = self.at.filter(|_| span > 0.) else {
            return (self.to, false);
        };
        let brightening = self.to > self.from;
        let whole = if brightening { BRIGHTEN } else { DIM };
        let t = now.saturating_duration_since(at).as_secs_f32() / (whole.as_secs_f32() * span);
        if t >= 1. {
            return (self.to, false);
        }
        let eased = if brightening {
            ease_out(t)
        } else {
            ease_in_out(t)
        };
        (self.from + (self.to - self.from) * eased, true)
    }

    /// The pointer came onto the control (`hovered`) or left it: from where it is at `now`,
    /// toward full or dim; at once with Reduce Motion on (`still`).
    pub(super) fn toward(&mut self, hovered: bool, now: Instant, still: bool) {
        let to = if hovered { 1. } else { 0. };
        let from = if still { to } else { self.level(now).0 };
        *self = Fade {
            from,
            to,
            at: Some(now),
        };
    }
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4. * t * t * t
    } else {
        1. - (-2. * t + 2.).powi(3) / 2.
    }
}

/// `a` mixed toward `b` by `t`: `a` itself at 0, `b` at 1.
pub(super) fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    if t <= 0. {
        return a;
    }
    if t >= 1. {
        return b;
    }
    let (a, b) = (a.to_rgb(), b.to_rgb());
    let at = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: at(a.r, b.r),
        g: at(a.g, b.g),
        b: at(a.b, b.b),
        a: at(a.a, b.a),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fade_turned_back_goes_on_from_where_it_was() {
        let at = Instant::now();
        let ms = |n: u64| at + Duration::from_millis(n);
        let mut fade = Fade::default();
        assert_eq!(fade.level(at), (0., false), "at rest, nothing moves");
        fade.toward(true, at, false);
        assert_eq!(fade.level(at), (0., true));
        let (half, fading) = fade.level(ms(75));
        assert!(fading && 0. < half && half < 1., "{half}");
        assert_eq!(fade.level(ms(150)), (1., false));
        // Turned back at 75 ms: it dims from there, over its share of the time.
        fade.toward(false, ms(75), false);
        assert_eq!(fade.level(ms(75)), (half, true));
        let back = Duration::from_secs_f32(DIM.as_secs_f32() * half);
        assert_eq!(fade.level(ms(75) + back), (0., false));
        // Reduce Motion: there at once.
        fade.toward(true, ms(500), true);
        assert_eq!(fade.level(ms(500)), (1., false));
    }
}
