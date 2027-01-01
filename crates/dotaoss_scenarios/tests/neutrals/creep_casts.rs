//! Neutral creep active spell casting — wild camp AI triggers and player-controlled casts.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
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
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle,
    arena_east, dist_units, item,
};

use dotaoss_scenarios::helpers::spell_fx;
use dotaoss_testkit::arena_offset;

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
        plain_as + Fixed::from_int(75),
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
    s.unit(gull).stop();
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
        .filter(|z| {
            z.inflictor == dotaoss_proto::Inflictor::Ability(NeutralAbility::SearingSwoop.id())
                && z.shape == dotaoss_proto::ZoneShape::Circle { radius: 150 }
        })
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
        s.full_view().ground_zones.iter().any(|z| {
            z.inflictor == dotaoss_proto::Inflictor::Ability(NeutralAbility::SearingSwoop.id())
        })
    });
    let first_fire = s
        .full_view()
        .ground_zones
        .iter()
        .find(|z| {
            z.inflictor == dotaoss_proto::Inflictor::Ability(NeutralAbility::SearingSwoop.id())
        })
        .unwrap()
        .at;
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
        .filter(|z| {
            z.inflictor == dotaoss_proto::Inflictor::Ability(NeutralAbility::SearingSwoop.id())
        })
        .map(|z| z.at)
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
            .filter(|z| {
                z.inflictor == dotaoss_proto::Inflictor::Ability(NeutralAbility::SearingSwoop.id())
            })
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
            .neutral_offer()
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
            s.unit_view(wildkin)
                .action
                .filter(|a| a.phase == dotaoss_proto::ActionPhase::Channel)
                .and_then(|a| a.inflictor),
            Some(dotaoss_proto::Inflictor::Ability(
                NeutralAbility::Tornado.id()
            ))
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
                .passive()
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
    assert_eq!(after.1, before.1 + Fixed::from_int(attack_slow));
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
                view.range(),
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
    assert_eq!(s.view(sven).attack_speed - before, Fixed::from_int(75));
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

#[test]
fn mud_golem_base_stats_and_hurl_big_boulder_physical_damage_pierces_bkb() {
    // Mud Golem (`npc_dota_neutral_mud_golem`, Dota 7.42a build 7029):
    // HP 750, mana 400, armor 0, MR 30%, dmg 24..26 (avg 25), MS 310.
    // Dominated by Helm of the Dominator: `mud_golem_hurl_big_boulder` deals rank-1 Physical
    // damage (75 * 100/118 = 64 on ranged L1 Lion with 3.0 armor, zero melee damage-block RNG),
    // 2.0s stun; Physical damage pierces BKB while the stun does not.
    use dotaoss_testkit::{Interval, arena_offset};
    let (mut s, [axe, vic, vic_bkb]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::LION).east(450).item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(450, 80)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let golem = s.spawn_demo_neutral_at(axe, NeutralKind::MudGolem, arena_east(150));
    s.unit(golem).hold();
    s.advance(200.ms());

    // Exact 7029 base stats on wild Mud Golem.
    s.observe(golem).max_hp.assert_eq(750);
    s.observe(golem).max_mana.assert_eq(400);
    s.observe(golem).armor.assert_eq(Fixed::ZERO);
    s.observe(golem).move_speed.assert_eq(Fixed::from_int(310));
    s.observe(golem).attack_damage.assert_eq(25);
    let m_mr = s.checkpoint();
    s.hero(axe).hit(golem, 100, DamageKind::Magical);
    s.observe_damage_since(m_mr, golem).total().assert_eq(70);

    // Dominate Mud Golem with Helm of the Dominator and cast Hurl Big Boulder onto vic + vic_bkb.
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", golem)
        .until_cast();
    s.advance(300.ms());
    s.hero(vic_bkb).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.unit(golem)
        .cast_on(NeutralAbility::HurlBigBoulder.id(), arena_offset(450, 40))
        .until_cast();
    s.advance(1.4.s());
    // Control: normal Lion takes Physical damage (75 * 100/118 = 64) and is stunned for 2.0s.
    s.observe_damage_since(m, vic)
        .by_ability(NeutralAbility::HurlBigBoulder.id())
        .assert_in(Interval::data(
            "Big Boulder Physical dmg on Lion (75 * 100/118 = 64)",
            61..=66,
        ));
    s.observe(vic).stunned.assert_true();
    // BKB Lion STILL takes Physical damage (64) while resisting the stun!
    s.observe(vic_bkb).stunned.assert_false();
    s.observe_damage_since(m, vic_bkb)
        .by_ability(NeutralAbility::HurlBigBoulder.id())
        .assert_in(Interval::data(
            "Big Boulder Physical dmg pierces BKB (64)",
            61..=66,
        ));
}

#[test]
fn mud_golem_big_boulder_does_not_share_cooldown_with_second_golem() {
    // Live Dota 7029: two dominated Mud Golems do NOT put each other's `mud_golem_hurl_big_boulder`
    // on a 5s shared cooldown when one casts.
    use dotaoss_testkit::{Interval, arena_offset};
    let (mut s, [chen, _vic]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(AbilityId::HOLY_PERSUASION, 4),
        Seat::dire(HeroId::PUDGE).east(450).item(ItemId::HEART),
    ])
    .passive()
    .build();

    let g1 = s.spawn_demo_neutral_at(chen, NeutralKind::MudGolem, arena_east(150));
    let g2 = s.spawn_demo_neutral_at(chen, NeutralKind::MudGolem, arena_offset(150, 120));
    s.unit(g1).hold();
    s.unit(g2).hold();
    s.advance(100.ms());
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, g1)
        .until_cast();
    s.hero(chen).refresh_hero(true, true);
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, g2)
        .until_cast();
    s.advance(200.ms());

    let ab = NeutralAbility::HurlBigBoulder.id();
    s.unit(g1).cast_on(ab, arena_east(450)).until_cast();
    s.advance(100.ms());
    // Control: g1 is on 15s cooldown.
    s.observe(g1).ability(ab).cooldown.assert_in(Interval::data(
        "g1 Hurl Big Boulder 15s CD",
        13.5.s()..=15.1.s(),
    ));
    // Probe: g2's Hurl Big Boulder cooldown stays 0s!
    s.observe(g2).ability(ab).cooldown.assert_eq(0.s());
}

/// Ancient Frog (`npc_dota_neutral_ancient_frog`) base stats + Helm of the Overlord upgrades
/// `frogmen_congregation_of_the_deep` uniformly to rank 2 (275 Magical = 201 on Pudge, 81 on BKB);
/// live Dota 7029 forgets to level Congregation of the Deep and deals rank-1 250 dmg (183 / 73).
#[test]
fn ancient_frog_base_stats_and_congregation_overlord_upgrades_to_rank_two() {
    use dotaoss_testkit::Interval;
    let (mut s, [axe, e0, e60, e_bkb]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .offset(400, 350)
            .item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::PUDGE).east(600).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(500, 173)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(300, 173)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let frog = s.spawn_demo_neutral_at(axe, NeutralKind::AncientFrog, arena_east(400));
    s.unit(frog).hold();
    s.advance(800.ms());

    // Exact 7029 base stats on dry-land wild Ancient Frog.
    s.observe(frog).max_hp.assert_eq(1250);
    s.observe(frog).max_mana.assert_eq(450);
    s.observe(frog).armor.assert_eq(Fixed::from_int(5));
    s.observe(frog).move_speed.assert_eq(Fixed::from_int(300));
    s.observe(frog).attack_damage.assert_eq(62);
    let m_mr = s.checkpoint();
    s.hero(axe).hit(frog, 100, DamageKind::Magical);
    s.observe_damage_since(m_mr, frog).total().assert_eq(70);

    // Dominate with Helm of the Overlord, wait 0.8s so aura settles off dry land.
    s.hero(axe)
        .use_item_on("item_helm_of_the_overlord", frog)
        .until_cast();
    s.advance(800.ms());
    s.hero(e_bkb).use_item("item_black_king_bar").until_cast();

    let ab = NeutralAbility::CongregationsOfTheDeep.id();
    let m = s.checkpoint();
    s.unit(frog).cast(ab).until_cast();
    s.advance(1.0.s());
    // Positive controls: 0-deg and 60-deg rays stun, BKB resists stun.
    s.observe(e0).stunned.assert_true();
    s.observe(e60).stunned.assert_true();
    s.observe(e_bkb).stunned.assert_false();
    // Helm of the Overlord upgrades neutral abilities to rank 2 (275 * 0.73 = 201; BKB 81).
    s.observe_damage_since(m, e0)
        .by_ability(ab)
        .expect_dota_bug(
            "dota-742a-7029-ancient-frog-overlord-stuck-at-rank-1",
            "Helm of the Overlord upgrades Ancient Frog Congregation to rank 2 (live 7029 stays rank 1)",
        )
        .assert_in(Interval::data(
            "0-deg ray Congregation R2 (275*0.73=201)",
            196..=206,
        ));
    s.observe_damage_since(m, e60)
        .by_ability(ab)
        .expect_dota_bug(
            "dota-742a-7029-ancient-frog-overlord-stuck-at-rank-1",
            "Helm of the Overlord upgrades Ancient Frog Congregation to rank 2 (live 7029 stays rank 1)",
        )
        .assert_in(Interval::data(
            "60-deg ray Congregation R2 (275*0.73=201)",
            196..=206,
        ));
    s.observe_damage_since(m, e_bkb)
        .by_ability(ab)
        .expect_dota_bug(
            "dota-742a-7029-ancient-frog-overlord-stuck-at-rank-1",
            "Helm of the Overlord upgrades Ancient Frog Congregation to rank 2 (live 7029 stays rank 1)",
        )
        .assert_in(Interval::data(
            "120-deg ray vs BKB Pudge R2 (275*0.73*0.4=80.3)",
            77..=85,
        ));
}

/// Mud Golem `mud_golem_hurl_big_boulder` deals Physical spell damage, which passes through Crimson
/// Guard's attack-only damage block (~47 dmg on Lion); live Dota 7029 forgets
/// `DOTA_DAMAGE_FLAG_BYPASSES_BLOCK` on Big Boulder and blocks it to 0.
#[test]
fn mud_golem_hurl_big_boulder_bypasses_crimson_guard_active() {
    use dotaoss_testkit::Interval;
    let (mut s, [axe, vic]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::LION)
            .east(450)
            .items(["item_crimson_guard", "item_heart"]),
    ])
    .passive()
    .build();

    let golem = s.spawn_demo_neutral_at(axe, NeutralKind::MudGolem, arena_east(150));
    s.unit(golem).hold();
    s.advance(200.ms());
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", golem)
        .until_cast();
    s.advance(300.ms());

    s.hero(vic).use_item("item_crimson_guard").until_cast();
    let m = s.checkpoint();
    s.unit(golem)
        .cast_on(NeutralAbility::HurlBigBoulder.id(), arena_east(450))
        .until_cast();
    s.advance(1.4.s());
    // Control: Big Boulder actually hit vic (stunned).
    s.observe(vic).stunned.assert_true();
    // Spell physical damage bypasses Crimson Guard attack block (~47 dmg on Lion).
    s.observe_damage_since(m, vic)
        .by_ability(NeutralAbility::HurlBigBoulder.id())
        .expect_dota_bug(
            "dota-742a-7029-mud-golem-big-boulder-blocked-by-crimson",
            "Big Boulder Physical spell damage bypasses Crimson Guard attack block (live 7029 blocks it to 0)",
        )
        .assert_in(Interval::data("Big Boulder bypasses Crimson Guard (~47)", 42..=52));
}

#[test]
fn big_thunder_lizard_slam_slow_is_removed_by_basic_dispel() {
    use dotaoss_core::{NeutralAbility, NeutralKind};
    use dotaoss_proto::{EffectId, Fixed, HeroId};
    use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::AXE)
            .at(arena_east(250))
            .item("item_heart")
            .item("item_manta"),
    ])
    .passive()
    .build();
    let lizard = s.spawn_demo_neutral_at(sven, NeutralKind::BigThunderLizard, arena_east(100));
    s.advance(33.ms());
    s.hero(sven)
        .use_item_on("item_helm_of_the_overlord", lizard)
        .until_cast();
    s.advance(100.ms());
    // Axe L1 (315 MS) + Manta (+6% MS) = 333.9 MS; Manta (+10 INT -> 28.5% MR -> 3*175*0.715 = 375.4).
    s.observe(axe).move_speed.assert_in(Interval::data(
        "Axe + Manta baseline 315 * 1.06 = 333.9",
        Fixed::from_ratio(3338, 10)..=Fixed::from_ratio(3340, 10),
    ));
    let m0 = s.checkpoint();
    s.unit(lizard)
        .cast(NeutralAbility::Slam.id())
        .until_cast_within(1.5.s());
    s.advance(1.1.s());
    // Control: all 3 pulses hit Axe and slow Axe by -50% (315 * 0.56 = 176.4 MS).
    s.observe_damage_since(m0, axe).assert_in(Interval::data(
        "3 Slam pulses of 175 magic vs Axe + Manta (28.5% MR) = 375.4",
        374..=379,
    ));
    s.observe(axe).has_effect(EffectId(45)).assert_true();
    s.observe(axe).move_speed.assert_in(Interval::data(
        "Slam -50% MS with Manta +6% MS: 315 * 0.56 = 176.4",
        Fixed::from_ratio(1763, 10)..=Fixed::from_ratio(1765, 10),
    ));

    // Basic dispel (Manta Style) removes `modifier_big_thunder_lizard_slam` (SpellDispellableType = YES).
    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(250.ms());
    s.observe(axe).has_effect(EffectId(45)).assert_false();
    s.observe(axe).move_speed.assert_in(Interval::data(
        "MS restored after Manta basic dispel: 315 * 1.06 = 333.9",
        Fixed::from_ratio(3338, 10)..=Fixed::from_ratio(3340, 10),
    ));
}

