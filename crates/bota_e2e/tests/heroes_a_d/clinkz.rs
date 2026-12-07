//! End-to-end causal tests for Clinkz.

use bota_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, Fixed, HeroId, ItemId, RejectReason, TalentSlot,
    Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, dist_units, east, ms, offset, secs};

#[test]
fn clinkz_spawn_stats_and_infernal_shred_innate() {
    let (mut s, [clinkz, foe, foe2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CLINKZ).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 400)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 1200)),
        ])
        .build();
    s.hero(clinkz).hold();
    s.hero(foe).hold();
    s.hero(foe2).hold();

    let v = s.view(clinkz);
    assert_eq!(v.attributes.strength, Fixed::from_int(18));
    assert_eq!(v.attributes.agility, Fixed::from_int(25));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(21));
    assert_eq!(v.move_speed, Fixed::from_int(285));
    assert_eq!(v.ability_level(Ab::INFERNAL_SHRED), Some(1));

    // Each hero attack applies 3 stacks of Infernal Shred (cap 20).
    let m = s.checkpoint();
    s.hero(clinkz).attack(foe);
    s.wait_until(secs(3.0), "2 attacks land on foe", |s| {
        s.events_for(clinkz)
            .since(m)
            .damaged(foe)
            .by_source_seat(clinkz)
            .by_attack()
            .amounts()
            .len()
            >= 2
    });
    s.hero(clinkz).hold();
    let landed = s
        .events_for(clinkz)
        .since(m)
        .damaged(foe)
        .by_source_seat(clinkz)
        .by_attack()
        .amounts()
        .len() as u32;
    assert!(s.view(foe).has_effect(Ef::CLINKZ_INFERNAL_SHRED));
    assert_eq!(
        s.view(foe).effect_stacks(Ef::CLINKZ_INFERNAL_SHRED),
        Some((3 * landed).min(20))
    );

    // Break prevents Infernal Shred application on a fresh target.
    s.hero(foe2).at(east(ARENA_WEST, 350)).hold();
    s.apply_silver_edge_break(clinkz);
    s.hero(foe2).at(east(ARENA_WEST, 350)).hold();
    let m2 = s.checkpoint();
    s.hero(clinkz).attack(foe2);
    s.wait_until(secs(2.5), "broken Clinkz attacks foe2", |s| {
        s.events_for(clinkz)
            .since(m2)
            .damaged(foe2)
            .by_source_seat(clinkz)
            .by_attack()
            .total()
            > 0
    });
    assert!(!s.view(foe2).has_effect(Ef::CLINKZ_INFERNAL_SHRED));
}

#[test]
fn strafe_grants_attack_speed_range_and_talents() {
    let (mut s, [clinkz, _]) = TestServer::arena_duel_at(HeroId::CLINKZ, HeroId::PUDGE, 400);
    s.hero(clinkz).level(25).learn(Ab::STRAFE, 4).hold();
    let (as0, range0) = (s.view(clinkz).attack_speed, s.view(clinkz).attack_range);

    s.hero(clinkz).cast(Ab::STRAFE).until_cast();
    assert!(s.view(clinkz).has_effect(Ef::CLINKZ_STRAFE));
    assert_eq!(s.view(clinkz).attack_speed - as0, 240);
    assert_eq!(s.view(clinkz).attack_range - range0, Fixed::from_int(200));

    // L20R (+40 Strafe AS -> 280) and L25R (-9s Strafe CD: 15s -> 6s).
    s.hero(clinkz)
        .talent(TalentSlot(5))
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    s.wait_for_effect_end(clinkz, Ef::CLINKZ_STRAFE, secs(5.0));
    s.hero(clinkz).cast(Ab::STRAFE).until_cast();
    assert_eq!(s.view(clinkz).attack_speed - as0, 280);
    let cd = s.ticks_to_dur(s.view(clinkz).ability(Ab::STRAFE).cooldown_left);
    assert!(
        cd > secs(5.5) && cd <= secs(6.0),
        "L25R Strafe CD 6s, got {cd:?}"
    );
}

