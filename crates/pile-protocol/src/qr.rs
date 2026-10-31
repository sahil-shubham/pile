//! An invite as a QR code in a terminal, for a phone's camera: medium error correction, black
//! on white whatever the terminal's colours (two modules per character cell, `▀` with the top
//! module as foreground and the bottom as background), with the four-module quiet zone the
//! standard asks for.

use qrcodegen::{QrCode, QrCodeEcc, QrSegment, Version};

/// The code's QR modules, row by row (`true` dark), without the quiet zone, for drawing it on
/// screen; `None` if it won't fit version 8-M.
pub fn modules(code: &str) -> Option<Vec<Vec<bool>>> {
    let qr = QrCode::encode_segments_advanced(&QrSegment::make_segments(code), QrCodeEcc::Medium, Version::MIN, Version::new(8), None, false).ok()?;
    let size = qr.size();
    Some((0..size).map(|y| (0..size).map(|x| qr.get_module(x, y)).collect()).collect())
}

/// The code's QR version and its lines for a terminal; `None` if it won't fit version 8-M
/// (`invite::MAX_TEXT`).
pub fn terminal(code: &str) -> Option<(u8, String)> {
    let segments = QrSegment::make_segments(code);
    let qr = QrCode::encode_segments_advanced(
        &segments,
        QrCodeEcc::Medium,
        Version::MIN,
        Version::new(8),
        None,
        false,
    )
    .ok()?;
    const QUIET: i32 = 4;
    let size = qr.size();
    let dark = |x: i32, y: i32| qr.get_module(x, y);
    let colour = |d: bool| if d { 16 } else { 231 };
    let mut out = String::new();
    let mut y = -QUIET;
    while y < size + QUIET {
        for x in -QUIET..size + QUIET {
            out.push_str(&format!(
                "\x1b[38;5;{};48;5;{}m▀",
                colour(dark(x, y)),
                colour(dark(x, y + 1))
            ));
        }
        out.push_str("\x1b[0m\n");
        y += 2;
    }
    Some((qr.version().value(), out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invite::{Invite, MAX_SERVER};

    #[test]
    fn the_longest_invite_fits_version_8_and_draws_two_modules_a_line() {
        let invite = Invite {
            flags: 0,
            id: [1; 16],
            secret: [2; 16],
            server: format!("https://{}", "a".repeat(MAX_SERVER - 8)),
        };
        let (version, text) = terminal(&invite.code()).unwrap();
        assert!(version <= 8, "version {version}");
        let side = 17 + 4 * i32::from(version) + 8;
        assert_eq!(text.lines().count() as i32, (side + 1) / 2);
        assert_eq!(text.lines().next().unwrap().matches('▀').count() as i32, side);
        assert!(terminal(&"x".repeat(400)).is_none());
    }
}
