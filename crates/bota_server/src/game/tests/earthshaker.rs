//! Earthshaker (`npc_dota_hero_earthshaker`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, Odds, Talent, rules, slugger_body_damage};
use bota_proto::{DamageKind, EffectId, Fixed, HeroId, ItemId, Order, SlotId, Target, Team, Vec2};

use crate::game::{Dispel, DispelPower, Entity, Hit, Modifier, World, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, grant_talent, stats_of,
};

const FISSURE: u8 = 0;
const TOTEM: u8 = 1;
const ECHO: u8 = 3;

fn es_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::EARTHSHAKER, enemy_offset)
}

fn spawn_creep(world: &mut World, team: Team, pos: Vec2) -> Entity {
    let creep = world.spawn_unit(&bota_core::MELEE_CREEP, team, pos);
    world.refresh_stats();
    creep
}

fn has_effect(fx: &HeroTestFixture, entity: Entity, effect: EffectId) -> bool {
    fx.has_modifier(entity, |m| m.kind.effect_id() == effect)
}

fn pos_of(fx: &HeroTestFixture, entity: Entity) -> Vec2 {
    fx.world.pos(entity).expect("pos")
}

fn cooldown_of(world: &World, entity: Entity, slot: u8) -> u32 {
    world
        .abilities
        .get(entity)
        .and_then(|b| b.slots.get(usize::from(slot)))
        .map_or(0, |s| s.cooldown)
}

fn post_mr(raw: i32, world: &World, unit: Entity) -> i32 {
    let mr_bp = stats_of(world, unit).magic_resist_bp;
    raw * (rules::NOMINAL_BP - mr_bp) / rules::NOMINAL_BP
}

#[test]
fn earthshaker_base_stats_and_base_damage_talent() {
    let mut fx = es_fixture(1200);
    let s1 = stats_of(&fx.world, fx.hero);
    assert_eq!(s1.attributes.strength, Fixed::from_int(22));
    assert_eq!(s1.attributes.agility, Fixed::from_int(12));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(18));
    // Base armor 2 + AGI/6.
    assert_eq!(
        s1.armor,
        Fixed::from_int(2) + bota_core::agility_armor(s1.attributes)
    );
    // Base damage 29-39 + 22 STR = 51-61.
    assert_eq!(s1.damage, 29 + 22);
    assert_eq!(s1.damage_spread, 10);
    assert_eq!(s1.attack_range, Fixed::from_int(150));
    assert_eq!(s1.move_speed, Fixed::from_int(315));

    // L10R +25 Base Attack Damage adds to base damage (multiplied by Enchant Totem!).
    grant_talent(&mut fx.world, fx.hero, Talent::AttackBaseDamage25);
    fx.world.refresh_stats();
    let s_tal = stats_of(&fx.world, fx.hero);
    assert_eq!(s_tal.damage, 51 + 25);

    fx.set_level_and_skills(fx.hero, 1, [0, 1, 0, 0]);
    fx.cast(0, TOTEM, Target::None);
    fx.step(20);
    let s_totem = stats_of(&fx.world, fx.hero);
    // +100% base damage: 76 + 76 = 152 (proving +25 is base damage, not bonus damage).
    assert_eq!(s_totem.damage, (51 + 25) * 2);
}

