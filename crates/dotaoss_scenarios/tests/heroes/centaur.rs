//! End-to-end causal tests for Centaur Warrunner.

use dotaoss_core::Damage;
use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, RuneKind,
    StatusFlags, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, dist_units, east, offset,
};

use dotaoss_scenarios::helpers::{
    ab_dmg, ab_hits, cast_on_hits, duel, fx, pickup_rune, pvs_pudge, wait_ab_hits,
};

fn cw(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    pvs_pudge(HeroId::CENTAUR, dx, lvl, skills)
}

#[test]
fn centaur_horsepower_innate_str_ms_cap_and_break() {
    let (mut s, [c, nyx]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR).passive(),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(400)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .held(),
    ])
    .build();
    // Horsepower converts 40% of 28 strength using a Q16.16 multiplier.
    assert_eq!(
        s.view(c).move_speed,
        fx(295) + fx(28) * Fixed::from_ratio(40, 100)
    );

    // Pure Break (Nyx Vendetta) disables Horsepower bonus MS (295).
    s.hero(nyx)
        .at(arena_east(110))
        .cast(Ab::VENDETTA)
        .until_cast()
        .attack(c);
    s.wait_status(c, StatusFlags::BROKEN);
    s.hero(nyx).at(arena_east(1200)).hold();
    assert_eq!(s.view(c).move_speed.to_int(), 295);
    s.wait_status_end(c, StatusFlags::BROKEN);

    // High STR + Haste respects standard 550 MS cap on dry ground.
    s.hero(c).level(25).items(&[
        ItemId::HEART,
        ItemId::HEART,
        ItemId::TRAVEL_BOOTS_2,
        ItemId::YASHA,
    ]);
    pickup_rune(&mut s, c, RuneKind::Haste, ARENA_WEST);
    s.wait_effect(c, Ef::RUNE_HASTE);
    s.hero(c).at(Vec2::from_ints(7000, 7000)).hold();
    s.advance(100.ms());
    assert_eq!(s.view(c).move_speed.to_int(), 550);
}

#[test]
fn centaur_hoof_stomp_movable_windup_bkb_and_cancel() {
    let (mut s, [c, foe]) = cw(450, 25, &[(Ab::HOOF_STOMP, 4)]);
    s.hero(c).talent(TalentSlot(6));
    let (p0, fpos, m1) = (s.view(c).pos, s.view(foe).pos, s.checkpoint());
    s.hero(c)
        .cast(Ab::HOOF_STOMP)
        .until_effect(c, Ef::HOOF_STOMP_WINDUP);
    s.hero(c).move_to(fpos);
    assert_eq!(
        wait_ab_hits(&mut s, c, m1, foe, Ab::HOOF_STOMP, 1.s()),
        [205]
    );
    assert!(s.view(c).pos.x > p0.x + fx(80) && s.view(foe).is_stunned());

    // BKB: Magical damage (82) hits BKB'd enemy; stun stays dormant and activates when BKB ends.
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(c).refresh_hero(true, true).hold();
    s.hero(foe).set_pools(100, 100);
    s.activate_bkb(foe);
    s.hero(foe).control(foe, ControlKind::Disarm, 30.s()).hold();
    s.advance(7.8.s());
    let m2 = s.checkpoint();
    s.hero(c).cast(Ab::HOOF_STOMP);
    assert_eq!(
        wait_ab_hits(&mut s, c, m2, foe, Ab::HOOF_STOMP, 1.s()),
        [82]
    );
    assert!(!s.view(foe).is_stunned());
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    assert!(s.view(foe).is_stunned());

    // Stun and Stop during wind-up both cancel detonation.
    let m3 = s.checkpoint();
    s.hero(c)
        .refresh_hero(true, true)
        .cast(Ab::HOOF_STOMP)
        .until_effect(c, Ef::HOOF_STOMP_WINDUP);
    s.hero(foe).stun(c, 1.s());
    s.advance(0.8.s());
    assert_eq!(ab_dmg(&s, c, m3, foe, Ab::HOOF_STOMP), 0);

    s.wait_status_end(c, StatusFlags::STUNNED);
    s.wait_status_end(foe, StatusFlags::STUNNED);
    let m4 = s.checkpoint();
    s.hero(c)
        .refresh_hero(true, true)
        .cast(Ab::HOOF_STOMP)
        .until_effect(c, Ef::HOOF_STOMP_WINDUP)
        .stop();
    s.advance(0.85.s());
    assert_eq!(ab_dmg(&s, c, m4, foe, Ab::HOOF_STOMP), 0);
    assert!(!s.view(foe).is_stunned());
}

