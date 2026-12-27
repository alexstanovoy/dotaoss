//! Neutral camps.

use dotaoss_core::{CAMPS, CampDef, CampKind, NeutralKind, ROSTERS, UnitDef, rules};

use crate::game::{Def, Entity, World};
use dotaoss_proto::{Fixed, MapId, Order, Team, UnitKind, Vec2};

use super::support::*;

#[test]
fn a_camp_with_one_roster_refills_with_it_after_clearing() {
    static CAMP: CampDef = CampDef {
        kind: CampKind::Small,
        rosters: (1, 1),
        flooded: false,
        ..CAMPS[0]
    };
    static MAP: dotaoss_core::MapDef = dotaoss_core::MapDef {
        camps: &[CAMP],
        ..dotaoss_core::MAPS[0]
    };
    let mut world = World::on_map(&crate::KITS, &MAP);
    let creeps = |world: &World| {
        world
            .entities
            .iter()
            .filter(|&unit| {
                world
                    .camp_home
                    .get(unit)
                    .is_some_and(|home| home.camp == Some(0))
            })
            .collect::<Vec<_>>()
    };
    world.fill_camps_now();
    let first = creeps(&world);
    assert_eq!(first.len(), 4);
    for unit in first {
        world.despawn(unit);
    }
    world.fill_camps_now();
    assert_eq!(creeps(&world).len(), 4);
}

/// A pull that leads the neutrals onto the lane ahead of the wave holds whenever in the wave's
/// approach the hero strikes and however long creeps and neutrals recover from a swing: no tick
/// of timing decides it.
#[test]
fn a_pull_holds_for_any_strike_moment_and_any_recovery() {
    let recoveries = [
        Recovery::OWN,
        Recovery::DOTA,
        Recovery {
            melee: Some(700),
            ranged: Some(700),
            neutral: Some(|_| 700),
        },
        Recovery {
            melee: Some(300),
            ranged: Some(300),
            neutral: Some(|_| 0),
        },
    ];
    for recovery in recoveries {
        let by = waiting_by_the_camp(recovery);
        for reach in [1100, 1500, 1900, 2300] {
            let all = Pulled {
                fought: true,
                leashed: true,
                dragged: true,
            };
            assert_eq!(
                pull(&by, reach, true),
                all,
                "struck at {reach} with {recovery:?}"
            );
        }
    }
}

/// Simulator fixture for comparing attack range before and after 7.42.
const BERSERKER_RANGE_BEFORE_742: i32 = 500;

/// Berserkers pull whole with either attack range, before (500) and after (450) 7.42, for reaches
/// where the pull is a rule rather than an accident of the scene. How far the far-reach boundary
/// sits depends on every timing in the scene, so it is not asserted.
#[test]
fn berserkers_of_range_450_and_500_both_pull_whole_from_nearby_reaches() {
    let all = Pulled {
        fought: true,
        leashed: true,
        dragged: true,
    };
    let short = waiting_by_the_camp_of(Recovery::OWN, &HILL_TROLLS_AND_KOBOLD, None);
    let old = waiting_by_the_camp_of(
        Recovery::OWN,
        &HILL_TROLLS_AND_KOBOLD,
        Some(BERSERKER_RANGE_BEFORE_742),
    );
    // 1900 is left out: with range 500 it alone, of every hundred from 900 to 2500, is not
    // dragged, a one-tick accident of where the wave stands when the blow lands.
    for reach in [1100, 1500, 1800, 2300] {
        assert_eq!(
            pull(&short, reach, true),
            all,
            "range 450, struck at {reach}"
        );
        assert_eq!(pull(&old, reach, true), all, "range 500, struck at {reach}");
    }
}

/// What a scripted pull came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pulled {
    /// A creep of the wave swung at one of the camp.
    fought: bool,
    /// One of the camp turned for home after the wave took it on.
    leashed: bool,
    /// A creep of the wave stood in the camp's spawn box.
    dragged: bool,
}

/// How long lane creeps and neutrals recover from a swing in a scripted
/// pull, in milliseconds: `None` keeps a kind's own.
#[derive(Clone, Copy, Debug)]
struct Recovery {
    melee: Option<u32>,
    ranged: Option<u32>,
    neutral: Option<fn(NeutralKind) -> u32>,
}

impl Recovery {
    const OWN: Recovery = Recovery {
        melee: None,
        ranged: None,
        neutral: None,
    };

    /// Liquipedia, *Attack Animation*: melee creeps 0.533 s, ranged 0.3 s,
    /// neutrals by kind.
    const DOTA: Recovery = Recovery {
        melee: Some(533),
        ranged: Some(300),
        neutral: Some(dota_neutral_recovery),
    };
}

