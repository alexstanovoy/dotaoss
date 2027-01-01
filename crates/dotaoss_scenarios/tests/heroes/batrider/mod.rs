//! Exhaustive per-property causal E2E tests for Batrider (`npc_dota_hero_batrider`, Dota 7.42a build 7029).
//!
//! Every scenario runs strictly through protocol orders + `dotaoss_proto::Cheat` via `dotaoss_testkit`
//! and uses `s.observe(...)` / `s.observe_damage_since(...)` so every assertion exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified against live Dota 2 build 7029.

mod dotaoss_only;
mod firefly;
mod flamebreak;
mod lasso;
mod napalm;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, offset,
};

use dotaoss_scenarios::helpers::fx;

/// Standard 1v1 arena: Radiant Batrider at `ARENA_WEST` vs Dire Axe at `east(dx)`, both held
/// and `no_auto_attack` so only explicitly commanded attacks land.
pub(super) fn bat_vs_axe(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BATRIDER).held().no_auto_attack();
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(HeroId::AXE).east(dx).held().no_auto_attack()]).build()
}

/// Passive 1v1 arena (both heroes held + disarmed) for clean spell/damage measurements.
pub(super) fn bat_passive_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BATRIDER);
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(HeroId::AXE).east(dx)])
        .passive()
        .build()
}

/// Exact magical damage taken by L1 Axe (`25%` base MR + `18 INT * 0.125% = 27.25%` MR,
/// keep = `7275/10000`), ceiled to wire integer per single damage instance.
pub(super) const fn axe_l1_magic(raw: i32) -> i32 {
    (raw * 7275 + 9999) / 10000
}

/// Exact magical damage taken by L1 Axe carrying Cloak (`+20%` MR multiplicative:
/// `1 - 0.7275 * 0.80 = 41.80%`, keep = `5820/10000`).
pub(super) const fn axe_l1_cloak_magic(raw: i32) -> i32 {
    (raw * 5820 + 9999) / 10000
}

/// Exact magical damage taken by L1 Axe with BKB active (`+60%` MR multiplicative:
/// `1 - 0.7275 * 0.40 = 70.90%`, keep = `2910/10000`).
pub(super) const fn axe_l1_bkb_magic(raw: i32) -> i32 {
    (raw * 2910 + 9999) / 10000
}

/// Exact magical damage taken by L1 Pudge (`25%` base MR + `16 INT * 0.125% = 27.00%` MR,
/// keep = `7300/10000`).
pub(super) const fn pudge_l1_magic(raw: i32) -> i32 {
    (raw * 7300 + 9999) / 10000
}

/// Lands one exact auto-attack from `attacker` onto `victim` and stops immediately.
pub(super) fn land_one_hit(s: &mut TestServer, attacker: SeatHandle, victim: SeatHandle) {
    s.hero(attacker).attack(victim).until_hit_on(victim);
    s.hero(attacker).stop();
}

// =============================================================================
// Section A: Hero Base Stats & Level Growth
// =============================================================================

