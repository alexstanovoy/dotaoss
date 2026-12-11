//! Neutral creep and ability numbers.
//! Regenerate with `cargo run --release --manifest-path tools/import_items/Cargo.toml -- --neutrals-only`.
//! Add `--check` to compare the generated table.
//!
//! What the scripts do not hold, kept in `tools/import_items/src/neutral_overrides.rs`:
//! - npc_dota_neutral_ogre_seal: AttackAnimationPoint 0.5714 played as 0.571: the attack point of 4/7 s is 571.4 ms, played in whole milliseconds
//! - npc_dota_neutral_ogre_seal_pup: AttackAnimationPoint 0.5714 played as 0.571: the attack point of 4/7 s is 571.4 ms, played in whole milliseconds
//! - npc_dota_neutral_tadpole: ProjectileSpeed 1500 is ignored: the Pollywog attacks in melee: its script holds the missile speed of the Marshmages, which no attack of it launches
//! - default of a unit without it: BaseAttackSpeed 100: Dota's base attack speed of a unit that names none
//! - default of a unit without it: MovementTurnRate 0.5: Dota's turn rate of a unit that names none
//! - default of a unit without it: MagicalResistance 0: Dota's magic resistance of a unit that names none
//! - default of a unit without it: IsAncient 0: a unit is no ancient unless its script says so
//! - default of a cast without it: AbilityCastPoint 0: a cast without a cast point goes off at once
//! - default of a cast without it: AbilityCastRange 0: a cast without a cast range is aimed at nothing at a distance
//! - default of an ability without it: IsBreakable 0: an ability is not silenced by a Break unless its script says so
//! - npc_dota_neutral_kobold, npc_dota_neutral_kobold_tunneler, npc_dota_neutral_kobold_taskmaster: AttackBackswing 0.6: Liquipedia, Attack Animation: the neutral creeps' backswings (the npc files carry none)
//! - npc_dota_neutral_giant_wolf, npc_dota_neutral_alpha_wolf: AttackBackswing 0.64: Liquipedia, Attack Animation: the neutral creeps' backswings (the npc files carry none)
//! - npc_dota_neutral_black_drake, npc_dota_neutral_black_dragon, npc_dota_neutral_small_thunder_lizard, npc_dota_neutral_big_thunder_lizard: AttackBackswing 0.56: Liquipedia, Attack Animation: the neutral creeps' backswings (the npc files carry none)
//! - npc_dota_neutral_granite_golem: AttackBackswing 0.5: Liquipedia, Attack Animation: the neutral creeps' backswings (the npc files carry none)
//! - npc_dota_dark_troll_warlord_skeleton_warrior: AttackBackswing 0.44: Liquipedia, Attack Animation: the neutral creeps' backswings (the npc files carry none)
//! - every other attacker: AttackBackswing 0.3: Liquipedia, Attack Animation: the 0.3 s most neutral creeps share, for a kind its table lacks
//! - radigull_eggstremism: AbilityCastBackswing 0: No sourced recovery interval is available. The cast adds no recovery animation
//! - eimermole_miners_slam: AbilityCastBackswing 0: No sourced recovery interval is available. The cast adds no recovery animation
//! - ogre_seal_flop: AbilityCastBackswing 0: No sourced recovery interval is available. The cast adds no recovery animation
//! - kobold_disarm: AbilityCastBackswing 0: No sourced recovery interval is available. The cast adds no recovery animation
//! - mud_golem_hurl_big_boulder: AbilityCastBackswing 0: No sourced recovery interval is available. The cast adds no recovery animation
//! - ogre_bruiser_ogre_smash: reach 200: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts hold no such number
//! - enraged_wildkin_hurricane: speed 800: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts hold no such number
//! - frogmen_congregation_of_the_deep: spread_angle 60: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts hold no such number
//! - frogmen_arm_of_the_deep: neutral_shared_radius 1200: Dota 7.41 patch notes: the copies of the frogs' spikes are put on cooldown on other neutrals within 1200 range
//! - frogmen_water_bubble_small: heal_pct 0: the Marshmage Apprentice's bubble mends nothing: its script has no heal_pct
//! - frogmen_water_bubble_small: radius 0: the Marshmage Apprentice's bubble mends no one else: its script has no radius
//! - frogmen_water_bubble_medium: radius 0: the Marshmage's bubble mends no one else: its script has no radius
//! - harpy_scout_take_off: AbilityCastBackswing 0: No sourced recovery interval is available. The cast adds no recovery animation
//! - enraged_wildkin_tornado: AbilityCastBackswing 0: No sourced recovery interval is available. The cast adds no recovery animation
//! - warpine_raider_seed_shot: AbilityCastBackswing 0: No sourced recovery interval is available. The cast adds no recovery animation
//! - frogmen_arm_of_the_deep: AbilityCastBackswing 0: No sourced recovery interval is available. The cast adds no recovery animation
//! - frogmen_tendrils_of_the_deep: AbilityCastBackswing 0: No sourced recovery interval is available. The cast adds no recovery animation
//! - roshan_slam: AbilityCastBackswing 0.57: carried over from the hand-written table, which recorded no source
//! - roshan_grab_and_throw: AbilityCastBackswing 0.53: carried over from the hand-written table, which recorded no source
//! - roshan_revengeroar: AbilityCastBackswing 0: No sourced recovery interval is available. The cast adds no recovery animation
//! - forest_troll_high_priest_heal: AbilityCastBackswing 0.7: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - fel_beast_haunt: AbilityCastBackswing 0.5: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - harpy_storm_chain_lightning: AbilityCastBackswing 0.67: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - centaur_khan_war_stomp: AbilityCastBackswing 0.57: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - giant_wolf_intimidate: AbilityCastBackswing 0.8: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - satyr_trickster_purge: AbilityCastBackswing 0.8: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - satyr_soulstealer_mana_burn: AbilityCastBackswing 0.8: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - satyr_hellcaller_shockwave: AbilityCastBackswing 0.83: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - ogre_bruiser_ogre_smash: AbilityCastBackswing 0.85: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - ogre_magi_frost_armor: AbilityCastBackswing 0.5: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - mud_golem_hurl_boulder: AbilityCastBackswing 0.6: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - polar_furbolg_ursa_warrior_thunder_clap: AbilityCastBackswing 0.6: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - enraged_wildkin_hurricane: AbilityCastBackswing 0.8: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - dark_troll_warlord_ensnare: AbilityCastBackswing 0.36: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - dark_troll_warlord_raise_dead: AbilityCastBackswing 1.2: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - black_dragon_fireball: AbilityCastBackswing 1.1: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - big_thunder_lizard_slam: AbilityCastBackswing 0.43: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - big_thunder_lizard_frenzy: AbilityCastBackswing 0.8: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - ice_shaman_incendiary_bomb: AbilityCastBackswing 0.65: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - spawnlord_master_stomp: AbilityCastBackswing 1.37: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - frogmen_congregation_of_the_deep: AbilityCastBackswing 0.2: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - frogmen_water_bubble_small: AbilityCastBackswing 1.1: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - frogmen_water_bubble_medium: AbilityCastBackswing 1.1: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - frogmen_water_bubble_large: AbilityCastBackswing 1.1: Liquipedia, the article of the creep carrying it (read 2026-10-18): the ability scripts carry no backswing
//! - retired berserker_troll_break, frozen: Dota 7.41f, the script row of berserker_troll_break, a passive that breaks the target of an attack; Dota 7.42 removed it from the Hill Troll Berserker ("Removed Break Ability") and reused the key for another ability
//! - retired kobold_disarm, frozen: Dota 7.41f, the script row of kobold_disarm, a passive that disarms on the third blow (its `hits` is Liquipedia's Kobold Soldier article, read 2026-10-18: the row holds none); Dota 7.42 reworked the ability into a cast and kept the key
//! - retired warpine_raider_seed_shot, frozen: Seed Shot's former cast timing and cost. Snowball Shot uses a separate identity.
//! - retired black_dragon_fireball, frozen: Fireball's former cast timing and cost. Searing Swoop uses a separate identity.

use crate::{
    AbilityData, Behavior as B, Dec as D, Ms, NeutralUnitData, ScriptData, ScriptValue,
    TargetFlags as F, TargetTeam, UnitAttack, UnitHull, UnitMovement, UnitTargets as T,
};

macro_rules! ability {
    ($name:ident = $key:literal, $behavior:expr; $(($k:literal, [$($v:expr),* $(,)?])),* $(,)?) => {
        pub(crate) const $name: ScriptData = ScriptData::new($key, &[$(($k, &[$(D($v)),*])),*]).with_behavior($behavior);
    };
}

