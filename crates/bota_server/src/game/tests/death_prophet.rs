//! End-to-end tests for Hero #11: Death Prophet (`npc_dota_hero_death_prophet`).

use bota_core::{Control, ModifierKind, Talent, hero_def, rules};
use bota_proto::{
    AbilityId, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, Order, SlotId, Target, Team,
    Vec2,
};

use crate::game::tests::hero_harness::{
    HeroTestFixture, give_item, give_spell_block, grant_scepter, grant_shard, grant_talent,
    push_attack_hit, stats_of,
};
use crate::game::{Entity, Event, Modifier, wire_id};

/// The events of the next `ticks` ticks.
fn run(fx: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks).flat_map(|_| fx.world.step()).collect()
}

/// Float rounding is the only slack: `value` is in thousandths.
fn assert_near(actual: Fixed, thousandths: i32, context: &str) {
    let expected = Fixed::from_ratio(thousandths, 1000);
    assert!(
        (actual - expected).abs() < Fixed::from_ratio(1, 1000),
        "{context}: expected {expected:?}, got {actual:?}"
    );
}

/// What `ability` mended `target` for in `events`, in total.
fn mended_by(events: &[Event], target: Entity, ability: AbilityId) -> i32 {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Healed {
                target: healed,
                amount,
                inflictor: Some(Inflictor::Ability(by)),
                ..
            } if healed == wire_id(target) && by == ability => Some(amount),
            _ => None,
        })
        .sum()
}

#[test]
fn death_prophet_spawns_universal_with_witchcraft() {
    let fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 400);
    let def = hero_def(HeroId::DEATH_PROPHET).expect("death prophet def");
    assert_eq!(def.unit.primary, None, "Death Prophet is Universal");
    assert_eq!(stats_of(&fx.world, fx.hero).damage, 45);
    assert!(fx.wears(fx.hero, ModifierKind::Witchcraft));
}

#[test]
fn death_prophet_universal_damage_scales_with_str_agi_int() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 400);
    assert_eq!(stats_of(&fx.world, fx.hero).damage, 45);
    // +10 STR (72 * 0.45 = 32.4 -> 32 -> 18+32=50)
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::OGRE_AXE);
    assert_eq!(stats_of(&fx.world, fx.hero).damage, 50);
    // +10 AGI (82 * 0.45 = 36.9 -> 36 -> 18+36=54)
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::BLADE_OF_ALACRITY);
    assert_eq!(stats_of(&fx.world, fx.hero).damage, 54);
    // +10 INT (92 * 0.45 = 41.4 -> 41 -> 18+41=59)
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::STAFF_OF_WIZARDRY);
    assert_eq!(stats_of(&fx.world, fx.hero).damage, 59);
}

#[test]
fn crypt_swarm_cone_wave_l20_talent_and_shard_charges_slow() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 550);
    fx.set_level_and_skills(fx.hero, 20, [4, 0, 0, 0]);
    fx.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    let foe_pos = fx.world.pos(fx.foe).expect("foe pos");
    fx.cast(0, 0, Target::Pos(foe_pos));
    // Crypt Swarm rank four deals 325 Magical through 27% resistance.
    assert_eq!(
        fx.step_hits_of(
            20,
            fx.foe,
            bota_proto::Inflictor::Ability(AbilityId::CRYPT_SWARM)
        ),
        [238]
    );

    let mut fx2 = HeroTestFixture::new(HeroId::DEATH_PROPHET, 550);
    fx2.set_level_and_skills(fx2.hero, 20, [4, 0, 0, 0]);
    grant_talent(&mut fx2.world, fx2.hero, Talent::CryptSwarmDamage);
    grant_shard(&mut fx2.world, fx2.hero);
    fx2.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    fx2.world.put_modifier(
        fx2.hero,
        crate::game::Modifier::new(ModifierKind::Disarmed, None, None, Some(120)),
    );
    fx2.step(1);
    let pos2 = fx2.world.pos(fx2.foe).expect("foe pos");
    fx2.cast(0, 0, Target::Pos(pos2));
    // The level-20 talent adds 110 Magical.
    assert_eq!(
        fx2.step_hits_of(
            20,
            fx2.foe,
            bota_proto::Inflictor::Ability(AbilityId::CRYPT_SWARM)
        ),
        [318]
    );
    assert!(
        fx2.has_modifier(fx2.foe, |m| m.kind.effect_id()
            == EffectId::CRYPT_SWARM_SLOW),
        "Shard Crypt Swarm applies 100% slow"
    );
    // With Shard (2 charges, 1s use CD), can cast a second time after 1s without waiting 7s.
    fx2.step(35);
    fx2.cast(0, 0, Target::Pos(pos2));
    assert_eq!(
        fx2.step_hits_of(
            30,
            fx2.foe,
            bota_proto::Inflictor::Ability(AbilityId::CRYPT_SWARM)
        ),
        [318]
    );
}

