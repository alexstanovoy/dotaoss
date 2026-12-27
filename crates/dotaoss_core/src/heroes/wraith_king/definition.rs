pub const HELLFIRE_BLAST_DATA: &AbilityData = &data::SKELETON_KING_HELLFIRE_BLAST;
pub const BONE_GUARD_DATA: &AbilityData = &data::SKELETON_KING_BONE_GUARD;
pub const MORTAL_STRIKE_DATA: &AbilityData = &data::SKELETON_KING_MORTAL_STRIKE;
pub const VAMPIRIC_SPIRIT_DATA: &AbilityData = &data::SKELETON_KING_VAMPIRIC_SPIRIT;
pub const REINCARNATION_DATA: &AbilityData = &data::SKELETON_KING_REINCARNATION;
pub const WRAITH_KING: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_SKELETON_KING,
    440,
);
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
    .with_bounty_gold(
        GoldRange::exactly(data::SKELETON_KING_BONE_GUARD_V.gold_bounty.first().int()),
    )
    .with_bounty_xp(data::SKELETON_KING_BONE_GUARD_V.xp_bounty.first().int());
pub const WRAITHFIRE_BLAST: AbilityDef = ability_from_data(
        AbilityId::WRAITHFIRE_BLAST,
        &data::SKELETON_KING_HELLFIRE_BLAST,
    )
    .with_block(BlockTiming::Impact);
pub const BONE_GUARD: AbilityDef = ability_from_data(
    AbilityId::BONE_GUARD,
    &data::SKELETON_KING_BONE_GUARD,
);
pub const MORTAL_STRIKE: AbilityDef = ability_from_data(
    AbilityId::MORTAL_STRIKE,
    &data::SKELETON_KING_MORTAL_STRIKE,
);
pub const VAMPIRIC_SPIRIT: AbilityDef = ability_from_data(
    AbilityId::VAMPIRIC_SPIRIT,
    &data::SKELETON_KING_VAMPIRIC_SPIRIT,
);
pub const REINCARNATION: AbilityDef = ability_from_data(
        AbilityId::REINCARNATION,
        &data::SKELETON_KING_REINCARNATION,
    )
    .with_range(600);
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
    dispellable_debuff(EffectId::WRAITHFIRE_BLAST_DOT.0, "modifier_skeleton_king_hellfire_blast", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::wraithfire_blast_dot),
    gathered(EffectId::BONE_GUARD.0, "modifier_skeleton_king_bone_guard", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::BONE_GUARD_SUMMON.0, "modifier_skeleton_king_bone_guard_summon", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::WRAITHFIRE_BLAST_SKELETON_BUFF.0, "modifier_skeleton_king_hellfire_blast_skeleton_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::wraithfire_blast_skeleton_buff),
    dispellable_debuff(EffectId::MORTAL_STRIKE_CURSE.0, "modifier_skeleton_king_curse", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::REINCARNATE_SLOW.0, "modifier_skeleton_king_reincarnate_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::reincarnate_slow),
    buff(EffectId::WRAITH_DELAY.0, "modifier_skeleton_king_reincarnation_scepter_active", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::wraith_delay),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::WRAITH_KING,
        key: data::NPC_DOTA_HERO_SKELETON_KING.key,
        unit: &WRAITH_KING,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::VAMPIRIC_SPIRIT),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SKELETON_KING,
    ability_data: data::ABILITY_ROWS,
};
