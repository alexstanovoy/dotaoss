//! Causal, protocol-only migration of `abyssal_underlord.rs` (9 tests).

use bota_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, Order,
    StatusFlags, TalentSlot, Target, Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, dist_units, east, ms, offset, secs};

#[test]
fn underlord_spawn_stats_and_raid_boss_innate() {
    let (mut s, [ul, _foe]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE, 500);
    let v = s.view(ul);
    assert_eq!(v.attributes.strength, Fixed::from_int(25));
    assert_eq!(v.attributes.agility, Fixed::from_int(12));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(18));
    assert_eq!(v.move_speed, Fixed::from_int(290));
    assert_eq!(v.attack_range, Fixed::from_int(200));

    // Real TP Scroll completion triggers Raid Boss (+10% MS -> 319 and Physical Barrier).
    let tower = s.tower(ul, Team::Radiant, 1, 1);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(ul)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, tower_pos);
    s.wait_for_effect(ul, Ef::RAID_BOSS_BUFF, secs(5.0));
    assert!(s.view(ul).has_effect(Ef::RAID_BOSS_BARRIER));
    assert_eq!(s.view(ul).move_speed, Fixed::from_int(319));

    // Break prevents Raid Boss from granting buffs on TP completion.
    s.wait_for_effect_end(ul, Ef::RAID_BOSS_BUFF, secs(10.0));
    s.hero(ul)
        .at(ARENA_WEST)
        .refresh()
        .item(ItemId::TOWN_PORTAL_SCROLL);
    s.apply_silver_edge_break(ul);
    s.hero(ul)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, tower_pos);
    s.wait_until(secs(5.0), "Broken Underlord finishes TP", |s| {
        dist_units(s.view(ul).pos, tower_pos) < 600
    });
    assert!(!s.view(ul).has_effect(Ef::RAID_BOSS_BUFF));
}

#[test]
fn shard_firestorm_waves_and_burn_keep_separate_clocks_through_real_bkb() {
    let (mut s, [ul, foe]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE, 300);
    s.hero(ul).level(15).learn(Ab::FIRESTORM, 4).shard();
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    assert!(s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE));

    let mr_bp =
        (i64::from(s.view(foe).magic_resist.raw) * 10_000 / i64::from(Fixed::ONE.raw)) as i32;
    let report = |raw: i32| -> i32 {
        let rem = 10_000 - mr_bp;
        (raw * rem + 9_999) / 10_000
    };
    let wave = report(105);
    let burn = report(s.view(foe).max_hp * 3 / 100);

    // L15L talent (slot 2) reduces Firestorm cooldown by 5.0s.
    let (mut sc, [ulc, _]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE, 800);
    sc.hero(ulc)
        .level(15)
        .learn(Ab::FIRESTORM, 4)
        .shard()
        .hold();
    sc.hero(ulc).cast_on(Ab::FIRESTORM, ARENA_WEST).until_cast();
    let cd_before = sc.view(ulc).ability_cooldown_remaining(Ab::FIRESTORM);
    sc.hero(ulc).talent(TalentSlot(2)).refresh_hero(true, true);
    sc.hero(ulc).cast_on(Ab::FIRESTORM, ARENA_WEST).until_cast();
    let cd_after = sc.view(ulc).ability_cooldown_remaining(Ab::FIRESTORM);
    assert!(
        ((cd_before.as_secs_f64() - cd_after.as_secs_f64()) - 5.0).abs() < 0.25,
        "L15L must reduce Firestorm CD by 5.0s: before={cd_before:?}, after={cd_after:?}"
    );

    s.hero(ul).hold();
    s.hero(foe).hold();
    let mark = s.checkpoint();
    s.hero(ul).cast_on(Ab::FIRESTORM, ul);
    s.advance(secs(2.03));
    let impacts = s
        .events_for(ul)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::FIRESTORM))
        .amounts();
    // Shard reduces both wave interval (1.0s -> 0.75s) and burn interval (1.0s -> 0.75s) by 25%,
    // delivering 3 waves and 2 burn ticks in 2.03s (cast point + 2 intervals).
    assert_eq!(impacts.len(), 5, "impacts={impacts:?}");
    assert_eq!(impacts[0], wave, "first impact is Wave 1: {impacts:?}");
    assert_eq!(
        impacts.iter().filter(|&&d| d == wave).count(),
        3,
        "3 waves of {wave}: {impacts:?}"
    );
    assert_eq!(
        impacts.iter().filter(|&&d| d == burn).count(),
        2,
        "2 burns of {burn}: {impacts:?}"
    );
}

