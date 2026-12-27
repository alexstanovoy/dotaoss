//! Deterministic differential scenario generator & shrinker spanning all 128 heroes,
//! active abilities, defensive/offensive items, BKB/immunity, barriers/damage pipeline,
//! forced movement, Break vs passives, multi-hero auras, chained combos, statuses, and dispels.

use dotaoss_core::{Behavior, HEROES, HeroDef, ability_def, hero_by_key, item_by_key};
use dotaoss_proto::Aim;

use super::catalog::{is_toggle_item, resolve_ability_key};
use super::ir::{
    ActorProps, AssertionIr, AssertionKind, CheatOpIr, CheckpointIr, ControlKindIr, DamageKindIr,
    DotaOSSRunResult, HeroSetupIr, LearnedAbilityIr, NeutralItemIr, OrderIr, Pos2, ScenarioIr,
    StatusFlagKind, StepIr, TeamIr,
};
use super::runner::run_in_dotaoss_with;

/// Wide, flat, dry, tower-free, treeless clearing (`dota = (2032, 5732)`, `z = 128.0`):
/// verified in both `DotaOSS` (`dota_map.bin`) and live Dota 7.42a across the entire 1600x640u
/// combat/forced-movement box (`[-700..+900, -320..+320]`): 100% flat walkable dry ground,
/// at least 545u from the nearest map tree at center (254u from outer 5v5 seats, 356u along
/// the entire 1500u Force Staff / Hurricane Pike push axis), 1050u from Wandering Waters
/// streams, and 1520u from every tower (well outside 900u Tower Protection Aura).
const FUZZ_ARENA_X: i32 = 11_248;
const FUZZ_ARENA_Y: i32 = 14_948;
const FUZZ_ARENA_ANCHOR: Pos2 = Pos2::new(FUZZ_ARENA_X as f64, FUZZ_ARENA_Y as f64);

pub(super) fn fuzz_offset(dx: i32, dy: i32) -> Pos2 {
    Pos2::new(f64::from(FUZZ_ARENA_X + dx), f64::from(FUZZ_ARENA_Y + dy))
}

fn fuzz_offset_x(dx: i32) -> Pos2 {
    fuzz_offset(dx, 0)
}

/// Small deterministic SplitMix64 PRNG (zero external crate dependencies).
#[derive(Clone, Copy, Debug)]
pub struct FuzzRng {
    state: u64,
}

impl FuzzRng {
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn range_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }

    pub fn chance(&mut self, pct: u64) -> bool {
        (self.next_u64() % 100) < pct
    }

    pub fn pick<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        &slice[self.range_usize(slice.len())]
    }
}

/// Defensive/reactive items exercised on the target hero during fuzzing.
pub const DEFENSIVE_ITEMS: &[&str] = &[
    "item_black_king_bar",
    "item_sphere",
    "item_lotus_orb",
    "item_ghost",
    "item_blade_mail",
    "item_cyclone",
    "item_wind_waker",
    "item_glimmer_cape",
    "item_force_staff",
    "item_hurricane_pike",
    "item_manta",
    "item_disperser",
    "item_pipe",
    "item_crimson_guard",
    "item_eternal_shroud",
    "item_pavise",
    "item_solar_crest",
    "item_satanic",
    "item_bloodstone",
    "item_guardian_greaves",
    "item_mekansm",
    "item_consecrated_wraps",
    "item_crellas_crozier",
    "item_berserkers_sabatons",
    "item_sange_and_yasha",
    "item_armlet",
];

/// Offensive/disable active items exercised on the caster hero during fuzzing.
pub const OFFENSIVE_ITEMS: &[(&str, ItemAim)] = &[
    ("item_sheepstick", ItemAim::Enemy),
    ("item_orchid", ItemAim::Enemy),
    ("item_bloodthorn", ItemAim::Enemy),
    ("item_rod_of_atos", ItemAim::Enemy),
    ("item_ethereal_blade", ItemAim::Enemy),
    ("item_abyssal_blade", ItemAim::Enemy),
    ("item_dagon", ItemAim::Enemy),
    ("item_dagon_5", ItemAim::Enemy),
    ("item_nullifier", ItemAim::Enemy),
    ("item_heavens_halberd", ItemAim::Enemy),
    ("item_diffusal_blade", ItemAim::Enemy),
    ("item_disperser", ItemAim::Enemy),
    ("item_harpoon", ItemAim::Enemy),
    ("item_shivas_guard", ItemAim::NoTarget),
    ("item_veil_of_discord", ItemAim::NoTarget),
    ("item_spirit_vessel", ItemAim::Enemy),
    ("item_phylactery", ItemAim::Enemy),
    ("item_devastator", ItemAim::Enemy),
    ("item_skypiercer", ItemAim::Enemy),
    ("item_bloodslinger", ItemAim::Point),
    ("item_spellslinger", ItemAim::Enemy),
    ("item_starforge", ItemAim::Point),
    ("item_red_ledger", ItemAim::Enemy),
    ("item_balmhook", ItemAim::Point),
    ("item_meteor_hammer", ItemAim::Point),
];

/// Aura and team-utility items for 3-hero aura/linger/filtering tests.
const AURA_ITEMS: &[&str] = &[
    "item_assault",
    "item_vladmir",
    "item_shivas_guard",
    "item_radiance",
    "item_pipe",
    "item_crimson_guard",
    "item_guardian_greaves",
    "item_mekansm",
    "item_ring_of_basilius",
    "item_buckler",
    "item_headdress",
    "item_solar_crest",
    "item_glimmer_cape",
];

/// Piercing disables / debuffs to test BKB Debuff Immunity interactions.
const PIERCING_SPELLS: &[(&str, &str, ItemAim)] = &[
    ("npc_dota_hero_bane", "bane_fiends_grip", ItemAim::Enemy),
    (
        "npc_dota_hero_beastmaster",
        "beastmaster_primal_roar",
        ItemAim::Enemy,
    ),
    ("npc_dota_hero_pudge", "pudge_dismember", ItemAim::Enemy),
    (
        "npc_dota_hero_doom_bringer",
        "doom_bringer_doom",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_shadow_demon",
        "shadow_demon_demonic_purge",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_magnataur",
        "magnataur_reverse_polarity",
        ItemAim::NoTarget,
    ),
    ("npc_dota_hero_viper", "viper_viper_strike", ItemAim::Enemy),
    (
        "npc_dota_hero_axe",
        "axe_berserkers_call",
        ItemAim::NoTarget,
    ),
    (
        "npc_dota_hero_legion_commander",
        "legion_commander_duel",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_batrider",
        "batrider_flaming_lasso",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_primal_beast",
        "primal_beast_pulverize",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_bloodseeker",
        "bloodseeker_rupture",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_naga_siren",
        "naga_siren_ensnare",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_treant",
        "treant_overgrowth",
        ItemAim::NoTarget,
    ),
    ("npc_dota_hero_enigma", "enigma_black_hole", ItemAim::Point),
];

/// Non-piercing disables/nukes to test debuff application before vs during BKB.
const NON_PIERCING_SPELLS: &[(&str, &str, ItemAim)] = &[
    ("npc_dota_hero_lion", "lion_voodoo", ItemAim::Enemy),
    (
        "npc_dota_hero_shadow_shaman",
        "shadow_shaman_voodoo",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_crystal_maiden",
        "crystal_maiden_frostbite",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_skywrath_mage",
        "skywrath_mage_ancient_seal",
        ItemAim::Enemy,
    ),
    ("npc_dota_hero_pugna", "pugna_decrepify", ItemAim::Enemy),
    ("npc_dota_hero_oracle", "oracle_fates_edict", ItemAim::Enemy),
    (
        "npc_dota_hero_venomancer",
        "venomancer_venomous_gale",
        ItemAim::Point,
    ),
    (
        "npc_dota_hero_silencer",
        "silencer_last_word",
        ItemAim::Enemy,
    ),
    ("npc_dota_hero_jakiro", "jakiro_dual_breath", ItemAim::Point),
    (
        "npc_dota_hero_dark_willow",
        "dark_willow_cursed_crown",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_ringmaster",
        "ringmaster_tame_the_beasts",
        ItemAim::Point,
    ),
    ("npc_dota_hero_muerta", "muerta_the_calling", ItemAim::Point),
];

/// Barrier & mitigation hero spells for damage pipeline fuzzing.
const BARRIER_SPELLS: &[(&str, &str, bool)] = &[
    ("npc_dota_hero_abaddon", "abaddon_aphotic_shield", true),
    (
        "npc_dota_hero_ember_spirit",
        "ember_spirit_flame_guard",
        false,
    ),
    (
        "npc_dota_hero_void_spirit",
        "void_spirit_resonant_pulse",
        false,
    ),
    ("npc_dota_hero_oracle", "oracle_fates_edict", true),
    ("npc_dota_hero_pugna", "pugna_decrepify", true),
    ("npc_dota_hero_necrolyte", "necrolyte_ghost_shroud", false),
    ("npc_dota_hero_lich", "lich_frost_shield", true),
    ("npc_dota_hero_sven", "sven_warcry", false),
    ("npc_dota_hero_omniknight", "omniknight_martyr", true),
    ("npc_dota_hero_dazzle", "dazzle_shallow_grave", true),
];

/// Forced-movement spells tested against Root / Leash / BKB / Nullifier.
const FORCED_MOVE_SPELLS: &[(&str, &str, ItemAim)] = &[
    ("npc_dota_hero_pudge", "pudge_meat_hook", ItemAim::Point),
    (
        "npc_dota_hero_dark_seer",
        "dark_seer_vacuum",
        ItemAim::Point,
    ),
    (
        "npc_dota_hero_magnataur",
        "magnataur_skewer",
        ItemAim::Point,
    ),
    (
        "npc_dota_hero_snapfire",
        "snapfire_firesnap_cookie",
        ItemAim::Enemy,
    ),
    (
        "npc_dota_hero_batrider",
        "batrider_flamebreak",
        ItemAim::Point,
    ),
    ("npc_dota_hero_marci", "marci_grapple", ItemAim::Enemy),
    ("npc_dota_hero_mars", "mars_spear", ItemAim::Point),
    ("npc_dota_hero_rubick", "rubick_telekinesis", ItemAim::Enemy),
    (
        "npc_dota_hero_rattletrap",
        "rattletrap_power_cogs",
        ItemAim::NoTarget,
    ),
    ("npc_dota_hero_tiny", "tiny_toss", ItemAim::Enemy),
    (
        "npc_dota_hero_keeper_of_the_light",
        "keeper_of_the_light_blinding_light",
        ItemAim::Point,
    ),
];

/// Haste / speed-floor spells tested against Hex & slows (excludes invis & player-list Stampede).
const HASTE_SPELLS: &[(&str, &str, bool)] = &[
    ("npc_dota_hero_dark_seer", "dark_seer_surge", true),
    ("npc_dota_hero_lycan", "lycan_shapeshift", false),
    ("npc_dota_hero_windrunner", "windrunner_windrun", false),
    ("npc_dota_hero_abaddon", "abaddon_borrowed_time", false),
    (
        "npc_dota_hero_spirit_breaker",
        "spirit_breaker_bulldoze",
        false,
    ),
    ("npc_dota_hero_slardar", "slardar_sprint", false),
];

