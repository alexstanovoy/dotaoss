//! Neutral passives, auras, on-attack effects, death throes, and neutral status interactions.

use dotaoss_core::{CAMPS, NeutralAbility, NeutralKind, effect_def, hero_def, mitigate, rules};
use dotaoss_proto::{
    AbilityId, ControlKind, DamageKind, EntityId, Fixed, HeroId, ItemId, StatusFlags, Team, Ticks,
    Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::spell_fx;

fn passive_arena() -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(2300),
    ])
    .immortal_heroes(true)
    .build()
}

#[test]
fn an_aura_reaches_allies_as_far_as_a_neutral_camp_aura_does_and_never_stacks() {
    // 1. Wild Team::Neutral camp aura cap (800u despite 1200u KV radius).
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
    .with_spectator()
    .immortal_heroes(true)
    .build();
    let (_, pup_pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::OgreSealPup);
    let (mut inside_spot, mut outside_spot) = (None, None);
    for (dx, dy) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
        s.hero(rad)
            .at(pup_pos + Vec2::from_ints(dx * 650, dy * 650))
            .stop();
        let p = s.view(rad).pos;
        let d = p.distance_squared(pup_pos);
        if d <= rules::units(760).squared_raw() && d >= rules::units(250).squared_raw() {
            inside_spot = Some(p);
        }
        s.hero(rad)
            .at(pup_pos + Vec2::from_ints(dx * 1000, dy * 1000))
            .stop();
        let p = s.view(rad).pos;
        let d = p.distance_squared(pup_pos);
        if d >= rules::units(850).squared_raw() && d <= rules::units(1150).squared_raw() {
            outside_spot = Some(p);
        }
    }
    s.hero(rad)
        .at(inside_spot.expect("landing inside 800u"))
        .stop();
    s.wait_effect(rad, spell_fx(NeutralAbility::SealDisapprovalAura));
    s.hero(rad)
        .at(outside_spot.expect("landing 850..1150u"))
        .stop();
    s.wait_for_effect_end(rad, spell_fx(NeutralAbility::SealDisapprovalAura), 1.5.s());

    // 2. Non-stacking Speed Aura: two Kobold Taskmasters give one +12% bonus (290 -> 324.8).
    let (mut s2, [rad2, _]) = passive_arena();
    let foreman = s2.spawn_demo_neutral_at(
        rad2,
        NeutralKind::KoboldTaskmaster,
        ARENA_WEST + Vec2::from_ints(0, 200),
    );
    let second = s2.spawn_demo_neutral_at(
        rad2,
        NeutralKind::KoboldTaskmaster,
        ARENA_WEST + Vec2::from_ints(0, 100),
    );
    let near = s2.spawn_demo_neutral_at(
        rad2,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(0, 400),
    );
    let far = s2.spawn_demo_neutral_at(
        rad2,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(0, 1800),
    );
    for u in [foreman, second, near, far] {
        s2.unit(u).stop();
    }
    s2.wait_effect(near, spell_fx(NeutralAbility::SpeedAura));
    assert_eq!(
        s2.unit_view(near).move_speed,
        Fixed::from_ratio(3248, 10),
        "12% speed aura (~324.8)"
    );
    assert_eq!(
        s2.unit_view(far).move_speed,
        Fixed::from_int(290),
        "out of range adds nothing"
    );
    let aura_count = s2
        .unit_view(near)
        .effects
        .iter()
        .filter(|e| e.id == spell_fx(NeutralAbility::SpeedAura))
        .count();
    assert_eq!(
        aura_count, 1,
        "two foremen hand out one modifier between them"
    );
    assert_eq!(
        s2.unit_view(foreman).move_speed,
        s2.unit_view(second).move_speed
    );
}

#[test]
fn the_stronger_aura_lingers_out_before_the_weaker_takes_over() {
    let (mut s, [chen, dom, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .east(-300)
            .level(18)
            .max_abilities()
            .shard(),
        Seat::rad(HeroId::SHADOW_FIEND).east(-100),
        Seat::rad(HeroId::SHADOW_FIEND).east(-200),
        Seat::dire(HeroId::SHADOW_FIEND).east(2300),
    ])
    .build();
    let strong = s.persuade_neutral(chen, NeutralKind::KoboldTaskmaster, arena_east(-250));
    let _weak = s.dominate_neutral(dom, NeutralKind::KoboldTaskmaster, arena_east(-150));
    s.hero(ally).stop();
    s.advance(300.ms());
    let lv2 = Fixed::from_ratio(305 * 113, 100);
    let lv1 = Fixed::from_ratio(305 * 112, 100);
    assert_eq!(s.view(ally).move_speed, lv2, "level-2 aura active");

    s.unit(strong).at(arena_east(-2500));
    s.advance(150.ms());
    assert_eq!(s.view(ally).move_speed, lv2, "stronger aura lingers");
    s.advance(550.ms());
    assert_eq!(
        s.view(ally).move_speed,
        lv1,
        "weaker aura holds after linger"
    );
}

#[test]
fn of_two_foremen_the_higher_level_holds_whichever_reaches_last() {
    let (mut s, [chen, dom, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .east(-300)
            .level(18)
            .max_abilities()
            .shard(),
        Seat::rad(HeroId::SHADOW_FIEND).east(-100),
        Seat::rad(HeroId::SHADOW_FIEND).east(-200),
        Seat::dire(HeroId::SHADOW_FIEND).east(2300),
    ])
    .build();
    let _strong = s.persuade_neutral(chen, NeutralKind::KoboldTaskmaster, arena_east(-250));
    let _weak = s.dominate_neutral(dom, NeutralKind::KoboldTaskmaster, arena_east(-150));
    s.hero(ally).stop();
    s.advance(300.ms());
    assert_eq!(
        s.view(ally).move_speed,
        Fixed::from_ratio(305 * 113, 100),
        "higher level aura holds despite weaker reaching last"
    );
}

#[test]
fn a_break_leaves_the_granite_aura_and_the_tempest_be() {
    let (mut s, [rad, dire]) = passive_arena();
    let golem = s.spawn_demo_neutral_at(rad, NeutralKind::GraniteGolem, arena_east(500));
    let ally = s.spawn_demo_neutral_at(rad, NeutralKind::Kobold, arena_east(650));
    s.unit(golem).stop();
    s.unit(ally).stop();
    s.wait_effect(ally, spell_fx(NeutralAbility::GraniteAura));
    let boosted_hp = s.unit_view(ally).max_hp;
    assert!(boosted_hp > NeutralKind::Kobold.def().max_hp);

    s.actor(golem).break_passives(4.s());
    s.advance(700.ms());
    s.expect_status(golem, StatusFlags::BROKEN);
    s.expect_effect(ally, spell_fx(NeutralAbility::GraniteAura));
    assert_eq!(s.unit_view(ally).max_hp, boosted_hp);

    let wildkin = s.dominate_neutral(rad, NeutralKind::Wildkin, arena_east(1900));
    let dire_pos = s.view(dire).pos;
    s.unit(wildkin)
        .cast_on(
            NeutralAbility::Tornado.id(),
            dire_pos + Vec2::from_ints(-100, 0),
        )
        .until_cast();
    s.wait_effect(dire, spell_fx(NeutralAbility::Tempest));
}

#[test]
fn a_broken_bearers_aura_stays_on_its_allies_doing_nothing_until_the_break_lifts() {
    let (mut s, [rad, _]) = passive_arena();
    let ally = s.spawn_demo_neutral_at(rad, NeutralKind::Kobold, arena_east(-400));
    s.unit(ally).stop();
    let base = s.unit_view(ally).move_speed;
    assert_eq!(
        base,
        Fixed::from_int(290),
        "dry-ground Kobold base speed is 290"
    );
    let foreman = s.spawn_demo_neutral_at(rad, NeutralKind::KoboldTaskmaster, arena_east(-200));
    s.unit(foreman).stop();
    s.wait_effect(ally, spell_fx(NeutralAbility::SpeedAura));
    assert!(s.unit_view(ally).move_speed > base);

    s.actor(foreman).break_passives(4.s());
    s.advance(200.ms());
    s.expect_effect(ally, spell_fx(NeutralAbility::SpeedAura));
    assert_eq!(
        s.unit_view(ally).move_speed,
        base,
        "does nothing while broken"
    );

    s.wait_status_end(foreman, StatusFlags::BROKEN);
    s.advance(200.ms());
    assert_eq!(
        s.unit_view(ally).move_speed,
        Fixed::from_ratio(3248, 10),
        "aura resumes after Break lifts"
    );
}

#[test]
fn an_aura_of_the_enemy_side_reaches_the_hero_and_dragonhide_stacks() {
    let (mut s, [rad, _]) = passive_arena();
    let bare = s.view(rad).armor;
    let g1 = s.spawn_demo_neutral_at(rad, NeutralKind::RockGolem, arena_east(450));
    let g2 = s.spawn_demo_neutral_at(rad, NeutralKind::RockGolem, arena_east(550));
    let d1 = s.spawn_demo_neutral_at(rad, NeutralKind::BlackDragon, arena_east(1500));
    let d2 = s.spawn_demo_neutral_at(rad, NeutralKind::BlackDragon, arena_east(1600));
    for u in [g1, g2, d1, d2] {
        s.unit(u).stop();
    }
    s.advance(300.ms());
    assert_eq!(
        s.view(rad).armor,
        bare - Fixed::from_int(3),
        "two Rock Golems take one -3 armor"
    );
    s.expect_no_effect(rad, spell_fx(NeutralAbility::DragonhideAura));
    assert_eq!(
        s.unit_view(d1).armor,
        Fixed::from_int(4 + 3 + 3),
        "Dragonhide (+3) stacks"
    );
}

#[test]
fn packleaders_percent_takes_only_the_main_damage_and_rally_comes_on_top() {
    let (mut s, [rad, _]) = passive_arena();
    let skeletons: Vec<_> = (0..5)
        .map(|n| {
            let sk = s.spawn_demo_neutral_at(
                rad,
                NeutralKind::SkeletonWarrior,
                arena_east(400 + 60 * n),
            );
            s.unit(sk).stop();
            sk
        })
        .collect();
    let wolf = s.spawn_demo_neutral_at(rad, NeutralKind::AlphaWolf, arena_east(300));
    s.unit(wolf).stop();
    s.advance(300.ms());
    let def = NeutralKind::SkeletonWarrior.def();
    let v = s.unit_view(skeletons[0]);
    assert_eq!(
        (
            v.attack_damage_min,
            v.attack_damage_max - v.attack_damage_min
        ),
        (
            def.damage + def.damage * 20 / 100 + 5 * 2,
            def.damage_spread + def.damage_spread * 20 / 100
        ),
    );
}

#[test]
fn rally_adds_two_damage_for_every_skeleton_standing_together() {
    let (mut s, [rad, _]) = passive_arena();
    let skeletons: Vec<_> = (0..3)
        .map(|n| {
            let sk = s.spawn_demo_neutral_at(
                rad,
                NeutralKind::SkeletonWarrior,
                arena_east(400 + 60 * n),
            );
            s.unit(sk).stop();
            sk
        })
        .collect();
    s.advance(300.ms());
    let base = NeutralKind::SkeletonWarrior.def().damage;
    assert_eq!(s.unit_view(skeletons[0]).attack_damage_min, base + 6);
    s.hero(rad).destroy(skeletons[2]);
    s.advance(700.ms());
    assert_eq!(s.unit_view(skeletons[0]).attack_damage_min, base + 4);
}

#[test]
fn riverborn_works_only_for_a_bearer_standing_in_the_water() {
    let wet = CAMPS.iter().find(|c| c.flooded).expect("flooded camp").pos;
    let dry = CAMPS.iter().find(|c| !c.flooded).expect("dry camp").pos;
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).at(wet + Vec2::from_ints(0, -300)),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
    .build();
    let frog = s.spawn_demo_neutral_at(rad, NeutralKind::Tadpole, wet);
    let friend = s.spawn_demo_neutral_at(rad, NeutralKind::Kobold, wet + Vec2::from_ints(150, 0));
    s.unit(frog).stop();
    s.unit(friend).stop();
    s.wait_effect(friend, spell_fx(NeutralAbility::RiverbornAura));
    s.unit(frog).at(dry).stop();
    s.unit(friend).at(dry + Vec2::from_ints(150, 0)).stop();
    s.wait_effect_end(friend, spell_fx(NeutralAbility::RiverbornAura));
}

#[test]
fn a_disarmed_neutral_takes_nothing_on_and_stands() {
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
    .with_spectator()
    .immortal_heroes(true)
    .at_game_time(0)
    .build();
    let (kobold, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::Kobold);
    s.hero(rad).at(pos + Vec2::from_ints(0, -100)).stop();
    s.hero(rad).control(kobold, ControlKind::Disarm, 2.5.s());
    let mark = s.checkpoint();
    s.advance(2.s());
    s.events_for(rad).since(mark).damaged(rad).assert_none();
    s.wait_for_damage_on(rad, rad, 4.s());
}

