//! Black-box causal E2E tests for Disruptor (7.42a).

use dotaoss_core::rules;
use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, ObjectiveKind,
    ObjectiveSet, Order, RuneKind, StatusFlags, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TestServer, arena_east, arena_offset,
    dist_units, east, offset,
};

use dotaoss_scenarios::helpers::{
    ab_dmg, ab_hits, ab_hits_over, fx, pduel, pickup_rune, pvs_pudge,
};

fn dis(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    pvs_pudge(HeroId::DISRUPTOR, dx, lvl, skills)
}

fn formed_shard_fence() -> (TestServer, [SeatHandle; 2], Vec2) {
    let (mut s, [d, foe]) = dis(400, 18, &[(Ab::KINETIC_FIELD, 4)]);
    s.hero(d).shard();
    let wall = east(s.view(d).pos, 200);
    s.hero(d).cast_on(Ab::KINETIC_FENCE, wall).until_cast();
    s.advance(0.7.s());
    s.expect_no_effect(foe, Ef::DISRUPTOR_REPULSION_TOUCH_LOCKOUT);
    (s, [d, foe], wall)
}

fn field_around_foe(
    s: &mut TestServer,
    d: SeatHandle,
    foe: SeatHandle,
    before: Vec2,
    inside: Vec2,
) -> Vec2 {
    s.hero(d)
        .level(18)
        .skills(&[(Ab::GLIMPSE, 4), (Ab::KINETIC_FIELD, 4)]);
    s.hero(d)
        .control(d, ControlKind::Disarm, 30.s())
        .control(foe, ControlKind::Disarm, 30.s());
    s.hero(foe).at(before).stop();
    s.advance(5.s());
    s.hero(foe).at(inside).stop();
    s.hero(d).cast_on(Ab::KINETIC_FIELD, inside).until_cast();
    s.advance(1.2.s());
    inside
}

#[test]
fn thunder_strike_fires_four_strikes_and_basic_dispels() {
    // 4 strikes over 6s: L4 120 Magical through 27% MR -> [88] + [88; 3].
    let (mut s, [d, foe]) = dis(400, 25, &[(Ab::THUNDER_STRIKE, 4)]);
    let m = s.checkpoint();
    s.hero(d).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(120.ms());
    s.expect_effect(foe, Ef::THUNDER_STRIKE);
    s.expect_effect(foe, Ef::THUNDER_STRIKE_SLOW);
    assert_eq!(ab_hits(&s, d, m, foe, Ab::THUNDER_STRIKE), [88]);
    assert_eq!(
        ab_hits_over(&mut s, d, foe, Ab::THUNDER_STRIKE, 6.5.s()),
        [88; 3]
    );

    // Basic dispel removes Thunder Strike.
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::THUNDER_STRIKE, foe)
        .until_effect(foe, Ef::THUNDER_STRIKE);
    s.activate_lotus(foe);
    s.wait_effect_end(foe, Ef::THUNDER_STRIKE);
}

#[test]
fn thunder_strike_linkens_block_and_lotus_reflection() {
    let (mut s, [d, foe]) = dis(400, 25, &[(Ab::THUNDER_STRIKE, 4)]);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(d).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(150.ms());
    s.expect_no_effect(foe, Ef::THUNDER_STRIKE);

    // Lotus Orb reflects Thunder Strike onto Disruptor.
    let (mut s2, [d2, foe2]) = dis(400, 25, &[(Ab::THUNDER_STRIKE, 4)]);
    s2.activate_lotus(foe2);
    s2.hero(d2).cast_on(Ab::THUNDER_STRIKE, foe2);
    s2.wait_effect(foe2, Ef::THUNDER_STRIKE);
    s2.wait_effect(d2, Ef::THUNDER_STRIKE);
}

