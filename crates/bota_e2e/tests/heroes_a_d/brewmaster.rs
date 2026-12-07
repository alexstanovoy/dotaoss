//! End-to-end causal tests for Brewmaster.

use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{
    AbilityId as Ab, Aim, CreepTier, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    RejectReason, SlotId, TalentSlot, Team, UnitKind,
};
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, UnitHandle, dist_units, east, ms, offset, secs,
};

fn split(s: &mut TestServer, brew: SeatHandle) -> [UnitHandle; 3] {
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    s.wait_until(secs(1.5), "three Brewlings spawn", |s| {
        !s.find_units(brew, |u| {
            u.abilities.iter().any(|a| a.id == Ab::HURL_BOULDER)
        })
        .is_empty()
    });
    let earth = s.find_units(brew, |u| {
        u.abilities.iter().any(|a| a.id == Ab::HURL_BOULDER)
    });
    let storm = s.find_units(brew, |u| {
        u.abilities.iter().any(|a| a.id == Ab::DISPEL_MAGIC)
    });
    let fire = s.find_units(brew, |u| {
        u.abilities.iter().any(|a| a.id == Ab::CINDER_DASH)
    });
    assert_eq!((earth.len(), storm.len(), fire.len()), (1, 1, 1));
    [earth[0], storm[0], fire[0]]
}

#[test]
fn brewmaster_kit_follows_the_6997_slots_and_draft_pool() {
    let (s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 400);
    assert_eq!(
        &s.view(brew).ability_bar()[..5],
        &[
            Ab::THUNDER_CLAP,
            Ab::CINDER_BREW,
            Ab::DRUNKEN_BRAWLER,
            Ab::LIQUID_COURAGE,
            Ab::PRIMAL_SPLIT,
        ]
    );
    let pool = bota_core::draftable_kit(HeroId::BREWMASTER).expect("draft pool");
    assert_eq!(
        pool.basics,
        [Ab::THUNDER_CLAP, Ab::CINDER_BREW, Ab::DRUNKEN_BRAWLER]
    );
    assert_eq!(pool.ultimate, Ab::PRIMAL_SPLIT);
}

#[test]
fn thunder_clap_hurts_and_slows_the_enemies_around_brewmaster() {
    let (mut s, [brew, foe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 300);
    s.hero(brew).level(7).learn(Ab::THUNDER_CLAP, 4).hold();
    s.hero(foe).hold();
    let speed = s.view(foe).move_speed;
    let mark = s.checkpoint();
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    assert_eq!(
        s.events_for(brew)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::THUNDER_CLAP))
            .total(),
        234
    );
    assert!(s.view(foe).has_effect(Ef::THUNDER_CLAP));
    assert_eq!(
        s.view(foe).move_speed,
        speed * Fixed::from_int(50) / Fixed::from_int(100)
    );
}

#[test]
fn cinder_brew_douses_and_spell_damage_ignites_it() {
    let (mut s, [brew, foe, ally_bb]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BREWMASTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 300)),
            SeatSpec::radiant(HeroId::BRISTLEBACK).at(offset(ARENA_WEST, 300, 150)),
        ])
        .build();
    s.hero(brew)
        .level(7)
        .learn(Ab::THUNDER_CLAP, 1)
        .learn(Ab::CINDER_BREW, 4)
        .hold();
    s.hero(ally_bb).level(1).learn(Ab::QUILL_SPRAY, 1).hold();
    s.hero(foe).hold();

    let __v1 = s.view(foe).pos;
    s.hero(brew).cast_on(Ab::CINDER_BREW, __v1).until_cast();
    s.wait_for_effect(foe, Ef::CINDER_BREW, secs(1.0));
    s.advance(secs(0.4));
    assert!(!s.view(foe).has_effect(Ef::CINDER_BREW_IGNITE));

    // Small physical spell damage (<80 threshold, L1 Quill Spray) must NOT ignite Cinder Brew.
    s.hero(ally_bb).cast(Ab::QUILL_SPRAY).until_cast();
    assert!(!s.view(foe).has_effect(Ef::CINDER_BREW_IGNITE));

    // Thunder Clap ignites Cinder Brew; rank 4 deals 28 per beat (300/8 through 27% MR).
    let mark = s.checkpoint();
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    assert!(s.view(foe).has_effect(Ef::CINDER_BREW_IGNITE));
    s.advance(secs(1.3));
    let ticks = s
        .events_for(brew)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::CINDER_BREW))
        .amounts();
    assert!(
        !ticks.is_empty() && ticks[0] == 28,
        "ignite tick 28, got {ticks:?}"
    );
}

#[test]
fn drunken_brawler_cycles_earth_storm_fire_and_brews_up() {
    let (mut s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2000);
    s.hero(brew).level(7).learn(Ab::DRUNKEN_BRAWLER, 4).hold();
    s.advance(ms(100));
    let earth_armor = s.view(brew).armor;

    // Earth -> Storm (loses Earth +9 armor, brews up for 5s).
    s.hero(brew).cast(Ab::DRUNKEN_BRAWLER).until_cast();
    assert_eq!(s.view(brew).armor, earth_armor - Fixed::from_int(9));
    assert!(s.view(brew).has_effect(Ef::DRUNKEN_BRAWLER));
    s.advance(secs(5.2));
    let storm_as = s.view(brew).attack_speed;

    // Storm -> Fire (+40 AS while brewed up? +40 AS in Fire stance).
    s.hero(brew).cast(Ab::DRUNKEN_BRAWLER).until_cast();
    assert_eq!(s.view(brew).attack_speed - storm_as, 40);

    // Fire -> Earth (AS returns to storm_as, armor back to earth_armor).
    s.hero(brew).cast(Ab::DRUNKEN_BRAWLER).until_cast();
    assert_eq!(s.view(brew).attack_speed, storm_as);
    assert_eq!(s.view(brew).armor, earth_armor);
}

#[test]
fn three_drunken_brawler_taps_from_earth_return_to_earth() {
    let (mut s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2000);
    s.hero(brew).level(7).learn(Ab::DRUNKEN_BRAWLER, 4).hold();
    s.advance(ms(100));
    let earth_armor = s.view(brew).armor;
    let earth_mr = s.view(brew).magic_resist;
    for _ in 0..3 {
        s.hero(brew).cast(Ab::DRUNKEN_BRAWLER).until_cast();
        s.advance(secs(5.2));
    }
    assert_eq!(s.view(brew).armor, earth_armor);
    assert_eq!(s.view(brew).magic_resist, earth_mr);
}

