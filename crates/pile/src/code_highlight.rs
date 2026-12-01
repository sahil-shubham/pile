//! pile's code highlighter (docs/PLAN-editor.md D17, `e6/code-images.md` §1.4): syntect's default Sublime grammars
//! with the pure-Rust regex engine, scopes collapsed into the editor's nine [`CodeClass`]es by gpu-lexer's
//! `classFromScopes` (`packages/training/src/classes.js`) with changes measured on Sahil's fences
//! (`e6/code-images.md` §1.3): a shell command and a Go call are functions (`variable.function.shell`, `.go`; Python's
//! calls stay plain, as Shiki has them), and a shell option's dashes, a line continuation and an unquoted word (an
//! assignment's value) are plain, as arguments are.
//!
//! - **Languages:** the fence's word through [`ALIASES`], then syntect's own names and extensions, case aside.
//!   Pandoc's `{.python}` reads as `python`.
//! - **Plain:** an unlabelled fence, `text` and its kin, and every language without a grammar: in Sahil's notes
//!   unlabelled fences are mostly output, trees and prose (§1.4), and colouring those is false colour.
//! - **Cost:** the grammars load on first use (about 2 ms) and each compiles its patterns lazily (15–38 ms the first
//!   time a language is seen); [`Syntect::preload`] does both for the common languages off the UI thread.

use std::ops::Range;
use std::sync::{Arc, LazyLock, Once};

use gpui_kit::{App, AppContext};
use pile_editor::{CodeClass, Highlighter};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

/// Fence words that name a grammar under another name (lower case), or `None` for plain.
pub const ALIASES: &[(&str, Option<&str>)] = &[
    // Shell, the most common fence in Sahil's notes (bash and sh are 47% of the labelled ones).
    ("sh", Some("bash")),
    ("shell", Some("bash")),
    ("zsh", Some("bash")),
    ("console", Some("bash")),
    ("shell-session", Some("bash")),
    ("terminal", Some("bash")),
    ("py", Some("python")),
    ("python3", Some("python")),
    ("golang", Some("go")),
    ("js", Some("javascript")),
    ("jsx", Some("javascript")),
    ("mjs", Some("javascript")),
    ("cjs", Some("javascript")),
    // No TypeScript grammar among the defaults: JavaScript's reads most of it.
    ("ts", Some("javascript")),
    ("tsx", Some("javascript")),
    ("typescript", Some("javascript")),
    ("jsonc", Some("json")),
    ("json5", Some("json")),
    ("jsonl", Some("json")),
    ("yml", Some("yaml")),
    ("rs", Some("rust")),
    ("rb", Some("ruby")),
    ("c++", Some("c++")),
    ("cpp", Some("c++")),
    ("objc", Some("objective-c")),
    ("md", Some("markdown")),
    ("patch", Some("diff")),
    ("make", Some("makefile")),
    ("dockerfile", None),
    ("text", None),
    ("txt", None),
    ("plain", None),
    ("plaintext", None),
    ("output", None),
    ("log", None),
    ("none", None),
    ("mermaid", None),
    ("math", None),
];

/// The languages loaded ahead of first use: Sahil's most common fences (§1.3).
const PRELOAD: &[(&str, &str)] = &[
    ("bash", "if [ -n \"$X\" ]; then echo \"$(date)\" | grep -v x > /dev/null 2>&1; fi # c\nfor f in *.md; do cat <<EOF\n$f\nEOF\ndone\n"),
    ("go", "package main\n\nimport \"fmt\"\n\n// F does.\nfunc (s *S) F(x int) (string, error) {\n\tm := map[string]int{\"a\": 1}\n\treturn fmt.Sprintf(\"%d\", x), nil\n}\n"),
    ("python", "import os\n\n@dec\nclass A(B):\n    def f(self, x: int = 1) -> str:\n        \"\"\"Doc.\"\"\"\n        return f\"{x!r}\" if x else 'y'  # c\n"),
    ("sql", "SELECT a.id, count(*) FROM t a JOIN u ON u.id = a.u WHERE a.x = 'y' AND b IS NULL GROUP BY 1 ORDER BY 2 DESC LIMIT 10;\n"),
    ("json", "{\"a\": [1, 2.5, true, null], \"b\": {\"c\": \"d\"}}\n"),
    ("yaml", "a: 1\nb:\n  - c: \"d\"\n    e: true # f\n"),
];

/// syntect's default grammars, loaded on first use.
pub struct Syntect {
    set: LazyLock<SyntaxSet>,
}

impl Default for Syntect {
    fn default() -> Self {
        Syntect { set: LazyLock::new(SyntaxSet::load_defaults_newlines) }
    }
}

impl Syntect {
    pub fn new() -> Self {
        Self::default()
    }

    fn set(&self) -> &SyntaxSet {
        &self.set
    }

    /// The app's highlighter: one per process, its grammars loaded and the common languages compiled on the
    /// background executor the first time it's asked for, so the first fences on screen don't wait for them.
    pub fn shared(cx: &App) -> Arc<dyn Highlighter> {
        static SHARED: LazyLock<Arc<Syntect>> = LazyLock::new(|| Arc::new(Syntect::new()));
        static PRELOAD: Once = Once::new();
        PRELOAD.call_once(|| {
            let syntect = SHARED.clone();
            cx.background_spawn(async move { syntect.preload() }).detach();
        });
        SHARED.clone()
    }

    /// Loads the grammars and compiles the common languages' patterns. Slow (tens of ms): call it off the UI thread.
    pub fn preload(&self) {
        for (lang, sample) in PRELOAD {
            self.highlight(Some(lang), sample);
        }
    }

