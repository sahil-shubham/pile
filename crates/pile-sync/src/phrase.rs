//! The recovery words: a connection's 32-byte master key written as 24 words from the BIP39
//! English list (`bip39-english.txt`, MIT), so it can go on paper and come back on a new device
//! when every device that held it is gone (`docs/research/recovery-kit.md`).
//!
//! The 256 bits of the key are the words' entropy, followed by the first 8 bits of its SHA-256,
//! 11 bits to a word: BIP39's encoding, without its seed step. The key is the one pile already
//! syncs with, so nothing in the bucket changes. The checksum catches all but 1 in 256 mistakes
//! before anything is asked of the bucket.

use std::sync::LazyLock;

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

/// The 2,048 words, in BIP39's order.
static LIST: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let list: Vec<&str> = include_str!("bip39-english.txt")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(list.len(), 2048, "the BIP39 list has 2,048 words");
    list
});

/// How many words a kit has.
pub const COUNT: usize = 24;

/// The 24 words for `key`.
pub fn words(key: &[u8; 32]) -> [&'static str; COUNT] {
    let mut bits = [0u8; 33];
    bits[..32].copy_from_slice(key);
    bits[32] = Sha256::digest(key)[0];
    std::array::from_fn(|i| LIST[index_at(&bits, i * 11)])
}

/// The 11 bits starting at bit `at` of `bits`, most significant first.
fn index_at(bits: &[u8; 33], at: usize) -> usize {
    (0..11).fold(0, |n, i| {
        let bit = at + i;
        n << 1 | usize::from(bits[bit / 8] >> (7 - bit % 8) & 1)
    })
}

/// The list word `typed` stands for: the word itself, or enough of its start to tell it from
/// the others (four letters always are), in any case. Compared in NFKD, as BIP39 says, so
/// letters typed another way (full-width, say) are the same letters.
pub fn find(typed: &str) -> Option<&'static str> {
    let typed = typed.trim().nfkd().collect::<String>().to_lowercase();
    if let Ok(i) = LIST.binary_search(&typed.as_str()) {
        return Some(LIST[i]);
    }
    if typed.chars().count() < 4 {
        return None;
    }
    let mut starting = LIST.iter().filter(|word| word.starts_with(&typed));
    match (starting.next(), starting.next()) {
        (Some(word), None) => Some(word),
        _ => None,
    }
}

/// The key the words in `text` write. Capitals, commas, line breaks and numbering (`1. legal`,
/// `2) winner`, the kit's `·`) are all fine, and each word may be just its first four letters.
pub fn key(text: &str) -> Result<[u8; 32], PhraseError> {
    let text: String = text.nfkd().collect();
    let typed: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == ',')
        .map(|token| token.trim_matches(|c: char| !c.is_alphabetic()))
        .filter(|token| !token.is_empty())
        .collect();
    if typed.len() != COUNT {
        return Err(PhraseError::Count(typed.len()));
    }
    let mut bits = [0u8; 33];
    for (i, token) in typed.iter().enumerate() {
        let Some(word) = find(token) else {
            return Err(PhraseError::Unknown {
                at: i + 1,
                typed: token.to_lowercase(),
                nearest: nearest(&token.to_lowercase()),
            });
        };
        let index = LIST.binary_search(&word).expect("a found word is in the list");
        for b in 0..11 {
            if index >> (10 - b) & 1 == 1 {
                let bit = i * 11 + b;
                bits[bit / 8] |= 1 << (7 - bit % 8);
            }
        }
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bits[..32]);
    if Sha256::digest(key)[0] != bits[32] {
        return Err(PhraseError::Checksum);
    }
    Ok(key)
}

/// The list word closest to `typed`: fewest letters added, removed or changed.
fn nearest(typed: &str) -> &'static str {
    LIST.iter()
        .min_by_key(|word| distance(typed, word))
        .expect("the list isn't empty")
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + usize::from(ca != cb))
                .min(above + 1)
                .min(row[j] + 1);
            diagonal = above;
        }
    }
    row[b.len()]
}

/// Why words don't make a key, said as the recovery screen says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhraseError {
    /// Not 24 words.
    Count(usize),
    /// Word `at` (from 1) isn't one of the list's; `nearest` is the closest that is.
    Unknown {
        at: usize,
        typed: String,
        nearest: &'static str,
    },
    /// Every word is on the list, but they don't fit together: one is wrong or out of order.
    Checksum,
}