#[test]
fn the_alpha_wolf_crits_one_blow_in_five_in_dotas_runs() {
    let (mut s, [rad, _]) = passive_arena();
    s.hero(rad).stop();
    let wolf = s.spawn_demo_neutral_at(rad, NeutralKind::AlphaWolf, arena_east(100));
    let max_plain = mitigate(48, DamageKind::Physical, s.view(rad).armor, 0);
    let hits = s
        .measure(rad, |s| {
            s.unit(wolf).attack(rad);
            for _ in 0..24 {
                s.hero(rad).refresh_hero(false, true);
                s.advance(2.5.s());
            }
        })
        .damaged(rad)
        .kind(DamageKind::Physical)
        .amounts();
    assert!(hits.len() >= 25, "enough swings: {}", hits.len());
    let strikes: Vec<bool> = hits.iter().map(|&amt| amt > max_plain).collect();
    assert!(strikes.iter().any(|&c| c), "some blows are crits");
    for w in strikes.windows(18) {
        assert!(
            w.iter().any(|&c| c),
            "PRD 20% guarantees a crit within 18 swings"
        );
    }
    let crits = strikes.iter().filter(|&&c| c).count();
    assert!(
        crits * 10 >= strikes.len() && crits * 10 <= strikes.len() * 3,
        "{crits}/{}",
        strikes.len()
    );
}

#[test]
fn a_dragons_blow_splashes_the_ones_beside_the_struck_and_no_further() {
    let (mut s, [struck, beside, away, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::SHADOW_FIEND).east(120),
        Seat::rad(HeroId::SHADOW_FIEND).east(900),
        Seat::dire(HeroId::SHADOW_FIEND).east(800),
    ])
    .immortal_heroes(true)
    .passive()
    .build();
    let dragon = s.spawn_demo_neutral_at(struck, NeutralKind::BlackDragon, arena_east(-300));
    let mark = s.checkpoint();
    s.unit(dragon).attack(struck);
    s.wait_until(4.s(), "dragon lands 2 attacks on struck", |s| {
        s.events_for(struck).since(mark).damaged(struck).count() >= 2
    });
    let ev = s.events_for(struck).since(mark);
    ev.damaged(struck).assert_any();
    ev.damaged(beside).assert_any();
    ev.damaged(away).assert_none();
}

#[test]
fn a_hellbears_death_enrages_its_partner_unless_it_was_broken() {
    for broken in [false, true] {
        let (mut s, [rad, _]) = passive_arena();
        let bear = s.spawn_demo_neutral_at(rad, NeutralKind::PolarFurbolgChampion, arena_east(400));
        let partner =
            s.spawn_demo_neutral_at(rad, NeutralKind::PolarFurbolgUrsaWarrior, arena_east(600));
        let outsider = s.spawn_demo_neutral_at(rad, NeutralKind::Kobold, arena_east(1400));
        for u in [bear, partner, outsider] {
            s.unit(u).stop();
        }
        if broken {
            s.actor(bear).break_passives(4.s());
        }
        let before_as = s.unit_view(partner).attack_speed;
        s.hero(rad).damage_on(bear, 1000, DamageKind::Pure);
        s.wait_gone(bear);
        assert_eq!(
            s.unit_view(partner).attack_speed - before_as,
            Fixed::from_int(if broken { 0 } else { 120 })
        );
        s.expect_no_effect(outsider, spell_fx(NeutralAbility::DeathThroeRush));
    }
}

#[test]
fn a_dying_mud_golem_splits_into_shards_that_walk_home_without_slowing_the_hero() {
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
    .with_spectator()
    .immortal_heroes(true)
    .at_game_time(0)
    .build();
    let (golem, home) = s.spawn_isolated_camp_neutral(rad, NeutralKind::MudGolem);
    let to_center = Vec2::from_ints(8000, 8000) - home;
    let (sx, sy) = (
        if to_center.x.to_int() >= 0 { 1 } else { -1 },
        if to_center.y.to_int() >= 0 { 1 } else { -1 },
    );
    s.hero(rad)
        .at(home + Vec2::from_ints(sx * 110, sy * 110))
        .stop();
    s.hero(rad).attack(golem);
    s.wait_until(3.s(), "hero wakes golem", |s| {
        s.unit_view(golem).hp < s.unit_view(golem).max_hp
    });
    s.hero(rad)
        .move_to(home + Vec2::from_ints(sx * 450, sy * 450));
    s.wait_until(6.s(), "golem chases >= 200u from home", |s| {
        s.full_view()
            .neutral_creeps(NeutralKind::MudGolem)
            .any(|u| {
                let d = u.pos.distance_squared(home);
                d > rules::units(200).squared_raw() && d < rules::units(1200).squared_raw()
            })
    });
    let golem_pos = s
        .full_view()
        .neutral_creeps(NeutralKind::MudGolem)
        .min_by_key(|u| u.pos.distance_squared(home))
        .unwrap()
        .pos;
    let before_shards: Vec<EntityId> = s
        .full_view()
        .neutral_creeps(NeutralKind::MudGolemSplit)
        .map(|u| u.id)
        .collect();
    s.hero(rad)
        .at(golem_pos + Vec2::from_ints(sx * 110, 0))
        .stop();
    s.hero(rad).damage_on(golem, 1000, DamageKind::Pure);
    s.wait_until(1.s(), "two Shard Golems spawn", |s| {
        s.full_view()
            .neutral_creeps(NeutralKind::MudGolemSplit)
            .filter(|u| !before_shards.contains(&u.id))
            .count()
            == 2
    });
    let shards: Vec<EntityId> = s
        .full_view()
        .neutral_creeps(NeutralKind::MudGolemSplit)
        .map(|u| u.id)
        .filter(|id| !before_shards.contains(id))
        .collect();
    for &sh in &shards {
        assert_eq!(s.full_view().unit(sh).unwrap().max_hp, 250);
    }
    s.expect_no_effect(rad, spell_fx(NeutralAbility::ShardSplit));

    let before = s.full_view().unit(shards[0]).unwrap().pos;
    s.hero(rad).at(home + Vec2::from_ints(0, -1800)).stop();
    s.wait_until(8.s(), "shards walk back toward camp home", |s| {
        s.full_view()
            .unit(shards[0])
            .is_some_and(|u| u.pos.distance_squared(home) < before.distance_squared(home))
    });
}

#[test]
fn a_bubble_soaks_magic_and_bursts_into_a_mend() {
    let (mut s, [rad, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::CHEN).level(18).max_abilities(),
        Seat::rad(HeroId::SHADOW_FIEND).east(300),
        Seat::dire(HeroId::SHADOW_FIEND).east(2300),
    ])
    .immortal_heroes(true)
    .build();
    let mage = s.persuade_neutral(rad, NeutralKind::AncientFrogMage, arena_east(120));
    s.hero(rad).set_pools(50, 100).stop();
    s.hero(ally).set_pools(50, 100).stop();
    s.unit(mage)
        .cast_on(NeutralAbility::WaterBubbleLarge.id(), rad)
        .until_effect(rad, spell_fx(NeutralAbility::WaterBubbleLarge));
    let (hp0, ally_hp0) = (s.view(rad).hp, s.view(ally).hp);
    let barrier: u32 = s.view(rad).barriers.iter().map(|b| b.remaining).sum();
    assert!(barrier >= 200, "Water Bubble barrier active: {barrier}");
    s.hero(rad).damage(100, DamageKind::Magical);
    assert!(s.view(rad).hp >= hp0, "first 100 magic soaked");

    let burst_raw = (barrier * 100 / 60).clamp(300, 900) as u16;
    s.hero(rad).damage(burst_raw, DamageKind::Magical);
    s.expect_no_effect(rad, spell_fx(NeutralAbility::WaterBubbleLarge));
    assert!(s.view(ally).hp >= ally_hp0 + 95, "burst healed nearby ally");
    assert!(s.view(rad).hp > hp0, "burst healed wearer");
}

#[test]
fn a_bubble_that_runs_out_mends_the_unit_it_was_on() {
    let (mut s, [chen, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::CHEN).level(18).max_abilities(),
        Seat::rad(HeroId::SHADOW_FIEND).east(150).pools(50, 100),
        Seat::dire(HeroId::SHADOW_FIEND).east(800),
    ])
    .build();
    let mage = s.persuade_neutral(chen, NeutralKind::GrownFrogMage, arena_east(80));
    let hp0 = s.view(ally).hp;
    s.unit(mage)
        .cast_on(NeutralAbility::WaterBubbleMedium.id(), ally)
        .until_effect(ally, spell_fx(NeutralAbility::WaterBubbleMedium));
    s.wait_effect_end(ally, spell_fx(NeutralAbility::WaterBubbleMedium));
    assert!(
        s.view(ally).hp >= hp0 + 75,
        "expired WaterBubbleMedium healed +75"
    );
}

#[test]
fn a_tempest_burns_harder_at_its_centre_and_slows() {
    let burn_at = |apart: i32| {
        let (mut s, [rad, dire]) = passive_arena();
        let center = arena_east(1050);
        s.hero(rad).at(center + Vec2::from_ints(-600, 0)).stop();
        s.hero(dire).at(center + Vec2::from_ints(apart, 0)).stop();
        let wildkin =
            s.dominate_neutral(rad, NeutralKind::Wildkin, center + Vec2::from_ints(-350, 0));
        let base_ms = s.view(dire).move_speed;
        let dmg = s
            .measure(dire, |s| {
                s.unit(wildkin)
                    .cast_on(NeutralAbility::Tornado.id(), center)
                    .until_cast();
                s.advance(2.s());
            })
            .damaged(dire)
            .kind(DamageKind::Magical)
            .total();
        (dmg, s.view(dire).move_speed < base_ms)
    };
    let (centre, slowed) = burn_at(50);
    let (rim, rim_slowed) = burn_at(550);
    let (outside, outside_slowed) = burn_at(700);
    assert!(slowed && rim_slowed && !outside_slowed);
    assert!(centre > rim * 2, "centre={centre}, rim={rim}");
    assert!(rim > 0 && outside == 0, "rim={rim}, outside={outside}");
}

/// Live build 7029: a tornado standing on a hero burns it for a quarter of its damage a second every
/// 0.25 s, alternately 7 and 8 ticks apart.
#[test]
fn a_tempest_burns_every_quarter_second_without_drift() {
    let (mut s, [rad, dire]) = passive_arena();
    let center = arena_east(1050);
    s.hero(rad).at(center + Vec2::from_ints(-600, 0)).stop();
    s.hero(dire).at(center).stop();
    let wildkin = s.dominate_neutral(rad, NeutralKind::Wildkin, center + Vec2::from_ints(-350, 0));
    s.unit(wildkin)
        .cast_on(NeutralAbility::Tornado.id(), center)
        .until_cast();
    s.wait_effect(dire, spell_fx(NeutralAbility::Tempest));

    let mut hp = s.view(dire).hp;
    let mut beats = Vec::new();
    for tick in 0..150_u32 {
        s.advance(s.ticks_to_dur(Ticks::new(1)));
        let now = s.view(dire).hp;
        if now + 4 < hp {
            beats.push((tick, hp - now));
        }
        hp = now;
    }
    let gaps: Vec<u32> = beats.windows(2).map(|pair| pair[1].0 - pair[0].0).collect();
    assert_eq!(beats.len(), 20, "four beats a second over five: {beats:?}");
    assert!(
        gaps.windows(2).all(|pair| pair[0] + pair[1] == 15),
        "{gaps:?}"
    );
    assert!(
        beats.iter().all(|&(_, burn)| (8..=9).contains(&burn)),
        "{beats:?}"
    );
}

/// Live build 7029: a broken Prowler Shaman still petrifies whoever it strikes.
#[test]
fn a_broken_prowler_shaman_still_petrifies() {
    let (mut s, [rad, dire]) = passive_arena();
    s.hero(dire).at(arena_east(350)).stop();
    let shaman = s.dominate_neutral(dire, NeutralKind::ProwlerShaman, arena_east(220));
    s.actor(shaman).break_passives(20.s());
    s.advance(100.ms());
    s.expect_status(shaman, StatusFlags::BROKEN);
    s.unit(shaman).attack(rad);
    s.wait_status(rad, StatusFlags::ROOTED);
    s.expect_status(shaman, StatusFlags::BROKEN);
}

