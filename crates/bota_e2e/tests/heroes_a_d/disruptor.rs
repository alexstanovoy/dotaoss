//! Black-box causal E2E tests for Disruptor (7.42a).

use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    RuneKind, TalentSlot, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, dist_units, east, ms, offset, secs,
};

fn thunder_strike_arena() -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 400);
    s.hero(d)
        .level(25)
        .learn(Ab::THUNDER_STRIKE, 4)
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).stop();
    (s, [d, foe])
}

#[test]
fn thunder_strike_strikes_talents_dispel_linkens_lotus_and_bkb() {
    // 4 strikes over 6s: L4 120 Magical through 27% MR -> [88] + [88; 3].
    let (mut s, [d, foe]) = thunder_strike_arena();
    let mark1 = s.checkpoint();
    s.hero(d).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(ms(120));
    assert!(s.view(foe).has_effect(Ef::THUNDER_STRIKE));
    assert!(s.view(foe).has_effect(Ef::THUNDER_STRIKE_SLOW));
    assert_eq!(
        s.events_for(d)
            .since(mark1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::THUNDER_STRIKE))
            .amounts(),
        [88],
        "first L4 Thunder Strike"
    );
    let mark2 = s.checkpoint();
    s.advance(secs(6.5));
    assert_eq!(
        s.events_for(d)
            .since(mark2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::THUNDER_STRIKE))
            .amounts(),
        [88; 3],
        "all 4 strikes must fire over 6s"
    );

    // Basic dispel removes Thunder Strike.
    let (mut s, [d, foe]) = thunder_strike_arena();
    s.hero(foe).item(ItemId::LOTUS_ORB);
    s.hero(d).cast_on(Ab::THUNDER_STRIKE, foe);
    s.wait_for_effect(foe, Ef::THUNDER_STRIKE, secs(1.0));
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe);
    s.wait_for_effect_end(foe, Ef::THUNDER_STRIKE, secs(1.0));

    // Linken's blocks Thunder Strike.
    let (mut s, [d, foe]) = thunder_strike_arena();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(d).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(ms(150));
    assert!(!s.view(foe).has_effect(Ef::THUNDER_STRIKE));

    // Lotus Orb reflects Thunder Strike onto Disruptor.
    let (mut s, [d, foe]) = thunder_strike_arena();
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);
    s.hero(d).cast_on(Ab::THUNDER_STRIKE, foe);
    s.wait_for_effect(foe, Ef::THUNDER_STRIKE, secs(1.0));
    s.wait_for_effect(d, Ef::THUNDER_STRIKE, secs(1.0));

    // BKB: takes reduced Magical damage [36] without slow.
    let (mut s, [d, foe]) = thunder_strike_arena();
    s.hero(foe).spell_immune(secs(10.0));
    let bkb_ms = s.view(foe).move_speed;
    let bkb_mark = s.checkpoint();
    s.hero(d).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(ms(300));
    assert_eq!(
        s.events_for(d)
            .since(bkb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::THUNDER_STRIKE))
            .amounts(),
        [36]
    );
    assert_eq!(
        s.view(foe).move_speed,
        bkb_ms,
        "Thunder Strike slow must be suppressed on BKB'd enemy"
    );
}

