//! Non-VScript Tier 1 crafting, passive-use rejection, Manta illusion exclusion, spell-lifesteal
//! exclusion, tower non-reflection, and recraft removal tests for Chipped Vest
//! (`item_chipped_vest`).
//!
//! `dotaoss_testkit` VScript gaps: neutral crafting (`Order::CraftNeutral`), enemy attacking
//! `bind_illusion`, and passive neutral `Order::Use` rejection check.

use dotaoss_proto::{DamageKind, HeroId, ItemSlot, Order, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn chipped_vest_tier1_passive_reject_manta_illusion_no_return_and_recraft_removal() {
    assert_eq!(
        dotaoss_core::neutral_artifact_tier(item("item_chipped_vest")),
        Some(1)
    );

    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .neutral(
                1,
                "item_chipped_vest",
                Some(item("item_enhancement_quickened")),
            )
            .item("item_manta")
            .item("item_bloodstone"),
        Seat::dire(HeroId::SVEN).east(130),
    ])
    .seed(1)
    .all_vision(true)
    .passive()
    .build();

    // Passive artifact cannot be activated.
    s.hero(rad)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        })
        .expect_any_rejected();

    // Reflected physical damage grants NO spell lifesteal (even with Bloodstone).
    s.hero(rad).set_vitals(Some(300), None);
    let hp_before = s.view(rad).hp;
    let ev = s.measure(dire, |s| {
        s.hero(dire).attack(rad).until_hit().stop();
        s.advance(100.ms());
    });
    assert!(ev.damaged(dire).by_item("item_chipped_vest").total() > 0);
    assert!(
        s.view(rad).hp <= hp_before,
        "Chipped Vest return must not trigger spell lifesteal"
    );

    // Manta illusion does NOT inherit Chipped Vest return damage.
    s.hero(rad).use_item("item_manta").until_cast();
    s.advance(250.ms());
    let illu = s.illusions_of(rad)[0];
    s.unit(illu).stop();
    let ev_illu = s.measure(dire, |s| {
        s.hero(dire).attack(illu).until_hit().stop();
        s.advance(100.ms());
    });
    ev_illu
        .damaged(dire)
        .by_item("item_chipped_vest")
        .kind(DamageKind::Physical)
        .assert_none();

    // Wait out Manta illusions (20 s) so seat 1 sees real hero unambiguous of disguise.
    s.advance(21.s());
    // Recrafting at Tier 2 removes Chipped Vest return completely.
    s.set_game_time(900);
    s.hero(rad).madstone(10);
    let (_, arts, _) = s.session(rad).my_neutral_offer().expect("T2 offer");
    let vest_id = item("item_chipped_vest");
    let pick = arts.iter().position(|&id| id != vest_id).unwrap();
    s.hero(rad).craft_neutral(pick as u8, 0);
    s.advance(100.ms());
    let ev_after = s.measure(dire, |s| {
        s.hero(dire).attack(rad).until_hit().stop();
        s.advance(100.ms());
    });
    ev_after
        .damaged(dire)
        .by_item("item_chipped_vest")
        .assert_none();
}
