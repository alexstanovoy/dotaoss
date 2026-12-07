//! Protocol-only causal E2E tests for Void Spirit (`npc_dota_hero_void_spirit`).

use bota_core::exact_attack_speed;
use bota_proto::{
    AbilityId, BarrierKind, ControlKind, DamageKind, EffectId, Fixed, HeroId, ItemId, ModifierSpec,
    TalentSlot, Target, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, secs};

fn eastward(origin: Vec2) -> Target {
    Target::Vector {
        start: origin,
        end: origin + Vec2::from_ints(100, 0),
    }
}

#[test]
fn void_spirit_spawn_stats_and_intrinsic_edge_innate() {
    let (mut s, [vs, _foe]) =
        TestServer::arena_duel_facing(HeroId::VOID_SPIRIT, HeroId::PUDGE, 500);
    let (s1_armor, s1_mr, s1_as, s1_dmg) = {
        let st = s.view(vs);
        assert_eq!(st.attributes.strength, Fixed::from_int(22));
        assert_eq!(st.attributes.agility, Fixed::from_int(22));
        assert_eq!(st.attributes.intelligence, Fixed::from_int(24));
        assert_eq!(st.move_speed, Fixed::from_int(290));
        (
            st.armor,
            st.magic_resist,
            exact_attack_speed(st.as_view()),
            st.attack_damage_min,
        )
    };

    s.apply_silver_edge_break(vs);
    let broken = s.view(vs);
    assert_eq!(s1_armor, broken.armor);
    assert_eq!(s1_mr, broken.magic_resist);
    assert_fixed_near(
        s1_as - exact_attack_speed(broken.as_view()),
        Fixed::from_ratio(66, 10),
        bota_proto::Fixed { raw: 66 },
        "Intrinsic Edge AS bonus",
    );
    assert_eq!(s1_dmg - broken.attack_damage_min, 5);
}