#[test]
fn thunder_strike_deals_reduced_bkb_damage_without_slow() {
    let (mut s, [d, foe]) = dis(400, 25, &[(Ab::THUNDER_STRIKE, 4)]);
    s.hero(foe).spell_immune(10.s());
    let bkb_ms = s.view(foe).move_speed;
    let m = s.checkpoint();
    s.hero(d).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(300.ms());
    assert_eq!(ab_hits(&s, d, m, foe, Ab::THUNDER_STRIKE), [36]);
    assert_eq!(s.view(foe).move_speed, bkb_ms);
}

#[test]
fn glimpse_cast_range_scales_from_level_one_to_level_four() {
    let base = Vec2::from_ints(7000, 7000);
    let (mut s, [d, foe]) = dis(400, 25, &[(Ab::GLIMPSE, 1)]);
    s.hero(d).at(base).hold();
    s.hero(foe).at(east(base, 1200)).hold();

    s.hero(d).cast_on(Ab::GLIMPSE, foe).until_cast();
    assert!(
        s.view(d).pos.x > base.x + fx(300),
        "L1 (600u) walks closer from 1200u"
    );
    s.hero(d).stop();
    s.advance(50.ms());
    s.hero(d)
        .at(base)
        .learn(Ab::GLIMPSE, 3)
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(east(base, 1200)).hold();
    s.hero(d).cast_on(Ab::GLIMPSE, foe).until_cast();
    assert!(
        dist_units(s.view(d).pos, base) <= 5,
        "L4 (1800u) casts from 1200u"
    );
}

#[test]
fn glimpse_backtracks_enemy_to_four_second_origin_with_distance_damage() {
    let (mut s, [d, foe]) = dis(400, 25, &[(Ab::GLIMPSE, 4)]);
    let origin = s.view(foe).pos;
    s.advance(0.35.s());
    s.hero(foe).at(east(origin, 900)).stop();
    s.advance(0.5.s());

    let m = s.checkpoint();
    s.hero(d).cast_on(Ab::GLIMPSE, foe);
    s.wait_until(2.5.s(), "Glimpse returns foe", |s| {
        s.view(foe).pos == origin
    });
    assert_eq!(ab_hits(&s, d, m, foe, Ab::GLIMPSE), [205]);
}

#[test]
fn glimpse_l25_charges_keep_second_charge_ready() {
    let (mut s, [d, foe]) = dis(400, 25, &[(Ab::GLIMPSE, 4)]);
    s.hero(d).talent(TalentSlot(7));
    s.advance(0.35.s());
    s.hero(d).cast_on(Ab::GLIMPSE, foe).until_cast();
    assert!(s.view(d).ability_ready(Ab::GLIMPSE));
    assert_eq!(s.view(d).ability(Ab::GLIMPSE).charges, 1);
}

#[test]
fn glimpse_teleport_is_blocked_by_bkb() {
    let (mut s, [d, foe]) = dis(400, 25, &[(Ab::GLIMPSE, 4)]);
    let p0 = s.view(foe).pos;
    s.advance(0.35.s());
    let p1 = east(p0, 700);
    s.hero(foe).at(p1).stop().spell_immune(10.s());
    s.hero(d).cast_on(Ab::GLIMPSE, foe);
    s.advance(2.s());
    assert_eq!(s.view(foe).pos, p1);
}

#[test]
fn kinetic_field_and_shard_kinetic_fence_barriers_and_bkb() {
    let (mut s, [d, foe]) = dis(350, 18, &[(Ab::KINETIC_FIELD, 4)]);
    s.hero(d).shard();
    let center = s.view(foe).pos;
    s.hero(d).cast_on(Ab::KINETIC_FIELD, center).until_cast();
    s.advance(1.2.s());
    s.hero(foe).move_to(east(center, 800));
    s.advance(1.5.s());
    assert!(dist_units(s.view(foe).pos, center) <= 360);
    assert!(s.view(d).ability(Ab::KINETIC_FENCE).visible);
    assert!(!dotaoss_core::ability_def(Ab::KINETIC_FENCE).unwrap().hidden);
}

