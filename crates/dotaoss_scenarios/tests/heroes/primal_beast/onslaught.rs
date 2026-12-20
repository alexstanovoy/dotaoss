//! Primal Beast Onslaught (Q) & Onslaught Release (F) scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, Vec2};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn primal_beast_onslaught_ranks_damage_stun_cd_windup_bkb_ally_and_stop_cancel() {
    // Build 7029 Onslaught:
    //   mana = 120, CD = 25 / 22 / 19 / 16s, chargeup_time = 2.2s, max_charge_time = 1.7s,
    //   charge_speed = 1200, max_distance = 2000, knockback_radius = 190, knockback_dist = 200,
    //   knockback_damage = 75 / 170 / 265 / 360 Physical, stun_duration = 0.7 / 1.0 / 1.3 / 1.6s.
    //   Target L1 Lion (armor 3.0 -> phys mult 100/118 = 0.84746):
    //     R1 = 64, R2 = 144, R3 = 225, R4 = 305.
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    for (exp_dmg, cd_s, stun_still, stun_gone) in [
        (64, 25, 0.45.s(), 0.90.s()),
        (144, 22, 0.75.s(), 1.20.s()),
        (225, 19, 1.05.s(), 1.50.s()),
        (305, 16, 1.35.s(), 1.80.s()),
    ] {
        s.hero(pb)
            .learn(Ab::ONSLAUGHT, 1)
            .at(ARENA_WEST)
            .stop()
            .refresh_hero(true, true);
        s.hero(foe)
            .at(arena_east(450))
            .stop()
            .dispel(true, false)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(pb)
            .cast_on(Ab::ONSLAUGHT, arena_east(1050))
            .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
        // Disarmed & Phased during windup; CD started on cast (full charge at 1.75s).
        s.observe(pb).disarmed.assert_true();
        s.observe(pb).phased.assert_true();
        s.observe(pb)
            .ability(Ab::ONSLAUGHT)
            .cooldown
            .assert_in(Interval::data(
                "Onslaught CD started on cast",
                ((cd_s - 1) as u64).s()..=(cd_s as u64).s(),
            ));
        s.advance(1.75.s());
        s.hero(pb)
            .cast(Ab::ONSLAUGHT_RELEASE)
            .until_effect(pb, Ef::ONSLAUGHT_RUSH);
        // Rush suppresses walking speed to 0.001 floor.
        s.observe(pb)
            .move_speed
            .assert_eq(Fixed::from_ratio(1, 1000));
        s.wait_status(foe, StatusFlags::STUNNED);
        // Stop cancels Onslaught rush immediately.
        s.hero(pb).stop();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ONSLAUGHT)
            .assert_in(Interval::data(
                "Onslaught full-charge Physical damage vs 3 armor",
                (exp_dmg - 4)..=(exp_dmg + 4),
            ));
        s.observe(foe).stunned.assert_true();
        s.advance(stun_still);
        s.observe(foe).stunned.assert_true();
        s.advance(stun_gone - stun_still);
        s.observe(foe).stunned.assert_false();
    }
}

#[test]
fn primal_beast_onslaught_ally_knockback_bkb_root_interrupt_and_ignores_gleipnir() {
    // - Knocks allied hero back with 0 damage and no stun.
    // - Against BKB'd enemy: deals Physical damage (~305 at R4), NO knockback, NO stun.
    // - Root disables casting Onslaught and interrupts active windup.
    // - Gleipnir (+60 AoE) does NOT widen Onslaught knockback radius (target at dy=265 misses).
    let (mut s, [pb, ally, bkb_foe, side_foe, cm]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::ONSLAUGHT, 4)
            .item("item_gungir")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::AXE).east(250).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(650)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(420, 265)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(200, -180)
            .level(6)
            .learn(Ab::FROSTBITE, 2)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1050))
        .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
    s.advance(1.75.s());
    s.hero(pb)
        .cast(Ab::ONSLAUGHT_RELEASE)
        .until_effect(pb, Ef::ONSLAUGHT_RUSH);
    s.wait_effect_end(pb, Ef::ONSLAUGHT_RUSH);

    // Ally knocked back (> 80u displaced) without damage or stun.
    s.observe_damage_since(m, ally).assert_eq(0);
    s.observe(ally).stunned.assert_false();
    s.observe(ally).pos.assert_within(
        arena_east(430),
        Interval::data(
            "Ally displaced eastward by Onslaught knockback",
            fx(0)..=fx(160),
        ),
    );

    // BKB'd foe NOT displaced and NOT stunned, yet took R4 Physical damage (~305).
    s.observe(bkb_foe).pos.assert_eq(arena_east(650));
    s.observe(bkb_foe).stunned.assert_false();
    s.observe_damage_since(m, bkb_foe)
        .by_ability(Ab::ONSLAUGHT)
        .assert_in(Interval::data(
            "R4 Onslaught Physical dmg pierces BKB = 305",
            298..=312,
        ));

    // Gleipnir did NOT widen Onslaught knockback radius to hit side_foe at dy=265.
    s.observe_damage_since(m, side_foe).assert_eq(0);

    // Root interrupts active Onslaught windup and blocks recasting while rooted.
    s.hero(pb).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1050))
        .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
    s.hero(cm).cast_on(Ab::FROSTBITE, pb).until_cast();
    s.advance(100.ms());
    s.observe(pb).rooted.assert_true();
    s.observe(pb)
        .has_effect(Ef::ONSLAUGHT_WINDUP)
        .assert_false();
    s.hero(pb)
        .try_cast_on(Ab::ONSLAUGHT, arena_east(1050))
        .allow_rejected();
    s.advance(200.ms());
    s.observe(pb)
        .has_effect(Ef::ONSLAUGHT_WINDUP)
        .assert_false();
}

#[test]
fn primal_beast_onslaught_interrupts_enemy_tp_scroll() {
    // Live Dota 7029: Onslaught knockback + stun cancels an enemy channeling Town Portal Scroll.
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::ONSLAUGHT, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([ItemId::TOWN_PORTAL_SCROLL, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(foe).refresh_hero(true, true);
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1050))
        .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
    s.advance(0.6.s());
    // Enemy starts channeling TP Scroll toward Dire fountain (3s channel).
    s.hero(foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, Vec2::from_ints(15_000, 15_000));
    s.advance(0.2.s());
    s.hero(pb)
        .cast(Ab::ONSLAUGHT_RELEASE)
        .until_effect(pb, Ef::ONSLAUGHT_RUSH);
    s.wait_status(foe, StatusFlags::STUNNED);
    s.observe(foe).stunned.assert_true();
    // Wait past TP channel end: foe must still be near the arena (TP was cancelled!).
    s.advance(3.2.s());
    s.observe(foe).pos.assert_within(
        arena_east(550),
        Interval::data(
            "TP Scroll cancelled by Onslaught — foe remains in arena",
            fx(0)..=fx(300),
        ),
    );
}