#[test]
fn aether_remnant_cast_range_pull_damage_shard_creeps_watch_sight_status_resist_and_reset() {
    // 1. Cast range check while rooted: 4000u out of range, 300u succeeds.
    let (mut s, [vs, foe]) = TestServer::arena_duel_facing(HeroId::VOID_SPIRIT, HeroId::PUDGE, 400);
    s.hero(vs)
        .level(15)
        .learn(AbilityId::AETHER_REMNANT, 4)
        .talent(TalentSlot(2)) // L15L +65 impact damage
        .control(vs, ControlKind::Root, secs(15.0));
    s.disarm_all(&[vs, foe], secs(30.0));

    let m_far = s.checkpoint();
    s.hero(vs).cast_on(
        AbilityId::AETHER_REMNANT,
        Target::Vector {
            start: ARENA_WEST + Vec2::from_ints(4000, 0),
            end: ARENA_WEST + Vec2::from_ints(5350, 0),
        },
    );
    s.advance(secs(0.6));
    assert!(
        !s.events_for(vs)
            .since(m_far)
            .casts()
            .by_seat(vs)
            .ability(AbilityId::AETHER_REMNANT)
            .any(),
        "Aether Remnant at 4000u exceeds cast range while rooted"
    );

    // 2. Pulls enemy hero and deals 223 post-MR damage (240 + 65 through 27% MR).
    let foe_start = ARENA_WEST + Vec2::from_ints(400, -200);
    let rem_pos = ARENA_WEST + Vec2::from_ints(0, -200);
    s.hero(foe).at(foe_start);
    let m_hit = s.checkpoint();
    s.hero(vs)
        .cast_on(AbilityId::AETHER_REMNANT, eastward(rem_pos))
        .until_cast_within(secs(1.0));
    s.wait_for_effect(foe, EffectId::AETHER_REMNANT_PULL, secs(1.5));
    assert_eq!(
        s.events_for(vs)
            .since(m_hit)
            .damaged(foe)
            .by_ability(AbilityId::AETHER_REMNANT)
            .amounts(),
        vec![223]
    );
    s.advance(secs(0.5));
    assert!(
        s.view(foe).pos.distance_squared(rem_pos) < foe_start.distance_squared(rem_pos),
        "Aether Remnant must pull enemy toward remnant"
    );

    // ResetHero cleans up live pull immediately.
    s.hero(vs).reset_hero();
    assert!(!s.view(foe).has_effect(EffectId::AETHER_REMNANT_PULL));

    // 3. Shard: passes through creeps dealing 60 per 0.5s tick without consuming remnant.
    let (mut s2, [vs2, _foe2]) =
        TestServer::arena_duel_facing(HeroId::VOID_SPIRIT, HeroId::PUDGE, 1200);
    s2.hero(vs2)
        .level(10)
        .learn(AbilityId::AETHER_REMNANT, 4)
        .shard();
    let creep = s2.spawn_demo_melee_creep(vs2, Team::Dire, ARENA_WEST + Vec2::from_ints(350, 0));
    let m_cr = s2.checkpoint();
    s2.hero(vs2)
        .cast_on(
            AbilityId::AETHER_REMNANT,
            eastward(ARENA_WEST + Vec2::from_ints(200, 0)),
        )
        .until_cast_within(secs(1.0));
    s2.advance(secs(1.9));
    let creep_hits = s2
        .events_for(vs2)
        .since(m_cr)
        .damaged_unit(creep.id())
        .by_ability(AbilityId::AETHER_REMNANT)
        .amounts();
    assert!(
        creep_hits.len() >= 2 && creep_hits.iter().all(|&d| d == 60),
        "Shard remnant deals 60 per 0.5s tick without consuming on creeps, got {creep_hits:?}"
    );

    // 4. Watch path reveals invisible enemy hero in fog of war, excludes enemy Observer Ward.
    let (mut sf, [vsf, foef]) =
        TestServer::arena_duel_fog(HeroId::VOID_SPIRIT, HeroId::PUDGE, 1850);
    sf.hero(vsf)
        .level(10)
        .learn(AbilityId::AETHER_REMNANT, 1)
        .shard();
    let origin = ARENA_WEST + Vec2::from_ints(300, 0);
    let hidden_at = origin + Vec2::from_ints(200, 125);
    let map = bota_core::map_of(bota_core::DOTA_ID);
    let ward_at = [(0, 60), (60, 0), (0, -60), (-60, 0), (80, 60)]
        .into_iter()
        .map(|(dx, dy)| hidden_at + Vec2::from_ints(dx, dy))
        .find(|&p| bota_core::ward_placement_allowed(map, p))
        .unwrap_or(hidden_at + Vec2::from_ints(0, 60));
    sf.hero(foef).at(hidden_at).item("item_invis_sword");
    sf.hero(foef)
        .item(ItemId::OBSERVER_WARD)
        .use_item_on(ItemId::OBSERVER_WARD, ward_at)
        .until_cast_within(secs(1.0));
    sf.hero(foef)
        .use_item("item_invis_sword")
        .until_cast_within(secs(1.0));
    sf.wait_until(secs(1.0), "foe invisible", |srv| {
        srv.view(foef).is_invisible()
    });
    sf.hero(vsf)
        .cast_on(AbilityId::AETHER_REMNANT, eastward(origin))
        .until_cast_within(secs(1.0));
    sf.hero(vsf).at(ARENA_WEST + Vec2::from_ints(-3000, 0));
    sf.wait_until(
        secs(1.2),
        "Aether Remnant watch path reveals invisible hero",
        |srv| srv.entity_of(vsf, foef).is_some(),
    );
    assert!(
        !sf.view_of(vsf)
            .units
            .iter()
            .any(|u| u.team == Team::Dire && u.kind == bota_proto::UnitKind::Ward),
        "Aether Remnant True Sight must NOT reveal enemy Observer Wards"
    );

    // 5. Status resistance halves Aether Remnant pull duration (1.6s -> 0.8s) cleanly.
    let (mut sr, [vsr, foer]) =
        TestServer::arena_duel_facing(HeroId::VOID_SPIRIT, HeroId::PUDGE, 400);
    sr.hero(vsr).level(10).learn(AbilityId::AETHER_REMNANT, 4);
    sr.hero(vsr).apply_modifier(
        foer,
        ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    sr.disarm_all(&[vsr, foer], secs(10.0));
    sr.hero(vsr)
        .cast_on(
            AbilityId::AETHER_REMNANT,
            eastward(ARENA_WEST + Vec2::from_ints(200, 0)),
        )
        .until_cast_within(secs(1.0));
    sr.wait_for_effect(foer, EffectId::AETHER_REMNANT_PULL, secs(1.5));
    let rem_dur = sr
        .view(foer)
        .effect_duration(EffectId::AETHER_REMNANT_PULL)
        .expect("pull duration");
    assert!(
        rem_dur >= secs(0.7) && rem_dur <= secs(0.9),
        "50% status resist halves 1.6s pull to ~0.8s, got {rem_dur:?}"
    );
    sr.wait_for_effect_end(foer, EffectId::AETHER_REMNANT_PULL, secs(1.2));
}

#[test]
fn dissimilate_banishes_steers_portals_outer_ring_l25l_root_and_disjoints() {
    let (mut s, [vs, foe]) = TestServer::arena_duel_facing(HeroId::VOID_SPIRIT, HeroId::PUDGE, 520);
    s.hero(vs)
        .level(25)
        .learn(AbilityId::DISSIMILATE, 4)
        .talent(TalentSlot(5)) // L20R outer ring (13 portals)
        .talent(TalentSlot(6)); // L25L 2.0s root
    s.disarm_all(&[vs, foe], secs(15.0));
    let origin = s.view(vs).pos;
    let rad = (f64::from(s.view(vs).facing.brads) * std::f64::consts::TAU) / 65_536.0;
    let east_portal = origin
        + Vec2::from_ints(
            (520.0 * rad.cos()).round() as i32,
            (520.0 * rad.sin()).round() as i32,
        );
    s.hero(foe).at(east_portal + Vec2::from_ints(0, 150));
    let mark = s.checkpoint();
    s.hero(vs)
        .cast(AbilityId::DISSIMILATE)
        .until_cast_within(secs(1.0));
    assert!(s.view(vs).has_effect(EffectId::DISSIMILATE_PHASE));
    assert!(s.view(vs).is_out_of_game());

    // Steer exit portal to east ring portal (520, 0) near foe.
    s.hero(vs).move_to(east_portal);
    s.wait_for_effect_end(vs, EffectId::DISSIMILATE_PHASE, secs(2.0));
    assert!(!s.view(vs).is_out_of_game());
    assert!(
        s.view(vs).pos.within(east_portal, Fixed::from_int(16)),
        "Void Spirit must emerge at steered east portal"
    );
    assert_eq!(
        s.events_for(vs)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::DISSIMILATE)
            .amounts(),
        vec![252]
    );
    assert!(s.view(foe).has_effect(EffectId::DISSIMILATE_ROOT));
    assert!(s.view(foe).is_rooted());

    // Dissimilate disjoints incoming Storm Hammer.
    let (mut sd, [vsd, sven]) =
        TestServer::arena_duel_facing(HeroId::VOID_SPIRIT, HeroId::SVEN, 440);
    sd.hero(vsd).level(1).learn(AbilityId::DISSIMILATE, 1);
    sd.hero(sven).level(1).learn(AbilityId::STORM_BOLT, 1);
    sd.disarm_all(&[vsd, sven], secs(15.0));
    let md = sd.checkpoint();
    sd.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, vsd)
        .until_cast_within(secs(1.0));
    assert!(!sd.view_of(vsd).projectiles.is_empty());
    sd.hero(vsd)
        .cast(AbilityId::DISSIMILATE)
        .until_cast_within(secs(1.0));
    sd.wait_for_effect_end(vsd, EffectId::DISSIMILATE_PHASE, secs(2.0));
    assert_eq!(
        sd.events_for(vsd)
            .since(md)
            .damaged(vsd)
            .by_ability(AbilityId::STORM_BOLT)
            .total(),
        0,
        "Dissimilate must disjoint Storm Hammer"
    );
}