#[test]
fn batrider_base_stats_level_1_and_level_10_growth() {
    let (mut s, [bat, _axe]) = bat_passive_vs_axe(1, &[], 500);

    // L1 base stats (Dota 7.42a build 7029):
    // Universal (+0.45 dmg per total attribute), STR 23 (+2.9), AGI 13 (+2.0), INT 23 (+3.2).
    // HP = 200 + 23*20 = 660, Mana = 75 + 23*12 = 351, Armor = 1 + 13/6 = 19/6, MS = 310.
    // Attack damage = 12..16 + (23+13+23)*0.45 = 12..16 + 26.55 -> avg 40.
    s.observe(bat).max_hp.assert_eq(660);
    s.observe(bat).max_mana.assert_eq(351);
    s.observe(bat)
        .armor
        .assert_ratio(19, 6, "L1 Batrider armor 1 + 13/6");
    s.observe(bat).move_speed.assert_eq(fx(310));
    s.observe(bat).attack_damage.assert_eq(40);
    s.observe(bat)
        .ability(Ab::SMOLDERING_RESIN)
        .level
        .assert_eq(1);
    s.observe(bat).ability(Ab::STICKY_NAPALM).level.assert_eq(0);

    // L10 (+9 level-ups):
    // STR = floor(23 + 9*2.9) = 49 -> HP = 200 + 49*20 = 1180
    // AGI = 13 + 9*2.0 = 31 -> Armor = 1 + 31/6 = 37/6
    // INT = floor(23 + 9*3.2) = 51 -> Mana = 75 + 51*12 = 687
    s.hero(bat).level(10);
    s.advance(100.ms());
    s.observe(bat).max_hp.assert_eq(1180);
    s.observe(bat).max_mana.assert_eq(687);
    s.observe(bat)
        .armor
        .assert_ratio(37, 6, "L10 Batrider armor 1 + 31/6");
    s.observe(bat).move_speed.assert_eq(fx(310));
    // L10 attack damage (live Dota 72, dotaoss 73) is pinned by the RED below.
}

#[test]
fn batrider_universal_attack_damage_matches_live_dota_per_level() {
    // Live Dota 7029 captured GetBaseDamageMin/Max (base 12..16 + universal bonus):
    // L1 38..42, L5 52..56, L10 70..74, L11 75..79. Batrider's whole L1..L30 curve fits
    // `floor(0.45 * (STR + AGI + floor(INT)))` with float32 per-level gains.
    // NOTE: the oracle reads `attack_damage` with +-1 whole-point slack, so only the logged
    // `act` (not the verdict) separates 54 from 55 on Dota.
    let (mut s, [bat, _axe]) = bat_passive_vs_axe(1, &[], 500);
    // Control: L1 (59 attributes, all integral) is 12..16 + floor(26.55) = 38..42 in both engines.
    s.observe(bat).attack_damage.assert_eq(40);
    s.hero(bat).level(5);
    s.advance(100.ms());
    s.observe(bat).attack_damage.assert_eq(54);
    s.hero(bat).level(10);
    s.advance(100.ms());
    s.observe(bat).attack_damage.assert_eq(72);
    s.hero(bat).level(11);
    s.advance(100.ms());
    s.observe(bat).attack_damage.assert_eq(77);
}

// =============================================================================
// Section B: Innate — Smoldering Resin (`batrider_smoldering_resin`)
// =============================================================================

