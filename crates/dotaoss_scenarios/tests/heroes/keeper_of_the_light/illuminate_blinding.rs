//! Illuminate (Q), Illuminate End, Spirit Form ghost heal, and Blinding Light (W) tests for KotL.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{fx, kotl_vs};

#[test]
fn kotl_illuminate_rank_sweep_l10l_l25l_kaya_bkb_and_aoe() {
    // Illuminate (Q): mana 100/125/150/175, CD 13s (-2s L10L `TalentSlot::of::<0>()` = 11s), max channel 3.0s,
    // total damage 185/290/395/500 (+175 L25L `TalentSlot::of::<6>()` = 675), radius 400 (+60 Gleipnir -> 460).
    // L1 Sven MR = 27.0% (0.73x); Kaya (+6%): 0.7738x; BKB (+60% MR): 0.292x (0.30952x w/ Kaya).
    let (mut s, [kotl, foe]) = kotl_vs(HeroId::SVEN, 450, 25, &[]);
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_black_king_bar");

    let ranks: [(i32, i32, i32); 4] = [
        (100, 134, 136), // 185 * 0.73 = 135.05
        (125, 211, 213), // 290 * 0.73 = 211.7
        (150, 287, 290), // 395 * 0.73 = 288.35
        (175, 364, 366), // 500 * 0.73 = 365.0
    ];
    for (mana_cost, dmg_lo, dmg_hi) in ranks {
        s.hero(kotl)
            .learn(Ab::ILLUMINATE, 1)
            .refresh_hero(true, true);
        s.set_mana(kotl, 400);
        let m = s.checkpoint();
        s.hero(kotl)
            .cast_on(Ab::ILLUMINATE, arena_east(450))
            .until_cast();
        s.observe(kotl).mana.assert_in(Interval::data(
            "Illuminate mana cost",
            (400 - mana_cost - 2)..=(400 - mana_cost + 5),
        ));
        s.advance(4.s()); // 3.0s full channel + ~0.5s wave travel
        // CD started at cast (13s - 4s = ~9s remaining).
        s.observe(kotl)
            .ability(Ab::ILLUMINATE)
            .cooldown
            .assert_in(Interval::data(
                "Illuminate CD after 4s (~9s left)",
                8600.ms()..=9400.ms(),
            ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ILLUMINATE)
            .assert_in(Interval::data(
                "Full channel Illuminate damage",
                dmg_lo..=dmg_hi,
            ));
    }

    // L10L (-2s CD -> 11s -> ~7s left after 4s) + L25L (+175 dmg -> 675) + Kaya (+6%): 522.32!
    s.hero(kotl)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<6>())
        .item("item_kaya")
        .refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(450))
        .until_cast();
    s.advance(4.s());
    s.observe(kotl)
        .ability(Ab::ILLUMINATE)
        .cooldown
        .assert_in(Interval::data(
            "L10L Illuminate CD after 4s (~7s left)",
            6600.ms()..=7400.ms(),
        ));
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::ILLUMINATE)
        .assert_in(Interval::data(
            "R4 + L25L + Kaya: 675*1.06*0.73 = 522.3",
            521..=524,
        ));

    // BKB takes 60%-MR Magical wave damage: 675 * 1.06 * 0.292 = 208.93!
    s.hero(kotl).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(450))
        .until_cast();
    s.advance(4.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::ILLUMINATE)
        .assert_in(Interval::data(
            "Illuminate vs BKB: 675*1.06*0.292 = 208.9",
            207..=211,
        ));

    // Gleipnir (+60 AoE) widens radius 400 -> 460 (+24 hull = 484): foe at offset(450, -445) is hit!
    s.advance(5.5.s()); // finish BKB (total 9.5s)
    s.hero(kotl).item("item_gungir").refresh_hero(true, true);
    s.hero(foe).at(arena_offset(450, -445)).hold();
    let m_aoe = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(450))
        .until_cast();
    s.advance(4.s());
    s.observe_damage_since(m_aoe, foe)
        .by_ability(Ab::ILLUMINATE)
        .assert_in(Interval::data(
            "Gleipnir-widened Illuminate hits at 445u",
            521..=524,
        ));
}