#[test]
fn fissure_damage_stun_push_wall_blocking_and_talents() {
    let mut fx = es_fixture(600);
    fx.world.creeps_halted = true;
    fx.set_level_and_skills(fx.hero, 1, [1, 0, 0, 0]);
    let before_hp = fx.hp(fx.foe).to_int();
    let target_pos = pos_of(&fx, fx.foe);

    fx.cast(0, FISSURE, Target::Pos(target_pos));
    // Cast point 0.69s = 21 ticks; step 25 ticks so cast completes.
    fx.step(25);

    // L1 Fissure: 100 Magical after foe's MR (minus ~1-2 HP regen over cast ticks).
    let expected = post_mr(100, &fx.world, fx.foe);
    let dealt = before_hp - fx.hp(fx.foe).to_int();
    assert!(
        (expected - 3..=expected).contains(&dealt),
        "expected ~{expected} Fissure dmg, got {dealt}"
    );
    assert!(has_effect(&fx, fx.foe, EffectId::FISSURE_STUN));

    // Enemy standing on the line was pushed perpendicularly off the wall (<= 300 units).
    let pushed = pos_of(&fx, fx.foe);
    assert_ne!(
        pushed, target_pos,
        "unit on fissure line must be pushed aside"
    );
    assert!(
        pushed.within(target_pos, rules::units(rules::FISSURE_MAX_PUSH + 1)),
        "push must be bounded by fissure_max_distance_moved"
    );

    // Strong dispel removes Fissure stun; basic dispel does not.
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(has_effect(&fx, fx.foe, EffectId::FISSURE_STUN));
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(!has_effect(&fx, fx.foe, EffectId::FISSURE_STUN));

    // Fissure wall blocks movement across it while active.
    assert_eq!(fx.world.fissures.len(), 1);
    let wall = fx.world.fissures[0];
    let mid_x = (wall.start.x.to_int() + wall.end.x.to_int()) / 2;
    let north = Vec2::from_ints(mid_x, wall.start.y.to_int() + 180);
    let south = Vec2::from_ints(mid_x, wall.start.y.to_int() - 180);
    let ob = fx.world.walking_obstacles(fx.foe, &[]);
    assert!(
        !ob.clear(north, south, Fixed::from_int(24)),
        "fissure wall must block crossing movement"
    );

    // Once Fissure expires (6.5s = 195 ticks), movement is clear again.
    fx.step(200);
    assert!(fx.world.fissures.is_empty());
    let ob_after = fx.world.walking_obstacles(fx.foe, &[]);
    assert!(
        ob_after.clear(north, south, Fixed::from_int(24)),
        "movement must clear after fissure expires"
    );

    // L15R +200 Fissure Range extends cast range from 1600 to 1800, and L10L adds +75 damage.
    grant_talent(&mut fx.world, fx.hero, Talent::FissureRange);
    grant_talent(&mut fx.world, fx.hero, Talent::FissureDamage);
    assert_eq!(
        fx.world
            .ability_cast_range(fx.hero, bota_proto::AbilityId::FISSURE, 1, false),
        1800
    );
    let far_pos = pos_of(&fx, fx.hero) + Vec2::from_ints(1700, 0);
    if let Some(t) = fx.world.transform.get_mut(fx.foe) {
        t.pos = far_pos;
    }
    fx.world.refresh_stats();
    let foe_max_hp = stats_of(&fx.world, fx.foe).max_hp;
    if let Some(h) = fx.world.health.get_mut(fx.foe) {
        h.hp = foe_max_hp;
    }
    // Reset cooldown & mana directly so Earthshaker casts immediately at 1700 range.
    if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
        book.slots[usize::from(FISSURE)].cooldown = 0;
    }
    let es_max_mp = stats_of(&fx.world, fx.hero).max_mana;
    if let Some(m) = fx.world.mana.get_mut(fx.hero) {
        m.mana = es_max_mp;
    }
    let hp2 = fx.hp(fx.foe).to_int();
    fx.cast(0, FISSURE, Target::Pos(far_pos));
    fx.step(25);
    // (100 + 75) = 175 Magical after foe's MR.
    let expected2 = post_mr(175, &fx.world, fx.foe);
    let dealt2 = hp2 - fx.hp(fx.foe).to_int();
    assert!(
        (expected2 - 4..=expected2).contains(&dealt2),
        "expected ~{expected2} damage with L10L +75 at 1700 range, got {dealt2}"
    );
}

