//! Causal, protocol-only E2E tests for Ancient Apparition.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, Aim, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, ItemId,
    ModifierSpec, Order, StatusFlags, TalentSlot, Target, Team,
};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east, dist_units, east};

use dotaoss_scenarios::helpers::{ab_hits, duel, pvs_pudge, vs_pudge, wait_ab_hits};

fn aa(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    pvs_pudge(HeroId::ANCIENT_APPARITION, dx, lvl, skills)
}

#[test]
fn cold_feet_slows_dots_and_freezes_stationary_target() {
    let (mut s, [a, foe]) = aa(500, 25, &[(Ab::COLD_FEET, 4)]);
    let (hp0, ms0) = (s.view(foe).hp, s.view(foe).move_speed.to_int());
    s.hero(a)
        .cast_on(Ab::COLD_FEET, foe)
        .until_effect(foe, Ef::COLD_FEET);
    assert_eq!(s.view(foe).move_speed.to_int(), ms0 * 90 / 100);
    s.wait_effect(foe, Ef::COLD_FEET_FREEZE);
    s.expect_status(foe, StatusFlags::STUNNED);
    assert!(hp0 - s.view(foe).hp > 150);
}

#[test]
fn cold_feet_breaks_when_target_moves_past_break_distance() {
    let (mut s, [a, foe]) = aa(500, 25, &[(Ab::COLD_FEET, 4)]);
    s.hero(a)
        .cast_on(Ab::COLD_FEET, foe)
        .until_effect(foe, Ef::COLD_FEET);
    let pos = s.view(foe).pos;
    s.hero(foe).at(east(pos, 950));
    s.wait_effect_end(foe, Ef::COLD_FEET);
    s.advance(4.3.s());
    s.expect_no_effect(foe, Ef::COLD_FEET_FREEZE);
}

#[test]
fn cold_feet_l20_leashes_and_l25_hits_aoe() {
    let (mut s, [a, foe]) = aa(500, 25, &[(Ab::COLD_FEET, 4)]);
    s.hero(a).talent(TalentSlot(4)).talent(TalentSlot(7));
    let fpos = s.view(foe).pos;
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, east(fpos, 250));
    s.hero(a)
        .cast_on(Ab::COLD_FEET, fpos)
        .until_effect(foe, Ef::COLD_FEET);
    s.expect_status(foe, StatusFlags::LEASHED);
    s.expect_effect(creep, Ef::COLD_FEET);
}

#[test]
fn cold_feet_is_blocked_by_linkens_sphere() {
    let (mut s, [a, foe]) = aa(500, 25, &[(Ab::COLD_FEET, 4)]);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(a).cast_on(Ab::COLD_FEET, foe).until_cast();
    s.expect_no_effect(foe, Ef::COLD_FEET);
}

#[test]
fn aoe_cold_feet_talent_does_not_trigger_linkens_sphere() {
    let (mut s, [a, axe]) = duel(
        HeroId::ANCIENT_APPARITION,
        HeroId::AXE,
        300,
        25,
        &[(Ab::COLD_FEET, 4)],
    );
    s.hero(a).talent(TalentSlot(7));
    s.hero(axe).item(ItemId::LINKENS_SPHERE).disarm_self(10.s());
    s.hero(a)
        .cast_on(Ab::COLD_FEET, axe)
        .until_effect(axe, Ef::COLD_FEET);
    assert!(s.view(axe).item_ready(ItemId::LINKENS_SPHERE));
}

#[test]
fn cold_feet_is_reflected_by_lotus_orb() {
    let (mut s, [a, foe]) = aa(500, 25, &[(Ab::COLD_FEET, 4)]);
    s.activate_lotus(foe);
    s.hero(a)
        .cast_on(Ab::COLD_FEET, foe)
        .until_effect(foe, Ef::COLD_FEET);
    s.expect_effect(a, Ef::COLD_FEET);
}

#[test]
fn cold_feet_dot_and_freeze_attach_through_bkb() {
    let (mut s, [a, foe]) = aa(500, 25, &[(Ab::COLD_FEET, 4)]);
    s.hero(foe).spell_immune(10.s());
    let hp0 = s.view(foe).hp;
    s.hero(a)
        .cast_on(Ab::COLD_FEET, foe)
        .until_effect(foe, Ef::COLD_FEET_FREEZE);
    assert!(s.view(foe).hp < hp0);
}

