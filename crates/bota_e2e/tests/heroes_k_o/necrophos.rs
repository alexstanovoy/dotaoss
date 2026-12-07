//! Necrophos (`npc_dota_hero_necrolyte`) Dota 7.42a end-to-end tests.

use bota_core::{NeutralKind, Talent};
use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, RejectReason,
    StatusFlags, Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, UnitHandle, assert_duration_approx,
    assert_fixed_near, ms, secs,
};

fn kill_unit_credited(s: &mut TestServer, killer: SeatHandle, target: UnitHandle) {
    while s.try_unit_view(target).is_some_and(|u| u.hp > 350) {
        s.hero(killer).damage_on(target, 300, DamageKind::Pure);
    }
    if let Some(pos) = s.try_unit_view(target).map(|u| u.pos) {
        let saved = s.view(killer).pos;
        if !s
            .view(killer)
            .items
            .iter()
            .any(|i| i.is_some_and(|it| it.id == ItemId::DAGON_5))
        {
            s.hero(killer).item("item_dagon_5");
        }
        s.hero(killer)
            .at(pos + Vec2::from_ints(180, 0))
            .hold()
            .refresh_hero(true, true);
        s.hero(killer).use_item_on("item_dagon_5", target);
        s.wait_for_unit_gone(target, secs(1.0));
        s.hero(killer).at(saved).hold();
    }
}

#[test]
fn necrophos_shard_unlocks_death_seeker() {
    let (mut s, [necro, _foe]) =
        TestServer::arena_duel_held(HeroId::NECROPHOS, bota_proto::HeroId::PUDGE, 400);
    assert!(
        !s.view(necro)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::DEATH_SEEKER),
        "Death Seeker is hidden before Aghanim's Shard"
    );
    s.hero(necro).shard();
    assert_eq!(
        s.view(necro).ability(AbilityId::DEATH_SEEKER).level,
        Some(1)
    );
}

#[test]
fn death_pulse_damages_enemies_heals_self_and_allies_and_talents() {
    let (mut s, [necro, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NECROPHOS)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::DEATH_PULSE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[necro, foe, ally], secs(20.0));

    s.hero(foe).damage_on(necro, 350, DamageKind::Pure);
    s.hero(foe).damage_on(ally, 350, DamageKind::Pure);
    // Debuff-immune ally should still be healed (SPELL_IMMUNITY_ALLIES_YES_ENEMIES_NO).
    s.hero(ally).spell_immune(secs(4.0));
    let self_before = s.view(necro).hp;
    let ally_before = s.view(ally).hp;

    let mark = s.checkpoint();
    s.hero(necro).cast(AbilityId::DEATH_PULSE).until_cast();
    // Self-heal is immediate (130 HP at L4).
    assert!(
        (s.view(necro).hp - self_before - 130).abs() <= 4,
        "immediate self-heal ~130, got {}",
        s.view(necro).hp - self_before
    );
    s.wait_until(secs(1.5), "Death Pulse hits foe", |s| {
        s.events_for(necro)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::DEATH_PULSE))
            .count()
            >= 1
    });
    s.wait_until(secs(1.5), "debuff-immune ally healed by ~130", |s| {
        s.view(ally).hp - ally_before >= 125
    });
    // L4 280 Magical through Pudge's 27% MR -> 205.
    assert_eq!(
        s.events_for(necro)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::DEATH_PULSE))
            .amounts(),
        [205]
    );

    // L25 -2.5s CD talent (5.0s -> 2.5s) & L15 +60 heal talent (130 -> 190).
    s.hero(necro)
        .level(25)
        .talent(Talent::DeathPulseCooldown)
        .talent(Talent::DeathPulseHeal)
        .refresh_hero(true, true);
    s.hero(foe).damage_on(necro, 500, DamageKind::Pure);
    let hp_before = s.view(necro).hp;
    s.hero(necro).cast(AbilityId::DEATH_PULSE).until_cast();
    assert_duration_approx(
        s.view(necro)
            .ability_cooldown_remaining(AbilityId::DEATH_PULSE),
        ms(2500),
        ms(100),
        "L25 talent reduces L4 Death Pulse CD to 2.5s",
    );
    assert!(
        (s.view(necro).hp - hp_before - 190).abs() <= 4,
        "L15 talent adds +60 Death Pulse heal, got {}",
        s.view(necro).hp - hp_before
    );
}

