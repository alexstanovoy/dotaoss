//! Base stats, level growth, and Spider's Milk innate tests for Broodmother.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, offset,
};

use super::{brood_passive_vs, brood_vs, spawn_single_spiderling};
use dotaoss_scenarios::helpers::fx;

#[test]
fn broodmother_base_stats_level_1_and_per_level_growth() {
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 500, 1, &[]);

    // Dota 7.42a build 7029:
    // STR 18 (+2.9), AGI 20 (+3.4), INT 18 (+2.0), AGI primary.
    // HP = 200 + 18*20 = 560, Mana = 75 + 18*12 = 291, Armor = -1 + 20/6 = 7/3.
    // MS = 285, Base Dmg = 27..33 + 20 = 47..53 -> avg 50.
    s.observe(b).max_hp.assert_eq(560);
    s.observe(b).max_mana.assert_eq(291);
    s.observe(b)
        .armor
        .assert_ratio(7, 3, "L1 Brood armor -1 + 20/6");
    s.observe(b).move_speed.assert_eq(fx(285));
    s.observe(b).attack_damage.assert_eq(50);
    s.observe(b)
        .ability(Ab::INSATIABLE_HUNGER)
        .level
        .assert_eq(0);

    // L10 (+9 level-ups):
    // STR = floor(18 + 9*2.9) = 44 -> HP = 1080
    // AGI = 20 + 9*3.4 = 50.6 -> Armor = -1 + 50.6/6 = 223/30, Avg damage = 30 + 50 = 80
    // INT = 36 -> Mana = 507
    s.hero(b).level(10);
    s.advance(100.ms());
    s.observe(b).max_hp.assert_eq(1080);
    s.observe(b).max_mana.assert_eq(507);
    s.observe(b)
        .armor
        .assert_ratio(223, 30, "L10 Brood armor -1 + 50.6/6");
    s.observe(b).attack_damage.assert_eq(80);
    s.observe(b).move_speed.assert_eq(fx(285));
}

#[test]
fn broodmother_exact_integer_agi_growth_at_l11_and_l21() {
    // Live Dota 7029: AGI = 20 + 10 * 3.4 = 54.0 at L11 and 20 + 20 * 3.4 = 88.0 at L21 (float32 rounds
    // 10 * 3.4f to exactly 34), so attack damage is 30 + 54 = 84 and 30 + 88 = 118.
    // The armor gap (7.99998 vs 8.0) is below the oracle's float tolerance; the damage gap is the visible one.
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 500, 1, &[]);
    // In-test controls passing in both engines: L1 (50 dmg) and L10 (80 dmg, AGI 50.6 is not a whole number).
    s.observe(b).attack_damage.assert_eq(50);
    s.hero(b).level(10);
    s.advance(100.ms());
    s.observe(b).attack_damage.assert_eq(80);

    s.hero(b).level(11);
    s.advance(100.ms());
    s.observe(b).max_hp.assert_eq(1140);
    s.observe(b).max_mana.assert_eq(531);
    s.observe(b).attack_damage.assert_eq(84);
    s.observe(b).armor.assert_eq(fx(8));

    s.hero(b).level(21);
    s.advance(100.ms());
    s.observe(b).max_hp.assert_eq(1720);
    s.observe(b).max_mana.assert_eq(771);
    s.observe(b).attack_damage.assert_eq(118);
    s.observe(b)
        .armor
        .assert_ratio(41, 3, "L21 Brood armor -1 + 88/6");
}

#[test]
fn broodmother_spiders_milk_innate_reports_level_1_at_spawn() {
    let (s, [b, _]) = brood_passive_vs(HeroId::AXE, 500, 1, &[]);
    // In-test control passing in both engines.
    s.observe(b).max_hp.assert_eq(560);
    s.observe(b)
        .ability(Ab::INSATIABLE_HUNGER)
        .level
        .assert_eq(0);
    // Live Dota 7029 reports level 1 for innate broodmother_spiders_milk. dotaoss grants it level 1
    // (`AbilityBook::grant`), but the hidden slot never reaches the wire, so the observer reads 0.
    s.observe(b).ability(Ab::SPIDERS_MILK).level.assert_eq(1);
}

