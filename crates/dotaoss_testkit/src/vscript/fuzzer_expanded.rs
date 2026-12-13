//! Rich multi-hero, multi-step, real-attack, and mixed-unit/map-feature differential scenario
//! generators for `dotaoss_testkit::vscript::fuzzer`.
//!
//! All heroes use real `no_auto_attack` suppression (`disarmed = false`) so auto-attack,
//! on-hit, evasion/True Strike, reflection, and genuine Disarm interactions are tested cleanly
//! alongside 2v2/3v3/4v4/5v5 teamfight skirmishes, causal multi-hero chains, creeps, trees,
//! invisibility/Dust, and lethal-save mechanics.

use dotaoss_core::item_by_key;

use super::fuzzer::{
    FuzzConfig, FuzzRng, ItemAim, ability_cast_order, fuzz_offset, make_hero, offensive_item_order,
    self_item_order, short_hero,
};
use super::ir::{
    CheatOpIr, CheckpointIr, CreepTierIr, DamageKindIr, HeroSetupIr, LaneCreepKindIr,
    LearnedAbilityIr, OrderIr, ScenarioIr, SpawnUnitKindIr, StepIr, TeamIr, TreeSetupIr,
    UnitSetupIr,
};

const SKIRMISH_INITIATORS: &[(&str, &str, ItemAim)] = &[
    (
        "npc_dota_hero_tidehunter",
        "tidehunter_ravage",
        ItemAim::NoTarget,
    ),
    (
        "npc_dota_hero_magnataur",
        "magnataur_reverse_polarity",
        ItemAim::NoTarget,
    ),
    (
        "npc_dota_hero_earthshaker",
        "earthshaker_echo_slam",
        ItemAim::NoTarget,
    ),
    (
        "npc_dota_hero_axe",
        "axe_berserkers_call",
        ItemAim::NoTarget,
    ),
    (
        "npc_dota_hero_treant",
        "treant_overgrowth",
        ItemAim::NoTarget,
    ),
    ("npc_dota_hero_kunkka", "kunkka_ghostship", ItemAim::Point),
    ("npc_dota_hero_enigma", "enigma_black_hole", ItemAim::Point),
    ("npc_dota_hero_sven", "sven_warcry", ItemAim::NoTarget),
];

/// `(hero_key, ability_key, is_unit_ally_target)`
const SKIRMISH_SUPPORTS: &[(&str, &str, bool)] = &[
    ("npc_dota_hero_abaddon", "abaddon_aphotic_shield", true),
    ("npc_dota_hero_dazzle", "dazzle_shadow_wave", true),
    ("npc_dota_hero_omniknight", "omniknight_martyr", true),
    (
        "npc_dota_hero_omniknight",
        "omniknight_guardian_angel",
        false,
    ),
    ("npc_dota_hero_lich", "lich_frost_shield", true),
    ("npc_dota_hero_oracle", "oracle_false_promise", true),
    (
        "npc_dota_hero_legion_commander",
        "legion_commander_press_the_attack",
        true,
    ),
];

const SKIRMISH_AOE_CORES: &[(&str, &str, ItemAim)] = &[
    ("npc_dota_hero_lich", "lich_chain_frost", ItemAim::Enemy),
    (
        "npc_dota_hero_witch_doctor",
        "witch_doctor_paralyzing_cask",
        ItemAim::Enemy,
    ),
    ("npc_dota_hero_zuus", "zuus_arc_lightning", ItemAim::Enemy),
    (
        "npc_dota_hero_zuus",
        "zuus_thundergods_wrath",
        ItemAim::NoTarget,
    ),
    ("npc_dota_hero_jakiro", "jakiro_dual_breath", ItemAim::Point),
    ("npc_dota_hero_jakiro", "jakiro_ice_path", ItemAim::Point),
    ("npc_dota_hero_jakiro", "jakiro_macropyre", ItemAim::Point),
    (
        "npc_dota_hero_warlock",
        "warlock_fatal_bonds",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_disruptor",
        "disruptor_static_storm",
        ItemAim::Point,
    ),
    (
        "npc_dota_hero_crystal_maiden",
        "crystal_maiden_crystal_nova",
        ItemAim::Point,
    ),
    ("npc_dota_hero_lina", "lina_dragon_slave", ItemAim::Point),
];

const SKIRMISH_AURA_EXTRAS: &[(&str, Option<&str>)] = &[
    (
        "npc_dota_hero_abyssal_underlord",
        Some("abyssal_underlord_atrophy_aura"),
    ),
    (
        "npc_dota_hero_elder_titan",
        Some("elder_titan_natural_order"),
    ),
    (
        "npc_dota_hero_necrolyte",
        Some("necrolyte_heartstopper_aura"),
    ),
    (
        "npc_dota_hero_drow_ranger",
        Some("drow_ranger_marksmanship"),
    ),
    (
        "npc_dota_hero_vengefulspirit",
        Some("vengefulspirit_command_aura"),
    ),
    ("npc_dota_hero_rubick", Some("rubick_arcane_supremacy")),
    (
        "npc_dota_hero_dragon_knight",
        Some("dragon_knight_wyrms_wrath"),
    ),
    ("npc_dota_hero_centaur", Some("centaur_return")),
    ("npc_dota_hero_spectre", Some("spectre_dispersion")),
    ("npc_dota_hero_tidehunter", Some("tidehunter_kraken_shell")),
];

const TEAM_BUFF_ITEMS: &[&str] = &[
    "item_pipe",
    "item_crimson_guard",
    "item_guardian_greaves",
    "item_mekansm",
    "item_assault",
    "item_vladmir",
];

const TEAM_OFFENSE_ITEMS: &[(&str, ItemAim)] = &[
    ("item_shivas_guard", ItemAim::NoTarget),
    ("item_veil_of_discord", ItemAim::NoTarget),
    ("item_rod_of_atos", ItemAim::Enemy),
    ("item_orchid", ItemAim::Enemy),
    ("item_dagon_5", ItemAim::Enemy),
];

fn pick_distinct<'a, T, F>(
    rng: &mut FuzzRng,
    pool: &'a [T],
    used: &mut Vec<&'static str>,
    key_of: F,
) -> &'a T
where
    F: Fn(&T) -> &'static str,
{
    for _ in 0..16 {
        let cand = rng.pick(pool);
        let k = key_of(cand);
        if !used.contains(&k) {
            used.push(k);
            return cand;
        }
    }
    let cand = rng.pick(pool);
    used.push(key_of(cand));
    cand
}

fn max_rank_of(ability_key: &str) -> u8 {
    dotaoss_core::ABILITIES
        .iter()
        .find(|d| d.key == ability_key)
        .map_or(3, |d| d.max_level.max(1))
}

fn valid_item(key: &str) -> bool {
    item_by_key(key).is_some()
}

