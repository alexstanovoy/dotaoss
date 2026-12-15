//! Lich (`npc_dota_hero_lich`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_core::heroes::lich::data::{LICH_CHAIN_FROST_V, LICH_FROST_SHIELD_V, LICH_ICE_SPIRE_V};
use dotaoss_proto::{
    AbilityId as Ab, Attribute, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, RejectReason, StatusFlags as Sf, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

use dotaoss_scenarios::helpers::{
    ab_amounts, arena_facing, dire, hit_dmg, passive_vs_pudge, rad, wait_ab_hit,
};

fn lich_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::LICH, lvl, skills, dx)
}

fn spawn_ice_spire(ab: Ab) -> (TestServer, SeatHandle, SeatHandle, UnitHandle) {
    let (mut s, [lich, drow]) = TestServer::arena([
        rad(HeroId::LICH, 6, &[(ab, 1)]).shard().no_auto_attack(),
        Seat::dire(HeroId::DROW_RANGER).east(540),
    ])
    .build();
    s.hero(drow).disarm_self(0.05.s());
    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_east(320))
        .until_cast();
    let spire = s.wait_spawn(lich, "Ice Spire stands", |u| {
        u.effects.iter().any(|e| e.id == Ef::LICH_ICE_SPIRE)
    });
    (s, lich, drow, spire)
}

#[test]
fn lich_base_stats_and_sacrifice_denies_without_a_passive() {
    let (mut s, [lich, foe]) = TestServer::arena_duel_held(HeroId::LICH, HeroId::PUDGE, 400);
    let v = s.view(lich);
    assert_eq!(v.primary, Some(Attribute::Intelligence));
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence
        ),
        (
            Fixed::from_int(20),
            Fixed::from_int(17),
            Fixed::from_int(28)
        )
    );
    assert_eq!(
        (v.move_speed, v.attack_range, v.max_hp, v.max_mana),
        (Fixed::from_int(290), Fixed::from_int(550), 600, 411)
    );
    assert_eq!(v.ability_level(Ab::DEATH_CHARGE), Some(1));

    // 1. Build 6997 Sacrifice has no passive mana-on-death.
    s.hero(lich).set_pools(100, 25);
    let mp0 = s.view(lich).mana;
    let enemy_creep = s.spawn_demo_melee_creep(lich, Team::Dire, arena_east(250));
    s.hero(lich).destroy(enemy_creep).destroy(foe);
    assert!(s.view(lich).mana <= mp0 + 2);

    // 2. Starts with 0 charges; refresh fills 3 charges; rejects enemy creep target.
    assert_eq!(s.view(lich).ability_charges(Ab::DEATH_CHARGE), 0);
    s.hero(lich).refresh();
    assert_eq!(s.view(lich).ability_charges(Ab::DEATH_CHARGE), 3);
    let bad_creep = s.spawn_demo_melee_creep(lich, Team::Dire, arena_offset(200, 100));
    s.hero(lich)
        .try_cast_on(Ab::DEATH_CHARGE, bad_creep)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(lich).destroy(bad_creep);

    // 3. Spend all 3 charges on allied creeps: counts as deny, restores 45% creep HP as mana.
    for i in 0..3u16 {
        s.hero(lich).set_pools(100, 12);
        let mp_before = s.view(lich).mana;
        let ally_creep = s.spawn_demo_melee_creep(lich, Team::Radiant, arena_east(200));
        let creep_hp = s.unit_view(ally_creep).hp;
        s.hero(lich)
            .cast_on(Ab::DEATH_CHARGE, ally_creep)
            .until_cast();
        s.wait_gone(ally_creep);
        assert_eq!(s.player(lich).creep_score.unwrap().denies, i + 1);
        assert!(s.view(lich).mana >= mp_before + creep_hp * 45 / 100);
        if i < 2 {
            assert!(s.view(lich).ability_ready(Ab::DEATH_CHARGE));
            assert_eq!(s.view(lich).ability_charges(Ab::DEATH_CHARGE), 2 - i as u8);
        } else {
            s.expect_cooldown(lich, Ab::DEATH_CHARGE);
            assert_eq!(s.view(lich).ability_charges(Ab::DEATH_CHARGE), 0);
            assert!(
                s.view(lich)
                    .ability_charge_restore_remaining(Ab::DEATH_CHARGE)
                    > 100.s()
            );
        }
    }

    // Restores 1 charge automatically after 120s.
    s.advance(120.5.s());
    assert!(
        s.view(lich).ability_ready(Ab::DEATH_CHARGE)
            && s.view(lich).ability_charges(Ab::DEATH_CHARGE) == 1
    );
}

