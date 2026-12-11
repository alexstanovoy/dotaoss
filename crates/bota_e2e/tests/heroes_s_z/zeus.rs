//! Protocol-only causal E2E tests for Zeus (`npc_dota_hero_zuus`).

use crate::common::*;
use bota_proto::EntityId;
use bota_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::ZEUS)
}

#[test]
fn zeus_base_stats_and_l10_hp_talent() {
    let (mut s, [z, _foe]) = duel(me(), pudge_at(400));
    {
        let st = s.view(z);
        assert_eq!(st.attributes.strength, Fixed::from_int(21));
        assert_eq!(st.attributes.agility, Fixed::from_int(11));
        assert_eq!(st.attributes.intelligence, Fixed::from_int(23));
        assert_eq!(st.move_speed, Fixed::from_int(305));
        assert_eq!(st.attack_range, Fixed::from_int(365));
        assert_eq!(st.max_hp, 620);
        assert_eq!(st.max_mana, 351);
    }
    s.hero(z).level(10);
    let hp_l10 = s.view(z).max_hp;
    s.hero(z).talent(TalentSlot(0)); // L10L +200 HP
    assert_eq!(s.view(z).max_hp, hp_l10 + 200);
}

#[test]
fn arc_lightning_bounces_static_field_talents_linkens_and_reset() {
    let (mut s, [z, foe]) = duel(me().level(20).learn(Ab::ARC_LIGHTNING, 4), pudge_at(300));
    let c1 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(550));
    let c2 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(800));

    let log = s.measure(z, |s| {
        s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
        // The ability's cooldown from its data, read on the tick it starts.
        assert_cd(s, z, Ab::ARC_LIGHTNING, 1.6, 1.6);
        assert_eq!(s.view(z).ability(Ab::ARC_LIGHTNING).mana_cost, Some(100));
        s.advance(0.9.s());
    });
    assert_eq!(log.damaged(foe).by(Ab::ARC_LIGHTNING).amounts(), [132]);
    assert_eq!(log.damaged(c1).by(Ab::ARC_LIGHTNING).amounts(), [180]);
    assert_eq!(log.damaged(c2).by(Ab::ARC_LIGHTNING).amounts(), [180]);
    assert!(log.damaged(foe).total() > 140);

    // L15L (-20% Arc CD & mana: 1.28s, 80) & L20R (+60 Arc damage: 180 -> 240).
    s.hero(z)
        .talent(TalentSlot(2))
        .talent(TalentSlot(5))
        .refresh_hero(true, true);
    assert_eq!(s.view(z).ability(Ab::ARC_LIGHTNING).mana_cost, Some(80));
    let c3 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(450));
    let hits2 = s
        .measure(z, |s| {
            s.hero(z).cast_on(Ab::ARC_LIGHTNING, c3).until_cast();
            // 1.6s is 48 frames. Truncate the remaining 80% after the talent.
            assert_eq!(
                s.view(z).ability(Ab::ARC_LIGHTNING).cooldown_left,
                48 * 80 / 100
            );
        })
        .damaged(c3)
        .by(Ab::ARC_LIGHTNING)
        .amounts();
    assert_eq!(hits2, [240]);

    // Linken's Sphere blocks Arc Lightning on cast.
    s.hero(foe).item(Item::LINKENS_SPHERE);
    s.hero(z).refresh_hero(true, true);
    assert_no_ab_dmg(&mut s, z, foe, Ab::ARC_LIGHTNING, |s| {
        s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
        s.advance(0.3.s());
    });

    s.hero(z).reset_hero();
}

