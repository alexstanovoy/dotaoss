//! Lich (`npc_dota_hero_lich`, Dota 7.42a) black-box causal E2E tests.

use bota_proto::{
    AbilityId, Attribute, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId,
    RejectReason, StatusFlags, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, ms, secs};

#[test]
fn lich_base_stats_and_sacrifice_denies_without_a_passive() {
    let (mut s, [lich, foe]) =
        TestServer::arena_duel_held(HeroId::LICH, bota_proto::HeroId::PUDGE, 400);
    let v = s.view(lich);
    assert_eq!(v.primary, Some(Attribute::Intelligence));
    assert_eq!(v.attributes.strength, Fixed::from_int(20));
    assert_eq!(v.attributes.agility, Fixed::from_int(17));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(28));
    assert_eq!(v.move_speed, Fixed::from_int(290));
    assert_eq!(v.attack_range, Fixed::from_int(550));
    assert_eq!(v.max_hp, 600);
    assert_eq!(v.max_mana, 411);
    assert_eq!(v.ability_level(AbilityId::DEATH_CHARGE), Some(1));

    // 1. Build 6997 Sacrifice has no passive mana-on-death.
    s.hero(lich).set_pools(100, 25);
    let mp0 = s.view(lich).mana;
    let enemy_creep =
        s.spawn_demo_melee_creep(lich, Team::Dire, ARENA_WEST + Vec2::from_ints(250, 0));
    s.hero(lich).destroy(enemy_creep);
    s.hero(lich).destroy(foe);
    assert!(
        s.view(lich).mana <= mp0 + 2,
        "no passive mana restored on nearby deaths"
    );

    // 2. Starts with 0 charges; refresh fills 3 charges; rejects enemy creep target.
    assert_eq!(s.view(lich).ability_charges(AbilityId::DEATH_CHARGE), 0);
    s.hero(lich).refresh();
    assert_eq!(s.view(lich).ability_charges(AbilityId::DEATH_CHARGE), 3);
    let bad_creep =
        s.spawn_demo_melee_creep(lich, Team::Dire, ARENA_WEST + Vec2::from_ints(200, 100));
    s.hero(lich)
        .try_cast_on(AbilityId::DEATH_CHARGE, bad_creep)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(lich).destroy(bad_creep);

    // 3. Spend all 3 charges on allied creeps: counts as deny, restores 45% creep HP as mana.
    for i in 0..3u16 {
        s.hero(lich).set_pools(100, 12);
        let mp_before = s.view(lich).mana;
        let ally_creep =
            s.spawn_demo_melee_creep(lich, Team::Radiant, ARENA_WEST + Vec2::from_ints(200, 0));
        let creep_hp = s.unit_view(ally_creep).hp;
        s.hero(lich)
            .cast_on(AbilityId::DEATH_CHARGE, ally_creep)
            .until_cast();
        s.wait_for_unit_gone(ally_creep, secs(1.0));
        assert_eq!(
            s.player(lich).creep_score.expect("creep score").denies,
            i + 1
        );
        assert!(s.view(lich).mana >= mp_before + creep_hp * 45 / 100);
        if i < 2 {
            assert!(s.view(lich).ability_ready(AbilityId::DEATH_CHARGE));
            assert_eq!(
                s.view(lich).ability_charges(AbilityId::DEATH_CHARGE),
                2 - i as u8
            );
        } else {
            assert!(!s.view(lich).ability_ready(AbilityId::DEATH_CHARGE));
            assert_eq!(s.view(lich).ability_charges(AbilityId::DEATH_CHARGE), 0);
            assert!(
                s.view(lich)
                    .ability_charge_restore_remaining(AbilityId::DEATH_CHARGE)
                    > secs(100.0)
            );
        }
    }

    // Restores 1 charge automatically after 120s.
    s.advance(secs(120.5));
    assert!(s.view(lich).ability_ready(AbilityId::DEATH_CHARGE));
    assert_eq!(s.view(lich).ability_charges(AbilityId::DEATH_CHARGE), 1);
}

