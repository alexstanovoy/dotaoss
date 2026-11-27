//! The coverage gate over the committed tables: no key of the policies is dead (absent from
//! the install the tables were read from, as `coverage.tsv` counts it), and no value of an
//! imported ability is unwired (read by no rule of the server, the client library or the core
//! crate) beyond those of `unwired.txt`, a baseline that may only shrink. A value is wired
//! where a source names its field (`ROW_V.field`), names its row (or an alias of it) beside a
//! string of its key, or reads its key from any row (`.find("key")`, `imported(id, "key")`).
//! Comments and the generated tables themselves never wire a value.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::repo;

/// Where the baseline of unwired values stands.
fn baseline_path() -> PathBuf {
    repo().join("tools/import_items/unwired.txt")
}

/// The source trees whose rules wire a value.
const SOURCES: [&str; 3] = [
    "crates/bota_server/src",
    "crates/bota_client_core/src",
    "crates/bota_core/src",
];

/// The calls that read a value by key from whichever row they are given.
const GENERIC_READERS: [&str; 3] = ["find", "imported", "str_eq"];

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Ident(String),
    Str(String),
    Punct(char),
}

/// The identifiers, strings and punctuation of Rust source, its comments and char literals left
/// out.
fn tokens(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        let next = chars.get(at + 1).copied();
        if c == '/' && next == Some('/') {
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
        } else if c == '/' && next == Some('*') {
            at += 2;
            while at + 1 < chars.len() && !(chars[at] == '*' && chars[at + 1] == '/') {
                at += 1;
            }
            at += 2;
        } else if c == '"' {
            let (text, end) = string_at(&chars, at + 1, 0);
            out.push(Token::Str(text));
            at = end;
        } else if c == 'r'
            && matches!(next, Some('"' | '#'))
            && raw_hashes(&chars, at + 1).is_some()
        {
            let hashes = raw_hashes(&chars, at + 1).unwrap_or(0);
            let (text, end) = string_at(&chars, at + 2 + hashes, hashes);
            out.push(Token::Str(text));
            at = end;
        } else if c == '\'' {
            at = after_quote(&chars, at);
        } else if c.is_alphanumeric() || c == '_' {
            let start = at;
            while at < chars.len() && (chars[at].is_alphanumeric() || chars[at] == '_') {
                at += 1;
            }
            out.push(Token::Ident(chars[start..at].iter().collect()));
        } else {
            if !c.is_whitespace() {
                out.push(Token::Punct(c));
            }
            at += 1;
        }
    }
    out
}

/// The `#`s of a raw string opening at `at` (after its `r`), if one opens there.
fn raw_hashes(chars: &[char], at: usize) -> Option<usize> {
    let hashes = chars[at..].iter().take_while(|&&c| c == '#').count();
    (chars.get(at + hashes) == Some(&'"')).then_some(hashes)
}

/// The text of a string whose body starts at `at`, closed by `"` and `hashes` `#`s (a plain
/// string's escapes kept as written), and where its closing ends.
fn string_at(chars: &[char], mut at: usize, hashes: usize) -> (String, usize) {
    let start = at;
    while at < chars.len() {
        if hashes == 0 && chars[at] == '\\' {
            at += 2;
            continue;
        }
        if chars[at] == '"' && chars[at + 1..].iter().take(hashes).all(|&c| c == '#') {
            return (chars[start..at].iter().collect(), at + 1 + hashes);
        }
        at += 1;
    }
    (chars[start..].iter().collect(), chars.len())
}

/// Where a char literal or a lifetime starting with the `'` at `at` ends.
fn after_quote(chars: &[char], at: usize) -> usize {
    match (chars.get(at + 1), chars.get(at + 2)) {
        (Some('\\'), _) => {
            let mut end = at + 2;
            while end < chars.len() && chars[end] != '\'' {
                end += 1;
            }
            end + 1
        }
        (Some(_), Some('\'')) => at + 3,
        _ => at + 1,
    }
}

