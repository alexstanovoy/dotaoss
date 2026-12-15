//! Mars (`npc_dota_hero_mars`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags as Sf,
    TalentSlot, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, CausalEvent, DurationExt, Seat, SeatHandle, TestServer, arena_east,
    arena_offset,
};

use dotaoss_scenarios::helpers::{
    ad_duel, arena_facing, arena_passive, passive_vs_pudge, rad, wait_ab_hit,
};

fn mars_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::MARS, lvl, skills, dx)
}

#[test]
fn spear_of_mars_skewers_impales_on_arena_wall_bkb_and_talents() {
    let (mut s, [mars, foe]) = mars_p(18, &[(Ab::MARS_SPEAR, 4), (Ab::ARENA_OF_BLOOD, 3)], 250);

    let mars_pos = s.view(mars).pos;
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, mars_pos)
        .until_cast();
    s.advance(0.4.s());

    let foe_pos = s.view(foe).pos;
    let log = s.measure(mars, |s| {
        s.hero(mars)
            .cast_on(Ab::MARS_SPEAR, foe_pos + Vec2::from_ints(500, 0))
            .until_effect(foe, Ef::MARS_SPEAR_STUN);
        s.advance(0.2.s());
    });
    log.assert_order(&[
        CausalEvent::damaged(foe, Ab::MARS_SPEAR),
        CausalEvent::damaged(foe, Ab::ARENA_OF_BLOOD),
    ]);
    assert_eq!(log.damaged(foe).by_ability(Ab::MARS_SPEAR).amounts(), [238]);
    assert_eq!(
        log.damaged(foe).by_ability(Ab::ARENA_OF_BLOOD).amounts(),
        [190]
    );
    s.expect_status(foe, Sf::STUNNED);

    // 7.42 BKB: magical damage hits (325 * 73% * 40% = 95), does NOT skewer or stun.
    let (mut s, [mars, foe]) = mars_p(18, &[(Ab::MARS_SPEAR, 4)], 250);
    s.hero(foe).spell_immune(5.s());
    let pos_bkb = s.view(foe).pos;
    assert_eq!(
        s.hero(mars)
            .cast_on(Ab::MARS_SPEAR, pos_bkb + Vec2::from_ints(400, 0))
            .until_hit_on(foe)
            .damaged(foe)
            .by_ability(Ab::MARS_SPEAR)
            .amounts(),
        [95]
    );
    s.expect_no_effect(foe, Ef::MARS_SPEAR_IMPALE);
    s.expect_no_effect(foe, Ef::MARS_SPEAR_STUN);
}

#[test]
fn spear_of_mars_shard_double_skewer_and_burning_trail() {
    let (mut s, [mars, foe, bkb_foe]) = TestServer::arena([
        rad(HeroId::MARS, 15, &[(Ab::MARS_SPEAR, 4)]).shard(),
        Seat::dire(HeroId::PUDGE).east(220),
        Seat::dire(HeroId::LION).east(-1500),
    ])
    .passive()
    .build();

    let trail_spot = arena_offset(250, 140);
    let creep = s.spawn_demo_melee_creep(mars, Team::Dire, trail_spot);
    let foe_pos = s.view(foe).pos;
    let log = s.measure(mars, |s| {
        s.hero(mars)
            .cast_on(Ab::MARS_SPEAR, foe_pos + Vec2::from_ints(500, 0))
            .until_cast();
        s.advance(1.2.s());
    });
    let creep_losses = log.damaged_unit(creep.id()).amounts();
    assert!(
        creep_losses[0] == 325
            && creep_losses.len() > 1
            && creep_losses[1..].iter().all(|&d| d == 20)
    );
    let foe_losses = log.damaged(foe).amounts();
    assert!(
        foe_losses[0] == 238 && foe_losses.len() > 1 && foe_losses[1..].iter().all(|&d| d == 15)
    );
    assert!(!s.view_of(mars).ground_zones.is_empty());
    s.expect_effect(creep, Ef::MARS_SPEAR_BURN);

    // P0: Shard burning trail Magical damage hits BKB'd enemy (6/beat on L1 Lion), slow suppressed.
    s.hero(bkb_foe).at(trail_spot).hold().spell_immune(5.s());
    let ms_before = s.view(bkb_foe).move_speed;
    let trail_hits = s
        .measure(mars, |s| s.advance(0.7.s()))
        .damaged(bkb_foe)
        .amounts();
    assert!(!trail_hits.is_empty() && trail_hits.iter().all(|&d| d == 6));
    assert_eq!(s.view(bkb_foe).move_speed, ms_before);
}

