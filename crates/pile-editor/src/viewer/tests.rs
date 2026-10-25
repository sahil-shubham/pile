//! The viewer's geometry (`Zoom`): fit, zoom around the pointer, the pan held inside the view, fit and 100 %.

use gpui::{point, size};

use super::{MARGIN, MAX_SCALE, Zoom};

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// The image's point (in its own points at 100 %) under the view's point `at`.
fn image_point(z: &Zoom, at: gpui::Point<f32>) -> (f32, f32) {
    let (o, _) = z.bounds();
    ((at.x - o.x) / z.scale, (at.y - o.y) / z.scale)
}

#[test]
fn an_image_opens_whole_in_the_view_centred_and_never_larger_than_its_own_size() {
    // A Retina screenshot, 2880 × 1800 pixels at 144 dpi: 1440 × 900 points.
    let z = Zoom::new(size(1440., 900.), size(1000., 800.));
    let fit = ((1000. - 2. * MARGIN) / 1440.).min((800. - 2. * MARGIN) / 900.);
    assert!(close(z.scale, fit) && z.fitted && z.is_fit());
    let (o, s) = z.bounds();
    assert!(close(o.x + s.width / 2., 500.) && close(o.y + s.height / 2., 400.), "centred");
    assert!(s.width <= 1000. - 2. * MARGIN + 1e-3 && s.height <= 800. - 2. * MARGIN + 1e-3, "inside the margin");

    let small = Zoom::new(size(200., 100.), size(1000., 800.));
    assert_eq!(small.scale, 1.0, "a small image shows at 100 %, not blown up");
}

#[test]
fn zooming_keeps_the_point_under_the_pointer_where_it_is() {
    let mut z = Zoom::new(size(1440., 900.), size(1000., 800.));
    let at = point(400., 300.);
    let before = image_point(&z, at);
    z.zoom_at(2.0, at);
    let after = image_point(&z, at);
    assert!(close(before.0, after.0) && close(before.1, after.1), "{before:?} → {after:?}");
    assert!(!z.fitted);
    // And back out by the same factor: fit again, centred.
    z.zoom_at(0.5, at);
    assert!(z.is_fit() && z.fitted);
    assert_eq!(z.offset, point(0., 0.));
}

#[test]
fn zoom_runs_from_fit_to_its_maximum() {
    let mut z = Zoom::new(size(1440., 900.), size(1000., 800.));
    let fit = z.scale;
    z.zoom_at(0.1, point(500., 400.));
    assert_eq!(z.scale, fit, "never smaller than fit");
    z.zoom_at(1000., point(500., 400.));
    assert_eq!(z.scale, MAX_SCALE);
    assert_eq!(z.percent(), 1600);
}

#[test]
fn the_pan_never_takes_an_edge_inside_the_view_and_a_smaller_axis_stays_centred() {
    let mut z = Zoom::new(size(1440., 900.), size(1000., 800.));
    z.pan(point(300., 300.));
    assert_eq!(z.offset, point(0., 0.), "at fit there's nothing to pan");

    z.zoom_at(1.0 / z.scale, point(500., 400.));
    assert_eq!(z.scale, 1.0);
    z.pan(point(10_000., -10_000.));
    let (o, s) = z.bounds();
    assert!(close(o.x, 0.), "the left edge stops at the view's: {o:?}");
    assert!(close(o.y + s.height, 800.), "the bottom edge stops at the view's: {o:?}");

    // A wide image at 100 % in a tall view: taller than the view across, centred down.
    let mut wide = Zoom::new(size(2000., 300.), size(800., 1000.));
    wide.zoom_at(1.0 / wide.scale, point(400., 500.));
    wide.pan(point(-50., 200.));
    assert!(close(wide.offset.y, 0.), "shorter than the view: centred");
    assert!(close(wide.offset.x, -50.));
}

#[test]
fn double_click_goes_from_fit_to_100_percent_around_the_pointer_and_back() {
    let mut z = Zoom::new(size(1440., 900.), size(1000., 800.));
    let at = point(450., 380.);
    let before = image_point(&z, at);
    z.toggle(at);
    assert_eq!(z.scale, 1.0);
    let after = image_point(&z, at);
    assert!(close(before.0, after.0) && close(before.1, after.1), "{before:?} → {after:?}");
    z.toggle(at);
    assert!(z.is_fit() && z.fitted);
    assert_eq!(z.offset, point(0., 0.));
    // From any other zoom, back to fit.
    z.zoom_at(3.0, at);
    z.toggle(at);
    assert!(z.is_fit());
}

#[test]
fn a_resized_view_refits_an_image_at_fit_and_keeps_a_zoomed_one() {
    let mut z = Zoom::new(size(1440., 900.), size(1000., 800.));
    z.resize(size(600., 500.));
    assert!(z.is_fit() && z.scale < 0.5);
    z.zoom_at(4.0, point(300., 250.));
    let scale = z.scale;
    z.resize(size(1200., 900.));
    assert_eq!(z.scale, scale, "zoomed: the scale stays");
    assert!(!z.fitted);
}