#[test]
fn fissure_shard_cd_free_pathing_and_fissure_aftershock() {
    let mut fx = es_fixture(900);
    grant_shard(&mut fx.world, fx.hero);
    fx.set_level_and_skills(fx.hero, 4, [1, 1, 1, 0]);

    let foe_pos = pos_of(&fx, fx.foe);
    fx.cast(0, FISSURE, Target::Pos(foe_pos));
    fx.step(25);

    // Shard reduces Fissure CD by 2s (18s -> 16s = 480 ticks).
    let cd = cooldown_of(&fx.world, fx.hero, FISSURE);
    assert!(
        (460..=480).contains(&cd),
        "expected Shard Fissure CD ~480 ticks (16s), got {cd}"
    );

    // Earthshaker has free pathing across his own Shard Fissure.
    assert!(has_effect(&fx, fx.hero, EffectId::FISSURE_SHARD_PATHING));
    let wall = fx.world.fissures[0];
    let mid_x = (wall.start.x.to_int() + wall.end.x.to_int()) / 2;
    let north = Vec2::from_ints(mid_x, wall.start.y.to_int() + 180);
    let south = Vec2::from_ints(mid_x, wall.start.y.to_int() - 180);
    let ob_es = fx.world.walking_obstacles(fx.hero, &[]);
    assert!(
        ob_es.clear(north, south, Fixed::from_int(24)),
        "Earthshaker with Shard must have free pathing across his own Fissure"
    );

    // Clear enemy's stun, keep enemy near Fissure (far from Earthshaker: 900 > 350 Aftershock range).
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(!has_effect(&fx, fx.foe, EffectId::AFTERSHOCK_STUN));
    let hp_before = fx.hp(fx.foe).to_int();

    // Cast Enchant Totem 900 units away: Shard triggers Aftershock along the Fissure!
    fx.cast(0, TOTEM, Target::None);
    fx.step(20);
    assert!(
        has_effect(&fx, fx.foe, EffectId::AFTERSHOCK_STUN),
        "Shard must trigger Aftershock along active Fissure"
    );
    // L1 Aftershock: 65 Magical after foe's MR (minus regen over 20 ticks).
    let expected = post_mr(65, &fx.world, fx.foe);
    let dmg = hp_before - fx.hp(fx.foe).to_int();
    assert!(
        (expected - 6..=expected).contains(&dmg),
        "expected ~{expected} Shard fissure Aftershock damage, got {dmg}"
    );
    // Stun duration is 50% of 1.0s (15 ticks), so after 18 ticks it must have expired.
    fx.step(18);
    assert!(
        !has_effect(&fx, fx.foe, EffectId::AFTERSHOCK_STUN),
        "Shard fissure Aftershock stun must be 50% duration (0.5s)"
    );
}

#[test]
fn enchant_totem_damage_range_true_strike_consumption_and_talents() {
    let mut fx = es_fixture(220);
    fx.set_level_and_skills(fx.hero, 25, [0, 4, 0, 0]);
    grant_talent(&mut fx.world, fx.hero, Talent::EnchantTotemDamage);
    grant_talent(&mut fx.world, fx.hero, Talent::EnchantTotemCooldown);

    // Give enemy Butterfly (evasion) to verify True Strike!
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::BUTTERFLY);

    let base_dmg = stats_of(&fx.world, fx.hero).damage;
    fx.cast(0, TOTEM, Target::None);
    fx.step(18);

    // L4 (+400%) + L20L (+65%) = +465% base damage; +100 attack range = 250; True Strike (100%).
    let buffed = stats_of(&fx.world, fx.hero);
    assert_eq!(buffed.damage, base_dmg + base_dmg * 465 / 100);
    assert_eq!(buffed.attack_range, Fixed::from_int(250));
    assert_eq!(buffed.accuracy, Odds::percent(100));
    // L25L -1.5s CD: 5.0s -> 3.5s = 105 ticks.
    let cd = cooldown_of(&fx.world, fx.hero, TOTEM);
    assert!(
        (90..=105).contains(&cd),
        "expected L25L Enchant Totem CD ~105 ticks (3.5s), got {cd}"
    );

    // Attack enemy at 220 range (only reachable via +100 range!) and verify hit lands & consumes buff.
    let hp_before = fx.hp(fx.foe).to_int();
    fx.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(fx.foe)),
        },
    );
    fx.step(20);
    assert!(
        fx.hp(fx.foe).to_int() < hp_before,
        "Enchant Totem True Strike attack must land through evasion"
    );
    assert!(
        !has_effect(&fx, fx.hero, EffectId::ENCHANT_TOTEM),
        "Enchant Totem buff must be consumed on attack"
    );
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_range,
        Fixed::from_int(150)
    );
}

