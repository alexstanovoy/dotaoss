//! What the client is told about Largo: the reach of Catchy Lick with its L15L talent, the
//! visibility of his songs outside Amphibian Rhapsody, and the stat rows of his effects. Every
//! value below was read off live Dota 7.42a (build 7029).

use dotaoss_core::{Dec, Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Catchy Lick told reach omits L15L +100 range talent (live 7029: 800; dotaoss: 700)"]
fn catchy_lick_reach_includes_l15l_talent() {
    let (mut s, [largo]) =
        TestServer::arena([Seat::rad(HeroId::LARGO).level(15).learn(Ab::CATCHY_LICK, 4)]).build();
    let reach = |s: &TestServer| s.view(largo).ability(Ab::CATCHY_LICK).range();
    assert_eq!(reach(&s), Some(700));
    s.hero(largo).talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(800));
}

#[test]
fn largo_songs_are_hidden_outside_amphibian_rhapsody() {
    let (mut s, [largo, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(6)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 1),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let bar: Vec<Ab> = s
        .view(largo)
        .as_view()
        .abilities
        .iter()
        .filter(|a| a.visible())
        .map(|a| a.id)
        .collect();
    assert_eq!(
        bar,
        [
            Ab::CATCHY_LICK,
            Ab::FROGSTOMP,
            Ab::CROAK_OF_GENIUS,
            Ab::AMPHIBIAN_RHAPSODY,
        ]
    );
}

#[test]
#[ignore = "pv3 RED: Catchy Lick buff stat row truncates 6.25 HP/s with L10L to tenths (live 7029: 6.25; dotaoss: 6.20)"]
fn catchy_lick_buff_keeps_quarter_hp_regen_with_l10l() {
    // R1 Catchy Lick dispel regen is 2.5 HP/s; L10L (+150%) makes it 6.25 HP/s (`625` hundredths).
    let values = |_: &dotaoss_core::Lv, _: usize| Dec(6250);
    let row = effect_stat(Ef::LARGO_CATCHY_LICK_BUFF, &Laying::new(0, &values))
        .expect("Catchy Lick buff has a stat row");
    let regen = Fixed::from_ratio(row.delta.hp_regen_hundredths, 100) + row.hp_regen;
    assert_eq!(regen, Fixed::from_ratio(625, 100));
}

#[test]
#[ignore = "pv3 RED: Double Time slow resistance buff has no stat row (live 7029: 7000 bp / 70%; dotaoss: None)"]
fn double_time_slow_resist_has_a_stat_row() {
    let row = effect_stat(Ef::LARGO_DOUBLE_TIME_SLOWRES, &Laying::unbonused(0));
    assert_eq!(row.map(|s| s.slow_resist_bp), Some(7000));
}
