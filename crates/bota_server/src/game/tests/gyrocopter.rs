//! Gyrocopter (`npc_dota_hero_gyrocopter`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, Talent, rules};
use bota_proto::{
    DamageKind, EffectId, Fixed, HeroId, ItemId, Order, SlotId, Target, Team, UnitKind, Vec2,
};

use crate::game::{Dispel, DispelPower, Entity, Hit, Modifier, UnitOrder, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, give_spell_block, grant_scepter, grant_shard, grant_talent,
    push_attack_hit, spawn_creep, stats_of,
};

const ROCKET_BARRAGE: u8 = 0;
const HOMING_MISSILE: u8 = 1;
const FLAK_CANNON: u8 = 2;
const CALL_DOWN: u8 = 3;

fn gyro_fixture(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::GYROCOPTER, enemy_offset);
    // Keep Gyrocopter and enemies on flat tier-1 ground so ranged attacks never roll uphill miss.
    fx.mid = Vec2::from_ints(9000, 10000);
    fx.world.transform.get_mut(fx.hero).expect("hero").pos = fx.mid;
    fx.world.transform.get_mut(fx.foe).expect("foe").pos =
        fx.mid + Vec2::from_ints(enemy_offset, 0);
    fx.world.refresh_stats();
    fx.world.refresh_sight();
    fx
}

#[test]
fn gyrocopter_base_stats_hp_talent_and_afterburner_stacking_break_and_l25_talent() {
    let mut fx = gyro_fixture(300);
    let s1 = stats_of(&fx.world, fx.hero);

    // L10L +175 HP talent via StatTalent.
    let hp_before = s1.max_hp;
    grant_talent(&mut fx.world, fx.hero, Talent::Hp175);
    assert_eq!(
        stats_of(&fx.world, fx.hero).max_hp,
        hp_before + Fixed::from_int(175)
    );

    // Afterburner: hero hit grants +1 MS, creep hit grants +0.5 MS.
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 40);
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(316),
        "hero hit must grant +1 MS"
    );
    let creep = spawn_creep(&mut fx.world, Team::Dire, fx.mid + Vec2::from_ints(200, 0));
    push_attack_hit(&mut fx.world, fx.hero, creep, 40);
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_ratio(633, 2),
        "creep hit must grant +0.5 MS (316.5 total)"
    );

    // Break prevents new stacks while existing stacks remain.
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 40);
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_ratio(633, 2),
        "Break must prevent new Afterburner stacks while keeping existing stacks"
    );

    // Let Break and existing stacks expire (L1 duration = 5.0s = 150 ticks).
    fx.world.set_order(fx.hero, UnitOrder::Stand);
    fx.world.set_order(fx.foe, UnitOrder::Stand);
    fx.world.set_order(creep, UnitOrder::Stand);
    fx.step(160);
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(315),
        "Afterburner stacks must expire after duration"
    );

    // L25L 2x Afterburner Move Speed talent: +2 MS hero hit, +1 MS creep hit.
    grant_talent(&mut fx.world, fx.hero, Talent::AfterburnerSpeed);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 40);
    push_attack_hit(&mut fx.world, fx.hero, creep, 40);
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(318),
        "2x Afterburner talent must grant +2 hero + +1 creep = +3 MS"
    );
}