/// One imported ability row's values: its const and each value's key and field.
struct Row {
    name: String,
    values: Vec<(String, String)>,
}

/// The rows of every generated table, from their values structs.
fn rows() -> Vec<Row> {
    let mut out = Vec::new();
    for path in generated_tables() {
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        let mut row: Option<Row> = None;
        let mut key: Option<String> = None;
        for line in text.lines().map(str::trim) {
            if let Some(name) = line
                .strip_prefix("/// The values of [`")
                .and_then(|rest| rest.strip_suffix("`], one field a key."))
            {
                out.extend(row.take());
                row = Some(Row {
                    name: name.to_owned(),
                    values: Vec::new(),
                });
            } else if let Some(doc) = line
                .strip_prefix("/// `")
                .and_then(|rest| rest.strip_suffix("`."))
            {
                key = Some(doc.to_owned());
            } else if let (Some(field), Some(row)) = (
                line.strip_prefix("pub ")
                    .and_then(|rest| rest.strip_suffix(": Lv,")),
                row.as_mut(),
            ) {
                let key = key
                    .take()
                    .unwrap_or_else(|| panic!("{path:?}: {field} has no key"));
                row.values.push((key, field.to_owned()));
            }
        }
        out.extend(row);
    }
    out
}

/// Every generated hero table and the shared talents table.
fn generated_tables() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = crate::HEROES
        .iter()
        .map(|&(_, dir)| crate::hero_data_path(dir))
        .collect();
    out.push(crate::shared_talents_path());
    out
}

