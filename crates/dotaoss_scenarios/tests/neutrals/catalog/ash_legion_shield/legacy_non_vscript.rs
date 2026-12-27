//! Non-VScript Tier 1 crafting, owned-creep Reach::PlayerCombatants, and recraft removal tests
//! for Ash Legion Shield (`item_ash_legion_shield`).
//!
//! `dotaoss_testkit` VScript gaps: neutral crafting (`Order::CraftNeutral` / Madstone),
//! dominated neutral creep ownership, and unsellable neutral item metadata.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{DamageKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn ash_legion_shield_tier1_metadata_owned_creep_barrier_and_recraft_removal() {
    assert_eq!(
        dotaoss_core::neutral_artifact_tier(item("item_ash_legion_shield")),
        Some(1)
    );

    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(
            1,
            "item_ash_legion_shield",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::dire(HeroId::LINA).east(1500),
    ])
    .seed(1)
    .passive()
    .build();

    // Dominated neutral creep (player-controlled unit) within 800 u receives physical barrier.
    let creep = s.dominate_neutral(rad, NeutralKind::Kobold, arena_east(150));
    let hp0 = s.unit_view(creep).hp;
    s.hero(rad).use_neutral().until_cast();
    s.hero(dire).damage_on(creep, 100, DamageKind::Physical);
    assert_eq!(s.unit_view(creep).hp, hp0);

    // Recrafting at Tier 2 (15:00, 10 Madstone) replaces Ash Legion Shield.
    s.set_game_time(900);
    s.hero(rad).madstone(10);
    let (_, arts, _) = s.session(rad).my_neutral_offer().expect("T2 offer");
    let ash_id = item("item_ash_legion_shield");
    let pick = arts.iter().position(|&id| id != ash_id).unwrap();
    s.hero(rad).craft_neutral(pick as u8, 0);
    s.advance(100.ms());
    assert_ne!(s.view(rad).neutral.unwrap().artifact, Some(ash_id));
}