#[test]
fn frost_blast_primary_and_aoe_damage_slow_and_l10_l15_talents() {
    let (mut s, [lich, foe]) = lich_p(15, &[(Ab::FROST_BLAST, 4)], 400);
    let outer_creep = s.spawn_demo_melee_creep(lich, Team::Dire, arena_offset(400, 280));
    let (foe_hp0, creep_hp0, foe_ms0) = (
        s.view(foe).hp,
        s.unit_view(outer_creep).hp,
        s.view(foe).move_speed,
    );

    // 1. Base L4 Frost Blast: primary takes primary + AoE damage; outer creep at 280u untouched.
    s.hero(lich).cast_on(Ab::FROST_BLAST, foe).until_hit();
    assert!(s.view(foe).hp < foe_hp0 - 240 && s.unit_view(outer_creep).hp == creep_hp0);
    s.expect_effect(foe, Ef::LICH_FROSTNOVA_SLOW);
    assert_eq!(s.view(foe).move_speed, foe_ms0.mul_ratio(75, 100));

    // 2. L10L (+125 radius & AoE damage) + L15L (-3.5s CD -> 3.5s).
    s.hero(lich)
        .talent("special_bonus_unique_lich_6")
        .talent("special_bonus_unique_lich_3")
        .refresh()
        .cast_on(Ab::FROST_BLAST, foe)
        .until_hit();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(lich).ability_cooldown_remaining(Ab::FROST_BLAST),
        3.5.s(),
        "L15L Frost Blast CD is 3.5s"
    );
    assert!(s.unit_view(outer_creep).hp < creep_hp0 - 300);

    // 3. Debuff-Immune enemy in AoE still takes reduced Magical damage.
    s.hero(lich).refresh();
    s.hero(foe).spell_immune_on(outer_creep, 10.s());
    let bkb_hp0 = s.unit_view(outer_creep).hp;
    s.hero(lich).cast_on(Ab::FROST_BLAST, foe).until_hit();
    assert!(s.unit_view(outer_creep).hp < bkb_hp0);
}

#[test]
fn frost_shield_attack_reduction_pulses_and_l10_l20_l25_talents() {
    let (mut s, [lich, foe]) = arena_facing([
        rad(HeroId::LICH, 25, &[(Ab::FROST_SHIELD, 4)]).no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(120).item("item_relic"),
    ]);
    let unshielded = hit_dmg(&mut s, lich, foe, lich);

    // L10R (+10% attack reduction -> 70%), L20R (2 charges), L25R (+50 HP regen).
    s.hero(lich)
        .talent(TalentSlot(1))
        .talent(TalentSlot(5))
        .talent(TalentSlot(7))
        .refresh();
    let regen0 = s.view(lich).hp_regen;

    s.hero(lich)
        .try_cast_on(Ab::FROST_SHIELD, foe)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, lich)
        .until_effect(lich, Ef::LICH_FROST_SHIELD);
    assert!(
        s.view(lich).ability_ready(Ab::FROST_SHIELD)
            && s.view(lich).hp_regen >= regen0 + Fixed::from_int(49)
    );

    // Attack damage reduced by ~70%; Pure spell damage not reduced.
    assert!(hit_dmg(&mut s, lich, foe, lich) <= unshielded * 35 / 100);
    assert_eq!(
        s.measure(lich, |s| {
            s.hero(foe).damage_on(lich, 200, DamageKind::Pure);
        })
        .damaged(lich)
        .total(),
        200
    );

    // Periodic pulse damages & slows nearby enemy.
    let p_mark = s.checkpoint();
    wait_ab_hit(&mut s, lich, p_mark, foe, Ab::FROST_SHIELD, 1.5.s());
    s.expect_effect(foe, Ef::LICH_FROST_SHIELD_SLOW);
}

