unit!(540);

/// `npc_dota_lone_druid_bear1` from `npc_units.txt`, its health, attack time, armor, magic
/// resistance and speed as Summon Spirit Bear's values give them. It starts with no attributes
/// and gains 4.5 / 4.5 / 0.5 per druid level; universal, so its primary attribute is absent.
/// The script has no attack backswing, so the rest of the 1.5 s attack time is used.
pub const SPIRIT_BEAR_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_lone_druid_bear1"),
    kind: UnitKind::CreepNeutral,
    creep_hero: true,
    attributes: Attributes::ZERO,
    primary: None,
    max_hp: data::LONE_DRUID_SPIRIT_BEAR_V.bear_hp.first().int(),
    max_mana: 300,
    hp_regen: per_tick_of(D::of("1.5")),
    mana_regen: per_tick_of(D::of("0.5")),
    damage: 28,
    damage_spread: 0,
    attack_range: 150,
    acquisition: 500,
    attack_time: data::LONE_DRUID_SPIRIT_BEAR_V.bear_bat.first().0 as u32,
    attack_speed: 110,
    attack_point: 430,
    attack_backswing: 570,
    projectile_speed: None,
    armor: data::LONE_DRUID_SPIRIT_BEAR_V.bear_armor.first().int(),
    magic_resist_pct: data::LONE_DRUID_SPIRIT_BEAR_V
        .bear_magic_resistance
        .first()
        .int(),
    move_speed: data::LONE_DRUID_SPIRIT_BEAR_V.bear_movespeed.first().int(),
    turn_rate: turn_rate_brads(D::of("0.6")),
    day_vision: 1800,
    night_vision: 800,
    collision: 70,
    bound: 70,
    bounty_gold: GoldRange::exactly(300),
    bounty_xp: 300,
    per_level: Growth {
        attributes: Attributes {
            strength: Fixed::from_ratio(9, 2),
            agility: Fixed::from_ratio(9, 2),
            intelligence: Fixed::from_ratio(1, 2),
        },
        ..crate::unit::NO_GROWTH
    },
    ..crate::unit::BARE_UNIT
};

pub const ENTANGLE: AbilityDef =
    ability_from_data(AbilityId::LONE_DRUID_ENTANGLE, &data::LONE_DRUID_ENTANGLE);
pub const SPIRIT_LINK: AbilityDef = ability_from_data(
    AbilityId::LONE_DRUID_SPIRIT_LINK,
    &data::LONE_DRUID_SPIRIT_LINK,
);
pub const SAVAGE_ROAR: AbilityDef = ability_from_data(
    AbilityId::LONE_DRUID_SAVAGE_ROAR,
    &data::LONE_DRUID_SAVAGE_ROAR,
);
abilities!(SPIRIT_BEAR.with_granted_at(1).unstealable(),);
pub const TRUE_FORM: AbilityDef =
    ability_from_data(AbilityId::LONE_DRUID_TRUE_FORM, &data::LONE_DRUID_TRUE_FORM);

/// The Spirit Bear's own talent tree: `npc_dota_lone_druid_bear1`'s `Ability10` to `Ability17`
/// in [`dotaoss_proto::TalentSlot`] order, each tier's odd `AbilityN` first, as the importer
/// orders a hero's. The bear learns it on its own at its druid's talent levels, apart from the
/// druid's tree.
pub const SPIRIT_BEAR_TALENTS: [&str; 8] = [
    "special_bonus_magic_resistance_10",
    "special_bonus_movement_speed_15",
    "special_bonus_armor_4",
    RETURN_TALENT,
    "special_bonus_hp_500",
    "special_bonus_attack_damage_30",
    ENTANGLED_TALENT,
    DEMOLISH_TALENT,
];

const RETURN_TALENT: &str = "special_bonus_unique_lone_druid_spirit_bear_return_cd";
const ENTANGLED_TALENT: &str =
    "special_bonus_unique_lone_druid_spirit_bear_damage_against_entangled";
const DEMOLISH_TALENT: &str = "special_bonus_unique_lone_druid_spirit_bear_demolish";
/// The slots of [`SPIRIT_BEAR_TALENTS`] the bear's own values name.
const ENTANGLED_SLOT: u8 = 6;
const DEMOLISH_SLOT: u8 = 7;

