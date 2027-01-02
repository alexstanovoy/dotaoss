//! Prevent hero identity dispatch and ratchet down kit references in shared code.
//! Scanner limits include trait-qualified paths such as `<HeroId as Trait>::X`,
//! generic aliases such as `type H<T> = HeroId`, and raw comparisons such as `.0 == 5`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, Group, Ident, Spacing, TokenStream, TokenTree};
use syn::parse::{Parse, ParseStream, Parser};

/// Count associated constants, constructors, aliases, and macro references to kit IDs.
/// Keep separate ceilings so a reduction in one ID type cannot mask a new use of the other.
const CEILINGS: [(&str, usize, usize); 30] = [
    ("config/ability.rs", 656, 0),
    ("project/ability.rs", 91, 1),
    ("project/bar_swap.rs", 9, 1),
    ("project/effect.rs", 0, 0),
    ("project/event.rs", 0, 0),
    ("project/item.rs", 0, 0),
    ("project/missile.rs", 4, 0),
    ("project/mod.rs", 0, 0),
    ("project/motion.rs", 1, 0),
    ("project/player.rs", 0, 0),
    ("project/unit.rs", 2, 0),
    ("project/zone.rs", 0, 0),
    ("systems/actions.rs", 53, 5),
    ("systems/cast.rs", 6, 0),
    ("systems/cast_admission.rs", 19, 0),
    ("systems/cast_resolve.rs", 4, 0),
    ("systems/cast_settle.rs", 4, 0),
    ("systems/hitting.rs", 18, 20),
    ("systems/modifiers/duration.rs", 0, 0),
    ("systems/modifiers/flags.rs", 0, 1),
    ("systems/modifiers/mod.rs", 8, 45),
    ("systems/modifiers/targeting.rs", 0, 0),
    ("systems/spell_zone.rs", 5, 0),
    ("systems/stats/flags.rs", 0, 0),
    ("systems/stats/fold.rs", 0, 36),
    ("systems/stats/mod.rs", 48, 52),
    ("systems/stats/speed.rs", 3, 5),
    ("systems/visibility/sources.rs", 0, 0),
    ("systems/walk.rs", 0, 0),
    ("world.rs", 1, 15),
];

/// Exact shrink-only ceiling on generated `KitCalls` dispatch rows across
/// `crates/dotaoss_sim/src/game/systems/kit_calls/*.rs` so cross-kit hooks cannot silently grow.
const KIT_CALLS_ROW_CEILING: usize = 1514;

/// Exact shrink-only ceiling on direct `== UnitKind::Hero` / `!= UnitKind::Hero` comparisons
/// across `crates/dotaoss_sim/src` and `crates/kits/*/src`.
/// Prefer explicit predicates (`World::is_hero`, `is_real_hero`, `is_hero_or_creep_hero`,
/// or `matches_hero`) instead of raw `UnitKind::Hero` equality checks.
///
/// Scanner limit: only binary `==` / `!=` expressions are counted; `matches!` invocations and
/// `match` arms (for example `matches!(kind, UnitKind::Hero)`) are outside this ceiling.
const DIRECT_UNIT_KIND_HERO_CEILING: usize = 103;

fn crates_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates directory")
        .to_path_buf()
}

fn game_root() -> PathBuf {
    crates_root().join("dotaoss_sim/src/game")
}

fn rust_files(directory: &Path, recursive: bool, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if recursive && kind.is_dir() && entry.file_name() != "tests" {
            rust_files(&path, true, files)?;
        } else if kind.is_file() && path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    Ok(())
}