#[test]
fn the_fire_stance_crits_on_its_own_pseudo_random_streak() {
    let (mut s, [brew, foe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 130);
    s.hero(brew)
        .level(7)
        .learn(Ab::DRUNKEN_BRAWLER, 4)
        .item("item_moon_shard")
        .item("item_hyperstone")
        .item("item_hyperstone")
        .hold();
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .hold();
    for _ in 0..2 {
        s.hero(brew).cast(Ab::DRUNKEN_BRAWLER).until_cast();
    }
    let mark = s.checkpoint();
    s.hero(brew).attack(foe);
    s.wait_until(secs(10.0), "25 Fire stance attacks land", |s| {
        s.events_for(brew)
            .since(mark)
            .damaged(foe)
            .by_source_seat(brew)
            .by_attack()
            .amounts()
            .len()
            >= 25
    });
    let hits = s
        .events_for(brew)
        .since(mark)
        .damaged(foe)
        .by_source_seat(brew)
        .by_attack()
        .amounts();
    let min_hit = *hits.iter().min().unwrap();
    let max_hit = *hits.iter().max().unwrap();
    assert!(
        max_hit * 10 >= min_hit * 15,
        "Fire stance 180% crits observable over streak: min={min_hit}, max={max_hit}"
    );
}

#[test]
fn primal_split_makes_three_brewlings_with_the_b17_kits() {
    let (mut s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2500);
    s.hero(brew).level(18).learn(Ab::PRIMAL_SPLIT, 3).hold();
    let [earth, storm, fire] = split(&mut s, brew);
    assert!(
        s.view(brew).is_out_of_game(),
        "Brewmaster hidden during Primal Split"
    );

    let expected = [
        (earth, [Ab::HURL_BOULDER, Ab::DEMOLISH, Ab::EARTH_ELEMENT]),
        (storm, [Ab::DISPEL_MAGIC, Ab::STORM_CYCLONE, Ab::WIND_WALK]),
        (
            fire,
            [
                Ab::CINDER_DASH,
                Ab::PERMANENT_IMMOLATION,
                Ab::PERMANENT_PHASE,
            ],
        ),
    ];
    for (unit, kit) in expected {
        let uv = s.unit_view(unit);
        let bar = uv.ability_bar();
        assert_eq!(&bar[..3], &kit);
        assert_eq!(bar[5], Ab::PRIMAL_SPLIT_CANCEL);
        assert!(bar.len() <= MAX_ABILITY_SLOTS);
        assert_eq!(uv.owner, Some(SlotId(brew.index() as u8)));
    }
    assert_eq!(s.unit_view(earth).max_hp, 3000);
    assert!(s.unit_view(earth).has_effect(Ef::EARTH_ELEMENT));
    assert!(s.unit_view(fire).has_effect(Ef::PERMANENT_PHASE));
    s.unit(storm)
        .try_cast(Ab::PRIMAL_SPLIT_CANCEL)
        .expect_any_rejected();
}

#[test]
fn only_earth_carries_brewmasters_radiance_and_vladmir() {
    let (mut s, [brew, foe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2500);
    s.hero(brew)
        .level(18)
        .learn(Ab::PRIMAL_SPLIT, 3)
        .item("item_radiance")
        .item("item_vladmir")
        .hold();
    let brewlings = split(&mut s, brew);
    let mut foes = Vec::new();
    let mut friends = Vec::new();
    for (i, &unit) in brewlings.iter().enumerate() {
        let spot = offset(ARENA_WEST, -2000 + 2000 * i as i32, 1500);
        s.unit(unit).at(spot).hold();
        let fc = s.spawn_demo_lane_creep(
            foe,
            Team::Dire,
            UnitKind::CreepMelee,
            CreepTier::Normal,
            offset(spot, 0, 200),
        );
        let ac = s.spawn_demo_lane_creep(
            foe,
            Team::Radiant,
            UnitKind::CreepMelee,
            CreepTier::Normal,
            offset(spot, 0, -200),
        );
        s.unit(fc).hold();
        s.unit(ac).hold();
        foes.push(fc);
        friends.push(ac);
    }
    s.advance(ms(250));
    for i in 0..3 {
        let carries = i == 0;
        assert_eq!(
            s.unit_view(foes[i]).has_effect(Ef(116)),
            carries,
            "Radiance near {i}"
        );
        assert_eq!(
            s.unit_view(friends[i]).has_effect(Ef(115)),
            carries,
            "Vladmir near {i}"
        );
    }
}

#[test]
fn the_split_returns_at_the_first_living_brewling_earth_storm_fire() {
    for fallen in 0..3 {
        let (mut s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2500);
        s.hero(brew).level(6).learn(Ab::PRIMAL_SPLIT, 1).hold();
        let brewlings = split(&mut s, brew);
        let spots: Vec<_> = brewlings.iter().map(|&u| s.unit_view(u).pos).collect();
        for &u in &brewlings[..fallen] {
            s.kill_unit(u);
        }
        s.wait_until(secs(18.0), "Primal Split ends", |s| {
            !s.view(brew).is_out_of_game()
        });
        assert!(
            dist_units(s.view(brew).pos, spots[fallen]) <= 200,
            "fallen={fallen}"
        );
        assert!(brewlings.iter().all(|&u| s.try_unit_view(u).is_none()));
        assert!(s.is_alive(brew));
    }
}

#[test]
fn losing_every_brewling_kills_brewmaster_once_for_the_last_killer() {
    let (mut s, [brew, foe, other]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BREWMASTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 2000)),
            SeatSpec::dire(HeroId::AXE).at(offset(ARENA_WEST, 2000, 400)),
        ])
        .build();
    s.hero(brew).level(6).learn(Ab::PRIMAL_SPLIT, 1).hold();
    s.hero(foe).item(ItemId::RAPIER).item(ItemId::RAPIER).hold();
    s.hero(other)
        .item(ItemId::RAPIER)
        .item(ItemId::RAPIER)
        .hold();
    let brewlings = split(&mut s, brew);

    // `other` kills Earth and Storm; Brewmaster stays alive until `foe` kills Fire!
    for &b in &brewlings[..2] {
        let __v1 = s.view(other).pos;
        s.unit(b).at(east(__v1, -100)).hold();
        s.set_unit_hp(b, 100);
        s.hero(other).attack(b);
        s.wait_until(secs(2.0), "other kills brewling", |s| {
            s.try_unit_view(b).is_none()
        });
        s.hero(other).hold();
    }
    assert!(s.is_alive(brew));

    let mark = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.unit(brewlings[2]).at(east(__v1, -100)).hold();
    s.set_unit_hp(brewlings[2], 100);
    s.hero(foe).attack(brewlings[2]);
    s.wait_for_death(brew, secs(2.0));
    assert_eq!(s.events_for(brew).since(mark).deaths().count(), 1);
    assert_eq!(s.player(brew).deaths, 1);
    assert_eq!(s.player(foe).kills, 1);
    assert_eq!(s.player(other).kills, 0);
}

