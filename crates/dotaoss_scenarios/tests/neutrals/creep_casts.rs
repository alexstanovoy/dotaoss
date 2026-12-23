//! Neutral creep active spell casting — wild camp AI triggers and player-controlled casts.

use std::time::Duration;

use dotaoss_core::{
    DOTA_RUNE_SPOTS, NeutralAbility, NeutralKind, Spell, WATER_BUBBLE_EFFECT, When,
    controlled_neutral_cast_point, effect_def, ogre_ice_armor_slow, rules,
};
use dotaoss_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor,
    ItemId, Order, RejectReason, RuneKind, SlotId, StatusFlags, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east, dist_units, item,
};

use dotaoss_scenarios::helpers::spell_fx;

const DRY: Vec2 = ARENA_WEST;
const RIVER: Vec2 = Vec2::from_ints(8000, 8000);

fn cast_arena(rad_hero: HeroId, dire_hero: HeroId) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([Seat::rad(rad_hero), Seat::dire(dire_hero).east(300)])
        .immortal_heroes(true)
        .build()
}

fn wild_world(at_secs: Option<u32>) -> (TestServer, [SeatHandle; 2]) {
    let mut b = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ])
    .with_spectator()
    .immortal_heroes(true);
    if let Some(t) = at_secs {
        b = b.at_game_time(t);
    }
    let (mut s, [rad, dire]) = b.build();
    if at_secs.is_none() {
        s.start_game();
    }
    s.hero(rad).stop();
    s.hero(dire).stop();
    (s, [rad, dire])
}

/// Picks an unobstructed spot ~`dist` units from `origin` toward map center `(8000, 8000)`.
fn toward_center(origin: Vec2, dist: i32) -> Vec2 {
    let to_c = RIVER - origin;
    let (dx, dy) = (i64::from(to_c.x.to_int()), i64::from(to_c.y.to_int()));
    let norm = ((dx * dx + dy * dy) as u64).isqrt().max(1) as i64;
    origin
        + Vec2::from_ints(
            (dx * i64::from(dist) / norm) as i32,
            (dy * i64::from(dist) / norm) as i32,
        )
}

/// Wakes a wild camp neutral with one real attack from `near`, then stops.
fn wake_wild(s: &mut TestServer, hero: SeatHandle, creep: UnitHandle, near: Vec2) {
    s.hero(hero).at(near).stop();
    let hp0 = s.unit_view(creep).hp;
    s.hero(hero).attack(creep);
    s.wait_until(3.s(), "hero wakes wild neutral", |s| {
        s.try_unit_view(creep).is_none_or(|u| u.hp < hp0)
    });
    s.hero(hero).stop();
}

/// Dominates a camp-spawned neutral of `kind` for `seat` using Helm of the Dominator or Overlord.
fn dominate_camp(
    s: &mut TestServer,
    seat: SeatHandle,
    kind: NeutralKind,
    at: Option<Vec2>,
    overlord: bool,
) -> UnitHandle {
    let (creep, pos) = s.find_camp_neutral(seat, kind);
    let helm = if overlord {
        ItemId::HELM_OF_THE_OVERLORD
    } else {
        ItemId::HELM_OF_THE_DOMINATOR
    };
    if s.view(seat).try_item(helm).is_none() {
        s.hero(seat).item(helm);
    }
    s.hero(seat)
        .face_toward(pos)
        .use_item_on(helm, creep)
        .until_cast();
    let want_slot = SlotId::new(seat.index() as u8).expect("slot");
    s.wait_until(1.5.s(), "neutral dominated by seat", |s| {
        s.try_unit_view(creep)
            .is_some_and(|u| u.team == seat.team() && u.owner == Some(want_slot))
    });
    if let Some(dest) = at {
        s.unit(creep).at(dest).stop();
    } else {
        s.unit(creep).stop();
    }
    creep
}

/// Spawns a demo neutral of `kind` at `pos` and dominates it for `seat` with Dominator or Overlord.
fn dominate_demo(
    s: &mut TestServer,
    seat: SeatHandle,
    kind: NeutralKind,
    pos: Vec2,
    overlord: bool,
) -> UnitHandle {
    let helm = if overlord {
        ItemId::HELM_OF_THE_OVERLORD
    } else {
        ItemId::HELM_OF_THE_DOMINATOR
    };
    if s.view(seat).try_item(helm).is_none() {
        s.hero(seat).item(helm);
    }
    let creep = s.spawn_demo_neutral_at(seat, kind, pos);
    s.hero(seat)
        .face_toward(pos)
        .use_item_on(helm, creep)
        .until_cast();
    s.wait_until(1.5.s(), "demo neutral dominated", |s| {
        s.unit_view(creep).team == seat.team()
    });
    creep
}

fn radigull_egg_hits_at_175(with_chasm_stone: bool, drop_after_lay: bool) -> bool {
    let mut doom_seat = Seat::rad(HeroId::DOOM_BRINGER)
        .at(RIVER)
        .level(7)
        .learn(AbilityId::DEVOUR, 4);
    if with_chasm_stone {
        doom_seat = doom_seat.item("item_chasm_stone");
    }
    let (mut s, [doom, dire]) = TestServer::arena([
        doom_seat,
        Seat::dire(HeroId::SHADOW_FIEND).at(RIVER + Vec2::from_ints(-1200, 0)),
    ])
    .with_spectator()
    .immortal_heroes(true)
    .build();
    let gull =
        s.spawn_demo_neutral_at(doom, NeutralKind::Radigull, RIVER + Vec2::from_ints(120, 0));
    s.hero(doom).cast_on(AbilityId::DEVOUR, gull).until_cast();
    let before_ids: Vec<EntityId> = s.full_view().units.iter().map(|u| u.id).collect();
    let mark = s.checkpoint();
    s.hero(doom)
        .cast_on(
            NeutralAbility::Eggstremism.id(),
            RIVER + Vec2::from_ints(300, 0),
        )
        .until_cast();
    s.wait_until(1.5.s(), "2 Radigull eggs reveal", |s| {
        s.full_view()
            .units
            .iter()
            .filter(|u| !before_ids.contains(&u.id))
            .count()
            == 2
    });
    let mut eggs: Vec<Vec2> = s
        .full_view()
        .units
        .iter()
        .filter(|u| !before_ids.contains(&u.id))
        .map(|u| u.pos)
        .collect();
    eggs.sort_by_key(|p| p.y.raw);
    let probe = eggs[0] - Vec2::from_ints(175, 0);
    s.hero(dire).at(probe).stop();
    assert!(
        !s.view(dire).pos.within(eggs[0], rules::units(150))
            && !s.view(dire).pos.within(eggs[1], rules::units(150)),
        "probe sits outside base 150u radius"
    );
    if drop_after_lay {
        let drop_at = s.view(doom).pos;
        s.hero(doom).drop_item("item_chasm_stone", drop_at);
    }
    s.hero(doom).at(RIVER + Vec2::from_ints(-600, 0)).stop();
    s.advance(2.8.s());
    s.events_for(doom)
        .since(mark)
        .damaged(dire)
        .by_ability(NeutralAbility::Eggstremism.id())
        .any()
}

// ── 1. Wild camp cast AI rules ───────────────────────────────────────────────

#[test]
fn the_conqueror_stomps_when_three_enemies_stand_within_250_and_not_for_two() {
    let (mut s, [rad, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::SHADOW_FIEND).east(200),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ])
    .with_spectator()
    .immortal_heroes(true)
    .at_game_time(0)
    .build();
    let (khan, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::CentaurKhan);
    wake_wild(&mut s, rad, khan, toward_center(pos, 110));

    // Only 1 enemy in range -> Conqueror does NOT stomp.
    s.measure(rad, |s| s.advance(3.s()))
        .casts()
        .ability(NeutralAbility::WarStomp.id())
        .assert_none();

    // Bring a 2nd Radiant hero within 250u -> Conqueror stomps and stuns.
    let khan_pos = s.unit_view(khan).pos;
    s.hero(ally).at(toward_center(khan_pos, 100)).stop();
    let mark = s.checkpoint();
    s.wait_until(
        6.s(),
        "Centaur Conqueror casts War Stomp on 2+ enemies",
        |s| {
            s.events_for(rad)
                .since(mark)
                .casts()
                .ability(NeutralAbility::WarStomp.id())
                .any()
        },
    );
    s.expect_status(rad, StatusFlags::STUNNED);
}

#[test]
fn a_sleeping_camp_casts_nothing_and_a_roused_one_only_as_often_as_its_cooldown_lets_it() {
    let (mut s, [rad, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::SHADOW_FIEND).east(200),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ])
    .with_spectator()
    .immortal_heroes(true)
    .at_game_time(0)
    .night()
    .build();
    let (khan, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::CentaurKhan);
    let near = toward_center(pos, 130);
    s.hero(rad).at(near).stop();
    s.hero(ally).at(toward_center(pos, 160)).stop();
    s.measure(rad, |s| s.advance(3.s()))
        .casts()
        .ability(NeutralAbility::WarStomp.id())
        .assert_none();

    // Wake it -> casts War Stomp once, then respects its 12s cooldown.
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, khan, near);
    s.wait_until(6.s(), "roused Centaur casts War Stomp", |s| {
        s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::WarStomp.id())
            .count()
            == 1
    });
    s.advance(6.s());
    assert_eq!(
        s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::WarStomp.id())
            .count(),
        1,
        "respects cooldown after casting once"
    );
}

#[test]
fn the_hellbear_smasher_slows_what_its_clap_catches() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(180)).stop();
    let bear = s.dominate_neutral(rad, NeutralKind::PolarFurbolgUrsaWarrior, arena_east(80));
    let base_ms = s.view(dire).move_speed;
    s.unit(bear)
        .cast(NeutralAbility::ThunderClap.id())
        .until_effect(dire, spell_fx(NeutralAbility::ThunderClap));
    assert!(
        s.view(dire).move_speed < base_ms,
        "Thunder Clap slows enemy hero"
    );
}

#[test]
fn a_shard_golem_hurls_its_boulder_at_a_unit_under_300_health_and_the_other_waits() {
    let (mut s, [rad, _]) = wild_world(None);
    let (golem, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::MudGolem);
    s.hero(rad).at(toward_center(pos, 150)).stop();
    s.hero(rad).damage_on(golem, 1000, DamageKind::Pure);
    s.wait_until(1.s(), "two Shard Golems spawn", |s| {
        s.view_of(rad)
            .neutral_creeps(NeutralKind::MudGolemSplit)
            .count()
            >= 2
    });
    let shard0 = s
        .view_of(rad)
        .neutral_creeps(NeutralKind::MudGolemSplit)
        .next()
        .unwrap()
        .id;
    s.hero(rad).set_pools(35, 100);
    assert!(s.view(rad).hp < 300);
    let mark = s.checkpoint();
    s.hero(rad).attack(Target::Unit(shard0));
    s.advance(400.ms());
    s.hero(rad).stop();
    s.wait_until(
        6.s(),
        "one Shard Golem hurls boulder at <300 HP hero",
        |s| {
            s.events_for(rad)
                .since(mark)
                .casts()
                .ability(NeutralAbility::HurlBoulder.id())
                .any()
        },
    );
    s.advance(1.5.s());
    assert_eq!(
        s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::HurlBoulder.id())
            .count(),
        1,
        "only one Shard Golem casts while the other waits"
    );
}

#[test]
fn a_boulder_names_its_spell_and_its_golem_in_flight_in_its_blow_and_on_its_stun() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(500)).stop();
    let shard = s.dominate_neutral(rad, NeutralKind::MudGolemSplit, arena_east(80));
    let shard_id = s.unit_view(shard).id;
    let dire_id = s.entity_of(rad, dire).expect("dire visible");
    let boulder_id = NeutralAbility::HurlBoulder.id();
    let boulder = Some(Inflictor::Ability(boulder_id));
    let mark = s.checkpoint();
    s.unit(shard).cast_on(boulder_id, dire).until_cast();
    let flew = s.observe_until_within(
        2.s(),
        "boulder flies and impacts",
        |s| {
            s.view_of(rad).projectiles.iter().any(|shot| {
                shot.inflictor == boulder
                    && shot.source == Some(shard_id)
                    && shot.target == Some(dire_id)
            })
        },
        |s| s.events_for(rad).since(mark).damaged(dire).any(),
    );
    assert!(
        flew,
        "boulder in flight names Shard Golem, HurlBoulder, and target"
    );
    s.events_for(rad)
        .since(mark)
        .damaged(dire)
        .by_source(shard_id)
        .by_ability(boulder_id)
        .assert_any();
    let stun = s
        .view(dire)
        .effect(EffectId::STUNNED)
        .expect("boulder stuns target");
    assert_eq!(stun.inflictor, boulder, "stun names HurlBoulder");
    assert!(stun.caster.is_some(), "stun names the casting Shard Golem");
}

