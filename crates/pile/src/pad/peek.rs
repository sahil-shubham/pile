//! Note previews (`docs/PLAN-stems.md` S4, `docs/research/heptabase/method.md` 4.x and 5.6):
//! while the caret is on a link to a note, in any mode (Vim's Normal too), the note shows in a
//! card under the caret's line, read-only. No key, no click: the caret onto the link shows it,
//! the caret off it hides it. Of several links on a line, the one the caret is on decides.
//!
//! **What peeks.** Wiki links (`[[Name]]`, `[[Name|text]]`, `[[Name#Heading]]`, Obsidian's day
//! links, stems `[[.work]]`) and Markdown links to Markdown files, found as `gd` finds them
//! (`links::resolve`). Web addresses and links to other files show nothing; images keep their
//! own previews. A link that leads nowhere shows one quiet line: `gd` says "No note at …" for
//! it and makes nothing, so the card doesn't promise more.
//!
//! **Where.** As the image preview under the caret's line (`pile_editor::figure`) and the thread
//! card are: over the page, below the caret's line (above it when there's no room below), taking
//! no room, so no height on the page depends on the caret (PLAN-editor I4). While a thread card
//! is open there's no preview: the card is what's under that line. On a line that also shows an
//! image preview, the note's card lies over it.
//!
//! **What it shows.** The note's title (its first heading, a day's date, else its file name) and
//! path, then the note in pile's page styles at body size, up to about twelve rows, fading out
//! and scrolling inside past that; `[[x#Heading]]` starts at that heading. Read-only: each file
//! has one writer, and a preview that took typing would be a second. In private mode (D25) all of
//! it is shown made up, as the page is.
//!
//! **Cheap.** The file is found and read off the UI thread, at most its first 16 KB (from the
//! heading, for a link to one), and kept by path and modification time, so going back to a link
//! reads nothing. While a card shows, its file's time is looked at again once a second, off the
//! UI thread, so a note changed in another window or by sync shows as it is now. Typing on the
//! page only asks which link the caret's line has under the caret, and only on a line with a `[`.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Entity, Pixels, Subscription, Task, Window, anchored,
    deferred, div, point, px, size,
};
use pile_editor::{MarkdownEditor, ViewConfig};
use pile_markdown::{Assoc, Selection, Text};

use super::{Pad, day_title, in_view, is_markdown, page_config, row_height};
use crate::links::{self, Follow, Target};
use crate::style::Style;

/// The most of a note the card reads and shows.
const MAX_BYTES: usize = 16 * 1024;
/// How far into a note a heading is looked for.
const HEADING_WITHIN: u64 = 1024 * 1024;
/// The most rows of the note the card shows before it scrolls.
const ROWS: f32 = 12.0;
/// How often an open card's file is looked at again.
const CHECK_EVERY: Duration = Duration::from_secs(1);
/// The card's header and footer, and its gap from the caret's line.
const HEADER: f32 = 28.0;
const FOOTER: f32 = 24.0;
const GAP: f32 = 4.0;

/// What the page keeps for its preview.
#[derive(Default)]
pub(super) struct Peek {
    /// The link the caret is on.
    on: Option<Link>,
    shows: Option<Shows>,
    /// The note's read-only editor, made with the first note shown, and what keeps it in private
    /// mode with the page.
    editor: Option<(Entity<MarkdownEditor>, Subscription)>,
    /// Finding, reading, then watching the note.
    task: Option<Task<()>>,
    /// The folder's notes are being listed for a link only its name finds.
    waiting_for_names: bool,
    /// Where the card was last drawn.
    placed: Cell<Option<Bounds<Pixels>>>,
    /// The caret's line the last time the page had it laid out.
    line: Cell<Option<Bounds<Pixels>>>,
}

/// A link to peek at: what it names, the heading after its `#`, and the note it's in (for stems).
#[derive(Clone, Debug, PartialEq)]
struct Link {
    target: Target,
    part: Option<String>,
    note: Option<PathBuf>,
}

enum Shows {
    Note { rel: String, read: Arc<NoteRead> },
    Missing(String),
}

/// A note as read for its card.
#[derive(Debug)]
struct NoteRead {
    modified: Option<SystemTime>,
    title: String,
    text: Arc<str>,
}