#[test]
fn static_storm_ramping_damage_silence_scepter_mute_and_bkb() {
    let (mut s, [d, foe]) = dis(400, 18, &[(Ab::STATIC_STORM, 3)]);
    s.hero(d).scepter();
    let (center, hp0) = (s.view(foe).pos, s.view(foe).hp);
    s.hero(d).cast_on(Ab::STATIC_STORM, center);
    s.advance(0.55.s());
    s.expect_effect(foe, Ef::STATIC_STORM);
    assert!(s.view(foe).is_silenced() && s.view(foe).is_muted());
    let (early, hp_mid) = (hp0 - s.view(foe).hp, s.view(foe).hp);
    s.advance(4.s());
    assert!(hp_mid - s.view(foe).hp > early * 3);

    // 7.42 BKB: Magical damage still hits, silence & mute suppressed.
    let (mut s2, [d2, foe2]) = dis(400, 18, &[(Ab::STATIC_STORM, 3)]);
    s2.hero(d2).scepter();
    s2.hero(foe2).spell_immune(10.s());
    let (bkb_hp, fpos) = (s2.view(foe2).hp, s2.view(foe2).pos);
    s2.hero(d2).cast_on(Ab::STATIC_STORM, fpos);
    s2.advance(1.4.s());
    assert!(s2.view(foe2).hp < bkb_hp && !s2.view(foe2).is_silenced() && !s2.view(foe2).is_muted());
}

#[test]
fn electromagnetic_repulsion_triggers_on_threshold_knocks_back_and_starts_cooldown() {
    let (mut s, [d, bane]) = pduel(HeroId::DISRUPTOR, HeroId::BANE, 200, 18, &[]);
    s.hero(bane).level(7).learn(Ab::BRAIN_SAP, 4);
    let dist0 = dist_units(s.view(bane).pos, s.view(d).pos);
    let m = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, d).until_cast();
    s.advance(0.35.s());
    let hits = ab_hits(&s, d, m, bane, Ab::ELECTROMAGNETIC_REPULSION);
    // Repulsion deals 1.5 damage per whole point of intelligence, then magic resistance.
    let raw = s.view(d).attributes.intelligence.to_int() * 3 / 2;
    let retained = 10000 - s.view(bane).magic_resist_bp();
    assert_eq!(hits, [(raw * retained + 9999) / 10000]);
    assert!(dist_units(s.view(bane).pos, s.view(d).pos) > dist0 + 50);
    let cd = s
        .view(d)
        .ability_cooldown_remaining(Ab::ELECTROMAGNETIC_REPULSION);
    assert!(cd >= 4.4.s() && cd <= 5.s());
}

#[test]
fn electromagnetic_repulsion_is_disabled_by_break() {
    let (mut s, [d, bane]) = pduel(HeroId::DISRUPTOR, HeroId::BANE, 200, 18, &[]);
    s.hero(bane).level(7).learn(Ab::BRAIN_SAP, 4);
    s.apply_silver_edge_break(d);
    s.hero(bane)
        .control(bane, ControlKind::Disarm, 10.s())
        .hold();
    let m = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, d).until_cast();
    s.advance(0.35.s());
    assert_eq!(ab_dmg(&s, d, m, bane, Ab::ELECTROMAGNETIC_REPULSION), 0);
}

#[test]
fn disruptor_reset_hero_tears_down_kinetic_field_and_static_storm() {
    let (mut s, [d, foe]) = dis(200, 18, &[(Ab::KINETIC_FIELD, 4), (Ab::STATIC_STORM, 3)]);
    let p = s.view(foe).pos;
    s.hero(d)
        .cast_on(Ab::KINETIC_FIELD, p)
        .until_cast()
        .cast_on(Ab::STATIC_STORM, p)
        .until_cast();
    s.advance(1.1.s());
    s.expect_effect(foe, Ef::STATIC_STORM);

    s.hero(d).reset_hero();
    s.advance(150.ms());
    s.expect_no_effect(foe, Ef::STATIC_STORM);
    s.hero(foe).move_to(east(p, 700));
    s.advance(2.s());
    assert!(dist_units(s.view(foe).pos, p) > 400);
}

