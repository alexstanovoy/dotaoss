//! Protocol-only causal E2E tests for Io (`npc_dota_hero_wisp`).

use dotaoss_core::exact_attack_speed;
use dotaoss_proto::{DraftedKit, SlotId};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::WISP)
}

#[test]
fn wisp_l1_stats_and_equilibrium_innate_scales_with_hp_and_self_heal_once() {
    let (mut s, [io, foe]) = duel(me(), pudge_at(400));
    {
        let st = s.view(io);
        assert_eq!(st.move_speed, Fixed::from_int(320));
        assert_eq!(st.attack_range, Fixed::from_int(500));
        assert_eq!(st.attributes.strength.to_int(), 19);
        assert_eq!(st.attributes.agility.to_int(), 14);
        assert_eq!(st.attributes.intelligence.to_int(), 21);
    }
    // Full HP (L1): Equilibrium grants +4.3% spell amp; at 10% HP it drops to +0.43%.
    s.hero(io).item("item_dagon");
    let dmg_full = s
        .measure(io, |s| {
            s.hero(io)
                .use_item_on("item_dagon", foe)
                .until_damage_on(foe);
        })
        .damaged(foe)
        .total();

    s.hero(foe).set_pools(100, 100);
    s.hero(io).refresh_hero(true, true).set_pools(10, 100);
    let dmg_low = s
        .measure(io, |s| {
            s.hero(io)
                .use_item_on("item_dagon", foe)
                .until_damage_on(foe);
        })
        .damaged(foe)
        .total();
    // Level 1 Pudge keeps 73%. Dagon 1 deals 400. Equilibrium scales the
    // 430 basis-point bonus with Io's health share.
    let hit = |amp: i64| ((400 * (10000 + amp) * 73 + 999999) / 1_000_000) as i32;
    assert_eq!((dmg_full, dmg_low), (hit(430), hit(43)));

    // L30 at 50% HP: Equilibrium is 12.7% -> +6.35%, which raises Io's own heal twice: as his
    // outgoing heal and as the heal he receives (Dota 7.42a, build 6997: see
    // `dotaoss_bug_io_equilibrium_does_not_amplify_self_heals`). 250 × 1.0635² = 282.76, and the
    // health a fraction below half raises the share by under one.
    let (mut s2, [io2, _foe2]) = duel(
        me().level(30).item("item_mekansm").pools(50, 100),
        pudge_at(400),
    );
    let healed = s2
        .measure(io2, |s| {
            s.hero(io2).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(io2)
        .total();
    assert!((282..=283).contains(&healed), "healed={healed}");
}

#[test]
fn tether_links_speed_transfers_hp_mana_shard_beam_bkb_and_breaks() {
    let (mut s, [io, foe, ally]) = arena_passive([
        me().level(10)
            .learn(Ab::WISP_TETHER, 4)
            .items(["item_mekansm", "item_arcane_boots"]),
        pudge_at(1200),
        Seat::rad(Hero::SVEN).east(200),
    ]);
    assert_eq!(s.view(ally).move_speed, Fixed::from_int(325));
    assert!(s.view(io).ability_bar().contains(&Ab::WISP_TETHER));
    assert!(!s.view(io).ability_bar().contains(&Ab::WISP_TETHER_BREAK));

    s.hero(io)
        .cast_on(Ab::WISP_TETHER, ally)
        .until_effect(ally, Ef::WISP_TETHER_HASTE);
    s.expect_effect(io, Ef::WISP_TETHER);
    assert_eq!(s.view(ally).move_speed, Fixed::from_int(364));
    assert_eq!(s.view(ally).move_speed, s.view(io).move_speed);
    assert!(s.view(io).ability_bar().contains(&Ab::WISP_TETHER_BREAK));
    assert!(!s.view(io).ability_bar().contains(&Ab::WISP_TETHER));

    // Heal + restore mana on full-HP/full-mana Io -> transfers 115% to wounded/OOM ally.
    s.hero(ally).set_pools(25, 10);
    s.hero(io).refresh_hero(false, true);
    let (ally_hp0, ally_mp0) = (s.view(ally).hp, s.view(ally).mana);
    s.hero(io)
        .use_item("item_mekansm")
        .until_cast()
        .use_item("item_arcane_boots")
        .until_cast();
    s.advance(0.1.s());
    assert!(s.view(ally).hp > ally_hp0 + 500 && s.view(ally).mana > ally_mp0 + 140);

    // Shard beam slows & deals Magical/0.5s beat, and heals Io even against BKB (without slowing BKB).
    s.hero(io).shard().set_pools(50, 100);
    let mid = Vec2 {
        x: Fixed {
            raw: (s.view(io).pos.x.raw + s.view(ally).pos.x.raw) / 2,
        },
        y: s.view(io).pos.y,
    };
    s.hero(foe).at(mid);
    let beam_dmg = s
        .measure(io, |s| {
            s.advance(0.65.s());
        })
        .damaged(foe)
        .by(Ab::WISP_TETHER)
        .total();
    s.expect_effect(foe, Ef::WISP_TETHER_SLOW);
    assert!(beam_dmg >= 40);

    s.activate_bkb(foe);
    let bkb_ms = s.view(foe).move_speed;
    let bkb_log = s.measure(io, |s| {
        s.advance(0.55.s());
    });
    assert!(bkb_log.damaged(foe).by(Ab::WISP_TETHER).total() > 0);
    assert!(bkb_log.heals().on(io).by(Ab::WISP_TETHER).total() > 0);
    assert_eq!(s.view(foe).move_speed, bkb_ms);

    // Break Tether cleanly.
    s.hero(io).cast(Ab::WISP_TETHER_BREAK).until_cast();
    s.expect_no_effect(io, Ef::WISP_TETHER);
    s.expect_no_effect(ally, Ef::WISP_TETHER_HASTE);
}

#[test]
fn spirits_orbit_in_out_and_hero_explosion_damage() {
    let (mut s, [io, foe]) = duel(me().level(15).learn(Ab::WISP_SPIRITS, 4), pudge_at(425));
    let mark = s.checkpoint();
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.expect_effect(io, Ef::WISP_SPIRITS);
    s.hero(io).cast(Ab::WISP_SPIRITS_IN).until_cast();
    s.advance(0.5.s());
    s.hero(io).cast(Ab::WISP_SPIRITS_OUT).until_cast();
    s.wait_until(4.s(), "Spirits explode on enemy hero", |s| {
        s.events_for(io)
            .since(mark)
            .damaged(foe)
            .by(Ab::WISP_SPIRITS)
            .total()
            > 0
    });
    let hits = s
        .events_for(io)
        .since(mark)
        .damaged(foe)
        .by(Ab::WISP_SPIRITS)
        .amounts();
    assert!(hits.iter().all(|&d| d == 72), "hits={hits:?}");
}

#[test]
fn spirits_scepter_passive_spawn_and_active_detonation() {
    let (mut s, [io, foe]) = duel(
        me().level(10).learn(Ab::WISP_SPIRITS, 4).scepter(),
        pudge_at(650),
    );
    s.advance(5.2.s());
    let dmg = s
        .measure(io, |s| {
            s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
            s.advance(0.5.s());
        })
        .damaged(foe)
        .by(Ab::WISP_SPIRITS)
        .total();
    assert!(dmg > 0);
}

#[test]
fn spirits_track_per_creep_touch_cd_independently() {
    let (mut s, [io, _foe]) = duel(me().level(10).learn(Ab::WISP_SPIRITS, 4), pudge_at(2000));
    let c1 = s.spawn_demo_melee_creep(io, Team::Dire, arena_east(425));
    let c2 = s.spawn_demo_melee_creep(io, Team::Dire, ARENA_WEST + Vec2::from_ints(425, 35));
    let mc = s.checkpoint();
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.wait_until(3.5.s(), "both creeps touched by Spirit", |s| {
        s.events_for(io)
            .since(mc)
            .damaged(c1)
            .by(Ab::WISP_SPIRITS)
            .any()
            && s.events_for(io)
                .since(mc)
                .damaged(c2)
                .by(Ab::WISP_SPIRITS)
                .any()
    });
}

#[test]
fn overcharge_buffs_io_and_tethered_ally_with_as_and_pct_regen() {
    let (mut s, [io, _foe, ally]) = arena_facing([
        me().level(20)
            .skills(&[(Ab::WISP_TETHER, 4), (Ab::WISP_OVERCHARGE, 4)])
            .talent(TalentSlot(1)) // L10R +1s Overcharge duration
            .talent(TalentSlot(5)), // L20R +0.2% max HP regen
        pudge_at(500),
        Seat::rad(Hero::SVEN).east(200),
    ]);
    let io_as0 = exact_attack_speed(s.view(io).as_view());
    let ally_as0 = exact_attack_speed(s.view(ally).as_view());
    let ally_regen0 = s.view(ally).hp_regen;

    s.hero(io)
        .cast_on(Ab::WISP_TETHER, ally)
        .until_cast()
        .cast(Ab::WISP_OVERCHARGE)
        .until_cast();
    s.expect_effect(io, Ef::WISP_OVERCHARGE);
    s.expect_effect(ally, Ef::WISP_OVERCHARGE);
    assert_eq!(
        exact_attack_speed(s.view(io).as_view()),
        io_as0 + Fixed::from_int(110)
    );
    assert_eq!(
        exact_attack_speed(s.view(ally).as_view()),
        ally_as0 + Fixed::from_int(110)
    );
    assert!(s.view(ally).hp_regen > ally_regen0);
}

#[test]
fn relocate_global_return_and_duel_locked_ally_stays() {
    let (mut s, [io, _foe, ally, lc]) = arena_passive([
        me().level(25)
            .skills(&[(Ab::WISP_TETHER, 4), (Ab::WISP_RELOCATE, 3)])
            .talent(TalentSlot(7)), // L25R -2s Relocate delay
        pudge_at(2500),
        Seat::rad(Hero::SVEN).east(200),
        dire(Hero::LEGION_COMMANDER, 320)
            .level(6)
            .learn(Ab::DUEL, 1),
    ]);
    let origin = s.view(io).pos;
    let dest = origin + Vec2::from_ints(1500, 500);

    // Tether ally hero -> Relocate both -> return after 12s.
    s.hero(io)
        .cast_on(Ab::WISP_TETHER, ally)
        .until_cast()
        .cast_on(Ab::WISP_RELOCATE, dest)
        .until_effect(io, Ef::WISP_RELOCATE_RETURN);
    assert!(s.view(io).pos.within(dest, Fixed::from_int(120)));
    assert!(s.view(ally).pos.within(dest, Fixed::from_int(400)));
    s.wait_for_effect_end(io, Ef::WISP_RELOCATE_RETURN, 13.s());
    assert!(s.view(io).pos.within(origin, Fixed::from_int(120)));
    assert!(s.view(ally).pos.within(origin, Fixed::from_int(400)));

    // Duel-locked tethered ally is NOT extracted by Relocate.
    if s.view(io).ability_bar().contains(&Ab::WISP_TETHER_BREAK) {
        s.hero(io).cast(Ab::WISP_TETHER_BREAK).until_cast();
    }
    s.hero(io).refresh_hero(true, true);
    s.hero(ally).at(east(origin, 200));
    s.hero(lc).at(east(origin, 320));
    s.hero(io)
        .cast_on(Ab::WISP_TETHER, ally)
        .until_cast()
        .cast_on(Ab::WISP_RELOCATE, dest)
        .until_cast();
    s.hero(lc).cast_on(Ab::DUEL, ally).until_cast();
    s.wait_for_effect(io, Ef::WISP_RELOCATE_RETURN, 3.s());
    assert!(s.view(io).pos.within(dest, Fixed::from_int(120)));
    assert!(s.view(ally).pos.within(origin, Fixed::from_int(500)));
}

#[test]
fn relocate_leaves_tethered_lane_creep_behind() {
    let (mut s, [io, _foe]) = duel(
        me().level(25)
            .skills(&[(Ab::WISP_TETHER, 4), (Ab::WISP_RELOCATE, 3)])
            .talent(TalentSlot(7)),
        pudge_at(2500),
    );
    let origin = s.view(io).pos;
    let dest = origin + Vec2::from_ints(1500, 500);
    let creep = s.spawn_demo_melee_creep(io, Team::Radiant, east(origin, 150));
    let creep_pos = s.unit_view(creep).pos;
    s.hero(io)
        .cast_on(Ab::WISP_TETHER, creep)
        .until_effect(creep, Ef::WISP_TETHER_HASTE)
        .cast_on(Ab::WISP_RELOCATE, dest)
        .until_cast();
    s.advance(0.6.s());
    s.expect_effect(creep, Ef::WISP_TETHER_HASTE);
    s.wait_for_effect(io, Ef::WISP_RELOCATE_RETURN, 3.s());
    assert!(s.view(io).pos.within(dest, Fixed::from_int(150)));
    assert_eq!(s.unit_view(creep).pos, creep_pos);
    assert!(!s.unit_view(creep).pos.within(dest, Fixed::from_int(650)));
    s.wait_for_effect_end(io, Ef::WISP_RELOCATE_RETURN, 13.s());
}

#[test]
fn relocate_self_cast_warns_enemies_at_fountain_without_revealing_origin() {
    let (mut s, [io, foe]) = arena_fog([me().level(6).learn(Ab::WISP_RELOCATE, 1), pudge_at(3500)]);
    let fountain = dotaoss_core::fountain_landing_aim(
        dotaoss_core::map_of(dotaoss_core::DOTA_ID),
        Team::Radiant,
    );
    s.hero(io).cast_on(Ab::WISP_RELOCATE, io).until_cast();
    s.advance(0.2.s());
    assert!(s.entity_of(foe, io).is_none());
    let warnings = &s.view_of(foe).relocate_warnings;
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].destination, fountain);
}

