//! Neutral passives, auras, on-attack effects, death throes, and neutral status interactions:
//! camp aura 800u cap vs controlled aura reach, level precedence & linger, Break interactions,
//! Dragonhide stacking, Packleader + Rally damage formula, Riverborn water gating, Disarm,
//! Alpha Wolf PRD crits, Black Dragon splash, Hellbear death throe, Mud Golem shard split,
//! Marshmage Water Bubble soak/burst/expiry mend, Wildkin Tempest burn gradient, Prowler
//! Petrify wild 90% HP gate vs owned exemption, Gnoll poison, Ghost frost slow, Prowler
//! lifesteal hero vs creep, Black Drake magic amp, Piercing multipliers, War Drums accuracy,
//! Odobenus Blight armor debuff, Eimermole restoration cut, and Ogre Seal Pup slow + BKB.

use bota_core::{CAMPS, DOTA_ID, NeutralAbility, NeutralKind, mitigate, rules};
use bota_proto::{
    ControlKind, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, UnitHandle, ms, secs,
};

fn passive_arena() -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
        ])
        .build()
}

use super::spell_fx;

/// Applies Silver Edge Break to `target` using `attacker` (`Shadow Walk` + attack).
fn apply_silver_edge_break(s: &mut TestServer, attacker: SeatHandle, target: UnitHandle) {
    let target_pos = s.unit_view(target).pos;
    s.hero(attacker)
        .at(target_pos + Vec2::from_ints(-180, 0))
        .item("item_silver_edge");
    s.hero(attacker)
        .use_item("item_silver_edge")
        .until_cast_within(secs(2.0));
    s.advance(ms(400));
    s.hero(attacker).attack(target);
    s.wait_until(secs(3.0), "Silver Edge applies Break", |s| {
        s.unit_view(target).has_effect(EffectId::BROKEN)
    });
    s.hero(attacker).stop();
}

#[test]
fn an_aura_reaches_allies_as_far_as_a_neutral_camp_aura_does_and_never_stacks() {
    // 1. Wild Team::Neutral camp aura cap (800u despite 1200u KV radius): spawn an Ogre Seal Pup
    //    or Rock Golem camp (1200u KV enemy aura) or Kobold Taskmaster camp (1200u KV speed aura)
    //    and confirm allies inside camp receive +12% once, while a hero at 700u vs 900u from a
    //    wild Ogre Seal Pup camp experiences the 800u camp cap.
    let (mut s, [rad, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .with_spectator()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let (pup, pup_pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::OgreSealPup);
    let _ = pup;
    // Pick a landing spot at ~650u (inside NEUTRAL_AURA_RADIUS=800) and ~1000u (outside 800u,
    // inside 1200u KV radius).
    let mut inside_spot = None;
    let mut outside_spot = None;
    for (dx, dy) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
        let candidate_in = pup_pos + Vec2::from_ints(dx * 650, dy * 650);
        s.hero(rad).at(candidate_in).stop();
        let landed_in = s.view(rad).pos;
        let d_in = landed_in.distance_squared(pup_pos);
        if d_in <= rules::units(760).squared_raw() && d_in >= rules::units(250).squared_raw() {
            inside_spot = Some(landed_in);
        }
        let candidate_out = pup_pos + Vec2::from_ints(dx * 1000, dy * 1000);
        s.hero(rad).at(candidate_out).stop();
        let landed_out = s.view(rad).pos;
        let d_out = landed_out.distance_squared(pup_pos);
        if d_out >= rules::units(850).squared_raw() && d_out <= rules::units(1150).squared_raw() {
            outside_spot = Some(landed_out);
        }
    }
    let inside = inside_spot.expect("open landing inside 800u of camp");
    let outside = outside_spot.expect("open landing between 850u and 1150u of camp");
    s.hero(rad).at(inside).stop();
    s.wait_until(secs(1.0), "wild camp aura hits within 800u", |s| {
        s.view(rad)
            .has_effect(spell_fx(NeutralAbility::SealDisapprovalAura))
    });
    s.hero(rad).at(outside).stop();
    s.wait_for_effect_end(
        rad,
        spell_fx(NeutralAbility::SealDisapprovalAura),
        secs(1.5),
    );

    // 2. Non-stacking Speed Aura: two Kobold Taskmasters give one +12% bonus (290 -> 324.8),
    //    and each Taskmaster wears it too.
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
    s2.advance(ms(300));
    let base = Fixed::from_int(290);
    assert!(
        (s2.unit_view(near).move_speed - Fixed::from_ratio(3248, 10))
            .raw
            .abs()
            <= 150,
        "12% speed aura (~324.8): got {:?}",
        s2.unit_view(near).move_speed
    );
    assert_eq!(
        s2.unit_view(far).move_speed,
        base,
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
        s2.unit_view(second).move_speed,
        "each foreman wears it too"
    );
}

#[test]
fn the_stronger_aura_lingers_out_before_the_weaker_takes_over() {
    // Chen L18 + Shard Holy Persuasion sets SpeedAura to L2 (+13% MS -> 344.65 on SF), while Helm
    // of the Dominator keeps SpeedAura at L1 (+12% MS -> 341.6 on SF).
    let (mut s, [chen, dom, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST + Vec2::from_ints(-300, 0))
                .level(18)
                .max_abilities()
                .shard(),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(-100, 0)),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    let strong_foreman = s.persuade_neutral(
        chen,
        NeutralKind::KoboldTaskmaster,
        ARENA_WEST + Vec2::from_ints(-250, 0),
    );
    let weak_foreman = s.dominate_neutral(
        dom,
        NeutralKind::KoboldTaskmaster,
        ARENA_WEST + Vec2::from_ints(-150, 0),
    );
    s.hero(ally).stop();
    s.advance(ms(300));
    let strong_ms = s.view(ally).move_speed;
    let lv2_expected = Fixed::from_ratio(305 * 113, 100);
    let lv1_expected = Fixed::from_ratio(305 * 112, 100);
    assert!(
        (strong_ms - lv2_expected).raw.abs() <= 200,
        "level-2 aura active: got {strong_ms:?}, expected ~{lv2_expected:?}"
    );

    // Move stronger foreman far away: its +13% lingers for 0.5s before +12% takes over.
    s.unit(strong_foreman)
        .at(ARENA_WEST + Vec2::from_ints(-2500, 0));
    s.advance(ms(150));
    assert!(
        (s.view(ally).move_speed - lv2_expected).raw.abs() <= 200,
        "stronger aura lingers before dropping: {:?}",
        s.view(ally).move_speed
    );
    s.advance(ms(550));
    let _ = weak_foreman;
    assert!(
        (s.view(ally).move_speed - lv1_expected).raw.abs() <= 200,
        "weaker aura holds after linger ends: got {:?}, expected ~{lv1_expected:?}",
        s.view(ally).move_speed
    );
}

#[test]
fn of_two_foremen_the_higher_level_holds_whichever_reaches_last() {
    let (mut s, [chen, dom, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST + Vec2::from_ints(-300, 0))
                .level(18)
                .max_abilities()
                .shard(),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(-100, 0)),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    let stronger = s.persuade_neutral(
        chen,
        NeutralKind::KoboldTaskmaster,
        ARENA_WEST + Vec2::from_ints(-250, 0),
    );
    // Spawn weaker foreman AFTER stronger so it iterates later every tick.
    let weaker = s.dominate_neutral(
        dom,
        NeutralKind::KoboldTaskmaster,
        ARENA_WEST + Vec2::from_ints(-150, 0),
    );
    let _ = (stronger, weaker);
    s.hero(ally).stop();
    s.advance(ms(300));
    let lv2_expected = Fixed::from_ratio(305 * 113, 100);
    assert!(
        (s.view(ally).move_speed - lv2_expected).raw.abs() <= 200,
        "higher level aura holds despite weaker reaching last: {:?}",
        s.view(ally).move_speed
    );
}

#[test]
fn a_break_leaves_the_granite_aura_and_the_tempest_be() {
    let (mut s, [rad, dire]) = passive_arena();
    let golem = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::GraniteGolem,
        ARENA_WEST + Vec2::from_ints(500, 0),
    );
    let ally = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(650, 0),
    );
    s.unit(golem).stop();
    s.unit(ally).stop();
    s.advance(ms(200));
    let boosted_hp = s.unit_view(ally).max_hp;
    assert!(
        boosted_hp > NeutralKind::Kobold.def().max_hp,
        "Granite Aura boosts ally max HP before Break"
    );

    // Silver Edge Break on Granite Golem does NOT disable Granite Aura (not breakable).
    apply_silver_edge_break(&mut s, rad, golem);
    s.advance(ms(700));
    assert!(s.unit_view(golem).has_effect(EffectId::BROKEN));
    assert!(
        s.unit_view(ally)
            .has_effect(spell_fx(NeutralAbility::GraniteAura)),
        "broken Granite Golem's aura holds"
    );
    assert_eq!(s.unit_view(ally).max_hp, boosted_hp);

    // Wildkin Tornado's Tempest is likewise unbreakable and continues slowing/burning enemies.
    let wildkin = s.dominate_neutral(
        rad,
        NeutralKind::Wildkin,
        ARENA_EAST + Vec2::from_ints(1100, 0),
    );
    let dire_pos = s.view(dire).pos;
    s.unit(wildkin)
        .cast_on(
            NeutralAbility::Tornado.id(),
            dire_pos + Vec2::from_ints(-100, 0),
        )
        .until_cast_within(secs(2.0));
    s.advance(ms(400));
    assert!(
        s.view(dire).has_effect(spell_fx(NeutralAbility::Tempest)),
        "Tempest aura applies to enemy hero"
    );
}

