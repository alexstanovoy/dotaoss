//! Causal, protocol-only migration of `parity_v4_s02` (30 tests).

use bota_core::{DOTA_ID, NeutralKind, item_by_key, map_of};
use bota_proto::{
    AbilityId, EffectId, Fixed, HeroId, Inflictor, ItemId, SlotId, StatusFlags, TalentSlot, Team,
    UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatSpec, TestServer, dist_units, east, master_key_for_neutral, ms, offset, secs,
};

#[test]
fn watcher_fog_hides_lamp_modifiers_from_live_team_view() {
    let watcher_pos = map_of(DOTA_ID).watchers[0];
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .at_game_time(60)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(east(watcher_pos, 120)),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(15_000, 15_000)),
        ])
        .build();
    let watcher = s.controlled_unit(rad, |u| u.kind == UnitKind::Watcher && u.pos == watcher_pos);
    s.hero(rad).attack(watcher);
    s.wait_until(secs(3.0), "Radiant lights Watcher", |s| {
        s.unit_view(watcher).lit_for == Some(Team::Radiant)
    });
    assert!(s.unit_view(watcher).has_effect(EffectId::VISION_GRANT));

    let dire_watcher = s
        .view_of(dire)
        .units()
        .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
        .expect("Dire sees fogged Watcher map layout");
    assert_eq!(dire_watcher.lit_for, None);
    assert_eq!(dire_watcher.objective_ready, None);
    assert!(!dire_watcher.has_effect(EffectId::VISION_GRANT));
    assert!(!dire_watcher.has_effect(EffectId::LAMP_OFF));
}

#[test]
fn dead_in_the_water_anchor_uses_742_quarter_pip_damage_for_illusions() {
    let (mut s, [tide, axe]) = TestServer::arena_duel_at(HeroId::TIDEHUNTER, HeroId::AXE, 250);
    s.hero(tide).shard().hold();
    s.hero(axe).item(ItemId::MANTA).use_item(ItemId::MANTA);
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_of(axe).is_empty() && s.try_view(axe).is_some_and(|u| !u.is_out_of_game())
    });
    s.hero(axe).hold();
    let real_axe_pos = s.view(axe).pos;
    let axe_target = s
        .view_of(tide)
        .units()
        .find(|u| u.hero == Some(HeroId::AXE) && u.pos == real_axe_pos)
        .expect("real Axe visible to Tidehunter at its position")
        .id;
    s.hero(tide)
        .cast_on(AbilityId::DEAD_IN_THE_WATER, axe_target);
    s.wait_until(secs(1.0), "Anchor spawns", |s| {
        s.try_controlled_unit(axe, |u| {
            u.team == Team::Radiant
                && u.hit_health.is_some()
                && u.kind != UnitKind::Hero
                && dist_units(u.pos, real_axe_pos) < 500
        })
        .is_some()
    });
    let anchor = s.controlled_unit(axe, |u| {
        u.team == Team::Radiant
            && u.hit_health.is_some()
            && u.kind != UnitKind::Hero
            && dist_units(u.pos, real_axe_pos) < 500
    });
    let init_hp = s.unit_view(anchor).hit_health.expect("anchor hit_health");
    let ill = s.illusions_of(axe)[0];
    let anchor_pos = s.unit_view(anchor).pos;
    s.unit(ill).at(east(anchor_pos, 80)).attack(anchor);
    s.wait_until(secs(2.0), "illusion hits anchor", |s| {
        s.unit_view(anchor).hit_health.is_some_and(|h| h < init_hp)
    });
    let after = s.unit_view(anchor).hit_health.expect("after hit");
    assert_eq!(init_hp.raw / (init_hp - after).raw, 16);
}