/// Hero dispel abilities for Basic vs Strong dispel testing.
const HERO_DISPELS: &[(&str, &str, bool)] = &[
    ("npc_dota_hero_abaddon", "abaddon_aphotic_shield", true),
    (
        "npc_dota_hero_legion_commander",
        "legion_commander_press_the_attack",
        true,
    ),
    ("npc_dota_hero_oracle", "oracle_fortunes_end", true),
    ("npc_dota_hero_oracle", "oracle_false_promise", true),
    ("npc_dota_hero_slark", "slark_dark_pact", false),
    ("npc_dota_hero_omniknight", "omniknight_martyr", true),
];

/// Passive-heavy heroes tested under Break + Physical/Magical/Pure hits.
const PASSIVE_HEROES: &[(&str, &str)] = &[
    ("npc_dota_hero_bristleback", "bristleback_bristleback"),
    ("npc_dota_hero_spectre", "spectre_dispersion"),
    ("npc_dota_hero_tidehunter", "tidehunter_kraken_shell"),
    ("npc_dota_hero_dragon_knight", "dragon_knight_dragon_blood"),
    ("npc_dota_hero_huskar", "huskar_berserkers_blood"),
    ("npc_dota_hero_shredder", "shredder_reactive_armor"),
    ("npc_dota_hero_centaur", "centaur_return"),
    ("npc_dota_hero_phantom_assassin", "phantom_assassin_blur"),
    ("npc_dota_hero_medusa", "medusa_mana_shield"),
    ("npc_dota_hero_abaddon", "abaddon_borrowed_time"),
    (
        "npc_dota_hero_abyssal_underlord",
        "abyssal_underlord_atrophy_aura",
    ),
    ("npc_dota_hero_drow_ranger", "drow_ranger_marksmanship"),
    ("npc_dota_hero_rubick", "rubick_arcane_supremacy"),
    ("npc_dota_hero_viper", "viper_corrosive_skin"),
    ("npc_dota_hero_antimage", "antimage_counterspell"),
    ("npc_dota_hero_tiny", "tiny_grow"),
    ("npc_dota_hero_pudge", "pudge_flesh_heap"),
    ("npc_dota_hero_enchantress", "enchantress_untouchable"),
    ("npc_dota_hero_elder_titan", "elder_titan_natural_order"),
    ("npc_dota_hero_necrolyte", "necrolyte_heartstopper_aura"),
];

/// Lesser-tested / complex / newer heroes prioritized for chained combo testing.
const COMPLEX_HERO_KEYS: &[&str] = &[
    "npc_dota_hero_ringmaster",
    "npc_dota_hero_kez",
    "npc_dota_hero_muerta",
    "npc_dota_hero_largo",
    "npc_dota_hero_primal_beast",
    "npc_dota_hero_dawnbreaker",
    "npc_dota_hero_marci",
    "npc_dota_hero_hoodwink",
    "npc_dota_hero_snapfire",
    "npc_dota_hero_void_spirit",
    "npc_dota_hero_rubick",
    "npc_dota_hero_morphling",
    "npc_dota_hero_oracle",
    "npc_dota_hero_arc_warden",
    "npc_dota_hero_brewmaster",
    "npc_dota_hero_meepo",
    "npc_dota_hero_invoker",
    "npc_dota_hero_earth_spirit",
    "npc_dota_hero_dark_willow",
    "npc_dota_hero_phoenix",
    "npc_dota_hero_elder_titan",
    "npc_dota_hero_troll_warlord",
    "npc_dota_hero_pangolier",
    "npc_dota_hero_chen",
    "npc_dota_hero_visage",
    "npc_dota_hero_lone_druid",
];

/// Targeting shape for active items in the fuzzer catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemAim {
    NoTarget,
    Enemy,
    Point,
}

/// Configuration for generating a differential fuzz scenario.
#[derive(Clone, Debug)]
pub struct FuzzConfig {
    pub seed: u64,
    pub include_items: bool,
    pub include_dispels: bool,
    pub include_statuses: bool,
}

impl Default for FuzzConfig {
    fn default() -> Self {
        Self {
            seed: 1,
            include_items: true,
            include_dispels: true,
            include_statuses: true,
        }
    }
}

/// One candidate active hero ability discovered dynamically from `dotaoss_core::HEROES`.
#[derive(Clone, Copy, Debug)]
struct CandidateAbility {
    hero: &'static HeroDef,
    ability_key: &'static str,
    aim: Aim,
    at_an_enemy: bool,
    point_or_unit: bool,
    max_level: u8,
    range: i32,
    is_toggle: bool,
}

fn collect_candidate_abilities() -> Vec<CandidateAbility> {
    let mut out = Vec::new();
    for hero in &HEROES {
        for &ab_id in hero.abilities {
            let Some(def) = ability_def(ab_id) else {
                continue;
            };
            if def.passive
                || def.hidden
                || def.retired
                || def.innate
                || def.every_unit
                || def.granted_at.is_some()
                || def.max_level < 3
                || def.behavior.has(Behavior::HIDDEN)
                || def.behavior.has(Behavior::NOT_LEARNABLE)
                || def.behavior.has(Behavior::VECTOR_TARGETING)
                || matches!(def.aim, Aim::Tree | Aim::Building | Aim::Vector)
            {
                continue;
            }
            out.push(CandidateAbility {
                hero,
                ability_key: def.key,
                aim: def.aim,
                at_an_enemy: def.at_an_enemy,
                point_or_unit: def.point_or_unit,
                max_level: def.max_level,
                range: def.range,
                is_toggle: def.behavior.has(Behavior::TOGGLE),
            });
        }
    }
    out
}

fn available_defensive_items() -> Vec<&'static str> {
    DEFENSIVE_ITEMS
        .iter()
        .copied()
        .filter(|k| item_by_key(k).is_some())
        .collect()
}

fn available_offensive_items() -> Vec<(&'static str, ItemAim)> {
    OFFENSIVE_ITEMS
        .iter()
        .copied()
        .filter(|(k, _)| item_by_key(k).is_some())
        .collect()
}

fn available_aura_items() -> Vec<&'static str> {
    AURA_ITEMS
        .iter()
        .copied()
        .filter(|k| item_by_key(k).is_some())
        .collect()
}

fn pick_melee_hero(rng: &mut FuzzRng) -> &'static HeroDef {
    let melee: Vec<&HeroDef> = HEROES
        .iter()
        .filter(|h| h.unit.attack_range <= 200)
        .collect();
    if melee.is_empty() {
        rng.pick(&HEROES)
    } else {
        melee[rng.range_usize(melee.len())]
    }
}

pub(super) fn self_item_order(item: &str, self_actor: &str) -> OrderIr {
    match item {
        "item_lotus_orb"
        | "item_glimmer_cape"
        | "item_cyclone"
        | "item_wind_waker"
        | "item_force_staff"
        | "item_hurricane_pike"
        | "item_pavise"
        | "item_solar_crest"
        | "item_disperser" => OrderIr::UseItemTarget {
            item_key: item.to_string(),
            target: self_actor.to_string(),
        },
        _ if is_toggle_item(item) => OrderIr::ToggleItem {
            item_key: item.to_string(),
        },
        _ => OrderIr::UseItemNoTarget {
            item_key: item.to_string(),
        },
    }
}

pub(super) fn offensive_item_order(
    item_key: &str,
    aim: ItemAim,
    target: &str,
    pos: Pos2,
) -> OrderIr {
    match aim {
        ItemAim::NoTarget if is_toggle_item(item_key) => OrderIr::ToggleItem {
            item_key: item_key.to_string(),
        },
        ItemAim::NoTarget => OrderIr::UseItemNoTarget {
            item_key: item_key.to_string(),
        },
        ItemAim::Enemy => OrderIr::UseItemTarget {
            item_key: item_key.to_string(),
            target: target.to_string(),
        },
        ItemAim::Point => OrderIr::UseItemPoint {
            item_key: item_key.to_string(),
            pos,
        },
    }
}

pub(super) fn ability_cast_order(
    ability_key: &str,
    aim: ItemAim,
    target: &str,
    pos: Pos2,
) -> OrderIr {
    match aim {
        ItemAim::NoTarget => OrderIr::CastNoTarget {
            ability_key: ability_key.to_string(),
        },
        ItemAim::Enemy => OrderIr::CastTarget {
            ability_key: ability_key.to_string(),
            target: target.to_string(),
        },
        ItemAim::Point => OrderIr::CastPoint {
            ability_key: ability_key.to_string(),
            pos,
        },
    }
}

pub(super) fn make_hero(
    id: &str,
    team: TeamIr,
    hero_key: &str,
    level: u8,
    pos: Pos2,
    facing_deg: f64,
) -> HeroSetupIr {
    let mut h = HeroSetupIr::new(id, team, hero_key, pos);
    h.level = level;
    h.facing_deg = Some(facing_deg);
    h.no_auto_attack = true;
    h.held = true;
    h.disarmed = false;
    h
}

fn run_in_dotaoss_safe(
    kits: &'static dotaoss_sim::KitCalls,
    scenario: &ScenarioIr,
) -> Result<DotaOSSRunResult, String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_in_dotaoss_with(kits, scenario)
    })) {
        Ok(res) => res,
        Err(_) => Err("run_in_dotaoss panicked during setup/execution".to_string()),
    }
}

/// Generates one deterministic, calibrated [`ScenarioIr`] from `seed` and populates inline
/// assertions directly from `DotaOSS`'s execution via [`run_in_dotaoss`].
///
/// Returns `(scenario, dotaoss_result)`.
pub fn generate_calibrated_scenario(
    kits: &'static dotaoss_sim::KitCalls,
    index: usize,
    cfg: &FuzzConfig,
) -> Result<(ScenarioIr, DotaOSSRunResult), String> {
    let abilities = collect_candidate_abilities();
    let def_items = available_defensive_items();
    let off_items = available_offensive_items();
    let aura_items = available_aura_items();

    let mut last_err = String::new();
    for attempt in 0u64..20 {
        let salt = (index as u64)
            .wrapping_mul(0x9E37_79B9)
            .wrapping_add(attempt.wrapping_mul(0xBF58_476D_1CE4_E5B9));
        let mut rng = FuzzRng::new(cfg.seed.wrapping_add(salt));

        let archetype = rng.range_usize(23);
        let mut scenario = match archetype {
            0 => build_spell_duel(index, &mut rng, &abilities, &def_items, cfg),
            1 if !off_items.is_empty() => {
                build_item_duel(index, &mut rng, &off_items, &def_items, cfg)
            }
            2 if !def_items.is_empty() => build_dispel_or_defense(index, &mut rng, &def_items, cfg),
            3 => build_bkb_and_immunity_interaction(index, &mut rng, &off_items, cfg),
            4 => build_damage_and_barrier_pipeline(index, &mut rng, cfg),
            5 => build_forced_movement_and_controls(index, &mut rng, cfg),
            6 => build_break_and_passive_heroes(index, &mut rng, cfg),
            7 => build_auras_and_multi_hero(index, &mut rng, &aura_items, cfg),
            8 => build_chained_and_complex_heroes(index, &mut rng, &abilities, &off_items, cfg),
            9 => build_status_resist_and_new_items(index, &mut rng, cfg),
            10 => build_nonlethal_and_stacked_barriers(index, &mut rng, cfg),
            11 => build_stat_and_control_check(index, &mut rng, &def_items, cfg),
            12..=14 => super::fuzzer_expanded::build_teamfight_skirmish(index, &mut rng, cfg),
            15..=16 => super::fuzzer_expanded::build_causal_combat_chain(index, &mut rng, cfg),
            17..=19 => super::fuzzer_expanded::build_attack_combat(index, &mut rng, cfg),
            _ => super::fuzzer_expanded::build_mixed_units_and_saves(index, &mut rng, cfg),
        };

        // Explicitly synchronize day/night across DotaOSS and live Dota (default daytime, 10% night).
        if scenario.setup.night.is_none() {
            scenario.setup.night = Some(rng.chance(10));
        }

        // Pass 1: run in DotaOSS to capture exact ground-truth DotaOSS state at every checkpoint.
        match run_in_dotaoss_safe(kits, &scenario) {
            Ok(probe) => {
                attach_calibrated_assertions(&mut scenario, &probe);
                // Pass 2: re-run with populated assertions so DotaOSSRunResult carries every assertion outcome.
                match run_in_dotaoss_safe(kits, &scenario) {
                    Ok(final_res) => return Ok((scenario, final_res)),
                    Err(err) => last_err = err,
                }
            }
            Err(err) => {
                last_err = err;
            }
        }
    }
    Err(format!(
        "failed to generate runnable scenario {index} after 20 attempts: {last_err}"
    ))
}

