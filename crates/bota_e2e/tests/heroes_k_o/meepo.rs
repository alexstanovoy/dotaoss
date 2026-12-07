//! Meepo (`npc_dota_hero_meepo`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, ControlKind, DamageKind, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, Order, SlotId, StatusFlags, TalentSlot, Target, Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, UnitHandle, assert_duration_approx, ms, secs,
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

fn setup_meepo(dx: i32, level: u8, ranks: [u8; 3], clones: u8) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [meepo, foe]) =
        TestServer::arena_duel_held(HeroId::MEEPO, bota_proto::HeroId::PUDGE, dx);
    s.hero(meepo).level(level);
    if ranks[0] > 0 {
        s.hero(meepo).learn(AbilityId::EARTHBIND, ranks[0]);
    }
    if ranks[1] > 0 {
        s.hero(meepo).learn(AbilityId::POOF, ranks[1]);
    }
    if ranks[2] > 0 {
        s.hero(meepo).learn(AbilityId::RANSACK, ranks[2]);
    }
    if clones > 0 {
        s.hero(meepo).learn(AbilityId::DIVIDED_WE_STAND, clones);
        s.wait_until(secs(0.5), "Meepo clones spawn", |s| {
            meepo_clones(s, meepo).len() == usize::from(clones)
        });
    }
    (s, [meepo, foe])
}

fn kill_target_credited(s: &mut TestServer, killer: SeatHandle, target: UnitHandle) {
    while s.try_unit_view(target).is_some_and(|u| u.hp > 350) {
        s.hero(killer).damage_on(target, 300, DamageKind::Pure);
    }
    if let Some(pos) = s.try_unit_view(target).map(|u| u.pos) {
        let saved = s.view(killer).pos;
        s.hero(killer)
            .at(pos + Vec2::from_ints(180, 0))
            .hold()
            .item("item_dagon_5")
            .refresh_hero(true, true);
        s.hero(killer)
            .use_item_on("item_dagon_5", target)
            .until_hit();
        s.hero(killer).at(saved).hold();
    }
}

fn kill_unit_credited_by_unit(
    s: &mut TestServer,
    killer_seat: SeatHandle,
    killer: UnitHandle,
    target: SeatHandle,
) {
    while s.try_view(target).is_some_and(|u| u.hp > 350) {
        s.hero(killer_seat).damage_on(target, 300, DamageKind::Pure);
    }
    s.hero(killer_seat)
        .item("item_dagon_5")
        .refresh_hero(true, true);
    s.unit(killer)
        .use_item_on("item_dagon_5", target)
        .until_hit();
}

#[test]
fn meepo_kit_follows_the_6997_slots_and_draft_pool() {
    let (mut s, [meepo, _foe]) = setup_meepo(400, 12, [0, 0, 0], 1);
    let base_ids: Vec<AbilityId> = s.view(meepo).abilities.iter().map(|a| a.id).collect();
    assert_eq!(
        base_ids,
        [
            AbilityId::EARTHBIND,
            AbilityId::POOF,
            AbilityId::RANSACK,
            AbilityId::DIVIDED_WE_STAND,
        ]
    );
    s.hero(meepo).scepter().shard();
    s.advance(secs(0.1));
    assert!(
        s.view(meepo)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::MEEPO_PETRIFY),
        "Scepter surfaces Dig on the ability bar"
    );
    let clone = meepo_clones(&s, meepo)[0];
    s.unit(clone).at(ARENA_WEST + Vec2::from_ints(80, 0)).hold();
    s.hero(meepo)
        .cast_on(AbilityId::DIVIDED_WE_STAND, clone)
        .until_cast();
    assert!(
        s.view(meepo)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::FLING_RELEASE),
        "Shard pickup surfaces MegaMeepo Fling on the ability bar"
    );
    let pool = bota_core::draftable_kit(HeroId::MEEPO).expect("draft pool");
    assert_eq!(
        pool.basics,
        [AbilityId::EARTHBIND, AbilityId::POOF, AbilityId::RANSACK]
    );
    assert_eq!(pool.ultimate, AbilityId::DIVIDED_WE_STAND);
    assert!(bota_core::is_hero_innate(AbilityId::GEOMANCY));
}

#[test]
fn earthbind_roots_where_it_lands() {
    let (mut s, [meepo, foe]) = setup_meepo(600, 7, [4, 0, 0], 0);
    s.hold_and_disarm_all(&[meepo, foe], secs(10.0));

    let foe_pos = s.view(foe).pos;
    s.hero(meepo)
        .cast_on(AbilityId::EARTHBIND, foe_pos)
        .until_cast();
    assert!(
        !s.view(foe).has_effect(EffectId::EARTHBIND),
        "net is still in flight right after cast"
    );
    s.wait_for_effect(foe, EffectId::EARTHBIND, secs(1.2));
    assert!(s.view(foe).is_rooted());
    s.wait_for_effect_end(foe, EffectId::EARTHBIND, secs(2.5));
}

#[test]
fn earthbind_breaks_a_teleport_it_catches() {
    let (mut s, [meepo, foe]) = setup_meepo(300, 3, [1, 0, 0], 0);
    s.hold_and_disarm_all(&[meepo, foe], secs(15.0));

    let tower = s.nearest_tower(foe, Team::Dire, ARENA_WEST);
    let to = s.unit_view(tower).pos + Vec2::from_ints(120, 0);
    s.hero(foe)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, false);
    s.hero(foe).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(to),
    });
    s.wait_until(secs(1.0), "foe channels TP scroll", |s| {
        !s.view_of(foe).teleports.is_empty()
    });

    let foe_pos = s.view(foe).pos;
    s.hero(meepo)
        .cast_on(AbilityId::EARTHBIND, foe_pos)
        .until_cast();
    s.wait_for_effect(foe, EffectId::EARTHBIND, secs(1.0));
    assert!(s.view(foe).is_rooted());
    assert!(
        s.view_of(foe).teleports.is_empty(),
        "Earthbind must interrupt TP channel"
    );
}

#[test]
fn poof_burns_where_meepo_leaves_and_where_it_lands_across_the_map() {
    let (mut s, [meepo, foe]) = setup_meepo(200, 10, [0, 4, 0], 1);
    s.hold_and_disarm_all(&[meepo, foe], secs(15.0));
    let clone = meepo_clones(&s, meepo)[0];
    let far = ARENA_WEST + Vec2::from_ints(-4500, 0);
    s.unit(clone).at(far).hold();
    let other = s.spawn_demo_melee_creep(meepo, Team::Dire, far + Vec2::from_ints(150, 0));

    let mark = s.checkpoint();
    s.hero(meepo).cast_on(AbilityId::POOF, clone).until_cast();
    s.wait_until(secs(2.0), "Meepo poofs across map", |s| {
        s.view(meepo).pos.within(far, Fixed::from_int(300))
    });
    assert!(
        s.events_for(meepo)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::POOF))
            .count()
            >= 1,
        "Poof must deal departure damage"
    );
    assert!(
        s.events_for(meepo)
            .since(mark)
            .damaged_unit(other.id())
            .by(Inflictor::Ability(AbilityId::POOF))
            .count()
            >= 1,
        "Poof must deal arrival damage"
    );
}

#[test]
fn ransack_steals_from_the_target_and_heals_every_meepo() {
    let (mut s, [meepo, foe]) = setup_meepo(150, 10, [0, 0, 4], 2);
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(15.0))
        .item("item_heart");
    s.hero(meepo)
        .control(meepo, ControlKind::Disarm, secs(15.0));
    let clones = meepo_clones(&s, meepo);
    assert_eq!(clones.len(), 2);
    let clone = clones[0];
    let foe_pos = s.view(foe).pos;
    s.unit(clone).at(foe_pos - Vec2::from_ints(120, 0)).hold();
    s.unit(clones[1])
        .at(ARENA_WEST + Vec2::from_ints(-400, 0))
        .hold();

    // Hurt all 3 Meepos so Ransack heal is observable on every body.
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
    s.unit(clone).attack(foe);
    s.wait_until(secs(2.0), "clone procs Ransack on foe", |s| {
        s.events_for(meepo)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::RANSACK))
            .count()
            >= 1
    });
    s.unit(clone).hold();
    assert!(
        s.events_for(meepo)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::RANSACK))
            .amounts()[0]
            >= 16
    );
    assert!(s.view(meepo).hp >= hp_before[0] + 16, "main Meepo heals");
    assert!(
        s.unit_view(clones[0]).hp >= hp_before[1] + 16,
        "attacker clone heals"
    );
    assert!(
        s.unit_view(clones[1]).hp >= hp_before[2] + 16,
        "other clone heals"
    );
}