/// What finding a link's note came to.
enum Found {
    Note(PathBuf, Arc<NoteRead>),
    Missing(String),
    /// Only the folder's notes, not listed yet, can say.
    Unlisted,
    /// Not a note: nothing to show.
    Nothing,
}

/// The preview as tests see it.
#[derive(Clone, Debug, PartialEq)]
pub struct PeekShown {
    /// The note's title and its path in the pile; empty for a missing note.
    pub title: String,
    pub path: String,
    /// The note's text as the card has it, from its heading for a link to one.
    pub text: String,
    /// The quiet line for a link that leads nowhere.
    pub missing: Option<String>,
    /// Where the card was last drawn.
    pub bounds: Option<Bounds<Pixels>>,
}

impl Pad {
    /// Keeps the preview with the caret: shows the note of the link it's on, hides it off one.
    pub(super) fn update_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.peek_link(window, cx);
        if link == self.peek.on {
            return;
        }
        self.peek.on = link.clone();
        self.peek.task = None;
        self.peek.waiting_for_names = false;
        if self.peek.shows.take().is_some() {
            cx.notify();
        }
        if let Some(link) = link {
            self.load_peek(link, window, cx);
        }
    }

    /// The folder's notes are listed: a link only a name could find is looked for again.
    pub(super) fn peek_names_listed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.peek.waiting_for_names) {
            self.peek.on = None;
            self.update_peek(window, cx);
        }
    }

    /// The link the caret is on, when the page may show a preview for it: not while a link is
    /// still being typed (its `[[` list open, or closed by Esc with the caret still in it), so
    /// the preview never covers the list. The caret right after a link's end is on it, where
    /// choosing from the list leaves it.
    fn peek_link(&self, window: &Window, cx: &App) -> Option<Link> {
        if self.embedded
            || self.card.is_some()
            || self.shown.is_none()
            || self.thread_card().is_some()
            || self.typing_link()
            || !self.editor_focused(window, cx)
        {
            return None;
        }
        let editor = self.editor.read(cx);
        let head = editor.selection().main().head();
        let text = editor.text();
        let line = text.line_at(head);
        let s = text.slice(line.from..line.to).to_string();
        if !s.contains('[') {
            return None;
        }
        let at = head - line.from;
        let (target, part) = links::written_link_at(&s, at).or_else(|| {
            let after_link = s[..at].ends_with(']') || s[..at].ends_with(')');
            after_link
                .then(|| links::written_link_at(&s, at - 1))
                .flatten()
        })?;
        if matches!(target, Target::Url(_)) {
            return None;
        }
        Some(Link {
            target,
            part,
            note: self.path(),
        })
    }

    /// Finds and reads `link`'s note off the UI thread, shows it, then looks at its file again
    /// every [`CHECK_EVERY`] while it shows.
    fn load_peek(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        let note_dir = self.note_dir();
        let root = self.root.clone();
        let days = self.pile.days();
        // A list gone stale may lack a note made since: a link it can't find lists them again.
        let notes = self
            .links
            .notes
            .as_ref()
            .filter(|(_, at)| at.elapsed() <= super::NAMES_FRESH)
            .map(|(n, _)| n.clone());
        self.peek.task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let (link_, note_dir, root, days, notes) = (
                    link.clone(),
                    note_dir.clone(),
                    root.clone(),
                    days.clone(),
                    notes.clone(),
                );
                let found = cx
                    .background_spawn(async move {
                        find(
                            &link_,
                            &note_dir,
                            &root,
                            &days,
                            notes.as_deref().map(Vec::as_slice),
                        )
                    })
                    .await;
                let watch = this
                    .update_in(cx, |this, window, cx| {
                        this.peek_found(&link, found, window, cx)
                    })
                    .unwrap_or(false);
                if !watch {
                    break;
                }
                cx.background_executor().timer(CHECK_EVERY).await;
            }
        }));
    }

    /// Shows what was found for `link`, if the caret is still on it. Whether to keep watching.
    fn peek_found(
        &mut self,
        link: &Link,
        found: Found,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.peek.on.as_ref() != Some(link) {
            return false;
        }
        match found {
            Found::Nothing => false,
            Found::Unlisted => {
                self.peek.waiting_for_names = true;
                self.list_notes(None, window, cx);
                false
            }
            Found::Missing(name) => {
                self.peek.shows = Some(Shows::Missing(name));
                cx.notify();
                false
            }
            Found::Note(path, read) => {
                if let Some(Shows::Note { read: shown, .. }) = &self.peek.shows
                    && Arc::ptr_eq(shown, &read)
                {
                    return true;
                }
                if self.peek.editor.is_none() {
                    let editor = new_editor(window, cx);
                    let follow =
                        cx.observe_global::<gpui_kit::base::input::DisplayTransform>(|this, cx| {
                            let transform = crate::private::transform(cx);
                            if let Some((editor, _)) = &this.peek.editor {
                                editor.update(cx, |editor, cx| {
                                    editor.set_display_transform(transform, cx)
                                });
                            }
                        });
                    self.peek.editor = Some((editor, follow));
                }
                if let Some((editor, _)) = &self.peek.editor {
                    // The caret (never drawn: the card never has focus) past the end, so the
                    // first line's markers stay hidden, as on a line the caret isn't on.
                    let end = read.text.len();
                    editor.update(cx, |editor, cx| {
                        editor.set_document(Text::from(&*read.text), Selection::cursor(end), cx)
                    });
                }
                let rel = path
                    .strip_prefix(&self.root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                self.peek.shows = Some(Shows::Note { rel, read });
                cx.notify();
                true
            }
        }
    }

    /// The preview's editor while it shows a note.
    pub(super) fn peek_editor(&self) -> Option<&Entity<MarkdownEditor>> {
        self.peek.on.as_ref()?;
        match self.peek.shows {
            Some(Shows::Note { .. }) => self.peek.editor.as_ref().map(|(editor, _)| editor),
            _ => None,
        }
    }

    /// The preview as it shows now, for tests.
    pub fn note_peek(&self, cx: &App) -> Option<PeekShown> {
        self.peek.on.as_ref()?;
        let bounds = self.peek.placed.get();
        Some(match self.peek.shows.as_ref()? {
            Shows::Note { read, rel, .. } => PeekShown {
                title: read.title.clone(),
                path: rel.clone(),
                text: self
                    .peek
                    .editor
                    .as_ref()
                    .map(|(e, _)| e.read(cx).text().to_string())
                    .unwrap_or_default(),
                missing: None,
                bounds,
            },
            Shows::Missing(name) => PeekShown {
                title: String::new(),
                path: String::new(),
                text: String::new(),
                missing: Some(missing_line(name)),
                bounds,
            },
        })
    }

    /// The card, `width` wide (the column's), under the caret's line, over the page.
    pub(super) fn render_peek(
        &self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.peek.placed.set(None);
        let line = self.peek.line.take();
        let shows = self
            .peek
            .shows
            .as_ref()
            .filter(|_| self.peek.on.is_some())?;
        if self.thread_card().is_some() || !self.editor_focused(window, cx) {
            return None;
        }
        let editor = self.editor.read(cx);
        let view = editor.bounds()?;
        let head = editor.selection().main().head();
        let at = match editor.bounds_for_offset(head, Assoc::After) {
            Some(at) if in_view(at, view) => {
                self.peek.line.set(Some(at));
                at
            }
            Some(_) => return None,
            // The page's rows are being laid out again (a style change, a click): the card stays
            // where it was for this frame, as the thread card does, and the next places it. Once
            // only: a line still not laid out on the next frame is off screen.
            None => {
                window.request_animation_frame();
                line?
            }
        };
        let style = Style::get(cx).clone();
        let p = style.palette;
        let page_style = style.markdown_editor(crate::view_mode(cx));
        let row = row_height(&page_style);
        let pad_x = style.space.chrome;

        let (card, height) = match shows {
            Shows::Missing(name) => {
                let height = row + px(16.);
                let card = div()
                    .h(height)
                    .px(pad_x)
                    .flex()
                    .items_center()
                    .text_color(p.muted)
                    .child(crate::private::shown(&missing_line(name), cx));
                (card, height)
            }
            Shows::Note { rel, read, .. } => {
                let (editor, _) = self.peek.editor.as_ref()?;
                let measured = editor.update(cx, |note, cx| {
                    note.set_style(page_style, cx);
                    px(note.measured_height(window))
                });
                let cap = row * ROWS;
                let body = measured.min(cap).max(row);
                let fades = measured > cap;
                let hint = self.peek_hint(cx);
                let footer = if hint.is_some() { px(FOOTER) } else { px(0.) };
                let height = px(HEADER) + body + px(8.) + footer;
                let card = div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(HEADER))
                            .px(pad_x)
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_size(style.type_.small_size)
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(p.ink)
                                    .child(crate::private::shown(&read.title, cx)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(p.muted)
                                    .child(crate::private::shown(rel, cx)),
                            ),
                    )
                    .child(
                        div()
                            .id("note-peek-body")
                            .relative()
                            .h(body + px(8.))
                            .px(pad_x)
                            .pb(px(8.))
                            // The note's text takes no clicks: the caret stays in the page.
                            .capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
                            .child(editor.clone())
                            .when(fades, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .bottom_0()
                                        .left_0()
                                        .right_0()
                                        .h(row * 1.5)
                                        .bg(gpui_kit::linear_gradient(
                                            180.,
                                            gpui_kit::linear_color_stop(p.paper.opacity(0.), 0.),
                                            gpui_kit::linear_color_stop(p.paper, 1.),
                                        )),
                                )
                            }),
                    )
                    .children(hint.map(|hint| {
                        div()
                            .h(px(FOOTER))
                            .px(pad_x)
                            .flex()
                            .items_center()
                            .border_t_1()
                            .border_color(p.faint)
                            .text_size(style.type_.small_size)
                            .text_color(p.muted.opacity(0.8))
                            .child(hint)
                    }));
                (card, height)
            }
        };
        // Under the caret's line, or above it when there's no room below.
        let below = at.bottom() + px(GAP);
        let top = if below + height > view.bottom() && at.top() - px(GAP) - height >= view.top() {
            at.top() - px(GAP) - height
        } else {
            below
        };
        let left = view.left();
        self.peek
            .placed
            .set(Some(Bounds::new(point(left, top), size(width, height))));
        let card = div()
            .id("note-peek")
            .debug_selector(|| "note-peek".to_owned())
            .w(width)
            .bg(p.paper)
            .border_1()
            .border_color(p.faint)
            .rounded(px(6.))
            .shadow_md()
            .overflow_hidden()
            .occlude()
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation()
            })
            .child(card);
        Some(
            deferred(
                anchored()
                    .position(point(left, top))
                    .snap_to_window_with_margin(px(8.))
                    .child(card),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// The keys that open the note, as the page takes them now. None on a touch screen.
    fn peek_hint(&self, cx: &App) -> Option<&'static str> {
        if crate::touch::enabled(cx) {
            None
        } else if self.vim.is_some() {
            Some("gd to open · gD or ⌘⇧-click in a new window")
        } else {
            Some("⌥↩ or ⌘-click to open · ⌘⇧-click in a new window")
        }
    }
}

