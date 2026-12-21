//! Exhaustive per-property causal E2E tests for Enigma (`npc_dota_hero_enigma`, Dota 7.42a build 7029).
//!
//! Every oracle-eligible scenario runs strictly through protocol orders + `dotaoss_proto::Cheat`
//! via `dotaoss_testkit` and uses `s.observe(...)` / `s.observe_damage_since(...)` so every
//! assertion exports cleanly to VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified
//! against live Dota 2 build 7029.

mod demonic_conversion;
mod legacy_non_vscript;
mod malefice;
mod midnight_pulse_and_black_hole;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, TalentSlot, Vec2};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Enigma at `ARENA_WEST` vs Dire Pudge at `east(dx)`.
pub(super) fn enigma_passive_vs_pudge(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut e = Seat::rad(HeroId::ENIGMA);
    if lvl > 1 {
        e = e.level(lvl);
    }
    if !skills.is_empty() {
        e = e.skills(skills);
    }
    TestServer::arena([e, Seat::dire(HeroId::PUDGE).east(dx)])
        .passive()
        .build()
}

// =============================================================================
// Section A: Base Stats, Level 1–30 Growth, L15R HP Talent & Event Horizon Innate
// =============================================================================

#[test]
fn enigma_base_stats_level_1_to_30_growth_and_l15r_hp_talent() {
    // Dota 7.42a build 7029: Universal (+0.45 dmg/attr), STR 21 (+2.5), AGI 14 (+1.0),
    // INT 20 (+3.5), base armor 1, MS 280, base damage 19..25 (avg 22).
    // Live accumulates STR+AGI+INT unfloored (55 + 7*d) * 0.45 -> matches all 30 levels!
    let (mut s, [enigma, _pudge]) = enigma_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(enigma).level(lvl);
            s.advance(100.ms());
        }
        let d = i32::from(lvl - 1);
        let str_w = 21 + (5 * d) / 2;
        let agi_w = 14 + d;
        let int_w = 20 + (7 * d) / 2;
        s.observe(enigma).max_hp.assert_eq(200 + str_w * 20);
        s.observe(enigma).max_mana.assert_eq(75 + int_w * 12);
        s.observe(enigma)
            .armor
            .assert_ratio(6 + agi_w, 6, "Enigma 1 + AGI/6 armor");
        // Unfloored total attributes = 55 + 7 * (lvl - 1) (exact integer at every level!).
        let bonus = ((55 + 7 * d) * 45) / 100;
        s.observe(enigma).attack_damage.assert_eq(22 + bonus);
        if lvl == 1 || lvl == 30 {
            s.observe(enigma).move_speed.assert_eq(fx(280));
        }
    }

    // L15R TalentSlot::of::<3>() (`special_bonus_hp_250`): +250 HP (L30 STR 93 -> 2060 + 250 = 2310).
    s.hero(enigma).talent(TalentSlot::of::<3>());
    s.advance(100.ms());
    s.observe(enigma).max_hp.assert_eq(2060 + 250);
}

#[test]
#[ignore = "pv3 RED: enigma_event_horizon innate starts at level 1 in live Dota 7029 (act=1), dotaoss reports 0"]
fn enigma_event_horizon_innate_level_is_1() {
    let (mut s, [enigma, _pudge]) = enigma_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());
    // In-test control: unlearned active skill Malefice is level 0 in both engines.
    s.observe(enigma).ability(Ab::MALEFICE).level.assert_eq(0);
    s.observe(enigma)
        .ability(Ab::EVENT_HORIZON)
        .level
        .assert_eq(1);
}