#[test]
fn glimpse_arrival_cancels_upheaval_and_removes_its_zone() {
    let (mut s, [d, _, warlock]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(18)
            .learn(Ab::GLIMPSE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(3000),
        Seat::dire(HeroId::WARLOCK)
            .east(400)
            .level(6)
            .learn(Ab::UPHEAVAL, 1)
            .held(),
    ])
    .build();

    let origin = s.view(warlock).pos;
    s.advance(0.25.s());
    let moved = east(origin, 300);
    s.hero(warlock).at(moved).cast_on(Ab::UPHEAVAL, moved);
    s.wait_until(1.5.s(), "Warlock channeling", |s| {
        s.view(warlock).is_channeling()
    });

    s.hero(d).cast_on(Ab::GLIMPSE, warlock).until_cast();
    s.advance(150.ms());
    assert!(s.view(warlock).is_channeling());
    s.wait_until(2.s(), "Glimpse teleports Warlock", |s| {
        s.view(warlock).pos == origin
    });
    assert!(!s.view(warlock).is_channeling());

    s.hero(d).at(moved);
    s.advance(0.5.s());
    s.expect_no_effect(d, Ef::UPHEAVAL);
}

#[test]
fn glimpse_rewinds_a_respawned_hero_only_within_their_new_life() {
    let (mut s, [d, foe]) = dis(400, 18, &[(Ab::GLIMPSE, 4)]);
    let before_death = s.view(foe).pos;
    s.advance(0.35.s());

    s.hero(foe).suicide();
    s.wait_death(foe);
    s.hero(foe).respawn();
    s.wait_until(0.5.s(), "foe respawns", |s| {
        s.try_view(foe).is_some_and(|u| u.hp > 0)
    });
    let respawn = s.view(foe).pos;
    assert_ne!(respawn, before_death);

    s.hero(foe)
        .clear_modifiers(foe)
        .control(foe, ControlKind::Disarm, 20.s())
        .stop();
    s.advance(0.3.s());
    let moved = east(respawn, -500);
    s.hero(foe).at(moved).stop();
    s.hero(d).at(east(moved, -400)).stop();

    s.hero(d).cast_on(Ab::GLIMPSE, foe);
    s.wait_until(2.s(), "Glimpse rewinds to respawn", |s| {
        s.view(foe).pos == respawn
    });
}

#[test]
fn kinetic_fence_blocks_ground_movement_and_triggers_shard_damage() {
    let (mut s, [d, foe], wall) = formed_shard_fence();
    let (hp0, hpos) = (s.view(foe).hp, s.view(d).pos);
    s.hero(foe).move_to(hpos);
    s.advance(0.85.s());
    assert!(s.view(foe).pos.x > wall.x + fx(50) && s.view(foe).hp < hp0);
}

#[test]
fn kinetic_fence_blocks_a_forced_push_that_crosses_the_entire_wall() {
    let (mut s, [d, foe], wall) = formed_shard_fence();
    // Walk foe west to finish 180-degree turn and face straight West into the wall.
    s.hero(foe).move_to(east(wall, 120));
    s.advance(380.ms());
    s.hero(foe).hold();
    let m = s.checkpoint();
    s.hero(foe)
        .item(ItemId::FORCE_STAFF)
        .use_item_on(ItemId::FORCE_STAFF, foe)
        .until_completed();
    s.advance(0.8.s());
    assert!(s.view(foe).pos.x > wall.x && ab_dmg(&s, d, m, foe, Ab::ELECTROMAGNETIC_REPULSION) > 0);
}