#[test]
fn rocket_barrage_cadence_talent_dispel_immunity_and_fog_privacy() {
    let mut fx = gyro_fixture(250);
    fx.set_level_and_skills(fx.hero, 7, [4, 0, 0, 0]);
    fx.set_level_and_skills(fx.foe, 15, [0, 0, 0, 0]);
    fx.world.immortal_heroes = true;
    fx.world.set_order(fx.hero, UnitOrder::Stand);
    fx.world.set_order(fx.foe, UnitOrder::Stand);

    let hp_before = fx.hp(fx.foe);
    fx.cast(0, ROCKET_BARRAGE, Target::None);
    assert_eq!(
        fx.hp(fx.foe),
        hp_before,
        "Rocket Barrage must fire 0 rockets at dt = 0"
    );
    let mut rocket_ticks = Vec::new();
    let mut rockets = Vec::new();
    for dt in 1..=110 {
        let events = fx.world.advance_trusted(&[]);
        rockets.extend(ability_hits_in(
            &events,
            fx.foe,
            bota_proto::AbilityId::ROCKET_BARRAGE,
        ));
        let hits = events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    crate::game::Event::Fact {
                        kind: bota_proto::EventKind::Damaged {
                            inflictor: Some(bota_proto::Inflictor::Ability(
                                bota_proto::AbilityId::ROCKET_BARRAGE
                            )),
                            ..
                        },
                        ..
                    }
                )
            })
            .count();
        for _ in 0..hits {
            rocket_ticks.push(dt);
        }
    }
    // Rockets fire at dt = 3, 6, ..., 90 and fly at 1000 u/s (~8 ticks over 250u).
    assert!(
        rocket_ticks.first().copied().is_some_and(|t| t > 3),
        "Rocket Barrage rockets must have non-zero projectile flight time (got {:?})",
        rocket_ticks.first()
    );
    assert_eq!(
        rocket_ticks.len(),
        30,
        "Rocket Barrage must land strictly 30 rockets across 90 ticks + flight (got {rocket_ticks:?})"
    );
    assert!(
        rocket_ticks.windows(2).all(|w| w[1] - w[0] == 3),
        "Rocket Barrage impacts on a stationary target must keep exact 3-tick cadence ({rocket_ticks:?})"
    );
    // 30 rockets of 26 Magical; a level-15 Pudge's 16 + 14 * 1.8 = 41.2 intelligence adds
    // 5.15% to his 25% resistance: 18.16 a rocket.
    assert_eq!(
        rockets, [18; 30],
        "L4 Rocket Barrage must deal 30 rockets of 26 Magical damage"
    );

    // L20L +14 Rocket Barrage damage talent increases damage per rocket (26 -> 40).
    let mut fx2 = gyro_fixture(250);
    fx2.set_level_and_skills(fx2.hero, 20, [4, 0, 0, 0]);
    fx2.set_level_and_skills(fx2.foe, 15, [0, 0, 0, 0]);
    fx2.world.immortal_heroes = true;
    grant_talent(&mut fx2.world, fx2.hero, Talent::RocketBarrageDamage);
    fx2.cast(0, ROCKET_BARRAGE, Target::None);
    let foe2_target = fx2.foe;
    // (26 + 14) * 69.85% = 27.94 a rocket.
    assert_eq!(
        ability_hits(
            &mut fx2,
            110,
            foe2_target,
            bota_proto::AbilityId::ROCKET_BARRAGE
        ),
        [27; 30],
        "L20L +14 damage talent: 40 a rocket"
    );

    // Basic dispel removes Rocket Barrage immediately.
    let mut fx3 = gyro_fixture(250);
    fx3.set_level_and_skills(fx3.hero, 7, [4, 0, 0, 0]);
    fx3.cast(0, ROCKET_BARRAGE, Target::None);
    assert!(fx3.has_modifier(fx3.hero, |m| m.kind.effect_id() == EffectId::ROCKET_BARRAGE));
    fx3.world
        .dispel(fx3.hero, Dispel::Buffs, DispelPower::Basic);
    assert!(!fx3.has_modifier(fx3.hero, |m| m.kind.effect_id() == EffectId::ROCKET_BARRAGE));

    // Does not hit invisible/unseen enemies or debuff-immune enemies.
    let mut fx4 = gyro_fixture(250);
    fx4.world.all_vision = false;
    fx4.set_level_and_skills(fx4.hero, 7, [4, 0, 0, 0]);
    fx4.world.set_order(fx4.hero, UnitOrder::Stand);
    fx4.world.set_order(fx4.foe, UnitOrder::Stand);
    fx4.world.put_modifier(
        fx4.foe,
        Modifier::new(ModifierKind::RuneInvisibility, None, None, Some(200)),
    );
    fx4.step(70); // wait past invisibility fade time
    assert!(stats_of(&fx4.world, fx4.foe).hides, "foe must be invisible");
    let hp_invis = fx4.hp(fx4.foe);
    fx4.cast(0, ROCKET_BARRAGE, Target::None);
    fx4.step(30);
    assert_eq!(
        fx4.hp(fx4.foe),
        hp_invis,
        "Rocket Barrage must not hit invisible enemies"
    );
}

