//! Non-VScript shop-rejection, wrong-target, Clarity-stacking, and Dormant Curio tests for Mana
//! Draught (`item_mana_draught`). (`Seat::neutral_curio` is not currently exported by
//! `dotaoss_testkit`.)

use std::time::Duration;

use dotaoss_proto::{EffectId, HeroId, ItemSlot, Order, RejectReason, Target};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_scenarios::helpers::try_use_neutral;
use dotaoss_testkit::{Interval, TestServer, item};

#[test]
fn mana_draught_unpurchasable_wrong_targets_and_stacks_with_clarity() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).item("item_clarity").neutral(
            2,
            "item_mana_draught",
            Some(item("item_enhancement_tough")),
        ),
        Seat::dire(HeroId::LINA).east(300),
    ])
    .seed(1)
    .passive()
    .build();

    // 1. Unpurchasable in shop.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_mana_draught"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    // 2. Allied lane creep rejected with WrongTargetKind.
    let creep = s.spawn_wave_creep_at(hero, false, arena_east(150));
    try_use_neutral(&mut s, hero, creep).expect_rejected(RejectReason::WrongTargetKind);
    assert_eq!(s.view(hero).neutral_cooldown_remaining(), Duration::ZERO);

    // 3. Enemy hero target is refused: it spends no cooldown and does not grant enemy Mana Draught.
    s.hero(foe).set_vitals(None, Some(0));
    let foe_id = s.entity_of(hero, foe).unwrap();
    s.hero(hero)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::Unit(foe_id),
        })
        .expect_rejected(RejectReason::WrongTargetKind);
    s.advance(1.s());
    assert_eq!(s.view(hero).neutral_cooldown_remaining(), Duration::ZERO);
    s.observe(foe)
        .has_effect(EffectId::MANA_DRAUGHT)
        .assert_false();

    // 4. Using Mana Draught does not overwrite an active Clarity buff.
    s.hero(hero).set_vitals(None, Some(0));
    s.hero(hero)
        .use_item_on("item_clarity", hero)
        .until_effect(hero, EffectId::CLARITY);
    s.hero(hero).use_neutral().until_cast();
    s.advance(7.s());
    s.observe(hero).has_effect(EffectId::CLARITY).assert_true();
}

/// `items.txt` marks `mana_restore_pct = 3` with `apply_curio_bonus = 1` (`3% * 1.30 = 3.9%`).
/// `use_mana_draught` (`crates/dotaoss_world/src/game/systems/item_runtime/neutral.rs:1074`) calls
/// integer `self.neutral_value(user, def, "mana_restore_pct")`, truncating `3 * 130 / 100 = 3` and
/// giving Dormant Curio zero effect on Mana Draught instead of `curio_value_bp` (`390 bp = 3.9%`).
///
/// Live Dota 7029 verified (probe R-08, Curio lowered via `art:SetLevel(2)`):
/// `mana_restore_pct` scales to `3.9%`, restoring `143` mana on live 7029 (computed expectation
/// `141`, interval `138..=145`, PASSES on live 7029); `dotaoss` truncates to `3%` and restores
/// `129` mana (real local bug, owning lane `W2-ITEM`).
#[test]
#[ignore = "pv3 RED: live Dota 7029 verified (Curio SetLevel(2) -> 3.9% restores 143 mana): use_mana_draught in item_runtime/neutral.rs:1074 truncates Curio 3% * 1.30 = 3.9% to 3% via integer neutral_value (dotaoss 129 mana vs live 143)"]
fn mana_draught_dormant_curio_scales_mana_restore_pct_to_three_point_nine() {
    // Rich AM caster (219 + 1000 = 1219 max_mana) with Curio Mana Draught (3.9% -> 47.54):
    // 90 + 47.54 + 6.3*0.6 (3.78) = 141.3 mana (vs truncated 3%: 90 + 36.57 + 3.78 = 130.3).
    let (mut s, [am_curio, ally, _foe]) = arena_passive([
        Seat::rad(HeroId::ANTIMAGE)
            .items(["item_energy_booster"; 4])
            .neutral_curio(2, "item_mana_draught", Some(item("item_enhancement_tough"))),
        Seat::rad(HeroId::ANTIMAGE).east(200),
        Seat::dire(HeroId::LINA).east(2000),
    ]);

    s.hero(ally).set_vitals(None, Some(0));
    s.hero(am_curio).use_neutral_on(ally).until_cast();
    s.advance(6.3.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "Curio rich caster Mana Draught (90 + 3.9%*1219 + 3.8 base = 141)",
        138..=145,
    ));
}
