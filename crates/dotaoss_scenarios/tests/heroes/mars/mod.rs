//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Mars (`npc_dota_hero_mars`).

mod dotaoss_only;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

const DIRE_FOUNTAIN: Vec2 = Vec2::from_ints(16368, 15808);
const RADIANT_FOUNTAIN: Vec2 = Vec2::from_ints(1760, 2278);

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

// =============================================================================
// Section A: Base Stats, Growth (L1..L30), and Dauntless Innate
// =============================================================================

#[test]
fn mars_base_stats_growth_l1_to_l30_and_dauntless_regen_outnumbered_and_break() {
    // Mars 7.42a (`build 7029`, Strength):
    // STR 23 (+3.7), AGI 18 (+1.7), INT 21 (+2.4), base armor 0, dmg 26..34 (avg 30 + floor(STR)),
    // MS 310, melee attack range 250.
    // Dauntless innate: +50% HP regen per excess enemy hero (>1) within 900u; allied hero arrival
    // does NOT reduce excess count; suspended while Broken; bounded with SnY + Heart (no feedback explosion).
    let (mut s, [mars, ally, foe1, foe2, foe3]) = TestServer::arena([
        Seat::rad(HeroId::MARS).level(1),
        Seat::rad(HeroId::AXE).east(-1200),
        Seat::dire(HeroId::SVEN)
            .east(200)
            .item(ItemId::SILVER_EDGE)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(1200),
        Seat::dire(HeroId::LION).east(1300),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // L1: HP 660 (200+20*23), Mana 327 (75+12*21), Armor 3.0 (0+18/6), MS 310, avg dmg 53 (30+23).
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).max_mana.assert_eq(327);
    s.observe(mars).move_speed.assert_eq(fx(310));
    s.observe(mars).armor.assert_in(Interval::data(
        "L1 Mars armor 0 + 18/6 = 3.0",
        Fixed::from_ratio(299, 100)..=Fixed::from_ratio(301, 100),
    ));
    s.observe(mars).attack_damage.assert_eq(53);

    // Level growth: L11 HP/Mana, L21 (STR 97 -> dmg 127, HP 2140, Mana 903),
    // L30 (STR 130.3->130, AGI 67.3, INT 90.6->90 -> HP 2800, Mana 1155, dmg 160).
    s.hero(mars).level(11);
    s.advance(100.ms());
    s.observe(mars).max_hp.assert_eq(1400);
    s.observe(mars).max_mana.assert_eq(615);

    s.hero(mars).level(21);
    s.advance(100.ms());
    s.observe(mars).max_hp.assert_eq(2140);
    s.observe(mars).max_mana.assert_eq(903);
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 96.9999847 and loses the
    // point (live 126). The exact decimal is whole: 127.
    s.observe(mars).attack_damage.assert_eq(127);

    s.hero(mars).level(30);
    s.advance(100.ms());
    s.observe(mars).max_hp.assert_eq(2800);
    s.observe(mars).max_mana.assert_eq(1155);
    s.observe(mars).attack_damage.assert_eq(160);

    // Dauntless HP regen test with Heart (+40 STR) + SnY (+16 STR) -> 3920 max HP (bounded, no explosion!):
    // After 1000 Pure dmg (2920 HP), 2.0s regen:
    // - 1v1 (no Dauntless): ~2920 + 172 = ~3092
    // - 1v3 + ally (2 excess -> +100% regen): ~2920 + 338 = ~3258
    // - 1v3 Broken (Silver Edge hit + 1000 dmg): unboosted rate (~2860)
    s.hero(mars)
        .item(ItemId::HEART)
        .item(ItemId::SANGE_AND_YASHA);
    s.advance(100.ms());
    s.hero(foe1).hit(mars, 1000, DamageKind::Pure);
    s.advance(2.0.s());
    s.observe(mars).hp.assert_in(Interval::data(
        "1v1 Mars+Heart+SnY 2s regen (no Dauntless bonus: ~3092)",
        3030..=3150,
    ));

    // Bring foe2 + foe3 + ally inside 900u -> ally does NOT cancel 2-excess Dauntless (+100% regen)!
    s.hero(mars).refresh_hero(true, true);
    s.hero(ally).at(arena_east(-250));
    s.hero(foe2).at(arena_east(400));
    s.hero(foe3).at(arena_east(500));
    s.advance(200.ms());
    s.hero(foe1).hit(mars, 1000, DamageKind::Pure);
    s.advance(2.0.s());
    s.observe(mars).hp.assert_in(Interval::data(
        "1v3 Mars+Heart+SnY+ally 2s Dauntless +100% regen (bounded, ~3258)",
        3185..=3340,
    ));

    // Silver Edge Break suspends Dauntless bonus regen (drops back to 1v1 rate)!
    s.hero(mars).refresh_hero(true, true);
    s.hero(foe1).use_item(ItemId::SILVER_EDGE);
    s.advance(150.ms());
    s.hero(foe1).attack(mars).until_hit_on(mars);
    s.hero(foe1).hold();
    s.advance(100.ms());
    s.observe(mars).broken.assert_true();
    s.hero(foe1).hit(mars, 1000, DamageKind::Pure);
    s.advance(2.0.s());
    s.observe(mars).hp.assert_in(Interval::data(
        "Broken 1v3 Mars 2s regen drops back to unboosted rate (~2860)",
        2750..=2960,
    ));
}

#[test]
fn mars_dauntless_innate_level_is_1() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).level(1),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).ability(Ab::DAUNTLESS).level.assert_eq(1);
}

#[test]
fn mars_fractional_str_growth_l11_attack_damage() {
    // Mars STR = 23 + 3.7*(lvl-1): at L11 = 23 + 37 = 60.0 -> base avg dmg 30 + 60 = 90.
    // Live Dota 7.42a (`build 7029`): attack_damage = 90.
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).level(1),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // In-test control: L1 attack_damage = 53 matches in both engines.
    s.observe(mars).attack_damage.assert_eq(53);
    s.hero(mars).level(11);
    s.advance(100.ms());
    s.observe(mars).max_hp.assert_eq(1400);
    s.observe(mars).attack_damage.assert_in(Interval::data(
        "L11 STR 23 + 10 float32 steps of 3.7 = 60.00.. -> 30 + 60",
        90..=90,
    ));
}

// =============================================================================
// Section B: Spear of Mars (Q)
// =============================================================================

