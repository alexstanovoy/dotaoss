//! Dota 7.42a (`build 7029`) parity tests for Enchanted Mango (`item_enchanted_mango`).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn enchanted_mango_passive_regen_per_charge_self_and_ally_replenish_and_deletion() {
    // Enchanted Mango: +0.4 HP/s regen PER STACKED CHARGE (1 mango = +0.4, 3-stack = +1.2),
    // active restores +100 mana to self or friendly hero within 400 range, consumes 1 charge, deletes at 0.
    // Lion L1 (18 STR -> 0.5 + 1.8 = 2.3 HP/s):
    //   - 0 Mango: +23 HP over 10s (200 -> 223)
    //   - 1 Mango (+0.4 -> 2.7/s): +27 HP over 10s (200 -> 227)
    //   - 3-stack (+1.2 -> 3.5/s): +35 HP over 10s (200 -> 235)
    let (mut s, [lion, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(300),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Baseline regen control (0 Mango).
    s.set_hp(lion, 200);
    s.advance(10.s());
    s.observe(lion).hp.assert_eq(223);

    // 1x Mango (+0.4/s -> 2.7/s -> +27 over 10s).
    s.hero(lion).item("item_enchanted_mango");
    s.observe(lion)
        .item("item_enchanted_mango")
        .charges
        .assert_eq(1);
    s.set_hp(lion, 200);
    s.advance(10.s());
    s.observe(lion).hp.assert_eq(227);

    // Stack up to 3 Mangoes (+1.2/s -> 3.5/s -> +35 over 10s).
    s.hero(lion)
        .item("item_enchanted_mango")
        .item("item_enchanted_mango");
    s.observe(lion)
        .item("item_enchanted_mango")
        .charges
        .assert_eq(3);
    s.set_hp(lion, 200);
    s.advance(10.s());
    s.observe(lion).hp.assert_eq(235);

    // Backpack removes passive HP regen (back to 2.3/s -> +23 over 10s); unbackpack restores after 6s mute.
    s.hero(lion).backpack("item_enchanted_mango", 0);
    s.set_hp(lion, 200);
    s.advance(10.s());
    s.observe(lion).hp.assert_eq(223);
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.5.s());

    // Self-eat while Silenced succeeds (+100 mana, 3 -> 2 charges)!
    s.set_mana(lion, 50);
    s.hero(lion)
        .control(lion, dotaoss_proto::ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(lion).silenced.assert_true();
    s.hero(lion).use_item("item_enchanted_mango").until_cast();
    s.observe(lion).mana.assert_eq(150);
    s.observe(lion)
        .item("item_enchanted_mango")
        .charges
        .assert_eq(2);
    s.advance(2.s());

    // Ally-eat within 400 range (ally at east(300)) gives ally +100 mana, consumes 1 charge (2 -> 1)!
    s.set_mana(ally, 40);
    s.hero(lion)
        .use_item_on("item_enchanted_mango", ally)
        .until_cast();
    s.observe(ally).mana.assert_eq(140);
    s.observe(lion)
        .item("item_enchanted_mango")
        .charges
        .assert_eq(1);

    // Eating last charge restores +100 mana and deletes the item from inventory!
    s.set_mana(lion, 60);
    s.hero(lion).use_item("item_enchanted_mango").until_cast();
    s.observe(lion).mana.assert_eq(160);
    s.observe(lion)
        .item("item_enchanted_mango")
        .has
        .assert_false();
}

#[test]
fn enchanted_mango_muted_blocked_tp_channel_and_tempest_double_not_clonable() {
    // 1. Mute blocks eating Mango (charges unchanged), while passive HP regen still applies.
    // 2. Eating Mango during TP Scroll channel: check TP completion & Mango consumption!
    // 3. Arc Warden Tempest Double (`IsTempestDoubleClonable: 0`) does NOT copy Enchanted Mango.
    let (mut s, [aw, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .skills(&[(Ab::TEMPEST_DOUBLE, 1)])
            .item("item_enchanted_mango")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Tempest Double does NOT copy Enchanted Mango.
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(200))
        .until_cast();
    s.advance(300.ms());
    let clone = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.observe(clone)
        .item("item_enchanted_mango")
        .has
        .assert_false();

    // Eating Mango during TP Scroll channel: does NOT cancel TP Scroll (reaches destination) and restores +100 mana!
    s.hero(aw).refresh_hero(true, true);
    s.set_mana(aw, 100);
    s.hero(aw).use_item_on("item_tpscroll", arena_east(1000));
    s.advance(600.ms());
    s.hero(aw).use_item("item_enchanted_mango");
    s.advance(3.5.s());
    // TP completed (no longer near ARENA_WEST) AND Mango consumed!
    s.observe(aw)
        .item("item_enchanted_mango")
        .has
        .assert_false();
    s.observe(aw)
        .pos
        .assert_outside(ARENA_WEST, dotaoss_proto::Fixed::from_int(400));

    // Mute blocks eating a fresh Mango (put hard-stopping expect_any_rejected LAST).
    s.hero(aw).item("item_enchanted_mango");
    s.set_mana(aw, 50);
    s.hero(aw).mute(3.s());
    s.advance(100.ms());
    s.hero(aw)
        .try_use_item("item_enchanted_mango")
        .expect_any_rejected();
    s.observe(aw)
        .item("item_enchanted_mango")
        .charges
        .assert_eq(1);
    let _ = ItemId::MANGO;
}

#[test]
fn enchanted_mango_can_be_eaten_at_full_mana() {
    // Verified on live Dota 7029: Enchanted Mango CAN be eaten at full mana (consumes charge)!
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_enchanted_mango"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Control: at reduced mana, eating Mango restores +100 mana and consumes 1 charge (2 -> 1).
    s.hero(lion).item("item_enchanted_mango");
    s.observe(lion)
        .item("item_enchanted_mango")
        .charges
        .assert_eq(2);
    s.set_mana(lion, 100);
    s.hero(lion).use_item("item_enchanted_mango").until_cast();
    s.observe(lion).mana.assert_eq(200);
    s.observe(lion)
        .item("item_enchanted_mango")
        .charges
        .assert_eq(1);

    // At FULL mana (303/303): eating last Mango succeeds and deletes it!
    s.hero(lion).refresh_hero(false, true);
    s.observe(lion).mana.assert_eq(303);
    s.hero(lion).use_item("item_enchanted_mango").until_cast();
    s.observe(lion)
        .item("item_enchanted_mango")
        .has
        .assert_false();
    s.observe(lion).mana.assert_eq(303);
}

#[test]
fn enchanted_mango_eaten_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`build 7029`): Mango ordered during a TP Scroll channel is not eaten until
    // the TP lands (the TP itself completes in both engines).
    // Control (same trigger, equal in both engines): Phase Boots (IGNORE_CHANNEL) pressed
    // mid-TP activates at once (phased).
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .east(-250)
            .item("item_phase_boots")
            .item("item_enchanted_mango")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(1600),
    ])
    .passive()
    .build();

    s.hero(lion).refresh_hero(true, true);
    s.set_mana(lion, 100);
    s.hero(lion).use_item_on("item_tpscroll", arena_east(1000));
    s.advance(600.ms());
    s.hero(lion).use_item("item_phase_boots").until_cast();
    s.observe(lion).phased.assert_true();

    // Subject: 100 - 75 TP = 25 (+0.9s of 0.95/s regen) while channelling; +100 only after landing.
    s.hero(lion).use_item("item_enchanted_mango");
    s.advance(300.ms());
    s.observe(lion).mana.assert_eq(25);
    s.observe(lion)
        .item("item_enchanted_mango")
        .has
        .assert_true();
    s.advance(3.s());
    s.observe(lion)
        .pos
        .assert_outside(arena_east(-250), dotaoss_proto::Fixed::from_int(400));
    s.observe(lion)
        .item("item_enchanted_mango")
        .has
        .assert_false();
    s.observe(lion).mana.assert_eq(128);
}

