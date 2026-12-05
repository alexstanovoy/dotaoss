//! Brewmaster (`npc_dota_hero_brewmaster`) Dota 7.42a end-to-end tests, cross-checked against
//! the build 6997 Primal Split controls.

use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{
    AbilityId, AbilitySlot, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, SlotId,
    Target, Team, Vec2,
};

use crate::game::{Entity, Event, HeroBodyRole, World, wire_id};

use super::hero_harness::{HeroTestFixture, give_item_key, grant_shard, spawn_creep, stats_of};

const THUNDER_CLAP: u8 = 0;
const CINDER_BREW: u8 = 1;
const DRUNKEN_BRAWLER: u8 = 2;
const PRIMAL_SPLIT: u8 = 4;

/// Brewmaster at the arena's centre, the Dire Pudge `enemy_offset` units east.
fn brewmaster(enemy_offset: i32, level: u8, skills: [u8; 5]) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::BREWMASTER, enemy_offset);
    f.set_level_and_skills(f.hero, level, skills);
    f
}

fn cast(f: &mut HeroTestFixture, unit: Entity, slot: u8, target: Target) -> bool {
    let went = f.world.begin_ability(unit, AbilitySlot(slot), target);
    f.step(1);
    went
}

/// The events of the next `ticks` ticks.
fn steps(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks).flat_map(|_| f.world.step()).collect()
}

/// Everything the events say `unit` took.
fn taken(events: &[Event], unit: Entity) -> i32 {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged { target, amount, .. } if target == wire_id(unit) => Some(amount),
            _ => None,
        })
        .sum()
}

fn cast_hero(f: &mut HeroTestFixture, slot: u8, target: Target) -> bool {
    let hero = f.hero;
    cast(f, hero, slot, target)
}

/// Splits at `rank` and returns the Earth, Storm and Fire Brewlings.
fn split(f: &mut HeroTestFixture) -> [Entity; 3] {
    assert!(cast_hero(f, PRIMAL_SPLIT, Target::None));
    f.step(20);
    let brewlings: Vec<(u8, Entity)> = f
        .world
        .hero_body_role
        .iter()
        .filter_map(|(unit, role)| match *role {
            HeroBodyRole::PrimalSplitSpirit { main, priority, .. } if main == f.hero => {
                Some((priority, unit))
            }
            _ => None,
        })
        .collect();
    assert_eq!(brewlings.len(), 3, "three Brewlings and no Void");
    std::array::from_fn(|at| {
        brewlings
            .iter()
            .find(|(priority, _)| usize::from(*priority) == at)
            .expect("one Brewling a priority")
            .1
    })
}

fn deaths(events: &[Event]) -> Vec<EntityId> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Fact {
                kind: bota_proto::EventKind::Died { unit, .. },
                ..
            } => Some(*unit),
            _ => None,
        })
        .collect()
}

fn hud(world: &World, unit: Entity) -> Vec<AbilityId> {
    let view = world.view_full();
    let shown = view.units.iter().find(|view| view.id == wire_id(unit));
    shown
        .expect("a projected unit")
        .abilities
        .iter()
        .map(|a| a.id)
        .collect()
}

#[test]
fn brewmaster_kit_follows_the_6997_slots_and_draft_pool() {
    let f = HeroTestFixture::new(HeroId::BREWMASTER, 400);
    let ids: Vec<AbilityId> = f.world.abilities.get(f.hero).unwrap().slots[..5]
        .iter()
        .map(|held| held.id)
        .collect();
    assert_eq!(
        ids,
        [
            AbilityId::THUNDER_CLAP,
            AbilityId::CINDER_BREW,
            AbilityId::DRUNKEN_BRAWLER,
            AbilityId::LIQUID_COURAGE,
            AbilityId::PRIMAL_SPLIT
        ]
    );
    let pool = bota_core::draftable_kit(HeroId::BREWMASTER).expect("a draft pool");
    assert_eq!(
        pool.basics,
        [
            AbilityId::THUNDER_CLAP,
            AbilityId::CINDER_BREW,
            AbilityId::DRUNKEN_BRAWLER
        ]
    );
    assert_eq!(pool.ultimate, AbilityId::PRIMAL_SPLIT);
}

