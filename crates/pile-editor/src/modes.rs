//! Focus and typewriter modes (D25, `docs/research/editor-core/e7/modes-find.md` §1–2): view settings
//! ([`ViewConfig::focus`](crate::ViewConfig::focus), [`ViewConfig::typewriter`](crate::ViewConfig::typewriter))
//! that never change layout (I4).
//!
//! Focus mode paints a veil in the page's colour ([`EditorStyle::focus_veil`](crate::EditorStyle::focus_veil)) over
//! everything outside the caret's block ([`pile_markdown::focus::focus_ranges`]). A user scroll lifts it, and the
//! user's next selection change or edit brings it back (§1.4); the host lifts it for jumps that move the view
//! somewhere to read (pile's outline).
//!
//! Typewriter mode keeps the caret's visual row at the view's middle (§2.3): keyboard motion, structure commands
//! (Enter), undo and find jumps centre at once; typing, deleting and pasting centre after a 200 ms pause; clicks,
//! drags, the wheel and edits from elsewhere never; a composition only once committed. Half a view of room above
//! and below comes from the top padding and the overscroll (§2.4). After the mode scrolls, the wheel is ignored
//! until it has been quiet for 60 ms or a new gesture starts (§2.5).

use std::ops::Range;
use std::time::{Duration, Instant};

use gpui::{Context, Task, TouchPhase};
use pile_markdown::decoration::LineKind;
use pile_markdown::{Assoc, Input, Select, UserEvent};
use smallvec::SmallVec;

use crate::editor::{AutoscrollRequest, MarkdownEditor};
use crate::viewport::Autoscroll;

/// How long typing pauses before typewriter mode centres the caret (Typora's 200 ms, T L28153-28163).
pub(crate) const TYPING_PAUSE: Duration = Duration::from_millis(200);
/// How quiet the wheel must be after typewriter mode scrolled before it scrolls again (Typora's 60 ms, T
/// L18430-18446).
pub(crate) const WHEEL_QUIET: Duration = Duration::from_millis(60);
/// Typewriter mode leaves the view alone when centring would move it this little (Typora's `|delta| > 2`, T
/// L18447-18489).
pub(crate) const CENTRE_SLACK: f32 = 2.0;

/// The modes' state between frames.
#[derive(Default)]
pub(crate) struct Modes {
    /// A user scroll (or the host) lifted focus mode's veil; the user's next selection change or edit brings it
    /// back.
    pub lifted: bool,
    /// The ranges focus mode keeps lit, for the current state: computed by the first frame that needs them,
    /// cleared by every transaction.
    pub ranges: Option<SmallVec<[Range<usize>; 1]>>,
    /// Typewriter mode's centring once typing pauses.
    pause: Option<Task<()>>,
    /// A centring for the next frame: opening the frontmatter keeps the page where it is for a frame first (D26).
    pub deferred: bool,
    /// The caret is where typewriter mode centred it, and nothing scrolled since: a resize centres it again.
    pub centred: bool,
    /// Typewriter mode scrolled: wheel events stay ignored while they keep coming.
    wheel_locked: bool,
    /// The last wheel event, on the executor's clock.
    last_wheel: Option<Instant>,
}

impl MarkdownEditor {
    /// Lifts focus mode's veil until the user's next selection change or edit: for a host jump that moves the
    /// view and not the reader's place (pile's outline), or while a find bar shows its matches.
    pub fn lift_focus(&mut self, cx: &mut Context<Self>) {
        if !self.modes.lifted {
            self.modes.lifted = true;
            cx.notify();
        }
    }

    /// Whether focus mode's veil is painted: the mode is on and nothing lifted it, and no find bar is showing
    /// matches (§3.5: the veil comes back on the match's block when the bar closes).
    pub fn focus_veiled(&self) -> bool {
        self.view_config().focus && !self.modes.lifted && !self.find_lifts_focus()
    }

    /// The ranges focus mode keeps lit for the current state, computed once per state while the mode is on.
    pub(crate) fn refresh_focus(&mut self) {
        if self.view_config().focus && self.modes.ranges.is_none() {
            self.modes.ranges = Some(pile_markdown::focus::focus_ranges(self.state()));
        }
    }

    /// The room above the document's first line and below its last: the style's [`room_above`] and the overscroll,
    /// or in typewriter mode at least half the view less a body row, so the first and last rows can sit at its
    /// middle (§2.4). Neither is layout: heights, units and wrap widths are untouched.
    ///
    /// [`room_above`]: crate::EditorStyle::room_above
    pub(crate) fn rooms(&self, view_height: f32) -> (f32, f32) {
        let (pad, over) = (f32::from(self.style.room_above()), f32::from(self.view_config().overscroll));
        if !self.view_config().typewriter {
            return (pad, over);
        }
        let half = ((view_height - f32::from(self.style.line_height(LineKind::Paragraph))) / 2.0).max(0.0);
        (pad.max(half), over.max(half))
    }

