//! Prevent hero identity dispatch and ratchet down kit references in shared code.
//! Scanner limits include trait-qualified paths such as `<HeroId as Trait>::X`,
//! generic aliases such as `type H<T> = HeroId`, and raw comparisons such as `.0 == 5`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, Group, Ident, TokenStream, TokenTree};
use syn::parse::{Parse, ParseStream, Parser};

/// Count associated constants, constructors, aliases, and macro references to kit IDs.
/// Keep separate ceilings so a reduction in one ID type cannot mask a new use of the other.
const CEILINGS: [(&str, usize, usize); 29] = [
    ("config/ability.rs", 656, 0),
    ("project/ability.rs", 115, 3),
    ("project/effect.rs", 0, 2),
    ("project/event.rs", 0, 0),
    ("project/item.rs", 0, 0),
    ("project/missile.rs", 4, 0),
    ("project/mod.rs", 0, 0),
    ("project/motion.rs", 2, 0),
    ("project/player.rs", 0, 0),
    ("project/unit.rs", 2, 0),
    ("project/zone.rs", 0, 0),
    ("systems/actions.rs", 53, 6),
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
    ("systems/stats/fold.rs", 0, 39),
    ("systems/stats/mod.rs", 48, 53),
    ("systems/stats/speed.rs", 3, 5),
    ("systems/visibility/sources.rs", 0, 0),
    ("systems/walk.rs", 0, 0),
    ("world.rs", 1, 15),
];

/// Exact shrink-only ceiling on generated `KitCalls` dispatch rows across
/// `crates/dotaoss_sim/src/game/systems/kit_calls/*.rs` so cross-kit hooks cannot silently grow.
const KIT_CALLS_ROW_CEILING: usize = 1519;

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

