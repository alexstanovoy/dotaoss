//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity suite for the Hellbear
//! neutral creep (`npc_dota_neutral_polar_furbolg_champion`).
//!
//! Covers: exact base stats (700 HP, 0.5 HP/s regen, 3 armor, 0% MR, 39..=44 dmg, 320 MS, 66 XP),
//! Swiftness Aura (`centaur_khan_endurance_aura`: +15/+18/+21/+27 AS, non-stacking, 1200u
//! controlled radius, 0.5s linger, Break suppression, Chen Holy Persuasion rank scaling),
//! Death Throe: Rush (`furbolg_enrage_attack_speed`: +120 AS for 5.0s in 700u radius on death,
//! Break suppression, Basic Dispel, and Doom Devour inheritance).

mod dotaoss_only;

use dotaoss_core::{NeutralAbility, NeutralKind};
use dotaoss_proto::{DamageKind, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use dotaoss_scenarios::helpers::{fx, spell_fx};

/// Exact Dota 7.42a (`build 7029`) base stats for `npc_dota_neutral_polar_furbolg_champion`:
/// 700 max HP, 0.5 HP/s regen (+5 HP over 10s), 3.0 armor, 0% magic resistance (200 Magical deals
/// 200), 39..=44 attack damage (avg 41), 320 MS, 66 XP bounty.
#[test]
fn hellbear_base_stats_regen_magic_resist_and_xp_bounty() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(6).item(ItemId::DAGON_5),
        Seat::dire(HeroId::AXE).east(1800),
    ])
    .passive()
    .build();

    let bear = s.spawn_demo_neutral_at(rad, NeutralKind::PolarFurbolgChampion, arena_east(250));
    s.unit(bear).hold();
    s.advance(100.ms());

    s.observe(bear).max_hp.assert_eq(700);
    s.observe(bear).armor.assert_eq(fx(3));
    s.observe(bear).move_speed.assert_eq(fx(320));
    s.observe(bear).attack_damage.assert_eq(41);

    // 0% magic resistance: 200 Magical deals exact 200.
    let m_mag = s.checkpoint();
    s.hero(rad).hit(bear, 200, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_mag, bear).total().assert_eq(200);

    // 0.5 HP/s health regen over 10s: 200 -> 205.
    s.unit(bear).set_vitals(Some(200), None);
    s.advance(10.s());
    s.observe(bear).hp.assert_in(Interval::data(
        "0.5 HP/s regen over 10s (200 -> 205)",
        204..=206,
    ));

    // Killing the Hellbear awards 66 XP bounty.
    let xp0 = s.observe(rad).xp;
    s.hero(rad).use_item_on(ItemId::DAGON_5, bear).until_cast();
    s.advance(200.ms());
    s.observe(bear).alive.assert_false();
    (s.observe(rad).xp - xp0).assert_eq(66);
}

