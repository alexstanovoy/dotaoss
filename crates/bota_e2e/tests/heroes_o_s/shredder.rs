//! Timbersaw (`npc_dota_hero_shredder`) Dota 7.42 behavioral E2E tests.

use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor, ItemId,
    Order, StatusFlags, Team,
};
use bota_testkit::{ARENA_WEST, Seat, TestServer, arena_east, ms, secs};

use super::{
    HOME, PUDGE_DRAFT, RIVER, arena, dmg_amounts_by, draft_arena, fx, home_at, home_dx,
    passive_arena, pt, solo_mid,
};

fn ts() -> Seat {
    Seat::rad(HeroId::SHREDDER).at(HOME)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).at(home_dx(dx))
}

#[test]
fn shredder_l1_stats_exposure_therapy_break_and_l20_health_talent() {
    let (mut s, [ts, _]) = arena([ts(), pudge(500)]);
    let v = s.view(ts);
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence,
            v.move_speed,
            v.attack_range,
        ),
        (fx(23), fx(13), fx(24), fx(280), fx(150))
    );

    // Exposure Therapy restores ~4.5 mana at L1 when felling a tree.
    s.hero(ts).learn(Ab::WHIRLING_DEATH, 1).set_pools(100, 40);
    s.plant_tree(ts, home_dx(120));
    let mp0 = s.view(ts).mana;
    let cost = s.view(ts).ability(Ab::WHIRLING_DEATH).mana_cost.unwrap();
    s.hero(ts).cast(Ab::WHIRLING_DEATH).until_cast();
    assert!(s.view(ts).mana >= mp0 - cost + 4);

    // Break suppresses Exposure Therapy mana restore; L20R heals >= 12 HP per tree felled.
    s.hero(ts).item(ItemId::QUELLING_BLADE).set_pools(100, 40);
    s.plant_tree(ts, home_dx(120));
    s.apply_pure_break(ts);
    let mp_brk0 = s.view(ts).mana;
    s.hero(ts)
        .use_item_on(ItemId::QUELLING_BLADE, home_dx(120))
        .until_cast();
    assert!(s.view(ts).mana - mp_brk0 < 2);

    s.wait_status_end(ts, StatusFlags::BROKEN);
    s.hero(ts)
        .level(20)
        .talent("special_bonus_unique_timbersaw_exposure_therapy_health")
        .refresh_hero(true, true)
        .set_pools(40, 50);
    s.plant_tree(ts, home_dx(120));
    let hp0 = s.view(ts).hp;
    s.hero(ts)
        .use_item_on(ItemId::QUELLING_BLADE, home_dx(120))
        .until_cast();
    assert!(s.view(ts).hp >= hp0 + 12);
}

#[test]
fn whirling_death_destroys_trees_pure_damage_primary_stat_loss_and_basic_dispel() {
    let open = pt(9000, 9000);
    let (mut s, [ts, foe, _]) = passive_arena([
        Seat::rad(HeroId::SHREDDER)
            .at(open)
            .level(7)
            .learn(Ab::WHIRLING_DEATH, 4),
        Seat::dire(HeroId::PUDGE)
            .at(open + pt(200, 0))
            .level(10)
            .item(ItemId::LOTUS_ORB),
        Seat::dire(HeroId::ABADDON)
            .at(open + pt(350, 0))
            .level(3)
            .learn(Ab::APHOTIC_SHIELD, 1),
    ]);
    s.plant_tree(ts, open + pt(100, 0));
    s.plant_tree(ts, open + pt(-100, 0));
    let str0 = s.view(foe).attributes.strength;
    let hits = s
        .measure(foe, |s| {
            s.hero(ts).cast(Ab::WHIRLING_DEATH).until_cast();
            s.advance(ms(100));
        })
        .damaged(foe)
        .by(Ab::WHIRLING_DEATH)
        .kind(DamageKind::Pure)
        .amounts();
    assert_eq!(hits, [296], "L4 base 240 + 2*28 = 296 Pure");
    s.expect_effect(foe, Ef::WHIRLING_DEATH_DEBUFF);
    assert!(s.view(foe).attributes.strength < str0);

    // Basic dispel (Lotus Orb) removes Whirling Death debuff.
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.advance(ms(50));
    s.expect_no_effect(foe, Ef::WHIRLING_DEATH_DEBUFF);
}