#[test]
fn thunder_clap_hurts_and_slows_the_enemies_around_brewmaster() {
    let mut f = brewmaster(300, 7, [4, 0, 0, 1, 0]);
    let speed = stats_of(&f.world, f.foe).move_speed;
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(THUNDER_CLAP), Target::None)
    );
    let events = steps(&mut f, 1);
    // Rank-four damage 320 through Pudge's 27% resistance reports 234.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::THUNDER_CLAP)),
        ),
        Some(234),
    );
    assert!(f.has_effect(f.foe, EffectId::THUNDER_CLAP));
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        speed * Fixed::from_int(50) / Fixed::from_int(100)
    );
}

#[test]
fn cinder_brew_douses_and_spell_damage_ignites_it() {
    let mut f = brewmaster(300, 7, [1, 4, 0, 1, 0]);
    let at = Target::Pos(f.pos(f.foe));
    assert!(cast_hero(&mut f, CINDER_BREW, at));
    assert!(
        f.has_effect(f.foe, EffectId::CINDER_BREW),
        "the wide drench reaches a nearby target as the barrel starts rolling"
    );
    f.step(15);
    assert!(f.has_effect(f.foe, EffectId::CINDER_BREW));
    assert!(!f.has_effect(f.foe, EffectId::CINDER_BREW_IGNITE));
    f.world.push_spell_hit(
        Some(f.hero),
        AbilityId::BOUNDLESS_STRIKE,
        f.foe,
        20,
        bota_proto::DamageKind::Physical,
        bota_core::rules::NOMINAL_BP,
    );
    f.step(1);
    assert!(!f.has_effect(f.foe, EffectId::CINDER_BREW_IGNITE));
    assert!(cast_hero(&mut f, THUNDER_CLAP, Target::None));
    f.step(1);
    assert!(f.has_effect(f.foe, EffectId::CINDER_BREW_IGNITE));
    let events = steps(&mut f, 40);
    // Rank-four total_ignite_damage 300 over eight beats, through Pudge's 27%.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::CINDER_BREW)),
        ),
        Some(28),
    );
}

#[test]
fn drunken_brawler_cycles_earth_storm_fire_and_brews_up() {
    let mut f = brewmaster(3000, 7, [0, 0, 4, 1, 0]);
    f.step(1);
    assert_eq!(f.world.brawler_stance(f.hero), Some((0, false)));
    let armor = stats_of(&f.world, f.hero).armor;
    assert!(cast_hero(&mut f, DRUNKEN_BRAWLER, Target::None));
    assert_eq!(f.world.brawler_stance(f.hero), Some((1, true)));
    assert_eq!(stats_of(&f.world, f.hero).armor, armor - Fixed::from_int(9));
    assert!(f.has_effect(f.hero, EffectId::DRUNKEN_BRAWLER));
    f.step(5 * 30);
    assert_eq!(f.world.brawler_stance(f.hero), Some((1, false)));
    let swing = stats_of(&f.world, f.hero).attack_speed;
    for stance in [2, 0] {
        assert!(cast_hero(&mut f, DRUNKEN_BRAWLER, Target::None));
        assert_eq!(f.world.brawler_stance(f.hero).unwrap().0, stance);
        let gain = stats_of(&f.world, f.hero).attack_speed - swing;
        let fire = if stance == 2 { 40 } else { 0 };
        assert_eq!(
            gain,
            Fixed::from_int(fire),
            "attack speed is the Fire stance's"
        );
    }
}

/// Build 6997 has three Brawler stances (`npc_dota_hero_brewmaster.txt`: Earth, Storm, Fire):
/// three taps from Earth come back to Earth, its armor and magic resistance on again.
#[test]
fn three_drunken_brawler_taps_from_earth_return_to_earth() {
    let mut f = brewmaster(3000, 7, [0, 0, 4, 1, 0]);
    f.step(1);
    let earth = stats_of(&f.world, f.hero);
    for _ in 0..3 {
        assert!(cast_hero(&mut f, DRUNKEN_BRAWLER, Target::None));
        f.step(5 * 30);
    }
    assert_eq!(f.world.brawler_stance(f.hero), Some((0, false)));
    let back = stats_of(&f.world, f.hero);
    assert_eq!(back.armor, earth.armor, "the Earth stance's armor");
    assert_eq!(back.magic_resist_bp, earth.magic_resist_bp);
}