#[test]
fn three_clones_mirror_the_b17_items_and_share_dagons_cooldown() {
    let (mut s, [meepo, foe]) = setup_meepo(400, 20, [0, 0, 0], 3);
    s.hold_and_disarm_all(&[meepo, foe], secs(20.0));
    s.hero(meepo)
        .item(ItemId::PHASE_BOOTS)
        .item("item_dagon")
        .item("item_hand_of_midas")
        .item(ItemId::ENERGY_BOOSTER);
    s.hero(meepo)
        .move_item_to(ItemId::ENERGY_BOOSTER, ItemSlot(6));
    s.advance(secs(0.1));

    let clones = meepo_clones(&s, meepo);
    assert_eq!(clones.len(), 3);
    let main_ids: Vec<_> = [0usize, 1, 2, 6]
        .into_iter()
        .map(|slot| s.view(meepo).items[slot].map(|it| it.id))
        .collect();
    for &c in &clones {
        let cv = s.unit_view(c);
        for (i, slot) in [0usize, 1, 2, 6].into_iter().enumerate() {
            assert_eq!(cv.items[slot].map(|it| it.id), main_ids[i]);
        }
        assert!(cv.town_portal.is_some(), "clone has its own TP scroll");
    }

    // Clone 0 fires Dagon -> shared cooldown across main and all clones.
    let foe_pos = s.view(foe).pos;
    s.unit(clones[0])
        .at(foe_pos - Vec2::from_ints(300, 0))
        .hold();
    s.unit(clones[0]).use_item_on("item_dagon", foe).until_hit();
    let cd = s.view(meepo).item_cooldown("item_dagon");
    assert!(cd > secs(10.0), "main shares Dagon CD, got {cd:?}");
    for &c in &clones {
        assert_duration_approx(
            s.unit_view(c).item_cooldown("item_dagon"),
            cd,
            ms(100),
            "clone shares Dagon CD",
        );
    }

    // Clones cannot pick up ground items.
    let drop_spot = ARENA_WEST + Vec2::from_ints(50, 0);
    s.hero(meepo).drop_item(ItemId::PHASE_BOOTS, drop_spot);
    let loot = s.view_of(meepo).loot[0].id;
    s.unit(clones[0]).at(drop_spot).hold();
    s.unit(clones[0])
        .try_order(Order::Take {
            target: Target::Unit(loot),
        })
        .expect_any_rejected();
}

#[test]
fn killing_any_meepo_kills_all_four_for_one_kill_and_one_bounty() {
    // Control: 1 kill bounty when main Meepo dies alone (L20, 0 clones).
    let (ctrl_gold, ctrl_xp) = {
        let (mut s, [meepo, foe]) = setup_meepo(300, 20, [0, 0, 0], 0);
        s.hold_and_disarm_all(&[meepo, foe], secs(10.0));
        let main = s.unit_handle(meepo, s.view(meepo).id);
        kill_target_credited(&mut s, foe, main);
        s.wait_for_death(meepo, secs(1.0));
        let p = s.player(foe);
        (p.gold.expect("foe gold visible"), p.xp)
    };

    for victim_idx in 0..4usize {
        let (mut s, [meepo, foe]) = setup_meepo(300, 20, [0, 0, 0], 3);
        s.hold_and_disarm_all(&[meepo, foe], secs(15.0));
        let mut bodies = vec![s.unit_handle(meepo, s.view(meepo).id)];
        bodies.extend(meepo_clones(&s, meepo));
        assert_eq!(bodies.len(), 4);

        let mark = s.checkpoint();
        kill_target_credited(&mut s, foe, bodies[victim_idx]);
        s.wait_for_death(meepo, secs(1.0));

        assert!(meepo_clones(&s, meepo).is_empty(), "all clones gone");
        assert_eq!(s.player(meepo).deaths, 1);
        assert_eq!(s.player(foe).kills, 1);
        assert_eq!(
            s.events_for(meepo).since(mark).deaths().count(),
            1,
            "victim={victim_idx}: exactly one Died event for main"
        );
        // Gold may gain 1-2 passive ticks during Dagon setup, XP is exact.
        assert_eq!(
            s.player(foe).xp,
            ctrl_xp,
            "victim={victim_idx}: single XP bounty"
        );
        let got_gold = s.player(foe).gold.expect("foe gold");
        assert!(
            (got_gold - ctrl_gold).abs() <= 5,
            "victim={victim_idx}: single gold bounty ({got_gold} vs {ctrl_gold})"
        );
    }
}

#[test]
fn an_aegis_brings_the_main_back_and_its_clones_with_it() {
    let (mut s, [meepo, foe]) = setup_meepo(300, 20, [0, 0, 0], 3);
    s.hold_and_disarm_all(&[meepo, foe], secs(15.0));
    s.hero(meepo).item("item_aegis");
    let clone = meepo_clones(&s, meepo)[2];

    kill_target_credited(&mut s, foe, clone);
    s.wait_for_death(meepo, secs(1.0));
    assert_eq!(s.player(meepo).deaths, 0, "Aegis prevents death");
    assert_eq!(s.player(foe).kills, 0, "Aegis prevents enemy kill");
    s.wait_for_respawn(meepo, secs(6.5));
    s.wait_until(secs(0.5), "clones respawn with main", |s| {
        meepo_clones(s, meepo).len() == 3
    });
}

#[test]
fn a_kill_beside_a_lone_clone_pays_the_seat_its_experience() {
    let (mut s, [meepo, foe]) = setup_meepo(4000, 10, [0, 0, 0], 1);
    s.hold_and_disarm_all(&[meepo, foe], secs(15.0));
    let clone = meepo_clones(&s, meepo)[0];
    let near = ARENA_WEST + Vec2::from_ints(-3000, 0);
    s.unit(clone).at(near).hold();
    let enemy = s.spawn_demo_melee_creep(meepo, Team::Dire, near + Vec2::from_ints(120, 0));

    let xp_before = s.player(meepo).xp;
    s.hero(meepo).item("item_dagon_5").refresh_hero(true, true);
    s.unit(clone).use_item_on("item_dagon_5", enemy).until_hit();
    s.wait_for_unit_gone(enemy, secs(1.0));
    assert!(
        s.player(meepo).xp > xp_before,
        "kill beside lone clone must pay seat XP"
    );
}

#[test]
fn clones_follow_the_main_s_level_and_ranks() {
    let (mut s, [meepo, foe]) = setup_meepo(4000, 10, [1, 0, 0], 1);
    s.hold_and_disarm_all(&[meepo, foe], secs(10.0));
    let clone = meepo_clones(&s, meepo)[0];

    s.hero(meepo)
        .level(12)
        .learn(AbilityId::EARTHBIND, 2)
        .learn(AbilityId::POOF, 2)
        .learn(AbilityId::RANSACK, 1);
    s.advance(secs(0.1));
    let cv = s.unit_view(clone);
    assert_eq!(cv.level, 12);
    assert_eq!(cv.ability(AbilityId::EARTHBIND).level, Some(3));
    assert_eq!(cv.ability(AbilityId::POOF).level, Some(2));
    assert_eq!(cv.max_hp, s.view(meepo).max_hp);
}

#[test]
fn scepter_dig_makes_an_invulnerable_stone_that_restores_health() {
    let (mut s, [meepo, foe]) = setup_meepo(300, 12, [0, 0, 0], 0);
    s.hold_and_disarm_all(&[meepo, foe], secs(15.0));
    s.hero(meepo).scepter();
    s.advance(secs(0.1));
    assert_eq!(
        s.view(meepo).ability(AbilityId::MEEPO_PETRIFY).level,
        Some(1)
    );

    // Hurt Meepo so Dig's heal is observable.
    s.hero(foe).damage_on(meepo, 900, DamageKind::Pure);
    let hp_before = s.view(meepo).hp;
    s.hero(meepo).cast(AbilityId::MEEPO_PETRIFY).until_cast();
    assert!(s.view(meepo).has_effect(EffectId::MEEPO_PETRIFY));
    assert!(s.view(meepo).is_invulnerable());
    s.wait_for_effect_end(meepo, EffectId::MEEPO_PETRIFY, secs(5.0));
    assert!(
        s.view(meepo).hp > hp_before + 300,
        "Dig must restore significant health ({hp_before} -> {})",
        s.view(meepo).hp
    );
}

