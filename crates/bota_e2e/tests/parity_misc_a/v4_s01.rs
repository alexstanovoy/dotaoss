//! Causal, protocol-only migration of `parity_v4_s01` (22 tests).

use bota_proto::{
    AbilityId, ControlKind, CreepTier, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ModifierSpec, ObjectiveKind, ObjectiveSet, StatusFlags, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, dist_units, east, ms, offset, secs};

#[test]
fn blood_rite_and_nethertoxin_publish_ground_zones_to_viewers() {
    let (mut s, [bs, viper]) = TestServer::arena_duel_at(HeroId::BLOODSEEKER, HeroId::VIPER, 400);
    s.hero(bs).learn(AbilityId::BLOOD_RITE, 1);
    s.hero(viper).learn(AbilityId::NETHERTOXIN, 1);
    let spot = east(ARENA_WEST, 200);
    s.hero(bs).cast_on(AbilityId::BLOOD_RITE, spot);
    s.hero(viper).cast_on(AbilityId::NETHERTOXIN, spot);
    s.advance(secs(1.0));
    let abilities: Vec<_> = s
        .view_of(bs)
        .ground_zones
        .iter()
        .map(|z| z.ability)
        .collect();
    assert!(
        abilities.contains(&AbilityId::BLOOD_RITE) && abilities.contains(&AbilityId::NETHERTOXIN)
    );
}

#[test]
fn phoenix_fire_spirits_and_viper_nethertoxin_publish_linear_projectiles() {
    let (mut s, [phoenix, viper]) = TestServer::arena_duel_at(HeroId::PHOENIX, HeroId::VIPER, 950);
    s.hero(phoenix)
        .learn(AbilityId::FIRE_SPIRITS, 1)
        .cast(AbilityId::FIRE_SPIRITS);
    s.hero(viper).learn(AbilityId::NETHERTOXIN, 1);
    s.advance(ms(70));
    s.hero(phoenix)
        .cast_on(AbilityId::LAUNCH_FIRE_SPIRIT, east(ARENA_WEST, 950));
    s.hero(viper).cast_on(AbilityId::NETHERTOXIN, ARENA_WEST);
    let mut saw_spirit = false;
    let mut saw_toxin = false;
    for _ in 0..25 {
        s.advance(ms(34));
        for p in &s.view_of(phoenix).projectiles {
            if !p.homing && p.inflictor == Some(Inflictor::Ability(AbilityId::LAUNCH_FIRE_SPIRIT)) {
                saw_spirit = true;
            }
            if !p.homing && p.inflictor == Some(Inflictor::Ability(AbilityId::NETHERTOXIN)) {
                saw_toxin = true;
            }
        }
    }
    assert!(saw_spirit && saw_toxin);
}

#[test]
fn chaos_knight_shard_chaos_bolt_illusion_deals_full_damage() {
    let (mut s, [ck, axe]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::AXE, 350);
    s.hero(ck)
        .level(11)
        .learn(AbilityId::CHAOS_BOLT, 1)
        .learn(AbilityId::PHANTASM, 1)
        .shard()
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(ms(40));
    let (ck_min, ck_max) = (s.view(ck).attack_damage_min, s.view(ck).attack_damage_max);
    let axe_armor = f64::from(s.view(axe).armor.raw) / f64::from(Fixed::ONE.raw);
    let mult = 1.0 - (0.06 * axe_armor) / (1.0 + 0.06 * axe_armor.abs());
    let exp_min = (f64::from(ck_min) * mult).floor() as i32;
    let exp_max = (f64::from(ck_max) * mult).ceil() as i32;

    let mark = s.checkpoint();
    s.hero(ck).cast_on(AbilityId::CHAOS_BOLT, axe);
    s.wait_until(secs(1.5), "Shard Chaos Bolt illusion spawns", |s| {
        !s.illusions_of(ck).is_empty()
    });
    let ill = s.illusions_of(ck)[0];
    s.hero(ck).stop();
    s.wait_until(secs(3.0), "Shard illusion hits Axe", |s| {
        s.events_for(ck)
            .since(mark)
            .damaged(axe)
            .by_source(ill.id())
            .by_attack()
            .any()
    });
    let dealt = s
        .events_for(ck)
        .since(mark)
        .damaged(axe)
        .by_source(ill.id())
        .by_attack()
        .amounts()[0];
    assert!(
        (exp_min - 1..=exp_max + 1).contains(&dealt),
        "dealt={dealt}, expected [{exp_min}..={exp_max}]"
    );
}

