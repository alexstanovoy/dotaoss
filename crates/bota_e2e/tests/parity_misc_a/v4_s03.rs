//! Causal, protocol-only migration of `parity_v4_s03` (25 tests).

use bota_core::{NeutralKind, item_by_key};
use bota_proto::{
    AbilityId, AbilitySlot, ControlKind, CreepTier, DamageKind, EffectId, Fixed, HeroId, Inflictor,
    ItemId, Order, ReplayRecord, ServerMsg, SlotId, SlotOrder, StatusFlags, TalentSlot, Target,
    Team, UnitKind,
};
use bota_replay::project::TeamProjector;
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, dist_units, east, ms, offset, secs};

#[test]
fn s03_01_antimage_mana_void_mini_stuns_all_enemies_in_aoe() {
    let (mut s, [am, sven, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ANTIMAGE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::MANA_VOID, 1),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 200)),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 340)),
        ])
        .build();
    s.hero(sven).set_pools(100, 50);
    s.hero(axe).set_pools(100, 50);
    s.hero(am).cast_on(AbilityId::MANA_VOID, sven);
    s.wait_until(secs(1.0), "Mana Void mini-stuns primary target", |s| {
        s.view(sven).has_status(StatusFlags::STUNNED)
    });
    assert!(
        s.view(axe).has_status(StatusFlags::STUNNED),
        "Mana Void must also mini-stun secondary enemies within 500 AoE"
    );
}

#[test]
fn s03_03_broodmother_l25_bat_talent_applies_to_spiderlings() {
    let (mut s, [brood, _axe]) = TestServer::arena_duel_at(HeroId::BROODMOTHER, HeroId::AXE, 1200);
    s.hero(brood)
        .level(25)
        .learn(AbilityId::SPAWN_SPIDERLINGS, 3)
        .learn(AbilityId::INSATIABLE_HUNGER, 4)
        .talent("special_bonus_unique_broodmother_1");
    let creep = s.spawn_demo_lane_creep(
        brood,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 180),
    );
    s.hero(brood).damage_on(creep, 450, DamageKind::Pure);
    s.hero(brood).cast_on(AbilityId::SPAWN_SPIDERLINGS, creep);
    s.wait_until(secs(2.0), "Spiderlings spawn", |s| {
        !s.summons_of(brood).is_empty()
    });
    s.hero(brood).cast(AbilityId::INSATIABLE_HUNGER);
    s.wait_until(secs(1.0), "Spiderling gains Insatiable Hunger", |s| {
        s.summons_of(brood)
            .iter()
            .any(|&u| s.unit_view(u).has_effect(EffectId::INSATIABLE_HUNGER))
    });
    let sp = s
        .summons_of(brood)
        .into_iter()
        .find(|&u| s.unit_view(u).has_effect(EffectId::INSATIABLE_HUNGER))
        .expect("buffed spiderling");
    assert_eq!(s.unit_view(sp).attack_time, 1450);
}

#[test]
fn s03_04_broodmother_spiders_milk_stacks_across_kills() {
    let (mut s, [brood, axe]) = TestServer::arena_duel_at(HeroId::BROODMOTHER, HeroId::AXE, 120);
    s.hero(brood).level(10);
    let creep = s.spawn_demo_lane_creep(
        brood,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, -120),
    );
    let creep_max_hp = s.unit_view(creep).max_hp;
    let axe_max_hp = s.view(axe).max_hp;
    s.hero(brood).set_pools(20, 100);
    s.hero(axe).set_pools(1, 100);
    s.hero(brood).damage_on(creep, 520, DamageKind::Pure);

    let mark = s.checkpoint();
    s.hero(brood)
        .attack(axe)
        .until_effect(brood, EffectId::SPIDERS_MILK_HEAL);
    s.hero(brood).attack(creep);
    s.wait_until(secs(1.5), "creep dies", |s| {
        s.try_unit_view(creep).is_none()
    });
    s.advance(secs(3.5));

    let healed = s.healed_on_by(
        brood,
        brood,
        Inflictor::Ability(AbilityId::SPIDERS_MILK),
        mark,
    );
    let expected = 6 * (axe_max_hp * 39 / 1000) + 6 * (creep_max_hp * 39 * 60 / 100_000);
    assert_eq!(healed, expected);
}