#[test]
fn rocket_barrage_projectile_flight_disjoint_and_aoe_bonus_widening() {
    // [H5] 1. In-flight rocket continues homing and hits target that moves beyond 400u.
    let mut fx = gyro_fixture(380);
    fx.set_level_and_skills(fx.hero, 7, [4, 0, 0, 0]);
    fx.world.set_order(fx.hero, UnitOrder::Stand);
    fx.world.set_order(fx.foe, UnitOrder::Stand);
    let hp0 = fx.hp(fx.foe);
    fx.cast(0, ROCKET_BARRAGE, Target::None);
    fx.step(3); // 1st rocket launched at dt = 3 (still in flight at 1000 u/s).
    assert!(
        fx.hp(fx.foe) >= hp0,
        "rocket must not deal instant damage on launch tick"
    );
    // Dispel buff so no further rockets launch, then move target to 500u (> 400u radius).
    fx.world.dispel(fx.hero, Dispel::Buffs, DispelPower::Basic);
    if let Some(t) = fx.world.transform.get_mut(fx.foe) {
        t.pos = fx.mid + Vec2::from_ints(500, 0);
    }
    fx.step(20);
    assert!(
        fx.hp(fx.foe) < hp0,
        "in-flight Rocket Barrage projectile must still land beyond 400u"
    );

    // [H5] 2. Rocket Barrage projectiles are disjointable.
    let mut fx2 = gyro_fixture(380);
    fx2.set_level_and_skills(fx2.hero, 7, [4, 0, 0, 0]);
    fx2.world.set_order(fx2.hero, UnitOrder::Stand);
    fx2.world.set_order(fx2.foe, UnitOrder::Stand);
    let hp2 = fx2.hp(fx2.foe);
    fx2.cast(0, ROCKET_BARRAGE, Target::None);
    fx2.step(3); // 1st rocket launched and in flight.
    fx2.world
        .dispel(fx2.hero, Dispel::Buffs, DispelPower::Basic);
    fx2.world.disjoint_tracking_projectiles(fx2.foe);
    fx2.step(20);
    assert!(
        fx2.hp(fx2.foe) >= hp2,
        "disjointed Rocket Barrage projectile must deal 0 damage"
    );

    // [H5] 3. Rocket Barrage widens acquisition radius with `aoe_bonus` (+40 from Chasm Stone -> 440u).
    let mut fx3 = gyro_fixture(430);
    fx3.set_level_and_skills(fx3.hero, 7, [4, 0, 0, 0]);
    fx3.world.set_order(fx3.hero, UnitOrder::Stand);
    fx3.world.set_order(fx3.foe, UnitOrder::Stand);
    let hp_base = fx3.hp(fx3.foe);
    fx3.cast(0, ROCKET_BARRAGE, Target::None);
    fx3.step(20);
    assert!(
        fx3.hp(fx3.foe) >= hp_base,
        "base Rocket Barrage (400u) must not acquire enemy at 430u"
    );

    give_item(&mut fx3.world, fx3.hero, SlotId(0), ItemId::CHASM_STONE);
    assert!(
        fx3.world.aoe_bonus_of(fx3.hero) >= 40,
        "Chasm Stone must grant >= 40 aoe_bonus"
    );
    fx3.step(30);
    assert!(
        fx3.hp(fx3.foe) < hp_base,
        "widened Rocket Barrage (440u) must acquire and hit enemy at 430u"
    );
}