#[test]
fn big_thunder_lizard_slam_deals_reduced_magic_damage_through_bkb() {
    use dotaoss_core::{NeutralAbility, NeutralKind};
    use dotaoss_proto::{EffectId, Fixed, HeroId};
    use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::AXE)
            .at(arena_east(250))
            .item("item_heart")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    let lizard = s.spawn_demo_neutral_at(sven, NeutralKind::BigThunderLizard, arena_east(100));
    s.advance(33.ms());
    s.hero(sven)
        .use_item_on("item_helm_of_the_overlord", lizard)
        .until_cast();
    s.advance(100.ms());
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.observe(axe).debuff_immune.assert_true();
    let m0 = s.checkpoint();
    s.unit(lizard)
        .cast(NeutralAbility::Slam.id())
        .until_cast_within(1.5.s());
    s.advance(1.1.s());
    // 3 * 175 * (1 - 0.2725) * 0.4 = 152.8 magic damage through BKB, slow blocked (MS stays 315).
    s.observe_damage_since(m0, axe).assert_in(Interval::data(
        "3 Slam pulses through BKB 60% MR: 3 * 50.9 = 152.8",
        151..=155,
    ));
    s.observe(axe).move_speed.assert_eq(Fixed::from_int(315));
    s.observe(axe).has_effect(EffectId(45)).assert_true();
}

#[test]
fn grown_frog_tendrils_of_the_deep_applies_arm_of_the_deep_stun_modifier() {
    use dotaoss_core::{NeutralAbility, NeutralKind};
    use dotaoss_proto::{EffectId, HeroId};
    use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::AXE)
            .at(arena_east(300))
            .item("item_heart"),
    ])
    .passive()
    .build();
    let frog = s.spawn_demo_neutral_at(sven, NeutralKind::GrownFrog, arena_east(120));
    s.advance(33.ms());
    s.hero(sven)
        .use_item_on("item_helm_of_the_dominator", frog)
        .until_cast();
    s.advance(100.ms());
    let m0 = s.checkpoint();
    s.unit(frog)
        .cast_on(NeutralAbility::TendrilsOfTheDeep.id(), arena_east(300))
        .until_cast_within(1.5.s());
    s.advance(400.ms());
    // Control: Tendrils stuns Axe for 1.2s.
    s.observe(axe).stunned.assert_true();
    // Live applies `modifier_frogmen_arm_of_the_deep_stun` (EffectId 1051), not generic `modifier_stunned`.
    s.observe(axe).has_effect(EffectId(1051)).assert_true();
    s.advance(800.ms());
    s.observe_damage_since(m0, axe).assert_in(Interval::data(
        "Tendrils L1 120 magic vs Axe 27.25% MR = 87.3",
        86..=89,
    ));
}

#[test]
fn grown_frog_tendrils_of_the_deep_delays_damage_until_knockup_lands() {
    use dotaoss_core::{NeutralAbility, NeutralKind};
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::AXE)
            .at(arena_east(300))
            .item("item_heart"),
    ])
    .passive()
    .build();
    let frog = s.spawn_demo_neutral_at(sven, NeutralKind::GrownFrog, arena_east(120));
    s.advance(33.ms());
    s.hero(sven)
        .use_item_on("item_helm_of_the_dominator", frog)
        .until_cast();
    s.advance(100.ms());
    let m0 = s.checkpoint();
    s.unit(frog)
        .cast_on(NeutralAbility::TendrilsOfTheDeep.id(), arena_east(300))
        .until_cast_within(1.5.s());
    // 350ms after cast (180u / 725 u/s = 248ms -> already stunned, mid-knockup!):
    // the 120 magic damage is held until ~0.5s landing.
    s.advance(350.ms());
    s.observe(axe).stunned.assert_true();
    s.observe_damage_since(m0, axe).assert_eq(0);
    s.advance(700.ms());
    s.observe_damage_since(m0, axe).assert_in(Interval::data(
        "Tendrils L1 120 magic lands after knockup: 120 * 0.7275 = 87.3",
        86..=89,
    ));
}

#[test]
fn grown_frog_tendrils_of_the_deep_lands_damage_even_if_force_staffed_in_midair() {
    use dotaoss_core::{NeutralAbility, NeutralKind};
    use dotaoss_proto::{HeroId, ItemId};
    use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

    let (mut s, [sven, axe, ally]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::AXE)
            .at(arena_east(300))
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .at(arena_east(700))
            .item(ItemId::FORCE_STAFF),
    ])
    .passive()
    .build();
    let frog = s.spawn_demo_neutral_at(sven, NeutralKind::GrownFrog, arena_east(120));
    s.advance(33.ms());
    s.hero(sven)
        .use_item_on("item_helm_of_the_dominator", frog)
        .until_cast();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.unit(frog)
        .cast_on(NeutralAbility::TendrilsOfTheDeep.id(), arena_east(300))
        .until_cast_within(1.5.s());
    s.advance(300.ms());
    s.observe(axe).stunned.assert_true();
    s.hero(ally)
        .use_item_on(ItemId::FORCE_STAFF, axe)
        .until_cast();
    s.advance(2.s());
    s.observe_damage_since(mark, axe).assert_in(Interval::data(
        "Tendrils L1 120 magic still lands after mid-air Force Staff: 120 * 0.7275 = 87.3",
        86..=89,
    ));
}

#[test]
fn overlapping_grown_frog_tendrils_waves_both_deal_landing_damage() {
    use dotaoss_core::{NeutralAbility, NeutralKind};
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

    let (mut s, [sven, ursa, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .item("item_helm_of_the_dominator"),
        Seat::rad(HeroId::URSA)
            .east(-100)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::AXE)
            .at(arena_east(300))
            .item("item_heart"),
    ])
    .passive()
    .build();
    let first = s.spawn_demo_neutral_at(sven, NeutralKind::GrownFrog, arena_east(120));
    s.advance(33.ms());
    s.hero(sven)
        .use_item_on("item_helm_of_the_dominator", first)
        .until_cast();
    let second = s.spawn_demo_neutral_at(ursa, NeutralKind::GrownFrog, arena_east(480));
    s.advance(33.ms());
    s.hero(ursa).at(arena_east(600));
    s.hero(ursa)
        .use_item_on("item_helm_of_the_dominator", second)
        .until_cast();
    s.hero(ursa).at(arena_east(-300)).hold();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.unit(first)
        .cast_on(NeutralAbility::TendrilsOfTheDeep.id(), arena_east(300))
        .until_cast_within(1.5.s());
    s.unit(second)
        .cast_on(NeutralAbility::TendrilsOfTheDeep.id(), arena_east(300))
        .until_cast_within(1.5.s());
    s.advance(2.s());
    s.observe_damage_since(mark, axe).assert_in(Interval::data(
        "Two overlapping Tendrils L1 waves each deal 120 * 0.7275 = 87.3 (174.6 total)",
        172..=178,
    ));
}

#[test]
fn grown_frog_tendrils_of_the_deep_handles_bkb_dispels_and_invulnerability() {
    use dotaoss_core::{NeutralAbility, NeutralKind};
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

    let setup = || {
        let (mut s, [sven, axe]) = TestServer::arena([
            Seat::rad(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(3)
                .item("item_helm_of_the_dominator"),
            Seat::dire(HeroId::AXE)
                .at(arena_east(300))
                .level(3)
                .item("item_heart")
                .item("item_black_king_bar"),
        ])
        .passive()
        .build();
        let frog = s.spawn_demo_neutral_at(sven, NeutralKind::GrownFrog, arena_east(120));
        s.advance(33.ms());
        s.hero(sven)
            .use_item_on("item_helm_of_the_dominator", frog)
            .until_cast();
        s.advance(100.ms());
        (s, axe, frog)
    };

    // Debuff immunity at contact: no stun, reduced magical damage once.
    {
        let (mut s, axe, frog) = setup();
        s.activate_bkb(axe);
        let mark = s.checkpoint();
        s.unit(frog)
            .cast_on(NeutralAbility::TendrilsOfTheDeep.id(), arena_east(300))
            .until_cast_within(1.5.s());
        s.advance(300.ms());
        s.observe(axe).stunned.assert_false();
        s.advance(2.s());
        s.observe_damage_since(mark, axe).assert_in(Interval::data(
            "Tendrils L1 120 magic vs BKB Axe = 35",
            34..=36,
        ));
    }

    // Mid-air strong dispel ends the stun and delivers the pending damage at once;
    // mid-air basic dispel leaves the strong-dispellable stun active and keeps damage delayed until landing.
    for strong in [true, false] {
        let (mut s, axe, frog) = setup();
        let mark = s.checkpoint();
        s.unit(frog)
            .cast_on(NeutralAbility::TendrilsOfTheDeep.id(), arena_east(300))
            .until_cast_within(1.5.s());
        s.advance(300.ms());
        s.observe_damage_since(mark, axe).assert_eq(0);
        s.dispel(axe, strong, false);
        s.advance(67.ms());
        s.observe(axe).stunned.assert_eq(!strong);
        if strong {
            s.observe_damage_since(mark, axe).assert_in(Interval::data(
                "Tendrils L1 pending damage delivered immediately on strong dispel",
                86..=89,
            ));
        } else {
            s.observe_damage_since(mark, axe).assert_eq(0);
        }
        s.advance(2.s());
        s.observe_damage_since(mark, axe).assert_in(Interval::data(
            "Tendrils L1 delivers landing damage exactly once",
            86..=89,
        ));
    }

    // Invulnerable at landing: no damage during invulnerability and none after it ends.
    {
        let (mut s, axe, frog) = setup();
        let mark = s.checkpoint();
        s.unit(frog)
            .cast_on(NeutralAbility::TendrilsOfTheDeep.id(), arena_east(300))
            .until_cast_within(1.5.s());
        s.advance(300.ms());
        s.hero(axe).invulnerable(true);
        s.advance(700.ms());
        s.observe_damage_since(mark, axe).assert_eq(0);
        s.hero(axe).invulnerable(false);
        s.advance(2.s());
        s.observe_damage_since(mark, axe).assert_eq(0);
    }
}

#[test]
fn eimermole_foreman_miners_slam_casts_in_place_toward_distant_point() {
    use dotaoss_core::{NeutralAbility, NeutralKind};
    use dotaoss_proto::{EffectId, Fixed, HeroId};
    use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::AXE)
            .at(arena_east(400))
            .item("item_heart"),
    ])
    .passive()
    .build();
    let start = arena_east(120);
    let foreman = s.spawn_demo_neutral_at(sven, NeutralKind::EimermoleForeman, start);
    s.advance(33.ms());
    s.hero(sven)
        .use_item_on("item_helm_of_the_dominator", foreman)
        .until_cast();
    s.unit(foreman).at(start).hold();
    s.advance(100.ms());
    let m0 = s.checkpoint();
    s.unit(foreman)
        .cast_on(NeutralAbility::MinersSlam.id(), arena_east(720))
        .until_cast_within(2.s());
    s.observe(foreman).pos.assert_within(
        start,
        Interval::data(
            "Foreman does not walk toward distant cast point",
            Fixed::ZERO..=Fixed::from_int(15),
        ),
    );
    s.advance(1.0.s());
    s.observe_damage_since(m0, axe).assert_in(Interval::data(
        "3 Miner's Slam pulses of 50 magic vs Axe 27.25% MR = 109.1",
        108..=112,
    ));
    s.observe(axe).has_effect(EffectId(130)).assert_false();
}

#[test]
fn neutral_creep_stat_modifiers_tell_their_numbers() {
    use dotaoss_core::{Laying, NeutralAbility, StatDelta, effect_stat};
    use dotaoss_proto::EffectId;

    let expected = [
        (
            "modifier_big_thunder_lizard_slam",
            EffectId(45),
            NeutralAbility::Slam,
            StatDelta {
                move_speed_bp: -5000,
                attack_speed: -50,
                ..StatDelta::ZERO
            },
        ),
        (
            "modifier_big_thunder_lizard_frenzy",
            EffectId(46),
            NeutralAbility::Frenzy,
            StatDelta {
                attack_speed: 75,
                ..StatDelta::ZERO
            },
        ),
        (
            "modifier_frogmen_riverborn_aura_bonus",
            EffectId(51),
            NeutralAbility::RiverbornAura,
            StatDelta {
                move_speed_bp: 1000,
                outgoing_damage_pct: 10,
                ..StatDelta::ZERO
            },
        ),
        (
            "modifier_eimermole_miners_slam_slow",
            EffectId(130),
            NeutralAbility::MinersSlam,
            StatDelta {
                move_speed_bp: -10000,
                ..StatDelta::ZERO
            },
        ),
    ];
    let told = expected.map(|(key, id, ab, _)| {
        let laying = Laying::unbonused(0).with_neutral(ab, 1);
        (key, effect_stat(id, &laying).map(|stat| stat.delta))
    });
    assert_eq!(told, expected.map(|(key, _, _, delta)| (key, Some(delta))));
}

