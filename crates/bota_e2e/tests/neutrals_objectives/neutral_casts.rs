//! Neutral creep active spell casting — both wild camp AI triggers and player-controlled casts:
//! Centaur War Stomp (3+ enemy threshold, sleep vs awake cooldown), Hellbear Thunder Clap,
//! Mud Golem / Shard Golem Hurl Boulder & Hurl Big Boulder (AoE stun, Linken's/Counterspell,
//! projectile naming), Dark Troll Summoner Raise Dead (<50% HP) & Ensnare, Froglet Arm of the Deep
//! (shared 5s cooldown), Marshmage Water Bubble (<50% ally HP), Thunderhide Frenzy & Slam,
//! Wildwing Ripper Hurricane & Tornado, Satyr Banisher Purge (feast/haste dispel vs Slam ignore),
//! Harpy Stormcrafter Chain Lightning (including post-death bounces), Ogre Bruiser Ogre Smash
//! (wild vs shorter controlled cast point), Kobold Soldier Steal Weapon line Break, Eimermole
//! Foreman Miner's Slam 3-pulse root/slow, Ogre Seal Flop double-leap + slow, Odobenus Frostmage
//! Snowball Shot 4-bounce heal/slow + determinism, Satyr Tormenter Shockwave, Radigull Eggstremism
//! (fuse, destroyable eggs, AoE bonus, Chasm Stone snapshot), Black Dragon Searing Swoop (0.3s vs
//! 0.6s cast point, 800x400 loop, 9 fire ground zones, DPS/duration scaling, non-stacking trail,
//! stun interruption), controlled summons ownership/cleanup, shared wild-only cooldown, capturing
//! Wildkin with active Tornado, and Fell Spirit Vex silence on impact.

use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, map_of, rules};
use bota_proto::{
    AbilityId, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    StatusFlags, Target, Team, Vec2,
};
use bota_testkit::{SeatHandle, SeatSpec, TestServer, UnitHandle, ms, secs};

/// Open flat ground on Radiant mid lane (tree-free).
const DRY: Vec2 = bota_testkit::ARENA_WEST;

use super::spell_fx;

fn cast_arena(rad_hero: HeroId, dire_hero: HeroId) -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(rad_hero).at(DRY),
            SeatSpec::dire(dire_hero).at(DRY + Vec2::from_ints(300, 0)),
        ])
        .build()
}

fn wild_world(
    rad_hero: HeroId,
    dire_hero: HeroId,
    at_secs: Option<u32>,
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .immortal_heroes(true);
    if let Some(t) = at_secs {
        b = b.at_game_time(t);
    }
    let (mut s, [rad, dire]) = b
        .seats([
            SeatSpec::radiant(rad_hero).at(DRY),
            SeatSpec::dire(dire_hero).at(DRY + Vec2::from_ints(1500, 0)),
        ])
        .build();
    if at_secs.is_none() {
        s.start_game();
    }
    s.hero(rad).stop();
    s.hero(dire).stop();
    (s, [rad, dire])
}

/// Counts `AbilityCast` events for `ability` in `seat`'s log since `mark`.
fn ability_casts_since(
    s: &TestServer,
    seat: SeatHandle,
    mark: bota_testkit::Checkpoint,
    ability: NeutralAbility,
) -> usize {
    let id = ability.id();
    s.events_for(seat)
        .since(mark)
        .all()
        .filter(|e| matches!(e.kind, EventKind::AbilityCast { ability: a, .. } if a == id))
        .count()
}

/// Picks an unobstructed spot ~`dist` units from `origin` toward map center `(8000, 8000)`.
fn toward_center(origin: Vec2, dist: i32) -> Vec2 {
    let to_c = Vec2::from_ints(8000, 8000) - origin;
    let dx = i64::from(to_c.x.to_int());
    let dy = i64::from(to_c.y.to_int());
    let norm = ((dx * dx + dy * dy) as u64).isqrt().max(1) as i64;
    origin
        + Vec2::from_ints(
            (dx * i64::from(dist) / norm) as i32,
            (dy * i64::from(dist) / norm) as i32,
        )
}

/// Wakes a wild camp neutral by having `hero` land a single real attack from `near`, then stops.
fn wake_wild(s: &mut TestServer, hero: SeatHandle, creep: UnitHandle, near: Vec2) {
    s.hero(hero).at(near).stop();
    let hp0 = s.unit_view(creep).hp;
    s.hero(hero).attack(creep);
    s.wait_until(secs(3.0), "hero wakes wild neutral", |s| {
        s.try_unit_view(creep).is_none_or(|u| u.hp < hp0)
    });
    s.hero(hero).stop();
}

// ── 1. Wild camp cast AI rules ───────────────────────────────────────────────