#[test]
fn ice_vortex_slow_mr_drag_dot_and_bkb() {
    let (mut s, [a, foe]) = aa(400, 10, &[(Ab::ICE_VORTEX, 4)]);
    let (p0, hp0, ms0, mr0) = (
        s.view(foe).pos,
        s.view(foe).hp,
        s.view(foe).move_speed.to_int(),
        s.view(foe).magic_resist_bp(),
    );
    s.hero(a)
        .cast_on(Ab::ICE_VORTEX, east(p0, 180))
        .until_effect(foe, Ef::ICE_VORTEX);
    s.advance(1.5.s());
    assert_eq!(s.view(foe).move_speed.to_int(), ms0 * 75 / 100);
    // Vortex increases the unresisted share by 20%, in whole basis points.
    assert_eq!(
        s.view(foe).magic_resist_bp(),
        10_000 - (10_000 - mr0) * 120 / 100
    );
    assert!(s.view(foe).hp < hp0 && s.view(foe).pos == p0);

    let (mut s2, [a2, f2]) = aa(400, 10, &[(Ab::ICE_VORTEX, 4)]);
    s2.hero(f2).spell_immune(10.s());
    let (p2, hp2) = (s2.view(f2).pos, s2.view(f2).hp);
    s2.hero(a2)
        .cast_on(Ab::ICE_VORTEX, east(p2, 150))
        .until_damage_on(f2);
    assert!(s2.view(f2).hp < hp2 && s2.view(f2).pos == p2);
}

#[test]
fn chilling_touch_manual_autocast_range_scepter_zero_cd_and_miss_safety() {
    let (mut s, [a, foe]) = vs_pudge(
        HeroId::ANCIENT_APPARITION,
        780,
        15,
        &[(Ab::CHILLING_TOUCH, 4)],
    );
    s.hero(a).toggle_auto(Ab::CHILLING_TOUCH);
    assert_eq!(s.view(a).attack_range.to_int(), 675 + 150);
    s.hero(a).talent(TalentSlot(1));
    assert_eq!(s.view(a).attack_range.to_int(), 675 + 150 + 300);
    s.hero(a).toggle_auto(Ab::CHILLING_TOUCH);

    let hp0 = s.view(foe).hp;
    s.hero(a)
        .cast_on(Ab::CHILLING_TOUCH, foe)
        .until_effect(foe, Ef::CHILLING_TOUCH_SLOW);
    assert!(hp0 - s.view(foe).hp > 120);

    s.hero(a)
        .scepter()
        .refresh_hero(true, true)
        .cast_on(Ab::CHILLING_TOUCH, foe)
        .until_cast();
    assert_eq!(
        s.view(a).ability_cooldown_remaining(Ab::CHILLING_TOUCH),
        0.s()
    );

    // 100% evasion (Windrun) prevents Chilling Touch bonus damage and slow.
    let (mut s2, [a2, wr]) = duel(
        HeroId::ANCIENT_APPARITION,
        HeroId::WINDRUNNER,
        780,
        15,
        &[(Ab::CHILLING_TOUCH, 4)],
    );
    s2.hero(wr)
        .level(7)
        .learn(Ab::WINDRUN, 4)
        .cast(Ab::WINDRUN)
        .until_cast();
    let (hp_m, m) = (s2.view(wr).hp, s2.checkpoint());
    s2.hero(a2).cast_on(Ab::CHILLING_TOUCH, wr);
    s2.wait_until(2.s(), "Chilling Touch misses", |s| {
        s.events_for(a2).since(m).misses().by(a2).any()
    });
    assert!(s2.view(wr).hp >= hp_m);
    s2.expect_no_effect(wr, Ef::CHILLING_TOUCH_SLOW);
}