#[test]
fn repulsion_counts_post_barrier_and_blade_mail_damage_ignores_self_and_far() {
    let (mut s, [d, bane, zeus]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).level(18),
        Seat::dire(HeroId::BANE)
            .east(200)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4),
        Seat::dire(HeroId::ZEUS)
            .east(2500)
            .level(18)
            .learn(Ab::THUNDERGODS_WRATH, 3),
    ])
    .passive()
    .build();

    pickup_rune(&mut s, d, RuneKind::Shield, ARENA_WEST);
    s.hero(d).at(ARENA_WEST).hold();
    assert!(s.view(d).barriers[0].remaining >= 300);

    // Absorb barrier with Brain Sap (300 Pure each) until <=200 remains, then overflow <250 HP.
    while s.view(d).barriers.first().map_or(0, |b| b.remaining) > 200 {
        s.hero(bane)
            .refresh_hero(true, true)
            .cast_on(Ab::BRAIN_SAP, d)
            .until_cast();
    }
    assert!(s.view(d).ability_ready(Ab::ELECTROMAGNETIC_REPULSION));
    if s.view(d).barriers.first().map_or(0, |b| b.remaining) > 60 {
        s.hero(bane)
            .refresh_hero(true, true)
            .cast_on(Ab::BRAIN_SAP, d)
            .until_cast();
    }
    assert!(s.view(d).ability_ready(Ab::ELECTROMAGNETIC_REPULSION));

    // Self damage and far (>1500u) enemy damage (Zeus ult) must NOT trigger Repulsion.
    s.hero(d).damage_on(d, 300, DamageKind::Pure);
    s.hero(zeus).cast(Ab::THUNDERGODS_WRATH).until_cast();
    s.advance(150.ms());
    assert!(s.view(d).ability_ready(Ab::ELECTROMAGNETIC_REPULSION));

    // Blade Mail reflected damage DOES charge Repulsion and crosses 250.
    s.hero(bane)
        .item("item_blade_mail")
        .use_item("item_blade_mail");
    s.hero(d)
        .learn(Ab::THUNDER_STRIKE, 4)
        .cast_on(Ab::THUNDER_STRIKE, bane);
    s.wait_until(5.s(), "Blade Mail triggers Repulsion", |s| {
        !s.view(d).ability_ready(Ab::ELECTROMAGNETIC_REPULSION)
    });
}

#[test]
fn repulsion_ignores_hp_removal_from_heartstopper() {
    let (mut s, [d, necro]) = pduel(HeroId::DISRUPTOR, HeroId::NECROPHOS, 200, 18, &[]);
    s.hero(necro).level(7).learn(Ab::HEARTSTOPPER_AURA, 4);
    let hp0 = s.view(d).hp;
    s.advance(18.s());
    assert!(hp0 - s.view(d).hp >= 260 && s.view(d).ability_ready(Ab::ELECTROMAGNETIC_REPULSION));
}

#[test]
fn repulsion_triggers_on_roshan_damage() {
    let (mut s, [d, _]) = TestServer::builder()
        .arena_defaults()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(ARENA_WEST)
                .level(18),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(2000)),
        ])
        .build();
    let (_, rosh_pos) = s.find_roshan_in_pit(d);
    s.hero(d)
        .at(east(rosh_pos, -150))
        .control(d, ControlKind::Disarm, 30.s())
        .hold();
    s.wait_until(10.s(), "Roshan triggers Repulsion", |s| {
        !s.view(d).ability_ready(Ab::ELECTROMAGNETIC_REPULSION)
    });
}

