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

/// One Brewling at one level, as `npc_units.txt` writes it for build 6997.
struct Brewling {
    template: &'static str,
    hp: i32,
    regen: &'static str,
    mana: i32,
    mana_regen: &'static str,
    damage: (i32, i32),
    attack_time: u32,
    attack_point: u32,
    range: i32,
    projectile: Option<i32>,
    armor: i32,
    magic_resist_pct: i32,
    move_speed: i32,
    base_level: u8,
}

/// The `Level` `npc_units.txt` gives the Brewlings of each Primal Split rank: 7 at the first,
/// 8 at the others (`npc_dota_brewmaster_earth_2` to `_4`, and so for Storm and Fire).
pub const BREWLING_LEVELS: [u8; 4] = [7, 8, 8, 8];

const fn brewling_unit(b: Brewling) -> UnitDef {
    UnitDef {
        template: crate::Template::Unit(b.template),
        kind: UnitKind::CreepNeutral,
        creep_hero: true,
        max_hp: b.hp,
        hp_regen: per_tick_of(D::of(b.regen)),
        max_mana: b.mana,
        mana_regen: per_tick_of(D::of(b.mana_regen)),
        damage: b.damage.0,
        damage_spread: b.damage.1 - b.damage.0,
        attack_range: b.range,
        acquisition: 600,
        attack_time: b.attack_time,
        attack_speed: 100,
        attack_point: b.attack_point,
        attack_backswing: 500,
        projectile_speed: b.projectile,
        armor: b.armor,
        magic_resist_pct: b.magic_resist_pct,
        move_speed: b.move_speed,
        turn_rate: crate::rules::TURN_RATE_BRADS,
        day_vision: 1800,
        night_vision: 800,
        collision: crate::rules::MELEE_CREEP_COLLISION,
        bound: crate::rules::MELEE_CREEP_BOUND,
        ancient: true,
        base_level: b.base_level,
        bounty_gold: GoldRange::ZERO,
        bounty_xp: 0,
        ..crate::unit::BARE_UNIT
    }
}

const fn earth(level: usize) -> UnitDef {
    let hp = [1400, 2200, 3000, 3800];
    let regen = ["2", "4", "6", "8"];
    let damage = [(30, 40), (65, 75), (100, 110), (135, 145)];
    let armor = [3, 5, 7, 9];
    let speed = [330, 355, 380, 380];
    brewling_unit(Brewling {
        template: ["npc_dota_brewmaster_earth_1", "npc_dota_brewmaster_earth_2", "npc_dota_brewmaster_earth_3", "npc_dota_brewmaster_earth_4"][level],
        hp: hp[level],
        regen: regen[level],
        mana: 400,
        mana_regen: "2",
        damage: damage[level],
        attack_time: 1250,
        attack_point: 300,
        range: 150,
        projectile: None,
        armor: armor[level],
        magic_resist_pct: 0,
        move_speed: speed[level],
        base_level: BREWLING_LEVELS[level],
    })
}

const fn storm(level: usize) -> UnitDef {
    let hp = [1000, 1500, 2000, 2500];
    let regen = ["2", "4", "6", "8"];
    let damage = [(25, 35), (45, 55), (65, 75), (85, 95)];
    brewling_unit(Brewling {
        template: ["npc_dota_brewmaster_storm_1", "npc_dota_brewmaster_storm_2", "npc_dota_brewmaster_storm_3", "npc_dota_brewmaster_storm_4"][level],
        hp: hp[level],
        regen: regen[level],
        mana: 900,
        mana_regen: "1.5",
        damage: damage[level],
        attack_time: 1500,
        attack_point: 400,
        range: 600,
        projectile: Some(1200),
        armor: 2,
        magic_resist_pct: 25,
        move_speed: 350,
        base_level: BREWLING_LEVELS[level],
    })
}

const fn fire(level: usize) -> UnitDef {
    let hp = [1300, 1450, 1600, 1750];
    let regen = ["2", "4", "6", "8"];
    let damage = [(65, 75), (110, 120), (155, 165), (200, 210)];
    let armor = [0, 8, 16, 24];
    brewling_unit(Brewling {
        template: ["npc_dota_brewmaster_fire_1", "npc_dota_brewmaster_fire_2", "npc_dota_brewmaster_fire_3", "npc_dota_brewmaster_fire_4"][level],
        hp: hp[level],
        regen: regen[level],
        mana: 750,
        mana_regen: "1.5",
        damage: damage[level],
        attack_time: 1350,
        attack_point: 300,
        range: 150,
        projectile: None,
        armor: armor[level],
        magic_resist_pct: 0,
        move_speed: 550,
        base_level: BREWLING_LEVELS[level],
    })
}

/// The Earth, Storm and Fire Brewlings in their return priority, each at Primal Split's
/// levels one to three and the Scepter's fourth.
pub const BREWLING_UNITS: [[UnitDef; 4]; 3] = [
    [earth(0), earth(1), earth(2), earth(3)],
    [storm(0), storm(1), storm(2), storm(3)],
    [fire(0), fire(1), fire(2), fire(3)],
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
