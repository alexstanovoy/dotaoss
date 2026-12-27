//! Table-wide wiring gate over ALL imported data tables beyond hero `AbilityValues`:
//!
//! - `[item_fields]`: every `pub` field of `ItemData`, `ItemLimits`, and `StockData` (`items.txt`),
//! - `[hero_fields]`: every `pub` field of `HeroData` (`npc_heroes.txt`),
//! - `[ability_fields]`: every `pub` field of `AbilityData` and `AbilityValue` (`npc_abilities.txt` / hero scripts),
//! - `[neutral_fields]`: every `pub` field of `NeutralUnitData` (`npc_units.txt` neutral creeps),
//! - `[item_values]`: active `(ITEM_*, key)` in `items.rs` with neither a direct typed read nor a
//!   key-only `ItemDef` lookup,
//! - `[item_values_key_only]`: active `(ITEM_*, key)` in `items.rs` matched ONLY by key-only
//!   `ItemDef` lookups (`value_int("k")`, `value_ticks("k")`, etc.) rather than a proven per-item read,
//! - `[neutral_ability_values]`: every active `(ABILITY_*, key)` in `neutral_data.rs`.
//!
//! Scans all non-test production Rust code across workspace crates (`dotaoss_world`,
//! `dotaoss_server`, `dotaoss_client_sdk`, `dotaoss_core`, `dotaoss_data` non-generated,
//! `dotaoss_bridge`, `dotaoss_bot`, `dotaoss_bot_sdk`, `dotaoss_lua`, `dotaoss_dem_convert`) in a
//! single `syn::visit::Visit` pass
//! per file, excluding `#[cfg(test)]` items, `tests/` trees, generated tables, `const _`
//! assertions, dead private items, discarded `let _ = d.field;` reads, and pass-through
//! `ItemData -> ItemDef` copies whose `ItemDef` field is never read in production.
//!
//! Enforces a strict shrink-only baseline at `tools/import_items/unwired_tables.txt`, checked
//! against `origin/main` (or `DOTAOSS_UNWIRED_TABLES_BASE_FILE`, or the reviewed bootstrap digest
//! while absent from `origin/main`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use sha2::{Digest, Sha256};
use syn::visit::{self, Visit};
use syn::{
    Attribute, Block, Expr, Fields, GenericArgument, ImplItem, Item, Local, Member, Meta, Pat,
    PathArguments, Stmt, Type, Visibility,
};

use crate::repo;

const ALL_SOURCES: [&str; 11] = [
    "crates/dotaoss_sim/src",
    "crates/dotaoss_world/src",
    "crates/dotaoss_server/src",
    "crates/dotaoss_client_sdk/src",
    "crates/dotaoss_core/src",
    "crates/dotaoss_data/src",
    "crates/dotaoss_bridge/src",
    "crates/dotaoss_bot/src",
    "crates/dotaoss_bot_sdk/src",
    "crates/dotaoss_lua/src",
    "crates/dotaoss_dem_convert/src",
];

const BASELINE_REL: &str = "tools/import_items/unwired_tables.txt";

fn baseline_path() -> PathBuf {
    repo().join(BASELINE_REL)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum StructKind {
    ItemData,
    ItemLimits,
    StockData,
    HeroData,
    AbilityData,
    AbilityValue,
    NeutralUnitData,
    // Internal carrier types for strict receiver & pass-through tracking (not audited sections).
    ItemDef,
    Lv,
    AbilityValuesStruct,
}

impl StructKind {
    const AUDITED: [Self; 7] = [
        Self::ItemData,
        Self::ItemLimits,
        Self::StockData,
        Self::HeroData,
        Self::AbilityData,
        Self::AbilityValue,
        Self::NeutralUnitData,
    ];

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "ItemData" => Some(Self::ItemData),
            "ItemLimits" => Some(Self::ItemLimits),
            "StockData" => Some(Self::StockData),
            "HeroData" => Some(Self::HeroData),
            "AbilityData" => Some(Self::AbilityData),
            "AbilityValue" => Some(Self::AbilityValue),
            "NeutralUnitData" => Some(Self::NeutralUnitData),
            "ItemDef" => Some(Self::ItemDef),
            "Lv" => Some(Self::Lv),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::ItemData => "ItemData",
            Self::ItemLimits => "ItemLimits",
            Self::StockData => "StockData",
            Self::HeroData => "HeroData",
            Self::AbilityData => "AbilityData",
            Self::AbilityValue => "AbilityValue",
            Self::NeutralUnitData => "NeutralUnitData",
            Self::ItemDef => "ItemDef",
            Self::Lv => "Lv",
            Self::AbilityValuesStruct => "AbilityValuesStruct",
        }
    }

    fn section(self) -> Option<&'static str> {
        match self {
            Self::ItemData | Self::ItemLimits | Self::StockData => Some("item_fields"),
            Self::HeroData => Some("hero_fields"),
            Self::AbilityData | Self::AbilityValue => Some("ability_fields"),
            Self::NeutralUnitData => Some("neutral_fields"),
            Self::ItemDef | Self::Lv | Self::AbilityValuesStruct => None,
        }
    }
}

struct Inventory {
    struct_fields: BTreeMap<StructKind, BTreeSet<String>>,
    ability_rows: BTreeSet<String>,
    item_values: BTreeMap<String, BTreeSet<String>>,
    neutral_ability_values: BTreeMap<String, BTreeSet<String>>,
}

fn load_source(path: &Path, overrides: &BTreeMap<PathBuf, String>) -> String {
    overrides.get(path).cloned().unwrap_or_else(|| {
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path:?}: {e}"))
    })
}

fn load_inventory(overrides: &BTreeMap<PathBuf, String>) -> Inventory {
    let values_src = load_source(&repo().join("crates/dotaoss_data/src/values.rs"), overrides);
    let items_src = load_source(&repo().join("crates/dotaoss_data/src/items.rs"), overrides);
    let neutral_src = load_source(
        &repo().join("crates/dotaoss_data/src/neutral_data.rs"),
        overrides,
    );
    let mut ability_rows = BTreeSet::new();
    for path in crate::wiring::generated_tables() {
        let text = load_source(&path, overrides);
        for ability in crate::wiring::imported_table(&text).abilities {
            ability_rows.insert(ability.row.to_string());
        }
    }
    Inventory {
        struct_fields: parse_struct_fields(&values_src),
        ability_rows,
        item_values: parse_active_items(&items_src),
        neutral_ability_values: parse_active_neutral_abilities(&neutral_src),
    }
}

fn parse_struct_fields(values_src: &str) -> BTreeMap<StructKind, BTreeSet<String>> {
    let file = syn::parse_file(values_src).expect("valid values.rs");
    let mut out: BTreeMap<StructKind, BTreeSet<String>> = BTreeMap::new();
    for item in file.items {
        let Item::Struct(st) = item else { continue };
        let Some(kind) = StructKind::from_name(&st.ident.to_string()) else {
            continue;
        };
        if kind.section().is_none() {
            continue;
        }
        let Fields::Named(named) = st.fields else {
            continue;
        };
        let fields = out.entry(kind).or_default();
        for field in named.named {
            if matches!(field.vis, Visibility::Public(_))
                && let Some(ident) = field.ident
            {
                fields.insert(ident.to_string());
            }
        }
    }
    for kind in StructKind::AUDITED {
        assert!(
            out.get(&kind).is_some_and(|set| !set.is_empty()),
            "missing struct {} in values.rs",
            kind.name()
        );
    }
    out
}

fn parse_active_items(items_src: &str) -> BTreeMap<String, BTreeSet<String>> {
    let file = syn::parse_file(items_src).expect("valid items.rs");
    let mut out = BTreeMap::new();
    for item in file.items {
        let Item::Const(c) = item else { continue };
        let name = c.ident.to_string();
        if !name.starts_with("ITEM_") {
            continue;
        }
        let Expr::Struct(es) = *c.expr else { continue };
        let retired = es.fields.iter().any(|fv| {
            matches!(&fv.member, Member::Named(id) if id == "retired")
                && matches!(&fv.expr, Expr::Lit(l) if matches!(&l.lit, syn::Lit::Bool(b) if b.value))
        });
        if retired {
            continue;
        }
        let mut keys = BTreeSet::new();
        for fv in &es.fields {
            if matches!(&fv.member, Member::Named(id) if id == "values")
                && let Expr::Reference(er) = &fv.expr
                && let Expr::Array(arr) = &*er.expr
            {
                for elem in &arr.elems {
                    if let Expr::Tuple(tup) = elem
                        && let Some(Expr::Lit(lit)) = tup.elems.first()
                        && let syn::Lit::Str(s) = &lit.lit
                    {
                        keys.insert(s.value());
                    }
                }
            }
        }
        out.insert(name, keys);
    }
    out
}

fn parse_active_neutral_abilities(neutral_src: &str) -> BTreeMap<String, BTreeSet<String>> {
    let file = syn::parse_file(neutral_src).expect("valid neutral_data.rs");
    let mut out = BTreeMap::new();
    for item in file.items {
        let Item::Macro(m) = item else { continue };
        if !m.mac.path.is_ident("ability") {
            continue;
        }
        let trees: Vec<TokenTree> = m.mac.tokens.into_iter().collect();
        let Some(TokenTree::Ident(name_ident)) = trees.first() else {
            continue;
        };
        let name = name_ident.to_string();
        if name.starts_with("RETIRED_") {
            continue;
        }
        let Some(semi) = trees
            .iter()
            .position(|tt| matches!(tt, TokenTree::Punct(p) if p.as_char() == ';'))
        else {
            continue;
        };
        let mut keys = BTreeSet::new();
        for tt in &trees[semi + 1..] {
            if let TokenTree::Group(g) = tt
                && g.delimiter() == Delimiter::Parenthesis
                && let Some(TokenTree::Literal(lit)) = g.stream().into_iter().next()
                && let Ok(parsed) = syn::parse_str::<syn::LitStr>(&lit.to_string())
            {
                keys.insert(parsed.value());
            }
        }
        out.insert(name, keys);
    }
    out
}

fn is_cfg_test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && matches!(&attr.meta, Meta::List(list) if meta_has_test(list.tokens.clone()))
    })
}

fn meta_has_test(tokens: TokenStream) -> bool {
    let mut iter = tokens.into_iter().peekable();
    while let Some(tt) = iter.next() {
        match tt {
            TokenTree::Ident(id) if id == "test" => return true,
            TokenTree::Ident(id) if id == "not" => {
                let _ = iter.next();
            }
            TokenTree::Group(g) if meta_has_test(g.stream()) => return true,
            _ => {}
        }
    }
    false
}

fn is_assert_macro(path: &syn::Path) -> bool {
    path_last_ident(path).is_some_and(|name| {
        matches!(
            name.as_str(),
            "assert"
                | "assert_eq"
                | "assert_ne"
                | "debug_assert"
                | "debug_assert_eq"
                | "debug_assert_ne"
                | "static_assert"
        )
    })
}