/// Live Dota 7029: Aether Lens (`+200` cast range) does NOT extend Enchanted Mango's `400`
/// Aether Lens (+200 cast range) extends Enchanted Mango's 400u ally-feed range uniformly to 600u
/// (feeding an ally at 550u succeeds from ARENA_WEST); live Dota 7029 omits cast-range bonuses.
#[test]
fn enchanted_mango_ally_feed_range_is_extended_by_aether_lens() {
    let (mut s, [lina, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(ARENA_WEST)
            .items(["item_enchanted_mango", "item_aether_lens"]),
        Seat::rad(HeroId::SVEN).east(550),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();
    s.set_mana(ally, 50);
    s.advance(100.ms());

    s.hero(lina)
        .use_item_on("item_enchanted_mango", ally)
        .until_cast();
    s.observe(ally)
        .mana
        .assert_in(dotaoss_testkit::Interval::data(
            "Ally receives +100 mana from Mango (50 -> 150)",
            149..=153,
        ));
    // Uniform cast-range bonus: Aether Lens reaches 550u from ARENA_WEST without walking.
    s.observe(lina)
        .pos
        .expect_dota_bug(
            "dota-742a-7029-mango-ally-range-ignores-aether-lens",
            "Aether Lens extends Enchanted Mango ally range to 600u (live 7029 walks to 400u)",
        )
        .assert_eq(ARENA_WEST);
}