#[test]
fn a_broken_bearers_aura_stays_on_its_allies_doing_nothing_until_the_break_lifts() {
    let (mut s, [rad, _]) = passive_arena();
    let ally = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(-400, 0),
    );
    s.unit(ally).stop();
    s.advance(ms(100));
    let base = s.unit_view(ally).move_speed;
    assert_eq!(
        base,
        Fixed::from_int(290),
        "dry-ground Kobold base speed is 290"
    );
    let foreman = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::KoboldTaskmaster,
        ARENA_WEST + Vec2::from_ints(-200, 0),
    );
    s.unit(foreman).stop();
    s.advance(ms(200));
    assert!(s.unit_view(ally).move_speed > base);

    apply_silver_edge_break(&mut s, rad, foreman);
    s.advance(ms(200));
    assert!(
        s.unit_view(ally)
            .has_effect(spell_fx(NeutralAbility::SpeedAura)),
        "aura stays on while bearer is broken"
    );
    assert_eq!(
        s.unit_view(ally).move_speed,
        base,
        "and does nothing while broken"
    );

    // Once Silver Edge Break lifts (4s), Speed Aura resumes (+12% -> ~324.8).
    s.wait_until(secs(5.0), "Break lifts on foreman", |s| {
        !s.unit_view(foreman).has_effect(EffectId::BROKEN)
    });
    s.advance(ms(200));
    assert!(
        (s.unit_view(ally).move_speed - Fixed::from_ratio(3248, 10))
            .raw
            .abs()
            <= 150,
        "aura resumes after Break lifts: {:?}",
        s.unit_view(ally).move_speed
    );
}

#[test]
fn an_aura_of_the_enemy_side_reaches_the_hero_and_dragonhide_stacks() {
    let (mut s, [rad, _]) = passive_arena();
    let bare = s.view(rad).armor;
    let g1 = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::RockGolem,
        ARENA_WEST + Vec2::from_ints(450, 0),
    );
    let g2 = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::RockGolem,
        ARENA_WEST + Vec2::from_ints(550, 0),
    );
    let d1 = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::BlackDragon,
        ARENA_WEST + Vec2::from_ints(1500, 0),
    );
    let d2 = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::BlackDragon,
        ARENA_WEST + Vec2::from_ints(1600, 0),
    );
    for u in [g1, g2, d1, d2] {
        s.unit(u).stop();
    }
    s.advance(ms(300));
    assert_eq!(
        s.view(rad).armor,
        bare - Fixed::from_int(3),
        "two Rock Golems take one aura's 3 armor"
    );
    assert!(
        !s.view(rad)
            .has_effect(spell_fx(NeutralAbility::DragonhideAura))
    );
    assert_eq!(
        s.unit_view(d1).armor,
        Fixed::from_int(4 + 3 + 3),
        "each Black Dragon's Dragonhide (+3) stacks on base 4 armor"
    );
}

#[test]
fn packleaders_percent_takes_only_the_main_damage_and_rally_comes_on_top() {
    let (mut s, [rad, _]) = passive_arena();
    let mut skeletons = Vec::new();
    for n in 0..5 {
        let sk = s.spawn_demo_neutral_at(
            rad,
            NeutralKind::SkeletonWarrior,
            ARENA_WEST + Vec2::from_ints(400 + 60 * n, 0),
        );
        s.unit(sk).stop();
        skeletons.push(sk);
    }
    let wolf = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::AlphaWolf,
        ARENA_WEST + Vec2::from_ints(300, 0),
    );
    s.unit(wolf).stop();
    s.advance(ms(300));

    let def = NeutralKind::SkeletonWarrior.def();
    let v = s.unit_view(skeletons[0]);
    let expected_min = def.damage + def.damage * 20 / 100 + 5 * 2;
    let expected_spread = def.damage_spread + def.damage_spread * 20 / 100;
    assert_eq!(
        (
            v.attack_damage_min,
            v.attack_damage_max - v.attack_damage_min
        ),
        (expected_min, expected_spread),
        "20% of base damage & spread, plus 2 flat damage per Rally skeleton"
    );
}

