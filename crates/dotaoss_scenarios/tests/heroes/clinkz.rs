//! End-to-end causal tests for Clinkz.

use dotaoss_core::{DOTA_ID, NeutralKind};
use dotaoss_proto::{
    AbilityId as Ab, DraftedKit, EffectId as Ef, EntityId, Fixed, HeroId, ItemId, RejectReason,
    SlotId, TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle, arena_east,
    arena_offset, dist_units, east, offset,
};

use dotaoss_scenarios::helpers::{duel, fx, land_attack, vs_pudge};

fn clk(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::CLINKZ, dx, lvl, skills)
}

fn skeleton_archers(s: &TestServer, owner: SeatHandle) -> Vec<UnitHandle> {
    let team = s.view(owner).team;
    s.view_of(owner)
        .units()
        .filter(|u| u.kind == UnitKind::WardCombat && u.team == team)
        .map(|u| s.unit_handle(owner, u.id))
        .collect()
}

fn camp_neutral_id(s: &TestServer, v: SeatHandle, kind: NeutralKind, near: Vec2) -> EntityId {
    s.view_of(v)
        .units
        .iter()
        .filter(|u| u.neutral_creep == Some(kind.id()))
        .min_by_key(|u| u.pos.distance_squared(near))
        .unwrap()
        .id
}

#[test]
fn clinkz_spawn_stats_and_infernal_shred_innate() {
    let (mut s, [c, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::CLINKZ).held(),
        Seat::dire(HeroId::PUDGE).east(400).held(),
        Seat::dire(HeroId::SVEN).east(1200).held(),
    ])
    .build();
    let v = s.view(c);
    let a = v.attributes;
    assert_eq!(
        (
            a.strength,
            a.agility,
            a.intelligence,
            v.move_speed,
            v.ability_level(Ab::INFERNAL_SHRED)
        ),
        (fx(18), fx(25), fx(21), fx(285), Some(1))
    );

    let m = s.checkpoint();
    s.hero(c).attack(foe);
    s.wait_until(3.s(), "2 attacks land", |s| {
        s.events_for(c)
            .since(m)
            .damaged(foe)
            .by_source_seat(c)
            .by_attack()
            .count()
            >= 2
    });
    s.hero(c).hold();
    let n = s
        .events_for(c)
        .since(m)
        .damaged(foe)
        .by_source_seat(c)
        .by_attack()
        .count() as u32;
    s.expect_effect(foe, Ef::CLINKZ_INFERNAL_SHRED);
    assert_eq!(
        s.view(foe).effect_stacks(Ef::CLINKZ_INFERNAL_SHRED),
        Some((3 * n).min(20))
    );

    s.apply_silver_edge_break(c);
    s.hero(foe2).at(arena_east(350)).hold();
    s.hero(c).attack(foe2).until_hit_on(foe2);
    s.expect_no_effect(foe2, Ef::CLINKZ_INFERNAL_SHRED);
}

#[test]
fn strafe_grants_attack_speed_range_and_talents() {
    let (mut s, [c, _]) = clk(400, 25, &[(Ab::STRAFE, 4)]);
    let (as0, r0) = (s.view(c).attack_speed, s.view(c).attack_range);
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.expect_effect(c, Ef::CLINKZ_STRAFE);
    assert_eq!(
        (s.view(c).attack_speed - as0, s.view(c).attack_range - r0),
        (240, fx(200))
    );

    s.hero(c)
        .talent(TalentSlot(5))
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    s.wait_effect_end(c, Ef::CLINKZ_STRAFE);
    s.hero(c).cast(Ab::STRAFE).until_cast();
    assert_eq!(s.view(c).attack_speed - as0, 280);
    let cd = s.view(c).ability_cooldown_remaining(Ab::STRAFE);
    assert!(cd > 5.5.s() && cd <= 6.s());
}

#[test]
fn searing_arrows_manual_orb_and_autocast_deal_bonus_damage() {
    for autocast in [false, true] {
        let (mut s, [c, foe]) = clk(450, 7, &[(Ab::SEARING_ARROWS, 4)]);
        let plain = land_attack(&mut s, c, foe);
        s.advance(1.2.s());
        let mp0 = s.view(c).mana;
        let orb = if autocast {
            s.hero(c).toggle_auto(Ab::SEARING_ARROWS);
            land_attack(&mut s, c, foe)
        } else {
            let m = s.checkpoint();
            s.hero(c).cast_on(Ab::SEARING_ARROWS, foe);
            s.wait_until(2.s(), "Searing Arrow lands", |s| {
                s.events_for(c)
                    .since(m)
                    .damaged(foe)
                    .by_source_seat(c)
                    .by_attack()
                    .any()
            });
            s.hero(c).hold();
            s.events_for(c)
                .since(m)
                .damaged(foe)
                .by_source_seat(c)
                .by_attack()
                .amounts()[0]
        };
        assert!(
            orb >= plain + 45 && s.view(c).mana < mp0 - 5,
            "auto={autocast}: {plain} -> {orb}"
        );
    }
}

