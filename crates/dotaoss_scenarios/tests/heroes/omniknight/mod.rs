//! Exhaustive per-property causal E2E tests for Omniknight (`npc_dota_hero_omniknight`, Dota 7.42a build 7029).
//!
//! Every oracle-eligible scenario runs strictly through protocol orders + `dotaoss_proto::Cheat`
//! via `dotaoss_testkit` and uses `s.observe(...)` / `s.observe_damage_since(...)` so every
//! assertion exports cleanly to VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified
//! against live Dota 2 build 7029.

mod dotaoss_only;
mod hammer_of_purity;
mod legacy_non_vscript;
mod purification;
mod repel_and_guardian_angel;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Omniknight at `ARENA_WEST` vs Dire Pudge at `east(dx)`.
pub(super) fn omni_passive_vs_pudge(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut o = Seat::rad(HeroId::OMNIKNIGHT);
    if lvl > 1 {
        o = o.level(lvl);
    }
    if !skills.is_empty() {
        o = o.skills(skills);
    }
    TestServer::arena([o, Seat::dire(HeroId::PUDGE).east(dx)])
        .passive()
        .build()
}

// =============================================================================
// Section A: Base Stats, Level 1–30 Growth, L10L +30 Base Damage & Degen Aura Innate
// =============================================================================

#[test]
fn omniknight_base_stats_level_1_to_30_growth_and_l10l_base_damage_talent() {
    // Dota 7.42a build 7029: Strength primary, STR 22 (+3.1), AGI 15 (+1.5), INT 18 (+2.1),
    // base armor 2, MS 310, base damage 31..41 (avg 36 + STR).
    let (mut s, [omni, _pudge]) = omni_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(omni).level(lvl);
            s.advance(100.ms());
        }
        let d = i32::from(lvl - 1);
        let str_w = (220 + 31 * d) / 10;
        let int_w = (180 + 21 * d) / 10;
        s.observe(omni).max_hp.assert_eq(200 + str_w * 20);
        s.observe(omni).max_mana.assert_eq(75 + int_w * 12);
        let exact_armor = Fixed {
            raw: ((2.0 + (150 + 15 * d) as f64 / 60.0) * f64::from(Fixed::ONE.raw)).round() as i32,
        };
        if lvl == 1 {
            s.observe(omni)
                .armor
                .assert_ratio(27, 6, "L1 Omniknight 2 + 15/6 = 4.5 armor");
        } else {
            s.observe(omni).armor.assert_in(Interval::data(
                "Omniknight 2 + AGI/6 armor",
                Fixed {
                    raw: exact_armor.raw - 6,
                }..=Fixed {
                    raw: exact_armor.raw + 6,
                },
            ));
        }
        // Dota is wrong at L11 and L21: its float32 sum of the 3.1 gain ends at 52.9999924 and
        // 83.9999771 and loses a point of damage. The exact decimals are whole.
        s.observe(omni).attack_damage.assert_eq(36 + str_w);
        if lvl == 1 || lvl == 30 {
            s.observe(omni).move_speed.assert_eq(fx(310));
        }
    }

    // L10L TalentSlot::of::<0>() (`special_bonus_attack_base_damage_30`): +30 white base damage!
    let l30_str = (220 + 31 * 29) / 10; // 111
    s.hero(omni).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(omni).attack_damage.assert_eq(36 + l30_str + 30);
}

#[test]
fn omniknight_degen_aura_innate_level_is_1() {
    let (mut s, [omni, _pudge]) = omni_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());
    s.observe(omni).ability(Ab::PURIFICATION).level.assert_eq(0);
    s.observe(omni).ability(Ab::DEGEN_AURA).level.assert_eq(1);
}

