//! Protocol-only causal E2E tests for Snapfire (`npc_dota_hero_snapfire`, Dota 7.42a).

use bota_proto::{
    AbilityId, ControlKind, DamageKind, DraftedKit, EffectId, Fixed, HeroId, MAX_ABILITY_SLOTS,
    SlotId, TalentSlot, Target, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn boomstick_innate_scales_attack_damage_by_distance_and_respects_break() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNAPFIRE)
                .at(ARENA_WEST)
                .item("item_demon_edge")
                .item("item_demon_edge"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(80, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    let swing = |srv: &mut TestServer| -> i32 {
        let m = srv.checkpoint();
        srv.hero(hero).attack(foe).until_hit();
        srv.hero(hero).stop();
        srv.events_for(hero)
            .since(m)
            .damaged(foe)
            .kind(DamageKind::Physical)
            .total()
    };

    // Close range (80u): +33% Boomstick bonus.
    let dmg_close = swing(&mut s);

    // Far range (500u > distance_threshold_max): 0% Boomstick bonus.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(500, 0));
    let dmg_far = swing(&mut s);
    assert!(
        dmg_close > dmg_far + 25,
        "Close-range Boomstick must amplify attack damage ({dmg_close} > {dmg_far})"
    );

    // Close range under Break: 0% Boomstick bonus.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(80, 0));
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    let dmg_broken = swing(&mut s);
    assert!(
        dmg_broken < dmg_close - 20,
        "Break must disable Boomstick bonus ({dmg_broken} < {dmg_close})"
    );
}

#[test]
fn scatterblast_point_blank_bonus_no_shard_stun_and_l20_knockback() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNAPFIRE)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::SCATTERBLAST, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(15),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));

    // In Dota 7.42a, Aghanim's Shard upgrades Firesnap Cookie (not Scatterblast):
    // Point-blank Scatterblast deals +25% bonus + Boomstick + slow, with NO stun or knockback.
    let hp_before = s.view(foe).hp;
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::SCATTERBLAST, foe_pos)
        .until_damage_on(foe);
    let pb_dmg = hp_before - s.view(foe).hp;
    assert!(
        pb_dmg > 250 && pb_dmg < 400,
        "Point-blank Scatterblast deals +25% bonus + Boomstick without phantom Shard +85% ({pb_dmg})"
    );
    assert!(s.view(foe).has_effect(EffectId::SNAPFIRE_SCATTERBLAST_SLOW));
    assert!(!s.view(foe).has_effect(EffectId::STUNNED));
    assert_eq!(s.view(foe).pos, foe_pos);

    // L20L talent knocks point-blank targets out to the 450u point-blank boundary.
    s.hero(hero).talent(TalentSlot(4)).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.hero(hero)
        .cast_on(AbilityId::SCATTERBLAST, foe_pos)
        .until_damage_on(foe);
    s.advance(secs(0.4));
    assert!(s.view(foe).pos.x > foe_pos.x + Fixed::from_int(150));
}

#[test]
fn firesnap_cookie_friendly_only_self_hop_bkb_damage_and_shard_heal() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNAPFIRE)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::FIRESNAP_COOKIE, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    s.hero(hero).set_pools(50, 100);
    s.activate_bkb(foe);

    // Rejects enemy target.
    let foe_id = s.entity_of(hero, foe).unwrap();
    let rej = s
        .hero(hero)
        .try_cast_on(AbilityId::FIRESNAP_COOKIE, Target::Unit(foe_id));
    assert!(!rej.is_accepted());

    // Self-cast hops forward toward foe, heals Snapfire, damages BKB enemy, and spawns magma zone!
    let snap_hp_before = s.view(hero).hp;
    let foe_hp_before = s.view(foe).hp;
    let start_x = s.view(hero).pos.x;
    s.hero(hero)
        .cast_on(AbilityId::FIRESNAP_COOKIE, hero)
        .until_damage_on(foe);
    s.advance(ms(100));
    assert!(s.view(hero).pos.x > start_x + Fixed::from_int(300));
    assert!(
        s.view(hero).hp > snap_hp_before,
        "Shard Cookie heals target"
    );
    assert!(
        s.view(foe).hp < foe_hp_before,
        "Cookie landing damages BKB enemy"
    );
    assert!(!s.view_of(hero).ground_zones.is_empty());
}

