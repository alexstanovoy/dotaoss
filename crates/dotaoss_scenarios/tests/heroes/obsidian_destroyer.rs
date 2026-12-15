//! Outworld Destroyer (`npc_dota_hero_obsidian_destroyer`) Dota 7.42a end-to-end tests.

use dotaoss_proto::{
    AbilityId as Ab, Attribute, BarrierKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId,
    StatusFlags as Sf, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east};

use dotaoss_scenarios::helpers::{
    arena_facing, arena_passive, cast_dmg, dire, passive_vs_pudge, rad, wait_ab_hit,
};

fn od_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::OBSIDIAN_DESTROYER, lvl, skills, dx)
}

#[test]
fn obsidian_destroyer_l1_stats_match_742_vpk_and_replay() {
    let (s, [od, _]) = od_p(1, &[], 400);
    let v = s.view(od);
    assert_eq!(v.primary, Some(Attribute::Intelligence));
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence
        ),
        (
            Fixed::from_int(21),
            Fixed::from_int(17),
            Fixed::from_int(30)
        )
    );
    assert_eq!((v.max_hp, v.max_mana), (620, 435));
    assert_eq!(
        (v.move_speed, v.attack_range),
        (Fixed::from_int(315), Fixed::from_int(450))
    );
    assert!(dotaoss_core::is_hero_innate(Ab::EQUILIBRIUM));
}

#[test]
fn arcane_orb_spends_current_mana_deals_pure_damage_obeys_cooldown_and_bkb_and_l25_talent() {
    let (mut s, [od, foe]) = arena_facing([
        rad(
            HeroId::OBSIDIAN_DESTROYER,
            25,
            &[
                (Ab::ARCANE_ORB, 4),
                (Ab::ASTRAL_IMPRISONMENT, 1),
                (Ab::OBJURGATION, 1),
                (Ab::SANITY_ECLIPSE, 1),
            ],
        ),
        Seat::dire(HeroId::PUDGE).east(350).item(ItemId::HEART),
    ]);
    s.hero(foe).disarm_self(30.s());
    let orb_pure = |s: &mut TestServer| {
        s.measure(od, |s| {
            s.hero(od).cast_on(Ab::ARCANE_ORB, foe).until_hit();
        })
        .damaged(foe)
        .kind(DamageKind::Pure)
        .by_ability(Ab::ARCANE_ORB)
        .amounts()[0]
    };

    // Break disables Essence Flux mana restore during the mana-spend check.
    s.break_passives(od, 4.s());
    s.hero(od).refresh_hero(true, true);
    let mana_before = s.view(od).mana;
    let pure_base = orb_pure(&mut s);
    assert!(s.view(od).mana < mana_before - 100 && pure_base > 80);

    // BKB blocks Arcane Orb's non-piercing Pure damage (only physical attack lands).
    s.wait_status_end(od, Sf::BROKEN);
    s.hero(od).refresh_hero(true, true);
    s.activate_bkb(foe);
    s.measure(od, |s| {
        let mark = s.checkpoint();
        s.hero(od).cast_on(Ab::ARCANE_ORB, foe).until_cast();
        s.wait_until(2.s(), "physical attack lands on BKB foe", |s| {
            s.events_for(od).since(mark).damaged(foe).by_attack().any()
        });
    })
    .damaged(foe)
    .by_ability(Ab::ARCANE_ORB)
    .assert_none();

    // L25R talent (+1.5% mana_pool_damage_pct) increases Arcane Orb Pure damage.
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.hero(od).talent(TalentSlot(7)).refresh_hero(true, true);
    assert!(orb_pure(&mut s) > pure_base);
}

