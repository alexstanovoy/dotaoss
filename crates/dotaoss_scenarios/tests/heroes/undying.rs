//! Protocol-only causal E2E tests for Undying (`npc_dota_hero_undying`).

use dotaoss_core::{NeutralKind, QUARTERS_A_PIP, exact_attack_speed, rules};
use dotaoss_proto::{DraftedKit, Order, RulePreset, SlotId};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::UNDYING)
}

#[test]
fn undying_spawn_stats_and_ceaseless_dirge_respawn_ignores_break_cdr_and_refresh() {
    let (mut s, [u, foe]) = duel(me(), pudge_at(400));
    let st = s.view(u);
    assert_eq!(st.attributes.strength, Fixed::from_int(22));
    assert_eq!(st.attributes.agility, Fixed::from_int(13));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(27));
    assert_eq!(st.ability_level(Ab::CEASELESS_DIRGE), Some(1));
    // Dota spawns Undying with Ceaseless Dirge on its 480 s cooldown
    // (`dotaoss_bug_ceaseless_dirge_starts_on_cooldown`): wait it out.
    s.advance(480.s());

    // L15 Undying with Octarine + Refresher: Ceaseless Dirge triggers through Break,
    // sets 2.0s respawn and full 480s cooldown (ignoring CDR), and cannot be refreshed.
    s.hero(u)
        .level(15)
        .item(Item::OCTARINE_CORE)
        .item("item_refresher");
    s.break_passives(u, 3.s());
    assert!(s.view(u).is_broken());

    s.deal_damage(foe, u, 50_000, Dk::Pure);
    s.wait_death(u);
    let respawn_left = s.player(u).respawn_remaining();
    assert!(
        respawn_left >= 1.85.s() && respawn_left <= 2.05.s(),
        "{respawn_left:?}"
    );

    s.wait_for_respawn(u, 2.2.s());
    s.expect_effect(u, Ef::CEASELESS_DIRGE_BUFF);
    // The 480s passive cooldown runs through the two-second respawn.
    assert_eq!(
        s.view(u).ability_cooldown_remaining(Ab::CEASELESS_DIRGE),
        (480 - 2).s()
    );

    // Refresher Orb must not refresh Ceaseless Dirge.
    s.hero(u).use_item("item_refresher").until_cast();
    assert!(s.view(u).ability_cooldown_remaining(Ab::CEASELESS_DIRGE) >= 475.s());

    // Buff expires after 2.0s; second death on CD uses normal L15 respawn without buff.
    s.wait_for_effect_end(u, Ef::CEASELESS_DIRGE_BUFF, 2.5.s());
    s.deal_damage(foe, u, 50_000, Dk::Pure);
    s.wait_death(u);
    assert!(s.player(u).respawn_remaining() > 10.s());
    s.wait_for_respawn(u, 65.s());
    s.expect_no_effect(u, Ef::CEASELESS_DIRGE_BUFF);
}

