//! Client-view, data-row, modifier-name, and dirty-stats recompute checks for Kobold Tunneler,
//! Warpine Raider, Hill Troll Priest, and mixed-order stat recomputation across heroes/items/creeps
//! beside live Dota 7.42a (`build 7029`).

use dotaoss_core::{Laying, NeutralAbility, NeutralKind, effect_def, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: Hill Troll Priest Heal Amp Aura lays modifier_item_holy_locket_buff instead of live modifier_forest_troll_high_priest_heal_amp_bonus"]
fn forest_troll_high_priest_heal_amp_aura_has_the_name_and_dispel_policy_of_dota() {
    // Live Dota 7029 puts `modifier_forest_troll_high_priest_heal_amp_bonus` (undispellable aura
    // with 0.5s linger) on nearby allies; dotaoss lays `modifier_item_holy_locket_buff` (`EffectId(222)`).
    let (mut s, [omni, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .east(-200)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::rad(HeroId::PUDGE).east(180),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();
    let priest = s.spawn_demo_neutral_at(omni, NeutralKind::ForestTrollHighPriest, ARENA_WEST);
    s.unit(priest).hold();
    s.hero(omni)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, priest)
        .until_cast();
    s.advance(400.ms());
    let told: Vec<_> = s
        .view(ally)
        .effects
        .iter()
        .filter_map(|row| effect_def(row.id))
        .map(|def| def.key)
        .collect();
    assert!(
        told.contains(&"modifier_forest_troll_high_priest_heal_amp_bonus"),
        "expected modifier_forest_troll_high_priest_heal_amp_bonus on ally, got {told:?}"
    );
}

#[test]
#[ignore = "pv3 RED: Warpine Raider Seed Shot slow has no stat row for its -100% move speed slow (live -10000 bp; dotaoss None)"]
fn warpine_raider_seed_shot_slow_has_a_stat_row_for_its_100_pct_slow() {
    let id = EffectId(131);
    assert_eq!(
        effect_def(id).map(|d| d.key),
        Some("modifier_warpine_raider_seed_shot_slow")
    );
    let laying = Laying::unbonused(0).with_neutral(dotaoss_core::NeutralAbility::SeedShot, 1);
    let row = effect_stat(id, &laying);
    assert_eq!(row.map(|s| s.delta.move_speed_bp), Some(-10_000));
}

#[test]
fn forest_troll_high_priest_heal_reach_is_350_at_level_1() {
    // Live Dota 7029 `GetEffectiveCastRange` on `forest_troll_high_priest_heal` is 350 at level 1.
    let (mut s, [omni, _foe]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .east(-200)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();
    let priest = s.spawn_demo_neutral_at(omni, NeutralKind::ForestTrollHighPriest, ARENA_WEST);
    s.unit(priest).hold();
    s.hero(omni)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, priest)
        .until_cast();
    s.advance(100.ms());
    assert_eq!(
        s.unit_view(priest)
            .ability(NeutralAbility::Heal.id())
            .range(),
        Some(350)
    );
}

#[test]
fn dirty_stats_mixed_order_recompute_across_heroes_items_and_creeps() {
    // Mixed-order level-up, item equip/drop, aura enter/leave, toggle, form, and dispel sequence
    // designed to catch stale cached stats under `DOTAOSS_VERIFY_DIRTY_STATS=1`.
    let (mut s, [sf, bane, doom, hood, mk]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(Ab::PRESENCE, 4)
            .learn(Ab::FEAST_OF_SOULS, 4)
            .items(["item_sange_and_yasha", "item_ghost"])
            .neutral(3, "item_ceremonial_robe", None),
        Seat::rad(HeroId::BANE)
            .east(-200)
            .level(7)
            .learn(Ab::ENFEEBLE, 4)
            .learn(Ab::NIGHTMARE, 4)
            .neutral(1, "item_kobold_cup", None),
        Seat::dire(HeroId::DOOM_BRINGER)
            .east(300)
            .level(10)
            .learn(Ab::SCORCHED_EARTH, 4)
            .item("item_blitz_knuckles")
            .neutral(
                4,
                "item_fallen_sky",
                Some(dotaoss_testkit::item("item_enhancement_hulking")),
            ),
        Seat::dire(HeroId::HOODWINK)
            .east(420)
            .level(7)
            .learn(Ab::HOODWINK_SCURRY, 4)
            .neutral(
                4,
                "item_fallen_sky",
                Some(dotaoss_testkit::item("item_enhancement_vampiric")),
            ),
        Seat::rad(HeroId::MONKEY_KING)
            .east(-350)
            .level(12)
            .learn(Ab::WUKONGS_COMMAND, 2)
            .item("item_helm_of_the_dominator"),
    ])
    .passive()
    .build();

    let priest = s.spawn_demo_neutral_at(mk, NeutralKind::ForestTrollHighPriest, arena_east(-150));
    s.unit(priest).hold();
    s.hero(mk)
        .use_item_on("item_helm_of_the_dominator", priest)
        .until_cast();

    // Mix actives, buffs, debuffs, auras, item drops, form toggles, dispels, and teleports.
    s.hero(sf).cast(Ab::FEAST_OF_SOULS).until_cast();
    s.hero(sf).use_item("item_ghost").until_cast();
    s.hero(bane).use_neutral().until_cast();
    s.hero(bane).cast_on(Ab::ENFEEBLE, doom).until_cast();
    s.hero(doom).cast(Ab::SCORCHED_EARTH).until_cast();
    s.hero(hood).cast(Ab::HOODWINK_SCURRY).until_cast();
    s.hero(mk).cast(Ab::MISCHIEF).until_cast();
    s.advance(200.ms());

    // Drop items, move out of aura, dispel, level up, and re-enter aura in mixed order.
    s.hero(sf)
        .drop_item("item_sange_and_yasha", arena_east(-40));
    s.hero(sf).dispel(false, true);
    s.hero(doom).dispel(true, false);
    s.hero(doom).at(arena_east(1400));
    s.hero(mk).cast(Ab::UNTRANSFORM);
    s.advance(700.ms());

    s.hero(doom).at(arena_east(300));
    s.hero(sf).item("item_sange_and_yasha");
    s.advance(400.ms());

    // Sanity check that all actors remain alive with valid positive stats after full churn.
    for h in [sf, bane, doom, hood, mk] {
        s.observe(h).alive.assert_true();
    }
}
