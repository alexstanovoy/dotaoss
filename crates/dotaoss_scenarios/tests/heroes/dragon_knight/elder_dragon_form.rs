//! Elder Dragon Form (R) R1/R2/R3/Scepter Black Dragon, Corrosive/Frost timelines, splash armor math, Scepter swap, Manta illusions (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item,
};

use super::fx;

#[test]
fn elder_dragon_form_ranks_r1_r2_r3_scepter_black_l20r_range_dispel_and_death() {
    // Build 7029: mana 50, CD 100s, duration 60s, Undispellable, ends on death.
    //   R1 Green:  +25 MS (335), +350 range (500), Corrosive 25 DPS x 3s, 0% splash, no Frost.
    //   R2 Red:    +30 MS (340), 75% splash (275u), Corrosive on primary & splash, no Frost.
    //   R3 Blue:   +35 MS (345), Frost (-30% MS, -50 AS x 3s) on primary & splash.
    //   Scepter Black (R3+Scepter): +40 MS (350), +20% MR, Flying movement, 100% splash (350u),
    //                               Corrosive 35 DPS, Frost (-45% MS, -65 AS).
    //   L20R (+125 attack range): 150 + 350 + 125 = 625u (attacks foe at 600u without moving!).
    let (mut s, [dk, foe, side]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(20)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(450, 180)) // 180u from foe (< 275u R2 splash!)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // R1 Green: +25 MS, 50 mana, 100s CD, Corrosive on primary, NO splash, NO Frost!
    s.hero(dk).learn(Ab::ELDER_DRAGON_FORM, 1);
    s.set_mana(dk, 200);
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.observe(dk)
        .mana
        .assert_in(Interval::data("EDF 50 mana", 149..=152));
    s.observe(dk)
        .ability(Ab::ELDER_DRAGON_FORM)
        .cooldown
        .assert_in(Interval::data("EDF 100s CD", 99.5.s()..=100.s()));
    s.observe(dk).move_speed.assert_eq(fx(335));

    let m1 = s.checkpoint();
    s.hero(dk).attack(foe).until_hit_on(foe);
    s.hero(dk).hold();
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_BREATH_DOT)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::FROST_BREATH_SLOW)
        .assert_false();
    s.observe_damage_since(m1, side).total().assert_eq(0);
    s.observe(side)
        .has_effect(Ef::CORROSIVE_BREATH_DOT)
        .assert_false();

    // Basic dispel does NOT remove EDF!
    s.basic_dispel_buffs_on(foe, dk);
    s.observe(dk)
        .has_effect(Ef::ELDER_DRAGON_FORM)
        .assert_true();

    // R2 Red: +30 MS, 75% splash damages side & applies Corrosive to both, still NO Frost!
    s.hero(dk)
        .learn(Ab::ELDER_DRAGON_FORM, 1)
        .refresh_hero(true, true);
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.observe(dk).move_speed.assert_eq(fx(340));
    let m2 = s.checkpoint();
    s.hero(dk).attack(foe).until_hit_on(foe);
    s.hero(dk).hold();
    s.observe_damage_since(m2, side)
        .by(Ab::ELDER_DRAGON_FORM)
        .assert_in(Interval::data("R2 Red 75% splash damage on side", 55..=115));
    s.observe(side)
        .has_effect(Ef::CORROSIVE_BREATH_DOT)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::FROST_BREATH_SLOW)
        .assert_false();

    // R3 Blue: +35 MS, Frost slows Lion MS by -30% (290 * 0.70 = 203) on BOTH primary & side!
    s.hero(dk)
        .learn(Ab::ELDER_DRAGON_FORM, 1)
        .refresh_hero(true, true);
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.observe(dk).move_speed.assert_eq(fx(345));
    s.hero(dk).attack(foe).until_hit_on(foe);
    s.hero(dk).hold();
    s.observe(foe)
        .has_effect(Ef::FROST_BREATH_SLOW)
        .assert_true();
    s.observe(side)
        .has_effect(Ef::FROST_BREATH_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fx(203));
    s.observe(side).move_speed.assert_eq(fx(203));
    s.wait_effect_end(foe, Ef::FROST_BREATH_SLOW);

    // Scepter Black Dragon (R3 + Scepter) + L20R (+125 attack range -> 625u):
    // +40 MS (350), Frost -45% MS (290 * 0.55 = 159.5 -> 159..=160), attacks 600u without moving!
    s.hero(dk)
        .item("item_ultimate_scepter")
        .talent("special_bonus_unique_dragon_knight_7")
        .refresh_hero(true, true)
        .cast(Ab::ELDER_DRAGON_FORM)
        .until_cast();
    s.observe(dk).move_speed.assert_eq(fx(350));
    s.hero(dk).attack(foe).until_hit_on(foe);
    s.hero(dk).hold();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Black Dragon Frost -45% MS on 290 MS Lion",
        fx(159)..=fx(160),
    ));

    s.hero(foe).at(arena_east(600)).hold();
    s.hero(dk).attack(foe).until_hit_on(foe);
    s.hero(dk).hold();
    s.observe(dk).pos.assert_eq(ARENA_WEST);

    // Death removes Elder Dragon Form!
    s.hero(dk).suicide();
    s.wait_death(dk);
    s.hero(dk).respawn();
    s.observe(dk)
        .has_effect(Ef::ELDER_DRAGON_FORM)
        .assert_false();
}