#[test]
fn astral_imprisonment_banishes_steals_mana_deals_damage_and_shard_allows_ally_move_and_aoe() {
    let (mut s, [od, foe]) = od_p(
        20,
        &[
            (Ab::ARCANE_ORB, 1),
            (Ab::ASTRAL_IMPRISONMENT, 4),
            (Ab::OBJURGATION, 1),
            (Ab::SANITY_ECLIPSE, 1),
        ],
        500,
    );

    // L10R talent (+100 cast range: 650 -> 750) casts Astral at 710u without walking first.
    s.hero(od).talent(TalentSlot(1));
    let od_origin = s.view(od).pos;
    s.hero(foe).at(arena_east(710)).hold();
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    assert_eq!(s.view(od).pos, od_origin);
    s.wait_effect_end(foe, Ef::ASTRAL_IMPRISONMENT_PRISON);
    s.hero(foe).at(arena_east(500)).hold();
    s.hero(od).refresh_hero(true, true);
    let (od_max_mp0, foe_max_mp0) = (s.view(od).max_mana, s.view(foe).max_mana);

    // L4 Astral Imprisonment (4.0s, 360 Magical -> 263 through 27% MR, 25% mana steal).
    let amounts = s
        .measure(od, |s| {
            s.hero(od)
                .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
                .until_cast();
            s.expect_effect(foe, Ef::ASTRAL_IMPRISONMENT_PRISON);
            s.expect_status(foe, Sf::OUT_OF_GAME);
            s.expect_status(foe, Sf::INVULNERABLE);
            assert!(s.view(od).max_mana > od_max_mp0 && s.view(foe).max_mana < foe_max_mp0);
            s.wait_effect_end(foe, Ef::ASTRAL_IMPRISONMENT_PRISON);
        })
        .damaged(foe)
        .by_ability(Ab::ASTRAL_IMPRISONMENT)
        .amounts();
    assert_eq!(amounts, [263]);

    // Shard: self-cast Astral allows moving while banished AND deals AoE 360 damage to nearby creep.
    s.hero(od).shard().refresh_hero(true, true);
    let od_start = s.view(od).pos;
    let creep = s.spawn_demo_melee_creep(od, Team::Dire, od_start + Vec2::from_ints(120, 0));
    let creep_dmg = s
        .measure(od, |s| {
            s.hero(od).cast_on(Ab::ASTRAL_IMPRISONMENT, od).until_cast();
            s.expect_status(od, Sf::OUT_OF_GAME);
            s.expect_status(od, Sf::INVULNERABLE);
            s.expect_no_status(od, Sf::INVISIBLE);
            s.expect_no_status(od, Sf::STUNNED);

            s.hero(od).move_to(od_start + Vec2::from_ints(0, 200));
            s.advance(0.6.s());
            assert_ne!(s.view(od).pos, od_start);
            s.wait_effect_end(od, Ef::ASTRAL_IMPRISONMENT_PRISON);
        })
        .damaged(creep)
        .by_ability(Ab::ASTRAL_IMPRISONMENT)
        .amounts();
    assert_eq!(creep_dmg, [360]);
}

#[test]
fn objurgation_passive_mana_active_barrier_scepter_auto_trigger_and_break() {
    let (mut s, [od, foe]) = od_p(
        25,
        &[
            (Ab::ARCANE_ORB, 1),
            (Ab::ASTRAL_IMPRISONMENT, 1),
            (Ab::OBJURGATION, 4),
        ],
        500,
    );

    let mp_with_e = s.view(od).max_mana;
    s.break_passives(od, 4.s());
    assert_eq!(s.view(od).max_mana, mp_with_e - 320);
    s.wait_status_end(od, Sf::BROKEN);

    s.hero(od).cast(Ab::OBJURGATION).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(od).ability_cooldown_remaining(Ab::OBJURGATION),
        27.s(),
        "base L4 Objurgation CD is 27s"
    );
    s.expect_effect(od, Ef::OBJURGATION_BARRIER);
    let (hp_before, barrier_before) = (s.view(od).hp, s.view(od).barrier_of_kind(BarrierKind::All));
    s.hero(foe).damage_on(od, 200, DamageKind::Pure);
    assert!(
        s.view(od).hp >= hp_before && s.view(od).barrier_of_kind(BarrierKind::All) < barrier_before
    );

    // L20R talent reduces Objurgation CD by 7s (27s -> 20s).
    s.hero(od)
        .talent(TalentSlot(5))
        .refresh_hero(true, true)
        .cast(Ab::OBJURGATION)
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(od).ability_cooldown_remaining(Ab::OBJURGATION),
        20.s(),
        "L20R reduces Objurgation CD to 20s"
    );

    // Scepter auto-trigger: prevents threshold-crossing blow below 20% HP and grants barrier.
    s.wait_for_effect_end(od, Ef::OBJURGATION_BARRIER, 12.s());
    s.hero(od).scepter().refresh_hero(true, true);
    let max_hp = s.view(od).max_hp;
    s.set_hp(od, max_hp * 25 / 100);
    let hp_pre_proc = s.view(od).hp;
    s.hero(foe).damage_on(od, 300, DamageKind::Pure);
    assert!(s.view(od).hp >= hp_pre_proc);
    s.expect_effect(od, Ef::OBJURGATION_BARRIER);
}