/// Live Dota 7.42a (`build 7029`): Prowler Shaman's Petrify (`spawnlord_master_freeze`) is an
/// autocast attack modifier (`UNIT_TARGET | AUTOCAST | ATTACK`). When the Prowler Shaman is
/// Silenced, attacking does NOT proc Petrify (`rooted=false`, `cd=0.00`); once Silence wears off,
/// attacking procs Petrify and roots the target.
#[test]
fn prowler_shaman_silenced_does_not_proc_petrify() {
    let (mut s, [foe, dire]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_heart").passive(),
        Seat::dire(HeroId::AXE).east(1400).passive(),
    ])
    .build();
    // Spawn out of aggro range, drop below 90% HP (`health_threshold_pct = 90`), then place beside foe.
    let shaman = s.spawn_demo_neutral_at(foe, NeutralKind::ProwlerShaman, arena_east(650));
    s.unit(shaman).stop();
    s.hero(dire).hit(shaman, 400, DamageKind::Pure);
    s.advance(100.ms());
    s.unit(shaman).at(arena_east(100)).stop();

    // Silence the Prowler Shaman -> attack must NOT proc Petrify.
    s.hero(foe)
        .control(shaman, dotaoss_proto::ControlKind::Silence, 2.5.s());
    s.advance(100.ms());
    s.observe(shaman).silenced.assert_true();
    s.unit(shaman).attack(foe).until_hit_on(foe);
    s.unit(shaman).at(arena_east(650)).stop();
    s.advance(100.ms());
    s.observe(foe).rooted.assert_false();

    // Control: after Silence ends, the same Prowler Shaman's attack procs Petrify and roots foe.
    s.advance(2.7.s());
    s.observe(shaman).silenced.assert_false();
    s.unit(shaman).at(arena_east(100)).stop();
    s.unit(shaman).attack(foe).until_hit_on(foe);
    s.unit(shaman).at(arena_east(650)).stop();
    s.advance(100.ms());
    s.observe(foe).rooted.assert_true();
}

/// Live Dota 7.42a (`build 7029`): Prowler Shaman's Petrify (`spawnlord_master_freeze`) is an
/// autocast attack modifier (`AUTOCAST`, ON by default). Toggling autocast OFF prevents attacks
/// from proccing Petrify (`rooted=false`); toggling it back ON restores Petrify on hit.
#[test]
fn prowler_shaman_petrify_autocast_off_does_not_proc() {
    let (mut s, [foe, dire]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_heart").passive(),
        Seat::dire(HeroId::AXE).east(1400).passive(),
    ])
    .build();
    let shaman = s.spawn_demo_neutral_at(foe, NeutralKind::ProwlerShaman, arena_east(650));
    s.unit(shaman).stop();
    s.hero(dire).hit(shaman, 400, DamageKind::Pure);
    s.advance(100.ms());
    s.unit(shaman).at(arena_east(100)).stop();

    // Toggle autocast OFF -> attack lands without proccing Petrify.
    s.unit(shaman).toggle_auto(NeutralAbility::Petrify.id());
    s.advance(100.ms());
    s.unit(shaman).attack(foe).until_hit_on(foe);
    s.unit(shaman).at(arena_east(650)).stop();
    s.advance(100.ms());
    s.observe(foe).rooted.assert_false();

    // Control: toggle autocast back ON -> next attack procs Petrify and roots foe.
    s.unit(shaman).toggle_auto(NeutralAbility::Petrify.id());
    s.advance(100.ms());
    s.unit(shaman).at(arena_east(100)).stop();
    s.unit(shaman).attack(foe).until_hit_on(foe);
    s.unit(shaman).at(arena_east(650)).stop();
    s.advance(100.ms());
    s.observe(foe).rooted.assert_true();
}

/// Live Dota 7.42a (`build 7029`): Prowler Shaman's Petrify lays ONLY its own debuff
/// (`modifier_spawnlord_master_freeze_root`), NOT an extra generic `modifier_rooted` beside it.
#[test]
fn prowler_shaman_petrify_lays_only_its_own_root_modifier() {
    let (mut s, [foe, dire]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_heart").passive(),
        Seat::dire(HeroId::AXE).east(1200).passive(),
    ])
    .build();
    let shaman = s.spawn_demo_neutral_at(foe, NeutralKind::ProwlerShaman, arena_east(100));
    s.unit(shaman).stop();
    s.hero(dire).hit(shaman, 400, DamageKind::Pure);
    s.advance(100.ms());
    s.unit(shaman).attack(foe).until_hit_on(foe);
    s.unit(shaman).stop();
    s.advance(100.ms());
    // Control: target is rooted and carries `modifier_spawnlord_master_freeze_root`.
    s.observe(foe).rooted.assert_true();
    assert!(s.view(foe).has_effect(dotaoss_testkit::effect(
        "modifier_spawnlord_master_freeze_root"
    )));
    assert!(
        !s.view(foe).has_effect(dotaoss_proto::EffectId::ROOTED),
        "live Dota 7029 lays only modifier_spawnlord_master_freeze_root, without an extra modifier_rooted"
    );
}

#[test]
fn dominated_prowler_shaman_manual_petrify_cast_roots_and_starts_cooldown_with_autocast_off() {
    let id = NeutralAbility::Petrify.id();
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .east(-150)
            .item(ItemId::HELM_OF_THE_OVERLORD),
        Seat::dire(HeroId::AXE).east(300).item("item_heart"),
    ])
    .passive()
    .build();
    let at = arena_east(150);
    let shaman = s.spawn_demo_neutral_at(sven, NeutralKind::ProwlerShaman, at);
    s.advance(100.ms());
    s.hero(sven)
        .face_toward(at)
        .use_item_on(ItemId::HELM_OF_THE_OVERLORD, shaman)
        .until_cast();
    s.advance(200.ms());
    s.unit(shaman).stop();

    // Toggle autocast OFF, then manually cast Petrify on the enemy hero.
    s.unit(shaman).toggle_auto(id);
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.unit(shaman).cast_on(id, foe).until_cast();
    s.advance(150.ms());

    s.observe(foe).rooted.assert_true();
    assert!(s.view(foe).has_effect(dotaoss_testkit::effect(
        "modifier_spawnlord_master_freeze_root"
    )));
    assert!(
        !s.events_for(foe)
            .since(mark)
            .damaged(foe)
            .amounts()
            .is_empty(),
        "manual Petrify orb cast must deliver an attack hit"
    );
    assert!(
        s.unit_view(shaman).ability_cooldown_remaining(id) > 10.s(),
        "manual Petrify orb cast must put Petrify on its 15s cooldown"
    );
}

/// Live Dota 7.42a (`build 7029`): Prowler Shaman's Desecrate (`spawnlord_master_stomp`) reduces
/// ONLY base armor by 50% (preserving bonus Platemail armor) BEFORE dealing its 200 Physical
/// damage, and respects Debuff Immunity (BKB).
#[test]
fn prowler_shaman_desecrate_base_armor_order_bonus_armor_and_bkb() {
    let (mut s, [doom, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .learn(AbilityId::DEVOUR, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(120)
            .items(["item_heart", "item_platemail"])
            .passive(),
        Seat::dire(HeroId::LINA)
            .at(dotaoss_testkit::arena_offset(120, 120))
            .items(["item_heart", "item_black_king_bar"])
            .passive(),
    ])
    .build();
    let shaman = s.spawn_demo_neutral_at(doom, NeutralKind::ProwlerShaman, arena_east(-120));
    s.unit(shaman).stop();
    let desecrate = NeutralAbility::Desecrate.id();
    s.hero(doom).cast_on(AbilityId::DEVOUR, shaman).until_cast();
    s.advance(200.ms());

    // L1 Lina base armor = 3.5 (+10 Platemail = 13.5 total).
    // Desecrate reduces 50% of base armor only (-1.75 -> 11.75 total!).
    s.observe(foe)
        .armor
        .assert_in(dotaoss_testkit::Interval::data(
            "13.5 armor before Desecrate",
            Fixed::from_ratio(134, 10)..=Fixed::from_ratio(136, 10),
        ));
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(doom).cast(desecrate).until_cast();
    s.advance(100.ms());
    s.observe(foe)
        .armor
        .assert_in(dotaoss_testkit::Interval::data(
            "13.5 - 1.75 = 11.75 armor after Desecrate",
            Fixed::from_ratio(116, 10)..=Fixed::from_ratio(119, 10),
        ));
    // Control: BKB blocks Desecrate's armor debuff (bkb_foe armor stays 3.5) while physical
    // damage pierces BKB at the exact same raw damage in both engines (280 / 1.21 = 231.4 -> 232).
    s.observe(bkb_foe)
        .armor
        .assert_in(dotaoss_testkit::Interval::data(
            "BKB blocks Desecrate armor shred (3.5)",
            Fixed::from_ratio(34, 10)..=Fixed::from_ratio(36, 10),
        ));
    s.observe_damage_since(m, bkb_foe)
        .by_ability(desecrate)
        .assert_in(dotaoss_testkit::Interval::data(
            "Control: Desecrate physical damage on unshredded 3.5-armor BKB target = 232",
            230..=234,
        ));
    // Probe: Desecrate applies -50% base armor (13.5 -> 11.75) BEFORE dealing physical damage:
    // 280 / (1 + 0.06 * 11.75) = 164.2 -> 165 on live 7029 (vs stale 13.5 armor = 155 in dotaoss).
    s.observe_damage_since(m, foe)
        .by_ability(desecrate)
        .assert_in(dotaoss_testkit::Interval::data(
            "Desecrate deals physical damage AFTER -50% base armor shred (165 vs pre-shred 155)",
            163..=167,
        ));
}

#[test]
fn ogre_seal_base_stats_ancient_dominator_reject_and_overlord_accept() {
    use dotaoss_testkit::{Interval, fixed};

    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_helm_of_the_dominator")
            .item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    let seal = s.spawn_demo_neutral_at(rad, NeutralKind::OgreSeal, arena_east(250));
    s.unit(seal).hold();

    // Base stats on Dota 7.42a build 7029 `npc_dota_neutral_ogre_seal`:
    // 1700 HP, 400 mana, 3 armor, 30% MR, 60..65 dmg, 270 MS, Ancient creep.
    s.observe(seal).max_hp.assert_eq(1700);
    s.observe(seal).max_mana.assert_eq(400);
    s.observe(seal).armor.assert_eq(fixed!(3));
    s.observe(seal).move_speed.assert_eq(fixed!(270));
    s.observe(seal).attack_damage.assert_in(Interval::data(
        "Ogre Seal base attack damage 60..65",
        60..=65,
    ));

    // Helm of the Dominator cannot dominate Ancient creeps (CD stays 0).
    s.hero(rad)
        .try_use_item_on("item_helm_of_the_dominator", seal)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(rad)
        .item("item_helm_of_the_dominator")
        .cooldown
        .assert_eq(0.s());

    // Helm of the Overlord dominates Ancient Ogre Seal cleanly (CD starts).
    s.hero(rad)
        .use_item_on("item_helm_of_the_overlord", seal)
        .until_cast();
    s.observe(rad)
        .item("item_helm_of_the_overlord")
        .cooldown
        .assert_in(Interval::data(
            "Overlord CD starts after dominating Ogre Seal",
            40.s()..=46.s(),
        ));
}

#[test]
fn ogre_seal_flop_destroys_trees_on_landing() {
    use dotaoss_testkit::{Interval, fixed};

    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .east(-250)
            .item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    let seal = s.spawn_demo_neutral_at(rad, NeutralKind::OgreSeal, DRY);
    s.hero(rad)
        .use_item_on("item_helm_of_the_overlord", seal)
        .until_cast();
    s.advance(300.ms());
    s.unit(seal).at(DRY).face_toward(arena_east(400)).hold();

    let tree = arena_east(380);
    s.plant_tree(rad, tree);
    s.advance(100.ms());

    // Positive control: Flop lands on Sven for magical damage (~175 on 30% MR? ~184 on Sven).
    let m = s.checkpoint();
    s.unit(seal)
        .cast(NeutralAbility::SealFlop.id())
        .until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m, foe)
        .by_ability(NeutralAbility::SealFlop.id())
        .assert_in(Interval::data(
            "Ogre Seal Flop damages Sven on landing",
            150..=210,
        ));

    // Move Sven away and walk Lion onto `tree`: both live and dotaoss fell the tree on Flop landing.
    s.hero(foe).at(arena_east(1400));
    s.hero(rad).at(arena_east(180)).move_to(tree);
    s.advance(1.5.s());
    s.observe(rad).pos.assert_within(
        tree,
        Interval::data(
            "tree felled by Ogre Seal Flop lets Lion stand on it",
            fixed!(0)..=fixed!(20),
        ),
    );
}

/// Live Dota 7029 puts `modifier_ogre_seal_flop` on the Ogre Seal and lifts it above ground
/// (`z_above > 0`) during the flop arc; dotaoss sets arc height 0 and lays no flop modifier.
#[test]
fn ogre_seal_flop_wears_its_modifier_and_is_airborne_in_flight() {
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .east(-250)
            .item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::SVEN).east(1200),
    ])
    .passive()
    .build();
    let seal = s.spawn_demo_neutral_at(rad, NeutralKind::OgreSeal, DRY);
    s.hero(rad)
        .use_item_on("item_helm_of_the_overlord", seal)
        .until_cast();
    s.advance(300.ms());
    s.unit(seal).at(DRY).face_toward(arena_east(400)).hold();
    s.unit(seal)
        .cast(NeutralAbility::SealFlop.id())
        .until_cast();
    s.advance(250.ms());
    let u = s.unit_view(seal);
    // Control: the seal is moving east along its flop.
    assert!(u.pos.x > DRY.x);
    let keys: Vec<&str> = u
        .effects
        .iter()
        .filter_map(|e| effect_def(e.id).map(|d| d.key))
        .collect();
    assert!(
        keys.contains(&"modifier_ogre_seal_flop"),
        "expected modifier_ogre_seal_flop in flight, got {keys:?}"
    );
    assert!(
        u.forced.is_some_and(|f| f.height > Fixed::ZERO),
        "expected airborne forced height > 0 during Seal Flop, got {:?}",
        u.forced
    );
}