#[test]
fn runtime_has_no_hero_id_paths() {
    let root = game_root();
    let mut files = Vec::new();
    rust_files(&root, false, &mut files).unwrap();
    for directory in ["systems", "components", "config", "project"] {
        rust_files(&root.join(directory), true, &mut files).unwrap();
    }
    files.sort_unstable();
    let mut hits = Vec::new();
    for file in files {
        let path = file.strip_prefix(&root).unwrap();
        let [hero, ..] = scan_file(&root, path);
        hits.extend(
            hero.into_iter()
                .map(|line| format!("{}:{line}", path.display())),
        );
    }
    let kits_dir = crates_root().join("kits");
    let mut kit_crates: Vec<PathBuf> = fs::read_dir(&kits_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    kit_crates.sort_unstable();
    for kit_crate in kit_crates {
        let kit_name = kit_crate.file_name().unwrap().to_string_lossy();
        let kit_src = kit_crate.join("src");
        let mut kit_files = Vec::new();
        rust_files(&kit_src, true, &mut kit_files).unwrap();
        kit_files.sort_unstable();
        for file in kit_files {
            let rel = file.strip_prefix(&kit_src).unwrap();
            let [hero, ..] = scan_file(&kit_src, rel);
            hits.extend(
                hero.into_iter()
                    .map(|line| format!("kits/{kit_name}/{}:{line}", rel.display())),
            );
        }
    }
    assert!(
        hits.is_empty(),
        "{} runtime HeroId references:\n{}",
        hits.len(),
        hits.join("\n")
    );
}

#[test]
fn kit_calls_dispatch_rows_stay_within_ceiling() {
    let kit_calls_dir = game_root().join("systems/kit_calls");
    let mut files = Vec::new();
    rust_files(&kit_calls_dir, false, &mut files).unwrap();
    files.sort_unstable();
    let mut total_rows = 0usize;
    for file in files {
        if file.file_name().is_some_and(|name| name == "mod.rs") {
            continue;
        }
        let source = fs::read_to_string(&file).unwrap();
        let parsed =
            syn::parse_file(&source).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        for item in parsed.items {
            if let syn::Item::Struct(item_struct) = item
                && item_struct.ident == "Calls"
            {
                total_rows += item_struct.fields.len();
            }
        }
    }
    check_ceiling(
        "systems/kit_calls/*",
        "KitCalls row",
        KIT_CALLS_ROW_CEILING,
        total_rows,
    );
}

#[test]
fn generic_files_stay_within_their_kit_id_ceilings() {
    let root = game_root();
    for (path, ability, effect) in CEILINGS {
        let [_, actual_ability, actual_effect] = scan_file(&root, Path::new(path));
        check_ceiling(path, "AbilityId", ability, actual_ability.len());
        check_ceiling(path, "EffectId", effect, actual_effect.len());
    }
}

#[test]
fn direct_unit_kind_hero_comparisons_stay_within_ceiling() {
    let mut files = Vec::new();
    rust_files(&crates_root().join("dotaoss_sim/src"), true, &mut files).unwrap();
    let kits_dir = crates_root().join("kits");
    let mut kit_crates: Vec<PathBuf> = fs::read_dir(&kits_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    kit_crates.sort_unstable();
    for kit_crate in kit_crates {
        rust_files(&kit_crate.join("src"), true, &mut files).unwrap();
    }
    files.sort_unstable();
    let mut total = 0usize;
    for file in files {
        let source =
            fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let hits = scan_direct_unit_kind_hero(&source)
            .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        total += hits.len();
    }
    check_ceiling(
        "dotaoss_sim + kits",
        "direct UnitKind::Hero comparison",
        DIRECT_UNIT_KIND_HERO_CEILING,
        total,
    );
}

fn scan_direct_unit_kind_hero(source: &str) -> Result<Vec<usize>, proc_macro2::LexError> {
    let mut lines = Vec::new();
    scan_direct_unit_kind_hero_stream(source.parse()?, &mut lines);
    Ok(lines)
}

fn scan_direct_unit_kind_hero_stream(stream: TokenStream, lines: &mut Vec<usize>) {
    let tokens: Vec<_> = stream.into_iter().collect();
    let mut idx = 0;
    while idx < tokens.len() {
        let rest = &tokens[idx..];
        if let Some((inner, attr, remainder)) = attribute(rest) {
            idx = tokens.len() - remainder.len();
            if test_only(attr) {
                if inner {
                    return;
                }
                let after = after_test_node(&tokens[idx..]);
                idx = tokens.len() - after.len();
            } else {
                scan_direct_unit_kind_hero_stream(attr.stream(), lines);
            }
            continue;
        }
        if is_eq_or_ne(rest) {
            if starts_with_unit_kind_hero_expr(&rest[2..])
                || ends_with_unit_kind_hero_expr(&tokens[..idx])
            {
                lines.push(tokens[idx].span().start().line);
            }
            idx += 2;
            continue;
        }
        if let TokenTree::Group(group) = &tokens[idx] {
            scan_direct_unit_kind_hero_stream(group.stream(), lines);
        }
        idx += 1;
    }
}

fn is_eq_or_ne(tokens: &[TokenTree]) -> bool {
    matches!(
        tokens,
        [TokenTree::Punct(first), second, ..]
            if first.spacing() == Spacing::Joint
                && matches!(first.as_char(), '=' | '!')
                && punct(second, '=')
    )
}

fn strip_unit_kind_hero_path(mut tokens: &[TokenTree]) -> Option<&[TokenTree]> {
    if tokens.first().is_some_and(|token| punct(token, '&')) {
        tokens = &tokens[1..];
    }
    tokens = after_colons(tokens).unwrap_or(tokens);
    loop {
        match tokens {
            [TokenTree::Ident(ty), rest @ ..] if ty == "UnitKind" => {
                let after = after_colons(rest)?;
                if let [TokenTree::Ident(variant), tail @ ..] = after
                    && variant == "Hero"
                {
                    return Some(tail);
                }
                return None;
            }
            [TokenTree::Ident(_), rest @ ..] => {
                tokens = after_colons(rest)?;
            }
            _ => return None,
        }
    }
}

fn starts_with_unit_kind_hero_expr(tokens: &[TokenTree]) -> bool {
    if let Some(tail) = strip_unit_kind_hero_path(tokens) {
        return after_colons(tail).is_none();
    }
    let mut cur = after_colons(tokens).unwrap_or(tokens);
    while let [TokenTree::Ident(id), rest @ ..] = cur {
        if let Some(next) = after_colons(rest) {
            cur = next;
        } else if id == "Some"
            && let [TokenTree::Group(group), ..] = rest
            && group.delimiter() == Delimiter::Parenthesis
        {
            let inner: Vec<_> = group.stream().into_iter().collect();
            return strip_unit_kind_hero_path(&inner).is_some_and(|tail| tail.is_empty());
        } else {
            return false;
        }
    }
    false
}

fn ends_with_unit_kind_hero_expr(tokens: &[TokenTree]) -> bool {
    match tokens {
        [.., TokenTree::Ident(ty), c1, c2, TokenTree::Ident(variant)]
            if ty == "UnitKind" && punct(c1, ':') && punct(c2, ':') && variant == "Hero" =>
        {
            true
        }
        [.., TokenTree::Ident(some), TokenTree::Group(group)]
            if some == "Some" && group.delimiter() == Delimiter::Parenthesis =>
        {
            let inner: Vec<_> = group.stream().into_iter().collect();
            strip_unit_kind_hero_path(&inner).is_some_and(|tail| tail.is_empty())
        }
        _ => false,
    }
}

#[test]
fn direct_unit_kind_hero_scanner_counts_eq_ne_and_skips_matches_and_tests() {
    let source = r#"
        fn runtime(kind: Option<&UnitKind>, raw: UnitKind) -> bool {
            let a = raw == UnitKind::Hero;
            let b = raw != dotaoss_proto::UnitKind::Hero;
            let c = kind == Some(&UnitKind::Hero);
            let d = Some(UnitKind::Hero) != kind.copied();
            let e = UnitKind::Hero == raw;
            let f = matches!(raw, UnitKind::Hero | UnitKind::CreepHero);
            let g = match raw {
                UnitKind::Hero => a == b,
                _ => false,
            };
            a && b && c && d && e && f && g
        }
        #[cfg(test)]
        mod tests {
            fn check(k: UnitKind) -> bool { k == UnitKind::Hero }
        }
    "#;
    assert_eq!(scan_direct_unit_kind_hero(source).unwrap().len(), 5);
}

fn check_ceiling(path: &str, kind: &str, ceiling: usize, actual: usize) {
    assert!(
        actual <= ceiling,
        "{path} added +{} {kind} references ({actual}, ceiling {ceiling})",
        actual.saturating_sub(ceiling)
    );
    assert_eq!(
        actual,
        ceiling,
        "{path} removed {} {kind} references: lower ceiling to {actual}",
        ceiling - actual
    );
}

fn scan_file(root: &Path, path: &Path) -> [Vec<usize>; 3] {
    let file = root.join(path);
    let source =
        fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
    scan(&source, path == Path::new("hash.rs"))
        .unwrap_or_else(|error| panic!("{}: {error}", file.display()))
}

#[derive(Default)]
struct References {
    aliases: BTreeMap<String, BTreeSet<String>>,
    uses: BTreeMap<String, Vec<(usize, bool)>>,
}

fn scan(
    source: &str,
    fingerprint_declarations: bool,
) -> Result<[Vec<usize>; 3], proc_macro2::LexError> {
    let mut references = References::default();
    references.read(source.parse()?, fingerprint_declarations);
    Ok([
        references.lines("HeroId", true),
        references.lines("AbilityId", false),
        references.lines("EffectId", false),
    ])
}

impl References {
    fn read(&mut self, stream: TokenStream, fingerprint_declarations: bool) {
        let tokens: Vec<_> = stream.into_iter().collect();
        let mut rest = tokens.as_slice();
        while let Some((first, tail)) = rest.split_first() {
            if let Some((inner, attribute, remainder)) = attribute(rest) {
                rest = remainder;
                if test_only(attribute) {
                    if inner {
                        return;
                    }
                    rest = after_test_node(rest);
                } else {
                    self.read(attribute.stream(), false);
                }
                continue;
            }
            if fingerprint_declarations && let Some(remainder) = after_hero_fingerprint(rest) {
                rest = remainder;
                continue;
            }
            if let Some((original, alias)) = alias(rest) {
                self.record(original, true);
                self.aliases
                    .entry(name(original))
                    .or_default()
                    .insert(name(alias));
            }
            let before = &tokens[..tokens.len() - rest.len()];
            if let Some((id, kit_reference)) = reference(rest, before) {
                self.record(id, kit_reference);
            }
            if let TokenTree::Group(group) = first {
                self.read(group.stream(), false);
            }
            rest = tail;
        }
    }

    fn record(&mut self, id: &Ident, kit_reference: bool) {
        self.uses
            .entry(name(id))
            .or_default()
            .push((id.span().start().line, kit_reference));
    }

    fn lines(&self, id: &str, include_methods: bool) -> Vec<usize> {
        let mut seen = BTreeSet::from([id]);
        let mut pending = vec![id];
        let mut lines = Vec::new();
        while let Some(name) = pending.pop() {
            if let Some(uses) = self.uses.get(name) {
                lines.extend(uses.iter().filter_map(|&(line, kit_reference)| {
                    (include_methods || kit_reference).then_some(line)
                }));
            }
            if let Some(aliases) = self.aliases.get(name) {
                pending.extend(
                    aliases
                        .iter()
                        .map(String::as_str)
                        .filter(|alias| seen.insert(alias)),
                );
            }
        }
        lines.sort_unstable();
        lines
    }
}

fn name(id: &Ident) -> String {
    let name = id.to_string();
    match name.strip_prefix("r#") {
        Some(raw) => raw.to_owned(),
        None => name,
    }
}

fn alias(tokens: &[TokenTree]) -> Option<(&Ident, &Ident)> {
    match tokens {
        [
            TokenTree::Ident(original),
            TokenTree::Ident(as_token),
            TokenTree::Ident(alias),
            rest @ ..,
        ] if as_token == "as"
            && rest
                .first()
                .is_none_or(|token| punct(token, ';') || punct(token, ',')) =>
        {
            Some((original, alias))
        }
        [
            TokenTree::Ident(keyword),
            TokenTree::Ident(alias),
            equals,
            rest @ ..,
        ] if keyword == "type" && punct(equals, '=') => {
            let (original, tail) = path_end(rest)?;
            tail.first().filter(|token| punct(token, ';'))?;
            Some((original, alias))
        }
        _ => None,
    }
}

fn after_colons(tokens: &[TokenTree]) -> Option<&[TokenTree]> {
    match tokens {
        [first, second, rest @ ..] if punct(first, ':') && punct(second, ':') => Some(rest),
        _ => None,
    }
}

fn path_end(mut tokens: &[TokenTree]) -> Option<(&Ident, &[TokenTree])> {
    tokens = after_colons(tokens).unwrap_or(tokens);
    while let [TokenTree::Ident(id), rest @ ..] = tokens {
        if let Some(next) = after_colons(rest) {
            tokens = next;
        } else {
            return Some((id, rest));
        }
    }
    None
}

fn reference<'a>(tokens: &'a [TokenTree], before: &[TokenTree]) -> Option<(&'a Ident, bool)> {
    let (id, rest) = match tokens {
        [TokenTree::Ident(id), TokenTree::Group(args), ..]
            if args.delimiter() == Delimiter::Parenthesis || braced_tuple_fields(args) =>
        {
            return Some((id, true));
        }
        [TokenTree::Ident(id), rest @ ..] => (id, rest),
        [open, path @ ..] if punct(open, '<') => {
            if matches!(before, [.., first, second] if punct(first, ':') && punct(second, ':')) {
                return None;
            }
            let (id, rest) = path_end(path)?;
            let (close, rest) = rest.split_first()?;
            if !punct(close, '>') {
                return None;
            }
            (id, rest)
        }
        _ => return None,
    };
    match after_colons(rest)?.first()? {
        TokenTree::Ident(member) => Some((
            id,
            name(member)
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_'),
        )),
        token if punct(token, '$') => Some((id, true)),
        _ => None,
    }
}

fn braced_tuple_fields(group: &Group) -> bool {
    if group.delimiter() != Delimiter::Brace {
        return false;
    }
    let mut fields = group.stream().into_iter();
    let (Some(index @ TokenTree::Literal(_)), Some(colon)) = (fields.next(), fields.next()) else {
        return false;
    };
    punct(&colon, ':') && syn::parse2::<syn::LitInt>(index.into()).is_ok()
}

/// The hash module declares how HeroId is serialized with a tuple-struct
/// descriptor. Its exact top-level declaration is metadata for the serializer.
fn after_hero_fingerprint(tokens: &[TokenTree]) -> Option<&[TokenTree]> {
    let [
        TokenTree::Ident(mac),
        bang,
        TokenTree::Group(args),
        remainder @ ..,
    ] = tokens
    else {
        return None;
    };
    if mac != "state_hash" || !punct(bang, '!') || args.delimiter() != Delimiter::Parenthesis {
        return None;
    }
    let args: Vec<_> = args.stream().into_iter().collect();
    let [TokenTree::Ident(id), TokenTree::Group(field)] = args.as_slice() else {
        return None;
    };
    let field_tokens: Vec<_> = field.stream().into_iter().collect();
    (id == "HeroId"
        && field.delimiter() == Delimiter::Parenthesis
        && matches!(field_tokens.as_slice(), [TokenTree::Literal(index)] if index.to_string() == "0"))
        .then_some(remainder)
}

fn punct(token: &TokenTree, expected: char) -> bool {
    matches!(token, TokenTree::Punct(punctuation) if punctuation.as_char() == expected)
}

fn attribute(tokens: &[TokenTree]) -> Option<(bool, &Group, &[TokenTree])> {
    let (hash, tail) = tokens.split_first()?;
    if !punct(hash, '#') {
        return None;
    }
    let inner = tail.first().is_some_and(|token| punct(token, '!'));
    let [TokenTree::Group(attribute), rest @ ..] = &tail[usize::from(inner)..] else {
        return None;
    };
    (attribute.delimiter() == Delimiter::Bracket).then_some((inner, attribute, rest))
}

fn test_only(attribute: &Group) -> bool {
    let tokens: Vec<_> = attribute.stream().into_iter().collect();
    let [TokenTree::Ident(cfg), TokenTree::Group(condition)] = tokens.as_slice() else {
        return false;
    };
    let condition: Vec<_> = condition.stream().into_iter().collect();
    cfg == "cfg" && matches!(condition.as_slice(), [TokenTree::Ident(test)] if test == "test")
}

fn remaining_after<T: Parse>(stream: TokenStream) -> Option<usize> {
    (|input: ParseStream<'_>| {
        input.parse::<T>()?;
        Ok(input.parse::<TokenStream>()?.into_iter().count())
    })
    .parse2(stream)
    .ok()
}