    /// After a transaction lands: the lit ranges are stale; the user's selection change or edit brings the veil
    /// back (edits from elsewhere don't). In typewriter mode, the user's typing, deleting or pasting centres once it
    /// pauses, whether or not the transaction asked to show its caret (typing in a table cell doesn't); a pointer
    /// selection cancels a pending centring (clicks never centre).
    pub(crate) fn modes_after(&mut self, event: Option<UserEvent>, remote: bool, changed: bool, cx: &mut Context<Self>) {
        self.modes.ranges = None;
        if changed && !remote {
            self.modes.lifted = false;
        }
        match event {
            Some(UserEvent::Select(Select::Pointer)) => self.pointer_pressed(),
            // Re-centring on every keystroke judders as a word wraps back and forth (D25).
            Some(UserEvent::Input(Input::Type | Input::Paste | Input::Drop) | UserEvent::Delete(_))
                if self.view_config().typewriter && changed && !remote =>
            {
                self.centre_after_pause(cx);
            }
            _ => {}
        }
    }

    /// A press (mouse, finger) in the view: pointing, so a centring waiting for typing to pause is dropped, even
    /// when the press selects nothing new (a click at the caret makes no transaction).
    pub(crate) fn pointer_pressed(&mut self) {
        self.modes.pause = None;
        self.modes.centred = false;
    }

    /// How a transaction that asks to show its caret scrolls (§2.3): by `Fit`, or in typewriter mode by centring
    /// now (typing centres once it pauses, [`Self::modes_after`], with `Fit` meanwhile). `None`: not this frame
    /// (opening the frontmatter centres a frame later).
    pub(crate) fn caret_scroll(&mut self, event: Option<UserEvent>) -> Option<Autoscroll> {
        if !self.view_config().typewriter {
            // A find jump centres a match it has to scroll to (§3.5); everything else fits.
            return Some(if event == Some(UserEvent::Select(Select::Search)) { Autoscroll::Jump } else { Autoscroll::Fit });
        }
        match event {
            Some(UserEvent::Select(Select::Unfold)) => {
                self.modes.pause = None;
                self.modes.deferred = true;
                None
            }
            Some(
                UserEvent::Select(Select::Keyboard | Select::Search | Select::Undo | Select::Redo)
                | UserEvent::Input(Input::Replace)
                | UserEvent::Undo
                | UserEvent::Redo
                | UserEvent::Structure(_),
            ) => {
                self.modes.pause = None;
                Some(Autoscroll::Center)
            }
            _ => Some(Autoscroll::Fit),
        }
    }

    /// Asks the next frame to centre the caret's row.
    pub(crate) fn centre_caret(&mut self) {
        let main = self.state().selection().main();
        self.view.autoscroll = Some(AutoscrollRequest { pos: main.head(), assoc: main.assoc().unwrap_or(Assoc::After), strategy: Autoscroll::Center });
    }

    /// Centres the caret [`TYPING_PAUSE`] after the last of a run of typing, unless text is marked then (the
    /// commit centres).
    fn centre_after_pause(&mut self, cx: &mut Context<Self>) {
        self.modes.pause = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING_PAUSE).await;
            this.update(cx, |ed, cx| {
                ed.modes.pause = None;
                if ed.view_config().typewriter && ed.marked_range().is_none() {
                    ed.centre_caret();
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Whether a centring is waiting for typing to pause.
    pub fn typewriter_pending(&self) -> bool {
        self.modes.pause.is_some()
    }

    /// The user scrolled the page (the wheel, a page key): the veil lifts, and typewriter mode forgets its centring.
    pub(crate) fn user_scrolled(&mut self) {
        self.modes.lifted = true;
        self.modes.pause = None;
        self.modes.centred = false;
    }

    /// Typewriter mode scrolled the view to the caret: a wheel stream already running (a flick's momentum) mustn't
    /// carry it off again.
    pub(crate) fn lock_wheel(&mut self) {
        self.modes.wheel_locked = true;
    }

    /// Whether a wheel event at `now` may scroll the page: not after typewriter mode scrolled, while wheel events
    /// keep coming less than [`WHEEL_QUIET`] apart, unless a new gesture starts (§2.5). GPUI can't tell a flick's
    /// momentum from a finger's motion, so the gap between events is the signal.
    pub(crate) fn wheel_passes(&mut self, phase: TouchPhase, now: Instant) -> bool {
        let quiet = self.modes.last_wheel.is_none_or(|t| now.saturating_duration_since(t) >= WHEEL_QUIET);
        self.modes.last_wheel = Some(now);
        if self.modes.wheel_locked && (quiet || phase == TouchPhase::Started) {
            self.modes.wheel_locked = false;
        }
        !self.modes.wheel_locked
    }

    /// A new document: nothing pending carries over in either mode.
    pub(crate) fn reset_modes(&mut self) {
        self.reset_focus();
        self.reset_typewriter();
    }

    /// Focus mode turned on or off: its lit ranges and lifting start over; typewriter's state is untouched.
    pub(crate) fn reset_focus(&mut self) {
        self.modes.ranges = None;
        self.modes.lifted = false;
    }

    /// Typewriter mode turned on or off: its pending centring, centred caret and wheel lock go; focus's state is
    /// untouched.
    pub(crate) fn reset_typewriter(&mut self) {
        self.modes.pause = None;
        self.modes.deferred = false;
        self.modes.centred = false;
        self.modes.wheel_locked = false;
    }
}