pub(crate) const NPC_DOTA_NEUTRAL_KOBOLD: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_kobold",
    abilities: &["kobold_tunneler_prospecting", "neutral_upgrade"],
    bounty_gold: (6, 8),
    bounty_xp: 18,
    move_speed: 290,
    health: 280,
    day_vision: 1400,
    attack_point: D::of("0.38"),
    damage: (18, 19),
    base_attack_speed: 200,
    attack_backswing: D::of("0.6"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_KOBOLD_TUNNELER: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_kobold_tunneler",
    abilities: &["bota_kobold_steal_weapon", "neutral_upgrade"],
    armor: 1,
    bounty_gold: (11, 13),
    bounty_xp: 17,
    move_speed: 270,
    health: 325,
    attack_point: D::of("0.38"),
    damage: (22, 23),
    base_attack_speed: 200,
    attack_backswing: D::of("0.6"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_KOBOLD_TASKMASTER: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_kobold_taskmaster",
    creep_level: 2,
    abilities: &["kobold_taskmaster_speed_aura", "neutral_upgrade"],
    armor: 2,
    bounty_gold: (19, 21),
    bounty_xp: 30,
    move_speed: 330,
    health: 400,
    attack_point: D::of("0.38"),
    damage: (24, 26),
    attack_range: 110,
    base_attack_speed: 200,
    attack_backswing: D::of("0.6"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_FOREST_TROLL_BERSERKER: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_forest_troll_berserker",
    creep_level: 2,
    attack: UnitAttack::Ranged,
    abilities: &["creep_piercing", "neutral_upgrade"],
    armor: 1,
    bounty_gold: (16, 18),
    bounty_xp: 28,
    move_speed: 270,
    health: 500,
    acquisition: 300,
    damage: (28, 37),
    attack_range: 450,
    projectile_speed: Some(1500),
    base_attack_speed: 125,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_FOREST_TROLL_HIGH_PRIEST: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_forest_troll_high_priest",
    creep_level: 2,
    attack: UnitAttack::Ranged,
    abilities: &[
        "forest_troll_high_priest_heal",
        "forest_troll_high_priest_heal_amp_aura",
        "creep_piercing",
        "neutral_upgrade",
    ],
    bounty_gold: (16, 18),
    bounty_xp: 28,
    move_speed: 290,
    health: 450,
    mana: 500,
    day_vision: 1400,
    acquisition: 300,
    damage: (28, 34),
    attack_range: 500,
    projectile_speed: Some(1500),
    base_attack_speed: 125,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_GNOLL_ASSASSIN: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_gnoll_assassin",
    creep_level: 2,
    attack: UnitAttack::Ranged,
    abilities: &[
        "gnoll_assassin_envenomed_weapon",
        "creep_piercing",
        "neutral_upgrade",
    ],
    armor: 1,
    bounty_gold: (16, 18),
    bounty_xp: 30,
    move_speed: 270,
    health: 400,
    day_vision: 400,
    night_vision: 400,
    acquisition: 800,
    attack_point: D::of("0.4"),
    damage: (25, 27),
    attack_range: 500,
    projectile_speed: Some(1500),
    base_attack_speed: 125,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_FEL_BEAST: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_fel_beast",
    creep_level: 2,
    abilities: &["fel_beast_haunt", "neutral_upgrade"],
    armor: 1,
    bounty_gold: (16, 18),
    bounty_xp: 26,
    move_speed: 350,
    health: 400,
    mana: 200,
    attack_point: D::of("0.4"),
    damage: (14, 15),
    base_attack_speed: 135,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_GHOST: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_ghost",
    creep_level: 3,
    attack: UnitAttack::Ranged,
    abilities: &["ghost_frost_attack", "creep_piercing", "neutral_upgrade"],
    armor: 2,
    bounty_gold: (23, 25),
    bounty_xp: 42,
    move_speed: 320,
    health: 500,
    mana: 400,
    acquisition: 300,
    damage: (38, 43),
    attack_range: 400,
    projectile_speed: Some(1200),
    base_attack_speed: 165,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_HARPY_SCOUT: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_harpy_scout",
    creep_level: 2,
    attack: UnitAttack::Ranged,
    abilities: &["harpy_scout_take_off", "creep_piercing", "neutral_upgrade"],
    armor: 1,
    bounty_gold: (14, 16),
    bounty_xp: 26,
    move_speed: 280,
    health: 400,
    mana: 200,
    day_vision: 1200,
    acquisition: 300,
    damage: (28, 34),
    attack_range: 300,
    projectile_speed: Some(1200),
    base_attack_speed: 125,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_HARPY_STORM: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_harpy_storm",
    creep_level: 3,
    attack: UnitAttack::Ranged,
    abilities: &[
        "harpy_storm_chain_lightning",
        "creep_piercing",
        "neutral_upgrade",
    ],
    armor: 2,
    bounty_gold: (25, 27),
    bounty_xp: 42,
    move_speed: 310,
    health: 500,
    mana: 125,
    mana_regen: D::of("3"),
    day_vision: 1800,
    night_vision: 1800,
    acquisition: 300,
    damage: (30, 36),
    attack_range: 450,
    projectile_speed: Some(1200),
    base_attack_speed: 125,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_CENTAUR_OUTRUNNER: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_centaur_outrunner",
    creep_level: 2,
    abilities: &["mudgolem_cloak_aura", "neutral_upgrade"],
    armor: 1,
    bounty_gold: (16, 18),
    bounty_xp: 32,
    move_speed: 320,
    health: 350,
    damage: (18, 20),
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_CENTAUR_KHAN: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_centaur_khan",
    creep_level: 5,
    abilities: &["centaur_khan_war_stomp", "neutral_upgrade"],
    armor: 4,
    bounty_gold: (49, 54),
    bounty_xp: 90,
    move_speed: 320,
    health: 1100,
    health_regen: D::of("1"),
    mana: 200,
    damage: (49, 55),
    base_attack_speed: 135,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_GIANT_WOLF: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_giant_wolf",
    creep_level: 3,
    abilities: &["giant_wolf_intimidate", "neutral_upgrade"],
    armor: 1,
    bounty_gold: (18, 22),
    bounty_xp: 40,
    move_speed: 350,
    health: 500,
    mana: 200,
    attack_point: D::of("0.33"),
    damage: (15, 17),
    attack_range: 90,
    base_attack_speed: 125,
    attack_backswing: D::of("0.64"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_ALPHA_WOLF: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_alpha_wolf",
    creep_level: 5,
    abilities: &[
        "alpha_wolf_critical_strike",
        "alpha_wolf_command_aura",
        "neutral_upgrade",
    ],
    armor: 3,
    bounty_gold: (32, 34),
    bounty_xp: 60,
    move_speed: 350,
    health: 600,
    attack_point: D::of("0.33"),
    damage: (27, 29),
    attack_range: 90,
    base_attack_speed: 150,
    attack_backswing: D::of("0.64"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_SATYR_TRICKSTER: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_satyr_trickster",
    creep_level: 2,
    attack: UnitAttack::Ranged,
    abilities: &["satyr_trickster_purge", "neutral_upgrade"],
    bounty_gold: (15, 17),
    bounty_xp: 30,
    move_speed: 300,
    health: 300,
    mana: 500,
    acquisition: 280,
    damage: (10, 12),
    attack_range: 280,
    projectile_speed: Some(1500),
    base_attack_speed: 125,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_SATYR_SOULSTEALER: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_satyr_soulstealer",
    creep_level: 4,
    abilities: &[
        "satyr_soulstealer_mana_burn",
        "forest_troll_high_priest_mana_aura",
        "neutral_upgrade",
    ],
    armor: 2,
    bounty_gold: (16, 18),
    bounty_xp: 40,
    move_speed: 270,
    health: 600,
    mana: 300,
    acquisition: 300,
    damage: (21, 23),
    base_attack_speed: 125,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_SATYR_HELLCALLER: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_satyr_hellcaller",
    creep_level: 6,
    abilities: &[
        "satyr_hellcaller_shockwave",
        "satyr_hellcaller_unholy_aura",
        "neutral_upgrade",
    ],
    armor: 2,
    bounty_gold: (60, 66),
    bounty_xp: 90,
    move_speed: 290,
    health: 1100,
    health_regen: D::of("1"),
    mana: 400,
    acquisition: 300,
    damage: (49, 55),
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_OGRE_MAULER: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_ogre_mauler",
    creep_level: 2,
    abilities: &["ogre_bruiser_ogre_smash", "neutral_upgrade"],
    armor: 1,
    bounty_gold: (22, 26),
    bounty_xp: 32,
    move_speed: 270,
    health: 800,
    damage: (22, 24),
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_OGRE_MAGI: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_ogre_magi",
    creep_level: 3,
    abilities: &["ogre_magi_frost_armor", "neutral_upgrade"],
    bounty_gold: (28, 32),
    bounty_xp: 48,
    move_speed: 270,
    health: 600,
    mana: 400,
    damage: (18, 20),
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_MUD_GOLEM: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_mud_golem",
    creep_level: 4,
    abilities: &[
        "mud_golem_hurl_big_boulder",
        "mud_golem_rock_destroy",
        "neutral_upgrade",
    ],
    bounty_gold: (19, 21),
    bounty_xp: 32,
    move_speed: 310,
    health: 750,
    mana: 400,
    damage: (24, 26),
    base_attack_speed: 150,
    magic_resist: 30,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_MUD_GOLEM_SPLIT: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_mud_golem_split",
    creep_level: 4,
    abilities: &["mud_golem_hurl_boulder", "neutral_upgrade"],
    bounty_gold: (6, 10),
    bounty_xp: 18,
    move_speed: 310,
    health: 250,
    mana: 400,
    damage: (10, 14),
    base_attack_speed: 150,
    magic_resist: 33,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_POLAR_FURBOLG_CHAMPION: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_polar_furbolg_champion",
    creep_level: 4,
    abilities: &[
        "centaur_khan_endurance_aura",
        "furbolg_enrage_attack_speed",
        "neutral_upgrade",
    ],
    armor: 3,
    bounty_gold: (30, 38),
    bounty_xp: 66,
    move_speed: 320,
    health: 700,
    damage: (39, 44),
    base_attack_speed: 135,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_POLAR_FURBOLG_URSA_WARRIOR: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_polar_furbolg_ursa_warrior",
    creep_level: 5,
    abilities: &[
        "polar_furbolg_ursa_warrior_thunder_clap",
        "furbolg_enrage_damage",
        "neutral_upgrade",
    ],
    armor: 4,
    bounty_gold: (62, 66),
    bounty_xp: 90,
    move_speed: 320,
    health: 950,
    health_regen: D::of("1"),
    mana: 300,
    damage: (49, 55),
    base_attack_speed: 135,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_WILDKIN: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_wildkin",
    abilities: &["enraged_wildkin_tornado", "neutral_upgrade"],
    armor: 2,
    bounty_gold: (16, 18),
    bounty_xp: 26,
    move_speed: 300,
    health: 350,
    mana: 200,
    damage: (18, 20),
    attack_range: 128,
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_ENRAGED_WILDKIN: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_enraged_wildkin",
    creep_level: 5,
    abilities: &[
        "enraged_wildkin_hurricane",
        "enraged_wildkin_toughness_aura",
        "neutral_upgrade",
    ],
    armor: 4,
    bounty_gold: (52, 58),
    bounty_xp: 90,
    move_speed: 320,
    health: 950,
    mana: 400,
    damage: (50, 56),
    attack_range: 128,
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_DARK_TROLL: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_dark_troll",
    creep_level: 3,
    attack: UnitAttack::Ranged,
    abilities: &[
        "dark_troll_warlord_ensnare",
        "creep_piercing",
        "neutral_upgrade",
    ],
    bounty_gold: (17, 19),
    bounty_xp: 42,
    move_speed: 270,
    health: 500,
    mana: 200,
    acquisition: 250,
    damage: (24, 27),
    attack_range: 250,
    projectile_speed: Some(1200),
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_DARK_TROLL_WARLORD: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_dark_troll_warlord",
    creep_level: 6,
    attack: UnitAttack::Ranged,
    abilities: &["dark_troll_warlord_raise_dead", "neutral_upgrade"],
    armor: 4,
    bounty_gold: (40, 46),
    bounty_xp: 90,
    move_speed: 300,
    health: 1100,
    mana: 250,
    acquisition: 250,
    damage: (40, 45),
    attack_range: 250,
    projectile_speed: Some(1200),
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_WARPINE_RAIDER: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_warpine_raider",
    creep_level: 5,
    abilities: &["bota_odobenus_snowball_shot", "neutral_upgrade"],
    armor: 6,
    bounty_gold: (43, 45),
    bounty_xp: 76,
    move_speed: 310,
    health: 850,
    health_regen: D::of("2.5"),
    mana: 300,
    damage: (39, 41),
    base_attack_speed: 150,
    magic_resist: 30,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_BLACK_DRAKE: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_black_drake",
    creep_level: 3,
    attack: UnitAttack::Ranged,
    abilities: &["black_drake_magic_amplification_aura", "neutral_upgrade"],
    armor: 2,
    bounty_gold: (37, 43),
    bounty_xp: 95,
    move_speed: 350,
    health: 950,
    acquisition: 300,
    attack_point: D::of("0.5"),
    damage: (20, 22),
    attack_range: 300,
    projectile_speed: Some(900),
    base_attack_speed: 120,
    ancient: true,
    magic_resist: 25,
    attack_backswing: D::of("0.56"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_BLACK_DRAGON: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_black_dragon",
    creep_level: 6,
    attack: UnitAttack::Ranged,
    abilities: &[
        "bota_black_dragon_searing_swoop",
        "black_dragon_splash_attack",
        "black_dragon_dragonhide_aura",
        "neutral_upgrade",
    ],
    armor: 4,
    bounty_gold: (76, 80),
    bounty_xp: 124,
    move_speed: 300,
    health: 2000,
    health_regen: D::of("2"),
    mana: 500,
    acquisition: 300,
    attack_point: D::of("0.5"),
    damage: (62, 68),
    attack_range: 300,
    projectile_speed: Some(1500),
    base_attack_speed: 135,
    ancient: true,
    magic_resist: 30,
    attack_backswing: D::of("0.56"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_ROCK_GOLEM: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_rock_golem",
    creep_level: 5,
    abilities: &["ancient_rock_golem_weakening_aura", "neutral_upgrade"],
    armor: 4,
    bounty_gold: (33, 39),
    bounty_xp: 95,
    move_speed: 270,
    health: 800,
    mana: 400,
    damage: (22, 24),
    base_attack_speed: 150,
    ancient: true,
    magic_resist: 30,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_GRANITE_GOLEM: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_granite_golem",
    creep_level: 6,
    abilities: &["granite_golem_hp_aura", "neutral_upgrade"],
    armor: 8,
    bounty_gold: (68, 72),
    bounty_xp: 124,
    move_speed: 270,
    health: 1500,
    health_regen: D::of("1.5"),
    mana: 600,
    mana_regen: D::of("1.5"),
    damage: (80, 84),
    attack_range: 128,
    base_attack_speed: 150,
    ancient: true,
    magic_resist: 30,
    turn_rate: D::of("0.5"),
    attack_backswing: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_SMALL_THUNDER_LIZARD: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_small_thunder_lizard",
    creep_level: 5,
    attack: UnitAttack::Ranged,
    abilities: &["big_thunder_lizard_wardrums_aura", "neutral_upgrade"],
    armor: 3,
    bounty_gold: (38, 44),
    bounty_xp: 95,
    move_speed: 270,
    health: 800,
    mana: 400,
    day_vision: 1400,
    acquisition: 800,
    attack_point: D::of("0.5"),
    damage: (32, 34),
    attack_range: 300,
    attack_rate: D::of("1.8"),
    projectile_speed: Some(1500),
    ancient: true,
    magic_resist: 50,
    turn_rate: D::of("0.5"),
    attack_backswing: D::of("0.56"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_BIG_THUNDER_LIZARD: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_big_thunder_lizard",
    creep_level: 6,
    attack: UnitAttack::Ranged,
    abilities: &[
        "big_thunder_lizard_slam",
        "big_thunder_lizard_frenzy",
        "neutral_upgrade",
    ],
    armor: 3,
    bounty_gold: (68, 72),
    bounty_xp: 124,
    move_speed: 270,
    health: 1700,
    mana: 400,
    day_vision: 1400,
    acquisition: 300,
    damage: (60, 65),
    attack_range: 300,
    projectile_speed: Some(1500),
    base_attack_speed: 120,
    ancient: true,
    magic_resist: 30,
    attack_backswing: D::of("0.56"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_FROSTBITTEN_GOLEM: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_frostbitten_golem",
    creep_level: 5,
    abilities: &["frostbitten_golem_time_warp_aura", "neutral_upgrade"],
    armor: 7,
    bounty_gold: (37, 43),
    bounty_xp: 95,
    move_speed: 300,
    health: 900,
    health_regen: D::of("2"),
    damage: (29, 31),
    base_attack_speed: 150,
    ancient: true,
    magic_resist: 30,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_ICE_SHAMAN: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_ice_shaman",
    creep_level: 6,
    attack: UnitAttack::Ranged,
    abilities: &["ice_shaman_incendiary_bomb", "neutral_upgrade"],
    armor: 3,
    bounty_gold: (76, 80),
    bounty_xp: 124,
    move_speed: 290,
    health: 1500,
    mana: 400,
    day_vision: 1400,
    attack_point: D::of("0.7"),
    damage: (58, 62),
    attack_range: 500,
    projectile_speed: Some(1500),
    base_attack_speed: 135,
    ancient: true,
    magic_resist: 30,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_PROWLER_ACOLYTE: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_prowler_acolyte",
    creep_level: 3,
    abilities: &["spawnlord_aura", "neutral_upgrade"],
    armor: 11,
    bounty_gold: (37, 43),
    bounty_xp: 95,
    move_speed: 270,
    health: 750,
    mana: 400,
    damage: (33, 38),
    base_attack_speed: 135,
    ancient: true,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_PROWLER_SHAMAN: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_prowler_shaman",
    creep_level: 6,
    abilities: &[
        "spawnlord_master_stomp",
        "spawnlord_master_freeze",
        "neutral_upgrade",
    ],
    armor: 12,
    bounty_gold: (76, 80),
    bounty_xp: 124,
    move_speed: 300,
    health: 1400,
    mana: 400,
    damage: (59, 65),
    base_attack_speed: 135,
    ancient: true,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_TADPOLE: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_tadpole",
    creep_level: 2,
    abilities: &["frogmen_riverborn_aura", "neutral_upgrade"],
    armor: 1,
    bounty_gold: (17, 19),
    bounty_xp: 30,
    move_speed: 270,
    health: 400,
    mana: 200,
    day_vision: 400,
    night_vision: 400,
    acquisition: 800,
    attack_point: D::of("0.4"),
    damage: (19, 21),
    base_attack_speed: 125,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_FROGLET: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_froglet",
    creep_level: 4,
    abilities: &[
        "frogmen_arm_of_the_deep",
        "frogmen_riverborn_aura",
        "neutral_upgrade",
    ],
    armor: 2,
    bounty_gold: (25, 29),
    bounty_xp: 42,
    move_speed: 290,
    health: 700,
    mana: 300,
    damage: (22, 24),
    base_attack_speed: 150,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_GROWN_FROG: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_grown_frog",
    creep_level: 4,
    abilities: &[
        "frogmen_tendrils_of_the_deep",
        "frogmen_riverborn_aura",
        "neutral_upgrade",
    ],
    armor: 3,
    bounty_gold: (37, 41),
    bounty_xp: 55,
    move_speed: 300,
    health: 900,
    mana: 350,
    damage: (41, 46),
    base_attack_speed: 135,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_ANCIENT_FROG: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_ancient_frog",
    creep_level: 5,
    abilities: &[
        "frogmen_congregation_of_the_deep",
        "frogmen_riverborn_aura",
        "neutral_upgrade",
    ],
    armor: 5,
    bounty_gold: (53, 56),
    bounty_xp: 104,
    move_speed: 300,
    health: 1250,
    health_regen: D::of("2"),
    mana: 450,
    damage: (60, 64),
    base_attack_speed: 150,
    ancient: true,
    magic_resist: 30,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_FROGLET_MAGE: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_froglet_mage",
    creep_level: 4,
    attack: UnitAttack::Ranged,
    abilities: &[
        "frogmen_water_bubble_small",
        "frogmen_riverborn_aura",
        "neutral_upgrade",
    ],
    armor: 2,
    bounty_gold: (25, 29),
    bounty_xp: 42,
    move_speed: 290,
    health: 700,
    mana: 300,
    acquisition: 250,
    damage: (24, 27),
    attack_range: 250,
    projectile_speed: Some(1200),
    base_attack_speed: 150,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_GROWN_FROG_MAGE: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_grown_frog_mage",
    creep_level: 4,
    attack: UnitAttack::Ranged,
    abilities: &[
        "frogmen_water_bubble_medium",
        "frogmen_riverborn_aura",
        "neutral_upgrade",
    ],
    armor: 3,
    bounty_gold: (37, 41),
    bounty_xp: 55,
    move_speed: 300,
    health: 900,
    mana: 350,
    acquisition: 250,
    damage: (40, 45),
    attack_range: 250,
    projectile_speed: Some(1200),
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_ANCIENT_FROG_MAGE: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_ancient_frog_mage",
    creep_level: 5,
    attack: UnitAttack::Ranged,
    abilities: &[
        "frogmen_water_bubble_large",
        "frogmen_riverborn_aura",
        "neutral_upgrade",
    ],
    armor: 5,
    bounty_gold: (53, 56),
    bounty_xp: 104,
    move_speed: 300,
    health: 1250,
    health_regen: D::of("2"),
    mana: 450,
    attack_point: D::of("0.7"),
    damage: (58, 62),
    attack_range: 500,
    projectile_speed: Some(1500),
    base_attack_speed: 135,
    ancient: true,
    magic_resist: 30,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_DARK_TROLL_WARLORD_SKELETON_WARRIOR: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_dark_troll_warlord_skeleton_warrior",
    hull: Some(UnitHull::Small),
    abilities: &["hill_troll_rally", "neutral_upgrade"],
    bounty_gold: (2, 4),
    bounty_xp: 4,
    move_speed: 270,
    health: 250,
    health_regen: D::of("0"),
    mana: 200,
    mana_regen: D::of("0"),
    night_vision: 600,
    acquisition: 300,
    attack_point: D::of("0.56"),
    damage: (11, 13),
    attack_range: 90,
    attack_rate: D::of("1"),
    attack_backswing: D::of("0.44"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_ENRAGED_WILDKIN_TORNADO: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_enraged_wildkin_tornado",
    creep_level: 4,
    attack: UnitAttack::None,
    movement: UnitMovement::Fly,
    hull: Some(UnitHull::Regular),
    abilities: &["tornado_tempest"],
    move_speed: 125,
    health: 500,
    mana_regen: D::of("0"),
    day_vision: 300,
    night_vision: 300,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_RADIGULL: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_radigull",
    creep_level: 4,
    attack: UnitAttack::Ranged,
    abilities: &["radigull_eggstremism", "neutral_upgrade"],
    bounty_gold: (34, 36),
    bounty_xp: 62,
    move_speed: 310,
    health: 800,
    mana: 400,
    damage: (30, 32),
    attack_range: 400,
    projectile_speed: Some(900),
    base_attack_speed: 150,
    magic_resist: 30,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_ODOBENUS_FOOTMAN: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_odobenus_footman",
    creep_level: 3,
    abilities: &["odobenus_blight", "neutral_upgrade"],
    armor: 1,
    bounty_gold: (18, 22),
    bounty_xp: 40,
    move_speed: 350,
    health: 500,
    mana: 200,
    damage: (16, 18),
    base_attack_speed: 125,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_ODOBENUS_FROSTMAGE: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_odobenus_frostmage",
    creep_level: 5,
    abilities: &["bota_odobenus_snowball_shot", "neutral_upgrade"],
    armor: 3,
    bounty_gold: (32, 34),
    bounty_xp: 60,
    move_speed: 350,
    health: 600,
    mana: 300,
    damage: (26, 30),
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_EIMERMOLE: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_eimermole",
    creep_level: 4,
    abilities: &["eimermole_miners_aura", "neutral_upgrade"],
    armor: 3,
    bounty_gold: (30, 38),
    bounty_xp: 66,
    move_speed: 320,
    health: 700,
    damage: (39, 44),
    base_attack_speed: 135,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_EIMERMOLE_FOREMAN: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_eimermole_foreman",
    creep_level: 5,
    abilities: &["eimermole_miners_slam", "neutral_upgrade"],
    armor: 4,
    bounty_gold: (62, 66),
    bounty_xp: 90,
    move_speed: 320,
    health: 950,
    health_regen: D::of("1"),
    mana: 300,
    damage: (49, 55),
    base_attack_speed: 135,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_OGRE_SEAL: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_ogre_seal",
    creep_level: 6,
    abilities: &["ogre_seal_flop", "neutral_upgrade"],
    armor: 3,
    bounty_gold: (68, 72),
    bounty_xp: 124,
    move_speed: 270,
    health: 1700,
    mana: 400,
    day_vision: 1400,
    acquisition: 300,
    attack_point: D::of("0.571"),
    damage: (60, 65),
    attack_range: 150,
    base_attack_speed: 120,
    ancient: true,
    magic_resist: 30,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_OGRE_SEAL_PUP: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_ogre_seal_pup",
    creep_level: 5,
    abilities: &["ogre_seal_pup_disapproval_aura", "neutral_upgrade"],
    armor: 3,
    bounty_gold: (38, 44),
    bounty_xp: 95,
    move_speed: 270,
    health: 800,
    mana: 400,
    day_vision: 1400,
    acquisition: 800,
    attack_point: D::of("0.571"),
    damage: (32, 34),
    attack_range: 128,
    attack_rate: D::of("1.8"),
    ancient: true,
    magic_resist: 50,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_KOBOLD_TUNNELER_GOLD: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_kobold_tunneler_gold",
    offered: false,
    abilities: &[
        "bota_kobold_steal_weapon",
        "neutral_upgrade",
        "neutral_gold_upgrade_ability",
    ],
    armor: 1,
    bounty_gold: (12, 14),
    bounty_xp: 17,
    move_speed: 270,
    health: 325,
    attack_point: D::of("0.38"),
    damage: (22, 23),
    base_attack_speed: 200,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_GNOLL_ASSASSIN_GOLD: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_gnoll_assassin_gold",
    offered: false,
    creep_level: 2,
    attack: UnitAttack::Ranged,
    abilities: &[
        "gnoll_assassin_envenomed_weapon",
        "creep_piercing",
        "neutral_upgrade",
        "neutral_gold_upgrade_ability",
    ],
    armor: 1,
    bounty_gold: (16, 18),
    bounty_xp: 30,
    move_speed: 270,
    health: 400,
    day_vision: 400,
    night_vision: 400,
    acquisition: 800,
    attack_point: D::of("0.4"),
    damage: (25, 27),
    attack_range: 500,
    projectile_speed: Some(1500),
    base_attack_speed: 125,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_ALPHA_WOLF_GOLD: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_alpha_wolf_gold",
    offered: false,
    creep_level: 5,
    abilities: &[
        "alpha_wolf_critical_strike",
        "alpha_wolf_command_aura",
        "neutral_upgrade",
        "neutral_gold_upgrade_ability",
    ],
    armor: 3,
    bounty_gold: (32, 34),
    bounty_xp: 60,
    move_speed: 350,
    health: 600,
    attack_point: D::of("0.33"),
    damage: (27, 29),
    attack_range: 90,
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_MUD_GOLEM_GOLD: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_mud_golem_gold",
    offered: false,
    creep_level: 4,
    abilities: &[
        "mud_golem_hurl_big_boulder",
        "mud_golem_rock_destroy",
        "neutral_upgrade",
        "neutral_gold_upgrade_ability",
    ],
    bounty_gold: (19, 21),
    bounty_xp: 32,
    move_speed: 310,
    health: 750,
    mana: 400,
    damage: (24, 26),
    base_attack_speed: 150,
    magic_resist: 30,
    turn_rate: D::of("0.5"),
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_ENRAGED_WILDKIN_GOLD: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_enraged_wildkin_gold",
    offered: false,
    creep_level: 5,
    abilities: &[
        "enraged_wildkin_hurricane",
        "enraged_wildkin_toughness_aura",
        "neutral_upgrade",
        "neutral_gold_upgrade_ability",
    ],
    armor: 4,
    bounty_gold: (58, 64),
    bounty_xp: 90,
    move_speed: 320,
    health: 950,
    mana: 400,
    damage: (50, 56),
    attack_range: 128,
    base_attack_speed: 150,
    ..NeutralUnitData::DEFAULT
};

pub(crate) const NPC_DOTA_NEUTRAL_POLAR_FURBOLG_CHAMPION_GOLD: NeutralUnitData = NeutralUnitData {
    key: "npc_dota_neutral_polar_furbolg_champion_gold",
    offered: false,
    creep_level: 4,
    abilities: &[
        "centaur_khan_endurance_aura",
        "furbolg_enrage_attack_speed",
        "neutral_upgrade",
        "neutral_gold_upgrade_ability",
    ],
    armor: 3,
    bounty_gold: (30, 38),
    bounty_xp: 66,
    move_speed: 320,
    health: 700,
    damage: (39, 44),
    base_attack_speed: 135,
    ..NeutralUnitData::DEFAULT
};

ability! { KOBOLD_TUNNELER_PROSPECTING = "kobold_tunneler_prospecting", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("gpm_aura", [20000, 25000, 30000, 40000]),
    ("radius", [1200000]),
}

/// The numbers of `kobold_tunneler_prospecting`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct KoboldTunnelerProspectingValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub gpm_aura: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const KOBOLD_TUNNELER_PROSPECTING_V: KoboldTunnelerProspectingValues =
    KoboldTunnelerProspectingValues {
        max_level: ScriptValue::of(KOBOLD_TUNNELER_PROSPECTING.value("MaxLevel")),
        is_breakable: ScriptValue::of(KOBOLD_TUNNELER_PROSPECTING.value("IsBreakable")),
        gpm_aura: ScriptValue::of(KOBOLD_TUNNELER_PROSPECTING.value("gpm_aura")),
        radius: ScriptValue::of(KOBOLD_TUNNELER_PROSPECTING.value("radius")),
    };

ability! { NEUTRAL_UPGRADE = "neutral_upgrade", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("max_level", [30000]),
    ("increase_time", [450000]),
    ("increase_damage", [3000]),
    ("increase_aspd", [5000]),
    ("increase_health", [30000]),
    ("increase_armor", [500]),
    ("increase_gold", [1000]),
    ("increase_xp", [4000]),
    ("IsBreakable", [0]),
}

/// The numbers of `neutral_upgrade`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct NeutralUpgradeValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub max_level_2: ScriptValue,
    pub increase_time: ScriptValue,
    pub increase_damage: ScriptValue,
    pub increase_aspd: ScriptValue,
    pub increase_health: ScriptValue,
    pub increase_armor: ScriptValue,
    pub increase_gold: ScriptValue,
    pub increase_xp: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const NEUTRAL_UPGRADE_V: NeutralUpgradeValues = NeutralUpgradeValues {
    max_level: ScriptValue::of(NEUTRAL_UPGRADE.value("MaxLevel")),
    ability_cast_animation_slot: ScriptValue::of(NEUTRAL_UPGRADE.value("AbilityCastAnimationSlot")),
    max_level_2: ScriptValue::of(NEUTRAL_UPGRADE.value("max_level")),
    increase_time: ScriptValue::of(NEUTRAL_UPGRADE.value("increase_time")),
    increase_damage: ScriptValue::of(NEUTRAL_UPGRADE.value("increase_damage")),
    increase_aspd: ScriptValue::of(NEUTRAL_UPGRADE.value("increase_aspd")),
    increase_health: ScriptValue::of(NEUTRAL_UPGRADE.value("increase_health")),
    increase_armor: ScriptValue::of(NEUTRAL_UPGRADE.value("increase_armor")),
    increase_gold: ScriptValue::of(NEUTRAL_UPGRADE.value("increase_gold")),
    increase_xp: ScriptValue::of(NEUTRAL_UPGRADE.value("increase_xp")),
    is_breakable: ScriptValue::of(NEUTRAL_UPGRADE.value("IsBreakable")),
};

ability! { BOTA_KOBOLD_STEAL_WEAPON = "bota_kobold_steal_weapon", B::POINT;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastRange", [500000]),
    ("AbilityCastPoint", [1000]),
    ("AbilityManaCost", [0]),
    ("AbilityCastAnimationSlot", [1000]),
    ("AbilityCooldown", [9000]),
    ("radius", [75000]),
    ("speed", [2000000]),
    ("base_damage", [50000, 60000, 70000, 80000]),
    ("break_duration", [3000, 3500, 4000, 5000]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [0]),
}

/// The numbers of `bota_kobold_steal_weapon`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct BotaKoboldStealWeaponValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub radius: ScriptValue,
    pub speed: ScriptValue,
    pub base_damage: ScriptValue,
    pub break_duration: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const BOTA_KOBOLD_STEAL_WEAPON_V: BotaKoboldStealWeaponValues =
    BotaKoboldStealWeaponValues {
        max_level: ScriptValue::of(BOTA_KOBOLD_STEAL_WEAPON.value("MaxLevel")),
        is_breakable: ScriptValue::of(BOTA_KOBOLD_STEAL_WEAPON.value("IsBreakable")),
        ability_cast_range: ScriptValue::of(BOTA_KOBOLD_STEAL_WEAPON.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(BOTA_KOBOLD_STEAL_WEAPON.value("AbilityCastPoint")),
        ability_mana_cost: ScriptValue::of(BOTA_KOBOLD_STEAL_WEAPON.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            BOTA_KOBOLD_STEAL_WEAPON.value("AbilityCastAnimationSlot"),
        ),
        ability_cooldown: ScriptValue::of(BOTA_KOBOLD_STEAL_WEAPON.value("AbilityCooldown")),
        radius: ScriptValue::of(BOTA_KOBOLD_STEAL_WEAPON.value("radius")),
        speed: ScriptValue::of(BOTA_KOBOLD_STEAL_WEAPON.value("speed")),
        base_damage: ScriptValue::of(BOTA_KOBOLD_STEAL_WEAPON.value("base_damage")),
        break_duration: ScriptValue::of(BOTA_KOBOLD_STEAL_WEAPON.value("break_duration")),
        neutral_chance_to_cast: ScriptValue::of(
            BOTA_KOBOLD_STEAL_WEAPON.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            BOTA_KOBOLD_STEAL_WEAPON.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            BOTA_KOBOLD_STEAL_WEAPON.value("AbilityCastBackswing"),
        ),
    };

ability! { KOBOLD_TASKMASTER_SPEED_AURA = "kobold_taskmaster_speed_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("bonus_movement_speed", [12000, 13000, 14000, 16000]),
    ("radius", [1200000]),
}

/// The numbers of `kobold_taskmaster_speed_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct KoboldTaskmasterSpeedAuraValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub bonus_movement_speed: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const KOBOLD_TASKMASTER_SPEED_AURA_V: KoboldTaskmasterSpeedAuraValues =
    KoboldTaskmasterSpeedAuraValues {
        max_level: ScriptValue::of(KOBOLD_TASKMASTER_SPEED_AURA.value("MaxLevel")),
        ability_cast_animation_slot: ScriptValue::of(
            KOBOLD_TASKMASTER_SPEED_AURA.value("AbilityCastAnimationSlot"),
        ),
        is_breakable: ScriptValue::of(KOBOLD_TASKMASTER_SPEED_AURA.value("IsBreakable")),
        bonus_movement_speed: ScriptValue::of(
            KOBOLD_TASKMASTER_SPEED_AURA.value("bonus_movement_speed"),
        ),
        radius: ScriptValue::of(KOBOLD_TASKMASTER_SPEED_AURA.value("radius")),
    };

ability! { CREEP_PIERCING = "creep_piercing", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("creep_damage_bonus", [50000]),
    ("hero_damage_penalty", [-50000]),
    ("heavy_damage_penalty", [-50000]),
    ("IsBreakable", [0]),
}

/// The numbers of `creep_piercing`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct CreepPiercingValues {
    pub max_level: ScriptValue,
    pub creep_damage_bonus: ScriptValue,
    pub hero_damage_penalty: ScriptValue,
    pub heavy_damage_penalty: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const CREEP_PIERCING_V: CreepPiercingValues = CreepPiercingValues {
    max_level: ScriptValue::of(CREEP_PIERCING.value("MaxLevel")),
    creep_damage_bonus: ScriptValue::of(CREEP_PIERCING.value("creep_damage_bonus")),
    hero_damage_penalty: ScriptValue::of(CREEP_PIERCING.value("hero_damage_penalty")),
    heavy_damage_penalty: ScriptValue::of(CREEP_PIERCING.value("heavy_damage_penalty")),
    is_breakable: ScriptValue::of(CREEP_PIERCING.value("IsBreakable")),
};

ability! { FOREST_TROLL_HIGH_PRIEST_HEAL = "forest_troll_high_priest_heal", B::UNIT_TARGET.and(B::DONT_RESUME_ATTACK).and(B::AUTOCAST);
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [350000, 375000, 400000, 450000]),
    ("AbilityCastPoint", [500]),
    ("AbilityCooldown", [10000, 9000, 8000, 6000]),
    ("AbilityManaCost", [60000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("health", [100000]),
    ("neutral_chance_to_cast", [100000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [700]),
    ("IsBreakable", [0]),
}

/// The numbers of `forest_troll_high_priest_heal`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct ForestTrollHighPriestHealValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub health: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FOREST_TROLL_HIGH_PRIEST_HEAL_V: ForestTrollHighPriestHealValues =
    ForestTrollHighPriestHealValues {
        max_level: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_HEAL.value("MaxLevel")),
        ability_cast_range: ScriptValue::of(
            FOREST_TROLL_HIGH_PRIEST_HEAL.value("AbilityCastRange"),
        ),
        ability_cast_point: ScriptValue::of(
            FOREST_TROLL_HIGH_PRIEST_HEAL.value("AbilityCastPoint"),
        ),
        ability_cooldown: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_HEAL.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_HEAL.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            FOREST_TROLL_HIGH_PRIEST_HEAL.value("AbilityCastAnimationSlot"),
        ),
        health: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_HEAL.value("health")),
        neutral_chance_to_cast: ScriptValue::of(
            FOREST_TROLL_HIGH_PRIEST_HEAL.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            FOREST_TROLL_HIGH_PRIEST_HEAL.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            FOREST_TROLL_HIGH_PRIEST_HEAL.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_HEAL.value("IsBreakable")),
    };

ability! { FOREST_TROLL_HIGH_PRIEST_HEAL_AMP_AURA = "forest_troll_high_priest_heal_amp_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("heal_amp", [15000]),
    ("radius", [1200000]),
}

/// The numbers of `forest_troll_high_priest_heal_amp_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct ForestTrollHighPriestHealAmpAuraValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub heal_amp: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FOREST_TROLL_HIGH_PRIEST_HEAL_AMP_AURA_V: ForestTrollHighPriestHealAmpAuraValues =
    ForestTrollHighPriestHealAmpAuraValues {
        max_level: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_HEAL_AMP_AURA.value("MaxLevel")),
        is_breakable: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_HEAL_AMP_AURA.value("IsBreakable")),
        heal_amp: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_HEAL_AMP_AURA.value("heal_amp")),
        radius: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_HEAL_AMP_AURA.value("radius")),
    };

ability! { GNOLL_ASSASSIN_ENVENOMED_WEAPON = "gnoll_assassin_envenomed_weapon", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("damage_per_second", [0, 20000, 40000, 80000]),
    ("non_hero_duration", [20000]),
    ("hero_duration", [2000]),
    ("regen_reduction", [75000, 80000, 85000, 90000]),
}

/// The numbers of `gnoll_assassin_envenomed_weapon`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct GnollAssassinEnvenomedWeaponValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub damage_per_second: ScriptValue,
    pub non_hero_duration: ScriptValue,
    pub hero_duration: ScriptValue,
    pub regen_reduction: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const GNOLL_ASSASSIN_ENVENOMED_WEAPON_V: GnollAssassinEnvenomedWeaponValues =
    GnollAssassinEnvenomedWeaponValues {
        max_level: ScriptValue::of(GNOLL_ASSASSIN_ENVENOMED_WEAPON.value("MaxLevel")),
        ability_cast_animation_slot: ScriptValue::of(
            GNOLL_ASSASSIN_ENVENOMED_WEAPON.value("AbilityCastAnimationSlot"),
        ),
        is_breakable: ScriptValue::of(GNOLL_ASSASSIN_ENVENOMED_WEAPON.value("IsBreakable")),
        damage_per_second: ScriptValue::of(
            GNOLL_ASSASSIN_ENVENOMED_WEAPON.value("damage_per_second"),
        ),
        non_hero_duration: ScriptValue::of(
            GNOLL_ASSASSIN_ENVENOMED_WEAPON.value("non_hero_duration"),
        ),
        hero_duration: ScriptValue::of(GNOLL_ASSASSIN_ENVENOMED_WEAPON.value("hero_duration")),
        regen_reduction: ScriptValue::of(GNOLL_ASSASSIN_ENVENOMED_WEAPON.value("regen_reduction")),
    };

ability! { FEL_BEAST_HAUNT = "fel_beast_haunt", B::UNIT_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [600000]),
    ("AbilityCooldown", [15000, 13000, 11000, 7000]),
    ("AbilityManaCost", [75000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("projectile_speed", [500000, 600000, 700000, 800000]),
    ("duration", [3000]),
    ("AbilityCastBackswing", [500]),
    ("AbilityCastPoint", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `fel_beast_haunt`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct FelBeastHauntValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub projectile_speed: ScriptValue,
    pub duration: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FEL_BEAST_HAUNT_V: FelBeastHauntValues = FelBeastHauntValues {
    max_level: ScriptValue::of(FEL_BEAST_HAUNT.value("MaxLevel")),
    ability_cast_range: ScriptValue::of(FEL_BEAST_HAUNT.value("AbilityCastRange")),
    ability_cooldown: ScriptValue::of(FEL_BEAST_HAUNT.value("AbilityCooldown")),
    ability_mana_cost: ScriptValue::of(FEL_BEAST_HAUNT.value("AbilityManaCost")),
    ability_cast_animation_slot: ScriptValue::of(FEL_BEAST_HAUNT.value("AbilityCastAnimationSlot")),
    projectile_speed: ScriptValue::of(FEL_BEAST_HAUNT.value("projectile_speed")),
    duration: ScriptValue::of(FEL_BEAST_HAUNT.value("duration")),
    ability_cast_backswing: ScriptValue::of(FEL_BEAST_HAUNT.value("AbilityCastBackswing")),
    ability_cast_point: ScriptValue::of(FEL_BEAST_HAUNT.value("AbilityCastPoint")),
    is_breakable: ScriptValue::of(FEL_BEAST_HAUNT.value("IsBreakable")),
};

ability! { GHOST_FROST_ATTACK = "ghost_frost_attack", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("movespeed_slow", [-25000, -28000, -31000, -37000]),
    ("attackspeed_slow", [-25000, -28000, -31000, -37000]),
    ("duration", [1500]),
}

/// The numbers of `ghost_frost_attack`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct GhostFrostAttackValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub movespeed_slow: ScriptValue,
    pub attackspeed_slow: ScriptValue,
    pub duration: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const GHOST_FROST_ATTACK_V: GhostFrostAttackValues = GhostFrostAttackValues {
    max_level: ScriptValue::of(GHOST_FROST_ATTACK.value("MaxLevel")),
    ability_cast_animation_slot: ScriptValue::of(
        GHOST_FROST_ATTACK.value("AbilityCastAnimationSlot"),
    ),
    is_breakable: ScriptValue::of(GHOST_FROST_ATTACK.value("IsBreakable")),
    movespeed_slow: ScriptValue::of(GHOST_FROST_ATTACK.value("movespeed_slow")),
    attackspeed_slow: ScriptValue::of(GHOST_FROST_ATTACK.value("attackspeed_slow")),
    duration: ScriptValue::of(GHOST_FROST_ATTACK.value("duration")),
};

ability! { HARPY_SCOUT_TAKE_OFF = "harpy_scout_take_off", B::NO_TARGET.and(B::TOGGLE).and(B::IGNORE_CHANNEL);
    ("MaxLevel", [1000]),
    ("AbilityCastPoint", [1500]),
    ("AbilityCooldown", [10000]),
    ("AbilityManaCost", [20000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("move_speed_penalty", [50000, 40000, 30000, 10000]),
    ("cost_per_second", [4000]),
    ("AbilityCastBackswing", [0]),
    ("AbilityCastRange", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `harpy_scout_take_off`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct HarpyScoutTakeOffValues {
    pub max_level: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub move_speed_penalty: ScriptValue,
    pub cost_per_second: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const HARPY_SCOUT_TAKE_OFF_V: HarpyScoutTakeOffValues = HarpyScoutTakeOffValues {
    max_level: ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("MaxLevel")),
    ability_cast_point: ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("AbilityCastPoint")),
    ability_cooldown: ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("AbilityCooldown")),
    ability_mana_cost: ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("AbilityManaCost")),
    ability_cast_animation_slot: ScriptValue::of(
        HARPY_SCOUT_TAKE_OFF.value("AbilityCastAnimationSlot"),
    ),
    move_speed_penalty: ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("move_speed_penalty")),
    cost_per_second: ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("cost_per_second")),
    ability_cast_backswing: ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("AbilityCastBackswing")),
    ability_cast_range: ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("AbilityCastRange")),
    is_breakable: ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("IsBreakable")),
};

ability! { HARPY_STORM_CHAIN_LIGHTNING = "harpy_storm_chain_lightning", B::UNIT_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [900000]),
    ("AbilityCastPoint", [300]),
    ("AbilityCooldown", [4000]),
    ("AbilityManaCost", [60000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("initial_damage", [120000, 170000, 220000, 270000]),
    ("jump_range", [500000]),
    ("jump_delay", [250]),
    ("damage_percent_loss", [25000, 20000, 15000, 10000]),
    ("max_targets", [4000]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [670]),
    ("IsBreakable", [0]),
}

/// The numbers of `harpy_storm_chain_lightning`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct HarpyStormChainLightningValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub initial_damage: ScriptValue,
    pub jump_range: ScriptValue,
    pub jump_delay: ScriptValue,
    pub damage_percent_loss: ScriptValue,
    pub max_targets: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const HARPY_STORM_CHAIN_LIGHTNING_V: HarpyStormChainLightningValues =
    HarpyStormChainLightningValues {
        max_level: ScriptValue::of(HARPY_STORM_CHAIN_LIGHTNING.value("MaxLevel")),
        ability_cast_range: ScriptValue::of(HARPY_STORM_CHAIN_LIGHTNING.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(HARPY_STORM_CHAIN_LIGHTNING.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(HARPY_STORM_CHAIN_LIGHTNING.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(HARPY_STORM_CHAIN_LIGHTNING.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            HARPY_STORM_CHAIN_LIGHTNING.value("AbilityCastAnimationSlot"),
        ),
        initial_damage: ScriptValue::of(HARPY_STORM_CHAIN_LIGHTNING.value("initial_damage")),
        jump_range: ScriptValue::of(HARPY_STORM_CHAIN_LIGHTNING.value("jump_range")),
        jump_delay: ScriptValue::of(HARPY_STORM_CHAIN_LIGHTNING.value("jump_delay")),
        damage_percent_loss: ScriptValue::of(
            HARPY_STORM_CHAIN_LIGHTNING.value("damage_percent_loss"),
        ),
        max_targets: ScriptValue::of(HARPY_STORM_CHAIN_LIGHTNING.value("max_targets")),
        neutral_chance_to_cast: ScriptValue::of(
            HARPY_STORM_CHAIN_LIGHTNING.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            HARPY_STORM_CHAIN_LIGHTNING.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            HARPY_STORM_CHAIN_LIGHTNING.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(HARPY_STORM_CHAIN_LIGHTNING.value("IsBreakable")),
    };

ability! { MUDGOLEM_CLOAK_AURA = "mudgolem_cloak_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("bonus_magical_armor", [10000, 12000, 14000, 16000]),
    ("bonus_magical_armor_creeps", [20000, 24000, 28000, 32000]),
    ("radius", [1200000]),
}

/// The numbers of `mudgolem_cloak_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct MudgolemCloakAuraValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub bonus_magical_armor: ScriptValue,
    pub bonus_magical_armor_creeps: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const MUDGOLEM_CLOAK_AURA_V: MudgolemCloakAuraValues = MudgolemCloakAuraValues {
    max_level: ScriptValue::of(MUDGOLEM_CLOAK_AURA.value("MaxLevel")),
    ability_cast_animation_slot: ScriptValue::of(
        MUDGOLEM_CLOAK_AURA.value("AbilityCastAnimationSlot"),
    ),
    is_breakable: ScriptValue::of(MUDGOLEM_CLOAK_AURA.value("IsBreakable")),
    bonus_magical_armor: ScriptValue::of(MUDGOLEM_CLOAK_AURA.value("bonus_magical_armor")),
    bonus_magical_armor_creeps: ScriptValue::of(
        MUDGOLEM_CLOAK_AURA.value("bonus_magical_armor_creeps"),
    ),
    radius: ScriptValue::of(MUDGOLEM_CLOAK_AURA.value("radius")),
};

ability! { CENTAUR_KHAN_WAR_STOMP = "centaur_khan_war_stomp", B::NO_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastPoint", [400]),
    ("AbilityCooldown", [12000]),
    ("AbilityDamage", [25000, 50000, 75000, 150000]),
    ("AbilityManaCost", [50000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("radius", [250000]),
    ("non_hero_stun_duration", [3000]),
    ("hero_stun_duration", [1600]),
    ("neutral_chance_to_cast", [100000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [570]),
    ("AbilityCastRange", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `centaur_khan_war_stomp`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct CentaurKhanWarStompValues {
    pub max_level: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_damage: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub radius: ScriptValue,
    pub non_hero_stun_duration: ScriptValue,
    pub hero_stun_duration: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const CENTAUR_KHAN_WAR_STOMP_V: CentaurKhanWarStompValues = CentaurKhanWarStompValues {
    max_level: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("MaxLevel")),
    ability_cast_point: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("AbilityCastPoint")),
    ability_cooldown: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("AbilityCooldown")),
    ability_damage: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("AbilityDamage")),
    ability_mana_cost: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("AbilityManaCost")),
    ability_cast_animation_slot: ScriptValue::of(
        CENTAUR_KHAN_WAR_STOMP.value("AbilityCastAnimationSlot"),
    ),
    radius: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("radius")),
    non_hero_stun_duration: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("non_hero_stun_duration")),
    hero_stun_duration: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("hero_stun_duration")),
    neutral_chance_to_cast: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("neutral_chance_to_cast")),
    neutral_cast_attempt_cooldown: ScriptValue::of(
        CENTAUR_KHAN_WAR_STOMP.value("neutral_cast_attempt_cooldown"),
    ),
    ability_cast_backswing: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("AbilityCastBackswing")),
    ability_cast_range: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("AbilityCastRange")),
    is_breakable: ScriptValue::of(CENTAUR_KHAN_WAR_STOMP.value("IsBreakable")),
};

ability! { GIANT_WOLF_INTIMIDATE = "giant_wolf_intimidate", B::NO_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastPoint", [200]),
    ("AbilityCooldown", [16000]),
    ("AbilityManaCost", [50000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("radius", [300000, 350000, 400000, 500000]),
    ("damage_reduction", [60000]),
    ("duration", [4000]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [800]),
    ("AbilityCastRange", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `giant_wolf_intimidate`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct GiantWolfIntimidateValues {
    pub max_level: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub radius: ScriptValue,
    pub damage_reduction: ScriptValue,
    pub duration: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const GIANT_WOLF_INTIMIDATE_V: GiantWolfIntimidateValues = GiantWolfIntimidateValues {
    max_level: ScriptValue::of(GIANT_WOLF_INTIMIDATE.value("MaxLevel")),
    ability_cast_point: ScriptValue::of(GIANT_WOLF_INTIMIDATE.value("AbilityCastPoint")),
    ability_cooldown: ScriptValue::of(GIANT_WOLF_INTIMIDATE.value("AbilityCooldown")),
    ability_mana_cost: ScriptValue::of(GIANT_WOLF_INTIMIDATE.value("AbilityManaCost")),
    ability_cast_animation_slot: ScriptValue::of(
        GIANT_WOLF_INTIMIDATE.value("AbilityCastAnimationSlot"),
    ),
    radius: ScriptValue::of(GIANT_WOLF_INTIMIDATE.value("radius")),
    damage_reduction: ScriptValue::of(GIANT_WOLF_INTIMIDATE.value("damage_reduction")),
    duration: ScriptValue::of(GIANT_WOLF_INTIMIDATE.value("duration")),
    neutral_chance_to_cast: ScriptValue::of(GIANT_WOLF_INTIMIDATE.value("neutral_chance_to_cast")),
    neutral_cast_attempt_cooldown: ScriptValue::of(
        GIANT_WOLF_INTIMIDATE.value("neutral_cast_attempt_cooldown"),
    ),
    ability_cast_backswing: ScriptValue::of(GIANT_WOLF_INTIMIDATE.value("AbilityCastBackswing")),
    ability_cast_range: ScriptValue::of(GIANT_WOLF_INTIMIDATE.value("AbilityCastRange")),
    is_breakable: ScriptValue::of(GIANT_WOLF_INTIMIDATE.value("IsBreakable")),
};

ability! { ALPHA_WOLF_CRITICAL_STRIKE = "alpha_wolf_critical_strike", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("crit_chance", [20000]),
    ("crit_mult", [200000, 225000, 250000, 300000]),
}

/// The numbers of `alpha_wolf_critical_strike`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct AlphaWolfCriticalStrikeValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub crit_chance: ScriptValue,
    pub crit_mult: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const ALPHA_WOLF_CRITICAL_STRIKE_V: AlphaWolfCriticalStrikeValues =
    AlphaWolfCriticalStrikeValues {
        max_level: ScriptValue::of(ALPHA_WOLF_CRITICAL_STRIKE.value("MaxLevel")),
        ability_cast_animation_slot: ScriptValue::of(
            ALPHA_WOLF_CRITICAL_STRIKE.value("AbilityCastAnimationSlot"),
        ),
        is_breakable: ScriptValue::of(ALPHA_WOLF_CRITICAL_STRIKE.value("IsBreakable")),
        crit_chance: ScriptValue::of(ALPHA_WOLF_CRITICAL_STRIKE.value("crit_chance")),
        crit_mult: ScriptValue::of(ALPHA_WOLF_CRITICAL_STRIKE.value("crit_mult")),
    };

ability! { ALPHA_WOLF_COMMAND_AURA = "alpha_wolf_command_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("bonus_damage_pct", [20000]),
    ("radius", [1200000]),
}

/// The numbers of `alpha_wolf_command_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct AlphaWolfCommandAuraValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub bonus_damage_pct: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const ALPHA_WOLF_COMMAND_AURA_V: AlphaWolfCommandAuraValues =
    AlphaWolfCommandAuraValues {
        max_level: ScriptValue::of(ALPHA_WOLF_COMMAND_AURA.value("MaxLevel")),
        is_breakable: ScriptValue::of(ALPHA_WOLF_COMMAND_AURA.value("IsBreakable")),
        ability_cast_animation_slot: ScriptValue::of(
            ALPHA_WOLF_COMMAND_AURA.value("AbilityCastAnimationSlot"),
        ),
        bonus_damage_pct: ScriptValue::of(ALPHA_WOLF_COMMAND_AURA.value("bonus_damage_pct")),
        radius: ScriptValue::of(ALPHA_WOLF_COMMAND_AURA.value("radius")),
    };

ability! { SATYR_TRICKSTER_PURGE = "satyr_trickster_purge", B::UNIT_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [400000, 450000, 500000, 600000]),
    ("AbilityCastPoint", [200]),
    ("AbilityCooldown", [8000]),
    ("AbilityManaCost", [120000, 115000, 110000, 100000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("purge_rate", [5000]),
    ("duration", [4000]),
    ("base_slow", [80000]),
    ("summon_damage", [400000]),
    ("neutral_chance_to_cast", [40000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [800]),
    ("IsBreakable", [0]),
}

/// The numbers of `satyr_trickster_purge`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct SatyrTricksterPurgeValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub purge_rate: ScriptValue,
    pub duration: ScriptValue,
    pub base_slow: ScriptValue,
    pub summon_damage: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const SATYR_TRICKSTER_PURGE_V: SatyrTricksterPurgeValues = SatyrTricksterPurgeValues {
    max_level: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("MaxLevel")),
    ability_cast_range: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("AbilityCastRange")),
    ability_cast_point: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("AbilityCastPoint")),
    ability_cooldown: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("AbilityCooldown")),
    ability_mana_cost: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("AbilityManaCost")),
    ability_cast_animation_slot: ScriptValue::of(
        SATYR_TRICKSTER_PURGE.value("AbilityCastAnimationSlot"),
    ),
    purge_rate: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("purge_rate")),
    duration: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("duration")),
    base_slow: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("base_slow")),
    summon_damage: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("summon_damage")),
    neutral_chance_to_cast: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("neutral_chance_to_cast")),
    neutral_cast_attempt_cooldown: ScriptValue::of(
        SATYR_TRICKSTER_PURGE.value("neutral_cast_attempt_cooldown"),
    ),
    ability_cast_backswing: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("AbilityCastBackswing")),
    is_breakable: ScriptValue::of(SATYR_TRICKSTER_PURGE.value("IsBreakable")),
};