#[test]
fn relocate_leash_cancels_outbound_and_manta_banish_prevents_return() {
    let (mut s, [io, slark]) = duel(
        me().level(6).learn(Ab::WISP_RELOCATE, 1).item(Item::MANTA),
        dire(Hero::SLARK, 300).level(4).learn(Ab::POUNCE, 4),
    );
    let orig = s.view(io).pos;
    let dst = orig + Vec2::from_ints(1200, 800);
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dst).until_cast();
    s.advance(0.5.s());
    s.hero(slark)
        .face_toward(io)
        .cast(Ab::POUNCE)
        .until_effect(io, Ef::POUNCE_LEASH);
    // In Dota 7.42a build 6997 Slark keeps attacking after Pounce. Keep Io alive for Relocate.
    s.hero(slark).stop();
    s.advance(3.8.s());
    assert!(s.view(io).pos.within(orig, Fixed::from_int(350)));

    // Clean Relocate then Manta Style right before 12s return expires -> stays at relocated spot.
    s.wait_for_effect_end(io, Ef::POUNCE_LEASH, 4.s());
    s.hero(io)
        .at(orig)
        .refresh_hero(true, true)
        .cast_on(Ab::WISP_RELOCATE, dst)
        .until_effect(io, Ef::WISP_RELOCATE_RETURN);
    let relocated = s.view(io).pos;
    assert_ne!(relocated, orig);
    s.wait_until(12.5.s(), "Relocate return nearly due", |s| {
        s.view(io)
            .effect_remaining(Ef::WISP_RELOCATE_RETURN)
            .is_some_and(|r| r <= 0.08.s())
    });
    s.hero(io).use_item(Item::MANTA).until_cast();
    s.advance(0.3.s());
    assert!(s.view(io).pos.within(relocated, Fixed::from_int(150)));
}