    /// The grammar for fence word `lang`, if pile colours it.
    pub fn syntax(&self, lang: &str) -> Option<&SyntaxReference> {
        let word = lang.trim_start_matches('{').trim_start_matches('.').trim_end_matches('}').to_lowercase();
        let token = match ALIASES.iter().find(|(alias, _)| *alias == word) {
            Some((_, Some(name))) => *name,
            Some((_, None)) => return None,
            None => &word,
        };
        if token.is_empty() {
            return None;
        }
        let set = self.set();
        set.find_syntax_by_token(token).filter(|s| s.name != "Plain Text")
    }
}

impl Highlighter for Syntect {
    fn highlight(&self, lang: Option<&str>, text: &str) -> Vec<(Range<usize>, CodeClass)> {
        let Some(syntax) = lang.and_then(|l| self.syntax(l)) else { return Vec::new() };
        let set = self.set();
        let mut state = ParseState::new(syntax);
        let mut stack = ScopeStack::new();
        let mut out: Vec<(Range<usize>, CodeClass)> = Vec::new();
        let mut push = |range: Range<usize>, class: CodeClass| {
            if range.is_empty() || class == CodeClass::Plain {
                return;
            }
            match out.last_mut() {
                Some((last, c)) if *c == class && last.end == range.start => last.end = range.end,
                _ => out.push((range, class)),
            }
        };
        let mut base = 0;
        for line in LinesWithEndings::from(text) {
            // A grammar that fails on a line leaves the rest plain rather than guess.
            let Ok(ops) = state.parse_line(line, set) else { break };
            let mut last = 0;
            for (at, op) in ops {
                push(base + last..base + at, class_of(stack.as_slice()));
                if stack.apply(&op).is_err() {
                    return out;
                }
                last = at;
            }
            push(base + last..base + line.trim_end_matches(['\n', '\r']).len().max(last), class_of(stack.as_slice()));
            base += line.len();
        }
        out
    }
}

/// Scope prefixes, compiled once.
struct Rules {
    template_expression: Scope,
    embedded: [Scope; 2],
    template_string: Scope,
    comment: Scope,
    string: [Scope; 5],
    number: Scope,
    keyword_operator: Scope,
    keyword: [Scope; 6],
    types: [Scope; 7],
    function: [Scope; 5],
    constant: [Scope; 3],
    plain_punctuation: [Scope; 2],
    /// An unquoted shell word (an assignment's value): an argument, plain as the others.
    shell_word: Scope,
    punctuation: Scope,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let s = |name: &str| Scope::new(name).expect("a valid scope");
    Rules {
        template_expression: s("punctuation.definition.template-expression"),
        embedded: [s("meta.embedded"), s("meta.template.expression")],
        template_string: s("string.template"),
        comment: s("comment"),
        string: [s("string"), s("constant.other.symbol"), s("constant.regexp"), s("markup.inline.raw"), s("markup.underline.link")],
        number: s("constant.numeric"),
        keyword_operator: s("keyword.operator"),
        keyword: [s("keyword"), s("storage"), s("modifier"), s("control"), s("markup.heading"), s("entity.name.tag")],
        types: [
            s("entity.name.type"),
            s("entity.name.class"),
            s("entity.name.interface"),
            s("entity.name.struct"),
            s("entity.name.enum"),
            s("support.type"),
            s("support.class"),
        ],
        function: [
            s("entity.name.function"),
            s("entity.name.method"),
            s("support.function"),
            s("variable.function.shell"),
            s("variable.function.go"),
        ],
        constant: [s("constant.language"), s("constant.other"), s("support.constant")],
        plain_punctuation: [s("punctuation.definition.parameter"), s("punctuation.separator.continuation")],
        shell_word: s("string.unquoted.shell"),
        punctuation: s("punctuation"),
    }
});

/// The class of a scope stack: the first rule any scope in it matches, in gpu-lexer's order.
fn class_of(stack: &[Scope]) -> CodeClass {
    let r = &*RULES;
    let is = |s: &Scope, p: &Scope| p.is_prefix_of(*s);
    let any = |p: &Scope| stack.iter().any(|s| is(s, p));
    let any_of = |ps: &[Scope]| stack.iter().any(|s| ps.iter().any(|p| is(s, p)));
    if any(&r.template_expression) {
        return CodeClass::Operator;
    }
    // Inside an embedded expression, the template string around it doesn't count; nor does an unquoted shell word.
    let embedded = any_of(&r.embedded);
    let counts = |s: &&Scope| !(embedded && is(s, &r.template_string)) && !is(s, &r.shell_word);
    let any_counted = |ps: &[Scope]| stack.iter().filter(counts).any(|s| ps.iter().any(|p| is(s, p)));
    if any_counted(&[r.comment]) {
        CodeClass::Comment
    } else if any_counted(&r.string) {
        CodeClass::String
    } else if any_counted(&[r.number]) {
        CodeClass::Number
    } else if any_counted(&[r.keyword_operator]) {
        CodeClass::Operator
    } else if any_counted(&r.keyword) {
        CodeClass::Keyword
    } else if any_counted(&r.types) {
        CodeClass::Type
    } else if any_counted(&r.function) {
        CodeClass::Function
    } else if any_counted(&r.constant) {
        CodeClass::Constant
    } else if stack.iter().filter(counts).any(|s| is(s, &r.punctuation) && !r.plain_punctuation.iter().any(|p| is(s, p))) {
        CodeClass::Operator
    } else {
        CodeClass::Plain
    }
}

#[cfg(test)]
mod tests;