#[test]
fn frost_shield_pulses_at_first_tenth_second_then_every_second() {
    let (mut s, [lich, foe]) = lich_p(25, &[(Ab::FROST_SHIELD, 4)], 300);
    s.hero(foe).level(25);

    let mark = s.checkpoint();
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, lich)
        .until_effect(lich, Ef::LICH_FROST_SHIELD);
    let held_time = s.game_time();
    s.wait_until(4.s(), "4 Frost Shield pulses", |s| {
        ab_amounts(s, lich, mark, foe, Ab::FROST_SHIELD).len() >= 4
    });
    let times = s
        .events_for(lich)
        .since(mark)
        .damaged(foe)
        .by_ability(Ab::FROST_SHIELD)
        .times();
    for (&t, expected) in times[..4].iter().zip([0.1.s(), 1.1.s(), 2.1.s(), 3.1.s()]) {
        // On the 30 Hz tick grid the duration is exact.
        assert_eq!(t - held_time, expected, "Frost Shield cadence");
    }
}

/// Dota 7.42a build 6997 `modifier_lich_sinister_gaze` sets the victim's movement speed to its
/// pull rate (`floor(distance * destination_pct / channel_duration)` = `floor(400 * 50% / 2.0s)` =
/// `100` at rank 4 from 400 units).
#[test]
fn sinister_gaze_sets_the_move_speed_of_the_unit_it_pulls_to_its_pull_rate() {
    let (mut s, [lich, foe]) = lich_p(15, &[(Ab::SINISTER_GAZE, 4)], 400);
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    s.advance(0.3.s());
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(100));
}

#[test]
fn sinister_gaze_pull_mana_drain_l15_talent_and_scepter_aoe_cast_while_channeling() {
    let (mut s, [lich, foe]) = lich_p(15, &[(Ab::FROST_BLAST, 4), (Ab::SINISTER_GAZE, 4)], 400);
    s.hero(lich).talent("special_bonus_unique_lich_2");

    let (foe_x0, foe_mp0) = (s.view(foe).pos.x, s.view(foe).mana);
    s.hero(lich)
        .set_pools(100, 30)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(foe).effect_duration(Ef::LICH_SINISTER_GAZE).unwrap(),
        2.3.s(),
        "L15R Sinister Gaze duration is 2.3s"
    );
    s.advance(0.8.s());
    // Dota 7.42a build 6997: Sinister Gaze hypnotizes with silenced/muted/disarmed/phased, not stunned.
    assert!(!s.view(foe).is_stunned());
    s.expect_status(foe, Sf::SILENCED);
    s.expect_status(foe, Sf::MUTED);
    s.expect_status(foe, Sf::DISARMED);
    s.expect_status(foe, Sf::PHASED);
    assert!(s.view(foe).pos.x < foe_x0 - Fixed::from_int(50) && s.view(foe).mana < foe_mp0);
    s.wait_effect_end(foe, Ef::LICH_SINISTER_GAZE);

    // Non-Scepter does not pull or mana-drain a Debuff-Immune target.
    s.hero(lich).refresh();
    s.hero(foe).refresh().spell_immune(5.s());
    let (bkb_x0, bkb_mp0) = (s.view(foe).pos.x, s.view(foe).mana);
    s.hero(lich).cast_on(Ab::SINISTER_GAZE, foe).until_cast();
    s.advance(0.6.s());
    assert_eq!((s.view(foe).pos.x, s.view(foe).mana), (bkb_x0, bkb_mp0));
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);

    // Scepter: 400 AoE point target + allows casting Frost Blast while channeling.
    s.hero(lich).scepter().refresh();
    let aim = s.view(foe).pos;
    let creep = s.spawn_demo_melee_creep(lich, Team::Dire, aim + Vec2::from_ints(0, 150));
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, aim)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    s.expect_effect(creep, Ef::LICH_SINISTER_GAZE);
    assert!(s.view(lich).is_channeling());

    let hp_before = s.view(foe).hp;
    s.hero(lich).cast_on(Ab::FROST_BLAST, foe).until_hit();
    assert!(s.view(foe).hp < hp_before - 200 && s.view(lich).is_channeling());

    // Linken's-blocked non-Scepter Sinister Gaze does NOT enter an empty channel.
    let (mut s2, [lich2, foe2]) = lich_p(15, &[(Ab::SINISTER_GAZE, 4)], 400);
    s2.hero(foe2).item(ItemId::LINKENS_SPHERE);
    s2.hero(lich2).cast_on(Ab::SINISTER_GAZE, foe2).until_cast();
    assert!(!s2.view(lich2).is_channeling());
}

