//! Black-box causal E2E tests for Death Prophet (7.42a).

use bota_core::{Talent, hero_def, rules};
use bota_proto::{
    AbilityId as Ab, ControlKind, CreepTier, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, TestServer, dist_units, east, secs};

#[track_caller]
fn assert_near(actual: Fixed, thousandths: i32, context: &str) {
    let expected = Fixed::from_ratio(thousandths, 1000);
    assert!(
        (actual - expected).abs() < Fixed::from_ratio(1, 1000),
        "{context}: expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn death_prophet_spawns_universal_with_witchcraft() {
    let (s, [dp, _foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 400);
    let def = hero_def(HeroId::DEATH_PROPHET).expect("death prophet def");
    assert_eq!(def.unit.primary, None, "Death Prophet is Universal");
    assert_eq!(s.view(dp).primary, None);
    assert_eq!(s.view(dp).attack_damage_min, 45);
    assert!(
        s.view(dp).move_speed > Fixed::from_int(295),
        "L1 Witchcraft passive raises Death Prophet MS above base 295: {:?}",
        s.view(dp).move_speed
    );
}

#[test]
fn death_prophet_universal_damage_scales_with_str_agi_int() {
    let (mut s, [dp, _foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 400);
    assert_eq!(s.view(dp).attack_damage_min, 45);
    s.hero(dp).item(ItemId::OGRE_AXE);
    assert_eq!(s.view(dp).attack_damage_min, 50);
    s.hero(dp).item(ItemId::BLADE_OF_ALACRITY);
    assert_eq!(s.view(dp).attack_damage_min, 54);
    s.hero(dp).item(ItemId::STAFF_OF_WIZARDRY);
    assert_eq!(s.view(dp).attack_damage_min, 59);
}

#[test]
fn crypt_swarm_cone_wave_l20_talent_and_shard_charges_slow() {
    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 550);
    s.hero(dp).level(20).learn(Ab::CRYPT_SWARM, 4);
    s.hero(foe).stop();
    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(dp).cast_on(Ab::CRYPT_SWARM, foe_pos);
    s.advance(secs(0.75));
    assert_eq!(
        s.events_for(dp)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::CRYPT_SWARM))
            .amounts(),
        [238]
    );

    // L20 talent (+110 Magical) + Shard (2 charges, 1s use CD, 100% slow).
    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 550);
    s.hero(dp)
        .level(20)
        .learn(Ab::CRYPT_SWARM, 4)
        .talent(Talent::CryptSwarmDamage)
        .shard()
        .control(dp, ControlKind::Disarm, secs(10.0));
    s.hero(foe).stop();
    let pos2 = s.view(foe).pos;
    let mark1 = s.checkpoint();
    s.hero(dp).cast_on(Ab::CRYPT_SWARM, pos2);
    s.advance(secs(0.75));
    assert_eq!(
        s.events_for(dp)
            .since(mark1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::CRYPT_SWARM))
            .amounts(),
        [318]
    );
    assert!(
        s.view(foe).has_effect(Ef::CRYPT_SWARM_SLOW),
        "Shard Crypt Swarm applies 100% slow"
    );

    // Second charge fires after 1s between-cast CD without waiting full 7s recharge.
    s.advance(secs(0.6));
    let mark2 = s.checkpoint();
    s.hero(dp).cast_on(Ab::CRYPT_SWARM, pos2);
    s.advance(secs(1.0));
    assert_eq!(
        s.events_for(dp)
            .since(mark2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::CRYPT_SWARM))
            .amounts(),
        [318]
    );
}

#[test]
fn silence_projectile_applies_aoe_silence_and_l15_aoe_talent() {
    let target_spot = east(ARENA_WEST, 350 + 520);

    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 350);
    s.hero(dp).level(15).learn(Ab::SILENCE, 4);
    s.hero(foe).stop();
    s.hero(dp).cast_on(Ab::SILENCE, target_spot);
    s.advance(secs(1.0));
    assert!(
        !s.view(foe).is_silenced(),
        "foe at 520u is outside base 450u Silence radius"
    );

    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 350);
    s.hero(dp)
        .level(15)
        .learn(Ab::SILENCE, 4)
        .talent(Talent::SilenceAoe);
    s.hero(foe).stop();
    s.hero(dp).cast_on(Ab::SILENCE, target_spot);
    s.wait_for_effect(foe, Ef::DEATH_PROPHET_SILENCE, secs(1.5));
    assert!(s.view(foe).is_silenced());
}