#[test]
fn zeus_nimbus_uses_742_quarter_pip_damage_for_illusions() {
    let (mut s, [zeus, axe]) = TestServer::arena_duel_at(HeroId::ZEUS, HeroId::AXE, 250);
    s.hero(zeus)
        .level(6)
        .learn(AbilityId::LIGHTNING_BOLT, 1)
        .item("item_ultimate_scepter")
        .at(east(ARENA_WEST, -1500))
        .refresh();
    s.hero(axe).item(ItemId::MANTA).use_item(ItemId::MANTA);
    s.wait_until(secs(0.5), "Manta illusions spawn", |s| {
        !s.illusions_of(axe).is_empty()
    });
    s.hero(axe).stop();
    let at = east(s.view(axe).pos, 200);
    s.hero(zeus).cast_on(AbilityId::NIMBUS, at);
    s.wait_until(secs(1.0), "Nimbus cloud spawns", |s| {
        s.try_controlled_unit(axe, |u| {
            u.team == Team::Radiant
                && u.hit_health.is_some()
                && u.effects.iter().any(|e| e.id == EffectId::ZEUS_CLOUD)
        })
        .is_some()
    });
    let cloud = s.controlled_unit(axe, |u| {
        u.team == Team::Radiant
            && u.hit_health.is_some()
            && u.effects.iter().any(|e| e.id == EffectId::ZEUS_CLOUD)
    });
    let init_hp = s.unit_view(cloud).hit_health.expect("cloud hit_health");
    let ill = s.illusions_of(axe)[0];
    s.unit(ill).attack(cloud);
    s.wait_until(secs(2.0), "illusion hits Nimbus", |s| {
        s.unit_view(cloud).hit_health.is_some_and(|h| h < init_hp)
    });
    let after = s.unit_view(cloud).hit_health.expect("after hit");
    assert_eq!(init_hp.raw / (init_hp - after).raw, 32);
}

#[test]
fn helm_of_the_hivemind_does_not_count_tempest_double() {
    let key = master_key_for_neutral(
        0,
        HeroId::ARC_WARDEN,
        7,
        4,
        "item_helm_of_the_hivemind",
        None,
        false,
    );
    let (mut s, [aw, _axe]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::TEMPEST_DOUBLE, 1),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 400)),
        ])
        .build();
    let helm = item_by_key("item_helm_of_the_hivemind").expect("Hivemind");
    s.hero(aw)
        .craft_neutral_item(4, "item_helm_of_the_hivemind", None, false);
    let before = s.view(aw).max_hp;
    let aw_id = s.view(aw).id;
    s.hero(aw)
        .cast_on(AbilityId::TEMPEST_DOUBLE, east(ARENA_WEST, 120));
    s.wait_until(secs(1.0), "Tempest Double spawns with Hivemind", |s| {
        s.view_of(aw).units().any(|u| {
            u.id != aw_id
                && u.kind == UnitKind::Hero
                && u.owner == Some(SlotId(aw.index() as u8))
                && u.neutral.is_some_and(|n| n.artifact == helm)
        })
    });
    assert_eq!(s.view(aw).max_hp, before);
}

#[test]
fn bristleback_quill_spray_autocast_fires_automatically() {
    let (mut s, [bb, axe]) = TestServer::arena_duel_at(HeroId::BRISTLEBACK, HeroId::AXE, 250);
    s.hero(bb)
        .learn(AbilityId::QUILL_SPRAY, 1)
        .toggle_auto(AbilityId::QUILL_SPRAY);
    s.wait_for_effect(axe, EffectId::BRISTLEBACK_QUILL_SPRAY, secs(1.5));
    assert!(
        s.view(bb)
            .ability_cooldown_remaining(AbilityId::QUILL_SPRAY)
            > secs(0.0)
    );
}

