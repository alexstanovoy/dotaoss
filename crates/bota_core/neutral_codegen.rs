//! Derive the neutral kinds and their ordered ability slots from the registry
//! and the imported unit rows. The ability table supplies the Rust variants.

use std::collections::BTreeMap;

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::parse::Parser;
use syn::{Expr, Ident, Item, Lit, LitInt, Token, parse_quote};

pub fn ability_ids(file: &syn::File) -> Result<Vec<(u16, Ident)>, String> {
    let Expr::Array(rows) = referenced_array(constant(file, "NEUTRAL_ABILITIES")?)? else {
        return Err("expected NEUTRAL_ABILITIES array".into());
    };
    rows.elems
        .iter()
        .map(|row| {
            let (number, name) = match row {
                Expr::Macro(row) => neutral_arguments
                    .parse2(row.mac.tokens.clone())
                    .map_err(|error| error.to_string())?,
                Expr::Call(row) => match (&row.args[0], &row.args[2]) {
                    (Expr::Call(id), Expr::Path(ability)) => {
                        let [Expr::Lit(number)] = id.args.iter().collect::<Vec<_>>().as_slice()
                        else {
                            return Err("expected a literal neutral AbilityId".into());
                        };
                        let Lit::Int(number) = &number.lit else {
                            return Err("expected a numeric neutral AbilityId".into());
                        };
                        (
                            number.clone(),
                            ability
                                .path
                                .segments
                                .last()
                                .ok_or("unqualified neutral variant")?
                                .ident
                                .clone(),
                        )
                    }
                    _ => return Err("expected ability id and variant in neutral entry".into()),
                },
                _ => return Err("expected a neutral ability entry".into()),
            };
            Ok((
                number.base10_parse().map_err(|error| error.to_string())?,
                name,
            ))
        })
        .collect()
}

fn neutral_arguments(input: syn::parse::ParseStream<'_>) -> syn::Result<(LitInt, Ident)> {
    let number = input.parse()?;
    input.parse::<Token![,]>()?;
    input.parse::<syn::Path>()?;
    input.parse::<Token![,]>()?;
    let ability = input.parse()?;
    input.parse::<TokenStream>()?;
    Ok((number, ability))
}

