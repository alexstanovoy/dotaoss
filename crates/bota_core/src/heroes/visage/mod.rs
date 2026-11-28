//! Visage (`npc_dota_hero_visage`), Dota 7.42a.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, AbilityValue as V, Behavior as B, BlockTiming, Dec as D, EffectDef,
    GoldRange, HeroDef, Lv, Ms, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const VISAGE: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_VISAGE, 540);

const fn familiar_unit(level: usize) -> UnitDef {
    let hp = data::VISAGE_SUMMON_FAMILIARS
        .value("familiar_hp")
        .at(level)
        .int();
    let armor = data::VISAGE_SUMMON_FAMILIARS
        .value("familiar_armor")
        .at(level)
        .int();
    let dmg = data::VISAGE_SUMMON_FAMILIARS
        .value("familiar_attack_damage")
        .at(level)
        .int();
    let range = data::VISAGE_SUMMON_FAMILIARS
        .value("familiar_attack_range")
        .at(level)
        .int();
    let ms = data::VISAGE_SUMMON_FAMILIARS
        .value("familiar_base_movespeed")
        .at(level)
        .int();
    let bounty = data::VISAGE_SUMMON_FAMILIARS
        .value("familiar_bounty")
        .at(level)
        .int();
    UnitDef {
        kind: UnitKind::CreepNeutral,
        creep_hero: true,
        max_hp: if hp > 0 { hp } else { 450 },
        max_mana: 0,
        damage: if dmg > 0 { dmg } else { 25 },
        damage_spread: 0,
        attack_range: if range > 0 { range } else { 180 },
        acquisition: 400,
        attack_time: 500,
        attack_speed: 100,
        attack_point: 330,
        attack_backswing: 70,
        projectile_speed: Some(900),
        armor,
        magic_resist_pct: 35,
        move_speed: if ms > 0 { ms } else { 430 },
        turn_rate: crate::rules::TURN_RATE_BRADS,
        day_vision: 400,
        night_vision: 400,
        collision: crate::rules::MELEE_CREEP_COLLISION,
        bound: crate::rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange::exactly(bounty),
        bounty_xp: 41,
        ..crate::unit::BARE_UNIT
    }
}

pub const VISAGE_FAMILIAR_UNITS: [UnitDef; 3] =
    [familiar_unit(0), familiar_unit(1), familiar_unit(2)];

pub const GRAVE_CHILL: AbilityDef =
    ability_from_data(AbilityId::GRAVE_CHILL, &data::VISAGE_GRAVE_CHILL)
        .with_block(BlockTiming::Cast);

pub const SOUL_ASSUMPTION: AbilityDef =
    ability_from_data(AbilityId::SOUL_ASSUMPTION, &data::VISAGE_SOUL_ASSUMPTION)
        .with_block(BlockTiming::Cast);

pub const GRAVEKEEPERS_CLOAK: AbilityDef = ability_from_data(
    AbilityId::GRAVEKEEPERS_CLOAK,
    &data::VISAGE_GRAVEKEEPERS_CLOAK,
);

pub const STONE_FORM_SELF_CAST: AbilityDef = ability_from_data(
    AbilityId::STONE_FORM_SELF_CAST,
    &data::VISAGE_STONE_FORM_SELF_CAST,
)
.with_hidden(false)
.with_procs_magic_stick(false);

pub const VISAGE_CLOAK_STONE_FORM: AbilityData = AbilityData {
    key: "visage_gravekeepers_cloak_stone_form",
    behavior: B::NO_TARGET.and(B::IMMEDIATE),
    max_level: 1,
    ..data::VISAGE_STONE_FORM_SELF_CAST
};

pub const VISAGE_SUMMON_FAMILIARS_RECALL: AbilityData = AbilityData {
    key: "visage_summon_familiars_recall",
    behavior: B::NOT_LEARNABLE
        .and(B::NO_TARGET)
        .and(B::IMMEDIATE)
        .and(B::IGNORE_CHANNEL),
    max_level: 1,
    cooldown: &[Ms::secs("10")],
    values: &[V::plain("recall_duration", &[D::of("4")])],
    ..AbilityData::DEFAULT
};

/// The values of [`VISAGE_CLOAK_STONE_FORM`], which the generated tables do not carry.
pub const VISAGE_CLOAK_STONE_FORM_V: data::VisageStoneFormSelfCastValues =
    data::VisageStoneFormSelfCastValues {
        stun_radius: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("stun_radius")),
        stun_delay: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("stun_delay")),
        stun_damage: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("stun_damage")),
        stun_duration: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("stun_duration")),
        stone_duration: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("stone_duration")),
        hp_regen: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("hp_regen")),
    };