#[test]
fn spear_of_mars_ranks_impale_on_arena_wall_bkb_dispel_shard_double_trail_and_tp() {
    // R4 Spear: CD 11s, dmg 325 (+100 L15L = 425), stun 2.2s (+0.5s L20L = 2.7s),
    // skewers 1st enemy hero & impales on Arena wall while knocking 2nd hero laterally (no stun),
    // Strong dispel clears impale stun, BKB takes mitigated Magical dmg (95) without skewer/stun,
    // Shard double-skewers 2 heroes & leaves burning trail hitting BKB with dormant slow,
    // TP Scroll interrupt!
    let (mut s, [mars, foe1, foe2, lc, tp_foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(20)
            .skills(&[(Ab::MARS_SPEAR, 4), (Ab::ARENA_OF_BLOOD, 3)]),
        Seat::dire(HeroId::SVEN)
            .east(180)
            .item("item_black_king_bar")
            .item(ItemId::HEART), // 27% MR (0.73)
        Seat::dire(HeroId::PUDGE).east(330).item(ItemId::HEART), // 27% MR (0.73), well inside 390 wall-spear zone
        Seat::dire(HeroId::LEGION_COMMANDER)
            .offset(-100, -160)
            .level(7)
            .skills(&[(Ab::PRESS_THE_ATTACK, 4)]),
        Seat::dire(HeroId::AXE)
            .east(-300)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Arena centered at Mars -> Spear skewers foe1 into wall (stunned), pushes foe2 laterally (no stun)!
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(0))
        .until_cast();
    s.advance(300.ms());
    let m1 = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(700))
        .until_cast();
    s.observe(mars)
        .ability(Ab::MARS_SPEAR)
        .cooldown
        .assert_in(Interval::data("R4 Spear CD 11s", 10.6.s()..=11.s()));
    s.advance(550.ms());
    s.observe(foe1).stunned.assert_true();
    s.observe(foe1)
        .has_effect(Ef::MARS_SPEAR_STUN)
        .assert_true();
    s.observe(foe2).stunned.assert_false();
    s.observe_damage_since(m1, foe2)
        .by_ability(Ab::MARS_SPEAR)
        .assert_in(Interval::data(
            "R4 Spear dmg on foe2 (325*0.73=237)",
            232..=243,
        ));

    // Strong dispel (Press the Attack) removes Spear impale stun!
    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, foe1).until_cast();
    s.advance(150.ms());
    s.observe(foe1).stunned.assert_false();

    // 2. BKB hero takes mitigated Magical dmg (325*0.292=95) without being skewered!
    s.advance(5.5.s()); // wait out Arena
    s.hero(mars).refresh_hero(true, true);
    s.hero(foe2).at(arena_east(460)).refresh_hero(true, true);
    s.hero(foe1).at(arena_east(220)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe1).use_item("item_black_king_bar").until_cast();
    let mb = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(700))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(mb, foe1)
        .by_ability(Ab::MARS_SPEAR)
        .assert_in(Interval::data(
            "R4 Spear vs BKB Sven (325*0.292=95)",
            91..=99,
        ));
    s.observe(foe1).pos.assert_within(
        arena_east(220),
        Interval::data("BKB hero not skewered by Spear", fx(0)..=fx(20)),
    );

    // 3. Shard double skewer + burning trail vs BKB + L15L (+100 dmg -> 425*0.73=310) + L20L (+0.5s stun = 2.7s)!
    s.advance(8.6.s()); // wait out BKB
    s.hero(mars)
        .shard()
        .talent(TalentSlot::of::<2>()) // L15L +100 Spear dmg
        .talent(TalentSlot::of::<4>()) // L20L +0.5s stun
        .refresh_hero(true, true);
    s.hero(foe2).at(arena_east(330)).refresh_hero(true, true);
    s.hero(foe1).at(arena_east(180)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(0))
        .until_cast();
    s.advance(300.ms());
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(700))
        .until_cast();
    s.advance(600.ms());
    // Both foe1 AND foe2 impaled on Arena wall by Shard double skewer!
    s.observe(foe1)
        .has_effect(Ef::MARS_SPEAR_STUN)
        .assert_true();
    s.observe(foe2)
        .has_effect(Ef::MARS_SPEAR_STUN)
        .assert_true();
    // L20L stun lasts 2.7s -> still stunned at +2.4s!
    s.advance(1.9.s());
    s.observe(foe1)
        .has_effect(Ef::MARS_SPEAR_STUN)
        .assert_true();

    // 4. TP Scroll interrupt!
    s.advance(3.5.s());
    s.hero(mars).refresh_hero(true, true);
    s.hero(tp_foe).refresh_hero(true, true);
    s.hero(tp_foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN);
    s.advance(0.4.s());
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(-500))
        .until_cast();
    s.advance(3.2.s());
    s.observe(tp_foe).pos.assert_within(
        arena_east(-300),
        Interval::data("Spear interrupts TP Scroll", fx(0)..=fx(400)),
    );
}

/// Dota 7.42a's Spear of Mars displaces the second hero hit without stunning that hero.
#[test]
fn dotaoss_bug_spear_of_mars_secondary_knockback_does_not_stun() {
    let (mut s, [mars, _axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(9)
            .learn(Ab::MARS_SPEAR, 4)
            .passive(),
        Seat::dire(HeroId::AXE).east(220).passive(),
        Seat::dire(HeroId::SVEN).east(390).passive(),
    ])
    .build();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(500))
        .until_damage_on(sven);
    s.advance(66.ms());
    s.observe(sven).stunned.assert_false();
}

/// Dota phases the first hero carried by Spear of Mars during the flight.
#[test]
fn dotaoss_bug_spear_of_mars_phases_the_hero_it_carries() {
    let (mut s, [mars, axe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).learn(Ab::MARS_SPEAR, 1).passive(),
        Seat::dire(HeroId::AXE).east(210).passive(),
    ])
    .build();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(800))
        .until_damage_on(axe);
    s.advance(100.ms());
    let carried = s.observe(axe);
    carried.stunned.assert_true();
    carried.phased.assert_true();
}

#[test]
fn spear_of_mars_kaya_spell_amp_is_dynamic_not_snapshotted() {
    // Live Dota 7.42a (`build 7029`): backpacking Kaya (+6% spell amp) while Spear is in flight
    // drops impact damage to unamped (R4 325*0.73 = 237..238).
    let (mut s, [mars, foe, ctrl_foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(18)
            .skills(&[(Ab::MARS_SPEAR, 4)])
            .item(ItemId::KAYA),
        Seat::dire(HeroId::PUDGE).east(700).item(ItemId::HEART), // 27% MR (0.73), 500ms flight time
        Seat::dire(HeroId::SVEN).east(-350).item(ItemId::HEART), // Kaya positive control
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Positive control: Kaya (+6%) IS live -> Spear WITH Kaya kept deals 325*1.06*0.73 = 251!
    let m_ctrl = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(-500))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_ctrl, ctrl_foe)
        .by_ability(Ab::MARS_SPEAR)
        .assert_in(Interval::data(
            "Positive control: R4 Spear w/ Kaya (+6%) = 251",
            246..=256,
        ));

    // Cast Spear east toward foe (700u -> 500ms flight), backpack Kaya immediately after launch!
    s.hero(mars).refresh_hero(true, true);
    let m_swap = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(800))
        .until_cast();
    s.hero(mars).backpack(ItemId::KAYA, 0);
    s.advance(750.ms());
    s.observe_damage_since(m_swap, foe)
        .by_ability(Ab::MARS_SPEAR)
        .assert_in(Interval::data(
            "R4 Spear Kaya backpacked mid-flight hits unamped (237..238 vs 251 snap)",
            232..=243,
        ));
}

#[test]
fn spear_of_mars_snapshots_width_on_cast_not_retroactively_widened_by_gleipnir() {
    // Live Dota 7.42a (`build 7029`): Spear snapshots spear_width (125u) on cast. Equipping
    // Gleipnir (+60 AoE) mid-flight does NOT hit foe_wide at (950, 165) (0 dmg).
    // dotaoss (`systems/mars.rs:537`) calls widened_of() every flight tick -> hits foe_wide for 238!
    let (mut s, [mars, foe_wide]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(18)
            .skills(&[(Ab::MARS_SPEAR, 4)]),
        Seat::dire(HeroId::AXE)
            .offset(950, 165) // > 125+24=149 bare width, < 185+24=209 Gleipnir
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Launch bare Spear, equip Gleipnir mid-flight -> MUST miss foe_wide (0 dmg)!
    let m1 = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(1100))
        .until_cast();
    s.hero(mars).item("item_gungir");
    s.advance(1.0.s());
    s.observe_damage_since(m1, foe_wide)
        .by_ability(Ab::MARS_SPEAR)
        .assert_eq(0);

    // Positive control: a NEW Spear cast WITH Gleipnir already equipped DOES hit foe_wide (~238) in both engines!
    s.hero(mars).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(1100))
        .until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m2, foe_wide)
        .by_ability(Ab::MARS_SPEAR)
        .assert_in(Interval::data(
            "Positive control: Spear cast w/ Gleipnir hits foe_wide (~237)",
            228..=246,
        ));
}

// =============================================================================
// Section C: God's Rebuke (W)
// =============================================================================