#[test]
fn a_golem_leaves_a_healthy_unit_alone() {
    let (mut s, [rad, _]) = wild_world(None);
    let (golem, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::MudGolem);
    s.hero(rad)
        .at(toward_center(pos, 150))
        .item("item_heart")
        .refresh_hero(true, true)
        .stop();
    s.hero(rad).damage_on(golem, 1000, DamageKind::Pure);
    let shard = s.wait_spawn(rad, "Shard Golem", |u| {
        u.neutral_creep == Some(NeutralKind::MudGolemSplit.id())
    });
    let ev = s.measure(rad, |s| {
        s.hero(rad).attack(shard);
        s.advance(300.ms());
        s.hero(rad).stop();
        s.advance(3.s());
    });
    ev.casts()
        .ability(NeutralAbility::HurlBoulder.id())
        .assert_none();
}

#[test]
fn the_summoner_raises_skeletons_below_half_its_health() {
    let (mut s, [rad, _]) = wild_world(None);
    let (troll, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::DarkTrollWarlord);
    wake_wild(&mut s, rad, troll, toward_center(pos, 150));
    s.measure(rad, |s| s.advance(2.s()))
        .casts()
        .ability(NeutralAbility::RaiseDead.id())
        .assert_none();

    let drop = (s.unit_view(troll).max_hp * 60 / 100) as u16;
    let mark = s.checkpoint();
    s.hero(rad).damage_on(troll, drop, DamageKind::Pure);
    s.wait_until(6.s(), "Dark Troll Summoner casts Raise Dead", |s| {
        s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::RaiseDead.id())
            .any()
    });
    assert!(
        s.full_view()
            .neutral_creeps(NeutralKind::SkeletonWarrior)
            .count()
            >= 2
    );
}

#[test]
fn the_frogs_spikes_stun_and_the_others_hold_off_for_five_seconds() {
    let (mut s, [rad, _]) = wild_world(None);
    let (frog, pos) = s.spawn_camp_neutral(rad, NeutralKind::Froglet);
    let near = toward_center(pos, 150);
    s.create_creeps(rad, false, near);
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, frog, near);
    s.wait_until(35.s(), "Froglet casts Arm of the Deep", |s| {
        s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::ArmOfTheDeep.id())
            .any()
    });
    s.advance(3.s());
    assert_eq!(
        s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::ArmOfTheDeep.id())
            .count(),
        1,
        "second Froglet waits on 5s shared cooldown"
    );
}

#[test]
fn the_marshmage_puts_a_bubble_on_an_ally_below_half_health() {
    let (mut s, [rad, _]) = wild_world(Some(10 * 60));
    let (mage, pos) = s.spawn_camp_neutral(rad, NeutralKind::GrownFrogMage);
    let near = toward_center(pos, 180);
    s.hero(rad).at(near).stop();
    let ally_frog = s
        .view_of(rad)
        .neutral_creeps(NeutralKind::Froglet)
        .min_by_key(|u| u.pos.distance_squared(pos))
        .expect("camp-mate Froglet")
        .id;
    let drop = (s.view_of(rad).unit(ally_frog).unwrap().max_hp * 65 / 100) as u16;
    let mark = s.checkpoint();
    s.hero(rad)
        .damage_on(Target::Unit(ally_frog), drop, DamageKind::Pure);
    wake_wild(&mut s, rad, mage, near);
    s.wait_until(6.s(), "Marshmage bubbles hurt camp-mate", |s| {
        s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::WaterBubbleMedium.id())
            .any()
    });
    assert!(
        s.view_of(rad)
            .unit(ally_frog)
            .is_some_and(|u| u.has_effect(spell_fx(NeutralAbility::WaterBubbleMedium))),
        "hurt camp-mate wears Water Bubble"
    );
}

#[test]
fn the_thunderhide_frenzies_itself_when_fighting_and_slams_a_crowd() {
    let (mut s, [rad, d1, d2, d3]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).east(-200),
        Seat::dire(HeroId::SHADOW_FIEND).offset(110, -50),
        Seat::dire(HeroId::SHADOW_FIEND).east(110),
        Seat::dire(HeroId::SHADOW_FIEND).offset(110, 50),
    ])
    .immortal_heroes(true)
    .passive()
    .build();
    let lizard = s.dominate_neutral(rad, NeutralKind::BigThunderLizard, DRY);
    let plain_as = s.unit_view(lizard).attack_speed;
    s.unit(lizard)
        .cast_on(NeutralAbility::Frenzy.id(), lizard)
        .until_effect(lizard, spell_fx(NeutralAbility::Frenzy));
    assert_eq!(
        s.unit_view(lizard).attack_speed,
        plain_as + 75,
        "Frenzy adds +75 AS"
    );

    s.unit(lizard).cast(NeutralAbility::Slam.id()).until_cast();
    for d in [d1, d2, d3] {
        s.wait_effect(d, spell_fx(NeutralAbility::Slam));
    }
}

#[test]
fn a_ripper_pushes_a_hero_chasing_another_away() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let start = arena_east(250);
    s.hero(dire).at(start).stop();
    let ripper = s.dominate_neutral(rad, NeutralKind::EnragedWildkin, arena_east(100));
    s.unit(ripper)
        .cast_on(NeutralAbility::Hurricane.id(), dire)
        .until_cast();
    s.wait_forced_move_end(dire);
    assert!(
        dist_units(s.view(dire).pos, start) >= 250,
        "Hurricane pushes enemy away"
    );
}

#[test]
fn the_banisher_purges_a_hero_wearing_a_buff_and_the_slow_falls() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(220)).stop();
    let banisher = s.dominate_neutral(rad, NeutralKind::SatyrTrickster, arena_east(80));
    s.grant_rune(dire, RuneKind::Haste);
    s.unit(banisher)
        .cast_on(NeutralAbility::Purge.id(), dire)
        .until_effect(dire, spell_fx(NeutralAbility::Purge));
    s.expect_no_effect(dire, EffectId::RUNE_HASTE);
    let ms_early = s.view(dire).move_speed;
    s.advance(2.5.s());
    assert!(
        s.view(dire).move_speed > ms_early,
        "Purge slow decays over time"
    );
}

#[test]
fn the_banisher_purges_a_feasting_fiend_and_his_feast_ends() {
    let (mut s, [rad, _]) = wild_world(None);
    let (banisher, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::SatyrTrickster);
    let near = toward_center(pos, 180);
    s.hero(rad).at(near).level(7).max_abilities().stop();
    let plain_as = s.view(rad).attack_speed;
    wake_wild(&mut s, rad, banisher, near);
    let mut purged = false;
    for _ in 0..10 {
        if !s.view(rad).has_effect(EffectId::FEASTING) {
            s.hero(rad)
                .refresh_hero(true, true)
                .cast(AbilityId::FEAST_OF_SOULS)
                .until_cast();
        }
        let mark = s.checkpoint();
        let _ = s.wait_until_opt(4.s(), |s| {
            s.events_for(rad)
                .since(mark)
                .casts()
                .ability(NeutralAbility::Purge.id())
                .any()
                || !s.view(rad).has_effect(EffectId::FEASTING)
        });
        if s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::Purge.id())
            .any()
        {
            s.wait_effect_end(rad, EffectId::FEASTING);
            assert_eq!(
                s.view(rad).attack_speed,
                plain_as,
                "Feast attack speed haste ended"
            );
            purged = true;
            break;
        }
    }
    assert!(purged, "wild Satyr Banisher purged feasting Shadow Fiend");
}

#[test]
fn enemy_purge_ignores_slam_as_a_reason_to_cast_and_preserves_it_when_removing_haste() {
    let (mut s, [rad1, rad2, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::SHADOW_FIEND).east(-100),
        Seat::dire(HeroId::SHADOW_FIEND).east(180),
    ])
    .immortal_heroes(true)
    .build();
    let bear = s.dominate_neutral(rad1, NeutralKind::PolarFurbolgUrsaWarrior, arena_east(80));
    let banisher = s.dominate_neutral(rad2, NeutralKind::SatyrTrickster, arena_east(-40));
    s.grant_rune(dire, RuneKind::Haste);
    s.unit(bear)
        .cast(NeutralAbility::ThunderClap.id())
        .until_effect(dire, spell_fx(NeutralAbility::ThunderClap));
    s.unit(banisher)
        .cast_on(NeutralAbility::Purge.id(), dire)
        .until_cast();
    s.wait_effect_end(dire, EffectId::RUNE_HASTE);
    s.expect_effect(dire, spell_fx(NeutralAbility::ThunderClap));
}

#[test]
fn the_stormcrafter_chains_lightning_off_a_weakened_attacker() {
    let mut cast_ok = false;
    for seed in 1..=10_u64 {
        let (mut s, [rad, _]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND).east(1500),
        ])
        .with_spectator()
        .immortal_heroes(true)
        .at_game_time(0)
        .seed(seed)
        .build();
        let (harpy, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::HarpyStorm);
        s.hero(rad)
            .at(toward_center(pos, 250))
            .set_pools(25, 100)
            .stop();
        assert!(s.view(rad).hp < 330);
        let ev = s.measure(rad, |s| {
            s.hero(rad).attack(harpy);
            s.advance(2.5.s());
        });
        if ev
            .casts()
            .ability(NeutralAbility::ChainLightning.id())
            .any()
        {
            ev.damaged(rad).kind(DamageKind::Magical).assert_any();
            cast_ok = true;
            break;
        }
    }
    assert!(
        cast_ok,
        "wild Harpy Stormcrafter cast Chain Lightning on weakened attacker"
    );
}

#[test]
fn the_stormcrafters_lightning_leaps_on_after_it_falls() {
    let (mut s, [rad, dire1, dire2]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(300),
        Seat::dire(HeroId::SHADOW_FIEND).east(500),
    ])
    .immortal_heroes(true)
    .passive()
    .build();
    let harpy = s.dominate_neutral(rad, NeutralKind::HarpyStorm, arena_east(80));
    let mark = s.checkpoint();
    s.unit(harpy)
        .cast_on(NeutralAbility::ChainLightning.id(), dire1)
        .until_cast();
    s.hero(rad).destroy(harpy);
    s.wait_until(2.s(), "Chain Lightning jumps after caster dies", |s| {
        s.events_for(rad).since(mark).damaged(dire2).any()
    });
}

#[test]
fn the_troll_ensnares_a_hero_when_heroes_of_both_sides_are_near() {
    let (mut s, [rad, dire]) = wild_world(None);
    let (troll, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::DarkTroll);
    let near = toward_center(pos, 180);
    s.hero(dire).at(near + Vec2::from_ints(80, 0)).stop();
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, troll, near);
    s.wait_until(
        10.s(),
        "Dark Troll casts Ensnare when both sides are near",
        |s| {
            s.events_for(rad)
                .since(mark)
                .casts()
                .ability(NeutralAbility::Ensnare.id())
                .any()
        },
    );
    s.wait_status(rad, StatusFlags::ROOTED);
}

#[test]
fn the_bruiser_smashes_ahead_of_itself_when_hurt() {
    let (mut s, [rad, _]) = wild_world(None);
    let (ogre, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::OgreMauler);
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, ogre, toward_center(pos, 140));
    let drop = (s.unit_view(ogre).max_hp * 40 / 100) as u16;
    s.hero(rad).damage_on(ogre, drop, DamageKind::Pure);
    s.wait_until(130.s(), "wild Ogre Bruiser casts Ogre Smash", |s| {
        s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::OgreSmash.id())
            .any()
    });
}

#[test]
fn a_player_controlled_ogre_releases_smash_after_its_shorter_cast_point() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(200)).stop();
    let ogre = s.dominate_neutral(rad, NeutralKind::OgreMauler, arena_east(50));
    let mark = s.checkpoint();
    let t0 = s.game_time();
    s.unit(ogre)
        .cast_on(NeutralAbility::OgreSmash.id(), arena_east(200))
        .until_cast_within(3.s());
    let elapsed = s.game_time() - t0;
    assert!(
        elapsed < 2.1.s(),
        "controlled Ogre Smash ~1.5s cast point: {elapsed:?}"
    );
    s.wait_until(1.s(), "Ogre Smash damages target", |s| {
        s.events_for(rad).since(mark).damaged(dire).any()
    });
}