#[test]
fn chaos_knight_chaos_strike_lifesteal_applies_creep_penalty_and_ignores_heal_amp() {
    let (mut s, [ck, _axe]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::AXE, 3000);
    s.hero(ck)
        .level(10)
        .learn(AbilityId::CHAOS_STRIKE, 4)
        .item("item_holy_locket")
        .set_pools(40, 100);
    let creep = s.spawn_demo_lane_creep(
        ck,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 120),
    );
    let ck_id = s.view(ck).id;
    let creep_id = creep.id();
    s.hero(ck).attack(creep);
    let mut observed = None;
    for _ in 0..300 {
        let hp0 = s.view(ck).hp;
        let mark = s.checkpoint();
        s.advance(ms(34));
        let evs = s.events_for(ck).since(mark);
        if let Some(dmg) = evs.all().find_map(|ev| match ev.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                critical: true,
                amount,
                ..
            } if src == ck_id && target == creep_id => Some(amount),
            _ => None,
        }) {
            let healed = evs
                .all()
                .find_map(|ev| match ev.kind {
                    EventKind::Healed { target, amount, .. } if target == ck_id => Some(amount),
                    _ => None,
                })
                .unwrap_or_else(|| s.view(ck).hp.saturating_sub(hp0));
            observed = Some((dmg, healed));
            break;
        }
    }
    let (dmg, healed) = observed.expect("Chaos Strike crit landed on creep");
    let expected = dmg * 36 / 100;
    assert!(
        (healed - expected).abs() <= 1,
        "dmg={dmg}, healed={healed}, exp={expected}"
    );
}

#[test]
fn chaos_knight_scepter_phantasm_passive_triggers_on_manta_style() {
    let (mut s, [ck, _axe]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::AXE, 3000);
    s.hero(ck)
        .level(18)
        .learn(AbilityId::PHANTASM, 3)
        .scepter()
        .item(ItemId::MANTA);
    let mut extra = 0usize;
    for _ in 0..16 {
        s.hero(ck).refresh().use_item(ItemId::MANTA);
        s.advance(ms(210));
        let count = s.illusions_of(ck).len();
        assert!(count >= 2);
        extra += count - 2;
    }
    assert!(extra > 0);
}

#[test]
fn chaos_knight_armageddon_teleports_nearby_illusions_and_destroys_trees() {
    let (mut s, [ck, _axe]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::AXE, 3000);
    s.hero(ck)
        .level(7)
        .learn(AbilityId::PHANTASM, 1)
        .cast(AbilityId::PHANTASM);
    s.wait_until(secs(1.0), "Phantasm spawns illusions", |s| {
        !s.illusions_of(ck).is_empty()
    });
    let west = east(ARENA_WEST, -500);
    s.hero(ck).move_to(west).until_arrived();
    let tree_spot = east(s.view(ck).pos, 120);
    s.plant_tree(ck, tree_spot);
    assert!(!s.view_of(ck).planted_trees.is_empty());

    s.hero(ck)
        .cast_on(AbilityId::ARMAGEDDON, east(ARENA_WEST, 300))
        .until_effect(ck, EffectId::ARMAGEDDON_CHARGE);
    let launch = s.view(ck).pos;
    let max_ill_dist = s
        .illusions_of(ck)
        .into_iter()
        .map(|u| dist_units(s.unit_view(u).pos, launch))
        .max()
        .unwrap_or(0);
    s.advance(secs(1.5));
    let charged_east = (s.view(ck).pos.x - launch.x).to_int();
    assert!(
        max_ill_dist <= 220 && s.view_of(ck).planted_trees.is_empty() && charged_east >= 500,
        "max_ill_dist={max_ill_dist}, trees={}, dx={charged_east}",
        s.view_of(ck).planted_trees.len()
    );
}

#[test]
fn legion_commander_can_cast_press_the_attack_during_duel() {
    let (mut s, [lc, axe]) = TestServer::arena_duel_at(HeroId::LEGION_COMMANDER, HeroId::AXE, 140);
    s.hero(lc)
        .level(7)
        .learn(AbilityId::DUEL, 1)
        .learn(AbilityId::PRESS_THE_ATTACK, 1)
        .cast_on(AbilityId::DUEL, axe)
        .until_effect(lc, EffectId::DUEL);
    s.hero(lc)
        .try_cast_on(AbilityId::PRESS_THE_ATTACK, lc)
        .expect_accepted();
    s.wait_for_effect(lc, EffectId::PRESS_THE_ATTACK, secs(0.5));
}

