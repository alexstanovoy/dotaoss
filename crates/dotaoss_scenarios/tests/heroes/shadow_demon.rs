//! Shadow Demon (`npc_dota_hero_shadow_demon`) Dota 7.42 behavioral E2E tests.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, EventKind, HeroId, Inflictor, ItemId,
    RejectReason, StatusFlags, Team, UnitKind,
};
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::{HOME, arena, dmg_by, fx, home_at, home_dx, passive_arena, pt};

fn sd_home() -> Seat {
    Seat::rad(HeroId::SHADOW_DEMON).at(HOME)
}

fn pudge_at(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).at(home_dx(dx))
}

#[test]
fn shadow_demon_l1_stats_and_menace_innate_scaling_and_break() {
    let (mut s, [sd, foe]) = arena([sd_home(), pudge_at(400).level(15).no_auto_attack()]);
    let v = s.view(sd);
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence,
            v.attack_damage,
            v.move_speed,
            v.attack_range,
        ),
        (fx(23), fx(18), fx(22), 53, fx(290), fx(500))
    );

    s.hero(sd).item(ItemId::DAGON);
    let dagon = |s: &mut TestServer| {
        s.measure(foe, |s| {
            s.hero(sd).use_item_on(ItemId::DAGON, foe).until_cast();
        })
        .damaged(foe)
        .total()
    };
    let base_dagon = dagon(&mut s);

    let m_atk = s.checkpoint();
    let _ = s.hero(sd).attack(foe);
    s.wait_until(4.s(), "2 attacks apply Menace stacks", |s| {
        s.events_for(foe).since(m_atk).damaged(foe).count() >= 2
            && s.view(foe).has_effect(Ef::SHADOW_DEMON_MENACE)
    });
    s.hero(sd).stop();
    let stacks_before = s
        .view(foe)
        .effect_stacks(Ef::SHADOW_DEMON_MENACE)
        .unwrap_or(0);
    assert!(stacks_before >= 2);
    s.hero(sd).refresh_hero(true, true);
    assert!(dagon(&mut s) > base_dagon);

    // Break prevents new Menace stacks on attacks.
    s.apply_pure_break(sd);
    let m_brk = s.checkpoint();
    let _ = s.hero(sd).attack(foe);
    s.wait_until(2.5.s(), "broken SD lands attack", |s| {
        s.events_for(foe).since(m_brk).damaged(foe).count() >= 1
    });
    s.hero(sd).stop();
    assert_eq!(
        s.view(foe)
            .effect_stacks(Ef::SHADOW_DEMON_MENACE)
            .unwrap_or(0),
        stacks_before
    );
}

#[test]
fn disruption_banishes_hides_and_spawns_two_scaled_illusions_across_ranks() {
    for (level, bonus) in [(1, 15), (2, 30), (3, 45), (4, 60)] {
        let (mut s, [sd, foe]) = TestServer::arena([
            sd_home().level(7).learn(Ab::DISRUPTION, level),
            pudge_at(400).level(1),
        ])
        .with_fog()
        .with_spectator()
        .passive()
        .build();
        let foe_dmg = s.view(foe).attack_damage;
        s.hero(sd).cast_on(Ab::DISRUPTION, foe).until_cast();
        s.expect_effect(foe, Ef::SHADOW_DEMON_DISRUPTION);
        s.expect_status(foe, StatusFlags::INVULNERABLE);
        assert!(!s.can_see(sd, foe));

        s.wait_until(3.5.s(), "Disruption spawns 2 illusions", |s| {
            !s.view(foe).has_effect(Ef::SHADOW_DEMON_DISRUPTION) && s.illusions_of(sd).len() == 2
        });
        for ill in s.illusions_of(sd) {
            let v = s.unit_view(ill);
            assert!(!v.has_effect(Ef::SHADOW_DEMON_DISRUPTION));
            assert_eq!(v.attack_damage, foe_dmg + bonus, "rank {level}");
        }
    }
}