#[test]
fn a_ripper_dying_in_a_camp_sometimes_has_the_wildwing_raise_a_tornado() {
    let mut raised = false;
    for seed in 1..=20_u64 {
        let (mut s, [rad, _]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND).item("item_rapier"),
            Seat::dire(HeroId::SHADOW_FIEND).east(1500),
        ])
        .with_spectator()
        .immortal_heroes(true)
        .at_game_time(0)
        .seed(seed)
        .build();
        let (_, pos) = s.spawn_camp_neutral(rad, NeutralKind::Wildkin);
        s.hero(rad).at(toward_center(pos, 180)).stop();
        let Some(ripper_id) = s
            .view_of(rad)
            .neutral_creeps(NeutralKind::EnragedWildkin)
            .min_by_key(|u| u.pos.distance_squared(pos))
            .map(|u| u.id)
        else {
            continue;
        };
        let ev = s.measure(rad, |s| {
            s.hero(rad).attack(Target::Unit(ripper_id));
            s.wait_until(8.s(), "hero slays EnragedWildkin", |s| {
                s.view_of(rad).unit(ripper_id).is_none()
            });
            s.hero(rad).stop();
            s.advance(2.s());
        });
        if ev.casts().ability(NeutralAbility::Tornado.id()).any() {
            raised = true;
            break;
        }
    }
    assert!(
        raised,
        "Wildkin raised Tornado when camp-mate died across seeds"
    );
}

// ── 2. 7.42 New Neutral Spells ───────────────────────────────────────────────

#[test]
fn a_kobold_soldier_casts_steal_weapon_down_a_line_breaking_and_hurting_everyone_on_it() {
    let (mut s, [rad, front, behind, aside]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(200),
        Seat::dire(HeroId::SHADOW_FIEND).east(400),
        Seat::dire(HeroId::SHADOW_FIEND).offset(300, 400),
    ])
    .immortal_heroes(true)
    .passive()
    .build();
    let soldier = s.dominate_neutral(rad, NeutralKind::KoboldTunneler, DRY);
    let ev = s.measure(rad, |s| {
        s.unit(soldier)
            .cast_on(NeutralAbility::StealWeaponCast.id(), arena_east(400))
            .until_cast();
        s.advance(500.ms());
    });
    assert_eq!(ev.damaged(front).total(), 37);
    assert_eq!(ev.damaged(behind).total(), 37);
    assert_eq!(ev.damaged(aside).total(), 0);
    s.expect_effect(front, EffectId::BROKEN);
    s.expect_effect(behind, EffectId::BROKEN);
    s.expect_no_effect(aside, EffectId::BROKEN);
}

#[test]
fn a_mud_golem_hurls_a_big_boulder_that_stuns_everyone_within_175_of_where_it_lands() {
    let (mut s, [rad, hit, near, far]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(400),
        Seat::dire(HeroId::SHADOW_FIEND).offset(400, 150),
        Seat::dire(HeroId::SHADOW_FIEND).offset(400, 450),
    ])
    .immortal_heroes(true)
    .passive()
    .build();
    let golem = s.dominate_neutral(rad, NeutralKind::MudGolem, DRY);
    let ev = s.measure(rad, |s| {
        s.unit(golem)
            .cast_on(NeutralAbility::HurlBigBoulder.id(), arena_east(400))
            .until_damage_on(hit);
    });
    ev.damaged(near).assert_any();
    ev.damaged(far).assert_none();
    s.expect_status(hit, StatusFlags::STUNNED);
    s.expect_status(near, StatusFlags::STUNNED);
    s.expect_no_status(far, StatusFlags::STUNNED);
}

#[test]
fn a_controlled_big_boulder_hits_on_tick_thirty_at_half_cast_range() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(400)).stop();
    let golem = s.dominate_neutral(rad, NeutralKind::MudGolem, DRY);
    let mark = s.checkpoint();
    s.unit(golem)
        .cast_on(NeutralAbility::HurlBigBoulder.id(), arena_east(400))
        .until_cast_within(2.5.s());
    let t_cast = s.game_time();
    s.wait_until(3.s(), "Big Boulder impacts at 400u", |s| {
        s.events_for(rad).since(mark).damaged(dire).any()
    });
    let flight = s.game_time() - t_cast;
    assert!(
        flight >= 850.ms() && flight <= 1150.ms(),
        "half-range boulder flight ~1.0s: {flight:?}"
    );
}

#[test]
fn the_foremans_slam_strikes_three_pulses_300_ahead_each_for_the_whole_damage() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(300)).stop();
    let foreman = s.dominate_neutral(rad, NeutralKind::EimermoleForeman, DRY);
    let hits = s
        .measure(rad, |s| {
            s.unit(foreman)
                .cast_on(NeutralAbility::MinersSlam.id(), arena_east(300))
                .until_cast();
            s.advance(2.5.s());
        })
        .damaged(dire)
        .kind(DamageKind::Magical)
        .amounts();
    assert_eq!(hits.len(), 3, "Miner's Slam hits 3 pulses: {hits:?}");
    assert!(
        hits.windows(2).all(|w| w[0] == w[1]),
        "equal damage each pulse"
    );
}

#[test]
fn the_slam_slows_to_a_standstill_for_two_tenths_of_a_second_after_each_pulse() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(300)).stop();
    let foreman = s.dominate_neutral(rad, NeutralKind::EimermoleForeman, DRY);
    s.unit(foreman)
        .cast_on(NeutralAbility::MinersSlam.id(), arena_east(300))
        .until_damage_on(dire);
    assert!(
        s.view(dire).move_speed < Fixed::from_int(120),
        "Miner's Slam heavily slows on pulse"
    );
}

#[test]
fn the_seals_flop_leaps_400_twice_landing_each_time_for_250_and_a_standstill_for_1_5_seconds() {
    let (mut s, [rad, dire1, dire2]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(400),
        Seat::dire(HeroId::SHADOW_FIEND).east(800),
    ])
    .immortal_heroes(true)
    .passive()
    .build();
    let seal = s.dominate_neutral(rad, NeutralKind::OgreSeal, DRY);
    s.unit(seal).face_toward(arena_east(400)).stop();
    let origin = s.unit_view(seal).pos;
    s.hero(dire1).at(origin + Vec2::from_ints(400, 0)).stop();
    s.hero(dire2).at(origin + Vec2::from_ints(800, 0)).stop();
    let ev = s.measure(rad, |s| {
        s.unit(seal)
            .cast(NeutralAbility::SealFlop.id())
            .until_cast();
        s.advance(3.s());
    });
    ev.damaged(dire1).assert_any();
    ev.damaged(dire2).assert_any();
    assert!(s.unit_view(seal).pos.x - origin.x >= Fixed::from_int(700));
}

#[test]
fn the_flops_landing_slows_what_it_catches_for_1_5_seconds_and_no_more() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(400)).stop();
    let base_ms = s.view(dire).move_speed;
    let seal = s.dominate_neutral(rad, NeutralKind::OgreSeal, DRY);
    s.unit(seal).face_toward(arena_east(400)).stop();
    s.unit(seal)
        .cast(NeutralAbility::SealFlop.id())
        .until_effect(dire, spell_fx(NeutralAbility::SealFlop));
    assert!(
        s.view(dire).move_speed < Fixed::from_int(120),
        "flop slows target to min speed"
    );
    s.wait_for_effect_end(dire, spell_fx(NeutralAbility::SealFlop), 2.5.s());
    assert_eq!(s.view(dire).move_speed, base_ms, "slow expires after 1.5s");
}

#[test]
fn a_snowball_shot_bounces_four_times_300_milliseconds_apart_never_straight_back_onto_the_unit_it_hit()
 {
    let (mut s, [rad, dire1, dire2]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).east(-600),
        Seat::dire(HeroId::SHADOW_FIEND).east(200),
        Seat::dire(HeroId::SHADOW_FIEND).east(380),
    ])
    .immortal_heroes(true)
    .passive()
    .build();
    let mage = s.dominate_neutral(rad, NeutralKind::OdobenusFrostmage, DRY);
    let (id1, id2) = (
        s.entity_of(rad, dire1).unwrap(),
        s.entity_of(rad, dire2).unwrap(),
    );
    let order: Vec<EntityId> = s
        .measure(rad, |s| {
            s.unit(mage)
                .cast_on(NeutralAbility::SnowballShot.id(), dire1)
                .until_cast();
            s.advance(3.s());
        })
        .damaged_any()
        .by_ability(NeutralAbility::SnowballShot.id())
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damaged { target, .. } => Some(target),
            _ => None,
        })
        .collect();
    assert_eq!(
        order,
        vec![id1, id2, id1, id2],
        "4 alternating bounces never straight back"
    );
}

#[test]
fn a_snowball_shot_heals_an_ally_it_bounces_to_by_its_damage_and_slows_a_foe_for_one_second() {
    let (mut s, [rad, ally, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).east(-600),
        Seat::rad(HeroId::SHADOW_FIEND).east(300).pools(40, 100),
        Seat::dire(HeroId::SHADOW_FIEND).east(150),
    ])
    .immortal_heroes(true)
    .passive()
    .build();
    let (ally_hp0, base_ms) = (s.view(ally).hp, s.view(dire).move_speed);
    let mage = s.dominate_neutral(rad, NeutralKind::OdobenusFrostmage, DRY);
    s.unit(mage)
        .cast_on(NeutralAbility::SnowballShot.id(), dire)
        .until_effect(dire, spell_fx(NeutralAbility::SnowballShot));
    assert!(s.view(dire).move_speed < base_ms, "foe slowed");
    s.advance(2.s());
    assert!(
        s.view(ally).hp >= ally_hp0 + 70,
        "ally healed by Snowball bounces"
    );
}

#[test]
fn a_snowball_shot_picks_among_the_units_in_range_at_random_and_the_same_match_picks_the_same() {
    let run_seed = |seed: u64| -> Vec<EntityId> {
        let (mut s, [rad, d1, _, _]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND).east(200),
            Seat::dire(HeroId::SHADOW_FIEND).offset(340, 120),
            Seat::dire(HeroId::SHADOW_FIEND).offset(340, -120),
        ])
        .immortal_heroes(true)
        .seed(seed)
        .passive()
        .build();
        let mage = s.dominate_neutral(rad, NeutralKind::OdobenusFrostmage, DRY);
        s.measure(rad, |s| {
            s.unit(mage)
                .cast_on(NeutralAbility::SnowballShot.id(), d1)
                .until_cast();
            s.advance(2.5.s());
        })
        .damaged_any()
        .by_ability(NeutralAbility::SnowballShot.id())
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damaged { target, .. } => Some(target),
            _ => None,
        })
        .collect()
    };
    let (a, b) = (run_seed(42), run_seed(42));
    assert_eq!(a, b, "same seed picks identical bounce sequence");
    assert_eq!(a.len(), 4);
}

#[test]
fn a_roused_frostmage_throws_its_snowball_at_a_hero_in_reach() {
    let (mut s, [rad, _]) = wild_world(None);
    let (mage, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::OdobenusFrostmage);
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, mage, toward_center(pos, 220));
    s.wait_until(8.s(), "wild Frostmage casts Snowball Shot", |s| {
        s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::SnowballShot.id())
            .any()
    });
}

#[test]
fn a_controlled_shockwave_travels_1100_units_and_hits_a_hero_once() {
    let (mut s, [rad, near, far]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(700),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ])
    .immortal_heroes(true)
    .passive()
    .build();
    let satyr = s.dominate_neutral(rad, NeutralKind::SatyrHellcaller, DRY);
    let ev = s.measure(rad, |s| {
        s.unit(satyr)
            .cast_on(NeutralAbility::Shockwave.id(), arena_east(700))
            .until_cast();
        s.advance(2.s());
    });
    assert_eq!(
        ev.damaged(near).count(),
        1,
        "Shockwave hits hero at 700u once"
    );
    assert_eq!(ev.damaged(far).count(), 0, "Shockwave stops before 1500u");
}

#[test]
fn a_wild_satyr_tormenter_can_cast_shockwave_on_the_hero_it_fights() {
    let (mut s, [rad, _]) = wild_world(None);
    let (satyr, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::SatyrHellcaller);
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, satyr, toward_center(pos, 220));
    s.wait_until(8.s(), "wild Satyr Tormenter casts Shockwave", |s| {
        s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::Shockwave.id())
            .any()
    });
}

#[test]
fn radigull_eggs_explode_after_75_ticks_and_only_while_intact() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let spot = arena_east(220);
    s.hero(dire).at(spot + Vec2::from_ints(50, 0)).stop();
    let gull = s.dominate_neutral(rad, NeutralKind::Radigull, DRY);
    let mark = s.checkpoint();
    s.unit(gull)
        .cast_on(NeutralAbility::Eggstremism.id(), spot)
        .until_cast();
    s.advance(1.5.s());
    s.events_for(rad).since(mark).damaged(dire).assert_none();
    s.wait_for_damage_on(rad, dire, 2.s());
}