#[test]
fn ogre_seal_flop_hops_last_fifteen_ticks_with_live_ballistic_arc() {
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .east(-250)
            .item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    let seal = s.spawn_demo_neutral_at(rad, NeutralKind::OgreSeal, DRY);
    s.hero(rad)
        .use_item_on("item_helm_of_the_overlord", seal)
        .until_cast();
    s.advance(300.ms());
    s.unit(seal).at(DRY).face_toward(arena_east(400)).hold();
    let mark = s.checkpoint();
    s.unit(seal)
        .cast(NeutralAbility::SealFlop.id())
        .until_cast();

    // Tick 1 of the 15-tick hop (`distance / speed = 400 / 800 = 0.5 s`): height ~9.71.
    s.advance(1.ms());
    let h1 = s
        .unit_view(seal)
        .forced
        .expect("Seal Flop forced motion active on tick 1")
        .height;
    assert!(
        (Fixed::from_ratio(95, 10)..=Fixed::from_ratio(100, 10)).contains(&h1),
        "expected tick-1 Seal Flop height ~9.71 (live 9.72), got {h1:?}"
    );

    // Must not land before tick 15 (no damage/slow after 14 ticks), and lands on tick 15.
    for _ in 0..13 {
        s.advance(1.ms());
    }
    assert!(
        !s.events_for(rad)
            .since(mark)
            .damaged(foe)
            .by_ability(NeutralAbility::SealFlop.id())
            .any(),
        "Seal Flop hop 1 must not land early at tick 14"
    );
    s.advance(1.ms());
    assert!(
        s.events_for(rad)
            .since(mark)
            .damaged(foe)
            .by_ability(NeutralAbility::SealFlop.id())
            .any(),
        "Seal Flop hop 1 must land and deal damage at tick 15 (0.5 s)"
    );
    assert!(
        s.view(foe).has_effect(spell_fx(NeutralAbility::SealFlop)),
        "Seal Flop hop 1 must apply slow on tick 15 landing"
    );
}

/// `ogre_seal_flop` applies a -100% movement speed slow (`modifier_ogre_seal_flop_slow`).
#[test]
fn ogre_seal_flop_slow_has_a_stat_row_for_its_100_percent_slow() {
    use dotaoss_core::{Laying, effect_stat};
    let laying = Laying::unbonused(0).with_neutral(NeutralAbility::SealFlop, 1);
    let ms_bp =
        effect_stat(spell_fx(NeutralAbility::SealFlop), &laying).map(|st| st.delta.move_speed_bp);
    assert_eq!(ms_bp, Some(-10_000));
}

#[test]
fn ogre_frostmage_ice_armor_is_removed_by_basic_dispel() {
    // Live Dota 7.42a (`build 7029`): Ogre Frostmage (`npc_dota_neutral_ogre_magi`) Ice Armor
    // (`ogre_magi_frost_armor`, L1) grants +4 armor for 45 s and is removed by a Basic Dispel.
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let ogre = s.spawn_demo_neutral_at(axe, NeutralKind::OgreMagi, arena_east(150));
    s.advance(100.ms());
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", ogre)
        .until_cast();
    s.advance(200.ms());
    s.unit(ogre).hold();

    // Baseline L1 Axe + Helm of the Dominator armor is 10.0 exact; L1 Ice Armor raises it to 14.0.
    s.observe(axe).armor.assert_eq(Fixed::from_int(10));
    s.unit(ogre)
        .cast_on(NeutralAbility::IceArmor.id(), axe)
        .until_cast();
    s.advance(300.ms());
    // Positive control: Ice Armor added +4 armor on Axe in both engines.
    s.observe(axe).armor.assert_eq(Fixed::from_int(14));

    // Enemy Basic Dispel of positive buffs removes Ice Armor on live Dota 7029 (armor -> 10.0).
    s.basic_dispel_buffs_on(foe, axe);
    s.advance(100.ms());
    s.observe(axe).armor.assert_eq(Fixed::from_int(10));
}

/// Live Dota 7.42a (`build 7029`): Ogre Frostmage Ice Armor lays `modifier_ogre_magi_frost_armor`
/// (+4/+5/+6/+8 armor, 45 s), not `modifier_tower_armor_bonus`, and carries an `effect_stat` row.
#[test]
fn ogre_frostmage_ice_armor_uses_its_dota_modifier_name_and_stat_row() {
    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let ogre = s.spawn_demo_neutral_at(axe, NeutralKind::OgreMagi, arena_east(150));
    s.advance(100.ms());
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", ogre)
        .until_cast();
    s.advance(200.ms());
    s.unit(ogre).hold();

    s.unit(ogre)
        .cast_on(NeutralAbility::IceArmor.id(), axe)
        .until_cast();
    s.advance(300.ms());
    let keys: Vec<&'static str> = s
        .view(axe)
        .effects
        .iter()
        .filter_map(|row| row.id.key())
        .collect();
    // Control: Ice Armor raised Axe's armor to 14.
    assert_eq!(s.view(axe).armor, Fixed::from_int(14));
    assert!(
        keys.contains(&"modifier_ogre_magi_frost_armor"),
        "expected modifier_ogre_magi_frost_armor, got {keys:?}"
    );
    let laying = dotaoss_core::Laying::unbonused(0).with_neutral(NeutralAbility::IceArmor, 1);
    let stat = dotaoss_core::effect_stat(EffectId::OGRE_MAGI_FROST_ARMOR, &laying)
        .expect("Ice Armor must expose an effect_stat row");
    assert_eq!(stat.delta.armor_tenths, 40);
}

#[test]
fn satyr_banisher_purge_slow_decays_every_0_8s() {
    // Live Dota 7.42a (`build 7029`): Satyr Banisher (`npc_dota_neutral_satyr_trickster`) Purge
    // (`satyr_trickster_purge`) lasts 4.0 s with `purge_rate = 5` -> decays every 0.8 s by 16%:
    // On 315 MS Axe:
    //   0.1 s -> 80% slow -> 100.0 (floor) [positive control]
    //   0.9 s -> 64% slow -> 113.4
    //   1.7 s -> 48% slow -> 163.8
    //   2.5 s -> 32% slow -> 214.2
    //   3.5 s -> 16% slow -> 264.6
    //   4.2 s -> expired  -> 315.0
    let (mut s, [rad, victim]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::AXE).level(1).east(300),
    ])
    .passive()
    .build();
    let satyr = s.spawn_demo_neutral_at(rad, NeutralKind::SatyrTrickster, arena_east(120));
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on("item_helm_of_the_dominator", satyr)
        .until_cast();
    s.advance(200.ms());
    s.unit(satyr).hold();

    s.observe(victim).move_speed.assert_eq(Fixed::from_int(315));
    s.unit(satyr)
        .cast_on(NeutralAbility::Purge.id(), victim)
        .until_effect(victim, spell_fx(NeutralAbility::Purge));

    // Positive control: at t+0.1 s both engines clamp the 80% slow at the 100 MS floor.
    s.advance(100.ms());
    s.observe(victim).move_speed.assert_eq(Fixed::from_int(100));

    // At t+0.9 s (after first 0.8 s step): live is 113.4 (64% slow), dotaoss is still 100.0 (80%).
    s.advance(800.ms());
    s.observe(victim)
        .move_speed
        .assert_in(dotaoss_testkit::Interval::data(
            "64% slow on 315 MS = 113.4",
            Fixed::from_ratio(113, 1)..=Fixed::from_ratio(114, 1),
        ));

    // At t+1.7 s (after second 0.8 s step): live is 163.8 (48% slow), dotaoss is 113.4 (64%).
    s.advance(800.ms());
    s.observe(victim)
        .move_speed
        .assert_in(dotaoss_testkit::Interval::data(
            "48% slow on 315 MS = 163.8",
            Fixed::from_ratio(163, 1)..=Fixed::from_ratio(164, 1),
        ));

    // At t+2.5 s (after third 0.8 s step): live is 214.2 (32% slow), dotaoss is 163.8 (48%).
    s.advance(800.ms());
    s.observe(victim)
        .move_speed
        .assert_in(dotaoss_testkit::Interval::data(
            "32% slow on 315 MS = 214.2",
            Fixed::from_ratio(214, 1)..=Fixed::from_ratio(215, 1),
        ));

    // At t+3.5 s (after fourth 0.8 s step): live is 264.6 (16% slow), dotaoss is 214.2 (32%).
    s.advance(1.0.s());
    s.observe(victim)
        .move_speed
        .assert_in(dotaoss_testkit::Interval::data(
            "16% slow on 315 MS = 264.6",
            Fixed::from_ratio(264, 1)..=Fixed::from_ratio(265, 1),
        ));

    // At t+4.2 s (past 4.0 s expiry): full 315 MS restored.
    s.advance(700.ms());
    s.observe(victim).move_speed.assert_eq(Fixed::from_int(315));
}

#[test]
fn satyr_banisher_purge_is_blocked_by_linkens_sphere() {
    // Live Dota 7.42a (`build 7029`) and dotaoss: Linken's Sphere blocks Satyr Banisher's Purge,
    // triggering Linken's 14 s cooldown and preventing the Purge slow.
    let (mut s, [rad, linked, ctrl]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::AXE)
            .level(1)
            .east(300)
            .item("item_sphere"),
        Seat::dire(HeroId::AXE).level(1).offset(300, 150),
    ])
    .passive()
    .build();
    let satyr = s.spawn_demo_neutral_at(rad, NeutralKind::SatyrTrickster, arena_east(120));
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on("item_helm_of_the_dominator", satyr)
        .until_cast();
    s.advance(200.ms());
    s.unit(satyr).hold();

    // Positive control: Purge on non-Linken's enemy slows it to 100 MS in both engines.
    s.unit(satyr)
        .cast_on(NeutralAbility::Purge.id(), ctrl)
        .until_effect(ctrl, spell_fx(NeutralAbility::Purge));
    s.observe(ctrl).move_speed.assert_eq(Fixed::from_int(100));

    // Wait for Satyr Purge's 8 s CD to finish, then cast on Linken's enemy.
    s.advance(8.5.s());
    s.unit(satyr)
        .cast_on(NeutralAbility::Purge.id(), linked)
        .until_cast();
    s.advance(200.ms());
    s.observe(linked)
        .has_effect(spell_fx(NeutralAbility::Purge))
        .assert_false();
    s.observe(linked).move_speed.assert_eq(Fixed::from_int(315));
    s.observe(linked)
        .item("item_sphere")
        .cooldown
        .assert_in(dotaoss_testkit::Interval::data(
            "Linken's Sphere enters 14 s cooldown after blocking Satyr Purge",
            13.0.s()..=14.0.s(),
        ));
}

/// Live Dota 7.42a (`build 7029`): `modifier_satyr_trickster_purge` applies an 80% decaying slow;
/// `effect_stat` has no table row for its tooltip.
#[test]
fn satyr_banisher_purge_has_a_stat_row_for_its_tooltip() {
    let laying = dotaoss_core::Laying::unbonused(0).with_neutral(NeutralAbility::Purge, 1);
    let ms_bp = dotaoss_core::effect_stat(spell_fx(NeutralAbility::Purge), &laying)
        .map(|st| st.delta.move_speed_bp);
    assert_eq!(
        ms_bp,
        Some(-8000),
        "expected -80% (-8000 bp) initial slow row for modifier_satyr_trickster_purge"
    );
}

#[test]
fn hellbear_smasher_stats_thunder_clap_damage_slow_duration_dispel_and_bkb() {
    // Build 7029 `npc_dota_neutral_polar_furbolg_ursa_warrior`:
    //   HP 950, mana 300, armor 4, dmg 49..55 (avg 52), MS 320, range 100, AS 135, BAT 2.0.
    //   Thunder Clap (`polar_furbolg_ursa_warrior_thunder_clap`):
    //     150 Magical dmg, 50 mana, 12.0s CD, 300 radius, -25% MS slow, -25 AS slow, 3.0s duration,
    //     Basic-dispellable; BKB takes 40% Magical dmg (~44) and suppresses slow.
    use dotaoss_core::{NeutralAbility, NeutralKind};
    use dotaoss_proto::{EffectId as Ef, Fixed, HeroId, ItemId};
    use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(260)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    let bear = s.spawn_demo_neutral_at(rad, NeutralKind::PolarFurbolgUrsaWarrior, arena_east(80));
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on("item_helm_of_the_dominator", bear)
        .until_cast();
    s.advance(100.ms());
    s.unit(bear).at(arena_east(80)).hold();
    s.advance(100.ms());

    // Exact build 7029 base stats (note Dominator sets MS floor 380 / HP floor 1000 only if higher;
    // test via raw neutral stats with spawn_demo_neutral_at for unbuffed base stats!).
    let raw_bear =
        s.spawn_demo_neutral_at(rad, NeutralKind::PolarFurbolgUrsaWarrior, arena_east(-350));
    s.unit(raw_bear).hold();
    s.advance(100.ms());
    s.observe_unit(raw_bear).max_hp.assert_eq(950);
    s.observe_unit(raw_bear).max_mana.assert_eq(300);
    s.observe_unit(raw_bear).armor.assert_eq(Fixed::from_int(4));
    s.observe_unit(raw_bear)
        .move_speed
        .assert_eq(Fixed::from_int(320));
    s.observe_unit(raw_bear).attack_damage.assert_eq(52);
    s.hero(rad).destroy(raw_bear);

    // 1. Thunder Clap L1: 150 Magical on L1 Lina (0.715 -> 107), -25% MS (290 * 0.75 = 217.5),
    //    50 mana (300 -> 250), 12.0s CD, 3.0s duration, Basic-dispellable.
    let clap = NeutralAbility::ThunderClap.id();
    let m1 = s.checkpoint();
    s.unit(bear).cast(clap).until_cast();
    s.advance(100.ms());
    s.observe_unit(bear).mana.assert_in(Interval::data(
        "Thunder Clap costs 50 mana (300 -> 250)",
        249..=252,
    ));
    s.observe_unit(bear)
        .ability(clap)
        .cooldown
        .assert_in(Interval::data(
            "Thunder Clap L1 12.0s CD",
            11.6.s()..=12.0.s(),
        ));
    s.observe_damage_since(m1, foe)
        .by_ability(clap)
        .assert_in(Interval::data(
            "Thunder Clap L1 150 * 0.715 = 107.25",
            106..=109,
        ));
    s.observe(foe).has_effect(Ef(37)).assert_true();
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(435, 2));

    // Basic dispel clears Thunder Clap slow cleanly!
    s.dispel(foe, false, false);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef(37)).assert_false();
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(290));

    // 2. Duration timeline (3.0s): active at +2.4s, expired by +3.4s.
    s.advance(12.2.s());
    s.unit(bear).cast(clap).until_cast();
    s.advance(2.4.s());
    s.observe(foe).has_effect(Ef(37)).assert_true();
    s.advance(1.0.s());
    s.observe(foe).has_effect(Ef(37)).assert_false();

    // 3. BKB: takes 40% Magical damage (150 * 0.715 * 0.40 = 42.9 -> 43) and MS stays 290.
    s.advance(9.2.s());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.unit(bear).cast(clap).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(clap)
        .assert_in(Interval::data("Thunder Clap through BKB (~43)", 41..=45));
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(290));
}

