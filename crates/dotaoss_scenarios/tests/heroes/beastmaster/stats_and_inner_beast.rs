//! Base stats, level 1–30 growth, Inner Beast innate, and stat/damage talents for Beastmaster.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{bm_passive_vs_axe, bm_vs_lion, fx};
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::arena_offset;

#[test]
fn beastmaster_l1_base_stats_and_growth_l10_l11_l20_l21_l30() {
    // Dota 7.42a build 7029 Beastmaster (Universal, +0.45 dmg/attr):
    // STR 24 (+2.9), AGI 19 (+2.3), INT 16 (+1.9), base armor -1, base dmg 23..27 (avg 25),
    // MS 305, attack range 150, BAT 1.7, base AS 90.
    // L1:  HP 680,  Mana 267, Armor 13/6 (2.1667), Dmg 51.
    // L10: HP 1200, Mana 471, Armor -1 + 39.7/6 (5.6167). Dmg 79.
    // L11: HP 1260, Mana 495, Armor 6.0000, Dmg 83.
    // L20: HP 1780, Mana 699, Armor -1 + 62.7/6 (9.4500).
    // L21: HP 1840, Mana 723, Armor -1 + 65/6 (9.8333), Dmg 115.
    // L30: HP 2360, Mana 927, Armor -1 + 85.7/6 (13.2833).
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(1, &[], 500);
    s.advance(100.ms());

    s.observe(bm).max_hp.assert_eq(680);
    s.observe(bm).max_mana.assert_eq(267);
    s.observe(bm)
        .armor
        .assert_ratio(13, 6, "L1 Beastmaster armor -1 + 19/6");
    s.observe(bm).move_speed.assert_eq(fx(305));
    s.observe(bm).attack_damage.assert_eq(51);
    s.observe(bm).ability(Ab::WILD_AXES).level.assert_eq(0);
    s.observe(bm)
        .ability(Ab::SUMMON_RAZORBACK)
        .level
        .assert_eq(0);
    s.observe(bm).ability(Ab::SUMMON_RAPTOR).level.assert_eq(0);
    s.observe(bm).ability(Ab::PRIMAL_ROAR).level.assert_eq(0);
    s.observe(bm).has_effect(Ef::INNER_BEAST).assert_true();

    // L10
    s.hero(bm).level(10);
    s.advance(100.ms());
    s.observe(bm).max_hp.assert_eq(1200);
    s.observe(bm).max_mana.assert_eq(471);

    // L11 exact integer milestone (STR 53, AGI 42, INT 35).
    s.hero(bm).level(11);
    s.advance(100.ms());
    s.observe(bm).max_hp.assert_eq(1260);
    s.observe(bm).max_mana.assert_eq(495);
    s.observe(bm).attack_damage.assert_eq(83);

    // L20
    s.hero(bm).level(20);
    s.advance(100.ms());
    s.observe(bm).max_hp.assert_eq(1780);
    s.observe(bm).max_mana.assert_eq(699);

    // L21 exact integer milestone (STR 82, AGI 65, INT 54).
    s.hero(bm).level(21);
    s.advance(100.ms());
    s.observe(bm).max_hp.assert_eq(1840);
    s.observe(bm).max_mana.assert_eq(723);
    s.observe(bm).attack_damage.assert_eq(115);

    // L30
    s.hero(bm).level(30);
    s.advance(100.ms());
    s.observe(bm).max_hp.assert_eq(2360);
    s.observe(bm).max_mana.assert_eq(927);
}

