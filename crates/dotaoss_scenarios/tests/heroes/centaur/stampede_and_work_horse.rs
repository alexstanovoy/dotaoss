//! Stampede (`centaur_stampede`), Work Horse (`centaur_work_horse`), and Hitch a Ride
//! (`centaur_mount`):
//!
//! Note on `vscript_oracle` harness limitation: `centaur_stampede`'s global ally iteration
//! queries `PlayerResource` player heroes (which headless `vscript_oracle` `CreateUnitByName`
//! removes in `ensure_seat_owner`), so `centaur_stampede` pays mana and enters cooldown in
//! `vscript_oracle` while `centaur_work_horse` applies `modifier_centaur_stampede` directly!
//! Global ally-Stampede trample/courier tests stay in `legacy_non_vscript.rs`.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{cw_passive_vs_axe, fx};

#[test]
fn stampede_mana_cooldown_ranks_1_to_3_and_l20r_talent() {
    // KV 7029 `centaur_stampede`:
    //   mana: 150 / 200 / 250; CD: 100 / 95 / 90s (-30s L20R `special_bonus_unique_centaur_5` -> 60s).
    let (mut s, [c, _axe]) = cw_passive_vs_axe(20, &[(Ab::STAMPEDE, 1)], 1200);
    s.advance(100.ms());
    s.observe(c).max_mana.assert_eq(615);

    // R1: 150 mana (615 -> 465), 100s CD.
    s.hero(c).cast(Ab::STAMPEDE).until_cast();
    s.observe(c).mana.assert_in(Interval::data(
        "R1 Stampede mana 615 - 150 = 465 (+regen)",
        465..=468,
    ));
    s.observe(c)
        .ability(Ab::STAMPEDE)
        .cooldown
        .assert_in(Interval::data("R1 Stampede 100s CD", 99.6.s()..=100.0.s()));

    // R2: 200 mana (615 -> 415), 95s CD.
    s.hero(c).learn(Ab::STAMPEDE, 1).refresh_hero(true, true);
    s.hero(c).cast(Ab::STAMPEDE).until_cast();
    s.observe(c).mana.assert_in(Interval::data(
        "R2 Stampede mana 615 - 200 = 415 (+regen)",
        415..=418,
    ));
    s.observe(c)
        .ability(Ab::STAMPEDE)
        .cooldown
        .assert_in(Interval::data("R2 Stampede 95s CD", 94.6.s()..=95.0.s()));

    // R3: 250 mana (615 -> 365), 90s CD.
    s.hero(c).learn(Ab::STAMPEDE, 1).refresh_hero(true, true);
    s.hero(c).cast(Ab::STAMPEDE).until_cast();
    s.observe(c).mana.assert_in(Interval::data(
        "R3 Stampede mana 615 - 250 = 365 (+regen)",
        365..=368,
    ));
    s.observe(c)
        .ability(Ab::STAMPEDE)
        .cooldown
        .assert_in(Interval::data("R3 Stampede 90s CD", 89.6.s()..=90.0.s()));

    // R3 + L20R (`special_bonus_unique_centaur_5`, -30s CD) -> 60s CD!
    s.hero(c)
        .talent("special_bonus_unique_centaur_5")
        .refresh_hero(true, true);
    s.hero(c).cast(Ab::STAMPEDE).until_cast();
    s.observe(c)
        .ability(Ab::STAMPEDE)
        .cooldown
        .assert_in(Interval::data(
            "R3 Stampede with L20R -30s CD = 60s",
            59.6.s()..=60.0.s(),
        ));
}