#[test]
fn resonant_pulse_barrier_scaling_scepter_charges_silence_and_old_pulse_origin() {
    let (mut s, [vs, foe]) = TestServer::arena_duel_facing(HeroId::VOID_SPIRIT, HeroId::PUDGE, 250);
    s.hero(vs)
        .level(15)
        .learn(AbilityId::RESONANT_PULSE, 4)
        .talent(TalentSlot(0)) // L10L +40 damage
        .talent(TalentSlot(3)) // L15R +20% barrier
        .scepter();
    s.disarm_all(&[vs, foe], secs(15.0));
    assert_eq!(s.view(vs).ability(AbilityId::RESONANT_PULSE).charges, 2);

    let mark = s.checkpoint();
    s.hero(vs)
        .cast(AbilityId::RESONANT_PULSE)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(foe, EffectId::RESONANT_PULSE_SILENCE, secs(1.5));
    assert_eq!(s.view(vs).ability(AbilityId::RESONANT_PULSE).charges, 1);
    assert_eq!(
        s.events_for(vs)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::RESONANT_PULSE)
            .amounts(),
        vec![183]
    );
    assert!(s.view(vs).has_effect(EffectId::RESONANT_PULSE_BARRIER));
    assert!(s.view(foe).is_silenced());

    // Physical damage is absorbed by Resonant Pulse barrier.
    let hp0 = s.view(vs).hp;
    s.hero(foe).damage_on(vs, 150, DamageKind::Physical);
    assert_eq!(
        s.view(vs).hp,
        hp0,
        "Resonant Pulse barrier absorbs Physical"
    );

    // Old Resonant Pulse keeps its origin and cannot credit the new cast's barrier.
    let (mut s2, [vs2, foe2]) =
        TestServer::arena_duel_facing(HeroId::VOID_SPIRIT, HeroId::PUDGE, 420);
    s2.hero(vs2)
        .level(12)
        .learn(AbilityId::RESONANT_PULSE, 1)
        .scepter();
    s2.disarm_all(&[vs2, foe2], secs(15.0));
    let m2 = s2.checkpoint();
    s2.hero(vs2)
        .cast(AbilityId::RESONANT_PULSE)
        .until_cast_within(secs(1.0));
    s2.hero(vs2).at(ARENA_WEST + Vec2::from_ints(-1500, 0));
    s2.hero(vs2).refresh_hero(true, false);
    s2.hero(vs2)
        .cast(AbilityId::RESONANT_PULSE)
        .until_cast_within(secs(1.0));
    s2.advance(secs(3.0));
    assert_eq!(
        s2.events_for(vs2)
            .since(m2)
            .damaged(foe2)
            .by_ability(AbilityId::RESONANT_PULSE)
            .amounts(),
        vec![44]
    );
    assert_eq!(
        s2.view(vs2)
            .barrier_remaining(EffectId::RESONANT_PULSE_BARRIER),
        40,
        "old pulse returning cannot credit new barrier (stays at base 40)"
    );
    let _ = BarrierKind::Physical;
}

