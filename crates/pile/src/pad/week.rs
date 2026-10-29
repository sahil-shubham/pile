//! The week strip (look.md §20): on a day page the title bar shows that day's week, Monday to
//! Sunday, instead of its date. Each day is a label to click, with a dot under it per note that
//! day has. The strip is dim until the pointer is over it, so it reads as the quiet title it
//! replaces; the open day sits in a tinted chip and today is in the accent, whichever day is open.
//! The full date stays the window's title (Window menu, Mission Control).
//!
//! Mac only. On the iPhone the week takes the top bar's whole width in Iosevka and more in Menlo
//! (the phone's fallback), each day narrower than a finger, and a phone has no pointer to
//! brighten it: its top bar keeps the date.
//!
//! A day's notes are its page, once it exists (pile makes it on the first keystroke), and its
//! stems (`days/2026-10-14.work.md`, a stem's stems too; `docs/PLAN-stems.md`). They're counted
//! from one listing of `days/`, names only, whenever a day page is shown, a stem is made, or the
//! window comes back to the front; the open day's page counts as soon as it has writing.

use std::path::Path;

use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Div, FontWeight, MouseButton, SharedString, Stateful, Window, div, px,
};
use jiff::Span;
use jiff::civil::Date;
use pile_core::pile::day_of;
use pile_core::time::now;

use super::{Pad, Shown};
use crate::style::Style;

/// The most dots a day shows: four mean four notes or more.
const MOST_DOTS: usize = 4;

/// The group the strip's days brighten with while the pointer is over it.
const GROUP: &str = "week";

/// The week of the day page shown, as last listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Week {
    monday: Date,
    /// Notes on disk per day, Monday first.
    notes: [usize; 7],
    /// Which days' pages are on disk, Monday first.
    pages: [bool; 7],
}

impl Week {
    /// The week holding `date`, its notes listed from `days` (the pile's `days/`).
    fn list(days: &Path, date: Date) -> Week {
        let monday = monday_of(date);
        let mut week = Week {
            monday,
            notes: [0; 7],
            pages: [false; 7],
        };
        let Ok(entries) = std::fs::read_dir(days) else {
            return week;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some((day, page)) = name.to_str().and_then(note_of) else {
                continue;
            };
            if let Some(i) = index_in(monday, day)
                && !entry.file_type().is_ok_and(|t| t.is_dir())
            {
                week.notes[i] += 1;
                week.pages[i] |= page;
            }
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
fn note_of(name: &str) -> Option<(Date, bool)> {
    let rest = name.strip_suffix(".md")?;
    let (date, stem) = rest.split_at_checked(10)?;
    let page = stem.is_empty();
    if !page && (stem.len() < 2 || !stem.starts_with('.')) {
        return None;
    }
    Some((date.parse().ok()?, page))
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
    /// Lists the week of the day page shown (none for any other page). Not in touch mode: the
    /// iPhone's top bar keeps the date (look.md §20).
    pub(super) fn list_week(&mut self, cx: &gpui_kit::App) {
        self.week = match &self.shown {
            Some(Shown::Day(date)) if !crate::touch::enabled(cx) => {
                Some(Week::list(&self.pile.days(), *date))
            }
            _ => None,
        };
    }

    /// Lists the week again if `path` is a note of one of its days (a stem just made).
    pub(super) fn week_note_made(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(week) = &self.week else {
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

    /// How many notes each day of the week has, Monday first: as listed, and the open day's page
    /// once it has writing, before its file is made.
    fn week_notes(&self, cx: &gpui_kit::App) -> Option<[usize; 7]> {
        let week = self.week.as_ref()?;
        let Some(Shown::Day(open)) = &self.shown else {
            return None;
        };
        let mut notes = week.notes;
        if let Some(i) = index_in(week.monday, *open)
            && !week.pages[i]
            && self.editor.read(cx).text().len() > self.body_start(cx)
        {
            notes[i] += 1;
        }
        Some(notes)
    }

    /// The strip for the title bar, while a day page is shown.
    pub(super) fn render_week(
        &self,
        style: &Style,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let Some(Shown::Day(open)) = self.shown else {
            return None;
        };
        let week = self.week.as_ref()?;
        let notes = self.week_notes(cx)?;
        let today = day_of(&now());
        let p = style.palette;
        let days = week
            .days()
            .zip(notes)
            .enumerate()
            .map(|(i, (date, count))| {
                // Dim at rest, full while the pointer is over the strip: today in the accent, the
                // other days in the text's colour. The dots follow their day's label.
                let (rest, full) = if date == today {
                    (p.accent.opacity(0.7), p.accent)
                } else {
                    (p.muted, p.ink)
                };
                let dots = (0..count.min(MOST_DOTS)).map(move |_| {
                    div()
                        .size(px(3.))
                        .rounded_full()
                        .bg(rest)
                        .group_hover(GROUP, move |s| s.bg(full))
                });
                div()
                    .id(("week-day", i))
                    .debug_selector(move || format!("week-day-{date}"))
                    .flex()
                    .flex_col()
                    .items_center()
                    .px(px(6.))
                    .pt(px(2.))
                    .pb(px(3.))
                    .rounded(px(5.))
                    .when(date == open, |d| d.bg(p.faint.opacity(0.22)))
                    .when(date == today, |d| d.font_weight(FontWeight::BOLD))
                    .text_color(rest)
                    .group_hover(GROUP, move |s| s.text_color(full))
                    .line_height(px(15.))
                    .child(SharedString::from(label(date, i == 0)))
                    .child(div().mt(px(2.)).h(px(3.)).flex().gap(px(2.)).children(dots))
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
                .group(GROUP)
                .flex()
                .items_center()
                .gap(px(2.))
                .children(days),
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