#[test]
fn kotl_illuminate_cooldown_visible_immediately_while_channeling() {
    // Live Dota 7029 PASS: immediately after starting Illuminate channel, `keeper_of_the_light_illuminate`
    // reports its active 13s cooldown (~12.9s), and remains on cooldown after early release (~11.5s).
    // dotaoss FAIL: reports 0ns on `Ab::ILLUMINATE` while channeling (only starts showing CD after release).
    // In-test control (passes both): after releasing via `ILLUMINATE_END`, cooldown is ~11.5s.
    let (mut s, [kotl, _]) = kotl_vs(HeroId::SVEN, 450, 10, &[(Ab::ILLUMINATE, 4)]);
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(450))
        .until_cast();
    s.observe(kotl)
        .ability(Ab::ILLUMINATE)
        .cooldown
        .assert_in(Interval::data(
            "Illuminate CD active immediately on cast (13s)",
            12700.ms()..=13050.ms(),
        ));
    s.advance(1.5.s());
    s.hero(kotl).cast(Ab::ILLUMINATE_END);
    s.advance(100.ms());
    // Control (passes both): cooldown after release is ~11.4s.
    s.observe(kotl)
        .ability(Ab::ILLUMINATE)
        .cooldown
        .assert_in(Interval::data(
            "Control: Illuminate CD after 1.5s release (~11.4s)",
            11000.ms()..=11800.ms(),
        ));
}

#[test]
fn kotl_illuminate_partial_channel_early_release_matches_dota() {
    // R4 Illuminate (500 total, 3.0s channel) on L1 Sven (0.73 magic multiplier), released via ILLUMINATE_END.
    // Live Dota 7029 (four runs, target at 450u and at 1300u alike): 0.5s -> 102, 1.0s -> 159,
    // 1.5s -> 219..224, 2.5s -> 341, full -> 365, i.e. about a 0.32s head start on a linear charge.
    // One 30 Hz frame of channel is 500 * 0.73 / 90 = 4.1 damage, and the
    // release lands within a frame of the order, so each window is the Dota value +- 5.
    let (mut s, [kotl, foe]) = kotl_vs(HeroId::SVEN, 450, 10, &[(Ab::ILLUMINATE, 4)]);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);

    // Control: full 3.0s channel = 500 * 0.73 = 365 in both engines.
    let m_full = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(450))
        .until_cast();
    s.advance(4.s());
    s.observe_damage_since(m_full, foe)
        .by_ability(Ab::ILLUMINATE)
        .assert_in(Interval::data(
            "Control full 3.0s Illuminate = 500 * 0.73 = 365",
            364..=366,
        ));

    for (hold_ms, low, high, what) in [
        (500u64, 97, 107, "0.5s release in Dota 7029 = 102"),
        (1500, 217, 227, "1.5s release in Dota 7029 = 219..224"),
        (2500, 336, 346, "2.5s release in Dota 7029 = 341"),
    ] {
        s.hero(kotl).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(kotl)
            .cast_on(Ab::ILLUMINATE, arena_east(450))
            .until_cast();
        s.advance(hold_ms.ms());
        s.hero(kotl).cast(Ab::ILLUMINATE_END);
        s.advance(1.5.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ILLUMINATE)
            .assert_in(Interval::data(what, low..=high));
    }
}

#[test]
fn kotl_spirit_form_ghost_illuminate_heal_shard_l25l_locket_and_skadi() {
    // Spirit Form ghost Illuminate:
    // - Non-channeling (KotL walks away immediately after cast).
    // - Heals allied creep & hero for 60% of damage (300 at R4; +40% Shard -> 100%; +175 L25L -> 675).
    // - Holy Locket (+10% heal amp) -> 675 * 1.10 = 742.5.
    // - Skadi (-50% restoration reduction) probe on allied hero heal!
    let (mut s, [kotl, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(25)
            .skills(&[(Ab::ILLUMINATE, 4), (Ab::SPIRIT_FORM, 3)]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .east(300)
            .item("item_soul_booster")
            .item("item_soul_booster")
            .item("item_soul_booster"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(650)
            .item(ItemId::HEART)
            .item("item_skadi"),
    ])
    .passive()
    .build();

    s.hero(kotl)
        .cast(Ab::SPIRIT_FORM)
        .until_effect(kotl, Ef::SPIRIT_FORM);

    // 1. Base R4 ghost heal = 60% of 500 = 300 on allied creep & hero; KotL moves west while ghost charges.
    s.set_hp(ally, 400);
    let ally_creep = s.spawn_demo_melee_creep(kotl, Team::Radiant, arena_offset(300, 100));
    s.unit(ally_creep)
        .root_self(15.s())
        .hold()
        .at(arena_offset(300, 100));
    s.set_hp(ally_creep, 100);
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(650))
        .until_cast();
    s.hero(kotl).move_to(arena_east(-250));
    s.advance(1.s());
    s.observe(kotl).pos.assert_outside(ARENA_WEST, fx(150));
    s.hero(kotl).stop();
    s.advance(3.s());
    s.observe(ally_creep).hp.assert_in(Interval::data(
        "R4 ghost heals allied creep +300 (100 -> ~402)",
        398..=406,
    ));
    // Ally L1 Sven regen = 2.65/s * 4s = ~10.6 + 300 heal -> ~710!
    s.observe(ally).hp.assert_in(Interval::data(
        "R4 ghost heals allied hero +300 (400 -> ~711)",
        704..=718,
    ));

    // 2. L25L (+175 -> 675) + Shard (100% heal -> 675) + Holy Locket (+10% -> 742.5):
    s.hero(kotl)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<6>())
        .shard()
        .item("item_holy_locket")
        .refresh_hero(true, true);
    s.set_hp(ally, 400);
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(650))
        .until_cast();
    s.advance(3.8.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "L25L+Shard+Locket heal 742.5 + ~10 regen (400 -> ~1152)",
        1142..=1164,
    ));

    // 3. Eye of Skadi (-50% restoration reduction) applied BEFORE wave arrives at t=3.0s halves heal!
    s.hero(kotl).refresh_hero(true, true);
    s.set_hp(ally, 400);
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(650))
        .until_cast();
    s.advance(1.2.s());
    s.hero(foe).attack(ally).until_hit_on(ally);
    s.hero(foe).stop();
    s.advance(2.4.s());
    // Skadi debuff lasts 3.0s (active ~2.0s..5.0s, covering release at 3.0s).
    // Without Skadi: 400 - ~70 attack + 742.5 + ~8 = ~1080. With Skadi (-50%): ~400 - ~70 + 371.25 + ~4 = ~705!
    s.observe(ally).hp.assert_in(Interval::data(
        "Skadi halves Spirit Form Illuminate heal (~670..740 vs ~1080)",
        665..=745,
    ));
}

