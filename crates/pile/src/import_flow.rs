//! Importing an Obsidian vault (`pile_import`; `docs/research/import-obsidian.md` §7): File →
//! Import from Obsidian… on the Mac, and `pile import obsidian` on the command line.
//!
//! The window walks through it: the vaults Obsidian knows on this Mac (or any folder), then what
//! importing would do, read from the vault without writing anything (days, notes, links pointed at
//! renamed days, what stays plain text, what isn't brought), with a switch for days written
//! another way and one per top-level folder; into this pile or a new one, saying what that
//! changes; then the copy, and what it did, with the report note it left.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, FocusHandle, Focusable, FontWeight, IntoElement,
    PathPromptOptions, Render, ScrollHandle, Window, div, px,
};
use pile_core::PileDir;
use pile_import::{Done, Options, Plan, report};

use crate::settings_page::{fact, fine, group, primary, row_item, secondary, text_button, tilde, toggle};
use crate::style::Style;
use crate::windows;

gpui_kit::actions!(
    pile,
    [
        /// File → Import from Obsidian…: the import window, brought forward if it's open.
        ImportFromObsidian,
        /// Esc in the import window: closes it.
        CloseImport,
    ]
);

/// The window's key context.
pub const CONTEXT: &str = "Import";

/// Where the vault goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dest {
    /// The pile pile has open.
    This,
    /// A new pile in this folder (made by the import).
    New(PathBuf),
}

/// Where the import is.
pub enum Stage {
    /// Choosing a vault.
    Choose { vaults: Vec<PathBuf> },
    /// Reading it.
    Reading,
    /// What it would do.
    Ready(Arc<Plan>),
    /// Copying.
    Importing { done: Arc<AtomicUsize>, total: usize },
    /// What it did.
    Finished { plan: Arc<Plan>, done: Done },
    Failed(String),
}

pub struct ImportView {
    focus: FocusHandle,
    scroll: ScrollHandle,
    pile: PileDir,
    vault: Option<PathBuf>,
    options: Options,
    into: Dest,
    stage: Stage,
    /// Bumped by each new reading, so an older one finishing late is dropped.
    reading: u64,
}

impl Focusable for ImportView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

struct ImportWindow(gpui_kit::AnyWindowHandle, gpui_kit::WeakEntity<ImportView>);
impl gpui_kit::Global for ImportWindow {}

/// The import window and its view, while it's open.
pub fn window(cx: &App) -> Option<(gpui_kit::AnyWindowHandle, gpui_kit::Entity<ImportView>)> {
    let open = cx.try_global::<ImportWindow>()?;
    let view = open.1.upgrade()?;
    cx.windows().contains(&open.0).then_some((open.0, view))
}

/// Opens the import window, or brings it forward.
pub fn open(cx: &mut App) {
    if let Some((window, _)) = window(cx)
        && window
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let pile = windows::pile(cx);
    let options = windows::window_options("Import from Obsidian", 600., 720., cx);
    match gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| ImportView::new(pile, pile_import::known_vaults(), window, cx))
    }) {
        Ok((window, view)) => cx.set_global(ImportWindow(window, view.downgrade())),
        Err(error) => eprintln!("pile: couldn't open Import from Obsidian: {error}"),
    }
}

impl ImportView {
    pub fn new(pile: PileDir, vaults: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        ImportView {
            focus,
            scroll: ScrollHandle::new(),
            pile,
            vault: None,
            options: Options::default(),
            into: Dest::This,
            stage: Stage::Choose { vaults },
            reading: 0,
        }
    }

    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    /// The pile the import writes into.
    fn target(&self) -> PathBuf {
        match &self.into {
            Dest::This => self.pile.root().to_path_buf(),
            Dest::New(folder) => folder.clone(),
        }
    }

    /// Reads `vault` and shows what importing it would do.
    pub fn choose_vault(&mut self, vault: PathBuf, cx: &mut Context<Self>) {
        self.vault = Some(vault);
        self.options = Options::default();
        self.read(cx);
    }

    /// Where it goes; read again, since what's in the pile there changes what's copied.
    pub fn set_into(&mut self, into: Dest, cx: &mut Context<Self>) {
        self.into = into;
        self.read(cx);
    }

    pub fn set_lookalike_days(&mut self, on: bool, cx: &mut Context<Self>) {
        self.options.lookalike_days = on;
        self.read(cx);
    }