fn collect_fn_sigs(items: &[syn::Item], out: &mut Vec<(String, syn::Signature)>) {
    for item in items {
        match item {
            syn::Item::Fn(func) => out.push((func.sig.ident.to_string(), func.sig.clone())),
            syn::Item::Impl(block) => {
                let prefix = quote::ToTokens::to_token_stream(&block.self_ty).to_string();
                for inner in &block.items {
                    if let syn::ImplItem::Fn(method) = inner {
                        out.push((
                            format!("{prefix}::{}", method.sig.ident),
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

/// Structural gate: every damage barrier lives in `ModifierTable` (`BarrierPool` / `BarrierStore`),
/// `hitting.rs` carries zero side-channel hero/item barrier parameters or structs, and unit
/// projection reads `modifiers.barriers(entity)` directly.
#[test]
fn barriers_have_one_store() {
    let root = game_root();

    // 1. `ModifierTable` owns `BarrierPool`, `BarrierStore`, `PoolId`, `barriers`, `spend_barriers`.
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
    let has_method = |needle: &str| mod_fns.iter().any(|(name, _)| name == needle);
    assert!(
        has_method("ModifierTable::barriers"),
        "ModifierTable must expose `barriers`"
    );
    assert!(
        has_method("ModifierTable::spend_barriers"),
        "ModifierTable must expose `spend_barriers`"
    );

    // 2. `hitting.rs`: zero side-channel hero/item barrier params or structs.
    let banned_types = [
        "BodyguardBarrier",
        "HowlingMassState",
        "SafetyBubbleState",
        "Bubble",
    ];
    let banned_param_names = [
        "bodyguard",
        "bodyguard_barriers",
        "bex_masses",
        "bex_howling_masses",
        "safety_bubble",
        "safety_bubbles",
        "bubble",
    ];
    let hitting_path = root.join("systems/hitting.rs");
    let hitting_file = parse_rust(&hitting_path);
    let mut hitting_fns = Vec::new();
    collect_fn_sigs(&hitting_file.items, &mut hitting_fns);
    for (name, sig) in &hitting_fns {
        let short = name.rsplit("::").next().unwrap_or(name);
        assert!(
            !matches!(short, "spend_barriers" | "spend_barrier"),
            "systems/hitting.rs must not define `{name}`; barrier spending belongs on ModifierTable"
        );
        if matches!(short, "damage_taken" | "absorb_barriers" | "drain_barriers") {
            for input in &sig.inputs {
                let syn::FnArg::Typed(pat_ty) = input else {
                    continue;
                };
                let pat_str = quote::ToTokens::to_token_stream(&pat_ty.pat).to_string();
                assert!(
                    !banned_param_names
                        .iter()
                        .any(|&b| pat_str.split_whitespace().any(|tok| tok == b)),
                    "systems/hitting.rs `{name}` carries side-channel barrier parameter `{pat_str}`"
                );
                if let Some(hit) = type_contains_any_ident(&pat_ty.ty, &banned_types) {
                    panic!("systems/hitting.rs `{name}` carries side-channel barrier type {hit}");
                }
            }
        }
    }
    for item in &hitting_file.items {
        if let syn::Item::Struct(st) = item {
            let sname = st.ident.to_string();
            assert_ne!(
                sname, "Bubble",
                "systems/hitting.rs must not keep side-channel `Bubble` struct"
            );
            if matches!(sname.as_str(), "HitCx" | "Defense")
                && let syn::Fields::Named(fields) = &st.fields
            {
                for field in &fields.named {
                    let fname = field
                        .ident
                        .as_ref()
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    assert!(
                        !banned_param_names.contains(&fname.as_str()),
                        "systems/hitting.rs `{sname}.{fname}` is a side-channel barrier field"
                    );
                    if let Some(hit) = type_contains_any_ident(&field.ty, &banned_types) {
                        panic!(
                            "systems/hitting.rs `{sname}.{fname}` carries side-channel type {hit}"
                        );
                    }
                }
            }
        }
    }

    // 3. Marci, Bex, and Safety Bubble runtime modules hold zero barrier remaining ledgers.
    let marci_file = parse_rust(&root.join("systems/marci.rs"));
    let mut marci_fns = Vec::new();
    collect_fn_sigs(&marci_file.items, &mut marci_fns);
    assert!(
        !marci_fns
            .iter()
            .any(|(name, _)| name.ends_with("::shared_barrier_of")),
        "systems/marci.rs must not keep `shared_barrier_of`"
    );
    for item in &marci_file.items {
        if let syn::Item::Struct(st) = item {
            assert_ne!(
                st.ident, "BodyguardBarrier",
                "systems/marci.rs must not keep `BodyguardBarrier`"
            );
            if st.ident == "MarciState"
                && let syn::Fields::Named(fields) = &st.fields
            {
                assert!(
                    !fields
                        .named
                        .iter()
                        .any(|f| f.ident.as_ref().is_some_and(|i| i == "barriers")),
                    "MarciState must not keep a `barriers` store"
                );
            }
        }
    }

    let bex_file = parse_rust(&root.join("systems/bex.rs"));
    let mut bex_fns = Vec::new();
    collect_fn_sigs(&bex_file.items, &mut bex_fns);
    assert!(
        !bex_fns
            .iter()
            .any(|(name, _)| name == "HowlingMassState::absorb"
                || name == "HowlingMassState::is_barrier"),
        "systems/bex.rs must not keep `HowlingMassState::absorb` or `is_barrier`"
    );
    for item in &bex_file.items {
        if let syn::Item::Struct(st) = item
            && st.ident == "HowlingMassState"
            && let syn::Fields::Named(fields) = &st.fields
        {
            assert!(
                !fields
                    .named
                    .iter()
                    .any(|f| f.ident.as_ref().is_some_and(|i| i == "barrier_remaining")),
                "HowlingMassState must not store `barrier_remaining`"
            );
        }
    }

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
                .any(|(name, _)| name.rsplit("::").next() == Some(forbidden)),
            "systems/item_runtime/neutral.rs must not keep `{forbidden}`"
        );
    }
    let neutral_src = fs::read_to_string(&neutral_path).unwrap();
    assert!(
        !neutral_src.contains("pub left: Fixed"),
        "SafetyBubbleState must not store barrier remaining `left: Fixed`"
    );

    // 4. Projection reads directly from `modifiers.barriers(...)` with zero side-channel helpers.
    let effect_file = parse_rust(&root.join("project/effect.rs"));
    let mut effect_fns = Vec::new();
    collect_fn_sigs(&effect_file.items, &mut effect_fns);
    assert!(
        !effect_fns
            .iter()
            .any(|(name, _)| name.ends_with("::barrier_of")),
        "project/effect.rs must not keep `barrier_of`"
    );
    let unit_src = fs::read_to_string(root.join("project/unit.rs")).unwrap();
    assert!(
        unit_src.contains("self.modifiers.barriers("),
        "project/unit.rs must project UnitView.barriers from `self.modifiers.barriers(...)`"
    );

    // 5. No hero/item runtime struct anywhere outside `ModifierTable` stores `barrier_remaining`.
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
        for item in parsed.items {
            if let syn::Item::Struct(st) = item
                && let syn::Fields::Named(fields) = st.fields
            {
                for field in fields.named {
                    if field
                        .ident
                        .as_ref()
                        .is_some_and(|i| i == "barrier_remaining")
                    {
                        rogue_fields.push(format!("{}:{}", file.display(), st.ident));
                    }
                }
            }
        }
    }
    assert!(
        rogue_fields.is_empty(),
        "found side-channel `barrier_remaining` fields outside ModifierTable: {rogue_fields:?}"
    );
}