#[test]
fn shard_ice_spire_and_chain_frost_bounces_unlimited_and_on_death_talents() {
    let (mut s, [lich, foe]) = lich_p(25, &[(Ab::FROST_SHIELD, 4), (Ab::CHAIN_FROST, 3)], 350);
    s.hero(lich).shard();
    s.hero(foe).level(25).item(ItemId::DAGON_5);

    // 1. Shard Ice Spire slows nearby foe, accepts Frost Shield (heals pip per pulse, S04-04),
    //    and bounces Chain Frost to foe and back.
    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_offset(350, 200))
        .until_cast();
    let spire = s.require_unit(lich, |u| {
        u.effects.iter().any(|e| e.id == Ef::LICH_ICE_SPIRE)
    });
    s.wait_effect(foe, Ef::LICH_ICE_SPIRE_DEBUFF);
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, spire)
        .until_effect(spire, Ef::LICH_FROST_SHIELD);

    let (foe_hp0, spire_max_hp) = (s.view(foe).hp, s.unit_view(spire).max_hp);
    s.hero(lich)
        .cast_on(Ab::CHAIN_FROST, spire)
        .until_damage_on(foe);
    s.advance(1.5.s());
    assert!(s.view(foe).hp < foe_hp0 - 400 && s.unit_view(spire).hp >= spire_max_hp - 4);
    s.expect_effect(foe, Ef::LICH_CHAINFROST_SLOW);

    // ResetHero despawns Ice Spire & clears bouncing projectiles while keeping Death Charge L1.
    s.hero(lich).reset_hero();
    assert!(
        s.try_unit_view(spire).is_none()
            && s.view(lich).ability_level(Ab::DEATH_CHARGE) == Some(1)
            && s.view_of(lich).projectiles.is_empty()
    );

    // 2. L20L (Chain Frost on death) & L25L (unlimited bounces).
    s.hero(lich)
        .hold()
        .at(ARENA_WEST)
        .level(25)
        .learn(Ab::CHAIN_FROST, 3)
        .talent("special_bonus_unique_lich_7")
        .talent("special_bonus_unique_lich_5")
        .refresh();
    s.hero(foe).refresh();
    s.wait_effect_end(foe, Ef::LICH_CHAINFROST_SLOW);
    let death_dmg = s
        .measure(lich, |s| {
            s.hero(lich).set_pools(1, 100);
            s.hero(foe)
                .use_item_on(ItemId::DAGON_5, lich)
                .until_death_of(lich);
            s.wait_effect(foe, Ef::LICH_CHAINFROST_SLOW);
        })
        .damaged(foe)
        .by_ability(Ab::CHAIN_FROST)
        .total();
    assert!(death_dmg >= 250);

    // 3. Linken's Sphere blocks primary Chain Frost impact.
    s.hero(lich).respawn().hold().at(ARENA_WEST).refresh();
    s.hold_and_disarm_all(&[lich, foe], 10.s());
    s.hero(foe).refresh().item(ItemId::LINKENS_SPHERE);
    s.measure(lich, |s| {
        s.hero(lich).cast_on(Ab::CHAIN_FROST, foe).until_cast();
        s.advance(1.s());
    })
    .damaged(foe)
    .by_ability(Ab::CHAIN_FROST)
    .assert_none();
}

#[test]
fn frost_blast_attack_slow_hits_primary_and_secondary_targets() {
    let (mut s, [lich, foe]) = arena_facing([
        rad(HeroId::LICH, 15, &[(Ab::FROST_BLAST, 4)]),
        Seat::dire(HeroId::PUDGE).east(400),
    ]);
    let creep = s.spawn_demo_melee_creep(lich, Team::Dire, arena_offset(400, 100));
    let (foe_as, creep_as, creep_ms) = (
        s.view(foe).attack_speed,
        s.unit_view(creep).attack_speed,
        s.unit_view(creep).move_speed,
    );

    s.hero(lich).cast_on(Ab::FROST_BLAST, foe).until_hit();
    s.expect_effect(creep, Ef::LICH_FROSTNOVA_SLOW);
    assert!(
        s.unit_view(creep).move_speed < creep_ms
            && s.unit_view(creep).attack_speed == creep_as - 60
            && s.view(foe).attack_speed == foe_as - 60
    );
}