#[test]
fn broodmother_spiders_milk_l10_hero_kill_timeline_and_undispellable() {
    // L10 Brood (no level-up on killing L1 Lion) natural HP regen = 0.25 + 44*0.1 = 4.65/s.
    // Dire Lion L1 max_hp = 560. At L10: 3.9% * 560 = 21.84 HP/tick (every 0.5s for 3.0s).
    let (mut s, [b, foe]) = brood_vs(HeroId::LION, 130, 10, &[]);
    s.hero(b).item(ItemId::MANTA); // Basic dispel with zero HP regen
    s.set_hp(b, 100);
    s.set_hp(foe, 1);

    s.hero(b).attack(foe);
    s.wait_death(foe);
    s.hero(b).stop();
    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();

    let hp0 = s.observe(b).hp;

    // Basic dispel (Manta) does NOT remove Spider's Milk.
    s.hero(b).use_item(ItemId::MANTA).until_cast();
    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();

    // Timeline: 4 reads across 3.0s duration (0.7s, 1.7s, 2.7s, 3.3s).
    s.advance(700.ms());
    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();
    (s.observe(b).hp - hp0.clone()).assert_in(Interval::data(
        "1 tick (~21.8) + 0.7s regen (~3.3)",
        23..=27,
    ));

    s.advance(1.s()); // 1.7s
    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();
    (s.observe(b).hp - hp0.clone()).assert_in(Interval::data(
        "3 ticks (~65.5) + 1.7s regen (~7.9)",
        70..=77,
    ));

    s.advance(1.s()); // 2.7s
    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();
    (s.observe(b).hp - hp0.clone()).assert_in(Interval::data(
        "5 ticks (~109.2) + 2.7s regen (~12.6)",
        116..=126,
    ));

    s.advance(600.ms()); // 3.3s
    s.observe(b)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();
    (s.observe(b).hp - hp0).assert_in(Interval::data(
        "6 ticks (~131) + 3.3s regen (~15.3)",
        140..=151,
    ));
}

#[test]
fn broodmother_spiders_milk_hero_level_scaling_and_creep_penalty() {
    // L10 Brood: 3.9% hero rate, 40% creep penalty -> 2.34% creep rate.
    // Place foe far initially so Brood never auto-acquires foe after killing creep!
    let (mut s, [b, foe]) = brood_vs(HeroId::LION, 1200, 10, &[]);
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(-130));
    s.unit(creep).hold();
    s.set_hp(b, 100);
    s.set_hp(creep, 1);

    s.hero(b).attack(creep);
    s.wait_for_death(creep, 2.s());
    s.hero(b).stop();
    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();
    let hp_creep0 = s.observe(b).hp;
    s.advance(3.3.s());
    s.observe(b)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();
    (s.observe(b).hp - hp_creep0).assert_in(Interval::data(
        "L10 creep Spider's Milk 6 ticks (72..78) + 3.3s L10 regen (~15)",
        85..=96,
    ));

    // Level to 20: STR = 73 -> regen = 7.55/s -> 3.3s = ~25 HP.
    // L20 rate = 4.9% * 560 = 27.44/tick -> 6 ticks = 162..165 + ~25 regen.
    s.hero(b).level(20);
    s.hero(foe).at(arena_east(130)).hold();
    s.set_hp(b, 100);
    s.set_hp(foe, 1);
    s.hero(b).attack(foe);
    s.wait_death(foe);
    s.hero(b).stop();
    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();
    let hp_hero0 = s.observe(b).hp;
    s.advance(3.3.s());
    s.observe(b)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();
    (s.observe(b).hp - hp_hero0).assert_in(Interval::data(
        "L20 Lion Spider's Milk 6 ticks (162..165) + 3.3s L20 regen (~25)",
        184..=194,
    ));
}

#[test]
fn broodmother_spiders_milk_stacks_independently_across_kills() {
    let (mut s, [b, lion]) = brood_vs(HeroId::LION, 120, 10, &[]);
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(-120));
    s.unit(creep).hold();
    s.set_hp(b, 50);
    s.set_hp(lion, 1);
    s.set_hp(creep, 1);

    let hp0 = s.observe(b).hp;
    s.hero(b).attack(lion);
    s.wait_death(lion);
    s.hero(b).stop();
    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();
    s.hero(b).attack(creep);
    s.wait_for_death(creep, 2.s());
    s.hero(b).stop();
    s.advance(3.5.s());
    s.observe(b)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();
    // Live reads 231, or 209 when the last beat does not come; the fraction that `dotaoss` drops is
    // `broodmother_spiders_milk_beats_do_not_drop_their_fraction`'s.
    (s.observe(b).hp - hp0).assert_in(Interval::data(
        "stacked L10 Lion + creep Spider's Milk (~202..209) + ~4.5s regen (~21)",
        209..=236,
    ));
}