#[test]
fn spirit_siphon_drains_heals_breaks_on_range_and_scepter_steals_as() {
    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 350);
    s.hero(dp)
        .level(15)
        .learn(Ab::SPIRIT_SIPHON, 4)
        .item("item_ultimate_scepter")
        .control(dp, ControlKind::Disarm, secs(15.0))
        .control(foe, ControlKind::Disarm, secs(15.0));
    s.hero(foe).item("item_moon_shard").stop();

    let max_hp = s.view(dp).max_hp;
    s.set_hp(dp, max_hp - 300);
    let dp_hp_start = s.view(dp).hp;
    let dp_as_before = s.view(dp).attack_speed;
    let foe_as_before = s.view(foe).attack_speed;

    let mark = s.checkpoint();
    s.hero(dp).cast_on(Ab::SPIRIT_SIPHON, foe).until_cast();
    s.wait_for_effect(foe, Ef::SPIRIT_SIPHON_SLOW, secs(1.0));
    assert!(s.view(dp).has_effect(Ef::SPIRIT_SIPHON));
    assert_eq!(
        s.view(dp).attack_speed,
        dp_as_before + 120,
        "Scepter Spirit Siphon grants +120 AS to Death Prophet"
    );
    assert_eq!(
        s.view(foe).attack_speed,
        foe_as_before - 120,
        "Scepter Spirit Siphon slows enemy hero AS by 120"
    );

    s.advance(secs(2.35));
    let pulses = s
        .events_for(dp)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::SPIRIT_SIPHON))
        .amounts();
    assert_eq!(pulses, [21; 9]);
    assert!(
        s.view(dp).hp > dp_hp_start,
        "Spirit Siphon heals Death Prophet"
    );

    s.hero(foe).at(east(ARENA_WEST, 900));
    s.wait_for_effect_end(foe, Ef::SPIRIT_SIPHON_SLOW, secs(0.5));
}

#[test]
fn exorcism_spawns_spirits_damages_and_l25_unslowable() {
    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 200);
    s.hero(dp)
        .level(25)
        .learn(Ab::EXORCISM, 3)
        .talent(Talent::ExorcismSpirits)
        .talent(Talent::ExorcismUnslowable)
        .control(dp, ControlKind::Disarm, secs(15.0))
        .control(foe, ControlKind::Disarm, secs(15.0));
    s.hero(foe).learn(Ab::ROT, 1).stop();

    let foe_hp_before = s.view(foe).hp;
    s.hero(dp).cast(Ab::EXORCISM);
    s.wait_for_effect(dp, Ef::EXORCISM, secs(1.5));

    let ms_before_slow = s.view(dp).move_speed;
    s.hero(foe).cast(Ab::ROT);
    s.advance(secs(0.5));
    assert_eq!(
        s.view(dp).move_speed,
        ms_before_slow,
        "L25 talent makes Death Prophet unslowable during Exorcism"
    );

    s.wait_until(secs(4.0), "Exorcism spirits damage nearby enemy", |s| {
        s.view(foe).hp < foe_hp_before
    });
}