#[test]
fn silence_projectile_applies_aoe_silence_and_l15_aoe_talent() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 350);
    fx.set_level_and_skills(fx.hero, 15, [0, 4, 0, 0]);
    fx.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    // Target point is 870u from DP (within 900u cast range) and 520u from foe (outside 450u, inside 575u).
    let target_spot = fx.mid + Vec2::from_ints(350 + 520, 0);
    fx.cast(0, 1, Target::Pos(target_spot));
    fx.step(30);
    assert!(
        !fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            ModifierKind::Control {
                control: Control::Silence,
                ..
            }
        )),
        "foe at 520u is outside base 450u Silence radius"
    );

    let mut fx2 = HeroTestFixture::new(HeroId::DEATH_PROPHET, 350);
    fx2.set_level_and_skills(fx2.hero, 15, [0, 4, 0, 0]);
    fx2.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    grant_talent(&mut fx2.world, fx2.hero, Talent::SilenceAoe);
    fx2.cast(0, 1, Target::Pos(target_spot));
    fx2.step(30);
    assert!(
        fx2.has_modifier(fx2.foe, |m| {
            m.kind.effect_id() == EffectId::DEATH_PROPHET_SILENCE
        }),
        "L15 talent widens Silence AoE to 575u and silences foe"
    );
}

#[test]
fn spirit_siphon_drains_heals_breaks_on_range_and_scepter_steals_as() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 350);
    fx.set_level_and_skills(fx.hero, 15, [0, 0, 4, 0]);
    grant_scepter(&mut fx.world, fx.hero);
    // Give foe enough attack speed so -120 AS slow stays above Dota's MIN_ATTACK_SPEED (20) floor.
    super::hero_harness::give_item(
        &mut fx.world,
        fx.foe,
        bota_proto::SlotId(1),
        bota_core::item_by_key("item_moon_shard").expect("moon shard"),
    );
    fx.world.refresh_stats();
    fx.world.health.get_mut(fx.hero).expect("hp").hp -= Fixed::from_int(300);
    let dp_hp_start = fx.hp(fx.hero);
    let dp_as_before = stats_of(&fx.world, fx.hero).attack_speed;
    let foe_as_before = stats_of(&fx.world, fx.foe).attack_speed;

    fx.cast(0, 2, Target::Unit(wire_id(fx.foe)));
    let mut pulses = fx.step_hits_of(
        12,
        fx.foe,
        bota_proto::Inflictor::Ability(AbilityId::SPIRIT_SIPHON),
    );
    assert!(
        fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            ModifierKind::SpiritSiphon { .. }
        )),
        "Spirit Siphon debuff applied"
    );
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_speed,
        dp_as_before + Fixed::from_int(120),
        "Scepter Spirit Siphon grants +120 AS to Death Prophet"
    );
    assert_eq!(
        stats_of(&fx.world, fx.foe).attack_speed,
        foe_as_before - Fixed::from_int(120),
        "Scepter Spirit Siphon slows enemy hero AS by 120"
    );

    pulses.extend(fx.step_hits_of(
        60,
        fx.foe,
        bota_proto::Inflictor::Ability(AbilityId::SPIRIT_SIPHON),
    ));
    // Rank-four 100 DPS plus 2% of 700 maximum HP, at four ticks/s through 27% MR.
    assert_eq!(pulses, [21; 9]);
    assert!(
        fx.hp(fx.hero) > dp_hp_start,
        "Spirit Siphon heals Death Prophet"
    );

    fx.world.transform.get_mut(fx.foe).expect("t").pos = fx.mid + Vec2::from_ints(900, 0);
    fx.step(2);
    assert!(
        !fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            ModifierKind::SpiritSiphon { .. }
        )),
        "Spirit Siphon breaks beyond 750u"
    );
}

