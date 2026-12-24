data_refs!(
    HELLFIRE_BLAST_DATA = SKELETON_KING_HELLFIRE_BLAST,
    BONE_GUARD_DATA = SKELETON_KING_BONE_GUARD,
    MORTAL_STRIKE_DATA = SKELETON_KING_MORTAL_STRIKE,
    VAMPIRIC_SPIRIT_DATA = SKELETON_KING_VAMPIRIC_SPIRIT,
    REINCARNATION_DATA = SKELETON_KING_REINCARNATION,
);

unit!(440);

/// First-life Bone Guard skeleton (`npc_dota_wraith_king_skeleton_warrior`, 0 gold / 0 XP bounty
/// on first death; verified on Dota 7.42a build 7029).
pub const SKELETON_WARRIOR_UNIT: UnitDef = crate::unit_data::WRAITH_KING_SKELETON_WARRIOR_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_attack_backswing(440);

/// The most skeletons one Wraith King has.
pub const MAX_SKELETONS_PER_OWNER: u16 = 24;
/// The most Bone Guards that rise at once in a match.
pub const MAX_RISING_GUARDS: usize = 16;

/// Reincarnated second-life Bone Guard skeleton (`skeleton_king_bone_guard.{gold_bounty,xp_bounty}`
/// = 5 gold / 5 XP; verified on Dota 7.42a build 7029).
pub const SKELETON_WARRIOR_REINCARNATED_UNIT: UnitDef = SKELETON_WARRIOR_UNIT
    .with_bounty_gold(GoldRange::exactly(
        data::SKELETON_KING_BONE_GUARD_V.gold_bounty.first().int(),
    ))
    .with_bounty_xp(data::SKELETON_KING_BONE_GUARD_V.xp_bounty.first().int());

abilities!(
    imported,
    WRAITHFIRE_BLAST.with_block(BlockTiming::Impact),
    REINCARNATION.with_range(600),
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::WRAITHFIRE_BLAST,
    AbilityId::BONE_GUARD,
    AbilityId::MORTAL_STRIKE,
    AbilityId::VAMPIRIC_SPIRIT,
    AbilityId::REINCARNATION,
];

const ABILITIES: &[AbilityDef] = &[
    WRAITHFIRE_BLAST,
    BONE_GUARD,
    MORTAL_STRIKE,
    VAMPIRIC_SPIRIT,
    REINCARNATION,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, WRAITHFIRE_BLAST_DOT).with_stat(stats::wraithfire_blast_dot),
    effect!(gathered, BONE_GUARD),
    effect!(buff, BONE_GUARD_SUMMON),
    EffectDef {
        dispellable: true,
        ..effect!(buff, WRAITHFIRE_BLAST_SKELETON_BUFF).with_stat(stats::wraithfire_blast_skeleton_buff)
    },
    EffectDef {
        resist: crate::Resist::Fixed,
        ..effect!(dispellable_debuff, MORTAL_STRIKE_CURSE)
    },
    effect!(dispellable_debuff, REINCARNATE_SLOW).with_stat(stats::reincarnate_slow),
    effect!(buff, WRAITH_DELAY).with_stat(stats::wraith_delay),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, VAMPIRIC_SPIRIT, None),
    ABILITIES,
    EFFECTS
);