#[test]
fn disruption_waits_for_bkb_and_ignores_status_resist() {
    let (mut s, [sd, foe]) = passive_arena([
        sd_home().level(6).learn(Ab::DISRUPTION, 1),
        pudge_at(350)
            .level(10)
            .item("item_black_king_bar")
            .item(ItemId::SANGE),
    ]);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(8.3.s());
    s.expect_status(foe, StatusFlags::DEBUFF_IMMUNE);

    s.hero(sd).cast_on(Ab::DISRUPTION, foe).until_cast();
    s.expect_effect(foe, Ef::SHADOW_DEMON_DISRUPTION);
    s.expect_no_status(foe, StatusFlags::INVULNERABLE);
    s.wait_until(1.2.s(), "banishes once BKB expires", |s| {
        !s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE)
            && s.view(foe).has_status(StatusFlags::INVULNERABLE)
    });
    s.advance(1.7.s());
    s.expect_status(foe, StatusFlags::INVULNERABLE);
    s.wait_until(1.s(), "Disruption ends and spawns 2 illusions", |s| {
        !s.view(foe).has_status(StatusFlags::INVULNERABLE) && s.illusions_of(sd).len() == 2
    });
}

#[test]
fn disrupted_enemy_takes_shadow_poison_and_demonic_purge_in_fog() {
    let (mut s, [sd, foe]) = TestServer::arena([
        sd_home().level(18).skills(&[
            (Ab::DISRUPTION, 4),
            (Ab::DISSEMINATE, 4),
            (Ab::SHADOW_POISON, 4),
            (Ab::DEMONIC_PURGE, 3),
        ]),
        pudge_at(350).level(15),
    ])
    .with_fog()
    .passive()
    .build();
    let (foe_pos, hp0, foe_id) = (s.view(foe).pos, s.view(foe).hp, s.seen_hero(sd, foe).id);

    s.hero(sd).cast_on(Ab::DISRUPTION, foe_id).until_cast();
    s.expect_status(foe, StatusFlags::INVULNERABLE);
    s.hero(sd).cast_on(Ab::SHADOW_POISON, foe_pos).until_cast();
    s.wait_until(1.s(), "Shadow Poison hits disrupted foe", |s| {
        s.view(foe).has_effect(Ef::SHADOW_DEMON_SHADOW_POISON) && s.view(foe).hp < hp0
    });
    s.hero(sd).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
    s.advance(100.ms());
    s.expect_no_effect(foe, Ef::SHADOW_DEMON_SHADOW_POISON);
    assert!(s.view(foe).hp < hp0 - 65);
    s.expect_status(foe, StatusFlags::INVULNERABLE);
    s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe_id).until_cast();
    s.expect_effect(foe, Ef::SHADOW_DEMON_PURGE_SLOW);
}

#[test]
fn disseminate_shares_damage_respects_bkb_ignores_reflection_and_hp_removal() {
    let (mut s, [sd, foe, ally]) = passive_arena([
        sd_home()
            .level(7)
            .learn(Ab::DISSEMINATE, 4)
            .item(ItemId::DAGON),
        pudge_at(400)
            .level(15)
            .item("item_black_king_bar")
            .item("item_blade_mail"),
        Seat::rad(HeroId::SVEN)
            .at(home_dx(320))
            .level(15)
            .items([ItemId::ARMLET, ItemId::DAGON]),
    ]);
    let creep = s.spawn_demo_neutral_at(sd, NeutralKind::CentaurKhan, home_at(480, 160));
    s.hero(sd).stun(creep, 15.s());

    // 1. Disseminate shares 40% pre-mitigation damage (160 of 400) to nearby enemy.
    s.hero(sd)
        .cast_on(Ab::DISSEMINATE, foe)
        .until_effect(foe, Ef::SHADOW_DEMON_DISSEMINATE);
    let shared = s
        .measure(sd, |s| {
            s.hero(sd).use_item_on(ItemId::DAGON, foe).until_cast();
            s.advance(100.ms());
        })
        .damaged_unit(creep.id())
        .by(Ab::DISSEMINATE)
        .total();
    assert_eq!(shared, 160);

    // 2. Ally Disseminate ignores Armlet & Blade Mail; shares ordinary dmg to creep, not BKB hero.
    s.hero(sd).refresh_hero(true, true);
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_cast()
        .disarm_self(15.s());
    s.hero(foe).use_item("item_blade_mail").until_cast();
    s.hero(sd)
        .cast_on(Ab::DISSEMINATE, ally)
        .until_effect(ally, Ef::SHADOW_DEMON_DISSEMINATE);
    s.measure(sd, |s| {
        s.hero(ally).use_item(ItemId::ARMLET).until_cast();
        s.hero(ally).use_item_on(ItemId::DAGON, foe).until_cast();
        s.advance(400.ms());
    })
    .damaged_unit(creep.id())
    .by(Ab::DISSEMINATE)
    .assert_none();

    let m = s.checkpoint();
    s.hero(ally).damage(100, DamageKind::Pure);
    s.advance(100.ms());
    assert_eq!(
        s.events_for(sd)
            .since(m)
            .damaged_unit(creep.id())
            .by(Ab::DISSEMINATE)
            .total(),
        40
    );
    s.events_for(foe)
        .since(m)
        .damaged(foe)
        .by(Ab::DISSEMINATE)
        .assert_none();
}