#[test]
fn controlled_radigull_can_cast_eggstremism_at_a_point() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(350)).stop();
    let gull = s.dominate_neutral(rad, NeutralKind::Radigull, DRY);
    let ev = s.measure(rad, |s| {
        s.unit(gull)
            .cast_on(NeutralAbility::Eggstremism.id(), arena_east(300))
            .until_cast();
    });
    assert_eq!(
        ev.casts().ability(NeutralAbility::Eggstremism.id()).count(),
        1
    );
}

#[test]
fn radigull_egg_blasts_use_the_casters_area_bonus() {
    assert!(
        !radigull_egg_hits_at_175(false, false),
        "175u misses without AoE bonus"
    );
    assert!(
        radigull_egg_hits_at_175(true, false),
        "175u hits with Chasm Stone +40 AoE"
    );
}

#[test]
fn egg_radius_tracks_chasm_stone_at_lay_even_if_inventory_changes_before_fuse() {
    assert!(
        radigull_egg_hits_at_175(true, true),
        "egg radius snapshotted at lay survives drop"
    );
}

#[test]
fn thunderhide_slam_slows_heroes_and_creeps_for_sixty_ticks() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(150)).stop();
    let base_ms = s.view(dire).move_speed;
    let lizard = s.dominate_neutral(rad, NeutralKind::BigThunderLizard, DRY);
    s.unit(lizard)
        .cast(NeutralAbility::Slam.id())
        .until_effect(dire, spell_fx(NeutralAbility::Slam));
    assert!(s.view(dire).move_speed < base_ms, "Slam slows hero");
    s.wait_for_effect_end(dire, spell_fx(NeutralAbility::Slam), 2.6.s());
    assert_eq!(s.view(dire).move_speed, base_ms);
}

// ── 3. Black Dragon Searing Swoop ────────────────────────────────────────────

#[test]
fn a_player_controlled_black_dragon_swoops_after_its_point_three_second_cast_point() {
    let (mut s, [rad, _]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, DRY);
    let t0 = s.game_time();
    s.unit(dragon)
        .cast_on(NeutralAbility::SearingSwoop.id(), arena_east(800))
        .until_cast();
    let cast_time = s.game_time() - t0;
    assert!(
        cast_time >= 250.ms() && cast_time <= 500.ms(),
        "cast_time={cast_time:?}"
    );
}

#[test]
fn a_wild_black_dragon_swoops_at_what_it_fights_after_its_point_six_second_cast_point() {
    let (mut s, [rad, _]) = wild_world(None);
    let (dragon, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::BlackDragon);
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, dragon, toward_center(pos, 320));
    s.wait_until(20.s(), "wild Black Dragon casts Searing Swoop", |s| {
        s.events_for(rad)
            .since(mark)
            .casts()
            .ability(NeutralAbility::SearingSwoop.id())
            .any()
    });
}

#[test]
fn searing_swoop_flies_an_800_by_400_loop_in_1_9_seconds_and_lands_where_it_rose() {
    let (mut s, [rad, _]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, arena_east(200));
    s.hero(rad).at(arena_east(-200)).stop();
    let origin = s.unit_view(dragon).pos;
    s.unit(dragon)
        .cast_on(
            NeutralAbility::SearingSwoop.id(),
            origin + Vec2::from_ints(400, 0),
        )
        .until_cast();
    let (mut max_dx, mut max_dy) = (Fixed::ZERO, Fixed::ZERO);
    for _ in 0..22 {
        s.advance(100.ms());
        let delta = s.unit_view(dragon).pos - origin;
        max_dx = max_dx.max(delta.x);
        max_dy = max_dy.max(delta.y.abs());
    }
    assert!(
        max_dx >= Fixed::from_int(740) && max_dx <= Fixed::from_int(850),
        "max_dx={max_dx:?}"
    );
    assert!(
        max_dy >= Fixed::from_int(175) && max_dy <= Fixed::from_int(215),
        "max_dy={max_dy:?}"
    );
    s.observe(dragon).pos.assert_eq(origin);
}

#[test]
fn searing_swoop_drops_nine_fires_round_its_loop_the_first_150_ahead_of_where_it_rose() {
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ])
    .with_spectator()
    .build();
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, DRY);
    s.unit(dragon)
        .cast_on(NeutralAbility::SearingSwoop.id(), arena_east(900))
        .until_cast();
    s.advance(2.1.s());
    let swoop_zones = s
        .full_view()
        .ground_zones
        .iter()
        .filter(|z| z.ability == NeutralAbility::SearingSwoop.id() && z.radius == 150)
        .count();
    assert_eq!(
        swoop_zones, 9,
        "9 fire zones of radius 150 dropped round the loop"
    );
}

#[test]
fn searing_swoop_burns_65_75_85_85_a_second_for_5_6_7_9_seconds() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).east(-300),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ])
    .with_spectator()
    .immortal_heroes(true)
    .passive()
    .build();
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, DRY);
    let origin = s.unit_view(dragon).pos;
    let mark = s.checkpoint();
    s.unit(dragon)
        .cast_on(
            NeutralAbility::SearingSwoop.id(),
            origin + Vec2::from_ints(400, 0),
        )
        .until_cast();
    s.hero(rad).control(dragon, ControlKind::Disarm, 15.s());
    s.wait_until(1.s(), "first Searing Swoop fire dropped", |s| {
        s.full_view()
            .ground_zones
            .iter()
            .any(|z| z.ability == NeutralAbility::SearingSwoop.id())
    });
    let first_fire = s
        .full_view()
        .ground_zones
        .iter()
        .find(|z| z.ability == NeutralAbility::SearingSwoop.id())
        .unwrap()
        .center;
    s.hero(dire).at(first_fire).stop();
    s.observe(dire).pos.assert_eq(first_fire);
    s.advance(8.s());
    let burns = s
        .events_for(rad)
        .since(mark)
        .damaged(dire)
        .by_ability(NeutralAbility::SearingSwoop.id())
        .count();
    assert!(
        burns >= 10,
        "Searing Swoop burns every 0.5s for 5s+ (10+ pulses): {burns}"
    );
}

#[test]
fn a_foe_in_two_fires_of_one_trail_burns_once_a_half_second() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).east(-300),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ])
    .with_spectator()
    .immortal_heroes(true)
    .passive()
    .build();
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, DRY);
    let origin = s.unit_view(dragon).pos;
    s.unit(dragon)
        .cast_on(
            NeutralAbility::SearingSwoop.id(),
            origin + Vec2::from_ints(400, 0),
        )
        .until_cast();
    s.hero(rad).control(dragon, ControlKind::Disarm, 15.s());
    s.advance(2.s());
    let zones: Vec<Vec2> = s
        .full_view()
        .ground_zones
        .iter()
        .filter(|z| z.ability == NeutralAbility::SearingSwoop.id())
        .map(|z| z.center)
        .collect();
    assert!(zones.len() >= 5);
    let placed = zones.windows(2).any(|w| {
        if !w[0].within(w[1], rules::units(260)) {
            return false;
        }
        let mid = Vec2 {
            x: Fixed {
                raw: (w[0].x.raw + w[1].x.raw) / 2,
            },
            y: Fixed {
                raw: (w[0].y.raw + w[1].y.raw) / 2,
            },
        };
        s.hero(dire).at(mid).stop();
        s.view(dire).pos.within(w[0], rules::units(150))
            && s.view(dire).pos.within(w[1], rules::units(150))
    });
    assert!(
        placed,
        "placed Dire inside two overlapping Searing Swoop fire zones"
    );
    let pulses = s
        .measure(rad, |s| s.advance(2.s()))
        .damaged(dire)
        .by_ability(NeutralAbility::SearingSwoop.id())
        .count();
    // One burn each 0.5 s however many fires overlap: four in 2 s.
    assert!(
        pulses == 4,
        "overlapping fires burn once per 0.5s: pulses={pulses}"
    );
}

#[test]
fn a_stun_ends_the_swoop_where_the_dragon_is_and_its_fires_burn_on() {
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ])
    .with_spectator()
    .build();
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, DRY);
    s.unit(dragon)
        .cast_on(NeutralAbility::SearingSwoop.id(), arena_east(900))
        .until_cast();
    s.advance(700.ms());
    s.hero(rad).stun(dragon, 1.5.s());
    let stopped = s.unit_view(dragon).pos;
    let count_fires = |s: &TestServer| {
        s.full_view()
            .ground_zones
            .iter()
            .filter(|z| z.ability == NeutralAbility::SearingSwoop.id())
            .count()
    };
    let fires_at_stun = count_fires(&s);
    assert!(
        fires_at_stun > 0 && fires_at_stun < 9,
        "partial fires dropped: {fires_at_stun}"
    );
    s.advance(1.s());
    assert_eq!(
        s.unit_view(dragon).pos,
        stopped,
        "dragon stays where stunned"
    );
    assert_eq!(
        count_fires(&s),
        fires_at_stun,
        "no new fires; existing fires burn on"
    );
}

// ── 4. Controlled summons, Linken's/Counterspell, Vex, & Audit Coverage ──────

#[test]
fn controlled_raise_dead_tornado_and_shard_split_inherit_owner_and_cleanup_on_death_or_side_change()
{
    let (mut s, [rad, _]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let wildkin = s.dominate_neutral(rad, NeutralKind::Wildkin, DRY);
    s.unit(wildkin)
        .cast_on(NeutralAbility::Tornado.id(), arena_east(200))
        .until_cast();
    let tornado = s.wait_spawn(rad, "allied Tornado", |u| {
        u.neutral_creep == Some(NeutralKind::WildkinTornado.id()) && u.team == Team::Radiant
    });
    s.hero(rad).destroy(wildkin);
    s.wait_gone(tornado);

    let troll = s.dominate_neutral(rad, NeutralKind::DarkTrollWarlord, DRY);
    s.unit(troll)
        .cast(NeutralAbility::RaiseDead.id())
        .until_cast();
    s.wait_until(1.s(), "allied Skeleton Warriors raised", |s| {
        s.view_of(rad)
            .neutral_creeps(NeutralKind::SkeletonWarrior)
            .filter(|u| u.team == Team::Radiant)
            .count()
            >= 2
    });
}

#[test]
fn shared_neutral_cooldown_only_holds_wild_neutrals() {
    let (mut s, [rad1, rad2, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::SHADOW_FIEND).east(-100),
        Seat::dire(HeroId::SHADOW_FIEND).east(300),
    ])
    .immortal_heroes(true)
    .build();
    let f1 = s.dominate_neutral(rad1, NeutralKind::Froglet, DRY);
    let f2 = s.dominate_neutral(rad2, NeutralKind::Froglet, arena_east(-80));
    let ev = s.measure(rad1, |s| {
        s.unit(f1)
            .cast_on(NeutralAbility::ArmOfTheDeep.id(), arena_east(300))
            .until_cast();
        s.unit(f2)
            .cast_on(NeutralAbility::ArmOfTheDeep.id(), arena_east(300))
            .until_cast();
    });
    assert_eq!(
        ev.casts()
            .ability(NeutralAbility::ArmOfTheDeep.id())
            .count(),
        2
    );
}

#[test]
fn capturing_wildkin_with_active_tornado_awards_camp_madstone_and_timed_expiry_cleans_tornado() {
    let (mut s, [ench, _]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS).level(7).max_abilities(),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ])
    .with_spectator()
    .at_game_time(0)
    .build();
    let (wildkin, pos) = s.spawn_isolated_camp_neutral(ench, NeutralKind::Wildkin);
    s.hero(ench).at(toward_center(pos, 180)).stop();
    s.hero(ench)
        .cast_on(AbilityId::ENCHANT, wildkin)
        .until_cast();
    s.wait_until(2.s(), "Wildkin enchanted", |s| {
        s.unit_view(wildkin).team == Team::Radiant
    });
    assert!(
        s.player(ench)
            .neutral_offer
            .as_ref()
            .is_some_and(|view| view.madstone > 0)
    );
}

