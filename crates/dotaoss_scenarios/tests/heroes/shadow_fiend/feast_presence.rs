//! Feast of Souls (Frenzy) and Presence of the Dark Lord (aura) tests for Shadow Fiend:
//! - Feast of Souls: ranks 1..=4 MS (+4/6/8/10%), 21s CD, soul collection (+3/hero + L10L +2 = 5),
//!   L15L (+25 HP heal/soul), basic dispel, instant cast does not cancel Raze, and IMMEDIATE mid-TP RED.
//! - Presence of the Dark Lord: ranks 1..=4 armor (-2.5/-4/-5.5/-7) & MR (-4/-6/-8/-10%),
//!   L15R (-1 armor, -2% MR), Break suppression, Gleipnir radius (1200->1275), creep armor,
//!   and BKB piercing RED.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn feast_of_souls_ranks_1_to_4_ms_collection_l10l_l15l_heal_dispel_and_instant_cast() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(25)
            .learn(Ab::RAZE_NEAR, 4)
            .item(ItemId::DAGON_5)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(20)
            .items([ItemId::HEART; 3])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // Ranks 1..=4: CD 21s, MS +4/6/8/10% (305 -> 317.2 / 323.3 / 329.4 / 335.5).
    for ms_tenths in [3172, 3233, 3294, 3355] {
        s.hero(sf)
            .learn(Ab::FEAST_OF_SOULS, 1)
            .refresh_hero(true, true);
        s.hero(sf)
            .cast(Ab::FEAST_OF_SOULS)
            .until_effect(sf, Ef::FEASTING);
        s.observe(sf).move_speed.assert_in(Interval::data(
            "Feast MS (305 * (1 + pct))",
            Fixed::from_ratio(ms_tenths - 2, 10)..=Fixed::from_ratio(ms_tenths + 2, 10),
        ));
        s.observe(sf)
            .ability(Ab::FEAST_OF_SOULS)
            .cooldown
            .assert_in(Interval::data("Feast 21s CD", 20.5.s()..=21.0.s()));
        // Basic dispel removes Feast!
        s.dispel(sf, false, true);
        s.observe(sf).has_effect(Ef::FEASTING).assert_false();
    }

    // L25 SF + Dagon 5 (+10 AGI): AGI = 111+10 = 121 -> base avg dmg = 19 + 121 = 140!
    // L10L (+2/hero -> 5 souls at 4.2/soul = +21 dmg -> 161!) + L15L (+25 HP heal/soul -> +125 HP!).
    s.hero(sf)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true)
        .set_vitals(Some(1000), None);
    s.observe(sf).attack_damage.assert_eq(140);
    s.hero(sf)
        .cast(Ab::FEAST_OF_SOULS)
        .until_effect(sf, Ef::FEASTING);
    s.advance(650.ms());
    s.observe(sf).attack_damage.assert_in(Interval::data(
        "L25 SF + 5 Feast souls (140 + 21 = 161)",
        160..=162,
    ));
    s.observe(sf).hp.assert_in(Interval::data(
        "L15L +25 heal/soul x5 (+125 HP -> ~1132)",
        1115..=1150,
    ));

    // Feast is instant and does NOT cancel an in-progress Shadowraze cast point!
    s.dispel(sf, false, true);
    s.hero(sf).refresh_hero(true, true);
    let m_rz = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_NEAR);
    s.advance(150.ms());
    s.hero(sf)
        .cast(Ab::FEAST_OF_SOULS)
        .until_effect(sf, Ef::FEASTING);
    s.advance(600.ms());
    s.observe_damage_since(m_rz, foe)
        .by_ability(Ab::RAZE_NEAR)
        .assert_in(Interval::data(
            "Raze completes despite mid-cast Feast",
            180..=230,
        ));
}