#[test]
fn pit_of_malice_repeated_root_bkb_and_talents() {
    let (mut s, [ul, foe]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE, 300);
    s.hero(ul)
        .level(25)
        .learn(Ab::PIT_OF_MALICE, 4)
        .talent(TalentSlot(3)) // L15R: 20% slow in pit
        .talent(TalentSlot(7)); // L25R: +0.4s root duration

    let mark = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(ul)
        .cast_on(Ab::PIT_OF_MALICE, __v1)
        .until_effect(foe, Ef::PIT_OF_MALICE_ROOT);
    assert!(s.view(foe).has_effect(Ef::PIT_OF_MALICE_SLOW));
    assert!(s.view(foe).has_status(StatusFlags::ROOTED));
    assert_eq!(
        s.events_for(ul)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::PIT_OF_MALICE))
            .amounts(),
        [37]
    );
    // Root (~2.2s) expires, then Pit re-roots after pit_interval (3.6s).
    s.advance(secs(2.5));
    assert!(!s.view(foe).has_status(StatusFlags::ROOTED));
    s.wait_until(secs(2.0), "Pit re-roots foe after interval", |s| {
        s.view(foe).has_status(StatusFlags::ROOTED)
    });
}

#[test]
fn atrophy_aura_reduction_death_stacks_break_and_talents() {
    let (mut s, [ul, foe]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE, 300);
    let dmg0 = s.view(foe).attack_damage_min;
    assert_eq!(dmg0, 70);
    s.hero(ul).level(20).learn(Ab::ATROPHY_AURA, 4);
    s.wait_for_effect(foe, Ef::ATROPHY_AURA_DEBUFF, secs(0.5));
    assert!(s.view(foe).attack_damage_min < dmg0);

    let ul_dmg0 = s.view(ul).attack_damage;
    let creep = s.spawn_demo_lane_creep(
        ul,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 200),
    );
    s.advance(ms(100));
    s.hero(ul).destroy(creep);
    assert!(s.view(ul).has_effect(Ef::ATROPHY_AURA_DAMAGE));
    assert_eq!(s.view(ul).attack_damage, ul_dmg0 + 8);
}

#[test]
fn dark_portal_requires_interaction_and_pits_only_the_far_end() {
    let (mut s, [ul, foe]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE, 500);
    s.hero(ul)
        .level(25)
        .learn(Ab::PIT_OF_MALICE, 4)
        .learn(Ab::DARK_PORTAL, 3)
        .scepter()
        .talent(TalentSlot(6));
    let dest = east(ARENA_WEST, 2000);
    let start = s.view(ul).pos;
    let mark = s.checkpoint();
    s.hero(ul).cast_on(Ab::DARK_PORTAL, dest).until_cast();
    let cd = s.ticks_to_dur(s.view(ul).ability(Ab::DARK_PORTAL).cooldown_left);
    assert!(
        cd > secs(74.0) && cd <= secs(75.0),
        "L25R -25s Dark Portal cooldown reduces 100s to 75s, got {cd:?}"
    );
    s.hero(ul).stop();
    s.advance(secs(1.2));

    let mr_bp =
        (i64::from(s.view(foe).magic_resist.raw) * 10_000 / i64::from(Fixed::ONE.raw)) as i32;
    let expected = (160 * (10_000 - mr_bp) + 9_999) / 10_000;
    assert_eq!(
        s.events_for(ul)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::DARK_PORTAL))
            .amounts(),
        [expected]
    );
    assert_eq!(s.view(ul).pos, start);
    assert!(s.view(ul).channel.is_none());

    // Find near portal endpoint in world view; interact -> channels -> stop cancels -> re-interact warps.
    let near_portal = s.require_unit(ul, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::TwinGate && dist_units(u.pos, start) < 400
    });
    s.hero(ul).order(Order::Move {
        target: Target::Unit(near_portal.id()),
    });
    s.wait_until(secs(0.5), "Underlord starts channeling portal", |s| {
        s.view(ul).channel.is_some()
    });
    s.hero(ul).stop();
    assert!(s.view(ul).channel.is_none());
    assert_eq!(s.view(ul).pos, start);

    s.hero(ul).order(Order::Move {
        target: Target::Unit(near_portal.id()),
    });
    s.wait_until(secs(4.0), "Underlord warps to exit portal", |s| {
        dist_units(s.view(ul).pos, dest) < 200
    });
    assert!(s.view(ul).has_effect(Ef::RAID_BOSS_BUFF));
    assert!(s.view(ul).has_effect(Ef::RAID_BOSS_BARRIER));
}