#[test]
fn the_fire_stance_crits_on_its_own_pseudo_random_streak() {
    let mut f = brewmaster(150, 7, [0, 0, 4, 1, 0]);
    for _ in 0..2 {
        assert!(cast_hero(&mut f, DRUNKEN_BRAWLER, Target::None));
    }
    assert_eq!(f.world.brawler_stance(f.hero).unwrap().0, 2);
    let crits = (0..200)
        .filter_map(|_| f.world.drunken_brawler_crit(f.hero, f.foe))
        .collect::<Vec<_>>();
    assert!(crits.iter().all(|&mult| mult == 180));
    assert!((70..=130).contains(&crits.len()), "{}", crits.len());
}

#[test]
fn primal_split_makes_three_brewlings_with_the_b17_kits() {
    let mut f = brewmaster(3000, 18, [0, 0, 0, 1, 3]);
    let [earth, storm, fire] = split(&mut f);
    assert!(f.world.is_out_of_world(f.hero));
    assert!(f.world.pos(f.hero).is_none());
    let expected = [
        (
            earth,
            [
                AbilityId::HURL_BOULDER,
                AbilityId::DEMOLISH,
                AbilityId::EARTH_ELEMENT,
            ],
        ),
        (
            storm,
            [
                AbilityId::DISPEL_MAGIC,
                AbilityId::STORM_CYCLONE,
                AbilityId::WIND_WALK,
            ],
        ),
        (
            fire,
            [
                AbilityId::CINDER_DASH,
                AbilityId::PERMANENT_IMMOLATION,
                AbilityId::PERMANENT_PHASE,
            ],
        ),
    ];
    for (unit, kit) in expected {
        let shown = hud(&f.world, unit);
        assert_eq!(shown[..3], kit);
        assert_eq!(shown[5], AbilityId::PRIMAL_SPLIT_CANCEL);
        assert!(shown.len() <= MAX_ABILITY_SLOTS);
        assert_eq!(f.world.owner_seat_of(unit), Some(SlotId(0)));
    }
    assert_eq!(f.max_hp(earth), Fixed::from_int(3000));
    assert!(f.has_effect(earth, EffectId::EARTH_ELEMENT));
    assert!(f.has_effect(fire, EffectId::PERMANENT_PHASE));
    let cancel = AbilitySlot(3);
    assert!(
        !f.world.begin_ability(storm, cancel, Target::None),
        "Cancel needs a Scepter"
    );
}

#[test]
fn only_earth_carries_brewmasters_radiance_and_vladmir() {
    let mut f = brewmaster(3000, 18, [0, 0, 0, 1, 3]);
    give_item_key(&mut f.world, f.hero, 0, "item_radiance");
    give_item_key(&mut f.world, f.hero, 1, "item_vladmir");
    let brewlings = split(&mut f);
    for (at, &unit) in brewlings.iter().enumerate() {
        let spot = f.mid + Vec2::from_ints(-4000 + 2000 * at as i32, 2500);
        f.world.transform.get_mut(unit).unwrap().pos = spot;
    }
    let foes: Vec<Entity> = (0..3)
        .map(|at| {
            let spot = f.mid + Vec2::from_ints(-4000 + 2000 * at, 2700);
            spawn_creep(&mut f.world, Team::Dire, spot)
        })
        .collect();
    let friends: Vec<Entity> = (0..3)
        .map(|at| {
            let spot = f.mid + Vec2::from_ints(-4000 + 2000 * at, 2300);
            spawn_creep(&mut f.world, Team::Radiant, spot)
        })
        .collect();
    f.step(3);
    for at in 0..3 {
        let carries = at == 0;
        assert_eq!(
            f.has_effect(foes[at], EffectId(116)),
            carries,
            "Radiance near {at}"
        );
        assert_eq!(
            f.has_effect(friends[at], EffectId(115)),
            carries,
            "Vladmir near {at}"
        );
    }
}