#[test]
fn witchcraft_ms_scales_with_level_and_attacks_launch_healing_ghosts() {
    let (mut s, [dp, nyx]) =
        TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::NYX_ASSASSIN, 350);
    s.hero(dp).hold();
    s.hero(nyx).level(6).learn(Ab::VENDETTA, 1).hold();
    let ms_l1 = s.view(dp).move_speed;
    s.hero(dp).level(25).talent(Talent::WitchcraftSpirit);
    let ms_l25 = s.view(dp).move_speed;
    assert_near(ms_l1, 296_475, "Witchcraft MS at level 1");
    assert_near(ms_l25, 331_875, "Witchcraft MS at level 25");

    // Pure Break (Nyx Vendetta, no 200 MS Silver Edge cap) suspends Witchcraft MS bonus -> exact 295.0!
    s.hero(nyx)
        .at(east(ARENA_WEST, 110))
        .cast(Ab::VENDETTA)
        .until_cast();
    s.hero(nyx).attack(dp);
    s.wait_until(secs(2.0), "Nyx Vendetta applies pure Break", |s| {
        s.view(dp).is_broken()
    });
    s.hero(nyx).at(east(ARENA_WEST, 350)).hold();
    assert_near(
        s.view(dp).move_speed,
        295_000,
        "Break suspends Witchcraft MS bonus",
    );
    s.wait_until(secs(7.0), "Break expires", |s| !s.view(dp).is_broken());

    let max_hp = s.view(dp).max_hp;
    s.set_hp(dp, max_hp - 300);
    s.hero(nyx)
        .control(nyx, ControlKind::Disarm, secs(10.0))
        .hold();
    let dp_hp_before = s.view(dp).hp;
    let mark = s.checkpoint();
    s.hero(dp).attack(nyx);
    s.wait_until(
        secs(3.5),
        "returning Witchcraft ghosts heal Death Prophet",
        |s| {
            s.healed_on_by(dp, dp, Inflictor::Ability(Ab::WITCHCRAFT), mark) > 0
                && s.view(dp).hp > dp_hp_before
        },
    );
}

#[test]
fn l10_stat_talents_apply_hp_and_damage() {
    let (mut s, [dp, _foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 400);
    s.hero(dp).level(10);
    let hp_before = s.view(dp).max_hp;
    s.hero(dp).talent(Talent::Hp200);
    assert_eq!(s.view(dp).max_hp, hp_before + 200);

    // Level 27 allows taking the opposite L10 branch as well.
    s.hero(dp).level(27);
    let dmg_before = s.view(dp).attack_damage;
    s.hero(dp).talent(Talent::AttackDamage20);
    assert_eq!(s.view(dp).attack_damage, dmg_before + 20);
}

#[test]
fn exorcism_skips_ethereal_and_credits_only_post_mitigation_damage() {
    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 300);
    s.hero(dp)
        .level(18)
        .learn(Ab::EXORCISM, 3)
        .control(dp, ControlKind::Disarm, secs(50.0))
        .control(foe, ControlKind::Disarm, secs(50.0))
        .stop();
    s.hero(foe).item(ItemId::GHOST_SCEPTER).stop();

    s.hero(foe).use_item(ItemId::GHOST_SCEPTER);
    s.wait_until(secs(0.5), "foe is ethereal", |s| s.view(foe).is_ethereal());
    let foe_hp_before = s.view(foe).hp;

    s.hero(dp).cast(Ab::EXORCISM);
    s.advance(secs(3.0));
    assert_eq!(
        s.view(foe).hp,
        foe_hp_before,
        "Ethereal target takes no Exorcism physical damage"
    );

    // Park foe away before Ghost Scepter expires and let Exorcism expire: 0 heal credit!
    s.hero(foe).at(east(ARENA_WEST, 4000));
    let max_hp = s.view(dp).max_hp;
    s.set_hp(dp, max_hp - 300);
    let mark = s.checkpoint();
    s.wait_for_effect_end(dp, Ef::EXORCISM, secs(45.0));
    assert_eq!(
        s.healed_on_by(dp, dp, Inflictor::Ability(Ab::EXORCISM), mark),
        0,
        "Ethereal target must not grant phantom Exorcism heal credit"
    );
}