#[test]
fn shadow_poison_exponential_burst_and_kaya_spell_amp() {
    let (mut s, [sd, foe]) = passive_arena([
        sd_home()
            .level(18)
            .skills(&[(Ab::SHADOW_POISON, 4), (Ab::DEMONIC_PURGE, 3)]),
        pudge_at(350).level(15),
    ]);
    let foe_pos = s.view(foe).pos;
    for _ in 0..3 {
        s.hero(sd)
            .refresh_hero(true, true)
            .cast_on(Ab::SHADOW_POISON, foe_pos)
            .until_cast();
        s.advance(500.ms());
    }
    s.expect_effect(foe, Ef::SHADOW_DEMON_SHADOW_POISON);
    let burst3 = dmg_by(&mut s, foe, foe, Ab::SHADOW_POISON, |s| {
        s.hero(sd).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
        s.advance(100.ms());
    });
    s.expect_no_effect(foe, Ef::SHADOW_DEMON_SHADOW_POISON);
    // Three stacks double the level 4 release twice before magic resistance.
    assert_eq!(
        burst3,
        (60 * 4 * (10000 - s.view(foe).magic_resist_bp()) + 9999) / 10000
    );

    let single_release = |s: &mut TestServer| {
        s.hero(sd)
            .refresh_hero(true, true)
            .cast_on(Ab::SHADOW_POISON, foe_pos)
            .until_cast();
        s.advance(500.ms());
        dmg_by(s, foe, foe, Ab::SHADOW_POISON, |s| {
            s.hero(sd).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
            s.advance(100.ms());
        })
    };
    let no_kaya = single_release(&mut s);
    s.hero(sd).item(ItemId::KAYA);
    assert!(single_release(&mut s) > no_kaya);
}

#[test]
fn shadow_poison_wave_grants_moving_vision_to_caster_team_only() {
    let (mut s, [sd, foe]) = TestServer::arena([
        sd_home().level(6).learn(Ab::SHADOW_POISON, 1),
        pudge_at(-1350),
    ])
    .with_fog()
    .night()
    .with_spectator()
    .build();
    let (_, witness_pos) = s.spawn_camp_neutral(sd, NeutralKind::Kobold);
    [
        (-1100, 0),
        (1100, 0),
        (0, -1100),
        (0, 1100),
        (-950, -500),
        (950, 500),
    ]
    .into_iter()
    .find_map(|(dx, dy)| {
        let cand = witness_pos + pt(dx, dy);
        let ord = s.issue(
            sd,
            dotaoss_client::IssuedOrder::hero(dotaoss_proto::Order::Cheat {
                cheat: dotaoss_proto::Cheat::Teleport { at: cand },
            }),
        );
        let rej = s.step_orders_raw(&[&[ord], &[]]);
        (rej[0].is_empty() && s.view(sd).pos.within(cand, fx(80))).then_some(())
    })
    .expect("open night-fog cast position ~1100u from Kobold camp");
    s.hero(sd).stop();
    s.hero(foe).at(HOME).stop();
    s.advance(200.ms());

    let sees_witness = |s: &TestServer, seat| {
        s.view_of(seat)
            .units()
            .any(|u| u.kind == UnitKind::CreepNeutral && u.pos.within(witness_pos, fx(300)))
    };
    assert!(!sees_witness(&s, sd));
    s.hero(sd)
        .cast_on(Ab::SHADOW_POISON, witness_pos)
        .until_cast();
    s.wait_until(2.s(), "wave reveals witness", |s| sees_witness(s, sd));
    assert!(!sees_witness(&s, foe));
    s.advance(1.5.s());
    assert!(!sees_witness(&s, sd));
}

