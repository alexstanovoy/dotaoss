//! Meepo (`npc_dota_hero_meepo`) Dota 7.42a end-to-end tests.

use std::time::Duration;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EntityId, Fixed, HeroId, ItemId,
    ItemSlot, MAX_CHEAT_HIT_DAMAGE, Order, StatusFlags as Sf, TalentSlot, Target, Team, UnitKind,
    Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east, arena_offset,
};

use super::{
    ab_amounts, ad_duel, arena_facing, arena_passive, dire, passive_vs_pudge, rad, wait_ab_hit,
};

fn meepo_clones(s: &TestServer, seat: SeatHandle) -> Vec<UnitHandle> {
    let main_id = s.try_view(seat).map(|u| u.id);
    let mut ids: Vec<_> = s
        .view_of(seat)
        .units()
        .filter(|u| u.hero == Some(HeroId::MEEPO) && u.team == seat.team() && Some(u.id) != main_id)
        .map(|u| u.id)
        .collect();
    ids.sort_by_key(|id| id.idx);
    ids.into_iter().map(|id| s.unit_handle(seat, id)).collect()
}

fn wait_clones(s: &mut TestServer, meepo: SeatHandle, n: u8) -> Vec<UnitHandle> {
    s.wait_until(0.5.s(), "Meepo clones spawn", |s| {
        meepo_clones(s, meepo).len() == usize::from(n)
    });
    meepo_clones(s, meepo)
}

fn meepo_passive(
    dx: i32,
    level: u8,
    skills: &[(Ab, u8)],
    clones: u8,
) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [meepo, foe]) = passive_vs_pudge(HeroId::MEEPO, level, skills, dx);
    if clones > 0 {
        s.hero(meepo).learn(Ab::DIVIDED_WE_STAND, clones);
        wait_clones(&mut s, meepo, clones);
    }
    (s, [meepo, foe])
}

#[test]
fn meepo_kit_follows_the_6997_slots_and_draft_pool() {
    let (mut s, [meepo, _]) = meepo_passive(400, 12, &[], 1);
    assert_eq!(
        s.view(meepo).ability_bar(),
        [Ab::EARTHBIND, Ab::POOF, Ab::RANSACK, Ab::DIVIDED_WE_STAND]
    );
    s.hero(meepo).scepter().shard();
    s.advance(0.1.s());
    assert!(s.view(meepo).ability_bar().contains(&Ab::MEEPO_PETRIFY));
    let clone = meepo_clones(&s, meepo)[0];
    s.unit(clone).at(arena_east(80)).hold();
    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, clone)
        .until_cast();
    assert!(s.view(meepo).ability_bar().contains(&Ab::FLING_RELEASE));
    let pool = dotaoss_core::draftable_kit(HeroId::MEEPO).expect("draft pool");
    assert_eq!(
        (pool.basics, pool.ultimate),
        ([Ab::EARTHBIND, Ab::POOF, Ab::RANSACK], Ab::DIVIDED_WE_STAND)
    );
    assert!(dotaoss_core::is_hero_innate(Ab::GEOMANCY));
}

#[test]
fn earthbind_roots_where_it_lands() {
    let (mut s, [meepo, foe]) = meepo_passive(600, 7, &[(Ab::EARTHBIND, 4)], 0);
    let foe_pos = s.view(foe).pos;
    s.hero(meepo).cast_on(Ab::EARTHBIND, foe_pos).until_cast();
    s.expect_no_effect(foe, Ef::EARTHBIND);
    s.wait_effect(foe, Ef::EARTHBIND);
    s.expect_status(foe, Sf::ROOTED);
    s.wait_effect_end(foe, Ef::EARTHBIND);
}

#[test]
fn earthbind_breaks_a_teleport_it_catches() {
    let (mut s, [meepo, foe]) = meepo_passive(300, 3, &[(Ab::EARTHBIND, 1)], 0);
    let tower = s.nearest_tower(foe, Team::Dire, ARENA_WEST);
    let to = s.unit_view(tower).pos + Vec2::from_ints(120, 0);
    s.hero(foe)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, false)
        .order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(to),
        });
    s.wait_until(1.s(), "foe channels TP scroll", |s| {
        !s.view_of(foe).teleports.is_empty()
    });

    let foe_pos = s.view(foe).pos;
    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, foe_pos)
        .until_effect(foe, Ef::EARTHBIND);
    s.expect_status(foe, Sf::ROOTED);
    assert!(s.view_of(foe).teleports.is_empty());
}

#[test]
fn poof_burns_where_meepo_leaves_and_where_it_lands_across_the_map() {
    let (mut s, [meepo, foe]) = meepo_passive(200, 10, &[(Ab::POOF, 4)], 1);
    let clone = meepo_clones(&s, meepo)[0];
    let far = arena_east(-4500);
    s.unit(clone).at(far).hold();
    let other = s.spawn_demo_melee_creep(meepo, Team::Dire, far + Vec2::from_ints(150, 0));

    let log = s.measure(meepo, |s| {
        s.hero(meepo).cast_on(Ab::POOF, clone).until_cast();
        s.wait_until(2.s(), "Meepo poofs across map", |s| {
            s.view(meepo).pos.within(far, Fixed::from_int(300))
        });
    });
    log.damaged(foe).by_ability(Ab::POOF).assert_any();
    log.damaged(other).by_ability(Ab::POOF).assert_any();
}

#[test]
fn ransack_steals_from_the_target_and_heals_every_meepo() {
    let (mut s, [meepo, foe]) = meepo_passive(150, 10, &[(Ab::RANSACK, 4)], 2);
    s.hero(foe).item(ItemId::HEART);
    let clones = meepo_clones(&s, meepo);
    assert_eq!(clones.len(), 2);
    let foe_pos = s.view(foe).pos;
    s.unit(clones[0])
        .at(foe_pos - Vec2::from_ints(120, 0))
        .hold();
    s.unit(clones[1]).at(arena_east(-400)).hold();

    s.hero(foe).damage_on(meepo, 400, DamageKind::Pure);
    for &c in &clones {
        s.hero(foe).damage_on(c, 400, DamageKind::Pure);
    }
    let hp_before = [
        s.view(meepo).hp,
        s.unit_view(clones[0]).hp,
        s.unit_view(clones[1]).hp,
    ];
    let mark = s.checkpoint();
    s.unit(clones[0]).attack(foe);
    wait_ab_hit(&mut s, meepo, mark, foe, Ab::RANSACK, 2.s());
    s.unit(clones[0]).hold();
    assert!(
        ab_amounts(&s, meepo, mark, foe, Ab::RANSACK)[0] >= 16
            && s.view(meepo).hp >= hp_before[0] + 16
            && s.unit_view(clones[0]).hp >= hp_before[1] + 16
            && s.unit_view(clones[1]).hp >= hp_before[2] + 16
    );
}