#[test]
fn work_horse_stampede_grants_550_ms_phased_undispellable_and_scales_duration_by_rank() {
    // Work Horse grants self-only Stampede (550 MS, phased, undispellable) whose duration matches
    // Centaur's Stampede rank: R1 = 3.5s, R3 = 4.5s.
    let (mut s, [c, _axe]) = cw_passive_vs_axe(20, &[(Ab::STAMPEDE, 1)], 1200);
    s.hero(c).scepter();
    s.advance(100.ms());

    // R1: 3.5s duration, 550 MS, phased, undispellable by Strong enemy dispel.
    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.observe(c).has_effect(Ef::CENTAUR_STAMPEDE).assert_true();
    s.observe(c).move_speed.assert_eq(fx(550));
    s.observe(c).phased.assert_true();
    s.dispel(c, true, true);
    s.advance(100.ms());
    s.observe(c).has_effect(Ef::CENTAUR_STAMPEDE).assert_true();
    s.advance(3.1.s());
    s.observe(c).has_effect(Ef::CENTAUR_STAMPEDE).assert_true();
    s.advance(0.6.s());
    s.observe(c).has_effect(Ef::CENTAUR_STAMPEDE).assert_false();

    // Wait out 6s Work Horse cart, upgrade to R3 Stampede -> 4.5s duration!
    s.advance(2.8.s());
    s.hero(c).learn(Ab::STAMPEDE, 2).refresh_hero(true, true);
    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.advance(4.2.s());
    s.observe(c).has_effect(Ef::CENTAUR_STAMPEDE).assert_true();
    s.advance(0.6.s());
    s.observe(c).has_effect(Ef::CENTAUR_STAMPEDE).assert_false();
}

#[test]
fn work_horse_stampede_does_not_trample_enemies() {
    // Control: Work Horse grants Centaur `modifier_centaur_stampede`, 550 MS, and phased.
    // Walking straight through Dire Axe at east(220) to east(360) deals 0 damage and applies NO slow
    // (Axe stays 315 MS): only Stampede itself tramples.
    let (mut s, [c, axe]) = cw_passive_vs_axe(20, &[(Ab::STAMPEDE, 1)], 220);
    s.hero(c).scepter();
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    // Control: 550 MS + phased active.
    s.observe(c).has_effect(Ef::CENTAUR_STAMPEDE).assert_true();
    s.observe(c).move_speed.assert_eq(fx(550));
    s.observe(c).phased.assert_true();

    s.hero(c).move_to(arena_east(360));
    s.advance(1.0.s());
    // Control: Centaur actually walked past Axe to east(360).
    s.observe(c).pos.assert_within(
        arena_east(360),
        Interval::data(
            "control: Centaur walked past Axe to east(360)",
            fx(0)..=fx(20),
        ),
    );
    // Live Dota 7029: Work Horse Stampede does NOT trample enemies (0 dmg, no slow, 315 MS)!
    s.observe_damage_since(m, axe)
        .by_ability(Ab::STAMPEDE)
        .assert_eq(0);
    s.observe(axe)
        .has_effect(Ef::CENTAUR_STAMPEDE_SLOW)
        .assert_false();
    s.observe(axe).move_speed.assert_eq(fx(315));
}

