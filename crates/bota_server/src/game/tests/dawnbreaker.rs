//! Dawnbreaker (`npc_dota_hero_dawnbreaker`) Dota 7.42 end-to-end tests.

use bota_core::{ModFlags, ModifierKind, StatDelta};
use bota_proto::{AbilityId, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Team, Vec2};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, stats_of};
use crate::game::{Entity, Modifier, SolarDay, World, wire_id};

fn db_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::DAWNBREAKER, enemy_offset)
}

fn set_db_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::STARBREAKER => q,
                    AbilityId::CELESTIAL_HAMMER => w,
                    AbilityId::LUMINOSITY => e,
                    AbilityId::SOLAR_GUARDIAN => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
    f.world.sync_shard_abilities();
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn apply_bkb(world: &mut World, unit: Entity) {
    world.put_modifier(
        unit,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SERPENT_WARD,
                stackable: false,
                delta: StatDelta {
                    magic_resist_pct: 60,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::DEBUFF_IMMUNE,
            },
            None,
            None,
            Some(300),
        ),
    );
    world.refresh_stats();
}

#[test]
fn break_of_dawn_grants_daytime_damage_and_vision_respects_break() {
    let mut f = db_arena(400);
    set_db_skills(&mut f, 10, 0, 0, 0, 0);
    // Pregame starts at night; Break of Dawn is inactive at night.
    f.step(2);
    assert!(f.world.time_of_day().night, "pregame starts at night");
    assert!(
        !f.has_effect(f.hero, EffectId::BREAK_OF_DAWN),
        "Break of Dawn must not be active during night"
    );

    // Advance into daytime.
    f.world.clock_shift.game = f.world.schedule().horn;
    f.step(2);
    assert!(!f.world.time_of_day().night, "post-horn starts in daytime");
    assert!(
        f.has_effect(f.hero, EffectId::BREAK_OF_DAWN),
        "Break of Dawn must be active during daytime"
    );
    let day_dmg = stats_of(&f.world, f.hero).damage;
    let day_vision = stats_of(&f.world, f.hero).vision.to_int();
    assert_eq!(
        day_vision,
        1800 * 115 / 100,
        "Break of Dawn adds max_vision_pct 15 to the 1800 of daytime vision"
    );

    // Break suppresses Break of Dawn.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.step(3);
    assert!(
        !f.has_effect(f.hero, EffectId::BREAK_OF_DAWN),
        "Break must suppress Break of Dawn"
    );
    let broken_dmg = stats_of(&f.world, f.hero).damage;
    // Level-ten Dawnbreaker has 30 minimum weapon damage plus 55 whole STR.
    // At sunrise, Break of Dawn adds 18% to the base damage.
    assert_eq!(broken_dmg, 85);
    assert_eq!(day_dmg, 100);
}

#[test]
fn starbreaker_three_stage_combo_smash_stun_and_shard_debuff_immunity() {
    let mut f = db_arena(140);
    set_db_skills(&mut f, 10, 4, 0, 0, 0);
    let q = slot_of(&f.world, f.hero, AbilityId::STARBREAKER);
    let foe_pos = f.pos(f.foe);
    let events = f.cast_events((0, q, Target::Pos(foe_pos)), 40);
    let damage: Vec<_> = events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                source: Some(from),
                target,
                amount,
                kind: bota_proto::DamageKind::Physical,
                ..
            } if from == crate::game::wire_id(f.hero) && target == crate::game::wire_id(f.foe) => {
                Some(amount)
            }
            _ => None,
        })
        .collect();
    // Rank-four Starbreaker adds 65 to each of three physical attacks.
    // Level-ten Dawnbreaker rolls 30–34 + 55 STR. Pudge may block 16 before
    // applying 13/6 armor, so each receipt must be one of these legal rolls.
    let reports: Vec<_> = [0, 16]
        .into_iter()
        .flat_map(|block| (150..=154).map(move |raw| ((raw - block) * 100 + 112) / 113))
        .collect();
    assert_eq!(damage.len(), 3);
    assert!(
        damage.iter().all(|amount| reports.contains(amount)),
        "{damage:?}"
    );
    assert!(
        f.has_effect(f.foe, EffectId::STARBREAKER_SMASH_STUN),
        "Starbreaker overhead smash must stun enemy"
    );
    assert!(f.world.held(f.foe), "Enemy must be stunned after smash");

    // Shard grants Debuff Immunity + +50% MR during Starbreaker.
    let mut f2 = db_arena(200);
    set_db_skills(&mut f2, 10, 4, 0, 0, 0);
    grant_shard(&mut f2.world, f2.hero);
    let q2 = slot_of(&f2.world, f2.hero, AbilityId::STARBREAKER);
    let pos2 = f2.pos(f2.foe);
    f2.cast(0, q2, Target::Pos(pos2));
    f2.step(8);
    assert!(
        f2.world.is_debuff_immune(f2.hero),
        "Shard Starbreaker must grant Debuff Immunity"
    );
}