#[test]
fn legion_commander_moment_of_courage_waits_until_lc_is_attacking() {
    let (mut s, [lc, sniper]) =
        TestServer::arena_duel_at(HeroId::LEGION_COMMANDER, HeroId::SNIPER, 450);
    s.hero(lc).learn(AbilityId::MOMENT_OF_COURAGE, 4);
    s.hero(sniper)
        .item("item_hyperstone")
        .item("item_hyperstone");
    let mark = s.checkpoint();
    s.hero(sniper).attack(lc);
    s.assert_stays(secs(4.0), "MoC does not trigger while LC is idle", |s| {
        s.view(lc)
            .ability_cooldown_remaining(AbilityId::MOMENT_OF_COURAGE)
            == secs(0.0)
            && !s.view(lc).has_effect(EffectId::MOMENT_OF_COURAGE_LIFESTEAL)
    });
    assert!(s.events_for(lc).since(mark).damaged(lc).count() >= 4);
}

#[test]
fn legion_commander_moment_of_courage_lifesteal_not_amplified_by_holy_locket() {
    let (mut s, [lc, axe]) = TestServer::arena_duel_at(HeroId::LEGION_COMMANDER, HeroId::AXE, 120);
    s.hero(lc)
        .level(15)
        .learn(AbilityId::MOMENT_OF_COURAGE, 4)
        .item("item_holy_locket")
        .set_pools(50, 100);
    for _ in 0..4 {
        s.hero(axe).item("item_vitality_booster");
    }
    s.hero(axe).item("item_hyperstone").item("item_hyperstone");
    let lc_id = s.view(lc).id;
    let axe_for_lc = s.entity_of(lc, axe).expect("LC sees Axe");
    s.hero(lc).attack(axe);
    s.hero(axe).attack(lc);
    let mut observed = None;
    for _ in 0..180 {
        let mark = s.checkpoint();
        s.advance(ms(34));
        let evs = s.events_for(lc).since(mark);
        if let Some(healed) = evs.all().find_map(|ev| match ev.kind {
            EventKind::Healed {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::MOMENT_OF_COURAGE)),
                amount,
                ..
            } if target == lc_id => Some(amount),
            _ => None,
        }) {
            let dmg = evs
                .all()
                .find_map(|ev| match ev.kind {
                    EventKind::Damaged {
                        source: Some(src),
                        target,
                        amount,
                        ..
                    } if src == lc_id && target == axe_for_lc => Some(amount),
                    _ => None,
                })
                .unwrap_or(0);
            if dmg > 0 {
                observed = Some((dmg, healed));
                break;
            }
        }
    }
    let (dmg, healed) = observed.expect("MoC counterattack lifesteal landed");
    assert!(
        (healed - dmg * 85 / 100).abs() <= 2,
        "dmg={dmg}, healed={healed}"
    );
}

#[test]
fn mirana_sacred_arrow_creep_kill_does_not_deal_overkill_pure_damage_to_fatal_bonds() {
    let (mut s, [mirana, warlock, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MIRANA)
                .at(ARENA_WEST)
                .learn(AbilityId::SACRED_ARROW, 1),
            SeatSpec::radiant(HeroId::WARLOCK)
                .at(offset(ARENA_WEST, 0, 200))
                .learn(AbilityId::FATAL_BONDS, 4),
            SeatSpec::dire(HeroId::AXE).at(offset(ARENA_WEST, 300, 150)),
        ])
        .build();
    let creep = s.spawn_demo_lane_creep(
        mirana,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 300),
    );
    s.hero(warlock)
        .cast_on(AbilityId::FATAL_BONDS, creep)
        .until_effect(axe, EffectId::FATAL_BONDS);
    s.hero(warlock).at(east(ARENA_WEST, -1500));
    let axe_hp0 = s.view(axe).hp;
    let creep_pos = s.unit_view(creep).pos;
    s.hero(mirana).cast_on(AbilityId::SACRED_ARROW, creep_pos);
    s.wait_until(secs(1.5), "Sacred Arrow kills creep", |s| {
        s.try_unit_view(creep).is_none()
    });
    s.advance(ms(70));
    assert_eq!((axe_hp0 - s.view(axe).hp).max(0), 0);
}

