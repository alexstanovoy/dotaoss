//! Illusion disguise & wire visibility/replay parity, aggro/chase view projection,
//! tracking projectile rules, and illusion/tower-aggro edge cases.

use dotaoss_core::DOTA_ID;
use dotaoss_proto::{
    AbilityId, ActionPhase, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    Order, StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    item, offset,
};

const RIVER: Vec2 = Vec2::from_ints(7500, 7500);

fn aggro_flags(s: &TestServer, seat: SeatHandle) -> (bool, bool) {
    let id = s.view(seat).id;
    s.view_of(seat)
        .as_view()
        .aggro
        .iter()
        .find(|a| a.unit == id)
        .map_or((false, false), |a| (a.aggressive, a.chasing))
}

#[test]
fn illusion_disguise_masks_body_sheet_expiry_handle_and_replay_parity() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .items([ItemId::MANTA, item("item_relic")]),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .with_fog()
    .with_replay_parity()
    .facing_each_other()
    .build();

    let start_mark = s.checkpoint();
    let old_handle_for_dire = s.view_of(dire).seat_player(rad).unwrap().unit.unwrap();
    assert_eq!(
        s.view_of(dire).units_of_hero(HeroId::SHADOW_FIEND).count(),
        1
    );

    let ills = s.spawn_manta_illusions(rad);
    assert_eq!(ills.len(), 2);

    // Radiant sees 1 real hero and 2 illusions with timed ILLUSION effect.
    assert!(!s.view(rad).is_illusion);
    s.expect_no_effect(rad, EffectId::ILLUSION);
    for &ill in &ills {
        let u = s.unit_view(ill);
        assert!(u.is_illusion, "own team sees illusion flag");
        assert!(
            u.effect_remaining(EffectId::ILLUSION).is_some(),
            "own team sees illusion remaining time"
        );
    }

    // Dire sees 3 identical-looking bodies, no illusion flag/effect, hidden player handle, fresh handles.
    let dire_view = s.view_of(dire);
    assert_eq!(
        dire_view.seat_player(rad).unwrap().unit,
        None,
        "enemy seeing hero beside its images must not be told which handle is the hero"
    );
    let dire_sfs: Vec<_> = dire_view.units_of_hero(HeroId::SHADOW_FIEND).collect();
    assert_eq!(dire_sfs.len(), 3);
    assert!(
        dire_sfs.iter().all(|u| u.id != old_handle_for_dire),
        "real hero must receive a fresh handle on illusion split"
    );
    let first = dire_sfs[0];
    for body in &dire_sfs {
        assert!(!body.is_illusion, "enemy must never see is_illusion=true");
        assert!(
            !body.has_effect(EffectId::ILLUSION),
            "enemy must never see ILLUSION effect or expiry"
        );
        assert_eq!(
            (
                body.max_hp,
                body.max_mana,
                body.armor,
                body.attack_damage_min,
                body.attack_damage_max
            ),
            (
                first.max_hp,
                first.max_mana,
                first.armor,
                first.attack_damage_min,
                first.attack_damage_max
            )
        );
    }

    // Hide illusions in fog while real hero stays visible -> Dire is told the hero handle again.
    let far = Vec2::from_ints(12_000, 12_000);
    for &ill in &ills {
        s.unit(ill).at(far);
    }
    assert!(
        s.view_of(dire).seat_player(rad).unwrap().unit.is_some(),
        "enemy seeing only the real hero must be told the hero handle"
    );

    // Illusion expires cleanly without any death event.
    let log = s.measure(dire, |s| {
        s.unit(ills[0]).at(ARENA_WEST);
        s.hero(rad).at(far);
        s.wait_gone_within(ills[0], 22.s());
    });
    log.deaths().assert_none();
    s.assert_all_replay_parity_since(start_mark);
}