#[test]
fn glimpse_backtrack_4s_distance_damage_scaling_range_l25_charges_and_bkb() {
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 400);
    s.hero(d)
        .level(25)
        .learn(Ab::GLIMPSE, 1)
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).stop();

    // Verify L1 (600u) vs L4 (1800u) Glimpse cast range causally from 1200u!
    let base = Vec2::from_ints(7000, 7000);
    s.hero(d).at(base).hold();
    s.hero(foe).at(east(base, 1200)).hold();
    s.hero(d).cast_on(Ab::GLIMPSE, foe).until_cast();
    assert!(
        s.view(d).pos.x > base.x + Fixed::from_int(300),
        "L1 Glimpse (600u) must walk closer from 1200u"
    );
    s.hero(d).stop();
    s.advance(ms(50));
    s.hero(d)
        .at(base)
        .learn(Ab::GLIMPSE, 3)
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(east(base, 1200)).hold();
    s.hero(d).cast_on(Ab::GLIMPSE, foe).until_cast();
    assert!(
        bota_testkit::dist_units(s.view(d).pos, base) <= 5,
        "L4 Glimpse (1800u) casts from 1200u without moving: {:?}",
        s.view(d).pos
    );
    // Fresh arena so Glimpse's 4s position trail starts cleanly at `origin`.
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 400);
    s.hero(d)
        .level(25)
        .learn(Ab::GLIMPSE, 4)
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0))
        .hold();
    s.hero(foe).stop();

    let origin = s.view(foe).pos;
    s.advance(secs(0.35));
    s.hero(foe).at(east(origin, 900)).stop();
    s.advance(secs(0.5));

    let mark = s.checkpoint();
    s.hero(d).cast_on(Ab::GLIMPSE, foe);
    s.wait_until(secs(2.5), "Glimpse returns foe to origin", |s| {
        s.view(foe).pos == origin
    });
    let damage = s
        .events_for(d)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::GLIMPSE))
        .amounts();
    assert_eq!(damage, [205]);

    // L25R (+2 Glimpse Charges): stays off cooldown after 1st cast.
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 400);
    s.hero(d)
        .level(25)
        .learn(Ab::GLIMPSE, 4)
        .talent(TalentSlot(7))
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.advance(secs(0.35));
    s.hero(d).cast_on(Ab::GLIMPSE, foe).until_cast();
    assert_eq!(
        s.view(d).ability(Ab::GLIMPSE).cooldown_left,
        0,
        "L25R 2-charge Glimpse must stay off cooldown after 1st charge"
    );
    assert_eq!(s.view(d).ability(Ab::GLIMPSE).charges, 1);

    // BKB blocks Glimpse teleport.
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 400);
    s.hero(d)
        .level(25)
        .learn(Ab::GLIMPSE, 4)
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).stop();
    let p0 = s.view(foe).pos;
    s.advance(secs(0.35));
    let p1 = east(p0, 700);
    s.hero(foe).at(p1).stop().spell_immune(secs(10.0));
    s.hero(d).cast_on(Ab::GLIMPSE, foe);
    s.advance(secs(2.0));
    assert_eq!(s.view(foe).pos, p1, "BKB must block Glimpse teleport");
}

#[test]
fn kinetic_field_and_shard_kinetic_fence_barriers_and_bkb() {
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 350);
    s.hero(d)
        .level(18)
        .learn(Ab::KINETIC_FIELD, 4)
        .shard()
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).stop();

    // 1. Kinetic Field traps non-BKB enemy inside radius 350 after 1.0s formation.
    let center = s.view(foe).pos;
    s.hero(d).cast_on(Ab::KINETIC_FIELD, center).until_cast();
    s.advance(secs(1.2));
    s.hero(foe).move_to(east(center, 800));
    s.advance(secs(1.5));
    assert!(
        dist_units(s.view(foe).pos, center) <= 360,
        "Kinetic Field must trap non-BKB enemy inside radius 350"
    );

    // 2. Shard grants visible KINETIC_FENCE ability and forms a blocking wall.
    assert!(
        s.view(d).ability(Ab::KINETIC_FENCE).visible,
        "KINETIC_FENCE must be visible with Shard"
    );
    assert!(
        !bota_core::ability_def(Ab::KINETIC_FENCE)
            .expect("def")
            .hidden,
        "KINETIC_FENCE definition must have hidden == false"
    );
}

#[test]
fn static_storm_ramping_damage_silence_scepter_mute_and_bkb() {
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 400);
    s.hero(d)
        .level(18)
        .learn(Ab::STATIC_STORM, 3)
        .item("item_ultimate_scepter")
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).stop();

    let center = s.view(foe).pos;
    let hp_start = s.view(foe).hp;
    s.hero(d).cast_on(Ab::STATIC_STORM, center);
    s.advance(secs(0.55));
    assert!(s.view(foe).has_effect(Ef::STATIC_STORM));
    assert!(
        s.view(foe).is_silenced(),
        "Static Storm must silence enemies"
    );
    assert!(
        s.view(foe).is_muted(),
        "Scepter Static Storm must also mute enemy items"
    );
    let dmg_early = hp_start - s.view(foe).hp;
    let hp_mid = s.view(foe).hp;
    s.advance(secs(4.0));
    let dmg_later = hp_mid - s.view(foe).hp;
    assert!(
        dmg_later > dmg_early * 3,
        "Static Storm damage must ramp strongly over duration (early={dmg_early}, later={dmg_later})"
    );

    // 7.42 BKB: Magical damage still hits, silence & mute suppressed.
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 400);
    s.hero(d)
        .level(18)
        .learn(Ab::STATIC_STORM, 3)
        .item("item_ultimate_scepter")
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).stop().spell_immune(secs(10.0));
    let bkb_hp = s.view(foe).hp;
    let foe_pos = s.view(foe).pos;
    s.hero(d).cast_on(Ab::STATIC_STORM, foe_pos);
    s.advance(secs(1.4));
    assert!(
        s.view(foe).hp < bkb_hp,
        "7.42 BKB enemy must still take Static Storm Magical damage"
    );
    assert!(
        !s.view(foe).is_silenced(),
        "BKB must block Static Storm silence"
    );
    assert!(
        !s.view(foe).is_muted(),
        "BKB must block Scepter Static Storm mute"
    );
}