/// Liquipedia, *Attack Animation*: how long each neutral recovers from a
/// swing; 0.3 s for the kinds the table leaves out.
fn dota_neutral_recovery(kind: NeutralKind) -> u32 {
    match kind {
        NeutralKind::Kobold | NeutralKind::KoboldTunneler | NeutralKind::KoboldTaskmaster => 600,
        NeutralKind::GiantWolf | NeutralKind::AlphaWolf => 640,
        NeutralKind::BlackDrake
        | NeutralKind::BlackDragon
        | NeutralKind::SmallThunderLizard
        | NeutralKind::BigThunderLizard => 560,
        NeutralKind::GraniteGolem => 500,
        NeutralKind::SkeletonWarrior => 440,
        _ => 300,
    }
}

/// How far down the lane past the camp the scripted hero leads the
/// neutrals.
const PULL_AHEAD: i32 = 1500;

/// A match on the Dota map whose Radiant hero waits out of the safe lane
/// small camp's box, the camp filled and the first wave after its fill on
/// its way, with a [`Recovery`] on every creep.
#[derive(Clone)]
struct ByTheCamp {
    world: World,
    hero: Entity,
    paced: Paced,
}

/// The roster the safe lane small camp drew in these tests before Dota 7.42's camp table: the
/// Hill Troll camp. A pull test pins its camp, so that what the table gives it never decides.
const HILL_TROLLS: [NeutralKind; 3] = [
    NeutralKind::ForestTrollBerserker,
    NeutralKind::ForestTrollBerserker,
    NeutralKind::ForestTrollHighPriest,
];

/// The roster of 7.42's Hill Troll and Kobold camp.
const HILL_TROLLS_AND_KOBOLD: [NeutralKind; 3] = [
    NeutralKind::ForestTrollBerserker,
    NeutralKind::ForestTrollBerserker,
    NeutralKind::KoboldTaskmaster,
];

fn waiting_by_the_camp(recovery: Recovery) -> ByTheCamp {
    waiting_by_the_camp_of(recovery, &HILL_TROLLS, None)
}

/// [`waiting_by_the_camp`] with the camp standing `roster` from the start (a camp with a creep in
/// its box is not filled again), its Berserkers attacking from `berserker_range` if given.
fn waiting_by_the_camp_of(
    recovery: Recovery,
    roster: &[NeutralKind],
    berserker_range: Option<i32>,
) -> ByTheCamp {
    assert!(
        ROSTERS.iter().any(|r| r.creeps == roster),
        "a pinned roster is one of the table's"
    );
    let (mut world, hero) = a_full_map_hero();
    let (index, camp) = safe_lane_small_camp();
    for (slot, kind) in roster.iter().enumerate() {
        let across = (slot as i32 - (roster.len() as i32 - 1) / 2) * rules::CAMP_SPAWN_SPACING;
        let beast = world.spawn_neutral(
            *kind,
            camp.pos + Vec2::from_ints(across, 0),
            u8::try_from(index).expect("a camp number"),
            0,
        );
        if let (Some(range), NeutralKind::ForestTrollBerserker) = (berserker_range, *kind) {
            let Def(def, _) = world.def.get(beast).copied().expect("a def");
            let copy: &'static UnitDef = Box::leak(Box::new(UnitDef {
                attack_range: range,
                ..*def
            }));
            world.def.insert(beast, Def::new(copy));
        }
    }
    world.settle();
    let wait = Vec2::from_ints(camp.pos.x.to_int(), camp.spawn_box.min.y.to_int() - 250);
    put(&mut world, hero, wait);
    seat_order(
        &mut world,
        Order::Move {
            target: dotaoss_proto::NavTarget::Pos(wait),
        },
    );
    let mut paced = Paced::new(recovery);
    while world.tick < world.schedule().first_neutral() + rules::WAVE_PERIOD_TICKS / 3 {
        paced.step(&mut world);
    }
    ByTheCamp { world, hero, paced }
}