#[test]
fn rally_adds_two_damage_for_every_skeleton_standing_together() {
    let (mut s, [rad, _]) = passive_arena();
    let mut skeletons = Vec::new();
    for n in 0..3 {
        let sk = s.spawn_demo_neutral_at(
            rad,
            NeutralKind::SkeletonWarrior,
            ARENA_WEST + Vec2::from_ints(400 + 60 * n, 0),
        );
        s.unit(sk).stop();
        skeletons.push(sk);
    }
    s.advance(ms(300));
    let base = NeutralKind::SkeletonWarrior.def().damage;
    assert_eq!(
        s.unit_view(skeletons[0]).attack_damage_min,
        base + 6,
        "three skeletons add +6 Rally damage"
    );
    s.hero(rad).destroy(skeletons[2]);
    s.advance(ms(700));
    assert_eq!(
        s.unit_view(skeletons[0]).attack_damage_min,
        base + 4,
        "one fewer takes its +2 away after aura linger"
    );
}

#[test]
fn riverborn_works_only_for_a_bearer_standing_in_the_water() {
    let wet = CAMPS.iter().find(|c| c.flooded).expect("flooded camp").pos;
    let dry = CAMPS.iter().find(|c| !c.flooded).expect("dry camp").pos;
    let (mut s, [rad, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(wet + Vec2::from_ints(0, -300)),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let frog = s.spawn_demo_neutral_at(rad, NeutralKind::Tadpole, wet);
    let friend = s.spawn_demo_neutral_at(rad, NeutralKind::Kobold, wet + Vec2::from_ints(150, 0));
    s.unit(frog).stop();
    s.unit(friend).stop();
    s.advance(ms(300));
    assert!(
        s.unit_view(friend)
            .has_effect(spell_fx(NeutralAbility::RiverbornAura)),
        "active in the stream"
    );
    s.unit(frog).at(dry).stop();
    s.unit(friend).at(dry + Vec2::from_ints(150, 0)).stop();
    s.advance(ms(700));
    assert!(
        !s.unit_view(friend)
            .has_effect(spell_fx(NeutralAbility::RiverbornAura)),
        "inactive on dry ground"
    );
}

#[test]
fn a_disarmed_neutral_takes_nothing_on_and_stands() {
    let (mut s, [rad, _]) = TestServer::builder()
        .map(DOTA_ID)
        .with_spectator()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.start_game();
    let (kobold, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::Kobold);
    s.hero(rad).at(pos + Vec2::from_ints(0, -100)).stop();
    s.hero(rad).control(kobold, ControlKind::Disarm, secs(2.5));
    let mark = s.checkpoint();
    s.advance(secs(2.0));
    assert!(
        !s.events_for(rad).since(mark).damaged(rad).any(),
        "disarmed wild neutral takes nothing on"
    );
    // Wait past disarm expiry: daytime proximity wakes the wild neutral to attack.
    s.wait_until(secs(4.0), "neutral attacks after disarm expires", |s| {
        s.events_for(rad).since(mark).damaged(rad).any()
    });
}

#[test]
fn the_alpha_wolf_crits_one_blow_in_five_in_dotas_runs() {
    let (mut s, [rad, _]) = passive_arena();
    s.hero(rad).stop();
    let wolf = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::AlphaWolf,
        ARENA_WEST + Vec2::from_ints(100, 0),
    );
    let armor = s.view(rad).armor;
    let max_plain = mitigate(48, DamageKind::Physical, armor, 0);
    s.unit(wolf).attack(rad);

    let mark = s.checkpoint();
    // Keep Radiant topped up periodically so immortal 1-HP clamp never suppresses Damaged events.
    for _ in 0..24 {
        s.hero(rad).refresh_hero(false, true);
        s.advance(secs(2.5));
    }
    let hits = s
        .events_for(rad)
        .since(mark)
        .damaged(rad)
        .kind(DamageKind::Physical)
        .amounts();
    assert!(hits.len() >= 25, "enough swings: {}", hits.len());
    let strikes: Vec<bool> = hits.iter().map(|&amt| amt > max_plain).collect();
    assert!(strikes.iter().any(|&c| c), "some blows are crits");
    for window in strikes.windows(18) {
        assert!(
            window.iter().any(|&c| c),
            "PRD 20% guarantees a crit within 18 swings"
        );
    }
    let crits = strikes.iter().filter(|&&c| c).count();
    assert!(
        crits * 10 >= strikes.len() && crits * 10 <= strikes.len() * 3,
        "about one in five: {crits} of {}",
        strikes.len()
    );
}

#[test]
fn a_dragons_blow_splashes_the_ones_beside_the_struck_and_no_further() {
    let (mut s, [struck, beside, away, _dire]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(900, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    for h in [struck, beside, away] {
        s.hero(h).stop();
    }
    let dragon = s.spawn_demo_neutral_at(
        struck,
        NeutralKind::BlackDragon,
        ARENA_WEST + Vec2::from_ints(-300, 0),
    );
    let mark = s.checkpoint();
    s.unit(dragon).attack(struck);
    s.wait_until(secs(4.0), "dragon lands attacks on struck", |s| {
        s.events_for(struck).since(mark).damaged(struck).count() >= 2
    });
    assert!(s.events_for(struck).since(mark).damaged(struck).any());
    assert!(
        s.events_for(struck).since(mark).damaged(beside).any(),
        "hero 120u beside struck takes splash damage"
    );
    assert!(
        !s.events_for(struck).since(mark).damaged(away).any(),
        "hero 900u away takes none"
    );
}

#[test]
fn a_hellbears_death_enrages_its_partner_unless_it_was_broken() {
    for broken in [false, true] {
        let (mut s, [rad, _]) = passive_arena();
        let bear = s.spawn_demo_neutral_at(
            rad,
            NeutralKind::PolarFurbolgChampion,
            ARENA_WEST + Vec2::from_ints(400, 0),
        );
        let partner = s.spawn_demo_neutral_at(
            rad,
            NeutralKind::PolarFurbolgUrsaWarrior,
            ARENA_WEST + Vec2::from_ints(600, 0),
        );
        let outsider = s.spawn_demo_neutral_at(
            rad,
            NeutralKind::Kobold,
            ARENA_WEST + Vec2::from_ints(1400, 0),
        );
        for u in [bear, partner, outsider] {
            s.unit(u).stop();
        }
        if broken {
            apply_silver_edge_break(&mut s, rad, bear);
        }
        let before_as = s.unit_view(partner).attack_speed;
        s.hero(rad).damage_on(bear, 1000, DamageKind::Pure);
        s.advance(ms(150));
        assert!(s.try_unit_view(bear).is_none(), "bear died");
        let after_as = s.unit_view(partner).attack_speed;
        assert_eq!(
            after_as - before_as,
            if broken { 0 } else { 120 },
            "broken={broken}: partner attack speed delta"
        );
        assert!(
            !s.unit_view(outsider)
                .has_effect(spell_fx(NeutralAbility::DeathThroeRush))
        );
    }
}

#[test]
fn a_dying_mud_golem_splits_into_shards_that_walk_home_and_slow_the_hero() {
    let (mut s, [rad, _]) = TestServer::builder()
        .map(DOTA_ID)
        .with_spectator()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.start_game();
    let (golem, home) = s.spawn_isolated_camp_neutral(rad, NeutralKind::MudGolem);
    // Daytime proximity + one real hero attack wakes the Mud Golem; walk toward map center.
    let to_center = Vec2::from_ints(8000, 8000) - home;
    let step_x = if to_center.x.to_int() >= 0 { 1 } else { -1 };
    let step_y = if to_center.y.to_int() >= 0 { 1 } else { -1 };
    s.hero(rad)
        .at(home + Vec2::from_ints(step_x * 110, step_y * 110))
        .stop();
    s.hero(rad).attack(golem);
    s.wait_until(secs(3.0), "hero wakes golem", |s| {
        s.unit_view(golem).hp < s.unit_view(golem).max_hp
    });
    s.hero(rad)
        .move_to(home + Vec2::from_ints(step_x * 450, step_y * 450));
    s.wait_until(secs(6.0), "golem chases at least 200u from home", |s| {
        s.full_view()
            .neutral_creeps(NeutralKind::MudGolem)
            .any(|u| {
                let d_home = u.pos.distance_squared(home);
                d_home > rules::units(200).squared_raw()
                    && d_home < rules::units(1200).squared_raw()
            })
    });
    let golem_pos = s
        .full_view()
        .neutral_creeps(NeutralKind::MudGolem)
        .min_by_key(|u| u.pos.distance_squared(home))
        .expect("chasing MudGolem")
        .pos;
    let before_shards: Vec<EntityId> = s
        .full_view()
        .neutral_creeps(NeutralKind::MudGolemSplit)
        .map(|u| u.id)
        .collect();
    s.hero(rad)
        .at(golem_pos + Vec2::from_ints(step_x * 110, 0))
        .stop();
    s.hero(rad).damage_on(golem, 1000, DamageKind::Pure);
    s.advance(ms(150));

    let shards: Vec<EntityId> = s
        .full_view()
        .neutral_creeps(NeutralKind::MudGolemSplit)
        .map(|u| u.id)
        .filter(|id| !before_shards.contains(id))
        .collect();
    assert_eq!(shards.len(), 2, "two Shard Golems spawn");
    for &sh in &shards {
        assert_eq!(s.full_view().unit(sh).unwrap().max_hp, 250);
    }
    assert!(
        s.view(rad).has_effect(spell_fx(NeutralAbility::ShardSplit)),
        "nearby hero is slowed by Shard Split"
    );

    // Move hero out of aggro range so shards leash back toward camp home.
    let before = s.full_view().unit(shards[0]).unwrap().pos;
    s.hero(rad).at(home + Vec2::from_ints(0, -1800)).stop();
    s.wait_until(secs(8.0), "shards walk back toward camp home", |s| {
        s.full_view()
            .unit(shards[0])
            .is_some_and(|u| u.pos.distance_squared(home) < before.distance_squared(home))
    });
}

#[test]
fn a_bubble_soaks_magic_and_bursts_into_a_mend() {
    let (mut s, [rad, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.hero(rad).stop();
    s.hero(ally).stop();
    let mage = s.persuade_neutral(
        rad,
        NeutralKind::AncientFrogMage,
        ARENA_WEST + Vec2::from_ints(120, 0),
    );
    s.hero(rad).set_pools(50, 100);
    s.hero(ally).set_pools(50, 100);
    s.unit(mage)
        .cast_on(NeutralAbility::WaterBubbleLarge.id(), rad)
        .until_cast_within(secs(2.0));
    s.wait_for_effect(rad, spell_fx(NeutralAbility::WaterBubbleLarge), secs(1.0));

    let hp0 = s.view(rad).hp;
    let ally_hp0 = s.view(ally).hp;
    // First 100 magical damage is completely absorbed by the Water Bubble barrier.
    let barrier_before: u32 = s.view(rad).barriers.iter().map(|b| b.remaining).sum();
    assert!(
        barrier_before >= 200,
        "Water Bubble barrier active: {barrier_before}"
    );
    s.hero(rad).damage(100, DamageKind::Magical);
    assert!(s.view(rad).hp >= hp0, "first 100 magic soaked");

    // Heavy magical damage bursts the remaining barrier, leaking a bit and healing wearer & nearby ally.
    let burst_raw = ((barrier_before * 100 / 60).clamp(300, 900)) as u16;
    s.hero(rad).damage(burst_raw, DamageKind::Magical);
    s.advance(ms(100));
    assert!(
        !s.view(rad)
            .has_effect(spell_fx(NeutralAbility::WaterBubbleLarge)),
        "bubble burst after heavy magic hit"
    );
    assert!(
        s.view(ally).hp >= ally_hp0 + 95,
        "burst healed nearby ally too (~half barrier): before={ally_hp0}, after={}",
        s.view(ally).hp
    );
    // Wearer also receives the burst heal (minus whatever small overflow leaked past the shield).
    assert!(
        s.view(rad).hp > hp0,
        "burst healed wearer: before={hp0}, after={}",
        s.view(rad).hp
    );
}

#[test]
fn a_bubble_that_runs_out_mends_the_unit_it_was_on() {
    let (mut s, [chen, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    let mage = s.persuade_neutral(
        chen,
        NeutralKind::GrownFrogMage,
        ARENA_WEST + Vec2::from_ints(80, 0),
    );
    s.hero(ally).set_pools(50, 100);
    let hp_before = s.view(ally).hp;
    s.unit(mage)
        .cast_on(NeutralAbility::WaterBubbleMedium.id(), ally)
        .until_cast_within(secs(2.0));
    s.wait_for_effect(ally, spell_fx(NeutralAbility::WaterBubbleMedium), secs(1.0));
    s.wait_for_effect_end(
        ally,
        spell_fx(NeutralAbility::WaterBubbleMedium),
        secs(10.0),
    );
    // Half of the 150 barrier (+75 HP) plus ~8s natural regen.
    assert!(
        s.view(ally).hp >= hp_before + 75,
        "expired WaterBubbleMedium healed half of 150 barrier: before={hp_before}, after={}",
        s.view(ally).hp
    );
}

#[test]
fn a_tempest_burns_harder_at_its_centre_and_slows() {
    let burn_at = |apart: i32| {
        let (mut s, [rad, dire]) = passive_arena();
        let center = ARENA_EAST + Vec2::from_ints(800, 0);
        s.hero(rad).at(center + Vec2::from_ints(-600, 0)).stop();
        s.hero(dire).at(center + Vec2::from_ints(apart, 0)).stop();
        let wildkin =
            s.dominate_neutral(rad, NeutralKind::Wildkin, center + Vec2::from_ints(-350, 0));
        let base_ms = s.view(dire).move_speed;
        let mark = s.checkpoint();
        s.unit(wildkin)
            .cast_on(NeutralAbility::Tornado.id(), center)
            .until_cast_within(secs(2.0));
        s.advance(secs(2.0));
        let dmg = s
            .events_for(dire)
            .since(mark)
            .damaged(dire)
            .kind(DamageKind::Magical)
            .total();
        let slowed = s.view(dire).move_speed < base_ms;
        (dmg, slowed)
    };
    let (centre, slowed) = burn_at(50);
    let (rim, rim_slowed) = burn_at(550);
    let (outside, outside_slowed) = burn_at(700);
    assert!(slowed && rim_slowed && !outside_slowed);
    assert!(
        centre > rim * 2,
        "centre burns >2x rim: centre={centre}, rim={rim}"
    );
    assert!(rim > 0 && outside == 0, "rim={rim}, outside={outside}");
}

#[test]
fn a_prowler_shaman_below_ninety_percent_roots_and_burns_its_target() {
    // 1. Wild Team::Neutral Prowler Shaman below 90% HP roots and burns target.
    {
        let (mut s, [rad, _]) = TestServer::builder()
            .map(DOTA_ID)
            .with_spectator()
            .all_vision(true)
            .immortal_heroes(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        let (shaman, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::ProwlerShaman);
        s.hero(rad).at(pos + Vec2::from_ints(100, 0)).stop();
        let half_hp = (s.unit_view(shaman).max_hp / 2) as u16;
        s.hero(rad).damage_on(shaman, half_hp, DamageKind::Pure);
        // Wake shaman with a quick attack then stop.
        s.hero(rad).attack(shaman);
        s.wait_until(secs(6.0), "wild Prowler Shaman petrifies hero", |s| {
            s.view(rad).statuses.bits & StatusFlags::ROOTED != 0
        });
        let stood = s.view(rad).pos;
        let mark = s.checkpoint();
        s.hero(rad).move_to(pos + Vec2::from_ints(-900, 0));
        s.advance(secs(1.0));
        assert_eq!(s.view(rad).pos, stood, "rooted hero cannot walk");
        let burn: i32 = s
            .events_for(rad)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    amount,
                    inflictor: Some(Inflictor::Ability(ab)),
                    ..
                } if ab == NeutralAbility::Petrify.id() => Some(amount),
                _ => None,
            })
            .sum();
        assert!(burn >= 40, "petrify burns over time: {burn}");
        s.wait_for_status_end(rad, StatusFlags::ROOTED, secs(3.0));
        s.advance(ms(500));
        assert_ne!(s.view(rad).pos, stood, "free, hero walks away");
    }

    // 2. Contrast: player-controlled Prowler Shaman is exempt from the wild 90% HP gate and
    //    petrifies even at 100% HP.
    {
        let (mut s, [rad, dire]) = passive_arena();
        s.hero(rad).stop();
        s.hero(dire).at(ARENA_WEST + Vec2::from_ints(350, 0)).stop();
        let owned_shaman = s.dominate_neutral(
            dire,
            NeutralKind::ProwlerShaman,
            ARENA_WEST + Vec2::from_ints(220, 0),
        );
        assert_eq!(
            s.unit_view(owned_shaman).hp,
            s.unit_view(owned_shaman).max_hp
        );
        s.unit(owned_shaman).attack(rad);
        s.wait_for_status(rad, StatusFlags::ROOTED, secs(4.0));
    }
}

#[test]
fn a_gnoll_poison_ticks_every_second_and_cuts_regeneration() {
    // At minute 20, camp Gnoll Assassin upgrades Envenomed Weapon above level 1 (0 -> 40 DPS).
    let (mut s, [rad, _]) = TestServer::builder()
        .map(DOTA_ID)
        .with_spectator()
        .all_vision(true)
        .immortal_heroes(true)
        .at_game_time(20 * 60)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let (gnoll, pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::GnollAssassin);
    let clean_regen = s.view(rad).hp_regen;
    s.hero(rad).at(pos + Vec2::from_ints(0, -180)).stop();
    let mark = s.checkpoint();
    s.wait_until(secs(8.0), "upgraded gnoll poison ticks twice", |s| {
        s.events_for(rad)
            .since(mark)
            .damaged(rad)
            .kind(DamageKind::Magical)
            .count()
            >= 2
    });
    let _ = gnoll;
    assert_ne!(
        s.view(rad).statuses.bits & StatusFlags::DOT,
        0,
        "view reports poison as DOT"
    );
    assert!(
        s.view(rad).hp_regen < clean_regen,
        "gnoll poison cuts regeneration: clean={clean_regen:?}, poisoned={:?}",
        s.view(rad).hp_regen
    );
}

#[test]
fn a_ghost_chills_whoever_it_strikes() {
    let (mut s, [rad, _]) = passive_arena();
    s.hero(rad).stop();
    let free = s.view(rad).move_speed;
    assert_eq!(free, Fixed::from_int(305));
    let ghost = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::Ghost,
        ARENA_WEST + Vec2::from_ints(300, 0),
    );
    s.unit(ghost).attack(rad);
    s.wait_for_effect(rad, spell_fx(NeutralAbility::FrostAttack), secs(4.0));
    assert!(
        (s.view(rad).move_speed - Fixed::from_ratio(22875, 100))
            .raw
            .abs()
            <= 150,
        "25% chill slow: {:?}",
        s.view(rad).move_speed
    );
    assert_ne!(
        s.view(rad).statuses.bits & StatusFlags::SLOWED,
        0,
        "view reports chill as SLOWED"
    );
}

#[test]
fn a_prowler_aura_mends_its_bearer_by_a_share_of_what_it_deals() {
    let (mut s, [rad, _]) = passive_arena();
    s.hero(rad).stop();
    let acolyte = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::ProwlerAcolyte,
        ARENA_WEST + Vec2::from_ints(100, 0),
    );
    let half = (s.unit_view(acolyte).max_hp / 2) as u16;
    s.hero(rad).damage_on(acolyte, half, DamageKind::Pure);
    let hp_before = s.unit_view(acolyte).hp;
    let mark = s.checkpoint();
    s.unit(acolyte).attack(rad);
    s.wait_until(secs(6.0), "acolyte lands 3 attacks on hero", |s| {
        s.events_for(rad).since(mark).damaged(rad).count() >= 3
    });
    let dmg_total = s.events_for(rad).since(mark).damaged(rad).total();
    let hp_gained = s.unit_view(acolyte).hp - hp_before;
    // 9% lifesteal from hero attacks plus minor natural regen.
    assert!(
        hp_gained >= dmg_total * 8 / 100,
        "acolyte lifesteals ~9% off hero: dmg={dmg_total}, hp_gained={hp_gained}"
    );
}

#[test]
fn a_prowler_aura_mends_its_bearer_six_tenths_as_much_off_a_creep() {
    let (mut s, [rad, _]) = passive_arena();
    s.hero(rad).stop();
    s.create_creeps(rad, false, ARENA_WEST + Vec2::from_ints(300, 0));
    let all_creeps: Vec<EntityId> = s
        .view_of(rad)
        .units()
        .filter(|u| {
            u.team == Team::Radiant
                && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        })
        .map(|u| u.id)
        .collect();
    let creep = all_creeps[0];
    for &extra in &all_creeps[1..] {
        s.hero(rad).destroy(Target::Unit(extra));
    }
    s.hero(rad)
        .control(Target::Unit(creep), ControlKind::Disarm, secs(15.0));
    let creep_pos = s.view_of(rad).unit(creep).unwrap().pos;
    let acolyte = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::ProwlerAcolyte,
        creep_pos + Vec2::from_ints(100, 0),
    );
    let half = (s.unit_view(acolyte).max_hp / 2) as u16;
    s.hero(rad).damage_on(acolyte, half, DamageKind::Pure);
    let hp_before = s.unit_view(acolyte).hp;
    let mark = s.checkpoint();
    s.unit(acolyte).attack(Target::Unit(creep));
    s.wait_until(secs(6.0), "acolyte strikes disarmed creep 3 times", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .filter(|e| matches!(e.kind, EventKind::Damaged { target, .. } if target == creep))
            .count()
            >= 3
    });
    let creep_dmg: i32 = s
        .events_for(rad)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == creep => Some(amount),
            _ => None,
        })
        .sum();
    let hp_gained = s.unit_view(acolyte).hp - hp_before;
    assert!(
        hp_gained >= creep_dmg * 4 / 100,
        "acolyte lifesteals (~5.4%) off creep: dmg={creep_dmg}, hp_gained={hp_gained}"
    );
}

