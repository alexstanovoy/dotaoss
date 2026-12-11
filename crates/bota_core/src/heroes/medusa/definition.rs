data_refs!(
    SPLIT_SHOT_DATA = MEDUSA_SPLIT_SHOT,
    MYSTIC_SNAKE_DATA = MEDUSA_MYSTIC_SNAKE,
    GORGON_GRASP_DATA = MEDUSA_GORGON_GRASP,
    COLD_BLOODED_DATA = MEDUSA_COLD_BLOODED,
    MANA_SHIELD_DATA = MEDUSA_MANA_SHIELD,
    STONE_GAZE_DATA = MEDUSA_STONE_GAZE,
);

unit!(500);

abilities!(
    imported,
    MYSTIC_SNAKE.with_block(BlockTiming::Impact),
    COLD_BLOODED.with_shard(true).with_hidden(false),
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::SPLIT_SHOT,
    AbilityId::MYSTIC_SNAKE,
    AbilityId::GORGON_GRASP,
    AbilityId::COLD_BLOODED,
    AbilityId::STONE_GAZE,
    AbilityId::MANA_SHIELD,
];

const ABILITIES: &[AbilityDef] = &[
    SPLIT_SHOT,
    MYSTIC_SNAKE,
    GORGON_GRASP,
    COLD_BLOODED,
    STONE_GAZE,
    MANA_SHIELD,
];

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        inherited_by_illusions: true,
        break_policy: crate::BreakPolicy::SuppressEffect,
        ..effect!(buff, MEDUSA_SPLIT_SHOT).with_stat(stats::split_shot)
    },
    effect!(dispellable_debuff, GORGON_GRASP_ROOT),
    effect!(buff, STONE_GAZE).with_stat(stats::stone_gaze),
    effect!(debuff, STONE_GAZE_FACING).with_stat(stats::stone_gaze_facing),
    effect!(debuff, STONE_GAZE_STONE),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, MANA_SHIELD, None),
    ABILITIES,
    EFFECTS
);