#[test]
fn gods_rebuke_cone_crit_true_strike_knockback_slow_and_talents() {
    let (mut s, [mars, foe]) = arena_passive([
        rad(HeroId::MARS, 15, &[(Ab::GODS_REBUKE, 4)]),
        Seat::dire(HeroId::WINDRUNNER)
            .east(300)
            .learn(Ab::WINDRUN, 1),
    ]);

    // Windrun gives 100% evasion to prove True Strike; stun so foe stays where knockback lands.
    s.hero(foe).cast(Ab::WINDRUN).until_cast();
    assert_eq!(s.view(foe).evasion, Fixed::ONE);
    s.hero(mars).stun(foe, 10.s());

    let behind = s.spawn_demo_melee_creep(mars, Team::Dire, arena_east(-200));
    let (behind_hp, foe_pos_before, mark) =
        (s.unit_view(behind).hp, s.view(foe).pos, s.checkpoint());
    s.hero(mars)
        .cast_on(Ab::GODS_REBUKE, foe_pos_before)
        .until_cast();
    let cd_before = s.view(mars).ability_cooldown_remaining(Ab::GODS_REBUKE);
    s.wait_forced_move_end(foe);

    let hits = s.events_for(mars).since(mark).damaged(foe).amounts();
    assert!(hits.len() == 1 && hits[0] > 150);
    assert_eq!(s.unit_view(behind).hp, behind_hp);
    s.expect_effect(foe, Ef::MARS_GODS_REBUKE_SLOW);
    s.observe(foe)
        .pos
        .assert_eq(foe_pos_before + Vec2::from_ints(150, 0));

    // L15R (-1.5s God's Rebuke cooldown).
    let aim = s.view(foe).pos;
    s.hero(mars)
        .talent(TalentSlot(3))
        .refresh_hero(true, true)
        .cast_on(Ab::GODS_REBUKE, aim)
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        cd_before.saturating_sub(s.view(mars).ability_cooldown_remaining(Ab::GODS_REBUKE)),
        1.5.s(),
        "L15R -1.5s CD"
    );
}

#[test]
fn bulwark_directional_reduction_break_facing_lock_and_projectile_redirect() {
    let (mut s, [mars, foe]) = arena_facing([
        rad(HeroId::MARS, 10, &[(Ab::BULWARK, 4)]).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .item(ItemId::RAPIER)
            .held(),
    ]);

    let hit_mars = |s: &mut TestServer| {
        s.measure(mars, |s| {
            s.hero(foe).attack(mars).until_hit().hold();
        })
        .damaged(mars)
        .total()
    };
    let front_dmg = hit_mars(&mut s);

    // Turn Mars away and stun so Mars cannot auto-turn while Pudge swings (rear = 0% reduction).
    s.hero(mars).face_toward(arena_east(-400)).hold();
    s.hero(foe).stun(mars, 3.s());
    assert!(hit_mars(&mut s) > front_dmg * 2 + 50);

    s.hero(foe).at(arena_east(300)).hold();
    s.wait_status_end(mars, Sf::STUNNED);
    s.hero(mars)
        .refresh_hero(false, true)
        .face_toward(foe)
        .hold();
    s.break_passives(mars, 4.s());
    s.hero(mars).hold();
    assert!(hit_mars(&mut s) > front_dmg * 2 + 50);
    s.hero(foe).at(arena_east(300)).hold();
    s.hero(mars).refresh_hero(false, true);

    // Active Bulwark toggle: disarms, slows by 18% (310 -> 254.2), locks facing while moving.
    s.wait_status_end(mars, Sf::BROKEN);
    s.hero(mars).face_toward(foe).hold();
    let facing_before = s.view(mars).facing;
    s.hero(mars).cast(Ab::BULWARK).until_cast();
    s.expect_status(mars, Sf::DISARMED);
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(mars).move_speed,
        Fixed::from_ratio(2542, 10),
        "-18% MS"
    );
    s.hero(mars).move_to(arena_east(-300));
    s.advance(0.35.s());
    assert_eq!(s.view(mars).facing, facing_before);
}