#[test]
fn a_black_drake_makes_spells_hurt_more() {
    let hurt = |with_drake: bool| {
        let (mut s, [rad, _]) = passive_arena();
        s.hero(rad).stop();
        if with_drake {
            let drake = s.spawn_demo_neutral_at(
                rad,
                NeutralKind::BlackDrake,
                ARENA_WEST + Vec2::from_ints(400, 0),
            );
            s.unit(drake).stop();
            s.advance(ms(300));
        }
        let mark = s.checkpoint();
        s.hero(rad).damage(200, DamageKind::Magical);
        s.events_for(rad).since(mark).damaged(rad).total()
    };
    let plain = hurt(false);
    let amplified = hurt(true);
    // 200 * 0.73 = 146; with Black Drake +5% spell amp: 146 * 1.05 = 153.3 -> 154 reported.
    assert_eq!(plain, 146);
    assert_eq!(amplified, 154);
}

#[test]
fn piercing_neutrals_hit_creeps_hard_and_heroes_soft() {
    let (mut s, [rad, _]) = passive_arena();
    s.hero(rad).stop();
    s.create_creeps(rad, false, ARENA_WEST + Vec2::from_ints(60, 0));
    let creep = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("Radiant melee creep")
        .id;
    let harpy = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::HarpyStorm,
        ARENA_WEST + Vec2::from_ints(-120, 0),
    );
    let def = NeutralKind::HarpyStorm.def();
    let (least, most) = (def.damage, def.damage + def.damage_spread);
    let creep_armor = s.view_of(rad).unit(creep).unwrap().armor;
    let hero_armor = s.view(rad).armor;
    let in_range = |taken, pct, armor| {
        (mitigate(least * pct / 100, DamageKind::Physical, armor, 0)
            ..=mitigate(most * pct / 100, DamageKind::Physical, armor, 0))
            .contains(&taken)
    };

    let mark_c = s.checkpoint();
    s.unit(harpy).attack(Target::Unit(creep));
    s.wait_until(secs(4.0), "harpy hits creep", |s| {
        s.events_for(rad)
            .since(mark_c)
            .all()
            .any(|e| matches!(e.kind, EventKind::Damaged { target, .. } if target == creep))
    });
    let to_creep = s
        .events_for(rad)
        .since(mark_c)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == creep => Some(amount),
            _ => None,
        })
        .unwrap();
    assert!(
        in_range(to_creep, 150, creep_armor),
        "{to_creep} to a creep"
    );

    let mark_h = s.checkpoint();
    s.unit(harpy).attack(rad);
    s.wait_until(secs(4.0), "harpy hits hero", |s| {
        s.events_for(rad).since(mark_h).damaged(rad).any()
    });
    let to_hero = *s
        .events_for(rad)
        .since(mark_h)
        .damaged(rad)
        .amounts()
        .first()
        .unwrap();
    assert!(in_range(to_hero, 50, hero_armor), "{to_hero} to a hero");
}