#[test]
fn death_clears_exorcism_spirits_and_siphon_across_immediate_buyback() {
    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 300);
    s.hero(dp)
        .level(18)
        .learn(Ab::SPIRIT_SIPHON, 4)
        .learn(Ab::EXORCISM, 3)
        .item("item_ultimate_scepter")
        .add_gold(10_000)
        .control(dp, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).stop();

    s.hero(dp).cast(Ab::EXORCISM).until_cast();
    s.hero(dp).cast_on(Ab::SPIRIT_SIPHON, foe).until_cast();
    s.wait_for_effect(foe, Ef::SPIRIT_SIPHON_SLOW, secs(1.0));
    assert!(s.view(dp).has_effect(Ef::EXORCISM));

    s.hero(dp).suicide();
    s.wait_until(secs(0.5), "DP dies", |s| {
        s.try_view(dp).is_none_or(|u| u.hp == 0)
    });
    assert!(
        !s.view(foe).has_effect(Ef::SPIRIT_SIPHON_SLOW),
        "Victim's Spirit Siphon debuff cleared immediately on caster death"
    );

    s.hero(dp).buyback();
    s.wait_until(secs(1.0), "DP bought back", |s| {
        s.try_view(dp).is_some_and(|u| u.hp > 0)
    });
    assert!(!s.view(dp).has_effect(Ef::EXORCISM));

    // Move DP back beside foe and verify no lingering Exorcism or Siphon damage fires.
    let foe_pos = s.view(foe).pos;
    s.hero(dp).at(east(foe_pos, -250)).stop();
    let mark = s.checkpoint();
    s.advance(secs(1.5));
    assert!(
        s.events_for(dp)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::EXORCISM))
            .amounts()
            .is_empty(),
        "Exorcism spirits must not survive death across buyback"
    );
    assert!(
        s.events_for(dp)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::SPIRIT_SIPHON))
            .amounts()
            .is_empty(),
        "Spirit Siphon must not survive death across buyback"
    );
}

#[test]
fn charges_tick_while_dead_and_refresh_restores_them() {
    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 300);
    s.hero(dp).level(10).learn(Ab::SPIRIT_SIPHON, 1);

    s.hero(dp).cast_on(Ab::SPIRIT_SIPHON, foe).until_cast();
    s.advance(secs(0.3));
    let rec_before = s.view(dp).ability(Ab::SPIRIT_SIPHON).charge_restore_left;
    assert!(s.ticks_to_dur(rec_before) > secs(1.0));

    s.hero(dp).suicide();
    s.wait_until(secs(0.5), "DP dies", |s| {
        s.try_view(dp).is_none_or(|u| u.hp == 0)
    });
    s.advance(secs(3.0));
    s.hero(dp).respawn();
    s.wait_until(secs(0.5), "DP respawns", |s| s.try_view(dp).is_some());
    let rec_after = s.view(dp).ability(Ab::SPIRIT_SIPHON).charge_restore_left;
    let delta = s.ticks_to_dur(rec_before.saturating_sub(rec_after));
    assert!(
        delta >= secs(2.8) && delta <= secs(3.4),
        "Charge recharge timer must keep ticking while dead (~3.0s elapsed): got {delta:?}"
    );

    s.hero(dp).refresh_hero(true, true);
    let ab = s.view(dp).ability(Ab::SPIRIT_SIPHON);
    assert_eq!(ab.charges, 1, "refresh restores charges");
    assert_eq!(ab.charge_restore_left, 0, "refresh clears recharge timer");
}

#[test]
fn linken_blocked_spirit_siphon_spends_charge_and_shard_cd_preserved() {
    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 300);
    s.hero(dp)
        .level(15)
        .learn(Ab::CRYPT_SWARM, 4)
        .learn(Ab::SPIRIT_SIPHON, 2);
    s.hero(foe).item(ItemId::LINKENS_SPHERE).stop();

    s.hero(dp).cast_on(Ab::SPIRIT_SIPHON, foe).until_cast();
    s.advance(secs(0.3));
    assert!(
        !s.view(foe).has_effect(Ef::SPIRIT_SIPHON),
        "Linken's Sphere blocks Spirit Siphon tether"
    );
    assert_eq!(
        s.view(dp).ability(Ab::SPIRIT_SIPHON).charges,
        1,
        "Linken-blocked Spirit Siphon must still spend 1 charge"
    );

    // Shard Crypt Swarm: charge restoring while 1s between-cast CD is active must not wipe CD.
    s.hero(dp).shard();
    let foe_pos = s.view(foe).pos;
    s.hero(dp).cast_on(Ab::CRYPT_SWARM, foe_pos).until_cast();
    s.wait_until(secs(8.0), "charge restore near completion", |s| {
        let left = s.view(dp).ability(Ab::CRYPT_SWARM).charge_restore_left;
        left > 0 && s.ticks_to_dur(left) <= secs(0.4)
    });
    s.hero(dp).cast_on(Ab::CRYPT_SWARM, foe_pos).until_cast();
    assert_eq!(s.view(dp).ability(Ab::CRYPT_SWARM).charges, 0);
    s.wait_until(secs(1.0), "charge restores 0 -> 1", |s| {
        s.view(dp).ability(Ab::CRYPT_SWARM).charges == 1
    });
    assert!(
        s.view(dp).ability(Ab::CRYPT_SWARM).cooldown_left > 0,
        "Charge restoration must not wipe Shard Crypt Swarm's active between-cast cooldown"
    );
}