fn after_test_node(mut tokens: &[TokenTree]) -> &[TokenTree] {
    while let Some((false, _, rest)) = attribute(tokens) {
        tokens = rest;
    }
    let stream: TokenStream = tokens.iter().cloned().collect();
    if let Some(remaining) = remaining_after::<syn::Stmt>(stream.clone())
        .or_else(|| remaining_after::<syn::ImplItem>(stream))
    {
        return &tokens[tokens.len() - remaining..];
    }
    // Macro rules can contain metavariables where the Rust item parser expects an
    // identifier or expression. Delimited groups still keep their contents together.
    let end = tokens.iter().position(|token| {
        matches!(token, TokenTree::Group(group) if group.delimiter() == Delimiter::Brace)
            || punct(token, ';')
            || punct(token, ',')
    });
    end.map_or(&[], |end| &tokens[end + 1..])
}

#[test]
fn scanner_ignores_test_nodes_comments_and_literals_but_counts_runtime_paths() {
    let source = r###"
        use dotaoss_proto::{AbilityId as Spell, HeroId as Hero};
        //! HeroId::DOC
        /* HeroId::OUTSIDE /* HeroId::INSIDE */ HeroId::OUTSIDE */
        #[cfg(test)]
        #[allow(dead_code)]
        mod fixtures { mod inner { fn setup() { HeroId::TEST; AbilityId::TEST; } } }
        #[cfg(test)] fn fixture<const N: usize = { 1 }>() { HeroId::TEST; }
        fn runtime() {
            let c = '}';
            let text = r#"HeroId::RAW"; {"#;
            let bytes = br#"AbilityId::BYTES"#;
            let escaped = "EffectId::ESCAPED \"";
            #[cfg(test)]
            if ready() { HeroId::TEST } else { HeroId::TEST };
            match hero {
                Hero /* comment */ :: LIVE => Spell::RUNTIME,
                _ => dotaoss_proto::AbilityId::OTHER,
            };
            matches!(effect, dotaoss_proto::EffectId::RUNTIME);
            let checked = HeroId::from_raw(0);
            let ability = AbilityId::from_raw(0);
        }
    "###;
    assert_eq!(counts(source), [3, 3, 1]);
    assert_eq!(
        counts("#![cfg(test)] const A: HeroId = HeroId::TEST;"),
        [0, 0, 0]
    );
}