    pub fn set_folder(&mut self, folder: &str, bring: bool, cx: &mut Context<Self>) {
        if bring {
            self.options.leave_out.remove(folder);
        } else {
            self.options.leave_out.insert(folder.to_owned());
        }
        self.read(cx);
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.clone() else {
            return;
        };
        self.reading += 1;
        let reading = self.reading;
        // Keep showing the last plan while the next is read: a switch doesn't blank the window.
        if !matches!(self.stage, Stage::Ready(_)) {
            self.stage = Stage::Reading;
        }
        let pile = self.target();
        let options = self.options.clone();
        let task = cx.background_spawn(async move { pile_import::plan(&vault, &pile, &options) });
        cx.spawn(async move |this, cx| {
            let planned = task.await;
            this.update(cx, |this, cx| {
                if this.reading != reading {
                    return;
                }
                this.stage = match planned {
                    Ok(plan) => Stage::Ready(Arc::new(plan)),
                    Err(e) => Stage::Failed(format!("Couldn't read the vault: {e}.")),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Copies the vault into the pile, as the plan says.
    pub fn import(&mut self, cx: &mut Context<Self>) {
        let Stage::Ready(plan) = &self.stage else {
            return;
        };
        let plan = plan.clone();
        let pile = self.pile.at(self.target());
        let count = Arc::new(AtomicUsize::new(0));
        self.stage = Stage::Importing {
            done: count.clone(),
            total: plan.items.len(),
        };
        let task = cx.background_spawn({
            let plan = plan.clone();
            let count = count.clone();
            async move {
                let now = pile_core::time::now();
                pile_import::apply(&plan, &pile, &now, &mut |n, _| count.store(n, Ordering::Relaxed))
            }
        });
        // The count, a few times a second, until it's done.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                let going = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        matches!(this.stage, Stage::Importing { .. })
                    })
                    .unwrap_or(false);
                if !going {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.stage = match result {
                    Ok(done) => Stage::Finished { plan, done },
                    Err(e) => Stage::Failed(format!("The import stopped: {e}. What was copied stays; importing again brings the rest.")),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Import This Vault".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(vault) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| this.choose_vault(vault, cx)).ok();
            }
        })
        .detach();
    }

    fn choose_new_pile(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Make the New Pile Here".into()),
        });
        let name = self
            .vault
            .as_ref()
            .and_then(|v| v.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Imported".into());
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(folder) = paths.into_iter().next()
            {
                let pile = new_pile_in(&folder, &name);
                this.update(cx, |this, cx| this.set_into(Dest::New(pile), cx)).ok();
            }
        })
        .detach();
    }

    fn close(&mut self, window: &mut Window) {
        window.remove_window();
    }
}

/// A folder for a new pile in `folder`, named after the vault, that isn't there yet.
fn new_pile_in(folder: &Path, name: &str) -> PathBuf {
    let base = format!("{name} pile");
    (1..)
        .map(|n| if n == 1 { folder.join(&base) } else { folder.join(format!("{base} {n}")) })
        .find(|p| std::fs::symlink_metadata(p).is_err())
        .expect("a free name")
}

impl Render for ImportView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let body: AnyElement = match &self.stage {
            Stage::Choose { vaults } => self.choosing(vaults, &style, cx),
            Stage::Reading => fact(&style, "Reading the vault… Nothing in it is changed.", p.muted).into_any_element(),
            Stage::Ready(plan) => self.ready(plan.clone(), &style, cx),
            Stage::Importing { done, total } => importing(done.load(Ordering::Relaxed), *total, &style),
            Stage::Finished { plan, done } => self.finished(plan.clone(), done.clone(), &style, cx),
            Stage::Failed(problem) => div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(div().text_color(p.danger).child(problem.clone()))
                .child(div().child(
                    secondary("import-back", "Choose Another Vault", &style).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            this.vault = None;
                            this.stage = Stage::Choose {
                                vaults: pile_import::known_vaults(),
                            };
                            cx.notify();
                        },
                    )),
                ))
                .into_any_element(),
        };
        let footer = match &self.stage {
            Stage::Ready(plan) => Some(self.ready_footer(plan.clone(), &style, cx)),
            _ => None,
        };
        let _ = window;
        div()
            .id("import")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(p.paper)
            .text_color(p.ink)
            .font_family(style.type_.body_family.clone())
            .text_size(style.type_.ui_size)
            .line_height(gpui_kit::relative(1.45))
            .on_action(cx.listener(|this, _: &CloseImport, window, _| this.close(window)))
            .on_action(cx.listener(|this, _: &crate::CloseWindow, window, _| this.close(window)))
            .child(windows::titlebar(&style, "Import from Obsidian", None::<gpui_kit::Div>))
            .child(
                div()
                    .id("import-scroll")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(20.))
                            .px(style.space.chrome * 2.)
                            .pt(px(12.))
                            .pb(px(40.))
                            .max_w(px(640.))
                            .child(body),
                    ),
            )
            // Where it goes and Import stay in view however long the summary is.
            .children(footer.map(|footer| {
                div()
                    .flex_none()
                    .border_t_1()
                    .border_color(p.faint.opacity(0.6))
                    .px(style.space.chrome * 2.)
                    .pt(px(14.))
                    .pb(px(18.))
                    .child(div().max_w(px(640.)).child(footer))
            }))
    }
}

