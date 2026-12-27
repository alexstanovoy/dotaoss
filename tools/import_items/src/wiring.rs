//! The coverage gate over the committed tables. `coverage.tsv` holds exactly the policies'
//! keys with their fates, each carried by some admitted block, and no value of an imported
//! ability is unwired (read by no rule of the server, the client library or the core crate)
//! beyond those of `unwired.txt`, a baseline that may only shrink, nor beyond the baseline of
//! the reviewed base (`origin/main`, or the file `DOTAOSS_UNWIRED_BASE_FILE` names). Known values
//! still in the scripts after their gameplay was removed are listed in `RETIRED_VALUES`, and
//! client-only tooltip/VFX/animation/Z-height keys are listed in `PRESENTATION_VALUES`.
//!
//! A value is wired by a read the scanner resolves to its row:
//! - a field of its typed values, `ROW_V.field`, named directly, through a renamed import (in
//!   the block that declares it) or through a binding in scope: a `let` from the statement after
//!   it, typed or not, an `if let`/`while let` inside its block, and a parameter, a match arm's
//!   or a closure's pattern, or a later binding shadowing it;
//! - its key read from its row, `ROW.value("key")` or `ROW.find("key")`, the row named directly,
//!   through an alias const its path or import resolves to, or through a binding in scope;
//! - a reader of [`DYNAMIC`], which reads one key from the rows it is handed: credited for
//!   exactly the rows it reaches, and only while its call stands in its function as written,
//!   its row chosen by that function's parameter, and the function is the one audited.
//!
//! A read inside a const or static initializer counts only when live code reaches that item: a
//! name used outside any initializer, or in that of an item live code reaches, or in a `const _`
//! the compiler always evaluates. An item is known by its module (inline modules too) and name,
//! and a use of a name means the one item its module, its imports, its path or a glob resolve it
//! to, or none; a `use` itself makes nothing live. Comments (nested ones too), `#[cfg(test)]`
//! items, test trees and the generated tables never wire a value. A read by a key the caller
//! supplies at run time (the bot API's `ability_value`) or one the scanner cannot pin to a row
//! (the client's damage projection) wires nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use sha2::{Digest, Sha256};

use crate::coverage::{self, Policy};
use crate::repo;

/// Where the baseline of unwired values stands.
fn baseline_path() -> PathBuf {
    repo().join("tools/import_items/unwired.txt")
}

/// The source trees whose rules wire a value.
const SOURCES: [&str; 5] = [
    "crates/dotaoss_world/src",
    "crates/dotaoss_server/src",
    "crates/dotaoss_client/src",
    "crates/dotaoss_core/src",
    "crates/dotaoss_data/src",
];

/// The rows a dynamic reader is handed.
#[derive(Clone, Copy, Debug)]
enum Reach {
    /// Every registered ability's row, those the reader answers before the read left out.
    Abilities { except: &'static [&'static str] },
    /// Every registered ability's row built with no cast point beside its values, unless it is
    /// immediate or ignores channels: what `ability_from_data` falls back on.
    CastPointUnset,
    /// Every generic talent's row.
    SharedTalents,
}

/// A call that reads one key from whichever row it is handed.
struct Dynamic {
    /// The file and the function the call stands in.
    file: &'static str,
    function: &'static str,
    /// The call as written, its tokens joined, and the token after it: any change to its
    /// selector, its key or what is made of its result drops the credit.
    shape: &'static str,
    /// The key it reads.
    key: &'static str,
    reach: Reach,
    /// [`body_hash`] of the function as audited for `reach`: any change to the function (a
    /// selector shadowed, an early return narrowing it) drops the credit until it is audited
    /// again and pinned anew.
    body: u64,
    /// The functions its reach rests on beside its own (the helper selecting the row, the
    /// lookups behind it), each pinned as audited alike.
    helpers: &'static [Pin],
}

/// A function a dynamic reader's reach rests on: its file, its name and [`body_hash`] as
/// audited.
struct Pin {
    file: &'static str,
    function: &'static str,
    body: u64,
}

/// What `imported(id, key)` rests on: itself, the definition of `id`, and the row lookup.
const IMPORTED_PINS: [Pin; 4] = [
    Pin {
        file: "crates/dotaoss_world/src/game/systems/applied.rs",
        function: "imported",
        body: 0x6983bbceb642c859,
    },
    Pin {
        file: "crates/dotaoss_core/src/ability.rs",
        function: "ability_def",
        body: 0xe5c0d99243461981,
    },
    Pin {
        file: "crates/dotaoss_core/src/hero_data.rs",
        function: "ability_data",
        body: 0x1670a37550b32318,
    },
    FIND_PIN,
];

/// `AbilityData::find`, which reads a row's value by key.
const FIND_PIN: Pin = Pin {
    file: "crates/dotaoss_data/src/values.rs",
    function: "find",
    body: 0x81d4326494455627,
};

/// `str_eq`, which matches a value's key.
const STR_EQ_PIN: Pin = Pin {
    file: "crates/dotaoss_data/src/values.rs",
    function: "str_eq",
    body: 0xabfdd7f73f0e89f,
};

/// Every dynamic reader that wires a value. Each selects its row by the `id` or `data`
/// parameter of its function, which may be any ability's.
const DYNAMIC: [Dynamic; 5] = [
    Dynamic {
        file: "crates/dotaoss_world/src/game/systems/applied.rs",
        function: "ability_mana_cost",
        shape: "imported(id,\"AbilityManaCost\"){",
        key: "AbilityManaCost",
        reach: Reach::Abilities { except: &[] },
        body: 0x39692a8191e9878e,
        helpers: &IMPORTED_PINS,
    },
    Dynamic {
        file: "crates/dotaoss_world/src/game/systems/applied.rs",
        function: "ability_cooldown",
        shape: "imported(id,\"AbilityCooldown\"){",
        key: "AbilityCooldown",
        // `ability_cooldown` answers these before it reads the row by key.
        reach: Reach::Abilities {
            except: &[
                "VISAGE_SILENT_AS_THE_GRAVE",
                "MONKEY_KING_MISCHIEF",
                "TREANT_NATURES_GUISE",
            ],
        },
        body: 0x9b4b540c84c68f61,
        helpers: &IMPORTED_PINS,
    },
    Dynamic {
        file: "crates/dotaoss_world/src/game/systems/applied.rs",
        function: "ability_duration",
        shape: "imported(id,\"AbilityChannelTime\"){",
        key: "AbilityChannelTime",
        reach: Reach::Abilities { except: &[] },
        body: 0x55272df60577a799,
        helpers: &IMPORTED_PINS,
    },
    Dynamic {
        file: "crates/dotaoss_core/src/hero_data.rs",
        function: "cast_point_ms_from_data",
        shape: "str_eq(data.values[i].name,\"AbilityCastPoint\")&",
        key: "AbilityCastPoint",
        reach: Reach::CastPointUnset,
        body: 0x1c79cd0226802fc6,
        helpers: &[STR_EQ_PIN],
    },
    Dynamic {
        file: "crates/dotaoss_core/src/talent.rs",
        function: "stat_talent_of_data",
        shape: "data.find(\"value\")?",
        key: "value",
        reach: Reach::SharedTalents,
        body: 0xa2936972cbb5ced4,
        helpers: &[FIND_PIN],
    },
];

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Ident(String),
    Str(String),
    Punct(char),
}

/// The identifiers, strings and punctuation of Rust source, its comments, char literals and
/// lifetimes left out.
fn tokens(source: &str) -> Vec<Token> {
    let stream: TokenStream = source
        .parse()
        .unwrap_or_else(|error| panic!("a source that is no Rust: {error}"));
    let mut out = Vec::new();
    flatten(stream, &mut out);
    out
}

fn flatten(stream: TokenStream, out: &mut Vec<Token>) {
    let mut trees = stream.into_iter().peekable();
    while let Some(tree) = trees.next() {
        match tree {
            // A doc comment comes as the attribute it stands for.
            TokenTree::Punct(mark) if mark.as_char() == '#' => {
                let inner =
                    trees.next_if(|next| matches!(next, TokenTree::Punct(p) if p.as_char() == '!'));
                if trees.next_if(is_doc).is_none() {
                    out.push(Token::Punct('#'));
                    out.extend(inner.map(|_| Token::Punct('!')));
                }
            }
            TokenTree::Punct(mark) if mark.as_char() == '\'' => {
                trees.next();
            }
            TokenTree::Punct(mark) => out.push(Token::Punct(mark.as_char())),
            TokenTree::Ident(name) => out.push(Token::Ident(name.to_string())),
            TokenTree::Literal(literal) => push_literal(&literal.to_string(), out),
            TokenTree::Group(group) => {
                let (open, close) = match group.delimiter() {
                    Delimiter::Parenthesis => ('(', ')'),
                    Delimiter::Brace => ('{', '}'),
                    Delimiter::Bracket => ('[', ']'),
                    Delimiter::None => panic!("a source has no invisible groups"),
                };
                out.push(Token::Punct(open));
                flatten(group.stream(), out);
                out.push(Token::Punct(close));
            }
        }
    }
}

/// Whether the group after a `#` is a doc comment's, `[doc = "…"]`.
fn is_doc(attribute: &TokenTree) -> bool {
    let TokenTree::Group(group) = attribute else {
        return false;
    };
    let mut inner = group.stream().into_iter();
    matches!(
        (inner.next(), inner.next()),
        (Some(TokenTree::Ident(name)), Some(TokenTree::Punct(mark)))
            if name == "doc" && mark.as_char() == '='
    )
}

/// A string by its text, its escapes as written, behind the prefix of a byte string; a number by
/// its digits, split where its point or its sign stands.
fn push_literal(literal: &str, out: &mut Vec<Token>) {
    let (prefix, quoted) = literal.split_at(literal.find(['"', '\'']).unwrap_or(literal.len()));
    let prefix = prefix.trim_end_matches('#');
    if quoted.is_empty() {
        let mut rest = prefix;
        while let Some(mark) = rest.find(['.', '-', '+']) {
            out.push(Token::Ident(rest[..mark].to_owned()));
            out.extend(rest[mark..].chars().next().map(Token::Punct));
            rest = &rest[mark + 1..];
        }
        if !rest.is_empty() {
            out.push(Token::Ident(rest.to_owned()));
        }
        return;
    }
    if !matches!(prefix, "" | "r") {
        out.push(Token::Ident(prefix.to_owned()));
    }
    if let Some(text) = quoted.strip_prefix('"') {
        let text = text.trim_end_matches('#');
        out.push(Token::Str(
            text.strip_suffix('"').unwrap_or(text).to_owned(),
        ));
    }
}

/// One name a `use` brings in: what the file calls it, and the path it names, its own name last.
#[derive(Clone, Debug, PartialEq)]
struct UseLeaf {
    local: String,
    path: Vec<String>,
}

/// The leaves of the `use` at `at`, the paths its globs open, and where it ends.
fn use_tree(tokens: &[Token], at: usize) -> (Vec<UseLeaf>, Vec<Vec<String>>, usize) {
    let mut leaves = Vec::new();
    let mut glob = Vec::new();
    let mut prefix: Vec<String> = Vec::new();
    let mut groups: Vec<usize> = Vec::new();
    let mut t = at + 1;
    while t < tokens.len() {
        match &tokens[t] {
            Token::Punct(';') => return (leaves, glob, t + 1),
            Token::Punct('{') => groups.push(prefix.len()),
            Token::Punct('}') => {
                groups.pop();
            }
            Token::Punct(',') => prefix.truncate(groups.last().copied().unwrap_or(0)),
            Token::Punct('*') => glob.push(prefix.clone()),
            Token::Ident(name) if tokens.get(t + 1) == Some(&Token::Punct(':')) => {
                prefix.push(name.clone());
            }
            Token::Ident(name) => {
                let mut path = prefix.clone();
                let mut local = name.clone();
                if name == "self" {
                    local = prefix.last().cloned().unwrap_or_default();
                } else {
                    path.push(name.clone());
                }
                if let (Some(Token::Ident(word)), Some(Token::Ident(alias))) =
                    (tokens.get(t + 1), tokens.get(t + 2))
                    && word == "as"
                {
                    local = alias.clone();
                    t += 2;
                }
                leaves.push(UseLeaf { local, path });
            }
            Token::Str(_) | Token::Punct(_) => {}
        }
        t += 1;
    }
    (leaves, glob, t)
}

/// A module of the hand sources: the consts and statics it defines, what its `use`s bring in
/// (each name to the path it names, as written) and the paths its globs open.
#[derive(Clone, Debug, Default)]
struct Module {
    items: BTreeSet<String>,
    uses: BTreeMap<String, Vec<String>>,
    globs: Vec<Vec<String>>,
    /// `const ALIAS: &AbilityData = &…::ROW;` it defines, each alias to its row.
    aliases: BTreeMap<String, String>,
}

/// Every module of the hand sources, by its path from its crate's name.
type Modules = BTreeMap<Vec<String>, Module>;

/// An item: the module defining it, and its name.
type Item = (Vec<String>, String);

/// The module a source file is: its crate's name, then its path under the crate's `src`
/// (`crates/dotaoss_core/src/heroes/pudge/mod.rs` is `dotaoss_core::heroes::pudge`). A source of no
/// file is the root of a crate `test`.
fn module_of(path: Option<&Path>) -> Vec<String> {
    let Some(path) = path else {
        return vec!["test".to_owned()];
    };
    let parts: Vec<String> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    let krate = parts
        .iter()
        .rposition(|part| part == "crates")
        .and_then(|at| parts.get(at + 1).cloned())
        .unwrap_or_else(|| "test".to_owned());
    let src = parts
        .iter()
        .rposition(|part| part == "src")
        .map_or(0, |at| at + 1);
    let mut module = vec![krate];
    module.extend(parts[src..].iter().cloned());
    let file = module.pop().unwrap_or_default();
    let stem = file.trim_end_matches(".rs");
    if !matches!(stem, "mod" | "lib" | "main") {
        module.push(stem.to_owned());
    }
    module
}

/// Where the item ending at `at` ends when the tokens at `at` are `#[cfg(test)]`: after its
/// `;`, or after its body's `}`.
fn test_item_end(tokens: &[Token], at: usize) -> Option<usize> {
    let attribute = [
        Token::Punct('#'),
        Token::Punct('['),
        Token::Ident("cfg".to_owned()),
        Token::Punct('('),
        Token::Ident("test".to_owned()),
        Token::Punct(')'),
        Token::Punct(']'),
    ];
    if tokens.get(at..at + attribute.len()) != Some(&attribute[..]) {
        return None;
    }
    let mut t = at + attribute.len();
    if let Some(end) = test_field_end(tokens, t) {
        return Some(end);
    }
    while t < tokens.len() {
        match tokens[t] {
            Token::Punct(';') => return Some(t + 1),
            Token::Punct('{') => break,
            _ => t += 1,
        }
    }
    let mut depth = 0usize;
    while t < tokens.len() {
        match tokens[t] {
            Token::Punct('{') => depth += 1,
            Token::Punct('}') => {
                depth -= 1;
                if depth == 0 {
                    return Some(t + 1);
                }
            }
            _ => {}
        }
        t += 1;
    }
    Some(t)
}

