//! Lich (`npc_dota_hero_lich`, Dota 7.42a) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, Attribute, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, RejectReason, StatusFlags as Sf, TalentSlot, Team, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, Seat, SeatHandle, TestServer, UnitHandle, arena_east, arena_offset,
    assert_duration_approx, ms, secs,
};

use crate::{ab_amounts, arena_facing, dire, hit_dmg, passive_vs_pudge, rad, wait_ab_hit};

fn lich_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::LICH, lvl, skills, dx)
}

fn spawn_ice_spire(ab: Ab) -> (TestServer, SeatHandle, SeatHandle, UnitHandle) {
    let (mut s, [lich, drow]) = TestServer::arena([
        rad(HeroId::LICH, 6, &[(ab, 1)]).shard().disarmed(),
        Seat::dire(HeroId::DROW_RANGER).east(540),
    ])
    .build();
    s.hero(drow).disarm_self(secs(0.05));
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
                    > secs(100.0)
            );
        }
    }

    // Restores 1 charge automatically after 120s.
    s.advance(secs(120.5));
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
    assert_duration_approx(
        s.view(lich).ability_cooldown_remaining(Ab::FROST_BLAST),
        secs(3.5),
        ms(80),
        "L15L Frost Blast CD is 3.5s",
    );
    assert!(s.unit_view(outer_creep).hp < creep_hp0 - 300);

    // 3. Debuff-Immune enemy in AoE still takes reduced Magical damage.
    s.hero(lich).refresh();
    s.hero(foe).spell_immune_on(outer_creep, secs(10.0));
    let bkb_hp0 = s.unit_view(outer_creep).hp;
    s.hero(lich).cast_on(Ab::FROST_BLAST, foe).until_hit();
    assert!(s.unit_view(outer_creep).hp < bkb_hp0);
}

#[test]
fn frost_shield_attack_reduction_pulses_and_l10_l20_l25_talents() {
    let (mut s, [lich, foe]) = arena_facing([
        rad(HeroId::LICH, 25, &[(Ab::FROST_SHIELD, 4)]).disarmed(),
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
    wait_ab_hit(&mut s, lich, p_mark, foe, Ab::FROST_SHIELD, secs(1.5));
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
    s.wait_until(secs(4.0), "4 Frost Shield pulses", |s| {
        ab_amounts(s, lich, mark, foe, Ab::FROST_SHIELD).len() >= 4
    });
    let times = s
        .events_for(lich)
        .since(mark)
        .damaged(foe)
        .by_ability(Ab::FROST_SHIELD)
        .times();
    for (&t, expected) in times[..4]
        .iter()
        .zip([secs(0.1), secs(1.1), secs(2.1), secs(3.1)])
    {
        assert_duration_approx(t - held_time, expected, ms(40), "Frost Shield cadence");
    }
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
    assert_duration_approx(
        s.view(foe).effect_duration(Ef::LICH_SINISTER_GAZE).unwrap(),
        secs(2.3),
        ms(50),
        "L15R Sinister Gaze duration is 2.3s",
    );
    s.advance(secs(0.8));
    s.expect_status(foe, Sf::STUNNED);
    assert!(s.view(foe).pos.x < foe_x0 - Fixed::from_int(50) && s.view(foe).mana < foe_mp0);
    s.wait_effect_end(foe, Ef::LICH_SINISTER_GAZE);

    // Non-Scepter does not pull or mana-drain a Debuff-Immune target.
    s.hero(lich).refresh();
    s.hero(foe).refresh().spell_immune(secs(5.0));
    let (bkb_x0, bkb_mp0) = (s.view(foe).pos.x, s.view(foe).mana);
    s.hero(lich).cast_on(Ab::SINISTER_GAZE, foe).until_cast();
    s.advance(secs(0.6));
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
    s.advance(secs(1.5));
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
    s.hold_and_disarm_all(&[lich, foe], secs(10.0));
    s.hero(foe).refresh().item(ItemId::LINKENS_SPHERE);
    s.measure(lich, |s| {
        s.hero(lich).cast_on(Ab::CHAIN_FROST, foe).until_cast();
        s.advance(secs(1.0));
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
    s.advance(secs(119.0).saturating_sub(s.game_time()));
    assert_eq!(s.view(lich).ability_charges(Ab::DEATH_CHARGE), 0);
    s.wait_charges(lich, Ab::DEATH_CHARGE, 1);
    assert_duration_approx(s.game_time(), secs(120.0), secs(1.0), "1st charge at 120s");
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
    s.advance(secs(2.6));
    assert_eq!(s.view(hidden).hp, hidden_hp);
    s.hero(hidden).move_to(arena_east(400));
    s.advance(secs(0.5));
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
    s.wait_until(secs(2.5), "Drow removes 1 pip", |s| {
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
    s.wait_until(secs(2.0), "Frost Shield restores pip", |s| {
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
            s.advance(ms(100));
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
    wait_ab_hit(&mut s, lich, mark, sven, Ab::CHAIN_FROST, secs(1.5));
}