impl ImportView {
    fn choosing(&self, vaults: &[PathBuf], style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let rows: Vec<AnyElement> = vaults
            .iter()
            .enumerate()
            .map(|(i, vault)| {
                let name = vault.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let path = vault.clone();
                row_item(
                    style,
                    div().font_weight(FontWeight::MEDIUM).child(name),
                    Some((tilde(vault).into(), p.muted)),
                    Some(
                        secondary(("import-vault", i), "Choose", style)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.choose_vault(path.clone(), cx)
                            }))
                            .into_any_element(),
                    ),
                )
                .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(div().text_color(p.muted).child(
                "pile copies your vault into a pile: daily notes become pile days, everything else keeps its folders. Your vault isn't changed, and Obsidian keeps working on it.",
            ))
            .when(!rows.is_empty(), |d| {
                d.child(fact(style, "Vaults Obsidian knows on this Mac", p.muted))
                    .child(group(style, rows))
            })
            .child(div().flex().child(
                primary("import-choose-folder", "Choose a Folder…", style)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.choose_folder(cx))),
            ))
            .into_any_element()
    }

    fn ready(&self, plan: Arc<Plan>, style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let lines = report::summary(&plan);
        let mut list = div().flex().flex_col().gap(px(8.));
        for line in lines {
            list = list.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(div().flex_none().text_color(p.muted).child("•"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                gpui_kit::StyledText::new(format!("{} {}", line.lead, line.rest)).with_highlights([(
                                    0..line.lead.len(),
                                    gpui_kit::HighlightStyle {
                                        font_weight: Some(FontWeight::SEMIBOLD),
                                        ..Default::default()
                                    },
                                )]),
                            ),
                    ),
            );
        }

        // Switches: days written another way, and each top-level folder.
        let mut switches: Vec<AnyElement> = Vec::new();
        if !plan.lookalikes.is_empty() {
            let on = self.options.lookalike_days;
            switches.push(
                row_item(
                    style,
                    div().child("Make them days too"),
                    Some((
                        format!(
                            "Named like days, written differently: {}",
                            plan.lookalikes.iter().take(3).map(|l| stem(&l.from)).collect::<Vec<_>>().join(" · ")
                        )
                        .into(),
                        p.muted,
                    )),
                    Some(
                        div()
                            .id("import-lookalikes")
                            .cursor_pointer()
                            .child(toggle(on, style))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_lookalike_days(!on, cx)))
                            .into_any_element(),
                    ),
                )
                .into_any_element(),
            );
        }
        for (i, (folder, files)) in plan.folders.iter().enumerate() {
            let bring = !self.options.leave_out.contains(folder);
            let name = folder.clone();
            switches.push(
                row_item(
                    style,
                    div().child(folder.clone()),
                    Some((report::plural_files(*files).into(), p.muted)),
                    Some(
                        div()
                            .id(("import-folder", i))
                            .cursor_pointer()
                            .child(toggle(bring, style))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_folder(&name, !bring, cx)))
                            .into_any_element(),
                    ),
                )
                .into_any_element(),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .text_size(style.type_.ui_size * 1.125)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(report::title(&plan)),
            )
            .child(list)
            .when(!switches.is_empty(), |d| {
                d.child(fact(style, "What to bring", p.muted)).child(group(style, switches))
            })
            .into_any_element()
    }

    /// Where it goes, what that changes, and Import.
    fn ready_footer(&self, plan: Arc<Plan>, style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let here = self.into == Dest::This;
        let changes: String = match &self.into {
            Dest::This => format!(
                "Into this pile, {}: {} and {} are added beside what's there. Nothing in it is changed or replaced.",
                tilde(self.pile.root()),
                report::plural_days(plan.day_items()),
                report::plural_notes(plan.notes()),
            ),
            Dest::New(folder) => format!(
                "Into a new pile, {}. This pile isn't touched; the new one is a folder you can look through in Finder.",
                tilde(folder)
            ),
        };
        let nothing = plan.items.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(chip("import-into-this", "This pile", here, style).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.set_into(Dest::This, cx)),
                    ))
                    .child(chip("import-into-new", "A new pile…", !here, style).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.choose_new_pile(cx)),
                    )),
            )
            .child(fact(style, changes, p.muted))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .when(!nothing, |d| {
                        d.child(
                            primary("import-go", "Import", style)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.import(cx))),
                        )
                    })
                    .child(
                        text_button("import-other", "Choose Another Vault", p.accent, style).on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.vault = None;
                                this.stage = Stage::Choose {
                                    vaults: pile_import::known_vaults(),
                                };
                                cx.notify();
                            },
                        )),
                    ),
            )
            .when(nothing, |d| d.child(fact(style, "Everything in this vault is in the pile already.", p.muted)))
            .into_any_element()
    }

    fn finished(&self, plan: Arc<Plan>, done: Done, style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let pile = self.target();
        let here = self.into == Dest::This;
        let mut said = format!(
            "{}, {} and {} are in {}. Their history in pile starts here.",
            capitalized(&report::plural_days(done.days)),
            report::plural_notes(done.notes),
            report::plural_other_files(done.files),
            tilde(&pile),
        );
        if plan.links > 0 {
            said.push_str(&format!(" {} now point at the new day names.", capitalized(&report::plural_links(plan.links))));
        }
        let report = done.report.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .text_size(style.type_.ui_size * 1.125)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{} is imported", plan.name)),
            )
            .child(div().child(said))
            .when(!done.problems.is_empty(), |d| {
                d.child(div().text_color(p.danger).child(format!(
                    "{} couldn't be copied; the report lists {}.",
                    report::plural_files(done.problems.len()),
                    if done.problems.len() == 1 { "it" } else { "them" }
                )))
            })
            .child(div().text_color(p.muted).child(
                "The report, a note in the pile, lists what came in where, what was left as it is and why, and anything worth a look.",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .when_some(report.filter(|_| here), |d, report| {
                        d.child(primary("import-report", "Open the Report", style).on_click(cx.listener(
                            move |_, _: &ClickEvent, window, cx| {
                                windows::open(&report, None, cx);
                                window.remove_window();
                            },
                        )))
                    })
                    .child(
                        secondary("import-finder", "Show in Finder", style)
                            .on_click(move |_: &ClickEvent, _, cx| cx.reveal_path(&pile)),
                    ),
            )
            .into_any_element()
    }
}