#[test]
fn smoldering_resin_timeline_damage_and_l10l_extra_tick() {
    // Base Smoldering Resin: 2 ticks at 1.0s interval, each 20% of attack damage as Physical DoT.
    // L1 Batrider + Sacred Relic (98..102 raw) vs L1 Axe (3.0 armor -> mult 100/118 = 0.84746).
    let (mut s, [bat, axe]) = bat_vs_axe(1, &[], 250);
    s.hero(bat).item("item_relic");
    s.hero(axe).item(ItemId::HEART);
    s.advance(100.ms());

    let m_hit = s.checkpoint();
    land_one_hit(&mut s, bat, axe);
    s.observe(axe)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_true();

    // Before first 1.0s tick: 0 Smoldering Resin damage.
    s.advance(0.5.s());
    s.observe_damage_since(m_hit, axe)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_eq(0);

    // After tick 1 (1.2s total): 1 tick landed.
    s.advance(0.7.s());
    s.observe_damage_since(m_hit, axe)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_in(Interval::data(
            "1 tick of 20% attack damage on 3-armor Axe",
            14..=18,
        ));
    s.observe(axe)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_true();

    // After tick 2 (2.2s total): 2 ticks landed, no 3rd tick afterwards.
    s.advance(1.0.s());
    s.observe_damage_since(m_hit, axe)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_in(Interval::data("2 ticks of Smoldering Resin", 28..=36));

    let m_after = s.checkpoint();
    s.advance(1.3.s());
    s.observe(axe)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_false();
    s.observe_damage_since(m_after, axe)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_eq(0);

    // L10L TalentSlot::of::<0>() (`special_bonus_unique_batrider_smoldering_resin_ticks`, +1 tick -> 3 ticks).
    let (mut s2, [bat2, axe2]) = bat_vs_axe(10, &[], 250);
    s2.hero(bat2)
        .talent(TalentSlot::of::<0>())
        .item("item_relic");
    s2.hero(axe2).item(ItemId::HEART);
    s2.advance(100.ms());

    let m2 = s2.checkpoint();
    land_one_hit(&mut s2, bat2, axe2);
    s2.advance(2.3.s());
    s2.observe(axe2)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_true();
    let m2_tick3 = s2.checkpoint();
    s2.advance(1.0.s());
    s2.observe_damage_since(m2_tick3, axe2)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_in(Interval::data(
            "L10L 3rd tick on L10 Batrider + Relic vs 3-armor Axe",
            18..=24,
        ));
    s2.observe_damage_since(m2, axe2)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_in(Interval::data("3 total ticks of Smoldering Resin", 54..=72));
    // Verify no 4th tick after tick 3 (wait 1.5s past 3.3s = 4.8s).
    let m2_end = s2.checkpoint();
    s2.advance(1.5.s());
    s2.observe_damage_since(m2_end, axe2)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_eq(0);
    s2.observe(axe2)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_false();
}

#[test]
fn smoldering_resin_high_armor_and_ethereal_physical_check() {
    // High-armor test: L1 Batrider + 2x Relic (158..162 raw) vs 33-armor Axe (phys mult 100/298 = 0.3356).
    let (mut s, [bat, axe]) = bat_vs_axe(1, &[], 250);
    s.hero(bat).item("item_relic").item("item_relic");
    s.hero(axe)
        .item(ItemId::HEART)
        .item("item_platemail")
        .item("item_platemail")
        .item("item_platemail");
    s.advance(100.ms());

    let m = s.checkpoint();
    land_one_hit(&mut s, bat, axe);
    s.advance(2.4.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_in(Interval::data(
            "Smoldering Resin 2 ticks on 33-armor Axe",
            20..=24,
        ));

    // Ethereal blocks Physical Smoldering Resin ticks.
    let (mut s2, [bat2, axe2]) = bat_vs_axe(1, &[], 250);
    s2.hero(bat2).item("item_relic");
    s2.hero(axe2).item(ItemId::HEART).item("item_ghost");
    s2.advance(100.ms());

    land_one_hit(&mut s2, bat2, axe2);
    s2.observe(axe2)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_true();
    let m_eth = s2.checkpoint();
    s2.hero(axe2).use_item("item_ghost").until_cast();
    s2.observe(axe2).ethereal.assert_true();
    s2.advance(2.5.s());
    s2.observe_damage_since(m_eth, axe2)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_eq(0);
}

#[test]
fn smoldering_resin_break_bkb_death_creep_and_napalm_trigger() {
    // 1. Break disables Smoldering Resin application on attack.
    let (mut s, [bat, axe]) = bat_vs_axe(1, &[], 250);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bat).break_passives(3.s());
    s.advance(100.ms());
    s.observe(bat).broken.assert_true();
    land_one_hit(&mut s, bat, axe);
    s.observe(axe)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_false();

    // 2. Smoldering Resin keeps ticking after Batrider dies.
    let (mut s2, [bat2, axe2]) = bat_vs_axe(1, &[], 250);
    s2.hero(bat2).item("item_relic");
    s2.hero(axe2).item(ItemId::HEART);
    s2.advance(100.ms());
    land_one_hit(&mut s2, bat2, axe2);
    let m_dead = s2.checkpoint();
    s2.hero(bat2).suicide();
    s2.wait_death(bat2);
    s2.advance(2.4.s());
    s2.observe_damage_since(m_dead, axe2)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_in(Interval::data("Resin ticks after Batrider death", 28..=36));

    // 3. Smoldering Resin pierces BKB (Physical debuff and ticks deal full Physical damage).
    let (mut s3, [bat3, axe3]) = bat_vs_axe(1, &[], 250);
    s3.hero(bat3).item("item_relic");
    s3.hero(axe3)
        .item(ItemId::HEART)
        .item("item_black_king_bar");
    s3.advance(100.ms());
    s3.hero(axe3).use_item("item_black_king_bar").until_cast();
    let m_bkb = s3.checkpoint();
    land_one_hit(&mut s3, bat3, axe3);
    s3.advance(2.4.s());
    s3.observe_damage_since(m_bkb, axe3)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_in(Interval::data("Resin ticks through BKB", 28..=36));

    // 4. Applies to lane creeps.
    let (mut s4, [bat4, _axe4]) = bat_vs_axe(1, &[], 600);
    let creep = s4.spawn_demo_melee_creep(bat4, Team::Dire, offset(ARENA_WEST, 200, 0));
    s4.advance(100.ms());
    s4.hero(bat4).attack(creep).until_hit_on(creep);
    s4.hero(bat4).stop();
    s4.observe(creep)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_true();

    // 5. Smoldering Resin burn ticks trigger Sticky Napalm bonus damage!
    let (mut s5, [bat5, axe5]) = bat_vs_axe(7, &[(Ab::STICKY_NAPALM, 4)], 250);
    s5.hero(bat5).item("item_relic");
    s5.hero(axe5).item(ItemId::HEART);
    s5.hero(bat5)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s5.advance(100.ms());
    land_one_hit(&mut s5, bat5, axe5);
    let m_resin = s5.checkpoint();
    s5.advance(2.4.s());
    s5.observe_damage_since(m_resin, axe5)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(2 * axe_l1_magic(24));
}

