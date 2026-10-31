//! Date formats written as moment.js writes them (`MMM DD, YYYY`), read strictly, the way
//! Obsidian decides a file is a daily note (`moment(name, format, true)`,
//! `docs/research/import-obsidian.md` §4.2). Only the tokens a day's name uses are known; a format
//! with anything else (weeks, hours) isn't a day format, and saying so beats guessing.
//! Month and weekday names are English, as moment's default locale has them.

use jiff::civil::{Date, Weekday};

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    /// `YYYY`: four digits.
    Year4,
    /// `YY`: two digits, 1969–2068 as moment reads them.
    Year2,
    /// `M`: one or two digits.
    Month,
    /// `MM`: two digits.
    Month2,
    /// `MMM`: `Jan`.
    MonthShort,
    /// `MMMM`: `January`.
    MonthLong,
    /// `D`: one or two digits.
    Day,
    /// `DD`: two digits.
    Day2,
    /// `Do`: `1st`.
    DayOrdinal,
    /// `ddd`: `Mon`, which must be the date's weekday.
    WeekdayShort,
    /// `dddd`: `Monday`.
    WeekdayLong,
    Text(String),
}

/// A moment.js day format, ready to read names with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Format {
    source: String,
    tokens: Vec<Token>,
}

impl Format {
    /// Fails with what isn't a day's part (`ww`, `HH`) when the format has it.
    pub fn parse(format: &str) -> Result<Format, String> {
        let mut tokens: Vec<Token> = Vec::new();
        let text = |tokens: &mut Vec<Token>, s: &str| match tokens.last_mut() {
            Some(Token::Text(t)) => t.push_str(s),
            _ => tokens.push(Token::Text(s.to_owned())),
        };
        let chars: Vec<char> = format.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '[' {
                let end = chars[i + 1..]
                    .iter()
                    .position(|&c| c == ']')
                    .map(|p| i + 1 + p)
                    .ok_or_else(|| format!("“{format}” has a “[” without its “]”"))?;
                let literal: String = chars[i + 1..end].iter().collect();
                text(&mut tokens, &literal);
                i = end + 1;
                continue;
            }
            if !c.is_ascii_alphabetic() {
                text(&mut tokens, &c.to_string());
                i += 1;
                continue;
            }
            let run = chars[i..].iter().take_while(|&&d| d == c).count();
            let token = match (c, run) {
                ('D', 1) if chars.get(i + 1) == Some(&'o') => {
                    i += 2;
                    tokens.push(Token::DayOrdinal);
                    continue;
                }
                ('Y', 4) => Token::Year4,
                ('Y', 2) => Token::Year2,
                ('M', 1) => Token::Month,
                ('M', 2) => Token::Month2,
                ('M', 3) => Token::MonthShort,
                ('M', 4) => Token::MonthLong,
                ('D', 1) => Token::Day,
                ('D', 2) => Token::Day2,
                ('d', 3) => Token::WeekdayShort,
                ('d', 4) => Token::WeekdayLong,
                _ => {
                    let part: String = chars[i..i + run].iter().collect();
                    return Err(format!("“{format}” isn't a day format (it has “{part}”)"));
                }
            };
            tokens.push(token);
            i += run;
        }
        let has = |t: &[Token]| tokens.iter().any(|x| t.contains(x));
        if !has(&[Token::Year4, Token::Year2])
            || !has(&[Token::Month, Token::Month2, Token::MonthShort, Token::MonthLong])
            || !has(&[Token::Day, Token::Day2, Token::DayOrdinal])
        {
            return Err(format!(
                "“{format}” isn't a day format (it needs a year, a month and a day)"
            ));
        }
        Ok(Format {
            source: format.to_owned(),
            tokens,
        })
    }

    /// The format as written.
    pub fn as_str(&self) -> &str {
        &self.source
    }

    /// The same format with its padding loosened (`D` for `DD`, `M` for `MM`): `Nov 6, 2023` for
    /// `MMM DD, YYYY`.
    pub fn loosened(&self) -> Format {
        let tokens = self
            .tokens
            .iter()
            .map(|t| match t {
                Token::Day2 => Token::Day,
                Token::Month2 => Token::Month,
                t => t.clone(),
            })
            .collect();
        let source = self.source.replace("DD", "D").replace("MM", "M");
        // `MMMM` and `MMM` mustn't lose letters: only the numeric tokens changed.
        let source = if self.tokens.contains(&Token::MonthShort) || self.tokens.contains(&Token::MonthLong) {
            self.source.replace("DD", "D")
        } else {
            source
        };
        Format { source, tokens }
    }

    /// The date `name` is in this format, read strictly: every character accounted for, the
    /// padding as written, a real date, and a weekday that is that date's.
    pub fn read(&self, name: &str) -> Option<Date> {
        let mut parts = Parts::default();
        if !read_from(&self.tokens, name, &mut parts) {
            return None;
        }
        parts.date()
    }

    /// `date` written in this format.
    pub fn write(&self, date: Date) -> String {
        let mut out = String::new();
        for token in &self.tokens {
            match token {
                Token::Year4 => out.push_str(&format!("{:04}", date.year())),
                Token::Year2 => out.push_str(&format!("{:02}", date.year().rem_euclid(100))),
                Token::Month => out.push_str(&date.month().to_string()),
                Token::Month2 => out.push_str(&format!("{:02}", date.month())),
                Token::MonthShort => out.push_str(&MONTHS[date.month() as usize - 1][..3]),
                Token::MonthLong => out.push_str(MONTHS[date.month() as usize - 1]),
                Token::Day => out.push_str(&date.day().to_string()),
                Token::Day2 => out.push_str(&format!("{:02}", date.day())),
                Token::DayOrdinal => {
                    let d = date.day();
                    let suffix = match (d % 10, d % 100) {
                        (_, 11..=13) => "th",
                        (1, _) => "st",
                        (2, _) => "nd",
                        (3, _) => "rd",
                        _ => "th",
                    };
                    out.push_str(&format!("{d}{suffix}"));
                }
                Token::WeekdayShort => out.push_str(&weekday_name(date.weekday())[..3]),
                Token::WeekdayLong => out.push_str(weekday_name(date.weekday())),
                Token::Text(t) => out.push_str(t),
            }
        }
        out
    }
}