/// A named test-only struct field ends at its comma or the struct's closing brace.
fn test_field_end(tokens: &[Token], mut start: usize) -> Option<usize> {
    if matches!(tokens.get(start), Some(Token::Ident(word)) if word == "pub") {
        start += 1;
        if tokens.get(start) == Some(&Token::Punct('(')) {
            start += tokens[start..]
                .iter()
                .position(|t| *t == Token::Punct(')'))?
                + 1;
        }
    }
    if !matches!(tokens.get(start..start + 3), Some([Token::Ident(_), Token::Punct(':'), next])
        if *next != Token::Punct(':'))
    {
        return None;
    }
    let mut closing = Vec::new();
    for (at, token) in tokens.iter().enumerate().skip(start + 2) {
        match token {
            Token::Punct('<') => closing.push('>'),
            Token::Punct('(') => closing.push(')'),
            Token::Punct('[') => closing.push(']'),
            Token::Punct('{') => closing.push('}'),
            Token::Punct('>') if tokens.get(at - 1) == Some(&Token::Punct('-')) => {}
            Token::Punct(end) if closing.last() == Some(end) => {
                closing.pop();
            }
            Token::Punct(',') if closing.is_empty() => return Some(at + 1),
            Token::Punct('}') if closing.is_empty() => return Some(at),
            _ => {}
        }
    }
    None
}

/// `mod NAME {` at `at`: the name of the inline module it opens.
fn inline_module(tokens: &[Token], at: usize) -> Option<&str> {
    match (tokens.get(at), tokens.get(at + 1), tokens.get(at + 2)) {
        (Some(Token::Ident(word)), Some(Token::Ident(name)), Some(Token::Punct('{')))
            if word == "mod" =>
        {
            Some(name)
        }
        _ => None,
    }
}

/// `const NAME:` or `static NAME:` at `at`, not a const generic nor a path: the item's name.
fn item_at(tokens: &[Token], at: usize) -> Option<&str> {
    let generic = matches!(
        tokens.get(at.wrapping_sub(1)),
        Some(Token::Punct('<' | ','))
    );
    match (
        tokens.get(at),
        tokens.get(at + 1),
        tokens.get(at + 2),
        tokens.get(at + 3),
    ) {
        (Some(Token::Ident(word)), Some(Token::Ident(name)), Some(Token::Punct(':')), next)
            if (word == "const" || word == "static")
                && !generic
                && next != Some(&Token::Punct(':')) =>
        {
            Some(name)
        }
        _ => None,
    }
}

/// Adds the modules of a file of `tokens` at `path` (`None`: a source of no file) to
/// `modules`: its own and the inline ones it holds, their items, `use`s and globs.
fn index_file(
    tokens: &[Token],
    path: Option<&Path>,
    rows: &BTreeMap<String, Row>,
    modules: &mut Modules,
) {
    let root = module_of(path);
    let mut inline: Vec<(String, usize)> = Vec::new();
    let mut blocks: Vec<(usize, bool)> = Vec::new();
    let mut depth = 0usize;
    let mut at = 0;
    while at < tokens.len() {
        if let Some(end) = test_item_end(tokens, at) {
            at = end;
            continue;
        }
        let mut module = root.clone();
        module.extend(inline.iter().map(|(name, _)| name.clone()));
        if let Some(name) = inline_module(tokens, at) {
            inline.push((name.to_owned(), depth + 1));
            at += 2;
            continue;
        }
        if let Some(scope) = block_scope(&blocks) {
            module.push(scope);
        }
        let entry = modules.entry(module).or_default();
        match &tokens[at] {
            Token::Punct('{') => {
                depth += 1;
                blocks.push((at, inline.last().is_some_and(|(_, body)| *body == depth)));
            }
            Token::Punct('}') => {
                if inline.last().is_some_and(|(_, body)| *body == depth) {
                    inline.pop();
                }
                blocks.pop();
                depth = depth.saturating_sub(1);
            }
            Token::Ident(word)
                if word == "use" && depth == inline.last().map_or(0, |(_, body)| *body) =>
            {
                let (leaves, globs, end) = use_tree(tokens, at);
                entry.globs.extend(globs);
                entry
                    .uses
                    .extend(leaves.into_iter().map(|leaf| (leaf.local, leaf.path)));
                at = end;
                continue;
            }
            _ => index_item(tokens, at, rows, entry),
        }
        at += 1;
    }
}

/// The scope an item defined in the innermost of `blocks` (each `{` with whether it opens a
/// module's body) belongs to beside its module: the block's own, so a const of one function
/// is never another's; `None` for a module's body.
fn block_scope(blocks: &[(usize, bool)]) -> Option<String> {
    match blocks.last() {
        Some(&(open, false)) => Some(format!("{{{open}")),
        _ => None,
    }
}

/// The item at `at`, if one stands there, added to `entry`, with the row it aliases.
fn index_item(tokens: &[Token], at: usize, rows: &BTreeMap<String, Row>, entry: &mut Module) {
    let Some(name) = item_at(tokens, at) else {
        return;
    };
    entry.items.insert(name.to_owned());
    if let Some(row) = alias_target(&tokens[at + 2..])
        && rows.contains_key(&row)
    {
        entry.aliases.insert(name.to_owned(), row);
    }
}

/// Where the path `written`, written in `module`, leads: `crate`, `self` and `super` from the
/// module, a crate's name or a name the module imports from there, else from the module (the
/// relative paths of the 2018 edition). `None` for a type's path (`Self::`).
fn path_from(modules: &Modules, module: &[String], written: &[String]) -> Option<Vec<String>> {
    let mut out = module.to_vec();
    let mut rest = written;
    match written.first().map(String::as_str) {
        Some("crate") => {
            out.truncate(1);
            rest = &written[1..];
        }
        Some("Self") => return None,
        Some(first) if first.starts_with("dotaoss_") => out.clear(),
        Some(first) => {
            // A module the module imports (`use dotaoss_core::rules as r;`) leads where its path
            // does; a bare `use foo;` of a crate leads nowhere new.
            if let Some(imported) = modules.get(module).and_then(|entry| entry.uses.get(first))
                && imported.len() > 1
            {
                out = path_from(modules, module, imported)?;
                rest = &written[1..];
            }
        }
        None => {}
    }
    for segment in rest {
        match segment.as_str() {
            "self" => {}
            "super" if out.len() > 1 => {
                out.pop();
            }
            "super" => return None,
            other => out.push(other.to_owned()),
        }
    }
    Some(out)
}

/// What `name` in a module was found to mean, by `(module, name)`: every candidate item.
type Lookups = BTreeMap<(Vec<String>, String), BTreeSet<Item>>;

/// How a lookup was cut short: by a cycle back to a module and name already being looked
/// into (whose own answer covers what lies past it), or by the depth limit (which leaves what
/// lies past it unexamined, so the answer cannot be trusted to be the only one).
#[derive(Clone, Copy, Debug, Default)]
struct Cut {
    cycle: bool,
    exhausted: bool,
}

/// How deep a lookup follows imports and globs before it gives up.
const LOOKUP_DEPTH: usize = 32;

/// Every item `name` in `module` can mean: its own, else what its import names, else what each
/// of its globs brings in, and how the search was cut short. A cycle is told by module and
/// name, along the one path looked down, so one glob never hides what another brings in;
/// answers no cut touched are kept in `memo`.
fn candidates(
    modules: &Modules,
    module: &[String],
    name: &str,
    stack: &mut Vec<(Vec<String>, String)>,
    memo: &mut Lookups,
) -> (BTreeSet<Item>, Cut) {
    let key = (module.to_vec(), name.to_owned());
    if let Some(found) = memo.get(&key) {
        return (found.clone(), Cut::default());
    }
    if stack.contains(&key) {
        return (
            BTreeSet::new(),
            Cut {
                cycle: true,
                exhausted: false,
            },
        );
    }
    if stack.len() >= LOOKUP_DEPTH {
        return (
            BTreeSet::new(),
            Cut {
                cycle: false,
                exhausted: true,
            },
        );
    }
    let Some(entry) = modules.get(module) else {
        return (BTreeSet::new(), Cut::default());
    };
    if entry.items.contains(name) {
        return (BTreeSet::from([key]), Cut::default());
    }
    stack.push(key.clone());
    let mut found = BTreeSet::new();
    let mut cut = Cut::default();
    for (target, real) in lookup_targets(modules, module, entry, name) {
        let (items, inner) = candidates(modules, &target, &real, stack, memo);
        found.extend(items);
        cut.cycle |= inner.cycle;
        cut.exhausted |= inner.exhausted;
    }
    stack.pop();
    if !cut.cycle && !cut.exhausted {
        memo.insert(key, found.clone());
    }
    (found, cut)
}

/// Where a lookup of `name` in `module` goes on: the path its import of the name names, else
/// each of its globs.
fn lookup_targets(
    modules: &Modules,
    module: &[String],
    entry: &Module,
    name: &str,
) -> Vec<(Vec<String>, String)> {
    match entry.uses.get(name).and_then(|path| path.split_last()) {
        Some((real, before)) => path_from(modules, module, before)
            .map(|target| (target, real.clone()))
            .into_iter()
            .collect(),
        None => entry
            .globs
            .iter()
            .filter_map(|glob| path_from(modules, module, glob))
            .map(|target| (target, name.to_owned()))
            .collect(),
    }
}

/// The item a use of `name`, written after `path` in `module`, means, if this index knows it
/// and it means one only: two globs bringing in distinct items make it mean none.
fn resolve(modules: &Modules, module: &[String], name: &str, path: &[String]) -> Option<Item> {
    resolve_in(modules, module, name, path, &mut Lookups::new())
}

/// [`resolve`], what earlier lookups found kept in `memo`.
fn resolve_in(
    modules: &Modules,
    module: &[String],
    name: &str,
    path: &[String],
    memo: &mut Lookups,
) -> Option<Item> {
    let target = if path.is_empty() {
        module.to_vec()
    } else {
        path_from(modules, module, path)?
    };
    let (found, cut) = candidates(modules, &target, name, &mut Vec::new(), memo);
    // A branch left unexamined at the depth limit may hold another candidate: none is trusted.
    match found.len() {
        1 if !cut.exhausted => found.into_iter().next(),
        _ => None,
    }
}

/// One imported ability row: its const, its Dota key, what a dynamic reader asks of it, and
/// each value's key and field.
#[derive(Clone, Debug, Default)]
struct Row {
    name: String,
    key: String,
    shared_talent: bool,
    cast_point_unset: bool,
    values: Vec<(String, String)>,
}

impl Row {
    fn field_of(&self, key: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(held, _)| held == key)
            .map(|(_, field)| field.as_str())
    }

    fn has_field(&self, field: &str) -> bool {
        self.values.iter().any(|(_, held)| held == field)
    }
}

/// The rows of every generated table, by const.
fn rows() -> BTreeMap<String, Row> {
    let mut out = BTreeMap::new();
    for path in generated_tables() {
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        let shared = path == crate::shared_talents_path();
        for row in rows_of(&text, shared) {
            out.insert(row.name.clone(), row);
        }
    }
    out
}

/// The rows of one generated table, each with the values rules may read.
fn rows_of(text: &str, shared_talent: bool) -> Vec<Row> {
    imported_table(text)
        .abilities
        .into_iter()
        .map(|ability| {
            let setting = |name: &str| {
                let field = ability.fields.iter().find(|field| field.name == name);
                field.map(|field| &field.setting)
            };
            let instant = match setting("cast_point") {
                Some(Setting::Numbers(points)) => points.first().is_none_or(|point| point.0 == 0),
                _ => true,
            };
            let unhurried = match setting("behavior") {
                Some(Setting::Names(flags)) => !flags
                    .iter()
                    .any(|flag| flag == "IMMEDIATE" || flag == "IGNORE_CHANNEL"),
                _ => true,
            };
            Row {
                name: ability.row.to_string(),
                cast_point_unset: instant && unhurried,
                values: ability
                    .values
                    .into_iter()
                    .filter_map(|value| Some((value.key, value.field?.to_string())))
                    .collect(),
                key: ability.key,
                shared_talent,
            }
        })
        .collect()
}

/// A generated hero table, read by the parser the build expands it with.
pub(crate) fn imported_table(text: &str) -> Table {
    Table::read(text).unwrap_or_else(|error| panic!("an imported table: {error}"))
}

/// Every generated hero table and the shared talents table.
pub(crate) fn generated_tables() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = crate::HEROES
        .iter()
        .map(|&(_, dir)| crate::hero_data_path(dir))
        .collect();
    out.push(crate::shared_talents_path());
    out
}

/// The live ability keys of the id registry: the abilities a definition answers for.
fn registered_abilities() -> BTreeSet<String> {
    let path = crate::registry_path();
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    text.lines()
        .filter_map(
            |line| match line.split_whitespace().collect::<Vec<_>>()[..] {
                ["ability", _, "live", key] => Some(key.to_owned()),
                _ => None,
            },
        )
        .collect()
}