fn pat_is_wildcard(pat: &Pat) -> bool {
    match pat {
        Pat::Wild(_) => true,
        Pat::Type(pt) => pat_is_wildcard(&pt.pat),
        Pat::Paren(pp) => pat_is_wildcard(&pp.pat),
        Pat::Reference(pr) => pat_is_wildcard(&pr.pat),
        Pat::Tuple(pt) => !pt.elems.is_empty() && pt.elems.iter().all(pat_is_wildcard),
        _ => false,
    }
}

fn is_discarded_field_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Field(_) => true,
        Expr::Reference(er) => is_discarded_field_expr(&er.expr),
        Expr::Unary(eu) => is_discarded_field_expr(&eu.expr),
        Expr::Paren(ep) => is_discarded_field_expr(&ep.expr),
        Expr::Group(eg) => is_discarded_field_expr(&eg.expr),
        Expr::Cast(ec) => is_discarded_field_expr(&ec.expr),
        Expr::Tuple(et) => !et.elems.is_empty() && et.elems.iter().all(is_discarded_field_expr),
        Expr::Array(ea) => !ea.elems.is_empty() && ea.elems.iter().all(is_discarded_field_expr),
        _ => false,
    }
}

fn path_last_ident(path: &syn::Path) -> Option<String> {
    path.segments.last().map(|s| s.ident.to_string())
}

fn type_to_struct_kind(ty: &Type) -> Option<StructKind> {
    match ty {
        Type::Path(tp) => {
            let seg = tp.path.segments.last()?;
            let name = seg.ident.to_string();
            if let Some(kind) = StructKind::from_name(&name) {
                return Some(kind);
            }
            if matches!(name.as_str(), "Option" | "Vec" | "Box" | "Result")
                && let PathArguments::AngleBracketed(ab) = &seg.arguments
                && let Some(GenericArgument::Type(inner)) = ab.args.first()
            {
                return type_to_struct_kind(inner);
            }
            None
        }
        Type::Reference(tr) => type_to_struct_kind(&tr.elem),
        Type::Slice(ts) => type_to_struct_kind(&ts.elem),
        Type::Array(ta) => type_to_struct_kind(&ta.elem),
        Type::Paren(tp) => type_to_struct_kind(&tp.elem),
        Type::Group(tg) => type_to_struct_kind(&tg.elem),
        _ => None,
    }
}

fn pat_type_kind(pat: &Pat) -> Option<StructKind> {
    match pat {
        Pat::Type(pt) => type_to_struct_kind(&pt.ty),
        Pat::Reference(pr) => pat_type_kind(&pr.pat),
        Pat::Paren(pp) => pat_type_kind(&pp.pat),
        _ => None,
    }
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{dir:?}: {e}"));
    for entry in entries {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn production_sources(overrides: &BTreeMap<PathBuf, String>) -> Vec<(PathBuf, String)> {
    let mut excluded: BTreeSet<PathBuf> = crate::wiring::generated_tables().into_iter().collect();
    for rel in [
        "crates/dotaoss_data/src/values.rs",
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
        "crates/dotaoss_core/src/unit_data.rs",
        "crates/dotaoss_core/src/data_watch.rs",
        "crates/dotaoss_bridge/src/valve_heroes.rs",
        "crates/dotaoss_bridge/src/valve_items.rs",
    ] {
        excluded.insert(repo().join(rel));
    }
    let heroes = repo().join("crates/dotaoss_core/src/heroes");
    let mut paths = Vec::new();
    for root in ALL_SOURCES {
        collect_rs_files(&repo().join(root), &mut paths);
    }
    let kits_dir = repo().join("crates/kits");
    if let Ok(entries) = std::fs::read_dir(&kits_dir) {
        let mut kit_dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path().join("src"))
            .filter(|p| p.is_dir())
            .collect();
        kit_dirs.sort();
        for dir in kit_dirs {
            collect_rs_files(&dir, &mut paths);
        }
    }
    paths.retain(|path| {
        !excluded.contains(path)
            && !path.components().any(|c| c.as_os_str() == "tests")
            && !path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n == "tests.rs" || n.ends_with("_tests.rs") || n.ends_with("_test.rs")
            })
            && !(path.starts_with(&heroes) && path.ends_with("definition.rs"))
    });
    paths.sort();
    let ids = crate::wiring::load_ids();
    paths
        .into_iter()
        .map(|path| {
            let text = load_source(&path, overrides);
            let text = crate::wiring::expand_hero_source(&path, text, &heroes, &ids, overrides);
            (path, text)
        })
        .collect()
}

// ============================================================================
// File-local dead private item reachability filter (`syn::visit::Visit`)
// ============================================================================

#[derive(Default)]
struct IdentRefs {
    refs: BTreeSet<String>,
}