fn weekday_name(day: Weekday) -> &'static str {
    WEEKDAYS[day.to_sunday_zero_offset() as usize]
}

#[derive(Clone, Copy, Default)]
struct Parts {
    year: Option<i16>,
    month: Option<i8>,
    day: Option<i8>,
    weekday: Option<usize>,
}

impl Parts {
    fn date(self) -> Option<Date> {
        let date = Date::new(self.year?, self.month?, self.day?).ok()?;
        match self.weekday {
            Some(w) if w != date.weekday().to_sunday_zero_offset() as usize => None,
            _ => Some(date),
        }
    }
}

/// Reads `tokens` from `s`, all of it, trying the shorter reading of a one-or-two-digit token
/// when the longer one leaves the rest unreadable.
fn read_from(tokens: &[Token], s: &str, parts: &mut Parts) -> bool {
    let Some((token, rest)) = tokens.split_first() else {
        return s.is_empty();
    };
    let digits = |n: usize| -> Option<(u32, &str)> {
        let head = s.get(..n)?;
        head.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| head.parse().ok().map(|v| (v, &s[n..])))
            .flatten()
    };
    let mut attempt = |value: Option<(u32, &str)>, set: &dyn Fn(&mut Parts, u32) -> bool| -> bool {
        let Some((v, after)) = value else {
            return false;
        };
        let mut next = *parts;
        if !set(&mut next, v) {
            return false;
        }
        if read_from(rest, after, &mut next) {
            *parts = next;
            return true;
        }
        false
    };
    let set_month = |p: &mut Parts, v: u32| {
        p.month = Some(v as i8);
        (1..=12).contains(&v)
    };
    let set_day = |p: &mut Parts, v: u32| {
        p.day = Some(v as i8);
        (1..=31).contains(&v)
    };
    match token {
        Token::Year4 => attempt(digits(4), &|p, v| {
            p.year = Some(v as i16);
            true
        }),
        Token::Year2 => attempt(digits(2), &|p, v| {
            p.year = Some(if v > 68 { 1900 + v } else { 2000 + v } as i16);
            true
        }),
        Token::Month2 => attempt(digits(2), &set_month),
        Token::Day2 => attempt(digits(2), &set_day),
        Token::Month => attempt(digits(2), &set_month) || attempt(digits(1), &set_month),
        Token::Day => attempt(digits(2), &set_day) || attempt(digits(1), &set_day),
        Token::DayOrdinal => {
            for n in [2, 1] {
                if let Some((v, after)) = digits(n) {
                    for suffix in ["st", "nd", "rd", "th"] {
                        if let Some(after) = strip_prefix_ci(after, suffix)
                            && attempt(Some((v, after)), &set_day)
                        {
                            return true;
                        }
                    }
                }
            }
            false
        }
        Token::MonthShort | Token::MonthLong => {
            for (i, name) in MONTHS.iter().enumerate() {
                let name = if *token == Token::MonthShort { &name[..3] } else { name };
                if let Some(after) = strip_prefix_ci(s, name)
                    && attempt(Some((i as u32 + 1, after)), &set_month)
                {
                    return true;
                }
            }
            false
        }
        Token::WeekdayShort | Token::WeekdayLong => {
            for (i, name) in WEEKDAYS.iter().enumerate() {
                let name = if *token == Token::WeekdayShort { &name[..3] } else { name };
                if let Some(after) = strip_prefix_ci(s, name)
                    && attempt(Some((i as u32, after)), &|p, v| {
                        p.weekday = Some(v as usize);
                        true
                    })
                {
                    return true;
                }
            }
            false
        }
        Token::Text(t) => match s.strip_prefix(t.as_str()) {
            Some(after) => read_from(rest, after, parts),
            None => false,
        },
    }
}