#[test]
fn feast_of_souls_immediate_during_tp_scroll() {
    let (mut s, [sf, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(Ab::FEAST_OF_SOULS, 1)
            .item("item_tpscroll")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();
    let landing = Vec2::from_ints(2200, 2600);
    s.hero(sf).refresh_hero(true, true);
    s.hero(sf)
        .use_item_on("item_tpscroll", landing)
        .until_cast();
    s.advance(300.ms());
    s.hero(sf).try_cast(Ab::FEAST_OF_SOULS).allow_rejected();
    s.advance(700.ms());
    // Control: 1.0s into the 3.0s channel the hero has not moved in either engine.
    s.observe(sf).pos.assert_within(
        ARENA_WEST,
        Interval::data("Mid-TP Shadow Fiend still at ARENA_WEST", fx(0)..=fx(1)),
    );
    // Live defers Feast of Souls behind the channel: no cooldown and no feast yet.
    s.observe(sf)
        .ability(Ab::FEAST_OF_SOULS)
        .cooldown
        .assert_eq(0.s());
    s.observe(sf).has_effect(Ef::FEASTING).assert_false();
    s.advance(2.7.s());
    s.observe(sf).pos.assert_within(
        landing,
        Interval::data("TP Scroll lands exactly at (2200,2600)", fx(0)..=fx(1)),
    );
    s.observe(sf).has_effect(Ef::FEASTING).assert_true();
    s.observe(sf)
        .ability(Ab::FEAST_OF_SOULS)
        .cooldown
        .assert_in(Interval::data(
            "Feast of Souls cast on landing at t=3.0s (21s CD -> 20.3s at t=3.7s)",
            20.2.s()..=20.4.s(),
        ));
}

#[test]
fn presence_ranks_1_to_4_armor_mr_l15r_break_gleipnir_and_creep() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .item(ItemId::DAGON_5)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // L15 Pudge bare armor = 5.4333 (base 0 + (14 + 14*1.4)/6 = 5.4333).
    let base_arm_raw = ((5.43333_f64 * 65536.0).round()) as i32;
    s.observe(foe).armor.assert_in(Interval::data(
        "L15 Pudge bare armor 5.43",
        Fixed {
            raw: base_arm_raw - 300,
        }..=Fixed {
            raw: base_arm_raw + 300,
        },
    ));

    // Ranks 1..=4 armor reduction: -2.5 / -4.0 / -5.5 / -7.0!
    for delta_tenths in [-25, -40, -55, -70] {
        s.hero(sf).learn(Ab::PRESENCE, 1);
        s.advance(600.ms());
        let exp_raw = (((5.43333_f64 + f64::from(delta_tenths) / 10.0) * 65536.0).round()) as i32;
        s.observe(foe).armor.assert_in(Interval::data(
            "Presence armor reduction",
            Fixed { raw: exp_raw - 300 }..=Fixed { raw: exp_raw + 300 },
        ));
    }

    // R4 Presence -10% MR: Dagon 5 (800 raw) on L15 Pudge (~29.1% base MR -> 22.0% -> ~624)!
    let m_r4 = s.checkpoint();
    s.hero(sf).use_item_on(ItemId::DAGON_5, foe).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_r4, foe)
        .total()
        .assert_in(Interval::data(
            "Dagon 5 with R4 Presence -10% MR (~624)",
            612..=638,
        ));

    // L15R (-1 armor -> -8.0 -> -2.57, -2% MR -> -12% -> Dagon 5 ~635).
    s.hero(sf)
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.advance(600.ms());
    let l15r_raw = (((5.43333_f64 - 8.0) * 65536.0).round()) as i32;
    s.observe(foe).armor.assert_in(Interval::data(
        "L15R Presence -8 armor (-2.57)",
        Fixed {
            raw: l15r_raw - 300,
        }..=Fixed {
            raw: l15r_raw + 300,
        },
    ));
    let m_l15r = s.checkpoint();
    s.hero(sf).use_item_on(ItemId::DAGON_5, foe).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_l15r, foe)
        .total()
        .assert_in(Interval::data(
            "Dagon 5 with L15R Presence -12% MR (~635)",
            622..=650,
        ));

    // Break suppresses Presence after aura linger (armor returns to 5.43).
    s.apply_silver_edge_break(sf);
    s.advance(750.ms());
    s.observe(foe).armor.assert_in(Interval::data(
        "Broken SF suppresses Presence (5.43)",
        Fixed {
            raw: base_arm_raw - 300,
        }..=Fixed {
            raw: base_arm_raw + 300,
        },
    ));
    s.wait_status_end(sf, dotaoss_proto::StatusFlags::BROKEN);

    // Radius boundary: 1240u > 1200u bare -> no Presence; Gleipnir (+75 -> 1275u) reaches 1240u!
    s.hero(foe).at(arena_east(1240)).hold();
    s.advance(750.ms());
    s.observe(foe).armor.assert_in(Interval::data(
        "Outside 1200u Presence radius (5.43)",
        Fixed {
            raw: base_arm_raw - 300,
        }..=Fixed {
            raw: base_arm_raw + 300,
        },
    ));
    s.hero(sf).item("item_gungir");
    s.advance(750.ms());
    s.observe(foe).armor.assert_in(Interval::data(
        "Gleipnir widens Presence to 1275u (hits 1240u -> -2.57)",
        Fixed {
            raw: l15r_raw - 300,
        }..=Fixed {
            raw: l15r_raw + 300,
        },
    ));

    // Melee creep 2 armor - 8 = -6!
    let creep = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(300));
    s.advance(700.ms());
    s.observe(creep).armor.assert_in(Interval::data(
        "Melee creep under L15R Presence (-6 armor)",
        Fixed::from_ratio(-62, 10)..=Fixed::from_ratio(-58, 10),
    ));
}

