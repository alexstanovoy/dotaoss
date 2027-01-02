pub const INVOKER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_INVOKER, 700);
/// The orbs in the order a recipe counts them.
pub const ORBS: [AbilityId; 3] = [AbilityId::QUAS, AbilityId::WEX, AbilityId::EXORT];
/// The ten spells Invoke makes, in the order of the hero script's slots.
pub const INVOKED_SPELLS: [AbilityId; 10] = [
    AbilityId::COLD_SNAP,
    AbilityId::GHOST_WALK,
    AbilityId::TORNADO,
    AbilityId::EMP,
    AbilityId::ALACRITY,
    AbilityId::CHAOS_METEOR,
    AbilityId::SUN_STRIKE,
    AbilityId::FORGE_SPIRIT,
    AbilityId::ICE_WALL,
    AbilityId::DEAFENING_BLAST,
];
/// How many Quas, Wex and Exort orbs make each of [`INVOKED_SPELLS`].
const RECIPES: [[u8; 3]; 10] = [
    [3, 0, 0],
    [2, 1, 0],
    [1, 2, 0],
    [0, 3, 0],
    [0, 2, 1],
    [0, 1, 2],
    [0, 0, 3],
    [1, 0, 2],
    [2, 0, 1],
    [1, 1, 1],
];
/// The spell three orbs make, whatever their order: `counts` holds how many of each of
/// [`ORBS`] are active.
#[must_use]
pub const fn invoked_spell(counts: [u8; 3]) -> Option<AbilityId> {
    let mut at = 0;
    while at < RECIPES.len() {
        let recipe = RECIPES[at];
        if recipe[0] == counts[0] && recipe[1] == counts[1] && recipe[2] == counts[2] {
            return Some(INVOKED_SPELLS[at]);
        }
        at += 1;
    }
    None
}
/// The orbs a spell is made of, counted as [`invoked_spell`] counts them.
#[must_use]
pub const fn recipe(spell: AbilityId) -> Option<[u8; 3]> {
    let mut at = 0;
    while at < INVOKED_SPELLS.len() {
        if INVOKED_SPELLS[at].0 == spell.0 {
            return Some(RECIPES[at]);
        }
        at += 1;
    }
    None
}
/// The orb whose level a [`LevelKey`] reads, if it reads one.
#[must_use]
pub const fn orb_of(key: LevelKey) -> Option<AbilityId> {
    match key {
        LevelKey::Rank => None,
        LevelKey::Quas => Some(AbilityId::QUAS),
        LevelKey::Wex => Some(AbilityId::WEX),
        LevelKey::Exort => Some(AbilityId::EXORT),
    }
}
/// The most orb levels a spell value lists: eight ranks and the one Aghanim's Scepter adds.
pub const ORB_VALUE_LEVELS: usize = 9;
/// How many numbered options Invoker's Aghanim's Scepter and Shard each offer
/// (`ScepterUpgradeID`, `ShardUpgradeID` 1 to 3), of which a body plays one of each.
pub const UPGRADE_OPTIONS: u8 = 3;
const fn spirit_value(value: &crate::Lv, at: usize) -> i32 {
    value.at(at).int()
}
/// A Forged Spirit (`npc_dota_invoker_forged_spirit`) made at orb levels `quas` and `exort`
/// (counted from zero): its hit points and attack range follow Quas, its damage, mana and armor
/// Exort.
const fn forged_spirit(quas: usize, exort: usize) -> UnitDef {
    crate::unit_data::INVOKER_FORGED_SPIRIT_DEF
        .with_kind(UnitKind::CreepNeutral)
        .with_max_hp(spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_hp, quas))
        .with_max_mana(spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_mana, exort))
        .with_damage(spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_damage, exort), 0)
        .with_attack_range(
            spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_attack_range, quas),
        )
        .with_attack_backswing(400)
        .with_armor(spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_armor, exort))
}
const fn forged_spirit_row(quas: usize) -> [UnitDef; ORB_VALUE_LEVELS] {
    let mut row = [forged_spirit(quas, 0); ORB_VALUE_LEVELS];
    let mut exort = 1;
    while exort < ORB_VALUE_LEVELS {
        row[exort] = forged_spirit(quas, exort);
        exort += 1;
    }
    row
}
/// Every Forged Spirit, by Quas and then Exort level counted from zero.
pub static FORGED_SPIRIT_UNITS: [[UnitDef; ORB_VALUE_LEVELS]; ORB_VALUE_LEVELS] = {
    let mut table = [forged_spirit_row(0); ORB_VALUE_LEVELS];
    let mut quas = 1;
    while quas < ORB_VALUE_LEVELS {
        table[quas] = forged_spirit_row(quas);
        quas += 1;
    }
    table
};
/// The orbs are spells of Invoker's kit, not to be stolen: a stolen orb's instances would
/// outlive the steal.
pub const QUAS: AbilityDef = ability_from_data(AbilityId::QUAS, &data::INVOKER_QUAS)
    .unstealable();
pub const WEX: AbilityDef = ability_from_data(AbilityId::WEX, &data::INVOKER_WEX)
    .unstealable();
pub const EXORT: AbilityDef = ability_from_data(AbilityId::EXORT, &data::INVOKER_EXORT)
    .unstealable();
/// The script marks Invoke innate. DotaOSS's Ability Draft deals each hero three basics and an
/// ultimate, and Invoke is Invoker's: drafted, it brings the ten spells with it, and the orbs
/// the drafter holds make them. The script's innate still keeps it from Spell Steal.
pub const INVOKE: AbilityDef = ability_from_data(AbilityId::INVOKE, &data::INVOKER_INVOKE)
    .with_granted_at(1);