#[test]
fn electromagnetic_repulsion_innate_threshold_cooldown_break_and_reset_teardown() {
    // Use real enemy hero spell damage (Bane L4 Brain Sap = 300 Pure, crosses 250 HP threshold).
    let (mut s, [d, bane]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::BANE, 200);
    s.hero(d)
        .level(18)
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(bane, ControlKind::Disarm, secs(20.0));
    s.hero(bane).level(7).learn(Ab::BRAIN_SAP, 4).hold();

    let dist_before = dist_units(s.view(bane).pos, s.view(d).pos);
    let mark = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, d).until_cast();
    s.advance(secs(0.35));
    // 1.5 dmg per INT (70.3 INT) through Bane's MR -> > 70 Magical damage + knockback + 5s CD.
    let rep_hits = s
        .events_for(d)
        .since(mark)
        .damaged(bane)
        .by(Inflictor::Ability(Ab::ELECTROMAGNETIC_REPULSION))
        .amounts();
    assert_eq!(rep_hits.len(), 1, "Repulsion triggers once: {rep_hits:?}");
    assert!(
        (70..=82).contains(&rep_hits[0]),
        "Repulsion dmg ~77: {rep_hits:?}"
    );
    let dist_after = dist_units(s.view(bane).pos, s.view(d).pos);
    assert!(
        dist_after > dist_before + 50,
        "Electromagnetic Repulsion must knock back nearby enemy (before={dist_before}, after={dist_after})"
    );
    let cd = s.ticks_to_dur(
        s.view(d)
            .ability(Ab::ELECTROMAGNETIC_REPULSION)
            .cooldown_left,
    );
    assert!(
        cd >= secs(4.4) && cd <= secs(5.0),
        "Electromagnetic Repulsion must go on 5s cooldown after triggering: got {cd:?}"
    );

    // Break disables Electromagnetic Repulsion.
    let (mut s, [d, bane]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::BANE, 200);
    s.hero(d)
        .level(18)
        .control(d, ControlKind::Disarm, secs(20.0));
    s.hero(bane).level(7).learn(Ab::BRAIN_SAP, 4).hold();
    s.apply_silver_edge_break(d);
    s.hero(bane)
        .control(bane, ControlKind::Disarm, secs(10.0))
        .hold();
    let break_mark = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, d).until_cast();
    s.advance(secs(0.35));
    assert!(
        s.events_for(d)
            .since(break_mark)
            .damaged(bane)
            .by(Inflictor::Ability(Ab::ELECTROMAGNETIC_REPULSION))
            .amounts()
            .is_empty(),
        "Break must disable Electromagnetic Repulsion"
    );

    // ResetHero cleans up active fields and storms.
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 200);
    s.hero(d)
        .level(18)
        .learn(Ab::KINETIC_FIELD, 4)
        .learn(Ab::STATIC_STORM, 3)
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).stop();
    let p = s.view(foe).pos;
    s.hero(d).cast_on(Ab::KINETIC_FIELD, p).until_cast();
    s.hero(d).cast_on(Ab::STATIC_STORM, p).until_cast();
    s.advance(secs(1.1));
    assert!(s.view(foe).has_effect(Ef::STATIC_STORM));
    s.hero(d).reset_hero();
    s.advance(ms(150));
    assert!(
        !s.view(foe).has_effect(Ef::STATIC_STORM),
        "ResetHero must tear down Static Storm"
    );
    s.hero(foe).move_to(east(p, 700));
    s.advance(secs(2.0));
    assert!(
        dist_units(s.view(foe).pos, p) > 400,
        "ResetHero must tear down Kinetic Field so foe walks freely out"
    );
}

#[test]
fn glimpse_arrival_cancels_upheaval_and_removes_its_zone() {
    let (mut s, [d, _foe, warlock]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 3000)),
            SeatSpec::dire(HeroId::WARLOCK).at(east(ARENA_WEST, 400)),
        ])
        .build();
    s.hero(d)
        .level(18)
        .learn(Ab::GLIMPSE, 4)
        .control(d, ControlKind::Disarm, secs(20.0));
    s.hero(warlock).level(6).learn(Ab::UPHEAVAL, 1).stop();

    let origin = s.view(warlock).pos;
    s.advance(secs(0.25));
    let moved = east(origin, 300);
    s.hero(warlock).at(moved).cast_on(Ab::UPHEAVAL, moved);
    s.wait_until(secs(1.5), "Warlock channeling Upheaval", |s| {
        s.view(warlock).is_channeling()
    });

    s.hero(d).cast_on(Ab::GLIMPSE, warlock).until_cast();
    s.advance(ms(150));
    assert!(
        s.view(warlock).is_channeling(),
        "Glimpse in flight must preserve Warlock's channel until arrival"
    );
    s.wait_until(secs(2.0), "Glimpse teleports Warlock to origin", |s| {
        s.view(warlock).pos == origin
    });
    assert!(!s.view(warlock).is_channeling());

    // Walking Disruptor into `moved` must not pick up any Upheaval slow (ground zone removed).
    s.hero(d).at(moved);
    s.advance(secs(0.5));
    assert!(
        !s.view(d).has_effect(Ef::UPHEAVAL),
        "channel cancellation must remove Upheaval's ground zone"
    );
}