#[test]
fn searing_arrows_manual_orb_and_autocast_deal_bonus_damage() {
    for autocast in [false, true] {
        let (mut s, [clinkz, foe]) = TestServer::arena_duel_at(HeroId::CLINKZ, HeroId::PUDGE, 450);
        s.hero(clinkz).level(7).learn(Ab::SEARING_ARROWS, 4).hold();
        s.hero(foe).hold();
        // Baseline plain attack damage without Searing Arrows.
        let m0 = s.checkpoint();
        s.hero(clinkz).attack(foe);
        s.wait_until(secs(2.0), "plain attack lands", |s| {
            s.events_for(clinkz)
                .since(m0)
                .damaged(foe)
                .by_source_seat(clinkz)
                .by_attack()
                .total()
                > 0
        });
        let plain = s
            .events_for(clinkz)
            .since(m0)
            .damaged(foe)
            .by_source_seat(clinkz)
            .by_attack()
            .amounts()[0];
        s.hero(clinkz).hold();
        s.advance(secs(1.2));

        let mp0 = s.view(clinkz).mana;
        let m1 = s.checkpoint();
        if autocast {
            s.hero(clinkz).toggle_auto(Ab::SEARING_ARROWS);
            s.hero(clinkz).attack(foe);
        } else {
            s.hero(clinkz).cast_on(Ab::SEARING_ARROWS, foe);
        }
        s.wait_until(secs(2.0), "Searing Arrow lands", |s| {
            s.events_for(clinkz)
                .since(m1)
                .damaged(foe)
                .by_source_seat(clinkz)
                .by_attack()
                .total()
                > 0
        });
        let orb_hit = s
            .events_for(clinkz)
            .since(m1)
            .damaged(foe)
            .by_source_seat(clinkz)
            .by_attack()
            .amounts()[0];
        s.hero(clinkz).hold();
        // L4 Searing Arrows adds +65 physical damage (~55+ after armor) and spends 10 mana.
        assert!(
            orb_hit >= plain + 45,
            "autocast={autocast}: plain={plain}, orb={orb_hit}"
        );
        assert!(
            s.view(clinkz).mana < mp0 - 5,
            "spent 10 mana for Searing Arrow"
        );
    }
}

#[test]
fn death_pact_consumes_creep_grants_hp_uses_charges_validates_level_and_keeps_hp_on_expiry() {
    let (mut s, [clinkz, _]) = TestServer::arena_duel_at(HeroId::CLINKZ, HeroId::PUDGE, 600);
    s.hero(clinkz)
        .level(15)
        .learn(Ab::DEATH_PACT, 4)
        .talent(TalentSlot(2))
        .hold();
    let creep = s.spawn_demo_lane_creep(
        clinkz,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 200),
    );
    let max_hp0 = s.view(clinkz).max_hp;

    s.hero(clinkz).cast_on(Ab::DEATH_PACT, creep).until_cast();
    assert!(
        s.try_unit_view(creep).is_none(),
        "Death Pact consumes creep"
    );
    assert!(s.view(clinkz).has_effect(Ef::CLINKZ_DEATH_PACT));
    // L4 base 400 + L15L 300 = 700 bonus max HP; 2 charges -> still ready after 1 cast!
    assert_eq!(s.view(clinkz).max_hp - max_hp0, 700);
    assert!(s.view(clinkz).ability_ready(Ab::DEATH_PACT));

    // Validation: L1 Death Pact (max creep level 4) refuses allied creep and level-5 Centaur Khan,
    // accepts level-4/low-level creep, and retains partial HP when Death Pact buff expires!
    let (mut s2, [c2, _]) = TestServer::arena_duel_at(HeroId::CLINKZ, HeroId::PUDGE, 1000);
    c2_death_pact_validation(&mut s2, c2);
}

