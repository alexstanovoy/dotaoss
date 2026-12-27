//! Comprehensive Dota 7.42a (`build 7029`) parity tests for `npc_dota_neutral_alpha_wolf` and
//! `npc_dota_neutral_alpha_wolf_gold` (stats, Packleader's Aura, Break, Doom Devour, Helm of the
//! Dominator domination, and client-view modifier/stat-table checks).

use dotaoss_core::{ModifierKind, NeutralAbility, NeutralKind};
use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, arena_offset, effect, fixed};

/// Live Dota 7029: wild Alpha Wolf has 600 HP, 3 armor, 350 MS, and 33 avg damage with
/// Packleader's Aura (+20% base damage) dropping to 28 when Broken; Helm of the Dominator sets
/// it to 1000 HP and 63 avg damage; Doom Devour grants Packleader's Aura (+20% base damage,
/// excluding bonus damage, with 0.5 s linger) to allied heroes.
#[test]
fn alpha_wolf_stats_packleaders_aura_break_helm_domination_and_doom_devour() {
    let (mut s, [doom, ally, dom_hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::DEVOUR, 4),
        Seat::rad(HeroId::SVEN).east(-200).item("item_demon_edge"),
        Seat::rad(HeroId::AXE)
            .east(450)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::LINA).east(1600),
    ])
    .passive()
    .build();

    let wolf_devour = s.spawn_demo_neutral_at(doom, NeutralKind::AlphaWolf, arena_east(200));
    s.unit(wolf_devour).hold();
    s.advance(400.ms());

    // 1. Wild Alpha Wolf: 600 HP, 3 armor, 350 MS, 28 * 1.20 = 33 avg dmg.
    s.observe(wolf_devour).max_hp.assert_eq(600);
    s.observe(wolf_devour).armor.assert_eq(fixed!(3));
    s.observe(wolf_devour).move_speed.assert_eq(fixed!(350));
    s.observe(wolf_devour).attack_damage.assert_eq(33);

    // 2. Break disables Packleader's Aura (+20%): 33 -> 28 after 0.5 s aura linger.
    s.unit(wolf_devour).break_passives(3.s());
    s.advance(700.ms());
    s.observe(wolf_devour).attack_damage.assert_eq(28);
    s.advance(3.s());
    s.observe(wolf_devour).attack_damage.assert_eq(33);

    // 3. Helm of the Dominator on Alpha Wolf: 1000 HP and 63 avg dmg.
    let wolf_dom = s.spawn_demo_neutral_at(dom_hero, NeutralKind::AlphaWolf, arena_east(600));
    s.unit(wolf_dom).hold();
    s.advance(200.ms());
    s.hero(dom_hero)
        .use_item_on("item_helm_of_the_dominator", wolf_dom)
        .until_cast();
    s.advance(300.ms());
    s.observe(wolf_dom).max_hp.assert_eq(1000);
    s.observe(wolf_dom).attack_damage.assert_eq(63);

    // 4. Doom Devour on Alpha Wolf grants Packleader's Aura (+20% base dmg, NOT +40 Demon Edge
    //    bonus dmg) to allied Sven (L1 Sven base 64..66: +20% -> avg 77 + 40 Demon Edge = 117 vs 105).
    s.hero(dom_hero).at(arena_offset(1400, 300)).hold();
    s.unit(wolf_dom).at(arena_offset(1400, 400)).hold();
    s.advance(700.ms());
    s.observe(ally).attack_damage.assert_eq(105);

    s.hero(doom).cast_on(Ab::DEVOUR, wolf_devour).until_cast();
    s.hero(doom).at(arena_east(-100)).hold();
    s.advance(300.ms());
    s.observe(ally).attack_damage.assert_eq(117);

    // Move Doom outside 1200 u aura radius -> lingers for 0.5 s, gone by 0.8 s (back to 105).
    s.hero(doom).at(arena_offset(1400, 0)).hold();
    s.advance(200.ms());
    s.observe(ally).attack_damage.assert_eq(117);
    s.advance(700.ms());
    s.observe(ally).attack_damage.assert_eq(105);
}

/// Live build 7029: wild `npc_dota_neutral_alpha_wolf_gold` wears
/// `modifier_neutral_gold_upgrade_ability` alongside `modifier_neutral_upgrade`; dotaoss maps
/// `Spell::GoldUpgrade` onto `EffectId::NEUTRAL_UPGRADE` (`modifier_neutral_upgrade`).
#[test]
#[ignore = "pv3 RED: NeutralAbility::GoldUpgrade maps to modifier_neutral_upgrade instead of live's modifier_neutral_gold_upgrade_ability (live Dota 7029: modifier_neutral_gold_upgrade_ability; dotaoss: modifier_neutral_upgrade)"]
fn alpha_wolf_gold_upgrade_uses_its_own_live_modifier_key() {
    let gold_effect = ModifierKind::Spell {
        ability: NeutralAbility::GoldUpgrade,
        level: 1,
        amount: 0,
    }
    .effect_id();
    let key = dotaoss_core::effect_def(gold_effect).map(|d| d.key);
    assert_eq!(key, Some("modifier_neutral_gold_upgrade_ability"));
}

/// Live build 7029: Packleader's Aura (`modifier_alpha_wolf_command_aura_bonus`) grants +20% base
/// attack damage; `effect_stat` has no stat row for its tooltip.
#[test]
#[ignore = "pv3 RED: modifier_alpha_wolf_command_aura_bonus lacks an effect_stat row for its +20% base damage tooltip (live Dota 7029: +20%; dotaoss effect_def.stat: None)"]
fn alpha_wolf_command_aura_bonus_has_a_stat_row_for_its_20_pct_damage() {
    let id = effect("modifier_alpha_wolf_command_aura_bonus");
    assert!(
        dotaoss_core::effect_def(id).is_some_and(|def| def.stat.is_some()),
        "modifier_alpha_wolf_command_aura_bonus has no effect_stat row for its +20% base damage"
    );
}