#[test]
fn sacrifice_gains_its_first_charge_120_seconds_after_lich_holds_it() {
    let (mut s, [lich, _]) = TestServer::arena_duel_held(HeroId::LICH, HeroId::PUDGE, 4000);
    assert_eq!(s.view(lich).ability_charges(Ab::DEATH_CHARGE), 0);
    s.advance(119.s().saturating_sub(s.game_time()));
    assert_eq!(s.view(lich).ability_charges(Ab::DEATH_CHARGE), 0);
    s.wait_charges(lich, Ab::DEATH_CHARGE, 1);
    // The recharge starts with the first hero frame, then runs for 120 seconds.
    assert_eq!(dotaoss_scenarios::frames(s.game_time()), 120 * 30 + 1);
}

#[test]
fn chain_frost_linger_respects_fow_stays_anchored_after_death_and_cleans_up() {
    // 1. FoW: lingering Chain Frost must not bounce to an invisible enemy and expires after ~2s.
    let (mut s, [lich, foe, hidden]) = TestServer::arena([
        rad(HeroId::LICH, 18, &[(Ab::CHAIN_FROST, 3)]),
        dire(HeroId::PUDGE, 350, 20, &[]),
        Seat::dire(HeroId::SVEN)
            .east(450)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(hidden)
        .use_item(ItemId::SHADOW_BLADE)
        .until_completed();
    s.wait_status(hidden, Sf::INVISIBLE);
    let hidden_hp = s.view(hidden).hp;

    s.hero(lich)
        .cast_on(Ab::CHAIN_FROST, foe)
        .until_damage_on(foe);
    s.advance(2.6.s());
    assert_eq!(s.view(hidden).hp, hidden_hp);
    s.hero(hidden).move_to(arena_east(400));
    s.advance(0.5.s());
    assert_eq!(s.view(hidden).hp, hidden_hp);

    // 2. If lingered target dies and respawns far away, linger stays anchored at death spot.
    let (mut g, [lich2, foe2, newcomer]) = TestServer::arena([
        rad(HeroId::LICH, 18, &[(Ab::CHAIN_FROST, 3)]),
        Seat::dire(HeroId::PUDGE).east(350).pools(1, 100),
        Seat::dire(HeroId::SVEN).east(1500),
    ])
    .build();
    let death_spot = g.view(foe2).pos;
    g.hero(lich2)
        .cast_on(Ab::CHAIN_FROST, foe2)
        .until_death_of(foe2);
    g.hero(foe2).respawn();
    g.hero(newcomer).at(death_spot + Vec2::from_ints(150, 0));
    g.wait_effect(newcomer, Ef::LICH_CHAINFROST_SLOW);
}

#[test]
fn ice_spire_frost_shield_pulse_restores_a_pip() {
    let (mut s, lich, drow, spire) = spawn_ice_spire(Ab::FROST_SHIELD);
    let full = s.unit_view(spire).hit_health.expect("pip health");
    s.hero(drow).attack(spire);
    s.wait_until(2.5.s(), "Drow removes 1 pip", |s| {
        s.unit_view(spire).hit_health.unwrap() < full
    });
    s.hero(drow).stop();
    assert_eq!(
        s.unit_view(spire).hit_health,
        Some(full - Fixed::from_int(4))
    );
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, spire)
        .until_effect(spire, Ef::LICH_FROST_SHIELD);
    s.wait_until(2.s(), "Frost Shield restores pip", |s| {
        s.unit_view(spire).hit_health == Some(full)
    });
}

#[test]
fn ice_spire_chain_frost_bounce_costs_a_pip() {
    let (mut s, lich, drow, spire) = spawn_ice_spire(Ab::CHAIN_FROST);
    let (full, spire_pos, m) = (
        s.unit_view(spire).hit_health.expect("pip health"),
        s.unit_view(spire).pos,
        s.checkpoint(),
    );
    s.hero(lich).cast_on(Ab::CHAIN_FROST, drow).until_cast();
    s.wait_event(lich, m, "Chain Frost bounces onto Ice Spire", |e| {
        matches!(
            *e,
            EventKind::Landed { at, inflictor: Inflictor::Ability(Ab::CHAIN_FROST), .. }
                if at == spire_pos
        )
    });
    assert_eq!(
        s.unit_view(spire).hit_health,
        Some(full - Fixed::from_int(4))
    );
}

#[test]
fn ice_spire_destruction_casts_frost_blast_and_pays_20_unreliable_gold() {
    let (mut s, _, drow, spire) = spawn_ice_spire(Ab::FROST_BLAST);
    s.hero(drow).at(arena_east(470)).stop();
    let unreliable = |s: &TestServer| {
        let p = s.player(drow);
        p.gold.unwrap() - p.reliable_gold.unwrap()
    };
    let gold0 = unreliable(&s);
    let hits = s
        .measure(drow, |s| {
            s.hero(drow).attack(spire);
            s.wait_gone(spire);
            s.advance(100.ms());
        })
        .damaged(drow)
        .by_ability(Ab::FROST_BLAST)
        .count();
    assert_eq!((hits, unreliable(&s) - gold0), (1, 20));
}

#[test]
fn lich_chain_frost_bounces_to_a_new_target_during_its_linger_window() {
    let (mut s, [lich, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::LICH).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
        Seat::dire(HeroId::SVEN).at(Vec2::from_ints(15000, 15000)),
    ])
    .passive()
    .build();

    let mark = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, axe).until_hit_on(axe);
    s.hero(sven).at(arena_east(480)).hold();
    wait_ab_hit(&mut s, lich, mark, sven, Ab::CHAIN_FROST, 1.5.s());
}

