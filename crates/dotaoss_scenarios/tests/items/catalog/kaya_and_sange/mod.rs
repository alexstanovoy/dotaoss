//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Kaya and Sange
//! (`item_kaya_and_sange`).
//!
//! Covers: auto-combine from `item_kaya` + `item_sange` (0 g recipe), passive stats (+16 STR,
//! +16 INT, +10% spell amp, +25% manacost reduction, +25% mana regen amp, +20% HP regen amp,
//! +25% slow resistance), non-stacking lineage across duplicate Kaya & Sange / Kaya / Sange and
//! across the Yasha & Kaya spell amp, Sange & Yasha's slow resistance, stacking with Octarine Core
//! CDR, auto-combine with a component in the backpack, Break & Mute invariance, backpack/drop
//! removal, Manta illusion stat inheritance, and non-VScript `DisassembleRule::Always` past 10 s
//! grace + 4000 g cost checks.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use dotaoss_scenarios::helpers::fx;

#[test]
fn kaya_and_sange_stats_spell_amp_manacost_cut_regen_amps_and_slow_resist() {
    // L1 Lina (STR 21 -> 620 HP, INT 28 -> 411 mana, dmg 53, MS 290, base hp_regen 0.25, base mana_regen 0.0):
    // Auto-combine Kaya + Sange -> Kaya and Sange (+16 STR, +16 INT, +10% spell amp,
    //   +25% manacost reduction, +25% mana regen amp, +20% HP regen amp, +25% slow resistance):
    // - max_hp = 620 + 320 = 940; max_mana = 411 + 192 = 603; dmg = 69.
    // - Dagon 1 (120 base mana -> 90 mana with 25% cut!; 400 magic * 1.10 * 0.7275 = 320.1 dmg!).
    // - Faerie Fire (85 base heal * 1.20 HP regen/heal? Wait: hp_regen_amp amplifies hp_regen & heals?
    //   Let's check hp_regen directly via sustained regen delta AND mana_regen via sustained mana delta!).
    // - Shiva's Guard blast (-30% MS slow): with 25% slow resist -> -22.5% -> 290 * 0.775 = 224.75 MS
    //   vs unresisted control Lina at 290 * 0.70 = 203.0 MS!
    let (mut s, [lina, ctrl, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_kaya").item("item_sange"),
        Seat::rad(HeroId::LINA).offset(0, 150),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(300)
            .item(ItemId::HEART)
            .item("item_shivas_guard"),
    ])
    .passive()
    .build();

    s.observe(lina)
        .item("item_kaya_and_sange")
        .has
        .assert_true();
    s.observe(lina).max_hp.assert_eq(940);
    s.observe(lina).max_mana.assert_eq(603);
    s.observe(lina).attack_damage.assert_eq(69);

    // 1. +10% spell amp AND 25% manacost reduction on L1 Dagon (+6 all stats + 200 HP + 350 flat mana -> 1025 max_mana):
    //    Dagon 1 costs 120 * 0.75 = 90 mana (leaving 1025 - 90 = 935 + 0.1s regen ~935..936),
    //    and deals 400 * 1.10 * 0.7275 = 320.1 damage to L1 ES (27.25% MR)!
    s.hero(lina).item(ItemId::DAGON);
    s.advance(100.ms());
    s.observe(lina).max_mana.assert_eq(1025);
    let m_dmg = s.checkpoint();
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_dmg, foe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data("400 * 1.10 * 0.7275 = 320.1", 319..=321));
    s.observe(lina).mana.assert_in(Interval::data(
        "1025 - 90 (25% manacost cut on 120) + 0.1s regen",
        934..=937,
    ));

    // 2. +20% HP regen amp and +25% mana regen amp over 5.0 s:
    //    Lina + K&S + Dagon: STR 21+16+6=43 -> base hp_regen = 0.25 + 4.3 = 4.55; * 1.20 = 5.46/s -> 5s = ~27.3 HP.
    //    INT 28+16+6=50 -> base mana_regen = 50*0.05 = 2.50; * 1.25 = 3.125/s -> 5s = ~15.6 mana.
    s.hero(lina).set_vitals(Some(400), Some(200));
    s.advance(100.ms());
    let hp0 = s.observe(lina).hp;
    s.advance(5.0.s());
    (s.observe(lina).hp - hp0).assert_in(Interval::data("5.0s HP regen at 5.46/s = 27.3", 26..=29));
    s.observe(lina).mana.assert_in(Interval::data(
        "200 + 5.1s mana regen at 3.125/s = 215.9",
        214..=218,
    ));

    // 3. +25% slow resistance vs Shiva's Guard blast (-30% MS):
    //    Control Lina -> 290 * 0.70 = 203.0 MS; K&S Lina -> 290 * (1 - 0.30*0.75) = 224.75 MS!
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(1.0.s());
    s.observe(ctrl).move_speed.assert_in(Interval::data(
        "control Lina -30% slow = 203",
        fx(202)..=fx(204),
    ));
    s.observe(lina).move_speed.assert_in(Interval::data(
        "K&S Lina -30% * 0.75 = -22.5% slow = 224.75",
        fx(224)..=fx(225),
    ));
}

