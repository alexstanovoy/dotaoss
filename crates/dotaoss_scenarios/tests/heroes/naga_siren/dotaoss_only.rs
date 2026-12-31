//! What a player sees of Naga Siren's passives. The expected counts were read off
//! `GetStackCount` on Dota 7.42a build 7029.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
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

#[test]
fn mirror_image_split_wears_the_name_of_dota() {
    let (mut s, [naga, _]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(18)
            .learn(Ab::MIRROR_IMAGE, 4),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.advance(150.ms());
    assert!(s.view(naga).is_invulnerable());
    let keys: Vec<_> = s
        .view(naga)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("mirror_image"))
        .collect();
    assert_eq!(keys, ["modifier_naga_siren_mirror_image"]);
}

#[test]
fn ensnare_and_song_told_reaches_include_rank_scepter_and_aether_lens() {
    let (mut s, [naga, _]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(18)
            .skills(&[(Ab::ENSNARE, 1), (Ab::SONG_OF_THE_SIREN, 1)]),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .with_spectator()
    .build();
    assert_eq!(s.view(naga).ability(Ab::ENSNARE).range(), Some(500));
    assert_eq!(
        s.view(naga).ability(Ab::SONG_OF_THE_SIREN).range(),
        Some(900)
    );

    // `ActorCmd::learn` adds delta ranks: from rank 1 -> +3 reaches rank 4, +2 reaches rank 3.
    s.hero(naga)
        .learn(Ab::ENSNARE, 3)
        .learn(Ab::SONG_OF_THE_SIREN, 2);
    s.advance(100.ms());
    assert_eq!(s.view(naga).ability(Ab::ENSNARE).range(), Some(575));
    assert_eq!(
        s.view(naga).ability(Ab::SONG_OF_THE_SIREN).range(),
        Some(1400)
    );

    s.hero(naga).item("item_ultimate_scepter");
    s.advance(100.ms());
    assert_eq!(s.view(naga).ability(Ab::ENSNARE).range(), Some(862));

    s.hero(naga).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(naga).ability(Ab::ENSNARE).range(), Some(1062));
}

#[test]
fn eelskin_effect_has_the_evasion_row_its_tooltip_prints() {
    let laying = dotaoss_core::Laying::unbonused(0).with_stacks(1);
    let evasion =
        dotaoss_core::effect_stat(Ef::NAGA_EELSKIN, &laying).map(|st| st.delta.evasion_pct);
    assert_eq!(evasion, Some(5));
}

/// Every Naga nearby adds 5% and a tenth a level. The row counts them all, tenths too, not
/// the whole percent of one share.
#[test]
#[ignore = "pv3 RED: Eelskin's row shows the evasion in effect (26% for four Nagas at level 16; dotaoss prints 24%)"]
fn eelskin_tooltip_counts_the_tenths_each_naga_adds() {
    let level = 16;
    let (mut s, [naga, _]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(level)
            .learn(Ab::MIRROR_IMAGE, 4),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.advance(1.s());
    assert_eq!(s.view(naga).effect_stacks(Ef::NAGA_EELSKIN), Some(4));
    let given = s.view(naga).evasion.mul_ratio(100, 1).to_int();
    assert_eq!(given, 26);

    let values =
        |value: &dotaoss_core::Lv, rank: usize| value.held_at_hero_level(rank, level, |_| false);
    let laying = dotaoss_core::Laying::new(0, &values).with_stacks(4);
    let printed = dotaoss_core::effect_stat(Ef::NAGA_EELSKIN, &laying)
        .map(|row| i32::from(row.delta.evasion_pct));
    assert_eq!(printed, Some(given));
}