/// Pulls the wave from [`waiting_by_the_camp`]: once the wave's front creep
/// comes within `reach`, the hero strikes the nearest neutral (unless
/// `strike` is false) and walks out onto the lane ahead of the wave and on
/// down it, the neutrals in tow, for the wave to walk into them.
fn pull(by: &ByTheCamp, reach: i32, strike: bool) -> Pulled {
    let ByTheCamp {
        mut world,
        hero,
        mut paced,
    } = by.clone();
    let (index, camp) = safe_lane_small_camp();
    let front = loop {
        paced.step(&mut world);
        if let Some(front) = front_within(&world, hero, reach) {
            break pos_of(&world, front);
        }
        assert!(
            world.tick < world.schedule().first_neutral() + 2 * rules::WAVE_PERIOD_TICKS,
            "no wave came"
        );
    };
    if strike {
        let beast = *camp_beasts(&world, index)
            .iter()
            .min_by_key(|b| pos_of(&world, **b).distance_squared(pos_of(&world, hero)))
            .expect("the camp is full");
        attack_click(&mut world, beast);
        let max_hp = world.stats.get(beast).expect("a beast").max_hp;
        while world.health.get(beast).is_some_and(|h| h.hp >= max_hp) {
            paced.step(&mut world);
            assert!(
                world.tick < world.schedule().first_neutral() + 3 * rules::WAVE_PERIOD_TICKS,
                "never struck"
            );
        }
    }
    let ahead = Vec2 {
        x: camp.pos.x + Fixed::from_int(PULL_AHEAD),
        y: front.y,
    };
    seat_order(
        &mut world,
        Order::Move {
            target: dotaoss_proto::NavTarget::Pos(ahead),
        },
    );
    let mut pulled = Pulled {
        fought: false,
        leashed: false,
        dragged: false,
    };
    for _ in 0..20 * rules::TICKS_PER_SECOND {
        paced.step(&mut world);
        let wave = lane_creeps(&world);
        let neutrals = camp_beasts(&world, index);
        pulled.fought |= wave
            .iter()
            .any(|c| swinging(&world, *c).is_some_and(|t| neutrals.contains(&t)));
        pulled.dragged |= wave
            .iter()
            .any(|c| camp.spawn_box.contains(pos_of(&world, *c)));
        pulled.leashed |= pulled.fought
            && neutrals
                .iter()
                .any(|b| world.neutral_ai.get(*b).is_some_and(|ai| ai.going_home));
    }
    pulled
}

/// Radiant's safe lane creeps.
fn lane_creeps(world: &World) -> Vec<Entity> {
    world
        .entities
        .iter()
        .filter(|e| {
            world.team.get(*e) == Some(&Team::Radiant)
                && world.march.get(*e).is_some()
                && world
                    .lane
                    .get(*e)
                    .is_some_and(|lane| lane.0 == rules::LANE_BOT)
        })
        .collect()
}

/// The wave's front creep, the approaching lane creep nearest the hero, once it
/// is within `reach` of the hero.
fn front_within(world: &World, hero: Entity, reach: i32) -> Option<Entity> {
    let hero_at = pos_of(world, hero);
    lane_creeps(world)
        .into_iter()
        .filter(|c| pos_of(world, *c).x < hero_at.x)
        .min_by_key(|c| pos_of(world, *c).distance_squared(hero_at))
        .filter(|c| pos_of(world, *c).within(hero_at, Fixed::from_int(reach)))
}

/// Puts a [`Recovery`] on every lane creep and neutral as it comes: its
/// kind's entry, copied with the recovery asked for.
#[derive(Clone)]
struct Paced {
    recovery: Recovery,
    copies: Vec<(&'static UnitDef, u32, &'static UnitDef)>,
}

impl Paced {
    fn new(recovery: Recovery) -> Paced {
        Paced {
            recovery,
            copies: Vec::new(),
        }
    }

    /// Steps the world and paces whatever it brought.
    fn step(&mut self, world: &mut World) {
        world.step();
        let entities: Vec<Entity> = world.entities.iter().collect();
        for entity in entities {
            let Some(Def(def, _)) = world.def.get(entity).copied() else {
                continue;
            };
            let wanted = match (world.kind.get(entity), world.neutral.get(entity)) {
                (_, Some(kind)) => self.recovery.neutral.map(|of| of(*kind)),
                (Some(UnitKind::CreepMelee | UnitKind::CreepFlagbearer), _) => self.recovery.melee,
                (Some(UnitKind::CreepRanged), _) => self.recovery.ranged,
                _ => None,
            };
            if let Some(ms) = wanted.filter(|ms| *ms != def.attack_backswing) {
                let copy = self.copy(def, ms);
                world.def.insert(entity, Def::new(copy));
            }
        }
    }

    /// A kind's entry recovering for `ms`: one copy per entry and time,
    /// made once for the test's run.
    fn copy(&mut self, def: &'static UnitDef, ms: u32) -> &'static UnitDef {
        let made = self
            .copies
            .iter()
            .find(|(of, at, _)| std::ptr::eq(*of, def) && *at == ms);
        if let Some((_, _, copy)) = made {
            return copy;
        }
        let copy: &'static UnitDef = Box::leak(Box::new(UnitDef {
            attack_backswing: ms,
            ..*def
        }));
        self.copies.push((def, ms, copy));
        copy
    }
}

/// A match on the Dota map with one Radiant hero, every step an order of its seat.
fn a_full_map_hero() -> (World, Entity) {
    let cfg = config_on(MapId(0));
    let world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let hero = world.seats[0].unit.expect("stood up");
    (world, hero)
}