#[test]
fn a_prowler_shaman_below_ninety_percent_roots_and_burns_its_target() {
    // 1. Wild Team::Neutral Prowler Shaman below 90% HP roots and burns target.
    {
        let (mut s, [rad, _]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .with_spectator()
        .immortal_heroes(true)
        .build();
        let (shaman, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::ProwlerShaman);
        s.hero(rad).at(pos + Vec2::from_ints(100, 0)).stop();
        let half = (s.unit_view(shaman).max_hp / 2) as u16;
        s.hero(rad)
            .damage_on(shaman, half, DamageKind::Pure)
            .attack(shaman);
        s.wait_status(rad, StatusFlags::ROOTED);
        let stood = s.view(rad).pos;
        let burn = s
            .measure(rad, |s| {
                s.hero(rad).move_to(pos + Vec2::from_ints(-900, 0));
                s.advance(1.s());
            })
            .damaged(rad)
            .by_ability(NeutralAbility::Petrify.id())
            .total();
        assert_eq!(s.view(rad).pos, stood, "rooted hero cannot walk");
        assert!(burn >= 40, "petrify burns over time: {burn}");
        s.wait_status_end(rad, StatusFlags::ROOTED);
        s.advance(500.ms());
        assert_ne!(s.view(rad).pos, stood, "free, hero walks away");
    }
    // 2. Contrast: player-controlled Prowler Shaman petrifies even at 100% HP.
    {
        let (mut s, [rad, dire]) = passive_arena();
        s.hero(dire).at(arena_east(350)).stop();
        let owned = s.dominate_neutral(dire, NeutralKind::ProwlerShaman, arena_east(220));
        assert_eq!(s.unit_view(owned).hp, s.unit_view(owned).max_hp);
        s.unit(owned).attack(rad);
        s.wait_status(rad, StatusFlags::ROOTED);
    }
}

#[test]
fn a_gnoll_poison_ticks_every_second_and_cuts_regeneration() {
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
    .with_spectator()
    .immortal_heroes(true)
    .at_game_time(20 * 60)
    .build();
    let (_, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::GnollAssassin);
    let clean_regen = s.view(rad).hp_regen;
    s.hero(rad).at(pos + Vec2::from_ints(0, -180)).stop();
    let mark = s.checkpoint();
    s.wait_until(8.s(), "upgraded gnoll poison ticks twice", |s| {
        s.events_for(rad)
            .since(mark)
            .damaged(rad)
            .kind(DamageKind::Magical)
            .count()
            >= 2
    });
    s.expect_status(rad, StatusFlags::DOT);
    assert!(
        s.view(rad).hp_regen < clean_regen,
        "gnoll poison cuts regeneration"
    );
}

#[test]
fn a_ghost_chills_whoever_it_strikes() {
    let (mut s, [rad, _]) = passive_arena();
    assert_eq!(s.view(rad).move_speed, Fixed::from_int(305));
    let ghost = s.spawn_demo_neutral_at(rad, NeutralKind::Ghost, arena_east(300));
    s.unit(ghost).attack(rad);
    s.wait_effect(rad, spell_fx(NeutralAbility::FrostAttack));
    assert_eq!(
        s.view(rad).move_speed,
        Fixed::from_ratio(22875, 100),
        "25% chill slow"
    );
    s.expect_status(rad, StatusFlags::SLOWED);
}

#[test]
fn a_prowler_aura_mends_its_bearer_by_a_share_of_what_it_deals() {
    let (mut s, [rad, _]) = passive_arena();
    let acolyte = s.spawn_demo_neutral_at(rad, NeutralKind::ProwlerAcolyte, arena_east(100));
    let half = (s.unit_view(acolyte).max_hp / 2) as u16;
    s.hero(rad).damage_on(acolyte, half, DamageKind::Pure);
    let hp0 = s.unit_view(acolyte).hp;
    let mark = s.checkpoint();
    s.unit(acolyte).attack(rad);
    s.wait_until(6.s(), "acolyte lands 3 attacks on hero", |s| {
        s.events_for(rad).since(mark).damaged(rad).count() >= 3
    });
    let dmg = s.events_for(rad).since(mark).damaged(rad).total();
    assert!(s.unit_view(acolyte).hp - hp0 >= dmg * 8 / 100);
}

#[test]
fn a_prowler_aura_mends_its_bearer_six_tenths_as_much_off_a_creep() {
    let (mut s, [rad, _]) = passive_arena();
    let creep = s.spawn_demo_melee_creep(rad, Team::Radiant, arena_east(300));
    s.hero(rad).control(creep, ControlKind::Disarm, 15.s());
    let creep_pos = s.unit_view(creep).pos;
    let acolyte = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::ProwlerAcolyte,
        creep_pos + Vec2::from_ints(100, 0),
    );
    let half = (s.unit_view(acolyte).max_hp / 2) as u16;
    s.hero(rad).damage_on(acolyte, half, DamageKind::Pure);
    let hp0 = s.unit_view(acolyte).hp;
    let mark = s.checkpoint();
    s.unit(acolyte).attack(creep);
    s.wait_until(6.s(), "acolyte strikes disarmed creep 3 times", |s| {
        s.events_for(rad).since(mark).damaged(creep).count() >= 3
    });
    let dmg = s.events_for(rad).since(mark).damaged(creep).total();
    assert!(s.unit_view(acolyte).hp - hp0 >= dmg * 4 / 100);
}

#[test]
fn a_black_drake_makes_spells_hurt_more() {
    let hurt = |with_drake: bool| {
        let (mut s, [rad, _]) = passive_arena();
        if with_drake {
            let drake = s.spawn_demo_neutral_at(rad, NeutralKind::BlackDrake, arena_east(400));
            s.unit(drake).stop();
            s.advance(300.ms());
        }
        s.measure(rad, |s| {
            s.hero(rad).damage(200, DamageKind::Magical);
        })
        .damaged(rad)
        .total()
    };
    assert_eq!((hurt(false), hurt(true)), (146, 154));
}

#[test]
fn piercing_neutrals_hit_creeps_hard_and_heroes_soft() {
    let (mut s, [rad, _]) = passive_arena();
    let creep = s.spawn_demo_melee_creep(rad, Team::Radiant, arena_east(60));
    let harpy = s.spawn_demo_neutral_at(rad, NeutralKind::HarpyStorm, arena_east(-120));
    let def = NeutralKind::HarpyStorm.def();
    let (least, most) = (def.damage, def.damage + def.damage_spread);
    let (creep_armor, hero_armor) = (s.unit_view(creep).armor, s.view(rad).armor);
    let in_range = |taken, pct, armor| {
        (mitigate(least * pct / 100, DamageKind::Physical, armor, 0)
            ..=mitigate(most * pct / 100, DamageKind::Physical, armor, 0))
            .contains(&taken)
    };
    let to_creep = s
        .unit(harpy)
        .attack(creep)
        .until_hit_on(creep)
        .amounts_on(creep)[0];
    assert!(
        in_range(to_creep, 150, creep_armor),
        "{to_creep} to a creep"
    );
    let to_hero = s.unit(harpy).attack(rad).until_hit_on(rad).amounts_on(rad)[0];
    assert!(in_range(to_hero, 50, hero_armor), "{to_hero} to a hero");
}

#[test]
fn accuracy_lets_blows_through_evasion() {
    let run_misses = |kind: NeutralKind| {
        let (mut s, [rad, _]) = passive_arena();
        s.hero(rad).item(ItemId::BUTTERFLY).stop();
        let beast = s.spawn_demo_neutral_at(rad, kind, arena_east(250));
        let ev = s.measure(rad, |s| {
            s.unit(beast).attack(rad);
            s.advance(140.s());
        });
        let hits = ev.damaged(rad).kind(DamageKind::Physical).count();
        let misses = ev.misses().count();
        (misses, hits + misses)
    };
    let (plain, swings) = run_misses(NeutralKind::FelBeast);
    let (accurate, _) = run_misses(NeutralKind::SmallThunderLizard);
    assert!(swings >= 80, "enough swings: {swings}");
    assert!(
        accurate * 10 < plain * 8,
        "accurate={accurate}, plain={plain}"
    );
}

#[test]
fn an_odobenus_footman_strikes_armor_off_whoever_it_hits_for_four_seconds() {
    let (mut s, [rad, _]) = passive_arena();
    let armor0 = s.view(rad).armor;
    let footman = s.spawn_demo_neutral_at(rad, NeutralKind::OdobenusFootman, arena_east(100));
    s.unit(footman).attack(rad);
    s.wait_effect(rad, spell_fx(NeutralAbility::OdobenusBlight));
    s.unit(footman).stop();
    assert_eq!(s.view(rad).armor, armor0 - Fixed::from_int(2));

    s.advance(1.5.s());
    let second = s.spawn_demo_neutral_at(rad, NeutralKind::OdobenusFootman, arena_east(-100));
    s.unit(second).attack(rad).until_hit().stop();
    assert_eq!(s.view(rad).armor, armor0 - Fixed::from_int(2));
    s.advance(3.s());
    s.expect_effect(rad, spell_fx(NeutralAbility::OdobenusBlight));
    s.wait_for_effect_end(rad, spell_fx(NeutralAbility::OdobenusBlight), 2.s());
    assert_eq!(s.view(rad).armor, armor0);
}

#[test]
fn an_eimermole_cuts_the_restoration_of_enemies_near_it_and_two_do_not_stack() {
    let (mut s, [near, far, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .item(ItemId::HEALING_LOTUS)
            .pools(25, 100),
        Seat::rad(HeroId::SHADOW_FIEND)
            .east(1600)
            .item(ItemId::HEALING_LOTUS)
            .pools(25, 100),
        Seat::dire(HeroId::SHADOW_FIEND).east(800),
    ])
    .build();
    let e1 = s.spawn_demo_neutral_at(near, NeutralKind::Eimermole, arena_east(300));
    let e2 = s.spawn_demo_neutral_at(near, NeutralKind::Eimermole, arena_east(350));
    s.unit(e1).stop();
    s.unit(e2).stop();
    s.wait_effect(near, spell_fx(NeutralAbility::MinersAura));
    s.expect_no_effect(far, spell_fx(NeutralAbility::MinersAura));

    let ev = s.measure(near, |s| {
        s.hero(near).use_item(ItemId::HEALING_LOTUS).until_cast();
        s.hero(far).use_item(ItemId::HEALING_LOTUS).until_cast();
    });
    assert_eq!(
        ev.heals().on(near).total(),
        100,
        "20% restoration cut, once for two Eimermoles"
    );
    assert_eq!(
        ev.heals().on(far).total(),
        125,
        "full restoration out of reach"
    );
}

#[test]
fn an_ogre_seal_pup_slows_the_enemies_near_it_by_fifteen_percent() {
    let (mut s, [rad, _]) = passive_arena();
    assert_eq!(s.view(rad).move_speed, Fixed::from_int(305));
    let pup = s.spawn_demo_neutral_at(rad, NeutralKind::OgreSealPup, arena_east(400));
    s.unit(pup).stop();
    s.wait_effect(rad, spell_fx(NeutralAbility::SealDisapprovalAura));
    assert_eq!(
        s.view(rad).move_speed,
        Fixed::from_ratio(25925, 100),
        "15% slow"
    );
}

#[test]
fn controlled_seal_pups_slow_once_within_range_and_leave_an_immune_hero_at_full_speed() {
    let (mut s, [rad, outside, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_black_king_bar"),
        Seat::rad(HeroId::SHADOW_FIEND).east(-200),
        Seat::dire(HeroId::CHEN)
            .offset(1150, 200)
            .level(18)
            .max_abilities(),
    ])
    .passive()
    .build();
    let full = s.view(rad).move_speed;
    let _far_pup = s.persuade_neutral(dire, NeutralKind::OgreSealPup, arena_east(1150));
    let near_pup = s.persuade_neutral(dire, NeutralKind::OgreSealPup, arena_east(950));
    let fx = spell_fx(NeutralAbility::SealDisapprovalAura);
    s.wait_effect(rad, fx);
    let slowed_two = s.view(rad).move_speed;
    assert_eq!(
        s.view(rad).effects.iter().filter(|e| e.id == fx).count(),
        1,
        "non-stacking slow"
    );
    assert_eq!(slowed_two, Fixed::from_ratio(305 * 83, 100), "L4 slow");

    s.hero(dire).destroy(near_pup);
    s.advance(700.ms());
    assert_eq!(s.view(rad).move_speed, slowed_two, "non-stacking");
    assert_eq!(
        s.view(outside).move_speed,
        full,
        "outside 1200u controlled aura range"
    );

    s.hero(rad).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    assert_eq!(
        s.view(rad).move_speed,
        full,
        "debuff immunity suppresses slow"
    );
    s.expect_no_effect(rad, fx);
    s.wait_for_effect(rad, fx, 11.s());
    assert!(s.view(rad).move_speed < full);
}