#[test]
fn timber_chain_latches_pulls_damages_stun_interrupts_locks_walk_and_recast_miss() {
    let (mut s, [ts, foe]) = passive_arena([
        ts().level(7).learn(Ab::TIMBER_CHAIN, 4),
        pudge(300).level(15),
    ]);

    let tree_pos = home_dx(1150);
    s.plant_tree(ts, tree_pos);
    let hits = s
        .measure(foe, |s| {
            s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree_pos).until_cast();
            s.wait_until(secs(2.0), "L4 Timber Chain pulls 1150u", |s| {
                s.view(ts).pos.x.to_int() > HOME.x.to_int() + 900
                    && !s.view(ts).has_effect(Ef::TIMBER_CHAIN)
            });
        })
        .damaged(foe)
        .by(Ab::TIMBER_CHAIN)
        .kind(DamageKind::Pure)
        .amounts();
    assert_eq!(hits, [225]);

    // Stun interrupts an active pull.
    let tree2 = home_dx(900);
    s.plant_tree(ts, tree2);
    s.hero(ts)
        .at(HOME)
        .refresh_hero(true, true)
        .cast_on(Ab::TIMBER_CHAIN, tree2)
        .until_cast();
    s.wait_effect(ts, Ef::TIMBER_CHAIN);
    s.hero(foe).stun(ts, secs(1.0));
    s.advance(ms(100));
    s.expect_no_effect(ts, Ef::TIMBER_CHAIN);

    // MoveDirection locked during pull, resumes after pull ends.
    s.advance(secs(1.1));
    s.hero(ts)
        .at(HOME)
        .refresh_hero(true, true)
        .cast_on(Ab::TIMBER_CHAIN, tree2)
        .until_cast();
    s.wait_effect(ts, Ef::TIMBER_CHAIN);
    let before = s.view(ts).pos;
    s.hero(ts).order(Order::MoveDirection {
        toward: before + pt(0, 400),
    });
    s.advance(ms(60));
    assert!(s.view(ts).pos.x > before.x && s.view(ts).pos.y == before.y);
    s.wait_until(secs(2.0), "pull finishes and walk resumes north", |s| {
        !s.view(ts).has_effect(Ef::TIMBER_CHAIN) && s.view(ts).pos.y > before.y
    });

    // Recasting a miss mid-pull clears old pull modifier.
    let tree3 = home_dx(900);
    s.plant_tree(ts, tree3);
    s.hero(ts)
        .at(HOME)
        .refresh_hero(true, true)
        .cast_on(Ab::TIMBER_CHAIN, tree3)
        .until_cast();
    s.wait_effect(ts, Ef::TIMBER_CHAIN);
    s.hero(ts)
        .refresh_hero(true, true)
        .cast_on(Ab::TIMBER_CHAIN, home_at(0, 900))
        .until_cast();
    s.expect_no_effect(ts, Ef::TIMBER_CHAIN);
    s.advance(secs(1.2));
    s.expect_no_effect(ts, Ef::TIMBER_CHAIN);
}

#[test]
fn timber_chain_refuses_unseen_unit_in_fog_and_allows_visible() {
    let (mut s, [ts, foe]) = TestServer::arena([
        ts().level(7).learn(Ab::TIMBER_CHAIN, 4),
        Seat::dire(HeroId::RIKI)
            .at(home_dx(300))
            .level(6)
            .learn(Ab::CLOAK_AND_DAGGER, 3),
    ])
    .with_fog()
    .build();
    let foe_id = s.seen_hero(ts, foe).id;
    s.wait_until(secs(4.0), "Riki fades invisible", |s| {
        s.view(foe).is_invisible()
    });
    s.hero(ts)
        .try_cast_on(Ab::TIMBER_CHAIN, foe_id)
        .expect_any_rejected();
    s.apply_pure_break(foe);
    s.advance(ms(100));
    let foe_pos = s.view(foe).pos;
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, foe_pos).until_cast();
}