#[test]
fn bone_chill_innate_str_loss_scepter_talent_slow_and_break() {
    let (mut s, [a, foe]) = aa(400, 15, &[(Ab::COLD_FEET, 4)]);
    s.hero(a).scepter().talent(TalentSlot(3));
    let (str0, ms0) = (s.view(foe).attributes.strength, s.view(foe).move_speed);
    s.hero(a)
        .cast_on(Ab::COLD_FEET, foe)
        .until_effect(foe, Ef::BONE_CHILL_DEBUFF);
    assert!(s.view(foe).attributes.strength < str0 && s.view(foe).move_speed < ms0);

    let (mut s2, [a2, f2]) = aa(400, 15, &[(Ab::COLD_FEET, 4)]);
    s2.break_passives(a2, 5.s());
    s2.hero(a2).cast_on(Ab::COLD_FEET, f2).until_hit_on(f2);
    s2.expect_no_effect(f2, Ef::BONE_CHILL_DEBUFF);
}

#[test]
fn ice_blast_shard_applies_cold_feet_freeze_and_blocks_salve_heal() {
    let (mut s, [a, foe]) = aa(600, 25, &[(Ab::COLD_FEET, 4), (Ab::ICE_BLAST, 3)]);
    s.hero(a).shard();
    s.hero(foe).item(ItemId::HEALING_SALVE);
    let target = s.view(foe).pos;
    s.hero(a).cast_on(Ab::ICE_BLAST, target).until_cast();
    s.advance(0.4.s());
    s.hero(a)
        .cast(Ab::ICE_BLAST_RELEASE)
        .until_effect(foe, Ef::COLD_FEET_FREEZE);
    s.expect_effect(foe, Ef::ICE_BLAST);
    assert_eq!(s.view(foe).hp_regen, Fixed::ZERO);

    s.wait_effect_end(foe, Ef::COLD_FEET_FREEZE);
    s.expect_effect(foe, Ef::ICE_BLAST);
    let hp_f = s.view(foe).hp;
    s.hero(foe)
        .use_item_on(ItemId::HEALING_SALVE, foe)
        .until_cast();
    s.advance(0.4.s());
    assert!(s.view(foe).hp <= hp_f);
}

#[test]
fn ice_blast_pierces_bkb_and_shatters_below_threshold() {
    let (mut s, [a, foe]) = aa(600, 25, &[(Ab::ICE_BLAST, 3)]);
    s.hero(foe).spell_immune(10.s()).set_pools(10, 100);
    let target = s.view(foe).pos;
    s.hero(a).cast_on(Ab::ICE_BLAST, target).until_cast();
    s.advance(0.4.s());
    s.hero(a).cast(Ab::ICE_BLAST_RELEASE).until_death_of(foe);
}

#[test]
fn ice_blast_reset_hero_clears_tracer_and_ice_vortex_zone() {
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(25)
            .skills(&[(Ab::ICE_VORTEX, 4), (Ab::ICE_BLAST, 3)]),
        Seat::dire(HeroId::PUDGE).east(600).held(),
    ])
    .facing_each_other()
    .build();
    let pos = s.view(foe).pos;
    s.hero(a)
        .cast_on(Ab::ICE_VORTEX, pos)
        .until_effect(foe, Ef::ICE_VORTEX)
        .cast_on(Ab::ICE_BLAST, pos)
        .until_cast();
    assert!(s.view(a).try_ability(Ab::ICE_BLAST_RELEASE).is_some());
    s.hero(a).reset_hero();
    s.wait_effect_end(foe, Ef::ICE_VORTEX);
    assert!(s.view(a).try_ability(Ab::ICE_BLAST_RELEASE).is_none());
}

#[test]
fn frostbitten_blocks_healing_and_regen_through_debuff_immunity() {
    let (mut s, [a, foe]) = aa(600, 18, &[(Ab::ICE_BLAST, 3)]);
    s.hero(foe).item("item_cheese");
    s.activate_bkb(foe);
    let pos = s.view(foe).pos;
    s.hero(a).cast_on(Ab::ICE_BLAST, pos).until_cast();
    s.advance(0.4.s());
    s.hero(a)
        .cast(Ab::ICE_BLAST_RELEASE)
        .until_effect(foe, Ef::ICE_BLAST);
    s.wait_until(2.s(), "Ice Blast DoT through BKB", |s| {
        s.view(foe).hp < s.view(foe).max_hp
    });
    s.expect_status(foe, StatusFlags::DEBUFF_IMMUNE);
    assert_eq!(s.view(foe).hp_regen, Fixed::ZERO);
    let hp = s.view(foe).hp;
    assert!(hp > 0 && hp < s.view(foe).max_hp);
    s.hero(foe).use_item("item_cheese").until_cast();
    assert_eq!(s.view(foe).hp, hp);
}

