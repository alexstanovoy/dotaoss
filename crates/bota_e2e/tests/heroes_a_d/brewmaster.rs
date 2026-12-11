//! End-to-end causal tests for Brewmaster.

use bota_core::NeutralKind;
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{
    AbilityId as Ab, Aim, ControlKind, DamageKind, DraftedKit, EffectId as Ef, Fixed, HeroId,
    ItemId, RejectReason, SlotId, StatusFlags, TalentSlot, Team, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset, assert_duration_approx, assert_fixed_near, dist_units, east, offset,
};

use crate::support::{
    ab_dmg, ab_hits, ab_hits_over, assert_cast_on_refused, cast_hits, fx, vs_pudge, wait_ab_hits,
};

fn brew(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::BREWMASTER, dx, lvl, skills)
}

fn split(s: &mut TestServer, brew: SeatHandle) -> [UnitHandle; 3] {
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let earth = s.wait_spawn(brew, "Earth Brewling", |u| {
        u.abilities.iter().any(|a| a.id == Ab::HURL_BOULDER)
    });
    let storm = s.controlled_with_ability(brew, Ab::DISPEL_MAGIC);
    let fire = s.controlled_with_ability(brew, Ab::CINDER_DASH);
    [earth, storm, fire]
}

fn split_at(lvl: u8, rank: u8) -> (TestServer, SeatHandle, [UnitHandle; 3]) {
    let (mut s, [b, _]) = brew(2500, lvl, &[(Ab::PRIMAL_SPLIT, rank)]);
    let trio = split(&mut s, b);
    (s, b, trio)
}

fn drink_scenario(ally_offset: i32) -> (TestServer, SeatHandle, SeatHandle, SeatHandle) {
    let (s, [b, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER).level(30).shard().held(),
        Seat::dire(HeroId::BANE)
            .east(2000)
            .level(18)
            .learn(Ab::BRAIN_SAP, 4)
            .held(),
        Seat::rad(HeroId::SVEN).east(ally_offset).held(),
    ])
    .build();
    (s, b, foe, ally)
}

fn trigger_courage(s: &mut TestServer, bane: SeatHandle, brew: SeatHandle) {
    s.hero(bane).cast_on(Ab::BRAIN_SAP, brew).until_cast();
    s.hero(bane)
        .refresh_hero(true, true)
        .cast_on(Ab::BRAIN_SAP, brew)
        .until_cast();
}

#[test]
fn brewmaster_kit_follows_the_6997_slots_and_draft_pool() {
    let (s, [b, _]) = brew(400, 1, &[]);
    let bar = [
        Ab::THUNDER_CLAP,
        Ab::CINDER_BREW,
        Ab::DRUNKEN_BRAWLER,
        Ab::LIQUID_COURAGE,
        Ab::PRIMAL_SPLIT,
    ];
    assert_eq!(&s.view(b).ability_bar()[..5], &bar);
    let pool = bota_core::draftable_kit(HeroId::BREWMASTER).expect("draft pool");
    assert_eq!(
        pool.basics,
        [Ab::THUNDER_CLAP, Ab::CINDER_BREW, Ab::DRUNKEN_BRAWLER]
    );
    assert_eq!(pool.ultimate, Ab::PRIMAL_SPLIT);
}

#[test]
fn thunder_clap_hurts_and_slows_the_enemies_around_brewmaster() {
    let (mut s, [b, foe]) = brew(300, 7, &[(Ab::THUNDER_CLAP, 4)]);
    let speed = s.view(foe).move_speed;
    assert_eq!(cast_hits(&mut s, b, Ab::THUNDER_CLAP, foe), [234]);
    s.expect_effect(foe, Ef::THUNDER_CLAP);
    assert_eq!(s.view(foe).move_speed, speed * fx(50) / fx(100));
}

#[test]
fn cinder_brew_douses_and_spell_damage_ignites_it() {
    let (mut s, [b, foe, ally_bb]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER)
            .level(7)
            .skills(&[(Ab::THUNDER_CLAP, 1), (Ab::CINDER_BREW, 4)])
            .held(),
        Seat::dire(HeroId::PUDGE).east(300).held(),
        Seat::rad(HeroId::BRISTLEBACK)
            .offset(300, 150)
            .learn(Ab::QUILL_SPRAY, 1)
            .held(),
    ])
    .build();

    let fpos = s.view(foe).pos;
    s.hero(b)
        .cast_on(Ab::CINDER_BREW, fpos)
        .until_effect(foe, Ef::CINDER_BREW);
    s.advance(0.4.s());
    s.expect_no_effect(foe, Ef::CINDER_BREW_IGNITE);

    // Small physical spell damage (<80 threshold, L1 Quill Spray) must NOT ignite Cinder Brew.
    s.hero(ally_bb).cast(Ab::QUILL_SPRAY).until_cast();
    s.expect_no_effect(foe, Ef::CINDER_BREW_IGNITE);

    // Thunder Clap ignites Cinder Brew; rank 4 deals 28 per beat (300/8 through 27% MR).
    let m = s.checkpoint();
    s.hero(b).cast(Ab::THUNDER_CLAP).until_cast();
    s.expect_effect(foe, Ef::CINDER_BREW_IGNITE);
    s.advance(1.3.s());
    let ticks = ab_hits(&s, b, m, foe, Ab::CINDER_BREW);
    assert!(!ticks.is_empty() && ticks[0] == 28, "got {ticks:?}");
}