#[test]
fn centaur_double_edge_str_nuke_nonlethal_self_bkb_and_shard() {
    let (mut s, [c, foe]) = cw(150, 15, &[(Ab::DOUBLE_EDGE, 4)]);
    s.hero(c).shard().talent(TalentSlot(2));
    s.set_hp(c, 10);
    let str0 = s.view(c).attributes.strength.to_int();
    assert_eq!(cast_on_hits(&mut s, c, Ab::DOUBLE_EDGE, foe, foe), [356]);
    assert!(s.is_alive(c) && s.view(c).hp == 1 && s.view(c).attributes.strength.to_int() > str0);
    s.expect_effect(foe, Ef::DOUBLE_EDGE_SLOW);
    s.expect_effect(c, Ef::DOUBLE_EDGE_BUFF);

    // Against BKB'd foe: 143 damage, still grants STR buff and dormant slow.
    let (mut s2, [c2, f2]) = cw(150, 15, &[(Ab::DOUBLE_EDGE, 4)]);
    s2.hero(c2).shard().talent(TalentSlot(2));
    s2.activate_bkb(f2);
    s2.hero(f2).control(f2, ControlKind::Disarm, 30.s()).hold();
    assert_eq!(cast_on_hits(&mut s2, c2, Ab::DOUBLE_EDGE, f2, f2), [143]);
    s2.expect_effect(c2, Ef::DOUBLE_EDGE_BUFF);
    s2.expect_effect(f2, Ef::DOUBLE_EDGE_SLOW);
}