#[test]
fn ghost_shroud_ethereal_restoration_amp_slow_aura_dispel_and_talents() {
    let (mut s, [necro, foe]) =
        TestServer::arena_duel_held(HeroId::NECROPHOS, bota_proto::HeroId::PUDGE, 400);
    s.hero(necro)
        .level(15)
        .learn(AbilityId::DEATH_PULSE, 4)
        .learn(AbilityId::GHOST_SHROUD, 4);
    s.hold_and_disarm_all(&[necro, foe], secs(25.0));

    let base_mr = s.view(necro).magic_resist_bp();
    let base_hp_regen = s.view(necro).hp_regen;
    let base_mp_regen = s.view(necro).mana_regen;
    let foe_base_ms = s.view(foe).move_speed;
    assert!((base_mr - 3260).abs() <= 2, "base MR {base_mr}");

    s.hero(necro).cast(AbilityId::GHOST_SHROUD).until_cast();
    s.advance(secs(0.1));
    let v = s.view(necro);
    assert!(
        v.has_status(StatusFlags::ETHEREAL),
        "Ghost Shroud turns ethereal"
    );
    assert!(
        (v.magic_resist_bp() - 1912).abs() <= 5,
        "Ghost Shroud -20% MR: {} bp",
        v.magic_resist_bp()
    );
    assert_fixed_near(
        v.hp_regen,
        base_hp_regen.scale_pct(175),
        Fixed::from_ratio(1, 5),
        "L4 Ghost Shroud +75% HP regen",
    );
    assert!(v.mana_regen > base_mp_regen + base_mp_regen / Fixed::from_int(2));
    assert_fixed_near(
        s.view(foe).move_speed,
        foe_base_ms.scale_pct(75),
        Fixed::from_int(2),
        "Ghost Shroud -25% slow aura",
    );

    // L4 Death Pulse restores 130 * 1.75 = 227.5 under Ghost Shroud.
    s.hero(foe).damage_on(necro, 600, DamageKind::Pure);
    let before = s.view(necro).hp;
    s.hero(necro).cast(AbilityId::DEATH_PULSE).until_cast();
    assert!(
        (s.view(necro).hp - before - 227).abs() <= 5,
        "Death Pulse self-heal under Ghost Shroud ~227, got {}",
        s.view(necro).hp - before
    );

    // Basic dispel (Eul's Cyclone) removes Ghost Shroud.
    s.hero(foe).item(ItemId::CYCLONE);
    s.hero(foe)
        .use_item_on(ItemId::CYCLONE, necro)
        .until_completed();
    assert!(!s.view(necro).has_effect(EffectId::NECROPHOS_GHOST_SHROUD));
    s.wait_for_effect_end(necro, EffectId::CYCLONE, secs(3.0));

    // L10 -2.5s CD talent (16s -> 13.5s) & L15 +15% slow talent (25% -> 40%).
    let foe_ms_before_l15 = s.view(foe).move_speed;
    s.hero(necro)
        .talent(Talent::GhostShroudCooldown)
        .talent(Talent::GhostShroudSlow)
        .refresh_hero(true, true);
    s.hero(necro).cast(AbilityId::GHOST_SHROUD).until_cast();
    s.advance(secs(0.1));
    assert_duration_approx(
        s.view(necro)
            .ability_cooldown_remaining(AbilityId::GHOST_SHROUD),
        ms(13500),
        ms(200),
        "L10 Ghost Shroud CD reduced to 13.5s",
    );
    assert_fixed_near(
        s.view(foe).move_speed,
        foe_ms_before_l15.scale_pct(60),
        Fixed::from_int(2),
        "L15 Ghost Shroud slows by 40%",
    );
}