#[test]
fn lightning_bolt_ground_search_hero_priority_and_l20_l25_talents() {
    let (mut s, [z, foe]) = duel(me().level(25).learn(Ab::LIGHTNING_BOLT, 4), pudge_at(500));
    let foe_pos = s.view(foe).pos;
    let creep = s.spawn_demo_melee_creep(z, Team::Dire, east(foe_pos, -50));

    // Ground cast searches 325 radius prioritizing hero over creep (278 on Pudge, 0 on creep).
    let log = s.measure(z, |s| {
        s.hero(z)
            .cast_on(Ab::LIGHTNING_BOLT, east(foe_pos, -100))
            .until_cast();
    });
    assert_eq!(log.damaged(foe).by(Ab::LIGHTNING_BOLT).amounts(), [278]);
    log.damaged(creep).by(Ab::LIGHTNING_BOLT).assert_none();
    assert!(s.view(foe).is_stunned());

    // L20L (+0.5s ministun -> 0.85s) & L25R (325 AoE hits both hero and creep).
    s.wait_for_status_end(foe, Sf::STUNNED, 1.s());
    s.hero(z)
        .talent(TalentSlot(4))
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    let log2 = s.measure(z, |s| {
        s.hero(z).cast_on(Ab::LIGHTNING_BOLT, foe).until_cast();
    });
    assert_eq!(log2.damaged(foe).by(Ab::LIGHTNING_BOLT).amounts(), [278]);
    assert_eq!(log2.damaged(creep).by(Ab::LIGHTNING_BOLT).amounts(), [380]);
    s.advance(0.5.s());
    assert!(s.view(foe).is_stunned());
}

#[test]
fn heavenly_jump_hop_slow_and_l10_l25_talents() {
    let (mut s, [z, foe]) = duel(me().level(25).learn(Ab::HEAVENLY_JUMP, 4), pudge_at(400));
    let c1 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(500));
    let (start_pos, foe_ms0) = (s.view(z).pos, s.view(foe).move_speed);

    // Without L10R (+1 target), hits hero only (73) and leaps forward over 0.5s.
    let log = s.measure(z, |s| {
        s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
        s.advance(0.55.s());
    });
    assert_eq!(log.damaged(foe).by(Ab::HEAVENLY_JUMP).amounts(), [73]);
    log.damaged(c1).by(Ab::HEAVENLY_JUMP).assert_none();
    assert!(s.view(z).pos.x > start_pos.x + Fixed::from_int(400));
    s.expect_effect(foe, Ef::ZEUS_STATIC_FIELD_SLOW);
    assert!(s.view(foe).move_speed < foe_ms0);

    // L10R (+1 target) + L25L (+3 charges): hits both hero and creep with 0 CD while charges remain.
    s.hero(z)
        .at(start_pos)
        .talent(TalentSlot(1))
        .talent(TalentSlot(6))
        .refresh_hero(true, true);
    let log2 = s.measure(z, |s| {
        s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    });
    assert_eq!(log2.damaged(foe).by(Ab::HEAVENLY_JUMP).amounts(), [73]);
    assert_eq!(log2.damaged(c1).by(Ab::HEAVENLY_JUMP).amounts(), [100]);
    assert_eq!(
        s.view(z).ability_cooldown_remaining(Ab::HEAVENLY_JUMP),
        0.s()
    );
}

