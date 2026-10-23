//! The right-click menu: what it offers (`Item`) and moving through it (`Menu`). The page builds
//! the items for where it was clicked and draws them (`pad::context`); nothing here draws.
//!
//! A row is a place the arrows stop, or several: the colours row is one stop per colour, and one
//! for taking the highlight away when there is one. ↑ ↓ go from row to row, skipping separators
//! and greyed-out rows; ← → go along the colours.

use gpui_kit::{Action, Pixels, Point, SharedString};

use crate::highlight::Colour;

/// One row of the menu.
pub enum Item {
    Action {
        label: SharedString,
        action: Box<dyn Action>,
        enabled: bool,
    },
    /// Highlighting: a dot per colour (`Colour::OFFERED`), and taking it away when `remove`.
    Colours { label: SharedString, remove: bool },
    Separator,
}

impl Item {
    pub fn action(label: impl Into<SharedString>, action: impl Action, enabled: bool) -> Item {
        Item::Action {
            label: label.into(),
            action: Box::new(action),
            enabled,
        }
    }

    /// The places the arrows stop in this row.
    pub fn stops(&self) -> usize {
        match self {
            Item::Action { enabled, .. } => usize::from(*enabled),
            Item::Colours { remove, .. } => Colour::OFFERED.len() + usize::from(*remove),
            Item::Separator => 0,
        }
    }

    /// What choosing stop `at` of this row does.
    pub fn action_at(&self, at: usize) -> Option<Box<dyn Action>> {
        match self {
            Item::Action {
                action,
                enabled: true,
                ..
            } if at == 0 => Some(action.boxed_clone()),
            Item::Colours { remove, .. } => match Colour::OFFERED.get(at) {
                Some(&colour) => Some(crate::highlight_action(colour)),
                None if *remove && at == Colour::OFFERED.len() => {
                    Some(Box::new(crate::RemoveHighlight))
                }
                None => None,
            },
            _ => None,
        }
    }

    /// The menu in words, one entry per stop: a greyed-out row in brackets, a colour as
    /// `Highlight ▸ Green`, a separator as `-`.
    pub fn labels(items: &[Item]) -> Vec<String> {
        let mut out = Vec::new();
        for item in items {
            match item {
                Item::Action { label, enabled, .. } => out.push(if *enabled {
                    label.to_string()
                } else {
                    format!("({label})")
                }),
                Item::Colours { label, remove } => {
                    out.extend(Colour::OFFERED.map(|c| format!("{label} ▸ {}", c.name())));
                    if *remove {
                        out.push(format!("{label} ▸ Remove"));
                    }
                }
                Item::Separator => out.push("-".into()),
            }
        }
        out
    }
}

/// An open menu: its rows, where it was opened, and the stop the keys or the pointer are on.
pub struct Menu {
    pub items: Vec<Item>,
    /// Where the right-click was, in the window.
    pub at: Point<Pixels>,
    /// The row and the stop in it, once the arrows or the pointer have picked one.
    pub selected: Option<(usize, usize)>,
}

impl Menu {
    pub fn new(items: Vec<Item>, at: Point<Pixels>) -> Menu {
        Menu {
            items,
            at,
            selected: None,
        }
    }

    /// ↓ (`down`) or ↑: the next row with a stop, round from the end; along it, the place nearest
    /// the one the last row was on. With nothing picked yet, the first row (↓) or the last (↑).
    pub fn step_row(&mut self, down: bool) {
        let rows: Vec<usize> = (0..self.items.len())
            .filter(|&r| self.items[r].stops() > 0)
            .collect();
        let Some(&first) = rows.first() else {
            return;
        };
        let last = *rows.last().unwrap_or(&first);
        let (row, col) = match self.selected {
            None => (if down { first } else { last }, 0),
            Some((row, col)) => {
                let next = if down {
                    rows.iter().find(|&&r| r > row).copied().unwrap_or(first)
                } else {
                    rows.iter().rev().find(|&&r| r < row).copied().unwrap_or(last)
                };
                (next, col)
            }
        };
        self.selected = Some((row, col.min(self.items[row].stops() - 1)));
    }

    /// → (`right`) or ←: along the row picked, stopping at its ends. With nothing picked yet, the
    /// colours row's first place, when there is one.
    pub fn step_along(&mut self, right: bool) {
        let Some((row, col)) = self.selected else {
            self.selected = self
                .items
                .iter()
                .position(|i| matches!(i, Item::Colours { .. }))
                .map(|row| (row, 0));
            return;
        };
        let last = self.items[row].stops().saturating_sub(1);
        let col = if right {
            (col + 1).min(last)
        } else {
            col.saturating_sub(1)
        };
        self.selected = Some((row, col));
    }

    /// What choosing the stop picked does.
    pub fn chosen(&self) -> Option<Box<dyn Action>> {
        let (row, col) = self.selected?;
        self.items.get(row)?.action_at(col)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, px};

    use super::*;

    fn menu() -> Menu {
        Menu::new(
            vec![
                Item::action("Cut", crate::OpenLink, false),
                Item::action("Copy", crate::OpenLink, true),
                Item::Separator,
                Item::Colours {
                    label: "Highlight".into(),
                    remove: true,
                },
                Item::Separator,
                Item::action("Ask", crate::OpenLink, true),
            ],
            point(px(0.), px(0.)),
        )
    }

    #[test]
    fn up_and_down_skip_what_cant_be_chosen_and_go_round() {
        let mut m = menu();
        m.step_row(true);
        assert_eq!(m.selected, Some((1, 0)), "Cut is greyed out: Copy first");
        m.step_row(true);
        assert_eq!(m.selected, Some((3, 0)), "past the separator");
        m.step_row(true);
        assert_eq!(m.selected, Some((5, 0)));
        m.step_row(true);
        assert_eq!(m.selected, Some((1, 0)), "round to the top");
        m.step_row(false);
        assert_eq!(m.selected, Some((5, 0)), "and back round");

        let mut m = menu();
        m.step_row(false);
        assert_eq!(m.selected, Some((5, 0)), "↑ first picks the last row");
    }

    #[test]
    fn left_and_right_go_along_the_colours_and_stop_at_the_ends() {
        let mut m = menu();
        m.step_along(true);
        assert_eq!(m.selected, Some((3, 0)), "→ first goes to the colours");
        m.step_along(false);
        assert_eq!(m.selected, Some((3, 0)), "the start is the start");
        for _ in 0..10 {
            m.step_along(true);
        }
        assert_eq!(m.selected, Some((3, 5)), "Remove, the last stop");
        assert_eq!(
            m.chosen().map(|a| a.name()),
            Some(crate::RemoveHighlight.name())
        );
        m.step_row(true);
        assert_eq!(m.selected, Some((5, 0)), "down from the colours: one place");
    }

    #[test]
    fn choosing_runs_the_stop_picked_and_nothing_before_a_pick() {
        let mut m = menu();
        assert!(m.chosen().is_none());
        m.selected = Some((3, 1));
        assert_eq!(
            m.chosen().map(|a| a.name()),
            Some(crate::HighlightGreen.name())
        );
        m.selected = Some((0, 0));
        assert!(m.chosen().is_none(), "greyed out");
    }
}