ability! { SATYR_SOULSTEALER_MANA_BURN = "satyr_soulstealer_mana_burn", B::UNIT_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [600000]),
    ("AbilityCastPoint", [300]),
    ("AbilityCooldown", [18000]),
    ("AbilityManaCost", [50000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("burn_amount", [20000, 25000, 30000, 35000]),
    ("int_multiplier", [1000, 1500, 2000, 2500]),
    ("AbilityCastBackswing", [800]),
    ("IsBreakable", [0]),
}

/// The numbers of `satyr_soulstealer_mana_burn`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct SatyrSoulstealerManaBurnValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub burn_amount: ScriptValue,
    pub int_multiplier: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const SATYR_SOULSTEALER_MANA_BURN_V: SatyrSoulstealerManaBurnValues =
    SatyrSoulstealerManaBurnValues {
        max_level: ScriptValue::of(SATYR_SOULSTEALER_MANA_BURN.value("MaxLevel")),
        ability_cast_range: ScriptValue::of(SATYR_SOULSTEALER_MANA_BURN.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(SATYR_SOULSTEALER_MANA_BURN.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(SATYR_SOULSTEALER_MANA_BURN.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(SATYR_SOULSTEALER_MANA_BURN.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            SATYR_SOULSTEALER_MANA_BURN.value("AbilityCastAnimationSlot"),
        ),
        burn_amount: ScriptValue::of(SATYR_SOULSTEALER_MANA_BURN.value("burn_amount")),
        int_multiplier: ScriptValue::of(SATYR_SOULSTEALER_MANA_BURN.value("int_multiplier")),
        ability_cast_backswing: ScriptValue::of(
            SATYR_SOULSTEALER_MANA_BURN.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(SATYR_SOULSTEALER_MANA_BURN.value("IsBreakable")),
    };

ability! { FOREST_TROLL_HIGH_PRIEST_MANA_AURA = "forest_troll_high_priest_mana_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("IsBreakable", [1000]),
    ("mana_regen", [1750]),
    ("radius", [1200000]),
    ("allow_multiple", [0]),
}

/// The numbers of `forest_troll_high_priest_mana_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct ForestTrollHighPriestManaAuraValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub mana_regen: ScriptValue,
    pub radius: ScriptValue,
    pub allow_multiple: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FOREST_TROLL_HIGH_PRIEST_MANA_AURA_V: ForestTrollHighPriestManaAuraValues =
    ForestTrollHighPriestManaAuraValues {
        max_level: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_MANA_AURA.value("MaxLevel")),
        ability_cast_animation_slot: ScriptValue::of(
            FOREST_TROLL_HIGH_PRIEST_MANA_AURA.value("AbilityCastAnimationSlot"),
        ),
        is_breakable: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_MANA_AURA.value("IsBreakable")),
        mana_regen: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_MANA_AURA.value("mana_regen")),
        radius: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_MANA_AURA.value("radius")),
        allow_multiple: ScriptValue::of(FOREST_TROLL_HIGH_PRIEST_MANA_AURA.value("allow_multiple")),
    };

ability! { SATYR_HELLCALLER_SHOCKWAVE = "satyr_hellcaller_shockwave", B::UNIT_TARGET.and(B::POINT);
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [700000]),
    ("AbilityCastPoint", [500]),
    ("AbilityCooldown", [8000]),
    ("AbilityDamage", [110000, 150000, 190000, 230000]),
    ("AbilityManaCost", [100000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("speed", [900000]),
    ("radius_start", [180000]),
    ("radius_end", [200000]),
    ("distance", [1100000]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [830]),
    ("IsBreakable", [0]),
}

/// The numbers of `satyr_hellcaller_shockwave`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct SatyrHellcallerShockwaveValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_damage: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub speed: ScriptValue,
    pub radius_start: ScriptValue,
    pub radius_end: ScriptValue,
    pub distance: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const SATYR_HELLCALLER_SHOCKWAVE_V: SatyrHellcallerShockwaveValues =
    SatyrHellcallerShockwaveValues {
        max_level: ScriptValue::of(SATYR_HELLCALLER_SHOCKWAVE.value("MaxLevel")),
        ability_cast_range: ScriptValue::of(SATYR_HELLCALLER_SHOCKWAVE.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(SATYR_HELLCALLER_SHOCKWAVE.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(SATYR_HELLCALLER_SHOCKWAVE.value("AbilityCooldown")),
        ability_damage: ScriptValue::of(SATYR_HELLCALLER_SHOCKWAVE.value("AbilityDamage")),
        ability_mana_cost: ScriptValue::of(SATYR_HELLCALLER_SHOCKWAVE.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            SATYR_HELLCALLER_SHOCKWAVE.value("AbilityCastAnimationSlot"),
        ),
        speed: ScriptValue::of(SATYR_HELLCALLER_SHOCKWAVE.value("speed")),
        radius_start: ScriptValue::of(SATYR_HELLCALLER_SHOCKWAVE.value("radius_start")),
        radius_end: ScriptValue::of(SATYR_HELLCALLER_SHOCKWAVE.value("radius_end")),
        distance: ScriptValue::of(SATYR_HELLCALLER_SHOCKWAVE.value("distance")),
        neutral_chance_to_cast: ScriptValue::of(
            SATYR_HELLCALLER_SHOCKWAVE.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            SATYR_HELLCALLER_SHOCKWAVE.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            SATYR_HELLCALLER_SHOCKWAVE.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(SATYR_HELLCALLER_SHOCKWAVE.value("IsBreakable")),
    };

ability! { SATYR_HELLCALLER_UNHOLY_AURA = "satyr_hellcaller_unholy_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("IsBreakable", [1000]),
    ("health_regen", [3000, 5000, 7000, 11000]),
    ("radius", [1200000]),
}

/// The numbers of `satyr_hellcaller_unholy_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct SatyrHellcallerUnholyAuraValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub health_regen: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const SATYR_HELLCALLER_UNHOLY_AURA_V: SatyrHellcallerUnholyAuraValues =
    SatyrHellcallerUnholyAuraValues {
        max_level: ScriptValue::of(SATYR_HELLCALLER_UNHOLY_AURA.value("MaxLevel")),
        ability_cast_animation_slot: ScriptValue::of(
            SATYR_HELLCALLER_UNHOLY_AURA.value("AbilityCastAnimationSlot"),
        ),
        is_breakable: ScriptValue::of(SATYR_HELLCALLER_UNHOLY_AURA.value("IsBreakable")),
        health_regen: ScriptValue::of(SATYR_HELLCALLER_UNHOLY_AURA.value("health_regen")),
        radius: ScriptValue::of(SATYR_HELLCALLER_UNHOLY_AURA.value("radius")),
    };

ability! { OGRE_BRUISER_OGRE_SMASH = "ogre_bruiser_ogre_smash", B::POINT.and(B::CAN_SELF_CAST).and(B::DONT_RESUME_MOVEMENT);
    ("MaxLevel", [1000]),
    ("AbilityCastPoint", [2800]),
    ("AbilityCooldown", [12000]),
    ("AbilityManaCost", [0]),
    ("AbilityCastAnimationSlot", [2000]),
    ("radius", [200000, 210000, 220000, 230000]),
    ("damage", [200000, 250000, 300000, 400000]),
    ("damage_pct", [8000]),
    ("hero_stun_duration", [2400]),
    ("player_cast_point", [1400]),
    ("neutral_chance_to_cast", [25000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("reach", [200000]),
    ("AbilityCastBackswing", [850]),
    ("AbilityCastRange", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `ogre_bruiser_ogre_smash`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct OgreBruiserOgreSmashValues {
    pub max_level: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub radius: ScriptValue,
    pub damage: ScriptValue,
    pub damage_pct: ScriptValue,
    pub hero_stun_duration: ScriptValue,
    pub player_cast_point: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub reach: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const OGRE_BRUISER_OGRE_SMASH_V: OgreBruiserOgreSmashValues =
    OgreBruiserOgreSmashValues {
        max_level: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("MaxLevel")),
        ability_cast_point: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            OGRE_BRUISER_OGRE_SMASH.value("AbilityCastAnimationSlot"),
        ),
        radius: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("radius")),
        damage: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("damage")),
        damage_pct: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("damage_pct")),
        hero_stun_duration: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("hero_stun_duration")),
        player_cast_point: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("player_cast_point")),
        neutral_chance_to_cast: ScriptValue::of(
            OGRE_BRUISER_OGRE_SMASH.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            OGRE_BRUISER_OGRE_SMASH.value("neutral_cast_attempt_cooldown"),
        ),
        reach: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("reach")),
        ability_cast_backswing: ScriptValue::of(
            OGRE_BRUISER_OGRE_SMASH.value("AbilityCastBackswing"),
        ),
        ability_cast_range: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("AbilityCastRange")),
        is_breakable: ScriptValue::of(OGRE_BRUISER_OGRE_SMASH.value("IsBreakable")),
    };

ability! { OGRE_MAGI_FROST_ARMOR = "ogre_magi_frost_armor", B::UNIT_TARGET.and(B::DONT_RESUME_ATTACK);
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [800000]),
    ("AbilityCastPoint", [560]),
    ("AbilityCooldown", [5000]),
    ("AbilityManaCost", [40000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("armor_bonus", [4000, 5000, 6000, 8000]),
    ("duration", [45000]),
    ("movespeed_slow", [-22000, -24000, -26000, -30000]),
    ("attackspeed_slow", [-22000, -24000, -26000, -30000]),
    ("slow_duration", [5000]),
    ("AbilityCastBackswing", [500]),
    ("IsBreakable", [0]),
}

/// The numbers of `ogre_magi_frost_armor`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct OgreMagiFrostArmorValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub armor_bonus: ScriptValue,
    pub duration: ScriptValue,
    pub movespeed_slow: ScriptValue,
    pub attackspeed_slow: ScriptValue,
    pub slow_duration: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const OGRE_MAGI_FROST_ARMOR_V: OgreMagiFrostArmorValues = OgreMagiFrostArmorValues {
    max_level: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("MaxLevel")),
    ability_cast_range: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("AbilityCastRange")),
    ability_cast_point: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("AbilityCastPoint")),
    ability_cooldown: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("AbilityCooldown")),
    ability_mana_cost: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("AbilityManaCost")),
    ability_cast_animation_slot: ScriptValue::of(
        OGRE_MAGI_FROST_ARMOR.value("AbilityCastAnimationSlot"),
    ),
    armor_bonus: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("armor_bonus")),
    duration: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("duration")),
    movespeed_slow: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("movespeed_slow")),
    attackspeed_slow: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("attackspeed_slow")),
    slow_duration: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("slow_duration")),
    ability_cast_backswing: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("AbilityCastBackswing")),
    is_breakable: ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("IsBreakable")),
};