#[test]
fn drunken_brawler_cycles_earth_storm_fire_and_brews_up() {
    let (mut s, [b, _]) = brew(2000, 7, &[(Ab::DRUNKEN_BRAWLER, 4)]);
    s.advance(100.ms());
    let earth_armor = s.view(b).armor;

    // Earth -> Storm (loses Earth +9 armor, brews up for 5s).
    s.hero(b).cast(Ab::DRUNKEN_BRAWLER).until_cast();
    assert_eq!(s.view(b).armor, earth_armor - fx(9));
    s.expect_effect(b, Ef::DRUNKEN_BRAWLER);
    s.advance(5.2.s());
    let storm_as = s.view(b).attack_speed;

    // Storm -> Fire (+40 AS), then Fire -> Earth (restores both).
    s.hero(b).cast(Ab::DRUNKEN_BRAWLER).until_cast();
    assert_eq!(s.view(b).attack_speed - storm_as, 40);
    s.hero(b).cast(Ab::DRUNKEN_BRAWLER).until_cast();
    assert_eq!(
        (s.view(b).attack_speed, s.view(b).armor),
        (storm_as, earth_armor)
    );
}

#[test]
fn three_drunken_brawler_taps_from_earth_return_to_earth() {
    let (mut s, [b, _]) = brew(2000, 7, &[(Ab::DRUNKEN_BRAWLER, 4)]);
    s.advance(100.ms());
    let (earth_armor, earth_mr) = (s.view(b).armor, s.view(b).magic_resist);
    for _ in 0..3 {
        s.hero(b).cast(Ab::DRUNKEN_BRAWLER).until_cast();
        s.advance(5.2.s());
    }
    assert_eq!(
        (s.view(b).armor, s.view(b).magic_resist),
        (earth_armor, earth_mr)
    );
}

#[test]
fn the_fire_stance_crits_on_its_own_pseudo_random_streak() {
    let (mut s, [b, foe]) = brew(130, 7, &[(Ab::DRUNKEN_BRAWLER, 4)]);
    s.hero(b)
        .item("item_moon_shard")
        .item("item_hyperstone")
        .item("item_hyperstone");
    s.hero(foe).items(&[ItemId::HEART; 3]);
    for _ in 0..2 {
        s.hero(b).cast(Ab::DRUNKEN_BRAWLER).until_cast();
    }
    let m = s.checkpoint();
    s.hero(b).attack(foe);
    s.wait_until(10.s(), "25 Fire stance attacks land", |s| {
        s.events_for(b)
            .since(m)
            .damaged(foe)
            .by_source_seat(b)
            .by_attack()
            .count()
            >= 25
    });
    let hits = s
        .events_for(b)
        .since(m)
        .damaged(foe)
        .by_source_seat(b)
        .by_attack()
        .amounts();
    let (lo, hi) = (*hits.iter().min().unwrap(), *hits.iter().max().unwrap());
    assert!(
        hi * 10 >= lo * 15,
        "Fire stance 180% crits: min={lo}, max={hi}"
    );
}

#[test]
fn primal_split_makes_three_brewlings_with_the_b17_kits() {
    let (mut s, b, [earth, storm, fire]) = split_at(18, 3);
    assert!(s.view(b).is_out_of_game());
    for (unit, kit) in [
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
    ] {
        let uv = s.unit_view(unit);
        let bar = uv.ability_bar();
        assert_eq!((&bar[..3], bar[5]), (&kit[..], Ab::PRIMAL_SPLIT_CANCEL));
        assert!(bar.len() <= MAX_ABILITY_SLOTS);
        assert_eq!(uv.owner, Some(SlotId(b.index() as u8)));
    }
    assert_eq!(s.unit_view(earth).max_hp, 3000);
    s.expect_effect(earth, Ef::EARTH_ELEMENT);
    s.expect_effect(fire, Ef::PERMANENT_PHASE);
    s.unit(storm)
        .try_cast(Ab::PRIMAL_SPLIT_CANCEL)
        .expect_any_rejected();
}

#[test]
fn only_earth_carries_brewmasters_radiance_and_vladmir() {
    let (mut s, [b, foe]) = brew(2500, 18, &[(Ab::PRIMAL_SPLIT, 3)]);
    s.hero(b).item("item_radiance").item("item_vladmir");
    let brewlings = split(&mut s, b);
    let (mut foes, mut friends) = (Vec::new(), Vec::new());
    for (i, &unit) in brewlings.iter().enumerate() {
        let spot = offset(ARENA_WEST, -2000 + 2000 * i as i32, 1500);
        s.unit(unit).at(spot).hold();
        let fc = s.spawn_demo_melee_creep(foe, Team::Dire, offset(spot, 0, 200));
        let ac = s.spawn_demo_melee_creep(foe, Team::Radiant, offset(spot, 0, -200));
        s.unit(fc).hold();
        s.unit(ac).hold();
        foes.push(fc);
        friends.push(ac);
    }
    s.advance(250.ms());
    for i in 0..3 {
        // Ef(116) = Radiance burn aura, Ef(115) = Vladmir's aura.
        assert_eq!(s.unit_view(foes[i]).has_effect(Ef(116)), i == 0);
        assert_eq!(s.unit_view(friends[i]).has_effect(Ef(115)), i == 0);
    }
}