/// `s` without `prefix`, ignoring ASCII case (moment matches month names case-insensitively).
fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &s[prefix.len()..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn read(format: &str, name: &str) -> Option<Date> {
        Format::parse(format).unwrap().read(name)
    }

    #[test]
    fn reads_names_as_moment_reads_them_strictly() {
        let oct1 = Some(date(2024, 10, 1));
        assert_eq!(read("MMM DD, YYYY", "Oct 01, 2024"), oct1);
        assert_eq!(read("MMM DD, YYYY", "oct 01, 2024"), oct1, "names in any case");
        // Sahil's two odd names: not this format, strictly.
        assert_eq!(read("MMM DD, YYYY", "Nov 6, 2023"), None);
        assert_eq!(read("MMM D, YYYY", "Nov 6, 2023"), Some(date(2023, 11, 6)));
        assert_eq!(read("YYYY-MM-DD", "2024-10-01"), oct1);
        assert_eq!(read("YYYY-MM-DD", "2024-10-01 notes"), None, "every character");
        assert_eq!(read("YYYY-MM-DD", "2024-1-01"), None, "padding as written");
        assert_eq!(read("YYYY-MM-DD", "2024-02-30"), None, "a real date");
        assert_eq!(read("YYYY/MM/YYYY-MM-DD", "2024/10/2024-10-01"), oct1);
        assert_eq!(read("YYYY/MMMM/YYYY-MMM-DD", "2023/January/2023-Jan-01"), Some(date(2023, 1, 1)));
        assert_eq!(read("MMM Do, YYYY", "Oct 1st, 2024"), oct1);
        assert_eq!(read("MMMM Do, YYYY", "October 22nd, 2024"), Some(date(2024, 10, 22)));
        assert_eq!(read("dddd, MMMM D, YYYY", "Tuesday, October 1, 2024"), oct1);
        assert_eq!(read("dddd, MMMM D, YYYY", "Monday, October 1, 2024"), None, "the weekday must fit");
        assert_eq!(read("YY.MM.DD", "24.10.01"), oct1);
        assert_eq!(read("[Day] YYYY-MM-DD", "Day 2024-10-01"), oct1);
        assert_eq!(read("D.M.YYYY", "1.10.2024"), oct1);
        assert_eq!(read("D.M.YYYY", "11.1.2024"), Some(date(2024, 1, 11)));
    }

    #[test]
    fn only_a_days_parts_make_a_day_format() {
        assert!(Format::parse("gggg-[W]ww").is_err());
        assert!(Format::parse("YYYY-MM-DD HH:mm").is_err());
        assert!(Format::parse("YYYY-MM").is_err(), "a month note");
        assert!(Format::parse("YYYY-[Q]Q").is_err());
        assert!(Format::parse("YYYY-MM-DD").is_ok());
    }

    #[test]
    fn writes_what_it_reads() {
        for format in ["MMM DD, YYYY", "YYYY/MM/YYYY-MM-DD", "MMMM Do, YYYY", "ddd YY.M.D"] {
            let f = Format::parse(format).unwrap();
            for d in [date(2024, 10, 1), date(2023, 1, 11), date(1999, 12, 31)] {
                assert_eq!(f.read(&f.write(d)), Some(d), "{format}");
            }
        }
        assert_eq!(Format::parse("MMM DD, YYYY").unwrap().loosened().as_str(), "MMM D, YYYY");
        assert_eq!(Format::parse("YYYY-MM-DD").unwrap().loosened().as_str(), "YYYY-M-D");
    }
}