#[test]
fn frost_blast_primary_and_aoe_damage_slow_and_l10_l15_talents() {
    let (mut s, [lich, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::FROST_BLAST, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lich, foe], secs(30.0));
    let outer_creep =
        s.spawn_demo_melee_creep(lich, Team::Dire, s.view(foe).pos + Vec2::from_ints(0, 280));

    let foe_hp0 = s.view(foe).hp;
    let creep_hp0 = s.unit_view(outer_creep).hp;
    let foe_ms0 = s.view(foe).move_speed;

    // 1. Base L4 Frost Blast: primary takes primary + AoE damage; outer creep at 280u untouched.
    s.hero(lich)
        .cast_on(AbilityId::FROST_BLAST, foe)
        .until_hit();
    assert!(s.view(foe).hp < foe_hp0 - 240);
    assert_eq!(s.unit_view(outer_creep).hp, creep_hp0);
    assert!(s.view(foe).has_effect(EffectId::LICH_FROSTNOVA_SLOW));
    assert_eq!(s.view(foe).move_speed, foe_ms0.mul_ratio(75, 100));

    // 2. L10L (+125 radius & AoE damage) + L15L (-3.5s CD -> 3.5s).
    s.hero(lich)
        .talent("special_bonus_unique_lich_6")
        .talent("special_bonus_unique_lich_3")
        .refresh();
    s.hero(lich)
        .cast_on(AbilityId::FROST_BLAST, foe)
        .until_hit();
    assert_duration_approx(
        s.view(lich)
            .ability_cooldown_remaining(AbilityId::FROST_BLAST),
        secs(3.5),
        ms(80),
        "L15L Frost Blast CD is 3.5s",
    );
    assert!(s.unit_view(outer_creep).hp < creep_hp0 - 300);

    // 3. Debuff-Immune enemy in AoE still takes reduced Magical damage.
    s.hero(lich).refresh();
    s.hero(foe).spell_immune_on(outer_creep, secs(10.0));
    let bkb_hp0 = s.unit_view(outer_creep).hp;
    s.hero(lich)
        .cast_on(AbilityId::FROST_BLAST, foe)
        .until_hit();
    assert!(s.unit_view(outer_creep).hp < bkb_hp0);
}

#[test]
fn frost_shield_attack_reduction_pulses_and_l10_l20_l25_talents() {
    let (mut s, [lich, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::FROST_SHIELD, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item("item_relic"),
        ])
        .build();
    s.hero(lich).control(lich, ControlKind::Disarm, secs(30.0));

    // Measure unshielded attack damage from foe.
    let m0 = s.checkpoint();
    s.hero(foe).attack(lich).until_hit();
    s.hero(foe).stop();
    let unshielded = s
        .events_for(lich)
        .since(m0)
        .damaged(lich)
        .by_attack()
        .total();

    // L10R (+10% attack reduction -> 70%), L20R (2 charges), L25R (+50 HP regen).
    s.hero(lich)
        .talent(bota_proto::TalentSlot(1))
        .talent(bota_proto::TalentSlot(5))
        .talent(bota_proto::TalentSlot(7))
        .refresh();
    let regen0 = s.view(lich).hp_regen;

    // Rejects enemy target.
    s.hero(lich)
        .try_cast_on(AbilityId::FROST_SHIELD, foe)
        .expect_rejected(RejectReason::WrongTargetKind);

    s.hero(lich)
        .cast_on(AbilityId::FROST_SHIELD, lich)
        .until_effect(lich, EffectId::LICH_FROST_SHIELD);
    assert!(
        s.view(lich).ability_ready(AbilityId::FROST_SHIELD),
        "L20R leaves 2nd charge ready"
    );
    assert!(s.view(lich).hp_regen >= regen0 + Fixed::from_int(49));

    // Attack damage reduced by ~70%; Pure spell damage not reduced.
    let m1 = s.checkpoint();
    s.hero(foe).attack(lich).until_hit();
    s.hero(foe).stop();
    let shielded = s
        .events_for(lich)
        .since(m1)
        .damaged(lich)
        .by_attack()
        .total();
    assert!(
        shielded <= unshielded * 35 / 100,
        "70% Frost Shield attack reduction ({shielded} vs {unshielded})"
    );
    let m_spell = s.checkpoint();
    s.hero(foe).damage_on(lich, 200, DamageKind::Pure);
    assert_eq!(s.events_for(lich).since(m_spell).damaged(lich).total(), 200);

    // Periodic pulse damages & slows nearby enemy.
    let p_mark = s.checkpoint();
    s.wait_until(secs(1.5), "Frost Shield pulse damages foe", |s| {
        s.events_for(lich)
            .since(p_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::FROST_SHIELD))
            .any()
    });
    assert!(s.view(foe).has_effect(EffectId::LICH_FROST_SHIELD_SLOW));
}