#[test]
fn work_horse_and_hitch_a_ride_cart_flags_immunity_cd_blink_and_death() {
    // Scepter Work Horse (`centaur_work_horse`):
    //   75 mana, 35s CD (starts when cart expires!), grants self-only Stampede (R1 = 3.5s) while cart lasts 6.0s.
    // Hitch a Ride (`centaur_mount`):
    //   Pulls allied hero into cart: invulnerable, rooted, ethereal, phased; immune to Ravage;
    //   follows Blink Dagger; still able to attack; ends immediately when Centaur dies.
    let (mut s, [c, ally, dlion, dtide, unmounted]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(18)
            .learn(Ab::STAMPEDE, 1)
            .scepter()
            .item(ItemId::BLINK_DAGGER)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION).east(120).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(6)
            .learn(Ab::HEX, 1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::TIDEHUNTER)
            .offset(300, 100)
            .level(6)
            .learn(Ab::RAVAGE, 1)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .offset(120, -90)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.observe(c).ability(Ab::WORK_HORSE).level.assert_eq(1);
    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.observe(c).ability(Ab::CENTAUR_MOUNT).level.assert_eq(1);
    s.observe(c).has_effect(Ef::CENTAUR_STAMPEDE).assert_true();
    s.observe(unmounted)
        .has_effect(Ef::CENTAUR_STAMPEDE)
        .assert_false();

    // Hitch allied Lion into cart (wait 0.7s so air toss completes).
    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, ally).until_cast();
    s.advance(0.7.s());
    s.observe(ally).invulnerable.assert_true();
    s.observe(ally).rooted.assert_true();
    s.observe(ally).phased.assert_true();

    // Blink Dagger preserves cart (run before Ravage so Blink isn't on 3s hero-damage mute)!
    s.hero(c)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(800))
        .until_cast();
    s.advance(0.3.s());
    s.observe(ally).invulnerable.assert_true();
    s.observe(ally).pos.assert_within(
        arena_east(800),
        Interval::data(
            "Cart passenger follows Blink Dagger (trails 80..240u behind Centaur)",
            fx(0)..=fx(260),
        ),
    );

    // Mounted ally is immune to Tidehunter Ravage while Centaur takes Ravage (~192 on L18 Centaur)!
    s.hero(dtide)
        .at(dotaoss_testkit::offset(arena_east(800), 150, 100))
        .hold();
    s.advance(100.ms());
    let m_rav = s.checkpoint();
    s.hero(dtide).cast(Ab::RAVAGE).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_rav, c)
        .by_ability(Ab::RAVAGE)
        .assert_in(Interval::data(
            "Centaur hit by R1 Ravage (280 * 0.689 = 193)",
            188..=198,
        ));
    s.observe_damage_since(m_rav, ally)
        .by_ability(Ab::RAVAGE)
        .assert_eq(0);

    // Mounted ranged ally can STILL attack an enemy in range while in the cart!
    s.hero(dlion).at(arena_east(950)).hold();
    s.advance(100.ms());
    let m_atk = s.checkpoint();
    s.hero(ally).attack(dlion).until_hit_on(dlion);
    s.hero(ally).stop();
    s.observe_damage_since(m_atk, dlion)
        .by_attack()
        .assert_in(Interval::data(
            "Mounted ranged ally attacks from cart",
            35..=55,
        ));

    // Centaur death releases passenger from cart immediately!
    s.hero(dlion).hit(c, 9999, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(c).alive.assert_false();
    s.observe(ally).invulnerable.assert_false();
    s.observe(ally).rooted.assert_false();
}

#[test]
fn work_horse_cooldown_starts_on_expiry_and_stampede_duration() {
    // Work Horse CD (35s) starts when the 6s cart expires -> at +36s, CD is still ~5s!
    // Stampede granted by Work Horse uses R1 Stampede duration (3.5s).
    let (mut s, [c, sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(6)
            .learn(Ab::STAMPEDE, 1)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(120).held().no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1200).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, sven).until_cast();
    s.advance(0.7.s());
    s.observe(sven).invulnerable.assert_true();

    // Verify Stampede from Work Horse uses R1 Stampede duration (3.5s): active at 3.2s, gone by 3.8s.
    s.advance(2.5.s());
    s.observe(c).has_effect(Ef::CENTAUR_STAMPEDE).assert_true();
    s.advance(0.6.s());
    s.observe(c).has_effect(Ef::CENTAUR_STAMPEDE).assert_false();

    // Check Work Horse cooldown at +36s total (6s cart + 35s CD = ready at 41s -> ~5s left at 36s!).
    s.advance(32.2.s());
    s.observe(c)
        .ability(Ab::WORK_HORSE)
        .cooldown
        .assert_in(Interval::data(
            "Work Horse 35s CD starts when the 6s cart expires: 41s - ~36.07s elapsed = 4.93s (live 4.9s, 0.1s CD reads)",
            4.8.s()..=5.0.s(),
        ));
}

