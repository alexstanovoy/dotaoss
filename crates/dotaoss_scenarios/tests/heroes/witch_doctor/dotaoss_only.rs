//! What Witch Doctor's client is told, read off live Dota 7.42a (build 7029) with `GetAbilityByIndex` +
//! `IsHidden`.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// The script marks the innate `DOTA_ABILITY_BEHAVIOR_INNATE_UI` and does not hide it, like Smoldering
/// Resin, Dragon Blood or Galvanized, which the view tells as shown. Where the HUD then draws it, among
/// the buttons or in the badge of the innate, is the client's business.
#[test]
#[ignore = "pv3 RED: Gris-Gris is told as hidden: live's IsHidden is false for five slots, dotaoss shows the four without it"]
fn gris_gris_is_not_told_as_a_hidden_slot() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    let bar: Vec<Ab> = s
        .view(hero)
        .as_view()
        .abilities
        .iter()
        .filter(|a| a.visible())
        .map(|a| a.id)
        .collect();
    assert_eq!(
        bar,
        [
            Ab::PARALYZING_CASK,
            Ab::VOODOO_RESTORATION,
            Ab::MALEDICT,
            Ab::GRIS_GRIS,
            Ab::DEATH_WARD
        ]
    );
}

/// Live Dota 7.42a (`build 7029`): Voodoo Switcheroo lays `modifier_witch_doctor_voodoo_switcheroo`
/// (with underscore after `witch`), not `modifier_witchdoctor_voodoo_switcheroo`.
#[test]
#[ignore = "pv3 RED: Voodoo Switcheroo modifier key omits underscore: live shows modifier_witch_doctor_voodoo_switcheroo, dotaoss modifier_witchdoctor_voodoo_switcheroo"]
fn voodoo_switcheroo_wears_its_dota_modifier_name() {
    let (mut s, [wd, _]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(6)
            .learn(Ab::DEATH_WARD, 1)
            .shard(),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .build();
    s.hero(wd).cast(Ab::VOODOO_SWITCHEROO).until_cast();
    s.advance(400.ms());
    let view = s.view(wd);
    // Control: Witch Doctor is invulnerable inside Switcheroo.
    assert!(view.is_invulnerable());
    assert!(
        view.effects
            .iter()
            .any(|row| row.id.key() == Some("modifier_witch_doctor_voodoo_switcheroo")),
        "expected modifier_witch_doctor_voodoo_switcheroo, got {:?}",
        view.effects
            .iter()
            .filter_map(|row| row.id.key())
            .collect::<Vec<_>>()
    );
}

/// Live Dota 7.42a (`build 7029`): Paralyzing Cask reports `GetEffectiveCastRange` 600 bare and
/// 800 with an Aether Lens.
#[test]
#[ignore = "pv3 RED: Paralyzing Cask told reach omits Aether Lens cast range bonus: live 800 with Aether Lens, dotaoss 600"]
fn paralyzing_cask_reach_includes_an_aether_lens() {
    let (mut s, [wd, _]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(6)
            .learn(Ab::PARALYZING_CASK, 1),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .build();
    assert_eq!(s.view(wd).ability(Ab::PARALYZING_CASK).range(), Some(600));
    s.hero(wd).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(wd).ability(Ab::PARALYZING_CASK).range(), Some(800));
}