#[test]
fn decay_str_steal_creep_double_damage_scepter_str_floor_and_independent_clocks() {
    let (mut s, [u, foe]) = duel(me().level(7).learn(Ab::DECAY, 4), pudge_at(300));
    let foe_pos = s.view(foe).pos;
    let creep = s.spawn_demo_melee_creep(u, Team::Dire, foe_pos);
    let (u_str0, foe_str0) = (
        s.view(u).attributes.strength,
        s.view(foe).attributes.strength,
    );

    let log = s.measure(u, |s| {
        s.hero(u).cast_on(Ab::DECAY, foe_pos).until_cast();
    });
    let hero_dmg = log.damaged(foe).by(Ab::DECAY).total();
    let creep_dmg = log.damaged(creep).by(Ab::DECAY).total();
    assert!(creep_dmg > hero_dmg, "creep={creep_dmg} vs hero={hero_dmg}");
    s.expect_effect(foe, Ef::DECAY_DEBUFF);
    s.expect_effect(u, Ef::DECAY_BUFF);
    assert_eq!(s.view(u).attributes.strength, u_str0 + Fixed::from_int(4));
    assert_eq!(
        s.view(foe).attributes.strength,
        foe_str0 - Fixed::from_int(4)
    );

    // Scepter steals 8 STR per hero hit (total 4 + 8 = 12).
    s.hero(u)
        .scepter()
        .refresh_hero(true, true)
        .cast_on(Ab::DECAY, foe_pos)
        .until_cast();
    assert_eq!(s.view(u).attributes.strength, u_str0 + Fixed::from_int(12));
    assert_eq!(
        s.view(foe).attributes.strength,
        foe_str0 - Fixed::from_int(12)
    );

    // Repeated Scepter Decays clamp victim STR at 1.0 (max_hp = 220) while Undying gets full 44 STR.
    for _ in 0..4 {
        s.hero(foe).refresh_hero(false, true);
        s.hero(u)
            .refresh_hero(true, true)
            .cast_on(Ab::DECAY, foe_pos)
            .until_cast();
    }
    assert_eq!(s.view(foe).attributes.strength, Fixed::ONE);
    assert_eq!(s.view(foe).max_hp, 220);
    assert_eq!(s.view(u).attributes.strength, u_str0 + Fixed::from_int(44));

    // Each Decay steal expires on its own 35s clock.
    let (mut s2, [u2, foe2]) = duel(me().level(7).learn(Ab::DECAY, 4), pudge_at(300));
    for seat in [u2, foe2] {
        s2.hero(seat).control(seat, ControlKind::Root, 65.s());
    }
    let (u2_str0, foe2_str0, foe2_pos) = (
        s2.view(u2).attributes.strength,
        s2.view(foe2).attributes.strength,
        s2.view(foe2).pos,
    );
    s2.hero(u2).cast_on(Ab::DECAY, foe2_pos).until_cast();
    s2.advance(20.s());
    s2.hero(u2).cast_on(Ab::DECAY, foe2_pos).until_cast();
    assert_eq!(
        s2.view(u2).attributes.strength,
        u2_str0 + Fixed::from_int(8)
    );
    assert_eq!(
        s2.view(foe2).attributes.strength,
        foe2_str0 - Fixed::from_int(8)
    );
    assert_eq!(s2.view(u2).effect_stacks(Ef::DECAY_BUFF), Some(8));
    assert_eq!(s2.view(foe2).effect_stacks(Ef::DECAY_DEBUFF), Some(8));
    assert!(s2.view(u2).effect_remaining(Ef::DECAY_BUFF).unwrap() > 30.s());

    s2.advance(16.s());
    assert_eq!(
        s2.view(u2).attributes.strength,
        u2_str0 + Fixed::from_int(4)
    );
    assert_eq!(
        s2.view(foe2).attributes.strength,
        foe2_str0 - Fixed::from_int(4)
    );
    assert_eq!(s2.view(u2).effect_stacks(Ef::DECAY_BUFF), Some(4));
    assert_eq!(s2.view(foe2).effect_stacks(Ef::DECAY_DEBUFF), Some(4));

    s2.advance(20.s());
    assert_eq!(s2.view(u2).attributes.strength, u2_str0);
    assert_eq!(s2.view(foe2).attributes.strength, foe2_str0);
    s2.expect_no_effect(u2, Ef::DECAY_BUFF);
    s2.expect_no_effect(foe2, Ef::DECAY_DEBUFF);
}