#[test]
fn three_clones_mirror_the_b17_items_and_share_dagons_cooldown() {
    let (mut s, [meepo, foe]) = meepo_passive(400, 20, &[], 3);
    s.hero(meepo)
        .items(&[
            ItemId::PHASE_BOOTS,
            ItemId::DAGON,
            ItemId::HAND_OF_MIDAS,
            ItemId::ENERGY_BOOSTER,
        ])
        .move_item_to(ItemId::ENERGY_BOOSTER, ItemSlot(6));
    s.advance(0.1.s());

    let clones = meepo_clones(&s, meepo);
    assert_eq!(clones.len(), 3);
    let main_ids: Vec<_> = [0, 1, 2, 6]
        .into_iter()
        .map(|slot| s.view(meepo).items[slot].map(|it| it.id))
        .collect();
    for &c in &clones {
        let cv = s.unit_view(c);
        for (i, slot) in [0, 1, 2, 6].into_iter().enumerate() {
            assert_eq!(cv.items[slot].map(|it| it.id), main_ids[i]);
        }
        assert!(cv.town_portal.is_some());
    }

    let foe_pos = s.view(foe).pos;
    s.unit(clones[0])
        .at(foe_pos - Vec2::from_ints(300, 0))
        .hold()
        .use_item_on(ItemId::DAGON, foe)
        .until_hit();
    let cd = s.view(meepo).item_cooldown(ItemId::DAGON);
    assert!(cd > 10.s());
    for &c in &clones {
        // On the 30 Hz tick grid the duration is exact.
        assert_eq!(
            s.unit_view(c).item_cooldown(ItemId::DAGON),
            cd,
            "clone Dagon CD"
        );
    }

    let drop_spot = arena_east(50);
    s.hero(meepo).drop_item(ItemId::PHASE_BOOTS, drop_spot);
    let loot = s.view_of(meepo).loot[0].id;
    s.unit(clones[0])
        .at(drop_spot)
        .hold()
        .try_order(Order::Take {
            target: Target::Unit(loot),
        })
        .expect_any_rejected();
}

#[test]
fn killing_any_meepo_kills_all_four_for_one_kill_and_one_bounty() {
    let (ctrl_gold, ctrl_xp) = {
        let (mut s, [meepo, foe]) = meepo_passive(300, 20, &[], 0);
        s.kill_credited(foe, meepo);
        s.wait_death(meepo);
        let p = s.player(foe);
        (p.gold.expect("foe gold"), p.xp)
    };

    for victim_idx in 0..4usize {
        let (mut s, [meepo, foe]) = meepo_passive(300, 20, &[], 3);
        let mut bodies = vec![s.unit_handle(meepo, s.view(meepo).id)];
        bodies.extend(meepo_clones(&s, meepo));
        assert_eq!(bodies.len(), 4);

        let deaths = s
            .measure(meepo, |s| {
                s.kill_credited(foe, bodies[victim_idx]);
                s.wait_death(meepo);
            })
            .deaths()
            .count();

        assert!(meepo_clones(&s, meepo).is_empty());
        assert_eq!(
            (
                s.player(meepo).deaths,
                s.player(foe).kills,
                deaths,
                s.player(foe).xp
            ),
            (1, 1, 1, ctrl_xp)
        );
        assert_eq!(s.player(foe).gold.expect("gold"), ctrl_gold);
    }
}

#[test]
fn an_aegis_brings_the_main_back_and_its_clones_with_it() {
    let (mut s, [meepo, foe]) = meepo_passive(300, 20, &[], 3);
    s.hero(meepo).item("item_aegis");
    let clone = meepo_clones(&s, meepo)[2];

    s.kill_credited(foe, clone);
    s.wait_death(meepo);
    assert_eq!((s.player(meepo).deaths, s.player(foe).kills), (0, 0));
    s.wait_for_respawn(meepo, 6.5.s());
    wait_clones(&mut s, meepo, 3);
}

#[test]
fn a_kill_beside_a_lone_clone_pays_the_seat_its_experience() {
    let (mut s, [meepo, _]) = meepo_passive(4000, 10, &[], 1);
    let clone = meepo_clones(&s, meepo)[0];
    let near = arena_east(-3000);
    s.unit(clone).at(near).hold();
    let enemy = s.spawn_demo_melee_creep(meepo, Team::Dire, near + Vec2::from_ints(120, 0));

    let xp_before = s.player(meepo).xp;
    s.hero(meepo).item(ItemId::DAGON_5).refresh_hero(true, true);
    s.unit(clone)
        .use_item_on(ItemId::DAGON_5, enemy)
        .until_hit();
    s.wait_gone(enemy);
    assert!(s.player(meepo).xp > xp_before);
}

#[test]
fn clones_follow_the_main_s_level_and_ranks() {
    let (mut s, [meepo, _]) = meepo_passive(4000, 10, &[(Ab::EARTHBIND, 1)], 1);
    let clone = meepo_clones(&s, meepo)[0];
    s.hero(meepo)
        .level(12)
        .learn(Ab::EARTHBIND, 2)
        .learn(Ab::POOF, 2)
        .learn(Ab::RANSACK, 1);
    s.advance(0.1.s());
    let cv = s.unit_view(clone);
    assert_eq!(
        (
            cv.level,
            cv.ability_level(Ab::EARTHBIND),
            cv.ability_level(Ab::POOF),
            cv.max_hp
        ),
        (12, Some(3), Some(2), s.view(meepo).max_hp)
    );
}

#[test]
fn scepter_dig_makes_an_invulnerable_stone_that_restores_health() {
    let (mut s, [meepo, foe]) = meepo_passive(300, 12, &[], 0);
    s.hero(meepo).scepter();
    s.advance(0.1.s());
    assert_eq!(s.view(meepo).ability_level(Ab::MEEPO_PETRIFY), Some(1));

    s.hero(foe).damage_on(meepo, 900, DamageKind::Pure);
    let hp_before = s.view(meepo).hp;
    s.hero(meepo).cast(Ab::MEEPO_PETRIFY).until_cast();
    s.expect_effect(meepo, Ef::MEEPO_PETRIFY);
    s.expect_status(meepo, Sf::INVULNERABLE);
    s.wait_effect_end(meepo, Ef::MEEPO_PETRIFY);
    assert!(s.view(meepo).hp > hp_before + 300);
}

#[test]
fn the_shard_pick_up_spends_its_mana_and_cooldown_and_the_throw_keeps_to_its_range() {
    let (mut s, [meepo, _]) = meepo_passive(600, 11, &[], 2);
    let carried = meepo_clones(&s, meepo)[0];
    s.unit(carried).at(arena_east(80)).hold();

    s.hero(meepo)
        .try_cast_on(Ab::DIVIDED_WE_STAND, carried)
        .allow_rejected();
    s.advance(0.15.s());
    s.expect_no_effect(carried, Ef::FLING_CARRIED);

    s.hero(meepo).shard();
    let mp0 = s.view(meepo).mana;
    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, carried)
        .until_cast();
    assert_eq!(mp0 - s.view(meepo).mana, 40);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(meepo)
            .ability_cooldown_remaining(Ab::DIVIDED_WE_STAND),
        20.s(),
        "rank 2 Shard DWS CD"
    );
    s.expect_effect(carried, Ef::FLING_CARRIED);
    s.expect_status(carried, Sf::STUNNED);

    let from = s.view(meepo).pos;
    s.hero(meepo)
        .cast_on(Ab::FLING_RELEASE, from + Vec2::from_ints(3000, 0))
        .until_cast();
    assert!(s.unit_view(carried).pos.within(from, Fixed::from_int(200)));
    s.wait_effect_end(carried, Ef::FLING_CARRIED);
    let landed = s.unit_view(carried).pos;
    assert!(
        landed.within(from, Fixed::from_int(800)) && !landed.within(from, Fixed::from_int(500))
    );
}