#[test]
fn shadow_poison_multi_caster_isolation_and_reset() {
    let (mut s, [sd1, sd2, foe]) = passive_arena([
        sd_home().level(7).learn(Ab::SHADOW_POISON, 4),
        Seat::rad(HeroId::SHADOW_DEMON)
            .at(home_at(0, 130))
            .level(7)
            .learn(Ab::SHADOW_POISON, 4),
        pudge_at(400).level(15),
    ]);
    let fpos = s.view(foe).pos;
    s.hero(sd1).cast_on(Ab::SHADOW_POISON, fpos).until_cast();
    s.hero(sd2).cast_on(Ab::SHADOW_POISON, fpos).until_cast();
    s.advance(500.ms());
    s.expect_effect(foe, Ef::SHADOW_DEMON_SHADOW_POISON);
    s.hero(sd1).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
    s.advance(100.ms());
    s.expect_effect(foe, Ef::SHADOW_DEMON_SHADOW_POISON);
    s.hero(sd2).reset_hero();
    s.advance(100.ms());
    s.expect_no_effect(foe, Ef::SHADOW_DEMON_SHADOW_POISON);
}

#[test]
fn demonic_purge_bkb_scepter_break_cleanse_holy_locket_talents_and_allied_linkens_lotus() {
    let (mut s, [sd, foe, ally]) = passive_arena([
        sd_home()
            .level(25)
            .skills(&[
                (Ab::DISRUPTION, 4),
                (Ab::DISSEMINATE, 4),
                (Ab::SHADOW_POISON, 4),
                (Ab::DEMONIC_PURGE, 3),
            ])
            .scepter()
            .shard()
            .talent("special_bonus_unique_shadow_demon_9")
            .talent("special_bonus_unique_shadow_demon_purge_poison")
            .item(ItemId::HOLY_LOCKET),
        pudge_at(350).level(20).item("item_black_king_bar"),
        Seat::rad(HeroId::AXE)
            .at(home_dx(150))
            .level(10)
            .items([ItemId::LINKENS_SPHERE, ItemId::LOTUS_ORB]),
    ]);

    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_cast()
        .disarm_self(25.s());
    let hp0 = s.view(foe).hp;
    assert!(
        dmg_by(&mut s, foe, foe, Ab::DEMONIC_PURGE, |s| {
            s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
            s.expect_effect(foe, Ef::SHADOW_DEMON_PURGE_SLOW);
            s.expect_status(foe, StatusFlags::BROKEN);
            assert_eq!(s.view(sd).ability_charges(Ab::DEMONIC_PURGE), 1);
            s.advance(1.2.s());
            s.expect_effect(foe, Ef::SHADOW_DEMON_SHADOW_POISON);
            s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
            assert_eq!(s.view(sd).ability_charges(Ab::DEMONIC_PURGE), 0);
            s.hero(sd)
                .try_cast_on(Ab::DEMONIC_PURGE, foe)
                .expect_rejected(RejectReason::OnCooldown);
            s.advance(5.5.s());
        }) > 0
    );
    assert!(s.view(foe).hp < hp0);

    // Demonic Cleanse rejects enemies, basic-dispels ally, heals 467 with Holy Locket (425 without);
    // allied casts never pop ally Linken's or reflect off Lotus.
    s.hero(sd)
        .try_cast_on(Ab::DEMONIC_CLEANSE, foe)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(ally)
        .set_pools(15, 100)
        .use_item_on(ItemId::LOTUS_ORB, ally)
        .until_cast();
    let cleanse_heals = s
        .measure(ally, |s| {
            s.hero(sd).cast_on(Ab::DEMONIC_CLEANSE, ally).until_cast();
            s.expect_effect(ally, Ef::SHADOW_DEMON_DEMONIC_CLEANSE);
            s.hero(sd).cast_on(Ab::DISSEMINATE, ally).until_cast();
            s.expect_effect(ally, Ef::SHADOW_DEMON_DISSEMINATE);
            s.expect_no_effect(sd, Ef::SHADOW_DEMON_DISSEMINATE);
            s.hero(sd).cast_on(Ab::DISRUPTION, ally).until_cast();
            s.expect_status(ally, StatusFlags::INVULNERABLE);
            s.expect_no_status(sd, StatusFlags::INVULNERABLE);
            assert!(s.view(ally).item_ready(ItemId::LINKENS_SPHERE));
            s.advance(5.5.s());
        })
        .heals()
        .by(Ab::DEMONIC_CLEANSE)
        .amounts();
    assert_eq!(cleanse_heals, [467]);

    let drop_at = s.view(sd).pos;
    s.hero(sd)
        .drop_item(ItemId::HOLY_LOCKET, drop_at)
        .refresh_hero(true, true);
    s.hero(ally).set_pools(15, 100);
    let m_base = s.checkpoint();
    s.hero(sd).cast_on(Ab::DEMONIC_CLEANSE, ally).until_cast();
    s.advance(7.7.s());
    assert_eq!(
        s.healed_on_by(sd, ally, Inflictor::Ability(Ab::DEMONIC_CLEANSE), m_base),
        425
    );
}