#[test]
fn gods_rebuke_cone_crit_true_strike_knockback_slow_bkb_dispel_and_talents() {
    // R4 God's Rebuke: CD 8s (-1.5s L15R = 6.5s), 140-deg cone, 280% crit (+65% L25R = 345%),
    // True Strike vs 100% evasion Windrun, 150u knockback without stun, -40% slow (Basic-dispellable),
    // BKB takes Physical crit dmg without knockback!
    let (mut s, [mars, wr, behind_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(25)
            .skills(&[(Ab::GODS_REBUKE, 4)]),
        Seat::dire(HeroId::WINDRUNNER)
            .east(300)
            .level(7)
            .skills(&[(Ab::WINDRUN, 4)])
            .item(ItemId::MANTA)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(-200) // behind Mars (180 deg > 70 deg half-angle)
            .item(ItemId::HEART),
        // Ranged: a melee hero blocks 16 of the hit half the time.
        Seat::dire(HeroId::LION)
            .offset(300, 140)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m1 = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::GODS_REBUKE, arena_east(300))
        .until_cast();
    s.observe(mars)
        .ability(Ab::GODS_REBUKE)
        .cooldown
        .assert_in(Interval::data("R4 God's Rebuke CD 8s", 7.6.s()..=8.s()));
    s.advance(400.ms());

    s.observe_damage_since(m1, wr).assert_in(Interval::data(
        "R4 Rebuke vs 9.77-armor WR: (137..146 * 2.8 + 20) * 0.6305",
        254..=270,
    ));
    s.observe_damage_since(m1, behind_foe).assert_eq(0);
    s.observe_damage_since(m1, bkb_foe)
        .assert_in(Interval::data(
            "R4 Rebuke vs 3-armor BKB Lion: (137..146 * 2.8 + 20) * 0.8475",
            342..=363,
        ));
    s.observe(wr)
        .has_effect(Ef::MARS_GODS_REBUKE_SLOW)
        .assert_true();
    s.observe(wr).stunned.assert_false();
    s.observe(wr).pos.assert_within(
        arena_east(450),
        Interval::data("God's Rebuke 150u knockback", fx(0)..=fx(25)),
    );
    s.observe(bkb_foe).pos.assert_within(
        arena_offset(300, 140),
        Interval::data("BKB hero not knocked back by God's Rebuke", fx(0)..=fx(20)),
    );

    // Basic dispel (Manta) removes God's Rebuke slow!
    s.hero(wr).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(wr)
        .has_effect(Ef::MARS_GODS_REBUKE_SLOW)
        .assert_false();

    // L15R (-1.5s CD -> 6.5s) + L25R (+65% crit -> 345%):
    s.hero(mars)
        .talent(TalentSlot::of::<3>()) // L15R -1.5s CD
        .talent(TalentSlot::of::<7>()) // L25R +65% crit
        .refresh_hero(true, true);
    s.hero(wr).at(arena_east(300)).refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::GODS_REBUKE, arena_east(300))
        .until_cast();
    s.observe(mars)
        .ability(Ab::GODS_REBUKE)
        .cooldown
        .assert_in(Interval::data(
            "L15R God's Rebuke CD 6.5s",
            6.1.s()..=6.55.s(),
        ));
    s.advance(200.ms());
    s.observe_damage_since(m2, wr).assert_in(Interval::data(
        "L25R Rebuke vs WR: (137..146 * 3.45 + 20) * 0.6305",
        310..=330,
    ));
}

#[test]
fn gods_rebuke_hero_bonus_damage_is_added_after_the_crit() {
    // Mars L25 rolls 137..145 attack damage. The creep (2 armor, x0.8929) takes no hero bonus, so
    // both engines deal roll * 2.8 * 0.8929 = 342.5..362.5 to it.
    let (mut s, [mars, lion]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(25)
            .skills(&[(Ab::GODS_REBUKE, 4)]),
        Seat::dire(HeroId::LION)
            .offset(300, 120)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(mars, Team::Dire, arena_offset(300, -120));
    s.unit(creep).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::GODS_REBUKE, arena_east(300))
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m, creep).assert_in(Interval::data(
        "creep: 137..145 * 2.8 crit * 0.8929 (2 armor) = 342.5..362.5",
        342..=363,
    ));
    s.observe_damage_since(m, lion).assert_in(Interval::data(
        "Lion: (137..145 * 2.8 crit + 20 hero bonus) * 0.8475 (3 armor) = 342.0..361.0",
        342..=361,
    ));
}

// =============================================================================
// Section D: Bulwark (E)
// =============================================================================

#[test]
fn bulwark_directional_reduction_l10r_break_active_toggle_and_no_front_redirect() {
    // R4 Bulwark: front (140 deg) 70% (+10% L10R = 80%), side (240 deg) 35% (+5% L10R = 40%), rear 0%,
    // Break disables passive reduction (0%), active toggle: -18% MS (254.2), disarmed, phased,
    // does NOT redirect ranged attacks aimed at an ally in front of Mars!
    let (mut s, [mars, ally_front, foe_front, foe_side, foe_rear]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(10)
            .skills(&[(Ab::BULWARK, 4)])
            .item(ItemId::HEART),
        Seat::rad(HeroId::AXE).east(220).item(ItemId::HEART), // in front of Mars -> NOT redirected
        Seat::dire(HeroId::DROW_RANGER)
            .east(450)
            .item(ItemId::RAPIER)
            .item(ItemId::SILVER_EDGE),
        Seat::dire(HeroId::LION)
            .offset(-50, 150) // ~108 deg from east facing -> side arc (70..120 deg)
            .item(ItemId::RAPIER),
        Seat::dire(HeroId::SNIPER)
            .east(-350) // 180 deg behind Mars -> rear arc (>120 deg, 0%)
            .item(ItemId::RAPIER),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Point-target Bulwark facing east: active toggle disarms, phases, slows -18% (254.2)!
    s.hero(mars).cast_on(Ab::BULWARK, arena_east(350));
    s.advance(150.ms());
    s.observe(mars)
        .has_effect(Ef::MARS_BULWARK_ACTIVE)
        .assert_true();
    s.observe(mars).disarmed.assert_true();
    s.observe(mars).phased.assert_true();
    s.observe(mars).move_speed.assert_in(Interval::data(
        "Active Bulwark -18% MS (310*0.82=254.2)",
        Fixed::from_ratio(2535, 10)..=Fixed::from_ratio(2550, 10),
    ));

    // Ally in FRONT of Mars is NOT protected by Bulwark redirect!
    let m_ally = s.checkpoint();
    s.hero(foe_front)
        .attack(ally_front)
        .until_hit_on(ally_front);
    s.hero(foe_front).hold();
    s.observe_damage_since(m_ally, mars).assert_eq(0);
    s.observe_damage_since(m_ally, ally_front)
        .assert_in(Interval::data(
            "unreduced Rapier Drow attack on the ally: the attack roll",
            380..=420,
        ));

    // Front (70% red -> ~104), side (35% red -> ~189), rear (0% red -> ~312)!
    let mf = s.checkpoint();
    s.hero(foe_front).attack(mars).until_hit_on(mars);
    s.hero(foe_front).hold();
    s.observe_damage_since(mf, mars).assert_in(Interval::data(
        "R4 Bulwark front 70% reduction (~104)",
        90..=118,
    ));

    let ms = s.checkpoint();
    s.hero(foe_side).attack(mars).until_hit_on(mars);
    s.hero(foe_side).hold();
    s.observe_damage_since(ms, mars).assert_in(Interval::data(
        "R4 Bulwark side 35% reduction (~189)",
        175..=215,
    ));

    let mr = s.checkpoint();
    s.hero(foe_rear).attack(mars).until_hit_on(mars);
    s.hero(foe_rear).hold();
    s.observe_damage_since(mr, mars).assert_in(Interval::data(
        "R4 Bulwark rear 0% reduction (~312)",
        280..=340,
    ));

    // L10R (+10% front -> 80%): front hit drops from ~104 to ~69!
    s.hero(mars).talent(TalentSlot::of::<1>());
    s.advance(100.ms());
    let mf_t = s.checkpoint();
    s.hero(foe_front).attack(mars).until_hit_on(mars);
    s.hero(foe_front).hold();
    s.observe_damage_since(mf_t, mars).assert_in(Interval::data(
        "L10R Bulwark front 80% reduction (~69)",
        56..=80,
    ));

    // Silver Edge Break disables front reduction (~350 instead of ~69)!
    s.hero(mars).refresh_hero(true, true);
    s.hero(foe_front).use_item(ItemId::SILVER_EDGE);
    s.advance(150.ms());
    s.hero(foe_front).attack(mars).until_hit_on(mars);
    s.hero(foe_front).hold();
    s.advance(100.ms());
    s.observe(mars).broken.assert_true();
    let mf_brk = s.checkpoint();
    s.hero(foe_front).attack(mars).until_hit_on(mars);
    s.hero(foe_front).hold();
    s.observe_damage_since(mf_brk, mars)
        .assert_in(Interval::data(
            "Broken Bulwark front 0% reduction (~350)",
            310..=395,
        ));
}

// =============================================================================
// Section E: Arena of Blood (R)
// =============================================================================

#[test]
fn arena_of_blood_traps_exact_center_spears_wall_blocks_projectiles_blink_l20r_l25l_and_gleipnir() {
    // 1. Exact center takes wall-spear hits (L20R R3 = 330*0.73 = 241), while off-center takes 0!
    // 2. Gleipnir widens Arena radius (550 -> 610) to spear foe_edge at 575u!
    // 3. Wall blocks enemy ranged attack projectiles crossing perimeter (Sniper deals 0)!
    // 4. L25L grants +180 HP/s team regen to allies inside Arena!
    // 5. Blink Dagger escapes Arena, and Blinking back inside traps the enemy!
    let (mut s, [mars, ally, foe_c, foe_edge, sniper]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(25)
            .skills(&[(Ab::ARENA_OF_BLOOD, 3)])
            .item("item_gungir"),
        Seat::rad(HeroId::SVEN).east(100).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(300) // exact center of Arena -> takes wall spear every 1s
            .item(ItemId::BLINK_DAGGER)
            .item(ItemId::HEART), // 27% MR (0.73)
        Seat::dire(HeroId::LION)
            .east(875) // 575u from (300,0): outside bare 550, inside Gleipnir 610!
            .item(ItemId::HEART),
        Seat::dire(HeroId::SNIPER)
            .east(1150) // outside Gleipnir Arena (850u from center)
            .item(ItemId::RAPIER),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(mars)
        .talent(TalentSlot::of::<5>()) // L20R +70 wall spear dmg (330*0.73 = 241)
        .talent(TalentSlot::of::<6>()); // L25L +180 team HP regen
    s.advance(100.ms());

    // Damage ally so L25L +180 HP/s regen is clearly measurable!
    s.hero(foe_c).hit(ally, 800, DamageKind::Pure);
    s.advance(100.ms());
    let m_ar = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(300))
        .until_cast();
    s.hero(sniper).attack(mars);
    s.advance(0.85.s());
    s.hero(sniper).hold();

    // Sniper projectile blocked by Arena wall (0 dmg to Mars)!
    s.observe_damage_since(m_ar, mars).assert_eq(0);
    // Exact center takes L20R R3 wall spear (241); Gleipnir widens Arena to 610 -> hits foe_edge at 575u (241)!
    s.observe_damage_since(m_ar, foe_c)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_in(Interval::data(
            "L20R R3 exact-center wall spear (330*0.73=241)",
            232..=250,
        ));
    s.observe_damage_since(m_ar, foe_edge)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_in(Interval::data(
            "Gleipnir widens Arena to 610 -> hits 575u (241)",
            232..=250,
        ));
    // L25L +180 HP/s heals ally inside Arena from ~680 to ~830+ in 0.85s!
    s.observe(ally).hp.assert_in(Interval::data(
        "L25L +180 HP/s heals ally inside Arena",
        800..=1000,
    ));

    // Negative control: moving foe_c 50u off-center stops exact-center wall spears (and lets Blink 3s damage mute expire)!
    s.hero(foe_c).at(arena_east(350)).refresh_hero(true, true);
    let m_off = s.checkpoint();
    s.advance(3.2.s());
    s.observe_damage_since(m_off, foe_c)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_eq(0);

    // Blink Dagger escapes Arena (still active: 0.85 + 3.2 = 4.05s < 5.5s)!
    s.hero(foe_c)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(-500))
        .until_cast();
    s.advance(400.ms());
    s.observe(foe_c).pos.assert_within(
        arena_east(-500),
        Interval::data("Blink Dagger escapes Arena of Blood", fx(0)..=fx(120)),
    );
}