#[test]
fn broodmother_spiders_milk_break_disables_trigger_and_allied_kill_ignored() {
    let (mut s, [b, friend, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER).held().no_auto_attack(),
        Seat::rad(HeroId::LION).east(220).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(130).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(350).held().no_auto_attack(),
    ])
    .build();

    // Allied hero kill does NOT trigger Spider's Milk.
    s.set_hp(b, 150);
    s.set_hp(foe2, 1);
    s.hero(friend).attack(foe2);
    s.wait_death(foe2);
    s.hero(friend).stop();
    s.observe(b)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();
    s.observe(friend)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();

    // Break disables Spider's Milk when Broodmother scores the kill.
    s.apply_silver_edge_break(b);
    s.observe(b).broken.assert_true();
    s.set_hp(foe1, 1);
    s.hero(b).attack(foe1);
    s.wait_death(foe1);
    s.hero(b).stop();
    s.observe(b)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();
}

#[test]
fn broodmother_spiders_milk_spiderling_kill_heals_brood_and_spider_not_ally() {
    let (mut s, [b, friend, victim]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(10)
            .learn(Ab::SPAWN_SPIDERLINGS, 1)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .at(arena_offset(250, 120))
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(360, 0))
            .held()
            .no_auto_attack(),
    ])
    .build();

    let sp = spawn_single_spiderling(&mut s, b, arena_offset(180, -100), 1, 0);
    s.unit(sp).at(arena_offset(280, 0)).hold();
    s.wait_effect_end(b, Ef::SPIDERS_MILK_HEAL);
    s.wait_for_unit_effect_end(sp, Ef::SPIDERS_MILK_HEAL, 4.s());

    s.set_hp(b, 200);
    s.set_hp(sp, 100);
    s.set_hp(victim, 1);

    s.unit(sp).attack(victim);
    s.wait_death(victim);
    s.unit(sp).stop();

    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();
    s.observe(sp)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_true();
    s.observe(friend)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();

    let hp_b0 = s.observe(b).hp;
    let hp_sp0 = s.observe(sp).hp;
    s.advance(3.3.s());
    (s.observe(b).hp - hp_b0).assert_in(Interval::data(
        "L10 Spider's Milk 6 ticks (126..131) + 3.3s regen (~15)",
        138..=150,
    ));
    (s.observe(sp).hp - hp_sp0).assert_in(Interval::data(
        "Spiderling Spider's Milk 6 ticks (126..131) + 3.3s spider regen (6..7)",
        130..=142,
    ));
}

#[test]
fn broodmother_spiders_milk_killer_distance_and_corpse_aoe_boundaries() {
    // kill_heal_aoe = 900. Space all three targets well apart along the clear corridor so spiderlings
    // never collide with or auto-acquire another target.
    let (mut s, [b, far_c, near_c, shared_c]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(10)
            .learn(Ab::SPAWN_SPIDERLINGS, 1)
            .passive(),
        Seat::dire(HeroId::LION).east(960).passive(),
        Seat::dire(HeroId::SHADOW_DEMON)
            .at(arena_offset(850, 80))
            .passive(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).east(600).passive(),
    ])
    .build();

    let sp_near = spawn_single_spiderling(&mut s, b, arena_offset(180, 0), 1, 0);
    s.unit(sp_near).at(arena_offset(180, 0)).hold();
    let sp_far = spawn_single_spiderling(&mut s, b, arena_offset(-200, 0), 1, 1);
    s.unit(sp_far).at(arena_offset(-200, 0)).hold();
    s.wait_effect_end(b, Ef::SPIDERS_MILK_HEAL);
    s.wait_for_unit_effect_end(sp_near, Ef::SPIDERS_MILK_HEAL, 4.s());
    s.wait_for_unit_effect_end(sp_far, Ef::SPIDERS_MILK_HEAL, 4.s());

    // 1. Killer <= 900 (885, 0), corpse > 900 (960, 0): heals sp_near, NOT Brood.
    s.unit(sp_near).at(arena_east(885)).hold();
    s.set_hp(far_c, 1);
    s.unit(sp_near).attack(far_c);
    s.wait_death(far_c);
    s.unit(sp_near).stop();
    s.observe(sp_near)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_true();
    s.observe(b)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();

    // 2. Killer > 900 (925, 80 -> dist 928), corpse <= 900 (850, 80 -> dist 854): NO trigger.
    s.unit(sp_far).at(arena_offset(925, 80)).hold();
    s.set_hp(near_c, 1);
    s.unit(sp_far).attack(near_c);
    s.wait_death(near_c);
    s.unit(sp_far).stop();
    s.observe(b)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();
    s.observe(sp_far)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();

    // 3. Both <= 900 (killer at 525, corpse at 600): heals BOTH Brood and sp_near.
    s.wait_for_unit_effect_end(sp_near, Ef::SPIDERS_MILK_HEAL, 4.s());
    s.unit(sp_near).at(arena_east(525)).hold();
    s.set_hp(shared_c, 1);
    s.unit(sp_near).attack(shared_c);
    s.wait_death(shared_c);
    s.unit(sp_near).stop();
    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();
    s.observe(sp_near)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_true();
}