#[test]
fn arena_of_blood_traps_spears_wall_blocks_projectiles_scepter_and_reset() {
    let (mut s, [mars, foe, sniper]) = TestServer::arena([
        rad(
            HeroId::MARS,
            25,
            &[(Ab::MARS_SPEAR, 1), (Ab::ARENA_OF_BLOOD, 3)],
        )
        .scepter()
        .talent(TalentSlot(6))
        .passive(),
        Seat::dire(HeroId::PUDGE).east(150).passive(),
        Seat::dire(HeroId::SNIPER)
            .east(900)
            .item(ItemId::RAPIER)
            .held(),
    ])
    .build();

    let center = s.view(foe).pos;
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, center)
        .until_cast();
    s.advance(0.4.s());
    assert!(
        s.view_of(mars)
            .ground_zones
            .iter()
            .any(|z| z.ability == Ab::ARENA_OF_BLOOD)
    );
    s.expect_effect(mars, Ef::MARS_ARENA_REGEN);

    // Trapped foe trying to walk out stays trapped and gets speared (190 per hit).
    let spears = s
        .measure(mars, |s| {
            s.hero(foe).move_to(center + Vec2::from_ints(1200, 0));
            s.advance(1.5.s());
        })
        .damaged(foe)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .amounts();
    assert!(!spears.is_empty() && spears.iter().all(|&d| d == 190));
    s.observe(foe).pos.assert_within(
        center,
        dotaoss_testkit::Interval::data(
            "Arena of Blood radius",
            Fixed::ZERO..=Fixed::from_int(550),
        ),
    );

    // Enemy ranged attack projectile crossing Arena wall is blocked.
    s.measure(mars, |s| {
        s.hero(sniper).attack(mars);
        s.advance(1.s());
        s.hero(sniper).hold();
    })
    .damaged(mars)
    .assert_none();

    // Scepter kill inside Arena restores 35% max HP (847) & Mana (353) and grants kill buff.
    s.hero(mars).set_pools(10, 20);
    assert_eq!((s.view(mars).max_hp, s.view(mars).max_mana), (2420, 1011));
    let foe_hp = s.view(foe).hp;
    if foe_hp > 60 {
        s.hero(foe)
            .damage_on(foe, (foe_hp - 40) as u16, DamageKind::Pure);
    }
    let aim = s.view(foe).pos;
    let kill_log = s.measure(mars, |s| {
        s.hero(mars)
            .cast_on(Ab::MARS_SPEAR, aim)
            .until_death_of(foe);
    });
    assert_eq!(
        (
            kill_log.heals().on(mars).total(),
            kill_log.heals().on(mars).total_mana()
        ),
        (847, 353)
    );
    s.expect_effect(mars, Ef::MARS_ARENA_KILL_BUFF);

    s.hero(mars).reset_hero();
    assert!(
        !s.view_of(mars)
            .ground_zones
            .iter()
            .any(|z| z.ability == Ab::ARENA_OF_BLOOD)
    );
}

