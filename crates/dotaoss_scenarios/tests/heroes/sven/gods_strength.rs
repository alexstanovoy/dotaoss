//! God's Strength (`sven_gods_strength`) tests for Sven:
//! - Ranks 1..=3 white attack damage multiplier (+110/150/190%), CD (110/105/100s), mana (100/125/150),
//!   green item damage (Blades of Attack +9) & Wrath of God NOT multiplied,
//! - L15R (-12s CD -> 88s), L25R (+50% -> +240%),
//! - Slow resistance (+30% base, +50% with L10L vs Crystal Nova -30% MS slow + Manta +6% MS),
//! - Undispellable (basic dispel), dropping Reaver mid-buff dynamically updates white bonus,
//! - Manta illusion created during God's Strength does NOT inherit buff.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

#[test]
fn gods_strength_ranks_1_to_3_white_vs_green_talents_slow_resist_dispel_reaver_drop_and_manta() {
    let (mut s, [sven, cm]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(25)
            .item(ItemId::BLADES_OF_ATTACK)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(950)
            .level(7)
            .learn(Ab::CRYSTAL_NOVA, 2) // -30% MS slow for 5s
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // L25 Sven + Manta (+10 STR -> STR=118) + Blades of Attack (+9 green):
    // white = 38 + 118 = 156, Wrath = floor(118 * 0.40) = 47, green = 47 + 9 = 56 -> base avg = 212.
    let white = 156;
    let green = 56;
    s.observe(sven)
        .attack_damage
        .assert_in(Interval::data("L25 Sven bare avg dmg (212)", 211..=213));

    // Ranks 1..=3: +110/150/190% white damage, CD 110/105/100s (use `.until_cast()` since buff persists).
    for (cd_secs, pct) in [(110u64, 110), (105, 150), (100, 190)] {
        s.hero(sven)
            .learn(Ab::GODS_STRENGTH, 1)
            .refresh_hero(true, true);
        s.hero(sven).cast(Ab::GODS_STRENGTH).until_cast();
        s.observe(sven)
            .ability(Ab::GODS_STRENGTH)
            .cooldown
            .assert_in(Interval::data(
                "God's Strength rank CD",
                (cd_secs * 1000 - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        let exp = white + (white * pct) / 100 + green;
        s.observe(sven).attack_damage.assert_in(Interval::data(
            "God's Strength rank avg dmg",
            (exp - 2)..=(exp + 2),
        ));
        // Undispellable by basic dispel!
        s.dispel(sven, false, true);
        s.observe(sven).has_effect(Ef::GODS_STRENGTH).assert_true();
    }

    // Slow resist: bare Sven (325 MS) + Manta (+6% MS) with God's Strength 30% slow resist vs
    // R2 Crystal Nova (-30% MS slow -> effective -21% -> net -15% -> 325 * 0.85 = 276.25).
    // With L10L (+20% -> 50% slow resist -> effective -15% -> net -9% -> 325 * 0.91 = 295.75).
    s.hero(cm).at(arena_east(500)).hold();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(0))
        .until_cast();
    s.advance(150.ms());
    let ms30 = ((325.0_f64 * (1.0 + 0.06 - 0.30 * 0.70)) * 65536.0).round() as i32;
    s.observe(sven).move_speed.assert_in(Interval::data(
        "God's Strength 30% slow resist vs -30% Nova (276.25)",
        Fixed { raw: ms30 - 600 }..=Fixed { raw: ms30 + 600 },
    ));
    s.dispel(sven, false, false);

    // L10L (+20% slow resist -> 50%), L15R (-12s CD -> 88s), L25R (+50% -> +240% white = 586)!
    s.hero(sven)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true)
        .cast(Ab::GODS_STRENGTH)
        .until_cast();
    s.observe(sven)
        .ability(Ab::GODS_STRENGTH)
        .cooldown
        .assert_in(Interval::data(
            "L15R God's Strength 88s CD",
            87.5.s()..=88.0.s(),
        ));
    let exp_240 = white + (white * 240) / 100 + green;
    s.observe(sven).attack_damage.assert_in(Interval::data(
        "L25R God's Strength +240% white (~586)",
        (exp_240 - 2)..=(exp_240 + 2),
    ));

    s.hero(cm)
        .refresh_hero(true, true)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(0))
        .until_cast();
    s.advance(150.ms());
    let ms50 = ((325.0_f64 * (1.0 + 0.06 - 0.30 * 0.50)) * 65536.0).round() as i32;
    s.observe(sven).move_speed.assert_in(Interval::data(
        "L10L God's Strength 50% slow resist vs -30% Nova (295.75)",
        Fixed { raw: ms50 - 600 }..=Fixed { raw: ms50 + 600 },
    ));
    s.dispel(sven, false, false);

    // Dropping Reaver (+25 STR) mid-God's Strength dynamically recalculates white damage (not snapshotted)!
    s.hero(sven).item("item_reaver");
    s.advance(100.ms());
    let white_rv = white + 25;
    let wrath_rv = ((118 + 25) * 40) / 100;
    let exp_rv = white_rv + (white_rv * 240) / 100 + wrath_rv + 9;
    s.observe(sven).attack_damage.assert_in(Interval::data(
        "God's Strength + Reaver (+25 STR) (~681)",
        (exp_rv - 3)..=(exp_rv + 3),
    ));
    s.hero(sven).drop_item("item_reaver", arena_offset(0, 60));
    s.advance(200.ms());
    s.observe(sven).attack_damage.assert_in(Interval::data(
        "Dropping Reaver mid-God's Strength drops damage back to ~586",
        (exp_240 - 3)..=(exp_240 + 3),
    ));

    // Manta illusion created during God's Strength: does NOT inherit God's Strength buff!
    s.hero(cm).at(arena_east(950)).hold();
    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(sven, 0);
    let illu1 = s.illusion(sven, 1);
    s.unit(illu0).hold();
    s.unit(illu1).hold();
    s.observe(illu0)
        .has_effect(Ef::GODS_STRENGTH)
        .assert_false();
}

#[test]
fn gods_strength_ends_on_aegis_death_and_does_not_persist_after_reincarnation() {
    // Live Dota 7029: God's Strength is lost on death even when reincarnating via Aegis of the
    // Immortal (`has_effect(GODS_STRENGTH) == false` after reincarnation).
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(18)
            .learn(Ab::GODS_STRENGTH, 3)
            .item(ItemId::AEGIS)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(200)
            .item(ItemId::RAPIER)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();

    s.hero(sven)
        .cast(Ab::GODS_STRENGTH)
        .until_effect(sven, Ef::GODS_STRENGTH);
    s.observe(sven).has_effect(Ef::GODS_STRENGTH).assert_true();

    // Die via enemy attack with Aegis, then wait past 5s reincarnation.
    s.set_hp(sven, 1);
    s.hero(foe).attack(sven).until_hit_on(sven);
    s.hero(foe).stop();
    s.advance(5.5.s());
    s.observe(sven).alive.assert_true();
    s.observe(sven).has_effect(Ef::GODS_STRENGTH).assert_false();
}
