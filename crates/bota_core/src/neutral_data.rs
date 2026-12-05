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
    AbilityData, Behavior as B, Dec as D, Ms, NeutralUnitData, ScriptData, TargetFlags as F,
    TargetTeam, UnitAttack, UnitHull, UnitMovement, UnitTargets as T,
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

ability! { KOBOLD_TASKMASTER_SPEED_AURA = "kobold_taskmaster_speed_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("bonus_movement_speed", [12000, 13000, 14000, 16000]),
    ("radius", [1200000]),
}

ability! { CREEP_PIERCING = "creep_piercing", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("creep_damage_bonus", [50000]),
    ("hero_damage_penalty", [-50000]),
    ("heavy_damage_penalty", [-50000]),
    ("IsBreakable", [0]),
}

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

ability! { FOREST_TROLL_HIGH_PRIEST_HEAL_AMP_AURA = "forest_troll_high_priest_heal_amp_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("heal_amp", [15000]),
    ("radius", [1200000]),
}

ability! { GNOLL_ASSASSIN_ENVENOMED_WEAPON = "gnoll_assassin_envenomed_weapon", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("damage_per_second", [0, 20000, 40000, 80000]),
    ("non_hero_duration", [20000]),
    ("hero_duration", [2000]),
    ("regen_reduction", [75000, 80000, 85000, 90000]),
}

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

ability! { GHOST_FROST_ATTACK = "ghost_frost_attack", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("movespeed_slow", [-25000, -28000, -31000, -37000]),
    ("attackspeed_slow", [-25000, -28000, -31000, -37000]),
    ("duration", [1500]),
}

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

ability! { MUDGOLEM_CLOAK_AURA = "mudgolem_cloak_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("bonus_magical_armor", [10000, 12000, 14000, 16000]),
    ("bonus_magical_armor_creeps", [20000, 24000, 28000, 32000]),
    ("radius", [1200000]),
}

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

ability! { ALPHA_WOLF_CRITICAL_STRIKE = "alpha_wolf_critical_strike", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("crit_chance", [20000]),
    ("crit_mult", [200000, 225000, 250000, 300000]),
}

ability! { ALPHA_WOLF_COMMAND_AURA = "alpha_wolf_command_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("bonus_damage_pct", [20000]),
    ("radius", [1200000]),
}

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

ability! { FOREST_TROLL_HIGH_PRIEST_MANA_AURA = "forest_troll_high_priest_mana_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("IsBreakable", [1000]),
    ("mana_regen", [1750]),
    ("radius", [1200000]),
    ("allow_multiple", [0]),
}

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

ability! { SATYR_HELLCALLER_UNHOLY_AURA = "satyr_hellcaller_unholy_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("IsBreakable", [1000]),
    ("health_regen", [3000, 5000, 7000, 11000]),
    ("radius", [1200000]),
}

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

ability! { CENTAUR_KHAN_ENDURANCE_AURA = "centaur_khan_endurance_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("IsBreakable", [1000]),
    ("bonus_attack_speed", [15000, 18000, 21000, 27000]),
    ("radius", [1200000]),
}

ability! { FURBOLG_ENRAGE_ATTACK_SPEED = "furbolg_enrage_attack_speed", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("bonus_aspd", [120000]),
    ("duration", [5000]),
    ("radius", [700000]),
}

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

ability! { FURBOLG_ENRAGE_DAMAGE = "furbolg_enrage_damage", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("bonus_dmg_pct", [60000]),
    ("duration", [5000]),
    ("radius", [700000]),
}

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

ability! { ENRAGED_WILDKIN_TOUGHNESS_AURA = "enraged_wildkin_toughness_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("IsBreakable", [1000]),
    ("bonus_armor", [3000]),
    ("radius", [1200000]),
}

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

ability! { BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA = "black_drake_magic_amplification_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("spell_amp", [5000, 6000, 7000, 9000]),
    ("radius", [1200000]),
}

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

ability! { BLACK_DRAGON_SPLASH_ATTACK = "black_dragon_splash_attack", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("range", [250000]),
    ("damage_percent", [100000]),
}

ability! { BLACK_DRAGON_DRAGONHIDE_AURA = "black_dragon_dragonhide_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [3000]),
    ("IsBreakable", [1000]),
    ("bonus_armor", [3000]),
    ("radius", [1200000]),
}

ability! { ANCIENT_ROCK_GOLEM_WEAKENING_AURA = "ancient_rock_golem_weakening_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("armor_reduction", [3000, 4000, 5000, 6000]),
    ("radius", [1200000]),
}

ability! { GRANITE_GOLEM_HP_AURA = "granite_golem_hp_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("bonus_hp", [16000, 17000, 18000, 19000]),
    ("radius", [1200000]),
    ("IsBreakable", [0]),
}

ability! { BIG_THUNDER_LIZARD_WARDRUMS_AURA = "big_thunder_lizard_wardrums_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("IsBreakable", [1000]),
    ("speed_bonus", [25000]),
    ("accuracy", [40000, 43000, 46000, 51000]),
    ("radius", [1200000]),
}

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

ability! { FROSTBITTEN_GOLEM_TIME_WARP_AURA = "frostbitten_golem_time_warp_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("bonus_cdr", [8000, 9000, 10000, 11000]),
    ("radius", [1200000]),
}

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

ability! { SPAWNLORD_AURA = "spawnlord_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("lifesteal", [9000, 10000, 11000, 12000]),
    ("hp_regen", [9000, 10000, 11000, 12000]),
    ("radius", [1200000]),
}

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

ability! { FROGMEN_RIVERBORN_AURA = "frogmen_riverborn_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("AbilityCastAnimationSlot", [1000]),
    ("IsBreakable", [1000]),
    ("bonus_movement_speed", [10000, 12000, 14000, 16000]),
    ("bonus_outgoing_damage", [10000, 12000, 14000, 16000]),
    ("radius", [1200000]),
}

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

ability! { HILL_TROLL_RALLY = "hill_troll_rally", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("radius", [1200000]),
    ("damage_bonus", [2000]),
}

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

ability! { ODOBENUS_BLIGHT = "odobenus_blight", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("armor_reduction", [2000, 3000, 4000, 5000]),
    ("armor_reduction_duration", [4000]),
}

ability! { EIMERMOLE_MINERS_AURA = "eimermole_miners_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("AbilityCastAnimationSlot", [2000]),
    ("restoration_reduction", [20000]),
    ("radius", [1000000]),
}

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

ability! { OGRE_SEAL_PUP_DISAPPROVAL_AURA = "ogre_seal_pup_disapproval_aura", B::PASSIVE;
    ("MaxLevel", [1000]),
    ("IsBreakable", [1000]),
    ("movespeed_slow", [15000, 17000, 19000, 21000]),
    ("radius", [1200000]),
}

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