#[test]
fn dauntless_innate_regen_when_outnumbered_and_respects_break() {
    let (mut s, [mars, _]) = mars_p(1, &[], 300);
    let regen_1v1 = s.view(mars).hp_regen;

    let extra = s.spawn_created_hero(mars, HeroId::LION, true, arena_offset(250, 100));
    s.unit(extra).hold();
    s.wait_effect(mars, Ef::MARS_DAUNTLESS);
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(mars).hp_regen,
        regen_1v1 * Fixed::from_ratio(3, 2),
        "+50% regen"
    );

    s.break_passives(mars, 4.s());
    s.wait_effect_end(mars, Ef::MARS_DAUNTLESS);
}

#[test]
fn mars_ability_draft_on_non_mars_body() {
    let (mut s, [sven, foe]) = ad_duel(
        vec![
            Ab::GODS_REBUKE,
            Ab::BULWARK,
            Ab::MARS_SPEAR,
            Ab::ARENA_OF_BLOOD,
        ],
        rad(HeroId::SVEN, 7, &[(Ab::GODS_REBUKE, 4)]),
        250,
        true,
    );
    let aim = s.view(foe).pos;
    s.measure(sven, |s| {
        s.hero(sven).cast_on(Ab::GODS_REBUKE, aim).until_cast();
    })
    .damaged(foe)
    .assert_any();
    s.expect_effect(foe, Ef::MARS_GODS_REBUKE_SLOW);
}

#[test]
fn gods_rebuke_pushes_without_stunning() {
    let (mut s, [mars, foe]) = mars_p(1, &[(Ab::GODS_REBUKE, 1)], 300);
    let at = s.view(foe).pos;
    s.hero(mars).cast_on(Ab::GODS_REBUKE, at).until_cast();
    s.wait_forced_move(foe);
    s.advance(0.1.s());
    assert_ne!(s.view(foe).pos, at);
    s.expect_no_status(foe, Sf::STUNNED);
}

#[test]
fn spear_of_mars_pins_a_hero_short_of_the_trees_it_impales_on() {
    let (mut s, [mars, foe]) = mars_p(18, &[(Ab::MARS_SPEAR, 4)], 250);
    let tree = s.view(foe).pos + Vec2::from_ints(300, 0);
    for dy in [-100, 0, 100] {
        s.plant_tree(mars, tree + Vec2::from_ints(0, dy));
    }
    s.hero(mars)
        .hold()
        .cast_on(Ab::MARS_SPEAR, tree)
        .until_effect(foe, Ef::MARS_SPEAR_STUN);
    assert!(s.view(foe).pos.x < tree.x);
}

#[test]
fn arena_of_blood_lets_a_glimpse_teleport_carry_its_prisoner_out() {
    let (mut s, [mars, foe, disruptor]) = TestServer::arena([
        rad(HeroId::MARS, 18, &[(Ab::ARENA_OF_BLOOD, 3)]),
        Seat::dire(HeroId::PUDGE).east(1400),
        rad(HeroId::DISRUPTOR, 18, &[(Ab::GLIMPSE, 4)]).offset(0, 300),
    ])
    .passive()
    .build();

    let (outside, inside) = (s.view(foe).pos, arena_east(200));
    s.advance(5.s());
    s.hero(foe).at(inside).hold();
    // Cast slightly off-center so Lv1 Pudge is inside the ring without taking exact-center
    // Lv3 wall-spear hits (260 Magical/s) while Glimpse travels.
    let center = inside + Vec2::from_ints(50, 0);
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, center)
        .until_cast();
    s.advance(0.4.s());
    s.hero(disruptor).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.wait_until(3.s(), "Glimpse teleports foe outside", |s| {
        s.view(foe).pos.within(outside, Fixed::from_int(30))
    });
    s.advance(1.s());
    assert!(
        s.view_of(mars)
            .ground_zones
            .iter()
            .any(|z| z.ability == Ab::ARENA_OF_BLOOD)
    );
    assert!(!s.view(foe).pos.within(center, Fixed::from_int(550)));
}