#[test]
fn the_split_returns_at_the_first_living_brewling_earth_storm_fire() {
    for fallen in 0..3 {
        let (mut s, b, brewlings) = split_at(6, 1);
        let spots: Vec<_> = brewlings.iter().map(|&u| s.unit_view(u).pos).collect();
        for &u in &brewlings[..fallen] {
            s.kill_unit(u);
        }
        s.wait_until(18.s(), "Primal Split ends", |s| !s.view(b).is_out_of_game());
        assert!(dist_units(s.view(b).pos, spots[fallen]) <= 200);
        assert!(brewlings.iter().all(|&u| s.try_unit_view(u).is_none()) && s.is_alive(b));
    }
}

#[test]
fn losing_every_brewling_kills_brewmaster_once_for_the_last_killer() {
    let (mut s, [b, foe, other]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER)
            .level(6)
            .learn(Ab::PRIMAL_SPLIT, 1)
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(2000)
            .items([ItemId::RAPIER; 2])
            .held(),
        Seat::dire(HeroId::AXE)
            .offset(2000, 400)
            .items([ItemId::RAPIER; 2])
            .held(),
    ])
    .build();
    let brewlings = split(&mut s, b);

    // `other` kills Earth and Storm; Brewmaster stays alive until `foe` kills Fire.
    for &u in &brewlings[..2] {
        let p = s.view(other).pos;
        s.unit(u).at(east(p, -100)).hold();
        s.set_hp(u, 100);
        s.hero(other).attack(u);
        s.wait_gone(u);
        s.hero(other).hold();
    }
    assert!(s.is_alive(b));

    let m = s.checkpoint();
    let p = s.view(foe).pos;
    s.unit(brewlings[2]).at(east(p, -100)).hold();
    s.set_hp(brewlings[2], 100);
    s.hero(foe).attack(brewlings[2]);
    s.wait_death(b);
    assert_eq!(s.events_for(b).since(m).deaths().count(), 1);
    assert_eq!(
        (
            s.player(b).deaths,
            s.player(foe).kills,
            s.player(other).kills
        ),
        (1, 1, 0)
    );
}

#[test]
fn an_aegis_brings_brewmaster_back_after_his_last_brewling_falls() {
    let (mut s, [b, _]) = brew(2500, 6, &[(Ab::PRIMAL_SPLIT, 1)]);
    s.hero(b).item(ItemId::AEGIS);
    for u in split(&mut s, b) {
        s.kill_unit(u);
    }
    s.wait_until(2.s(), "Aegis reincarnation", |s| {
        s.player(b).is_reincarnating()
    });
    assert_eq!(s.player(b).deaths, 0);
}

#[test]
fn a_split_seat_earns_xp_once_from_a_kill_beside_a_brewling() {
    let (mut s, [b, foe]) = brew(2500, 6, &[(Ab::PRIMAL_SPLIT, 1)]);
    let [earth, storm, _] = split(&mut s, b);
    let near = east(s.unit_view(storm).pos, 100);
    s.unit(earth).at(east(near, 50)).hold();
    let enemy = s.spawn_demo_melee_creep(foe, Team::Dire, near);
    s.unit(enemy).damage(530, DamageKind::Pure).hold();
    let xp0 = s.player(b).xp;
    s.unit(storm).attack(enemy);
    s.wait_gone(enemy);
    assert_eq!(s.player(b).xp - xp0, 57);
}

#[test]
fn scepter_brewlings_rank_up_and_cancel_returns_brewmaster_early() {
    let (mut s, [b, _]) = brew(2500, 18, &[(Ab::PRIMAL_SPLIT, 3)]);
    s.hero(b).scepter();
    let [earth, storm, _] = split(&mut s, b);
    assert_eq!(s.unit_view(earth).max_hp, 3800);
    let at = s.unit_view(earth).pos;
    s.unit(storm)
        .try_cast(Ab::PRIMAL_SPLIT_CANCEL)
        .expect_any_rejected();
    s.advance(3.1.s());
    s.unit(storm).cast(Ab::PRIMAL_SPLIT_CANCEL).until_cast();
    s.wait_until(1.s(), "Brewmaster returns early", |s| {
        !s.view(b).is_out_of_game()
    });
    assert!(dist_units(s.view(b).pos, at) <= 200 && s.try_unit_view(earth).is_none());
}

#[test]
fn storm_and_earth_spells_disable_and_wind_walk_hides() {
    let (mut s, [b, foe]) = brew(400, 18, &[(Ab::PRIMAL_SPLIT, 3)]);
    s.hero(foe).item(ItemId::HEART);
    let [earth, storm, fire] = split(&mut s, b);
    for u in [earth, storm, fire] {
        s.unit(u).hold();
    }

    s.unit(earth).cast_on(Ab::HURL_BOULDER, foe).until_cast();
    s.wait_status(foe, StatusFlags::STUNNED);
    s.wait_status_end(foe, StatusFlags::STUNNED);

    s.unit(storm).cast_on(Ab::STORM_CYCLONE, foe).until_cast();
    s.expect_effect(foe, Ef::STORM_CYCLONE);
    s.hero(b).control(storm, ControlKind::Disarm, 10.s());
    s.unit(storm).cast(Ab::WIND_WALK).until_cast();
    s.expect_effect(storm, Ef::WIND_WALK);
    s.wait_until(1.5.s(), "Storm Wind Walk invis", |s| {
        s.unit_view(storm).is_invisible()
    });

    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, east(s.unit_view(fire).pos, 100));
    s.unit(creep).hold();
    assert_eq!(
        ab_hits_over(&mut s, b, creep, Ab::PERMANENT_IMMOLATION, 1.05.s()),
        [75]
    );
}