#[test]
fn accuracy_lets_blows_through_evasion() {
    let run_misses = |kind: NeutralKind| {
        let (mut s, [rad, _]) = passive_arena();
        s.hero(rad).stop().item(ItemId::BUTTERFLY);
        let beast = s.spawn_demo_neutral_at(rad, kind, ARENA_WEST + Vec2::from_ints(250, 0));
        let mark = s.checkpoint();
        s.unit(beast).attack(rad);
        s.advance(secs(140.0));
        let hits = s
            .events_for(rad)
            .since(mark)
            .damaged(rad)
            .kind(DamageKind::Physical)
            .count();
        let misses = s
            .events_for(rad)
            .since(mark)
            .all()
            .filter(|e| matches!(e.kind, EventKind::Missed { .. }))
            .count();
        (misses, hits + misses)
    };
    let (plain, swings) = run_misses(NeutralKind::FelBeast);
    let (accurate, _) = run_misses(NeutralKind::SmallThunderLizard);
    assert!(swings >= 80, "enough swings: {swings}");
    assert!(
        accurate * 10 < plain * 8,
        "War Drums accuracy cuts misses: accurate={accurate}, plain={plain}"
    );
}

#[test]
fn an_odobenus_footman_strikes_armor_off_whoever_it_hits_for_four_seconds() {
    let (mut s, [rad, _]) = passive_arena();
    s.hero(rad).stop();
    let armor_before = s.view(rad).armor;
    let footman = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::OdobenusFootman,
        ARENA_WEST + Vec2::from_ints(100, 0),
    );
    s.unit(footman).attack(rad);
    s.wait_for_effect(rad, spell_fx(NeutralAbility::OdobenusBlight), secs(4.0));
    s.unit(footman).stop();
    assert_eq!(
        s.view(rad).armor,
        armor_before - Fixed::from_int(2),
        "-2 armor from Odobenus Blight"
    );

    s.advance(secs(1.5));
    // A second Odobenus Footman hit refreshes the debuff without stacking past -2 armor.
    let second = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::OdobenusFootman,
        ARENA_WEST + Vec2::from_ints(-100, 0),
    );
    let mark = s.checkpoint();
    s.unit(second).attack(rad);
    s.wait_until(secs(4.0), "second footman strikes", |s| {
        s.events_for(rad).since(mark).damaged(rad).any()
    });
    s.unit(second).stop();
    assert_eq!(s.view(rad).armor, armor_before - Fixed::from_int(2));
    s.advance(secs(3.0));
    assert!(
        s.view(rad)
            .has_effect(spell_fx(NeutralAbility::OdobenusBlight)),
        "refreshed 4s timer still active at 3s"
    );
    s.wait_for_effect_end(rad, spell_fx(NeutralAbility::OdobenusBlight), secs(2.0));
    assert_eq!(s.view(rad).armor, armor_before);
}