/// The hand sources of [`SOURCES`] in path order, the generated tables and test trees left
/// out, each read, or taken from `overrides` where it names the file.
fn hand_sources(overrides: &BTreeMap<PathBuf, String>) -> Vec<(PathBuf, String)> {
    let mut generated: BTreeSet<PathBuf> = generated_tables().into_iter().collect();
    for rel in [
        "crates/dotaoss_data/src/items.rs",
        "crates/dotaoss_data/src/neutral_data.rs",
        "crates/dotaoss_data/src/unit_data.rs",
        "crates/dotaoss_data/src/creep_data.rs",
        "crates/dotaoss_data/src/roshan_data.rs",
        "crates/dotaoss_data/src/map_data.rs",
        "crates/dotaoss_data/src/ability_draft_data.rs",
        "crates/dotaoss_data/src/neutral_item_data.rs",
        "crates/dotaoss_data/src/hero_hulls.rs",
        "crates/dotaoss_data/src/hero_activity.rs",
        "crates/dotaoss_data/src/facing_policy_data.rs",
        "crates/dotaoss_data/src/map/dota_map.rs",
        "crates/dotaoss_data/src/map/demo_map.rs",
        "crates/dotaoss_data/src/map/earlier_map.rs",
        "crates/dotaoss_data/src/map/tree_crosswalk.rs",
        "crates/dotaoss_core/src/data_watch.rs",
    ] {
        generated.insert(repo().join(rel));
    }
    let mut paths = Vec::new();
    for root in SOURCES {
        collect(&repo().join(root), &mut paths);
    }
    let heroes = repo().join("crates/dotaoss_core/src/heroes");
    paths.retain(|path| {
        !generated.contains(path)
            && !path.components().any(|part| part.as_os_str() == "tests")
            && !(path.starts_with(&heroes) && path.ends_with("definition.rs"))
    });
    paths.sort();
    let registry = repo().join("crates/dotaoss_proto");
    let ledger =
        std::fs::read_to_string(registry.join(id_codegen::REGISTRY)).expect("wire ID registry");
    let names =
        std::fs::read_to_string(registry.join(id_codegen::RUST_NAMES)).expect("Rust ID names");
    let ids = id_codegen::parse(&ledger, &names).expect("valid ID registry");
    paths
        .into_iter()
        .map(|path| {
            let text = hand_source(&path, overrides);
            let text = expand_hero_source(&path, text, &heroes, &ids, overrides);
            (path, text)
        })
        .collect()
}

#[path = "../../../crates/dotaoss_core/generated_include.rs"]
mod generated_include;
#[allow(dead_code)]
#[path = "../../../crates/dotaoss_core/hero_codegen.rs"]
mod hero_codegen;
use hero_codegen::rows::{Setting, Table};
#[allow(dead_code)]
#[path = "../../../crates/dotaoss_proto/id_codegen.rs"]
mod id_codegen;

fn hand_source(path: &Path, overrides: &BTreeMap<PathBuf, String>) -> String {
    overrides.get(path).cloned().unwrap_or_else(|| {
        std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"))
    })
}

pub(crate) fn load_ids() -> id_codegen::Ids {
    let registry = repo().join("crates/dotaoss_proto");
    let ledger =
        std::fs::read_to_string(registry.join(id_codegen::REGISTRY)).expect("wire ID registry");
    let names =
        std::fs::read_to_string(registry.join(id_codegen::RUST_NAMES)).expect("Rust ID names");
    id_codegen::parse(&ledger, &names).expect("valid ID registry")
}

// Attribute generated declarations to the same Rust module as their include.
pub(crate) fn expand_hero_source(
    path: &Path,
    source: String,
    heroes: &Path,
    ids: &id_codegen::Ids,
    overrides: &BTreeMap<PathBuf, String>,
) -> String {
    if !path.starts_with(heroes) {
        return source;
    }
    if path.ends_with("kit.rs") {
        let mut file = syn::parse_file(&source).expect("valid hero kit");
        hero_codegen::expand_legacy_body(&mut file)
            .unwrap_or_else(|error| panic!("{path:?}: {error}"));
        return prettyplease::unparse(&file);
    }
    if !path.ends_with("mod.rs") {
        return source;
    }
    let mut file = syn::parse_file(&source).expect("valid hero module");
    let parent = path.parent().expect("hero parent");
    if parent == heroes {
        let Some(at) = generated_include::include_position(&file, "registered_heroes.rs") else {
            return source;
        };
        let generated = vec![hero_codegen::registered_heroes(&ids[0])];
        file.items.splice(at..=at, generated);
        return prettyplease::unparse(&file);
    }
    let module = parent
        .file_name()
        .and_then(|name| name.to_str())
        .expect("hero module name");
    if let Some(at) = file.items.iter().position(|item| {
        matches!(
            item,
            syn::Item::Macro(row)
                if row.mac.path.is_ident("include")
                    && syn::parse2::<syn::LitStr>(row.mac.tokens.clone())
                        .is_ok_and(|lit| lit.value() == "definition.rs")
        )
    }) {
        let def_src = hand_source(&parent.join("definition.rs"), overrides);
        let def_file = syn::parse_file(&def_src).expect("valid hero definition.rs");
        file.items.splice(at..=at, def_file.items);
        return prettyplease::unparse(&file);
    }
    let replacement = format!("hero_{module}.rs");
    let Some(at) = generated_include::include_position(&file, &replacement) else {
        return source;
    };
    let template = hand_source(&parent.join("definition.rs"), overrides);
    let data = hand_source(&crate::hero_data_path(module), overrides);
    let generated = hero_codegen::expand(&template, &data, ids)
        .unwrap_or_else(|error| panic!("{path:?}: {error}"))
        .items;
    file.items.splice(at..=at, generated);
    prettyplease::unparse(&file)
}

#[test]
fn wiring_expands_the_actual_hero_include_with_any_rust_layout() {
    let heroes = repo().join("crates/dotaoss_core/src/heroes");
    let ids = id_codegen::parse("hero 0 live npc_dota_hero_axe", "").unwrap();
    let source = r#"// include!(concat!(env!("OUT_DIR"), "/registered_heroes.rs"));
        include! ( concat! (env!("OUT_DIR"), "/registered_heroes.rs",) );
    "#;
    let expanded = expand_hero_source(
        &heroes.join("mod.rs"),
        source.into(),
        &heroes,
        &ids,
        &BTreeMap::new(),
    );
    let file = syn::parse_file(&expanded).unwrap();
    assert!(
        file.items
            .iter()
            .any(|item| matches!(item, syn::Item::Const(row) if row.ident == "REGISTERED_HEROES"))
    );
    assert!(
        !file
            .items
            .iter()
            .any(|item| matches!(item, syn::Item::Macro(row) if row.mac.path.is_ident("include")))
    );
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

/// The row an alias const names: `: &AbilityData = &…::ROW;` after its name.
fn alias_target(rest: &[Token]) -> Option<String> {
    let equals = rest.iter().position(|t| *t == Token::Punct('='))?;
    if !rest[..equals].contains(&Token::Ident("AbilityData".to_owned())) {
        return None;
    }
    let value = &rest[equals + 1..];
    let end = value.iter().position(|t| *t == Token::Punct(';'))?;
    let path_only = value[..end]
        .iter()
        .all(|t| matches!(t, Token::Ident(_) | Token::Punct('&' | ':')));
    match value[..end].last() {
        Some(Token::Ident(row)) if path_only => Some(row.clone()),
        _ => None,
    }
}

/// A call holding a string: the function it stands in, the call as written (its tokens joined,
/// and the token after it), and whether its selector (its receiver, or its first argument) is
/// a parameter of that function.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Call {
    function: String,
    shape: String,
    by_parameter: bool,
}

/// A name that may be an item's, as [`FileScan::uses`] holds it.
type ItemUse = (Vec<String>, String, Vec<String>, Option<Item>);

/// Each hand source's calls holding a string and its functions' [`body_hash`]es.
type Readers = BTreeMap<PathBuf, (BTreeSet<Call>, BTreeSet<(String, u64)>)>;

/// What one file says of the values.
#[derive(Default)]
struct FileScan {
    /// `(row, field)` read, with the const or static whose initializer reads it, if any.
    reads: Vec<(String, String, Option<Item>)>,
    /// Each name that may be an item's: the module using it, the name, the path written before
    /// it, and the item whose initializer uses it (`None`: live code).
    uses: BTreeSet<ItemUse>,
    /// Every call holding a string.
    calls: BTreeSet<Call>,
    /// Each function's name with [`body_hash`] of its tokens, its signature through its body.
    bodies: BTreeSet<(String, u64)>,
}

/// The FNV-1a hash of `tokens`, each told apart from the next: what pins a dynamic reader's
/// function as audited, its whitespace and comments aside.
fn body_hash(tokens: &[Token]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut feed = |bytes: &[u8]| {
        for &byte in bytes {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for token in tokens {
        match token {
            Token::Ident(name) => feed(name.as_bytes()),
            Token::Str(text) => {
                feed(b"\"");
                feed(text.as_bytes());
            }
            Token::Punct(c) => feed(c.to_string().as_bytes()),
        }
        feed(&[0]);
    }
    hash
}

/// A name in scope: the row it stands for, if it stands for one, as its typed values or as
/// its `AbilityData`. A match arm's or a closure's name holds until the arm or the closure
/// ends: `until` its block and parenthesis depths.
#[derive(Clone, Debug)]
struct Binding {
    name: String,
    depth: usize,
    row: Option<(String, Kind)>,
    until: Option<(usize, usize)>,
    /// The `}` whose block the name holds until: an `if let`'s or a `while let`'s.
    until_token: Option<usize>,
}

/// How a name stands for a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Typed,
    Keyed,
}

/// A function being read: its name, its parameters, where its `fn` stands, and the depth of
/// its body once open.
#[derive(Clone, Debug)]
struct Function {
    name: String,
    params: Vec<String>,
    start: usize,
    body: usize,
}

/// The state of a scan of one file.
struct Scanner<'a> {
    tokens: &'a [Token],
    rows: &'a BTreeMap<String, Row>,
    modules: &'a Modules,
    /// The file's module, and the inline modules open in it with the depth of their bodies.
    root: Vec<String>,
    inline: Vec<(String, usize)>,
    bindings: Vec<Binding>,
    /// The `use`s of open blocks: what each brings in, the path it names, and its block's depth.
    block_uses: Vec<(String, Vec<String>, usize)>,
    /// Bindings waiting for a statement's end (a `let`) or for a block to open (an `if let`):
    /// the depth or the token of the block, and the bindings.
    after_statement: Vec<(usize, Vec<Binding>)>,
    /// Pattern bindings of `if let`s and `while let`s: the token they take hold at (right
    /// after their value), the `}` ending the block they guard, and the bindings.
    scheduled: Vec<(usize, usize, Vec<Binding>)>,
    /// The `{` of every block open, the innermost last, with whether it is a module's body.
    blocks: Vec<(usize, bool)>,
    /// The function whose signature was read last, and the functions whose bodies are open.
    signature: Option<Function>,
    functions: Vec<Function>,
    depth: usize,
    parens: usize,
    owner: Option<(Item, usize)>,
    scan: FileScan,
}

impl<'a> Scanner<'a> {
    fn new(
        tokens: &'a [Token],
        rows: &'a BTreeMap<String, Row>,
        modules: &'a Modules,
        path: Option<&Path>,
    ) -> Self {
        Scanner {
            tokens,
            rows,
            modules,
            root: module_of(path),
            inline: Vec::new(),
            bindings: Vec::new(),
            block_uses: Vec::new(),
            after_statement: Vec::new(),
            scheduled: Vec::new(),
            blocks: Vec::new(),
            signature: None,
            functions: Vec::new(),
            depth: 0,
            parens: 0,
            owner: None,
            scan: FileScan::default(),
        }
    }