/// What a unit walking at `walk` walks at under a `slow_pct` (negative) percentage slow. The
/// victims of these tests stand west of the caster, out of the Wandering Waters east of the arena,
/// whose flat speed Dota adds after slows.
fn slowed(walk: Fixed, slow_pct: i32) -> Fixed {
    walk.mul_ratio(100 + slow_pct, 100)
}

#[test]
fn chain_frost_slows_its_victim_by_its_movement_slow() {
    let (mut s, [lich, sven]) = TestServer::arena([
        Seat::rad(HeroId::LICH)
            .level(6)
            .learn(Ab::CHAIN_FROST, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).at(arena_offset(-500, 0)).passive(),
    ])
    .build();
    // A walk the slow keeps above the least move speed.
    let walk = s.observe(sven).move_speed.into_inner();
    let slow = LICH_CHAIN_FROST_V.slow_movement_speed.first().int();

    s.hero(lich)
        .cast_on(Ab::CHAIN_FROST, sven)
        .until_damage_on(sven);
    s.advance(100.ms());
    s.observe(sven).move_speed.assert_eq(slowed(walk, slow));
}

#[test]
fn a_frost_shield_pulse_slows_nearby_enemies_by_its_movement_slow() {
    let (mut s, [lich, pudge]) = TestServer::arena([
        Seat::rad(HeroId::LICH).learn(Ab::FROST_SHIELD, 1).passive(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_offset(-300, 0))
            .passive(),
    ])
    .build();
    let walk = s.observe(pudge).move_speed.into_inner();
    let slow = LICH_FROST_SHIELD_V.movement_slow.first().int();

    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, lich)
        .until_damage_on(pudge);
    s.advance(100.ms());
    s.observe(pudge).move_speed.assert_eq(slowed(walk, -slow));
}

#[test]
fn frost_shield_cuts_the_damage_of_an_attack_by_its_damage_reduction() {
    let (mut s, [lich, pudge]) = TestServer::arena([
        Seat::rad(HeroId::LICH).learn(Ab::FROST_SHIELD, 1).passive(),
        Seat::dire(HeroId::PUDGE).east(150).passive(),
    ])
    .build();
    let cut = LICH_FROST_SHIELD_V.damage_reduction.first().int();
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, lich)
        .until_effect(lich, Ef::LICH_FROST_SHIELD);
    // An attack rolls its damage evenly between the attacker's least and most; the shield keeps
    // what is left of either end after the target's armor.
    let (least, most) = (
        s.view(pudge).attack_damage_min,
        s.view(pudge).attack_damage_max,
    );
    let armor = s.view(lich).armor.to_f32();
    let kept = 1.0 - 0.06 * armor / (1.0 + 0.06 * armor.abs());
    let after = |damage: i32| f64::from(damage) * f64::from(kept) * f64::from(100 - cut) / 100.0;

    let mark = s.checkpoint();
    s.hero(pudge).attack(lich).until_hit().stop();
    s.observe_damage_since(mark, lich)
        .by_attack()
        .total()
        .assert_in(dotaoss_testkit::Interval::data(
            "Frost Shield attack roll after armor and reduction",
            after(least).floor() as i32..=after(most).ceil() as i32,
        ));
}