#[test]
fn beastmaster_universal_attack_damage_matches_live_dota_per_level() {
    // Control: L1 (59 integral attrs) and L11 (130 integral attrs) match identically (51 and 83)
    // in both engines. At fractional levels L10/L20/L30, live Dota 7029 gives 79 / 111 / 143. Tight
    // Interval::data(v..=v) bypasses Lua assert_eq +-1 slack.
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(1, &[], 500);
    s.advance(100.ms());
    s.observe(bm)
        .attack_damage
        .assert_in(Interval::data("L1 integral control", 51..=51));

    s.hero(bm).level(10);
    s.advance(100.ms());
    s.observe(bm).attack_damage.assert_in(Interval::data(
        "L10 live Dota 7029 universal damage",
        79..=79,
    ));

    s.hero(bm).level(11);
    s.advance(100.ms());
    s.observe(bm)
        .attack_damage
        .assert_in(Interval::data("L11 integral control", 83..=83));

    s.hero(bm).level(20);
    s.advance(100.ms());
    s.observe(bm).attack_damage.assert_in(Interval::data(
        "L20 live Dota 7029 universal damage",
        111..=111,
    ));

    s.hero(bm).level(30);
    s.advance(100.ms());
    s.observe(bm).attack_damage.assert_in(Interval::data(
        "L30 live Dota 7029 universal damage",
        143..=143,
    ));
}

#[test]
fn beastmaster_inner_beast_innate_reports_level_one_at_spawn() {
    // Control: unlearned Wild Axes reports level 0 in both engines, and Inner Beast effect is active.
    // Live Dota 7029 reports `beastmaster_inner_beast` level 1; dotaoss hides/reports 0.
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(1, &[], 500);
    s.advance(100.ms());
    s.observe(bm).ability(Ab::WILD_AXES).level.assert_eq(0);
    s.observe(bm).has_effect(Ef::INNER_BEAST).assert_true();
    s.observe(bm).ability(Ab::INNER_BEAST).level.assert_eq(1);
}

#[test]
fn beastmaster_exact_l11_armor_matches_live_dota_without_q16_drift() {
    // Control: L1 armor (-1 + 19/6 = 13/6) matches in both engines.
    // At L11 (AGI = 19 + 10*2.3 = 42.0 exact), exact armor is 6.00000. Bracket two Q16.16
    // neighbours around 6.0.
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(1, &[], 500);
    s.advance(100.ms());
    s.observe(bm)
        .armor
        .assert_ratio(13, 6, "L1 exact armor control");

    s.hero(bm).level(11);
    s.advance(100.ms());
    s.observe(bm).armor.assert_in(Interval::data(
        "L11 exact armor 6.00000 (two Q16.16 neighbours)",
        Fixed { raw: 6 * 65536 - 1 }..=Fixed { raw: 6 * 65536 + 1 },
    ));
}

#[test]
fn inner_beast_aura_applies_to_owner_summons_and_manta_illusions_not_allies_and_radius() {
    // Inner Beast (1200u aura): affects Beastmaster, his Boar, and his Manta illusions inside 1200u,
    // NOT allied heroes. Test Boar at 1500u after 1.5s to verify aura drop distance & linger!
    let (mut s, [bm, ally, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(10)
            .learn(Ab::SUMMON_RAZORBACK, 4)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .offset(120, 40)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1550).held().no_auto_attack(),
    ])
    .build();
    s.advance(200.ms());

    s.observe(bm).has_effect(Ef::INNER_BEAST).assert_true();
    s.observe(ally).has_effect(Ef::INNER_BEAST).assert_false();

    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    s.unit(boar).hold();
    s.hero(bm).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(bm, 0);
    s.unit(ill).hold();
    s.advance(200.ms());

    s.observe_unit(boar)
        .has_effect(Ef::INNER_BEAST)
        .assert_true();
    s.observe_unit(ill)
        .has_effect(Ef::INNER_BEAST)
        .assert_true();

    // Move Boar to 1450u (well past 1200u) and wait 1.5s (well past 0.5s aura linger).
    s.unit(boar).at(arena_east(1450)).hold();
    s.advance(1.5.s());
    s.observe_unit(boar)
        .has_effect(Ef::INNER_BEAST)
        .assert_false();

    // Move back inside 1100u -> Inner Beast returns.
    s.unit(boar).at(arena_east(1100)).hold();
    s.advance(250.ms());
    s.observe_unit(boar)
        .has_effect(Ef::INNER_BEAST)
        .assert_true();
}

