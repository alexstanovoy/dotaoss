//! Oracle Q (`oracle_fortunes_end`) tests: rank sweep, channel-to-root scaling, talents, AoE,
//! Basic Dispel, Cyclone AoE, BKB, Linken's, Lotus, non-disjointable flight, and formula algebra.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::{duel, lina_foe, oracle_base, sven_ally, trio};

#[test]
fn fortunes_end_rank_sweep_damage_cooldown_and_mana() {
    // Ranks 1..4: damage 100/160/220/280, CD 18/14/10/6s, mana 80, cast point 0s.
    // Against L1 Lina (28.5% MR -> 0.715): 71.5, 114.4, 157.3, 200.2.
    let expected: [(u8, std::ops::RangeInclusive<i32>, u64); 4] = [
        (1, 71..=72, 18_000),
        (2, 114..=115, 14_000),
        (3, 157..=158, 10_000),
        (4, 200..=201, 6_000),
    ];
    for (rank, dmg_range, cd_ms) in expected {
        let (mut s, [oracle, foe]) =
            duel(oracle_base(10).learn(Ab::FORTUNES_END, rank), lina_foe(300));
        s.hero(oracle).set_vitals(None, Some(300));
        let mark = s.checkpoint();
        s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
        // Immediate cast (0s cast point): mana & CD apply at channel start.
        s.observe(oracle)
            .mana
            .assert_in(Interval::data("80 mana spent", 219..=222));
        s.observe(oracle)
            .ability(Ab::FORTUNES_END)
            .cooldown
            .assert_in(Interval::data(
                "Fortune's End rank CD",
                (cd_ms - 200).ms()..=cd_ms.ms(),
            ));
        s.hero(oracle).stop();
        s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::FORTUNES_END)
            .assert_in(Interval::data("Fortune's End rank damage", dmg_range));
    }
}

#[test]
fn fortunes_end_channel_duration_scales_root_and_l10r_adds_half_second() {
    // Build 7029 linear interpolation: 0.75 + 2.0 * (elapsed / 2.5) -> [0.75s, 2.75s].
    // L10R (special_bonus_unique_oracle_2) adds +0.5s -> [1.25s, 3.25s].
    let (mut s, [oracle, foe]) = duel(
        oracle_base(12).learn(Ab::FORTUNES_END, 4),
        lina_foe(150).items(["item_vitality_booster", "item_vitality_booster"]),
    );

    // 1) Instant stop: root ~0.75s (still rooted at 0.50s, gone by 1.05s).
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.hero(oracle).stop();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.advance(500.ms());
    s.observe(foe).rooted.assert_true();
    s.advance(550.ms());
    s.observe(foe).rooted.assert_false();

    // 2) 1.0s channel: 0.75 + 2.0 * (1.0 / 2.5) = 1.55s (rooted at 1.25s, gone by 1.85s).
    s.hero(oracle).refresh();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.advance(1.s());
    s.hero(oracle).stop();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.advance(1250.ms());
    s.observe(foe).rooted.assert_true();
    s.advance(600.ms());
    s.observe(foe).rooted.assert_false();

    // 3) Full 2.5s channel: 2.75s root (rooted at 2.45s, gone by 3.05s).
    s.hero(oracle).refresh();
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, foe)
        .until_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.advance(2450.ms());
    s.observe(foe).rooted.assert_true();
    s.advance(600.ms());
    s.observe(foe).rooted.assert_false();

    // 4) With L10R (+0.5s): instant stop is 1.25s (still rooted at 1.0s, gone by 1.55s).
    s.hero(oracle)
        .talent("special_bonus_unique_oracle_2")
        .refresh();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.hero(oracle).stop();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.advance(1.s());
    s.observe(foe).rooted.assert_true();
    s.advance(550.ms());
    s.observe(foe).rooted.assert_false();
}

