//! Protocol-only causal E2E tests for Venomancer (`npc_dota_hero_venomancer`).

use bota_core::rules;
use bota_proto::{
    AbilityId, ControlKind, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId, SlotId,
    TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn venomancer_l1_stats_projected_ult_slot_and_ward_def() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VENOMANCER, HeroId::PUDGE, 400);
    {
        let st = s.view(v);
        assert_eq!(st.move_speed, Fixed::from_int(280));
        assert_eq!(st.max_mana, 303);
        assert_eq!(st.attack_damage_min, 46, "L1 Universal damage");
    }

    s.hero(v)
        .level(6)
        .learn(AbilityId::VENOMOUS_GALE, 1)
        .learn(AbilityId::SNAKEBITE, 1)
        .learn(AbilityId::PLAGUE_WARD, 1)
        .learn(AbilityId::NOXIOUS_PLAGUE, 1);
    let projected_r = s
        .view(v)
        .ability_bar()
        .iter()
        .position(|&id| id == AbilityId::NOXIOUS_PLAGUE)
        .expect("Noxious Plague on projected bar");
    assert_eq!(projected_r, 3, "Noxious Plague projected at slot 3");

    s.hero(v)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(foe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, secs(1.5));

    let w = bota_core::heroes::venomancer::PLAGUE_WARD_UNIT;
    assert_eq!(w.attack_time, 1400);
    assert_eq!(w.day_vision, 800);
    assert_eq!(w.hp_regen, bota_core::fixed(bota_core::Dec::of("0.25")));
    assert_eq!(w.collision, rules::HERO_COLLISION);
    assert_eq!(w.bound, rules::HERO_BOUND);
}

#[test]
fn venomous_gale_damage_slow_decay_dot_bkb_talent_cast_range_and_shard_wards() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VENOMANCER, HeroId::PUDGE, 400);
    s.hero(v)
        .level(10)
        .learn(AbilityId::VENOMOUS_GALE, 4)
        .learn(AbilityId::PLAGUE_WARD, 2);
    s.disarm_all(&[v, foe], secs(60.0));

    let ms0 = s.view(foe).move_speed;
    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::VENOMOUS_GALE, foe_pos)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(foe, EffectId::VENOMANCER_VENOMOUS_GALE, secs(1.5));

    assert!(
        s.events_for(v)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::VENOMOUS_GALE)
            .total()
            > 0
    );
    let ms_early = s.view(foe).move_speed;
    assert!(ms_early < ms0, "Gale slows enemy");

    // 3s periodic DoT ticks AND Gale slow decays linearly over time.
    let mark_dot = s.checkpoint();
    s.advance(secs(7.0));
    assert!(
        s.events_for(v)
            .since(mark_dot)
            .damaged(foe)
            .by_ability(AbilityId::VENOMOUS_GALE)
            .total()
            > 0,
        "Gale periodic 3s Magical DoT must tick"
    );
    assert!(s.view(foe).has_effect(EffectId::VENOMANCER_VENOMOUS_GALE));
    assert!(
        s.view(foe).move_speed > ms_early,
        "Gale slow must decay over time"
    );

    // L10 Right talent (slot 1): -5s Venomous Gale CD (18s -> 13s).
    s.hero(v).talent(TalentSlot(1)).refresh_hero(true, true);
    s.hero(v)
        .cast_on(AbilityId::VENOMOUS_GALE, foe_pos)
        .until_cast_within(secs(1.5));
    let gale_cd = s
        .view(v)
        .ability_cooldown_remaining(AbilityId::VENOMOUS_GALE);
    assert!(
        gale_cd >= secs(12.5) && gale_cd <= secs(13.1),
        "L10R must reduce Gale CD to 13s, got {gale_cd:?}"
    );

    // Cast range: 800 base, 1000 with Shard (tested while rooted at 900u).
    s.hero(v)
        .at(ARENA_WEST)
        .refresh_hero(true, true)
        .control(v, ControlKind::Root, secs(15.0));
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(900, 0));
    let far_pos = s.view(foe).pos;
    let mark_far = s.checkpoint();
    s.hero(v).cast_on(AbilityId::VENOMOUS_GALE, far_pos);
    s.advance(secs(0.6));
    assert!(
        !s.events_for(v)
            .since(mark_far)
            .casts()
            .by_seat(v)
            .ability(AbilityId::VENOMOUS_GALE)
            .any(),
        "without Shard, 900u exceeds 800 Gale cast range"
    );

    // With Shard: reaches 900u, spawns 2 Plague Wards on hero hit, and damages BKB'd enemy.
    s.hero(v).shard().refresh_hero(true, true);
    s.activate_bkb(foe);
    let wards_before = s
        .find_units(v, |u| {
            u.kind == UnitKind::WardCombat
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::PLAGUE_WARD))
        })
        .len();
    let mark_bkb = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::VENOMOUS_GALE, far_pos)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(2.0), "Shard Gale spawns 2 Plague Wards", |srv| {
        srv.find_units(v, |u| {
            u.kind == UnitKind::WardCombat
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::PLAGUE_WARD))
        })
        .len()
            == wards_before + 2
    });
    assert!(
        s.events_for(v)
            .since(mark_bkb)
            .damaged(foe)
            .by_ability(AbilityId::VENOMOUS_GALE)
            .total()
            > 0,
        "7.42 BKB must still take Gale Magical strike damage"
    );
}