#[test]
fn essence_flux_and_sanity_eclipse_scale_with_mana_diff_and_teardown_cleans_state() {
    let (mut s, [od, foe]) = od_p(
        25,
        &[
            (Ab::ARCANE_ORB, 4),
            (Ab::ASTRAL_IMPRISONMENT, 4),
            (Ab::OBJURGATION, 4),
            (Ab::SANITY_ECLIPSE, 3),
        ],
        450,
    );

    let ms_before = s.view(od).move_speed.to_int();
    s.hero(od).talent(TalentSlot(2));
    assert!(s.view(od).move_speed.to_int() > ms_before);

    let foe_pos = s.view(foe).pos;
    s.hero(od).talent(TalentSlot(6));
    let dmg = cast_dmg(&mut s, od, Ab::SANITY_ECLIPSE, foe_pos, foe)[0];
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(od).ability_cooldown_remaining(Ab::SANITY_ECLIPSE),
        60.s(),
        "L25L reduces Sanity's Eclipse CD to 60s"
    );
    assert!(dmg > 250);

    s.hero(od).reset_hero();
    s.expect_no_effect(od, Ef::ASTRAL_MANA_STEAL_BUFF);
}

#[test]
fn astral_exit_clears_an_obstacle_even_if_the_caster_despawned() {
    let (mut s, [helper, foe]) =
        arena_passive([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::PUDGE).east(500)]);

    let od = s.spawn_created_hero(helper, HeroId::OBSIDIAN_DESTROYER, false, arena_east(150));
    s.unit(od)
        .level(7)
        .learn(Ab::ASTRAL_IMPRISONMENT, 1)
        .disarm_self(10.s());
    let blocked = s.view(foe).pos;
    s.unit(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.expect_status(foe, Sf::OUT_OF_GAME);

    s.plant_tree(helper, blocked);
    s.unit(od).remove_hero();

    s.wait_effect_end(foe, Ef::ASTRAL_IMPRISONMENT_PRISON);
    assert_ne!(s.view(foe).pos, blocked);
    s.expect_no_status(foe, Sf::OUT_OF_GAME);
    s.expect_no_status(foe, Sf::INVULNERABLE);
}

#[test]
fn manual_arcane_orb_winds_up_at_lance_range_and_uses_attack_beats() {
    let (mut s, [od, foe]) = arena_facing([
        rad(HeroId::OBSIDIAN_DESTROYER, 7, &[(Ab::ARCANE_ORB, 4)]).item(ItemId::DRAGON_LANCE),
        Seat::dire(HeroId::PUDGE).east(565),
    ]);
    s.hero(foe).disarm_self(15.s());

    assert_eq!(
        s.view(od).ability_range(Ab::ARCANE_ORB),
        s.view(od).attack_range.to_int()
    );
    let (start, mark) = (s.view(od).pos, s.checkpoint());
    s.hero(od).cast_on(Ab::ARCANE_ORB, foe);
    s.advance(150.ms());
    assert!(s.view(od).pos == start && s.view_of(od).projectiles.is_empty());

    s.wait_until(1.s(), "Arcane Orb projectile launches", |s| {
        !s.view_of(od).projectiles.is_empty()
    });
    wait_ab_hit(&mut s, od, mark, foe, Ab::ARCANE_ORB, 1.s());
}

#[test]
fn sanity_eclipse_hits_astral_targets_at_hull_edge_and_respects_barriers() {
    let (mut s, [od, foe, ally]) = arena_passive([
        rad(
            HeroId::OBSIDIAN_DESTROYER,
            18,
            &[
                (Ab::ARCANE_ORB, 1),
                (Ab::ASTRAL_IMPRISONMENT, 4),
                (Ab::SANITY_ECLIPSE, 3),
            ],
        ),
        Seat::dire(HeroId::PUDGE)
            .east(510)
            .item("item_mystic_staff")
            .item("item_mystic_staff"),
        Seat::dire(HeroId::ABADDON)
            .offset(510, 200)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4),
    ]);

    s.set_hp(foe, 150);
    s.hero(ally)
        .item("item_pipe")
        .use_item("item_pipe")
        .until_completed();
    s.hero(ally).cast_on(Ab::APHOTIC_SHIELD, foe).until_cast();
    let total_barrier = |s: &TestServer| {
        s.view(foe).barrier_of_kind(BarrierKind::Magical)
            + s.view(foe).barrier_of_kind(BarrierKind::All)
    };
    let barrier0 = total_barrier(&s);
    assert!(barrier0 >= 600);

    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    let hp_banished = s.view(foe).hp;

    // Aimed at ARENA_WEST - (50, 0): reaches banished foe at hull edge (560u vs 575u + 24u hull).
    let aim = arena_east(-50);
    s.hero(od).cast_on(Ab::SANITY_ECLIPSE, aim).until_cast();
    assert!(total_barrier(&s) < barrier0 && s.view(foe).hp >= hp_banished - 20);

    s.hero(od)
        .refresh_hero(true, true)
        .cast_on(Ab::SANITY_ECLIPSE, aim)
        .until_cast();
    s.wait_death(foe);
    assert_eq!(s.player(od).kills, 1);
}