#[test]
fn broodmother_spiders_milk_gleipnir_aoe_probe_and_skadi_anti_heal() {
    // Gleipnir (`item_gungir`) gives +60 AoE in 7.42a -> kill_heal_aoe = 900 + 60 = 960.
    // Check live Dota 7029: does corpse at 940u (outside 900, inside 960) heal Brood with Gleipnir?
    // Also check Eye of Skadi restoration reduction on Spider's Milk!
    let (mut s, [b, foe, skadi_foe]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(10)
            .learn(Ab::SPAWN_SPIDERLINGS, 1)
            .item("item_gungir")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(940).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .item("item_skadi")
            .held()
            .no_auto_attack(),
    ])
    .build();
    let sp = spawn_single_spiderling(&mut s, b, arena_offset(-200, 0), 1, 0);
    s.wait_effect_end(b, Ef::SPIDERS_MILK_HEAL);

    // 1. Gleipnir +60 AoE: killer at 870 (<900), corpse at 940 (>900, <960).
    s.unit(sp).at(arena_east(870)).hold();
    s.set_hp(b, 200);
    s.set_hp(foe, 1);
    s.unit(sp).attack(foe);
    s.wait_death(foe);
    s.unit(sp).stop();
    // Control: spiderling always gets milk (corpse is 70u away).
    s.observe(sp)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_true();
    // Check Brood at 940u from corpse with Gleipnir (+60 AoE):
    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();

    // 2. Skadi anti-heal (-40% restoration reduction for 3.0s) applied to Brood right before creep kill!
    s.wait_effect_end(b, Ef::SPIDERS_MILK_HEAL);
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, offset(ARENA_WEST, -130, 0));
    s.unit(creep).hold();
    s.set_hp(b, 400);
    s.set_hp(creep, 1);
    s.hero(skadi_foe).attack(b).until_hit_on(b);
    s.hero(skadi_foe).stop();
    s.hero(b).attack(creep);
    s.wait_for_death(creep, 2.s());
    s.hero(b).stop();
    let hp0 = s.observe(b).hp;
    // Unreduced L10 creep kill over 3.3s = ~90 HP (77 milk + 15 regen). Under Skadi (-40% for 3s) = ~55..62 HP!
    s.advance(3.3.s());
    s.observe(b)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();
    (s.observe(b).hp - hp0).assert_in(Interval::data(
        "L10 creep Spider's Milk under Skadi -40% restoration (~48..55) + reduced regen (~10)",
        52..=68,
    ));
}

/// A beat heals 3.9% of the fallen hero's 560 health: 21.84. Live 7029 gives it whole and `dotaoss`
/// 21 of it. The read falls between the fifth beat and the sixth.
#[test]
fn broodmother_spiders_milk_beats_do_not_drop_their_fraction() {
    let (mut s, [b, foe]) = brood_vs(HeroId::LION, 130, 10, &[]);
    s.set_hp(b, 100);
    s.set_hp(foe, 1);
    s.hero(b).attack(foe);
    s.wait_death(foe);
    s.hero(b).stop();
    let before = s.observe(b).hp;
    s.advance(700.ms());
    (s.observe(b).hp - before.clone())
        .assert_in(Interval::data("one beat and 0.7 s of regen", 24..=25));
    s.advance(2067.ms());
    s.observe(b).has_effect(Ef::SPIDERS_MILK_HEAL).assert_true();
    (s.observe(b).hp - before).assert_in(Interval::data(
        "5 * 21.84 and 2.8 s of 4.65 regen",
        122..=123,
    ));
}

#[test]
fn spiders_milk_is_not_drawn_off_an_illusion() {
    let (mut s, [brood, sven]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(700)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let image = s.illusion(sven, 0);
    s.unit(image).at(arena_east(130)).hold();
    s.unit(image).disarm_self(20.s());
    s.set_hp(image, 5);
    s.hero(brood).attack(image);
    s.wait_for_death(image, 3.s());
    s.hero(brood).hold();

    s.observe(brood)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_false();

    // Control: killing a plain enemy creep grants Spider's Milk.
    let creep = s.spawn_demo_melee_creep(brood, Team::Dire, arena_east(130));
    s.unit(creep).hold();
    s.set_hp(creep, 5);
    s.hero(brood).attack(creep);
    s.wait_for_death(creep, 3.s());
    s.observe(brood)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_true();
}