#[test]
fn exorcism_tower_damage_and_per_spirit_return_heal() {
    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 5000);
    s.hero(dp)
        .level(6)
        .learn(Ab::EXORCISM, 1)
        .control(dp, ControlKind::Disarm, secs(50.0));
    s.hero(foe).at(east(ARENA_WEST, 5000)).stop();

    let tower = s.tower(dp, Team::Dire, 1, 1);
    let tower_pos = s.unit_view(tower).pos;
    let dp_spot = east(tower_pos, -300);
    s.hero(dp).at(dp_spot).stop();

    let tower_hp0 = s.unit_view(tower).hp;
    let tower_mark = s.checkpoint();
    s.hero(dp).cast(Ab::EXORCISM);
    s.wait_until(secs(4.0), "first Exorcism spirit hits Dire T1 tower", |s| {
        s.unit_view(tower).hp < tower_hp0
    });
    let first_hit = tower_hp0 - s.unit_view(tower).hp;
    assert!(
        first_hit > 0 && first_hit <= 12,
        "L1 Exorcism spirit hit vs Dire T1 tower must apply 50% building * 50% hero-vs-structure (~9-10 dmg): got {first_hit}"
    );
    let _ = tower_mark;

    // Move DP away from tower, damage DP, and let 35s Exorcism expire so spirits return and heal.
    s.advance(secs(3.0));
    s.hero(dp).at(ARENA_WEST).stop();
    let max_hp = s.view(dp).max_hp;
    s.set_hp(dp, max_hp - 300);
    let hp_before_return = s.view(dp).hp;
    s.wait_for_effect_end(dp, Ef::EXORCISM, secs(45.0));
    s.wait_until(
        secs(12.0),
        "returning Exorcism spirits arrive and heal DP",
        |s| s.view(dp).hp > hp_before_return + 50,
    );
}

#[test]
fn witchcraft_attack_spirit_travels_at_1300_and_is_disjointable() {
    assert_eq!(rules::WITCHCRAFT_ATTACK_SPIRIT_SPEED, 1300);

    // Control: without Blink, Witchcraft attack-spirit hits foe.
    let (mut s, [dp, foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 450);
    s.hero(dp).level(6);
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(10.0))
        .stop();
    let mark = s.checkpoint();
    s.hero(dp).attack(foe);
    s.wait_until(secs(2.0), "DP attack lands", |s| {
        s.events_for(dp)
            .since(mark)
            .damaged(foe)
            .by_attack()
            .count()
            >= 1
    });
    s.hero(dp).stop();
    s.wait_until(secs(2.0), "Witchcraft spirit hits foe", |s| {
        s.events_for(dp)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::WITCHCRAFT))
            .count()
            >= 1
    });

    // Disjoint: Witchcraft spirit (1300 speed) travels faster than DP's attack (1000 speed), so wait for
    // the attack + spirit projectiles to launch and disjoint immediately with Blink Dagger (0 cast point).
    let mid = bota_proto::Vec2::from_ints(7000, 7000);
    let (mut s, [dp, am]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::ANTIMAGE, 550);
    s.hero(dp).at(mid).level(6).hold();
    s.hero(am)
        .at(bota_testkit::offset(mid, 380, 380))
        .item(ItemId::BLINK_DAGGER)
        .control(am, ControlKind::Disarm, secs(10.0))
        .hold();
    let mark2 = s.checkpoint();
    s.hero(dp).attack(am);
    s.wait_until(
        secs(2.0),
        "DP attack and Witchcraft spirit in flight",
        |s| !s.view_of(dp).projectiles.is_empty(),
    );
    s.hero(dp).hold();
    let am_before = s.view(am).pos;
    let blink_dest = bota_proto::Vec2::from_ints(7950, 7950);
    s.hero(am)
        .use_item_on(ItemId::BLINK_DAGGER, blink_dest)
        .until_completed()
        .hold();
    s.advance(secs(1.5));
    assert!(
        dist_units(s.view(am).pos, am_before) > 500,
        "Anti-Mage blinked away: before={am_before:?}, after={:?}, dest={blink_dest:?}",
        s.view(am).pos
    );
    assert!(
        s.events_for(dp)
            .since(mark2)
            .damaged(am)
            .by(Inflictor::Ability(Ab::WITCHCRAFT))
            .amounts()
            .is_empty(),
        "outbound Witchcraft attack-spirit must be disjointable"
    );
}

