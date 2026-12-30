//! What Tusk's client is told, read off live Dota 7.42a (build 7029) with `GetAbilityByIndex` +
//! `IsHidden` and `FindAllModifiers`.

use dotaoss_proto::{AbilityId as Ab, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

fn shown_bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat).visible_abilities().map(|a| a.id).collect()
}

fn tusk_and_pudge(dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::TUSK)
            .level(12)
            .learn(Ab::SNOWBALL, 4)
            .learn(Ab::TAG_TEAM, 4),
        Seat::dire(HeroId::PUDGE).east(dx),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    (s, seats)
}

#[test]
fn launch_snowball_takes_the_place_of_snowball_on_the_bar() {
    let (mut s, [tusk, pudge]) = tusk_and_pudge(900);
    // Control: before the cast there is no Launch.
    assert_eq!(
        shown_bar(&s, tusk),
        [Ab::ICE_SHARDS, Ab::SNOWBALL, Ab::TAG_TEAM, Ab::WALRUS_PUNCH]
    );
    s.hero(tusk).cast_on(Ab::SNOWBALL, pudge).until_cast();
    s.advance(300.ms());
    assert_eq!(
        shown_bar(&s, tusk),
        [
            Ab::ICE_SHARDS,
            Ab::LAUNCH_SNOWBALL,
            Ab::TAG_TEAM,
            Ab::WALRUS_PUNCH
        ]
    );
}

/// Live shows `modifier_tusk_tag_team_aura` on Tusk for the 6 s that it lasts.
#[test]
#[ignore = "pv3 RED: Tusk is told nothing of his own Tag Team: live counts 6 s down on him, dotaoss shows no effect"]
fn tag_team_counts_down_on_tusk_himself() {
    let (mut s, [tusk, pudge]) = tusk_and_pudge(300);
    s.hero(tusk).cast(Ab::TAG_TEAM).until_cast();
    s.advance(300.ms());
    let tag_team = Inflictor::Ability(Ab::TAG_TEAM);
    // Control: the enemy beside him is told.
    assert!(s.view(pudge).has_effect_from(tag_team));
    let own = s.view(tusk).effect_from(tag_team);
    assert_eq!(
        own.and_then(|e| e.time.map(|t| t.total)).map(|t| t.count()),
        Some(180)
    );
}

#[test]
#[ignore = "pv3 RED: Ice Shards L25 pocket slow uses an invented key (live 7029 modifier_tusk_frozen_sigil, dotaoss modifier_tusk_ice_shards_slow)"]
fn ice_shards_l25_pocket_slow_has_the_name_of_dota() {
    let (mut s, [tusk, pudge]) = TestServer::arena([
        Seat::rad(HeroId::TUSK)
            .level(25)
            .learn(Ab::ICE_SHARDS, 4)
            .talent("special_bonus_unique_tusk_shard_dps"),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.hero(tusk)
        .cast_on(Ab::ICE_SHARDS, dotaoss_testkit::arena_east(450))
        .until_damage_on(pudge);
    s.advance(500.ms());
    // Control: the L25R slow is on Pudge and halves his movement speed to 140.
    assert_eq!(s.view(pudge).move_speed, dotaoss_proto::fixed!(140));
    let key = s
        .view(pudge)
        .effect_from(Inflictor::Ability(Ab::ICE_SHARDS))
        .and_then(|e| e.id.key());
    assert_eq!(key, Some("modifier_tusk_frozen_sigil"));
}

#[test]
#[ignore = "pv3 RED: Snowball lays no modifier on its target on the client (live 7029 modifier_tusk_snowball_target + modifier_tusk_snowball_visible d=6.00, dotaoss none)"]
fn snowball_marks_its_target_on_the_client() {
    let (mut s, [tusk, pudge]) = tusk_and_pudge(600);
    s.hero(tusk).cast_on(Ab::SNOWBALL, pudge).until_cast();
    s.advance(300.ms());
    let snowball = Inflictor::Ability(Ab::SNOWBALL);
    // Control: Tusk himself carries the Snowball movement effect.
    assert!(s.view(tusk).has_effect_from(snowball));
    assert!(
        s.view(pudge).has_effect_from(snowball),
        "live puts modifier_tusk_snowball_target on the Snowball target"
    );
}

#[test]
fn bitter_chill_break_suppresses_slow_immediately_during_aura_linger() {
    use super::{Ef, duel, me, target_pudge};

    let (mut s, [tusk, foe]) = duel(me().level(25), target_pudge(140));
    s.wait_effect(foe, Ef::TUSK_BITTER_CHILL_SLOW);
    let slowed_as = s.view(foe).attack_speed;

    // Within 100ms of Break (well inside the 500ms aura linger), the breakable aura debuff
    // stops slowing the enemy's attack speed immediately.
    s.break_passives(tusk, 4.0.s());
    s.advance(100.ms());
    assert!(
        s.view(foe).attack_speed > slowed_as + dotaoss_proto::fixed!(50),
        "Break must suppress Bitter Chill slow immediately during aura linger (slowed={slowed_as}, broken={})",
        s.view(foe).attack_speed
    );
}