#[test]
fn the_split_returns_at_the_first_living_brewling_earth_storm_fire() {
    for fallen in 0..3 {
        let mut f = brewmaster(4000, 6, [0, 0, 0, 1, 1]);
        let brewlings = split(&mut f);
        let spots: Vec<Vec2> = brewlings.iter().map(|&unit| f.pos(unit)).collect();
        let foe = f.foe;
        for &unit in &brewlings[..fallen] {
            f.world.kill_by_hp_removal(foe, unit);
        }
        f.step(16 * 30 + 2);
        assert!(!f.world.is_out_of_world(f.hero), "{fallen}");
        let back = f.pos(f.hero);
        assert!(back.within(spots[fallen], Fixed::from_int(200)), "{fallen}");
        assert!(
            brewlings
                .iter()
                .all(|&unit| !f.world.entities.contains(unit))
        );
        assert!(f.world.alive(f.hero));
        assert!(f.world.specialist.is_idle());
    }
}

#[test]
fn losing_every_brewling_kills_brewmaster_once_for_the_last_killer() {
    let mut f = brewmaster(4000, 6, [0, 0, 0, 1, 1]);
    let brewlings = split(&mut f);
    let other = f.spawn_seated(2, Team::Dire, HeroId::AXE, (4000, 400));
    let foe = f.foe;
    f.world.kill_by_hp_removal(other, brewlings[0]);
    f.world.kill_by_hp_removal(other, brewlings[1]);
    assert!(f.world.alive(f.hero));
    f.world.kill_by_hp_removal(foe, brewlings[2]);
    assert_eq!(deaths(&f.world.events), [wire_id(f.hero)]);
    assert!(!f.world.alive(f.hero));
    assert_eq!(f.world.seats[0].deaths, 1);
    assert_eq!(f.world.seats[1].kills, 1);
    assert_eq!(f.world.seats[2].kills, 0);
    assert!(f.world.specialist.is_idle());
}

#[test]
fn an_aegis_brings_brewmaster_back_after_his_last_brewling_falls() {
    let mut f = brewmaster(4000, 6, [0, 0, 0, 1, 1]);
    give_item_key(&mut f.world, f.hero, 0, "item_aegis");
    let foe = f.foe;
    for unit in split(&mut f) {
        f.world.kill_by_hp_removal(foe, unit);
    }
    assert!(f.world.seats[0].reincarnating_at.is_some());
    assert_eq!(f.world.seats[0].deaths, 0);
    assert_eq!(f.world.seats[1].kills, 0);
}

#[test]
fn a_split_seat_earns_xp_once_from_a_kill_beside_a_brewling() {
    let mut f = brewmaster(4000, 6, [0, 0, 0, 1, 1]);
    let [earth, storm, _] = split(&mut f);
    let near = f.pos(storm) + Vec2::from_ints(100, 0);
    f.world.transform.get_mut(earth).unwrap().pos = near + Vec2::from_ints(50, 0);
    let ally = spawn_creep(&mut f.world, Team::Radiant, near);
    let enemy = spawn_creep(&mut f.world, Team::Dire, near);
    f.world.settle();
    let xp = f.world.bounty.get(enemy).unwrap().xp;
    let before = f.world.seats[0].xp;
    f.world.kill_by_hp_removal(ally, enemy);
    assert_eq!(f.world.seats[0].xp - before, xp);
}

#[test]
fn scepter_brewlings_rank_up_and_cancel_returns_brewmaster_early() {
    let mut f = brewmaster(4000, 18, [0, 0, 0, 1, 3]);
    super::hero_harness::purchase_upgrade(&mut f.world, f.hero, bota_core::SCEPTER_ITEM);
    let [earth, storm, _] = split(&mut f);
    assert_eq!(f.max_hp(earth), Fixed::from_int(3800));
    let at = f.pos(earth);
    assert!(f.world.begin_ability(storm, AbilitySlot(3), Target::None));
    f.step(2);
    assert!(!f.world.is_out_of_world(f.hero));
    assert!(
        f.pos(f.hero).within(at, Fixed::from_int(200)),
        "back at Earth"
    );
    assert!(!f.world.entities.contains(earth));
}

