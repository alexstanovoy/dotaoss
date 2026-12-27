//! Expands compact `hero_row!` and `ability_row!` declarations in `crates/dotaoss_data/src/heroes/`.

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
        pub fields: Vec<Field>,
        pub roles: Vec<(Ident, u8)>,
        pub abilities: Vec<Ident>,
        pub script_slots: Vec<LitStr>,
        pub talents: Vec<LitStr>,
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
        pub orb: Option<Ident>,
        pub display_type: Option<Ident>,
        pub damage_type_tooltip: Option<Ident>,
        pub levels: Vec<Number>,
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
                #[allow(unused_imports, reason = "generated hero module imports vary by hero")]
                use crate::{
                    AbilityData, AbilityValue, Behavior, Bonus, BonusRef, DamageTypeTooltip, Dec,
                    Dispel, DisplayType, HeroData, HeroRole, LevelKey, Lv, Ms, PerSecond,
                    TargetFlags, TargetTeam, UnitTargets,
                };
                #[allow(unused_imports, reason = "generated hero module imports vary by hero")]
                use dotaoss_proto::{Attribute, DamageKind};
                #hero
                #(#abilities)*
                #(#beside)*
            })
            .map_err(|error| error.to_string())
        }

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
            let has_attack_range_buffer =
                hero.fields.iter().any(|f| f.name == "attack_range_buffer");
            let fields = hero
                .fields
                .iter()
                .map(Field::of_hero)
                .collect::<Result<Vec<_>, _>>()?;
            let default_buffer =
                (!has_attack_range_buffer).then(|| quote!(attack_range_buffer: 0,));
            let roles = hero.roles.iter().map(|(role, level)| {
                let lvl = Literal::u8_unsuffixed(*level);
                quote!((HeroRole::#role, #lvl))
            });
            let (slots, rows) = (self.slots(hero)?, &hero.abilities);
            let (script_slots, talents) = (&hero.script_slots, &hero.talents);
            let doc = format!("Every slotted ability row for `{key}`.");
            Ok(quote! {
                pub const #row: HeroData = HeroData {
                    key: #key,
                    #(#fields,)*
                    #default_buffer
                    roles: &[#(#roles),*],
                    abilities: &[#(#slots),*],
                    script_slots: &[#(#script_slots),*],
                    talents: [#(#talents),*],
                };
                #[doc = #doc]
                pub const ABILITY_ROWS: &[&AbilityData] = &[#(&#rows),*];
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
                ("health_regen" | "mana_regen", Setting::Number(number)) => number.per_second(),
                (
                    "strength" | "strength_gain" | "agility" | "agility_gain" | "intelligence"
                    | "intelligence_gain" | "armor" | "magic_resist" | "turn_rate",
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
                ("cast_range" | "mana" | "health_cost", Setting::Numbers(numbers)) => {
                    list(numbers, Number::whole)?
                }
                ("cast_range_buffer", Setting::Number(number)) => number.whole()?,
                (
                    "ultimate" | "innate" | "granted_by_scepter" | "granted_by_shard",
                    Setting::Flag(set),
                ) => quote!(#set),
                ("pierces_immunity" | "breakable", Setting::Flag(set)) => quote!(Some(#set)),
                ("max_level", Setting::Number(number)) => number.whole()?,
                ("damage", Setting::Name(kind)) => quote!(Some(DamageKind::#kind)),
                ("dispel", Setting::Name(kind)) => quote!(Dispel::#kind),
                ("target_team", Setting::Name(team)) => quote!(Some(TargetTeam::#team)),
                ("linked" | "shared_cooldown", Setting::Text(key)) => quote!(Some(#key)),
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
            let display_type = match &self.display_type {
                None => quote!(None),
                Some(dt) => quote!(Some(DisplayType::#dt)),
            };
            let damage_type_tooltip = match &self.damage_type_tooltip {
                None => quote!(None),
                Some(dt) => quote!(Some(DamageTypeTooltip::#dt)),
            };
            Ok(quote! {
                AbilityValue {
                    name: #key,
                    levels: #levels,
                    bonuses: &[#(#bonuses),*],
                    aoe: #aoe,
                    level_key: LevelKey::#level_key,
                    display_type: #display_type,
                    damage_type_tooltip: #damage_type_tooltip,
                }
            })
        }
    }

    impl Bonus {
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

        fn per_second(&self) -> TokenStream {
            let thousandths = Literal::i32_unsuffixed(self.0);
            quote!(PerSecond::from_milli(#thousandths))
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

    struct RoleEntry(Ident, u8);
    impl Parse for RoleEntry {
        fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
            let role: Ident = input.parse()?;
            input.parse::<Token![:]>()?;
            let level: syn::LitInt = input.parse()?;
            Ok(Self(role, level.base10_parse()?))
        }
    }

    impl Parse for Hero {
        fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
            let (row, key) = head(input)?;
            let content;
            braced!(content in input);
            let fields = separated(&content)?;
            let roles = if input.fork().parse::<Ident>().is_ok_and(|id| id == "roles") {
                named_list::<RoleEntry>(input, "roles")?
                    .into_iter()
                    .map(|RoleEntry(r, l)| (r, l))
                    .collect()
            } else {
                Vec::new()
            };
            Ok(Self {
                row,
                key,
                fields,
                roles,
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
            let (mut aoe, mut orb, mut display_type, mut damage_type_tooltip) =
                (false, None, None, None);
            while content.peek(Ident) {
                let mark: Ident = content.parse()?;
                if mark == "aoe" {
                    aoe = true;
                } else if mark == "display" {
                    let arg;
                    parenthesized!(arg in content);
                    let dt: Ident = arg.parse()?;
                    if display_type.replace(dt).is_some() {
                        return Err(content.error("duplicate display(...) annotation"));
                    }
                } else if mark == "damage_tooltip" {
                    let arg;
                    parenthesized!(arg in content);
                    let dt: Ident = arg.parse()?;
                    if damage_type_tooltip.replace(dt).is_some() {
                        return Err(content.error("duplicate damage_tooltip(...) annotation"));
                    }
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
                display_type,
                damage_type_tooltip,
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
                            display_type: None,
                            damage_type_tooltip: None,
                        },
                        AbilityValue {
                            name: "max_level",
                            levels: &[Dec(4000)],
                            bonuses: &[
                                ("special_bonus_scepter", Bonus::PercentLevels(&[Dec(10000), Dec(20000)])),
                            ],
                            aoe: false,
                            level_key: LevelKey::Rank,
                            display_type: None,
                            damage_type_tooltip: None,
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
                            display_type: None,
                            damage_type_tooltip: None,
                        },
                        AbilityValue {
                            name: "AbilityCooldown",
                            levels: &[Dec(12000)],
                            bonuses: &[("special_bonus_scepter", Bonus::Times(Dec(500)))],
                            aoe: false,
                            level_key: LevelKey::Rank,
                            display_type: None,
                            damage_type_tooltip: None,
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
                            display_type: None,
                            damage_type_tooltip: None,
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
                        display_type: None,
                        damage_type_tooltip: None,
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
                    attack_range_buffer: 0,
                    roles: &[],
                    abilities: &["x_end", "x_gust"],
                    script_slots: &["x_end", "generic_hidden", "x_gust"],
                    talents: ["a", "b"],
                };
                #[doc = "Every slotted ability row for `npc_dota_hero_x`."]
                pub const ABILITY_ROWS: &[&AbilityData] = &[&X_END, &X_GUST];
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
