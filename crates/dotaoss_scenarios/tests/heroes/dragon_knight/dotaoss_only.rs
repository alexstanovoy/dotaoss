//! What the client is told about Dragon Knight: his ability bar, the reach of his casts, and
//! his Black Dragon form row. Every live value below was read off Dota 7.42a (`build 7029`) with
//! `GetAbilityByIndex` + `IsHidden`, `GetEffectiveCastRange`, and `FindAllModifiers`.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// Visible ability slots on Dragon Knight's bar, left to right.
fn bar(s: &TestServer, dk: dotaoss_testkit::SeatHandle) -> Vec<Ab> {
    s.view(dk)
        .as_view()
        .abilities
        .iter()
        .filter(|a| a.visible())
        .map(|a| a.id)
        .collect()
}

/// Live Dota 7.42a (`build 7029`): `dragon_knight_fireball` is `IsHidden() == true` before
/// Aghanim's Shard (5 visible buttons) and `IsHidden() == false` once Shard is acquired (6 buttons).
#[test]
fn fireball_is_hidden_on_the_bar_before_shard() {
    let (mut s, [dk, _]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(6)
            .learn(Ab::BREATHE_FIRE, 1)
            .learn(Ab::DRAGON_TAIL, 1)
            .learn(Ab::WYRMS_WRATH, 1)
            .learn(Ab::ELDER_DRAGON_FORM, 1),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    assert_eq!(
        bar(&s, dk),
        [
            Ab::BREATHE_FIRE,
            Ab::DRAGON_TAIL,
            Ab::WYRMS_WRATH,
            Ab::DRAGON_BLOOD,
            Ab::ELDER_DRAGON_FORM,
        ]
    );
    s.hero(dk).shard();
    s.advance(100.ms());
    assert_eq!(
        bar(&s, dk),
        [
            Ab::BREATHE_FIRE,
            Ab::DRAGON_TAIL,
            Ab::WYRMS_WRATH,
            Ab::FIREBALL,
            Ab::DRAGON_BLOOD,
            Ab::ELDER_DRAGON_FORM,
        ]
    );
}

/// Live Dota 7.42a (`build 7029`): `dragon_knight_breathe_fire` reports `GetEffectiveCastRange`
/// `1000` bare, `1200` with Aether Lens, and `1550` with Aether Lens + Elder Dragon Form (`+350`).
#[test]
#[ignore = "pv3 RED: Breathe Fire told reach omits Aether Lens and Elder Dragon Form bonuses: live 1000 / 1200 / 1550, dotaoss 1000 / 1000 / 1000"]
fn breathe_fire_reach_includes_aether_lens_and_elder_dragon_form() {
    let (mut s, [dk, _]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .learn(Ab::BREATHE_FIRE, 4)
            .learn(Ab::ELDER_DRAGON_FORM, 3),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    assert_eq!(s.view(dk).ability(Ab::BREATHE_FIRE).range(), Some(1000));
    s.hero(dk).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(dk).ability(Ab::BREATHE_FIRE).range(), Some(1200));
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.advance(100.ms());
    assert_eq!(s.view(dk).ability(Ab::BREATHE_FIRE).range(), Some(1550));
}

/// Live Dota 7.42a (`build 7029`): casting Elder Dragon Form with Aghanim's Scepter lays
/// `modifier_dragon_knight_black_dragon_tooltip` (60 s) alongside `modifier_dragon_knight_dragon_form`.
#[test]
#[ignore = "pv3 RED: Black Dragon Scepter form omits modifier_dragon_knight_black_dragon_tooltip: live shows both dragon_form and black_dragon_tooltip (60 s), dotaoss shows only dragon_form"]
fn black_dragon_scepter_shows_its_tooltip_modifier() {
    let (mut s, [dk, _]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .learn(Ab::ELDER_DRAGON_FORM, 3)
            .scepter(),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.advance(100.ms());
    let view = s.view(dk);
    // Control: the primary Elder Dragon Form modifier is active and slot level is 4.
    assert!(
        view.effects
            .iter()
            .any(|row| row.id.key() == Some("modifier_dragon_knight_dragon_form")),
        "Elder Dragon Form modifier is active"
    );
    assert_eq!(view.ability(Ab::ELDER_DRAGON_FORM).level, Some(4));
    assert!(
        view.effects
            .iter()
            .any(|row| row.id.key() == Some("modifier_dragon_knight_black_dragon_tooltip")),
        "Black Dragon tooltip modifier should be reported, got {:?}",
        view.effects
            .iter()
            .filter_map(|row| row.id.key())
            .collect::<Vec<_>>()
    );
}
