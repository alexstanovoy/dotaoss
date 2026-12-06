//! Disruptor (`npc_dota_hero_disruptor`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, isqrt64, rules};
use bota_proto::{
    AbilityId, Cheat, DamageKind, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard};
use crate::game::{Dispel, DispelPower, Entity, Hit, Modifier, World, wire_id};

fn disruptor_arena(enemy_offset: i32) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::DISRUPTOR, enemy_offset);
    f.world.cheats = true;
    f
}

fn dist_int(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

fn set_disruptor_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::THUNDER_STRIKE => q,
                    AbilityId::GLIMPSE => w,
                    AbilityId::KINETIC_FIELD => e,
                    AbilityId::STATIC_STORM => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn disarm_both(f: &mut HeroTestFixture, ticks: u32) {
    for u in [f.hero, f.foe] {
        f.world.put_modifier(
            u,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(ticks)),
        );
    }
    f.world.refresh_stats();
}

fn thunder_strike_arena() -> HeroTestFixture {
    let mut f = disruptor_arena(400);
    set_disruptor_skills(&mut f, 25, 4, 0, 0, 0);
    disarm_both(&mut f, 600);
    f
}

fn assert_thunder_strike_bkb_damage_without_slow() {
    let mut f = thunder_strike_arena();
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();
    let bkb_ms = f.world.stats.get(f.foe).unwrap().move_speed;
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    // Rank-four Thunder Strike deals 120 Magical through 27% resistance and Avatar’s 60%.
    assert_eq!(
        f.step_hits_of(
            10,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::THUNDER_STRIKE)
        ),
        [36]
    );
    assert_eq!(
        f.world.stats.get(f.foe).unwrap().move_speed,
        bkb_ms,
        "Thunder Strike slow must be suppressed on BKB'd enemy"
    );
}

#[test]
fn thunder_strike_strikes_talents_dispel_linkens_lotus_and_bkb() {
    let mut f = thunder_strike_arena();
    // L4 `strike_damage` 120 Magical; a level-one Pudge resists 27% (25% base, 0.125% for each of
    // his 16 intelligence): 87.6 a strike, reported as 88.
    let first = f.cast_hits((0, 0, Target::Unit(wire_id(f.foe))), 4, f.foe);
    assert!(f.has_effect(f.foe, EffectId::THUNDER_STRIKE));
    assert!(f.has_effect(f.foe, EffectId::THUNDER_STRIKE_SLOW));
    assert_eq!(first, [88], "first L4 Thunder Strike");
    // `strikes` 4, `strike_interval` 2.0s: the other three over the next 6s.
    assert_eq!(
        f.step_hits(200, f.foe),
        [88; 3],
        "all 4 strikes must fire over 6s"
    );

    let mut f = thunder_strike_arena();
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(f.has_effect(f.foe, EffectId::THUNDER_STRIKE));
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(
        !f.has_effect(f.foe, EffectId::THUNDER_STRIKE),
        "Basic dispel must remove Thunder Strike"
    );

    let mut f = thunder_strike_arena();
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellBlock, None, None, Some(300)),
    );
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(!f.has_effect(f.foe, EffectId::THUNDER_STRIKE));

    let mut f = thunder_strike_arena();
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::EchoShell, None, None, Some(300)),
    );
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(f.has_effect(f.foe, EffectId::THUNDER_STRIKE));
    assert!(
        f.has_effect(f.hero, EffectId::THUNDER_STRIKE),
        "Lotus Orb must reflect Thunder Strike onto caster"
    );

    assert_thunder_strike_bkb_damage_without_slow();
}