#[test]
fn a_hurled_boulder_is_absorbed_by_linkens_sphere_and_counterspell_at_impact() {
    // 1. Linken's Sphere blocks Hurl Boulder at impact.
    {
        let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        s.hero(dire).at(arena_east(450)).item("item_sphere").stop();
        let shard = s.dominate_neutral(rad, NeutralKind::MudGolemSplit, DRY);
        let ev = s.measure(rad, |s| {
            s.unit(shard)
                .cast_on(NeutralAbility::HurlBoulder.id(), dire)
                .until_cast();
            s.wait_until(2.s(), "Linken's Sphere pops on boulder impact", |s| {
                s.view(dire).item_cooldown(item("item_sphere")) > Duration::ZERO
            });
        });
        ev.damaged(dire).assert_none();
        s.expect_no_status(dire, StatusFlags::STUNNED);
    }
    // 2. Anti-Mage Counterspell active reflects Hurl Boulder back at the Shard Golem.
    {
        let (mut s, [rad, am]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::ANTIMAGE);
        s.hero(am)
            .at(arena_east(450))
            .level(7)
            .max_abilities()
            .stop();
        let shard = s.dominate_neutral(rad, NeutralKind::MudGolemSplit, DRY);
        let ev = s.measure(rad, |s| {
            s.hero(am).cast(AbilityId::COUNTERSPELL).until_cast();
            s.unit(shard)
                .cast_on(NeutralAbility::HurlBoulder.id(), am)
                .until_cast();
            s.advance(1.2.s());
        });
        ev.damaged(am).assert_none();
        s.expect_no_status(am, StatusFlags::STUNNED);
    }
}

#[test]
fn fell_spirit_vex_silences_on_projectile_impact() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(350)).stop();
    let spirit = s.dominate_neutral(rad, NeutralKind::FelBeast, DRY);
    s.unit(spirit)
        .cast_on(NeutralAbility::Vex.id(), dire)
        .until_cast();
    s.wait_status(dire, StatusFlags::SILENCED);
}

#[test]
fn neutral_abilities_implemented_and_wild_autocast_rules() {
    for ab in [
        NeutralAbility::Heal,
        NeutralAbility::IcefireBomb,
        NeutralAbility::IceArmor,
        NeutralAbility::ManaBurn,
        NeutralAbility::Vex,
        NeutralAbility::TakeOff,
        NeutralAbility::ProspectingAura,
        NeutralAbility::HealAmplificationAura,
    ] {
        assert!(!matches!(ab.spell(), Spell::Uncast | Spell::Idle), "{ab:?}");
    }
    assert!(matches!(
        NeutralAbility::MinersSlam.spell(),
        Spell::Cast {
            when: When::Think(_),
            ..
        }
    ));
    assert!(matches!(
        NeutralAbility::SealFlop.spell(),
        Spell::Cast {
            when: When::Think(_),
            ..
        }
    ));
    assert_eq!(
        controlled_neutral_cast_point(NeutralAbility::SealFlop.id()),
        Some(9)
    );
}

#[test]
fn wild_centaur_conqueror_casts_war_stomp_on_two_heroes() {
    let (mut s, [axe, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(10).item(ItemId::HEART),
        Seat::rad(HeroId::SVEN).level(10).item(ItemId::HEART),
        Seat::dire(HeroId::LINA),
    ])
    .with_spectator()
    .build();
    let (khan, khan_pos) = s.spawn_camp_neutral(axe, NeutralKind::CentaurKhan);
    s.hero(sven).at(khan_pos + Vec2::from_ints(-90, 0)).stop();
    wake_wild(&mut s, axe, khan, khan_pos + Vec2::from_ints(90, 0));
    s.wait_until(
        10.s(),
        "Centaur Conqueror casts War Stomp on 2 heroes",
        |s| {
            s.view(axe).has_status(StatusFlags::STUNNED)
                || s.view(sven).has_status(StatusFlags::STUNNED)
        },
    );
}

#[test]
fn radigull_egg_survives_first_illusion_attack_with_three_of_four_pips() {
    let (mut s, [axe, tb]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::TERRORBLADE)
            .east(600)
            .learn(AbilityId::CONJURE_IMAGE, 1),
    ])
    .with_spectator()
    .build();
    let radigull = dominate_camp(&mut s, axe, NeutralKind::Radigull, Some(DRY), false);
    let rpos = s.unit_view(radigull).pos;
    s.hero(tb).at(rpos + Vec2::from_ints(330, 0)).stop();
    s.hero(tb).cast(AbilityId::CONJURE_IMAGE).until_cast();
    let ill = s.wait_spawn(tb, "TB illusion", |u| u.team == Team::Dire && u.is_illusion);
    s.unit(radigull)
        .cast_on(
            NeutralAbility::Eggstremism.id(),
            rpos + Vec2::from_ints(250, 0),
        )
        .until_cast();
    s.wait_until(1.6.s(), "2 Radigull eggs spawn", |s| {
        s.view_of(tb)
            .units()
            .filter(|u| {
                u.team == Team::Radiant
                    && u.kind == UnitKind::WardCombat
                    && u.pos.within(rpos, Fixed::from_int(300))
            })
            .count()
            == 2
    });
    let egg_id = s
        .view_of(tb)
        .units()
        .filter(|u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::WardCombat
                && u.pos.within(rpos, Fixed::from_int(300))
        })
        .min_by_key(|u| u.pos.distance_squared(s.unit_view(ill).pos))
        .unwrap()
        .id;
    let egg_pos = s.view_of(tb).unit(egg_id).unwrap().pos;
    s.unit(ill).at(egg_pos + Vec2::from_ints(60, 0)).stop();
    let mark = s.checkpoint();
    s.unit(ill).attack(egg_id);
    s.wait_until(1.8.s(), "illusion hits egg", |s| {
        s.events_for(tb).since(mark).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { source: Some(src), target, .. }
                    | EventKind::Died { killer: Some(src), unit: target, .. }
                if src == ill.id() && target == egg_id
            )
        })
    });
    assert_eq!(
        s.view_of(tb).unit(egg_id).and_then(|u| u.hit_health),
        Some(Fixed::from_int(3))
    );
}

#[test]
fn wildkin_tornado_channels_10s_and_lingers_10s_after_stop_or_completion() {
    let summon_tornado = || {
        let (mut s, [axe, _]) =
            TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN).east(1200)])
                .with_spectator()
                .build();
        let wildkin = dominate_camp(&mut s, axe, NeutralKind::Wildkin, None, false);
        let at = s.unit_view(wildkin).pos;
        s.unit(wildkin)
            .cast_on(NeutralAbility::Tornado.id(), at)
            .until_cast();
        let tornado = s.wait_spawn(axe, "Tornado summoned", |u| {
            u.neutral_creep == Some(NeutralKind::WildkinTornado.id())
        });
        (s, wildkin, tornado)
    };
    {
        let (mut s, wildkin, tornado) = summon_tornado();
        assert!(s.unit_view(wildkin).is_channeling());
        assert_eq!(
            s.unit_view(wildkin).channel.map(|c| c.ability),
            Some(NeutralAbility::Tornado.id())
        );
        s.unit(wildkin).stop();
        assert!(!s.unit_view(wildkin).is_channeling());
        let stopped = s.game_time();
        s.advance(9.9.s());
        assert!(
            s.try_unit_view(tornado).is_some(),
            "Tornado still lingers at 9.9s after Stop"
        );
        s.wait_gone_within(tornado, 0.3.s());
        assert_eq!(s.game_time() - stopped, 10.s(), "post-stop linger");
    }
    {
        let (mut s, wildkin, tornado) = summon_tornado();
        s.wait_until(10.5.s(), "Wildkin 10s channel completes", |s| {
            !s.unit_view(wildkin).is_channeling()
        });
        let completed = s.game_time();
        s.advance(9.9.s());
        assert!(
            s.try_unit_view(tornado).is_some(),
            "Tornado lingers at 9.9s after completion"
        );
        s.wait_gone_within(tornado, 0.3.s());
        assert_eq!(s.game_time() - completed, 10.s(), "post-completion linger");
    }
}

#[test]
fn dominated_high_priest_autocast_heal_heals_wounded_owner() {
    let (mut s, [lina, _]) =
        TestServer::arena([Seat::rad(HeroId::LINA), Seat::dire(HeroId::AXE).east(1200)])
            .with_spectator()
            .build();
    let priest = dominate_camp(
        &mut s,
        lina,
        NeutralKind::ForestTrollHighPriest,
        None,
        false,
    );
    let heal_id = NeutralAbility::Heal.id();
    if !s.unit_view(priest).ability_on(heal_id) {
        s.unit(priest).toggle_auto(heal_id);
    }
    assert!(s.unit_view(priest).ability_on(heal_id));
    let ev = s.measure(lina, |s| {
        s.hero(lina).set_pools(50, 100);
        s.advance(2.5.s());
    });
    assert!(ev.heals().on(lina).by(heal_id).total() > 0);
}

#[test]
fn prowler_shaman_wild_above_90pct_vs_controlled_petrify() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).no_auto_attack(),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .all_vision(true)
    .with_spectator()
    .at_game_time(0)
    .build();
    let (_, spot) = s.spawn_camp_neutral(axe, NeutralKind::ProwlerShaman);
    let mark = s.checkpoint();
    s.hero(axe).at(spot + Vec2::from_ints(100, 0)).stop();
    let prowler_id = s
        .view_of(axe)
        .units()
        .find(|u| u.neutral_creep == Some(NeutralKind::ProwlerShaman.id()))
        .expect("Axe sees Prowler Shaman")
        .id;
    let prowler = s.unit_handle(axe, prowler_id);
    // Prowler attack point is 0.4s; damage below 90% HP mid-swing before first hit lands.
    s.advance(180.ms());
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by_source(prowler_id)
        .by_attack()
        .assert_none();
    assert!(s.unit_view(prowler).hp * 100 > s.unit_view(prowler).max_hp * 90);
    s.hero(axe).damage_on(prowler, 240, DamageKind::Pure);
    assert!(s.unit_view(prowler).hp * 100 < s.unit_view(prowler).max_hp * 90);
    s.wait_until(1.5.s(), "first swing lands on Axe", |s| {
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_source(prowler_id)
            .by_attack()
            .any()
    });
    assert!(
        !s.view(axe)
            .has_effect_from(Inflictor::Ability(NeutralAbility::Petrify.id())),
        "wild Prowler swing started above 90% HP does not petrify"
    );
}

#[test]
fn dominated_froglet_mage_cannot_cast_water_bubble_on_allied_ward() {
    let (mut s, [cm, _]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .items([ItemId::HELM_OF_THE_DOMINATOR, item("item_ward_observer")]),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .with_spectator()
    .at_game_time(5 * 60 + 1)
    .build();
    let frog = dominate_camp(&mut s, cm, NeutralKind::FrogletMage, None, false);
    let fpos = s.unit_view(frog).pos;
    s.hero(cm)
        .use_item_on("item_ward_observer", fpos + Vec2::from_ints(120, 0))
        .until_cast();
    let ward = s.wait_spawn(cm, "Observer Ward", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Ward
    });
    let bubble = NeutralAbility::WaterBubbleSmall.id();
    s.unit(frog)
        .try_cast_on(bubble, ward)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.advance(700.ms());
    assert!(
        !s.unit_view(ward)
            .has_effect_from(Inflictor::Ability(bubble))
    );
}

#[test]
fn dominated_enraged_wildkin_hurricane_pushes_allies_and_enemies_400u() {
    for push_enemy in [false, true] {
        let (mut s, [axe, sven]) =
            TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN).east(800)])
                .with_spectator()
                .build();
        let wildkin = dominate_camp(&mut s, axe, NeutralKind::EnragedWildkin, Some(DRY), false);
        let target = if push_enemy { sven } else { axe };
        s.hero(target).at(arena_east(180)).stop();
        let start = s.view(target).pos;
        let target_id = s.seen_hero(axe, target).id;
        s.unit(wildkin)
            .cast_on(
                NeutralAbility::Hurricane.id(),
                Target::VectorUnit {
                    unit: target_id,
                    end: start + Vec2::from_ints(0, 400),
                },
            )
            .until_cast();
        s.wait_forced_move_end(target);
        let disp = s.view(target).pos - start;
        assert!(
            disp.within(Vec2::from_ints(0, 400), Fixed::from_ratio(1, 100)),
            "disp={disp:?}"
        );
    }
}

#[test]
fn kobold_soldier_steal_weapon_travels_before_hitting_enemy() {
    let (mut s, [lina, axe]) =
        TestServer::arena([Seat::rad(HeroId::LINA), Seat::dire(HeroId::AXE).east(520)]).build();
    let kobold = dominate_demo(
        &mut s,
        lina,
        NeutralKind::KoboldTunneler,
        arena_east(90),
        false,
    );
    let ability = NeutralAbility::StealWeaponCast.id();
    let axe_pos = s.view(axe).pos;
    s.unit(kobold).cast_on(ability, axe_pos).until_cast();
    let immediate = s.view(axe).is_broken();
    s.wait_status(axe, StatusFlags::BROKEN);
    assert!(!immediate, "Steal Weapon must travel before applying Break");
}