#[test]
fn liquid_courage_answers_four_hundred_damage_within_its_window() {
    let (mut s, [b, bane]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER).level(10).held(),
        Seat::dire(HeroId::BANE)
            .east(300)
            .level(10)
            .learn(Ab::BRAIN_SAP, 4)
            .held(),
    ])
    .build();
    trigger_courage(&mut s, bane, b);
    s.expect_effect(b, Ef::LIQUID_COURAGE);
    s.wait_effect_end(b, Ef::LIQUID_COURAGE);
}

#[test]
fn reset_hero_during_the_split_returns_brewmaster_and_retires_the_brewlings() {
    let (mut s, b, brewlings) = split_at(6, 1);
    s.hero(b).reset_hero();
    assert!(s.try_view(b).is_some() && brewlings.iter().all(|&u| s.try_unit_view(u).is_none()));
    assert_eq!(s.view(b).ability_level(Ab::PRIMAL_SPLIT), Some(0));
}

#[test]
fn brewlings_are_level_seven_at_the_first_rank_and_eight_above() {
    for (rank, expected) in [(1, 7), (2, 8), (3, 8)] {
        let (s, _, brewlings) = split_at(18, rank);
        for u in brewlings {
            assert_eq!(s.unit_view(u).level, expected);
        }
    }
}

#[test]
fn brewlings_carry_their_npc_units_resistances_and_mana_regeneration() {
    let (s, _, [earth, storm, fire]) = split_at(18, 3);
    assert_eq!(s.unit_view(earth).magic_resist, Fixed::from_ratio(6, 10));
    assert_eq!(s.unit_view(storm).magic_resist, Fixed::from_ratio(1, 4));
    let eps = Fixed::from_ratio(1, 1000);
    assert_fixed_near(s.unit_view(earth).mana_regen, fx(2), eps, "earth regen");
    assert_fixed_near(
        s.unit_view(storm).mana_regen,
        Fixed::from_ratio(3, 2),
        eps,
        "storm regen",
    );
    assert_fixed_near(
        s.unit_view(fire).mana_regen,
        Fixed::from_ratio(3, 2),
        eps,
        "fire regen",
    );
}

#[test]
fn chen_cannot_persuade_an_enemy_brewling_mid_split() {
    let (mut s, [b, chen]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER)
            .level(18)
            .learn(Ab::PRIMAL_SPLIT, 3)
            .held(),
        Seat::dire(HeroId::CHEN)
            .east(400)
            .level(25)
            .learn(Ab::HOLY_PERSUASION, 4)
            .shard()
            .held(),
    ])
    .build();
    let [earth, storm, _] = split(&mut s, b);
    for u in [earth, storm] {
        let cpos = s.view(chen).pos;
        s.unit(u).at(east(cpos, -150)).hold();
        assert_cast_on_refused(&mut s, chen, Ab::HOLY_PERSUASION, u, 0.35.s());
        assert_eq!(
            (s.unit_view(u).team, s.unit_view(u).owner),
            (Team::Radiant, Some(SlotId(b.index() as u8)))
        );
    }
    assert!(s.view(b).is_out_of_game());
}

#[test]
fn the_fear_talent_makes_an_ignited_unit_run() {
    for talent in [false, true] {
        let (mut s, [b, foe]) = brew(300, 25, &[(Ab::THUNDER_CLAP, 1), (Ab::CINDER_BREW, 4)]);
        if talent {
            s.hero(b).talent(TalentSlot(6));
        }
        let fpos = s.view(foe).pos;
        s.hero(b)
            .cast_on(Ab::CINDER_BREW, fpos)
            .until_effect(foe, Ef::CINDER_BREW);
        s.hero(b).cast(Ab::THUNDER_CLAP).until_cast();
        s.expect_effect(foe, Ef::CINDER_BREW_IGNITE);
        assert_eq!(s.view(foe).is_feared(), talent);
    }
}

#[test]
fn cinder_dash_moves_both_bodies_and_damages_on_arrival() {
    let mid = Vec2::from_ints(8192, 8192);
    for vector in [false, true] {
        let (mut s, [b, foe]) = brew(2500, 18, &[(Ab::PRIMAL_SPLIT, 3)]);
        s.hero(b).at(mid).hold();
        let [_, _, fire] = split(&mut s, b);
        let creep_at = east(mid, 140);
        let creep = s.spawn_demo_melee_creep(foe, Team::Dire, creep_at);
        s.hero(b)
            .control(fire, ControlKind::Disarm, 10.s())
            .control(creep, ControlKind::Disarm, 10.s());
        s.unit(fire).at(mid).hold();
        s.unit(creep).at(creep_at).hold();
        let (fire_at, start) = (s.unit_view(fire).pos, s.unit_view(creep).pos);

        let m = s.checkpoint();
        if vector {
            s.unit(fire)
                .cast_vector(Ab::CINDER_DASH, creep, offset(start, 0, 600))
                .until_cast();
        } else {
            s.unit(fire).cast_on(Ab::CINDER_DASH, creep).until_cast();
        }
        s.advance(0.3.s());
        assert_eq!(ab_dmg(&s, b, m, creep, Ab::CINDER_DASH), 0);
        assert_eq!(
            wait_ab_hits(&mut s, b, m, creep, Ab::CINDER_DASH, 1.s()),
            [150]
        );
        let (exp_fire, exp_creep) = if vector {
            (offset(fire_at, 0, 600), offset(start, 0, 600))
        } else {
            (east(fire_at, -600), east(start, -600))
        };
        assert_eq!(
            (s.unit_view(fire).pos, s.unit_view(creep).pos),
            (exp_fire, exp_creep)
        );
        let cast_t = s
            .events_for(b)
            .since(m)
            .casts()
            .ability(Ab::CINDER_DASH)
            .first_time()
            .unwrap();
        let hit_t = s
            .events_for(b)
            .since(m)
            .damaged(creep)
            .by(Ab::CINDER_DASH)
            .times()[0];
        assert_eq!(hit_t - cast_t, 0.5.s());
    }
}