#[test]
fn wisp_crowded_ability_draft_keeps_sub_abilities_castable_and_resets() {
    let (mut s, [io, _foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::WISP_TETHER, Ab::WISP_SPIRITS, Ab::RAZE_NEAR],
                Ab::FALSE_PROMISE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
            DraftedKit::from_picks(
                SlotId(2),
                [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY],
                Ab::GODS_STRENGTH,
            ),
        ])
        .seats([
            me().at(ARENA_WEST)
                .level(30)
                .skills(&[
                    (Ab::WISP_TETHER, 1),
                    (Ab::WISP_SPIRITS, 1),
                    (Ab::RAZE_NEAR, 1),
                    (Ab::FALSE_PROMISE, 1),
                ])
                .shard()
                .scepter(),
            pudge_at(1200),
            Seat::rad(Hero::SVEN).east(175),
        ])
        .build();
    s.hero(io).cast_on(Ab::WISP_TETHER, ally).until_cast();
    assert!(s.view(io).ability_bar().contains(&Ab::WISP_TETHER_BREAK));
    s.hero(io).cast(Ab::WISP_TETHER_BREAK).until_cast();
    assert!(s.view(io).ability_bar().contains(&Ab::WISP_TETHER));
    s.hero(io)
        .cast(Ab::WISP_SPIRITS_IN)
        .until_cast()
        .cast(Ab::WISP_SPIRITS_OUT)
        .until_cast();
    let io_pos = s.view(io).pos;
    s.hero(io).cast_on(Ab::RAIN_OF_DESTINY, io_pos).until_cast();
    assert!(s.ground_zone_count(io, Ab::RAIN_OF_DESTINY) >= 1);

    s.hero(io).reset_hero();
    s.expect_no_effect(io, Ef::WISP_TETHER);
}