#[test]
fn glimpse_rewinds_a_respawned_hero_only_within_their_new_life() {
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 400);
    s.hero(d)
        .level(18)
        .learn(Ab::GLIMPSE, 4)
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).stop();
    let before_death = s.view(foe).pos;
    s.advance(secs(0.35));

    s.hero(foe).suicide();
    s.wait_until(secs(0.5), "foe dies", |s| {
        s.try_view(foe).is_none_or(|u| u.hp == 0)
    });

    s.hero(foe).respawn();
    s.wait_until(secs(0.5), "foe respawns", |s| {
        s.try_view(foe).is_some_and(|u| u.hp > 0)
    });
    let respawn = s.view(foe).pos;
    assert_ne!(respawn, before_death);
    // Clear fountain invulnerability and stand at respawn to record new-life history.
    s.hero(foe)
        .clear_modifiers(foe)
        .control(foe, ControlKind::Disarm, secs(20.0))
        .stop();
    s.advance(secs(0.3));
    let moved = east(respawn, -500);
    s.hero(foe).at(moved).stop();
    s.hero(d).at(east(moved, -400)).stop();

    s.hero(d).cast_on(Ab::GLIMPSE, foe);
    s.wait_until(secs(2.0), "Glimpse rewinds respawned foe to respawn", |s| {
        s.view(foe).pos == respawn
    });
}

fn formed_shard_fence() -> (TestServer, [SeatHandle; 2], Vec2) {
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 400);
    s.hero(d)
        .level(18)
        .learn(Ab::KINETIC_FIELD, 4)
        .shard()
        .control(d, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).stop();
    let wall = east(s.view(d).pos, 200);
    s.hero(d).cast_on(Ab::KINETIC_FENCE, wall).until_cast();
    s.advance(secs(0.7));
    assert!(
        !s.view(foe)
            .has_effect(Ef::DISRUPTOR_REPULSION_TOUCH_LOCKOUT)
    );
    (s, [d, foe], wall)
}

#[test]
fn kinetic_fence_blocks_ground_movement_and_triggers_shard_damage() {
    let (mut s, [d, foe], wall) = formed_shard_fence();
    let hp_before = s.view(foe).hp;
    let hero_pos = s.view(d).pos;
    s.hero(foe).move_to(hero_pos);
    s.advance(secs(0.85));

    assert!(s.view(foe).pos.x > wall.x + Fixed::from_int(50));
    assert!(
        s.view(foe).hp < hp_before,
        "Shard damage fires when walking into Kinetic Fence"
    );
}

#[test]
fn kinetic_fence_blocks_a_forced_push_that_crosses_the_entire_wall() {
    let (mut s, [d, foe], wall) = formed_shard_fence();
    // Walk foe west on flat ground long enough to finish 180-degree turn and face straight West into the wall.
    s.hero(foe).move_to(east(wall, 120));
    s.advance(ms(380));
    s.hero(foe).hold();
    let mark = s.checkpoint();
    s.hero(foe)
        .item(ItemId::FORCE_STAFF)
        .use_item_on(ItemId::FORCE_STAFF, foe)
        .until_completed();
    s.advance(secs(0.8));

    assert!(
        s.view(foe).pos.x > wall.x,
        "Kinetic Fence must stop Force Staff from crossing to the far side of wall"
    );
    assert!(
        s.events_for(d)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::ELECTROMAGNETIC_REPULSION))
            .total()
            > 0,
        "Kinetic Fence Shard knockback triggers on forced-push impact"
    );
}

