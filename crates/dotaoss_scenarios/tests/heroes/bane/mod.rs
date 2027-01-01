//! Exhaustive per-property causal E2E tests for Bane (`npc_dota_hero_bane`, Dota 7.42a build 7029).
//!
//! Every oracle-eligible scenario runs strictly through protocol orders + `dotaoss_proto::Cheat`
//! via `dotaoss_testkit` and uses `s.observe(...)` / `s.observe_damage_since(...)` so every
//! assertion exports cleanly to VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified
//! against live Dota 2 build 7029.

mod brain_sap;
mod dotaoss_only;
mod enfeeble;
mod fiends_grip;
mod legacy_non_vscript;
mod nightmare;

use dotaoss_proto::DamageKind;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Active 1v1 arena: Radiant Bane at `ARENA_WEST` vs Dire Sven at `east(dx)`, both held and
/// `no_auto_attack`.
pub(super) fn bane_vs_sven(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BANE).held().no_auto_attack();
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(HeroId::SVEN).east(dx).held().no_auto_attack()]).build()
}

/// Passive 1v1 arena (both heroes held + disarmed).
pub(super) fn bane_passive_vs_sven(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BANE);
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(HeroId::SVEN).east(dx)])
        .passive()
        .build()
}

// =============================================================================
// Section A: Base Stats, Level 1–30 Growth, L20L MS Talent & Innate Ichor
// =============================================================================

#[test]
fn bane_base_stats_level_1_to_30_growth_and_l20l_move_speed() {
    // Dota 7.42a build 7029: Universal (+0.45 dmg/attr), STR 23 (+2.5), AGI 23 (+2.5),
    // INT 23 (+2.5), base armor 0, MS 305, base damage 24..30 (avg 27).
    let (mut s, [bane, _sven]) = bane_passive_vs_sven(1, &[], 600);
    s.advance(100.ms());

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(bane).level(lvl);
            s.advance(100.ms());
        }
        let d = i32::from(lvl - 1);
        let attr_whole = 23 + (5 * d) / 2;
        let exp_hp = 200 + attr_whole * 20;
        let exp_mp = 75 + attr_whole * 12;
        let arm_num = 46 + 5 * d;
        s.observe(bane).max_hp.assert_eq(exp_hp);
        s.observe(bane).max_mana.assert_eq(exp_mp);
        s.observe(bane)
            .armor
            .assert_ratio(arm_num, 12, "Bane AGI/6 armor");
        if lvl == 1 || lvl == 30 {
            s.observe(bane).move_speed.assert_eq(fx(305));
        }
        // Even levels leave half a point in each attribute; those are the subject of
        // `bane_universal_attack_damage_matches_live_dota_at_even_levels`.
        if lvl % 2 == 1 {
            let bonus = (3 * attr_whole * 45) / 100;
            s.observe(bane).attack_damage.assert_eq(27 + bonus);
        }
    }

    // L20L TalentSlot::of::<4>() (`special_bonus_movement_speed_30`): +30 MS (305 -> 335).
    s.hero(bane).talent(TalentSlot::of::<4>());
    s.advance(100.ms());
    s.observe(bane).move_speed.assert_eq(fx(335));
}

#[test]
fn bane_universal_attack_damage_matches_live_dota_at_even_levels() {
    let (mut s, [bane, _sven]) = bane_passive_vs_sven(1, &[], 600);
    s.advance(100.ms());
    // In-test control at L1 (23 all stats, integral): 27 + floor(69 * 0.45) = 58 in both engines.
    s.observe(bane)
        .attack_damage
        .assert_in(Interval::data("L1 Bane universal avg dmg = 58", 58..=58));

    s.hero(bane).level(4);
    s.advance(100.ms());
    s.observe(bane)
        .attack_damage
        .assert_in(Interval::data("L4 Bane universal avg dmg = 67", 67..=67));

    s.hero(bane).level(12);
    s.advance(100.ms());
    s.observe(bane)
        .attack_damage
        .assert_in(Interval::data("L12 Bane universal avg dmg = 94", 94..=94));

    s.hero(bane).level(20);
    s.advance(100.ms());
    s.observe(bane).attack_damage.assert_in(Interval::data(
        "L20 Bane universal avg dmg = 121",
        121..=121,
    ));
}

#[test]
fn bane_ichor_of_nyctasha_innate_level_is_1() {
    let (mut s, [bane, _sven]) = bane_passive_vs_sven(1, &[], 600);
    s.advance(100.ms());
    // In-test control: unlearned Enfeeble is level 0 in both engines.
    s.observe(bane).ability(Ab::ENFEEBLE).level.assert_eq(0);
    s.observe(bane)
        .ability(Ab::ICHOR_OF_NYCTASHA)
        .level
        .assert_eq(1);
}