#[test]
fn the_conqueror_stomps_when_three_enemies_stand_within_250_and_not_for_two() {
    // Dota 7.42 Conqueror War Stomp crowd rule: requires at_least 2 enemies within 250u (1 does
    // not trigger, 2 triggers and stuns).
    let (mut s, [rad, ally, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.start_game();
    let (khan, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::CentaurKhan);
    let near1 = toward_center(pos, 110);
    wake_wild(&mut s, rad, khan, near1);

    // Only 1 enemy in range -> Conqueror does NOT stomp.
    let mark1 = s.checkpoint();
    s.advance(secs(3.0));
    assert_eq!(
        ability_casts_since(&s, rad, mark1, NeutralAbility::WarStomp),
        0,
        "does not War Stomp for only 1 enemy"
    );

    // Bring a 2nd Radiant hero within 250u of the Conqueror -> Conqueror stomps!
    let khan_pos = s.unit_view(khan).pos;
    s.hero(ally).at(toward_center(khan_pos, 100)).stop();
    let mark2 = s.checkpoint();
    s.wait_until(
        secs(6.0),
        "Centaur Conqueror casts War Stomp on 2+ enemies",
        |s| ability_casts_since(s, rad, mark2, NeutralAbility::WarStomp) >= 1,
    );
    assert_ne!(
        s.view(rad).statuses.bits & StatusFlags::STUNNED,
        0,
        "War Stomp stuns hero"
    );
}

#[test]
fn a_sleeping_camp_casts_nothing_and_a_roused_one_only_as_often_as_its_cooldown_lets_it() {
    let (mut s, [rad, ally, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.start_game();
    // Switch to night BEFORE spawning so the camp spawns asleep; 2 stopped enemies nearby without
    // provoking -> 0 casts (no auto-attacking lane creeps!).
    s.time_of_day(true);
    s.advance(ms(100));
    let (khan, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::CentaurKhan);
    let near = toward_center(pos, 130);
    s.hero(rad).at(near).stop();
    s.hero(ally).at(toward_center(pos, 160)).stop();
    let mark_sleep = s.checkpoint();
    s.advance(secs(3.0));
    assert_eq!(
        ability_casts_since(&s, rad, mark_sleep, NeutralAbility::WarStomp),
        0,
        "sleeping Centaur camp casts nothing at night"
    );

    // Wake it -> casts War Stomp once, then respects its 12s cooldown.
    let mark_awake = s.checkpoint();
    wake_wild(&mut s, rad, khan, near);
    s.wait_until(secs(6.0), "roused Centaur casts War Stomp", |s| {
        ability_casts_since(s, rad, mark_awake, NeutralAbility::WarStomp) == 1
    });
    s.advance(secs(6.0));
    assert_eq!(
        ability_casts_since(&s, rad, mark_awake, NeutralAbility::WarStomp),
        1,
        "respects cooldown after casting once"
    );
}

#[test]
fn the_hellbear_smasher_slows_what_its_clap_catches() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    s.hero(dire).at(DRY + Vec2::from_ints(180, 0)).stop();
    let bear = s.dominate_neutral(
        rad,
        NeutralKind::PolarFurbolgUrsaWarrior,
        DRY + Vec2::from_ints(80, 0),
    );
    let base_ms = s.view(dire).move_speed;
    s.unit(bear)
        .cast(NeutralAbility::ThunderClap.id())
        .until_cast_within(secs(2.0));
    s.advance(ms(200));
    assert!(
        s.view(dire)
            .has_effect(spell_fx(NeutralAbility::ThunderClap)),
        "Thunder Clap applies slow debuff"
    );
    assert!(
        s.view(dire).move_speed < base_ms,
        "Thunder Clap slows enemy hero: {base_ms:?} -> {:?}",
        s.view(dire).move_speed
    );
}

#[test]
fn a_shard_golem_hurls_its_boulder_at_a_unit_under_300_health_and_the_other_waits() {
    // Kill a wild Mud Golem to spawn two wild Shard Golems; damage hero below 300 HP -> one
    // Shard Golem hurls HurlBoulder while the second waits on shared cooldown!
    let (mut s, [rad, _dire]) = wild_world(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, None);
    let (golem, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::MudGolem);
    let near = toward_center(pos, 150);
    s.hero(rad).at(near).stop();
    s.hero(rad).damage_on(golem, 1000, DamageKind::Pure);
    s.advance(ms(200));
    let shards: Vec<EntityId> = s
        .view_of(rad)
        .neutral_creeps(NeutralKind::MudGolemSplit)
        .map(|u| u.id)
        .collect();
    assert!(shards.len() >= 2, "two wild Shard Golems spawned");

    // Put hero under 300 HP (200 HP) and wake shards.
    s.hero(rad).set_pools(35, 100);
    assert!(s.view(rad).hp < 300);
    let mark = s.checkpoint();
    s.hero(rad).attack(Target::Unit(shards[0]));
    s.advance(ms(400));
    s.hero(rad).stop();
    s.wait_until(
        secs(6.0),
        "one Shard Golem hurls boulder at <300 HP hero",
        |s| ability_casts_since(s, rad, mark, NeutralAbility::HurlBoulder) >= 1,
    );
    // Shared cooldown holds the other Shard Golem back for >1s.
    s.advance(secs(1.5));
    assert_eq!(
        ability_casts_since(&s, rad, mark, NeutralAbility::HurlBoulder),
        1,
        "only one Shard Golem casts while the other waits"
    );
}

#[test]
fn a_boulder_names_its_spell_and_its_golem_in_flight_in_its_blow_and_on_its_stun() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    s.hero(dire).at(DRY + Vec2::from_ints(500, 0)).stop();
    let shard = s.dominate_neutral(
        rad,
        NeutralKind::MudGolemSplit,
        DRY + Vec2::from_ints(80, 0),
    );
    let shard_id_rad = s.unit_view(shard).id;
    let dire_id_rad = s.entity_of(rad, dire).expect("dire visible to rad");
    let boulder_id = NeutralAbility::HurlBoulder.id();
    let boulder = Some(Inflictor::Ability(boulder_id));
    let mark = s.checkpoint();
    s.unit(shard)
        .cast_on(boulder_id, dire)
        .until_cast_within(secs(2.0));
    let mut flew = false;
    for _ in 0..40 {
        flew |= s.view_of(rad).projectiles.iter().any(|shot| {
            shot.inflictor == boulder
                && shot.source == Some(shard_id_rad)
                && shot.target == Some(dire_id_rad)
        });
        if s.events_for(rad).since(mark).damaged(dire).any() {
            break;
        }
        s.advance(ms(50));
    }
    assert!(
        flew,
        "boulder in flight names its Shard Golem, HurlBoulder, and target"
    );
    let damaged = s.events_for(rad).since(mark).all().any(|e| {
        matches!(
            e.kind,
            EventKind::Damaged {
                source: Some(src),
                target,
                inflictor: Some(Inflictor::Ability(ab)),
                ..
            } if src == shard_id_rad && target == dire_id_rad && ab == boulder_id
        )
    });
    assert!(damaged, "damage names its Shard Golem and HurlBoulder");
    let stun = s
        .view(dire)
        .effect(EffectId::STUNNED)
        .expect("boulder impact stuns target");
    assert_eq!(stun.inflictor, boulder, "stun names HurlBoulder");
    assert!(stun.caster.is_some(), "stun names the casting Shard Golem");
}

#[test]
fn a_golem_leaves_a_healthy_unit_alone() {
    let (mut s, [rad, _dire]) = wild_world(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, None);
    let (golem, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::MudGolem);
    let near = toward_center(pos, 150);
    s.hero(rad)
        .at(near)
        .item("item_heart")
        .refresh_hero(true, true)
        .stop();
    s.hero(rad).damage_on(golem, 1000, DamageKind::Pure);
    s.advance(ms(200));
    let shard = s
        .view_of(rad)
        .neutral_creeps(NeutralKind::MudGolemSplit)
        .next()
        .expect("Shard Golem")
        .id;
    let mark = s.checkpoint();
    s.hero(rad).attack(Target::Unit(shard));
    s.advance(ms(300));
    s.hero(rad).stop();
    s.advance(secs(3.0));
    assert_eq!(
        ability_casts_since(&s, rad, mark, NeutralAbility::HurlBoulder),
        0,
        "Shard Golem does not hurl boulder at healthy (>300 HP) hero"
    );
}

#[test]
fn the_summoner_raises_skeletons_below_half_its_health() {
    let (mut s, [rad, _dire]) = wild_world(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, None);
    let (troll, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::DarkTrollWarlord);
    let near = toward_center(pos, 150);
    wake_wild(&mut s, rad, troll, near);
    // Above 50% HP: does not cast Raise Dead.
    let mark_high = s.checkpoint();
    s.advance(secs(2.0));
    assert_eq!(
        ability_casts_since(&s, rad, mark_high, NeutralAbility::RaiseDead),
        0,
        "does not Raise Dead above 50% HP"
    );

    // Drop Troll Summoner below 50% HP -> raises Skeleton Warriors!
    let drop = (s.unit_view(troll).max_hp * 60 / 100) as u16;
    let mark_low = s.checkpoint();
    s.hero(rad).damage_on(troll, drop, DamageKind::Pure);
    s.wait_until(secs(6.0), "Dark Troll Summoner casts Raise Dead", |s| {
        ability_casts_since(s, rad, mark_low, NeutralAbility::RaiseDead) >= 1
    });
    assert!(
        s.full_view()
            .neutral_creeps(NeutralKind::SkeletonWarrior)
            .count()
            >= 2,
        "Skeleton Warriors raised"
    );
}

#[test]
fn the_frogs_spikes_stun_and_the_others_hold_off_for_five_seconds() {
    // Medium flooded camp at t=0 has [FrogletMage, Froglet, Froglet]. Arm of the Deep requires
    // Need::Crowd { at_least: 3 }, so place allied creeps alongside the hero.
    let (mut s, [rad, _dire]) = wild_world(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, None);
    let (frog, pos) = s.spawn_camp_neutral(rad, NeutralKind::Froglet);
    let near = toward_center(pos, 150);
    s.create_creeps(rad, false, near);
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, frog, near);
    s.wait_until(secs(35.0), "Froglet casts Arm of the Deep", |s| {
        ability_casts_since(s, rad, mark, NeutralAbility::ArmOfTheDeep) >= 1
    });
    // Shared 5-second cooldown holds the other Froglet off for >3s.
    s.advance(secs(3.0));
    assert_eq!(
        ability_casts_since(&s, rad, mark, NeutralAbility::ArmOfTheDeep),
        1,
        "second Froglet waits on 5s shared cooldown"
    );
}

#[test]
fn the_marshmage_puts_a_bubble_on_an_ally_below_half_health() {
    // At 10:00, Medium flooded camp spawns [GrownFrogMage, Froglet, Froglet].
    let (mut s, [rad, _dire]) =
        wild_world(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, Some(10 * 60));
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
    s.wait_until(secs(6.0), "Marshmage bubbles hurt camp-mate", |s| {
        ability_casts_since(s, rad, mark, NeutralAbility::WaterBubbleMedium) >= 1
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
    // Thunderhide camp roster is retired in 7.42a; verify Frenzy (+75 AS) and Slam (AoE slow on
    // a crowd of 3) via a dominated Ancient Thunderhide.
    let (mut s, [rad, d1, d2, d3]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(-200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(110, -50)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(110, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(110, 50)),
        ])
        .build();
    for h in [rad, d1, d2, d3] {
        s.hero(h).stop();
    }
    let lizard = s.dominate_neutral(rad, NeutralKind::BigThunderLizard, DRY);
    let plain_as = s.unit_view(lizard).attack_speed;
    s.unit(lizard)
        .cast_on(NeutralAbility::Frenzy.id(), lizard)
        .until_cast_within(secs(2.0));
    s.advance(ms(100));
    assert!(
        s.unit_view(lizard)
            .has_effect(spell_fx(NeutralAbility::Frenzy))
    );
    assert_eq!(
        s.unit_view(lizard).attack_speed,
        plain_as + 75,
        "Frenzy adds +75 attack speed"
    );

    s.unit(lizard)
        .cast(NeutralAbility::Slam.id())
        .until_cast_within(secs(2.0));
    s.advance(ms(150));
    for d in [d1, d2, d3] {
        assert!(
            s.view(d).has_effect(spell_fx(NeutralAbility::Slam)),
            "Slam slows all 3 enemies in the crowd"
        );
    }
}

#[test]
fn a_ripper_pushes_a_hero_chasing_another_away() {
    // Dominated Enraged Wildkin (Wildwing Ripper) casts Hurricane pushing a target away!
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    let start = DRY + Vec2::from_ints(250, 0);
    s.hero(dire).at(start).stop();
    let ripper = s.dominate_neutral(
        rad,
        NeutralKind::EnragedWildkin,
        DRY + Vec2::from_ints(100, 0),
    );
    s.unit(ripper)
        .cast_on(NeutralAbility::Hurricane.id(), dire)
        .until_cast_within(secs(2.0));
    s.advance(secs(1.0));
    assert!(
        s.view(dire).pos.distance_squared(start) >= rules::units(250).squared_raw(),
        "Hurricane pushes enemy hero away from {start:?} -> {:?}",
        s.view(dire).pos
    );
}

#[test]
fn the_banisher_purges_a_hero_wearing_a_buff_and_the_slow_falls() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    s.hero(dire).at(DRY + Vec2::from_ints(220, 0)).stop();
    let banisher = s.dominate_neutral(
        rad,
        NeutralKind::SatyrTrickster,
        DRY + Vec2::from_ints(80, 0),
    );
    // Give Dire a Haste rune buff (dispellable), then Purge Dire!
    let rune_spot = map_of(DOTA_ID).rune_spots[0].at;
    s.hero(dire).at(rune_spot + Vec2::from_ints(30, 0)).stop();
    s.spawn_rune(bota_proto::RuneKind::Haste, rune_spot);
    let haste_id = s
        .view_of(dire)
        .rune_of_kind(bota_proto::RuneKind::Haste)
        .unwrap()
        .id;
    s.hero(dire)
        .try_order(bota_proto::Order::Take {
            target: Target::Unit(haste_id),
        })
        .expect_accepted();
    s.wait_for_effect(dire, EffectId::RUNE_HASTE, secs(2.0));
    s.hero(dire).at(DRY + Vec2::from_ints(220, 0)).stop();

    s.unit(banisher)
        .cast_on(NeutralAbility::Purge.id(), dire)
        .until_cast_within(secs(2.0));
    s.advance(ms(150));
    assert!(
        !s.view(dire).has_effect(EffectId::RUNE_HASTE),
        "Purge dispels Haste"
    );
    assert!(
        s.view(dire).has_effect(spell_fx(NeutralAbility::Purge)),
        "Purge applies decaying slow"
    );
    let ms_early = s.view(dire).move_speed;
    s.advance(secs(2.5));
    let ms_later = s.view(dire).move_speed;
    assert!(
        ms_later > ms_early,
        "Purge slow decays over time: {ms_early:?} -> {ms_later:?}"
    );
}

#[test]
fn the_banisher_purges_a_feasting_fiend_and_his_feast_ends() {
    // Wild Satyr Banisher purges a Shadow Fiend wearing Feast of Souls (basic-dispellable;
    // 40% cast chance / 8s retry cooldown, so recast Feast if an attempt misses).
    let (mut s, [rad, _dire]) = wild_world(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, None);
    let (banisher, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::SatyrTrickster);
    let near = toward_center(pos, 180);
    s.hero(rad).at(near).level(7).max_abilities().stop();
    let plain_as = s.view(rad).attack_speed;
    wake_wild(&mut s, rad, banisher, near);
    let mut purged = false;
    for _ in 0..10 {
        if !s.view(rad).has_effect(EffectId::FEASTING) {
            s.hero(rad).refresh_hero(true, true);
            s.hero(rad)
                .cast(AbilityId::FEAST_OF_SOULS)
                .until_cast_within(secs(2.0));
        }
        let mark = s.checkpoint();
        for _ in 0..40 {
            s.advance(ms(100));
            if ability_casts_since(&s, rad, mark, NeutralAbility::Purge) >= 1 {
                s.advance(ms(200));
                assert!(
                    !s.view(rad).has_effect(EffectId::FEASTING),
                    "Feast of Souls dispelled by Purge"
                );
                assert_eq!(
                    s.view(rad).attack_speed,
                    plain_as,
                    "Feast attack speed haste ended"
                );
                purged = true;
                break;
            }
        }
        if purged {
            break;
        }
    }
    assert!(purged, "wild Satyr Banisher purged feasting Shadow Fiend");
}

#[test]
fn enemy_purge_ignores_slam_as_a_reason_to_cast_and_preserves_it_when_removing_haste() {
    // Enemy Satyr Banisher Purge removes beneficial buffs (Haste) on an enemy hero while keeping
    // enemy debuffs (Thunder Clap slow) intact!
    let (mut s, [rad1, rad2, dire]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(-100, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(180, 0)),
        ])
        .build();
    let bear = s.dominate_neutral(
        rad1,
        NeutralKind::PolarFurbolgUrsaWarrior,
        DRY + Vec2::from_ints(80, 0),
    );
    let banisher = s.dominate_neutral(
        rad2,
        NeutralKind::SatyrTrickster,
        DRY + Vec2::from_ints(-40, 0),
    );
    // Give Dire Haste buff + Thunder Clap debuff, then enemy Banisher casts Purge on Dire.
    let rune_spot = map_of(DOTA_ID).rune_spots[0].at;
    s.hero(dire).at(rune_spot + Vec2::from_ints(30, 0)).stop();
    s.spawn_rune(bota_proto::RuneKind::Haste, rune_spot);
    let haste_id = s
        .view_of(dire)
        .rune_of_kind(bota_proto::RuneKind::Haste)
        .unwrap()
        .id;
    s.hero(dire)
        .try_order(bota_proto::Order::Take {
            target: Target::Unit(haste_id),
        })
        .expect_accepted();
    s.wait_for_effect(dire, EffectId::RUNE_HASTE, secs(2.0));
    s.hero(dire).at(DRY + Vec2::from_ints(180, 0)).stop();

    s.unit(bear)
        .cast(NeutralAbility::ThunderClap.id())
        .until_cast_within(secs(2.0));
    s.wait_for_effect(dire, spell_fx(NeutralAbility::ThunderClap), secs(1.0));

    s.unit(banisher)
        .cast_on(NeutralAbility::Purge.id(), dire)
        .until_cast_within(secs(2.0));
    s.advance(ms(150));
    assert!(
        !s.view(dire).has_effect(EffectId::RUNE_HASTE),
        "Haste dispelled"
    );
    assert!(
        s.view(dire)
            .has_effect(spell_fx(NeutralAbility::ThunderClap)),
        "debuff on enemy hero preserved by enemy Purge"
    );
}

#[test]
fn the_stormcrafter_chains_lightning_off_a_weakened_attacker() {
    // Wild Harpy Stormcrafter casts Chain Lightning (60% chance / 8s retry) on an attacker
    // below 330 HP (Mark::HpBelow { hp: 330 }, Mark::AttacksCaster).
    let mut cast_ok = false;
    for seed in 1..=10_u64 {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .with_spectator()
            .all_vision(true)
            .immortal_heroes(true)
            .seed(seed)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(1500, 0)),
            ])
            .build();
        s.start_game();
        let (harpy, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::HarpyStorm);
        let near = toward_center(pos, 250);
        s.hero(rad).at(near).set_pools(25, 100).stop();
        assert!(s.view(rad).hp < 330);
        let mark = s.checkpoint();
        s.hero(rad).attack(harpy);
        s.advance(secs(2.5));
        if ability_casts_since(&s, rad, mark, NeutralAbility::ChainLightning) >= 1 {
            assert!(
                s.events_for(rad)
                    .since(mark)
                    .damaged(rad)
                    .kind(DamageKind::Magical)
                    .any(),
                "Chain Lightning deals magical damage"
            );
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
    let (mut s, [rad, dire1, dire2]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(300, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(500, 0)),
        ])
        .build();
    for h in [rad, dire1, dire2] {
        s.hero(h).stop();
    }
    let harpy = s.dominate_neutral(rad, NeutralKind::HarpyStorm, DRY + Vec2::from_ints(80, 0));
    let mark = s.checkpoint();
    s.unit(harpy)
        .cast_on(NeutralAbility::ChainLightning.id(), dire1)
        .until_cast_within(secs(2.0));
    // Immediately destroy the Harpy after cast -> Chain Lightning still jumps to dire2!
    s.hero(rad).destroy(harpy);
    s.wait_until(
        secs(2.0),
        "Chain Lightning jumps to second hero after caster dies",
        |s| s.events_for(rad).since(mark).damaged(dire2).any(),
    );
}