#[test]
fn smoldering_resin_stacks_independently_across_multiple_attacks() {
    // Live Dota 7029: 2 hits stack Smoldering Resin independently -> 4 ticks (66).
    let (mut s, [bat, axe]) = bat_vs_axe(1, &[], 250);
    s.hero(bat).item("item_relic").item("item_moon_shard");
    s.hero(axe).item(ItemId::HEART);
    s.advance(100.ms());

    // Control: 1st hit applies Smoldering Resin cleanly in both engines.
    let m = s.checkpoint();
    land_one_hit(&mut s, bat, axe);
    s.observe(axe)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_true();

    // 2nd hit right away adds a 2nd independent instance -> 4 total ticks. Each tick is 20% of a
    // hit of (38..42 base + 55 Relic) * 100/118 on 3-armor Axe = 15.76..16.44 -> 63.0..65.8 (+0.5 rounding).
    land_one_hit(&mut s, bat, axe);
    s.advance(2.5.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_in(Interval::data(
            "2 hits Smoldering Resin total: 4 ticks of 20% of (93..97) * 100/118",
            63..=66,
        ));
}

#[test]
fn smoldering_resin_is_undispellable_by_basic_dispel() {
    // Live Dota 7029: Smoldering Resin has no SpellDispellableType -> survives basic dispel (40..42 dmg).
    let (mut s, [bat, axe]) = bat_vs_axe(7, &[(Ab::STICKY_NAPALM, 4)], 250);
    s.hero(bat).item("item_relic");
    s.hero(axe).item(ItemId::HEART);
    s.advance(100.ms());

    // Control: Sticky Napalm IS removed by basic dispel in both engines.
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    land_one_hit(&mut s, bat, axe);
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_true();
    s.observe(axe)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_true();

    let m_disp = s.checkpoint();
    s.hero(axe).dispel(false, false);
    s.advance(0.1.s());
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_false();
    // Smoldering Resin survives basic dispel and deals both ticks!
    s.observe(axe)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_true();
    s.advance(2.3.s());
    s.observe_damage_since(m_disp, axe)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_in(Interval::data(
            "Undispelled Smoldering Resin: 2 ticks of 20% of L7 hit (60..64 base + 55 Relic) * 100/118 (+1 rounding)",
            39..=42,
        ));
}

#[test]
fn smoldering_resin_applied_by_batrider_illusions() {
    // Live Dota 7029: one Manta illusion hit applies the Smoldering Resin debuff (its 2 ticks deal
    // 10..12, varying with the hit's base-damage roll).
    // Held illusions still auto-attack anything inside their range on Dota, so the second illusion
    // and the hero are parked out of range, Axe steps into range of the first illusion only for its
    // single hit, then leaves (illusion held).
    let (mut s, [bat, axe]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .held()
            .no_auto_attack()
            .item("item_manta")
            .item("item_relic"),
        Seat::dire(HeroId::AXE)
            .east(1600)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(bat).use_item("item_manta").until_cast();
    s.advance(0.2.s());
    let illu0 = s.illusion(bat, 0);
    let illu1 = s.illusion(bat, 1);
    s.unit(illu0).hold();
    s.unit(illu1).hold();
    s.unit(illu1).at(arena_east(1100));
    s.hero(bat).at(arena_east(700));
    s.unit(illu0).at(ARENA_WEST);
    s.advance(100.ms());
    // Control: nothing has applied Resin to Axe before the illusion's hit.
    s.observe(axe)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_false();

    s.hero(axe).at(arena_east(300));
    s.unit(illu0).attack(axe).until_hit_on(axe);
    s.hero(axe).at(arena_east(1600));
    s.unit(illu0).hold();
    s.observe(axe)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_true();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: of 48 an attack of Batrider did to a tower, Smoldering Resin did 10 a second later and 10
/// more after another. The patch that took wards and couriers out of it left buildings in.
#[test]
#[ignore = "pv3 RED: Smoldering Resin does not work on buildings"]
fn smoldering_resin_burns_a_tower() {
    let (mut s, [batrider, _]) = arena([
        Seat::rad(HeroId::BATRIDER).level(20),
        Seat::dire(HeroId::AXE).offset(0, 2500),
    ]);
    let tower = s.tower(batrider, Team::Dire, 1, 1);
    let at = s.unit_view(tower).pos;
    s.hero(batrider).at(dotaoss_testkit::offset(at, -300, -300));
    s.hero(batrider).invulnerable(true);
    let mark = s.checkpoint();
    s.hero(batrider).attack(tower).until_hit();
    s.hero(batrider).stop();
    s.advance(1.5.s());
    s.observe_damage_since(mark, tower)
        .by_ability(Ab::SMOLDERING_RESIN)
        .assert_gt(0);
}

/// Live: an illusion's attack did 19 to Sven and its resin 4 a second, against 68 and 16 of
/// Batrider himself: a fifth of the blow as it was dealt, for both.
#[test]
#[ignore = "pv3 RED: the resin of an illusion burns as that of Batrider himself"]
fn smoldering_resin_of_an_illusion_is_a_fifth_of_its_own_blow() {
    let (mut s, [batrider, sven]) = arena([
        Seat::rad(HeroId::BATRIDER).level(20).item("item_manta"),
        Seat::dire(HeroId::SVEN).east(300).level(25),
    ]);
    let illusion = s.spawn_manta_illusions(batrider)[0];
    let mark = s.checkpoint();
    s.unit(illusion).attack(sven);
    s.wait_until(3.s(), "the illusion hits Sven", |s| {
        s.view(sven).has_effect(Ef::SMOLDERING_RESIN)
    });
    s.unit(illusion).stop();
    s.advance(3.s());
    let resin = s
        .observe_damage_since(mark, sven)
        .by_ability(Ab::SMOLDERING_RESIN);
    resin.assert_gt(0);
    resin.assert_lt(13);
}