fn missing_line(name: &str) -> String {
    format!("No note named {name} yet")
}

/// The card's editor: read-only, in the page's styles, with no room past the note's end.
fn new_editor(window: &mut Window, cx: &mut Context<Pad>) -> Entity<MarkdownEditor> {
    let style = Style::get(cx).markdown_editor(crate::view_mode(cx));
    let config = page_config(true, true, cx);
    let transform = crate::private::transform(cx);
    let view = ViewConfig {
        overscroll: px(0.),
        scroll_margin: px(0.),
        label: Some("Note preview".into()),
        line_numbers: crate::line_numbers(cx),
        images: crate::image_previews(cx).placement(),
        ..ViewConfig::default()
    };
    cx.new(|cx| {
        let mut editor = MarkdownEditor::new(Text::new(), config, style, window, cx);
        editor.set_view_config(view, cx);
        editor.set_display_transform(transform, cx);
        editor.set_highlighter(Some(crate::code_highlight::Syntect::shared(cx)), cx);
        editor
    })
}

/// Where `link` leads and, for a note, the note as read (off the UI thread).
fn find(
    link: &Link,
    note_dir: &Path,
    root: &Path,
    days: &Path,
    notes: Option<&[links::Note]>,
) -> Found {
    let note = link.note.as_deref();
    match links::resolve(&link.target, note, note_dir, root, days, notes) {
        Follow::Open(path) if is_markdown(&path) => match read(&path, link.part.as_deref()) {
            Ok(read) => Found::Note(path, read),
            Err(_) => Found::Nothing,
        },
        Follow::Open(_) | Follow::Url(_) => Found::Nothing,
        Follow::NotFound(name) => {
            // A link to another kind of file isn't a note that's missing.
            if let Target::Path(dest) = &link.target {
                let file = dest.split('#').next().unwrap_or("");
                let ext = Path::new(file).extension();
                if ext.is_some() && !is_markdown(Path::new(file)) {
                    return Found::Nothing;
                }
            }
            if notes.is_none() {
                Found::Unlisted
            } else {
                Found::Missing(name)
            }
        }
    }
}