/// Family 13: Multi-hero teamfight skirmishes (2v2, 3v3, 4v4, 5v5) with overlapping team auras,
/// AoE/chain/ground-zone initiations, ally heals/saves/dispels, and multi-actor combat steps.
pub(super) fn build_teamfight_skirmish(
    index: usize,
    rng: &mut FuzzRng,
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let team_size = 2 + rng.range_usize(4); // 2v2, 3v3, 4v4, or 5v5
    let mut used_heroes: Vec<&'static str> = Vec::with_capacity(team_size * 2);

    let &(rad_init_hero, rad_init_ab, rad_init_aim) =
        pick_distinct(rng, SKIRMISH_INITIATORS, &mut used_heroes, |x| x.0);
    let &(rad_sup_hero, rad_sup_ab, rad_sup_targeted) =
        pick_distinct(rng, SKIRMISH_SUPPORTS, &mut used_heroes, |x| x.0);
    let &(dire_init_hero, dire_init_ab, dire_init_aim) =
        pick_distinct(rng, SKIRMISH_INITIATORS, &mut used_heroes, |x| x.0);
    let &(dire_sup_hero, dire_sup_ab, dire_sup_targeted) =
        pick_distinct(rng, SKIRMISH_SUPPORTS, &mut used_heroes, |x| x.0);

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_skirmish_{team_size}v{team_size}_{}_vs_{}",
        short_hero(rad_init_hero),
        short_hero(dire_init_hero)
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = fuzz_offset(0, 0);

    // Compact, non-overlapping skirmish geometry (all within 220..420u combat reach).
    let rad_coords: [(i32, i32); 5] = [
        (-40, 0),
        (-180, -140),
        (-160, 140),
        (-260, -260),
        (-260, 260),
    ];
    let dire_coords: [(i32, i32); 5] = [(180, 0), (320, -140), (300, 140), (400, -260), (400, 260)];

    let rad_buff_item = *rng.pick(TEAM_BUFF_ITEMS);
    let dire_buff_item = *rng.pick(TEAM_BUFF_ITEMS);
    let &(rad_off_item, rad_off_aim) = rng.pick(TEAM_OFFENSE_ITEMS);

    let mut heroes: Vec<HeroSetupIr> = Vec::with_capacity(team_size * 2);
    let mut all_ids: Vec<String> = Vec::with_capacity(team_size * 2);

    // Radiant 0: frontline initiator + aura item
    let mut r0 = make_hero(
        "rad_0",
        TeamIr::Radiant,
        rad_init_hero,
        20,
        fuzz_offset(rad_coords[0].0, rad_coords[0].1),
        0.0,
    );
    r0.abilities.push(LearnedAbilityIr {
        ability_key: rad_init_ab.to_string(),
        level: max_rank_of(rad_init_ab),
    });
    if valid_item(rad_buff_item) {
        r0.items.push(rad_buff_item.to_string());
    }
    r0.hp_pct = Some(85);
    all_ids.push("rad_0".into());
    heroes.push(r0);

    // Radiant 1: support saver + Lotus/Glimmer/Greaves
    let mut r1 = make_hero(
        "rad_1",
        TeamIr::Radiant,
        rad_sup_hero,
        18,
        fuzz_offset(rad_coords[1].0, rad_coords[1].1),
        0.0,
    );
    r1.abilities.push(LearnedAbilityIr {
        ability_key: rad_sup_ab.to_string(),
        level: max_rank_of(rad_sup_ab),
    });
    r1.items.push("item_glimmer_cape".to_string());
    r1.hp_pct = Some(85);
    all_ids.push("rad_1".into());
    heroes.push(r1);

    // Optional Radiant 2 (3v3+): AoE / chain core
    let mut rad_core_cast: Option<(String, String, ItemAim)> = None;
    if team_size >= 3 {
        let &(h, ab, aim) = pick_distinct(rng, SKIRMISH_AOE_CORES, &mut used_heroes, |x| x.0);
        let mut r2 = make_hero(
            "rad_2",
            TeamIr::Radiant,
            h,
            20,
            fuzz_offset(rad_coords[2].0, rad_coords[2].1),
            0.0,
        );
        r2.abilities.push(LearnedAbilityIr {
            ability_key: ab.to_string(),
            level: max_rank_of(ab),
        });
        if valid_item(rad_off_item) {
            r2.items.push(rad_off_item.to_string());
        }
        all_ids.push("rad_2".into());
        heroes.push(r2);
        rad_core_cast = Some(("rad_2".to_string(), ab.to_string(), aim));
    }

    // Optional Radiant 3..4 (4v4 / 5v5): aura/passive allies
    for (slot, &(dx, dy)) in rad_coords.iter().enumerate().take(team_size).skip(3) {
        let &(h, aura_ab) = pick_distinct(rng, SKIRMISH_AURA_EXTRAS, &mut used_heroes, |x| x.0);
        let id = format!("rad_{slot}");
        let mut rh = make_hero(&id, TeamIr::Radiant, h, 18, fuzz_offset(dx, dy), 0.0);
        if let Some(ab) = aura_ab {
            rh.abilities.push(LearnedAbilityIr {
                ability_key: ab.to_string(),
                level: max_rank_of(ab),
            });
        }
        if slot == 3 && valid_item("item_vladmir") {
            rh.items.push("item_vladmir".to_string());
        }
        all_ids.push(id);
        heroes.push(rh);
    }

    // Dire 0: frontline initiator + aura item
    let mut d0 = make_hero(
        "dire_0",
        TeamIr::Dire,
        dire_init_hero,
        20,
        fuzz_offset(dire_coords[0].0, dire_coords[0].1),
        180.0,
    );
    d0.abilities.push(LearnedAbilityIr {
        ability_key: dire_init_ab.to_string(),
        level: max_rank_of(dire_init_ab),
    });
    if valid_item(dire_buff_item) {
        d0.items.push(dire_buff_item.to_string());
    }
    d0.hp_pct = Some(85);
    all_ids.push("dire_0".into());
    heroes.push(d0);

    // Dire 1: support saver
    let mut d1 = make_hero(
        "dire_1",
        TeamIr::Dire,
        dire_sup_hero,
        18,
        fuzz_offset(dire_coords[1].0, dire_coords[1].1),
        180.0,
    );
    d1.abilities.push(LearnedAbilityIr {
        ability_key: dire_sup_ab.to_string(),
        level: max_rank_of(dire_sup_ab),
    });
    d1.items.push("item_lotus_orb".to_string());
    d1.hp_pct = Some(85);
    all_ids.push("dire_1".into());
    heroes.push(d1);

    // Optional Dire 2 (3v3+): AoE / chain core
    let mut dire_core_cast: Option<(String, String, ItemAim)> = None;
    if team_size >= 3 {
        let &(h, ab, aim) = pick_distinct(rng, SKIRMISH_AOE_CORES, &mut used_heroes, |x| x.0);
        let mut d2 = make_hero(
            "dire_2",
            TeamIr::Dire,
            h,
            20,
            fuzz_offset(dire_coords[2].0, dire_coords[2].1),
            180.0,
        );
        d2.abilities.push(LearnedAbilityIr {
            ability_key: ab.to_string(),
            level: max_rank_of(ab),
        });
        all_ids.push("dire_2".into());
        heroes.push(d2);
        dire_core_cast = Some(("dire_2".to_string(), ab.to_string(), aim));
    }

    // Optional Dire 3..4 (4v4 / 5v5): aura/passive enemies
    for (slot, &(dx, dy)) in dire_coords.iter().enumerate().take(team_size).skip(3) {
        let &(h, aura_ab) = pick_distinct(rng, SKIRMISH_AURA_EXTRAS, &mut used_heroes, |x| x.0);
        let id = format!("dire_{slot}");
        let mut dh = make_hero(&id, TeamIr::Dire, h, 18, fuzz_offset(dx, dy), 180.0);
        if let Some(ab) = aura_ab {
            dh.abilities.push(LearnedAbilityIr {
                ability_key: ab.to_string(),
                level: max_rank_of(ab),
            });
        }
        if slot == 3 && valid_item("item_assault") {
            dh.items.push("item_assault".to_string());
        }
        all_ids.push(id);
        heroes.push(dh);
    }

    sc.setup.heroes = heroes;
    let rad_front = fuzz_offset(rad_coords[0].0, rad_coords[0].1);
    let dire_front = fuzz_offset(dire_coords[0].0, dire_coords[0].1);

    // Step 1: Let overlapping auras settle, then fire team defensive actives.
    sc.steps.push(StepIr::AdvanceTicks { ticks: 6 });
    if matches!(
        rad_buff_item,
        "item_pipe" | "item_crimson_guard" | "item_guardian_greaves" | "item_mekansm"
    ) {
        sc.steps.push(StepIr::Order {
            actor: "rad_0".into(),
            order: OrderIr::UseItemNoTarget {
                item_key: rad_buff_item.to_string(),
            },
            expect_rejected: None,
        });
    }
    if matches!(
        dire_buff_item,
        "item_pipe" | "item_crimson_guard" | "item_guardian_greaves" | "item_mekansm"
    ) {
        sc.steps.push(StepIr::Order {
            actor: "dire_0".into(),
            order: OrderIr::UseItemNoTarget {
                item_key: dire_buff_item.to_string(),
            },
            expect_rejected: None,
        });
    }
    sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "skirmish_opening".into(),
        capture_actors: all_ids.clone(),
        assertions: Vec::new(),
    }));

    // Step 2: Dire initiates with AoE/stun + Dire core chain/AoE.
    sc.steps.push(StepIr::Order {
        actor: "dire_0".into(),
        order: ability_cast_order(dire_init_ab, dire_init_aim, "rad_0", rad_front),
        expect_rejected: None,
    });
    if let Some((actor, ab, aim)) = dire_core_cast {
        sc.steps.push(StepIr::Order {
            actor,
            order: ability_cast_order(&ab, aim, "rad_0", rad_front),
            expect_rejected: None,
        });
    }
    sc.steps.push(StepIr::AdvanceTicks { ticks: 18 });

    // Step 3: Radiant support saves/dispels `rad_0`, Radiant core + initiator counter-engage!
    sc.steps.push(StepIr::Order {
        actor: "rad_1".into(),
        order: if rad_sup_targeted {
            OrderIr::CastTarget {
                ability_key: rad_sup_ab.to_string(),
                target: "rad_0".into(),
            }
        } else {
            OrderIr::CastNoTarget {
                ability_key: rad_sup_ab.to_string(),
            }
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::Order {
        actor: "dire_1".into(),
        order: if dire_sup_targeted {
            OrderIr::CastTarget {
                ability_key: dire_sup_ab.to_string(),
                target: "dire_0".into(),
            }
        } else {
            OrderIr::CastNoTarget {
                ability_key: dire_sup_ab.to_string(),
            }
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 12 });

    // Step 4: Counter-initiation & offensive item.
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: ability_cast_order(rad_init_ab, rad_init_aim, "dire_0", dire_front),
        expect_rejected: None,
    });
    if let Some((actor, ab, aim)) = rad_core_cast {
        if valid_item(rad_off_item) {
            sc.steps.push(StepIr::Order {
                actor: actor.clone(),
                order: offensive_item_order(rad_off_item, rad_off_aim, "dire_0", dire_front),
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
        }
        sc.steps.push(StepIr::Order {
            actor,
            order: ability_cast_order(&ab, aim, "dire_0", dire_front),
            expect_rejected: None,
        });
    }
    sc.steps.push(StepIr::AdvanceTicks { ticks: 40 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "skirmish_climax".into(),
        capture_actors: all_ids,
        assertions: Vec::new(),
    }));
    sc
}

/// Family 14: Multi-step causal combat chains (4–6 interleaved orders across 3–4 heroes):
///   - Mode 0: Ally buff/barrier -> Enemy Blink + CC/Silence/Break -> Ally Strong Dispel/Save -> BKB counter-cast
///   - Mode 1: Grimstroke Soulbind + doubled targeted spells OR 3-enemy chain bounce (Chain Frost / Cask / Arc Lightning)
///   - Mode 2: Refresher Orb double-cast into Lotus Orb / BKB counter-reaction
pub(super) fn build_causal_combat_chain(
    index: usize,
    rng: &mut FuzzRng,
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let mode = rng.range_usize(3);
    match mode {
        0 => build_chain_blink_save_counter(index, rng, cfg),
        1 => build_chain_soulbind_or_bounce(index, rng, cfg),
        _ => build_chain_refresher_counter(index, rng, cfg),
    }
}

fn build_chain_blink_save_counter(index: usize, rng: &mut FuzzRng, cfg: &FuzzConfig) -> ScenarioIr {
    let pre_buffs = [
        "item_pavise",
        "item_solar_crest",
        "item_lotus_orb",
        "item_glimmer_cape",
    ];
    let pre_buff = *rng.pick(&pre_buffs);

    let initiators: &[(&str, &str, ItemAim)] = &[
        ("npc_dota_hero_sven", "sven_storm_bolt", ItemAim::Enemy),
        ("npc_dota_hero_lion", "lion_voodoo", ItemAim::Enemy),
        (
            "npc_dota_hero_crystal_maiden",
            "crystal_maiden_frostbite",
            ItemAim::Enemy,
        ),
        ("npc_dota_hero_viper", "viper_viper_strike", ItemAim::Enemy),
        (
            "npc_dota_hero_skywrath_mage",
            "skywrath_mage_ancient_seal",
            ItemAim::Enemy,
        ),
    ];
    let &(init_hero, init_ab, init_aim) = rng.pick(initiators);

    let savers: &[(&str, &str, bool)] = &[
        ("npc_dota_hero_abaddon", "abaddon_aphotic_shield", true),
        (
            "npc_dota_hero_legion_commander",
            "legion_commander_press_the_attack",
            true,
        ),
        ("npc_dota_hero_oracle", "oracle_false_promise", true),
        ("npc_dota_hero_omniknight", "omniknight_martyr", true),
    ];
    let &(save_hero, save_ab, _) = rng.pick(savers);

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_causal_save_{}_vs_{}",
        short_hero(save_hero),
        short_hero(init_hero)
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = fuzz_offset(0, 0);

    let mut core = make_hero(
        "rad_0",
        TeamIr::Radiant,
        "npc_dota_hero_lina",
        20,
        fuzz_offset(0, 0),
        0.0,
    );
    core.abilities.push(LearnedAbilityIr {
        ability_key: "lina_dragon_slave".into(),
        level: 4,
    });
    core.items.push("item_black_king_bar".into());

    let mut support = make_hero(
        "rad_1",
        TeamIr::Radiant,
        save_hero,
        18,
        fuzz_offset(-180, 120),
        0.0,
    );
    support.abilities.push(LearnedAbilityIr {
        ability_key: save_ab.to_string(),
        level: max_rank_of(save_ab),
    });
    support.items.push(pre_buff.to_string());
    if rng.chance(50) {
        support.items.push("item_force_staff".into());
    }

    let mut initiator = make_hero(
        "dire_0",
        TeamIr::Dire,
        init_hero,
        20,
        fuzz_offset(540, 0),
        180.0,
    );
    initiator.abilities.push(LearnedAbilityIr {
        ability_key: init_ab.to_string(),
        level: max_rank_of(init_ab),
    });
    initiator.items.push("item_blink".into());
    initiator.items.push("item_orchid".into());

    let mut followup = make_hero(
        "dire_1",
        TeamIr::Dire,
        "npc_dota_hero_ogre_magi",
        18,
        fuzz_offset(320, -140),
        180.0,
    );
    followup.abilities.push(LearnedAbilityIr {
        ability_key: "ogre_magi_fireblast".into(),
        level: 4,
    });

    sc.setup.heroes = vec![core, support, initiator, followup];
    let all = vec![
        "rad_0".into(),
        "rad_1".into(),
        "dire_0".into(),
        "dire_1".into(),
    ];

    // Step 1: Support pre-buffs core.
    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    sc.steps.push(StepIr::Order {
        actor: "rad_1".into(),
        order: OrderIr::UseItemTarget {
            item_key: pre_buff.to_string(),
            target: "rad_0".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });

    // Step 2: Enemy initiator Blinks in + casts Orchid + hero disable!
    sc.steps.push(StepIr::Order {
        actor: "dire_0".into(),
        order: OrderIr::UseItemPoint {
            item_key: "item_blink".into(),
            pos: fuzz_offset(180, 0),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
    sc.steps.push(StepIr::Order {
        actor: "dire_0".into(),
        order: OrderIr::UseItemTarget {
            item_key: "item_orchid".into(),
            target: "rad_0".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
    sc.steps.push(StepIr::Order {
        actor: "dire_0".into(),
        order: ability_cast_order(init_ab, init_aim, "rad_0", fuzz_offset(0, 0)),
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 22 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_engage".into(),
        capture_actors: all.clone(),
        assertions: Vec::new(),
    }));

    // Step 3: Ally support applies Strong Dispel / Save while Dire follow-up nukes.
    sc.steps.push(StepIr::Order {
        actor: "rad_1".into(),
        order: OrderIr::CastTarget {
            ability_key: save_ab.to_string(),
            target: "rad_0".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::Order {
        actor: "dire_1".into(),
        order: OrderIr::CastTarget {
            ability_key: "ogre_magi_fireblast".into(),
            target: "rad_0".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 20 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_save".into(),
        capture_actors: all.clone(),
        assertions: Vec::new(),
    }));

    // Step 4: Saved core pops BKB and counter-casts Dragon Slave!
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::UseItemNoTarget {
            item_key: "item_black_king_bar".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::CastPoint {
            ability_key: "lina_dragon_slave".into(),
            pos: fuzz_offset(180, 0),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 30 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_counter".into(),
        capture_actors: all,
        assertions: Vec::new(),
    }));
    sc
}

fn build_chain_soulbind_or_bounce(index: usize, rng: &mut FuzzRng, cfg: &FuzzConfig) -> ScenarioIr {
    if rng.chance(55) {
        // Grimstroke Soulbind + single-target ally spell doubled onto both bound enemies!
        let followups: &[(&str, &str)] = &[
            ("npc_dota_hero_lion", "lion_voodoo"),
            ("npc_dota_hero_sven", "sven_storm_bolt"),
            ("npc_dota_hero_ogre_magi", "ogre_magi_fireblast"),
            ("npc_dota_hero_lina", "lina_laguna_blade"),
            ("npc_dota_hero_doom_bringer", "doom_bringer_doom"),
            ("npc_dota_hero_bane", "bane_fiends_grip"),
        ];
        let &(ally_hero, ally_ab) = rng.pick(followups);
        let mut sc = ScenarioIr::new(format!(
            "fuzz_{index:04}_soulbind_{}",
            short_hero(ally_hero)
        ));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = fuzz_offset(0, 0);

        let mut grim = make_hero(
            "rad_0",
            TeamIr::Radiant,
            "npc_dota_hero_grimstroke",
            20,
            fuzz_offset(0, 0),
            0.0,
        );
        grim.abilities.push(LearnedAbilityIr {
            ability_key: "grimstroke_soul_chain".into(),
            level: 3,
        });

        let mut ally = make_hero(
            "rad_1",
            TeamIr::Radiant,
            ally_hero,
            20,
            fuzz_offset(-80, 140),
            0.0,
        );
        ally.abilities.push(LearnedAbilityIr {
            ability_key: ally_ab.to_string(),
            level: max_rank_of(ally_ab),
        });

        let d0 = make_hero(
            "dire_0",
            TeamIr::Dire,
            "npc_dota_hero_axe",
            18,
            fuzz_offset(260, 0),
            180.0,
        );
        let d1 = make_hero(
            "dire_1",
            TeamIr::Dire,
            "npc_dota_hero_pudge",
            18,
            fuzz_offset(260, 170),
            180.0,
        );
        sc.setup.heroes = vec![grim, ally, d0, d1];
        let all = vec![
            "rad_0".into(),
            "rad_1".into(),
            "dire_0".into(),
            "dire_1".into(),
        ];

        sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
        sc.steps.push(StepIr::Order {
            actor: "rad_0".into(),
            order: OrderIr::CastTarget {
                ability_key: "grimstroke_soul_chain".into(),
                target: "dire_0".into(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 12 });
        sc.steps.push(StepIr::Order {
            actor: "rad_1".into(),
            order: OrderIr::CastTarget {
                ability_key: ally_ab.to_string(),
                target: "dire_0".into(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 35 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_soulbind".into(),
            capture_actors: all,
            assertions: Vec::new(),
        }));
        sc
    } else {
        // Multi-bounce chain spell into 3 clustered enemies (1v3)!
        let chains: &[(&str, &str)] = &[
            ("npc_dota_hero_lich", "lich_chain_frost"),
            ("npc_dota_hero_witch_doctor", "witch_doctor_paralyzing_cask"),
            ("npc_dota_hero_zuus", "zuus_arc_lightning"),
        ];
        let &(hero, ab) = rng.pick(chains);
        let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_bounce_{ab}"));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = fuzz_offset(0, 0);

        let mut c = make_hero("rad_0", TeamIr::Radiant, hero, 20, fuzz_offset(0, 0), 0.0);
        c.abilities.push(LearnedAbilityIr {
            ability_key: ab.to_string(),
            level: max_rank_of(ab),
        });
        let d0 = make_hero(
            "dire_0",
            TeamIr::Dire,
            "npc_dota_hero_axe",
            18,
            fuzz_offset(260, 0),
            180.0,
        );
        let d1 = make_hero(
            "dire_1",
            TeamIr::Dire,
            "npc_dota_hero_pudge",
            18,
            fuzz_offset(360, 140),
            180.0,
        );
        let d2 = make_hero(
            "dire_2",
            TeamIr::Dire,
            "npc_dota_hero_centaur",
            18,
            fuzz_offset(360, -140),
            180.0,
        );
        sc.setup.heroes = vec![c, d0, d1, d2];

        sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
        sc.steps.push(StepIr::Order {
            actor: "rad_0".into(),
            order: OrderIr::CastTarget {
                ability_key: ab.to_string(),
                target: "dire_0".into(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 65 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_bounces".into(),
            capture_actors: vec![
                "rad_0".into(),
                "dire_0".into(),
                "dire_1".into(),
                "dire_2".into(),
            ],
            assertions: Vec::new(),
        }));
        sc
    }
}

fn build_chain_refresher_counter(index: usize, rng: &mut FuzzRng, cfg: &FuzzConfig) -> ScenarioIr {
    let spells: &[(&str, &str, ItemAim)] = &[
        ("npc_dota_hero_sven", "sven_storm_bolt", ItemAim::Enemy),
        ("npc_dota_hero_lina", "lina_laguna_blade", ItemAim::Enemy),
        ("npc_dota_hero_lion", "lion_voodoo", ItemAim::Enemy),
        (
            "npc_dota_hero_tidehunter",
            "tidehunter_ravage",
            ItemAim::NoTarget,
        ),
        (
            "npc_dota_hero_magnataur",
            "magnataur_reverse_polarity",
            ItemAim::NoTarget,
        ),
    ];
    let &(hero, ab, aim) = rng.pick(spells);
    let def_item = if aim == ItemAim::Enemy {
        "item_lotus_orb"
    } else {
        "item_black_king_bar"
    };

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_refresher_{}_{}",
        short_hero(hero),
        def_item.trim_start_matches("item_")
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = fuzz_offset(0, 0);

    let mut c = make_hero("rad_0", TeamIr::Radiant, hero, 25, fuzz_offset(0, 0), 0.0);
    c.abilities.push(LearnedAbilityIr {
        ability_key: ab.to_string(),
        level: max_rank_of(ab),
    });
    c.items.push("item_refresher".into());

    let mut d0 = make_hero(
        "dire_0",
        TeamIr::Dire,
        "npc_dota_hero_pudge",
        22,
        fuzz_offset(260, 0),
        180.0,
    );
    d0.items.push(def_item.to_string());
    let d1 = make_hero(
        "dire_1",
        TeamIr::Dire,
        "npc_dota_hero_centaur",
        20,
        fuzz_offset(320, 150),
        180.0,
    );
    sc.setup.heroes = vec![c, d0, d1];
    let all = vec!["rad_0".into(), "dire_0".into(), "dire_1".into()];

    // Cast 1 -> wait -> target activates Lotus / BKB -> Refresher -> Cast 2!
    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: ability_cast_order(ab, aim, "dire_0", fuzz_offset(260, 0)),
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 25 });
    sc.steps.push(StepIr::Cheat {
        op: CheatOpIr::Dispel {
            actor: "dire_0".into(),
            strong: true,
            buffs: false,
        },
    });
    sc.steps.push(StepIr::Order {
        actor: "dire_0".into(),
        order: self_item_order(def_item, "dire_0"),
        expect_rejected: None,
    });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::UseItemNoTarget {
            item_key: "item_refresher".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 6 });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: ability_cast_order(ab, aim, "dire_0", fuzz_offset(260, 0)),
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 35 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_refresher_combo".into(),
        capture_actors: all,
        assertions: Vec::new(),
    }));
    sc
}

/// Family 15: Real auto-attack & on-hit combat (unlocked by eliminating `.disarmed()`!):
///   - Mode 0: Deterministic on-hit modifiers, Cleave splash, Lifesteal, Crimson Guard / Pavise block
///   - Mode 1: 100% Evasion (Windrun) vs 100% True Strike (Bloodthorn)
///   - Mode 2: Physical reflection & on-hit retaliation (Blade Mail / Centaur Return / Bristleback / Dispersion / Corrosive Skin / Spiked Carapace)
///   - Mode 3: Real Disarm interrupting an active attack order (Halberd / Fate's Edict / Inner Fire / Decrepify / Ghost / E-Blade)
pub(super) fn build_attack_combat(index: usize, rng: &mut FuzzRng, cfg: &FuzzConfig) -> ScenarioIr {
    let mode = rng.range_usize(4);
    match mode {
        0 => build_attack_onhit_cleave(index, rng, cfg),
        1 => build_attack_evasion_truestrike(index, rng, cfg),
        2 => build_attack_reflection(index, rng, cfg),
        _ => build_attack_real_disarm(index, rng, cfg),
    }
}

fn build_attack_onhit_cleave(index: usize, rng: &mut FuzzRng, cfg: &FuzzConfig) -> ScenarioIr {
    let onhit_items = [
        "item_desolator",
        "item_skadi",
        "item_diffusal_blade",
        "item_mage_slayer",
        "item_bfury",
        "item_satanic",
    ];
    let atk_item = *rng.pick(&onhit_items);
    let def_items = ["item_crimson_guard", "item_pavise", "item_shivas_guard"];
    let def_item = *rng.pick(&def_items);

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_attack_{}_vs_{}",
        atk_item.trim_start_matches("item_"),
        def_item.trim_start_matches("item_")
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = fuzz_offset(0, 0);

    let mut attacker = make_hero(
        "rad_0",
        TeamIr::Radiant,
        "npc_dota_hero_sven",
        20,
        fuzz_offset(0, 0),
        0.0,
    );
    attacker.abilities.push(LearnedAbilityIr {
        ability_key: "sven_great_cleave".into(),
        level: 4,
    });
    attacker.items.push(atk_item.to_string());
    attacker.items.push("item_hyperstone".into());
    attacker.hp_pct = Some(75);

    let mut front = make_hero(
        "dire_0",
        TeamIr::Dire,
        "npc_dota_hero_pudge",
        20,
        fuzz_offset(140, 0),
        180.0,
    );
    front.items.push(def_item.to_string());
    let back = make_hero(
        "dire_1",
        TeamIr::Dire,
        "npc_dota_hero_axe",
        18,
        fuzz_offset(250, 0),
        180.0,
    );

    sc.setup.heroes = vec![attacker, front, back];
    let all = vec!["rad_0".into(), "dire_0".into(), "dire_1".into()];

    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    if atk_item == "item_satanic" {
        sc.steps.push(StepIr::Order {
            actor: "rad_0".into(),
            order: OrderIr::UseItemNoTarget {
                item_key: "item_satanic".into(),
            },
            expect_rejected: None,
        });
    }
    sc.steps.push(StepIr::Order {
        actor: "dire_0".into(),
        order: self_item_order(def_item, "dire_0"),
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::AttackUnit {
            target: "dire_0".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 48 });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::Stop,
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_attacks".into(),
        capture_actors: all,
        assertions: Vec::new(),
    }));
    sc
}

fn build_attack_evasion_truestrike(
    index: usize,
    _rng: &mut FuzzRng,
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_evasion_windrun_vs_bloodthorn"));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = fuzz_offset(0, 0);

    let mut atk = make_hero(
        "rad_0",
        TeamIr::Radiant,
        "npc_dota_hero_sven",
        20,
        fuzz_offset(0, 0),
        0.0,
    );
    atk.items.push("item_hyperstone".into());
    atk.items.push("item_bloodthorn".into());

    let mut wr = make_hero(
        "dire_0",
        TeamIr::Dire,
        "npc_dota_hero_windrunner",
        20,
        fuzz_offset(140, 0),
        180.0,
    );
    wr.abilities.push(LearnedAbilityIr {
        ability_key: "windrunner_windrun".into(),
        level: 4,
    });
    sc.setup.heroes = vec![atk, wr];
    let all = vec!["rad_0".into(), "dire_0".into()];

    // Phase 1: Windrun grants 100% physical evasion -> Sven attacks miss completely.
    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    sc.steps.push(StepIr::Order {
        actor: "dire_0".into(),
        order: OrderIr::CastNoTarget {
            ability_key: "windrunner_windrun".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::AttackUnit {
            target: "dire_0".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 36 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "during_evasion".into(),
        capture_actors: all.clone(),
        assertions: Vec::new(),
    }));

    // Phase 2: Bloodthorn grants 100% True Strike -> Sven attacks land through Windrun!
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::UseItemTarget {
            item_key: "item_bloodthorn".into(),
            target: "dire_0".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::AttackUnit {
            target: "dire_0".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 42 });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::Stop,
        expect_rejected: None,
    });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "with_truestrike".into(),
        capture_actors: all,
        assertions: Vec::new(),
    }));
    sc
}

