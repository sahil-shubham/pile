//! The week strip (look.md §20): on a day page, or one of its stems, the title bar shows that
//! day's week, Monday to Sunday, instead of the title. Each day is a label to click, on the line
//! the title and the window buttons are on, with a dot under it per note that day has. The strip
//! is dim until the pointer is over it, so it reads as the quiet title it replaces, and it fades
//! between the two rather than switching; the open note's day sits in a tinted chip, today's
//! label is in the accent whichever day is open, and the open note's own dot is the accent. The
//! full date stays the window's title (Window menu, Mission Control).
//!
//! Mac only. On the iPhone the week takes the top bar's whole width in Iosevka and more in Menlo
//! (the phone's fallback), each day narrower than a finger, and a phone has no pointer to
//! brighten it: its top bar keeps the date.
//!
//! A day's notes are its page, once it exists (pile makes it on the first keystroke), and its
//! stems (`days/2026-10-14.work.md`, a stem's stems too; `docs/PLAN-stems.md`). Each dot is one
//! of them, in a fixed order: the page, then the stems by name, each stem's own stems right after
//! it (`trip`, `trip.packing`, `trip-x`), letters compared ignoring case as the Mac's file system
//! does. They're listed from one reading of `days/`, names only, whenever a day page or stem is
//! shown, a stem is made, or the window comes back to the front; the open day's page counts as
//! soon as it has writing.

use std::cell::Cell;
use std::cmp::Ordering;
use std::path::Path;

use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Div, FontWeight, MouseButton, Pixels, SharedString, Stateful, Window, div,
    px,
};
use jiff::Span;
use jiff::Timestamp;
use jiff::civil::Date;
use pile_core::pile::day_of;
use pile_core::time::{now, timestamp};

use super::fade::{Fade, mix};
use super::{Pad, Shown};
use crate::style::Style;

/// The most dots a day shows: four mean four notes or more.
const MOST_DOTS: usize = 4;
/// Inside a day's label, left and right; between two days.
const DAY_PADDING: Pixels = px(6.);
const DAY_GAP: Pixels = px(2.);
/// A day's label is one line this tall. Its box (the open day's chip, what a click hits) has
/// `ABOVE` over the line and `BELOW` under the dots, even around the letters and the dots: the
/// line keeps 2.5 pt above its letters' tops.
const LABEL_LINE: Pixels = px(15.);
const ABOVE: Pixels = px(1.5);
const BELOW: Pixels = px(4.);
/// A dot's size, and between the label's line and the dots and between two dots.
const DOT: Pixels = px(3.);
const DOT_GAP: Pixels = px(2.);

/// The strip's state in a window: the week listed, and how bright it is.
#[derive(Default)]
pub(super) struct Strip {
    week: Option<Week>,
    fade: Fade,
    /// How many times a week has been listed: the title bar is drawn again after each.
    listed: u64,
    /// When the day the strip marks as today ends (set as it's drawn).
    until: Cell<Option<Timestamp>>,
}

/// What the strip shows, as far as drawing it again goes (`Pad::strip_state`).
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct StripState {
    listed: u64,
    fade: Fade,
    /// The open day's page has writing but isn't listed yet: it has a dot all the same.
    writing: bool,
    /// The day marked as today is over.
    passed: bool,
}

/// The week of the note shown, as last listed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Week {
    monday: Date,
    /// Each day's notes by file name, Monday first, in dot order (`order`).
    notes: [Vec<String>; 7],
}

impl Week {
    /// The week holding `date`, its notes listed from `days` (the pile's `days/`).
    fn list(days: &Path, date: Date) -> Week {
        let monday = monday_of(date);
        let mut week = Week {
            monday,
            notes: Default::default(),
        };
        let Ok(entries) = std::fs::read_dir(days) else {
            return week;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if let Some((day, _)) = note_of(name)
                && let Some(i) = index_in(monday, day)
                && !entry.file_type().is_ok_and(|t| t.is_dir())
            {
                week.notes[i].push(name.to_owned());
            }
        }
        for notes in &mut week.notes {
            notes.sort_by(|a, b| order(a, b));
        }
        week
    }

    fn days(&self) -> impl Iterator<Item = Date> {
        let monday = self.monday;
        (0..7).map(move |i| monday.checked_add(Span::new().days(i)).unwrap_or(monday))
    }
}