#[test]
fn heartstopper_aura_decays_hp_removal_pierces_bkb_ignores_ancients_breakable_and_scepter() {
    let (mut s, [necro, foe]) =
        TestServer::arena_duel_held(HeroId::NECROPHOS, bota_proto::HeroId::PUDGE, 600);
    s.hero(necro)
        .level(20)
        .learn(AbilityId::HEARTSTOPPER_AURA, 4);
    s.hero(foe)
        .item(ItemId::BLINK_DAGGER)
        .item(ItemId::VITALITY_BOOSTER)
        .item(ItemId::VITALITY_BOOSTER)
        .item("item_black_king_bar");
    s.hold_and_disarm_all(&[necro, foe], secs(30.0));
    s.hero(foe).control(foe, ControlKind::Root, secs(20.0));

    let ancient = s.spawn_demo_neutral_at(
        necro,
        NeutralKind::BlackDragon,
        ARENA_WEST + Vec2::from_ints(0, 300),
    );
    let ancient_hp0 = s.unit_view(ancient).hp;

    // BKB'd enemy still decays, Blink Dagger is NOT muted, Ancient neutral is unaffected.
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let foe_hp0 = s.view(foe).hp;
    s.advance(secs(1.5));
    assert!(
        s.view(foe).hp < foe_hp0,
        "Heartstopper decays debuff-immune enemy"
    );
    assert_eq!(
        s.unit_view(ancient).hp,
        ancient_hp0,
        "Heartstopper does not affect Ancient creeps"
    );
    assert_eq!(
        s.view(foe).item_cooldown(ItemId::BLINK_DAGGER),
        secs(0.0),
        "Heartstopper HP-removal must not mute Blink Dagger"
    );
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));

    // L20L talent adds 20% heal/regen reduction on enemies in aura.
    let regen_before = s.view(foe).hp_regen;
    s.hero(necro).talent(Talent::HeartstopperHealReduction);
    s.advance(secs(0.15));
    assert!(
        s.view(foe).hp_regen < regen_before,
        "L20L Heartstopper reduces enemy HP regen ({regen_before} -> {})",
        s.view(foe).hp_regen
    );

    // Break disables Heartstopper decay and heal reduction.
    s.apply_silver_edge_break(necro);
    let hp_broken = s.view(foe).hp;
    s.advance(secs(1.0));
    assert!(
        s.view(foe).hp >= hp_broken,
        "Break disables Heartstopper Aura decay"
    );
    s.wait_for_status_end(necro, StatusFlags::BROKEN, secs(6.0));

    // Scepter adds 45% of Necrophos's HP regen as bonus Heartstopper DPS.
    s.hero(foe).refresh_hero(false, true);
    let hp_no_scep = s.view(foe).hp;
    s.advance(secs(1.5));
    let loss_no_scep = hp_no_scep - s.view(foe).hp;

    s.hero(necro)
        .scepter()
        .item("item_heart")
        .set_pools(50, 100);
    s.hero(foe).refresh_hero(false, true);
    let hp_scep = s.view(foe).hp;
    s.advance(secs(1.5));
    let loss_scep = hp_scep - s.view(foe).hp;
    assert!(
        loss_scep > loss_no_scep + 20,
        "Scepter + Heart increases Heartstopper DPS ({loss_no_scep} -> {loss_scep})"
    );
}

#[test]
fn reapers_scythe_stuns_executes_credits_kill_and_grants_permanent_regen() {
    let (mut s, [necro, foe]) =
        TestServer::arena_duel_held(HeroId::NECROPHOS, bota_proto::HeroId::PUDGE, 400);
    s.hero(necro).level(25).learn(AbilityId::REAPERS_SCYTHE, 3);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hold_and_disarm_all(&[necro, foe], secs(25.0));

    // Linken's Sphere blocks Reaper's Scythe.
    s.hero(necro)
        .cast_on(AbilityId::REAPERS_SCYTHE, foe)
        .until_cast();
    assert!(!s.view(foe).has_effect(EffectId::NECROPHOS_REAPERS_SCYTHE));

    // Real cast on injured enemy executes, credits Necro, and grants permanent +3 HP/MP regen.
    s.hero(necro)
        .talent(Talent::ReapersScytheDamage)
        .refresh_hero(true, true);
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, ARENA_WEST + Vec2::from_ints(500, 0));
    let max_hp = s.view(foe).max_hp;
    s.hero(necro)
        .damage_on(foe, (max_hp * 2 / 3) as u16, DamageKind::Pure);
    let base_hp_regen = s.view(necro).hp_regen;
    let base_mp_regen = s.view(necro).mana_regen;

    s.hero(necro)
        .cast_on(AbilityId::REAPERS_SCYTHE, foe)
        .until_cast();
    assert!(s.view(foe).is_stunned());
    assert_duration_approx(
        s.view(foe)
            .effect_duration(EffectId::NECROPHOS_REAPERS_SCYTHE)
            .expect("Scythe duration"),
        ms(1567),
        ms(80),
        "Scythe debuff lasts ~1.57s (47 ticks)",
    );

    s.wait_for_death(foe, secs(2.5));
    assert_eq!(s.player(necro).kills, 1);
    // Wait past 8s Sadist stacks so only permanent +3 HP/s and +3 MP/s remain.
    s.advance(secs(9.0));
    assert_fixed_near(
        s.view(necro).hp_regen - base_hp_regen,
        Fixed::from_int(3),
        Fixed::from_ratio(1, 20),
        "+3 permanent HP regen/s",
    );
    assert_fixed_near(
        s.view(necro).mana_regen - base_mp_regen,
        Fixed::from_int(3),
        Fixed::from_ratio(1, 20),
        "+3 permanent mana regen/s",
    );
}