#[test]
fn s03_06_broodmother_spinners_snare_casts_globally_on_distant_web() {
    let (mut s, [brood, _axe]) = TestServer::arena_duel_at(HeroId::BROODMOTHER, HeroId::AXE, 1800);
    s.hero(brood)
        .learn(AbilityId::SPIN_WEB, 1)
        .item("item_ultimate_scepter");
    s.hero(brood)
        .cast_on(AbilityId::SPIN_WEB, ARENA_WEST)
        .until_cast();
    let far = east(ARENA_WEST, -1600);
    s.hero(brood).at(far);
    s.hero(brood).cast_vector(
        AbilityId::STICKY_SNARE,
        offset(ARENA_WEST, 0, -150),
        offset(ARENA_WEST, 0, 150),
    );
    s.advance(secs(0.5));
    let v = s.view(brood);
    assert!(dist_units(v.pos, far) <= 50);
    let snare = v
        .try_ability(AbilityId::STICKY_SNARE)
        .expect("Sticky Snare");
    assert!(snare.cooldown_left > 0 || snare.charges < 2);
}

#[test]
fn s03_07_broodmother_spinners_snare_not_triggered_by_illusions() {
    let (mut s, [brood, axe]) = TestServer::arena_duel_at(HeroId::BROODMOTHER, HeroId::AXE, 700);
    s.hero(brood)
        .learn(AbilityId::SPIN_WEB, 1)
        .item("item_ultimate_scepter");
    let snare_pos = east(ARENA_WEST, 300);
    s.hero(brood)
        .cast_on(AbilityId::SPIN_WEB, snare_pos)
        .until_cast();
    s.hero(brood)
        .cast_vector(
            AbilityId::STICKY_SNARE,
            offset(snare_pos, 0, -250),
            offset(snare_pos, 0, 250),
        )
        .until_cast();
    s.advance(secs(2.5));

    s.hero(axe).item(ItemId::MANTA).use_item(ItemId::MANTA);
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_of(axe).is_empty()
    });
    let ill = s.illusions_of(axe)[0];
    s.unit(ill).move_to(ARENA_WEST);
    s.assert_stays(secs(2.3), "illusion never triggers Spinner's Snare", |s| {
        s.try_unit_view(ill)
            .is_some_and(|u| !u.has_effect(EffectId::STICKY_SNARE_ROOT))
    });
}

#[test]
fn s03_08_ember_spirit_activate_fire_remnant_damages_along_dash_path() {
    let (mut s, [ember, axe]) = TestServer::arena_duel_at(HeroId::EMBER_SPIRIT, HeroId::AXE, 700);
    s.hero(ember).level(6).learn(AbilityId::FIRE_REMNANT, 1);
    let dest = east(ARENA_WEST, 1400);
    s.hero(ember).cast_on(AbilityId::FIRE_REMNANT, dest);
    s.advance(secs(2.0));
    let hp_before = s.view(axe).hp;
    s.hero(ember)
        .cast_on(AbilityId::ACTIVATE_FIRE_REMNANT, dest);
    s.wait_until(secs(2.0), "Ember arrives at remnant", |s| {
        dist_units(s.view(ember).pos, dest) <= 100
    });
    let dealt = hp_before - s.view(axe).hp;
    assert!((68..=85).contains(&dealt), "dealt={dealt}");
}

#[test]
fn s03_09_ember_spirit_shard_remnant_does_not_burn_while_traveling() {
    let (mut s, [ember, axe]) = TestServer::arena_duel_at(HeroId::EMBER_SPIRIT, HeroId::AXE, 700);
    s.hero(ember)
        .level(6)
        .learn(AbilityId::FIRE_REMNANT, 1)
        .item("item_aghanims_shard");
    s.advance(secs(0.2));
    let hp_before = s.view(axe).hp;
    s.hero(ember)
        .cast_on(AbilityId::FIRE_REMNANT, east(ARENA_WEST, 1350));
    s.advance(secs(1.33));
    assert!(s.view(axe).hp >= hp_before);
}

#[test]
fn s03_10_ember_spirit_immolation_does_not_truncate_per_pulse_dps() {
    let (mut s, [ember, _axe]) = TestServer::arena_duel_at(HeroId::EMBER_SPIRIT, HeroId::AXE, 1500);
    s.hero(ember)
        .level(2)
        .control(ember, ControlKind::Disarm, secs(10.0));
    let creep = s.spawn_demo_lane_creep(
        ember,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 100),
    );
    let start_hp = s.unit_view(creep).hp;
    s.advance(secs(5.0));
    let net_loss = start_hp - s.unit_view(creep).hp;
    assert!((56..=61).contains(&net_loss), "net_loss={net_loss}");
}