#[test]
fn an_aegis_brings_brewmaster_back_after_his_last_brewling_falls() {
    let (mut s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2500);
    s.hero(brew)
        .level(6)
        .learn(Ab::PRIMAL_SPLIT, 1)
        .item(ItemId::AEGIS)
        .hold();
    let brewlings = split(&mut s, brew);
    for b in brewlings {
        s.kill_unit(b);
    }
    s.wait_until(secs(2.0), "Brewmaster Aegis reincarnation starts", |s| {
        s.player(brew).is_reincarnating()
    });
    assert_eq!(s.player(brew).deaths, 0);
}

#[test]
fn a_split_seat_earns_xp_once_from_a_kill_beside_a_brewling() {
    let (mut s, [brew, foe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2500);
    s.hero(brew).level(6).learn(Ab::PRIMAL_SPLIT, 1).hold();
    let [earth, storm, _] = split(&mut s, brew);
    let near = east(s.unit_view(storm).pos, 100);
    s.unit(earth).at(east(near, 50)).hold();
    let enemy = s.spawn_demo_lane_creep(
        foe,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        near,
    );
    s.unit(enemy).damage(530, DamageKind::Pure).hold();
    let xp0 = s.player(brew).xp;
    s.unit(storm).attack(enemy);
    s.wait_until(secs(2.0), "Storm kills Dire creep beside Earth", |s| {
        s.try_unit_view(enemy).is_none()
    });
    let gained = s.player(brew).xp - xp0;
    assert_eq!(
        gained, 57,
        "Split seat earns melee creep XP exactly once, got {gained}"
    );
}

#[test]
fn scepter_brewlings_rank_up_and_cancel_returns_brewmaster_early() {
    let (mut s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2500);
    s.hero(brew)
        .level(18)
        .learn(Ab::PRIMAL_SPLIT, 3)
        .scepter()
        .hold();
    let [earth, storm, _] = split(&mut s, brew);
    assert_eq!(s.unit_view(earth).max_hp, 3800);
    let at = s.unit_view(earth).pos;
    s.unit(storm)
        .try_cast(Ab::PRIMAL_SPLIT_CANCEL)
        .expect_any_rejected();
    s.advance(secs(3.1));
    s.unit(storm).cast(Ab::PRIMAL_SPLIT_CANCEL).until_cast();
    s.wait_until(secs(1.0), "Brewmaster returns early", |s| {
        !s.view(brew).is_out_of_game()
    });
    assert!(dist_units(s.view(brew).pos, at) <= 200);
    assert!(s.try_unit_view(earth).is_none());
}

#[test]
fn storm_and_earth_spells_disable_and_wind_walk_hides() {
    let (mut s, [brew, foe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 400);
    s.hero(brew).level(18).learn(Ab::PRIMAL_SPLIT, 3).hold();
    s.hero(foe).item(ItemId::HEART).hold();
    let [earth, storm, fire] = split(&mut s, brew);
    for b in [earth, storm, fire] {
        s.unit(b).hold();
    }

    s.unit(earth).cast_on(Ab::HURL_BOULDER, foe).until_cast();
    s.wait_for_status(foe, bota_proto::StatusFlags::STUNNED, secs(1.5));
    s.wait_for_status_end(foe, bota_proto::StatusFlags::STUNNED, secs(3.0));

    s.unit(storm).cast_on(Ab::STORM_CYCLONE, foe).until_cast();
    assert!(s.view(foe).has_effect(Ef::STORM_CYCLONE));
    s.hero(brew)
        .control(storm, bota_proto::ControlKind::Disarm, secs(10.0));
    s.unit(storm).cast(Ab::WIND_WALK).until_cast();
    assert!(s.unit_view(storm).has_effect(Ef::WIND_WALK));
    s.wait_until(secs(1.5), "Storm fades into Wind Walk", |s| {
        s.unit_view(storm).is_invisible()
    });

    let creep = s.spawn_demo_lane_creep(
        foe,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(s.unit_view(fire).pos, 100),
    );
    s.unit(creep).hold();
    let mark = s.checkpoint();
    s.advance(secs(1.05));
    assert_eq!(
        s.events_for(brew)
            .since(mark)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(Ab::PERMANENT_IMMOLATION))
            .amounts(),
        [75]
    );
}

#[test]
fn liquid_courage_answers_four_hundred_damage_within_its_window() {
    let (mut s, [brew, bane]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::BANE, 300);
    s.hero(brew).level(10).hold();
    s.hero(bane).level(10).learn(Ab::BRAIN_SAP, 4).hold();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, brew).until_cast();
    s.hero(bane)
        .refresh_hero(true, true)
        .cast_on(Ab::BRAIN_SAP, brew)
        .until_cast();
    assert!(s.view(brew).has_effect(Ef::LIQUID_COURAGE));
    s.wait_for_effect_end(brew, Ef::LIQUID_COURAGE, secs(6.5));
}

#[test]
fn reset_hero_during_the_split_returns_brewmaster_and_retires_the_brewlings() {
    let (mut s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2500);
    s.hero(brew).level(6).learn(Ab::PRIMAL_SPLIT, 1).hold();
    let brewlings = split(&mut s, brew);
    s.hero(brew).reset_hero();
    assert!(s.try_view(brew).is_some());
    assert!(brewlings.iter().all(|&b| s.try_unit_view(b).is_none()));
    assert_eq!(s.view(brew).ability_level(Ab::PRIMAL_SPLIT), Some(0));
}

#[test]
fn brewlings_are_level_seven_at_the_first_rank_and_eight_above() {
    for (rank, expected_lvl) in [(1, 7), (2, 8), (3, 8)] {
        let (mut s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2500);
        s.hero(brew).level(18).learn(Ab::PRIMAL_SPLIT, rank).hold();
        for b in split(&mut s, brew) {
            assert_eq!(
                s.unit_view(b).level,
                expected_lvl,
                "Primal Split rank {rank}"
            );
        }
    }
}

#[test]
fn brewlings_carry_their_npc_units_resistances_and_mana_regeneration() {
    let (mut s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2500);
    s.hero(brew).level(18).learn(Ab::PRIMAL_SPLIT, 3).hold();
    let [earth, storm, fire] = split(&mut s, brew);
    assert_eq!(s.unit_view(earth).magic_resist, Fixed::from_ratio(6, 10));
    assert_eq!(s.unit_view(storm).magic_resist, Fixed::from_ratio(1, 4));
    assert!(
        (s.unit_view(earth).mana_regen - Fixed::from_int(2)).abs() <= Fixed::from_ratio(1, 1000),
        "earth mana_regen ~2.0, got {}",
        s.unit_view(earth).mana_regen
    );
    assert!(
        (s.unit_view(storm).mana_regen - Fixed::from_ratio(3, 2)).abs()
            <= Fixed::from_ratio(1, 1000),
        "storm mana_regen ~1.5, got {}",
        s.unit_view(storm).mana_regen
    );
    assert!(
        (s.unit_view(fire).mana_regen - Fixed::from_ratio(3, 2)).abs()
            <= Fixed::from_ratio(1, 1000),
        "fire mana_regen ~1.5, got {}",
        s.unit_view(fire).mana_regen
    );
}