#[test]
fn snakebite_damage_dot_cast_range_linkens_dispel_and_l20_undispellable() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VENOMANCER, HeroId::PUDGE, 700);
    s.hero(v)
        .level(20)
        .learn(AbilityId::SNAKEBITE, 1)
        .control(v, ControlKind::Root, secs(15.0));
    s.disarm_all(&[v, foe], secs(60.0));

    // Cast range scales 600 (L1) -> 750 (L4): at 700u, L1 cannot cast while rooted; L4 can.
    let m0 = s.checkpoint();
    s.hero(v).cast_on(AbilityId::SNAKEBITE, foe);
    s.advance(secs(0.6));
    assert!(
        !s.events_for(v)
            .since(m0)
            .casts()
            .by_seat(v)
            .ability(AbilityId::SNAKEBITE)
            .any(),
        "L1 Snakebite (600 range) cannot reach 700u"
    );
    s.hero(v).stop();
    s.hero(v).learn(AbilityId::SNAKEBITE, 3);

    // Linken's Sphere blocks Snakebite.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let m_link = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::SNAKEBITE, foe)
        .until_cast_within(secs(1.5));
    s.advance(secs(0.5));
    assert_eq!(
        s.events_for(v)
            .since(m_link)
            .damaged(foe)
            .by_ability(AbilityId::SNAKEBITE)
            .total(),
        0
    );
    assert!(!s.view(foe).has_effect(EffectId::VENOMANCER_SNAKEBITE));
    let drop_at = s.view(foe).pos;
    s.hero(foe).drop_item(ItemId::LINKENS_SPHERE, drop_at);

    // Normal cast: instant damage + 0.5s DoT, removable by Basic Dispel.
    s.hero(v).refresh_hero(true, true);
    let m_hit = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::SNAKEBITE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(foe, EffectId::VENOMANCER_SNAKEBITE, secs(1.0));
    let instant_dmg = s
        .events_for(v)
        .since(m_hit)
        .damaged(foe)
        .by_ability(AbilityId::SNAKEBITE)
        .total();
    assert!(instant_dmg > 0);
    s.advance(secs(0.7));
    let total_dmg = s
        .events_for(v)
        .since(m_hit)
        .damaged(foe)
        .by_ability(AbilityId::SNAKEBITE)
        .total();
    assert!(total_dmg > instant_dmg, "Snakebite 0.5s DoT must tick");

    s.basic_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::VENOMANCER_SNAKEBITE));

    // L20 Right talent (slot 5): Snakebite becomes undispellable even by Strong Dispel.
    s.hero(foe).refresh_hero(false, true);
    s.hero(v).talent(TalentSlot(5)).refresh_hero(true, true);
    s.hero(v)
        .cast_on(AbilityId::SNAKEBITE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(foe, EffectId::VENOMANCER_SNAKEBITE, secs(1.0));
    s.strong_dispel_debuffs(foe);
    assert!(
        s.view(foe).has_effect(EffectId::VENOMANCER_SNAKEBITE),
        "L20R talent makes Snakebite undispellable"
    );
}