#[test]
#[should_panic(expected = "systems/walk.rs added +2 EffectId references (5, ceiling 3)")]
fn increasing_a_ceiling_reports_the_exact_file_and_delta() {
    check_ceiling("systems/walk.rs", "EffectId", 3, 5);
}

fn counts(source: &str) -> [usize; 3] {
    scan(source, false).unwrap().map(|lines| lines.len())
}

#[test]
fn scanner_counts_constructors_macro_paths_qualified_paths_and_transitive_aliases() {
    for (source, expected) in [
        ("HeroId(5); AbilityId(9); EffectId(1);", [1, 1, 1]),
        (
            "macro_rules! m { ($x:ident) => { (HeroId::$x, AbilityId::$x, EffectId::$x) } }",
            [1, 1, 1],
        ),
        (
            "<HeroId>::AXE; <dotaoss_proto::AbilityId>::HEX; <EffectId>::HEX;",
            [1, 1, 1],
        ),
        (
            "type H = dotaoss_proto::HeroId; type G = H; G::AXE;",
            [3, 0, 0],
        ),
        ("use HeroId as H; use H as G; G::AXE; G(5);", [4, 0, 0]),
        ("use EffectId as E; type I = E; <I>::HEX;", [0, 0, 3]),
        ("use AbilityId as Ab; use Ab as A; A(5);", [0, 3, 0]),
        (
            "#[rustfmt::skip] #[some_attr(HeroId::AXE)] fn runtime() {}",
            [1, 0, 0],
        ),
        ("use HeroId as H; use H as HeroId; H::AXE;", [3, 0, 0]),
    ] {
        assert_eq!(counts(source), expected, "{source}");
    }
}