#[test]
fn chen_cannot_persuade_an_enemy_brewling_mid_split() {
    let (mut s, [brew, chen]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::CHEN, 400);
    s.hero(brew).level(18).learn(Ab::PRIMAL_SPLIT, 3).hold();
    s.hero(chen)
        .level(25)
        .learn(Ab::HOLY_PERSUASION, 4)
        .shard()
        .hold();
    let [earth, storm, _] = split(&mut s, brew);
    for b in [earth, storm] {
        let __v1 = s.view(chen).pos;
        s.unit(b).at(east(__v1, -150)).hold();
        let m = s.checkpoint();
        s.hero(chen).cast_on(Ab::HOLY_PERSUASION, b);
        s.advance(secs(0.35));
        s.events_for(chen)
            .since(m)
            .casts()
            .by_seat(chen)
            .ability(Ab::HOLY_PERSUASION)
            .assert_none();
        assert_eq!(s.unit_view(b).team, Team::Radiant);
        assert_eq!(s.unit_view(b).owner, Some(SlotId(brew.index() as u8)));
    }
    assert!(s.view(brew).is_out_of_game());
}

#[test]
fn the_fear_talent_makes_an_ignited_unit_run() {
    for talent in [false, true] {
        let (mut s, [brew, foe]) =
            TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 300);
        s.hero(brew)
            .level(25)
            .learn(Ab::THUNDER_CLAP, 1)
            .learn(Ab::CINDER_BREW, 4)
            .hold();
        s.hero(foe).hold();
        if talent {
            s.hero(brew).talent(TalentSlot(6));
        }
        let __v1 = s.view(foe).pos;
        s.hero(brew).cast_on(Ab::CINDER_BREW, __v1).until_cast();
        s.wait_for_effect(foe, Ef::CINDER_BREW, secs(1.0));
        s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
        assert!(s.view(foe).has_effect(Ef::CINDER_BREW_IGNITE));
        assert_eq!(
            s.view(foe).is_feared(),
            talent,
            "fear only with L25L talent"
        );
    }
}

#[test]
fn cinder_dash_moves_both_bodies_and_damages_on_arrival() {
    let mid = bota_proto::Vec2::from_ints(8192, 8192);
    for vector in [false, true] {
        let (mut s, [brew, foe]) =
            TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2500);
        s.hero(brew)
            .at(mid)
            .level(18)
            .learn(Ab::PRIMAL_SPLIT, 3)
            .hold();
        let [_, _, fire] = split(&mut s, brew);
        s.unit(fire).at(mid).hold();
        let creep_at = east(mid, 140);
        let creep = s.spawn_demo_lane_creep(
            foe,
            Team::Dire,
            UnitKind::CreepMelee,
            CreepTier::Normal,
            creep_at,
        );
        s.hero(brew)
            .control(fire, bota_proto::ControlKind::Disarm, secs(10.0));
        s.hero(brew)
            .control(creep, bota_proto::ControlKind::Disarm, secs(10.0));
        s.unit(fire).at(mid).hold();
        s.unit(creep).at(creep_at).hold();
        let (fire_at, start) = (s.unit_view(fire).pos, s.unit_view(creep).pos);

        let mark = s.checkpoint();
        if vector {
            s.unit(fire)
                .cast_vector(Ab::CINDER_DASH, creep, offset(start, 0, 600))
                .until_cast();
        } else {
            s.unit(fire).cast_on(Ab::CINDER_DASH, creep).until_cast();
        }
        s.advance(secs(0.3));
        assert_eq!(
            s.events_for(brew)
                .since(mark)
                .damaged_unit(creep.id())
                .by(Inflictor::Ability(Ab::CINDER_DASH))
                .total(),
            0,
            "damage fires only on arrival"
        );
        s.wait_until(secs(1.0), "Cinder Dash arrives", |s| {
            s.events_for(brew)
                .since(mark)
                .damaged_unit(creep.id())
                .by(Inflictor::Ability(Ab::CINDER_DASH))
                .total()
                > 0
        });
        let expected_fire = if vector {
            offset(fire_at, 0, 600)
        } else {
            east(fire_at, -600)
        };
        let expected_creep = if vector {
            offset(start, 0, 600)
        } else {
            east(start, -600)
        };
        assert_eq!(s.unit_view(fire).pos, expected_fire);
        assert_eq!(s.unit_view(creep).pos, expected_creep);
        let cast_t = s
            .events_for(brew)
            .since(mark)
            .casts()
            .ability(Ab::CINDER_DASH)
            .first_time()
            .unwrap();
        let dash_hits = s
            .events_for(brew)
            .since(mark)
            .damaged_unit(creep.id())
            .by_ability(Ab::CINDER_DASH);
        assert_eq!(dash_hits.amounts(), [150]);
        assert_eq!(dash_hits.times()[0] - cast_t, secs(0.5));
    }
}

#[test]
fn toggling_a_drafted_spell_does_not_brew_up() {
    let (mut s, [brew, _]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            bota_proto::DraftedKit::new(
                SlotId(0),
                vec![
                    Ab::DRUNKEN_BRAWLER,
                    Ab::ROT,
                    Ab::THUNDER_CLAP,
                    Ab::PRIMAL_SPLIT,
                ],
            ),
            bota_proto::DraftedKit::new(
                SlotId(1),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::BREWMASTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 600)),
        ])
        .build();
    s.hero(brew)
        .level(6)
        .learn(Ab::DRUNKEN_BRAWLER, 1)
        .learn(Ab::ROT, 1)
        .learn(Ab::THUNDER_CLAP, 1)
        .hold();
    let armor0 = s.view(brew).armor;
    s.hero(brew).cast(Ab::ROT);
    s.advance(ms(100));
    assert!(s.view(brew).has_effect(Ef::ROT));
    assert_eq!(
        s.view(brew).armor,
        armor0,
        "toggling Rot must not brew up Drunken Brawler"
    );
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    assert!(
        s.view(brew).armor > armor0,
        "casting Thunder Clap brews up Earth stance"
    );
}