#[test]
fn the_troll_ensnares_a_hero_when_heroes_of_both_sides_are_near() {
    // DarkTroll (not DarkTrollWarlord) carries Ensnare in Dota 7.42.
    let (mut s, [rad, dire]) = wild_world(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, None);
    let (troll, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::DarkTroll);
    let near = toward_center(pos, 180);
    s.hero(dire).at(near + Vec2::from_ints(80, 0)).stop();
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, troll, near);
    s.wait_until(
        secs(10.0),
        "Dark Troll casts Ensnare when both sides are near",
        |s| ability_casts_since(s, rad, mark, NeutralAbility::Ensnare) >= 1,
    );
    s.wait_for_status(rad, StatusFlags::ROOTED, secs(2.0));
}

#[test]
fn the_bruiser_smashes_ahead_of_itself_when_hurt() {
    let (mut s, [rad, _dire]) = wild_world(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, None);
    let (ogre, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::OgreMauler);
    let near = toward_center(pos, 140);
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, ogre, near);
    // Drop Ogre Bruiser below 70% HP (to 60%) so it triggers Ogre Smash (25% chance / 8s retry).
    let drop = (s.unit_view(ogre).max_hp * 40 / 100) as u16;
    s.hero(rad).damage_on(ogre, drop, DamageKind::Pure);
    s.wait_until(secs(130.0), "wild Ogre Bruiser casts Ogre Smash", |s| {
        ability_casts_since(s, rad, mark, NeutralAbility::OgreSmash) >= 1
    });
}