#[test]
fn centaur_retaliate_return_damage_break_and_talent() {
    let (mut s, [c, foe, _]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(20)
            .learn(Ab::RETALIATE, 4)
            .talent(TalentSlot(5))
            .passive(),
        Seat::dire(HeroId::PUDGE).east(130),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .build();
    let m1 = s.checkpoint();
    s.hero(foe).attack(c);
    assert_eq!(
        wait_ab_hits(&mut s, c, m1, foe, Ab::RETALIATE, 2.s())[0],
        114
    );
    s.hero(foe).hold();

    s.apply_silver_edge_break(c);
    let m2 = s.checkpoint();
    s.hero(foe).attack(c).until_hit_on(c);
    assert_eq!(ab_dmg(&s, c, m2, foe, Ab::RETALIATE), 0);
}

#[test]
fn centaur_stampede_global_haste_trample_once_bkb_and_scepter() {
    let (mut s, [c, foe]) = cw(150, 18, &[(Ab::STAMPEDE, 3)]);
    s.hero(c).scepter();
    let courier = s.courier(c).unwrap();
    let m1 = s.checkpoint();
    s.hero(c).cast(Ab::STAMPEDE).until_cast();
    s.expect_effect(c, Ef::CENTAUR_STAMPEDE);
    assert!(
        !s.unit_view(courier).has_effect(Ef::CENTAUR_STAMPEDE)
            && s.view(c).move_speed == fx(550)
            && s.view(c).is_phased()
    );

    let fpos = s.view(foe).pos;
    s.hero(c).move_to(east(fpos, 150));
    wait_ab_hits(&mut s, c, m1, foe, Ab::STAMPEDE, 2.s());
    s.expect_effect(foe, Ef::CENTAUR_STAMPEDE_SLOW);

    let m2 = s.checkpoint();
    s.hero(c).move_to(ARENA_WEST);
    s.advance(1.s());
    assert_eq!(ab_dmg(&s, c, m2, foe, Ab::STAMPEDE), 0);
}

#[test]
fn centaur_work_horse_and_hitch_a_ride_cart_and_teardown() {
    let mid = Vec2::from_ints(8192, 8192);
    let (mut s, [c, ally, dlion, dtide, unmounted]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .at(mid)
            .level(18)
            .learn(Ab::STAMPEDE, 3)
            .scepter()
            .held(),
        Seat::rad(HeroId::LION).at(east(mid, 100)).held(),
        Seat::dire(HeroId::LION)
            .at(east(mid, 250))
            .level(6)
            .learn(Ab::HEX, 1)
            .held(),
        Seat::dire(HeroId::TIDEHUNTER)
            .at(offset(mid, 250, 100))
            .level(6)
            .learn(Ab::RAVAGE, 1)
            .held(),
        Seat::rad(HeroId::SVEN).at(offset(mid, 100, 30)).held(),
    ])
    .build();
    assert_eq!(s.view(c).ability_level(Ab::WORK_HORSE), Some(1));
    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    assert_eq!(s.view(c).ability_level(Ab::CENTAUR_MOUNT), Some(1));
    s.expect_effect(c, Ef::CENTAUR_WORK_HORSE);
    s.expect_effect(c, Ef::CENTAUR_STAMPEDE);

    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, ally).until_cast();
    s.expect_effect(ally, Ef::CENTAUR_CART);
    assert!(s.view(ally).is_invulnerable() && !s.view(ally).is_out_of_game());

    let mp0 = s.view(dlion).mana;
    s.hero(dlion)
        .try_cast_on(Ab::HEX, ally)
        .expect_any_rejected();
    assert!(s.view(dlion).mana == mp0 && s.view(dlion).ability_ready(Ab::HEX));
    s.hero(dlion).cast_on(Ab::HEX, unmounted).until_cast();
    s.expect_effect(unmounted, Ef::LION_VOODOO);

    let p0 = s.view(c).pos;
    s.hero(ally).try_move_to(east(p0, 800)).allow_rejected();
    s.hero(c).move_to(east(p0, -300));
    s.advance(0.65.s());
    assert!(s.view(c).pos.x < p0.x && dist_units(s.view(ally).pos, s.view(c).pos) <= 120);

    let mr = s.checkpoint();
    s.hero(dtide).cast(Ab::RAVAGE).until_cast();
    s.wait_effect(c, Ef::TIDEHUNTER_RAVAGE);
    wait_ab_hits(&mut s, c, mr, c, Ab::RAVAGE, 2.s());
    assert_eq!(s.events_for(c).since(mr).damaged(ally).total(), 0);
    s.expect_no_effect(ally, Ef::TIDEHUNTER_RAVAGE);

    s.hero(c).reset_hero();
    s.expect_no_effect(ally, Ef::CENTAUR_CART);
}

#[test]
fn retaliate_answers_an_attack_when_it_hits_and_not_one_disjointed_in_flight() {
    let run = |disjoint: bool| {
        let (mut s, [c, lina]) = TestServer::arena([
            Seat::rad(HeroId::CENTAUR)
                .level(20)
                .learn(Ab::RETALIATE, 4)
                .item(ItemId::BLINK_DAGGER)
                .passive(),
            Seat::dire(HeroId::LINA).east(550),
        ])
        .build();
        let m = s.checkpoint();
        s.hero(lina).attack(c);
        s.wait_until(2.s(), "Lina shot in flight", |s| {
            !s.view_of(c).projectiles.is_empty()
        });
        if disjoint {
            s.hero(c)
                .use_item_on(ItemId::BLINK_DAGGER, arena_east(-600));
        }
        s.hero(lina)
            .control(lina, ControlKind::Disarm, 10.s())
            .hold();
        s.advance(1.5.s());
        ab_hits(&s, c, m, lina, Ab::RETALIATE)
    };
    assert_eq!(run(false).len(), 1);
    assert!(run(true).is_empty());
}