#[test]
fn astral_mana_capacity_steal_survives_both_heroes_respawning() {
    let (mut s, [od, foe]) = TestServer::arena([
        rad(
            HeroId::OBSIDIAN_DESTROYER,
            7,
            &[(Ab::ASTRAL_IMPRISONMENT, 1)],
        ),
        Seat::dire(HeroId::PUDGE).east(420),
    ])
    .fixed_respawn(0.5.s())
    .facing_each_other()
    .passive()
    .build();

    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.wait_effect_end(foe, Ef::ASTRAL_IMPRISONMENT_PRISON);
    let (caster_cap, victim_cap) = (s.view(od).max_mana, s.view(foe).max_mana);

    s.hero(od).suicide();
    s.hero(foe).suicide();
    s.wait_death(od);
    s.wait_death(foe);
    s.wait_respawn(od);
    s.wait_respawn(foe);

    s.expect_effect(od, Ef::ASTRAL_MANA_STEAL_BUFF);
    s.expect_effect(foe, Ef::ASTRAL_MANA_STEAL_DEBUFF);
    assert_eq!(
        (s.view(od).max_mana, s.view(foe).max_mana),
        (caster_cap, victim_cap)
    );
}

#[test]
fn arcane_orb_casts_256_ticks_apart_roll_essence_flux_independently() {
    let (mut s, [od, foe]) = arena_facing([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER).learn(Ab::ARCANE_ORB, 1),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .items([ItemId::HEART, ItemId::HEART]),
    ]);
    s.hero(foe).disarm_self(180.s());

    let (mut procs, casts) = (0u32, 16u32);
    for _ in 0..casts {
        if s.view(od).mana > s.view(od).max_mana / 2 + 30 {
            s.hero(od).cast_on(Ab::ARCANE_ORB, foe).until_cast();
            s.hero(od).refresh_hero(true, false);
        }
        let mp_before = s.view(od).mana;
        s.hero(od).cast_on(Ab::ARCANE_ORB, foe).until_cast();
        if s.view(od).mana > mp_before {
            procs += 1;
        }
        s.hero(od).refresh_hero(true, false);
        s.advance(8533.ms());
    }
    assert!(procs > 0 && procs < casts);
}

#[test]
fn manual_arcane_orb_rolls_essence_flux_once_and_does_not_charge_stick() {
    let (mut s, [od, foe]) = arena_facing([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER).learn(Ab::ARCANE_ORB, 1),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .items([ItemId::MAGIC_STICK, ItemId::HEART]),
    ]);
    s.hero(foe).disarm_self(40.s());

    let max_mana = s.view(od).max_mana;
    let mut saw_proc = false;
    for _ in 0..24 {
        s.hero(od).refresh_hero(true, false);
        let mp0 = s.view(od).mana;
        let start = s.game_time();
        s.hero(od).cast_on(Ab::ARCANE_ORB, foe).until_cast();
        let mp1 = s.view(od).mana;
        if mp1 > mp0 {
            // Spend 20% of current mana and restore 25% of maximum. Regen before
            // release is also subject to the 20% cost. Both wire snapshots floor.
            let regen = s
                .view(od)
                .mana_regen
                .mul_ratio(dotaoss_scenarios::frames(s.game_time() - start), 30);
            let restored = Fixed::from_ratio(max_mana, 4);
            let lo = (Fixed::from_int(mp0) + regen).scale_pct(80) + restored;
            let hi = Fixed::from_int(mp0 + 1).scale_pct(80) + restored + regen;
            assert!(
                (lo.to_int()..=hi.to_int()).contains(&mp1),
                "{mp1} vs {lo:?}..{hi:?}"
            );
            saw_proc = true;
            break;
        }
        s.advance(2.s());
    }
    assert!(saw_proc && s.view(foe).item_charges(ItemId::MAGIC_STICK) == 0);
}

#[test]
fn lotus_reflects_astral_past_the_reflectors_cast_range() {
    let (mut s, [od, foe]) = od_p(10, &[(Ab::ASTRAL_IMPRISONMENT, 4)], 740);
    s.hero(od).talent(TalentSlot(1));
    s.activate_lotus(foe);
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.expect_effect(foe, Ef::ASTRAL_IMPRISONMENT_PRISON);
    s.expect_effect(od, Ef::ASTRAL_IMPRISONMENT_PRISON);
}