fn build_attack_reflection(index: usize, rng: &mut FuzzRng, cfg: &FuzzConfig) -> ScenarioIr {
    let mode = rng.range_usize(5);
    let (tag, def_hero, def_ab, use_active_item, def_facing) = match mode {
        0 => ("blade_mail", "npc_dota_hero_axe", None, true, 180.0),
        1 => (
            "centaur_return",
            "npc_dota_hero_centaur",
            Some("centaur_return"),
            false,
            180.0,
        ),
        2 => (
            "bristle_back",
            "npc_dota_hero_bristleback",
            Some("bristleback_bristleback"),
            false,
            0.0, // facing east = back turned to attacker at west!
        ),
        3 => (
            "dispersion",
            "npc_dota_hero_spectre",
            Some("spectre_dispersion"),
            false,
            180.0,
        ),
        _ => (
            "corrosive_skin",
            "npc_dota_hero_viper",
            Some("viper_corrosive_skin"),
            false,
            180.0,
        ),
    };

    let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_reflect_{tag}"));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = fuzz_offset(0, 0);

    let mut atk = make_hero(
        "rad_0",
        TeamIr::Radiant,
        "npc_dota_hero_sven",
        20,
        fuzz_offset(0, 0),
        0.0,
    );
    atk.items.push("item_hyperstone".into());

    let mut def = make_hero(
        "dire_0",
        TeamIr::Dire,
        def_hero,
        20,
        fuzz_offset(140, 0),
        def_facing,
    );
    if let Some(ab) = def_ab {
        def.abilities.push(LearnedAbilityIr {
            ability_key: ab.to_string(),
            level: max_rank_of(ab),
        });
    }
    if use_active_item {
        def.items.push("item_blade_mail".into());
    }
    sc.setup.heroes = vec![atk, def];
    let all = vec!["rad_0".into(), "dire_0".into()];

    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    if use_active_item {
        sc.steps.push(StepIr::Order {
            actor: "dire_0".into(),
            order: OrderIr::UseItemNoTarget {
                item_key: "item_blade_mail".into(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
    }
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::AttackUnit {
            target: "dire_0".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 45 });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::Stop,
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_reflection".into(),
        capture_actors: all,
        assertions: Vec::new(),
    }));
    sc
}