#[test]
fn fortunes_end_aoe_radius_l15r_and_gleipnir_stacking() {
    // Base radius 350; +60 Gleipnir = 410; +100 L15R = 450; both = 510.
    // Self-cast Fortune's End at origin (0, 0) tests AoE reach cleanly.
    let (mut s, [oracle, f_330, f_400, f_445, f_500, f_560]) = TestServer::arena([
        oracle_base(15).learn(Ab::FORTUNES_END, 4),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(0, 330))
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(100, 388))
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(445, 0))
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(500, 0))
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(560, 0))
            .no_auto_attack(),
    ])
    .passive()
    .build();

    // Base 350u: hits 330, misses 400 (350 + 24 hull = 374 < 400).
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, oracle)
        .until_cast();
    s.hero(oracle).stop();
    s.wait_effect(f_330, Ef::ORACLE_FORTUNES_END);
    s.observe(f_330)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_true();
    s.observe(f_400)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_false();

    // Gleipnir (+60 -> 410u): hits 400, misses 445 (410 + 24 hull = 434 < 445).
    s.advance(1.s());
    s.hero(oracle).item("item_gungir").refresh();
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, oracle)
        .until_cast();
    s.hero(oracle).stop();
    s.wait_effect(f_400, Ef::ORACLE_FORTUNES_END);
    s.observe(f_400)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_true();
    s.observe(f_445)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_false();

    // L15R (+100) + Gleipnir (+60) = 510u: hits 445 and 500, misses 560 (510 + 24 = 534 < 560).
    s.advance(1.s());
    s.hero(oracle)
        .talent("special_bonus_unique_oracle_3")
        .refresh();
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, oracle)
        .until_cast();
    s.hero(oracle).stop();
    s.wait_effect(f_500, Ef::ORACLE_FORTUNES_END);
    s.observe(f_445)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_true();
    s.observe(f_500)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_true();
    s.observe(f_560)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_false();
}

#[test]
fn fortunes_end_cast_range_and_negative_controls() {
    // Cast range 850; blocks when out of range (rooted), insufficient mana, silenced, or invulnerable target.
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10)
            .learn(Ab::FORTUNES_END, 4)
            .item(ItemId::CYCLONE),
        lina_foe(950).item("item_orchid"),
    );
    // Out of range (950 > 850) while rooted: cannot cast.
    s.hero(oracle).root_self(2.s());
    s.hero(oracle)
        .try_cast_on(Ab::FORTUNES_END, foe)
        .allow_rejected();
    s.advance(250.ms());
    s.observe(oracle)
        .ability(Ab::FORTUNES_END)
        .cooldown
        .assert_eq(0.s());
    s.hero(oracle).stop();
    s.advance(1800.ms());

    // Move within 850 (800u): insufficient mana (< 80) fails.
    s.hero(foe).at(arena_east(800));
    s.hero(oracle).set_vitals(None, Some(50));
    s.hero(oracle)
        .try_cast_on(Ab::FORTUNES_END, foe)
        .expect_any_rejected();
    s.observe(oracle)
        .ability(Ab::FORTUNES_END)
        .cooldown
        .assert_eq(0.s());

    // Silenced fails.
    s.hero(oracle).set_vitals(None, Some(500));
    s.hero(foe).use_item_on("item_orchid", oracle).until_cast();
    s.hero(oracle)
        .try_cast_on(Ab::FORTUNES_END, foe)
        .allow_rejected();
    s.advance(250.ms());
    s.observe(oracle)
        .ability(Ab::FORTUNES_END)
        .cooldown
        .assert_eq(0.s());
    s.basic_dispel_debuffs(oracle);

    // Direct cast on Cycloned (invulnerable) enemy rejected.
    s.hero(foe).at(arena_east(300));
    s.hero(oracle)
        .use_item_on(ItemId::CYCLONE, foe)
        .until_cast();
    s.wait_status(foe, StatusFlags::INVULNERABLE);
    s.hero(oracle)
        .try_cast_on(Ab::FORTUNES_END, foe)
        .expect_any_rejected();
    s.observe(oracle)
        .ability(Ab::FORTUNES_END)
        .cooldown
        .assert_eq(0.s());

    // After Cyclone ends, 800u cast succeeds.
    s.wait_status_end(foe, StatusFlags::INVULNERABLE);
    s.hero(foe).at(arena_east(800));
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.hero(oracle).stop();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.observe(foe).rooted.assert_true();
}