fn importing(done: usize, total: usize, style: &Style) -> AnyElement {
    let p = style.palette;
    let share = if total == 0 { 1. } else { done as f32 / total as f32 };
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(div().child(format!("Copying {} of {}…", report::group(done), report::group(total))))
        .child(
            div()
                .h(px(6.))
                .w_full()
                .rounded_full()
                .bg(p.faint.opacity(0.4))
                .child(div().h_full().rounded_full().bg(p.accent).w(gpui_kit::relative(share))),
        )
        .child(fact(style, "Your vault isn't changed. If this stops part way, importing again brings the rest.", p.muted))
        .into_any_element()
}

fn chip(id: &'static str, text: &'static str, selected: bool, style: &Style) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = style.palette;
    div()
        .id(id)
        .flex_none()
        .h(px(30.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded_full()
        .border_1()
        .cursor_pointer()
        .text_size(fine(style))
        .map(|d| {
            if selected {
                d.bg(p.accent.opacity(0.14)).border_color(p.accent.opacity(0.7)).text_color(p.accent)
            } else {
                d.border_color(p.faint).text_color(p.ink).hover(|d| d.bg(p.faint.opacity(0.2)))
            }
        })
        .child(text)
}

fn stem(rel: &str) -> String {
    let file = rel.rsplit('/').next().unwrap_or(rel);
    file.strip_suffix(".md").unwrap_or(file).to_owned()
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

// ---- The command line ---------------------------------------------------------------------------

pub const USAGE: &str = "usage: pile import obsidian <vault> [<pile>] [--dry-run] [--leave-out FOLDER]... [--lookalikes-as-notes]

Copies an Obsidian vault into a pile (by default $PILE_DIR, else ~/Pile; a folder that isn't there
yet becomes a new pile). Daily notes become days/YYYY-MM-DD.md, everything else keeps its folders,
and links to renamed days point at the new names. The vault is only read.

  --dry-run              print what it would do, and every file's place, writing nothing
  --leave-out FOLDER     don't bring this top-level folder (repeatable)
  --lookalikes-as-notes  keep notes named like days in another format as notes";

/// `pile import obsidian …`. Returns the exit code.
pub fn cli(args: &[String]) -> i32 {
    let mut args = args.iter();
    if args.next().map(String::as_str) != Some("obsidian") {
        eprintln!("{USAGE}");
        return 2;
    }
    let mut paths = Vec::new();
    let mut dry_run = false;
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "--lookalikes-as-notes" => options.lookalike_days = false,
            "--leave-out" => match args.next() {
                Some(folder) => {
                    options.leave_out.insert(folder.trim_matches('/').to_owned());
                }
                None => {
                    eprintln!("{USAGE}");
                    return 2;
                }
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return 0;
            }
            a if a.starts_with('-') => {
                eprintln!("pile import: unknown option {a}\n{USAGE}");
                return 2;
            }
            path => paths.push(PathBuf::from(path)),
        }
    }
    let (vault, pile) = match paths.as_slice() {
        [vault] => (std::path::absolute(vault).unwrap_or(vault.clone()), None),
        [vault, pile] => (std::path::absolute(vault).unwrap_or(vault.clone()), Some(pile.clone())),
        _ => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    let here = match PileDir::from_env() {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("pile import: {e}");
            return 1;
        }
    };
    let pile = match pile {
        Some(path) => here.at(std::path::absolute(&path).unwrap_or(path)),
        None => here,
    };
    let plan = match pile_import::plan(&vault, pile.root(), &options) {
        Ok(plan) => plan,
        Err(e) => {
            eprintln!("pile import: {e}");
            return 1;
        }
    };
    let unknown: BTreeSet<&String> = options
        .leave_out
        .iter()
        .filter(|f| !plan.folders.iter().any(|(g, _)| g == *f))
        .collect();
    for folder in unknown {
        eprintln!("pile import: the vault has no top-level folder “{folder}”");
    }
    println!("{}", report::text(&plan));
    println!("Into: {}", pile.root().display());
    if dry_run {
        println!("\nWhere each file goes:");
        for item in &plan.items {
            let links = if item.links > 0 {
                format!("  ({})", report::plural_links(item.links))
            } else {
                String::new()
            };
            if item.from == item.to {
                println!("  {}{links}", item.to);
            } else {
                println!("  {} ← {}{links}", item.to, item.from);
            }
        }
        println!("\nDry run: nothing was written.");
        return 0;
    }
    let now = pile_core::time::now();
    let total = plan.items.len();
    let mut last = 0;
    let done = pile_import::apply(&plan, &pile, &now, &mut |n, of| {
        if n == of || n >= last + 200 {
            last = n;
            eprint!("\rCopying {n} of {of}…");
        }
    });
    if total > 0 {
        eprintln!();
    }
    match done {
        Ok(done) => {
            println!(
                "Imported {}, {} and {}; {} started.",
                report::plural_days(done.days),
                report::plural_notes(done.notes),
                report::plural_other_files(done.files),
                plural_histories(done.histories),
            );
            for problem in &done.problems {
                eprintln!("  {problem}");
            }
            if let Some(report) = &done.report {
                println!("The report: {}", report.display());
            }
            if done.problems.is_empty() { 0 } else { 1 }
        }
        Err(e) => {
            eprintln!("pile import: {e}");
            1
        }
    }
}

fn plural_histories(n: usize) -> String {
    format!("{} {}", report::group(n), if n == 1 { "history" } else { "histories" })
}