#[test]
fn plague_ward_summon_talents_cap_and_poison_sting_innate() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VENOMANCER, HeroId::PUDGE, 350);
    s.hero(v)
        .level(25)
        .learn(AbilityId::PLAGUE_WARD, 4)
        .talent(TalentSlot(0)) // L10L: +15% regen reduction
        .talent(TalentSlot(2)); // L15L: +10% slow
    s.disarm_all(&[foe], secs(60.0));

    // Hero attack applies Poison Sting (-18% slow with L15L).
    let ms0 = s.view(foe).move_speed;
    s.hero(v).attack(foe).until_hit_within(secs(2.0));
    s.hero(v).stop();
    assert!(s.view(foe).has_effect(EffectId::VENOMANCER_POISON_STING));
    assert_eq!(s.view(foe).move_speed, ms0.mul_ratio(82, 100));

    // Break suppresses Poison Sting on hero attack.
    s.basic_dispel_debuffs(foe);
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(v);
    s.disarm_all(&[foe], secs(60.0));
    s.hero(v).attack(foe).until_hit_within(secs(2.0));
    s.hero(v).stop();
    assert!(
        !s.view(foe).has_effect(EffectId::VENOMANCER_POISON_STING),
        "Break prevents Poison Sting application"
    );

    // L20L (-2s CD -> 3s) and L25L (2.5x ward HP 1125 / dmg 100).
    s.hero(v).talent(TalentSlot(4)).talent(TalentSlot(6));
    let spot = ARENA_WEST + Vec2::from_ints(150, 0);
    s.hero(v)
        .cast_on(AbilityId::PLAGUE_WARD, spot)
        .until_cast_within(secs(1.0));
    let cd = s.view(v).ability_cooldown_remaining(AbilityId::PLAGUE_WARD);
    assert!(
        cd >= secs(2.7) && cd <= secs(3.1),
        "L20L must cut Plague Ward CD to 3s, got {cd:?}"
    );

    let ward = s.require_unit(v, |u| {
        u.kind == UnitKind::WardCombat
            && u.summoned_by == Some(Inflictor::Ability(AbilityId::PLAGUE_WARD))
    });
    assert_eq!(s.unit_view(ward).max_hp, 1125);
    assert_eq!(s.unit_view(ward).attack_damage_min, 100);
    assert!(s.unit_view(ward).is_debuff_immune());

    // Ward attacks apply VENOMANCER_POISON_STING_WARD on a fresh creep.
    let creep = s.spawn_demo_melee_creep(v, Team::Dire, spot + Vec2::from_ints(200, 0));
    s.unit(ward).attack(creep).until_hit_within(secs(2.5));
    assert!(
        s.unit_view(creep)
            .has_effect(EffectId::VENOMANCER_POISON_STING_WARD)
    );

    // Cap enforcement: spawning many wards via WTF mode stays bounded at <= 24 (MAX_PLAGUE_WARDS_PER_OWNER).
    s.wtf(true);
    for i in 0..28 {
        s.hero(v)
            .cast_on(AbilityId::PLAGUE_WARD, spot + Vec2::from_ints(i * 10, 80))
            .until_cast_within(secs(1.0));
    }
    let ward_count = s
        .find_units(v, |u| {
            u.kind == UnitKind::WardCombat
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::PLAGUE_WARD))
        })
        .len();
    assert!(
        ward_count <= 24,
        "Plague Wards must be capped at 24, got {ward_count}"
    );
}