#[test]
fn black_drake_aura_amplifies_banes_pure_brain_sap() {
    let sap = |drake_present: bool| -> i32 {
        let (mut s, [bane, axe]) = TestServer::arena([
            Seat::rad(HeroId::BANE).learn(AbilityId::BRAIN_SAP, 1),
            Seat::dire(HeroId::AXE).east(800),
        ])
        .at_game_time(0)
        .build();
        if drake_present {
            let near = s.view(axe).pos + Vec2::from_ints(0, 165);
            let _ = s.spawn_demo_neutral_at(bane, NeutralKind::BlackDrake, near);
            s.wait_until(0.5.s(), "Black Drake aura on Axe", |s| {
                s.view(axe).effects.iter().any(|e| {
                    effect_def(e.id)
                        .is_some_and(|d| d.key == "modifier_black_drake_magic_amplification")
                })
            });
        }
        let res = s
            .hero(bane)
            .cast_on(AbilityId::BRAIN_SAP, axe)
            .until_hit_on(axe);
        res.damaged(axe)
            .kind(DamageKind::Pure)
            .by_ability(AbilityId::BRAIN_SAP)
            .amounts()[0]
    };
    let (base, amp) = (sap(false), sap(true));
    assert!(
        amp > base,
        "Black Drake aura amplifies Brain Sap: {base} -> {amp}"
    );
}

#[test]
fn kobold_foreman_prospecting_stops_granting_gold_while_broken() {
    let (mut s, [lina, drow]) = TestServer::arena_duel_at(HeroId::LINA, HeroId::DROW_RANGER, 250);
    s.start_game();
    let foreman = s.spawn_demo_neutral_at(lina, NeutralKind::Kobold, arena_east(150));
    s.hero(lina)
        .item("item_helm_of_the_dominator")
        .use_item_on("item_helm_of_the_dominator", foreman);
    s.wait_until(0.5.s(), "Helm dominates Kobold", |s| {
        s.unit_view(foreman).team == Team::Radiant
    });
    s.apply_silver_edge_break_unit(drow, foreman);
    let measure_start = s.game_time();
    let before = s.player(lina).gold();
    s.advance(3.s());
    s.expect_status(foreman, StatusFlags::BROKEN);
    let broken_gold = s.player(lina).gold() - before;

    let (mut sb, [lina_b, _]) = TestServer::arena_duel_at(HeroId::LINA, HeroId::DROW_RANGER, 250);
    sb.start_game();
    sb.wait_until(5.s(), "align measurement window", |s| {
        s.game_time() >= measure_start
    });
    let before_b = sb.player(lina_b).gold();
    sb.advance(3.s());
    assert_eq!(broken_gold, sb.player(lina_b).gold() - before_b);
}

#[test]
fn frogmen_riverborn_aura_activates_inside_slardar_puddle() {
    let (mut s, [slardar, _]) = TestServer::arena([
        Seat::rad(HeroId::SLARDAR)
            .learn(AbilityId::SLITHEREEN_CRUSH, 1)
            .item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA).east(1400),
    ])
    .with_spectator()
    .at_game_time(35 * 60)
    .build();
    let (frog, frog_pos) = s.spawn_camp_neutral(slardar, NeutralKind::AncientFrog);
    s.hero(slardar)
        .at(frog_pos + Vec2::from_ints(-120, 0))
        .stop();
    s.hero(slardar)
        .use_item_on("item_helm_of_the_overlord", frog)
        .until_cast();
    s.wait_until(1.s(), "Overlord dominates Ancient Frog", |s| {
        s.unit_view(frog).team == Team::Radiant
    });
    s.hero(slardar).at(ARENA_WEST).stop();
    s.unit(frog).at(arena_east(80)).stop();
    s.advance(1.s());
    let dry_ms = s.unit_view(frog).move_speed;
    assert_eq!(
        s.view(slardar).move_speed,
        Fixed::from_int(hero_def(HeroId::SLARDAR).unwrap().unit.move_speed)
    );
    s.hero(slardar)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_cast();
    s.wait_until(1.5.s(), "Riverborn activates in puddle", |s| {
        s.unit_view(frog).move_speed > dry_ms
    });
}

#[test]
fn bitter_chill_does_not_reduce_an_ogre_seal_pups_attack_speed() {
    let (mut s, [tusk, cm, _]) = TestServer::arena([
        Seat::rad(HeroId::TUSK),
        Seat::rad(HeroId::CRYSTAL_MAIDEN).east(400),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .with_spectator()
    .passive()
    .build();
    let (pup, pup_pos) = s.spawn_camp_neutral(cm, NeutralKind::OgreSealPup);
    s.hero(cm)
        .at(pup_pos + Vec2::from_ints(200, 0))
        .root_self(10.s());
    s.hero(tusk)
        .at(pup_pos + Vec2::from_ints(-200, 0))
        .root_self(10.s());
    s.advance(200.ms());
    let near_as = s.unit_view(pup).attack_speed;
    s.hero(tusk).at(pup_pos + Vec2::from_ints(-800, 0));
    s.advance(250.ms());
    assert_eq!(near_as, s.unit_view(pup).attack_speed);
}

#[test]
fn forest_troll_high_priest_heal_amp_aura_outgoing_only_not_hp_regen() {
    let (mut s, [chen, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(6)
            .learn(AbilityId::HAND_OF_GOD, 1)
            .item("item_helm_of_the_dominator"),
        Seat::rad(HeroId::AXE).at(Vec2::from_ints(11_000, 5000)),
        Seat::dire(HeroId::SVEN).at(Vec2::from_ints(12_000, 9000)),
    ])
    .with_spectator()
    .build();
    let (priest, priest_pos) = s.spawn_camp_neutral(chen, NeutralKind::ForestTrollHighPriest);
    s.hero(chen)
        .at(priest_pos + Vec2::from_ints(1800, 0))
        .stop();
    s.advance(1.s());
    let regen_without = s.view(chen).hp_regen;

    s.hero(chen).at(priest_pos + Vec2::from_ints(120, 0)).stop();
    s.hero(chen)
        .use_item_on("item_helm_of_the_dominator", priest)
        .until_cast();
    s.wait_until(1.5.s(), "Chen dominated High Priest", |s| {
        s.unit_view(priest).team == Team::Radiant
    });
    s.advance(1.s());
    assert_eq!(
        s.view(chen).hp_regen,
        regen_without,
        "does not amplify passive hp_regen"
    );

    s.hero(axe).set_pools(20, 100);
    let healed = s
        .measure(axe, |s| {
            s.hero(chen).cast(AbilityId::HAND_OF_GOD).until_cast();
        })
        .heals()
        .on(axe)
        .total();
    assert_eq!(healed, 230, "+15% SOURCE amplifies 200 Hand of God to 230");
}

#[test]
fn tadpole_riverborn_aura_follows_tadpole_water_state_for_allies_in_radius() {
    // Dota (-500, 0) = Vec2(8716, 9216) is open river; (-800, -400) = Vec2(8416, 8816) is dry land
    // ~500u away (inside 1200u Riverborn Aura radius; MAP_HALF = 9216).
    let river_tad = Vec2::from_ints(8716, 9216);
    let river_ally = Vec2::from_ints(8796, 9216);
    let dry_bank = Vec2::from_ints(8416, 8816);
    let (mut s, [ally_wet, ally_dry, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(river_ally)
            .item("item_helm_of_the_dominator"),
        Seat::rad(HeroId::LINA).at(dry_bank),
        Seat::dire(HeroId::SVEN).at(Vec2::from_ints(9816, 9216)),
    ])
    .passive()
    .build();
    let tad = s.spawn_demo_neutral_at(ally_wet, NeutralKind::Tadpole, river_tad);
    s.unit(tad).stop();
    s.advance(100.ms());
    s.hero(ally_wet)
        .use_item_on("item_helm_of_the_dominator", tad)
        .until_cast();
    s.unit(tad).stop();
    s.advance(600.ms());

    // While Tadpole stands in water, both wet and dry allies within 1200u get +10% MS (290 -> 319).
    s.observe(ally_wet)
        .move_speed
        .assert_eq(Fixed::from_int(319));
    s.observe(ally_dry)
        .move_speed
        .assert_eq(Fixed::from_int(319));

    // When Tadpole moves onto dry land, Riverborn Aura shuts off even for the wet ally in river.
    s.unit(tad).at(Vec2::from_ints(8416, 8716)).stop();
    s.advance(700.ms());
    s.observe(ally_wet)
        .move_speed
        .assert_eq(Fixed::from_int(290));
    s.observe(ally_dry)
        .move_speed
        .assert_eq(Fixed::from_int(290));
}

#[test]
fn gnoll_assassin_envenomed_weapon_cuts_salve_not_mekansm_and_pierces_by_unit_class() {
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).east(-300),
        Seat::dire(HeroId::SVEN).east(250).level(10).items([
            "item_flask",
            "item_mekansm",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    let gnoll = s.spawn_demo_neutral_at(rad, NeutralKind::GnollAssassin, ARENA_WEST);
    let creep = s.spawn_demo_melee_creep(rad, Team::Dire, ARENA_WEST + Vec2::from_ints(200, -180));
    s.unit(gnoll).stop();
    s.unit(creep).stop();
    s.advance(100.ms());

    // Creep piercing: 150% vs melee creep (~34..37 dmg) vs 50% vs L10 Sven (~9..11 dmg).
    let m_creep = s.checkpoint();
    s.unit(gnoll).attack(creep).until_hit_on(creep);
    s.unit(gnoll).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_creep, creep)
        .by_attack()
        .assert_in(dotaoss_testkit::Interval::data(
            "Gnoll creep_piercing 150% vs melee creep",
            32..=39,
        ));
    s.observe(creep)
        .has_effect(spell_fx(NeutralAbility::EnvenomedWeapon))
        .assert_true();

    // Attack Sven: 50% creep_piercing + 2s Envenomed Weapon (-75% HP regen, does NOT cut Mekansm).
    let m_hero = s.checkpoint();
    s.unit(gnoll).attack(foe).until_hit_on(foe);
    s.unit(gnoll).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_hero, foe)
        .by_attack()
        .assert_in(dotaoss_testkit::Interval::data(
            "Gnoll creep_piercing 50% vs L10 Sven",
            8..=13,
        ));
    s.observe(foe)
        .has_effect(spell_fx(NeutralAbility::EnvenomedWeapon))
        .assert_true();

    // Mekansm instant heal (+275) is NOT reduced by -75% regen_reduction!
    s.hero(foe).set_vitals(Some(500), None);
    let hp_pre = s.observe(foe).hp;
    s.hero(foe).use_item("item_mekansm").until_cast();
    s.advance(100.ms());
    (s.observe(foe).hp - hp_pre).assert_in(dotaoss_testkit::Interval::data(
        "Mekansm heal unreduced under Gnoll Envenomed Weapon",
        245..=285,
    ));

    // After 2.2s, hero poison expires while creep poison (20s duration) is still active!
    s.advance(2.2.s());
    s.observe(foe)
        .has_effect(spell_fx(NeutralAbility::EnvenomedWeapon))
        .assert_false();
    s.observe(creep)
        .has_effect(spell_fx(NeutralAbility::EnvenomedWeapon))
        .assert_true();
}

#[test]
fn mud_golem_rock_destroy_splits_without_slowing_nearby_enemies() {
    // Live Dota 7029: `mud_golem_rock_destroy` shatters a dying Mud Golem into Shard Golems
    // with ZERO movement slow on nearby enemies (the KV `movespeed = -25` field is unused).
    use dotaoss_proto::DamageKind;
    use dotaoss_testkit::{ARENA_WEST, arena_offset};
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).at(ARENA_WEST),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    // Control: Lina has 290 base MS before killing Mud Golem.
    s.observe(lina).move_speed.assert_eq(Fixed::from_int(290));
    let golem = s.spawn_demo_neutral_at(lina, NeutralKind::MudGolem, arena_offset(100, 0));
    s.unit(golem).hold();
    s.advance(100.ms());

    // Kill Mud Golem cleanly 100u from Lina: live 7029 leaves Lina at full 290 MS!
    s.hero(lina).hit(golem, 5000, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(golem).alive.assert_false();
    s.observe(lina).move_speed.assert_eq(Fixed::from_int(290));
}

#[test]
fn ancient_frog_riverborn_aura_in_puddle_boosts_speed_and_spell_damage() {
    // Ancient Frog `frogmen_riverborn_aura` (rank 2 under Overlord = +12% MS & +12% outgoing dmg):
    // Inactive on dry land (east(400)); activates inside Scepter Slardar's puddle and boosts both
    // allied MS (+12%: 290 -> 324.8) and allied outgoing spell damage (R1 Dragon Slave 48 -> 54).
    use dotaoss_testkit::{Interval, arena_east, arena_offset};
    let (mut s, [slardar, lina, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SLARDAR)
            .at(arena_east(400))
            .level(10)
            .learn(AbilityId::SLITHEREEN_CRUSH, 4)
            .scepter()
            .item("item_helm_of_the_overlord"),
        Seat::rad(HeroId::LINA)
            .at(arena_offset(400, 140))
            .level(1)
            .learn(AbilityId::DRAGON_SLAVE, 1),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(850))
            .item("item_heart"),
    ])
    .passive()
    .build();

    let frog = s.spawn_demo_neutral_at(slardar, NeutralKind::AncientFrog, arena_east(520));
    s.unit(frog).hold();
    s.advance(200.ms());
    s.hero(slardar)
        .use_item_on("item_helm_of_the_overlord", frog)
        .until_cast();
    s.advance(900.ms());

    // Control on dry land (after initial aura linger expires): Lina has base 290 MS and R1 Dragon Slave deals 48.
    s.observe(lina).move_speed.assert_eq(Fixed::from_int(290));
    let m_dry = s.checkpoint();
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, pudge)
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_dry, pudge)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Control: dry-land R1 Dragon Slave (~48)",
            46..=50,
        ));

    // Slardar casts Scepter Slithereen Crush creating a puddle beneath Frog -> Riverborn Aura ON!
    s.hero(slardar)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_cast();
    s.advance(600.ms());
    // Rank 2 Riverborn Aura (+12% MS): Lina 290 * 1.12 = 324.8 (1624 / 5)!
    s.observe(lina).move_speed.assert_ratio(
        1624,
        5,
        "Rank-2 Riverborn Aura +12% MS on Lina = 324.8",
    );
    // Outgoing damage +12%: R1 Dragon Slave rises 48 -> 54!
    s.hero(lina).refresh_hero(true, true);
    let m_wet = s.checkpoint();
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, pudge)
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_wet, pudge)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Riverborn +12% outgoing spell damage (~54)",
            52..=57,
        ));
}

