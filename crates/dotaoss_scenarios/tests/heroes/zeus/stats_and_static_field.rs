//! Base stats, level growth, L10L HP talent, and Static Field innate tests for Zeus.

use super::*;
use dotaoss_proto::fixed;
use dotaoss_testkit::Interval;

#[test]
fn base_stats_l1_growth_and_l10_hp_talent() {
    // L1 Zeus: 21 STR (+2.1), 11 AGI (+1.2), 23 INT (+3.3), 1 base armor, 305 MS.
    // max_hp = 200 + 21*20 = 620, max_mana = 75 + 23*12 = 351, armor = 1 + 11/6 = 17/6.
    let (mut s, [z, _foe]) = duel(me(), target_pudge(500));
    s.observe(z).max_hp.assert_eq(620);
    s.observe(z).max_mana.assert_eq(351);
    s.observe(z).move_speed.assert_eq(fixed!(305));
    s.observe(z).armor.assert_ratio(17, 6, "1 + 11 AGI / 6");
    s.observe(z)
        .attack_damage
        .assert_in(Interval::data("29..=45 base + 23 INT", 52..=68));

    // L10 (+9 levels): STR = 21 + floor(18.9) = 39 -> 200 + 39*20 = 980 HP;
    // INT = 23 + floor(29.7) = 52 -> 75 + 52*12 = 699 mana;
    // AGI = 11 + 9*1.2 = 21.8 -> 1 + 21.8/6 = 4.6333 (strictly > 4.5 from floored 21 AGI).
    s.hero(z).level(10);
    s.observe(z).max_hp.assert_eq(980);
    s.observe(z).max_mana.assert_eq(699);
    s.observe(z)
        .armor
        .assert_gt(dotaoss_proto::Fixed::try_from_ratio(9, 2).expect("4.5"));

    // L10L talent (`special_bonus_hp_200`): +200 max HP -> 1180.
    s.hero(z).talent("special_bonus_hp_200");
    s.observe(z).max_hp.assert_eq(1180);

    // L11 (+10 levels): AGI = 11 + 10*1.2 = 23.0 exact -> armor = 1 + 23/6 = 29/6 exact.
    s.hero(z).level(11);
    s.observe(z).armor.assert_ratio(29, 6, "1 + 23 AGI / 6");

    // L25 (+24 levels): STR = 21 + floor(50.4) = 71 -> 200 + 71*20 + 200 = 1820 HP;
    // INT = 23 + floor(79.2) = 102 -> 75 + 102*12 = 1299 mana.
    s.hero(z).level(25);
    s.observe(z).max_hp.assert_eq(1820);
    s.observe(z).max_mana.assert_eq(1299);
}