#[test]
fn soul_rip_enemy_nuke_bkb_ally_heal_and_tombstone_pip_heal() {
    let (mut s, [u, foe, ally]) = arena_passive([
        me().level(7)
            .skills(&[(Ab::SOUL_RIP, 4), (Ab::TOMBSTONE, 4)]),
        pudge_at(300),
        Seat::rad(Hero::SVEN).east(-120),
    ]);

    let creeps: Vec<_> = (0..4)
        .map(|i| s.spawn_demo_melee_creep(u, Team::Dire, arena_offset(120 + i * 20, 120)))
        .collect();
    for &c in &creeps {
        s.deal_damage_unit(u, c, 540, Dk::Pure);
    }

    // Cast Soul Rip on enemy hero: deals 4 * 50 = 200 Magical damage, spares low-HP creeps at 1 HP.
    let dmg = s
        .measure(u, |s| {
            s.hero(u).cast_on(Ab::SOUL_RIP, foe).until_cast();
        })
        .damaged(foe)
        .by(Ab::SOUL_RIP)
        .total();
    assert!(dmg > 100, "dmg={dmg}");
    for &c in &creeps {
        assert_eq!(s.unit_view(c).hp, 1);
    }

    // 7.42 BKB: Soul Rip still deals Magical damage through BKB.
    s.activate_bkb(foe);
    let bkb_dmg = s
        .measure(u, |s| {
            s.hero(u)
                .refresh_hero(true, true)
                .cast_on(Ab::SOUL_RIP, foe)
                .until_cast();
        })
        .damaged(foe)
        .by(Ab::SOUL_RIP)
        .total();
    assert!(bkb_dmg > 0);

    // Heal wounded allied hero (counts 4 creeps + 1 enemy hero = 5 * 50 = 250 HP).
    s.hero(ally).set_pools(20, 100);
    let ally_hp0 = s.view(ally).hp;
    s.hero(u)
        .refresh_hero(true, true)
        .cast_on(Ab::SOUL_RIP, ally)
        .until_cast();
    assert!(s.view(ally).hp >= ally_hp0 + 250);

    // Heal damaged allied Tombstone by 4 pips (16 quarters) in isolated arena without stray creeps.
    let (mut st, [ut, foet]) = arena_facing([
        me().level(7)
            .skills(&[(Ab::SOUL_RIP, 4), (Ab::TOMBSTONE, 4)])
            .passive(),
        pudge_at(300),
    ]);
    let tomb_pos = arena_offset(50, -50);
    st.hero(ut).cast_on(Ab::TOMBSTONE, tomb_pos).until_cast();
    let tomb = st.wait_spawn(ut, "Tombstone", |v| {
        v.kind == UnitKind::WardCombat && v.summoned_by == Some(Inflictor::Ability(Ab::TOMBSTONE))
    });
    st.hero(foet).at(east(tomb_pos, 90));
    let start_hp = st.unit_view(tomb).hp;
    for _ in 0..3 {
        st.hero(foet).attack(tomb).until_hit().stop();
    }
    st.hero(foet).control(foet, ControlKind::Disarm, 30.s());
    let dmg_hp = st.unit_view(tomb).hp;
    assert!(dmg_hp < start_hp);
    st.hero(ut)
        .refresh_hero(true, true)
        .cast_on(Ab::SOUL_RIP, tomb)
        .until_cast();
    assert_eq!(
        st.unit_view(tomb).hp,
        (dmg_hp + 4 * QUARTERS_A_PIP).min(start_hp)
    );
}

#[test]
fn tombstone_deathlust_zombies_shard_no_bunker_and_l25_death_talent() {
    let (mut s, [u, foe, ally]) = arena_passive([
        me().level(7).learn(Ab::TOMBSTONE, 4).shard(),
        pudge_at(250),
        Seat::rad(Hero::PUDGE).east(120),
    ]);

    // 7.42: Tombstone Shard ally-bunker removed -> unit-targeting an ally is rejected.
    s.hero(u)
        .try_cast_on(Ab::TOMBSTONE, ally)
        .expect_any_rejected();
    assert!(dotaoss_core::effect_def(Ef(399)).is_none());

    s.hero(u)
        .cast_on(Ab::TOMBSTONE, arena_east(120))
        .until_cast();
    assert!(!s.view(ally).is_out_of_game());

    let is_zombie = |v: &dotaoss_proto::UnitView| {
        v.team == Team::Radiant
            && v.kind != UnitKind::WardCombat
            && v.summoned_by == Some(Inflictor::Ability(Ab::UNDYING_BITE))
    };
    let zombie = s.wait_spawn(u, "first Tombstone Zombie", is_zombie);

    // After 2.8s at L4, Tombstone spawns a second Zombie wave.
    s.wait_until(3.2.s(), "second Tombstone Zombie wave", |s| {
        s.find_units(u, is_zombie).len() >= 2
    });

    // Foe under BKB and <40% HP: Zombies gain Deathlust frenzy (+180 AS) and slow pierces BKB.
    s.activate_bkb(foe);
    s.hero(foe).set_pools(15, 100);
    let foe_ms_bkb = s.view(foe).move_speed;
    s.wait_for_effect(zombie, Ef::TOMBSTONE_ZOMBIE_DEATHLUST, 3.s());
    s.expect_effect(foe, Ef::TOMBSTONE_ZOMBIE_DEATHLUST);
    assert!(s.view(foe).move_speed < foe_ms_bkb);
    assert_eq!(
        exact_attack_speed(s.unit_view(zombie).as_view()),
        Fixed::from_int(180)
    );

    // L25 Left Talent (slot 6: Tombstone on Death) spawns a Tombstone when Undying dies.
    s.hero(u).level(25).talent(TalentSlot(6));
    let is_tomb = |v: &dotaoss_proto::UnitView| {
        v.kind == UnitKind::WardCombat && v.summoned_by == Some(Inflictor::Ability(Ab::TOMBSTONE))
    };
    let tombs0 = s.find_units(u, is_tomb).len();
    s.deal_damage(foe, u, 50_000, Dk::Pure);
    s.wait_death(u);
    assert_eq!(s.find_units(u, is_tomb).len(), tombs0 + 1);
}