#[test]
fn noxious_plague_dot_spread_scepter_and_lotus_reflection_dedup() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VENOMANCER, HeroId::PUDGE, 400);
    s.hero(v)
        .level(18)
        .learn(AbilityId::NOXIOUS_PLAGUE, 3)
        .scepter();
    s.disarm_all(&[v, foe], secs(60.0));
    let foe2 = s.spawn_demo_melee_creep(v, Team::Dire, s.view(foe).pos + Vec2::from_ints(200, 0));

    let mr0 = s.view(foe).magic_resist;
    let mark = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, foe)
        .until_cast_within(secs(1.5));
    let cd = s
        .view(v)
        .ability_cooldown_remaining(AbilityId::NOXIOUS_PLAGUE);
    assert!(
        cd >= secs(44.5) && cd <= secs(45.1),
        "Scepter cuts L3 Noxious Plague CD to 45s, got {cd:?}"
    );
    s.wait_for_effect(foe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, secs(1.5));
    assert!(
        s.events_for(v)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::NOXIOUS_PLAGUE)
            .total()
            > 0
    );
    assert!(s.view(foe).magic_resist < mr0, "Scepter reduces MR");
    assert!(
        !s.unit_view(foe2)
            .has_effect(EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS)
    );

    // Max-HP% DoT ticks every 0.25s, then spreads on 4s expiry with Scepter impact damage.
    let mark_dot = s.checkpoint();
    s.advance(secs(1.0));
    assert!(
        s.events_for(v)
            .since(mark_dot)
            .damaged(foe)
            .by_ability(AbilityId::NOXIOUS_PLAGUE)
            .total()
            > 0
    );
    let mark_spread = s.checkpoint();
    s.wait_for_unit_effect(
        foe2,
        EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS,
        secs(4.5),
    );
    assert!(
        s.events_for(v)
            .since(mark_spread)
            .damaged_unit(foe2.id())
            .by_ability(AbilityId::NOXIOUS_PLAGUE)
            .total()
            > 0,
        "Scepter spread must deal impact damage"
    );

    // Lotus Orb reflection keeps L3 4% max-HP/s and recasting deduplicates host.
    s.hero(v).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.activate_lotus(foe);
    let m_lotus = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(v, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, secs(1.5));
    s.advance(secs(1.1));
    let v_dot_hits = s
        .events_for(v)
        .since(m_lotus)
        .damaged(v)
        .by_ability(AbilityId::NOXIOUS_PLAGUE)
        .amounts();
    assert!(
        v_dot_hits.len() >= 3,
        "Lotus-reflected L3 Noxious Plague must tick on Venomancer"
    );
    // Recast on foe immediately: duplicate host deduplicates (at most 4 DoT beats per 1.0s, not 8!).
    s.hero(v).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.hero(v)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, foe)
        .until_cast_within(secs(1.5));
    s.advance(secs(0.6));
    let m_dedup = s.checkpoint();
    s.advance(secs(1.0));
    let foe_beats = s
        .events_for(v)
        .since(m_dedup)
        .damaged(foe)
        .by_ability(AbilityId::NOXIOUS_PLAGUE)
        .amounts();
    assert!(
        foe_beats.len() <= 5,
        "duplicate Noxious Plague hosts must be deduplicated, got {} beats in 1s",
        foe_beats.len()
    );
}

#[test]
fn venomancer_abilities_work_on_drafted_non_venomancer_body() {
    let (mut s, [sven, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [
                    AbilityId::SNAKEBITE,
                    AbilityId::VENOMOUS_GALE,
                    AbilityId::PLAGUE_WARD,
                ],
                AbilityId::NOXIOUS_PLAGUE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
                AbilityId::DISMEMBER,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SNAKEBITE, 2),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();

    let mark = s.checkpoint();
    s.hero(sven)
        .cast_on(AbilityId::SNAKEBITE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(foe, EffectId::VENOMANCER_SNAKEBITE, secs(1.0));
    assert!(
        s.events_for(sven)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::SNAKEBITE)
            .total()
            > 0
    );
}

#[test]
fn venomancer_poison_sting_is_lethal_after_stopping_attacks() {
    use bota_proto::DamageKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 5. Venomancer Poison Sting is lethal after Venomancer stops attacking.
    {
        let (mut s, [veno, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::VENOMANCER)
                    .at(ARENA)
                    .level(18)
                    .max_abilities(),
                SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
            ])
            .build();
        s.hero(veno).attack(axe);
        s.wait_for_effect(axe, Ef::VENOMANCER_POISON_STING, secs(1.5));
        s.hero(veno).at(arena_east(-1450)).stop();
        s.hero(axe).set_pools(1, 100);
        let extra = (s.view(axe).hp - 2) as u16;
        s.hero(axe).damage(extra, DamageKind::Pure);
        s.wait_until(secs(1.5), "Poison Sting finishes Axe", |s| {
            s.try_view(axe).is_none()
        });
    }
}