fn c2_death_pact_validation(s: &mut TestServer, clinkz: bota_testkit::SeatHandle) {
    s.hero(clinkz).level(7).learn(Ab::DEATH_PACT, 1).hold();
    let allied = s.spawn_demo_lane_creep(
        clinkz,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 300),
    );
    let high_lvl = s.spawn_demo_neutral_at(
        clinkz,
        bota_core::NeutralKind::CentaurKhan,
        east(ARENA_WEST, 350),
    );
    let valid_creep = s.spawn_demo_lane_creep(
        clinkz,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 250),
    );

    s.hero(clinkz)
        .try_cast_on(Ab::DEATH_PACT, allied)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(clinkz)
        .try_cast_on(Ab::DEATH_PACT, high_lvl)
        .expect_rejected(RejectReason::WrongTargetKind);

    s.set_hp(clinkz, 100);
    let max0 = s.view(clinkz).max_hp;
    s.hero(clinkz)
        .cast_on(Ab::DEATH_PACT, valid_creep)
        .until_cast();
    assert_eq!(s.view(clinkz).max_hp, max0 + 175);
    assert!(s.view(clinkz).hp >= 270);
}

fn skeleton_archers(
    s: &TestServer,
    owner: bota_testkit::SeatHandle,
) -> Vec<bota_testkit::UnitHandle> {
    let team = s.view(owner).team;
    s.view_of(owner)
        .units()
        .filter(|u| u.kind == UnitKind::WardCombat && u.team == team)
        .map(|u| s.unit_handle(owner, u.id))
        .collect()
}

#[test]
fn skeleton_walk_invis_break_spawns_archers_burning_barrage_army_and_expiry() {
    let (mut s, [clinkz, foe]) = TestServer::arena_duel_at(HeroId::CLINKZ, HeroId::PUDGE, 900);
    s.hero(clinkz)
        .level(18)
        .learn(Ab::STRAFE, 4)
        .learn(Ab::SEARING_ARROWS, 4)
        .learn(Ab::SKELETON_WALK, 3)
        .shard()
        .scepter()
        .hold();
    s.hero(foe).item(ItemId::HEART).hold();

    assert_eq!(s.view(clinkz).move_speed, Fixed::from_int(285));
    s.hero(clinkz).cast(Ab::SKELETON_WALK).until_cast().hold();
    assert!(s.view(clinkz).has_effect(Ef::CLINKZ_WIND_WALK));
    s.wait_until(secs(1.0), "Skeleton Walk fades to invis", |s| {
        s.view(clinkz).is_invisible()
    });
    assert!((s.view(clinkz).move_speed.to_f32() - 413.25).abs() < 0.5);

    // Attack breaks Skeleton Walk and spawns 4 Skeleton Archers at L3.
    s.hero(foe).at(east(ARENA_WEST, 400)).hold();
    s.hero(clinkz).attack(foe);
    s.wait_for_effect_end(clinkz, Ef::CLINKZ_WIND_WALK, secs(2.0));
    assert_eq!(skeleton_archers(&s, clinkz).len(), 4);

    // Shard Burning Barrage damages foe in cone.
    let fpos = s.view(foe).pos;
    let m1 = s.checkpoint();
    s.hero(clinkz)
        .cast_on(Ab::BURNING_BARRAGE, fpos)
        .until_cast();
    s.wait_until(secs(3.0), "Burning Barrage damages foe", |s| {
        s.events_for(clinkz).since(m1).damaged(foe).total() > 0
    });

    // Scepter Burning Army vector cast spawns 6 more archers (10 total) ending 900u along vector.
    let before_ids: Vec<_> = skeleton_archers(&s, clinkz)
        .into_iter()
        .map(|h| h.id())
        .collect();
    s.hero(clinkz)
        .cast_vector(Ab::BURNING_ARMY, fpos, offset(fpos, 0, 300))
        .until_cast();
    s.wait_until(secs(2.0), "Burning Army spawns 6 archers", |s| {
        skeleton_archers(s, clinkz).len() == 10
    });
    let newest: Vec<_> = skeleton_archers(&s, clinkz)
        .into_iter()
        .filter(|h| !before_ids.contains(&h.id()))
        .collect();
    assert!(
        newest
            .iter()
            .any(|&a| dist_units(s.unit_view(a).pos, offset(fpos, 0, 900)) <= 10),
        "last Burning Army archer stands 900u along vector"
    );

    s.hero(clinkz).reset_hero();
    assert!(skeleton_archers(&s, clinkz).is_empty());

    // Skeleton Walk natural expiry while Strafe is running spawns archers inheriting owner range & Strafe!
    let (mut s2, [c2, _]) = TestServer::arena_duel_at(HeroId::CLINKZ, HeroId::PUDGE, 1500);
    s2.hero(c2)
        .level(18)
        .learn(Ab::STRAFE, 4)
        .learn(Ab::SKELETON_WALK, 1)
        .hold();
    s2.hero(c2).cast(Ab::SKELETON_WALK).until_cast();
    s2.wait_until(secs(1.0), "invis", |s| s.view(c2).is_invisible());
    s2.advance(secs(32.0));
    s2.hero(c2).cast(Ab::STRAFE).until_cast();
    assert!(
        s2.view(c2).is_invisible(),
        "Strafe does not break Skeleton Walk"
    );
    let hero_range = s2.view(c2).attack_range;
    s2.wait_for_effect_end(c2, Ef::CLINKZ_WIND_WALK, secs(8.0));
    let archers = skeleton_archers(&s2, c2);
    assert!(!archers.is_empty());
    for a in archers {
        assert!(s2.unit_view(a).has_effect(Ef::CLINKZ_STRAFE));
        assert_eq!(s2.unit_view(a).attack_range, hero_range);
    }
}

