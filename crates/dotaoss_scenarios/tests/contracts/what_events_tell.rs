//! Things that happen in the match and that a client has to be told of to show them: every heal,
//! blast, missile, payment and buyback, each with what caused it. Read off Dota 7.42a (build
//! 7029), whose client shows or plays all of these.

use dotaoss_proto::{
    AbilityId as Ab, EntityId, EventKind, HeroId, Inflictor, ObjectiveKind, RuneSet, Team, Ticks,
    UnitKind, UnitView, UpgradeKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::{
    frames,
    helpers::{kill_roshan, pt},
};
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

/// The heroes that `viewer` was told `ability` healed, in the order it was told.
fn healed_by(s: &TestServer, viewer: SeatHandle, since: Checkpoint, ability: Ab) -> Vec<EntityId> {
    let inflicted = Some(Inflictor::Ability(ability));
    s.events_for(viewer)
        .since(since)
        .all()
        .filter_map(|told| match told.kind {
            EventKind::Healed {
                target, inflictor, ..
            } if inflictor == inflicted => Some(target),
            _ => None,
        })
        .collect()
}

#[test]
#[ignore = "pv3 RED: none of the heals of a Shadow Wave is told (live: Dazzle and the four allies of the chain are healed on one tick, by 145 each; dotaoss heals all five and tells of none)"]
fn a_shadow_wave_tells_of_every_heal_in_the_order_of_its_chain() {
    let ally = |dx| Seat::rad(HeroId::AXE).level(7).at(arena_east(dx));
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(7)
            .at(ARENA_WEST)
            .learn(Ab::SHADOW_WAVE, 4),
        ally(300),
        ally(600),
        ally(900),
        ally(1200),
    ])
    .passive()
    .build();
    for seat in seats {
        s.set_hp(seat, 200);
    }
    let start = s.checkpoint();
    s.hero(seats[0])
        .cast_on(Ab::SHADOW_WAVE, seats[1])
        .until_cast();
    s.advance(100.ms());
    // Control: the wave healed all five.
    for seat in seats {
        assert!(s.view(seat).hp >= 345, "healed to {}", s.view(seat).hp);
    }
    let chain = seats.map(|seat| s.view(seat).id);
    assert_eq!(healed_by(&s, seats[0], start, Ab::SHADOW_WAVE), chain);
}

/// The inflictors of the missiles that `viewer` was told `thrower` let go.
fn missiles_told(
    s: &TestServer,
    viewer: SeatHandle,
    since: Checkpoint,
    thrower: SeatHandle,
) -> Vec<Option<Inflictor>> {
    let thrower = s.entity_of(viewer, thrower).expect("the thrower is seen");
    s.events_for(viewer)
        .since(since)
        .all()
        .filter_map(|told| match &told.kind {
            EventKind::ProjectileLaunched {
                source, inflictor, ..
            } if source.as_deref() == Some(&thrower) => Some(*inflictor),
            _ => None,
        })
        .collect()
}

#[test]
fn the_missile_of_an_orb_attack_names_its_orb() {
    let told = [
        (HeroId::CLINKZ, Ab::SEARING_ARROWS),
        (HeroId::SILENCER, Ab::GLAIVES_OF_WISDOM),
        (HeroId::OBSIDIAN_DESTROYER, Ab::ARCANE_ORB),
    ]
    .map(|(hero, orb)| {
        let (mut s, [archer, foe]) = TestServer::arena([
            Seat::rad(hero).level(7).at(ARENA_WEST).learn(orb, 4),
            Seat::dire(HeroId::AXE).level(7).east(400),
        ])
        .passive()
        .build();
        // Control: a plain attack is told as a missile that names no spell.
        let start = s.checkpoint();
        s.hero(archer).attack(foe).until_hit_on(foe);
        s.hero(archer).stop();
        assert_eq!(missiles_told(&s, archer, start, archer)[0], None);
        s.advance(2.s());
        let start = s.checkpoint();
        s.hero(archer).cast_on(orb, foe);
        s.advance(1.5.s());
        s.hero(archer).stop();
        let missiles = missiles_told(&s, archer, start, archer);
        (missiles[0], Some(Inflictor::Ability(orb)))
    });
    for (missile, orb) in told {
        assert_eq!(missile, orb);
    }
}