#[test]
fn enchant_totem_scepter_leap_self_cast_and_cleave() {
    let mut fx = es_fixture(700);
    grant_scepter(&mut fx.world, fx.hero);
    fx.set_level_and_skills(fx.hero, 10, [0, 4, 1, 0]);

    // Self-cast with Scepter (Target::None) stays in place and does NOT leap.
    let start = pos_of(&fx, fx.hero);
    fx.cast(0, TOTEM, Target::None);
    fx.step(20);
    assert_eq!(
        pos_of(&fx, fx.hero),
        start,
        "self-cast with Scepter must not leap"
    );
    assert!(has_effect(&fx, fx.hero, EffectId::ENCHANT_TOTEM));

    // Wait for CD, then point-target leap 600 units towards enemy (landing within Aftershock range).
    fx.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    fx.step(160);
    let leap_dest = pos_of(&fx, fx.foe) - Vec2::from_ints(100, 0);
    let hp_before = fx.hp(fx.foe).to_int();
    fx.cast(0, TOTEM, Target::Pos(leap_dest));
    // Cast point 0.5s (15 ticks) + leap 0.8s (24 ticks) = 39 ticks; step 45 ticks.
    fx.step(45);
    assert!(
        pos_of(&fx, fx.hero).within(leap_dest, rules::units(20)),
        "Scepter leap must land at target point"
    );
    assert!(
        has_effect(&fx, fx.foe, EffectId::AFTERSHOCK_STUN),
        "Scepter leap landing must trigger Aftershock"
    );
    assert!(fx.hp(fx.foe).to_int() < hp_before);

    // Spawn a second enemy behind the primary target and verify 50% Scepter Cleave hits it.
    let behind_pos = pos_of(&fx, fx.foe) + Vec2::from_ints(180, 0);
    let cleave_victim = spawn_creep(&mut fx.world, Team::Dire, behind_pos);
    let cleave_hp_before = fx.hp(cleave_victim).to_int();
    fx.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(fx.foe)),
        },
    );
    fx.step(20);
    assert!(
        fx.hp(cleave_victim).to_int() < cleave_hp_before,
        "Scepter Enchant Totem attack must cleave enemies behind the target"
    );
}

#[test]
fn aftershock_triggers_on_casts_scales_with_talent_and_is_breakable() {
    let mut fx = es_fixture(250);
    fx.set_level_and_skills(fx.hero, 15, [0, 1, 4, 0]);
    grant_talent(&mut fx.world, fx.hero, Talent::AftershockDamage);

    // L4 Aftershock (140) + L15L (+50) = 190 Magical -> ~142 after 25% MR.
    let hp_before = fx.hp(fx.foe).to_int();
    fx.cast(0, TOTEM, Target::None);
    fx.step(20);
    assert!(has_effect(&fx, fx.foe, EffectId::AFTERSHOCK_STUN));
    // L4 Aftershock (140) + L15L (+50) = 190 Magical after foe's MR.
    let expected = post_mr(190, &fx.world, fx.foe);
    let dealt = hp_before - fx.hp(fx.foe).to_int();
    assert!(
        (expected - 4..=expected).contains(&dealt),
        "expected ~{expected} Aftershock damage with L15L, got {dealt}"
    );

    // Break suppresses Aftershock completely.
    fx.step(160);
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Broken, Some(fx.foe), None, Some(100)),
    );
    fx.world.refresh_stats();
    let hp_broken = fx.hp(fx.foe).to_int();
    fx.cast(0, TOTEM, Target::None);
    fx.step(20);
    assert!(
        fx.hp(fx.foe).to_int() >= hp_broken,
        "Break must suppress Aftershock damage"
    );
    assert!(
        !has_effect(&fx, fx.foe, EffectId::AFTERSHOCK_STUN),
        "Break must suppress Aftershock stun"
    );
}