#[test]
fn the_shard_pick_up_spends_its_mana_and_cooldown_and_the_throw_keeps_to_its_range() {
    let (mut s, [meepo, foe]) = setup_meepo(600, 11, [0, 0, 0], 2);
    s.hold_and_disarm_all(&[meepo, foe], secs(20.0));
    let carried = meepo_clones(&s, meepo)[0];
    s.unit(carried)
        .at(ARENA_WEST + Vec2::from_ints(80, 0))
        .hold();

    // Without Shard, Divided We Stand is passive.
    let _ = s
        .hero(meepo)
        .try_cast_on(AbilityId::DIVIDED_WE_STAND, carried);
    s.advance(secs(0.15));
    assert!(!s.unit_view(carried).has_effect(EffectId::FLING_CARRIED));

    s.hero(meepo).shard();
    let mp0 = s.view(meepo).mana;
    s.hero(meepo)
        .cast_on(AbilityId::DIVIDED_WE_STAND, carried)
        .until_cast();
    let spent = mp0 - s.view(meepo).mana;
    assert!(
        (38..=40).contains(&spent),
        "Shard pickup costs 40 mana, spent {spent}"
    );
    assert_duration_approx(
        s.view(meepo)
            .ability_cooldown_remaining(AbilityId::DIVIDED_WE_STAND),
        secs(20.0),
        ms(200),
        "rank 2 Shard Divided We Stand CD is 20s",
    );
    assert!(s.unit_view(carried).has_effect(EffectId::FLING_CARRIED));
    assert!(s.unit_view(carried).is_stunned());

    let from = s.view(meepo).pos;
    let far = from + Vec2::from_ints(3000, 0);
    s.hero(meepo)
        .cast_on(AbilityId::FLING_RELEASE, far)
        .until_cast();
    // Rank 2 throws 700u at 1000 speed (~0.7s flight), still near origin right after cast.
    assert!(
        s.unit_view(carried).pos.within(from, Fixed::from_int(200)),
        "flung clone must still be in flight right after throw"
    );
    s.wait_for_unit_effect_end(carried, EffectId::FLING_CARRIED, secs(1.5));
    let landed = s.unit_view(carried).pos;
    assert!(
        landed.within(from, Fixed::from_int(800)) && !landed.within(from, Fixed::from_int(500)),
        "rank 2 throws ~700u max, landed at {landed:?} from {from:?}"
    );
}

#[test]
fn a_thrown_meepo_hurts_and_slows_and_an_unthrown_one_is_set_down_after_its_hold() {
    let (mut s, [meepo, foe]) = setup_meepo(400, 11, [0, 0, 0], 2);
    s.hold_and_disarm_all(&[meepo, foe], secs(20.0));
    s.hero(meepo).shard();
    let clones = meepo_clones(&s, meepo);
    let carried = clones[0];
    s.unit(carried)
        .at(ARENA_WEST + Vec2::from_ints(80, 0))
        .hold();

    s.hero(meepo)
        .cast_on(AbilityId::DIVIDED_WE_STAND, carried)
        .until_cast();
    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(meepo)
        .cast_on(AbilityId::FLING_RELEASE, foe_pos)
        .until_cast();
    s.wait_for_effect(foe, EffectId::FLING_SLOW, secs(1.2));
    assert!(s.events_for(meepo).since(mark).damaged(foe).count() >= 1);

    // Unthrown clone is set down after the 5-second hold.
    s.hero(meepo).refresh_hero(true, true);
    let other = clones[1];
    s.unit(other)
        .at(ARENA_WEST + Vec2::from_ints(100, 0))
        .hold();
    s.hero(meepo)
        .cast_on(AbilityId::DIVIDED_WE_STAND, other)
        .until_cast();
    assert!(s.unit_view(other).has_effect(EffectId::FLING_CARRIED));
    s.wait_for_unit_effect_end(other, EffectId::FLING_CARRIED, secs(5.6));
    assert!(!s.unit_view(other).is_stunned());
}

#[test]
fn divided_we_stand_is_learned_at_three_ten_seventeen_and_twenty_four() {
    let def = bota_core::ability_def(AbilityId::DIVIDED_WE_STAND).unwrap();
    assert_eq!(def.max_level, 4);
    let floors: Vec<u8> = (0..4)
        .map(|rank| bota_core::level_floor(def, rank))
        .collect();
    assert_eq!(floors, [3, 10, 17, 24]);

    // Protocol verification: L2 cannot learn DWS; L3 learns rank 1; L24 learns rank 4 -> 4 clones.
    let (mut s, [meepo, _foe]) =
        TestServer::arena_duel_held(HeroId::MEEPO, bota_proto::HeroId::PUDGE, 400);
    s.hero(meepo).level(2);
    assert_eq!(
        s.view(meepo).ability(AbilityId::DIVIDED_WE_STAND).learnable,
        Some(false)
    );
    s.hero(meepo).level(3);
    assert_eq!(
        s.view(meepo).ability(AbilityId::DIVIDED_WE_STAND).learnable,
        Some(true)
    );
    s.hero(meepo)
        .level(24)
        .learn(AbilityId::DIVIDED_WE_STAND, 4);
    s.wait_until(secs(0.5), "4 clones at rank 4", |s| {
        meepo_clones(s, meepo).len() == 4
    });
}

#[test]
fn meepo_geomancy_grants_land_movespeed_and_respects_break() {
    let (mut s, [meepo, foe]) =
        TestServer::arena_duel_held(HeroId::MEEPO, bota_proto::HeroId::PUDGE, 400);
    s.hold_and_disarm_all(&[meepo, foe], secs(15.0));
    // Stand on dry land (not mid river water) so Geomancy dirt_move_speed (+2%) applies.
    s.hero(meepo).at(Vec2::from_ints(8000, 5000)).hold();
    let ms_active = s.view(meepo).move_speed;
    s.apply_vendetta_break(meepo);
    let ms_broken = s.view(meepo).move_speed;
    assert!(
        ms_active > ms_broken,
        "Geomancy must grant land MS when unbroken (active={ms_active}, broken={ms_broken})"
    );
}

#[test]
fn the_poof_talent_shortens_its_cast_point_by_three_quarters_of_a_second() {
    let measure = |talent: bool| {
        let (mut s, [meepo, foe]) = setup_meepo(3000, 25, [0, 4, 0], 0);
        s.hold_and_disarm_all(&[meepo, foe], secs(10.0));
        if talent {
            s.hero(meepo).talent(TalentSlot(6));
        }
        let t0 = s.game_time();
        s.hero(meepo).cast_on(AbilityId::POOF, meepo).until_cast();
        s.game_time() - t0
    };
    let base = measure(false);
    let talented = measure(true);
    assert_duration_approx(
        base - talented,
        ms(750),
        ms(120),
        "Poof cast-point talent shortens cast by 0.75s",
    );
}

#[test]
fn the_earthbind_talent_makes_attacks_on_the_netted_unit_true_strikes() {
    // Windranger with Windrun (100% evasion) takes zero hits without L20R talent, and lands hits with it.
    for talent in [false, true] {
        let (mut s, [meepo, wr]) =
            TestServer::arena_duel_held(HeroId::MEEPO, HeroId::WINDRUNNER, 200);
        s.hero(meepo)
            .level(20)
            .learn(AbilityId::EARTHBIND, 4)
            .item("item_hyperstone")
            .item("item_hyperstone");
        if talent {
            s.hero(meepo).talent(TalentSlot(5));
        }
        s.hero(wr).level(7).learn(AbilityId::WINDRUN, 4).control(
            wr,
            ControlKind::Disarm,
            secs(15.0),
        );

        s.hero(wr).cast(AbilityId::WINDRUN).until_cast();
        let wr_pos = s.view(wr).pos;
        s.hero(meepo)
            .cast_on(AbilityId::EARTHBIND, wr_pos)
            .until_cast();
        s.wait_for_effect(wr, EffectId::EARTHBIND, secs(1.0));

        let mark = s.checkpoint();
        s.hero(meepo).attack(wr);
        s.advance(secs(1.5));
        let hits = s
            .events_for(meepo)
            .since(mark)
            .damaged(wr)
            .by_attack()
            .count();
        assert_eq!(
            hits > 0,
            talent,
            "talent={talent}: Earthbind True Strike talent hits={hits}"
        );
    }
}

#[test]
fn the_seat_s_client_takes_meepo_s_clones_beside_its_one_hero() {
    let (s, [meepo, _foe]) = setup_meepo(400, 25, [4, 4, 4], 4);
    assert_eq!(s.view(meepo).hero, Some(HeroId::MEEPO));
    let total = s
        .view_of(meepo)
        .units()
        .filter(|u| u.hero == Some(HeroId::MEEPO))
        .count();
    assert_eq!(total, 5);
}