#[test]
fn kaya_and_sange_lineage_does_not_stack_and_pairs_with_octarine_cdr() {
    // Carrying 2x Kaya & Sange + Kaya + Sange:
    // - Attributes stack: STR 21 + 16*3 = 69 (max_hp 1580), INT 28 + 16*3 = 76 (max_mana 987).
    // - Spell amp stays 10% (NOT 26%!), manacost cut stays 25% (NOT 43.75%!),
    //   slow resist stays 25% (NOT 43.75%!).
    // - Adding Octarine Core adds 20% CDR (Dagon 27 s -> 21.6 s) while K&S contributes 0% CDR.
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_kaya_and_sange")
            .item("item_kaya_and_sange")
            .item("item_kaya")
            .item("item_sange")
            .item(ItemId::DAGON),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(300)
            .item(ItemId::HEART)
            .item("item_shivas_guard"),
    ])
    .passive()
    .build();

    // L1 Lina + 2x K&S + Kaya + Sange + Dagon (+6 all + 200 HP + 350 mana):
    // STR = 21 + 16 + 16 + 16 + 6 = 75 -> max_hp = 200 + 1500 + 200 = 1900.
    // INT = 28 + 16 + 16 + 16 + 6 = 82 -> max_mana = 75 + 984 + 350 = 1409.
    s.observe(lina).max_hp.assert_eq(1900);
    s.observe(lina).max_mana.assert_eq(1409);

    // Dagon 1 still deals only +10% spell amp (320.1, NOT 366!), costs 90 mana (1409 -> 1319),
    // and goes on full 27 s CD (K&S has 0% CDR).
    let m1 = s.checkpoint();
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data("single 10% spell amp: 320.1", 319..=321));
    s.observe(lina).mana.assert_in(Interval::data(
        "single 25% manacost cut: 1409 - 90 = 1319 + 0.1s regen",
        1318..=1322,
    ));
    s.observe(lina)
        .item(ItemId::DAGON)
        .cooldown
        .assert_in(Interval::data(
            "0% CDR from K&S -> ~26.9s",
            26.7.s()..=27.s(),
        ));

    // Slow resist stays 25% (224.75 MS against Shiva's -30% blast).
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(1.0.s());
    s.observe(lina).move_speed.assert_in(Interval::data(
        "single 25% slow resist -> 224.75",
        fx(224)..=fx(225),
    ));

    // Add Octarine Core (20% CDR) -> Dagon CD drops to 27 * 0.80 = 21.6 s (~21.5 s after 0.1 s)!
    s.hero(lina).refresh().item("item_octarine_core");
    s.advance(100.ms());
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    s.observe(lina)
        .item(ItemId::DAGON)
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR: 27*0.80 = 21.6s",
            21.3.s()..=21.7.s(),
        ));
}