#[test]
fn bristleback_excess_rear_damage_releases_multiple_quills_and_warpath_stacks() {
    let (mut s, [bb, sven]) = TestServer::arena_duel_at(HeroId::BRISTLEBACK, HeroId::SVEN, 500);
    s.hero(bb).hold();
    s.hero(sven).hold();
    s.hero(bb)
        .level(18)
        .learn(AbilityId::BRISTLEBACK, 4)
        .learn(AbilityId::QUILL_SPRAY, 4)
        .learn(AbilityId::WARPATH, 3)
        .item("item_heart")
        .item("item_heart")
        .control(bb, bota_proto::ControlKind::Disarm, secs(10.0))
        .hold();
    s.hero(sven).level(18);
    for _ in 0..5 {
        s.hero(sven).item("item_rapier");
    }
    let start_pos = bota_proto::Vec2::from_ints(8192, 8192);
    s.hero(bb).at(start_pos).hold();
    s.hero(sven).at(east(start_pos, 500)).hold();
    // Walk West in open mid river so Bristleback turns and faces West, then stun briefly so he cannot auto-turn toward Sven.
    s.hero(bb).move_to(east(start_pos, -300));
    s.advance(ms(600));
    s.hero(bb).hold();
    let bb_pos = s.view(bb).pos;
    assert!(
        bb_pos.x < start_pos.x,
        "Bristleback must face West after walking West (pos={bb_pos:?})"
    );
    s.hero(sven).at(east(bb_pos, 110)).stun(bb, secs(1.2));
    let mark = s.checkpoint();
    s.hero(sven).attack(bb).until_hit();
    s.hero(sven).stop();
    let hit_dmg = s
        .events_for(bb)
        .since(mark)
        .damaged(bb)
        .by_attack()
        .amounts()[0];
    s.advance(secs(0.85));
    assert!(hit_dmg >= 550, "hit_dmg={hit_dmg}");
    let expected = (hit_dmg / 200) as u32;
    assert_eq!(
        s.view(sven)
            .effect_stack_count(EffectId::BRISTLEBACK_QUILL_SPRAY),
        expected
    );
    assert_eq!(
        s.view(bb).effect_stack_count(EffectId::BRISTLEBACK_WARPATH),
        expected
    );
}

#[test]
fn centaur_horsepower_respects_550_move_speed_cap() {
    let (mut s, [ct, _axe]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::AXE, 3000);
    s.hero(ct)
        .level(30)
        .item("item_heart")
        .item("item_heart")
        .item("item_wind_waker")
        .item("item_sange_and_yasha")
        .item("item_ancient_janggo")
        .item("item_smoke_of_deceit");
    s.hero(ct).use_item("item_ancient_janggo");
    s.hero(ct).use_item("item_smoke_of_deceit");
    s.advance(ms(170));
    assert!(s.view(ct).move_speed <= Fixed::from_int(550));
}

#[test]
fn centaur_double_edge_shard_applies_strength_before_damage_and_scales_linearly() {
    let (mut s, [ct, axe]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::AXE, 150);
    s.hero(ct)
        .level(25)
        .learn(AbilityId::DOUBLE_EDGE, 4)
        .item("item_aghanims_shard")
        .item("item_heart")
        .item("item_heart")
        .item("item_heart");
    s.hero(axe)
        .level(25)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    s.advance(secs(0.3));
    let base_str = s.view(ct).attributes.strength;
    let axe_mr = s.view(axe).magic_resist;
    let mark = s.checkpoint();
    s.hero(ct).cast_on(AbilityId::DOUBLE_EDGE, axe).until_hit();
    let dmg = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::DOUBLE_EDGE))
        .amounts()[0];
    let str1 = s.view(ct).attributes.strength;
    let gain1 = str1 - base_str;
    assert!(gain1 > Fixed::ZERO && s.view(ct).has_effect(EffectId::DOUBLE_EDGE_BUFF));

    let expected = |st: Fixed| -> i32 {
        let raw = 330 * 65536_i64 + (i64::from(st.raw) * 135) / 100;
        let post_mr = (raw * i64::from(Fixed::ONE.raw - axe_mr.raw)) / 65536;
        ((post_mr + 32768) / 65536) as i32
    };
    assert!(
        (dmg - expected(str1)).abs() <= 1,
        "dmg={dmg}, exp={}",
        expected(str1)
    );

    s.hero(ct)
        .refresh()
        .cast_on(AbilityId::DOUBLE_EDGE, axe)
        .until_hit();
    let gain2 = s.view(ct).attributes.strength - str1;
    assert!(
        (gain2.raw - gain1.raw).abs() <= 1,
        "gain1={gain1}, gain2={gain2}"
    );
}

