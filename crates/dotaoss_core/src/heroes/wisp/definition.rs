unit!(400);

/// Where the first of Io's Spirits starts, due north. The rest follow it clockwise.
pub const SPIRITS_START: Angle = Angle::from_brads(1 << 14);
/// How far a Spirit is behind the one before it: a fifth of a turn, however many there are.
pub const SPIRIT_SPACING_BRADS: u16 = u16::MAX / 5;

/// How far `alive` Spirits turn in a tick. Dota 7.42a (build 7029): one alone makes its turn in
/// 1.85 s, and `n` of them together in 1.85 s and 0.17 s for each of the `n`, two in 2.19 s; the
/// script's `revolution_time` is read nowhere.
#[must_use]
#[expect(
    clippy::integer_division,
    clippy::cast_possible_truncation,
    reason = "a turn takes over a second, so a tick's part of it is far under `u16::MAX`"
)]
pub const fn spirit_turn_brads(alive: u8) -> u16 {
    let further = if alive > 1 { alive as u32 * 170 } else { 0 };
    let turn_ms = 1_850 + further;
    ((1_u32 << 16) * 1_000 / (turn_ms * crate::rules::TICKS_PER_SECOND)) as u16
}

abilities!(
    imported,
    WISP_TETHER.with_targets(TargetFilter::HEROES_AND_BASIC),
    WISP_SPIRITS_IN
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileCompanionReady),
    WISP_SPIRITS_OUT
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileCompanionReady),
    // Dota 7.42a: a rooted Io begins Relocate; its script carries no ROOT_DISABLES.
    WISP_RELOCATE.with_range(0).with_teleport(true),
    WISP_TETHER_BREAK
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE),
    WISP_EQUILIBRIUM.with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, WISP_EQUILIBRIUM, None);

const EFFECTS: &[EffectDef] = &[
    effect!(buff, WISP_TETHER),
    effect!(buff, WISP_TETHER_HASTE).with_stat(stats::tether_haste),
    effect!(dispellable_debuff, WISP_TETHER_SLOW).with_immunity(crate::ImmunityPolicy::HeldOff).with_stat(stats::tether_slow),
    effect!(buff, WISP_SPIRITS),
    effect!(dispellable_debuff, WISP_SPIRITS_SLOW).with_stat(stats::spirits_slow),
    effect!(buff, WISP_OVERCHARGE).with_stat(stats::overcharge),
    effect!(buff, WISP_RELOCATE_RETURN),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