fn build_attack_real_disarm(index: usize, rng: &mut FuzzRng, cfg: &FuzzConfig) -> ScenarioIr {
    let mode = rng.range_usize(5);
    let (tag, def_hero, def_ab, def_item, aim) = match mode {
        0 => (
            "halberd",
            "npc_dota_hero_axe",
            None,
            Some("item_heavens_halberd"),
            ItemAim::Enemy,
        ),
        1 => (
            "fates_edict",
            "npc_dota_hero_oracle",
            Some("oracle_fates_edict"),
            None,
            ItemAim::Enemy,
        ),
        2 => (
            "inner_fire",
            "npc_dota_hero_huskar",
            Some("huskar_inner_fire"),
            None,
            ItemAim::NoTarget,
        ),
        3 => (
            "decrepify",
            "npc_dota_hero_pugna",
            Some("pugna_decrepify"),
            None,
            ItemAim::Enemy,
        ),
        _ => (
            "ghost_scepter",
            "npc_dota_hero_pudge",
            None,
            Some("item_ghost"),
            ItemAim::NoTarget,
        ),
    };

    let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_real_disarm_{tag}"));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = fuzz_offset(0, 0);

    let mut atk = make_hero(
        "rad_0",
        TeamIr::Radiant,
        "npc_dota_hero_sven",
        20,
        fuzz_offset(0, 0),
        0.0,
    );
    atk.items.push("item_hyperstone".into());

    let mut def = make_hero(
        "dire_0",
        TeamIr::Dire,
        def_hero,
        20,
        fuzz_offset(140, 0),
        180.0,
    );
    if let Some(ab) = def_ab {
        def.abilities.push(LearnedAbilityIr {
            ability_key: ab.to_string(),
            level: max_rank_of(ab),
        });
    }
    if let Some(it) = def_item {
        def.items.push(it.to_string());
    }
    sc.setup.heroes = vec![atk, def];
    let all = vec!["rad_0".into(), "dire_0".into()];

    // Start attacking, land opening hit, then apply genuine Disarm / Ethereal!
    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::AttackUnit {
            target: "dire_0".into(),
        },
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 24 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "before_disarm".into(),
        capture_actors: all.clone(),
        assertions: Vec::new(),
    }));

    if let Some(ab) = def_ab {
        sc.steps.push(StepIr::Order {
            actor: "dire_0".into(),
            order: ability_cast_order(ab, aim, "rad_0", fuzz_offset(0, 0)),
            expect_rejected: None,
        });
    } else if let Some(it) = def_item {
        sc.steps.push(StepIr::Order {
            actor: "dire_0".into(),
            order: offensive_item_order(it, aim, "rad_0", fuzz_offset(0, 0)),
            expect_rejected: None,
        });
    }
    sc.steps.push(StepIr::AdvanceTicks { ticks: 30 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "during_disarm".into(),
        capture_actors: all,
        assertions: Vec::new(),
    }));
    sc
}

