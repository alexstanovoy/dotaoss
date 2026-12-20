//! Omnislash (R) ranks, mana/CD/duration, L15R/L25R talents, invuln, Basic Dispel, BKB, Ethereal/Invis early end, Linken's, Lotus, grace period, AoE cap (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_offset, item};

#[test]
fn omnislash_rank_sweep_mana_cd_duration_l15r_l25r_invuln_bkb_and_basic_dispel() {
    // Build 7029: mana 200/275/350, CD 120s (-15s L15R -> 105s), duration 3.0/3.25/3.5s (+1.0s L25R -> 4.5s),
    // invulnerable, Basic Dispel on cast start, pierces BKB, refuses Blade Fury & TP Scroll while active,
    // allows Healing Ward & Phase Boots!
    let (mut s, [j, cm, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(25)
            .skills(&[(Ab::BLADE_FURY, 1), (Ab::HEALING_WARD, 1)])
            .items([ItemId::PHASE_BOOTS, ItemId::TOWN_PORTAL_SCROLL])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(0, 600)) // > 425u Omnislash jump radius
            .level(7)
            .skills(&[(Ab::CRYSTAL_NOVA, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                item("item_black_king_bar"),
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Rank 1: 200 mana, 120s CD, 3.0s duration, Basic Dispel clears Crystal Nova, invulnerable, refuses Blade Fury!
    s.hero(j).learn(Ab::OMNISLASH, 1).refresh_hero(true, true);
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_effect(j, Ef::CRYSTAL_NOVA);
    s.set_mana(j, 400);
    let m1 = s.checkpoint();
    s.hero(j)
        .cast_on(Ab::OMNISLASH, foe)
        .until_effect(j, Ef::OMNISLASH);
    s.observe(j)
        .mana
        .assert_in(Interval::data("Omnislash R1 200 mana", 198..=205));
    s.observe(j)
        .ability(Ab::OMNISLASH)
        .cooldown
        .assert_in(Interval::data("Omnislash 120s CD", 119.3.s()..=120.s()));
    s.observe(j).has_effect(Ef::CRYSTAL_NOVA).assert_false();
    s.observe(j).invulnerable.assert_true();
    s.hero(j).try_cast(Ab::BLADE_FURY).expect_any_rejected();
    s.hero(j).use_item(ItemId::PHASE_BOOTS).until_cast();

    // Timeline: still active at 2.6s, ended by 3.4s, dealt heavy physical slash damage!
    s.advance(2.6.s());
    s.observe(j).has_effect(Ef::OMNISLASH).assert_true();
    s.advance(800.ms());
    s.observe(j).has_effect(Ef::OMNISLASH).assert_false();
    s.observe_damage_since(m1, foe)
        .total()
        .assert_in(Interval::data(
            "Omnislash R1 3.0s total slash damage",
            800..=2600,
        ));

    // Rank 3 + L15R (-15s CD -> 105s) + L25R (+1.0s -> 4.5s) against BKB foe!
    s.hero(j)
        .at(ARENA_WEST)
        .hold()
        .learn(Ab::OMNISLASH, 2)
        .talent("special_bonus_unique_juggernaut_omnislash_cooldown")
        .talent("special_bonus_unique_juggernaut_omnislash_duration")
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.set_mana(j, 400);
    let m3 = s.checkpoint();
    s.hero(j)
        .cast_on(Ab::OMNISLASH, foe)
        .until_effect(j, Ef::OMNISLASH);
    s.observe(j)
        .mana
        .assert_in(Interval::data("Omnislash R3 350 mana", 48..=56));
    s.observe(j)
        .ability(Ab::OMNISLASH)
        .cooldown
        .assert_in(Interval::data(
            "Omnislash L15R 105s CD",
            104.3.s()..=105.s(),
        ));
    s.advance(4.1.s()); // > 3.5s base, < 4.5s L25R!
    s.observe(j).has_effect(Ef::OMNISLASH).assert_true();
    s.advance(800.ms());
    s.observe(j).has_effect(Ef::OMNISLASH).assert_false();
    s.observe_damage_since(m3, foe)
        .total()
        .assert_in(Interval::data(
            "Omnislash R3+L25R 4.5s damage through BKB",
            1400..=4500,
        ));
}

#[test]
fn omnislash_linkens_invis_early_end_and_radius_ignores_gleipnir() {
    // 1. Linken's Sphere blocks initial slash while Juggernaut STILL enters Omnislash!
    // 2. Shadow Blade (Invis) ends Omnislash early!
    // 3. omni_slash_radius (425) ignores Gleipnir (+75 AoE): does NOT jump 486u to far_foe!
    let (mut s, [j, foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(18)
            .skills(&[(Ab::OMNISLASH, 3)])
            .items([item("item_gungir")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::LINKENS_SPHERE,
                ItemId::SHADOW_BLADE,
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(800) // 550u from foe (250u); even from east hop (314u), 486u > 425+24=449u bare, < 500+24=524u Gleipnir!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Linken's blocks initial slash while Juggernaut still enters Omnislash!
    s.hero(j).cast_on(Ab::OMNISLASH, foe).until_cast();
    s.observe(j).has_effect(Ef::OMNISLASH).assert_true();
    // Wait Omnislash end, confirm far_foe at 486u took 0 damage despite Gleipnir!
    let m_rad = s.checkpoint();
    s.wait_effect_end(j, Ef::OMNISLASH);
    s.observe_damage_since(m_rad, far_foe).total().assert_eq(0);

    // 2. Shadow Blade mid-Omnislash ends Omnislash early!
    s.hero(j).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(j)
        .cast_on(Ab::OMNISLASH, foe)
        .until_effect(j, Ef::OMNISLASH);
    s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(1.2.s()); // 0.3s fade + grace -> ended early!
    s.observe(j).has_effect(Ef::OMNISLASH).assert_false();
}

#[test]
#[ignore = "pv3 RED: Omnislash ends early on Ethereal (Ghost Scepter) target instead of continuing"]
fn omnislash_continues_on_ethereal_target_instead_of_ending_early() {
    // Live Dota 7029: Ghost Scepter (Ethereal) does NOT end Omnislash early (at 1.0s into a 3.5s R3
    // Omnislash, Juggernaut STILL has modifier_juggernaut_omnislash == true), whereas Shadow Blade
    // (Invis) DOES end Omnislash early (in-test boundary control: false in both engines).
    // dotaoss: eligible_slash_targets excludes attack_immune units, ending Omnislash early on Ghost Scepter!
    let (mut s, [j, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(18)
            .skills(&[(Ab::OMNISLASH, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::GHOST_SCEPTER,
                ItemId::SHADOW_BLADE,
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: Shadow Blade (Invis) DOES end Omnislash early!
    s.hero(j)
        .cast_on(Ab::OMNISLASH, foe)
        .until_effect(j, Ef::OMNISLASH);
    s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(1.2.s());
    s.observe(j).has_effect(Ef::OMNISLASH).assert_false();
    s.advance(16.5.s()); // wait Shadow Blade 17s invis off cleanly

    // RED: Ghost Scepter (Ethereal) does NOT end Omnislash early!
    s.hero(j).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(j)
        .cast_on(Ab::OMNISLASH, foe)
        .until_effect(j, Ef::OMNISLASH);
    s.hero(foe).use_item(ItemId::GHOST_SCEPTER).until_cast();
    s.advance(1.s()); // well before 3.5s R3 duration -> STILL in Omnislash on live Dota!
    s.observe(j).has_effect(Ef::OMNISLASH).assert_true();
}

#[test]
#[ignore = "pv3 RED: Lotus Orb reflected Omnislash cancels Juggernaut's own Omnislash instead of both slashing"]
fn omnislash_lotus_orb_both_heroes_enter_omnislash() {
    // Live Dota 7029: when foe has Lotus Orb active, casting Omnislash reflects Omnislash back AND
    // BOTH foe AND Juggernaut enter modifier_juggernaut_omnislash simultaneously!
    // dotaoss: reflected Omnislash makes foe invulnerable first and cancels Juggernaut's Omnislash (false)!
    let (mut s, [j, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(18)
            .skills(&[(Ab::OMNISLASH, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::LOTUS_ORB])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: without Lotus Orb, Juggernaut enters Omnislash cleanly.
    s.hero(j)
        .cast_on(Ab::OMNISLASH, foe)
        .until_effect(j, Ef::OMNISLASH);
    s.observe(j).has_effect(Ef::OMNISLASH).assert_true();
    s.wait_effect_end(j, Ef::OMNISLASH);

    // RED: with Lotus Orb active on foe, BOTH foe and Juggernaut enter Omnislash!
    s.hero(j).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(j).cast_on(Ab::OMNISLASH, foe);
    s.advance(500.ms());
    s.observe(foe).has_effect(Ef::OMNISLASH).assert_true();
    s.observe(j).has_effect(Ef::OMNISLASH).assert_true();
}