#[test]
fn storm_and_earth_spells_disable_and_wind_walk_hides() {
    let mut f = brewmaster(400, 18, [0, 0, 0, 1, 3]);
    let [earth, storm, fire] = split(&mut f);
    f.world.immortal_heroes = true;
    let foe = Target::Unit(wire_id(f.foe));
    assert!(cast(&mut f, earth, 0, foe));
    f.step(10);
    assert!(f.world.held(f.foe), "Hurl Boulder stuns");
    f.step(60);
    assert!(cast(&mut f, storm, 1, foe));
    assert!(f.world.is_cycloned(f.foe));
    assert!(cast(&mut f, storm, 2, Target::None));
    assert!(f.has_effect(storm, EffectId::WIND_WALK));
    f.step(30);
    assert!(
        f.world.stats.get(storm).unwrap().hides,
        "Wind Walk has faded in"
    );
    let near = f.pos(fire) + Vec2::from_ints(100, 0);
    let creep = spawn_creep(&mut f.world, Team::Dire, near);
    f.world.settle();
    let events = steps(&mut f, 31);
    // brewmaster_fire_permanent_immolation of rank 3: 75 damage a second, and a creep resists no magic.
    let burns: Vec<i32> = events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::PERMANENT_IMMOLATION)),
                ..
            } if target == wire_id(creep) => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(
        burns,
        [75],
        "Permanent Immolation burns the creep once in the second"
    );
}

#[test]
fn liquid_courage_answers_four_hundred_damage_within_its_window() {
    let mut f = brewmaster(300, 10, [0, 0, 0, 1, 0]);
    let foe = f.foe;
    for _ in 0..3 {
        f.world
            .push_hit(Some(foe), f.hero, 150, bota_proto::DamageKind::Pure, None);
        f.step(1);
    }
    assert!(f.has_effect(f.hero, EffectId::LIQUID_COURAGE));
    f.step(6 * 30);
    assert!(!f.has_effect(f.hero, EffectId::LIQUID_COURAGE));
}

#[test]
fn brewmaster_kit_gates_hold_and_the_state_returns_to_idle() {
    crate::game::kit_ticks::with_kit_gate_checks(|| {
        let mut f = brewmaster(400, 18, [4, 4, 0, 1, 3]);
        let at = Target::Pos(f.pos(f.foe));
        assert!(cast_hero(&mut f, CINDER_BREW, at));
        assert!(cast_hero(&mut f, THUNDER_CLAP, Target::None));
        split(&mut f);
        f.step(25 * 30);
        assert!(!f.world.is_out_of_world(f.hero));
        f.world.assert_carrier_index();
        assert!(f.world.specialist.is_idle());
        assert!(f.world.brewmaster.barrels.is_empty() && f.world.brewmaster.splits.is_empty());
    });
}

#[test]
fn reset_hero_during_the_split_returns_brewmaster_and_retires_the_brewlings() {
    let mut f = brewmaster(4000, 6, [0, 0, 0, 1, 1]);
    f.world.cheats = true;
    let brewlings = split(&mut f);
    f.order(
        0,
        bota_proto::Order::Cheat {
            cheat: bota_proto::Cheat::ResetHero,
        },
    );
    assert!(!f.world.is_out_of_world(f.hero));
    assert!(f.world.pos(f.hero).is_some());
    assert!(
        brewlings
            .iter()
            .all(|&unit| !f.world.entities.contains(unit))
    );
    assert!(f.world.specialist.is_idle());
    assert_eq!(f.world.carried_level(f.hero, AbilityId::PRIMAL_SPLIT), 0);
}

/// `npc_units.txt` writes `Level 7` for the first rank's Brewlings and `Level 8` for the
/// others' (`npc_dota_brewmaster_earth_2`, `storm_2`, `fire_2` and up).
#[test]
fn brewlings_are_level_seven_at_the_first_rank_and_eight_above() {
    for (rank, level) in [(1, 7), (2, 8), (3, 8)] {
        let mut f = brewmaster(4000, 18, [0, 0, 0, 1, rank]);
        for unit in split(&mut f) {
            let held = f.world.level.get(unit).map(|held| held.0);
            assert_eq!(held, Some(level), "Primal Split rank {rank}");
        }
    }
}

#[test]
fn brewlings_carry_their_npc_units_resistances_and_mana_regeneration() {
    let mut f = brewmaster(4000, 18, [0, 0, 0, 1, 3]);
    let [earth, storm, fire] = split(&mut f);
    let stats = |unit| f.world.stats.get(unit).copied().unwrap();
    assert_eq!(
        stats(earth).magic_resist_bp,
        6000,
        "Earth Element over a bare 0%"
    );
    assert_eq!(stats(storm).magic_resist_bp, 2500);
    let regen = |text| bota_core::per_tick_of(bota_core::Dec::of(text));
    assert_eq!(stats(earth).mana_regen, regen("2"));
    assert_eq!(stats(storm).mana_regen, regen("1.5"));
    assert_eq!(stats(fire).mana_regen, regen("1.5"));
}