/// Family 16: Mixed units (lane creeps / neutral creeps), planted trees, invisibility + Dust/True Sight,
/// and lethal-save / death-prevention mechanics (Shallow Grave / Culling Blade / Borrowed Time / False Promise / Battle Trance).
pub(super) fn build_mixed_units_and_saves(
    index: usize,
    rng: &mut FuzzRng,
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let mode = rng.range_usize(4);
    match mode {
        0 => build_mixed_creeps_and_neutrals(index, rng, cfg),
        1 => build_trees_interaction(index, rng, cfg),
        2 => build_invis_and_reveal(index, rng, cfg),
        _ => build_lethal_saves(index, rng, cfg),
    }
}

fn build_mixed_creeps_and_neutrals(
    index: usize,
    rng: &mut FuzzRng,
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let use_neutrals = rng.chance(45);
    let spells: &[(&str, &str, ItemAim)] = &[
        ("npc_dota_hero_lina", "lina_dragon_slave", ItemAim::Point),
        ("npc_dota_hero_sven", "sven_storm_bolt", ItemAim::Enemy),
        ("npc_dota_hero_zuus", "zuus_arc_lightning", ItemAim::Enemy),
        (
            "npc_dota_hero_dazzle",
            "dazzle_shadow_wave",
            ItemAim::NoTarget,
        ),
        (
            "npc_dota_hero_crystal_maiden",
            "crystal_maiden_crystal_nova",
            ItemAim::Point,
        ),
    ];
    let &(hero, ab, aim) = rng.pick(spells);

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_mixed_{}_{}",
        if use_neutrals { "neutrals" } else { "creeps" },
        short_hero(hero)
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = fuzz_offset(0, 0);

    let mut c = make_hero("rad_0", TeamIr::Radiant, hero, 18, fuzz_offset(0, 0), 0.0);
    c.abilities.push(LearnedAbilityIr {
        ability_key: ab.to_string(),
        level: max_rank_of(ab),
    });
    c.items.push("item_vladmir".into());
    let d0 = make_hero(
        "dire_0",
        TeamIr::Dire,
        "npc_dota_hero_pudge",
        18,
        fuzz_offset(240, 0),
        180.0,
    );
    sc.setup.heroes = vec![c, d0];

    let unit_specs = if use_neutrals {
        let neutrals = [
            "npc_dota_neutral_centaur_khan",
            "npc_dota_neutral_satyr_hellcaller",
            "npc_dota_neutral_alpha_wolf",
        ];
        vec![
            UnitSetupIr {
                id: "unit_0".into(),
                team: TeamIr::Neutral,
                unit: SpawnUnitKindIr::Neutral {
                    unit_key: (*rng.pick(&neutrals)).to_string(),
                },
                pos: fuzz_offset(220, 120),
                hp: None,
                mana: None,
            },
            UnitSetupIr {
                id: "unit_1".into(),
                team: TeamIr::Neutral,
                unit: SpawnUnitKindIr::Neutral {
                    unit_key: (*rng.pick(&neutrals)).to_string(),
                },
                pos: fuzz_offset(220, -120),
                hp: None,
                mana: None,
            },
        ]
    } else {
        vec![
            UnitSetupIr {
                id: "unit_0".into(),
                team: TeamIr::Dire,
                unit: SpawnUnitKindIr::LaneCreep {
                    creep: LaneCreepKindIr::Melee,
                    tier: CreepTierIr::Normal,
                },
                pos: fuzz_offset(220, 110),
                hp: None,
                mana: None,
            },
            UnitSetupIr {
                id: "unit_1".into(),
                team: TeamIr::Dire,
                unit: SpawnUnitKindIr::LaneCreep {
                    creep: LaneCreepKindIr::Ranged,
                    tier: CreepTierIr::Normal,
                },
                pos: fuzz_offset(240, -110),
                hp: None,
                mana: None,
            },
            UnitSetupIr {
                id: "unit_2".into(),
                team: TeamIr::Radiant,
                unit: SpawnUnitKindIr::LaneCreep {
                    creep: LaneCreepKindIr::Melee,
                    tier: CreepTierIr::Normal,
                },
                pos: fuzz_offset(100, 90),
                hp: None,
                mana: None,
            },
        ]
    };
    let mut cap_actors: Vec<String> = vec!["rad_0".into(), "dire_0".into()];
    for u in &unit_specs {
        cap_actors.push(u.id.clone());
    }
    sc.setup.units = unit_specs;

    sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    let order = if ab == "dazzle_shadow_wave" {
        OrderIr::CastTarget {
            ability_key: ab.to_string(),
            target: "rad_0".into(),
        }
    } else {
        ability_cast_order(ab, aim, "dire_0", fuzz_offset(240, 0))
    };
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order,
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 35 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_mixed_units".into(),
        capture_actors: cap_actors,
        assertions: Vec::new(),
    }));
    sc
}

