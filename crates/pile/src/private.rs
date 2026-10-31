//! Private mode (View → Private Mode, ⌃⌘P): every word on screen is shown as a made-up word of the
//! same shape, so pile can be shown, and screenshots shared, without anyone reading real notes. The
//! page still looks used: the same lengths, capitals, punctuation, Markdown and styling.
//!
//! Only what's shown changes; the document, the log, saves, copy, the agent and sync see the real
//! text. The made-up text keeps every character's UTF-8 length and position, so an offset into what's
//! shown is the same offset into the text: the page's editor shapes it in place of each line
//! (`transform`, pile-editor's display transform), the picker's field through gpui-base's
//! `DisplayTransform`, and nothing that maps carets, selections or clicks changes.
//!
//! What can't be worked out from a screenshot: the words. Each word's replacement is BLAKE3 in its
//! keyed mode over the word and the word before it, with a 256-bit key from the system's secure random
//! source, made each time the mode is turned on and kept only in memory. Without the key nothing maps
//! back, and knowing what some words say doesn't reveal the key or any other word. Because the word
//! before takes part, a common word comes out differently in different places, so counting words gives
//! nothing away. What does show: word lengths, capitals, punctuation and emoji, the page's structure and
//! highlight colours. Two screenshots taken without turning the mode off share a key.

use std::rc::Rc;

use gpui_kit::base::input::DisplayTransform;
use gpui_kit::{App, Global, SharedString};

/// The key while the mode is on.
struct PrivateMode(Option<Rc<[u8; 32]>>);
impl Global for PrivateMode {}

pub fn is_on(cx: &App) -> bool {
    cx.try_global::<PrivateMode>()
        .is_some_and(|mode| mode.0.is_some())
}

/// Turns the mode on with a new key, or off; every window redraws. The first time it turns on in a
/// pile, the window in front says what it does (`welcome::explain_private`), as Focus Mode does.
pub fn toggle(cx: &mut App) {
    let key = if is_on(cx) {
        None
    } else {
        let mut key = [0u8; 32];
        if let Err(error) = getrandom::getrandom(&mut key) {
            eprintln!("pile: no random key for private mode: {error}");
            return;
        }
        Some(Rc::new(key))
    };
    let transform = key.clone().map(|key| -> Rc<dyn Fn(&str) -> String> {
        Rc::new(move |text: &str| disguise(text, &key))
    });
    cx.set_global(PrivateMode(key));
    cx.set_global(DisplayTransform(transform));
    crate::set_menus(cx);
    crate::windows::retitle(cx);
    cx.refresh_windows();
    if is_on(cx)
        && let Some(text) = crate::welcome::explain_private(cx)
    {
        crate::welcome::say_in_front(text, cx);
    }
}

/// `text` as it's shown: made up while the mode is on.
pub fn shown(text: &str, cx: &App) -> SharedString {
    match cx.try_global::<PrivateMode>().and_then(|m| m.0.as_deref()) {
        Some(key) => disguise(text, key).into(),
        None => SharedString::from(text.to_owned()),
    }
}

/// What the page's editor shapes in place of its text: the made-up words while the mode is on.
pub fn transform(cx: &App) -> Option<pile_editor::DisplayTransform> {
    cx.try_global::<DisplayTransform>().and_then(|t| t.0.clone())
}

/// Words kept as they are: they say nothing about a note, and keep links looking like links and
/// file names like file names.
const KEPT: [&str; 4] = ["http", "https", "www", "md"];

/// `text` with every word replaced by a made-up word of the same shape (module docs). The result has
/// the same length, and a character boundary at every byte where `text` has one.
pub fn disguise(text: &str, key: &[u8; 32]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut before = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let word_len = rest
            .char_indices()
            .find(|(_, c)| !c.is_alphanumeric())
            .map_or(rest.len(), |(i, _)| i);
        if word_len == 0 {
            let c = rest.chars().next().unwrap_or_default();
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let (word, after) = rest.split_at(word_len);
        let lower = word.to_lowercase();
        let single_letter = word.chars().count() == 1 && word.chars().all(char::is_alphabetic);
        if single_letter || KEPT.contains(&lower.as_str()) {
            out.push_str(word);
        } else {
            made_up(word, &lower, &before, key, &mut out);
        }
        before = lower;
        rest = after;
    }
    debug_assert_eq!(out.len(), text.len());
    out
}

/// Appends the made-up word for `word` (after `before`) to `out`.
fn made_up(word: &str, lower: &str, before: &str, key: &[u8; 32], out: &mut String) {
    let mut hasher = blake3::Hasher::new_keyed(key);
    hasher.update(b"pile private mode 1\0");
    hasher.update(before.as_bytes());
    hasher.update(b"\0");
    hasher.update(lower.as_bytes());
    let mut bytes = Bytes::new(hasher.finalize_xof());
    let mut letters = Letters::default();
    for c in word.chars() {
        if c.is_ascii_alphabetic() {
            let letter = letters.next(&mut bytes);
            out.push(if c.is_ascii_uppercase() {
                letter.to_ascii_uppercase()
            } else {
                letter
            });
        } else if c.is_ascii_digit() {
            out.push(char::from(b'0' + bytes.next() % 10));
        } else {
            out.push(same_kind(c, &mut bytes));
        }
    }
}