/// Live Dota 7.42a (`build 7029`): Small Thunder Lizard (`npc_dota_neutral_small_thunder_lizard`)
/// base stats, Wardrums Aura (`+25` AS, `0.50s` linger on leaving, disabled by Break), and
/// Prowler Acolyte (`npc_dota_neutral_prowler_acolyte`) base stats and Spawnlord Aura (`+9` HP/s
/// regen, `0.50s` linger, disabled by Break).
#[test]
fn small_thunder_lizard_and_prowler_acolyte_stats_auras_linger_and_break() {
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).east(-1800).passive(),
        Seat::dire(HeroId::AXE).east(-1600).passive(),
    ])
    .build();

    let stl = s.spawn_demo_neutral_at(rad, NeutralKind::SmallThunderLizard, arena_east(120));
    let pa = s.spawn_demo_neutral_at(rad, NeutralKind::ProwlerAcolyte, arena_east(-120));
    let ally = s.spawn_demo_neutral_at(rad, NeutralKind::Kobold, arena_east(220));
    for u in [stl, pa, ally] {
        s.unit(u).stop();
    }
    s.advance(200.ms());

    let wardrums = dotaoss_testkit::effect("modifier_big_thunder_lizard_wardrums_aura");
    let spawnlord = dotaoss_testkit::effect("modifier_spawnlord_aura_bonus");
    s.observe(ally).has_effect(wardrums).assert_true();
    s.observe(ally).has_effect(spawnlord).assert_true();

    // L1 Spawnlord Aura (+9 HP/s) + Kobold base (0.5/s) = 9.5/s -> +38 over 4s (280 - 180 = 100 -> 138).
    s.hero(foe).hit(ally, 180, DamageKind::Pure);
    s.advance(4.s());
    s.observe(ally)
        .hp
        .assert_in(dotaoss_testkit::Interval::data(
            "Kobold with L1 Spawnlord Aura (+9 HP/s) over 4s: 100 + ~38 = ~138",
            134..=142,
        ));

    // Stepping outside 1200u aura radius lingers both auras for 0.50s (present at +0.20s, gone at +0.75s).
    s.unit(ally).at(arena_east(1600)).stop();
    s.advance(200.ms());
    s.observe(ally).has_effect(wardrums).assert_true();
    s.observe(ally).has_effect(spawnlord).assert_true();
    s.advance(550.ms());
    s.observe(ally).has_effect(wardrums).assert_false();
    s.observe(ally).has_effect(spawnlord).assert_false();

    // Return near creeps and Break both -> both auras have IsBreakable = 1: on live Dota 7029,
    // aura modifiers remain on allies while Broken but their +9 HP/s regen effect is suppressed!
    s.unit(ally).at(arena_east(220)).stop();
    s.advance(200.ms());
    s.observe(ally).has_effect(wardrums).assert_true();
    s.observe(ally).has_effect(spawnlord).assert_true();
    s.hero(foe).control(stl, ControlKind::Break, 6.s());
    s.hero(foe).control(pa, ControlKind::Break, 6.s());
    s.advance(750.ms());
    s.observe(ally).has_effect(wardrums).assert_true();
    s.observe(ally).has_effect(spawnlord).assert_true();
    // Drop Kobold from ~140 HP by 60 -> ~80 HP, then advance 4s under Break:
    // base 0.5/s * 4s = +2 HP (vs +38 HP if Spawnlord Aura were still active!).
    s.hero(foe).hit(ally, 60, DamageKind::Pure);
    s.advance(4.s());
    s.observe(ally)
        .hp
        .assert_in(dotaoss_testkit::Interval::data(
            "Broken Prowler Acolyte suppresses +9 HP/s aura (~80 + 2 = ~82 vs ~118 unbroken)",
            76..=92,
        ));
}

/// Live Dota 7.42a (`build 7029`): Small Thunder Lizard's Wardrums Aura (`+25` AS), Prowler
/// Acolyte's Spawnlord Aura (`+9/10/11/12` HP/s), and Prowler Shaman's Desecrate (`-50%` base
/// armor) must each have a stat row in `effect_stat` for client tooltips and recordings.
#[test]
fn neutral_ancient_auras_and_desecrate_have_stat_rows_for_their_tooltips() {
    use dotaoss_core::{EffectStat, Laying, NeutralAbility, effect_stat};

    let wardrums = effect_stat(
        dotaoss_testkit::effect("modifier_big_thunder_lizard_wardrums_aura"),
        &Laying::unbonused(0).with_neutral(NeutralAbility::WarDrumsAura, 1),
    );
    let spawnlord = effect_stat(
        dotaoss_testkit::effect("modifier_spawnlord_aura_bonus"),
        &Laying::unbonused(0).with_neutral(NeutralAbility::ProwlerAura, 1),
    );
    let desecrate = effect_stat(
        dotaoss_testkit::effect("modifier_spawnlord_master_stomp"),
        &Laying::unbonused(0).with_neutral(NeutralAbility::Desecrate, 1),
    );

    assert_eq!(wardrums.map(|s| s.delta.attack_speed), Some(25));
    assert_eq!(spawnlord.map(|s| s.delta.hp_regen_hundredths), Some(900));
    assert!(
        desecrate.is_some_and(|s| s != EffectStat::ZERO),
        "expected non-zero stat row for Desecrate (-50% base armor), got {desecrate:?}"
    );
}

#[test]
fn forest_troll_berserker_stats_piercing_damage_class_and_break() {
    // Build 7029 `npc_dota_neutral_forest_troll_berserker`:
    //   HP 500, armor 1, dmg 28..37 (avg 32), MS 270, range 450, AS 125, BAT 2.0, regen 0.5.
    //   `creep_piercing`: 50% damage vs Heroes, 150% vs Lane Creeps, 35% vs Siege Creeps;
    //   Break does NOT disable `creep_piercing`.
    let (mut s, [rad, lina]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).east(-200),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(300)
            .item(dotaoss_proto::ItemId::HEART),
    ])
    .passive()
    .build();
    let troll = s.spawn_demo_neutral_at(rad, NeutralKind::ForestTrollBerserker, arena_east(0));
    s.unit(troll).hold();
    s.advance(100.ms());

    // Exact build 7029 base stats.
    s.observe_unit(troll).max_hp.assert_eq(500);
    s.observe_unit(troll).armor.assert_eq(Fixed::from_int(1));
    s.observe_unit(troll)
        .move_speed
        .assert_eq(Fixed::from_int(270));
    s.observe_unit(troll).attack_damage.assert_eq(32);

    // 1. Piercing 50% vs ranged L1 Lina (3.5 armor -> 0.82645, 0 melee block):
    //    28..37 * 0.50 * 0.82645 = 11.57..15.29 -> 11..=16.
    let m_h = s.checkpoint();
    s.unit(troll).attack(lina).until_hit_on(lina);
    s.unit(troll).hold();
    s.observe_damage_since(m_h, lina)
        .by_attack()
        .assert_in(dotaoss_testkit::Interval::data(
            "Forest Troll Berserker 50% Piercing vs 3.5-armor Lina (28..37 * 0.50 * 0.82645)",
            11..=16,
        ));

    // 2. Break does NOT disable `creep_piercing` (still 50% vs Hero -> 11..=16, NOT 23..=31)!
    s.break_passives(troll, 4.s());
    s.advance(100.ms());
    s.observe_unit(troll).broken.assert_true();
    let m_hb = s.checkpoint();
    s.unit(troll).attack(lina).until_hit_on(lina);
    s.unit(troll).hold();
    s.observe_damage_since(m_hb, lina)
        .by_attack()
        .assert_in(dotaoss_testkit::Interval::data(
            "Broken Forest Troll Berserker still deals 50% Piercing vs Lina",
            11..=16,
        ));

    // 3. Piercing 150% vs Dire lane melee creep (2 armor -> 100/112 = 0.89286):
    //    28..37 * 1.50 * 0.89286 = 37.5..49.6 -> 37..=50.
    let creep = s.spawn_demo_melee_creep(rad, Team::Dire, dotaoss_testkit::arena_offset(0, 220));
    s.unit(creep).hold();
    s.advance(100.ms());
    let m_c = s.checkpoint();
    s.unit(troll).attack(creep).until_hit_on(creep);
    s.unit(troll).hold();
    s.observe_damage_since(m_c, creep)
        .by_attack()
        .assert_in(dotaoss_testkit::Interval::data(
            "Forest Troll Berserker 150% Piercing vs 2-armor melee creep",
            37..=50,
        ));

    // 4. Piercing 35% vs Dire Siege creep (0 armor):
    //    28..37 * 0.35 = 9.8..12.95 -> 9..=13.
    let siege = s.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        dotaoss_proto::UnitKind::CreepSiege,
        dotaoss_proto::CreepTier::Normal,
        dotaoss_testkit::arena_offset(0, -220),
    );
    s.unit(siege).hold();
    s.advance(100.ms());
    let m_s = s.checkpoint();
    s.unit(troll).attack(siege).until_hit_on(siege);
    s.unit(troll).hold();
    s.observe_damage_since(m_s, siege)
        .by_attack()
        .assert_in(dotaoss_testkit::Interval::data(
            "Forest Troll Berserker 35% Piercing vs 0-armor Siege creep",
            9..=13,
        ));
}