#[test]
fn glimpse_backtrack_4s_distance_damage_scaling_range_l25_charges_and_bkb() {
    let mut f = disruptor_arena(400);
    set_disruptor_skills(&mut f, 25, 0, 4, 0, 0);
    disarm_both(&mut f, 600);
    f.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );

    // Scaling cast range: 600 / 1000 / 1400 / 1800.
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::GLIMPSE, 1, false),
        600
    );
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::GLIMPSE, 4, false),
        1800
    );

    let origin = f.pos(f.foe);
    f.step(10);
    let moved_pos = origin + Vec2::from_ints(900, 0);
    if let Some(t) = f.world.transform.get_mut(f.foe) {
        t.pos = moved_pos;
    }
    f.step(15);

    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    let damage = f.step_hits_of(
        60,
        f.foe,
        bota_proto::Inflictor::Ability(AbilityId::GLIMPSE),
    );
    assert_eq!(
        f.pos(f.foe),
        origin,
        "Glimpse must return enemy to their 4s-ago position"
    );
    // Rank-four Glimpse caps 900 × 35% at 280 Magical, through 27% resistance.
    assert_eq!(damage, [205]);

    // L25R (+2 Glimpse Charges) allows casting twice back-to-back.
    let mut f = disruptor_arena(400);
    set_disruptor_skills(&mut f, 25, 0, 4, 0, 0);
    disarm_both(&mut f, 600);
    grant_talent(&mut f.world, f.hero, 7); // L25R +2 Glimpse Charges
    f.step(10);
    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(5);
    let cd_after_first = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .find(|s| s.id == AbilityId::GLIMPSE)
        .unwrap()
        .cooldown;
    assert_eq!(
        cd_after_first, 0,
        "L25R 2-charge Glimpse must stay off cooldown after 1st charge"
    );

    // BKB blocks Glimpse teleport.
    let mut f = disruptor_arena(400);
    set_disruptor_skills(&mut f, 25, 0, 4, 0, 0);
    disarm_both(&mut f, 600);
    f.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    let p0 = f.pos(f.foe);
    f.step(10);
    let p1 = p0 + Vec2::from_ints(700, 0);
    if let Some(t) = f.world.transform.get_mut(f.foe) {
        t.pos = p1;
    }
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();
    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(60);
    assert_eq!(f.pos(f.foe), p1, "BKB must block Glimpse teleport");
}

#[test]
fn kinetic_field_and_shard_kinetic_fence_barriers_and_bkb() {
    let mut f = disruptor_arena(350);
    set_disruptor_skills(&mut f, 18, 0, 0, 4, 0);
    grant_shard(&mut f.world, f.hero);
    disarm_both(&mut f, 600);
    f.step(2);

    // 1. Kinetic Field traps non-BKB enemy inside after 1.0s (30 ticks) formation.
    let center = f.pos(f.foe);
    f.cast(0, 2, Target::Pos(center));
    f.step(35); // formed
    assert!(!f.world.disruptor.fields.is_empty());
    let far = center + Vec2::from_ints(800, 0);
    f.order(
        1,
        Order::Move {
            target: Target::Pos(far),
        },
    );
    f.step(45);
    assert!(
        dist_int(f.pos(f.foe), center) <= 360,
        "Kinetic Field must trap non-BKB enemy inside radius 350"
    );

    // 2. Shard grants KINETIC_FENCE (non-hidden!) and creates a formed wall.
    let fence_slot = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .position(|s| s.id == AbilityId::KINETIC_FENCE)
        .expect("Disruptor must have KINETIC_FENCE slot");
    assert!(
        !bota_core::ability_def(AbilityId::KINETIC_FENCE)
            .unwrap()
            .hidden,
        "KINETIC_FENCE must be visible (hidden == false)"
    );
    let mut f = disruptor_arena(350);
    set_disruptor_skills(&mut f, 18, 0, 0, 4, 0);
    grant_shard(&mut f.world, f.hero);
    disarm_both(&mut f, 600);
    f.step(2);
    let wall_pos = f.pos(f.hero) + Vec2::from_ints(200, 0);
    f.cast(0, fence_slot as u8, Target::Pos(wall_pos));
    f.step(20); // 0.5s formation
    assert!(!f.world.disruptor.fences.is_empty());
}

