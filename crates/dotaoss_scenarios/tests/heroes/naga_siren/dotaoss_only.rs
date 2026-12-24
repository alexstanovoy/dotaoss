//! What a player sees of Naga Siren's passives. The expected counts were read off
//! `GetStackCount` on Dota 7.42a build 7029.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Inflictor};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the icon of Eelskin has no count, where Dota's shows how many Nagas are near (live act 1 and 4; dotaoss None and None)"]
fn eelskin_icon_counts_the_nagas_near() {
    let (mut s, [naga, _]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(20)
            .learn(Ab::MIRROR_IMAGE, 4),
        Seat::dire(HeroId::AXE).east(1500).level(20),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let alone = s.view(naga).effect_stacks(Ef::NAGA_EELSKIN);
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.advance(1.s());
    // Control: the three illusions are there and Eelskin counts them in its evasion.
    assert_eq!(s.view_of(naga).units_of_hero(HeroId::NAGA_SIREN).count(), 4);
    let near = s.view(naga).effect_stacks(Ef::NAGA_EELSKIN);
    assert_eq!([alone, near], [Some(1), Some(4)]);
}

#[test]
#[ignore = "pv3 RED: nothing shows how many hits Rip Tide has counted, where Dota's icon counts them (live act 1 and 2; dotaoss None and None)"]
fn rip_tide_shows_the_hits_it_has_counted() {
    // Dota 7029: `modifier_naga_riptide_counter`, "Rip Tide attack counter", on Naga Siren.
    let (mut s, [naga, foe]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(20)
            .learn(Ab::RIP_TIDE, 4),
        Seat::dire(HeroId::AXE).east(150).level(20),
    ])
    .passive()
    .build();
    let start = s.checkpoint();
    let counted = |s: &TestServer| {
        let shown = s
            .view(naga)
            .effect_from(Inflictor::Ability(Ab::RIP_TIDE))
            .and_then(|effect| effect.stacks);
        let hits = s.events_for(naga).since(start).damaged(foe).amounts().len();
        (hits, shown)
    };
    s.hero(naga).attack(foe).until_hit();
    let first = counted(&s);
    s.hero(naga).attack(foe).until_hit();
    assert_eq!([first, counted(&s)], [(1, Some(1)), (2, Some(2))]);
}