#[test]
fn the_cinder_brew_barrel_strikes_enemies_on_its_path_and_douses_the_spill() {
    let (mut s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2500);
    s.hero(brew).level(7).learn(Ab::CINDER_BREW, 4).hold();
    let from = s.view(brew).pos;
    let on_path = s.spawn_demo_lane_creep(
        brew,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(from, 300),
    );
    let beside_path = s.spawn_demo_lane_creep(
        brew,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        offset(from, 300, 225),
    );
    let in_spill = s.spawn_demo_lane_creep(
        brew,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        offset(from, 900, 300),
    );
    for c in [on_path, beside_path, in_spill] {
        s.unit(c).hold();
    }

    let mark = s.checkpoint();
    s.hero(brew)
        .cast_on(Ab::CINDER_BREW, east(from, 900))
        .until_cast()
        .hold();
    s.wait_until(secs(1.0), "barrel hits on_path", |s| {
        s.events_for(brew)
            .since(mark)
            .damaged_unit(on_path.id())
            .total()
            > 0
    });
    assert!(s.unit_view(on_path).has_effect(Ef::CINDER_BREW));
    assert!(s.unit_view(beside_path).has_effect(Ef::CINDER_BREW));
    assert_eq!(
        s.events_for(brew)
            .since(mark)
            .damaged_unit(on_path.id())
            .total(),
        117
    );
    assert!(!s.unit_view(in_spill).has_effect(Ef::CINDER_BREW));

    s.wait_until(secs(1.5), "spill douses in_spill", |s| {
        s.unit_view(in_spill).has_effect(Ef::CINDER_BREW)
    });
    assert_eq!(
        s.events_for(brew)
            .since(mark)
            .damaged_unit(on_path.id())
            .total(),
        117
    );
    assert_eq!(
        s.events_for(brew)
            .since(mark)
            .damaged_unit(beside_path.id())
            .total(),
        0
    );
    assert_eq!(
        s.events_for(brew)
            .since(mark)
            .damaged_unit(in_spill.id())
            .total(),
        0
    );
}

#[test]
fn igniting_cinder_brew_extends_the_douse_by_its_extra_duration() {
    let (mut s, [brew, foe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 300);
    s.hero(brew)
        .level(7)
        .learn(Ab::THUNDER_CLAP, 1)
        .learn(Ab::CINDER_BREW, 4)
        .hold();
    s.hero(foe).hold();

    let __v1 = s.view(foe).pos;
    s.hero(brew).cast_on(Ab::CINDER_BREW, __v1).until_cast();
    s.wait_for_effect(foe, Ef::CINDER_BREW, secs(1.0));
    s.advance(secs(0.5));
    let left_before = s.ticks_to_dur(
        s.view(foe)
            .effect(Ef::CINDER_BREW)
            .unwrap()
            .ticks_left
            .unwrap(),
    );
    let t_before = s.game_time();
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    let elapsed = s.game_time().saturating_sub(t_before);
    let douse_after = s.ticks_to_dur(
        s.view(foe)
            .effect(Ef::CINDER_BREW)
            .unwrap()
            .ticks_left
            .unwrap(),
    );
    let burn_after = s.ticks_to_dur(
        s.view(foe)
            .effect(Ef::CINDER_BREW_IGNITE)
            .unwrap()
            .ticks_left
            .unwrap(),
    );
    let expected = left_before.saturating_sub(elapsed) + secs(3.0);
    assert!(
        (douse_after.as_secs_f64() - expected.as_secs_f64()).abs() < 0.15,
        "ignite extends douse by +3s: expected {expected:?}, got {douse_after:?}"
    );
    assert_eq!(burn_after, douse_after);
}

fn drink_scenario(ally_offset: i32) -> (TestServer, SeatHandle, SeatHandle, SeatHandle) {
    let (mut s, [brew, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BREWMASTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::BANE).at(east(ARENA_WEST, 2000)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, ally_offset)),
        ])
        .build();
    s.hero(brew).level(30).shard().hold();
    s.hero(foe).level(18).learn(Ab::BRAIN_SAP, 4).hold();
    s.hero(ally).hold();
    (s, brew, foe, ally)
}

#[test]
fn liquid_courage_is_a_passive_without_the_shard() {
    let (mut s, [brew, _]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::PUDGE, 2000);
    s.hero(brew).level(30);
    let row = s.view(brew).ability(Ab::LIQUID_COURAGE);
    assert!(row.passive);
    assert_eq!(row.mana_cost, Some(0));
}

#[test]
fn the_shard_makes_liquid_courage_a_castable_unit_target_ability_of_range_800_for_50_mana() {
    let (s, brew, _, _) = drink_scenario(200);
    let row = s.view(brew).ability(Ab::LIQUID_COURAGE);
    assert!(!row.passive);
    assert_eq!(row.aim, Aim::Unit);
    assert_eq!(row.range, Some(800));
    assert_eq!(row.mana_cost, Some(50));
}

#[test]
fn a_drink_spends_50_mana_and_15_seconds_at_once_and_buffs_the_ally_when_the_missile_lands() {
    let (mut s, brew, _, ally) = drink_scenario(790);
    let mana0 = s.view(brew).mana;
    let t0 = s.game_time();
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, ally).until_cast();
    let cd = s.ticks_to_dur(s.view(brew).ability(Ab::LIQUID_COURAGE).cooldown_left);
    assert!(cd > secs(14.5) && cd <= secs(15.0));
    assert!(mana0 - s.view(brew).mana >= 48 && mana0 - s.view(brew).mana <= 51);
    assert!(
        !s.view(ally).has_effect(Ef::LIQUID_COURAGE),
        "missile in flight"
    );
    s.wait_for_effect(ally, Ef::LIQUID_COURAGE, secs(1.5));
    let flight = s.game_time().saturating_sub(t0);
    assert!(
        (flight.as_secs_f64() - 0.79).abs() < 0.12,
        "1000u/s missile covers 790u in ~0.79s, got {flight:?}"
    );
}

#[test]
fn a_drink_gives_the_ally_25_percent_status_resistance_3_percent_regeneration_and_toggling_speed() {
    let (mut s, brew, _, ally) = drink_scenario(200);
    let (ms0, regen0, max_hp0) = (
        s.view(ally).move_speed,
        s.view(ally).hp_regen,
        s.view(ally).max_hp,
    );
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, ally).until_cast();
    s.wait_for_effect(ally, Ef::LIQUID_COURAGE, secs(1.0));
    assert_eq!(s.view(ally).status_resist, Fixed::from_ratio(1, 4));
    assert_eq!(s.view(ally).move_speed, ms0.mul_ratio(150, 100));
    let regen_gain = s.view(ally).hp_regen - regen0;
    let expected_regen = Fixed::from_int(max_hp0) * Fixed::from_ratio(3, 100);
    assert!(
        (regen_gain - expected_regen).abs() <= Fixed::from_ratio(1, 4),
        "3% max HP regen: expected {expected_regen}, got {regen_gain}"
    );
    s.advance(secs(1.0));
    assert_eq!(s.view(ally).move_speed, ms0.mul_ratio(90, 100));
    s.advance(secs(1.0));
    assert_eq!(s.view(ally).move_speed, ms0.mul_ratio(150, 100));
}

