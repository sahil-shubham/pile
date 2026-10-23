//! Highlight colours, as other Markdown tools write them: `==text==` (Obsidian, Typora, Bear) is yellow, and
//! `<mark style="background: #RRGGBBAA;">text</mark>` (Obsidian's Highlightr plugin) is any colour, read as the
//! nearest of Highlightr's named ones (D8).

/// A highlighter colour, by name. The editor draws each as a tint that suits the page's appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Colour {
    Yellow,
    Green,
    Blue,
    Pink,
    Purple,
    Red,
    Orange,
    Cyan,
    Grey,
}

impl Colour {
    pub const ALL: [Colour; 9] = [
        Colour::Yellow,
        Colour::Green,
        Colour::Blue,
        Colour::Pink,
        Colour::Purple,
        Colour::Red,
        Colour::Orange,
        Colour::Cyan,
        Colour::Grey,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Colour::Yellow => "Yellow",
            Colour::Green => "Green",
            Colour::Blue => "Blue",
            Colour::Pink => "Pink",
            Colour::Purple => "Purple",
            Colour::Red => "Red",
            Colour::Orange => "Orange",
            Colour::Cyan => "Cyan",
            Colour::Grey => "Grey",
        }
    }

    /// Highlightr's colour, as `0xRRGGBB` (it writes them with `A6`, 65% opaque).
    pub fn rgb(self) -> u32 {
        match self {
            Colour::Yellow => 0xFFF3A3,
            Colour::Green => 0xBBFABB,
            Colour::Blue => 0xADCCFF,
            Colour::Pink => 0xFFB8EB,
            Colour::Purple => 0xD2B3FF,
            Colour::Red => 0xFF5582,
            Colour::Orange => 0xFFB86C,
            Colour::Cyan => 0xABF7F7,
            Colour::Grey => 0xCACFD9,
        }
    }

    /// The named colour nearest `rgb`, so any colour another tool wrote is drawn as one of these.
    pub fn nearest(rgb: u32) -> Colour {
        let channels = |c: u32| [(c >> 16) as i32 & 0xFF, (c >> 8) as i32 & 0xFF, c as i32 & 0xFF];
        let want = channels(rgb);
        Colour::ALL
            .into_iter()
            .min_by_key(|c| {
                let have = channels(c.rgb());
                have.iter().zip(want).map(|(h, w)| (h - w).pow(2)).sum::<i32>()
            })
            .unwrap_or(Colour::Yellow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_snaps_any_colour_to_a_named_one() {
        for colour in Colour::ALL {
            assert_eq!(Colour::nearest(colour.rgb()), colour);
        }
        // pile's cases (`crates/pile/src/highlight.rs`): pastel colours another tool wrote.
        assert_eq!(Colour::nearest(0xFFF0A0), Colour::Yellow);
        assert_eq!(Colour::nearest(0xA0F0A0), Colour::Green);
        assert_eq!(Colour::nearest(0xCCCCDD), Colour::Grey);
    }
}