#[test]
fn frost_shield_pulses_at_first_tenth_second_then_every_second() {
    let (mut s, [lich, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::FROST_SHIELD, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(25),
        ])
        .build();
    s.hold_and_disarm_all(&[lich, foe], secs(15.0));

    let mark = s.checkpoint();
    s.hero(lich)
        .cast_on(AbilityId::FROST_SHIELD, lich)
        .until_effect(lich, EffectId::LICH_FROST_SHIELD);
    let held_time = s.game_time();
    s.wait_until(secs(4.0), "4 Frost Shield pulses", |s| {
        s.events_for(lich)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::FROST_SHIELD))
            .count()
            >= 4
    });
    let times = s
        .events_for(lich)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::FROST_SHIELD))
        .times();
    let offsets: Vec<_> = times[..4].iter().map(|&t| t - held_time).collect();
    for (actual, expected) in offsets
        .into_iter()
        .zip([secs(0.1), secs(1.1), secs(2.1), secs(3.1)])
    {
        assert_duration_approx(actual, expected, ms(40), "Frost Shield pulse cadence");
    }
}

#[test]
fn sinister_gaze_pull_mana_drain_l15_talent_and_scepter_aoe_cast_while_channeling() {
    let (mut s, [lich, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::FROST_BLAST, 4)
                .learn(AbilityId::SINISTER_GAZE, 4)
                .talent("special_bonus_unique_lich_2"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lich, foe], secs(30.0));

    let foe_x0 = s.view(foe).pos.x;
    let foe_mp0 = s.view(foe).mana;
    s.hero(lich).set_pools(100, 30);
    s.hero(lich)
        .cast_on(AbilityId::SINISTER_GAZE, foe)
        .until_effect(foe, EffectId::LICH_SINISTER_GAZE);
    let dur = s
        .view(foe)
        .effect_duration(EffectId::LICH_SINISTER_GAZE)
        .unwrap();
    assert_duration_approx(
        dur,
        secs(2.3),
        ms(50),
        "L15R Sinister Gaze duration is 2.3s",
    );
    s.advance(secs(0.8));
    assert!(s.view(foe).is_stunned());
    assert!(s.view(foe).pos.x < foe_x0 - Fixed::from_int(50));
    assert!(s.view(foe).mana < foe_mp0);
    s.wait_for_effect_end(foe, EffectId::LICH_SINISTER_GAZE, secs(3.0));

    // Non-Scepter does not pull or mana-drain a Debuff-Immune target.
    s.hero(lich).refresh();
    s.hero(foe).refresh();
    s.hero(foe).spell_immune(secs(5.0));
    let bkb_x0 = s.view(foe).pos.x;
    let bkb_mp0 = s.view(foe).mana;
    s.hero(lich)
        .cast_on(AbilityId::SINISTER_GAZE, foe)
        .until_cast();
    s.advance(secs(0.6));
    assert_eq!(s.view(foe).pos.x, bkb_x0);
    assert_eq!(s.view(foe).mana, bkb_mp0);
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(6.0));

    // Scepter: 400 AoE point target + allows casting Frost Blast while channeling
    // (run before Linken's Sphere so global Refresh doesn't reset Linken's).
    s.hero(lich).scepter().refresh();
    let aim = s.view(foe).pos;
    let creep = s.spawn_demo_melee_creep(lich, Team::Dire, aim + Vec2::from_ints(0, 150));
    s.hero(lich)
        .cast_on(AbilityId::SINISTER_GAZE, aim)
        .until_effect(foe, EffectId::LICH_SINISTER_GAZE);
    assert!(s.unit_view(creep).has_effect(EffectId::LICH_SINISTER_GAZE));
    assert!(s.view(lich).is_channeling());

    let hp_before = s.view(foe).hp;
    s.hero(lich)
        .cast_on(AbilityId::FROST_BLAST, foe)
        .until_hit();
    assert!(s.view(foe).hp < hp_before - 200);
    assert!(
        s.view(lich).is_channeling(),
        "casting Frost Blast during Scepter Gaze keeps channel"
    );

    // Linken's-blocked non-Scepter Sinister Gaze does NOT enter an empty channel.
    let (mut s2, [lich2, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::SINISTER_GAZE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();
    s2.hold_and_disarm_all(&[lich2, foe2], secs(10.0));
    s2.hero(lich2)
        .cast_on(AbilityId::SINISTER_GAZE, foe2)
        .until_cast();
    assert!(!s2.view(lich2).is_channeling());
}

#[test]
fn shard_ice_spire_and_chain_frost_bounces_unlimited_and_on_death_talents() {
    let (mut s, [lich, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::FROST_SHIELD, 4)
                .learn(AbilityId::CHAIN_FROST, 3)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(25)
                .item(ItemId::DAGON_5),
        ])
        .build();
    s.hold_and_disarm_all(&[lich, foe], secs(40.0));

    // 1. Shard Ice Spire slows nearby foe, accepts Frost Shield (heals pip per pulse, S04-04),
    //    and bounces Chain Frost to foe and back.
    let spire_pos = s.view(foe).pos + Vec2::from_ints(0, 200);
    s.hero(lich)
        .cast_on(AbilityId::ICE_SPIRE, spire_pos)
        .until_cast();
    let spire = s.require_unit(lich, |u| {
        u.effects.iter().any(|e| e.id == EffectId::LICH_ICE_SPIRE)
    });
    s.wait_for_effect(foe, EffectId::LICH_ICE_SPIRE_DEBUFF, secs(1.0));

    s.hero(lich)
        .cast_on(AbilityId::FROST_SHIELD, spire)
        .until_cast();
    s.wait_for_unit_effect(spire, EffectId::LICH_FROST_SHIELD, secs(1.0));

    let foe_hp0 = s.view(foe).hp;
    let spire_max_hp = s.unit_view(spire).max_hp;
    s.hero(lich)
        .cast_on(AbilityId::CHAIN_FROST, spire)
        .until_damage_on(foe);
    s.advance(secs(1.5));
    assert!(s.view(foe).hp < foe_hp0 - 400);
    assert!(s.view(foe).has_effect(EffectId::LICH_CHAINFROST_SLOW));
    // Frost Shield heals pips spent by Chain Frost bounces (owner ruling S04-04).
    assert!(s.unit_view(spire).hp >= spire_max_hp - 4);

    // ResetHero despawns Ice Spire & clears bouncing projectiles while keeping Death Charge L1.
    s.hero(lich).reset_hero();
    assert!(s.try_unit_view(spire).is_none());
    assert_eq!(s.view(lich).ability_level(AbilityId::DEATH_CHARGE), Some(1));
    assert!(s.view_of(lich).projectiles.is_empty());

    // 2. L20L (Chain Frost on death) & L25L (unlimited bounces).
    s.hero(lich)
        .hold()
        .at(ARENA_WEST)
        .level(25)
        .learn(AbilityId::CHAIN_FROST, 3)
        .talent("special_bonus_unique_lich_7")
        .talent("special_bonus_unique_lich_5")
        .refresh();
    s.hero(foe).refresh();
    s.wait_for_effect_end(foe, EffectId::LICH_CHAINFROST_SLOW, secs(4.0));
    let death_mark = s.checkpoint();
    s.hero(lich).set_pools(1, 100);
    s.hero(foe)
        .use_item_on(ItemId::DAGON_5, lich)
        .until_death_of(lich);
    s.wait_for_effect(foe, EffectId::LICH_CHAINFROST_SLOW, secs(2.0));
    assert!(
        s.events_for(lich)
            .since(death_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::CHAIN_FROST))
            .total()
            >= 250
    );

    // 3. Linken's Sphere blocks primary Chain Frost impact.
    s.hero(lich).respawn().hold().at(ARENA_WEST).refresh();
    s.hold_and_disarm_all(&[lich, foe], secs(10.0));
    s.hero(foe).refresh().item(ItemId::LINKENS_SPHERE);
    let linkens_mark = s.checkpoint();
    s.hero(lich)
        .cast_on(AbilityId::CHAIN_FROST, foe)
        .until_cast();
    s.advance(secs(1.0));
    s.events_for(lich)
        .since(linkens_mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::CHAIN_FROST))
        .assert_none();
}