#[test]
fn event_horizon_facing_away_level_scaling_l15l_radius_gleipnir_and_break() {
    // Event Horizon (Innate): slows enemies within 600u (+100 L15L TalentSlot::of::<2>() -> 700u,
    // +60 Gleipnir -> 760u) who face away from Enigma by (5 + hero_level)%! Respects Break!
    // 1. L1 facing directly toward Enigma: no slow (full 325 MS on Sven).
    let (mut s1, [_e1, sven1]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).at(arena_east(500)).passive(),
        Seat::dire(HeroId::SVEN)
            .at(ARENA_WEST)
            .facing(arena_east(1000))
            .passive(),
    ])
    .build();
    s1.advance(500.ms());
    s1.observe(sven1).move_speed.assert_eq(fx(325));
    s1.observe(sven1)
        .has_effect(Ef::ENIGMA_EVENT_HORIZON)
        .assert_false();

    // 2. L15 Enigma (5 + 15 = 20% slow -> Pudge 280 * 0.80 = 224), facing away vs facing directly toward,
    //    L15L (+100 -> 700u), Gleipnir (+60 -> 760u), and Break!
    let (mut s2, [e2, pudge]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).at(ARENA_WEST).level(15),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(350))
            .facing(arena_east(1000)),
    ])
    .passive()
    .build();
    s2.advance(300.ms());
    s2.observe(pudge)
        .has_effect(Ef::ENIGMA_EVENT_HORIZON)
        .assert_true();
    s2.observe(pudge).move_speed.assert_eq(fx(224));

    // Turn directly toward Enigma (180 deg off away) -> no slow after linger!
    s2.hero(pudge).face_toward(ARENA_WEST);
    s2.advance(1.2.s());
    s2.observe(pudge)
        .has_effect(Ef::ENIGMA_EVENT_HORIZON)
        .assert_false();
    s2.observe(pudge).move_speed.assert_eq(fx(280));

    // Face away again -> slowed to 224!
    s2.hero(pudge).face_toward(arena_east(1200));
    s2.advance(0.4.s());
    s2.observe(pudge)
        .has_effect(Ef::ENIGMA_EVENT_HORIZON)
        .assert_true();
    s2.observe(pudge).move_speed.assert_eq(fx(224));

    // L15L TalentSlot::of::<2>() (+100 radius -> 700): reaches Pudge at 660u facing away!
    s2.hero(pudge)
        .at(arena_east(660))
        .face_toward(arena_east(1200));
    s2.advance(1.2.s());
    s2.observe(pudge).move_speed.assert_eq(fx(280));
    s2.hero(e2).talent(TalentSlot::of::<2>());
    s2.advance(0.3.s());
    s2.observe(pudge).move_speed.assert_eq(fx(224));

    // Gleipnir (+60 AoE -> 760): reaches Pudge at 730u facing away!
    s2.hero(pudge)
        .at(arena_east(730))
        .face_toward(arena_east(1200));
    s2.advance(1.2.s());
    s2.observe(pudge).move_speed.assert_eq(fx(280));
    s2.hero(e2).item("item_gungir");
    s2.advance(0.3.s());
    s2.observe(pudge).move_speed.assert_eq(fx(224));

    // Break suppresses Event Horizon slow after linger!
    s2.hero(e2).break_passives(5.s());
    s2.advance(1.2.s());
    s2.observe(e2).broken.assert_true();
    s2.observe(pudge).move_speed.assert_eq(fx(280));
}

#[test]
#[ignore = "pv3 RED: Event Horizon slows at 86 deg off away (outside 85 deg toward-cone, vision_cone=0.08715) in live Dota 7029 (ms=224), dotaoss checks <85 deg off away and does not slow (ms=280)"]
fn event_horizon_slows_at_86_degrees_off_away_cone_boundary() {
    // Live Dota 7029 slows anywhere outside the 85 deg facing-toward safe cone (<=95 deg off away):
    // 0 deg (control) = 224, 86 deg (+70, +1000) = 224 in live vs 280 in dotaoss, 96 deg (-105, +1000) = 280!
    let (mut s, [_e, pudge]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).at(ARENA_WEST).level(15),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(350))
            .facing(arena_east(1000)),
    ])
    .passive()
    .build();
    let fpos = arena_east(350);
    s.advance(0.3.s());
    // In-test control: facing directly away (0 deg) slows Pudge to 224 in both engines.
    s.observe(pudge).move_speed.assert_eq(fx(224));

    // 86 deg off away (+70, +1000): live Dota 7029 still slows to 224; dotaoss gives 280!
    s.hero(pudge).face_toward(fpos + Vec2::from_ints(70, 1000));
    s.advance(1.5.s());
    s.observe(pudge).move_speed.assert_eq(fx(224));

    // 96 deg off away (-105, +1000): inside the 85 deg toward-cone -> un-slowed (280) in both!
    s.hero(pudge)
        .face_toward(fpos + Vec2::from_ints(-105, 1000));
    s.advance(1.5.s());
    s.observe(pudge).move_speed.assert_eq(fx(280));
}

#[test]
#[ignore = "pv3 RED: Manta illusions of Enigma project Event Horizon aura in live Dota 7029 (ms=224 with real Enigma 1600u away), dotaoss excludes illusions (ms=280)"]
fn event_horizon_manta_illusion_projects_aura() {
    let (mut s, [enigma, pudge]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .at(ARENA_WEST)
            .level(15)
            .item("item_manta"),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(350))
            .facing(arena_east(1000)),
    ])
    .passive()
    .build();
    s.advance(0.3.s());
    // In-test control: real Enigma slows Pudge to 224 in both engines.
    s.observe(pudge).move_speed.assert_eq(fx(224));

    s.hero(enigma).use_item("item_manta").until_cast();
    s.advance(0.3.s());
    // Move real Enigma to open arena ground >1000u east, leaving Manta illusions near ARENA_WEST!
    // Live Dota 7029: illusions continue projecting Event Horizon (ms=224); dotaoss drops to 280.
    s.hero(enigma).at(arena_east(1600)).hold();
    s.advance(1.2.s());
    s.observe(pudge).move_speed.assert_eq(fx(224));
}
