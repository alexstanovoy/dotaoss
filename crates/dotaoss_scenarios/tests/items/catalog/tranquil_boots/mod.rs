//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Tranquil Boots
//! (`item_tranquil_boots`).

mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn tranquil_boots_combine_intact_broken_repair_and_refresher_non_repair() {
    // Tranquil Boots (`item_tranquil_boots`, cost 900):
    //   Components: item_boots + item_wind_lace + item_ring_of_regen (0-cost recipe).
    //   Intact: +65 MS, +14 HP regen/s.
    //   Broken (13.0s CD): +40 MS, +2 HP regen/s (7.42a Respite).
    //   Refresher Orb does NOT repair broken Tranquil Boots.
    // Lion L1: base MS 290, base HP regen = 0.5 + 18*0.1 = 2.3/s.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .item("item_energy_booster"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(400)
            .passive()
            .item("item_heart"),
    ])
    .build();

    // Auto-combine from 3 components.
    s.hero(lion)
        .item("item_boots")
        .item("item_wind_lace")
        .item("item_ring_of_regen");
    s.advance(200.ms());
    s.observe(lion)
        .item("item_tranquil_boots")
        .has
        .assert_true();
    s.observe(lion).move_speed.assert_eq(fx(355));

    // Intact HP regen over 5s from 200 -> 200 + 81.5 = 281..282.
    s.set_hp(lion, 200);
    s.advance(5.s());
    s.observe(lion).hp.assert_in(Interval::data(
        "Intact Tranquil Boots regen: (2.3 + 14) * 5s from 200 = 281.5",
        280..=283,
    ));

    // Attacking enemy hero breaks Tranquil Boots for 13s -> MS drops to 330, regen drops to 4.3/s.
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).hold();
    s.observe(lion).move_speed.assert_eq(fx(330));
    s.observe(lion)
        .item("item_tranquil_boots")
        .cooldown
        .assert_in(Interval::data(
            "Tranquil Boots 13s break CD right after attack",
            12.3.s()..=13.0.s(),
        ));

    // Refresher Orb (350 mana, Lion has 553 max mana with Energy Booster) does NOT repair Tranquils.
    // Drop Refresher right after using it so its +14 passive HP regen does not confound broken Tranquils regen.
    s.hero(lion).item("item_refresher");
    s.advance(100.ms());
    s.hero(lion).use_item("item_refresher").until_cast();
    s.observe(lion).move_speed.assert_eq(fx(330));
    s.hero(lion)
        .drop_item("item_refresher", dotaoss_testkit::arena_east(40));
    s.advance(400.ms());

    // Broken HP regen over 5s from 200 -> 200 + 21.5 = 221..222.
    s.set_hp(lion, 200);
    s.advance(5.s());
    s.observe(lion).hp.assert_in(Interval::data(
        "Broken Tranquil Boots regen: (2.3 + 2) * 5s from 200 = 221.5",
        220..=223,
    ));

    // Wait remaining ~8.5s -> repairs automatically back to 355 MS.
    s.advance(8.5.s());
    s.observe(lion).move_speed.assert_eq(fx(355));
}