#[test]
fn reapers_scythe_credits_necrophos_when_ally_finishes_target() {
    let (mut s, [necro, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NECROPHOS)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::REAPERS_SCYTHE, 2),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .item("item_dagon_5"),
        ])
        .build();
    s.hold_and_disarm_all(&[necro, foe, ally], secs(20.0));
    let base_hp_regen = s.view(necro).hp_regen;

    s.hero(necro)
        .cast_on(AbilityId::REAPERS_SCYTHE, foe)
        .until_cast();
    assert!(s.view(foe).has_effect(EffectId::NECROPHOS_REAPERS_SCYTHE));
    // Ally finishes the target during Scythe -> credit goes to Necrophos!
    s.hero(ally).damage_on(foe, 250, DamageKind::Pure);
    s.hero(ally).use_item_on("item_dagon_5", foe).until_hit();
    s.wait_for_death(foe, secs(1.0));

    assert_eq!(
        s.player(necro).kills,
        1,
        "Necrophos gets Scythe kill credit"
    );
    assert_eq!(s.player(ally).kills, 0, "Ally does not steal Scythe kill");
    s.advance(secs(9.0));
    assert_fixed_near(
        s.view(necro).hp_regen - base_hp_regen,
        Fixed::from_int(2),
        Fixed::from_ratio(1, 20),
        "L2 Scythe grants +2 permanent HP regen/s",
    );
}

#[test]
fn sadist_innate_grants_stacking_regen_on_kills_4x_on_hero_breakable_and_l10_duration() {
    let (mut s, [necro, foe]) =
        TestServer::arena_duel_held(HeroId::NECROPHOS, bota_proto::HeroId::PUDGE, 400);
    s.hero(necro).level(10).item("item_dagon_5");
    s.hold_and_disarm_all(&[necro, foe], secs(25.0));

    let base_hp = s.view(necro).hp_regen;
    let base_mp = s.view(necro).mana_regen;

    // Kill a neutral creep -> 1 Sadist stack (3.3 + 0.2*10 = 5.3 HP/s & MP/s).
    let creep = s.spawn_demo_neutral_at(
        necro,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(150, 0),
    );
    kill_unit_credited(&mut s, necro, creep);
    s.wait_for_unit_gone(creep, secs(1.0));
    assert_fixed_near(
        s.view(necro).hp_regen - base_hp,
        Fixed::from_ratio(53, 10),
        Fixed::from_ratio(1, 10),
        "1 Sadist stack = 5.3 HP/s",
    );
    assert_fixed_near(
        s.view(necro).mana_regen - base_mp,
        Fixed::from_ratio(53, 10),
        Fixed::from_ratio(1, 10),
        "1 Sadist stack = 5.3 MP/s",
    );

    // Kill enemy hero -> 4x Sadist stacks (total 5 -> 26.5 HP/s).
    let foe_u = s.unit_handle(necro, s.entity_of(necro, foe).unwrap());
    kill_unit_credited(&mut s, necro, foe_u);
    s.wait_for_death(foe, secs(1.0));
    assert_fixed_near(
        s.view(necro).hp_regen - base_hp,
        Fixed::from_ratio(265, 10),
        Fixed::from_ratio(2, 10),
        "5 Sadist stacks = 26.5 HP/s",
    );

    // Break prevents gaining new stacks while keeping existing ones.
    s.apply_silver_edge_break(necro);
    let hp_before_broken_kill = s.view(necro).hp_regen;
    let creep2 = s.spawn_demo_neutral_at(
        necro,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(150, 50),
    );
    kill_unit_credited(&mut s, necro, creep2);
    s.wait_for_unit_gone(creep2, secs(1.0));
    assert_fixed_near(
        s.view(necro).hp_regen,
        hp_before_broken_kill,
        Fixed::from_ratio(1, 10),
        "Break prevents gaining new Sadist stacks",
    );

    // L10L talent extends Sadist duration from 8s to 10s.
    s.wait_for_status_end(necro, StatusFlags::BROKEN, secs(6.0));
    s.wait_for_effect_end(necro, EffectId::NECROPHOS_SADIST_COUNTER, secs(10.0));
    s.hero(necro).talent(Talent::SadistDuration);
    let creep3 = s.spawn_demo_neutral_at(
        necro,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(150, -50),
    );
    kill_unit_credited(&mut s, necro, creep3);
    s.wait_for_unit_gone(creep3, secs(1.0));
    assert_duration_approx(
        s.view(necro)
            .effect_duration(EffectId::NECROPHOS_SADIST_COUNTER)
            .expect("Sadist stack"),
        secs(10.0),
        ms(100),
        "L10L extends Sadist duration to 10s",
    );
}

