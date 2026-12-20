//! Dota 7.42a (`build 7029`) parity tests for Block of Cheese (`item_royale_with_cheese`).

use dotaoss_proto::{AbilityId as Ab, ControlKind, DamageKind, Fixed, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn royale_with_cheese_restore_40s_cd_barrier_post_mr_order_partial_recharge_and_undispellable() {
    // Block of Cheese (`item_royale_with_cheese`):
    // - Active: restores 3000 HP + 2000 mana, consumes 1 charge (40s CD when >=2 charges held),
    //   grants a 500 HP all-damage barrier (undispellable) that absorbs AFTER armor/MR and
    //   recharges at 100 HP/s after 5s without taking damage!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_mystic_staff")
            .item("item_royale_with_cheese"),
        Seat::dire(HeroId::LION).level(1).east(800),
    ])
    .passive()
    .build();

    // Grant 2nd charge post-setup so VScript emits both `AddItemByName` calls (2 charges stacked).
    s.hero(lion).item("item_royale_with_cheese");
    s.observe(lion)
        .item("item_royale_with_cheese")
        .charges
        .assert_eq(2);

    // Eat while Silenced -> restores full HP & mana, 2 -> 1 charge, 40s CD!
    s.set_hp(lion, 200);
    s.set_mana(lion, 50);
    s.hero(lion).control(lion, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(lion).silenced.assert_true();
    s.hero(lion)
        .use_item("item_royale_with_cheese")
        .until_cast();
    s.observe(lion)
        .item("item_royale_with_cheese")
        .charges
        .assert_eq(1);
    s.observe(lion)
        .item("item_royale_with_cheese")
        .cooldown
        .assert_in(Interval::data(
            "Block of Cheese CD = 40.0s",
            39700.ms()..=40050.ms(),
        ));
    s.observe(lion).hp.assert_eq(2160);
    s.observe(lion).mana.assert_eq(603);
    s.advance(2.s());

    // 1. Undispellable: Basic and Strong buff dispels do NOT remove the 500 barrier!
    s.dispel(lion, false, true);
    s.dispel(lion, true, true);

    // 2. Partial damage (300 Pure -> 0 HP lost, 200 barrier left), then 3s idle (< 5s: 0 recharged ->
    //    150 Pure absorbed by remaining 200 -> 50 left), then 11s idle (recharges back to full 500)!
    let hp_p1 = s.observe(lion).hp;
    s.hero(foe).hit(lion, 300, DamageKind::Pure);
    (hp_p1 - s.observe(lion).hp).assert_eq(0);
    s.advance(3.s());
    let hp_p2 = s.observe(lion).hp;
    s.hero(foe).hit(lion, 150, DamageKind::Pure);
    (hp_p2 - s.observe(lion).hp).assert_eq(0);
    s.advance(11.s());

    // 3. Post-MR absorption order (full 500 barrier vs 1000 Magic on 44 INT Lion -> 30.5% MR):
    //    1000 * 0.695 = 695 -> minus 500 barrier = 195 HP lost (NOT (1000-500)*0.695 = 347!).
    s.hero(lion).refresh_hero(false, true);
    let hp_mag = s.observe(lion).hp;
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    (hp_mag - s.observe(lion).hp).assert_in(Interval::data(
        "1000 Magic * 0.695 = 695 minus 500 barrier = 195 HP lost",
        193..=197,
    ));
}

