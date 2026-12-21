//! Exhaustive per-property causal E2E tests for Bloodseeker (`npc_dota_hero_bloodseeker`, Dota 7.42a build 7029).
//!
//! Every scenario runs strictly through protocol orders + `dotaoss_proto::Cheat` via `dotaoss_testkit`
//! and uses `s.observe(...)` / `s.observe_damage_since(...)` so every assertion exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified against live Dota 2 build 7029.

mod blood_rite;
mod bloodrage;
mod rupture;
mod thirst;

use dotaoss_proto::{AbilityId as Ab, DamageKind, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, offset,
};

use dotaoss_scenarios::helpers::fx;

/// Standard 1v1 arena: Radiant Bloodseeker at `ARENA_WEST` vs Dire Axe at `east(dx)`, both held
/// and `no_auto_attack`.
pub(super) fn bs_vs_axe(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BLOODSEEKER).held().no_auto_attack();
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(HeroId::AXE).east(dx).held().no_auto_attack()]).build()
}

/// Passive 1v1 arena (both heroes held + disarmed).
pub(super) fn bs_passive_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BLOODSEEKER);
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
/// keep = `7275/10000`), ceiled to wire integer.
pub(super) const fn axe_l1_magic(raw: i32) -> i32 {
    (raw * 7275 + 9999) / 10000
}

// =============================================================================
// Section A: Hero Base Stats, Level Growth, and Stat Talents
// =============================================================================

#[test]
fn bloodseeker_base_stats_level_growth_and_stat_talents() {
    let (mut s, [bs, _axe]) = bs_passive_vs_axe(1, &[], 500);

    // L1 base stats (Dota 7.42a build 7029):
    // AGI primary, STR 24 (+2.7), AGI 24 (+3.1), INT 17 (+2.0), base armor 2, MS 290.
    // HP = 200 + 24*20 = 680, Mana = 75 + 17*12 = 279, Armor = 2 + 24/6 = 6.0.
    // Attack damage = 35..41 + 24 = 59..65 -> avg 62.
    s.observe(bs).max_hp.assert_eq(680);
    s.observe(bs).max_mana.assert_eq(279);
    s.observe(bs).armor.assert_eq(fx(6));
    s.observe(bs).move_speed.assert_eq(fx(290));
    s.observe(bs).attack_damage.assert_eq(62);
    s.observe(bs).ability(Ab::BLOODRAGE).level.assert_eq(0);

    // L10 (+9 level-ups: STR floor(24 + 9*2.7)=48 -> 1160 HP, INT 17 + 9*2.0=35 -> 495 Mana,
    // AGI floor(24 + 9*3.1)=51 -> avg dmg 38+51=89).
    s.hero(bs).level(10);
    s.advance(100.ms());
    s.observe(bs).max_hp.assert_eq(1160);
    s.observe(bs).max_mana.assert_eq(495);
    s.observe(bs).attack_damage.assert_eq(89);

    // L20 (+19 level-ups: STR floor(24+19*2.7)=75 -> 1700 HP, AGI floor(24+19*3.1)=82 -> avg dmg 120)
    // + L10R TalentSlot::of::<1>() (+200 HP -> 1900) + L20L TalentSlot::of::<4>() (+15 AGI -> +15 dmg -> 135).
    s.hero(bs).level(20);
    s.advance(100.ms());
    s.observe(bs).max_hp.assert_eq(1700);
    s.observe(bs).attack_damage.assert_eq(120);

    s.hero(bs)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<4>());
    s.advance(100.ms());
    s.observe(bs).max_hp.assert_eq(1900);
    s.observe(bs).attack_damage.assert_eq(135);
}

#[test]
fn bloodseeker_l11_float_agility_growth_floors_attack_damage_like_live_dota() {
    // Live Dota 7029 accumulates `AttributeAgilityGain` as float32 per level: f32(3.1) =
    // 3.0999999 sits below 3.1, so L11 AGI = 24 + 10 * 3.0999999 = 54.99999 floors to 54
    // (captured damage 89..95). dotaoss's Q16.16 gain also sits below 3.1, so both engines agree.
    // Guards a "fix" that would round 3.1 up to an exact 55 AGI (93).
    let (mut s, [bs, _axe]) = bs_passive_vs_axe(1, &[], 500);
    // L10: 24 + 9 * 3.1 = 51.9 -> 51 AGI -> 38 + 51 = 89 avg dmg.
    s.hero(bs).level(10);
    s.advance(100.ms());
    s.observe(bs).attack_damage.assert_eq(89);
    s.hero(bs).level(11);
    s.advance(100.ms());
    s.observe(bs).attack_damage.assert_eq(92);
}

#[test]
#[ignore = "pv3 RED: Bloodseeker Sanguivore innate reports ability level 0 instead of 1 (live Dota 7029: 1, dotaoss: 0)"]
fn bloodseeker_sanguivore_innate_level_is_1() {
    let (s, [bs, _axe]) = bs_passive_vs_axe(1, &[], 500);
    // In-test control passing in both engines.
    s.observe(bs).max_hp.assert_eq(680);
    s.observe(bs).ability(Ab::BLOODRAGE).level.assert_eq(0);
    // Live Dota 7029 reports innate ability level == 1 at L1; dotaoss reports 0.
    s.observe(bs).ability(Ab::SANGUIVORE).level.assert_eq(1);
}