#[test]
fn work_horse_mounted_melee_ally_gains_bonus_attack_range() {
    // Mounted melee hero (Sven, base 150 range) gains +200 melee_attack_range inside the cart
    // (can strike Dire Lion at offset(200, 100), ~260u from live cart at (-40, 0), while rooted!).
    let (mut s, [c, sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .east(200)
            .level(6)
            .learn(Ab::STAMPEDE, 1)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(320).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(200, 100)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, sven).until_cast();
    s.advance(0.7.s());
    s.observe(sven).invulnerable.assert_true();
    s.observe(sven).rooted.assert_true();

    let m = s.checkpoint();
    s.hero(sven).attack(lion);
    s.advance(1.2.s());
    s.hero(sven).stop();
    s.observe_damage_since(m, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Mounted melee Sven hits Lion at 260u from cart (+200 range)",
            45..=70,
        ));
}

#[test]
fn work_horse_cart_passenger_trails_240u_behind_centaur() {
    // Control: passenger enters cart (invulnerable & rooted).
    // With Centaur at east(200) facing east, the cart passenger stands 240u behind (~east(-40)).
    let (mut s, [c, sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .east(200)
            .facing(arena_east(1500))
            .level(6)
            .learn(Ab::STAMPEDE, 1)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(320).held().no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1200).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, sven).until_cast();
    s.advance(0.7.s());
    // Control: mounted in cart.
    s.observe(sven).invulnerable.assert_true();
    s.observe(sven).rooted.assert_true();
    // Exact cart trail offset behind Centaur: 240u.
    s.observe(sven).pos.assert_within(
        arena_east(-40),
        Interval::data(
            "Live Dota 7029 places cart passenger 240u behind Centaur",
            fx(0)..=fx(40),
        ),
    );
}

#[test]
#[ignore = "pv3 RED: Work Horse Mount holds the mounted ally for a fixed 8.0s instead of ending \
            when Work Horse's 6.0s cart expires: live Dota 7029 at t=6.8s has invulnerable=false \
            and rooted=false, dotaoss has true / true"]
fn work_horse_mount_cart_ends_when_work_horse_expires() {
    // Live Dota 7029: Work Horse hitches the cart for 6.0s; casting Mount 3.5s into Work Horse
    // mounts the ally only for the remaining ~2.0s (after the 0.5s toss), ejecting the ally when
    // Work Horse expires at t=6.0s (not a fresh 8.0s ride until t=11.5s!).
    let (mut s, [c, sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .east(200)
            .facing(arena_east(1500))
            .level(6)
            .learn(Ab::STAMPEDE, 1)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(320).held().no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1200).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.advance(3.5.s());
    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, sven).until_cast();
    s.advance(1.0.s()); // t=4.5s: inside Work Horse, past 0.5s toss -> mounted control!
    s.observe(sven).invulnerable.assert_true();
    s.observe(sven).rooted.assert_true();

    // Advance 2.3s -> t=6.8s (0.8s after 6.0s Work Horse ended, 3.3s after Mount cast).
    s.advance(2.3.s());
    s.observe(sven).invulnerable.assert_false();
    s.observe(sven).rooted.assert_false();
}

#[test]
#[ignore = "pv3 RED: Work Horse Mount snaps the ally into the cart immediately instead of running \
            its 0.5s air toss (`modifier_centaur_mount_toss`): live Dota 7029 at 200ms has the \
            ally outside 120u of the cart seat (z=202.9), dotaoss snaps to the cart seat on tick 0"]
fn work_horse_mount_tosses_ally_into_the_air_for_half_a_second() {
    // Live Dota 7029: `centaur_mount` has `air_duration = 0.5s` (`modifier_centaur_mount_toss`):
    // 200ms after cast the ally is still mid-air (not yet rooted/mounted in the cart at -40);
    // by 700ms the ally has landed inside the cart (`invulnerable == true`, `rooted == true`).
    let (mut s, [c, sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .east(200)
            .facing(arena_east(1500))
            .level(6)
            .learn(Ab::STAMPEDE, 1)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(380).held().no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1200).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, sven).until_cast();
    s.advance(200.ms());
    // Mid-toss at 200ms: ally is still airborne between 380 and -40, not yet snapped to -40!
    s.observe(sven).pos.assert_outside(arena_east(-40), fx(120));

    // Control at 700ms: ally has landed in the cart behind Centaur.
    s.advance(500.ms());
    s.observe(sven).invulnerable.assert_true();
    s.observe(sven).rooted.assert_true();
    s.observe(sven).pos.assert_within(
        arena_east(-40),
        Interval::data("Landed in cart 240u behind Centaur", fx(0)..=fx(40)),
    );
}