#[test]
fn death_seeker_shard_travels_ethereals_target_emits_death_pulse_and_root_disables() {
    let (mut s, [necro, foe]) =
        TestServer::arena_duel_held(HeroId::NECROPHOS, bota_proto::HeroId::PUDGE, 500);
    s.hero(necro)
        .level(12)
        .learn(AbilityId::DEATH_PULSE, 4)
        .shard();
    s.hold_and_disarm_all(&[necro, foe], secs(20.0));

    // Root disables Death Seeker at cast validation.
    s.hero(foe).control(necro, ControlKind::Root, secs(1.0));
    s.hero(necro)
        .try_cast_on(AbilityId::DEATH_SEEKER, foe)
        .expect_rejected(RejectReason::Disabled);
    s.wait_for_status_end(necro, StatusFlags::ROOTED, secs(1.5));

    assert_eq!(s.view(foe).magic_resist_bp(), 2700);
    let mark = s.checkpoint();
    s.hero(necro).cast_on(AbilityId::DEATH_SEEKER, foe);
    s.wait_for_status(necro, StatusFlags::OUT_OF_GAME, secs(0.6));
    assert!(s.view(necro).is_invulnerable());
    s.wait_for_status_end(necro, StatusFlags::OUT_OF_GAME, secs(1.5));

    assert!(s.view(foe).has_status(StatusFlags::ETHEREAL));
    assert!(
        (s.view(foe).magic_resist_bp() - 875).abs() <= 5,
        "Death Seeker reduces target MR to ~8.75%: {} bp",
        s.view(foe).magic_resist_bp()
    );
    s.wait_until(
        secs(1.0),
        "Death Seeker emits Death Pulse on arrival",
        |s| {
            s.events_for(necro)
                .since(mark)
                .damaged(foe)
                .by(Inflictor::Ability(AbilityId::DEATH_PULSE))
                .count()
                >= 1
        },
    );
}