#[test]
fn demonic_purge_lotus_reflection_linkens_and_cleanse_cooldown() {
    let (mut s, [sd, reflector, decoy]) = passive_arena([
        sd_home()
            .level(18)
            .learn(Ab::DEMONIC_PURGE, 3)
            .scepter()
            .shard(),
        Seat::dire(HeroId::SHADOW_DEMON)
            .at(home_at(330, 120))
            .level(18)
            .learn(Ab::DEMONIC_PURGE, 3)
            .scepter()
            .shard()
            .items([ItemId::LINKENS_SPHERE, ItemId::LOTUS_ORB]),
        Seat::rad(HeroId::SVEN).at(home_dx(200)).level(15),
    ]);
    for _ in 0..2 {
        s.hero(reflector)
            .cast_on(Ab::DEMONIC_PURGE, decoy)
            .until_cast();
    }
    assert_eq!(s.view(reflector).ability_charges(Ab::DEMONIC_PURGE), 0);
    s.hero(reflector)
        .use_item_on(ItemId::LOTUS_ORB, reflector)
        .until_cast();
    s.hero(sd)
        .cast_on(Ab::DEMONIC_PURGE, reflector)
        .until_cast();
    s.expect_effect(sd, Ef::SHADOW_DEMON_PURGE_SLOW);
    s.expect_no_effect(reflector, Ef::SHADOW_DEMON_PURGE_SLOW);
    assert_eq!(
        (
            s.view(sd).ability_charges(Ab::DEMONIC_PURGE),
            s.view(reflector).ability_charges(Ab::DEMONIC_PURGE),
            s.view(reflector)
                .ability_cooldown_remaining(Ab::DEMONIC_CLEANSE),
        ),
        (1, 0, 0.ms())
    );
}

#[test]
fn demonic_purge_and_disruption_charges_across_refresher_refresh_and_wtf() {
    for mode in [0u8, 1, 2] {
        let (mut s, [sd, foe]) = passive_arena([
            sd_home()
                .level(25)
                .skills(&[(Ab::DISRUPTION, 4), (Ab::DEMONIC_PURGE, 3)])
                .talent("special_bonus_unique_shadow_demon_7")
                .scepter()
                .shard()
                .item("item_refresher"),
            pudge_at(350).level(20),
        ]);
        if mode == 2 {
            s.wtf(true);
            for _ in 0..3 {
                s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
                s.hero(sd).cast_on(Ab::DISRUPTION, foe).until_cast();
                s.hero(sd).cast_on(Ab::DEMONIC_CLEANSE, sd).until_cast();
                s.advance(3.s());
            }
        } else {
            for _ in 0..2 {
                s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
                s.hero(sd).cast_on(Ab::DISRUPTION, foe).until_cast();
                s.advance(3.s());
            }
            assert_eq!(
                (
                    s.view(sd).ability_charges(Ab::DISRUPTION),
                    s.view(sd).ability_charges(Ab::DEMONIC_PURGE),
                ),
                (0, 0)
            );
            if mode == 0 {
                s.hero(sd).use_item("item_refresher").until_cast();
            } else {
                s.hero(sd).refresh();
            }
            s.advance(100.ms());
            assert_eq!(
                s.view(sd).ability_cooldown_remaining(Ab::DEMONIC_CLEANSE),
                0.ms()
            );
        }
        assert_eq!(
            (
                s.view(sd).ability_charges(Ab::DISRUPTION),
                s.view(sd).ability_charges(Ab::DEMONIC_PURGE),
            ),
            (2, 2)
        );
    }
}