#[test]
fn celestial_hammer_outbound_converge_fire_trail_and_bkb_damage() {
    let mut f = db_arena(500);
    set_db_skills(&mut f, 12, 0, 4, 0, 0);
    let w = slot_of(&f.world, f.hero, AbilityId::CELESTIAL_HAMMER);
    let d = slot_of(&f.world, f.hero, AbilityId::CONVERGE);

    let start_pos = f.pos(f.hero);
    let foe_pos = f.pos(f.foe);

    // Throw hammer past foe.
    f.cast(
        0,
        w,
        Target::Pos(Vec2 {
            x: foe_pos.x + Fixed::from_int(300),
            y: foe_pos.y,
        }),
    );
    let events = (0..20).flat_map(|_| f.world.step()).collect::<Vec<_>>();
    // Rank-four hammer_damage 140, through Pudge's 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::CELESTIAL_HAMMER)),
        ),
        Some(103),
    );

    // Cast Converge to pull Dawnbreaker and hammer together, leaving fire trail.
    let hp_mid = f.hp(f.foe);
    f.cast(0, d, Target::None);
    f.step(30);
    let end_pos = f.pos(f.hero);
    assert!(
        end_pos.x > start_pos.x + Fixed::from_int(100),
        "Converge must pull Dawnbreaker forward toward hammer"
    );
    assert!(
        f.hp(f.foe) < hp_mid,
        "Converge fire trail / return must deal burn/return Magical damage"
    );

    // 7.42 BKB: Magical damage from hammer still hits BKB'd enemy.
    let mut fb = db_arena(400);
    set_db_skills(&mut fb, 12, 0, 4, 0, 0);
    apply_bkb(&mut fb.world, fb.foe);
    let wb = slot_of(&fb.world, fb.hero, AbilityId::CELESTIAL_HAMMER);
    let p_bkb = fb.pos(fb.foe);
    fb.cast(0, wb, Target::Pos(p_bkb));
    let events = (0..20).flat_map(|_| fb.world.step()).collect::<Vec<_>>();
    // Avatar applies its 60% to the remaining damage, so 140 × 0.73 × 0.4 reports 41.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            fb.hero,
            fb.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::CELESTIAL_HAMMER)),
        ),
        Some(41),
    );
}

#[test]
fn luminosity_crits_and_heals_self_and_allies_and_talents() {
    let mut f = db_arena(120);
    set_db_skills(&mut f, 20, 0, 0, 4, 0);
    f.set_level_and_skills(f.foe, 20, [0, 0, 0, 0]);
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(300);
    }
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (100, 0));
    f.world.set_order(ally, crate::game::UnitOrder::Stand);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    if let Some(h) = f.world.health.get_mut(ally) {
        h.hp = Fixed::from_int(300);
    }
    let ally_hp_before = f.hp(ally);

    // Attack until Luminosity procs (3 builds + 1 proc).
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(260);
    assert!(
        f.hp(ally) > ally_hp_before,
        "Luminosity proc must heal nearby allied heroes"
    );

    // L20 left talent (slot 4: -1 attack count) triggers Luminosity after 2 attacks.
    let mut ft = db_arena(120);
    set_db_skills(&mut ft, 20, 0, 0, 4, 0);
    grant_talent(&mut ft.world, ft.hero, 4);
    ft.world
        .on_attack_landed_dawnbreaker(ft.hero, ft.foe, bota_core::Damage::whole(100));
    ft.world
        .on_attack_landed_dawnbreaker(ft.hero, ft.foe, bota_core::Damage::whole(100));
    let (crit, pct) = ft.world.luminosity_crit_check(ft.hero, ft.foe, 100);
    assert_eq!(
        (crit, pct),
        (true, 200),
        "With -1 attack count talent, 2 hits must arm Luminosity's 200% crit (rank 4)"
    );
    // Highest-crit resolution: higher existing crit (e.g. 250%) is preserved, not multiplied.
    let (hi_crit, hi_pct) = ft.world.luminosity_crit_check(ft.hero, ft.foe, 250);
    assert!(hi_crit);
    assert_eq!(
        hi_pct, 250,
        "Luminosity must use highest-crit resolution, never multiplying crits"
    );
}

