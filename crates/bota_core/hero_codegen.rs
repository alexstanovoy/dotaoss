//! Expands the compact declarations beside each hero's imported data. The same
//! expanded Rust is compiled and used as the input to the rules fingerprint.

use std::collections::BTreeMap;

use proc_macro2::TokenStream;
use quote::{ToTokens, format_ident, quote};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit_mut::{self, VisitMut};
use syn::{Expr, Ident, Item, LitStr, Macro, Token, parse_quote};

use super::id_codegen::{Id, Ids};

pub fn registered_heroes(ids: &[Id]) -> Item {
    let modules = ids.iter().map(|id| {
        if id.symbol == "VENGEFUL_SPIRIT" {
            format_ident!("vengefulspirit")
        } else {
            format_ident!("{}", id.symbol.to_ascii_lowercase())
        }
    });
    parse_quote! {
        /// Every registered hero, in wire ID order.
        pub(crate) const REGISTERED_HEROES: &[HeroEntry] = &[#(#modules::HERO),*];
    }
}

// Older kits use the imported fields directly and supply their innate modifiers.
// Use one template both in the Rust macro and when expanding it for RULES.
fn body(
    backswing: TokenStream,
    projectile: TokenStream,
    turn_rate: TokenStream,
    innate: TokenStream,
) -> TokenStream {
    quote! {
        UnitDef {
            attributes: Attributes {
                strength: fixed(DATA.strength),
                agility: fixed(DATA.agility),
                intelligence: fixed(DATA.intelligence),
            },
            primary: DATA.primary,
            max_hp: DATA.health,
            max_mana: DATA.mana,
            hp_regen: per_tick_of(DATA.health_regen),
            mana_regen: per_tick_of(DATA.mana_regen),
            damage: DATA.damage_min,
            damage_spread: DATA.damage_max - DATA.damage_min,
            attack_range: DATA.attack_range,
            acquisition: DATA.acquisition,
            attack_time: DATA.attack_rate.0,
            attack_speed: DATA.base_attack_speed,
            attack_point: DATA.attack_point.0,
            attack_backswing: #backswing,
            projectile_speed: #projectile,
            armor: DATA.armor.int(),
            magic_resist_pct: DATA.magic_resist.int(),
            move_speed: DATA.move_speed,
            turn_rate: #turn_rate,
            day_vision: DATA.day_vision,
            night_vision: DATA.night_vision,
            per_level: Growth {
                attributes: Attributes {
                    strength: fixed(DATA.strength_gain),
                    agility: fixed(DATA.agility_gain),
                    intelligence: fixed(DATA.intelligence_gain),
                },
                ..NO_GROWTH
            },
            #innate
            ..HERO
        }
    }
}

pub fn legacy_body_macro() -> Item {
    let body = body(
        quote!($backswing),
        quote!($projectile),
        quote!($turn_rate),
        quote!($(innate: $innate,)?),
    );
    parse_quote! {
        macro_rules! hero_body {
            ($backswing:expr, $projectile:expr, $turn_rate:expr $(, $innate:expr)? $(,)?) => { #body };
        }
    }
}

pub fn expand_legacy_body(file: &mut syn::File) -> Result<(), String> {
    for item in &mut file.items {
        if let Item::Const(constant) = item
            && let Expr::Macro(expression) = &*constant.expr
            && expression.mac.path.is_ident("hero_body")
        {
            let arguments = args(&expression.mac)?;
            let [backswing, projectile, turn_rate, extra @ ..] = arguments.as_slice() else {
                return Err("hero_body! requires backswing, projectile speed and turn rate".into());
            };
            let innate = match extra {
                [] => TokenStream::new(),
                [innate] => quote!(innate: #innate,),
                _ => return Err("hero_body! takes one optional innate list".into()),
            };
            *constant.expr = syn::parse2(body(
                backswing.to_token_stream(),
                projectile.to_token_stream(),
                turn_rate.to_token_stream(),
                innate,
            ))
            .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

pub fn expand(source: &str, data: &str, ids: &Ids) -> Result<syn::File, String> {
    let mut file = syn::parse_file(source).map_err(|error| error.to_string())?;
    let rows = data_keys(data)?;
    let (key, hero_row) = rows
        .iter()
        .find(|(key, _)| key.starts_with("npc_dota_hero_"))
        .ok_or("expected an imported HeroData row")?;
    let hero = ids[0]
        .iter()
        .find(|hero| hero.key == *key)
        .ok_or_else(|| format!("no HeroId for {key}"))?;
    let mut kit = Kit {
        hero,
        hero_row: hero_row.clone(),
        rows,
        data,
        ids,
        abilities: Vec::new(),
        error: None,
    };

    let mut expanded = Vec::new();
    for mut item in file.items {
        let at = expanded.len();
        if let Item::Macro(item) = &item
            && kit.declaration(&item.mac, &mut expanded)?
        {
            if let Some(Item::Const(first)) = expanded.get_mut(at) {
                first.attrs.extend_from_slice(&item.attrs);
            }
            continue;
        }
        kit.visit_item_mut(&mut item);
        if let Item::Const(constant) = &item
            && constant.ty.to_token_stream().to_string() == "AbilityDef"
            && matches!(constant.vis, syn::Visibility::Public(_))
        {
            kit.abilities.push(constant.ident.clone());
        }
        expanded.push(item);
    }
    if let Some(error) = kit.error {
        return Err(error);
    }
    file.items = expanded;
    Ok(file)
}

/// The importer writes the literal key as the first field of every hero or
/// ability row. Read the headers without parsing the large imported values.
fn data_keys(data: &str) -> Result<BTreeMap<String, Ident>, String> {
    let mut rows = BTreeMap::new();
    let mut lines = data.lines();
    while let Some(line) = lines.next() {
        let Some((name, ty)) = line
            .strip_prefix("pub const ")
            .and_then(|line| line.split_once(": "))
        else {
            continue;
        };
        if !(ty.starts_with("HeroData =") || ty.starts_with("AbilityData =")) {
            continue;
        }
        let key = lines
            .next()
            .and_then(|line| line.trim().strip_prefix("key: "))
            .and_then(|line| line.strip_suffix(','))
            .ok_or_else(|| format!("expected a literal key for {name}"))?;
        let key: LitStr = syn::parse_str(key).map_err(|error| format!("{name}: {error}"))?;
        if rows.insert(key.value(), format_ident!("{name}")).is_some() {
            return Err(format!("duplicate imported key {}", key.value()));
        }
    }
    Ok(rows)
}

struct Kit<'a> {
    hero: &'a Id,
    hero_row: Ident,
    rows: BTreeMap<String, Ident>,
    data: &'a str,
    ids: &'a Ids,
    abilities: Vec<Ident>,
    error: Option<String>,
}

impl Kit<'_> {
    fn declaration(&mut self, mac: &Macro, items: &mut Vec<Item>) -> Result<bool, String> {
        let Some(name) = mac.path.get_ident() else {
            return Ok(false);
        };
        let hero_name = format_ident!("{}", self.hero.symbol);
        let hero_row = self.hero_row.clone();
        match name.to_string().as_str() {
            "unit" => {
                let backswing: syn::LitInt = mac.parse_body().map_err(|error| error.to_string())?;
                items.push(parse_quote! {
                    pub const #hero_name: UnitDef = unit_from_hero_data(&data::#hero_row, #backswing);
                });
            }
            "data_refs" => {
                for binding in args(mac)? {
                    let (alias, row) = match &binding {
                        Expr::Assign(assignment) => {
                            (ident(&assignment.left)?, ident(&assignment.right)?)
                        }
                        _ => (ident(&binding)?, ident(&binding)?),
                    };
                    items.push(parse_quote! { pub const #alias: &AbilityData = &data::#row; });
                }
            }
            "abilities" => {
                for mut ability in self.ability_rows(args(mac)?)? {
                    let name = self.ability_def(&mut ability)?;
                    items.push(parse_quote! { pub const #name: AbilityDef = #ability; });
                    self.abilities.push(name);
                }
            }
            "hero_entry" => {
                let mut arguments = args(mac)?;
                let [def, abilities, effects] = arguments.as_mut_slice() else {
                    return Err("hero_entry! expects a definition, ability list and effects".into());
                };
                self.visit_expr_mut(def);
                self.visit_expr_mut(effects);
                let abilities = if ident(abilities).is_ok_and(|name| name == "declared") {
                    let declared = &self.abilities;
                    parse_quote!(&[#(#declared),*])
                } else {
                    self.visit_expr_mut(abilities);
                    abilities.clone()
                };
                items.push(parse_quote! {
                    pub const HERO: HeroEntry = HeroEntry {
                        def: #def,
                        abilities: #abilities,
                        effects: #effects,
                        data: &data::#hero_row,
                        ability_data: data::ABILITY_ROWS,
                    };
                });
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn ability_def(&self, expression: &mut Expr) -> Result<Ident, String> {
        if let Expr::MethodCall(call) = expression {
            return self.ability_def(&mut call.receiver);
        }
        let name = ident(expression)?.clone();
        let symbol = name.to_string();
        let entry = self.ids[1]
            .iter()
            .find(|id| id.symbol == symbol)
            .ok_or_else(|| format!("no AbilityId::{name}"))?;
        let row = self
            .rows
            .get(&entry.key)
            .ok_or_else(|| format!("missing imported ability {}", entry.key))?;
        *expression = parse_quote!(ability_from_data(AbilityId::#name, &data::#row));
        Ok(name)
    }

    // An explicit group can supply another order or include secondary actions.
    // A group in imported slot order supplies only the ability overrides.
    fn ability_rows(&self, mut given: Vec<Expr>) -> Result<Vec<Expr>, String> {
        if !given
            .first()
            .and_then(|expr| ident(expr).ok())
            .is_some_and(|name| name == "imported")
        {
            return Ok(given);
        }
        let mut overrides = BTreeMap::new();
        for ability in given.drain(1..) {
            let mut receiver = &ability;
            while let Expr::MethodCall(method) = receiver {
                receiver = &method.receiver;
            }
            let name = ident(receiver)?.to_string();
            if overrides.insert(name.clone(), ability).is_some() {
                return Err(format!("duplicate ability override {name}"));
            }
        }
        let abilities = self
            .imported_abilities()?
            .into_iter()
            .map(|name| {
                overrides
                    .remove(&name.to_string())
                    .unwrap_or_else(|| parse_quote!(#name))
            })
            .collect();
        if let Some(name) = overrides.keys().next() {
            return Err(format!("override for {name}, which has no imported slot"));
        }
        Ok(abilities)
    }

    fn imported_abilities(&self) -> Result<Vec<Ident>, String> {
        let header = self
            .data
            .split_once("pub const ")
            .ok_or("missing HeroData")?
            .1;
        let hero = header
            .split_once("\n};")
            .ok_or("missing end of HeroData")?
            .0;
        let slots = hero
            .split_once("\n    abilities: &[")
            .and_then(|(_, tail)| tail.split_once(']'))
            .ok_or("expected HeroData's imported ability slots")?
            .0;
        let keys = Punctuated::<LitStr, Token![,]>::parse_terminated
            .parse_str(slots)
            .map_err(|error| error.to_string())?;
        keys.iter()
            .map(|key| {
                let key = key.value();
                let id = self.ids[1]
                    .iter()
                    .find(|id| id.key == key)
                    .ok_or_else(|| format!("no registered AbilityId for {key}"))?;
                Ok(format_ident!("{}", id.symbol))
            })
            .collect()
    }

    fn effect(&self, mac: &Macro) -> Result<Expr, String> {
        let args = args(mac)?;
        let [make, effect] = args.as_slice() else {
            return Err("effect! expects a constructor and an EffectId symbol".into());
        };
        let effect = ident(effect)?;
        let symbol = effect.to_string();
        let key = &self.ids[3]
            .iter()
            .find(|id| id.symbol == symbol)
            .ok_or_else(|| format!("no EffectId::{effect}"))?
            .key;
        Ok(parse_quote!(#make(EffectId::#effect.0, #key)))
    }

    fn definition(&self, mac: &Macro) -> Result<Expr, String> {
        let args = args(mac)?;
        let [key, slots, innate, talents] = args.as_slice() else {
            return Err("hero_def! expects a key source, slots, innate and talents".into());
        };
        let key = match ident(key)?.to_string().as_str() {
            "data" => {
                let row = &self.hero_row;
                quote!(data::#row.key)
            }
            "registry" => {
                let key = &self.hero.key;
                quote!(#key)
            }
            _ => return Err("a hero key comes from data or registry".into()),
        };
        let slots = match slots {
            Expr::Array(array) => {
                let slots = array
                    .elems
                    .iter()
                    .map(ident)
                    .collect::<Result<Vec<_>, _>>()?;
                quote!(&[#(AbilityId::#slots),*])
            }
            _ if ident(slots).is_ok_and(|name| name == "imported") => {
                let slots = self.imported_abilities()?;
                quote!(&[#(AbilityId::#slots),*])
            }
            _ => slots.to_token_stream(),
        };
        let innate = if ident(innate).is_ok_and(|name| name != "None") {
            quote!(Some(AbilityId::#innate))
        } else {
            innate.to_token_stream()
        };
        let hero = format_ident!("{}", self.hero.symbol);
        Ok(parse_quote! {
            HeroDef {
                id: HeroId::#hero,
                key: #key,
                unit: &#hero,
                abilities: #slots,
                innate: #innate,
                talents: #talents,
            }
        })
    }
}

impl VisitMut for Kit<'_> {
    fn visit_expr_mut(&mut self, expression: &mut Expr) {
        if let Expr::Macro(item) = expression {
            let result = if item.mac.path.is_ident("effect") {
                self.effect(&item.mac)
            } else if item.mac.path.is_ident("hero_def") {
                self.definition(&item.mac)
            } else {
                return;
            };
            match result {
                Ok(expanded) => *expression = expanded,
                Err(error) => self.error = Some(error),
            }
        } else {
            visit_mut::visit_expr_mut(self, expression);
        }
    }
}

fn args(mac: &Macro) -> Result<Vec<Expr>, String> {
    Punctuated::<Expr, Token![,]>::parse_terminated
        .parse2(TokenStream::clone(&mac.tokens))
        .map(|args| args.into_iter().collect())
        .map_err(|error| format!("{}: {error}", mac.path.to_token_stream()))
}

fn ident(expression: &Expr) -> Result<&Ident, String> {
    if let Expr::Path(path) = expression
        && path.qself.is_none()
        && let Some(name) = path.path.get_ident()
    {
        return Ok(name);
    }
    Err(format!(
        "expected an identifier in {}",
        expression.to_token_stream()
    ))
}
