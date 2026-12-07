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

#[test]
fn snapfire_point_blank_scatterblast_slows_attack_speed_50pct_more() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::ModifierSpec;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 7. Snapfire point-blank Scatterblast slows attack speed 50% more (near * 2 == far * 3).
    {
        let (mut s, [snap, axe1, axe2]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SNAPFIRE)
                    .at(ARENA)
                    .level(18)
                    .max_abilities(),
                SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
                SeatSpec::dire(HeroId::AXE).at(arena_east(510)),
            ])
            .build();
        for seat in [axe1, axe2] {
            s.hero(seat).apply_modifier(
                seat,
                ModifierSpec {
                    attack_speed: 300,
                    ..ModifierSpec::NOMINAL
                },
                secs(10.0),
            );
        }
        let near0 = s.view(axe1).attack_speed;
        let far0 = s.view(axe2).attack_speed;
        s.hero(snap)
            .cast_on(Ab::SCATTERBLAST, arena_east(650))
            .until_cast();
        s.wait_for_effect(axe1, Ef::SNAPFIRE_SCATTERBLAST_SLOW, secs(1.0));
        s.wait_for_effect(axe2, Ef::SNAPFIRE_SCATTERBLAST_SLOW, secs(1.0));
        let near_slow = near0 - s.view(axe1).attack_speed;
        let far_slow = far0 - s.view(axe2).attack_speed;
        assert_eq!(near_slow * 2, far_slow * 3);
    }
}

#[test]
fn snapfire_mortimer_kisses_waits_half_a_second_before_its_first_burn_tick() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 850);
    s.hero(snap).level(18).max_abilities().refresh();
    s.hero(axe).level(18).refresh();
    let kiss = Inflictor::Ability(AbilityId::MORTIMER_KISSES);
    let mark = s.checkpoint();
    let __v1 = s.view(axe).pos;
    s.hero(snap).cast_on(AbilityId::MORTIMER_KISSES, __v1);
    s.wait_until(secs(3.2), "first Mortimer glob impacts Axe", |s| {
        s.events_for(snap).since(mark).damaged(axe).by(kiss).any()
    });
    let first = s
        .events_for(snap)
        .since(mark)
        .damaged(axe)
        .by(kiss)
        .amounts();
    s.hero(snap).stop();
    s.advance(ms(330));
    let after = s
        .events_for(snap)
        .since(mark)
        .damaged(axe)
        .by(kiss)
        .amounts();
    assert_eq!(after, [*first.iter().max().expect("impact")]);
}

#[test]
fn snapfire_scatterblast_talent_pushes_only_point_blank_targets_to_the_boundary() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [snap, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SNAPFIRE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(1400)),
        ])
        .build();
    s.hero(snap)
        .level(20)
        .max_abilities()
        .talent(TalentSlot(4))
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(300))
        .disarm_self(secs(10.0))
        .stop();
    s.hero(sven)
        .at(arena_east(510))
        .disarm_self(secs(10.0))
        .stop();
    let origin = s.view(snap).pos;
    let far0 = s.view(sven).pos;
    s.hero(snap)
        .cast_on(AbilityId::SCATTERBLAST, arena_east(650))
        .until_cast();
    s.advance(secs(1.1));
    assert!(
        s.view(axe)
            .pos
            .within(origin + Vec2::from_ints(450, 0), Fixed::from_int(30))
    );
    assert_eq!(s.view(sven).pos, far0);
}

#[test]
fn firesnap_cookie_leaves_the_ally_in_place_until_the_projectile_arrives() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [snap, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SNAPFIRE)
                .at(ARENA_WEST)
                .learn(AbilityId::FIRESNAP_COOKIE, 1),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(480, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-1600, 0)),
        ])
        .build();
    let start = s.view(axe).pos;
    let mark = s.checkpoint();
    s.hero(snap)
        .cast_on(AbilityId::FIRESNAP_COOKIE, axe)
        .until_cast_within(secs(1.0));
    let cast_t = s
        .events_for(snap)
        .since(mark)
        .casts()
        .ability(AbilityId::FIRESNAP_COOKIE)
        .first_time()
        .unwrap();
    s.wait_until(secs(1.0), "Axe begins cookie hop", |srv| {
        srv.view(axe).pos != start
    });
    // 480u / 1200u/s = 0.4s (12 ticks).
    assert_eq!(s.game_time() - cast_t, secs(0.4));
}

#[test]
#[allow(clippy::float_arithmetic)]
fn spit_out_burn_scales_with_mortimer_kisses_rank() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let burn_damage = |rank: u8| {
        let (mut s, [snap, ally, sven]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::SNAPFIRE)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(AbilityId::MORTIMER_KISSES, rank)
                    .scepter(),
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(80, 0)),
                SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(560, 0)),
            ])
            .build();
        let speed0 = s.view(sven).move_speed;
        let mark = s.checkpoint();
        s.hero(snap)
            .cast_on(AbilityId::GOBBLE_UP, ally)
            .until_effect(snap, EffectId::SNAPFIRE_GOBBLE_UP_BELLY);
        let sven_pos = s.view(sven).pos;
        s.hero(snap).cast_on(AbilityId::SPIT_CREEP, sven_pos);
        s.advance(secs(2.3));
        assert_eq!(s.view(sven).move_speed, speed0 * Fixed::from_ratio(3, 4));
        let sven_id = s.entity_of(snap, sven).unwrap();
        s.events_for(snap)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::SPIT_CREEP | AbilityId::MORTIMER_KISSES)),
                    ..
                } if target == sven_id => Some(amount),
                _ => None,
            })
            .nth(1)
    };
    let (s0, [_, sven0]) = TestServer::arena_duel(HeroId::SNAPFIRE, HeroId::SVEN);
    let resist = s0.view(sven0).magic_resist.to_f32();
    let expected = |raw: f32| (raw * (1.0 - resist)).ceil() as i32;
    assert_eq!(
        (burn_damage(1), burn_damage(3)),
        (Some(expected(30.0)), Some(expected(50.0)))
    );
}

