//! Settings → Move to pile's server (`pile_sync::moving`, `docs/research/migration.md`): what
//! `pile sync server move` does, for people who don't use the terminal. A device that syncs
//! straight to a bucket moves onto pile's server in front of that same bucket, each step shown
//! with how it went; nothing in the bucket is rewritten and no words are typed. Until the move is
//! finished, the bucket's key keeps working and Go back to the bucket is one step (Move again,
//! after). Finish the move… looks at whether every device is on the server, lists the bucket's
//! keys pile made, and deletes them, this device's last, only once asked.
//!
//! On the Mac, with a build that carries pile's server and a bucket on Cloudflare R2, Move…
//! puts the server onto the bucket after one consent (`cloudflare::ONTO_SCOPES`); any device can
//! move with a setup code instead (its own server's, or an invite from a device already on it).

use futures::StreamExt;
use pile_protocol::invite::Invite;
use pile_sync::moving::{self, Finishing, Progress, Stage, Step};

use super::*;

/// How a step of the move went, as far as the page knows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum StepState {
    Waiting,
    Doing,
    Done(String),
    Skipped(String),
    Failed(String),
}

/// The move's part of the page.
#[derive(Default)]
pub(super) struct MovePart {
    /// The steps of the move under way or last tried, and how each went.
    steps: Vec<(Step, StepState)>,
    running: bool,
    /// Waiting for Cloudflare in the browser (set to stop): to put the server up, or to delete
    /// the old keys.
    waiting: Option<Arc<AtomicBool>>,
    /// Move with a setup code… was chosen: its field shows.
    with_code: bool,
    /// Joining by another device's invite: the six digits this device shows.
    compare: Option<String>,
    finish: Finish,
}

/// Finishing the move, as far as it's got.
#[derive(Default)]
enum Finish {
    #[default]
    Idle,
    Listing,
    Listed(Result<Finishing, String>),
    /// Deleting: what it's done so far.
    Working(Vec<String>),
}

pub(super) const MOVE_TITLE: &str = "Move to pile's server";
const MOVE_ABOUT: &str = "pile's server stands in front of this bucket, so no device needs a key to it. Nothing in the bucket is changed, nothing is sent again, and you can go back until you finish.";
const MOVE_CODE_ABOUT: &str = "The setup code of pile's server in front of this bucket, or a code from Add a device… on a device that's already on it.";
const MOVED_TITLE: &str = "Moving to pile's server";
const MOVED_ABOUT: &str = "This device syncs through pile's server. The bucket's key still works, so you can go back until you finish the move.";
const BACK_TITLE: &str = "Back on the bucket";
const BACK_ABOUT: &str = "This device syncs straight to the bucket again. pile's server is kept, so moving again is one step.";
const FINISH_AFTER: &str = "Nothing else in your Cloudflare account is touched. After this, going back to the bucket takes a new key.";
const ONTO_ASKS: [&str; 2] = [
    "See your account names (Account Settings Read), to find this bucket's account.",
    "Manage Workers (Workers Admin), to create pile's server in your account, in front of this bucket, and remove it again if the move stops. Only pile's server is made; nothing else is changed.",
];
const TOKEN_ASKS: [&str; 1] = ["Edit account API tokens (Account API Tokens Edit), to delete the bucket's old keys listed above, and only those."];

/// A step's line: its number and what it does.
fn step_line(step: Step) -> String {
    let n = Step::ALL.iter().position(|s| *s == step).map_or(0, |i| i + 1);
    format!("{n}. {}", step.says())
}

/// What the page says under a step: how it went.
fn state_line(state: &StepState) -> (String, bool) {
    match state {
        StepState::Waiting => ("Not yet".into(), false),
        StepState::Doing => ("Now…".into(), false),
        StepState::Done(said) => (capitalized(said), false),
        StepState::Skipped(why) => (format!("Not needed: {why}"), false),
        StepState::Failed(why) => (format!("Stopped: {why}"), true),
    }
}

fn whose(token: &moving::OldToken) -> String {
    if token.own { format!("this device's ({})", token.device) } else { format!("for {}, which this device added", token.device) }
}