#[test]
fn a_thrown_meepo_hurts_and_slows_and_an_unthrown_one_is_set_down_after_its_hold() {
    let (mut s, [meepo, foe]) = meepo_passive(400, 11, &[], 2);
    s.hero(meepo).shard();
    let clones = meepo_clones(&s, meepo);
    s.unit(clones[0]).at(arena_east(80)).hold();

    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, clones[0])
        .until_cast();
    let foe_pos = s.view(foe).pos;
    s.measure(meepo, |s| {
        s.hero(meepo)
            .cast_on(Ab::FLING_RELEASE, foe_pos)
            .until_effect(foe, Ef::FLING_SLOW);
    })
    .damaged(foe)
    .assert_any();

    s.hero(meepo).refresh_hero(true, true);
    s.unit(clones[1]).at(arena_east(100)).hold();
    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, clones[1])
        .until_cast();
    s.expect_effect(clones[1], Ef::FLING_CARRIED);
    s.wait_effect_end(clones[1], Ef::FLING_CARRIED);
    s.expect_no_status(clones[1], Sf::STUNNED);
}

#[test]
fn divided_we_stand_is_learned_at_three_ten_seventeen_and_twenty_four() {
    let def = dotaoss_core::ability_def(Ab::DIVIDED_WE_STAND).unwrap();
    assert_eq!(def.max_level, 4);
    assert_eq!(
        (0..4)
            .map(|r| dotaoss_core::level_floor(def, r))
            .collect::<Vec<_>>(),
        [3, 10, 17, 24]
    );

    let (mut s, [meepo, _]) = meepo_passive(400, 2, &[], 0);
    assert_eq!(
        s.view(meepo).ability(Ab::DIVIDED_WE_STAND).learnable,
        Some(false)
    );
    s.hero(meepo).level(3);
    assert_eq!(
        s.view(meepo).ability(Ab::DIVIDED_WE_STAND).learnable,
        Some(true)
    );
    s.hero(meepo).level(24).learn(Ab::DIVIDED_WE_STAND, 4);
    wait_clones(&mut s, meepo, 4);
}

#[test]
fn meepo_geomancy_grants_land_movespeed_and_respects_break() {
    let (mut s, [meepo, _]) = meepo_passive(400, 1, &[], 0);
    s.hero(meepo).at(ARENA_WEST).hold();
    let ms_active = s.view(meepo).move_speed;
    s.break_passives(meepo, 4.s());
    assert!(ms_active > s.view(meepo).move_speed);
}

#[test]
fn the_poof_talent_shortens_its_cast_point_by_three_quarters_of_a_second() {
    let measure = |talent: bool| {
        let (mut s, [meepo, _]) = meepo_passive(3000, 25, &[(Ab::POOF, 4)], 0);
        if talent {
            s.hero(meepo).talent(TalentSlot(6));
        }
        let t0 = s.game_time();
        s.hero(meepo).cast_on(Ab::POOF, meepo).until_cast();
        s.game_time() - t0
    };
    // Poof takes 1.5s. The talent reduces it to 0.75s, rounded up to 23 frames.
    assert_eq!(
        dotaoss_scenarios::frames(measure(false) - measure(true)),
        45 - 23
    );
}

#[test]
fn the_earthbind_talent_makes_attacks_on_the_netted_unit_true_strikes() {
    for talent in [false, true] {
        let (mut s, [meepo, wr]) = arena_facing([
            rad(HeroId::MEEPO, 20, &[(Ab::EARTHBIND, 4)])
                .items(["item_hyperstone", "item_hyperstone"]),
            dire(HeroId::WINDRUNNER, 200, 7, &[(Ab::WINDRUN, 4)]),
        ]);
        if talent {
            s.hero(meepo).talent(TalentSlot(5));
        }
        s.hero(wr)
            .disarm_self(15.s())
            .cast(Ab::WINDRUN)
            .until_cast();
        let wr_pos = s.view(wr).pos;
        s.hero(meepo)
            .cast_on(Ab::EARTHBIND, wr_pos)
            .until_effect(wr, Ef::EARTHBIND);

        let hits = s
            .measure(meepo, |s| {
                s.hero(meepo).attack(wr);
                s.advance(1.5.s());
            })
            .damaged(wr)
            .by_attack()
            .count();
        assert_eq!(hits > 0, talent);
    }
}

#[test]
fn the_seat_s_client_takes_meepo_s_clones_beside_its_one_hero() {
    let (s, [meepo, _]) = meepo_passive(
        400,
        25,
        &[(Ab::EARTHBIND, 4), (Ab::POOF, 4), (Ab::RANSACK, 4)],
        4,
    );
    assert_eq!(s.view(meepo).hero, Some(HeroId::MEEPO));
    assert_eq!(
        s.view_of(meepo)
            .units()
            .filter(|u| u.hero == Some(HeroId::MEEPO))
            .count(),
        5
    );
}

#[test]
fn meepo_clone_has_shard_fling_and_double_inherits_scepter_and_moon_shard() {
    let (mut s, [meepo, _]) = meepo_passive(600, 12, &[], 2);
    let [thrower, carried] = meepo_clones(&s, meepo)[..] else {
        panic!("two clones");
    };
    s.unit(thrower).at(arena_east(120)).hold();
    s.unit(carried).at(arena_east(200)).hold();

    let speed_before = s.unit_view(thrower).attack_speed;
    s.hero(meepo)
        .shard()
        .scepter()
        .item("item_moon_shard")
        .use_item_on("item_moon_shard", meepo)
        .until_completed();
    s.advance(0.1.s());

    assert_eq!(
        (
            s.unit_view(thrower).attack_speed - speed_before,
            s.unit_view(thrower).ability_level(Ab::MEEPO_PETRIFY)
        ),
        (dotaoss_core::MOON_SHARD_CONSUMED_AS, Some(1))
    );

    s.unit(thrower)
        .cast_on(Ab::DIVIDED_WE_STAND, carried)
        .until_cast();
    s.expect_effect(carried, Ef::FLING_CARRIED);
    assert!(
        s.unit_view(thrower)
            .ability_bar()
            .contains(&Ab::FLING_RELEASE)
    );
}

#[test]
fn meepo_poof_targets_own_illusion() {
    let (mut s, [meepo, _]) = meepo_passive(5000, 10, &[(Ab::POOF, 1)], 0);
    let illusion = s.spawn_manta_illusions(meepo)[0];
    let far = arena_east(-3000);
    s.unit(illusion).at(far).hold();

    s.hero(meepo).cast_on(Ab::POOF, illusion).until_cast();
    s.wait_until(2.5.s(), "Meepo poofs to own illusion", |s| {
        s.view(meepo).pos.within(far, Fixed::from_int(300))
    });
}