    fn ident(&self, at: usize) -> Option<&'a str> {
        match self.tokens.get(at) {
            Some(Token::Ident(name)) => Some(name),
            _ => None,
        }
    }

    fn punct(&self, at: usize) -> Option<char> {
        match self.tokens.get(at) {
            Some(Token::Punct(c)) => Some(*c),
            _ => None,
        }
    }

    /// The module the scan stands in.
    fn module(&self) -> Vec<String> {
        let mut module = self.root.clone();
        module.extend(self.inline.iter().map(|(name, _)| name.clone()));
        module
    }

    /// Scans the whole file.
    fn run(mut self) -> FileScan {
        let mut at = 0;
        while at < self.tokens.len() {
            at = self.step(at);
        }
        self.scan
    }

    /// Scans the token at `at`; where the next token to scan is.
    fn step(&mut self, at: usize) -> usize {
        if let Some(end) = test_item_end(self.tokens, at) {
            return end;
        }
        if let Some(name) = inline_module(self.tokens, at) {
            self.inline.push((name.to_owned(), self.depth + 1));
            return at + 2;
        }
        self.activate(at);
        let tokens = self.tokens;
        match &tokens[at] {
            Token::Ident(word) if word == "if" && self.is_guard(at) => self.note_guard(at),
            Token::Punct('{') => self.open(at),
            Token::Punct('}') => self.close(at),
            Token::Punct(';') => self.end_statement(),
            Token::Punct('(' | '[') => self.parens += 1,
            Token::Punct(')' | ']') => self.close_paren(),
            Token::Punct(',') => self.end_transient(),
            Token::Punct('=') if self.punct(at + 1) == Some('>') => self.note_arm(at),
            Token::Punct('|') => self.note_closure(at),
            Token::Ident(word) if word == "use" => return self.note_use(at),
            Token::Ident(word) if word == "fn" => self.note_signature(at),
            Token::Ident(word) if word == "let" => self.note_let(at),
            Token::Ident(word) if word == "const" || word == "static" => self.note_item(at),
            Token::Ident(name) => self.note_ident(at, name),
            Token::Str(_) => self.note_call(at),
            Token::Punct(_) => {}
        }
        at + 1
    }

    fn open(&mut self, at: usize) {
        self.depth += 1;
        if let Some(mut function) = self.signature.take() {
            for param in &function.params {
                self.bind(param.clone(), None, None);
            }
            function.body = self.depth;
            self.functions.push(function);
        }
        let module_body = self
            .inline
            .last()
            .is_some_and(|(_, body)| *body == self.depth);
        self.blocks.push((at, module_body));
    }

    /// Puts the `if let` and `while let` bindings taking hold at `at` in scope.
    fn activate(&mut self, at: usize) {
        let ready: Vec<(usize, Vec<Binding>)> = self
            .scheduled
            .iter()
            .filter(|(start, _, _)| *start == at)
            .map(|(_, close, bindings)| (*close, bindings.clone()))
            .collect();
        self.scheduled.retain(|(start, _, _)| *start != at);
        for (close, bindings) in ready {
            for binding in bindings {
                self.bindings.push(Binding {
                    depth: self.depth,
                    until_token: Some(close),
                    ..binding
                });
            }
        }
    }

    fn bind(&mut self, name: String, row: Option<(String, Kind)>, until: Option<(usize, usize)>) {
        self.bindings.push(Binding {
            name,
            depth: self.depth,
            row,
            until,
            until_token: None,
        });
    }

    fn close(&mut self, at: usize) {
        let depth = self.depth;
        self.bindings
            .retain(|binding| binding.depth < depth && binding.until_token != Some(at));
        self.blocks.pop();
        self.block_uses.retain(|(_, _, at)| *at < depth);
        while let Some(function) = self.functions.last()
            && function.body >= depth
        {
            let start = function.start;
            let name = function.name.clone();
            self.functions.pop();
            let hash = body_hash(&self.tokens[start..=at]);
            self.scan.bodies.insert((name, hash));
        }
        self.after_statement.retain(|(at, _)| *at < depth);
        if self.inline.last().is_some_and(|(_, body)| *body == depth) {
            self.inline.pop();
        }
        self.depth = depth.saturating_sub(1);
        if self.owner.as_ref().is_some_and(|(_, at)| *at > self.depth) {
            self.owner = None;
        }
    }

    fn close_paren(&mut self) {
        self.parens = self.parens.saturating_sub(1);
        let (depth, parens) = (self.depth, self.parens);
        self.bindings.retain(|binding| {
            binding
                .until
                .is_none_or(|(at, inside)| at != depth || inside <= parens)
        });
    }

    /// A `,` ends the match arm or the closure argument standing at its depths.
    fn end_transient(&mut self) {
        let here = Some((self.depth, self.parens));
        self.bindings.retain(|binding| binding.until != here);
    }

    fn end_statement(&mut self) {
        self.signature = None;
        let depth = self.depth;
        self.bindings
            .retain(|binding| binding.until.is_none_or(|(at, _)| at != depth));
        let ended: Vec<Binding> = self
            .after_statement
            .iter()
            .filter(|(at, _)| *at == depth)
            .flat_map(|(_, bindings)| bindings.clone())
            .collect();
        self.after_statement.retain(|(at, _)| *at != depth);
        for binding in ended {
            self.bind(binding.name, binding.row, None);
        }
        if self.owner.as_ref().is_some_and(|(_, at)| *at == depth) {
            self.owner = None;
        }
    }

    /// A match arm's `=>` at `at`: the names its pattern binds shadow outer names, standing for
    /// nothing, until the arm ends; the arm before it at the same depths ends here.
    fn note_arm(&mut self, at: usize) {
        self.end_transient();
        let start = self.arm_start(at);
        let end = (start..at)
            .find(|&t| self.ident(t) == Some("if"))
            .unwrap_or(at);
        self.shadow(start, end);
    }

    /// Where the arm whose `=>` or guard stands at `at` starts.
    fn arm_start(&self, at: usize) -> usize {
        let mut depth = 0usize;
        let mut start = at;
        while start > 0 {
            // A `}` right before the arrow closes a struct pattern; any other ends the arm
            // before.
            match self.punct(start - 1) {
                Some('}') if depth == 0 && start != at => break,
                Some(')' | ']' | '}') => depth += 1,
                Some('(' | '[' | '{') if depth > 0 => depth -= 1,
                Some(',' | '{') if depth == 0 => break,
                _ => {}
            }
            start -= 1;
        }
        start
    }

    /// Binds every name of the pattern `start..end` to nothing until the arm or closure ends.
    fn shadow(&mut self, start: usize, end: usize) {
        let until = Some((self.depth, self.parens));
        let names: Vec<String> = (start..end)
            .filter(|&t| self.is_pattern_name(t))
            .filter_map(|t| self.ident(t).map(str::to_owned))
            .collect();
        for name in names {
            self.bind(name, None, until);
        }
    }

    /// A closure's `|` at `at`: its parameters shadow outer names until the closure ends.
    fn note_closure(&mut self, at: usize) {
        let opens = matches!(self.punct(at.wrapping_sub(1)), Some('(' | ',' | '=' | '|'))
            || matches!(self.ident(at.wrapping_sub(1)), Some("move" | "return"));
        if !opens || self.punct(at + 1) == Some('|') {
            return;
        }
        let Some(close) =
            (at + 1..self.tokens.len().min(at + 40)).find(|&t| self.punct(t) == Some('|'))
        else {
            return;
        };
        if (at + 1..close).any(|t| matches!(self.punct(t), Some(';' | '{' | '}'))) {
            return;
        }
        self.shadow(at + 1, close);
    }

    /// A `use`: a module-level one is the index's; one in a block brings its renamed rows and
    /// aliases into that block. It makes nothing live either way.
    fn note_use(&mut self, at: usize) -> usize {
        let (leaves, _, end) = use_tree(self.tokens, at);
        let module_level = self.depth == self.inline.last().map_or(0, |(_, body)| *body);
        if !module_level {
            for leaf in leaves {
                let Some((name, path)) = leaf.path.split_last() else {
                    continue;
                };
                let row = self
                    .typed_row_named(name)
                    .map(|row| (row, Kind::Typed))
                    .or_else(|| {
                        self.keyed_row_named(name, path)
                            .map(|row| (row, Kind::Keyed))
                    });
                self.block_uses
                    .push((leaf.local.clone(), leaf.path.clone(), self.depth));
                self.bind(leaf.local, row, None);
            }
        }
        end
    }

    /// The name and path a use written as `name` after `path` names through the `use`s of the
    /// open blocks: `r::X` after `use dotaoss_core::rules as r;` is `dotaoss_core::rules::X`.
    fn through_block_uses(&self, name: &str, path: Vec<String>) -> (String, Vec<String>) {
        let first = path.first().map_or(name, String::as_str);
        let Some((_, used, _)) = self
            .block_uses
            .iter()
            .rev()
            .find(|(local, _, _)| local == first)
        else {
            return (name.to_owned(), path);
        };
        if path.is_empty() {
            return match used.split_last() {
                Some((last, before)) => (last.clone(), before.to_vec()),
                None => (name.to_owned(), path),
            };
        }
        let mut full = used.clone();
        full.extend(path[1..].iter().cloned());
        (name.to_owned(), full)
    }

    /// A function's signature: its name and parameters, which shadow outer names in its body.
    fn note_signature(&mut self, at: usize) {
        let name = self.ident(at + 1).unwrap_or_default().to_owned();
        let Some(open) = (at..self.tokens.len()).find(|&t| self.punct(t) == Some('(')) else {
            return;
        };
        let mut params = Vec::new();
        let mut depth = 0usize;
        for t in open..self.tokens.len() {
            match self.punct(t) {
                Some('(' | '<' | '[') => depth += 1,
                Some('>') if self.punct(t - 1) == Some('-') => {}
                Some(')' | '>' | ']') => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                Some(':') if depth == 1 && self.is_annotation(t) => {
                    if let Some(param) = self.ident(t.wrapping_sub(1)) {
                        params.push(param.to_owned());
                    }
                }
                _ => {}
            }
        }
        self.signature = Some(Function {
            name,
            params,
            start: at,
            body: 0,
        });
    }

    /// A `let`: its names stand for a row when its value is one, from after its statement for
    /// a plain `let` (its initializer still sees the names before it), and only inside the
    /// block it guards for an `if let` or a `while let`.
    fn note_let(&mut self, at: usize) {
        let guards = matches!(self.ident(at.wrapping_sub(1)), Some("if" | "while"))
            || self.punct(at.wrapping_sub(1)) == Some('&');
        let Some(equals) = (at..self.tokens.len()).find(|&t| self.punct(t) == Some('=')) else {
            return;
        };
        let pattern_end = (at + 1..equals)
            .find(|&t| self.is_annotation(t))
            .unwrap_or(equals);
        if guards {
            let Some(block) = self.guarded_block(equals) else {
                return;
            };
            let value_end = self.chain_end(equals, block);
            let bindings = self.pattern_bindings(at + 1, pattern_end, equals + 1, value_end);
            let close = self.matching_brace(block);
            self.scheduled.push((value_end, close, bindings));
        } else {
            let end = (equals..self.tokens.len())
                .find(|&t| self.punct(t) == Some(';'))
                .unwrap_or(self.tokens.len());
            let bindings = self.pattern_bindings(at + 1, pattern_end, equals + 1, end);
            self.after_statement.push((self.depth, bindings));
        }
    }

    /// Where the value of a guarding `let` whose `=` is at `equals` ends: at the `&&` of the
    /// next operand of its chain, or at the block it guards.
    fn chain_end(&self, equals: usize, block: usize) -> usize {
        let mut depth = 0usize;
        for t in equals..block {
            match self.punct(t) {
                Some('(' | '[' | '{') => depth += 1,
                Some(')' | ']' | '}') => depth = depth.saturating_sub(1),
                Some('&') if depth == 0 && self.punct(t + 1) == Some('&') => return t,
                _ => {}
            }
        }
        block
    }

    /// The `}` closing the `{` at `open`.
    fn matching_brace(&self, open: usize) -> usize {
        let mut depth = 0usize;
        for t in open..self.tokens.len() {
            match self.punct(t) {
                Some('{') => depth += 1,
                Some('}') => {
                    depth -= 1;
                    if depth == 0 {
                        return t;
                    }
                }
                _ => {}
            }
        }
        self.tokens.len()
    }

    /// Whether the `if` at `at` is a match arm's guard: no `=>` stands between it and its arm's
    /// start, and one follows it before its statement, its arm or its block ends.
    fn is_guard(&self, at: usize) -> bool {
        let start = self.arm_start(at);
        let arrow = |t: usize| self.punct(t) == Some('=') && self.punct(t + 1) == Some('>');
        if (start..at).any(arrow) {
            return false;
        }
        // A guard may hold blocks and closures (`if { … } =>`): its groups are passed over.
        let mut depth = 0usize;
        for t in at + 1..self.tokens.len() {
            match self.punct(t) {
                Some('(' | '[' | '{') => depth += 1,
                Some(')' | ']' | '}') if depth == 0 => return false,
                Some(')' | ']' | '}') => depth -= 1,
                Some('=') if depth == 0 && arrow(t) => return true,
                Some(';' | ',') if depth == 0 => return false,
                _ => {}
            }
        }
        false
    }

    /// A match arm's guard at `at`: the names of the arm's pattern shadow outer names from the
    /// guard on, so it reads no outer receiver either.
    fn note_guard(&mut self, at: usize) {
        let start = self.arm_start(at);
        self.shadow(start, at);
    }

    /// Whether the `:` at `at` starts a type annotation rather than a path's `::`.
    fn is_annotation(&self, at: usize) -> bool {
        self.punct(at) == Some(':')
            && self.punct(at + 1) != Some(':')
            && self.punct(at.wrapping_sub(1)) != Some(':')
    }

    /// The block an `if let` or a `while let` whose `=` is at `equals` guards: the first `{`
    /// outside parentheses and brackets.
    fn guarded_block(&self, equals: usize) -> Option<usize> {
        let mut depth = 0usize;
        for t in equals..self.tokens.len() {
            match self.punct(t) {
                Some('(' | '[') => depth += 1,
                Some(')' | ']') => depth = depth.saturating_sub(1),
                Some('{') if depth == 0 => return Some(t),
                Some(';') => return None,
                _ => {}
            }
        }
        None
    }

    /// The names of the pattern `pattern..pattern_end`, the one name standing for the row of
    /// the value `value..value_end` when the pattern is a name (or `Some(name)` over
    /// `Some(value)`), every name standing for nothing otherwise.
    fn pattern_bindings(
        &self,
        pattern: usize,
        pattern_end: usize,
        value: usize,
        value_end: usize,
    ) -> Vec<Binding> {
        let names: Vec<String> = (pattern..pattern_end)
            .filter(|&t| self.is_pattern_name(t))
            .filter_map(|t| self.ident(t).map(str::to_owned))
            .collect();
        let wrapped = |start: usize, end: usize| {
            self.ident(start) == Some("Some")
                && self.punct(start + 1) == Some('(')
                && self.punct(end.wrapping_sub(1)) == Some(')')
        };
        let row = match (names.as_slice(), pattern_end - pattern) {
            ([_], 1 | 2) => self.row_value(value, value_end),
            ([_], 4) if wrapped(pattern, pattern_end) && wrapped(value, value_end) => {
                self.row_value(value + 2, value_end - 1)
            }
            _ => None,
        };
        names
            .into_iter()
            .map(|name| Binding {
                name,
                depth: 0,
                row: row.clone(),
                until: None,
                until_token: None,
            })
            .collect()
    }

    /// Whether the identifier at `at` of a pattern is a name it binds, not a path, a variant
    /// or a keyword.
    fn is_pattern_name(&self, at: usize) -> bool {
        let Some(name) = self.ident(at) else {
            return false;
        };
        let path_next = self.punct(at + 1) == Some(':') && self.punct(at + 2) == Some(':');
        name.starts_with(|c: char| c.is_lowercase() || c == '_')
            && !matches!(name, "mut" | "ref" | "_" | "if" | "move")
            && !matches!(self.punct(at + 1), Some('(' | '{'))
            && !path_next
            && self.punct(at.wrapping_sub(1)) != Some(':')
    }

    /// The row the value `start..end` names, typed or not: `&…::NAME` or `NAME`.
    fn row_value(&self, start: usize, end: usize) -> Option<(String, Kind)> {
        if start >= end
            || !(start..end).all(|t| {
                matches!(
                    self.tokens.get(t),
                    Some(Token::Ident(_) | Token::Punct('&' | ':'))
                )
            })
        {
            return None;
        }
        let name = self.ident(end - 1)?;
        let path = self.path_before(end - 1);
        self.receiver(name, &path, Kind::Typed)
            .map(|row| (row, Kind::Typed))
            .or_else(|| {
                self.receiver(name, &path, Kind::Keyed)
                    .map(|row| (row, Kind::Keyed))
            })
    }

    /// `const NAME: … = …;`: reads in its initializer count only if live code reaches it.
    fn note_item(&mut self, at: usize) {
        if let Some(name) = item_at(self.tokens, at)
            && self.owner.is_none()
        {
            let mut module = self.module();
            module.extend(block_scope(&self.blocks));
            self.owner = Some(((module, name.to_owned()), self.depth));
        }
    }

    /// The scope a bare `name` means an item of: the innermost open block defining an item
    /// of that name, else the module.
    fn scope_of(&self, name: &str) -> Vec<String> {
        let module = self.module();
        for &(open, module_body) in self.blocks.iter().rev() {
            if module_body {
                break;
            }
            let mut scope = module.clone();
            scope.push(format!("{{{open}"));
            if self
                .modules
                .get(&scope)
                .is_some_and(|entry| entry.items.contains(name))
            {
                return scope;
            }
        }
        module
    }

    fn owner_item(&self) -> Option<Item> {
        self.owner.as_ref().map(|(item, _)| item.clone())
    }

    /// The path written before the name at `at`: `a::b::NAME` gives `[a, b]`.
    fn path_before(&self, at: usize) -> Vec<String> {
        let mut path = Vec::new();
        let mut t = at;
        while t >= 3 && self.punct(t - 1) == Some(':') && self.punct(t - 2) == Some(':') {
            match self.ident(t - 3) {
                Some(segment) => path.push(segment.to_owned()),
                None => break,
            }
            t -= 3;
        }
        path.reverse();
        path
    }

    /// A name: a use of an item when it may be one, and a typed or keyed read when one
    /// follows.
    fn note_ident(&mut self, at: usize, name: &str) {
        let defining = matches!(self.ident(at.wrapping_sub(1)), Some("const" | "static"));
        let path = self.path_before(at);
        if !defining && name.starts_with(|c: char| c.is_uppercase()) {
            let (named, written) = self.through_block_uses(name, path.clone());
            let scope = if written.is_empty() {
                self.scope_of(&named)
            } else {
                self.module()
            };
            let entry = (scope, named, written, self.owner_item());
            self.scan.uses.insert(entry);
        }
        if self.punct(at + 1) != Some('.') {
            return;
        }
        let Some(member) = self.ident(at + 2) else {
            return;
        };
        if let Some(row) = self.receiver(name, &path, Kind::Typed)
            && self.rows[&row].has_field(member)
        {
            self.read(row, member.to_owned());
        } else if matches!(member, "value" | "find")
            && self.punct(at + 3) == Some('(')
            && let Some(Token::Str(key)) = self.tokens.get(at + 4)
            && self.punct(at + 5) == Some(')')
            && let Some(row) = self.receiver(name, &path, Kind::Keyed)
            && let Some(field) = self.rows[&row].field_of(key).map(str::to_owned)
        {
            self.read(row, field);
        }
    }

    fn read(&mut self, row: String, field: String) {
        let owner = self.owner_item();
        self.scan.reads.push((row, field, owner));
    }

    /// The row `name` stands for as `kind`: a binding in scope when it is bare, else the row's
    /// own name, a module-level import of it or an alias.
    fn receiver(&self, name: &str, path: &[String], kind: Kind) -> Option<String> {
        if path.is_empty()
            && let Some(binding) = self.bindings.iter().rev().find(|b| b.name == name)
        {
            let (row, held) = binding.row.clone()?;
            return (held == kind).then_some(row);
        }
        let module = self.module();
        let imported = path
            .is_empty()
            .then(|| self.modules.get(&module)?.uses.get(name))
            .flatten();
        let (named, path) = match imported.and_then(|used| used.split_last()) {
            Some((last, before)) => (last.as_str(), before),
            None => (name, path),
        };
        match kind {
            Kind::Typed => self.typed_row_named(named),
            Kind::Keyed => self.keyed_row_named(named, path),
        }
    }

    /// The row whose typed values the const `name` is: `ROW_V`.
    fn typed_row_named(&self, name: &str) -> Option<String> {
        let row = name.strip_suffix("_V")?;
        self.rows.contains_key(row).then(|| row.to_owned())
    }

    /// The row the const `name`, written after `path`, is as `AbilityData`: the row itself,
    /// or the row of the alias const the name resolves to; none when it resolves to none.
    fn keyed_row_named(&self, name: &str, path: &[String]) -> Option<String> {
        if self.rows.contains_key(name) {
            return Some(name.to_owned());
        }
        let (module, real) = resolve(self.modules, &self.module(), name, path)?;
        self.modules.get(&module)?.aliases.get(&real).cloned()
    }

    /// A string argument: the call holding it, as written, when live code makes it.
    fn note_call(&mut self, at: usize) {
        if self.owner.is_some() {
            return;
        }
        let Some(open) = self.call_open(at) else {
            return;
        };
        let method = self.punct(open.wrapping_sub(2)) == Some('.');
        let (start, root) = if method {
            (open.wrapping_sub(3), self.ident(open.wrapping_sub(3)))
        } else {
            (open.wrapping_sub(1), self.ident(open + 1))
        };
        let Some(close) = self.matching_close(open) else {
            return;
        };
        let shape: String = self.tokens[start.min(close)..(close + 2).min(self.tokens.len())]
            .iter()
            .map(|token| match token {
                Token::Ident(name) => name.clone(),
                Token::Str(text) => format!("\"{text}\""),
                Token::Punct(c) => c.to_string(),
            })
            .collect();
        let (function, by_parameter) = match self.functions.last() {
            Some(function) => (
                function.name.clone(),
                root.is_some_and(|root| function.params.iter().any(|p| p == root)),
            ),
            None => (String::new(), false),
        };
        self.scan.calls.insert(Call {
            function,
            shape,
            by_parameter,
        });
    }

    /// The `(` of the call whose arguments hold the token at `at`.
    fn call_open(&self, at: usize) -> Option<usize> {
        let mut depth = 0usize;
        for t in (0..at).rev() {
            match self.punct(t) {
                Some(')' | ']') => depth += 1,
                Some('(' | '[') if depth > 0 => depth -= 1,
                Some('(') => return Some(t),
                Some(';' | '{' | '}') => return None,
                _ => {}
            }
        }
        None
    }

    /// The `)` closing the `(` at `open`.
    fn matching_close(&self, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        for t in open..self.tokens.len() {
            match self.punct(t) {
                Some('(') => depth += 1,
                Some(')') => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(t);
                    }
                }
                _ => {}
            }
        }
        None
    }
}