/// The hand sources of [`SOURCES`] in path order, the generated tables and test trees left out.
fn hand_sources() -> Vec<PathBuf> {
    let generated: BTreeSet<PathBuf> = generated_tables().into_iter().collect();
    let mut out = Vec::new();
    for root in SOURCES {
        collect(&repo().join(root), &mut out);
    }
    out.retain(|path| {
        !generated.contains(path) && !path.components().any(|part| part.as_os_str() == "tests")
    });
    out.sort();
    out
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{dir:?}: {e}"));
    for entry in entries {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// What the hand sources say of the values: the `(ROW_V, field)` pairs they name, per file the
/// identifiers and strings they hold, the keys read from any row, and the aliases of rows.
#[derive(Default)]
struct Mentions {
    typed: BTreeSet<(String, String)>,
    files: Vec<(BTreeSet<String>, BTreeSet<String>)>,
    generic: BTreeSet<String>,
    aliases: BTreeMap<String, String>,
}

fn mentions() -> Mentions {
    let mut out = Mentions::default();
    for path in hand_sources() {
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        let tokens = tokens(&text);
        let names = typed_names(&tokens);
        let mut idents = BTreeSet::new();
        let mut strings = BTreeSet::new();
        for (at, token) in tokens.iter().enumerate() {
            match token {
                Token::Ident(name) => {
                    idents.insert(name.clone());
                    note_typed(&tokens, at, name, &names, &mut out.typed);
                    note_generic(&tokens, at, name, &mut out.generic);
                    note_alias(&tokens, at, name, &mut out.aliases);
                }
                Token::Str(text) => {
                    strings.insert(text.clone());
                }
                Token::Punct(_) => {}
            }
        }
        out.files.push((idents, strings));
    }
    out
}

/// The other names a file reads typed values by: an import renaming `ROW_V`
/// (`use …::ROW_V as SHORT_V;`) and a binding of it (`let data = &ROW_V;`), each to the rows
/// it may stand for.
fn typed_names(tokens: &[Token]) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (at, token) in tokens.iter().enumerate() {
        match (token, tokens.get(at + 1), tokens.get(at + 2)) {
            (Token::Ident(row), Some(Token::Ident(word)), Some(Token::Ident(name)))
                if row.ends_with("_V") && word == "as" =>
            {
                out.entry(name.clone()).or_default().insert(row.clone());
            }
            (Token::Ident(word), Some(Token::Ident(name)), Some(Token::Punct('=')))
                if word == "let" =>
            {
                if let (Some(Token::Punct('&')), Some(Token::Ident(row)), Some(Token::Punct(';'))) =
                    (tokens.get(at + 3), tokens.get(at + 4), tokens.get(at + 5))
                    && row.ends_with("_V")
                {
                    out.entry(name.clone()).or_default().insert(row.clone());
                }
            }
            _ => {}
        }
    }
    // A binding of a renamed import stands for the rows the import renames.
    let renamed = out.clone();
    for rows in out.values_mut() {
        *rows = rows
            .iter()
            .flat_map(|row| {
                renamed
                    .get(row)
                    .cloned()
                    .unwrap_or_else(|| [row.clone()].into())
            })
            .collect();
    }
    out
}

/// `ROW_V . field` at `at`, or the same through another name of `names`.
fn note_typed(
    tokens: &[Token],
    at: usize,
    name: &str,
    names: &BTreeMap<String, BTreeSet<String>>,
    typed: &mut BTreeSet<(String, String)>,
) {
    let (Some(Token::Punct('.')), Some(Token::Ident(field))) =
        (tokens.get(at + 1), tokens.get(at + 2))
    else {
        return;
    };
    if let Some(rows) = names.get(name) {
        for row in rows {
            typed.insert((row.clone(), field.clone()));
        }
    } else if name.ends_with("_V") {
        typed.insert((name.to_owned(), field.clone()));
    }
}

/// The first string among the arguments of a [`GENERIC_READERS`] call at `at`.
fn note_generic(tokens: &[Token], at: usize, name: &str, generic: &mut BTreeSet<String>) {
    if !GENERIC_READERS.contains(&name) || tokens.get(at + 1) != Some(&Token::Punct('(')) {
        return;
    }
    let mut depth = 0;
    for token in &tokens[at + 1..] {
        match token {
            Token::Punct('(') => depth += 1,
            Token::Punct(')') => {
                depth -= 1;
                if depth == 0 {
                    return;
                }
            }
            Token::Str(key) if depth == 1 => {
                generic.insert(key.clone());
                return;
            }
            _ => {}
        }
    }
}

/// `const ALIAS: &AbilityData = &…::ROW;` at `at`.
fn note_alias(tokens: &[Token], at: usize, name: &str, aliases: &mut BTreeMap<String, String>) {
    if name != "const" && name != "static" {
        return;
    }
    let Some(Token::Ident(alias)) = tokens.get(at + 1) else {
        return;
    };
    let rest = &tokens[(at + 2).min(tokens.len())..];
    let Some(equals) = rest.iter().position(|t| *t == Token::Punct('=')) else {
        return;
    };
    if !rest[..equals].contains(&Token::Ident("AbilityData".to_owned())) {
        return;
    }
    let value = &rest[equals..];
    let end = value
        .iter()
        .position(|t| *t == Token::Punct(';'))
        .unwrap_or(value.len());
    if let Some(Token::Ident(row)) = value[..end].last() {
        aliases.insert(alias.clone(), row.clone());
    }
}

/// Every value no hand source wires, as `ROW_V.field`.
fn unwired() -> BTreeSet<String> {
    let mentions = mentions();
    let mut out = BTreeSet::new();
    for row in rows() {
        let typed_name = format!("{}_V", row.name);
        let names_row = |idents: &BTreeSet<String>| {
            idents.contains(&row.name)
                || idents.contains(&typed_name)
                || mentions
                    .aliases
                    .iter()
                    .any(|(alias, target)| *target == row.name && idents.contains(alias))
        };
        let files: Vec<&BTreeSet<String>> = mentions
            .files
            .iter()
            .filter(|(idents, _)| names_row(idents))
            .map(|(_, strings)| strings)
            .collect();
        for (key, field) in &row.values {
            let wired = mentions
                .typed
                .contains(&(typed_name.clone(), field.clone()))
                || mentions.generic.contains(key)
                || files.iter().any(|strings| strings.contains(key));
            if !wired {
                out.insert(format!("{typed_name}.{field}"));
            }
        }
    }
    out
}

/// The baseline as its file writes it: one line a row, its unwired fields after it.
fn baseline_text(unwired: &BTreeSet<String>) -> String {
    let mut by_row: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for value in unwired {
        let (row, field) = value.split_once('.').expect("ROW_V.field");
        by_row.entry(row).or_default().push(field);
    }
    let mut out = String::from(
        "# Values of imported abilities no rule reads yet, one line a row: the baseline the\n\
         # coverage gate holds them to. It may only shrink; rewrite it with\n\
         # `UNWIRED_BASELINE=write cargo test --release --manifest-path tools/import_items/Cargo.toml unwired`.\n",
    );
    for (row, fields) in by_row {
        out.push_str(row);
        out.push(':');
        for field in fields {
            out.push(' ');
            out.push_str(field);
        }
        out.push('\n');
    }
    out
}

fn baseline() -> BTreeSet<String> {
    let path = baseline_path();
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let mut out = BTreeSet::new();
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let (row, fields) = line.split_once(':').unwrap_or_else(|| panic!("{line:?}"));
        for field in fields.split_whitespace() {
            out.insert(format!("{row}.{field}"));
        }
    }
    out
}