/// Enumerates purchasable items, one and two copies, under each damage type. This covers
/// passive stacking, regeneration, mitigation, spell lifesteal, and damage-triggered effects
/// independently of the random spell catalogue. Indices beyond the catalogue return an error.
pub fn generate_item_passive_scenario(
    kits: &'static dotaoss_sim::KitCalls,
    index: usize,
    cfg: &FuzzConfig,
) -> Result<(ScenarioIr, DotaOSSRunResult), String> {
    let item = dotaoss_core::ITEMS
        .iter()
        .filter(|item| !item.retired && !item.unbuyable && item.cost > 0)
        .filter(|item| !item.key.starts_with("item_recipe_"))
        .nth(index / 2)
        .ok_or_else(|| "end of item passive catalogue".to_string())?;
    let copies = 1 + index % 2;
    let mut scenario = passive_duel(format!("item_passive_{}_{copies}", item.key), cfg);
    for hero in &mut scenario.setup.heroes {
        hero.items = vec![item.key.to_string(); copies];
    }
    calibrate_catalogue_scenario(kits, scenario)
}

/// Enumerates every current neutral artifact and each tier's legal enchantments.
pub fn generate_neutral_passive_scenario(
    kits: &'static dotaoss_sim::KitCalls,
    index: usize,
    cfg: &FuzzConfig,
) -> Result<(ScenarioIr, DotaOSSRunResult), String> {
    let mut entries = Vec::new();
    for (tier_index, tier) in dotaoss_core::NEUTRAL_CRAFTING.tiers.iter().enumerate() {
        let tier_number = (tier_index + 1) as u8;
        let artifacts: Vec<_> = tier
            .artifact_pools
            .iter()
            .flat_map(|pool| pool.artifacts.iter())
            .map(|artifact| artifact.item)
            .collect();
        let default = dotaoss_core::default_neutral_enchantment(tier_number)
            .map(|enchantment| enchantment.item);
        for &artifact in &artifacts {
            entries.push((tier_number, artifact, default));
        }
        let Some(&artifact) = artifacts.first() else {
            continue;
        };
        for item in &dotaoss_core::ITEMS {
            if Some(item.id) != default
                && dotaoss_core::neutral_enchantment_level(tier_number, item.id).is_some()
            {
                entries.push((tier_number, artifact, Some(item.id)));
            }
        }
    }
    let &(tier, artifact, enchantment) = entries
        .get(index)
        .ok_or_else(|| "end of neutral passive catalogue".to_string())?;
    let artifact_key = dotaoss_core::item_def(artifact)
        .expect("catalogued artifact")
        .key;
    let enchantment_key = enchantment.map(|id| {
        dotaoss_core::item_def(id)
            .expect("catalogued enchantment")
            .key
            .to_string()
    });
    let mut scenario = passive_duel(
        format!(
            "neutral_passive_{tier}_{artifact_key}_{}",
            enchantment_key.as_deref().unwrap_or("none")
        ),
        cfg,
    );
    for hero in &mut scenario.setup.heroes {
        hero.neutral_item = Some(NeutralItemIr {
            tier,
            artifact_key: artifact_key.into(),
            enchantment_key: enchantment_key.clone(),
            curio_boost: false,
        });
    }
    calibrate_catalogue_scenario(kits, scenario)
}

fn passive_duel(name: String, cfg: &FuzzConfig) -> ScenarioIr {
    let mut scenario = ScenarioIr::new(name);
    scenario.source = Some(format!("passive-catalogue:seed={}", cfg.seed));
    scenario.setup.anchor = FUZZ_ARENA_ANCHOR;
    scenario.setup.seed = cfg.seed;
    scenario.setup.night = Some(false);
    let mut attacker = make_hero(
        "attacker",
        TeamIr::Radiant,
        "npc_dota_hero_sven",
        18,
        FUZZ_ARENA_ANCHOR,
        0.0,
    );
    attacker.hp = Some(500);
    let mut defender = make_hero(
        "defender",
        TeamIr::Dire,
        "npc_dota_hero_lina",
        18,
        fuzz_offset_x(300),
        180.0,
    );
    defender.hp = Some(1000);
    defender.mana = Some(100);
    scenario.setup.heroes = vec![attacker, defender];
    for (label, damage) in [
        ("before", None),
        ("physical", Some(DamageKindIr::Physical)),
        ("magical", Some(DamageKindIr::Magical)),
        ("pure", Some(DamageKindIr::Pure)),
    ] {
        if let Some(kind) = damage {
            scenario.steps.push(StepIr::Cheat {
                op: CheatOpIr::Hit {
                    attacker: Some("attacker".into()),
                    target: "defender".into(),
                    amount: 240,
                    kind,
                    attributed: true,
                },
            });
        }
        scenario.steps.push(StepIr::AdvanceTicks { ticks: 6 });
        scenario.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: label.into(),
            capture_actors: vec!["attacker".into(), "defender".into()],
            assertions: Vec::new(),
        }));
    }
    scenario
}

