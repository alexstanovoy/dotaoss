//! Tidehunter Anchor Smash (E) ranks, base damage reduction, L10R, True Strike vs evasion,
//! Gleipnir AoE, Basic dispel, and BKB dormant debuff scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

#[test]
fn tidehunter_anchor_smash_ranks_l10r_dispel_true_strike_and_gleipnir_aoe() {
    // Build 7029 Anchor Smash:
    //   bonus_damage = 50 / 100 / 150 / 200 (instant physical attack, True Strike vs Windrun!),
    //   damage_reduction = -25 / -30 / -35 / -40% (-10% L10R -> -50%), 6s duration, Basic dispellable,
    //   CD = 7 / 6 / 5 / 4s, mana = 40/45/50/55,
    //   radius = attack_range (150 + 2*catch) + additional_range (225) (+60 Gleipnir!).
    let (mut s, [tide, foe, wr, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(220)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .offset(0, 220)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(430) // L10 Tide (5 catch): 160 + 225 = 385 (+24 hull = 409 < 430); Gleipnir 445+24=469 > 430!
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Rank sweep R1..R4 CD (7/6/5/4s) & scaling damage; far_foe at 430u missed without Gleipnir.
    let mut prev_min = 0;
    for (rank, cd_s, min_d) in [(1, 7, 100), (2, 6, 140), (3, 5, 180), (4, 4, 220)] {
        let _ = rank;
        s.hero(tide)
            .learn(Ab::ANCHOR_SMASH, 1)
            .refresh_hero(true, true);
        s.hero(foe).dispel(false, false).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(tide)
            .cast(Ab::ANCHOR_SMASH)
            .until_effect(foe, Ef::TIDEHUNTER_ANCHOR_SMASH);
        s.observe(tide)
            .ability(Ab::ANCHOR_SMASH)
            .cooldown
            .assert_in(Interval::data(
                "Anchor Smash CD",
                ((cd_s - 1) as u64).s()..=(cd_s as u64).s(),
            ));
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Anchor Smash scaling physical dmg",
            min_d..=(min_d + 100),
        ));
        s.observe_damage_since(m, far_foe).assert_eq(0);
        prev_min = min_d;
    }
    let _ = prev_min;

    // 2. R4 reduces L1 Pudge base attack damage (73 avg) by -40% (~44); L10R reduces by -50% (~37)!
    s.observe(foe).attack_damage.assert_in(Interval::data(
        "R4 Anchor Smash -40% base dmg on L1 Pudge (~44)",
        42..=46,
    ));

    // Basic dispel clears Anchor Smash debuff immediately (restores ~73 avg dmg).
    s.hero(foe).dispel(false, false);
    s.observe(foe)
        .has_effect(Ef::TIDEHUNTER_ANCHOR_SMASH)
        .assert_false();
    s.observe(foe).attack_damage.assert_in(Interval::data(
        "Pudge base dmg restored after Basic dispel (~73)",
        71..=75,
    ));

    // 3. L10R (-50%) + Gleipnir (+60 AoE -> hits far_foe at 430u!) + True Strike vs Windrun 100% evasion!
    s.hero(tide)
        .talent(TalentSlot::of::<1>())
        .item("item_gungir")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m2 = s.checkpoint();
    s.hero(tide)
        .cast(Ab::ANCHOR_SMASH)
        .until_effect(foe, Ef::TIDEHUNTER_ANCHOR_SMASH);
    s.observe(foe).attack_damage.assert_in(Interval::data(
        "L10R Anchor Smash -50% base dmg on L1 Pudge (~37)",
        35..=39,
    ));
    s.observe(wr)
        .has_effect(Ef::TIDEHUNTER_ANCHOR_SMASH)
        .assert_true();
    s.observe_damage_since(m2, wr).assert_in(Interval::data(
        "Anchor Smash True Strike hits Windrun 100% evasion",
        160..=320,
    ));
    s.observe(far_foe)
        .has_effect(Ef::TIDEHUNTER_ANCHOR_SMASH)
        .assert_true();
    s.observe_damage_since(m2, far_foe)
        .assert_in(Interval::data(
            "Gleipnir +60 AoE Anchor Smash hits far_foe at 430u",
            180..=340,
        ));
}

#[test]
fn tidehunter_anchor_smash_debuff_applies_dormant_under_bkb() {
    // Live Dota 7029: Anchor Smash damages a BKB'd enemy physically AND applies
    // `modifier_tidehunter_anchor_smash` dormantly under BKB (unreduced attack damage while BKB
    // holds, debuff active once BKB ends). DotaOSS (`systems/tidehunter.rs:216`) guards
    // `if !self.is_spell_blocked(v, false)` and skips applying `TIDEHUNTER_ANCHOR_SMASH` (`false`)!
    let (mut s, [tide, bkb_foe, plain_foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(10)
            .learn(Ab::ANCHOR_SMASH, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(0, 200)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(tide)
        .cast(Ab::ANCHOR_SMASH)
        .until_effect(plain_foe, Ef::TIDEHUNTER_ANCHOR_SMASH);
    // Positive controls: plain_foe got debuff, bkb_foe took physical damage.
    s.observe(plain_foe)
        .has_effect(Ef::TIDEHUNTER_ANCHOR_SMASH)
        .assert_true();
    s.observe_damage_since(m, bkb_foe).assert_in(Interval::data(
        "Anchor Smash physical dmg pierces BKB",
        180..=320,
    ));
    // Live Dota 7029: dormant modifier present on bkb_foe (`true`); DotaOSS skips it (`false`)!
    s.observe(bkb_foe)
        .has_effect(Ef::TIDEHUNTER_ANCHOR_SMASH)
        .assert_true();
}
