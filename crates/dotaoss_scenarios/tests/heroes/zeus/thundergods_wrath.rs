//! Thundergod's Wrath (R) rank sweep, global hits, invis/smoke/banish/BKB, talents, stacking, and Refresher.

use super::*;
use dotaoss_testkit::{Interval, arena_offset};

#[test]
fn thundergods_wrath_rank_sweep_damage_mana_cd_and_l15_talent() {
    // Ranks 1..3: damage 275/425/575 (+65 L15R -> 640), mana 250/375/500, CD 130s.
    // L18 Zeus: INT = 23 + floor(17*3.3 = 56.1) = 79 -> max_mana = 75 + 79*12 = 1023.
    // On Pudge L1 (27% MR -> *0.73): R1=200.75, R2=310.25, R3=419.75, R3+L15R=467.2.
    let (mut s, [z, foe]) = duel(
        me().level(18),
        target_pudge(1500).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    for (expected_mana, lo, hi) in [(250, 200, 201), (375, 310, 311), (500, 419, 420)] {
        s.hero(z).learn(Ab::THUNDERGODS_WRATH, 1).refresh();
        s.hero(foe).refresh();
        let mark = s.checkpoint();
        s.hero(z).cast(Ab::THUNDERGODS_WRATH).until_damage_on(foe);
        s.observe(z).mana.assert_eq(1023 - expected_mana);
        s.observe(z)
            .ability(Ab::THUNDERGODS_WRATH)
            .cooldown
            .assert_in(Interval::data(
                "130s minus 0..1 tick",
                129900.ms()..=130050.ms(),
            ));
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::THUNDERGODS_WRATH)
            .assert_in(Interval::data("base wrath * 0.73", lo..=hi));
    }

    // L15R (`special_bonus_unique_zeus_4`): +65 damage -> 640 * 0.73 = 467.2.
    s.hero(z).talent("special_bonus_unique_zeus_4").refresh();
    s.hero(foe).refresh();
    let mark = s.checkpoint();
    s.hero(z).cast(Ab::THUNDERGODS_WRATH).until_damage_on(foe);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_in(Interval::data("640 * 0.73 = 467.2", 467..=468));
}

#[test]
fn thundergods_wrath_hits_all_enemy_heroes_globally() {
    let (mut s, [z, ld, foe2]) = arena_passive([
        me().level(18).learn(Ab::THUNDERGODS_WRATH, 3),
        dire(Hero::LONE_DRUID, 1200).level(7),
        Seat::dire(Hero::PUDGE)
            .at(arena_offset(-1500, 0))
            .passive()
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ]);

    let mark = s.checkpoint();
    s.hero(z).cast(Ab::THUNDERGODS_WRATH).until_damage_on(foe2);
    s.observe_damage_since(mark, ld)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_eq(416);
    s.observe_damage_since(mark, foe2)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_in(Interval::data("575 * 0.73 = 419.75", 419..=420));
}

/// Live Dota 7.42a (build 7029): Thundergod's Wrath hits Lone Druid's Spirit Bear (`CreepHero`,
/// KV `ConsideredHero 1`) for `575 * 0.75 = 431.25` (`430..=432` on 25% MR). `dotaoss` drops it
/// twice in `cast_thundergods_wrath`: `.of_kinds(UnitTargets::HERO)` without
/// `UnitFilter::INCLUDE_CREEP_HEROES` (`systems/zeus.rs:487`) and the `is_non_illusion_hero`
/// retain (`systems/zeus.rs:491`), so Spirit Bear takes `0`.
#[test]
#[ignore = "pv3 RED: Thundergod's Wrath skips Lone Druid Spirit Bear (CreepHero)"]
fn thundergods_wrath_hits_lone_druid_spirit_bear() {
    let (mut s, [z, ld]) = arena_passive([
        me().level(18).learn(Ab::THUNDERGODS_WRATH, 3),
        dire(Hero::LONE_DRUID, 1200).level(7),
    ]);
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);

    let mark = s.checkpoint();
    s.hero(z).cast(Ab::THUNDERGODS_WRATH).until_damage_on(ld);
    s.observe_damage_since(mark, bear)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_in(Interval::data(
            "575 * 0.75 (bear 25% MR) = 431.25",
            430..=432,
        ));
}

#[test]
fn thundergods_wrath_reveals_and_damages_invisible_heroes() {
    let (mut s, [z, riki, pudge]) = arena_passive([
        me().level(18)
            .learn(Ab::THUNDERGODS_WRATH, 3)
            .talent("special_bonus_unique_zeus_4"),
        dire(Hero::RIKI, 1200)
            .level(6)
            .learn(Ab::CLOAK_AND_DAGGER, 1),
        target_pudge(1500).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_invis_sword",
        ]),
    ]);
    s.wait_status(riki, Sf::INVISIBLE);
    s.hero(pudge).use_item("item_invis_sword").until_cast();
    s.wait_status(pudge, Sf::INVISIBLE);

    let mark = s.checkpoint();
    s.hero(z).cast(Ab::THUNDERGODS_WRATH).until_damage_on(pudge);
    s.observe_damage_since(mark, riki)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_eq(464);
    s.observe_damage_since(mark, pudge)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_in(Interval::data("640 * 0.73 = 467.2", 467..=468));
}