#[test]
fn reactive_armor_stacks_on_hits_and_evaded_misses() {
    let (mut s, [ts, foe]) = arena([
        ts().level(10)
            .learn(Ab::REACTIVE_ARMOR, 4)
            .item(ItemId::BUTTERFLY)
            .disarmed(),
        pudge(150).level(18),
    ]);
    s.hero(ts)
        .try_cast(Ab::REACTIVE_ARMOR)
        .expect_any_rejected();

    let armor0 = s.view(ts).armor;
    let m = s.checkpoint();
    let _ = s.hero(foe).attack(ts);
    s.wait_stacks(ts, Ef::REACTIVE_ARMOR_STACK, 4);
    s.wait_until(
        secs(12.0),
        "Butterfly miss still stacks Reactive Armor",
        |s| {
            s.events_for(ts)
                .since(m)
                .all()
                .any(|ev| matches!(ev.kind, EventKind::Missed { .. }))
        },
    );
    s.hero(foe).stop();
    assert!(s.view(ts).armor >= armor0 + Fixed::from_ratio(28, 10));
}

#[test]
fn reactive_armor_scepter_bomb_full_and_early_break_damage() {
    for break_early in [false, true] {
        let (mut s, [ts, foe]) = passive_arena([
            ts().level(10).learn(Ab::REACTIVE_ARMOR, 4).scepter(),
            pudge(375).level(18),
        ]);
        let dmg = dmg_amounts_by(&mut s, foe, foe, Ab::REACTIVE_ARMOR, |s| {
            s.hero(ts)
                .cast(Ab::REACTIVE_ARMOR)
                .until_effect(ts, Ef::REACTIVE_ARMOR_BOMB);
            if break_early {
                s.hero(ts).damage(160, DamageKind::Pure);
            }
            s.wait_effect_end(ts, Ef::REACTIVE_ARMOR_BOMB);
        });
        assert_eq!(dmg, [if break_early { 139 } else { 692 }]);
    }
}

#[test]
fn reactive_armor_scepter_bomb_charges_from_bkb_hero() {
    let (mut s, [ts, foe]) = passive_arena([
        ts().level(10)
            .learn(Ab::REACTIVE_ARMOR, 1)
            .talent("special_bonus_unique_timbersaw_reactive_armor_regen_per_stack")
            .scepter(),
        pudge(375).level(1).item("item_black_king_bar"),
    ]);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let dmg = dmg_amounts_by(&mut s, foe, foe, Ab::REACTIVE_ARMOR, |s| {
        s.hero(ts)
            .cast(Ab::REACTIVE_ARMOR)
            .until_effect(ts, Ef::REACTIVE_ARMOR_BOMB);
        s.advance(secs(1.05));
        s.hero(ts).damage(350, DamageKind::Pure);
        s.wait_effect_end(ts, Ef::REACTIVE_ARMOR_BOMB);
    });
    assert_eq!(dmg, [59], "200 base through 27% MR + 60% BKB = 59");
}

#[test]
fn flamethrower_cone_buildings_and_chakram_disarm_slow_reset() {
    let (mut s, [ts, foe, behind]) = passive_arena([
        ts().level(18)
            .skills(&[
                (Ab::WHIRLING_DEATH, 4),
                (Ab::TIMBER_CHAIN, 4),
                (Ab::REACTIVE_ARMOR, 4),
                (Ab::CHAKRAM, 3),
            ])
            .shard(),
        pudge(0).level(15).item(ItemId::SANGE),
        Seat::dire(HeroId::LION).at(HOME).level(15),
    ]);
    let tower = s.nearest_tower(ts, Team::Dire, HOME);
    let tpos = s.unit_view(tower).pos;
    let ts_pos = tpos + pt(-320, 0);
    s.hero(ts).at(ts_pos).invulnerable(true).face_toward(tpos);
    s.hero(foe).at(ts_pos + pt(175, 0));
    s.hero(behind).at(ts_pos + pt(-60, 0));

    let tower_hp0 = s.unit_view(tower).hp;
    s.measure(ts, |s| {
        s.hero(ts)
            .cast(Ab::FLAMETHROWER)
            .until_effect(ts, Ef::FLAMETHROWER);
        s.advance(secs(1.0));
    })
    .damaged_unit(tower.id())
    .by(Ab::FLAMETHROWER)
    .assert_any();
    s.expect_effect(foe, Ef::FLAMETHROWER_DAMAGE);
    s.expect_no_effect(behind, Ef::FLAMETHROWER_DAMAGE);
    assert!(s.unit_view(tower).hp < tower_hp0);

    // Chakram disarms Timbersaw, skips full-HP slow, Return Chakram clears disarm, ResetHero tears down.
    s.wait_effect_end(foe, Ef::FLAMETHROWER_DAMAGE);
    let foe_pos = s.view(foe).pos;
    s.hero(ts).cast_on(Ab::CHAKRAM, foe_pos).until_cast();
    s.expect_effect(ts, Ef::CHAKRAM_DISARM);
    s.expect_status(ts, StatusFlags::DISARMED);
    s.advance(secs(0.6));
    s.expect_effect(foe, Ef::CHAKRAM_DEBUFF);
    s.hero(foe).set_pools(100, 100);
    s.advance(ms(150));
    assert_eq!(s.view(foe).move_speed, fx(280));

    s.hero(ts).cast(Ab::RETURN_CHAKRAM).until_cast();
    s.wait_effect_end(ts, Ef::CHAKRAM_DISARM);

    s.hero(ts)
        .refresh_hero(true, true)
        .cast_on(Ab::CHAKRAM, foe_pos)
        .until_cast();
    s.expect_effect(ts, Ef::CHAKRAM_DISARM);
    s.hero(ts).reset_hero();
    s.advance(ms(100));
    s.expect_no_effect(ts, Ef::CHAKRAM_DISARM);
    s.expect_no_effect(ts, Ef::FLAMETHROWER);
}