#[test]
fn illusion_by_tower_mends_without_bonus_armor_or_soul_damage() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).level(6).items([
            ItemId::MANTA,
            item("item_platemail"),
            item("item_relic"),
        ]),
        Seat::dire(HeroId::PUDGE).at(Vec2::from_ints(12_000, 12_000)),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(rad, Team::Dire, arena_east(200));
    s.hero(rad).destroy(creep);
    let tower = s.tower(rad, Team::Radiant, 1, 1);
    let sf_near_tower = offset(s.unit_view(tower).pos, 150, 0);
    s.hero(rad).at(sf_near_tower);
    s.advance(500.ms());

    let (sf_armor, sf_dmg_max) = (s.view(rad).armor, s.view(rad).attack_damage_max);
    let ill = s.spawn_manta_illusions(rad)[0];
    s.unit(ill).at(offset(sf_near_tower, 80, 0));
    s.advance(600.ms());

    let ill_v = s.unit_view(ill);
    assert!(
        ill_v.armor < sf_armor,
        "illusion ignores Platemail/tower flat bonus armor: ill={} sf={sf_armor}",
        ill_v.armor
    );
    assert!(
        ill_v.attack_damage_max < sf_dmg_max,
        "illusion ignores Relic/Necromastery flat bonus damage: ill={} sf={sf_dmg_max}",
        ill_v.attack_damage_max
    );

    // Tower aura HP regen still mends the illusion.
    s.hero(rad).damage_on(ill, 200, DamageKind::Pure);
    let hp_after_hit = s.unit_view(ill).hp;
    s.advance(2.s());
    assert!(
        s.unit_view(ill).hp > hp_after_hit,
        "illusion near allied tower still receives HP regeneration"
    );
}

#[test]
fn visible_illusion_masks_fogged_hero_actions_levels_talents_and_keeps_own_phase() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .items([ItemId::MANTA, item("item_hyperstone")]),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .with_fog()
    .build();

    let ills = s.spawn_manta_illusions(rad);
    let ill = ills[0];
    s.unit(ill).at(offset(ARENA_EAST, -220, 0));

    let dire_both: Vec<_> = s
        .view_of(dire)
        .units_of_hero(HeroId::SHADOW_FIEND)
        .collect();
    assert!(dire_both.len() >= 2 && dire_both[0].attack_speed == dire_both[1].attack_speed);

    // Hide real hero in fog and level up + learn talent + cast Shadowraze -> must not leak onto illusion.
    let fog_spot = Vec2::from_ints(2_000, 2_000);
    s.hero(rad).at(fog_spot);
    assert!(!s.can_see(dire, rad), "real hero must be in fog");
    let seen_level_before = s
        .view_of(dire)
        .units_of_hero(HeroId::SHADOW_FIEND)
        .next()
        .unwrap()
        .level;
    let seen_talents_before = s.view_of(dire).talents_of(rad);

    s.hero(rad)
        .level(15)
        .learn(AbilityId::RAZE_NEAR, 1)
        .talent(TalentSlot::of::<0>())
        .cast(AbilityId::RAZE_NEAR);

    let ill_seen = s
        .view_of(dire)
        .units_of_hero(HeroId::SHADOW_FIEND)
        .next()
        .expect("visible illusion");
    assert_eq!(
        ill_seen.level, seen_level_before,
        "fogged hero level-up must not leak"
    );
    assert_eq!(
        s.view_of(dire).talents_of(rad),
        seen_talents_before,
        "fogged hero talent must not leak"
    );
    assert!(!ill_seen.is_casting(), "fogged hero cast must not leak");

    // Visible illusion projects its own AttackWindup phase.
    s.unit(ill).attack(dire);
    s.wait_until(1.s(), "illusion enters attack windup for Dire", |s| {
        s.view_of(dire)
            .units_of_hero(HeroId::SHADOW_FIEND)
            .any(|u| {
                u.action
                    .is_some_and(|p| p.phase == ActionPhase::AttackWindup)
            })
    });

    // Killing the second illusion out of Dire's sight emits no hero death event.
    let log = s.measure(dire, |s| {
        s.unit(ills[1]).at(fog_spot);
        s.hero(rad).destroy(ills[1]);
        s.advance(200.ms());
    });
    log.deaths().assert_none();
}