#[test]
fn centaur_hitch_a_ride_persists_through_blink_dagger() {
    let (mut s, [ct, sven, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CENTAUR)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::STAMPEDE, 1)
                .item("item_ultimate_scepter")
                .item("item_blink"),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 120)),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 600)),
        ])
        .build();
    s.hero(ct).cast(AbilityId::WORK_HORSE).until_cast();
    s.hero(ct)
        .cast_on(AbilityId::CENTAUR_MOUNT, sven)
        .until_effect(sven, EffectId::CENTAUR_CART);
    let dest = east(s.view(ct).pos, 1000);
    s.hero(ct).use_item_on("item_blink", dest).until_cast();
    s.advance(secs(0.3));
    assert!(s.view(sven).has_effect(EffectId::CENTAUR_CART));
}

#[test]
fn centaur_work_horse_stampede_uses_stampede_duration() {
    let (mut s, [ct, _axe]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::AXE, 400);
    s.hero(ct)
        .level(6)
        .learn(AbilityId::STAMPEDE, 1)
        .item("item_ultimate_scepter")
        .cast(AbilityId::WORK_HORSE)
        .until_effect(ct, EffectId::CENTAUR_WORK_HORSE);
    assert!(s.view(ct).has_effect(EffectId::CENTAUR_STAMPEDE));
    s.advance(secs(3.25));
    assert!(s.view(ct).has_effect(EffectId::CENTAUR_STAMPEDE));
    assert!(s.view(ct).has_effect(EffectId::CENTAUR_WORK_HORSE));
    s.advance(secs(0.45));
    assert!(s.view(ct).has_effect(EffectId::CENTAUR_WORK_HORSE));
    assert!(!s.view(ct).has_effect(EffectId::CENTAUR_STAMPEDE));
}

#[test]
fn enchantress_rabblerouser_amplifies_enchanted_neutral_creep_damage() {
    let hit_at_level = |lvl: u8| -> i32 {
        let (mut s, [ench, axe]) =
            TestServer::arena_duel_at(HeroId::ENCHANTRESS, HeroId::AXE, 1500);
        s.hero(ench).level(lvl).learn(AbilityId::ENCHANT, 1);
        let pos = east(ARENA_WEST, 180);
        let wildkin = s.spawn_demo_neutral_at(ench, NeutralKind::Wildkin, pos);
        s.unit(wildkin).hold();
        s.hero(ench).cast_on(AbilityId::ENCHANT, wildkin);
        s.wait_until(secs(1.0), "Wildkin Enchanted", |s| {
            s.unit_view(wildkin).owner == Some(SlotId(ench.index() as u8))
        });
        s.hero(ench).at(east(ARENA_WEST, -1500));
        s.unit(wildkin).move_to(offset(pos, 0, 900)).until_arrived();
        let iso = s.unit_view(wildkin).pos;
        s.hero(axe).at(east(iso, 110));
        let hp0 = s.view(axe).hp;
        s.unit(wildkin).attack(axe).until_hit();
        hp0 - s.view(axe).hp
    };
    let d1 = hit_at_level(1);
    let d25 = hit_at_level(25);
    assert!(
        d25 >= d1 * 130 / 100 && d25 <= d1 * 205 / 100 && d25 > d1 + 10,
        "d1={d1}, d25={d25}"
    );
}

#[test]
fn enchantress_enchant_talents_do_not_buff_hero_at_enchant_level_zero() {
    let (mut s, [ench, _axe]) = TestServer::arena_duel_at(HeroId::ENCHANTRESS, HeroId::AXE, 400);
    s.hero(ench).level(10);
    assert_eq!(s.view(ench).ability_level(AbilityId::ENCHANT), Some(0));
    let armor0 = s.view(ench).armor;
    s.hero(ench).talent(TalentSlot(1));
    s.advance(ms(170));
    assert_eq!(s.view(ench).armor, armor0);
}

#[test]
fn jakiro_double_trouble_continues_firing_second_attack_while_broken() {
    let (mut s, [jakiro, axe]) = TestServer::arena_duel_at(HeroId::JAKIRO, HeroId::AXE, 250);
    s.apply_silver_edge_break(jakiro);
    let mark = s.checkpoint();
    s.hero(jakiro).attack(axe).until_hit();
    s.hero(jakiro).stop();
    s.advance(secs(0.5));
    assert!(s.view(jakiro).has_status(StatusFlags::BROKEN));
    let hits = s
        .events_for(jakiro)
        .since(mark)
        .damaged(axe)
        .positive()
        .count();
    assert_eq!(hits, 2);
}

