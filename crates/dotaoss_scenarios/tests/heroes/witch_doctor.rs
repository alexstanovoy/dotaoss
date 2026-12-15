//! Protocol-only causal E2E tests for Witch Doctor (`npc_dota_hero_witch_doctor`).

use dotaoss_core::Talent;
use dotaoss_proto::{EntityId, EventKind, ItemSlot, Order, Target};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::WITCH_DOCTOR)
}

#[test]
fn witch_doctor_base_stats_l10_hp_and_grisgris_lifecycle() {
    let (mut s, [wd, foe]) = TestServer::arena([me(), pudge_at(400)])
        .fixed_respawn(2.s())
        .facing_each_other()
        .build();
    assert_eq!(s.view(wd).neutral.map(|n| n.artifact), Some(Item::GRISGRIS));

    // L10 HP talent (+175).
    s.hero(wd).level(10);
    let hp_l10 = s.view(wd).max_hp;
    s.hero(wd).talent(Talent::Hp175);
    assert_eq!(s.view(wd).max_hp, hp_l10 + 175);

    // Gris-Gris cannot be dropped, sold, or moved to backpack.
    for bad in [
        Order::Put {
            slot: ItemSlot::NEUTRAL,
            target: Target::Pos(ARENA_WEST),
        },
        Order::Sell {
            slot: ItemSlot::NEUTRAL,
        },
        Order::Swap {
            from: ItemSlot::NEUTRAL,
            to: ItemSlot(6),
        },
    ] {
        s.hero(wd).try_order(bad).allow_rejected();
        assert_eq!(s.view(wd).neutral.map(|n| n.artifact), Some(Item::GRISGRIS));
    }

    // +1 gold every 3s (9s -> +3 gold) and captures 100% of unreliable death gold loss.
    let start_stacks = s.view(wd).effect_stacks(Ef::GRISGRIS_COUNTER).unwrap_or(0);
    s.advance(9.s());
    assert_eq!(
        s.view(wd).effect_stacks(Ef::GRISGRIS_COUNTER).unwrap_or(0),
        start_stacks + 3
    );

    s.hero(wd).set_gold(1000);
    let gold0 = s.player(wd).gold();
    let stacks0 = s.view(wd).effect_stacks(Ef::GRISGRIS_COUNTER).unwrap_or(0);
    s.deal_damage(foe, wd, 20_000, Dk::Pure);
    s.wait_death(wd);
    let lost = (gold0 - s.player(wd).gold()).max(0) as u32;
    assert!(lost > 0);

    s.wait_for_respawn(wd, 3.s());
    let stored = s.view(wd).effect_stacks(Ef::GRISGRIS_COUNTER).unwrap_or(0);
    assert!(stored >= stacks0 + lost);

    // Consuming Gris-Gris grants all accumulated gold and removes it from neutral slot.
    let gold_before_use = s.player(wd).gold();
    s.hero(wd).use_item(Item::GRISGRIS).until_cast();
    assert_eq!(s.player(wd).gold(), gold_before_use + (stored as i32));
    assert!(s.view(wd).neutral.is_none());
}

#[test]
fn paralyzing_cask_bounces_escalate_across_two_targets() {
    let (mut s, [wd, foe1, foe2]) = arena_passive([
        me().level(1).learn(Ab::PARALYZING_CASK, 1),
        pudge_at(300),
        pudge_at(500),
    ]);
    let log = s.measure(wd, |s| {
        s.hero(wd).cast_on(Ab::PARALYZING_CASK, foe1).until_cast();
        s.advance(2.5.s());
    });
    let dmg1 = log.damaged(foe1).by(Ab::PARALYZING_CASK).total();
    let dmg2 = log.damaged(foe2).by(Ab::PARALYZING_CASK).total();
    assert!(
        dmg2 > dmg1 && dmg1 > 80 && dmg2 > 110,
        "foe1={dmg1}, foe2={dmg2}"
    );
}