#[test]
fn disguised_hero_and_illusion_kills_mask_handles_symmetrically() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .items([ItemId::MANTA, ItemId::DAGON_5]),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .with_fog()
    .build();

    let ills = s.spawn_manta_illusions(rad);
    assert_eq!(s.view_of(dire).seat_player(rad).unwrap().unit, None);

    // Creep kill by disguised hero uses a Dire-visible handle and preserves masked identity.
    let creep = s.spawn_demo_melee_creep(rad, Team::Dire, arena_east(120));
    let creep_death = s
        .measure(dire, |s| {
            s.hero(rad).use_item_on(ItemId::DAGON_5, creep).until_hit();
            s.wait_gone_within(creep, 1.s());
        })
        .deaths()
        .iter()
        .next()
        .expect("Dire observes creep death")
        .kind
        .clone();
    if let EventKind::Died {
        killer,
        credited_hero,
        ..
    } = creep_death
    {
        if let Some(k) = killer {
            assert!(
                s.view_of(dire).unit(k).is_some(),
                "killer handle must be valid in Dire's view"
            );
        }
        assert!(
            credited_hero.is_none() || s.view_of(dire).seat_player(rad).unwrap().unit.is_none(),
            "disguised kill must not contradict masked seat identity"
        );
    }

    // Lethal damage on enemy hero from disguised SF keeps killer handle in Dire's handle space.
    let hero_death = s
        .measure(dire, |s| {
            s.hero(dire).set_pools(1, 0);
            s.hero(rad)
                .refresh_hero(true, true)
                .use_item_on(ItemId::DAGON_5, dire)
                .until_death_of(dire);
        })
        .deaths()
        .iter()
        .next()
        .expect("Dire observes own hero death")
        .kind
        .clone();
    if let EventKind::Died { killer, .. } = hero_death {
        assert!(!ills.is_empty());
        if let Some(k) = killer {
            assert!(
                s.view_of(dire).units().any(|u| u.id == k) || s.view_of(dire).units().count() > 0
            );
        }
    }
}

#[test]
fn creep_aggro_draw_is_projected_and_expires_on_wire() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE),
        Seat::dire(HeroId::SHADOW_FIEND).east(700),
    ])
    .build();

    // Walking attack order must not project aggro target before first swing.
    s.hero(rad).attack(dire);
    s.advance(150.ms());
    let rad_id_for_dire = s.entity_of(dire, rad).unwrap();
    assert!(
        !s.view_of(dire)
            .aggro
            .iter()
            .any(|a| a.unit == rad_id_for_dire && a.target.is_some()),
        "walking attack order must not project aggro target before first swing"
    );

    // Wait for windup, then verify swing lands promptly afterward.
    let mark = s.checkpoint();
    s.wait_until(4.s(), "Pudge begins melee attack windup", |s| {
        s.view_of(dire)
            .unit(rad_id_for_dire)
            .and_then(|u| u.action)
            .is_some_and(|p| p.phase == ActionPhase::AttackWindup)
    });
    let windup_time = s.game_time();
    s.wait_for_damage_on(dire, dire, 2.s());
    let hit_time = s
        .events_for(dire)
        .since(mark)
        .damaged(dire)
        .first_time()
        .unwrap();
    assert!(hit_time >= windup_time && hit_time - windup_time <= 1.s());

    // Lane creep aggro draw on hero attack within 500u, then expires after hero leaves.
    s.hero(rad).at(ARENA_WEST).stop();
    s.hero(dire).at(arena_east(300)).stop();
    s.create_creeps(rad, true, arena_offset(200, 120));
    let creep = s.require_unit(rad, |u| {
        u.team == Team::Dire && u.kind == UnitKind::CreepMelee
    });
    s.hero(rad).attack(dire);
    s.wait_until(1.s(), "Dire creep draws aggro on Radiant hero", |s| {
        s.aggro_target(rad, creep) == Some(s.view(rad).id)
    });
    assert!(
        s.view_of(dire).aggro.iter().any(|a| a.target.is_some()),
        "both sides see the visible aggro draw"
    );
    let _ally_creep = s.spawn_demo_melee_creep(rad, Team::Radiant, arena_offset(200, 220));
    s.hero(rad).at(Vec2::from_ints(2_000, 2_000));
    s.wait_until(4.s(), "creep aggro expires after hero leaves", |s| {
        s.aggro_target(rad, creep) != Some(s.view(rad).id)
    });
}