#[test]
fn fortunes_end_basic_dispels_enemy_buffs_allied_debuffs_and_splashes_from_ally() {
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(10).learn(Ab::FORTUNES_END, 4),
        sven_ally(150),
        Seat::dire(HeroId::NIGHT_STALKER)
            .east(300)
            .level(10)
            .learn(Ab::VOID, 4)
            .item("item_ghost")
            .no_auto_attack(),
    );

    // 1) Cast on enemy: damages, roots, and Basic Dispels enemy Ghost Scepter Ethereal buff.
    s.hero(foe).use_item("item_ghost").until_cast();
    s.observe(foe).ethereal.assert_true();
    let mark = s.checkpoint();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.hero(oracle).stop();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.observe(foe).rooted.assert_true();
    s.observe(foe).ethereal.assert_false();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FORTUNES_END)
        .assert_eq(198);

    // 2) Cast on ally next to enemy: Basic Dispels Void from ally (0 ally dmg) AND splashes onto enemy.
    s.advance(1.s());
    s.hero(oracle).refresh();
    s.hero(foe).refresh().cast_on(Ab::VOID, ally).until_cast();
    s.wait_status_end(ally, StatusFlags::STUNNED);
    s.observe(ally)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_true();

    let ally_mark = s.checkpoint();
    let foe_mark = s.checkpoint();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, ally).until_cast();
    s.hero(oracle).stop();
    s.wait_effect_end(ally, Ef::NIGHT_STALKER_VOID);
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.observe_damage_since(ally_mark, ally)
        .by_ability(Ab::FORTUNES_END)
        .assert_eq(0);
    s.observe(ally).rooted.assert_false();
    s.observe_damage_since(foe_mark, foe)
        .by_ability(Ab::FORTUNES_END)
        .assert_eq(198);
    s.observe(foe).rooted.assert_true();
}

#[test]
fn fortunes_end_aoe_dispels_and_damages_cycloned_enemy() {
    // Casting on self within 350u of a Cycloned enemy dispels Cyclone invulnerability,
    // roots them, and deals full magical damage (L1 Lina w/ Eul's +10 INT = 38 INT = 29.75% MR -> 196.7).
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10).learn(Ab::FORTUNES_END, 4),
        lina_foe(150).item(ItemId::CYCLONE),
    );
    s.hero(foe).use_item_on(ItemId::CYCLONE, foe).until_cast();
    s.observe(foe).invulnerable.assert_true();

    let mark = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, oracle)
        .until_cast();
    s.advance(200.ms());
    s.hero(oracle).stop();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.observe(foe).invulnerable.assert_false();
    s.observe(foe).rooted.assert_true();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FORTUNES_END)
        .assert_in(Interval::data("280 * (1 - 0.2975) = 196.7", 196..=198));
}

#[test]
fn fortunes_end_bkb_enemy_reduced_damage_and_dormant_root() {
    // Against BKB L1 Lina (28.5% MR + BKB 60% MR -> 0.715 * 0.40 = 0.286): 280 * 0.286 = 80.08.
    // Modifier applies dormantly (rooted == false during BKB).
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10).learn(Ab::FORTUNES_END, 4),
        lina_foe(150).item("item_black_king_bar"),
    );
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mark = s.checkpoint();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.hero(oracle).stop();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.observe(foe)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_true();
    s.observe(foe).rooted.assert_false();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FORTUNES_END)
        .assert_in(Interval::data("280 * 0.715 * 0.4 = 80.08", 80..=81));
}