#[test]
fn echo_slam_initial_plus_hero_and_creep_echoes_and_l25_cd() {
    let mut fx = es_fixture(450); // outside Aftershock (350) so only Echo Slam damages!
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 1]);
    grant_talent(&mut fx.world, fx.hero, Talent::EchoSlamCooldown);

    // 1 enemy hero (2 echoes) + 2 enemy creeps (1 echo each) = 4 echoes total!
    let foe_pos = pos_of(&fx, fx.foe);
    spawn_creep(&mut fx.world, Team::Dire, foe_pos + Vec2::from_ints(0, 100));
    spawn_creep(&mut fx.world, Team::Dire, foe_pos - Vec2::from_ints(0, 100));

    let hp_before = fx.hp(fx.foe).to_int();
    fx.cast(0, ECHO, Target::None);
    // Instant cast point (0.0s), projectiles travel at 600 u/s over <= 100 units (~5 ticks).
    fx.step(20);

    // Initial 100 + 2 echoes from the 2 creeps (emitter does NOT hit itself!) = 220 Magical.
    let expected = post_mr(100, &fx.world, fx.foe) + 2 * post_mr(60, &fx.world, fx.foe);
    let dealt = hp_before - fx.hp(fx.foe).to_int();
    assert!(
        (expected - 10..=expected).contains(&dealt),
        "expected ~{expected} Echo Slam damage (100 initial + 2x60 creep echoes), got {dealt}"
    );

    // L25R -50% Echo Slam CD: 125s = 3750 ticks -> 1875 ticks.
    let cd = cooldown_of(&fx.world, fx.hero, ECHO);
    assert!(
        (1840..=1875).contains(&cd),
        "expected halved Echo Slam CD ~1875 ticks, got {cd}"
    );
}