#[test]
fn a_drink_lasts_five_seconds_from_the_landing() {
    let (mut s, brew, _, ally) = drink_scenario(200);
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, ally).until_cast();
    s.wait_for_effect(ally, Ef::LIQUID_COURAGE, secs(1.0));
    let dur = s.ticks_to_dur(
        s.view(ally)
            .effect(Ef::LIQUID_COURAGE)
            .unwrap()
            .ticks_total
            .unwrap(),
    );
    assert!(
        (dur.as_secs_f64() - 5.0).abs() < 0.1,
        "5s duration, got {dur:?}"
    );
    s.advance(secs(4.85));
    assert!(s.view(ally).has_effect(Ef::LIQUID_COURAGE));
    s.wait_for_effect_end(ally, Ef::LIQUID_COURAGE, secs(0.4));
}

#[test]
fn a_drink_on_itself_lands_at_once_with_the_regeneration() {
    let (mut s, brew, _, _) = drink_scenario(200);
    let regen0 = s.view(brew).hp_regen;
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, brew).until_cast();
    assert!(s.view(brew).has_effect(Ef::LIQUID_COURAGE));
    assert!(s.view(brew).hp_regen > regen0);
    assert_eq!(s.view(brew).status_resist, Fixed::from_ratio(1, 4));
}

#[test]
fn a_drink_is_refused_at_an_enemy_hero_and_at_a_creep() {
    let (mut s, brew, foe, _) = drink_scenario(200);
    s.hero(foe).at(east(ARENA_WEST, 300));
    let creep = s.spawn_demo_lane_creep(
        brew,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        offset(ARENA_WEST, 0, 300),
    );
    s.hero(brew)
        .try_cast_on(Ab::LIQUID_COURAGE, foe)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(brew)
        .try_cast_on(Ab::LIQUID_COURAGE, creep)
        .expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn a_drink_reaches_a_spell_immune_ally() {
    let (mut s, brew, _, ally) = drink_scenario(200);
    s.hero(ally)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    assert!(s.view(ally).is_debuff_immune());
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, ally).until_cast();
    s.wait_for_effect(ally, Ef::LIQUID_COURAGE, secs(1.0));
}

#[test]
fn a_second_drink_renews_the_window_and_the_speed_toggle_runs_on() {
    let (mut s, brew, _, ally) = drink_scenario(200);
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, ally).until_cast();
    s.wait_for_effect(ally, Ef::LIQUID_COURAGE, secs(1.0));
    s.advance(secs(1.35));
    let slow_speed = s.view(ally).move_speed;
    s.hero(brew)
        .refresh_hero(true, true)
        .cast_on(Ab::LIQUID_COURAGE, ally)
        .until_cast();
    s.advance(secs(0.35));
    let left = s.ticks_to_dur(
        s.view(ally)
            .effect(Ef::LIQUID_COURAGE)
            .unwrap()
            .ticks_left
            .unwrap(),
    );
    assert!(left > secs(4.3), "window renewed to 5s, got {left:?}");
    assert_eq!(
        s.view(ally).move_speed,
        slow_speed,
        "speed toggle runs on without resetting"
    );
}

#[test]
fn damage_that_triggers_the_passive_in_a_drink_drops_the_regeneration_and_keeps_the_toggle() {
    let (mut s, brew, bane, _) = drink_scenario(200);
    s.hero(bane).at(east(ARENA_WEST, 350)).hold();
    let (ms0, regen0) = (s.view(brew).move_speed, s.view(brew).hp_regen);
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, brew).until_cast();
    s.advance(secs(1.4));
    let toggled_ms = s.view(brew).move_speed;
    assert_eq!(toggled_ms, ms0.mul_ratio(90, 100));

    // Trigger >=400 damage via two L4 Brain Saps (600 Pure).
    s.hero(bane).cast_on(Ab::BRAIN_SAP, brew).until_cast();
    s.hero(bane)
        .refresh_hero(true, true)
        .cast_on(Ab::BRAIN_SAP, brew)
        .until_cast();
    assert_eq!(
        s.view(brew).hp_regen,
        regen0,
        "passive trigger window has no regeneration"
    );
    assert_eq!(s.view(brew).status_resist, Fixed::from_ratio(1, 4));
    assert_eq!(s.view(brew).move_speed, toggled_ms);
    let left = s.ticks_to_dur(
        s.view(brew)
            .effect(Ef::LIQUID_COURAGE)
            .unwrap()
            .ticks_left
            .unwrap(),
    );
    assert!(left > secs(4.7), "renewed to 5s, got {left:?}");
}

#[test]
fn a_drink_during_the_triggered_window_adds_the_regeneration_and_renews_it() {
    let (mut s, brew, bane, _) = drink_scenario(200);
    s.hero(bane).at(east(ARENA_WEST, 350)).hold();
    let regen0 = s.view(brew).hp_regen;
    s.hero(bane).cast_on(Ab::BRAIN_SAP, brew).until_cast();
    s.hero(bane)
        .refresh_hero(true, true)
        .cast_on(Ab::BRAIN_SAP, brew)
        .until_cast();
    assert_eq!(s.view(brew).hp_regen, regen0);
    s.advance(secs(2.0));
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, brew).until_cast();
    assert!(s.view(brew).hp_regen > regen0);
    let left = s.ticks_to_dur(
        s.view(brew)
            .effect(Ef::LIQUID_COURAGE)
            .unwrap()
            .ticks_left
            .unwrap(),
    );
    assert!(left > secs(4.8), "renewed to 5s, got {left:?}");
}

#[test]
fn the_shard_makes_the_damage_trigger_raise_speed_by_50_percent_with_no_regeneration() {
    let (mut s, brew, bane, _) = drink_scenario(200);
    s.hero(bane).at(east(ARENA_WEST, 350)).hold();
    let (ms0, regen0) = (s.view(brew).move_speed, s.view(brew).hp_regen);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, brew).until_cast();
    s.hero(bane)
        .refresh_hero(true, true)
        .cast_on(Ab::BRAIN_SAP, brew)
        .until_cast();
    assert_eq!(s.view(brew).move_speed, ms0.mul_ratio(150, 100));
    assert_eq!(s.view(brew).hp_regen, regen0);
}

#[test]
fn a_drink_in_flight_lands_on_an_ally_that_turned_invulnerable_and_after_the_caster_died() {
    let (mut s, brew, _, ally) = drink_scenario(790);
    s.hero(ally).item(ItemId::CYCLONE);
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, ally).until_cast();
    s.advance(secs(0.3));
    s.hero(ally).use_item_on(ItemId::CYCLONE, ally);
    s.hero(brew).suicide();
    assert!(!s.view(ally).has_effect(Ef::LIQUID_COURAGE));
    s.wait_for_effect(ally, Ef::LIQUID_COURAGE, secs(1.2));
    assert_eq!(s.view(ally).status_resist, Fixed::from_ratio(1, 4));
}