#[test]
fn ichor_of_nyctasha_terror_award_stacking_duration_extension_and_bkb() {
    // Ichor of Nyctasha: enemy hero dying while debuffed by Bane gains 1 Terror stack
    // (max 6, -4% status resist per stack against Bane's spells -> up to +24% duration).
    let (mut s, [bane, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(18).skills(&[
            (Ab::ENFEEBLE, 4),
            (Ab::NIGHTMARE, 1),
            (Ab::FIENDS_GRIP, 3),
        ]),
        Seat::dire(HeroId::SVEN).east(450),
        Seat::rad(HeroId::PUDGE)
            .offset(350, 150)
            .item(ItemId::DAGON),
    ])
    .passive()
    .build();

    s.hero(bane).cast_on(Ab::ENFEEBLE, foe).until_cast();
    s.observe(foe).has_effect(Ef::BANE_ENFEEBLE).assert_true();
    s.observe(foe)
        .has_effect(Ef::BANE_ICHOR_DEBUFF)
        .assert_false();

    // Accumulate 6 Terror stacks via ally Dagon kills on Enfeebled Sven.
    for i in 0..6 {
        if i > 0 {
            s.hero(bane)
                .refresh_hero(true, true)
                .cast_on(Ab::ENFEEBLE, foe)
                .until_cast();
        }
        s.hero(foe).set_vitals(Some(100), None);
        s.hero(ally)
            .refresh_hero(true, true)
            .use_item_on(ItemId::DAGON, foe)
            .until_cast();
        s.wait_death(foe);
        s.advance(100.ms());
        s.hero(foe).respawn();
        s.advance(100.ms());
        s.hero(foe).at(arena_east(450));
        // Issuing a move clears Dota's post-respawn fountain invulnerability immediately.
        s.hero(foe).move_to(arena_east(460));
        s.advance(100.ms());
        s.hero(foe).hold();
        s.advance(100.ms());
        if i == 0 {
            s.observe(foe)
                .has_effect(Ef::BANE_ICHOR_DEBUFF)
                .assert_true();
        }
    }

    // With 6 Terror stacks (-24% SR vs Bane), R1 Nightmare base 3.0s extends to 3.72s!
    s.hero(bane).refresh_hero(true, true);
    s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.advance(3.3.s());
    s.observe(foe).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.advance(0.7.s());
    s.observe(foe).has_effect(Ef::BANE_NIGHTMARE).assert_false();

    // Under BKB, Terror's negative status resistance is suppressed: R3 Fiend's Grip lasts base 5.75s,
    // NOT 7.13s (active at 5.3s, gone at 6.1s)!
    s.hero(foe).item("item_black_king_bar");
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(bane).refresh_hero(true, true);
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, foe).until_cast();
    s.advance(5.3.s());
    s.observe(foe)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_true();
    s.advance(0.8.s());
    s.observe(foe)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_false();

    // Creep debuffed by Enfeeble never gets Terror.
    let creep = s.spawn_demo_melee_creep(bane, Team::Dire, arena_east(300));
    s.advance(100.ms());
    s.hero(bane)
        .refresh_hero(true, true)
        .cast_on(Ab::ENFEEBLE, creep)
        .until_cast();
    s.observe(creep)
        .has_effect(Ef::BANE_ICHOR_DEBUFF)
        .assert_false();
}

#[test]
fn ichor_of_nyctasha_is_not_breakable() {
    let (mut s, [bane, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::ENFEEBLE, 4),
        Seat::dire(HeroId::SVEN).east(450),
        Seat::rad(HeroId::PUDGE)
            .offset(350, 150)
            .item(ItemId::DAGON),
    ])
    .passive()
    .build();
    s.hero(bane).cast_on(Ab::ENFEEBLE, foe).until_cast();
    // In-test control: Break applies on Bane and Enfeeble is active on Sven.
    s.hero(bane).break_passives(3.s());
    s.hero(foe).set_vitals(Some(100), None);
    s.advance(100.ms());
    s.observe(bane).broken.assert_true();
    s.observe(foe).has_effect(Ef::BANE_ENFEEBLE).assert_true();

    // Ally kills Enfeebled Sven while Bane is Broken: live Dota 7029 still awards Terror stack.
    s.hero(ally).use_item_on(ItemId::DAGON, foe).until_cast();
    s.wait_death(foe);
    s.advance(100.ms());
    s.hero(foe).respawn();
    s.advance(100.ms());
    s.hero(foe).at(arena_east(450));
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::BANE_ICHOR_DEBUFF)
        .assert_true();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: a hero whom an ally killed under Orchid of Bane came back with one Terror more, as under
/// Enfeeble. "or they die under the effect of any debuff applied by Bane".
#[test]
#[ignore = "pv3 RED: debuffs of Bane's items do not count for a Terror"]
fn death_by_an_ally_under_banes_orchid_leaves_a_terror() {
    let (mut s, [bane, ally, foe]) = arena([
        Seat::rad(HeroId::BANE).level(20).item("item_orchid"),
        Seat::rad(HeroId::LINA).offset(0, 300).level(20),
        Seat::dire(HeroId::AXE).east(300).level(20),
    ]);
    s.hero(bane).use_item_on("item_orchid", foe).until_cast();
    s.advance(100.ms());
    s.hero(ally).hit(foe, 100_000, DamageKind::Pure);
    s.advance(100.ms());
    assert!(!s.is_alive(foe), "control: Axe is dead");
    s.hero(foe).respawn();
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(Ef::BANE_ICHOR_DEBUFF)
        .assert_true();
}