#[test]
fn kaya_and_sange_break_mute_invariance_backpack_drop_and_manta_illusions() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_kaya_and_sange")
            .item(ItemId::DAGON)
            .item("item_manta"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Manta illusions inherit +16 STR & +16 INT (+320 HP, +192 mana):
    //    Lina + K&S + Dagon (+6 all + 200 HP + 350 mana) + Manta (+10 STR, +10 INT) = 1460 HP, 1145 mana.
    s.observe(lina).max_hp.assert_eq(1460);
    s.observe(lina).max_mana.assert_eq(1145);
    s.hero(lina).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(lina, 0);
    s.observe(ill0).max_hp.assert_eq(1460);
    s.observe(ill0).max_mana.assert_eq(1145);

    // 2. Break does NOT disable Kaya & Sange spell amp (+10% -> 320.1 dmg)!
    s.hero(lina).refresh().break_passives(2.s());
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Break preserves 10% spell amp -> 320.1",
            319..=321,
        ));

    // 3. Backpack immediately removes +16 STR (+320 HP -> 1140), +16 INT (+192 mana -> 953), and +10% spell amp (291 dmg).
    s.hero(lina).refresh().backpack("item_kaya_and_sange", 0);
    s.advance(100.ms());
    s.observe(lina).max_hp.assert_eq(1140);
    s.observe(lina).max_mana.assert_eq(953);
    let m2 = s.checkpoint();
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m2, foe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "backpack loses 10% spell amp -> 291",
            290..=292,
        ));

    // Wait 5.5s then return from backpack -> 6 s mute keeps bonuses off at +2s, restored at +6.5s!
    s.advance(5.5.s());
    s.hero(lina).unbackpack("item_kaya_and_sange", 0);
    s.advance(2.0.s());
    s.observe(lina).max_hp.assert_eq(1140);
    s.advance(4.5.s());
    s.observe(lina).max_hp.assert_eq(1460);

    // 4. Drop immediately removes +16 STR / +16 INT (move west to open ground clear of Manta illusions
    //    so the drop target is adjacent and resolves cleanly in 1 tick).
    s.hero(lina).at(dotaoss_testkit::arena_offset(-200, 0));
    s.advance(100.ms());
    s.hero(lina).drop_item(
        "item_kaya_and_sange",
        dotaoss_testkit::arena_offset(-170, 0),
    );
    s.advance(300.ms());
    s.observe(lina).max_hp.assert_eq(1140);
    s.observe(lina).max_mana.assert_eq(953);
}

#[test]
fn kaya_and_sange_spell_amp_does_not_stack_with_yasha_and_kaya() {
    // L1 Lina + K&S + Y&K + Dagon 1: still a single +10% spell amp on 400 magic vs L1 ES
    // (27.25% MR): 400 * 1.10 * 0.7275 = 320.1 (an additive 20% would give 349.2).
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_kaya_and_sange")
            .item("item_yasha_and_kaya")
            .item(ItemId::DAGON),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(500)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m, foe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data("single 10% spell amp: 320.1", 320..=321));
}

#[test]
fn kaya_and_sange_with_sange_and_yasha_slow_resistance_under_shivas_guard() {
    // L1 Lina + K&S + S&Y: 290 * 1.10 (S&Y MS) = 319 MS. Slow resistance does not stack: S&Y's
    // 30% supersedes K&S's 25%, so Shiva's -30% blast leaves 290 * (1.10 - 0.30 * 0.70) = 258.1 MS.
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_kaya_and_sange")
            .item("item_sange_and_yasha"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(300)
            .item("item_shivas_guard"),
    ])
    .passive()
    .build();

    s.observe(lina).move_speed.assert_eq(fx(319));
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(1.0.s());
    s.observe(lina).move_speed.assert_in(Interval::data(
        "290 * (1.10 - 0.30 * 0.70) = 258.1",
        fx(258)..=fx(259),
    ));
}

#[test]
fn kaya_and_sange_auto_combines_with_kaya_in_the_backpack() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_kaya"),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    s.hero(lina)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(100.ms());
    s.hero(lina).item("item_sange");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_kaya_and_sange")
        .has
        .assert_true();
    s.observe(lina).item("item_kaya").has.assert_false();
    s.observe(lina).item("item_sange").has.assert_false();
}
