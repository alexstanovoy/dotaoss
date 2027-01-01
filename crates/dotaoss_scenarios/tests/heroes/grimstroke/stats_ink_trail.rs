//! Base stats, level 1–30 growth, and Ink Trail innate tests for Grimstroke (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::idle_spirit_bear_at;
use dotaoss_scenarios::helpers::prelude::{dire, duel};
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east};

use super::{fx, grim_passive_vs, grim_vs};

#[test]
fn grimstroke_base_stats_level_1_and_per_level_growth() {
    // Build 7029: INT primary, STR 21 (+2.4), AGI 18 (+1.9), INT 25 (+3.8),
    // base armor 0, base damage 24..=28 (avg 26 + 25 = 51), MS 290.
    // L1: HP = 200 + 21*20 = 620, Mana = 75 + 25*12 = 375, Armor = 18/6 = 3.0.
    let (mut s, [g, _]) = grim_passive_vs(HeroId::LION, 600, 1, &[]);
    s.observe(g).max_hp.assert_eq(620);
    s.observe(g).max_mana.assert_eq(375);
    s.observe(g).armor.assert_eq(fx(3));
    s.observe(g).attack_damage.assert_eq(51);
    s.observe(g).move_speed.assert_eq(fx(290));

    // L6 (+5): STR 33 (860 HP), INT 44 (603 Mana, 70 avg dmg).
    s.hero(g).level(6);
    s.advance(100.ms());
    s.observe(g).max_hp.assert_eq(860);
    s.observe(g).max_mana.assert_eq(603);
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 43.9999962 and loses the
    // point (live 69). The exact decimal is whole: 70.
    s.observe(g).attack_damage.assert_eq(70);

    // L10 (+9): STR 42.6 -> 42 (1040 HP), AGI 35.1 (armor 35.1/6 = 5.85), INT 59.2 -> 59 (783 Mana, avg 85).
    s.hero(g).level(10);
    s.advance(100.ms());
    s.observe(g).max_hp.assert_eq(1040);
    s.observe(g).max_mana.assert_eq(783);
    s.observe(g)
        .armor
        .assert_ratio(117, 20, "L10 Grimstroke armor 35.1/6 = 5.85");
    s.observe(g).attack_damage.assert_eq(85);

    // L11 (+10): STR 45 (1100 HP), INT 63 (831 Mana, 89 avg dmg).
    s.hero(g).level(11);
    s.advance(100.ms());
    s.observe(g).max_hp.assert_eq(1100);
    s.observe(g).max_mana.assert_eq(831);
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 62.9999924 and loses the
    // point (live 88). The exact decimal is whole: 89.
    s.observe(g).attack_damage.assert_eq(89);

    // L20 (+19): STR 66.6 -> 66 (1520 HP), INT 97.2 -> 97 (1239 Mana, avg 123).
    s.hero(g).level(20);
    s.advance(100.ms());
    s.observe(g).max_hp.assert_eq(1520);
    s.observe(g).max_mana.assert_eq(1239);
    s.observe(g).attack_damage.assert_eq(123);

    // L30 (+29): STR 90.6 -> 90 (2000 HP), INT 135.2 -> 135 (1695 Mana, avg 161).
    s.hero(g).level(30);
    s.advance(100.ms());
    s.observe(g).max_hp.assert_eq(2000);
    s.observe(g).max_mana.assert_eq(1695);
    s.observe(g).attack_damage.assert_eq(161);
}

#[test]
fn grimstroke_exact_l21_attack_damage_q16_truncation() {
    // Control at L1: INT 25 -> avg damage 26 + 25 = 51 in both engines.
    // L21 (+20): INT = 25 + 20 * 3.8 = 101.0 -> live 7029 avg attack_damage = 127.
    let (mut s, [g, _]) = grim_passive_vs(HeroId::LION, 600, 1, &[]);
    s.observe(g).attack_damage.assert_in(Interval::data(
        "Control: L1 Grimstroke avg damage = 51",
        51..=51,
    ));

    s.hero(g).level(21);
    s.advance(100.ms());
    s.observe(g).max_hp.assert_eq(1580);
    s.observe(g).max_mana.assert_eq(1287);
    s.observe(g).attack_damage.assert_in(Interval::data(
        "L21 Grimstroke INT=101 -> avg damage 26 + 101 = 127",
        127..=127,
    ));
}

#[test]
fn grimstroke_ink_trail_innate_reports_level_1_at_spawn() {
    let (s, [g, _]) = grim_passive_vs(HeroId::LION, 600, 1, &[]);
    s.observe(g).ability(Ab::STROKE_OF_FATE).level.assert_eq(0);
    s.observe(g).ability(Ab::INK_TRAIL).level.assert_eq(1);
}