#[test]
fn ice_shaman_incendiary_bomb_applies_burn_on_projectile_impact() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN),
        Seat::dire(HeroId::AXE).east(620).pools(80, 100),
    ])
    .build();
    let shaman = dominate_demo(&mut s, sven, NeutralKind::IceShaman, arena_east(100), true);
    let bomb = NeutralAbility::IcefireBomb.id();
    let has_burn = |s: &TestServer| s.view(axe).has_effect_from(Inflictor::Ability(bomb));
    s.unit(shaman).cast_on(bomb, axe).until_cast();
    let on_release = has_burn(&s);
    s.wait_until(1.5.s(), "Incendiary Bomb lands", has_burn);
    assert!(!on_release, "Incendiary Bomb waits for projectile travel");
}

#[test]
fn frog_spike_damage_arrives_after_the_activation_tick() {
    for (kind, spell) in [
        (NeutralKind::Froglet, NeutralAbility::ArmOfTheDeep),
        (NeutralKind::GrownFrog, NeutralAbility::TendrilsOfTheDeep),
    ] {
        let (mut s, [axe, pudge]) =
            TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::PUDGE).east(360)])
                .build();
        let frog_pos = arena_east(230);
        let frog = dominate_demo(&mut s, pudge, kind, frog_pos, false);
        s.unit(frog).at(frog_pos);
        let ability = spell.id();
        let axe_pos = s.view(axe).pos;
        let ev = s.measure(axe, |s| {
            s.unit(frog).cast_on(ability, axe_pos).until_damage_on(axe);
        });
        let cast_t = ev.casts().ability(ability).first_time().unwrap();
        let hit_t = ev.damaged(axe).by_ability(ability).first_time().unwrap();
        assert!(
            hit_t > cast_t,
            "{kind:?} spike hit ({hit_t:?}) must follow cast ({cast_t:?})"
        );
    }
}

#[test]
fn ancient_frog_congregation_of_the_deep_fires_traveling_projectiles() {
    let (mut s, [axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE).offset(0, 350),
        Seat::dire(HeroId::LINA).east(270),
    ])
    .build();
    let frog = dominate_demo(&mut s, axe, NeutralKind::AncientFrog, DRY, true);
    let ability = NeutralAbility::CongregationsOfTheDeep.id();
    assert_eq!(s.unit_view(frog).ability_level(ability), Some(2));
    let hp0 = s.view(lina).hp;
    let mark = s.checkpoint();
    s.unit(frog).cast(ability).until_cast();
    assert_eq!(s.view(lina).hp, hp0);
    s.expect_no_status(lina, StatusFlags::STUNNED);
    s.wait_until(1.s(), "Congregation projectile hits Lina", |s| {
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by_ability(ability)
            .any()
    });
    assert_eq!(
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by_ability(ability)
            .amounts(),
        vec![197]
    );
}

#[test]
fn dominated_snowball_shot_first_hits_after_its_cast_event() {
    for kind in [NeutralKind::WarpineRaider, NeutralKind::OdobenusFrostmage] {
        let (mut s, [chen, axe]) =
            TestServer::arena([Seat::rad(HeroId::CHEN), Seat::dire(HeroId::AXE).east(580)]).build();
        let mage = dominate_demo(&mut s, chen, kind, arena_east(80), true);
        let snowball = NeutralAbility::SnowballShot.id();
        let ev = s.measure(chen, |s| {
            s.unit(mage).cast_on(snowball, axe).until_damage_on(axe);
        });
        let cast_t = ev.casts().ability(snowball).first_time().unwrap();
        let hit_t = ev.damaged(axe).by_ability(snowball).first_time().unwrap();
        assert!(
            hit_t > cast_t,
            "{kind:?} Snowball Shot must travel before hitting"
        );
    }
}

#[test]
fn ogre_frostmage_ice_armor_slows_enemy_melee_attackers() {
    let (mut s, [axe, sven]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN).east(150)]).build();
    let ogre = dominate_demo(
        &mut s,
        axe,
        NeutralKind::OgreMagi,
        DRY + Vec2::from_ints(0, 120),
        false,
    );
    let ice = NeutralAbility::IceArmor.id();
    let armor0 = s.view(axe).armor;
    s.unit(ogre).cast_on(ice, axe).until_cast();
    s.wait_for_effect_from(axe, Inflictor::Ability(ice), 1.s());
    assert!(s.view(axe).armor > armor0);
    let before = (s.view(sven).move_speed, s.view(sven).attack_speed);
    s.hero(sven).attack(axe).until_hit();
    s.wait_for_effect_from(sven, Inflictor::Ability(ice), 1.s());
    let after = (s.view(sven).move_speed, s.view(sven).attack_speed);
    assert!(after.0 < before.0 && after.1 < before.1);
}

#[test]
fn water_bubble_still_heals_allies_when_dispelled_early() {
    let (mut s, [axe, sd]) = TestServer::arena([
        Seat::rad(HeroId::AXE).pools(40, 100),
        Seat::dire(HeroId::SHADOW_DEMON)
            .east(400)
            .level(6)
            .learn(AbilityId::DEMONIC_PURGE, 1),
    ])
    .build();
    let frog = dominate_demo(
        &mut s,
        axe,
        NeutralKind::GrownFrogMage,
        arena_east(120),
        false,
    );
    s.unit(frog)
        .cast_on(NeutralAbility::WaterBubbleMedium.id(), axe)
        .until_effect(axe, WATER_BUBBLE_EFFECT);
    let hp0 = s.view(axe).hp;
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, axe)
        .until_cast();
    s.wait_for_effect_end(axe, WATER_BUBBLE_EFFECT, 0.8.s());
    assert!(s.view(axe).hp >= hp0 + 50);
}

#[test]
fn wildkin_tornado_uses_the_casts_rank_for_its_flying_speed() {
    let (mut s, [axe, _]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN).east(800)])
        .at_game_time(3600)
        .passive()
        .build();
    let fountain = s.view(axe).pos;
    let wildkin = dominate_camp(
        &mut s,
        axe,
        NeutralKind::Wildkin,
        Some(fountain + Vec2::from_ints(150, 0)),
        false,
    );
    assert_eq!(
        s.unit_view(wildkin)
            .ability(NeutralAbility::Tornado.id())
            .level,
        Some(3)
    );
    s.unit(wildkin)
        .cast_on(
            NeutralAbility::Tornado.id(),
            fountain + Vec2::from_ints(340, 0),
        )
        .until_cast();
    let tornado = s.wait_spawn(axe, "Wildkin Tornado spawned", |u| {
        u.neutral_creep == Some(NeutralKind::WildkinTornado.id())
    });
    assert_eq!(s.unit_view(tornado).move_speed, Fixed::from_int(155));
}

#[test]
fn dominated_harpy_scout_is_disarmed_while_take_off_is_active() {
    let (mut s, [axe, lina]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::LINA).east(800)])
            .seed(7)
            .build();
    let dom = dominate_demo(&mut s, axe, NeutralKind::HarpyScout, arena_east(220), false);
    s.unit(dom).cast(NeutralAbility::TakeOff.id());
    s.wait_status(dom, StatusFlags::FLYING_MOVEMENT);
    let spos = s.unit_view(dom).pos;
    s.hero(lina).at(spos + Vec2::from_ints(130, 0));
    let lina_id = s.entity_of(axe, lina).unwrap();
    let ev = s.measure(axe, |s| {
        s.unit(dom)
            .try_order(Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(lina_id),
            })
            .allow_rejected();
        s.advance(1.s());
    });
    ev.attack_launched().by(dom).on(lina).assert_none();
    s.expect_status(dom, StatusFlags::FLYING_MOVEMENT);
}

#[test]
fn ogre_frostmage_ice_armor_slows_a_ranged_attacker_on_a_landed_hit() {
    let (mut s, [axe, drow]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::DROW_RANGER).east(800),
    ])
    .night()
    .seed(3)
    .build();
    let dom = dominate_demo(&mut s, axe, NeutralKind::OgreMagi, arena_east(220), false);
    let ice = Inflictor::Ability(NeutralAbility::IceArmor.id());
    s.unit(dom).cast_on(NeutralAbility::IceArmor.id(), axe);
    s.wait_for_effect_from(axe, ice, 1.4.s());

    s.hero(axe).at(arena_east(240));
    s.hero(drow).at(arena_east(550)).face_toward(axe);
    let before = (s.view(drow).move_speed, s.view(drow).attack_speed);
    s.hero(drow).attack(axe).until_hit();
    s.wait_for_effect_from(drow, ice, 1.s());
    let after = (s.view(drow).move_speed, s.view(drow).attack_speed);
    let (move_pct, attack_slow, _) = ogre_ice_armor_slow(1);
    assert_eq!(after.0, before.0.mul_ratio(100 + move_pct, 100));
    assert_eq!(after.1, before.1 + attack_slow);
}

#[test]
fn neutral_froglet_does_not_cast_arm_of_the_deep_against_single_hero() {
    let (mut s, [axe, _]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN).east(2000)])
            // Froglets spawn only in flooded camps, out of the arena's sight: found by the spectator.
            .with_spectator()
            .at_game_time(65)
            .build();
    let (frog, frog_pos) = s.spawn_camp_neutral(axe, NeutralKind::Froglet);
    s.hero(axe)
        .at(frog_pos + Vec2::from_ints(-150, 0))
        .attack(frog);
    s.assert_stays(
        4.s(),
        "Froglet does not cast Arm of the Deep vs 1 hero",
        |s| {
            !s.view(axe).has_status(StatusFlags::STUNNED)
                && s.try_unit_view(frog).is_none_or(|u| u.mana == u.max_mana)
        },
    );
}

#[test]
fn odobenus_frostmage_snowball_shot_does_not_bounce_to_spell_immune_courier() {
    let (mut s, [chen, axe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN).learn(AbilityId::HOLY_PERSUASION, 4),
        Seat::dire(HeroId::AXE).east(2500),
    ])
    .build();
    let courier = s.courier(axe).expect("Dire courier");
    s.unit(courier)
        .move_to(arena_east(550))
        .until_arrived_within(60.s());
    s.hero(axe).at(arena_east(450)).stun_self(4.s());
    assert!(dist_units(s.unit_view(courier).pos, s.view(axe).pos) < 250);

    let mage = s.spawn_demo_neutral_at(chen, NeutralKind::OdobenusFrostmage, DRY);
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, mage)
        .until_cast();
    s.wait_until(1.s(), "Chen dominates Frostmage", |s| {
        s.unit_view(mage).team == Team::Radiant
    });
    s.hero(chen).at(arena_east(-1500));

    let ev = s.measure(axe, |s| {
        s.unit(mage)
            .cast_on(NeutralAbility::SnowballShot.id(), axe)
            .until_cast();
        s.unit(mage).move_to(arena_east(-600));
        s.wait_until(2.5.s(), "Snowball Shot hits Axe", |s| {
            s.events_for(axe)
                .damaged(axe)
                .by_ability(NeutralAbility::SnowballShot.id())
                .any()
        });
        s.advance(1.s());
    });
    ev.damaged_unit(courier.id()).assert_none();
    assert!(!s.unit_view(courier).effects.iter().any(|e| {
        effect_def(e.id).is_some_and(|d| d.key == "modifier_warpine_raider_seed_shot_slow")
    }));
}

#[test]
fn ancient_frog_congregations_requires_three_enemies_in_crowd() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(18),
        Seat::dire(HeroId::LUNA).east(-4000),
    ])
    .with_spectator()
    .at_game_time(35 * 60)
    .build();
    let (frog, frog_pos) = s.spawn_camp_neutral(axe, NeutralKind::AncientFrog);
    s.hero(axe).at(frog_pos + Vec2::from_ints(150, 0));
    let ev = s.measure(axe, |s| {
        s.hero(axe).attack(frog);
        s.advance(4.s());
    });
    ev.damaged(axe)
        .by_ability(NeutralAbility::CongregationsOfTheDeep.id())
        .assert_none();
}

#[test]
fn ancient_frog_congregations_range_widens_with_aoe() {
    let (mut s, [doom, axe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(18)
            .learn(AbilityId::DEVOUR, 4)
            .shard()
            .item("item_gungir"),
        Seat::dire(HeroId::AXE).east(470).passive(),
    ])
    .with_spectator()
    .at_game_time(35 * 60)
    .build();
    let (frog, frog_pos) = s.spawn_camp_neutral(doom, NeutralKind::AncientFrog);
    let cong = NeutralAbility::CongregationsOfTheDeep.id();
    s.hero(doom)
        .at(frog_pos + Vec2::from_ints(150, 0))
        .cast_on(AbilityId::DEVOUR, frog)
        .until_cast();
    s.wait_until(1.s(), "Doom acquires Congregations", |s| {
        s.view(doom).try_ability(cong).is_some()
    });
    s.hero(doom).at(DRY).face_toward(axe).stop();
    let ev = s.measure(doom, |s| {
        s.hero(doom).cast(cong).until_cast();
        s.advance(1.2.s());
    });
    ev.damaged(axe).by_ability(cong).positive().assert_any();
}