#[test]
fn static_storm_ramping_damage_silence_scepter_mute_and_bkb() {
    let mut f = disruptor_arena(400);
    set_disruptor_skills(&mut f, 18, 0, 0, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    disarm_both(&mut f, 600);

    let center = f.pos(f.foe);
    let hp_start = f.hp(f.foe);
    f.cast(0, 4, Target::Pos(center)); // STATIC_STORM is slot 4
    f.step(15);
    assert!(f.has_effect(f.foe, EffectId::STATIC_STORM));
    assert!(f.world.silenced(f.foe), "Static Storm must silence enemies");
    assert!(
        f.world.muted(f.foe),
        "Scepter Static Storm must also mute enemy items"
    );
    let dmg_early = (hp_start - f.hp(f.foe)).to_int();
    let hp_mid = f.hp(f.foe);
    f.step(120);
    let dmg_later = (hp_mid - f.hp(f.foe)).to_int();
    assert!(
        dmg_later > dmg_early * 3,
        "Static Storm damage must ramp strongly over duration (early={dmg_early}, later={dmg_later})"
    );

    // 7.42 BKB: Magical damage still hits, silence/mute suppressed.
    let mut f = disruptor_arena(400);
    set_disruptor_skills(&mut f, 18, 0, 0, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    disarm_both(&mut f, 600);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();
    let bkb_hp = f.hp(f.foe);
    f.cast(0, 4, Target::Pos(f.pos(f.foe)));
    f.step(40);
    assert!(
        f.hp(f.foe) < bkb_hp,
        "7.42 BKB enemy must still take Static Storm Magical damage"
    );
    assert!(
        !f.world.silenced(f.foe),
        "BKB must block Static Storm silence"
    );
    assert!(
        !f.world.muted(f.foe),
        "BKB must block Scepter Static Storm mute"
    );
}

#[test]
fn electromagnetic_repulsion_innate_threshold_cooldown_break_and_reset_teardown() {
    let mut f = disruptor_arena(200);
    set_disruptor_skills(&mut f, 18, 0, 0, 0, 0);
    disarm_both(&mut f, 600);

    let dist_before = dist_int(f.pos(f.foe), f.pos(f.hero));
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        300,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    // Electromagnetic Repulsion deals 1.5 damage per INT; 70.3 INT through 27% MR.
    assert_eq!(
        f.step_hits_of(
            10,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::ELECTROMAGNETIC_REPULSION)
        ),
        [77]
    );
    let dist_after = dist_int(f.pos(f.foe), f.pos(f.hero));
    assert!(
        dist_after > dist_before + 50,
        "Electromagnetic Repulsion must knock back nearby enemy (before={dist_before}, after={dist_after})"
    );
    let innate_cd = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .find(|s| s.id == AbilityId::ELECTROMAGNETIC_REPULSION)
        .unwrap()
        .cooldown;
    // KV cooldown 5s = 150 ticks; the hit's tick sets it whole and 9 more ticks ran.
    assert_eq!(
        innate_cd, 141,
        "Electromagnetic Repulsion must go on 5s cooldown after triggering"
    );

    // Break disables Electromagnetic Repulsion.
    let mut f = disruptor_arena(200);
    set_disruptor_skills(&mut f, 18, 0, 0, 0, 0);
    disarm_both(&mut f, 600);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();
    let broken_foe_hp = f.hp(f.foe);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        300,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(10);
    assert_eq!(
        f.hp(f.foe),
        broken_foe_hp,
        "Break must disable Electromagnetic Repulsion"
    );

    // ResetHero cleans up fields and storms.
    let mut f = disruptor_arena(200);
    set_disruptor_skills(&mut f, 18, 0, 4, 4, 3);
    let p = f.pos(f.foe);
    f.cast(0, 2, Target::Pos(p));
    f.step(4);
    f.cast(0, 4, Target::Pos(p));
    f.step(4);
    assert!(!f.world.disruptor.fields.is_empty());
    assert!(!f.world.disruptor.storms.is_empty());
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    f.step(2);
    assert!(f.world.disruptor.fields.is_empty());
    assert!(f.world.disruptor.storms.is_empty());
}

#[test]
fn glimpse_arrival_cancels_upheaval_and_removes_its_zone() {
    let mut f = disruptor_arena(3_000);
    set_disruptor_skills(&mut f, 18, 0, 4, 0, 0);
    disarm_both(&mut f, 600);
    let warlock = f.spawn_seated(2, bota_proto::Team::Dire, HeroId::WARLOCK, (400, 0));
    f.set_level_and_skills(warlock, 6, [0, 0, 1, 1, 0]);
    f.world.set_order(warlock, crate::game::UnitOrder::Stand);
    let origin = f.pos(warlock);
    f.step(6);
    let moved = origin + Vec2::from_ints(300, 0);
    f.world.transform.get_mut(warlock).unwrap().pos = moved;
    f.cast(2, 2, Target::Pos(moved));
    f.step(16);
    let has_upheaval = |world: &World| {
        world
            .owned_effects
            .records
            .ground_zones
            .iter()
            .any(|zone| zone.owner == warlock && zone.ability == AbilityId::UPHEAVAL)
    };
    assert!(f.world.is_channelling(warlock));
    assert!(has_upheaval(&f.world));

    f.cast(0, 1, Target::Unit(wire_id(warlock)));
    f.step(5);
    assert!(
        f.world.is_channelling(warlock),
        "Glimpse is still in flight"
    );
    f.step(20);
    assert_eq!(f.pos(warlock), origin);
    assert!(!f.world.is_channelling(warlock));
    assert!(
        !has_upheaval(&f.world),
        "channel cancellation removes the zone"
    );
}

#[test]
fn glimpse_rewinds_a_respawned_hero_only_within_their_new_life() {
    let mut f = disruptor_arena(400);
    set_disruptor_skills(&mut f, 18, 0, 4, 0, 0);
    disarm_both(&mut f, 600);
    f.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    let before_death = f.pos(f.foe);
    f.step(10);
    assert_eq!(f.world.glimpse_pos_4s_ago(f.foe), Some(before_death));

    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        None,
        f.foe,
        10_000,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    assert!(!f.world.alive(f.foe));
    assert_eq!(f.world.glimpse_pos_4s_ago(f.foe), None);

    f.order(
        1,
        Order::Cheat {
            cheat: Cheat::Respawn,
        },
    );
    assert!(f.world.alive(f.foe));
    let respawn = f.pos(f.foe);
    assert_ne!(respawn, before_death);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    f.world
        .take_modifier(f.foe, ModifierKind::FountainInvulnerable, Some(f.foe));
    disarm_both(&mut f, 600);
    f.step(6);
    let moved = respawn + Vec2::from_ints(-500, 0);
    f.world.transform.get_mut(f.foe).unwrap().pos = moved;
    f.world.transform.get_mut(f.hero).unwrap().pos = moved + Vec2::from_ints(-400, 0);
    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(40);
    assert_eq!(f.pos(f.foe), respawn);
}

fn formed_shard_fence() -> (HeroTestFixture, Vec2) {
    let mut f = disruptor_arena(400);
    set_disruptor_skills(&mut f, 18, 0, 0, 4, 0);
    grant_shard(&mut f.world, f.hero);
    disarm_both(&mut f, 600);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    let slot = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .position(|s| s.id == AbilityId::KINETIC_FENCE)
        .unwrap() as u8;
    let wall = f.pos(f.hero) + Vec2::from_ints(200, 0);
    f.cast(0, slot, Target::Pos(wall));
    f.step(20);
    assert_eq!(f.world.disruptor.fences[0].formation_left, 0);
    assert!(!f.has_effect(f.foe, EffectId::DISRUPTOR_REPULSION_TOUCH_LOCKOUT));
    (f, wall)
}

#[test]
fn kinetic_fence_blocks_ground_movement_and_triggers_shard_damage() {
    let (mut f, wall) = formed_shard_fence();
    let hp_before = f.hp(f.foe);
    f.order(
        1,
        Order::Move {
            target: Target::Pos(f.pos(f.hero)),
        },
    );
    f.step(25);

    assert!(f.pos(f.foe).x > wall.x + rules::units(50));
    assert!(
        f.hp(f.foe) < hp_before,
        "Shard damage fires when walking into the fence"
    );
    assert!(f.world.landing_clear(f.foe, f.pos(f.foe)));
}

#[test]
fn kinetic_fence_blocks_a_forced_push_that_crosses_the_entire_wall() {
    let (mut f, wall) = formed_shard_fence();

    let before_push = f.pos(f.foe);
    f.world.push_unit_away(
        f.hero,
        f.foe,
        AbilityId::ELECTROMAGNETIC_REPULSION,
        before_push + Vec2::from_ints(100, 0),
        400,
        1,
    );
    f.step(1);

    assert_eq!(f.pos(f.foe), wall + Vec2::from_ints(66, 0));
    let reflected = f
        .world
        .push
        .get(f.foe)
        .expect("Shard starts a new knockback");
    assert!(reflected.aim.x > f.pos(f.foe).x);
    assert_eq!(reflected.aim.y, wall.y);
}

#[test]
fn repulsion_counts_eligible_health_loss_after_barriers() {
    use super::support::put_on;
    use bota_proto::Team;

    let mut f = disruptor_arena(200);
    set_disruptor_skills(&mut f, 18, 0, 0, 0, 0);
    disarm_both(&mut f, 600);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (0, -250));
    put_on(&mut f.world, ally, ModifierKind::Disarmed, 600);
    let roshan = f.world.spawn_unit(
        &bota_core::ROSHAN,
        Team::Neutral,
        f.mid + Vec2::from_ints(0, 250),
    );
    put_on(&mut f.world, roshan, ModifierKind::Disarmed, 600);
    let far_foe = f.spawn_seated(3, Team::Dire, HeroId::LION, (1700, 0));
    put_on(&mut f.world, far_foe, ModifierKind::Disarmed, 600);
    put_on(
        &mut f.world,
        f.hero,
        ModifierKind::Barrier {
            effect: EffectId::RUNE_SHIELD,
            dispel: bota_core::Dispel::No,
            kind: bota_core::BarrierKind::All,
            remaining: 400,
        },
        100,
    );
    for (source, amount, removal, reflected, expected) in [
        (f.foe, 300, false, false, 0),
        (f.foe, 200, false, false, 100),
        (f.foe, 100, true, false, 100),
        (ally, 100, false, false, 100),
        (f.hero, 100, false, false, 100),
        (f.foe, 100, false, true, 200),
        (roshan, 40, false, false, 240),
        (far_foe, 40, false, false, 240),
    ] {
        let mut hit = Hit::spell(
            Some(source),
            None,
            f.hero,
            amount,
            DamageKind::Pure,
            rules::NOMINAL_BP,
        );
        hit.removal = removal;
        hit.reflected = reflected;
        f.world.hits.push_back(hit);
        f.step(1);
        let charged = f
            .world
            .disruptor
            .repulsion
            .iter()
            .find(|entry| entry.unit == f.hero)
            .map_or(Fixed::ZERO, |entry| entry.damage);
        assert_eq!(
            charged,
            Fixed::from_int(expected),
            "source {source:?}, raw {amount}, removal {removal}, reflected {reflected}"
        );
        let cooldown = f
            .world
            .abilities
            .get(f.hero)
            .unwrap()
            .slots
            .iter()
            .find(|slot| slot.id == AbilityId::ELECTROMAGNETIC_REPULSION)
            .unwrap()
            .cooldown;
        assert_eq!(cooldown, 0);
    }
}