#[test]
fn toggling_a_drafted_spell_does_not_brew_up() {
    let (mut s, [b, _]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::new(
                SlotId(0),
                vec![
                    Ab::DRUNKEN_BRAWLER,
                    Ab::ROT,
                    Ab::THUNDER_CLAP,
                    Ab::PRIMAL_SPLIT,
                ],
            ),
            DraftedKit::new(
                SlotId(1),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
        ])
        .seats([
            Seat::rad(HeroId::BREWMASTER)
                .at(ARENA_WEST)
                .level(6)
                .skills(&[
                    (Ab::DRUNKEN_BRAWLER, 1),
                    (Ab::ROT, 1),
                    (Ab::THUNDER_CLAP, 1),
                ])
                .held(),
            Seat::dire(HeroId::PUDGE).east(600),
        ])
        .build();
    let armor0 = s.view(b).armor;
    s.hero(b).cast(Ab::ROT);
    s.wait_effect(b, Ef::ROT);
    assert_eq!(s.view(b).armor, armor0);
    s.hero(b).cast(Ab::THUNDER_CLAP).until_cast();
    assert!(s.view(b).armor > armor0);
}

#[test]
fn the_cinder_brew_barrel_strikes_enemies_on_its_path_and_douses_the_spill() {
    let (mut s, [b, _]) = brew(2500, 7, &[(Ab::CINDER_BREW, 4)]);
    let from = s.view(b).pos;
    let on_path = s.spawn_demo_melee_creep(b, Team::Dire, east(from, 300));
    let beside_path = s.spawn_demo_melee_creep(b, Team::Dire, offset(from, 300, 225));
    let in_spill = s.spawn_demo_melee_creep(b, Team::Dire, offset(from, 900, 300));
    for c in [on_path, beside_path, in_spill] {
        s.unit(c).hold();
    }

    let m = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::CINDER_BREW, east(from, 900))
        .until_hit_on(on_path);
    s.hero(b).hold();
    s.expect_effect(on_path, Ef::CINDER_BREW);
    s.expect_effect(beside_path, Ef::CINDER_BREW);
    assert_eq!(s.events_for(b).since(m).damaged(on_path).total(), 117);
    s.expect_no_effect(in_spill, Ef::CINDER_BREW);

    s.wait_effect(in_spill, Ef::CINDER_BREW);
    assert_eq!(s.events_for(b).since(m).damaged(on_path).total(), 117);
    assert_eq!(s.events_for(b).since(m).damaged(beside_path).total(), 0);
    assert_eq!(s.events_for(b).since(m).damaged(in_spill).total(), 0);
}

#[test]
fn igniting_cinder_brew_extends_the_douse_by_its_extra_duration() {
    let (mut s, [b, foe]) = brew(300, 7, &[(Ab::THUNDER_CLAP, 1), (Ab::CINDER_BREW, 4)]);
    let fpos = s.view(foe).pos;
    s.hero(b)
        .cast_on(Ab::CINDER_BREW, fpos)
        .until_effect(foe, Ef::CINDER_BREW);
    s.advance(0.5.s());
    let left_before = s.view(foe).effect_remaining(Ef::CINDER_BREW).unwrap();
    let t0 = s.game_time();
    s.hero(b).cast(Ab::THUNDER_CLAP).until_cast();
    let douse = s.view(foe).effect_remaining(Ef::CINDER_BREW).unwrap();
    let burn = s
        .view(foe)
        .effect_remaining(Ef::CINDER_BREW_IGNITE)
        .unwrap();
    let expected = left_before.saturating_sub(s.game_time().saturating_sub(t0)) + 3.s();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(douse, expected, 0.ms(), "ignite extends douse +3s");
    assert_eq!(burn, douse);
}

#[test]
fn liquid_courage_is_a_passive_without_the_shard() {
    let (s, [b, _]) = brew(2000, 30, &[]);
    let row = s.view(b).ability(Ab::LIQUID_COURAGE);
    assert!(row.passive && row.mana_cost == Some(0));
}

#[test]
fn the_shard_makes_liquid_courage_a_castable_unit_target_ability_of_range_800_for_50_mana() {
    let (s, b, _, _) = drink_scenario(200);
    let r = s.view(b).ability(Ab::LIQUID_COURAGE);
    assert!(!r.passive && r.aim == Aim::Unit && r.range == Some(800) && r.mana_cost == Some(50));
}

#[test]
fn a_drink_spends_50_mana_and_15_seconds_at_once_and_buffs_the_ally_when_the_missile_lands() {
    let (mut s, b, _, ally) = drink_scenario(790);
    let (mana0, t0) = (s.view(b).mana, s.game_time());
    s.hero(b).cast_on(Ab::LIQUID_COURAGE, ally).until_cast();
    let cd = s.view(b).ability_cooldown_remaining(Ab::LIQUID_COURAGE);
    assert!(cd > 14.5.s() && cd <= 15.s());
    assert!((48..=51).contains(&(mana0 - s.view(b).mana)));
    s.expect_no_effect(ally, Ef::LIQUID_COURAGE);
    s.wait_effect(ally, Ef::LIQUID_COURAGE);
    assert_duration_approx(
        s.game_time().saturating_sub(t0),
        0.79.s(),
        120.ms(),
        "790u at 1000u/s",
    );
}

