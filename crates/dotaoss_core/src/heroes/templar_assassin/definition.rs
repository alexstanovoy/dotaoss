unit!(510);

/// Templar Assassin's Psionic Trap ward (`npc_dota_templar_assassin_psionic_trap`, 2 fragile pips
/// from `templar_assassin_psionic_trap.trap_health`). Build 7029 live probe: `hull=24, pad=27,
/// NoUnitCollision=true` (`modifier_templar_assassin_trap`), so `collision` is zeroed while
/// preserving VPK `bound`.
pub const PSIONIC_TRAP_UNIT: UnitDef = crate::unit_data::TEMPLAR_ASSASSIN_PSIONIC_TRAP_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(
        data::TEMPLAR_ASSASSIN_PSIONIC_TRAP_V
            .trap_health
            .first()
            .int()
            * crate::QUARTERS_A_PIP,
    )
    .with_collision(0)
    .with_hit_count(Some(HitCount::pips(true)));

abilities!(
    imported,
    PSIONIC_TRAP_SPRING.with_hidden(false),
    PSIONIC_PROJECTION
        .with_scepter(true)
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::ROOT_DISABLES),
    PSIONIC_TRAP.with_cast_range(CastRange::Levels(
        data::TEMPLAR_ASSASSIN_PSIONIC_TRAP.cast_range,
    )),
    INNER_PEACE.with_max_level(1).with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, INNER_PEACE, None);

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        stack: crate::StackPolicy::Multiple,
        ..effect!(buff, REFRACTION_ABSORB)
    },
    effect!(buff, REFRACTION_DAMAGE),
    effect!(buff, MELD)
        .with_stat(stats::meld)
        .with_states(crate::StateRow::always(
            crate::State::INVISIBLE.union(crate::State::PHASED),
        )),
    EffectDef {
        stack: crate::StackPolicy::Multiple,
        ..effect!(debuff, MELD_ARMOR).with_stat(stats::meld_armor)
    },
    effect!(buff, PSIONIC_TRAP_UNIT),
    effect!(dispellable_debuff, PSIONIC_TRAP_SLOW).with_stat(stats::psionic_trap_slow),
    effect!(buff, INNER_PEACE).with_stat(stats::inner_peace),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