/// Live Dota 7.42a (build 7029): Fortune's End channels normally on a Linken's target (Linken's
/// stays ready during channel), then pops Linken's ON PROJECTILE IMPACT blocking both primary and
/// AoE splash.
#[test]
fn fortunes_end_linkens_blocks_on_impact_not_cast() {
    let (mut s, [oracle, foe, near]) = TestServer::arena([
        oracle_base(10).learn(Ab::FORTUNES_END, 4),
        lina_foe(300).item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::LINA).east(400).disarmed(),
    ])
    .passive()
    .build();

    let mark_foe = s.checkpoint();
    let mark_near = s.checkpoint();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.advance(200.ms());
    // Still ready mid-channel!
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());

    // Release bolt: pops Linken's on impact, 0 dmg and no root on primary OR bystander.
    s.hero(oracle).stop();
    s.advance(500.ms());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("14 s from the block", 13.4.s()..=14.s()));
    s.observe(foe)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_false();
    s.observe(near)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_false();
    s.observe_damage_since(mark_foe, foe)
        .by_ability(Ab::FORTUNES_END)
        .assert_eq(0);
    s.observe_damage_since(mark_near, near)
        .by_ability(Ab::FORTUNES_END)
        .assert_eq(0);
}

/// Live Dota 7.42a (build 7029): Lotus Orb does NOT reflect Fortune's End during Oracle's channel;
/// it reflects on projectile impact (~0.55s), the reflected copy channels its full 2.5s on the
/// Lotus holder, and its bolt pops Oracle's Linken's at ~3.3s. Oracle's Linken's is still ready at
/// 1.5s and at 3.0s, which rules out both a reflection at cast and an instant reflected bolt.
#[test]
fn fortunes_end_lotus_reflects_on_impact_channels_and_pops_casters_linkens() {
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10)
            .learn(Ab::FORTUNES_END, 4)
            .item(ItemId::LINKENS_SPHERE),
        lina_foe(300).item(ItemId::LOTUS_ORB),
    );
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.advance(300.ms());
    // While Oracle is still channeling, Lotus has not reflected yet so Oracle's Linken's is untouched.
    s.observe(oracle)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());

    // Release bolt (t = 0.3s): it roots the foe on impact (~0.55s) and is reflected there.
    s.hero(oracle).stop();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.observe(foe).rooted.assert_true();
    // t ~ 1.5s and t ~ 3.0s: the reflected copy is still channeling.
    s.advance(950.ms());
    s.observe(oracle)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
    s.advance(1500.ms());
    s.observe(oracle)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
    // t ~ 3.8s: the reflected bolt has arrived and Oracle's Linken's blocked it.
    s.advance(800.ms());
    s.observe(oracle)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("14 s from the block", 13.4.s()..=14.s()));
    s.observe(oracle)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_false();
}

#[test]
fn fortunes_end_l25r_constant_purge_strips_reapplied_buffs() {
    let (mut s, [oracle, foe]) = duel(
        oracle_base(25).learn(Ab::FORTUNES_END, 4),
        lina_foe(300).item("item_ghost"),
    );
    s.hero(oracle).talent("special_bonus_unique_oracle_7");

    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, foe)
        .until_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.hero(foe).use_item("item_ghost").until_cast();
    s.wait_status_end(foe, StatusFlags::ETHEREAL);
    s.observe(foe).ethereal.assert_false();
    s.observe(foe).rooted.assert_true();
}

#[test]
fn fortunes_end_non_disjointable_and_stun_interrupt_still_releases_bolt() {
    // 1) Blinking away during bolt flight does NOT disjoint Fortune's End.
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10).learn(Ab::FORTUNES_END, 4),
        lina_foe(600).item(ItemId::BLINK_DAGGER),
    );
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.hero(oracle).stop();
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1200))
        .until_cast();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.observe(foe).rooted.assert_true();

    // 2) Stunning Oracle mid-channel immediately releases the bolt for elapsed channel root.
    let (mut s2, [oracle2, foe2]) = duel(oracle_base(10).learn(Ab::FORTUNES_END, 4), lina_foe(300));
    s2.hero(oracle2)
        .cast_on(Ab::FORTUNES_END, foe2)
        .until_cast();
    s2.advance(1.s());
    s2.hero(foe2).stun(oracle2, 1.s());
    s2.wait_effect(foe2, Ef::ORACLE_FORTUNES_END);
    s2.advance(1200.ms());
    s2.observe(foe2).rooted.assert_true();
    s2.advance(600.ms());
    s2.observe(foe2).rooted.assert_false();
}

