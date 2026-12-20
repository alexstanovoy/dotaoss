unit!(650);

abilities!(
    THUNDER_CLAP,
    CINDER_BREW,
    DRUNKEN_BRAWLER,
    LIQUID_COURAGE.with_granted_at(1),
    PRIMAL_SPLIT,
    HURL_BOULDER.with_block(BlockTiming::Impact),
    DEMOLISH,
    EARTH_ELEMENT,
    DISPEL_MAGIC,
    STORM_CYCLONE.with_block(BlockTiming::Cast),
    WIND_WALK,
);

abilities!(CINDER_DASH, PERMANENT_IMMOLATION, PERMANENT_PHASE,);

/// Each Brewling's slot five: hidden and refused until a Scepter enables it.
abilities!(PRIMAL_SPLIT_CANCEL);

/// The `Level` `npc_units.txt` gives the Brewlings of each Primal Split rank: 7 at the first,
/// 8 at the others (`npc_dota_brewmaster_earth_2` to `_4`, and so for Storm and Fire).
pub const BREWLING_LEVELS: [u8; 4] = [
    crate::unit_data::BREWMASTER_EARTH_1_DEF.base_level,
    crate::unit_data::BREWMASTER_EARTH_2_DEF.base_level,
    crate::unit_data::BREWMASTER_EARTH_3_DEF.base_level,
    crate::unit_data::BREWMASTER_EARTH_4_DEF.base_level,
];

const fn brewling(base: UnitDef) -> UnitDef {
    base.with_kind(UnitKind::CreepNeutral)
        .with_attack_backswing(500)
}

/// The Earth, Storm and Fire Brewlings in their return priority, each at Primal Split's
/// levels one to three and the Scepter's fourth (imported from `npc_units.txt`).
pub const BREWLING_UNITS: [[UnitDef; 4]; 3] = [
    [
        brewling(crate::unit_data::BREWMASTER_EARTH_1_DEF),
        brewling(crate::unit_data::BREWMASTER_EARTH_2_DEF),
        brewling(crate::unit_data::BREWMASTER_EARTH_3_DEF),
        brewling(crate::unit_data::BREWMASTER_EARTH_4_DEF),
    ],
    [
        brewling(crate::unit_data::BREWMASTER_STORM_1_DEF),
        brewling(crate::unit_data::BREWMASTER_STORM_2_DEF),
        brewling(crate::unit_data::BREWMASTER_STORM_3_DEF),
        brewling(crate::unit_data::BREWMASTER_STORM_4_DEF),
    ],
    [
        brewling(crate::unit_data::BREWMASTER_FIRE_1_DEF),
        brewling(crate::unit_data::BREWMASTER_FIRE_2_DEF),
        brewling(crate::unit_data::BREWMASTER_FIRE_3_DEF),
        brewling(crate::unit_data::BREWMASTER_FIRE_4_DEF),
    ],
];

/// Each Brewling's three spells, in its HUD slots zero to two.
pub const BREWLING_KITS: [[AbilityId; 3]; 3] = [
    [
        AbilityId::HURL_BOULDER,
        AbilityId::DEMOLISH,
        AbilityId::EARTH_ELEMENT,
    ],
    [
        AbilityId::DISPEL_MAGIC,
        AbilityId::STORM_CYCLONE,
        AbilityId::WIND_WALK,
    ],
    [
        AbilityId::CINDER_DASH,
        AbilityId::PERMANENT_IMMOLATION,
        AbilityId::PERMANENT_PHASE,
    ],
];

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        THUNDER_CLAP,
        CINDER_BREW,
        DRUNKEN_BRAWLER,
        LIQUID_COURAGE,
        PRIMAL_SPLIT
    ],
    LIQUID_COURAGE,
    None,
);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, THUNDER_CLAP).with_stat(stats::thunder_clap),
    effect!(dispellable_debuff, CINDER_BREW).with_stat(stats::cinder_brew),
    effect!(dispellable_debuff, CINDER_BREW_IGNITE).with_tick_schedule(crate::TickSchedule::OverPulses),
    effect!(buff, DRUNKEN_BRAWLER).with_stat(stats::drunken_brawler),
    effect!(buff, BREWED_UP),
    effect!(buff, LIQUID_COURAGE).with_stat(stats::liquid_courage),
    effect!(buff, EARTH_ELEMENT).with_stat(stats::earth_element),
    effect!(dispellable_debuff, STORM_CYCLONE),
    effect!(buff, WIND_WALK),
    effect!(buff, PERMANENT_PHASE).with_stat(stats::permanent_phase),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