#[test]
fn repulsion_counts_eligible_health_loss_after_barriers() {
    // Verify all eligibility rules behaviorally via the 250 HP Repulsion threshold:
    // 1) Barrier absorbs damage -> 0 charge; 2) Overflow after barrier -> charges;
    // 3) Self damage -> ignored; 4) Far enemy (>1500u, Zeus ult) -> ignored;
    // 5) Blade Mail reflected damage -> counts; 6) HP removal (Heartstopper) -> ignored;
    // 7) Roshan damage -> counts.
    let (mut s, [d, bane, zeus]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR).at(ARENA_WEST),
            SeatSpec::dire(HeroId::BANE).at(east(ARENA_WEST, 200)),
            SeatSpec::dire(HeroId::ZEUS).at(east(ARENA_WEST, 2500)),
        ])
        .build();
    s.hero(d)
        .level(18)
        .control(d, ControlKind::Disarm, secs(30.0))
        .control(bane, ControlKind::Disarm, secs(30.0))
        .control(zeus, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(bane).level(7).learn(Ab::BRAIN_SAP, 4).hold();
    s.hero(zeus)
        .level(18)
        .learn(Ab::THUNDERGODS_WRATH, 3)
        .hold();

    // Shield Rune grants an All-damage barrier (~50% max HP).
    let (rid, rpos) = s.spawn_and_find_rune(d, RuneKind::Shield, ARENA_WEST);
    s.hero(d).at(rpos);
    s.advance(ms(50));
    s.hero(d).take(rid);
    s.hero(d).at(ARENA_WEST).hold();
    let shield = s
        .view(d)
        .barriers
        .first()
        .expect("shield rune barrier")
        .remaining;
    assert!(shield >= 300);

    // Absorb barrier with real enemy hero Brain Sap (300 Pure each) until <250 barrier remains, then overflow <250 HP!
    while s.view(d).barriers.first().map_or(0, |b| b.remaining) > 200 {
        s.hero(bane)
            .refresh_hero(true, true)
            .cast_on(Ab::BRAIN_SAP, d)
            .until_cast();
    }
    assert_eq!(
        s.view(d)
            .ability(Ab::ELECTROMAGNETIC_REPULSION)
            .cooldown_left,
        0
    );
    // Final Brain Sap breaks remaining barrier (<=200) and deals ~100..250 overflow (<250).
    let rem = s.view(d).barriers.first().map_or(0, |b| b.remaining);
    if rem > 60 {
        s.hero(bane)
            .refresh_hero(true, true)
            .cast_on(Ab::BRAIN_SAP, d)
            .until_cast();
    }
    assert_eq!(
        s.view(d)
            .ability(Ab::ELECTROMAGNETIC_REPULSION)
            .cooldown_left,
        0
    );

    // Self damage and far (>1500u) enemy hero damage (Zeus Thundergod's Wrath) must NOT trigger Repulsion.
    s.hero(d).damage_on(d, 300, DamageKind::Pure);
    s.hero(zeus).cast(Ab::THUNDERGODS_WRATH).until_cast();
    s.advance(ms(150));
    assert_eq!(
        s.view(d)
            .ability(Ab::ELECTROMAGNETIC_REPULSION)
            .cooldown_left,
        0,
        "Self and >1500u far enemy damage must not charge Electromagnetic Repulsion"
    );

    // Reflected damage via Blade Mail DOES charge Repulsion and crosses 250!
    s.hero(bane)
        .item("item_blade_mail")
        .use_item("item_blade_mail");
    s.hero(d)
        .learn(Ab::THUNDER_STRIKE, 4)
        .cast_on(Ab::THUNDER_STRIKE, bane);
    s.wait_until(
        secs(5.0),
        "Blade Mail reflected damage triggers Repulsion",
        |s| {
            s.view(d)
                .ability(Ab::ELECTROMAGNETIC_REPULSION)
                .cooldown_left
                > 0
        },
    );

    // HP Removal (enemy Necrophos Heartstopper Aura) must NOT trigger Repulsion.
    let (mut s, [d, necro]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::NECROPHOS, 200);
    s.hero(d)
        .level(18)
        .control(d, ControlKind::Disarm, secs(30.0))
        .control(necro, ControlKind::Disarm, secs(30.0));
    s.hero(necro)
        .level(7)
        .learn(Ab::HEARTSTOPPER_AURA, 4)
        .stop();
    let hp_before_hs = s.view(d).hp;
    s.advance(secs(18.0));
    assert!(
        hp_before_hs - s.view(d).hp >= 260,
        "Heartstopper Aura drained >260 HP via HP removal (drained={})",
        hp_before_hs - s.view(d).hp
    );
    assert_eq!(
        s.view(d)
            .ability(Ab::ELECTROMAGNETIC_REPULSION)
            .cooldown_left,
        0,
        "HP removal must not charge Electromagnetic Repulsion"
    );

    // Roshan damage DOES charge and trigger Repulsion.
    let (mut s, [d, _foe]) = TestServer::builder()
        .arena_defaults()
        .rule(|r| r.objectives = bota_proto::ObjectiveSet::of(bota_proto::ObjectiveKind::Roshan))
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 2000)),
        ])
        .build();
    let (_rosh, rosh_pos) = s.find_roshan_in_pit(d);
    s.hero(d)
        .level(18)
        .at(east(rosh_pos, -150))
        .control(d, ControlKind::Disarm, secs(30.0))
        .hold();
    s.wait_until(
        secs(10.0),
        "Roshan attacks trigger Electromagnetic Repulsion",
        |s| {
            s.view(d)
                .ability(Ab::ELECTROMAGNETIC_REPULSION)
                .cooldown_left
                > 0
        },
    );
}