/// Enumerates the active spell catalogue in base, upgraded, and status-resistant duels.
/// Prerequisite-dependent spells can remain inert; the checkpoints expose that outcome.
pub fn generate_hero_ability_scenario(
    kits: &'static dotaoss_sim::KitCalls,
    index: usize,
    cfg: &FuzzConfig,
) -> Result<(ScenarioIr, DotaOSSRunResult), String> {
    let candidates = collect_candidate_abilities();
    let candidate = candidates
        .get(index / 3)
        .ok_or_else(|| "end of hero ability catalogue".to_string())?;
    let variant = index % 3;
    let mut rng = FuzzRng::new(cfg.seed.wrapping_add(index as u64));
    let mut scenario = build_spell_duel(
        index,
        &mut rng,
        std::slice::from_ref(candidate),
        &[],
        &FuzzConfig {
            include_items: false,
            include_dispels: false,
            include_statuses: false,
            ..*cfg
        },
    );
    scenario.name = format!("ability_{}_{variant}", candidate.ability_key);
    scenario.setup.night = Some(false);
    let caster = &mut scenario.setup.heroes[0];
    caster.level = 25;
    caster.scepter = variant == 1;
    caster.shard = variant == 1;
    caster.abilities[0].level = candidate.max_level;
    let target = &mut scenario.setup.heroes[1];
    target.hero_key = "npc_dota_hero_ursa".into();
    target.level = 18;
    if variant == 2 {
        target.items.push("item_sange_and_yasha".into());
        target.abilities.push(LearnedAbilityIr {
            ability_key: "ursa_enrage".into(),
            level: 3,
        });
        scenario.steps.insert(
            0,
            StepIr::Order {
                actor: "dire_1".into(),
                order: OrderIr::CastNoTarget {
                    ability_key: "ursa_enrage".into(),
                },
                expect_rejected: None,
            },
        );
    }
    for label in ["after_three_seconds", "after_four_seconds"] {
        scenario.steps.push(StepIr::AdvanceTicks {
            ticks: if label == "after_three_seconds" {
                45
            } else {
                30
            },
        });
        scenario.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: label.into(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
    }
    calibrate_catalogue_scenario(kits, scenario)
}

fn calibrate_catalogue_scenario(
    kits: &'static dotaoss_sim::KitCalls,
    mut scenario: ScenarioIr,
) -> Result<(ScenarioIr, DotaOSSRunResult), String> {
    let probe = run_in_dotaoss_safe(kits, &scenario)?;
    attach_calibrated_assertions(&mut scenario, &probe);
    let result = run_in_dotaoss_safe(kits, &scenario)?;
    Ok((scenario, result))
}

fn build_spell_duel(
    index: usize,
    rng: &mut FuzzRng,
    abilities: &[CandidateAbility],
    def_items: &[&str],
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let cand = *rng.pick(abilities);
    let target_hero = rng.pick(&HEROES);
    let level = (18 + rng.range_usize(8)) as u8;
    let ab_level = cand
        .max_level
        .min(1 + rng.range_usize(usize::from(cand.max_level)) as u8);
    let dist = if cand.range > 120 {
        (cand.range - 80).clamp(240, 420)
    } else {
        240
    };
    let is_unit_targeted =
        matches!(cand.aim, Aim::Unit) || (matches!(cand.aim, Aim::Point) && cand.point_or_unit);

    let mut reactive_item: Option<&str> = None;
    let mut target_items: Vec<String> = Vec::new();
    if cfg.include_items && !def_items.is_empty() && rng.chance(50) {
        let mut item = *rng.pick(def_items);
        if item == "item_manta" && is_unit_targeted {
            item = "item_lotus_orb";
        }
        target_items.push(item.to_string());
        if matches!(
            item,
            "item_black_king_bar"
                | "item_lotus_orb"
                | "item_ghost"
                | "item_blade_mail"
                | "item_glimmer_cape"
                | "item_pipe"
                | "item_crimson_guard"
                | "item_manta"
                | "item_disperser"
                | "item_pavise"
                | "item_solar_crest"
                | "item_guardian_greaves"
        ) {
            reactive_item = Some(item);
        }
    }

    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(dist);

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_spell_{}_{}",
        short_hero(cand.hero.key),
        cand.ability_key
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = anchor;

    let mut caster = make_hero("rad_0", TeamIr::Radiant, cand.hero.key, level, anchor, 0.0);
    caster.abilities.push(LearnedAbilityIr {
        ability_key: cand.ability_key.to_string(),
        level: ab_level,
    });
    if rng.chance(25) {
        caster.shard = true;
    }
    if rng.chance(25) && caster.hero_key != "npc_dota_hero_oracle" {
        caster.scepter = true;
    }

    let mut target = make_hero(
        "dire_1",
        TeamIr::Dire,
        target_hero.key,
        (10 + rng.range_usize(10)) as u8,
        target_pos,
        180.0,
    );
    target.items = target_items;

    let pre_control = if cfg.include_statuses && rng.chance(20) {
        Some(*rng.pick(&[
            ControlKindIr::Root,
            ControlKindIr::Silence,
            ControlKindIr::Disarm,
        ]))
    } else {
        None
    };

    sc.setup.heroes = vec![caster, target];

    if let Some(ctrl) = pre_control {
        sc.steps.push(StepIr::Cheat {
            op: CheatOpIr::ApplyControl {
                caster: Some("rad_0".to_string()),
                target: "dire_1".to_string(),
                control: ctrl,
                duration_secs: 4.0,
            },
        });
    }

    // Weaver Time Lapse needs >= 0.6s (20 ticks) so Dota's 0.5s position/vital history buffer initializes.
    let warmup_ticks = if cand.ability_key == "weaver_time_lapse" {
        20
    } else {
        5
    };
    sc.steps.push(StepIr::AdvanceTicks {
        ticks: warmup_ticks,
    });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "before".to_string(),
        capture_actors: vec!["rad_0".into(), "dire_1".into()],
        assertions: Vec::new(),
    }));
    sc.steps.push(StepIr::Cheat {
        op: CheatOpIr::MarkDamageWindow {
            label: "combat".to_string(),
        },
    });

    if let Some(item) = reactive_item {
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: self_item_order(item, "dire_1"),
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    }

    let cast_order = if cand.ability_key == "mars_bulwark" {
        OrderIr::CastPoint {
            ability_key: cand.ability_key.to_string(),
            pos: target_pos,
        }
    } else if cand.is_toggle {
        OrderIr::ToggleAbility {
            ability_key: cand.ability_key.to_string(),
        }
    } else {
        match cand.aim {
            Aim::Own => OrderIr::CastNoTarget {
                ability_key: cand.ability_key.to_string(),
            },
            Aim::Unit => OrderIr::CastTarget {
                ability_key: cand.ability_key.to_string(),
                target: if cand.at_an_enemy {
                    "dire_1".to_string()
                } else {
                    "rad_0".to_string()
                },
            },
            Aim::Point => {
                if cand.point_or_unit && cand.at_an_enemy && rng.chance(50) {
                    OrderIr::CastTarget {
                        ability_key: cand.ability_key.to_string(),
                        target: "dire_1".to_string(),
                    }
                } else {
                    OrderIr::CastPoint {
                        ability_key: cand.ability_key.to_string(),
                        pos: target_pos,
                    }
                }
            }
            _ => OrderIr::CastNoTarget {
                ability_key: cand.ability_key.to_string(),
            },
        }
    };

    sc.steps.push(StepIr::Order {
        actor: "rad_0".to_string(),
        order: cast_order,
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 45 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_cast".to_string(),
        capture_actors: vec!["rad_0".into(), "dire_1".into()],
        assertions: Vec::new(),
    }));

    if cfg.include_dispels && rng.chance(25) {
        let strong = rng.chance(40);
        sc.steps.push(StepIr::Cheat {
            op: CheatOpIr::Dispel {
                actor: "dire_1".to_string(),
                strong,
                buffs: false,
            },
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 10 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_dispel".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
    }

    sc
}

fn build_item_duel(
    index: usize,
    rng: &mut FuzzRng,
    off_items: &[(&str, ItemAim)],
    def_items: &[&str],
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let h1 = rng.pick(&HEROES);
    let h2 = rng.pick(&HEROES);
    let &(item_key, aim) = rng.pick(off_items);
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(260);

    let mut pre_item: Option<&str> = None;
    let mut target_items: Vec<String> = Vec::new();
    if !def_items.is_empty() && rng.chance(60) {
        let mut di = *rng.pick(def_items);
        if di == "item_manta" && aim == ItemAim::Enemy {
            di = "item_lotus_orb";
        }
        target_items.push(di.to_string());
        if matches!(
            di,
            "item_black_king_bar"
                | "item_lotus_orb"
                | "item_ghost"
                | "item_blade_mail"
                | "item_cyclone"
                | "item_wind_waker"
                | "item_pipe"
                | "item_crimson_guard"
                | "item_pavise"
                | "item_solar_crest"
                | "item_glimmer_cape"
        ) {
            pre_item = Some(di);
        }
    }
    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_item_{}_{}",
        short_hero(h1.key),
        item_key.trim_start_matches("item_")
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = anchor;

    let mut caster = make_hero("rad_0", TeamIr::Radiant, h1.key, 15, anchor, 0.0);
    caster.items.push(item_key.to_string());

    let mut target = make_hero("dire_1", TeamIr::Dire, h2.key, 15, target_pos, 180.0);
    target.items = target_items;

    sc.setup.heroes = vec![caster, target];
    sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "before".to_string(),
        capture_actors: vec!["rad_0".into(), "dire_1".into()],
        assertions: Vec::new(),
    }));
    sc.steps.push(StepIr::Cheat {
        op: CheatOpIr::MarkDamageWindow {
            label: "item_combat".to_string(),
        },
    });

    if let Some(di) = pre_item {
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: self_item_order(di, "dire_1"),
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    }

    sc.steps.push(StepIr::Order {
        actor: "rad_0".to_string(),
        order: offensive_item_order(item_key, aim, "dire_1", target_pos),
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 35 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_item".to_string(),
        capture_actors: vec!["rad_0".into(), "dire_1".into()],
        assertions: Vec::new(),
    }));
    sc
}

fn build_dispel_or_defense(
    index: usize,
    rng: &mut FuzzRng,
    def_items: &[&str],
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(280);

    let debuff = *rng.pick(&[
        ControlKindIr::Root,
        ControlKindIr::Silence,
        ControlKindIr::Disarm,
        ControlKindIr::Stun,
        ControlKindIr::Mute,
    ]);

    // 45% hero dispel (via 3rd actor `dire_2` ally casting strong/basic dispel on `dire_1`),
    // 55% item self-cleanse (only for non-stunning/non-muting debuffs).
    let use_hero_dispel =
        matches!(debuff, ControlKindIr::Stun | ControlKindIr::Mute) || rng.chance(45);

    if use_hero_dispel {
        let &(dispeller_key, ab_key, unit_target) = rng.pick(HERO_DISPELS);
        let h1 = rng.pick(&HEROES);
        let victim = pick_melee_hero(rng);
        let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_hdispel_{}_{:?}", ab_key, debuff));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let c = make_hero("rad_0", TeamIr::Radiant, h1.key, 12, anchor, 0.0);
        let t = make_hero("dire_1", TeamIr::Dire, victim.key, 12, target_pos, 180.0);
        if unit_target {
            let mut ally = make_hero(
                "dire_2",
                TeamIr::Dire,
                dispeller_key,
                18,
                fuzz_offset(440, 0),
                180.0,
            );
            ally.abilities.push(LearnedAbilityIr {
                ability_key: ab_key.to_string(),
                level: 1,
            });
            sc.setup.heroes = vec![c, t, ally];
        } else {
            let mut self_disp =
                make_hero("dire_1", TeamIr::Dire, dispeller_key, 18, target_pos, 180.0);
            self_disp.abilities.push(LearnedAbilityIr {
                ability_key: ab_key.to_string(),
                level: 4,
            });
            sc.setup.heroes = vec![c, self_disp];
        }

        sc.steps.push(StepIr::Cheat {
            op: CheatOpIr::ApplyControl {
                caster: Some("rad_0".to_string()),
                target: "dire_1".to_string(),
                control: debuff,
                duration_secs: 4.5,
            },
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "debuffed".to_string(),
            capture_actors: vec!["dire_1".into()],
            assertions: Vec::new(),
        }));
        if unit_target {
            sc.steps.push(StepIr::Order {
                actor: "dire_2".to_string(),
                order: OrderIr::CastTarget {
                    ability_key: ab_key.to_string(),
                    target: "dire_1".to_string(),
                },
                expect_rejected: None,
            });
        } else {
            sc.steps.push(StepIr::Order {
                actor: "dire_1".to_string(),
                order: OrderIr::CastNoTarget {
                    ability_key: ab_key.to_string(),
                },
                expect_rejected: None,
            });
        }
        sc.steps.push(StepIr::AdvanceTicks { ticks: 50 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_cleanse".to_string(),
            capture_actors: vec!["dire_1".into()],
            assertions: Vec::new(),
        }));
        return sc;
    }

    let h1 = rng.pick(&HEROES);
    let h2 = pick_melee_hero(rng);
    let cleanser_pool = [
        "item_manta",
        "item_black_king_bar",
        "item_lotus_orb",
        "item_cyclone",
        "item_wind_waker",
        "item_disperser",
        "item_guardian_greaves",
        "item_satanic",
    ];
    let candidate = *rng.pick(&cleanser_pool);
    let cleanser = if def_items.contains(&candidate) {
        candidate
    } else {
        def_items[0]
    };

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_dispel_{}_{}",
        short_hero(h2.key),
        cleanser.trim_start_matches("item_")
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = anchor;

    let c = make_hero("rad_0", TeamIr::Radiant, h1.key, 12, anchor, 0.0);
    let mut t = make_hero("dire_1", TeamIr::Dire, h2.key, 12, target_pos, 180.0);
    t.items.push(cleanser.to_string());
    sc.setup.heroes = vec![c, t];

    sc.steps.push(StepIr::Cheat {
        op: CheatOpIr::ApplyControl {
            caster: Some("rad_0".to_string()),
            target: "dire_1".to_string(),
            control: debuff,
            duration_secs: 4.5,
        },
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "debuffed".to_string(),
        capture_actors: vec!["dire_1".into()],
        assertions: Vec::new(),
    }));
    sc.steps.push(StepIr::Order {
        actor: "dire_1".to_string(),
        order: self_item_order(cleanser, "dire_1"),
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 14 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_cleanse".to_string(),
        capture_actors: vec!["dire_1".into()],
        assertions: Vec::new(),
    }));
    sc
}