#[test]
fn kotl_spirit_form_ghost_releases_immediately_on_owner_death() {
    // Live Dota 7029: when KotL dies 1.5s into a Spirit Form Ghost Illuminate (675 max),
    // the ghost releases immediately for partial charge (~284 dmg on Skadi Lion, ~61% of full).
    // In-test control (passes both): when KotL survives the full 3.0s, Lion takes full 464..=472 dmg.
    let (mut s, [kotl, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(25)
            .skills(&[(Ab::ILLUMINATE, 4), (Ab::SPIRIT_FORM, 3)])
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(550)
            .item(ItemId::HEART)
            .item("item_skadi"),
    ])
    .passive()
    .build();

    s.hero(kotl)
        .cast(Ab::SPIRIT_FORM)
        .until_effect(kotl, Ef::SPIRIT_FORM);

    // Control: alive for full 3.0s -> full 675 damage (~464..=472 on Skadi Lion).
    let m_full = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(550))
        .until_cast();
    s.advance(4.s());
    s.observe_damage_since(m_full, foe)
        .by_ability(Ab::ILLUMINATE)
        .assert_in(Interval::data(
            "Control alive 3.0s ghost deals full ~465",
            460..=476,
        ));

    // Die at 1.5s into ghost charge: live Dota 7029 releases immediately (~284 dmg).
    s.hero(kotl).refresh_hero(true, true);
    let m_dead = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(550))
        .until_cast();
    s.advance(1.5.s());
    s.hero(kotl).suicide();
    s.wait_death(kotl);
    s.advance(2.5.s());
    s.observe_damage_since(m_dead, foe)
        .by_ability(Ab::ILLUMINATE)
        .assert_in(Interval::data(
            "Ghost releases on KotL death at 1.5s = 284 (+- 1 frame of 464 / 90 = 5.2)",
            279..=289,
        ));
}