#[test]
fn arena_of_blood_lets_a_blink_out_and_holds_a_blink_in() {
    let (mut s, [mars, foe]) = mars_p(18, &[(Ab::ARENA_OF_BLOOD, 3)], 200);
    s.hero(foe).item(ItemId::BLINK_DAGGER);

    // Offset the Arena center slightly so foe is inside the ring without standing on the exact
    // center where Dota 7.42a's wall-spear check triggers and puts Blink Dagger on damage cooldown.
    let center = s.view(foe).pos + Vec2::from_ints(50, 0);
    let out = center + Vec2::from_ints(1000, 0);
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, center)
        .until_cast();
    s.advance(0.4.s());

    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, out)
        .until_completed();
    s.advance(0.7.s());
    assert!(!s.view(foe).pos.within(center, Fixed::from_int(550)));

    s.hero(foe)
        .refresh_hero(true, false)
        .use_item_on(ItemId::BLINK_DAGGER, center)
        .until_completed()
        .move_to(out);
    s.advance(1.s());
    s.observe(foe).pos.assert_within(
        center,
        dotaoss_testkit::Interval::data(
            "Arena of Blood radius",
            Fixed::ZERO..=Fixed::from_int(550),
        ),
    );
}

#[test]
fn bulwark_point_target_faces_aim_and_grants_phased_movement() {
    let (mut s, [mars, _]) = mars_p(7, &[(Ab::BULWARK, 4)], 400);
    let mars_pos = s.view(mars).pos;
    let aim_north = mars_pos + Vec2::from_ints(0, 300);
    s.hero(mars)
        .cast_on(Ab::BULWARK, Target::Pos(aim_north))
        .until_cast();
    s.expect_status(mars, Sf::DISARMED);
    assert!(s.view(mars).is_phased());
    assert_eq!(
        s.view(mars).facing,
        dotaoss_core::facing_towards(mars_pos, aim_north)
    );
}

#[test]
fn mars_arena_spear_knockback_persists_after_contact() {
    let (mut s, [mars, axe]) = TestServer::arena([
        rad(HeroId::MARS, 6, &[(Ab::ARENA_OF_BLOOD, 1)]).held(),
        Seat::dire(HeroId::AXE).offset(490, 120).passive(),
    ])
    .build();
    let (center, mark) = (s.view(mars).pos, s.checkpoint());
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, center)
        .until_cast();
    wait_ab_hit(&mut s, mars, mark, axe, Ab::ARENA_OF_BLOOD, 1.s());
    assert!(
        s.view(axe)
            .forced
            .is_some_and(|m| m.ability == Ab::ARENA_OF_BLOOD)
    );
}

#[test]
fn mars_dauntless_keeps_the_same_regen_when_an_allied_hero_arrives() {
    let (mut s, [mars, ally, _, _]) = TestServer::arena([
        Seat::rad(HeroId::MARS),
        Seat::rad(HeroId::AXE).at(Vec2::from_ints(6500, 5000)),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
        Seat::dire(HeroId::LION).at(arena_offset(500, 0)),
    ])
    .build();
    s.advance(0.15.s());
    s.expect_effect(mars, Ef::MARS_DAUNTLESS);
    let without_ally = s.view(mars).hp_regen;
    s.hero(ally).at(arena_offset(-250, 0));
    s.advance(0.15.s());
    assert_eq!(s.view(mars).hp_regen, without_ally);
}

