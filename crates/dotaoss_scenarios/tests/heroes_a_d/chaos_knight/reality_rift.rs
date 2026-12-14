//! Section D: W — Reality Rift (`chaos_knight_reality_rift`).

use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::ck_passive_vs_pudge;
use crate::support::fx;

#[test]
fn reality_rift_rank_sweep_mana_cd_pull_distance_armor_reduction_and_duration() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 50, CD = 15 / 12 / 9 / 6s, cast_point = 0.25s, cast_range = 600 / 650 / 700 / 750.
    // pull_distance = 300 / 350 / 400 / 450, armor_reduction = 4 / 5 / 6 / 7, duration = 6.0s.
    // Use L1 Sven (armor = 0 + 18/6 = 3.0 exact integer!) so -4/-5/-6/-7 armor has 0 rounding!
    for (rank, cd_s, pull_u, armor_red) in [
        (1u8, 15u64, 300, 4),
        (2, 12, 350, 5),
        (3, 9, 400, 6),
        (4, 6, 450, 7),
    ] {
        let (mut s, [ck, sven]) = TestServer::arena([
            Seat::rad(HeroId::CHAOS_KNIGHT)
                .level(7)
                .learn(Ab::REALITY_RIFT, rank),
            Seat::dire(HeroId::SVEN).east(550),
        ])
        .passive()
        .build();
        s.hero(ck).set_vitals(None, Some(200));
        s.advance(100.ms());

        s.hero(ck).cast_on(Ab::REALITY_RIFT, sven).until_cast();
        s.observe(ck)
            .mana
            .assert_in(Interval::data("50 mana cost + 0.25s regen", 150..=152));
        s.observe(ck)
            .ability(Ab::REALITY_RIFT)
            .cooldown
            .assert_in(Interval::data(
                "Reality Rift CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(sven)
            .has_effect(Ef::REALITY_RIFT_DEBUFF)
            .assert_true();
        s.observe(sven).armor.assert_eq(fx(3 - armor_red));

        // Target started at east(550) and was pulled west by pull_u toward ARENA_WEST -> lands near east(550 - pull_u)!
        s.observe(sven).pos.assert_within(
            arena_east(550 - pull_u),
            Interval::data("Reality Rift pull landing", fx(0)..=fx(80)),
        );
        // Caster lands adjacent to target!
        s.observe(ck).pos.assert_within(
            arena_east(550 - pull_u),
            Interval::data("Reality Rift caster adjacent", fx(0)..=fx(140)),
        );

        // Duration 6.0s: active at 5.4s, expired by 6.4s!
        s.advance(5.4.s());
        s.observe(sven)
            .has_effect(Ef::REALITY_RIFT_DEBUFF)
            .assert_true();
        s.advance(1.0.s());
        s.observe(sven)
            .has_effect(Ef::REALITY_RIFT_DEBUFF)
            .assert_false();
        s.observe(sven).armor.assert_eq(fx(3));
    }
}

#[test]
fn reality_rift_l10l_pull_distance_illusion_radius_and_l20l_bkb_pierce() {
    // 1. L10L TalentSlot(0) (+225 pull distance -> 675 at R4): pulls Pudge from east(700) to near east(25)!
    let (mut s, [ck, pudge]) = ck_passive_vs_pudge(10, &[(Ab::REALITY_RIFT, 4)], 700);
    s.hero(ck).talent(TalentSlot(0));
    s.advance(100.ms());
    s.hero(ck).cast_on(Ab::REALITY_RIFT, pudge).until_cast();
    s.observe(pudge).pos.assert_within(
        arena_east(25),
        Interval::data("L10L +225 pull landing", fx(0)..=fx(90)),
    );

    // 2. Pulls owned Phantasm illusions within 1375u!
    let (mut s2, [ck2, pudge2]) =
        ck_passive_vs_pudge(18, &[(Ab::REALITY_RIFT, 4), (Ab::PHANTASM, 3)], 600);
    s2.hero(ck2).cast(Ab::PHANTASM).until_cast();
    s2.advance(0.7.s());
    let ill0 = s2.illusion(ck2, 0);
    s2.unit(ill0).at(arena_east(-300)).hold(); // 300u west of CK (within 1375u)
    s2.hero(ck2).cast_on(Ab::REALITY_RIFT, pudge2).until_cast();
    s2.advance(100.ms());
    // Illusion is pulled from east(-300) to right beside Pudge at east(150)!
    s2.observe(ill0).pos.assert_within(
        arena_east(150),
        Interval::data("Reality Rift pulls illusion adjacent", fx(0)..=fx(175)),
    );

    // 3. L20L TalentSlot(4) (`pierces_immunity = 1`): pulls BKB'd Sven 450u west and reduces armor by -7!
    let (mut s3, [ck3, sven3]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(20)
            .learn(Ab::REALITY_RIFT, 4),
        Seat::dire(HeroId::SVEN).east(550),
    ])
    .passive()
    .build();
    s3.hero(ck3).talent(TalentSlot(4));
    s3.hero(sven3).item("item_black_king_bar");
    s3.hero(sven3).use_item("item_black_king_bar").until_cast();
    s3.advance(100.ms());
    s3.hero(ck3).cast_on(Ab::REALITY_RIFT, sven3).until_cast();
    s3.observe(sven3).debuff_immune.assert_true();
    s3.observe(sven3)
        .has_effect(Ef::REALITY_RIFT_DEBUFF)
        .assert_true();
    s3.observe(sven3).armor.assert_eq(fx(-4));
    s3.observe(sven3).pos.assert_within(
        arena_east(100),
        Interval::data("L20L BKB-piercing pull landing", fx(0)..=fx(90)),
    );
    let _ = Fixed::ZERO;
}