#[test]
fn arena_of_blood_scepter_cd_kill_buff_for_mars_and_ally_refresher_and_death() {
    // 1. Scepter R3 Arena: CD 75s (85 - 10), kill inside grants +45% attack damage to BOTH Mars
    //    (141 -> 204) AND allied hero inside (112 -> 157), plus 35% max HP restore.
    // 2. Refresher 2nd Arena coexists with 1st Arena (both continue spearing).
    // 3. Arena persists after Mars dies (continues spearing trapped enemies).
    let (mut s, [mars, ally, foe_c1, foe_c2]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(25)
            .skills(&[(Ab::ARENA_OF_BLOOD, 3)])
            .scepter(),
        Seat::rad(HeroId::SVEN).east(120).item(ItemId::HEART), // ally inside Arena #1
        Seat::dire(HeroId::PUDGE).east(300).item(ItemId::HEART), // exact center of Arena #1
        Seat::dire(HeroId::AXE).east(-300).item(ItemId::HEART), // exact center of Arena #2
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Cast Scepter Arena #1 at (300, 0) -> CD 75s!
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(300))
        .until_cast();
    s.observe(mars)
        .ability(Ab::ARENA_OF_BLOOD)
        .cooldown
        .assert_in(Interval::data("Scepter R3 Arena CD 75s", 74.6.s()..=75.s()));
    s.advance(300.ms());

    // Refresher Arena #2 at (-300, 0): BOTH Arena #1 and Arena #2 coexist & spear simultaneously!
    s.hero(mars).refresh_hero(true, true);
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(-300))
        .until_cast();
    let mref = s.checkpoint();
    s.advance(1.3.s());
    s.observe_damage_since(mref, foe_c1)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_in(Interval::data(
            "Refresher Arena #1 coexists (1..2 spears = 190..380)",
            184..=390,
        ));
    s.observe_damage_since(mref, foe_c2)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_in(Interval::data(
            "Refresher Arena #2 spears (1..2 spears = 190..380)",
            184..=390,
        ));

    // Kill foe_c1 inside Scepter Arena #1 -> BOTH Mars (141->204) AND ally (112->157) get +45% dmg buff!
    s.observe(mars).attack_damage.assert_eq(141);
    s.observe(ally).attack_damage.assert_eq(112);
    s.hero(mars).hit(foe_c1, 3000, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(foe_c1).alive.assert_false();
    s.observe(mars).attack_damage.assert_in(Interval::data(
        "Mars Scepter Arena kill buff +45% (141 -> 204)",
        202..=207,
    ));
    s.observe(ally).attack_damage.assert_in(Interval::data(
        "Ally Scepter Arena kill buff +45% (112 -> 157)",
        155..=160,
    ));

    // Kill Mars -> Arena #2 persists and keeps spearing foe_c2!
    s.hero(foe_c2).hit(mars, 5000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(mars).alive.assert_false();
    let md = s.checkpoint();
    s.advance(1.3.s());
    s.observe_damage_since(md, foe_c2)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_in(Interval::data(
            "Arena persists after Mars dies (~188..190)",
            180..=200,
        ));
}

#[test]
fn arena_of_blood_kaya_spell_amp_is_dynamic_not_snapshotted() {
    // Live Dota 7.42a (`build 7029`): backpacking Kaya (+6% spell amp) mid-Arena drops subsequent
    // R3 wall spear beats from 202 to unamped 190 (2 beats = 380).
    let (mut s, [mars, foe_c]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(20)
            .skills(&[(Ab::ARENA_OF_BLOOD, 3)])
            .item(ItemId::KAYA),
        Seat::dire(HeroId::PUDGE).east(300).item(ItemId::HEART), // 27% MR (0.73)
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Positive control: 1st wall spear WITH Kaya active deals 260*1.06*0.73 = 201..202 in both engines!
    let m0 = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(300))
        .until_cast();
    s.advance(450.ms());
    s.observe_damage_since(m0, foe_c)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_in(Interval::data(
            "Positive control: 1st Arena spear w/ Kaya (+6%) = 202",
            195..=208,
        ));

    // Backpack Kaya mid-Arena -> next 2 wall spear beats deal unamped 2*190 = 380.
    s.hero(mars).backpack(ItemId::KAYA, 0);
    let mk = s.checkpoint();
    s.advance(2.1.s());
    s.observe_damage_since(mk, foe_c)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_in(Interval::data(
            "Arena Kaya backpacked mid-Arena drops to unamped (2*190=380 vs 404 snap)",
            370..=388,
        ));
}

#[test]
fn bulwark_recast_keeps_the_shield_raised() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(10)
            .skills(&[(Ab::BULWARK, 4)]),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: the first cast raises the shield in both engines.
    s.hero(mars).cast_on(Ab::BULWARK, arena_east(350));
    s.advance(1.s());
    s.observe(mars)
        .has_effect(Ef::MARS_BULWARK_ACTIVE)
        .assert_true();

    s.hero(mars).cast_on(Ab::BULWARK, arena_east(350));
    s.advance(300.ms());
    s.observe(mars)
        .has_effect(Ef::MARS_BULWARK_ACTIVE)
        .assert_true();
}

#[test]
fn bulwark_order_mid_tp_scroll_waits_for_the_teleport() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(10)
            .skills(&[(Ab::BULWARK, 4)])
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();
    s.hero(mars).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(mars)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, RADIANT_FOUNTAIN);
    s.advance(500.ms());
    s.hero(mars)
        .try_cast_on(Ab::BULWARK, arena_east(350))
        .allow_rejected();
    s.advance(150.ms());
    s.observe(mars)
        .has_effect(Ef::MARS_BULWARK_ACTIVE)
        .assert_false();
    s.advance(3.s());
    s.observe(mars).pos.assert_outside(ARENA_WEST, fx(500));
}

#[test]
fn spear_of_mars_impales_on_a_planted_tree_but_not_in_the_open() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).level(9).learn(Ab::MARS_SPEAR, 4),
        Seat::dire(HeroId::AXE).east(200).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(900))
        .until_cast();
    s.advance(1.2.s());
    s.observe(foe)
        .has_effect(Ef::MARS_SPEAR_STUN)
        .assert_false();

    s.advance(2.s());
    s.plant_tree(mars, arena_east(600));
    s.hero(mars).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(200))
        .hold()
        .refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(900))
        .until_cast();
    s.advance(600.ms());
    s.observe(foe).has_effect(Ef::MARS_SPEAR_STUN).assert_true();
    // Pinned at the last spear step short of the tree: 86.67u from it in both engines.
    s.observe(foe).pos.assert_outside(arena_east(600), fx(80));
    s.observe(foe).pos.assert_within(
        arena_east(600),
        Interval::data("pinned short of the tree", fx(0)..=fx(90)),
    );
}