#[test]
fn scanner_counts_braced_tuple_fields_and_ignores_impl_bodies_as_constructors() {
    assert_eq!(
        counts("HeroId { 0: 5 }; AbilityId { 0: 5 }; EffectId { 0: 5 };"),
        [1, 1, 1]
    );
    assert_eq!(counts("impl Foo for HeroId { }"), [0, 0, 0]);
}

#[test]
fn scanner_counts_id_alias_declarations_without_a_local_use() {
    assert_eq!(
        scan("pub use dotaoss_proto::HeroId as RoHero;", false).unwrap()[0],
        [1]
    );
    assert_eq!(
        counts("use dotaoss_proto::AbilityId as Ab; type Ef = dotaoss_proto::EffectId;"),
        [0, 1, 1]
    );
    assert_eq!(counts("<HeroId as Trait>::X;"), [0, 0, 0]);
}

#[test]
fn scanner_reports_each_runtime_line_and_exempts_only_the_fingerprint_declaration() {
    let source = "state_hash!(HeroId(0));\n// HeroId::AXE\n<HeroId>::AXE; HeroId(5);\nHeroId::$id;";
    assert_eq!(scan(source, true).unwrap()[0], [3, 3, 4]);
    assert_eq!(scan(source, false).unwrap()[0], [1, 3, 3, 4]);
    assert_eq!(
        counts("Optional::<HeroId>::new(); <HeroId>::AXE;"),
        [1, 0, 0]
    );
}

#[test]
#[should_panic(expected = "systems/walk.rs removed 2 AbilityId references: lower ceiling to 3")]
fn decreasing_the_count_requires_a_lower_ceiling() {
    check_ceiling("systems/walk.rs", "AbilityId", 5, 3);
}

