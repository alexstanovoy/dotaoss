//! What the client is told about Prophet's Pendulum (`item_prophets_pendulum`), read off live
//! Dota 7.42a (`build 7029`) with `FindAllModifiers` and `GetStackCount`.

use dotaoss_proto::{DamageKind, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

/// Live Dota 7.42a (`build 7029`): after taking 300 Pure damage, Prophet's Pendulum displays
/// `modifier_item_prophets_pendulum` with stack count `90` (the 30% delayed debt remaining).
#[test]
#[ignore = "pv3 RED: Prophet's Pendulum emits no modifier row for its delayed damage debt: live shows modifier_item_prophets_pendulum(st=90) after 300 damage, dotaoss shows None"]
fn prophets_pendulum_tells_its_delayed_debt_on_a_modifier_row() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .neutral(3, "item_prophets_pendulum", None),
        Seat::dire(HeroId::LION).east(1000),
    ])
    .passive()
    .build();
    let hp0 = s.view(axe).hp;
    s.hero(foe).hit(axe, 300, DamageKind::Pure);
    s.advance(400.ms());
    // Control: 30% of 300 was delayed (immediate drop ~210, not 300).
    let immediate_drop = hp0 - s.view(axe).hp;
    assert!(
        (200..=220).contains(&immediate_drop),
        "expected ~210 immediate HP drop, got {immediate_drop}"
    );
    let told = s
        .view(axe)
        .effect_from(Inflictor::Item(item("item_prophets_pendulum")))
        .or_else(|| {
            s.view(axe)
                .effects
                .iter()
                .find(|row| row.id.key() == Some("modifier_item_prophets_pendulum"))
                .copied()
        });
    assert_eq!(told.and_then(|row| row.stacks), Some(90));
}