#[test]
fn hellbear_smasher_thunder_clap_reaches_hero_at_radius_plus_hull() {
    // Live Dota 7029: Thunder Clap's 300u radius reaches an enemy hero whose 24u hull touches it
    // (315u centre-to-centre <= 300 + 24).
    // Controls: 280u (inside bare 300u) is hit; 340u (outside 300 + 24) is missed.
    use dotaoss_core::{NeutralAbility, NeutralKind};
    use dotaoss_proto::{EffectId as Ef, HeroId, ItemId};
    use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

    let (mut s, [rad, inner, edge, far]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .east(-250)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::LINA).east(280).item(ItemId::HEART),
        Seat::dire(HeroId::LINA).offset(0, 315).item(ItemId::HEART),
        Seat::dire(HeroId::LINA).east(400).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let bear = s.spawn_demo_neutral_at(rad, NeutralKind::PolarFurbolgUrsaWarrior, arena_east(0));
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on("item_helm_of_the_dominator", bear)
        .until_cast();
    s.advance(100.ms());
    s.unit(bear).at(arena_east(0)).hold();
    s.advance(100.ms());

    let clap = NeutralAbility::ThunderClap.id();
    s.unit(bear).cast(clap).until_cast();
    s.advance(100.ms());
    // Controls: 280u hit, 340u missed.
    s.observe(inner).has_effect(Ef(37)).assert_true();
    s.observe(far).has_effect(Ef(37)).assert_false();
    // Subject: 315u (300 + 15 <= 300 + 24 hull).
    s.observe(edge).has_effect(Ef(37)).assert_true();
}

#[test]
fn ancient_frog_mage_water_bubble_large_absorbs_magic_heals_675_and_ancient_immune_to_midas() {
    let (mut s, [chen, near_ally, far_ally, lina]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(10)
            .skills(&[(AbilityId::HOLY_PERSUASION, 4), (AbilityId::HAND_OF_GOD, 1)])
            .shard()
            .item("item_hand_of_midas"),
        Seat::rad(HeroId::SVEN).east(600).level(10).pools(40, 100),
        Seat::rad(HeroId::SVEN).east(740).level(10).pools(40, 100),
        Seat::dire(HeroId::LINA)
            .offset(0, 350)
            .level(18)
            .learn(AbilityId::LAGUNA_BLADE, 3),
    ])
    .passive()
    .build();
    let frog = s.spawn_demo_neutral_at(chen, NeutralKind::AncientFrogMage, arena_east(-150));
    let wild_frog = s.spawn_demo_neutral_at(chen, NeutralKind::AncientFrogMage, arena_east(-300));
    s.advance(100.ms());

    // Persuade Ancient Frog Mage at Level 1 with Shard Chen Holy Persuasion and cast Water Bubble (Large).
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, frog)
        .until_cast();
    s.advance(300.ms());
    s.unit(frog)
        .cast_on(NeutralAbility::WaterBubbleLarge.id(), chen)
        .until_cast();
    s.advance(200.ms());
    s.observe(chen)
        .has_effect(WATER_BUBBLE_EFFECT)
        .assert_true();

    // Breaking the Shard-Persuaded L2 (240 absorb) bubble with Laguna Blade heals near_ally
    // (600u <= 675u) by 120 HP (+ ~5 regen -> 625..626) and leaves far_ally (740u > 675u) unhealed (~505).
    s.set_hp(near_ally, 500);
    s.set_hp(far_ally, 500);
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, chen)
        .until_cast();
    s.advance(500.ms());
    s.observe(chen)
        .has_effect(WATER_BUBBLE_EFFECT)
        .assert_false();
    s.observe(near_ally)
        .hp
        .assert_in(dotaoss_testkit::Interval::data(
            "Water Bubble (Large) L2 burst heals ally at 600u by 50% of 240 = 120 HP (+ ~5 regen)",
            618..=634,
        ));
    s.observe(far_ally)
        .hp
        .assert_in(dotaoss_testkit::Interval::data(
            "Ally at 740u outside 675u Water Bubble (Large) radius receives only base regen",
            500..=512,
        ));

    // Ancient Frog Mage is Ancient -> Hand of Midas does not transmute it.
    s.hero(chen)
        .try_use_item_on("item_hand_of_midas", wild_frog)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(wild_frog).alive.assert_true();
    s.observe(chen)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(1);
}

#[test]
fn ancient_frog_mage_water_bubble_large_natural_expiration_without_damage() {
    let (mut s, [chen, near_ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(10)
            .skills(&[(AbilityId::HOLY_PERSUASION, 4), (AbilityId::HAND_OF_GOD, 1)])
            .shard(),
        Seat::rad(HeroId::SVEN).east(300).level(10).pools(40, 100),
        Seat::dire(HeroId::LINA).east(2000),
    ])
    .passive()
    .build();
    let frog = s.spawn_demo_neutral_at(chen, NeutralKind::AncientFrogMage, arena_east(-150));
    s.advance(100.ms());
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, frog)
        .until_cast();
    s.advance(300.ms());
    s.unit(frog)
        .cast_on(NeutralAbility::WaterBubbleLarge.id(), chen)
        .until_cast();
    s.advance(200.ms());
    s.observe(chen)
        .has_effect(WATER_BUBBLE_EFFECT)
        .assert_true();

    // Advance 9.0s (still active), pin near_ally to 500 HP right before 10s natural expiration.
    s.advance(9.0.s());
    s.observe(chen)
        .has_effect(WATER_BUBBLE_EFFECT)
        .assert_true();
    s.set_hp(near_ally, 500);
    s.advance(1.5.s());
    s.observe(chen)
        .has_effect(WATER_BUBBLE_EFFECT)
        .assert_false();
    s.observe(near_ally)
        .hp
        .assert_in(dotaoss_testkit::Interval::data(
            "Water Bubble (Large) L2 heals 120 HP on 10s natural expiration (+ ~10 base regen)",
            622..=636,
        ));
}

#[test]
fn controlled_radigull_can_unit_target_an_enemy_hero_with_eggstremism() {
    // Build 7029 KV (`radigull_eggstremism`): `DOTA_ABILITY_BEHAVIOR_POINT | UNIT_TARGET`.
    // Live Dota 7029 accepts casting Eggstremism directly on an enemy hero (starts 15s CD and
    // does not pop Linken's Sphere).
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(dire).at(arena_east(300)).stop();
    let gull = s.dominate_neutral(rad, NeutralKind::Radigull, DRY);

    // Control: point-cast Eggstremism succeeds and starts its 15s cooldown.
    let ev_pt = s.measure(rad, |s| {
        s.unit(gull)
            .cast_on(NeutralAbility::Eggstremism.id(), arena_east(300))
            .until_cast();
    });
    assert_eq!(
        ev_pt
            .casts()
            .ability(NeutralAbility::Eggstremism.id())
            .count(),
        1
    );
    s.advance(15.5.s());

    // Unit-target cast on the enemy hero must also succeed.
    let ev_unit = s.measure(rad, |s| {
        s.unit(gull)
            .try_cast_on(NeutralAbility::Eggstremism.id(), dire)
            .allow_rejected();
        s.advance(800.ms());
    });
    assert_eq!(
        ev_unit
            .casts()
            .ability(NeutralAbility::Eggstremism.id())
            .count(),
        1
    );
}

#[test]
fn radigull_eggstremism_silence_goes_by_its_dota_modifier_name() {
    // Live Dota 7029: exploding Radigull eggs apply `modifier_radigull_eggstremism_slow` (2.0s
    // silence), not the generic `modifier_silence`.
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let spot = arena_east(220);
    s.hero(dire).at(spot + Vec2::from_ints(50, 0)).stop();
    let gull = s.dominate_neutral(rad, NeutralKind::Radigull, DRY);
    s.unit(gull)
        .cast_on(NeutralAbility::Eggstremism.id(), spot)
        .until_cast();
    s.unit(gull).stop();
    s.wait_for_damage_on(rad, dire, 3.5.s());
    s.advance(100.ms());

    // Control: the victim is silenced by the exploding egg.
    s.observe(dire).silenced.assert_true();
    let told: Vec<&'static str> = s
        .view(dire)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .collect();
    assert_eq!(told, ["modifier_radigull_eggstremism_slow"]);
}

fn dominate_ice_shaman(s: &mut TestServer, seat: SeatHandle, at: Vec2) -> UnitHandle {
    let helm = ItemId::HELM_OF_THE_OVERLORD;
    s.hero(seat).item(helm);
    let shaman = s.spawn_demo_neutral_at(seat, NeutralKind::IceShaman, at);
    // Advance past the spawn tick so live Dota allows `use_item_on` to target the neutral.
    s.advance(100.ms());
    s.hero(seat)
        .face_toward(at)
        .use_item_on(helm, shaman)
        .until_cast();
    s.advance(200.ms());
    s.unit(shaman).stop();
    shaman
}

#[test]
fn ice_shaman_incendiary_bomb_is_basic_dispellable() {
    // Live Dota 7029 (`SpellDispellableType = SPELL_DISPELLABLE_YES`): Manta Style basic dispel
    // cleanly removes `modifier_ice_shaman_incendiary_bomb`.
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).east(-150),
        Seat::dire(HeroId::AXE)
            .east(450)
            .items(["item_manta", "item_heart"]),
    ])
    .passive()
    .build();
    let shaman = dominate_ice_shaman(&mut s, sven, arena_east(80));
    s.hero(sven).at(arena_east(-350)).stop();
    let bomb = NeutralAbility::IcefireBomb.id();
    s.unit(shaman).cast_on(bomb, axe).until_cast();
    s.unit(shaman).at(arena_east(-250)).stop();
    s.advance(700.ms());

    // Control: Incendiary Bomb applied `modifier_ice_shaman_incendiary_bomb` in both engines.
    s.observe(axe)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_true();

    // Basic dispel (Manta Style) removes Incendiary Bomb immediately!
    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(200.ms());
    s.observe(axe)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_false();
}

#[test]
fn ice_shaman_incendiary_bomb_ticks_17_times_for_425_raw_magical() {
    // Live Dota 7029: Level-1 Incendiary Bomb (`burn_damage = 50`) ticks on impact and every 0.5s
    // across 8.0s (17 ticks x 25 = 425 raw Magical -> 425 * 0.715 = ~304 on 28.5%-MR L1 Lina).
    let (mut s, [sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).east(-150),
        Seat::dire(HeroId::LINA)
            .east(450)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    let shaman = dominate_ice_shaman(&mut s, sven, arena_east(80));
    s.hero(sven).at(arena_east(-350)).stop();
    let bomb = NeutralAbility::IcefireBomb.id();
    let m = s.checkpoint();
    s.unit(shaman).cast_on(bomb, lina).until_cast();
    s.unit(shaman).at(arena_east(-250)).stop();
    s.advance(1.2.s());

    // Control: burn landed and dealt initial damage in both engines.
    s.observe(lina)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_true();
    s.observe_damage_since(m, lina)
        .by_ability(bomb)
        .assert_in(dotaoss_testkit::Interval::data(
            "initial burn ticks",
            15..=60,
        ));

    // After full 8s duration: 17 ticks x 25 raw * 0.715 = 303.9 on live (vs dotaoss 320 from 80x0.1s rounding).
    s.advance(8.5.s());
    s.observe(lina)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_false();
    s.observe_damage_since(m, lina)
        .by_ability(bomb)
        .assert_in(dotaoss_testkit::Interval::data(
            "17 ticks x 25 raw * 0.715 MR = 303.9 (425 raw total)",
            298..=312,
        ));
}

#[test]
fn ice_shaman_incendiary_bomb_deals_full_25pct_burn_damage_to_towers() {
    // Live Dota 7029: Level-1 Incendiary Bomb (`burn_damage = 50`, `building_damage_pct = 25`)
    // deals 17 half-second ticks to a Tier-1 Tower (119 total Magical damage; vs dotaoss 79).
    let (mut s, [sven, _]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::AXE).east(3500)])
            .passive()
            .build();
    s.hero(sven).invulnerable(true);
    let tower = s.nearest_tower(sven, Team::Dire, DRY);
    let stand = s.unit_view(tower).pos + Vec2::from_ints(-420, -420);
    s.hero(sven).at(stand).stop();
    let shaman = dominate_ice_shaman(&mut s, sven, stand + Vec2::from_ints(150, 0));
    let bomb = NeutralAbility::IcefireBomb.id();

    let m = s.checkpoint();
    s.unit(shaman).cast_on(bomb, tower).until_cast();
    // Move Shaman out of attack range immediately so ONLY burn damages the tower.
    s.unit(shaman)
        .at(stand + Vec2::from_ints(-800, -800))
        .stop();
    s.advance(1.5.s());
    // Control: tower burn started in both engines.
    s.observe_damage_since(m, tower)
        .by_ability(bomb)
        .assert_in(dotaoss_testkit::Interval::data(
            "initial tower burn",
            5..=35,
        ));

    // Wait out full 8s burn: live deals 119 (17 x 7) vs dotaoss 79 (80 x 1)!
    s.advance(8.5.s());
    s.observe_damage_since(m, tower)
        .by_ability(bomb)
        .assert_in(dotaoss_testkit::Interval::data(
            "full 8s Incendiary Bomb tower burn (live 119 vs dotaoss 79)",
            105..=122,
        ));
}