#[test]
fn ice_spire_slows_enemies_near_it_by_its_movement_slow() {
    let (mut s, [lich, pudge]) = TestServer::arena([
        Seat::rad(HeroId::LICH).level(6).shard().passive(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_offset(-500, 0))
            .passive(),
    ])
    .build();
    let walk = s.observe(pudge).move_speed.into_inner();
    let slow = LICH_ICE_SPIRE_V.bonus_movespeed.first().int();

    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_offset(-320, 0))
        .until_cast();
    s.wait_effect(pudge, Ef::LICH_ICE_SPIRE_DEBUFF);
    s.observe(pudge).move_speed.assert_eq(slowed(walk, slow));
}

/// Lich Frost Shield restores `1` pip per pulse to Ice Spire (fixed in Dota 7.42a).
#[test]
fn lich_frost_shield_heals_ice_spire_pip() {
    let (mut s, [lich, drow]) = TestServer::arena([
        Seat::rad(HeroId::LICH)
            .level(6)
            .learn(Ab::FROST_SHIELD, 1)
            .shard()
            .no_auto_attack(),
        Seat::dire(HeroId::DROW_RANGER).east(540),
    ])
    .build();
    s.hero(drow).disarm_self(0.05.s());
    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_east(320))
        .until_cast();
    let spire = s.summoned(lich, Ab::ICE_SPIRE, "npc_dota_lich_ice_spire", 0);
    let full = s.observe(spire).hp;
    s.observe(spire).health_fraction.assert_eq(Fixed::ONE);
    s.hero(drow).attack(spire);
    s.wait_health_decrease(spire, full);
    s.hero(drow).stop();
    // The data gives four hero attacks (16 creep attacks), so one removes a quarter.
    s.observe(spire)
        .health_fraction
        .assert_eq(Fixed::from_ratio(3, 4));
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, spire)
        .until_effect(spire, Ef::LICH_FROST_SHIELD);
    s.advance(2.s());
    s.observe(spire).health_fraction.assert_eq(Fixed::ONE);
}

/// [Track 2 / Run #1 C0079, C0157] Lich Sinister Gaze sets victim MS to ~90 and `silenced, muted, disarmed, phased` (NOT +200 MS / `stunned`).
///
/// - Dota `7.42a`: Sinister Gaze pulls victim at ~90 MS with `silenced, muted, disarmed, phased` and `stunned=false`.
/// - `DotaOSS`: stashes pixel pull speed in `StatDelta.move_speed` (+200 MS boost -> 500+ MS!) and sets `STUNNED`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/lich.rs:292-298`.
#[test]
fn dotaoss_bug_lich_sinister_gaze_ms_and_status_flags() {
    use dotaoss_proto::Fixed;
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [lich, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_lich"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("lich_sinister_gaze"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe")).east(350).level(18),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(lich).cast_on(ab("lich_sinister_gaze"), axe);
    s.advance(0.6.s());

    let obs = s.observe(axe);
    obs.stunned.assert_false();
    obs.silenced.assert_true();
    obs.muted.assert_true();
    obs.disarmed.assert_true();
    obs.phased.assert_true();
    obs.move_speed
        // Rank four covers 50% of 350 in two seconds, truncated to whole speed.
        .assert_eq(Fixed::from_int(87));
}

/// Dota 7.42a delays Chain Frost's next launch after the first impact. `DotaOSS` relaunches
/// immediately from `crates/dotaoss_server/src/game/systems/lich.rs:640`.
/// Bug class: tracking projectile bounce cadence.
#[test]
fn dotaoss_bug_chain_frost_waits_before_bouncing() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [lich, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::LICH)
            .level(6)
            .learn(Ab::CHAIN_FROST, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(240).level(15).passive(),
        Seat::dire(HeroId::SVEN)
            .offset(240, 100)
            .level(15)
            .passive(),
    ])
    .build();
    let hp_before = s.observe(sven).hp;
    s.hero(lich).cast_on(Ab::CHAIN_FROST, axe).until_hit_on(axe);
    s.advance(200.ms());
    (hp_before - s.observe(sven).hp).assert_eq(0);
}