#[test]
fn wisp_mutual_tether_with_tempest_double_does_not_loop() {
    let (mut s, [io, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::WISP_TETHER, Ab::FIREBLAST, Ab::FADE_BOLT],
                Ab::TEMPEST_DOUBLE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            me().at(ARENA_WEST)
                .level(30)
                .skills(&[(Ab::WISP_TETHER, 1), (Ab::TEMPEST_DOUBLE, 1)])
                .talent(TalentSlot(6)),
            pudge_at(250).level(30).passive(),
        ])
        .build();
    s.hero(io)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(150))
        .until_cast();
    let main_id = s.view(io).id;
    let double = s.require_unit(io, |u| {
        u.id != main_id && u.hero == Some(Hero::WISP) && !u.is_illusion
    });
    s.unit(double).stop();
    s.hero(io).cast_on(Ab::WISP_TETHER, double).until_cast();
    s.unit(double).cast_on(Ab::WISP_TETHER, io).until_cast();

    let log = s.measure(io, |s| {
        s.hero(io).attack(foe).until_hit().stop();
        s.advance(0.6.s());
    });
    let io_hits = log.damaged(foe).by_source_seat(io).amounts();
    let double_hits = log.damaged(foe).by_source(double.id()).amounts();
    assert!(!io_hits.is_empty());
    assert!(
        !double_hits.is_empty() && double_hits.len() <= 2,
        "{double_hits:?}"
    );
}