#[test]
fn wraith_delay_breaks_meepo_linked_death() {
    for struck in 0..2usize {
        let (mut s, [meepo, foe, _]) = TestServer::arena([
            rad(HeroId::MEEPO, 18, &[(Ab::DIVIDED_WE_STAND, 3)]),
            Seat::dire(HeroId::PUDGE).east(2500),
            Seat::rad(HeroId::WRAITH_KING).offset(200, 200).scepter(),
        ])
        .passive()
        .build();
        let mut bodies = vec![s.unit_handle(meepo, s.view(meepo).id)];
        bodies.extend(wait_clones(&mut s, meepo, 3));

        s.kill_credited(foe, bodies[struck]);
        s.wait_effect(bodies[struck], Ef::WRAITH_DELAY);
        assert!(
            bodies.iter().all(|&b| s.try_unit_view(b).is_some()) && s.player(meepo).deaths == 0
        );

        s.wait_for_death(meepo, 9.s());
        assert!(meepo_clones(&s, meepo).is_empty());
        assert_eq!((s.player(meepo).deaths, s.player(foe).kills), (1, 1));
    }
}

#[test]
fn meepo_clone_death_credits_duel_finger_flesh_heap_and_centers_xp_on_clone() {
    let cluster = arena_offset(0, 2500);
    let (mut s, [meepo, pudge, lion, duelist, beside_main]) = TestServer::arena([
        rad(HeroId::MEEPO, 18, &[(Ab::DIVIDED_WE_STAND, 3)]),
        Seat::dire(HeroId::PUDGE).at(cluster + Vec2::from_ints(150, -150)),
        Seat::dire(HeroId::LION)
            .at(cluster + Vec2::from_ints(200, 200))
            .level(6)
            .learn(Ab::FINGER_OF_DEATH, 1),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .at(cluster + Vec2::from_ints(100, 0))
            .level(6)
            .learn(Ab::DUEL, 1),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .passive()
    .build();
    let clone = wait_clones(&mut s, meepo, 3)[1];
    s.unit(clone).at(cluster).hold();

    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, clone).until_hit();
    s.hero(duelist)
        .cast_on(Ab::DUEL, clone)
        .until_effect(clone, Ef::DUEL);

    let (xp_lion0, xp_axe0) = (s.player(lion).xp, s.player(beside_main).xp);
    s.kill_credited(pudge, clone);
    s.wait_death(meepo);

    assert_eq!(
        (
            s.view(lion)
                .effect_stacks(Ef::LION_FINGER_OF_DEATH_KILL_COUNTER),
            s.view(pudge).effect_stacks(Ef::FLESH_HEAP),
            s.player(meepo).deaths
        ),
        (Some(1), Some(1), 1)
    );
    s.expect_effect(duelist, Ef::DUEL_DAMAGE_BOOST);
    assert!(s.player(lion).xp > xp_lion0 && s.player(beside_main).xp == xp_axe0);
}

#[test]
fn clone_death_gives_main_meepo_the_permanent_brain_drain_loss() {
    let (mut s, [meepo, silencer]) = TestServer::arena([
        rad(HeroId::MEEPO, 4, &[(Ab::DIVIDED_WE_STAND, 1)]),
        Seat::dire(HeroId::SILENCER).east(3500),
    ])
    .fixed_respawn(0.5.s())
    .passive()
    .build();
    let clone = wait_clones(&mut s, meepo, 1)[0];
    let sil_pos = s.view(silencer).pos;
    s.unit(clone).at(sil_pos - Vec2::from_ints(120, 0)).hold();
    let int_before = s.view(meepo).attributes.intelligence;

    s.kill_credited(silencer, clone);
    s.wait_death(meepo);
    s.expect_effect(silencer, Ef::BRAIN_DRAIN_GAIN);
    s.wait_respawn(meepo);
    s.expect_effect(meepo, Ef::BRAIN_DRAIN_LOSS);
    assert!(s.view(meepo).attributes.intelligence < int_before);
}

#[test]
fn clone_death_gives_main_meepo_banes_persistent_terror_stack() {
    let (mut s, [meepo, bane]) = TestServer::arena([
        rad(HeroId::MEEPO, 4, &[(Ab::DIVIDED_WE_STAND, 1)]),
        Seat::dire(HeroId::BANE).east(1000),
    ])
    .fixed_respawn(0.5.s())
    .passive()
    .build();
    let clone = wait_clones(&mut s, meepo, 1)[0];
    s.kill_credited(bane, clone);
    s.wait_death(meepo);
    s.wait_respawn(meepo);
    s.expect_effect(meepo, Ef::BANE_ICHOR_DEBUFF);
}

#[test]
fn killing_a_sibling_clone_resolves_the_duel_on_another_clone() {
    let (mut s, [meepo, lc, finisher]) = TestServer::arena([
        rad(HeroId::MEEPO, 11, &[(Ab::DIVIDED_WE_STAND, 2)]),
        dire(HeroId::LEGION_COMMANDER, 250, 6, &[(Ab::DUEL, 1)]),
        Seat::dire(HeroId::PUDGE).offset(250, 350),
    ])
    .passive()
    .build();
    let copies = wait_clones(&mut s, meepo, 2);
    let lc_pos = s.view(lc).pos;
    s.unit(copies[0])
        .at(lc_pos - Vec2::from_ints(100, 0))
        .hold();
    s.unit(copies[1]).at(arena_offset(250, 220)).hold();
    s.hero(lc).cast_on(Ab::DUEL, copies[0]).until_cast();
    s.expect_effect(lc, Ef::DUEL);

    s.kill_credited(finisher, copies[1]);
    s.wait_death(meepo);
    s.expect_no_effect(lc, Ef::DUEL);
    s.expect_effect(lc, Ef::DUEL_DAMAGE_BOOST);
}

#[test]
fn culling_a_clone_with_aegis_on_main_meepo_spends_cooldown_without_granting_armor() {
    let (mut s, [meepo, axe]) = arena_passive([
        rad(HeroId::MEEPO, 4, &[(Ab::DIVIDED_WE_STAND, 1)]).item("item_aegis"),
        dire(HeroId::AXE, 200, 6, &[(Ab::CULLING_BLADE, 1)]),
    ]);
    let clone = wait_clones(&mut s, meepo, 1)[0];
    let axe_pos = s.view(axe).pos;
    s.unit(clone).at(axe_pos - Vec2::from_ints(120, 0)).hold();
    s.set_hp(clone, 180);

    s.hero(axe).cast_on(Ab::CULLING_BLADE, clone).until_cast();
    s.wait_death(meepo);
    assert!(
        s.try_unit_view(clone).is_none()
            && s.view(axe).ability_cooldown_remaining(Ab::CULLING_BLADE) > 10.s()
    );
    s.expect_no_effect(axe, Ef::CULLING_BLADE_PERMANENT);
    s.expect_no_effect(axe, Ef::CULLING_BLADE_BOOST);
}

#[test]
fn closest_clone_credits_main_meepos_urn_or_vessel() {
    for item in [ItemId::URN_OF_SHADOWS, ItemId::SPIRIT_VESSEL] {
        let (mut s, [meepo, foe]) = meepo_passive(2500, 4, &[], 1);
        s.hero(meepo).item(item);
        let clone = meepo_clones(&s, meepo)[0];
        let foe_pos = s.view(foe).pos;
        s.unit(clone).at(foe_pos - Vec2::from_ints(120, 0)).hold();
        s.advance(0.1.s());
        assert_eq!(
            (
                s.view(meepo).item_charges(item),
                s.unit_view(clone).item_charges(item)
            ),
            (0, 0)
        );

        s.unit(clone)
            .hit(foe, MAX_CHEAT_HIT_DAMAGE, DamageKind::Pure);
        s.wait_death(foe);
        s.advance(0.1.s());
        assert_eq!(
            (
                s.view(meepo).item_charges(item),
                s.unit_view(clone).item_charges(item)
            ),
            (2, 2)
        );
    }
}

#[test]
fn poof_rejects_an_enemy_hero_illusion_owned_by_meepo() {
    let (mut s, [meepo, sd]) = arena_passive([
        rad(
            HeroId::MEEPO,
            4,
            &[(Ab::POOF, 1), (Ab::DIVIDED_WE_STAND, 1)],
        ),
        dire(HeroId::SHADOW_DEMON, 400, 4, &[(Ab::DISRUPTION, 1)]),
    ]);

    s.activate_lotus(meepo);
    s.hero(sd).cast_on(Ab::DISRUPTION, meepo).until_cast();
    let is_sd_copy = |u: &dotaoss_proto::UnitView| {
        u.hero == Some(HeroId::SHADOW_DEMON) && u.team == Team::Radiant
    };
    s.wait_until(4.5.s(), "SD illusion spawns", |s| {
        s.find_unit(meepo, is_sd_copy).is_some()
    });
    let copy = s.require_unit(meepo, is_sd_copy);
    s.unit(copy).at(arena_east(-1200)).hold();

    let before = s.view(meepo).pos;
    s.hero(meepo).try_cast_on(Ab::POOF, copy).allow_rejected();
    s.advance(2.s());
    s.observe(meepo).pos.assert_eq(before);
}

#[test]
fn drafted_poof_can_land_at_an_allied_creep_exactly_two_thousand_units_away() {
    let (mut s, [meepo, foe]) = ad_duel(
        vec![Ab::EARTHBIND, Ab::POOF, Ab::RANSACK, Ab::HEX],
        rad(HeroId::MEEPO, 6, &[(Ab::POOF, 1)]),
        5000,
        true,
    );

    let from = s.view(meepo).pos;
    let at = from + Vec2::from_ints(2000, 0);
    let far_pos = at + Vec2::from_ints(1, 0);
    let far = s.spawn_demo_melee_creep(meepo, Team::Radiant, far_pos);
    let enemy = s.spawn_demo_melee_creep(meepo, Team::Dire, from + Vec2::from_ints(1000, 0));
    s.hero(foe).control(far, ControlKind::Root, 15.s());
    s.hero(meepo).control(enemy, ControlKind::Root, 15.s());
    s.unit(far).at(far_pos).hold();

    s.hero(meepo)
        .try_cast_on(Ab::POOF, far_pos)
        .allow_rejected();
    s.advance(0.15.s());
    assert_eq!(s.view(meepo).pos, from);

    let manta = s.spawn_manta_illusions(meepo);
    for &extra in &manta[1..] {
        s.hero(meepo).destroy(extra);
    }
    s.unit(manta[0]).at(far_pos).hold();
    s.hero(foe).control(manta[0], ControlKind::Root, 15.s());
    s.hero(meepo).at(from).hold();
    for bad in [manta[0], far, enemy] {
        s.hero(meepo).try_cast_on(Ab::POOF, bad).allow_rejected();
        s.advance(0.15.s());
        assert_eq!(s.view(meepo).pos, from);
    }
    s.hero(meepo).destroy(manta[0]).destroy(far);

    let near = s.spawn_demo_melee_creep(meepo, Team::Radiant, at);
    s.hero(foe).control(near, ControlKind::Root, 15.s());
    s.unit(near).at(at).hold();
    let near_pos = s.unit_view(near).pos;
    let exact_from = near_pos - Vec2::from_ints(2000, 0);
    s.hero(meepo).at(exact_from).hold();
    assert_eq!(s.view(meepo).pos, exact_from);
    s.hero(meepo).cast_on(Ab::POOF, near).until_cast();
    s.wait_until(2.s(), "drafted Poof lands at 2000u allied creep", |s| {
        s.view(meepo).pos.within(near_pos, Fixed::from_int(100))
    });
}

#[test]
fn fling_partner_share_resolves_through_saves_without_feeding_fatal_bonds() {
    for mode in ["aphotic", "aeon", "plain"] {
        let (mut s, [meepo, warlock, abaddon, distant]) = TestServer::arena([
            rad(HeroId::MEEPO, 11, &[(Ab::DIVIDED_WE_STAND, 1)]).shard(),
            dire(HeroId::WARLOCK, 350, 7, &[(Ab::FATAL_BONDS, 4)]).item(ItemId::DAGON),
            rad(HeroId::ABADDON, 7, &[(Ab::APHOTIC_SHIELD, 4)]).offset(80, 150),
            Seat::rad(HeroId::LION).offset(120, -150),
        ])
        .passive()
        .build();
        let clone = wait_clones(&mut s, meepo, 1)[0];
        s.unit(clone).at(arena_east(80)).hold();
        s.hero(meepo).at(arena_east(-1200)).hold();

        s.hero(warlock).cast_on(Ab::FATAL_BONDS, clone).until_cast();
        s.expect_effect(clone, Ef::FATAL_BONDS);
        s.expect_effect(distant, Ef::FATAL_BONDS);
        s.expect_no_effect(meepo, Ef::FATAL_BONDS);
        s.hero(distant).at(arena_east(1200)).hold();
        s.hero(meepo).at(ARENA_WEST).hold();

        if mode == "aphotic" {
            s.hero(abaddon)
                .cast_on(Ab::APHOTIC_SHIELD, clone)
                .until_cast();
        } else if mode == "aeon" {
            s.hero(meepo).item(ItemId::AEON_DISK);
            s.advance(0.1.s());
            let drop_hp = (s.unit_view(clone).max_hp * 29 / 100) as u16;
            s.hero(warlock).damage_on(clone, drop_hp, DamageKind::Pure);
        }

        s.hero(meepo)
            .cast_on(Ab::DIVIDED_WE_STAND, clone)
            .until_cast();
        s.expect_effect(clone, Ef::FLING_CARRIED);

        let mark = s.checkpoint();
        s.hero(warlock)
            .use_item_on(ItemId::DAGON, meepo)
            .until_hit();
        let carrier_dmg = s.events_for(meepo).since(mark).damaged(meepo).amounts();
        // Dagon 1 splits 400 equally, then the carrier mitigates its half.
        assert_eq!(
            carrier_dmg,
            [(200 * (10000 - s.view(meepo).magic_resist_bp()) + 9999) / 10000]
        );
        let clone_dmg = s.events_for(meepo).since(mark).damaged(clone).amounts();
        match mode {
            "plain" => assert_eq!(clone_dmg, carrier_dmg),
            "aphotic" => assert!(clone_dmg.is_empty() || clone_dmg == [0]),
            _ => {
                assert!(clone_dmg.iter().sum::<i32>() < carrier_dmg[0] / 3);
                s.expect_effect(clone, Ef::AEON_DISK_BUFF);
            }
        }
        s.events_for(distant)
            .since(mark)
            .damaged(distant)
            .assert_none();
    }
}

#[test]
fn area_earthbind_and_poof_leave_dormant_root_and_damage_through_bkb() {
    let (mut s, [meepo, foe]) = meepo_passive(200, 10, &[(Ab::EARTHBIND, 4), (Ab::POOF, 4)], 1);

    s.hero(foe).spell_immune(0.8.s());
    let foe_pos = s.view(foe).pos;
    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, foe_pos)
        .until_effect(foe, Ef::EARTHBIND);
    s.expect_no_status(foe, Sf::ROOTED);
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.expect_status(foe, Sf::ROOTED);

    s.activate_bkb(foe);
    s.measure(meepo, |s| {
        s.hero(meepo).cast_on(Ab::POOF, meepo).until_cast();
    })
    .damaged(foe)
    .by_ability(Ab::POOF)
    .assert_any();
}