#[test]
fn static_field_active_at_l1_and_scales_with_hero_level_on_spells() {
    // Static Field: 3.45% + 0.05% * level of target's current HP as Magical damage.
    // Pudge L1 + 5x Vitality Booster = 1950 max HP (0 extra HP regen), 27% MR (* 0.73).
    // L1:  3.5% * 1950 = 68.25 * 0.73 = 49.82 -> 49..=50.
    // L21: 4.5% * 1950 = 87.75 * 0.73 = 64.06 -> 64..=65.
    let (mut s, [z, foe]) = duel(
        me().learn(Ab::ARC_LIGHTNING, 1),
        target_pudge(350).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    let mark1 = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
    s.observe_damage_since(mark1, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data("3.5% of 1950 * 0.73 = 49.82", 49..=50));

    s.hero(z).level(21).refresh();
    s.hero(foe).refresh();
    let mark2 = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
    s.observe_damage_since(mark2, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data("4.5% of 1950 * 0.73 = 64.06", 64..=65));
}

/// Live Dota 7.42a (build 7029): right-click Static Field computes current HP BEFORE the attack's
/// physical damage (`4.5% * 1950 * 0.73 = 64.06` at L21). `dotaoss` runs
/// `on_attack_landed_lightning_hands` after attack damage is dealt (`systems/strike.rs:1856`),
/// yielding `61` (`4.5% * ~1840 * 0.73`).
#[test]
#[ignore = "pv3 RED: right-click Static Field reads current HP after attack damage instead of before"]
fn static_field_triggers_before_right_click_attack_damage() {
    let (mut s, [z, foe]) = duel(
        me(),
        target_pudge(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    let mark1 = s.checkpoint();
    s.hero(z).attack(foe).until_hit().stop();
    s.observe_damage_since(mark1, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data("3.5% of 1950 * 0.73 = 49.82", 49..=50));

    s.hero(z).level(21);
    s.hero(foe).refresh();
    let mark2 = s.checkpoint();
    s.hero(z).attack(foe).until_hit().stop();
    s.observe_damage_since(mark2, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data("4.5% of 1950 * 0.73 = 64.06", 64..=65));
}

#[test]
fn static_field_triggers_before_ability_damage_on_current_hp() {
    // At L11, Static Field = 3.45 + 11*0.05 = 4.0% of current HP.
    // Full 1950 HP Pudge (27% MR):
    // Before Bolt: 4.0% of 1950 = 78 raw * 0.73 = 56.94 -> 56..=57.
    // Bolt R4: 380 * 0.73 = 277.4 -> 277..=278.
    let (mut s, [z, foe]) = duel(
        me().level(11).learn(Ab::LIGHTNING_BOLT, 4),
        target_pudge(400).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::LIGHTNING_BOLT, foe).until_cast();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data("4.0% of 1950 * 0.73 = 56.94", 56..=57));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 277..=278));
}

#[test]
fn arc_lightning_bounce_applies_full_static_field_to_secondary_hero() {
    // A cast Arc Lightning's bounce shocks the second hero with a full Static Field, read before the
    // bounce's damage: 4.0% (L11) * 1950 * 0.73 = 56.94 on each Pudge, Arc 180 * 0.73 = 131.4.
    let (mut s, [z, foe, second]) = arena_passive([
        me().level(11).learn(Ab::ARC_LIGHTNING, 4),
        target_pudge(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        Seat::dire(Hero::PUDGE).east(450).passive().items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ]);
    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(mark, second)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data("180 * 0.73 = 131.4", 131..=132));
    s.observe_damage_since(mark, second)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data("4.0% of 1950 * 0.73 = 56.94", 56..=57));
}

#[test]
fn static_field_does_not_proc_on_missed_attacks() {
    // Right-click Static Field needs a landed attack: every attack misses Windranger's 100% Windrun
    // evasion, so neither the attack nor Static Field deals damage (unlike Lightning Hands' Arc,
    // `lightning_hands_procs_arc_lightning_even_when_attack_misses_evasion`).
    let (mut s, [z, wr]) = duel(
        me().level(11),
        dire(Hero::WINDRUNNER, 300)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .passive(),
    );
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let mark = s.checkpoint();
    let _ = s.hero(z).attack(wr);
    s.advance(1.2.s());
    s.hero(z).stop();
    s.observe_damage_since(mark, wr).by_attack().assert_eq(0);
    s.observe_damage_since(mark, wr)
        .by_ability(Ab::STATIC_FIELD)
        .assert_eq(0);
}

