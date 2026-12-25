//! Comprehensive parity tests for Chainmail (`item_chainmail`).
//!
//! Verified against live Dota 7.42a (`build 7029`): `+4` armor, physical damage mitigation,
//! duplicate stacking, backpack/drop/break/mute lifecycle, Manta illusion non-inheritance,
//! Phase Boots auto-combine, and Clockwerk's Armor Power Chainmail consumption.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Build 7029 `item_chainmail`: `+4` armor on equip (`3.5 -> 7.5` on Lina L1), stacks
/// additively (`2x -> 11.5`), and reduces physical attack damage from Pudge L1 (`70..=76`) from
/// `100/121` (`57..=63`) down to `20/29` (`48..=53`).
#[test]
fn chainmail_armor_stacking_and_physical_mitigation() {
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE).held().no_auto_attack(),
        Seat::dire(Hero::LINA).east(140).passive(),
    ]);
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(7, 2));

    // Bare hit vs 3.5 armor (ranged target -> zero innate melee damage block).
    let mark0 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe_damage_since(mark0, lina)
        .by_attack()
        .assert_in(Interval::data("Pudge 70..76 vs Lina 3.5 armor", 57..=63));

    // Equip 1x Chainmail (+4 armor -> 7.5 armor, factor 1 - 0.45/1.45 = 20/29).
    s.hero(lina).item("item_chainmail");
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(15, 2));
    let mark1 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe_damage_since(mark1, lina)
        .by_attack()
        .assert_in(Interval::data("Pudge 70..76 vs Lina 7.5 armor", 48..=53));

    // 2nd Chainmail stacks additively (+8 armor -> 11.5).
    s.hero(lina).item("item_chainmail");
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(23, 2));
}

/// Backpack immediately removes Chainmail armor, unbackpacking past 5s grace incurs 6s mute CD,
/// drop removes armor immediately, and Break / Mute do not disable passive armor.
#[test]
fn chainmail_backpack_drop_break_and_mute_lifecycle() {
    let (mut s, [pudge, _foe]) = duel(Seat::rad(Hero::PUDGE).item("item_chainmail"), sven_at(500));
    let base_armor = Fixed::from_ratio(13, 6);
    s.observe(pudge).armor.assert_eq(base_armor + fixed!(4));

    s.hero(pudge).break_passives(3.s()).mute(3.s());
    s.advance(0.5.s());
    s.observe(pudge).broken.assert_true();
    s.observe(pudge).muted.assert_true();
    s.observe(pudge).armor.assert_eq(base_armor + fixed!(4));
    s.advance(3.s());

    s.hero(pudge).backpack("item_chainmail", 0);
    s.advance(0.2.s());
    s.observe(pudge).armor.assert_eq(base_armor);
    s.advance(5.5.s());

    s.hero(pudge).unbackpack("item_chainmail", 0);
    s.advance(5.s());
    s.observe(pudge).armor.assert_eq(base_armor);
    s.advance(1.5.s());
    s.observe(pudge).armor.assert_eq(base_armor + fixed!(4));

    s.hero(pudge).drop_item("item_chainmail", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge).item("item_chainmail").has.assert_false();
    s.observe(pudge).armor.assert_eq(base_armor);
}

/// Manta illusions do NOT inherit raw `+4` bonus armor from Chainmail.
#[test]
fn chainmail_manta_illusion_does_not_inherit_bonus_armor() {
    let (mut s, [with_mail, control]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_manta")
            .item("item_chainmail"),
        Seat::dire(Hero::PUDGE).east(1200).item("item_manta"),
    ]);

    s.hero(with_mail).use_item("item_manta").until_completed();
    s.hero(control).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill_mail = s.illusion(with_mail, 0);
    let ill_ctrl = s.illusion(control, 0);

    // Pudge + Manta (+26 AGI): 13/6 + 26/6 = 39/6 = 6.5 armor. Hero with Chainmail has 10.5; illusion keeps 6.5.
    s.observe(with_mail)
        .armor
        .assert_eq(Fixed::from_ratio(39, 6) + fixed!(4));
    s.observe(ill_ctrl)
        .armor
        .assert_eq(Fixed::from_ratio(39, 6));
    s.observe(ill_mail)
        .armor
        .assert_eq(Fixed::from_ratio(39, 6));
}