#[test]
fn death_prophet_silence_requires_cast_range_at_release() {
    let (mut s, [dp, _foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 1600);
    s.hero(dp)
        .learn(Ab::SILENCE, 1)
        .control(dp, ControlKind::Root, secs(10.0));
    let mana = s.view(dp).mana;
    let far = east(ARENA_WEST, 4000);
    let near = east(ARENA_WEST, 300);

    s.hero(dp).cast_on(Ab::SILENCE, far);
    s.advance(secs(0.6));
    assert_eq!(
        s.view(dp).mana,
        mana,
        "out-of-range Silence must not spend mana"
    );
    assert_eq!(s.view(dp).ability(Ab::SILENCE).cooldown_left, 0);

    s.hero(dp).cast_on(Ab::SILENCE, near).until_cast();
    assert!(s.view(dp).ability(Ab::SILENCE).cooldown_left > 0);
}

#[test]
fn crypt_swarm_requires_cast_range_at_release() {
    let (mut s, [dp, _foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 1600);
    s.hero(dp)
        .learn(Ab::CRYPT_SWARM, 1)
        .control(dp, ControlKind::Root, secs(10.0));
    let mana = s.view(dp).mana;
    let far = east(ARENA_WEST, 4000);
    let near = east(ARENA_WEST, 300);

    s.hero(dp).cast_on(Ab::CRYPT_SWARM, far);
    s.advance(secs(0.6));
    assert_eq!(
        s.view(dp).mana,
        mana,
        "out-of-range Crypt Swarm must not spend mana"
    );
    assert_eq!(s.view(dp).ability(Ab::CRYPT_SWARM).cooldown_left, 0);

    s.hero(dp).cast_on(Ab::CRYPT_SWARM, near).until_cast();
    assert!(s.view(dp).ability(Ab::CRYPT_SWARM).cooldown_left > 0);
}

#[test]
fn crypt_swarm_casts_at_eldwurms_edda_rank_and_outdamages_rank_four() {
    let dealt = |edda: bool| {
        let (mut s, [dp, foe]) =
            TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 550);
        s.hero(dp).level(20).learn(Ab::CRYPT_SWARM, 4);
        if edda {
            s.hero(dp)
                .item(ItemId::ELDWURMS_EDDA)
                .consume_edda(Ab::CRYPT_SWARM);
        }
        s.hero(foe).stop();
        let at = s.view(foe).pos;
        let mark = s.checkpoint();
        s.hero(dp).cast_on(Ab::CRYPT_SWARM, at);
        s.advance(secs(0.75));
        s.events_for(dp)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::CRYPT_SWARM))
            .amounts()
    };
    assert_eq!(dealt(false), [238]);
    assert_eq!(dealt(true), [265]);
}

#[test]
fn spirit_siphon_drains_every_point_of_its_damage_per_second() {
    let (mut s, [dp, _foe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::PUDGE, 1500);
    s.hero(dp)
        .level(15)
        .learn(Ab::SPIRIT_SIPHON, 1)
        .control(dp, ControlKind::Disarm, secs(15.0));
    let creep = s.spawn_demo_lane_creep(
        dp,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 300),
    );
    s.unit(creep).hold();
    assert_eq!(s.unit_view(creep).magic_resist, Fixed::ZERO);

    let mark = s.checkpoint();
    s.hero(dp).cast_on(Ab::SPIRIT_SIPHON, creep);
    s.advance(secs(7.5));
    let reports = s
        .events_for(dp)
        .since(mark)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(Ab::SPIRIT_SIPHON))
        .amounts();
    // 25 DPS for 6s at 4 beats/s reports 7 for each 6.25 beat (24 beats total).
    assert_eq!(reports, [7; 24]);
}