#[test]
fn exorcism_spawns_spirits_damages_and_l25_unslowable() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 300);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 3]);
    grant_talent(&mut fx.world, fx.hero, Talent::ExorcismSpirits);
    grant_talent(&mut fx.world, fx.hero, Talent::ExorcismUnslowable);

    fx.world.health.get_mut(fx.hero).expect("hp").hp -= Fixed::from_int(400);
    let foe_hp_before = fx.hp(fx.foe);

    fx.cast(0, 3, Target::None);
    fx.step(30);
    assert!(
        fx.has_modifier(fx.hero, |m| matches!(
            m.kind,
            ModifierKind::Exorcism {
                unslowable: true,
                ..
            }
        )),
        "Exorcism active with L25 unslowable"
    );

    let ms_before_slow = stats_of(&fx.world, fx.hero).move_speed;
    fx.world.apply_ability_mod(
        fx.hero,
        ModifierKind::Slowed { pct: 50 },
        Some(fx.foe),
        bota_proto::AbilityId::ROT,
        Some(60),
    );
    fx.world.ensure_stats(fx.hero);
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        ms_before_slow,
        "L25 talent makes Death Prophet unslowable during Exorcism"
    );

    fx.step(120);
    assert!(
        fx.hp(fx.foe) < foe_hp_before,
        "Exorcism spirits deal Physical damage to nearby enemy"
    );
    assert!(
        !fx.world.death_prophet.spirits.is_empty(),
        "Exorcism spirits are active"
    );
}

#[test]
fn witchcraft_ms_scales_with_level_and_attacks_launch_healing_ghosts() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 350);
    let ms_l1 = stats_of(&fx.world, fx.hero).move_speed;
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 0]);
    grant_talent(&mut fx.world, fx.hero, Talent::WitchcraftSpirit);
    let ms_l25 = stats_of(&fx.world, fx.hero).move_speed;
    // Witchcraft adds 0.5% per level to the 295 base (Dota's `movement_speed_pct` +0.5 per hero
    // level, confirmed on the real 7.42a server: 296.475 at level 1, 331.875 at level 25).
    assert_near(ms_l1, 296_475, "Witchcraft MS at level 1");
    assert_near(ms_l25, 331_875, "Witchcraft MS at level 25");

    fx.world.apply_ability_mod(
        fx.hero,
        ModifierKind::Broken,
        Some(fx.foe),
        bota_proto::AbilityId::ROT,
        Some(30),
    );
    fx.world.ensure_stats(fx.hero);
    assert_near(
        stats_of(&fx.world, fx.hero).move_speed,
        295_000,
        "Break suspends Witchcraft MS bonus",
    );
    fx.step(35);

    fx.world.health.get_mut(fx.hero).expect("hp").hp -= Fixed::from_int(300);
    let dp_hp_before = fx.hp(fx.hero);
    fx.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(fx.foe)),
        },
    );
    fx.step(40);
    assert!(
        fx.world
            .death_prophet
            .spirits
            .iter()
            .filter(|s| !s.exorcism)
            .count()
            >= 2,
        "L25 Witchcraft launches 2 ghosts on attack"
    );
    fx.step(60);
    assert!(
        fx.hp(fx.hero) > dp_hp_before,
        "Returning Witchcraft ghosts heal Death Prophet"
    );
}