#[test]
fn meepo_clone_has_shard_fling_and_double_inherits_scepter_and_moon_shard() {
    let (mut s, [meepo, foe]) = setup_meepo(600, 12, [0, 0, 0], 2);
    s.hold_and_disarm_all(&[meepo, foe], secs(15.0));
    let [thrower, carried] = meepo_clones(&s, meepo)[..] else {
        panic!("two clones");
    };
    s.unit(thrower)
        .at(ARENA_WEST + Vec2::from_ints(120, 0))
        .hold();
    s.unit(carried)
        .at(ARENA_WEST + Vec2::from_ints(200, 0))
        .hold();

    let speed_before = s.unit_view(thrower).attack_speed;
    s.hero(meepo).shard().scepter().item("item_moon_shard");
    s.hero(meepo)
        .use_item_on("item_moon_shard", meepo)
        .until_completed();
    s.advance(secs(0.1));

    // Consumed Moon Shard attack speed (+60 AS) and Scepter Dig inherit onto clones.
    assert_eq!(
        s.unit_view(thrower).attack_speed - speed_before,
        bota_core::MOON_SHARD_CONSUMED_AS,
        "clone inherits consumed Moon Shard attack speed"
    );
    assert_eq!(
        s.unit_view(thrower).ability(AbilityId::MEEPO_PETRIFY).level,
        Some(1),
        "clone inherits Scepter Dig"
    );

    // Clone picks up sibling clone using main's consumed Shard.
    s.unit(thrower)
        .cast_on(AbilityId::DIVIDED_WE_STAND, carried)
        .until_cast();
    assert!(s.unit_view(carried).has_effect(EffectId::FLING_CARRIED));
    assert!(
        s.unit_view(thrower)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::FLING_RELEASE)
    );
}

#[test]
fn meepo_poof_targets_own_illusion() {
    let (mut s, [meepo, foe]) = setup_meepo(5000, 10, [0, 1, 0], 0);
    s.hold_and_disarm_all(&[meepo, foe], secs(15.0));
    s.hero(meepo).item("item_manta");
    s.hero(meepo).use_item("item_manta").until_completed();
    let main_id = s.view(meepo).id;
    s.wait_until(secs(1.0), "Manta illusion spawns", |s| {
        s.view_of(meepo)
            .units()
            .any(|u| u.hero == Some(HeroId::MEEPO) && u.id != main_id)
    });
    let ill_id = s
        .view_of(meepo)
        .units()
        .find(|u| u.hero == Some(HeroId::MEEPO) && u.id != main_id)
        .unwrap()
        .id;
    let illusion = s.unit_handle(meepo, ill_id);
    let far = ARENA_WEST + Vec2::from_ints(-3000, 0);
    s.unit(illusion).at(far).hold();

    s.hero(meepo)
        .cast_on(AbilityId::POOF, illusion)
        .until_cast();
    s.wait_until(secs(2.5), "Meepo poofs to own illusion", |s| {
        s.view(meepo).pos.within(far, Fixed::from_int(300))
    });
}

#[test]
fn wraith_delay_breaks_meepo_linked_death() {
    for struck in 0..2usize {
        let (mut s, [meepo, foe, wk]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::MEEPO)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(AbilityId::DIVIDED_WE_STAND, 3),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(2500, 0)),
                SeatSpec::radiant(HeroId::WRAITH_KING)
                    .at(ARENA_WEST + Vec2::from_ints(200, 200))
                    .scepter(),
            ])
            .build();
        s.hold_and_disarm_all(&[meepo, foe, wk], secs(20.0));
        s.wait_until(secs(0.5), "3 clones spawn", |s| {
            meepo_clones(s, meepo).len() == 3
        });
        let mut bodies = vec![s.unit_handle(meepo, s.view(meepo).id)];
        bodies.extend(meepo_clones(&s, meepo));

        kill_target_credited(&mut s, foe, bodies[struck]);
        s.wait_for_unit_effect(bodies[struck], EffectId::WRAITH_DELAY, secs(1.0));
        assert!(
            bodies.iter().all(|&b| s.try_unit_view(b).is_some()),
            "struck={struck}: all Meepos stay alive while one is a wraith"
        );
        assert_eq!(s.player(meepo).deaths, 0);

        s.wait_for_death(meepo, secs(9.0));
        assert!(meepo_clones(&s, meepo).is_empty());
        assert_eq!(s.player(meepo).deaths, 1, "struck={struck}: one death");
        assert_eq!(s.player(foe).kills, 1, "struck={struck}: one kill");
    }
}

#[test]
fn meepo_clone_death_credits_duel_finger_flesh_heap_and_centers_xp_on_clone() {
    let cluster = ARENA_WEST + Vec2::from_ints(0, 2500);
    let (mut s, [meepo, pudge, lion, duelist, beside_main]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::DIVIDED_WE_STAND, 3),
            SeatSpec::dire(HeroId::PUDGE).at(cluster + Vec2::from_ints(150, -150)),
            SeatSpec::dire(HeroId::LION)
                .at(cluster + Vec2::from_ints(200, 200))
                .level(6)
                .learn(AbilityId::FINGER_OF_DEATH, 1),
            SeatSpec::dire(HeroId::LEGION_COMMANDER)
                .at(cluster + Vec2::from_ints(100, 0))
                .level(6)
                .learn(AbilityId::DUEL, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[meepo, pudge, lion, duelist, beside_main], secs(20.0));
    s.wait_until(secs(0.5), "3 clones spawn", |s| {
        meepo_clones(s, meepo).len() == 3
    });
    let clone = meepo_clones(&s, meepo)[1];
    s.unit(clone).at(cluster).hold();

    // Lion tags clone with Finger of Death grace; LC Duels clone; Pudge finishes clone cleanly.
    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, clone)
        .until_hit();
    s.hero(duelist).cast_on(AbilityId::DUEL, clone).until_cast();
    s.wait_for_unit_effect(clone, EffectId::DUEL, secs(0.8));

    let xp_lion0 = s.player(lion).xp;
    let xp_axe0 = s.player(beside_main).xp;
    kill_target_credited(&mut s, pudge, clone);
    s.wait_for_death(meepo, secs(1.0));

    assert_eq!(
        s.view(lion)
            .effect(EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER)
            .and_then(|e| e.stacks),
        Some(1),
        "Finger of Death credits Lion"
    );
    assert_eq!(
        s.view(pudge)
            .effect(EffectId::FLESH_HEAP)
            .and_then(|e| e.stacks),
        Some(1),
        "Flesh Heap credits Pudge"
    );
    assert!(
        s.view(duelist).has_effect(EffectId::DUEL_DAMAGE_BOOST),
        "Duel rewards Legion Commander"
    );
    assert!(s.player(lion).xp > xp_lion0, "XP centered on dying clone");
    assert_eq!(
        s.player(beside_main).xp,
        xp_axe0,
        "no XP around distant main"
    );
    assert_eq!(s.player(meepo).deaths, 1);
}