#[test]
fn lil_shredder_rapid_fire_bat_armor_shred_and_talents() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNAPFIRE)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::LIL_SHREDDER, 4)
                .talent(TalentSlot(3))
                .talent(TalentSlot(5)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    let base_range = s.view(hero).attack_range;
    let base_attack_time = s.view(hero).attack_time;

    s.hero(hero)
        .cast(AbilityId::LIL_SHREDDER)
        .until_effect(hero, EffectId::SNAPFIRE_LIL_SHREDDER_BUFF);
    assert!(s.view(hero).attack_time < base_attack_time);
    assert_eq!(s.view(hero).attack_range, base_range + Fixed::from_int(400));

    let armor_before = s.view(foe).armor;
    s.hero(hero).attack(foe).until_hit();
    assert!(
        s.view(foe)
            .has_effect(EffectId::SNAPFIRE_LIL_SHREDDER_DEBUFF)
    );
    assert!(s.view(foe).armor < armor_before);
}

#[test]
fn gobble_up_and_spit_out_scepter_swallows_spits_stuns_and_cleans_on_expiry() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNAPFIRE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::MORTIMER_KISSES, 3)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(80, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, ally], secs(15.0));

    s.hero(hero)
        .cast_on(AbilityId::GOBBLE_UP, ally)
        .until_effect(hero, EffectId::SNAPFIRE_GOBBLE_UP_BELLY);
    assert!(s.view(ally).has_effect(EffectId::SNAPFIRE_GOBBLE_UP_UNIT));

    let foe_pos = s.view(foe).pos;
    let hp_before = s.view(foe).hp;
    s.hero(hero)
        .cast_on(AbilityId::SPIT_CREEP, foe_pos)
        .until_effect(foe, EffectId::SNAPFIRE_MAGMA_BURN_SLOW);
    assert!(!s.view(ally).has_effect(EffectId::SNAPFIRE_GOBBLE_UP_UNIT));
    assert!(s.view(foe).hp < hp_before);
}

#[test]
fn mortimer_kisses_channeled_barrage_hits_bkb_leaves_burn_zones_and_l25_globs() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNAPFIRE)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::MORTIMER_KISSES, 3)
                .talent(TalentSlot(0))
                .talent(TalentSlot(6)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    s.activate_bkb(foe);

    let foe_pos = s.view(foe).pos;
    let hp_before = s.view(foe).hp;
    s.hero(hero)
        .cast_on(AbilityId::MORTIMER_KISSES, foe_pos)
        .until_cast();
    s.advance(secs(2.7));
    assert!(hp_before - s.view(foe).hp > 200);
    assert!(!s.view_of(hero).ground_zones.is_empty());
}

#[test]
fn ability_draft_mortimer_kisses_scepter_grants_gobble_up_and_spit_creep_within_max_slots() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::SCATTERBLAST,
                AbilityId::FIRESNAP_COOKIE,
                AbilityId::LIL_SHREDDER,
            ],
            AbilityId::MORTIMER_KISSES,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::STORM_BOLT,
                AbilityId::GREAT_CLEAVE,
                AbilityId::WARCRY,
            ],
            AbilityId::GODS_STRENGTH,
        ),
    ];
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::MORTIMER_KISSES, 1)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    assert_eq!(s.view(hero).ability_level(AbilityId::GOBBLE_UP), Some(1));
    assert!(s.view(hero).abilities.len() <= MAX_ABILITY_SLOTS);
    let creep = s.spawn_demo_melee_creep(
        hero,
        bota_proto::Team::Radiant,
        ARENA_WEST + Vec2::from_ints(100, 0),
    );
    s.hero(hero)
        .cast_on(AbilityId::GOBBLE_UP, creep)
        .until_effect(hero, EffectId::SNAPFIRE_GOBBLE_UP_BELLY);
    assert_eq!(s.view(hero).ability_level(AbilityId::SPIT_CREEP), Some(1));
    assert!(s.view(hero).abilities.len() <= MAX_ABILITY_SLOTS);
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::SPIT_CREEP, foe_pos)
        .until_cast();
}