#[test]
fn inner_beast_gleipnir_widens_aura_radius() {
    // Inner Beast radius = 1200 (`affected_by_aoe_increase = 1`) -> +75 with Gleipnir = 1275.
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(10, &[(Ab::SUMMON_RAZORBACK, 1)], 1500);
    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    s.unit(boar).at(arena_east(1240)).hold();
    s.advance(1.0.s());
    s.observe_unit(boar)
        .has_effect(Ef::INNER_BEAST)
        .assert_false();

    // Equipping Gleipnir extends radius to 1275u -> Boar at 1240u gains Inner Beast; 1320u stays outside.
    s.hero(bm).item("item_gungir");
    s.advance(250.ms());
    s.observe_unit(boar)
        .has_effect(Ef::INNER_BEAST)
        .assert_true();
    s.unit(boar).at(arena_east(1320)).hold();
    s.advance(1.0.s());
    s.observe_unit(boar)
        .has_effect(Ef::INNER_BEAST)
        .assert_false();
}

#[test]
fn inner_beast_level_scaling_raises_attack_cadence_and_break_slows_it() {
    // L25 Beastmaster: base AS 90 + AGI 74 + Inner Beast (7 + 24*3 = 79) = 243 AS -> 1.7 / 2.43 = 0.700s/hit.
    // Under Break (losing +79 AS): 164 AS -> 1.7 / 1.64 = 1.037s/hit.
    // Over 2.40s after first landed hit:
    //   Unbroken: 3 follow-up hits (at ~0.70s, 1.40s, 2.10s; next ~2.80s, >3 ticks clear!).
    //   Broken (4.5s): 2 follow-up hits (at ~1.04s, 2.07s; next ~3.11s, >3 ticks clear!).
    // Target: ranged L1 Lion + 3x Heart (armor 3.0 -> phys mult 100/118 = 0.847458, ZERO melee block!).
    // L25 BM dmg 125..129 (127 avg): per hit on 3-armor Lion = 105..=111.
    let (mut s, [bm, lion]) = bm_vs_lion(25, &[], 140);
    s.hero(lion)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // Unbroken cadence: 3 follow-up hits in 2.40s -> 3 * (105..=111) = 315..=333.
    s.hero(bm).attack(lion).until_hit_on(lion);
    let m1 = s.checkpoint();
    s.advance(2.40.s());
    s.hero(bm).stop();
    s.observe_damage_since(m1, lion)
        .by_attack()
        .assert_in(Interval::data(
            "three blows in 2.40 s: 3 * (105..=112)",
            315..=336,
        ));

    // Broken cadence: 2 follow-up hits in 2.40s -> 2 * (105..=111) = 210..=222.
    s.hero(lion).set_pools(100, 100);
    s.break_passives(bm, 4.5.s());
    s.advance(600.ms());
    s.observe(bm).broken.assert_true();
    s.hero(bm).attack(lion).until_hit_on(lion);
    let m2 = s.checkpoint();
    s.advance(2.40.s());
    s.hero(bm).stop();
    s.observe_damage_since(m2, lion)
        .by_attack()
        .assert_in(Interval::data(
            "2 follow-up hits in 2.40s at 164 AS under Break on 3-armor ranged Lion",
            210..=224,
        ));
}