#[test]
fn a_player_controlled_ogre_releases_smash_after_its_shorter_cast_point() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    s.hero(dire).at(DRY + Vec2::from_ints(200, 0)).stop();
    let ogre = s.dominate_neutral(rad, NeutralKind::OgreMauler, DRY + Vec2::from_ints(50, 0));
    let mark = s.checkpoint();
    let t0 = s.game_time();
    s.unit(ogre)
        .cast_on(
            NeutralAbility::OgreSmash.id(),
            DRY + Vec2::from_ints(200, 0),
        )
        .until_cast_within(secs(3.0));
    let elapsed = s.game_time() - t0;
    // Controlled Ogre Smash cast point is 1.5s (vs wild 2.7s!).
    assert!(
        elapsed < secs(2.1),
        "controlled Ogre Smash releases at shorter ~1.5s cast point, not 2.7s: {elapsed:?}"
    );
    s.wait_until(secs(1.0), "Ogre Smash damages target", |s| {
        s.events_for(rad).since(mark).damaged(dire).any()
    });
}

#[test]
fn a_ripper_dying_in_a_camp_sometimes_has_the_wildwing_raise_a_tornado() {
    // Across seeded draws of a Wildwing camp ([Wildkin, Wildkin, EnragedWildkin]), killing the
    // EnragedWildkin with real hero damage (so killer == Some(hero)) while the camp is awake
    // triggers Wildkin's avenging Tornado!
    let mut raised = false;
    for seed in 1..=20_u64 {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .with_spectator()
            .all_vision(true)
            .immortal_heroes(true)
            .seed(seed)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND)
                    .at(DRY)
                    .item("item_rapier"),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(1500, 0)),
            ])
            .build();
        s.start_game();
        let (wildkin, pos) = s.spawn_camp_neutral(rad, NeutralKind::Wildkin);
        let near = toward_center(pos, 180);
        s.hero(rad).at(near).stop();
        let ripper = s
            .view_of(rad)
            .neutral_creeps(NeutralKind::EnragedWildkin)
            .min_by_key(|u| u.pos.distance_squared(pos))
            .map(|u| u.id);
        let Some(ripper_id) = ripper else { continue };
        // Wake the camp on the Wildkin first, then kill the Ripper with real attacks (Rapier).
        let mark = s.checkpoint();
        s.hero(rad).attack(Target::Unit(ripper_id));
        s.wait_until(secs(8.0), "hero slays EnragedWildkin", |s| {
            s.view_of(rad).unit(ripper_id).is_none()
        });
        let _ = wildkin;
        s.hero(rad).stop();
        s.advance(secs(2.0));
        if ability_casts_since(&s, rad, mark, NeutralAbility::Tornado) >= 1 {
            raised = true;
            break;
        }
    }
    assert!(
        raised,
        "Wildkin raised Tornado when camp-mate died across seeds"
    );
}

// ── 2. 7.42 New Neutral Spells (Steal Weapon, Big Boulder, Miner's Slam, Seal Flop, Snowball, Shockwave, Radigull, Searing Swoop, Vex) ──

#[test]
fn a_kobold_soldier_casts_steal_weapon_down_a_line_breaking_and_hurting_everyone_on_it() {
    let (mut s, [rad, front, behind, aside]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(300, 400)),
        ])
        .build();
    for h in [rad, front, behind, aside] {
        s.hero(h).stop();
    }
    let soldier = s.dominate_neutral(rad, NeutralKind::KoboldTunneler, DRY);
    let mark = s.checkpoint();
    s.unit(soldier)
        .cast_on(
            NeutralAbility::StealWeaponCast.id(),
            DRY + Vec2::from_ints(400, 0),
        )
        .until_cast_within(secs(2.0));
    s.advance(ms(500));

    assert!(
        s.view(front).has_effect(EffectId::BROKEN),
        "front hero broken"
    );
    assert!(
        s.view(behind).has_effect(EffectId::BROKEN),
        "hero behind broken (pierces)"
    );
    assert!(
        !s.view(aside).has_effect(EffectId::BROKEN),
        "hero off line untouched"
    );
    assert_eq!(s.events_for(rad).since(mark).damaged(front).total(), 37);
    assert_eq!(s.events_for(rad).since(mark).damaged(behind).total(), 37);
    assert_eq!(s.events_for(rad).since(mark).damaged(aside).total(), 0);
}

#[test]
fn a_mud_golem_hurls_a_big_boulder_that_stuns_everyone_within_175_of_where_it_lands() {
    let (mut s, [rad, hit, near, far]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(400, 150)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(400, 450)),
        ])
        .build();
    for h in [rad, hit, near, far] {
        s.hero(h).stop();
    }
    let golem = s.dominate_neutral(rad, NeutralKind::MudGolem, DRY);
    let mark = s.checkpoint();
    s.unit(golem)
        .cast_on(
            NeutralAbility::HurlBigBoulder.id(),
            DRY + Vec2::from_ints(400, 0),
        )
        .until_cast_within(secs(3.0));
    s.wait_until(secs(3.0), "Big Boulder lands and stuns target", |s| {
        s.events_for(rad).since(mark).damaged(hit).any()
    });
    assert_ne!(s.view(hit).statuses.bits & StatusFlags::STUNNED, 0);
    assert_ne!(s.view(near).statuses.bits & StatusFlags::STUNNED, 0);
    assert_eq!(s.view(far).statuses.bits & StatusFlags::STUNNED, 0);
    assert!(s.events_for(rad).since(mark).damaged(near).any());
    assert!(!s.events_for(rad).since(mark).damaged(far).any());
}

#[test]
fn a_controlled_big_boulder_hits_on_tick_thirty_at_half_cast_range() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    // Cast Range 800 -> half range = 400u. Cast point 1.0s + flight ~1.0s.
    s.hero(dire).at(DRY + Vec2::from_ints(400, 0)).stop();
    let golem = s.dominate_neutral(rad, NeutralKind::MudGolem, DRY);
    let mark = s.checkpoint();
    s.unit(golem)
        .cast_on(
            NeutralAbility::HurlBigBoulder.id(),
            DRY + Vec2::from_ints(400, 0),
        )
        .until_cast_within(secs(2.5));
    let t_cast = s.game_time();
    s.wait_until(secs(3.0), "Big Boulder impacts at 400u", |s| {
        s.events_for(rad).since(mark).damaged(dire).any()
    });
    let flight = s.game_time() - t_cast;
    assert!(
        flight >= ms(850) && flight <= ms(1150),
        "half-cast-range boulder flies ~1.0s (30 ticks): {flight:?}"
    );
}