#[test]
fn wisp_spirits_retain_selected_orbit_radius_after_expiry_and_recast() {
    let test_recast_orbit = |narrow_first: bool| {
        let (mut s, [io, near, far]) =
            arena_of([me().level(19).max_abilities(), axe_at(2000), sven_at(2200)]);
        if narrow_first {
            s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
            s.advance(400.ms());
            s.hero(io).cast(Ab::WISP_SPIRITS_IN).until_cast();
            s.advance(18.s());
            s.hero(io).refresh_hero(true, true);
        }
        s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
        s.advance(2.5.s());
        let log = s.measure(io, |s| {
            s.hero(near).at(ARENA_WEST + Vec2::from_ints(0, 200)).stop();
            s.hero(far).at(ARENA_WEST + Vec2::from_ints(0, -455)).stop();
            s.advance(3.s());
        });
        (
            log.damaged(near).by(Ab::WISP_SPIRITS).any(),
            log.damaged(far).by(Ab::WISP_SPIRITS).any(),
        )
    };
    assert_eq!(test_recast_orbit(false), (false, true));
    assert_eq!(test_recast_orbit(true), (true, false));
}

#[test]
fn wisp_tether_uses_320_base_speed_floor_with_slower_ally() {
    let (mut s, [io, cm, _axe]) = arena_of([
        me().learn(Ab::WISP_TETHER, 1).item("item_boots"),
        Seat::rad(Hero::CRYSTAL_MAIDEN).east(250),
        axe_at(1200),
    ]);
    assert_eq!(s.view(io).move_speed.to_int(), 365);
    s.hero(io)
        .cast_on(Ab::WISP_TETHER, cm)
        .until_effect(cm, Ef::WISP_TETHER_HASTE);
    assert_eq!(s.view(cm).move_speed.to_int(), 296);
    assert_eq!(s.view(io).move_speed.to_int(), 320);
}