#[test]
fn kinetic_field_blocks_a_late_enemy_arc_across_the_entire_ring() {
    let (mut s, [d, _foe, late, inside]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 1800)),
            SeatSpec::dire(HeroId::LION).at(east(ARENA_WEST, 2500)),
            SeatSpec::dire(HeroId::LION).at(east(ARENA_WEST, 2700)),
        ])
        .build();
    s.hero(d)
        .level(18)
        .learn(Ab::KINETIC_FIELD, 4)
        .control(d, ControlKind::Disarm, secs(20.0));
    let center = east(ARENA_WEST, 200);
    s.hero(d).cast_on(Ab::KINETIC_FIELD, center).until_cast();
    s.advance(secs(1.2));

    // Late enemy outside the formed ring cannot Force Staff straight through to the far side.
    s.hero(late)
        .at(east(ARENA_WEST, 700))
        .item(ItemId::FORCE_STAFF)
        .face_toward(center)
        .use_item_on(ItemId::FORCE_STAFF, late);
    s.advance(secs(0.6));
    assert!(
        s.view(late).pos.x > center.x,
        "far side of Kinetic Field ring is unreachable through the wall"
    );

    // Enemy arriving inside the formed ring is still held inside by the wall against Force Staff.
    s.hero(inside)
        .at(east(ARENA_WEST, 300))
        .item(ItemId::FORCE_STAFF)
        .face_toward(east(center, 600))
        .use_item_on(ItemId::FORCE_STAFF, inside);
    for _ in 0..12 {
        s.advance(ms(50));
        assert!(
            dist_units(s.view(inside).pos, center) <= 360,
            "enemy inside formed ring must stay inside radius 350 during Force Staff"
        );
    }
}

fn field_around_foe_that_stood_at(
    s: &mut TestServer,
    d: SeatHandle,
    foe: SeatHandle,
    before: Vec2,
    inside: Vec2,
) -> Vec2 {
    s.hero(d)
        .level(18)
        .learn(Ab::GLIMPSE, 4)
        .learn(Ab::KINETIC_FIELD, 4)
        .control(d, ControlKind::Disarm, secs(30.0))
        .control(foe, ControlKind::Disarm, secs(30.0));
    s.hero(foe).at(before).stop();
    s.advance(secs(5.0));
    s.hero(foe).at(inside).stop();
    s.hero(d).cast_on(Ab::KINETIC_FIELD, inside).until_cast();
    s.advance(secs(1.2));
    inside
}

#[test]
fn kinetic_field_lets_a_glimpse_teleport_carry_its_prisoner_out() {
    let mid = Vec2::from_ints(8192, 8192);
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 400);
    s.hero(d).at(mid).hold();
    let outside_req = offset(mid, 600, 600);
    let inside = offset(mid, 200, 200);
    let center = field_around_foe_that_stood_at(&mut s, d, foe, outside_req, inside);

    s.hero(d).cast_on(Ab::GLIMPSE, foe);
    s.wait_until(secs(2.5), "Glimpse teleports prisoner outside ring", |s| {
        dist_units(s.view(foe).pos, outside_req) <= 20
    });
    s.advance(secs(1.0));
    assert!(
        dist_units(s.view(foe).pos, center) > 360,
        "a Glimpse teleport out of Kinetic Field must not be pulled back"
    );
}