/// An unobstructed R4 Spear of Mars carries its skewered victim the full `1200u` KV range.
/// Live Dota 7.42a (build 7029) is WRONG here: it drops the victim one `33.3u` tick step short at
/// `1166.7u` from Mars.
///
/// Confirmed Valve quirk (`DEC-05` keep-clean, registered in `tools/valve_quirks.tsv`): `dotaoss`
/// enforces the clean `1200u` KV range, with `expect_dota_bug` metadata so live Dota 7029
/// classifies as `xfail`.
#[test]
fn spear_of_mars_carries_unobstructed_victim_full_kv_range() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).level(9).learn(Ab::MARS_SPEAR, 4),
        Seat::dire(HeroId::AXE).east(200).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(900))
        .until_cast();
    s.advance(600.ms());
    // Control: the victim is skewered and carried in both engines.
    s.observe(foe).pos.assert_outside(arena_east(200), fx(200));
    s.advance(600.ms());
    s.observe(foe)
        .has_effect(Ef::MARS_SPEAR_STUN)
        .assert_false();
    // Clean KV range is 1200u from Mars; live Dota 7029 bug drops the victim 1 step short (1166.7u).
    s.observe(foe)
        .pos
        .expect_dota_bug(
            "dota-742a-7029-spear-of-mars-drops-one-step-short",
            "live Dota 7029 drops an unobstructed R4 Spear victim 1 step short at 1166.7u instead of 1200u KV range",
        )
        .assert_outside(ARENA_WEST, fx(1199));
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data("carried full 1200u KV range from Mars", fx(0)..=fx(1201)),
    );
}

/// A foe standing inside the wall's reach is speared as the arena closes and thrown toward its
/// centre: live 7029 lays it 160 units further in (three runs, 200 ms after the hit).
#[test]
fn arena_of_blood_spear_throws_its_victim_160_units_back() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(6)
            .learn(Ab::ARENA_OF_BLOOD, 1)
            .passive(),
        Seat::dire(HeroId::LION).east(620).passive(),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(200))
        .until_cast();
    s.wait_for_damage_on(foe, foe, 2.s());
    s.advance(400.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_in(Interval::data(
            "one R1 spear, 80 at Lion's resistance",
            58..=59,
        ));
    s.observe(foe)
        .pos
        .assert_within(arena_east(460), Interval::data("620 - 160", fx(0)..=fx(1)));
}

/// The spears stand 160 units inside the 550 radius: 390 from the centre. Live 7029 counts the
/// victim's hull, so one standing at 380 (edge at 404) is speared and one at 350 (edge at 374) is not.
#[test]
fn arena_of_blood_spears_a_foe_whose_edge_is_in_reach() {
    let (mut s, [mars, inner, edge]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(6)
            .learn(Ab::ARENA_OF_BLOOD, 1)
            .passive(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(200, 350))
            .passive(),
        Seat::dire(HeroId::LION).east(580).passive(),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(200))
        .until_cast();
    s.advance(800.ms());
    s.observe_damage_since(mark, inner).total().assert_eq(0);
    s.observe_damage_since(mark, edge)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_in(Interval::data(
            "one R1 spear, 80 at Lion's resistance",
            58..=59,
        ));
}

/// Live 7029 leaves a victim where it stands until the spear's tip has passed it, then carries it
/// along; 33 ms after the hit it has not moved yet.
#[test]
fn spear_of_mars_does_not_pull_its_victim_toward_mars() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(6)
            .learn(Ab::MARS_SPEAR, 1)
            .passive(),
        Seat::dire(HeroId::LION).east(300).passive(),
    ])
    .build();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(600))
        .until_cast();
    s.wait_for_damage_on(foe, foe, 2.s());
    s.advance(33.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(foe)
        .pos
        .assert_within(arena_east(300), Interval::data("unmoved", fx(0)..=fx(1)));
}

/// The Arena's wall stands 550 units from its centre. Live 7029 pins a speared foe against it 373
/// units out, eight steps of the spear from the centre, and holds it there.
#[test]
fn spear_of_mars_pins_its_victim_373_units_from_the_arenas_centre() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(18)
            .skills(&[(Ab::MARS_SPEAR, 4), (Ab::ARENA_OF_BLOOD, 3)])
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(180)
            .items([ItemId::HEART; 3])
            .passive(),
    ])
    .build();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(0))
        .until_cast();
    s.advance(500.ms());
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(700))
        .until_cast();
    s.advance(700.ms());
    s.observe(foe).has_effect(Ef::MARS_SPEAR_STUN).assert_true();
    s.observe(foe).pos.assert_within(
        arena_east(373),
        Interval::data("8 steps of 1400/30 units", fx(0)..=fx(1)),
    );
}

/// The Shard's trail burns each 0.5 s, but not a foe the spear still carries: live 7029 first burns
/// it some 0.3 s after the spear has let it go, 1.2 s after the cast.
#[test]
fn spear_of_mars_shard_trail_spares_the_foe_it_carries() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(15)
            .learn(Ab::MARS_SPEAR, 4)
            .shard()
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(180)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(700))
        .until_cast();
    let burnt = |s: &TestServer| {
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::MARS_SPEAR)
            .total()
    };
    s.advance(500.ms());
    burnt(&s).assert_eq(238);
    s.advance(400.ms());
    burnt(&s).assert_eq(238);
}

// =============================================================================
// Section F: Deep Interaction & Edge-Case Parity Probes
// =============================================================================

/// God's Rebuke knockback (150u over 0.3s) on a target walking AGAINST the knockback must end on
/// its 0.3s duration so the victim resumes walking back toward Mars instead of getting dragged
/// indefinitely (`PushPhase::Ground` timer check).
#[test]
fn gods_rebuke_knockback_ends_at_duration_when_victim_walks_against_it() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(10)
            .learn(Ab::GODS_REBUKE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item(ItemId::HEART)
            .item("item_travel_boots_2")
            .passive(),
    ])
    .facing_each_other()
    .build();
    s.advance(100.ms());

    s.hero(mars)
        .cast_on(Ab::GODS_REBUKE, arena_east(300))
        .until_cast();
    // Victim immediately walks west (back toward Mars) at 435 MS (slowed -40% = 261 MS).
    s.hero(foe).move_to(arena_east(-600));
    s.advance(1.5.s());
    // After 0.3s knockback + 1.2s walking west at ~261 MS (~313u), victim must be well west of 300u!
    s.observe(foe).pos.assert_within(
        arena_east(100),
        Interval::data(
            "Victim walked west past start after 0.3s knockback ended",
            fx(0)..=fx(160),
        ),
    );
}

/// Spear of Mars secondary lateral knockback (75u over 0.25s) on a non-skewered second hero
/// walking away must end cleanly at 0.25s and NEVER trap the hero in a permanent forced-motion
/// state that cancels subsequent casts.
#[test]
fn spear_of_mars_secondary_knockback_ends_when_walking_and_allows_casting() {
    let (mut s, [mars, _first, second]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(10)
            .learn(Ab::MARS_SPEAR, 4)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::AXE)
            .east(200)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(360)
            .level(7)
            .learn(Ab::EARTH_SPIKE, 4)
            .item(ItemId::HEART)
            .passive(),
    ])
    .facing_each_other()
    .build();
    s.advance(100.ms());

    // Control: Lion's Earth Spike lands cleanly on Mars for 210 before Spear hits.
    let m_ctrl = s.checkpoint();
    s.hero(second).cast_on(Ab::EARTH_SPIKE, mars).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_ctrl, mars)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_eq(210);
    s.advance(2.5.s());
    s.hero(mars).refresh_hero(true, true);
    s.hero(second).refresh_hero(true, true);
    s.advance(100.ms());

    // Subject: Spear hits Axe (skewered) and Lion (secondary 0.25s lateral knockback). Lion walks
    // away for 0.6s, then casts Earth Spike -> lands for 210 on live 7029 (dotaoss deals 0).
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(800))
        .until_damage_on(second);
    s.hero(second).move_to(arena_offset(360, -600));
    s.advance(600.ms());
    let m_spike = s.checkpoint();
    s.hero(second)
        .try_cast_on(Ab::EARTH_SPIKE, mars)
        .allow_rejected();
    s.advance(1.2.s());
    s.observe_damage_since(m_spike, mars)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_eq(210);
}