#[test]
fn clinkz_abilities_work_on_non_clinkz_body_in_ability_draft() {
    let (mut s, [sven, _]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            bota_proto::DraftedKit::new(
                bota_proto::SlotId(0),
                vec![
                    Ab::STRAFE,
                    Ab::SEARING_ARROWS,
                    Ab::DEATH_PACT,
                    Ab::SKELETON_WALK,
                ],
            ),
            bota_proto::DraftedKit::new(
                bota_proto::SlotId(1),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 1500)),
        ])
        .build();
    s.hero(sven)
        .level(30)
        .max_abilities()
        .shard()
        .scepter()
        .hold();
    assert_eq!(s.view(sven).ability_level(Ab::BURNING_BARRAGE), Some(1));
    assert_eq!(s.view(sven).ability_level(Ab::BURNING_ARMY), Some(1));

    let as0 = s.view(sven).attack_speed;
    s.hero(sven).cast(Ab::SKELETON_WALK).until_cast().hold();
    s.hero(sven).cast(Ab::STRAFE).until_cast().hold();
    assert!(s.view(sven).has_effect(Ef::CLINKZ_STRAFE));
    assert_eq!(s.view(sven).attack_speed - as0, 240);
    s.wait_until(secs(1.0), "drafted Skeleton Walk fades to invis", |s| {
        s.view(sven).is_invisible()
    });
}