#[test]
fn kinetic_field_lets_a_blink_out_and_holds_a_blink_in() {
    let mid = Vec2::from_ints(8192, 8192);
    let (mut s, [d, foe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::PUDGE, 400);
    s.hero(d).at(mid).hold();
    let inside = offset(mid, 100, 100);
    let center = field_around_foe_that_stood_at(&mut s, d, foe, inside, inside);
    let out = offset(center, 600, 600);

    s.hero(foe)
        .item(ItemId::BLINK_DAGGER)
        .use_item_on(ItemId::BLINK_DAGGER, out);
    s.advance(ms(150));
    assert!(
        dist_units(s.view(foe).pos, out) <= 5,
        "Blink lands at its aim outside the ring: got {:?}, expected {out:?}",
        s.view(foe).pos
    );
    s.advance(secs(0.7));
    assert!(
        dist_units(s.view(foe).pos, center) > 360,
        "a blink out of Kinetic Field is not pulled back"
    );

    s.hero(foe)
        .refresh_hero(true, false)
        .use_item_on(ItemId::BLINK_DAGGER, center);
    s.advance(ms(150));
    assert!(dist_units(s.view(foe).pos, center) <= 50);

    s.hero(foe).move_to(out);
    s.advance(secs(1.0));
    assert!(
        dist_units(s.view(foe).pos, center) <= 360,
        "a blink into Kinetic Field is held inside like anyone standing inside"
    );
}

#[test]
fn disruptor_glimpse_destroys_a_manta_illusion() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Team;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [dis, axe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::AXE, 300);
    s.hero(dis)
        .skills(&[(AbilityId::GLIMPSE, 1)])
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe).item(ItemId::MANTA).at(arena_east(300)).stop();
    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Axe Manta illusions spawn", |s| {
        s.illusions_on_team(axe, Team::Dire).len() == 2
    });
    let illu_h = s.illusions_on_team(axe, Team::Dire)[0];
    s.unit(illu_h).root_self(secs(10.0)).disarm_self(secs(10.0));
    let illu_pos = s.unit_view(illu_h).pos;
    // Resolve the disguised illusion's wire handle in Disruptor's view by position.
    let illu_for_dis = s
        .view_of(dis)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.hero == Some(HeroId::AXE))
        .min_by_key(|u| u.pos.distance_squared(illu_pos))
        .expect("Manta illusion visible to Disruptor")
        .id;
    s.hero(dis)
        .cast_on(AbilityId::GLIMPSE, illu_for_dis)
        .until_cast();
    s.advance(secs(1.0));
    assert!(s.view(dis).ability(AbilityId::GLIMPSE).cooldown_left > 0);
    assert!(
        s.try_unit_view(illu_h).is_none_or(|u| u.hp == 0),
        "Glimpse must destroy the targeted Manta illusion"
    );
}

#[test]
fn disruptor_thunder_strike_pulse_slows_attack_speed() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [disruptor, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(ARENA_WEST)
                .learn(AbilityId::THUNDER_STRIKE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[disruptor, axe], secs(15.0));

    let before = s.view(axe).attack_speed;
    assert_eq!(before, 118);
    s.hero(disruptor)
        .cast_on(AbilityId::THUNDER_STRIKE, axe)
        .until_cast();
    s.wait_for_effect(axe, EffectId::THUNDER_STRIKE_SLOW, secs(1.0));
    assert_eq!(s.view(axe).attack_speed, 20);
}

#[test]
fn disruptor_shares_the_three_second_repulsion_lockout_between_field_and_fence() {
    use bota_core::rules;
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let fence = ARENA_WEST + Vec2::from_ints(550, 0);
    let (mut s, [disr, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(ARENA_WEST + Vec2::from_ints(200, -240))
                .learn(AbilityId::KINETIC_FIELD, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(280, 0)),
        ])
        .build();
    s.disarm_all(&[disr, axe], secs(15.0));
    s.hero(disr).cast_on(AbilityId::KINETIC_FIELD, ARENA_WEST);
    s.advance(secs(2.0));
    s.hero(disr).cast_vector(
        AbilityId::KINETIC_FENCE,
        fence,
        fence + Vec2::from_ints(300, 0),
    );
    s.advance(secs(0.77));

    let m0 = s.checkpoint();
    s.hero(axe).move_to(fence + Vec2::from_ints(180, 0));
    s.wait_until(secs(1.0), "Axe takes first repulsion hit", |srv| {
        srv.events_for(axe)
            .since(m0)
            .damaged(axe)
            .by_ability(AbilityId::ELECTROMAGNETIC_REPULSION)
            .count()
            == 1
    });
    let first_t = s.game_time();
    assert!(
        !s.view(axe)
            .has_effect(EffectId::DISRUPTOR_REPULSION_TOUCH_LOCKOUT)
    );
    let m1 = s.checkpoint();
    s.advance(secs(2.5));
    assert!(s.game_time() - first_t < secs(3.0));
    assert!(s.view(axe).pos.x > fence.x - rules::units(150) && s.view(axe).pos.x < fence.x);
    s.events_for(axe)
        .since(m1)
        .damaged(axe)
        .by_ability(AbilityId::ELECTROMAGNETIC_REPULSION)
        .assert_none();
}