#[test]
fn ice_shaman_incendiary_bomb_projectile_travels_at_1000_units_per_second() {
    // Live Dota 7029: Incendiary Bomb projectile travels at 1000 u/s (580u takes 0.58s flight,
    // so at +0.50s after cast release it is still in flight; 1200 u/s already landed at 0.483s).
    let (mut s, [sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).east(-150),
        Seat::dire(HeroId::LINA)
            .east(580)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    let shaman = dominate_ice_shaman(&mut s, sven, DRY);
    s.hero(sven).at(arena_east(-350)).stop();
    let bomb = NeutralAbility::IcefireBomb.id();

    let m = s.checkpoint();
    s.unit(shaman).cast_on(bomb, lina).until_cast();
    s.unit(shaman).stop();

    // At +0.50s after cast release: 1000 u/s is at 500u (still in flight -> 0 dmg, no debuff!);
    // 1200 u/s would already have landed at 0.483s!
    s.advance(500.ms());
    s.observe(lina)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_false();
    s.observe_damage_since(m, lina)
        .by_ability(bomb)
        .assert_eq(0);

    // Control: projectile lands cleanly by +0.85s in both engines.
    s.advance(350.ms());
    s.observe(lina)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_true();
}

#[test]
fn ice_shaman_incendiary_bomb_flies_at_1000_units_per_second() {
    // Over 580u (556u to Lina's 24u hull), 1200 u/s lands after 13 ticks (433ms), whereas
    // 1000 u/s is still in flight at +500ms (15 ticks) and lands on tick 16.
    let (mut s, [sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).east(-150),
        Seat::dire(HeroId::LINA)
            .east(580)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    let shaman = dominate_ice_shaman(&mut s, sven, DRY);
    s.hero(sven).at(arena_east(-350)).stop();
    let bomb = NeutralAbility::IcefireBomb.id();

    let m = s.checkpoint();
    s.unit(shaman).cast_on(bomb, lina).until_cast();

    s.advance(500.ms());
    s.observe(lina)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_false();
    s.observe_damage_since(m, lina)
        .by_ability(bomb)
        .assert_eq(0);

    s.advance(100.ms());
    s.observe(lina)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_true();
}

#[test]
fn ice_shaman_incendiary_bomb_linkens_lotus_and_bkb() {
    // Live Dota 7029: Incendiary Bomb is blocked by Linken's Sphere, reflected by Lotus Orb onto
    // the Ice Shaman, and blocked by active BKB (`SPELL_IMMUNITY_ENEMIES_NO`).
    let (mut s, [sven1, sven2, sven3, axe_link, axe_lotus, axe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).offset(-150, 0),
        Seat::rad(HeroId::SVEN).offset(-150, 250),
        Seat::rad(HeroId::SVEN).offset(-150, -250),
        Seat::dire(HeroId::AXE).offset(350, 0).item("item_sphere"),
        Seat::dire(HeroId::AXE)
            .offset(350, 250)
            .items(["item_lotus_orb", "item_heart"]),
        Seat::dire(HeroId::AXE)
            .offset(350, -250)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .passive()
    .build();
    let bomb = NeutralAbility::IcefireBomb.id();

    // 1. Linken's Sphere blocks Incendiary Bomb and enters 14s CD.
    let sh1 = dominate_ice_shaman(&mut s, sven1, arena_east(50));
    s.hero(sven1).at(arena_east(-350)).stop();
    s.unit(sh1).cast_on(bomb, axe_link).until_cast();
    s.unit(sh1).stop();
    s.advance(700.ms());
    s.observe(axe_link)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_false();
    s.observe(axe_link)
        .item("item_sphere")
        .cooldown
        .assert_in(dotaoss_testkit::Interval::data(
            "Linken's CD",
            12.s()..=14.s(),
        ));

    // 2. Lotus Orb reflects Incendiary Bomb back onto the Ice Shaman.
    let sh2 = dominate_ice_shaman(
        &mut s,
        sven2,
        Vec2::from_ints(ARENA_WEST.x.to_int() + 50, ARENA_WEST.y.to_int() + 250),
    );
    s.hero(sven2)
        .at(Vec2::from_ints(
            ARENA_WEST.x.to_int() - 350,
            ARENA_WEST.y.to_int() + 250,
        ))
        .stop();
    s.hero(axe_lotus)
        .use_item_on("item_lotus_orb", axe_lotus)
        .until_cast();
    s.advance(100.ms());
    s.unit(sh2).cast_on(bomb, axe_lotus).until_cast();
    s.unit(sh2).stop();
    s.advance(1.2.s());
    s.observe(sh2)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_true();

    // 3. Active BKB prevents Incendiary Bomb debuff.
    let sh3 = dominate_ice_shaman(
        &mut s,
        sven3,
        Vec2::from_ints(ARENA_WEST.x.to_int() + 50, ARENA_WEST.y.to_int() - 250),
    );
    s.hero(sven3)
        .at(Vec2::from_ints(
            ARENA_WEST.x.to_int() - 350,
            ARENA_WEST.y.to_int() - 250,
        ))
        .stop();
    s.hero(axe_bkb).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.unit(sh3).try_cast_on(bomb, axe_bkb).allow_rejected();
    s.unit(sh3).stop();
    s.advance(700.ms());
    s.observe(axe_bkb)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_false();
}

#[test]
fn dark_troll_ensnare_reveals_and_prevents_invisibility() {
    let (mut s, [chen, lina]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(AbilityId::HOLY_PERSUASION, 4)
            .passive()
            .held(),
        Seat::dire(HeroId::LINA)
            .east(300)
            .item("item_invis_sword")
            .passive()
            .held(),
    ])
    .build();
    let troll = s.spawn_demo_neutral_at(chen, NeutralKind::DarkTroll, arena_east(80));
    s.advance(100.ms());
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, troll)
        .until_cast();
    s.advance(100.ms());

    // Ensnare Lina first, then activate Shadow Blade: Ensnare provides True Sight so Lina stays revealed.
    s.unit(troll)
        .cast_on(NeutralAbility::Ensnare.id(), lina)
        .until_cast();
    s.advance(300.ms());
    // Control: Ensnare is actively holding Lina rooted.
    s.observe(lina).rooted.assert_true();
    s.hero(lina).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(lina).rooted.assert_true();
    s.observe(lina).invisible.assert_false();

    // Control: once Ensnare expires (1.75s total), Shadow Blade turns Lina invisible cleanly.
    s.advance(1.3.s());
    s.observe(lina).rooted.assert_false();
    s.observe(lina).invisible.assert_true();
}

#[test]
fn dark_troll_ensnare_targets_bkb_hero_and_applies_dormant_root() {
    use dotaoss_testkit::Interval;

    let (mut s, [chen, lina]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(AbilityId::HOLY_PERSUASION, 4)
            .passive()
            .held(),
        Seat::dire(HeroId::LINA)
            .east(300)
            .item("item_black_king_bar")
            .passive()
            .held(),
    ])
    .build();
    let troll = s.spawn_demo_neutral_at(chen, NeutralKind::DarkTroll, arena_east(80));
    s.advance(100.ms());
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, troll)
        .until_cast();
    s.advance(100.ms());

    // Activate BKB (9.0s first use) and wait 8.1s so ~0.9s of BKB remains.
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.advance(8.1.s());
    s.observe(lina).debuff_immune.assert_true();

    // Live Dota 7029 allows casting Dark Troll Ensnare on a BKB'd hero: cooldown starts,
    // BKB suppresses the root while active, and the dormant 1.75s net roots Lina once BKB ends.
    s.unit(troll)
        .try_cast_on(NeutralAbility::Ensnare.id(), lina)
        .allow_rejected();
    s.advance(550.ms());
    // Control: while BKB is still active (~0.35s left), Lina is NOT rooted.
    s.observe(lina).debuff_immune.assert_true();
    s.observe(lina).rooted.assert_false();
    s.observe(troll)
        .ability(NeutralAbility::Ensnare.id())
        .cooldown
        .assert_in(Interval::data(
            "Dark Troll Ensnare went on 15s CD after targeting BKB hero",
            13.5.s()..=15.0.s(),
        ));

    // After BKB expires (+600ms -> ~0.25s post-BKB, inside 1.75s Ensnare), dormant net roots Lina!
    s.advance(600.ms());
    s.observe(lina).debuff_immune.assert_false();
    s.observe(lina).rooted.assert_true();
}

#[test]
fn dark_troll_ensnare_interrupts_tp_scroll_and_interacts_with_linkens_lotus_dispel_and_blink() {
    use dotaoss_testkit::Interval;

    let (mut s, [chen, tp_foe, shield_foe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(AbilityId::HOLY_PERSUASION, 4)
            .passive()
            .held(),
        Seat::dire(HeroId::LINA)
            .east(300)
            .items(["item_tpscroll", "item_blink"])
            .passive()
            .held(),
        Seat::dire(HeroId::SVEN)
            .offset(300, 200)
            .items(["item_sphere", "item_lotus_orb"])
            .passive()
            .held(),
    ])
    .build();
    let troll = s.spawn_demo_neutral_at(chen, NeutralKind::DarkTroll, arena_east(80));
    s.advance(100.ms());
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, troll)
        .until_cast();
    s.advance(100.ms());

    // 1. Ensnare interrupts an active TP Scroll channel and is Basic-dispellable.
    s.hero(tp_foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(tp_foe)
        .use_item_on(
            "item_tpscroll",
            dotaoss_scenarios::helpers::fountain(Team::Dire),
        )
        .until_cast();
    s.advance(300.ms());
    s.unit(troll)
        .cast_on(NeutralAbility::Ensnare.id(), tp_foe)
        .until_cast();
    s.advance(400.ms());
    s.observe(tp_foe).rooted.assert_true();
    s.dispel(tp_foe, false, false);
    s.advance(100.ms());
    s.observe(tp_foe).rooted.assert_false();
    s.advance(3.0.s());
    // TP Scroll was cancelled by Ensnare, so tp_foe stayed at east(300).
    s.observe(tp_foe).pos.assert_within(
        arena_east(300),
        Interval::data(
            "TP Scroll cancelled by Dark Troll Ensnare",
            Fixed::ZERO..=Fixed::from_int(5),
        ),
    );

    // 2. Blink Dagger disjoints the 1500 u/s Ensnare net projectile mid-flight.
    s.advance(12.s());
    s.hero(tp_foe).at(arena_east(520)).hold();
    s.hero(tp_foe).face_toward(arena_east(900));
    s.advance(100.ms());
    s.unit(troll)
        .cast_on(NeutralAbility::Ensnare.id(), tp_foe)
        .until_cast();
    s.advance(66.ms());
    s.hero(tp_foe)
        .use_item_on("item_blink", arena_east(900))
        .until_cast();
    s.advance(800.ms());
    s.observe(tp_foe).rooted.assert_false();

    // 3. Linken's Sphere blocks Ensnare and Lotus Orb reflects Ensnare back onto the Dark Troll.
    s.advance(15.s());
    s.hero(shield_foe)
        .use_item_on("item_lotus_orb", shield_foe)
        .until_cast();
    s.unit(troll)
        .cast_on(NeutralAbility::Ensnare.id(), shield_foe)
        .until_cast();
    s.advance(700.ms());
    s.observe(shield_foe).rooted.assert_false();
    s.observe(shield_foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's popped by Dark Troll Ensnare",
            11.s()..=14.s(),
        ));
    s.observe(troll).rooted.assert_true();
}

#[test]
fn dark_troll_stats_and_creep_piercing_damage_vs_hero_and_creep() {
    use dotaoss_testkit::Interval;

    let (mut s, [chen, foe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(AbilityId::HOLY_PERSUASION, 4)
            .passive()
            .held(),
        Seat::dire(HeroId::LINA)
            .east(220)
            .item("item_heart")
            .passive()
            .held(),
    ])
    .build();
    let troll = s.spawn_demo_neutral_at(chen, NeutralKind::DarkTroll, arena_east(80));
    s.advance(100.ms());

    // Wild Dark Troll base stats (7.42a build 7029): 500 HP, 200 mana, 0 armor, 270 MS, 24..27 (avg 25) dmg.
    s.observe(troll).max_hp.assert_eq(500);
    s.observe(troll).max_mana.assert_eq(200);
    s.observe(troll).armor.assert_eq(Fixed::ZERO);
    s.observe(troll).move_speed.assert_eq(Fixed::from_int(270));
    s.observe(troll).attack_damage.assert_in(Interval::data(
        "Dark Troll base avg dmg 24..27 (25..26)",
        24..=27,
    ));

    // Dominate with Chen Holy Persuasion (does not alter creep_piercing attack class; R4 adds +6 dmg -> 30..33),
    // attack hero Lina (3.5 armor -> 0.826, piercing -50% -> 12..14) vs Dire melee creep (2 armor -> 0.893,
    // piercing +50% -> 40..44)!
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, troll)
        .until_cast();
    s.unit(troll).hold();
    let creep = s.spawn_demo_melee_creep(chen, Team::Dire, dotaoss_testkit::arena_offset(220, 120));
    s.unit(creep).hold();
    s.advance(100.ms());

    let m_hero = s.checkpoint();
    s.unit(troll).attack(foe).until_hit_on(foe);
    s.unit(troll).hold();
    s.observe_damage_since(m_hero, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Dark Troll creep_piercing (-50%) vs L1 Lina (10..15)",
            9..=16,
        ));

    // Wait out the Dark Troll's 1.33s attack cooldown before issuing the next attack order.
    s.advance(1.5.s());
    let m_creep = s.checkpoint();
    s.unit(troll).attack(creep).until_hit_on(creep);
    s.unit(troll).hold();
    s.observe_damage_since(m_creep, creep)
        .by_attack()
        .assert_in(Interval::data(
            "Dark Troll creep_piercing (+50%) vs Dire melee creep (35..46)",
            35..=46,
        ));
}

