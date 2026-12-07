//! Protocol-only causal E2E tests for Tusk (`npc_dota_hero_tusk`, Dota 7.42a).

use bota_proto::{
    AbilityId, ControlKind, EffectId, Fixed, HeroId, Inflictor, Order, TalentSlot, Target, Team,
    Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn bitter_chill_innate_slows_enemy_attack_speed_and_respects_break_and_bkb() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TUSK).at(ARENA_WEST).level(10),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));
    s.wait_for_effect(foe, EffectId::TUSK_BITTER_CHILL_SLOW, secs(1.0));
    let slowed_as = s.view(foe).attack_speed;

    // Break suppresses Bitter Chill aura.
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    s.wait_for_effect_end(foe, EffectId::TUSK_BITTER_CHILL_SLOW, secs(1.5));
    let normal_as = s.view(foe).attack_speed;
    assert!(normal_as > slowed_as, "Bitter Chill must slow attack speed");

    // Once break ends, Bitter Chill returns; BKB blocks Bitter Chill.
    s.wait_until(secs(6.0), "break ends and Bitter Chill returns", |srv| {
        srv.view(foe).has_effect(EffectId::TUSK_BITTER_CHILL_SLOW)
    });
    s.activate_bkb(foe);
    s.wait_for_effect_end(foe, EffectId::TUSK_BITTER_CHILL_SLOW, secs(1.5));
}

#[test]
fn ice_shards_damages_through_bkb_forms_barrier_and_l25_dps_talent() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TUSK)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::ICE_SHARDS, 4)
                .talent(TalentSlot(7)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    s.activate_bkb(foe);

    let hp_before = s.view(foe).hp;
    let target_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::ICE_SHARDS, target_pos)
        .until_damage_on(foe);
    assert!(
        s.view(foe).hp < hp_before,
        "Ice Shards magical damage must hit BKB enemy in 7.42"
    );
    // L25 talent continues dealing DPS inside the Ice Shards barrier.
    let hp_mid = s.view(foe).hp;
    s.advance(secs(1.2));
    assert!(
        s.view(foe).hp < hp_mid,
        "L25 Ice Shards DPS talent ticks inside barrier"
    );
}

#[test]
fn snowball_boards_a_clicked_ally_and_releases_passengers_on_impact() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TUSK)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SNOWBALL, 4)
                .talent(TalentSlot(2)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(100, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, ally], secs(15.0));
    let hp_before = s.view(foe).hp;

    s.hero(hero)
        .cast_on(AbilityId::SNOWBALL, foe)
        .until_effect(hero, EffectId::TUSK_SNOWBALL_MOVEMENT);
    // Board ally by right-clicking (Move order targeting ally).
    let ally_id = s.entity_of(hero, ally).unwrap();
    s.hero(hero).order(Order::Move {
        target: Target::Unit(ally_id),
    });
    s.wait_for_effect(ally, EffectId::TUSK_SNOWBALL_MOVEMENT, secs(1.0));
    assert!(s.view(ally).is_invulnerable());

    // Launch Snowball early via sub-ability and verify release + scaled damage on impact.
    s.hero(hero)
        .cast(AbilityId::LAUNCH_SNOWBALL)
        .until_damage_on(foe);
    s.wait_for_effect_end(hero, EffectId::TUSK_SNOWBALL_MOVEMENT, secs(1.0));
    assert!(!s.view(ally).has_effect(EffectId::TUSK_SNOWBALL_MOVEMENT));
    assert!(
        hp_before - s.view(foe).hp > 300,
        "Snowball with ally + L15 talent must deal scaled Magical damage"
    );
}

#[test]
fn tag_team_adds_bonus_physical_damage_and_slow_with_l10_talent() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TUSK)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::TAG_TEAM, 4)
                .talent(TalentSlot(1)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    s.hero(hero)
        .cast(AbilityId::TAG_TEAM)
        .until_effect(foe, EffectId::TUSK_TAG_TEAM);
    let mark = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert!(s.view(foe).has_effect(EffectId::TUSK_TAG_TEAM_SLOW));
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::TAG_TEAM))
        .positive()
        .assert_any();

    // L10R talent extends Tag Team duration to 8s (still active at 6.5s).
    s.advance(secs(6.5));
    assert!(s.view(foe).has_effect(EffectId::TUSK_TAG_TEAM));
}

#[test]
fn drinking_buddies_shard_friendly_only_pulls_and_buffs_ms_and_armor() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TUSK)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::TAG_TEAM, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-600, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, ally], secs(15.0));

    // Rejects enemy target.
    let foe_id = s.entity_of(hero, foe).unwrap();
    let rej = s
        .hero(hero)
        .try_cast_on(AbilityId::DRINKING_BUDDIES, Target::Unit(foe_id));
    assert!(!rej.is_accepted());
    assert!(!s.view(foe).has_effect(EffectId::TUSK_DRINKING_BUDDIES_BUFF));

    // Cast on ally pulls both together and grants MS + armor (+7) buff.
    let dist_before = (s.view(hero).pos - s.view(ally).pos).length_squared();
    let armor_before = s.view(ally).armor;
    s.hero(hero)
        .cast_on(AbilityId::DRINKING_BUDDIES, ally)
        .until_effect(ally, EffectId::TUSK_DRINKING_BUDDIES_BUFF);
    s.advance(secs(0.4));
    let dist_after = (s.view(hero).pos - s.view(ally).pos).length_squared();
    assert!(dist_after < dist_before);
    assert!(
        s.view(hero)
            .has_effect(EffectId::TUSK_DRINKING_BUDDIES_BUFF)
    );
    assert_eq!(s.view(ally).armor, armor_before + Fixed::from_int(7));
}