#[test]
fn fortunes_end_spell_amp_mr_and_status_resist_algebra() {
    // Kaya (+6% spell amp) + Cloak (18% multiplicative MR) on L1 Lina (28.5% MR):
    // 280 * 1.06 * 0.715 * 0.82 = 173.99 -> 173..=175.
    // Sange & Yasha (20% status resistance) shortens full 2.75s root -> 2.20s.
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10).learn(Ab::FORTUNES_END, 4).item("item_kaya"),
        lina_foe(300).items(["item_cloak", "item_sange_and_yasha"]),
    );
    let mark = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, foe)
        .until_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FORTUNES_END)
        .assert_in(Interval::data(
            "280 * 1.06 * 0.715 * 0.82 = 173.99",
            173..=175,
        ));
    // Root lasts 2.75 * 0.8 = 2.20s: still rooted at 1.95s, gone by 2.45s.
    s.advance(1950.ms());
    s.observe(foe).rooted.assert_true();
    s.advance(500.ms());
    s.observe(foe).rooted.assert_false();
}

#[test]
fn fortunes_end_basic_dispel_removes_root_and_targets_creeps() {
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10).learn(Ab::FORTUNES_END, 4),
        lina_foe(300).item(ItemId::LOTUS_ORB),
    );
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, foe)
        .until_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.observe(foe).rooted.assert_true();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::ORACLE_FORTUNES_END)
        .assert_false();
    s.observe(foe).rooted.assert_false();

    // Can target enemy lane creep.
    s.hero(oracle).refresh();
    let creep = s.spawn_demo_melee_creep(oracle, Team::Dire, arena_east(400));
    s.advance(100.ms());
    s.hero(oracle).cast_on(Ab::FORTUNES_END, creep).until_cast();
    s.hero(oracle).stop();
    s.advance(400.ms());
    s.observe_unit(creep).rooted.assert_true();
}

#[test]
fn fortunes_end_dispels_ethereal_before_damage_and_snapshots_level_at_cast() {
    // 1) Basic Dispel strips Ghost Scepter Ethereal BEFORE Fortune's End deals damage.
    // L1 Lina w/ Ghost Scepter (+5 all stats -> 33 INT -> 29.125% MR -> 0.70875):
    // Dispelled before damage: 280 * 0.70875 = 198.45 -> 198..=200 (Ethereal-amplified would be ~258).
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10).learn(Ab::FORTUNES_END, 4),
        lina_foe(300).item("item_ghost"),
    );
    s.hero(foe).use_item("item_ghost").until_cast();
    s.observe(foe).ethereal.assert_true();
    let mark = s.checkpoint();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.hero(oracle).stop();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.observe(foe).ethereal.assert_false();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FORTUNES_END)
        .assert_in(Interval::data(
            "Ghost Scepter dispelled before dmg: 280 * 0.70875 = 198.45",
            197..=201,
        ));

    // 2) Leveling Fortune's End from rank 1 (100) to rank 2 (160) mid-channel keeps rank 1 damage.
    let (mut s2, [oracle2, foe2]) = duel(oracle_base(10).learn(Ab::FORTUNES_END, 1), lina_foe(300));
    let mark2 = s2.checkpoint();
    s2.hero(oracle2)
        .cast_on(Ab::FORTUNES_END, foe2)
        .until_cast();
    s2.advance(300.ms());
    s2.hero(oracle2).learn_ability_order(Ab::FORTUNES_END);
    s2.advance(100.ms());
    s2.hero(oracle2).stop();
    s2.wait_effect(foe2, Ef::ORACLE_FORTUNES_END);
    s2.observe_damage_since(mark2, foe2)
        .by_ability(Ab::FORTUNES_END)
        .assert_in(Interval::data(
            "snapshotted rank 1: 100 * 0.715 = 71.5",
            71..=72,
        ));
}