#[test]
fn static_field_is_disabled_by_break_on_both_attacks_and_abilities() {
    let (mut s, [z, foe]) = duel(
        me().level(11).learn(Ab::ARC_LIGHTNING, 4),
        target_pudge(300).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    s.break_passives(z, 4.s());
    s.observe(z).broken.assert_true();

    let mark_atk = s.checkpoint();
    s.hero(z).attack(foe).until_hit().stop();
    s.observe_damage_since(mark_atk, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_eq(0);

    let mark_cast = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
    s.observe_damage_since(mark_cast, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_eq(0);
    s.observe_damage_since(mark_cast, foe)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data("180 * 0.73 = 131.4", 131..=132));
}

#[test]
fn static_field_scales_with_spell_amp_ethereal_and_magic_resist() {
    // L11 Zeus (4.0% Static Field) + Kaya (+6% spell amp).
    // Pudge L1 + 5x Vitality Booster (1950 HP) + Ghost Scepter (+5 all stats -> +100 HP = 2050 HP,
    // +0.625% MR -> 27.625% MR, mult 0.72375; Ethereal -> -30% MR -> * 1.30).
    // Raw Static Field = 4.0% of 2050 = 82.
    // Final = 82 * 1.06 * 0.72375 * 1.30 = 81.78 -> 81..=82.
    let (mut s, [z, foe]) = duel(
        me().level(11).learn(Ab::ARC_LIGHTNING, 4).item("item_kaya"),
        target_pudge(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_ghost",
        ]),
    );
    s.hero(foe).use_item("item_ghost").until_cast();
    s.observe(foe).ethereal.assert_true();

    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data(
            "82 * 1.06 * 0.72375 * 1.30 = 81.78",
            81..=82,
        ));
}

#[test]
fn static_field_does_not_proc_on_item_casts() {
    // Active damage items (e.g. Dagon) must NOT trigger Static Field.
    let (mut s, [z, foe]) = duel(
        me().level(11).item("item_dagon"),
        target_pudge(400).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    let mark = s.checkpoint();
    s.hero(z).use_item_on("item_dagon", foe).until_cast();
    // Dota may not show the Dagon damage on the cast frame itself (read 0 once, 292 otherwise).
    s.advance(100.ms());
    s.observe_damage_since(mark, foe)
        .by_item("item_dagon")
        .assert_eq(292);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_eq(0);
}

#[test]
fn static_field_reduced_by_bkb_magic_resist_and_absorbed_by_pipe_barrier() {
    // Under BKB (Debuff Immunity grants +60% MR), Static Field deals 40% of normal damage:
    // Pudge L1 + BKB (+10 STR = 900 HP) + 4x Vitality Booster (+1000 HP) = 1900 HP.
    // L11 Static Field (4.0% of 1900 = 76) * 0.73 * 0.40 = 22.19 -> 22..=23.
    let (mut s, [z, foe]) = duel(
        me().level(11).learn(Ab::ARC_LIGHTNING, 4),
        target_pudge(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_black_king_bar",
        ]),
    );
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();

    let mark_bkb = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
    s.observe_damage_since(mark_bkb, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data("76 * 0.73 * 0.40 = 22.19", 22..=23));

    // Pipe of Insight barrier absorbs Static Field + Arc Lightning (0 HP lost from full HP).
    let (mut s2, [z2, foe2]) = duel(
        me().level(11).learn(Ab::ARC_LIGHTNING, 4),
        target_pudge(300).items(["item_vitality_booster", "item_pipe"]),
    );
    s2.hero(foe2).use_item("item_pipe").until_cast();
    let hp_before = s2.observe(foe2).hp;
    s2.hero(z2).cast_on(Ab::ARC_LIGHTNING, foe2).until_cast();
    (hp_before - s2.observe(foe2).hp).assert_eq(0);
}

#[test]
fn static_field_puts_enemy_blink_dagger_on_3s_damage_lockout() {
    // Static Field + Arc Lightning is normal magical damage (not HP Removal) -> 3s Blink lockout.
    let (mut s, [z, foe]) = duel(
        me().level(11).learn(Ab::ARC_LIGHTNING, 1),
        target_pudge(350).items(["item_vitality_booster", "item_blink"]),
    );
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
    s.advance(100.ms());
    s.hero(foe)
        .try_use_item_on("item_blink", arena_east(800))
        .expect_any_rejected();
    // After the 3.0s damage lockout expires, Blink Dagger is castable again.
    s.advance(3.1.s());
    s.hero(foe)
        .use_item_on("item_blink", arena_east(800))
        .until_cast();
    s.observe(foe).pos.assert_within(
        arena_east(800),
        Interval::data("blink destination", fixed!(0)..=fixed!(24)),
    );
}