#[test]
fn l10_stat_talents_apply_hp_and_damage() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 400);
    fx.set_level_and_skills(fx.hero, 10, [4, 1, 4, 1]);
    let hp_before = fx.max_hp(fx.hero);
    let dmg_before = stats_of(&fx.world, fx.hero).damage;
    grant_talent(&mut fx.world, fx.hero, Talent::Hp200);
    grant_talent(&mut fx.world, fx.hero, Talent::AttackDamage20);
    assert_eq!(fx.max_hp(fx.hero), hp_before + Fixed::from_int(200));
    assert_eq!(stats_of(&fx.world, fx.hero).damage, dmg_before + 20);
}

#[test]
fn exorcism_skips_ethereal_and_credits_only_post_mitigation_damage() {
    // Ethereal enemy takes zero physical damage and grants zero Exorcism heal credit.
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 300);
    fx.set_level_and_skills(fx.hero, 18, [4, 4, 4, 3]);
    fx.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    fx.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    fx.world.apply_ability_mod(
        fx.foe,
        ModifierKind::Ethereal { pct: 40 },
        Some(fx.foe),
        AbilityId::ROT,
        Some(200),
    );
    fx.world.ensure_stats(fx.foe);
    let foe_hp_before = fx.hp(fx.foe);
    fx.cast(0, 3, Target::None);
    fx.step(90);
    assert_eq!(
        fx.hp(fx.foe),
        foe_hp_before,
        "Ethereal target takes no Exorcism physical damage"
    );
    let credited = fx
        .world
        .death_prophet
        .exorcisms
        .iter()
        .find(|e| e.owner == fx.hero)
        .map_or(0, |e| e.damage_dealt);
    assert_eq!(
        credited, 0,
        "Ethereal target must not grant phantom Exorcism heal credit"
    );
}

#[test]
fn death_clears_exorcism_spirits_and_siphon_across_immediate_buyback() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 300);
    fx.set_level_and_skills(fx.hero, 18, [4, 4, 4, 3]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.world.seats[0].gold = 10_000;
    fx.cast(0, 3, Target::None);
    fx.cast(0, 2, Target::Unit(wire_id(fx.foe)));
    fx.step(30);
    assert!(!fx.world.death_prophet.exorcisms.is_empty());
    assert!(!fx.world.death_prophet.siphons.is_empty());
    assert!(!fx.world.death_prophet.spirits.is_empty());

    // Kill DP and immediately buy back on the very next tick.
    fx.world.kill_by_hp_removal(fx.foe, fx.hero);
    assert!(
        fx.world.death_prophet.exorcisms.is_empty(),
        "Exorcism cleared immediately on death"
    );
    assert!(
        fx.world.death_prophet.spirits.is_empty(),
        "Exorcism spirits cleared immediately on death"
    );
    assert!(
        fx.world.death_prophet.siphons.is_empty(),
        "Spirit Siphon links cleared immediately on death"
    );
    assert!(
        !fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            ModifierKind::SpiritSiphon { .. }
        )),
        "Victim's Spirit Siphon debuff cleared immediately on caster death"
    );

    fx.order(0, Order::Buyback);
    fx.step(2);
    assert!(fx.world.alive(fx.hero), "Death Prophet bought back");
    assert!(
        fx.world.death_prophet.exorcisms.is_empty() && fx.world.death_prophet.siphons.is_empty(),
        "Exorcism and Spirit Siphon do not survive death across buyback"
    );
}

