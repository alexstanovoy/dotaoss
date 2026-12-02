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
    let mut slots = BTreeMap::new();
    for item in &data.items {
        let Item::Const(item) = item else { continue };
        let Expr::Struct(unit) = &*item.expr else {
            continue;
        };
        if !unit.path.is_ident("NeutralUnitData") {
            continue;
        }
        let field = |name: &str| {
            unit.fields
                .iter()
                .find(|field| matches!(&field.member, syn::Member::Named(field) if field == name))
                .map(|field| &field.expr)
        };
        let Some(Expr::Lit(key)) = field("key") else {
            return Err(format!("{} must have a literal key", item.ident));
        };
        let Lit::Str(key) = &key.lit else {
            return Err("expected a neutral unit key".into());
        };
        let mut variants = Vec::new();
        if let Some(value) = field("abilities") {
            let Expr::Array(keys) = referenced_array(value)? else {
                return Err(format!("{} must have an array of ability keys", item.ident));
            };
            for ability in &keys.elems {
                let Expr::Lit(ability) = ability else {
                    return Err("expected a neutral ability key".into());
                };
                let Lit::Str(ability) = &ability.lit else {
                    return Err("expected a neutral ability key".into());
                };
                let key = ability.value();
                if key != "neutral_upgrade" {
                    variants.push(
                        *abilities
                            .get(key.as_str())
                            .ok_or_else(|| format!("no neutral mechanic for {key}"))?,
                    );
                }
            }
        }
        slots.insert(key.value(), variants);
    }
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
            let abilities = slots
                .remove(key)
                .ok_or_else(|| format!("no imported unit row for {key}"))?;
            quote!((K::#kind, &[#(A::#abilities),*]))
        });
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