/// The items live code reaches: an item a use outside any initializer means, or one a use in
/// the initializer of an item it reaches means. A `const _` is always evaluated, so what its
/// initializer uses is live.
fn live_items(modules: &Modules, scans: &[FileScan]) -> BTreeSet<Item> {
    let mut edges: BTreeMap<Item, BTreeSet<Item>> = BTreeMap::new();
    let mut live: BTreeSet<Item> = BTreeSet::new();
    // A name no module defines an item by (a type's, a variant's) means no item.
    let named: BTreeSet<&str> = modules
        .values()
        .flat_map(|entry| entry.items.iter().chain(entry.uses.keys()))
        .map(String::as_str)
        .collect();
    let mut memo = Lookups::new();
    for scan in scans {
        for (module, name, path, owner) in &scan.uses {
            if !named.contains(name.as_str()) {
                continue;
            }
            let Some(meant) = resolve_in(modules, module, name, path, &mut memo) else {
                continue;
            };
            match owner {
                None => {
                    live.insert(meant);
                }
                Some(owner) if owner.1 == "_" => {
                    live.insert(meant);
                }
                Some(owner) if *owner != meant => {
                    edges.entry(owner.clone()).or_default().insert(meant);
                }
                Some(_) => {}
            }
        }
    }
    let mut pending: Vec<Item> = live.iter().cloned().collect();
    while let Some(item) = pending.pop() {
        for next in edges.get(&item).into_iter().flatten() {
            if live.insert(next.clone()) {
                pending.push(next.clone());
            }
        }
    }
    live
}

/// Every `(row, field)` a dynamic reader of [`DYNAMIC`] wires: one whose call stands in its
/// function as written, its row chosen by the function's parameter, and whose function is the
/// one audited ([`Dynamic::body`]).
fn dynamic_reads(scans: &Readers, rows: &BTreeMap<String, Row>) -> BTreeSet<(String, String)> {
    let registered = registered_abilities();
    let mut out = BTreeSet::new();
    for reader in &DYNAMIC {
        if !reader_stands(reader, scans) {
            continue;
        }
        for row in rows.values() {
            let reached = match reader.reach {
                Reach::Abilities { except } => {
                    registered.contains(&row.key) && !except.contains(&row.name.as_str())
                }
                Reach::CastPointUnset => registered.contains(&row.key) && row.cast_point_unset,
                Reach::SharedTalents => row.shared_talent,
            };
            if let (true, Some(field)) = (reached, row.field_of(reader.key)) {
                out.insert((row.name.clone(), field.to_owned()));
            }
        }
    }
    out
}

/// Whether `reader`'s call stands in its file as written and its function is the audited one.
fn reader_stands(reader: &Dynamic, scans: &Readers) -> bool {
    let Some((calls, bodies)) = scans.get(&repo().join(reader.file)) else {
        return false;
    };
    let call = Call {
        function: reader.function.to_owned(),
        shape: reader.shape.to_owned(),
        by_parameter: true,
    };
    calls.contains(&call)
        && bodies.contains(&(reader.function.to_owned(), reader.body))
        && reader.helpers.iter().all(|pin| pin_stands(pin, scans))
}

/// Whether `pin`'s function stands in its file as audited.
fn pin_stands(pin: &Pin, scans: &Readers) -> bool {
    scans
        .get(&repo().join(pin.file))
        .is_some_and(|(_, bodies)| bodies.contains(&(pin.function.to_owned(), pin.body)))
}

/// The hashes `function` of `file` has now: what a changed reader or helper is pinned to anew.
fn hashes_now(scans: &Readers, file: &str, function: &str) -> Vec<u64> {
    scans
        .get(&repo().join(file))
        .into_iter()
        .flat_map(|(_, bodies)| bodies.iter())
        .filter(|(name, _)| name == function)
        .map(|(_, hash)| *hash)
        .collect()
}

/// The calls and function bodies of each hand source, and every value the hand sources wire,
/// the files of `overrides` read as given.
fn scan_sources(
    overrides: &BTreeMap<PathBuf, String>,
    rows: &BTreeMap<String, Row>,
) -> (Readers, BTreeSet<(String, String)>) {
    let sources = hand_sources(overrides);
    let tokenized: Vec<Vec<Token>> = sources.iter().map(|(_, text)| tokens(text)).collect();
    let mut modules = Modules::new();
    for ((path, _), tokens) in sources.iter().zip(&tokenized) {
        index_file(tokens, Some(path), rows, &mut modules);
    }
    let mut scans = Vec::new();
    let mut readers = BTreeMap::new();
    for ((path, _), tokens) in sources.iter().zip(&tokenized) {
        let mut scan = Scanner::new(tokens, rows, &modules, Some(path)).run();
        let calls = std::mem::take(&mut scan.calls);
        readers.insert(path.clone(), (calls, std::mem::take(&mut scan.bodies)));
        scans.push(scan);
    }
    let live = live_items(&modules, &scans);
    let mut wired = BTreeSet::new();
    for scan in &scans {
        for (row, field, owner) in &scan.reads {
            if owner
                .as_ref()
                .is_none_or(|owner| owner.1 == "_" || live.contains(owner))
            {
                wired.insert((row.clone(), field.clone()));
            }
        }
    }
    (readers, wired)
}

use crate::wiring_tables::{PRESENTATION_VALUES, RETIRED_VALUES};

/// Every active value no hand source wires, as `ROW_V.field`, the files of `overrides` read as given.
fn unwired_with(overrides: &BTreeMap<PathBuf, String>) -> BTreeSet<String> {
    let rows = rows();
    let (readers, mut wired) = scan_sources(overrides, &rows);
    wired.extend(dynamic_reads(&readers, &rows));
    let mut unwired: BTreeSet<String> = rows
        .values()
        .flat_map(|row| row.values.iter().map(move |(_, field)| (row, field)))
        .filter(|(row, field)| !wired.contains(&(row.name.clone(), (*field).clone())))
        .map(|(row, field)| format!("{}_V.{field}", row.name))
        .collect();
    for retired in RETIRED_VALUES {
        assert!(
            unwired.remove(*retired),
            "retired value {retired} is absent from the import or has a live reader"
        );
    }
    for presentation in PRESENTATION_VALUES {
        assert!(
            unwired.remove(*presentation),
            "presentation value {presentation} is absent from the import or has a live reader"
        );
    }
    unwired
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
    parse_baseline(&text)
}

/// The values a baseline file lists, as `ROW_V.field`.
fn parse_baseline(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let (row, fields) = line.split_once(':').unwrap_or_else(|| panic!("{line:?}"));
        for field in fields.split_whitespace() {
            out.insert(format!("{row}.{field}"));
        }
    }
    out
}

/// What is wrong with a manifest for `policies`: one row a `(table, key)` of them, no other
/// row, each with its key's fate and a positive count of blocks.
fn manifest_errors(text: &str, policies: &[&Policy]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut rows: BTreeMap<(&str, &str), &str> = BTreeMap::new();
    for line in text.lines() {
        if line.starts_with('#') || line.starts_with("//!") {
            continue;
        }
        let [table, key, fate, count] = line.split('\t').collect::<Vec<_>>()[..] else {
            errors.push(format!("malformed row {line:?}"));
            continue;
        };
        if !count.parse::<u64>().is_ok_and(|count| count > 0) {
            errors.push(format!(
                "{table} {key}: {count:?} blocks, not a positive count"
            ));
        }
        if rows.insert((table, key), fate).is_some() {
            errors.push(format!("{table} {key}: two rows"));
        }
    }
    for policy in policies {
        for &(key, fate) in policy.keys {
            match rows.remove(&(policy.table, key)) {
                None => errors.push(format!("{} {key}: no row", policy.table)),
                Some(held) if held != coverage::name(fate) => errors.push(format!(
                    "{} {key}: the row says {held}, the policy {}",
                    policy.table,
                    coverage::name(fate)
                )),
                Some(_) => {}
            }
        }
    }
    errors.extend(
        rows.keys()
            .map(|(table, key)| format!("{table} {key}: in no policy")),
    );
    errors
}

#[test]
fn the_manifest_holds_every_policy_key_once_with_its_fate_and_a_block() {
    let path = crate::coverage_path();
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let errors = manifest_errors(&text, &crate::POLICIES);
    assert!(
        errors.is_empty(),
        "{path:?} is not the policies' manifest; run import_items:\n{}",
        errors.join("\n")
    );
}

#[test]
fn a_policy_changed_without_its_manifest_fails_the_gate() {
    use crate::coverage::{Fate, Reason};
    const BEFORE: Policy = Policy {
        table: "item",
        keys: &[
            ("ItemCost", Fate::Read),
            ("Model", Fate::LeftOut(Reason::Presentation)),
        ],
    };
    let manifest = "item\tItemCost\tread\t3\nitem\tModel\tleft_out:presentation\t2\n";
    assert!(manifest_errors(manifest, &[&BEFORE]).is_empty());
    const ADDED: Policy = Policy {
        table: "item",
        keys: &[
            ("ItemCost", Fate::Read),
            ("Model", Fate::LeftOut(Reason::Presentation)),
            ("AutoPickup", Fate::LeftOut(Reason::Presentation)),
        ],
    };
    assert_eq!(
        manifest_errors(manifest, &[&ADDED]),
        ["item AutoPickup: no row"]
    );
    const CHANGED: Policy = Policy {
        table: "item",
        keys: &[
            ("ItemCost", Fate::Read),
            ("Model", Fate::LeftOut(Reason::Unmodelled)),
        ],
    };
    assert_eq!(
        manifest_errors(manifest, &[&CHANGED]),
        ["item Model: the row says left_out:presentation, the policy left_out:unmodelled"]
    );
    let stale = "item\tItemCost\tread\t0\nitem\tItemCost\tread\t3\nitem\tGone\tread\tx\n";
    assert_eq!(
        manifest_errors(stale, &[&BEFORE]),
        [
            "item ItemCost: \"0\" blocks, not a positive count",
            "item ItemCost: two rows",
            "item Gone: \"x\" blocks, not a positive count",
            "item Model: no row",
            "item Gone: in no policy",
        ]
    );
}