#[test]
fn spell_aoe_50_talent_widens_death_pulse_ghost_shroud_and_heartstopper() {
    let (mut s, [necro, foe]) =
        TestServer::arena_duel_held(HeroId::NECROPHOS, bota_proto::HeroId::PUDGE, 560);
    s.hero(necro)
        .level(20)
        .learn(AbilityId::DEATH_PULSE, 4)
        .learn(AbilityId::GHOST_SHROUD, 4)
        .learn(AbilityId::HEARTSTOPPER_AURA, 4);
    s.hold_and_disarm_all(&[necro, foe], secs(20.0));

    // At 560u: outside base 500u (+48u hulls = 548u) Death Pulse radius -> misses before L20R SpellAoe50 talent.
    let m0 = s.checkpoint();
    s.hero(necro).cast(AbilityId::DEATH_PULSE).until_cast();
    s.advance(secs(1.6));
    assert_eq!(
        s.events_for(necro)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::DEATH_PULSE))
            .count(),
        0,
        "560u is outside base 500u Death Pulse radius"
    );

    // At 760u: outside base 700u (+48u hulls = 748u) Heartstopper & Ghost Shroud radii.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(760, 0)).hold();
    s.hero(necro).cast(AbilityId::GHOST_SHROUD).until_cast();
    s.advance(secs(0.15));
    assert!(
        !s.view(foe)
            .has_effect(EffectId::NECROPHOS_HEARTSTOPPER_AURA)
    );
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(280));

    // Learn SpellAoe50 -> widens Death Pulse (550u), Ghost Shroud (750u), Heartstopper (750u)!
    s.hero(necro)
        .talent(Talent::SpellAoe50)
        .refresh_hero(true, true);
    s.hero(necro).cast(AbilityId::GHOST_SHROUD).until_cast();
    s.advance(secs(0.2));
    assert!(
        s.view(foe)
            .has_effect(EffectId::NECROPHOS_HEARTSTOPPER_AURA)
    );
    assert!(s.view(foe).move_speed < Fixed::from_int(280));

    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(560, 0)).hold();
    let m1 = s.checkpoint();
    s.hero(necro).cast(AbilityId::DEATH_PULSE).until_cast();
    s.wait_until(secs(1.8), "widened 550u Death Pulse hits at 560u", |s| {
        s.events_for(necro)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::DEATH_PULSE))
            .count()
            >= 1
    });
}

#[test]
fn death_pulse_respects_fog_privacy() {
    let (mut s, [necro, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::NECROPHOS)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::DEATH_PULSE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[necro, foe, ally], secs(10.0));

    let mark = s.checkpoint();
    s.hero(necro).cast(AbilityId::DEATH_PULSE).until_cast();
    s.advance(secs(1.0));
    let dire_saw_landed = s
        .events_for(foe)
        .since(mark)
        .raw()
        .iter()
        .any(|e| matches!(e.kind, bota_proto::EventKind::Landed { .. }));
    assert!(
        !dire_saw_landed,
        "Dire must not receive Death Pulse Landed events for unseen Radiant units"
    );
}

#[test]
fn death_seeker_speed_is_1100_and_blocked_by_linkens_and_reflected_by_lotus() {
    assert_eq!(bota_core::rules::DEATH_SEEKER_SPEED, 1100);
    assert_eq!(
        bota_core::ability_def(AbilityId::DEATH_SEEKER)
            .unwrap()
            .block,
        bota_core::BlockTiming::Impact
    );

    // 1. Linken's Sphere blocks Death Seeker on impact: Necro lands, foe stays non-ethereal & unhurt.
    {
        let (mut s, [necro, foe]) =
            TestServer::arena_duel_held(HeroId::NECROPHOS, bota_proto::HeroId::PUDGE, 550);
        s.hold_and_disarm_all(&[necro, foe], secs(15.0));
        s.hero(necro)
            .level(12)
            .learn(AbilityId::DEATH_PULSE, 4)
            .shard();
        s.hero(foe).item(ItemId::LINKENS_SPHERE);

        let mark = s.checkpoint();
        s.hero(necro).cast_on(AbilityId::DEATH_SEEKER, foe);
        s.wait_for_status(necro, StatusFlags::OUT_OF_GAME, secs(0.6));
        s.wait_for_status_end(necro, StatusFlags::OUT_OF_GAME, secs(1.2));
        s.advance(secs(0.3));
        assert!(!s.view(foe).has_status(StatusFlags::ETHEREAL));
        assert_eq!(s.events_for(necro).since(mark).damaged(foe).count(), 0);
    }

    // 2. Dota 7.42a: Lotus Orb Echo Shell does NOT reflect Death Seeker onto Necrophos.
    {
        let (mut s, [necro, foe]) =
            TestServer::arena_duel_held(HeroId::NECROPHOS, bota_proto::HeroId::PUDGE, 450);
        s.hero(necro)
            .level(12)
            .learn(AbilityId::DEATH_PULSE, 4)
            .shard();
        s.hero(foe).item(ItemId::LOTUS_ORB);
        s.hold_and_disarm_all(&[necro, foe], secs(15.0));

        s.hero(foe)
            .use_item_on(ItemId::LOTUS_ORB, foe)
            .until_completed();
        let necro_hp0 = s.view(necro).hp;
        s.hero(necro).cast_on(AbilityId::DEATH_SEEKER, foe);
        s.wait_for_status(necro, StatusFlags::OUT_OF_GAME, secs(0.6));
        s.wait_for_status_end(necro, StatusFlags::OUT_OF_GAME, secs(1.2));
        assert!(
            !s.view(necro).has_status(StatusFlags::ETHEREAL),
            "Lotus Orb must NOT reflect Death Seeker onto Necrophos"
        );
        assert_eq!(
            s.view(necro).hp,
            necro_hp0,
            "Lotus Orb must NOT reflect Death Seeker damage onto Necrophos"
        );
        assert!(
            s.view(foe).has_status(StatusFlags::ETHEREAL),
            "Death Seeker still ethereals original target"
        );
    }
}

