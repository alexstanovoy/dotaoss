//! Causal, protocol-only E2E tests for Abyssal Underlord.

use dotaoss_core::{DOTA_ID, map_of};
use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Order, StatusFlags, TalentSlot, Target, Team,
    UnitKind,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset, dist_units,
    east, offset,
};

use dotaoss_scenarios::helpers::{ab_hits, duel, fx, pduel, vs_pudge, wait_ab_hits};

fn ul(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::ABYSSAL_UNDERLORD, dx, lvl, skills)
}

#[test]
fn underlord_spawn_stats_and_raid_boss_innate() {
    let (mut s, [u, _]) = ul(500, 1, &[]);
    let v = s.view(u);
    let a = v.attributes;
    assert_eq!(
        (
            a.strength,
            a.agility,
            a.intelligence,
            v.move_speed,
            v.attack_range
        ),
        (fx(25), fx(12), fx(18), fx(290), fx(200))
    );

    // Real TP Scroll triggers Raid Boss (+10% MS -> 319 + Barrier); Break suppresses it.
    let tpos = s.actor_view(s.tower(u, Team::Radiant, 1, 1)).pos;
    s.hero(u)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, tpos)
        .until_effect(u, Ef::RAID_BOSS_BUFF);
    s.expect_effect(u, Ef::RAID_BOSS_BARRIER);
    assert_eq!(s.view(u).move_speed, fx(319));

    s.wait_effect_end(u, Ef::RAID_BOSS_BUFF);
    s.hero(u)
        .at(ARENA_WEST)
        .refresh()
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .break_passives(6.s())
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, tpos);
    s.wait_within(u, tpos, 600);
    s.expect_no_effect(u, Ef::RAID_BOSS_BUFF);
}

#[test]
fn shard_firestorm_waves_and_burn_keep_separate_clocks_through_real_bkb() {
    let (mut s, [u, foe]) = ul(300, 15, &[(Ab::FIRESTORM, 4)]);
    s.hero(u).shard();
    s.activate_bkb(foe);
    s.expect_status(foe, StatusFlags::DEBUFF_IMMUNE);
    let mr_bp = s.view(foe).magic_resist_bp();
    let report = |raw: i32| (raw * (10_000 - mr_bp) + 9_999) / 10_000;
    let (wave, burn) = (report(105), report(s.view(foe).max_hp * 3 / 100));

    // L15L reduces Firestorm CD by 5.0s.
    let (mut sc, [uc, _]) = ul(800, 15, &[(Ab::FIRESTORM, 4)]);
    sc.hero(uc)
        .shard()
        .hold()
        .cast_on(Ab::FIRESTORM, ARENA_WEST)
        .until_cast();
    let cd0 = sc.view(uc).ability_cooldown_remaining(Ab::FIRESTORM);
    sc.hero(uc)
        .talent(TalentSlot(2))
        .refresh_hero(true, true)
        .cast_on(Ab::FIRESTORM, ARENA_WEST)
        .until_cast();
    let cd1 = sc.view(uc).ability_cooldown_remaining(Ab::FIRESTORM);
    assert_eq!(cd0 - cd1, 5.s());

    let m = s.checkpoint();
    s.hero(u).cast_on(Ab::FIRESTORM, u);
    s.advance(2.03.s());
    let imp = ab_hits(&s, u, m, foe, Ab::FIRESTORM);
    assert!(imp.len() == 5 && imp[0] == wave, "{imp:?}");
    assert_eq!(
        (
            imp.iter().filter(|&&d| d == wave).count(),
            imp.iter().filter(|&&d| d == burn).count()
        ),
        (3, 2)
    );
}

#[test]
fn pit_of_malice_repeated_root_bkb_and_talents() {
    let (mut s, [u, foe]) = ul(300, 25, &[(Ab::PIT_OF_MALICE, 4)]);
    s.hero(u).talent(TalentSlot(3)).talent(TalentSlot(7));
    let (fpos, m) = (s.view(foe).pos, s.checkpoint());
    s.hero(u)
        .cast_on(Ab::PIT_OF_MALICE, fpos)
        .until_effect(foe, Ef::PIT_OF_MALICE_ROOT);
    s.expect_effect(foe, Ef::PIT_OF_MALICE_SLOW);
    s.expect_status(foe, StatusFlags::ROOTED);
    assert_eq!(ab_hits(&s, u, m, foe, Ab::PIT_OF_MALICE), [37]);
    s.wait_status_end(foe, StatusFlags::ROOTED);
    s.wait_status(foe, StatusFlags::ROOTED);
}