#[test]
fn mars_spear_of_mars_impales_spirit_bear() {
    let (mut s, [mars, ld]) = TestServer::arena([
        Seat::rad(HeroId::MARS).learn(Ab::MARS_SPEAR, 1),
        Seat::dire(HeroId::LONE_DRUID).east(300),
    ])
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.require_unit(ld, |u| u.kind == UnitKind::CreepHero);
    s.hero(ld).at(arena_offset(0, 300)).stop();
    s.unit(bear).stop();
    s.advance(150.ms());
    // The tree stands on the spear's line, half again as far beyond the bear.
    let bear_pos = s.unit_view(bear).pos;
    let tree_spot = Vec2::from_ints(
        bear_pos.x.to_int() + (bear_pos.x.to_int() - ARENA_WEST.x.to_int()) / 2,
        bear_pos.y.to_int() + (bear_pos.y.to_int() - ARENA_WEST.y.to_int()) / 2,
    );
    s.plant_tree(mars, tree_spot);

    let (hp0, bpos) = (s.unit_view(bear).hp, s.unit_view(bear).pos);
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, bpos)
        .until_effect(bear, Ef::MARS_SPEAR_STUN);
    assert!(s.unit_view(bear).hp < hp0);
}

#[test]
fn mars_spear_stun_reveals_invisible_targets() {
    const MID_OPEN: Vec2 = Vec2::from_ints(9000, 9000);
    let (mut s, [mars, bh]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .at(MID_OPEN + Vec2::from_ints(200, 0))
            .learn(Ab::MARS_SPEAR, 1),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .at(MID_OPEN + Vec2::from_ints(200, 0))
            .learn(Ab::SHADOW_WALK, 1),
    ])
    .with_fog()
    .build();
    s.plant_tree(mars, MID_OPEN + Vec2::from_ints(360, 0));
    s.hero(mars).at(MID_OPEN + Vec2::from_ints(-700, 0)).stop();
    s.hero(bh)
        .at(MID_OPEN + Vec2::from_ints(200, 0))
        .stop()
        .cast(Ab::SHADOW_WALK)
        .until_cast();
    s.wait_status(bh, Sf::INVISIBLE);
    s.hero(mars).at(MID_OPEN).stop();
    s.advance(100.ms());
    assert!(s.entity_of(mars, bh).is_none());

    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, MID_OPEN + Vec2::from_ints(400, 0))
        .until_effect(bh, Ef::MARS_SPEAR_STUN);
    assert!(s.entity_of(mars, bh).is_some());
}

#[test]
fn mars_shard_spear_trail_does_not_stack_and_lingers_dot() {
    let (mut s, [mars, axe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .learn(Ab::MARS_SPEAR, 1)
            .shard()
            .held(),
        Seat::dire(HeroId::AXE).offset(300, 160).held(),
    ])
    .build();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(900))
        .until_effect(axe, Ef::MARS_SPEAR_BURN);
    s.expect_no_effect(axe, Ef::MARS_SPEAR_IMPALE);

    s.hero(axe).at(arena_offset(300, 550)).stop();
    let pulses = s
        .measure(axe, |s| s.advance(2.2.s()))
        .damaged(axe)
        .by_ability(Ab::MARS_SPEAR)
        .count();
    assert_eq!(pulses, 4);
    s.expect_no_effect(axe, Ef::MARS_SPEAR_BURN);
}

#[test]
fn mars_bulwark_active_does_not_redirect_attacks_at_allies_in_front() {
    let (mut s, [mars, axe, drow]) = TestServer::arena([
        Seat::rad(HeroId::MARS).learn(Ab::BULWARK, 1),
        Seat::rad(HeroId::AXE).east(300),
        Seat::dire(HeroId::DROW_RANGER).east(650),
    ])
    .build();
    s.hero(mars).move_to(arena_east(50));
    s.advance(350.ms());
    s.hero(mars)
        .stop()
        .cast(Ab::BULWARK)
        .until_effect(mars, Ef::MARS_BULWARK_ACTIVE);
    let (axe_hp0, mars_hp0) = (s.view(axe).hp, s.view(mars).hp);
    s.hero(drow).attack(axe);
    s.advance(3.s());
    assert_eq!(s.view(mars).hp, mars_hp0);
    assert!(s.view(axe).hp < axe_hp0);
}