#[test]
fn reapers_scythe_credits_necrophos_and_grants_regen_on_linked_clone_death() {
    let (mut s, [necro, meepo, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NECROPHOS)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::REAPERS_SCYTHE, 2),
            SeatSpec::dire(HeroId::MEEPO)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(4)
                .learn(AbilityId::DIVIDED_WE_STAND, 1),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .item("item_dagon_5"),
        ])
        .build();
    s.hold_and_disarm_all(&[necro, meepo, ally], secs(20.0));

    let main_id = s.view(meepo).id;
    s.wait_until(secs(0.5), "Meepo clone spawns", |s| {
        s.view_of(meepo)
            .units()
            .any(|u| u.hero == Some(HeroId::MEEPO) && u.id != main_id)
    });
    let clone_id = s
        .view_of(meepo)
        .units()
        .find(|u| u.hero == Some(HeroId::MEEPO) && u.id != main_id)
        .unwrap()
        .id;
    let clone = s.unit_handle(meepo, clone_id);
    s.unit(clone)
        .at(ARENA_WEST + Vec2::from_ints(350, 0))
        .hold();

    let base_regen = s.view(necro).hp_regen;
    s.hero(necro)
        .cast_on(AbilityId::REAPERS_SCYTHE, clone)
        .until_cast();
    assert!(
        s.unit_view(clone)
            .has_effect(EffectId::NECROPHOS_REAPERS_SCYTHE)
    );

    // Ally finishes the Scythed Meepo clone -> main Meepo dies, Necrophos gets credit & +2 permanent regen!
    kill_unit_credited(&mut s, ally, clone);
    s.wait_for_death(meepo, secs(1.0));
    assert_eq!(s.player(necro).kills, 1);
    assert_eq!(s.player(ally).kills, 0);
    s.advance(secs(9.0));
    assert_fixed_near(
        s.view(necro).hp_regen - base_regen,
        Fixed::from_int(2),
        Fixed::from_ratio(1, 20),
        "rank-2 Scythe on clone grants +2 permanent HP regen/s",
    );
}

#[test]
fn heartstopper_aura_decays_at_eldwurms_edda_fifth_rank() {
    let measure_loss = |edda: bool| {
        let (mut s, [necro, foe]) =
            TestServer::arena_duel_held(HeroId::NECROPHOS, bota_proto::HeroId::PUDGE, 300);
        s.hero(necro)
            .level(10)
            .learn(AbilityId::HEARTSTOPPER_AURA, 4);
        s.hero(foe)
            .item("item_heart")
            .item("item_heart")
            .item("item_heart")
            .item("item_heart");
        s.hold_and_disarm_all(&[necro, foe], secs(15.0));
        if edda {
            s.hero(necro)
                .item(ItemId::ELDWURMS_EDDA)
                .consume_edda(AbilityId::HEARTSTOPPER_AURA);
            assert_eq!(
                s.view(necro).ability(AbilityId::HEARTSTOPPER_AURA).level,
                Some(5)
            );
        }
        s.hero(foe).refresh_hero(false, true);
        let mark = s.checkpoint();
        s.advance(secs(2.0));
        let total: i32 = s
            .events_for(necro)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::HEARTSTOPPER_AURA))
            .amounts()
            .into_iter()
            .sum();
        total
    };
    let r4 = measure_loss(false);
    let r5 = measure_loss(true);
    // Rank 4 = 2.3%/s, Rank 5 (Eldwurm's Edda) = 2.55%/s (~10.9% higher).
    assert!(
        r5 > r4,
        "Eldwurm's Edda rank 5 Heartstopper must deal more decay than rank 4 ({r5} vs {r4})"
    );
    let _ = Team::Radiant;
}