fn build_trees_interaction(index: usize, rng: &mut FuzzRng, cfg: &FuzzConfig) -> ScenarioIr {
    let mode = rng.range_usize(4);
    let (tag, hero, ab, aim, dist) = match mode {
        0 => (
            "whirling_death",
            "npc_dota_hero_shredder",
            "shredder_whirling_death",
            ItemAim::NoTarget,
            180,
        ),
        1 => (
            "bushwhack",
            "npc_dota_hero_hoodwink",
            "hoodwink_bushwhack",
            ItemAim::Point,
            260,
        ),
        2 => (
            "shackleshot",
            "npc_dota_hero_windrunner",
            "windrunner_shackleshot",
            ItemAim::Enemy,
            240,
        ),
        _ => (
            "sprout",
            "npc_dota_hero_furion",
            "furion_sprout",
            ItemAim::Enemy,
            260,
        ),
    };

    let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_trees_{tag}"));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = fuzz_offset(0, 0);

    let target_pos = fuzz_offset(dist, 0);
    let mut c = make_hero("rad_0", TeamIr::Radiant, hero, 18, fuzz_offset(0, 0), 0.0);
    c.abilities.push(LearnedAbilityIr {
        ability_key: ab.to_string(),
        level: max_rank_of(ab),
    });
    let d0 = make_hero(
        "dire_0",
        TeamIr::Dire,
        "npc_dota_hero_pudge",
        18,
        target_pos,
        180.0,
    );
    sc.setup.heroes = vec![c, d0];

    // Plant temporary trees directly behind/beside target (for Whirling Death, Bushwhack, Shackleshot).
    sc.setup.trees = vec![
        TreeSetupIr {
            pos: fuzz_offset(dist + 110, 0),
            duration_secs: 25.0,
        },
        TreeSetupIr {
            pos: fuzz_offset(dist, 110),
            duration_secs: 25.0,
        },
        TreeSetupIr {
            pos: fuzz_offset(dist - 70, -110),
            duration_secs: 25.0,
        },
    ];

    sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: ability_cast_order(ab, aim, "dire_0", target_pos),
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 35 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_trees".into(),
        capture_actors: vec!["rad_0".into(), "dire_0".into()],
        assertions: Vec::new(),
    }));
    sc
}