pub fn ability_kind(rows: &[(u16, Ident)]) -> Item {
    let variants = rows.iter().map(|(_, variant)| variant);
    parse_quote! {
        /// A neutral ability, in the order of the mechanics in [`NEUTRAL_ABILITIES`].
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum NeutralAbility { #(#variants),* }
    }
}

pub fn unit_kinds(
    registry: &str,
    data: &str,
    rows: &[(u16, Ident)],
) -> Result<(Item, Item), String> {
    let mut wire = Vec::new();
    let mut abilities = BTreeMap::new();
    for line in registry.lines() {
        let words: Vec<_> = line.split_ascii_whitespace().collect();
        match words.as_slice() {
            ["neutral", id, "live" | "retired", key] => {
                wire.push((
                    id.parse::<usize>().map_err(|error| error.to_string())?,
                    *key,
                ));
            }
            ["ability", id, "live", key] => {
                let id: u16 = id
                    .parse()
                    .map_err(|error: std::num::ParseIntError| error.to_string())?;
                if let Some((_, variant)) = rows.iter().find(|(number, _)| *number == id) {
                    abilities.insert(*key, variant);
                }
            }
            _ => {}
        }
    }
    let data = syn::parse_file(data).map_err(|error| error.to_string())?;
    let Expr::Array(unit_rows) = referenced_array(constant(&data, "UNIT_ROWS")?)? else {
        return Err("expected UNIT_ROWS array".into());
    };
    let mut unit_rows = unit_rows.elems.iter();
    wire.sort_unstable();
    let mut variants = Vec::new();
    let mut specs = Vec::new();
    for (index, (id, key)) in wire.into_iter().enumerate() {
        if index != id {
            return Err(format!("neutral registry is missing id {index}"));
        }
        let kind = unit_kind(key)?;
        variants.push(quote!(#[doc = #key] #kind));
        specs.push(if key == "npc_dota_roshan" {
            quote!((K::#kind, ROSHAN_DEF.abilities))
        } else {
            let row = unit_rows
                .next()
                .ok_or_else(|| format!("no UNIT_ROWS entry for {key}"))?;
            let abilities = imported_slots(&data, row, key, &abilities)?;
            quote!((K::#kind, &[#(A::#abilities),*]))
        });
    }
    if unit_rows.next().is_some() {
        return Err("UNIT_ROWS has more entries than the neutral registry".into());
    }
    Ok((
        parse_quote! {
            /// A neutral kind in wire ID order.
            #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
            pub enum NeutralKind { #(#variants),* }
        },
        parse_quote! {
            /// Every neutral kind and its imported ability slots, in registry order.
            const NEUTRAL_SPECS: &[(NeutralKind, &[NeutralAbility])] = &[#(#specs),*];
        },
    ))
}

fn imported_slots(
    data: &syn::File,
    row: &Expr,
    expected_key: &str,
    abilities: &BTreeMap<&str, &Ident>,
) -> Result<Vec<Ident>, String> {
    let Expr::Reference(row) = row else {
        return Err("expected a row reference in UNIT_ROWS".into());
    };
    let Expr::Path(path) = &*row.expr else {
        return Err("expected a named unit row".into());
    };
    let name = path.path.get_ident().ok_or("expected a unit row name")?;
    let Expr::Struct(unit) = constant(data, &name.to_string())? else {
        return Err(format!("{name} must be an imported unit row"));
    };
    let field = |name: &str| {
        unit.fields
            .iter()
            .find(|field| matches!(&field.member, syn::Member::Named(member) if member == name))
            .map(|field| &field.expr)
    };
    let literal = |expr: &Expr| match expr {
        Expr::Lit(value) if let Lit::Str(key) = &value.lit => Ok(key.value()),
        _ => Err(format!("expected a literal key in {name}")),
    };
    let key = literal(field("key").ok_or_else(|| format!("no key for {name}"))?)?;
    if key != expected_key {
        return Err(format!(
            "UNIT_ROWS has {key} where the registry names {expected_key}"
        ));
    }
    let Some(slots) = field("abilities") else {
        return Ok(Vec::new());
    };
    let Expr::Array(slots) = referenced_array(slots)? else {
        return Err(format!("{name} must have an array of ability keys"));
    };
    let mut variants = Vec::new();
    for slot in &slots.elems {
        let key = literal(slot)?;
        if key != "neutral_upgrade" {
            let variant = abilities
                .get(key.as_str())
                .ok_or_else(|| format!("no neutral mechanic for {key}"))?;
            variants.push((*variant).clone());
        }
    }
    Ok(variants)
}

fn unit_kind(key: &str) -> Result<Ident, String> {
    let name = match key {
        "npc_dota_dark_troll_warlord_skeleton_warrior" => "skeleton_warrior",
        "npc_dota_enraged_wildkin_tornado" => "wildkin_tornado",
        "npc_dota_roshan" => "roshan",
        _ => key
            .strip_prefix("npc_dota_neutral_")
            .ok_or_else(|| format!("unknown neutral key {key}"))?,
    };
    let name: String = name
        .split('_')
        .filter_map(|part| {
            let (first, rest) = part.split_at_checked(1)?;
            Some(first.to_ascii_uppercase() + rest)
        })
        .collect();
    Ok(format_ident!("{name}"))
}

fn constant<'a>(file: &'a syn::File, name: &str) -> Result<&'a Expr, String> {
    file.items
        .iter()
        .find_map(|item| match item {
            Item::Const(item) if item.ident == name => Some(&*item.expr),
            _ => None,
        })
        .ok_or_else(|| format!("missing {name}"))
}

fn referenced_array(array: &Expr) -> Result<&Expr, String> {
    match array {
        Expr::Reference(reference) => Ok(&reference.expr),
        _ => Err("expected a reference to an array".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_slots_follow_unit_rows_in_wire_order() {
        let registry = "neutral 0 live npc_dota_neutral_first\nneutral 1 live npc_dota_neutral_second\nability 0 live stomp";
        let data = r#"
            const FIRST: NeutralUnitData = NeutralUnitData { key: "npc_dota_neutral_first", abilities: &["stomp"] };
            const SECOND: NeutralUnitData = NeutralUnitData { key: "npc_dota_neutral_second", abilities: &[] };
            const UNIT_ROWS: &[&NeutralUnitData] = &[&FIRST, &SECOND];
        "#;
        let abilities = [(0, format_ident!("Stomp"))];
        let (_, expected) = unit_kinds(registry, data, &abilities).unwrap();
        let unused = format!(
            r#"{data}
            const UNUSED: NeutralUnitData = NeutralUnitData {{ key: "npc_dota_neutral_first", abilities: &[] }};
        "#
        );
        let (_, actual) = unit_kinds(registry, &unused, &abilities).unwrap();
        assert_eq!(quote!(#expected).to_string(), quote!(#actual).to_string());
        let swapped = data.replace("&FIRST, &SECOND", "&SECOND, &FIRST");
        assert!(unit_kinds(registry, &swapped, &abilities).is_err());
    }
}