#[test]
fn a_drink_is_refused_at_an_invulnerable_ally_and_costs_nothing() {
    let (mut s, brew, _, ally) = drink_scenario(200);
    s.hero(ally)
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, ally);
    assert!(s.view(ally).is_invulnerable());
    let mana0 = s.view(brew).mana;
    let m = s.checkpoint();
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, ally);
    s.advance(secs(0.5));
    s.events_for(brew)
        .since(m)
        .casts()
        .by_seat(brew)
        .ability(Ab::LIQUID_COURAGE)
        .assert_none();
    assert!(!s.view(ally).has_effect(Ef::LIQUID_COURAGE));
    assert_eq!(s.view(brew).mana, mana0);
    assert!(s.view(brew).ability_ready(Ab::LIQUID_COURAGE));
}

#[test]
fn brewmaster_late_ignited_cinder_brew_compresses_all_eight_burn_ticks_into_remaining_duration() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [brew, _sven]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::SVEN, 1500);
    s.hero(brew)
        .learn(AbilityId::CINDER_BREW, 1)
        .learn(AbilityId::THUNDER_CLAP, 1);
    let at = east(ARENA_WEST, 220);
    let wildkin = s.spawn_demo_neutral_at(brew, NeutralKind::EnragedWildkin, at);
    assert_eq!(s.unit_view(wildkin).magic_resist, Fixed::ZERO);

    s.hero(brew).cast_on(AbilityId::CINDER_BREW, at);
    s.wait_until(secs(1.0), "Wildkin doused by Cinder Brew", |s| {
        s.unit_view(wildkin).has_effect(EffectId::CINDER_BREW)
    });
    s.advance(secs(2.5));
    let mark = s.checkpoint();
    s.hero(brew).cast(AbilityId::THUNDER_CLAP).until_cast();
    s.advance(secs(6.5));
    let q = s
        .events_for(brew)
        .since(mark)
        .damaged_unit(wildkin.id())
        .by(Inflictor::Ability(AbilityId::CINDER_BREW))
        .kind(DamageKind::Magical);
    let amounts = q.amounts();
    let times = q.times();
    assert_eq!(amounts, [10; 8]);
    assert!(
        times.windows(2).all(|w| {
            let dt = w[1].saturating_sub(w[0]);
            dt >= ms(520) && dt <= ms(780)
        }),
        "times={times:?}"
    );
}

#[test]
fn cinder_dash_pulls_target_and_fire_brewling_along_the_aimed_vector() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::SlotId;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [brew, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BREWMASTER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PRIMAL_SPLIT, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hero(brew)
        .cast(AbilityId::PRIMAL_SPLIT)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(1.5), "Fire Brewling spawned", |srv| {
        srv.find_unit(brew, |u| {
            u.owner == Some(SlotId(0)) && u.abilities.iter().any(|a| a.id == AbilityId::CINDER_DASH)
        })
        .is_some()
    });
    let fire = s.controlled_with_ability(brew, AbilityId::CINDER_DASH);
    // Open flat arena spot (clear northwards 400u for both fire and axe).
    let start = ARENA_WEST;
    let offset = Vec2::from_ints(120, 0);
    let pull = Vec2::from_ints(0, 400);
    s.unit(fire).at(start);
    s.hero(axe).at(start + offset);
    let fire_start = s.unit_view(fire).pos;
    let axe_start = s.view(axe).pos;
    let axe_id = s.entity_of(brew, axe).unwrap();
    let slot = s
        .unit_view(fire)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::CINDER_DASH)
        .unwrap() as u8;
    let mark = s.checkpoint();
    s.unit(fire).order(Order::Cast {
        slot: bota_proto::AbilitySlot(slot),
        target: Target::VectorUnit {
            unit: axe_id,
            end: axe_start + Vec2::from_ints(0, 600),
        },
    });
    s.wait_until(secs(1.0), "Cinder Dash committed", |srv| {
        srv.events_for(brew)
            .since(mark)
            .casts()
            .ability(AbilityId::CINDER_DASH)
            .any()
    });
    // pull_duration = 0.5s.
    s.advance(secs(0.5));
    let eps = Fixed::from_ratio(1, 100);
    let near = |a: Vec2, b: Vec2| (a.x - b.x).abs() < eps && (a.y - b.y).abs() < eps;
    assert!(
        near(s.view(axe).pos, axe_start + pull),
        "axe={:?} vs {:?}",
        s.view(axe).pos,
        axe_start + pull
    );
    assert!(
        near(s.unit_view(fire).pos, fire_start + pull),
        "fire={:?} vs {:?}",
        s.unit_view(fire).pos,
        fire_start + pull
    );
}

#[test]
fn fire_brewling_gains_brewmasters_fire_stance_attack_speed() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    fn fire_brewling_attack_speed(brawler: u8) -> i32 {
        let mut brew_spec = SeatSpec::radiant(HeroId::BREWMASTER)
            .at(ARENA_WEST)
            .level(12)
            .learn(AbilityId::PRIMAL_SPLIT, 1);
        if brawler > 0 {
            brew_spec = brew_spec.learn(AbilityId::DRUNKEN_BRAWLER, brawler);
        }
        let (mut s, [brew, _axe]) = TestServer::builder()
            .arena_defaults()
            .seats([brew_spec, SeatSpec::dire(HeroId::AXE).at(ARENA_EAST)])
            .build();
        s.hero(brew)
            .cast(AbilityId::PRIMAL_SPLIT)
            .until_cast_within(secs(1.5));
        s.wait_until(secs(1.5), "Fire Brewling", |srv| {
            srv.find_unit(brew, |u| {
                u.owner == Some(SlotId(0))
                    && u.abilities.iter().any(|a| a.id == AbilityId::CINDER_DASH)
            })
            .is_some()
        });
        let fire = s.controlled_with_ability(brew, AbilityId::CINDER_DASH);
        s.unit_view(fire).attack_speed
    }

    let without = fire_brewling_attack_speed(0);
    let with = fire_brewling_attack_speed(4);
    assert_eq!(with - without, 40);
}

#[test]
fn earth_element_resists_eighty_percent_of_thunder_clap_slow() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [b1, b2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BREWMASTER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PRIMAL_SPLIT, 1),
            SeatSpec::dire(HeroId::BREWMASTER)
                .at(ARENA_EAST)
                .level(12)
                .learn(AbilityId::THUNDER_CLAP, 4),
        ])
        .build();
    s.hero(b1)
        .cast(AbilityId::PRIMAL_SPLIT)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(1.5), "Earth Brewling", |srv| {
        srv.find_unit(b1, |u| {
            u.owner == Some(SlotId(0))
                && u.abilities.iter().any(|a| a.id == AbilityId::EARTH_ELEMENT)
        })
        .is_some()
    });
    let earth = s.controlled_with_ability(b1, AbilityId::EARTH_ELEMENT);
    let base = s.unit_view(earth).move_speed;
    let at = s.unit_view(earth).pos;
    s.hero(b2).at(at + Vec2::from_ints(150, 0));
    s.hero(b2).cast(AbilityId::THUNDER_CLAP);
    s.wait_for_unit_effect(earth, EffectId::THUNDER_CLAP, secs(1.0));
    let expected = base * Fixed::from_ratio(90, 100);
    assert!((s.unit_view(earth).move_speed - expected).abs() < Fixed::from_ratio(1, 100));
}