fn build_invis_and_reveal(index: usize, rng: &mut FuzzRng, cfg: &FuzzConfig) -> ScenarioIr {
    let invis_sources: &[(&str, Option<&str>, Option<&str>, u32)] = &[
        (
            "npc_dota_hero_bounty_hunter",
            Some("bounty_hunter_wind_walk"),
            None,
            15,
        ),
        ("npc_dota_hero_weaver", Some("weaver_shukuchi"), None, 12),
        ("npc_dota_hero_clinkz", Some("clinkz_wind_walk"), None, 24),
        ("npc_dota_hero_axe", None, Some("item_glimmer_cape"), 24),
        ("npc_dota_hero_sven", None, Some("item_invis_sword"), 15),
        ("npc_dota_hero_pudge", None, Some("item_silver_edge"), 15),
    ];
    let &(invis_hero, invis_ab, invis_item, fade_ticks) = rng.pick(invis_sources);
    let reveal_mode = rng.range_usize(3);
    let (rev_tag, rev_hero, rev_ab, rev_item) = match reveal_mode {
        0 => ("dust", "npc_dota_hero_sven", None, Some("item_dust")),
        1 => (
            "track",
            "npc_dota_hero_bounty_hunter",
            Some("bounty_hunter_track"),
            None,
        ),
        _ => (
            "corrosive_haze",
            "npc_dota_hero_slardar",
            Some("slardar_amplify_damage"),
            None,
        ),
    };

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_invis_{}_vs_{rev_tag}",
        short_hero(invis_hero)
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = fuzz_offset(0, 0);

    let mut rev = make_hero(
        "rad_0",
        TeamIr::Radiant,
        rev_hero,
        18,
        fuzz_offset(0, 0),
        0.0,
    );
    if let Some(ab) = rev_ab {
        rev.abilities.push(LearnedAbilityIr {
            ability_key: ab.to_string(),
            level: max_rank_of(ab),
        });
    }
    if let Some(it) = rev_item {
        rev.items.push(it.to_string());
    }

    let mut inv = make_hero(
        "dire_0",
        TeamIr::Dire,
        invis_hero,
        18,
        fuzz_offset(260, 0),
        180.0,
    );
    if let Some(ab) = invis_ab {
        inv.abilities.push(LearnedAbilityIr {
            ability_key: ab.to_string(),
            level: max_rank_of(ab),
        });
    }
    if let Some(it) = invis_item {
        inv.items.push(it.to_string());
    }
    sc.setup.heroes = vec![rev, inv];
    let all = vec!["rad_0".into(), "dire_0".into()];

    // Step 1: Apply Track/Haze BEFORE invis (since targetable spells need vision), OR Dust AFTER invis!
    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    if let Some(ab) = rev_ab {
        sc.steps.push(StepIr::Order {
            actor: "rad_0".into(),
            order: OrderIr::CastTarget {
                ability_key: ab.to_string(),
                target: "dire_0".into(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 10 });
    }

    if let Some(ab) = invis_ab {
        sc.steps.push(StepIr::Order {
            actor: "dire_0".into(),
            order: OrderIr::CastNoTarget {
                ability_key: ab.to_string(),
            },
            expect_rejected: None,
        });
    } else if let Some(it) = invis_item {
        sc.steps.push(StepIr::Order {
            actor: "dire_0".into(),
            order: self_item_order(it, "dire_0"),
            expect_rejected: None,
        });
    }
    sc.steps.push(StepIr::AdvanceTicks { ticks: fade_ticks });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "invis_active".into(),
        capture_actors: all.clone(),
        assertions: Vec::new(),
    }));

    if let Some(it) = rev_item {
        sc.steps.push(StepIr::Order {
            actor: "rad_0".into(),
            order: OrderIr::UseItemNoTarget {
                item_key: it.to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 15 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_reveal".into(),
            capture_actors: all,
            assertions: Vec::new(),
        }));
    }
    sc
}