#[test]
fn divided_we_stand_apportions_flat_item_bonuses_across_meepo_bodies() {
    let (mut s, [meepo, _]) = meepo_passive(400, 10, &[], 1);
    let clone = meepo_clones(&s, meepo)[0];
    let (m0, c0) = {
        let (m, c) = (s.view(meepo), s.unit_view(clone));
        (
            (m.attack_speed, m.hp_regen, m.mana_regen),
            (c.attack_speed, c.hp_regen, c.mana_regen),
        )
    };

    s.hero(meepo)
        .item("item_hyperstone")
        .item("item_ring_of_health")
        .item("item_sobi_mask");
    s.advance(0.1.s());
    let (m1, c1) = (s.view(meepo), s.unit_view(clone));

    assert_eq!((m1.attack_speed - m0.0, c1.attack_speed - c0.0), (30, 30));
    let (d_m_hp, d_c_hp) = (m1.hp_regen - m0.1, c1.hp_regen - c0.1);
    let (d_m_mp, d_c_mp) = (m1.mana_regen - m0.2, c1.mana_regen - c0.2);
    assert!(d_m_hp > Fixed::ZERO && d_m_hp == d_c_hp && d_m_mp > Fixed::ZERO && d_m_mp == d_c_mp);
}

#[test]
fn meepo_geomancy_slows_enemies_when_attacking_from_the_river() {
    let river = Vec2::from_ints(8768, 9024);
    let (mut s, [meepo, axe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO).at(river),
        Seat::dire(HeroId::AXE).at(river + Vec2::from_ints(90, 0)),
    ])
    .build();
    s.hero(axe)
        .at(river + Vec2::from_ints(90, 0))
        .root_self(10.s())
        .disarm_self(10.s());
    s.hero(meepo).at(river).attack(axe).until_hit();
    assert!(s.view(axe).move_speed == Fixed::from_ratio(3087, 10));
}