#[test]
fn retaliate_deals_half_its_damage_to_a_tower() {
    let (mut s, [c, _]) = cw(2000, 20, &[(Ab::RETALIATE, 4)]);
    let tower = s.tower(c, Team::Dire, 1, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(c).at(east(tpos, -400)).hold();
    let m = s.checkpoint();
    let dealt = wait_ab_hits(&mut s, c, m, tower, Ab::RETALIATE, 3.5.s())[0];
    let full = 45 + s.view(c).attributes.strength.to_int() * 35 / 100;
    let exp = Damage::whole(full / 2)
        .mitigate(DamageKind::Physical, s.unit_view(tower).armor, 0)
        .ceil();
    assert_eq!(dealt, exp);
}

#[test]
fn shard_double_edge_slows_the_enemy_heroes_it_hits_and_no_creep() {
    let (mut s, [c, foe]) = cw(150, 15, &[(Ab::DOUBLE_EDGE, 4)]);
    s.hero(c).shard();
    let creep = s.spawn_demo_melee_creep(c, Team::Dire, offset(s.view(foe).pos, 0, 60));
    s.unit(creep).hold();
    let m = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, foe).until_cast();
    s.expect_effect(foe, Ef::DOUBLE_EDGE_SLOW);
    assert!(
        ab_dmg(&s, c, m, creep, Ab::DOUBLE_EDGE) > 0
            && !s.unit_view(creep).has_effect(Ef::DOUBLE_EDGE_SLOW)
    );
}

#[test]
fn centaur_horsepower_respects_550_move_speed_cap() {
    let (mut s, [c, _]) = duel(HeroId::CENTAUR, HeroId::AXE, 3000, 30, &[]);
    s.hero(c)
        .items(&[ItemId::HEART, ItemId::HEART])
        .item("item_wind_waker")
        .item("item_sange_and_yasha")
        .item("item_ancient_janggo")
        .item("item_smoke_of_deceit");
    s.hero(c).use_item("item_ancient_janggo");
    s.hero(c).use_item("item_smoke_of_deceit");
    s.advance(170.ms());
    assert!(s.view(c).move_speed <= fx(550));
}

#[test]
fn centaur_double_edge_shard_applies_strength_before_damage_and_scales_linearly() {
    let (mut s, [c, axe]) = duel(
        HeroId::CENTAUR,
        HeroId::AXE,
        150,
        25,
        &[(Ab::DOUBLE_EDGE, 4)],
    );
    s.hero(c).shard().items(&[ItemId::HEART; 3]);
    s.hero(axe)
        .level(25)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    s.advance(0.3.s());
    let (str0, mr) = (s.view(c).attributes.strength, s.view(axe).magic_resist);
    let m = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_hit();
    let dmg = ab_hits(&s, axe, m, axe, Ab::DOUBLE_EDGE)[0];
    let str1 = s.view(c).attributes.strength;
    let g1 = str1 - str0;
    assert!(g1 > Fixed::ZERO);
    s.expect_effect(c, Ef::DOUBLE_EDGE_BUFF);
    let raw = 330 * 65536_i64 + (i64::from(str1.raw) * 135) / 100;
    let exp = (((raw * i64::from(Fixed::ONE.raw - mr.raw)) / 65536 + 32768) / 65536) as i32;
    assert_eq!(dmg, exp);

    s.hero(c)
        .refresh()
        .cast_on(Ab::DOUBLE_EDGE, axe)
        .until_hit();
    // Rounding the two-stack percentage once can carry one raw unit from the first stack.
    assert!((g1.raw..=g1.raw + 1).contains(&(s.view(c).attributes.strength - str1).raw));
}