#[test]
fn beastmaster_stat_and_unit_damage_talents_l10r_l15r_l20l_l20r() {
    // L10R (`special_bonus_armor_4`): +4 armor on BM.
    // L15R (`special_bonus_unique_beastmaster_5`): +15 MS on BM & Boar.
    // L20L (`special_bonus_unique_beastmaster_6`): +300 HP on BM & Boar.
    // L20R (`special_bonus_unique_beastmaster_2`): +30 bonus damage on BM, Boar, Thunderhide; NOT Raptor.
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(
        20,
        &[(Ab::SUMMON_RAZORBACK, 4), (Ab::SUMMON_RAPTOR, 1)],
        1500,
    );
    s.advance(100.ms());
    s.hero(bm)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast()
        .cast(Ab::SUMMON_RAPTOR)
        .until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    let raptor = s.summoned(bm, Ab::SUMMON_RAPTOR, "npc_dota_beastmaster_hawk", 0);
    s.unit(boar).hold();
    s.advance(100.ms());

    // L20 bare baselines (Dmg 111).
    // R4 Boar: HP 750, MS 350, Dmg 75. R1 Raptor: HP 200.
    s.observe(bm).max_hp.assert_eq(1780);
    s.observe(bm).move_speed.assert_eq(fx(305));
    s.observe_unit(boar).max_hp.assert_eq(750);
    s.observe_unit(boar).move_speed.assert_eq(fx(350));
    s.observe_unit(boar).attack_damage.assert_eq(75);
    s.observe_unit(raptor).max_hp.assert_eq(200);

    // L10R (+4 armor): L20 BM armor 9.45 -> 13.45.
    s.hero(bm).talent(TalentSlot::of::<1>());
    s.advance(100.ms());
    s.observe(bm).armor.assert_in(Interval::data(
        "L20 BM armor with L10R +4 (9.45 + 4 = 13.45)",
        Fixed::from_ratio(13449, 1000)..=Fixed::from_ratio(13451, 1000),
    ));

    // L15R (+15 MS): BM 305 -> 320; Boar 350 -> 365.
    s.hero(bm).talent(TalentSlot::of::<3>());
    s.advance(100.ms());
    s.observe(bm).move_speed.assert_eq(fx(320));
    s.observe_unit(boar).move_speed.assert_eq(fx(365));

    // L20L (+300 HP): BM 1780 -> 2080; Boar 750 -> 1050.
    s.hero(bm).talent(TalentSlot::of::<4>());
    s.advance(100.ms());
    s.observe(bm).max_hp.assert_eq(2080);
    s.observe_unit(boar).max_hp.assert_eq(1050);

    // L20R (+30 damage): raise to L29 so both L20L and L20R can be learned together!
    // Summon a fresh Boar after L20R (existing summons do NOT retroactively gain L20R in Dota 7029;
    // pinned in `beastmaster_l20r_does_not_retroactively_buff_existing_summons`).
    s.hero(bm)
        .level(29)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(bm)
        .attack_damage
        .assert_in(Interval::data("L29 BM + L20R +30 dmg", 170..=170));
    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let fresh_boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 1);
    s.unit(fresh_boar).hold();
    s.advance(100.ms());
    s.observe_unit(fresh_boar).attack_damage.assert_eq(105);
}

#[test]
fn beastmaster_l20r_damage_talent_survives_break() {
    // Control: L20R raises L20 BM damage by +30 (111 -> 141).
    // Under Break, live Dota 7029 keeps BM's L20R +30 damage (141).
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(20, &[], 1500);
    s.advance(100.ms());
    s.observe(bm)
        .attack_damage
        .assert_in(Interval::data("control: L20 BM before L20R", 111..=111));

    s.hero(bm).talent(TalentSlot::of::<5>());
    s.advance(100.ms());
    s.observe(bm).attack_damage.assert_in(Interval::data(
        "control: L20 BM with L20R +30 before Break",
        141..=141,
    ));

    s.break_passives(bm, 3.s());
    s.advance(200.ms());
    s.observe(bm).broken.assert_true();
    s.observe(bm).attack_damage.assert_in(Interval::data(
        "L20 BM keeps L20R +30 under Break in Dota 7029 (live: 141)",
        141..=141,
    ));
}

#[test]
fn beastmaster_l20r_damage_talent_manta_illusion_and_newly_summoned_thunderhide() {
    // Manta illusion does NOT inherit L20R +30 bonus damage (stays at base 132 with Manta stats).
    // Newly summoned Thunderhide after taking L20R gets +30 (90 -> 120) in both engines.
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(20, &[(Ab::SUMMON_RAZORBACK, 4)], 1500);
    s.hero(bm).scepter().item(ItemId::MANTA);
    s.advance(100.ms());

    s.hero(bm).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(bm, 0);
    s.unit(ill).hold();
    s.advance(100.ms());
    s.observe_unit(ill).attack_damage.assert_eq(132);

    // Take L20R (+30 damage): Manta illusion stays 132; fresh Thunderhide spawns at 120.
    s.hero(bm).talent(TalentSlot::of::<5>());
    s.advance(100.ms());
    s.observe_unit(ill).attack_damage.assert_eq(132);
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    s.unit(hide).hold();
    s.advance(100.ms());
    s.observe_unit(hide).attack_damage.assert_eq(120);
}