#[test]
fn grimstroke_ink_trail_triggers_on_spells_expires_dispels_and_respects_break() {
    // Place foe at 200u so default curved Stroke hits in both engines!
    let (mut s, [grim, sd]) = grim_vs(
        HeroId::SHADOW_DEMON,
        200,
        10,
        &[(Ab::STROKE_OF_FATE, 1), (Ab::PHANTOMS_EMBRACE, 1)],
    );
    s.hero(sd).item(ItemId::LOTUS_ORB).item(ItemId::HEART);

    // 1. Stroke of Fate applies Ink Trail for 4.0s.
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(200))
        .until_damage_on(sd);
    s.advance(100.ms());
    s.observe(sd).has_effect(Ef::INK_TRAIL_DEBUFF).assert_true();

    // Still active at 3.5s, gone by 4.3s.
    s.advance(3.4.s());
    s.observe(sd).has_effect(Ef::INK_TRAIL_DEBUFF).assert_true();
    s.advance(900.ms());
    s.observe(sd)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();

    // 2. Basic dispel (Lotus Orb self-cast) removes Ink Trail.
    s.hero(grim)
        .refresh()
        .cast_on(Ab::STROKE_OF_FATE, arena_east(200))
        .until_damage_on(sd);
    s.advance(100.ms());
    s.observe(sd).has_effect(Ef::INK_TRAIL_DEBUFF).assert_true();
    s.hero(sd).use_item_on(ItemId::LOTUS_ORB, sd).until_cast();
    s.advance(100.ms());
    s.observe(sd)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();

    // 3. Break suppresses Ink Trail application from Stroke of Fate.
    s.apply_silver_edge_break(grim);
    s.observe(grim).broken.assert_true();
    s.hero(grim)
        .refresh()
        .cast_on(Ab::STROKE_OF_FATE, arena_east(200))
        .until_damage_on(sd);
    s.advance(100.ms());
    s.observe(sd)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();
}

#[test]
fn grimstroke_ink_trail_does_not_apply_on_basic_attack() {
    // Control: Stroke of Fate applies Ink Trail (true in both engines) and expires after 4.0s.
    // Basic attack: live Dota 7029 does NOT apply Ink Trail on Grimstroke's basic attacks (false).
    let (mut s, [grim, lion]) = grim_vs(HeroId::LION, 200, 10, &[(Ab::STROKE_OF_FATE, 1)]);
    s.hero(lion).item(ItemId::HEART);

    // Control: Stroke of Fate applies Ink Trail.
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(200))
        .until_damage_on(lion);
    s.advance(100.ms());
    s.observe(lion)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_true();
    s.advance(4.2.s());
    s.observe(lion)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();

    // Basic attack does NOT apply Ink Trail on live Dota 7029!
    s.hero(grim).attack(lion).until_hit_on(lion);
    s.hero(grim).stop();
    s.advance(150.ms());
    s.observe(lion)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();
}

#[test]
fn grimstroke_ink_trail_does_not_apply_on_item_damage() {
    // Live Dota 7029 applies Ink Trail only from Grimstroke's damaging abilities: his basic attacks
    // (above), Dark Portrait attacks and Soulbind never apply it, and neither does his own Dagon.
    let (mut s, [grim, lion]) = grim_vs(HeroId::LION, 200, 10, &[(Ab::STROKE_OF_FATE, 1)]);
    s.hero(grim).item(ItemId::DAGON);
    s.hero(lion).item(ItemId::HEART);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(grim).use_item_on(ItemId::DAGON, lion).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m, lion)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Control: Dagon 1 lands (400 Magical * 0.72625 Lion MR = 291)",
            286..=295,
        ));
    s.observe(lion)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();

    // Control: Stroke of Fate (a damaging Grimstroke ability) applies Ink Trail.
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(200))
        .until_damage_on(lion);
    s.advance(100.ms());
    s.observe(lion)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_true();
}

#[test]
fn grimstroke_ink_trail_damage_reduction_on_attacks_spells_and_ally_scope() {
    // Apply Ink Trail via Stroke of Fate on Lion (with Rapier + Dagon 1), then verify:
    // 1. Baseline Lion+Rapier hit on L20 Grimstroke (armor 9.017 -> phys mult 0.6489): 404..=410 * 0.6489 = 262..=266.
    // 2. With L20 Ink Trail (-15%): 262..=266 * 0.85 = 222..=227.
    // 3. With L20 Ink Trail (-15%) on Lion Dagon 1 (L20 Grim MR 0.3715 -> 252 base -> ~214 reduced!).
    // 4. Lion hit on Grimstroke's ally Lion (L20 armor 8.383 -> phys mult 0.6654 -> 269..=273 unreduced):
    //    Ink Trail only reduces damage dealt TO Grimstroke, NOT to allies!
    let (mut s, [grim, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(20)
            .learn(Ab::STROKE_OF_FATE, 1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .offset(0, 200)
            .level(20)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .item(ItemId::RAPIER)
            .item(ItemId::DAGON)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Baseline attack from Lion onto L20 Grimstroke (no Ink Trail).
    let m_base = s.checkpoint();
    s.hero(lion).attack(grim).until_hit_on(grim);
    s.hero(lion).stop();
    s.observe_damage_since(m_base, grim)
        .by_attack()
        .assert_in(Interval::data(
            "Baseline Lion+Rapier hit on L20 Grimstroke (404..=410 * 0.6489)",
            261..=268,
        ));

    // 2. Apply L20 Ink Trail via Stroke of Fate, then test Lion attack + Dagon on Grimstroke!
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(200))
        .until_damage_on(lion);
    s.advance(100.ms());
    s.observe(lion)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_true();

    let m_red = s.checkpoint();
    s.hero(lion).attack(grim).until_hit_on(grim);
    s.hero(lion).stop();
    s.observe_damage_since(m_red, grim)
        .by_attack()
        .assert_in(Interval::data(
            "L20 Ink Trail (-15%) reduces Lion+Rapier hit on Grimstroke (~224 vs ~265)",
            221..=229,
        ));

    let m_dag = s.checkpoint();
    s.hero(lion).use_item_on(ItemId::DAGON, grim).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_dag, grim)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "L20 Ink Trail (-15%) reduces Lion Dagon 1 on Grimstroke (252 * 0.85 = 214)",
            210..=218,
        ));

    // 3. Ally takes unreduced damage (~271).
    let m_ally = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m_ally, ally)
        .by_attack()
        .assert_in(Interval::data(
            "Ink Trail does NOT reduce Lion hit on Grimstroke's ally (404..=410 * 0.6654)",
            267..=275,
        ));
}

