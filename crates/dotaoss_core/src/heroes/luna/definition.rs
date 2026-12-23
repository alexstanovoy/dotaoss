unit!(540);

/// Where the first glaive of Lunar Orbit starts, due north. This and what follows are measured on
/// Dota 7.42a (build 7029); the script gives the nominal radius and speed alone.
pub const LUNAR_ORBIT_START: Angle = Angle::from_brads(1 << 14);
/// How wide the glaives orbit, in percent of the script's radius: 252 of 225.
pub const LUNAR_ORBIT_RADIUS_PERCENT: i32 = 112;
/// How fast they spread out, in percent of their speed times the script's scale of it: 448 units
/// a second at 160 degrees a second.
pub const LUNAR_ORBIT_EXPANSION_PERCENT: i32 = 70;
/// The part of the script's speed they turn at once they have spread: 119.5 degrees a second of
/// 160.
pub const LUNAR_ORBIT_SETTLED_TURN: (u32, u32) = (56, 75);

/// The most Eclipses that go on at once in a match.
pub const MAX_ECLIPSES: usize = 16;

abilities!(
    imported,
    LUCENT_BEAM.with_block(BlockTiming::Cast),
    ECLIPSE.with_cast_range(CastRange::Value(&data::LUNA_ECLIPSE_V.ability_cast_range)),
);

pub const ABILITIES: &[AbilityDef] = &[
    LUCENT_BEAM,
    LUNAR_ORBIT,
    MOON_GLAIVE,
    LUNAR_BLESSING,
    ECLIPSE,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(buff, LUNAR_ORBIT).with_stat(stats::lunar_orbit),
    effect!(buff, LUNAR_BLESSING).with_stat(stats::lunar_blessing),
    effect!(buff, ECLIPSE),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, LUNAR_BLESSING, None,);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