#[test]
fn charges_tick_while_dead_and_refresh_restores_them() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 300);
    fx.set_level_and_skills(fx.hero, 10, [4, 1, 1, 1]);
    // Level 1 Spirit Siphon has 1 charge; spend it then die.
    fx.cast(0, 2, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    let rec_before = fx
        .world
        .death_prophet
        .charges
        .iter()
        .find(|c| c.owner == fx.hero && c.ability == AbilityId::SPIRIT_SIPHON)
        .expect("charge slot")
        .recharge_left;
    assert!(rec_before > 30);

    fx.world.kill_by_hp_removal(fx.foe, fx.hero);
    assert!(!fx.world.alive(fx.hero));
    fx.step(30);
    let rec_after = fx
        .world
        .death_prophet
        .charges
        .iter()
        .find(|c| c.owner == fx.hero && c.ability == AbilityId::SPIRIT_SIPHON)
        .expect("charge slot")
        .recharge_left;
    assert_eq!(
        rec_after,
        rec_before - 30,
        "Charge recharge timer must keep ticking while dead, one tick per tick for 30 ticks"
    );

    fx.world.refresh_cooldowns(fx.hero, true);
    assert_eq!(
        fx.world
            .remaining_charges(fx.hero, AbilityId::SPIRIT_SIPHON),
        Some(1),
        "refresh restores charges"
    );
    let slot = fx.world.abilities.get(fx.hero).unwrap().slots[2];
    assert_eq!(
        fx.world.project_ability_charges(fx.hero, &slot),
        (1, 0),
        "refresh clears recharge timer"
    );
    assert!(
        !fx.world
            .death_prophet
            .charges
            .iter()
            .any(|c| c.owner == fx.hero && c.ability == AbilityId::SPIRIT_SIPHON),
        "full-pool charge row is pruned on refresh"
    );
}

#[test]
fn linken_blocked_spirit_siphon_spends_charge_and_shard_cd_preserved() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 300);
    fx.set_level_and_skills(fx.hero, 15, [4, 4, 2, 2]);
    // Level 2 Spirit Siphon has 2 charges; Linken's Sphere blocks cast and must spend 1 charge.
    give_spell_block(&mut fx.world, fx.foe);
    fx.cast(0, 2, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    assert!(
        fx.world.death_prophet.siphons.is_empty(),
        "Linken's Sphere blocks Spirit Siphon tether"
    );
    let slot = fx
        .world
        .death_prophet
        .charges
        .iter()
        .find(|c| c.owner == fx.hero && c.ability == AbilityId::SPIRIT_SIPHON)
        .expect("charge slot");
    assert_eq!(
        slot.charges, 1,
        "Linken-blocked Spirit Siphon must still spend 1 charge"
    );

    // Shard Crypt Swarm: restoring 1 -> 2 charges must NOT wipe an active 1s between-cast cooldown.
    grant_shard(&mut fx.world, fx.hero);
    fx.step(1);
    let foe_pos = fx.world.pos(fx.foe).expect("pos");
    fx.cast(0, 0, Target::Pos(foe_pos));
    fx.step(8);
    // Simulate charge restore timer about to finish while 1s between-cast cooldown is still active.
    if let Some(cs) = fx
        .world
        .death_prophet
        .charges
        .iter_mut()
        .find(|c| c.owner == fx.hero && c.ability == AbilityId::CRYPT_SWARM)
    {
        cs.recharge_left = 1;
    }
    let cd_before = fx.world.abilities.get(fx.hero).expect("book").slots[0].cooldown;
    assert!(
        cd_before > 5 && cd_before <= 30,
        "Shard Crypt Swarm has active 1s between-cast cooldown"
    );
    fx.step(1);
    let cd_after = fx.world.abilities.get(fx.hero).expect("book").slots[0].cooldown;
    assert_eq!(
        cd_after,
        cd_before - 1,
        "Restoring 1->2 charges must not wipe Shard Crypt Swarm's active between-cast cooldown"
    );
}