#[test]
fn solar_guardian_global_channel_heal_landing_stun_scepter_land_and_teardown() {
    let mut f = db_arena(2000);
    set_db_skills(&mut f, 18, 0, 0, 0, 3);
    grant_scepter(&mut f.world, f.hero);

    let foe_pos = f.pos(f.foe);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (2080, 0));
    if let Some(h) = f.world.health.get_mut(ally) {
        h.hp = Fixed::from_int(250);
    }
    let ally_hp_before = f.hp(ally);

    let r = slot_of(&f.world, f.hero, AbilityId::SOLAR_GUARDIAN);
    let land = slot_of(&f.world, f.hero, AbilityId::DAWNBREAKER_LAND);

    f.cast(0, r, Target::Pos(foe_pos));
    let events = (0..62).flat_map(|_| f.world.step()).collect::<Vec<_>>();
    assert!(
        f.has_effect(f.hero, EffectId::SOLAR_GUARDIAN_AIR),
        "Dawnbreaker must be airborne after Solar Guardian channel completes"
    );
    assert!(f.world.is_out_of_world(f.hero));
    assert!(f.world.stats.get(f.hero).expect("airborne stats").hides);
    assert!(
        f.hp(ally) > ally_hp_before,
        "Solar Guardian pulses must heal allied hero"
    );
    // Rank-three base_damage 70 through Pudge's 27% resistance reports 52 per pulse.
    let pulses: Vec<_> = events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::SOLAR_GUARDIAN)),
                ..
            } if target == wire_id(f.foe) => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(pulses, [52; 4]);

    // Cast Land early (Scepter).
    f.cast(0, land, Target::None);
    f.step(3);
    assert!(
        !f.has_effect(f.hero, EffectId::SOLAR_GUARDIAN_AIR),
        "Land must end Solar Guardian airtime"
    );
    assert!(
        f.pos(f.hero).within(foe_pos, Fixed::from_int(400)),
        "Dawnbreaker must teleport to Solar Guardian landing center"
    );
    assert!(
        f.has_effect(f.foe, EffectId::SOLAR_GUARDIAN_STUN),
        "Solar Guardian landing must stun enemy hero"
    );

    // Teardown cleanliness.
    f.world.teardown_dawnbreaker(f.hero, true);
    assert!(
        f.world.dawnbreaker.is_empty(),
        "teardown_dawnbreaker must clear all Dawnbreaker world state"
    );
}

#[test]
fn linked_sub_abilities_not_point_learnable_and_starbreaker_blocks_walk() {
    let mut f = db_arena(400);
    set_db_skills(&mut f, 10, 4, 2, 0, 1);

    let d = usize::from(slot_of(&f.world, f.hero, AbilityId::CONVERGE));
    let land = usize::from(slot_of(&f.world, f.hero, AbilityId::DAWNBREAKER_LAND));
    let book = f.world.abilities.get(f.hero).expect("book");
    assert!(
        !book.can_raise(d, 10),
        "Converge must NOT be point-learnable"
    );
    assert!(
        !book.can_raise(land, 10),
        "Land must NOT be point-learnable"
    );
    assert_eq!(
        book.slot(d).expect("converge").level,
        2,
        "Converge level must auto-sync from Celestial Hammer"
    );
    assert_eq!(
        book.slot(land).expect("land").level,
        1,
        "Land level must auto-sync from Solar Guardian"
    );

    // Non-Shard Starbreaker must NOT stack Order::Move walk speed onto Starbreaker forward step.
    let q = slot_of(&f.world, f.hero, AbilityId::STARBREAKER);
    let start = f.pos(f.hero);
    let aim = Vec2 {
        x: start.x + Fixed::from_int(500),
        y: start.y,
    };
    f.cast(0, q, Target::Pos(aim));
    f.step(2);
    // Issue Order::Move in the same direction during non-Shard Starbreaker.
    f.order(
        0,
        Order::Move {
            target: Target::Pos(Vec2 {
                x: start.x + Fixed::from_int(1500),
                y: start.y,
            }),
        },
    );
    f.step(35);
    let dx = (f.pos(f.hero).x - start.x).to_int();
    // 1.1s at 215 u/s is ~236 units; stacking 300 u/s walking would exceed 500 units.
    assert!(
        dx < 320,
        "Non-Shard Starbreaker must block Order::Move walk stacking (moved {dx} units)"
    );
}