#[test]
fn s03_11_lone_druid_savage_roar_shard_dispels_and_buffs_allies() {
    let (mut s, [ld, sven, slardar]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .learn(AbilityId::LONE_DRUID_SAVAGE_ROAR, 1)
                .item("item_aghanims_shard"),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 180)),
            SeatSpec::dire(HeroId::SLARDAR)
                .at(east(ARENA_WEST, 400))
                .level(6)
                .learn(AbilityId::CORROSIVE_HAZE, 1),
        ])
        .build();
    let as_before = s.view(sven).attack_speed;
    let ms_before = s.view(sven).move_speed;
    s.hero(slardar)
        .cast_on(AbilityId::CORROSIVE_HAZE, ld)
        .until_effect(ld, EffectId::SLARDAR_AMPLIFY_DAMAGE);
    s.hero(ld)
        .cast(AbilityId::LONE_DRUID_SAVAGE_ROAR)
        .until_cast();
    s.advance(secs(0.15));
    let expected_ms = Fixed {
        raw: (i64::from(ms_before.raw) * 110 / 100) as i32,
    };
    assert!(!s.view(ld).has_effect(EffectId::SLARDAR_AMPLIFY_DAMAGE));
    assert_eq!(s.view(sven).attack_speed, as_before + 40);
    assert!((s.view(sven).move_speed.raw - expected_ms.raw).abs() <= Fixed::from_int(1).raw);
}

#[test]
fn s03_12_lone_druid_l25_true_form_grants_70_percent_slow_resistance() {
    let (mut s, [ld, spec]) = TestServer::arena_duel_at(HeroId::LONE_DRUID, HeroId::SPECTRE, 300);
    s.hero(ld)
        .level(25)
        .learn(AbilityId::LONE_DRUID_TRUE_FORM, 3)
        .talent("special_bonus_unique_lone_druid_8");
    s.hero(spec).learn(AbilityId::SPECTRAL_DAGGER, 4);
    s.hero(ld).cast(AbilityId::LONE_DRUID_TRUE_FORM);
    s.wait_until(secs(3.0), "True Form finishes", |s| {
        let v = s.view(ld);
        v.has_effect(EffectId::LONE_DRUID_TRUE_FORM) && !v.has_status(StatusFlags::STUNNED)
    });
    let tf_ms = s.view(ld).move_speed;
    s.hero(spec)
        .cast_on(AbilityId::SPECTRAL_DAGGER, ld)
        .until_effect(ld, EffectId::SPECTRAL_DAGGER_TRACK);
    let slowed = s.view(ld).move_speed;
    let min_ms = Fixed {
        raw: (i64::from(tf_ms.raw) * 93 / 100) as i32,
    };
    let max_ms = Fixed {
        raw: (i64::from(tf_ms.raw) * 95 / 100) as i32,
    };
    assert!(
        (min_ms..=max_ms).contains(&slowed),
        "tf={tf_ms}, slowed={slowed}"
    );
}

#[test]
fn s03_13_lone_druid_spirit_bear_demolish_disabled_by_break() {
    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID).level(8),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    let tower = s.tower(ld, Team::Dire, 1, 1);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(ld).at(east(tower_pos, -200));
    s.hero(axe).at(east(tower_pos, -320));
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.0), "Spirit Bear spawns", |s| {
        s.find_unit(ld, |u| {
            u.owner == Some(SlotId(ld.index() as u8)) && u.kind == UnitKind::CreepHero
        })
        .is_some()
    });
    let bear = s.require_unit(ld, |u| {
        u.owner == Some(SlotId(ld.index() as u8)) && u.kind == UnitKind::CreepHero
    });

    let hp0 = s.unit_view(tower).hp;
    s.unit(bear).attack(tower).until_hit();
    s.unit(bear).stop();
    let unbroken = hp0 - s.unit_view(tower).hp;

    s.apply_silver_edge_break_unit(axe, bear);

    let hp1 = s.unit_view(tower).hp;
    s.unit(bear).attack(tower).until_hit();
    s.unit(bear).stop();
    let broken = hp1 - s.unit_view(tower).hp;
    let expected_unbroken = broken * 120 / 100;
    assert!(
        broken < unbroken && (unbroken - expected_unbroken).abs() <= 3,
        "unbroken={unbroken}, broken={broken}"
    );
}

