//! Section B: Innate — One Man Army (`axe_one_man_army`).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::fx;
use dotaoss_proto::EffectId as Ef;
use dotaoss_proto::Fixed;
use dotaoss_testkit::SeatHandle;

#[test]
fn one_man_army_solo_armor_scaling_platemail_and_call_feed() {
    // L7 Axe base: STR floor(25 + 6*2.7 = 41.2) = 41, AGI 27 -> armor 4.5.
    // OMA 50% of 4.5 = +2.25 STR -> 43.45 -> 43 STR -> max_hp = 200 + 43*20 = 1060, dmg = 76.
    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(7)
            .learn(Ab::BERSERKERS_CALL, 4),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();
    s.advance(150.ms());

    s.observe(axe).armor.assert_ratio(9, 2, "L7 Axe 4.5 armor");
    s.observe(axe).max_hp.assert_eq(1060);
    s.observe(axe).attack_damage.assert_eq(76);

    // Platemail (+10 armor -> 14.5 -> OMA +7.25 STR -> 48.45 -> 1160 HP, 81 dmg).
    s.hero(axe).item("item_platemail");
    s.advance(150.ms());
    s.observe(axe)
        .armor
        .assert_ratio(29, 2, "L7 Axe + Platemail 14.5 armor");
    s.observe(axe).max_hp.assert_eq(1160);
    s.observe(axe).attack_damage.assert_eq(81);

    // Berserker's Call R4 (+15 armor -> 29.5 -> OMA +14.75 STR -> 55.95 -> 1300 HP, 88 dmg).
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.advance(100.ms());
    s.observe(axe)
        .armor
        .assert_ratio(59, 2, "L7 Axe + Platemail + Call 29.5 armor");
    s.observe(axe).max_hp.assert_eq(1300);
    s.observe(axe).attack_damage.assert_eq(88);

    // Wait for Call to end -> back to 14.5 armor / 1160 HP.
    s.advance(3.2.s());
    s.observe(axe).max_hp.assert_eq(1160);
}

#[test]
fn one_man_army_negative_armor_reduces_strength() {
    let (mut s, [axe, slardar]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(7).item("item_platemail"),
        Seat::dire(HeroId::SLARDAR)
            .east(400)
            .level(18)
            .learn(Ab::CORROSIVE_HAZE, 3),
    ])
    .passive()
    .build();
    s.advance(150.ms());
    // In-test control: positive 14.5 armor gives 1160 HP / 81 dmg in both engines.
    s.observe(axe)
        .armor
        .assert_ratio(29, 2, "L7 Axe + Platemail control");
    s.observe(axe).max_hp.assert_eq(1160);

    // Corrosive Haze R3 (-20 armor -> -5.5 total armor):
    // Live Dota 7029 grants 50% of -5.5 = -2.75 STR (41.2 - 2.75 = 38.45 -> 38 STR -> 960 HP, 71 dmg).
    s.hero(slardar)
        .cast_on(Ab::CORROSIVE_HAZE, axe)
        .until_cast();
    s.advance(150.ms());
    s.observe(axe)
        .armor
        .assert_ratio(-11, 2, "L7 Axe + Platemail - Corrosive Haze = -5.5");
    s.observe(axe).max_hp.assert_eq(960);
    s.observe(axe)
        .attack_damage
        .assert_in(Interval::data("L7 Axe at -5.5 armor avg dmg", 71..=71));
}