impl IdentRefs {
    fn collect_tokens(&mut self, tokens: TokenStream) {
        for tt in tokens {
            match tt {
                TokenTree::Ident(id) => {
                    self.refs.insert(id.to_string());
                }
                TokenTree::Group(g) => self.collect_tokens(g.stream()),
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for IdentRefs {
    fn visit_item(&mut self, item: &'ast Item) {
        if let Some(attrs) = item_attrs(item)
            && is_cfg_test(attrs)
        {
            return;
        }
        visit::visit_item(self, item);
    }

    fn visit_expr_path(&mut self, ep: &'ast syn::ExprPath) {
        for seg in &ep.path.segments {
            self.refs.insert(seg.ident.to_string());
        }
        visit::visit_expr_path(self, ep);
    }

    fn visit_expr_method_call(&mut self, mc: &'ast syn::ExprMethodCall) {
        self.refs.insert(mc.method.to_string());
        visit::visit_expr_method_call(self, mc);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if let Some(name) = path_last_ident(&mac.path) {
            self.refs.insert(name);
        }
        self.collect_tokens(mac.tokens.clone());
    }
}

fn item_attrs(item: &Item) -> Option<&[Attribute]> {
    match item {
        Item::Const(x) => Some(&x.attrs),
        Item::Enum(x) => Some(&x.attrs),
        Item::Fn(x) => Some(&x.attrs),
        Item::Impl(x) => Some(&x.attrs),
        Item::Macro(x) => Some(&x.attrs),
        Item::Mod(x) => Some(&x.attrs),
        Item::Static(x) => Some(&x.attrs),
        Item::Struct(x) => Some(&x.attrs),
        Item::Trait(x) => Some(&x.attrs),
        Item::Type(x) => Some(&x.attrs),
        Item::Use(x) => Some(&x.attrs),
        _ => None,
    }
}

fn is_public_vis(vis: &Visibility) -> bool {
    !matches!(vis, Visibility::Inherited)
}

struct LiveItems {
    live_private: BTreeSet<String>,
}

impl LiveItems {
    fn of(file: &syn::File) -> Self {
        let mut root_refs = BTreeSet::new();
        let mut private_edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut macro_defs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        Self::collect_items(
            &file.items,
            &mut root_refs,
            &mut private_edges,
            &mut macro_defs,
        );
        let mut live = BTreeSet::new();
        let mut queue: Vec<String> = root_refs.into_iter().collect();
        while let Some(name) = queue.pop() {
            if !live.insert(name.clone()) {
                continue;
            }
            for map in [&private_edges, &macro_defs] {
                if let Some(targets) = map.get(&name) {
                    for next in targets {
                        if *next != name && !live.contains(next) {
                            queue.push(next.clone());
                        }
                    }
                }
            }
        }
        Self { live_private: live }
    }

    fn record_item(
        name: String,
        is_root: bool,
        mut refs: BTreeSet<String>,
        root_refs: &mut BTreeSet<String>,
        private_edges: &mut BTreeMap<String, BTreeSet<String>>,
    ) {
        if is_root {
            root_refs.extend(refs);
        } else {
            refs.remove(&name);
            private_edges.entry(name).or_default().extend(refs);
        }
    }

    fn collect_items(
        items: &[Item],
        root_refs: &mut BTreeSet<String>,
        private_edges: &mut BTreeMap<String, BTreeSet<String>>,
        macro_defs: &mut BTreeMap<String, BTreeSet<String>>,
    ) {
        for item in items {
            match item {
                Item::Fn(f) if !is_cfg_test(&f.attrs) => {
                    let mut r = IdentRefs::default();
                    r.visit_block(&f.block);
                    let name = f.sig.ident.to_string();
                    let is_root = is_public_vis(&f.vis) || name == "main";
                    Self::record_item(name, is_root, r.refs, root_refs, private_edges);
                }
                Item::Const(c) if !is_cfg_test(&c.attrs) && c.ident != "_" => {
                    let mut r = IdentRefs::default();
                    r.visit_expr(&c.expr);
                    Self::record_item(
                        c.ident.to_string(),
                        is_public_vis(&c.vis),
                        r.refs,
                        root_refs,
                        private_edges,
                    );
                }
                Item::Static(s) if !is_cfg_test(&s.attrs) => {
                    let mut r = IdentRefs::default();
                    r.visit_expr(&s.expr);
                    Self::record_item(
                        s.ident.to_string(),
                        is_public_vis(&s.vis),
                        r.refs,
                        root_refs,
                        private_edges,
                    );
                }
                Item::Impl(imp) if !is_cfg_test(&imp.attrs) => {
                    let is_trait = imp.trait_.is_some();
                    for ii in &imp.items {
                        match ii {
                            ImplItem::Fn(m) if !is_cfg_test(&m.attrs) => {
                                let mut r = IdentRefs::default();
                                r.visit_block(&m.block);
                                Self::record_item(
                                    m.sig.ident.to_string(),
                                    is_trait || is_public_vis(&m.vis),
                                    r.refs,
                                    root_refs,
                                    private_edges,
                                );
                            }
                            ImplItem::Const(c) if !is_cfg_test(&c.attrs) && c.ident != "_" => {
                                let mut r = IdentRefs::default();
                                r.visit_expr(&c.expr);
                                Self::record_item(
                                    c.ident.to_string(),
                                    is_trait || is_public_vis(&c.vis),
                                    r.refs,
                                    root_refs,
                                    private_edges,
                                );
                            }
                            _ => {}
                        }
                    }
                }
                Item::Macro(m) if !is_cfg_test(&m.attrs) => {
                    let mut r = IdentRefs::default();
                    r.collect_tokens(m.mac.tokens.clone());
                    if m.mac.path.is_ident("macro_rules") {
                        if let Some(ident) = &m.ident {
                            macro_defs
                                .entry(ident.to_string())
                                .or_default()
                                .extend(r.refs);
                        }
                    } else {
                        if let Some(name) = path_last_ident(&m.mac.path) {
                            root_refs.insert(name);
                        }
                        root_refs.extend(r.refs);
                    }
                }
                Item::Mod(m) if !is_cfg_test(&m.attrs) => {
                    if let Some((_, inner)) = &m.content {
                        Self::collect_items(inner, root_refs, private_edges, macro_defs);
                    }
                }
                _ => {}
            }
        }
    }

    fn fn_is_live(&self, vis: &Visibility, ident: &syn::Ident) -> bool {
        let name = ident.to_string();
        is_public_vis(vis) || name == "main" || self.live_private.contains(&name)
    }

    fn item_is_live(&self, vis: &Visibility, ident: &syn::Ident) -> bool {
        ident != "_" && (is_public_vis(vis) || self.live_private.contains(&ident.to_string()))
    }
}

// ============================================================================
// Unified single-pass `syn::visit::Visit` scanner across fields, items, neutrals
// ============================================================================

const ITEM_SINGLE_KEY_HELPERS: &[&str] = &[
    "val_at",
    "int_at",
    "regen_at",
    "neg_regen_at",
    "armor_at",
    "odds_at",
    "bp_at",
    "bp_dec_at",
    "int",
    "byte",
    "odds",
    "ticks",
    "regen",
    "magic_resist",
    "armor_taken",
    "bp",
    "hundredths_bp",
    "armor",
];

const SCRIPT_DATA_METHODS: &[&str] = &[
    "int",
    "int_or",
    "ms",
    "lv",
    "lv_ms",
    "lv_per",
    "first",
    "try_first",
    "value",
    "find",
];

fn carried_bonus_key(variant: &str) -> Option<&'static str> {
    match variant {
        "Damage" => Some("bonus_damage"),
        "Armor" => Some("bonus_armor"),
        "AttackSpeed" => Some("bonus_attack_speed"),
        "Health" => Some("bonus_health"),
        "Mana" => Some("bonus_mana"),
        "HealthRegen" => Some("bonus_health_regen"),
        "ManaRegen" => Some("bonus_mana_regen"),
        "MagicResist" => Some("bonus_magical_armor"),
        "MoveSpeed" => Some("bonus_movement_speed"),
        "Evasion" => Some("bonus_evasion"),
        "SpellAmp" => Some("spell_amp"),
        "SpellLifesteal" => Some("spell_lifesteal"),
        "ManaRegenAmp" => Some("mana_regen_multiplier"),
        "AllStats" => Some("bonus_all_stats"),
        "Strength" => Some("bonus_strength"),
        "Agility" => Some("bonus_agility"),
        "Intelligence" => Some("bonus_intellect"),
        _ => None,
    }
}

#[derive(Default)]
struct CallStrArgCollector {
    args: BTreeMap<(String, usize), BTreeSet<String>>,
}

impl<'ast> Visit<'ast> for CallStrArgCollector {
    fn visit_item(&mut self, item: &'ast Item) {
        if let Some(attrs) = item_attrs(item)
            && is_cfg_test(attrs)
        {
            return;
        }
        visit::visit_item(self, item);
    }

    fn visit_expr_call(&mut self, ec: &'ast syn::ExprCall) {
        if let Expr::Path(ep) = &*ec.func
            && let Some(fn_name) = path_last_ident(&ep.path)
        {
            for (idx, arg) in ec.args.iter().enumerate() {
                for k in extract_str_literals(arg) {
                    self.args
                        .entry((fn_name.clone(), idx))
                        .or_default()
                        .insert(k);
                }
            }
        }
        visit::visit_expr_call(self, ec);
    }
}

#[derive(Default)]
struct WiredAll {
    struct_fields: BTreeSet<(StructKind, String)>,
    item_def_reads: BTreeSet<String>,
    item_data_passthroughs: BTreeSet<(String, String)>,
    item_values_direct: BTreeSet<(String, String)>,
    dynamic_item_keys: BTreeSet<String>,
    curio_base_keys: BTreeSet<String>,
    neutral_ability_values: BTreeSet<(String, String)>,
}

#[derive(Default)]
struct Scope {
    struct_kinds: BTreeMap<String, StructKind>,
    item_consts: BTreeMap<String, String>,
    neutral_rows: BTreeMap<String, String>,
    str_values: BTreeMap<String, BTreeSet<String>>,
    closure_tuple_def_idx: BTreeMap<String, usize>,
}

struct TableScanner<'a> {
    inv: &'a Inventory,
    wired: &'a mut WiredAll,
    live: &'a LiveItems,
    fn_returns: &'a BTreeMap<String, StructKind>,
    is_item_mechanics: bool,
    is_item_runtime_file: bool,
    is_ability_neutral: bool,
    scopes: Vec<Scope>,
    const_types: BTreeMap<String, StructKind>,
    fn_call_str_args: BTreeMap<(String, usize), BTreeSet<String>>,
    active_itemdef_field: Option<String>,
}

impl<'a> TableScanner<'a> {
    fn new(
        inv: &'a Inventory,
        wired: &'a mut WiredAll,
        live: &'a LiveItems,
        fn_returns: &'a BTreeMap<String, StructKind>,
        path: &Path,
    ) -> Self {
        let s = path.to_string_lossy();
        let is_item_mechanics = s.ends_with("crates/dotaoss_core/src/data/item_mechanics.rs");
        let is_ability_neutral = s.ends_with("crates/dotaoss_core/src/ability_neutral.rs");
        let is_item_runtime_file = is_item_mechanics
            || s.ends_with("crates/dotaoss_core/src/item.rs")
            || s.ends_with("crates/dotaoss_core/src/item_stats.rs")
            || s.ends_with("crates/dotaoss_sim/src/game/systems/gear.rs")
            || s.ends_with("crates/dotaoss_sim/src/game/systems/gear_clock.rs")
            || s.ends_with("crates/dotaoss_sim/src/game/systems/strike.rs")
            || s.contains("crates/dotaoss_sim/src/game/systems/item_runtime/");
        Self {
            inv,
            wired,
            live,
            fn_returns,
            is_item_mechanics,
            is_item_runtime_file,
            is_ability_neutral,
            scopes: vec![Scope::default()],
            const_types: BTreeMap::new(),
            fn_call_str_args: BTreeMap::new(),
            active_itemdef_field: None,
        }
    }

    fn scan_file(&mut self, file: &syn::File) {
        self.collect_const_types(&file.items);
        if self.is_item_mechanics {
            let mut collector = CallStrArgCollector::default();
            collector.visit_file(file);
            self.fn_call_str_args = collector.args;
        }
        self.visit_file(file);
    }

    fn collect_const_types(&mut self, items: &[Item]) {
        for item in items {
            match item {
                Item::Const(c) if !is_cfg_test(&c.attrs) => {
                    if let Some(kind) = type_to_struct_kind(&c.ty) {
                        self.const_types.insert(c.ident.to_string(), kind);
                    }
                }
                Item::Static(s) if !is_cfg_test(&s.attrs) => {
                    if let Some(kind) = type_to_struct_kind(&s.ty) {
                        self.const_types.insert(s.ident.to_string(), kind);
                    }
                }
                Item::Mod(m) if !is_cfg_test(&m.attrs) => {
                    if let Some((_, inner)) = &m.content {
                        self.collect_const_types(inner);
                    }
                }
                _ => {}
            }
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(Scope::default());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn top_scope(&mut self) -> &mut Scope {
        self.scopes.last_mut().expect("non-empty scope stack")
    }

    fn lookup_kind(&self, name: &str) -> Option<StructKind> {
        self.scopes
            .iter()
            .rev()
            .find_map(|sc| sc.struct_kinds.get(name).copied())
            .or_else(|| self.const_types.get(name).copied())
    }

    fn lookup_item_const(&self, name: &str) -> Option<String> {
        self.scopes
            .iter()
            .rev()
            .find_map(|sc| sc.item_consts.get(name).cloned())
    }

    fn lookup_neutral_row(&self, name: &str) -> Option<String> {
        self.scopes
            .iter()
            .rev()
            .find_map(|sc| sc.neutral_rows.get(name).cloned())
    }

    fn lookup_strs(&self, name: &str) -> Option<&BTreeSet<String>> {
        self.scopes
            .iter()
            .rev()
            .find_map(|sc| sc.str_values.get(name))
    }

    fn lookup_closure_tuple_def_idx(&self, name: &str) -> Option<usize> {
        self.scopes
            .iter()
            .rev()
            .find_map(|sc| sc.closure_tuple_def_idx.get(name).copied())
    }

    fn credit_field(&mut self, kind: StructKind, field: &str) {
        if kind == StructKind::ItemDef {
            self.wired.item_def_reads.insert(field.to_owned());
            return;
        }
        if kind == StructKind::ItemData
            && self.is_item_mechanics
            && let Some(dst_field) = self.active_itemdef_field.as_deref()
        {
            if self
                .inv
                .struct_fields
                .get(&StructKind::ItemData)
                .is_some_and(|set| set.contains(field))
            {
                self.wired
                    .item_data_passthroughs
                    .insert((field.to_owned(), dst_field.to_owned()));
            }
            return;
        }
        if self
            .inv
            .struct_fields
            .get(&kind)
            .is_some_and(|set| set.contains(field))
        {
            self.wired.struct_fields.insert((kind, field.to_owned()));
        }
    }

    fn credit_item_value(&mut self, item_const: &str, key: &str) {
        if !key.is_empty()
            && self
                .inv
                .item_values
                .get(item_const)
                .is_some_and(|keys| keys.contains(key))
        {
            self.wired
                .item_values_direct
                .insert((item_const.to_owned(), key.to_owned()));
        }
    }

    fn credit_neutral_value(&mut self, row: &str, key: &str) {
        if self
            .inv
            .neutral_ability_values
            .get(row)
            .is_some_and(|keys| keys.contains(key))
        {
            self.wired
                .neutral_ability_values
                .insert((row.to_owned(), key.to_owned()));
        }
    }

    fn bind_pat(&mut self, pat: &Pat, kind: Option<StructKind>) {
        match pat {
            Pat::Ident(pi) => {
                if let Some(k) = kind {
                    self.top_scope()
                        .struct_kinds
                        .insert(pi.ident.to_string(), k);
                }
                if let Some((_, sub)) = &pi.subpat {
                    self.bind_pat(sub, kind);
                }
            }
            Pat::Type(pt) => self.bind_pat(&pt.pat, type_to_struct_kind(&pt.ty).or(kind)),
            Pat::Reference(pr) => self.bind_pat(&pr.pat, kind),
            Pat::Paren(pp) => self.bind_pat(&pp.pat, kind),
            Pat::TupleStruct(pts) => {
                for elem in &pts.elems {
                    self.bind_pat(elem, kind);
                }
            }
            Pat::Struct(ps) => {
                let struct_kind = path_last_ident(&ps.path)
                    .as_deref()
                    .and_then(StructKind::from_name)
                    .or(kind);
                for fp in &ps.fields {
                    if let (Some(sk), Member::Named(id)) = (struct_kind, &fp.member)
                        && !pat_is_wildcard(&fp.pat)
                    {
                        self.credit_field(sk, &id.to_string());
                    }
                    self.bind_pat(&fp.pat, None);
                }
            }
            Pat::Or(po) => {
                for case in &po.cases {
                    self.bind_pat(case, kind);
                }
            }
            _ => {}
        }
    }

    fn infer_expr(&self, expr: &Expr) -> Option<StructKind> {
        match expr {
            Expr::Path(ep) => {
                let name = path_last_ident(&ep.path)?;
                if name.starts_with("ITEM_") && self.inv.item_values.contains_key(&name) {
                    return Some(StructKind::ItemData);
                }
                if name.starts_with("NPC_DOTA_HERO_") {
                    return Some(StructKind::HeroData);
                }
                if name.starts_with("NPC_DOTA_NEUTRAL_") || name == "UNIT_ROWS" {
                    return Some(StructKind::NeutralUnitData);
                }
                if self.inv.ability_rows.contains(&name)
                    || matches!(
                        name.as_str(),
                        "CAST_ROWS" | "SHARED_TALENT_ROWS" | "IMPORTED_ROWS"
                    )
                {
                    return Some(StructKind::AbilityData);
                }
                if name
                    .strip_suffix("_V")
                    .is_some_and(|base| self.inv.ability_rows.contains(base))
                {
                    return Some(StructKind::AbilityValuesStruct);
                }
                if matches!(name.as_str(), "ITEMS" | "ITEM_DEFS" | "PLAIN") {
                    return Some(StructKind::ItemDef);
                }
                if ep.path.segments.len() == 1 {
                    return self.lookup_kind(&name);
                }
                self.const_types.get(&name).copied()
            }
            Expr::Reference(er) => self.infer_expr(&er.expr),
            Expr::Unary(eu) => self.infer_expr(&eu.expr),
            Expr::Paren(ep) => self.infer_expr(&ep.expr),
            Expr::Group(eg) => self.infer_expr(&eg.expr),
            Expr::Try(et) => self.infer_expr(&et.expr),
            Expr::Index(ei) => {
                if let Expr::Field(ef) = &*ei.expr
                    && matches!(&ef.member, Member::Named(id) if id == "values")
                    && self.infer_expr(&ef.base) == Some(StructKind::AbilityData)
                {
                    return Some(StructKind::AbilityValue);
                }
                self.infer_expr(&ei.expr)
            }
            Expr::Field(ef) => {
                let Member::Named(id) = &ef.member else {
                    return None;
                };
                let base_kind = self.infer_expr(&ef.base);
                if base_kind == Some(StructKind::AbilityValuesStruct) {
                    return Some(StructKind::Lv);
                }
                match (base_kind, id.to_string().as_str()) {
                    (Some(StructKind::ItemData | StructKind::ItemDef), "limits") => {
                        Some(StructKind::ItemLimits)
                    }
                    (Some(StructKind::Lv), "value") => Some(StructKind::AbilityValue),
                    (Some(StructKind::ItemData), "stock") => Some(StructKind::StockData),
                    (Some(StructKind::AbilityData), "values") => Some(StructKind::AbilityValue),
                    _ => None,
                }
            }
            Expr::Call(ec) => {
                let Expr::Path(ep) = &*ec.func else {
                    return None;
                };
                let name = path_last_ident(&ep.path)?;
                match name.as_str() {
                    "hero_data" => Some(StructKind::HeroData),
                    "ability_data" => Some(StructKind::AbilityData),
                    "item_def" | "item_def_by_key" | "item_def_by_id" => Some(StructKind::ItemDef),
                    "Some" | "Ok" => ec.args.first().and_then(|arg| self.infer_expr(arg)),
                    other => self.fn_returns.get(other).copied(),
                }
            }
            Expr::MethodCall(mc) => {
                let m = mc.method.to_string();
                if matches!(m.as_str(), "value" | "find")
                    && self.infer_expr(&mc.receiver) == Some(StructKind::AbilityData)
                {
                    return Some(StructKind::AbilityValue);
                }
                if let Some(&ret) = self.fn_returns.get(&m) {
                    return Some(ret);
                }
                if matches!(m.as_str(), "and_then" | "map")
                    && let Some(arg) = mc.args.first()
                {
                    match arg {
                        Expr::Path(ep) => {
                            if let Some(name) = path_last_ident(&ep.path) {
                                if matches!(
                                    name.as_str(),
                                    "item_def" | "item_def_by_key" | "item_def_by_id"
                                ) {
                                    return Some(StructKind::ItemDef);
                                }
                                if let Some(&ret) = self.fn_returns.get(&name) {
                                    return Some(ret);
                                }
                            }
                        }
                        Expr::Closure(cl) => {
                            if let Some(kind) = self.infer_expr(&cl.body) {
                                return Some(kind);
                            }
                        }
                        _ => {}
                    }
                }
                if matches!(
                    m.as_str(),
                    "iter"
                        | "into_iter"
                        | "copied"
                        | "cloned"
                        | "as_ref"
                        | "unwrap"
                        | "expect"
                        | "first"
                        | "last"
                        | "get"
                        | "find"
                        | "filter"
                ) {
                    return self.infer_expr(&mc.receiver);
                }
                None
            }
            _ => None,
        }
    }

    fn resolve_item_const(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::Reference(er) => self.resolve_item_const(&er.expr),
            Expr::Paren(ep) => self.resolve_item_const(&ep.expr),
            Expr::Path(ep) => {
                let name = path_last_ident(&ep.path)?;
                if name.starts_with("ITEM_") && self.inv.item_values.contains_key(&name) {
                    return Some(name);
                }
                (ep.path.segments.len() == 1)
                    .then(|| self.lookup_item_const(&name))
                    .flatten()
            }
            _ => None,
        }
    }

    fn resolve_neutral_row(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::Reference(er) => self.resolve_neutral_row(&er.expr),
            Expr::Paren(ep) => self.resolve_neutral_row(&ep.expr),
            Expr::Path(ep) => {
                let name = path_last_ident(&ep.path)?;
                if self.inv.neutral_ability_values.contains_key(&name) {
                    return Some(name);
                }
                (ep.path.segments.len() == 1)
                    .then(|| self.lookup_neutral_row(&name))
                    .flatten()
            }
            _ => None,
        }
    }

    fn resolve_keys_expr(&self, expr: &Expr) -> BTreeSet<String> {
        let direct = extract_str_literals(expr);
        if !direct.is_empty() {
            return direct;
        }
        if let Expr::Path(ep) = expr
            && ep.path.segments.len() == 1
            && let Some(id) = path_last_ident(&ep.path)
            && let Some(bound) = self.lookup_strs(&id)
        {
            return bound.clone();
        }
        BTreeSet::new()
    }

    fn closure_returns_item_def_tuple_idx(&self, cl: &syn::ExprClosure) -> Option<usize> {
        let mut local_defs = BTreeSet::new();
        let tail = match &*cl.body {
            Expr::Block(eb) => {
                for stmt in &eb.block.stmts {
                    if let Stmt::Local(l) = stmt
                        && let Some(init) = &l.init
                        && self.infer_expr(&init.expr) == Some(StructKind::ItemDef)
                        && let Pat::Ident(pi) = &l.pat
                    {
                        local_defs.insert(pi.ident.to_string());
                    }
                }
                match eb.block.stmts.last() {
                    Some(Stmt::Expr(e, None)) => e,
                    _ => return None,
                }
            }
            other => other,
        };
        let tuple_expr = match tail {
            Expr::Tuple(et) => et,
            Expr::MethodCall(mc) if mc.method == "then_some" => match mc.args.first() {
                Some(Expr::Tuple(et)) => et,
                _ => return None,
            },
            Expr::Call(ec) => match ec.args.first() {
                Some(Expr::Tuple(et)) => et,
                _ => return None,
            },
            _ => return None,
        };
        tuple_expr.elems.iter().enumerate().find_map(|(idx, elem)| {
            let is_def = self.infer_expr(elem) == Some(StructKind::ItemDef)
                || matches!(elem, Expr::Path(ep) if ep.path.segments.len() == 1
                    && path_last_ident(&ep.path).is_some_and(|id| local_defs.contains(&id)));
            is_def.then_some(idx)
        })
    }

    fn credit_item_helper(
        &mut self,
        fn_name: &str,
        item_const: &str,
        args: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
    ) {
        if ITEM_SINGLE_KEY_HELPERS.contains(&fn_name) {
            if let Some(arg) = args.get(1) {
                for k in self.resolve_keys_expr(arg) {
                    self.credit_item_value(item_const, &k);
                }
            }
            return;
        }
        match fn_name {
            "mend" | "bracer_kin" => {
                for idx in [2, 3] {
                    if let Some(arg) = args.get(idx) {
                        for k in self.resolve_keys_expr(arg) {
                            self.credit_item_value(item_const, &k);
                        }
                    }
                }
            }
            "attrs" => {
                for idx in [1, 2, 3] {
                    if let Some(arg) = args.get(idx) {
                        for k in self.resolve_keys_expr(arg) {
                            self.credit_item_value(item_const, &k);
                        }
                    }
                }
            }
            "attrs_all" => {
                for k in ["bonus_strength", "bonus_agility", "bonus_intellect"] {
                    self.credit_item_value(item_const, k);
                }
            }
            "crit" => {
                for k in ["crit_chance", "crit_multiplier"] {
                    self.credit_item_value(item_const, k);
                }
            }
            "bash" => {
                if let Some(arg) = args.get(1) {
                    for k in self.resolve_keys_expr(arg) {
                        self.credit_item_value(item_const, &k);
                    }
                }
                for k in ["bonus_chance_damage", "bash_duration"] {
                    self.credit_item_value(item_const, k);
                }
            }
            "block" => {
                self.credit_item_value(item_const, "block_chance");
                if let Some(arg) = args.get(1) {
                    for k in self.resolve_keys_expr(arg) {
                        self.credit_item_value(item_const, &k);
                    }
                }
            }
            "blink" => {
                for k in ["blink_damage_cooldown", "blink_range"] {
                    self.credit_item_value(item_const, k);
                }
            }
            "mana_break" => {
                for k in [
                    "bonus_agility",
                    "bonus_intellect",
                    "feedback_mana_burn",
                    "damage_per_burn",
                ] {
                    self.credit_item_value(item_const, k);
                }
            }
            "dagon" => {
                for k in [
                    "bonus_all_stats",
                    "bonus_health",
                    "bonus_mana",
                    "cast_range_bonus",
                    "damage",
                ] {
                    self.credit_item_value(item_const, k);
                }
            }
            "lotus" => self.credit_item_value(item_const, "replenish_amount"),
            "simple" => {
                if let Some(Expr::Path(ep)) = args.get(1)
                    && let Some(variant) = path_last_ident(&ep.path)
                    && let Some(key) = carried_bonus_key(&variant)
                {
                    self.credit_item_value(item_const, key);
                }
            }
            "bonuses" | "passive" => {
                if let Some(Expr::Reference(er)) = args.get(1)
                    && let Expr::Array(arr) = &*er.expr
                {
                    for elem in &arr.elems {
                        if let Expr::Path(ep) = elem
                            && let Some(variant) = path_last_ident(&ep.path)
                            && let Some(key) = carried_bonus_key(&variant)
                        {
                            self.credit_item_value(item_const, key);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_neutral_macro(&mut self, mac_name: &str, tokens: TokenStream) {
        if !matches!(
            mac_name,
            "ab" | "passive_ab" | "uncast_ab" | "cast_ab" | "allies_aura"
        ) {
            return;
        }
        let args = split_top_level_commas(tokens);
        let Some(row) = args.get(1).and_then(|ts| last_ident_in_tokens(ts)) else {
            return;
        };
        if !self.inv.neutral_ability_values.contains_key(&row) {
            return;
        }
        self.credit_neutral_value(&row, "AbilityCastAnimationSlot");
        self.credit_neutral_value(&row, "IsBreakable");
        match mac_name {
            "uncast_ab" => {
                for k in [
                    "AbilityCastRange",
                    "AbilityManaCost",
                    "AbilityCooldown",
                    "AbilityCastPoint",
                    "AbilityCastBackswing",
                ] {
                    self.credit_neutral_value(&row, k);
                }
            }
            "cast_ab" => {
                for k in [
                    "AbilityCastRange",
                    "AbilityManaCost",
                    "AbilityCooldown",
                    "AbilityCastPoint",
                    "AbilityCastBackswing",
                    "neutral_chance_to_cast",
                    "neutral_cast_attempt_cooldown",
                ] {
                    self.credit_neutral_value(&row, k);
                }
            }
            "allies_aura" => {
                self.credit_neutral_value(&row, "radius");
                self.credit_neutral_value(&row, "IsBreakable");
                if let Some(key_ts) = args.get(5)
                    && let Some(k) = first_str_in_tokens(key_ts)
                {
                    self.credit_neutral_value(&row, &k);
                }
            }
            _ => {}
        }
        for arg in args.iter().skip(2) {
            self.scan_d_tokens(&row, arg);
        }
    }

    fn scan_d_tokens(&mut self, row: &str, trees: &[TokenTree]) {
        let mut i = 0;
        while i < trees.len() {
            match &trees[i] {
                TokenTree::Ident(id)
                    if id == "D"
                        && matches!(trees.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == '.') =>
                {
                    if let Some(TokenTree::Ident(method)) = trees.get(i + 2)
                        && let Some(TokenTree::Group(call)) = trees.get(i + 3)
                        && call.delimiter() == Delimiter::Parenthesis
                    {
                        let m = method.to_string();
                        if m == "breakable" {
                            self.credit_neutral_value(row, "IsBreakable");
                        } else if SCRIPT_DATA_METHODS.contains(&m.as_str()) {
                            let inner: Vec<TokenTree> = call.stream().into_iter().collect();
                            if let Some(k) = first_str_in_tokens(&inner) {
                                self.credit_neutral_value(row, &k);
                            }
                        }
                    }
                }
                TokenTree::Ident(mac) if matches!(trees.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == '!') => {
                    if let Some(TokenTree::Group(g)) = trees.get(i + 2) {
                        let m = mac.to_string();
                        let inner_args = split_top_level_commas(g.stream());
                        let starts_with_d = inner_args.first().is_some_and(
                            |a| matches!(a.as_slice(), [TokenTree::Ident(d)] if d == "D"),
                        );
                        if starts_with_d {
                            if matches!(m.as_str(), "whole_levels" | "tick_levels") {
                                if let Some(key_ts) = inner_args.get(1)
                                    && let Some(k) = first_str_in_tokens(key_ts)
                                {
                                    self.credit_neutral_value(row, &k);
                                }
                            } else if m == "cast_of" {
                                for k in [
                                    "AbilityManaCost",
                                    "AbilityCooldown",
                                    "AbilityCastPoint",
                                    "AbilityCastBackswing",
                                ] {
                                    self.credit_neutral_value(row, k);
                                }
                                if inner_args.len() == 3 {
                                    self.credit_neutral_value(row, "AbilityCastRange");
                                }
                            }
                        }
                        for sub in &inner_args {
                            self.scan_d_tokens(row, sub);
                        }
                        i += 3;
                        continue;
                    }
                }
                TokenTree::Ident(fn_id) if fn_id == "allies" || fn_id == "script_chance" => {
                    if let Some(TokenTree::Group(g)) = trees.get(i + 1)
                        && g.delimiter() == Delimiter::Parenthesis
                    {
                        let inner_args = split_top_level_commas(g.stream());
                        let starts_with_d = inner_args.first().is_some_and(
                            |a| matches!(a.as_slice(), [TokenTree::Ident(d)] if d == "D"),
                        );
                        if starts_with_d {
                            if fn_id == "allies" {
                                self.credit_neutral_value(row, "radius");
                                self.credit_neutral_value(row, "IsBreakable");
                            } else {
                                self.credit_neutral_value(row, "neutral_chance_to_cast");
                                self.credit_neutral_value(row, "neutral_cast_attempt_cooldown");
                            }
                        }
                        for sub in &inner_args {
                            self.scan_d_tokens(row, sub);
                        }
                        i += 2;
                        continue;
                    }
                }
                TokenTree::Group(g) => {
                    let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                    self.scan_d_tokens(row, &inner);
                }
                _ => {}
            }
            i += 1;
        }
    }

    fn visit_cond(&mut self, expr: &Expr) {
        if let Expr::Binary(eb) = expr
            && matches!(eb.op, syn::BinOp::And(_))
        {
            self.visit_cond(&eb.left);
            self.visit_cond(&eb.right);
            return;
        }
        self.visit_expr(expr);
    }

    fn scan_macro_tokens(&mut self, tokens: TokenStream) {
        if let Ok(expr) = syn::parse2::<Expr>(tokens.clone()) {
            self.visit_expr(&expr);
            return;
        }
        for chunk in split_top_level_commas(tokens) {
            let stream: TokenStream = chunk.into_iter().collect();
            if let Ok(expr) = syn::parse2::<Expr>(stream) {
                self.visit_expr(&expr);
            }
        }
    }
}

impl<'ast> Visit<'ast> for TableScanner<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        match item {
            Item::Fn(f) if !is_cfg_test(&f.attrs) && self.live.fn_is_live(&f.vis, &f.sig.ident) => {
                self.push_scope();
                let fn_name = f.sig.ident.to_string();
                for (idx, input) in f.sig.inputs.iter().enumerate() {
                    if let syn::FnArg::Typed(pt) = input {
                        if let Some(kind) = type_to_struct_kind(&pt.ty) {
                            self.bind_pat(&pt.pat, Some(kind));
                        }
                        if let Pat::Ident(pi) = &*pt.pat
                            && let Some(vals) =
                                self.fn_call_str_args.get(&(fn_name.clone(), idx)).cloned()
                        {
                            self.top_scope()
                                .str_values
                                .insert(pi.ident.to_string(), vals);
                        }
                    }
                }
                self.visit_block(&f.block);
                self.pop_scope();
            }
            Item::Impl(imp) if !is_cfg_test(&imp.attrs) => {
                let is_trait = imp.trait_.is_some();
                let self_kind = type_to_struct_kind(&imp.self_ty);
                for ii in &imp.items {
                    match ii {
                        ImplItem::Fn(m)
                            if !is_cfg_test(&m.attrs)
                                && (is_trait || self.live.fn_is_live(&m.vis, &m.sig.ident)) =>
                        {
                            self.push_scope();
                            if let Some(sk) = self_kind {
                                self.top_scope().struct_kinds.insert("self".to_owned(), sk);
                            }
                            for input in &m.sig.inputs {
                                if let syn::FnArg::Typed(pt) = input
                                    && let Some(kind) = type_to_struct_kind(&pt.ty)
                                {
                                    self.bind_pat(&pt.pat, Some(kind));
                                }
                            }
                            self.visit_block(&m.block);
                            self.pop_scope();
                        }
                        ImplItem::Const(c)
                            if !is_cfg_test(&c.attrs)
                                && (is_trait || self.live.item_is_live(&c.vis, &c.ident)) =>
                        {
                            self.visit_expr(&c.expr);
                        }
                        _ => {}
                    }
                }
            }
            Item::Const(c)
                if !is_cfg_test(&c.attrs) && self.live.item_is_live(&c.vis, &c.ident) =>
            {
                self.visit_expr(&c.expr);
            }
            Item::Static(s)
                if !is_cfg_test(&s.attrs) && self.live.item_is_live(&s.vis, &s.ident) =>
            {
                self.visit_expr(&s.expr);
            }
            Item::Mod(m) if !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    for sub in inner {
                        self.visit_item(sub);
                    }
                }
            }
            _ => {}
        }
    }

    fn visit_block(&mut self, block: &'ast Block) {
        self.push_scope();
        for stmt in &block.stmts {
            self.visit_stmt(stmt);
        }
        self.pop_scope();
    }

    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        match stmt {
            Stmt::Local(local) => self.visit_local(local),
            Stmt::Item(item) => self.visit_item(item),
            Stmt::Expr(expr, semi) => {
                if semi.is_some() && is_discarded_field_expr(expr) {
                    return;
                }
                self.visit_expr(expr);
            }
            Stmt::Macro(m) => {
                if !is_cfg_test(&m.attrs) && !is_assert_macro(&m.mac.path) {
                    self.scan_macro_tokens(m.mac.tokens.clone());
                }
            }
        }
    }

    fn visit_local(&mut self, local: &'ast Local) {
        if is_cfg_test(&local.attrs) {
            return;
        }
        let mut inferred = pat_type_kind(&local.pat);
        if let Some(init) = &local.init {
            if pat_is_wildcard(&local.pat) && is_discarded_field_expr(&init.expr) {
                return;
            }
            self.visit_expr(&init.expr);
            if let (Pat::Tuple(pt), Expr::Tuple(et)) = (&local.pat, &*init.expr) {
                for (p, e) in pt.elems.iter().zip(et.elems.iter()) {
                    let k = pat_type_kind(p).or_else(|| self.infer_expr(e));
                    self.bind_pat(p, k);
                }
                if let Some((_, diverge)) = &init.diverge {
                    self.visit_expr(diverge);
                }
                return;
            }
            if let Pat::Tuple(pt) = &local.pat {
                let call_expr = match &*init.expr {
                    Expr::Try(et) => &*et.expr,
                    other => other,
                };
                if let Expr::Call(ec) = call_expr
                    && let Expr::Path(ep) = &*ec.func
                    && let Some(name) = path_last_ident(&ep.path)
                    && let Some(idx) = self.lookup_closure_tuple_def_idx(&name)
                    && let Some(p) = pt.elems.get(idx)
                {
                    self.bind_pat(p, Some(StructKind::ItemDef));
                }
            }
            if inferred.is_none() {
                inferred = self.infer_expr(&init.expr);
            }
            if let Pat::Ident(pi) = &local.pat {
                let ident = pi.ident.to_string();
                if let Expr::Closure(cl) = &*init.expr
                    && let Some(idx) = self.closure_returns_item_def_tuple_idx(cl)
                {
                    self.top_scope()
                        .closure_tuple_def_idx
                        .insert(ident.clone(), idx);
                }
                if let Some(ic) = self.resolve_item_const(&init.expr) {
                    self.top_scope().item_consts.insert(ident.clone(), ic);
                }
                if let Some(row) = self.resolve_neutral_row(&init.expr) {
                    self.top_scope().neutral_rows.insert(ident.clone(), row);
                }
                let strs = self.resolve_keys_expr(&init.expr);
                if !strs.is_empty() {
                    self.top_scope().str_values.insert(ident, strs);
                }
            }
            if let Some((_, diverge)) = &init.diverge {
                self.visit_expr(diverge);
            }
        }
        self.bind_pat(&local.pat, inferred);
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        match expr {
            Expr::Field(ef) => {
                if let (Some(kind), Member::Named(id)) = (self.infer_expr(&ef.base), &ef.member) {
                    self.credit_field(kind, &id.to_string());
                }
                self.visit_expr(&ef.base);
            }
            Expr::Assign(ea) => {
                if let Expr::Field(ef) = &*ea.left {
                    self.visit_expr(&ef.base);
                } else {
                    self.visit_expr(&ea.left);
                }
                self.visit_expr(&ea.right);
            }
            Expr::Struct(es)
                if self.is_item_mechanics
                    && path_last_ident(&es.path).as_deref() == Some("ItemDef") =>
            {
                for fv in &es.fields {
                    let prev = if let Member::Named(dst) = &fv.member {
                        self.active_itemdef_field.replace(dst.to_string())
                    } else {
                        self.active_itemdef_field.take()
                    };
                    self.visit_expr(&fv.expr);
                    self.active_itemdef_field = prev;
                }
                if let Some(rest) = &es.rest {
                    self.visit_expr(rest);
                }
            }
            Expr::MethodCall(mc) => {
                let method = mc.method.to_string();
                let recv_kind = self.infer_expr(&mc.receiver);
                if let Some(kind) = recv_kind {
                    match (kind, method.as_str()) {
                        (StructKind::ItemLimits, "stash") => {
                            self.credit_field(StructKind::ItemLimits, "backpack");
                            self.credit_field(StructKind::ItemLimits, "droppable");
                        }
                        (StructKind::ItemData, "value" | "first") => {
                            self.credit_field(StructKind::ItemData, "values");
                        }
                        (StructKind::ItemData, "widened") => {
                            self.credit_field(StructKind::ItemData, "aoe");
                        }
                        (StructKind::ItemData, "potent") => {
                            self.credit_field(StructKind::ItemData, "potency");
                        }
                        (StructKind::AbilityData, "value" | "find") => {
                            self.credit_field(StructKind::AbilityData, "values");
                        }
                        (
                            StructKind::AbilityValue,
                            "at" | "ranks" | "first" | "ints" | "ticks" | "ticks_at" | "fixeds",
                        ) => {
                            self.credit_field(StructKind::AbilityValue, "levels");
                        }
                        (StructKind::AbilityValue, "talented" | "talented_at_rank") => {
                            self.credit_field(StructKind::AbilityValue, "levels");
                            self.credit_field(StructKind::AbilityValue, "bonuses");
                        }
                        (StructKind::AbilityValue, "bonus") => {
                            self.credit_field(StructKind::AbilityValue, "bonuses");
                        }
                        _ => {}
                    }
                }
                if let Some(item_const) = self.resolve_item_const(&mc.receiver) {
                    if matches!(method.as_str(), "first" | "value" | "widened" | "potent")
                        && let Some(arg) = mc.args.first()
                    {
                        for k in self.resolve_keys_expr(arg) {
                            self.credit_item_value(&item_const, &k);
                        }
                    }
                } else if recv_kind == Some(StructKind::ItemDef) {
                    match method.as_str() {
                        "value_int" | "value_ticks" => {
                            if let Some(arg) = mc.args.first() {
                                for k in self.resolve_keys_expr(arg) {
                                    self.wired.dynamic_item_keys.insert(k);
                                }
                            }
                        }
                        "curio_scaled" | "curio_value" => {
                            if let Some(arg) = mc.args.first() {
                                for k in self.resolve_keys_expr(arg) {
                                    self.wired.curio_base_keys.insert(k);
                                }
                            }
                        }
                        "curio_value_bp" => {
                            if let Some(arg) = mc.args.first() {
                                for k in self.resolve_keys_expr(arg) {
                                    self.wired.curio_base_keys.insert(k.clone());
                                    self.wired.dynamic_item_keys.insert(k);
                                }
                            }
                        }
                        "value" if self.is_item_runtime_file => {
                            if let Some(arg) = mc.args.first() {
                                for k in self.resolve_keys_expr(arg) {
                                    self.wired.dynamic_item_keys.insert(k);
                                }
                            }
                        }
                        _ => {}
                    }
                } else if self.is_item_runtime_file
                    && matches!(method.as_str(), "neutral_value" | "neutral_ticks")
                    && let Some(arg) = mc.args.get(2)
                {
                    for k in self.resolve_keys_expr(arg) {
                        self.wired.curio_base_keys.insert(k.clone());
                        self.wired.dynamic_item_keys.insert(k);
                    }
                }
                if let Some(row) = self.resolve_neutral_row(&mc.receiver) {
                    if method == "breakable" {
                        self.credit_neutral_value(&row, "IsBreakable");
                    } else if SCRIPT_DATA_METHODS.contains(&method.as_str())
                        && let Some(arg) = mc.args.first()
                    {
                        for k in extract_str_literals(arg) {
                            self.credit_neutral_value(&row, &k);
                        }
                    }
                }
                self.visit_expr(&mc.receiver);
                let zip_kinds = match &*mc.receiver {
                    Expr::MethodCall(inner) if inner.method == "zip" => {
                        let a = self.infer_expr(&inner.receiver);
                        let b = inner.args.first().and_then(|arg| self.infer_expr(arg));
                        Some((a, b))
                    }
                    _ => None,
                };
                for arg in &mc.args {
                    if let Expr::Closure(cl) = arg {
                        self.push_scope();
                        for input in &cl.inputs {
                            if let (Pat::Tuple(pt), Some((ka, kb))) = (input, zip_kinds) {
                                if let Some(p0) = pt.elems.first() {
                                    self.bind_pat(p0, pat_type_kind(p0).or(ka));
                                }
                                if let Some(p1) = pt.elems.get(1) {
                                    self.bind_pat(p1, pat_type_kind(p1).or(kb));
                                }
                            } else {
                                let param_kind = pat_type_kind(input).or(recv_kind);
                                self.bind_pat(input, param_kind);
                            }
                        }
                        self.visit_expr(&cl.body);
                        self.pop_scope();
                    } else {
                        self.visit_expr(arg);
                    }
                }
            }
            Expr::Call(ec) => {
                if let Expr::Path(ep) = &*ec.func
                    && let Some(fn_name) = path_last_ident(&ep.path)
                {
                    if fn_name == "scale"
                        && self.is_item_runtime_file
                        && let Some(arg) = ec.args.first()
                    {
                        for k in self.resolve_keys_expr(arg) {
                            self.wired.curio_base_keys.insert(k);
                        }
                    }
                    if let Some(first) = ec.args.first()
                        && let Some(item_const) = self.resolve_item_const(first)
                    {
                        self.credit_item_helper(&fn_name, &item_const, &ec.args);
                    }
                }
                visit::visit_expr_call(self, ec);
            }
            Expr::If(ei) => {
                self.push_scope();
                self.visit_cond(&ei.cond);
                self.visit_block(&ei.then_branch);
                self.pop_scope();
                if let Some((_, else_br)) = &ei.else_branch {
                    self.visit_expr(else_br);
                }
            }
            Expr::While(ew) => {
                self.push_scope();
                self.visit_cond(&ew.cond);
                self.visit_block(&ew.body);
                self.pop_scope();
            }
            Expr::ForLoop(ef) => {
                self.visit_expr(&ef.expr);
                let elem_kind = self.infer_expr(&ef.expr);
                self.push_scope();
                self.bind_pat(&ef.pat, elem_kind);
                self.visit_block(&ef.body);
                self.pop_scope();
            }
            Expr::Match(em) => {
                self.visit_expr(&em.expr);
                let scrut_kind = self.infer_expr(&em.expr);
                for arm in &em.arms {
                    if is_cfg_test(&arm.attrs) {
                        continue;
                    }
                    self.push_scope();
                    self.bind_pat(&arm.pat, scrut_kind);
                    if let Some((_, guard)) = &arm.guard {
                        self.visit_expr(guard);
                    }
                    self.visit_expr(&arm.body);
                    self.pop_scope();
                }
            }
            Expr::Closure(cl) => {
                self.push_scope();
                for input in &cl.inputs {
                    self.bind_pat(input, pat_type_kind(input));
                }
                self.visit_expr(&cl.body);
                self.pop_scope();
            }
            Expr::Let(el) => {
                self.visit_expr(&el.expr);
                let kind = self.infer_expr(&el.expr);
                self.bind_pat(&el.pat, kind);
            }
            Expr::Macro(em) => {
                if self.is_ability_neutral
                    && let Some(mac_name) = path_last_ident(&em.mac.path)
                {
                    self.handle_neutral_macro(&mac_name, em.mac.tokens.clone());
                } else if !is_assert_macro(&em.mac.path) {
                    self.scan_macro_tokens(em.mac.tokens.clone());
                }
            }
            _ => visit::visit_expr(self, expr),
        }
    }
}

fn extract_str_literals(expr: &Expr) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    match expr {
        Expr::Lit(el) => {
            if let syn::Lit::Str(s) = &el.lit {
                out.insert(s.value());
            }
        }
        Expr::Paren(ep) => out.extend(extract_str_literals(&ep.expr)),
        Expr::Group(eg) => out.extend(extract_str_literals(&eg.expr)),
        Expr::Reference(er) => out.extend(extract_str_literals(&er.expr)),
        Expr::If(ei) => {
            if let Some(Stmt::Expr(e, None)) = ei.then_branch.stmts.last() {
                out.extend(extract_str_literals(e));
            }
            if let Some((_, eb)) = &ei.else_branch {
                out.extend(extract_str_literals(eb));
            }
        }
        Expr::Block(eb) => {
            if let Some(Stmt::Expr(e, None)) = eb.block.stmts.last() {
                out.extend(extract_str_literals(e));
            }
        }
        Expr::Match(em) => {
            for arm in &em.arms {
                out.extend(extract_str_literals(&arm.body));
            }
        }
        _ => {}
    }
    out
}

fn split_top_level_commas(stream: TokenStream) -> Vec<Vec<TokenTree>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for tt in stream {
        if matches!(&tt, TokenTree::Punct(p) if p.as_char() == ',') {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(tt);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn last_ident_in_tokens(trees: &[TokenTree]) -> Option<String> {
    trees.iter().rev().find_map(|tt| match tt {
        TokenTree::Ident(id) => Some(id.to_string()),
        _ => None,
    })
}

fn first_str_in_tokens(trees: &[TokenTree]) -> Option<String> {
    trees.iter().find_map(|tt| match tt {
        TokenTree::Literal(lit) => syn::parse_str::<syn::LitStr>(&lit.to_string())
            .ok()
            .map(|s| s.value()),
        _ => None,
    })
}

// ============================================================================
// Computing unwired + key-only entries across all 7 sections + git-base gate
// ============================================================================

type SectionMap = BTreeMap<String, BTreeSet<String>>;

const SECTIONS: [&str; 7] = [
    "item_fields",
    "hero_fields",
    "ability_fields",
    "neutral_fields",
    "item_values",
    "item_values_key_only",
    "neutral_ability_values",
];

fn is_grouped_section(sec: &str) -> bool {
    matches!(
        sec,
        "item_values" | "item_values_key_only" | "neutral_ability_values"
    )
}

fn collect_all_fn_returns(items: &[Item], out: &mut BTreeMap<String, StructKind>) {
    for item in items {
        match item {
            Item::Fn(f) if !is_cfg_test(&f.attrs) => {
                if let syn::ReturnType::Type(_, ty) = &f.sig.output
                    && let Some(kind) = type_to_struct_kind(ty)
                {
                    out.insert(f.sig.ident.to_string(), kind);
                }
            }
            Item::Impl(imp) if !is_cfg_test(&imp.attrs) => {
                for ii in &imp.items {
                    if let ImplItem::Fn(m) = ii
                        && !is_cfg_test(&m.attrs)
                        && let syn::ReturnType::Type(_, ty) = &m.sig.output
                        && let Some(kind) = type_to_struct_kind(ty)
                    {
                        out.insert(m.sig.ident.to_string(), kind);
                    }
                }
            }
            Item::Mod(m) if !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    collect_all_fn_returns(inner, out);
                }
            }
            _ => {}
        }
    }
}

fn unwired_tables_with(overrides: &BTreeMap<PathBuf, String>) -> SectionMap {
    let inv = load_inventory(overrides);
    let sources = production_sources(overrides);
    let parsed: Vec<(&PathBuf, syn::File)> = sources
        .iter()
        .map(|(path, text)| {
            let file = syn::parse_file(text).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            (path, file)
        })
        .collect();
    let mut fn_returns = BTreeMap::new();
    for (_, file) in &parsed {
        collect_all_fn_returns(&file.items, &mut fn_returns);
    }

    let mut wired = WiredAll::default();
    for (path, file) in &parsed {
        let live = LiveItems::of(file);
        TableScanner::new(&inv, &mut wired, &live, &fn_returns, path).scan_file(file);
    }

    // Credit `ItemData.<src>` pass-throughs from `item_mechanics.rs` ONLY if the corresponding
    // `ItemDef.<dst>` field is actually read in live production code.
    let passthroughs: Vec<(String, String)> =
        wired.item_data_passthroughs.iter().cloned().collect();
    for (src_field, dst_field) in passthroughs {
        if wired.item_def_reads.contains(&dst_field) {
            wired
                .struct_fields
                .insert((StructKind::ItemData, src_field));
        }
    }

    let mut sections: SectionMap = SECTIONS
        .iter()
        .map(|&s| (s.to_owned(), BTreeSet::new()))
        .collect();

    for (&kind, fields) in &inv.struct_fields {
        let Some(sec_name) = kind.section() else {
            continue;
        };
        let sec = sections.get_mut(sec_name).expect("known struct section");
        for field in fields {
            if !wired.struct_fields.contains(&(kind, field.clone())) {
                sec.insert(format!("{}.{field}", kind.name()));
            }
        }
    }

    for (item_const, keys) in &inv.item_values {
        for key in keys {
            if wired
                .item_values_direct
                .contains(&(item_const.clone(), key.clone()))
            {
                continue;
            }
            let curio_direct = key.strip_prefix("apply_curio_bonus_").is_some_and(|base| {
                wired.curio_base_keys.contains(base)
                    && wired
                        .item_values_direct
                        .contains(&(item_const.clone(), base.to_owned()))
            });
            if curio_direct {
                continue;
            }
            let key_only = wired.dynamic_item_keys.contains(key)
                || key
                    .strip_prefix("apply_curio_bonus_")
                    .is_some_and(|base| wired.curio_base_keys.contains(base));
            let target = if key_only {
                "item_values_key_only"
            } else {
                "item_values"
            };
            sections
                .get_mut(target)
                .expect("item values section")
                .insert(format!("{item_const}.{key}"));
        }
    }

    let neutral_sec = sections
        .get_mut("neutral_ability_values")
        .expect("neutral_ability_values");
    for (row, keys) in &inv.neutral_ability_values {
        for key in keys {
            if !wired
                .neutral_ability_values
                .contains(&(row.clone(), key.clone()))
            {
                neutral_sec.insert(format!("{row}.{key}"));
            }
        }
    }

    sections
}

fn format_baseline(sections: &SectionMap) -> String {
    let mut out = String::from(
        "# Imported struct fields and item/neutral table values no production code reads yet,\n\
         # plus key-only ItemDef dynamic value lookups separated from proven per-item reads.\n\
         # Enforced shrink-only against origin/main by tools/import_items (wiring_all_tables).\n\
         # Shrink after wiring with:\n\
         #   UNWIRED_TABLES_BASELINE=write cargo test --release --manifest-path tools/import_items/Cargo.toml unwired_tables\n",
    );
    for section in SECTIONS {
        out.push_str(&format!("\n[{section}]\n"));
        let entries = sections.get(section).expect("section present");
        if is_grouped_section(section) {
            let mut by_row: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
            for entry in entries {
                let (row, key) = entry.split_once('.').expect("ROW.key");
                by_row.entry(row).or_default().push(key);
            }
            for (row, keys) in by_row {
                out.push_str(row);
                out.push(':');
                for k in keys {
                    out.push(' ');
                    out.push_str(k);
                }
                out.push('\n');
            }
        } else {
            for entry in entries {
                out.push_str(entry);
                out.push('\n');
            }
        }
    }
    out
}

fn parse_baseline(text: &str) -> SectionMap {
    let mut sections: SectionMap = SECTIONS
        .iter()
        .map(|&s| (s.to_owned(), BTreeSet::new()))
        .collect();
    let mut current: Option<String> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(sec) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            assert!(
                sections.contains_key(sec),
                "unknown unwired_tables section [{sec}]"
            );
            current = Some(sec.to_owned());
            continue;
        }
        let sec_name = current.as_deref().expect("entry before section header");
        let set = sections.get_mut(sec_name).expect("valid section");
        if is_grouped_section(sec_name) {
            let (row, keys) = line.split_once(':').expect("ROW: key1 key2");
            for key in keys.split_whitespace() {
                set.insert(format!("{row}.{key}"));
            }
        } else {
            set.insert(line.to_owned());
        }
    }
    sections
}

