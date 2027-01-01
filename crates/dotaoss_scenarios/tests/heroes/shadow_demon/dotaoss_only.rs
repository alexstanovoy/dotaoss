//! What a client is told of Shadow Demon (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetName`,
//! `GetStackCount` and `GetDuration` of its modifiers.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::against_lion;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, effect};

/// The rows one effect takes in the buff bar: the count and the full length each shows.
fn told_rows(
    s: &TestServer,
    bearer: SeatHandle,
    key: &str,
) -> Vec<(Option<u32>, Option<Duration>)> {
    let view = s.view(bearer);
    let id = effect(key);
    let length = view.effect_duration(id);
    let rows = view.effects.iter().filter(|row| row.id == id);
    rows.map(|row| (row.stacks, length)).collect()
}

#[test]
fn demonic_purge_is_told_with_its_length() {
    // Live, `modifier_shadow_demon_purge_slow`: GetDuration 5.0. dotaoss tells a row without a
    // clock, as of an effect that never ends.
    let (mut s, [demon, lion]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(18)
            .learn(Ab::DEMONIC_PURGE, 3),
        Seat::dire(HeroId::LION).east(500).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    let purge = "modifier_shadow_demon_purge_slow";
    s.hero(demon).cast_on(Ab::DEMONIC_PURGE, lion).until_cast();
    assert_eq!(told_rows(&s, lion, purge), [(None, Some(5.s()))]);
    // Control: it does end, after those five seconds.
    s.advance(5200.ms());
    assert_eq!(told_rows(&s, lion, purge), []);
}

#[test]
fn disseminate_told_reach_grows_with_its_rank() {
    // Live, `shadow_demon_disseminate`: 700 / 775 / 850 / 925. dotaoss casts it that far and tells 700 at every rank.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON).level(18),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let told = [(); 4].map(|()| {
        s.hero(hero).learn(Ab::DISSEMINATE, 1);
        s.advance(100.ms());
        s.view(hero).ability(Ab::DISSEMINATE).range()
    });
    assert_eq!(told, [700, 775, 850, 925].map(Some));
}

#[test]
fn demonic_cleanse_is_hidden_until_shadow_demon_holds_a_shard() {
    // Live Dota 7029: without Aghanim's Shard, `shadow_demon_demonic_cleanse` is hidden
    // (`IsHidden() == true`); once Shard is acquired, it becomes visible (`IsHidden() == false`).
    let (mut s, [sd, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(18)
            .learn(Ab::DEMONIC_PURGE, 3),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    s.advance(100.ms());
    let cleanse_visible = |s: &TestServer| {
        s.view(sd)
            .visible_abilities()
            .any(|a| a.id == Ab::DEMONIC_CLEANSE)
    };
    assert!(
        !cleanse_visible(&s),
        "Demonic Cleanse should be hidden before Aghanim's Shard"
    );
    // Control: after acquiring Shard, Demonic Cleanse is visible in both engines.
    s.hero(sd).shard();
    s.advance(100.ms());
    assert!(cleanse_visible(&s));
}

#[test]
fn demonic_cleanse_is_told_with_its_five_second_duration_and_live_name() {
    // Live Dota 7029: casting Demonic Cleanse on an ally applies `modifier_shadow_demon_purge_slow`
    // with `GetDuration() == 5.0`, whereas dotaoss emits `modifier_shadow_demon_demonic_cleanse`
    // with no duration clock.
    let (mut s, [sd, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(18)
            .learn(Ab::DEMONIC_PURGE, 3)
            .shard(),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(sd).cast_on(Ab::DEMONIC_CLEANSE, ally).until_cast();
    let live_name = "modifier_shadow_demon_purge_slow";
    assert_eq!(told_rows(&s, ally, live_name), [(None, Some(5.s()))]);
    // Control: it expires after those five seconds.
    s.advance(5200.ms());
    assert_eq!(told_rows(&s, ally, live_name), []);
}

/// Every image of Shadow Demon menaces whom it strikes, one of Manta Style as well as one of
/// Disruption.
#[test]
#[ignore = "pv3 RED: a Manta image of Shadow Demon lays Menace (live a stack for each of its hits; dotaoss none)"]
fn menace_is_laid_by_a_manta_image_of_shadow_demon() {
    let hero = Seat::rad(HeroId::SHADOW_DEMON)
        .level(20)
        .item(ItemId::MANTA)
        .disarmed();
    let (mut s, [demon, foe]) = against_lion(hero, &[]);
    let images = s.spawn_manta_illusions(demon);
    s.unit(images[0]).attack(foe).until_hit_on(foe);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_MENACE)
        .assert_true();
}
