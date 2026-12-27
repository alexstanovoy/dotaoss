//! What the client of a hero with a Spellslinger is told, read off live Dota 7.42a (build 7029)
//! with `GetStackCount` and `GetDuration`.

use dotaoss_proto::{AbilityId as Ab, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, item};

/// Live's `modifier_spellslinger_restore`, "Recovering mana from a cast spell", counts what is
/// left to come and runs for 8 s.
#[test]
#[ignore = "pv3 RED: no effect tells of the mana on its way: live shows 18 to come over 8 s after a spell of 90, dotaoss nothing"]
fn spellslinger_tells_of_the_mana_on_its_way() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(2)
            .learn(Ab::DRAGON_SLAVE, 1)
            .neutral(2, "item_spellslinger", Some(item("item_enhancement_alert"))),
        Seat::dire(HeroId::EARTHSHAKER).east(1000),
    ])
    .passive()
    .build();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(600))
        .until_cast();
    let after_cast = s.view(lina).mana;
    s.advance(500.ms());
    let told = s
        .view(lina)
        .effect_from(Inflictor::Item(item("item_spellslinger")));
    let told = told.map(|e| (e.stacks, e.ticks_total.map(|t| t.count())));
    s.advance(2.s());
    // Control: the first of the four parts has come.
    assert!(s.view(lina).mana > after_cast + 4);
    assert_eq!(told, Some((Some(18), Some(240))));
}