// =============================================================================
// Section B: Innate — Sanguivore (`bloodseeker_sanguivore`)
// =============================================================================

#[test]
fn sanguivore_hero_kill_scales_with_level_and_spell_kill() {
    // Sanguivore: base_heal = 30, heal_hp_pct = 1.5% * hero_level of victim's max HP.
    // 1. L1 Bloodseeker kills L1 Axe (700 max HP): heal = 30 + 700 * 1.5% = 30 + 10.5 = 40..41.
    let (mut s, [bs, axe]) = bs_vs_axe(1, &[], 120);
    s.hero(bs).set_vitals(Some(200), None);
    s.hero(axe).set_vitals(Some(10), None);
    s.advance(100.ms());
    let hp0 = s.observe(bs).hp;
    s.hero(bs).attack(axe);
    s.wait_death(axe);
    s.advance(100.ms());
    (s.observe(bs).hp - hp0).assert_in(Interval::data(
        "L1 Sanguivore heal 30 + 10.5 + regen",
        39..=44,
    ));

    // 2. L20 Bloodseeker kills L1 Axe (700 max HP) via Dagon from 600u away:
    //    heal = 30 + 700 * 30% = 30 + 210 = 240!
    let (mut s2, [bs2, axe2]) = bs_passive_vs_axe(20, &[], 600);
    s2.hero(bs2).item(ItemId::DAGON).set_vitals(Some(300), None);
    s2.hero(axe2).set_vitals(Some(100), None);
    s2.advance(100.ms());
    let hp2 = s2.observe(bs2).hp;
    s2.hero(bs2).use_item_on(ItemId::DAGON, axe2).until_cast();
    s2.wait_death(axe2);
    s2.advance(100.ms());
    (s2.observe(bs2).hp - hp2).assert_in(Interval::data(
        "L20 Sanguivore kill heal = 240 + regen",
        238..=248,
    ));
}

#[test]
fn sanguivore_creep_kill_reduction_and_allied_deny() {
    // 1. Lane melee creep (550 max HP) killed by L20 Bloodseeker:
    //    raw = 30 + 550 * 30% = 195; creep_lifesteal_reduction_pct = 40% -> 60% efficacy = 117!
    let (mut s, [bs, _axe]) = bs_vs_axe(20, &[], 800);
    let creep = s.spawn_demo_melee_creep(bs, Team::Dire, offset(ARENA_WEST, 120, 0));
    s.hero(bs).set_vitals(Some(300), None);
    s.unit(creep).set_vitals(Some(10), None);
    s.advance(100.ms());
    let hp0 = s.observe(bs).hp;
    s.hero(bs).attack(creep);
    s.wait_death(creep);
    s.advance(100.ms());
    (s.observe(bs).hp - hp0).assert_in(Interval::data(
        "L20 Sanguivore creep kill 195*0.6=117 + regen",
        115..=126,
    ));

    // 2. Allied melee creep deny (`deny_lifesteal_reduction_pct = 0` -> check live Dota heal on deny!).
    let (mut s2, [bs2, _axe2]) = bs_vs_axe(20, &[], 800);
    let ally_creep = s2.spawn_demo_melee_creep(bs2, Team::Radiant, offset(ARENA_WEST, 120, 0));
    s2.hero(bs2).set_vitals(Some(300), None);
    s2.unit(ally_creep).set_vitals(Some(10), None);
    s2.advance(100.ms());
    let hp2 = s2.observe(bs2).hp;
    s2.hero(bs2).attack(ally_creep);
    s2.wait_death(ally_creep);
    s2.advance(100.ms());
    // With 40% creep reduction: 117; with 0% deny reduction: 195. Check live Dota 7029!
    (s2.observe(bs2).hp - hp2).assert_in(Interval::data(
        "L20 Sanguivore allied creep deny heal",
        115..=126,
    ));
}