#[test]
fn elder_dragon_form_corrosive_dot_timeline_and_bkb_pierce() {
    // Corrosive Breath R1..R3 = 25 DPS for 3s (25 * 0.732 = 18.3/tick -> 3 ticks = 54..55 dmg);
    // Scepter Black = 35 DPS for 3s (35 * 0.732 = 25.6/tick -> 3 ticks = 76..77 dmg).
    // EDF has SPELL_IMMUNITY_ENEMIES_YES -> check whether Frost slow & Corrosive DoT pierce BKB!
    let (mut s, [dk, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::ELDER_DRAGON_FORM, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(400, 150)) // clear of foe at east(400)
            .level(1)
            .items([ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    let m_cor = s.checkpoint();
    s.hero(dk).attack(foe).until_hit_on(foe);
    s.hero(dk).hold();
    // Timeline read 1 (0.5s after hit): check whether tick fires at t=0 or t=1.0s!
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_BREATH_DOT)
        .assert_true();
    // Timeline read 2 (1.5s after hit): >= 1 tick landed.
    s.advance(1.s());
    s.observe_damage_since(m_cor, foe)
        .by(Ab::ELDER_DRAGON_FORM)
        .assert_in(Interval::data(
            "Corrosive Breath mid-timeline damage at 1.5s",
            17..=40,
        ));
    // Timeline read 3 (3.5s after hit): expired, exact 3-tick total (~54-56 dmg on L1 Lion).
    s.advance(2.s());
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_BREATH_DOT)
        .assert_false();
    s.observe_damage_since(m_cor, foe)
        .by(Ab::ELDER_DRAGON_FORM)
        .assert_in(Interval::data(
            "Corrosive Breath R3 full 3s total damage",
            52..=58,
        ));

    // BKB enemy: Frost Breath & Corrosive Breath pierce Debuff Immunity!
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(dk).attack(bkb_foe).until_hit_on(bkb_foe);
    s.hero(dk).hold();
    s.observe(bkb_foe)
        .has_effect(Ef::FROST_BREATH_SLOW)
        .assert_true();
    s.observe(bkb_foe).move_speed.assert_eq(fx(203));
    s.advance(3.5.s());
    s.observe_damage_since(m_bkb, bkb_foe)
        .by(Ab::ELDER_DRAGON_FORM)
        .assert_in(Interval::data(
            "Corrosive Breath BKB 60% MR damage over 3s",
            20..=26,
        ));
}

#[test]
fn elder_dragon_form_splash_uses_attack_damage_not_primary_post_armor_probe() {
    // High-armor primary (4 Platemails = +40 armor -> ~73% physical mitigation) next to low-armor side!
    // Check live Dota 7029: does EDF Black Dragon 100% splash deal DK's pre-armor attack damage reduced by side's armor,
    // OR primary's post-armor dealt_damage (dragon_knight.rs:248)?!
    // L18 DK + Scepter + Rapier (+350 dmg) -> ~475 raw physical attack damage:
    //   On 43-armor primary: ~475 * 0.28 = ~133 damage.
    //   On 3-armor side (0.85 mult):
    //     Pre-armor splash (reduced by side armor): ~475 * 0.85 = ~404 damage!
    //     Post-primary-armor splash (dotaoss blow.dealt_damage = 133): ~133 damage (or 113)!
    let (mut s, [dk, tank, squishy]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::ELDER_DRAGON_FORM, 3)])
            .items([item("item_ultimate_scepter"), ItemId::RAPIER])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .items([
                ItemId::HEART,
                item("item_platemail"),
                item("item_platemail"),
                item("item_platemail"),
                item("item_platemail"),
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(400, 150)) // inside 350u Black Dragon splash!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    let m = s.checkpoint();
    s.hero(dk).attack(tank).until_hit_on(tank);
    s.hero(dk).hold();
    // Control: tank takes heavily armor-reduced attack damage (~115..=155).
    s.observe_damage_since(m, tank)
        .by_attack()
        .assert_in(Interval::data(
            "Tank 43-armor primary attack damage",
            110..=165,
        ));
    // Probe: check exact splash damage on 3-armor squishy!
    s.observe_damage_since(m, squishy)
        .by(Ab::ELDER_DRAGON_FORM)
        .assert_in(Interval::data(
            "Black Dragon 100% splash on 3-armor squishy",
            370..=440,
        ));
}

