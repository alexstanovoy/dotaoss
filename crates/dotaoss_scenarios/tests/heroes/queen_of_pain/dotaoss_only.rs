//! What Queen of Pain's client is told, read off live Dota 7.42a (build 7029) with `GetAbilityByIndex` +
//! `IsHidden` and `GetEffectiveCastRange`.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, ForcedPhase, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

/// The script marks the innate `DOTA_ABILITY_BEHAVIOR_INNATE_UI` and does not hide it, like Smoldering
/// Resin, Dragon Blood or Galvanized, which the view tells as shown. Where the HUD then draws it, among
/// the buttons or in the badge of the innate, is the client's business.
#[test]
#[ignore = "pv3 RED: Succubus is told as hidden: live's IsHidden is false for five slots, dotaoss shows the four without it"]
fn succubus_is_not_told_as_a_hidden_slot() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN),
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
            Ab::SHADOW_STRIKE,
            Ab::QOP_BLINK,
            Ab::SCREAM_OF_PAIN,
            Ab::SUCCUBUS,
            Ab::SONIC_WAVE
        ]
    );
}

/// Live's `modifier_queenofpain_sonic_wave_knockback` is a motion of 1.4 s.
#[test]
#[ignore = "pv3 RED: the view tells nothing of Sonic Wave's push: live moves Pudge 350 units in 1.4 s as a forced motion, dotaoss moves him the same and tells none"]
fn sonic_wave_push_is_told_as_forced() {
    let (mut s, [qop, pudge]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(6)
            .learn(Ab::SONIC_WAVE, 1),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.advance(800.ms());
    // Control: he is on his way.
    assert!(s.view(pudge).pos.x > arena_east(400).x);
    let forced = s.view(pudge).as_view().forced;
    assert_eq!(
        forced.map(|f| (f.ability, f.phase)),
        Some((Ab::SONIC_WAVE, ForcedPhase::Pushed))
    );
}

#[test]
#[ignore = "pv3 RED: Blink tells no reach: live Dota 7029 GetEffectiveCastRange reads \
            1075 / 1150 / 1225 / 1300 (1500 with Aether Lens at R4), dotaoss reads 0 / 0 / 0 / 0"]
fn blink_reach_is_its_distance_at_each_rank() {
    let reach = |ability: Ab, rank: u8| {
        let (s, [qop, _]) = TestServer::arena([
            Seat::rad(HeroId::QUEEN_OF_PAIN)
                .level(7)
                .learn(ability, rank),
            Seat::dire(HeroId::SVEN).east(900),
        ])
        .passive()
        .build();
        s.view(qop).ability_range(ability)
    };
    // Control: Sonic Wave tells its base reach.
    assert_eq!(reach(Ab::SONIC_WAVE, 1), 700);
    assert_eq!(
        [1, 2, 3, 4].map(|rank| reach(Ab::QOP_BLINK, rank)),
        [1075, 1150, 1225, 1300]
    );
}

#[test]
#[ignore = "pv3 RED: Shadow Strike tells rank-1 reach at every rank and omits Aether Lens: live \
            Dota 7029 reads 450 / 500 / 550 / 600 (800 with Aether Lens at R4), dotaoss reads \
            450 / 450 / 450 / 450 (450 with Aether Lens)"]
fn shadow_strike_reach_follows_its_rank_and_aether_lens() {
    let reach = |qop: Seat, rank: u8| {
        let (s, [qop, _]) = TestServer::arena([
            qop.level(7).learn(Ab::SHADOW_STRIKE, rank),
            Seat::dire(HeroId::SVEN).east(900),
        ])
        .passive()
        .build();
        s.view(qop).ability_range(Ab::SHADOW_STRIKE)
    };
    assert_eq!(
        [1, 2, 3, 4].map(|rank| reach(Seat::rad(HeroId::QUEEN_OF_PAIN), rank)),
        [450, 500, 550, 600]
    );
    assert_eq!(
        reach(Seat::rad(HeroId::QUEEN_OF_PAIN).item("item_aether_lens"), 4,),
        800
    );
}

#[test]
#[ignore = "pv3 RED: Shadow Strike has no stat row for its tooltip slow: live slows by \
            -25% / -35% / -45% / -55% on application, dotaoss effect_stat returns None"]
fn shadow_strike_has_a_stat_row_for_its_slow() {
    let slows = [0usize, 1, 2, 3].map(|rank| {
        effect_stat(Ef::QOP_SHADOW_STRIKE, &Laying::unbonused(rank))
            .map(|stat| stat.delta.move_speed_bp)
    });
    assert_eq!(slows, [Some(-2500), Some(-3500), Some(-4500), Some(-5500)]);
}