fn section_digest(sections: &SectionMap) -> (usize, String) {
    let mut lines = Vec::new();
    for section in SECTIONS {
        if let Some(entries) = sections.get(section) {
            for entry in entries {
                lines.push(format!("{section}\t{entry}\n"));
            }
        }
    }
    let count = lines.len();
    let mut hasher = Sha256::new();
    for line in &lines {
        hasher.update(line.as_bytes());
    }
    let digest: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    (count, digest)
}

/// Reviewed bootstrap pin while `tools/import_items/unwired_tables.txt` does not yet exist on
/// `origin/main`. Once landed on `origin/main`, [`reviewed_base_tables`] + [`within_base_tables`]
/// govern it instead so later wiring shrinks cleanly while any growth or 1-for-1 swap fails closed.
const BOOTSTRAP_TABLES_ENTRIES: usize = 524;
const BOOTSTRAP_TABLES_SHA256: &str =
    "4ca34bdf95d50610c93c7cb97e9798f40788b2b672d666539780e4464d447f24";

fn reviewed_base_tables(file: Option<PathBuf>) -> Option<SectionMap> {
    let text = match file {
        Some(path) => std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}")),
        None => {
            let mut found = None;
            for git_ref in ["origin/main", "main"] {
                let Ok(shown) = std::process::Command::new("git")
                    .arg("-C")
                    .arg(repo())
                    .args(["show", &format!("{git_ref}:{BASELINE_REL}")])
                    .output()
                else {
                    continue;
                };
                if shown.status.success()
                    && let Ok(s) = String::from_utf8(shown.stdout)
                {
                    found = Some(s);
                    break;
                }
            }
            found?
        }
    };
    Some(parse_baseline(&text))
}