#[test]
fn clone_death_gives_main_meepo_the_permanent_brain_drain_loss() {
    let (mut s, [meepo, silencer]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::DIVIDED_WE_STAND, 1),
            SeatSpec::dire(HeroId::SILENCER).at(ARENA_WEST + Vec2::from_ints(3500, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[meepo, silencer], secs(15.0));
    s.wait_until(secs(0.5), "clone spawns", |s| {
        meepo_clones(s, meepo).len() == 1
    });
    let clone = meepo_clones(&s, meepo)[0];
    let sil_pos = s.view(silencer).pos;
    s.unit(clone).at(sil_pos - Vec2::from_ints(120, 0)).hold();
    let int_before = s.view(meepo).attributes.intelligence;

    kill_target_credited(&mut s, silencer, clone);
    s.wait_for_death(meepo, secs(1.0));
    assert!(s.view(silencer).has_effect(EffectId::BRAIN_DRAIN_GAIN));
    s.wait_for_respawn(meepo, secs(2.0));
    assert!(s.view(meepo).has_effect(EffectId::BRAIN_DRAIN_LOSS));
    assert!(s.view(meepo).attributes.intelligence < int_before);
}

#[test]
fn clone_death_gives_main_meepo_banes_persistent_terror_stack() {
    let (mut s, [meepo, bane]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::DIVIDED_WE_STAND, 1),
            SeatSpec::dire(HeroId::BANE).at(ARENA_WEST + Vec2::from_ints(1000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[meepo, bane], secs(15.0));
    s.wait_until(secs(0.5), "clone spawns", |s| {
        meepo_clones(s, meepo).len() == 1
    });
    let clone = meepo_clones(&s, meepo)[0];
    kill_target_credited(&mut s, bane, clone);
    s.wait_for_death(meepo, secs(1.0));
    s.wait_for_respawn(meepo, secs(2.0));
    assert!(s.view(meepo).has_effect(EffectId::BANE_ICHOR_DEBUFF));
}

#[test]
fn killing_a_sibling_clone_resolves_the_duel_on_another_clone() {
    let (mut s, [meepo, lc, finisher]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(11)
                .learn(AbilityId::DIVIDED_WE_STAND, 2),
            SeatSpec::dire(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(6)
                .learn(AbilityId::DUEL, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 350)),
        ])
        .build();
    s.hold_and_disarm_all(&[meepo, lc, finisher], secs(15.0));
    s.wait_until(secs(0.5), "2 clones spawn", |s| {
        meepo_clones(s, meepo).len() == 2
    });
    let copies = meepo_clones(&s, meepo);
    let lc_pos = s.view(lc).pos;
    s.unit(copies[0])
        .at(lc_pos - Vec2::from_ints(100, 0))
        .hold();
    s.unit(copies[1])
        .at(ARENA_WEST + Vec2::from_ints(250, 220))
        .hold();
    s.hero(lc).cast_on(AbilityId::DUEL, copies[0]).until_cast();
    assert!(s.view(lc).has_effect(EffectId::DUEL));

    kill_target_credited(&mut s, finisher, copies[1]);
    s.wait_for_death(meepo, secs(1.0));
    assert!(!s.view(lc).has_effect(EffectId::DUEL));
    assert!(s.view(lc).has_effect(EffectId::DUEL_DAMAGE_BOOST));
}

#[test]
fn culling_a_clone_with_aegis_on_main_meepo_spends_cooldown_without_granting_armor() {
    let (mut s, [meepo, axe]) = TestServer::arena_duel_held(HeroId::MEEPO, HeroId::AXE, 200);
    s.hero(meepo)
        .level(4)
        .learn(AbilityId::DIVIDED_WE_STAND, 1)
        .item("item_aegis");
    s.hero(axe).level(6).learn(AbilityId::CULLING_BLADE, 1);
    s.hold_and_disarm_all(&[meepo, axe], secs(15.0));
    s.wait_until(secs(0.5), "clone spawns", |s| {
        meepo_clones(s, meepo).len() == 1
    });
    let clone = meepo_clones(&s, meepo)[0];
    let axe_pos = s.view(axe).pos;
    s.unit(clone).at(axe_pos - Vec2::from_ints(120, 0)).hold();
    // Chip clone below L1 Culling Blade 250 threshold.
    while s.unit_view(clone).hp > 180 {
        s.hero(axe).damage_on(clone, 150, DamageKind::Pure);
    }

    s.hero(axe)
        .cast_on(AbilityId::CULLING_BLADE, clone)
        .until_cast();
    s.wait_for_death(meepo, secs(1.0));
    assert!(s.try_unit_view(clone).is_none());
    assert!(
        s.view(axe)
            .ability_cooldown_remaining(AbilityId::CULLING_BLADE)
            > secs(10.0),
        "Aegis prevents Culling Blade reset"
    );
    assert!(!s.view(axe).has_effect(EffectId::CULLING_BLADE_PERMANENT));
    assert!(!s.view(axe).has_effect(EffectId::CULLING_BLADE_BOOST));
}

#[test]
fn closest_clone_credits_main_meepos_urn_or_vessel() {
    for item in [ItemId::URN_OF_SHADOWS, ItemId::SPIRIT_VESSEL] {
        let (mut s, [meepo, foe]) = setup_meepo(2500, 4, [0, 0, 0], 1);
        s.hold_and_disarm_all(&[meepo, foe], secs(15.0));
        s.hero(meepo).item(item);
        let clone = meepo_clones(&s, meepo)[0];
        let foe_pos = s.view(foe).pos;
        s.unit(clone).at(foe_pos - Vec2::from_ints(120, 0)).hold();
        s.advance(secs(0.1));
        assert_eq!(s.view(meepo).item(item).charges, Some(0));
        assert_eq!(s.unit_view(clone).item(item).charges, Some(0));

        kill_unit_credited_by_unit(&mut s, meepo, clone, foe);
        s.wait_for_death(foe, secs(1.0));
        s.advance(secs(0.1));
        assert_eq!(
            s.view(meepo).item(item).charges,
            Some(2),
            "{item:?} credits main Meepo"
        );
        assert_eq!(
            s.unit_view(clone).item(item).charges,
            Some(2),
            "{item:?} mirror picks up charges"
        );
    }
}

#[test]
fn poof_rejects_an_enemy_hero_illusion_owned_by_meepo() {
    // Normal (non-AD) match: Meepo reflects enemy Shadow Demon's Disruption with Lotus Orb,
    // creating enemy-hero illusions owned by Meepo; Poof must refuse to target that illusion.
    let (mut s, [meepo, sd]) =
        TestServer::arena_duel_held(HeroId::MEEPO, HeroId::SHADOW_DEMON, 400);
    s.hero(meepo)
        .level(4)
        .learn(AbilityId::POOF, 1)
        .learn(AbilityId::DIVIDED_WE_STAND, 1)
        .item(ItemId::LOTUS_ORB);
    s.hero(sd).level(4).learn(AbilityId::DISRUPTION, 1);
    s.hold_and_disarm_all(&[meepo, sd], secs(20.0));

    s.hero(meepo)
        .use_item_on(ItemId::LOTUS_ORB, meepo)
        .until_completed();
    s.hero(sd)
        .cast_on(AbilityId::DISRUPTION, meepo)
        .until_cast();
    s.wait_until(
        secs(4.5),
        "reflected Disruption spawns SD illusion owned by Meepo",
        |s| {
            s.view_of(meepo)
                .units()
                .any(|u| u.hero == Some(HeroId::SHADOW_DEMON) && u.team == Team::Radiant)
        },
    );
    let copy_id = s
        .view_of(meepo)
        .units()
        .find(|u| u.hero == Some(HeroId::SHADOW_DEMON) && u.team == Team::Radiant)
        .unwrap()
        .id;
    let copy = s.unit_handle(meepo, copy_id);
    s.unit(copy)
        .at(ARENA_WEST + Vec2::from_ints(-1200, 0))
        .hold();

    let before = s.view(meepo).pos;
    let _ = s.hero(meepo).try_cast_on(AbilityId::POOF, copy);
    s.advance(secs(2.0));
    assert!(
        s.view(meepo).pos.within(before, Fixed::from_int(32)),
        "Poof must reject an enemy-hero illusion owned by Meepo (before={before:?}, now={:?})",
        s.view(meepo).pos
    );
}

#[test]
fn drafted_poof_can_land_at_an_allied_creep_exactly_two_thousand_units_away() {
    let kits = vec![
        DraftedKit::new(
            SlotId(0),
            vec![
                AbilityId::EARTHBIND,
                AbilityId::POOF,
                AbilityId::RANSACK,
                AbilityId::HEX,
            ],
        ),
        DraftedKit::new(
            SlotId(1),
            vec![
                AbilityId::ROT,
                AbilityId::FLESH_HEAP,
                AbilityId::MEAT_HOOK,
                AbilityId::DISMEMBER,
            ],
        ),
    ];
    let (mut s, [meepo, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::POOF, 1)
                .item("item_manta"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(5000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[meepo, foe], secs(15.0));

    let from = s.view(meepo).pos;
    let at = from + Vec2::from_ints(2000, 0);
    let far_pos = at + Vec2::from_ints(1, 0);
    let far = s.spawn_demo_melee_creep(meepo, Team::Radiant, far_pos);
    let enemy = s.spawn_demo_melee_creep(meepo, Team::Dire, from + Vec2::from_ints(1000, 0));
    s.hero(foe).control(far, ControlKind::Root, secs(15.0));
    s.hero(meepo).control(enemy, ControlKind::Root, secs(15.0));
    s.unit(far).at(far_pos).hold();

    // Point-target and own illusion >2000u away must not teleport Meepo.
    let _ = s.hero(meepo).try_cast_on(AbilityId::POOF, far_pos);
    s.advance(secs(0.15));
    assert_eq!(s.view(meepo).pos, from);
    s.hero(meepo).use_item("item_manta").until_cast();
    s.advance(secs(0.25));
    let manta_ids: Vec<_> = s
        .view_of(meepo)
        .units()
        .filter(|u| u.hero == Some(HeroId::MEEPO) && u.id != s.view(meepo).id && u.hp > 0)
        .map(|u| u.id)
        .collect();
    assert!(!manta_ids.is_empty());
    let far_illu = s.unit_handle(meepo, manta_ids[0]);
    for &id in &manta_ids[1..] {
        let extra = s.unit_handle(meepo, id);
        s.hero(meepo).destroy(extra);
    }
    s.unit(far_illu).at(far_pos).hold();
    s.hero(foe).control(far_illu, ControlKind::Root, secs(15.0));
    s.hero(meepo).at(from).hold();
    let _ = s.hero(meepo).try_cast_on(AbilityId::POOF, far_illu);
    s.advance(secs(0.15));
    assert_eq!(s.view(meepo).pos, from);
    s.hero(meepo).destroy(far_illu);

    // >2000u allied creep and enemy creep must not teleport Meepo.
    let _ = s.hero(meepo).try_cast_on(AbilityId::POOF, far);
    s.advance(secs(0.15));
    assert_eq!(s.view(meepo).pos, from);
    let _ = s.hero(meepo).try_cast_on(AbilityId::POOF, enemy);
    s.advance(secs(0.15));
    assert_eq!(s.view(meepo).pos, from);

    // Clear `far` before spawning `near` at exact `at` so unit collision doesn't push `near` past 2000u.
    s.hero(meepo).destroy(far);
    let near = s.spawn_demo_melee_creep(meepo, Team::Radiant, at);
    s.hero(foe).control(near, ControlKind::Root, secs(15.0));
    s.unit(near).at(at).hold();
    let near_pos = s.unit_view(near).pos;
    let exact_from = near_pos - Vec2::from_ints(2000, 0);
    s.hero(meepo).at(exact_from).hold();
    assert_eq!(
        s.view(meepo).pos,
        exact_from,
        "Meepo exact_from={exact_from:?}, near_pos={near_pos:?}"
    );
    s.hero(meepo).cast_on(AbilityId::POOF, near).until_cast();
    s.wait_until(secs(2.0), "drafted Poof lands at 2000u allied creep", |s| {
        s.view(meepo).pos.within(near_pos, Fixed::from_int(100))
    });
}

#[test]
fn fling_partner_share_resolves_through_saves_without_feeding_fatal_bonds() {
    // 1. Carried Meepo clone splits damage 50/50 with carrier through Aphotic Shield / Aeon Disk /
    //    plain share, without partner share feeding Warlock's Fatal Bonds onto a distant bonded ally.
    for mode in ["aphotic", "aeon", "plain"] {
        let (mut s, [meepo, warlock, abaddon, distant]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::MEEPO)
                    .at(ARENA_WEST)
                    .level(11)
                    .learn(AbilityId::DIVIDED_WE_STAND, 1)
                    .shard(),
                SeatSpec::dire(HeroId::WARLOCK)
                    .at(ARENA_WEST + Vec2::from_ints(350, 0))
                    .level(7)
                    .learn(AbilityId::FATAL_BONDS, 4)
                    .item("item_dagon"),
                SeatSpec::radiant(HeroId::ABADDON)
                    .at(ARENA_WEST + Vec2::from_ints(80, 150))
                    .level(7)
                    .learn(AbilityId::APHOTIC_SHIELD, 4),
                SeatSpec::radiant(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(120, -150)),
            ])
            .build();
        s.hold_and_disarm_all(&[meepo, warlock, abaddon, distant], secs(20.0));
        s.wait_until(secs(0.5), "clone spawns", |s| {
            meepo_clones(s, meepo).len() == 1
        });
        let clone = meepo_clones(&s, meepo)[0];
        s.unit(clone).at(ARENA_WEST + Vec2::from_ints(80, 0)).hold();
        // Move main Meepo out of Fatal Bonds bounce radius so ONLY clone and distant ally are bonded!
        s.hero(meepo)
            .at(ARENA_WEST + Vec2::from_ints(-1200, 0))
            .hold();

        // Bond clone and distant ally with Warlock's Fatal Bonds, then move distant away and bring Meepo back.
        s.hero(warlock)
            .cast_on(AbilityId::FATAL_BONDS, clone)
            .until_cast();
        assert!(s.unit_view(clone).has_effect(EffectId::FATAL_BONDS));
        assert!(s.view(distant).has_effect(EffectId::FATAL_BONDS));
        assert!(!s.view(meepo).has_effect(EffectId::FATAL_BONDS));
        s.hero(distant)
            .at(ARENA_WEST + Vec2::from_ints(1200, 0))
            .hold();
        s.hero(meepo).at(ARENA_WEST).hold();

        if mode == "aphotic" {
            s.hero(abaddon)
                .cast_on(AbilityId::APHOTIC_SHIELD, clone)
                .until_cast();
        } else if mode == "aeon" {
            s.hero(meepo).item(ItemId::AEON_DISK);
            s.advance(secs(0.1));
            // Drop clone to ~71% HP so 60 shared damage triggers Aeon Disk (<70% threshold).
            let target_drop = (s.unit_view(clone).max_hp * 29 / 100) as u16;
            s.hero(warlock)
                .damage_on(clone, target_drop, DamageKind::Pure);
        }

        s.hero(meepo)
            .cast_on(AbilityId::DIVIDED_WE_STAND, clone)
            .until_cast();
        assert!(s.unit_view(clone).has_effect(EffectId::FLING_CARRIED));

        let mark = s.checkpoint();
        s.hero(warlock).use_item_on("item_dagon", meepo).until_hit();
        let carrier_dmg = s.events_for(meepo).since(mark).damaged(meepo).amounts();
        assert_eq!(carrier_dmg.len(), 1, "{mode}: carrier hit once");
        assert!(
            (130..=165).contains(&carrier_dmg[0]),
            "{mode}: carrier pays half of Dagon (~146), got {carrier_dmg:?}"
        );
        let clone_dmg = s
            .events_for(meepo)
            .since(mark)
            .damaged_unit(clone.id())
            .amounts();
        if mode == "plain" {
            assert_eq!(clone_dmg, carrier_dmg, "plain partner pays matching half");
        } else if mode == "aphotic" {
            assert!(
                clone_dmg.is_empty() || clone_dmg == [0],
                "aphotic: barrier absorbs partner share, got {clone_dmg:?}"
            );
        } else {
            // Aeon Disk clamps partner damage at the 70% HP threshold and triggers Combo Breaker.
            let total_clone: i32 = clone_dmg.iter().sum();
            assert!(
                total_clone < carrier_dmg[0] / 3,
                "aeon: Combo Breaker clamps partner share ({total_clone} vs carrier {})",
                carrier_dmg[0]
            );
        }
        if mode == "aeon" {
            assert!(
                s.unit_view(clone).has_effect(EffectId::AEON_DISK_BUFF),
                "Aeon Disk Combo Breaker must trigger on carried clone"
            );
        }
        assert!(
            s.events_for(distant)
                .since(mark)
                .damaged(distant)
                .amounts()
                .is_empty(),
            "{mode}: partner share must NOT feed Fatal Bonds onto distant ally"
        );
    }

    // 2. Owner ruling S10-35: carrying an allied lane creep does NOT share damage with it.
    let (mut s, [meepo, foe]) = setup_meepo(400, 11, [0, 0, 0], 1);
    s.hero(foe).item("item_dagon");
    s.hold_and_disarm_all(&[meepo, foe], secs(15.0));
    s.hero(meepo).shard();
    let creep = s.spawn_demo_melee_creep(meepo, Team::Radiant, ARENA_WEST + Vec2::from_ints(80, 0));
    let creep_hp0 = s.unit_view(creep).hp;
    s.hero(meepo)
        .cast_on(AbilityId::DIVIDED_WE_STAND, creep)
        .until_cast();
    assert!(s.unit_view(creep).has_effect(EffectId::FLING_CARRIED));
    let mark = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", meepo).until_hit();
    let full_dmg = s.events_for(meepo).since(mark).damaged(meepo).amounts();
    assert_eq!(full_dmg.len(), 1);
    assert!(
        full_dmg[0] >= 260,
        "carrying creep pays full Dagon damage (~292), got {full_dmg:?}"
    );
    assert_eq!(
        s.events_for(meepo)
            .since(mark)
            .damaged_unit(creep.id())
            .count(),
        0
    );
    assert_eq!(s.unit_view(creep).hp, creep_hp0);
}

#[test]
fn area_earthbind_and_poof_leave_dormant_root_and_damage_through_bkb() {
    let (mut s, [meepo, foe]) = setup_meepo(200, 10, [4, 4, 0], 1);
    s.hold_and_disarm_all(&[meepo, foe], secs(20.0));

    // Short Debuff Immunity: Earthbind attaches dormantly and activates when immunity expires.
    s.hero(foe).spell_immune(secs(0.8));
    let foe_pos = s.view(foe).pos;
    s.hero(meepo)
        .cast_on(AbilityId::EARTHBIND, foe_pos)
        .until_cast();
    s.wait_for_effect(foe, EffectId::EARTHBIND, secs(0.6));
    assert!(
        !s.view(foe).is_rooted(),
        "Earthbind stays dormant during BKB"
    );
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(1.2));
    assert!(
        s.view(foe).is_rooted(),
        "Earthbind activates once Debuff Immunity expires"
    );

    // Real BKB: Poof still deals reduced magical damage through BKB.
    s.hero(foe)
        .item("item_black_king_bar")
        .refresh_hero(true, true);
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let mark = s.checkpoint();
    s.hero(meepo).cast_on(AbilityId::POOF, meepo).until_cast();
    assert!(
        s.events_for(meepo)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::POOF))
            .count()
            >= 1,
        "Poof must deal reduced magical damage through BKB"
    );
}