#[test]
fn orb_attack_missiles_project_inflictor_for_manual_and_autocast_with_replay_parity() {
    use dotaoss_proto::ItemId;

    let observe_in_flight =
        |s: &mut TestServer, viewer: SeatHandle, thrower: SeatHandle, wanted: Option<Inflictor>| {
            let src = s.entity_of(viewer, thrower).expect("thrower visible");
            let mut saw: Option<(Option<Inflictor>, bool)> = None;
            for _ in 0..45 {
                if let Some(shot) = s
                    .view_of(viewer)
                    .projectiles
                    .iter()
                    .find(|p| p.source == Some(src) && p.inflictor == wanted)
                {
                    saw = Some((shot.inflictor, shot.model.is_some()));
                    break;
                }
                s.advance(s.ticks_to_dur(Ticks::new(1)));
            }
            saw
        };

    for (hero, orb) in [
        (HeroId::ANCIENT_APPARITION, Ab::CHILLING_TOUCH),
        (HeroId::DROW_RANGER, Ab::FROST_ARROWS),
        (HeroId::SILENCER, Ab::GLAIVES_OF_WISDOM),
        (HeroId::JAKIRO, Ab::LIQUID_FIRE),
    ] {
        let (mut s, [archer, foe]) = TestServer::arena([
            Seat::rad(hero).level(7).at(ARENA_WEST).learn(orb, 4),
            Seat::dire(HeroId::AXE)
                .level(18)
                .east(480)
                .item(ItemId::HEART)
                .item(ItemId::HEART),
        ])
        .passive()
        .with_replay_parity()
        .build();
        s.advance(100.ms());
        let replay_mark = s.checkpoint();
        let want_orb = Some(Inflictor::Ability(orb));

        // 1. Plain attack (autocast off): inflictor None, default attack model Some(..).
        let plain_mark = s.checkpoint();
        s.hero(archer).attack(foe);
        let plain_view = observe_in_flight(&mut s, archer, archer, None)
            .expect("plain attack missile visible in ProjectileView");
        s.hero(archer).stop();
        s.advance(600.ms());
        assert_eq!(plain_view, (None, true), "{hero:?} plain attack view");
        let plain_events = missiles_told(&s, archer, plain_mark, archer);
        assert!(
            !plain_events.is_empty() && plain_events.iter().all(|inf| inf.is_none()),
            "{hero:?} plain attack events must carry inflictor None: {plain_events:?}"
        );

        // 2. Manual single-cast orb attack: ProjectileView and ProjectileLaunched name the orb
        // with model None (orb particle replaces the hero's default attack missile).
        s.hero(archer).refresh_hero(true, true);
        s.advance(100.ms());
        let manual_mark = s.checkpoint();
        s.hero(archer).cast_on(orb, foe);
        let manual_view = observe_in_flight(&mut s, archer, archer, want_orb)
            .expect("manual orb missile visible in ProjectileView");
        s.hero(archer).stop();
        s.advance(600.ms());
        assert_eq!(manual_view, (want_orb, false), "{hero:?} manual orb view");
        let manual_events = missiles_told(&s, archer, manual_mark, archer);
        assert!(
            manual_events.contains(&want_orb),
            "{hero:?} manual orb launch event must name {orb:?}: {manual_events:?}"
        );

        // 3. Autocast orb attack: toggling autocast and issuing a normal attack order projects
        // the same orb inflictor in both ProjectileView and ProjectileLaunched.
        s.hero(archer).refresh_hero(true, true);
        s.advance(100.ms());
        let auto_mark = s.checkpoint();
        s.hero(archer).toggle_auto(orb).attack(foe);
        let auto_view = observe_in_flight(&mut s, archer, archer, want_orb)
            .expect("autocast orb missile visible in ProjectileView");
        s.hero(archer).stop();
        s.advance(600.ms());
        assert_eq!(auto_view, (want_orb, false), "{hero:?} autocast orb view");
        let auto_events = missiles_told(&s, archer, auto_mark, archer);
        assert!(
            auto_events.contains(&want_orb),
            "{hero:?} autocast orb launch event must name {orb:?}: {auto_events:?}"
        );

        // 4. Full live vs replay parity across every tick, ProjectileView, and event.
        s.assert_all_replay_parity_since(replay_mark);
    }
}