#[test]
fn astral_step_charges_dash_slow_pop_crit_no_cleave_purge_unseen_and_reset() {
    let (mut s, [vs, foe, secondary]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::VOID_SPIRIT)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::ASTRAL_STEP, 3)
                .talent(TalentSlot(4)) // L20L -3s restore
                .talent(TalentSlot(7)) // L25R 140% crit
                .item(ItemId::DESOLATOR)
                .item(ItemId::BATTLE_FURY),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(450, 350)),
        ])
        .build();
    s.disarm_all(&[vs, foe, secondary], secs(30.0));
    assert_eq!(s.view(vs).ability(AbilityId::ASTRAL_STEP).charges, 2);

    let dest = ARENA_WEST + Vec2::from_ints(800, 0);
    let sec_hp0 = s.view(secondary).hp;
    let mark = s.checkpoint();
    s.hero(vs)
        .cast_on(AbilityId::ASTRAL_STEP, dest)
        .until_cast_within(secs(1.0));

    assert_eq!(s.view(vs).ability(AbilityId::ASTRAL_STEP).charges, 1);
    assert!(s.view(vs).pos.within(dest, Fixed::from_int(2)));
    assert!(s.view(foe).has_effect(EffectId::ASTRAL_STEP_DEBUFF));
    assert_eq!(
        s.view(foe).move_speed,
        Fixed::from_int(100),
        "80% slow clamps Pudge at 100 MS floor"
    );
    // Desolator armor corruption applied on Astral Step crit, Battle Fury does NOT cleave secondary.
    assert!(s.view(foe).has_effect(EffectId::DESOLATOR_CORRUPTION));
    assert_eq!(
        s.view(secondary).hp,
        sec_hp0,
        "Astral Step attack must NOT cleave"
    );

    // Delayed pop detonates after 1.25s for 241 Magical damage (330 through 27% MR).
    let mark_pop = s.checkpoint();
    s.wait_for_effect_end(foe, EffectId::ASTRAL_STEP_DEBUFF, secs(2.0));
    assert_eq!(
        s.events_for(vs)
            .since(mark_pop)
            .damaged(foe)
            .by_ability(AbilityId::ASTRAL_STEP)
            .amounts(),
        vec![241]
    );
    assert!(s.events_for(vs).since(mark).damaged(foe).total() > 350);

    // Dispelling Astral Step mark pops it immediately once and does NOT pop again later!
    s.hero(foe).set_pools(100, 100);
    s.hero(vs)
        .cast_on(AbilityId::ASTRAL_STEP, ARENA_WEST)
        .until_cast_within(secs(1.0));
    assert!(s.view(foe).has_effect(EffectId::ASTRAL_STEP_DEBUFF));
    let m_purge = s.checkpoint();
    s.basic_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::ASTRAL_STEP_DEBUFF));
    assert_eq!(
        s.events_for(vs)
            .since(m_purge)
            .damaged(foe)
            .by_ability(AbilityId::ASTRAL_STEP)
            .amounts(),
        vec![241],
        "purging Astral Step pops mark immediately once"
    );
    let m_after_purge = s.checkpoint();
    s.advance(secs(1.5));
    assert_eq!(
        s.events_for(vs)
            .since(m_after_purge)
            .damaged(foe)
            .by_ability(AbilityId::ASTRAL_STEP)
            .total(),
        0
    );

    // ResetHero removes live Astral Mark and restores charges.
    s.hero(foe).set_pools(100, 100);
    s.hero(vs)
        .refresh_hero(true, true)
        .cast_on(AbilityId::ASTRAL_STEP, dest)
        .until_cast_within(secs(1.0));
    assert!(s.view(foe).has_effect(EffectId::ASTRAL_STEP_DEBUFF));
    s.hero(vs).reset_hero();
    assert!(!s.view(foe).has_effect(EffectId::ASTRAL_STEP_DEBUFF));

    // Aiming Astral Step at an unseen invisible unit does NOT dash or spend a charge.
    let (mut sf, [vsf, foef]) = TestServer::arena_duel_fog(HeroId::VOID_SPIRIT, HeroId::PUDGE, 400);
    sf.hero(vsf).level(25).learn(AbilityId::ASTRAL_STEP, 3);
    let foe_id = sf.entity_of(vsf, foef).unwrap();
    sf.hero(foef).item("item_invis_sword");
    sf.hero(foef)
        .use_item("item_invis_sword")
        .until_cast_within(secs(1.0));
    sf.wait_until(secs(1.0), "foe unseen", |srv| {
        srv.entity_of(vsf, foef).is_none()
    });
    let start_pos = sf.view(vsf).pos;
    sf.hero(vsf)
        .try_cast_on(AbilityId::ASTRAL_STEP, foe_id)
        .expect_any_rejected();
    assert_eq!(sf.view(vsf).pos, start_pos);
    assert_eq!(sf.view(vsf).ability(AbilityId::ASTRAL_STEP).charges, 2);
}