#[test]
#[ignore = "pv3 RED: breaking Block of Cheese barrier to 0 deletes ModifierKind::Barrier permanently in dotaoss (hp_delta=500 at +11s); live Dota 7029 keeps the shield modifier and recharges to full 500 after 5s idle + 5s regen (act hp_delta=0)"]
fn royale_with_cheese_broken_barrier_recharges_after_five_second_idle() {
    // Control: partially damaged barrier (300/500) recharges back to 500 after 11s in both engines.
    // Subject: completely broken barrier (600 Pure -> 100 HP lost, 0/500 left) STILL stays on the
    // hero and recharges back to 500 after 5s idle + 5s * 100/s regen on live Dota 7029!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::HEART)
            .item("item_royale_with_cheese"),
        Seat::dire(HeroId::LION).level(1).east(800),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item("item_royale_with_cheese")
        .until_cast();

    // Control (both engines): partial hit (300 Pure) does not break barrier; recharges to 500 after 11s
    // so a 400 Pure hit still deals 0 HP (leaving 100 barrier unbroken), then wait 11s back to 500!
    let hp_ctrl0 = s.observe(lion).hp;
    s.hero(foe).hit(lion, 300, DamageKind::Pure);
    (hp_ctrl0 - s.observe(lion).hp).assert_eq(0);
    s.advance(11.s());
    let hp_ctrl1 = s.observe(lion).hp;
    s.hero(foe).hit(lion, 400, DamageKind::Pure);
    (hp_ctrl1 - s.observe(lion).hp).assert_eq(0);
    s.advance(11.s());

    // Subject: break barrier completely (600 Pure -> 100 HP lost, 0/500 barrier left).
    // Wait 11s (5s idle + 5s regen to 500): live Dota 7029 absorbs 500 Pure (0 HP lost);
    // dotaoss deleted the Barrier modifier on break and takes 500 HP!
    s.hero(lion).refresh_hero(false, true);
    let hp_brk = s.observe(lion).hp;
    s.hero(foe).hit(lion, 600, DamageKind::Pure);
    (hp_brk - s.observe(lion).hp).assert_eq(100);
    s.advance(11.s());
    s.hero(lion).refresh_hero(false, true);
    let hp_recharged = s.observe(lion).hp;
    s.hero(foe).hit(lion, 500, DamageKind::Pure);
    (hp_recharged - s.observe(lion).hp).assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Block of Cheese barrier is cleared on hero death in dotaoss (hp_delta=400 after respawn + 11s); live Dota 7029 persists the permanent barrier across death and respawn (act hp_delta=0)"]
fn royale_with_cheese_barrier_persists_across_hero_death_and_respawn() {
    // Control: Block of Cheese barrier absorbs 400 Pure before death (0 HP lost in both engines).
    // Subject: after hero death + respawn + 11s recharge, live Dota 7029 still absorbs 400 Pure (0 HP lost);
    // dotaoss clears ROYALE_WITH_CHEESE_SHIELD on death and takes 400 HP!
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_royale_with_cheese"),
        Seat::dire(HeroId::LION).level(1).east(500),
    ])
    .passive()
    .build();

    s.hero(es).use_item("item_royale_with_cheese").until_cast();
    // Control (both engines): absorbs 400 Pure before death.
    let hp0 = s.observe(es).hp;
    s.hero(foe).hit(es, 400, DamageKind::Pure);
    (hp0 - s.observe(es).hp).assert_eq(0);

    // Kill and respawn Earthshaker, wait 11s for full recharge, hit for 400 Pure.
    s.kill_credited(foe, es);
    s.wait_death(es);
    s.hero(es).respawn().at(arena_east(0)).hold();
    s.advance(11.s());
    let hp1 = s.observe(es).hp;
    s.hero(foe).hit(es, 400, DamageKind::Pure);
    (hp1 - s.observe(es).hp).assert_eq(0);
}