#[test]
fn s03_15_lone_druid_spirit_bear_can_learn_own_talents() {
    let (mut s, [ld, _axe]) = TestServer::arena_duel_at(HeroId::LONE_DRUID, HeroId::AXE, 400);
    s.hero(ld)
        .level(10)
        .cast(AbilityId::SPIRIT_BEAR)
        .until_cast();
    let bear = s.require_unit(ld, |u| {
        u.owner == Some(SlotId(ld.index() as u8)) && u.kind == UnitKind::CreepHero
    });
    let mr0 = s.unit_view(bear).magic_resist;
    let ld_talents0 = s.view_of(ld).talents_of(ld);
    s.unit(bear)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(0),
        })
        .expect_accepted();
    s.advance(ms(50));
    assert!(s.unit_view(bear).magic_resist > mr0);
    assert_eq!(s.view_of(ld).talents_of(ld), ld_talents0);
    s.unit(bear)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(1),
        })
        .expect_any_rejected();
}

#[test]
fn s03_17_oracle_rain_of_destiny_published_in_world_view_zones() {
    let (mut s, [oracle, axe]) = TestServer::arena_duel_at(HeroId::ORACLE, HeroId::AXE, 200);
    s.hero(oracle).item("item_aghanims_shard");
    s.hero(oracle)
        .cast_on(AbilityId::RAIN_OF_DESTINY, east(ARENA_WEST, 200))
        .until_effect(axe, EffectId::ORACLE_RAIN_OF_DESTINY);
    assert!(
        s.view_of(oracle)
            .ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::RAIN_OF_DESTINY)
    );
}

#[test]
fn s03_18_timbersaw_scepter_reactive_armor_does_not_count_illusions() {
    let (mut s, [timber, axe]) = TestServer::arena_duel_at(HeroId::SHREDDER, HeroId::AXE, 180);
    s.hero(timber)
        .learn(AbilityId::REACTIVE_ARMOR, 1)
        .item("item_ultimate_scepter");
    s.hero(axe).item(ItemId::MANTA).use_item(ItemId::MANTA);
    s.wait_until(secs(1.0), "2 Manta illusions", |s| {
        s.illusions_of(axe).len() >= 2
    });
    s.hero(axe).at(east(ARENA_WEST, 2000));
    s.hero(timber).cast(AbilityId::REACTIVE_ARMOR);
    s.advance(secs(2.0));
    let total: u32 = s.view(timber).barriers.iter().map(|b| b.remaining).sum();
    assert_eq!(total, 350);
}

#[test]
fn s03_19_timbersaw_flamethrower_ignores_invulnerable_enemies() {
    let (mut s, [timber, axe]) = TestServer::arena_duel_at(HeroId::SHREDDER, HeroId::AXE, 180);
    s.hero(timber).item("item_aghanims_shard").face_toward(axe);
    s.hero(axe)
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, axe);
    s.wait_until(secs(0.5), "Axe cycloned", |s| {
        s.view(axe).has_status(StatusFlags::INVULNERABLE)
    });
    s.hero(timber).cast(AbilityId::FLAMETHROWER);
    s.advance(secs(1.3));
    assert!(s.view(axe).has_status(StatusFlags::INVULNERABLE));
    assert!(!s.view(axe).has_effect(EffectId::FLAMETHROWER_DAMAGE));
}

#[test]
fn s03_20_spectre_spectral_dagger_path_benefits_spectre_illusions() {
    let (mut s, [spec, _axe]) = TestServer::arena_duel_at(HeroId::SPECTRE, HeroId::AXE, 1000);
    s.hero(spec)
        .learn(AbilityId::SPECTRAL_DAGGER, 4)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA);
    s.wait_until(secs(1.0), "Spectre illusions spawn", |s| {
        !s.illusions_of(spec).is_empty()
    });
    let ill = s.illusions_of(spec)[0];
    let (ill_pos, ms0) = {
        let u = s.unit_view(ill);
        (u.pos, u.move_speed)
    };
    s.hero(spec).cast_on(AbilityId::SPECTRAL_DAGGER, ill_pos);
    s.wait_until(secs(1.0), "illusion gains Spectral Dagger haste", |s| {
        s.unit_view(ill).has_effect(EffectId::SPECTRAL_DAGGER_HASTE)
    });
    assert!(s.unit_view(ill).move_speed > ms0);
}