#[test]
fn undying_bite_unlocks_with_shard_strong_dispels_and_blocked_by_linkens() {
    let (mut s, [u, foe]) = TestServer::arena([me().level(7).gold(2000), pudge_at(300)])
        .at_game_time(15 * 60)
        .facing_each_other()
        .passive()
        .build();

    let bite_def = dotaoss_core::ability_def(Ab::UNDYING_BITE).unwrap();
    assert!(bite_def.granted_by_shard && !bite_def.hidden);
    assert!(!s.view(u).ability_bar().contains(&Ab::UNDYING_BITE));

    // Purchase Aghanim's Shard via real shop order at fountain, then return to arena.
    let fountain = dotaoss_core::fountain_landing_aim(
        dotaoss_core::map_of(dotaoss_core::DOTA_ID),
        Team::Radiant,
    );
    s.hero(u)
        .at(fountain)
        .buy("item_aghanims_shard")
        .at(ARENA_WEST)
        .face_toward(foe);
    assert_eq!(s.view(u).ability_level(Ab::UNDYING_BITE), Some(1));
    assert!(s.view(u).ability_bar().contains(&Ab::UNDYING_BITE));

    let (pos0, hp0, dmg0, ms0) = (
        s.view(u).pos,
        s.view(foe).hp,
        s.view(foe).attack_damage_min,
        s.view(foe).move_speed,
    );
    s.hero(u)
        .cast_on(Ab::UNDYING_BITE, foe)
        .until_effect(foe, Ef::UNDYING_BITE);
    assert!(s.view(u).pos.x > pos0.x && s.view(foe).hp < hp0);
    assert!(s.view(foe).move_speed < ms0 && s.view(foe).attack_damage_min < dmg0);

    // Strong dispel removes Undying Bite.
    s.dispel(foe, true, false);
    s.expect_no_effect(foe, Ef::UNDYING_BITE);

    // Linken's Sphere blocks Undying Bite at cast time.
    s.hero(foe).item(Item::LINKENS_SPHERE);
    assert_no_ab_dmg(&mut s, u, foe, Ab::UNDYING_BITE, |s| {
        s.hero(u)
            .at(ARENA_WEST)
            .refresh_hero(true, true)
            .cast_on(Ab::UNDYING_BITE, foe)
            .until_cast();
        s.advance(0.3.s());
    });
    s.expect_no_effect(foe, Ef::UNDYING_BITE);
}

