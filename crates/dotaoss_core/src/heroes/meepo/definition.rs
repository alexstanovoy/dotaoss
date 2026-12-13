unit!(600);

pub const EARTHBIND: crate::AbilityDef =
    ability_from_data(AbilityId::EARTHBIND, &data::MEEPO_EARTHBIND);

pub const POOF: crate::AbilityDef = ability_from_data(AbilityId::POOF, &data::MEEPO_POOF);

pub const RANSACK: crate::AbilityDef = ability_from_data(AbilityId::RANSACK, &data::MEEPO_RANSACK);

/// The Scepter's Dig.
pub const MEEPO_PETRIFY: crate::AbilityDef =
    ability_from_data(AbilityId::MEEPO_PETRIFY, &data::MEEPO_PETRIFY).with_scepter(true);

pub const GEOMANCY: crate::AbilityDef =
    ability_from_data(AbilityId::GEOMANCY, &data::MEEPO_GEOMANCY).with_granted_at(1);

/// Passive without a Shard; with one it picks up a Meepo or an allied creep within reach.
pub const DIVIDED_WE_STAND: crate::AbilityDef =
    ability_from_data(AbilityId::DIVIDED_WE_STAND, &data::MEEPO_DIVIDED_WE_STAND)
        .with_max_level(4)
        .with_passive(false)
        .with_aim(dotaoss_proto::Aim::Unit)
        .with_range(SHARD_PICK_UP_RANGE)
        .with_cast_range(crate::CastRange::Value(
            &data::MEEPO_DIVIDED_WE_STAND_V.ability_cast_range,
        ))
        .unstealable();

/// Divided We Stand's Shard cast range (`AbilityCastRange` `special_bonus_shard` 250).
pub const SHARD_PICK_UP_RANGE: i32 = 250;

/// Divided We Stand's learn levels in Dota 7.42a (`required_level 3`, `levels_between_upgrades 7`,
/// `max_level 4`): hero levels 3, 10, 17, and 24.
pub const DIVIDED_WE_STAND_LEARNING: (AbilityId, u8, u8) = (AbilityId::DIVIDED_WE_STAND, 3, 7);

/// The Shard's Fling, ranked by Divided We Stand.
pub const FLING_RELEASE: crate::AbilityDef =
    ability_from_data(AbilityId::FLING_RELEASE, &data::MEEPO_FLING_RELEASE)
        .with_shard(true)
        .with_hidden(false)
        .unstealable();

pub const HERO_DEF: HeroDef = hero_def!(data, imported, GEOMANCY, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, EARTHBIND),
    effect!(buff, MEEPO_PETRIFY)
        .with_stat(stats::petrify)
        .with_states(crate::StateRow::always(
            crate::State::INVULNERABLE
                .union(crate::State::STUNNED)
                .union(crate::State::ROOTED)
                .union(crate::State::ETHEREAL),
        )),
    effect!(dispellable_debuff, FLING_SLOW).with_stat(stats::fling_slow),
    effect!(buff, FLING_CARRIER).with_states(crate::StateRow::always(crate::State::DISARMED)),
    effect!(buff, FLING_CARRIED).with_states(crate::StateRow::always(crate::State::STUNNED)),
    effect!(dispellable_debuff, GEOSTRIKE_DEBUFF).with_stat(stats::geostrike_debuff),
];

hero_entry!(
    HERO_DEF,
    &[
        EARTHBIND,
        POOF,
        RANSACK,
        MEEPO_PETRIFY,
        GEOMANCY,
        DIVIDED_WE_STAND,
        FLING_RELEASE
    ],
    EFFECTS,
);