#[test]
fn kinetic_field_blocks_a_late_enemy_arc_across_the_entire_ring() {
    let (mut s, [d, _, late, inside]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(18)
            .learn(Ab::KINETIC_FIELD, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1800),
        Seat::dire(HeroId::LION).east(2500),
        Seat::dire(HeroId::LION).east(2700),
    ])
    .build();
    let center = arena_east(200);
    s.hero(d).cast_on(Ab::KINETIC_FIELD, center).until_cast();
    s.advance(1.2.s());

    s.hero(late)
        .at(arena_east(700))
        .item(ItemId::FORCE_STAFF)
        .face_toward(center)
        .use_item_on(ItemId::FORCE_STAFF, late);
    s.advance(0.6.s());
    assert!(s.view(late).pos.x > center.x);

    s.hero(inside)
        .at(arena_east(300))
        .item(ItemId::FORCE_STAFF)
        .face_toward(east(center, 600))
        .use_item_on(ItemId::FORCE_STAFF, inside);
    s.assert_stays(0.6.s(), "inside enemy stays within radius 350", |s| {
        dist_units(s.view(inside).pos, center) <= 360
    });
}

#[test]
fn kinetic_field_lets_a_glimpse_teleport_carry_its_prisoner_out() {
    let mid = Vec2::from_ints(8192, 8192);
    let (mut s, [d, foe]) = dis(400, 1, &[]);
    s.hero(d).at(mid).hold();
    let (out, inside) = (offset(mid, 600, 600), offset(mid, 200, 200));
    let center = field_around_foe(&mut s, d, foe, out, inside);

    s.hero(d).cast_on(Ab::GLIMPSE, foe);
    s.wait_until(2.5.s(), "Glimpse teleports out", |s| {
        dist_units(s.view(foe).pos, out) <= 20
    });
    s.advance(1.s());
    assert!(dist_units(s.view(foe).pos, center) > 360);
}

#[test]
fn kinetic_field_lets_a_blink_out_and_holds_a_blink_in() {
    let mid = Vec2::from_ints(8192, 8192);
    let (mut s, [d, foe]) = dis(400, 1, &[]);
    s.hero(d).at(mid).hold();
    let inside = offset(mid, 100, 100);
    let center = field_around_foe(&mut s, d, foe, inside, inside);
    let out = offset(center, 600, 600);

    s.hero(foe)
        .item(ItemId::BLINK_DAGGER)
        .use_item_on(ItemId::BLINK_DAGGER, out);
    s.advance(150.ms());
    assert!(dist_units(s.view(foe).pos, out) <= 5);
    s.advance(0.7.s());
    assert!(dist_units(s.view(foe).pos, center) > 360);

    s.hero(foe)
        .refresh_hero(true, false)
        .use_item_on(ItemId::BLINK_DAGGER, center);
    s.advance(150.ms());
    assert!(dist_units(s.view(foe).pos, center) <= 50);

    s.hero(foe).move_to(out);
    s.advance(1.s());
    assert!(dist_units(s.view(foe).pos, center) <= 360);
}

#[test]
fn disruptor_glimpse_destroys_a_manta_illusion() {
    let (mut s, [dis, axe]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).learn(Ab::GLIMPSE, 1),
        Seat::dire(HeroId::AXE).east(300).item(ItemId::MANTA).held(),
    ])
    .build();
    s.hero(dis).root_self(10.s()).disarm_self(10.s());
    let illu_h = s.spawn_manta_illusions(axe)[0];
    s.unit(illu_h).root_self(10.s()).disarm_self(10.s());
    let illu_pos = s.unit_view(illu_h).pos;
    let illu_for_dis = s
        .view_of(dis)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.hero == Some(HeroId::AXE))
        .min_by_key(|u| u.pos.distance_squared(illu_pos))
        .unwrap()
        .id;
    s.hero(dis).cast_on(Ab::GLIMPSE, illu_for_dis).until_cast();
    s.advance(1.s());
    assert!(
        !s.view(dis).ability_ready(Ab::GLIMPSE)
            && s.try_unit_view(illu_h).is_none_or(|u| u.hp == 0)
    );
}