/// How long a familiar takes to recall: the value of [`VISAGE_SUMMON_FAMILIARS_RECALL`].
pub const VISAGE_SUMMON_FAMILIARS_RECALL_DURATION: Lv =
    Lv::plain(VISAGE_SUMMON_FAMILIARS_RECALL.value("recall_duration"));

pub const CLOAK_STONE_FORM: AbilityDef =
    ability_from_data(AbilityId::CLOAK_STONE_FORM, &VISAGE_CLOAK_STONE_FORM).with_shard(true);

pub const SUMMON_FAMILIARS_RECALL: AbilityDef = ability_from_data(
    AbilityId::SUMMON_FAMILIARS_RECALL,
    &VISAGE_SUMMON_FAMILIARS_RECALL,
);

pub const SILENT_AS_THE_GRAVE: AbilityDef = ability_from_data(
    AbilityId::SILENT_AS_THE_GRAVE,
    &data::VISAGE_SILENT_AS_THE_GRAVE,
)
.with_granted_at(1);

pub const SUMMON_FAMILIARS: AbilityDef =
    ability_from_data(AbilityId::SUMMON_FAMILIARS, &data::VISAGE_SUMMON_FAMILIARS)
        .with_alt_cast(true);

pub const SUMMON_FAMILIARS_STONE_FORM: AbilityDef = ability_from_data(
    AbilityId::SUMMON_FAMILIARS_STONE_FORM,
    &data::VISAGE_SUMMON_FAMILIARS_STONE_FORM,
)
.with_hidden(false);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::VISAGE,
    key: data::NPC_DOTA_HERO_VISAGE.key,
    unit: &VISAGE,
    abilities: &[
        AbilityId::GRAVE_CHILL,
        AbilityId::SOUL_ASSUMPTION,
        AbilityId::GRAVEKEEPERS_CLOAK,
        AbilityId::CLOAK_STONE_FORM,
        AbilityId::SILENT_AS_THE_GRAVE,
        AbilityId::SUMMON_FAMILIARS,
        AbilityId::STONE_FORM_SELF_CAST,
    ],
    innate: Some(AbilityId::SILENT_AS_THE_GRAVE),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        dispellable: true,
        ..buff(
            EffectId::GRAVE_CHILL_BUFF.0,
            "modifier_visage_grave_chill_buff",
        )
    },
    dispellable_debuff(
        EffectId::GRAVE_CHILL_DEBUFF.0,
        "modifier_visage_grave_chill_debuff",
    ),
    buff(
        EffectId::GRAVEKEEPERS_CLOAK.0,
        "modifier_visage_gravekeepers_cloak",
    ),
    buff(
        EffectId::GRAVEKEEPERS_CLOAK_AURA.0,
        "modifier_visage_gravekeepers_cloak_aura",
    ),
    buff(
        EffectId::VISAGE_STONE_FORM.0,
        "modifier_visage_stone_form_self_cast",
    ),
    buff(
        EffectId::SILENT_AS_THE_GRAVE.0,
        "modifier_visage_silent_as_the_grave",
    ),
    buff(
        EffectId::SILENT_AS_THE_GRAVE_BONUS.0,
        "modifier_visage_silent_as_the_grave_bonus",
    ),
    buff(
        EffectId::FAMILIAR_STONE_FORM.0,
        "modifier_visage_summon_familiars_stone_form_buff",
    ),
    dispellable_debuff(
        EffectId::VISAGE_ARMOR_REDUCTION.0,
        "modifier_visage_armor_reduction",
    ),
];

const ABILITY_DATA: [&AbilityData; data::ABILITY_ROWS.len() + 2] = {
    let mut out = [&AbilityData::DEFAULT; data::ABILITY_ROWS.len() + 2];
    let mut i = 0;
    while i < data::ABILITY_ROWS.len() {
        out[i] = data::ABILITY_ROWS[i];
        i += 1;
    }
    out[data::ABILITY_ROWS.len()] = &VISAGE_CLOAK_STONE_FORM;
    out[data::ABILITY_ROWS.len() + 1] = &VISAGE_SUMMON_FAMILIARS_RECALL;
    out
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        GRAVE_CHILL,
        SOUL_ASSUMPTION,
        GRAVEKEEPERS_CLOAK,
        STONE_FORM_SELF_CAST,
        SILENT_AS_THE_GRAVE,
        SUMMON_FAMILIARS,
        SUMMON_FAMILIARS_STONE_FORM,
        CLOAK_STONE_FORM,
        SUMMON_FAMILIARS_RECALL,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_VISAGE,
    ability_data: &ABILITY_DATA,
};