#[test]
fn grimstroke_manta_illusion_does_not_apply_ink_trail() {
    let (mut s, [grim, lion]) = grim_vs(HeroId::LION, 250, 20, &[]);
    s.hero(grim).item(ItemId::MANTA);
    s.hero(lion).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(grim).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(grim, 0);
    let ill1 = s.illusion(grim, 1);
    s.hero(grim).destroy(ill1);
    s.hero(grim).at(arena_east(-250)).hold();
    s.unit(ill0).hold();

    s.unit(ill0).attack(lion).until_hit_on(lion);
    s.unit(ill0).stop();
    s.advance(150.ms());
    s.observe(lion)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();
}

/// Grimstroke at level 20 before a Lion who carries no Ink Trail yet.
fn inker(grimstroke: Seat) -> (TestServer, [SeatHandle; 2]) {
    let (s, [grimstroke, foe]) = duel(
        grimstroke.level(20),
        dire(HeroId::LION, 300).items([ItemId::HEART; 2]),
    );
    s.observe(foe)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();
    (s, [grimstroke, foe])
}

/// Ink Trail lies on an enemy hero whom Grimstroke attacks, not only on one his spells hurt.
#[test]
#[ignore = "pv3 RED: an attack of Grimstroke lays no Ink Trail"]
fn ink_trail_is_laid_by_an_attack_of_grimstroke() {
    let (mut s, [grimstroke, foe]) = inker(Seat::rad(HeroId::GRIMSTROKE));
    s.hero(grimstroke).attack(foe).until_hit_on(foe);
    s.hero(grimstroke).stop();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_true();
}

/// The attacks of Grimstroke's images lay Ink Trail as his own do.
#[test]
#[ignore = "pv3 RED: an attack of Grimstroke's image lays no Ink Trail"]
fn ink_trail_is_laid_by_an_attack_of_an_image_of_grimstroke() {
    let (mut s, [grimstroke, foe]) = inker(Seat::rad(HeroId::GRIMSTROKE).item(ItemId::MANTA));
    s.hero(grimstroke).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let image = s.illusion(grimstroke, 0);
    s.hero(grimstroke).at(arena_east(-300)).hold();
    s.unit(image).attack(foe).until_hit_on(foe);
    s.unit(image).stop();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_true();
}

fn druid(east: i32) -> Seat {
    dire(HeroId::LONE_DRUID, east).level(18)
}

/// Ink Trail lies on a Spirit Bear as on any enemy hero.
#[test]
#[ignore = "pv3 RED: a Spirit Bear gets no Ink Trail"]
fn ink_trail_is_laid_on_a_spirit_bear() {
    let (mut s, [grimstroke, druid]) = duel(
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::STROKE_OF_FATE, 1),
        druid(1600),
    );
    let bear = idle_spirit_bear_at(&mut s, druid, arena_east(400));
    s.hero(grimstroke)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(600))
        .until_cast();
    s.advance(600.ms());
    // Control: the wave struck him.
    s.observe(bear)
        .has_effect(Ef::STROKE_OF_FATE_SLOW)
        .assert_true();
    s.observe(bear)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_true();
}

/// Patch 7.41 on Ink Trail: "Now also applied when an enemy hero is affected by any of Grimstroke's
/// abilities". Live lays it only with damage, so a mere Soulbind leaves none.
#[test]
#[ignore = "pv3 RED: Soulbind leaves no Ink Trail on the heroes it binds (patch 7.41 asks for it; live errs too)"]
fn soulbind_lays_ink_trail_on_both_it_binds() {
    let (mut s, [grimstroke, near, far]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3),
        Seat::dire(HeroId::LION).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(500).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(grimstroke)
        .cast_on(Ab::SOULBIND, near)
        .until_effect(far, Ef::SOULBIND);
    s.advance(66.ms());
    s.observe(near)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_true();
    s.observe(far)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_true();
}