#[test]
fn shadow_demon_disruption_illusion_applies_menace_on_attack() {
    let (mut s, [demon, bane]) = arena([
        Seat::rad(HeroId::SHADOW_DEMON).learn(Ab::DISRUPTION, 1),
        Seat::dire(HeroId::BANE).east(2000),
    ]);
    s.hero(demon).cast_on(Ab::DISRUPTION, demon).until_cast();
    s.wait_until(4.s(), "Disruption spawns 2 illusions", |s| {
        s.illusions_of(demon).len() == 2
    });
    let ills = s.illusions_of(demon);
    s.hero(demon).stun(demon, 3.s()).stun(ills[1], 3.s());
    s.hero(bane).at(arena_east(240)).stop();
    s.unit(ills[0]).attack(bane).until_hit_on(bane);
    assert_eq!(s.view(bane).effect_stacks(Ef::SHADOW_DEMON_MENACE), Some(1));
}

#[test]
fn shadow_demon_demonic_purge_end_damage_hits_disrupted_target() {
    let (mut s, [sd, axe]) = arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(6)
            .skills(&[(Ab::DISRUPTION, 1), (Ab::DEMONIC_PURGE, 1)])
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(300),
    ]);
    let mark = s.checkpoint();
    let _ = s.hero(sd).cast_on(Ab::DEMONIC_PURGE, axe);
    s.advance(3666.ms());
    let _ = s.hero(sd).cast_on(Ab::DISRUPTION, axe);
    s.advance(1333.ms());
    assert!(!s.view(axe).has_world_body() && !s.can_see(sd, axe));
    s.advance(2333.ms());
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Ab::DEMONIC_PURGE)
            .amounts(),
        vec![219]
    );
    s.events_for(sd)
        .since(mark)
        .damaged_any()
        .by(Ab::DEMONIC_PURGE)
        .assert_none();
}

#[test]
fn shadow_demon_disseminate_reflects_pre_mitigation_damage() {
    let (mut s, [sd, axe, lina]) = arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(7)
            .learn(Ab::DISSEMINATE, 4),
        Seat::dire(HeroId::AXE).east(250).items([
            "item_cloak",
            "item_pipe",
            "item_glimmer_cape",
            "item_mage_slayer",
        ]),
        Seat::dire(HeroId::LINA).east(350),
    ]);
    s.hero(sd)
        .cast_on(Ab::DISSEMINATE, axe)
        .until_cast_within(1.s());
    let lina_hp0 = s.view(lina).hp;
    s.hero(sd).damage_on(axe, 1000, DamageKind::Magical);
    s.advance(0.17.s());
    assert!(lina_hp0 - s.view(lina).hp >= 220);
}

#[test]
fn shadow_demon_disseminate_hp_removal_does_not_mute_blink_dagger() {
    let (mut s, [sd, axe, lina]) = arena([
        Seat::rad(HeroId::SHADOW_DEMON).learn(Ab::DISSEMINATE, 1),
        Seat::dire(HeroId::AXE).east(250),
        Seat::dire(HeroId::LINA)
            .east(350)
            .item(ItemId::BLINK_DAGGER),
    ]);
    s.hero(sd)
        .cast_on(Ab::DISSEMINATE, axe)
        .until_cast_within(1.s());
    let lina_id = s.view(lina).id;
    let removal = s
        .measure(lina, |s| {
            s.hero(sd).damage_on(axe, 400, DamageKind::Pure);
            s.advance(0.1.s());
        })
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(Ab::DISSEMINATE)),
                amount,
                removal,
                ..
            } if target == lina_id && amount > 0 => Some(removal),
            _ => None,
        });
    let blink = s.view(lina).item(ItemId::BLINK_DAGGER);
    assert_eq!(
        (removal, blink.cooldown_left, blink.mute_left),
        (
            Some(true),
            dotaoss_proto::Ticks::ZERO,
            dotaoss_proto::Ticks::ZERO,
        )
    );
}

