//! Lone Druid (`npc_dota_hero_lone_druid`) and his Spirit Bear, Dota 7.42a.

pub mod data;

use bota_proto::{AbilityId, Attributes, EffectId, Fixed, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, AbilityValue as V, Behavior as B, Bonus, BonusRef, Dec as D,
    EffectDef, GoldRange, Growth, HeroDef, Lv, Ms, UnitDef, ability_from_data, per_tick_of,
    turn_rate_brads, unit_from_hero_data,
};

pub const LONE_DRUID: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LONE_DRUID, 540);

/// `npc_dota_lone_druid_bear1` from `npc_units.txt`, its health, attack time, armor, magic
/// resistance and speed as Summon Spirit Bear's values give them. It starts with no attributes
/// and gains 4.5 / 4.5 / 0.5 per druid level; universal, so its primary attribute is absent.
/// The script has no attack backswing, so the rest of the 1.5 s attack time is used.
pub const SPIRIT_BEAR_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepNeutral,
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
pub const SPIRIT_BEAR: AbilityDef =
    ability_from_data(AbilityId::SPIRIT_BEAR, &data::LONE_DRUID_SPIRIT_BEAR)
        .with_granted_at(1)
        .unstealable();
pub const TRUE_FORM: AbilityDef =
    ability_from_data(AbilityId::LONE_DRUID_TRUE_FORM, &data::LONE_DRUID_TRUE_FORM);

/// `lone_druid_spirit_bear_return` from the hero script.
pub const LONE_DRUID_SPIRIT_BEAR_RETURN: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_return",
    behavior: B::NO_TARGET.and(B::ROOT_DISABLES).and(B::CHANNELLED),
    max_level: 1,
    cast_point: &[Ms::secs("0")],
    channel: &[Ms::secs("3")],
    cooldown: &[Ms::secs("30")],
    mana: &[0],
    ..AbilityData::DEFAULT
};

/// `lone_druid_spirit_bear_entangle` (Entangling Claws) from the hero script.
pub const LONE_DRUID_SPIRIT_BEAR_ENTANGLE: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_entangle",
    behavior: B::PASSIVE.and(B::NOT_LEARNABLE),
    damage: Some(bota_proto::DamageKind::Magical),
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
    values: &[V::with(
        "bonus_building_damage",
        &[D::of("20")],
        &[(
            "special_bonus_unique_lone_druid_spirit_bear_demolish",
            Bonus::Add(&[D::of("15")]),
        )],
    )],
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
/// Demolish's extra damage to buildings: the value of [`LONE_DRUID_SPIRIT_BEAR_DEMOLISH`], with
/// a talent no tree of 6997 holds.
pub const LONE_DRUID_SPIRIT_BEAR_DEMOLISH_BONUS: Lv = Lv::new(
    LONE_DRUID_SPIRIT_BEAR_DEMOLISH.value("bonus_building_damage"),
    &[BonusRef::talent(
        BonusRef::NO_SLOT,
        "special_bonus_unique_lone_druid_spirit_bear_demolish",
    )],
);

pub const SPIRIT_BEAR_RETURN: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_RETURN,
    &LONE_DRUID_SPIRIT_BEAR_RETURN,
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

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LONE_DRUID,
    key: data::NPC_DOTA_HERO_LONE_DRUID.key,
    unit: &LONE_DRUID,
    abilities: &[
        AbilityId::LONE_DRUID_ENTANGLE,
        AbilityId::LONE_DRUID_SPIRIT_LINK,
        AbilityId::LONE_DRUID_SAVAGE_ROAR,
        AbilityId::SPIRIT_BEAR,
        AbilityId::LONE_DRUID_TRUE_FORM,
    ],
    innate: Some(AbilityId::SPIRIT_BEAR),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::LONE_DRUID_ENTANGLED.0,
        "modifier_lone_druid_spirit_bear_entangle_effect",
    ),
    buff(
        EffectId::LONE_DRUID_ENTANGLE_BUFF.0,
        "modifier_lone_druid_entangle_buff",
    ),
    dispellable_debuff(
        EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR.0,
        "modifier_lone_druid_savage_roar",
    ),
    buff(
        EffectId::LONE_DRUID_SPIRIT_LINK_SPEED.0,
        "modifier_lone_druid_spirit_link",
    ),
    buff(
        EffectId::LONE_DRUID_TRUE_FORM.0,
        "modifier_lone_druid_true_form",
    ),
    buff(
        EffectId::SPIRIT_BEAR_RETURN.0,
        "modifier_lone_druid_spirit_bear_return",
    ),
];

const EXTRA_ROWS: [&AbilityData; 5] = [
    &LONE_DRUID_SPIRIT_BEAR_RETURN,
    &LONE_DRUID_SPIRIT_BEAR_ENTANGLE,
    &LONE_DRUID_SAVAGE_ROAR_BEAR,
    &LONE_DRUID_SPIRIT_BEAR_DEMOLISH,
    &LONE_DRUID_SPIRIT_BEAR_SPIRIT_LINK,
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
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LONE_DRUID,
    ability_data: &ABILITY_DATA,
};
