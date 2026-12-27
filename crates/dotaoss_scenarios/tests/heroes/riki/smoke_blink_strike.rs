//! Riki Smoke Screen and Blink Strike tests (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item,
};

use super::fx;

#[test]
fn smoke_screen_ranks_mana_cd_duration_l10r_l15l_gleipnir_bkb_dispel_and_shard() {
    let (mut s, [riki, foe, far_foe, enemy_ally, abaddon]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(15)
            .items([item("item_arcane_boots")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(690) // 440u from center east(250): outside 400+24=424, inside 450+24=474
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::RIKI)
            .at(arena_offset(450, 140))
            .level(6)
            .learn(Ab::BLINK_STRIKE, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::ABADDON)
            .at(arena_offset(680, 140)) // 452u from foe at east(250): outside 400u Smoke, inside 550u Shield
            .level(6)
            .learn(Ab::APHOTIC_SHIELD, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Lion L1 armor: 3.0.
    s.observe(foe).armor.assert_eq(fx(3));

    // R1..R4 mana (75) and CD (16/15/14/13s).
    for (cd_lo, cd_hi) in [(15.2, 16.0), (14.2, 15.0), (13.2, 14.0), (12.2, 13.0)] {
        s.hero(riki)
            .learn(Ab::SMOKE_SCREEN, 1)
            .refresh_hero(true, true);
        s.set_mana(riki, 300);
        s.hero(riki)
            .cast_on(Ab::SMOKE_SCREEN, arena_east(-250))
            .until_cast();
        s.observe(riki).mana.assert_in(Interval::data(
            "Smoke Screen mana 75 (300-75=225)",
            223..=228,
        ));
        s.observe(riki)
            .ability(Ab::SMOKE_SCREEN)
            .cooldown
            .assert_in(Interval::data(
                "Smoke Screen rank CD",
                cd_lo.s()..=cd_hi.s(),
            ));
    }

    // Cast R4 Smoke Screen at east(250): silences foe (inside 400u), misses far_foe (440u), no armor drop bare.
    s.hero(riki).refresh_hero(true, true);
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, arena_east(250))
        .until_cast();
    s.advance(400.ms());
    s.observe(foe).silenced.assert_true();
    s.observe(foe)
        .has_effect(Ef::RIKI_SMOKE_SCREEN)
        .assert_true();
    s.observe(far_foe).silenced.assert_false();
    s.observe(foe).armor.assert_eq(fx(3));

    // Undispellable aura: Aphotic Shield Strong Dispel does NOT clear silence while inside cloud.
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.advance(150.ms());
    s.observe(foe).silenced.assert_true();

    // Wait for R4 6.0s duration + 0.5s linger to expire: still silenced at ~5.2s, cleared by ~7.7s.
    s.advance(4.5.s());
    s.observe(foe).silenced.assert_true();
    s.advance(2.5.s());
    s.observe(foe).silenced.assert_false();

    // L10R (+50 radius -> 450) hits far_foe at 440u; L15L (-3s CD -> 10s).
    s.hero(riki)
        .talent("special_bonus_unique_riki_7")
        .talent("special_bonus_unique_riki_3")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, arena_east(250))
        .until_cast();
    s.observe(riki)
        .ability(Ab::SMOKE_SCREEN)
        .cooldown
        .assert_in(Interval::data(
            "L15L Smoke Screen 10s CD",
            9.3.s()..=10.1.s(),
        ));
    s.advance(400.ms());
    s.observe(far_foe).silenced.assert_true();

    // Wait cloud off, then Gleipnir widens 450 -> 525 (hits far_foe moved to 510u from center east(250)).
    s.advance(7.0.s());
    s.observe(far_foe).silenced.assert_false();
    s.hero(far_foe).at(arena_east(760)).hold(); // 510u from east(250)
    s.hero(riki)
        .item(item("item_gungir"))
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, arena_east(250))
        .until_cast();
    s.advance(400.ms());
    s.observe(far_foe).silenced.assert_true();
    s.advance(7.0.s());

    // Shard: -5 armor reduction (3 - 5 = -2) AND blocks enemy's ally from targeting foe!
    s.hero(riki).shard().refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, arena_east(250))
        .until_cast();
    s.advance(400.ms());
    s.observe(foe).silenced.assert_true();
    s.observe(foe).armor.assert_eq(fx(-2));

    // Negative control: enemy_ally cannot Blink Strike onto foe inside Shard Smoke Screen.
    s.hero(enemy_ally)
        .try_cast_on(Ab::BLINK_STRIKE, foe)
        .allow_rejected();
    s.advance(500.ms());
    s.observe(enemy_ally)
        .ability(Ab::BLINK_STRIKE)
        .cooldown
        .assert_eq(0.s());
    s.observe(enemy_ally).pos.assert_within(
        arena_offset(450, 140),
        Interval::data("Enemy ally did not blink into Shard Smoke", fx(0)..=fx(20)),
    );

    // BKB blocks Smoke Screen silence AND Shard -5 armor.
    s.hero(foe)
        .use_item(item("item_black_king_bar"))
        .until_cast();
    s.advance(400.ms());
    s.observe(foe).silenced.assert_false();
    s.observe(foe).armor.assert_eq(fx(3));
}