/// Throws one Moon Glaive at an enemy with another `gap` units behind him.
fn glaive_over(gap: i32) -> (TestServer, [SeatHandle; 3], Checkpoint) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(12)
            .at(ARENA_WEST)
            .learn(Ab::MOON_GLAIVE, 1),
        Seat::dire(HeroId::AXE).level(25).east(300),
        Seat::dire(HeroId::AXE).level(25).east(300 + gap),
    ])
    .passive()
    .build();
    let start = s.checkpoint();
    s.hero(seats[0]).attack(seats[1]).until_hit_on(seats[1]);
    s.hero(seats[0]).stop();
    (s, seats, start)
}

#[test]
#[ignore = "pv3 RED: a Moon Glaive strikes its next target one tick later however far it has to go (live act 4, 6, 10, 13 and 16 ticks over 120, 200, 300, 400 and 490 units, its missile's 900 units a second; dotaoss 1 every time)"]
fn a_moon_glaive_bounces_at_the_speed_of_its_missile() {
    let ticks = [120, 200, 300, 400, 490].map(|gap| {
        let (mut s, [luna, first, second], start) = glaive_over(gap);
        s.advance(1.s());
        let [thrown, bounced] = [first, second].map(|struck| {
            let log = s.events_for(luna).since(start);
            log.damaged(struck)
                .first_time()
                .expect("the glaive strikes both")
        });
        frames(bounced - thrown)
    });
    assert_eq!(ticks, [4, 6, 10, 13, 16]);
}

#[test]
#[ignore = "pv3 RED: a bounce of Moon Glaive is in no view (live: it is a missile that flies to its next target; dotaoss: 0 missiles between the two)"]
fn a_bounce_of_moon_glaive_is_told_as_a_missile_that_names_it() {
    let (mut s, [luna, _, second], start) = glaive_over(400);
    let glaive = Some(Inflictor::Ability(Ab::MOON_GLAIVE));
    let mut in_view = 0;
    for _ in 0..20 {
        let missiles = &s.view_of(luna).projectiles;
        in_view = in_view.max(missiles.iter().filter(|m| m.inflictor == glaive).count());
        s.advance(s.ticks_to_dur(Ticks::new(1)));
    }
    // Control: the glaive reached the second enemy, as the damage of the ability.
    s.expect_damaged_by(luna, start, second, Ab::MOON_GLAIVE);
    assert_eq!(in_view, 1);
}

#[test]
fn the_beetles_of_the_swarm_are_missiles_until_they_latch_on() {
    let (mut s, [weaver, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER)
            .level(7)
            .at(ARENA_WEST)
            .learn(Ab::THE_SWARM, 4),
        Seat::dire(HeroId::AXE).level(7).east(1000),
    ])
    .passive()
    .build();
    s.hero(weaver)
        .cast_on(Ab::THE_SWARM, arena_east(1000))
        .until_cast();
    s.advance(500.ms());
    let beetle = Some(Inflictor::Ability(Ab::THE_SWARM));
    let flying = |s: &TestServer| {
        let missiles = &s.view_of(weaver).projectiles;
        missiles.iter().filter(|m| m.inflictor == beetle).count()
    };
    let in_flight = flying(&s);
    // Control: the first beetle to meet the enemy latches on to him.
    s.advance(2.s());
    s.summoned(weaver, Ab::THE_SWARM, "npc_dota_weaver_swarm", 0);
    assert_eq!(in_flight, 12);
}