fn parse_rust(path: &Path) -> syn::File {
    let source =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    syn::parse_file(&source).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn type_contains_any_ident(ty: &syn::Type, banned: &[&str]) -> Option<String> {
    let tokens = quote::ToTokens::to_token_stream(ty).to_string();
    banned
        .iter()
        .find(|&&name| {
            tokens
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .any(|tok| tok == name)
        })
        .map(|&name| format!("{name} in `{tokens}`"))
}

fn canonical_type_str(ty: &syn::Type) -> String {
    quote::ToTokens::to_token_stream(ty).to_string()
}

fn expected_type_str(src: &str) -> String {
    let ty: syn::Type = syn::parse_str(src)
        .unwrap_or_else(|error| panic!("invalid expected type `{src}`: {error}"));
    canonical_type_str(&ty)
}

fn collect_fn_sigs(items: &[syn::Item], out: &mut Vec<(String, syn::Visibility, syn::Signature)>) {
    for item in items {
        match item {
            syn::Item::Fn(func) => out.push((
                func.sig.ident.to_string(),
                func.vis.clone(),
                func.sig.clone(),
            )),
            syn::Item::Impl(block) => {
                let prefix = quote::ToTokens::to_token_stream(&block.self_ty).to_string();
                for inner in &block.items {
                    if let syn::ImplItem::Fn(method) = inner {
                        out.push((
                            format!("{prefix}::{}", method.sig.ident),
                            method.vis.clone(),
                            method.sig.clone(),
                        ));
                    }
                }
            }
            syn::Item::Mod(module) => {
                if let Some((_, inner)) = &module.content {
                    let is_test = module.attrs.iter().any(|attr| {
                        attr.path().is_ident("cfg")
                            && quote::ToTokens::to_token_stream(attr)
                                .to_string()
                                .contains("test")
                    });
                    if !is_test {
                        collect_fn_sigs(inner, out);
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_structs(items: &[syn::Item], out: &mut Vec<syn::ItemStruct>) {
    for item in items {
        match item {
            syn::Item::Struct(st) => out.push(st.clone()),
            syn::Item::Mod(module) => {
                if let Some((_, inner)) = &module.content {
                    let is_test = module.attrs.iter().any(|attr| {
                        attr.path().is_ident("cfg")
                            && quote::ToTokens::to_token_stream(attr)
                                .to_string()
                                .contains("test")
                    });
                    if !is_test {
                        collect_structs(inner, out);
                    }
                }
            }
            syn::Item::Macro(mac) if mac.mac.path.is_ident("neutral_row") => {
                let inner: syn::File = syn::parse2(mac.mac.tokens.clone())
                    .expect("neutral_row! macro tokens must parse as struct items");
                collect_structs(&inner.items, out);
            }
            _ => {}
        }
    }
}

fn assert_exact_param_types(
    fns: &[(String, syn::Visibility, syn::Signature)],
    fn_name: &str,
    expected_receiver: Option<&str>,
    expected_params: &[&str],
) {
    let (_, _, sig) = fns
        .iter()
        .find(|(name, _, _)| name == fn_name)
        .unwrap_or_else(|| panic!("expected function `{fn_name}` to exist"));
    let mut receiver = None;
    let mut params = Vec::new();
    for input in &sig.inputs {
        match input {
            syn::FnArg::Receiver(r) => {
                receiver = Some(quote::ToTokens::to_token_stream(r).to_string());
            }
            syn::FnArg::Typed(pat_ty) => {
                params.push(canonical_type_str(&pat_ty.ty));
            }
        }
    }
    let expected_recv = expected_receiver.map(|src| {
        let r: syn::Receiver =
            syn::parse_str(src).unwrap_or_else(|error| panic!("invalid receiver `{src}`: {error}"));
        quote::ToTokens::to_token_stream(&r).to_string()
    });
    assert_eq!(
        receiver, expected_recv,
        "`{fn_name}` receiver changed; keep barrier plumbing on ModifierTable"
    );
    let expected: Vec<String> = expected_params
        .iter()
        .map(|src| expected_type_str(src))
        .collect();
    assert_eq!(
        params, expected,
        "`{fn_name}` parameter types drifted from allowlist"
    );
}

fn assert_exact_struct_fields(
    structs: &[syn::ItemStruct],
    struct_name: &str,
    expected_fields: &[(&str, &str)],
) {
    let st = structs
        .iter()
        .find(|st| st.ident == struct_name)
        .unwrap_or_else(|| panic!("expected struct `{struct_name}` to exist"));
    let syn::Fields::Named(fields) = &st.fields else {
        panic!("expected `{struct_name}` to have named fields");
    };
    let actual: Vec<(String, String)> = fields
        .named
        .iter()
        .map(|field| {
            (
                field.ident.as_ref().expect("named field").to_string(),
                canonical_type_str(&field.ty),
            )
        })
        .collect();
    let expected: Vec<(String, String)> = expected_fields
        .iter()
        .map(|(name, ty)| ((*name).to_string(), expected_type_str(ty)))
        .collect();
    assert_eq!(
        actual, expected,
        "struct `{struct_name}` fields drifted from allowlist; keep barrier storage in ModifierTable"
    );
}

fn tokens_contain_ident(stream: TokenStream, target: &str) -> bool {
    for tree in stream {
        match tree {
            TokenTree::Ident(ident) if ident == target => return true,
            TokenTree::Group(group) if tokens_contain_ident(group.stream(), target) => return true,
            _ => {}
        }
    }
    false
}

fn scan_rogue_barrier_remaining(items: &[syn::Item], file: &Path, hits: &mut Vec<String>) {
    for item in items {
        match item {
            syn::Item::Struct(st) => {
                if let syn::Fields::Named(fields) = &st.fields {
                    for field in &fields.named {
                        if field
                            .ident
                            .as_ref()
                            .is_some_and(|i| i == "barrier_remaining")
                        {
                            hits.push(format!("{}:struct {}", file.display(), st.ident));
                        }
                    }
                }
            }
            syn::Item::Enum(en) => {
                for variant in &en.variants {
                    if let syn::Fields::Named(fields) = &variant.fields {
                        for field in &fields.named {
                            if field
                                .ident
                                .as_ref()
                                .is_some_and(|i| i == "barrier_remaining")
                            {
                                hits.push(format!(
                                    "{}:enum {}::{}",
                                    file.display(),
                                    en.ident,
                                    variant.ident
                                ));
                            }
                        }
                    }
                }
            }
            syn::Item::Mod(module) => {
                if let Some((_, inner)) = &module.content {
                    let is_test = module.attrs.iter().any(|attr| {
                        attr.path().is_ident("cfg")
                            && quote::ToTokens::to_token_stream(attr)
                                .to_string()
                                .contains("test")
                    });
                    if !is_test {
                        scan_rogue_barrier_remaining(inner, file, hits);
                    }
                }
            }
            syn::Item::Macro(mac) => {
                if mac.mac.path.is_ident("neutral_row") {
                    let inner: syn::File = syn::parse2(mac.mac.tokens.clone())
                        .expect("neutral_row! macro tokens must parse");
                    scan_rogue_barrier_remaining(&inner.items, file, hits);
                } else if tokens_contain_ident(mac.mac.tokens.clone(), "barrier_remaining") {
                    hits.push(format!(
                        "{}:macro {}",
                        file.display(),
                        quote::ToTokens::to_token_stream(&mac.mac.path)
                    ));
                }
            }
            _ => {}
        }
    }
}

/// Structural gate: every damage barrier lives in `ModifierTable` (`BarrierPool` / `BarrierStore`),
/// `hitting.rs` carries zero side-channel hero/item barrier parameters or structs, hero/item
/// state structs are field-allowlisted, and unit projection reads `modifiers.barriers(entity)`
/// directly.
#[test]
fn barriers_have_one_store() {
    let root = game_root();

    // 1. `ModifierTable` owns `BarrierPool`, `BarrierStore`, `PoolId`, `barriers`, and unified
    //    `spend_barriers` with an allowlisted signature; `barrier_pool_mut` stays private.
    let modifiers_file = parse_rust(&root.join("components/modifiers.rs"));
    let mut mod_structs = BTreeSet::new();
    let mut mod_enums = BTreeSet::new();
    for item in &modifiers_file.items {
        match item {
            syn::Item::Struct(s) => {
                mod_structs.insert(s.ident.to_string());
            }
            syn::Item::Enum(e) => {
                mod_enums.insert(e.ident.to_string());
            }
            _ => {}
        }
    }
    for required in ["PoolId", "BarrierPool", "ModifierTable"] {
        assert!(
            mod_structs.contains(required),
            "components/modifiers.rs must define struct `{required}`"
        );
    }
    for required in ["BarrierStore", "BarrierTier", "BarrierSpend"] {
        assert!(
            mod_enums.contains(required),
            "components/modifiers.rs must define enum `{required}`"
        );
    }
    let mut mod_fns = Vec::new();
    collect_fn_sigs(&modifiers_file.items, &mut mod_fns);
    assert!(
        mod_fns
            .iter()
            .any(|(name, _, _)| name == "ModifierTable::barriers"),
        "ModifierTable must expose `barriers`"
    );
    assert!(
        !mod_fns
            .iter()
            .any(|(name, _, _)| name == "ModifierTable::spend_barriers_full"),
        "ModifierTable must expose one unified `spend_barriers`, not `spend_barriers_full`"
    );
    assert_exact_param_types(
        &mod_fns,
        "ModifierTable::spend_barriers",
        Some("&mut self"),
        &[
            "BarrierSpend",
            "Damage",
            "&mut Vec<(PoolId, Fixed)>",
            "&mut impl FnMut(BarrierEvent)",
        ],
    );
    if let Some((_, vis, _)) = mod_fns
        .iter()
        .find(|(name, _, _)| name == "ModifierTable::barrier_pool_mut")
    {
        assert!(
            matches!(vis, syn::Visibility::Inherited),
            "ModifierTable::barrier_pool_mut must stay private so kits cannot mutate remaining directly"
        );
    }

    // 2. `hitting.rs`: allowlisted signatures for `damage_taken`, `absorb_barriers`, and
    //    `World::drain_barriers`, allowlisted fields for `HitCx` and `Defense`, and zero
    //    side-channel barrier helper parameters anywhere in `hitting.rs`.
    let banned_types = [
        "BodyguardBarrier",
        "HowlingMassState",
        "MarciState",
        "SafetyBubbleState",
        "Bubble",
    ];
    let hitting_path = root.join("systems/hitting.rs");
    let hitting_file = parse_rust(&hitting_path);
    let mut hitting_fns = Vec::new();
    collect_fn_sigs(&hitting_file.items, &mut hitting_fns);
    assert_exact_param_types(
        &hitting_fns,
        "damage_taken",
        None,
        &[
            "Hit",
            "Dealer",
            "&Stats",
            "&mut crate::game::ModifierTable",
            "Defense<'_>",
            "&mut Vec<(PoolId, Fixed)>",
            "&mut Vec<HitTrigger>",
        ],
    );
    assert_exact_param_types(
        &hitting_fns,
        "absorb_barriers",
        None,
        &[
            "&mut crate::game::ModifierTable",
            "Damage",
            "Hit",
            "bool",
            "i32",
            "&mut Vec<(PoolId, Fixed)>",
            "&mut Vec<HitTrigger>",
        ],
    );
    assert_exact_param_types(
        &hitting_fns,
        "World::drain_barriers",
        Some("&mut self"),
        &["Entity", "Damage"],
    );
    for (name, _, sig) in &hitting_fns {
        let short = name.rsplit("::").next().unwrap_or(name);
        assert!(
            !matches!(short, "spend_barriers" | "spend_barrier"),
            "systems/hitting.rs must not define `{name}`; barrier spending belongs on ModifierTable"
        );
        for input in &sig.inputs {
            let syn::FnArg::Typed(pat_ty) = input else {
                continue;
            };
            if let Some(hit) = type_contains_any_ident(&pat_ty.ty, &banned_types) {
                panic!("systems/hitting.rs `{name}` carries side-channel barrier type {hit}");
            }
        }
    }
    let mut hitting_structs = Vec::new();
    collect_structs(&hitting_file.items, &mut hitting_structs);
    assert!(
        !hitting_structs.iter().any(|st| st.ident == "Bubble"),
        "systems/hitting.rs must not keep side-channel `Bubble` struct"
    );
    assert_exact_struct_fields(
        &hitting_structs,
        "Defense",
        &[
            ("shred", "Option<ArmorShred>"),
            ("guard", "MagicGuard<'a>"),
            ("blocked_off", "Damage"),
            ("reductions", "HitReductions"),
            ("wild_axes_amp_tenths", "i32"),
            ("illusion_taken_bp", "Option<i32>"),
            ("hero_attacker", "bool"),
            ("source_is_illusion", "bool"),
            ("target_is_structure", "bool"),
            ("skip_barriers", "bool"),
            ("hostile", "bool"),
            ("frost_shields", "[i32; 5]"),
            ("frost_shield_count", "usize"),
        ],
    );
    assert_exact_struct_fields(
        &hitting_structs,
        "HitCx",
        &[
            ("hits", "&'a mut VecDeque<Hit>"),
            ("landed", "&'a mut VecDeque<Landed>"),
            ("transform", "&'a Table<Transform>"),
            ("bodies", "&'a crate::game::BodyIndex"),
            ("timed_summons", "&'a crate::game::TimedSummons"),
            ("team", "&'a Table<Team>"),
            ("owner", "&'a Table<dotaoss_proto::SlotId>"),
            ("stats", "&'a mut Table<Stats>"),
            ("health", "&'a mut Table<Health>"),
            ("mana", "&'a mut Table<crate::game::Mana>"),
            ("level", "&'a Table<crate::game::Level>"),
            ("modifiers", "&'a mut crate::game::ModifierTable"),
            ("kind", "&'a Table<UnitKind>"),
            ("immortal_structures", "bool"),
            ("immortal_heroes", "bool"),
            ("rng", "&'a MatchRng"),
            ("prd", "&'a mut Table<PrdBank>"),
            ("orphans", "&'a mut Vec<Orphan>"),
            ("missed", "&'a mut VecDeque<Missed>"),
            ("tick", "u32"),
            ("broodmother", "&'a crate::game::BroodmotherState"),
            ("abilities", "&'a mut Table<crate::game::AbilityBook>"),
            ("triggers", "&'a mut Vec<HitTrigger>"),
            ("fling_holds", "&'a [crate::game::FlingHold]"),
            ("nyx", "&'a mut crate::game::NyxAssassinState"),
            ("od_scepter_cds", "&'a mut Vec<(Entity, u32)>"),
            ("seats", "&'a [crate::game::Seat]"),
            (
                "body_item_clocks",
                "&'a crate::engine::SparseTable<crate::game::ItemClocks>",
            ),
            (
                "hero_body_role",
                "&'a crate::engine::SparseTable<crate::game::HeroBodyRole>",
            ),
            ("free_spells", "bool"),
            ("inventory", "&'a mut Table<Inventory>"),
            ("illusion", "&'a Table<Illusion>"),
            (
                "requiem_line",
                "&'a mut crate::engine::SparseTable<crate::game::RequiemLine>",
            ),
            (
                "neutral_items_rt",
                "&'a mut super::item_runtime::neutral::NeutralItemsState",
            ),
            ("drained_pools", "&'a mut Vec<(PoolId, Fixed)>"),
            (
                "living_armor_blocks",
                "&'a mut Vec<super::treant::LivingArmorBlock>",
            ),
            ("wtf", "bool"),
        ],
    );

    // 3. Marci, Bex, and Safety Bubble state structs are field-allowlisted (including macro-defined
    //    `neutral_row!` rows) so renamed side-channel shield fields cannot sneak back in.
    let marci_file = parse_rust(&root.join("systems/marci.rs"));
    let mut marci_fns = Vec::new();
    collect_fn_sigs(&marci_file.items, &mut marci_fns);
    assert!(
        !marci_fns
            .iter()
            .any(|(name, _, _)| name.ends_with("::shared_barrier_of")),
        "systems/marci.rs must not keep `shared_barrier_of`"
    );
    let mut marci_structs = Vec::new();
    collect_structs(&marci_file.items, &mut marci_structs);
    assert!(
        !marci_structs
            .iter()
            .any(|st| st.ident == "BodyguardBarrier"),
        "systems/marci.rs must not keep `BodyguardBarrier`"
    );
    assert_exact_struct_fields(
        &marci_structs,
        "MarciState",
        &[("unleashes", "Vec<UnleashState>")],
    );

    let bex_file = parse_rust(&root.join("systems/bex.rs"));
    let mut bex_fns = Vec::new();
    collect_fn_sigs(&bex_file.items, &mut bex_fns);
    assert!(
        !bex_fns
            .iter()
            .any(|(name, _, _)| name == "HowlingMassState::absorb"
                || name == "HowlingMassState::is_barrier"),
        "systems/bex.rs must not keep `HowlingMassState::absorb` or `is_barrier`"
    );
    let mut bex_structs = Vec::new();
    collect_structs(&bex_file.items, &mut bex_structs);
    assert_exact_struct_fields(
        &bex_structs,
        "HowlingMassState",
        &[
            ("caster", "Entity"),
            ("lvl", "usize"),
            ("transform_ticks", "u16"),
            ("ticks_left", "u16"),
            ("chewing_ticks", "u16"),
            ("barrier_pool", "Option<PoolId>"),
            ("shard_damage_acc", "Fixed"),
            ("shard_releases", "u16"),
            ("shard_release_cd", "u16"),
            ("vel_x_milli", "i32"),
            ("vel_y_milli", "i32"),
            ("move_goal", "Option<Vec2>"),
            ("drive_age", "u16"),
            ("drive_facing", "Angle"),
            ("last_pos", "Vec2"),
            ("anchor", "Vec2"),
            ("swap", "SlotSwap"),
        ],
    );

    let neutral_path = root.join("systems/item_runtime/neutral.rs");
    let neutral_file = parse_rust(&neutral_path);
    let mut neutral_fns = Vec::new();
    collect_fn_sigs(&neutral_file.items, &mut neutral_fns);
    for forbidden in [
        "safety_bubble_barrier",
        "drain_safety_bubble",
        "soak_safety_bubble",
    ] {
        assert!(
            !neutral_fns
                .iter()
                .any(|(name, _, _)| name.rsplit("::").next() == Some(forbidden)),
            "systems/item_runtime/neutral.rs must not keep `{forbidden}`"
        );
    }
    let mut neutral_structs = Vec::new();
    collect_structs(&neutral_file.items, &mut neutral_structs);
    assert_exact_struct_fields(
        &neutral_structs,
        "SafetyBubbleState",
        &[
            ("entity", "Entity"),
            ("pool", "PoolId"),
            ("restore_at", "u32"),
        ],
    );

    // 4. Projection reads directly from `modifiers.barriers(...)` with zero side-channel helpers
    //    and derives effect-backed barrier disclosure from `view.effects`.
    let effect_file = parse_rust(&root.join("project/effect.rs"));
    let mut effect_fns = Vec::new();
    collect_fn_sigs(&effect_file.items, &mut effect_fns);
    assert!(
        !effect_fns
            .iter()
            .any(|(name, _, _)| name.ends_with("::barrier_of")),
        "project/effect.rs must not keep `barrier_of`"
    );
    let unit_src = fs::read_to_string(root.join("project/unit.rs")).unwrap();
    assert!(
        unit_src.contains("self.modifiers.barriers("),
        "project/unit.rs must project UnitView.barriers from `self.modifiers.barriers(...)`"
    );

    // 5. No struct, enum variant, or macro row across `systems/` or `kits/` defines
    //    `barrier_remaining` outside `ModifierTable`.
    let mut scan_files = Vec::new();
    rust_files(&root.join("systems"), true, &mut scan_files).unwrap();
    let kits_dir = crates_root().join("kits");
    for entry in fs::read_dir(&kits_dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path.join("src"), true, &mut scan_files).unwrap();
        }
    }
    scan_files.sort_unstable();
    let mut rogue_fields = Vec::new();
    for file in scan_files {
        let parsed = parse_rust(&file);
        scan_rogue_barrier_remaining(&parsed.items, &file, &mut rogue_fields);
    }
    assert!(
        rogue_fields.is_empty(),
        "found side-channel `barrier_remaining` fields outside ModifierTable: {rogue_fields:?}"
    );
}