#[test]
fn frost_blast_attack_slow_hits_primary_and_secondary_targets() {
    let (mut s, [lich, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::FROST_BLAST, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    let creep =
        s.spawn_demo_melee_creep(lich, Team::Dire, s.view(foe).pos + Vec2::from_ints(0, 100));
    let (foe_as, creep_as, creep_ms) = (
        s.view(foe).attack_speed,
        s.unit_view(creep).attack_speed,
        s.unit_view(creep).move_speed,
    );

    s.hero(lich)
        .cast_on(AbilityId::FROST_BLAST, foe)
        .until_hit();
    assert!(s.unit_view(creep).has_effect(EffectId::LICH_FROSTNOVA_SLOW));
    assert!(s.unit_view(creep).move_speed < creep_ms);
    assert_eq!(s.unit_view(creep).attack_speed, creep_as - 60);
    assert_eq!(s.view(foe).attack_speed, foe_as - 60);
}

#[test]
fn sacrifice_gains_its_first_charge_120_seconds_after_lich_holds_it() {
    let (mut s, [lich, _foe]) =
        TestServer::arena_duel_held(HeroId::LICH, bota_proto::HeroId::PUDGE, 4000);
    assert_eq!(s.view(lich).ability_charges(AbilityId::DEATH_CHARGE), 0);
    let rem = secs(119.0).saturating_sub(s.game_time());
    s.advance(rem);
    assert_eq!(s.view(lich).ability_charges(AbilityId::DEATH_CHARGE), 0);
    s.wait_until(secs(3.0), "Death Charge reaches 1 at 120s", |s| {
        s.view(lich).ability_charges(AbilityId::DEATH_CHARGE) == 1
    });
    assert_duration_approx(
        s.game_time(),
        secs(120.0),
        secs(1.0),
        "Death Charge grants 1st charge at 120s",
    );
}

#[test]
fn chain_frost_linger_respects_fow_stays_anchored_after_death_and_cleans_up() {
    // 1. FoW: lingering Chain Frost must not bounce to an invisible enemy and expires after ~2s.
    let (mut s, [lich, foe, hidden]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::CHAIN_FROST, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(20),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .item(ItemId::SHADOW_BLADE),
        ])
        .build();
    s.hold_and_disarm_all(&[lich, foe, hidden], secs(15.0));
    s.hero(hidden)
        .use_item(ItemId::SHADOW_BLADE)
        .until_completed();
    s.wait_for_status(hidden, StatusFlags::INVISIBLE, secs(1.0));
    let hidden_hp = s.view(hidden).hp;

    s.hero(lich)
        .cast_on(AbilityId::CHAIN_FROST, foe)
        .until_damage_on(foe);
    s.advance(secs(2.6));
    assert_eq!(
        s.view(hidden).hp,
        hidden_hp,
        "Chain Frost linger ignores invisible enemy"
    );
    // Un-invis after 2s linger has expired -> no delayed bounce.
    s.hero(hidden).move_to(ARENA_WEST + Vec2::from_ints(400, 0));
    s.advance(secs(0.5));
    assert_eq!(s.view(hidden).hp, hidden_hp);

    // 2. If lingered target dies and respawns far away, linger stays anchored at death spot.
    let (mut g, [lich2, foe2, newcomer]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::CHAIN_FROST, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    let death_spot = g.view(foe2).pos;
    g.hero(foe2).set_pools(1, 100);
    g.hero(lich2)
        .cast_on(AbilityId::CHAIN_FROST, foe2)
        .until_death_of(foe2);
    g.hero(foe2).respawn();
    g.hero(newcomer).at(death_spot + Vec2::from_ints(150, 0));
    g.wait_for_effect(newcomer, EffectId::LICH_CHAINFROST_SLOW, secs(2.0));
}

#[test]
fn lich_ice_spire_frost_shield_chain_frost_frost_blast_and_bounty() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::ControlKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let spawn_spire = |ab: Ab| {
        let (mut s, [lich, drow]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LICH)
                    .at(ARENA)
                    .level(6)
                    .shard()
                    .learn(ab, 1),
                SeatSpec::dire(HeroId::DROW_RANGER).at(arena_east(540)),
            ])
            .build();
        s.hero(lich).control(lich, ControlKind::Disarm, secs(30.0));
        s.hero(drow).control(drow, ControlKind::Disarm, secs(0.05));
        s.hero(lich)
            .cast_on(Ab::ICE_SPIRE, arena_east(320))
            .until_cast();
        s.wait_until(secs(1.0), "Ice Spire stands", |s| {
            s.view_of(lich)
                .units()
                .any(|u| u.has_effect(Ef::LICH_ICE_SPIRE))
        });
        let spire = s.require_unit(lich, |u| {
            u.effects.iter().any(|e| e.id == Ef::LICH_ICE_SPIRE)
        });
        (s, lich, drow, spire)
    };

    // 1. Frost Shield pulse restores 1 Ice Spire pip (DOTA_BUG S04-04 settled ruling).
    {
        let (mut s, lich, drow, spire) = spawn_spire(Ab::FROST_SHIELD);
        let full = s.unit_view(spire).hit_health.expect("pip health");
        s.hero(drow).attack(spire);
        s.wait_until(secs(2.5), "Drow removes 1 pip", |s| {
            s.unit_view(spire).hit_health.expect("pip") < full
        });
        s.hero(drow).stop();
        assert_eq!(
            s.unit_view(spire).hit_health,
            Some(full - Fixed::from_int(4))
        );
        s.hero(lich).cast_on(Ab::FROST_SHIELD, spire).until_cast();
        s.wait_until(secs(2.0), "Frost Shield restores pip", |s| {
            s.unit_view(spire).has_effect(Ef::LICH_FROST_SHIELD)
                && s.unit_view(spire).hit_health == Some(full)
        });
    }

    // 2. Chain Frost bounce costs Ice Spire 1 pip.
    {
        let (mut s, lich, drow, spire) = spawn_spire(Ab::CHAIN_FROST);
        let full = s.unit_view(spire).hit_health.expect("pip health");
        let spire_pos = s.unit_view(spire).pos;
        let m = s.checkpoint();
        s.hero(lich).cast_on(Ab::CHAIN_FROST, drow).until_cast();
        s.wait_until(secs(3.0), "Chain Frost bounces onto Ice Spire", |s| {
            s.events_for(lich).since(m).all().any(|e| {
                matches!(
                    e.kind,
                    EventKind::Landed { at, inflictor: Inflictor::Ability(Ab::CHAIN_FROST), .. }
                        if at == spire_pos
                )
            })
        });
        assert_eq!(
            s.unit_view(spire).hit_health,
            Some(full - Fixed::from_int(4))
        );
    }

    // 3 & 4. Destroyed Ice Spire casts Frost Blast on nearby Drow and pays 20 unreliable gold.
    {
        let (mut s, _lich, drow, spire) = spawn_spire(Ab::FROST_BLAST);
        s.hero(drow).at(arena_east(470)).stop();
        let unreliable = |s: &TestServer| {
            let p = s.player(drow);
            p.gold.unwrap() - p.reliable_gold.unwrap()
        };
        let gold0 = unreliable(&s);
        let m = s.checkpoint();
        s.hero(drow).attack(spire);
        s.wait_for_unit_gone(spire, secs(9.0));
        s.advance(ms(100));
        assert_eq!(
            s.events_for(drow)
                .since(m)
                .damaged(drow)
                .by(Inflictor::Ability(Ab::FROST_BLAST))
                .count(),
            1,
            "destroyed Ice Spire blasts nearby Drow once"
        );
        assert_eq!(
            unreliable(&s) - gold0,
            20,
            "Ice Spire pays 20 unreliable gold"
        );
    }
}

#[test]
fn lich_chain_frost_bounces_to_a_new_target_during_its_linger_window() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [lich, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(15000, 15000)),
        ])
        .build();
    s.hold_and_disarm_all(&[lich, axe, sven], secs(15.0));

    let mark = s.checkpoint();
    s.hero(lich)
        .cast_on(AbilityId::CHAIN_FROST, axe)
        .until_cast();
    s.wait_until(secs(1.5), "Chain Frost hits Axe", |s| {
        s.events_for(lich)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::CHAIN_FROST))
            .any()
    });
    s.hero(sven).at(ARENA_WEST + Vec2::from_ints(480, 0)).hold();
    s.wait_until(
        secs(1.5),
        "Chain Frost bounces to newly arrived Sven",
        |s| {
            s.events_for(lich)
                .since(mark)
                .damaged(sven)
                .by(Inflictor::Ability(AbilityId::CHAIN_FROST))
                .any()
        },
    );
}
