//! Expands the compact declarations beside each hero's imported data. The same
//! expanded Rust is compiled and used as the input to the rules fingerprint.

use std::collections::BTreeMap;

use proc_macro2::TokenStream;
use quote::{ToTokens, format_ident, quote};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit_mut::{self, VisitMut};
use syn::{Expr, Ident, Item, Macro, Token, parse_quote};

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
            template: crate::Template::Unit(DATA.key),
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
                attributes: crate::AttributeGain {
                    strength: DATA.strength_gain,
                    agility: DATA.agility_gain,
                    intelligence: DATA.intelligence_gain,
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
    let imported = Imported::read(data)?;
    let hero = ids[0]
        .iter()
        .find(|hero| hero.key == imported.key)
        .ok_or_else(|| format!("no HeroId for {}", imported.key))?;
    let mut kit = Kit {
        hero,
        imported,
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

struct Imported {
    key: String,
    hero_row: Ident,
    slots: Vec<String>,
    rows: BTreeMap<String, Ident>,
}

impl Imported {
    fn read(data: &str) -> Result<Self, String> {
        let table = rows::Table::read(data)?;
        let hero = table.hero.as_ref().ok_or("expected a hero_row!")?;
        Ok(Self {
            key: hero.key.clone(),
            hero_row: hero.row.clone(),
            slots: table.slots(hero)?,
            rows: table
                .abilities
                .iter()
                .map(|ability| (ability.key.clone(), ability.row.clone()))
                .collect(),
        })
    }
}

struct Kit<'a> {
    hero: &'a Id,
    imported: Imported,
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
        let hero_row = self.imported.hero_row.clone();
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
            .imported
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
        self.imported
            .slots
            .iter()
            .map(|key| {
                let id = self.ids[1]
                    .iter()
                    .find(|id| &id.key == key)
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
                let row = &self.imported.hero_row;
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

/// The rows of an imported `data.rs`: a `hero_row!` holds the numbers of a hero's body and the
/// lists of its script, and an `ability_row!` an ability, one line a field its script sets and
/// one line a value.
///
/// ```text
/// ability_row! {
///     AXE_BATTLE_HUNGER = "axe_battle_hunger" {
///         behavior: [UNIT_TARGET],
///         cooldown: [20, 15, 10, 5],
///     }
///     AXE_BATTLE_HUNGER_V: AxeBattleHungerValues {
///         duration = [12],
///         damage_per_second = [12, 16, 20, 24; talent(3, "special_bonus_unique_axe") add 8],
///         ability_damage = ["AbilityDamage": 0],
///         _ = ["max_level": 4],
///     }
/// }
/// ```
///
/// stands for `AXE_BATTLE_HUNGER`, an `AbilityData` at its defaults but for the fields written,
/// and `AXE_BATTLE_HUNGER_V`, whose `duration` is an `Lv` over the row's value `duration`. A
/// value is its number a level, then after each `;` what a talent or an upgrade makes of them:
///
/// - `add`, `set`, `times`, `percent` and `percents` are the kinds of `Bonus`;
/// - `scepter`, `shard` and `talent(slot, "key")` grant it, as `BonusRef` tells them apart: a
///   `talent("key")` stands in no slot of its hero's tree, `scepter(2)` is one of several
///   options, and `hero_levels(5)` is no grantor but every fifth level of the hero.
///
/// A value whose field is not its Dota key opens with the key, `"AbilityDamage":`. One named `_`
/// stays among the row's values with no field, so no rule reads it. `aoe` before the numbers
/// marks a value an AoE bonus widens, and `quas`, `wex` or `exort` one read at that orb's level.
///
/// The build writes every number out in thousandths: the notation costs the compiler nothing.
///
/// A row that says what the values could not hold is refused: one key twice, every zeroth level of
/// a hero, or a talent in a slot where the hero's tree holds none or another.
pub mod rows {
    use proc_macro2::{Literal, TokenStream};
    use quote::{ToTokens, format_ident, quote};
    use syn::parse::{Parse, ParseStream};
    use syn::punctuated::Punctuated;
    use syn::token::{Bracket, Paren};
    use syn::{Ident, Item, Lit, LitBool, LitStr, Token, braced, bracketed, parenthesized};

    /// The talents of a hero's tree, as `TalentSlot` counts them.
    const TALENT_SLOTS: u8 = 8;

    /// The rows of one table, and the items that stand beside them as they are.
    #[derive(Default)]
    pub struct Table {
        pub hero: Option<Hero>,
        pub abilities: Vec<Ability>,
        beside: Vec<Item>,
    }

    pub struct Hero {
        pub row: Ident,
        pub key: String,
        fields: Vec<Field>,
        abilities: Vec<Ident>,
        script_slots: Vec<LitStr>,
        talents: Vec<LitStr>,
    }

    pub struct Ability {
        pub row: Ident,
        pub key: String,
        pub fields: Vec<Field>,
        /// The const and the struct of the values rules may read.
        typed: Option<(Ident, Ident)>,
        pub values: Vec<Value>,
    }

    pub struct Field {
        pub name: Ident,
        pub setting: Setting,
    }

    /// What a field is set to, by how it is written.
    pub enum Setting {
        Name(Ident),
        Names(Vec<Ident>),
        Number(Number),
        Numbers(Vec<Number>),
        Flag(LitBool),
        Text(LitStr),
    }

    pub struct Value {
        pub field: Option<Ident>,
        pub key: String,
        pub aoe: bool,
        orb: Option<Ident>,
        levels: Vec<Number>,
        bonuses: Vec<Bonus>,
    }

    struct Bonus {
        grantor: Grantor,
        kind: Ident,
        numbers: Vec<Number>,
    }

    enum Grantor {
        Talent { slot: Option<u8>, key: String },
        Scepter(Option<u8>),
        Shard(Option<u8>),
        HeroLevels(u8),
    }

    /// A number as a script writes it, in thousandths.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Number(pub i32);

    impl Table {
        pub fn read(text: &str) -> Result<Self, String> {
            let file = syn::parse_file(text).map_err(|error| error.to_string())?;
            let mut table = Table::default();
            for item in file.items {
                let Item::Macro(row) = &item else {
                    table.beside.push(item);
                    continue;
                };
                if row.mac.path.is_ident("hero_row") {
                    let hero = parsed(&row.mac)?;
                    if table.hero.replace(hero).is_some() {
                        return Err("multiple hero_row! declarations".into());
                    }
                } else if row.mac.path.is_ident("ability_row") {
                    let ability: Ability = parsed(&row.mac)?;
                    if table.abilities.iter().any(|held| held.key == ability.key) {
                        return Err(format!("duplicate imported key {}", ability.key));
                    }
                    table.abilities.push(ability);
                } else {
                    return Err(format!(
                        "{}! is no row of an imported table",
                        row.mac.path.to_token_stream()
                    ));
                }
            }
            Ok(table)
        }

        /// The keys of the abilities `hero` lists by their rows.
        pub fn slots(&self, hero: &Hero) -> Result<Vec<String>, String> {
            hero.abilities
                .iter()
                .map(|row| {
                    self.abilities
                        .iter()
                        .find(|ability| ability.row == *row)
                        .map(|ability| ability.key.clone())
                        .ok_or_else(|| format!("no ability_row! for {row}"))
                })
                .collect()
        }

        /// The Rust the table stands for.
        pub fn expand(&self) -> Result<syn::File, String> {
            let hero = self
                .hero
                .as_ref()
                .map(|hero| self.hero_items(hero))
                .transpose()?;
            let abilities = self
                .abilities
                .iter()
                .map(|ability| {
                    self.check(ability)
                        .and_then(|()| ability.items())
                        .map_err(|error| format!("{}: {error}", ability.key))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let beside = &self.beside;
            syn::parse2(quote! {
                #[allow(unused_imports)]
                use crate::{
                    AbilityData, AbilityValue, Behavior, Bonus, BonusRef, Dec, Dispel, HeroData,
                    LevelKey, Lv, Ms, TargetFlags, TargetTeam, UnitTargets,
                };
                #[allow(unused_imports)]
                use dotaoss_proto::{Attribute, DamageKind};
                #hero
                #(#abilities)*
                #(#beside)*
            })
            .map_err(|error| error.to_string())
        }

        /// Refuses a key given twice, whose second value no lookup by key would find, and a talent
        /// that does not stand where the hero's tree has it.
        fn check(&self, ability: &Ability) -> Result<(), String> {
            for (at, value) in ability.values.iter().enumerate() {
                let key = &value.key;
                if ability.values[..at].iter().any(|held| held.key == *key) {
                    return Err(format!("duplicate value {key}"));
                }
                let Some(hero) = &self.hero else {
                    continue;
                };
                for bonus in &value.bonuses {
                    let Grantor::Talent {
                        slot: Some(slot),
                        key: talent,
                    } = &bonus.grantor
                    else {
                        continue;
                    };
                    let held = hero.talents.get(usize::from(*slot)).map(LitStr::value);
                    if held.as_ref() != Some(talent) {
                        return Err(format!(
                            "{key}: slot {slot} of the tree holds {}, not {talent}",
                            held.as_deref().unwrap_or("nothing")
                        ));
                    }
                }
            }
            Ok(())
        }

        fn hero_items(&self, hero: &Hero) -> Result<TokenStream, String> {
            let (row, key) = (&hero.row, &hero.key);
            let fields = hero
                .fields
                .iter()
                .map(Field::of_hero)
                .collect::<Result<Vec<_>, _>>()?;
            let (slots, rows) = (self.slots(hero)?, &hero.abilities);
            let (script_slots, talents) = (&hero.script_slots, &hero.talents);
            let doc = format!("Every slotted ability row for `{key}`.");
            Ok(quote! {
                pub const #row: HeroData = HeroData {
                    key: #key,
                    #(#fields,)*
                    abilities: &[#(#slots),*],
                    script_slots: &[#(#script_slots),*],
                    talents: [#(#talents),*],
                };
                #[doc = #doc]
                pub(crate) const ABILITY_ROWS: &[&AbilityData] = &[#(&#rows),*];
            })
        }
    }

    impl Ability {
        fn items(&self) -> Result<TokenStream, String> {
            let (row, key) = (&self.row, &self.key);
            let fields = self
                .fields
                .iter()
                .map(Field::of_ability)
                .collect::<Result<Vec<_>, _>>()?;
            let values = self
                .values
                .iter()
                .map(Value::literal)
                .collect::<Result<Vec<_>, _>>()?;
            let values = (!values.is_empty()).then(|| quote!(values: &[#(#values),*],));
            let typed = self.typed.as_ref().map(|names| self.typed_items(names));
            Ok(quote! {
                pub const #row: AbilityData = AbilityData {
                    key: #key,
                    #(#fields,)*
                    #values
                    ..AbilityData::DEFAULT
                };
                #typed
            })
        }

        /// The struct of the values with a field, and the const holding each over its place
        /// among the row's.
        fn typed_items(&self, (constant, structure): &(Ident, Ident)) -> TokenStream {
            let row = &self.row;
            let fields = self.values.iter().filter_map(|value| value.field.as_ref());
            let readings = self.values.iter().enumerate().filter_map(|(at, value)| {
                let field = value.field.as_ref()?;
                let at = Literal::usize_unsuffixed(at);
                let grantors = value.bonuses.iter().map(|bonus| bonus.grantor.reference());
                Some(quote!(#field: Lv { value: &values[#at], bonus: &[#(#grantors),*] }))
            });
            let struct_doc = format!("The values of [`{row}`], one field a key.");
            let const_doc = format!("The values of [`{row}`].");
            quote! {
                #[doc = #struct_doc]
                #[derive(Clone, Copy, Debug)]
                pub struct #structure { #(pub #fields: Lv),* }
                #[doc = #const_doc]
                pub const #constant: #structure = {
                    let values = #row.values;
                    #structure { #(#readings),* }
                };
            }
        }
    }

    impl Field {
        fn of_hero(&self) -> Result<TokenStream, String> {
            let name = &self.name;
            let set = match (name.to_string().as_str(), &self.setting) {
                ("primary", Setting::Name(kind)) if kind == "Universal" => quote!(None),
                ("primary", Setting::Name(kind)) => quote!(Some(Attribute::#kind)),
                ("melee", Setting::Flag(set)) => quote!(#set),
                ("attack_rate" | "attack_point", Setting::Number(number)) => number.span()?,
                (
                    "strength" | "strength_gain" | "agility" | "agility_gain" | "intelligence"
                    | "intelligence_gain" | "armor" | "magic_resist" | "health_regen"
                    | "mana_regen" | "turn_rate",
                    Setting::Number(number),
                ) => number.decimal(),
                (_, Setting::Number(number)) => number.whole()?,
                _ => return Err(format!("{name} is no field of a hero, or not set so")),
            };
            Ok(quote!(#name: #set))
        }

        fn of_ability(&self) -> Result<TokenStream, String> {
            let name = &self.name;
            let set = match (name.to_string().as_str(), &self.setting) {
                ("behavior", Setting::Names(flags)) => union("Behavior", flags),
                ("target_types", Setting::Names(flags)) => union("UnitTargets", flags),
                ("target_flags", Setting::Names(flags)) => union("TargetFlags", flags),
                ("cast_point" | "channel" | "cooldown", Setting::Numbers(numbers)) => {
                    list(numbers, Number::span)?
                }
                ("cast_range" | "mana", Setting::Numbers(numbers)) => list(numbers, Number::whole)?,
                (
                    "ultimate" | "innate" | "granted_by_scepter" | "granted_by_shard",
                    Setting::Flag(set),
                ) => quote!(#set),
                ("pierces_immunity" | "breakable", Setting::Flag(set)) => quote!(Some(#set)),
                ("max_level", Setting::Number(number)) => number.whole()?,
                ("damage", Setting::Name(kind)) => quote!(Some(DamageKind::#kind)),
                ("dispel", Setting::Name(kind)) => quote!(Dispel::#kind),
                ("target_team", Setting::Name(team)) => quote!(Some(TargetTeam::#team)),
                ("linked", Setting::Text(key)) => quote!(Some(#key)),
                _ => return Err(format!("{name} is no field of an ability, or not set so")),
            };
            Ok(quote!(#name: #set))
        }
    }

    impl Value {
        fn literal(&self) -> Result<TokenStream, String> {
            let (key, aoe) = (&self.key, self.aoe);
            let levels = decimals(&self.levels);
            let bonuses = self
                .bonuses
                .iter()
                .map(|bonus| bonus.literal().map_err(|error| format!("{key}: {error}")))
                .collect::<Result<Vec<_>, _>>()?;
            let level_key = match &self.orb {
                None => format_ident!("Rank"),
                Some(orb) if orb == "quas" => format_ident!("Quas"),
                Some(orb) if orb == "wex" => format_ident!("Wex"),
                Some(orb) if orb == "exort" => format_ident!("Exort"),
                Some(other) => return Err(format!("{key}: {other} is no orb")),
            };
            Ok(quote! {
                AbilityValue {
                    name: #key,
                    levels: #levels,
                    bonuses: &[#(#bonuses),*],
                    aoe: #aoe,
                    level_key: LevelKey::#level_key,
                }
            })
        }
    }

    impl Bonus {
        /// The bonus under its Dota key.
        fn literal(&self) -> Result<TokenStream, String> {
            let numbers = &self.numbers;
            let one = || match numbers[..] {
                [number] => Ok(number.decimal()),
                _ => Err(format!("{} takes one number", self.kind)),
            };
            let kind = self.kind.to_string();
            let bonus = match (&self.grantor, kind.as_str()) {
                (Grantor::HeroLevels(every), "add") => {
                    let (add, every) = (one()?, Literal::u8_unsuffixed(*every));
                    quote!(Bonus::HeroLevels { add: #add, every: #every })
                }
                (Grantor::HeroLevels(_), _) => return Err("a hero's levels only add".into()),
                (_, "add") => {
                    let levels = decimals(numbers);
                    quote!(Bonus::Add(#levels))
                }
                (_, "set") => {
                    let levels = decimals(numbers);
                    quote!(Bonus::Set(#levels))
                }
                (_, "percents") => {
                    let levels = decimals(numbers);
                    quote!(Bonus::PercentLevels(#levels))
                }
                (_, "times") => {
                    let factor = one()?;
                    quote!(Bonus::Times(#factor))
                }
                (_, "percent") => {
                    let percent = one()?;
                    quote!(Bonus::Percent(#percent))
                }
                (_, other) => return Err(format!("{other} is no kind of bonus")),
            };
            let key = self.grantor.key();
            Ok(quote!((#key, #bonus)))
        }
    }

    impl Grantor {
        fn key(&self) -> String {
            match self {
                Grantor::Talent { key, .. } => key.clone(),
                Grantor::Scepter(None) => "special_bonus_scepter".into(),
                Grantor::Scepter(Some(option)) => format!("special_bonus_scepter_{option}"),
                Grantor::Shard(None) => "special_bonus_shard".into(),
                Grantor::Shard(Some(option)) => format!("special_bonus_shard_{option}"),
                Grantor::HeroLevels(_) => "hero_levelup".into(),
            }
        }

        fn reference(&self) -> TokenStream {
            let number = |option: &u8| Literal::u8_unsuffixed(*option);
            match self {
                Grantor::Talent { slot, key } => {
                    let slot = slot.as_ref().map_or_else(
                        || quote!(BonusRef::NO_SLOT),
                        |slot| number(slot).into_token_stream(),
                    );
                    quote!(BonusRef::Talent { slot: #slot, key: #key })
                }
                Grantor::Scepter(None) => quote!(BonusRef::Scepter),
                Grantor::Shard(None) => quote!(BonusRef::Shard),
                Grantor::HeroLevels(_) => quote!(BonusRef::HeroLevel),
                Grantor::Scepter(Some(option)) => {
                    let option = number(option);
                    quote!(BonusRef::scepter_choice(#option))
                }
                Grantor::Shard(Some(option)) => {
                    let option = number(option);
                    quote!(BonusRef::shard_choice(#option))
                }
            }
        }
    }

    impl Number {
        /// The number `text` writes, with at most three decimal places.
        fn of(negative: bool, text: &str) -> Result<Self, String> {
            let (whole, places) = text.split_once('.').unwrap_or((text, ""));
            if places.len() > 3 || (places.is_empty() && text.contains('.')) {
                return Err(format!("{text} has not one to three decimal places"));
            }
            let thousandths = format!("{whole}{places:0<3}");
            let number: i32 = thousandths
                .parse()
                .map_err(|error| format!("{text}: {error}"))?;
            Ok(Self(if negative { -number } else { number }))
        }

        fn decimal(&self) -> TokenStream {
            let thousandths = Literal::i32_unsuffixed(self.0);
            quote!(Dec(#thousandths))
        }

        fn span(&self) -> Result<TokenStream, String> {
            let millis = u32::try_from(self.0).map_err(|_| "a negative span")?;
            let millis = Literal::u32_unsuffixed(millis);
            Ok(quote!(Ms(#millis)))
        }

        fn whole(&self) -> Result<TokenStream, String> {
            if self.0 % 1000 != 0 {
                return Err(format!("{} thousandths is no whole number", self.0));
            }
            Ok(Literal::i32_unsuffixed(self.0 / 1000).into_token_stream())
        }
    }

    fn list(
        numbers: &[Number],
        write: fn(&Number) -> Result<TokenStream, String>,
    ) -> Result<TokenStream, String> {
        let numbers = numbers.iter().map(write).collect::<Result<Vec<_>, _>>()?;
        Ok(quote!(&[#(#numbers),*]))
    }

    fn decimals(numbers: &[Number]) -> TokenStream {
        let numbers = numbers.iter().map(Number::decimal);
        quote!(&[#(#numbers),*])
    }

    fn union(ty: &str, flags: &[Ident]) -> TokenStream {
        let ty = format_ident!("{ty}");
        let mut flags = flags.iter();
        let first = flags
            .next()
            .map_or_else(|| quote!(#ty::NONE), |flag| quote!(#ty::#flag));
        quote!(#first #(.and(#ty::#flags))*)
    }

    fn parsed<T: Parse>(mac: &syn::Macro) -> Result<T, String> {
        syn::parse2(mac.tokens.clone())
            .map_err(|error| format!("{}!: {error}", mac.path.to_token_stream()))
    }

    /// `ROW = "key"`, which every row opens with.
    fn head(input: ParseStream<'_>) -> syn::Result<(Ident, String)> {
        let row = input.parse()?;
        input.parse::<Token![=]>()?;
        Ok((row, input.parse::<LitStr>()?.value()))
    }

    fn separated<T: Parse>(input: ParseStream<'_>) -> syn::Result<Vec<T>> {
        Ok(Punctuated::<T, Token![,]>::parse_terminated(input)?
            .into_iter()
            .collect())
    }

    /// `name: [...],`, one of the lists a hero's row ends with.
    fn named_list<T: Parse>(input: ParseStream<'_>, name: &str) -> syn::Result<Vec<T>> {
        let field: Ident = input.parse()?;
        if field != name {
            return Err(syn::Error::new(field.span(), format!("expected {name}")));
        }
        input.parse::<Token![:]>()?;
        let content;
        bracketed!(content in input);
        input.parse::<Token![,]>()?;
        separated(&content)
    }

    impl Parse for Hero {
        fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
            let (row, key) = head(input)?;
            let content;
            braced!(content in input);
            Ok(Self {
                row,
                key,
                fields: separated(&content)?,
                abilities: named_list(input, "abilities")?,
                script_slots: named_list(input, "script_slots")?,
                talents: named_list(input, "talents")?,
            })
        }
    }

    impl Parse for Ability {
        fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
            let (row, key) = head(input)?;
            let content;
            braced!(content in input);
            let fields = separated(&content)?;
            let mut typed = None;
            let mut values = Vec::new();
            if !input.is_empty() {
                let name: Ident = input.parse()?;
                if name != "values" {
                    input.parse::<Token![:]>()?;
                    typed = Some((name, input.parse()?));
                }
                let content;
                braced!(content in input);
                values = separated::<Value>(&content)?;
                if typed.is_none()
                    && let Some(field) = values.iter().find_map(|value| value.field.as_ref())
                {
                    return Err(syn::Error::new(field.span(), "a field without its struct"));
                }
            }
            Ok(Self {
                row,
                key,
                fields,
                typed,
                values,
            })
        }
    }

    impl Parse for Field {
        fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
            let name = input.parse()?;
            input.parse::<Token![:]>()?;
            let setting = if input.peek(Bracket) {
                let content;
                bracketed!(content in input);
                if content.peek(Ident) {
                    Setting::Names(separated(&content)?)
                } else {
                    Setting::Numbers(separated(&content)?)
                }
            } else if input.peek(LitBool) {
                Setting::Flag(input.parse()?)
            } else if input.peek(LitStr) {
                Setting::Text(input.parse()?)
            } else if input.peek(Ident) {
                Setting::Name(input.parse()?)
            } else {
                Setting::Number(input.parse()?)
            };
            Ok(Self { name, setting })
        }
    }

    impl Parse for Value {
        fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
            let field: Option<Ident> = if input.peek(Token![_]) {
                input.parse::<Token![_]>()?;
                None
            } else {
                Some(input.parse()?)
            };
            input.parse::<Token![=]>()?;
            let content;
            bracketed!(content in input);
            let key = if content.peek(LitStr) {
                let key = content.parse::<LitStr>()?.value();
                content.parse::<Token![:]>()?;
                key
            } else {
                field
                    .as_ref()
                    .map(ToString::to_string)
                    .ok_or_else(|| content.error("a value without a field names its key"))?
            };
            let (mut aoe, mut orb) = (false, None);
            while content.peek(Ident) {
                let mark: Ident = content.parse()?;
                if mark == "aoe" {
                    aoe = true;
                } else if orb.replace(mark).is_some() {
                    return Err(content.error("a value is read at one level"));
                }
            }
            let levels = numbers(&content)?;
            let mut bonuses = Vec::new();
            while content.parse::<Option<Token![;]>>()?.is_some() {
                bonuses.push(content.parse()?);
            }
            Ok(Self {
                field,
                key,
                aoe,
                orb,
                levels,
                bonuses,
            })
        }
    }

    impl Parse for Bonus {
        fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
            Ok(Self {
                grantor: input.parse()?,
                kind: input.parse()?,
                numbers: numbers(input)?,
            })
        }
    }

    impl Parse for Grantor {
        fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
            let name: Ident = input.parse()?;
            let mut of = Vec::new();
            if input.peek(Paren) {
                let content;
                parenthesized!(content in input);
                of = separated::<Lit>(&content)?;
            }
            let error = || syn::Error::new(name.span(), format!("{name} grants no bonus so"));
            let number = |lit: &Lit| match lit {
                Lit::Int(number) => number.base10_parse::<u8>(),
                _ => Err(error()),
            };
            // A numbered option counts from one: the plain key is the upgrade itself.
            let option = |of: &[Lit]| match of {
                [] => Ok(None),
                [one] => number(one).and_then(|n| if n > 0 { Ok(Some(n)) } else { Err(error()) }),
                _ => Err(error()),
            };
            let talent = |slot: Option<u8>, key: &LitStr| {
                let key = key.value();
                let upgrade = ["special_bonus_scepter", "special_bonus_shard"]
                    .iter()
                    .filter_map(|upgrade| key.strip_prefix(upgrade))
                    .any(|rest| rest.is_empty() || is_option(rest));
                if upgrade || key == "hero_levelup" {
                    return Err(error());
                }
                Ok(Grantor::Talent { slot, key })
            };
            match (name.to_string().as_str(), of.as_slice()) {
                ("scepter", of) => Ok(Grantor::Scepter(option(of)?)),
                ("shard", of) => Ok(Grantor::Shard(option(of)?)),
                ("hero_levels", [every]) => match number(every)? {
                    0 => Err(error()),
                    every => Ok(Grantor::HeroLevels(every)),
                },
                ("talent", [Lit::Str(key)]) => talent(None, key),
                ("talent", [slot, Lit::Str(key)]) => match number(slot)? {
                    slot if slot < TALENT_SLOTS => talent(Some(slot), key),
                    _ => Err(error()),
                },
                _ => Err(error()),
            }
        }
    }

    /// Whether what follows an upgrade's key numbers one of its options: `_2`.
    fn is_option(rest: &str) -> bool {
        rest.strip_prefix('_')
            .is_some_and(|digits| digits.parse::<u8>().is_ok_and(|option| option > 0))
    }

    impl Parse for Number {
        fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
            let negative = input.parse::<Option<Token![-]>>()?.is_some();
            let (span, suffix, text) = match input.parse()? {
                Lit::Int(number) => (number.span(), number.suffix().len(), number.to_string()),
                Lit::Float(number) => (number.span(), number.suffix().len(), number.to_string()),
                other => return Err(syn::Error::new(other.span(), "expected a number")),
            };
            if suffix > 0 {
                return Err(syn::Error::new(span, "a script's number has no suffix"));
            }
            Number::of(negative, &text).map_err(|error| syn::Error::new(span, error))
        }
    }

    /// Numbers up to what no longer is one.
    fn numbers(input: ParseStream<'_>) -> syn::Result<Vec<Number>> {
        let mut numbers = vec![input.parse()?];
        while input.parse::<Option<Token![,]>>()?.is_some() {
            numbers.push(input.parse()?);
        }
        Ok(numbers)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn expanded(text: &str) -> String {
            let table = Table::read(text).expect("a readable table");
            let mut file = table.expand().expect("a table that stands for Rust");
            file.items.drain(..2);
            prettyplease::unparse(&file)
        }

        fn refusal(text: &str) -> String {
            match Table::read(text).and_then(|table| table.expand()) {
                Ok(_) => panic!("{text} was read"),
                Err(error) => error,
            }
        }

        fn rust(text: &str) -> String {
            prettyplease::unparse(&syn::parse_file(text).expect("valid Rust"))
        }

        #[test]
        fn an_ability_row_stands_for_its_row_its_struct_and_its_values() {
            let row = r#"ability_row! {
                X_GUST = "x_gust" {
                    behavior: [UNIT_TARGET, CHANNELLED],
                    ultimate: true,
                    max_level: 3,
                    cast_point: [0.25],
                    cast_range: [600, 700],
                    damage: Magical,
                    pierces_immunity: false,
                    dispel: Basic,
                    target_team: Enemy,
                    target_types: [HERO],
                    linked: "x_gust_end",
                }
                X_GUST_V: XGustValues {
                    radius = [aoe 275.5; talent(7, "special_bonus_unique_x_1") add 70],
                    _ = ["max_level": 4; scepter percents 10, 20],
                    slow = [-10, -20; shard set -40.125; talent("special_bonus_x_gone") percent -15],
                    ability_cooldown = ["AbilityCooldown": 12; scepter times 0.5],
                    chill = [quas 1, 2; scepter(2) add 3; shard(1) add 4; hero_levels(5) add 1.5],
                }
            }"#;
            let expected = r#"
                pub const X_GUST: AbilityData = AbilityData {
                    key: "x_gust",
                    behavior: Behavior::UNIT_TARGET.and(Behavior::CHANNELLED),
                    ultimate: true,
                    max_level: 3,
                    cast_point: &[Ms(250)],
                    cast_range: &[600, 700],
                    damage: Some(DamageKind::Magical),
                    pierces_immunity: Some(false),
                    dispel: Dispel::Basic,
                    target_team: Some(TargetTeam::Enemy),
                    target_types: UnitTargets::HERO,
                    linked: Some("x_gust_end"),
                    values: &[
                        AbilityValue {
                            name: "radius",
                            levels: &[Dec(275500)],
                            bonuses: &[("special_bonus_unique_x_1", Bonus::Add(&[Dec(70000)]))],
                            aoe: true,
                            level_key: LevelKey::Rank,
                        },
                        AbilityValue {
                            name: "max_level",
                            levels: &[Dec(4000)],
                            bonuses: &[
                                ("special_bonus_scepter", Bonus::PercentLevels(&[Dec(10000), Dec(20000)])),
                            ],
                            aoe: false,
                            level_key: LevelKey::Rank,
                        },
                        AbilityValue {
                            name: "slow",
                            levels: &[Dec(-10000), Dec(-20000)],
                            bonuses: &[
                                ("special_bonus_shard", Bonus::Set(&[Dec(-40125)])),
                                ("special_bonus_x_gone", Bonus::Percent(Dec(-15000))),
                            ],
                            aoe: false,
                            level_key: LevelKey::Rank,
                        },
                        AbilityValue {
                            name: "AbilityCooldown",
                            levels: &[Dec(12000)],
                            bonuses: &[("special_bonus_scepter", Bonus::Times(Dec(500)))],
                            aoe: false,
                            level_key: LevelKey::Rank,
                        },
                        AbilityValue {
                            name: "chill",
                            levels: &[Dec(1000), Dec(2000)],
                            bonuses: &[
                                ("special_bonus_scepter_2", Bonus::Add(&[Dec(3000)])),
                                ("special_bonus_shard_1", Bonus::Add(&[Dec(4000)])),
                                ("hero_levelup", Bonus::HeroLevels { add: Dec(1500), every: 5 }),
                            ],
                            aoe: false,
                            level_key: LevelKey::Quas,
                        },
                    ],
                    ..AbilityData::DEFAULT
                };
                #[doc = "The values of [`X_GUST`], one field a key."]
                #[derive(Clone, Copy, Debug)]
                pub struct XGustValues {
                    pub radius: Lv,
                    pub slow: Lv,
                    pub ability_cooldown: Lv,
                    pub chill: Lv,
                }
                #[doc = "The values of [`X_GUST`]."]
                pub const X_GUST_V: XGustValues = {
                    let values = X_GUST.values;
                    XGustValues {
                        radius: Lv {
                            value: &values[0],
                            bonus: &[BonusRef::Talent { slot: 7, key: "special_bonus_unique_x_1" }],
                        },
                        slow: Lv {
                            value: &values[2],
                            bonus: &[
                                BonusRef::Shard,
                                BonusRef::Talent { slot: BonusRef::NO_SLOT, key: "special_bonus_x_gone" },
                            ],
                        },
                        ability_cooldown: Lv { value: &values[3], bonus: &[BonusRef::Scepter] },
                        chill: Lv {
                            value: &values[4],
                            bonus: &[
                                BonusRef::scepter_choice(2),
                                BonusRef::shard_choice(1),
                                BonusRef::HeroLevel,
                            ],
                        },
                    }
                };
            "#;
            assert_eq!(expanded(row), rust(expected));
        }

        #[test]
        fn a_row_with_no_readable_value_has_no_struct_and_what_stands_beside_it_stays() {
            let rows = r#"
                ability_row! { X_BARE = "x_bare" { innate: true, } }
                ability_row! { X_MUTE = "x_mute" {} values { _ = ["value": 0], } }
                pub const X_RAW: &str = "0.0871";
            "#;
            let expected = r#"
                pub const X_BARE: AbilityData =
                    AbilityData { key: "x_bare", innate: true, ..AbilityData::DEFAULT };
                pub const X_MUTE: AbilityData = AbilityData {
                    key: "x_mute",
                    values: &[AbilityValue {
                        name: "value",
                        levels: &[Dec(0)],
                        bonuses: &[],
                        aoe: false,
                        level_key: LevelKey::Rank,
                    }],
                    ..AbilityData::DEFAULT
                };
                pub const X_RAW: &str = "0.0871";
            "#;
            assert_eq!(expanded(rows), rust(expected));
        }

        #[test]
        fn a_hero_row_lists_its_abilities_by_their_rows() {
            let rows = r#"
                hero_row! {
                    X = "npc_dota_hero_x" {
                        primary: Universal,
                        strength: 19.5,
                        armor: -1,
                        melee: true,
                        damage_min: 21,
                        attack_rate: 1.7,
                    }
                    abilities: [X_END, X_GUST],
                    script_slots: ["x_end", "generic_hidden", "x_gust"],
                    talents: ["a", "b"],
                }
                ability_row! { X_GUST = "x_gust" {} }
                ability_row! { X_END = "x_end" {} }
            "#;
            let hero = r#"
                pub const X: HeroData = HeroData {
                    key: "npc_dota_hero_x",
                    primary: None,
                    strength: Dec(19500),
                    armor: Dec(-1000),
                    melee: true,
                    damage_min: 21,
                    attack_rate: Ms(1700),
                    abilities: &["x_end", "x_gust"],
                    script_slots: &["x_end", "generic_hidden", "x_gust"],
                    talents: ["a", "b"],
                };
                #[doc = "Every slotted ability row for `npc_dota_hero_x`."]
                pub(crate) const ABILITY_ROWS: &[&AbilityData] = &[&X_END, &X_GUST];
            "#;
            assert!(expanded(rows).starts_with(&rust(hero)));
        }

        #[test]
        fn a_talent_stands_only_where_the_heros_tree_has_it() {
            let table = |talent: &str| {
                format!(
                    r#"hero_row! {{
                        H = "npc_dota_hero_x" {{}}
                        abilities: [X],
                        script_slots: ["x"],
                        talents: ["a", "b"],
                    }}
                    ability_row! {{ X = "x" {{}} X_V: XValues {{ speed = [5; {talent} add 1], }} }}"#
                )
            };
            assert!(expanded(&table(r#"talent(1, "b")"#)).contains("slot: 1"));
            assert!(expanded(&table(r#"talent("c")"#)).contains("NO_SLOT"));
            for (talent, reason) in [
                (
                    r#"talent(0, "b")"#,
                    "x: speed: slot 0 of the tree holds a, not b",
                ),
                (
                    r#"talent(2, "b")"#,
                    "x: speed: slot 2 of the tree holds nothing, not b",
                ),
            ] {
                assert_eq!(refusal(&table(talent)), reason);
            }
        }

        #[test]
        fn a_line_that_says_nothing_known_is_refused_by_name() {
            let value = |line: &str| {
                refusal(&format!(
                    r#"ability_row! {{ X = "x" {{}} X_V: XValues {{ speed = [{line}], }} }}"#
                ))
            };
            for (line, reason) in [
                ("0.1234", "0.1234 has not one to three decimal places"),
                ("5u8", "a script's number has no suffix"),
                ("5; scepter boosts 3", "boosts is no kind of bonus"),
                ("5; scepter times 1, 2", "times takes one number"),
                ("5; scepter(0) add 1", "scepter grants no bonus so"),
                ("5; hero_levels(5) set 1", "a hero's levels only add"),
                ("5; hero_levels(0) add 1", "hero_levels grants no bonus so"),
                (r#"5; talent(8, "a") add 1"#, "talent grants no bonus so"),
                (r#"5; talent(255, "a") add 1"#, "talent grants no bonus so"),
                (
                    r#"5; talent(1, "special_bonus_shard") add 1"#,
                    "talent grants no bonus so",
                ),
                (
                    r#"5; talent("special_bonus_scepter_2") add 1"#,
                    "talent grants no bonus so",
                ),
                ("zap 5", "zap is no orb"),
            ] {
                let refused = value(line);
                assert!(refused.contains(reason), "{line}: {refused}");
            }
            for (rows, reason) in [
                (
                    r#"ability_row! { X = "x" { speed: 5, } }"#,
                    "x: speed is no field of an ability",
                ),
                (
                    r#"ability_row! { X = "x" { mana: [0.5], } }"#,
                    "x: 500 thousandths is no whole number",
                ),
                (
                    r#"ability_row! { X = "x" { cooldown: [-1], } }"#,
                    "x: a negative span",
                ),
                (
                    r#"ability_row! { X = "x" {} } ability_row! { Y = "x" {} }"#,
                    "duplicate imported key x",
                ),
                (
                    r#"ability_row! { X = "x" {} values { speed = [1], } }"#,
                    "a field without its struct",
                ),
                (
                    r#"ability_row! { X = "x" {} X_V: XValues { a = ["k": 1], b = ["k": 2], } }"#,
                    "x: duplicate value k",
                ),
                (
                    r#"abilty_row! { X = "x" {} }"#,
                    "abilty_row! is no row of an imported table",
                ),
            ] {
                let refused = refusal(rows);
                assert!(refused.contains(reason), "{rows}: {refused}");
            }
        }
    }
}