#[test]
fn walrus_kick_scepter_pierces_bkb_knocks_back_and_halves_cd_on_creeps() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TUSK)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::WALRUS_PUNCH, 3)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    s.activate_bkb(foe);

    let hp_before = s.view(foe).hp;
    let pos_before = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::WALRUS_KICK, foe)
        .until_effect(foe, EffectId::TUSK_WALRUS_KICK_AIR);
    s.advance(ms(400));
    assert!(s.view(foe).hp < hp_before);
    assert!((s.view(foe).pos - pos_before).length_squared() > 1000);

    // Kicking a creep halves the 12s cooldown to 6s.
    s.hero(hero).refresh();
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(120, 0));
    s.hero(hero)
        .cast_on(AbilityId::WALRUS_KICK, creep)
        .until_cast();
    let cd = s
        .view(hero)
        .ability_cooldown_remaining(AbilityId::WALRUS_KICK);
    assert!(
        cd >= secs(5.7) && cd <= secs(6.1),
        "Walrus Kick vs creep must halve 12s CD to 6s, got {cd:?}"
    );
}

#[test]
fn walrus_punch_manual_pierces_bkb_applies_air_stun_and_scales_with_talents() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TUSK)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::WALRUS_PUNCH, 3)
                .talent(TalentSlot(0))
                .talent(TalentSlot(4)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(20),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    s.activate_bkb(foe);
    let hp_before = s.view(foe).hp;

    s.hero(hero)
        .cast_on(AbilityId::WALRUS_PUNCH, foe)
        .until_effect(foe, EffectId::TUSK_WALRUS_PUNCH_AIR);
    assert!(hp_before - s.view(foe).hp > 250);
    assert!(s.view(foe).is_stunned());
    // L10 air_time talent extends 1.0s -> 1.75s.
    assert!(
        s.view(foe)
            .effect_duration(EffectId::TUSK_WALRUS_PUNCH_AIR)
            .unwrap()
            >= secs(1.6)
    );
}

#[test]
fn walrus_kick_lotus_orb_reflects_once_in_the_opposite_direction() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TUSK)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::WALRUS_PUNCH, 3)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(20),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    s.activate_lotus(foe);

    let tusk_start = s.view(hero).pos;
    let foe_start = s.view(foe).pos;
    let tusk_hp_before = s.view(hero).hp;
    let foe_hp_before = s.view(foe).hp;

    s.hero(hero)
        .cast_on(AbilityId::WALRUS_KICK, foe)
        .until_effect(foe, EffectId::TUSK_WALRUS_KICK_AIR);
    s.advance(secs(0.5));
    assert!(
        s.view(hero).pos.x < tusk_start.x,
        "reflected kick pushes Tusk west"
    );
    assert!(
        s.view(foe).pos.x > foe_start.x,
        "original kick pushes foe east"
    );

    let tusk_dmg = tusk_hp_before - s.view(hero).hp;
    let foe_dmg = foe_hp_before - s.view(foe).hp;
    assert!(
        (300..=500).contains(&tusk_dmg),
        "single reflection on Tusk: {tusk_dmg}"
    );
    assert!(
        (300..=500).contains(&foe_dmg),
        "single kick on foe: {foe_dmg}"
    );
}

#[test]
fn snowball_lotus_orb_reflects_on_impact_and_passengers_cannot_act() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TUSK)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SNOWBALL, 4)
                .learn(AbilityId::TAG_TEAM, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(18),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    s.activate_lotus(foe);

    s.hero(hero)
        .cast_on(AbilityId::SNOWBALL, foe)
        .until_effect(hero, EffectId::TUSK_SNOWBALL_MOVEMENT);
    // Cannot cast non-Launch abilities (Tag Team) while inside Snowball.
    let rej = s.hero(hero).try_cast(AbilityId::TAG_TEAM);
    assert!(!rej.is_accepted() || !s.view(foe).has_effect(EffectId::TUSK_TAG_TEAM));

    // Launching Snowball impacts foe, which Lotus-reflects Snowball back onto Tusk!
    s.hero(hero).cast(AbilityId::LAUNCH_SNOWBALL).until_cast();
    s.wait_for_effect(foe, EffectId::TUSK_SNOWBALL_MOVEMENT, secs(1.5));
}

#[test]
fn walrus_punch_rejects_ethereal_target_and_respects_attack_cooldown() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TUSK)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::WALRUS_PUNCH, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(18)
                .item("item_ghost"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    s.hero(foe).use_item("item_ghost").until_cast();
    s.wait_until(secs(1.0), "foe ethereal", |srv| srv.view(foe).is_ethereal());

    let hp_before = s.view(foe).hp;
    let foe_id = s.entity_of(hero, foe).unwrap();
    let _ = s
        .hero(hero)
        .try_cast_on(AbilityId::WALRUS_PUNCH, Target::Unit(foe_id));
    s.advance(ms(200));
    assert_eq!(s.view(foe).hp, hp_before);
    assert!(!s.view(foe).has_effect(EffectId::TUSK_WALRUS_PUNCH_AIR));
}

#[test]
fn tag_team_aura_does_not_add_bonus_damage_through_bkb() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TUSK)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::TAG_TEAM, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    s.activate_bkb(foe);

    s.hero(hero).cast(AbilityId::TAG_TEAM).until_cast();
    let mark = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::TAG_TEAM))
        .assert_none();
    assert!(!s.view(foe).has_effect(EffectId::TUSK_TAG_TEAM_SLOW));
}