/// Letters that read like a language: consonants and vowels taking turns, mostly, weighted roughly as
/// English uses them.
#[derive(Default)]
struct Letters {
    consonants: u8,
    vowels: u8,
}

const CONSONANTS: &[u8; 32] = b"ttnnssrrhhllddccmmffppggwwyybbvk";
const VOWELS: &[u8; 16] = b"eeeeeaaaoooiiiuu";

impl Letters {
    fn next(&mut self, bytes: &mut Bytes) -> char {
        let roll = bytes.next();
        let vowel = match (self.consonants, self.vowels) {
            (0, 0) => roll < 64,
            (2.., _) => true,
            (_, 2..) => false,
            (1, _) => roll < 218,
            (_, _) => roll < 52,
        };
        let pick = bytes.next();
        if vowel {
            self.vowels += 1;
            self.consonants = 0;
            char::from(VOWELS[usize::from(pick & 15)])
        } else {
            self.consonants += 1;
            self.vowels = 0;
            char::from(CONSONANTS[usize::from(pick & 31)])
        }
    }
}

/// Another character like `c`: from the same block of 256 code points, with the same UTF-8 length,
/// case and kind (letter or number), so it's the same script and width. `c` itself if the block has
/// no other.
fn same_kind(c: char, bytes: &mut Bytes) -> char {
    let code = u32::from(c);
    // Latin-1's letters sit in the upper half of the first block; the lower half is ASCII.
    let (base, span) = if code < 0x100 {
        (0x80, 0x80)
    } else {
        (code & !0xFF, 0x100)
    };
    let start = u32::from(bytes.next()) | u32::from(bytes.next()) << 8;
    (0..span)
        .filter_map(|i| char::from_u32(base + (start + i) % span))
        .find(|&other| {
            other != c
                && other.len_utf8() == c.len_utf8()
                && other.is_alphabetic() == c.is_alphabetic()
                && other.is_numeric() == c.is_numeric()
                && other.is_uppercase() == c.is_uppercase()
                && other.is_lowercase() == c.is_lowercase()
        })
        .unwrap_or(c)
}

/// The keyed hash's output, read a byte at a time.
struct Bytes {
    reader: blake3::OutputReader,
    buffer: [u8; 64],
    at: usize,
}

impl Bytes {
    fn new(reader: blake3::OutputReader) -> Self {
        Bytes {
            reader,
            buffer: [0; 64],
            at: 64,
        }
    }

    fn next(&mut self) -> u8 {
        if self.at == self.buffer.len() {
            self.reader.fill(&mut self.buffer);
            self.at = 0;
        }
        self.at += 1;
        self.buffer[self.at - 1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7; 32];
    const OTHER: [u8; 32] = [8; 32];

    fn boundaries(s: &str) -> Vec<usize> {
        s.char_indices().map(|(i, _)| i).collect()
    }

    #[test]
    fn what_is_shown_has_the_texts_shape() {
        let text = "## Fundraise plan\n- [x] Call Ana about the **$3M** round, 2026-10-23 🎉\n\
                    > café crème · Привет мир · 東京の会議 · https://example.com/a?b=1 ==done==";
        let shown = disguise(text, &KEY);
        assert_eq!(shown.len(), text.len());
        assert_eq!(boundaries(&shown), boundaries(text), "{shown}");
        for (a, b) in text.chars().zip(shown.chars()) {
            assert_eq!(a.is_uppercase(), b.is_uppercase(), "{a} → {b}");
            assert_eq!(a.is_lowercase(), b.is_lowercase(), "{a} → {b}");
            assert_eq!(a.is_ascii_digit(), b.is_ascii_digit(), "{a} → {b}");
            assert_eq!(a.is_alphanumeric(), b.is_alphanumeric(), "{a} → {b}");
            if !a.is_alphanumeric() {
                assert_eq!(a, b, "punctuation, syntax and emoji stay");
            }
        }
        assert!(shown.starts_with("## "));
        assert!(shown.contains("- [x] "), "single letters stay: {shown}");
        assert!(shown.contains("https://"), "{shown}");
    }

    #[test]
    fn no_word_of_the_text_is_shown() {
        let text = "Fundraise plan: call Ana about the round, then Priya about the numbers slide";
        let shown = disguise(text, &KEY);
        for word in text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() >= 3)
        {
            assert!(
                !shown
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|w| w.eq_ignore_ascii_case(word)),
                "{word} in {shown}"
            );
        }
    }

    #[test]
    fn numbers_are_made_up_too() {
        let shown = disguise("raise 3 or 4, close by 2026", &KEY);
        assert_ne!(&shown[6..7], "3");
        assert_ne!(&shown[23..], "2026");
    }

    #[test]
    fn the_same_text_shows_the_same_until_the_key_changes() {
        let text = "Morning pages with Ana";
        assert_eq!(disguise(text, &KEY), disguise(text, &KEY));
        assert_ne!(disguise(text, &KEY), disguise(text, &OTHER));
    }

    #[test]
    fn a_word_comes_out_differently_after_different_words() {
        // "the" after three different words: counting made-up words can't find it.
        let shown = disguise("call the bank, read the deck, book the flights", &KEY);
        let words: Vec<&str> = shown.split(|c: char| !c.is_alphanumeric()).collect();
        let thes = [words[1], words[5], words[9]];
        assert!(
            thes[0] != thes[1] || thes[1] != thes[2],
            "{thes:?} in {shown}"
        );
    }
}
