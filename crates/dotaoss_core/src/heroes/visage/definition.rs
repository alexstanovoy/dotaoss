use crate::{State, StateRow};

unit!(540);

const fn familiar_unit(base: UnitDef, level: usize) -> UnitDef {
    let v = &data::VISAGE_SUMMON_FAMILIARS_V;
    base.with_kind(UnitKind::CreepNeutral)
        .with_flies(true)
        .with_max_hp(v.familiar_hp.at(level).int())
        .with_damage(v.familiar_attack_damage.at(level).int(), 0)
        .with_attack_range(v.familiar_attack_range.at(level).int())
        .with_attack_backswing(70)
        .with_armor(v.familiar_armor.at(level).int())
        .with_move_speed(v.familiar_base_movespeed.at(level).int())
        .with_bounty_gold(GoldRange::exactly(v.familiar_bounty.at(level).int()))
}

pub const VISAGE_FAMILIAR_UNITS: [UnitDef; 3] = [
    familiar_unit(crate::unit_data::VISAGE_FAMILIAR_1_DEF, 0),
    familiar_unit(crate::unit_data::VISAGE_FAMILIAR_2_DEF, 1),
    familiar_unit(crate::unit_data::VISAGE_FAMILIAR_3_DEF, 2),
];

abilities!(
    GRAVE_CHILL.with_block(BlockTiming::Cast),
    SOUL_ASSUMPTION.with_block(BlockTiming::Cast),
    GRAVEKEEPERS_CLOAK,
    STONE_FORM_SELF_CAST
        .with_hidden(false)
        .with_procs_magic_stick(false),
);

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

abilities!(
    SILENT_AS_THE_GRAVE.with_granted_at(1),
    SUMMON_FAMILIARS.with_behavior_flags(crate::Behavior::ALT_CASTABLE),
    SUMMON_FAMILIARS_STONE_FORM.with_hidden(false),
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        GRAVE_CHILL,
        SOUL_ASSUMPTION,
        GRAVEKEEPERS_CLOAK,
        STONE_FORM_SELF_CAST,
        SILENT_AS_THE_GRAVE,
        SUMMON_FAMILIARS,
    ],
    SILENT_AS_THE_GRAVE,
    None
);

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        dispellable: true,
        ..effect!(buff, GRAVE_CHILL_BUFF).with_stat(stats::grave_chill_buff)
    },
    effect!(dispellable_debuff, GRAVE_CHILL_DEBUFF).with_stat(stats::grave_chill_debuff),
    effect!(buff, GRAVEKEEPERS_CLOAK).with_stat(stats::gravekeepers_cloak),
    effect!(buff, GRAVEKEEPERS_CLOAK_AURA).with_stat(stats::gravekeepers_cloak),
    effect!(buff, VISAGE_STONE_FORM)
        .with_stat(stats::cloak_stone_form)
        .with_states(StateRow::always(State::INVULNERABLE.union(State::STUNNED))),
    effect!(buff, SILENT_AS_THE_GRAVE)
        .with_stat(stats::silent_as_the_grave)
        .with_states(StateRow::always(
            State::FLYING_MOVEMENT.union(State::FLYING_VISION),
        )),
    effect!(buff, SILENT_AS_THE_GRAVE_BONUS).with_stat(stats::silent_as_the_grave_bonus),
    effect!(buff, FAMILIAR_STONE_FORM)
        .with_stat(stats::familiar_stone_form)
        .with_states(StateRow::always(State::INVULNERABLE.union(State::STUNNED))),
    effect!(dispellable_debuff, VISAGE_ARMOR_REDUCTION).with_stat(stats::armor_reduction),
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