/// The Monday of `date`'s week.
fn monday_of(date: Date) -> Date {
    let back = i64::from(date.weekday().to_monday_zero_offset());
    date.checked_sub(Span::new().days(back)).unwrap_or(date)
}

/// Where `day` falls in the week from `monday`, if it does.
fn index_in(monday: Date, day: Date) -> Option<usize> {
    let days = monday.until(day).ok()?.get_days();
    usize::try_from(days).ok().filter(|i| *i < 7)
}

/// The day a file in `days/` is a note of, and whether it's that day's page: `2026-10-14.md` is
/// the page, `2026-10-14.work.md` a stem, `2026-10-14.work.agenda.md` a stem's stem.
pub(crate) fn note_of(name: &str) -> Option<(Date, bool)> {
    let rest = name.strip_suffix(".md")?;
    let (date, stem) = rest.split_at_checked(10)?;
    let page = stem.is_empty();
    if !page && (stem.len() < 2 || !stem.starts_with('.')) {
        return None;
    }
    Some((date.parse().ok()?, page))
}

/// A stem's own name as its title says it after its day, a stem's stem after its parent:
/// `2026-10-14.work.md` is "work", `2026-10-14.trip.packing.md` "trip › packing". `None` for a
/// day's page or a name `note_of` doesn't take.
pub(crate) fn stem_name(name: &str) -> Option<String> {
    let (_, page) = note_of(name)?;
    if page {
        return None;
    }
    let stem = &name["2026-10-14.".len()..name.len() - ".md".len()];
    Some(stem.split('.').collect::<Vec<_>>().join(" › "))
}

/// The order of one day's notes (names `note_of` takes): the page, then the stems by the parts
/// of their names, so each stem's own stems follow it; case aside, as the Mac's file system
/// names them.
pub(crate) fn order(a: &str, b: &str) -> Ordering {
    let parts = |name: &str| -> Vec<String> {
        let stem = &name[10..name.len() - ".md".len()];
        stem.split('.').skip(1).map(str::to_lowercase).collect()
    };
    parts(a).cmp(&parts(b)).then_with(|| a.cmp(b))
}

/// What a day's label says: "Thu 29", and "Sun 1 Nov" for a month's first day that isn't the
/// week's first, so a week across two months says where the new one starts.
fn label(date: Date, first: bool) -> String {
    if date.day() == 1 && !first {
        date.strftime("%a %-d %b").to_string()
    } else {
        date.strftime("%a %-d").to_string()
    }
}

impl Pad {
    /// The note shown, if it's a note of a day in the main window: its day and file name.
    fn open_note(&self) -> Option<(Date, String)> {
        if !self.is_main() {
            return None;
        }
        match self.shown.as_ref()? {
            Shown::Day(date) => Some((*date, format!("{date}.md"))),
            Shown::File(path) => {
                if path.parent() != Some(self.pile.days().as_path()) {
                    return None;
                }
                let name = path.file_name()?.to_str()?;
                let (day, _) = note_of(name)?;
                Some((day, name.to_owned()))
            }
        }
    }

    /// Lists the week of the day page or stem shown (none for any other page). Not in touch
    /// mode: the iPhone's top bar keeps the date (look.md §20).
    pub(super) fn list_week(&mut self, cx: &gpui_kit::App) {
        self.week.week = match self.open_note() {
            Some((day, _)) if !crate::touch::enabled(cx) => {
                Some(Week::list(&self.pile.days(), day))
            }
            _ => None,
        };
        self.week.listed = self.week.listed.wrapping_add(1);
        // Gone from the title bar, it can't know the pointer left it: it comes back at rest.
        if self.week.week.is_none() {
            self.week.fade = Fade::default();
        }
    }

    /// What the strip shows now, cheaply (every frame): the title bar is drawn again only when
    /// it changes.
    pub(super) fn strip_state(&self, cx: &gpui_kit::App) -> StripState {
        let Some(week) = &self.week.week else {
            return StripState {
                listed: self.week.listed,
                ..StripState::default()
            };
        };
        let writing = match &self.shown {
            Some(Shown::Day(date)) => {
                index_in(week.monday, *date).is_some_and(|i| {
                    !week.notes[i]
                        .iter()
                        .any(|n| note_of(n).is_some_and(|(_, page)| page))
                }) && self.editor.read(cx).text().len() > self.body_start(cx)
            }
            _ => false,
        };
        StripState {
            listed: self.week.listed,
            fade: self.week.fade,
            writing,
            passed: self.week.until.get().is_some_and(|end| timestamp() >= end),
        }
    }