#[test]
fn kotl_blinding_light_rank_sweep_l15l_dispel_bkb_and_aoe() {
    // Blinding Light (W): mana 120/130/140/150, CD 24/21/18/15, range 500/575/650/725,
    // radius 425/450/475/500 (+60 Gleipnir), dmg 90/140/190/240 (+90 L15L `TalentSlot::of::<2>()` = 330),
    // blind 45% (+40% L10R `TalentSlot::of::<1>()` = 85%) for 4.0s (Basic dispellable).
    // BKB takes 60%-MR Magical damage with NO knockback (blind modifier placed dormant).
    let (mut s, [kotl, foe]) = kotl_vs(HeroId::SVEN, 400, 20, &[]);
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::LOTUS_ORB)
        .item("item_black_king_bar");

    let ranks: [(i32, u64, i32, i32); 4] = [
        (120, 24, 65, 67),   // 90 * 0.73 = 65.7
        (130, 21, 101, 103), // 140 * 0.73 = 102.2
        (140, 18, 138, 140), // 190 * 0.73 = 138.7
        (150, 15, 174, 176), // 240 * 0.73 = 175.2
    ];
    for (mana_cost, cd_s, dmg_lo, dmg_hi) in ranks {
        s.hero(kotl)
            .learn(Ab::BLINDING_LIGHT, 1)
            .refresh_hero(true, true);
        s.hero(foe).at(arena_east(400)).hold();
        s.set_mana(kotl, 400);
        let m = s.checkpoint();
        s.hero(kotl)
            .cast_on(Ab::BLINDING_LIGHT, arena_east(300))
            .until_cast();
        s.observe(kotl).mana.assert_in(Interval::data(
            "Blinding Light mana cost",
            (400 - mana_cost - 2)..=(400 - mana_cost + 6),
        ));
        s.observe(kotl)
            .ability(Ab::BLINDING_LIGHT)
            .cooldown
            .assert_in(Interval::data(
                "Blinding Light CD",
                (cd_s * 1000 - 250).ms()..=(cd_s * 1000 + 50).ms(),
            ));
        s.advance(100.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::BLINDING_LIGHT)
            .assert_in(Interval::data("Blinding Light damage", dmg_lo..=dmg_hi));
        s.observe(foe).has_effect(Ef::BLINDING_LIGHT).assert_true();
        s.advance(700.ms());
    }

    // Blind duration = 4.0s (still active at +3.5s, gone by +4.3s).
    s.advance(2.7.s());
    s.observe(foe).has_effect(Ef::BLINDING_LIGHT).assert_true();
    s.advance(800.ms());
    s.observe(foe).has_effect(Ef::BLINDING_LIGHT).assert_false();

    // L15L (`TalentSlot::of::<2>()` +90 dmg -> 330 * 0.73 = 240.9) + Basic dispel by Lotus Orb.
    s.hero(kotl)
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).hold();
    let m_tal = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(300))
        .until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::BLINDING_LIGHT)
        .assert_in(Interval::data(
            "R4 + L15L Blinding Light 330*0.73 = 240.9",
            240..=242,
        ));
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe).has_effect(Ef::BLINDING_LIGHT).assert_false();

    // BKB takes 60%-MR Magical damage (330 * 0.292 = 96.36) with NO knockback (blind debuff dormant).
    s.hero(kotl).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(400))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    let m_bkb = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(300))
        .until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::BLINDING_LIGHT)
        .assert_in(Interval::data(
            "Blinding Light vs BKB: 330*0.292 = 96.36",
            95..=98,
        ));
    s.observe(foe).pos.assert_within(
        arena_east(400),
        Interval::data("BKB not knocked back", fx(0)..=fx(5)),
    );

    // Wait 9.0s so 9s BKB expires, then verify Gleipnir (+60 AoE) widens R4 radius 500 -> 560 (+24 hull = 584)!
    s.advance(9.s());
    s.hero(kotl).item("item_gungir").refresh_hero(true, true);
    s.hero(foe).at(arena_east(850)).hold();
    let m_aoe = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(300))
        .until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_aoe, foe)
        .by_ability(Ab::BLINDING_LIGHT)
        .assert_in(Interval::data(
            "Gleipnir-widened Blinding Light hits at 550u",
            240..=242,
        ));
}

#[test]
fn kotl_blinding_light_knockback_distance_and_l10r_blind() {
    // Center at east(300), foe at east(400) (100u east of center, R4 radius 500):
    // pushes 400u to the edge at east(800) in both Dota 7029 and dotaoss!
    let (mut s, [kotl, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(15)
            .skills(&[(Ab::BLINDING_LIGHT, 4)])
            .talent(TalentSlot::of::<1>())
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(400)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(300))
        .until_cast();
    s.advance(800.ms());
    s.observe(foe).has_effect(Ef::BLINDING_LIGHT).assert_true();
    s.observe(foe).pos.assert_within(
        arena_east(800),
        Interval::data("R4 Blinding Light pushes 400u to east(800)", fx(0)..=fx(20)),
    );
}

/// The push leaves its victim free to act: live's `modifier_blinding_light_knockback` phases him and
/// does not stun him.
#[test]
#[ignore = "pv3 RED: Blinding Light stuns whom it pushes: 0.3 s into the push live reads stunned false, dotaoss true"]
fn blinding_light_pushes_without_a_stun() {
    let (mut s, [kotl, pudge]) = kotl_vs(HeroId::PUDGE, 400, 10, &[(Ab::BLINDING_LIGHT, 4)]);
    s.advance(300.ms());
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(300))
        .until_cast();
    s.advance(300.ms());
    // Control: he is on his way, 22 units a tick.
    s.observe(pudge).pos.assert_within(
        arena_east(600),
        Interval::data("9 ticks of 22, two either way", fx(0)..=fx(45)),
    );
    s.observe(pudge).stunned.assert_false();
}