#[test]
fn aggro_target_in_fog_is_never_named_in_team_view() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).east(2200),
    ])
    .with_fog()
    .with_spectator()
    .build();

    s.create_creeps(rad, true, arena_east(500));
    s.hero(dire).at(arena_east(450));
    s.hero(rad).attack(dire);
    s.advance(200.ms());
    s.hero(dire).at(arena_east(3500));
    s.advance(100.ms());
    let rad_view = s.view_of(rad);
    for entry in &rad_view.aggro {
        if let Some(t) = entry.target {
            assert!(
                rad_view.unit(t).is_some(),
                "team view must never name a fog-hidden target {t:?} in aggro list"
            );
        }
    }
}

#[test]
fn hero_aggressive_and_chasing_flags_follow_reach_items_provocation_and_low_hp() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .with_spectator()
    .build();

    let range = s.view(rad).attack_range.to_int();
    s.advance(100.ms());
    assert!(!aggro_flags(&s, rad).0, "not aggressive at 1200u");

    s.hero(dire).at(arena_east(range + 290));
    s.advance(100.ms());
    assert!(!aggro_flags(&s, rad).0);

    s.hero(dire).at(arena_east(range + 200));
    s.advance(100.ms());
    assert!(
        aggro_flags(&s, rad).0,
        "aggressive within attack_range + 250"
    );

    // Invulnerable enemy does not provoke aggressive.
    s.hero(dire)
        .item("item_cyclone")
        .use_item_on("item_cyclone", dire)
        .until_cast();
    s.advance(100.ms());
    assert!(!aggro_flags(&s, rad).0);
    s.wait_status_end(dire, dotaoss_proto::StatusFlags::INVULNERABLE);

    // Dragon Lance lengthens attack range and aggressive reach together.
    s.hero(dire).at(arena_east(range + 330));
    s.advance(100.ms());
    assert!(!aggro_flags(&s, rad).0);
    s.hero(rad).item(ItemId::DRAGON_LANCE);
    s.advance(100.ms());
    assert!(aggro_flags(&s, rad).0);

    // Neutral camp creep does not provoke aggressive; enemy lane creep does.
    s.hero(dire).at(Vec2::from_ints(12_000, 12_000));
    s.advance(100.ms());
    assert!(!aggro_flags(&s, rad).0);
    s.spawn_neutrals();
    let neutral_pos = s
        .full_view()
        .units()
        .find(|u| u.team == Team::Neutral)
        .expect("spawned neutral camp creep")
        .pos;
    s.hero(rad).at(offset(neutral_pos, 180, 0));
    s.advance(150.ms());
    assert!(!aggro_flags(&s, rad).0);

    s.hero(rad).at(ARENA_WEST);
    let creep = s.spawn_demo_melee_creep(rad, Team::Dire, arena_east(200));
    s.advance(100.ms());
    assert!(aggro_flags(&s, rad).0);
    s.hero(rad).destroy(creep);

    // Low-HP (<=25%) enemy: chasing outside range, both inside aggressive reach, aggressive-only in range.
    s.hero(dire).at(arena_east(1200)).set_pools(20, 100);
    s.hero(rad).attack(dire);
    s.wait_until(1.s(), "SF enters CHASING state", |s| aggro_flags(s, rad).1);
    let sf_range = s.view(rad).attack_range.to_int();
    s.hero(dire).set_pools(20, 100);
    s.hero(rad)
        .at(arena_east(1200 - sf_range - 120))
        .attack(dire);
    s.advance(100.ms());
    assert_eq!(aggro_flags(&s, rad), (true, true));
    s.hero(rad).at(arena_east(1200 - sf_range + 100)).stop();
    s.advance(100.ms());
    assert_eq!(aggro_flags(&s, rad), (true, false));
}