#[test]
fn shadow_demon_disseminate_duration_pauses_during_disruption() {
    let (mut s, [sd, axe]) = arena([
        Seat::rad(HeroId::SHADOW_DEMON).skills(&[(Ab::DISRUPTION, 1), (Ab::DISSEMINATE, 1)]),
        Seat::dire(HeroId::AXE).east(300),
    ]);
    s.hero(sd)
        .cast_on(Ab::DISSEMINATE, axe)
        .until_effect(axe, Ef::SHADOW_DEMON_DISSEMINATE);
    let _ = s.hero(sd).cast_on(Ab::DISRUPTION, axe);
    s.advance(6.5.s());
    s.expect_effect(axe, Ef::SHADOW_DEMON_DISSEMINATE);
}

#[test]
fn shadow_demon_demonic_cleanse_does_not_share_scepter_charges_with_demonic_purge() {
    let (mut s, [sd, _]) = arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(12)
            .learn(Ab::DEMONIC_PURGE, 2)
            .shard()
            .scepter(),
        Seat::dire(HeroId::AXE).east(400),
    ]);
    assert_eq!(s.view(sd).ability_charges(Ab::DEMONIC_PURGE), 2);
    s.hero(sd).cast_on(Ab::DEMONIC_CLEANSE, sd).until_cast();
    assert_eq!(
        (
            s.view(sd).ability_charges(Ab::DEMONIC_PURGE),
            s.view(sd).ability_charges(Ab::DEMONIC_CLEANSE),
        ),
        (2, 0)
    );
    assert!(s.view(sd).ability_cooldown_remaining(Ab::DEMONIC_CLEANSE) > 33.s());
}

#[test]
fn shadow_demon_disruption_can_target_spirit_bear() {
    let (mut s, [sd, ld]) = arena([
        Seat::rad(HeroId::SHADOW_DEMON).learn(Ab::DISRUPTION, 1),
        Seat::dire(HeroId::LONE_DRUID).east(250),
    ]);
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.require_unit(sd, |u| {
        u.team == Team::Dire && u.kind == UnitKind::CreepHero
    });
    s.hero(sd)
        .try_cast_on(Ab::DISRUPTION, bear)
        .expect_accepted();
}

#[test]
fn shadow_demon_disruption_illusions_do_not_pause_disseminate() {
    let (mut s, [sd, axe]) = arena([
        Seat::rad(HeroId::SHADOW_DEMON).skills(&[(Ab::DISRUPTION, 1), (Ab::DISSEMINATE, 1)]),
        Seat::dire(HeroId::AXE).east(250),
    ]);
    let _ = s.hero(sd).cast_on(Ab::DISRUPTION, axe);
    s.wait_until(3.5.s(), "Disruption illusions spawn", |s| {
        !s.illusions_of(sd).is_empty()
    });
    let ill = s.illusions_of(sd)[0];
    let _ = s.hero(sd).cast_on(Ab::DISSEMINATE, ill);
    s.wait_until(0.6.s(), "Disseminate on illusion", |s| {
        s.unit_view(ill).has_effect(Ef::SHADOW_DEMON_DISSEMINATE)
    });
    let before = s
        .unit_view(ill)
        .effect_remaining(Ef::SHADOW_DEMON_DISSEMINATE)
        .expect("before");
    s.advance(1.s());
    let drop = before.saturating_sub(
        s.unit_view(ill)
            .effect_remaining(Ef::SHADOW_DEMON_DISSEMINATE)
            .expect("after"),
    );
    assert!(drop >= 950.ms() && drop <= 1050.ms(), "drop={drop:?}");
}

/// Dota's Disruption target is stunned and invulnerable with its phased flag clear.
#[test]
fn dotaoss_bug_disruption_does_not_phase_the_banished_target() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [shadow_demon, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .learn(Ab::DISRUPTION, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(shadow_demon)
        .cast_on(Ab::DISRUPTION, foe)
        .until_cast();
    s.advance(166.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(foe).invulnerable.assert_true();
    s.observe(foe).phased.assert_false();
}