#[test]
fn divided_we_stand_apportions_flat_item_bonuses_across_meepo_bodies() {
    let (mut s, [meepo, foe]) = setup_meepo(400, 10, [0, 0, 0], 1);
    s.hold_and_disarm_all(&[meepo, foe], secs(10.0));
    let clone = meepo_clones(&s, meepo)[0];
    let (main0_as, main0_hp, main0_mp) = {
        let m = s.view(meepo);
        (m.attack_speed, m.hp_regen, m.mana_regen)
    };
    let (clone0_as, clone0_hp, clone0_mp) = {
        let c = s.unit_view(clone);
        (c.attack_speed, c.hp_regen, c.mana_regen)
    };

    s.hero(meepo)
        .item("item_hyperstone")
        .item("item_ring_of_health")
        .item("item_sobi_mask");
    s.advance(secs(0.1));
    let main1 = s.view(meepo);
    let clone1 = s.unit_view(clone);

    // Hyperstone (+60 AS) splits 30/30 across 2 Meepos.
    assert_eq!(main1.attack_speed - main0_as, 30);
    assert_eq!(clone1.attack_speed - clone0_as, 30);
    // Ring of Health & Sage's Mask per-second regens split equally across 2 Meepos.
    let d_main_hp = main1.hp_regen - main0_hp;
    let d_clone_hp = clone1.hp_regen - clone0_hp;
    let d_main_mp = main1.mana_regen - main0_mp;
    let d_clone_mp = clone1.mana_regen - clone0_mp;
    assert!(d_main_hp > Fixed::ZERO && (d_main_hp - d_clone_hp).abs() <= Fixed::from_ratio(1, 20));
    assert!(d_main_mp > Fixed::ZERO && (d_main_mp - d_clone_mp).abs() <= Fixed::from_ratio(1, 20));
}