#[test]
fn paralyzing_cask_non_disjointable_lone_hit_and_l15_cd() {
    let (mut s, [wd, foe]) = duel(
        me().level(15)
            .learn(Ab::PARALYZING_CASK, 1)
            .talent(Talent::ParalyzingCaskCooldown),
        pudge_at(550).item(Item::BLINK_DAGGER),
    );
    let away = arena_east(1200);
    s.hero(foe).face_toward(away);
    let lone_dmg = s
        .measure(wd, |s| {
            s.hero(wd).cast_on(Ab::PARALYZING_CASK, foe).until_cast();
            assert_eq!(
                s.view(wd).ability_cooldown_remaining(Ab::PARALYZING_CASK),
                17.0.s()
            );
            s.hero(foe)
                .use_item_on(Item::BLINK_DAGGER, away)
                .until_cast();
            s.wait_for_no_projectiles(wd, 2.5.s());
        })
        .damaged(foe)
        .by(Ab::PARALYZING_CASK)
        .total();
    // Level 1 Cask hits once for 55 magical.
    assert_eq!(
        lone_dmg,
        (55 * (10000 - s.view(foe).magic_resist_bp()) + 9999) / 10000
    );
}

#[test]
fn paralyzing_cask_l25_extra_bounces_deal_over_900() {
    let (mut s, [wd, f1, f2]) = TestServer::arena([
        me().level(25)
            .learn(Ab::PARALYZING_CASK, 1)
            .talent(Talent::ParalyzingCaskBounces),
        pudge_at(300).level(25),
        pudge_at(450).level(25),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .passive()
    .build();
    let log = s.measure(wd, |s| {
        s.hero(wd).cast_on(Ab::PARALYZING_CASK, f1).until_cast();
        s.advance(4.5.s());
    });
    let total = log.damaged(f1).by(Ab::PARALYZING_CASK).total()
        + log.damaged(f2).by(Ab::PARALYZING_CASK).total();
    assert!(total > 900, "total={total}");
}

#[test]
fn voodoo_restoration_heals_talents_linger_channel_and_soul_ring() {
    let (mut s, [wd, _foe, ally]) = arena_passive([
        me().level(20)
            .skills(&[(Ab::VOODOO_RESTORATION, 4), (Ab::DEATH_WARD, 1)]),
        pudge_at(600),
        Seat::rad(Hero::PUDGE).east(200).pools(30, 100),
    ]);
    let mp0 = s.view(wd).mana;
    let mut ally_hp0 = 0;
    let heal_amounts = s
        .measure(wd, |s| {
            s.hero(wd).cast(Ab::VOODOO_RESTORATION).until_cast();
            assert!(s.view(wd).ability(Ab::VOODOO_RESTORATION).on);
            assert!((mp0 - s.view(wd).mana) >= 24);
            ally_hp0 = s.view(ally).hp;
            s.advance(1.s());
        })
        .heals()
        .on(ally)
        .by_source(wd)
        .by(Ab::VOODOO_RESTORATION)
        .amounts();
    assert!(s.view(ally).hp - ally_hp0 >= 45);
    assert!(heal_amounts.contains(&16));

    // Toggle OFF during Death Ward channel does NOT cancel Death Ward, and aura lingers 0.5s.
    s.hero(wd)
        .cast_on(Ab::DEATH_WARD, arena_east(150))
        .until_cast();
    assert!(s.view(wd).is_channeling());
    s.hero(wd).cast(Ab::VOODOO_RESTORATION).until_cast();
    assert!(s.view(wd).is_channeling());
    s.expect_effect(ally, Ef::VOODOO_RESTORATION_HEAL);
    s.wait_for_effect_end(ally, Ef::VOODOO_RESTORATION_HEAL, 0.8.s());
    assert!(!s.view(wd).ability(Ab::VOODOO_RESTORATION).on);

    // L10L -25% mana upkeep lowers drain; auto-toggles OFF on 0 mana.
    s.hero(wd)
        .stop()
        .talent(Talent::VoodooRestorationMana)
        .talent(Talent::VoodooRestorationMaxHpHeal)
        .cast(Ab::VOODOO_RESTORATION)
        .until_cast();
    let mp_pre = s.view(wd).mana;
    s.advance(1.s());
    assert!((mp_pre - s.view(wd).mana) < 15);
    s.hero(wd).set_pools(100, 0);
    s.wait_until(1.5.s(), "Voodoo auto-toggles off on 0 mana", |s| {
        !s.view(wd).ability(Ab::VOODOO_RESTORATION).on
    });

    // Soul Ring temporary mana is spent first by Voodoo Restoration upkeep.
    s.hero(wd)
        .refresh_hero(true, true)
        .item("item_soul_ring")
        .use_item("item_soul_ring")
        .until_cast();
    let mp_after_sr = s.view(wd).mana;
    s.hero(wd).cast(Ab::VOODOO_RESTORATION).until_cast();
    s.advance(3.s());
    assert!(s.view(wd).mana < mp_after_sr);
}

#[test]
fn voodoo_restoration_cannot_heal_through_ice_blast() {
    let (mut s, [wd, aa]) = duel(
        me().level(7).learn(Ab::VOODOO_RESTORATION, 4),
        dire(Hero::ANCIENT_APPARITION, 800)
            .level(6)
            .learn(Ab::ICE_BLAST, 1),
    );
    let pos = s.view(wd).pos;
    s.hero(aa).cast_on(Ab::ICE_BLAST, pos).until_cast();
    s.advance(0.3.s());
    s.hero(aa)
        .cast(Ab::ICE_BLAST_RELEASE)
        .until_effect(wd, Ef::ICE_BLAST);
    s.hero(wd).set_pools(45, 100);
    let hp_frozen = s.view(wd).hp;
    s.hero(wd).cast(Ab::VOODOO_RESTORATION).until_cast();
    s.advance(1.s());
    assert!(s.view(wd).hp <= hp_frozen);
}

#[test]
fn voodoo_restoration_edda_rank5_upkeep_drains_extra_mana() {
    let drained = |edda_on: Ab| {
        let (mut s, [wd, _ww, _foe]) = TestServer::arena([
            me().level(10).skills(&[
                (Ab::VOODOO_RESTORATION, 4),
                (Ab::MALEDICT, 4),
                (Ab::DEATH_WARD, 1),
            ]),
            Seat::rad(Hero::WINTER_WYVERN).east(-200),
            pudge_at(3000),
        ])
        .at_game_time(600)
        .facing_each_other()
        .build();
        s.hero(wd)
            .item(Item::ELDWURMS_EDDA)
            .consume_edda(edda_on)
            .cast(Ab::VOODOO_RESTORATION)
            .until_cast();
        let before = s.view(wd).mana;
        s.advance(10.s());
        before - s.view(wd).mana
    };
    let diff = drained(Ab::VOODOO_RESTORATION) - drained(Ab::MALEDICT);
    assert_eq!(diff, 15);
}

#[test]
fn kez_companion_mirrored_rank_follows_eldwurms_edda() {
    let (mut s, [kez, _ww, _foe]) = TestServer::arena([
        Seat::rad(Hero::KEZ).level(12).learn(Ab::GRAPPLING_CLAW, 4),
        Seat::rad(Hero::WINTER_WYVERN).east(-200),
        pudge_at(900),
    ])
    .at_game_time(600)
    .facing_each_other()
    .build();
    s.hero(kez)
        .item(Item::ELDWURMS_EDDA)
        .consume_edda(Ab::GRAPPLING_CLAW);
    assert_eq!(s.view(kez).ability_level(Ab::GRAPPLING_CLAW), Some(5));
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    assert_eq!(s.view(kez).ability_level(Ab::TALON_TOSS), Some(5));
}

#[test]
fn maledict_dot_tick_schedule_lost_hp_bursts_undispellable_and_talents() {
    let (mut s, [wd, foe, foe2]) = TestServer::arena([
        me().level(20)
            .learn(Ab::MALEDICT, 4)
            .talent(Talent::MaledictDuration)
            .talent(Talent::MaledictSpread),
        pudge_at(300),
        pudge_at(800),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .passive()
    .build();

    let foe_pos = s.view(foe).pos;
    s.hero(wd).cast_on(Ab::MALEDICT, foe_pos).until_cast();
    s.expect_effect(foe, Ef::MALEDICT);

    // Undispellable even by Strong Dispel.
    s.dispel(foe, true, false);
    s.expect_effect(foe, Ef::MALEDICT);

    // Drop foe HP by 300 before first 4s burst -> heavy burst + L20 projectile damages foe2.
    s.hero(wd).damage_on(foe, 300, Dk::Pure);
    let burst_log = s.measure(wd, |s| {
        s.advance(4.5.s());
    });
    assert!(burst_log.damaged(foe).by(Ab::MALEDICT).total() > 130);
    assert!(burst_log.damaged(foe2).by(Ab::MALEDICT).total() > 0);
    s.expect_no_effect(foe2, Ef::MALEDICT);

    // L15R +4s talent keeps Maledict active past 12s (total 16s).
    s.advance(8.s());
    s.expect_effect(foe, Ef::MALEDICT);

    // Exact DoT tick counts: 25 ticks in 12s base, 33 ticks in 16s with L15R.
    for (with_talent, expected) in [(false, 25usize), (true, 33usize)] {
        let (mut st, [wdt, foet]) = TestServer::arena([
            {
                let h = me().level(20).learn(Ab::MALEDICT, 4);
                if with_talent {
                    h.talent(Talent::MaledictDuration)
                } else {
                    h
                }
            },
            pudge_at(300).level(20).item("item_heart"),
        ])
        .immortal_heroes(true)
        .facing_each_other()
        .passive()
        .build();
        let p = st.view(foet).pos;
        let dur_secs = if with_talent { 17 } else { 13 };
        let hits = st
            .measure(wdt, |s| {
                s.hero(wdt).cast_on(Ab::MALEDICT, p).until_cast();
                for _ in 0..dur_secs {
                    s.hero(foet).refresh_hero(false, true);
                    s.advance(1.s());
                }
            })
            .damaged(foet)
            .by(Ab::MALEDICT)
            .amounts()
            .len();
        assert!(
            hits >= expected,
            "with_talent={with_talent}: {hits} < {expected}"
        );
    }
}

#[test]
fn death_ward_pure_bkb_true_strike_scepter_bounce_no_lifesteal_kill_credit_and_switcheroo() {
    let (mut s, [wd, foe1, foe2]) = arena_passive([
        me().level(25)
            .learn(Ab::DEATH_WARD, 3)
            .talent(Talent::DeathWardDamage)
            .scepter()
            .item(Item::VOODOO_MASK)
            .item(Item::MORBID_MASK)
            .item("item_tranquil_boots"),
        pudge_at(300).item(Item::BUTTERFLY),
        pudge_at(550),
    ]);
    s.activate_bkb(foe1);
    s.hero(wd).set_pools(25, 100);
    let gold0 = s.player(wd).gold();

    let log = s.measure(wd, |s| {
        s.hero(wd)
            .cast_on(Ab::DEATH_WARD, arena_east(150))
            .until_cast();
        s.advance(2.s());
    });
    assert!(log.damaged(foe1).total() > 300);
    assert!(log.damaged(foe2).total() > 200);
    log.heals().on(wd).assert_none();
    assert_eq!(s.view(wd).item_cooldown("item_tranquil_boots"), 0.s());
    if !s.is_alive(foe1) {
        assert!(s.player(wd).kills >= 1 && s.player(wd).gold() > gold0);
    }

    // Interrupting channel stops Death Ward immediately.
    s.hero(wd).stop();
    assert_no_dmg(&mut s, wd, foe2, |s| {
        s.advance(1.s());
    });

    // Voodoo Switcheroo requires Shard AND learned Death Ward (level >= 1), turns invuln, fires.
    let (mut sw, [wdw, foew]) = duel(me(), pudge_at(300));
    assert_eq!(
        sw.view(wdw)
            .ability_level(Ab::VOODOO_SWITCHEROO)
            .unwrap_or(0),
        0
    );
    sw.hero(wdw).shard().refresh_hero(true, true);
    assert_eq!(sw.view(wdw).ability_level(Ab::DEATH_WARD), Some(0));
    assert_no_dmg(&mut sw, foew, foew, |s| {
        s.hero(wdw).try_cast(Ab::VOODOO_SWITCHEROO).allow_rejected();
        s.advance(2.5.s());
    });
    sw.expect_no_effect(wdw, Ef::VOODOO_SWITCHEROO);

    sw.hero(wdw)
        .level(6)
        .learn(Ab::DEATH_WARD, 1)
        .refresh_hero(true, true);
    let sw_dmg = sw
        .measure(wdw, |s| {
            s.hero(wdw).cast(Ab::VOODOO_SWITCHEROO).until_cast();
            s.expect_effect(wdw, Ef::VOODOO_SWITCHEROO);
            assert!(s.view(wdw).is_invulnerable());
            s.wait_for_effect_end(wdw, Ef::VOODOO_SWITCHEROO, 3.5.s());
        })
        .damaged(foew)
        .total();
    assert!(sw_dmg >= 240, "sw_dmg={sw_dmg}");
}

#[test]
fn witch_doctor_l20_maledict_spread_talent_hits_nearby_enemy() {
    let (mut s, [wd, axe, sven]) = arena_of([
        me().level(20)
            .max_abilities()
            .talent(Talent::MaledictSpread),
        axe_at(250)
            .level(21)
            .max_abilities()
            .item("item_vitality_booster"),
        Seat::dire(Hero::SVEN).at(arena_offset(740, 0)),
    ]);
    let center = s.view(axe).pos;
    s.hero(wd)
        .cast_on(Ab::MALEDICT, center)
        .until_effect(axe, Ef::MALEDICT);
    s.expect_no_effect(sven, Ef::MALEDICT);
    s.hero(axe).damage(190, Dk::Pure);
    let log = s.measure(wd, |s| {
        s.advance(4.8.s());
    });
    log.damaged(axe).by(Ab::MALEDICT).assert_any();
    log.damaged(sven).by(Ab::MALEDICT).assert_any();
    assert!(s.view(axe).hp > 0);
}

#[test]
fn death_ward_can_be_ordered_to_attack_a_specific_enemy_hero() {
    let (mut s, [wd, axe, sven]) = arena_of([
        me().level(19).max_abilities().refresh(),
        Seat::dire(Hero::AXE).at(ARENA_EAST),
        Seat::dire(Hero::SVEN).at(arena_offset(400, 0)),
    ]);
    let before: Vec<_> = s.view_of(wd).units().map(|u| u.id).collect();
    s.measure(wd, |s| {
        s.hero(wd).cast_on(Ab::DEATH_WARD, ARENA_WEST);
        s.advance(1.s());
    })
    .damaged(axe)
    .by(Ab::DEATH_WARD)
    .assert_any();
    let ward = s.require_unit(wd, |u| u.team == Team::Radiant && !before.contains(&u.id));
    s.measure(wd, |s| {
        s.unit(ward).attack(sven);
        s.advance(1.4.s());
    })
    .damaged(sven)
    .by(Ab::DEATH_WARD)
    .assert_any();
}

#[test]
fn death_ward_scepter_bounces_from_a_hero_to_enemy_lane_creeps() {
    let (mut s, [wd, axe]) = arena_of([me().level(19).max_abilities().scepter(), axe_at(250)]);
    s.hero(wd).root_self(10.s()).disarm_self(10.s());
    s.hero(axe).root_self(10.s()).disarm_self(10.s());
    let spawn = arena_east(370);
    s.create_creeps(wd, true, spawn);
    let creeps: Vec<EntityId> = s
        .view_of(wd)
        .units()
        .filter(|u| {
            u.team == Team::Dire
                && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
                && u.pos.within(spawn, Fixed::from_int(220))
        })
        .map(|u| u.id)
        .collect();
    assert!(!creeps.is_empty());
    let log = s.measure(wd, |s| {
        s.hero(wd).cast_on(Ab::DEATH_WARD, ARENA_WEST).until_cast();
        s.advance(1.4.s());
    });
    log.damaged(axe).by(Ab::DEATH_WARD).positive().assert_any();
    assert!(
        creeps
            .iter()
            .any(|&c| { log.damaged_unit(c).by(Ab::DEATH_WARD).positive().any() })
    );
}

/// S11-13: Scepter Death Ward bounces prioritize heroes over closer enemy creeps.
#[test]
fn witch_doctor_scepter_death_ward_bounces_prioritize_heroes_over_creeps() {
    let (mut s, [wd, axe, lich]) = TestServer::arena([
        me().level(6).scepter().learn(Ab::DEATH_WARD, 1),
        Seat::dire(Hero::AXE).at(arena_offset(400, 0)),
        Seat::dire(Hero::LICH).at(arena_offset(750, 0)),
    ])
    .passive()
    .build();
    s.create_creeps(wd, true, arena_offset(550, 0));
    let creeps: Vec<EntityId> = s
        .view_of(wd)
        .units()
        .filter(|u| u.team == Team::Dire && dotaoss_core::kind_def(u.kind).creep)
        .map(|u| u.id)
        .collect();
    assert!(!creeps.is_empty());
    for cid in creeps {
        let c = s.unit_handle(wd, cid);
        s.hero(wd).control(c, ControlKind::Stun, 10.s());
    }

    let axe_id = s.entity_of(wd, axe).unwrap();
    let lich_id = s.entity_of(wd, lich).unwrap();
    let ward_pos = arena_offset(100, 0);
    let mark = s.checkpoint();
    s.hero(wd)
        .face_toward(ward_pos)
        .cast_on(Ab::DEATH_WARD, ward_pos)
        .until_cast();
    let first_bounce_target = |s: &TestServer| {
        s.events_for(wd)
            .since(mark)
            .raw()
            .iter()
            .find_map(|ev| match ev.kind {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(Ab::DEATH_WARD)),
                    amount,
                    ..
                } if amount > 0 && target != axe_id => Some(target),
                _ => None,
            })
    };
    s.wait_until(2.s(), "Death Ward bounces off Axe", |s| {
        first_bounce_target(s).is_some()
    });
    assert_eq!(first_bounce_target(&s), Some(lich_id));
}

/// S11-14: Witch Doctor L20 Maledict spread talent launches disjointable projectiles dodged by Blink.
#[test]
fn witch_doctor_maledict_spread_talent_is_disjointable() {
    let axe_pos = arena_offset(250, 0);
    let lich_pos = arena_offset(650, 0);
    let (mut s, [wd, axe, lich]) = TestServer::arena([
        me().level(20).learn(Ab::MALEDICT, 1).talent(TalentSlot(5)),
        Seat::dire(Hero::AXE).at(axe_pos),
        Seat::dire(Hero::LICH).at(lich_pos).item("item_blink"),
    ])
    .passive()
    .build();

    let blink_dest = arena_offset(1600, 0);
    s.hero(lich).face_toward(blink_dest).hold();
    let lich_hp0 = s.view(lich).hp;
    s.hero(wd)
        .face_toward(axe_pos)
        .cast_on(Ab::MALEDICT, axe_pos)
        .until_effect(axe, Ef::MALEDICT);
    s.expect_no_effect(lich, Ef::MALEDICT);

    s.hero(wd).damage_on(axe, 400, Dk::Pure);
    let lich_id = s.view(lich).id;
    s.wait_until(5.s(), "Maledict spread projectile launches", |s| {
        s.view_of(lich).projectiles.iter().any(|p| {
            p.target == Some(lich_id) && p.inflictor == Some(Inflictor::Ability(Ab::MALEDICT))
        })
    });
    let disjointable = s
        .view_of(lich)
        .projectiles
        .iter()
        .find(|p| {
            p.target == Some(lich_id) && p.inflictor == Some(Inflictor::Ability(Ab::MALEDICT))
        })
        .unwrap()
        .disjointable;
    s.hero(lich)
        .use_item_on("item_blink", blink_dest)
        .until_cast();
    s.advance(1.s());
    assert!(disjointable && s.view(lich).hp >= lich_hp0);
}

/// M2 / heroes-04 WD-03: Witch Doctor's Maledict must ignore target's Status Resistance.
#[test]
fn witch_doctor_maledict_ignores_status_resistance() {
    let (mut s, [wd, axe]) = duel(
        me().level(11).max_abilities(),
        axe_at(250)
            .level(11)
            .max_abilities()
            .item(Item::SANGE_AND_YASHA),
    );
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(axe).status_resist,
        Fixed::from_ratio(16, 100),
        "Sange & Yasha 16% status resistance"
    );
    let pos = s.view(axe).pos;
    s.hero(wd)
        .cast_on(Ab::MALEDICT, pos)
        .until_effect(axe, Ef::MALEDICT);
    let total = s
        .view(axe)
        .effect_duration(Ef::MALEDICT)
        .or_else(|| s.view(axe).effect_remaining(Ef::MALEDICT))
        .expect("timed Maledict");
    assert!(total >= 11.8.s(), "total={total:?}");
}

#[test]
fn witch_doctor_death_ward_initial_shot_cadence() {
    let (mut s, [wd, cm]) = TestServer::arena([
        Seat::rad(Hero::WITCH_DOCTOR)
            .level(18)
            .learn(Ab::DEATH_WARD, 1)
            .no_auto_attack(),
        Seat::dire(Hero::CRYSTAL_MAIDEN)
            .east(350)
            .level(15)
            .no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let hp_before = s.observe(cm).hp;
    s.hero(wd).cast_on(Ab::DEATH_WARD, arena_east(175));
    // 0.35s cast point + 0.22s initial interval + 0.175s projectile flight -> first hit at ~0.73s;
    // by 1.5s, exactly 4 shots of 60 Pure damage = 240 damage minus regen (~237 HP lost).
    s.advance(1.5.s());
    (hp_before - s.observe(cm).hp).assert_eq(237);
}

/// Toggling Voodoo Restoration on the way does not stop a move order. Stands on terrain that is
/// clear in Dota (the arena's west spot is not: a hero placed there cannot move on the client).
#[test]
fn voodoo_restoration_toggle_does_not_stop_a_walk() {
    let start = Vec2::from_ints(8400, 4384);
    let target = Vec2::from_ints(9300, 4384);
    let (mut s, [wd]) = TestServer::arena([me().at(start).learn(Ab::VOODOO_RESTORATION, 1)])
        .passive()
        .build();
    s.hero(wd).move_to(target);
    s.advance(0.5.s());
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
    s.advance(4.s());
    s.observe(wd).pos.assert_eq(target);
}

/// Dota 7.42a build 6997 starts Voodoo Switcheroo's cooldown even with Death Ward unlearned.
#[test]
fn dotaoss_bug_switcheroo_starts_cooldown_without_death_ward_learned() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [doctor]) =
        TestServer::arena([Seat::rad(HeroId::WITCH_DOCTOR).shard().passive()]).build();
    s.hero(doctor)
        .try_cast(Ab::VOODOO_SWITCHEROO)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(doctor)
        .ability(Ab::VOODOO_SWITCHEROO)
        .cooldown
        .assert_gt(0.s());
}

/// Dota 7.42a build 6997 can bounce Paralyzing Cask to a farther enemy within range.
#[test]
fn dotaoss_bug_paralyzing_cask_can_bounce_beyond_the_nearest_enemy() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [doctor, first, nearest, farther]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(7)
            .learn(Ab::PARALYZING_CASK, 4)
            .passive(),
        Seat::dire(HeroId::AXE).level(18).east(140).passive(),
        Seat::dire(HeroId::SVEN).level(18).east(235).passive(),
        Seat::dire(HeroId::LINA).level(18).east(550).passive(),
    ])
    .build();
    let before = s.checkpoint();
    for _ in 0..2 {
        s.hero(doctor)
            .refresh_hero(true, true)
            .cast_on(Ab::PARALYZING_CASK, first)
            .until_cast();
        s.advance(3.2.s());
    }
    s.observe(first).alive.assert_true();
    s.observe(nearest).alive.assert_true();
    s.observe_damage_since(before, farther).assert_gt(0);
}