/// Chainmail auto-combines with Boots of Speed + Blades of Attack into Phase Boots.
#[test]
fn chainmail_auto_combines_into_phase_boots() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE)
            .item("item_boots")
            .item("item_blades_of_attack"),
        sven_at(500),
    );
    s.observe(pudge).item("item_phase_boots").has.assert_false();

    s.hero(pudge).item("item_chainmail");
    s.advance(0.1.s());
    s.observe(pudge).item("item_phase_boots").has.assert_true();
    s.observe(pudge).item("item_chainmail").has.assert_false();
    // Phase Boots gives +4 armor (13/6 -> 37/6) and +55 melee MS (280 -> 335).
    s.observe(pudge)
        .armor
        .assert_eq(Fixed::from_ratio(13, 6) + fixed!(4));
    s.observe(pudge).move_speed.assert_eq(fixed!(335));
}

/// Clockwerk's Armor Power innate allows consuming Chainmail on self for permanent `+4` armor
/// that stacks across multiple Chainmails and persists through strong dispel and death.
#[test]
fn chainmail_clockwerk_armor_power_consumes_stacks_and_persists() {
    let (mut s, [clock, _foe]) = duel(
        Seat::rad(Hero::RATTLETRAP).item("item_chainmail"),
        sven_at(500),
    );
    let base_armor = fixed!(1) + Fixed::from_ratio(13, 6);

    s.observe(clock).armor.assert_eq(base_armor + fixed!(4));

    s.hero(clock)
        .use_item_on("item_chainmail", clock)
        .until_completed();
    s.observe(clock).item("item_chainmail").has.assert_false();
    s.observe(clock).armor.assert_eq(base_armor + fixed!(4));

    s.hero(clock).item("item_chainmail");
    s.observe(clock).armor.assert_eq(base_armor + fixed!(8));
    s.hero(clock)
        .use_item_on("item_chainmail", clock)
        .until_completed();
    s.observe(clock).item("item_chainmail").has.assert_false();
    s.observe(clock).armor.assert_eq(base_armor + fixed!(8));

    s.hero(clock).dispel(true, true);
    s.advance(0.2.s());
    s.observe(clock).armor.assert_eq(base_armor + fixed!(8));

    s.hero(clock).suicide();
    s.advance(0.2.s());
    s.observe(clock).alive.assert_false();
    s.hero(clock).respawn();
    s.advance(0.2.s());
    s.observe(clock).alive.assert_true();
    s.observe(clock).armor.assert_eq(base_armor + fixed!(8));
}

/// Non-Clockwerk heroes cannot activate Chainmail, Clockwerk cannot feed Chainmail to an ally,
/// and Muted Clockwerk cannot consume Chainmail.
#[test]
fn chainmail_consume_refusals_non_clockwerk_ally_and_muted() {
    let (mut s, [clock, ally, _foe]) = arena_passive([
        Seat::rad(Hero::RATTLETRAP).item("item_chainmail"),
        Seat::rad(Hero::PUDGE).east(150).item("item_chainmail"),
        sven_at(600),
    ]);

    s.hero(clock)
        .try_use_item_on("item_chainmail", ally)
        .allow_rejected();
    s.advance(0.3.s());
    s.observe(clock).item("item_chainmail").has.assert_true();
    s.observe(ally)
        .armor
        .assert_eq(Fixed::from_ratio(13, 6) + fixed!(4));

    s.hero(ally)
        .try_use_item_on("item_chainmail", ally)
        .allow_rejected();
    s.advance(0.3.s());
    s.observe(ally).item("item_chainmail").has.assert_true();

    s.hero(clock).mute(3.s());
    s.advance(0.2.s());
    s.hero(clock)
        .try_use_item_on("item_chainmail", clock)
        .allow_rejected();
    s.advance(0.3.s());
    s.observe(clock).item("item_chainmail").has.assert_true();
}