#[test]
fn death_pact_consumes_creep_grants_hp_uses_charges_validates_level_and_keeps_hp_on_expiry() {
    let (mut s, [c, _]) = clk(600, 15, &[(Ab::DEATH_PACT, 4)]);
    s.hero(c).talent(TalentSlot(2));
    let creep = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(200));
    let max0 = s.view(c).max_hp;
    s.hero(c).cast_on(Ab::DEATH_PACT, creep).until_cast();
    assert!(
        s.try_unit_view(creep).is_none()
            && s.view(c).max_hp - max0 == 700
            && s.view(c).ability_ready(Ab::DEATH_PACT)
    );
    s.expect_effect(c, Ef::CLINKZ_DEATH_PACT);

    let (mut s2, [c2, _]) = clk(1000, 7, &[(Ab::DEATH_PACT, 1)]);
    let allied = s2.spawn_demo_melee_creep(c2, Team::Radiant, arena_east(300));
    let khan = s2.spawn_demo_neutral_at(c2, NeutralKind::CentaurKhan, arena_east(350));
    let valid = s2.spawn_demo_melee_creep(c2, Team::Dire, arena_east(250));
    s2.hero(c2)
        .try_cast_on(Ab::DEATH_PACT, allied)
        .expect_rejected(RejectReason::WrongTargetKind);
    s2.hero(c2)
        .try_cast_on(Ab::DEATH_PACT, khan)
        .expect_rejected(RejectReason::WrongTargetKind);

    s2.set_hp(c2, 100);
    let m0 = s2.view(c2).max_hp;
    s2.hero(c2).cast_on(Ab::DEATH_PACT, valid).until_cast();
    assert!(s2.view(c2).max_hp == m0 + 175 && s2.view(c2).hp >= 270);
}

#[test]
fn skeleton_walk_invis_break_spawns_archers_burning_barrage_army_and_expiry() {
    let (mut s, [c, foe]) = clk(
        900,
        18,
        &[
            (Ab::STRAFE, 4),
            (Ab::SEARING_ARROWS, 4),
            (Ab::SKELETON_WALK, 3),
        ],
    );
    s.hero(c).shard().scepter();
    s.hero(foe).item(ItemId::HEART);
    assert_eq!(s.view(c).move_speed, fx(285));
    s.hero(c).cast(Ab::SKELETON_WALK).until_cast().hold();
    s.expect_effect(c, Ef::CLINKZ_WIND_WALK);
    s.wait_until(1.s(), "Skeleton Walk invis", |s| s.view(c).is_invisible());
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(s.view(c).move_speed, Fixed::from_ratio(41325, 100), "SW MS");

    // Attack breaks invis and spawns 4 archers; Shard Burning Barrage damages foe.
    s.hero(foe).at(arena_east(400)).hold();
    s.hero(c).attack(foe);
    s.wait_effect_end(c, Ef::CLINKZ_WIND_WALK);
    assert_eq!(skeleton_archers(&s, c).len(), 4);

    let (fpos, m1) = (s.view(foe).pos, s.checkpoint());
    s.hero(c).cast_on(Ab::BURNING_BARRAGE, fpos).until_cast();
    s.wait_until(3.s(), "Burning Barrage damages foe", |s| {
        s.events_for(c).since(m1).damaged(foe).any()
    });

    // Scepter Burning Army vector cast spawns 6 more archers ending 900u along vector.
    let ids0: Vec<_> = skeleton_archers(&s, c)
        .into_iter()
        .map(|h| h.id())
        .collect();
    s.hero(c)
        .cast_vector(Ab::BURNING_ARMY, fpos, offset(fpos, 300, 0))
        .until_cast();
    s.wait_until(2.s(), "10 archers total", |s| {
        skeleton_archers(s, c).len() == 10
    });
    assert!(
        skeleton_archers(&s, c)
            .into_iter()
            .filter(|h| !ids0.contains(&h.id()))
            .any(|a| dist_units(s.unit_view(a).pos, offset(fpos, 900, 0)) <= 10)
    );
    s.hero(c).reset_hero();
    assert!(skeleton_archers(&s, c).is_empty());

    // Natural expiry with Strafe active spawns archers inheriting Strafe & attack range.
    let (mut s2, [c2, _]) = clk(1500, 18, &[(Ab::STRAFE, 4), (Ab::SKELETON_WALK, 1)]);
    s2.hero(c2).cast(Ab::SKELETON_WALK).until_cast();
    s2.wait_until(1.s(), "invis", |s| s.view(c2).is_invisible());
    s2.advance(32.s());
    s2.hero(c2).cast(Ab::STRAFE).until_cast();
    assert!(s2.view(c2).is_invisible());
    let range = s2.view(c2).attack_range;
    s2.wait_effect_end(c2, Ef::CLINKZ_WIND_WALK);
    let arch = skeleton_archers(&s2, c2);
    assert!(!arch.is_empty());
    for a in arch {
        assert!(
            s2.unit_view(a).has_effect(Ef::CLINKZ_STRAFE) && s2.unit_view(a).attack_range == range
        );
    }
}