#[test]
fn no_policy_key_is_dead_in_the_install_the_tables_were_read_from() {
    let path = crate::coverage_path();
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let dead: Vec<&str> = text
        .lines()
        .filter(|line| line.split('\t').nth(3) == Some("0"))
        .collect();
    assert!(
        dead.is_empty(),
        "policy keys no block carries any longer; drop them from their policy:\n{}",
        dead.join("\n")
    );
}

#[test]
fn no_value_is_unwired_beyond_the_baseline_and_the_baseline_only_shrinks() {
    let unwired = unwired();
    if std::env::var_os("UNWIRED_BASELINE").is_some_and(|mode| mode == "write") {
        std::fs::write(baseline_path(), baseline_text(&unwired)).expect("the baseline");
        return;
    }
    let baseline = baseline();
    let new: Vec<&String> = unwired.difference(&baseline).collect();
    let stale: Vec<&String> = baseline.difference(&unwired).collect();
    assert!(
        new.is_empty(),
        "values no rule reads, outside the baseline: read them, or leave the key out of the \
         importer's policy:\n{new:?}"
    );
    assert!(
        stale.is_empty(),
        "values of the baseline a rule now reads: drop them from {:?}:\n{stale:?}",
        baseline_path()
    );
}

#[test]
fn the_scanner_reads_fields_rows_and_generic_keys_but_not_comments() {
    let source = r#"
        // FOO_V.ignored and "commented"
        let x = BAR_V
            .speed;
        let y = data.find("radius");
        let d = &BAZ_V;
        let z = d.slow;
        let c = '"';
        let s = r"raw";
    "#;
    let tokens = tokens(source);
    let names = typed_names(&tokens);
    let mut typed = BTreeSet::new();
    let mut generic = BTreeSet::new();
    for (at, token) in tokens.iter().enumerate() {
        if let Token::Ident(name) = token {
            note_typed(&tokens, at, name, &names, &mut typed);
            note_generic(&tokens, at, name, &mut generic);
        }
    }
    assert_eq!(
        typed,
        BTreeSet::from([
            ("BAR_V".to_owned(), "speed".to_owned()),
            ("BAZ_V".to_owned(), "slow".to_owned()),
        ])
    );
    assert_eq!(generic, BTreeSet::from(["radius".to_owned()]));
    assert!(tokens.contains(&Token::Str("raw".to_owned())));
    assert!(!tokens.contains(&Token::Str("commented".to_owned())));
}