impl std::fmt::Display for PhraseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PhraseError::Count(0) => write!(f, "Type the {COUNT} words from your recovery kit."),
            PhraseError::Count(1) => write!(f, "That's 1 word. Your kit has {COUNT}."),
            PhraseError::Count(n) => write!(f, "That's {n} words. Your kit has {COUNT}."),
            PhraseError::Unknown { at, typed, nearest } => write!(
                f,
                "Word {at}, “{typed}”, isn't one of the kit's words. Did you mean “{nearest}”?"
            ),
            PhraseError::Checksum => f.write_str(
                "These words don't fit together: one is probably wrong or out of order. Check \
                 them against your kit.",
            ),
        }
    }
}

impl std::error::Error for PhraseError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> [u8; 32] {
        std::array::from_fn(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
    }

    /// BIP39's own 256-bit vectors (trezor/python-mnemonic `vectors.json`, entropy only).
    const VECTORS: [(&str, &str); 8] = [
        (
            "0000000000000000000000000000000000000000000000000000000000000000",
            "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art",
        ),
        (
            "7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f",
            "legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth title",
        ),
        (
            "8080808080808080808080808080808080808080808080808080808080808080",
            "letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic bless",
        ),
        (
            "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
            "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo vote",
        ),
        (
            "68a79eaca2324873eacc50cb9c6eca8cc68ea5d936f98787c60c7ebc74e6ce7c",
            "hamster diagram private dutch cause delay private meat slide toddler razor book happy fancy gospel tennis maple dilemma loan word shrug inflict delay length",
        ),
        (
            "9f6a2878b2520799a44ef18bc7df394e7061a224d2c33cd015b157d746869863",
            "panda eyebrow bullet gorilla call smoke muffin taste mesh discover soft ostrich alcohol speed nation flash devote level hobby quick inner drive ghost inside",
        ),
        (
            "066dca1a2bb7e8a1db2832148ce9933eea0f3ac9548d793112d9a95c9407efad",
            "all hour make first leader extend hole alien behind guard gospel lava path output census museum junior mass reopen famous sing advance salt reform",
        ),
        (
            "f585c11aec520db57dd353c69554b21a89b20fb0650966fa0a9d6f74fd989d8f",
            "void come effort suffer camp survey warrior heavy shoot primary clutch crush open amazing screen patrol group space point ten exist slush involve unfold",
        ),
    ];

    #[test]
    fn a_key_is_written_as_bip39_writes_it_and_read_back() {
        for (entropy, phrase) in VECTORS {
            let key = hex(entropy);
            assert_eq!(words(&key).join(" "), phrase);
            assert_eq!(super::key(phrase), Ok(key), "{phrase}");
        }
        for _ in 0..200 {
            let key = crate::Keys::generate().unwrap();
            assert_eq!(super::key(&words(&key).join(" ")), Ok(key));
        }
    }

    /// As people copy them off paper: numbered, in capitals, four letters of each, across
    /// lines, with commas or the kit's dots between.
    #[test]
    fn words_are_read_however_they_were_copied() {
        let key = hex(VECTORS[1].0);
        let numbered = words(&key)
            .iter()
            .enumerate()
            .map(|(i, w)| format!("{}. {}", i + 1, w.to_uppercase()))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(super::key(&numbered), Ok(key));
        let prefixes = words(&key)
            .iter()
            .map(|w| &w[..w.len().min(4)])
            .collect::<Vec<_>>()
            .join(" ,  ");
        assert_eq!(super::key(&format!("  {prefixes}\n")), Ok(key));
        let kit = words(&key)
            .iter()
            .enumerate()
            .map(|(i, w)| format!("{} {w}", i + 1))
            .collect::<Vec<_>>()
            .join(" · ");
        assert_eq!(super::key(&kit), Ok(key));
        // Full-width letters (an East Asian keyboard's) are the same letters in NFKD.
        let wide: String = words(&key)
            .join(" ")
            .chars()
            .map(|c| match c {
                'a'..='z' => char::from_u32(c as u32 - 'a' as u32 + 0xFF41).unwrap(),
                c => c,
            })
            .collect();
        assert_eq!(super::key(&wide), Ok(key));
    }

    #[test]
    fn a_wrong_count_a_misspelling_and_a_swap_are_each_named() {
        let words: Vec<&str> = VECTORS[4].1.split(' ').collect();
        assert_eq!(super::key(&words[..23].join(" ")), Err(PhraseError::Count(23)));
        assert_eq!(
            super::key(&format!("{} zoo", words.join(" "))),
            Err(PhraseError::Count(25))
        );

        let mut misspelt = words.clone();
        misspelt[6] = "privte";
        assert_eq!(
            super::key(&misspelt.join(" ")),
            Err(PhraseError::Unknown {
                at: 7,
                typed: "privte".into(),
                nearest: "private",
            })
        );

        // Two words swapped: each is on the list, but they no longer fit together.
        let mut swapped = words.clone();
        swapped.swap(0, 1);
        assert_eq!(super::key(&swapped.join(" ")), Err(PhraseError::Checksum));
    }
}