#[test]
fn hellbear_smasher_death_throe_power_buffs_ally_hero_and_respects_break() {
    // Build 7029 `furbolg_enrage_damage`: when Hellbear Smasher dies, allied units within 700u
    // gain +60% base attack damage (`modifier_furbolg_enrage_damage`) for 5.0s, unless Broken.
    let (mut s, [rad, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .east(-200)
            .item("item_helm_of_the_dominator"),
        Seat::rad(HeroId::PUDGE).level(1).east(220),
        Seat::dire(HeroId::LINA).level(1).east(1200),
    ])
    .passive()
    .build();
    // Pudge L1 base avg dmg = 73 -> +60% = +43.8 -> 116..117.
    s.observe(ally).attack_damage.assert_eq(73);

    // 1. Unbroken Hellbear Smasher dies -> ally Pudge gains `modifier_furbolg_enrage_damage` (+60% -> 116..117).
    let bear = s.spawn_demo_neutral_at(rad, NeutralKind::PolarFurbolgUrsaWarrior, arena_east(60));
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on("item_helm_of_the_dominator", bear)
        .until_cast();
    s.advance(100.ms());
    s.unit(bear).hold();
    s.advance(100.ms());
    s.hero(rad).hit(bear, 5000, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(dotaoss_proto::EffectId(38))
        .assert_true();
    s.observe(ally)
        .attack_damage
        .assert_in(dotaoss_testkit::Interval::data(
            "Death Throe: Power +60% base damage on L1 Pudge (73 * 1.60 = 116.8)",
            116..=118,
        ));

    // Expires after 5.0s!
    s.advance(5.2.s());
    s.observe(ally)
        .has_effect(dotaoss_proto::EffectId(38))
        .assert_false();
    s.observe(ally).attack_damage.assert_eq(73);

    // 2. Broken Hellbear Smasher dies -> does NOT grant Death Throe: Power!
    s.hero(rad).refresh_hero(true, true);
    let bear2 = s.spawn_demo_neutral_at(rad, NeutralKind::PolarFurbolgUrsaWarrior, arena_east(60));
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on("item_helm_of_the_dominator", bear2)
        .until_cast();
    s.advance(100.ms());
    s.unit(bear2).hold();
    s.break_passives(bear2, 4.s());
    s.advance(100.ms());
    s.hero(rad).hit(bear2, 5000, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(dotaoss_proto::EffectId(38))
        .assert_false();
    s.observe(ally).attack_damage.assert_eq(73);
}

#[test]
fn doom_devoured_hellbear_smasher_triggers_death_throe_power_on_death() {
    // Live Dota 7029: when Doom devours a Hellbear Smasher (with Devour autocast ON) he steals
    // `polar_furbolg_ursa_warrior_thunder_clap` AND `furbolg_enrage_damage`. When Doom dies near
    // an allied hero, Death Throe: Power triggers and grants the ally +60% base attack damage.
    // Control: Doom stole Thunder Clap and can cast it on an enemy.
    let (mut s, [doom, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(10)
            .learn(AbilityId::DEVOUR, 4),
        Seat::rad(HeroId::PUDGE).level(1).east(200),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(350)
            .item(dotaoss_proto::ItemId::HEART),
    ])
    .passive()
    .build();
    let bear = s.spawn_demo_neutral_at(doom, NeutralKind::PolarFurbolgUrsaWarrior, arena_east(120));
    s.unit(bear).hold();
    s.advance(100.ms());

    // Devour Hellbear Smasher -> steals Thunder Clap + Death Throe: Power.
    s.hero(doom).cast_on(AbilityId::DEVOUR, bear).until_cast();
    s.advance(200.ms());
    s.observe(doom)
        .ability(NeutralAbility::ThunderClap.id())
        .level
        .assert_eq(1);
    s.observe(doom)
        .ability(NeutralAbility::DeathThroePower.id())
        .level
        .assert_eq(1);

    // Subject: kill Doom beside allied Pudge -> check if Death Throe: Power buffs Pudge!
    s.hero(foe).hit(doom, 9000, DamageKind::Pure);
    s.wait_death(doom);
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(dotaoss_proto::EffectId(38))
        .assert_true();
}

#[test]
fn hellbear_smasher_thunder_clap_has_a_stat_row_for_its_tooltip() {
    // Live Dota 7029 `polar_furbolg_ursa_warrior_thunder_clap`: -25% MS slow, -25 AS slow.
    let laying = dotaoss_core::Laying::unbonused(0).with_neutral(NeutralAbility::ThunderClap, 1);
    let stat = dotaoss_core::effect_stat(dotaoss_proto::EffectId(37), &laying)
        .map(|st| (st.delta.move_speed_bp, st.delta.attack_speed.into()));
    assert_eq!(stat, Some((-2500, -25)));
}

#[test]
fn hellbear_smasher_death_throe_power_has_a_stat_row_for_its_tooltip() {
    // Live Dota 7029 `furbolg_enrage_damage`: +60% base attack damage.
    let laying =
        dotaoss_core::Laying::unbonused(0).with_neutral(NeutralAbility::DeathThroePower, 1);
    let dmg_bp = dotaoss_core::effect_stat(dotaoss_proto::EffectId(38), &laying)
        .map(|st| st.delta.damage_bp);
    assert_eq!(dmg_bp, Some(6000));
}

/// `npc_dota_neutral_kobold` spawns with 280 HP, 0 armor, 290 MS, and 18..19 damage (avg 18),
/// and a dominated Kobold standing beside an allied hero does not suppress Kobold Cup's +10% MS.
#[test]
fn kobold_base_stats_and_kobold_cup_coexistence() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_helm_of_the_dominator")
            .neutral(
                1,
                "item_kobold_cup",
                Some(dotaoss_testkit::item("item_enhancement_brawny")),
            ),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .build();

    let kobold = s.spawn_demo_neutral_at(foe, NeutralKind::Kobold, arena_east(120));
    s.unit(kobold).hold();
    s.advance(100.ms());
    s.observe(kobold).max_hp.assert_eq(280);
    s.observe(kobold).armor.assert_eq(Fixed::ZERO);
    s.observe(kobold).move_speed.assert_eq(Fixed::from_int(290));
    s.observe(kobold).attack_damage.assert_eq(18);

    s.hero(mars)
        .use_item_on("item_helm_of_the_dominator", kobold)
        .until_cast();
    s.advance(200.ms());
    s.hero(mars).use_item("item_kobold_cup").until_cast();
    s.advance(400.ms());
    s.observe(mars).move_speed.assert_eq(Fixed::from_int(341));
}

#[test]
fn kobold_prospecting_aura_has_the_name_of_dota() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .with_spectator()
    .build();
    let kobold = s.spawn_demo_neutral_at(foe, NeutralKind::Kobold, arena_east(120));
    s.unit(kobold).hold();
    s.advance(100.ms());
    s.hero(mars)
        .use_item_on("item_helm_of_the_dominator", kobold)
        .until_cast();
    s.advance(400.ms());
    let keys: Vec<&str> = s
        .view(mars)
        .as_view()
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id).map(|def| def.key))
        .collect();
    assert!(
        keys.contains(&"modifier_kobold_tunneler_prospecting_aura_money"),
        "expected modifier_kobold_tunneler_prospecting_aura_money, got {keys:?}"
    );
}

#[test]
fn gnoll_assassin_gold_data_and_envenomed_weapon_poison() {
    // Live Dota 7.42a (build 7029) `npc_dota_neutral_gnoll_assassin_gold`:
    // base stats match Gnoll Assassin (400 HP, 25..27 dmg, 1 armor, 270 MS, 30 XP, 16..18 gold)
    // and carries `NeutralAbility::GoldUpgrade` (+200% HP -> 1200, +200% dmg -> 75..81, +100% gold
    // -> 32..36, +100% XP -> 60) plus `EnvenomedWeapon` (-75% hero HP regen for 2 s).
    let def = NeutralKind::GnollAssassinGold.def();
    assert_eq!(def.max_hp, 400);
    assert_eq!(def.damage, 25);
    assert_eq!(def.damage_spread, 2);
    assert_eq!(def.armor, 1);
    assert_eq!(def.move_speed, 270);
    assert_eq!(def.bounty_xp, 30);
    assert_eq!(def.bounty_gold.min, 16);
    assert!(
        NeutralKind::GnollAssassinGold
            .neutral()
            .abilities
            .contains(&NeutralAbility::GoldUpgrade)
    );
    assert!(
        NeutralKind::GnollAssassinGold
            .neutral()
            .abilities
            .contains(&NeutralAbility::EnvenomedWeapon)
    );
    let dotaoss_core::Spell::GoldUpgrade {
        buff,
        gold_pct,
        xp_pct,
    } = *NeutralAbility::GoldUpgrade.spell()
    else {
        panic!("expected Spell::GoldUpgrade");
    };
    assert_eq!(buff.get(dotaoss_core::Stat::MaxHpPct, 1), 200);
    assert_eq!(buff.get(dotaoss_core::Stat::DamagePct, 1), 200);
    assert_eq!(gold_pct, 200);
    assert_eq!(xp_pct, 200);

    // Envenomed Weapon on a live Gnoll Assassin reduces hero HP regen by 75% for 2 s.
    let (mut s, [lina, foe]) =
        TestServer::arena([Seat::rad(HeroId::LINA), Seat::dire(HeroId::SVEN).east(900)])
            .passive()
            .with_spectator()
            .build();
    let gnoll = s.spawn_demo_neutral_at(foe, NeutralKind::GnollAssassin, arena_east(250));
    s.advance(100.ms());
    let base_regen = s.view(lina).hp_regen;
    s.unit(gnoll).attack(lina);
    s.wait_effect(lina, spell_fx(NeutralAbility::EnvenomedWeapon));
    let poisoned_regen = s.view(lina).hp_regen;
    let expected = base_regen * Fixed::from_ratio(25, 100);
    let tol = Fixed::from_ratio(1, 1000);
    Interval::data(
        "Envenomed Weapon cuts HP regen by 75%",
        (expected - tol)..=(expected + tol),
    )
    .assert_contains(poisoned_regen, "poisoned HP regen");
}

#[test]
fn gnoll_envenomed_weapon_has_a_stat_row_for_its_regen_reduction() {
    let laying =
        dotaoss_core::Laying::unbonused(0).with_neutral(NeutralAbility::EnvenomedWeapon, 1);
    let row = dotaoss_core::effect_stat(spell_fx(NeutralAbility::EnvenomedWeapon), &laying);
    assert_eq!(row.map(|s| s.restoration_cut_bp), Some(7500));
}

#[test]
fn doom_devouring_odobenus_footman_applies_odobenus_blight_on_attack() {
    let (mut s, [doom, foe, ctrl_foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(10)
            .learn(AbilityId::DEVOUR, 4),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(10)
            .item("item_heart"),
        Seat::dire(HeroId::AXE)
            .offset(200, 400)
            .level(10)
            .item("item_heart"),
    ])
    .passive()
    .build();
    let foot_devour = s.spawn_demo_neutral_at(doom, NeutralKind::OdobenusFootman, arena_east(-150));
    let foot_ctrl = s.spawn_demo_neutral_at(
        doom,
        NeutralKind::OdobenusFootman,
        dotaoss_testkit::arena_offset(100, 400),
    );
    s.advance(100.ms());

    // Control: an Odobenus Footman's own attack applies -2 armor (5.25 -> 3.25) to ctrl_foe.
    s.observe(ctrl_foe)
        .armor
        .assert_in(dotaoss_testkit::Interval::data(
            "L10 Axe base armor before Odobenus Blight (5.25)",
            Fixed::from_ratio(515, 100)..=Fixed::from_ratio(535, 100),
        ));
    s.unit(foot_ctrl).attack(ctrl_foe).until_hit_on(ctrl_foe);
    s.unit(foot_ctrl).stop();
    s.observe(ctrl_foe)
        .has_effect(spell_fx(NeutralAbility::OdobenusBlight))
        .assert_true();
    s.observe(ctrl_foe)
        .armor
        .assert_in(dotaoss_testkit::Interval::data(
            "Odobenus Footman reduces target armor by 2 (5.25 -> 3.25)",
            Fixed::from_ratio(315, 100)..=Fixed::from_ratio(335, 100),
        ));

    // Doom devours Odobenus Footman, acquires odobenus_blight, and attacks foe -> must apply -2 armor.
    s.hero(doom)
        .cast_on(AbilityId::DEVOUR, foot_devour)
        .until_cast();
    s.advance(400.ms());
    s.observe(doom)
        .ability(NeutralAbility::OdobenusBlight.id())
        .level
        .assert_eq(1);
    s.hero(doom).attack(foe).until_hit_on(foe);
    s.hero(doom).stop();
    s.observe(foe)
        .has_effect(spell_fx(NeutralAbility::OdobenusBlight))
        .assert_true();
    s.observe(foe)
        .armor
        .assert_in(dotaoss_testkit::Interval::data(
            "Doom with devoured Odobenus Blight reduces target armor by 2 (5.25 -> 3.25)",
            Fixed::from_ratio(315, 100)..=Fixed::from_ratio(335, 100),
        ));
}

#[test]
fn odobenus_footman_blight_pierces_bkb_is_basic_dispellable_and_breakable() {
    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .items(["item_black_king_bar", "item_lotus_orb"]),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();
    let foot = s.spawn_demo_neutral_at(axe, NeutralKind::OdobenusFootman, arena_east(220));
    s.advance(100.ms());

    // Pierces BKB (Debuff Immunity) and reduces armor by 2 (15.25 -> 13.25).
    s.observe(axe)
        .armor
        .assert_in(dotaoss_testkit::Interval::data(
            "L10 Axe + Lotus Orb + BKB armor before Odobenus Blight (15.25)",
            Fixed::from_ratio(1515, 100)..=Fixed::from_ratio(1535, 100),
        ));
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.unit(foot).attack(axe).until_hit_on(axe);
    s.unit(foot).stop();
    s.observe(axe)
        .has_effect(spell_fx(NeutralAbility::OdobenusBlight))
        .assert_true();
    s.observe(axe)
        .armor
        .assert_in(dotaoss_testkit::Interval::data(
            "Odobenus Blight pierces BKB (-2 armor -> 13.25)",
            Fixed::from_ratio(1315, 100)..=Fixed::from_ratio(1335, 100),
        ));

    // Basic dispel (Lotus Orb) removes Odobenus Blight.
    s.hero(axe).use_item_on("item_lotus_orb", axe).until_cast();
    s.advance(300.ms());
    s.observe(axe)
        .has_effect(spell_fx(NeutralAbility::OdobenusBlight))
        .assert_false();

    // Break suppresses Odobenus Blight on subsequent hits.
    s.unit(foot).at(arena_east(220)).hold();
    s.break_passives(foot, 4.s());
    s.advance(100.ms());
    s.observe(foot).broken.assert_true();
    s.unit(foot).attack(axe).until_hit_on(axe);
    s.unit(foot).stop();
    s.observe(axe)
        .has_effect(spell_fx(NeutralAbility::OdobenusBlight))
        .assert_false();
}

