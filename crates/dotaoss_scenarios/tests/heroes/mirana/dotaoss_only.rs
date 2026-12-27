//! What the client is told of Mirana beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the end of the fade cuts the full length told of Moonlight Shadow, which its icon counts from: with 390 ticks left live Dota 7029 tells 540, dotaoss 495"]
fn moonlight_shadow_keeps_its_full_length_once_the_fade_is_over() {
    let (mut s, [mirana, axe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .level(18)
            .learn(Ab::MOONLIGHT_SHADOW, 3),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(mirana).cast(Ab::MOONLIGHT_SHADOW).until_cast();
    let clock = |s: &TestServer| {
        let shadow = s.view(mirana).effect(Ef::MOONLIGHT_SHADOW).unwrap();
        (
            shadow.ticks_left.unwrap().count(),
            shadow.ticks_total.unwrap().count(),
        )
    };
    s.advance(1.s());
    s.observe(mirana).invisible.assert_false();
    // Control: while it fades in.
    assert_eq!(clock(&s), (510, 540));
    s.advance(4.s());
    s.observe(mirana).invisible.assert_true();
    s.observe(axe).alive.assert_true();
    assert_eq!(clock(&s), (390, 540));
}

#[test]
#[ignore = "pv3 RED: Starstorm primary and secondary star drops emit no EventKind::Landed events at struck victim locations (expected 3 Landed events for 2 primary + 1 secondary strike; dotaoss: 0)"]
fn mirana_starstorm_tells_landed_events_for_primary_and_secondary_strikes() {
    use dotaoss_proto::{EventKind, Inflictor, ItemId};

    let (mut s, [mirana, near_foe, mid_foe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).level(10).learn(Ab::STARFALL, 4),
        Seat::dire(HeroId::AXE)
            .east(250)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(450)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let near_pos = s.view(near_foe).pos;
    let mid_pos = s.view(mid_foe).pos;

    let start = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    s.advance(1.7.s());

    // Positive control: both targets took Starstorm damage (near_foe primary+secondary, mid_foe primary).
    assert!(s.events_for(mirana).since(start).damaged(near_foe).total() > 350);
    assert!(s.events_for(mirana).since(start).damaged(mid_foe).total() > 200);

    let star = Inflictor::Ability(Ab::STARFALL);
    let landed: Vec<_> = s
        .events_for(mirana)
        .since(start)
        .raw()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Landed { inflictor, at, .. } if inflictor == star => Some(at),
            _ => None,
        })
        .collect();
    assert_eq!(
        landed.len(),
        3,
        "expected 2 primary + 1 secondary Starstorm Landed events, got {landed:?}"
    );
    assert_eq!(landed.iter().filter(|&&at| at == near_pos).count(), 2);
    assert_eq!(landed.iter().filter(|&&at| at == mid_pos).count(), 1);
}