#[test]
fn s03_21_spectre_reality_has_invulnerable_travel_time() {
    let (mut s, [spec, axe]) = TestServer::arena_duel_at(HeroId::SPECTRE, HeroId::AXE, 600);
    let far = east(ARENA_WEST, 600);
    s.hero(spec).level(6).learn(AbilityId::SHADOW_STEP, 1);
    s.hero(spec).cast_on(AbilityId::SHADOW_STEP, axe);
    s.wait_until(secs(1.0), "Shadow Step illusion spawns", |s| {
        !s.illusions_of(spec).is_empty()
    });
    s.hero(spec).cast_on(AbilityId::REALITY, far);
    s.advance(ms(35));
    let mid = s.view(spec);
    assert!(mid.has_status(StatusFlags::INVULNERABLE) && dist_units(mid.pos, far) > 200);
    s.advance(secs(0.25));
    let end = s.view(spec);
    assert!(!end.has_status(StatusFlags::INVULNERABLE) && dist_units(end.pos, far) <= 200);
}

#[test]
fn s03_23_tusk_walrus_punch_does_not_apply_removed_40_pct_slow() {
    let (mut s, [tusk, axe]) = TestServer::arena_duel_at(HeroId::TUSK, HeroId::AXE, 110);
    s.hero(tusk).level(6).learn(AbilityId::WALRUS_PUNCH, 1);
    let base_ms = s.view(axe).move_speed;
    s.hero(tusk)
        .cast_on(AbilityId::WALRUS_PUNCH, axe)
        .until_effect(axe, EffectId::TUSK_WALRUS_PUNCH_AIR);
    s.hero(tusk).stop();
    assert_eq!(s.view(axe).move_speed, base_ms);
}

#[test]
fn s03_25_void_spirit_shard_aether_remnant_creep_burn_deals_50_pct_per_second() {
    let (mut s, [vs, _axe]) = TestServer::arena_duel_at(HeroId::VOID_SPIRIT, HeroId::AXE, 1500);
    s.hero(vs)
        .level(8)
        .learn(AbilityId::AETHER_REMNANT, 4)
        .item("item_aghanims_shard")
        .control(vs, ControlKind::Disarm, secs(6.0));
    let creep_pos = east(ARENA_WEST, 600);
    let creep = s.spawn_demo_lane_creep(
        vs,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        creep_pos,
    );
    s.hero(vs).stun(creep, secs(6.0));
    let hp0 = s.unit_view(creep).hp;
    s.hero(vs).cast_vector(
        AbilityId::AETHER_REMNANT,
        east(creep_pos, -100),
        east(creep_pos, 200),
    );
    s.wait_until(secs(2.0), "first burn tick", |s| {
        s.unit_view(creep).hp < hp0
    });
    assert_eq!(hp0 - s.unit_view(creep).hp, 60);
}

#[test]
fn s03_26_crimson_guard_active_does_not_apply_ranged_hero_penalty_to_towers() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .immortal_structures(false)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    let tower = s.tower(axe, Team::Radiant, 1, 1);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(axe)
        .at(east(tower_pos, 120))
        .control(axe, ControlKind::Disarm, secs(10.0))
        .item("item_crimson_guard");
    s.hero(sven).at(east(tower_pos, 180)).item("item_relic");
    s.advance(ms(70));

    let expected_block = 70 + (s.view(axe).max_hp * 2 / 100);
    let (atk_min, atk_max) = (
        s.view(sven).attack_damage_min,
        s.view(sven).attack_damage_max,
    );
    assert!(atk_min > expected_block);
    let tower_armor = f64::from(s.unit_view(tower).armor.raw) / f64::from(Fixed::ONE.raw);
    let armor_mult = 1.0 - (0.06 * tower_armor) / (1.0 + 0.06 * tower_armor);
    let exp_min = (((atk_min - expected_block) as f64) * 0.5 * armor_mult).floor() as i32;
    let exp_max = (((atk_max - expected_block) as f64) * 0.5 * armor_mult).ceil() as i32;

    s.hero(axe).use_item("item_crimson_guard");
    s.wait_until(secs(0.5), "tower gains Guard", |s| {
        s.unit_view(tower).has_effect(EffectId::CRIMSON_GUARD_EXTRA)
    });
    let mark = s.checkpoint();
    s.hero(sven).attack(tower).until_hit();
    let hit = s
        .events_for(axe)
        .since(mark)
        .damaged_unit(tower.id())
        .amounts()[0];
    assert!(
        (exp_min..=exp_max).contains(&hit),
        "hit={hit}, expected [{exp_min}..={exp_max}]"
    );
}