#[test]
fn thundergods_wrath_skips_invulnerable_cyclone_and_banished_astral_and_reduces_on_bkb() {
    let (mut s, [z, foe_eul, foe_od, foe_bkb]) = arena_passive([
        me().level(18).learn(Ab::THUNDERGODS_WRATH, 3),
        target_pudge(1000).items(["item_vitality_booster", "item_cyclone"]),
        dire(Hero::OBSIDIAN_DESTROYER, 1200)
            .level(7)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4),
        Seat::dire(Hero::SVEN)
            .at(arena_offset(1000, 300))
            .items(["item_vitality_booster", "item_black_king_bar"]),
    ]);
    s.hero(foe_eul)
        .use_item_on(Item::CYCLONE, foe_eul)
        .until_cast();
    s.hero(foe_od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe_od)
        .until_cast();
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();

    let mark = s.checkpoint();
    s.hero(z)
        .cast(Ab::THUNDERGODS_WRATH)
        .until_damage_on(foe_bkb);
    s.observe_damage_since(mark, foe_eul)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_eq(0);
    s.observe_damage_since(mark, foe_od)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_eq(0);
    // BKB grants +60% MR -> 575 * 0.73 * 0.40 = 167.9 -> 167..=168.
    s.observe_damage_since(mark, foe_bkb)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_in(Interval::data("575 * 0.73 * 0.40 = 167.9", 167..=168));
}

#[test]
fn thundergods_wrath_cast_point_interrupt_and_refresher_double_cast_static_field_order() {
    // L11 Zeus: INT = 23 + floor(10*3.3) = 56 -> max_mana = 75 + 56*12 = 747; + Energy Booster (+250) -> 997.
    // Actually Refresher costs 350 mana, Wrath R2 costs 375 mana -> 375 + 350 + 375 = 1100 mana -> use L18!
    // L18 Zeus max_mana = 1023 + Point Booster (+175) = 1198; Static Field = 3.45 + 18*0.05 = 4.35%.
    // Pudge L1 + 5x Vitality Booster = 1950 HP (27% MR).
    let (mut s, [z, foe]) = duel(
        me().level(18)
            .learn(Ab::THUNDERGODS_WRATH, 2)
            .items(["item_refresher", "item_point_booster"]),
        target_pudge(1200).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    // Cancelling during 0.4s cast point spends 0 mana, 0 CD, 0 damage.
    let mark_cancel = s.checkpoint();
    let _ = s.hero(z).cast(Ab::THUNDERGODS_WRATH);
    s.advance(200.ms());
    s.hero(z).stop();
    s.advance(300.ms());
    s.observe(z).mana.assert_eq(1198);
    s.observe(z)
        .ability(Ab::THUNDERGODS_WRATH)
        .cooldown
        .assert_eq(0.s());
    s.observe_damage_since(mark_cancel, foe)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_eq(0);

    // 1st cast: SF = 4.35% of 1950 = 84.825 * 0.73 = 61.92 -> 61..=62; Wrath R2 = 425 * 0.73 = 310.25 -> 310..=311.
    // Remaining HP ~ 1578 -> 2nd SF = 4.35% of 1578 = 68.64 * 0.73 = 50.1 -> 49..=52.
    let mark1 = s.checkpoint();
    s.hero(z).cast(Ab::THUNDERGODS_WRATH).until_damage_on(foe);
    s.observe_damage_since(mark1, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data(
            "1st SF: 4.35% of 1950 * 0.73 = 61.92",
            61..=62,
        ));
    s.observe_damage_since(mark1, foe)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_in(Interval::data("1st Wrath: 425 * 0.73 = 310.25", 310..=311));

    s.hero(z).use_item("item_refresher").until_cast();
    let mark2 = s.checkpoint();
    s.hero(z).cast(Ab::THUNDERGODS_WRATH).until_damage_on(foe);
    s.observe_damage_since(mark2, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data("2nd SF on ~1578 HP: ~50.1", 49..=52));
    s.observe_damage_since(mark2, foe)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_in(Interval::data("2nd Wrath: 425 * 0.73 = 310.25", 310..=311));
}

#[test]
fn thundergods_wrath_multiplicative_magic_resist_and_spell_amp_stacking() {
    // Multiplicative MR: Pudge L1 (27% MR) + Cloak (18% MR) -> 0.73 * 0.82 = 0.5986.
    // Kaya (+6% spell amp) -> R3 Wrath 575 * 1.06 * 0.5986 = 364.85 -> 364..=365.
    let (mut s, [z, foe]) = duel(
        me().level(18)
            .learn(Ab::THUNDERGODS_WRATH, 3)
            .item("item_kaya"),
        target_pudge(1200).items(["item_vitality_booster", "item_cloak"]),
    );
    let mark = s.checkpoint();
    s.hero(z).cast(Ab::THUNDERGODS_WRATH).until_damage_on(foe);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::THUNDERGODS_WRATH)
        .assert_in(Interval::data(
            "575 * 1.06 * 0.73 * 0.82 = 364.85",
            364..=365,
        ));
}