#[test]
fn fortunes_end_releases_bolt_when_oracle_dies_mid_channel() {
    // Oracle dying 0.5s into the channel still releases the bolt: the foe is rooted and takes
    // 280 * 0.715 = 200.2.
    let (mut s, [oracle, foe]) = duel(oracle_base(10).learn(Ab::FORTUNES_END, 4), lina_foe(300));
    let mark = s.checkpoint();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.advance(500.ms());
    s.hero(oracle).suicide();
    s.advance(800.ms());
    s.observe(foe).rooted.assert_true();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FORTUNES_END)
        .assert_in(Interval::data("280 * 0.715 = 200.2", 200..=201));
}

#[test]
fn fortunes_end_target_death_mid_channel_aborts_without_bolt() {
    // Build 7029: if Fortune's End's primary target dies mid-channel, the channel aborts
    // without releasing a bolt (bystander within 350u takes 0 damage and is not rooted).
    let (mut s, [oracle, foe, near]) = TestServer::arena([
        oracle_base(10).learn(Ab::FORTUNES_END, 4),
        lina_foe(250),
        Seat::dire(HeroId::LINA).east(400).no_auto_attack(),
    ])
    .passive()
    .build();

    let mark_near = s.checkpoint();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.advance(300.ms());
    s.hero(foe).suicide();
    s.advance(600.ms());
    s.observe(near).rooted.assert_false();
    s.observe_damage_since(mark_near, near)
        .by_ability(Ab::FORTUNES_END)
        .assert_eq(0);
}

#[test]
fn fortunes_end_l25r_constant_purge_dispels_reapplied_debuffs_on_ally() {
    // Live Dota 7029: with L25R (`purge_constantly`), Fortune's End cast on an ally continuously
    // dispels newly applied debuffs (like Orchid Malevolence silence) for its duration.
    let (mut s, [oracle, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(25)
            .learn(Ab::FORTUNES_END, 4)
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(250).held().no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(450)
            .item("item_orchid")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(oracle).talent("special_bonus_unique_oracle_7");
    // Full 2.5s channel on ally -> ~3.0s continuous purge window.
    s.hero(oracle).cast_on(Ab::FORTUNES_END, ally);
    s.advance(2.9.s());
    // Apply Orchid silence after bolt lands on ally.
    s.hero(foe).use_item_on("item_orchid", ally).until_cast();
    // Positive control: Orchid actually went on cooldown (was cast on ally).
    s.observe(foe)
        .item("item_orchid")
        .cooldown
        .assert_in(Interval::data("Orchid cast on ally", 15.s()..=18.s()));
    s.advance(400.ms());
    // Continuous purge immediately strips the newly applied Orchid silence.
    s.observe(ally).silenced.assert_false();
}

#[test]
fn fortunes_end_l25r_constant_purge_stops_on_ally_after_duration() {
    // Regression (`R3-514` / P2-8): L25R Constant Purge on an ally must only purge during the
    // root duration (~3.0s for a full 2.5s channel) and stop purging once that window expires.
    let (mut s, [oracle, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(25)
            .learn(Ab::FORTUNES_END, 4)
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(250).held().no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(450)
            .item("item_orchid")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(oracle).talent("special_bonus_unique_oracle_7");
    s.hero(oracle).cast_on(Ab::FORTUNES_END, ally);
    // Wait for full 2.5s channel + impact (~2.9s), then verify active purge works mid-window.
    s.advance(2.9.s());
    s.hero(foe).use_item_on("item_orchid", ally).until_cast();
    s.advance(400.ms());
    s.observe(ally).silenced.assert_false();

    // Advance well past the 3.0s constant-purge window, refresh Orchid, and re-apply it.
    s.advance(3.5.s());
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_orchid", ally).until_cast();
    s.advance(400.ms());
    // Constant Purge has expired, so the newly applied Orchid silence must persist.
    s.observe(ally).silenced.assert_true();
}