#[test]
fn clinkz_abilities_work_on_non_clinkz_body_in_ability_draft() {
    let (mut s, [sven, _]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::new(
                SlotId(0),
                vec![
                    Ab::STRAFE,
                    Ab::SEARING_ARROWS,
                    Ab::DEATH_PACT,
                    Ab::SKELETON_WALK,
                ],
            ),
            DraftedKit::new(
                SlotId(1),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .shard()
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(1500)),
        ])
        .build();
    assert_eq!(
        (
            s.view(sven).ability_level(Ab::BURNING_BARRAGE),
            s.view(sven).ability_level(Ab::BURNING_ARMY)
        ),
        (Some(1), Some(1))
    );
    let as0 = s.view(sven).attack_speed;
    s.hero(sven)
        .hold()
        .cast(Ab::SKELETON_WALK)
        .until_cast()
        .hold()
        .cast(Ab::STRAFE)
        .until_cast()
        .hold();
    s.expect_effect(sven, Ef::CLINKZ_STRAFE);
    assert_eq!(s.view(sven).attack_speed - as0, 240);
    s.wait_until(1.s(), "drafted SW invis", |s| s.view(sven).is_invisible());
}

#[test]
fn infernal_shred_reduces_armor_only_for_its_source_even_during_break() {
    let (mut s, [c, foe, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::CLINKZ)
            .item("item_relic")
            .item("item_hyperstone")
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item("item_platemail")
            .item("item_platemail")
            .item(ItemId::HEART)
            .held(),
        Seat::rad(HeroId::SVEN)
            .at(arena_offset(250, 0))
            .item("item_relic")
            .held(),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .build();
    let ally0 = land_attack(&mut s, ally, foe);
    let m = s.checkpoint();
    s.hero(c).attack(foe);
    s.wait_until(8.s(), ">=15 Shred stacks", |s| {
        s.view(foe).effect_stack_count(Ef::CLINKZ_INFERNAL_SHRED) >= 15
    });
    let c0 = s
        .events_for(c)
        .since(m)
        .damaged(foe)
        .by_source_seat(c)
        .by_attack()
        .amounts()[0];
    s.hero(c).hold();

    s.apply_silver_edge_break(c);
    let ally1 = land_attack(&mut s, ally, foe);
    let c1 = land_attack(&mut s, c, foe);
    assert!(c1 > c0);
    // Pudge can block 16 before positive armor. Sven's two base rolls are independent.
    let v = s.view(ally);
    let armor = s.view(foe).armor;
    let physical = |raw| {
        dotaoss_core::Damage::whole(raw)
            .mitigate(dotaoss_proto::DamageKind::Physical, armor, 0)
            .ceil()
    };
    for hit in [ally0, ally1] {
        assert!(
            [0, 16]
                .into_iter()
                .any(|block| (physical(v.attack_damage_min - block)
                    ..=physical(v.attack_damage_max - block))
                    .contains(&hit)),
            "{hit} vs {:?}..{:?}",
            v.attack_damage_min,
            v.attack_damage_max
        );
    }
}

#[test]
fn death_pact_under_ice_blast_only_increases_max_hp() {
    let (mut s, [c, aa]) = duel(
        HeroId::CLINKZ,
        HeroId::ANCIENT_APPARITION,
        600,
        1,
        &[(Ab::DEATH_PACT, 1)],
    );
    s.hero(aa).level(6).learn(Ab::ICE_BLAST, 1);
    let creep = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(150));
    s.hero(aa).cast_on(Ab::ICE_BLAST, ARENA_WEST).until_cast();
    s.advance(400.ms());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.wait_effect(c, Ef::ICE_BLAST);

    s.set_hp(c, 250);
    let (max0, hp0) = (s.view(c).max_hp, s.view(c).hp);
    s.hero(c).cast_on(Ab::DEATH_PACT, creep).until_cast();
    assert!(
        s.try_unit_view(creep).is_none() && s.view(c).max_hp - max0 == 175 && s.view(c).hp <= hp0
    );
}