fn within_base_tables(
    current: &SectionMap,
    base: Option<&SectionMap>,
    allowed: bool,
) -> Result<(), String> {
    let Some(base) = base else {
        return Ok(());
    };
    if allowed {
        return Ok(());
    }
    let mut added = Vec::new();
    let base_item_values = base.get("item_values").expect("base item_values section");
    for section in SECTIONS {
        let cur = current.get(section).expect("section");
        let b = base.get(section).expect("base section");
        for item in cur.difference(b) {
            if section == "item_values_key_only" && base_item_values.contains(item) {
                continue;
            }
            added.push(format!("[{section}] {item}"));
        }
    }
    if added.is_empty() {
        return Ok(());
    }
    Err(format!(
        "unwired_tables entries not present in the reviewed base (growing or 1-for-1 swapping \
         is forbidden; a reviewed scanner change sets UNWIRED_TABLES_ALLOW_REBASELINE=1):\n{}",
        added.join("\n")
    ))
}

fn bootstrap_tables_hold(
    baseline: &SectionMap,
    base: Option<&SectionMap>,
    approved: bool,
    pin: (usize, &str),
) -> Result<(), String> {
    if base.is_some() || approved {
        return Ok(());
    }
    let (count, digest) = section_digest(baseline);
    if count == pin.0 && digest == pin.1 {
        return Ok(());
    }
    Err(format!(
        "{BASELINE_REL} does not match the reviewed bootstrap baseline ({} entries, SHA-256 {}) \
         and no reviewed base names one: found {count} entries, SHA-256 {digest} — hand-adding \
         or swapping entries is forbidden (set DOTAOSS_UNWIRED_TABLES_BASE_FILE or \
         UNWIRED_TABLES_APPROVE_BOOTSTRAP=1)",
        pin.0, pin.1
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Check,
    Write,
    Rebaseline,
}

impl Mode {
    fn from_env() -> Self {
        match std::env::var("UNWIRED_TABLES_BASELINE").as_deref() {
            Ok("write") => Self::Write,
            Ok("rebaseline") => Self::Rebaseline,
            _ => Self::Check,
        }
    }
}

fn check_baseline(
    mode: Mode,
    actual: &SectionMap,
    baseline: &SectionMap,
    reviewed_base: Option<&SectionMap>,
    allow_rebaseline: bool,
    approve_bootstrap: bool,
    pin: (usize, &str),
) -> Result<Option<SectionMap>, String> {
    within_base_tables(actual, reviewed_base, allow_rebaseline)?;
    within_base_tables(baseline, reviewed_base, allow_rebaseline)?;
    bootstrap_tables_hold(baseline, reviewed_base, approve_bootstrap, pin)?;

    let mut added = Vec::new();
    let mut stale = Vec::new();
    for section in SECTIONS {
        let cur = actual.get(section).expect("actual section");
        let base = baseline.get(section).expect("baseline section");
        for item in cur.difference(base) {
            added.push(format!("[{section}] {item}"));
        }
        for item in base.difference(cur) {
            stale.push(format!("[{section}] {item}"));
        }
    }
    if mode != Mode::Rebaseline && !added.is_empty() {
        return Err(format!(
            "newly unwired imported fields/values outside {BASELINE_REL} \
             (wire them in production code or leave the key out of the importer):\n{}",
            added.join("\n")
        ));
    }
    if mode == Mode::Check && !stale.is_empty() {
        return Err(format!(
            "stale entries in {BASELINE_REL} are now read in production; \
             shrink with UNWIRED_TABLES_BASELINE=write:\n{}",
            stale.join("\n")
        ));
    }
    if mode == Mode::Check {
        Ok(None)
    } else {
        Ok(Some(actual.clone()))
    }
}

fn mutate(path: &str, from: &str, to: &str) -> BTreeMap<PathBuf, String> {
    let full = repo().join(path);
    let text = std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{full:?}: {e}"));
    assert_eq!(
        text.matches(from).count(),
        1,
        "{full:?} must contain {from:?} once"
    );
    BTreeMap::from([(full, text.replace(from, to))])
}

fn append_to(path: &str, extra: &str) -> BTreeMap<PathBuf, String> {
    let full = repo().join(path);
    let mut text = std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{full:?}: {e}"));
    text.push_str(extra);
    BTreeMap::from([(full, text)])
}

// ============================================================================
// Gate test + regression / mutation tests
// ============================================================================

#[test]
fn unwired_tables_stay_within_shrink_only_baseline() {
    let actual = unwired_tables_with(&BTreeMap::new());
    let mode = Mode::from_env();
    if mode == Mode::Rebaseline {
        let (count, digest) = section_digest(&actual);
        eprintln!("unwired_tables rebaseline: {count} entries, sha256={digest}");
        for s in SECTIONS {
            eprintln!("  [{s}]: {}", actual[s].len());
        }
        std::fs::write(baseline_path(), format_baseline(&actual))
            .expect("write unwired_tables.txt");
        return;
    }
    let text = std::fs::read_to_string(baseline_path())
        .unwrap_or_else(|e| panic!("{:?}: {e}", baseline_path()));
    let base = parse_baseline(&text);
    let reviewed = reviewed_base_tables(
        std::env::var_os("DOTAOSS_UNWIRED_TABLES_BASE_FILE").map(PathBuf::from),
    );
    let allow_rebaseline = std::env::var("UNWIRED_TABLES_ALLOW_REBASELINE").as_deref() == Ok("1");
    let approve_bootstrap = std::env::var("UNWIRED_TABLES_APPROVE_BOOTSTRAP").as_deref() == Ok("1");
    match check_baseline(
        mode,
        &actual,
        &base,
        reviewed.as_ref(),
        allow_rebaseline,
        approve_bootstrap,
        (BOOTSTRAP_TABLES_ENTRIES, BOOTSTRAP_TABLES_SHA256),
    ) {
        Ok(Some(next)) => {
            std::fs::write(baseline_path(), format_baseline(&next))
                .expect("write shrunk unwired_tables.txt");
        }
        Ok(None) => {}
        Err(why) => panic!("{why}"),
    }
}

#[test]
fn deleting_a_production_read_of_item_hero_neutral_or_ability_field_trips_the_gate() {
    let m_item = mutate(
        "crates/dotaoss_core/src/data/item_mechanics.rs",
        "secret_shop: d.secret_shop,",
        "secret_shop: false,",
    );
    assert!(
        unwired_tables_with(&m_item)["item_fields"].contains("ItemData.secret_shop"),
        "deleting d.secret_shop must mark ItemData.secret_shop unwired"
    );

    let m_hero = mutate(
        "crates/dotaoss_core/src/hero_data.rs",
        "night_vision: data.night_vision,",
        "night_vision: 800,",
    );
    assert!(
        unwired_tables_with(&m_hero)["hero_fields"].contains("HeroData.night_vision"),
        "deleting data.night_vision must mark HeroData.night_vision unwired"
    );

    let m_neutral = mutate(
        "crates/dotaoss_core/src/unit_neutral.rs",
        "bounty_xp: data.bounty_xp,",
        "bounty_xp: 0,",
    );
    assert!(
        unwired_tables_with(&m_neutral)["neutral_fields"].contains("NeutralUnitData.bounty_xp"),
        "deleting data.bounty_xp must mark NeutralUnitData.bounty_xp unwired"
    );

    let m_synth = mutate(
        "crates/dotaoss_data/src/values.rs",
        "    pub secret_shop: bool,",
        "    pub secret_shop: bool,\n    pub synthetic_unread_field: u32,",
    );
    let actual_synth = unwired_tables_with(&m_synth);
    assert!(actual_synth["item_fields"].contains("ItemData.synthetic_unread_field"));
    let base_text = std::fs::read_to_string(baseline_path()).expect("baseline file");
    let base = parse_baseline(&base_text);
    let err = check_baseline(
        Mode::Check,
        &actual_synth,
        &base,
        Some(&base),
        false,
        false,
        (BOOTSTRAP_TABLES_ENTRIES, BOOTSTRAP_TABLES_SHA256),
    )
    .expect_err("synthetic unread field must fail check");
    assert!(err.contains("ItemData.synthetic_unread_field"), "{err}");
}

#[test]
fn non_reads_dead_private_fns_asserts_and_unrelated_types_are_not_credited() {
    let clean = unwired_tables_with(&BTreeMap::new());
    assert!(
        clean["item_fields"].contains("ItemData.recipe_starred_parts"),
        "ItemData.recipe_starred_parts is copied into ItemDef but never read"
    );

    let probe = r#"
        fn dead_private_probe(d: &crate::ItemData) -> crate::ItemShareability {
            d.shareability
        }
        pub fn live_non_read_probe(d: &crate::ItemData) {
            let _ = d.shareability;
            d.support;
        }
        const _: () = assert!(matches!(
            crate::data::items::ITEM_BOTTLE.shareability,
            crate::ItemShareability::NotShareable
                | crate::ItemShareability::PartiallyShareable
                | crate::ItemShareability::FullyShareable
        ));
        struct FakeInner { display_type: u8 }
        struct FakeOuter { value: FakeInner }
        impl FakeOuter {
            fn value_int(&self, _k: &str) -> i32 { 0 }
        }
        pub fn unrelated_type_probe(x: &FakeOuter) -> u8 {
            let _ = x.value_int("bonus_intellect");
            x.value.display_type
        }
    "#;
    let mutated = append_to("crates/dotaoss_core/src/item.rs", probe);
    let after = unwired_tables_with(&mutated);
    assert!(
        after["item_fields"].contains("ItemData.shareability"),
        "dead private fn, let _, and const _ assert must not credit ItemData.shareability"
    );
    assert!(
        after["item_fields"].contains("ItemData.support"),
        "discarded statement read must not credit ItemData.support"
    );
    assert!(
        after["ability_fields"].contains("AbilityValue.display_type"),
        "unrelated .value.display_type must not credit AbilityValue.display_type"
    );
    assert!(
        after["item_values"].contains("ITEM_BLADE_MAIL.bonus_intellect"),
        "unrelated Foo::value_int must not credit item_values"
    );
}

#[test]
fn deleting_a_production_read_of_item_or_neutral_ability_value_trips_the_gate() {
    let m_item_val = mutate(
        "crates/dotaoss_core/src/data/item_mechanics.rs",
        "ticks: ticks(&ITEM_BRANCHES, \"tree_duration\"),",
        "ticks: 600,",
    );
    assert!(
        unwired_tables_with(&m_item_val)["item_values"].contains("ITEM_BRANCHES.tree_duration"),
        "deleting tree_duration read must mark ITEM_BRANCHES.tree_duration unwired"
    );

    let m_na_val = mutate(
        "crates/dotaoss_core/src/ability_neutral.rs",
        "radius: D.int(\"jump_range\"),",
        "radius: 900,",
    );
    assert!(
        unwired_tables_with(&m_na_val)["neutral_ability_values"]
            .contains("HARPY_STORM_CHAIN_LIGHTNING.jump_range"),
        "deleting jump_range read must mark HARPY_STORM_CHAIN_LIGHTNING.jump_range unwired"
    );
}

#[test]
fn baseline_enforces_bootstrap_pin_and_post_merge_subset_against_growth_and_swaps() {
    let empty: SectionMap = SECTIONS
        .iter()
        .map(|&s| (s.to_owned(), BTreeSet::new()))
        .collect();
    let mut base = empty.clone();
    base.get_mut("item_fields")
        .expect("sec")
        .insert("ItemData.support".to_owned());
    base.get_mut("item_fields")
        .expect("sec")
        .insert("ItemData.cost".to_owned());
    let (pin_count, pin_sha) = section_digest(&base);

    assert!(
        check_baseline(
            Mode::Check,
            &base,
            &base,
            None,
            false,
            false,
            (pin_count, &pin_sha)
        )
        .is_ok()
    );
    let mut swapped = empty.clone();
    swapped
        .get_mut("item_fields")
        .expect("sec")
        .insert("ItemData.support".to_owned());
    swapped
        .get_mut("item_fields")
        .expect("sec")
        .insert("ItemData.fake_new_field".to_owned());
    let err = check_baseline(
        Mode::Check,
        &swapped,
        &swapped,
        None,
        false,
        false,
        (pin_count, &pin_sha),
    )
    .expect_err("bootstrap 1-for-1 swap must fail");
    assert!(err.contains("reviewed bootstrap baseline"), "{err}");

    let mut shrunk = empty.clone();
    shrunk
        .get_mut("item_fields")
        .expect("sec")
        .insert("ItemData.support".to_owned());

    let err = check_baseline(
        Mode::Check,
        &shrunk,
        &base,
        Some(&base),
        false,
        false,
        (pin_count, &pin_sha),
    )
    .expect_err("stale entry must fail check");
    assert!(err.contains("ItemData.cost"), "{err}");

    let next = check_baseline(
        Mode::Write,
        &shrunk,
        &base,
        Some(&base),
        false,
        false,
        (pin_count, &pin_sha),
    )
    .expect("write shrinks cleanly")
    .expect("write returns updated baseline");
    assert!(!next["item_fields"].contains("ItemData.cost"));
    assert!(
        check_baseline(
            Mode::Check,
            &shrunk,
            &next,
            Some(&base),
            false,
            false,
            (pin_count, &pin_sha)
        )
        .is_ok()
    );

    let err = check_baseline(
        Mode::Check,
        &swapped,
        &swapped,
        Some(&base),
        false,
        false,
        (pin_count, &pin_sha),
    )
    .expect_err("post-merge 1-for-1 swap must fail");
    assert!(err.contains("ItemData.fake_new_field"), "{err}");
    assert!(err.contains("not present in the reviewed base"), "{err}");
}