const _: () = {
    use crate::item_data::str_eq;
    assert!(str_eq(
        SPIRIT_BEAR_TALENTS[ENTANGLED_SLOT as usize],
        ENTANGLED_TALENT
    ));
    assert!(str_eq(
        SPIRIT_BEAR_TALENTS[DEMOLISH_SLOT as usize],
        DEMOLISH_TALENT
    ));
};

/// `lone_druid_spirit_bear_return` from the hero script. Its channel and cooldown are values,
/// so the bear's Return talent shortens them.
pub const LONE_DRUID_SPIRIT_BEAR_RETURN: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_return",
    behavior: B::NO_TARGET.and(B::ROOT_DISABLES).and(B::CHANNELLED),
    max_level: 1,
    cast_point: &[Ms::secs("0")],
    channel: &[Ms::secs("3")],
    cooldown: &[Ms::secs("30")],
    mana: &[0],
    values: &[
        V::with(
            "AbilityChannelTime",
            &[D::of("3")],
            &[(RETURN_TALENT, Bonus::Add(&[D::of("-0.5")]))],
        ),
        V::with(
            "AbilityCooldown",
            &[D::of("30")],
            &[(RETURN_TALENT, Bonus::Set(&[D::of("0.2")]))],
        ),
    ],
    ..AbilityData::DEFAULT
};

/// Summon Lone Druid, granted to Spirit Bear by its equipped Scepter in build 6997.
pub const LONE_DRUID_SPIRIT_BEAR_SUMMON_DRUID: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_summon_druid",
    behavior: B::NO_TARGET.and(B::NOT_LEARNABLE),
    max_level: 1,
    cast_point: &[Ms::secs("0.5")],
    cooldown: &[Ms::secs("120")],
    mana: &[100],
    values: &[
        V::plain("AbilityCooldown", &[D::of("120")]),
        V::plain("summon_health_pct", &[D::of("100")]),
        V::plain("summon_mana_pct", &[D::of("100")]),
        V::plain("summon_lockout", &[D::of("0.5")]),
        V::plain("bonus_attack_leash_range", &[D::of("200")]),
        V::plain("attack_leash_range_tooltip", &[D::of("1300")]),
    ],
    ..AbilityData::DEFAULT
};

/// `lone_druid_spirit_bear_entangle` (Entangling Claws) from the hero script.
pub const LONE_DRUID_SPIRIT_BEAR_ENTANGLE: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_entangle",
    behavior: B::PASSIVE.and(B::NOT_LEARNABLE),
    damage: Some(dotaoss_proto::DamageKind::Magical),
    pierces_immunity: Some(true),
    dispel: crate::Dispel::Basic,
    breakable: Some(true),
    values: &[
        V::plain(
            "entangle_duration",
            &[D::of("1.2"), D::of("1.6"), D::of("2"), D::of("2.4")],
        ),
        V::plain("damage", &[D::of("90")]),
        V::plain(
            "counter_duration",
            &[D::of("7"), D::of("8"), D::of("9"), D::of("10")],
        ),
        V::plain("hits_required", &[D::of("5")]),
    ],
    ..AbilityData::DEFAULT
};

/// `lone_druid_savage_roar_bear` from the hero script.
pub const LONE_DRUID_SAVAGE_ROAR_BEAR: AbilityData = AbilityData {
    key: "lone_druid_savage_roar_bear",
    behavior: B::NO_TARGET.and(B::NOT_LEARNABLE),
    pierces_immunity: Some(false),
    dispel: crate::Dispel::Basic,
    cast_point: &[Ms::secs("0.1")],
    cooldown: &[
        Ms::secs("38"),
        Ms::secs("32"),
        Ms::secs("26"),
        Ms::secs("20"),
    ],
    mana: &[50],
    values: &[
        V::with_aoe(
            "radius",
            &[D::of("375")],
            &[(
                "special_bonus_unique_lone_druid_savage_roar_aoe",
                Bonus::Add(&[D::of("150")]),
            )],
        ),
        V::plain("bonus_speed", &[D::of("20")]),
        V::plain(
            "duration",
            &[D::of("1.1"), D::of("1.4"), D::of("1.7"), D::of("2")],
        ),
    ],
    ..AbilityData::DEFAULT
};