#[test]
fn ancient_frog_mage_riverborn_aura_boosts_move_speed_and_spell_damage_in_water() {
    let water = dotaoss_core::DOTA_RUNE_SPOTS[0].at;
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(water + Vec2::from_ints(-200, 0))
            .level(10)
            .learn(AbilityId::DRAGON_SLAVE, 1)
            .item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::AXE)
            .at(water + Vec2::from_ints(100, 0))
            .level(10)
            .item("item_heart"),
    ])
    .passive()
    .build();
    let frog = s.spawn_demo_neutral_at(
        lina,
        NeutralKind::AncientFrogMage,
        water + Vec2::from_ints(-320, 0),
    );
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_helm_of_the_overlord", frog)
        .until_cast();
    s.advance(300.ms());

    // Move frog to dry ground first -> aura inactive, base MS = 290, unamped R1 Dragon Slave.
    s.unit(frog).at(ARENA_WEST).stop();
    s.advance(1.2.s());
    s.observe(lina)
        .has_effect(spell_fx(NeutralAbility::RiverbornAura))
        .assert_false();
    s.observe(lina).move_speed.assert_eq(Fixed::from_int(290));
    let m_dry = s.checkpoint();
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, water + Vec2::from_ints(100, 0))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_dry, axe)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .assert_in(dotaoss_testkit::Interval::data(
            "Dry R1 Dragon Slave without Riverborn Aura (47)",
            45..=49,
        ));

    // Move frog into river water -> Riverborn Aura activates (Overlord L2: +12% MS -> 324.8, +12% spell amp).
    s.hero(lina).refresh_hero(true, true);
    s.unit(frog).at(water).stop();
    s.advance(700.ms());
    s.observe(lina)
        .has_effect(spell_fx(NeutralAbility::RiverbornAura))
        .assert_true();
    s.observe(lina)
        .move_speed
        .assert_in(dotaoss_testkit::Interval::data(
            "Riverborn Aura boosts Lina MS in river water (290 * 1.12 = 324.8)",
            Fixed::from_int(318)..=Fixed::from_int(327),
        ));
    let m_wet = s.checkpoint();
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, water + Vec2::from_ints(100, 0))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_wet, axe)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .assert_in(dotaoss_testkit::Interval::data(
            "Riverborn-amped R1 Dragon Slave in river water (52)",
            50..=54,
        ));
}

#[test]
fn overlord_granite_golem_applies_level_2_aura_on_top_of_1900_min_hp() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(1)
            .item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::LION).east(2200),
    ])
    .passive()
    .build();

    let golem = s.spawn_demo_neutral_at(hero, NeutralKind::GraniteGolem, arena_east(200));
    s.unit(golem).stop();
    s.advance(300.ms());
    // Control: wild Granite Golem has 1500 * 1.16 = 1740 max HP from level-1 Granite Aura.
    s.observe(golem).max_hp.assert_eq(1740);

    // Dominating with Helm of the Overlord raises min HP to 1900 and upgrades Granite Aura to lv 2 (+17%):
    // live Dota 7029 gives 1900 * 1.17 = 2223 max HP.
    s.hero(hero)
        .use_item_on("item_helm_of_the_overlord", golem)
        .until_cast();
    s.advance(400.ms());
    s.observe(golem).max_hp.assert_eq(2223);
}

#[test]
fn kobold_taskmaster_speed_aura_tells_its_movement_speed() {
    use dotaoss_core::{Laying, StatDelta, effect_stat};
    use dotaoss_testkit::effect;

    // Control: Ogre Frostmage's Ice Armor slow has an effect_stat row.
    let ice_laying = Laying::unbonused(0).with_neutral(NeutralAbility::IceArmor, 1);
    assert!(effect_stat(effect("modifier_ogre_magi_frost_armor_slow"), &ice_laying).is_some());

    // Stock `kobold_taskmaster_speed_aura`: bonus_movement_speed = "12 13 14 16" -> +12% at rank 1.
    let laying = Laying::unbonused(0).with_neutral(NeutralAbility::SpeedAura, 1);
    let told = effect_stat(
        effect("modifier_kobold_taskmaster_speed_aura_bonus"),
        &laying,
    )
    .map(|stat| stat.delta);
    assert_eq!(
        told,
        Some(StatDelta {
            move_speed_bp: 1200,
            ..StatDelta::ZERO
        })
    );
}

#[test]
fn ogre_seal_pup_disapproval_aura_has_a_stat_row_for_its_tooltip() {
    // Live Dota 7029 (`ogre_seal_pup_disapproval_aura`): `modifier_ogre_seal_pup_disapproval`
    // slows enemies by 15/17/19/21% by neutral upgrade rank. `effect_stat` must expose a row
    // for its tooltip (currently returns None).
    let (mut s, [rad, _]) = passive_arena();
    let pup = s.spawn_demo_neutral_at(rad, NeutralKind::OgreSealPup, arena_east(400));
    s.unit(pup).stop();
    let fx = spell_fx(NeutralAbility::SealDisapprovalAura);
    s.wait_effect(rad, fx);
    // Control: the aura slows SF by 15% (305 -> 259.25).
    assert_eq!(s.view(rad).move_speed, Fixed::from_ratio(25925, 100));

    let told: Vec<Option<i32>> = (0..4)
        .map(|rank| {
            let laying = dotaoss_core::Laying::unbonused(rank)
                .with_neutral(NeutralAbility::SealDisapprovalAura, (rank + 1) as u8);
            dotaoss_core::effect_stat(fx, &laying).map(|stat| stat.delta.move_speed_bp)
        })
        .collect();
    assert_eq!(
        told,
        vec![Some(-1500), Some(-1700), Some(-1900), Some(-2100)]
    );
}

#[test]
fn black_drake_base_stats_magic_amp_aura_break_and_bkb_dormancy() {
    // Live Dota 7.42a build 7029 `npc_dota_neutral_black_drake`:
    //   max_hp 950, armor 2, move_speed 350, attack_damage 20..22 (avg 21), Ancient creep.
    //   `black_drake_magic_amplification_aura`: +5% spell damage taken in 1200u,
    //   disabled by Break (`IsBreakable = 1`), dormant under BKB (does not amplify spell damage).
    let (mut s, [sven, axe, ctrl]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(1)
            .at(ARENA_WEST)
            .item("item_silver_edge"),
        Seat::dire(HeroId::AXE)
            .level(1)
            .east(300)
            .item("item_heart")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE)
            .level(1)
            .east(2200)
            .item("item_heart"),
    ])
    .passive()
    .build();
    let drake = s.spawn_unit(
        sven,
        Team::Neutral,
        dotaoss_proto::DemoUnit::Neutral {
            id: NeutralKind::BlackDrake.id(),
        },
        arena_east(150),
    );
    s.unit(drake).hold();
    s.advance(600.ms());

    // Base stats check (7029 KV).
    s.observe(drake).max_hp.assert_eq(950);
    s.observe(drake).armor.assert_eq(Fixed::from_int(2));
    s.observe(drake).move_speed.assert_eq(Fixed::from_int(350));
    s.observe(drake).attack_damage.assert_eq(21);

    // Control vs Black Drake +5% spell amp: 400 Magic dmg on L1 Axe (27.25% MR):
    //   ctrl = 400 * 0.7275 = 291; under Black Drake = 291 * 1.05 = 305.55 (~305..306).
    let m0 = s.checkpoint();
    s.hero(sven).hit(ctrl, 400, DamageKind::Magical);
    s.hero(sven).hit(axe, 400, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m0, ctrl)
        .assert_in(dotaoss_testkit::Interval::data(
            "bare 400 * 0.7275 = 291",
            290..=292,
        ));
    s.observe_damage_since(m0, axe)
        .assert_in(dotaoss_testkit::Interval::data(
            "Black Drake +5% spell amp: 291 * 1.05 = 306",
            304..=307,
        ));

    // BKB suppresses Black Drake's spell amp (1000 * 0.7275 * 0.40 = 291, NOT +5% = 305).
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.advance(200.ms());
    let m_bkb = s.checkpoint();
    s.hero(sven).hit(axe, 1000, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, axe)
        .assert_in(dotaoss_testkit::Interval::data(
            "BKB suppresses Black Drake aura: 1000 * 0.7275 * 0.40 = 291",
            290..=292,
        ));

    // Wait for BKB to expire, then Silver Edge Break on Black Drake disables its +5% spell amp!
    s.advance(9.5.s());
    s.hero(sven).use_item("item_silver_edge").until_cast();
    s.advance(100.ms());
    s.hero(sven).attack(drake).until_hit_on(drake);
    s.hero(sven).hold();
    s.advance(1.s());
    s.observe(drake).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(sven).hit(axe, 400, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_brk, axe)
        .assert_in(dotaoss_testkit::Interval::data(
            "Broken Black Drake adds 0% amp: 400 * 0.7275 = 291",
            290..=292,
        ));
}

#[test]
fn grown_frog_mage_base_stats_riverborn_carrier_water_rule_break_and_devour() {
    // Live Dota 7.42a build 7029 `npc_dota_neutral_grown_frog_mage`:
    //   max_hp 900, max_mana 350, armor 3, move_speed 300, attack_damage 40..45 (avg 42).
    //   `frogmen_riverborn_aura`: checks carrier in water ONLY — wet frog buffs both wet ally
    //   and dry ally within 1200u (+10% MS & +10% outgoing spell/attack dmg); dry frog does NOT
    //   buff a wet ally. Disabled by Silver Edge Break. Doom Devour grants both abilities.
    let river_spot = Vec2::from_ints(8814, 9200); // Dota (-402, -16), river water
    let dry_bank = Vec2::from_ints(8250, 8650); // Dota (-966, -566), dry bank (~788u away)
    let (mut s, [ally_wet, ally_dry, doom, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(river_spot + Vec2::from_ints(150, 0))
            .learn(AbilityId::EARTH_SPIKE, 1),
        Seat::rad(HeroId::SVEN).level(1).at(dry_bank),
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .at(dry_bank + Vec2::from_ints(-180, 0))
            .learn(AbilityId::DEVOUR, 4),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .at(river_spot + Vec2::from_ints(300, 0))
            .item("item_heart")
            .item("item_silver_edge"),
    ])
    .passive()
    .build();
    let frog = s.spawn_unit(
        ally_wet,
        Team::Radiant,
        dotaoss_proto::DemoUnit::Neutral {
            id: NeutralKind::GrownFrogMage.id(),
        },
        river_spot,
    );
    s.unit(frog).hold();
    // Wait 1.5s (past any 0.5s spawn aura linger) to prove the river spot sustains Riverborn.
    s.advance(1.5.s());

    // Base stats (Riverborn self-buffs wet frog MS 300 -> 330).
    s.observe(frog).max_hp.assert_eq(900);
    s.observe(frog).max_mana.assert_eq(350);
    s.observe(frog).armor.assert_eq(Fixed::from_int(3));

    // Frog in water buffs BOTH wet ally (Lion 290 -> 319) AND dry ally on bank (Sven 325 -> 357.5).
    s.observe(ally_wet)
        .move_speed
        .assert_eq(Fixed::from_int(319));
    s.observe(ally_dry)
        .move_speed
        .assert_in(dotaoss_testkit::Interval::data(
            "Sven 325 * 1.10 = 357.5 MS on dry bank",
            Fixed::from_ratio(3570, 10)..=Fixed::from_ratio(3580, 10),
        ));

    // Riverborn +10% outgoing damage amplifies Lion Earth Spike R1 (105 * 1.10 * 0.73 = 84.3 vs bare 76.65).
    let m_wet = s.checkpoint();
    s.hero(ally_wet)
        .cast_on(AbilityId::EARTH_SPIKE, foe)
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_wet, foe)
        .by_ability(AbilityId::EARTH_SPIKE)
        .assert_in(dotaoss_testkit::Interval::data(
            "Riverborn +10% outgoing spell dmg: 105 * 1.10 * 0.73 = 84.3",
            83..=86,
        ));

    // Move frog onto dry bank -> wet ally in river loses Riverborn Aura (290 MS)!
    s.unit(frog).at(dry_bank + Vec2::from_ints(80, 0)).hold();
    s.advance(1.5.s());
    s.observe(frog).move_speed.assert_eq(Fixed::from_int(300));
    s.observe(ally_wet)
        .move_speed
        .assert_eq(Fixed::from_int(290));

    // Move frog back to river and Break it with Silver Edge -> Riverborn Aura disabled (290 MS).
    s.unit(frog).at(river_spot).hold();
    s.advance(1.5.s());
    s.observe(ally_wet)
        .move_speed
        .assert_eq(Fixed::from_int(319));
    s.hero(foe).use_item("item_silver_edge").until_cast();
    s.advance(100.ms());
    s.hero(foe).attack(frog).until_hit_on(frog);
    s.hero(foe).hold();
    s.advance(1.s());
    s.observe(frog).broken.assert_true();
    s.observe(ally_wet)
        .move_speed
        .assert_eq(Fixed::from_int(290));

    // Doom Devour on neutral Grown Frog Mage grants both Water Bubble Medium and Riverborn Aura.
    let wild_frog = s.spawn_unit(
        doom,
        Team::Neutral,
        dotaoss_proto::DemoUnit::Neutral {
            id: NeutralKind::GrownFrogMage.id(),
        },
        dry_bank + Vec2::from_ints(-80, 0),
    );
    s.unit(wild_frog).hold();
    s.advance(200.ms());
    s.hero(doom)
        .cast_on(AbilityId::DEVOUR, wild_frog)
        .until_cast();
    s.advance(300.ms());
    s.observe(doom)
        .ability(NeutralAbility::WaterBubbleMedium.id())
        .level
        .assert_eq(1);
    s.observe(doom)
        .ability(NeutralAbility::RiverbornAura.id())
        .level
        .assert_eq(1);
}