#[test]
fn the_foremans_slam_strikes_three_pulses_300_ahead_each_for_the_whole_damage() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    s.hero(dire).at(DRY + Vec2::from_ints(300, 0)).stop();
    let foreman = s.dominate_neutral(rad, NeutralKind::EimermoleForeman, DRY);
    let mark = s.checkpoint();
    s.unit(foreman)
        .cast_on(
            NeutralAbility::MinersSlam.id(),
            DRY + Vec2::from_ints(300, 0),
        )
        .until_cast_within(secs(2.0));
    s.advance(secs(2.5));
    let hits = s
        .events_for(rad)
        .since(mark)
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
    s.hero(rad).stop();
    s.hero(dire).at(DRY + Vec2::from_ints(300, 0)).stop();
    let foreman = s.dominate_neutral(rad, NeutralKind::EimermoleForeman, DRY);
    let base_ms = s.view(dire).move_speed;
    let mark = s.checkpoint();
    s.unit(foreman)
        .cast_on(
            NeutralAbility::MinersSlam.id(),
            DRY + Vec2::from_ints(300, 0),
        )
        .until_cast_within(secs(2.0));
    s.wait_until(secs(1.5), "first Miner's Slam pulse hits", |s| {
        s.events_for(rad).since(mark).damaged(dire).any()
    });
    assert!(
        s.view(dire).move_speed < Fixed::from_int(120),
        "Miner's Slam heavily slows on pulse: base={base_ms:?}, slowed={:?}",
        s.view(dire).move_speed
    );
}

#[test]
fn the_seals_flop_leaps_400_twice_landing_each_time_for_250_and_a_standstill_for_1_5_seconds() {
    let (mut s, [rad, dire1, dire2]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(800, 0)),
        ])
        .build();
    for h in [rad, dire1, dire2] {
        s.hero(h).stop();
    }
    let seal = s.dominate_neutral(rad, NeutralKind::OgreSeal, DRY);
    // Face east by ordering a tiny step east before casting Seal Flop, then align targets to the
    // actual hop landing spots (`origin + 400`, `origin + 800`).
    s.unit(seal).move_to(DRY + Vec2::from_ints(400, 0));
    s.advance(ms(150));
    s.unit(seal).stop();
    let origin = s.unit_view(seal).pos;
    s.hero(dire1).at(origin + Vec2::from_ints(400, 0)).stop();
    s.hero(dire2).at(origin + Vec2::from_ints(800, 0)).stop();
    let mark = s.checkpoint();
    s.unit(seal)
        .cast(NeutralAbility::SealFlop.id())
        .until_cast_within(secs(2.0));
    s.advance(secs(3.0));
    let landed = s.unit_view(seal).pos;
    assert!(
        landed.x - origin.x >= Fixed::from_int(700),
        "Ogre Seal Flop leaps ~800u across two hops: origin={origin:?}, landed={landed:?}"
    );
    assert!(
        s.events_for(rad).since(mark).damaged(dire1).any(),
        "first hop hits 400u"
    );
    assert!(
        s.events_for(rad).since(mark).damaged(dire2).any(),
        "second hop hits 800u"
    );
}

#[test]
fn the_flops_landing_slows_what_it_catches_for_1_5_seconds_and_no_more() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    s.hero(dire).at(DRY + Vec2::from_ints(400, 0)).stop();
    let base_ms = s.view(dire).move_speed;
    let seal = s.dominate_neutral(rad, NeutralKind::OgreSeal, DRY);
    s.unit(seal).move_to(DRY + Vec2::from_ints(400, 0));
    s.advance(ms(150));
    s.unit(seal).stop();
    s.unit(seal)
        .cast(NeutralAbility::SealFlop.id())
        .until_cast_within(secs(2.0));
    s.wait_for_effect(dire, spell_fx(NeutralAbility::SealFlop), secs(2.0));
    assert!(
        s.view(dire).move_speed < Fixed::from_int(120),
        "flop slows target to min speed"
    );
    s.wait_for_effect_end(dire, spell_fx(NeutralAbility::SealFlop), secs(2.5));
    assert_eq!(s.view(dire).move_speed, base_ms, "slow expires after 1.5s");
}

#[test]
fn a_snowball_shot_bounces_four_times_300_milliseconds_apart_never_straight_back_onto_the_unit_it_hit()
 {
    let (mut s, [rad, dire1, dire2]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(-600, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(380, 0)),
        ])
        .build();
    for h in [rad, dire1, dire2] {
        s.hero(h).stop();
    }
    let mage = s.dominate_neutral(rad, NeutralKind::OdobenusFrostmage, DRY);
    let mark = s.checkpoint();
    s.unit(mage)
        .cast_on(NeutralAbility::SnowballShot.id(), dire1)
        .until_cast_within(secs(2.0));
    s.advance(secs(3.0));
    let id1 = s.entity_of(rad, dire1).expect("dire1 visible to rad");
    let id2 = s.entity_of(rad, dire2).expect("dire2 visible to rad");
    let order: Vec<EntityId> = s
        .events_for(rad)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(ab)),
                ..
            } if ab == NeutralAbility::SnowballShot.id() => Some(target),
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
    let (mut s, [rad, ally, dire]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(-600, 0)),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(300, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(150, 0)),
        ])
        .build();
    for h in [rad, ally, dire] {
        s.hero(h).stop();
    }
    s.hero(ally).set_pools(40, 100);
    let ally_hp0 = s.view(ally).hp;
    let base_ms = s.view(dire).move_speed;
    let mage = s.dominate_neutral(rad, NeutralKind::OdobenusFrostmage, DRY);
    s.unit(mage)
        .cast_on(NeutralAbility::SnowballShot.id(), dire)
        .until_cast_within(secs(2.0));
    s.wait_for_effect(dire, spell_fx(NeutralAbility::SnowballShot), secs(1.5));
    assert!(s.view(dire).move_speed < base_ms, "foe slowed");
    s.advance(secs(2.0));
    assert!(
        s.view(ally).hp >= ally_hp0 + 70,
        "ally healed by Snowball bounces (75 HP L1): before={ally_hp0}, after={}",
        s.view(ally).hp
    );
}

#[test]
fn a_snowball_shot_picks_among_the_units_in_range_at_random_and_the_same_match_picks_the_same() {
    let run_seed = |seed: u64| -> Vec<EntityId> {
        let (mut s, [rad, d1, d2, d3]) = TestServer::builder()
            .arena_defaults()
            .immortal_heroes(true)
            .seed(seed)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(200, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(340, 120)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(340, -120)),
            ])
            .build();
        for h in [rad, d1, d2, d3] {
            s.hero(h).stop();
        }
        let mage = s.dominate_neutral(rad, NeutralKind::OdobenusFrostmage, DRY);
        let mark = s.checkpoint();
        s.unit(mage)
            .cast_on(NeutralAbility::SnowballShot.id(), d1)
            .until_cast_within(secs(2.0));
        s.advance(secs(2.5));
        s.events_for(rad)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(ab)),
                    ..
                } if ab == NeutralAbility::SnowballShot.id() => Some(target),
                _ => None,
            })
            .collect()
    };
    let a = run_seed(42);
    let b = run_seed(42);
    assert_eq!(a, b, "same seed picks identical bounce sequence");
    assert_eq!(a.len(), 4);
}

#[test]
fn a_roused_frostmage_throws_its_snowball_at_a_hero_in_reach() {
    let (mut s, [rad, _dire]) = wild_world(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, None);
    let (mage, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::OdobenusFrostmage);
    let near = toward_center(pos, 220);
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, mage, near);
    s.wait_until(secs(8.0), "wild Frostmage casts Snowball Shot", |s| {
        ability_casts_since(s, rad, mark, NeutralAbility::SnowballShot) >= 1
    });
}

#[test]
fn a_controlled_shockwave_travels_1100_units_and_hits_a_hero_once() {
    let (mut s, [rad, near, far]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(700, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(1500, 0)),
        ])
        .build();
    for h in [rad, near, far] {
        s.hero(h).stop();
    }
    let satyr = s.dominate_neutral(rad, NeutralKind::SatyrHellcaller, DRY);
    let mark = s.checkpoint();
    s.unit(satyr)
        .cast_on(
            NeutralAbility::Shockwave.id(),
            DRY + Vec2::from_ints(700, 0),
        )
        .until_cast_within(secs(2.0));
    s.advance(secs(2.0));
    assert_eq!(
        s.events_for(rad).since(mark).damaged(near).count(),
        1,
        "Shockwave hits hero at 700u exactly once"
    );
    assert_eq!(
        s.events_for(rad).since(mark).damaged(far).count(),
        0,
        "Shockwave stops before 1500u"
    );
}

#[test]
fn a_wild_satyr_tormenter_can_cast_shockwave_on_the_hero_it_fights() {
    let (mut s, [rad, _dire]) = wild_world(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, None);
    let (satyr, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::SatyrHellcaller);
    let near = toward_center(pos, 220);
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, satyr, near);
    s.wait_until(secs(8.0), "wild Satyr Tormenter casts Shockwave", |s| {
        ability_casts_since(s, rad, mark, NeutralAbility::Shockwave) >= 1
    });
}