#[test]
fn homing_missile_arming_tracking_talents_destructible_linkens_and_shard() {
    // 1. Arming (2.5s), invisible tracking, impact damage + stun, L10R +25% dmg & L15R +0.3s stun.
    let mut fx = gyro_fixture(600);
    fx.set_level_and_skills(fx.hero, 15, [0, 4, 0, 0]);
    fx.set_level_and_skills(fx.foe, 15, [0, 0, 0, 0]);
    grant_talent(&mut fx.world, fx.hero, Talent::HomingMissileDamage);
    grant_talent(&mut fx.world, fx.hero, Talent::HomingMissileStun);
    let hp_before = fx.hp(fx.foe);
    fx.cast(0, HOMING_MISSILE, Target::Unit(wire_id(fx.foe)));
    assert!(
        fx.has_modifier(fx.foe, |m| m.kind.effect_id() == EffectId::HOMING_MISSILE),
        "target must carry Homing Missile debuff"
    );
    // Turn foe invisible mid-arming; missile must still track and hit!
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(ModifierKind::RuneInvisibility, None, None, Some(300)),
    );
    let (missile, foe) = (bota_proto::AbilityId::HOMING_MISSILE, fx.foe);
    let mut hits = ability_hits(&mut fx, 60, foe, missile); // Still arming at 2.0s.
    assert_eq!(
        fx.world.gyrocopter.missiles.len(),
        1,
        "still arming at 2.0s"
    );
    hits.extend(ability_hits(&mut fx, 60, foe, missile)); // Flies and hits by 4.0s.
    assert!(
        fx.world.gyrocopter.missiles.is_empty(),
        "missile must impact"
    );
    assert!(fx.world.held(fx.foe), "target must be stunned on impact");
    // 360 * 1.25 = 450 Magical; a level-15 Pudge resists 30.15% (25% base, 0.125% for each of
    // his 41.2 intelligence): 314.3.
    assert_eq!(
        hits,
        [314],
        "L4 +25% talent Homing Missile must deal 314 net Magical damage (hp was {hp_before:?})"
    );
    assert!(
        fx.world.fow_viewers.iter().any(|v| {
            v.side == Team::Radiant && v.radius == 400 && v.true_sight_radius == Fixed::ZERO
        }),
        "impact must grant 4s lingering vision via FowViewer"
    );

    // 2. Destructible: 3 hero attacks kill the missile before impact.
    let mut fx2 = gyro_fixture(600);
    fx2.set_level_and_skills(fx2.hero, 7, [0, 4, 0, 0]);
    fx2.cast(0, HOMING_MISSILE, Target::Unit(wire_id(fx2.foe)));
    let missile_entity = fx2.world.gyrocopter.missiles[0].entity;
    assert_eq!(fx2.world.kind.get(missile_entity), Some(&UnitKind::Ward));
    for hit_idx in 0..3 {
        let mut h = Hit::spell(
            Some(fx2.foe),
            None,
            missile_entity,
            100,
            DamageKind::Physical,
            rules::NOMINAL_BP,
        );
        h.attack = true;
        h.spell = false;
        h.striker = Some(bota_core::Striker::MeleeHero);
        fx2.world.hits.push_back(h);
        fx2.step(1);
        if hit_idx < 2 {
            assert!(
                fx2.world.alive(missile_entity),
                "survives {} hero hits",
                hit_idx + 1
            );
        }
    }
    assert!(
        !fx2.world.alive(missile_entity),
        "3 hero hits must destroy missile"
    );
    fx2.step(1);
    assert!(
        fx2.world.gyrocopter.missiles.is_empty(),
        "destroyed missile must be cleaned up"
    );

    // 3. Linken's Sphere blocks Homing Missile on impact.
    let mut fx3 = gyro_fixture(900);
    fx3.set_level_and_skills(fx3.hero, 7, [0, 4, 0, 0]);
    give_spell_block(&mut fx3.world, fx3.foe);
    let hp_linkens = fx3.hp(fx3.foe);
    fx3.cast(0, HOMING_MISSILE, Target::Unit(wire_id(fx3.foe)));
    fx3.world.set_order(fx3.hero, UnitOrder::Stand);
    fx3.world.set_order(fx3.foe, UnitOrder::Stand);
    fx3.step(140);
    assert!(fx3.world.gyrocopter.missiles.is_empty());
    assert!(!fx3.world.held(fx3.foe), "Linken's must block stun");
    assert_eq!(fx3.hp(fx3.foe), hp_linkens, "Linken's must block damage");

    // 4. Aghanim's Shard: fires Rocket Barrage after 1.0s delay and does NOT trigger Afterburner!
    let mut fx4 = gyro_fixture(500);
    fx4.set_level_and_skills(fx4.hero, 7, [4, 4, 0, 0]);
    grant_shard(&mut fx4.world, fx4.hero);
    let hp_shard = fx4.hp(fx4.foe);
    let ms_before = stats_of(&fx4.world, fx4.hero).move_speed;
    fx4.cast(0, HOMING_MISSILE, Target::Unit(wire_id(fx4.foe)));
    fx4.world.set_order(fx4.hero, UnitOrder::Stand);
    fx4.world.set_order(fx4.foe, UnitOrder::Stand);
    // Step 66 ticks (2.2s): missile is still arming (< 2.5s), Shard rockets fired from 1.0s and landed after 15t flight!
    fx4.step(66);
    assert!(
        fx4.hp(fx4.foe) < hp_shard - Fixed::from_int(100),
        "Shard Homing Missile must fire Rocket Barrage after 1.0s delay"
    );
    assert_eq!(
        stats_of(&fx4.world, fx4.hero).move_speed,
        ms_before,
        "Shard Homing Missile Rocket Barrage must NOT trigger Afterburner"
    );
}