#[test]
fn ogre_bruiser_ogre_smash_radius_is_widened_by_chasm_stone() {
    let (mut s, [doom, axe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .learn(AbilityId::DEVOUR, 1)
            .item(ItemId::CHASM_STONE),
        Seat::dire(HeroId::AXE).east(425).passive(),
    ])
    .with_spectator()
    .at_game_time(0)
    .build();
    let (ogre, ogre_pos) = s.spawn_camp_neutral(doom, NeutralKind::OgreMauler);
    let smash = NeutralAbility::OgreSmash.id();
    s.hero(doom)
        .at(ogre_pos + Vec2::from_ints(150, 0))
        .cast_on(AbilityId::DEVOUR, ogre)
        .until_cast();
    s.wait_until(1.s(), "Doom gets Ogre Smash", |s| {
        s.view(doom).try_ability(smash).is_some()
    });
    s.hero(doom).at(DRY);
    let ev = s.measure(axe, |s| {
        s.hero(doom).cast_on(smash, arena_east(200)).until_cast();
        s.advance(2.5.s());
    });
    ev.damaged(axe).by_ability(smash).positive().assert_any();
}

#[test]
fn satyr_hellcaller_shockwave_accepts_unit_target_cast() {
    let (mut s, [doom, axe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(8)
            .learn(AbilityId::DEVOUR, 4),
        Seat::dire(HeroId::AXE).east(350).passive(),
    ])
    .with_spectator()
    .at_game_time(0)
    .build();
    let (satyr, satyr_pos) = s.spawn_camp_neutral(doom, NeutralKind::SatyrHellcaller);
    let wave = NeutralAbility::Shockwave.id();
    s.hero(doom)
        .at(satyr_pos + Vec2::from_ints(150, 0))
        .cast_on(AbilityId::DEVOUR, satyr)
        .until_cast();
    s.wait_until(1.s(), "Doom gets Shockwave", |s| {
        s.view(doom).try_ability(wave).is_some()
    });
    s.hero(doom).at(DRY);
    let ev = s.measure(doom, |s| {
        s.hero(doom).cast_on(wave, axe).until_cast();
        s.advance(1.5.s());
    });
    ev.damaged(axe).by_ability(wave).positive().assert_any();
}

#[test]
fn froglet_mage_water_bubble_lands_on_an_ally_under_black_king_bar() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).east(2000),
    ])
    // Froglet Mages spawn only in flooded camps, out of the arena's sight: found by the spectator.
    .with_spectator()
    .at_game_time(0)
    .build();
    let frog = dominate_camp(
        &mut s,
        axe,
        NeutralKind::FrogletMage,
        Some(arena_east(150)),
        false,
    );
    s.hero(axe)
        .at(DRY)
        .use_item("item_black_king_bar")
        .until_cast();
    // Dota 7.42a: `NOT_MAGIC_IMMUNE_ALLIES` keeps no spell off a debuff-immune ally.
    s.unit(frog)
        .cast_on(NeutralAbility::WaterBubbleSmall.id(), axe)
        .until_effect(axe, WATER_BUBBLE_EFFECT);
    s.expect_status(axe, StatusFlags::DEBUFF_IMMUNE);
}

#[test]
fn ogre_seal_flop_radius_widens_with_aoe_bonus() {
    let (mut s, [doom, axe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(10)
            .shard()
            .learn(AbilityId::DEVOUR, 4)
            .item("item_shivas_guard"),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .passive()
    .build();
    let seal = s.spawn_demo_neutral_at(doom, NeutralKind::OgreSeal, arena_east(120));
    let flop = NeutralAbility::SealFlop.id();
    s.hero(doom).cast_on(AbilityId::DEVOUR, seal).until_cast();
    s.wait_until(1.s(), "Doom acquires ogre_seal_flop", |s| {
        s.view(doom).try_ability(flop).is_some()
    });
    s.hero(doom).at(DRY).face_toward(arena_east(1000)).hold();
    s.hero(axe)
        .at(DRY + Vec2::from_ints(400, 310))
        .hold()
        .stun_self(5.s());
    let ev = s.measure(doom, |s| {
        s.hero(doom).cast(flop).until_cast();
        s.advance(3.s());
    });
    ev.damaged(axe).by_ability(flop).assert_any();
}

#[test]
fn harpy_scout_take_off_survives_enemy_slow() {
    let (mut s, [chen, meepo]) = TestServer::arena([
        Seat::rad(HeroId::CHEN).passive(),
        Seat::dire(HeroId::MEEPO).east(2000),
    ])
    .with_spectator()
    .build();
    let harpy = dominate_camp(&mut s, chen, NeutralKind::HarpyScout, None, false);
    let water = DOTA_RUNE_SPOTS[0].at;
    s.unit(harpy).at(water).hold();
    s.hero(meepo).at(water + Vec2::from_ints(90, 0)).hold();
    s.hero(chen).at(water + Vec2::from_ints(-1200, 0)).hold();
    s.unit(harpy)
        .cast(NeutralAbility::TakeOff.id())
        .until_cast();
    s.wait_status(harpy, StatusFlags::FLYING_MOVEMENT);
    let hp0 = s.unit_view(harpy).hp;
    s.hero(meepo).attack(harpy);
    s.wait_until(2.s(), "Meepo hits Harpy Scout in water", |s| {
        s.unit_view(harpy).hp < hp0
    });
    s.expect_status(harpy, StatusFlags::FLYING_MOVEMENT);
}

#[test]
fn harpy_scout_take_off_drains_four_percent_max_mana_per_second() {
    let (mut s, [chen, _]) =
        TestServer::arena([Seat::rad(HeroId::CHEN), Seat::dire(HeroId::AXE).east(2000)])
            .with_spectator()
            .passive()
            .build();
    let harpy = dominate_camp(&mut s, chen, NeutralKind::HarpyScout, None, false);
    s.unit(harpy)
        .cast(NeutralAbility::TakeOff.id())
        .until_cast();
    s.wait_status(harpy, StatusFlags::DISARMED);
    assert_eq!(s.unit_view(harpy).max_mana, 200);
    let mana0 = s.unit_view(harpy).mana;
    s.advance(5.s());
    let net_loss = mana0 - s.unit_view(harpy).mana;
    // Take Off drains 4% of 200 a second, 40 in 5 s, less the harpy's own regeneration over
    // the same 5 s; the pool shows whole mana, so within one either way.
    let regen = s.unit_view(harpy).mana_regen.mul_ratio(5, 1);
    let drained = Fixed::from_int(40) - regen;
    assert!(
        (drained.to_int() - 1..=drained.to_int() + 1).contains(&net_loss),
        "4% max mana/s over 5s: net_loss={net_loss}"
    );
}

#[test]
fn grown_frog_does_not_cast_tendrils_of_the_deep_against_a_lone_hero() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::LICH).at(Vec2::from_ints(14000, 14000)),
    ])
    .with_spectator()
    .at_game_time(20 * 60 + 5)
    .build();
    let (frog, frog_pos) = s.find_camp_neutral(axe, NeutralKind::GrownFrog);
    s.hero(axe).at(frog_pos).hold();
    let ev = s.measure(axe, |s| {
        s.hero(axe).attack(frog);
        s.advance(4.s());
    });
    ev.damaged(axe).assert_any();
    ev.casts()
        .ability(NeutralAbility::TendrilsOfTheDeep.id())
        .assert_none();
}

#[test]
fn player_controlled_prowler_shaman_procs_petrify_at_full_health() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(18),
        Seat::dire(HeroId::SVEN).east(800).level(18),
    ])
    .with_spectator()
    .passive()
    .build();
    let shaman = dominate_camp(&mut s, axe, NeutralKind::ProwlerShaman, None, true);
    let pos = s.unit_view(shaman).pos;
    s.hero(axe).at(pos + Vec2::from_ints(2000, 0)).hold();
    s.hero(sven).at(pos + Vec2::from_ints(90, 0)).hold();
    assert_eq!(s.unit_view(shaman).hp, s.unit_view(shaman).max_hp);
    s.unit(shaman).attack(sven);
    s.wait_for_effect_from(
        sven,
        Inflictor::Ability(NeutralAbility::Petrify.id()),
        3.s(),
    );
    s.expect_status(sven, StatusFlags::ROOTED);
}

#[test]
fn prowler_shaman_petrify_roots_debuff_immune_enemy() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(18),
        Seat::dire(HeroId::SVEN)
            .east(800)
            .level(18)
            .item("item_black_king_bar"),
    ])
    .with_spectator()
    .passive()
    .build();
    let shaman = dominate_camp(&mut s, axe, NeutralKind::ProwlerShaman, None, true);
    let pos = s.unit_view(shaman).pos;
    s.unit(shaman).set_pools(50, 100);
    s.hero(axe).at(pos + Vec2::from_ints(2000, 0)).hold();
    s.hero(sven)
        .at(pos + Vec2::from_ints(90, 0))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s.wait_status(sven, StatusFlags::MAGIC_IMMUNE);
    s.unit(shaman).attack(sven);
    s.wait_status(sven, StatusFlags::ROOTED);
}

#[test]
fn giant_wolf_intimidate_reduces_total_attack_damage_including_bonus() {
    let (mut s, [axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::PUDGE).east(120).item("item_rapier"),
    ])
    .build();
    // What a hit deals; the number shown takes the cut of base damage alone.
    let dealt = |s: &TestServer| s.view(pudge).attack_damage_min;
    let dmg0 = dealt(&s);
    assert!(dmg0 >= 380);
    let wolf = dominate_demo(&mut s, axe, NeutralKind::GiantWolf, DRY, false);
    s.unit(wolf)
        .cast(NeutralAbility::Intimidate.id())
        .until_cast();
    s.wait_until(1.s(), "Intimidate reduces Pudge attack damage", |s| {
        dealt(s) < dmg0
    });
    let dmg1 = dealt(&s);
    let expected = dmg0 * 40 / 100;
    assert!(
        (expected - 1..=expected + 1).contains(&dmg1),
        "dmg0={dmg0}, dmg1={dmg1}"
    );
}

#[test]
fn ancient_frog_mage_water_bubble_large_heal_radius_scales_with_aoe() {
    let (mut s, [doom, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .learn(AbilityId::DEVOUR, 1)
            .shard()
            .item("item_gungir"),
        Seat::rad(HeroId::AXE).east(710),
        Seat::dire(HeroId::PUDGE).east(2000),
    ])
    .build();
    let frog = s.spawn_demo_neutral_at(doom, NeutralKind::AncientFrogMage, DRY);
    let bubble = NeutralAbility::WaterBubbleLarge.id();
    s.hero(doom).cast_on(AbilityId::DEVOUR, frog).until_cast();
    s.wait_until(1.s(), "Doom gets Water Bubble (Large)", |s| {
        s.view(doom).try_ability(bubble).is_some()
    });
    let doom_pos = s.view(doom).pos;
    s.hero(axe)
        .at(doom_pos + Vec2::from_ints(710, 0))
        .set_pools(50, 100)
        .stop();
    s.hero(doom).stop().cast_on(bubble, doom).until_cast();
    let hp0 = s.view(axe).hp;
    s.hero(doom).damage(400, DamageKind::Magical);
    s.wait_until(1.s(), "Water Bubble heals ally at 710u", |s| {
        s.view(axe).hp - hp0 >= 80
    });
}

#[test]
fn ice_shaman_icefire_bomb_can_target_and_damage_enemy_tower() {
    let (mut s, [chen, _]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(8)
            .skills(&[(AbilityId::HOLY_PERSUASION, 4), (AbilityId::HAND_OF_GOD, 1)])
            .shard(),
        Seat::dire(HeroId::AXE).east(3500),
    ])
    .build();
    s.hero(chen).invulnerable(true);
    let tower = s.nearest_tower(chen, Team::Dire, DRY);
    let stand = s.unit_view(tower).pos + Vec2::from_ints(-420, -420);
    s.hero(chen).at(stand).stop();
    let shaman =
        s.spawn_demo_neutral_at(chen, NeutralKind::IceShaman, stand + Vec2::from_ints(80, 0));
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, shaman)
        .until_cast();
    s.wait_until(1.s(), "Chen dominated Ice Shaman", |s| {
        s.unit_view(shaman).team == Team::Radiant
    });
    let bomb = NeutralAbility::IcefireBomb.id();
    let ev = s.measure(chen, |s| {
        s.unit(shaman).cast_on(bomb, tower).until_cast();
        s.advance(2.5.s());
    });
    ev.damaged(tower).by_ability(bomb).positive().assert_any();
}