/// Break interaction with Clockwerk's consumed Chainmail armor and consuming while Broken.
#[test]
fn chainmail_clockwerk_break_interaction() {
    let (mut s, [clock, _foe]) = duel(
        Seat::rad(Hero::RATTLETRAP).item("item_chainmail"),
        sven_at(500),
    );
    let base_armor = fixed!(1) + Fixed::from_ratio(13, 6);

    s.hero(clock)
        .use_item_on("item_chainmail", clock)
        .until_completed();
    s.observe(clock).armor.assert_eq(base_armor + fixed!(4));

    s.hero(clock).break_passives(3.s());
    s.advance(0.3.s());
    s.observe(clock).broken.assert_true();
    s.observe(clock).armor.assert_eq(base_armor + fixed!(4));

    // Consuming a second Chainmail while Broken: check both engines against live 7029.
    s.hero(clock).item("item_chainmail");
    s.hero(clock)
        .try_use_item_on("item_chainmail", clock)
        .allow_rejected();
    s.advance(0.3.s());
    s.observe(clock).item("item_chainmail").has.assert_false();
    s.observe(clock).armor.assert_eq(base_armor + fixed!(8));
}

/// Clockwerk Manta illusion after consuming Chainmail: checks whether illusions inherit
/// consumed Chainmail bonus armor.
#[test]
fn chainmail_clockwerk_manta_illusion_after_consume() {
    let (mut s, [clock, _foe]) = duel(
        Seat::rad(Hero::RATTLETRAP)
            .item("item_manta")
            .item("item_chainmail"),
        sven_at(1200),
    );
    // Clockwerk L1 + Manta (+26 AGI): 1 + (13 + 26)/6 = 7.5 armor.
    let manta_base = fixed!(1) + Fixed::from_ratio(39, 6);

    s.hero(clock)
        .use_item_on("item_chainmail", clock)
        .until_completed();
    s.observe(clock).armor.assert_eq(manta_base + fixed!(4));

    s.hero(clock).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill = s.illusion(clock, 0);
    s.observe(ill).armor.assert_eq(manta_base);
}

/// Chainmail auto-combines into all remaining 7.42a upgrade recipes: Mekansm, Witch Blade,
/// Solar Crest, and Essence Distiller.
#[test]
fn chainmail_auto_combines_into_mekansm_witch_blade_solar_crest_and_essence_distiller() {
    let (mut s, [h_mek, h_wb, h_sc, h_ed, _]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_headdress")
            .item("item_recipe_mekansm"),
        Seat::rad(Hero::LINA)
            .east(120)
            .item("item_oblivion_staff")
            .item("item_recipe_witch_blade"),
        Seat::rad(Hero::SVEN)
            .east(240)
            .item("item_pavise")
            .item("item_wind_lace")
            .item("item_recipe_solar_crest"),
        Seat::rad(Hero::LION)
            .east(360)
            .item("item_urn_of_shadows")
            .item("item_wizard_hat")
            .item("item_recipe_essence_distiller"),
        sven_at(1200),
    ]);

    for (hero, result) in [
        (h_mek, "item_mekansm"),
        (h_wb, "item_witch_blade"),
        (h_sc, "item_solar_crest"),
        (h_ed, "item_essence_distiller"),
    ] {
        s.hero(hero).item("item_chainmail");
        s.advance(100.ms());
        s.observe(hero).item("item_chainmail").has.assert_false();
        s.observe(hero).item(result).has.assert_true();
    }
}
