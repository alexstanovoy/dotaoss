unit!(300);

const fn tombstone(base: UnitDef) -> UnitDef {
    base.with_facing_class(Some(crate::UnitFacingClass::Tombstone))
        .with_kind(UnitKind::Ward)
        .with_ancient(false)
        .with_hit_count(Some(HitCount::pips(false)))
}

/// Undying's Tombstone summons (`npc_dota_unit_tombstone1` through `4`).
pub static TOMBSTONE_UNITS: [UnitDef; 4] = [
    tombstone(crate::unit_data::UNDYING_TOMBSTONE_1_DEF),
    tombstone(crate::unit_data::UNDYING_TOMBSTONE_2_DEF),
    tombstone(crate::unit_data::UNDYING_TOMBSTONE_3_DEF),
    tombstone(crate::unit_data::UNDYING_TOMBSTONE_4_DEF),
];

/// Undying's Tombstone Zombie (`npc_dota_unit_undying_zombie`).
pub static TOMBSTONE_ZOMBIE_UNIT: UnitDef = crate::unit_data::UNDYING_TOMBSTONE_ZOMBIE_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_attack_backswing(300)
    .with_spell_immune(true)
    .with_hit_count(Some(HitCount::pips(false)));

abilities!(
    imported,
    SOUL_RIP
        .with_at_an_enemy(false)
        .with_targets(TargetFilter::ANY),
    UNDYING_BITE
        .with_block(BlockTiming::Cast)
        .with_shard(true)
        .with_hidden(false),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, CEASELESS_DIRGE, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(debuff, DECAY_DEBUFF).with_stat(stats::decay_debuff),
    effect!(buff, DECAY_BUFF).with_stat(stats::decay_buff),
    effect!(dispellable_debuff, TOMBSTONE_ZOMBIE_DEATHLUST).with_immunity(crate::ImmunityPolicy::Pierces).with_stat(stats::tombstone_zombie_deathlust),
    effect!(strong_debuff, UNDYING_BITE)
        .with_stat(stats::undying_bite)
        .with_states(crate::StateRow::always(crate::State::SILENCED)),
    effect!(buff, FLESH_GOLEM).with_stat(stats::flesh_golem),
    effect!(dispellable_debuff, FLESH_GOLEM_PLAGUE).with_stat(stats::flesh_golem_plague),
    effect!(buff, CEASELESS_DIRGE_BUFF),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