#[test]
fn flak_cannon_split_attacks_charges_pierces_immunity_undispellable_and_talents() {
    let mut fx = gyro_fixture(300);
    let foe2 = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (700, 0));
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 4, 0]);
    grant_talent(&mut fx.world, fx.hero, Talent::FlakCannonAttacks);
    grant_talent(&mut fx.world, fx.hero, Talent::FlakCannonCooldown);

    // Give foe2 Debuff Immunity: Flak Cannon Physical split must pierce it.
    fx.world.put_modifier(
        foe2,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    fx.world.refresh_stats();

    fx.cast(0, FLAK_CANNON, Target::None);
    // Undispellable by Basic or Strong dispel.
    fx.world.dispel(fx.hero, Dispel::Buffs, DispelPower::Strong);
    let charges = fx
        .world
        .modifiers
        .get(fx.hero)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::FlakCannon { attacks_left } => Some(attacks_left),
                _ => None,
            })
        })
        .expect("Flak Cannon must be undispellable");
    assert_eq!(charges, 10, "L4 (7) + L20R (+3) = 10 Flak Cannon charges");

    // Verify L25R -6s cooldown (24s -> 18s = 540 ticks).
    let cd =
        fx.world.abilities.get(fx.hero).expect("book").slots[usize::from(FLAK_CANNON)].cooldown;
    assert_eq!(cd, 18 * rules::TICKS_PER_SECOND, "L25R talent -6s Flak CD");

    // Attack primary foe -> foe2 at 700 range takes Physical Flak Cannon projectile damage!
    let hp2_before = fx.hp(foe2);
    fx.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(fx.foe)),
        },
    );
    fx.step(45);
    assert!(
        fx.hp(foe2) < hp2_before,
        "Flak Cannon must hit debuff-immune secondary enemy within 1050 radius"
    );

    // Flak Cannon secondary projectiles must NOT trigger lifesteal (proc_modifiers: false).
    let run_flak_lifesteal = |with_flak: bool| {
        let mut f = gyro_fixture(300);
        let sec = f.spawn_seated(2, Team::Dire, HeroId::PUDGE, (700, 0));
        f.set_level_and_skills(f.hero, 12, [0, 0, 4, 0]);
        give_item(&mut f.world, f.hero, SlotId(0), ItemId::MORBID_MASK);
        if with_flak {
            f.cast(0, FLAK_CANNON, Target::None);
        }
        f.world.set_order(f.foe, UnitOrder::Stand);
        f.world.set_order(sec, UnitOrder::Stand);
        f.world.health.get_mut(f.hero).expect("gyro hp").hp = Fixed::from_int(300);
        let sec_hp0 = f.hp(sec);
        f.order(
            0,
            Order::Attack {
                target: Target::Unit(wire_id(f.foe)),
            },
        );
        f.step(45);
        if with_flak {
            assert!(
                f.hp(sec) < sec_hp0,
                "Flak secondary shot must damage enemy hero"
            );
        }
        f.hp(f.hero)
    };
    assert_eq!(
        run_flak_lifesteal(true),
        run_flak_lifesteal(false),
        "Flak Cannon secondary targets must not trigger attack lifesteal"
    );
}