#[test]
fn ice_blast_release_is_synced_without_spending_a_skill_point() {
    let (mut s, [a, foe]) = aa(600, 6, &[]);
    assert!(s.view(a).try_ability(Ab::ICE_BLAST_RELEASE).is_none());
    for (ab, n) in [(Ab::COLD_FEET, 3), (Ab::ICE_VORTEX, 2), (Ab::ICE_BLAST, 1)] {
        let slot = s.view(a).ability_slot(ab);
        for _ in 0..n {
            s.hero(a).order(Order::Learn { slot });
        }
    }
    assert_eq!(
        (
            s.view(a).ability_level(Ab::ICE_BLAST),
            s.view(a).ability(Ab::ICE_VORTEX).learnable
        ),
        (Some(1), Some(false))
    );
    let target = s.view(foe).pos;
    s.hero(a).cast_on(Ab::ICE_BLAST, target).until_cast();
    assert_eq!(s.view(a).ability_level(Ab::ICE_BLAST_RELEASE), Some(1));
    s.hero(a).cast(Ab::ICE_BLAST_RELEASE).until_cast();
}

#[test]
fn scepter_chilling_touch_manual_cast_waits_for_attack_windup_and_cooldown() {
    let (mut s, [a, foe]) = vs_pudge(
        HeroId::ANCIENT_APPARITION,
        780,
        15,
        &[(Ab::CHILLING_TOUCH, 4)],
    );
    s.hero(a).scepter();
    let mp0 = s.view(a).mana;
    s.hero(a).cast_on(Ab::CHILLING_TOUCH, foe);
    s.advance(100.ms());
    assert!(s.view(a).mana >= mp0);
    s.wait_until(0.7.s(), "1st attack spends mana", |s| s.view(a).mana < mp0);
    let mp1 = s.view(a).mana;
    s.hero(a).cast_on(Ab::CHILLING_TOUCH, foe);
    s.advance(350.ms());
    assert!(s.view(a).mana >= mp1);
    s.wait_until(1.5.s(), "2nd attack launches", |s| s.view(a).mana < mp1);
}

#[test]
fn chilling_touch_landed_bonus_damage_applies_one_bone_chill_stack() {
    let (mut s, [a, foe]) = vs_pudge(
        HeroId::ANCIENT_APPARITION,
        780,
        15,
        &[(Ab::CHILLING_TOUCH, 4)],
    );
    s.hero(a)
        .cast_on(Ab::CHILLING_TOUCH, foe)
        .until_effect(foe, Ef::BONE_CHILL_DEBUFF);
    assert_eq!(s.view(foe).effect_stacks(Ef::BONE_CHILL_DEBUFF), Some(1));
}

#[test]
fn chilling_touch_autocast_range_tracks_readiness_and_matches_manual_range() {
    let (mut s, [a, foe]) = vs_pudge(
        HeroId::ANCIENT_APPARITION,
        780,
        15,
        &[(Ab::CHILLING_TOUCH, 4)],
    );
    assert_eq!(s.view(a).attack_range.to_int(), 675);
    s.hero(a).toggle_auto(Ab::CHILLING_TOUCH);
    assert_eq!(s.view(a).attack_range.to_int(), 825);
    s.hero(a).attack(foe).until_launched();
    s.expect_cooldown(a, Ab::CHILLING_TOUCH);
    assert_eq!(s.view(a).attack_range.to_int(), 675);
    s.hero(a)
        .toggle_auto(Ab::CHILLING_TOUCH)
        .refresh_hero(true, true)
        .cast_on(Ab::CHILLING_TOUCH, foe)
        .until_effect(foe, Ef::CHILLING_TOUCH_SLOW);
}