#[test]
fn solar_guardian_day_survives_unrelated_despawns_and_ends_with_its_owners_teardown() {
    let mut f = db_arena(2000);
    set_db_skills(&mut f, 18, 0, 0, 0, 3);
    f.step(2);
    assert!(f.world.time_of_day().night, "pregame starts at night");
    let foe_pos = f.pos(f.foe);
    // Solar Guardian lands beside an allied hero.
    f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (2080, 0));
    let r = slot_of(&f.world, f.hero, AbilityId::SOLAR_GUARDIAN);
    f.cast(0, r, Target::Pos(foe_pos));
    f.step(62);
    assert!(
        !f.world.time_of_day().night,
        "Solar Guardian forces daytime"
    );

    // Neither a creep's despawn nor another unit's full teardown lifts the day.
    let creep =
        super::hero_harness::spawn_creep(&mut f.world, Team::Dire, Vec2::from_ints(900, 900));
    assert!(f.world.despawn(creep));
    f.world.teardown_dawnbreaker(f.foe, true);
    f.step(1);
    assert!(
        !f.world.time_of_day().night,
        "a despawn that is not Dawnbreaker's own must keep the forced day"
    );

    f.world.teardown_dawnbreaker(f.hero, true);
    assert!(
        f.world.time_of_day().night,
        "Dawnbreaker's own reset ends the day it forced"
    );
}

fn break_of_dawn_delta(world: &World, unit: Entity) -> Option<StatDelta> {
    world
        .modifiers
        .get(unit)?
        .active()
        .find_map(|held| match held.kind {
            ModifierKind::StatMod {
                effect: EffectId::BREAK_OF_DAWN,
                delta,
                ..
            } => Some(delta),
            _ => None,
        })
}

#[test]
fn break_of_dawn_wears_down_over_a_natural_day_and_stays_full_in_her_own_day() {
    let mut f = db_arena(2000);
    set_db_skills(&mut f, 10, 0, 0, 0, 0);
    let horn = f.world.schedule().horn;
    let half_day = bota_core::rules::HALF_DAY_TICKS;
    let at_day_tick = |f: &mut HeroTestFixture, since_dawn: u32| {
        f.world.clock_shift.game = (horn + since_dawn).saturating_sub(f.world.tick);
        f.step(1);
        break_of_dawn_delta(&f.world, f.hero).expect("daylight bonus")
    };

    let full = at_day_tick(&mut f, 0).damage_pct;
    // dawnbreaker_break_of_dawn max_dmg_pct 8 + 1 per hero level, counted from level one: 18 at
    // level 10; daytime vision decays over the natural day from +15% (2070) down toward 1800.
    assert_eq!(full, 18, "full at dawn");
    let vis_dawn = stats_of(&f.world, f.hero).vision.to_int();
    assert_eq!(vis_dawn, 2070, "full +15% daytime vision bonus at dawn");
    let noon = at_day_tick(&mut f, half_day / 2).damage_pct;
    assert_eq!(noon, 9, "half of 18 at noon");
    let vis_noon = stats_of(&f.world, f.hero).vision.to_int();
    assert_eq!(vis_noon, 1935, "half of +15% vision bonus at noon");
    assert_eq!(at_day_tick(&mut f, half_day - 20).damage_pct, 1);
    let vis_dusk = stats_of(&f.world, f.hero).vision.to_int();
    assert!(
        vis_dusk < vis_noon && vis_dusk >= 1800,
        "vision bonus must decay toward base 1800 near dusk (got {vis_dusk})"
    );

    let until = f.world.tick + 100;
    f.world.dawnbreaker.solar_days.push(SolarDay {
        owner: f.hero,
        until,
    });
    assert_eq!(at_day_tick(&mut f, half_day - 20).damage_pct, full);
    assert_eq!(
        stats_of(&f.world, f.hero).vision.to_int(),
        vis_dawn,
        "own Solar Day holds full +15% vision bonus"
    );
    assert_eq!(
        break_of_dawn_delta(&f.world, f.hero).unwrap().heal_amp_pct,
        0
    );

    grant_scepter(&mut f.world, f.hero);
    f.world.dawnbreaker.solar_days.clear();
    let delta = at_day_tick(&mut f, half_day / 2);
    assert_eq!(delta.heal_amp_pct, delta.damage_pct);
}