#[test]
fn the_swarm_missed_beetles_end_their_flight_cleanly() {
    let (mut s, [weaver, foe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER)
            .level(7)
            .at(ARENA_WEST)
            .learn(Ab::THE_SWARM, 4),
        Seat::dire(HeroId::AXE).level(7).east(-1200),
    ])
    .passive()
    .build();
    let beetle = Some(Inflictor::Ability(Ab::THE_SWARM));
    let flying = |s: &TestServer| {
        s.view_of(weaver)
            .projectiles
            .iter()
            .filter(|m| m.inflictor == beetle)
            .count()
    };

    s.hero(weaver)
        .cast_on(Ab::THE_SWARM, arena_east(1000))
        .until_cast();
    s.advance(500.ms());
    assert_eq!(flying(&s), 12);

    // Wait past the full Swarm travel span (3000u / 750u/s = 4.0s): every missed beetle finishes
    // its linear flight cleanly with no lingering projectiles or debuffs.
    s.advance(4.5.s());
    assert_eq!(flying(&s), 0);
    s.observe(foe)
        .has_effect(dotaoss_proto::EffectId::WEAVER_SWARM_DEBUFF)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: a Proximity Mine that goes off tells no blast (live plays one where it lay; dotaoss: only the damage to whoever is caught)"]
fn a_proximity_mine_tells_of_its_blast_and_of_none_when_it_is_destroyed() {
    let blast = |destroyed: bool| {
        let (mut s, [techies, foe]) = TestServer::arena([
            Seat::rad(HeroId::TECHIES)
                .level(18)
                .at(ARENA_WEST)
                .learn(Ab::PROXIMITY_MINES, 1),
            Seat::dire(HeroId::AXE).level(25).east(2400),
        ])
        .passive()
        .build();
        let spot = arena_east(300);
        s.hero(techies)
            .cast_on(Ab::PROXIMITY_MINES, spot)
            .until_cast();
        let mine = s.wait_summons(techies, Ab::PROXIMITY_MINES, 1)[0];
        let lay = s.unit_view(mine).pos;
        s.advance(1.5.s());
        let start = s.checkpoint();
        if destroyed {
            s.kill_unit(mine);
        } else {
            s.hero(foe).at(lay + pt(200, 0));
        }
        s.advance(2.s());
        let blasts = [techies, foe].map(|viewer| {
            s.events_for(viewer)
                .since(start)
                .all()
                .filter(|told| {
                    matches!(told.kind, EventKind::Landed { inflictor, at, .. }
                        if inflictor == Inflictor::Ability(Ab::PROXIMITY_MINES) && at == lay)
                })
                .count()
        });
        // Control: the mine hurt the enemy who stepped on it, and nobody when it was destroyed.
        let hurt = s.ability_damage_since(techies, start, Ab::PROXIMITY_MINES, foe) > 0;
        assert_eq!(hurt, !destroyed);
        blasts
    };
    assert_eq!([blast(false), blast(true)], [[1, 1], [0, 0]]);
}

/// The gold a seat's purse took and the gold it was told it was paid, since `start`.
fn paid_and_told(
    s: &TestServer,
    seat: SeatHandle,
    start: Checkpoint,
    purse_before: i32,
) -> (i32, i32) {
    let slot = s.player(seat).slot;
    let told = s
        .events_for(seat)
        .since(start)
        .all()
        .map(|told| match &told.kind {
            EventKind::Paid {
                to,
                payment: dotaoss_proto::Payment::Gold { amount, .. },
                ..
            } if *to == slot => *amount,
            _ => 0,
        })
        .sum();
    (s.player(seat).gold() - purse_before, told)
}

#[test]
fn a_seat_is_told_of_its_share_of_a_tower_that_an_ally_brought_down() {
    let (mut s, [killer, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(10),
        Seat::rad(HeroId::SVEN).level(10).offset(0, 1500),
        Seat::dire(HeroId::LINA).offset(0, -1500),
    ])
    .passive()
    .immortal_structures(false)
    .build();
    let tower = s.tower(killer, Team::Dire, 1, 1);
    s.hero(ally).set_gold(1000);
    s.advance(100.ms());
    let purse = s.player(ally).gold();
    let start = s.checkpoint();
    s.kill_unit_attributed(killer, tower);
    s.advance(200.ms());
    let (paid, told) = paid_and_told(&s, ally, start, purse);
    // Control: the ally was paid.
    assert!(paid > 0, "the tower paid the ally {paid}");
    // Passive income may add a coin while this waits.
    assert!(
        (0..=1).contains(&(paid - told)),
        "paid {paid}, told of {told}"
    );
}