type Cache = Mutex<HashMap<(PathBuf, Option<String>), Arc<NoteRead>>>;

/// Notes read for cards, by path and heading, kept while their file's time is the same.
static CACHE: LazyLock<Cache> = LazyLock::new(Default::default);

/// The most notes the cache keeps before it starts again.
const CACHED: usize = 64;

/// `path` as its card shows it: from `part`'s heading when it has one, at most [`MAX_BYTES`].
fn read(path: &Path, part: Option<&str>) -> std::io::Result<Arc<NoteRead>> {
    let modified = std::fs::metadata(path)?.modified().ok();
    let key = (path.to_path_buf(), part.map(str::to_owned));
    if let Some(read) = CACHE.lock().unwrap().get(&key)
        && read.modified.is_some()
        && read.modified == modified
    {
        return Ok(read.clone());
    }
    let within = if part.is_some() {
        HEADING_WITHIN
    } else {
        MAX_BYTES as u64
    };
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(within)
        .read_to_end(&mut bytes)?;
    let all = String::from_utf8_lossy(&bytes);
    let title = title_of(&all, path);
    let from = part.and_then(|p| heading_start(&all, p)).unwrap_or(0);
    let read = Arc::new(NoteRead {
        modified,
        title,
        text: cut(&all[from..], MAX_BYTES).into(),
    });
    let mut cache = CACHE.lock().unwrap();
    if cache.len() >= CACHED {
        cache.clear();
    }
    cache.insert(key, read.clone());
    Ok(read)
}