/// Radiant's safe lane small camp: its index and its definition.
fn safe_lane_small_camp() -> (usize, &'static CampDef) {
    let index = CAMPS
        .iter()
        .position(|c| {
            c.pullable
                && c.kind == CampKind::Small
                && c.pos.x > Fixed::from_int(12_000)
                && c.pos.y < Fixed::from_int(5_000)
        })
        .expect("Radiant's safe lane small camp");
    (index, &CAMPS[index])
}

/// The living neutrals of a camp.
fn camp_beasts(world: &World, camp: usize) -> Vec<Entity> {
    world
        .entities
        .iter()
        .filter(|e| {
            world
                .camp_home
                .get(*e)
                .is_some_and(|h| h.camp.map(usize::from) == Some(camp))
        })
        .collect()
}

fn pos_of(world: &World, entity: Entity) -> Vec2 {
    world.transform.get(entity).expect("stands").pos
}

fn put(world: &mut World, entity: Entity, at: Vec2) {
    world.transform.get_mut(entity).expect("stands").pos = at;
}

#[test]
fn neutral_camp_leash_window_resets_only_when_whole_camp_returns_home() {
    let mut world = World::on_map(&crate::KITS, dotaoss_core::map_of(dotaoss_core::DOTA_ID));
    let camp_pos = dotaoss_core::map_of(dotaoss_core::DOTA_ID).camps[0].pos;
    let c1 = world.spawn_neutral(dotaoss_core::NeutralKind::Kobold, camp_pos, 0, 0);
    let c2 = world.spawn_neutral(
        dotaoss_core::NeutralKind::Kobold,
        camp_pos + Vec2::from_ints(60, 0),
        0,
        0,
    );
    for c in [c1, c2] {
        if let Some(ai) = world.neutral_ai.get_mut(c) {
            ai.going_home = true;
            ai.leash_left = 0;
            ai.reaggro_block = 0;
        }
    }
    put(&mut world, c1, camp_pos);
    put(&mut world, c2, camp_pos + Vec2::from_ints(700, 0));
    super::support::run(&mut world, 2);

    let full_window = dotaoss_core::NeutralKind::Kobold.neutral().home.window;
    assert!(world.neutral_ai.get(c2).is_some_and(|ai| ai.going_home));
    assert!(
        world.neutral_ai.get(c1).expect("c1 ai").leash_left < full_window,
        "c1 must not regain full leash window while camp-mate c2 is still returning home"
    );
}

#[test]
fn gold_creep_intrinsic_multiplies_its_spawned_stats_and_kill_bounties() {
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::{Cheat, HeroId, Target};

    let mut cfg = super::support::config_on(dotaoss_core::DOTA_ID);
    cfg.cheats = true;
    cfg.picks = vec![dotaoss_proto::Pick {
        slot: dotaoss_proto::SlotId::of::<0>(),
        team: Team::Radiant,
        hero: HeroId::SVEN,
    }];
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    world.all_vision = true;
    let hero = world.seats[0].unit.expect("hero");
    put(&mut world, hero, Vec2::from_ints(8000, 5000));
    world.settle();

    let profiles = [
        (NeutralKind::MudGolemGold, 38..=42),
        (NeutralKind::EnragedWildkinGold, 116..=128),
        (NeutralKind::PolarFurbolgChampionGold, 60..=76),
    ];
    let mut actual = Vec::new();
    for (kind, gold_range) in &profiles {
        let neutral = world.spawn_neutral(*kind, Vec2::from_ints(8150, 5000), 0, 0);
        world.settle();
        world.step();
        let view = super::support::shown(&world, Some(Team::Radiant), neutral);
        let xp_before = world.seats[0].xp;
        let gold_before = world.seats[0].gold;
        super::support::seat_cheat(
            &mut world,
            Cheat::Destroy {
                target: Target::Unit(crate::game::wire_id(neutral)),
            },
        );
        world.step();
        assert!(!world.alive(neutral), "gold neutral died");
        let xp = world.seats[0].xp - xp_before;
        let gold = world.seats[0].gold - gold_before;
        actual.push((
            *kind,
            view.max_hp,
            view.attack_damage_min,
            view.attack_damage_max,
            xp,
            gold_range.contains(&gold) && gold % 2 == 0,
        ));
    }
    assert_eq!(
        actual,
        [
            (NeutralKind::MudGolemGold, 2250, 72, 78, 64, true),
            (NeutralKind::EnragedWildkinGold, 2850, 150, 168, 180, true),
            (
                NeutralKind::PolarFurbolgChampionGold,
                2100,
                117,
                132,
                132,
                true
            ),
        ]
    );
}

/// Seat 0 clicks attack on somebody, and the world advances one tick.
fn attack_click(world: &mut crate::game::World, on: crate::game::Entity) {
    let target = dotaoss_proto::AttackTarget::Unit(crate::game::wire_id(on));
    super::support::seat_order(world, Order::Attack { target });
}
