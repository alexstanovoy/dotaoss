//! Legacy Terrorblade tests that genuinely require non-VScript-exportable harness features:
//! `.with_fog()`, `.with_spectator()`, `.with_replay_parity()`, `Order::Move` rejection
//! (`RejectReason::NotYourUnit`), enemy `view_of()` snapshot inspection, and `Cheat::ResetHero`.

use dotaoss_proto::{Order, RejectReason};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::TERRORBLADE)
}

#[test]
fn reflection_has_no_player_authority_or_shared_vision_and_shows_only_its_own_sheet() {
    let (mut s, [hero, foe]) =
        TestServer::arena([me().level(7).learn(Ab::REFLECTION, 4), pudge_at(350)])
            .with_fog()
            .with_spectator()
            .passive()
            .build();
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::REFLECTION, foe_pos)
        .until_effect(foe, Ef::REFLECTION_SLOW);
    let refl = s.wait_spawn(hero, "Reflection illusion", |u| {
        u.is_illusion && u.hero == Some(Hero::PUDGE)
    });
    s.wait_effect(refl, Ef::DARK_UNITY);

    // Neither player can manually command the Reflection illusion.
    s.unit(refl)
        .try_order(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        })
        .expect_rejected(RejectReason::NotYourUnit);

    // Move TB far away: Reflection grants zero vision to Radiant and exposes only its own sheet to Dire.
    s.hero(hero).at(arena_east(-3500));
    assert!(s.entity_of(foe, hero).is_none() && s.entity_of(hero, foe).is_none());
    let dire_view = s.view_of(foe);
    let copy = dire_view
        .units
        .iter()
        .find(|u| u.is_illusion && u.hero == Some(Hero::PUDGE))
        .expect("Dire sees Reflection copy");
    assert_eq!(
        (copy.owner, copy.level, copy.vision_radius()),
        (None, 1, None)
    );
    assert!(copy.effects.iter().any(|e| e.id == Ef::ILLUSION));
    let full = s.full_view();
    let full_copy = full
        .units
        .iter()
        .find(|u| u.is_illusion && u.hero == Some(Hero::PUDGE))
        .unwrap();
    assert_eq!(full_copy.vision_radius(), Some(Fixed::ZERO));
}

#[test]
fn conjure_image_is_identified_as_an_illusion_in_enemy_snapshots() {
    let (mut s, [hero, foe]) = duel(me().learn(Ab::CONJURE_IMAGE, 1), pudge_at(400));
    s.hero(hero).cast(Ab::CONJURE_IMAGE).until_cast();
    s.wait_until(1.s(), "Conjure Image visible to Dire", |s| {
        s.view_of(foe)
            .units()
            .any(|u| u.is_illusion && u.has_effect(Ef::ILLUSION))
    });
}

#[test]
fn enemy_terrorblade_seat_hero_handle_with_a_conjure_image_matches_live_and_team_replay() {
    let (mut s, [axe, tb]) = TestServer::arena([
        Seat::rad(Hero::AXE),
        dire(Hero::TERRORBLADE, 400).level(12).max_abilities(),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    s.hero(tb)
        .face_toward(axe)
        .cast(Ab::CONJURE_IMAGE)
        .until_cast();
    s.wait_until(1.s(), "Axe sees 2 Terrorblades", |s| {
        s.view_of(axe).units_of_hero(Hero::TERRORBLADE).count() == 2
    });
    assert!(s.view_of(axe).seat_player(tb).unwrap().unit.is_none());
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        v.seat_player(tb).unwrap().unit.is_some()
    });
}

#[test]
fn terrorblade_reset_hero_cleans_up_illusions_and_terror_waves() {
    let (mut s, [hero, foe]) = duel(
        me().level(25)
            .skills(&[(Ab::CONJURE_IMAGE, 4), (Ab::REFLECTION, 4)])
            .scepter(),
        pudge_at(400),
    );
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast(Ab::CONJURE_IMAGE)
        .until_cast()
        .cast_on(Ab::REFLECTION, foe_pos)
        .until_cast()
        .cast(Ab::TERROR_WAVE)
        .until_cast()
        .reset_hero();
    assert_eq!(
        s.view(hero).allied_illusions_of(Hero::TERRORBLADE).count(),
        0
    );
    assert_eq!(s.view(hero).allied_illusions_of(Hero::PUDGE).count(), 0);
}

#[test]
fn metamorphosis_self_buff_transform_delay_and_demon_zeal_lock_non_vscript() {
    // Headless `vscript_oracle` spawns heroes via `CreateUnitByName` with a `UTIL_Remove`'d bot
    // player (`AssignedHero == nil`), so Dota's self-aura filter skips `rad_0` on Metamorphosis
    // and Demon Zeal (while buffing illusions). Keep the full hero-self Metamorphosis / Demon Zeal /
    // Terror Wave meta-preservation contract covered here in `dotaoss`!
    let (mut s, [hero, _foe]) = duel(
        me().level(7)
            .skills(&[(Ab::CONJURE_IMAGE, 4), (Ab::METAMORPHOSIS, 4)])
            .shard()
            .scepter(),
        pudge_at(650),
    );
    let (ms0, as0, dmg0) = (
        s.view(hero).move_speed,
        s.view(hero).attack_speed,
        s.view(hero).attack_damage_min,
    );
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(150));

    // Demon Zeal grants TB +60 MS and +90 AS, then Metamorphosis removes & locks Demon Zeal.
    s.hero(hero)
        .cast(Ab::DEMON_ZEAL)
        .until_effect(hero, Ef::DEMON_ZEAL);
    assert_eq!(s.view(hero).move_speed, ms0 + Fixed::from_int(60));
    assert_eq!(s.view(hero).attack_speed, as0 + Fixed::from_int(90));

    s.hero(hero)
        .cast(Ab::METAMORPHOSIS)
        .until_effect(hero, Ef::METAMORPHOSIS);
    s.expect_no_effect(hero, Ef::DEMON_ZEAL);
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(600));
    assert_eq!(s.view(hero).attack_damage_min, dmg0 + 80);

    // Demon Zeal is disabled during Metamorphosis.
    s.hero(hero).refresh_hero(true, true);
    s.hero(hero)
        .try_cast(Ab::DEMON_ZEAL)
        .expect_rejected(RejectReason::Disabled);

    // Terror Wave during Metamorphosis preserves the longer remaining Metamorphosis duration.
    s.hero(hero).cast(Ab::TERROR_WAVE).until_cast();
    assert!(s.view(hero).effect_remaining(Ef::METAMORPHOSIS).unwrap() > 45.s());
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(600));
}