/// At most `max` bytes of `text`, ending at a line's end when it's cut.
fn cut(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let end = text[..end].rfind('\n').map_or(end, |i| i + 1);
    &text[..end]
}

/// A note's title: its first heading, a day page's date, else its file name.
fn title_of(text: &str, path: &Path) -> String {
    let body = pile_core::page::Page::parse(text).body().to_owned();
    if let Some(title) = body.lines().find_map(heading) {
        return title.to_owned();
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    match jiff::civil::Date::strptime("%Y-%m-%d", stem) {
        Ok(date) => day_title(date),
        Err(_) => stem.to_owned(),
    }
}

/// An ATX heading's text (`## Plan ##` → `Plan`).
fn heading(line: &str) -> Option<&str> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let line = &line[indent..];
    let hashes = line.len() - line.trim_start_matches('#').len();
    let rest = &line[hashes..];
    if !(1..=6).contains(&hashes) || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim_end();
    (!text.is_empty()).then_some(text)
}

/// Where the heading `part` names starts in `text`: its text as written (`[[x#Next steps]]`) or
/// as an anchor (`x.md#next-steps`), letters compared ignoring case.
fn heading_start(text: &str, part: &str) -> Option<usize> {
    let want = slug(part);
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if heading(line.trim_end()).is_some_and(|h| slug(h) == want) {
            return Some(at);
        }
        at += line.len();
    }
    None
}

fn slug(s: &str) -> String {
    s.trim()
        .chars()
        .filter_map(|c| match c {
            c if c.is_alphanumeric() => Some(c.to_lowercase().next().unwrap_or(c)),
            ' ' | '-' | '_' => Some('-'),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heading_is_found_by_its_text_or_its_anchor() {
        let text = "# Trip\n\nIntro.\n\n## Next steps ##\n\n- pack\n";
        let at = text.find("## Next").unwrap();
        assert_eq!(heading_start(text, "Next steps"), Some(at));
        assert_eq!(heading_start(text, "next-steps"), Some(at));
        assert_eq!(heading_start(text, "Nope"), None);
        assert_eq!(heading("#hashtag"), None);
        assert_eq!(heading("    # code"), None);
    }

    #[test]
    fn a_long_note_is_cut_at_a_lines_end() {
        let text = "ab\ncd\nef";
        assert_eq!(cut(text, 7), "ab\ncd\n");
        assert_eq!(cut(text, 100), text);
        assert_eq!(cut("é", 1), "");
    }
}