#[test]
fn call_down_requires_cast_range_at_release() {
    use super::hero_harness::HeroTestFixture;
    use bota_proto::{AbilityId, AbilitySlot, HeroId, Target, Vec2};

    let mut f = HeroTestFixture::new(HeroId::GYROCOPTER, 1600);
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    let slot = book
        .slots
        .iter()
        .position(|held| held.id == AbilityId::CALL_DOWN)
        .unwrap();
    book.slots[slot].level = 1;
    let slot = AbilitySlot(slot as u8);
    let mana = f.world.mana.get(f.hero).unwrap().mana;
    let aim = |distance| Target::Pos(f.mid + Vec2::from_ints(distance, 0));
    assert!(!f.world.begin_ability(f.hero, slot, aim(4000)));
    assert_eq!(f.world.mana.get(f.hero).unwrap().mana, mana);
    assert_eq!(f.world.ability_state(f.hero, slot).unwrap().cooldown, 0);
    assert!(f.world.begin_ability(f.hero, slot, aim(300)));
}

#[test]
fn call_down_three_line_strikes_delay_damage_slow_dispel_immunity_and_talent() {
    let mut fx = gyro_fixture(400);
    let foe2 = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (900, 0));
    let foe3 = fx.spawn_seated(3, Team::Dire, HeroId::PUDGE, (1400, 0));
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 3]);
    grant_talent(&mut fx.world, fx.hero, Talent::CallDownCooldown);

    // Cast at foe1 (+400, 0): strikes at +400 (2.0s), +900 (3.0s), +1400 (4.0s).
    let hp1 = fx.hp(fx.foe);
    let hp2 = fx.hp(foe2);
    let hp3 = fx.hp(foe3);
    fx.cast(0, CALL_DOWN, Target::Pos(fx.mid + Vec2::from_ints(400, 0)));
    // Cast point 0.3s (9 ticks); the cooldown starts whole at it.
    let mut cd = 0;
    for _ in 0..12 {
        fx.step(1);
        cd = cd.max(
            fx.world.abilities.get(fx.hero).expect("book").slots[usize::from(CALL_DOWN)].cooldown,
        );
    }
    assert_eq!(
        cd,
        45 * rules::TICKS_PER_SECOND,
        "L15L -10s Call Down CD at L3 must be 45s"
    );

    // After 2.0s: strike 1 hits foe1, foe2 & foe3 untouched. L3 `damage` 500 Magical; a
    // level-one Pudge resists 27% (25% base, 0.125% for each of his 16 intelligence).
    let events: Vec<_> = (0..60)
        .flat_map(|_| fx.world.advance_trusted(&[]))
        .collect();
    let call_down = bota_proto::AbilityId::CALL_DOWN;
    assert_eq!(
        ability_hits_in(&events, fx.foe, call_down),
        [365],
        "strike 1 hits foe1 (hp was {hp1:?})"
    );
    assert!(
        fx.has_modifier(fx.foe, |m| m.kind.effect_id() == EffectId::CALL_DOWN_SLOW),
        "Call Down must apply slow debuff"
    );
    assert_eq!(fx.hp(foe2), hp2, "strike 2 has not landed yet");

    // Basic dispel removes Call Down slow.
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(
        !fx.has_modifier(fx.foe, |m| m.kind.effect_id() == EffectId::CALL_DOWN_SLOW),
        "Call Down slow must be basic dispellable"
    );

    // After +1.0s (3.0s): strike 2 hits foe2.
    assert_eq!(
        ability_hits(&mut fx, 30, foe2, call_down),
        [365],
        "strike 2 hits foe2"
    );
    assert_eq!(fx.hp(foe3), hp3, "strike 3 has not landed yet");

    // After +1.0s (4.0s): strike 3 hits foe3.
    assert_eq!(
        ability_hits(&mut fx, 30, foe3, call_down),
        [365],
        "strike 3 hits foe3"
    );
}