#[test]
fn cyclone_interrupts_viper_nose_dive_and_mirana_leap() {
    let check_viper = || {
        let (mut s, [viper, axe]) = TestServer::arena_duel_at(HeroId::VIPER, HeroId::AXE, 350);
        s.hero(viper).level(7).scepter();
        s.hero(axe).item(ItemId::CYCLONE);
        s.hero(viper)
            .cast_on(AbilityId::NOSE_DIVE, east(ARENA_WEST, 450))
            .until_effect(viper, EffectId::VIPER_NOSE_DIVE);
        s.hero(axe).use_item_on(ItemId::CYCLONE, viper);
        s.wait_until(secs(0.5), "Viper cycloned", |s| {
            s.view(viper).has_status(StatusFlags::INVULNERABLE)
        });
        let at_cyc = s.view(viper).pos;
        s.advance(secs(0.5));
        (at_cyc, s.view(viper).pos)
    };
    let check_mirana = || {
        let (mut s, [mirana, axe]) = TestServer::arena_duel_at(HeroId::MIRANA, HeroId::AXE, 300);
        s.hero(mirana).learn(AbilityId::LEAP, 4);
        s.hero(axe).item(ItemId::CYCLONE);
        s.hero(mirana)
            .cast(AbilityId::LEAP)
            .until_effect(mirana, EffectId::MIRANA_LEAP);
        s.hero(axe).use_item_on(ItemId::CYCLONE, mirana);
        s.wait_until(secs(0.5), "Mirana cycloned", |s| {
            s.view(mirana).has_status(StatusFlags::INVULNERABLE)
        });
        let at_cyc = s.view(mirana).pos;
        s.advance(secs(0.5));
        (at_cyc, s.view(mirana).pos)
    };
    let (v0, v1) = check_viper();
    let (m0, m1) = check_mirana();
    assert_eq!(v0, v1);
    assert_eq!(m0, m1);
}

#[test]
fn phoenix_scepter_supernova_ally_cast_range_is_450() {
    let cast_at = |dist: i32| -> bool {
        let (mut s, [phoenix, axe, _sven]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::PHOENIX)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::SUPERNOVA, 1)
                    .scepter(),
                SeatSpec::radiant(HeroId::AXE).at(east(ARENA_WEST, dist)),
                SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 3000)),
            ])
            .build();
        s.hero(phoenix)
            .control(phoenix, bota_proto::ControlKind::Root, secs(5.0))
            .cast_on(AbilityId::SUPERNOVA, axe);
        s.advance(ms(70));
        s.view_of(phoenix)
            .units()
            .any(|u| u.has_effect(EffectId::PHOENIX_SUN))
    };
    assert!(cast_at(490));
    assert!(!cast_at(510));
}

#[test]
fn tiny_avalanche_stun_ignores_status_resistance() {
    let (mut s, [tiny, axe]) = TestServer::arena_duel_at(HeroId::TINY, HeroId::AXE, 250);
    s.hero(tiny).learn(AbilityId::TINY_AVALANCHE, 1);
    s.hero(axe).apply_modifier(
        axe,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    let __v1 = s.view(axe).pos;
    s.hero(tiny).cast_on(AbilityId::TINY_AVALANCHE, __v1);
    s.wait_until(secs(1.0), "Avalanche stuns Axe", |s| {
        s.view(axe).has_status(StatusFlags::STUNNED)
    });
    s.assert_stays(secs(1.0), "zero unstunned gaps during Avalanche", |s| {
        s.view(axe).has_status(StatusFlags::STUNNED)
    });
}

#[test]
fn tiny_shard_toss_bonus_damage_excludes_tossed_unit() {
    let (mut s, [tiny, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::TINY_TOSS, 1)
                .learn(AbilityId::TINY_GROW, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 100)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 500)),
        ])
        .build();
    let toss = Inflictor::Ability(AbilityId::TINY_TOSS);
    let mark = s.checkpoint();
    s.hero(tiny).cast_on(AbilityId::TINY_TOSS, sven);
    s.wait_until(secs(2.7), "Toss lands on Sven", |s| {
        s.events_for(tiny).since(mark).damaged(sven).by(toss).any()
    });
    let tossed_dmg = s
        .events_for(tiny)
        .since(mark)
        .damaged(axe)
        .by(toss)
        .amounts()[0];
    let landed_dmg = s
        .events_for(tiny)
        .since(mark)
        .damaged(sven)
        .by(toss)
        .amounts()[0];
    assert!(
        tossed_dmg < landed_dmg
            && (tossed_dmg * 118 / 100..=(tossed_dmg * 122 + 99) / 100).contains(&landed_dmg),
        "tossed={tossed_dmg}, landed={landed_dmg}"
    );
}