fn build_lethal_saves(index: usize, rng: &mut FuzzRng, cfg: &FuzzConfig) -> ScenarioIr {
    let mode = rng.range_usize(5);
    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_lethal_{}",
        match mode {
            0 => "shallow_grave_survives",
            1 => "culling_blade_pierces_grave",
            2 => "borrowed_time_auto",
            3 => "false_promise_survives",
            _ => "battle_trance_survives",
        }
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = fuzz_offset(0, 0);

    match mode {
        0 => {
            // Dazzle Shallow Grave saves low-HP ally from Laguna Blade lethal burst!
            let mut lina = make_hero(
                "rad_0",
                TeamIr::Radiant,
                "npc_dota_hero_lina",
                20,
                fuzz_offset(0, 0),
                0.0,
            );
            lina.abilities.push(LearnedAbilityIr {
                ability_key: "lina_laguna_blade".into(),
                level: 3,
            });
            let mut victim = make_hero(
                "dire_0",
                TeamIr::Dire,
                "npc_dota_hero_pudge",
                15,
                fuzz_offset(260, 0),
                180.0,
            );
            victim.hp = Some(180);
            let mut dazzle = make_hero(
                "dire_1",
                TeamIr::Dire,
                "npc_dota_hero_dazzle",
                18,
                fuzz_offset(380, 100),
                180.0,
            );
            dazzle.abilities.push(LearnedAbilityIr {
                ability_key: "dazzle_shallow_grave".into(),
                level: 4,
            });
            sc.setup.heroes = vec![lina, victim, dazzle];
            sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
            sc.steps.push(StepIr::Order {
                actor: "dire_1".into(),
                order: OrderIr::CastTarget {
                    ability_key: "dazzle_shallow_grave".into(),
                    target: "dire_0".into(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 12 });
            sc.steps.push(StepIr::Order {
                actor: "rad_0".into(),
                order: OrderIr::CastTarget {
                    ability_key: "lina_laguna_blade".into(),
                    target: "dire_0".into(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 30 });
            sc.steps.push(StepIr::Checkpoint(CheckpointIr {
                label: "after_lethal".into(),
                capture_actors: vec!["rad_0".into(), "dire_0".into(), "dire_1".into()],
                assertions: Vec::new(),
            }));
        }
        1 => {
            // Axe Culling Blade pierces Shallow Grave and kills low-HP target!
            let mut axe = make_hero(
                "rad_0",
                TeamIr::Radiant,
                "npc_dota_hero_axe",
                20,
                fuzz_offset(0, 0),
                0.0,
            );
            axe.abilities.push(LearnedAbilityIr {
                ability_key: "axe_culling_blade".into(),
                level: 3,
            });
            let mut victim = make_hero(
                "dire_0",
                TeamIr::Dire,
                "npc_dota_hero_crystal_maiden",
                15,
                fuzz_offset(140, 0),
                180.0,
            );
            victim.hp = Some(150);
            let mut dazzle = make_hero(
                "dire_1",
                TeamIr::Dire,
                "npc_dota_hero_dazzle",
                18,
                fuzz_offset(300, 100),
                180.0,
            );
            dazzle.abilities.push(LearnedAbilityIr {
                ability_key: "dazzle_shallow_grave".into(),
                level: 4,
            });
            sc.setup.heroes = vec![axe, victim, dazzle];
            sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
            sc.steps.push(StepIr::Order {
                actor: "dire_1".into(),
                order: OrderIr::CastTarget {
                    ability_key: "dazzle_shallow_grave".into(),
                    target: "dire_0".into(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 12 });
            sc.steps.push(StepIr::Order {
                actor: "rad_0".into(),
                order: OrderIr::CastTarget {
                    ability_key: "axe_culling_blade".into(),
                    target: "dire_0".into(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 25 });
            sc.steps.push(StepIr::Checkpoint(CheckpointIr {
                label: "after_cull".into(),
                capture_actors: vec!["rad_0".into(), "dire_0".into(), "dire_1".into()],
                assertions: Vec::new(),
            }));
        }
        2 => {
            // Abaddon Borrowed Time auto-triggers on damage below 400 HP and converts follow-up burst to heal!
            let atk = make_hero(
                "rad_0",
                TeamIr::Radiant,
                "npc_dota_hero_sven",
                18,
                fuzz_offset(0, 0),
                0.0,
            );
            let mut abba = make_hero(
                "dire_0",
                TeamIr::Dire,
                "npc_dota_hero_abaddon",
                18,
                fuzz_offset(240, 0),
                180.0,
            );
            abba.abilities.push(LearnedAbilityIr {
                ability_key: "abaddon_borrowed_time".into(),
                level: 3,
            });
            abba.hp = Some(460);
            sc.setup.heroes = vec![atk, abba];
            sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
            sc.steps.push(StepIr::Cheat {
                op: CheatOpIr::Hit {
                    attacker: Some("rad_0".into()),
                    target: "dire_0".into(),
                    amount: 150,
                    kind: DamageKindIr::Pure,
                    attributed: true,
                },
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 6 });
            sc.steps.push(StepIr::Cheat {
                op: CheatOpIr::Hit {
                    attacker: Some("rad_0".into()),
                    target: "dire_0".into(),
                    amount: 400,
                    kind: DamageKindIr::Magical,
                    attributed: true,
                },
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 10 });
            sc.steps.push(StepIr::Checkpoint(CheckpointIr {
                label: "after_borrowed_time".into(),
                capture_actors: vec!["rad_0".into(), "dire_0".into()],
                assertions: Vec::new(),
            }));
        }
        3 => {
            // Oracle False Promise defers lethal burst!
            let atk = make_hero(
                "rad_0",
                TeamIr::Radiant,
                "npc_dota_hero_lina",
                18,
                fuzz_offset(0, 0),
                0.0,
            );
            let mut victim = make_hero(
                "dire_0",
                TeamIr::Dire,
                "npc_dota_hero_axe",
                15,
                fuzz_offset(240, 0),
                180.0,
            );
            victim.hp = Some(200);
            let mut oracle = make_hero(
                "dire_1",
                TeamIr::Dire,
                "npc_dota_hero_oracle",
                18,
                fuzz_offset(380, 100),
                180.0,
            );
            oracle.abilities.push(LearnedAbilityIr {
                ability_key: "oracle_false_promise".into(),
                level: 3,
            });
            sc.setup.heroes = vec![atk, victim, oracle];
            sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
            sc.steps.push(StepIr::Order {
                actor: "dire_1".into(),
                order: OrderIr::CastTarget {
                    ability_key: "oracle_false_promise".into(),
                    target: "dire_0".into(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 12 });
            sc.steps.push(StepIr::Cheat {
                op: CheatOpIr::Hit {
                    attacker: Some("rad_0".into()),
                    target: "dire_0".into(),
                    amount: 600,
                    kind: DamageKindIr::Pure,
                    attributed: true,
                },
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 15 });
            sc.steps.push(StepIr::Checkpoint(CheckpointIr {
                label: "during_false_promise".into(),
                capture_actors: vec!["dire_0".into(), "dire_1".into()],
                assertions: Vec::new(),
            }));
        }
        _ => {
            // Troll Warlord Battle Trance survives lethal burst at 1 HP!
            let atk = make_hero(
                "rad_0",
                TeamIr::Radiant,
                "npc_dota_hero_sven",
                18,
                fuzz_offset(0, 0),
                0.0,
            );
            let mut troll = make_hero(
                "dire_0",
                TeamIr::Dire,
                "npc_dota_hero_troll_warlord",
                18,
                fuzz_offset(240, 0),
                180.0,
            );
            troll.abilities.push(LearnedAbilityIr {
                ability_key: "troll_warlord_battle_trance".into(),
                level: 3,
            });
            troll.hp = Some(200);
            sc.setup.heroes = vec![atk, troll];
            sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
            sc.steps.push(StepIr::Order {
                actor: "dire_0".into(),
                order: OrderIr::CastNoTarget {
                    ability_key: "troll_warlord_battle_trance".into(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 8 });
            sc.steps.push(StepIr::Cheat {
                op: CheatOpIr::Hit {
                    attacker: Some("rad_0".into()),
                    target: "dire_0".into(),
                    amount: 700,
                    kind: DamageKindIr::Pure,
                    attributed: true,
                },
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 12 });
            sc.steps.push(StepIr::Checkpoint(CheckpointIr {
                label: "during_battle_trance".into(),
                capture_actors: vec!["rad_0".into(), "dire_0".into()],
                assertions: Vec::new(),
            }));
        }
    }
    sc
}