#[test]
fn centaur_hitch_a_ride_persists_through_blink_dagger() {
    let (mut s, [c, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(6)
            .learn(Ab::STAMPEDE, 1)
            .scepter()
            .item(ItemId::BLINK_DAGGER),
        Seat::rad(HeroId::SVEN).east(120),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .build();
    s.hero(c)
        .cast(Ab::WORK_HORSE)
        .until_cast()
        .cast_on(Ab::CENTAUR_MOUNT, sven)
        .until_effect(sven, Ef::CENTAUR_CART);
    let dest = east(s.view(c).pos, 1000);
    s.hero(c)
        .use_item_on(ItemId::BLINK_DAGGER, dest)
        .until_cast();
    s.advance(0.3.s());
    s.expect_effect(sven, Ef::CENTAUR_CART);
}

#[test]
fn centaur_work_horse_stampede_uses_stampede_duration() {
    let (mut s, [c, _]) = duel(HeroId::CENTAUR, HeroId::AXE, 400, 6, &[(Ab::STAMPEDE, 1)]);
    s.hero(c)
        .scepter()
        .cast(Ab::WORK_HORSE)
        .until_effect(c, Ef::CENTAUR_WORK_HORSE);
    s.expect_effect(c, Ef::CENTAUR_STAMPEDE);
    s.advance(3.25.s());
    s.expect_effect(c, Ef::CENTAUR_STAMPEDE);
    s.expect_effect(c, Ef::CENTAUR_WORK_HORSE);
    s.advance(0.45.s());
    s.expect_effect(c, Ef::CENTAUR_WORK_HORSE);
    s.expect_no_effect(c, Ef::CENTAUR_STAMPEDE);
}

#[test]
fn centaur_horsepower_does_not_stack_with_boots() {
    let (mut s, [c, _]) = duel(HeroId::CENTAUR, HeroId::AXE, 250, 20, &[]);
    s.hero(c).max_abilities().item(ItemId::HEART);
    let ms0 = s.view(c).move_speed;
    s.hero(c).item(ItemId::BOOTS);
    assert_eq!(s.view(c).move_speed, ms0);
}

/// Centaur Warrunner Scepter Work Horse (Hitch a Ride) must set `rooted`, `ethereal`, and `phased`.
///
/// - Dota `7.42a`: A mounted ally in the cart has `rooted, disarmed, ethereal, invulnerable,
///   phased`.
/// - `DotaOSS`: `CENTAUR_CART` only sets `ModFlags::INVULNERABLE`, omitting `rooted`, `ethereal`,
///   and `phased`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/centaur.rs:484`.
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn dotaoss_bug_centaur_work_horse_cart_missing_rooted_ethereal_phased() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [cent, sven, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_centaur"))
            .at(ARENA_WEST)
            .level(18)
            .scepter()
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(150)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(cent).cast(ab("centaur_work_horse"));
    s.advance(0.3.s());
    s.hero(cent).cast_on(ab("centaur_mount"), sven);
    s.advance(0.6.s());

    let obs = s.observe(sven);
    obs.invulnerable.assert_true();
    obs.rooted.assert_true();
    obs.ethereal.assert_true();
    obs.phased.assert_true();
}

/// Dota starts the cooldown at windup and spends the mana when Hoof Stomp lands.
/// `crates/dotaoss_server/src/game/systems/centaur.rs:82` schedules the windup as a separate effect
/// after the cast, whose normal mana debit is at `crates/dotaoss_server/src/game/systems/cast.rs:652`.
/// Rule class is mana payment timing.
#[test]
fn dotaoss_bug_hoof_stomp_spends_mana_when_the_stomp_lands() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [centaur]) = TestServer::arena([Seat::rad(HeroId::CENTAUR)
        .learn(Ab::HOOF_STOMP, 1)
        .mana(200)
        .passive()])
    .build();
    let _ = s.hero(centaur).cast(Ab::HOOF_STOMP);
    s.advance(166.ms());
    s.observe(centaur).mana.assert_eq(200);
}

/// Dota leaves Centaur's disarmed flag clear during the Hoof Stomp windup.
/// `crates/dotaoss_server/src/game/systems/centaur.rs:72` applies a disarm throughout the windup.
/// Rule class is windup status.
#[test]
fn dotaoss_bug_hoof_stomp_does_not_disarm_centaur_during_windup() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [centaur]) = TestServer::arena([Seat::rad(HeroId::CENTAUR)
        .learn(Ab::HOOF_STOMP, 1)
        .passive()])
    .build();
    let _ = s.hero(centaur).cast(Ab::HOOF_STOMP);
    s.advance(166.ms());
    s.observe(centaur).disarmed.assert_false();
}

/// Dota starts Work Horse's cooldown when the cart disappears.
/// `crates/dotaoss_server/src/game/systems/centaur.rs:358` returns to the normal cast cooldown
/// path at the start of the cart. Rule class is cooldown start timing.
#[test]
fn dotaoss_bug_work_horse_starts_its_cooldown_when_the_cart_expires() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [centaur]) = TestServer::arena([Seat::rad(HeroId::CENTAUR)
        .level(6)
        .learn(Ab::STAMPEDE, 1)
        .scepter()
        .passive()])
    .build();
    s.hero(centaur).cast(Ab::WORK_HORSE).until_cast();
    // The cart lasts 6 seconds and the cooldown is 35 seconds.
    s.advance(36.s());
    s.observe(centaur)
        .ability(Ab::WORK_HORSE)
        .cooldown
        .assert_gt(0.s());
}