#[test]
fn tiny_tree_grab_cooldown_starts_when_tree_is_thrown() {
    let (mut s, [tiny, _axe]) = TestServer::arena_duel_at(HeroId::TINY, HeroId::AXE, 3000);
    s.hero(tiny).learn(AbilityId::TINY_TREE_GRAB, 1);
    let tree_spot = east(ARENA_WEST, 100);
    s.plant_tree(tiny, tree_spot);
    s.hero(tiny)
        .cast_on(AbilityId::TINY_TREE_GRAB, tree_spot)
        .until_effect(tiny, EffectId::TINY_TREE_GRAB);
    s.advance(secs(16.0));
    assert!(s.view(tiny).has_effect(EffectId::TINY_TREE_GRAB));
    assert_eq!(
        s.view(tiny)
            .ability_cooldown_remaining(AbilityId::TINY_TREE_GRAB),
        secs(0.0)
    );
    s.hero(tiny)
        .cast_on(AbilityId::TINY_TOSS_TREE, east(ARENA_WEST, 400));
    s.wait_for_effect_end(tiny, EffectId::TINY_TREE_GRAB, secs(1.0));
    assert!(
        s.view(tiny)
            .ability_cooldown_remaining(AbilityId::TINY_TREE_GRAB)
            >= secs(15.5)
    );
}

#[test]
fn tiny_insurmountable_slow_resistance_reduces_enemy_attack_speed_slows() {
    let (mut s, [tiny, phoenix]) = TestServer::arena_duel_at(HeroId::TINY, HeroId::PHOENIX, 400);
    s.hero(tiny)
        .level(30)
        .item("item_sange_and_yasha")
        .item("item_hyperstone")
        .item("item_hyperstone");
    s.hero(phoenix).learn(AbilityId::FIRE_SPIRITS, 4);
    s.advance(ms(70));
    let str_val = f64::from(s.view(tiny).attributes.strength.raw) / f64::from(Fixed::ONE.raw);
    let insurm_sr = (str_val * 0.0015).clamp(0.0, 1.0);
    let total_sr = 1.0 - (1.0 - insurm_sr) * (1.0 - 0.30);
    let expected_lost = (140.0 * (1.0 - total_sr)).round() as i32;
    let as_before = s.view(tiny).attack_speed;

    s.hero(phoenix).cast(AbilityId::FIRE_SPIRITS);
    s.advance(ms(70));
    let __v1 = s.view(tiny).pos;
    s.hero(phoenix)
        .cast_on(AbilityId::LAUNCH_FIRE_SPIRIT, __v1)
        .until_effect(tiny, EffectId::FIRE_SPIRIT_BURN);
    let as_lost = as_before - s.view(tiny).attack_speed;
    assert!(
        (as_lost - expected_lost).abs() <= 2,
        "lost={as_lost}, exp={expected_lost}"
    );
}

#[test]
fn viper_illusion_deals_scaled_predator_damage() {
    let (mut s, [viper, axe]) = TestServer::arena_duel_at(HeroId::VIPER, HeroId::AXE, 350);
    s.hero(viper)
        .level(10)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA);
    s.hero(axe).set_pools(40, 100);
    s.wait_until(secs(0.5), "Viper illusion spawns", |s| {
        !s.illusions_of(viper).is_empty()
    });
    let ill = s.illusions_of(viper)[0];
    s.hero(viper).stop();
    let mark = s.checkpoint();
    s.unit(ill).attack(axe).until_hit();
    s.advance(ms(70));
    let dmgs = s
        .events_for(viper)
        .since(mark)
        .damaged(axe)
        .by_source(ill.id())
        .by(Inflictor::Ability(AbilityId::PREDATOR))
        .amounts();
    assert!(
        !dmgs.is_empty() && (1..=6).contains(&dmgs[0]),
        "dmgs={dmgs:?}"
    );
}