#[test]
fn a_drink_gives_the_ally_25_percent_status_resistance_3_percent_regeneration_and_toggling_speed() {
    let (mut s, b, _, ally) = drink_scenario(200);
    let (ms0, r0, hp0) = (
        s.view(ally).move_speed,
        s.view(ally).hp_regen,
        s.view(ally).max_hp,
    );
    s.hero(b)
        .cast_on(Ab::LIQUID_COURAGE, ally)
        .until_effect(ally, Ef::LIQUID_COURAGE);
    assert_eq!(s.view(ally).status_resist, Fixed::from_ratio(1, 4));
    assert_eq!(s.view(ally).move_speed, ms0.mul_ratio(150, 100));
    assert_fixed_near(
        s.view(ally).hp_regen - r0,
        fx(hp0) * Fixed::from_ratio(3, 100),
        Fixed::from_ratio(1, 4),
        "3% regen",
    );
    s.advance(1.s());
    assert_eq!(s.view(ally).move_speed, ms0.mul_ratio(90, 100));
    s.advance(1.s());
    assert_eq!(s.view(ally).move_speed, ms0.mul_ratio(150, 100));
}

#[test]
fn a_drink_lasts_five_seconds_from_the_landing() {
    let (mut s, b, _, ally) = drink_scenario(200);
    s.hero(b)
        .cast_on(Ab::LIQUID_COURAGE, ally)
        .until_effect(ally, Ef::LIQUID_COURAGE);
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(ally).effect_duration(Ef::LIQUID_COURAGE).unwrap(),
        5.s(),
        0.ms(),
        "5s",
    );
    s.advance(4.85.s());
    s.expect_effect(ally, Ef::LIQUID_COURAGE);
    s.wait_effect_end(ally, Ef::LIQUID_COURAGE);
}

#[test]
fn a_drink_on_itself_lands_at_once_with_the_regeneration() {
    let (mut s, b, _, _) = drink_scenario(200);
    let regen0 = s.view(b).hp_regen;
    s.hero(b).cast_on(Ab::LIQUID_COURAGE, b).until_cast();
    s.expect_effect(b, Ef::LIQUID_COURAGE);
    assert!(s.view(b).hp_regen > regen0 && s.view(b).status_resist == Fixed::from_ratio(1, 4));
}

#[test]
fn a_drink_is_refused_at_an_enemy_hero_and_at_a_creep() {
    let (mut s, b, foe, _) = drink_scenario(200);
    s.hero(foe).at(arena_east(300));
    let creep = s.spawn_demo_melee_creep(b, Team::Radiant, offset(ARENA_WEST, 0, 300));
    s.hero(b)
        .try_cast_on(Ab::LIQUID_COURAGE, foe)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(b)
        .try_cast_on(Ab::LIQUID_COURAGE, creep)
        .expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn a_drink_reaches_a_spell_immune_ally() {
    let (mut s, b, _, ally) = drink_scenario(200);
    s.activate_bkb(ally);
    s.hero(b)
        .cast_on(Ab::LIQUID_COURAGE, ally)
        .until_effect(ally, Ef::LIQUID_COURAGE);
}

#[test]
fn a_second_drink_renews_the_window_and_the_speed_toggle_runs_on() {
    let (mut s, b, _, ally) = drink_scenario(200);
    s.hero(b)
        .cast_on(Ab::LIQUID_COURAGE, ally)
        .until_effect(ally, Ef::LIQUID_COURAGE);
    s.advance(1.35.s());
    let slow_speed = s.view(ally).move_speed;
    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::LIQUID_COURAGE, ally)
        .until_cast();
    s.advance(0.35.s());
    assert!(s.view(ally).effect_remaining(Ef::LIQUID_COURAGE).unwrap() > 4.3.s());
    assert_eq!(s.view(ally).move_speed, slow_speed);
}

#[test]
fn damage_that_triggers_the_passive_in_a_drink_drops_the_regeneration_and_keeps_the_toggle() {
    let (mut s, b, bane, _) = drink_scenario(200);
    s.hero(bane).at(arena_east(350)).hold();
    let (ms0, regen0) = (s.view(b).move_speed, s.view(b).hp_regen);
    s.hero(b).cast_on(Ab::LIQUID_COURAGE, b).until_cast();
    s.advance(1.4.s());
    let toggled_ms = s.view(b).move_speed;
    assert_eq!(toggled_ms, ms0.mul_ratio(90, 100));

    trigger_courage(&mut s, bane, b);
    assert_eq!(
        (s.view(b).hp_regen, s.view(b).move_speed),
        (regen0, toggled_ms)
    );
    assert_eq!(s.view(b).status_resist, Fixed::from_ratio(1, 4));
    assert!(s.view(b).effect_remaining(Ef::LIQUID_COURAGE).unwrap() > 4.7.s());
}