#[test]
fn void_spirit_shard_aether_remnant_true_sight_covers_gaze_segment() {
    use bota_core::{DOTA_ID, move_towards};
    use bota_proto::{AbilityId, AbilitySlot, Fixed, HeroId, Order, Target, Vec2};
    use bota_testkit::{SeatSpec, TestServer, ms, secs};
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    // VIS-05: Void Spirit Shard Aether Remnant True Sight covers gaze segment (620u from origin).
    let (mut srv5, [vs, riki5]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::VOID_SPIRIT)
                .at(RIVER)
                .level(7)
                .learn(AbilityId::AETHER_REMNANT, 4)
                .shard(),
            SeatSpec::dire(HeroId::RIKI)
                .at(RIVER + Vec2::from_ints(565, -565))
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1),
        ])
        .build();
    srv5.advance(secs(5.0));
    let riki_pos = srv5.view(riki5).pos;
    let rem_start = move_towards(riki_pos, RIVER, Fixed::from_int(620));
    srv5.hero(vs)
        .at(move_towards(rem_start, RIVER, Fixed::from_int(200)));
    srv5.advance(ms(100));
    assert!(!srv5.can_see_seat(vs, riki5));
    let rem_slot = srv5
        .view(vs)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::AETHER_REMNANT)
        .map(|i| AbilitySlot(i as u8))
        .unwrap();
    srv5.hero(vs).order(Order::Cast {
        slot: rem_slot,
        target: Target::Vector {
            start: rem_start,
            end: riki_pos,
        },
    });
    srv5.advance(ms(700));
    srv5.hero(vs).at(Vec2::from_ints(3000, 3000));
    srv5.advance(ms(500));
    assert!(
        srv5.can_see_seat(vs, riki5),
        "VIS-05: Aether Remnant Shard True Sight reveals invisible Riki near gaze segment end"
    );
}

