//! A note as one standalone page: the rendered body inside pile's look (its paper, ink and accent, light or dark as
//! the reader's system is, one monospaced column), the link preview's tags, and `noindex` unless the person
//! sharing chose otherwise. No JavaScript and nothing fetched from elsewhere: the CSS is in the page, fonts are
//! the reader's own (`docs/research/sharing.md` §6 on why none are embedded), images sit beside it.

use std::fmt::Write as _;

use pile_markdown::Colour;

use crate::render::{self, Resolve, colour_class, escape};

/// pile's colours for one appearance, as `0xRRGGBB` (`pile::style::Palette`, which a test in `pile` holds these
/// to, with the code colours of `pile_editor::code_colours`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub paper: u32,
    pub ink: u32,
    pub muted: u32,
    pub faint: u32,
    pub accent: u32,
    /// A highlight's colour over this paper, as alpha (`Style::highlight_tint`).
    pub highlight_alpha: f32,
    /// Code by class, `pile_editor::CodeClass` order: plain, comment, string, number, keyword, type, function,
    /// constant, operator.
    pub code: [u32; 9],
}

pub const LIGHT: Palette = Palette {
    paper: 0xFBFAF7,
    ink: 0x1F1D1A,
    muted: 0x77736B,
    faint: 0xB4AFA6,
    accent: 0x2F6AA3,
    highlight_alpha: 0.65,
    code: [
        0x1F1D1A, 0x77736B, 0x4E7A3A, 0x9A5B13, 0x8A3F8F, 0x1E7A7A, 0x2F6AA3, 0xA8433A, 0x5F5B54,
    ],
};

pub const DARK: Palette = Palette {
    paper: 0x1B1A18,
    ink: 0xE8E5DF,
    muted: 0x9A958C,
    faint: 0x5E5A54,
    accent: 0x86AEDB,
    highlight_alpha: 0.30,
    code: [
        0xE8E5DF, 0x9A958C, 0x9CC28A, 0xE0A86A, 0xC59BD8, 0x7CC4C0, 0x86AEDB, 0xE59A8F, 0xB4AFA6,
    ],
};

/// What a page says about itself beyond its note.
#[derive(Clone, Debug, Default)]
pub struct PageOptions<'a> {
    /// The note's name: the page's title and its preview's.
    pub title: &'a str,
    /// The page's own address, for the preview (`og:url`), when known.
    pub url: Option<&'a str>,
    /// Whether search engines may list it. Off unless chosen, for each share.
    pub index: bool,
}

/// A rendered page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub html: String,
    /// The first lines a link preview shows.
    pub description: String,
}

/// `note` (a whole note file: its frontmatter, pile's metadata, is left out) as a page.
pub fn render(note: &str, options: &PageOptions<'_>, resolve: &dyn Resolve) -> Page {
    let body = &note[pile_markdown::events::body_start(note)..];
    let scan = render::scan(body);
    let article = render::body_html(body, resolve);
    let title = escape(options.title);
    let description = escape(&scan.description);
    let mut html = String::with_capacity(article.len() + 8 * 1024);
    html.push_str("<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    if !options.index {
        html.push_str("<meta name=\"robots\" content=\"noindex, nofollow\">\n");
    }
    html.push_str("<meta name=\"referrer\" content=\"no-referrer\">\n");
    html.push_str("<meta name=\"color-scheme\" content=\"light dark\">\n");
    let _ = writeln!(html, "<title>{title}</title>");
    if !description.is_empty() {
        let _ = writeln!(
            html,
            "<meta name=\"description\" content=\"{description}\">"
        );
    }
    html.push_str("<meta property=\"og:type\" content=\"article\">\n");
    let _ = writeln!(html, "<meta property=\"og:title\" content=\"{title}\">");
    if !description.is_empty() {
        let _ = writeln!(
            html,
            "<meta property=\"og:description\" content=\"{description}\">"
        );
    }
    if let Some(url) = options.url {
        let _ = writeln!(
            html,
            "<meta property=\"og:url\" content=\"{}\">",
            escape(url)
        );
    }
    html.push_str("<meta name=\"twitter:card\" content=\"summary\">\n");
    html.push_str("<style>\n");
    html.push_str(&css());
    html.push_str("</style>\n</head>\n<body>\n<main>\n<article>\n");
    if !scan.starts_with_title {
        let _ = writeln!(html, "<h1 class=\"title\">{title}</h1>");
    }
    html.push_str(&article);
    html.push_str("</article>\n</main>\n<footer>Shared with pile</footer>\n</body>\n</html>\n");
    Page {
        html,
        description: scan.description,
    }
}

fn hex(rgb: u32) -> String {
    format!("#{rgb:06x}")
}

fn rgba(rgb: u32, alpha: f32) -> String {
    format!(
        "rgba({},{},{},{alpha})",
        (rgb >> 16) & 0xff,
        (rgb >> 8) & 0xff,
        rgb & 0xff
    )
}