#[test]
fn scepter_primal_split_brewlings_receive_brewed_up_bonus() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [brew, _axe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::AXE, 600);
    s.hero(brew).level(18).scepter().skills(&[
        (AbilityId::DRUNKEN_BRAWLER, 4),
        (AbilityId::PRIMAL_SPLIT, 3),
    ]);
    s.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    s.wait_until(secs(2.0), "Earth Brewling spawns", |s| {
        s.find_unit(brew, |u| {
            u.abilities.iter().any(|a| a.id == AbilityId::HURL_BOULDER)
        })
        .is_some()
    });
    let earth = s.controlled_with_ability(brew, AbilityId::HURL_BOULDER);
    assert_eq!(s.unit_view(earth).armor, Fixed::from_ratio(63, 2));
}

#[test]
fn scepter_primal_split_cancel_starts_with_three_second_cooldown() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [brew, _axe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::AXE, 600);
    s.hero(brew)
        .level(18)
        .scepter()
        .skills(&[(AbilityId::PRIMAL_SPLIT, 3)]);
    s.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    s.wait_until(secs(2.0), "Scepter Brewling spawns", |s| {
        s.find_unit(brew, |u| {
            u.abilities
                .iter()
                .any(|a| a.id == AbilityId::PRIMAL_SPLIT_CANCEL)
        })
        .is_some()
    });
    let unit = s.controlled_with_ability(brew, AbilityId::PRIMAL_SPLIT_CANCEL);
    let cd = s
        .unit_view(unit)
        .ability(AbilityId::PRIMAL_SPLIT_CANCEL)
        .cooldown_left;
    assert!(
        (87..=90).contains(&cd),
        "Scepter Primal Split Cancel starts on 3s CD (got {cd})"
    );
}

#[test]
fn fire_brewling_crit_inherits_brewmaster_level_25_stance_talent() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_proto::UnitKind;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::secs;

    let (mut s, [brew, axe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::AXE, 150);
    s.hero(brew)
        .level(25)
        .skills(&[
            (AbilityId::DRUNKEN_BRAWLER, 4),
            (AbilityId::PRIMAL_SPLIT, 3),
        ])
        .talent(TalentSlot(7));
    s.hero(axe)
        .level(25)
        .item("item_heart")
        .item("item_heart")
        .item("item_heart")
        .item("item_heart")
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(150));

    s.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    s.wait_until(secs(2.0), "Fire Brewling spawns", |s| {
        s.find_unit(brew, |u| {
            u.abilities
                .iter()
                .any(|a| a.id == AbilityId::PERMANENT_IMMOLATION)
        })
        .is_some()
    });
    let fire = s.controlled_with_ability(brew, AbilityId::PERMANENT_IMMOLATION);
    let others = s.find_units(brew, |u| u.id != fire.id() && u.kind == UnitKind::CreepHero);
    for b in others {
        s.unit(b).move_to(arena_offset(-1200, 0));
    }

    let mark = s.checkpoint();
    s.unit(fire).attack(axe);
    let axe_id = s.entity_of(brew, axe).unwrap();
    let fire_id = fire.id();
    let scan_hits = |s: &bota_testkit::TestServer| {
        let mut normal = None;
        let mut crit = None;
        for e in s.events_for(brew).since(mark).all() {
            if let EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                kind: DamageKind::Physical,
                critical,
                ..
            } = e.kind
                && src == fire_id
                && target == axe_id
            {
                if critical {
                    crit.get_or_insert(amount);
                } else {
                    normal.get_or_insert(amount);
                }
            }
        }
        (normal, crit)
    };
    s.wait_until(secs(17.5), "Fire Brewling lands normal + crit hits", |s| {
        let (n, c) = scan_hits(s);
        n.is_some() && c.is_some()
    });
    let (Some(n), Some(c)) = scan_hits(&s) else {
        unreachable!()
    };
    assert!(
        c * 100 >= n * 240 && c * 100 <= n * 300,
        "Fire Brewling L25 1.5x stance crit must be ~270%: normal={n}, crit={c}"
    );
}

#[test]
fn drunken_brawler_brewed_up_extension_defers_hangover_start() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [brew, _axe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::AXE, 1200);
    s.hero(brew).level(12).skills(&[
        (AbilityId::DRUNKEN_BRAWLER, 4),
        (AbilityId::THUNDER_CLAP, 4),
        (AbilityId::CINDER_BREW, 1),
    ]);
    let armor0 = s.view(brew).armor.to_int();
    s.hero(brew).cast(AbilityId::THUNDER_CLAP).until_cast();
    s.wait_until(secs(1.0), "Brewed Up active", |s| {
        s.view(brew).armor.to_int() >= armor0 + 12
    });
    let t_start = s.game_time();
    s.advance(secs(1.0));
    s.hero(brew)
        .cast_on(AbilityId::CINDER_BREW, arena_east(300))
        .until_cast();
    s.wait_until(secs(8.0), "extended Brewed Up expires", |s| {
        s.view(brew).armor.to_int() <= armor0
    });
    let dur = s.game_time().saturating_sub(t_start);
    assert!(
        dur >= secs(6.8) && dur <= secs(7.3),
        "Cinder Brew extends Brewed Up to 7.0s (got {dur:?})"
    );
    // 7.5s after expiry is still inside the 9.0s Hangover (past unshifted 5s+9s=14s).
    s.advance(secs(7.5));
    s.hero(brew).cast(AbilityId::THUNDER_CLAP).until_cast();
    s.advance(secs(0.7));
    assert!(
        s.view(brew).armor.to_int() <= armor0 + 1,
        "must still be Hungover 7.5s after expiry"
    );
}

/// Local / heroes-01 H01-066: Brewmaster's Brewed Up must grant +150% stance power (2.5x total),
/// so Earth Lv4 armor (+9) increases by +13.5 to +22.5, NOT +4.5 (1.5x).
#[test]
fn brewmaster_brewed_up_grants_plus_150_pct_stance_power() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::assert_fixed_near;
    use bota_testkit::secs;

    let (mut s, [brew, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER).level(14).max_abilities(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    // Earth stance is default on Drunken Brawler Lv4 (+9 armor).
    let armor_before = s.view(brew).armor;
    s.hero(brew)
        .cast_on(AbilityId::CINDER_BREW, arena_east(80))
        .until_cast();
    s.wait_until(secs(2.0), "Brewed Up raises Earth stance armor", |s| {
        s.view(brew).armor > armor_before
    });
    assert_fixed_near(
        s.view(brew).armor - armor_before,
        Fixed::from_ratio(27, 2),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Brewed Up is +150% (2.5x) stance power -> Earth Lv4 armor (+9) must rise by +13.5, NOT +4.5",
    );
}