#[test]
fn void_spirit_shard_aether_remnant_creep_burn_deals_50_pct_per_second() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::CreepTier;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [vs, _axe]) = TestServer::arena_duel_at(HeroId::VOID_SPIRIT, HeroId::AXE, 1500);
    s.hero(vs)
        .level(8)
        .learn(AbilityId::AETHER_REMNANT, 4)
        .item("item_aghanims_shard")
        .control(vs, ControlKind::Disarm, secs(6.0));
    let creep_pos = east(ARENA_WEST, 600);
    let creep = s.spawn_demo_lane_creep(
        vs,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        creep_pos,
    );
    s.hero(vs).stun(creep, secs(6.0));
    let hp0 = s.unit_view(creep).hp;
    s.hero(vs).cast_vector(
        AbilityId::AETHER_REMNANT,
        east(creep_pos, -100),
        east(creep_pos, 200),
    );
    s.wait_until(secs(2.0), "first burn tick", |s| {
        s.unit_view(creep).hp < hp0
    });
    assert_eq!(hp0 - s.unit_view(creep).hp, 60);
}

/// H3-266 (M6): `void_spirit_astral_step` instant attacks MUST NOT cleave.
/// Live Dota 7.42a Run 2: `vs_primary_dmg = 517, vs_secondary_cleave = 0`.
#[test]
fn void_spirit_astral_step_instant_attacks_do_not_cleave() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [vs, axe1, axe2]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::BATTLE_FURY),
        // Primary Axe on Astral Step path; secondary Axe behind landing inside Battle Fury cone.
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(26),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(500, 0))
            .level(26),
    ])
    .preset(RulePreset::SoloMid)
    .seed(20)
    .build();

    let sec_hp_before = s.view(axe2).hp;
    s.hero(vs)
        .cast_on(AbilityId::ASTRAL_STEP, RIVER + Vec2::from_ints(220, 0))
        .until_damage_on(axe1);
    assert!(
        s.view(axe1).hp < s.view(axe1).max_hp,
        "precondition: Astral Step must hit primary Axe"
    );
    assert_eq!(
        s.view(axe2).hp,
        sec_hp_before,
        "Dota 7.42a: Astral Step instant attacks must NOT cleave onto secondary enemy"
    );
}