#[test]
fn meepo_geomancy_slows_enemies_when_attacking_from_the_river() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::secs;

    let river = Vec2::from_ints(8768, 9024);
    let (mut s, [meepo, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO).at(river),
            SeatSpec::dire(HeroId::AXE).at(river + Vec2::from_ints(90, 0)),
        ])
        .build();
    s.hero(axe)
        .at(river + Vec2::from_ints(90, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(meepo).at(river).attack(axe).until_hit();
    // meepo_geomancy water_move_slow 2% of Axe's 315 MS = 308.7.
    assert!(
        (s.view(axe).move_speed - Fixed::from_ratio(3087, 10)).abs() < Fixed::from_ratio(1, 1000),
        "Geomancy must slow Axe by 2% from water, got {:?}",
        s.view(axe).move_speed
    );
}

#[test]
fn meepo_ransack_steals_only_sixty_percent_against_a_dark_troll() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::EntityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    fn has_ability_damage(
        s: &bota_testkit::TestServer,
        seat: bota_testkit::SeatHandle,
        since: bota_testkit::Checkpoint,
        ability: AbilityId,
        target_id: EntityId,
    ) -> bool {
        s.events_for(seat).since(since).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(ab)),
                    amount,
                    ..
                } if target == target_id && ab == ability && amount > 0
            )
        })
    }
    fn camp_neutral_id(
        s: &bota_testkit::TestServer,
        viewer: bota_testkit::SeatHandle,
        kind: NeutralKind,
        near: Vec2,
    ) -> EntityId {
        s.view_of(viewer)
            .units
            .iter()
            .filter(|u| u.neutral_creep == Some(kind.id()))
            .min_by_key(|u| u.pos.distance_squared(near))
            .expect("neutral visible to hero")
            .id
    }

    let (mut s, [meepo, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.hero(meepo).level(6).skills(&[(AbilityId::RANSACK, 3)]);
    let (_troll_h, troll_pos) = s.spawn_camp_neutral(meepo, NeutralKind::DarkTroll);
    s.hero(meepo)
        .at(troll_pos + Vec2::from_ints(-105, 0))
        .stop();
    let troll_id = camp_neutral_id(&s, meepo, NeutralKind::DarkTroll, troll_pos);
    let mark = s.checkpoint();
    s.hero(meepo).order(Order::Attack {
        target: Target::Unit(troll_id),
    });
    s.wait_until(secs(1.5), "Meepo lands Ransack on Dark Troll", |s| {
        has_ability_damage(s, meepo, mark, AbilityId::RANSACK, troll_id)
    });
    let dmg = s
        .events_for(meepo)
        .since(mark)
        .damaged_unit(troll_id)
        .by(Inflictor::Ability(AbilityId::RANSACK))
        .amounts()[0];
    assert_eq!(dmg, 7);
}

#[test]
fn meepo_earthbind_roots_heroes_and_leaves_roshan_unbound() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [meepo, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    s.start_game();
    s.hero(meepo).skills(&[(AbilityId::EARTHBIND, 1)]);
    let rosh_pos = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan spawned")
        .pos;
    s.hero(meepo).at(rosh_pos + Vec2::from_ints(405, 0)).stop();
    s.hero(axe)
        .at(rosh_pos + Vec2::from_ints(120, 0))
        .disarm_self(secs(10.0))
        .stop();
    s.hero(meepo)
        .cast_on(AbilityId::EARTHBIND, rosh_pos)
        .until_cast();
    s.advance(ms(700));
    assert!(s.view(axe).has_status(StatusFlags::ROOTED));
    let rosh_bits = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan present")
        .statuses
        .bits;
    assert_eq!(rosh_bits & StatusFlags::ROOTED, 0);
}

#[test]
fn meepo_earns_half_lane_experience_after_two_bodies_have_recently_farmed() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    fn kill_ranged_creep_with_meepo(s: &mut TestServer, meepo: SeatHandle, use_clone: bool) -> i32 {
        let main_id = s.view(meepo).id;
        let clone = s.require_unit(meepo, |u| {
            u.kind == UnitKind::Hero
                && u.owner == Some(SlotId(meepo.index() as u8))
                && u.id != main_id
        });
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
            s.unit(clone).cast_on(AbilityId::POOF, clone);
        } else {
            s.hero(meepo).cast_on(AbilityId::POOF, meepo);
        }
        s.wait_for_unit_gone(creep, secs(2.5));
        s.player(meepo).xp - xp_before
    }

    let (mut s, [meepo, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .learn(AbilityId::POOF, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.hero(meepo).at(Vec2::from_ints(8400, 8400));
    let t0 = s.game_time();
    assert_eq!(kill_ranged_creep_with_meepo(&mut s, meepo, true), 69);
    let _ = kill_ranged_creep_with_meepo(&mut s, meepo, false);
    s.hero(meepo).refresh_hero(true, false);
    let gain = kill_ranged_creep_with_meepo(&mut s, meepo, false);
    assert!(s.game_time() - t0 < secs(10.0));
    assert_eq!(gain, 34);
}

#[test]
fn meepo_clone_cannot_reuse_disperser_while_the_main_item_is_cooling_down() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::SlotId;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    use std::time::Duration;

    let (mut s, [meepo, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .item(ItemId::DISPERSER),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.advance(ms(68));
    let main_id = s.view(meepo).id;
    let clone = s.require_unit(meepo, |u| {
        u.kind == UnitKind::Hero && u.owner == Some(SlotId(meepo.index() as u8)) && u.id != main_id
    });
    s.hero(meepo)
        .use_item_on(ItemId::DISPERSER, meepo)
        .until_cast_within(secs(1.0));
    assert!(s.view(meepo).item_cooldown(ItemId::DISPERSER) > Duration::ZERO);
    let mark = s.checkpoint();
    let _ = s.unit(clone).try_use_item_on(ItemId::DISPERSER, clone);
    s.advance(secs(0.4));
    assert_eq!(
        s.events_for(meepo)
            .since(mark)
            .all()
            .filter(|e| matches!(
                e.kind,
                EventKind::ItemUsed { caster: Some(c), item: ItemId::DISPERSER, .. } if c == clone.id()
            ))
            .count(),
        0
    );
}

#[test]
fn meepo_clone_does_not_copy_bottle_from_the_main_hero() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::SlotId;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let (mut s, [meepo, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .item(ItemId::BOTTLE),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.advance(ms(68));
    let main_id = s.view(meepo).id;
    let clone = s.require_unit(meepo, |u| {
        u.kind == UnitKind::Hero && u.owner == Some(SlotId(meepo.index() as u8)) && u.id != main_id
    });
    assert!(!s.unit_view(clone).has_item(ItemId::BOTTLE));
}

#[test]
fn meepo_with_one_clone_burns_half_of_dispersers_mana_per_attack() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [meepo, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .item(ItemId::DISPERSER),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(110, 0)),
        ])
        .build();
    s.disarm_all(&[foe], secs(10.0));
    let before = s.view(foe).mana;
    s.hero(meepo).attack(foe).until_hit_within(secs(2.0));
    assert_eq!(before - s.view(foe).mana, 20);
}

/// S10-34: Meepo Geomancy grants +1 HP regen within 250u of a tree.
#[test]
fn meepo_geomancy_grants_tree_hp_regen_near_trees() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [meepo, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO).at(Vec2::from_ints(8192, 8192)),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
        ])
        .build();
    s.hold_and_disarm_all(&[meepo, axe], secs(15.0));

    let open = Vec2::from_ints(8192, 8192);
    assert!(
        s.session(meepo)
            .statics()
            .trees()
            .iter()
            .all(|t| !t.within(open, Fixed::from_int(250)))
    );
    s.advance(ms(200));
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
    s.advance(ms(200));
    assert!(s.view(meepo).hp_regen >= regen_open + Fixed::from_ratio(9, 10));
}

