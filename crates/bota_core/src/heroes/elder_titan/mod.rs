//! Elder Titan (`npc_dota_hero_elder_titan`), Dota 7.42.

pub mod data;

use bota_proto::{AbilityId, DamageKind, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, AbilityValue as V, Bonus, BonusRef as R, Dec as D, EffectDef, HeroDef,
    Lv, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const ELDER_TITAN: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_ELDER_TITAN, 970);

pub const ASTRAL_SPIRIT_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepNeutral,
    creep_hero: true,
    blocks_camp: false,
    max_hp: 100 * crate::QUARTERS_A_PIP,
    move_speed: 315,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    collision: crate::rules::COURIER_COLLISION,
    bound: crate::rules::COURIER_BOUND,
    invulnerable: true,
    forced_move_immune: true,
    ancient: true,
    tree_walking: true,
    innate: &[crate::ModifierKind::Phased],
    ..crate::unit::BARE_UNIT
};

/// Astral Spirit's Echo Stomp from the hero script in client 6997.
pub const ELDER_TITAN_ECHO_STOMP_SPIRIT: AbilityData = AbilityData {
    key: "elder_titan_echo_stomp_spirit",
    damage: Some(DamageKind::Magical),
    values: &[
        V::plain_aoe("radius", &[D::of("475")]),
        V::plain(
            "sleep_duration",
            &[D::of("2"), D::of("3"), D::of("4"), D::of("5")],
        ),
        V::with(
            "stomp_damage",
            &[D::of("60"), D::of("100"), D::of("140"), D::of("180")],
            &[(
                "special_bonus_unique_elder_titan_2",
                Bonus::Add(&[D::of("65")]),
            )],
        ),
        V::with(
            "wake_damage_limit",
            &[D::of("100"), D::of("150"), D::of("200"), D::of("250")],
            &[(
                "special_bonus_unique_elder_titan_4",
                Bonus::Add(&[D::of("210")]),
            )],
        ),
    ],
    ..AbilityData::DEFAULT
};

/// The values of [`ELDER_TITAN_ECHO_STOMP_SPIRIT`] a stomp reads, which the generated tables do
/// not carry.
#[derive(Clone, Copy, Debug)]
pub struct EchoStompSpiritValues {
    pub radius: Lv,
    pub sleep_duration: Lv,
    pub stomp_damage: Lv,
    pub wake_damage_limit: Lv,
}

/// The values of [`ELDER_TITAN_ECHO_STOMP_SPIRIT`].
pub const ELDER_TITAN_ECHO_STOMP_SPIRIT_V: EchoStompSpiritValues = EchoStompSpiritValues {
    radius: Lv::plain(ELDER_TITAN_ECHO_STOMP_SPIRIT.value("radius")),
    sleep_duration: Lv::plain(ELDER_TITAN_ECHO_STOMP_SPIRIT.value("sleep_duration")),
    stomp_damage: Lv::new(
        ELDER_TITAN_ECHO_STOMP_SPIRIT.value("stomp_damage"),
        &[R::talent(0, "special_bonus_unique_elder_titan_2")],
    ),
    wake_damage_limit: Lv::new(
        ELDER_TITAN_ECHO_STOMP_SPIRIT.value("wake_damage_limit"),
        &[R::talent(2, "special_bonus_unique_elder_titan_4")],
    ),
};

pub const ECHO_STOMP: AbilityDef =
    ability_from_data(AbilityId::ECHO_STOMP, &data::ELDER_TITAN_ECHO_STOMP).with_alt_cast(true);

pub const ANCESTRAL_SPIRIT: AbilityDef = ability_from_data(
    AbilityId::ANCESTRAL_SPIRIT,
    &data::ELDER_TITAN_ANCESTRAL_SPIRIT,
);

pub const NATURAL_ORDER: AbilityDef =
    ability_from_data(AbilityId::NATURAL_ORDER, &data::ELDER_TITAN_NATURAL_ORDER);

pub const MOVE_SPIRIT: AbilityDef =
    ability_from_data(AbilityId::MOVE_SPIRIT, &data::ELDER_TITAN_MOVE_SPIRIT)
        .with_hidden(false)
        .with_immediate(true)
        .with_ignores_channel(true)
        .with_cast_while_silenced(true)
        .with_cast_while_stunned(true);

pub const RETURN_SPIRIT: AbilityDef =
    ability_from_data(AbilityId::RETURN_SPIRIT, &data::ELDER_TITAN_RETURN_SPIRIT)
        .with_hidden(false)
        .with_immediate(true)
        .with_ignores_channel(true)
        .with_cast_while_silenced(true)
        .with_cast_while_stunned(true);

pub const EARTH_SPLITTER: AbilityDef =
    ability_from_data(AbilityId::EARTH_SPLITTER, &data::ELDER_TITAN_EARTH_SPLITTER);

pub const TALENT_CLEAVE_40: AbilityDef = ability_from_data(
    AbilityId::TALENT_CLEAVE_40,
    &super::shared_talents_data::SPECIAL_BONUS_CLEAVE_40,
)
.with_hidden(true);

pub const MOMENTUM: AbilityDef =
    ability_from_data(AbilityId::MOMENTUM, &data::ELDER_TITAN_MOMENTUM).with_granted_at(1);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ELDER_TITAN,
    key: data::NPC_DOTA_HERO_ELDER_TITAN.key,
    unit: &ELDER_TITAN,
    abilities: &[
        AbilityId::ECHO_STOMP,
        AbilityId::ANCESTRAL_SPIRIT,
        AbilityId::NATURAL_ORDER,
        AbilityId::MOVE_SPIRIT,
        AbilityId::RETURN_SPIRIT,
        AbilityId::EARTH_SPLITTER,
        AbilityId::MOMENTUM,
    ],
    innate: Some(AbilityId::MOMENTUM),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::ECHO_STOMP_SLEEP.0,
            "modifier_elder_titan_echo_stomp",
        )
    },
    EffectDef {
        dispellable: true,
        ..buff(
            EffectId::ANCESTRAL_SPIRIT_BUFF.0,
            "modifier_elder_titan_ancestral_spirit_buff",
        )
    },
    buff(
        EffectId::ANCESTRAL_SPIRIT_IMMUNITY.0,
        "modifier_elder_titan_ancestral_spirit_immunity",
    ),
    EffectDef {
        per_source: true,
        ..debuff(
            EffectId::NATURAL_ORDER_ARMOR.0,
            "modifier_elder_titan_natural_order_armor",
        )
    },
    EffectDef {
        per_source: true,
        ..debuff(
            EffectId::NATURAL_ORDER_MAGIC_RESIST.0,
            "modifier_elder_titan_natural_order_magic_resistance",
        )
    },
    dispellable_debuff(
        EffectId::EARTH_SPLITTER.0,
        "modifier_elder_titan_earth_splitter",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ECHO_STOMP,
        ANCESTRAL_SPIRIT,
        NATURAL_ORDER,
        MOVE_SPIRIT,
        RETURN_SPIRIT,
        TALENT_CLEAVE_40,
        EARTH_SPLITTER,
        MOMENTUM,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ELDER_TITAN,
    ability_data: data::ABILITY_ROWS,
};