#[test]
#[ignore = "pv3 RED: Work Horse grants modifier_centaur_stampede even when Stampede is unlearned \
            (level 0): live Dota 7029 hitches the cart with modifier_centaur_stampede=false, \
            dotaoss grants modifier_centaur_stampede=true"]
fn work_horse_with_unlearned_stampede_hitches_cart_without_stampede() {
    // L1 Centaur with Scepter and Stampede unlearned (level 0) casts Work Horse: mounts ally into
    // cart cleanly without gaining Stampede buff.
    let (mut s, [c, sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .east(200)
            .level(1)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(320).held().no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1200).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.advance(100.ms());
    s.observe(c).has_effect(Ef::CENTAUR_STAMPEDE).assert_false();
    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, sven).until_cast();
    s.advance(700.ms());
    s.observe(sven).invulnerable.assert_true();
    s.observe(sven).rooted.assert_true();
}

#[test]
#[ignore = "pv3 RED: Hitch a Ride cart marks the mounted ally ETHEREAL in centaur/definition.rs:81 (live Dota 7029 ethereal=false, dotaoss true)"]
fn hitch_a_ride_cart_does_not_make_passenger_ethereal() {
    let (mut s, [c, ally, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(18)
            .learn(Ab::STAMPEDE, 1)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION).east(120).held().no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1200).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, ally).until_cast();
    s.advance(700.ms());
    // Control: passenger is mounted (invulnerable & rooted).
    s.observe(ally).invulnerable.assert_true();
    s.observe(ally).rooted.assert_true();
    // Live Dota 7029: mounted ally is NOT ethereal (can still right-click and is not ghosted).
    s.observe(ally).ethereal.assert_false();
}