#[test]
fn cold_feet_beats_follow_the_landing_and_deal_every_point_of_odd_dps_before_freeze() {
    let (mut s, [a, _]) = aa(1500, 25, &[(Ab::COLD_FEET, 1)]);
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_east(300));
    let m = s.checkpoint();
    s.hero(a)
        .cast_on(Ab::COLD_FEET, creep)
        .until_effect(creep, Ef::COLD_FEET);
    let landed = s.game_time();
    s.wait_effect(creep, Ef::COLD_FEET_FREEZE);
    let dt = s.game_time().saturating_sub(landed);
    s.expect_no_effect(creep, Ef::COLD_FEET);
    assert!((3980.ms()..=4100.ms()).contains(&dt), "dt={dt:?}");
    s.wait_effect_end(creep, Ef::COLD_FEET_FREEZE);
    let hits = ab_hits(&s, a, m, creep, Ab::COLD_FEET);
    assert_eq!(hits, [12, 13, 12, 13, 12, 13, 12, 13]);
    assert_eq!(hits.iter().sum::<i32>(), 100);
}

#[test]
fn an_autocast_chilling_touch_spends_soul_ring_mana_first() {
    let (mut s, [a, foe]) = vs_pudge(
        HeroId::ANCIENT_APPARITION,
        500,
        15,
        &[(Ab::CHILLING_TOUCH, 4)],
    );
    s.hero(a)
        .item("item_soul_ring")
        .toggle_auto(Ab::CHILLING_TOUCH);
    let max_mp = s.view(a).max_mana;
    s.hero(a).use_item("item_soul_ring").until_cast();
    assert_eq!(s.view(a).mana, max_mp + 170);
    s.hero(a)
        .attack(foe)
        .until_effect(foe, Ef::CHILLING_TOUCH_SLOW)
        .stop();
    s.advance(10.5.s());
    assert_eq!(s.view(a).mana, max_mp);
}

#[test]
fn l25_aoe_cold_feet_projects_point_aim_and_casts_at_ground_point() {
    let (mut s, [a, foe]) = aa(600, 25, &[(Ab::COLD_FEET, 4)]);
    assert_eq!(s.view(a).ability(Ab::COLD_FEET).aim, Aim::Unit);
    s.hero(a).talent(TalentSlot(7));
    assert_eq!(s.view(a).ability(Ab::COLD_FEET).aim, Aim::Point);
    let fpos = s.view(foe).pos;
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, east(fpos, 200));
    s.hero(a)
        .cast_on(Ab::COLD_FEET, east(fpos, 100))
        .until_effect(foe, Ef::COLD_FEET);
    s.expect_effect(creep, Ef::COLD_FEET);
}

#[test]
fn ancient_apparition_without_bone_chill_talent_does_not_mark_neutral() {
    let (mut s, [a, _]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION).learn(Ab::COLD_FEET, 1),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .with_spectator()
    .build();
    let (centaur, cpos) = s.spawn_camp_neutral(a, NeutralKind::CentaurOutrunner);
    s.hero(a).at(east(cpos, 180)).stop();
    assert!(
        s.hero(a)
            .cast_on(Ab::COLD_FEET, centaur)
            .until_hit_on(centaur)
            .damage_on(centaur)
            > 0
    );
    s.expect_no_effect(centaur, Ef::BONE_CHILL_DEBUFF);
}

#[test]
fn ancient_apparition_ice_blast_credits_ally_who_crosses_shatter_threshold() {
    let (mut s, [a, lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .max_abilities()
            .no_auto_attack()
            .refresh(),
        Seat::rad(HeroId::LINA)
            .offset(75, 150)
            .learn(Ab::DRAGON_SLAVE, 1),
        Seat::dire(HeroId::AXE).east(550),
    ])
    .build();
    let apos = s.view(axe).pos;
    s.hero(a).face_toward(apos).cast_on(Ab::ICE_BLAST, apos);
    s.advance(0.47.s());
    s.hero(a)
        .cast(Ab::ICE_BLAST_RELEASE)
        .until_effect(axe, Ef::ICE_BLAST);
    s.hero(axe).set_pools(20, 100);
    let (aid, lid) = (s.entity_of(a, axe).unwrap(), s.entity_of(a, lina).unwrap());
    let log = s.measure(a, |s| {
        s.hero(lina)
            .at(east(apos, -200))
            .face_toward(apos)
            .cast_on(Ab::DRAGON_SLAVE, apos);
        s.wait_death(axe);
    });
    let credit = log.all().find_map(|e| match &e.kind {
        EventKind::Died {
            unit,
            credited_hero,
            ..
        } if *unit == aid => credited_hero.as_deref().copied(),
        _ => None,
    });
    assert_eq!(credit, Some(lid));
}