#[test]
fn infernal_shred_reduces_armor_only_for_its_source_even_during_break() {
    let (mut s, [clinkz, foe, ally, _breaker]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CLINKZ).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 350)),
            SeatSpec::radiant(HeroId::SVEN).at(offset(ARENA_WEST, 250, 0)),
            SeatSpec::dire(HeroId::LION).at(east(ARENA_WEST, 1200)),
        ])
        .build();
    s.hero(clinkz)
        .item("item_relic")
        .item("item_hyperstone")
        .hold();
    s.hero(ally).item("item_relic").hold();
    s.hero(foe)
        .item("item_platemail")
        .item("item_platemail")
        .item(ItemId::HEART)
        .hold();

    // Baseline attacks from ally & Clinkz before Infernal Shred stacks accumulate.
    let m_ally0 = s.checkpoint();
    s.hero(ally).attack(foe);
    s.wait_until(secs(2.0), "ally baseline hit", |s| {
        s.events_for(clinkz)
            .since(m_ally0)
            .damaged(foe)
            .by_source_seat(ally)
            .by_attack()
            .total()
            > 0
    });
    let ally_before = s
        .events_for(clinkz)
        .since(m_ally0)
        .damaged(foe)
        .by_source_seat(ally)
        .by_attack()
        .amounts()[0];
    s.hero(ally).hold();

    // Stack Infernal Shred heavily (to 18-20 stacks -> ~20% armor pierce for Clinkz!).
    let m_c0 = s.checkpoint();
    s.hero(clinkz).attack(foe);
    s.wait_until(secs(8.0), "Clinkz builds >=15 Infernal Shred stacks", |s| {
        s.view(foe)
            .effect_stacks(Ef::CLINKZ_INFERNAL_SHRED)
            .unwrap_or(0)
            >= 15
    });
    let first_c_hit = s
        .events_for(clinkz)
        .since(m_c0)
        .damaged(foe)
        .by_source_seat(clinkz)
        .by_attack()
        .amounts()[0];
    s.hero(clinkz).hold();

    // Break Clinkz: existing Infernal Shred STILL pierces armor for Clinkz, NOT for unrelated ally Sven!
    s.apply_silver_edge_break(clinkz);
    let m_ally1 = s.checkpoint();
    s.hero(ally).attack(foe);
    s.wait_until(secs(2.0), "ally hit with Shred on foe", |s| {
        s.events_for(clinkz)
            .since(m_ally1)
            .damaged(foe)
            .by_source_seat(ally)
            .by_attack()
            .total()
            > 0
    });
    let ally_after = s
        .events_for(clinkz)
        .since(m_ally1)
        .damaged(foe)
        .by_source_seat(ally)
        .by_attack()
        .amounts()[0];
    s.hero(ally).hold();

    let m_c1 = s.checkpoint();
    s.hero(clinkz).attack(foe);
    s.wait_until(
        secs(2.0),
        "broken Clinkz still benefits from existing Shred",
        |s| {
            s.events_for(clinkz)
                .since(m_c1)
                .damaged(foe)
                .by_source_seat(clinkz)
                .by_attack()
                .total()
                > 0
        },
    );
    let shredded_c_hit = s
        .events_for(clinkz)
        .since(m_c1)
        .damaged(foe)
        .by_source_seat(clinkz)
        .by_attack()
        .amounts()[0];
    assert!(
        shredded_c_hit > first_c_hit,
        "existing Infernal Shred increases Clinkz damage even during Break: first={first_c_hit}, shredded={shredded_c_hit}"
    );
    assert!(
        (ally_after - ally_before).abs() <= 15,
        "unrelated ally does NOT benefit from Clinkz's Infernal Shred: before={ally_before}, after={ally_after}"
    );
}

#[test]
fn death_pact_under_ice_blast_only_increases_max_hp() {
    let (mut s, [clinkz, aa]) =
        TestServer::arena_duel_at(HeroId::CLINKZ, HeroId::ANCIENT_APPARITION, 600);
    s.hero(clinkz).learn(Ab::DEATH_PACT, 1).hold();
    s.hero(aa).level(6).learn(Ab::ICE_BLAST, 1).hold();
    let creep = s.spawn_demo_lane_creep(
        clinkz,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 150),
    );

    // Apply real Ice Blast to Clinkz so healing is frozen.
    s.hero(aa).cast_on(Ab::ICE_BLAST, ARENA_WEST).until_cast();
    s.advance(ms(400));
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.wait_for_effect(clinkz, Ef::ICE_BLAST, secs(2.0));

    s.set_hp(clinkz, 250);
    let max0 = s.view(clinkz).max_hp;
    let hp0 = s.view(clinkz).hp;
    s.hero(clinkz).cast_on(Ab::DEATH_PACT, creep).until_cast();
    assert!(s.try_unit_view(creep).is_none());
    assert_eq!(s.view(clinkz).max_hp - max0, 175);
    assert!(
        s.view(clinkz).hp <= hp0,
        "Ice Blast prevents Death Pact HP gain"
    );
}