#[test]
fn a_seat_is_told_of_its_share_of_a_roshan_that_an_ally_killed() {
    let (mut s, [killer, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(30),
        Seat::rad(HeroId::SVEN).level(10).offset(0, 1500),
        Seat::dire(HeroId::LINA).offset(0, -1500),
    ])
    .passive()
    .all_vision(true)
    .with_spectator()
    .build();
    s.hero(ally).set_gold(1000);
    s.advance(100.ms());
    let purse = s.player(ally).gold();
    let start = s.checkpoint();
    kill_roshan(&mut s, killer);
    let (paid, told) = paid_and_told(&s, ally, start, purse);
    // Control: the ally was paid.
    assert!(paid > 50, "Roshan paid the ally {paid}");
    // Passive income may add a few coins while Roshan falls.
    assert!(
        (0..=3).contains(&(paid - told)),
        "paid {paid}, told of {told}"
    );
}

#[test]
fn alchemist_is_told_what_greevils_greed_pays_him() {
    let (mut s, [alchemist, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(10),
        Seat::dire(HeroId::LINA).offset(0, -1500),
    ])
    .passive()
    .build();
    s.hero(alchemist).set_gold(1000);
    let creeps = [150, 200, 250]
        .map(|dx| s.spawn_demo_melee_creep(alchemist, Team::Dire, arena_offset(dx, 0)));
    s.advance(100.ms());
    let purse = s.player(alchemist).gold();
    let start = s.checkpoint();
    for creep in creeps {
        s.kill_unit_attributed(alchemist, creep);
    }
    s.advance(100.ms());
    let (paid, told) = paid_and_told(&s, alchemist, start, purse);
    // Control: he was told of the bounties of the three.
    assert!(told > 60, "told of {told}");
    // Passive income may add a coin while this waits.
    assert!(
        (0..=1).contains(&(paid - told)),
        "paid {paid}, told of {told}"
    );
}

#[test]
fn a_side_is_told_what_track_pays_for_its_target() {
    let (mut s, [hunter, ally, prey]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .learn(Ab::TRACK, 3),
        Seat::rad(HeroId::SVEN).level(18).offset(300, 0),
        Seat::dire(HeroId::PUDGE).level(18).east(600),
    ])
    .passive()
    .build();
    s.hero(hunter).cast_on(Ab::TRACK, prey).until_cast();
    s.advance(300.ms());
    let purses = [hunter, ally].map(|seat| s.player(seat).gold());
    let start = s.checkpoint();
    s.kill_credited(ally, prey);
    s.wait_for_death(prey, 2.s());
    s.advance(100.ms());
    let payments = [(hunter, purses[0]), (ally, purses[1])]
        .map(|(seat, purse)| paid_and_told(&s, seat, start, purse));
    // Control: both were paid.
    assert!(payments.iter().all(|&(paid, _)| paid > 100), "{payments:?}");
    // Passive income may add a few coins while Pudge falls.
    let untold = payments.map(|(paid, told)| paid - told);
    assert!(
        untold.iter().all(|coins| (0..=4).contains(coins)),
        "paid and told of: {payments:?}"
    );
}

#[test]
fn a_buyback_is_told_on_the_tick_that_the_scoreboard_gives_it() {
    let (mut s, [axe, lina]) = TestServer::arena_duel(HeroId::AXE, HeroId::LINA);
    s.hero(axe).set_gold(9000);
    s.kill_credited(lina, axe);
    s.wait_for_death(axe, 2.s());
    let start = s.checkpoint();
    s.hero(axe).buyback();
    s.advance(200.ms());
    let told = s
        .events_for(axe)
        .since(start)
        .all()
        .find(|told| matches!(told.kind, EventKind::BoughtBack { .. }))
        .map(|told| told.time);
    let tick = s.player(axe).bought_back_at.expect("he bought back");
    let shown = s.ticks_to_dur(Ticks::new(tick.index()));
    assert_eq!(told, Some(shown));
}