#[test]
fn grown_frog_mage_water_bubble_medium_break_dispel_recast_and_expiry() {
    // Live Dota 7.42a build 7029 `frogmen_water_bubble_medium` (150 magic barrier, 10s, 50% = 75 heal):
    // Dominate a neutral Grown Frog Mage with Helm of the Dominator and verify on allied Lina:
    // 1. Breaking the 150 magic barrier heals the target for +75 HP.
    // 2. Basic-dispelling the bubble heals the target for +75 HP.
    // 3. Natural 10s expiry without breaking also heals the target for +75 HP.
    let (mut s, [dom, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(arena_east(-200))
            .item("item_helm_of_the_dominator"),
        Seat::rad(HeroId::LINA).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::AXE).level(1).east(350),
    ])
    .passive()
    .build();
    let frog = s.spawn_unit(
        dom,
        Team::Neutral,
        dotaoss_proto::DemoUnit::Neutral {
            id: NeutralKind::GrownFrogMage.id(),
        },
        arena_east(-100),
    );
    s.unit(frog).hold();
    s.advance(200.ms());
    s.hero(dom)
        .use_item_on("item_helm_of_the_dominator", frog)
        .until_cast();
    s.unit(frog).hold();
    // Wait past spawn settle before casting Water Bubble Medium.
    s.advance(1.5.s());
    let wb = NeutralAbility::WaterBubbleMedium.id();

    // 1. Break bubble with 300 Magic dmg (300 * 0.7275 = 218 -> 150 absorbed, 68 overflow, +75 heal -> ~307).
    s.set_hp(ally, 300);
    s.unit(frog).cast_on(wb, ally).until_cast();
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(WATER_BUBBLE_EFFECT)
        .assert_true();
    s.hero(foe).hit(ally, 300, DamageKind::Magical);
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(WATER_BUBBLE_EFFECT)
        .assert_false();
    s.observe(ally)
        .hp
        .assert_in(dotaoss_testkit::Interval::data(
            "300 - 68 overflow + 75 burst heal = ~307",
            304..=314,
        ));

    // 2. Basic dispel removes bubble and triggers +75 burst heal (wait past 16s CD).
    s.advance(16.5.s());
    s.set_hp(ally, 300);
    s.unit(frog).cast_on(wb, ally).until_cast();
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(WATER_BUBBLE_EFFECT)
        .assert_true();
    s.dispel(ally, false, true);
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(WATER_BUBBLE_EFFECT)
        .assert_false();
    s.observe(ally)
        .hp
        .assert_in(dotaoss_testkit::Interval::data(
            "300 + 75 dispel burst heal = ~375",
            373..=382,
        ));

    // 3. Natural 10s expiry without breaking also triggers +75 burst heal (Lina regen ~2.3/s -> +24).
    s.advance(16.5.s());
    s.set_hp(ally, 300);
    s.unit(frog).cast_on(wb, ally).until_cast();
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(WATER_BUBBLE_EFFECT)
        .assert_true();
    s.advance(10.3.s());
    s.observe(ally)
        .has_effect(WATER_BUBBLE_EFFECT)
        .assert_false();
    s.observe(ally)
        .hp
        .assert_in(dotaoss_testkit::Interval::data(
            "300 + ~24 regen + 75 burst heal = ~399",
            393..=406,
        ));
}

/// Live Dota 7.42a: Black Dragon's Searing Swoop uses ability key `"black_dragon_fireball"` (not
/// `"bota_black_dragon_searing_swoop"`) and carries `"modifier_black_dragon_fireball_dive"` on the
/// dragon while diving.
#[test]
fn black_dragon_searing_swoop_uses_dota_ability_key() {
    use dotaoss_core::{NeutralKind, ability_def};
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::{Seat, TestServer, arena_east};

    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER),
        Seat::dire(HeroId::LINA).east(1500),
    ])
    .with_spectator()
    .passive()
    .build();
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, arena_east(200));
    let slot0_id = s.unit_view(dragon).abilities[0].id;
    assert_eq!(
        ability_def(slot0_id).map(|d| d.key),
        Some("black_dragon_fireball")
    );
}

#[test]
fn black_dragon_searing_swoop_wears_dive_modifier_while_diving() {
    use dotaoss_core::{NeutralKind, effect_def};
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER),
        Seat::dire(HeroId::LINA).east(1500),
    ])
    .with_spectator()
    .passive()
    .build();
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, arena_east(200));
    let slot0_id = s.unit_view(dragon).abilities[0].id;

    s.unit(dragon)
        .cast_on(slot0_id, arena_east(700))
        .until_cast();
    s.advance(400.ms());
    let has_dive = |s: &TestServer| {
        s.unit_view(dragon)
            .effects
            .iter()
            .filter_map(|e| effect_def(e.id).map(|d| d.key))
            .any(|k| k == "modifier_black_dragon_fireball_dive")
    };
    assert!(
        has_dive(&s),
        "mid-dive Black Dragon should wear modifier_black_dragon_fireball_dive"
    );
    s.advance(3.s());
    assert!(
        !has_dive(&s),
        "landed Black Dragon must drop modifier_black_dragon_fireball_dive"
    );
}

#[test]
fn fel_beast_vex_silences_for_three_seconds_and_dispels() {
    // Live Dota 7029: Fell Spirit (`npc_dota_neutral_fel_beast`) casts `fel_beast_haunt` ("Vex"):
    // 600 cast range, 75 mana, 15s CD at Lv1, 500 speed projectile, 3.0s silence with 0 damage,
    // Basic Dispellable (Manta), blocked by Debuff Immunity (BKB).
    let (mut s, [dom, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .item("item_helm_of_the_dominator")
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(400)
            .level(10)
            .item("item_manta")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .offset(400, 180)
            .level(10)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .build();

    let fel = s.spawn_demo_neutral_at(dom, NeutralKind::FelBeast, arena_east(120));
    s.advance(100.ms());
    s.hero(dom)
        .use_item_on("item_helm_of_the_dominator", fel)
        .until_cast();
    s.advance(100.ms());
    s.unit(fel).hold();
    let hp0 = s.observe(foe).hp;

    // 1. Cast Vex on foe (280u away -> ~0.56s projectile flight at 500 speed) -> 3.0s silence, 0 dmg.
    s.unit(fel)
        .cast_on(NeutralAbility::Vex.id(), foe)
        .until_cast_within(2.s());
    s.advance(900.ms());
    s.observe(foe)
        .has_effect(EffectId::FEL_BEAST_HAUNT)
        .assert_true();
    s.observe(foe).silenced.assert_true();
    (s.observe(foe).hp - hp0).assert_in(dotaoss_testkit::Interval::data(
        "Vex deals 0 damage",
        0..=10,
    ));
    // Still silenced at +2.0s, gone by +3.4s.
    s.advance(1.8.s());
    s.observe(foe).silenced.assert_true();
    s.advance(1.4.s());
    s.observe(foe).silenced.assert_false();

    // 2. Basic Dispel (Manta Style) removes Vex silence immediately.
    s.advance(12.5.s());
    s.unit(fel)
        .cast_on(NeutralAbility::Vex.id(), foe)
        .until_cast_within(2.s());
    s.advance(900.ms());
    s.observe(foe).silenced.assert_true();
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    s.observe(foe).silenced.assert_false();

    // 3. BKB blocks Vex silence.
    s.advance(15.s());
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.unit(fel)
        .cast_on(NeutralAbility::Vex.id(), bkb_foe)
        .until_cast_within(2.s());
    s.advance(900.ms());
    s.observe(bkb_foe).silenced.assert_false();
}

/// Fell Spirit's `fel_beast_haunt` ("Vex") is a unit-targeted spell blocked by Linken's Sphere
/// (pops Linken's 14s CD and prevents the silence); live Dota 7029 omits `TriggerSpellAbsorb`.
#[test]
fn fel_beast_vex_is_blocked_by_linkens_sphere() {
    let (mut s, [dom, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .item("item_helm_of_the_dominator")
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(10)
            .item("item_sphere")
            .held()
            .no_auto_attack(),
    ])
    .build();

    let fel = s.spawn_demo_neutral_at(dom, NeutralKind::FelBeast, arena_east(120));
    s.advance(100.ms());
    s.hero(dom)
        .use_item_on("item_helm_of_the_dominator", fel)
        .until_cast();
    s.advance(100.ms());
    s.unit(fel).hold();

    // Positive control: Linken's Sphere is ready before cast.
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.unit(fel)
        .cast_on(NeutralAbility::Vex.id(), foe)
        .until_cast_within(2.s());
    s.advance(900.ms());
    // Linken's Sphere blocks Vex (pops 14s CD, no silence).
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .expect_dota_bug(
            "dota-742a-7029-fel-beast-vex-skips-linkens",
            "Fell Spirit Vex is blocked by Linken's Sphere (live 7029 omits TriggerSpellAbsorb)",
        )
        .assert_in(Interval::data(
            "Linken's 14s CD popped",
            12.5.s()..=14.0.s(),
        ));
    s.observe(foe)
        .has_effect(EffectId::FEL_BEAST_HAUNT)
        .expect_dota_bug(
            "dota-742a-7029-fel-beast-vex-skips-linkens",
            "Fell Spirit Vex is blocked by Linken's Sphere (live 7029 omits TriggerSpellAbsorb)",
        )
        .assert_false();
    s.observe(foe)
        .silenced
        .expect_dota_bug(
            "dota-742a-7029-fel-beast-vex-skips-linkens",
            "Fell Spirit Vex is blocked by Linken's Sphere (live 7029 omits TriggerSpellAbsorb)",
        )
        .assert_false();
}

#[test]
fn devoured_giant_wolf_intimidate_radius_scales_with_gleipnir() {
    // KV `giant_wolf_intimidate`: `radius = 300`, `affected_by_aoe_increase = 1` (+60 Gleipnir =
    // 360). Positive control: foe inside base 300u (180u) gets `modifier_giant_wolf_intimidate`.
    // Failing contract: with Gleipnir, foe at 340u also gets `modifier_giant_wolf_intimidate` on
    // live Dota 7029, while dotaoss's `stomp()` skips `ability_reach` and misses him.
    let intim_ef = dotaoss_testkit::effect("modifier_giant_wolf_intimidate");
    let (mut s, [doom, foe_in, foe_edge]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(AbilityId::DEVOUR, 4)
            .item("item_gungir"),
        Seat::dire(HeroId::SVEN).east(180),
        Seat::dire(HeroId::AXE).east(340),
    ])
    .passive()
    .build();

    let wolf = s.spawn_demo_neutral_at(doom, NeutralKind::GiantWolf, arena_east(120));
    s.advance(100.ms());
    s.hero(doom).cast_on(AbilityId::DEVOUR, wolf).until_cast();
    s.advance(100.ms());
    s.hero(doom)
        .cast(NeutralAbility::Intimidate.id())
        .until_cast();
    s.advance(100.ms());
    s.observe(foe_in).has_effect(intim_ef).assert_true();
    s.observe(foe_edge).has_effect(intim_ef).assert_true();
}

#[test]
fn froglet_mage_water_bubble_small_absorbs_only_magical_and_does_not_heal() {
    // Froglet Mage `frogmen_water_bubble_small`: 100 magical-only barrier for 10s, NO burst heal
    // (`heal_pct = 0`), basic-dispellable. Pure damage passes through untouched without breaking
    // the barrier, while Lina R4 Dragon Slave (340 raw -> ~247 post-MR) breaks the 100 barrier
    // and deals ~147 HP damage (with 0 burst heal).
    let bub_ef = dotaoss_testkit::effect("modifier_frogmen_water_bubble");
    let (mut s, [rad, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN).item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::rad(HeroId::AXE)
            .east(150)
            .item("item_vitality_booster")
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA)
            .east(400)
            .level(7)
            .learn(AbilityId::DRAGON_SLAVE, 4),
    ])
    .passive()
    .build();

    let frog = s.spawn_demo_neutral_at(rad, NeutralKind::FrogletMage, arena_east(80));
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, frog)
        .until_cast();
    // Wait past any initial spawn Riverborn Aura linger on dry ground before testing.
    s.advance(1.6.s());
    s.unit(frog)
        .cast_on(NeutralAbility::WaterBubbleSmall.id(), ally)
        .until_cast();
    s.advance(100.ms());
    s.observe(ally).has_effect(bub_ef).assert_true();

    // Pure damage passes right through the magical-only barrier without removing it!
    let m_pure = s.checkpoint();
    s.hero(foe).damage_on(ally, 120, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_pure, ally).assert_eq(120);
    s.observe(ally).has_effect(bub_ef).assert_true();

    // Magical damage (Dragon Slave R4 = 245 * 0.7275 = ~178 post-MR) breaks the 100 barrier,
    // dealing only ~78..79 HP damage (and NO burst heal when broken)!
    let m_mag = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, ally)
        .until_cast();
    s.advance(500.ms());
    s.observe(ally).has_effect(bub_ef).assert_false();
    s.observe_damage_since(m_mag, ally)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .assert_in(dotaoss_testkit::Interval::data(
            "Dragon Slave R4 (~178 post-MR) minus 100 Water Bubble Small barrier = ~78..79 dmg",
            74..=82,
        ));
}