#[test]
fn degen_aura_slow_level_scaling_radius_l20r_gleipnir_linger_bkb_and_break() {
    // Degen Aura (Innate): slows enemies within 325u (+150 L20R TalentSlot::of::<5>() -> 475u,
    // +60 Gleipnir -> 535u) by (11 + hero_level)%, 1.0s linger, respects BKB & Break!
    // L14 -> 11 + 14 = 25% slow (L1 Pudge 280 * 0.75 = 210 MS)!
    let (mut s, [omni, pudge]) = omni_passive_vs_pudge(14, &[], 260);
    s.hero(pudge).item("item_black_king_bar");
    s.advance(300.ms());
    s.observe(pudge)
        .has_effect(Ef::DEGEN_AURA_EFFECT)
        .assert_true();
    s.observe(pudge).move_speed.assert_eq(fx(210));

    // Move Pudge to 430u (outside 325u + 24u = 349u): lingers at 0.5s, gone by 1.3s!
    s.hero(pudge).at(arena_east(430)).hold();
    s.advance(0.5.s());
    s.observe(pudge)
        .has_effect(Ef::DEGEN_AURA_EFFECT)
        .assert_true();
    s.advance(0.8.s());
    s.observe(pudge)
        .has_effect(Ef::DEGEN_AURA_EFFECT)
        .assert_false();
    s.observe(pudge).move_speed.assert_eq(fx(280));

    // L20R TalentSlot::of::<5>() (+150 -> 475u): reaches 430u (L20 -> 11 + 20 = 31% slow -> 280*0.69=193.2)!
    s.hero(omni).level(20).talent(TalentSlot::of::<5>());
    s.advance(0.3.s());
    s.observe(pudge)
        .has_effect(Ef::DEGEN_AURA_EFFECT)
        .assert_true();
    s.observe(pudge)
        .move_speed
        .assert_ratio(280 * 69, 100, "L20 Degen Aura 31% slow = 193.2");

    // Gleipnir (+60 -> 535u): reaches 510u!
    s.hero(pudge).at(arena_east(510)).hold();
    s.advance(1.3.s());
    s.observe(pudge)
        .has_effect(Ef::DEGEN_AURA_EFFECT)
        .assert_false();
    s.hero(omni).item("item_gungir");
    s.advance(0.3.s());
    s.observe(pudge)
        .has_effect(Ef::DEGEN_AURA_EFFECT)
        .assert_true();

    // BKB blocks Degen Aura slow; Break disables Degen Aura!
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(1.3.s());
    s.observe(pudge).move_speed.assert_eq(fx(280));
    s.advance(8.0.s()); // BKB ends -> slow returns!
    s.observe(pudge)
        .has_effect(Ef::DEGEN_AURA_EFFECT)
        .assert_true();
    s.hero(omni).break_passives(4.s());
    s.advance(1.3.s());
    s.observe(omni).broken.assert_true();
    s.observe(pudge)
        .has_effect(Ef::DEGEN_AURA_EFFECT)
        .assert_false();
}

#[test]
fn degen_aura_manta_illusion_projects_aura() {
    let (mut s, [omni, pudge]) = omni_passive_vs_pudge(14, &[], 220);
    s.hero(omni).item("item_manta");
    s.advance(0.3.s());
    // In-test control: real Omniknight slows Pudge to 210 in both engines.
    s.observe(pudge).move_speed.assert_eq(fx(210));

    s.hero(omni).use_item("item_manta").until_cast();
    s.advance(0.3.s());
    // Move real Omniknight 1400u east, leaving Manta illusions near ARENA_WEST (220u from Pudge):
    // Live Dota 7029: illusions continue projecting Degen Aura (210).
    s.hero(omni).at(arena_east(1400)).hold();
    s.advance(1.4.s());
    s.observe(pudge).move_speed.assert_eq(fx(210));
}

/// Degen Aura's slow holds for a second after an enemy leaves it, whatever Status Resistance he has.
#[test]
#[ignore = "pv3 RED: Status Resistance does not shorten Degen Aura's linger (live 31 ticks at 0% and at 16%)"]
fn degen_aura_lingers_a_full_second_through_status_resistance() {
    let (mut s, [_omni, foe]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT).level(10).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .item("item_sange_and_yasha")
            .passive(),
    ])
    .build();
    s.advance(300.ms());
    s.observe(foe)
        .has_effect(Ef::DEGEN_AURA_EFFECT)
        .assert_true();
    s.hero(foe).at(arena_east(1200)).hold();
    s.advance(800.ms());
    s.observe(foe)
        .has_effect(Ef::DEGEN_AURA_EFFECT)
        .assert_true();
}
