//! Legacy Meepo tests covering non-VScript features (`AbilityDraft`, `FogOfWar`, `map_trees`,
//! `spawn_camp_neutral`, `Roshan`, `Order::Take`/`Learn`, and cross-hero death/save attributions).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EntityId, Fixed, HeroId, ItemId,
    ItemSlot, MAX_CHEAT_HIT_DAMAGE, Order, StatusFlags as Sf, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::{
    ab_amounts, ad_duel, arena_passive, dire, passive_vs_pudge, rad, wait_ab_hit,
};

fn meepo_clones(s: &TestServer, seat: SeatHandle) -> Vec<UnitHandle> {
    let main_id = s.try_view(seat).map(|u| u.id);
    let mut ids: Vec<_> = s
        .view_of(seat)
        .units()
        .filter(|u| u.hero == Some(HeroId::MEEPO) && u.team == seat.team() && Some(u.id) != main_id)
        .map(|u| u.id)
        .collect();
    ids.sort_by_key(|id| id.index());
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
fn meepo_legacy_kit_slots_learn_levels_and_draft_pool() {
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
        s.view(meepo).ability(Ab::DIVIDED_WE_STAND).learnable(),
        Some(false)
    );
    s.hero(meepo).level(3);
    assert_eq!(
        s.view(meepo).ability(Ab::DIVIDED_WE_STAND).learnable(),
        Some(true)
    );
    assert_eq!(
        s.view(meepo).ability_bar(),
        [Ab::EARTHBIND, Ab::POOF, Ab::RANSACK, Ab::DIVIDED_WE_STAND]
    );
    let pool = dotaoss_core::draftable_kit(HeroId::MEEPO).expect("draft pool");
    assert_eq!(
        (pool.basics, pool.ultimate),
        ([Ab::EARTHBIND, Ab::POOF, Ab::RANSACK], Ab::DIVIDED_WE_STAND)
    );
    assert!(dotaoss_core::is_hero_innate(Ab::GEOMANCY));
}

#[test]
fn meepo_legacy_earthbind_breaks_tp_reveals_invis_and_leaves_roshan_unbound() {
    // 1. TP cancel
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

    // 2. Reveals invisible target in fog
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

    // 3. Leaves Roshan unbound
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
fn meepo_legacy_geomancy_tree_regen_and_ransack_dark_troll() {
    // Tree regen via map statics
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

    // Ransack 60% against neutral Dark Troll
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
fn meepo_legacy_clone_inventory_bottle_loot_disperser_and_mkb_apportionment() {
    let (mut s, [meepo, _]) = TestServer::arena([
        rad(HeroId::MEEPO, 4, &[(Ab::DIVIDED_WE_STAND, 1)]).items([
            ItemId::BOTTLE,
            ItemId::PHASE_BOOTS,
            ItemId::DISPERSER,
        ]),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    let clone = wait_clones(&mut s, meepo, 1)[0];
    assert!(!s.unit_view(clone).has_item(ItemId::BOTTLE));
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

    let drop_spot = arena_east(50);
    s.hero(meepo).drop_item(ItemId::PHASE_BOOTS, drop_spot);
    let loot = s.view_of(meepo).loot[0].id;
    s.unit(clone)
        .at(drop_spot)
        .hold()
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(loot),
        })
        .expect_any_rejected();

    // Statistical MKB proc chance apportionment across 1, 2, 4 bodies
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
                    .kind(DamageKind::Physical)
                    .count()
                    >= 40
            });
        });
        (
            log.damaged(axe)
                .by_source(main_id)
                .by_attack()
                .kind(DamageKind::Magical)
                .count(),
            log.damaged(axe)
                .by_source(main_id)
                .by_attack()
                .kind(DamageKind::Physical)
                .count(),
        )
    };
    let ((p1, h1), (p2, h2), (p4, h4)) = (
        measure_mkb_procs(0),
        measure_mkb_procs(1),
        measure_mkb_procs(3),
    );
    assert!(
        (h1, h2, h4) == (40, 40, 40)
            && (26..=38).contains(&p1)
            && (11..=22).contains(&p2)
            && (4..=13).contains(&p4)
            && p2 < p1
            && p4 < p2
    );
}