#[test]
fn an_eimermole_cuts_the_restoration_of_enemies_near_it_and_two_do_not_stack() {
    let (mut s, [near, far, _dire]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1600, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    let e1 = s.spawn_demo_neutral_at(
        near,
        NeutralKind::Eimermole,
        ARENA_WEST + Vec2::from_ints(300, 0),
    );
    let e2 = s.spawn_demo_neutral_at(
        near,
        NeutralKind::Eimermole,
        ARENA_WEST + Vec2::from_ints(350, 0),
    );
    s.unit(e1).stop();
    s.unit(e2).stop();
    s.advance(ms(300));

    assert!(
        s.view(near)
            .has_effect(spell_fx(NeutralAbility::MinersAura))
    );
    assert!(!s.view(far).has_effect(spell_fx(NeutralAbility::MinersAura)));

    // Eat a Healing Lotus (base 125 HP): near gets 20% less (=100, non-stacking), far gets 125.
    for h in [near, far] {
        s.hero(h).item(ItemId::HEALING_LOTUS).set_pools(25, 100);
    }
    let mark = s.checkpoint();
    s.hero(near)
        .use_item(ItemId::HEALING_LOTUS)
        .until_cast_within(secs(1.0));
    s.hero(far)
        .use_item(ItemId::HEALING_LOTUS)
        .until_cast_within(secs(1.0));
    let near_id = s.view(near).id;
    let far_id = s.entity_of(near, far).unwrap();
    let healed_of = |id| {
        s.events_for(near)
            .since(mark)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Healed { target, amount, .. } if target == id => Some(amount),
                _ => None,
            })
            .expect("healed event")
    };
    assert_eq!(
        healed_of(near_id),
        100,
        "20% restoration cut, once for two Eimermoles"
    );
    assert_eq!(healed_of(far_id), 125, "full restoration out of reach");
}