#[test]
fn the_view_tells_of_the_last_fall_of_the_tormentor() {
    let (mut s, [axe, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .rule(|r| r.runes = RuneSet::NONE)
        .at_game_time(15 * 60 - 1)
        .seats([Seat::rad(HeroId::AXE).level(30), Seat::dire(HeroId::LINA)])
        .build();
    s.wait_until(2.s(), "the Tormentor stands at fifteen minutes", |s| {
        s.full_view()
            .units
            .iter()
            .any(|unit| unit.kind == UnitKind::Tormentor)
    });
    s.advance(5.s());
    let before = s.view_of(axe).lairs.clone();
    let tormentor = |units: &[UnitView]| {
        let boss = units.iter().find(|unit| unit.kind == UnitKind::Tormentor);
        boss.map(|unit| (unit.id, unit.pos))
    };
    let (_, lair) = tormentor(&s.full_view().units).expect("the Tormentor stands");
    s.hero(axe).at(lair + pt(400, 0));
    s.advance(200.ms());
    let (boss, _) = tormentor(&s.view_of(axe).units).expect("Axe sees the Tormentor");
    let start = s.checkpoint();
    let boss = s.unit_handle(axe, boss);
    s.kill_unit_attributed(axe, boss);
    s.advance(200.ms());
    // Control: the fall was told on its tick, to whoever was there to hear it.
    assert!(s.events_for(axe).since(start).all().any(|told| matches!(
        told.kind,
        EventKind::BossFell {
            objective: ObjectiveKind::Tormentor,
            ..
        }
    )));
    assert_ne!(s.view_of(axe).lairs, before);
}

/// The spots at which `viewer` was told that `ability` went off.
fn landings(s: &TestServer, viewer: SeatHandle, since: Checkpoint, ability: Ab) -> Vec<Vec2> {
    let cast = Inflictor::Ability(ability);
    s.events_for(viewer)
        .since(since)
        .all()
        .filter_map(|told| match told.kind {
            EventKind::Landed { inflictor, at, .. } if inflictor == cast => Some(at),
            _ => None,
        })
        .collect()
}

#[test]
fn a_cataclysm_tells_where_its_two_strikes_beside_each_enemy_hero_fall() {
    let (mut s, [invoker, west, east]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Ab::QUAS, 7), (Ab::WEX, 7), (Ab::EXORT, 7)])
            .scepter(),
        Seat::dire(HeroId::AXE).east(-1200),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.hero(invoker).choose_upgrade(UpgradeKind::Scepter, 3);
    for orb in [Ab::EXORT; 3] {
        s.hero(invoker).cast(orb);
        s.advance(100.ms());
    }
    s.hero(invoker).cast(Ab::INVOKE);
    s.advance(100.ms());
    let start = s.checkpoint();
    s.hero(invoker)
        .cast_on(Ab::SUN_STRIKE, invoker)
        .until_cast();
    s.advance(2.5.s());
    // Control: it struck both.
    for foe in [west, east] {
        s.expect_damaged_by(invoker, start, foe, Ab::SUN_STRIKE);
    }
    let told = landings(&s, invoker, start, Ab::SUN_STRIKE);
    let beside = [west, east].map(|foe| {
        let at = s.view(foe).pos;
        // From 90 to 180, and the rounding of either end.
        let bound = |reach| Vec2::from_ints(reach, 0).length_squared();
        let near =
            |spot: &&Vec2| (bound(89)..=bound(181)).contains(&(**spot - at).length_squared());
        told.iter().filter(near).count()
    });
    assert_eq!((told.len(), beside), (4, [2, 2]), "{told:?}");
}