/// `lone_druid_spirit_bear_demolish` from the hero script.
pub const LONE_DRUID_SPIRIT_BEAR_DEMOLISH: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_demolish",
    behavior: B::PASSIVE.and(B::NOT_LEARNABLE),
    max_level: 1,
    breakable: Some(true),
    values: &[
        V::with(
            "bonus_building_damage",
            &[D::of("20")],
            &[(DEMOLISH_TALENT, Bonus::Add(&[D::of("15")]))],
        ),
        V::with(
            "bonus_damage_against_entangled",
            &[D::of("0")],
            &[(ENTANGLED_TALENT, Bonus::Add(&[D::of("15")]))],
        ),
    ],
    ..AbilityData::DEFAULT
};

/// `special_bonus_hp_500` from `npc_abilities.txt`: a generic talent of the bear's tree that no
/// imported hero's tree holds, so the shared talent table lacks it.
pub const SPECIAL_BONUS_HP_500: AbilityData = AbilityData {
    key: "special_bonus_hp_500",
    behavior: B::PASSIVE,
    max_level: 1,
    values: &[V::plain("value", &[D::of("500")])],
    ..AbilityData::DEFAULT
};

/// `lone_druid_spirit_bear_spirit_link` from the hero script: the druid's numbers.
pub const LONE_DRUID_SPIRIT_BEAR_SPIRIT_LINK: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_spirit_link",
    behavior: B::PASSIVE.and(B::NOT_LEARNABLE),
    ..data::LONE_DRUID_SPIRIT_LINK
};

/// The radius of the bear's Savage Roar: a value of [`LONE_DRUID_SAVAGE_ROAR_BEAR`], which the
/// generated tables do not carry, widened by the druid's talent.
pub const LONE_DRUID_SAVAGE_ROAR_BEAR_RADIUS: Lv = Lv::new(
    LONE_DRUID_SAVAGE_ROAR_BEAR.value("radius"),
    &[BonusRef::talent(
        5,
        "special_bonus_unique_lone_druid_savage_roar_aoe",
    )],
);
/// How long the bear's Savage Roar frightens: a value of [`LONE_DRUID_SAVAGE_ROAR_BEAR`].
pub const LONE_DRUID_SAVAGE_ROAR_BEAR_DURATION: Lv =
    Lv::plain(LONE_DRUID_SAVAGE_ROAR_BEAR.value("duration"));
/// How much faster the bear's Savage Roar sends its victims home: a value of
/// [`LONE_DRUID_SAVAGE_ROAR_BEAR`].
pub const LONE_DRUID_SAVAGE_ROAR_BEAR_BONUS_SPEED: Lv =
    Lv::plain(LONE_DRUID_SAVAGE_ROAR_BEAR.value("bonus_speed"));
/// Demolish's extra damage to buildings, in percent: a value of
/// [`LONE_DRUID_SPIRIT_BEAR_DEMOLISH`] with the bear's own talent, read on the bear.
pub const LONE_DRUID_SPIRIT_BEAR_DEMOLISH_BONUS: Lv = Lv::new(
    LONE_DRUID_SPIRIT_BEAR_DEMOLISH.value("bonus_building_damage"),
    &[BonusRef::talent(DEMOLISH_SLOT, DEMOLISH_TALENT)],
);
/// The bear's extra damage to entangled units, in percent: none until the bear learns its
/// talent, a value of [`LONE_DRUID_SPIRIT_BEAR_DEMOLISH`] read on the bear.
pub const LONE_DRUID_SPIRIT_BEAR_ENTANGLED_BONUS: Lv = Lv::new(
    LONE_DRUID_SPIRIT_BEAR_DEMOLISH.value("bonus_damage_against_entangled"),
    &[BonusRef::talent(ENTANGLED_SLOT, ENTANGLED_TALENT)],
);

pub const SPIRIT_BEAR_RETURN: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_RETURN,
    &LONE_DRUID_SPIRIT_BEAR_RETURN,
);
pub const SPIRIT_BEAR_SUMMON_DRUID: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_SUMMON_DRUID,
    &LONE_DRUID_SPIRIT_BEAR_SUMMON_DRUID,
);
pub const SPIRIT_BEAR_ENTANGLE: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_ENTANGLE,
    &LONE_DRUID_SPIRIT_BEAR_ENTANGLE,
);
pub const SAVAGE_ROAR_BEAR: AbilityDef =
    ability_from_data(AbilityId::SAVAGE_ROAR_BEAR, &LONE_DRUID_SAVAGE_ROAR_BEAR);