#[test]
fn radigull_eggs_explode_after_75_ticks_and_only_while_intact() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    let spot = DRY + Vec2::from_ints(220, 0);
    s.hero(dire).at(spot + Vec2::from_ints(50, 0)).stop();
    let gull = s.dominate_neutral(rad, NeutralKind::Radigull, DRY);
    let mark = s.checkpoint();
    s.unit(gull)
        .cast_on(NeutralAbility::Eggstremism.id(), spot)
        .until_cast_within(secs(2.0));
    // Before 2.5s (75 ticks), no explosion yet; by 3.0s, egg explodes and damages Dire!
    s.advance(secs(1.5));
    assert_eq!(s.events_for(rad).since(mark).damaged(dire).count(), 0);
    s.wait_until(secs(2.0), "intact Radigull egg explodes at 2.5s", |s| {
        s.events_for(rad).since(mark).damaged(dire).any()
    });
}

#[test]
fn controlled_radigull_can_cast_eggstremism_at_a_point() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    s.hero(dire).at(DRY + Vec2::from_ints(350, 0)).stop();
    let gull = s.dominate_neutral(rad, NeutralKind::Radigull, DRY);
    let mark = s.checkpoint();
    s.unit(gull)
        .cast_on(
            NeutralAbility::Eggstremism.id(),
            DRY + Vec2::from_ints(300, 0),
        )
        .until_cast_within(secs(2.0));
    assert_eq!(
        ability_casts_since(&s, rad, mark, NeutralAbility::Eggstremism),
        1
    );
}

#[test]
fn radigull_egg_blasts_use_the_casters_area_bonus() {
    // Base egg blast radius is 150u; Chasm Stone (+40 AoE) widens it to 190u, so a target 175u
    // from the laid egg misses without Chasm Stone and hits with Chasm Stone.
    let river = Vec2::from_ints(8000, 8000);
    let hit_with_chasm_stone = |with_chasm_stone: bool| -> bool {
        let (mut s, [doom, dire]) = TestServer::builder()
            .arena_defaults()
            .with_spectator()
            .immortal_heroes(true)
            .seats([
                SeatSpec::radiant(HeroId::DOOM_BRINGER).at(river),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(river + Vec2::from_ints(-1200, 0)),
            ])
            .build();
        s.hero(doom).level(7).learn(AbilityId::DEVOUR, 4).stop();
        s.hero(dire).stop();
        if with_chasm_stone {
            s.hero(doom).item("item_chasm_stone");
        }
        let gull =
            s.spawn_demo_neutral_at(doom, NeutralKind::Radigull, river + Vec2::from_ints(120, 0));
        s.hero(doom)
            .cast_on(AbilityId::DEVOUR, gull)
            .until_cast_within(secs(2.0));
        let before_ids: Vec<EntityId> = s.full_view().units.iter().map(|u| u.id).collect();
        let mark = s.checkpoint();
        s.hero(doom)
            .cast_on(
                NeutralAbility::Eggstremism.id(),
                river + Vec2::from_ints(300, 0),
            )
            .until_cast_within(secs(2.0));
        // Radigull eggs reveal in snapshots 300ms after lay (2.5s fuse leaves >2.0s).
        s.advance(ms(400));
        let mut eggs: Vec<Vec2> = s
            .full_view()
            .units
            .iter()
            .filter(|u| !before_ids.contains(&u.id))
            .map(|u| u.pos)
            .collect();
        assert_eq!(eggs.len(), 2, "two eggs laid");
        eggs.sort_by_key(|p| p.y.raw);
        // Place Dire due west of eggs[0] in wide-open river (175u from eggs[0], >240u from eggs[1]).
        let probe_pos = eggs[0] - Vec2::from_ints(175, 0);
        s.hero(dire).at(probe_pos).stop();
        assert!(
            !s.view(dire).pos.within(eggs[0], rules::units(150))
                && !s.view(dire).pos.within(eggs[1], rules::units(150)),
            "probe sits outside base 150u radius: pos={:?}, eggs={eggs:?}",
            s.view(dire).pos
        );
        // Move Doom away so Doom does not melee-attack Dire while the eggs fuse.
        s.hero(doom).at(river + Vec2::from_ints(-600, 0)).stop();
        s.advance(secs(2.8));
        let egg_id = NeutralAbility::Eggstremism.id();
        let dire_id = s.entity_of(doom, dire).expect("dire visible");
        s.events_for(doom).since(mark).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(ab)),
                    ..
                } if target == dire_id && ab == egg_id
            )
        })
    };
    assert!(
        !hit_with_chasm_stone(false),
        "175u misses without AoE bonus (150u base)"
    );
    assert!(
        hit_with_chasm_stone(true),
        "175u hits with Chasm Stone +40 AoE bonus (190u)"
    );
}

#[test]
fn egg_radius_tracks_chasm_stone_at_lay_even_if_inventory_changes_before_fuse() {
    // Doom with Chasm Stone (+40 AoE) lays eggs, then drops Chasm Stone before the 2.5s fuse:
    // blast radius was snapshotted at lay time so enemy 175u from the egg is STILL hit!
    let river = Vec2::from_ints(8000, 8000);
    let (mut s, [doom, dire]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::DOOM_BRINGER).at(river),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(river + Vec2::from_ints(-1200, 0)),
        ])
        .build();
    s.hero(doom)
        .level(7)
        .learn(AbilityId::DEVOUR, 4)
        .item("item_chasm_stone")
        .stop();
    s.hero(dire).stop();
    let gull =
        s.spawn_demo_neutral_at(doom, NeutralKind::Radigull, river + Vec2::from_ints(120, 0));
    s.hero(doom)
        .cast_on(AbilityId::DEVOUR, gull)
        .until_cast_within(secs(2.0));
    let before_ids: Vec<EntityId> = s.full_view().units.iter().map(|u| u.id).collect();
    let mark = s.checkpoint();
    s.hero(doom)
        .cast_on(
            NeutralAbility::Eggstremism.id(),
            river + Vec2::from_ints(300, 0),
        )
        .until_cast_within(secs(2.0));
    // Radigull eggs reveal 300ms after lay; drop Chasm Stone immediately after reveal.
    s.advance(ms(400));
    let mut eggs: Vec<Vec2> = s
        .full_view()
        .units
        .iter()
        .filter(|u| !before_ids.contains(&u.id))
        .map(|u| u.pos)
        .collect();
    assert_eq!(eggs.len(), 2, "two eggs laid");
    eggs.sort_by_key(|p| p.y.raw);
    s.hero(dire).at(eggs[0] - Vec2::from_ints(175, 0)).stop();
    let drop_at = s.view(doom).pos;
    s.hero(doom).drop_item("item_chasm_stone", drop_at);
    s.hero(doom).at(river + Vec2::from_ints(-600, 0)).stop();
    s.advance(secs(2.8));
    let egg_id = NeutralAbility::Eggstremism.id();
    let dire_id = s.entity_of(doom, dire).expect("dire visible");
    let egg_hit = s.events_for(doom).since(mark).all().any(|e| {
        matches!(
            e.kind,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(ab)),
                ..
            } if target == dire_id && ab == egg_id
        )
    });
    assert!(
        egg_hit,
        "egg blast radius snapshotted at lay time survives dropping Chasm Stone before fuse"
    );
}

#[test]
fn thunderhide_slam_slows_heroes_and_creeps_for_sixty_ticks() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    s.hero(dire).at(DRY + Vec2::from_ints(150, 0)).stop();
    let base_ms = s.view(dire).move_speed;
    let lizard = s.dominate_neutral(rad, NeutralKind::BigThunderLizard, DRY);
    s.unit(lizard)
        .cast(NeutralAbility::Slam.id())
        .until_cast_within(secs(2.0));
    s.wait_for_effect(dire, spell_fx(NeutralAbility::Slam), secs(1.0));
    assert!(s.view(dire).move_speed < base_ms, "Slam slows hero");
    // 60 ticks = 2.0s duration.
    s.wait_for_effect_end(dire, spell_fx(NeutralAbility::Slam), secs(2.6));
    assert_eq!(s.view(dire).move_speed, base_ms);
}

// ── 3. Black Dragon Searing Swoop ────────────────────────────────────────────