/// God's Rebuke knockback does NOT cancel an enemy TP Scroll channel (non-stunning knockback).
#[test]
fn gods_rebuke_does_not_interrupt_enemy_tp_scroll() {
    let (mut s, [mars, tp_foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(10)
            .learn(Ab::GODS_REBUKE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(250)
            .item(ItemId::HEART)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .passive(),
    ])
    .facing_each_other()
    .build();
    s.hero(tp_foe).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(tp_foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN);
    s.advance(400.ms());
    let m = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::GODS_REBUKE, arena_east(250))
        .until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m, tp_foe)
        .total()
        .assert_in(Interval::data(
            "Control: God's Rebuke hit TPing Sven",
            100..=350,
        ));
    s.advance(3.0.s());
    s.observe(tp_foe).pos.assert_outside(ARENA_WEST, fx(2000));
}

/// Active Bulwark disarms Mars for normal attacks, yet Mars can STILL cast God's Rebuke while
/// Bulwark is raised, and God's Rebuke still strikes enemies in the cone.
#[test]
fn gods_rebuke_casts_and_hits_while_bulwark_is_active() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(10)
            .skills(&[(Ab::GODS_REBUKE, 4), (Ab::BULWARK, 4)])
            .passive(),
        Seat::dire(HeroId::LION)
            .east(300)
            .item(ItemId::HEART)
            .passive(),
    ])
    .facing_each_other()
    .build();
    s.advance(100.ms());

    s.hero(mars).cast_on(Ab::BULWARK, arena_east(300));
    s.advance(150.ms());
    s.observe(mars)
        .has_effect(Ef::MARS_BULWARK_ACTIVE)
        .assert_true();
    s.observe(mars).disarmed.assert_true();

    let m = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::GODS_REBUKE, arena_east(300))
        .until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "God's Rebuke deals full crit damage while Bulwark is active",
            210..=260,
        ));
    s.observe(mars)
        .has_effect(Ef::MARS_BULWARK_ACTIVE)
        .assert_true();
}

/// Spear of Mars Shard burning trail deals 6 beats of 20 raw magical damage (6 * 15 = 90 on 27%
/// MR Sven) over 2.6s while standing inside the trail on live Dota 7029 (`dotaoss` deals 5 beats = 75).
#[test]
fn spear_of_mars_shard_trail_burns_standing_victim_six_beats() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(15)
            .learn(Ab::MARS_SPEAR, 4)
            .shard()
            .passive(),
        Seat::dire(HeroId::SVEN)
            .offset(500, 350) // far from Spear path initially
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(900))
        .until_cast();
    s.advance(1.1.s()); // Spear finished, 10s Shard trail is on the ground along y=0.

    // Place Sven onto the burning trail at (500, 0) and measure burn over 2.6s.
    let m_trail = s.checkpoint();
    s.hero(foe).at(arena_east(500)).hold();
    s.advance(2.6.s());
    // Controls: debuff and -20% slow (325 * 0.80 = 260) match in both engines.
    s.observe(foe).has_effect(Ef::MARS_SPEAR_BURN).assert_true();
    s.observe(foe).move_speed.assert_eq(fx(260));
    s.observe_damage_since(m_trail, foe)
        .by_ability(Ab::MARS_SPEAR)
        .assert_eq(90);
}

/// Mars Manta illusions do NOT inherit Bulwark's 70% frontal physical attack damage reduction.
#[test]
fn bulwark_manta_illusion_does_not_reduce_frontal_damage() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(10)
            .learn(Ab::BULWARK, 4)
            .item(ItemId::MANTA)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::DROW_RANGER)
            .east(450)
            .item(ItemId::RAPIER)
            .passive(),
    ])
    .facing_each_other()
    .build();
    s.advance(100.ms());

    s.hero(mars).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill = s.illusion(mars, 0);
    let ill1 = s.illusion(mars, 1);
    s.unit(ill1).at(arena_offset(100, 300)).hold();
    s.hero(mars).at(arena_offset(-200, 300)).hold();
    s.unit(ill).at(arena_east(100)).hold();
    s.unit(ill).move_to(arena_east(250));
    s.advance(150.ms());
    s.unit(ill).stop();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(foe).attack(arena_east(100)).until_hit_on(ill);
    s.hero(foe).hold();
    // L10 Mars+Manta armor = 10.6 -> phys mult 0.611; Manta illusion takes 300% dmg -> ~733 (not ~220).
    s.observe_damage_since(m, ill)
        .by_attack()
        .assert_in(Interval::data(
            "Illusion frontal hit takes unreduced 300% damage (~733, no 70% Bulwark reduction)",
            715..=765,
        ));
}

/// Arena of Blood Scepter: duration is 6.5s (+1.0s over 5.5s base), and two enemy hero kills
/// inside stack +45% attack damage twice; also checks whether Arena wall blocks Force Staff.
#[test]
fn arena_of_blood_scepter_duration_65s_and_force_staff_blocked_by_wall() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(18)
            .learn(Ab::ARENA_OF_BLOOD, 3)
            .scepter()
            .passive(),
        Seat::dire(HeroId::LION)
            .east(300)
            .item(ItemId::FORCE_STAFF)
            .item(ItemId::HEART)
            .passive(),
    ])
    .facing_each_other()
    .build();
    s.advance(100.ms());

    // Cast Scepter Arena centered at east(200) -> foe at east(300) faces east, tries Force Staff out!
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(200))
        .until_cast();
    s.advance(300.ms());
    s.hero(foe).move_to(arena_east(900));
    s.advance(200.ms());
    s.hero(foe)
        .use_item_on(ItemId::FORCE_STAFF, foe)
        .until_cast();
    s.advance(600.ms());
    // Force Staff must NOT escape Arena of Blood (radius 550 from east(200) -> max east 750)!
    s.observe(foe).pos.assert_within(
        arena_east(200),
        Interval::data("Force Staff blocked inside Arena wall", fx(0)..=fx(560)),
    );

    // At t = 5.9s (> 5.5s base, < 6.5s Scepter duration): Arena STILL active & blocks a second Force Staff!
    s.advance(4.8.s());
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(ItemId::FORCE_STAFF, foe)
        .until_cast();
    s.advance(500.ms());
    s.observe(foe).pos.assert_within(
        arena_east(200),
        Interval::data("Scepter Arena still active at 6.4s", fx(0)..=fx(560)),
    );
}