pub const SPIRIT_BEAR_DEMOLISH: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_DEMOLISH,
    &LONE_DRUID_SPIRIT_BEAR_DEMOLISH,
);
pub const SPIRIT_BEAR_SPIRIT_LINK: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_SPIRIT_LINK,
    &LONE_DRUID_SPIRIT_BEAR_SPIRIT_LINK,
);
/// Spirit Bear's own Aghanim's Shard ability: Fetch. Visibility and castability are gated on
/// the bear's own consumed Shard rather than the druid's seat upgrades.
pub const SPIRIT_BEAR_FETCH: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_FETCH,
    &data::LONE_DRUID_SPIRIT_BEAR_FETCH,
)
.with_block(BlockTiming::Cast);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        LONE_DRUID_ENTANGLE,
        LONE_DRUID_SPIRIT_LINK,
        LONE_DRUID_SAVAGE_ROAR,
        SPIRIT_BEAR,
        LONE_DRUID_TRUE_FORM
    ],
    SPIRIT_BEAR,
    None
);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, LONE_DRUID_ENTANGLED)
        .with_states(crate::StateRow::always(crate::State::ROOTED)),
    effect!(buff, LONE_DRUID_ENTANGLE_BUFF),
    EffectDef {
        dynamic_allegiance: true,
        ..effect!(dispellable_debuff, LONE_DRUID_SAVAGE_ROAR_FEAR).with_stat(stats::savage_roar)
    },
    effect!(buff, LONE_DRUID_SPIRIT_LINK_SPEED).with_stat(stats::spirit_link_speed),
    EffectDef {
        inherited_by_illusions: true,
        ..effect!(buff, LONE_DRUID_TRUE_FORM).with_stat(stats::true_form)
    },
    effect!(buff, SPIRIT_BEAR_RETURN),
    effect!(buff, LONE_DRUID_STORED_SPIRIT).with_states(crate::StateRow::always(
        crate::State::OUT_OF_GAME
            .union(crate::State::HIDDEN_BODY)
            .union(crate::State::TRUESIGHT_IMMUNE)
            .union(crate::State::INVISIBLE)
            .union(crate::State::INVULNERABLE)
            .union(crate::State::ETHEREAL)
            .union(crate::State::PHASED)
            .union(crate::State::DISARMED)
            .union(crate::State::MUTED)
            .union(crate::State::ROOTED),
    )),
    EffectDef {
        dynamic_allegiance: true,
        ..effect!(dispellable_debuff, SPIRIT_BEAR_FETCH).with_states(crate::StateRow::always(
            crate::State::ROOTED.union(crate::State::PHASED),
        ))
    },
    effect!(buff, SPIRIT_BEAR_FETCH_SELF)
        .with_states(crate::StateRow::always(
            crate::State::SILENCED.union(crate::State::DISARMED),
        ))
        .with_stat(stats::spirit_bear_fetch_self),
];

const EXTRA_ROWS: [&AbilityData; 7] = [
    &LONE_DRUID_SPIRIT_BEAR_RETURN,
    &LONE_DRUID_SPIRIT_BEAR_ENTANGLE,
    &LONE_DRUID_SAVAGE_ROAR_BEAR,
    &LONE_DRUID_SPIRIT_BEAR_DEMOLISH,
    &LONE_DRUID_SPIRIT_BEAR_SPIRIT_LINK,
    &SPECIAL_BONUS_HP_500,
    &LONE_DRUID_SPIRIT_BEAR_SUMMON_DRUID,
];

const ABILITY_DATA: [&AbilityData; data::ABILITY_ROWS.len() + EXTRA_ROWS.len()] = {
    let mut out = [&AbilityData::DEFAULT; data::ABILITY_ROWS.len() + EXTRA_ROWS.len()];
    let mut i = 0;
    while i < data::ABILITY_ROWS.len() {
        out[i] = data::ABILITY_ROWS[i];
        i += 1;
    }
    let mut j = 0;
    while j < EXTRA_ROWS.len() {
        out[i + j] = EXTRA_ROWS[j];
        j += 1;
    }
    out
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ENTANGLE,
        SPIRIT_LINK,
        SAVAGE_ROAR,
        SPIRIT_BEAR,
        TRUE_FORM,
        SPIRIT_BEAR_RETURN,
        SPIRIT_BEAR_ENTANGLE,
        SAVAGE_ROAR_BEAR,
        SPIRIT_BEAR_DEMOLISH,
        SPIRIT_BEAR_SPIRIT_LINK,
        SPIRIT_BEAR_SUMMON_DRUID,
        SPIRIT_BEAR_FETCH,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LONE_DRUID,
    ability_data: &ABILITY_DATA,
};