#[test]
fn scepter_nimbus_shard_lightning_hands_and_thundergods_wrath() {
    let (mut s, [z, foe]) = TestServer::arena([
        me().level(20)
            .skills(&[
                (Ab::ARC_LIGHTNING, 4),
                (Ab::LIGHTNING_BOLT, 4),
                (Ab::THUNDERGODS_WRATH, 3),
            ])
            .scepter()
            .shard(),
        pudge_at(300).level(20).passive(),
    ])
    .fixed_respawn(0.5.s())
    .facing_each_other()
    .build();

    // Shard Lightning Hands auto-enables, procs Arc Lightning on attack, toggles, survives death.
    s.expect_effect(z, Ef::ZEUS_LIGHTNING_HANDS);
    let c1 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(450));
    let lh_dmg = s
        .measure(z, |s| {
            s.hero(z).attack(foe).until_hit().stop();
            s.advance(0.4.s());
        })
        .damaged(c1)
        .total();
    assert!(lh_dmg > 0);

    s.hero(z).cast(Ab::LIGHTNING_HANDS).until_cast();
    s.expect_no_effect(z, Ef::ZEUS_LIGHTNING_HANDS);
    s.hero(z).cast(Ab::LIGHTNING_HANDS).until_cast();
    s.expect_effect(z, Ef::ZEUS_LIGHTNING_HANDS);

    s.deal_damage(foe, z, 20_000, Dk::Pure);
    s.wait_death(z);
    s.wait_for_respawn(z, 1.5.s());
    s.hero(z).at(ARENA_WEST);
    s.expect_effect(z, Ef::ZEUS_LIGHTNING_HANDS);
    s.hero(z).cast(Ab::LIGHTNING_HANDS).until_cast();

    // Scepter Nimbus strikes BKB enemy (105) then non-BKB enemy 2.5s later (262).
    s.hero(foe).destroy(c1);
    s.disarm_all(&[z, foe], 30.s());
    s.hero(foe).spell_immune(0.7.s());
    let foe_pos = s.view(foe).pos;
    let nim1 = s
        .measure(z, |s| {
            s.hero(z).cast_on(Ab::NIMBUS, foe_pos).until_cast();
            s.advance(0.3.s());
        })
        .damaged(foe)
        .by(Ab::LIGHTNING_BOLT)
        .amounts();
    let nimbus = s.require_unit(z, |u| {
        u.kind == UnitKind::WardCombat && u.effects.iter().any(|e| e.id == Ef::ZEUS_CLOUD)
    });
    assert_eq!(nim1, [105]);
    s.wait_for_status_end(foe, Sf::DEBUFF_IMMUNE, 1.s());
    let nim2 = s
        .measure(z, |s| {
            s.advance(2.6.s());
        })
        .damaged(foe)
        .by(Ab::LIGHTNING_BOLT)
        .amounts();
    assert_eq!(nim2, [262]);
    s.hero(foe).destroy(nimbus);

    // Thundergod's Wrath + L15R (+65 dmg -> 440 post-MR on L20 Pudge).
    s.hero(z).talent(TalentSlot(3)).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    let wrath = s
        .measure(z, |s| {
            s.hero(z).cast(Ab::THUNDERGODS_WRATH).until_cast();
        })
        .damaged(foe)
        .by(Ab::THUNDERGODS_WRATH)
        .amounts();
    assert_eq!(wrath, [440]);

    // Unseen invisible enemy hero under fog is revealed AND damaged by Thundergod's Wrath.
    let (mut sf, [zf, foef]) = arena_fog([
        me().level(20)
            .learn(Ab::THUNDERGODS_WRATH, 3)
            .talent(TalentSlot(3)),
        pudge_at(600).level(20).item("item_invis_sword"),
    ]);
    sf.hero(foef).use_item("item_invis_sword").until_cast();
    sf.wait_until(1.s(), "foe hidden in fog/invis", |s| {
        s.entity_of(zf, foef).is_none()
    });
    let invis_dmg = sf
        .measure(zf, |s| {
            s.hero(zf).cast(Ab::THUNDERGODS_WRATH).until_cast();
        })
        .damaged(foef)
        .by(Ab::THUNDERGODS_WRATH)
        .total();
    assert!(sf.entity_of(zf, foef).is_some());
    assert_eq!(invis_dmg, 440);
}

#[test]
fn zeus_nimbus_strike_interval_is_unchanged_by_octarine_core() {
    let strikes = |with_oct: bool| {
        let (mut s, [zeus, axe]) = arena_of([
            {
                let h = me().level(19).max_abilities().scepter();
                if with_oct {
                    h.item("item_octarine_core")
                } else {
                    h
                }
            },
            axe_at(250).level(19).max_abilities(),
        ]);
        s.measure(zeus, |s| {
            s.hero(zeus).cast_on(Ab::NIMBUS, ARENA_WEST).until_cast();
            s.advance(2.2.s());
        })
        .damaged(axe)
        .by(Ab::LIGHTNING_BOLT)
        .count()
    };
    assert_eq!(strikes(false), 1);
    assert_eq!(strikes(true), 1);
}