/// One appearance's colours as CSS variables.
fn variables(p: &Palette) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "--paper:{};--ink:{};--muted:{};--faint:{};--accent:{};--quote:{};--code-bg:{};--head-bg:{};--rule:{};",
        hex(p.paper),
        hex(p.ink),
        hex(p.muted),
        hex(p.faint),
        hex(p.accent),
        // `Style::markdown_editor`: a quote is the ink at 78 %, code on the faint colour at 22 %, a table's head
        // at 12 %.
        rgba(p.ink, 0.78),
        rgba(p.faint, 0.22),
        rgba(p.faint, 0.12),
        hex(p.faint),
    );
    for colour in Colour::ALL {
        let _ = write!(
            out,
            "--hl-{}:{};",
            colour_class(colour),
            rgba(colour.rgb(), p.highlight_alpha)
        );
    }
    for (class, rgb) in p.code.iter().enumerate().skip(1) {
        let _ = write!(out, "--c{class}:{};", hex(*rgb));
    }
    out
}

/// The page's style: pile's page as the editor draws it (`pile::style`): Iosevka if the reader has it, else their
/// system's monospace, 16 px at 1.65, headings bold on Typora's 2 / 1.5 / 1.25 em scale at 1.4, the column at
/// most 854 px, markers' colour for rules, the accent only for links.
pub fn css() -> String {
    let mut css = String::with_capacity(4096);
    let _ = writeln!(css, ":root{{{}}}", variables(&LIGHT));
    let _ = writeln!(
        css,
        "@media (prefers-color-scheme:dark){{:root{{{}}}}}",
        variables(&DARK)
    );
    css.push_str(STYLE);
    for colour in Colour::ALL {
        let name = colour_class(colour);
        let _ = writeln!(css, "mark.{name}{{background:var(--hl-{name})}}");
    }
    for class in 1..=8 {
        let _ = writeln!(css, ".c{class}{{color:var(--c{class})}}");
    }
    css
}

const STYLE: &str = "\
*,*::before,*::after{box-sizing:border-box}
html{background:var(--paper);color:var(--ink);-webkit-text-size-adjust:100%;text-size-adjust:100%}
body{margin:0;font:16px/1.65 Iosevka,\"Iosevka Term\",ui-monospace,\"SF Mono\",SFMono-Regular,Menlo,Consolas,\"DejaVu Sans Mono\",monospace;font-variant-ligatures:none;overflow-wrap:break-word}
main{max-width:918px;margin:0 auto;padding:40px 32px 24px}
article>:first-child{margin-top:0}
h1,h2,h3,h4,h5,h6{font-weight:700;line-height:1.4;margin:1.2em 0 .5em}
h1{font-size:2em}h2{font-size:1.5em}h3{font-size:1.25em}h4,h5,h6{font-size:1em}
p,ul,ol,blockquote,pre,.table{margin:0 0 .9em}
a{color:var(--accent);text-decoration:underline;text-decoration-thickness:1px;text-underline-offset:.18em}
strong{font-weight:700}
del{color:var(--muted)}
mark{color:inherit;border-radius:2px;padding:0 .1em}
code{font:inherit;background:var(--code-bg);border-radius:3px;padding:0 .25em}
pre{background:var(--code-bg);border-radius:4px;padding:.7em 1ch;overflow-x:auto;line-height:1.5}
pre code{background:none;padding:0;white-space:pre}
code.math{background:none;font-style:italic;padding:0}
code.math.display{display:block;text-align:center;margin:.4em 0}
pre.math{background:none;text-align:center;font-style:italic}
blockquote{color:var(--quote);border-left:2px solid var(--faint);padding:0 0 0 1.5ch;margin-left:0}
ul,ol{padding-left:4ch}
li{margin:.1em 0}
li>ul,li>ol{margin:0}
li.task{list-style:none;position:relative}
li.task>.box,li.task>p>.box{position:absolute;left:-2.8ch;top:.32em;width:1em;height:1em;border:1.5px solid var(--faint);border-radius:3px}
li.done>.box,li.done>p>.box{background:var(--accent);border-color:var(--accent)}
li.done>.box::after,li.done>p>.box::after{content:\"\";position:absolute;left:.3em;top:.08em;width:.25em;height:.5em;border:solid var(--paper);border-width:0 .13em .13em 0;transform:rotate(45deg)}
li.done>.t,li.done>p>.t{color:var(--muted);text-decoration:line-through}
hr{border:0;border-top:1px solid var(--rule);margin:1.6em 0}
.table{overflow-x:auto}
table{border-collapse:collapse}
th,td{border:1px solid var(--faint);padding:.3ch .75ch;vertical-align:top}
th{background:var(--head-bg);font-weight:700;text-align:left}
img{max-width:100%;height:auto;vertical-align:bottom;border-radius:2px}
.missing{color:var(--muted);font-style:italic}
.source{white-space:pre-wrap;color:var(--muted)}
.title{margin-bottom:.8em}
footer{max-width:918px;margin:0 auto;padding:8px 32px 40px;color:var(--muted);font-size:12px}
@media (max-width:600px){body{font-size:15px}main{padding:24px 18px 16px}footer{padding:8px 18px 32px}h1{font-size:1.7em}h2{font-size:1.35em}ul,ol{padding-left:3.2ch}}
@media print{html{background:#fff;color:#000}main{max-width:none}footer{display:none}}
";