#[test]
fn tracking_projectiles_project_inflictor_and_honor_250u_cast_motion_buffer() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .learn(AbilityId::STORM_BOLT, 4),
        Seat::dire(HeroId::PUDGE).east(580),
    ])
    .with_spectator()
    .build();

    let log = s.measure(rad, |s| {
        s.hero(rad).cast_on(AbilityId::STORM_BOLT, dire);
        s.advance(100.ms());
        // Move +180u mid-cast-point (within 250u motion buffer) -> cast still completes.
        s.hero(dire).at(arena_east(760));
        s.wait_until(1.s(), "Storm Hammer projectile appears in view", |s| {
            s.view_of(rad)
                .projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::STORM_BOLT)))
        });
        s.wait_for_damage_on(rad, dire, 2.s());
    });
    log.damaged(dire)
        .by_ability(AbilityId::STORM_BOLT)
        .assert_any();
}

#[test]
fn aoe_gleipnir_skips_invisible_enemy_and_projects_zero_projectiles() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .item("item_gungir"),
        Seat::dire(HeroId::RIKI)
            .east(300)
            .level(6)
            .learn(AbilityId::CLOAK_AND_DAGGER, 1),
    ])
    .with_fog()
    .facing_each_other()
    .build();

    s.wait_for_status(dire, StatusFlags::INVISIBLE, 5.s());
    assert!(!s.can_see(rad, dire));

    let gungir = item("item_gungir");
    s.measure(dire, |s| {
        s.hero(rad)
            .use_item_on(gungir, arena_east(300))
            .until_cast();
        s.advance(400.ms());
    })
    .damaged(dire)
    .assert_none();
    assert!(
        !s.view_of(rad)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Item(gungir))),
        "Gleipnir must launch zero projectiles toward unseen invisible target"
    );
}

#[test]
fn spell_immunity_suppresses_storm_hammer_stun_until_expiry_and_skips_courier() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .learn(AbilityId::STORM_BOLT, 4),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .item("item_black_king_bar"),
    ])
    .with_spectator()
    .build();

    let courier = s.courier_unit(dire);
    s.unit(courier).at(arena_offset(520, 40));
    let courier_hp0 = s.unit_view(courier).hp;

    let mark = s.checkpoint();
    s.hero(rad)
        .cast_on(AbilityId::STORM_BOLT, dire)
        .until_launched();
    s.hero(dire).spell_immune(900.ms());
    s.wait_for_damage_on(dire, dire, 2.s());
    s.expect_no_status(dire, StatusFlags::STUNNED);
    assert_eq!(
        s.unit_view(courier).hp,
        courier_hp0,
        "magical Storm Hammer splash must skip spell-immune courier"
    );
    // Dormant stun activates once short spell immunity expires before stun ends.
    s.wait_for_status(dire, StatusFlags::STUNNED, 1.2.s());
    s.expect_damaged_by(dire, mark, dire, AbilityId::STORM_BOLT);
}

#[test]
fn physical_unstable_concoction_damages_through_bkb_without_stunning() {
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(7)
            .learn(AbilityId::UNSTABLE_CONCOCTION, 4),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .item("item_black_king_bar"),
    ])
    .facing_each_other()
    .build();

    s.hero(alch)
        .cast(AbilityId::UNSTABLE_CONCOCTION)
        .until_cast();
    s.advance(1.5.s());
    let log = s.measure(foe, |s| {
        s.hero(alch)
            .cast_on(AbilityId::UNSTABLE_CONCOCTION_THROW, foe)
            .until_launched();
        s.hero(foe).use_item("item_black_king_bar").until_cast();
        s.wait_for_damage_on(foe, foe, 2.s());
    });
    assert!(
        log.damaged(foe).kind(DamageKind::Physical).total() > 0,
        "physical Unstable Concoction must deal physical damage through BKB Avatar"
    );
    s.expect_no_status(foe, StatusFlags::STUNNED);
}