#[test]
fn juggernaut_break_preserves_existing_bladeform_agility_and_speed() {
    let (mut s, [jugg, sd]) =
        TestServer::arena_duel_at(HeroId::JUGGERNAUT, HeroId::SHADOW_DEMON, 2000);
    s.hero(sd)
        .level(6)
        .learn(AbilityId::DEMONIC_PURGE, 1)
        .item("item_ultimate_scepter");
    s.advance(secs(12.0));
    let stacks0 = s.view(jugg).effect_stacks(EffectId::BLADEFORM).unwrap_or(0);
    assert!(stacks0 >= 4);
    let agi0 = s.view(jugg).attributes.agility;

    let __v1 = s.view(jugg).pos;
    s.hero(sd).at(east(__v1, 400));
    s.hero(sd).cast_on(AbilityId::DEMONIC_PURGE, jugg);
    s.wait_until(secs(1.0), "Scepter Demonic Purge breaks Jugg", |s| {
        s.view(jugg).has_status(StatusFlags::BROKEN)
    });
    assert_eq!(
        s.view(jugg).effect_stacks(EffectId::BLADEFORM),
        Some(stacks0)
    );
    assert_eq!(s.view(jugg).attributes.agility, agi0);
}

#[test]
fn juggernaut_omnislash_does_not_target_enemy_towers() {
    let (mut s, [jugg, axe]) = TestServer::builder()
        .arena_defaults()
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::JUGGERNAUT)
                .level(6)
                .learn(AbilityId::OMNISLASH, 1),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    let (tower, tower_pos) = s.find_tower(axe, Team::Dire, false);
    let tower_hp0 = s.unit_view(tower).hp;
    s.hero(axe).at(east(tower_pos, -140)).set_pools(1, 100);
    s.hero(jugg).at(east(tower_pos, -240));
    s.hero(jugg)
        .cast_on(AbilityId::OMNISLASH, axe)
        .until_effect(jugg, EffectId::OMNISLASH);
    s.wait_for_effect_end(jugg, EffectId::OMNISLASH, secs(1.4));
    assert!(!s.is_alive(axe));
    assert_eq!(s.unit_view(tower).hp, tower_hp0);
}

#[test]
fn juggernaut_omnislash_waits_grace_period_before_ending() {
    let (mut s, [jugg, cm, lina, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::JUGGERNAUT)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::OMNISLASH, 1),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN).at(east(ARENA_WEST, 120)),
            SeatSpec::dire(HeroId::LINA).at(east(ARENA_WEST, 150)),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 1500)),
        ])
        .build();
    s.hero(cm).set_pools(1, 100);
    s.hero(lina).set_pools(1, 100);
    let axe_hp0 = s.view(axe).hp;
    s.hero(jugg).cast_on(AbilityId::OMNISLASH, cm);
    s.wait_until(secs(2.0), "CM dies to slash #1", |s| !s.is_alive(cm));
    let t1 = s.game_time();
    s.wait_until(secs(2.0), "Lina dies to slash #2", |s| !s.is_alive(lina));
    let t2 = s.game_time();
    let interval = t2.saturating_sub(t1).max(ms(34));

    // Wait interval + 67ms (< 150ms grace window): Omnislash stays active and picks up Axe.
    s.advance(interval + ms(67));
    assert!(s.view(jugg).has_effect(EffectId::OMNISLASH));
    let __v1 = s.view(jugg).pos;
    s.hero(axe).at(east(__v1, 120));
    s.advance(interval + ms(170));
    assert!(s.view(jugg).has_effect(EffectId::OMNISLASH) && s.view(axe).hp < axe_hp0);

    // Move Axe away past the 150ms empty-target grace window: Omnislash ends.
    s.hero(axe).at(east(ARENA_WEST, 1500));
    s.wait_for_effect_end(jugg, EffectId::OMNISLASH, interval + ms(300));
}