#[test]
fn elder_dragon_form_scepter_backpack_keeps_black_dragon_frost_slow() {
    // Live Dota 7029: casting EDF R3 WITH Scepter transforms into Black Dragon; backpacking Scepter
    // mid-EDF keeps Black Dragon stats (+40 MS = 350, control) AND Black Dragon Frost slow (-45% = 159 MS).
    // dotaoss: elder_dragon_form_level() dynamically checks carried_level(), downgrading Frost slow to -30% (203 MS)!
    let (mut s, [dk, foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::ELDER_DRAGON_FORM, 3)])
            .items([item("item_ultimate_scepter")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.observe(dk).move_speed.assert_eq(fx(350));

    // Backpack Scepter mid-EDF: MS stays 350 (control), and attack still applies Black Dragon -45% Frost slow!
    s.hero(dk)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.advance(200.ms());
    s.observe(dk).move_speed.assert_eq(fx(350));

    s.hero(dk).attack(foe).until_hit_on(foe);
    s.hero(dk).hold();
    s.observe(foe).move_speed.assert_ratio(
        290 * 55,
        100,
        "Black Dragon -45% Frost slow on 290 MS Lion",
    );
}

#[test]
fn elder_dragon_form_manta_illusions_do_not_apply_breath_or_splash() {
    // Live Dota 7029: Manta Style illusions created in EDF attack normally (control: > 0 attack damage),
    // but do NOT apply Frost Breath slow, Corrosive Breath DoT, or Splash!
    // dotaoss: on_attack_landed_dragon_knight calls apply_elder_dragon_breath for illusions, applying both!
    let (mut s, [dk, foe, side]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::ELDER_DRAGON_FORM, 3)])
            .items([item("item_ultimate_scepter"), ItemId::MANTA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(400, 150))
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.hero(dk).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(dk, 0);
    let ill1 = s.illusion(dk, 1);
    s.hero(dk).destroy(ill1);
    s.hero(dk).at(arena_east(-600)).hold();
    s.unit(ill0).at(ARENA_WEST).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).hold();
    // Positive control: Manta illusion actually landed its attack!
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "EDF Manta illusion attack damage control",
            15..=80,
        ));
    // RED: illusions do NOT apply Frost Breath or Corrosive Breath (and 0 splash)!
    s.observe(foe)
        .has_effect(Ef::FROST_BREATH_SLOW)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_BREATH_DOT)
        .assert_false();
    s.observe_damage_since(m, side)
        .by(Ab::ELDER_DRAGON_FORM)
        .assert_eq(0);
}

/// Known Dota 7.42a bug: Dragon Knight Elder Dragon splash erroneously applies Wyrm's Wrath to
/// secondary targets in Dota 7.42a. `DotaOSS` enforces the intended Patch 7.41 primary-only rule.
#[test]
fn dota_bug_dragon_knight_elder_splash_no_wyrms_wrath_secondary() {
    let (mut s, [dk, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::WYRMS_WRATH, 4), (Ab::ELDER_DRAGON_FORM, 2)]),
        Seat::dire(HeroId::AXE).east(300).passive(),
        Seat::dire(HeroId::SVEN).east(450).passive(),
    ])
    .expect_dota_bug(
        "dota-742a-dk-elder-splash-wyrms-wrath",
        "Dragon Knight Elder Dragon splash does not apply Wyrm's Wrath to secondary targets (Dota 7.42a applies to splash)",
    )
    .build();
    s.hero(dk)
        .cast(Ab::ELDER_DRAGON_FORM)
        .until_effect(dk, Ef::ELDER_DRAGON_FORM);
    let mark = s.checkpoint();
    s.hero(dk).attack(axe).until_hit_on(axe);
    s.hero(dk).stop();
    // Primary target: Wyrm's Wrath R4 Magical hit on L1 Axe = 30 in both engines.
    s.observe_damage_since(mark, axe)
        .by_ability(Ab::WYRMS_WRATH)
        .assert_eq(30);
    s.observe_damage_since(mark, sven)
        .by_ability(Ab::WYRMS_WRATH)
        .expect_dota_bug(
            "dota-742a-dk-elder-splash-wyrms-wrath",
            "Elder Dragon splash does not apply Wyrm's Wrath to secondary targets (Dota 7.42a applies to splash)",
        )
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Elder Dragon Form does not splash off an allied creep"]
fn elder_dragon_form_splashes_enemies_beside_a_denied_creep() {
    let (mut s, [dragon, foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::ELDER_DRAGON_FORM, 3)]),
        Seat::dire(HeroId::SVEN).east(500).level(10),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(dragon, Team::Radiant, arena_offset(400, 0));
    s.unit(creep).hold();
    s.advance(100.ms());
    s.hero(dragon).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.advance(500.ms());
    s.set_hp(creep, 250);

    let deny = s.checkpoint();
    s.hero(dragon).attack(creep).until_hit_on(creep);
    s.hero(dragon).hold();
    s.advance(200.ms());

    s.observe_damage_since(deny, foe).assert_gt(0);
    s.observe(foe)
        .has_effect(Ef::FROST_BREATH_SLOW)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_BREATH_DOT)
        .assert_true();
}