#[test]
fn an_ogre_seal_pup_slows_the_enemies_near_it_by_fifteen_percent() {
    let (mut s, [rad, _]) = passive_arena();
    s.hero(rad).stop();
    let free = s.view(rad).move_speed;
    assert_eq!(free, Fixed::from_int(305));
    let pup = s.spawn_demo_neutral_at(
        rad,
        NeutralKind::OgreSealPup,
        ARENA_WEST + Vec2::from_ints(400, 0),
    );
    s.unit(pup).stop();
    s.advance(ms(300));
    assert!(
        s.view(rad)
            .has_effect(spell_fx(NeutralAbility::SealDisapprovalAura))
    );
    let expected = Fixed::from_ratio(25925, 100);
    assert!(
        (s.view(rad).move_speed - expected).raw.abs() <= 10,
        "15% slow: got {:?}, expected {expected:?}",
        s.view(rad).move_speed
    );
}

#[test]
fn controlled_seal_pups_slow_once_within_range_and_leave_an_immune_hero_at_full_speed() {
    let (mut s, [rad, outside, dire]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
            SeatSpec::dire(HeroId::CHEN)
                .at(ARENA_WEST + Vec2::from_ints(1150, 200))
                .level(18)
                .max_abilities(),
        ])
        .build();
    s.hero(rad).stop();
    s.hero(outside).stop();
    s.hero(dire).stop();
    let full = s.view(rad).move_speed;
    let far_pup = s.persuade_neutral(
        dire,
        NeutralKind::OgreSealPup,
        ARENA_WEST + Vec2::from_ints(1150, 0),
    );
    let near_pup = s.persuade_neutral(
        dire,
        NeutralKind::OgreSealPup,
        ARENA_WEST + Vec2::from_ints(950, 0),
    );
    s.advance(ms(300));

    let fx = spell_fx(NeutralAbility::SealDisapprovalAura);
    // Chen level 18 persuades with upgraded L4 aura (-17% slow -> 305 * 0.83 = 253.15).
    let slowed_two = s.view(rad).move_speed;
    let slowed_expected = Fixed::from_ratio(305 * 83, 100);
    assert_eq!(
        s.view(rad).effects.iter().filter(|e| e.id == fx).count(),
        1,
        "non-stacking slow"
    );
    assert!(
        (slowed_two - slowed_expected).raw.abs() <= 300,
        "two controlled seal pups apply one L4 slow: got {slowed_two:?}, expected ~{slowed_expected:?}"
    );

    // Destroy nearer pup: `rad` keeps the exact same single slow, while `outside` (1350u from
    // far_pup, > 1200u) returns to full speed.
    s.hero(dire).destroy(near_pup);
    s.advance(ms(700));
    assert_eq!(
        s.view(rad).move_speed,
        slowed_two,
        "one seal pup applies the same slow as two (non-stacking)"
    );
    assert_eq!(
        s.view(outside).move_speed,
        full,
        "outside 1200u controlled aura range"
    );

    // Debuff immunity (BKB) suppresses the slow and removes it from the buff bar.
    s.hero(rad).item("item_black_king_bar");
    s.hero(rad)
        .use_item("item_black_king_bar")
        .until_cast_within(secs(1.0));
    s.advance(ms(100));
    assert_eq!(
        s.view(rad).move_speed,
        full,
        "debuff immunity suppresses slow"
    );
    assert!(
        !s.view(rad).has_effect(fx),
        "inactive slow leaves the buff bar"
    );

    // When BKB ends, the slow returns.
    s.wait_for_effect(rad, fx, secs(11.0));
    assert!(s.view(rad).move_speed < full);
    let _ = far_pup;
}

#[test]
fn black_drake_aura_amplifies_banes_pure_brain_sap() {
    use bota_core::NeutralKind;
    use bota_core::effect_def;
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let sap = |drake_present: bool| -> i32 {
        let (mut s, [bane, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::BANE)
                    .at(ARENA_WEST)
                    .learn(AbilityId::BRAIN_SAP, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            ])
            .build();
        s.start_game();
        if drake_present {
            let near = s.view(axe).pos + Vec2::from_ints(0, 165);
            let _ = s.spawn_demo_neutral_at(bane, NeutralKind::BlackDrake, near);
            s.wait_until(secs(0.5), "Black Drake aura on Axe", |srv| {
                srv.view(axe).effects.iter().any(|e| {
                    effect_def(e.id)
                        .is_some_and(|d| d.key == "modifier_black_drake_magic_amplification")
                })
            });
        }
        let mark = s.checkpoint();
        s.hero(bane)
            .cast_on(AbilityId::BRAIN_SAP, axe)
            .until_cast_within(secs(1.0));
        s.events_for(bane)
            .since(mark)
            .damaged(axe)
            .kind(DamageKind::Pure)
            .by_ability(AbilityId::BRAIN_SAP)
            .amounts()[0]
    };
    let base = sap(false);
    let amp = sap(true);
    assert!(
        amp > base,
        "Black Drake aura amplifies Brain Sap: {base} -> {amp}"
    );
}