#[test]
fn hitch_a_ride_cart_wagon_physics_turn_in_place_tow_arc_and_blink() {
    use dotaoss_proto::{ForcedPhase, Inflictor};
    use dotaoss_testkit::{arena_offset, dist};

    let (mut s, [c, sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .east(200)
            .facing(arena_east(1500))
            .level(18)
            .learn(Ab::STAMPEDE, 1)
            .scepter()
            .item(ItemId::BLINK_DAGGER)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(320).held().no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1800).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, sven).until_cast();
    s.advance(700.ms());

    // Initial mount: passenger sits 240u behind east-facing Centaur (150u tongue + 90u seat)
    // and projects the +82u airborne lift height.
    let initial_passenger = s.view(sven).pos;
    s.observe(sven).pos.assert_within(
        arena_east(-40),
        Interval::data("initial cart seat 240u behind Centaur", fx(0)..=fx(5)),
    );
    let forced = s
        .view(sven)
        .forced
        .expect("mounted passenger projects ForcedView lift");
    assert_eq!(forced.phase, ForcedPhase::Airborne);
    assert_eq!(forced.height, fx(82));
    assert_eq!(
        forced.inflictor,
        Some(Inflictor::Ability(Ab::CENTAUR_MOUNT))
    );

    // 1. Turning Centaur 180 degrees in place must NOT swing or displace the cart passenger.
    let facing_before = s.view(c).facing;
    s.hero(c).face_toward(arena_east(-500));
    s.advance(600.ms());
    assert_ne!(
        s.view(c).facing,
        facing_before,
        "control: Centaur actually turned around in place"
    );
    let after_turn = s.view(sven).pos;
    assert_eq!(
        after_turn, initial_passenger,
        "turning in place must not displace the towed cart passenger ({initial_passenger:?} -> {after_turn:?})"
    );

    // 2. Walking straight east pulls the passenger smoothly behind at 240u (150u + 90u).
    s.hero(c).move_to(arena_east(550));
    s.advance(1.2.s());
    let c_east = s.view(c).pos;
    s.observe(c).pos.assert_within(
        arena_east(550),
        Interval::data("control: Centaur reached arena_east(550)", fx(0)..=fx(20)),
    );
    s.observe(sven).pos.assert_within(
        dotaoss_testkit::offset(c_east, -240, 0),
        Interval::data(
            "straight east tow keeps passenger 240u directly west behind Centaur",
            fx(0)..=fx(5),
        ),
    );

    // 3. Turning 90 degrees north while moving must arc the cart along a tractrix curve
    // rather than snapping straight south behind Centaur's new north facing.
    s.hero(c).move_to(arena_offset(550, 400));
    s.advance(400.ms());
    let c_mid = s.view(c).pos;
    let p_mid = s.view(sven).pos;
    assert!(
        c_mid.y > c_east.y + fx(100),
        "control: Centaur moved north into the 90-degree turn: {c_east:?} -> {c_mid:?}"
    );
    // On a towed tractrix arc, the passenger still trails significantly to the WEST of Centaur
    // (x < c_mid.x - 100) while gradually swinging southward, whereas a facing-snap would put
    // p_mid.x == c_mid.x immediately.
    assert!(
        p_mid.x < c_mid.x - fx(80),
        "90-degree turn must arc the towed cart smoothly rather than snapping behind facing: driver={c_mid:?}, passenger={p_mid:?}"
    );
    assert!(
        p_mid.y < c_mid.y,
        "towed cart must trail behind Centaur as he turns north: driver={c_mid:?}, passenger={p_mid:?}"
    );

    // 4. Blinking 800u (> 600u) preserves the cart per live Dota 7029 (Patch 7.36+), drags the
    // passenger along the Blink displacement ray to 240u behind, and turning in place afterward
    // still leaves the passenger completely stationary.
    s.hero(c).hold();
    s.hero(c)
        .use_item_on(ItemId::BLINK_DAGGER, arena_offset(1350, 400))
        .until_cast();
    s.hero(c).hold();
    s.advance(100.ms());
    s.observe(sven).invulnerable.assert_true();
    let c_blink = s.view(c).pos;
    let p_blink = s.view(sven).pos;
    let blink_gap = dist(c_blink, p_blink);
    assert!(
        (235.0..=245.0).contains(&blink_gap),
        "after Blink, passenger must sit 240u behind Centaur along the drag ray, got {blink_gap:.2}u (c_mid={c_mid:?}, c_blink={c_blink:?}, p_blink={p_blink:?})"
    );
    s.hero(c).face_toward(arena_offset(1350, -200));
    s.advance(400.ms());
    assert_eq!(
        s.view(sven).pos,
        p_blink,
        "turning in place after Blink must not swing the cart passenger"
    );

    // 5. When Centaur stands at the exact same position as the cart, seat the passenger on the
    // cart position itself (matching live Dota) rather than offsetting 90u behind Centaur's facing.
    let (mut s2, [c2, ally2, _]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .east(200)
            .facing(arena_east(1500))
            .level(18)
            .learn(Ab::STAMPEDE, 1)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(320).held().no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1800).held().no_auto_attack(),
    ])
    .build();
    s2.advance(100.ms());
    s2.hero(c2).cast(Ab::WORK_HORSE).until_cast();
    s2.hero(c2).cast_on(Ab::CENTAUR_MOUNT, ally2).until_cast();
    s2.advance(100.ms());
    let initial_c2 = s2.view(c2).pos;
    // Initial cart sits 150u directly west behind east-facing Centaur.
    let exact_cart = dotaoss_testkit::offset(initial_c2, -150, 0);
    s2.hero(c2).at(exact_cart).hold();
    s2.advance(100.ms());
    assert_eq!(
        s2.view(ally2).pos,
        exact_cart,
        "when Centaur stands on the exact cart position, passenger must sit on the cart itself"
    );
}