#[test]
fn exorcism_tower_damage_and_per_spirit_return_heal() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 300);
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 3, 1]);
    // Park enemy hero far away and spawn a Dire T1 tower (12 armor) 300 units from DP.
    fx.world.transform.get_mut(fx.foe).expect("foe").pos = fx.mid + Vec2::from_ints(5000, 0);
    let dp_pos = fx.world.pos(fx.hero).expect("dp pos");
    let tower = fx.world.spawn_unit(
        bota_core::tower_def(1),
        Team::Dire,
        dp_pos + Vec2::from_ints(300, 0),
    );
    fx.world.settle();
    fx.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    fx.world.refresh_sight();

    let tower_hp0 = fx.hp(tower);
    fx.cast(0, 3, Target::None);
    // Step until at least 1 spirit hits the tower.
    let mut first_hit_dmg = Fixed::ZERO;
    for _ in 0..90 {
        let before = fx.hp(tower);
        fx.step(1);
        let after = fx.hp(tower);
        if after < before {
            first_hit_dmg = before - after;
            break;
        }
    }
    assert!(
        first_hit_dmg > Fixed::ZERO && first_hit_dmg <= Fixed::from_int(12),
        "L1 Exorcism spirit hit vs Dire T1 tower must apply 50% building * 50% hero-vs-structure (~9-10 dmg): got {first_hit_dmg:?} (total tower loss={:?})",
        tower_hp0 - fx.hp(tower)
    );

    // MED 5: When 40s Exorcism expires, surviving spirits return individually and heal on arrival;
    // modifier_death_prophet_exorcism remains active until the last spirit returns.
    let dp_pos = fx.world.pos(fx.hero).expect("dp pos");
    fx.world.transform.get_mut(tower).expect("tower").pos = dp_pos + Vec2::from_ints(5000, 0);
    fx.step(30);
    fx.world.health.get_mut(fx.hero).expect("hp").hp -= Fixed::from_int(400);
    if let Some(exo) = fx
        .world
        .death_prophet
        .exorcisms
        .iter_mut()
        .find(|e| e.owner == fx.hero)
    {
        exo.damage_dealt = i64::from(Fixed::from_int(800).raw);
        exo.ticks_left = 1;
    }
    for sp in &mut fx.world.death_prophet.spirits {
        if sp.owner == fx.hero && sp.exorcism {
            sp.pos = dp_pos + Vec2::from_ints(350, 0);
        }
    }
    let hp_before_expiry = fx.hp(fx.hero);
    let first = run(&mut fx, 1);
    assert_eq!(
        mended_by(&first, fx.hero, AbilityId::EXORCISM),
        0,
        "No instant lump-sum heal before spirits arrive back at DP"
    );
    assert!(
        fx.has_modifier(fx.hero, |m| matches!(m.kind, ModifierKind::Exorcism { .. })),
        "Exorcism modifier must stay active while finishing spirits are flying back"
    );
    assert!(
        fx.world
            .death_prophet
            .spirits
            .iter()
            .any(|s| s.owner == fx.hero && s.exorcism && s.finishing && s.returning),
        "Surviving spirits switch to finishing+returning on 40s expiry"
    );
    fx.step(35);
    assert!(
        fx.hp(fx.hero) >= hp_before_expiry + Fixed::from_int(180),
        "Returning spirits heal DP (~25% of 800 = 200) upon arrival: before={hp_before_expiry:?}, after={:?}",
        fx.hp(fx.hero)
    );
    assert!(
        !fx.has_modifier(fx.hero, |m| matches!(m.kind, ModifierKind::Exorcism { .. })),
        "Exorcism modifier clears once all returning spirits arrive"
    );
}

#[test]
fn witchcraft_attack_spirit_travels_at_1300_and_is_disjointable() {
    assert_eq!(rules::WITCHCRAFT_ATTACK_SPIRIT_SPEED, 1300);

    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 450);
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 20);
    let spirit = fx
        .world
        .death_prophet
        .spirits
        .iter()
        .find(|s| s.owner == fx.hero && !s.exorcism)
        .expect("Witchcraft spirit spawned");
    assert_eq!(
        spirit.speed, 1300,
        "Witchcraft attack-spirit must travel at 1300 u/s"
    );

    fx.world.disjoint(fx.foe);
    assert!(
        fx.world
            .death_prophet
            .spirits
            .iter()
            .all(|s| s.exorcism || s.target != Some(fx.foe)),
        "outbound Witchcraft attack-spirit must be disjointable"
    );
}