#[test]
fn s03_28_neutral_froglet_does_not_cast_arm_of_the_deep_against_single_hero() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .all_vision(true)
        .at_game_time(65)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 2000)),
        ])
        .build();
    let (frog, frog_pos) = s.spawn_camp_neutral(axe, NeutralKind::Froglet);
    s.hero(axe).at(east(frog_pos, -150));
    let _ = sven;
    s.hero(axe).attack(frog);
    s.assert_stays(
        secs(4.0),
        "Froglet does not cast Arm of the Deep vs 1 hero",
        |s| {
            !s.view(axe).has_status(StatusFlags::STUNNED)
                && s.try_unit_view(frog).is_none_or(|u| u.mana == u.max_mana)
        },
    );
}

#[test]
fn s03_29_enemy_world_view_does_not_leak_eldwurms_edda_max_level() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 2500)),
        ])
        .build();
    s.hero(sven)
        .item(ItemId::ELDWURMS_EDDA)
        .order(Order::ConsumeEdda {
            slot: AbilitySlot(0),
        });
    assert_eq!(s.view(sven).abilities[0].max_level, 5);
    s.hero(sven).at(east(ARENA_WEST, 250));
    s.advance(ms(70));
    let seen = s
        .view_of(axe)
        .seat_hero(sven)
        .expect("Radiant sees Dire Sven");
    assert_eq!(seen.abilities[0].max_level, 4);
}

#[test]
fn s03_31_replay_team_projector_preserves_orders_recorded_before_same_tick_snapshot() {
    let (mut s, [_axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 250)),
        ])
        .build();
    s.advance(ms(50));
    let records = s.replay_records();
    let start_info = records
        .iter()
        .find_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info.clone()),
            _ => None,
        })
        .expect("MatchStart in replay");
    let spec = records
        .iter()
        .rev()
        .find_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => Some(view.clone()),
            _ => None,
        })
        .expect("Snapshot in replay");
    let hero_raw = spec
        .players
        .iter()
        .find(|p| p.slot == SlotId(0))
        .and_then(|p| p.unit)
        .expect("radiant hero raw id");
    let move_ord = SlotOrder {
        slot: SlotId(0),
        unit: Some(hero_raw),
        order: Order::Move {
            target: Target::Pos(east(ARENA_WEST, 100)),
        },
        queue: false,
    };
    let buy = SlotOrder {
        slot: SlotId(0),
        unit: None,
        order: Order::Buy {
            item: item_by_key("item_boots").expect("Boots"),
        },
        queue: false,
    };
    let expected_tick = spec.tick;
    let mut projector = TeamProjector::new(Team::Radiant);
    let _ = projector.project_record(&ReplayRecord::Msg(ServerMsg::MatchStart {
        info: start_info,
    }));
    let mut out = Vec::new();
    for rec in [
        ReplayRecord::Orders {
            tick: expected_tick,
            orders: vec![move_ord, buy],
        },
        ReplayRecord::Msg(ServerMsg::Snapshot { view: spec }),
    ] {
        projector.project_record_into(&rec, &mut out);
    }
    projector.drain_buffered_orders(&mut out);

    let mut saw_snap = false;
    let mut projected = Vec::new();
    for msg in out {
        match msg {
            ServerMsg::Snapshot { view } if view.tick == expected_tick => saw_snap = true,
            ServerMsg::Orders { tick, orders } if tick == expected_tick => projected.extend(orders),
            _ => {}
        }
    }
    assert!(saw_snap);
    assert_eq!(projected.len(), 2);
    assert_eq!(projected[0].order, move_ord.order);
    assert!(projected[0].unit.is_some());
    assert_eq!(projected[1], buy);
}