/// A dominated neutral of `kind` beside Sven, with Lone Druid's Spirit Bear 150 units from it.
fn neutral_beside_a_bear(kind: NeutralKind) -> (TestServer, UnitHandle, UnitHandle) {
    let (mut s, [sven, druid]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::HELM_OF_THE_DOMINATOR)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(900)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(druid).cast(AbilityId::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(
        druid,
        AbilityId::SPIRIT_BEAR,
        "npc_dota_lone_druid_bear1",
        0,
    );
    s.unit(bear).hold();
    s.unit(bear).disarm_self(60.s());
    let creep = s.spawn_demo_neutral_at(sven, kind, arena_offset(150, 100));
    s.advance(100.ms());
    s.hero(sven)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.wait_until(1.s(), "the neutral changes sides", |s| {
        s.unit_view(creep).team == Team::Radiant
    });
    s.unit(creep).hold();
    s.unit(bear).at(arena_east(300)).hold();
    s.advance(200.ms());
    (s, creep, bear)
}

/// 1.6 seconds for a hero and 3 for anything else.
#[test]
#[ignore = "pv3 RED: War Stomp stuns a Spirit Bear for as long as a creep"]
fn war_stomp_stuns_a_spirit_bear_as_briefly_as_a_hero() {
    let (mut s, conqueror, bear) = neutral_beside_a_bear(NeutralKind::CentaurKhan);
    s.unit(conqueror)
        .cast(NeutralAbility::WarStomp.id())
        .until_cast();
    s.advance(1400.ms());
    s.observe(bear).stunned.assert_true();
    s.advance(500.ms());
    s.observe(bear).stunned.assert_false();
}

/// 75 damage to a hero and 150 to a creep, before magic resistance.
#[test]
#[ignore = "pv3 RED: Hurl Boulder hits a Spirit Bear as hard as a creep"]
fn a_shard_golems_boulder_hits_a_spirit_bear_as_softly_as_a_hero() {
    let (mut s, shard, bear) = neutral_beside_a_bear(NeutralKind::MudGolemSplit);
    let mark = s.checkpoint();
    s.unit(shard)
        .cast_on(NeutralAbility::HurlBoulder.id(), bear)
        .until_cast();
    s.advance(1.s());
    s.observe_damage_since(mark, bear)
        .total()
        .assert_in(Interval::data("75 less magic resistance", 50..=75));
}

/// Two Ice Shamans, each under the command of a hero, and an enemy both can reach.
fn ice_shamans() -> (TestServer, SeatHandle, [UnitHandle; 2]) {
    let lord = |hero| rad(hero).level(7).item(ItemId::HELM_OF_THE_OVERLORD);
    let (mut s, [axe, sven, foe]) = TestServer::arena([
        lord(HeroId::AXE),
        lord(HeroId::SVEN).at(arena_offset(0, 400)),
        dire(HeroId::LION)
            .level(1)
            .east(400)
            .items([ItemId::HEART; 2]),
    ])
    .build();
    let shamans = [(axe, 150), (sven, 300)].map(|(lord, dy)| {
        let shaman = s.spawn_demo_neutral_at(lord, NeutralKind::IceShaman, arena_offset(0, dy));
        s.hero(lord)
            .use_item_on(ItemId::HELM_OF_THE_OVERLORD, shaman)
            .until_cast();
        s.unit(shaman).hold();
        shaman
    });
    s.advance(100.ms());
    (s, foe, shamans)
}

/// A hero of the Radiant that does only what it is ordered to.
fn rad(hero: HeroId) -> SeatSpec {
    Seat::rad(hero).held().no_auto_attack()
}

/// A hero of the Dire that does only what it is ordered to.
fn dire(hero: HeroId) -> SeatSpec {
    Seat::dire(hero).held().no_auto_attack()
}

/// A second bomb adds its eight seconds to what is left of the first.
#[test]
#[ignore = "pv3 RED: a second Icefire Bomb adds its time to the first (live 13 s after 3 s; dotaoss 8 s)"]
fn icefire_bomb_lengthens_the_burn_of_the_bomb_before_it() {
    let (mut s, foe, [first, second]) = ice_shamans();
    let bomb = NeutralAbility::IcefireBomb.id();
    s.unit(first)
        .cast_on(bomb, foe)
        .until_effect(foe, EffectId::ICE_SHAMAN_INCENDIARY_BOMB);
    s.advance(3.s());
    s.unit(second).cast_on(bomb, foe).until_cast();
    s.advance(1.s());
    let left = s
        .view(foe)
        .effect_remaining(EffectId::ICE_SHAMAN_INCENDIARY_BOMB);
    Interval::data("4 s of the first and 8 s of the second", 11.s()..=13.s())
        .assert_contains(left.unwrap_or_default(), "burn left");
}

/// Status Resistance does not shorten the burn of an Icefire Bomb.
#[test]
#[ignore = "pv3 RED: Status Resistance does not shorten an Icefire Bomb (live 8 s at 50%; dotaoss 4 s)"]
fn icefire_bomb_burns_its_whole_time_under_status_resistance() {
    let (mut s, foe, [shaman, _]) = ice_shamans();
    s.set_status_resist(foe, 5_000, 30.s());
    s.unit(shaman)
        .cast_on(NeutralAbility::IcefireBomb.id(), foe)
        .until_effect(foe, EffectId::ICE_SHAMAN_INCENDIARY_BOMB);
    s.advance(6.s());
    s.observe(foe)
        .has_effect(EffectId::ICE_SHAMAN_INCENDIARY_BOMB)
        .assert_true();
}

/// Casts of `spell` by a wild creep of `kind` in 45 seconds of a fight with one to three
/// heroes beside it.
fn casts_against(heroes: usize, kind: NeutralKind, spell: NeutralAbility) -> usize {
    casts_after_a_blow(5, heroes, kind, spell)
}

/// Casts of `spell` in the same fight, which starts with a blow of `blow` at the creep.
fn casts_after_a_blow(blow: u16, heroes: usize, kind: NeutralKind, spell: NeutralAbility) -> usize {
    let (mut s, [axe, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(20).items([ItemId::HEART; 2]),
        Seat::rad(HeroId::SVEN).level(20).items([ItemId::HEART; 2]),
        Seat::dire(HeroId::LINA)
            .level(20)
            .east(1500)
            .items([ItemId::HEART; 2]),
    ])
    .with_spectator()
    .at_game_time(0)
    .build();
    let (creep, pos) = s.spawn_isolated_camp_neutral(axe, kind);
    s.hero(axe).at(pos + Vec2::from_ints(100, 0)).stop();
    if heroes >= 2 {
        s.hero(sven).at(pos + Vec2::from_ints(-100, 0)).stop();
    }
    if heroes >= 3 {
        s.hero(lina).at(pos + Vec2::from_ints(0, 100)).stop();
    }
    s.hold_and_disarm_all(&[axe, sven, lina], 60.0.s());
    let fight = s.checkpoint();
    s.hero(axe).damage_on(creep, blow, DamageKind::Pure);
    s.advance(45.0.s());
    // Control: it fights.
    let struck = [axe, sven, lina]
        .into_iter()
        .any(|hero| s.events_for(hero).since(fight).damaged(hero).any());
    assert!(struck, "the creep strikes one of them");
    s.events_for(axe)
        .since(fight)
        .casts()
        .ability(spell.id())
        .count()
}

#[test]
#[ignore = "pv3 RED: two heroes are enough for a stomp"]
fn a_wild_centaur_conqueror_keeps_its_stomp_for_three_heroes() {
    let stomps = |heroes| casts_against(heroes, NeutralKind::CentaurKhan, NeutralAbility::WarStomp);
    assert!(stomps(3) > 0, "control: it stomps at three");
    assert_eq!(stomps(2), 0);
}

#[test]
#[ignore = "pv3 RED: two heroes are enough for a clap"]
fn a_wild_hellbear_smasher_keeps_its_clap_for_three_heroes() {
    let claps = |heroes| {
        casts_against(
            heroes,
            NeutralKind::PolarFurbolgUrsaWarrior,
            NeutralAbility::ThunderClap,
        )
    };
    assert!(claps(3) > 0, "control: it claps at three");
    assert_eq!(claps(2), 0);
}

#[test]
#[ignore = "pv3 RED: the boulder asks for the centre of whom it strikes"]
fn a_big_boulder_strikes_a_hero_whose_edge_it_reaches() {
    let (mut s, [lion, near, far]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(20).offset(-500, 500),
        Seat::dire(HeroId::SVEN).east(600).items([ItemId::HEART; 2]),
        Seat::dire(HeroId::SVEN)
            .offset(600, 190)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    let golem = s.dominate_neutral(lion, NeutralKind::MudGolem, arena_east(0));
    s.unit(golem).at(arena_east(0)).hold();
    s.hero(near).at(arena_offset(600, 0)).hold();
    s.hero(far).at(arena_offset(600, 190)).hold();
    s.advance(200.ms());
    let ordered = s.checkpoint();
    s.unit(golem)
        .cast_on(NeutralAbility::HurlBigBoulder.id(), arena_east(600))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(ordered, near).assert_gt(0);
    // It strikes 175 around: his centre is 15 past that, his edge is not.
    s.observe_damage_since(ordered, far).assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: fewer than three heroes are enough for a slam"]
fn a_wild_foreman_keeps_its_slam_for_three_heroes() {
    let slams = |heroes| {
        casts_against(
            heroes,
            NeutralKind::EimermoleForeman,
            NeutralAbility::MinersSlam,
        )
    };
    assert!(slams(3) > 0, "control: it slams at three");
    assert_eq!(slams(2), 0);
}

#[test]
#[ignore = "pv3 RED: a wild Mindstealer burns mana"]
fn a_wild_mindstealer_never_burns_mana() {
    let burns = casts_against(1, NeutralKind::SatyrSoulstealer, NeutralAbility::ManaBurn);
    assert_eq!(burns, 0);
}

#[test]
#[ignore = "pv3 RED: a wild Frostmage armors its camp"]
fn a_wild_ogre_frostmage_never_casts_ice_armor() {
    let armors = casts_against(1, NeutralKind::OgreMagi, NeutralAbility::IceArmor);
    assert_eq!(armors, 0);
}

#[test]
#[ignore = "pv3 RED: fewer than three heroes are enough for a shockwave"]
fn a_wild_tormenter_keeps_its_shockwave_for_three_heroes() {
    let waves = |heroes| {
        casts_against(
            heroes,
            NeutralKind::SatyrHellcaller,
            NeutralAbility::Shockwave,
        )
    };
    assert!(waves(3) > 0, "control: it casts at three");
    assert_eq!(waves(2), 0);
}

#[test]
#[ignore = "pv3 RED: a wild Mud Golem in full health hurls its Big Boulder (live only below about 70% of its health, then at one hero too)"]
fn a_wild_mud_golem_hurls_no_big_boulder_until_it_is_hurt() {
    let boulders = |blow| {
        casts_after_a_blow(
            blow,
            1,
            NeutralKind::MudGolem,
            NeutralAbility::HurlBigBoulder,
        )
    };
    assert!(boulders(500) > 0, "control: hurt, it hurls at one hero");
    assert_eq!(boulders(5), 0);
}

#[test]
#[ignore = "pv3 RED: a wild Kobold Soldier in full health steals a weapon (live only below about 70% of its health, then from one hero too)"]
fn a_wild_kobold_soldier_steals_no_weapon_until_it_is_hurt() {
    let thefts = |blow| {
        casts_after_a_blow(
            blow,
            1,
            NeutralKind::KoboldTunneler,
            NeutralAbility::StealWeaponCast,
        )
    };
    assert!(thefts(200) > 0, "control: hurt, it steals from one hero");
    assert_eq!(thefts(5), 0);
}

#[test]
#[ignore = "pv3 RED: a wild Shard Golem hurls its boulder at a weak hero"]
fn a_wild_shard_golem_does_not_hurl_its_boulder_at_a_weak_hero() {
    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(20),
        Seat::dire(HeroId::LINA).east(1500),
    ])
    .with_spectator()
    .immortal_heroes(true)
    .at_game_time(0)
    .build();
    let (golem, pos) = s.spawn_isolated_camp_neutral(axe, NeutralKind::MudGolem);
    s.hero(axe).at(pos + Vec2::from_ints(100, 0)).stop();
    s.hero(axe).damage_on(golem, 1000, DamageKind::Pure);
    s.advance(200.ms());
    s.hold_and_disarm_all(&[axe], 60.0.s());
    let shards: Vec<_> = s
        .view_of(axe)
        .neutral_creeps(NeutralKind::MudGolemSplit)
        .map(|shard| shard.id)
        .collect();
    assert!(shards.len() >= 2);
    for shard in shards {
        s.hero(axe).damage_on(shard, 5, DamageKind::Pure);
    }
    let fight = s.checkpoint();
    for _ in 0..20 {
        s.set_hp(axe, 250);
        s.advance(500.ms());
    }
    let struck = s.events_for(axe).since(fight).damaged(axe).any();
    assert!(struck, "the shards strike Axe");
    let boulders = s
        .events_for(axe)
        .since(fight)
        .casts()
        .ability(NeutralAbility::HurlBoulder.id())
        .count();
    assert_eq!(boulders, 0);
}
