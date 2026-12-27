//! Non-VScript Tier 4 crafting, Dormant Curio duration scaling (65 s -> 84.5 s), Warrior
//! 1000 u True Sight radius, and Break interaction tests for Book of the Dead (`item_demonicon`).
//!
//! `dotaoss_testkit` VScript gaps: Dormant Curio `curio_boost` setup, `true_sight_radius`
//! property read, and Tier 4 neutral crafting metadata.

use dotaoss_proto::{DamageKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn demonicon_tier4_curio_84_5s_duration_warrior_true_sight_and_break_disables_last_will() {
    assert_eq!(
        dotaoss_core::neutral_artifact_tier(item("item_demonicon")),
        Some(4)
    );

    // 1) Dormant Curio (+30% potency): summon_duration scales 65 s -> 84.5 s!
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral_curio(
            4,
            "item_demonicon",
            Some(item("item_enhancement_vampiric")),
        ),
        Seat::dire(HeroId::LION).east(250).item("item_dagon_5"),
    ])
    .seed(1)
    .passive()
    .build();

    s.hero(rad).use_neutral().until_cast();
    let w0 = s.summoned_by_template(rad, "npc_dota_necronomicon_warrior_3", 0);
    let w1 = s.summoned_by_template(rad, "npc_dota_necronomicon_warrior_3", 1);
    assert_eq!(
        s.unit_view(w0).true_sight_radius().map(|r| r.to_int()),
        Some(1000)
    );

    // Break on Warrior disables Last Will magical damage when killed!
    s.unit(w0).set_vitals(Some(200), None);
    s.unit(w0).break_passives(3.s());
    let ev = s.measure(foe, |s| {
        s.hero(foe)
            .use_item_on("item_dagon_5", w0)
            .until_death_of(w0);
        s.advance(100.ms());
    });
    ev.damaged(foe).kind(DamageKind::Magical).assert_none();

    // Curio 84.5 s summon duration: w1 still alive at 75 s, dead by 86 s!
    s.advance(75.s());
    assert!(s.try_unit_view(w1).is_some_and(|u| u.hp > 0));
    s.advance(11.s());
    assert!(s.try_unit_view(w1).is_none_or(|u| u.hp <= 0));
}