#[test]
fn venomancer_plague_ward_prioritizes_enemy_hero_over_closer_lane_creep() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 4. Newly spawned Plague Ward targets nearest enemy hero before nearer lane creep (DOTA_BUG S02-11).
    let (mut sv, [veno, axe_v]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA)
                .learn(Ab::PLAGUE_WARD, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(450)),
        ])
        .build();
    sv.start_game();
    sv.create_creeps(veno, true, arena_east(140));
    let hero_id = sv.seen_hero(veno, axe_v).id;
    let mv = sv.checkpoint();
    sv.hero(veno).cast_on(Ab::PLAGUE_WARD, ARENA).until_cast();
    sv.wait_until(secs(1.2), "Plague Ward lands first attack", |s| {
        let Some(ward) = s
            .view_of(veno)
            .units()
            .find(|u| u.has_effect(Ef::VENOMANCER_PLAGUE_WARD))
        else {
            return false;
        };
        s.events_for(veno).since(mv).all().any(|e| {
            matches!(e.kind, EventKind::Damaged { source: Some(src), inflictor: None, .. } if src == ward.id)
        })
    });
    let ward_id = sv
        .view_of(veno)
        .units()
        .find(|u| u.has_effect(Ef::VENOMANCER_PLAGUE_WARD))
        .expect("Plague Ward")
        .id;
    let first_victim = sv
        .events_for(veno)
        .since(mv)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                inflictor: None,
                ..
            } if src == ward_id => Some(target),
            _ => None,
        })
        .expect("ward attack");
    assert_eq!(
        first_victim, hero_id,
        "Plague Ward prioritizes enemy hero over closer lane creep"
    );
}

#[test]
fn noxious_plague_slows_the_host_without_slowing_nearby_enemies() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;

    let (mut s, [veno, axe, pudge]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 200)),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 420)),
        ])
        .build();
    let host_ms = s.view(axe).move_speed;
    let peer_ms = s.view(pudge).move_speed;
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    assert!(s.view(axe).move_speed < host_ms);
    assert_eq!(s.view(pudge).move_speed, peer_ms);
}

#[test]
fn noxious_plague_basic_dispel_triggers_spread_without_ending_the_original_damage() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [veno, axe, pudge]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 200))
                .item("item_lotus_orb"),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 420)),
        ])
        .build();
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    let mark = s.checkpoint();
    s.hero(axe).use_item_on("item_lotus_orb", axe);
    s.advance(secs(1.3));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::NOXIOUS_PLAGUE))
        .assert_any();
    assert!(
        s.view(pudge)
            .has_effect(EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS)
    );
}

#[test]
fn noxious_plague_spreads_the_casters_snakebite_on_natural_expiration() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [veno, axe, pudge]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 200))
                .level(18),
            SeatSpec::dire(HeroId::PUDGE)
                .at(east(ARENA_WEST, 420))
                .level(18),
        ])
        .build();
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    s.hero(veno).cast_on(AbilityId::SNAKEBITE, axe).until_cast();
    s.wait_for_effect(
        pudge,
        EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS,
        secs(5.5),
    );
    s.events_for(axe)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::SNAKEBITE))
        .assert_any();
    s.advance(secs(1.2));
    s.events_for(pudge)
        .damaged(pudge)
        .by(Inflictor::Ability(AbilityId::SNAKEBITE))
        .assert_any();
}