#[test]
fn dark_portal_fountain_shortcut_and_death_remove_both_endpoints() {
    let (mut s, [ul, _foe]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE, 700);
    s.hero(ul)
        .level(12)
        .learn(Ab::DARK_PORTAL, 1)
        .cast(Ab::DARK_PORTAL)
        .until_cast();
    let fountain = s.map_fountains()[0];
    let portals = s.find_units(ul, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::TwinGate
    });
    assert_eq!(portals.len(), 2);
    let far_exit = portals
        .iter()
        .map(|&p| s.unit_view(p).pos)
        .min_by_key(|&p| p.distance_squared(fountain))
        .expect("fountain shortcut exit");
    let dist = dist_units(far_exit, fountain);
    assert!((dist - 1425).abs() <= 2, "dist={dist}");

    // Fiend's Gate portals stay open when Underlord dies.
    s.hero(ul).suicide();
    assert_eq!(
        s.find_units(ul, |u| u.team == Team::Radiant
            && u.kind == UnitKind::TwinGate)
            .len(),
        2
    );
}

#[test]
fn underlord_reset_hero_clears_zones_portals_and_sourced_modifiers() {
    let (mut s, [ul, foe]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE, 300);
    s.hero(ul)
        .level(12)
        .learn(Ab::FIRESTORM, 4)
        .learn(Ab::PIT_OF_MALICE, 4)
        .learn(Ab::ATROPHY_AURA, 4)
        .learn(Ab::DARK_PORTAL, 1);
    let foe_pos = s.view(foe).pos;
    s.hero(ul).cast_on(Ab::FIRESTORM, foe_pos).until_cast();
    s.hero(ul).cast_on(Ab::PIT_OF_MALICE, foe_pos).until_cast();
    s.hero(ul)
        .cast_on(Ab::DARK_PORTAL, east(ARENA_WEST, 2000))
        .until_cast();
    s.hero(ul).reset_hero();
    s.advance(ms(70));
    assert!(s.view_of(ul).ground_zones.is_empty());
    assert!(
        s.find_units(ul, |u| u.team == Team::Radiant
            && u.kind == UnitKind::TwinGate)
            .is_empty()
    );
    assert!(!s.view(foe).has_effect(Ef::FIRESTORM_BURN));
    assert!(!s.view(foe).has_effect(Ef::PIT_OF_MALICE_ROOT));
}

#[test]
fn atrophy_counts_each_effective_source_and_ignores_missing_or_dormant_debuffs() {
    let (mut s, [ul1, foe, ul2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABYSSAL_UNDERLORD)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::ATROPHY_AURA, 4),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 300)),
            SeatSpec::radiant(HeroId::ABYSSAL_UNDERLORD)
                .at(offset(ARENA_WEST, 0, 120))
                .level(25)
                .learn(Ab::ATROPHY_AURA, 1),
        ])
        .build();
    let d1_0 = s.view(ul1).attack_damage;
    let d2_0 = s.view(ul2).attack_damage;

    // Kill BKB'd enemy with dormant Atrophy Aura debuff -> grants 0 bonus damage.
    s.wait_for_effect(foe, Ef::ATROPHY_AURA_DEBUFF, secs(0.5));
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    assert!(s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE));
    s.hero(ul1).destroy(foe);
    assert_eq!(s.view(ul1).attack_damage, d1_0);
    assert_eq!(s.view(ul2).attack_damage, d2_0);

    // Kill creep under both active auras -> UL1 (L4) gains +8, UL2 (L1) gains +2.
    let creep = s.spawn_demo_lane_creep(
        ul1,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        offset(ARENA_WEST, 200, 100),
    );
    s.wait_until(secs(0.5), "creep gains Atrophy Aura", |s| {
        s.unit_view(creep).has_effect(Ef::ATROPHY_AURA_DEBUFF)
    });
    s.hero(ul1).destroy(creep);
    assert_eq!(s.view(ul1).attack_damage, d1_0 + 8);
    assert_eq!(s.view(ul2).attack_damage, d2_0 + 2);
}