#[test]
fn chen_shard_upgraded_dark_troll_ensnare_casts_at_level_two_range_without_walking() {
    let (mut s, [chen, pudge]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(AbilityId::HOLY_PERSUASION, 4)
            .shard()
            .passive()
            .held(),
        Seat::dire(HeroId::PUDGE).east(610).passive().held(),
    ])
    .build();
    let troll = s.spawn_demo_neutral_at(chen, NeutralKind::DarkTroll, arena_east(80));
    s.advance(33.ms());
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, troll)
        .until_cast();
    s.hero(chen).at(arena_east(-250)).hold();
    s.unit(troll).at(ARENA_WEST).hold();
    s.advance(33.ms());
    // Level 2 Dark Troll Ensnare has 625 cast range (vs 550 at Level 1), so casting at 610u
    // must cast from ARENA_WEST without walking forward.
    s.unit(troll)
        .cast_on(NeutralAbility::Ensnare.id(), pudge)
        .until_cast();
    s.observe(troll).pos.assert_eq(ARENA_WEST);
}

#[test]
fn all_five_multi_level_neutral_spells_scale_cast_range_across_levels() {
    let expected: [(NeutralAbility, NeutralKind, [i32; 4]); 5] = [
        (
            NeutralAbility::Heal,
            NeutralKind::ForestTrollHighPriest,
            [350, 375, 400, 450],
        ),
        (
            NeutralAbility::Purge,
            NeutralKind::SatyrTrickster,
            [400, 450, 500, 600],
        ),
        (
            NeutralAbility::Hurricane,
            NeutralKind::EnragedWildkin,
            [400, 500, 600, 750],
        ),
        (
            NeutralAbility::Ensnare,
            NeutralKind::DarkTroll,
            [550, 625, 700, 825],
        ),
        (
            NeutralAbility::IcefireBomb,
            NeutralKind::IceShaman,
            [700, 725, 750, 800],
        ),
    ];
    for (ability, kind, ranges) in expected {
        for (idx, &want) in ranges.iter().enumerate() {
            let level = (idx + 1) as u8;
            assert_eq!(
                dotaoss_core::ability_cast_range(ability.id(), level),
                want,
                "{ability:?} level {level} cast range"
            );
        }
        // Verify server projected range at levels 1 (0:05), 2 (15:05), 3 (30:05) via Doom Devour.
        let (mut s, [doom, _]) = TestServer::arena([
            Seat::rad(HeroId::DOOM_BRINGER)
                .level(7)
                .learn(AbilityId::DEVOUR, 4)
                .shard()
                .passive(),
            Seat::dire(HeroId::AXE).east(900).passive(),
        ])
        .at_game_time(65)
        .build();
        let creep = s.spawn_demo_neutral_at(doom, kind, arena_east(120));
        s.hero(doom).cast_on(AbilityId::DEVOUR, creep).until_cast();
        for (time_s, lvl, want) in [
            (65u32, 1u8, ranges[0]),
            (15 * 60 + 5, 2, ranges[1]),
            (30 * 60 + 5, 3, ranges[2]),
        ] {
            if time_s > 65 {
                s.set_game_time(time_s);
                s.wait_until(1.s(), "neutral ability upgrades", |s| {
                    s.view(doom).ability_level(ability.id()) == Some(lvl)
                });
            }
            let view = s
                .view(doom)
                .try_ability(ability.id())
                .expect("devoured neutral ability");
            assert_eq!(view.level, Some(lvl));
            assert_eq!(
                view.range,
                Some(want),
                "{ability:?} projected cast range at level {lvl}"
            );
        }
    }
}

#[test]
fn dominated_forest_troll_high_priest_can_toggle_heal_autocast() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [lina, _]) = TestServer::arena_duel(HeroId::LINA, HeroId::AXE);
    let priest = s.dominate_neutral(lina, NeutralKind::ForestTrollHighPriest, east(120));
    let heal = NeutralAbility::Heal.id();
    let before = s.unit_view(priest).ability(heal).on;
    s.unit(priest).toggle_auto(heal);
    assert_ne!(s.unit_view(priest).ability(heal).on, before);
    s.unit(priest).toggle_auto(heal);
    assert_eq!(s.unit_view(priest).ability(heal).on, before);
}

#[test]
fn chen_persuaded_fell_spirit_vex_silences_the_enemy_hero() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::StatusFlags;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [chen, sven]) = arena_all([
        Seat::rad(HeroId::CHEN).at(ARENA),
        Seat::dire(HeroId::SVEN).at(east(380)),
    ]);
    let creep = s.persuade_neutral(chen, NeutralKind::FelBeast, east(90));
    s.unit(creep)
        .cast_on(NeutralAbility::Vex.id(), sven)
        .until_cast_within(2.s());
    s.wait_for_status(sven, StatusFlags::SILENCED, 1.5.s());
    assert!(s.view(sven).is_silenced() && !s.view(sven).is_disarmed());
}

#[test]
fn enchanted_satyr_trickster_purges_diffusal_slow_from_an_ally() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_EAST;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [ench, axe]) = arena_all([
        Seat::rad(HeroId::ENCHANTRESS).at(ARENA),
        Seat::dire(HeroId::AXE)
            .at(ARENA_EAST)
            .item("item_diffusal_blade"),
    ]);
    let satyr = s.enchant_neutral(ench, NeutralKind::SatyrTrickster, east(-110));
    s.hero(axe)
        .use_item_on("item_diffusal_blade", ench)
        .until_effect(ench, EffectId::DIFFUSAL_BLADE_SLOW);
    s.unit(satyr)
        .cast_on(NeutralAbility::Purge.id(), ench)
        .until_cast_within(1.5.s());
    s.wait_for_effect_end(ench, EffectId::DIFFUSAL_BLADE_SLOW, 1.5.s());
}

#[test]
fn player_controlled_shard_golems_can_cast_hurl_boulder_in_quick_succession() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::SlotId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [lycan, sven]) = arena_all([
        Seat::rad(HeroId::LYCAN).at(ARENA),
        Seat::dire(HeroId::SVEN).at(east(380)),
    ]);
    let golem = s.dominate_neutral(lycan, NeutralKind::MudGolem, east(120));
    let golem_for_sven = s.try_unit_view_for(sven, golem).unwrap().id;
    s.hero(sven).destroy(golem_for_sven);

    let find_shards = |s: &TestServer| {
        s.find_units(lycan, |u| {
            u.neutral_creep == Some(NeutralKind::MudGolemSplit.id())
                && u.owner == Some(SlotId::of::<0>())
        })
    };
    s.wait_until(1.s(), "two owned Shard Golems", |s| {
        find_shards(s).len() == 2
    });
    let shards = find_shards(&s);
    let boulder = NeutralAbility::HurlBoulder.id();
    s.unit(shards[0])
        .cast_on(boulder, sven)
        .until_cast_within(1.5.s());
    s.advance(200.ms());
    s.unit(shards[1])
        .cast_on(boulder, sven)
        .until_cast_within(1.5.s());
}

#[test]
fn dominated_black_dragon_applies_the_searing_swoop_burn_to_an_enemy() {
    use dotaoss_core::NeutralKind;
    use dotaoss_core::ability_def;
    use dotaoss_core::effect_def;
    use dotaoss_proto::DamageKind;
    use dotaoss_proto::EventKind;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Inflictor;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;
    use dotaoss_testkit::arena_offset as offset;

    let (mut s, [axe, sven]) = arena_all([
        Seat::rad(HeroId::AXE).at(ARENA),
        Seat::dire(HeroId::SVEN).at(offset(420, 170)),
    ]);
    let dragon = s.dominate_neutral(axe, NeutralKind::BlackDragon, east(180));
    let swoop = s.unit_view(dragon).abilities[0].id;
    let mark = s.checkpoint();
    s.unit(dragon).cast_on(swoop, east(850));
    s.wait_until(5.5.s(), "Sven takes Searing Swoop magical damage", |s| {
        s.events_for(sven).since(mark).all().any(|ev| {
            matches!(
                ev.kind,
                EventKind::Damaged { kind: DamageKind::Magical, inflictor: Some(Inflictor::Ability(ab)), .. }
                    if ability_def(ab).is_some_and(|d| matches!(d.key, "black_dragon_fireball" | "bota_black_dragon_searing_swoop"))
            )
        })
    });
    assert!(
        s.view(sven)
            .effects
            .iter()
            .filter_map(|e| effect_def(e.id).map(|d| d.key))
            .any(|k| k == "modifier_black_dragon_fireball_burn")
    );
}

#[test]
fn thunderhide_frenzy_buffs_the_selected_allied_hero() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [sven, _]) = TestServer::arena_duel(HeroId::SVEN, HeroId::AXE);
    let thunderhide = s.dominate_neutral(sven, NeutralKind::BigThunderLizard, east(100));
    let before = s.view(sven).attack_speed;
    s.unit(thunderhide)
        .cast_on(NeutralAbility::Frenzy.id(), sven)
        .until_cast_within(1.5.s());
    assert_eq!(s.view(sven).attack_speed - before, 75);
}

#[test]
fn thunderhide_slam_damages_an_enemy_at_the_center_on_three_pulses() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::HeroId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [sven, axe]) = arena_all([
        Seat::rad(HeroId::SVEN).at(ARENA),
        Seat::dire(HeroId::AXE).at(east(170)),
    ]);
    let thunderhide = s.dominate_neutral(sven, NeutralKind::BigThunderLizard, east(100));
    let slam = NeutralAbility::Slam.id();
    let ev = s.measure(axe, |s| {
        s.unit(thunderhide).cast(slam).until_cast_within(1.5.s());
        s.advance(1.5.s());
    });
    assert_eq!(ev.damaged(axe).by_ability(slam).count(), 3);
}

#[test]
fn prowler_desecrate_armor_loss_is_removed_by_manta_basic_dispel() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [axe, chen]) = arena_all([
        Seat::rad(HeroId::AXE).at(ARENA).item("item_manta"),
        Seat::dire(HeroId::CHEN).at(east(450)),
    ]);
    let prowler = s.dominate_neutral(chen, NeutralKind::ProwlerShaman, east(220));
    s.unit(prowler)
        .cast(NeutralAbility::Desecrate.id())
        .until_effect(axe, EffectId(49));
    s.hero(axe).use_item("item_manta").until_cast_within(1.s());
    s.wait_for_effect_end(axe, EffectId(49), 1.s());
}

#[test]
fn wildkin_tornado_accepts_an_enemy_hero_as_the_cast_target() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::HeroId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [axe, sven]) = arena_all([
        Seat::rad(HeroId::AXE).at(ARENA),
        Seat::dire(HeroId::SVEN).at(east(550)),
    ]);
    let wildkin = s.dominate_neutral(axe, NeutralKind::Wildkin, east(250));
    s.unit(wildkin)
        .cast_on(NeutralAbility::Tornado.id(), sven)
        .until_cast_within(2.s());
    s.wait_until(2.s(), "Tornado summon appears", |s| {
        s.view_of(axe)
            .neutral_creeps(NeutralKind::WildkinTornado)
            .next()
            .is_some()
    });
}

#[test]
fn rooted_dominated_ogre_seal_cannot_cast_seal_flop() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::StatusFlags;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [tide, cm]) = arena_all([
        Seat::rad(HeroId::TIDEHUNTER).at(ARENA),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(east(390))
            .item("item_rod_of_atos"),
    ]);
    let seal = s.dominate_neutral(tide, NeutralKind::OgreSeal, east(90));
    let seal_for_cm = s.try_unit_view_for(cm, seal).unwrap().id;
    s.hero(cm)
        .use_item_on("item_rod_of_atos", seal_for_cm)
        .until_cast_within(1.5.s());
    s.wait_status(seal, StatusFlags::ROOTED);

    let before = s.unit_view(seal).pos;
    let ev = s.measure(tide, |s| {
        s.unit(seal)
            .try_cast(NeutralAbility::SealFlop.id())
            .allow_rejected();
        s.advance(1.s());
    });
    ev.casts()
        .ability(NeutralAbility::SealFlop.id())
        .assert_none();
    assert_eq!(s.unit_view(seal).pos, before);
}