#[test]
fn meepo_ransack_steals_only_sixty_percent_against_a_dark_troll() {
    let (mut s, [meepo, _]) = TestServer::arena([
        rad(HeroId::MEEPO, 6, &[(Ab::RANSACK, 3)]),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .with_spectator()
    .build();
    let (_, troll_pos) = s.spawn_camp_neutral(meepo, NeutralKind::DarkTroll);
    s.hero(meepo)
        .at(troll_pos + Vec2::from_ints(-105, 0))
        .stop();
    let troll = s.require_unit(meepo, |u| {
        u.neutral_creep == Some(NeutralKind::DarkTroll.id())
            && u.pos.within(troll_pos, Fixed::from_int(300))
    });
    let mark = s.checkpoint();
    s.hero(meepo).attack(troll);
    wait_ab_hit(&mut s, meepo, mark, troll, Ab::RANSACK, 1.5.s());
    assert_eq!(ab_amounts(&s, meepo, mark, troll, Ab::RANSACK)[0], 7);
}

#[test]
fn meepo_earthbind_roots_heroes_and_leaves_roshan_unbound() {
    let (mut s, [meepo, axe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO).learn(Ab::EARTHBIND, 1),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .with_spectator()
    .build();
    s.start_game();
    let rosh_pos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan spawned")
        .pos;
    s.hero(meepo).at(rosh_pos + Vec2::from_ints(405, 0)).stop();
    s.hero(axe)
        .at(rosh_pos + Vec2::from_ints(120, 0))
        .disarm_self(10.s())
        .stop();
    s.hero(meepo).cast_on(Ab::EARTHBIND, rosh_pos).until_cast();
    s.wait_status(axe, Sf::ROOTED);
    let rosh_bits = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan present")
        .statuses
        .bits;
    assert_eq!(rosh_bits & Sf::ROOTED, 0);
}

#[test]
fn meepo_earns_half_lane_experience_after_two_bodies_have_recently_farmed() {
    fn kill_ranged_creep(s: &mut TestServer, meepo: SeatHandle, use_clone: bool) -> i32 {
        let clone = meepo_clones(s, meepo)[0];
        let (at, other_at) = if use_clone {
            (s.unit_view(clone).pos, s.view(meepo).pos)
        } else {
            (s.view(meepo).pos, s.unit_view(clone).pos)
        };
        s.create_creeps(meepo, true, at);
        let creep = s.require_unit(meepo, |u| {
            u.kind == UnitKind::CreepRanged
                && u.team == Team::Dire
                && u.hp > 0
                && u.pos.within(at, Fixed::from_int(350))
        });
        assert!(
            !s.unit_view(creep)
                .pos
                .within(other_at, Fixed::from_int(1500))
        );
        s.hero(meepo).damage_on(creep, 290, DamageKind::Pure);
        let xp_before = s.player(meepo).xp;
        if use_clone {
            s.unit(clone).cast_on(Ab::POOF, clone);
        } else {
            s.hero(meepo).cast_on(Ab::POOF, meepo);
        }
        s.wait_for_unit_gone(creep, 2.5.s());
        s.player(meepo).xp - xp_before
    }

    let (mut s, [meepo, _]) = TestServer::arena([
        rad(
            HeroId::MEEPO,
            4,
            &[(Ab::DIVIDED_WE_STAND, 1), (Ab::POOF, 1)],
        ),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    wait_clones(&mut s, meepo, 1);
    s.hero(meepo).at(Vec2::from_ints(8400, 8400));
    let t0 = s.game_time();
    assert_eq!(kill_ranged_creep(&mut s, meepo, true), 69);
    let _ = kill_ranged_creep(&mut s, meepo, false);
    s.hero(meepo).refresh_hero(true, false);
    assert!(s.game_time() - t0 < 10.s() && kill_ranged_creep(&mut s, meepo, false) == 34);
}

#[test]
fn meepo_clone_cannot_reuse_disperser_while_the_main_item_is_cooling_down() {
    let (mut s, [meepo, _]) = TestServer::arena([
        rad(HeroId::MEEPO, 4, &[(Ab::DIVIDED_WE_STAND, 1)]).item(ItemId::DISPERSER),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    let clone = wait_clones(&mut s, meepo, 1)[0];
    s.hero(meepo)
        .use_item_on(ItemId::DISPERSER, meepo)
        .until_cast_within(1.s());
    assert!(s.view(meepo).item_cooldown(ItemId::DISPERSER) > Duration::ZERO);
    s.measure(meepo, |s| {
        s.unit(clone)
            .try_use_item_on(ItemId::DISPERSER, clone)
            .allow_rejected();
        s.advance(0.4.s());
    })
    .item_uses()
    .item(ItemId::DISPERSER)
    .assert_none();
}

#[test]
fn meepo_clone_does_not_copy_bottle_from_the_main_hero() {
    let (mut s, [meepo, _]) = TestServer::arena([
        rad(HeroId::MEEPO, 4, &[(Ab::DIVIDED_WE_STAND, 1)]).item(ItemId::BOTTLE),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    let clone = wait_clones(&mut s, meepo, 1)[0];
    assert!(!s.unit_view(clone).has_item(ItemId::BOTTLE));
}

#[test]
fn meepo_with_one_clone_burns_half_of_dispersers_mana_per_attack() {
    let (mut s, [meepo, foe]) = TestServer::arena([
        rad(HeroId::MEEPO, 4, &[(Ab::DIVIDED_WE_STAND, 1)]).item(ItemId::DISPERSER),
        Seat::dire(HeroId::SVEN).east(110),
    ])
    .build();
    s.hero(foe).disarm_self(10.s());
    let before = s.view(foe).mana;
    s.hero(meepo).attack(foe).until_hit_within(2.s());
    assert_eq!(before - s.view(foe).mana, 20);
}

#[test]
fn meepo_geomancy_grants_tree_hp_regen_near_trees() {
    let open = Vec2::from_ints(8192, 8192);
    let (mut s, [meepo, _]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO).at(open),
        Seat::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
    ])
    .passive()
    .build();
    assert!(
        s.session(meepo)
            .statics()
            .trees()
            .iter()
            .all(|t| !t.within(open, Fixed::from_int(250)))
    );
    s.advance(200.ms());
    let regen_open = s.view(meepo).hp_regen;

    let tree = s
        .session(meepo)
        .statics()
        .trees()
        .iter()
        .copied()
        .find(|t| t.within(ARENA_WEST, Fixed::from_int(1500)))
        .expect("a tree near ARENA_WEST");
    s.hero(meepo).at(tree + Vec2::from_ints(-80, 0)).hold();
    s.advance(200.ms());
    assert!(s.view(meepo).hp_regen >= regen_open + Fixed::from_ratio(9, 10));
}

/// Dota 7.42a: Meepo's Shard Divided We Stand shares the full post-mitigation Dagon hit with a
/// carried allied creep (Dagon 1: 400 Magical mitigated by Lv11 Meepo's MR -> Meepo and creep both
/// take the mitigated hit, taking the 550-HP melee creep down to 268).
#[test]
fn meepo_shard_divided_we_stand_shares_damage_with_carried_allied_creep() {
    let (mut s, [meepo, foe]) = meepo_passive(400, 11, &[], 1);
    s.hero(foe).item(ItemId::DAGON);
    s.hero(meepo).shard();
    let creep = s.spawn_demo_melee_creep(meepo, Team::Radiant, arena_east(150));
    s.advance(33.ms());
    let creep_hp0 = s.unit_view(creep).hp;
    let meepo_mr_bp = s.view(meepo).magic_resist_bp();
    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, creep)
        .until_cast();
    s.expect_effect(meepo, Ef::FLING_CARRIER);
    s.expect_effect(creep, Ef::FLING_CARRIED);

    let mark = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, meepo).until_hit();
    let expected_dmg = dotaoss_core::Damage::whole(400)
        .mitigate(DamageKind::Magical, Fixed::ZERO, meepo_mr_bp)
        .ceil();
    s.observe_damage_since(mark, meepo).assert_eq(expected_dmg);
    s.observe_unit(creep).hp.assert_eq(creep_hp0 - expected_dmg);
}

#[test]
fn meepo_shard_fling_travels_at_1000_speed_instead_of_instant_teleport() {
    let (mut s, [meepo, axe]) = TestServer::arena([
        rad(HeroId::MEEPO, 11, &[(Ab::DIVIDED_WE_STAND, 1)]).shard(),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();
    let clone = wait_clones(&mut s, meepo, 1)[0];
    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, clone)
        .until_effect(meepo, Ef::FLING_CARRIER);

    let axe_pos = s.view(axe).pos;
    s.hero(meepo)
        .face_toward(axe_pos)
        .cast_on(Ab::FLING_RELEASE, axe_pos)
        .until_cast();
    let cast_time = s.game_time();
    assert!(!s.unit_view(clone).pos.within(axe_pos, Fixed::from_int(100)));
    s.wait_until(1.4.s(), "flung clone reaches target", |s| {
        s.unit_view(clone).pos.within(axe_pos, Fixed::from_int(32))
    });
    // Fling starts moving after launch. It travels 600 units at 1000/s.
    assert_eq!(
        dotaoss_scenarios::frames(s.game_time() - cast_time),
        1 + 600 * 30 / 1000
    );
}

#[test]
fn meepo_divided_we_stand_apportions_item_proc_chance_across_clones() {
    let measure_mkb_procs = |ult_level: u8| -> (usize, usize) {
        let mut meepo_spec = Seat::rad(HeroId::MEEPO).level(21).items([
            "item_monkey_king_bar",
            "item_moon_shard",
            "item_moon_shard",
        ]);
        if ult_level > 0 {
            meepo_spec = meepo_spec.learn(Ab::DIVIDED_WE_STAND, ult_level);
        }
        let (mut s, [meepo, axe]) = TestServer::arena([
            meepo_spec,
            dire(HeroId::AXE, 120, 25, &[]).items([ItemId::HEART, ItemId::HEART]),
        ])
        .master_key([3; 32])
        .build();
        s.hold_and_disarm_all(&[axe], 45.s());

        let main_id: EntityId = s.view(meepo).id;
        for c in wait_clones(&mut s, meepo, ult_level) {
            s.unit(c).at(arena_east(-1500)).hold();
        }
        s.advance(200.ms());

        let log = s.measure(meepo, |s| {
            let mark = s.checkpoint();
            s.hero(meepo).attack(axe);
            s.wait_until(35.s(), "main Meepo completes >=40 attacks", |s| {
                s.events_for(meepo)
                    .since(mark)
                    .damaged(axe)
                    .by_source(main_id)
                    .by_attack()
                    .count()
                    >= 40
            });
        });
        (
            log.damaged(axe)
                .by_source(main_id)
                .by_item("item_monkey_king_bar")
                .count(),
            log.damaged(axe).by_source(main_id).by_attack().count(),
        )
    };

    let ((p1, h1), (p2, h2), (p4, h4)) = (
        measure_mkb_procs(0),
        measure_mkb_procs(1),
        measure_mkb_procs(3),
    );
    assert!(
        // Central 99.9% intervals for 40 MKB attempts with proc chance 80% / bodies.
        // Starting at zero misses, propagate P(hit on try n)=min(1,n*C), resetting
        // on hit, with C=0.75, 0.201547414, 0.055704043 for 80, 40 and 20 percent.
        (h1, h2, h4) == (40, 40, 40)
            && (26..=38).contains(&p1)
            && (11..=22).contains(&p2)
            && (4..=13).contains(&p4)
            && p2 < p1
            && p4 < p2,
        "1={p1}/{h1}, 2={p2}/{h2}, 4={p4}/{h4}"
    );
}

#[test]
fn meepo_earthbind_reveals_invisible_target() {
    let (mut s, [meepo, bh]) = TestServer::arena([
        rad(HeroId::MEEPO, 10, &[(Ab::EARTHBIND, 4)]),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .east(300)
            .item(ItemId::GLIMMER_CAPE),
    ])
    .immortal_heroes(true)
    .with_fog()
    .build();

    s.hero(bh)
        .use_item_on(ItemId::GLIMMER_CAPE, bh)
        .until_cast();
    s.wait_status(bh, Sf::INVISIBLE);

    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, arena_east(300))
        .until_cast();
    s.wait_status(bh, Sf::ROOTED);
    assert!(s.can_see(meepo, bh));
}

#[test]
fn meepo_receives_full_hero_kill_and_assist_xp_while_creep_xp_stays_divided() {
    // Live Dota 7.42a build 7029: hero kill/assist XP for a L11 victim is 1205 solo and
    // 602..=603 split 2 ways; Meepo receives 100% of his hero XP share even when multiple
    // Meepo bodies recently farmed creeps within xp_penalty_time (10s), while creep XP stays
    // divided by the number of recent earners.
    let (mut s, [meepo, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(11)
            .learn(Ab::DIVIDED_WE_STAND, 2)
            .at(ARENA_WEST),
        Seat::rad(HeroId::SVEN).level(11).at(arena_east(-4500)),
        Seat::dire(HeroId::AXE).level(11).at(arena_east(200)),
        Seat::dire(HeroId::TIDEHUNTER).level(11).at(arena_east(400)),
    ])
    .passive()
    .build();

    let clone1 = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    let clone2 = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 1);
    let far_c1 = arena_east(-2800);
    let far_c2 = arena_east(-4500) + Vec2::from_ints(0, 150);
    s.unit(clone1).at(far_c1).hold();
    s.unit(clone2).at(far_c2).hold();

    // Prime xp_penalty_time with 2 distinct Meepo bodies farming ranged creeps (69 XP base).
    let creep1 = s.spawn_demo_lane_creep(
        meepo,
        Team::Dire,
        UnitKind::CreepRanged,
        dotaoss_proto::CreepTier::Normal,
        far_c1 + Vec2::from_ints(120, 0),
    );
    s.advance(100.ms());
    let xp0 = s.observe(meepo).xp;
    s.unit(clone1).hit(creep1, 5000, DamageKind::Pure);
    s.wait_death(creep1);
    (s.observe(meepo).xp - xp0).assert_eq(69);

    let creep2 = s.spawn_demo_lane_creep(
        meepo,
        Team::Dire,
        UnitKind::CreepRanged,
        dotaoss_proto::CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, 0),
    );
    s.advance(100.ms());
    let xp1 = s.observe(meepo).xp;
    s.hero(meepo).hit(creep2, 5000, DamageKind::Pure);
    s.wait_death(creep2);
    (s.observe(meepo).xp - xp1).assert_eq(34);

    // Solo hero kill by main Meepo while 2-body creep penalty is active -> full 100% hero XP.
    let expected_solo = dotaoss_core::hero_kill_xp(dotaoss_core::rules::XP_THRESHOLDS[10], 0, 11);
    let xp2 = s.observe(meepo).xp;
    s.hero(meepo).hit(foe1, 5000, DamageKind::Pure);
    s.wait_death(foe1);
    (s.observe(meepo).xp - xp2).assert_eq(expected_solo);

    // Bring ally + clone1 into XP range of foe2 -> Meepo + clone count as 1 seat
    // sharing 50/50 with ally (each receives 100% of their half, NOT divided by clones).
    s.hero(ally).at(ARENA_WEST + Vec2::from_ints(0, 200)).hold();
    s.unit(clone1)
        .at(ARENA_WEST + Vec2::from_ints(0, -200))
        .hold();
    s.advance(100.ms());

    let xp_meepo_before = s.observe(meepo).xp;
    let xp_ally_before = s.observe(ally).xp;
    s.hero(ally).hit(foe2, 5000, DamageKind::Pure);
    s.wait_death(foe2);
    let expected_split = expected_solo / 2;
    (s.observe(meepo).xp - xp_meepo_before).assert_eq(expected_split);
    (s.observe(ally).xp - xp_ally_before).assert_eq(expected_split);
}

#[test]
fn meepo_lone_clone_hero_kill_grants_full_xp_and_records_penalty_window_for_creeps() {
    // Live Dota 7.42a build 7029: a lone clone killing an enemy hero far from main Meepo
    // grants 100% hero XP AND still records that clone into xp_penalty_time so a creep killed
    // by main Meepo immediately afterward within 10s receives 50% (divided by 2).
    let (mut s, [meepo, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(11)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .at(ARENA_WEST),
        Seat::dire(HeroId::AXE).level(11).at(arena_east(-2800)),
    ])
    .passive()
    .build();

    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    let far = arena_east(-2800);
    s.unit(clone).at(far + Vec2::from_ints(-150, 0)).hold();
    s.advance(100.ms());

    let expected_solo = dotaoss_core::hero_kill_xp(dotaoss_core::rules::XP_THRESHOLDS[10], 0, 11);
    let xp0 = s.observe(meepo).xp;
    s.unit(clone).hit(foe, 5000, DamageKind::Pure);
    s.wait_death(foe);
    (s.observe(meepo).xp - xp0).assert_eq(expected_solo);

    // Main Meepo far away kills a ranged creep within xp_penalty_time -> halved (34 of 69).
    let creep = s.spawn_demo_lane_creep(
        meepo,
        Team::Dire,
        UnitKind::CreepRanged,
        dotaoss_proto::CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, 0),
    );
    s.advance(100.ms());
    let xp1 = s.observe(meepo).xp;
    s.hero(meepo).hit(creep, 5000, DamageKind::Pure);
    s.wait_death(creep);
    (s.observe(meepo).xp - xp1).assert_eq(34);
}