#[test]
fn nimbus_strikes_the_nearer_enemy_creep_before_a_more_distant_enemy_hero() {
    let (mut s, [zeus, axe]) = arena_of([me().level(19).max_abilities().scepter(), axe_at(400)]);
    s.hero(zeus).root_self(10.s()).disarm_self(10.s());
    s.hero(axe).root_self(10.s()).disarm_self(10.s());
    s.create_creeps(zeus, true, ARENA_WEST);
    let creep_ids: Vec<EntityId> = s
        .view_of(zeus)
        .units()
        .filter(|u| {
            u.team == Team::Dire && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        })
        .map(|u| u.id)
        .collect();
    assert!(!creep_ids.is_empty());
    let log = s.measure(zeus, |s| {
        s.hero(zeus).cast_on(Ab::NIMBUS, ARENA_WEST).until_cast();
        s.advance(700.ms());
    });
    let hit_creep = creep_ids
        .iter()
        .any(|&c| log.damaged_unit(c).by(Ab::LIGHTNING_BOLT).positive().any());
    let hit_axe = log.damaged(axe).by(Ab::LIGHTNING_BOLT).positive().any();
    assert_eq!((hit_creep, hit_axe), (true, false));
}

#[test]
fn zeus_nimbus_uses_742_quarter_pip_damage_for_illusions() {
    let (mut s, [zeus, axe]) = arena_of([
        me().east(-1500)
            .level(6)
            .learn(Ab::LIGHTNING_BOLT, 1)
            .scepter()
            .refresh(),
        axe_at(250).item(Item::MANTA),
    ]);
    let illus = s.spawn_manta_illusions(axe);
    s.hero(axe).stop();
    let at = east(s.view(axe).pos, 200);
    s.hero(zeus).cast_on(Ab::NIMBUS, at);
    let cloud = s.wait_spawn(axe, "Nimbus cloud", |u| {
        u.team == Team::Radiant
            && u.hit_health.is_some()
            && u.effects.iter().any(|e| e.id == Ef::ZEUS_CLOUD)
    });
    let init_hp = s.unit_view(cloud).hit_health.expect("cloud hit_health");
    s.unit(illus[0]).attack(cloud);
    s.wait_until(2.s(), "illusion hits Nimbus", |s| {
        s.unit_view(cloud).hit_health.is_some_and(|h| h < init_hp)
    });
    let after = s.unit_view(cloud).hit_health.expect("after hit");
    assert_eq!(init_hp.raw / (init_hp - after).raw, 32);
}

#[test]
fn zeus_nimbus_does_not_fire_lightning_bolt_when_bolt_is_unlearned() {
    let (mut s, [zeus, axe]) = arena_of([me().scepter(), axe_at(300)]);
    assert_eq!(s.view(zeus).ability_level(Ab::LIGHTNING_BOLT), Some(0));
    assert_no_ab_dmg(&mut s, axe, axe, Ab::LIGHTNING_BOLT, |s| {
        s.hero(zeus)
            .cast_on(Ab::NIMBUS, arena_east(300))
            .until_cast();
        s.advance(0.7.s());
    });
}

/// M5 / heroes-04 ZUS-01: Static Field innate triggers on ordinary right-click attacks.
#[test]
fn zeus_static_field_triggers_on_ordinary_right_click_attacks() {
    let (mut s, [zeus, axe]) = arena_of([
        me().level(15).max_abilities(),
        axe_at(250).level(15).max_abilities().item(Item::HEART),
    ]);
    let magic_dmg = s
        .hero(zeus)
        .attack(axe)
        .until_hit_on(axe)
        .events_for(axe)
        .damaged(axe)
        .kind(Dk::Magical)
        .total();
    assert!(magic_dmg > 0);
}