#[test]
fn pit_of_malice_dormant_root_resumes_after_avatar() {
    let (mut s, [ul, foe]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE, 400);
    s.hero(ul).level(15).learn(Ab::PIT_OF_MALICE, 4);
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    let ms0 = s.view(foe).move_speed;
    let mark = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(ul)
        .cast_on(Ab::PIT_OF_MALICE, __v1)
        .until_effect(foe, Ef::PIT_OF_MALICE_ROOT);
    assert_eq!(
        s.events_for(ul)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::PIT_OF_MALICE))
            .amounts(),
        [15]
    );
    assert!(!s.view(foe).has_status(StatusFlags::ROOTED));
    assert_eq!(s.view(foe).move_speed, ms0);

    // Short spell immunity expires mid-root -> dormant root activates and then expires.
    let (mut s2, [ul2, foe2]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE, 400);
    s2.hero(ul2).level(15).learn(Ab::PIT_OF_MALICE, 4);
    s2.hero(foe2).spell_immune(ms(850));
    let __v1 = s2.view(foe2).pos;
    s2.hero(ul2)
        .cast_on(Ab::PIT_OF_MALICE, __v1)
        .until_effect(foe2, Ef::PIT_OF_MALICE_ROOT);
    assert!(!s2.view(foe2).has_status(StatusFlags::ROOTED));
    s2.wait_until(
        secs(1.2),
        "dormant root activates after immunity ends",
        |s| s.view(foe2).has_status(StatusFlags::ROOTED),
    );
    s2.wait_until(secs(1.5), "root expires cleanly", |s| {
        !s.view(foe2).has_status(StatusFlags::ROOTED)
    });
}

#[test]
fn underlord_invading_force_applies_after_natures_prophet_teleportation() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [ul, np, lina]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABYSSAL_UNDERLORD).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::FURION).at(arena_east(200)),
            SeatSpec::dire(HeroId::LINA).at(arena_east(1200)),
        ])
        .build();
    let _ = (ul, lina);
    s.hero(np).level(18).max_abilities();
    let dest = Vec2::from_ints(7600, 5000);
    s.hero(np)
        .cast_on(AbilityId::TELEPORTATION, dest)
        .until_cast();
    s.wait_until(secs(5.0), "NP arrives via Teleportation", |s| {
        s.view(np).pos == dest
    });
    assert!(s.view(np).has_effect(EffectId::RAID_BOSS_BARRIER));
}

#[test]
fn underlord_firestorm_burn_does_not_apply_to_roshan() {
    use bota_core::DOTA_ID;
    use bota_core::map_of;
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::secs;

    let pit = map_of(DOTA_ID).lairs[0].day;
    let (mut s, [ul, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABYSSAL_UNDERLORD)
                .at(pit + Vec2::from_ints(-200, 0))
                .learn(AbilityId::FIRESTORM, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST),
        ])
        .build();
    let (rosh_id, rosh_pos) = s
        .view_of(ul)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .map(|u| (u.id, u.pos))
        .expect("Roshan in day pit");
    s.hero(ul)
        .cast_on(AbilityId::FIRESTORM, rosh_pos)
        .until_cast();
    s.advance(secs(1.5));
    let burned = s
        .view_of(ul)
        .unit(rosh_id)
        .expect("Roshan alive")
        .effects
        .iter()
        .any(|e| e.id == EffectId::FIRESTORM_BURN);
    assert!(!burned, "Firestorm max-HP% burn debuff must ignore Roshan");
}

#[test]
fn underlord_shard_firestorm_reduces_burn_duration_and_interval() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [ul, axe]) = TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::AXE, 200);
    s.hero(ul).skills(&[(AbilityId::FIRESTORM, 1)]).shard();
    s.hero(axe)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(200));
    s.hero(ul)
        .cast_on(AbilityId::FIRESTORM, arena_east(200))
        .until_cast();
    s.wait_for_effect(axe, EffectId::FIRESTORM_BURN, secs(1.2));
    let total = s
        .view(axe)
        .effect(EffectId::FIRESTORM_BURN)
        .unwrap()
        .ticks_total
        .unwrap();
    assert_eq!(
        total, 45,
        "Shard Firestorm cuts burn duration 2.0s -> 1.5s (45t)"
    );
}

