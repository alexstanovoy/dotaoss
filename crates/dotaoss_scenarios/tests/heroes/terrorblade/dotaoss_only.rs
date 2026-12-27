//! What the client is told about Terrorblade: ability reach with cast range bonuses,
//! Metamorphosis bonus damage stat row, and Dark Unity illusion modifier key.
//! Every expected value below was read off live Dota 7029 (`GetEffectiveCastRange`,
//! `FindAllModifiers`).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Sunder's told reach leaves out the holder's cast range bonuses: live 675 \
            with an Aether Lens, Rust 475"]
fn terrorblade_sunder_reach_includes_an_aether_lens() {
    let (mut s, [tb]) =
        TestServer::arena([Seat::rad(HeroId::TERRORBLADE).level(6).learn(Ab::SUNDER, 1)]).build();
    let reach = |s: &TestServer| s.view(tb).ability(Ab::SUNDER).range();
    // Control: bare Sunder reach is 475.
    assert_eq!(reach(&s), Some(475));
    s.hero(tb).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(675));
}

#[test]
#[ignore = "pv3 RED: Metamorphosis effect_stat omits its +20/+40/+60/+80 bonus attack damage: \
            at rank 4 live 80, Rust 0"]
fn terrorblade_metamorphosis_stat_row_includes_its_bonus_damage() {
    // Live Dota 7029 Metamorphosis grants +20 / +40 / +60 / +80 bonus damage in addition to
    // +450 attack range.
    let laying = Laying::unbonused(3);
    let stat = effect_stat(Ef::METAMORPHOSIS, &laying).expect("Metamorphosis has a stat row");
    // Control: attack range is present.
    assert_eq!(stat.delta.attack_range, 450);
    assert_eq!(stat.delta.damage, 80);
}