#[test]
fn blink_strike_ranks_mana_cd_range_l20l_l25l_aether_root_bkb_ethereal_linkens_lotus_and_ally() {
    let (mut s, [riki, foe, ally, rooter]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(25)
            .skills(&[(Ab::BLINK_STRIKE, 1), (Ab::CLOAK_AND_DAGGER, 3)])
            .items([item("item_arcane_boots")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                item("item_black_king_bar"),
                item("item_ghost"),
                ItemId::LINKENS_SPHERE,
                ItemId::LOTUS_ORB,
            ])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .at(arena_offset(200, 180))
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(200, -180))
            .level(6)
            .learn(Ab::FROSTBITE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(foe).at(arena_east(500)).move_to(arena_east(660));
    s.advance(250.ms());
    s.hero(foe).at(arena_east(500)).hold();

    // Linken's Sphere blocks Blink Strike: no blink, no damage, consumes Linken's.
    let m_lk = s.checkpoint();
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, foe).until_cast();
    s.advance(250.ms());
    s.observe(riki).pos.assert_within(
        ARENA_WEST,
        Interval::data("Linken's blocked Blink Strike", fx(0)..=fx(20)),
    );
    s.observe_damage_since(m_lk, foe).total().assert_eq(0);

    // Move Linken's to backpack so subsequent casts land cleanly.
    s.hero(foe)
        .move_item_to(ItemId::LINKENS_SPHERE, ItemSlot::of::<6>());
    s.advance(100.ms());

    // R1..R4 mana (50/55/60/65), CD (13/10/7/4s), bonus damage (25/35/45/55) + lands behind foe + slow.
    // Note: Lion wears Lotus Orb (+10 armor) + Ghost (+5 AGI) => ~13.33 armor (~0.556 physical mult).
    for (idx, mana, cd_lo, cd_hi) in [
        (0, 50, 12.2, 13.0),
        (1, 55, 9.2, 10.0),
        (2, 60, 6.2, 7.0),
        (3, 65, 3.2, 4.0),
    ] {
        if idx > 0 {
            s.hero(riki).learn(Ab::BLINK_STRIKE, 1);
        }
        s.hero(riki).at(ARENA_WEST).hold().refresh_hero(true, true);
        s.set_mana(riki, 300);
        s.hero(foe).set_pools(100, 100);
        let m = s.checkpoint();
        s.hero(riki).cast_on(Ab::BLINK_STRIKE, foe).until_cast();
        s.hero(riki).hold();
        s.advance(200.ms());
        s.observe(riki).mana.assert_in(Interval::data(
            "Blink Strike mana",
            (300 - mana - 2)..=(300 - mana + 3),
        ));
        s.observe(riki)
            .ability(Ab::BLINK_STRIKE)
            .cooldown
            .assert_in(Interval::data(
                "Blink Strike rank CD",
                cd_lo.s()..=cd_hi.s(),
            ));
        // Lands ~55u behind East-facing foe (east(445)).
        s.observe(riki).pos.assert_within(
            arena_east(445),
            Interval::data("Blink Strike lands behind foe", fx(0)..=fx(40)),
        );
        s.observe(foe)
            .has_effect(Ef::RIKI_BLINKSTRIKE_SLOW)
            .assert_true();
        s.observe_damage_since(m, foe)
            .total()
            .assert_in(Interval::data(
                "Blink Strike attack + bonus + Backstab vs 13.3 armor Lion",
                145..=200,
            ));
        s.advance(1.0.s());
    }

    // Root (Frostbite) disables Blink Strike.
    s.hero(riki).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(rooter).cast_on(Ab::FROSTBITE, riki).until_cast();
    s.wait_effect(riki, Ef::FROSTBITE);
    s.observe(riki).rooted.assert_true();
    s.hero(riki)
        .try_cast_on(Ab::BLINK_STRIKE, foe)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(riki)
        .ability(Ab::BLINK_STRIKE)
        .cooldown
        .assert_eq(0.s());
    s.wait_effect_end(riki, Ef::FROSTBITE);

    // BKB: Blink Strike pierces BKB (blinks & deals physical damage + Backstab); probe slow under BKB!
    s.hero(riki).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(foe)
        .use_item(item("item_black_king_bar"))
        .until_cast();
    let m_bkb = s.checkpoint();
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, foe).until_cast();
    s.hero(riki).hold();
    s.advance(200.ms());
    s.observe_damage_since(m_bkb, foe)
        .total()
        .assert_in(Interval::data(
            "Blink Strike pierces BKB vs 13.3 armor Lion",
            160..=205,
        ));
    s.observe(foe)
        .has_effect(Ef::RIKI_BLINKSTRIKE_SLOW)
        .assert_true();
    s.advance(9.2.s());

    // Ethereal (Ghost Scepter): Blink Strike still blinks behind & slows, 0 physical attack damage!
    s.hero(riki).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(foe).use_item(item("item_ghost")).until_cast();
    let m_eth = s.checkpoint();
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, foe).until_cast();
    s.hero(riki).hold();
    s.advance(200.ms());
    s.observe(riki).pos.assert_within(
        arena_east(445),
        Interval::data("Blink Strike still blinks on Ethereal", fx(0)..=fx(40)),
    );
    s.observe_damage_since(m_eth, foe).total().assert_eq(0);
    s.wait_effect_end(foe, Ef::GHOST_FORM);

    // Lotus Orb reflects Blink Strike back onto Riki!
    s.hero(riki).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_lot = s.checkpoint();
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, foe).until_cast();
    s.hero(riki).hold();
    s.advance(250.ms());
    s.observe(riki)
        .has_effect(Ef::RIKI_BLINKSTRIKE_SLOW)
        .assert_true();
    s.observe_damage_since(m_lot, riki)
        .total()
        .assert_in(Interval::data("Reflected Blink Strike hits Riki", 30..=150));
    s.advance(6.2.s());

    // Ally jump: 0 damage to ally and preserves Cloak and Dagger invisibility.
    s.hero(riki).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(2.5.s());
    s.observe(riki).invisible.assert_true();
    let m_ally = s.checkpoint();
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, ally).until_cast();
    s.hero(riki).hold();
    s.advance(200.ms());
    s.observe_damage_since(m_ally, ally).total().assert_eq(0);
    s.observe(riki).invisible.assert_true();

    // L20L (-1s CD -> 3s) + L25L (+500 range -> 1400) + Aether Lens (+225 -> 1625): cast at 1550u!
    s.hero(riki)
        .at(ARENA_WEST)
        .hold()
        .talent("special_bonus_unique_riki_5")
        .talent("special_bonus_unique_riki_9")
        .item(item("item_aether_lens"))
        .refresh_hero(true, true);
    s.hero(ally).at(arena_east(1550)).hold();
    s.advance(100.ms());
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, ally).until_cast();
    s.hero(riki).hold();
    s.advance(200.ms());
    s.observe(riki).pos.assert_within(
        arena_east(1550),
        Interval::data("L25L+Aether Blink Strike reaches 1550u", fx(0)..=fx(100)),
    );
    s.observe(riki)
        .ability(Ab::BLINK_STRIKE)
        .cooldown
        .assert_in(Interval::data("L20L Blink Strike 3s CD", 2.3.s()..=3.1.s()));
}

/// Live 7029 renews the cloud's hold every tick for 0.05 s: a foe that leaves can cast again
/// within 0.1 s.
#[test]
#[ignore = "pv3 RED: Smoke Screen holds on to a foe that left it: 0.2 s after leaving live is not silenced, dotaoss is (for 0.5 s)"]
fn smoke_screen_lets_go_of_a_foe_that_leaves_the_cloud() {
    let (mut s, [riki, foe]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(10)
            .learn(Ab::SMOKE_SCREEN, 4)
            .passive(),
        Seat::dire(HeroId::LION).east(300).passive(),
    ])
    .build();
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, arena_east(300))
        .until_cast();
    s.advance(1.s());
    s.observe(foe).silenced.assert_true();
    s.hero(foe).at(arena_east(1300));
    s.advance(200.ms());
    s.observe(foe).silenced.assert_false();
}