#[test]
fn shadow_demon_demonic_cleanse_does_not_share_scepter_charges_with_demonic_purge() {
    let (mut s, [sd, _axe]) = TestServer::arena_duel_at(HeroId::SHADOW_DEMON, HeroId::AXE, 400);
    s.hero(sd)
        .level(12)
        .learn(AbilityId::DEMONIC_PURGE, 2)
        .item("item_aghanims_shard")
        .item("item_ultimate_scepter");
    assert_eq!(s.view(sd).ability_charges(AbilityId::DEMONIC_PURGE), 2);
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_CLEANSE, sd)
        .until_cast();
    assert_eq!(s.view(sd).ability_charges(AbilityId::DEMONIC_PURGE), 2);
    assert_eq!(s.view(sd).ability_charges(AbilityId::DEMONIC_CLEANSE), 0);
    assert!(
        s.view(sd)
            .ability_cooldown_remaining(AbilityId::DEMONIC_CLEANSE)
            > secs(33.0)
    );
}

#[test]
fn shadow_demon_disruption_can_target_spirit_bear() {
    let (mut s, [sd, ld]) =
        TestServer::arena_duel_at(HeroId::SHADOW_DEMON, HeroId::LONE_DRUID, 250);
    s.hero(sd).learn(AbilityId::DISRUPTION, 1);
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    let bear = s.controlled_unit(sd, |u| {
        u.team == Team::Dire && u.kind == UnitKind::CreepHero
    });
    s.hero(sd)
        .try_cast_on(AbilityId::DISRUPTION, bear)
        .expect_accepted();
}

#[test]
fn shadow_demon_disruption_illusions_do_not_pause_disseminate() {
    let (mut s, [sd, axe]) = TestServer::arena_duel_at(HeroId::SHADOW_DEMON, HeroId::AXE, 250);
    s.hero(sd)
        .learn(AbilityId::DISRUPTION, 1)
        .learn(AbilityId::DISSEMINATE, 1)
        .cast_on(AbilityId::DISRUPTION, axe);
    s.wait_until(secs(3.5), "Disruption illusions spawn", |s| {
        !s.illusions_of(sd).is_empty()
    });
    let ill = s.illusions_of(sd)[0];
    s.hero(sd).cast_on(AbilityId::DISSEMINATE, ill);
    s.wait_until(secs(0.6), "Disseminate on illusion", |s| {
        s.unit_view(ill)
            .has_effect(EffectId::SHADOW_DEMON_DISSEMINATE)
    });
    let before = s
        .unit_view(ill)
        .effect_remaining(EffectId::SHADOW_DEMON_DISSEMINATE)
        .expect("before");
    s.advance(secs(1.0));
    let after = s
        .unit_view(ill)
        .effect_remaining(EffectId::SHADOW_DEMON_DISSEMINATE)
        .expect("after");
    let drop = before.saturating_sub(after);
    assert!(drop >= ms(950) && drop <= ms(1050), "drop={drop:?}");
}

#[test]
fn slark_saltwater_shiv_respects_attack_cooldown() {
    let (mut s, [slark, axe]) = TestServer::arena_duel_at(HeroId::SLARK, HeroId::AXE, 120);
    s.hero(slark).learn(AbilityId::SALTWATER_SHIV, 1);
    let hp0 = s.view(axe).hp;
    s.hero(slark).attack(axe).until_hit();
    let hp1 = s.view(axe).hp;
    assert!(hp1 < hp0);
    let mark = s.checkpoint();
    s.hero(slark).cast_on(AbilityId::SALTWATER_SHIV, axe);
    s.advance(ms(70));
    s.events_for(slark).since(mark).damaged(axe).assert_none();
    assert!(s.view(axe).hp >= hp1);
    assert!(!s.view(axe).has_effect(EffectId::SALTWATER_SHIV_DEBUFF));
}