/// How the baseline test treats `unwired.txt`, by `UNWIRED_BASELINE`: unset, it checks the
/// file; `write` drops what a rule now reads and refuses to add any value; `rebaseline` writes
/// whatever the scan finds, for a scanner change reviewed on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BaselineMode {
    Check,
    Write,
    Rebaseline,
}

impl BaselineMode {
    fn from_env() -> Self {
        match std::env::var("UNWIRED_BASELINE").as_deref() {
            Ok("write") => BaselineMode::Write,
            Ok("rebaseline") => BaselineMode::Rebaseline,
            _ => BaselineMode::Check,
        }
    }
}

/// The baseline `mode` leaves for `unwired` over `baseline`, or why it refuses: a check refuses
/// any difference, a write any value the baseline does not hold yet.
fn next_baseline(
    mode: BaselineMode,
    unwired: &BTreeSet<String>,
    baseline: &BTreeSet<String>,
) -> Result<BTreeSet<String>, String> {
    let new: Vec<&String> = unwired.difference(baseline).collect();
    let stale: Vec<&String> = baseline.difference(unwired).collect();
    if mode != BaselineMode::Rebaseline && !new.is_empty() {
        return Err(format!(
            "values no rule reads, outside the baseline: read them, or leave the key out of the \
             importer's policy (a scanner change rebaselines with UNWIRED_BASELINE=rebaseline):\n\
             {new:?}"
        ));
    }
    if mode == BaselineMode::Check && !stale.is_empty() {
        return Err(format!(
            "values of the baseline a rule now reads: drop them from {:?} \
             (UNWIRED_BASELINE=write):\n{stale:?}",
            baseline_path()
        ));
    }
    Ok(unwired.clone())
}

/// `ability_value` entries that were `left_out:unmodelled` in `origin/main`'s `coverage.tsv`
/// (never read by `origin/main`, so promoting them from `unmodelled` into typed rows enters
/// `unwired.txt` cleanly without tripping the `within_base` regression guard).
fn promoted_from_base_unmodelled() -> BTreeSet<String> {
    let Ok(shown) = std::process::Command::new("git")
        .arg("-C")
        .arg(repo())
        .args(["show", "origin/main:tools/import_items/coverage.tsv"])
        .output()
    else {
        return BTreeSet::new();
    };
    if !shown.status.success() {
        return BTreeSet::new();
    }
    let Ok(text) = String::from_utf8(shown.stdout) else {
        return BTreeSet::new();
    };
    parse_base_unmodelled(&text)
}

fn parse_base_unmodelled(coverage_tsv: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in coverage_tsv.lines() {
        if line.starts_with('#') || line.starts_with("//!") {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if let ["ability_value", key, "left_out:unmodelled", _] = parts[..]
            && let Some((ability, val)) = key.split_once('.')
        {
            out.insert(format!(
                "{}.{}",
                crate::emit_rows::const_name(ability),
                crate::emit_rows::field_name(val)
            ));
        }
    }
    out
}

/// The baseline the reviewed base holds: the file `DOTAOSS_UNWIRED_BASE_FILE` names when it is
/// given (`file`), else `origin/main`'s `unwired.txt` union any `ability_value` keys that were
/// `left_out:unmodelled` in `origin/main`'s `coverage.tsv` (and therefore never read by the base);
/// `None` when the base has none.
fn reviewed_base(file: Option<PathBuf>) -> Option<BTreeSet<String>> {
    let (text, include_promoted) = match file {
        Some(path) => (
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}")),
            false,
        ),
        None => {
            let shown = std::process::Command::new("git")
                .arg("-C")
                .arg(repo())
                .args(["show", "origin/main:tools/import_items/unwired.txt"])
                .output()
                .ok()?;
            if !shown.status.success() {
                return None;
            }
            (String::from_utf8(shown.stdout).ok()?, true)
        }
    };
    let mut base = parse_baseline(&text);
    if include_promoted {
        base.extend(promoted_from_base_unmodelled());
    }
    Some(base)
}

/// Whether `unwired` stays within the reviewed base's baseline: no value the base reads may
/// become unwired, whatever `unwired.txt` now says, unless a reviewed scanner change allows it.
fn within_base(
    unwired: &BTreeSet<String>,
    base: Option<&BTreeSet<String>>,
    allowed: bool,
) -> Result<(), String> {
    let Some(base) = base else {
        return Ok(());
    };
    let new: Vec<&String> = unwired.difference(base).collect();
    if new.is_empty() || allowed {
        return Ok(());
    }
    Err(format!(
        "values the reviewed base reads are unwired: read them again (a scanner change reviewed \
         on its own sets UNWIRED_ALLOW_REBASELINE=1):\n{new:?}"
    ))
}

/// How many values the reviewed bootstrap baseline holds, and the SHA-256 of
/// [`baseline_digest`] over them: what `unwired.txt` must be while the reviewed base has no
/// baseline of its own (until this gate first lands), so a hand edit of it fails as a
/// rewrite would. Once the base holds a baseline, [`within_base`] and the shrink-only writer
/// govern it instead.
const BOOTSTRAP_ENTRIES: usize = 1283;
const BOOTSTRAP_SHA256: &str = "c78b9b2c65226e612275d13524664cf6c626cbb9a8f053491fcf2b81663f0a21";