#[test]
fn atrophy_aura_reduction_death_stacks_break_and_talents() {
    let (mut s, [u, foe]) = ul(300, 1, &[]);
    let dmg0 = s.view(foe).attack_damage_min;
    assert_eq!(dmg0, 70);
    s.hero(u).level(20).learn(Ab::ATROPHY_AURA, 4);
    s.wait_effect(foe, Ef::ATROPHY_AURA_DEBUFF);
    assert!(s.view(foe).attack_damage_min < dmg0);

    let ud0 = s.view(u).attack_damage;
    let creep = s.spawn_demo_melee_creep(u, Team::Dire, arena_east(200));
    s.wait_effect(creep, Ef::ATROPHY_AURA_DEBUFF);
    s.hero(u).destroy(creep);
    s.expect_effect(u, Ef::ATROPHY_AURA_DAMAGE);
    assert_eq!(s.view(u).attack_damage, ud0 + 8);
}

#[test]
fn dark_portal_requires_interaction_and_pits_only_the_far_end() {
    let (mut s, [u, foe]) = ul(500, 25, &[(Ab::PIT_OF_MALICE, 4), (Ab::DARK_PORTAL, 3)]);
    s.hero(u).scepter().talent(TalentSlot(6));
    let (dest, start, m) = (arena_east(2000), s.view(u).pos, s.checkpoint());
    s.hero(u).cast_on(Ab::DARK_PORTAL, dest).until_cast();
    let cd = s.view(u).ability_cooldown_remaining(Ab::DARK_PORTAL);
    assert!(cd > 74.s() && cd <= 75.s());
    s.hero(u).stop();
    let hits = wait_ab_hits(&mut s, u, m, foe, Ab::DARK_PORTAL, 2.s());
    let exp = (160 * (10_000 - s.view(foe).magic_resist_bp()) + 9_999) / 10_000;
    assert_eq!(
        (hits, s.view(u).pos, s.view(u).channel.is_none()),
        (vec![exp], start, true)
    );

    // Interact -> channels -> stop cancels -> re-interact warps & grants Raid Boss.
    let gate = s.require_unit(u, |x| {
        x.team == Team::Radiant && x.kind == UnitKind::TwinGate && dist_units(x.pos, start) < 400
    });
    s.hero(u).order(Order::Move {
        target: Target::Unit(gate.id()),
    });
    s.wait_until(0.5.s(), "channeling portal", |s| {
        s.view(u).channel.is_some()
    });
    s.hero(u).stop();
    assert!(s.view(u).channel.is_none() && s.view(u).pos == start);

    s.hero(u).order(Order::Move {
        target: Target::Unit(gate.id()),
    });
    s.wait_within(u, dest, 200);
    s.expect_effect(u, Ef::RAID_BOSS_BUFF);
    s.expect_effect(u, Ef::RAID_BOSS_BARRIER);
}

#[test]
fn dark_portal_fountain_shortcut_and_death_remove_both_endpoints() {
    let (mut s, [u, _]) = ul(700, 12, &[(Ab::DARK_PORTAL, 1)]);
    s.hero(u).cast(Ab::DARK_PORTAL).until_cast();
    let f = s.map_fountains()[0];
    let portals = s.find_units(u, |x| {
        x.team == Team::Radiant && x.kind == UnitKind::TwinGate
    });
    assert_eq!(portals.len(), 2);
    let far = portals
        .iter()
        .map(|&p| s.actor_view(p).pos)
        .min_by_key(|&p| p.distance_squared(f))
        .unwrap();
    // Diagonal projection truncates each component, then dist_units floors the length.
    assert!((1424..=1425).contains(&dist_units(far, f)));

    s.hero(u).suicide();
    assert_eq!(
        s.find_units(u, |x| x.team == Team::Radiant
            && x.kind == UnitKind::TwinGate)
            .len(),
        2
    );
}