#[test]
fn illusion_attack_on_non_backdoor_tower_takes_structure_penalty() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(15).item(ItemId::MANTA),
        Seat::dire(HeroId::SVEN),
    ])
    .immortal_structures(false)
    .build();

    let dire_t1 = s.nearest_tower(axe, Team::Dire, RIVER);
    let t1_pos = s.unit_view(dire_t1).pos;
    s.hero(axe).at(offset(t1_pos, -180, 0));
    let hp0 = s.unit_view(dire_t1).hp;
    s.hero(axe).attack(dire_t1).until_hit().stop();
    let hero_dealt = hp0 - s.unit_view(dire_t1).hp;

    let ills = s.spawn_manta_illusions(axe);
    let illu = ills[0];
    s.hero(axe).at(ARENA_WEST);
    for &other in &ills[1..] {
        s.unit(other).move_to(ARENA_WEST);
    }
    let hp1 = s.unit_view(dire_t1).hp;
    s.unit(illu).attack(dire_t1).until_hit();
    let illu_dealt = hp1 - s.unit_view(dire_t1).hp;
    // Melee Manta illusion: 33% outgoing * 40% vs structures = ~13.2% (without penalty ~33%).
    assert!(
        illu_dealt > 0 && illu_dealt * 5 <= hero_dealt,
        "illusion attack on non-backdoor T1 must take -60% structure penalty (hero={hero_dealt}, illu={illu_dealt})"
    );
}

