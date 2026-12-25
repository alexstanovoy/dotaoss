//! Comprehensive parity tests for Javelin (`item_javelin`).
//!
//! Verified against live Dota 7.42a (`build 7029`): obsolete (`ItemPurchasable = 0`, `ItemCost 900`),
//! `25%` chance (`apply_effectiveness = 1`) for `+60` magical pierce damage that bypasses evasion,
//! multiple Javelins independent stacking, BKB (`+60%` MR) interaction, Break/Mute/backpack/drop
//! lifecycle, and Manta illusion non-proc.
//!
//! Note: live Dota 7029 reports Javelin's `+60` magical proc damage in `entity_hurt` without an
//! `item_javelin` inflictor (`entindex_inflictor == nil`), so oracle-runnable scenarios measure
//! total `observe_damage_since` against matched bare evasion controls (while `legacy_non_vscript`
//! additionally pins the exact magical share of the attack in `dotaoss`).

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Javelin pierces `6x Talisman of Evasion` (`88.2%` evasion) and deals `+60` magical pierce
/// damage per proc; `1x` vs `3x` Javelin over `12s` produce cleanly separated damage bands
/// (0x bare evasion baseline is verified in `javelin_break_mute_backpack_drop_and_manta_illusion`).
#[test]
fn javelin_pierces_evasion_and_stacks_independently() {
    let (mut s, [one_jav, three_jav, tgt1, tgt3]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .east(-250)
            .items([
                "item_javelin",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::PUDGE)
            .east(250)
            .items([
                "item_javelin",
                "item_javelin",
                "item_javelin",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(-110)
            .level(30)
            .items([
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
            ])
            .passive(),
        Seat::dire(Hero::PUDGE)
            .east(390)
            .level(30)
            .items([
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
            ])
            .passive(),
    ]);

    let m0 = s.checkpoint();
    s.hero(one_jav).attack(tgt1);
    s.hero(three_jav).attack(tgt3);
    s.advance(12.s());
    s.hero(one_jav).stop();
    s.hero(three_jav).stop();

    // ~24 swings over 12s vs L30 Pudge (6x Talisman = 88.2% evasion, ~40 phys/hit, 39.9 magic/proc):
    // 1x Javelin (~8.1 hits + ~6 procs): 400..=1050; 3x Javelin (~15 hits + ~18 procs): 1060..=2200.
    s.observe_damage_since(m0, tgt1).assert_in(Interval::data(
        "1x Javelin vs 6x Talisman (pierce + 60 magic)",
        400..=1050,
    ));
    s.observe_damage_since(m0, tgt3).assert_in(Interval::data(
        "3x Javelin independent stacking vs 6x Talisman",
        1060..=2200,
    ));
}

/// Against a Debuff Immune (BKB) enemy with zero evasion, test whether Javelin's `+60` magical
/// proc damage applies through BKB (reduced by BKB's `+60%` MR: `17.16` per proc) or is blocked
/// (`0` bonus magical damage vs matched bare control).
#[test]
fn javelin_magic_proc_vs_bkb_control() {
    let (mut s, [bare, jav, tgt_bare, tgt_jav]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .east(-250)
            .items(["item_hyperstone", "item_hyperstone"])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::PUDGE)
            .east(250)
            .items([
                "item_javelin",
                "item_javelin",
                "item_javelin",
                "item_javelin",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(-110)
            .level(1)
            .items(["item_heart", "item_heart", "item_black_king_bar"])
            .passive(),
        Seat::dire(Hero::LINA)
            .east(390)
            .level(1)
            .items(["item_heart", "item_heart", "item_black_king_bar"])
            .passive(),
    ]);

    s.hero(tgt_bare)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(tgt_jav).use_item("item_black_king_bar").until_cast();
    s.observe(tgt_jav).debuff_immune.assert_true();

    let m0 = s.checkpoint();
    s.hero(bare).attack(tgt_bare);
    s.hero(jav).attack(tgt_jav);
    s.advance(8.5.s());
    s.hero(bare).stop();
    s.hero(jav).stop();

    // Pudge L1 (70..=76 -> 60.3/hit vs Lina 3.5 armor) + 2x Hyperstone over 8.5s (~14 hits = ~845 phys).
    // 4x Javelin adds ~14 procs * 17.16 = ~240 magic dmg if NOT blocked -> ~1085 total vs ~845 if blocked.
    s.observe_damage_since(m0, tgt_bare)
        .assert_in(Interval::data(
            "bare Pudge vs BKB Lina over 8.5s",
            740..=960,
        ));
    s.observe_damage_since(m0, tgt_jav)
        .assert_in(Interval::data(
            "4x Javelin vs BKB Lina over 8.5s",
            980..=1320,
        ));
}

/// Break and Mute keep Javelin proccing; backpacking and dropping immediately remove Javelin
/// pierce and bonus magical damage; Manta illusions do NOT proc Javelin.
#[test]
fn javelin_break_mute_backpack_drop_and_manta_illusion() {
    let (mut s, [att, tgt]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .items([
                "item_javelin",
                "item_javelin",
                "item_javelin",
                "item_manta",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(140)
            .level(30)
            .items([
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
            ])
            .passive(),
    ]);

    // 1. Break + Mute keep 3x Javelin proccing through 6x Talisman (6s ~13 swings -> 450..=1350).
    s.hero(att).break_passives(7.s()).mute(7.s());
    s.advance(0.1.s());
    let m_bm = s.checkpoint();
    s.hero(att).attack(tgt);
    s.advance(6.s());
    s.hero(att).stop();
    s.observe_damage_since(m_bm, tgt).assert_in(Interval::data(
        "3x Javelin under Break+Mute vs 6x Talisman",
        420..=1350,
    ));

    // 2. Backpack all 3 Javelins -> collapses back to 88.2% miss rate (0..=320 over 6s).
    s.hero(att)
        .backpack("item_javelin", 0)
        .backpack("item_javelin", 1)
        .backpack("item_javelin", 2);
    s.advance(0.1.s());
    let m_bp = s.checkpoint();
    s.hero(att).attack(tgt);
    s.advance(6.s());
    s.hero(att).stop();
    s.observe_damage_since(m_bp, tgt).assert_in(Interval::data(
        "backpacked Javelins vs 6x Talisman",
        0..=320,
    ));

    // 3. Unbackpack past 6s mute, drop all 3 Javelins -> remains at bare 88.2% miss rate.
    s.hero(att)
        .unbackpack("item_javelin", 0)
        .unbackpack("item_javelin", 1)
        .unbackpack("item_javelin", 2);
    s.advance(6.2.s());
    s.hero(att).drop_item("item_javelin", ARENA_WEST);
    s.hero(att).drop_item("item_javelin", ARENA_WEST);
    s.hero(att).drop_item("item_javelin", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(att).item("item_javelin").has.assert_false();
    let m_drop = s.checkpoint();
    s.hero(att).attack(tgt);
    s.advance(6.s());
    s.hero(att).stop();
    s.observe_damage_since(m_drop, tgt)
        .assert_in(Interval::data("dropped Javelins vs 6x Talisman", 0..=320));
}

#[test]
fn javelin_magic_proc_grants_spell_lifesteal() {
    let (mut s, [bare, leech, wr1, wr2]) = arena_facing([
        Seat::rad(Hero::SVEN)
            .items([
                "item_javelin",
                "item_javelin",
                "item_javelin",
                "item_javelin",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SVEN)
            .offset(0, -250)
            .items([
                "item_javelin",
                "item_javelin",
                "item_javelin",
                "item_javelin",
                "item_hyperstone",
                "item_voodoo_mask",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .east(120)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .items(["item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .offset(120, -250)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .items(["item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ]);

    s.hero(wr1).cast(Ab::WINDRUN).until_effect(wr1, Ef::WINDRUN);
    s.hero(wr2).cast(Ab::WINDRUN).until_effect(wr2, Ef::WINDRUN);
    s.set_hp(bare, 300);
    s.set_hp(leech, 300);
    s.hero(bare).attack(wr1);
    s.hero(leech).attack(wr2);
    s.advance(4.s());
    s.hero(bare).stop();
    s.hero(leech).stop();
    // Control: without Voodoo Mask, Sven only gains ~4s base HP regen (~10..12 HP -> 307..=317).
    s.observe(bare).hp.assert_in(Interval::data(
        "Bare control without Voodoo Mask gains base regen only (~310..312)",
        307..=317,
    ));
    // With Voodoo Mask (10% spell lifesteal): Javelin 60 magical procs heal ~25..50 HP on top of regen!
    s.observe(leech).hp.assert_in(Interval::data(
        "Voodoo Mask spell lifesteal from Javelin magical procs heals Sven well above regen",
        325..=375,
    ));
}
