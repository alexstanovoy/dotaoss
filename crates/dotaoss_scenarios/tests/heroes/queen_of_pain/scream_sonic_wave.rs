//! Scream of Pain (E) ranks, L20R, Gleipnir, self-reflect (non-lethal, BKB probe, 2 heroes), and Sonic Wave (R) ranks, Pure pierces BKB, knockback/phased/Gleipnir/Refresher/TP Scroll probe (build 7029).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item};

use super::fx;

#[test]
fn scream_of_pain_ranks_mana_cd_l20r_gleipnir_self_reflect_non_lethal_and_bkb_probe() {
    // Build 7029: mana 120, CD 7.5/7/6.5/6s, AoE 600 (+75 Gleipnir -> 675), speed 900,
    // Magical damage 90/175/260/345 (+100 L20R -> 445), hits invisible enemies, non-disjointable,
    // 25% damage_reflected_to_self (non-lethal -> survives at >= 1 HP)!
    let (mut s, [qop, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(20)
            .items([item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(650) // outside bare 600+24=624u, inside Gleipnir 675+24=699u!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. R1: 120 mana, 7.5s CD, 90 Magical (~66 on Lion), misses edge_foe at 650u!
    s.hero(qop).learn(Ab::SCREAM_OF_PAIN, 1);
    s.set_mana(qop, 300);
    let m1 = s.checkpoint();
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s.observe(qop)
        .mana
        .assert_in(Interval::data("Scream of Pain 120 mana", 179..=184));
    s.observe(qop)
        .ability(Ab::SCREAM_OF_PAIN)
        .cooldown
        .assert_in(Interval::data("Scream R1 7.5s CD", 7.s()..=7.5.s()));
    s.advance(800.ms());
    s.observe_damage_since(m1, foe)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data("Scream R1 90 Magical on Lion", 60..=72));
    s.observe_damage_since(m1, edge_foe).total().assert_eq(0);

    // 2. R4 + L20R (+100 -> 445 Magical -> ~325 on Lion) + Gleipnir (hits edge_foe at 650u!) + non-lethal self-reflect!
    s.hero(qop)
        .learn(Ab::SCREAM_OF_PAIN, 3)
        .talent("special_bonus_unique_queen_of_pain_2")
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(qop).break_passives(3.s()); // disable Succubus so non-lethal check is clean
    s.set_hp(qop, 1);
    let m4 = s.checkpoint();
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s.observe(qop)
        .ability(Ab::SCREAM_OF_PAIN)
        .cooldown
        .assert_in(Interval::data("Scream R4 6s CD", 5.5.s()..=6.s()));
    s.advance(1.s());
    s.observe(qop).alive.assert_true();
    s.observe_damage_since(m4, foe)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Scream R4+L20R 445 Magical on Lion",
            310..=345,
        ));
    s.observe_damage_since(m4, edge_foe)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Gleipnir Scream hits 650u edge_foe",
            310..=345,
        ));
    s.advance(2.5.s());

    // 3. BKB on QoP: probe Scream self-reflect damage under BKB!
    s.hero(qop).refresh_hero(true, true);
    s.hero(qop).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s.advance(1.s());
    s.observe_damage_since(m_bkb, qop)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_eq(0);
}