/// Arena of Blood L25L (`+180 HP/s`) regen aura lingers 0.5s after an ally steps outside the Arena
/// on live Dota 7029 (`+87` HP over 0.4s outside, vs `+15` in `dotaoss` which drops after 2 ticks).
#[test]
fn arena_of_blood_l25l_regen_aura_lingers_half_second() {
    let (mut s, [mars, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(25)
            .learn(Ab::ARENA_OF_BLOOD, 3)
            .talent(TalentSlot::of::<6>())
            .passive(),
        Seat::rad(HeroId::SVEN)
            .east(200)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::LION).east(1800).passive(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(200))
        .until_cast();
    s.advance(400.ms());
    // Control 1: while inside L25L Arena, ally gains +180 HP/s (+72 + ~14 Heart regen = 86..87 over 0.4s).
    s.set_hp(ally, 500);
    let hp_in0 = s.observe(ally).hp;
    s.advance(400.ms());
    (s.observe(ally).hp - hp_in0).assert_in(Interval::data(
        "Control: L25L Arena +180 HP/s while standing inside (0.4s -> 85..89)",
        84..=90,
    ));

    // Subject: move ally outside Arena (east 1000 > 550 from 200) -> aura lingers 0.5s (+87 HP over 0.4s vs +15).
    s.set_hp(ally, 500);
    s.hero(ally).at(arena_east(1000)).hold();
    let hp_out0 = s.observe(ally).hp;
    s.advance(400.ms());
    (s.observe(ally).hp - hp_out0).assert_in(Interval::data(
        "L25L Arena regen aura lingers 0.5s outside Arena (0.4s -> 84..90)",
        84..=90,
    ));

    // Control 2: after 0.5s linger expires (+0.8s outside), 0.4s yields only passive regen (~14 HP).
    s.advance(400.ms());
    s.set_hp(ally, 500);
    let hp_done0 = s.observe(ally).hp;
    s.advance(400.ms());
    (s.observe(ally).hp - hp_done0).assert_in(Interval::data(
        "Control: after 0.5s linger expires, only passive regen (0.4s -> 12..16)",
        12..=16,
    ));
}

/// Active Bulwark redirects ranged attacks aimed at an ally standing behind Mars, persists through
/// Silence and Stun, and attacks from inside Scepter Arena of Blood still deal full damage.
#[test]
fn mars_bulwark_redirect_disables_and_scepter_arena_inside_attacks() {
    let (mut s, [mars, ally, sniper]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(18)
            .skills(&[(Ab::BULWARK, 4), (Ab::ARENA_OF_BLOOD, 3)])
            .scepter()
            .item(ItemId::HEART),
        Seat::rad(HeroId::LINA)
            .east(-120) // 120u behind Mars when Mars faces east
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SNIPER)
            .east(350)
            .level(1)
            .items(["item_broadsword"; 2]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Active Bulwark redirects ranged attack aimed at ally behind Mars!
    s.hero(mars).cast_on(Ab::BULWARK, arena_east(350));
    s.advance(200.ms());
    s.observe(mars)
        .has_effect(Ef::MARS_BULWARK_ACTIVE)
        .assert_true();
    let m_redir = s.checkpoint();
    // Sniper swings at ally behind Mars; redirect sends projectile to Mars!
    s.hero(sniper).attack(ally);
    s.advance(2.5.s());
    s.hero(sniper).stop();
    s.observe_damage_since(m_redir, mars)
        .by_attack()
        .assert_in(Interval::data("Redirected attacks hit Mars (>0)", 1..=200));

    // 2. Does Silence or Stun cancel active Bulwark toggle?
    s.hero(mars)
        .control(mars, dotaoss_proto::ControlKind::Silence, 1.s());
    s.advance(200.ms());
    s.observe(mars)
        .has_effect(Ef::MARS_BULWARK_ACTIVE)
        .assert_true();
    s.advance(900.ms());
    s.hero(mars).stun_self(1.s());
    s.advance(200.ms());
    s.observe(mars)
        .has_effect(Ef::MARS_BULWARK_ACTIVE)
        .assert_true();
    s.advance(900.ms());
    s.hero(mars).cast(Ab::BULWARK); // toggle off
    s.advance(100.ms());

    // 3. Scepter Arena of Blood: ally stands inside Arena (east(0)), Sniper stands outside (east(750))
    //    or inside (east(350)) — check whether Scepter Arena grants ally damage reduction or blocks projectiles!
    s.hero(sniper).at(arena_east(350)).hold();
    s.hero(ally).at(arena_east(100)).hold();
    let m_ctrl = s.checkpoint();
    s.hero(sniper).attack(ally).until_hit_on(ally);
    s.hero(sniper).stop();
    let ctrl_dmg = s.observe_damage_since(m_ctrl, ally).by_attack();
    ctrl_dmg.assert_in(Interval::data(
        "Control Sniper attack on Lina (50..75)",
        50..=75,
    ));
    s.advance(1.5.s());

    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(100))
        .until_cast();
    s.advance(500.ms());
    let m_scep = s.checkpoint();
    s.hero(sniper).attack(ally).until_hit_on(ally);
    s.hero(sniper).stop();
    // Compare Sniper attack inside Scepter Arena vs control!
    s.observe_damage_since(m_scep, ally)
        .by_attack()
        .assert_in(Interval::data(
            "Sniper attack on ally inside Scepter Arena",
            50..=75,
        ));
}

/// Live 7029: Gleipnir (+60 AoE) widens Bulwark `redirect_close_range` from 200u to 260u,
/// redirecting ranged attacks aimed at an ally 230u in front of Mars (`mars.rs:289` reads unwidened
/// `lv_int`).
#[test]
fn mars_bulwark_redirect_close_range_widens_with_aoe_bonus() {
    let (mut s, [mars, ally, sniper]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(10)
            .learn(Ab::BULWARK, 4)
            .item(ItemId::HEART)
            .item("item_gungir"),
        // 230u IN FRONT of east-facing Mars: outside bare 200u close_range, inside Gleipnir 260u.
        Seat::rad(HeroId::LINA).east(230).item(ItemId::HEART),
        Seat::dire(HeroId::SNIPER)
            .east(650)
            .level(15)
            .item("item_moon_shard")
            .item("item_moon_shard"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(mars).cast_on(Ab::BULWARK, arena_east(350));
    s.advance(200.ms());
    s.observe(mars)
        .has_effect(Ef::MARS_BULWARK_ACTIVE)
        .assert_true();

    let m = s.checkpoint();
    s.hero(sniper).attack(ally);
    s.advance(4.s());
    s.hero(sniper).stop();
    // With 70% redirect chance over >10 Sniper shots, Mars must absorb redirected hits.
    s.observe_damage_since(m, mars).by_attack().assert_gt(0);
}

/// Live Dota 7.42a (`build 7029`): Spear of Mars pins against an Arena of Blood wall only when
/// flying outward inside the Arena (inward throws carry across to the far wall, chord throws pin
/// only after turning outward), while a victim skewered from outside into the Arena pins on the
/// exterior wall (and a victim already inside is carried across to the far wall). Every position is
/// checked within 1 unit of the live 7029 measurement on verified level ground.
#[test]
fn spear_of_mars_arena_wall_pin_requires_outward_inside_and_pins_exterior_entry() {
    let run_throw = |arena_pos: Option<Vec2>, mars_pos: Vec2, vic_pos: Vec2, aim_pos: Vec2| {
        let spawn = arena_pos.unwrap_or(mars_pos);
        let (mut s, [mars, victim]) = TestServer::arena([
            Seat::rad(HeroId::MARS)
                .at(spawn)
                .level(18)
                .skills(&[(Ab::MARS_SPEAR, 4), (Ab::ARENA_OF_BLOOD, 1)]),
            Seat::dire(HeroId::SVEN)
                .offset(0, -1400)
                .item(ItemId::HEART)
                .item(ItemId::HEART),
        ])
        .passive()
        .build();
        if let Some(arena_pos) = arena_pos {
            s.hero(mars)
                .cast_on(Ab::ARENA_OF_BLOOD, arena_pos)
                .until_cast();
            s.advance(400.ms());
        }
        s.hero(mars).at(mars_pos).hold();
        s.hero(victim).at(vic_pos).hold();
        s.hero(mars).cast_on(Ab::MARS_SPEAR, aim_pos).until_cast();
        s.advance(1.2.s());
        (
            s.observe(victim).pos.value(),
            s.observe(victim).has_effect(Ef::MARS_SPEAR_STUN).value(),
        )
    };
    let assert_near_live =
        |label: &str, actual: Vec2, origin: Vec2, dx_tenths: i32, dy_tenths: i32| {
            let expected = Vec2 {
                x: origin.x + Fixed::from_ratio(dx_tenths, 10),
                y: origin.y + Fixed::from_ratio(dy_tenths, 10),
            };
            assert!(
                actual.within(expected, Fixed::ONE),
                "{label}: expected within 1u of rel ({}, {}), ended at rel ({}, {})",
                expected.x - origin.x,
                expected.y - origin.y,
                actual.x - origin.x,
                actual.y - origin.y,
            );
        };

    // Control for Throw 1: on level ground around Arena +700 (Mars +1180 -> Sven +1040 west),
    // no ledge or tree stops the throw when no Arena is cast.
    let (ctrl1, ctrl1_stun) = run_throw(None, arena_east(1180), arena_east(1040), arena_east(200));
    assert!(
        !ctrl1_stun,
        "level-ground inward throw control must not stun without an Arena, ended at dx={}",
        ctrl1.x - arena_east(700).x
    );
    assert!(
        ctrl1.x < arena_east(700 - 450).x,
        "level-ground control must carry well past the -407 wall point, ended at dx={}",
        ctrl1.x - arena_east(700).x
    );

    // 1. Arena at +700 (level ground), Mars at +480 throws inward at victim +340 west:
    // carried across, pinned on far wall at live rel (-406.7, 0.0) (not 1 step early at -360).
    let (end1, stun1) = run_throw(
        Some(arena_east(700)),
        arena_east(1180),
        arena_east(1040),
        arena_east(200),
    );
    assert!(stun1, "inward throw must pin on the far wall");
    assert_near_live(
        "throw 1 (inward from +480)",
        end1,
        arena_east(700),
        -4067,
        0,
    );

    // 2. Arena at 0, Mars at (300, -400) throws north at victim (300, -180):
    // carried north, pinned once outward at live rel (300.0, 253.3) (not 1 step early at 206).
    let (ctrl2, _) = run_throw(
        None,
        arena_offset(300, -400),
        arena_offset(300, -180),
        arena_offset(300, 600),
    );
    assert!(
        ctrl2.y > arena_offset(0, 320).y,
        "north chord control must pass well past the +253.3 wall point without an Arena, ended at dy={}",
        ctrl2.y - arena_east(0).y
    );
    let (end2, stun2) = run_throw(
        Some(arena_east(0)),
        arena_offset(300, -400),
        arena_offset(300, -180),
        arena_offset(300, 600),
    );
    assert!(stun2, "north chord throw must pin on the north wall");
    assert_near_live("throw 2 (north chord)", end2, arena_east(0), 3000, 2533);

    // 3. Arena at +700, Mars outside at -180 throws victim outside at +20 east:
    // pins on exterior wall at live rel (-553.3, 0.0) (world +146.7); without Arena flies past +700.
    let (ctrl3, ctrl3_stun) = run_throw(None, arena_east(-180), arena_east(20), arena_east(1400));
    assert!(
        !ctrl3_stun && ctrl3.x > arena_east(700).x,
        "outside throw control must pass unstunned past +700 without an Arena, ended at dx={}",
        ctrl3.x - arena_east(0).x
    );
    let (end3, stun3) = run_throw(
        Some(arena_east(700)),
        arena_east(-180),
        arena_east(20),
        arena_east(1400),
    );
    assert!(stun3, "outside throw into Arena exterior wall must pin");
    assert_near_live("throw 3 (outside both)", end3, arena_east(700), -5533, 0);

    // 4. Arena at +700, Mars outside at +50 throws victim already inside at +250 east:
    // carried across to far wall at live rel (+376.7, 0.0) (world +1076.7).
    let (end4, stun4) = run_throw(
        Some(arena_east(700)),
        arena_east(50),
        arena_east(250),
        arena_east(1400),
    );
    assert!(stun4, "throw into victim inside Arena must pin on far wall");
    assert_near_live(
        "throw 4 (victim already inside)",
        end4,
        arena_east(700),
        3767,
        0,
    );
}

#[test]
#[ignore = "pv3 RED: the spears of Arena of Blood spare a hero under Black King Bar"]
fn arena_of_blood_spears_strike_a_hero_under_black_king_bar() {
    let (mut s, [mars, immune, plain]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(25)
            .learn(Ab::ARENA_OF_BLOOD, 3),
        Seat::dire(HeroId::SVEN)
            .east(900)
            .level(20)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::PUDGE).offset(500, 400).level(20),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(immune).use_item("item_black_king_bar").until_cast();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(500))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage(plain)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_gt(0);
    s.observe_damage(immune)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_gt(0);
}

/// `mine` at the middle of the arena against a level 10 Lone Druid far off, whose Spirit Bear
/// stands `dx` to the east.
fn against_a_bear(mine: Seat, dx: i32) -> (TestServer, [SeatHandle; 2], UnitHandle) {
    let (mut s, [me, druid]) = TestServer::arena([
        mine,
        Seat::dire(HeroId::LONE_DRUID).offset(0, 1300).level(10),
    ])
    .passive()
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(dx)).hold();
    s.advance(100.ms());
    (s, [me, druid], bear)
}

#[test]
#[ignore = "pv3 RED: Spear of Mars flies its bare range, whatever cast range its caster holds"]
fn spear_of_mars_flies_farther_with_an_aether_lens() {
    // Live: rank 4 lets its victim go 1166.7 from Mars bare and 1400 with the lens (+200).
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(9)
            .learn(Ab::MARS_SPEAR, 4)
            .item("item_aether_lens"),
        Seat::dire(HeroId::AXE).east(200).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(900))
        .until_cast();
    s.advance(1500.ms());
    s.observe(foe).pos.assert_within(
        arena_east(1400),
        Interval::data(
            "spear_range 1200 + 200 of the lens, at most one 46.7 step short",
            fx(0)..=fx(47),
        ),
    );
}