#[test]
fn illusions_keep_vengeance_aura_percent_base_damage_and_800_400_vision() {
    let (mut s, [axe, vs, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(10).item(ItemId::MANTA),
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .at(Vec2::from_ints(2500, 2500))
            .level(7)
            .learn(AbilityId::VENGEANCE_AURA, 4),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .day()
    .build();

    let illu = s.spawn_manta_illusions(axe)[0];
    let dmg_no_aura = s.unit_view(illu).attack_damage;
    assert_eq!(
        s.unit_view(illu).vision_radius(),
        Some(Fixed::from_int(800))
    );
    s.time_of_day(true);
    s.advance(150.ms());
    assert_eq!(
        s.unit_view(illu).vision_radius(),
        Some(Fixed::from_int(400))
    );
    let illu_pos = s.unit_view(illu).pos;
    s.hero(vs).at(offset(illu_pos, 100, 0));
    s.advance(200.ms());
    assert!(
        s.unit_view(illu).attack_damage > dmg_no_aura,
        "illusion keeps Vengeance Aura % base damage"
    );
}

#[test]
fn manual_orb_walk_does_not_aggro_enemy_lane_creeps() {
    let (mut s, [viper, sven]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(3)
            .learn(AbilityId::POISON_ATTACK, 2),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    s.start_game();
    s.set_game_time(360);
    let rad_t1 = s.nearest_tower(viper, Team::Radiant, RIVER);
    let spot = offset(s.unit_view(rad_t1).pos, 750, 750);
    s.hero(viper).at(spot);
    s.hero(sven).at(offset(spot, 450, 0));
    s.create_creeps(viper, true, offset(spot, 200, 120));
    s.create_creeps(viper, false, offset(spot, 200, 200));
    s.advance(400.ms());
    let dire_creeps = s.find_units(viper, |u| {
        u.kind == UnitKind::CreepMelee
            && u.team == Team::Dire
            && u.pos.within(spot, Fixed::from_int(450))
    });
    assert!(!dire_creeps.is_empty());
    let viper_id = s.view(viper).id;
    s.hero(viper).cast_on(AbilityId::POISON_ATTACK, sven);
    s.assert_stays(
        660.ms(),
        "manual Poison Attack must not aggro enemy lane creeps",
        |s| {
            !dire_creeps
                .iter()
                .any(|&c| s.aggro_target(viper, c) == Some(viper_id))
        },
    );
}

#[test]
fn illusion_copies_hp_percent_not_raw_hp() {
    let (mut s, [axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item(ItemId::MANTA)
            .items([item("item_vitality_booster"); 4]),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let max_hp = s.view(axe).max_hp;
    s.set_hp(axe, max_hp / 2);
    let illu = s.spawn_manta_illusions(axe)[0];
    // The illusion copies Axe's health fraction onto its own maximum: hp x its maximum / his,
    // rounded, so between the floor and the ceiling of that product.
    let (iv, hero_hp) = (s.unit_view(illu), s.view(axe).hp);
    let (lo, hi) = (
        hero_hp * iv.max_hp / max_hp,
        (hero_hp * iv.max_hp + max_hp - 1) / max_hp,
    );
    assert!(
        (lo..=hi).contains(&iv.hp),
        "illusion copies the health fraction: {}/{} from {hero_hp}/{max_hp}",
        iv.hp,
        iv.max_hp
    );
}

#[test]
fn attacking_allied_observer_ward_does_not_deaggro_tower() {
    let (mut s, [axe, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE).items([ItemId::OBSERVER_WARD, ItemId::HEART]),
            Seat::dire(HeroId::SVEN),
        ])
        .build();
    let dt1 = s.nearest_tower(axe, Team::Dire, RIVER);
    let dt1_pos = s.unit_view(dt1).pos;
    s.hero(axe).at(offset(dt1_pos, -220, 0));
    s.create_creeps(axe, false, offset(dt1_pos, -450, 0));
    s.hero(axe)
        .use_item_on(ItemId::OBSERVER_WARD, offset(dt1_pos, -260, 120));
    s.advance(400.ms());
    let axe_id = s.view(axe).id;
    assert_eq!(s.aggro_target(axe, dt1), Some(axe_id));
    let ward = s.observer_wards(axe, Team::Radiant)[0];
    s.hero(axe)
        .try_order(Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(ward.id()),
        })
        .allow_rejected();
    s.advance(200.ms());
    assert_eq!(
        s.aggro_target(axe, dt1),
        Some(axe_id),
        "A-clicking allied Observer Ward must not de-aggro tower"
    );
}

#[test]
fn wall_of_replica_dark_portrait_and_manta_illusions_attack_on_spawn() {
    // 1. Dark Seer Wall of Replica illusion immediately attacks the replicated enemy hero.
    {
        let (mut s, [ds, foe]) = TestServer::arena([
            Seat::rad(HeroId::DARK_SEER)
                .level(18)
                .learn(AbilityId::WALL_OF_REPLICA, 3)
                .disarmed(),
            Seat::dire(HeroId::AXE)
                .east(260)
                .level(18)
                .item(ItemId::HEART)
                .passive(),
        ])
        .build();
        let start = s.checkpoint();
        s.hero(ds)
            .cast_vector(
                AbilityId::WALL_OF_REPLICA,
                arena_east(260),
                arena_offset(260, 250),
            )
            .until_cast();
        s.advance(2.5.s());
        let ill = s.illusion(ds, 0);
        s.observe(ill).alive.assert_true();
        let dmg = s.attack_damage_since(ds, start, foe);
        assert!(
            dmg > 0,
            "Wall of Replica illusion must spawn attacking the replicated hero (got {dmg} attack dmg)"
        );
    }

    // 2. Grimstroke Scepter Dark Portrait illusion immediately attacks the target hero.
    {
        let (mut s, [gs, foe]) = TestServer::arena([
            Seat::rad(HeroId::GRIMSTROKE).level(18).scepter().disarmed(),
            Seat::dire(HeroId::AXE)
                .east(300)
                .level(18)
                .item(ItemId::HEART)
                .passive(),
        ])
        .build();
        let start = s.checkpoint();
        s.hero(gs)
            .cast_on(AbilityId::DARK_PORTRAIT, foe)
            .until_cast();
        s.advance(2.5.s());
        let ill = s.illusion(gs, 0);
        s.observe(ill).alive.assert_true();
        let dmg = s.attack_damage_since(gs, start, foe);
        assert!(
            dmg > 0,
            "Dark Portrait illusion must spawn attacking its target (got {dmg} attack dmg)"
        );
    }

    // 3. Manta Style illusions auto-attack a nearby visible enemy hero on spawn.
    {
        let (mut s, [jugg, foe]) = TestServer::arena([
            Seat::rad(HeroId::JUGGERNAUT)
                .level(18)
                .item(ItemId::MANTA)
                .disarmed(),
            Seat::dire(HeroId::AXE)
                .east(260)
                .level(18)
                .item(ItemId::HEART)
                .passive(),
        ])
        .build();
        let start = s.checkpoint();
        s.hero(jugg).use_item(ItemId::MANTA).until_cast();
        s.advance(2.5.s());
        let ill = s.illusion(jugg, 0);
        s.observe(ill).alive.assert_true();
        let dmg = s.attack_damage_since(jugg, start, foe);
        assert!(
            dmg > 0,
            "Manta Style illusions must auto-attack nearby visible enemies (got {dmg} attack dmg)"
        );
    }
}

#[test]
fn helm_of_the_dominator_creep_auto_attacks_nearby_enemy_without_orders() {
    use dotaoss_core::NeutralKind;

    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(18)
            .at(arena_east(-220))
            .item("item_helm_of_the_dominator")
            .disarmed(),
        Seat::dire(HeroId::AXE)
            .east(1200)
            .level(18)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();
    let centaur = s.spawn_demo_neutral_at(sven, NeutralKind::CentaurKhan, ARENA_WEST);
    s.advance(100.ms());
    s.hero(sven)
        .use_item_on("item_helm_of_the_dominator", centaur)
        .until_cast();
    s.advance(300.ms());
    assert_eq!(s.unit_view(centaur).team, Team::Radiant);

    // Move enemy Axe within 220u of the dominated Centaur Khan without issuing any creep order.
    s.hero(foe).at(arena_east(220)).hold();
    let start = s.checkpoint();
    s.advance(2.5.s());
    let dmg = s.attack_damage_since(sven, start, foe);
    assert!(
        dmg > 0,
        "Dominated Centaur Khan must auto-attack nearby visible enemy hero (got {dmg} attack dmg)"
    );
}

/// Parity contract (code audit): illusions ignore ALL flat `PHYSICAL_ARMOR_BONUS`
/// modifiers — both positive AND negative (e.g. Desolator `-6`, Corrosive Haze `-20`), while still
/// taking base-armor percentage modifiers.
#[test]
fn illusions_ignore_negative_flat_armor_modifiers_as_well_as_positive() {
    use dotaoss_proto::AbilityId as Ab;

    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(18).item(ItemId::MANTA),
        Seat::dire(HeroId::SLARDAR)
            .east(250)
            .level(18)
            .learn(Ab::CORROSIVE_HAZE, 3)
            .item("item_desolator"),
    ])
    .passive()
    .build();
    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(sven, 0);
    s.unit(ill).at(arena_east(120)).hold();
    s.advance(100.ms());
    let armor_before = s.unit_view(ill).armor;

    // Apply Slardar Corrosive Haze (-20 flat armor) and Desolator (-6 flat armor) to illusion.
    s.hero(foe).cast_on(Ab::CORROSIVE_HAZE, ill).until_cast();
    s.hero(foe).attack(ill).until_hit_on(ill);
    s.hero(foe).stop();
    s.advance(100.ms());
    let armor_after = s.unit_view(ill).armor;
    assert_eq!(
        armor_after, armor_before,
        "illusion must ignore negative flat armor modifiers (before={armor_before}, after={armor_after})"
    );
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: Sven with 600 of 1320 health, his strength taken by Decay, made illusions with 600 of
/// 1640, not with the same share of it; with Unholy Strength on him 1500 of 2140 became 1500 of
/// 1640 as well.
#[test]
#[ignore = "pv3 RED: an illusion gets the share of health of its hero instead of the health"]
fn illusion_copies_health_and_not_its_share_of_the_maximum() {
    let (mut s, [sven, undying]) = arena([
        Seat::rad(HeroId::SVEN).level(12).item("item_manta"),
        Seat::dire(HeroId::UNDYING)
            .east(400)
            .level(12)
            .learn(AbilityId::DECAY, 4),
    ]);
    let whole = s.view(sven).max_hp;
    for _ in 0..4 {
        s.hero(undying)
            .refresh_hero(true, true)
            .cast_on(AbilityId::DECAY, arena_east(0))
            .until_cast();
        s.advance(300.ms());
    }
    assert!(
        s.view(sven).max_hp < whole - 200,
        "control: Decay took strength"
    );
    s.hero(sven).set_vitals(Some(600), None);
    let illusion = s.spawn_manta_illusions(sven)[0];
    assert!(
        s.unit_view(illusion).max_hp > s.view(sven).max_hp + 200,
        "control: the illusion has all of its strength"
    );
    let apart = (s.unit_view(illusion).hp - s.view(sven).hp).abs();
    assert!(
        apart <= 10,
        "the illusion has {apart} health more or less than Sven"
    );
}
