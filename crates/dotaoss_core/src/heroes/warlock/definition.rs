unit!(300);

const fn golem_unit(level: usize, scepter: bool) -> UnitDef {
    let golem = &data::WARLOCK_RAIN_OF_CHAOS_V;
    let (hp, dmg, bounty) = if scepter {
        (
            golem.golem_hp_scepter.at_with_scepter(level).int(),
            golem.golem_dmg_scepter.at_with_scepter(level).int(),
            golem.golem_gold_bounty_scepter.at_with_scepter(level).int(),
        )
    } else {
        (
            golem.golem_hp.at(level).int(),
            golem.golem_dmg.at(level).int(),
            golem.golem_gold_bounty.at(level).int(),
        )
    };
    let armor = golem.golem_armor.at(level).int();
    let ms = golem.golem_movement_speed.at(level).int();
    let regen = golem.golem_health_regen.at(level);
    crate::unit_data::WARLOCK_GOLEM_DEF
        .with_kind(UnitKind::CreepNeutral)
        .with_max_hp(hp)
        .with_hp_regen(crate::per_tick_of(regen))
        .with_damage(dmg, 0)
        .with_attack_backswing(740)
        .with_armor(armor)
        .with_move_speed(ms)
        .with_bounty_gold(GoldRange::exactly(bounty))
}

pub const WARLOCK_GOLEM_UNITS: [UnitDef; 3] = [
    golem_unit(0, false),
    golem_unit(1, false),
    golem_unit(2, false),
];

pub const WARLOCK_GOLEM_SCEPTER_UNITS: [UnitDef; 3] = [
    golem_unit(0, true),
    golem_unit(1, true),
    golem_unit(2, true),
];

/// Eldritch Summoning Minor Imp (`npc_dota_warlock_minor_imp`); base HP and move speed come from
/// `warlock_eldritch_summoning` (`imp_health`, `imp_speed`) so per-hero-level deltas add cleanly.
pub const WARLOCK_IMP_UNIT: UnitDef = crate::unit_data::WARLOCK_MINOR_IMP_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_max_hp(data::WARLOCK_ELDRITCH_SUMMONING_V.imp_health.first().int())
    .with_move_speed(data::WARLOCK_ELDRITCH_SUMMONING_V.imp_speed.first().int())
    .with_attack_backswing(300);

abilities!(
    imported,
    FATAL_BONDS.with_block(BlockTiming::Cast),
    SHADOW_WORD
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::WARLOCK_SHADOW_WORD.cast_range)),
    ELDRITCH_SUMMONING.with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, ELDRITCH_SUMMONING, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, FATAL_BONDS),
    effect!(dispellable_debuff, SHADOW_WORD).with_stat(stats::shadow_word),
    effect!(dispellable_debuff, UPHEAVAL).with_stat(stats::upheaval),
    EffectDef {
        dispellable: true,
        ..effect!(buff, UPHEAVAL_ALLY).with_stat(stats::upheaval_ally)
    },
    effect!(buff, WARLOCK_GOLEM_IMMOLATION).with_stat(stats::golem_immolation),
    effect!(buff, WARLOCK_IMP_SPEED).with_stat(stats::imp_speed),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