/// Black Dragon Splash Attack splashes raw attack damage (mitigated only by each secondary
/// target's own armor: ~111 on 3.5-armor Lina) rather than double-mitigating through the primary
/// target's armor (live Dota 7029 splashes post-armor primary damage = 37..38 on 3.5-armor Lina).
#[test]
fn black_dragon_splash_attack_scales_from_raw_attack_damage() {
    use dotaoss_testkit::Interval;

    let (mut s, [es, prim_unarmored, nbr_unarmored, prim_armored, nbr_armored]) =
        TestServer::arena([
            Seat::rad(HeroId::EARTHSHAKER).item("item_helm_of_the_overlord"),
            Seat::dire(HeroId::LINA)
                .east(540)
                .item("item_vitality_booster"),
            Seat::dire(HeroId::LINA)
                .east(620) // 80u from prim_unarmored
                .item("item_vitality_booster"),
            Seat::dire(HeroId::LINA).east(1120).items([
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_vitality_booster",
            ]),
            Seat::dire(HeroId::LINA)
                .east(1200) // 80u from prim_armored
                .item("item_vitality_booster"),
        ])
        .passive()
        .build();

    // Spawn Black Dragon at east(180) (> 300u acquisition range from prim_unarmored at east(540)
    // so it waits cleanly for our explicit attack order).
    let dragon = s.spawn_demo_neutral_at(es, NeutralKind::BlackDragon, arena_east(180));
    s.advance(100.ms());
    s.hero(es)
        .use_item_on("item_helm_of_the_overlord", dragon)
        .until_cast();
    s.advance(200.ms());

    // Control: attacking unarmored primary (~135 raw -> ~111 dmg on 3.5 armor Lina) splashes onto
    // unarmored neighbor at 80u.
    let m_ctrl = s.checkpoint();
    s.unit(dragon)
        .attack(prim_unarmored)
        .until_hit_on(prim_unarmored);
    s.unit(dragon).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, prim_unarmored)
        .by_attack()
        .assert_in(Interval::data(
            "Overlord Dragon vs 3.5 armor Lina (~111)",
            104..=119,
        ));
    s.observe_damage_since(m_ctrl, nbr_unarmored)
        .total()
        .assert_in(Interval::data(
            "Unarmored primary splash hits 80u neighbor",
            85..=120,
        ));

    // Attacking armored primary (+30 armor): splash mitigates only through neighbor's own 3.5 armor (~111),
    // not double-mitigated through primary's armor (live 7029 double-armor bug drops splash to 37..38).
    s.unit(dragon).at(arena_east(760));
    s.advance(1.5.s());
    let m_arm = s.checkpoint();
    s.unit(dragon)
        .attack(prim_armored)
        .until_hit_on(prim_armored);
    s.unit(dragon).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_arm, prim_armored)
        .by_attack()
        .assert_in(Interval::data(
            "Overlord Dragon vs 33.5 armor Lina (~45)",
            40..=50,
        ));
    s.observe_damage_since(m_arm, nbr_armored)
        .total()
        .expect_dota_bug(
            "dota-742a-7029-black-dragon-splash-double-armor",
            "Black Dragon splash mitigates once against secondary armor (~111); live 7029 double-mitigates through primary armor (~37)",
        )
        .assert_in(Interval::data(
            "Splash from raw attack onto 3.5 armor neighbor (~111)",
            104..=119,
        ));
}

/// Live Dota 7.42a: `modifier_black_dragon_dragonhide_aura_bonus` grants +3 armor to nearby
/// allies, which `effect_stat` should report for tooltips.
#[test]
fn black_dragon_dragonhide_aura_has_a_stat_row() {
    use dotaoss_core::{Laying, effect_stat};
    use dotaoss_proto::EffectId;

    let laying = Laying::unbonused(0).with_neutral(NeutralAbility::DragonhideAura, 1);
    let row = effect_stat(EffectId(41), &laying);
    assert_eq!(row.map(|s| s.delta.armor_tenths), Some(30));
}

#[test]
fn froglet_mage_riverborn_aura_boosts_move_speed_and_spell_damage_in_water_only() {
    // Froglet Mage `frogmen_riverborn_aura`: active ONLY in water (river or Slardar puddle),
    // grants +10% MS and +10% outgoing damage to allies within 1200u, and disappears after
    // leaving water.
    let river = Vec2::from_ints(8768, 9024);
    let aura_ef = dotaoss_testkit::effect("modifier_frogmen_riverborn_aura_bonus");
    let (mut s, [rad, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .at(river)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::rad(HeroId::LINA)
            .level(7)
            .learn(AbilityId::DRAGON_SLAVE, 4)
            .at(river + Vec2::from_ints(150, 0)),
        Seat::dire(HeroId::SVEN)
            .at(river + Vec2::from_ints(350, 0))
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let frog = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::FrogletMage,
        river + Vec2::from_ints(60, 0),
    );
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, frog)
        .until_cast();
    s.unit(frog).hold();
    s.advance(400.ms());
    s.observe(ally).has_effect(aura_ef).assert_true();
    // Lina base 290 MS * 1.10 = 319 MS!
    s.observe(ally).move_speed.assert_eq(Fixed::from_int(319));

    // +10% outgoing damage amplifies R4 Dragon Slave (245 * 1.10 * 0.73 = ~197 vs ~179 bare)!
    let m0 = s.checkpoint();
    s.hero(ally)
        .cast_on(AbilityId::DRAGON_SLAVE, foe)
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m0, foe)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .assert_in(dotaoss_testkit::Interval::data(
            "R4 Dragon Slave with +10% Riverborn Aura outgoing damage (~197)",
            193..=201,
        ));

    // Move Froglet Mage onto dry ground (ARENA_WEST): aura lingers then disappears!
    s.unit(frog).at(ARENA_WEST).hold();
    s.hero(ally).refresh_hero(true, true);
    s.advance(1.6.s());
    s.observe(ally).has_effect(aura_ef).assert_false();
    s.observe(ally).move_speed.assert_eq(Fixed::from_int(290));
    let m1 = s.checkpoint();
    s.hero(ally)
        .cast_on(AbilityId::DRAGON_SLAVE, foe)
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .assert_in(dotaoss_testkit::Interval::data(
            "R4 Dragon Slave on dry land without Riverborn Aura (~179)",
            175..=183,
        ));
}

#[test]
fn satyr_hellcaller_unholy_aura_is_disabled_by_break() {
    // Live Dota 7029: breaking a Satyr Hellcaller (Silver Edge / Break) disables its +3.0 HP/s
    // Unholy Aura regeneration bonus on nearby allies (Lion 5.30 -> 2.30 HP/s).
    let (mut s, [rad, ally, _dire]) = TestServer::arena([
        Seat::rad(HeroId::CHEN).at(ARENA_WEST),
        Seat::rad(HeroId::LION).east(200),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .build();

    let bare_regen = s.view(ally).hp_regen;
    let satyr = s.dominate_neutral(rad, NeutralKind::SatyrHellcaller, ARENA_WEST);
    s.advance(200.ms());
    // Control: Unholy Aura adds +3.0 HP/s to nearby allied Lion before Break.
    let tol = Fixed::from_raw(64);
    let buffed = bare_regen + Fixed::from_int(3);
    Interval::data(
        "Unholy Aura +3 HP/s before Break",
        (buffed - tol)..=(buffed + tol),
    )
    .assert_contains(s.view(ally).hp_regen, "HP regen before Break");

    // Break the Satyr Hellcaller -> Unholy Aura bonus must drop to 0 (back to bare_regen).
    s.unit(satyr).break_passives(3.s());
    s.advance(1.s());
    Interval::data(
        "Unholy Aura disabled by Break",
        (bare_regen - tol)..=(bare_regen + tol),
    )
    .assert_contains(s.view(ally).hp_regen, "HP regen after Break");
}

#[test]
fn satyr_hellcaller_unholy_aura_tells_its_health_regen() {
    // Live Dota 7029: `modifier_satyr_hellcaller_unholy_aura_bonus` grants +3 / +5 / +7 / +11 HP/s
    // across neutral ability ranks 1..=4.
    let id = dotaoss_testkit::effect("modifier_satyr_hellcaller_unholy_aura_bonus");
    let told = [0, 1, 2, 3].map(|rank| {
        let laying = dotaoss_core::Laying::unbonused(rank)
            .with_neutral(NeutralAbility::UnholyAura, (rank + 1) as u8);
        dotaoss_core::effect_stat(id, &laying).map(|stat| {
            Fixed::from_ratio(i32::from(stat.delta.hp_regen_tenths()), 10) + stat.hp_regen
        })
    });
    assert_eq!(told, [3, 5, 7, 11].map(|v| Some(Fixed::from_int(v))));
}

#[test]
#[ignore = "pv3 RED: status resistance shortens the poison"]
fn envenomed_weapon_lasts_its_two_seconds_on_a_status_resistant_hero() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(7),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item(ItemId::HEART)
            .item("item_sange_and_yasha"),
    ])
    .passive()
    .build();
    let assassin = s.dominate_neutral(lion, NeutralKind::GnollAssassin, arena_east(120));
    s.unit(assassin).attack(foe).until_hit();
    s.unit(assassin).stop();
    let poison = spell_fx(NeutralAbility::EnvenomedWeapon);
    s.observe(foe).has_effect(poison).assert_true();
    s.advance(1.8.s());
    s.observe(foe).has_effect(poison).assert_true();
    s.advance(400.ms());
    s.observe(foe).has_effect(poison).assert_false();
}

/// A Sven struck by two creeps of `kind` of one enemy Chen, half a second apart.
fn sven_struck_by_two(kind: NeutralKind) -> (TestServer, SeatHandle) {
    let (mut s, [chen, foe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN).level(25).east(-400),
        Seat::dire(HeroId::SVEN)
            .level(20)
            .east(300)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    let first = s.persuade_neutral(chen, kind, arena_offset(150, 100));
    s.hero(chen).refresh_hero(true, true);
    let second = s.persuade_neutral(chen, kind, arena_offset(150, -100));
    s.hero(foe).at(arena_east(300)).hold();
    s.unit(first).at(arena_offset(180, 100));
    s.unit(second).at(arena_offset(180, -100));
    s.unit(first).attack(foe).until_hit();
    s.unit(first).stop();
    s.unit(second).attack(foe).until_hit();
    s.unit(second).stop();
    (s, foe)
}

#[test]
#[ignore = "pv3 RED: two Ghosts slow twice as much"]
fn frost_attacks_of_two_ghosts_slow_no_more_than_one() {
    let (s, foe) = sven_struck_by_two(NeutralKind::Ghost);
    let chill = spell_fx(NeutralAbility::FrostAttack);
    s.observe(foe).has_effect(chill).assert_true();
    // 25% off Sven's 325.
    assert_eq!(s.view(foe).move_speed, Fixed::from_ratio(24375, 100));
}

#[test]
#[ignore = "pv3 RED: every Assassin lays a poison of its own"]
fn envenomed_weapons_of_two_assassins_leave_one_poison() {
    let (s, foe) = sven_struck_by_two(NeutralKind::GnollAssassin);
    let poison = spell_fx(NeutralAbility::EnvenomedWeapon);
    assert_eq!(s.view(foe).effect_count(poison), 1);
}

#[test]
#[ignore = "pv3 RED: the poison kills"]
fn envenomed_weapon_leaves_its_victim_with_one_health() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(20).offset(-500, 500),
        Seat::dire(HeroId::SVEN).east(3000),
    ])
    .passive()
    .at_game_time(20 * 60)
    .build();
    let assassin = s.dominate_neutral(lion, NeutralKind::GnollAssassin, arena_east(0));
    let creep = s.spawn_demo_melee_creep(lion, Team::Dire, arena_east(300));
    s.unit(creep).hold();
    s.unit(assassin).attack(creep).until_hit();
    s.unit(assassin).stop();
    s.observe(creep)
        .has_effect(spell_fx(NeutralAbility::EnvenomedWeapon))
        .assert_true();
    s.set_unit_hp(creep, 60);
    s.advance(8.0.s());
    let left = s.try_unit_view(creep).map(|unit| unit.hp);
    assert!(
        left.is_some_and(|health| health > 0),
        "the poison spends its last health and no more: {left:?}"
    );
}