ability! { MUD_GOLEM_HURL_BIG_BOULDER = "mud_golem_hurl_big_boulder", B::POINT.and(B::AOE);
    ("AbilityCooldown", [15000]),
    ("AbilityCastRange", [800000]),
    ("AbilityCastPoint", [1000]),
    ("AbilityManaCost", [0]),
    ("AbilityCastAnimationSlot", [2000]),
    ("base_damage", [75000, 85000, 95000, 105000]),
    ("impact_radius", [175000]),
    ("stun_duration", [2000]),
    ("min_travel_time", [800]),
    ("max_travel_time", [1200]),
    ("duration", [1000]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `mud_golem_hurl_big_boulder`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct MudGolemHurlBigBoulderValues {
    pub ability_cooldown: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub base_damage: ScriptValue,
    pub impact_radius: ScriptValue,
    pub stun_duration: ScriptValue,
    pub min_travel_time: ScriptValue,
    pub max_travel_time: ScriptValue,
    pub duration: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const MUD_GOLEM_HURL_BIG_BOULDER_V: MudGolemHurlBigBoulderValues =
    MudGolemHurlBigBoulderValues {
        ability_cooldown: ScriptValue::of(MUD_GOLEM_HURL_BIG_BOULDER.value("AbilityCooldown")),
        ability_cast_range: ScriptValue::of(MUD_GOLEM_HURL_BIG_BOULDER.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(MUD_GOLEM_HURL_BIG_BOULDER.value("AbilityCastPoint")),
        ability_mana_cost: ScriptValue::of(MUD_GOLEM_HURL_BIG_BOULDER.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            MUD_GOLEM_HURL_BIG_BOULDER.value("AbilityCastAnimationSlot"),
        ),
        base_damage: ScriptValue::of(MUD_GOLEM_HURL_BIG_BOULDER.value("base_damage")),
        impact_radius: ScriptValue::of(MUD_GOLEM_HURL_BIG_BOULDER.value("impact_radius")),
        stun_duration: ScriptValue::of(MUD_GOLEM_HURL_BIG_BOULDER.value("stun_duration")),
        min_travel_time: ScriptValue::of(MUD_GOLEM_HURL_BIG_BOULDER.value("min_travel_time")),
        max_travel_time: ScriptValue::of(MUD_GOLEM_HURL_BIG_BOULDER.value("max_travel_time")),
        duration: ScriptValue::of(MUD_GOLEM_HURL_BIG_BOULDER.value("duration")),
        neutral_chance_to_cast: ScriptValue::of(
            MUD_GOLEM_HURL_BIG_BOULDER.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            MUD_GOLEM_HURL_BIG_BOULDER.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            MUD_GOLEM_HURL_BIG_BOULDER.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(MUD_GOLEM_HURL_BIG_BOULDER.value("IsBreakable")),
    };

ability! { MUD_GOLEM_ROCK_DESTROY = "mud_golem_rock_destroy", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("radius", [250000]),
    ("duration", [2000]),
    ("movespeed", [-25000]),
    ("shard_health", [250000, 280000, 310000, 370000]),
    ("shard_damage", [12000, 16000, 20000, 28000]),
    ("shard_duration", [60000]),
    ("shard_amount", [2000, 2000, 3000, 3000]),
}

/// The numbers of `mud_golem_rock_destroy`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct MudGolemRockDestroyValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub radius: ScriptValue,
    pub duration: ScriptValue,
    pub movespeed: ScriptValue,
    pub shard_health: ScriptValue,
    pub shard_damage: ScriptValue,
    pub shard_duration: ScriptValue,
    pub shard_amount: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const MUD_GOLEM_ROCK_DESTROY_V: MudGolemRockDestroyValues = MudGolemRockDestroyValues {
    max_level: ScriptValue::of(MUD_GOLEM_ROCK_DESTROY.value("MaxLevel")),
    is_breakable: ScriptValue::of(MUD_GOLEM_ROCK_DESTROY.value("IsBreakable")),
    ability_cast_animation_slot: ScriptValue::of(
        MUD_GOLEM_ROCK_DESTROY.value("AbilityCastAnimationSlot"),
    ),
    radius: ScriptValue::of(MUD_GOLEM_ROCK_DESTROY.value("radius")),
    duration: ScriptValue::of(MUD_GOLEM_ROCK_DESTROY.value("duration")),
    movespeed: ScriptValue::of(MUD_GOLEM_ROCK_DESTROY.value("movespeed")),
    shard_health: ScriptValue::of(MUD_GOLEM_ROCK_DESTROY.value("shard_health")),
    shard_damage: ScriptValue::of(MUD_GOLEM_ROCK_DESTROY.value("shard_damage")),
    shard_duration: ScriptValue::of(MUD_GOLEM_ROCK_DESTROY.value("shard_duration")),
    shard_amount: ScriptValue::of(MUD_GOLEM_ROCK_DESTROY.value("shard_amount")),
};

ability! { MUD_GOLEM_HURL_BOULDER = "mud_golem_hurl_boulder", B::UNIT_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [800000]),
    ("AbilityCooldown", [30000]),
    ("AbilityCastPoint", [300]),
    ("AbilityManaCost", [0]),
    ("AbilityCastAnimationSlot", [1000]),
    ("damage", [75000]),
    ("damage_creeps", [150000]),
    ("duration", [500]),
    ("speed", [800000]),
    ("AbilityCastBackswing", [600]),
    ("IsBreakable", [0]),
}

/// The numbers of `mud_golem_hurl_boulder`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct MudGolemHurlBoulderValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub damage: ScriptValue,
    pub damage_creeps: ScriptValue,
    pub duration: ScriptValue,
    pub speed: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const MUD_GOLEM_HURL_BOULDER_V: MudGolemHurlBoulderValues = MudGolemHurlBoulderValues {
    max_level: ScriptValue::of(MUD_GOLEM_HURL_BOULDER.value("MaxLevel")),
    ability_cast_range: ScriptValue::of(MUD_GOLEM_HURL_BOULDER.value("AbilityCastRange")),
    ability_cooldown: ScriptValue::of(MUD_GOLEM_HURL_BOULDER.value("AbilityCooldown")),
    ability_cast_point: ScriptValue::of(MUD_GOLEM_HURL_BOULDER.value("AbilityCastPoint")),
    ability_mana_cost: ScriptValue::of(MUD_GOLEM_HURL_BOULDER.value("AbilityManaCost")),
    ability_cast_animation_slot: ScriptValue::of(
        MUD_GOLEM_HURL_BOULDER.value("AbilityCastAnimationSlot"),
    ),
    damage: ScriptValue::of(MUD_GOLEM_HURL_BOULDER.value("damage")),
    damage_creeps: ScriptValue::of(MUD_GOLEM_HURL_BOULDER.value("damage_creeps")),
    duration: ScriptValue::of(MUD_GOLEM_HURL_BOULDER.value("duration")),
    speed: ScriptValue::of(MUD_GOLEM_HURL_BOULDER.value("speed")),
    ability_cast_backswing: ScriptValue::of(MUD_GOLEM_HURL_BOULDER.value("AbilityCastBackswing")),
    is_breakable: ScriptValue::of(MUD_GOLEM_HURL_BOULDER.value("IsBreakable")),
};

ability! { CENTAUR_KHAN_ENDURANCE_AURA = "centaur_khan_endurance_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("IsBreakable", [1000]),
    ("bonus_attack_speed", [15000, 18000, 21000, 27000]),
    ("radius", [1200000]),
}

/// The numbers of `centaur_khan_endurance_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct CentaurKhanEnduranceAuraValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub bonus_attack_speed: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const CENTAUR_KHAN_ENDURANCE_AURA_V: CentaurKhanEnduranceAuraValues =
    CentaurKhanEnduranceAuraValues {
        max_level: ScriptValue::of(CENTAUR_KHAN_ENDURANCE_AURA.value("MaxLevel")),
        ability_cast_animation_slot: ScriptValue::of(
            CENTAUR_KHAN_ENDURANCE_AURA.value("AbilityCastAnimationSlot"),
        ),
        is_breakable: ScriptValue::of(CENTAUR_KHAN_ENDURANCE_AURA.value("IsBreakable")),
        bonus_attack_speed: ScriptValue::of(
            CENTAUR_KHAN_ENDURANCE_AURA.value("bonus_attack_speed"),
        ),
        radius: ScriptValue::of(CENTAUR_KHAN_ENDURANCE_AURA.value("radius")),
    };

ability! { FURBOLG_ENRAGE_ATTACK_SPEED = "furbolg_enrage_attack_speed", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("bonus_aspd", [120000]),
    ("duration", [5000]),
    ("radius", [700000]),
}

/// The numbers of `furbolg_enrage_attack_speed`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct FurbolgEnrageAttackSpeedValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub bonus_aspd: ScriptValue,
    pub duration: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FURBOLG_ENRAGE_ATTACK_SPEED_V: FurbolgEnrageAttackSpeedValues =
    FurbolgEnrageAttackSpeedValues {
        max_level: ScriptValue::of(FURBOLG_ENRAGE_ATTACK_SPEED.value("MaxLevel")),
        is_breakable: ScriptValue::of(FURBOLG_ENRAGE_ATTACK_SPEED.value("IsBreakable")),
        bonus_aspd: ScriptValue::of(FURBOLG_ENRAGE_ATTACK_SPEED.value("bonus_aspd")),
        duration: ScriptValue::of(FURBOLG_ENRAGE_ATTACK_SPEED.value("duration")),
        radius: ScriptValue::of(FURBOLG_ENRAGE_ATTACK_SPEED.value("radius")),
    };

ability! { POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP = "polar_furbolg_ursa_warrior_thunder_clap", B::NO_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastPoint", [400]),
    ("AbilityCooldown", [12000, 11000, 10000, 9000]),
    ("AbilityDamage", [150000, 200000, 250000, 350000]),
    ("AbilityManaCost", [50000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("radius", [300000]),
    ("movespeed_slow", [-25000]),
    ("attackspeed_slow", [-25000]),
    ("duration", [3000]),
    ("neutral_chance_to_cast", [100000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [600]),
    ("AbilityCastRange", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `polar_furbolg_ursa_warrior_thunder_clap`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct PolarFurbolgUrsaWarriorThunderClapValues {
    pub max_level: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_damage: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub radius: ScriptValue,
    pub movespeed_slow: ScriptValue,
    pub attackspeed_slow: ScriptValue,
    pub duration: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP_V:
    PolarFurbolgUrsaWarriorThunderClapValues = PolarFurbolgUrsaWarriorThunderClapValues {
    max_level: ScriptValue::of(POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("MaxLevel")),
    ability_cast_point: ScriptValue::of(
        POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("AbilityCastPoint"),
    ),
    ability_cooldown: ScriptValue::of(
        POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("AbilityCooldown"),
    ),
    ability_damage: ScriptValue::of(POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("AbilityDamage")),
    ability_mana_cost: ScriptValue::of(
        POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("AbilityManaCost"),
    ),
    ability_cast_animation_slot: ScriptValue::of(
        POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("AbilityCastAnimationSlot"),
    ),
    radius: ScriptValue::of(POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("radius")),
    movespeed_slow: ScriptValue::of(
        POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("movespeed_slow"),
    ),
    attackspeed_slow: ScriptValue::of(
        POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("attackspeed_slow"),
    ),
    duration: ScriptValue::of(POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("duration")),
    neutral_chance_to_cast: ScriptValue::of(
        POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("neutral_chance_to_cast"),
    ),
    neutral_cast_attempt_cooldown: ScriptValue::of(
        POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("neutral_cast_attempt_cooldown"),
    ),
    ability_cast_backswing: ScriptValue::of(
        POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("AbilityCastBackswing"),
    ),
    ability_cast_range: ScriptValue::of(
        POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("AbilityCastRange"),
    ),
    is_breakable: ScriptValue::of(POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.value("IsBreakable")),
};

ability! { FURBOLG_ENRAGE_DAMAGE = "furbolg_enrage_damage", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("bonus_dmg_pct", [60000]),
    ("duration", [5000]),
    ("radius", [700000]),
}

/// The numbers of `furbolg_enrage_damage`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct FurbolgEnrageDamageValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub bonus_dmg_pct: ScriptValue,
    pub duration: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FURBOLG_ENRAGE_DAMAGE_V: FurbolgEnrageDamageValues = FurbolgEnrageDamageValues {
    max_level: ScriptValue::of(FURBOLG_ENRAGE_DAMAGE.value("MaxLevel")),
    is_breakable: ScriptValue::of(FURBOLG_ENRAGE_DAMAGE.value("IsBreakable")),
    bonus_dmg_pct: ScriptValue::of(FURBOLG_ENRAGE_DAMAGE.value("bonus_dmg_pct")),
    duration: ScriptValue::of(FURBOLG_ENRAGE_DAMAGE.value("duration")),
    radius: ScriptValue::of(FURBOLG_ENRAGE_DAMAGE.value("radius")),
};

ability! { ENRAGED_WILDKIN_TORNADO = "enraged_wildkin_tornado", B::POINT.and(B::CHANNELLED).and(B::UNIT_TARGET);
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [500000]),
    ("AbilityCastPoint", [400]),
    ("AbilityCooldown", [40000, 36000, 32000, 26000]),
    ("AbilityChannelTime", [10000]),
    ("AbilityManaCost", [100000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("duration", [15000]),
    ("linger_duration", [5000]),
    ("tornado_base_movespeed", [125000, 140000, 155000, 185000]),
    ("neutral_chance_to_cast", [33000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `enraged_wildkin_tornado`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct EnragedWildkinTornadoValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_channel_time: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub duration: ScriptValue,
    pub linger_duration: ScriptValue,
    pub tornado_base_movespeed: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const ENRAGED_WILDKIN_TORNADO_V: EnragedWildkinTornadoValues =
    EnragedWildkinTornadoValues {
        max_level: ScriptValue::of(ENRAGED_WILDKIN_TORNADO.value("MaxLevel")),
        ability_cast_range: ScriptValue::of(ENRAGED_WILDKIN_TORNADO.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(ENRAGED_WILDKIN_TORNADO.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(ENRAGED_WILDKIN_TORNADO.value("AbilityCooldown")),
        ability_channel_time: ScriptValue::of(ENRAGED_WILDKIN_TORNADO.value("AbilityChannelTime")),
        ability_mana_cost: ScriptValue::of(ENRAGED_WILDKIN_TORNADO.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            ENRAGED_WILDKIN_TORNADO.value("AbilityCastAnimationSlot"),
        ),
        duration: ScriptValue::of(ENRAGED_WILDKIN_TORNADO.value("duration")),
        linger_duration: ScriptValue::of(ENRAGED_WILDKIN_TORNADO.value("linger_duration")),
        tornado_base_movespeed: ScriptValue::of(
            ENRAGED_WILDKIN_TORNADO.value("tornado_base_movespeed"),
        ),
        neutral_chance_to_cast: ScriptValue::of(
            ENRAGED_WILDKIN_TORNADO.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            ENRAGED_WILDKIN_TORNADO.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            ENRAGED_WILDKIN_TORNADO.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(ENRAGED_WILDKIN_TORNADO.value("IsBreakable")),
    };

ability! { ENRAGED_WILDKIN_HURRICANE = "enraged_wildkin_hurricane", B::UNIT_TARGET.and(B::VECTOR_TARGETING).and(B::DONT_RESUME_MOVEMENT).and(B::ROOT_DISABLES);
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [400000, 500000, 600000, 750000]),
    ("AbilityCastPoint", [0]),
    ("AbilityCooldown", [30000, 28000, 26000, 22000]),
    ("AbilityManaCost", [100000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("distance", [400000]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("speed", [800000]),
    ("AbilityCastBackswing", [800]),
    ("IsBreakable", [0]),
}

/// The numbers of `enraged_wildkin_hurricane`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct EnragedWildkinHurricaneValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub distance: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub speed: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const ENRAGED_WILDKIN_HURRICANE_V: EnragedWildkinHurricaneValues =
    EnragedWildkinHurricaneValues {
        max_level: ScriptValue::of(ENRAGED_WILDKIN_HURRICANE.value("MaxLevel")),
        ability_cast_range: ScriptValue::of(ENRAGED_WILDKIN_HURRICANE.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(ENRAGED_WILDKIN_HURRICANE.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(ENRAGED_WILDKIN_HURRICANE.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(ENRAGED_WILDKIN_HURRICANE.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            ENRAGED_WILDKIN_HURRICANE.value("AbilityCastAnimationSlot"),
        ),
        distance: ScriptValue::of(ENRAGED_WILDKIN_HURRICANE.value("distance")),
        neutral_chance_to_cast: ScriptValue::of(
            ENRAGED_WILDKIN_HURRICANE.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            ENRAGED_WILDKIN_HURRICANE.value("neutral_cast_attempt_cooldown"),
        ),
        speed: ScriptValue::of(ENRAGED_WILDKIN_HURRICANE.value("speed")),
        ability_cast_backswing: ScriptValue::of(
            ENRAGED_WILDKIN_HURRICANE.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(ENRAGED_WILDKIN_HURRICANE.value("IsBreakable")),
    };

ability! { ENRAGED_WILDKIN_TOUGHNESS_AURA = "enraged_wildkin_toughness_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("IsBreakable", [1000]),
    ("bonus_armor", [3000]),
    ("radius", [1200000]),
}

/// The numbers of `enraged_wildkin_toughness_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct EnragedWildkinToughnessAuraValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub bonus_armor: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const ENRAGED_WILDKIN_TOUGHNESS_AURA_V: EnragedWildkinToughnessAuraValues =
    EnragedWildkinToughnessAuraValues {
        max_level: ScriptValue::of(ENRAGED_WILDKIN_TOUGHNESS_AURA.value("MaxLevel")),
        ability_cast_animation_slot: ScriptValue::of(
            ENRAGED_WILDKIN_TOUGHNESS_AURA.value("AbilityCastAnimationSlot"),
        ),
        is_breakable: ScriptValue::of(ENRAGED_WILDKIN_TOUGHNESS_AURA.value("IsBreakable")),
        bonus_armor: ScriptValue::of(ENRAGED_WILDKIN_TOUGHNESS_AURA.value("bonus_armor")),
        radius: ScriptValue::of(ENRAGED_WILDKIN_TOUGHNESS_AURA.value("radius")),
    };

ability! { DARK_TROLL_WARLORD_ENSNARE = "dark_troll_warlord_ensnare", B::UNIT_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [550000, 625000, 700000, 825000]),
    ("AbilityCastPoint", [300]),
    ("AbilityCooldown", [15000]),
    ("AbilityManaCost", [75000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("duration", [1750]),
    ("net_speed", [1500000]),
    ("neutral_chance_to_cast", [50000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [360]),
    ("IsBreakable", [0]),
}

/// The numbers of `dark_troll_warlord_ensnare`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct DarkTrollWarlordEnsnareValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub duration: ScriptValue,
    pub net_speed: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const DARK_TROLL_WARLORD_ENSNARE_V: DarkTrollWarlordEnsnareValues =
    DarkTrollWarlordEnsnareValues {
        max_level: ScriptValue::of(DARK_TROLL_WARLORD_ENSNARE.value("MaxLevel")),
        ability_cast_range: ScriptValue::of(DARK_TROLL_WARLORD_ENSNARE.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(DARK_TROLL_WARLORD_ENSNARE.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(DARK_TROLL_WARLORD_ENSNARE.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(DARK_TROLL_WARLORD_ENSNARE.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            DARK_TROLL_WARLORD_ENSNARE.value("AbilityCastAnimationSlot"),
        ),
        duration: ScriptValue::of(DARK_TROLL_WARLORD_ENSNARE.value("duration")),
        net_speed: ScriptValue::of(DARK_TROLL_WARLORD_ENSNARE.value("net_speed")),
        neutral_chance_to_cast: ScriptValue::of(
            DARK_TROLL_WARLORD_ENSNARE.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            DARK_TROLL_WARLORD_ENSNARE.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            DARK_TROLL_WARLORD_ENSNARE.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(DARK_TROLL_WARLORD_ENSNARE.value("IsBreakable")),
    };

ability! { DARK_TROLL_WARLORD_RAISE_DEAD = "dark_troll_warlord_raise_dead", B::NO_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastPoint", [300]),
    ("AbilityCooldown", [20000]),
    ("AbilityManaCost", [50000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("duration", [35000]),
    ("skeletons_created", [3000]),
    ("skeletons_health", [250000, 275000, 300000, 375000]),
    ("skeletons_damage", [12000, 15000, 18000, 21000]),
    ("neutral_chance_to_cast", [100000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [1200]),
    ("AbilityCastRange", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `dark_troll_warlord_raise_dead`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct DarkTrollWarlordRaiseDeadValues {
    pub max_level: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub duration: ScriptValue,
    pub skeletons_created: ScriptValue,
    pub skeletons_health: ScriptValue,
    pub skeletons_damage: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const DARK_TROLL_WARLORD_RAISE_DEAD_V: DarkTrollWarlordRaiseDeadValues =
    DarkTrollWarlordRaiseDeadValues {
        max_level: ScriptValue::of(DARK_TROLL_WARLORD_RAISE_DEAD.value("MaxLevel")),
        ability_cast_point: ScriptValue::of(
            DARK_TROLL_WARLORD_RAISE_DEAD.value("AbilityCastPoint"),
        ),
        ability_cooldown: ScriptValue::of(DARK_TROLL_WARLORD_RAISE_DEAD.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(DARK_TROLL_WARLORD_RAISE_DEAD.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            DARK_TROLL_WARLORD_RAISE_DEAD.value("AbilityCastAnimationSlot"),
        ),
        duration: ScriptValue::of(DARK_TROLL_WARLORD_RAISE_DEAD.value("duration")),
        skeletons_created: ScriptValue::of(
            DARK_TROLL_WARLORD_RAISE_DEAD.value("skeletons_created"),
        ),
        skeletons_health: ScriptValue::of(DARK_TROLL_WARLORD_RAISE_DEAD.value("skeletons_health")),
        skeletons_damage: ScriptValue::of(DARK_TROLL_WARLORD_RAISE_DEAD.value("skeletons_damage")),
        neutral_chance_to_cast: ScriptValue::of(
            DARK_TROLL_WARLORD_RAISE_DEAD.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            DARK_TROLL_WARLORD_RAISE_DEAD.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            DARK_TROLL_WARLORD_RAISE_DEAD.value("AbilityCastBackswing"),
        ),
        ability_cast_range: ScriptValue::of(
            DARK_TROLL_WARLORD_RAISE_DEAD.value("AbilityCastRange"),
        ),
        is_breakable: ScriptValue::of(DARK_TROLL_WARLORD_RAISE_DEAD.value("IsBreakable")),
    };

ability! { BOTA_ODOBENUS_SNOWBALL_SHOT = "bota_odobenus_snowball_shot", B::UNIT_TARGET.and(B::IGNORE_BACKSWING);
    ("AbilityCooldown", [15000]),
    ("AbilityCastRange", [575000]),
    ("AbilityCastPoint", [200]),
    ("AbilityManaCost", [100000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("damage", [70000, 80000, 90000, 100000]),
    ("bounces", [4000, 6000, 8000, 12000]),
    ("bounce_range", [500000]),
    ("duration", [1000]),
    ("slow", [100000]),
    ("bounce_delay", [300]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `bota_odobenus_snowball_shot`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct BotaOdobenusSnowballShotValues {
    pub ability_cooldown: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub damage: ScriptValue,
    pub bounces: ScriptValue,
    pub bounce_range: ScriptValue,
    pub duration: ScriptValue,
    pub slow: ScriptValue,
    pub bounce_delay: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const BOTA_ODOBENUS_SNOWBALL_SHOT_V: BotaOdobenusSnowballShotValues =
    BotaOdobenusSnowballShotValues {
        ability_cooldown: ScriptValue::of(BOTA_ODOBENUS_SNOWBALL_SHOT.value("AbilityCooldown")),
        ability_cast_range: ScriptValue::of(BOTA_ODOBENUS_SNOWBALL_SHOT.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(BOTA_ODOBENUS_SNOWBALL_SHOT.value("AbilityCastPoint")),
        ability_mana_cost: ScriptValue::of(BOTA_ODOBENUS_SNOWBALL_SHOT.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            BOTA_ODOBENUS_SNOWBALL_SHOT.value("AbilityCastAnimationSlot"),
        ),
        damage: ScriptValue::of(BOTA_ODOBENUS_SNOWBALL_SHOT.value("damage")),
        bounces: ScriptValue::of(BOTA_ODOBENUS_SNOWBALL_SHOT.value("bounces")),
        bounce_range: ScriptValue::of(BOTA_ODOBENUS_SNOWBALL_SHOT.value("bounce_range")),
        duration: ScriptValue::of(BOTA_ODOBENUS_SNOWBALL_SHOT.value("duration")),
        slow: ScriptValue::of(BOTA_ODOBENUS_SNOWBALL_SHOT.value("slow")),
        bounce_delay: ScriptValue::of(BOTA_ODOBENUS_SNOWBALL_SHOT.value("bounce_delay")),
        neutral_chance_to_cast: ScriptValue::of(
            BOTA_ODOBENUS_SNOWBALL_SHOT.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            BOTA_ODOBENUS_SNOWBALL_SHOT.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            BOTA_ODOBENUS_SNOWBALL_SHOT.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(BOTA_ODOBENUS_SNOWBALL_SHOT.value("IsBreakable")),
    };

ability! { BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA = "black_drake_magic_amplification_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("spell_amp", [5000, 6000, 7000, 9000]),
    ("radius", [1200000]),
}

/// The numbers of `black_drake_magic_amplification_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct BlackDrakeMagicAmplificationAuraValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub spell_amp: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA_V: BlackDrakeMagicAmplificationAuraValues =
    BlackDrakeMagicAmplificationAuraValues {
        max_level: ScriptValue::of(BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA.value("MaxLevel")),
        is_breakable: ScriptValue::of(BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA.value("IsBreakable")),
        ability_cast_animation_slot: ScriptValue::of(
            BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA.value("AbilityCastAnimationSlot"),
        ),
        spell_amp: ScriptValue::of(BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA.value("spell_amp")),
        radius: ScriptValue::of(BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA.value("radius")),
    };

ability! { BOTA_BLACK_DRAGON_SEARING_SWOOP = "bota_black_dragon_searing_swoop", B::POINT.and(B::AOE);
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [1000000]),
    ("AbilityCastPoint", [600]),
    ("AbilityCooldown", [15000]),
    ("AbilityManaCost", [200000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("radius", [150000]),
    ("damage", [65000, 75000, 85000, 85000]),
    ("duration", [5000, 6000, 7000, 9000]),
    ("burn_interval", [500]),
    ("dive_length", [800000]),
    ("dive_width", [400000]),
    ("dive_duration", [1900]),
    ("fireball_spacing", [225000]),
    ("fireball_forward_offset", [150000]),
    ("player_cast_point", [300]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [1100]),
    ("IsBreakable", [0]),
}

/// The numbers of `bota_black_dragon_searing_swoop`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct BotaBlackDragonSearingSwoopValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub radius: ScriptValue,
    pub damage: ScriptValue,
    pub duration: ScriptValue,
    pub burn_interval: ScriptValue,
    pub dive_length: ScriptValue,
    pub dive_width: ScriptValue,
    pub dive_duration: ScriptValue,
    pub fireball_spacing: ScriptValue,
    pub fireball_forward_offset: ScriptValue,
    pub player_cast_point: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const BOTA_BLACK_DRAGON_SEARING_SWOOP_V: BotaBlackDragonSearingSwoopValues =
    BotaBlackDragonSearingSwoopValues {
        max_level: ScriptValue::of(BOTA_BLACK_DRAGON_SEARING_SWOOP.value("MaxLevel")),
        ability_cast_range: ScriptValue::of(
            BOTA_BLACK_DRAGON_SEARING_SWOOP.value("AbilityCastRange"),
        ),
        ability_cast_point: ScriptValue::of(
            BOTA_BLACK_DRAGON_SEARING_SWOOP.value("AbilityCastPoint"),
        ),
        ability_cooldown: ScriptValue::of(BOTA_BLACK_DRAGON_SEARING_SWOOP.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(
            BOTA_BLACK_DRAGON_SEARING_SWOOP.value("AbilityManaCost"),
        ),
        ability_cast_animation_slot: ScriptValue::of(
            BOTA_BLACK_DRAGON_SEARING_SWOOP.value("AbilityCastAnimationSlot"),
        ),
        radius: ScriptValue::of(BOTA_BLACK_DRAGON_SEARING_SWOOP.value("radius")),
        damage: ScriptValue::of(BOTA_BLACK_DRAGON_SEARING_SWOOP.value("damage")),
        duration: ScriptValue::of(BOTA_BLACK_DRAGON_SEARING_SWOOP.value("duration")),
        burn_interval: ScriptValue::of(BOTA_BLACK_DRAGON_SEARING_SWOOP.value("burn_interval")),
        dive_length: ScriptValue::of(BOTA_BLACK_DRAGON_SEARING_SWOOP.value("dive_length")),
        dive_width: ScriptValue::of(BOTA_BLACK_DRAGON_SEARING_SWOOP.value("dive_width")),
        dive_duration: ScriptValue::of(BOTA_BLACK_DRAGON_SEARING_SWOOP.value("dive_duration")),
        fireball_spacing: ScriptValue::of(
            BOTA_BLACK_DRAGON_SEARING_SWOOP.value("fireball_spacing"),
        ),
        fireball_forward_offset: ScriptValue::of(
            BOTA_BLACK_DRAGON_SEARING_SWOOP.value("fireball_forward_offset"),
        ),
        player_cast_point: ScriptValue::of(
            BOTA_BLACK_DRAGON_SEARING_SWOOP.value("player_cast_point"),
        ),
        neutral_chance_to_cast: ScriptValue::of(
            BOTA_BLACK_DRAGON_SEARING_SWOOP.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            BOTA_BLACK_DRAGON_SEARING_SWOOP.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            BOTA_BLACK_DRAGON_SEARING_SWOOP.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(BOTA_BLACK_DRAGON_SEARING_SWOOP.value("IsBreakable")),
    };

ability! { BLACK_DRAGON_SPLASH_ATTACK = "black_dragon_splash_attack", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("range", [250000]),
    ("damage_percent", [100000]),
}

/// The numbers of `black_dragon_splash_attack`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct BlackDragonSplashAttackValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub range: ScriptValue,
    pub damage_percent: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const BLACK_DRAGON_SPLASH_ATTACK_V: BlackDragonSplashAttackValues =
    BlackDragonSplashAttackValues {
        max_level: ScriptValue::of(BLACK_DRAGON_SPLASH_ATTACK.value("MaxLevel")),
        is_breakable: ScriptValue::of(BLACK_DRAGON_SPLASH_ATTACK.value("IsBreakable")),
        ability_cast_animation_slot: ScriptValue::of(
            BLACK_DRAGON_SPLASH_ATTACK.value("AbilityCastAnimationSlot"),
        ),
        range: ScriptValue::of(BLACK_DRAGON_SPLASH_ATTACK.value("range")),
        damage_percent: ScriptValue::of(BLACK_DRAGON_SPLASH_ATTACK.value("damage_percent")),
    };

ability! { BLACK_DRAGON_DRAGONHIDE_AURA = "black_dragon_dragonhide_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [3000]),
    ("IsBreakable", [1000]),
    ("bonus_armor", [3000]),
    ("radius", [1200000]),
}

/// The numbers of `black_dragon_dragonhide_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct BlackDragonDragonhideAuraValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub bonus_armor: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const BLACK_DRAGON_DRAGONHIDE_AURA_V: BlackDragonDragonhideAuraValues =
    BlackDragonDragonhideAuraValues {
        max_level: ScriptValue::of(BLACK_DRAGON_DRAGONHIDE_AURA.value("MaxLevel")),
        ability_cast_animation_slot: ScriptValue::of(
            BLACK_DRAGON_DRAGONHIDE_AURA.value("AbilityCastAnimationSlot"),
        ),
        is_breakable: ScriptValue::of(BLACK_DRAGON_DRAGONHIDE_AURA.value("IsBreakable")),
        bonus_armor: ScriptValue::of(BLACK_DRAGON_DRAGONHIDE_AURA.value("bonus_armor")),
        radius: ScriptValue::of(BLACK_DRAGON_DRAGONHIDE_AURA.value("radius")),
    };

ability! { ANCIENT_ROCK_GOLEM_WEAKENING_AURA = "ancient_rock_golem_weakening_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("armor_reduction", [3000, 4000, 5000, 6000]),
    ("radius", [1200000]),
}

/// The numbers of `ancient_rock_golem_weakening_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct AncientRockGolemWeakeningAuraValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub armor_reduction: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const ANCIENT_ROCK_GOLEM_WEAKENING_AURA_V: AncientRockGolemWeakeningAuraValues =
    AncientRockGolemWeakeningAuraValues {
        max_level: ScriptValue::of(ANCIENT_ROCK_GOLEM_WEAKENING_AURA.value("MaxLevel")),
        is_breakable: ScriptValue::of(ANCIENT_ROCK_GOLEM_WEAKENING_AURA.value("IsBreakable")),
        ability_cast_animation_slot: ScriptValue::of(
            ANCIENT_ROCK_GOLEM_WEAKENING_AURA.value("AbilityCastAnimationSlot"),
        ),
        armor_reduction: ScriptValue::of(
            ANCIENT_ROCK_GOLEM_WEAKENING_AURA.value("armor_reduction"),
        ),
        radius: ScriptValue::of(ANCIENT_ROCK_GOLEM_WEAKENING_AURA.value("radius")),
    };

ability! { GRANITE_GOLEM_HP_AURA = "granite_golem_hp_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("bonus_hp", [16000, 17000, 18000, 19000]),
    ("radius", [1200000]),
    ("IsBreakable", [0]),
}

/// The numbers of `granite_golem_hp_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct GraniteGolemHpAuraValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub bonus_hp: ScriptValue,
    pub radius: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const GRANITE_GOLEM_HP_AURA_V: GraniteGolemHpAuraValues = GraniteGolemHpAuraValues {
    max_level: ScriptValue::of(GRANITE_GOLEM_HP_AURA.value("MaxLevel")),
    ability_cast_animation_slot: ScriptValue::of(
        GRANITE_GOLEM_HP_AURA.value("AbilityCastAnimationSlot"),
    ),
    bonus_hp: ScriptValue::of(GRANITE_GOLEM_HP_AURA.value("bonus_hp")),
    radius: ScriptValue::of(GRANITE_GOLEM_HP_AURA.value("radius")),
    is_breakable: ScriptValue::of(GRANITE_GOLEM_HP_AURA.value("IsBreakable")),
};

ability! { BIG_THUNDER_LIZARD_WARDRUMS_AURA = "big_thunder_lizard_wardrums_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("IsBreakable", [1000]),
    ("speed_bonus", [25000]),
    ("accuracy", [40000, 43000, 46000, 51000]),
    ("radius", [1200000]),
}

/// The numbers of `big_thunder_lizard_wardrums_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct BigThunderLizardWardrumsAuraValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub speed_bonus: ScriptValue,
    pub accuracy: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const BIG_THUNDER_LIZARD_WARDRUMS_AURA_V: BigThunderLizardWardrumsAuraValues =
    BigThunderLizardWardrumsAuraValues {
        max_level: ScriptValue::of(BIG_THUNDER_LIZARD_WARDRUMS_AURA.value("MaxLevel")),
        ability_cast_animation_slot: ScriptValue::of(
            BIG_THUNDER_LIZARD_WARDRUMS_AURA.value("AbilityCastAnimationSlot"),
        ),
        is_breakable: ScriptValue::of(BIG_THUNDER_LIZARD_WARDRUMS_AURA.value("IsBreakable")),
        speed_bonus: ScriptValue::of(BIG_THUNDER_LIZARD_WARDRUMS_AURA.value("speed_bonus")),
        accuracy: ScriptValue::of(BIG_THUNDER_LIZARD_WARDRUMS_AURA.value("accuracy")),
        radius: ScriptValue::of(BIG_THUNDER_LIZARD_WARDRUMS_AURA.value("radius")),
    };

ability! { BIG_THUNDER_LIZARD_SLAM = "big_thunder_lizard_slam", B::NO_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastPoint", [300]),
    ("AbilityCooldown", [15000]),
    ("AbilityDamage", [175000]),
    ("AbilityManaCost", [50000]),
    ("AbilityCastAnimationSlot", [3000]),
    ("radius", [550000]),
    ("base_radius", [550000]),
    ("radius_increment_per_pulse", [-100000]),
    ("pulse_count", [3000]),
    ("pulse_interval", [300]),
    ("movespeed_slow", [-50000]),
    ("attack_slow_tooltip", [-50000]),
    ("duration", [2000]),
    ("AbilityCastBackswing", [430]),
    ("AbilityCastRange", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `big_thunder_lizard_slam`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct BigThunderLizardSlamValues {
    pub max_level: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_damage: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub radius: ScriptValue,
    pub base_radius: ScriptValue,
    pub radius_increment_per_pulse: ScriptValue,
    pub pulse_count: ScriptValue,
    pub pulse_interval: ScriptValue,
    pub movespeed_slow: ScriptValue,
    pub attack_slow_tooltip: ScriptValue,
    pub duration: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const BIG_THUNDER_LIZARD_SLAM_V: BigThunderLizardSlamValues =
    BigThunderLizardSlamValues {
        max_level: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("MaxLevel")),
        ability_cast_point: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("AbilityCooldown")),
        ability_damage: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("AbilityDamage")),
        ability_mana_cost: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            BIG_THUNDER_LIZARD_SLAM.value("AbilityCastAnimationSlot"),
        ),
        radius: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("radius")),
        base_radius: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("base_radius")),
        radius_increment_per_pulse: ScriptValue::of(
            BIG_THUNDER_LIZARD_SLAM.value("radius_increment_per_pulse"),
        ),
        pulse_count: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("pulse_count")),
        pulse_interval: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("pulse_interval")),
        movespeed_slow: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("movespeed_slow")),
        attack_slow_tooltip: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("attack_slow_tooltip")),
        duration: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("duration")),
        ability_cast_backswing: ScriptValue::of(
            BIG_THUNDER_LIZARD_SLAM.value("AbilityCastBackswing"),
        ),
        ability_cast_range: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("AbilityCastRange")),
        is_breakable: ScriptValue::of(BIG_THUNDER_LIZARD_SLAM.value("IsBreakable")),
    };

ability! { BIG_THUNDER_LIZARD_FRENZY = "big_thunder_lizard_frenzy", B::UNIT_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastRange", [900000]),
    ("AbilityCastPoint", [0]),
    ("AbilityCooldown", [8000]),
    ("AbilityManaCost", [75000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("attackspeed_bonus", [75000]),
    ("duration", [8000]),
    ("AbilityCastBackswing", [800]),
    ("IsBreakable", [0]),
}

/// The numbers of `big_thunder_lizard_frenzy`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct BigThunderLizardFrenzyValues {
    pub max_level: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub attackspeed_bonus: ScriptValue,
    pub duration: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const BIG_THUNDER_LIZARD_FRENZY_V: BigThunderLizardFrenzyValues =
    BigThunderLizardFrenzyValues {
        max_level: ScriptValue::of(BIG_THUNDER_LIZARD_FRENZY.value("MaxLevel")),
        ability_cast_range: ScriptValue::of(BIG_THUNDER_LIZARD_FRENZY.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(BIG_THUNDER_LIZARD_FRENZY.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(BIG_THUNDER_LIZARD_FRENZY.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(BIG_THUNDER_LIZARD_FRENZY.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            BIG_THUNDER_LIZARD_FRENZY.value("AbilityCastAnimationSlot"),
        ),
        attackspeed_bonus: ScriptValue::of(BIG_THUNDER_LIZARD_FRENZY.value("attackspeed_bonus")),
        duration: ScriptValue::of(BIG_THUNDER_LIZARD_FRENZY.value("duration")),
        ability_cast_backswing: ScriptValue::of(
            BIG_THUNDER_LIZARD_FRENZY.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(BIG_THUNDER_LIZARD_FRENZY.value("IsBreakable")),
    };

ability! { FROSTBITTEN_GOLEM_TIME_WARP_AURA = "frostbitten_golem_time_warp_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("bonus_cdr", [8000, 9000, 10000, 11000]),
    ("radius", [1200000]),
}

/// The numbers of `frostbitten_golem_time_warp_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct FrostbittenGolemTimeWarpAuraValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub bonus_cdr: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FROSTBITTEN_GOLEM_TIME_WARP_AURA_V: FrostbittenGolemTimeWarpAuraValues =
    FrostbittenGolemTimeWarpAuraValues {
        max_level: ScriptValue::of(FROSTBITTEN_GOLEM_TIME_WARP_AURA.value("MaxLevel")),
        is_breakable: ScriptValue::of(FROSTBITTEN_GOLEM_TIME_WARP_AURA.value("IsBreakable")),
        ability_cast_animation_slot: ScriptValue::of(
            FROSTBITTEN_GOLEM_TIME_WARP_AURA.value("AbilityCastAnimationSlot"),
        ),
        bonus_cdr: ScriptValue::of(FROSTBITTEN_GOLEM_TIME_WARP_AURA.value("bonus_cdr")),
        radius: ScriptValue::of(FROSTBITTEN_GOLEM_TIME_WARP_AURA.value("radius")),
    };

ability! { ICE_SHAMAN_INCENDIARY_BOMB = "ice_shaman_incendiary_bomb", B::UNIT_TARGET;
    ("AbilityCastRange", [700000, 725000, 750000, 800000]),
    ("AbilityCastPoint", [350]),
    ("AbilityCooldown", [30000]),
    ("AbilityManaCost", [100000, 95000, 90000, 80000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("duration", [8000]),
    ("burn_damage", [50000]),
    ("building_damage_pct", [25000]),
    ("health_threshold_pct", [90000]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [650]),
    ("IsBreakable", [0]),
}

/// The numbers of `ice_shaman_incendiary_bomb`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct IceShamanIncendiaryBombValues {
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub duration: ScriptValue,
    pub burn_damage: ScriptValue,
    pub building_damage_pct: ScriptValue,
    pub health_threshold_pct: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const ICE_SHAMAN_INCENDIARY_BOMB_V: IceShamanIncendiaryBombValues =
    IceShamanIncendiaryBombValues {
        ability_cast_range: ScriptValue::of(ICE_SHAMAN_INCENDIARY_BOMB.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(ICE_SHAMAN_INCENDIARY_BOMB.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(ICE_SHAMAN_INCENDIARY_BOMB.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(ICE_SHAMAN_INCENDIARY_BOMB.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            ICE_SHAMAN_INCENDIARY_BOMB.value("AbilityCastAnimationSlot"),
        ),
        duration: ScriptValue::of(ICE_SHAMAN_INCENDIARY_BOMB.value("duration")),
        burn_damage: ScriptValue::of(ICE_SHAMAN_INCENDIARY_BOMB.value("burn_damage")),
        building_damage_pct: ScriptValue::of(
            ICE_SHAMAN_INCENDIARY_BOMB.value("building_damage_pct"),
        ),
        health_threshold_pct: ScriptValue::of(
            ICE_SHAMAN_INCENDIARY_BOMB.value("health_threshold_pct"),
        ),
        neutral_chance_to_cast: ScriptValue::of(
            ICE_SHAMAN_INCENDIARY_BOMB.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            ICE_SHAMAN_INCENDIARY_BOMB.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            ICE_SHAMAN_INCENDIARY_BOMB.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(ICE_SHAMAN_INCENDIARY_BOMB.value("IsBreakable")),
    };

ability! { SPAWNLORD_AURA = "spawnlord_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("lifesteal", [9000, 10000, 11000, 12000]),
    ("hp_regen", [9000, 10000, 11000, 12000]),
    ("radius", [1200000]),
}

/// The numbers of `spawnlord_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct SpawnlordAuraValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub lifesteal: ScriptValue,
    pub hp_regen: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const SPAWNLORD_AURA_V: SpawnlordAuraValues = SpawnlordAuraValues {
    max_level: ScriptValue::of(SPAWNLORD_AURA.value("MaxLevel")),
    ability_cast_animation_slot: ScriptValue::of(SPAWNLORD_AURA.value("AbilityCastAnimationSlot")),
    is_breakable: ScriptValue::of(SPAWNLORD_AURA.value("IsBreakable")),
    lifesteal: ScriptValue::of(SPAWNLORD_AURA.value("lifesteal")),
    hp_regen: ScriptValue::of(SPAWNLORD_AURA.value("hp_regen")),
    radius: ScriptValue::of(SPAWNLORD_AURA.value("radius")),
};

ability! { SPAWNLORD_MASTER_STOMP = "spawnlord_master_stomp", B::NO_TARGET;
    ("MaxLevel", [1000]),
    ("AbilityCastPoint", [400]),
    ("AbilityCooldown", [12000]),
    ("AbilityManaCost", [100000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("radius", [300000]),
    ("damage", [200000]),
    ("duration", [6000]),
    ("armor_reduction_pct", [50000]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [1370]),
    ("AbilityCastRange", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `spawnlord_master_stomp`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct SpawnlordMasterStompValues {
    pub max_level: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub radius: ScriptValue,
    pub damage: ScriptValue,
    pub duration: ScriptValue,
    pub armor_reduction_pct: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const SPAWNLORD_MASTER_STOMP_V: SpawnlordMasterStompValues =
    SpawnlordMasterStompValues {
        max_level: ScriptValue::of(SPAWNLORD_MASTER_STOMP.value("MaxLevel")),
        ability_cast_point: ScriptValue::of(SPAWNLORD_MASTER_STOMP.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(SPAWNLORD_MASTER_STOMP.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(SPAWNLORD_MASTER_STOMP.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            SPAWNLORD_MASTER_STOMP.value("AbilityCastAnimationSlot"),
        ),
        radius: ScriptValue::of(SPAWNLORD_MASTER_STOMP.value("radius")),
        damage: ScriptValue::of(SPAWNLORD_MASTER_STOMP.value("damage")),
        duration: ScriptValue::of(SPAWNLORD_MASTER_STOMP.value("duration")),
        armor_reduction_pct: ScriptValue::of(SPAWNLORD_MASTER_STOMP.value("armor_reduction_pct")),
        neutral_chance_to_cast: ScriptValue::of(
            SPAWNLORD_MASTER_STOMP.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            SPAWNLORD_MASTER_STOMP.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            SPAWNLORD_MASTER_STOMP.value("AbilityCastBackswing"),
        ),
        ability_cast_range: ScriptValue::of(SPAWNLORD_MASTER_STOMP.value("AbilityCastRange")),
        is_breakable: ScriptValue::of(SPAWNLORD_MASTER_STOMP.value("IsBreakable")),
    };

ability! { SPAWNLORD_MASTER_FREEZE = "spawnlord_master_freeze", B::UNIT_TARGET.and(B::AUTOCAST).and(B::ATTACK);
    ("MaxLevel", [1000]),
    ("AbilityCooldown", [15000]),
    ("AbilityCastRange", [150000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("duration", [1200, 1300, 1400, 1500]),
    ("damage", [100000]),
    ("tick_interval", [100]),
    ("health_threshold_pct", [90000]),
    ("IsBreakable", [0]),
}

/// The numbers of `spawnlord_master_freeze`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct SpawnlordMasterFreezeValues {
    pub max_level: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub duration: ScriptValue,
    pub damage: ScriptValue,
    pub tick_interval: ScriptValue,
    pub health_threshold_pct: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const SPAWNLORD_MASTER_FREEZE_V: SpawnlordMasterFreezeValues =
    SpawnlordMasterFreezeValues {
        max_level: ScriptValue::of(SPAWNLORD_MASTER_FREEZE.value("MaxLevel")),
        ability_cooldown: ScriptValue::of(SPAWNLORD_MASTER_FREEZE.value("AbilityCooldown")),
        ability_cast_range: ScriptValue::of(SPAWNLORD_MASTER_FREEZE.value("AbilityCastRange")),
        ability_cast_animation_slot: ScriptValue::of(
            SPAWNLORD_MASTER_FREEZE.value("AbilityCastAnimationSlot"),
        ),
        duration: ScriptValue::of(SPAWNLORD_MASTER_FREEZE.value("duration")),
        damage: ScriptValue::of(SPAWNLORD_MASTER_FREEZE.value("damage")),
        tick_interval: ScriptValue::of(SPAWNLORD_MASTER_FREEZE.value("tick_interval")),
        health_threshold_pct: ScriptValue::of(
            SPAWNLORD_MASTER_FREEZE.value("health_threshold_pct"),
        ),
        is_breakable: ScriptValue::of(SPAWNLORD_MASTER_FREEZE.value("IsBreakable")),
    };

ability! { FROGMEN_RIVERBORN_AURA = "frogmen_riverborn_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("bonus_movement_speed", [10000, 12000, 14000, 16000]),
    ("bonus_outgoing_damage", [10000, 12000, 14000, 16000]),
    ("radius", [1200000]),
}

/// The numbers of `frogmen_riverborn_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct FrogmenRiverbornAuraValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub is_breakable: ScriptValue,
    pub bonus_movement_speed: ScriptValue,
    pub bonus_outgoing_damage: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FROGMEN_RIVERBORN_AURA_V: FrogmenRiverbornAuraValues =
    FrogmenRiverbornAuraValues {
        max_level: ScriptValue::of(FROGMEN_RIVERBORN_AURA.value("MaxLevel")),
        ability_cast_animation_slot: ScriptValue::of(
            FROGMEN_RIVERBORN_AURA.value("AbilityCastAnimationSlot"),
        ),
        is_breakable: ScriptValue::of(FROGMEN_RIVERBORN_AURA.value("IsBreakable")),
        bonus_movement_speed: ScriptValue::of(FROGMEN_RIVERBORN_AURA.value("bonus_movement_speed")),
        bonus_outgoing_damage: ScriptValue::of(
            FROGMEN_RIVERBORN_AURA.value("bonus_outgoing_damage"),
        ),
        radius: ScriptValue::of(FROGMEN_RIVERBORN_AURA.value("radius")),
    };

ability! { FROGMEN_ARM_OF_THE_DEEP = "frogmen_arm_of_the_deep", B::POINT.and(B::IGNORE_BACKSWING);
    ("AbilityCastRange", [275000]),
    ("AbilityCastPoint", [300]),
    ("AbilityCastAnimationSlot", [5000]),
    ("AbilityCooldown", [16000]),
    ("AbilityManaCost", [40000]),
    ("projectile_width", [100000]),
    ("damage", [80000, 100000, 120000, 140000]),
    ("duration", [800]),
    ("range", [275000]),
    ("speed", [725000]),
    ("neutral_shared_cooldown", [5000]),
    ("neutral_chance_to_cast", [100000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("neutral_shared_radius", [1200000]),
    ("AbilityCastBackswing", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `frogmen_arm_of_the_deep`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct FrogmenArmOfTheDeepValues {
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub projectile_width: ScriptValue,
    pub damage: ScriptValue,
    pub duration: ScriptValue,
    pub range: ScriptValue,
    pub speed: ScriptValue,
    pub neutral_shared_cooldown: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub neutral_shared_radius: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FROGMEN_ARM_OF_THE_DEEP_V: FrogmenArmOfTheDeepValues = FrogmenArmOfTheDeepValues {
    ability_cast_range: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("AbilityCastRange")),
    ability_cast_point: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("AbilityCastPoint")),
    ability_cast_animation_slot: ScriptValue::of(
        FROGMEN_ARM_OF_THE_DEEP.value("AbilityCastAnimationSlot"),
    ),
    ability_cooldown: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("AbilityCooldown")),
    ability_mana_cost: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("AbilityManaCost")),
    projectile_width: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("projectile_width")),
    damage: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("damage")),
    duration: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("duration")),
    range: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("range")),
    speed: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("speed")),
    neutral_shared_cooldown: ScriptValue::of(
        FROGMEN_ARM_OF_THE_DEEP.value("neutral_shared_cooldown"),
    ),
    neutral_chance_to_cast: ScriptValue::of(
        FROGMEN_ARM_OF_THE_DEEP.value("neutral_chance_to_cast"),
    ),
    neutral_cast_attempt_cooldown: ScriptValue::of(
        FROGMEN_ARM_OF_THE_DEEP.value("neutral_cast_attempt_cooldown"),
    ),
    neutral_shared_radius: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("neutral_shared_radius")),
    ability_cast_backswing: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("AbilityCastBackswing")),
    is_breakable: ScriptValue::of(FROGMEN_ARM_OF_THE_DEEP.value("IsBreakable")),
};

ability! { FROGMEN_TENDRILS_OF_THE_DEEP = "frogmen_tendrils_of_the_deep", B::POINT.and(B::IGNORE_BACKSWING);
    ("AbilityCastRange", [300000]),
    ("AbilityCastPoint", [300]),
    ("AbilityCastAnimationSlot", [5000]),
    ("AbilityCooldown", [18000]),
    ("AbilityManaCost", [50000]),
    ("projectile_width", [100000]),
    ("damage", [120000, 140000, 160000, 180000]),
    ("duration", [1200]),
    ("range", [300000]),
    ("speed", [725000]),
    ("yaw_offset", [17000]),
    ("neutral_shared_cooldown", [5000]),
    ("neutral_chance_to_cast", [100000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `frogmen_tendrils_of_the_deep`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct FrogmenTendrilsOfTheDeepValues {
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub projectile_width: ScriptValue,
    pub damage: ScriptValue,
    pub duration: ScriptValue,
    pub range: ScriptValue,
    pub speed: ScriptValue,
    pub yaw_offset: ScriptValue,
    pub neutral_shared_cooldown: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FROGMEN_TENDRILS_OF_THE_DEEP_V: FrogmenTendrilsOfTheDeepValues =
    FrogmenTendrilsOfTheDeepValues {
        ability_cast_range: ScriptValue::of(FROGMEN_TENDRILS_OF_THE_DEEP.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(FROGMEN_TENDRILS_OF_THE_DEEP.value("AbilityCastPoint")),
        ability_cast_animation_slot: ScriptValue::of(
            FROGMEN_TENDRILS_OF_THE_DEEP.value("AbilityCastAnimationSlot"),
        ),
        ability_cooldown: ScriptValue::of(FROGMEN_TENDRILS_OF_THE_DEEP.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(FROGMEN_TENDRILS_OF_THE_DEEP.value("AbilityManaCost")),
        projectile_width: ScriptValue::of(FROGMEN_TENDRILS_OF_THE_DEEP.value("projectile_width")),
        damage: ScriptValue::of(FROGMEN_TENDRILS_OF_THE_DEEP.value("damage")),
        duration: ScriptValue::of(FROGMEN_TENDRILS_OF_THE_DEEP.value("duration")),
        range: ScriptValue::of(FROGMEN_TENDRILS_OF_THE_DEEP.value("range")),
        speed: ScriptValue::of(FROGMEN_TENDRILS_OF_THE_DEEP.value("speed")),
        yaw_offset: ScriptValue::of(FROGMEN_TENDRILS_OF_THE_DEEP.value("yaw_offset")),
        neutral_shared_cooldown: ScriptValue::of(
            FROGMEN_TENDRILS_OF_THE_DEEP.value("neutral_shared_cooldown"),
        ),
        neutral_chance_to_cast: ScriptValue::of(
            FROGMEN_TENDRILS_OF_THE_DEEP.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            FROGMEN_TENDRILS_OF_THE_DEEP.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            FROGMEN_TENDRILS_OF_THE_DEEP.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(FROGMEN_TENDRILS_OF_THE_DEEP.value("IsBreakable")),
    };

ability! { FROGMEN_CONGREGATION_OF_THE_DEEP = "frogmen_congregation_of_the_deep", B::NO_TARGET;
    ("AbilityCastRange", [0]),
    ("AbilityCastPoint", [300]),
    ("AbilityCastAnimationSlot", [5000]),
    ("AbilityCooldown", [20000]),
    ("AbilityManaCost", [70000]),
    ("projectile_width", [100000]),
    ("damage", [250000, 275000, 300000, 325000]),
    ("duration", [1400]),
    ("range", [300000]),
    ("speed", [725000]),
    ("projectile_count", [6000]),
    ("neutral_shared_cooldown", [5000]),
    ("neutral_chance_to_cast", [100000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("spread_angle", [60000]),
    ("AbilityCastBackswing", [200]),
    ("IsBreakable", [0]),
}

/// The numbers of `frogmen_congregation_of_the_deep`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct FrogmenCongregationOfTheDeepValues {
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub projectile_width: ScriptValue,
    pub damage: ScriptValue,
    pub duration: ScriptValue,
    pub range: ScriptValue,
    pub speed: ScriptValue,
    pub projectile_count: ScriptValue,
    pub neutral_shared_cooldown: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub spread_angle: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FROGMEN_CONGREGATION_OF_THE_DEEP_V: FrogmenCongregationOfTheDeepValues =
    FrogmenCongregationOfTheDeepValues {
        ability_cast_range: ScriptValue::of(
            FROGMEN_CONGREGATION_OF_THE_DEEP.value("AbilityCastRange"),
        ),
        ability_cast_point: ScriptValue::of(
            FROGMEN_CONGREGATION_OF_THE_DEEP.value("AbilityCastPoint"),
        ),
        ability_cast_animation_slot: ScriptValue::of(
            FROGMEN_CONGREGATION_OF_THE_DEEP.value("AbilityCastAnimationSlot"),
        ),
        ability_cooldown: ScriptValue::of(
            FROGMEN_CONGREGATION_OF_THE_DEEP.value("AbilityCooldown"),
        ),
        ability_mana_cost: ScriptValue::of(
            FROGMEN_CONGREGATION_OF_THE_DEEP.value("AbilityManaCost"),
        ),
        projectile_width: ScriptValue::of(
            FROGMEN_CONGREGATION_OF_THE_DEEP.value("projectile_width"),
        ),
        damage: ScriptValue::of(FROGMEN_CONGREGATION_OF_THE_DEEP.value("damage")),
        duration: ScriptValue::of(FROGMEN_CONGREGATION_OF_THE_DEEP.value("duration")),
        range: ScriptValue::of(FROGMEN_CONGREGATION_OF_THE_DEEP.value("range")),
        speed: ScriptValue::of(FROGMEN_CONGREGATION_OF_THE_DEEP.value("speed")),
        projectile_count: ScriptValue::of(
            FROGMEN_CONGREGATION_OF_THE_DEEP.value("projectile_count"),
        ),
        neutral_shared_cooldown: ScriptValue::of(
            FROGMEN_CONGREGATION_OF_THE_DEEP.value("neutral_shared_cooldown"),
        ),
        neutral_chance_to_cast: ScriptValue::of(
            FROGMEN_CONGREGATION_OF_THE_DEEP.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            FROGMEN_CONGREGATION_OF_THE_DEEP.value("neutral_cast_attempt_cooldown"),
        ),
        spread_angle: ScriptValue::of(FROGMEN_CONGREGATION_OF_THE_DEEP.value("spread_angle")),
        ability_cast_backswing: ScriptValue::of(
            FROGMEN_CONGREGATION_OF_THE_DEEP.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(FROGMEN_CONGREGATION_OF_THE_DEEP.value("IsBreakable")),
    };

ability! { FROGMEN_WATER_BUBBLE_SMALL = "frogmen_water_bubble_small", B::UNIT_TARGET;
    ("AbilityCastRange", [550000]),
    ("AbilityCastPoint", [300]),
    ("AbilityCooldown", [16000]),
    ("AbilityManaCost", [90000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("duration", [10000]),
    ("damage_absorb", [100000, 120000, 140000, 160000]),
    ("neutral_chance_to_cast", [100000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("heal_pct", [0]),
    ("radius", [0]),
    ("AbilityCastBackswing", [1100]),
    ("IsBreakable", [0]),
}

/// The numbers of `frogmen_water_bubble_small`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct FrogmenWaterBubbleSmallValues {
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub duration: ScriptValue,
    pub damage_absorb: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub heal_pct: ScriptValue,
    pub radius: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FROGMEN_WATER_BUBBLE_SMALL_V: FrogmenWaterBubbleSmallValues =
    FrogmenWaterBubbleSmallValues {
        ability_cast_range: ScriptValue::of(FROGMEN_WATER_BUBBLE_SMALL.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(FROGMEN_WATER_BUBBLE_SMALL.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(FROGMEN_WATER_BUBBLE_SMALL.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(FROGMEN_WATER_BUBBLE_SMALL.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_SMALL.value("AbilityCastAnimationSlot"),
        ),
        duration: ScriptValue::of(FROGMEN_WATER_BUBBLE_SMALL.value("duration")),
        damage_absorb: ScriptValue::of(FROGMEN_WATER_BUBBLE_SMALL.value("damage_absorb")),
        neutral_chance_to_cast: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_SMALL.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_SMALL.value("neutral_cast_attempt_cooldown"),
        ),
        heal_pct: ScriptValue::of(FROGMEN_WATER_BUBBLE_SMALL.value("heal_pct")),
        radius: ScriptValue::of(FROGMEN_WATER_BUBBLE_SMALL.value("radius")),
        ability_cast_backswing: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_SMALL.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(FROGMEN_WATER_BUBBLE_SMALL.value("IsBreakable")),
    };

ability! { FROGMEN_WATER_BUBBLE_MEDIUM = "frogmen_water_bubble_medium", B::UNIT_TARGET;
    ("AbilityCastRange", [550000]),
    ("AbilityCastPoint", [300]),
    ("AbilityCooldown", [16000]),
    ("AbilityManaCost", [100000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("duration", [10000]),
    ("heal_pct", [50000]),
    ("damage_absorb", [150000, 180000, 210000, 240000]),
    ("neutral_chance_to_cast", [100000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("radius", [0]),
    ("AbilityCastBackswing", [1100]),
    ("IsBreakable", [0]),
}

/// The numbers of `frogmen_water_bubble_medium`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct FrogmenWaterBubbleMediumValues {
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub duration: ScriptValue,
    pub heal_pct: ScriptValue,
    pub damage_absorb: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub radius: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FROGMEN_WATER_BUBBLE_MEDIUM_V: FrogmenWaterBubbleMediumValues =
    FrogmenWaterBubbleMediumValues {
        ability_cast_range: ScriptValue::of(FROGMEN_WATER_BUBBLE_MEDIUM.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(FROGMEN_WATER_BUBBLE_MEDIUM.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(FROGMEN_WATER_BUBBLE_MEDIUM.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(FROGMEN_WATER_BUBBLE_MEDIUM.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_MEDIUM.value("AbilityCastAnimationSlot"),
        ),
        duration: ScriptValue::of(FROGMEN_WATER_BUBBLE_MEDIUM.value("duration")),
        heal_pct: ScriptValue::of(FROGMEN_WATER_BUBBLE_MEDIUM.value("heal_pct")),
        damage_absorb: ScriptValue::of(FROGMEN_WATER_BUBBLE_MEDIUM.value("damage_absorb")),
        neutral_chance_to_cast: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_MEDIUM.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_MEDIUM.value("neutral_cast_attempt_cooldown"),
        ),
        radius: ScriptValue::of(FROGMEN_WATER_BUBBLE_MEDIUM.value("radius")),
        ability_cast_backswing: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_MEDIUM.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(FROGMEN_WATER_BUBBLE_MEDIUM.value("IsBreakable")),
    };

ability! { FROGMEN_WATER_BUBBLE_LARGE = "frogmen_water_bubble_large", B::UNIT_TARGET;
    ("AbilityCastRange", [550000]),
    ("AbilityCastPoint", [300]),
    ("AbilityCooldown", [16000]),
    ("AbilityManaCost", [110000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("duration", [10000]),
    ("radius", [675000]),
    ("heal_pct", [50000]),
    ("damage_absorb", [210000, 240000, 270000, 300000]),
    ("neutral_chance_to_cast", [100000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [1100]),
    ("IsBreakable", [0]),
}

/// The numbers of `frogmen_water_bubble_large`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct FrogmenWaterBubbleLargeValues {
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub duration: ScriptValue,
    pub radius: ScriptValue,
    pub heal_pct: ScriptValue,
    pub damage_absorb: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const FROGMEN_WATER_BUBBLE_LARGE_V: FrogmenWaterBubbleLargeValues =
    FrogmenWaterBubbleLargeValues {
        ability_cast_range: ScriptValue::of(FROGMEN_WATER_BUBBLE_LARGE.value("AbilityCastRange")),
        ability_cast_point: ScriptValue::of(FROGMEN_WATER_BUBBLE_LARGE.value("AbilityCastPoint")),
        ability_cooldown: ScriptValue::of(FROGMEN_WATER_BUBBLE_LARGE.value("AbilityCooldown")),
        ability_mana_cost: ScriptValue::of(FROGMEN_WATER_BUBBLE_LARGE.value("AbilityManaCost")),
        ability_cast_animation_slot: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_LARGE.value("AbilityCastAnimationSlot"),
        ),
        duration: ScriptValue::of(FROGMEN_WATER_BUBBLE_LARGE.value("duration")),
        radius: ScriptValue::of(FROGMEN_WATER_BUBBLE_LARGE.value("radius")),
        heal_pct: ScriptValue::of(FROGMEN_WATER_BUBBLE_LARGE.value("heal_pct")),
        damage_absorb: ScriptValue::of(FROGMEN_WATER_BUBBLE_LARGE.value("damage_absorb")),
        neutral_chance_to_cast: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_LARGE.value("neutral_chance_to_cast"),
        ),
        neutral_cast_attempt_cooldown: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_LARGE.value("neutral_cast_attempt_cooldown"),
        ),
        ability_cast_backswing: ScriptValue::of(
            FROGMEN_WATER_BUBBLE_LARGE.value("AbilityCastBackswing"),
        ),
        is_breakable: ScriptValue::of(FROGMEN_WATER_BUBBLE_LARGE.value("IsBreakable")),
    };

ability! { HILL_TROLL_RALLY = "hill_troll_rally", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("radius", [1200000]),
    ("damage_bonus", [2000]),
}

/// The numbers of `hill_troll_rally`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct HillTrollRallyValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub radius: ScriptValue,
    pub damage_bonus: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const HILL_TROLL_RALLY_V: HillTrollRallyValues = HillTrollRallyValues {
    max_level: ScriptValue::of(HILL_TROLL_RALLY.value("MaxLevel")),
    is_breakable: ScriptValue::of(HILL_TROLL_RALLY.value("IsBreakable")),
    radius: ScriptValue::of(HILL_TROLL_RALLY.value("radius")),
    damage_bonus: ScriptValue::of(HILL_TROLL_RALLY.value("damage_bonus")),
};

ability! { TORNADO_TEMPEST = "tornado_tempest", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("far_radius", [600000]),
    ("movespeed_slow", [-15000]),
    ("attackspeed_slow", [-15000]),
    ("near_radius", [150000]),
    ("near_damage", [45000]),
    ("far_damage", [15000]),
    ("tick_rate", [250]),
    ("IsBreakable", [0]),
}

/// The numbers of `tornado_tempest`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct TornadoTempestValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub far_radius: ScriptValue,
    pub movespeed_slow: ScriptValue,
    pub attackspeed_slow: ScriptValue,
    pub near_radius: ScriptValue,
    pub near_damage: ScriptValue,
    pub far_damage: ScriptValue,
    pub tick_rate: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const TORNADO_TEMPEST_V: TornadoTempestValues = TornadoTempestValues {
    max_level: ScriptValue::of(TORNADO_TEMPEST.value("MaxLevel")),
    ability_cast_animation_slot: ScriptValue::of(TORNADO_TEMPEST.value("AbilityCastAnimationSlot")),
    far_radius: ScriptValue::of(TORNADO_TEMPEST.value("far_radius")),
    movespeed_slow: ScriptValue::of(TORNADO_TEMPEST.value("movespeed_slow")),
    attackspeed_slow: ScriptValue::of(TORNADO_TEMPEST.value("attackspeed_slow")),
    near_radius: ScriptValue::of(TORNADO_TEMPEST.value("near_radius")),
    near_damage: ScriptValue::of(TORNADO_TEMPEST.value("near_damage")),
    far_damage: ScriptValue::of(TORNADO_TEMPEST.value("far_damage")),
    tick_rate: ScriptValue::of(TORNADO_TEMPEST.value("tick_rate")),
    is_breakable: ScriptValue::of(TORNADO_TEMPEST.value("IsBreakable")),
};

ability! { RADIGULL_EGGSTREMISM = "radigull_eggstremism", B::POINT.and(B::UNIT_TARGET);
    ("AbilityCastRange", [400000]),
    ("AbilityCastPoint", [400]),
    ("AbilityManaCost", [75000]),
    ("AbilityCooldown", [15000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("egg_count", [2000]),
    ("egg_distance", [250000]),
    ("egg_spread_angle", [40000]),
    ("fuse_duration", [2500]),
    ("damage", [125000, 150000, 175000, 200000]),
    ("radius", [150000]),
    ("slow", [0]),
    ("slow_duration", [2000]),
    ("health_threshold_pct", [90000]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("tooltip_egg_health", [1000]),
    ("egg_reveal_delay", [300]),
    ("AbilityCastBackswing", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `radigull_eggstremism`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct RadigullEggstremismValues {
    pub ability_cast_range: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub egg_count: ScriptValue,
    pub egg_distance: ScriptValue,
    pub egg_spread_angle: ScriptValue,
    pub fuse_duration: ScriptValue,
    pub damage: ScriptValue,
    pub radius: ScriptValue,
    pub slow: ScriptValue,
    pub slow_duration: ScriptValue,
    pub health_threshold_pct: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub tooltip_egg_health: ScriptValue,
    pub egg_reveal_delay: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const RADIGULL_EGGSTREMISM_V: RadigullEggstremismValues = RadigullEggstremismValues {
    ability_cast_range: ScriptValue::of(RADIGULL_EGGSTREMISM.value("AbilityCastRange")),
    ability_cast_point: ScriptValue::of(RADIGULL_EGGSTREMISM.value("AbilityCastPoint")),
    ability_mana_cost: ScriptValue::of(RADIGULL_EGGSTREMISM.value("AbilityManaCost")),
    ability_cooldown: ScriptValue::of(RADIGULL_EGGSTREMISM.value("AbilityCooldown")),
    ability_cast_animation_slot: ScriptValue::of(
        RADIGULL_EGGSTREMISM.value("AbilityCastAnimationSlot"),
    ),
    egg_count: ScriptValue::of(RADIGULL_EGGSTREMISM.value("egg_count")),
    egg_distance: ScriptValue::of(RADIGULL_EGGSTREMISM.value("egg_distance")),
    egg_spread_angle: ScriptValue::of(RADIGULL_EGGSTREMISM.value("egg_spread_angle")),
    fuse_duration: ScriptValue::of(RADIGULL_EGGSTREMISM.value("fuse_duration")),
    damage: ScriptValue::of(RADIGULL_EGGSTREMISM.value("damage")),
    radius: ScriptValue::of(RADIGULL_EGGSTREMISM.value("radius")),
    slow: ScriptValue::of(RADIGULL_EGGSTREMISM.value("slow")),
    slow_duration: ScriptValue::of(RADIGULL_EGGSTREMISM.value("slow_duration")),
    health_threshold_pct: ScriptValue::of(RADIGULL_EGGSTREMISM.value("health_threshold_pct")),
    neutral_chance_to_cast: ScriptValue::of(RADIGULL_EGGSTREMISM.value("neutral_chance_to_cast")),
    neutral_cast_attempt_cooldown: ScriptValue::of(
        RADIGULL_EGGSTREMISM.value("neutral_cast_attempt_cooldown"),
    ),
    tooltip_egg_health: ScriptValue::of(RADIGULL_EGGSTREMISM.value("tooltip_egg_health")),
    egg_reveal_delay: ScriptValue::of(RADIGULL_EGGSTREMISM.value("egg_reveal_delay")),
    ability_cast_backswing: ScriptValue::of(RADIGULL_EGGSTREMISM.value("AbilityCastBackswing")),
    is_breakable: ScriptValue::of(RADIGULL_EGGSTREMISM.value("IsBreakable")),
};

ability! { ODOBENUS_BLIGHT = "odobenus_blight", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("armor_reduction", [2000, 3000, 4000, 5000]),
    ("armor_reduction_duration", [4000]),
}

/// The numbers of `odobenus_blight`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct OdobenusBlightValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub armor_reduction: ScriptValue,
    pub armor_reduction_duration: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const ODOBENUS_BLIGHT_V: OdobenusBlightValues = OdobenusBlightValues {
    max_level: ScriptValue::of(ODOBENUS_BLIGHT.value("MaxLevel")),
    is_breakable: ScriptValue::of(ODOBENUS_BLIGHT.value("IsBreakable")),
    armor_reduction: ScriptValue::of(ODOBENUS_BLIGHT.value("armor_reduction")),
    armor_reduction_duration: ScriptValue::of(ODOBENUS_BLIGHT.value("armor_reduction_duration")),
};

ability! { EIMERMOLE_MINERS_AURA = "eimermole_miners_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("restoration_reduction", [20000]),
    ("radius", [1000000]),
}

/// The numbers of `eimermole_miners_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct EimermoleMinersAuraValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub restoration_reduction: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const EIMERMOLE_MINERS_AURA_V: EimermoleMinersAuraValues = EimermoleMinersAuraValues {
    max_level: ScriptValue::of(EIMERMOLE_MINERS_AURA.value("MaxLevel")),
    is_breakable: ScriptValue::of(EIMERMOLE_MINERS_AURA.value("IsBreakable")),
    ability_cast_animation_slot: ScriptValue::of(
        EIMERMOLE_MINERS_AURA.value("AbilityCastAnimationSlot"),
    ),
    restoration_reduction: ScriptValue::of(EIMERMOLE_MINERS_AURA.value("restoration_reduction")),
    radius: ScriptValue::of(EIMERMOLE_MINERS_AURA.value("radius")),
};

ability! { EIMERMOLE_MINERS_SLAM = "eimermole_miners_slam", B::POINT.and(B::CAN_SELF_CAST).and(B::DONT_RESUME_MOVEMENT);
    ("MaxLevel", [1000]),
    ("AbilityCastPoint", [1000]),
    ("AbilityCooldown", [12000]),
    ("AbilityManaCost", [50000]),
    ("AbilityCastAnimationSlot", [3000]),
    ("radius", [300000]),
    ("damage", [50000, 65000, 80000, 95000]),
    ("slow_pct", [100000]),
    ("slow_duration", [200]),
    ("pulse_count", [3000]),
    ("pulse_interval", [300]),
    ("neutral_chance_to_cast", [100000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [0]),
    ("AbilityCastRange", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `eimermole_miners_slam`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct EimermoleMinersSlamValues {
    pub max_level: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub radius: ScriptValue,
    pub damage: ScriptValue,
    pub slow_pct: ScriptValue,
    pub slow_duration: ScriptValue,
    pub pulse_count: ScriptValue,
    pub pulse_interval: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const EIMERMOLE_MINERS_SLAM_V: EimermoleMinersSlamValues = EimermoleMinersSlamValues {
    max_level: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("MaxLevel")),
    ability_cast_point: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("AbilityCastPoint")),
    ability_cooldown: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("AbilityCooldown")),
    ability_mana_cost: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("AbilityManaCost")),
    ability_cast_animation_slot: ScriptValue::of(
        EIMERMOLE_MINERS_SLAM.value("AbilityCastAnimationSlot"),
    ),
    radius: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("radius")),
    damage: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("damage")),
    slow_pct: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("slow_pct")),
    slow_duration: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("slow_duration")),
    pulse_count: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("pulse_count")),
    pulse_interval: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("pulse_interval")),
    neutral_chance_to_cast: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("neutral_chance_to_cast")),
    neutral_cast_attempt_cooldown: ScriptValue::of(
        EIMERMOLE_MINERS_SLAM.value("neutral_cast_attempt_cooldown"),
    ),
    ability_cast_backswing: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("AbilityCastBackswing")),
    ability_cast_range: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("AbilityCastRange")),
    is_breakable: ScriptValue::of(EIMERMOLE_MINERS_SLAM.value("IsBreakable")),
};

ability! { OGRE_SEAL_FLOP = "ogre_seal_flop", B::NO_TARGET.and(B::ROOT_DISABLES);
    ("MaxLevel", [1000]),
    ("AbilityCastPoint", [600]),
    ("AbilityCooldown", [25000]),
    ("AbilityManaCost", [25000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("movement_turn_rate", [75000]),
    ("leap_distance", [400000]),
    ("leap_speed", [800000]),
    ("leap_acceleration", [1250000]),
    ("radius", [275000]),
    ("flop_damage", [250000]),
    ("slow_duration", [1500]),
    ("slow", [-100000]),
    ("max_bounces", [2000]),
    ("player_cast_point", [300]),
    ("neutral_chance_to_cast", [60000]),
    ("neutral_cast_attempt_cooldown", [8000]),
    ("AbilityCastBackswing", [0]),
    ("AbilityCastRange", [0]),
    ("IsBreakable", [0]),
}

/// The numbers of `ogre_seal_flop`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct OgreSealFlopValues {
    pub max_level: ScriptValue,
    pub ability_cast_point: ScriptValue,
    pub ability_cooldown: ScriptValue,
    pub ability_mana_cost: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub movement_turn_rate: ScriptValue,
    pub leap_distance: ScriptValue,
    pub leap_speed: ScriptValue,
    pub leap_acceleration: ScriptValue,
    pub radius: ScriptValue,
    pub flop_damage: ScriptValue,
    pub slow_duration: ScriptValue,
    pub slow: ScriptValue,
    pub max_bounces: ScriptValue,
    pub player_cast_point: ScriptValue,
    pub neutral_chance_to_cast: ScriptValue,
    pub neutral_cast_attempt_cooldown: ScriptValue,
    pub ability_cast_backswing: ScriptValue,
    pub ability_cast_range: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const OGRE_SEAL_FLOP_V: OgreSealFlopValues = OgreSealFlopValues {
    max_level: ScriptValue::of(OGRE_SEAL_FLOP.value("MaxLevel")),
    ability_cast_point: ScriptValue::of(OGRE_SEAL_FLOP.value("AbilityCastPoint")),
    ability_cooldown: ScriptValue::of(OGRE_SEAL_FLOP.value("AbilityCooldown")),
    ability_mana_cost: ScriptValue::of(OGRE_SEAL_FLOP.value("AbilityManaCost")),
    ability_cast_animation_slot: ScriptValue::of(OGRE_SEAL_FLOP.value("AbilityCastAnimationSlot")),
    movement_turn_rate: ScriptValue::of(OGRE_SEAL_FLOP.value("movement_turn_rate")),
    leap_distance: ScriptValue::of(OGRE_SEAL_FLOP.value("leap_distance")),
    leap_speed: ScriptValue::of(OGRE_SEAL_FLOP.value("leap_speed")),
    leap_acceleration: ScriptValue::of(OGRE_SEAL_FLOP.value("leap_acceleration")),
    radius: ScriptValue::of(OGRE_SEAL_FLOP.value("radius")),
    flop_damage: ScriptValue::of(OGRE_SEAL_FLOP.value("flop_damage")),
    slow_duration: ScriptValue::of(OGRE_SEAL_FLOP.value("slow_duration")),
    slow: ScriptValue::of(OGRE_SEAL_FLOP.value("slow")),
    max_bounces: ScriptValue::of(OGRE_SEAL_FLOP.value("max_bounces")),
    player_cast_point: ScriptValue::of(OGRE_SEAL_FLOP.value("player_cast_point")),
    neutral_chance_to_cast: ScriptValue::of(OGRE_SEAL_FLOP.value("neutral_chance_to_cast")),
    neutral_cast_attempt_cooldown: ScriptValue::of(
        OGRE_SEAL_FLOP.value("neutral_cast_attempt_cooldown"),
    ),
    ability_cast_backswing: ScriptValue::of(OGRE_SEAL_FLOP.value("AbilityCastBackswing")),
    ability_cast_range: ScriptValue::of(OGRE_SEAL_FLOP.value("AbilityCastRange")),
    is_breakable: ScriptValue::of(OGRE_SEAL_FLOP.value("IsBreakable")),
};

ability! { OGRE_SEAL_PUP_DISAPPROVAL_AURA = "ogre_seal_pup_disapproval_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("movespeed_slow", [15000, 17000, 19000, 21000]),
    ("radius", [1200000]),
}

/// The numbers of `ogre_seal_pup_disapproval_aura`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct OgreSealPupDisapprovalAuraValues {
    pub max_level: ScriptValue,
    pub is_breakable: ScriptValue,
    pub movespeed_slow: ScriptValue,
    pub radius: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const OGRE_SEAL_PUP_DISAPPROVAL_AURA_V: OgreSealPupDisapprovalAuraValues =
    OgreSealPupDisapprovalAuraValues {
        max_level: ScriptValue::of(OGRE_SEAL_PUP_DISAPPROVAL_AURA.value("MaxLevel")),
        is_breakable: ScriptValue::of(OGRE_SEAL_PUP_DISAPPROVAL_AURA.value("IsBreakable")),
        movespeed_slow: ScriptValue::of(OGRE_SEAL_PUP_DISAPPROVAL_AURA.value("movespeed_slow")),
        radius: ScriptValue::of(OGRE_SEAL_PUP_DISAPPROVAL_AURA.value("radius")),
    };

ability! { NEUTRAL_GOLD_UPGRADE_ABILITY = "neutral_gold_upgrade_ability", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("damage_pct", [200000]),
    ("hp_pct", [200000]),
    ("xp_bounty_pct", [200000]),
    ("gold_bounty_pct", [200000]),
    ("model_scale", [1400]),
    ("IsBreakable", [0]),
}

/// The numbers of `neutral_gold_upgrade_ability`, one field a key of its script.
#[allow(dead_code)]
pub(crate) struct NeutralGoldUpgradeAbilityValues {
    pub max_level: ScriptValue,
    pub ability_cast_animation_slot: ScriptValue,
    pub damage_pct: ScriptValue,
    pub hp_pct: ScriptValue,
    pub xp_bounty_pct: ScriptValue,
    pub gold_bounty_pct: ScriptValue,
    pub model_scale: ScriptValue,
    pub is_breakable: ScriptValue,
}

#[allow(dead_code)]
pub(crate) const NEUTRAL_GOLD_UPGRADE_ABILITY_V: NeutralGoldUpgradeAbilityValues =
    NeutralGoldUpgradeAbilityValues {
        max_level: ScriptValue::of(NEUTRAL_GOLD_UPGRADE_ABILITY.value("MaxLevel")),
        ability_cast_animation_slot: ScriptValue::of(
            NEUTRAL_GOLD_UPGRADE_ABILITY.value("AbilityCastAnimationSlot"),
        ),
        damage_pct: ScriptValue::of(NEUTRAL_GOLD_UPGRADE_ABILITY.value("damage_pct")),
        hp_pct: ScriptValue::of(NEUTRAL_GOLD_UPGRADE_ABILITY.value("hp_pct")),
        xp_bounty_pct: ScriptValue::of(NEUTRAL_GOLD_UPGRADE_ABILITY.value("xp_bounty_pct")),
        gold_bounty_pct: ScriptValue::of(NEUTRAL_GOLD_UPGRADE_ABILITY.value("gold_bounty_pct")),
        model_scale: ScriptValue::of(NEUTRAL_GOLD_UPGRADE_ABILITY.value("model_scale")),
        is_breakable: ScriptValue::of(NEUTRAL_GOLD_UPGRADE_ABILITY.value("IsBreakable")),
    };

ability! { RETIRED_BERSERKER_TROLL_BREAK = "berserker_troll_break", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCooldown", [10000, 9000, 8000, 6000]),
    ("IsBreakable", [1000]),
    ("duration", [3000]),
}

ability! { RETIRED_KOBOLD_DISARM = "kobold_disarm", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCooldown", [9000]),
    ("duration", [3000, 3500, 4000, 5000]),
    ("hits", [3000]),
}

ability! { RETIRED_WARPINE_RAIDER_SEED_SHOT = "warpine_raider_seed_shot", B::UNIT_TARGET;
    ("AbilityManaCost", [100000]),
    ("AbilityCooldown", [15000]),
    ("AbilityCastRange", [575000]),
    ("AbilityCastPoint", [200]),
    ("AbilityCastBackswing", [0]),
}

ability! { RETIRED_BLACK_DRAGON_FIREBALL = "black_dragon_fireball", B::POINT;
    ("AbilityManaCost", [200000]),
    ("AbilityCooldown", [15000]),
    ("AbilityCastRange", [1000000]),
    ("AbilityCastPoint", [300]),
    ("AbilityCastBackswing", [1100]),
}

/// Cast definitions from the same rows as the neutral spell mechanics.
pub(crate) const CAST_ROWS: &[AbilityData] = &[
    AbilityData {
        key: KOBOLD_TUNNELER_PROSPECTING.key,
        behavior: KOBOLD_TUNNELER_PROSPECTING.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: NEUTRAL_UPGRADE.key,
        behavior: NEUTRAL_UPGRADE.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: BOTA_KOBOLD_STEAL_WEAPON.key,
        behavior: BOTA_KOBOLD_STEAL_WEAPON.behavior,
        cast_point: &[Ms(1000)],
        cast_range: &[500],
        cooldown: &[Ms(9000)],
        mana: &[0],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: KOBOLD_TASKMASTER_SPEED_AURA.key,
        behavior: KOBOLD_TASKMASTER_SPEED_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: CREEP_PIERCING.key,
        behavior: CREEP_PIERCING.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FOREST_TROLL_HIGH_PRIEST_HEAL.key,
        behavior: FOREST_TROLL_HIGH_PRIEST_HEAL.behavior,
        cast_point: &[Ms(500)],
        cast_range: &[350, 375, 400, 450],
        cooldown: &[Ms(10000), Ms(9000), Ms(8000), Ms(6000)],
        mana: &[60],
        target_team: Some(TargetTeam::Friendly),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FOREST_TROLL_HIGH_PRIEST_HEAL_AMP_AURA.key,
        behavior: FOREST_TROLL_HIGH_PRIEST_HEAL_AMP_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: GNOLL_ASSASSIN_ENVENOMED_WEAPON.key,
        behavior: GNOLL_ASSASSIN_ENVENOMED_WEAPON.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FEL_BEAST_HAUNT.key,
        behavior: FEL_BEAST_HAUNT.behavior,
        cast_point: &[Ms(0)],
        cast_range: &[600],
        cooldown: &[Ms(15000), Ms(13000), Ms(11000), Ms(7000)],
        mana: &[75],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: GHOST_FROST_ATTACK.key,
        behavior: GHOST_FROST_ATTACK.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: HARPY_SCOUT_TAKE_OFF.key,
        behavior: HARPY_SCOUT_TAKE_OFF.behavior,
        cast_point: &[Ms(1500)],
        cast_range: &[0],
        cooldown: &[Ms(10000)],
        mana: &[20],
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: HARPY_STORM_CHAIN_LIGHTNING.key,
        behavior: HARPY_STORM_CHAIN_LIGHTNING.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[900],
        cooldown: &[Ms(4000)],
        mana: &[60],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: MUDGOLEM_CLOAK_AURA.key,
        behavior: MUDGOLEM_CLOAK_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: CENTAUR_KHAN_WAR_STOMP.key,
        behavior: CENTAUR_KHAN_WAR_STOMP.behavior,
        cast_point: &[Ms(400)],
        cast_range: &[0],
        cooldown: &[Ms(12000)],
        mana: &[50],
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: GIANT_WOLF_INTIMIDATE.key,
        behavior: GIANT_WOLF_INTIMIDATE.behavior,
        cast_point: &[Ms(200)],
        cast_range: &[0],
        cooldown: &[Ms(16000)],
        mana: &[50],
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: ALPHA_WOLF_CRITICAL_STRIKE.key,
        behavior: ALPHA_WOLF_CRITICAL_STRIKE.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: ALPHA_WOLF_COMMAND_AURA.key,
        behavior: ALPHA_WOLF_COMMAND_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: SATYR_TRICKSTER_PURGE.key,
        behavior: SATYR_TRICKSTER_PURGE.behavior,
        cast_point: &[Ms(200)],
        cast_range: &[400, 450, 500, 600],
        cooldown: &[Ms(8000)],
        mana: &[120, 115, 110, 100],
        target_team: Some(TargetTeam::Both),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: SATYR_SOULSTEALER_MANA_BURN.key,
        behavior: SATYR_SOULSTEALER_MANA_BURN.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[600],
        cooldown: &[Ms(18000)],
        mana: &[50],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FOREST_TROLL_HIGH_PRIEST_MANA_AURA.key,
        behavior: FOREST_TROLL_HIGH_PRIEST_MANA_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: SATYR_HELLCALLER_SHOCKWAVE.key,
        behavior: SATYR_HELLCALLER_SHOCKWAVE.behavior,
        cast_point: &[Ms(500)],
        cast_range: &[700],
        cooldown: &[Ms(8000)],
        mana: &[100],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::CREEP),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: SATYR_HELLCALLER_UNHOLY_AURA.key,
        behavior: SATYR_HELLCALLER_UNHOLY_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: OGRE_BRUISER_OGRE_SMASH.key,
        behavior: OGRE_BRUISER_OGRE_SMASH.behavior,
        cast_point: &[Ms(2800)],
        cast_range: &[0],
        cooldown: &[Ms(12000)],
        mana: &[0],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: OGRE_MAGI_FROST_ARMOR.key,
        behavior: OGRE_MAGI_FROST_ARMOR.behavior,
        cast_point: &[Ms(560)],
        cast_range: &[800],
        cooldown: &[Ms(5000)],
        mana: &[40],
        target_team: Some(TargetTeam::Friendly),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: MUD_GOLEM_HURL_BIG_BOULDER.key,
        behavior: MUD_GOLEM_HURL_BIG_BOULDER.behavior,
        cast_point: &[Ms(1000)],
        cast_range: &[800],
        cooldown: &[Ms(15000)],
        mana: &[0],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: MUD_GOLEM_ROCK_DESTROY.key,
        behavior: MUD_GOLEM_ROCK_DESTROY.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: MUD_GOLEM_HURL_BOULDER.key,
        behavior: MUD_GOLEM_HURL_BOULDER.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[800],
        cooldown: &[Ms(30000)],
        mana: &[0],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::CREEP),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: CENTAUR_KHAN_ENDURANCE_AURA.key,
        behavior: CENTAUR_KHAN_ENDURANCE_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FURBOLG_ENRAGE_ATTACK_SPEED.key,
        behavior: FURBOLG_ENRAGE_ATTACK_SPEED.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.key,
        behavior: POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP.behavior,
        cast_point: &[Ms(400)],
        cast_range: &[0],
        cooldown: &[Ms(12000), Ms(11000), Ms(10000), Ms(9000)],
        mana: &[50],
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FURBOLG_ENRAGE_DAMAGE.key,
        behavior: FURBOLG_ENRAGE_DAMAGE.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: ENRAGED_WILDKIN_TORNADO.key,
        behavior: ENRAGED_WILDKIN_TORNADO.behavior,
        cast_point: &[Ms(400)],
        cast_range: &[500],
        channel: &[Ms(10000)],
        cooldown: &[Ms(40000), Ms(36000), Ms(32000), Ms(26000)],
        mana: &[100],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: ENRAGED_WILDKIN_HURRICANE.key,
        behavior: ENRAGED_WILDKIN_HURRICANE.behavior,
        cast_point: &[Ms(0)],
        cast_range: &[400, 500, 600, 750],
        cooldown: &[Ms(30000), Ms(28000), Ms(26000), Ms(22000)],
        mana: &[100],
        target_team: Some(TargetTeam::Both),
        target_types: T::HERO.and(T::CREEP),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: ENRAGED_WILDKIN_TOUGHNESS_AURA.key,
        behavior: ENRAGED_WILDKIN_TOUGHNESS_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: DARK_TROLL_WARLORD_ENSNARE.key,
        behavior: DARK_TROLL_WARLORD_ENSNARE.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[550, 625, 700, 825],
        cooldown: &[Ms(15000)],
        mana: &[75],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: DARK_TROLL_WARLORD_RAISE_DEAD.key,
        behavior: DARK_TROLL_WARLORD_RAISE_DEAD.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[0],
        cooldown: &[Ms(20000)],
        mana: &[50],
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: BOTA_ODOBENUS_SNOWBALL_SHOT.key,
        behavior: BOTA_ODOBENUS_SNOWBALL_SHOT.behavior,
        cast_point: &[Ms(200)],
        cast_range: &[575],
        cooldown: &[Ms(15000)],
        mana: &[100],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::CREEP),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA.key,
        behavior: BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: BOTA_BLACK_DRAGON_SEARING_SWOOP.key,
        behavior: BOTA_BLACK_DRAGON_SEARING_SWOOP.behavior,
        cast_point: &[Ms(600)],
        cast_range: &[1000],
        cooldown: &[Ms(15000)],
        mana: &[200],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: BLACK_DRAGON_SPLASH_ATTACK.key,
        behavior: BLACK_DRAGON_SPLASH_ATTACK.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: BLACK_DRAGON_DRAGONHIDE_AURA.key,
        behavior: BLACK_DRAGON_DRAGONHIDE_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: ANCIENT_ROCK_GOLEM_WEAKENING_AURA.key,
        behavior: ANCIENT_ROCK_GOLEM_WEAKENING_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: GRANITE_GOLEM_HP_AURA.key,
        behavior: GRANITE_GOLEM_HP_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: BIG_THUNDER_LIZARD_WARDRUMS_AURA.key,
        behavior: BIG_THUNDER_LIZARD_WARDRUMS_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: BIG_THUNDER_LIZARD_SLAM.key,
        behavior: BIG_THUNDER_LIZARD_SLAM.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[0],
        cooldown: &[Ms(15000)],
        mana: &[50],
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: BIG_THUNDER_LIZARD_FRENZY.key,
        behavior: BIG_THUNDER_LIZARD_FRENZY.behavior,
        cast_point: &[Ms(0)],
        cast_range: &[900],
        cooldown: &[Ms(8000)],
        mana: &[75],
        target_team: Some(TargetTeam::Friendly),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FROSTBITTEN_GOLEM_TIME_WARP_AURA.key,
        behavior: FROSTBITTEN_GOLEM_TIME_WARP_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: ICE_SHAMAN_INCENDIARY_BOMB.key,
        behavior: ICE_SHAMAN_INCENDIARY_BOMB.behavior,
        cast_point: &[Ms(350)],
        cast_range: &[700, 725, 750, 800],
        cooldown: &[Ms(30000)],
        mana: &[100, 95, 90, 80],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC).and(T::BUILDING),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: SPAWNLORD_AURA.key,
        behavior: SPAWNLORD_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: SPAWNLORD_MASTER_STOMP.key,
        behavior: SPAWNLORD_MASTER_STOMP.behavior,
        cast_point: &[Ms(400)],
        cast_range: &[0],
        cooldown: &[Ms(12000)],
        mana: &[100],
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: SPAWNLORD_MASTER_FREEZE.key,
        behavior: SPAWNLORD_MASTER_FREEZE.behavior,
        cast_range: &[150],
        cooldown: &[Ms(15000)],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        target_flags: F::MAGIC_IMMUNE_ENEMIES,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FROGMEN_RIVERBORN_AURA.key,
        behavior: FROGMEN_RIVERBORN_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FROGMEN_ARM_OF_THE_DEEP.key,
        behavior: FROGMEN_ARM_OF_THE_DEEP.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[275],
        cooldown: &[Ms(16000)],
        mana: &[40],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FROGMEN_TENDRILS_OF_THE_DEEP.key,
        behavior: FROGMEN_TENDRILS_OF_THE_DEEP.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[300],
        cooldown: &[Ms(18000)],
        mana: &[50],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FROGMEN_CONGREGATION_OF_THE_DEEP.key,
        behavior: FROGMEN_CONGREGATION_OF_THE_DEEP.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[0],
        cooldown: &[Ms(20000)],
        mana: &[70],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FROGMEN_WATER_BUBBLE_SMALL.key,
        behavior: FROGMEN_WATER_BUBBLE_SMALL.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[550],
        cooldown: &[Ms(16000)],
        mana: &[90],
        target_team: Some(TargetTeam::Friendly),
        target_types: T::HERO.and(T::BASIC),
        target_flags: F::NOT_MAGIC_IMMUNE_ALLIES,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FROGMEN_WATER_BUBBLE_MEDIUM.key,
        behavior: FROGMEN_WATER_BUBBLE_MEDIUM.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[550],
        cooldown: &[Ms(16000)],
        mana: &[100],
        target_team: Some(TargetTeam::Friendly),
        target_types: T::HERO.and(T::BASIC),
        target_flags: F::NOT_MAGIC_IMMUNE_ALLIES,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: FROGMEN_WATER_BUBBLE_LARGE.key,
        behavior: FROGMEN_WATER_BUBBLE_LARGE.behavior,
        cast_point: &[Ms(300)],
        cast_range: &[550],
        cooldown: &[Ms(16000)],
        mana: &[110],
        target_team: Some(TargetTeam::Friendly),
        target_types: T::HERO.and(T::BASIC),
        target_flags: F::NOT_MAGIC_IMMUNE_ALLIES,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: HILL_TROLL_RALLY.key,
        behavior: HILL_TROLL_RALLY.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: TORNADO_TEMPEST.key,
        behavior: TORNADO_TEMPEST.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: RADIGULL_EGGSTREMISM.key,
        behavior: RADIGULL_EGGSTREMISM.behavior,
        cast_point: &[Ms(400)],
        cast_range: &[400],
        cooldown: &[Ms(15000)],
        mana: &[75],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: ODOBENUS_BLIGHT.key,
        behavior: ODOBENUS_BLIGHT.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: EIMERMOLE_MINERS_AURA.key,
        behavior: EIMERMOLE_MINERS_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: EIMERMOLE_MINERS_SLAM.key,
        behavior: EIMERMOLE_MINERS_SLAM.behavior,
        cast_point: &[Ms(1000)],
        cast_range: &[0],
        cooldown: &[Ms(12000)],
        mana: &[50],
        target_team: Some(TargetTeam::Enemy),
        target_types: T::HERO.and(T::BASIC),
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: OGRE_SEAL_FLOP.key,
        behavior: OGRE_SEAL_FLOP.behavior,
        cast_point: &[Ms(600)],
        cast_range: &[0],
        cooldown: &[Ms(25000)],
        mana: &[25],
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: OGRE_SEAL_PUP_DISAPPROVAL_AURA.key,
        behavior: OGRE_SEAL_PUP_DISAPPROVAL_AURA.behavior,
        ..AbilityData::DEFAULT
    },
    AbilityData {
        key: NEUTRAL_GOLD_UPGRADE_ABILITY.key,
        behavior: NEUTRAL_GOLD_UPGRADE_ABILITY.behavior,
        ..AbilityData::DEFAULT
    },
];

/// Every neutral unit row above, in the registry's order.
pub(crate) const UNIT_ROWS: &[&NeutralUnitData] = &[
    &NPC_DOTA_NEUTRAL_KOBOLD,
    &NPC_DOTA_NEUTRAL_KOBOLD_TUNNELER,
    &NPC_DOTA_NEUTRAL_KOBOLD_TASKMASTER,
    &NPC_DOTA_NEUTRAL_FOREST_TROLL_BERSERKER,
    &NPC_DOTA_NEUTRAL_FOREST_TROLL_HIGH_PRIEST,
    &NPC_DOTA_NEUTRAL_GNOLL_ASSASSIN,
    &NPC_DOTA_NEUTRAL_FEL_BEAST,
    &NPC_DOTA_NEUTRAL_GHOST,
    &NPC_DOTA_NEUTRAL_HARPY_SCOUT,
    &NPC_DOTA_NEUTRAL_HARPY_STORM,
    &NPC_DOTA_NEUTRAL_CENTAUR_OUTRUNNER,
    &NPC_DOTA_NEUTRAL_CENTAUR_KHAN,
    &NPC_DOTA_NEUTRAL_GIANT_WOLF,
    &NPC_DOTA_NEUTRAL_ALPHA_WOLF,
    &NPC_DOTA_NEUTRAL_SATYR_TRICKSTER,
    &NPC_DOTA_NEUTRAL_SATYR_SOULSTEALER,
    &NPC_DOTA_NEUTRAL_SATYR_HELLCALLER,
    &NPC_DOTA_NEUTRAL_OGRE_MAULER,
    &NPC_DOTA_NEUTRAL_OGRE_MAGI,
    &NPC_DOTA_NEUTRAL_MUD_GOLEM,
    &NPC_DOTA_NEUTRAL_MUD_GOLEM_SPLIT,
    &NPC_DOTA_NEUTRAL_POLAR_FURBOLG_CHAMPION,
    &NPC_DOTA_NEUTRAL_POLAR_FURBOLG_URSA_WARRIOR,
    &NPC_DOTA_NEUTRAL_WILDKIN,
    &NPC_DOTA_NEUTRAL_ENRAGED_WILDKIN,
    &NPC_DOTA_NEUTRAL_DARK_TROLL,
    &NPC_DOTA_NEUTRAL_DARK_TROLL_WARLORD,
    &NPC_DOTA_NEUTRAL_WARPINE_RAIDER,
    &NPC_DOTA_NEUTRAL_BLACK_DRAKE,
    &NPC_DOTA_NEUTRAL_BLACK_DRAGON,
    &NPC_DOTA_NEUTRAL_ROCK_GOLEM,
    &NPC_DOTA_NEUTRAL_GRANITE_GOLEM,
    &NPC_DOTA_NEUTRAL_SMALL_THUNDER_LIZARD,
    &NPC_DOTA_NEUTRAL_BIG_THUNDER_LIZARD,
    &NPC_DOTA_NEUTRAL_FROSTBITTEN_GOLEM,
    &NPC_DOTA_NEUTRAL_ICE_SHAMAN,
    &NPC_DOTA_NEUTRAL_PROWLER_ACOLYTE,
    &NPC_DOTA_NEUTRAL_PROWLER_SHAMAN,
    &NPC_DOTA_NEUTRAL_TADPOLE,
    &NPC_DOTA_NEUTRAL_FROGLET,
    &NPC_DOTA_NEUTRAL_GROWN_FROG,
    &NPC_DOTA_NEUTRAL_ANCIENT_FROG,
    &NPC_DOTA_NEUTRAL_FROGLET_MAGE,
    &NPC_DOTA_NEUTRAL_GROWN_FROG_MAGE,
    &NPC_DOTA_NEUTRAL_ANCIENT_FROG_MAGE,
    &NPC_DOTA_DARK_TROLL_WARLORD_SKELETON_WARRIOR,
    &NPC_DOTA_ENRAGED_WILDKIN_TORNADO,
    &NPC_DOTA_NEUTRAL_RADIGULL,
    &NPC_DOTA_NEUTRAL_ODOBENUS_FOOTMAN,
    &NPC_DOTA_NEUTRAL_ODOBENUS_FROSTMAGE,
    &NPC_DOTA_NEUTRAL_EIMERMOLE,
    &NPC_DOTA_NEUTRAL_EIMERMOLE_FOREMAN,
    &NPC_DOTA_NEUTRAL_OGRE_SEAL,
    &NPC_DOTA_NEUTRAL_OGRE_SEAL_PUP,
    &NPC_DOTA_NEUTRAL_KOBOLD_TUNNELER_GOLD,
    &NPC_DOTA_NEUTRAL_GNOLL_ASSASSIN_GOLD,
    &NPC_DOTA_NEUTRAL_ALPHA_WOLF_GOLD,
    &NPC_DOTA_NEUTRAL_MUD_GOLEM_GOLD,
    &NPC_DOTA_NEUTRAL_ENRAGED_WILDKIN_GOLD,
    &NPC_DOTA_NEUTRAL_POLAR_FURBOLG_CHAMPION_GOLD,
];

/// Every neutral ability row above.
pub(crate) const ABILITY_ROWS: &[&ScriptData] = &[
    &KOBOLD_TUNNELER_PROSPECTING,
    &NEUTRAL_UPGRADE,
    &BOTA_KOBOLD_STEAL_WEAPON,
    &KOBOLD_TASKMASTER_SPEED_AURA,
    &CREEP_PIERCING,
    &FOREST_TROLL_HIGH_PRIEST_HEAL,
    &FOREST_TROLL_HIGH_PRIEST_HEAL_AMP_AURA,
    &GNOLL_ASSASSIN_ENVENOMED_WEAPON,
    &FEL_BEAST_HAUNT,
    &GHOST_FROST_ATTACK,
    &HARPY_SCOUT_TAKE_OFF,
    &HARPY_STORM_CHAIN_LIGHTNING,
    &MUDGOLEM_CLOAK_AURA,
    &CENTAUR_KHAN_WAR_STOMP,
    &GIANT_WOLF_INTIMIDATE,
    &ALPHA_WOLF_CRITICAL_STRIKE,
    &ALPHA_WOLF_COMMAND_AURA,
    &SATYR_TRICKSTER_PURGE,
    &SATYR_SOULSTEALER_MANA_BURN,
    &FOREST_TROLL_HIGH_PRIEST_MANA_AURA,
    &SATYR_HELLCALLER_SHOCKWAVE,
    &SATYR_HELLCALLER_UNHOLY_AURA,
    &OGRE_BRUISER_OGRE_SMASH,
    &OGRE_MAGI_FROST_ARMOR,
    &MUD_GOLEM_HURL_BIG_BOULDER,
    &MUD_GOLEM_ROCK_DESTROY,
    &MUD_GOLEM_HURL_BOULDER,
    &CENTAUR_KHAN_ENDURANCE_AURA,
    &FURBOLG_ENRAGE_ATTACK_SPEED,
    &POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP,
    &FURBOLG_ENRAGE_DAMAGE,
    &ENRAGED_WILDKIN_TORNADO,
    &ENRAGED_WILDKIN_HURRICANE,
    &ENRAGED_WILDKIN_TOUGHNESS_AURA,
    &DARK_TROLL_WARLORD_ENSNARE,
    &DARK_TROLL_WARLORD_RAISE_DEAD,
    &BOTA_ODOBENUS_SNOWBALL_SHOT,
    &BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA,
    &BOTA_BLACK_DRAGON_SEARING_SWOOP,
    &BLACK_DRAGON_SPLASH_ATTACK,
    &BLACK_DRAGON_DRAGONHIDE_AURA,
    &ANCIENT_ROCK_GOLEM_WEAKENING_AURA,
    &GRANITE_GOLEM_HP_AURA,
    &BIG_THUNDER_LIZARD_WARDRUMS_AURA,
    &BIG_THUNDER_LIZARD_SLAM,
    &BIG_THUNDER_LIZARD_FRENZY,
    &FROSTBITTEN_GOLEM_TIME_WARP_AURA,
    &ICE_SHAMAN_INCENDIARY_BOMB,
    &SPAWNLORD_AURA,
    &SPAWNLORD_MASTER_STOMP,
    &SPAWNLORD_MASTER_FREEZE,
    &FROGMEN_RIVERBORN_AURA,
    &FROGMEN_ARM_OF_THE_DEEP,
    &FROGMEN_TENDRILS_OF_THE_DEEP,
    &FROGMEN_CONGREGATION_OF_THE_DEEP,
    &FROGMEN_WATER_BUBBLE_SMALL,
    &FROGMEN_WATER_BUBBLE_MEDIUM,
    &FROGMEN_WATER_BUBBLE_LARGE,
    &HILL_TROLL_RALLY,
    &TORNADO_TEMPEST,
    &RADIGULL_EGGSTREMISM,
    &ODOBENUS_BLIGHT,
    &EIMERMOLE_MINERS_AURA,
    &EIMERMOLE_MINERS_SLAM,
    &OGRE_SEAL_FLOP,
    &OGRE_SEAL_PUP_DISAPPROVAL_AURA,
    &NEUTRAL_GOLD_UPGRADE_ABILITY,
    &RETIRED_BERSERKER_TROLL_BREAK,
    &RETIRED_KOBOLD_DISARM,
    &RETIRED_WARPINE_RAIDER_SEED_SHOT,
    &RETIRED_BLACK_DRAGON_FIREBALL,
];