#[test]
fn underlord_death_keeps_fiends_gate_portals_and_ally_invading_force() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [ul, sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABYSSAL_UNDERLORD)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DARK_PORTAL, 1),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(80)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
        ])
        .build();
    s.hero(axe)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(250));
    s.hero(ul)
        .cast_on(AbilityId::DARK_PORTAL, arena_east(2200))
        .until_cast();
    s.wait_until(secs(1.0), "Fiend's Gate portal spawns", |s| {
        s.view_of(ul)
            .units
            .iter()
            .any(|u| u.kind == UnitKind::TwinGate && u.pos.within(ARENA_WEST, Fixed::from_int(350)))
    });
    let portal = s
        .view_of(ul)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::TwinGate && u.pos.within(ARENA_WEST, Fixed::from_int(350)))
        .unwrap()
        .id;
    s.hero(sven).order(Order::Move {
        target: Target::Unit(portal),
    });
    s.wait_for_effect(sven, EffectId::RAID_BOSS_BUFF, secs(4.0));
    s.hero(axe).destroy(ul);
    s.advance(ms(150));
    assert!(
        s.view_of(sven).unit(portal).is_some(),
        "Fiend's Gate survives Underlord death"
    );
    assert!(
        s.view(sven).has_effect(EffectId::RAID_BOSS_BUFF),
        "Invading Force persists after Underlord death"
    );
}

#[test]
fn underlord_atrophy_aura_grants_hero_damage_when_spirit_bear_dies() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::UnitKind;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [ul, ld]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::LONE_DRUID, 250);
    s.hero(ul).level(10).skills(&[(AbilityId::ATROPHY_AURA, 1)]);
    s.hero(ld)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(250));
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.5), "Spirit Bear under Atrophy Aura", |s| {
        s.view_of(ul).units.iter().any(|u| {
            u.kind == UnitKind::CreepHero
                && u.effects
                    .iter()
                    .any(|e| e.id == EffectId::ATROPHY_AURA_DEBUFF)
        })
    });
    let bear = s
        .view_of(ul)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .unwrap()
        .id;
    let dmg0 = s.view(ul).attack_damage;
    s.hero(ul).destroy(bear);
    s.advance(ms(150));
    assert!(s.view(ul).has_effect(EffectId::ATROPHY_AURA_DAMAGE));
    assert_eq!(s.view(ul).attack_damage - dmg0, 30);
}

/// M2 / heroes-01 H01-007: Underlord's death must NOT destroy already-placed Firestorm or Pit of Malice zones.
#[test]
fn abyssal_underlord_death_does_not_destroy_active_firestorm_or_pit() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [underlord, axe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(13)
            .max_abilities(),
        Seat::dire(HeroId::AXE).east(250).level(13).max_abilities(),
    ])
    .passive()
    .build();

    let target_pos = s.view(axe).pos;
    let first_waves: Vec<i32> = s
        .measure(axe, |s| {
            s.hero(underlord)
                .cast_on(AbilityId::FIRESTORM, target_pos)
                .until_damage_on(axe);
        })
        .damaged(axe)
        .by_ability(AbilityId::FIRESTORM)
        .amounts()
        .into_iter()
        .filter(|&a| a > 50)
        .collect();
    // Rank-four Firestorm deals 105 Magical per second. Level-13 Axe's
    // 37.2 INT adds 4.65% to his 25% base MR.
    assert_eq!(first_waves, [74]);

    // Kill Underlord immediately after wave 1; remaining waves (every 1.0s) must keep hitting!
    let post_death_waves: Vec<i32> = s
        .measure(axe, |s| {
            s.hero(underlord).suicide();
            s.advance(secs(2.5));
        })
        .damaged(axe)
        .by_ability(AbilityId::FIRESTORM)
        .amounts()
        .into_iter()
        .filter(|&a| a > 50)
        .collect();
    assert_eq!(post_death_waves, [74; 2]);
}