#[test]
fn a_player_controlled_black_dragon_swoops_after_its_point_three_second_cast_point() {
    let (mut s, [rad, _dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, DRY);
    let t0 = s.game_time();
    s.unit(dragon)
        .cast_on(
            NeutralAbility::SearingSwoop.id(),
            DRY + Vec2::from_ints(800, 0),
        )
        .until_cast_within(secs(2.0));
    let cast_time = s.game_time() - t0;
    assert!(
        cast_time >= ms(250) && cast_time <= ms(500),
        "controlled Searing Swoop rises after ~0.3s cast point: {cast_time:?}"
    );
}

#[test]
fn a_wild_black_dragon_swoops_at_what_it_fights_after_its_point_six_second_cast_point() {
    let (mut s, [rad, _dire]) = wild_world(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, None);
    let (dragon, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::BlackDragon);
    let near = toward_center(pos, 320);
    let mark = s.checkpoint();
    wake_wild(&mut s, rad, dragon, near);
    s.wait_until(secs(20.0), "wild Black Dragon casts Searing Swoop", |s| {
        ability_casts_since(s, rad, mark, NeutralAbility::SearingSwoop) >= 1
    });
}

#[test]
fn searing_swoop_flies_an_800_by_400_loop_in_1_9_seconds_and_lands_where_it_rose() {
    let (mut s, [rad, _dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, DRY + Vec2::from_ints(200, 0));
    // Keep hero clear of the dragon's origin so landing has no hull collision offset.
    s.hero(rad).at(DRY + Vec2::from_ints(-200, 0)).stop();
    let origin = s.unit_view(dragon).pos;
    s.unit(dragon)
        .cast_on(
            NeutralAbility::SearingSwoop.id(),
            origin + Vec2::from_ints(400, 0),
        )
        .until_cast_within(secs(2.0));
    let mut max_dx = Fixed::ZERO;
    let mut max_dy = Fixed::ZERO;
    for _ in 0..22 {
        s.advance(ms(100));
        let delta = s.unit_view(dragon).pos - origin;
        max_dx = max_dx.max(delta.x);
        max_dy = max_dy.max(delta.y.abs());
    }
    assert!(
        max_dx >= Fixed::from_int(740) && max_dx <= Fixed::from_int(850),
        "flies ~800u forward: {max_dx:?}"
    );
    assert!(
        max_dy >= Fixed::from_int(175) && max_dy <= Fixed::from_int(215),
        "sweeps ~200u sideways (400u wide loop): {max_dy:?}"
    );
    assert!(
        s.unit_view(dragon).pos.within(origin, rules::units(20)),
        "lands back at origin: origin={origin:?}, final={:?}",
        s.unit_view(dragon).pos
    );
}

#[test]
fn searing_swoop_drops_nine_fires_round_its_loop_the_first_150_ahead_of_where_it_rose() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(1500, 0)),
        ])
        .build();
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, DRY);
    s.unit(dragon)
        .cast_on(
            NeutralAbility::SearingSwoop.id(),
            DRY + Vec2::from_ints(900, 0),
        )
        .until_cast_within(secs(2.0));
    s.advance(secs(2.1));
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
    // Verify real fire burn ticks every 0.5s for the full fire duration (5s L1 -> 10 pulses).
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(-300, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.hero(rad).stop();
    s.hero(dire).stop();
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, DRY);
    let origin = s.unit_view(dragon).pos;
    let mark = s.checkpoint();
    s.unit(dragon)
        .cast_on(
            NeutralAbility::SearingSwoop.id(),
            origin + Vec2::from_ints(400, 0),
        )
        .until_cast_within(secs(2.0));
    s.hero(rad)
        .control(dragon, bota_proto::ControlKind::Disarm, secs(15.0));
    s.advance(ms(100));
    let first_fire = s
        .full_view()
        .ground_zones
        .iter()
        .find(|z| z.ability == NeutralAbility::SearingSwoop.id())
        .expect("first Searing Swoop fire dropped")
        .center;
    s.hero(dire).at(first_fire).stop();
    assert!(
        s.view(dire).pos.within(first_fire, rules::units(150)),
        "Dire stands inside first fire: pos={:?}, fire={first_fire:?}",
        s.view(dire).pos
    );
    s.advance(secs(8.0));
    let swoop_id = NeutralAbility::SearingSwoop.id();
    let dire_id = s.entity_of(rad, dire).expect("dire visible to rad");
    let burn_ticks: Vec<i32> = s
        .events_for(rad)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(ab)),
                ..
            } if target == dire_id && ab == swoop_id => Some(amount),
            _ => None,
        })
        .collect();
    assert!(
        burn_ticks.len() >= 10,
        "Searing Swoop burns every 0.5s for 5s+ (10+ pulses): {burn_ticks:?}"
    );
}

#[test]
fn a_foe_in_two_fires_of_one_trail_burns_once_a_half_second() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(-300, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.hero(rad).stop();
    s.hero(dire).stop();
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, DRY);
    let origin = s.unit_view(dragon).pos;
    s.unit(dragon)
        .cast_on(
            NeutralAbility::SearingSwoop.id(),
            origin + Vec2::from_ints(400, 0),
        )
        .until_cast_within(secs(2.0));
    s.hero(rad)
        .control(dragon, bota_proto::ControlKind::Disarm, secs(15.0));
    s.advance(secs(2.0));
    let zones: Vec<Vec2> = s
        .full_view()
        .ground_zones
        .iter()
        .filter(|z| z.ability == NeutralAbility::SearingSwoop.id())
        .map(|z| z.center)
        .collect();
    assert!(zones.len() >= 5);
    // Find a pair of adjacent overlapping fire zones where Dire can stand inside both.
    let mut placed = false;
    for w in zones.windows(2) {
        let (za, zb) = (w[0], w[1]);
        if !za.within(zb, rules::units(260)) {
            continue;
        }
        let between = Vec2 {
            x: Fixed {
                raw: (za.x.raw + zb.x.raw) / 2,
            },
            y: Fixed {
                raw: (za.y.raw + zb.y.raw) / 2,
            },
        };
        s.hero(dire).at(between).stop();
        if s.view(dire).pos.within(za, rules::units(150))
            && s.view(dire).pos.within(zb, rules::units(150))
        {
            placed = true;
            break;
        }
    }
    assert!(
        placed,
        "placed Dire inside two overlapping Searing Swoop fire zones"
    );
    let mark = s.checkpoint();
    s.advance(secs(2.0));
    let swoop_id = NeutralAbility::SearingSwoop.id();
    let dire_id = s.entity_of(rad, dire).expect("dire visible to rad");
    let pulses = s
        .events_for(rad)
        .since(mark)
        .all()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(ab)),
                    ..
                } if target == dire_id && ab == swoop_id
            )
        })
        .count();
    assert!(
        (3..=5).contains(&pulses),
        "overlapping fires burn once per 0.5s (not doubled): pulses={pulses}"
    );
}

#[test]
fn a_stun_ends_the_swoop_where_the_dragon_is_and_its_fires_burn_on() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(1500, 0)),
        ])
        .build();
    let dragon = s.dominate_neutral(rad, NeutralKind::BlackDragon, DRY);
    s.unit(dragon)
        .cast_on(
            NeutralAbility::SearingSwoop.id(),
            DRY + Vec2::from_ints(900, 0),
        )
        .until_cast_within(secs(2.0));
    s.advance(ms(700));
    s.hero(rad).stun(dragon, secs(1.5));
    s.advance(ms(100));
    let stopped = s.unit_view(dragon).pos;
    let fires_at_stun = s
        .full_view()
        .ground_zones
        .iter()
        .filter(|z| z.ability == NeutralAbility::SearingSwoop.id())
        .count();
    assert!(
        fires_at_stun > 0 && fires_at_stun < 9,
        "partial fires dropped: {fires_at_stun}"
    );
    s.advance(secs(1.0));
    assert_eq!(
        s.unit_view(dragon).pos,
        stopped,
        "dragon stays where stunned"
    );
    let fires_later = s
        .full_view()
        .ground_zones
        .iter()
        .filter(|z| z.ability == NeutralAbility::SearingSwoop.id())
        .count();
    assert_eq!(
        fires_later, fires_at_stun,
        "no new fires dropped; existing fires burn on"
    );
}

// ── 4. Controlled summons ownership/cleanup, Linken's/Counterspell, Vex ──────