#[test]
fn clinkz_level_1_death_pact_rejected_on_ancient_black_dragon() {
    let (mut s, [c, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CLINKZ).learn(Ab::DEATH_PACT, 1),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let (_, dpos) = s.spawn_camp_neutral(c, NeutralKind::BlackDragon);
    s.hero(c).at(east(dpos, 200));
    s.advance(100.ms());
    let dragon = s
        .find_unit(c, |u| {
            u.neutral_creep == Some(NeutralKind::BlackDragon.id())
        })
        .unwrap();
    s.hero(c)
        .try_cast_on(Ab::DEATH_PACT, dragon)
        .expect_any_rejected();
}

#[test]
fn clinkz_death_pact_rejects_a_level_six_ancient_within_the_rank_cap() {
    let (mut s, [c, _]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CLINKZ)
                .at(ARENA_WEST)
                .level(13)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    assert_eq!(s.view(c).ability_level(Ab::DEATH_PACT), Some(3));
    let (_, dpos) = s.spawn_camp_neutral(c, NeutralKind::BlackDragon);
    s.hero(c).at(east(dpos, 220)).stop();
    let did = camp_neutral_id(&s, c, NeutralKind::BlackDragon, dpos);
    s.hero(c).try_cast_on(Ab::DEATH_PACT, did).allow_rejected();
    s.advance(700.ms());
    assert!(s.view_of(c).unit(did).is_some_and(|u| u.hp > 0));
}

#[test]
fn clinkz_death_pact_rejects_a_helm_dominated_harpy_creep_hero() {
    let (mut s, [c, axe]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CLINKZ)
                .at(ARENA_WEST)
                .learn(Ab::DEATH_PACT, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(1200))
                .item(ItemId::HELM_OF_THE_DOMINATOR),
        ])
        .build();
    let (_, hpos) = s.spawn_camp_neutral(axe, NeutralKind::HarpyStorm);
    s.hero(axe)
        .at(east(hpos, 180))
        .root_self(10.s())
        .disarm_self(10.s());
    s.hero(c)
        .at(east(hpos, -180))
        .root_self(10.s())
        .disarm_self(10.s());
    let h_axe = camp_neutral_id(&s, axe, NeutralKind::HarpyStorm, hpos);
    s.hero(axe)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, h_axe)
        .until_cast();
    s.advance(350.ms());
    let h_clk = s
        .view_of(c)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.neutral_creep == Some(NeutralKind::HarpyStorm.id()))
        .unwrap()
        .id;
    s.hero(c)
        .try_cast_on(Ab::DEATH_PACT, h_clk)
        .allow_rejected();
    s.advance(500.ms());
    assert!(s.view_of(c).unit(h_clk).is_some_and(|u| u.hp > 0));
}

/// Dota disarms Clinkz during Burning Barrage. Its channel modifier in
/// `crates/dotaoss_server/src/game/systems/clinkz.rs:423` leaves the disarm flag clear.
#[test]
fn dotaoss_bug_burning_barrage_disarms_clinkz() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [clinkz]) =
        TestServer::arena([Seat::rad(HeroId::CLINKZ).shard().passive()]).build();
    s.hero(clinkz)
        .cast_on(Ab::BURNING_BARRAGE, arena_east(300))
        .until_cast();
    s.advance(300.ms());
    s.observe(clinkz).disarmed.assert_true();
}

/// In Dota Skeleton Walk grants phasing when the fade completes.
/// `crates/dotaoss_server/src/game/systems/clinkz.rs:583` grants it during the fade as well.
#[test]
fn dotaoss_bug_skeleton_walk_delays_phasing_until_invisibility() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [clinkz]) = TestServer::arena([Seat::rad(HeroId::CLINKZ)
        .level(6)
        .learn(Ab::SKELETON_WALK, 1)
        .passive()])
    .build();
    s.hero(clinkz).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(166.ms());
    s.observe(clinkz).invisible.assert_false();
    s.observe(clinkz).phased.assert_false();
}