#[test]
fn tranquil_boots_spell_damage_does_not_break_and_duplicate_stacking() {
    // 1. Spell damage does NOT break Tranquil Boots.
    // 2. Boots MS does NOT stack (Tranquil + Boots of Speed = max +65 MS), while 2x Tranquil Boots
    //    DOES stack +14 HP regen (+28 total).
    // 3. Break & Mute do NOT disable Tranquil Boots.
    // 4. Manta illusions carry BROKEN Tranquil Boots (+40 MS), so with Boots of Speed (+45) +
    //    Manta (+6% MS), hero has (290+65)*1.06 = 376.3 while illusion has (290+45)*1.06 = 355.1.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_tranquil_boots")
            .item("item_boots"),
        Seat::dire(HeroId::LION).level(1).east(400),
    ])
    .passive()
    .build();

    s.observe(lion).move_speed.assert_eq(fx(355));

    // Spell damage (150 magical) does NOT break Tranquil Boots.
    s.hero(foe).damage_on(lion, 150, DamageKind::Magical);
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(355));

    // Break + Mute do NOT disable Tranquil Boots.
    s.hero(lion).break_passives(2.s()).mute(2.s());
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(355));

    // 2nd Tranquil Boots: MS stays 355, HP regen stacks (+28 + 2.3 = 30.3/s -> +151.5 over 5s).
    s.hero(lion).item("item_tranquil_boots");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(355));
    s.set_hp(lion, 100);
    s.advance(5.s());
    s.observe(lion).hp.assert_in(Interval::data(
        "2x Tranquil Boots HP regen stacks: (2.3 + 28) * 5s from 100 = 251.5",
        250..=253,
    ));

    // Manta illusion gets broken Tranquil (+40) vs Boots of Speed (+45) -> (290 + 45) * 1.06 = 355.1!
    s.hero(lion).item("item_manta");
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(lion).move_speed.assert_in(Interval::data(
        "Hero with intact Tranquils (+65) + Manta (+6%): 355 * 1.06 = 376.3",
        Fixed::from_ratio(376, 1)..=Fixed::from_ratio(377, 1),
    ));
    s.observe(ill).move_speed.assert_in(Interval::data(
        "Manta illusion has broken Tranquils (+40 < Boots +45) + Manta (+6%): 335 * 1.06 = 355.1",
        Fixed::from_ratio(355, 1)..=Fixed::from_ratio(356, 1),
    ));
}

#[test]
fn tranquil_boots_sub_20_damage_hero_attack_still_breaks() {
    // Live Dota 7.42a (`7029`): any landed enemy attack breaks Tranquil Boots, whatever it deals;
    // the legacy KV `break_threshold = 20` gates nothing. A Lion L1 hero attack (48..54) on a
    // 33-armor tank (3 Platemails) deals 48..54 * (1 - 1.98 / 2.98) = 16.1..18.1 -> 17..19 HP
    // (live logged 19, 18 and 17 in three runs), yet the boots break (move_speed 355 -> 330).
    // Control: the same attacker with Sacred Relic deals >= 20 and breaks them; they repair after 13s.
    let (mut s, [tank, attacker]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .passive()
            .item("item_tranquil_boots")
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(500)
            .no_auto_attack()
            .item("item_relic"),
    ])
    .build();

    // Control: a >= 20 damage hero hit breaks Tranquil Boots.
    s.observe(tank).move_speed.assert_eq(fx(355));
    s.hero(attacker).attack(tank).until_hit_on(tank);
    s.hero(attacker).hold();
    s.observe(tank).move_speed.assert_eq(fx(330));

    // Drop the attacker back to a bare Lion attack and wait out the 13s break.
    s.hero(attacker).backpack("item_relic", 0);
    s.advance(13.5.s());
    s.observe(tank).move_speed.assert_eq(fx(355));

    // A plain Lion hit deals 17..19 (< 20) through 33 armor, and still breaks the boots.
    let m = s.checkpoint();
    s.hero(attacker).attack(tank).until_hit_on(tank);
    s.hero(attacker).hold();
    s.observe_damage_since(m, tank).assert_in(Interval::data(
        "Lion L1 attack 48..54 * (1 - 1.98/2.98) through 33 armor = 16.1..18.1",
        16..=19,
    ));
    s.observe(tank).move_speed.assert_eq(fx(330));
}