#[test]
fn ancient_apparition_bone_chill_stacks_expire_independently() {
    let (mut s, [a, axe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION).learn(Ab::CHILLING_TOUCH, 1),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .wtf(true)
    .build();
    s.hero(a)
        .cast_on(Ab::CHILLING_TOUCH, axe)
        .until_effect(axe, Ef::BONE_CHILL_DEBUFF)
        .stop();
    let t0 = s.game_time();
    s.advance(2.s());
    s.hero(a).cast_on(Ab::CHILLING_TOUCH, axe);
    s.wait_stacks(axe, Ef::BONE_CHILL_DEBUFF, 2);
    s.hero(a).stop();
    s.advance((t0 + 4.15.s()).saturating_sub(s.game_time()));
    assert_eq!(s.view(axe).effect_stacks(Ef::BONE_CHILL_DEBUFF), Some(1));
}

#[test]
fn ice_blast_does_not_shatter_illusions() {
    let (mut s, [a, naga]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .learn(Ab::ICE_BLAST, 3)
            .passive(),
        Seat::dire(HeroId::NAGA_SIREN)
            .east(400)
            .level(18)
            .learn(Ab::MIRROR_IMAGE, 1),
    ])
    .build();
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    let ill = s.wait_spawn(naga, "Mirror Image", |u| {
        u.team == Team::Dire && u.is_illusion
    });
    s.hero(naga).at(arena_east(1800)).stop();
    s.unit(ill)
        .root_self(10.s())
        .disarm_self(10.s())
        .set_pools(11, 100)
        .apply_modifier(
            Target::None,
            ModifierSpec {
                magic_resist: 9_800,
                ..ModifierSpec::NOMINAL
            },
            10.s(),
        );
    let (ipos, max_hp, hp0) = (
        s.actor_view(ill).pos,
        s.actor_view(ill).max_hp,
        s.actor_view(ill).hp,
    );
    assert!(hp0 > 30 && i64::from(hp0) * 100 <= i64::from(max_hp) * 12);

    let m = s.checkpoint();
    let travel_ms =
        ((dist_units(ipos, s.view(a).pos) * 1000 / 1500).saturating_sub(33)).max(33) as u64;
    s.hero(a).cast_on(Ab::ICE_BLAST, ipos).until_cast();
    s.advance(travel_ms.ms());
    s.hero(a).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    wait_ab_hits(&mut s, naga, m, ill, Ab::ICE_BLAST, 2.s());
    let shattered = s
        .events_for(naga)
        .since(m)
        .damaged(ill)
        .by(Ab::ICE_BLAST)
        .kind(DamageKind::Pure)
        .removal(true)
        .any();
    assert!(!shattered && s.try_actor_view(ill).is_some());
}

#[test]
fn ancient_apparition_ice_vortex_pulses_at_1s_intervals() {
    let (mut s, [aa, axe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .learn(Ab::ICE_VORTEX, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(240).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let hp_before = s.observe(axe).hp;
    s.hero(aa).cast_on(Ab::ICE_VORTEX, arena_east(240));
    // At 0.6s after cast: Ice Vortex debuff is active, no 1.0s damage pulse yet.
    s.advance(0.6.s());
    (hp_before.clone() - s.observe(axe).hp).assert_eq(0);
    // At 2.5s after cast: exactly 2 pulses (not 5 pulses from 0.5s ticking).
    s.advance(1.9.s());
    (hp_before - s.observe(axe).hp).assert_eq(94);
}