/// The SHA-256 of `entries` as the bootstrap pin hashes them: sorted, one a line.
fn baseline_digest(entries: &BTreeSet<String>) -> String {
    let text: String = entries.iter().map(|entry| format!("{entry}\n")).collect();
    sha256(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn sha256(message: &[u8]) -> [u8; 32] {
    Sha256::digest(message).into()
}

/// Whether `baseline` is the reviewed bootstrap baseline while the reviewed base has none
/// (`base`): any other, a hand edit adding a value say, fails unless approved
/// (`UNWIRED_BASELINE_APPROVE_ADDITIONS=1`) or a reviewed base holds it to itself.
fn bootstrap_holds(
    baseline: &BTreeSet<String>,
    base: Option<&BTreeSet<String>>,
    approved: bool,
) -> Result<(), String> {
    let digest = baseline_digest(baseline);
    if base.is_some()
        || approved
        || (baseline.len() == BOOTSTRAP_ENTRIES && digest == BOOTSTRAP_SHA256)
    {
        return Ok(());
    }
    Err(format!(
        "{:?} is not the reviewed bootstrap baseline ({BOOTSTRAP_ENTRIES} values, SHA-256 \
         {BOOTSTRAP_SHA256}) and no reviewed base names one: name it with \
         DOTAOSS_UNWIRED_BASE_FILE, or approve the change with UNWIRED_BASELINE_APPROVE_ADDITIONS=1 \
         and pin the new baseline ({} values, SHA-256 {digest}) for review",
        baseline_path(),
        baseline.len()
    ))
}

/// Whether a rebaseline may add `additions` to the baseline: only against a reviewed base
/// (which [`within_base`] holds it to) or when the additions are approved outright
/// (`UNWIRED_BASELINE_APPROVE_ADDITIONS=1`). With neither, as on a base that predates the
/// baseline, it fails closed.
fn additions_approved(
    additions: &BTreeSet<String>,
    base: Option<&BTreeSet<String>>,
    approved: bool,
) -> Result<(), String> {
    if additions.is_empty() || base.is_some() || approved {
        return Ok(());
    }
    let additions: Vec<&String> = additions.iter().collect();
    Err(format!(
        "a rebaseline would add values with no reviewed base to hold them to: name the reviewed \
         baseline with DOTAOSS_UNWIRED_BASE_FILE, or approve the additions with \
         UNWIRED_BASELINE_APPROVE_ADDITIONS=1:\n{additions:?}"
    ))
}

/// What the reviewed base and the approvals of a run of the gate say: the base's baseline, if
/// one is reviewed, whether a scanner change may unwire what it reads
/// (`UNWIRED_ALLOW_REBASELINE=1`), and whether additions are approved
/// (`UNWIRED_BASELINE_APPROVE_ADDITIONS=1`).
struct Review {
    base: Option<BTreeSet<String>>,
    allowed: bool,
    approved: bool,
}

impl Review {
    fn from_env() -> Self {
        Review {
            base: reviewed_base(std::env::var_os("DOTAOSS_UNWIRED_BASE_FILE").map(PathBuf::from)),
            allowed: std::env::var("UNWIRED_ALLOW_REBASELINE").as_deref() == Ok("1"),
            approved: std::env::var("UNWIRED_BASELINE_APPROVE_ADDITIONS").as_deref() == Ok("1"),
        }
    }

    /// Whether `baseline` may stand beside `unwired` as the base and approvals say.
    fn admits(
        &self,
        unwired: &BTreeSet<String>,
        baseline: &BTreeSet<String>,
    ) -> Result<(), String> {
        within_base(unwired, self.base.as_ref(), self.allowed)?;
        bootstrap_holds(baseline, self.base.as_ref(), self.approved)
    }
}

/// The gate over `unwired` and the `baseline` on file: an error, or the baseline `mode` writes
/// (`None` for a check). The baseline it would write must pass the check that follows it, so a
/// refused one is never written: a write during the frozen bootstrap fails, file untouched.
fn gate(
    mode: BaselineMode,
    unwired: &BTreeSet<String>,
    baseline: &BTreeSet<String>,
    review: &Review,
) -> Result<Option<BTreeSet<String>>, String> {
    review.admits(unwired, baseline)?;
    let additions: BTreeSet<String> = unwired.difference(baseline).cloned().collect();
    additions_approved(&additions, review.base.as_ref(), review.approved)?;
    let next = next_baseline(mode, unwired, baseline)?;
    if mode == BaselineMode::Check {
        return Ok(None);
    }
    review.admits(unwired, &next)?;
    next_baseline(BaselineMode::Check, unwired, &next)?;
    Ok(Some(next))
}

#[test]
fn retired_and_presentation_tables_are_disjoint_and_unique() {
    let mut retired = BTreeSet::new();
    for &entry in RETIRED_VALUES {
        assert!(
            retired.insert(entry),
            "duplicate RETIRED_VALUES entry: {entry}"
        );
    }
    let mut presentation = BTreeSet::new();
    for &entry in PRESENTATION_VALUES {
        assert!(
            presentation.insert(entry),
            "duplicate PRESENTATION_VALUES entry: {entry}"
        );
        assert!(
            !retired.contains(entry),
            "entry listed in both RETIRED_VALUES and PRESENTATION_VALUES: {entry}"
        );
    }
}

#[test]
fn no_value_is_unwired_beyond_the_baseline_and_the_baseline_only_shrinks() {
    let unwired = unwired_with(&BTreeMap::new());
    match gate(
        BaselineMode::from_env(),
        &unwired,
        &baseline(),
        &Review::from_env(),
    ) {
        Ok(Some(next)) => {
            std::fs::write(baseline_path(), baseline_text(&next)).expect("the baseline");
        }
        Ok(None) => {}
        Err(why) => panic!("{why}"),
    }
}

#[test]
fn a_write_during_the_frozen_bootstrap_fails_and_one_over_a_reviewed_base_passes_its_check() {
    let file = "crates/dotaoss_world/src/game/systems/bane.rs";
    let read = "let tick_dmg = self.lv_int(caster, &BANE_ENFEEBLE_V.enfeeble_tick_damage, lvl);";
    let turn = "let tick_dmg = self.lv_int(caster, &BANE_ENFEEBLE_V.enfeeble_tick_damage, lvl);\n        \
                let _turn = self.lv_int(caster, &BANE_NIGHTMARE_V.turn_rate, lvl);";
    let unwired = unwired_with(&mutated(file, read, turn));
    let value = "BANE_NIGHTMARE_V.turn_rate";
    let on_file = baseline();
    assert!(on_file.contains(value) && !unwired.contains(value));
    let frozen = Review {
        base: None,
        allowed: false,
        approved: false,
    };
    let refused = gate(BaselineMode::Write, &unwired, &on_file, &frozen).expect_err("frozen");
    assert!(
        refused.contains("is not the reviewed bootstrap baseline"),
        "{refused}"
    );
    assert_eq!(
        baseline(),
        on_file,
        "a refused write leaves the file as it was"
    );
    let reviewed = Review {
        base: reviewed_base(Some(baseline_path())),
        allowed: false,
        approved: false,
    };
    let next = gate(BaselineMode::Write, &unwired, &on_file, &reviewed)
        .expect("a shrink over a reviewed base")
        .expect("a write writes");
    assert_eq!(next.len(), on_file.len() - 1);
    assert_eq!(
        gate(BaselineMode::Check, &unwired, &next, &reviewed),
        Ok(None)
    );
}

#[test]
fn every_dynamic_reader_stands_as_audited() {
    let rows = rows();
    let (readers, _) = scan_sources(&BTreeMap::new(), &rows);
    for reader in &DYNAMIC {
        let now = hashes_now(&readers, reader.file, reader.function);
        assert!(
            pin_stands(&reader_pin(reader), &readers),
            "`{}` of {} changed (its body hashes {now:x?}, pinned {:x}): audit which rows its \
             `{}` read reaches, then pin the new hash in DYNAMIC",
            reader.function,
            reader.file,
            reader.body,
            reader.key
        );
        for pin in reader.helpers {
            let now = hashes_now(&readers, pin.file, pin.function);
            assert!(
                pin_stands(pin, &readers),
                "`{}` of {}, which the `{}` read of `{}` rests on, changed (its body hashes \
                 {now:x?}, pinned {:x}): audit which rows that read reaches, then pin the new \
                 hash",
                pin.function,
                pin.file,
                reader.key,
                reader.function,
                pin.body
            );
        }
        assert!(
            reader_stands(reader, &readers),
            "the `{}` read of `{}` in {} no longer stands as written: audit it",
            reader.key,
            reader.function,
            reader.file
        );
    }
}

/// A reader's own function as a [`Pin`].
fn reader_pin(reader: &Dynamic) -> Pin {
    Pin {
        file: reader.file,
        function: reader.function,
        body: reader.body,
    }
}

/// `path` under the repository with `from` replaced by `to`, once: what a mutation reads.
fn mutated(path: &str, from: &str, to: &str) -> BTreeMap<PathBuf, String> {
    let path = repo().join(path);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    assert_eq!(
        text.matches(from).count(),
        1,
        "{path:?} holds {from:?} once"
    );
    let text = text.replace(from, to);
    BTreeMap::from([(path, text)])
}

const DRAGON_KNIGHT: &str = "crates/dotaoss_world/src/game/systems/dragon_knight.rs";
const FORM_DURATION_READ: &str = "self.lv_ticks(dk, &d.duration, eff_lvl)";
const FORM_DURATION: &str = "DRAGON_KNIGHT_ELDER_DRAGON_FORM_V.duration";

#[test]
fn deleting_the_one_read_of_elder_dragon_forms_duration_unwires_it() {
    let value = FORM_DURATION.to_owned();
    assert!(!unwired_with(&BTreeMap::new()).contains(&value));
    assert!(unwired_with(&mutated(DRAGON_KNIGHT, FORM_DURATION_READ, "1800")).contains(&value));
    // A const reading the value that only an import names is no read either.
    let mut imported_only = mutated(DRAGON_KNIGHT, FORM_DURATION_READ, "1800");
    for text in imported_only.values_mut() {
        text.push_str(
            "\nmod kept {\n    pub const ELDER_DRAGON_FORM_DURATION: &dotaoss_core::Lv =\n        \
             &DRAGON_KNIGHT_ELDER_DRAGON_FORM_V.duration;\n}\nuse kept::ELDER_DRAGON_FORM_DURATION;\n",
        );
    }
    assert!(unwired_with(&imported_only).contains(&value));
}

#[test]
fn a_match_arm_reading_another_ability_unwires_elder_dragon_forms_duration() {
    let breathe_fire = "match Some(&DRAGON_KNIGHT_BREATHE_FIRE_V) {\n            \
                        Some(d) => self.lv_ticks(dk, &d.duration, eff_lvl),\n            \
                        None => 1800,\n        }";
    let mutation = mutated(DRAGON_KNIGHT, FORM_DURATION_READ, breathe_fire);
    assert!(unwired_with(&mutation).contains(FORM_DURATION));
}

#[test]
fn a_same_named_const_of_another_inline_module_lends_no_read() {
    let mut mutation = mutated(
        DRAGON_KNIGHT,
        FORM_DURATION_READ,
        "audit_live::FORM_DURATION",
    );
    for text in mutation.values_mut() {
        text.push_str(
            "\nmod audit_live {\n    pub const FORM_DURATION: u32 = 1800;\n}\n\
             mod audit_dead {\n    pub const FORM_DURATION: &dotaoss_core::Lv =\n        \
             &super::DRAGON_KNIGHT_ELDER_DRAGON_FORM_V.duration;\n}\n",
        );
    }
    assert!(unwired_with(&mutation).contains(FORM_DURATION));
}

const APPLIED: &str = "crates/dotaoss_world/src/game/systems/applied.rs";
const NOVA_COOLDOWN: &str = "CRYSTAL_MAIDEN_CRYSTAL_NOVA_V.ability_cooldown";

#[test]
fn a_dynamic_reader_narrowed_to_one_ability_reaches_no_other() {
    let call = "imported(id, \"AbilityCooldown\")";
    let narrowed = "imported(AbilityId::BERSERKERS_CALL, \"AbilityCooldown\")\
                    .filter(|_| id == AbilityId::BERSERKERS_CALL)";
    assert!(!unwired_with(&BTreeMap::new()).contains(NOVA_COOLDOWN));
    assert!(unwired_with(&mutated(APPLIED, call, narrowed)).contains(NOVA_COOLDOWN));
}

#[test]
fn a_dynamic_readers_selector_shadowed_by_a_constant_reaches_no_other() {
    let read = "let mut base = match imported(id, \"AbilityCooldown\") {";
    let shadowed = "let id = AbilityId::STORM_BOLT;\n        \
                    let mut base = match imported(id, \"AbilityCooldown\") {";
    assert!(unwired_with(&mutated(APPLIED, read, shadowed)).contains(NOVA_COOLDOWN));
}

#[test]
fn a_dynamic_reader_returning_early_for_other_abilities_reaches_no_other() {
    let signature =
        "pub fn ability_cooldown(&self, entity: Entity, id: AbilityId, level: u8) -> u32 {";
    let guarded = "pub fn ability_cooldown(&self, entity: Entity, id: AbilityId, level: u8) -> u32 {\n        \
                   if id != AbilityId::STORM_BOLT {\n            return 0;\n        }";
    assert!(unwired_with(&mutated(APPLIED, signature, guarded)).contains(NOVA_COOLDOWN));
}

#[test]
fn writing_the_baseline_refuses_a_read_deleted_meanwhile() {
    let file = "crates/dotaoss_world/src/game/systems/bane.rs";
    let read = "self.lv_int(caster, &BANE_BRAIN_SAP_V.brain_sap_damage, lvl)";
    let unwired = unwired_with(&mutated(file, read, "90"));
    let refused = next_baseline(BaselineMode::Write, &unwired, &baseline())
        .expect_err("a write that adds a value");
    assert!(
        refused.contains("BANE_BRAIN_SAP_V.brain_sap_damage"),
        "{refused}"
    );
    assert!(next_baseline(BaselineMode::Rebaseline, &unwired, &baseline()).is_ok());
}

#[test]
fn a_rebaselined_deletion_still_fails_against_the_reviewed_base() {
    let file = "crates/dotaoss_world/src/game/systems/bane.rs";
    let read = "self.lv_int(caster, &BANE_ENFEEBLE_V.enfeeble_tick_damage, lvl)";
    let unwired = unwired_with(&mutated(file, read, "0"));
    let rebaselined = next_baseline(BaselineMode::Rebaseline, &unwired, &baseline())
        .expect("a rebaseline takes any scan");
    assert!(rebaselined.contains("BANE_ENFEEBLE_V.enfeeble_tick_damage"));
    // The committed baseline stands for the reviewed base, as `DOTAOSS_UNWIRED_BASE_FILE` names it.
    let base = reviewed_base(Some(baseline_path()));
    let refused = within_base(&rebaselined, base.as_ref(), false).expect_err("a new exception");
    assert!(
        refused.contains("BANE_ENFEEBLE_V.enfeeble_tick_damage"),
        "{refused}"
    );
    assert!(within_base(&rebaselined, base.as_ref(), true).is_ok());
    assert!(within_base(&rebaselined, None, false).is_ok());
}

#[test]
fn a_write_drops_what_a_rule_now_reads_and_a_check_refuses_it() {
    let baseline = BTreeSet::from(["A_V.speed".to_owned(), "B_V.speed".to_owned()]);
    let unwired = BTreeSet::from(["B_V.speed".to_owned()]);
    assert_eq!(
        next_baseline(BaselineMode::Write, &unwired, &baseline),
        Ok(unwired.clone())
    );
    assert!(next_baseline(BaselineMode::Check, &unwired, &baseline).is_err());
}

/// Two rows `A` and `B` with the same field `speed`, so a read credited to the wrong receiver
/// still passes the field check.
fn mock_rows() -> BTreeMap<String, Row> {
    let row = |name: &str| Row {
        name: name.to_owned(),
        values: vec![("speed".to_owned(), "speed".to_owned())],
        ..Row::default()
    };
    BTreeMap::from([("A".to_owned(), row("A")), ("B".to_owned(), row("B"))])
}

/// The scans of `files`, `(path, source)` each, over [`mock_rows`], with their modules.
fn scan_files(files: &[(&str, &str)]) -> (Modules, Vec<FileScan>) {
    let rows = mock_rows();
    let tokenized: Vec<Vec<Token>> = files.iter().map(|(_, text)| tokens(text)).collect();
    let mut modules = Modules::new();
    for ((path, _), tokens) in files.iter().zip(&tokenized) {
        index_file(tokens, Some(Path::new(path)), &rows, &mut modules);
    }
    let scans = files
        .iter()
        .zip(&tokenized)
        .map(|((path, _), tokens)| {
            Scanner::new(tokens, &rows, &modules, Some(Path::new(path))).run()
        })
        .collect();
    (modules, scans)
}

/// The `(row, field)` reads a scan of `source` as a file of its own finds over [`mock_rows`].
fn reads_of(source: &str) -> BTreeSet<(String, String)> {
    let (_, scans) = scan_files(&[("crates/test/src/lib.rs", source)]);
    scans
        .into_iter()
        .flat_map(|scan| scan.reads)
        .map(|(row, field, _)| (row, field))
        .collect()
}

fn read(row: &str) -> BTreeSet<(String, String)> {
    BTreeSet::from([(row.to_owned(), "speed".to_owned())])
}

#[test]
fn a_binding_reused_in_another_function_lends_no_read_to_its_row() {
    let reused = "fn first() { let data = &A_V; } fn second() { lv(&data.speed); }";
    assert_eq!(reads_of(reused), BTreeSet::new());
    let parameter = "fn first(data: &Other) { let data2 = &A_V; lv(&data.speed); }";
    assert_eq!(reads_of(parameter), BTreeSet::new());
    let inner = "fn f() { let data = &A_V; { let data = other(); lv(&data.speed); } }";
    assert_eq!(reads_of(inner), BTreeSet::new());
    let restored = "fn f() { let data = &A_V; { let data = &B_V; } lv(&data.speed); }";
    assert_eq!(reads_of(restored), read("A"));
}

#[test]
fn an_if_let_binds_its_pattern_inside_its_block_only() {
    let inside = "fn f() { let data = &A_V; if let Some(data) = Some(&B_V) { lv(&data.speed); } }";
    assert_eq!(reads_of(inside), read("B"));
    let after =
        "fn f() { let data = &A_V; if let Some(data) = Some(&B_V) { x(); } lv(&data.speed); }";
    assert_eq!(reads_of(after), read("A"));
}

#[test]
fn a_match_arm_shadows_the_names_its_pattern_binds_until_it_ends() {
    let arm = "fn f() { let d = &A_V; match Some(&B_V) { Some(d) => lv(&d.speed), None => 0 } }";
    assert_eq!(reads_of(arm), BTreeSet::new());
    let block = "fn f() { let d = &A_V; match x { Some(d) => { lv(&d.speed) } None => 0 } }";
    assert_eq!(reads_of(block), BTreeSet::new());
    let after = "fn f() { let d = &A_V; match x { Some(d) => g(d, 1), None => 0 }; lv(&d.speed); }";
    assert_eq!(reads_of(after), read("A"));
}

#[test]
fn a_closure_parameter_shadows_the_name_it_binds_until_it_ends() {
    let closure = "fn f() { let d = &A_V; xs.map(|d| lv(&d.speed)); lv(&d.speed); }";
    assert_eq!(reads_of(closure), read("A"));
    let only = "fn f() { let d = &A_V; xs.map(|d| lv(&d.speed)); }";
    assert_eq!(reads_of(only), BTreeSet::new());
}

#[test]
fn a_lets_initializer_sees_the_binding_before_it() {
    assert_eq!(
        reads_of("fn f() { let data = &A_V; let data = data.speed; }"),
        read("A")
    );
}

#[test]
fn a_typed_let_binds_its_value() {
    let source = "fn f() { let data: &'static Values = &B_V; lv(&data.speed); }";
    assert_eq!(reads_of(source), read("B"));
}

#[test]
fn a_renamed_import_in_a_block_stays_in_that_block() {
    let source = "fn f() { use x::A_V as VALUES; lv(&VALUES.speed); }\n\
                  fn g() { use y::B_V as VALUES; }";
    assert_eq!(reads_of(source), read("A"));
    let top = "use x::B_V as VALUES;\nfn f() { lv(&VALUES.speed); }";
    assert_eq!(reads_of(top), read("B"));
}

#[test]
fn a_source_reads_as_its_names_strings_and_marks_alone() {
    let source = "/// A doc.\n#[doc(hidden)] fn f<'a>(x: &'a u8) { //! Inner.\n g('\\'', b'x', b\"y\", \
                  r#\"z\"#, \"\\\"q\", 1.5e-3, 0x1F_u8, r#type); /* a /* b */ c */ }";
    let read: Vec<String> = tokens(source)
        .into_iter()
        .map(|token| match token {
            Token::Ident(name) => name,
            Token::Str(text) => format!("\"{text}\""),
            Token::Punct(mark) => mark.to_string(),
        })
        .collect();
    let expected = r##"# [ doc ( hidden ) ] fn f < > ( x : & u8 ) { g ( , b , b "y" , "z" , "\"q" ,
        1 . 5e - 3 , 0x1F_u8 , r#type ) ; }"##;
    assert_eq!(read, expected.split_whitespace().collect::<Vec<_>>());
}

#[test]
fn a_nested_block_comment_hides_what_it_holds() {
    assert_eq!(
        reads_of("/* outer /* inner */ let _ = A_V.speed; */ fn f() {}"),
        BTreeSet::new()
    );
}

#[test]
fn a_test_only_field_does_not_hide_the_next_impl() {
    let source = "struct State { #[cfg(test)] pub(crate) fixture: Vec<(u8, u8)>, live: u8 } \
                  impl State { fn tick(&self) { lv(&B_V.speed); } }";
    assert_eq!(reads_of(source), read("B"));
}

#[test]
fn a_test_only_field_type_wires_no_value() {
    let source = "struct State { #[cfg(test)] fixture: [(); { A_V.speed }] }";
    assert!(reads_of(source).is_empty());
}

#[test]
fn the_scanner_reads_fields_rows_and_aliases_but_not_comments_or_tests() {
    let source = r#"
        // A_V.speed and "commented"
        use x::B_V as SPEEDING_V;
        const A_DATA: &AbilityData = &A;
        fn live() {
            let x = SPEEDING_V
                .speed;
            let y = A_DATA.value("speed");
            let c = '"';
            let s = r"raw";
        }
        #[cfg(test)]
        mod tests { fn t() { C_V.speed; } }
    "#;
    assert_eq!(
        reads_of(source),
        [read("A"), read("B")]
            .into_iter()
            .flatten()
            .collect::<BTreeSet<_>>()
    );
    let tokens = tokens(source);
    assert!(tokens.contains(&Token::Str("raw".to_owned())));
    assert!(!tokens.contains(&Token::Str("commented".to_owned())));
}

#[test]
fn an_alias_resolves_by_the_path_or_the_import_naming_it() {
    let (_, scans) = scan_files(&[
        (
            "crates/dotaoss_core/src/heroes/first/mod.rs",
            "pub const D_DATA: &AbilityData = &A;",
        ),
        (
            "crates/dotaoss_core/src/heroes/second/mod.rs",
            "pub const D_DATA: &AbilityData = &B;",
        ),
        (
            "crates/dotaoss_server/src/game/systems/user.rs",
            "use dotaoss_core::heroes::second::D_DATA;\n\
             fn f() { D_DATA.value(\"speed\"); dotaoss_core::heroes::first::D_DATA.value(\"speed\"); }",
        ),
    ]);
    let reads: BTreeSet<(String, String)> = scans[2]
        .reads
        .iter()
        .map(|(row, field, _)| (row.clone(), field.clone()))
        .collect();
    assert_eq!(
        reads,
        [read("A"), read("B")].into_iter().flatten().collect()
    );
}

/// Whether the const `SPEED` of `dotaoss_core::rules`, first of `files`, is live.
fn speed_is_live(files: &[(&str, &str)]) -> bool {
    let (modules, scans) = scan_files(files);
    let item = (
        vec!["dotaoss_core".to_owned(), "rules".to_owned()],
        "SPEED".to_owned(),
    );
    live_items(&modules, &scans).contains(&item)
}

#[test]
fn a_read_in_an_item_live_code_never_reaches_wires_nothing() {
    let defined = (
        "crates/dotaoss_core/src/rules.rs",
        "pub const SPEED: &AbilityValue = A.value(\"speed\");",
    );
    let server = "crates/dotaoss_server/src/x.rs";
    assert!(!speed_is_live(&[defined]));
    assert!(!speed_is_live(&[
        defined,
        (server, "use dotaoss_core::rules::SPEED;")
    ]));
    assert!(speed_is_live(&[
        defined,
        (server, "fn f() { g(dotaoss_core::rules::SPEED); }")
    ]));
    let module = "use dotaoss_core::rules;\nfn f() { g(rules::SPEED); }";
    assert!(speed_is_live(&[defined, (server, module)]));
    let imported = "use dotaoss_core::rules::SPEED;\nfn f() { g(SPEED); }";
    assert!(speed_is_live(&[defined, (server, imported)]));
    assert!(!speed_is_live(&[defined, (server, "fn f() { g(SPEED); }")]));
    assert!(!speed_is_live(&[
        defined,
        (server, "fn f() { g(nowhere::SPEED); }")
    ]));
}

#[test]
fn an_inline_module_keeps_its_items_apart_from_a_same_named_one() {
    let source = "mod live { pub const SPEED: u32 = 1; }\n\
                  mod dead { pub const SPEED: &Lv = &A_V.speed; }\n\
                  fn f() { g(live::SPEED); }";
    let (modules, scans) = scan_files(&[("crates/test/src/lib.rs", source)]);
    let live = live_items(&modules, &scans);
    let module = |inner: &str| vec!["test".to_owned(), inner.to_owned()];
    assert!(live.contains(&(module("live"), "SPEED".to_owned())));
    assert!(!live.contains(&(module("dead"), "SPEED".to_owned())));
}

#[test]
fn a_dynamic_call_records_its_shape_and_whether_a_parameter_selects_its_row() {
    let calls = |source: &str| {
        let (_, mut scans) = scan_files(&[("crates/test/src/lib.rs", source)]);
        scans.remove(0).calls
    };
    let call = |shape: &str, by_parameter| Call {
        function: "cooldown".to_owned(),
        shape: shape.to_owned(),
        by_parameter,
    };
    let dynamic = "fn cooldown(id: AbilityId) { match imported(id, \"AbilityCooldown\") {} }";
    assert_eq!(
        calls(dynamic),
        BTreeSet::from([call("imported(id,\"AbilityCooldown\"){", true)])
    );
    let fixed = "fn cooldown(id: AbilityId) { match imported(Ab::AXE, \"AbilityCooldown\") {} }";
    assert_eq!(
        calls(fixed),
        BTreeSet::from([call("imported(Ab::AXE,\"AbilityCooldown\"){", false)])
    );
}

#[test]
fn a_function_body_hashes_alike_whatever_its_spacing_and_comments() {
    let (_, one) = scan_files(&[("crates/test/src/lib.rs", "fn f(id: u8) { g(id) }")]);
    let (_, two) = scan_files(&[(
        "crates/test/src/lib.rs",
        "fn f(id: u8) {\n    // why\n    g( id )\n}",
    )]);
    let (_, three) = scan_files(&[(
        "crates/test/src/lib.rs",
        "fn f(id: u8) { let id = 1; g(id) }",
    )]);
    assert_eq!(one[0].bodies, two[0].bodies);
    assert_ne!(one[0].bodies, three[0].bodies);
}

#[test]
fn a_match_guard_reading_another_ability_unwires_elder_dragon_forms_duration() {
    let guarded = "match Some(&DRAGON_KNIGHT_BREATHE_FIRE_V) {\n            \
                   Some(d) if self.lv_ticks(dk, &d.duration, eff_lvl) > 0 => 1800,\n            \
                   _ => 1800,\n        }";
    let mutation = mutated(DRAGON_KNIGHT, FORM_DURATION_READ, guarded);
    assert!(unwired_with(&mutation).contains(FORM_DURATION));
}

#[test]
fn a_match_guard_sees_the_arms_pattern_not_the_outer_name() {
    let guard =
        "fn f() { let d = &A_V; match Some(&B_V) { Some(d) if lv(&d.speed) > 0 => 1, _ => 0 } }";
    assert_eq!(reads_of(guard), BTreeSet::new());
}

#[test]
fn a_let_chain_sees_its_pattern_from_the_next_operand_on() {
    let chain =
        "fn f() { let data = &A_V; if let Some(data) = Some(&B_V) && check(&data.speed) {} }";
    assert_eq!(reads_of(chain), read("B"));
    let value = "fn f() { let data = &A_V; if let Some(x) = Some(data.speed) && y {} }";
    assert_eq!(reads_of(value), read("A"));
    let after =
        "fn f() { let data = &A_V; if let Some(data) = Some(&B_V) && c {} lv(&data.speed); }";
    assert_eq!(reads_of(after), read("A"));
}

#[test]
fn a_const_of_one_function_is_never_another_functions() {
    let source = "fn used() { const SPEED: u32 = 1; g(SPEED); }\n\
                  fn unused() { const SPEED: &Lv = &A_V.speed; }";
    let (modules, scans) = scan_files(&[("crates/test/src/lib.rs", source)]);
    let live = live_items(&modules, &scans);
    let owners: Vec<&Option<Item>> = scans[0].reads.iter().map(|(_, _, owner)| owner).collect();
    assert_eq!(owners.len(), 1);
    let owner = owners[0]
        .as_ref()
        .expect("the read stands in the const's initializer");
    assert!(!live.contains(owner), "{owner:?} of {live:?}");
    assert!(live.iter().any(|(_, name)| name == "SPEED"));
}

#[test]
fn a_name_two_globs_bring_in_as_distinct_items_means_none() {
    let one = (
        "crates/dotaoss_core/src/one.rs",
        "pub const D_DATA: &AbilityData = &A;",
    );
    let two = (
        "crates/dotaoss_core/src/two.rs",
        "pub const D_DATA: &AbilityData = &B;",
    );
    let reads = |user: &str| {
        let (_, scans) = scan_files(&[one, two, ("crates/dotaoss_server/src/user.rs", user)]);
        scans[2]
            .reads
            .iter()
            .map(|(row, field, _)| (row.clone(), field.clone()))
            .collect::<BTreeSet<_>>()
    };
    let both =
        "use dotaoss_core::one::*;\nuse dotaoss_core::two::*;\nfn f() { D_DATA.value(\"speed\"); }";
    assert_eq!(reads(both), BTreeSet::new());
    let first = "use dotaoss_core::one::*;\nfn f() { D_DATA.value(\"speed\"); }";
    assert_eq!(reads(first), read("A"));
}

#[test]
fn a_dynamic_readers_helper_narrowed_to_one_ability_unwires_the_rest() {
    let lookup = "    ability_data(ability_def(id)?.key)?.find(name)\n";
    let narrowed = "    if id == AbilityId::CRYSTAL_NOVA && name == \"AbilityCooldown\" {\n        \
                    return None;\n    }\n    ability_data(ability_def(id)?.key)?.find(name)\n";
    assert!(unwired_with(&mutated(APPLIED, lookup, narrowed)).contains(NOVA_COOLDOWN));
}

#[test]
fn a_rebaseline_with_no_reviewed_base_refuses_additions_unless_approved() {
    let file = "crates/dotaoss_world/src/game/systems/bane.rs";
    let read = "self.lv_int(caster, &BANE_BRAIN_SAP_V.shard_radius, lvl)";
    let unwired = unwired_with(&mutated(file, read, "0"));
    let rebaselined = next_baseline(BaselineMode::Rebaseline, &unwired, &baseline())
        .expect("a rebaseline takes any scan");
    let additions: BTreeSet<String> = rebaselined.difference(&baseline()).cloned().collect();
    assert!(additions.contains("BANE_BRAIN_SAP_V.shard_radius"));
    let refused = additions_approved(&additions, None, false).expect_err("no base, no approval");
    assert!(
        refused.contains("BANE_BRAIN_SAP_V.shard_radius"),
        "{refused}"
    );
    assert!(additions_approved(&additions, None, true).is_ok());
    assert!(additions_approved(&BTreeSet::new(), None, false).is_ok());
    // A reviewed base takes over: what it reads, the base check refuses to unwire.
    let base = reviewed_base(Some(baseline_path()));
    assert!(additions_approved(&additions, base.as_ref(), false).is_ok());
    assert!(within_base(&rebaselined, base.as_ref(), false).is_err());
}

#[test]
fn a_braced_match_guard_reading_another_ability_unwires_elder_dragon_forms_duration() {
    let guarded = "match Some(&DRAGON_KNIGHT_BREATHE_FIRE_V) {\n            \
                   Some(d) if { self.lv_ticks(dk, &d.duration, eff_lvl) > 0 } => 1800,\n            \
                   _ => 1800,\n        }";
    let mutation = mutated(DRAGON_KNIGHT, FORM_DURATION_READ, guarded);
    assert!(unwired_with(&mutation).contains(FORM_DURATION));
}

#[test]
fn a_braced_match_guard_sees_the_arms_pattern_not_the_outer_name() {
    let guard = "fn f() { let d = &A_V; match Some(&B_V) { Some(d) if { lv(&d.speed) > 0 } => 1, _ => 0 } }";
    assert_eq!(reads_of(guard), BTreeSet::new());
    let body =
        "fn f() { let d = &A_V; match x { Some(y) => if c { lv(&d.speed) } else { 0 }, _ => 0 } }";
    assert_eq!(reads_of(body), read("A"));
}

#[test]
fn two_globs_reexporting_distinct_consts_of_one_module_mean_none() {
    let origin = (
        "crates/dotaoss_core/src/origin.rs",
        "pub const A_DATA: &AbilityData = &A;\npub const B_DATA: &AbilityData = &B;",
    );
    let one = (
        "crates/dotaoss_core/src/one.rs",
        "pub use crate::origin::A_DATA as D_DATA;",
    );
    let two = (
        "crates/dotaoss_core/src/two.rs",
        "pub use crate::origin::B_DATA as D_DATA;",
    );
    let reads = |user: &str| {
        let (_, scans) = scan_files(&[
            origin,
            one,
            two,
            ("crates/dotaoss_server/src/user.rs", user),
        ]);
        scans[3]
            .reads
            .iter()
            .map(|(row, field, _)| (row.clone(), field.clone()))
            .collect::<BTreeSet<_>>()
    };
    let both =
        "use dotaoss_core::one::*;\nuse dotaoss_core::two::*;\nfn f() { D_DATA.value(\"speed\"); }";
    assert_eq!(reads(both), BTreeSet::new());
    let second = "use dotaoss_core::two::*;\nfn f() { D_DATA.value(\"speed\"); }";
    assert_eq!(reads(second), read("B"));
}

#[test]
fn a_hand_edit_of_the_bootstrap_baseline_fails_without_a_reviewed_base() {
    let reviewed = baseline();
    let mut edited = reviewed.clone();
    edited.insert("BANE_BRAIN_SAP_V.shard_secondary_target_heal_pct".to_owned());
    let refused = bootstrap_holds(&edited, None, false).expect_err("an edit no review pinned");
    assert!(
        refused.contains("is not the reviewed bootstrap baseline"),
        "{refused}"
    );
    let mut shrunk = reviewed.clone();
    shrunk.pop_first();
    assert!(bootstrap_holds(&shrunk, None, false).is_err());
    assert!(bootstrap_holds(&edited, None, true).is_ok());
    // A reviewed base takes over, holding the baseline to itself.
    assert!(bootstrap_holds(&edited, Some(&reviewed), false).is_ok());
    assert!(within_base(&edited, Some(&reviewed), false).is_err());
    assert!(within_base(&shrunk, Some(&reviewed), false).is_ok());
}

#[test]
fn sha256_matches_the_standards_examples() {
    let hex = |bytes: [u8; 32]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(
        hex(sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(sha256(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    let long = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
    assert_eq!(
        hex(sha256(long)),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn a_glob_chain_past_the_depth_limit_leaves_a_competing_glob_unproven() {
    let depth = LOOKUP_DEPTH + 1;
    let mut chain: Vec<(String, String)> = (0..depth)
        .map(|at| {
            (
                format!("crates/dotaoss_core/src/m{at}.rs"),
                format!("pub use crate::m{}::*;", at + 1),
            )
        })
        .collect();
    let end = (
        format!("crates/dotaoss_core/src/m{depth}.rs"),
        "pub const D_DATA: &AbilityData = &B;".to_owned(),
    );
    let reads = |files: &[(String, String)], user: &str| {
        let mut all: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        all.push((
            "crates/dotaoss_core/src/one.rs",
            "pub const D_DATA: &AbilityData = &A;",
        ));
        all.push(("crates/dotaoss_server/src/user.rs", user));
        let (_, scans) = scan_files(&all);
        scans[all.len() - 1]
            .reads
            .iter()
            .map(|(row, field, _)| (row.clone(), field.clone()))
            .collect::<BTreeSet<_>>()
    };
    let both =
        "use dotaoss_core::one::*;\nuse dotaoss_core::m0::*;\nfn f() { D_DATA.value(\"speed\"); }";
    chain.push(end.clone());
    assert_eq!(reads(&chain, both), BTreeSet::new());
    let short = vec![
        (
            "crates/dotaoss_core/src/m0.rs".to_owned(),
            "pub use crate::m1::*;".to_owned(),
        ),
        ("crates/dotaoss_core/src/m1.rs".to_owned(), end.1.clone()),
    ];
    assert_eq!(reads(&short, both), BTreeSet::new());
    let direct = "use dotaoss_core::one::*;\nfn f() { D_DATA.value(\"speed\"); }";
    assert_eq!(reads(&chain, direct), read("A"));
}