#[test]
fn meepo_legacy_cross_hero_clone_deaths_and_urn_vessel() {
    // Wraith Delay breaks linked death until spirit expires
    let (mut s, [meepo, foe, _]) = TestServer::arena([
        rad(HeroId::MEEPO, 18, &[(Ab::DIVIDED_WE_STAND, 3)]),
        Seat::dire(HeroId::PUDGE).east(2500),
        Seat::rad(HeroId::WRAITH_KING).offset(200, 200).scepter(),
    ])
    .passive()
    .build();
    let clone = wait_clones(&mut s, meepo, 3)[0];
    s.kill_credited(foe, clone);
    s.wait_effect(clone, Ef::WRAITH_DELAY);
    assert_eq!(s.player(meepo).deaths, 0);
    s.wait_for_death(meepo, 9.s());
    assert!(meepo_clones(&s, meepo).is_empty());
    assert_eq!((s.player(meepo).deaths, s.player(foe).kills), (1, 1));

    // Duel, Finger, Flesh Heap, and XP centered on killed clone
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
    let (xp_lion0, xp_axe0) = (s.player(lion).xp(), s.player(beside_main).xp());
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
    assert!(s.player(lion).xp() > xp_lion0 && s.player(beside_main).xp() == xp_axe0);

    // Brain Drain + Bane Ichor + Culling Blade vs Aegis + Urn/Vessel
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
    assert!(s.try_unit_view(clone).is_none());
    // Live Dota 7.42a (build 7029): a hero that will rise again was culled all the same.
    assert_eq!(
        s.view(axe).ability_cooldown_remaining(Ab::CULLING_BLADE),
        0.s()
    );
    s.expect_effect(axe, Ef::CULLING_BLADE_PERMANENT);

    for item in [ItemId::URN_OF_SHADOWS, ItemId::SPIRIT_VESSEL] {
        let (mut s, [meepo, foe]) = meepo_passive(2500, 4, &[], 1);
        s.hero(meepo).item(item);
        let clone = meepo_clones(&s, meepo)[0];
        let foe_pos = s.view(foe).pos;
        s.unit(clone).at(foe_pos - Vec2::from_ints(120, 0)).hold();
        s.advance(0.1.s());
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
fn meepo_legacy_poof_drafted_2000u_enemy_illusion_and_fling_saves() {
    // Poof rejects enemy-hero illusion owned by Meepo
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

    // Drafted Poof reaches 2000u allied creep
    let (mut s, [meepo, foe]) = ad_duel(
        vec![Ab::EARTHBIND, Ab::POOF, Ab::RANSACK, Ab::HEX],
        rad(HeroId::MEEPO, 6, &[(Ab::POOF, 1)]),
        5000,
        true,
    );
    let from = s.view(meepo).pos;
    let at = from + Vec2::from_ints(2000, 0);
    let near = s.spawn_demo_melee_creep(meepo, Team::Radiant, at);
    s.hero(foe).control(near, ControlKind::Root, 15.s());
    s.unit(near).at(at).hold();
    s.hero(meepo).cast_on(Ab::POOF, near).until_cast();
    s.wait_until(2.s(), "drafted Poof lands at 2000u allied creep", |s| {
        s.view(meepo).pos.within(at, Fixed::from_int(100))
    });

    // Fling partner share through Aphotic Shield & Aeon Disk without feeding Fatal Bonds,
    // plus carried allied creep share.
    for mode in ["aphotic", "aeon"] {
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
        s.hero(distant).at(arena_east(1200)).hold();
        s.hero(meepo).at(ARENA_WEST).hold();
        if mode == "aphotic" {
            s.hero(abaddon)
                .cast_on(Ab::APHOTIC_SHIELD, clone)
                .until_cast();
        } else {
            s.hero(meepo).item(ItemId::AEON_DISK);
            s.advance(0.1.s());
            let drop_hp = (s.unit_view(clone).max_hp * 29 / 100) as u16;
            s.hero(warlock).damage_on(clone, drop_hp, DamageKind::Pure);
        }
        s.hero(meepo)
            .cast_on(Ab::DIVIDED_WE_STAND, clone)
            .until_cast();
        let mark = s.checkpoint();
        s.hero(warlock)
            .use_item_on(ItemId::DAGON, meepo)
            .until_hit();
        let clone_dmg = s.events_for(meepo).since(mark).damaged(clone).amounts();
        if mode == "aphotic" {
            assert!(clone_dmg.is_empty() || clone_dmg == [0]);
        } else {
            s.expect_effect(clone, Ef::AEON_DISK_BUFF);
        }
        s.events_for(distant)
            .since(mark)
            .damaged(distant)
            .assert_none();
    }
}

#[test]
fn a_flung_unit_shows_300_around_it_from_above_until_it_lands() {
    // Dota 7.42a, build 7029, a side that sees nothing else: 300 around the flung unit on its way, nothing while it is
    // held and nothing from the moment it lands. A hero amid his own Sprout is hidden from all sight on the ground.
    let hidden = arena_offset(300, 250);
    let (mut s, [meepo, furion]) = TestServer::arena([
        rad(HeroId::MEEPO, 24, &[(Ab::DIVIDED_WE_STAND, 1)]).shard(),
        dire(HeroId::FURION, 0, 25, &[(Ab::SPROUT, 4)]).at(hidden),
    ])
    .with_fog()
    .day()
    .passive()
    .build();
    let clone = wait_clones(&mut s, meepo, 1)[0];
    s.unit(clone).at(ARENA_WEST + Vec2::from_ints(80, 0)).hold();
    s.hero(furion).cast_on(Ab::SPROUT, furion).until_cast();
    s.wait_until(0.5.s(), "the ring hides him", |s| {
        s.entity_of(meepo, furion).is_none()
    });
    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, clone)
        .until_cast();
    s.advance(200.ms());
    assert!(s.entity_of(meepo, furion).is_none(), "a held unit");
    s.hero(meepo)
        .cast_on(Ab::FLING_RELEASE, arena_east(600))
        .until_cast();
    s.wait_until(0.6.s(), "the flung unit passes him", |s| {
        s.entity_of(meepo, furion).is_some()
    });
    let seen_at = s.game_time();
    s.wait_until(0.6.s(), "it has passed", |s| {
        s.entity_of(meepo, furion).is_none()
    });
    // 250 beside a way of 1000 a second, he is within 300 for 331 of it.
    let seen = dotaoss_scenarios::frames(s.game_time() - seen_at);
    assert!((9..=11).contains(&seen), "{seen} ticks in sight");
}