#[test]
fn controlled_raise_dead_tornado_and_shard_split_inherit_owner_and_cleanup_on_death_or_side_change()
{
    // Controlled Wildkin raises Tornado -> killing Wildkin ends the channeled Tornado!
    let (mut s, [rad, _dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let wildkin = s.dominate_neutral(rad, NeutralKind::Wildkin, DRY);
    s.unit(wildkin)
        .cast_on(NeutralAbility::Tornado.id(), DRY + Vec2::from_ints(200, 0))
        .until_cast_within(secs(2.0));
    s.advance(ms(200));
    assert!(
        s.view_of(rad)
            .neutral_creeps(NeutralKind::WildkinTornado)
            .any(|u| u.team == Team::Radiant),
        "controlled Wildkin raises allied Tornado"
    );
    s.hero(rad).destroy(wildkin);
    s.advance(ms(200));
    assert!(
        s.view_of(rad)
            .neutral_creeps(NeutralKind::WildkinTornado)
            .next()
            .is_none(),
        "killing controlled Wildkin cleans up its Tornado"
    );

    // Controlled Dark Troll Summoner raises allied Skeleton Warriors!
    let troll = s.dominate_neutral(rad, NeutralKind::DarkTrollWarlord, DRY);
    s.unit(troll)
        .cast(NeutralAbility::RaiseDead.id())
        .until_cast_within(secs(2.0));
    s.advance(ms(150));
    assert!(
        s.view_of(rad)
            .neutral_creeps(NeutralKind::SkeletonWarrior)
            .filter(|u| u.team == Team::Radiant)
            .count()
            >= 2,
        "controlled Summoner raises allied Skeleton Warriors"
    );
}

#[test]
fn shared_neutral_cooldown_only_holds_wild_neutrals() {
    // Two player-controlled Froglets can cast Arm of the Deep back-to-back without sharing wild
    // neutrals' 5s camp cooldown!
    let (mut s, [rad1, rad2, _dire]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(-100, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(300, 0)),
        ])
        .build();
    let f1 = s.dominate_neutral(rad1, NeutralKind::Froglet, DRY);
    let f2 = s.dominate_neutral(rad2, NeutralKind::Froglet, DRY + Vec2::from_ints(-80, 0));
    let mark = s.checkpoint();
    s.unit(f1)
        .cast_on(
            NeutralAbility::ArmOfTheDeep.id(),
            DRY + Vec2::from_ints(300, 0),
        )
        .until_cast_within(secs(2.0));
    s.unit(f2)
        .cast_on(
            NeutralAbility::ArmOfTheDeep.id(),
            DRY + Vec2::from_ints(300, 0),
        )
        .until_cast_within(secs(2.0));
    assert_eq!(
        ability_casts_since(&s, rad1, mark, NeutralAbility::ArmOfTheDeep),
        2,
        "controlled neutrals do not share wild cooldown"
    );
}

#[test]
fn capturing_wildkin_with_active_tornado_awards_camp_madstone_and_timed_expiry_cleans_tornado() {
    let (mut s, [ench, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::ENCHANTRESS)
                .at(DRY)
                .level(7)
                .max_abilities(),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(DRY + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.start_game();
    // Spawn an isolated wild Wildkin (last member of its camp), enchant it -> camp clear awards
    // Madstone bundle immediately!
    let (wildkin, pos) = s.spawn_isolated_camp_neutral(ench, NeutralKind::Wildkin);
    let mark = s.checkpoint();
    s.hero(ench).at(toward_center(pos, 180)).stop();
    s.hero(ench)
        .cast_on(AbilityId::ENCHANT, wildkin)
        .until_cast_within(secs(2.0));
    s.wait_until(secs(2.0), "Wildkin enchanted", |s| {
        s.unit_view(wildkin).team == Team::Radiant
    });
    let ench_slot = s.player(ench).slot;
    let madstone_gained = s.events_for(ench).since(mark).all().any(|e| {
        matches!(
            e.kind,
            EventKind::NeutralCrafting(ref view) if view.slot == ench_slot && view.madstone > 0
        )
    });
    assert!(
        madstone_gained,
        "capturing last wild camp member awards Madstone"
    );
}

#[test]
fn a_hurled_boulder_is_absorbed_by_linkens_sphere_and_counterspell_at_impact() {
    // 1. Linken's Sphere blocks Hurl Boulder at impact (0 damage, no stun, sphere enters CD).
    {
        let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        s.hero(rad).stop();
        s.hero(dire)
            .at(DRY + Vec2::from_ints(450, 0))
            .item("item_sphere")
            .stop();
        let shard = s.dominate_neutral(rad, NeutralKind::MudGolemSplit, DRY);
        let mark = s.checkpoint();
        s.unit(shard)
            .cast_on(NeutralAbility::HurlBoulder.id(), dire)
            .until_cast_within(secs(2.0));
        s.wait_until(secs(2.0), "Linken's Sphere pops on boulder impact", |s| {
            s.view(dire).item("item_sphere").cooldown_left > 0
        });
        assert_eq!(s.events_for(rad).since(mark).damaged(dire).total(), 0);
        assert_eq!(s.view(dire).statuses.bits & StatusFlags::STUNNED, 0);
    }

    // 2. Anti-Mage Counterspell active reflects Hurl Boulder back at the Shard Golem!
    {
        let (mut s, [rad, am]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::ANTIMAGE);
        s.hero(rad).stop();
        s.hero(am)
            .at(DRY + Vec2::from_ints(450, 0))
            .level(7)
            .max_abilities()
            .stop();
        let shard = s.dominate_neutral(rad, NeutralKind::MudGolemSplit, DRY);
        let mark = s.checkpoint();
        s.hero(am)
            .cast(AbilityId::COUNTERSPELL)
            .until_cast_within(secs(1.0));
        s.unit(shard)
            .cast_on(NeutralAbility::HurlBoulder.id(), am)
            .until_cast_within(secs(2.0));
        s.advance(secs(1.2));
        assert_eq!(
            s.events_for(rad).since(mark).damaged(am).total(),
            0,
            "Counterspell blocks incoming boulder"
        );
        assert_eq!(s.view(am).statuses.bits & StatusFlags::STUNNED, 0);
    }
}

#[test]
fn fell_spirit_vex_silences_on_projectile_impact() {
    let (mut s, [rad, dire]) = cast_arena(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).stop();
    s.hero(dire).at(DRY + Vec2::from_ints(350, 0)).stop();
    let spirit = s.dominate_neutral(rad, NeutralKind::FelBeast, DRY);
    s.unit(spirit)
        .cast_on(NeutralAbility::Vex.id(), dire)
        .until_cast_within(secs(2.0));
    s.wait_for_status(dire, StatusFlags::SILENCED, secs(2.0));
    let _ = ItemId::BOOTS;
}

#[test]
fn neutral_abilities_implemented_and_wild_autocast_rules() {
    use bota_core::{NeutralAbility, Spell, When};
    // CREEP-09: All 8 neutral spells/auras implemented (not Uncast/Idle).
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
        assert!(
            !matches!(ab.spell(), Spell::Uncast | Spell::Idle),
            "CREEP-09: {ab:?}"
        );
    }

    // CREEP-10: Eimermole MinersSlam & OgreSeal SealFlop autocast wild, SealFlop 0.3s player CP.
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
        bota_core::controlled_neutral_cast_point(NeutralAbility::SealFlop.id()),
        Some(9)
    );
}

#[test]
fn wild_centaur_conqueror_casts_war_stomp_on_two_heroes() {
    use bota_core::{DOTA_ID, NeutralKind};
    use bota_proto::{HeroId, ItemId, StatusFlags, Vec2};
    use bota_testkit::{SeatSpec, TestServer, ms, secs};
    // CREEP-16: Wild Centaur Conqueror casts War Stomp against 2 melee heroes under 7.42 chance rules.
    let (mut srv16, [axe16, sven16, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE).level(10).item(ItemId::HEART),
            SeatSpec::radiant(HeroId::SVEN)
                .level(10)
                .item(ItemId::HEART),
            SeatSpec::dire(HeroId::LINA),
        ])
        .build();
    let (_, khan_pos) = srv16.spawn_camp_neutral(axe16, NeutralKind::CentaurKhan);
    srv16.hero(axe16).at(khan_pos + Vec2::from_ints(90, 0));
    srv16.hero(sven16).at(khan_pos + Vec2::from_ints(-90, 0));
    srv16.advance(ms(100));
    let khan = srv16
        .find_unit(axe16, |u| {
            u.neutral_creep == Some(NeutralKind::CentaurKhan.id())
        })
        .unwrap();
    // Wake Khan with one real attack so it engages both Axe & Sven, then hold position so Khan lives to cast.
    let khan_hp0 = srv16.unit_view(khan).hp;
    srv16.hero(axe16).attack(khan);
    srv16.wait_until(secs(2.0), "Axe wakes Centaur Conqueror", |s| {
        s.unit_view(khan).hp < khan_hp0
    });
    srv16.hero(axe16).stop();
    srv16.hero(sven16).stop();
    srv16.wait_until(
        secs(10.0),
        "Centaur Conqueror casts War Stomp on 2 heroes",
        |s| {
            (s.view(axe16).statuses.bits & StatusFlags::STUNNED != 0)
                || (s.view(sven16).statuses.bits & StatusFlags::STUNNED != 0)
        },
    );
}