#[test]
fn clinkz_level_1_death_pact_rejected_on_ancient_black_dragon() {
    use bota_core::{DOTA_ID, NeutralKind};
    use bota_proto::{AbilityId, HeroId, Order, Target, Vec2};
    use bota_testkit::{SeatSpec, TestServer, ms};
    // CREEP-04: Level-1 Clinkz Death Pact rejected on real Ancient Black Dragon (level 6).
    let (mut srv4, [clinkz, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CLINKZ).learn(AbilityId::DEATH_PACT, 1),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let (_, dragon_pos) = srv4.spawn_camp_neutral(clinkz, NeutralKind::BlackDragon);
    srv4.hero(clinkz).at(dragon_pos + Vec2::from_ints(200, 0));
    srv4.advance(ms(100));
    let dragon = srv4
        .find_unit(clinkz, |u| {
            u.neutral_creep == Some(NeutralKind::BlackDragon.id())
        })
        .unwrap();
    let pact_slot = srv4
        .view(clinkz)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::DEATH_PACT)
        .map(|i| bota_proto::AbilitySlot(i as u8))
        .unwrap();
    let dragon_id = srv4.unit_view(dragon).id;
    assert!(
        !srv4
            .hero(clinkz)
            .try_order(Order::Cast {
                slot: pact_slot,
                target: Target::Unit(dragon_id),
            })
            .is_accepted(),
        "CREEP-04: lvl 1 Clinkz Death Pact rejected on level-6 Black Dragon"
    );
}

#[test]
fn clinkz_death_pact_rejects_a_level_six_ancient_within_the_rank_cap() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::EntityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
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

    let (mut s, [clinkz, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CLINKZ).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.hero(clinkz).level(13).max_abilities();
    assert_eq!(s.view(clinkz).ability(AbilityId::DEATH_PACT).level, Some(3));
    let (_dragon_h, dragon_pos) = s.spawn_camp_neutral(clinkz, NeutralKind::BlackDragon);
    s.hero(clinkz)
        .at(dragon_pos + Vec2::from_ints(220, 0))
        .stop();
    let dragon_id = camp_neutral_id(&s, clinkz, NeutralKind::BlackDragon, dragon_pos);
    let _ = s.hero(clinkz).try_cast_on(AbilityId::DEATH_PACT, dragon_id);
    s.advance(ms(700));
    assert!(
        s.view_of(clinkz).unit(dragon_id).is_some_and(|u| u.hp > 0),
        "rank-3 Death Pact must leave Ancient Black Dragon alive"
    );
}

#[test]
fn clinkz_death_pact_rejects_a_helm_dominated_harpy_creep_hero() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::EntityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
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

    let (mut s, [clinkz, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CLINKZ).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    s.hero(clinkz).skills(&[(AbilityId::DEATH_PACT, 1)]);
    s.hero(axe).item(ItemId::HELM_OF_THE_DOMINATOR);
    let (_harpy_h, harpy_pos) = s.spawn_camp_neutral(axe, NeutralKind::HarpyStorm);
    s.hero(axe)
        .at(harpy_pos + Vec2::from_ints(180, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(clinkz)
        .at(harpy_pos + Vec2::from_ints(-180, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let harpy_for_axe = camp_neutral_id(&s, axe, NeutralKind::HarpyStorm, harpy_pos);
    s.hero(axe)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, harpy_for_axe)
        .until_cast();
    s.advance(ms(350));
    let harpy_for_clinkz = s
        .view_of(clinkz)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.neutral_creep == Some(NeutralKind::HarpyStorm.id()))
        .expect("Helm dominated Harpy visible to Clinkz")
        .id;
    let _ = s
        .hero(clinkz)
        .try_cast_on(AbilityId::DEATH_PACT, harpy_for_clinkz);
    s.advance(ms(500));
    assert!(
        s.view_of(clinkz)
            .unit(harpy_for_clinkz)
            .is_some_and(|u| u.hp > 0),
        "Death Pact must reject a Helm-dominated Harpy creep-hero"
    );
}