#[test]
fn disruptor_thunder_strike_pulse_slows_attack_speed() {
    let (mut s, [d, axe]) = pduel(
        HeroId::DISRUPTOR,
        HeroId::AXE,
        200,
        1,
        &[(Ab::THUNDER_STRIKE, 1)],
    );
    assert_eq!(s.view(axe).attack_speed, 118);
    s.hero(d)
        .cast_on(Ab::THUNDER_STRIKE, axe)
        .until_effect(axe, Ef::THUNDER_STRIKE_SLOW);
    assert_eq!(s.view(axe).attack_speed, 20);
}

#[test]
fn disruptor_shares_the_three_second_repulsion_lockout_between_field_and_fence() {
    let fence = arena_east(550);
    let (mut s, [disr, axe]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .at(arena_offset(200, -240))
            .learn(Ab::KINETIC_FIELD, 1)
            .shard(),
        Seat::dire(HeroId::AXE).east(280),
    ])
    .build();
    s.disarm_all(&[disr, axe], 15.s());
    s.hero(disr).cast_on(Ab::KINETIC_FIELD, ARENA_WEST);
    s.advance(2.s());
    s.hero(disr)
        .cast_vector(Ab::KINETIC_FENCE, fence, east(fence, 300));
    s.advance(0.77.s());

    let m0 = s.checkpoint();
    s.hero(axe).move_to(east(fence, 180));
    s.wait_until(1.s(), "first repulsion hit", |srv| {
        srv.events_for(axe)
            .since(m0)
            .damaged(axe)
            .by(Ab::ELECTROMAGNETIC_REPULSION)
            .count()
            == 1
    });
    let first_t = s.game_time();
    s.expect_no_effect(axe, Ef::DISRUPTOR_REPULSION_TOUCH_LOCKOUT);
    assert!(ab_hits_over(&mut s, axe, axe, Ab::ELECTROMAGNETIC_REPULSION, 2.5.s()).is_empty());
    assert!(s.game_time() - first_t < 3.s());
    assert!(s.view(axe).pos.x > fence.x - rules::units(150) && s.view(axe).pos.x < fence.x);
}

#[test]
fn disruptor_electromagnetic_repulsion_ignores_effect_radius() {
    let (mut s, [d, snip]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).level(6),
        Seat::dire(HeroId::SNIPER)
            .east(700)
            .level(6)
            .item(ItemId::DAGON_5),
    ])
    .build();
    s.hero(d).root_self(10.s()).disarm_self(10.s());
    s.hero(snip).root_self(10.s()).disarm_self(10.s());
    assert!(s.view(d).ability_ready(Ab::ELECTROMAGNETIC_REPULSION));
    let hp0 = s.view(d).hp;
    s.hero(snip).use_item_on(ItemId::DAGON_5, d).until_cast();
    s.advance(350.ms());
    assert!(hp0 - s.view(d).hp >= 400 && s.view(d).ability_ready(Ab::ELECTROMAGNETIC_REPULSION));
}

#[test]
fn disruptor_kinetic_field_lets_flying_units_pass_through() {
    let (mut s, [d, bat]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .east(-450)
            .level(7)
            .learn(Ab::KINETIC_FIELD, 4),
        Seat::dire(HeroId::BATRIDER)
            .at(ARENA_WEST)
            .level(6)
            .learn(Ab::FIREFLY, 1),
    ])
    .build();
    s.hero(d)
        .cast_on(Ab::KINETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.advance(1.35.s());
    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    assert!(s.view(bat).has_status(StatusFlags::FLYING_MOVEMENT));
    s.hero(bat).move_to(arena_east(900));
    s.advance(2.s());
    assert!(dist_units(s.view(bat).pos, ARENA_WEST) <= 350);
}