#[test]
fn io_tether_latch_stops_pulling_when_io_is_stunned() {
    let (mut s, [io, axe, _sven]) = arena_of([
        me().level(18).max_abilities().refresh(),
        Seat::rad(Hero::AXE).at(arena_offset(1050, 0)),
        Seat::dire(Hero::SVEN).at(arena_offset(1850, 0)),
    ]);
    let origin = s.view(io).pos;
    s.hero(io).cast_on(Ab::WISP_TETHER, axe);
    s.advance(68.ms());
    assert_ne!(s.view(io).pos, origin);
    assert!(!s.view(io).pos.within(s.view(axe).pos, Fixed::from_int(500)));
    s.hero(io).stun(io, 2.s());
    let stunned_at = s.view(io).pos;
    s.advance(0.27.s());
    assert!(s.view(io).is_stunned());
    assert!(s.view(io).pos.within(stunned_at, Fixed::from_ratio(1, 100)));
}

#[test]
fn wisp_tether_latch_pulls_out_of_root_and_leash() {
    let (mut s, [io, sven, axe]) = arena_of([
        me().learn(Ab::WISP_TETHER, 1),
        Seat::rad(Hero::SVEN).east(950),
        axe_at(250).item("item_rod_of_atos"),
    ]);
    s.hero(axe)
        .root_self(10.s())
        .disarm_self(10.s())
        .use_item_on("item_rod_of_atos", io)
        .until_cast();
    s.wait_for_status(io, Sf::ROOTED, 1.s());
    let before = s.view(io).pos;
    s.hero(io)
        .try_cast_on(Ab::WISP_TETHER, sven)
        .allow_rejected();
    s.advance(850.ms());
    assert_eq!(dist_units(s.view(io).pos, before), 0);
}