/// S10-35: Meepo Shard Divided We Stand does not share damage with a carried allied lane creep.
#[test]
fn meepo_shard_divided_we_stand_does_not_share_damage_with_carried_allied_creep() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [meepo, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(11)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .shard(),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(11)
                .learn(AbilityId::LAGUNA_BLADE, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[meepo, lina], secs(15.0));

    let creep = s.spawn_wave_creep_at(meepo, false, ARENA_WEST + Vec2::from_ints(60, 0));
    let creep_hp_before = s.unit_view(creep).hp;
    s.hero(meepo)
        .cast_on(AbilityId::DIVIDED_WE_STAND, creep)
        .until_cast();
    s.wait_for_effect(meepo, EffectId::FLING_CARRIER, secs(1.0));

    s.hero(lina).face_toward(meepo);
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, meepo)
        .until_cast();
    s.advance(secs(1.2));
    assert_eq!(
        s.try_unit_view(creep).map_or(0, |u| u.hp),
        creep_hp_before,
        "Meepo carrying an allied creep must not share enemy damage with the creep"
    );
}

/// S10-36: Meepo Shard Fling travels at 1000 speed (~0.6s over 600u), not instant teleport.
#[test]
fn meepo_shard_fling_travels_at_1000_speed_instead_of_instant_teleport() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::assert_duration_approx;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [meepo, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(11)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[meepo, axe], secs(15.0));

    let main_id = s.view(meepo).id;
    let clone = s.unit_handle(
        meepo,
        s.view_of(meepo)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero && u.id != main_id)
            .expect("Meepo clone exists")
            .id,
    );
    s.hero(meepo)
        .cast_on(AbilityId::DIVIDED_WE_STAND, clone)
        .until_cast();
    s.wait_for_effect(meepo, EffectId::FLING_CARRIER, secs(1.0));

    let axe_pos = s.view(axe).pos;
    s.hero(meepo).face_toward(axe_pos);
    s.hero(meepo)
        .cast_on(AbilityId::FLING_RELEASE, axe_pos)
        .until_cast();
    let cast_time = s.game_time();
    assert!(
        !s.unit_view(clone).pos.within(axe_pos, Fixed::from_int(100)),
        "Fling over 600u must still be in flight on cast, not teleport immediately"
    );
    s.wait_until(secs(1.4), "flung clone reaches target", |s| {
        s.unit_view(clone).pos.within(axe_pos, Fixed::from_int(32))
    });
    let flight = s.game_time() - cast_time;
    assert_duration_approx(
        flight,
        secs(0.6),
        ms(80),
        "600u Fling at 1000 u/s takes ~0.6s",
    );
}

/// S10-37: Divided We Stand apportions item proc chances (MKB pierce) across Meepo clones.
#[test]
fn meepo_divided_we_stand_apportions_item_proc_chance_across_clones() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::EntityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let measure_mkb_procs = |ult_level: u8| -> (usize, usize) {
        let mut meepo_spec = SeatSpec::radiant(HeroId::MEEPO)
            .at(ARENA_WEST)
            .level(21)
            .item("item_monkey_king_bar")
            .item("item_moon_shard")
            .item("item_moon_shard");
        if ult_level > 0 {
            meepo_spec = meepo_spec.learn(AbilityId::DIVIDED_WE_STAND, ult_level);
        }
        let (mut s, [meepo, axe]) = TestServer::builder()
            .arena_defaults()
            .master_key([3; 32])
            .seats([
                meepo_spec,
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(120, 0))
                    .level(25)
                    .item("item_heart")
                    .item("item_heart"),
            ])
            .build();
        s.hold_and_disarm_all(&[axe], secs(45.0));

        let main_id = s.view(meepo).id;
        let clones: Vec<EntityId> = s
            .view_of(meepo)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero && u.id != main_id)
            .map(|u| u.id)
            .collect();
        assert_eq!(clones.len(), usize::from(ult_level));
        for cid in clones {
            let c = s.unit_handle(meepo, cid);
            s.unit(c).at(ARENA_WEST + Vec2::from_ints(-1500, 0)).hold();
        }
        s.advance(ms(200));

        let mkb = item_by_key("item_monkey_king_bar").expect("MKB");
        let mark = s.checkpoint();
        s.hero(meepo).attack(axe);
        s.wait_until(secs(35.0), "main Meepo completes >=40 attacks", |s| {
            s.events_for(meepo)
                .since(mark)
                .damaged(axe)
                .by_source(main_id)
                .by_attack()
                .count()
                >= 40
        });
        let hits = s
            .events_for(meepo)
            .since(mark)
            .damaged(axe)
            .by_source(main_id)
            .by_attack()
            .count();
        let procs = s
            .events_for(meepo)
            .since(mark)
            .damaged(axe)
            .by_source(main_id)
            .by(Inflictor::Item(mkb))
            .count();
        (procs, hits)
    };

    let (procs_1, hits_1) = measure_mkb_procs(0);
    let (procs_2, hits_2) = measure_mkb_procs(1);
    let (procs_4, hits_4) = measure_mkb_procs(3);
    assert!(
        procs_1 >= 26 && procs_2 < procs_1 && procs_4 < procs_2 && procs_4 <= 14,
        "MKB proc rate must drop monotonically with clone count (1={procs_1}/{hits_1}, 2={procs_2}/{hits_2}, 4={procs_4}/{hits_4})"
    );
}

/// H2-140: Meepo Earthbind root must reveal invisible targets (live Dota 7.42a confirmed).
#[test]
fn meepo_earthbind_reveals_invisible_target() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;

    let (mut s, [meepo, bh]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .learn(AbilityId::EARTHBIND, 4),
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
    s.wait_status(bh, StatusFlags::INVISIBLE);

    s.hero(meepo)
        .cast_on(AbilityId::EARTHBIND, arena_east(300))
        .until_cast();
    s.wait_status(bh, StatusFlags::ROOTED);
    assert!(
        s.can_see(meepo, bh),
        "Meepo Earthbind root must reveal invisible enemy to Radiant (H2-140)"
    );
}
