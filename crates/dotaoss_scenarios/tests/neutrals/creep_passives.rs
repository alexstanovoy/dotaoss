//! Neutral passives, auras, on-attack effects, death throes, and neutral status interactions.

use dotaoss_core::{CAMPS, NeutralAbility, NeutralKind, effect_def, hero_def, mitigate, rules};
use dotaoss_proto::{
    AbilityId, ControlKind, DamageKind, EntityId, Fixed, HeroId, ItemId, StatusFlags, Team, Ticks,
    Vec2,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east};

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
            if broken { 0 } else { 120 }
        );
        s.expect_no_effect(outsider, spell_fx(NeutralAbility::DeathThroeRush));
    }
}

#[test]
fn a_dying_mud_golem_splits_into_shards_that_walk_home_and_slow_the_hero() {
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
    s.expect_effect(rad, spell_fx(NeutralAbility::ShardSplit));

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