#[test]
fn whirling_death_and_chakram_dormant_debuffs_activate_after_bkb() {
    let (mut s, [ts, foe]) = passive_arena([
        ts().level(7)
            .skills(&[(Ab::WHIRLING_DEATH, 4), (Ab::CHAKRAM, 1)]),
        pudge(200).level(15).item("item_black_king_bar"),
    ]);
    let (orig_ms, orig_str) = (s.view(foe).move_speed, s.view(foe).attributes.strength);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(secs(8.0));
    let fpos = s.view(foe).pos;
    s.hero(ts).cast(Ab::WHIRLING_DEATH).until_cast();
    s.hero(ts).cast_on(Ab::CHAKRAM, fpos).until_cast();
    s.advance(ms(400));
    s.expect_effect(foe, Ef::WHIRLING_DEATH_DEBUFF);
    assert_eq!(
        (s.view(foe).move_speed, s.view(foe).attributes.strength),
        (orig_ms, orig_str)
    );

    s.hero(foe).set_pools(50, 100);
    s.wait_until(
        secs(1.5),
        "dormant Whirling Death + Chakram slow activate",
        |s| {
            !s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE)
                && s.view(foe).move_speed < orig_ms
                && s.view(foe).attributes.strength < orig_str
        },
    );
}

#[test]
fn chakram_tree_felled_event_respects_fog_privacy() {
    let open = pt(9000, 9000);
    let (mut s, [ts, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHREDDER)
            .at(open)
            .level(7)
            .learn(Ab::CHAKRAM, 1),
        Seat::dire(HeroId::PUDGE).at(open + pt(1100, 0)).level(10),
    ])
    .with_fog()
    .build();
    s.start_game();
    s.time_of_day(true);
    let tree_spot = open + pt(1100, 140);
    s.plant_tree(foe, tree_spot);
    let m = s.checkpoint();
    s.hero(ts).cast_on(Ab::CHAKRAM, tree_spot).until_cast();
    let saw_fell = |s: &TestServer, seat| {
        s.events_for(seat)
            .since(m)
            .all()
            .any(|ev| matches!(ev.kind, EventKind::TreeFelled { .. }))
    };
    s.wait_until(secs(2.0), "Dire observes TreeFelled", |s| saw_fell(s, foe));
    assert!(!saw_fell(&s, ts));
}

#[test]
fn chakram_recall_swaps_in_place_on_ability_draft_bar() {
    let (mut s, [sven, foe]) = draft_arena(
        [
            (
                [Ab::RAZE_NEAR, Ab::FLAK_CANNON, Ab::WHIRLING_DEATH],
                Ab::CHAKRAM,
            ),
            PUDGE_DRAFT,
        ],
        [
            Seat::rad(HeroId::SVEN)
                .at(HOME)
                .level(18)
                .skills(&[(Ab::WHIRLING_DEATH, 4), (Ab::CHAKRAM, 3)])
                .shard()
                .scepter(),
            pudge(200),
        ],
    );
    assert_eq!(
        s.view(sven).abilities.len(),
        bota_proto::game_limits::MAX_ABILITY_SLOTS
    );
    let idx = s
        .view(sven)
        .abilities
        .iter()
        .position(|a| a.id == Ab::CHAKRAM)
        .expect("Chakram slot");
    s.hero(sven)
        .cast(Ab::FLAMETHROWER)
        .until_effect(sven, Ef::FLAMETHROWER);
    let aim = s.view(foe).pos;
    s.hero(sven).cast_on(Ab::CHAKRAM, aim).until_cast();
    assert_eq!(s.view(sven).abilities[idx].id, Ab::RETURN_CHAKRAM);
    s.hero(sven).cast(Ab::RETURN_CHAKRAM).until_cast();
    s.wait_until(secs(1.5), "Chakram returns and restores slot", |s| {
        !s.view(sven).has_effect(Ef::CHAKRAM_DISARM)
            && s.view(sven).abilities[idx].id == Ab::CHAKRAM
    });
}