impl SettingsPage {
    /// Whether Move… can put pile's server onto `connection`'s bucket from here: the Mac, a
    /// build with Cloudflare's sign-in and pile's server in it, a bucket on Cloudflare R2.
    fn moves_with_cloudflare(&self, connection: &Connection, cx: &App) -> bool {
        !touch::enabled(cx) && cloudflare_client(cx).is_some() && server::shipped_bundle(cx).is_some() && moving::on_cloudflare(connection).is_some()
    }

    /// The move's rows, under where this device syncs; `None` on pile's server with nothing kept.
    pub(super) fn move_part(&self, connection: &Connection, style: &Style, window: &Window, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let p = style.palette;
        let stage = moving::stage(connection);
        if stage == Stage::Server && self.moving.steps.is_empty() {
            // Finished: only how it went, until the page moves on.
            return note(self.note_at(Part::Move), style);
        }
        let mut part = div().flex().flex_col().gap(px(10.));
        let idle = !self.moving.running && self.moving.waiting.is_none();
        let (title, about) = match stage {
            Stage::Bucket => (MOVE_TITLE, MOVE_ABOUT),
            Stage::Moved => (MOVED_TITLE, MOVED_ABOUT),
            Stage::Back => (BACK_TITLE, BACK_ABOUT),
            Stage::Server => (MOVED_TITLE, "This device syncs through pile's server only."),
        };
        let control: Option<AnyElement> = match stage {
            Stage::Bucket if idle && !self.moving.with_code && self.moves_with_cloudflare(connection, cx) => Some(
                primary("move-start", "Move…", style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_move(cx))).into_any_element(),
            ),
            Stage::Back if idle => Some(
                primary("move-again", "Move again", style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.move_again(cx))).into_any_element(),
            ),
            _ => None,
        };
        part = part.child(group(style, vec![row_item(style, div().child(title), Some((about.into(), p.muted)), control).into_any_element()]));
        if stage == Stage::Bucket && idle {
            if self.moving.with_code {
                part = part.child(group(style, vec![field_row(style, "Setup code", &self.move_code, window, cx, vec![(MOVE_CODE_ABOUT.into(), p.muted)])]));
                part = part.child(
                    buttons()
                        .child(primary("move-with-code", "Move", style).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.move_with_code(window, cx))))
                        .child(text_button("move-code-cancel", "Cancel", p.muted, style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.moving.with_code = false;
                            cx.notify();
                        }))),
                );
            } else {
                let label = if self.moves_with_cloudflare(connection, cx) { "Use a setup code instead" } else { "Move with a setup code…" };
                part = part.child(
                    quiet(style).child(
                        text_button("move-code-open", label, p.accent, style)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.show_move_code(window, cx))),
                    ),
                );
            }
        }
        if self.moving.waiting.as_ref().is_some_and(|c| !c.load(Ordering::Relaxed)) {
            let items: &[&'static str] = if matches!(self.moving.finish, Finish::Working(_)) { &TOKEN_ASKS } else { &ONTO_ASKS };
            part = part.child(asks(style, items)).child(
                buttons().child(secondary("move-cancel-wait", "Cancel", style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_move_wait(cx)))),
            );
        }
        if !self.moving.steps.is_empty() {
            let rows = self
                .moving
                .steps
                .iter()
                .map(|(step, state)| {
                    let (line, problem) = state_line(state);
                    row_item(style, div().child(step_line(*step)), Some((line.into(), if problem { p.danger } else { p.muted })), None).into_any_element()
                })
                .collect();
            part = part.child(group(style, rows));
        }
        if let Some(code) = &self.moving.compare {
            part = part.child(fact(style, compare_line(code, cx), p.ink));
        }
        if stage == Stage::Moved && idle {
            part = part.child(self.finish_rows(connection, style, cx));
        }
        if let Finish::Working(said) = &self.moving.finish {
            part = part.children(said.iter().map(|s| fact(style, s.clone(), p.muted)));
        }
        Some(part.children(note(self.note_at(Part::Move), style)))
    }

    /// Under a move not finished yet: Go back and Finish the move…, or what finishing would do.
    fn finish_rows(&self, connection: &Connection, style: &Style, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = style.palette;
        let bucket = connection.bucket_side().map(Connection::place).unwrap_or_default();
        let part = div().flex().flex_col().gap(px(8.));
        let cancel = || {
            text_button("move-finish-cancel", "Cancel", p.muted, style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.moving.finish = Finish::Idle;
                cx.notify();
            }))
        };
        match &self.moving.finish {
            Finish::Idle => part.child(
                buttons()
                    .child(secondary("move-back", "Go back to the bucket", style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_back(cx))))
                    .child(primary("move-finish-ask", "Finish the move…", style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.check_finish(cx)))),
            ),
            Finish::Listing => part.child(fact(style, "Looking at which devices are on pile's server…", p.muted)),
            Finish::Listed(Err(e)) => part.child(fact(style, e.clone(), p.danger)).child(buttons().child(cancel())),
            Finish::Listed(Ok(f)) if !f.waiting.is_empty() => part.child(fact(style, waiting_line(f, &bucket), p.danger)).child(
                buttons()
                    .child(secondary("move-finish-again", "Look again", style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.check_finish(cx))))
                    .child(cancel()),
            ),
            Finish::Listed(Ok(f)) => {
                let mut part = part;
                for line in finish_lines(f, &bucket) {
                    part = part.child(fact(style, line, p.ink));
                }
                let go = if f.account.is_some() { danger_button("move-finish", "Delete these keys", style) } else { primary("move-finish", "Finish", style) };
                part.child(buttons().child(go.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.finish_move(cx)))).child(cancel()))
            }
            Finish::Working(_) => part,
        }
    }

    /// The move's lines, as `move_part` shows them.
    pub(super) fn move_text(&self, connection: &Connection, cx: &App, out: &mut Vec<String>) {
        let stage = moving::stage(connection);
        if stage == Stage::Server && self.moving.steps.is_empty() {
            out.extend(note_line(self.note_at(Part::Move)).map(|n| n.0.to_string()));
            return;
        }
        let idle = !self.moving.running && self.moving.waiting.is_none();
        let (title, about) = match stage {
            Stage::Bucket => (MOVE_TITLE, MOVE_ABOUT),
            Stage::Moved => (MOVED_TITLE, MOVED_ABOUT),
            Stage::Back => (BACK_TITLE, BACK_ABOUT),
            Stage::Server => (MOVED_TITLE, "This device syncs through pile's server only."),
        };
        out.extend([title.to_owned(), about.to_owned()]);
        match stage {
            Stage::Bucket if idle && !self.moving.with_code && self.moves_with_cloudflare(connection, cx) => out.push("Move…".into()),
            Stage::Back if idle => out.push("Move again".into()),
            _ => {}
        }
        if stage == Stage::Bucket && idle {
            if self.moving.with_code {
                out.extend(["Setup code".into(), MOVE_CODE_ABOUT.into(), "Move".into(), "Cancel".into()]);
            } else if self.moves_with_cloudflare(connection, cx) {
                out.push("Use a setup code instead".into());
            } else {
                out.push("Move with a setup code…".into());
            }
        }
        if self.moving.waiting.as_ref().is_some_and(|c| !c.load(Ordering::Relaxed)) {
            push_asks(out, if matches!(self.moving.finish, Finish::Working(_)) { &TOKEN_ASKS } else { &ONTO_ASKS });
            out.push("Cancel".into());
        }
        for (step, state) in &self.moving.steps {
            out.push(format!("{} — {}", step_line(*step), state_line(state).0));
        }
        if let Some(code) = &self.moving.compare {
            out.push(compare_line(code, cx));
        }
        if stage == Stage::Moved && idle {
            let bucket = connection.bucket_side().map(Connection::place).unwrap_or_default();
            match &self.moving.finish {
                Finish::Idle => out.extend(["Go back to the bucket".into(), "Finish the move…".into()]),
                Finish::Listing => out.push("Looking at which devices are on pile's server…".into()),
                Finish::Listed(Err(e)) => out.extend([e.clone(), "Cancel".into()]),
                Finish::Listed(Ok(f)) if !f.waiting.is_empty() => out.extend([waiting_line(f, &bucket), "Look again".into(), "Cancel".into()]),
                Finish::Listed(Ok(f)) => {
                    out.extend(finish_lines(f, &bucket));
                    out.push(if f.account.is_some() { "Delete these keys" } else { "Finish" }.into());
                    out.push("Cancel".into());
                }
                Finish::Working(_) => {}
            }
        }
        if let Finish::Working(said) = &self.moving.finish {
            out.extend(said.iter().cloned());
        }
        out.extend(note_line(self.note_at(Part::Move)).map(|n| n.0.to_string()));
    }

    // ---- Moving ---------------------------------------------------------------------------

    /// Move…: one consent in the browser, then the move, pile's server put onto the bucket.
    pub fn start_move(&mut self, cx: &mut Context<Self>) {
        if self.moving.running || self.moving.waiting.is_some() {
            return;
        }
        let (Some(client), Some(bundle)) = (cloudflare_client(cx), server::shipped_bundle(cx)) else {
            return;
        };
        let (sign_in, open) = match SignIn::onto(&client) {
            Ok(started) => started,
            Err(failure) => {
                self.say(Part::Move, Note::Problem(failure.to_string().into()), cx);
                return;
            }
        };
        cx.open_url(&open);
        let cancel = Arc::new(AtomicBool::new(false));
        self.moving.waiting = Some(cancel.clone());
        self.say(Part::Move, Note::Busy("Waiting for Cloudflare in your browser: allow pile there to put its server in front of your bucket, then come back.".into()), cx);
        let consent = cx.background_spawn(async move { sign_in.finish(&cancel, sync::CONSENT_TIMEOUT) });
        cx.spawn(async move |this, cx| {
            let signed_in = consent.await;
            this.update(cx, |this, cx| {
                this.moving.waiting = None;
                match signed_in {
                    Ok(session) => {
                        let session = Arc::new(session);
                        this.begin_move(sync::MoveFrom::Install { session: session.clone(), bundle }, Some(session), cx);
                    }
                    Err(failure @ Failure::Cancelled) => this.say(Part::Move, Note::Done(failure.to_string().into()), cx),
                    Err(failure) => this.say(Part::Move, Note::Problem(failure.to_string().into()), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Move with `code` typed in: what the snapshots show.
    pub fn move_with(&mut self, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.move_code.update(cx, |input, cx| input.set_value(code.to_owned(), window, cx));
        self.move_with_code(window, cx);
    }

    /// Move with a setup code…: its field, focused.
    pub fn show_move_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.moving.with_code = true;
        self.move_code.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Move, with the setup code (or another device's invite) typed in.
    pub fn move_with_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.moving.running {
            return;
        }
        let code = self.move_code.read(cx).value().trim().to_owned();
        let code = match Invite::parse(&code) {
            Ok(code) => code,
            Err(_) => {
                self.say(Part::Move, Note::Problem("That isn't a code from pile's server or from one of your devices.".into()), cx);
                return;
            }
        };
        self.move_code.update(cx, |input, cx| input.set_value("", window, cx));
        self.moving.with_code = false;
        self.begin_move(sync::MoveFrom::Code(code), None, cx);
    }

    /// Move again, onto the server kept from the move this device went back from.
    pub fn move_again(&mut self, cx: &mut Context<Self>) {
        if !self.moving.running {
            self.begin_move(sync::MoveFrom::Again, None, cx);
        }
    }

    /// Runs the move, each step shown as it goes; lets go of `session` (the sign-in) once it ends.
    fn begin_move(&mut self, from: sync::MoveFrom, session: Option<Arc<Session>>, cx: &mut Context<Self>) {
        let moving = match sync::move_to_server(from, cx) {
            Ok(moving) => moving,
            Err(e) => {
                self.say(Part::Move, Note::Problem(e.into()), cx);
                return;
            }
        };
        self.moving.steps = Step::ALL.iter().map(|s| (*s, StepState::Waiting)).collect();
        self.moving.running = true;
        self.moving.compare = None;
        self.moving.finish = Finish::Idle;
        self.say(Part::Move, Note::Busy("Moving…".into()), cx);
        let sync::Moving { mut steps, done } = moving;
        cx.spawn(async move |this, cx| {
            while let Some((step, progress)) = steps.next().await {
                let shown = this.update(cx, |this, cx| {
                    let state = match progress {
                        Progress::Started => StepState::Doing,
                        Progress::Done(said) => StepState::Done(said),
                        Progress::Skipped(why) => StepState::Skipped(why),
                        Progress::Failed(why) => StepState::Failed(why),
                        Progress::Compare(code) => {
                            this.moving.compare = Some(code);
                            cx.notify();
                            return;
                        }
                    };
                    if step != Step::Register {
                        this.moving.compare = None;
                    }
                    if let Some((_, at)) = this.moving.steps.iter_mut().find(|(s, _)| *s == step) {
                        *at = state;
                    }
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
            let result = done.await;
            if let Some(session) = session {
                cx.background_spawn(async move { session.revoke() }).detach();
            }
            this.update(cx, |this, cx| {
                this.moving.running = false;
                this.moving.compare = None;
                let note = match result {
                    Ok(()) => Note::Done("Moved: this device syncs through pile's server. Check your notes are all there; go back to the bucket if anything's wrong. Once every device is on the server, finish the move.".into()),
                    Err(e) => Note::Problem(format!("Not moved: {e}").into()),
                };
                this.say(Part::Move, note, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Go back to the bucket.
    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        let note = match sync::move_back(cx) {
            Ok(()) => {
                self.moving.steps.clear();
                Note::Done("Back: this device syncs straight to the bucket again, with its own key.".into())
            }
            Err(e) => Note::Problem(e.into()),
        };
        self.say(Part::Move, note, cx);
    }

    /// Finish the move…: which devices are on the server, and what finishing deletes.
    pub fn check_finish(&mut self, cx: &mut Context<Self>) {
        self.moving.finish = Finish::Listing;
        cx.notify();
        let listing = sync::finishing(cx);
        cx.spawn(async move |this, cx| {
            let listed = listing.await;
            this.update(cx, |this, cx| {
                if matches!(this.moving.finish, Finish::Listing) {
                    this.moving.finish = Finish::Listed(listed);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Delete these keys (or Finish, for a key pile didn't make): one consent when there are
    /// keys, then each deleted, this device's last, and checked gone.
    pub fn finish_move(&mut self, cx: &mut Context<Self>) {
        let Finish::Listed(Ok(finishing)) = std::mem::take(&mut self.moving.finish) else {
            return;
        };
        if !finishing.waiting.is_empty() {
            self.moving.finish = Finish::Listed(Ok(finishing));
            return;
        }
        self.moving.finish = Finish::Working(Vec::new());
        if finishing.account.is_none() {
            self.run_finish(None, finishing, cx);
            return;
        }
        let Some(client) = cloudflare_client(cx) else {
            self.moving.finish = Finish::Idle;
            self.say(Part::Move, Note::Problem("This build of pile has no Cloudflare sign-in, so it can't delete the bucket's old keys. Delete them in Cloudflare's dashboard.".into()), cx);
            return;
        };
        let (sign_in, open) = match SignIn::tokens(&client) {
            Ok(started) => started,
            Err(failure) => {
                self.moving.finish = Finish::Idle;
                self.say(Part::Move, Note::Problem(failure.to_string().into()), cx);
                return;
            }
        };
        cx.open_url(&open);
        let cancel = Arc::new(AtomicBool::new(false));
        self.moving.waiting = Some(cancel.clone());
        self.say(Part::Move, Note::Busy("Waiting for Cloudflare in your browser: allow pile there to delete the bucket's old keys, then come back.".into()), cx);
        let consent = cx.background_spawn(async move { sign_in.finish(&cancel, sync::CONSENT_TIMEOUT) });
        cx.spawn(async move |this, cx| {
            let signed_in = consent.await;
            this.update(cx, |this, cx| {
                this.moving.waiting = None;
                match signed_in {
                    Ok(session) => this.run_finish(Some(Arc::new(session)), finishing, cx),
                    Err(failure) => {
                        this.moving.finish = Finish::Idle;
                        let note = if failure == Failure::Cancelled { Note::Done(failure.to_string().into()) } else { Note::Problem(failure.to_string().into()) };
                        this.say(Part::Move, note, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn run_finish(&mut self, session: Option<Arc<Session>>, finishing: Finishing, cx: &mut Context<Self>) {
        let run = match sync::finish_move(session.clone(), finishing, cx) {
            Ok(run) => run,
            Err(e) => {
                self.moving.finish = Finish::Idle;
                self.say(Part::Move, Note::Problem(e.into()), cx);
                return;
            }
        };
        self.say(Part::Move, Note::Busy("Finishing the move…".into()), cx);
        let sync::FinishRun { mut said, done } = run;
        cx.spawn(async move |this, cx| {
            while let Some(line) = said.next().await {
                let shown = this.update(cx, |this, cx| {
                    if let Finish::Working(lines) = &mut this.moving.finish {
                        lines.push(format!("{line}…"));
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
            let result = done.await;
            if let Some(session) = session {
                cx.background_spawn(async move { session.revoke() }).detach();
            }
            this.update(cx, |this, cx| {
                this.moving.finish = Finish::Idle;
                this.moving.steps.clear();
                let note = match result {
                    Ok(finished) => {
                        let mut said = match finished.deleted.len() {
                            0 => "Finished: this device syncs through pile's server only.".to_owned(),
                            n => format!("Finished: {n} old {} deleted. This device keeps no key to the bucket; it syncs through pile's server only.", if n == 1 { "key" } else { "keys" }),
                        };
                        if finished.still_taken {
                            said.push_str(" Cloudflare deleted this device's old key, but the bucket still took it a minute later: it may take a while longer to forget it.");
                        }
                        Note::Done(said.into())
                    }
                    Err(e) => Note::Problem(format!("Not finished: {e} Going back to the bucket still works.").into()),
                };
                this.say(Part::Move, note, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Stops waiting for the browser.
    pub fn cancel_move_wait(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.moving.waiting {
            cancel.store(true, Ordering::Relaxed);
        }
        if matches!(self.moving.finish, Finish::Working(_)) {
            self.moving.finish = Finish::Idle;
        }
        cx.notify();
    }
}

fn compare_line(code: &str, cx: &App) -> String {
    let device = if touch::enabled(cx) { "iPhone" } else { "Mac" };
    format!("This {device} shows {}: check the device that showed the code shows the same, and confirm there.", server::digits(code))
}

fn waiting_line(finishing: &Finishing, bucket: &str) -> String {
    let (verb, them) = if finishing.waiting.len() == 1 { ("syncs", "it") } else { ("sync", "each") };
    format!(
        "Not yet: {} still {verb} straight to {bucket}, or hasn't synced through pile's server since moving. Move {them} first (on it, Settings → Move to pile's server, with a code from Add a device… here), sync it once, then look again.",
        finishing.waiting.join(", ")
    )
}

fn finish_lines(finishing: &Finishing, bucket: &str) -> Vec<String> {
    if finishing.account.is_none() {
        return vec![format!(
            "{bucket}'s key was entered by hand: pile didn't make it, so finishing deletes nothing. Delete it in your provider's dashboard once you're sure."
        )];
    }
    let mut out = vec![format!("Every device is on pile's server. Finishing deletes these keys to {bucket}, which pile made:")];
    out.extend(finishing.tokens.iter().map(|t| format!("{} — {}", t.name, whose(t))));
    out.extend(finishing.unfinished.iter().map(|u| format!("{} — if it's there: adding {} didn't finish", u.name, u.device)));
    out.push(FINISH_AFTER.into());
    out
}
