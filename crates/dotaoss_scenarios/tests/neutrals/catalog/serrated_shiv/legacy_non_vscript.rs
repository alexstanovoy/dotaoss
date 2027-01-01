//! Non-VScript shop-rejection, passive-slot, and Dormant Curio `13%` scaling tests for Serrated
//! Shiv (`item_serrated_shiv`). (`Seat::neutral_curio` is not currently exported by
//! `dotaoss_testkit`.) Live 7029 reports the proc with no inflictor, so the item attribution is
//! pinned by the oracle RED `serrated_shiv_proc_damage_is_reported_as_attack_damage`, not here.

use dotaoss_proto::{AbilityId, EffectId, HeroId, Order, RejectReason, Target};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_scenarios::helpers::try_use_neutral;
use dotaoss_testkit::{Interval, TestServer, item};

#[test]
fn serrated_shiv_unpurchasable_passive_neutral_slot_only() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(10_000);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_serrated_shiv"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    s.hero(hero)
        .equip_neutral(3, item("item_serrated_shiv"), None, false);
    try_use_neutral(&mut s, hero, Target::None).expect_rejected(RejectReason::NotCastable);
}

#[test]
fn serrated_shiv_dormant_curio_scales_current_hp_damage() {
    // Windranger L7 + 3x Heart (~3260 HP, armor ~5.43 -> phys factor ~0.754):
    // Curio Serrated Shiv (13% current HP = ~424 * 0.754 = ~320) + attack (~40) = ~360 total!
    let (mut s, [lina_curio, wr]) = arena_facing([
        Seat::rad(HeroId::LINA)
            .item("item_hyperstone")
            .neutral_curio(3, "item_serrated_shiv", None)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(300)
            .level(7)
            .learn(AbilityId::WINDRUN, 4)
            .items(["item_heart", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ]);

    s.hero(wr)
        .cast(AbilityId::WINDRUN)
        .until_effect(wr, EffectId::WINDRUN);
    let m = s.checkpoint();
    s.hero(lina_curio).attack(wr);
    s.wait_for_damage_on(lina_curio, wr, 8.s());
    s.hero(lina_curio).stop();
    s.advance(100.ms());
    s.observe_damage_since(m, wr)
        .total()
        .assert_in(Interval::data(
            "Curio Serrated Shiv True Strike proc (attack + 13% current HP phys)",
            315..=375,
        ));
}

/// Serrated Shiv on an image takes the whole tenth of its target's health: Item Potency lowers its
/// chance alone. The images deal 15 a blow of their own, so the strongest blow is a proc.
#[test]
#[ignore = "pv3 RED: an image's Serrated Shiv takes a third of its share of health"]
fn serrated_shiv_of_an_image_takes_its_whole_share_of_health() {
    let (mut s, [maiden, foe]) = duel(
        Seat::rad(Hero::CRYSTAL_MAIDEN)
            .neutral(3, "item_serrated_shiv", None)
            .items([
                "item_manta",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ]),
        dire(Hero::LINA, 400).level(30).items([Item::HEART; 4]),
    );
    s.hero(maiden).use_item(Item::MANTA).until_cast();
    s.hero(maiden).disarm_self(30.s());
    s.advance(200.ms());
    for image in [s.illusion(maiden, 0), s.illusion(maiden, 1)] {
        s.unit(image).attack(foe);
    }
    let blows = s
        .measure(maiden, |s| s.advance(18.s()))
        .damaged(foe)
        .amounts();
    let strongest = blows.iter().copied().max().unwrap_or(0);
    assert!(
        strongest > 200,
        "a tenth of 5200 health less her armor is 265, a third of it 88: {blows:?}"
    );
}
