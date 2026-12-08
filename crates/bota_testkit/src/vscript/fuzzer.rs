//! Deterministic differential scenario generator & shrinker spanning all 127 heroes,
//! active abilities, defensive/offensive items, statuses, and dispels.

use bota_core::{Behavior, HEROES, HeroDef, ability_def, item_by_key};
use bota_proto::Aim;

use super::ir::{
    ActorProps, AssertionIr, AssertionKind, BotaRunResult, CheatOpIr, CheckpointIr, ControlKindIr,
    HeroSetupIr, LearnedAbilityIr, OrderIr, Pos2, ScenarioIr, StatusFlagKind, StepIr, TeamIr,
};
use super::runner::run_in_bota;

/// Dry, tower-free, flat Radiant open-ground anchor (avoids Wandering Waters stream edges
/// near `ARENA_WEST` so differential fuzz scenarios isolate combat/ability/item parity).
const FUZZ_ARENA_X: i32 = 7500;
const FUZZ_ARENA_Y: i32 = 5000;
const FUZZ_ARENA_ANCHOR: Pos2 = Pos2::new(FUZZ_ARENA_X as f64, FUZZ_ARENA_Y as f64);

fn fuzz_offset_x(dx: i32) -> Pos2 {
    Pos2::new(f64::from(FUZZ_ARENA_X + dx), f64::from(FUZZ_ARENA_Y))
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
    "item_glimmer_cape",
    "item_force_staff",
    "item_manta",
    "item_pipe",
    "item_crimson_guard",
    "item_eternal_shroud",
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
    ("item_nullifier", ItemAim::Enemy),
    ("item_heavens_halberd", ItemAim::Enemy),
    ("item_diffusal_blade", ItemAim::Enemy),
    ("item_shivas_guard", ItemAim::NoTarget),
    ("item_veil_of_discord", ItemAim::Point),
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

/// One candidate active hero ability discovered dynamically from `bota_core::HEROES`.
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

/// Generates one deterministic, calibrated [`ScenarioIr`] from `seed` and populates inline
/// assertions directly from `bota`'s execution via [`run_in_bota`].
///
/// Returns `(scenario, bota_result)`.
pub fn generate_calibrated_scenario(
    index: usize,
    cfg: &FuzzConfig,
) -> Result<(ScenarioIr, BotaRunResult), String> {
    let abilities = collect_candidate_abilities();
    let def_items = available_defensive_items();
    let off_items = available_offensive_items();

    let mut last_err = String::new();
    for attempt in 0u64..16 {
        let salt = (index as u64)
            .wrapping_mul(0x9E37_79B9)
            .wrapping_add(attempt.wrapping_mul(0xBF58_476D_1CE4_E5B9));
        let mut rng = FuzzRng::new(cfg.seed.wrapping_add(salt));

        let archetype = rng.range_usize(10);
        let mut scenario = if archetype < 5 {
            build_spell_duel(index, &mut rng, &abilities, &def_items, cfg)
        } else if archetype < 7 && !off_items.is_empty() {
            build_item_duel(index, &mut rng, &off_items, &def_items, cfg)
        } else if archetype < 9 && !def_items.is_empty() {
            build_dispel_or_defense(index, &mut rng, &abilities, &def_items, cfg)
        } else {
            build_stat_and_control_check(index, &mut rng, &def_items)
        };

        // Pass 1: run in bota to capture exact ground-truth bota state at every checkpoint.
        match run_in_bota(&scenario) {
            Ok(probe) => {
                attach_calibrated_assertions(&mut scenario, &probe);
                // Pass 2: re-run with populated assertions so BotaRunResult carries every assertion outcome.
                let final_res = run_in_bota(&scenario)?;
                return Ok((scenario, final_res));
            }
            Err(err) => {
                last_err = err;
            }
        }
    }
    Err(format!(
        "failed to generate runnable scenario {index} after 16 attempts: {last_err}"
    ))
}

fn build_spell_duel(
    index: usize,
    rng: &mut FuzzRng,
    abilities: &[CandidateAbility],
    def_items: &[&str],
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let cand = *rng.pick(abilities);
    let mut target_hero = rng.pick(&HEROES);
    let level = (6 + rng.range_usize(13)) as u8;
    let ab_level = cand
        .max_level
        .min(1 + rng.range_usize(usize::from(cand.max_level)) as u8);
    let dist = if cand.range > 120 {
        (cand.range - 80).clamp(220, 420)
    } else {
        220
    };
    let is_unit_targeted =
        matches!(cand.aim, Aim::Unit) || (matches!(cand.aim, Aim::Point) && cand.point_or_unit);

    let mut reactive_item: Option<&str> = None;
    let mut target_items: Vec<String> = Vec::new();
    if cfg.include_items && !def_items.is_empty() && rng.chance(45) {
        let mut item = *rng.pick(def_items);
        // Avoid Manta disguise handle-privacy mismatch when casting unit-targeted spells:
        // bota intentionally conceals which illusion is the real hero from enemy seats.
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
        ) {
            reactive_item = Some(item);
        }
    }

    // Dispelling reactive items (BKB/Lotus/Manta) purge setup `disarmed` in bota, after which a
    // ranged hero standing in range will auto-attack from Hold while Dota's SetIdleAcquire(false)
    // stays idle. Keep dispelling targets melee (attack_range <= 200 < dist >= 220) to avoid false
    // positives from post-dispel idle auto-attacks.
    if matches!(
        reactive_item,
        Some("item_black_king_bar" | "item_lotus_orb" | "item_manta")
    ) && target_hero.unit.attack_range >= dist
    {
        let melee: Vec<&HeroDef> = HEROES
            .iter()
            .filter(|h| h.unit.attack_range <= 200)
            .collect();
        if !melee.is_empty() {
            target_hero = *rng.pick(&melee);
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

    let mut caster = HeroSetupIr::new("rad_0", TeamIr::Radiant, cand.hero.key, anchor);
    caster.level = level;
    caster.facing_deg = Some(0.0);
    caster.held = true;
    caster.disarmed = true;
    caster.abilities.push(LearnedAbilityIr {
        ability_key: cand.ability_key.to_string(),
        level: ab_level,
    });

    let mut target = HeroSetupIr::new("dire_1", TeamIr::Dire, target_hero.key, target_pos);
    target.level = (6 + rng.range_usize(10)) as u8;
    target.facing_deg = Some(180.0);
    target.held = true;
    target.disarmed = true;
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
        let order = match item {
            "item_lotus_orb" | "item_glimmer_cape" => OrderIr::UseItemTarget {
                item_key: item.to_string(),
                target: "dire_1".to_string(),
            },
            _ => OrderIr::UseItemNoTarget {
                item_key: item.to_string(),
            },
        };
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order,
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    }

    let cast_order = if cand.is_toggle {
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
    let mut h2 = rng.pick(&HEROES);
    let &(item_key, aim) = rng.pick(off_items);
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(260);

    let mut pre_item: Option<&str> = None;
    let mut target_items: Vec<String> = Vec::new();
    if !def_items.is_empty() && rng.chance(55) {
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
        ) {
            pre_item = Some(di);
        }
    }
    if matches!(pre_item, Some("item_black_king_bar" | "item_lotus_orb"))
        && h2.unit.attack_range >= 260
    {
        let melee: Vec<&HeroDef> = HEROES
            .iter()
            .filter(|h| h.unit.attack_range <= 200)
            .collect();
        if !melee.is_empty() {
            h2 = *rng.pick(&melee);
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

    let mut caster = HeroSetupIr::new("rad_0", TeamIr::Radiant, h1.key, anchor);
    caster.level = 12;
    caster.facing_deg = Some(0.0);
    caster.held = true;
    caster.disarmed = true;
    caster.items.push(item_key.to_string());

    let mut target = HeroSetupIr::new("dire_1", TeamIr::Dire, h2.key, target_pos);
    target.level = 12;
    target.facing_deg = Some(180.0);
    target.held = true;
    target.disarmed = true;
    target.items = target_items;

    sc.setup.heroes = vec![caster, target];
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
        let ord = match di {
            "item_lotus_orb" | "item_cyclone" => OrderIr::UseItemTarget {
                item_key: di.to_string(),
                target: "dire_1".to_string(),
            },
            _ => OrderIr::UseItemNoTarget {
                item_key: di.to_string(),
            },
        };
        sc.steps.push(StepIr::Order {
            actor: "dire_1".to_string(),
            order: ord,
            expect_rejected: None,
        });
        sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    }

    let use_ord = match aim {
        ItemAim::NoTarget => OrderIr::UseItemNoTarget {
            item_key: item_key.to_string(),
        },
        ItemAim::Enemy => OrderIr::UseItemTarget {
            item_key: item_key.to_string(),
            target: "dire_1".to_string(),
        },
        ItemAim::Point => OrderIr::UseItemPoint {
            item_key: item_key.to_string(),
            pos: target_pos,
        },
    };
    sc.steps.push(StepIr::Order {
        actor: "rad_0".to_string(),
        order: use_ord,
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
    abilities: &[CandidateAbility],
    def_items: &[&str],
    cfg: &FuzzConfig,
) -> ScenarioIr {
    let h1 = rng.pick(&HEROES);
    let h2 = rng.pick(&HEROES);
    let anchor = FUZZ_ARENA_ANCHOR;
    // Place well beyond max hero attack range so self-cleansing `disarmed` never triggers
    // post-dispel idle auto-attacks against `rad_0`.
    let target_pos = fuzz_offset_x(750);

    let cleanser = *rng.pick(&[
        "item_manta",
        "item_black_king_bar",
        "item_lotus_orb",
        "item_cyclone",
    ]);
    let cleanser = if def_items.contains(&cleanser) {
        cleanser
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

    let mut c = HeroSetupIr::new("rad_0", TeamIr::Radiant, h1.key, anchor);
    c.level = 10;
    c.facing_deg = Some(0.0);
    c.held = true;
    c.disarmed = true;

    let mut t = HeroSetupIr::new("dire_1", TeamIr::Dire, h2.key, target_pos);
    t.level = 10;
    t.facing_deg = Some(180.0);
    t.held = true;
    t.disarmed = true;
    t.items.push(cleanser.to_string());

    let _ = abilities;
    sc.setup.heroes = vec![c, t];

    let debuff = *rng.pick(&[
        ControlKindIr::Root,
        ControlKindIr::Silence,
        ControlKindIr::Disarm,
    ]);
    sc.steps.push(StepIr::Cheat {
        op: CheatOpIr::ApplyControl {
            caster: Some("rad_0".to_string()),
            target: "dire_1".to_string(),
            control: debuff,
            duration_secs: 4.0,
        },
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 3 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "debuffed".to_string(),
        capture_actors: vec!["dire_1".into()],
        assertions: Vec::new(),
    }));

    let use_ord = match cleanser {
        "item_lotus_orb" | "item_cyclone" => OrderIr::UseItemTarget {
            item_key: cleanser.to_string(),
            target: "dire_1".to_string(),
        },
        _ => OrderIr::UseItemNoTarget {
            item_key: cleanser.to_string(),
        },
    };
    sc.steps.push(StepIr::Order {
        actor: "dire_1".to_string(),
        order: use_ord,
        expect_rejected: None,
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 12 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "after_cleanse".to_string(),
        capture_actors: vec!["dire_1".into()],
        assertions: Vec::new(),
    }));
    sc
}

fn build_stat_and_control_check(index: usize, rng: &mut FuzzRng, def_items: &[&str]) -> ScenarioIr {
    let h1 = rng.pick(&HEROES);
    let h2 = rng.pick(&HEROES);
    let anchor = FUZZ_ARENA_ANCHOR;
    let target_pos = fuzz_offset_x(250);

    let mut sc = ScenarioIr::new(format!(
        "fuzz_{index:04}_stats_{}_vs_{}",
        short_hero(h1.key),
        short_hero(h2.key)
    ));
    sc.source = Some(format!("fuzzer:idx={index}"));
    sc.setup.seed = index as u64 + 1;
    sc.setup.anchor = anchor;

    let mut a = HeroSetupIr::new("rad_0", TeamIr::Radiant, h1.key, anchor);
    a.level = (1 + rng.range_usize(25)) as u8;
    a.facing_deg = Some(0.0);
    a.held = true;
    a.disarmed = true;
    if !def_items.is_empty() {
        a.items.push((*rng.pick(def_items)).to_string());
    }
    if rng.chance(30) {
        a.shard = true;
    }
    if rng.chance(30) {
        a.scepter = true;
    }

    let mut b = HeroSetupIr::new("dire_1", TeamIr::Dire, h2.key, target_pos);
    b.level = (1 + rng.range_usize(25)) as u8;
    b.facing_deg = Some(180.0);
    b.held = true;
    b.disarmed = true;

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
                super::ir::DamageKindIr::Physical,
                super::ir::DamageKindIr::Magical,
                super::ir::DamageKindIr::Pure,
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
/// observed `bota` property vectors.
pub fn attach_calibrated_assertions(scenario: &mut ScenarioIr, probe: &BotaRunResult) {
    let mut aid = 0u32;
    let mut cap_iter = probe.captures.iter();
    for step in &mut scenario.steps {
        if let StepIr::Checkpoint(cp) = step
            && let Some(cap) = cap_iter.next()
        {
            cp.assertions.clear();
            for actor_props in &cap.actors {
                push_actor_assertions(cp, actor_props, &mut aid);
            }
        }
    }
}

fn push_actor_assertions(cp: &mut CheckpointIr, p: &ActorProps, aid: &mut u32) {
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

    // Store exact bota ground-truth expectations in ScenarioIr. Determinism stays exact in
    // bota (runner.rs & rust_emit.rs), while Dota-only float/regen tolerances live exclusively
    // inside the VScript compiler (compiler.rs).
    push(AssertionKind::HpEq { expected: p.hp });
    if p.max_mana > 0.0 {
        push(AssertionKind::ManaEq {
            expected: p.mana.round() as i32,
        });
    }
    push(AssertionKind::ArmorEq { expected: p.armor });
    push(AssertionKind::MoveSpeedEq {
        expected: p.move_speed,
    });
    for &flag in &[
        StatusFlagKind::Stunned,
        StatusFlagKind::Silenced,
        StatusFlagKind::Rooted,
        StatusFlagKind::Hexed,
        StatusFlagKind::DebuffImmune,
        StatusFlagKind::Ethereal,
        StatusFlagKind::Invulnerable,
        StatusFlagKind::Broken,
    ] {
        let expected = p.statuses.contains(&flag);
        if expected || cp.label != "before" {
            push(AssertionKind::StatusFlag { flag, expected });
        }
    }
}

/// Shrinks a failing scenario to the minimal prefix up to `first_failing_checkpoint` and prunes
/// irrelevant setup items/modifiers where possible while preserving the `bota` baseline.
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

fn short_hero(key: &str) -> &str {
    key.strip_prefix("npc_dota_hero_").unwrap_or(key)
}