#[test]
fn death_prophet_spirit_siphon_resumes_damage_after_self_cyclone() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dp, axe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::AXE, 200);
    s.hero(dp).learn(AbilityId::SPIRIT_SIPHON, 1);
    s.hero(axe).item(ItemId::CYCLONE);
    let siphon = Inflictor::Ability(AbilityId::SPIRIT_SIPHON);
    let m1 = s.checkpoint();
    s.hero(dp).cast_on(AbilityId::SPIRIT_SIPHON, axe);
    s.wait_until(secs(1.0), "Spirit Siphon damages Axe before Cyclone", |s| {
        s.events_for(axe).since(m1).damaged(axe).by(siphon).any()
    });
    s.hero(axe).use_item_on(ItemId::CYCLONE, axe);
    s.wait_until(secs(0.5), "Axe cycloned", |s| {
        s.view(axe).has_status(StatusFlags::INVULNERABLE)
    });
    s.wait_until(secs(3.0), "Axe lands from Cyclone", |s| {
        !s.view(axe).has_status(StatusFlags::INVULNERABLE)
    });
    let m2 = s.checkpoint();
    s.advance(secs(0.6));
    s.events_for(axe)
        .since(m2)
        .damaged(axe)
        .by(siphon)
        .assert_any();
}

#[test]
fn death_prophet_manta_illusion_summons_a_witchcraft_ghost_on_attack() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dp, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DEATH_PROPHET)
                .at(ARENA_WEST)
                .item("item_manta"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hero(dp)
        .use_item("item_manta")
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Manta illusion exists", |srv| {
        srv.find_unit(dp, |u| u.effects.iter().any(|e| e.id == EffectId::ILLUSION))
            .is_some()
    });
    let illusion = s.require_unit(dp, |u| u.effects.iter().any(|e| e.id == EffectId::ILLUSION));
    s.hero(dp).stop();
    let mark = s.checkpoint();
    s.unit(illusion).attack(axe);
    s.advance(secs(3.0));
    let axe_id = s.entity_of(dp, axe).unwrap();
    let attacks = s
        .events_for(dp)
        .since(mark)
        .all()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { source: Some(src), target, amount, inflictor: None, .. }
                    if src == illusion.id() && target == axe_id && amount > 0
            )
        })
        .count();
    assert!(attacks > 0, "illusion landed normal attacks");
    let ghosts = s
        .events_for(dp)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::WITCHCRAFT)
        .count();
    assert!(
        ghosts > 0,
        "Witchcraft ghost hit after Manta illusion attack"
    );
}

#[test]
fn scepter_spirit_siphon_reduces_lane_creep_attack_speed() {
    use bota_core::rules;
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dp, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DEATH_PROPHET)
                .at(ARENA_WEST)
                .learn(AbilityId::SPIRIT_SIPHON, 1)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.create_creeps(dp, true, ARENA_EAST);
    let dp_pos = s.view(dp).pos;
    let creep = s.require_unit(dp, |u| {
        u.team == Team::Dire
            && u.kind == UnitKind::CreepMelee
            && u.pos.within(dp_pos, rules::units(400))
    });
    let before = s.unit_view(creep).attack_speed;
    s.hero(dp).cast_on(AbilityId::SPIRIT_SIPHON, creep);
    s.wait_for_unit_effect(creep, EffectId::SPIRIT_SIPHON_SLOW, secs(1.0));
    let after = s.unit_view(creep).attack_speed;
    let expected = (before + (-120).max(rules::MIN_IAS)).max(rules::MIN_ATTACK_SPEED);
    assert_eq!(after, expected);
}