#[test]
fn disruptor_thunder_strike_fails_to_grant_continuous_target_vision() {
    let (mut s, [d, am]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(ARENA_WEST)
                .learn(Ab::THUNDER_STRIKE, 1),
            SeatSpec::dire(HeroId::ANTIMAGE)
                .at(arena_east(700))
                .level(7)
                .learn(Ab::ANTIMAGE_BLINK, 4),
        ])
        .build();
    s.time_of_day(true);
    s.hero(d)
        .cast_on(Ab::THUNDER_STRIKE, am)
        .until_effect(am, Ef::THUNDER_STRIKE);
    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(1900))
        .until_cast();
    s.advance(600.ms());
    s.expect_effect(am, Ef::THUNDER_STRIKE);
    assert!(dist_units(s.view(d).pos, s.view(am).pos) >= 1500 && s.entity_of(d, am).is_some());
}

#[test]
fn disruptor_shard_kinetic_field_pushes_trapped_enemy_outward_instead_of_inward() {
    let (mut s, [d, sven]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .east(-450)
            .level(7)
            .learn(Ab::KINETIC_FIELD, 4)
            .shard(),
        Seat::dire(HeroId::SVEN).east(200),
    ])
    .build();
    s.hero(sven).root_self(1.2.s());
    s.hero(d)
        .cast_on(Ab::KINETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.advance(1.3.s());
    assert!(
        dist_units(s.view(sven).pos, ARENA_WEST) < 300
            && !s.view(sven).has_status(StatusFlags::ROOTED)
    );

    s.hero(sven).order(Order::MoveDirection {
        toward: arena_east(800),
    });
    s.wait_until(1.5.s(), "touch repulsion", |s| {
        s.view(sven)
            .forced
            .is_some_and(|f| f.ability == Ab::ELECTROMAGNETIC_REPULSION)
    });
    let td = dist_units(s.view(sven).pos, ARENA_WEST);
    s.hero(sven).stop();
    s.advance(500.ms());
    let after = dist_units(s.view(sven).pos, ARENA_WEST);
    assert!(after + 100 < td && after < 250, "touch={td}, after={after}");
}

/// [Track 2 / Run #1 C0094] Disruptor Electromagnetic Repulsion pushes with `phased`, NOT `stunned`.
///
/// - Dota `7.42a`: Electromagnetic Repulsion knockback sets `phased=true, stunned=false`.
/// - `DotaOSS`: uses `push_unit_away` (`PushKind::Carry`), setting `stunned=true` and `phased=false`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/forced.rs:244-248`.
#[test]
fn dotaoss_bug_disruptor_electromagnetic_repulsion_sets_phased_not_stunned() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::item;

    let (mut s, [disr, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_disruptor"))
            .at(ARENA_WEST)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(150)
            .level(18)
            .learn(ab("axe_battle_hunger"), 4)
            .item("item_dagon")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    // Trigger Disruptor's Electromagnetic Repulsion innate (>250 damage from close enemy).
    s.hero(axe).use_item_on(item("item_dagon"), disr);
    s.advance(0.15.s());

    // Dota 7.42a: Axe is pushed without stun (stunned == false).
    // DotaOSS sets stunned == true via PushKind::Carry.
    s.observe(axe).stunned.assert_false();
}

#[test]
fn disruptor_kinetic_fence_accepts_a_vector_cast_order() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;
    use dotaoss_testkit::arena_offset as offset;

    let (mut s, [disruptor, axe]) = arena_all([
        Seat::rad(HeroId::DISRUPTOR).at(ARENA).shard(),
        Seat::dire(HeroId::AXE).at(offset(250, -90)).held(),
    ]);
    let start = east(250);
    s.hero(disruptor)
        .cast_vector(
            AbilityId::KINETIC_FENCE,
            start,
            start + Vec2::from_ints(0, 250),
        )
        .until_cast_within(1.5.s());
    assert!(!s.view(disruptor).ability_ready(AbilityId::KINETIC_FENCE));
    s.advance(1.1.s());
    s.hero(axe).move_to(offset(250, 250));
    s.advance(0.8.s());
    assert!(s.view(axe).pos.y < offset(250, 50).y);
}