#[test]
fn kinetic_field_blocks_a_late_enemy_arc_across_the_entire_ring() {
    use bota_proto::{ItemId, Team};

    let mut f = disruptor_arena(1800);
    set_disruptor_skills(&mut f, 18, 0, 0, 4, 0);
    let center = f.mid + Vec2::from_ints(200, 0);
    f.cast(0, 2, Target::Pos(center));
    f.step(40);
    assert_eq!(f.world.disruptor.fields[0].formation_left, 0);
    let late = f.spawn_seated(2, Team::Dire, HeroId::LION, (700, 0));
    assert!(f.world.start_linear_push(
        late,
        ItemId::FORCE_STAFF,
        late,
        Some(Vec2::from_ints(-1, 0)),
        1000,
        1,
    ));
    f.step(1);
    assert!(
        f.pos(late).x > center.x,
        "the far side of the ring is unreachable through the wall"
    );

    // An enemy arriving inside by spawn still has to obey the wall on the way out.
    let inside = f.spawn_seated(3, Team::Dire, HeroId::LION, (300, 0));
    let radius = f.world.disruptor.fields[0].radius;
    f.world.transform.get_mut(inside).unwrap().facing = bota_proto::Angle { brads: 0 };
    let slot = super::hero_harness::give_item_slot(&mut f.world, inside, ItemId::FORCE_STAFF);
    f.use_item_on(3, slot as u8, inside);
    assert!(f.world.push.contains(inside));
    for _ in 0..13 {
        f.step(1);
        assert!(f.pos(inside).within(center, radius));
    }
}