#[test]
fn spread_noxious_plague_has_fixed_duration_through_status_resistance() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ModifierSpec;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [veno, axe, pudge, sk]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 200))
                .level(18),
            SeatSpec::dire(HeroId::PUDGE)
                .at(east(ARENA_WEST, 430))
                .level(18),
            SeatSpec::dire(HeroId::SAND_KING)
                .at(east(ARENA_WEST, 630))
                .level(18),
        ])
        .build();
    s.hero(sk).apply_modifier(
        sk,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    assert!(s.view(sk).status_resist > s.view(pudge).status_resist);
    s.hero(veno).cast_on(AbilityId::NOXIOUS_PLAGUE, axe);
    s.wait_for_effect(
        pudge,
        EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS,
        secs(6.0),
    );
    let dur = |seat: SeatHandle| {
        s.view(seat)
            .effect_duration(EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS)
            .expect("spread duration")
    };
    assert_eq!(dur(sk), dur(pudge));
}

#[test]
fn plague_ward_poison_sting_stacks_with_venomancers_poison_sting() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 200);
    s.hero(veno)
        .level(18)
        .max_abilities()
        .refresh()
        .attack(axe)
        .until_effect(axe, EffectId::VENOMANCER_POISON_STING);
    s.hero(veno)
        .cast_on(AbilityId::PLAGUE_WARD, east(ARENA_WEST, 360));
    s.wait_for_effect(axe, EffectId::VENOMANCER_POISON_STING_WARD, secs(2.0));
    assert!(s.view(axe).has_effect(EffectId::VENOMANCER_POISON_STING));
}

#[test]
fn noxious_plague_deals_its_first_health_based_tick_at_impact() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 200);
    s.hero(veno).level(18).max_abilities().refresh();
    s.hero(axe).level(18);
    let np = Inflictor::Ability(AbilityId::NOXIOUS_PLAGUE);
    let mark = s.checkpoint();
    s.hero(veno).cast_on(AbilityId::NOXIOUS_PLAGUE, axe);
    s.wait_until(secs(1.5), "Noxious Plague impacts Axe", |s| {
        s.events_for(veno).since(mark).damaged(axe).by(np).any()
    });
    let first_t = s
        .events_for(veno)
        .since(mark)
        .damaged(axe)
        .by(np)
        .first_time()
        .expect("impact time");
    let same_instant = s
        .events_for(veno)
        .since(mark)
        .damaged(axe)
        .by(np)
        .times()
        .into_iter()
        .filter(|&t| t == first_t)
        .count();
    assert_eq!(same_instant, 2);
}

#[test]
fn venomancer_snakebite_deals_damage_when_debuffed_target_attacks() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 250);
    s.hero(veno)
        .level(7)
        .learn(AbilityId::SNAKEBITE, 4)
        .cast_on(AbilityId::SNAKEBITE, axe)
        .until_effect(axe, EffectId::VENOMANCER_SNAKEBITE);
    let __v1 = s.view(veno).pos;
    s.hero(axe).at(east(__v1, 80));
    s.hero(veno).stun(veno, secs(2.0));
    let hp0 = s.view(axe).hp;
    let mark = s.checkpoint();
    s.hero(axe).attack(veno).until_hit();
    s.hero(axe).stop();
    s.advance(ms(70));
    let max_hit = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::SNAKEBITE))
        .amounts()
        .into_iter()
        .max()
        .unwrap_or(0);
    assert!(max_hit >= 80 && hp0 - s.view(axe).hp >= 80);
}

#[test]
fn venomancer_noxious_plague_initial_impact_is_non_lethal() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;

    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 250);
    s.hero(veno).level(6).learn(AbilityId::NOXIOUS_PLAGUE, 1);
    s.hero(axe).set_pools(1, 100);
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_hit();
    assert!(s.is_alive(axe));
}