#[test]
fn death_prophet_silence_flight_is_visible_live_and_in_replay() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ReplayRecord;
    use bota_proto::ServerMsg;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_proto::WorldView;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    fn assert_published_flight(
        caster_hero: HeroId,
        ability: AbilityId,
        arrived: impl Fn(&TestServer, SeatHandle) -> bool,
    ) {
        let (mut s, [caster, axe]) = TestServer::builder()
            .arena_defaults()
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(caster_hero)
                    .at(ARENA_WEST)
                    .learn(ability, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(0, 700)),
            ])
            .build();
        let aim = s.view(axe).pos;
        let in_flight = |v: &WorldView| {
            v.projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(ability)))
        };
        s.hero(caster).cast_on(ability, aim);
        let mut live = false;
        for _ in 0..60 {
            if arrived(&s, axe) {
                break;
            }
            live |= in_flight(&s.view_of(caster));
            s.advance(ms(34));
        }
        assert!(arrived(&s, axe), "{ability:?} hit enemy at aim point");
        let impact_time = s.game_time();
        let team_views = s.project_replay_views(Team::Radiant);
        let team_replay = team_views
            .iter()
            .take_while(|&(&t, _)| t < impact_time)
            .any(|(_, v)| in_flight(v));
        let full_replay = s.replay_records().iter().any(
            |rec| matches!(rec, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if in_flight(view)),
        );
        assert!(
            live && full_replay && team_replay,
            "{ability:?} in-flight: live={live}, full_replay={full_replay}, team_replay={team_replay}"
        );
    }

    assert_published_flight(HeroId::DEATH_PROPHET, AbilityId::SILENCE, |s, axe| {
        s.view(axe).has_effect(EffectId::DEATH_PROPHET_SILENCE)
    });
}

#[test]
fn death_prophet_spirit_siphon_damage_pierces_debuff_immunity() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let measure = |bkb: bool| -> i32 {
        let (mut s, [dp, axe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::AXE, 250);
        s.hero(dp).skills(&[(AbilityId::SPIRIT_SIPHON, 1)]);
        s.hero(axe)
            .root_self(secs(15.0))
            .disarm_self(secs(15.0))
            .at(arena_east(250));
        if bkb {
            s.hero(axe)
                .item("item_black_king_bar")
                .use_item("item_black_king_bar")
                .until_cast();
            s.wait_for_status(axe, StatusFlags::DEBUFF_IMMUNE, secs(0.5));
        }
        let mark = s.checkpoint();
        s.hero(dp)
            .cast_on(AbilityId::SPIRIT_SIPHON, axe)
            .until_cast();
        s.advance(secs(1.05));
        s.ability_damage_since(dp, mark, AbilityId::SPIRIT_SIPHON, axe)
    };
    assert_eq!((measure(false), measure(true)), (20, 8));
}

#[test]
fn death_prophet_witchcraft_return_heal_scales_from_actual_damage_dealt() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [dp, axe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::AXE, 500);
    s.hero(dp).level(15).item(ItemId::RAPIER).set_pools(30, 100);
    s.hero(axe)
        .item("item_pavise")
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(500));

    s.hero(dp).attack(axe).until_hit();
    s.hero(dp).stop();
    s.hero(axe).use_item_on("item_pavise", axe).until_cast();
    let axe_hp0 = s.view(axe).hp;
    let mark = s.checkpoint();
    let mut prev_dp_hp = s.view(dp).hp;
    let mut max_tick_heal = 0i32;
    let mut barrier_hit = false;
    for _ in 0..90 {
        s.advance(ms(33));
        let hp = s.view(dp).hp;
        max_tick_heal = max_tick_heal.max(hp - prev_dp_hp);
        prev_dp_hp = hp;
        if s.view(axe).barriers.iter().any(|b| b.remaining < b.maximum) {
            barrier_hit = true;
        }
    }
    let witchcraft_healed: i32 = s
        .events_for(dp)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                inflictor: Some(Inflictor::Ability(AbilityId::WITCHCRAFT)),
                amount,
                ..
            } => Some(amount),
            _ => None,
        })
        .sum();
    assert!(barrier_hit);
    assert!(s.view(axe).hp >= axe_hp0);
    assert_eq!(witchcraft_healed, 0);
    assert!(max_tick_heal <= 3);
}