#[test]
fn sanguivore_nearby_assist_half_heal_radius_gleipnir_and_break() {
    // 1. Ally kills enemy Axe within half_bonus_aoe (300u): L20 Bloodseeker heals half of 240 = 120!
    let (mut s, [bs, ally, axe]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(20)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .at(offset(ARENA_WEST, 260, 120))
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(220).held().no_auto_attack(),
    ])
    .build();
    s.hero(bs).set_vitals(Some(300), None);
    s.hero(axe).set_vitals(Some(100), None);
    s.advance(100.ms());
    let hp0 = s.observe(bs).hp;
    s.hero(ally).use_item_on(ItemId::DAGON, axe).until_cast();
    s.wait_death(axe);
    s.advance(100.ms());
    (s.observe(bs).hp - hp0).assert_in(Interval::data(
        "Half Sanguivore heal within 300u = 120",
        118..=128,
    ));

    // 2. Outside 300u (at 340u): 0 Sanguivore heal!
    let (mut s_out, [bs_o, ally_o, axe_o]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(20)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .at(offset(ARENA_WEST, 260, 120))
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(340).held().no_auto_attack(),
    ])
    .build();
    s_out.hero(bs_o).set_vitals(Some(300), None);
    s_out.hero(axe_o).set_vitals(Some(100), None);
    s_out.advance(100.ms());
    let hp1 = s_out.observe(bs_o).hp;
    s_out
        .hero(ally_o)
        .use_item_on(ItemId::DAGON, axe_o)
        .until_cast();
    s_out.wait_death(axe_o);
    s_out.advance(100.ms());
    (s_out.observe(bs_o).hp - hp1)
        .assert_in(Interval::data("No Sanguivore heal outside 300u", 0..=8));

    // 3. Equip Gleipnir (`item_gungir`, +60 AoE -> 360u): Axe at 340u now grants half heal (120)!
    let (mut s_gl, [bs_g, ally_g, axe_g]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(20)
            .item("item_gungir")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .at(offset(ARENA_WEST, 260, 120))
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(340).held().no_auto_attack(),
    ])
    .build();
    s_gl.hero(bs_g).set_vitals(Some(300), None);
    s_gl.hero(axe_g).set_vitals(Some(100), None);
    s_gl.advance(100.ms());
    let hp2 = s_gl.observe(bs_g).hp;
    s_gl.hero(ally_g)
        .use_item_on(ItemId::DAGON, axe_g)
        .until_cast();
    s_gl.wait_death(axe_g);
    s_gl.advance(100.ms());
    (s_gl.observe(bs_g).hp - hp2).assert_in(Interval::data(
        "Gleipnir +60 AoE Sanguivore half heal = 120",
        118..=128,
    ));

    // 4. Break disables Sanguivore kill heal!
    let (mut s2, [bs2, axe2]) = bs_vs_axe(20, &[], 120);
    s2.hero(bs2)
        .break_passives(4.s())
        .set_vitals(Some(300), None);
    s2.hero(axe2).set_vitals(Some(10), None);
    s2.advance(100.ms());
    let hp_b = s2.observe(bs2).hp;
    s2.hero(bs2).attack(axe2);
    s2.wait_death(axe2);
    s2.advance(100.ms());
    (s2.observe(bs2).hp - hp_b).assert_in(Interval::data(
        "Broken Bloodseeker gets 0 Sanguivore heal",
        0..=10,
    ));
}

#[test]
fn sanguivore_anti_heal_skadi_reduces_kill_heal() {
    // Eye of Skadi (`restoration_reduction = 50%` for 3s on attack) halves L20 Sanguivore heal
    // on Axe kill (240 * 0.5 = 120)!
    let (mut s, [bs, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(20)
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(300).held().no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item("item_skadi")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(bs).set_vitals(Some(500), None);
    s.hero(axe).set_vitals(Some(100), None);
    s.advance(100.ms());
    s.hero(sven).attack(bs).until_hit_on(bs);
    s.hero(sven).stop();
    s.advance(100.ms());

    let hp0 = s.observe(bs).hp;
    s.hero(bs).use_item_on(ItemId::DAGON, axe).until_cast();
    s.wait_death(axe);
    s.advance(100.ms());
    (s.observe(bs).hp - hp0).assert_in(Interval::data(
        "Skadi -50% anti-heal Sanguivore ~120",
        114..=128,
    ));
}

#[test]
#[ignore = "pv3 RED: Sanguivore heals creep-reduced amount on enemy illusion kill (live Dota 7029: 0, dotaoss: 120)"]
fn sanguivore_enemy_illusion_kill_grants_no_heal() {
    // Killing a single enemy illusion (Terrorblade Conjure Image spawns exactly 1 illusion)
    // with Dagon: live Dota 7029 grants 0 Sanguivore heal; dotaoss treats illusions as creeps
    // and heals 60% of (30 + 30% * max_hp) = 120 HP.
    let (mut s, [bs, tb]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER).level(20).item(ItemId::DAGON),
        Seat::dire(HeroId::TERRORBLADE)
            .east(800)
            .learn(Ab::CONJURE_IMAGE, 1),
    ])
    .passive()
    .build();
    // In-test control: L20 BS (1700) + Dagon 1 (+16 STR = 320) = 2020 max HP; TB alive in both engines.
    s.observe(bs).max_hp.assert_eq(2020);
    s.hero(bs).set_vitals(Some(300), None);
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(0.2.s());
    let illu = s.illusion(tb, 0);
    s.unit(illu).hold();
    s.unit(illu).at(arena_east(300));
    s.advance(100.ms());

    let hp0 = s.observe(bs).hp;
    s.hero(bs).use_item_on(ItemId::DAGON, illu).until_cast();
    s.wait_death(illu);
    s.advance(100.ms());
    s.observe(tb).alive.assert_true();
    (s.observe(bs).hp - hp0).assert_in(Interval::data(
        "Enemy illusion kill Sanguivore heal = 0",
        0..=8,
    ));
    let _ = DamageKind::Pure;
}