#[test]
fn wisp_spirits_detonate_on_illusions_and_ignore_creep_heroes() {
    let (mut s, [_io, ld]) = arena_of([
        me().level(7).scepter().learn(Ab::WISP_SPIRITS, 4),
        dire(Hero::LONE_DRUID, 500),
    ]);
    s.hero(ld)
        .root_self(25.s())
        .disarm_self(25.s())
        .cast(Ab::SPIRIT_BEAR)
        .until_cast();
    let bear = s.wait_spawn(ld, "Spirit Bear", |u| u.kind == UnitKind::CreepHero);
    s.hero(ld).at(arena_east(3000));
    s.unit(bear)
        .at(arena_east(425))
        .root_self(15.s())
        .disarm_self(15.s());

    let max_hit = s
        .measure(ld, |s| {
            s.wait_for_unit_effect(bear, Ef::WISP_SPIRITS_SLOW, 5.s());
        })
        .damaged(bear)
        .by(Ab::WISP_SPIRITS)
        .amounts()
        .into_iter()
        .max()
        .unwrap_or(0);
    assert!(
        max_hit >= 60,
        "Spirits detonate on Spirit Bear: max_hit={max_hit}"
    );

    // Manta illusion passes through as creep (damaged, never gets hero slow).
    s.unit(bear).at(arena_east(3000));
    s.hero(ld).at(arena_east(425)).item(Item::MANTA);
    let _ = s.spawn_manta_illusions(ld);
    s.hero(ld).at(arena_east(3000));
    let illu = s.illusions_on_team(ld, Team::Dire)[0];
    s.unit(illu)
        .at(arena_east(425))
        .root_self(15.s())
        .disarm_self(15.s());
    let illu_hits = s
        .measure(ld, |s| {
            s.assert_stays(4.s(), "illusion never gets Spirits hero slow", |s| {
                !s.try_unit_view(illu)
                    .is_some_and(|u| u.has_effect(Ef::WISP_SPIRITS_SLOW))
            });
        })
        .damaged(illu)
        .by(Ab::WISP_SPIRITS)
        .count();
    assert!(illu_hits > 0);
}

/// M14 / heroes-04 WSP-15: Relocate completes when a brief Silence expires before teleport moment.
#[test]
fn wisp_relocate_completes_when_brief_silence_expires_before_teleport() {
    let (mut s, [wisp, axe]) = arena_of([me().level(18).max_abilities(), axe_at(250)]);
    let dest = Vec2::from_ints(5000, 5000);
    s.hero(wisp).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.advance(0.5.s());
    s.hero(axe).control(wisp, ControlKind::Silence, 0.5.s());
    s.wait_within(wisp, dest, 10);
    assert_eq!(s.view(wisp).pos, dest);
}

/// Dota leaves the enemy at base speed when it stands beside the tether.
/// `crates/dotaoss_server/src/game/systems/wisp.rs:21` detects enemies up to 80 units from the segment.
#[test]
fn dotaoss_bug_tether_does_not_slow_an_enemy_outside_the_beam() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [io, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::WISP).learn(Ab::WISP_TETHER, 1).passive(),
        Seat::rad(HeroId::AXE).offset(130, 100).passive(),
        Seat::dire(HeroId::SVEN).east(130).passive(),
    ])
    .build();
    s.hero(io).cast_on(Ab::WISP_TETHER, axe).until_cast();
    s.advance(300.ms());
    s.observe(sven).move_speed.assert_eq(fixed!(325));
}

/// Dota lets rooted Io begin Relocate and pay its mana cost. The override in
/// `crates/dotaoss_core/src/heroes/wisp/definition.rs:15` refuses the cast while rooted.
#[test]
fn dotaoss_bug_relocate_can_begin_while_io_is_rooted() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::ControlKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [io]) = TestServer::arena([Seat::rad(HeroId::WISP)
        .level(6)
        .learn(Ab::WISP_RELOCATE, 1)
        .mana(300)
        .passive()])
    .build();
    s.hero(io).control(io, ControlKind::Root, 6.s());
    s.advance(66.ms());
    s.observe(io).rooted.assert_true();
    s.hero(io)
        .try_cast_on(Ab::WISP_RELOCATE, arena_east(130))
        .allow_rejected();
    s.advance(200.ms());
    s.observe(io).mana.assert_lt(300);
}