#[test]
fn royale_with_cheese_shareable_muted_blocked_and_tempest_double_not_clonable() {
    // 1. Fully shareable (`ITEM_FULLY_SHAREABLE`): hand to ally -> ally can eat it and gain 500 barrier!
    // 2. Arc Warden Tempest Double (`IsTempestDoubleClonable: 0`) does NOT copy Block of Cheese.
    // 3. Mute blocks eating Block of Cheese.
    let (mut s, [aw, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .skills(&[(Ab::TEMPEST_DOUBLE, 1)])
            .item("item_royale_with_cheese"),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(70),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    // Tempest Double does NOT receive Block of Cheese.
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(200))
        .until_cast();
    s.advance(300.ms());
    let clone = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.observe(clone)
        .item("item_royale_with_cheese")
        .has
        .assert_false();

    // Give Block of Cheese to adjacent ally -> ally eats it -> restores HP & gains 500 barrier!
    s.hero(aw).face_toward(ally);
    s.hero(aw).put_item("item_royale_with_cheese", ally);
    s.advance(400.ms());
    s.observe(aw)
        .item("item_royale_with_cheese")
        .has
        .assert_false();
    s.observe(ally)
        .item("item_royale_with_cheese")
        .has
        .assert_true();
    s.set_hp(ally, 100);
    s.hero(ally)
        .use_item("item_royale_with_cheese")
        .until_cast();
    s.observe(ally).hp.assert_eq(640);
    s.observe(ally)
        .item("item_royale_with_cheese")
        .has
        .assert_false();
    let hp_ally = s.observe(ally).hp;
    s.hero(foe).hit(ally, 500, DamageKind::Pure);
    (hp_ally - s.observe(ally).hp).assert_eq(0);

    // Mute blocks eating a fresh Block of Cheese (put hard-stopping rejection LAST).
    s.hero(aw).item("item_royale_with_cheese").mute(3.s());
    s.advance(100.ms());
    s.hero(aw)
        .try_use_item("item_royale_with_cheese")
        .expect_any_rejected();
    s.observe(aw)
        .item("item_royale_with_cheese")
        .has
        .assert_true();
}

#[test]
fn royale_with_cheese_combines_from_three_greater_lotuses_and_cheese() {
    // 3x Greater Healing Lotus (`item_greater_famango`) + 1x Cheese combine into Block of Cheese,
    // consuming every part (promoted from `legacy_non_vscript.rs`; verified on live Dota 7029).
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).level(1),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    s.hero(es)
        .item(ItemId::GREATER_HEALING_LOTUS)
        .item(ItemId::GREATER_HEALING_LOTUS)
        .item(ItemId::GREATER_HEALING_LOTUS)
        .item(ItemId::CHEESE);
    s.advance(300.ms());
    s.observe(es)
        .item("item_royale_with_cheese")
        .has
        .assert_true();
    s.observe(es)
        .item(ItemId::GREATER_HEALING_LOTUS)
        .has
        .assert_false();
    s.observe(es).item(ItemId::CHEESE).has.assert_false();
}

#[test]
#[ignore = "pv3 RED: dotaoss eats Block of Cheese (IMMEDIATE, no IGNORE_CHANNEL) the tick it is ordered mid-TP Scroll and cancels the teleport (hp 640 at +0.3s, still at origin after 3.3s), whereas live Dota 7029 keeps the TP and eats it only after landing (act hp 103 at +0.3s; landed, hp 640 at +3.3s)"]
fn royale_with_cheese_eaten_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`build 7029`): an immediate item without IGNORE_CHANNEL ordered during a
    // TP Scroll channel neither breaks the channel nor goes off; it is used once the TP lands.
    // Control (same trigger, equal in both engines): Phase Boots (IGNORE_CHANNEL) pressed
    // mid-TP activates at once (phased).
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(-250)
            .item("item_phase_boots")
            .item("item_royale_with_cheese")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(1600),
    ])
    .passive()
    .build();

    s.hero(es).refresh_hero(true, true);
    s.set_hp(es, 100);
    s.hero(es).use_item_on("item_tpscroll", arena_east(1000));
    s.advance(600.ms());
    s.hero(es).use_item("item_phase_boots").until_cast();
    s.observe(es).phased.assert_true();

    // Subject: 100 HP + ~0.9s of 3.2 HP/s regen = 103 while channelling; full 640 only after landing.
    s.hero(es).use_item("item_royale_with_cheese");
    s.advance(300.ms());
    s.observe(es).hp.assert_eq(103);
    s.advance(3.s());
    s.observe(es)
        .pos
        .assert_outside(arena_east(-250), Fixed::from_int(400));
    s.observe(es).hp.assert_eq(640);
}