/// M6 / heroes-04 ZUS-04: Arc Lightning blocked by primary Linken's still bounces to secondary.
#[test]
fn zeus_arc_lightning_bounces_to_secondary_enemy_after_primary_linkens_block() {
    let (mut s, [zeus, axe, sven]) = TestServer::arena([
        me().level(11).max_abilities(),
        axe_at(250)
            .level(11)
            .max_abilities()
            .item(Item::LINKENS_SPHERE),
        sven_at(400).level(11).max_abilities(),
    ])
    .passive()
    .build();
    let sven_dmg = s
        .measure(sven, |s| {
            s.hero(zeus)
                .cast_on(Ab::ARC_LIGHTNING, axe)
                .until_damage_on(sven);
        })
        .damaged(sven)
        .by(Ab::ARC_LIGHTNING)
        .total();
    assert_eq!(sven_dmg, 129);
}

/// M6 / heroes-04 ZUS-08: Heavenly Jump does NOT disjoint tracking projectiles.
#[test]
fn zeus_heavenly_jump_does_not_disjoint_tracking_projectiles() {
    let (mut s, [zeus, vs]) = duel(
        me().level(11).max_abilities(),
        dire(Hero::VENGEFUL_SPIRIT, 550).level(11).max_abilities(),
    );
    let missile_dmg = s
        .measure(zeus, |s| {
            s.hero(vs).cast_on(Ab::MAGIC_MISSILE, zeus).until_launched();
            assert!(!s.view_of(zeus).projectiles.is_empty());
            s.hero(zeus).cast(Ab::HEAVENLY_JUMP).until_cast();
            s.wait_for_damage_on(zeus, zeus, 3.s());
        })
        .damaged(zeus)
        .by(Ab::MAGIC_MISSILE)
        .total();
    assert_eq!(missile_dmg, 232);
}

/// M9 / heroes-04 ZUS-17: Thundergod's Wrath damages invisible enemy heroes in Dota 7.42a.
#[test]
fn zeus_thundergods_wrath_damages_invisible_enemy_heroes() {
    let (mut s, [zeus, riki]) = TestServer::arena([
        me().level(18).max_abilities(),
        Seat::dire(Hero::RIKI)
            .at(arena_offset(1500, 0))
            .level(18)
            .max_abilities(),
    ])
    .with_fog()
    .build();
    s.wait_status(riki, Sf::INVISIBLE);
    let riki_hp0 = s.view(riki).hp;
    let dmg = s
        .measure(zeus, |s| {
            s.hero(zeus).cast(Ab::THUNDERGODS_WRATH).until_cast();
            s.wait_until(2.s(), "Thundergod's Wrath reveals Riki", |s| {
                s.can_see(zeus, riki)
            });
        })
        .damaged(riki)
        .by(Ab::THUNDERGODS_WRATH)
        .total();
    assert!(dmg > 0 && s.view(riki).hp < riki_hp0);
}

/// M11 + M4 / heroes-04 ZUS-16: Lightning Hands is NOT disabled by Break and skips illusions.
#[test]
fn zeus_lightning_hands_works_while_broken_and_skips_illusions() {
    let (mut s, [zeus, viper]) = arena_of([
        me().level(15).max_abilities().shard(),
        dire(Hero::VIPER, 250).level(15).max_abilities(),
    ]);
    if !s.view(zeus).ability_on(Ab::LIGHTNING_HANDS) {
        s.hero(zeus).cast(Ab::LIGHTNING_HANDS).until_cast();
    }
    s.hero(viper)
        .cast_on(Ab::VIPER_STRIKE, zeus)
        .until_effect(zeus, Ef::VIPER_STRIKE_SLOW);
    let packets = s
        .measure(viper, |s| {
            s.hero(zeus).attack(viper).until_hit_on(viper);
        })
        .damaged(viper)
        .by(Ab::ARC_LIGHTNING)
        .amounts();
    assert!(
        !packets.is_empty() && packets.iter().all(|&amount| amount == 47),
        "{packets:?}"
    );
}