#[test]
fn shredder_stationary_chakram_cuts_trees_planted_inside_its_radius() {
    let (mut s, [timber, axe]) = passive_arena([
        Seat::rad(HeroId::SHREDDER).level(6).learn(Ab::CHAKRAM, 1),
        Seat::dire(HeroId::AXE).east(450).item(ItemId::IRON_BRANCH),
    ]);
    s.hero(timber).at(ARENA_WEST).root_self(secs(10.0));
    s.hero(axe).root_self(secs(10.0));
    s.hero(timber)
        .cast_on(Ab::CHAKRAM, arena_east(300))
        .until_cast();
    s.advance(secs(1.0));
    s.hero(axe)
        .use_item_on(ItemId::IRON_BRANCH, arena_east(340))
        .until_cast();
    s.advance(ms(150));
    assert!(!s.view_of(timber).planted_trees.is_empty());
    s.advance(secs(1.6));
    assert!(s.view_of(timber).planted_trees.is_empty());
}

#[test]
fn timbersaw_scepter_reactive_armor_does_not_count_illusions() {
    let (mut s, [timber, axe]) = arena([
        Seat::rad(HeroId::SHREDDER)
            .learn(Ab::REACTIVE_ARMOR, 1)
            .scepter(),
        Seat::dire(HeroId::AXE).east(180).item(ItemId::MANTA),
    ]);
    let _ = s.spawn_manta_illusions(axe);
    s.hero(axe).at(arena_east(2000));
    let _ = s.hero(timber).cast(Ab::REACTIVE_ARMOR);
    s.advance(secs(2.0));
    let total: u32 = s.view(timber).barriers.iter().map(|b| b.remaining).sum();
    assert_eq!(total, 350);
}

#[test]
fn timbersaw_flamethrower_ignores_invulnerable_enemies() {
    let (mut s, [timber, axe]) = arena([
        Seat::rad(HeroId::SHREDDER).shard(),
        Seat::dire(HeroId::AXE).east(180).item(ItemId::CYCLONE),
    ]);
    s.hero(timber).face_toward(axe);
    s.hero(axe).use_item_on(ItemId::CYCLONE, axe).until_cast();
    s.wait_status(axe, StatusFlags::INVULNERABLE);
    let _ = s.hero(timber).cast(Ab::FLAMETHROWER);
    s.advance(secs(1.3));
    s.expect_status(axe, StatusFlags::INVULNERABLE);
    s.expect_no_effect(axe, Ef::FLAMETHROWER_DAMAGE);
}

/// H3-089 (M4): `shredder_reactive_armor` grants creep stacks (1), not hero stacks (4), from illusions.
#[test]
fn shredder_reactive_armor_does_not_grant_hero_stacks_from_illusion() {
    let (mut s, [timber, axe]) = solo_mid(
        14,
        [
            Seat::rad(HeroId::SHREDDER)
                .at(RIVER)
                .level(15)
                .max_abilities(),
            Seat::dire(HeroId::AXE)
                .at(RIVER + pt(150, 0))
                .level(15)
                .item(ItemId::MANTA),
        ],
    );
    let ills = s.spawn_manta_illusions(axe);
    s.hero(axe).at(RIVER + pt(1200, 0)).stop();
    s.unit(ills[0]).attack(timber).until_hit_on(timber);
    let first_stacks = s
        .view(timber)
        .effect_from(Inflictor::Ability(Ab::REACTIVE_ARMOR))
        .and_then(|e| e.stacks)
        .expect("illusion attack triggers Reactive Armor");
    assert_eq!(first_stacks, 1);
}