/// H2-120: Mars `Dauntless` (innate) must NOT feedback-explode with HP regen amplification (SnY + Heart)
/// (live Dota 7.42a confirmed: bounded at `215.664` with SnY+Heart+5 enemies).
#[test]
fn mars_dauntless_hp_regen_does_not_explode_with_regen_amp() {
    let (mut s, [mars, _, _, _]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(15)
            .items([ItemId::SANGE_AND_YASHA, ItemId::HEART]),
        Seat::dire(HeroId::AXE).east(150),
        Seat::dire(HeroId::SVEN).offset(0, 150),
        Seat::dire(HeroId::LION).east(-150),
    ])
    .immortal_heroes(true)
    .build();

    s.advance(0.7.s());
    assert!(s.view(mars).hp_regen < Fixed::from_int(250));
}

/// Dota 7.42a: Arena of Blood (`radius 550`, `spear_distance_from_wall 160`) cast centered on the
/// exact position of an enemy hero triggers wall-spear hits once per second (Lv1 `spear_damage = 80`
/// Magical, two hits in 1.5s -> `2 * ceil(80 * (1 - 0.295)) = 114` damage, net `-106` HP with Doom's
/// regen), while an enemy standing off-center well inside the ring takes zero wall-spear damage.
#[test]
fn mars_arena_of_blood_exact_center_takes_wall_spear_damage() {
    let (mut s, [mars, doom]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .at(ARENA_WEST)
            .level(20)
            .learn(Ab::ARENA_OF_BLOOD, 1)
            .disarmed(),
        Seat::dire(HeroId::DOOM_BRINGER)
            .at(arena_east(320))
            .level(11)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let center = s.observe(doom).pos.into_inner();
    let mr_bp = s.view(doom).magic_resist_bp();
    let expected_hit = dotaoss_core::Damage::whole(80)
        .mitigate(dotaoss_proto::DamageKind::Magical, Fixed::ZERO, mr_bp)
        .ceil();
    let hp_before = s.observe(doom).hp;
    let mark = s.checkpoint();
    s.hero(mars).cast_on(Ab::ARENA_OF_BLOOD, center);
    s.advance(1.5.s());

    // Formation completes at 0.3s (cast point 0.2s + formation 0.1s), firing two spear hits in 1.5s.
    s.observe_damage_since(mark, doom)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_eq(expected_hit * 2);
    assert!(s.view(doom).hp < hp_before.value());

    // Negative control: 50u off-center is 500u from the wall (> 160u) and takes zero spear damage.
    s.hero(mars).refresh_hero(true, true);
    s.hero(doom).at(center + Vec2::from_ints(50, 0)).hold();
    let mark_off = s.checkpoint();
    s.hero(mars).cast_on(Ab::ARENA_OF_BLOOD, center);
    s.advance(1.5.s());
    s.observe_damage_since(mark_off, doom)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_eq(0);
}

/// Dota 7.42a's Spear of Mars displaces the second hero hit without stunning that hero.
/// `crates/dotaoss_server/src/game/systems/mars.rs:597` uses a push that stuns the secondary victim.
/// Bug class: secondary knockback control.
#[test]
fn dotaoss_bug_spear_of_mars_secondary_knockback_does_not_stun() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [mars, _axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(9)
            .learn(Ab::MARS_SPEAR, 4)
            .passive(),
        Seat::dire(HeroId::AXE).east(220).passive(),
        Seat::dire(HeroId::SVEN).east(390).passive(),
    ])
    .build();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(500))
        .until_damage_on(sven);
    s.advance(66.ms());
    s.observe(sven).stunned.assert_false();
}

/// Dota phases the first hero carried by Spear of Mars during the flight.
/// Rule class is forced-movement collision.
#[test]
fn dotaoss_bug_spear_of_mars_phases_the_hero_it_carries() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [mars, axe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).learn(Ab::MARS_SPEAR, 1).passive(),
        Seat::dire(HeroId::AXE).east(210).passive(),
    ])
    .build();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(800))
        .until_damage_on(axe);
    s.advance(100.ms());
    let carried = s.observe(axe);
    carried.stunned.assert_true();
    carried.phased.assert_true();
}