#[test]
fn tranquil_boots_barrier_absorbed_hero_attack_still_breaks() {
    // Live Dota 7.42a (`7029`): a landed enemy hero attack breaks Tranquil Boots even when a
    // barrier soaks all of it. Pavise's 250 physical barrier eats a Lion L1 hit
    // (48..54 * (1 - 0.36/1.36) = 35.3..39.7 at 6 armor), the tank loses 0 HP, and the boots
    // still break (move_speed 355 -> 330).
    // Control: the same absorbed hit leaves the tank's HP untouched.
    let (mut s, [tank, attacker]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .passive()
            .item("item_tranquil_boots")
            .item("item_pavise"),
        Seat::dire(HeroId::LION).level(1).east(500).no_auto_attack(),
    ])
    .build();

    s.hero(tank).use_item_on("item_pavise", tank).until_cast();
    s.observe(tank).move_speed.assert_eq(fx(355));
    // A fixed 1.5s window, not `until_hit_on`: the oracle's hit waiter sees HP loss only, so it
    // would keep waiting until the barrier breaks. Lion L1 (115 AS) lands its first hit ~1.0s in
    // (0.38s attack point + ~0.5s flight) and starts the next one after ~1.86s.
    let m = s.checkpoint();
    s.hero(attacker).attack(tank);
    s.advance(1.5.s());
    s.hero(attacker).hold();
    s.observe_damage_since(m, tank).assert_eq(0);
    s.observe(tank).hp.assert_eq(735);
    s.observe(tank).move_speed.assert_eq(fx(330));
}

#[test]
fn tranquil_boots_octarine_reduces_break_cd_and_ranged_disjoint_does_not_break() {
    // 1. Octarine Core (20% CDR) reduces Tranquil Boots 13.0s break cooldown to ~10.4s?
    //    Wait: Octarine Core is 25% CDR in 7.42a -> 13.0 * 0.75 = 9.75s (live probe: 9.8s!).
    // 2. Launching a ranged attack and having the target Blink to disjoint it does NOT break Tranquils.
    let (mut s, [sven, drow, pa]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_tranquil_boots")
            .item("item_octarine_core")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::DROW_RANGER)
            .east(-200)
            .item("item_tranquil_boots")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PHANTOM_ASSASSIN)
            .east(120)
            .item("item_blink")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // PA hits Sven once -> Octarine Core 20% CDR cuts 13.0s break CD to 10.4s.
    s.hero(pa).attack(sven).until_hit_on(sven);
    s.hero(pa).hold();
    s.observe(sven)
        .item("item_tranquil_boots")
        .cooldown
        .assert_in(Interval::data(
            "Octarine Core 20% CDR cuts Tranquil Boots 13s break CD to 10.4s",
            9.7.s()..=10.5.s(),
        ));

    // Move PA to 550u from Drow, Drow launches a ranged projectile, PA Blinks away to disjoint ->
    // Drow's Tranquil Boots stay intact (0s CD).
    s.hero(pa).at(dotaoss_testkit::arena_east(350)).hold();
    s.hero(drow).attack(pa);
    s.advance(450.ms());
    s.hero(pa)
        .use_item_on("item_blink", dotaoss_testkit::arena_east(1400))
        .until_cast();
    s.hero(drow).hold();
    s.advance(800.ms());
    s.observe(drow)
        .item("item_tranquil_boots")
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn tranquil_boots_illusion_attack_breaks_and_upgrading_to_bearing_clears_break() {
    let (mut s, [sven, pa]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_tranquil_boots")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PHANTOM_ASSASSIN)
            .east(140)
            .item("item_manta")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(pa).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu = s.illusion(pa, 0);
    s.unit(illu).hold();
    s.advance(100.ms());
    s.unit(illu).attack(sven).until_hit_on(sven);
    s.unit(illu).hold();
    s.observe(sven)
        .item("item_tranquil_boots")
        .cooldown
        .assert_in(Interval::data(
            "enemy illusion attack breaks Tranquils",
            11.5.s()..=13.0.s(),
        ));

    // Upgrading broken Tranquil Boots into Boots of Bearing clears the break cooldown.
    s.hero(sven)
        .item("item_ancient_janggo")
        .item("item_ring_of_tarrasque");
    s.advance(100.ms());
    s.observe(sven)
        .item("item_boots_of_bearing")
        .has
        .assert_true();
    s.observe(sven)
        .item("item_boots_of_bearing")
        .cooldown
        .assert_eq(0.s());
}