#[test]
fn a_drink_during_the_triggered_window_adds_the_regeneration_and_renews_it() {
    let (mut s, b, bane, _) = drink_scenario(200);
    s.hero(bane).at(arena_east(350)).hold();
    let regen0 = s.view(b).hp_regen;
    trigger_courage(&mut s, bane, b);
    assert_eq!(s.view(b).hp_regen, regen0);
    s.advance(2.s());
    s.hero(b).cast_on(Ab::LIQUID_COURAGE, b).until_cast();
    assert!(s.view(b).hp_regen > regen0);
    assert!(s.view(b).effect_remaining(Ef::LIQUID_COURAGE).unwrap() > 4.8.s());
}

#[test]
fn the_shard_makes_the_damage_trigger_raise_speed_by_50_percent_with_no_regeneration() {
    let (mut s, b, bane, _) = drink_scenario(200);
    s.hero(bane).at(arena_east(350)).hold();
    let (ms0, regen0) = (s.view(b).move_speed, s.view(b).hp_regen);
    trigger_courage(&mut s, bane, b);
    assert_eq!(
        (s.view(b).move_speed, s.view(b).hp_regen),
        (ms0.mul_ratio(150, 100), regen0)
    );
}

#[test]
fn a_drink_in_flight_lands_on_an_ally_that_turned_invulnerable_and_after_the_caster_died() {
    let (mut s, b, _, ally) = drink_scenario(790);
    s.hero(ally).item(ItemId::CYCLONE);
    s.hero(b).cast_on(Ab::LIQUID_COURAGE, ally).until_cast();
    s.advance(0.3.s());
    s.hero(ally).use_item_on(ItemId::CYCLONE, ally);
    s.hero(b).suicide();
    s.expect_no_effect(ally, Ef::LIQUID_COURAGE);
    s.wait_effect(ally, Ef::LIQUID_COURAGE);
    assert_eq!(s.view(ally).status_resist, Fixed::from_ratio(1, 4));
}

#[test]
fn a_drink_is_refused_at_an_invulnerable_ally_and_costs_nothing() {
    let (mut s, b, _, ally) = drink_scenario(200);
    s.hero(ally)
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, ally);
    assert!(s.view(ally).is_invulnerable());
    let mana0 = s.view(b).mana;
    assert_cast_on_refused(&mut s, b, Ab::LIQUID_COURAGE, ally, 0.5.s());
    s.expect_no_effect(ally, Ef::LIQUID_COURAGE);
    assert_eq!(s.view(b).mana, mana0);
    assert!(s.view(b).ability_ready(Ab::LIQUID_COURAGE));
}

#[test]
fn brewmaster_late_ignited_cinder_brew_compresses_all_eight_burn_ticks_into_remaining_duration() {
    let (mut s, [b, _]) = brew(1500, 1, &[(Ab::CINDER_BREW, 1), (Ab::THUNDER_CLAP, 1)]);
    let at = arena_east(220);
    let wildkin = s.spawn_demo_neutral_at(b, NeutralKind::EnragedWildkin, at);
    assert_eq!(s.unit_view(wildkin).magic_resist, Fixed::ZERO);

    s.hero(b)
        .cast_on(Ab::CINDER_BREW, at)
        .until_effect(wildkin, Ef::CINDER_BREW);
    s.advance(2.5.s());
    let m = s.checkpoint();
    s.hero(b).cast(Ab::THUNDER_CLAP).until_cast();
    s.advance(6.5.s());
    let q = s
        .events_for(b)
        .since(m)
        .damaged(wildkin)
        .by(Ab::CINDER_BREW)
        .kind(DamageKind::Magical);
    let (amounts, times) = (q.amounts(), q.times());
    assert_eq!(amounts, [10; 8]);
    assert!(
        times
            .windows(2)
            .all(|w| (520.ms()..=780.ms()).contains(&w[1].saturating_sub(w[0])))
    );
}

#[test]
fn cinder_dash_pulls_target_and_fire_brewling_along_the_aimed_vector() {
    let (mut s, [b, axe]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER)
            .level(6)
            .learn(Ab::PRIMAL_SPLIT, 1),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .build();
    let [_, _, fire] = split(&mut s, b);
    let pull = Vec2::from_ints(0, 400);
    s.unit(fire).at(ARENA_WEST);
    s.hero(axe).at(arena_east(120));
    let (fire_start, axe_start) = (s.unit_view(fire).pos, s.view(axe).pos);
    s.unit(fire)
        .cast_vector(Ab::CINDER_DASH, axe, offset(axe_start, 0, 600))
        .until_cast();
    s.advance(0.5.s());
    let eps = Fixed::from_ratio(1, 100);
    let near = |a: Vec2, b: Vec2| (a.x - b.x).abs() < eps && (a.y - b.y).abs() < eps;
    assert!(near(s.view(axe).pos, axe_start + pull));
    assert!(near(s.unit_view(fire).pos, fire_start + pull));
}

#[test]
fn fire_brewling_gains_brewmasters_fire_stance_attack_speed() {
    let fire_as = |brawler: u8| {
        let skills: &[(Ab, u8)] = if brawler > 0 {
            &[(Ab::PRIMAL_SPLIT, 1), (Ab::DRUNKEN_BRAWLER, brawler)]
        } else {
            &[(Ab::PRIMAL_SPLIT, 1)]
        };
        let (mut s, [b, _]) = brew(1200, 12, skills);
        let [_, _, fire] = split(&mut s, b);
        s.unit_view(fire).attack_speed
    };
    assert_eq!(fire_as(4) - fire_as(0), 40);
}