    /// Lists the week again if `path` is a note of one of its days (a stem just made).
    pub(super) fn week_note_made(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(week) = &self.week.week else {
            return;
        };
        let of_week = path.parent() == Some(self.pile.days().as_path())
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(note_of)
                .is_some_and(|(day, _)| index_in(week.monday, day).is_some());
        if of_week {
            self.list_week(cx);
            cx.notify();
        }
    }

    /// The pointer came onto the strip or left it: it brightens or dims from where it is now,
    /// at once with Reduce Motion on.
    fn hover_week(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        self.week.fade.toward(hovered, now, cx.reduce_motion());
        cx.notify();
    }

    /// Each day's notes, Monday first, in dot order: as listed, and the open day's page once it
    /// has writing, before its file is made.
    fn week_notes(
        &self,
        week: &Week,
        open: &(Date, String),
        cx: &gpui_kit::App,
    ) -> [Vec<String>; 7] {
        let mut notes = week.notes.clone();
        let (day, name) = open;
        if let Some(i) = index_in(week.monday, *day)
            && *name == format!("{day}.md")
            && !notes[i].contains(name)
            && self.editor.read(cx).text().len() > self.body_start(cx)
        {
            notes[i].insert(0, name.clone());
        }
        notes
    }

    /// The strip for the title bar, while a day page or stem is shown and the strip fits in
    /// `room` (else the title bar shows the title). A stem's name follows the strip, "› work", so
    /// the bar names the note shown as its title would: the day (the chip) and the stem. Asks for
    /// the next frame only while it's fading.
    pub(super) fn render_week(
        &self,
        style: &Style,
        room: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let week = self.week.week.as_ref()?;
        let open = self.open_note()?;
        // The page's font is monospaced: a label is as wide as its characters.
        let cell = style.space.cell * (style.type_.small_size / style.type_.body_size);
        let stem = stem_name(&open.1).map(|name| format!("› {}", crate::private::shown(&name, cx)));
        let width: Pixels = week
            .days()
            .enumerate()
            .map(|(i, date)| cell * label(date, i == 0).chars().count() as f32 + DAY_PADDING * 2.)
            .sum::<Pixels>()
            + DAY_GAP * 6.
            + stem
                .as_ref()
                .map_or(px(0.), |stem| cell * stem.chars().count() as f32 + DAY_PADDING * 2. + DAY_GAP);
        if width > room {
            return None;
        }
        let notes = self.week_notes(week, &open, cx);
        let (level, fading) = self.week.fade.level(cx.background_executor().now());
        if fading {
            window.request_animation_frame();
        }
        let now = now();
        let today = day_of(&now);
        // Drawn again once today is over, to mark the next day (`strip_state`).
        let end = today.tomorrow().ok().and_then(|d| d.to_zoned(now.time_zone().clone()).ok());
        self.week.until.set(end.map(|end| end.timestamp()));
        let p = style.palette;
        // Dim at rest, full under the pointer, and between them while it fades: the text's
        // colour, and the accent for today's label and the open note's dot.
        let plain = mix(p.muted, p.ink, level);
        let accent = mix(p.accent.opacity(0.7), p.accent, level);
        let days = week
            .days()
            .zip(notes)
            .enumerate()
            .map(|(i, (date, notes))| {
                let shown = notes.len().min(MOST_DOTS);
                // The open note's dot; past the last dot shown, the last.
                let lit = (date == open.0)
                    .then(|| notes.iter().position(|n| *n == open.1))
                    .flatten()
                    .map(|at| at.min(shown - 1));
                let dots = (0..shown).map(move |d| {
                    div().size(DOT).rounded_full().bg(if lit == Some(d) {
                        accent
                    } else {
                        plain
                    })
                });
                div()
                    .id(("week-day", i))
                    .debug_selector(move || format!("week-day-{date}"))
                    .flex()
                    .flex_col()
                    .items_center()
                    .px(DAY_PADDING)
                    .pt(ABOVE)
                    .pb(BELOW)
                    .rounded(px(5.))
                    .when(date == open.0, |d| d.bg(p.faint.opacity(0.22)))
                    .when(date == today, |d| d.font_weight(FontWeight::BOLD))
                    .text_color(if date == today { accent } else { plain })
                    .line_height(LABEL_LINE)
                    // The label straight in the day's column, not in a box of its own: the title
                    // bar sizes the strip from its contents, and a box around each label is
                    // measured over and over in that, every frame (+6% of the frame bench's
                    // instructions).
                    .child(SharedString::from(label(date, i == 0)))
                    // A row as tall with no dots, so the labels stay put.
                    .child(div().mt(DOT_GAP).h(DOT).flex().gap(DOT_GAP).children(dots))
                    // A day is a button, not the title bar: pressing it doesn't move the window.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_day(date, window, cx)
                    }))
            });
        Some(
            div()
                .id("week")
                .debug_selector(|| "week".to_owned())
                // The title bar centres the strip. A margin over it as much taller than the room
                // above the labels as the dots' row is puts the labels' line, not the days'
                // boxes, on its centre line, with the title, back and forward and the window
                // buttons; the dots hang below. Outside the strip: no hover there.
                .mt(DOT_GAP + DOT + BELOW - ABOVE)
                .flex()
                .items_center()
                .gap(DAY_GAP)
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.hover_week(*hovered, cx)))
                .children(days)
                // The stem's name, on the labels' line as a day's label is, with no dots under it.
                .children(stem.map(|stem| {
                    div()
                        .id("week-stem")
                        .debug_selector(|| "week-stem".to_owned())
                        .flex()
                        .flex_col()
                        .px(DAY_PADDING)
                        .pt(ABOVE)
                        .pb(BELOW)
                        .text_color(plain)
                        .line_height(LABEL_LINE)
                        .child(SharedString::from(stem))
                        .child(div().mt(DOT_GAP).h(DOT))
                })),
        )
    }

    /// Clicking a day in the strip: that day's page, as stepping to it would.
    fn open_day(&mut self, date: Date, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown != Some(Shown::Day(date)) {
            self.show(Shown::Day(date), window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn a_days_notes_are_its_page_and_its_stems() {
        let d = date(2026, 10, 14);
        assert_eq!(note_of("2026-10-14.md"), Some((d, true)));
        assert_eq!(note_of("2026-10-14.work.md"), Some((d, false)));
        assert_eq!(note_of("2026-10-14.work.agenda.md"), Some((d, false)));
        assert_eq!(note_of("2026-10-14.work meeting.md"), Some((d, false)));
        for other in [
            "2026-10-14..md",
            "2026-10-14x.md",
            "2026-10-14.png",
            "notes.md",
            "2026-13-01.md",
            ".2026-10-14.md",
        ] {
            assert_eq!(note_of(other), None, "{other}");
        }
    }

    #[test]
    fn a_days_notes_go_page_first_then_stems_with_their_own_stems_after_them() {
        let mut notes = [
            "2026-10-14.trip-x.md",
            "2026-10-14.work.md",
            "2026-10-14.trip.packing.md",
            "2026-10-14.Reading.md",
            "2026-10-14.md",
            "2026-10-14.trip.md",
        ];
        notes.sort_by(|a, b| order(a, b));
        assert_eq!(
            notes,
            [
                "2026-10-14.md",
                "2026-10-14.Reading.md",
                "2026-10-14.trip.md",
                "2026-10-14.trip.packing.md",
                "2026-10-14.trip-x.md",
                "2026-10-14.work.md",
            ]
        );
    }

    #[test]
    fn a_week_runs_monday_to_sunday_and_names_a_new_month() {
        assert_eq!(monday_of(date(2026, 10, 29)), date(2026, 10, 26));
        assert_eq!(monday_of(date(2026, 10, 26)), date(2026, 10, 26));
        assert_eq!(monday_of(date(2026, 11, 1)), date(2026, 10, 26));
        assert_eq!(index_in(date(2026, 10, 26), date(2026, 11, 1)), Some(6));
        assert_eq!(index_in(date(2026, 10, 26), date(2026, 11, 2)), None);
        assert_eq!(index_in(date(2026, 10, 26), date(2026, 10, 25)), None);
        assert_eq!(label(date(2026, 10, 29), false), "Thu 29");
        assert_eq!(label(date(2026, 11, 1), false), "Sun 1 Nov");
        assert_eq!(
            label(date(2026, 6, 1), true),
            "Mon 1",
            "a week that starts a month spans one"
        );
    }
}