#[test]
fn hydras_breath_miasma_not_applied_by_illusions_or_to_roshan() {
    let (mut s, [mirana, axe]) = TestServer::builder()
        .all_vision(true)
        .neutral_items(true)
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([
            SeatSpec::radiant(HeroId::MIRANA)
                .at(ARENA_WEST)
                .item("item_hydras_breath")
                .item(ItemId::MANTA),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 350)),
        ])
        .build();
    s.hero(mirana).use_item(ItemId::MANTA);
    s.wait_until(secs(0.5), "Mirana illusion spawns", |s| {
        !s.illusions_of(mirana).is_empty()
    });
    let ill = s.illusions_of(mirana)[0];
    s.hero(mirana).stop();
    s.unit(ill).attack(axe).until_hit();
    assert!(!s.view(axe).has_effect(EffectId::HYDRAS_BREATH_POISON));

    // Step inside Roshan's day pit so Roshan is visible over the wire (pit interior blocks outside vision).
    s.hero(mirana)
        .at(offset(bota_core::ROSHAN_DAY_PIT, 0, 120))
        .stop();
    s.advance(ms(100));
    let (roshan, _rosh_pos) = s.find_roshan(mirana).expect("Roshan in day pit");
    s.hero(mirana).attack(roshan).until_hit();
    assert!(
        !s.unit_view(roshan)
            .has_effect(EffectId::HYDRAS_BREATH_POISON)
    );
}

#[test]
fn replay_team_projector_matches_live_ground_zone_ordering() {
    let run = |dire_delay: std::time::Duration| {
        let (mut s, [rad, dire]) = TestServer::builder()
            .arena_defaults()
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(HeroId::ALCHEMIST)
                    .at(ARENA_WEST)
                    .learn(AbilityId::ACID_SPRAY, 1),
                SeatSpec::dire(HeroId::ALCHEMIST)
                    .at(east(ARENA_WEST, 400))
                    .learn(AbilityId::ACID_SPRAY, 1),
            ])
            .build();
        s.hero(rad)
            .cast_on(AbilityId::ACID_SPRAY, east(ARENA_WEST, 100));
        s.advance(dire_delay);
        s.hero(dire)
            .cast_on(AbilityId::ACID_SPRAY, east(ARENA_WEST, 300));
        s.advance(secs(1.0).saturating_sub(dire_delay));
        assert_eq!(s.view_of(rad).ground_zones.len(), 2);
        let live_zones = s.view_of(rad).ground_zones.clone();
        s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.ground_zones.clone());
        live_zones
    };
    let early = run(ms(170));
    let late = run(ms(340));
    assert_eq!(early, late);
}

#[test]
fn chaos_bolt_cast_does_not_perturb_unrelated_attack_damage_rolls() {
    let attack_seq = |cast_bolt: bool| -> Vec<i32> {
        let (mut s, [ck, axe, sven, viper]) = TestServer::builder()
            .arena_defaults()
            .seed(42)
            .seats([
                SeatSpec::radiant(HeroId::CHAOS_KNIGHT)
                    .at(Vec2::from_ints(3000, 3000))
                    .learn(AbilityId::CHAOS_BOLT, 1),
                SeatSpec::radiant(HeroId::AXE)
                    .at(ARENA_WEST)
                    .item("item_hyperstone")
                    .item("item_hyperstone"),
                SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 120)),
                SeatSpec::dire(HeroId::VIPER).at(Vec2::from_ints(3350, 3000)),
            ])
            .build();
        s.hero(ck).control(ck, ControlKind::Disarm, secs(10.0));
        s.hero(viper)
            .control(viper, ControlKind::Disarm, secs(10.0));
        if cast_bolt {
            s.hero(ck).cast_on(AbilityId::CHAOS_BOLT, viper);
        }
        s.advance(secs(0.7));
        let mark = s.checkpoint();
        s.hero(axe).attack(sven);
        s.wait_until(secs(5.0), "5 Axe auto-attacks on Sven", |s| {
            s.events_for(axe)
                .since(mark)
                .damaged(sven)
                .by_source_seat(axe)
                .by_attack()
                .count()
                >= 5
        });
        s.events_for(axe)
            .since(mark)
            .damaged(sven)
            .by_source_seat(axe)
            .by_attack()
            .amounts()
            .into_iter()
            .take(5)
            .collect()
    };
    assert_eq!(attack_seq(true), attack_seq(false));
}
