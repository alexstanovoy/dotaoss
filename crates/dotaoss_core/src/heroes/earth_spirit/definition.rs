unit!(650);

/// How many times Magnetize beats in one `damage_interval`, each beat dealing its share of the
/// damage: every half second, though the script says one second (Dota 7.42a, build 7029).
pub const MAGNETIZE_BEATS_PER_INTERVAL: u32 = 2;

/// World units behind the enemy hero that stops a Rolling Boulder at which the roll ends. The
/// script has no value for it (Dota 7.42a, build 7029).
pub const ROLLING_BOULDER_PAST_HERO: i32 = 80;

/// World units from Earth Spirit at which Geomagnetic Grip lets go of a hero it pulls. The script has
/// no value for it (Dota 7.42a, build 7029).
pub const GEOMAGNETIC_GRIP_HERO_STOP: i32 = 120;

abilities!(
    imported,
    BOULDER_SMASH
        .with_aim(Aim::Point)
        .with_behavior_flags(crate::Behavior::UNIT_TARGET)
        .with_targets(TargetFilter::HEROES_AND_BASIC)
        .with_block(BlockTiming::Cast),
    GEOMAGNETIC_GRIP
        .with_aim(Aim::Point)
        .with_behavior_flags(crate::Behavior::UNIT_TARGET)
        .with_targets(TargetFilter::HEROES_AND_BASIC),
    STONE_CALLER.with_granted_at(1),
    PETRIFY
        .with_scepter(true)
        .with_hidden(false)
        .with_aim(Aim::Point)
        .with_behavior_flags(crate::Behavior::UNIT_TARGET)
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true))
        .with_block(BlockTiming::Cast),
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, STONE_CALLER, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, BOULDER_SMASH_SLOW).with_stat(stats::boulder_smash_slow),
    // Invulnerable as well once the roll leaves its windup.
    effect!(buff, ROLLING_BOULDER_CASTER).with_states(crate::StateRow::always(
        crate::State::ROOTED.union(crate::State::PHASED),
    )),
    effect!(dispellable_debuff, GEOMAGNETIC_GRIP_SILENCE)
        .with_states(crate::StateRow::always(crate::State::SILENCED)),
    effect!(buff, STONE_CALLER_BUFF),
    EffectDef {
        dispellable: false,
        ..effect!(buff, EARTH_SPIRIT_PETRIFIED).with_states(crate::StateRow::always(
            crate::State::STUNNED
                .union(crate::State::DISARMED)
                .union(crate::State::ETHEREAL)
                .union(crate::State::INVULNERABLE)
                .union(crate::State::PHASED),
        ))
    },
    EffectDef {
        dispellable: false,
        ..effect!(dispellable_debuff, EARTH_SPIRIT_PETRIFIED_ENEMY).with_states(
            crate::StateRow::always(
                crate::State::STUNNED
                    .union(crate::State::DISARMED)
                    .union(crate::State::ETHEREAL)
                    .union(crate::State::INVULNERABLE)
                    .union(crate::State::PHASED),
            ),
        )
    },
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, EARTH_SPIRIT_MAGNETIZE)
    },
    effect!(buff, EARTH_SPIRIT_MAGNETIZE_SELF),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