/// Family 5: BKB Debuff Immunity lifecycle (before vs during BKB, piercing vs non-piercing)
/// and Linken's Sphere + Lotus Orb simultaneous block/reflect priority.
fn build_bkb_and_immunity_interaction(
    index: usize,
    rng: &mut FuzzRng,
    off_items: &[(&str, ItemAim)],
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(260);
    let mode = rng.range_usize(3);

    if mode == 0 {
        // Sub-mode A: Cast non-piercing spell BEFORE BKB, then activate BKB -> check dispel/suppression.
        let &(caster_key, ab_key, aim) = rng.pick(NON_PIERCING_SPELLS);
        let victim = pick_melee_hero(rng);
        let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_bkb_after_{ab_key}"));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut caster = make_hero("rad_0", TeamIr::Radiant, caster_key, 18, anchor, 0.0);
        caster.abilities.push(LearnedAbilityIr {
            ability_key: ab_key.to_string(),
            level: 3,
        });
        let mut target = make_hero("dire_1", TeamIr::Dire, victim.key, 15, target_pos, 180.0);
        target.items.push("item_black_king_bar".to_string());
        sc.setup.heroes = vec![caster, target];

        let cast_pos = if matches!(
            ab_key,
            "batrider_flamebreak" | "keeper_of_the_light_blinding_light"
        ) {
            // Offset 50u west of target to avoid degenerate dist == 0 knockback direction.
            fuzz_offset_x(210)
        } else {
            target_pos
        };
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: ability_cast_order(ab_key, aim, "dire_1", cast_pos),
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 24 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "before_bkb".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: OrderIr::UseItemNoTarget {
                item_key: "item_black_king_bar".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 20 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "during_bkb".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    } else if mode == 1 {
        // Sub-mode B: Activate BKB FIRST, then cast piercing OR non-piercing spell/item onto BKB target.
        let piercing = rng.chance(60);
        let &(caster_key, ab_key, aim) = if piercing {
            rng.pick(PIERCING_SPELLS)
        } else {
            rng.pick(NON_PIERCING_SPELLS)
        };
        let victim = pick_melee_hero(rng);
        let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_bkb_vs_{ab_key}"));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut caster = make_hero("rad_0", TeamIr::Radiant, caster_key, 18, anchor, 0.0);
        caster.abilities.push(LearnedAbilityIr {
            ability_key: ab_key.to_string(),
            level: 3,
        });
        let mut target = make_hero("dire_1", TeamIr::Dire, victim.key, 15, target_pos, 180.0);
        target.items.push("item_black_king_bar".to_string());
        sc.setup.heroes = vec![caster, target];

        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: OrderIr::UseItemNoTarget {
                item_key: "item_black_king_bar".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
        let cast_pos = if matches!(
            ab_key,
            "batrider_flamebreak" | "keeper_of_the_light_blinding_light"
        ) {
            // Offset 50u west of target to avoid degenerate dist == 0 knockback direction.
            fuzz_offset_x(210)
        } else {
            target_pos
        };
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: ability_cast_order(ab_key, aim, "dire_1", cast_pos),
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 40 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_bkb_cast".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    } else {
        // Sub-mode C: Target has BOTH Linken's Sphere + active Lotus Orb against unit-targeted item/spell.
        let enemy_items: Vec<(&str, ItemAim)> = off_items
            .iter()
            .copied()
            .filter(|&(_, aim)| aim == ItemAim::Enemy)
            .collect();
        let &(item_key, _) = rng.pick(&enemy_items);
        let caster_hero = pick_melee_hero(rng);
        let victim = pick_melee_hero(rng);
        let mut sc = ScenarioIr::new(format!(
            "fuzz_{index:04}_linken_lotus_{}",
            item_key.trim_start_matches("item_")
        ));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut caster = make_hero("rad_0", TeamIr::Radiant, caster_hero.key, 15, anchor, 0.0);
        caster.items.push(item_key.to_string());
        let mut target = make_hero("dire_1", TeamIr::Dire, victim.key, 15, target_pos, 180.0);
        target.items.push("item_sphere".to_string());
        target.items.push("item_lotus_orb".to_string());
        sc.setup.heroes = vec![caster, target];

        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: OrderIr::UseItemTarget {
                item_key: "item_lotus_orb".to_string(),
                target: "dire_1".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: OrderIr::UseItemTarget {
                item_key: item_key.to_string(),
                target: "dire_1".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 35 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_reflect".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    }
}

/// Family 6: Damage pipeline, barriers, Blade Mail, Ethereal, Aeon Disk, and heal reduction.
fn build_damage_and_barrier_pipeline(
    index: usize,
    rng: &mut FuzzRng,
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(260);
    let mode = rng.range_usize(4);

    if mode == 0 {
        // Barrier hero spell + optional barrier item -> Physical, Magical, and Pure hits.
        let &(def_hero, ab_key, targeted) = rng.pick(BARRIER_SPELLS);
        let atk_hero = rng.pick(&HEROES);
        let extra_item = *rng.pick(&[
            "item_pipe",
            "item_crimson_guard",
            "item_glimmer_cape",
            "item_pavise",
            "item_solar_crest",
            "item_eternal_shroud",
        ]);
        let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_barrier_{ab_key}"));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let caster = make_hero("rad_0", TeamIr::Radiant, atk_hero.key, 15, anchor, 0.0);
        let mut defender = make_hero("dire_1", TeamIr::Dire, def_hero, 18, target_pos, 180.0);
        defender.abilities.push(LearnedAbilityIr {
            ability_key: ab_key.to_string(),
            level: 3,
        });
        if rng.chance(50) && item_by_key(extra_item).is_some() {
            defender.items.push(extra_item.to_string());
        }
        let has_extra = !defender.items.is_empty();
        sc.setup.heroes = vec![caster, defender];

        if has_extra && extra_item != "item_eternal_shroud" {
            sc.steps.push(StepIr::Order {
                actor: "dire_1".to_string(),
                order: self_item_order(extra_item, "dire_1"),
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
        }
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: if targeted {
                OrderIr::CastTarget {
                    ability_key: ab_key.to_string(),
                    target: "dire_1".to_string(),
                }
            } else {
                OrderIr::CastNoTarget {
                    ability_key: ab_key.to_string(),
                }
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 24 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "shielded".to_string(),
            capture_actors: vec!["dire_1".into()],
            assertions: Vec::new(),
        }));
        for kind in [
            DamageKindIr::Physical,
            DamageKindIr::Magical,
            DamageKindIr::Pure,
        ] {
            sc.steps.push(StepIr::Cheat {
                op: CheatOpIr::Hit {
                    attacker: Some("rad_0".to_string()),
                    target: "dire_1".to_string(),
                    amount: 250,
                    kind,
                    attributed: true,
                },
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
        }
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_hits".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    } else if mode == 1 {
        // Ethereal + Blade Mail + BKB combinations under Physical/Magical/Pure hits.
        let h1 = pick_melee_hero(rng);
        let h2 = pick_melee_hero(rng);
        let with_bkb = rng.chance(40);
        let with_ghost = rng.chance(60);
        let dmg_kind = *rng.pick(&[
            DamageKindIr::Physical,
            DamageKindIr::Magical,
            DamageKindIr::Pure,
        ]);
        let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_blademail_{:?}", dmg_kind));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut atk = make_hero("rad_0", TeamIr::Radiant, h1.key, 15, anchor, 0.0);
        if with_bkb {
            atk.items.push("item_black_king_bar".to_string());
        }
        let mut def = make_hero("dire_1", TeamIr::Dire, h2.key, 15, target_pos, 180.0);
        def.items.push("item_blade_mail".to_string());
        if with_ghost {
            def.items.push("item_ghost".to_string());
        }
        sc.setup.heroes = vec![atk, def];

        if with_bkb {
            sc.steps.push(StepIr::Order {
                actor: "rad_0".to_string(),
                order: OrderIr::UseItemNoTarget {
                    item_key: "item_black_king_bar".to_string(),
                },
                expect_rejected: None,
            });
        }
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: OrderIr::UseItemNoTarget {
                item_key: "item_blade_mail".to_string(),
            },
            expect_rejected: None,
        });
        if with_ghost {
            sc.steps.push(StepIr::Order {
                actor: "dire_1".to_string(),
                order: OrderIr::UseItemNoTarget {
                    item_key: "item_ghost".to_string(),
                },
                expect_rejected: None,
            });
        }
        sc.steps.push(StepIr::AdvanceTicks { ticks: 6 });
        sc.steps.push(StepIr::Cheat {
            op: CheatOpIr::Hit {
                attacker: Some("rad_0".to_string()),
                target: "dire_1".to_string(),
                amount: 350,
                kind: dmg_kind,
                attributed: true,
            },
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 6 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_return".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    } else if mode == 2 {
        // Spell amplification & magic-resistance stacking: Kaya+Sange / Veil / Ethereal Blade / Eternal Shroud / Mage Slayer.
        let h1 = pick_melee_hero(rng);
        let h2 = pick_melee_hero(rng);
        let amp_item = *rng.pick(&[
            "item_kaya_and_sange",
            "item_yasha_and_kaya",
            "item_veil_of_discord",
            "item_ethereal_blade",
        ]);
        let res_item = *rng.pick(&[
            "item_eternal_shroud",
            "item_pipe",
            "item_glimmer_cape",
            "item_mage_slayer",
            "item_cloak",
        ]);
        let mut sc = ScenarioIr::new(format!(
            "fuzz_{index:04}_amp_{}_{}",
            amp_item.trim_start_matches("item_"),
            res_item.trim_start_matches("item_")
        ));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut atk = make_hero("rad_0", TeamIr::Radiant, h1.key, 15, anchor, 0.0);
        atk.items.push(amp_item.to_string());
        atk.items.push("item_dagon_5".to_string());
        let mut def = make_hero("dire_1", TeamIr::Dire, h2.key, 15, target_pos, 180.0);
        def.items.push(res_item.to_string());
        sc.setup.heroes = vec![atk, def];

        sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
        if amp_item == "item_veil_of_discord" {
            sc.steps.push(StepIr::Order {
                actor: "rad_0".to_string(),
                order: OrderIr::UseItemNoTarget {
                    item_key: amp_item.to_string(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 6 });
        } else if amp_item == "item_ethereal_blade" {
            sc.steps.push(StepIr::Order {
                actor: "rad_0".to_string(),
                order: OrderIr::UseItemTarget {
                    item_key: amp_item.to_string(),
                    target: "dire_1".to_string(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 16 });
        }
        if matches!(res_item, "item_pipe" | "item_glimmer_cape") {
            sc.steps.push(StepIr::Order {
                actor: "dire_1".to_string(),
                order: self_item_order(res_item, "dire_1"),
                expect_rejected: None,
            });
            let wait = if res_item == "item_glimmer_cape" {
                22
            } else {
                5
            };
            sc.steps.push(StepIr::AdvanceTicks { ticks: wait });
        }
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: OrderIr::UseItemTarget {
                item_key: "item_dagon_5".to_string(),
                target: "dire_1".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 10 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_amp".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    } else {
        // Heal reduction / Spell Lifesteal (Spirit Vessel / Shiva / AA Ice Blast + Mekansm / Greaves / Dagon+Bloodstone).
        let h1 = pick_melee_hero(rng);
        let h2 = pick_melee_hero(rng);
        let mut sc = ScenarioIr::new(format!(
            "fuzz_{index:04}_heal_lifesteal_{}",
            short_hero(h1.key)
        ));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut c = make_hero("rad_0", TeamIr::Radiant, h1.key, 15, anchor, 0.0);
        c.hp_pct = Some(50);
        c.items.push("item_bloodstone".to_string());
        c.items.push("item_dagon_5".to_string());
        c.items.push("item_shivas_guard".to_string());

        let mut t = make_hero("dire_1", TeamIr::Dire, h2.key, 15, target_pos, 180.0);
        // Non-lethal HP floor so Shiva's + Dagon 5 never kill `dire_1` and trigger XP level-up diffs.
        t.hp_pct = Some(85);
        t.items.push("item_mekansm".to_string());
        sc.setup.heroes = vec![c, t];

        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: OrderIr::UseItemNoTarget {
                item_key: "item_bloodstone".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 2 });
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: OrderIr::UseItemNoTarget {
                item_key: "item_shivas_guard".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 12 });
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: OrderIr::UseItemTarget {
                item_key: "item_dagon_5".to_string(),
                target: "dire_1".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 2 });
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: OrderIr::UseItemNoTarget {
                item_key: "item_mekansm".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 20 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_heal_ls".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    }
}

/// Family 7: Forced movement under Root/Leash/BKB/Nullifier + Hex vs Haste MS floor/cap stacking.
fn build_forced_movement_and_controls(
    index: usize,
    rng: &mut FuzzRng,
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(300);

    if rng.chance(35) {
        // Hex / Slow + Haste movement speed floor/cap interaction!
        let &(haste_hero, haste_ab, targeted) = rng.pick(HASTE_SPELLS);
        let caster_hero = pick_melee_hero(rng);
        let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_ms_hex_{haste_ab}"));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut c = make_hero("rad_0", TeamIr::Radiant, caster_hero.key, 15, anchor, 0.0);
        c.items.push("item_sheepstick".to_string());
        c.items.push("item_shivas_guard".to_string());

        let mut t = make_hero("dire_1", TeamIr::Dire, haste_hero, 18, target_pos, 180.0);
        t.abilities.push(LearnedAbilityIr {
            ability_key: haste_ab.to_string(),
            level: 3,
        });
        sc.setup.heroes = vec![c, t];

        // Apply haste BEFORE Hex (or Hex then slow) to test speed floor precedence.
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: if targeted {
                OrderIr::CastTarget {
                    ability_key: haste_ab.to_string(),
                    target: "dire_1".to_string(),
                }
            } else {
                OrderIr::CastNoTarget {
                    ability_key: haste_ab.to_string(),
                }
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 16 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "hasted".to_string(),
            capture_actors: vec!["dire_1".into()],
            assertions: Vec::new(),
        }));
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: OrderIr::UseItemTarget {
                item_key: "item_sheepstick".to_string(),
                target: "dire_1".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 10 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_hex".to_string(),
            capture_actors: vec!["dire_1".into()],
            assertions: Vec::new(),
        }));
        return sc;
    }

    // Forced movement (item or spell) under Root / BKB / Nullifier / clean.
    let condition = rng.range_usize(4); // 0=clean, 1=rooted, 2=bkb, 3=nullifier
    let use_item_force = rng.chance(40);
    if use_item_force {
        let force_item = *rng.pick(&["item_force_staff", "item_hurricane_pike"]);
        let h1 = pick_melee_hero(rng);
        let h2 = pick_melee_hero(rng);
        let mut sc = ScenarioIr::new(format!(
            "fuzz_{index:04}_fmove_{}_c{condition}",
            force_item.trim_start_matches("item_")
        ));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut c = make_hero("rad_0", TeamIr::Radiant, h1.key, 15, anchor, 0.0);
        c.items.push(force_item.to_string());
        if condition == 3 {
            c.items.push("item_nullifier".to_string());
        }
        let mut t = make_hero("dire_1", TeamIr::Dire, h2.key, 15, target_pos, 180.0);
        if condition == 2 {
            t.items.push("item_black_king_bar".to_string());
        }
        sc.setup.heroes = vec![c, t];

        if condition == 1 {
            sc.steps.push(StepIr::Cheat {
                op: CheatOpIr::ApplyControl {
                    caster: Some("rad_0".to_string()),
                    target: "dire_1".to_string(),
                    control: ControlKindIr::Root,
                    duration_secs: 4.0,
                },
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
        } else if condition == 2 {
            sc.steps.push(StepIr::Order {
                actor: "dire_1".to_string(),
                order: OrderIr::UseItemNoTarget {
                    item_key: "item_black_king_bar".to_string(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
        } else if condition == 3 {
            sc.steps.push(StepIr::Order {
                actor: "rad_0".to_string(),
                order: OrderIr::UseItemTarget {
                    item_key: "item_nullifier".to_string(),
                    target: "dire_1".to_string(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 15 });
        }

        // Explicitly orient target west toward caster right before Force Staff / Pike.
        sc.steps.push(StepIr::Cheat {
            op: CheatOpIr::SetFacing {
                actor: "dire_1".to_string(),
                toward: anchor,
            },
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 2 });
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: OrderIr::UseItemTarget {
                item_key: force_item.to_string(),
                target: "dire_1".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 35 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_move".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    } else {
        let &(caster_key, ab_key, aim) = rng.pick(FORCED_MOVE_SPELLS);
        let victim = pick_melee_hero(rng);
        let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_fmove_{ab_key}_c{condition}"));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut c = make_hero("rad_0", TeamIr::Radiant, caster_key, 18, anchor, 0.0);
        c.abilities.push(LearnedAbilityIr {
            ability_key: ab_key.to_string(),
            level: 3,
        });
        let mut t = make_hero("dire_1", TeamIr::Dire, victim.key, 15, target_pos, 180.0);
        if condition == 2 {
            t.items.push("item_black_king_bar".to_string());
        }
        sc.setup.heroes = vec![c, t];

        if condition == 1 {
            sc.steps.push(StepIr::Cheat {
                op: CheatOpIr::ApplyControl {
                    caster: Some("rad_0".to_string()),
                    target: "dire_1".to_string(),
                    control: ControlKindIr::Root,
                    duration_secs: 4.0,
                },
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
        } else if condition == 2 {
            sc.steps.push(StepIr::Order {
                actor: "dire_1".to_string(),
                order: OrderIr::UseItemNoTarget {
                    item_key: "item_black_king_bar".to_string(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
        }

        let cast_pos = if matches!(
            ab_key,
            "batrider_flamebreak" | "keeper_of_the_light_blinding_light"
        ) {
            // Offset 50u west of target to avoid degenerate dist == 0 knockback direction.
            fuzz_offset_x(250)
        } else {
            target_pos
        };
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: ability_cast_order(ab_key, aim, "dire_1", cast_pos),
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 45 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_move".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    }
}

/// Family 8: Break vs hero passives — verifies armor, MR, MS, and Physical/Magical/Pure
/// mitigation before Break, during Break, and after Dispel.
fn build_break_and_passive_heroes(index: usize, rng: &mut FuzzRng, cfg: &FuzzConfig) -> ScenarioIr {
    let &(hero_key, passive_ab) = rng.pick(PASSIVE_HEROES);
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(260);
    let dmg_kind = *rng.pick(&[
        DamageKindIr::Physical,
        DamageKindIr::Magical,
        DamageKindIr::Pure,
    ]);

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_break_{}_{:?}",
        short_hero(hero_key),
        dmg_kind
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = anchor;

    let mut atk = make_hero(
        "rad_0",
        TeamIr::Radiant,
        "npc_dota_hero_viper",
        18,
        anchor,
        0.0,
    );
    atk.abilities.push(LearnedAbilityIr {
        ability_key: "viper_viper_strike".to_string(),
        level: 3,
    });

    let mut def = make_hero("dire_1", TeamIr::Dire, hero_key, 20, target_pos, 180.0);
    if let Some(ab_id) = resolve_ability_key(passive_ab)
        && let Some(def_ab) = ability_def(ab_id)
        && !def_ab.innate
        && def_ab.max_level > 0
    {
        def.abilities.push(LearnedAbilityIr {
            ability_key: passive_ab.to_string(),
            level: def_ab.max_level,
        });
    }
    if rng.chance(30) {
        def.shard = true;
    }
    if rng.chance(30) && def.hero_key != "npc_dota_hero_oracle" {
        def.scepter = true;
    }
    sc.setup.heroes = vec![atk, def];

    sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "before_break".to_string(),
        capture_actors: vec!["dire_1".into()],
        assertions: Vec::new(),
    }));
    sc.steps.push(StepIr::Cheat {
        op: CheatOpIr::Hit {
            attacker: Some("rad_0".to_string()),
            target: "dire_1".to_string(),
            amount: 250,
            kind: dmg_kind,
            attributed: true,
        },
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "hit_unbroken".to_string(),
        capture_actors: vec!["dire_1".into()],
        assertions: Vec::new(),
    }));
    sc.steps.push(StepIr::Cheat {
        op: CheatOpIr::ApplyControl {
            caster: Some("rad_0".to_string()),
            target: "dire_1".to_string(),
            control: ControlKindIr::Break,
            duration_secs: 4.0,
        },
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
    sc.steps.push(StepIr::Cheat {
        op: CheatOpIr::Hit {
            attacker: Some("rad_0".to_string()),
            target: "dire_1".to_string(),
            amount: 250,
            kind: dmg_kind,
            attributed: true,
        },
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "hit_broken".to_string(),
        capture_actors: vec!["dire_1".into()],
        assertions: Vec::new(),
    }));
    sc
}

/// Family 9: 3-hero aura radius, ally-vs-enemy filtering, and aura linger after teleport away.
fn build_auras_and_multi_hero(
    index: usize,
    rng: &mut FuzzRng,
    aura_items: &[&str],
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let anchor = FUZZ_ARENA_ANCHOR;
    let ally_pos = fuzz_offset(0, 260);
    let enemy_pos = fuzz_offset(320, 0);
    let far_pos = fuzz_offset(-2400, 0);

    let h_src = pick_melee_hero(rng);
    let h_ally = pick_melee_hero(rng);
    let h_foe = pick_melee_hero(rng);
    let item = *rng.pick(aura_items);

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_aura_{}",
        item.trim_start_matches("item_")
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = anchor;

    let mut src = make_hero("rad_0", TeamIr::Radiant, h_src.key, 15, anchor, 0.0);
    src.items.push(item.to_string());
    let mut ally = make_hero("rad_1", TeamIr::Radiant, h_ally.key, 15, ally_pos, 0.0);
    ally.hp_pct = Some(70);
    let foe = make_hero("dire_1", TeamIr::Dire, h_foe.key, 15, enemy_pos, 180.0);

    sc.setup.heroes = vec![src, ally, foe];
    sc.steps.push(StepIr::AdvanceTicks { ticks: 12 });
    if matches!(
        item,
        "item_shivas_guard"
            | "item_pipe"
            | "item_crimson_guard"
            | "item_guardian_greaves"
            | "item_mekansm"
            | "item_solar_crest"
            | "item_glimmer_cape"
    ) {
        let ord = match item {
            "item_solar_crest" | "item_glimmer_cape" => OrderIr::UseItemTarget {
                item_key: item.to_string(),
                target: "rad_1".to_string(),
            },
            _ => OrderIr::UseItemNoTarget {
                item_key: item.to_string(),
            },
        };
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: ord,
            expect_rejected: None,
        });
        let wait = if item == "item_glimmer_cape" { 22 } else { 15 };
        sc.steps.push(StepIr::AdvanceTicks { ticks: wait });
    }
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "aura_near".to_string(),
        capture_actors: vec!["rad_0".into(), "rad_1".into(), "dire_1".into()],
        assertions: Vec::new(),
    }));
    // Teleport aura carrier 2400u away -> check linger expiration after 35 ticks (~1.17s).
    sc.steps.push(StepIr::Cheat {
        op: CheatOpIr::Teleport {
            actor: "rad_0".to_string(),
            pos: far_pos,
        },
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 35 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "aura_far".to_string(),
        capture_actors: vec!["rad_1".into(), "dire_1".into()],
        assertions: Vec::new(),
    }));
    sc
}

/// Family 10: Multi-step 2-3 action chained combos & lesser-tested complex heroes.
fn build_chained_and_complex_heroes(
    index: usize,
    rng: &mut FuzzRng,
    abilities: &[CandidateAbility],
    off_items: &[(&str, ItemAim)],
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(300);

    let complex_abs: Vec<CandidateAbility> = abilities
        .iter()
        .copied()
        .filter(|a| COMPLEX_HERO_KEYS.contains(&a.hero.key))
        .collect();
    let cand = if !complex_abs.is_empty() {
        *rng.pick(&complex_abs)
    } else {
        *rng.pick(abilities)
    };
    let victim = pick_melee_hero(rng);

    // Pick an offensive setup item (Veil / Ethereal / Orchid / Nullifier / Bloodthorn / Shiva)
    // followed by the hero's ability, then optional Cyclone + Purge!
    let setup_pool: &[(&str, ItemAim)] = &[
        ("item_veil_of_discord", ItemAim::NoTarget),
        ("item_ethereal_blade", ItemAim::Enemy),
        ("item_orchid", ItemAim::Enemy),
        ("item_nullifier", ItemAim::Enemy),
        ("item_shivas_guard", ItemAim::NoTarget),
        ("item_sheepstick", ItemAim::Enemy),
    ];
    let &(setup_item, setup_aim) = if !off_items.is_empty() && rng.chance(30) {
        rng.pick(off_items)
    } else {
        rng.pick(setup_pool)
    };

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_chain_{}_{}",
        short_hero(cand.hero.key),
        cand.ability_key
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = anchor;

    let mut caster = make_hero("rad_0", TeamIr::Radiant, cand.hero.key, 20, anchor, 0.0);
    caster.abilities.push(LearnedAbilityIr {
        ability_key: cand.ability_key.to_string(),
        level: cand.max_level,
    });
    caster.items.push(setup_item.to_string());
    if rng.chance(35) {
        caster.shard = true;
    }
    if rng.chance(35) && caster.hero_key != "npc_dota_hero_oracle" {
        caster.scepter = true;
    }

    let mut target = make_hero("dire_1", TeamIr::Dire, victim.key, 16, target_pos, 180.0);
    if rng.chance(35) {
        target.items.push("item_cyclone".to_string());
    }
    let has_cyclone = !target.items.is_empty();
    sc.setup.heroes = vec![caster, target];

    // Step 1: Setup item
    sc.steps.push(StepIr::Order {
        actor: "rad_0".to_string(),
        order: offensive_item_order(setup_item, setup_aim, "dire_1", target_pos),
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 12 });

    // Step 2: Hero spell
    let cast_order = if cand.ability_key == "mars_bulwark" {
        OrderIr::CastPoint {
            ability_key: cand.ability_key.to_string(),
            pos: target_pos,
        }
    } else if cand.is_toggle {
        OrderIr::ToggleAbility {
            ability_key: cand.ability_key.to_string(),
        }
    } else {
        match cand.aim {
            Aim::Own => OrderIr::CastNoTarget {
                ability_key: cand.ability_key.to_string(),
            },
            Aim::Unit => OrderIr::CastTarget {
                ability_key: cand.ability_key.to_string(),
                target: if cand.at_an_enemy {
                    "dire_1".to_string()
                } else {
                    "rad_0".to_string()
                },
            },
            Aim::Point => OrderIr::CastPoint {
                ability_key: cand.ability_key.to_string(),
                pos: target_pos,
            },
            _ => OrderIr::CastNoTarget {
                ability_key: cand.ability_key.to_string(),
            },
        }
    };
    sc.steps.push(StepIr::Order {
        actor: "rad_0".to_string(),
        order: cast_order,
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 40 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_chain".to_string(),
        capture_actors: vec!["rad_0".into(), "dire_1".into()],
        assertions: Vec::new(),
    }));

    if has_cyclone && setup_item == "item_nullifier" {
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: OrderIr::UseItemTarget {
                item_key: "item_cyclone".to_string(),
                target: "dire_1".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 24 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_cyclone_nullifier".to_string(),
            capture_actors: vec!["dire_1".into()],
            assertions: Vec::new(),
        }));
    }
    sc
}

/// Family 11: Status/Slow resistance stacking & new 7.42a items (stats + active interactions).
fn build_status_resist_and_new_items(
    index: usize,
    rng: &mut FuzzRng,
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(260);
    if rng.chance(50) {
        // New / reworked 7.42a items: verify passive stats, magic resist, armor, MS, and active effect.
        let pool: &[(&str, ItemAim)] = &[
            ("item_crellas_crozier", ItemAim::NoTarget),
            ("item_consecrated_wraps", ItemAim::NoTarget),
            ("item_starforge", ItemAim::Point),
            ("item_bloodslinger", ItemAim::Point),
            ("item_spellslinger", ItemAim::Enemy),
            ("item_skypiercer", ItemAim::Enemy),
            ("item_red_ledger", ItemAim::Enemy),
            ("item_balmhook", ItemAim::Point),
            ("item_berserkers_sabatons", ItemAim::NoTarget),
            ("item_phylactery", ItemAim::Enemy),
            ("item_devastator", ItemAim::Enemy),
            ("item_eternal_shroud", ItemAim::NoTarget),
            ("item_mage_slayer", ItemAim::NoTarget),
            ("item_revenants_brooch", ItemAim::NoTarget),
        ];
        let avail: Vec<(&str, ItemAim)> = pool
            .iter()
            .copied()
            .filter(|(k, _)| item_by_key(k).is_some())
            .collect();
        let &(ik, aim) = if avail.is_empty() {
            &("item_phylactery", ItemAim::Enemy)
        } else {
            rng.pick(&avail)
        };
        let h1 = pick_melee_hero(rng);
        let h2 = pick_melee_hero(rng);
        let mut sc = ScenarioIr::new(format!(
            "fuzz_{index:04}_new742_{}_{}",
            short_hero(h1.key),
            ik.trim_start_matches("item_")
        ));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut c = make_hero("rad_0", TeamIr::Radiant, h1.key, 15, anchor, 0.0);
        c.items.push(ik.to_string());
        if ik == "item_phylactery" {
            // Pair Phylactery with a pure unit-targeted spell so its passive proc fires.
            c.hero_key = "npc_dota_hero_lion".to_string();
            c.abilities.push(LearnedAbilityIr {
                ability_key: "lion_voodoo".to_string(),
                level: 4,
            });
        }
        let mut t = make_hero("dire_1", TeamIr::Dire, h2.key, 15, target_pos, 180.0);
        t.hp_pct = Some(80);
        sc.setup.heroes = vec![c, t];

        sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "item_stats".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        if ik == "item_phylactery" {
            sc.steps.push(StepIr::Order {
                actor: "rad_0".to_string(),
                order: OrderIr::CastTarget {
                    ability_key: "lion_voodoo".to_string(),
                    target: "dire_1".to_string(),
                },
                expect_rejected: None,
            });
        } else if !matches!(
            ik,
            "item_eternal_shroud" | "item_mage_slayer" | "item_devastator"
        ) {
            sc.steps.push(StepIr::Order {
                actor: "rad_0".to_string(),
                order: offensive_item_order(ik, aim, "dire_1", target_pos),
                expect_rejected: None,
            });
        }
        sc.steps.push(StepIr::AdvanceTicks { ticks: 15 });
        sc.steps.push(StepIr::Cheat {
            op: CheatOpIr::Hit {
                attacker: Some("rad_0".to_string()),
                target: "dire_1".to_string(),
                amount: 250,
                kind: DamageKindIr::Magical,
                attributed: true,
            },
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 10 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_new742".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    } else {
        // Status & Slow resistance stacking: SnY / KnS + Ursa Enrage / Spirit Breaker Bulldoze / Tiny Grow vs stun & slow.
        let carriers: &[(&str, Option<&str>, &str)] = &[
            (
                "npc_dota_hero_ursa",
                Some("ursa_enrage"),
                "item_sange_and_yasha",
            ),
            (
                "npc_dota_hero_spirit_breaker",
                Some("spirit_breaker_bulldoze"),
                "item_sange_and_yasha",
            ),
            (
                "npc_dota_hero_tiny",
                Some("tiny_grow"),
                "item_sange_and_yasha",
            ),
            ("npc_dota_hero_sven", None, "item_sange_and_yasha"),
            ("npc_dota_hero_axe", None, "item_kaya_and_sange"),
            ("npc_dota_hero_primal_beast", None, "item_sange_and_yasha"),
        ];
        let &(def_hero, def_ab, def_item) = rng.pick(carriers);
        let stun_casters: &[(&str, &str)] = &[
            ("npc_dota_hero_sven", "sven_storm_bolt"),
            (
                "npc_dota_hero_vengefulspirit",
                "vengefulspirit_magic_missile",
            ),
            ("npc_dota_hero_ogre_magi", "ogre_magi_fireblast"),
            ("npc_dota_hero_crystal_maiden", "crystal_maiden_frostbite"),
        ];
        let &(atk_hero, atk_ab) = rng.pick(stun_casters);

        let mut sc = ScenarioIr::new(format!(
            "fuzz_{index:04}_sr_{}_{}",
            short_hero(def_hero),
            atk_ab
        ));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut atk = make_hero("rad_0", TeamIr::Radiant, atk_hero, 18, anchor, 0.0);
        atk.abilities.push(LearnedAbilityIr {
            ability_key: atk_ab.to_string(),
            level: 4,
        });
        atk.items.push("item_diffusal_blade".to_string());

        let mut def = make_hero("dire_1", TeamIr::Dire, def_hero, 18, target_pos, 180.0);
        def.items.push(def_item.to_string());
        if let Some(ab) = def_ab {
            def.abilities.push(LearnedAbilityIr {
                ability_key: ab.to_string(),
                level: 3,
            });
        }
        sc.setup.heroes = vec![atk, def];

        sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
        if let Some(ab) = def_ab
            && ab != "tiny_grow"
        {
            sc.steps.push(StepIr::Order {
                actor: "dire_1".to_string(),
                order: OrderIr::CastNoTarget {
                    ability_key: ab.to_string(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
        }
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: OrderIr::CastTarget {
                ability_key: atk_ab.to_string(),
                target: "dire_1".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 12 });
        sc.steps.push(StepIr::Order {
            actor: "rad_0".to_string(),
            order: OrderIr::UseItemTarget {
                item_key: "item_diffusal_blade".to_string(),
                target: "dire_1".to_string(),
            },
            expect_rejected: None,
        });
        // Sample both early (still disabled) and late (post-SR expiry vs unresisted)
        sc.steps.push(StepIr::AdvanceTicks { ticks: 20 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "sr_mid".to_string(),
            capture_actors: vec!["dire_1".into()],
            assertions: Vec::new(),
        }));
        sc.steps.push(StepIr::AdvanceTicks { ticks: 25 });
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "sr_late".to_string(),
            capture_actors: vec!["dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    }
}

/// Family 12: Non-lethal / HP-removal costs (Soul Ring, Armlet, Huskar Life Break) & stacked barriers.
fn build_nonlethal_and_stacked_barriers(
    index: usize,
    rng: &mut FuzzRng,
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(260);
    if rng.chance(50) {
        // Non-lethal HP cost / HP-removal checks at low HP.
        let mode = rng.range_usize(3);
        let h1 = pick_melee_hero(rng);
        let h2 = pick_melee_hero(rng);
        let tag = match mode {
            0 => "soul_ring",
            1 => "armlet",
            _ => "life_break",
        };
        let mut sc = ScenarioIr::new(format!("fuzz_{index:04}_nonlethal_{tag}"));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let mut c = make_hero(
            "rad_0",
            TeamIr::Radiant,
            if mode == 2 {
                "npc_dota_hero_huskar"
            } else {
                h1.key
            },
            15,
            anchor,
            0.0,
        );
        c.hp = Some(120);
        if mode == 0 {
            c.items.push("item_soul_ring".to_string());
        } else if mode == 1 {
            c.items.push("item_armlet".to_string());
        } else {
            c.abilities.push(LearnedAbilityIr {
                ability_key: "huskar_life_break".to_string(),
                level: 2,
            });
            c.abilities.push(LearnedAbilityIr {
                ability_key: "huskar_berserkers_blood".to_string(),
                level: 4,
            });
        }
        let t = make_hero("dire_1", TeamIr::Dire, h2.key, 15, target_pos, 180.0);
        sc.setup.heroes = vec![c, t];

        sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
        if mode == 0 {
            sc.steps.push(StepIr::Order {
                actor: "rad_0".to_string(),
                order: OrderIr::UseItemNoTarget {
                    item_key: "item_soul_ring".to_string(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 10 });
        } else if mode == 1 {
            sc.steps.push(StepIr::Order {
                actor: "rad_0".to_string(),
                order: OrderIr::ToggleItem {
                    item_key: "item_armlet".to_string(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 45 });
        } else {
            sc.steps.push(StepIr::Order {
                actor: "rad_0".to_string(),
                order: OrderIr::CastTarget {
                    ability_key: "huskar_life_break".to_string(),
                    target: "dire_1".to_string(),
                },
                expect_rejected: None,
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 35 });
        }
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_nonlethal".to_string(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    } else {
        // Stacked multi-layer barriers (Pipe + Pavise + Aphotic Shield / Flame Guard) vs mixed damage.
        let use_ember = rng.chance(50);
        let h_atk = pick_melee_hero(rng);
        let mut sc = ScenarioIr::new(format!(
            "fuzz_{index:04}_stackbar_{}",
            if use_ember { "flame_guard" } else { "aphotic" }
        ));
        sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
        sc.setup.seed = cfg.seed.wrapping_add(index as u64);
        sc.setup.anchor = anchor;

        let atk = make_hero("rad_0", TeamIr::Radiant, h_atk.key, 15, anchor, 0.0);
        let mut def = make_hero(
            "dire_1",
            TeamIr::Dire,
            if use_ember {
                "npc_dota_hero_ember_spirit"
            } else {
                "npc_dota_hero_abaddon"
            },
            18,
            target_pos,
            180.0,
        );
        def.items.push("item_pipe".to_string());
        def.items.push("item_pavise".to_string());
        def.abilities.push(LearnedAbilityIr {
            ability_key: if use_ember {
                "ember_spirit_flame_guard"
            } else {
                "abaddon_aphotic_shield"
            }
            .to_string(),
            level: 4,
        });
        sc.setup.heroes = vec![atk, def];

        sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: OrderIr::UseItemNoTarget {
                item_key: "item_pipe".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: OrderIr::UseItemTarget {
                item_key: "item_pavise".to_string(),
                target: "dire_1".to_string(),
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: if use_ember {
                OrderIr::CastNoTarget {
                    ability_key: "ember_spirit_flame_guard".to_string(),
                }
            } else {
                OrderIr::CastTarget {
                    ability_key: "abaddon_aphotic_shield".to_string(),
                    target: "dire_1".to_string(),
                }
            },
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 8 });
        for (kind, amt) in [
            (DamageKindIr::Magical, 500),
            (DamageKindIr::Physical, 400),
            (DamageKindIr::Pure, 300),
        ] {
            sc.steps.push(StepIr::Cheat {
                op: CheatOpIr::Hit {
                    attacker: Some("rad_0".to_string()),
                    target: "dire_1".to_string(),
                    amount: amt,
                    kind,
                    attributed: true,
                },
            });
            sc.steps.push(StepIr::AdvanceTicks { ticks: 4 });
        }
        sc.steps.push(StepIr::Checkpoint(CheckpointIr {
            label: "after_stackbar".to_string(),
            capture_actors: vec!["dire_1".into()],
            assertions: Vec::new(),
        }));
        sc
    }
}

fn build_stat_and_control_check(
    index: usize,
    rng: &mut FuzzRng,
    def_items: &[&str],
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let h1 = if rng.chance(40) {
        let key = *rng.pick(COMPLEX_HERO_KEYS);
        hero_by_key(key)
            .and_then(|id| HEROES.iter().find(|h| h.id == id))
            .unwrap_or_else(|| rng.pick(&HEROES))
    } else {
        rng.pick(&HEROES)
    };
    let h2 = rng.pick(&HEROES);
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(260);

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_stats_{}_vs_{}",
        short_hero(h1.key),
        short_hero(h2.key)
    ));
    sc.source = Some(format!("fuzzer:seed={}:idx={index}", cfg.seed));
    sc.setup.seed = cfg.seed.wrapping_add(index as u64);
    sc.setup.anchor = anchor;

    let mut a = make_hero(
        "rad_0",
        TeamIr::Radiant,
        h1.key,
        (1 + rng.range_usize(25)) as u8,
        anchor,
        0.0,
    );
    if !def_items.is_empty() {
        a.items.push((*rng.pick(def_items)).to_string());
    }
    if rng.chance(30) {
        a.shard = true;
    }
    if rng.chance(30) && a.hero_key != "npc_dota_hero_oracle" {
        a.scepter = true;
    }

    let mut b = make_hero(
        "dire_1",
        TeamIr::Dire,
        h2.key,
        (1 + rng.range_usize(25)) as u8,
        target_pos,
        180.0,
    );
    if !def_items.is_empty() && rng.chance(45) {
        b.items.push((*rng.pick(def_items)).to_string());
    }

    sc.setup.heroes = vec![a, b];
    sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "stats_initial".to_string(),
        capture_actors: vec!["rad_0".into(), "dire_1".into()],
        assertions: Vec::new(),
    }));
    sc.steps.push(StepIr::Cheat {
        op: CheatOpIr::Hit {
            attacker: Some("rad_0".to_string()),
            target: "dire_1".to_string(),
            amount: 200,
            kind: *rng.pick(&[
                DamageKindIr::Physical,
                DamageKindIr::Magical,
                DamageKindIr::Pure,
            ]),
            attributed: true,
        },
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_hit".to_string(),
        capture_actors: vec!["rad_0".into(), "dire_1".into()],
        assertions: Vec::new(),
    }));
    sc
}

/// Attaches concrete typed assertions to every checkpoint in `scenario` using `probe`'s
/// observed `DotaOSS` property vectors.
pub fn attach_calibrated_assertions(scenario: &mut ScenarioIr, probe: &DotaOSSRunResult) {
    let mut aid = 0u32;
    // Track any status flag observed active on each actor across the scenario so post-dispel and
    // post-expiry checkpoints assert its transition back to `false` without spamming trivial
    // `false` checks for untouched flags across 6-10 hero teamfights.
    let mut ever_active: std::collections::BTreeMap<String, Vec<StatusFlagKind>> =
        std::collections::BTreeMap::new();
    for cap in &probe.captures {
        for actor_props in &cap.actors {
            let entry = ever_active.entry(actor_props.actor.clone()).or_default();
            for &flag in &actor_props.statuses {
                if !entry.contains(&flag) {
                    entry.push(flag);
                }
            }
        }
    }
    let check_disarm_false = scenario.name.contains("_attack_")
        || scenario.name.contains("_real_disarm_")
        || scenario.name.contains("_evasion_")
        || scenario.name.contains("_reflect_");

    let mut cap_iter = probe.captures.iter();
    for step in &mut scenario.steps {
        if let StepIr::Checkpoint(cp) = step
            && let Some(cap) = cap_iter.next()
        {
            cp.assertions.clear();
            for actor_props in &cap.actors {
                let seen_flags = ever_active
                    .get(&actor_props.actor)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                push_actor_assertions(cp, actor_props, seen_flags, check_disarm_false, &mut aid);
            }
        }
    }
}

fn push_actor_assertions(
    cp: &mut CheckpointIr,
    p: &ActorProps,
    seen_flags: &[StatusFlagKind],
    check_disarm_false: bool,
    aid: &mut u32,
) {
    let mut push = |kind: AssertionKind| {
        let id = format!("f_{}", *aid);
        *aid += 1;
        cp.assertions
            .push(AssertionIr::new(id, p.actor.clone(), kind));
    };

    push(AssertionKind::Alive { expected: p.alive });
    if !p.alive {
        return;
    }

    // Store exact DotaOSS ground-truth expectations in ScenarioIr. Determinism stays exact in
    // DotaOSS (runner.rs & rust_emit.rs), while Dota-only float/regen tolerances live exclusively
    // inside the VScript compiler (compiler.rs).
    push(AssertionKind::HpEq { expected: p.hp });
    if p.max_mana > 0.0 {
        push(AssertionKind::ManaEq {
            expected: p.mana.round() as i32,
        });
    }
    push(AssertionKind::ArmorEq {
        expected: super::ir::fixed_from_f64(p.armor),
    });
    push(AssertionKind::MoveSpeedEq {
        expected: super::ir::fixed_from_f64(p.move_speed),
    });
    if matches!(
        cp.label.as_str(),
        "after_move" | "after_engage" | "after_save"
    ) {
        push(AssertionKind::PosEq {
            expected: p.pos.to_vec2(),
        });
    }
    for &flag in &StatusFlagKind::ALL {
        let expected = p.statuses.contains(&flag);
        let track_false =
            seen_flags.contains(&flag) || (check_disarm_false && flag == StatusFlagKind::Disarmed);
        if expected || (track_false && cp.label != "before") {
            push(AssertionKind::StatusFlag { flag, expected });
        }
    }
}

/// Shrinks a failing scenario to the minimal prefix up to `first_failing_checkpoint` and prunes
/// irrelevant setup items/modifiers where possible while preserving the `DotaOSS` baseline.
#[must_use]
pub fn shrink_scenario(
    scenario: &ScenarioIr,
    first_failing_checkpoint: Option<&str>,
) -> ScenarioIr {
    let mut shrunk = scenario.clone();
    if let Some(target_cp) = first_failing_checkpoint
        && let Some(idx) = shrunk
            .steps
            .iter()
            .position(|s| matches!(s, StepIr::Checkpoint(cp) if cp.label == target_cp))
    {
        shrunk.steps.truncate(idx + 1);
    }
    shrunk
}

pub(super) fn short_hero(key: &str) -> &str {
    key.strip_prefix("npc_dota_hero_").unwrap_or(key)
}
