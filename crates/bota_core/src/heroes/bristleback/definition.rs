data_refs!(
    VISCOUS_NASAL_GOO_DATA = BRISTLEBACK_VISCOUS_NASAL_GOO,
    QUILL_SPRAY_DATA = BRISTLEBACK_QUILL_SPRAY,
    BRISTLEBACK_DATA = BRISTLEBACK_BRISTLEBACK,
    HAIRBALL_DATA = BRISTLEBACK_HAIRBALL,
    WARPATH_DATA = BRISTLEBACK_WARPATH,
    PRICKLY_DATA = BRISTLEBACK_PRICKLY,
);

pub const BRISTLEBACK_HERO: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_BRISTLEBACK, 300);

abilities!(
    imported,
    VISCOUS_NASAL_GOO
        .with_block(BlockTiming::Impact)
        .with_cast_range(CastRange::Value(
            &data::BRISTLEBACK_VISCOUS_NASAL_GOO_V.ability_cast_range,
        )),
    BRISTLEBACK
        .with_passive(false)
        .with_aim(Aim::Point)
        .with_range(0),
    HAIRBALL.with_shard(true).with_hidden(false),
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::VISCOUS_NASAL_GOO,
    AbilityId::QUILL_SPRAY,
    AbilityId::BRISTLEBACK,
    AbilityId::HAIRBALL,
    AbilityId::WARPATH,
    AbilityId::PRICKLY,
];

const ABILITIES: &[AbilityDef] = &[
    VISCOUS_NASAL_GOO,
    QUILL_SPRAY,
    BRISTLEBACK,
    HAIRBALL,
    WARPATH,
    PRICKLY,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, BRISTLEBACK_VISCOUS_NASAL_GOO).with_stat(stats::viscous_nasal_goo),
    effect!(debuff, BRISTLEBACK_QUILL_SPRAY).with_stack_policy(crate::StackPolicy::Multiple),
    effect!(buff, BRISTLEBACK_ACTIVE).with_stat(stats::bristleback_active),
    effect!(buff, BRISTLEBACK_WARPATH).with_stat(stats::warpath),
];

hero_entry!(
    HeroDef {
        id: HeroId::BRISTLEBACK,
        key: data::NPC_DOTA_HERO_BRISTLEBACK.key,
        unit: &BRISTLEBACK_HERO,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::PRICKLY),
        talents: None,
    },
    ABILITIES,
    EFFECTS,
);