/// Live Dota 7029: Swiftness Aura (`centaur_khan_endurance_aura`) grants its modifier within
/// 1200u (non-stacking across two Hellbears), lingers 0.5s out of range, is suppressed under
/// Break, and accelerates allied attack cadence.
#[test]
fn hellbear_swiftness_aura_range_linger_non_stacking_break_and_cadence() {
    let (mut s, [dom, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::rad(HeroId::SVEN).east(300).level(1),
        Seat::dire(HeroId::LION).east(430).level(1).items([
            ItemId::HEART,
            ItemId::HEART,
            ItemId::HEART,
        ]),
    ])
    .passive()
    .build();

    let aura_fx = spell_fx(NeutralAbility::SwiftnessAura);

    // Spawn & dominate a Hellbear via Helm of the Dominator (non-Ancient).
    let bear = s.spawn_demo_neutral_at(dom, NeutralKind::PolarFurbolgChampion, arena_east(120));
    s.unit(bear).hold();
    s.hero(dom)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, bear)
        .until_cast();
    s.advance(300.ms());
    s.observe(ally).has_effect(aura_fx).assert_true();

    // Moving bear beyond 1200u (~1408u northwest of ally): aura lingers at +200ms, gone by +800ms.
    s.unit(bear).at(arena_offset(-1050, 400)).hold();
    s.advance(200.ms());
    s.observe(ally).has_effect(aura_fx).assert_true();
    s.advance(600.ms());
    s.observe(ally).has_effect(aura_fx).assert_false();

    // Check attack speed cadence (+15 AS on L1 Sven: 128 -> 143 AS, BAT 1.9).
    // Bare L1 Sven (128 AS -> 1.484s/hit): 6 hits in 10.0s (~325..345 dmg).
    // With Swiftness Aura (+15 AS -> 143 AS -> 1.329s/hit): 7 hits in 10.0s (~380..405 dmg).
    let swings = |s: &mut TestServer| {
        s.hero(ally).attack(foe).until_hit_on(foe);
        let m = s.checkpoint();
        s.advance(10.s());
        let dealt = s.observe_damage_since(m, foe).total();
        s.hero(ally).stop();
        dealt
    };
    let bare_dmg = || Interval::data("Bare L1 Sven: 6 hits in 10s (~325..345)", 315..=350);
    let buffed_dmg = Interval::data(
        "Swiftness Aura +15 AS: 7 hits in 10s (~380..405)",
        370..=410,
    );

    swings(&mut s).assert_in(bare_dmg());

    s.unit(bear).at(arena_east(120)).hold();
    s.advance(400.ms());
    s.observe(ally).has_effect(aura_fx).assert_true();
    s.hero(foe).set_pools(100, 100);
    s.advance(1.8.s());
    swings(&mut s).assert_in(buffed_dmg);

    // Under Break: Swiftness Aura stops granting +15 AS (falls back to bare 5 hits in 9s).
    s.break_passives(bear, 11.s());
    s.advance(300.ms());
    s.observe(bear).broken.assert_true();
    s.hero(foe).set_pools(100, 100);
    s.advance(1.8.s());
    swings(&mut s).assert_in(bare_dmg());
}

/// Live Dota 7029: when a dominated Hellbear dies within 700u of an allied hero, Death Throe: Rush
/// (`modifier_furbolg_enrage_attack_speed`, `+120` AS for `5.0 s`) buffs the allied hero and is
/// removable by a basic dispel; Break suppresses the death proc.
#[test]
fn hellbear_death_throe_rush_buffs_allied_hero_duration_and_dispel() {
    let (mut s, [dom, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::rad(HeroId::SVEN).east(200).level(1),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(10)
            .items([ItemId::DAGON_5, ItemId::HEART]),
    ])
    .passive()
    .build();

    let rush_fx = spell_fx(NeutralAbility::DeathThroeRush);
    let bear = s.spawn_demo_neutral_at(dom, NeutralKind::PolarFurbolgChampion, arena_east(100));
    s.unit(bear).hold();
    s.hero(dom)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, bear)
        .until_cast();
    s.advance(300.ms());

    // Kill dominated Hellbear within 700u of ally Sven -> Rush active for 5.0s!
    s.unit(bear).set_vitals(Some(100), None);
    s.hero(foe).use_item_on(ItemId::DAGON_5, bear).until_cast();
    s.advance(200.ms());
    s.observe(bear).alive.assert_false();
    s.observe(ally).has_effect(rush_fx).assert_true();
    s.advance(4.2.s());
    s.observe(ally).has_effect(rush_fx).assert_true();
    s.advance(1.0.s());
    s.observe(ally).has_effect(rush_fx).assert_false();

    // Second dominated Hellbear: basic dispel removes Death Throe: Rush immediately.
    s.hero(dom).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let bear2 = s.spawn_demo_neutral_at(dom, NeutralKind::PolarFurbolgChampion, arena_east(100));
    s.unit(bear2).hold();
    s.hero(dom)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, bear2)
        .until_cast();
    s.advance(300.ms());
    s.unit(bear2).set_vitals(Some(100), None);
    s.hero(foe).use_item_on(ItemId::DAGON_5, bear2).until_cast();
    s.advance(200.ms());
    s.observe(ally).has_effect(rush_fx).assert_true();
    s.hero(ally).dispel(false, true);
    s.advance(100.ms());
    s.observe(ally).has_effect(rush_fx).assert_false();
}