#[test]
fn underlord_reset_hero_clears_zones_portals_and_sourced_modifiers() {
    let skills = [
        (Ab::FIRESTORM, 4),
        (Ab::PIT_OF_MALICE, 4),
        (Ab::ATROPHY_AURA, 4),
        (Ab::DARK_PORTAL, 1),
    ];
    let (mut s, [u, foe]) = ul(300, 12, &skills);
    let fpos = s.view(foe).pos;
    s.hero(u)
        .cast_on(Ab::FIRESTORM, fpos)
        .until_cast()
        .cast_on(Ab::PIT_OF_MALICE, fpos)
        .until_cast()
        .cast_on(Ab::DARK_PORTAL, arena_east(2000))
        .until_cast()
        .reset_hero();
    assert!(s.view_of(u).ground_zones.is_empty());
    assert!(
        s.find_units(u, |x| x.team == Team::Radiant
            && x.kind == UnitKind::TwinGate)
            .is_empty()
    );
    s.expect_no_effect(foe, Ef::FIRESTORM_BURN);
    s.expect_no_effect(foe, Ef::PIT_OF_MALICE_ROOT);
}

#[test]
fn atrophy_counts_each_effective_source_and_ignores_missing_or_dormant_debuffs() {
    let (mut s, [u1, foe, u2]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(25)
            .learn(Ab::ATROPHY_AURA, 4),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .offset(0, 120)
            .level(25)
            .learn(Ab::ATROPHY_AURA, 1),
    ])
    .build();
    let (d1, d2) = (s.view(u1).attack_damage, s.view(u2).attack_damage);
    s.wait_effect(foe, Ef::ATROPHY_AURA_DEBUFF);
    s.activate_bkb(foe);
    s.expect_status(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(u1).destroy(foe);
    assert_eq!(
        (s.view(u1).attack_damage, s.view(u2).attack_damage),
        (d1, d2)
    );

    let creep = s.spawn_demo_melee_creep(u1, Team::Dire, offset(ARENA_WEST, 200, 100));
    s.wait_effect(creep, Ef::ATROPHY_AURA_DEBUFF);
    s.hero(u1).destroy(creep);
    assert_eq!(
        (s.view(u1).attack_damage, s.view(u2).attack_damage),
        (d1 + 8, d2 + 2)
    );
}

#[test]
fn pit_of_malice_dormant_root_resumes_after_avatar() {
    let (mut s, [u, foe]) = ul(400, 15, &[(Ab::PIT_OF_MALICE, 4)]);
    s.activate_bkb(foe);
    let (ms0, fpos, m) = (s.view(foe).move_speed, s.view(foe).pos, s.checkpoint());
    s.hero(u)
        .cast_on(Ab::PIT_OF_MALICE, fpos)
        .until_effect(foe, Ef::PIT_OF_MALICE_ROOT);
    assert_eq!(
        (
            ab_hits(&s, u, m, foe, Ab::PIT_OF_MALICE),
            s.view(foe).move_speed
        ),
        (vec![15], ms0)
    );
    s.expect_no_status(foe, StatusFlags::ROOTED);

    let (mut s2, [u2, f2]) = ul(400, 15, &[(Ab::PIT_OF_MALICE, 4)]);
    s2.hero(f2).spell_immune(850.ms());
    let p2 = s2.view(f2).pos;
    s2.hero(u2)
        .cast_on(Ab::PIT_OF_MALICE, p2)
        .until_effect(f2, Ef::PIT_OF_MALICE_ROOT);
    s2.expect_no_status(f2, StatusFlags::ROOTED);
    s2.wait_status(f2, StatusFlags::ROOTED);
    s2.wait_status_end(f2, StatusFlags::ROOTED);
}

#[test]
fn underlord_invading_force_applies_after_natures_prophet_teleportation() {
    let (mut s, [_, np, _]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD),
        Seat::rad(HeroId::FURION)
            .east(200)
            .level(18)
            .max_abilities(),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .build();
    let dest = arena_offset(-400, 0);
    s.hero(np).cast_on(Ab::TELEPORTATION, dest).until_cast();
    s.wait_within(np, dest, 1);
    s.expect_effect(np, Ef::RAID_BOSS_BARRIER);
}