#[test]
fn necrophos_death_seeker_lands_at_the_cast_position_of_a_moving_ally() {
    use bota_core::rules;
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [necro, sven, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::NECROPHOS)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .shard()
                .refresh(),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(590, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    let cast_pos = s.view(sven).pos;
    let mark = s.checkpoint();
    s.hero(necro)
        .cast_on(AbilityId::DEATH_SEEKER, sven)
        .until_cast_within(secs(1.0));
    s.hero(sven).at(cast_pos + Vec2::from_ints(0, 480));
    s.advance(secs(2.2));
    let landed = s
        .events_for(necro)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Landed {
                at,
                inflictor: Inflictor::Ability(AbilityId::DEATH_SEEKER),
                ..
            } => Some(at),
            _ => None,
        })
        .expect("Death Seeker landed");
    assert!(landed.within(cast_pos, rules::units(80)));
}

/// S10-13: Necrophos Reaper's Scythe does not cancel TP channel on a Debuff Immune enemy.
#[test]
fn necrophos_reapers_scythe_does_not_cancel_debuff_immune_channel() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::StatusFlags;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [necro, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::NECROPHOS)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::REAPERS_SCYTHE, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[necro, axe], secs(15.0));

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.wait_for_status(axe, StatusFlags::MAGIC_IMMUNE, secs(0.5));
    s.hero(axe).refresh_hero(true, false);
    s.hero(axe).order(Order::Use {
        slot: ItemSlot(bota_core::rules::TOWN_PORTAL_SLOT as u8),
        target: Target::None,
    });
    s.wait_for_status(axe, StatusFlags::CHANNELLING, secs(0.5));

    s.hero(necro).face_toward(axe);
    s.hero(necro)
        .cast_on(AbilityId::REAPERS_SCYTHE, axe)
        .until_cast();
    s.advance(secs(0.85));
    assert!(
        s.view(axe).has_status(StatusFlags::CHANNELLING),
        "Reaper's Scythe must not cancel TP channel on Debuff Immune Axe"
    );
}

/// H2-176: Necrophos Death Pulse must NOT launch projectiles at invisible enemies.
#[test]
fn necrophos_death_pulse_ignores_invisible_enemies() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [necro, bh]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(15)
            .learn(AbilityId::DEATH_PULSE, 4),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .east(220)
            .level(15)
            .learn(AbilityId::SHADOW_WALK, 4),
    ])
    .preset(RulePreset::SoloMid)
    .immortal_heroes(true)
    .with_fog()
    .build();

    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);

    let hp_before = s.view(bh).hp;
    s.hero(necro).cast(AbilityId::DEATH_PULSE).until_cast();
    s.advance(secs(1.5));
    assert_eq!(
        s.view(bh).hp,
        hp_before,
        "Death Pulse hit an invisible enemy without true sight (H2-176)"
    );
}

/// H2-174: Necrophos Reaper's Scythe stun duration (1.5s) must ignore Status Resistance
/// (live Dota 7.42a confirmed: `duration = 1.55` even with 24.4% Status Resistance).
#[test]
fn necrophos_reapers_scythe_stun_ignores_status_resistance() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let (mut s, [necro, axe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(12)
            .learn(AbilityId::REAPERS_SCYTHE, 2),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(15)
            .items([ItemId::SANGE_AND_YASHA; 2]),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(necro).cast_on(AbilityId::REAPERS_SCYTHE, axe);
    s.wait_status(axe, StatusFlags::STUNNED);
    let t0 = s.game_time();
    s.wait_status_end(axe, StatusFlags::STUNNED);
    let stun_dur = s.game_time() - t0;
    // 1.5s full duration; with status resistance reduction it drops to <= 1.2s.
    assert!(
        stun_dur >= ms(1430),
        "Reaper's Scythe stun was shortened by Status Resistance to {stun_dur:?} (expected 1.5s) (H2-174)"
    );
}