/// A Kinetic Field formed around the foe standing at `inside`, after the foe stood at
/// `before` for the last five seconds: the ring's centre and radius.
fn field_around_foe_that_stood_at(
    f: &mut HeroTestFixture,
    before: Vec2,
    inside: Vec2,
) -> (Vec2, Fixed) {
    set_disruptor_skills(f, 18, 0, 4, 4, 0);
    disarm_both(f, 900);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    f.world.transform.get_mut(f.foe).unwrap().pos = before;
    f.step(150);
    f.world.transform.get_mut(f.foe).unwrap().pos = inside;
    f.cast(0, 2, Target::Pos(inside));
    f.step(35);
    let field = &f.world.disruptor.fields[0];
    assert_eq!(field.formation_left, 0);
    assert!(field.trapped.contains(&f.foe));
    (field.center, field.radius)
}

#[test]
fn kinetic_field_lets_a_glimpse_teleport_carry_its_prisoner_out() {
    let mut f = disruptor_arena(400);
    let outside = f.mid + Vec2::from_ints(1400, 0);
    let inside = f.mid + Vec2::from_ints(500, 0);
    let (center, radius) = field_around_foe_that_stood_at(&mut f, outside, inside);

    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(5);
    for _ in 0..60 {
        if f.world.disruptor.glimpses.is_empty() {
            break;
        }
        f.step(1);
    }
    assert!(f.world.disruptor.glimpses.is_empty(), "the Glimpse arrives");
    assert_eq!(
        f.pos(f.foe),
        outside,
        "Glimpse returns the foe to where it stood four seconds ago"
    );
    f.step(30);
    assert!(
        !f.world.disruptor.fields.is_empty(),
        "the field still stands"
    );
    assert!(
        !f.pos(f.foe).within(center, radius),
        "a teleport out of the ring is not pulled back by it"
    );
}

#[test]
fn kinetic_field_lets_a_blink_out_and_holds_a_blink_in() {
    use bota_proto::ItemId;

    let mut f = disruptor_arena(400);
    let inside = f.mid + Vec2::from_ints(500, 0);
    let (center, radius) = field_around_foe_that_stood_at(&mut f, inside, inside);
    let blink = super::hero_harness::give_item_slot(&mut f.world, f.foe, ItemId::BLINK_DAGGER);
    let out = center + Vec2::from_ints(900, 0);
    f.use_item(1, blink as u8, Target::Pos(out));
    f.step(3);
    assert_eq!(f.pos(f.foe), out, "the blink lands at its aim");
    f.step(20);
    assert!(
        !f.pos(f.foe).within(center, radius),
        "a blink out of the ring is not pulled back by it"
    );

    super::support::clear_item_cooldown(&mut f.world, f.foe, blink);
    f.use_item(1, blink as u8, Target::Pos(center));
    f.step(3);
    assert!(f.pos(f.foe).within(center, radius));
    f.order(
        1,
        Order::Move {
            target: Target::Pos(out),
        },
    );
    f.step(30);
    assert!(
        f.pos(f.foe).within(center, radius),
        "a blink into the ring is held by it like anyone standing inside"
    );
}