#[test]
fn underlord_firestorm_burn_does_not_apply_to_roshan() {
    let pit = map_of(DOTA_ID).lairs[0].day;
    let (mut s, [u, _]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .at(east(pit, -200))
            .learn(Ab::FIRESTORM, 1),
        Seat::dire(HeroId::AXE).at(ARENA_WEST),
    ])
    .build();
    let rosh = s.roshan(u).unwrap();
    let rpos = s.actor_view(rosh).pos;
    s.hero(u).cast_on(Ab::FIRESTORM, rpos).until_hit_on(rosh);
    s.expect_no_effect(rosh, Ef::FIRESTORM_BURN);
}

#[test]
fn underlord_shard_firestorm_reduces_burn_duration_and_interval() {
    let (mut s, [u, axe]) = pduel(
        HeroId::ABYSSAL_UNDERLORD,
        HeroId::AXE,
        200,
        1,
        &[(Ab::FIRESTORM, 1)],
    );
    s.hero(u)
        .shard()
        .cast_on(Ab::FIRESTORM, arena_east(200))
        .until_effect(axe, Ef::FIRESTORM_BURN);
    assert_eq!(
        s.view(axe).effect_duration(Ef::FIRESTORM_BURN),
        Some(1.5.s())
    );
}

#[test]
fn underlord_death_keeps_fiends_gate_portals_and_ally_invading_force() {
    let (mut s, [u, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(6)
            .learn(Ab::DARK_PORTAL, 1),
        Seat::rad(HeroId::SVEN).east(80),
        Seat::dire(HeroId::AXE).east(250).passive(),
    ])
    .build();
    s.hero(u)
        .cast_on(Ab::DARK_PORTAL, arena_east(2200))
        .until_cast();
    let gate = s.wait_spawn(u, "Fiend's Gate", |x| {
        x.kind == UnitKind::TwinGate && x.pos.within(ARENA_WEST, fx(350))
    });
    s.hero(sven).order(Order::Move {
        target: Target::Unit(gate.id()),
    });
    s.wait_effect(sven, Ef::RAID_BOSS_BUFF);
    s.hero(axe).destroy(u);
    assert!(s.try_actor_view(gate).is_some());
    s.expect_effect(sven, Ef::RAID_BOSS_BUFF);
}

#[test]
fn underlord_atrophy_aura_grants_hero_damage_when_spirit_bear_dies() {
    let (mut s, [u, ld]) = duel(
        HeroId::ABYSSAL_UNDERLORD,
        HeroId::LONE_DRUID,
        250,
        10,
        &[(Ab::ATROPHY_AURA, 1)],
    );
    s.hero(ld)
        .disarm_self(10.s())
        .cast(Ab::SPIRIT_BEAR)
        .until_cast();
    let bear = s.wait_spawn(u, "Spirit Bear", |x| x.kind == UnitKind::CreepHero);
    s.wait_effect(bear, Ef::ATROPHY_AURA_DEBUFF);
    let d0 = s.view(u).attack_damage;
    s.hero(u).destroy(bear);
    s.expect_effect(u, Ef::ATROPHY_AURA_DAMAGE);
    assert_eq!(s.view(u).attack_damage - d0, 30);
}

#[test]
fn abyssal_underlord_death_does_not_destroy_active_firestorm_or_pit() {
    let (mut s, [u, axe]) = pduel(HeroId::ABYSSAL_UNDERLORD, HeroId::AXE, 250, 13, &[]);
    s.hero(u).max_abilities();
    s.hero(axe).level(13).max_abilities();
    let (apos, m1) = (s.view(axe).pos, s.checkpoint());
    s.hero(u).cast_on(Ab::FIRESTORM, apos).until_damage_on(axe);
    let w1: Vec<_> = ab_hits(&s, axe, m1, axe, Ab::FIRESTORM)
        .into_iter()
        .filter(|&a| a > 50)
        .collect();
    assert_eq!(w1, [74]);

    let m2 = s.checkpoint();
    s.hero(u).suicide();
    s.advance(2.5.s());
    let w2: Vec<_> = ab_hits(&s, axe, m2, axe, Ab::FIRESTORM)
        .into_iter()
        .filter(|&a| a > 50)
        .collect();
    assert_eq!(w2, [74; 2]);
}