#[test]
fn kobold_foreman_prospecting_stops_granting_gold_while_broken() {
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Team;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let kobold_kind = bota_core::NEUTRALS
        .iter()
        .find(|n| n.unit == "npc_dota_neutral_kobold")
        .expect("Kobold Foreman")
        .kind;
    let (mut s, [lina, drow]) = TestServer::arena_duel_at(HeroId::LINA, HeroId::DROW_RANGER, 250);
    s.start_game();
    let foreman = s.spawn_demo_neutral_at(lina, kobold_kind, east(ARENA_WEST, 150));
    s.hero(lina)
        .item("item_helm_of_the_dominator")
        .use_item_on("item_helm_of_the_dominator", foreman);
    s.wait_until(secs(0.5), "Helm dominates Kobold", |s| {
        s.unit_view(foreman).team == Team::Radiant
    });
    s.apply_silver_edge_break_unit(drow, foreman);
    let measure_start = s.game_time();
    let before = s.player(lina).gold();
    s.advance(secs(3.0));
    assert!(s.unit_view(foreman).has_status(StatusFlags::BROKEN));
    let broken_gold = s.player(lina).gold() - before;

    // Baseline match with no Kobold, measured over the exact same 3.0s game-time window so passive
    // gold accumulator phase matches identically.
    let (mut sb, [lina_b, _drow_b]) =
        TestServer::arena_duel_at(HeroId::LINA, HeroId::DROW_RANGER, 250);
    sb.start_game();
    sb.wait_until(secs(5.0), "align measurement window", |srv| {
        srv.game_time() >= measure_start
    });
    let before_b = sb.player(lina_b).gold();
    sb.advance(secs(3.0));
    let baseline_gold = sb.player(lina_b).gold() - before_b;

    // Passive gold rate in early game is identical across both 3.0s windows; Prospecting (+20 GPM)
    // would add +1 gold if active.
    assert_eq!(broken_gold, baseline_gold);
}

#[test]
fn frogmen_riverborn_aura_activates_inside_slardar_puddle() {
    use bota_core::NeutralKind;
    use bota_core::hero_def;
    use bota_proto::AbilityId;
    use bota_proto::EntityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn camp_neutral_id(
        s: &bota_testkit::TestServer,
        viewer: bota_testkit::SeatHandle,
        kind: NeutralKind,
        near: Vec2,
    ) -> EntityId {
        s.view_of(viewer)
            .units
            .iter()
            .filter(|u| u.neutral_creep == Some(kind.id()))
            .min_by_key(|u| u.pos.distance_squared(near))
            .expect("neutral visible to hero")
            .id
    }

    let (mut s, [slardar, lina]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LINA).at(arena_east(1400)),
        ])
        .build();
    let _ = lina;
    s.start_game();
    s.set_game_time(35 * 60);
    s.hero(slardar)
        .skills(&[(AbilityId::SLITHEREEN_CRUSH, 1)])
        .item("item_helm_of_the_overlord");
    let (_frog_h, frog_pos) = s.spawn_camp_neutral(slardar, NeutralKind::AncientFrog);
    s.hero(slardar)
        .at(frog_pos + Vec2::from_ints(-120, 0))
        .stop();
    let frog_id = camp_neutral_id(&s, slardar, NeutralKind::AncientFrog, frog_pos);
    s.hero(slardar)
        .use_item_on("item_helm_of_the_overlord", frog_id)
        .until_cast();
    s.advance(ms(150));
    let dom_frog = s.require_unit(slardar, |u| {
        u.team == Team::Radiant && u.neutral_creep == Some(NeutralKind::AncientFrog.id())
    });
    // Teleport Slardar and the dominated frog to dry land at ARENA_WEST and let water aura linger expire.
    s.hero(slardar).at(ARENA_WEST).stop();
    s.unit(dom_frog).at(arena_east(80)).stop();
    s.advance(secs(1.0));
    let dry_ms = s.unit_view(dom_frog).move_speed;
    assert_eq!(
        s.view(slardar).move_speed,
        Fixed::from_int(hero_def(HeroId::SLARDAR).unwrap().unit.move_speed)
    );
    s.hero(slardar)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_cast();
    s.advance(ms(850));
    assert!(s.unit_view(dom_frog).move_speed > dry_ms);
}

#[test]
fn bitter_chill_does_not_reduce_an_ogre_seal_pups_attack_speed() {
    use bota_core::NeutralKind;
    use bota_proto::EntityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn camp_neutral_id(
        s: &bota_testkit::TestServer,
        viewer: bota_testkit::SeatHandle,
        kind: NeutralKind,
        near: Vec2,
    ) -> EntityId {
        s.view_of(viewer)
            .units
            .iter()
            .filter(|u| u.neutral_creep == Some(kind.id()))
            .min_by_key(|u| u.pos.distance_squared(near))
            .expect("neutral visible to hero")
            .id
    }

    let (mut s, [tusk, cm, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::TUSK).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN).at(arena_east(400)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    let (_pup_h, pup_pos) = s.spawn_camp_neutral(cm, NeutralKind::OgreSealPup);
    s.hero(cm)
        .at(pup_pos + Vec2::from_ints(200, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(tusk)
        .at(pup_pos + Vec2::from_ints(-200, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.advance(ms(200));
    let pup_id = camp_neutral_id(&s, cm, NeutralKind::OgreSealPup, pup_pos);
    let near_as = s.view_of(cm).unit(pup_id).unwrap().attack_speed;
    s.hero(tusk).at(pup_pos + Vec2::from_ints(-800, 0));
    s.advance(ms(250));
    let away_as = s.view_of(cm).unit(pup_id).unwrap().attack_speed;
    assert_eq!(near_as, away_as);
}

#[test]
fn forest_troll_high_priest_heal_amp_aura_outgoing_only_not_hp_regen() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId as Ab;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [chen, axe, _sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA)
                .level(6)
                .learn(Ab::HAND_OF_GOD, 1)
                .item("item_helm_of_the_dominator"),
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(11_000, 5000)),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(12_000, 9000)),
        ])
        .build();
    let (priest, priest_pos) = s.spawn_camp_neutral(chen, NeutralKind::ForestTrollHighPriest);
    s.hero(chen)
        .at(priest_pos + Vec2::from_ints(1800, 0))
        .stop();
    s.advance(secs(1.0));
    let regen_without = s.view(chen).hp_regen;

    s.hero(chen).at(priest_pos + Vec2::from_ints(120, 0)).stop();
    s.hero(chen)
        .use_item_on("item_helm_of_the_dominator", priest)
        .until_cast();
    s.wait_until(secs(1.5), "Chen dominated High Priest", |s| {
        s.unit_view(priest).team == Team::Radiant
    });
    s.advance(secs(1.0));
    let regen_with = s.view(chen).hp_regen;
    assert_eq!(
        regen_with, regen_without,
        "Heal Amplification Aura does not amplify passive hp_regen"
    );

    s.hero(axe).set_pools(20, 100);
    let m0 = s.checkpoint();
    s.hero(chen).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(ms(150));
    let healed: i32 = s
        .events_for(axe)
        .since(m0)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed { target, amount, .. } if target == s.view(axe).id => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        healed, 230,
        "Heal Amplification Aura (+15% SOURCE) amplifies 200 Hand of God to 230"
    );
}