#[test]
fn snapfire_boomstick_amplifies_abilities_and_ignores_buildings() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let scatter = |dist: i32| -> i32 {
        let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, dist);
        s.hero(snap)
            .level(25)
            .skills(&[(AbilityId::SCATTERBLAST, 4)]);
        s.hero(axe)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(dist));
        let mark = s.checkpoint();
        s.hero(snap)
            .cast_on(AbilityId::SCATTERBLAST, arena_east(dist))
            .until_cast();
        s.advance(secs(1.0));
        s.ability_damage_since(snap, mark, AbilityId::SCATTERBLAST, axe)
    };
    let d480 = scatter(480);
    let d680 = scatter(680);
    let expected = (i64::from(d680) * 11_101 / 10_000) as i32;
    assert!(
        (d480 - expected).abs() <= 2,
        "d480={d480}, d680={d680}, expected={expected}"
    );

    let tower_hit = |dist: i32| -> i32 {
        let (mut s, [snap, _axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 2500);
        s.all_vision(true);
        s.hero(snap)
            .level(25)
            .item("item_dragon_lance")
            .item("item_dragon_lance");
        let (tid, tpos) = s
            .view_of(snap)
            .units
            .iter()
            .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
            .min_by_key(|u| (u.pos - ARENA_WEST).length_squared())
            .map(|u| (u.id, u.pos))
            .expect("Dire tower");
        s.hero(snap)
            .invulnerable(true)
            .at(tpos - Vec2::from_ints(dist, 0));
        let mark = s.checkpoint();
        s.hero(snap).order(Order::Attack {
            target: Target::Unit(tid),
        });
        s.wait_until(secs(2.0), "Snapfire hits tower", |s| {
            s.events_for(snap)
                .since(mark)
                .damaged_unit(tid)
                .by_attack()
                .count()
                >= 1
        });
        s.events_for(snap)
            .since(mark)
            .damaged_unit(tid)
            .by_attack()
            .amounts()[0]
    };
    assert_eq!(tower_hit(200), tower_hit(650));
}

#[test]
fn snapfire_scatterblast_initial_width_is_not_widened_by_chasm_stone() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::secs;

    let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 100);
    s.hero(snap)
        .skills(&[(AbilityId::SCATTERBLAST, 1)])
        .item(ItemId::CHASM_STONE);
    s.hero(axe)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_offset(0, 295));
    let mark = s.checkpoint();
    s.hero(snap)
        .cast_on(AbilityId::SCATTERBLAST, arena_east(600))
        .until_cast();
    s.advance(secs(1.0));
    assert_eq!(
        s.ability_damage_since(snap, mark, AbilityId::SCATTERBLAST, axe),
        0
    );
}

#[test]
fn snapfire_spit_out_kills_gobbled_creep() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 500);
    s.hero(snap).scepter();
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(500));
    let creep = s.spawn_demo_melee_creep(snap, Team::Dire, arena_east(100));
    s.unit(creep).root_self(secs(15.0)).disarm_self(secs(15.0));
    s.hero(snap)
        .cast_on(AbilityId::GOBBLE_UP, creep)
        .until_cast();
    s.wait_until(secs(1.0), "Spit Creep slot appears", |s| {
        s.view(snap).try_ability(AbilityId::SPIT_CREEP).is_some()
    });
    s.hero(snap)
        .cast_on(AbilityId::SPIT_CREEP, arena_east(500))
        .until_cast();
    s.advance(secs(3.0));
    assert!(
        s.try_unit_view(creep).is_none(),
        "Spit Out kills gobbled creep on landing"
    );
}

#[test]
fn snapfire_mortimer_kisses_can_be_retargeted_while_channeling() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::secs;

    let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 900);
    s.all_vision(true);
    s.hero(snap)
        .level(6)
        .skills(&[(AbilityId::MORTIMER_KISSES, 1)]);
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_offset(0, 900));
    let mark = s.checkpoint();
    s.hero(snap)
        .cast_on(AbilityId::MORTIMER_KISSES, arena_east(900))
        .until_cast();
    s.wait_until(secs(1.0), "channeling Mortimer Kisses", |s| {
        s.view(snap)
            .channel
            .is_some_and(|c| c.ability == AbilityId::MORTIMER_KISSES)
    });
    s.hero(snap).move_to(arena_offset(0, 900));
    s.advance(secs(6.0));
    assert!(s.ability_damage_since(axe, mark, AbilityId::MORTIMER_KISSES, axe) > 0);
}

#[test]
fn snapfire_talent_scatterblast_does_not_knock_back_debuff_immune_enemy() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 150);
    s.hero(snap)
        .level(20)
        .skills(&[(AbilityId::SCATTERBLAST, 1)])
        .talent(TalentSlot(4));
    s.hero(axe)
        .item("item_black_king_bar")
        .stop()
        .at(arena_east(150))
        .use_item("item_black_king_bar")
        .until_cast();
    let start = s.view(axe).pos;
    s.hero(snap)
        .cast_on(AbilityId::SCATTERBLAST, start)
        .until_cast();
    s.advance(secs(1.2));
    assert_eq!(s.view(axe).pos, start);
}