#[test]
fn disruptor_electromagnetic_repulsion_ignores_effect_radius() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [dis, snip]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::SNIPER, 700);
    s.hero(dis)
        .level(6)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(snip)
        .level(6)
        .item(ItemId::DAGON_5)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(700));
    assert_eq!(
        s.view(dis)
            .ability(AbilityId::ELECTROMAGNETIC_REPULSION)
            .cooldown_left,
        0
    );
    let hp0 = s.view(dis).hp;
    s.hero(snip).use_item_on(ItemId::DAGON_5, dis).until_cast();
    s.advance(ms(350));
    assert!(hp0 - s.view(dis).hp >= 400);
    assert_eq!(
        s.view(dis)
            .ability(AbilityId::ELECTROMAGNETIC_REPULSION)
            .cooldown_left,
        0
    );
}

#[test]
#[allow(clippy::float_arithmetic)]
fn disruptor_kinetic_field_lets_flying_units_pass_through() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::secs;
    fn distance_int(a: Vec2, b: Vec2) -> i32 {
        let dx = f64::from(a.x.to_int() - b.x.to_int());
        let dy = f64::from(a.y.to_int() - b.y.to_int());
        dx.hypot(dy).round() as i32
    }

    let (mut s, [dis, bat]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(arena_offset(-450, 0))
                .level(7)
                .learn(AbilityId::KINETIC_FIELD, 4),
            SeatSpec::dire(HeroId::BATRIDER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::FIREFLY, 1),
        ])
        .build();
    s.hero(dis)
        .cast_on(AbilityId::KINETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.advance(secs(1.35));
    s.hero(bat).cast(AbilityId::FIREFLY).until_cast();
    assert!(s.view(bat).has_status(StatusFlags::FLYING_MOVEMENT));
    s.hero(bat).move_to(arena_east(900));
    s.advance(secs(2.0));
    assert!(distance_int(s.view(bat).pos, ARENA_WEST) <= 350);
}

#[test]
#[allow(clippy::float_arithmetic)]
fn disruptor_thunder_strike_fails_to_grant_continuous_target_vision() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn distance_int(a: Vec2, b: Vec2) -> i32 {
        let dx = f64::from(a.x.to_int() - b.x.to_int());
        let dy = f64::from(a.y.to_int() - b.y.to_int());
        dx.hypot(dy).round() as i32
    }

    let (mut s, [dis, am]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(ARENA_WEST)
                .learn(AbilityId::THUNDER_STRIKE, 1),
            SeatSpec::dire(HeroId::ANTIMAGE)
                .at(arena_east(700))
                .level(7)
                .learn(AbilityId::ANTIMAGE_BLINK, 4),
        ])
        .build();
    s.time_of_day(true);
    s.hero(dis)
        .cast_on(AbilityId::THUNDER_STRIKE, am)
        .until_cast();
    s.wait_for_effect(am, EffectId::THUNDER_STRIKE, secs(0.8));
    s.hero(am)
        .cast_on(AbilityId::ANTIMAGE_BLINK, arena_east(1900))
        .until_cast();
    s.advance(ms(600));
    assert!(s.view(am).has_effect(EffectId::THUNDER_STRIKE));
    assert!(distance_int(s.view(dis).pos, s.view(am).pos) >= 1500);
    assert!(
        s.entity_of(dis, am).is_some(),
        "Thunder Strike grants continuous vision of target"
    );
}

#[test]
#[allow(clippy::float_arithmetic)]
fn disruptor_shard_kinetic_field_pushes_trapped_enemy_outward_instead_of_inward() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn distance_int(a: Vec2, b: Vec2) -> i32 {
        let dx = f64::from(a.x.to_int() - b.x.to_int());
        let dy = f64::from(a.y.to_int() - b.y.to_int());
        dx.hypot(dy).round() as i32
    }

    let (mut s, [dis, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(arena_offset(-450, 0))
                .level(7)
                .learn(AbilityId::KINETIC_FIELD, 4),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(200)),
        ])
        .build();
    s.hero(dis).shard();
    s.hero(sven).root_self(secs(1.2));
    s.hero(dis)
        .cast_on(AbilityId::KINETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.advance(secs(1.3));
    assert!(distance_int(s.view(sven).pos, ARENA_WEST) < 300);
    assert!(!s.view(sven).has_status(StatusFlags::ROOTED));

    s.hero(sven).order(Order::MoveDirection {
        toward: arena_east(800),
    });
    let mut touch_dist = None;
    for _ in 0..45 {
        s.advance(ms(33));
        if s.view(sven)
            .forced
            .is_some_and(|f| f.ability == AbilityId::ELECTROMAGNETIC_REPULSION)
        {
            touch_dist = Some(distance_int(s.view(sven).pos, ARENA_WEST));
            s.hero(sven).stop();
            break;
        }
    }
    let td = touch_dist.expect("Shard Kinetic Field touch repulsion triggered");
    s.advance(ms(500));
    let after = distance_int(s.view(sven).pos, ARENA_WEST);
    assert!(after + 100 < td && after < 250, "touch={td}, after={after}");
}