#[test]
fn slugger_launches_slain_body_and_respects_break() {
    let mut fx = es_fixture(600);
    let creep_pos = pos_of(&fx, fx.hero) + Vec2::from_ints(200, 0);
    let creep = spawn_creep(&mut fx.world, Team::Dire, creep_pos);
    let creep_max_hp = stats_of(&fx.world, creep).max_hp.to_int();

    // Kill the creep with a fatal spell hit attributed to Earthshaker.
    let hp_before = fx.hp(fx.foe).to_int();
    fx.world.hits.push_back(Hit::spell(
        Some(fx.hero),
        None,
        creep,
        creep_max_hp + 500,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    // Flying body travels 400 units at 1600 u/s (~8 ticks).
    fx.step(15);

    // Expected Slugger creep damage at hero level 1: (27 + 3*1) + 7% of creep_max_hp, after foe's MR.
    let raw = slugger_body_damage(1, false, creep_max_hp);
    let expected = post_mr(raw, &fx.world, fx.foe);
    let dealt = hp_before - fx.hp(fx.foe).to_int();
    assert!(
        (expected - 4..=expected).contains(&dealt),
        "expected ~{expected} Slugger flying-body damage (raw {raw}), got {dealt}"
    );

    // Break suppresses Slugger on kill.
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Broken, Some(fx.foe), None, Some(100)),
    );
    fx.world.refresh_stats();
    let creep2 = spawn_creep(&mut fx.world, Team::Dire, creep_pos);
    let hp_broken = fx.hp(fx.foe).to_int();
    fx.world.hits.push_back(Hit::spell(
        Some(fx.hero),
        None,
        creep2,
        creep_max_hp + 500,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    fx.step(15);
    assert!(
        fx.hp(fx.foe).to_int() >= hp_broken,
        "Break must suppress Slugger flying body"
    );
}

#[test]
fn earthshaker_fog_privacy_and_hash_determinism() {
    let run = || {
        let mut fx = es_fixture(500);
        fx.set_level_and_skills(fx.hero, 18, [2, 2, 2, 1]);
        let pos = pos_of(&fx, fx.foe);
        fx.cast(0, FISSURE, Target::Pos(pos));
        fx.step(30);
        fx.cast(0, TOTEM, Target::None);
        fx.step(20);
        fx.cast(0, ECHO, Target::None);
        fx.step(25);
        fx.world.hash()
    };
    assert_eq!(
        run(),
        run(),
        "Earthshaker world state hash must be 100% deterministic"
    );

    // Fog privacy: when Earthshaker is unseen (3000 units away), Dire must not see him in view.
    let mut fx = es_fixture(3000);
    fx.world.all_vision = false;
    fx.set_level_and_skills(fx.hero, 7, [1, 1, 1, 0]);
    fx.world.refresh_sight();
    assert!(!fx.world.shows(Team::Dire, fx.hero));
    fx.cast(0, TOTEM, Target::None);
    fx.step(20);
    let dire_view = fx.world.view(Team::Dire);
    assert!(
        dire_view
            .units
            .iter()
            .all(|u| u.hero != Some(HeroId::EARTHSHAKER)),
        "hidden Earthshaker must not leak into enemy fog-of-war view"
    );
}

#[test]
fn echo_slam_isolated_hero_takes_no_self_echoes_and_two_heroes_bounce_two_each() {
    // 1 isolated enemy hero (outside Aftershock 350, inside Echo Slam 700): initial damage ONLY (0 echoes).
    let mut fx = es_fixture(450);
    fx.world.creeps_halted = true;
    fx.set_level_and_skills(fx.hero, 6, [0, 0, 0, 1]);
    let hp_solo = fx.hp(fx.foe).to_int();
    fx.cast(0, ECHO, Target::None);
    fx.step(20);
    let expected_solo = post_mr(100, &fx.world, fx.foe);
    let dealt_solo = hp_solo - fx.hp(fx.foe).to_int();
    assert!(
        (expected_solo - 6..=expected_solo).contains(&dealt_solo),
        "isolated hero must take ONLY initial damage (~{expected_solo}), got {dealt_solo}"
    );

    // 2 enemy heroes within 700: each emits 2 echoes to the OTHER (initial 100 + 2x60 = 220 Magical each).
    let mut fx2 = es_fixture(450);
    fx2.world.creeps_halted = true;
    fx2.set_level_and_skills(fx2.hero, 6, [0, 0, 0, 1]);
    let foe2 = fx2.spawn_seated(2, Team::Dire, HeroId::PUDGE, (450, 120));
    let hp_a = fx2.hp(fx2.foe).to_int();
    let hp_b = fx2.hp(foe2).to_int();
    fx2.cast(0, ECHO, Target::None);
    fx2.step(20);
    let expected_pair = post_mr(100, &fx2.world, fx2.foe) + 2 * post_mr(60, &fx2.world, fx2.foe);
    let dealt_a = hp_a - fx2.hp(fx2.foe).to_int();
    let dealt_b = hp_b - fx2.hp(foe2).to_int();
    assert!(
        (expected_pair - 8..=expected_pair).contains(&dealt_a),
        "hero A expected initial + 2 echoes (~{expected_pair}), got {dealt_a}"
    );
    assert!(
        (expected_pair - 8..=expected_pair).contains(&dealt_b),
        "hero B expected initial + 2 echoes (~{expected_pair}), got {dealt_b}"
    );
}

#[test]
fn fissure_push_next_to_cliff_never_shoves_unit_into_impassable_terrain() {
    let mut fx = es_fixture(400);
    fx.world.creeps_halted = true;
    fx.set_level_and_skills(fx.hero, 1, [1, 0, 0, 0]);

    // Find a passable spot directly north of an impassable cliff/blocker so a +X Fissure's
    // right-hand push (-Y) points straight into the impassable terrain.
    let mut edge = None;
    'search: for y in (512..=15872).step_by(64) {
        for x in (512..=15872).step_by(64) {
            let p = Vec2::from_ints(x, y);
            let south = Vec2::from_ints(x, y - 150);
            let north = Vec2::from_ints(x, y + 150);
            let caster_p = Vec2::from_ints(x - 300, y);
            if fx.world.landing_clear(fx.foe, p)
                && !fx.world.landing_clear(fx.foe, south)
                && fx.world.landing_clear(fx.foe, north)
                && fx.world.landing_clear(fx.hero, caster_p)
            {
                edge = Some((caster_p, p));
                break 'search;
            }
        }
    }
    let (caster_p, edge_p) = edge.expect("map has a passable tile north of an impassable blocker");
    if let Some(t) = fx.world.transform.get_mut(fx.hero) {
        t.pos = caster_p;
    }
    if let Some(t) = fx.world.transform.get_mut(fx.foe) {
        t.pos = edge_p;
    }
    fx.world.refresh_stats();

    fx.cast(0, FISSURE, Target::Pos(edge_p));
    fx.step(25);

    let after = pos_of(&fx, fx.foe);
    assert!(
        fx.world.landing_clear(fx.foe, after),
        "Fissure push must NEVER shove a unit into impassable terrain (landed at {after:?})"
    );
    assert!(
        after.within(edge_p, rules::units(rules::FISSURE_MAX_PUSH + 1)),
        "push must stay bounded by fissure_max_distance_moved"
    );
}