#[test]
fn flesh_golem_strength_plague_zombie_basic_dispel_and_l25_talent() {
    let (mut s, [u, foe]) = arena_facing([
        me().level(18).learn(Ab::FLESH_GOLEM, 3),
        pudge_at(130).passive(),
    ]);
    let (str0, ms0) = (s.view(u).attributes.strength, s.view(u).move_speed);

    s.hero(u)
        .cast(Ab::FLESH_GOLEM)
        .until_effect(u, Ef::FLESH_GOLEM);
    assert_eq!(
        s.view(u).attributes.strength,
        str0 * Fixed::from_ratio(160, 100)
    );
    assert_eq!(s.view(u).move_speed, ms0 + Fixed::from_int(25));

    // L25 Right Talent (slot 7: +50% Flesh Golem STR -> +110% total -> 2.1x STR).
    s.hero(u).level(25);
    let str_base_25 = s.view(u).attributes.strength * Fixed::from_ratio(100, 160);
    s.hero(u).talent(TalentSlot(7));
    assert!(s.view(u).attributes.strength > str_base_25 * Fixed::from_int(2));

    // Attacking in Flesh Golem applies FLESH_GOLEM_PLAGUE (40% slow + 30% amp) and spawns Zombie.
    let foe_ms0 = s.view(foe).move_speed;
    s.hero(u).attack(foe).until_hit().stop();
    s.expect_effect(foe, Ef::FLESH_GOLEM_PLAGUE);
    assert_eq!(s.view(foe).move_speed, foe_ms0.mul_ratio(60, 100));
    let amp_dmg = s
        .measure(u, |s| {
            s.hero(u).damage_on(foe, 100, Dk::Pure);
        })
        .damaged(foe)
        .total();
    assert_eq!(amp_dmg, 130);
    assert!(
        !s.find_units(u, |v| {
            (v.kind != UnitKind::Ward && v.summoned_by == Some(Inflictor::Ability(Ab::TOMBSTONE)))
                || v.kind == UnitKind::Summon
        })
        .is_empty()
    );

    // Basic dispel removes Flesh Golem Plague.
    s.dispel(foe, false, false);
    s.expect_no_effect(foe, Ef::FLESH_GOLEM_PLAGUE);
}

#[test]
fn undying_abilities_work_on_non_undying_body_in_ability_draft() {
    let (mut s, [u, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::DECAY, Ab::SOUL_RIP, Ab::TOMBSTONE],
                Ab::FLESH_GOLEM,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            Seat::rad(Hero::SVEN)
                .at(ARENA_WEST)
                .level(18)
                .skills(&[
                    (Ab::DECAY, 4),
                    (Ab::SOUL_RIP, 4),
                    (Ab::TOMBSTONE, 4),
                    (Ab::FLESH_GOLEM, 3),
                ])
                .shard(),
            pudge_at(300),
        ])
        .build();

    assert_eq!(s.view(u).ability_level(Ab::UNDYING_BITE), Some(1));
    let (str0, foe_pos) = (s.view(u).attributes.strength, s.view(foe).pos);
    s.hero(u).cast_on(Ab::DECAY, foe_pos).until_cast();
    assert_eq!(s.view(u).attributes.strength, str0 + Fixed::from_int(4));
    s.hero(u)
        .cast_on(Ab::UNDYING_BITE, foe)
        .until_effect(foe, Ef::UNDYING_BITE);
}