#[test]
fn slark_saltwater_shiv_does_not_apply_debuff_on_missed_attack() {
    let (mut s, [slark, tinker]) = TestServer::arena_duel_at(HeroId::SLARK, HeroId::TINKER, 120);
    s.hero(slark).learn(AbilityId::SALTWATER_SHIV, 1);
    s.hero(tinker)
        .learn(AbilityId::LASER, 1)
        .cast_on(AbilityId::LASER, slark)
        .until_effect(slark, EffectId::TINKER_LASER_BLIND);
    let hp0 = s.view(tinker).hp;
    let mark = s.checkpoint();
    s.hero(slark).cast_on(AbilityId::SALTWATER_SHIV, tinker);
    s.advance(secs(0.7));
    s.events_for(tinker)
        .since(mark)
        .damaged(tinker)
        .positive()
        .assert_none();
    assert!(s.view(tinker).hp >= hp0);
    assert!(!s.view(tinker).has_effect(EffectId::SALTWATER_SHIV_DEBUFF));
}

#[test]
fn slark_essence_shift_permanent_steal_reduces_slain_enemy_agility() {
    let (mut s, [slark, axe]) = TestServer::arena_duel_at(HeroId::SLARK, HeroId::AXE, 120);
    let base_agi = s.view(axe).attributes.agility;
    s.set_hp(axe, 90);
    s.hero(axe).hold();
    s.hero(slark).attack(axe).until_death_of(axe);
    s.advance(ms(70));
    assert!(s.view(slark).has_effect(EffectId::ESSENCE_SHIFT_PERMANENT));
    s.hero(axe).respawn();
    s.hero(axe).hold();
    // Wait for temporary Essence Shift debuff (20s at L1) to expire so only permanent -1 AGI remains.
    s.advance(secs(21.0));
    assert_eq!(s.view(axe).attributes.agility, base_agi - Fixed::ONE);
}

#[test]
fn slark_pounce_leash_does_not_hold_debuff_immune_target() {
    let (mut s, [slark, axe]) = TestServer::arena_duel_at(HeroId::SLARK, HeroId::AXE, 180);
    s.hero(slark).learn(AbilityId::POUNCE, 1).face_toward(axe);
    s.hero(axe)
        .item("item_black_king_bar")
        .item("item_travel_boots");
    s.hero(slark)
        .cast(AbilityId::POUNCE)
        .until_effect(axe, EffectId::POUNCE_LEASH);
    let anchor = s.view(axe).pos;
    s.hero(axe).use_item("item_black_king_bar");
    s.hero(axe).move_to(east(anchor, 900));
    s.advance(secs(1.5));
    assert!(s.view(axe).has_status(StatusFlags::DEBUFF_IMMUNE));
    assert!(s.view(axe).has_effect(EffectId::POUNCE_LEASH));
    assert!(dist_units(anchor, s.view(axe).pos) > 450);
}

#[test]
fn tidehunter_kraken_shell_ignores_allied_hero_damage() {
    let (mut s, [tide, oracle, veno]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::KRAKEN_SHELL, 4)
                .item("item_heart"),
            SeatSpec::radiant(HeroId::ORACLE)
                .at(east(ARENA_WEST, -180))
                .level(10)
                .learn(AbilityId::PURIFYING_FLAMES, 4),
            SeatSpec::dire(HeroId::VENOMANCER)
                .at(east(ARENA_WEST, 250))
                .learn(AbilityId::VENOMOUS_GALE, 1),
        ])
        .build();
    let __v1 = s.view(tide).pos;
    s.hero(veno)
        .cast_on(AbilityId::VENOMOUS_GALE, __v1)
        .until_effect(tide, EffectId::VENOMANCER_VENOMOUS_GALE);
    s.hero(oracle)
        .cast_on(AbilityId::PURIFYING_FLAMES, tide)
        .until_hit();
    s.hero(oracle)
        .refresh()
        .cast_on(AbilityId::PURIFYING_FLAMES, tide)
        .until_hit();
    assert!(s.view(tide).has_effect(EffectId::VENOMANCER_VENOMOUS_GALE));
}