#[test]
fn venomancer_noxious_plague_spread_copies_venomous_gale_and_poison_sting() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::offset;
    use bota_testkit::secs;

    let (mut s, [veno, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::VENOMOUS_GALE, 1)
                .learn(AbilityId::NOXIOUS_PLAGUE, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 160))
                .item("item_heart"),
            SeatSpec::dire(HeroId::SVEN)
                .at(offset(ARENA_WEST, 160, 420))
                .item("item_heart"),
        ])
        .build();
    s.hero(veno)
        .attack(axe)
        .until_effect(axe, EffectId::VENOMANCER_POISON_STING);
    s.hero(veno).stop();
    s.hero(veno)
        .cast_on(AbilityId::VENOMOUS_GALE, east(ARENA_WEST, 600))
        .until_effect(axe, EffectId::VENOMANCER_VENOMOUS_GALE);
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS);
    assert!(!s.view(sven).has_effect(EffectId::VENOMANCER_VENOMOUS_GALE));
    assert!(!s.view(sven).has_effect(EffectId::VENOMANCER_POISON_STING));
    s.wait_for_effect(sven, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, secs(5.0));
    assert!(s.view(sven).has_effect(EffectId::VENOMANCER_VENOMOUS_GALE));
    assert!(s.view(sven).has_effect(EffectId::VENOMANCER_POISON_STING));
}

#[test]
fn venomancer_noxious_plague_reinfection_preserves_remaining_duration() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 250);
    s.hero(veno).level(6).learn(AbilityId::NOXIOUS_PLAGUE, 1);
    s.hero(axe).item("item_heart");
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    s.advance(secs(2.5));
    let before = s
        .view(axe)
        .effect_remaining(EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .expect("active");
    assert!(before < secs(2.0));
    s.hero(veno)
        .refresh()
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_cast();
    s.advance(secs(0.6));
    let after = s
        .view(axe)
        .effect_remaining(EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .unwrap_or(secs(0.0));
    assert!(after <= before.saturating_sub(secs(0.5)));
}

#[test]
fn venomancer_poison_sting_does_not_break_blink_dagger_or_healing_salve() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 250);
    s.hero(axe).item("item_blink").item("item_flask");
    s.hero(veno)
        .attack(axe)
        .until_effect(axe, EffectId::VENOMANCER_POISON_STING);
    s.hero(veno).stop();
    s.advance(secs(3.1));
    let hp_ref = s.view(axe).hp;
    s.wait_until(secs(1.2), "one Poison Sting tick fires", |s| {
        s.view(axe).hp < hp_ref
    });
    assert!(s.view(axe).has_effect(EffectId::VENOMANCER_POISON_STING));
    s.hero(axe)
        .set_pools(50, 100)
        .use_item_on("item_flask", axe)
        .until_effect(axe, EffectId::MENDING);
    s.advance(secs(1.3));
    assert_eq!(s.view(axe).item_cooldown("item_blink"), secs(0.0));
    let blink_muted = s
        .view(axe)
        .items
        .iter()
        .flatten()
        .find(|i| i.id == ItemId::BLINK_DAGGER)
        .expect("blink")
        .mute_left;
    assert_eq!(blink_muted, 0);
    assert!(s.view(axe).has_effect(EffectId::MENDING));
}

/// S10-19: Allied hero under Venomous Gale below 25% HP is deniable via ally `Order::Attack`.
#[test]
fn allied_hero_under_venomous_gale_below_quarter_hp_is_deniable() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [veno, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .learn(AbilityId::VENOMOUS_GALE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(420, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[veno, axe], secs(15.0));
    s.hero(lion).hold();

    let axe_pos = s.view(axe).pos;
    s.hero(veno).face_toward(axe_pos);
    s.hero(veno)
        .cast_on(AbilityId::VENOMOUS_GALE, axe_pos)
        .until_cast();
    s.wait_for_effect(axe, EffectId::VENOMANCER_VENOMOUS_GALE, secs(1.5));

    s.hero(axe).set_pools(10, 100);
    let mark = s.checkpoint();
    s.hero(lion).attack(axe);
    let axe_for_lion = s.entity_of(lion, axe).unwrap();
    let lion_self = s.view(lion).id;
    s.wait_until(secs(1.5), "Lion swings to deny Venomous-Galed Axe", |s| {
        s.events_for(lion).since(mark).raw().iter().any(|ev| {
            matches!(
                ev.kind,
                EventKind::AttackLaunched { attacker, target }
                    if attacker == lion_self && target == Some(axe_for_lion)
            )
        })
    });
}