#[test]
fn chen_cannot_persuade_an_enemy_brewling_mid_split() {
    let mut f = brewmaster(4000, 18, [0, 0, 0, 1, 3]);
    let [earth, storm, _] = split(&mut f);
    let chen = f.spawn_seated(2, Team::Dire, HeroId::CHEN, (0, 400));
    f.set_level_and_skills(chen, 25, [0, 4, 0, 1, 3]);
    grant_shard(&mut f.world, chen);
    for brewling in [earth, storm] {
        let at = f.pos(chen) + Vec2::from_ints(150, 0);
        f.world.transform.get_mut(brewling).unwrap().pos = at;
        let target = Target::Unit(wire_id(brewling));
        assert!(f.world.cast_holy_persuasion(chen, 3, target).is_none());
        assert_eq!(f.world.team.get(brewling), Some(&Team::Radiant));
        assert_eq!(f.world.owner_seat_of(brewling), Some(SlotId(0)));
    }
    assert!(f.world.specialist_substituted(f.hero));
}

#[test]
fn the_fear_talent_makes_an_ignited_unit_run() {
    for talent in [false, true] {
        let mut f = brewmaster(300, 15, [1, 4, 0, 1, 0]);
        if talent {
            let book = f.world.abilities.get_mut(f.hero).unwrap();
            book.talents = book.talents.with(bota_proto::TalentSlot(6));
        }
        let at = Target::Pos(f.pos(f.foe));
        assert!(cast_hero(&mut f, CINDER_BREW, at));
        f.step(15);
        assert!(cast_hero(&mut f, THUNDER_CLAP, Target::None));
        f.step(1);
        assert!(f.has_effect(f.foe, EffectId::CINDER_BREW_IGNITE));
        assert_eq!(f.world.feared(f.foe), talent, "fear only with the talent");
    }
}

#[test]
fn cinder_dash_moves_both_bodies_and_damages_on_arrival() {
    for vector in [false, true] {
        let mut f = brewmaster(4000, 18, [0, 0, 0, 1, 3]);
        let [_, _, fire] = split(&mut f);
        let creep_at = f.pos(fire) + Vec2::from_ints(140, 0);
        let creep = spawn_creep(&mut f.world, Team::Dire, creep_at);
        f.world.settle();
        let fire_at = f.pos(fire);
        let start = f.pos(creep);
        let victim = wire_id(creep);
        let target = if vector {
            Target::VectorUnit {
                unit: victim,
                end: start + Vec2::from_ints(0, 600),
            }
        } else {
            Target::Unit(victim)
        };
        assert!(f.world.begin_ability(fire, AbilitySlot(0), target));
        // Rank 3 carries both bodies 600 units in 0.5 seconds (7.42a KV).
        let delta = if vector {
            Vec2::from_ints(0, 600)
        } else {
            Vec2::from_ints(-600, 0)
        };
        let packets = |events: Vec<Event>| -> Vec<i32> {
            events
                .iter()
                .filter_map(|event| match event.kind() {
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Ability(AbilityId::CINDER_DASH)),
                        ..
                    } if target == victim => Some(amount),
                    _ => None,
                })
                .collect()
        };
        for _ in 0..14 {
            assert!(packets(f.world.advance_trusted(&[])).is_empty());
        }
        let hit = packets(f.world.advance_trusted(&[]));
        assert_eq!(f.pos(fire), fire_at + delta);
        assert_eq!(f.pos(creep), start + delta);
        // Rank 3 deals 150 magical damage to the 0% magic resistance lane creep.
        assert_eq!(hit, [150]);
    }
}

