//! What the client is told about Tiny: his ability bar visibility/order and Toss reach.
//! Read through `.view()`, matching live Dota 7.42a (`build 7029`: `GetAbilityByIndex`,
//! `IsHidden`, `GetEffectiveCastRange`).

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn tiny_insurmountable_is_hidden_from_the_bar() {
    // Live Dota 7029 (`GetAbilityByIndex` + `IsHidden`):
    // 0: tiny_avalanche (visible), 1: tiny_toss (visible), 2: tiny_tree_grab (visible),
    // 3: tiny_tree_channel (hidden), 4: tiny_insurmountable (hidden, FORCE_NO_INNATE_UI),
    // 5: tiny_grow (visible), 6: tiny_toss_tree (hidden).
    let (s, [tiny, _]) =
        TestServer::arena([Seat::rad(HeroId::TINY), Seat::dire(HeroId::AXE).east(600)])
            .passive()
            .build();
    let shown: Vec<&'static str> = s
        .view(tiny)
        .visible_abilities()
        .filter_map(|b| b.id.key())
        .collect();
    // Control: Tiny's three basic abilities stand first.
    assert_eq!(
        &shown[..3],
        ["tiny_avalanche", "tiny_toss", "tiny_tree_grab"]
    );
    assert_eq!(
        shown,
        ["tiny_avalanche", "tiny_toss", "tiny_tree_grab", "tiny_grow"]
    );
}

#[test]
fn tiny_toss_told_reach_grows_with_its_rank() {
    // Live Dota 7029 (`tiny_toss`): `AbilityCastRange = 800 900 1000 1100`.
    let (mut s, [tiny, _]) = TestServer::arena([
        Seat::rad(HeroId::TINY).level(7),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let told = [(); 4].map(|()| {
        s.hero(tiny).learn(Ab::TINY_TOSS, 1);
        s.advance(100.ms());
        s.view(tiny).ability(Ab::TINY_TOSS).range()
    });
    // Control: rank 1 tells 800 in both engines.
    assert_eq!(told[0], Some(800));
    assert_eq!(told, [800, 900, 1000, 1100].map(Some));
}

#[test]
fn tiny_toss_client_session_valid_with_sny_martyrdom_and_midair_buyback() {
    use dotaoss_proto::{EffectId as Ef, Team};
    use dotaoss_testkit::arena_east;

    // 1. Sange & Yasha + Enrage (58% status resistance): Toss stun stays fixed for the full
    //    flight and every client/spectator/replay frame validates cleanly (no ForcedOutOfRange).
    let (mut s1, [tiny, ursa, dest]) = TestServer::arena([
        Seat::rad(HeroId::TINY).level(18).learn(Ab::TINY_TOSS, 4),
        Seat::dire(HeroId::URSA)
            .east(100)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .items(["item_sange_and_yasha", "item_heart"]),
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .with_spectator()
    .with_replay_parity()
    .build();
    let m1 = s1.checkpoint();
    s1.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s1.hero(tiny)
        .cast_on(Ab::TINY_TOSS, dest)
        .until_effect(ursa, Ef::TINY_TOSS);
    // Live build 7029: Toss stun lasts the full ~1.1s flight even at 58% status resistance.
    s1.advance(900.ms());
    assert!(
        s1.view(ursa).is_stunned(),
        "Toss stun must stay active at +0.9s despite 58% status resistance"
    );
    s1.advance(500.ms());
    assert!(!s1.view(ursa).is_stunned());
    s1.assert_replay_parity_since(Team::Radiant, m1);
    s1.assert_replay_parity_since(Team::Dire, m1);

    // 2. Omniknight Martyrdom (Repel) strong-dispelling a tossed ally mid-air clears TINY_TOSS
    //    without triggering ForcedOutOfRange in client, spectator, or replay sessions.
    let (mut s2, [tiny2, victim2, omni, dest2]) = TestServer::arena([
        Seat::rad(HeroId::TINY).level(18).learn(Ab::TINY_TOSS, 4),
        Seat::dire(HeroId::LINA).east(100).item("item_heart"),
        Seat::dire(HeroId::OMNIKNIGHT)
            .east(260)
            .level(18)
            .learn(Ab::REPEL, 4),
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .with_spectator()
    .with_replay_parity()
    .build();
    let m2 = s2.checkpoint();
    s2.hero(tiny2)
        .cast_on(Ab::TINY_TOSS, dest2)
        .until_effect(victim2, Ef::TINY_TOSS);
    s2.advance(200.ms());
    s2.hero(omni).cast_on(Ab::REPEL, victim2).until_cast();
    s2.advance(1.3.s());
    s2.assert_replay_parity_since(Team::Radiant, m2);
    s2.assert_replay_parity_since(Team::Dire, m2);

    // 3. Tossed hero dies mid-air and immediately buys back: zero ForcedOutOfRange rejections
    //    and the revived hero stays at fountain.
    let (mut s3, [tiny3, killer, victim3, dest3]) = TestServer::arena([
        Seat::rad(HeroId::TINY).level(18).learn(Ab::TINY_TOSS, 4),
        Seat::rad(HeroId::LION).offset(0, 350).item("item_dagon_5"),
        Seat::dire(HeroId::LINA).east(100).gold(5000),
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .with_spectator()
    .with_replay_parity()
    .build();
    s3.hero(victim3).set_vitals(Some(100), None);
    let m3 = s3.checkpoint();
    s3.hero(tiny3)
        .cast_on(Ab::TINY_TOSS, dest3)
        .until_effect(victim3, Ef::TINY_TOSS);
    s3.advance(200.ms());
    s3.hero(killer)
        .use_item_on("item_dagon_5", victim3)
        .until_cast();
    s3.wait_death(victim3);
    s3.hero(victim3).buyback();
    s3.advance(1.3.s());
    assert!(
        !s3.view(victim3)
            .pos
            .within(arena_east(600), dotaoss_proto::Fixed::from_int(500)),
        "bought-back hero must stay at fountain, not near Toss destination"
    );
    s3.assert_replay_parity_since(Team::Radiant, m3);
    s3.assert_replay_parity_since(Team::Dire, m3);
}