#[test]
fn beastmaster_l20r_does_not_retroactively_buff_existing_summons() {
    // Control: newly summoned Boar (105) and Thunderhide (120) after L20R gain +30 in both engines.
    // Existing Boar (75) and existing Thunderhide (90) summoned BEFORE L20R stay unbuffed in
    // live Dota 7029.
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(20, &[(Ab::SUMMON_RAZORBACK, 4)], 1500);
    s.hero(bm).scepter();
    s.advance(100.ms());

    s.hero(bm)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast()
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    let old_boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    let old_hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    s.unit(old_boar).hold();
    s.unit(old_hide).hold();
    s.advance(100.ms());
    s.observe_unit(old_boar).attack_damage.assert_eq(75);
    s.observe_unit(old_hide).attack_damage.assert_eq(90);

    s.hero(bm)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    // Control: newly summoned Boar gets +30 (105) in both engines.
    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let new_boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 1);
    s.unit(new_boar).hold();
    s.advance(100.ms());
    s.observe_unit(new_boar).attack_damage.assert_eq(105);

    // Existing Boar (75) and Thunderhide (90) do NOT gain +30 retroactively in live Dota 7029.
    s.observe_unit(old_boar)
        .attack_damage
        .assert_in(Interval::data(
            "existing Boar stays 75 in live Dota 7029",
            75..=75,
        ));
    s.observe_unit(old_hide)
        .attack_damage
        .assert_in(Interval::data(
            "existing Thunderhide stays 90 in live Dota 7029",
            90..=90,
        ));
}

#[test]
fn inner_beast_aura_lingers_half_a_second_after_leaving_radius() {
    // Standard Dota 2 aura linger (0.5s): after Boar moves from inside 1200u out to 1500u,
    // `modifier_beastmaster_inner_beast` lingers at +0.25s and expires by +0.75s.
    // Controls (equal in both engines): Boar has Inner Beast inside 1200u and loses it by +0.75s.
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(10, &[(Ab::SUMMON_RAZORBACK, 4)], 1600);
    s.advance(100.ms());
    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    s.unit(boar).at(arena_east(300)).hold();
    s.advance(200.ms());
    s.observe_unit(boar)
        .has_effect(Ef::INNER_BEAST)
        .assert_true();

    // Move Boar past 1200u radius: still lingers at +250ms, gone by +750ms.
    s.unit(boar).at(arena_east(1500)).hold();
    s.advance(250.ms());
    s.observe_unit(boar)
        .has_effect(Ef::INNER_BEAST)
        .assert_true();
    s.advance(500.ms());
    s.observe_unit(boar)
        .has_effect(Ef::INNER_BEAST)
        .assert_false();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: with Beastmaster 5000 units away a boar beside an illusion of him kept Inner Beast, and
/// lost it within half a second of the illusion's end.
#[test]
#[ignore = "pv3 RED: an illusion of Beastmaster carries no Inner Beast"]
fn beastmaster_illusion_keeps_inner_beast_on_a_razorback_beside_it() {
    let (mut s, [beastmaster, _]) = arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(20)
            .learn(Ab::SUMMON_RAZORBACK, 4),
        Seat::dire(HeroId::AXE).east(2400),
    ]);
    s.hero(beastmaster).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summons_of(beastmaster)[0];
    s.unit(boar).hold();
    let illusion = s.spawn_manta_illusions(beastmaster)[0];
    s.unit(illusion).hold();
    s.hero(beastmaster).at(arena_offset(0, 4000)).hold();
    s.advance(1.5.s());
    s.observe(illusion).alive.assert_true();
    s.observe(boar).has_effect(Ef::INNER_BEAST).assert_true();
}