#[test]
fn undying_ceaseless_dirge_auto_respawn_blocks_buyback() {
    let (mut s, [undying, sven]) =
        arena_of([me().gold(5000), Seat::dire(Hero::SVEN).at(ARENA_EAST)]);
    let und_for_sven = s
        .find_unit(sven, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap();
    // Dota spawns Undying with Ceaseless Dirge on its 480 s cooldown: wait it out.
    s.advance(480.s());
    s.deal_damage_unit(sven, und_for_sven, 3000, Dk::Pure);
    s.wait_death(undying);
    assert!(!s.hero(undying).try_order(Order::Buyback).is_accepted());
}

#[test]
fn undying_shard_bite_persists_through_manta_basic_dispel() {
    let (mut s, [undying, drow]) = arena_of([
        me().level(18).max_abilities().shard(),
        dire(Hero::DROW_RANGER, 200).item(Item::MANTA),
    ]);
    let ranged = s.view(drow).attack_range;
    s.hero(undying)
        .cast_on(Ab::UNDYING_BITE, drow)
        .until_effect(drow, Ef::UNDYING_BITE);
    assert!(s.view(drow).has_status(Sf::SILENCED) && s.view(drow).attack_range < ranged);

    s.spawn_manta_illusions(drow);
    assert!(s.view(drow).has_status(Sf::SILENCED) && s.view(drow).attack_range < ranged);
}

#[test]
fn undying_shard_bite_executes_non_ancient_neutral_and_spawns_zombie() {
    let (mut s, [undying, _axe]) = arena_of([me().level(18).max_abilities().shard(), axe_at(1500)]);
    let khan = s.spawn_demo_neutral_at(undying, NeutralKind::CentaurKhan, arena_east(200));
    assert!(s.unit_view(khan).hp > 600);
    s.hero(undying).cast_on(Ab::UNDYING_BITE, khan).until_cast();
    s.wait_gone(khan);
    assert!(s.view_of(undying).units().any(|u| {
        u.owner == Some(SlotId(0))
            && u.kind != UnitKind::Hero
            && u.kind != UnitKind::Courier
            && u.pos.within(arena_east(200), rules::units(220))
    }));
}

#[test]
fn undying_shard_bite_heals_undying_for_damage_dealt() {
    let (mut s, [undying, axe]) = arena_of([me().level(18).max_abilities().shard(), axe_at(200)]);
    s.hero(undying).set_pools(30, 100);
    let paid_min = dotaoss_core::Damage::whole(250 + s.view(undying).attack_damage_min - 16)
        .mitigate(Dk::Physical, s.view(axe).armor, 0);
    let paid_max = dotaoss_core::Damage::whole(250 + s.view(undying).attack_damage_max).mitigate(
        Dk::Physical,
        s.view(axe).armor,
        0,
    );
    let log = s.measure(undying, |s| {
        s.hero(undying)
            .cast_on(Ab::UNDYING_BITE, axe)
            .until_damage_on(axe);
    });
    let dmg = log.damaged(axe).by(Ab::UNDYING_BITE).total();
    let healed = log.heals().on(undying).by(Ab::UNDYING_BITE).total();
    assert!((paid_min.ceil()..=paid_max.ceil()).contains(&dmg));
    assert!((dmg - 1..=dmg).contains(&healed));
}

#[test]
fn soul_rip_does_not_drain_invisible_riki() {
    let (mut s, [undying, axe, riki]) = TestServer::arena([
        me().level(18).max_abilities(),
        axe_at(200),
        dire(Hero::RIKI, 350).item("item_shadow_amulet"),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(riki)
        .use_item_on("item_shadow_amulet", riki)
        .until_cast();
    s.wait_for_status(riki, Sf::INVISIBLE, 2.5.s());
    assert!(s.entity_of(undying, riki).is_none());

    assert_no_ab_dmg(&mut s, riki, riki, Ab::SOUL_RIP, |s| {
        s.hero(undying).cast_on(Ab::SOUL_RIP, axe).until_cast();
        s.advance(1.s());
    });
}

#[test]
fn destroying_a_tombstone_gives_no_experience() {
    let (mut s, [und, sven]) = arena_of([me().learn(Ab::TOMBSTONE, 1), sven_at(900)]);
    s.hero(und)
        .cast_on(Ab::TOMBSTONE, arena_east(500))
        .until_cast();
    let stone = s.wait_spawn(und, "Tombstone", |u| {
        u.owner == Some(SlotId(0)) && u.kind == UnitKind::WardCombat
    });
    let xp0 = s.player(sven).xp;
    s.hero(sven).attack(stone);
    s.wait_for_unit_gone(stone, 20.s());
    assert_eq!(s.player(sven).xp - xp0, 0);
}

#[test]
fn tombstone_zombies_die_with_their_target() {
    let (mut s, [und, lion]) = arena_of([me().learn(Ab::TOMBSTONE, 1), dire(Hero::LION, 500)]);
    s.hero(und)
        .cast_on(Ab::TOMBSTONE, arena_east(400))
        .until_cast();
    let is_zombie =
        |u: &dotaoss_proto::UnitView| u.owner == Some(SlotId(0)) && u.kind == UnitKind::Summon;
    s.wait_spawn(und, "zombie spawns at Lion", is_zombie);

    s.hero(lion).set_pools(1, 100).damage(1000, Dk::Pure);
    s.wait_death(lion);
    s.wait_until(1.s(), "zombies die with target", |s| {
        s.find_units(und, is_zombie).is_empty()
    });
}

/// S10-06: Undying Shard Bite lands an attack triggering Flesh Golem plague and Desolator.
#[test]
fn undying_bite_lands_attack_triggering_flesh_golem_and_desolator() {
    let (mut s, [undying, axe]) = arena_of([
        me().level(6)
            .shard()
            .learn(Ab::FLESH_GOLEM, 1)
            .item("item_desolator"),
        axe_at(180).passive(),
    ]);
    s.hero(undying)
        .hold()
        .cast(Ab::FLESH_GOLEM)
        .until_effect(undying, Ef::FLESH_GOLEM);
    let armor0 = s.view(axe).armor;
    s.hero(undying)
        .face_toward(axe)
        .cast_on(Ab::UNDYING_BITE, axe)
        .until_effect(axe, Ef::UNDYING_BITE);
    s.expect_effect(axe, Ef::FLESH_GOLEM_PLAGUE);
    assert!(s.view(axe).armor < armor0);
}

/// S10-39: Undying Shard Bite creep-converted zombies inherit L15 `+20` Zombie Damage talent.
#[test]
fn undying_bite_creep_zombie_inherits_l15_zombie_damage_talent() {
    let measure = |with_talent: bool| -> i32 {
        let rad = if with_talent {
            me().level(15).shard().talent(TalentSlot(2))
        } else {
            me().level(15).shard()
        };
        let (mut s, [undying, _axe]) = duel(rad, axe_at(1500));
        let creep = s.spawn_wave_creep_at(undying, true, arena_east(120));
        s.hero(undying)
            .face_toward(creep)
            .cast_on(Ab::UNDYING_BITE, creep)
            .until_cast();
        let zombie = s.wait_spawn(undying, "Bite converts creep to Zombie", |u| {
            u.team == Team::Radiant && u.kind == UnitKind::Summon
        });
        s.unit_view(zombie).attack_damage
    };
    assert_eq!(measure(true) - measure(false), 20);
}

/// H3-226 (M1): `undying_bite` has `SpellImmunityType = SPELL_IMMUNITY_ENEMIES_NO`.
#[test]
fn undying_bite_does_not_slow_debuff_immune_enemy() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [undying, axe]) = TestServer::arena([
        me().at(RIVER).level(15).max_abilities().shard(),
        Seat::dire(Hero::AXE)
            .at(east(RIVER, 200))
            .level(15)
            .max_abilities()
            .item("item_black_king_bar"),
    ])
    .preset(RulePreset::SoloMid)
    .seed(1)
    .build();

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.expect_status(axe, Sf::MAGIC_IMMUNE);
    let ms0 = s.view(axe).move_speed;
    s.hero(undying)
        .try_cast_on(Ab::UNDYING_BITE, axe)
        .allow_rejected();
    s.advance(0.5.s());
    assert_eq!(s.view(axe).move_speed, ms0);
}

/// Dota starts Ceaseless Dirge on cooldown. The fresh ability book in
/// `crates/dotaoss_server/src/game/systems/spawn.rs:245` leaves the innate ready.
#[test]
fn dotaoss_bug_ceaseless_dirge_starts_on_cooldown() {
    use dotaoss_proto::DamageKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [undying, sven]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(7).passive(),
        Seat::dire(HeroId::SVEN).east(150).passive(),
    ])
    .build();
    s.hit(sven, undying, 5000, DamageKind::Pure);
    s.advance(166.ms());
    s.observe(undying).alive.assert_false();
    s.advance(3.s());
    s.observe(undying).alive.assert_false();
}

/// Dota applies Bite's silence after Undying lunges.
#[test]
fn dotaoss_bug_undying_bite_silences_after_the_lunge() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [undying, sven]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).shard().passive(),
        Seat::dire(HeroId::SVEN).east(250).passive(),
    ])
    .facing_each_other()
    .build();
    s.hero(undying).cast_on(Ab::UNDYING_BITE, sven).until_cast();
    s.advance(66.ms());
    s.observe(sven).silenced.assert_false();
    s.advance(333.ms());
    s.observe(sven).silenced.assert_true();
}