#[test]
fn venomancer_snakebite_deals_damage_when_debuffed_target_attacks() {
    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 250);
    s.hero(veno)
        .level(7)
        .learn(AbilityId::SNAKEBITE, 4)
        .cast_on(AbilityId::SNAKEBITE, axe)
        .until_effect(axe, EffectId::VENOMANCER_SNAKEBITE);
    let __v1 = s.view(veno).pos;
    s.hero(axe).at(east(__v1, 80));
    s.hero(veno).stun(veno, secs(2.0));
    let hp0 = s.view(axe).hp;
    let mark = s.checkpoint();
    s.hero(axe).attack(veno).until_hit();
    s.hero(axe).stop();
    s.advance(ms(70));
    let max_hit = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::SNAKEBITE))
        .amounts()
        .into_iter()
        .max()
        .unwrap_or(0);
    assert!(max_hit >= 80 && hp0 - s.view(axe).hp >= 80);
}

#[test]
fn venomancer_noxious_plague_initial_impact_is_non_lethal() {
    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 250);
    s.hero(veno).level(6).learn(AbilityId::NOXIOUS_PLAGUE, 1);
    s.hero(axe).set_pools(1, 100);
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_hit();
    assert!(s.is_alive(axe));
}

#[test]
fn venomancer_noxious_plague_spread_copies_venomous_gale_and_poison_sting() {
    let (mut s, [veno, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::VENOMOUS_GALE, 1)
                .learn(AbilityId::NOXIOUS_PLAGUE, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 160))
                .item("item_heart"),
            SeatSpec::dire(HeroId::SVEN)
                .at(offset(ARENA_WEST, 160, 420))
                .item("item_heart"),
        ])
        .build();
    s.hero(veno)
        .attack(axe)
        .until_effect(axe, EffectId::VENOMANCER_POISON_STING);
    s.hero(veno).stop();
    s.hero(veno)
        .cast_on(AbilityId::VENOMOUS_GALE, east(ARENA_WEST, 600))
        .until_effect(axe, EffectId::VENOMANCER_VENOMOUS_GALE);
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS);
    assert!(!s.view(sven).has_effect(EffectId::VENOMANCER_VENOMOUS_GALE));
    assert!(!s.view(sven).has_effect(EffectId::VENOMANCER_POISON_STING));
    s.wait_for_effect(sven, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, secs(5.0));
    assert!(s.view(sven).has_effect(EffectId::VENOMANCER_VENOMOUS_GALE));
    assert!(s.view(sven).has_effect(EffectId::VENOMANCER_POISON_STING));
}

#[test]
fn venomancer_noxious_plague_reinfection_preserves_remaining_duration() {
    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 250);
    s.hero(veno).level(6).learn(AbilityId::NOXIOUS_PLAGUE, 1);
    s.hero(axe).item("item_heart");
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    s.advance(secs(2.5));
    let before = s
        .view(axe)
        .effect_remaining(EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .expect("active");
    assert!(before < secs(2.0));
    s.hero(veno)
        .refresh()
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_cast();
    s.advance(secs(0.6));
    let after = s
        .view(axe)
        .effect_remaining(EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .unwrap_or(secs(0.0));
    assert!(after <= before.saturating_sub(secs(0.5)));
}

#[test]
fn venomancer_poison_sting_does_not_break_blink_dagger_or_healing_salve() {
    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 250);
    s.hero(axe).item("item_blink").item("item_flask");
    s.hero(veno)
        .attack(axe)
        .until_effect(axe, EffectId::VENOMANCER_POISON_STING);
    s.hero(veno).stop();
    s.advance(secs(3.1));
    let hp_ref = s.view(axe).hp;
    s.wait_until(secs(1.2), "one Poison Sting tick fires", |s| {
        s.view(axe).hp < hp_ref
    });
    assert!(s.view(axe).has_effect(EffectId::VENOMANCER_POISON_STING));
    s.hero(axe)
        .set_pools(50, 100)
        .use_item_on("item_flask", axe)
        .until_effect(axe, EffectId::MENDING);
    s.advance(secs(1.3));
    assert_eq!(s.view(axe).item_cooldown("item_blink"), secs(0.0));
    let blink_muted = s
        .view(axe)
        .items
        .iter()
        .flatten()
        .find(|i| i.id == ItemId::BLINK_DAGGER)
        .expect("blink")
        .mute_left;
    assert_eq!(blink_muted, 0);
    assert!(s.view(axe).has_effect(EffectId::MENDING));
}