#[test]
fn one_man_army_ally_linger_holds_full_strength_for_3s_then_drops() {
    // L1 Axe + 2x Platemail (23.0 armor -> OMA +11.5 STR -> 36.5 STR -> 920 HP vs base 700 HP).
    let (mut s, [axe, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item("item_platemail")
            .item("item_platemail"),
        Seat::rad(HeroId::SVEN).east(1200),
        Seat::dire(HeroId::PUDGE).east(1500),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    // In-test control: solo full OMA is 920 HP in both engines.
    s.observe(axe).max_hp.assert_eq(920);
    s.observe(axe).attack_damage.assert_eq(69);

    // Real ally enters 700u: live Dota 7029 holds FULL 920 HP throughout the 3.0s linger, then drops to 700.
    s.hero(ally).at(arena_east(200));
    s.advance(0.6.s());
    s.observe(axe).max_hp.assert_eq(920);
    s.advance(0.9.s()); // total 1.5s
    s.observe(axe).max_hp.assert_eq(920);
    s.advance(0.9.s()); // total 2.4s
    s.observe(axe).max_hp.assert_eq(920);
    s.advance(0.9.s()); // total 3.3s (> 3.0s linger)
    s.observe(axe).max_hp.assert_eq(700);
    s.observe(axe).attack_damage.assert_eq(58);
}

#[test]
fn one_man_army_ally_enter_expires_after_3s_and_refreshes_on_leave() {
    let (mut s, [axe, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item("item_platemail")
            .item("item_platemail"),
        Seat::rad(HeroId::SVEN).east(1200),
        Seat::dire(HeroId::PUDGE).east(1500),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.observe(axe).max_hp.assert_eq(920);

    // Ally enters 700u -> after 3.3s OMA is gone (700 HP, 58 dmg).
    s.hero(ally).at(arena_east(200));
    s.advance(3.3.s());
    s.observe(axe).max_hp.assert_eq(700);
    s.observe(axe).attack_damage.assert_eq(58);

    // Ally leaves 700u (to 900u) -> OMA refreshes back to 920 HP, 69 dmg!
    s.hero(ally).at(arena_east(900));
    s.advance(0.4.s());
    s.observe(axe).max_hp.assert_eq(920);
    s.observe(axe).attack_damage.assert_eq(69);
}

#[test]
fn one_man_army_radius_boundary_gleipnir_and_spawn_near_ally() {
    // Base radius = 700 (no affected_by_aoe_increase in KV).
    // 1. Spawn near ally (260u): Lv15 Axe starts with 0 OMA bonus (exact 1440 HP, no unearned linger).
    let (mut s, [axe, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(15),
        Seat::rad(HeroId::SVEN).east(260).level(15),
        Seat::dire(HeroId::PUDGE).east(1500),
    ])
    .passive()
    .build();
    s.advance(0.5.s());
    s.observe(axe).max_hp.assert_eq(1440);

    // 2. Move ally outside 700u (760u) -> OMA turns on (L15 Axe: 62.8 STR, 6.5 armor -> +3.25 STR -> 1520 HP).
    s.hero(ally).at(arena_east(760));
    s.advance(0.4.s());
    s.observe(axe).max_hp.assert_eq(1520);

    // 3. Equip Gleipnir (+450 HP, +60 AoE) on Axe and keep ally at 740u (> 700, < 760):
    //    OMA stays active (1520 + 450 = 1970 HP; Gleipnir does NOT widen OMA's ally-exclusion radius).
    s.hero(axe).item("item_gungir");
    s.hero(ally).at(arena_east(740));
    s.advance(3.5.s());
    s.observe(axe).max_hp.assert_eq(1970);

    // 4. Move ally just inside 700u (660u): OMA expires after 3.0s linger -> 1440 + 450 = 1890 HP!
    s.hero(ally).at(arena_east(660));
    s.advance(3.5.s());
    s.observe(axe).max_hp.assert_eq(1890);
}

#[test]
fn one_man_army_allied_illusions_dead_ally_enemy_break_and_axe_manta_illusions() {
    // L1 Axe + 2x Platemail + Manta: Manta gives +10 STR, +26 AGI (+4.333 armor), +10 INT, +6% MS (333.9).
    // Total armor = 3 + 20 + 26/6 = 27.333 -> OMA = +13.667 STR -> 48.667 -> 1160 HP (without OMA: 900 HP).
    let (mut s, [axe, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item("item_platemail")
            .item("item_platemail")
            .item(ItemId::MANTA),
        Seat::rad(HeroId::SVEN).east(1200).item(ItemId::MANTA),
        Seat::dire(HeroId::PUDGE).east(220),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    // Enemy hero at 220u does NOT disable OMA!
    s.observe(axe).max_hp.assert_eq(1160);

    // Allied Manta illusions within 700u (spaced cleanly so hulls don't overlap) do NOT cancel OMA!
    s.hero(ally).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ally_ill0 = s.illusion(ally, 0);
    let ally_ill1 = s.illusion(ally, 1);
    s.unit(ally_ill0).at(offset(ARENA_WEST, 150, 140)).hold();
    s.unit(ally_ill1).at(offset(ARENA_WEST, 150, -140)).hold();
    s.advance(3.5.s());
    s.observe(axe).max_hp.assert_eq(1160);

    // Real ally enters 700u -> OMA drops to 900 HP; ally dies -> dead ally does NOT cancel OMA!
    s.hero(ally).at(offset(ARENA_WEST, 300, 140));
    s.advance(3.5.s());
    s.observe(axe).max_hp.assert_eq(900);
    s.hero(ally).suicide();
    s.wait_death(ally);
    s.advance(0.5.s());
    s.observe(axe).max_hp.assert_eq(1160);

    // Break suppresses OMA -> 900 HP; recovers to 1160 HP when Break ends!
    s.hero(axe).break_passives(1.5.s());
    s.advance(200.ms());
    s.observe(axe).max_hp.assert_eq(900);
    s.advance(1.6.s());
    s.observe(axe).max_hp.assert_eq(1160);

    // Axe's own Manta illusion: does NOT inherit Platemail armor or One Man Army bonus STR (900 HP).
    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let axe_ill = s.illusion(axe, 0);
    s.unit(axe_ill).hold();
    s.observe(axe_ill).max_hp.assert_eq(900);
    // Manta grants +6% MS (315 * 1.06 = 333.9) to Axe's illusion.
    s.observe(axe_ill)
        .move_speed
        .assert_ratio(315 * 106, 100, "Axe Manta illusion +6% MS");
    let _ = fx(0);
}

#[test]
fn one_man_army_ends_near_allied_spirit_bear() {
    // L1 Axe + 2x Platemail: solo One Man Army = 920 HP, without it = 700 HP.
    let (mut s, [axe, ld, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item("item_platemail")
            .item("item_platemail"),
        Seat::rad(HeroId::LONE_DRUID).east(1200),
        Seat::dire(HeroId::PUDGE).east(1600),
    ])
    .passive()
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).hold();
    s.advance(3.5.s());
    // Control: the bear spawned beside Lone Druid, 1200u from Axe, so One Man Army holds 920.
    s.observe(bear).alive.assert_true();
    s.observe(axe).max_hp.assert_eq(920);

    // Bring the allied bear within 250u of Axe: live Dota 7029 drops One Man Army after the 3.0s
    // linger (700 HP).
    s.unit(bear).at(offset(ARENA_WEST, 0, 250)).hold();
    s.advance(3.5.s());
    s.observe(bear).alive.assert_true();
    s.observe(axe).max_hp.assert_eq(700);
}

#[test]
fn one_man_army_persists_while_allied_lifestealer_infests_axe() {
    // L1 Axe + 2x Platemail (+20 armor -> 23 armor -> OMA adds +11.5 STR -> +220 HP; 700 without OMA).
    // R1 Infest adds +400 max HP: with OMA active -> 1320 HP; without OMA -> 1100 HP.
    let (mut s, [axe, ls, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item("item_platemail")
            .item("item_platemail"),
        Seat::rad(HeroId::LIFE_STEALER)
            .east(200)
            .level(6)
            .learn(Ab::INFEST, 1),
        Seat::dire(HeroId::PUDGE).east(1600),
    ])
    .passive()
    .build();

    // Control: allied Lifestealer standing 200u away disables One Man Army after the 3.0s linger (700 HP).
    s.advance(3.5.s());
    s.observe(axe).max_hp.assert_eq(700);

    // Lifestealer Infests inside Axe: hidden inside Axe, Lifestealer no longer suppresses One Man Army
    // (700 base + 400 Infest + 220 OMA = 1320 HP).
    s.hero(ls).cast_on(Ab::INFEST, axe).until_cast();
    s.advance(1.0.s());
    s.observe(axe).max_hp.assert_eq(1320);
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: with 23 armor from Platemail his attack fell from 123 to 109 in even steps over the 3 s
/// after Lina came near, 116 half way. "The effect fades over 3s after approaching an ally".
#[test]
#[ignore = "pv3 RED: One Man Army ends at once after 3 s instead of fading"]
fn one_man_army_strength_fades_while_an_ally_stays_near() {
    let (mut s, [axe, ally, _]) = arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .items(["item_platemail", "item_platemail"]),
        Seat::rad(HeroId::LINA).offset(0, 2000).level(5),
        Seat::dire(HeroId::SVEN).offset(0, -2500),
    ]);
    s.advance(200.ms());
    let alone = s.observe(axe).attack_damage.value();
    s.hero(ally).at(arena_east(300));
    s.advance(1.5.s());
    let half_way = s.observe(axe).attack_damage.value();
    s.advance(2.s());
    let beside = s.observe(axe).attack_damage.value();
    assert!(
        alone - beside >= 10,
        "control: {alone} alone, {beside} beside"
    );
    let middle = (alone + beside) / 2;
    assert!(
        (middle - 2..=middle + 2).contains(&half_way),
        "about {middle} damage expected half way from {alone} to {beside}, got {half_way}"
    );
}

/// Live: an illusion of Axe with no ally near rose from 86.30 to 92.34 strength and from 1920 to
/// 2040 health, half of its own armor of 12.1, and lost both again once Lina stood beside it.
#[test]
#[ignore = "pv3 RED: One Man Army gives an illusion the buff without its strength"]
fn one_man_army_strengthens_a_lone_illusion_of_axe() {
    let (mut s, [axe, _, _]) = arena([
        Seat::rad(HeroId::AXE).level(20).item("item_manta"),
        Seat::rad(HeroId::LINA).east(200),
        Seat::dire(HeroId::SVEN).offset(0, 2500),
    ]);
    s.advance(3.5.s());
    let illusion = s.spawn_manta_illusions(axe)[0];
    let in_company = s.unit_view(illusion).attributes.strength;
    s.unit(illusion).at(arena_east(-2500)).hold();
    s.advance(2.s());
    let alone = s.unit_view(illusion);
    assert!(
        alone.has_effect(Ef::ONE_MAN_ARMY),
        "control: the illusion wears One Man Army"
    );
    assert!(
        alone.attributes.strength - in_company > Fixed::from_int(4),
        "{in_company} strength in company, {} alone",
        alone.attributes.strength
    );
}
