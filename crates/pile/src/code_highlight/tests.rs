use super::*;

/// The class syntect gives the first byte of the `n`th occurrence of `needle` in `text`.
fn class_of_word(spans: &[(Range<usize>, CodeClass)], text: &str, needle: &str, n: usize) -> CodeClass {
    let at = text.match_indices(needle).nth(n).unwrap_or_else(|| panic!("{needle} not in {text}")).0;
    spans.iter().find(|(r, _)| r.contains(&at)).map_or(CodeClass::Plain, |(_, c)| *c)
}

fn check(lang: &str, text: &str, want: &[(&str, CodeClass)]) {
    let h = Syntect::new();
    let spans = h.highlight(Some(lang), text);
    // The contract layout relies on: sorted, disjoint, inside the text, no plain spans.
    assert!(spans.windows(2).all(|w| w[0].0.end <= w[1].0.start), "{lang}: {spans:?}");
    assert!(spans.iter().all(|(r, c)| r.start < r.end && r.end <= text.len() && *c != CodeClass::Plain));
    for (needle, class) in want {
        assert_eq!(class_of_word(&spans, text, needle, 0), *class, "{lang}: {needle:?} in {text:?}");
    }
}

#[test]
fn shell_colours_commands_strings_comments_and_operators_and_leaves_arguments_plain() {
    check(
        "bash",
        "git commit -m \"msg\" --amend | grep -v x # why\nexport A=$HOME/bin:x\n",
        &[
            ("git", CodeClass::Function),
            ("commit", CodeClass::Plain),
            ("-m", CodeClass::Plain),
            ("--amend", CodeClass::Plain),
            ("\"msg\"", CodeClass::String),
            ("|", CodeClass::Operator),
            ("grep", CodeClass::Function),
            ("# why", CodeClass::Comment),
            ("export", CodeClass::Keyword),
            ("/bin:x", CodeClass::Plain),
        ],
    );
}

#[test]
fn python_go_sql_json_and_rust_get_their_classes() {
    check(
        "python",
        "def f(x):\n    return x + 12  # c\nclass A: pass\n",
        &[("def", CodeClass::Keyword), ("f(", CodeClass::Function), ("12", CodeClass::Number), ("# c", CodeClass::Comment), ("class", CodeClass::Keyword)],
    );
    check("go", "func main() {\n\tfmt.Println(\"x\", 3)\n}\n", &[("func", CodeClass::Keyword), ("main", CodeClass::Function), ("\"x\"", CodeClass::String), ("3", CodeClass::Number)]);
    check("sql", "SELECT id FROM t WHERE n = 'a' AND m > 2;", &[("SELECT", CodeClass::Keyword), ("id", CodeClass::Plain), ("'a'", CodeClass::String), ("2", CodeClass::Number)]);
    check("json", "{\"a\": [1, true, null]}", &[("\"a\"", CodeClass::String), ("1", CodeClass::Number), ("true", CodeClass::Constant)]);
    check("rust", "fn main() { let s: String = \"x\".into(); }", &[("fn", CodeClass::Keyword), ("main", CodeClass::Function), ("String", CodeClass::Type), ("\"x\"", CodeClass::String)]);
}

#[test]
fn fence_words_reach_their_grammar_through_aliases_case_and_pandocs_braces() {
    let h = Syntect::new();
    let name = |lang: &str| h.syntax(lang).map(|s| s.name.clone());
    for lang in ["bash", "sh", "zsh", "shell", "console", "Bash", "SH"] {
        assert_eq!(name(lang).as_deref(), Some("Bourne Again Shell (bash)"), "{lang}");
    }
    for lang in ["python", "py", "python3", "{.python}", "Python"] {
        assert_eq!(name(lang).as_deref(), Some("Python"), "{lang}");
    }
    assert_eq!(name("golang").as_deref(), Some("Go"));
    assert_eq!(name("yml").as_deref(), Some("YAML"));
    assert_eq!(name("rs").as_deref(), Some("Rust"));
    assert_eq!(name("ts").as_deref(), Some("JavaScript"), "no TypeScript grammar: JavaScript's");
    assert_eq!(name("jsonc").as_deref(), Some("JSON"));
    assert_eq!(name("c++").as_deref(), Some("C++"));
    assert_eq!(name("diff").as_deref(), Some("Diff"));
    // Every alias names a grammar that exists, or plain on purpose.
    for (alias, target) in ALIASES {
        assert_eq!(name(alias).is_some(), target.is_some(), "{alias}");
    }
}

#[test]
fn unlabelled_text_and_unknown_fences_stay_plain() {
    let h = Syntect::new();
    let code = "if x { return 1 } // looks like code";
    for lang in [None, Some("text"), Some("txt"), Some("plaintext"), Some("TEXT"), Some("mermaid"), Some("nosuchlang"), Some("")] {
        assert!(h.highlight(lang, code).is_empty(), "{lang:?}");
    }
}