#[test]
fn side_gunner_scepter_targets_furthest_works_while_stunned_and_breakable() {
    let mut fx = gyro_fixture(250);
    let far_foe = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (650, 0));
    fx.world.refresh_sight();
    fx.set_level_and_skills(fx.hero, 12, [4, 4, 4, 2]);
    grant_scepter(&mut fx.world, fx.hero);

    // Stun Gyrocopter: Side Gunner must still fire at the FURTHEST enemy within 700!
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Stunned, None, None, Some(100)),
    );
    let near_hp = fx.hp(fx.foe);
    let far_hp = fx.hp(far_foe);
    fx.step(20);
    assert!(
        fx.hp(far_foe) < far_hp,
        "Side Gunner must attack furthest enemy within 700 while stunned"
    );
    assert_eq!(
        fx.hp(fx.foe),
        near_hp,
        "Side Gunner must prioritize furthest enemy over nearer enemy"
    );

    // Break suspends Side Gunner.
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(120)),
    );
    fx.step(10); // let any in-flight projectile land
    let far_hp_broken = fx.hp(far_foe);
    fx.step(60);
    assert!(
        fx.hp(far_foe) >= far_hp_broken,
        "Break must suspend Side Gunner"
    );
}

#[test]
fn afterburner_talent_doubles_rocket_barrage_speed_per_hit() {
    for talented in [false, true] {
        let mut f = gyro_fixture(250);
        f.set_level_and_skills(f.hero, 25, [4, 0, 0, 0]);
        if talented {
            grant_talent(&mut f.world, f.hero, Talent::AfterburnerSpeed);
        }
        let base = stats_of(&f.world, f.hero).move_speed;
        f.cast(0, ROCKET_BARRAGE, Target::None);
        for _ in 0..20 {
            f.step(1);
            f.world.ensure_stats(f.hero);
            if stats_of(&f.world, f.hero).move_speed > base {
                break;
            }
        }
        let bonus = Fixed::from_int(if talented { 2 } else { 1 });
        assert_eq!(stats_of(&f.world, f.hero).move_speed, base + bonus);
    }
}

#[test]
fn melee_hero_with_drafted_multishot_abilities_fires_secondary_targets() {
    use bota_proto::AbilityId;

    for ability in [
        AbilityId::FLAK_CANNON,
        AbilityId::SPLIT_SHOT,
        AbilityId::LIL_SHREDDER,
    ] {
        let mut fx = HeroTestFixture::new(HeroId::SVEN, 140);
        fx.world.drafted_kits.enabled = true;
        let extra = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (360, 0));
        let slot_idx = {
            let book = fx.world.abilities.get_mut(fx.hero).expect("book");
            let idx = book.slots.len();
            book.slots.push(crate::game::AbilityState {
                id: ability,
                level: 4,
                cooldown: 0,
                auto_cast: false,
            });
            idx
        };
        assert!(fx.world.begin_ability(
            fx.hero,
            bota_proto::AbilitySlot(slot_idx as u8),
            Target::None
        ));
        if ability == AbilityId::LIL_SHREDDER {
            fx.world.snapfire.shredders[0].extra_targets = 2;
        }
        fx.world.refresh_stats();
        let extra_hp = fx.hp(extra);
        fx.order(
            0,
            Order::Attack {
                target: Target::Unit(wire_id(fx.foe)),
            },
        );
        fx.step(35);
        assert!(
            fx.hp(extra) < extra_hp,
            "melee hero carrying {ability:?} must damage secondary enemy"
        );
    }
}

/// Each blow `ability` dealt `target` over the next `ticks`, in order: Gyrocopter's own swings and
/// Flak Cannon apart.
fn ability_hits(
    fx: &mut HeroTestFixture,
    ticks: u32,
    target: Entity,
    ability: bota_proto::AbilityId,
) -> Vec<i32> {
    (0..ticks)
        .flat_map(|_| ability_hits_in(&fx.world.advance_trusted(&[]), target, ability))
        .collect()
}

fn ability_hits_in(
    events: &[crate::game::Event],
    target: Entity,
    ability: bota_proto::AbilityId,
) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target: on,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(by)),
                ..
            } if on == wire_id(target) && by == ability => Some(amount),
            _ => None,
        })
        .collect()
}