#[test]
#[ignore = "pv3 RED: Reality Rift without L20L fails to teleport CK and apply dormant debuff onto BKB target (live Dota 7029: CK teleports + dormant debuff true, dotaoss: no-op)"]
fn reality_rift_without_l20l_teleports_ck_and_applies_dormant_debuff_on_bkb() {
    let (mut s, [ck, pudge]) = ck_passive_vs_pudge(20, &[(Ab::REALITY_RIFT, 4)], 550);
    s.hero(pudge).item("item_black_king_bar");
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    // In-test control: Pudge has BKB active and base armor 13/6 in both engines.
    s.observe(pudge).debuff_immune.assert_true();
    s.observe(pudge)
        .armor
        .assert_ratio(13, 6, "Pudge base armor");

    s.hero(ck).cast_on(Ab::REALITY_RIFT, pudge).until_cast();
    s.advance(100.ms());
    // Armor stays unchanged while BKB suppresses the non-piercing debuff in both engines!
    s.observe(pudge)
        .armor
        .assert_ratio(13, 6, "Debuff suppressed by BKB without L20L");
    // Live Dota 7029 teleports CK to the BKB'd target (~east(550)) and applies the dormant debuff;
    // dotaoss leaves CK at ARENA_WEST and skips applying the debuff.
    s.observe(ck).pos.assert_within(
        arena_east(550),
        Interval::data("CK teleports next to BKB target", fx(0)..=fx(120)),
    );
    s.observe(pudge)
        .has_effect(Ef::REALITY_RIFT_DEBUFF)
        .assert_true();
}

#[test]
fn reality_rift_dispel_status_resist_root_linkens_and_lotus() {
    // 1. Basic dispel clears armor reduction; SnY (16% SR) shortens 6.0s -> 5.04s!
    let (mut s, [ck, pudge]) = ck_passive_vs_pudge(7, &[(Ab::REALITY_RIFT, 4)], 550);
    s.hero(pudge).item("item_sange_and_yasha");
    s.hero(ck).cast_on(Ab::REALITY_RIFT, pudge).until_cast();
    s.observe(pudge)
        .has_effect(Ef::REALITY_RIFT_DEBUFF)
        .assert_true();
    s.advance(4.6.s());
    s.observe(pudge)
        .has_effect(Ef::REALITY_RIFT_DEBUFF)
        .assert_true();
    s.advance(0.8.s()); // 5.4s > 5.04s (< base 6.0s)
    s.observe(pudge)
        .has_effect(Ef::REALITY_RIFT_DEBUFF)
        .assert_false();

    // Basic dispel clears debuff immediately.
    s.hero(ck)
        .at(ARENA_WEST)
        .refresh_hero(true, true)
        .cast_on(Ab::REALITY_RIFT, pudge)
        .until_cast();
    s.observe(pudge)
        .has_effect(Ef::REALITY_RIFT_DEBUFF)
        .assert_true();
    s.hero(pudge).dispel(false, false);
    s.advance(100.ms());
    s.observe(pudge)
        .has_effect(Ef::REALITY_RIFT_DEBUFF)
        .assert_false();

    // 2. Root disables Reality Rift (`ROOT_DISABLES`)!
    s.hero(ck)
        .at(ARENA_WEST)
        .refresh_hero(true, true)
        .control(ck, ControlKind::Root, 2.s());
    s.hero(pudge).at(arena_east(500));
    s.advance(100.ms());
    s.hero(ck)
        .try_cast_on(Ab::REALITY_RIFT, pudge)
        .allow_rejected();
    s.advance(0.5.s());
    s.observe(pudge).pos.assert_eq(arena_east(500));
    s.observe(pudge)
        .has_effect(Ef::REALITY_RIFT_DEBUFF)
        .assert_false();

    // 3. Linken's Sphere blocks Reality Rift (no pull, no debuff)!
    let (mut s2, [ck2, pudge2]) = ck_passive_vs_pudge(7, &[(Ab::REALITY_RIFT, 4)], 550);
    s2.hero(pudge2).item(ItemId::LINKENS_SPHERE);
    s2.hero(ck2).cast_on(Ab::REALITY_RIFT, pudge2).until_cast();
    s2.advance(100.ms());
    s2.observe(pudge2).pos.assert_eq(arena_east(550));
    s2.observe(pudge2)
        .has_effect(Ef::REALITY_RIFT_DEBUFF)
        .assert_false();

    // 4. Lotus Orb reflects Reality Rift armor debuff onto Chaos Knight!
    let (mut s3, [ck3, pudge3]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(7)
            .learn(Ab::REALITY_RIFT, 4),
        Seat::dire(HeroId::PUDGE).east(550).item("item_lotus_orb"),
    ])
    .passive()
    .build();
    s3.hero(pudge3)
        .use_item_on("item_lotus_orb", pudge3)
        .until_cast();
    s3.hero(ck3).cast_on(Ab::REALITY_RIFT, pudge3).until_cast();
    s3.advance(200.ms());
    s3.observe(pudge3)
        .has_effect(Ef::REALITY_RIFT_DEBUFF)
        .assert_true();
    s3.observe(ck3)
        .has_effect(Ef::REALITY_RIFT_DEBUFF)
        .assert_true();
    let _ = fx(0);
}