pub const COLD_SNAP: AbilityDef = ability_from_data(
        AbilityId::COLD_SNAP,
        &data::INVOKER_COLD_SNAP,
    )
    .with_block(BlockTiming::Cast)
    .with_granted_at(1);
pub const GHOST_WALK: AbilityDef = ability_from_data(
        AbilityId::GHOST_WALK,
        &data::INVOKER_GHOST_WALK,
    )
    .with_granted_at(1);
pub const TORNADO: AbilityDef = ability_from_data(
        AbilityId::TORNADO,
        &data::INVOKER_TORNADO,
    )
    .with_granted_at(1);
pub const EMP: AbilityDef = ability_from_data(AbilityId::EMP, &data::INVOKER_EMP)
    .with_granted_at(1);
pub const ALACRITY: AbilityDef = ability_from_data(
        AbilityId::ALACRITY,
        &data::INVOKER_ALACRITY,
    )
    .with_granted_at(1);
pub const CHAOS_METEOR: AbilityDef = ability_from_data(
        AbilityId::CHAOS_METEOR,
        &data::INVOKER_CHAOS_METEOR,
    )
    .with_granted_at(1);
/// Aimed at a point, or with Aghanim's Scepter option 3 at the caster for Cataclysm.
pub const SUN_STRIKE: AbilityDef = ability_from_data(
        AbilityId::SUN_STRIKE,
        &data::INVOKER_SUN_STRIKE,
    )
    .with_granted_at(1);
pub const FORGE_SPIRIT: AbilityDef = ability_from_data(
        AbilityId::FORGE_SPIRIT,
        &data::INVOKER_FORGE_SPIRIT,
    )
    .with_granted_at(1);
pub const ICE_WALL: AbilityDef = ability_from_data(
        AbilityId::ICE_WALL,
        &data::INVOKER_ICE_WALL,
    )
    .with_granted_at(1);
pub const DEAFENING_BLAST: AbilityDef = ability_from_data(
        AbilityId::DEAFENING_BLAST,
        &data::INVOKER_DEAFENING_BLAST,
    )
    .with_granted_at(1);
pub const FORGED_SPIRIT_MELTING_STRIKE: AbilityDef = ability_from_data(
    AbilityId::FORGED_SPIRIT_MELTING_STRIKE,
    &data::FORGED_SPIRIT_MELTING_STRIKE,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::INVOKER,
    key: data::NPC_DOTA_HERO_INVOKER.key,
    unit: &INVOKER,
    abilities: &[AbilityId::QUAS, AbilityId::WEX, AbilityId::EXORT, AbilityId::INVOKE],
    innate: None,
    talents: None,
};
/// An orb's modifier: its passive attribute and its active instances, which death does not
/// take, as the orbs it stands for stay with the hero.
const fn orb_effect(id: u16, key: &'static str, policy: crate::EffectPolicy) -> EffectDef {
    EffectDef {
        kept_through_death: true,
        ..buff(id, key, policy).with_audience(crate::EffectAudience::Public)
    }
}
const EFFECTS: &[EffectDef] = &[
    orb_effect(EffectId::INVOKER_QUAS_INSTANCE.0, "modifier_invoker_quas_instance", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::quas_instance),
    orb_effect(EffectId::INVOKER_WEX_INSTANCE.0, "modifier_invoker_wex_instance", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::wex_instance),
    orb_effect(EffectId::INVOKER_EXORT_INSTANCE.0, "modifier_invoker_exort_instance", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::exort_instance),
    dispellable_debuff(EffectId::COLD_SNAP.0, "modifier_invoker_cold_snap", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public),
    buff(EffectId::GHOST_WALK.0, "modifier_invoker_ghost_walk_self", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public).with_stat(stats::ghost_walk).with_states(crate::StateRow::always(crate::State::INVISIBLE.union(crate::State::PHASED))),
    crate::effect::debuff(EffectId::GHOST_WALK_SLOW.0, "modifier_invoker_ghost_walk_enemy", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public).with_stat(stats::ghost_walk_slow),
    dispellable_debuff(EffectId::INVOKER_TORNADO.0, "modifier_invoker_tornado", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::ALACRITY.0, "modifier_invoker_alacrity", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public)
}.with_stat(stats::alacrity),
    dispellable_debuff(EffectId::CHAOS_METEOR_BURN.0, "modifier_invoker_chaos_meteor_burn", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public),
    dispellable_debuff(EffectId::ICE_WALL_SLOW.0, "modifier_invoker_ice_wall_slow_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public).with_stat(stats::ice_wall_slow),
    crate::effect::debuff(EffectId::MELTING_STRIKE.0, "modifier_forged_spirit_melting_strike_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public).with_stat(stats::melting_strike),
    dispellable_debuff(EffectId::DEAFENING_BLAST_DISARM.0, "modifier_invoker_deafening_blast_disarm", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public).with_states(crate::StateRow::always(crate::State::DISARMED)),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        QUAS,
        WEX,
        EXORT,
        INVOKE,
        COLD_SNAP,
        GHOST_WALK,
        TORNADO,
        EMP,
        ALACRITY,
        CHAOS_METEOR,
        SUN_STRIKE,
        FORGE_SPIRIT,
        ICE_WALL,
        DEAFENING_BLAST,
        FORGED_SPIRIT_MELTING_STRIKE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_INVOKER,
    ability_data: data::ABILITY_ROWS,
};