#[test]
fn toggling_a_drafted_spell_does_not_brew_up() {
    use AbilityId as Ab;
    let mut fx = HeroTestFixture::draft(
        HeroId::BREWMASTER,
        [Ab::DRUNKEN_BRAWLER, Ab::ROT, Ab::THUNDER_CLAP],
        Ab::PRIMAL_SPLIT,
    );
    for slot in &mut fx.world.abilities.get_mut(fx.hero).unwrap().slots {
        if matches!(slot.id, Ab::DRUNKEN_BRAWLER | Ab::ROT | Ab::THUNDER_CLAP) {
            slot.level = 1;
        }
    }
    fx.cast_hero_projected(Ab::ROT, Target::None);
    fx.step(1);
    assert!(fx.has_effect(fx.hero, EffectId::ROT));
    assert_eq!(fx.world.brawler_stance(fx.hero), Some((0, false)));
    fx.cast_hero_projected(Ab::THUNDER_CLAP, Target::None);
    fx.step(15);
    assert_eq!(fx.world.brawler_stance(fx.hero), Some((0, true)));
}

fn held_ticks(f: &HeroTestFixture, unit: Entity, effect: EffectId) -> u32 {
    f.world
        .modifiers
        .get(unit)
        .and_then(|held| held.active().find(|h| h.kind.effect_id() == effect))
        .and_then(|h| h.ticks_left)
        .expect("the effect is on")
}

fn hold_still(f: &mut HeroTestFixture, unit: Entity) {
    for kind in [
        bota_core::ModifierKind::Rooted,
        bota_core::ModifierKind::Disarmed,
    ] {
        f.world.put_modifier(
            unit,
            crate::game::Modifier::new(kind, None, None, Some(600)),
        );
    }
}

/// The narrow barrel deals physical damage while the wider path and spill drench enemies.
#[test]
fn the_cinder_brew_barrel_strikes_enemies_on_its_path_and_douses_the_spill() {
    let mut f = brewmaster(3000, 7, [0, 4, 0, 1, 0]);
    let from = f.pos(f.hero);
    let on_path = spawn_creep(&mut f.world, Team::Dire, from + Vec2::from_ints(300, 0));
    let beside_path = spawn_creep(&mut f.world, Team::Dire, from + Vec2::from_ints(300, 225));
    let in_spill = spawn_creep(&mut f.world, Team::Dire, from + Vec2::from_ints(900, 300));
    for unit in [f.hero, on_path, beside_path, in_spill] {
        hold_still(&mut f, unit);
    }
    let aim = Target::Pos(from + Vec2::from_ints(900, 0));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(CINDER_BREW), aim));
    let mut events = steps(&mut f, 17);
    assert!(f.has_effect(on_path, EffectId::CINDER_BREW));
    assert!(f.has_effect(beside_path, EffectId::CINDER_BREW));
    // The rank-four barrel_impact_damage of 130 is Physical. Two creep armor
    // leaves 130 / 1.12 = 116.071…, reported as 117.
    assert_eq!(
        taken(&events, on_path),
        117,
        "the barrel hits before the spill"
    );
    assert!(!f.has_effect(in_spill, EffectId::CINDER_BREW));
    events.extend(steps(&mut f, 29));
    assert!(f.has_effect(on_path, EffectId::CINDER_BREW));
    assert!(f.has_effect(in_spill, EffectId::CINDER_BREW));
    assert_eq!(
        taken(&events, on_path),
        117,
        "the spill does not repeat the barrel hit"
    );
    assert_eq!(
        taken(&events, beside_path),
        0,
        "only the narrow barrel strikes"
    );
    assert_eq!(taken(&events, in_spill), 0, "the spill only douses");
}

/// Igniting a doused enemy extends the douse by `extra_duration` (3 s), and the burn lasts as
/// long as the douse does.
#[test]
fn igniting_cinder_brew_extends_the_douse_by_its_extra_duration() {
    let mut f = brewmaster(300, 7, [1, 4, 0, 1, 0]);
    let at = Target::Pos(f.pos(f.foe));
    assert!(cast_hero(&mut f, CINDER_BREW, at));
    f.step(15);
    let (douse_left, read_at) = (held_ticks(&f, f.foe, EffectId::CINDER_BREW), f.world.tick);
    assert!(cast_hero(&mut f, THUNDER_CLAP, Target::None));
    f.step(1);
    assert!(f.has_effect(f.foe, EffectId::CINDER_BREW_IGNITE));
    let passed = f.world.tick - read_at;
    let extended = held_ticks(&f, f.foe, EffectId::CINDER_BREW);
    assert_eq!(extended, douse_left - passed + 90);
    let burn = held_ticks(&f, f.foe, EffectId::CINDER_BREW_IGNITE);
    assert_eq!(burn, extended, "the burn ends with the douse");
}