#[test]
#[ignore = "pv3 RED: An enemy walks into the Arena of Blood from outside as if it had no wall"]
fn arena_of_blood_wall_stops_an_enemy_who_walks_at_it_from_outside() {
    // Live: he comes to rest 629 from the centre, unhurt. The wall is 100 wide about 550.
    let (mut s, [mars, walker]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(18)
            .learn(Ab::ARENA_OF_BLOOD, 3),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .build();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(1))
        .until_cast();
    s.advance(200.ms());
    let mark = s.checkpoint();
    s.hero(walker).move_to(arena_east(100));
    s.advance(3.s());
    s.observe(walker).pos.assert_outside(arena_east(1), fx(600));
    s.observe(walker).pos.assert_within(
        arena_east(1),
        Interval::data("he came up to the wall", fx(0)..=fx(660)),
    );
    s.observe_damage_since(mark, walker)
        .by_ability(Ab::ARENA_OF_BLOOD)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: A flying enemy leaves the Arena of Blood through its wall"]
fn arena_of_blood_holds_a_flying_enemy_who_was_inside() {
    let (mut s, [mars, stalker]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(18)
            .learn(Ab::ARENA_OF_BLOOD, 3),
        Seat::dire(HeroId::NIGHT_STALKER)
            .east(150)
            .level(18)
            .learn(Ab::DARK_ASCENSION, 3),
    ])
    .night()
    .passive()
    .build();
    s.hero(stalker).cast(Ab::DARK_ASCENSION).until_cast();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(1))
        .until_cast();
    s.advance(200.ms());
    s.hero(stalker).move_to(arena_east(1500));
    s.advance(3.s());
    s.observe(stalker).pos.assert_within(
        arena_east(1),
        Interval::data("the radius of the Arena", fx(0)..=fx(550)),
    );
}

#[test]
#[ignore = "pv3 RED: Bulwark leaves the missiles aimed at allied creeps alone"]
fn bulwark_draws_a_missile_aimed_at_an_allied_lane_creep() {
    // About ten shots at 70% each: none drawn has a chance below 0.001%.
    let (mut s, [mars, drow]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(18)
            .learn(Ab::BULWARK, 4)
            .item(ItemId::HEART)
            .facing(arena_east(500)),
        Seat::dire(HeroId::DROW_RANGER).east(500).level(1),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(mars, Team::Radiant, arena_east(-150));
    s.unit(creep).hold();
    s.hero(mars)
        .cast_on(Ab::BULWARK, arena_east(500))
        .until_cast();
    let mark = s.checkpoint();
    s.hero(drow).attack(creep);
    s.advance(15.s());
    s.observe_damage_since(mark, mars).by_attack().assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: Dauntless does not count a Spirit Bear among the enemy heroes"]
fn dauntless_counts_a_spirit_bear_as_an_enemy_hero() {
    let (mut s, [mars, druid], _bear) = against_a_bear(Seat::rad(HeroId::MARS).level(5), 300);
    s.hero(druid).at(arena_east(500)).hold();
    s.advance(700.ms());
    s.observe(mars).has_effect(Ef::MARS_DAUNTLESS).assert_true();
}

#[test]
#[ignore = "pv3 RED: A basic dispel takes the Arena of Blood damage buff off"]
fn arena_of_blood_scepter_buff_outlasts_a_basic_dispel() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(18)
            .learn(Ab::ARENA_OF_BLOOD, 3)
            .scepter(),
        Seat::dire(HeroId::LION).east(200),
    ])
    .passive()
    .build();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(1))
        .until_cast();
    s.advance(300.ms());
    s.hero(mars).hit(foe, 5000, DamageKind::Pure);
    s.advance(200.ms());
    // Control: the fall has fed him.
    s.observe(mars)
        .has_effect(Ef::MARS_ARENA_KILL_BUFF)
        .assert_true();
    s.dispel(mars, false, true);
    s.advance(100.ms());
    s.observe(mars)
        .has_effect(Ef::MARS_ARENA_KILL_BUFF)
        .assert_true();
}

fn golem_at(s: &mut TestServer, warlock: SeatHandle, east: i32) -> UnitHandle {
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(900))
        .until_cast();
    s.advance(1500.ms());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(arena_east(east)).hold();
    golem
}

fn warlock() -> Seat {
    Seat::dire(HeroId::WARLOCK)
        .east(1500)
        .level(20)
        .learn(Ab::CHAOTIC_OFFERING, 3)
}

/// Live: one stack for Axe and Lina, two with a golem beside them, none for two images.
#[test]
#[ignore = "pv3 RED: Dauntless counts a creep-hero (live a golem; dotaoss leaves it out)"]
fn dauntless_counts_a_golem_as_an_enemy_hero() {
    let (mut s, [mars, warlock]) = TestServer::arena([Seat::rad(HeroId::MARS).level(5), warlock()])
        .passive()
        .build();
    let _golem = golem_at(&mut s, warlock, 300);
    s.hero(warlock).at(arena_east(500)).hold();
    s.advance(700.ms());
    s.observe(mars).has_effect(Ef::MARS_DAUNTLESS).assert_true();
}