#[test]
fn bounty_rune_pickup_emits_paid_gold_why_rune_for_every_allied_seat() {
    use dotaoss_proto::{GoldWhy, Payment, RuneKind, Target};

    let (mut s, [picker, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(10),
        Seat::rad(HeroId::SVEN).level(10).east(300),
        Seat::dire(HeroId::LINA).level(10).east(900),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let spot = s.view(picker).pos;
    let (rune, rpos) = s.spawn_and_find_rune(picker, RuneKind::Bounty, spot);
    s.hero(picker).at(rpos).hold();
    let start = s.checkpoint();
    let picker_gold_before = s.player(picker).gold();
    let ally_gold_before = s.player(ally).gold();
    s.hero(picker).take(Target::Unit(rune));
    s.wait_until(1.5.s(), "bounty rune gold paid", |s| {
        s.player(picker).gold() > picker_gold_before && s.player(ally).gold() > ally_gold_before
    });

    let rune_payments = |seat: SeatHandle| -> Vec<i32> {
        let target_slot = s.player(seat).slot;
        s.events_for(seat)
            .since(start)
            .all()
            .filter_map(|ev| match ev.kind {
                EventKind::Paid {
                    to,
                    payment:
                        Payment::Gold {
                            amount,
                            why: GoldWhy::Rune,
                            ..
                        },
                    ..
                } if to == target_slot => Some(amount),
                _ => None,
            })
            .collect()
    };
    let picker_paid = rune_payments(picker);
    let ally_paid = rune_payments(ally);
    let foe_paid = rune_payments(foe);
    assert_eq!(
        picker_paid.len(),
        1,
        "picker must receive Paid(GoldWhy::Rune)"
    );
    assert!(picker_paid[0] > 0);
    assert_eq!(
        ally_paid, picker_paid,
        "allied seat must receive matching Paid(GoldWhy::Rune)"
    );
    assert!(
        foe_paid.is_empty(),
        "opposing team must not receive allied bounty rune Paid events"
    );
}

#[test]
fn delayed_blast_of_a_dead_caster_matches_live_and_replay_for_both_sides() {
    let far_fog = Vec2::from_ints(2000, 14000);
    for (enemy_near, caster_dies) in [(true, false), (true, true), (false, false), (false, true)] {
        let spot = arena_east(600);
        let enemy_at = if enemy_near {
            arena_east(1350)
        } else {
            far_fog
        };
        let (mut s, [kunkka, foe]) = TestServer::arena([
            Seat::rad(HeroId::KUNKKA)
                .level(25)
                .at(ARENA_WEST)
                .learn(Ab::TORRENT, 4),
            Seat::dire(HeroId::AXE).at(enemy_at),
        ])
        .with_fog()
        .with_replay_parity()
        .passive()
        .build();
        let mark = s.checkpoint();
        s.hero(kunkka).cast_on(Ab::TORRENT, spot).until_cast();
        if caster_dies {
            s.hero(kunkka).suicide();
        }
        s.advance(3.s());
        let is_torrent = |kind: &EventKind| {
            matches!(
                kind,
                EventKind::Landed {
                    inflictor: Inflictor::Ability(Ab::TORRENT),
                    ..
                }
            )
        };
        let named = |kind: &EventKind| {
            matches!(
                kind,
                EventKind::Landed {
                    caster: Some(_),
                    ..
                }
            )
        };
        for (viewer, team) in [(kunkka, Team::Radiant), (foe, Team::Dire)] {
            let live: Vec<bool> = s
                .events_for(viewer)
                .since(mark)
                .all()
                .filter(|ev| is_torrent(&ev.kind))
                .map(|ev| named(&ev.kind))
                .collect();
            let replay: Vec<bool> = s
                .project_replay_events(team)
                .iter()
                .filter(|ev| is_torrent(&ev.kind))
                .map(|ev| named(&ev.kind))
                .collect();
            assert_eq!(
                live, replay,
                "live vs replay Landed mismatch (enemy_near={enemy_near}, caster_dies={caster_dies}, {team:?})"
            );
            if team == Team::Radiant {
                assert_eq!(
                    live,
                    vec![true],
                    "caster's own side must receive named Landed even when dead"
                );
            } else if enemy_near {
                assert_eq!(
                    live,
                    vec![caster_dies],
                    "enemy seeing spot names dead seated caster and withholds fogged living caster"
                );
            } else {
                assert!(
                    live.is_empty(),
                    "enemy not seeing spot must not receive fogged blast"
                );
            }
        }
    }
}
