//! Diabolic Edict (W) ranks, Pure timeline, BKB pierce, L20R/L25R talents, death persistence,
//! Refresher stacking, and Kaya drop scenarios for Leshrac.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{leshrac_passive_vs_axe, leshrac_vs_axe, use_bkb};

#[test]
fn leshrac_diabolic_edict_all_ranks_mana_cd_pure_timeline_and_bkb() {
    // Diabolic Edict R1..R4:
    // mana: 90/120/150/180, cd: 22/21/20/19, cast_point: 0.5s, duration: 8.0s,
    // 40 Pure explosions of 9/16/23/30 = 360/640/920/1200 Pure (pierces BKB!).
    // L10 Leshrac max_mana = 711.
    let (mut s, [lesh, foe]) = leshrac_vs_axe(10, &[], 200);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(lesh).max_mana.assert_eq(711);

    for (mana, cd_s, dmg_per_exp) in [
        (90i32, 22u64, 9i32),
        (120, 21, 16),
        (150, 20, 23),
        (180, 19, 30),
    ] {
        s.hero(lesh)
            .learn(Ab::DIABOLIC_EDICT, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(lesh).cast(Ab::DIABOLIC_EDICT).until_cast();

        s.observe(lesh).mana.assert_in(Interval::data(
            "Diabolic Edict mana remaining from 711",
            (711 - mana)..=(711 - mana + 5),
        ));
        s.observe(lesh)
            .ability(Ab::DIABOLIC_EDICT)
            .cooldown
            .assert_in(Interval::data(
                "Diabolic Edict rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        s.observe(lesh)
            .has_effect(Ef::LESHRAC_DIABOLIC_EDICT)
            .assert_true();

        // 3 mid-beat reads: t=2.0s (~10 explosions), t=4.4s (~22 explosions), t=8.5s (40 explosions).
        s.advance(2.0.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::DIABOLIC_EDICT)
            .assert_in(Interval::data(
                "Edict t=2.0s (~10 Pure explosions)",
                (dmg_per_exp * 8)..=(dmg_per_exp * 12),
            ));
        s.advance(2.4.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::DIABOLIC_EDICT)
            .assert_in(Interval::data(
                "Edict t=4.4s (~22 Pure explosions)",
                (dmg_per_exp * 20)..=(dmg_per_exp * 24),
            ));
        s.advance(4.1.s());
        s.observe(lesh)
            .has_effect(Ef::LESHRAC_DIABOLIC_EDICT)
            .assert_false();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::DIABOLIC_EDICT)
            .assert_in(Interval::data(
                "Edict full 40 Pure explosions",
                (dmg_per_exp * 39)..=(dmg_per_exp * 40),
            ));
    }

    // Pierces BKB for full Pure damage (1200 at R4)!
    s.hero(lesh).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(lesh).cast(Ab::DIABOLIC_EDICT).until_cast();
    s.advance(8.5.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_in(Interval::data(
            "Edict R4 pierces BKB for 1200 Pure",
            1170..=1200,
        ));
}

#[test]
fn leshrac_diabolic_edict_talents_l20r_50_explosions_and_l25r_two_targets() {
    // L20R TalentSlot::of::<5>(): +10 explosions (40 -> 50 -> 1500 Pure over 8.0s).
    // L25R TalentSlot::of::<7>(): +1 target (1 -> 2): with 2 enemies in radius, BOTH take full 1500 Pure!
    let (mut s, [lesh, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(25)
            .skills(&[(Ab::DIABOLIC_EDICT, 4)]),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(200, 140)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. L20R only on solo foe1 (50 explosions = 1500 Pure):
    s.hero(lesh).talent(TalentSlot::of::<5>());
    s.hero(foe2).at(arena_east(1400)).hold();
    s.advance(100.ms());
    let m_l20 = s.checkpoint();
    s.hero(lesh).cast(Ab::DIABOLIC_EDICT).until_cast();
    s.advance(8.5.s());
    s.observe_damage_since(m_l20, foe1)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_in(Interval::data(
            "L20R 50 explosions = 1500 Pure on solo target",
            1470..=1500,
        ));

    // 2. Add L25R (+1 target -> 2 targets per explosion): BOTH foes inside radius take full 1500 Pure!
    s.hero(lesh)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(foe1).set_pools(100, 100);
    s.hero(foe2)
        .at(offset(ARENA_WEST, 200, 140))
        .hold()
        .set_pools(100, 100);
    s.advance(100.ms());
    let m_l25 = s.checkpoint();
    s.hero(lesh).cast(Ab::DIABOLIC_EDICT).until_cast();
    s.advance(8.5.s());
    s.observe_damage_since(m_l25, foe1)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_in(Interval::data(
            "L25R foe1 takes full 1500 Pure",
            1470..=1500,
        ));
    s.observe_damage_since(m_l25, foe2)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_in(Interval::data(
            "L25R foe2 takes full 1500 Pure",
            1470..=1500,
        ));
}

#[test]
fn leshrac_diabolic_edict_death_persistence_undispellable_and_refresher_stack() {
    // 1. Diabolic Edict is undispellable (Strong Dispel does NOT stop it).
    // 2. Refresher double-cast stacks two independent Edicts (both fire simultaneously -> ~2400 Pure!).
    // 3. Leshrac dying leaves Diabolic Edict exploding at his death location!
    let (mut s, [lesh, foe]) = leshrac_passive_vs_axe(18, &[(Ab::DIABOLIC_EDICT, 4)], 200);
    s.hero(lesh).item("item_refresher");
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // 1. Undispellable + Refresher double-cast stack (~2400 Pure over 8.5s):
    let m_ref = s.checkpoint();
    s.hero(lesh).cast(Ab::DIABOLIC_EDICT).until_cast();
    s.hero(lesh).dispel(true, false);
    s.advance(100.ms());
    s.observe(lesh)
        .has_effect(Ef::LESHRAC_DIABOLIC_EDICT)
        .assert_true();

    s.hero(lesh)
        .use_item("item_refresher")
        .until_cast()
        .cast(Ab::DIABOLIC_EDICT)
        .until_cast();
    s.advance(8.5.s());
    s.observe_damage_since(m_ref, foe)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_in(Interval::data(
            "Two stacked Edicts deal ~2400 Pure",
            2300..=2410,
        ));

    // 2. Death persistence: kill Leshrac after cast, remaining explosions still land at death spot!
    s.hero(lesh).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    s.hero(lesh).cast(Ab::DIABOLIC_EDICT).until_cast();
    s.advance(0.5.s());
    s.set_hp(lesh, 10);
    s.hit(foe, lesh, 500, DamageKind::Pure);
    s.wait_death(lesh);
    let m_dead = s.checkpoint();
    s.advance(8.0.s());
    s.observe_damage_since(m_dead, foe)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_in(Interval::data(
            "Edict keeps exploding after Leshrac dies: 37 x 30",
            1110..=1110,
        ));
}

#[test]
fn leshrac_diabolic_edict_first_explosion_at_cast() {
    // R4 Edict: 40 explosions x 30 Pure over 8.0s (0.2s apart), single target in 450u.
    // Positive control (same cast): the full 8.5s window holds all 40 explosions = 1200 Pure in BOTH engines.
    // The mid-beat +0.1s read already holds the t=0 explosion on live.
    let (mut s, [lesh, foe]) = leshrac_passive_vs_axe(10, &[(Ab::DIABOLIC_EDICT, 4)], 200);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(lesh).cast(Ab::DIABOLIC_EDICT).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_eq(30);
    s.advance(8.4.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_eq(1200);
}

#[test]
fn leshrac_diabolic_edict_kaya_drop_mid_duration_is_dynamic() {
    // L10 Leshrac max_mana = 711 (+192 Kaya = 903). Kaya = +6% spell amp. R4 Edict = 40 explosions x 30 Pure over 8.0s.
    // Positive control: keeping Kaya, all 40 explosions deal 40 x round(31.8) = 1280 Pure (SOFT 1280, live act 1280).
    // Dropping Kaya right after the cast (before the first 0.2s explosion), the whole 8.5s window
    // holds all 40 explosions, so live deals 40 x 30 = 1200.
    let (mut s, [lesh, foe]) = leshrac_passive_vs_axe(10, &[(Ab::DIABOLIC_EDICT, 4)], 200);
    s.hero(lesh).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(lesh).max_mana.assert_eq(903);

    // Control: keeping Kaya full 8.5s -> 40 x 32 = 1280 Pure in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(lesh).cast(Ab::DIABOLIC_EDICT).until_cast();
    s.advance(8.5.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_eq(1280);

    // Cast Edict with Kaya, drop Kaya adjacent immediately, measure the whole 8.5s (all 40 explosions).
    s.hero(lesh).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(lesh).cast(Ab::DIABOLIC_EDICT).until_cast();
    s.hero(lesh)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(100.ms());
    s.observe(lesh).max_mana.assert_eq(711);
    s.advance(8.4.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_in(Interval::data(
            "Edict after dropping Kaya at cast: 39..40 explosions x 30 + 0..1 amped x 32 Pure (live act 1202 in 2 runs)",
            1200..=1202,
        ));
}

#[test]
#[ignore = "pv3 RED: Diabolic Edict spaces its 40 explosions by a 40th of its 8 s, live Dota 7029 by a 39th: 7.7 s in live has dealt 1140 (38 of 30), dotaoss 1170 (39)"]
fn leshrac_diabolic_edict_spreads_its_explosions_to_the_end_of_its_time() {
    // The first of the 40 explosions goes off with the cast and the last as the 8 s end, so they
    // are 8 / 39 = 0.205 s apart. 7.7 s in, 38 have gone off (the 38th at 7.59 s, the 39th at 7.79 s).
    let (mut s, [lesh, foe]) = leshrac_passive_vs_axe(10, &[(Ab::DIABOLIC_EDICT, 4)], 200);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(lesh).cast(Ab::DIABOLIC_EDICT).until_cast();
    s.advance(100.ms());
    // Control: the first explosion.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_eq(30);
    s.advance(7.6.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_eq(38 * 30);
    s.advance(0.8.s());
    // Control: all 40 of them.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::DIABOLIC_EDICT)
        .assert_eq(40 * 30);
}