#[test]
fn presence_of_the_dark_lord_pierces_bkb() {
    let (mut s, [_sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .learn(Ab::PRESENCE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // Control without BKB: L15 Pudge armor 5.43 - 7 = -1.57.
    let exp_raw = (((5.43333_f64 - 7.0) * 65536.0).round()) as i32;
    s.advance(600.ms());
    s.observe(foe).armor.assert_in(Interval::data(
        "Control: R4 Presence -7 armor (-1.57)",
        Fixed { raw: exp_raw - 300 }..=Fixed { raw: exp_raw + 300 },
    ));

    // Under BKB: Presence still reduces armor to -1.57.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(600.ms());
    s.observe(foe).debuff_immune.assert_true();
    s.observe(foe).armor.assert_in(Interval::data(
        "R4 Presence pierces BKB (-1.57)",
        Fixed { raw: exp_raw - 300 }..=Fixed { raw: exp_raw + 300 },
    ));
}

#[test]
fn feast_of_souls_l25r_cast_speed_and_linger_after_fed_hero_dies() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(25)
            .learn(Ab::FEAST_OF_SOULS, 4)
            .learn(Ab::REQUIEM, 3)
            .talent(TalentSlot::of::<7>()) // L25R: Feast of Souls +30% Cast Speed
            .item(ItemId::DAGON_5)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // 1. Control: bare Requiem cast point = 1.67s -> not cast at 1.45s, cast by 1.85s.
    s.hero(sf).cast(Ab::REQUIEM);
    s.advance(1.45.s());
    s.observe(sf).ability(Ab::REQUIEM).cooldown.assert_eq(0.s());
    s.advance(0.40.s());
    s.observe(sf)
        .ability(Ab::REQUIEM)
        .cooldown
        .assert_in(Interval::data(
            "Control: bare Requiem fired after 1.67s",
            95.s()..=100.s(),
        ));

    // 2. During Feast of Souls + L25R: cast point is sped up -> Requiem fires BEFORE 1.45s!
    s.hero(sf).refresh_hero(true, true);
    s.hero(sf)
        .cast(Ab::FEAST_OF_SOULS)
        .until_effect(sf, Ef::FEASTING);
    s.hero(sf).cast(Ab::REQUIEM);
    s.advance(1.35.s());
    s.observe(sf)
        .ability(Ab::REQUIEM)
        .cooldown
        .assert_in(Interval::data(
            "L25R Feast speeds up Requiem to <=1.35s",
            95.s()..=100.s(),
        ));

    // 3. Kill the fed-on hero before Feast ends -> souls linger for 8s after Feast expires!
    s.hero(foe).set_vitals(Some(100), None);
    s.hero(sf).use_item_on(ItemId::DAGON_5, foe).until_cast();
    s.advance(7.2.s()); // Past 8.0s Feast end -> FeastLinger holds fed souls
    s.observe(sf).has_effect(Ef::FEASTING).assert_false();
    s.observe(sf).has_effect(Ef::FEAST_LINGER).assert_true();
}

#[test]
fn presence_of_the_dark_lord_manta_illusion_inherits_aura() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .learn(Ab::PRESENCE, 4)
            .item(ItemId::MANTA)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(400).level(15).passive(),
    ])
    .build();

    s.hero(sf).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let illu = s.illusion(sf, 0);
    s.unit(illu).at(arena_east(250)).hold();
    let home = s.fountain_stand_pos(dotaoss_proto::Team::Radiant);
    s.hero(sf).at(home).hold();
    s.advance(800.ms());

    // L15 Pudge bare armor 5.43 - 7.0 = -1.57 via SF's Manta illusion alone.
    let exp_raw = (((5.43333_f64 - 7.0) * 65536.0).round()) as i32;
    s.observe(foe).armor.assert_in(Interval::data(
        "Manta illusion emits R4 Presence (-7 armor -> -1.57)",
        Fixed { raw: exp_raw - 300 }..=Fixed { raw: exp_raw + 300 },
    ));
}