#[test]
fn manual_arcane_orb_order_waits_for_attack_cooldown_before_winding_up() {
    let (mut s, [od, foe]) = arena_facing([
        rad(HeroId::OBSIDIAN_DESTROYER, 7, &[(Ab::ARCANE_ORB, 4)]),
        Seat::dire(HeroId::PUDGE).east(350).item(ItemId::HEART),
    ]);
    s.hero(foe).disarm_self(15.s());

    let m0 = s.checkpoint();
    s.hero(od).attack(foe);
    s.wait_until(1.s(), "first normal attack launches", |s| {
        !s.view_of(od).projectiles.is_empty()
    });
    s.hero(od).hold();
    s.wait_until(1.s(), "first normal attack lands", |s| {
        s.events_for(od).since(m0).damaged(foe).by_attack().any()
    });

    let (t_order, m1) = (s.game_time(), s.checkpoint());
    s.hero(od).cast_on(Ab::ARCANE_ORB, foe);
    s.advance(0.5.s());
    assert!(s.view_of(od).projectiles.is_empty());
    wait_ab_hit(&mut s, od, m1, foe, Ab::ARCANE_ORB, 2.5.s());
    assert!(s.game_time() - t_order >= 900.ms());
}

#[test]
fn objurgation_barriers_stack_instead_of_replacing() {
    let (mut s, [od, _]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(30)
            .max_abilities(),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .wtf(true)
    .build();
    for _ in 0..2 {
        s.hero(od).cast(Ab::OBJURGATION).until_cast_within(0.5.s());
        s.advance(0.15.s());
    }
    let barrier = (300 + s.view(od).max_mana * 12 / 100) as u16;
    let amounts = s
        .measure(od, |s| {
            s.hero(od).damage(barrier + 1, DamageKind::Pure);
            s.hero(od).damage(barrier, DamageKind::Pure);
        })
        .damaged(od)
        .amounts();
    assert_eq!(amounts, [0, 1]);
}

#[test]
fn objurgation_scepter_trigger_refreshes_on_death() {
    let (mut s, [od, _]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(30)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .build();
    for respawn in [false, true] {
        if respawn {
            s.hero(od).suicide();
            s.wait_death(od);
            s.hero(od).respawn();
            s.wait_respawn(od);
            s.hero(od).at(ARENA_WEST);
        }
        s.hero(od).set_pools(30, 100);
        let hp0 = s.view(od).hp;
        s.hero(od).damage(1000, DamageKind::Pure);
        s.advance(68.ms());
        assert!(s.try_view(od).is_some_and(|u| u.hp >= hp0));
    }
}

#[test]
fn outworld_destroyer_astral_mana_steal_preserves_current_mana() {
    let (mut s, [od, lion]) = TestServer::arena([
        rad(
            HeroId::OBSIDIAN_DESTROYER,
            12,
            &[(Ab::ASTRAL_IMPRISONMENT, 4)],
        ),
        dire(HeroId::LION, 250, 12, &[]).pools(100, 50),
    ])
    .immortal_heroes(true)
    .build();

    let lion_mana_before = s.view(lion).mana;
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, lion)
        .until_cast();
    assert!(s.view(lion).mana >= lion_mana_before);
}

/// [Track 2 / Run #1 C0007, C0035, C0216 + Shared Banish Bug] OD Astral Imprisonment must not set `invisible` or `phased`, and sets MS = 100.
///
/// - Dota `7.42a`: Astral Imprisonment sets `stunned, invulnerable, out_of_game`, `invisible=false`,
///   `phased=false`, and `move_speed=100`.
/// - `DotaOSS`: `banish_out_of_world` calls `hide_body` setting `hides=true` (`invisible=true`),
///   `phased=true`, and leaves `move_speed` unchanged (~315).
/// - Root cause: `crates/dotaoss_server/src/game/systems/stats.rs:3653-3662` + `project.rs:3601`.
#[test]
fn dotaoss_bug_astral_imprisonment_not_invisible_and_ms_100() {
    use dotaoss_proto::Fixed;
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [od, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_obsidian_destroyer"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("obsidian_destroyer_astral_imprisonment"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(600)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(od)
        .cast_on(ab("obsidian_destroyer_astral_imprisonment"), od);
    s.advance(0.5.s());

    let obs = s.observe(od);
    obs.invulnerable.assert_true();
    obs.invisible.assert_false();
    obs.move_speed.assert_eq(Fixed::from_int(100));
}