#[test]
fn earth_element_resists_eighty_percent_of_thunder_clap_slow() {
    let (mut s, [b1, b2]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER)
            .level(6)
            .learn(Ab::PRIMAL_SPLIT, 1),
        Seat::dire(HeroId::BREWMASTER)
            .at(ARENA_EAST)
            .level(12)
            .learn(Ab::THUNDER_CLAP, 4),
    ])
    .build();
    let [earth, _, _] = split(&mut s, b1);
    let (base, at) = (s.unit_view(earth).move_speed, s.unit_view(earth).pos);
    s.hero(b2)
        .at(east(at, 150))
        .cast(Ab::THUNDER_CLAP)
        .until_effect(earth, Ef::THUNDER_CLAP);
    assert_fixed_near(
        s.unit_view(earth).move_speed,
        base * Fixed::from_ratio(90, 100),
        Fixed::from_ratio(1, 100),
        "80% slow resist",
    );
}

#[test]
fn scepter_primal_split_brewlings_receive_brewed_up_bonus() {
    let (mut s, [b, _]) = brew(600, 18, &[(Ab::DRUNKEN_BRAWLER, 4), (Ab::PRIMAL_SPLIT, 3)]);
    s.hero(b).scepter();
    let [earth, _, _] = split(&mut s, b);
    assert_eq!(s.unit_view(earth).armor, Fixed::from_ratio(63, 2));
}

#[test]
fn scepter_primal_split_cancel_starts_with_three_second_cooldown() {
    let (mut s, [b, _]) = brew(600, 18, &[(Ab::PRIMAL_SPLIT, 3)]);
    s.hero(b).scepter();
    let [earth, _, _] = split(&mut s, b);
    let cd = s
        .unit_view(earth)
        .ability_cooldown_remaining(Ab::PRIMAL_SPLIT_CANCEL);
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(cd, 3.s(), 0.ms(), "Scepter Cancel 3s CD");
}

#[test]
fn fire_brewling_crit_inherits_brewmaster_level_25_stance_talent() {
    let (mut s, [b, axe]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER)
            .level(25)
            .skills(&[(Ab::DRUNKEN_BRAWLER, 4), (Ab::PRIMAL_SPLIT, 3)])
            .talent(TalentSlot(7)),
        Seat::dire(HeroId::AXE)
            .east(150)
            .level(25)
            .items([ItemId::HEART; 4]),
    ])
    .build();
    s.hero(axe).root_self(25.s()).disarm_self(25.s());

    let [earth, storm, fire] = split(&mut s, b);
    for u in [earth, storm] {
        s.unit(u).move_to(arena_offset(-1200, 0));
    }

    let m = s.checkpoint();
    s.unit(fire).attack(axe);
    let find_hits = |s: &TestServer| {
        let q = s
            .events_for(b)
            .since(m)
            .damaged(axe)
            .by_source(fire.id())
            .kind(DamageKind::Physical);
        let crit = q.critical().amounts().into_iter().next();
        (
            crit.and_then(|c| q.amounts().into_iter().find(|&a| a < c)),
            crit,
        )
    };
    s.wait_until(17.5.s(), "Fire Brewling normal + crit", |s| {
        let (n, c) = find_hits(s);
        n.is_some() && c.is_some()
    });
    let (Some(n), Some(c)) = find_hits(&s) else {
        unreachable!()
    };
    assert!(
        c * 100 >= n * 240 && c * 100 <= n * 300,
        "L25 ~270%: n={n}, c={c}"
    );
}

#[test]
fn drunken_brawler_brewed_up_extension_defers_hangover_start() {
    let skills = [
        (Ab::DRUNKEN_BRAWLER, 4),
        (Ab::THUNDER_CLAP, 4),
        (Ab::CINDER_BREW, 1),
    ];
    let (mut s, [b, _]) = brew(1200, 12, &skills);
    let armor0 = s.view(b).armor.to_int();
    s.hero(b).cast(Ab::THUNDER_CLAP).until_cast();
    s.wait_until(1.s(), "Brewed Up active", |s| {
        s.view(b).armor.to_int() >= armor0 + 12
    });
    let t0 = s.game_time();
    s.advance(1.s());
    s.hero(b)
        .cast_on(Ab::CINDER_BREW, arena_east(300))
        .until_cast();
    s.wait_until(8.s(), "extended Brewed Up expires", |s| {
        s.view(b).armor.to_int() <= armor0
    });
    let dur = s.game_time().saturating_sub(t0);
    assert!(dur >= 6.8.s() && dur <= 7.3.s(), "got {dur:?}");

    // 7.5s after expiry is still inside the 9.0s Hangover (past unshifted 5s+9s=14s).
    s.advance(7.5.s());
    s.hero(b).cast(Ab::THUNDER_CLAP).until_cast();
    s.advance(0.7.s());
    assert!(s.view(b).armor.to_int() <= armor0 + 1);
}

#[test]
fn brewmaster_brewed_up_grants_plus_150_pct_stance_power() {
    let (mut s, [b, _]) = brew(250, 14, &[]);
    s.hero(b).max_abilities();
    let armor0 = s.view(b).armor;
    s.hero(b)
        .cast_on(Ab::CINDER_BREW, arena_east(80))
        .until_cast();
    s.wait_until(2.s(), "Brewed Up raises armor", |s| {
        s.view(b).armor > armor0
    });
    // Fixed-point arithmetic gives the value exactly.
    assert_fixed_near(
        s.view(b).armor - armor0,
        Fixed::from_ratio(27, 2),
        Fixed::ZERO,
        "+150% Earth armor",
    );
}