#[test]
fn sonic_wave_ranks_mana_cd_pure_bkb_l20l_l25l_knockback_phased_gleipnir_refresher_and_tp_probe() {
    // Build 7029: mana 250/400/550, CD 105/90/75s (-40s L20L -> 35s), cast point 0.452s,
    // Pure damage 325/455/585 (+215 L25L -> 800) over 1.4s (0.1s ticks), pierces BKB,
    // knockback 350u (+75 Gleipnir -> 425u!), phased == true, NOT stunned, Refresher double-cast stacks!
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(25)
            .items([
                item("item_refresher"),
                item("item_mystic_staff"),
                item("item_mystic_staff"),
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(25)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                item("item_black_king_bar"),
                ItemId::TOWN_PORTAL_SCROLL,
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. R1: 250 mana, 105s CD, 325 Pure through BKB, phased == true, NOT stunned, 350u knockback!
    s.hero(qop).learn(Ab::SONIC_WAVE, 1);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.set_mana(qop, 600);
    let m1 = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.observe(qop)
        .mana
        .assert_in(Interval::data("Sonic Wave R1 250 mana", 348..=360));
    s.observe(qop)
        .ability(Ab::SONIC_WAVE)
        .cooldown
        .assert_in(Interval::data("Sonic Wave R1 105s CD", 104.s()..=105.s()));
    s.advance(700.ms()); // mid knockback
    s.observe(foe).phased.assert_true();
    s.observe(foe).stunned.assert_false();
    s.advance(1.5.s()); // knockback & 1.4s Pure DoT finished!
    // 325 Pure over 14 beats (live Dota 7029 reads each 23.21 beat as 24 -> 336; dotaoss 13 x 25 = 325).
    s.observe_damage_since(m1, foe)
        .by(Ab::SONIC_WAVE)
        .assert_in(Interval::data(
            "Sonic Wave R1 325 Pure through BKB: live 336, dotaoss 325 until RED sonic_wave_deals_its_damage_in_14_beats",
            325..=336,
        ));
    s.observe(foe).pos.assert_within(
        arena_east(650),
        Interval::data("Sonic Wave 350u knockback (300->650)", fx(0)..=fx(25)),
    );

    // 2. R3 + L20L (-40s CD -> 35s) + L25L (+215 -> 800 Pure) + Refresher double-cast stacks independently (1600 Pure)!
    s.hero(foe).at(arena_east(300)).hold().set_pools(100, 100);
    s.hero(qop)
        .learn(Ab::SONIC_WAVE, 2)
        .talent("special_bonus_unique_queen_of_pain_3")
        .talent("special_bonus_unique_queen_of_pain_7")
        .refresh_hero(true, true);
    let m_dbl = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.observe(qop)
        .ability(Ab::SONIC_WAVE)
        .cooldown
        .assert_in(Interval::data("Sonic Wave R3+L20L 35s CD", 34.s()..=35.s()));
    s.advance(400.ms());
    s.hero(qop).use_item("item_refresher").until_cast();
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(400))
        .until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_dbl, foe)
        .by(Ab::SONIC_WAVE)
        .assert_in(Interval::data(
            "Refresher double Sonic Wave R3+L25L 2 x 800 Pure: live 2 x 14 x 58 = 1624, dotaoss 2 x 13 x 62 = 1612 until RED sonic_wave_deals_its_damage_in_14_beats",
            1612..=1624,
        ));

    // 3. Probe: Gleipnir (+75 AoE) widens Sonic Wave knockback_distance 350 -> 425 (300 -> 725)!
    s.hero(foe).at(arena_east(300)).hold().set_pools(100, 100);
    s.hero(qop).item("item_gungir").refresh_hero(true, true);
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.advance(2.2.s());
    s.observe(foe).pos.assert_within(
        arena_east(725),
        Interval::data("Gleipnir Sonic Wave 425u knockback probe", fx(0)..=fx(30)),
    );

    // 4. Probe: Sonic Wave knockback vs Dire TP Scroll channel (does non-stunning knockback keep TP alive?)!
    s.hero(foe)
        .at(arena_east(300))
        .hold()
        .refresh_hero(true, true);
    s.hero(qop).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_offset(3120, 10808)) // Dire Fountain (16368, 15808)
        .until_cast();
    s.advance(200.ms());
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.advance(3.2.s());
    s.observe(foe).pos.assert_outside(arena_east(300), fx(600));
}

#[test]
#[ignore = "pv3 RED: Sonic Wave deals its Pure damage in 13 beats instead of live Dota 7029's 14, so R1 reads 13 x 25 = 325 instead of 14 x ceil(325 / 14) = 336"]
fn sonic_wave_deals_its_damage_in_14_beats() {
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(6)
            .learn(Ab::SONIC_WAVE, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.advance(700.ms());
    // Control: the 1.4s knockback carries the target, phased and not stunned, in both engines.
    s.observe(foe).phased.assert_true();
    s.observe(foe).stunned.assert_false();
    s.advance(1.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(650),
        Interval::data("Sonic Wave 350u knockback (300->650)", fx(0)..=fx(25)),
    );
    // 325 Pure in 14 beats of 23.21, each read as 24 on live Dota 7029.
    s.observe_damage_since(m, foe)
        .by(Ab::SONIC_WAVE)
        .assert_in(Interval::exact(336));
}