#[test]
fn death_prophet_silence_requires_cast_range_at_release() {
    use super::hero_harness::HeroTestFixture;
    use bota_proto::{AbilityId, AbilitySlot, HeroId, Target, Vec2};

    let mut f = HeroTestFixture::new(HeroId::DEATH_PROPHET, 1600);
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    let slot = book
        .slots
        .iter()
        .position(|held| held.id == AbilityId::SILENCE)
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
fn crypt_swarm_requires_cast_range_at_release() {
    use super::hero_harness::HeroTestFixture;
    use bota_proto::{AbilityId, AbilitySlot, HeroId, Target, Vec2};

    let mut f = HeroTestFixture::new(HeroId::DEATH_PROPHET, 1600);
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    let slot = book
        .slots
        .iter()
        .position(|held| held.id == AbilityId::CRYPT_SWARM)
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

/// Eldwurm's Edda lifts Crypt Swarm to a fifth rank: the cast still goes out, and its wave
/// carries the half step past rank four.
#[test]
fn crypt_swarm_casts_at_eldwurms_edda_rank_and_outdamages_rank_four() {
    use super::hero_harness::consume_edda;

    let dealt = |edda: bool| {
        let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 550);
        fx.set_level_and_skills(fx.hero, 20, [4, 0, 0, 0]);
        if edda {
            consume_edda(&mut fx.world, fx.hero, AbilityId::CRYPT_SWARM);
        }
        fx.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        let at = fx.world.pos(fx.foe).expect("foe pos");
        fx.cast(0, 0, Target::Pos(at));
        fx.step_hits_of(
            20,
            fx.foe,
            bota_proto::Inflictor::Ability(AbilityId::CRYPT_SWARM),
        )
    };
    // Rank five continues Crypt Swarm’s damage progression to 362.5 Magical.
    assert_eq!(dealt(false), [238]);
    assert_eq!(dealt(true), [265]);
}

#[test]
fn spirit_siphon_drains_every_point_of_its_damage_per_second() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 1500);
    fx.set_level_and_skills(fx.hero, 15, [0, 0, 1, 0]);
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(250)),
    );
    let at = fx.pos(fx.hero) + Vec2::from_ints(300, 0);
    let creep = crate::game::tests::hero_harness::spawn_creep(&mut fx.world, Team::Dire, at);
    fx.world.set_order(creep, crate::game::UnitOrder::Hold);
    fx.world
        .stats
        .get_mut(creep)
        .expect("creep")
        .magic_resist_bp = 0;
    fx.cast(0, 2, Target::Unit(wire_id(creep)));
    let siphon = Some(bota_proto::Inflictor::Ability(AbilityId::SPIRIT_SIPHON));
    let mut loss = Fixed::ZERO;
    let mut reports = Vec::new();
    let full = fx.hp(creep);
    for _ in 0..8 * rules::TICKS_PER_SECOND {
        // Start each beat at full health to isolate the damage from regeneration.
        fx.world.health.get_mut(creep).expect("creep").hp = full;
        for event in fx.world.step() {
            if let bota_proto::EventKind::Damaged {
                amount,
                target,
                inflictor,
                ..
            } = event.kind()
                && target == wire_id(creep)
                && inflictor == siphon
            {
                loss += full - fx.hp(creep);
                reports.push(amount);
            }
        }
    }
    // 25 DPS for six seconds, four beats per second, reports 7 for each 6.25.
    assert_eq!(loss, Fixed::from_int(25 * 6));
    assert_eq!(reports, [7; 24]);
}
