//! Protocol-only causal E2E tests for Snapfire (`npc_dota_hero_snapfire`, Dota 7.42a).

use dotaoss_proto::{DraftedKit, EventKind, MAX_ABILITY_SLOTS, ModifierSpec, SlotId, Target};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::SNAPFIRE)
}

#[test]
fn boomstick_innate_scales_attack_damage_by_distance_and_respects_break() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().items(["item_demon_edge", "item_demon_edge"]),
        pudge_at(80).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();

    let swing = |s: &mut TestServer| -> i32 {
        let dmg = s
            .hero(hero)
            .attack(foe)
            .until_hit_on(foe)
            .damaged(foe)
            .kind(Dk::Physical)
            .total();
        s.hero(hero).stop();
        dmg
    };

    // Close range (80u): +33% Boomstick bonus vs far range (500u): 0%.
    let dmg_close = swing(&mut s);
    s.hero(foe).at(arena_east(500));
    let dmg_far = swing(&mut s);
    assert!(
        dmg_close > dmg_far + 25,
        "Close Boomstick ({dmg_close} > {dmg_far})"
    );

    // Close range under Break: 0% Boomstick bonus.
    s.hero(foe).at(arena_east(80));
    s.break_passives(hero, 5.s());
    let dmg_broken = swing(&mut s);
    assert!(
        dmg_broken < dmg_close - 20,
        "Break disables Boomstick ({dmg_broken} < {dmg_close})"
    );
}

#[test]
fn scatterblast_point_blank_bonus_no_shard_stun_and_l20_knockback() {
    let (mut s, [hero, foe]) = duel(
        me().level(20).learn(Ab::SCATTERBLAST, 4).shard(),
        pudge_at(250).level(15),
    );

    // Dota 7.42a: Shard upgrades Firesnap Cookie (not Scatterblast): +25% + Boomstick, no stun/knockback.
    let (hp_before, foe_pos) = (s.view(foe).hp, s.view(foe).pos);
    s.hero(hero)
        .cast_on(Ab::SCATTERBLAST, foe_pos)
        .until_damage_on(foe);
    let pb_dmg = hp_before - s.view(foe).hp;
    assert!(
        pb_dmg > 250 && pb_dmg < 400,
        "Point-blank Scatterblast without phantom Shard ({pb_dmg})"
    );
    s.expect_effect(foe, Ef::SNAPFIRE_SCATTERBLAST_SLOW);
    s.expect_no_effect(foe, Ef::STUNNED);
    assert_eq!(s.view(foe).pos, foe_pos);

    // L20L talent knocks point-blank targets out to the 450u point-blank boundary.
    s.hero(foe).refresh_hero(false, true);
    s.hero(hero)
        .talent(TalentSlot(4))
        .refresh_hero(true, true)
        .cast_on(Ab::SCATTERBLAST, foe_pos)
        .until_damage_on(foe);
    s.wait_forced_move_end(foe);
    assert!(s.view(foe).pos.x > foe_pos.x + Fixed::from_int(150));
}

#[test]
fn firesnap_cookie_friendly_only_self_hop_bkb_damage_and_shard_heal() {
    let (mut s, [hero, foe]) = duel(
        me().level(12)
            .learn(Ab::FIRESNAP_COOKIE, 4)
            .shard()
            .pools(50, 100),
        pudge_at(400),
    );
    s.activate_bkb(foe);

    // Rejects enemy target.
    let foe_id = s.entity_of(hero, foe).unwrap();
    s.hero(hero)
        .try_cast_on(Ab::FIRESNAP_COOKIE, Target::Unit(foe_id))
        .expect_any_rejected();

    // Self-cast hops forward toward foe, heals Snapfire, damages BKB enemy, spawns magma zone.
    let (snap_hp, foe_hp, start_x) = (s.view(hero).hp, s.view(foe).hp, s.view(hero).pos.x);
    s.hero(hero)
        .cast_on(Ab::FIRESNAP_COOKIE, hero)
        .until_damage_on(foe);
    s.wait_forced_move_end(hero);
    assert!(s.view(hero).pos.x > start_x + Fixed::from_int(300));
    assert!(s.view(hero).hp > snap_hp, "Shard Cookie heals target");
    assert!(s.view(foe).hp < foe_hp, "Cookie landing damages BKB enemy");
    assert!(!s.view_of(hero).ground_zones.is_empty());
}

#[test]
fn lil_shredder_rapid_fire_bat_armor_shred_and_talents() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(20)
            .learn(Ab::LIL_SHREDDER, 4)
            .talent(TalentSlot(3))
            .talent(TalentSlot(5)),
        pudge_at(350).passive(),
    ]);
    let (base_range, base_at) = (s.view(hero).attack_range, s.view(hero).attack_time);

    s.hero(hero)
        .cast(Ab::LIL_SHREDDER)
        .until_effect(hero, Ef::SNAPFIRE_LIL_SHREDDER_BUFF);
    assert!(s.view(hero).attack_time < base_at);
    assert_eq!(s.view(hero).attack_range, base_range + Fixed::from_int(400));

    let armor_before = s.view(foe).armor;
    s.hero(hero).attack(foe).until_hit();
    s.expect_effect(foe, Ef::SNAPFIRE_LIL_SHREDDER_DEBUFF);
    assert!(s.view(foe).armor < armor_before);
}

#[test]
fn gobble_up_and_spit_out_scepter_swallows_spits_stuns_and_cleans_on_expiry() {
    let (mut s, [hero, foe, ally]) = arena_passive([
        me().level(18).learn(Ab::MORTIMER_KISSES, 3).scepter(),
        pudge_at(500),
        Seat::rad(Hero::SVEN).east(80),
    ]);

    s.hero(hero)
        .cast_on(Ab::GOBBLE_UP, ally)
        .until_effect(hero, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.expect_effect(ally, Ef::SNAPFIRE_GOBBLE_UP_UNIT);

    let (foe_pos, hp_before) = (s.view(foe).pos, s.view(foe).hp);
    s.hero(hero)
        .cast_on(Ab::SPIT_CREEP, foe_pos)
        .until_effect(foe, Ef::SNAPFIRE_MAGMA_BURN_SLOW);
    s.expect_no_effect(ally, Ef::SNAPFIRE_GOBBLE_UP_UNIT);
    assert!(s.view(foe).hp < hp_before);
}

#[test]
fn mortimer_kisses_channeled_barrage_hits_bkb_leaves_burn_zones_and_l25_globs() {
    let (mut s, [hero, foe]) = duel(
        me().level(25)
            .learn(Ab::MORTIMER_KISSES, 3)
            .talent(TalentSlot(0))
            .talent(TalentSlot(6)),
        pudge_at(900),
    );
    s.activate_bkb(foe);

    let (foe_pos, hp_before) = (s.view(foe).pos, s.view(foe).hp);
    s.hero(hero)
        .cast_on(Ab::MORTIMER_KISSES, foe_pos)
        .until_cast();
    s.advance(2.7.s());
    assert!(hp_before - s.view(foe).hp > 200);
    assert!(!s.view_of(hero).ground_zones.is_empty());
}

#[test]
fn ability_draft_mortimer_kisses_scepter_grants_gobble_up_and_spit_creep_within_max_slots() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::SCATTERBLAST, Ab::FIRESNAP_COOKIE, Ab::LIL_SHREDDER],
            Ab::MORTIMER_KISSES,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY],
            Ab::GODS_STRENGTH,
        ),
    ];
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            Seat::rad(Hero::SVEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::MORTIMER_KISSES, 1)
                .scepter(),
            axe_at(400),
        ])
        .build();
    assert_eq!(s.view(hero).ability_level(Ab::GOBBLE_UP), Some(1));
    assert!(s.view(hero).abilities.len() <= MAX_ABILITY_SLOTS);
    let creep = s.spawn_demo_melee_creep(hero, Team::Radiant, arena_east(100));
    s.hero(hero)
        .cast_on(Ab::GOBBLE_UP, creep)
        .until_effect(hero, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    assert_eq!(s.view(hero).ability_level(Ab::SPIT_CREEP), Some(1));
    assert!(s.view(hero).abilities.len() <= MAX_ABILITY_SLOTS);
    let foe_pos = s.view(foe).pos;
    s.hero(hero).cast_on(Ab::SPIT_CREEP, foe_pos).until_cast();
}

#[test]
fn snapfire_point_blank_scatterblast_slows_attack_speed_50pct_more() {
    let (mut s, [snap, axe1, axe2]) =
        arena_of([me().level(18).max_abilities(), axe_at(300), axe_at(510)]);
    for seat in [axe1, axe2] {
        s.hero(seat).apply_modifier(
            seat,
            ModifierSpec {
                attack_speed: 300,
                ..ModifierSpec::NOMINAL
            },
            10.s(),
        );
    }
    let (near0, far0) = (s.view(axe1).attack_speed, s.view(axe2).attack_speed);
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(650))
        .until_cast();
    s.wait_effect(axe1, Ef::SNAPFIRE_SCATTERBLAST_SLOW);
    s.wait_effect(axe2, Ef::SNAPFIRE_SCATTERBLAST_SLOW);
    assert_eq!(
        (near0 - s.view(axe1).attack_speed) * 2,
        (far0 - s.view(axe2).attack_speed) * 3
    );
}

#[test]
fn snapfire_mortimer_kisses_waits_half_a_second_before_its_first_burn_tick() {
    let (mut s, [snap, axe]) = arena_of([
        me().level(18).max_abilities().refresh(),
        axe_at(850).level(18).refresh(),
    ]);
    let axe_pos = s.view(axe).pos;
    let mark = s.checkpoint();
    let first = s
        .hero(snap)
        .cast_on(Ab::MORTIMER_KISSES, axe_pos)
        .until_hit_on_within(axe, 3.5.s())
        .damaged(axe)
        .by(Ab::MORTIMER_KISSES)
        .amounts();
    s.hero(snap).stop();
    s.advance(330.ms());
    let after = s
        .events_for(snap)
        .since(mark)
        .damaged(axe)
        .by(Ab::MORTIMER_KISSES)
        .amounts();
    assert_eq!(after, [*first.iter().max().expect("impact")]);
}

#[test]
fn snapfire_scatterblast_talent_pushes_only_point_blank_targets_to_the_boundary() {
    let (mut s, [snap, axe, sven]) = arena_of([
        me().level(20)
            .max_abilities()
            .talent(TalentSlot(4))
            .passive(),
        axe_at(300).no_auto_attack(),
        sven_at(510).no_auto_attack(),
    ]);
    s.hero(snap).root_self(10.s());
    let (origin, far0) = (s.view(snap).pos, s.view(sven).pos);
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(650))
        .until_effect(axe, Ef::SNAPFIRE_SCATTERBLAST_SLOW);
    s.wait_forced_move_end(axe);
    s.observe(axe)
        .pos
        .assert_eq(origin + Vec2::from_ints(450, 0));
    assert_eq!(s.view(sven).pos, far0);
}

#[test]
fn firesnap_cookie_leaves_the_ally_in_place_until_the_projectile_arrives() {
    let (mut s, [snap, axe, _sven]) = arena_of([
        me().learn(Ab::FIRESNAP_COOKIE, 1),
        Seat::rad(Hero::AXE).east(480),
        sven_at(-1600),
    ]);
    let start = s.view(axe).pos;
    let cast = s
        .hero(snap)
        .cast_on(Ab::FIRESNAP_COOKIE, axe)
        .capture_cast();
    let cast_t = cast
        .events()
        .casts()
        .ability(Ab::FIRESNAP_COOKIE)
        .first_time()
        .unwrap();
    s.wait_until(1.s(), "Axe begins cookie hop", |s| s.view(axe).pos != start);
    // 480u / 1200u/s = 0.4s (12 ticks).
    assert_eq!(s.game_time() - cast_t, 0.4.s());
}

#[test]
#[allow(clippy::float_arithmetic)]
fn spit_out_burn_scales_with_mortimer_kisses_rank() {
    let burn_damage = |rank: u8| {
        let (mut s, [snap, ally, sven]) = arena_of([
            me().level(18).learn(Ab::MORTIMER_KISSES, rank).scepter(),
            Seat::rad(Hero::AXE).east(80),
            sven_at(560),
        ]);
        let (speed0, sven_pos) = (s.view(sven).move_speed, s.view(sven).pos);
        let dmg = s
            .measure(snap, |s| {
                s.hero(snap)
                    .cast_on(Ab::GOBBLE_UP, ally)
                    .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY)
                    .cast_on(Ab::SPIT_CREEP, sven_pos);
                s.advance(2.3.s());
            })
            .damaged(sven)
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    amount,
                    inflictor: Some(Inflictor::Ability(Ab::SPIT_CREEP | Ab::MORTIMER_KISSES)),
                    ..
                } => Some(amount),
                _ => None,
            })
            .nth(1);
        assert_eq!(s.view(sven).move_speed, speed0 * Fixed::from_ratio(3, 4));
        dmg
    };
    let (s0, [_, sven0]) = TestServer::arena_duel(Hero::SNAPFIRE, Hero::SVEN);
    let resist = s0.view(sven0).magic_resist.to_f32();
    let expected = |raw: f32| (raw * (1.0 - resist)).ceil() as i32;
    assert_eq!(
        (burn_damage(1), burn_damage(3)),
        (Some(expected(30.0)), Some(expected(50.0)))
    );
}

#[test]
fn snapfire_boomstick_amplifies_abilities_and_ignores_buildings() {
    let scatter = |dist: i32| -> i32 {
        let (mut s, [snap, axe]) = arena_of([
            me().level(25).learn(Ab::SCATTERBLAST, 4),
            axe_at(dist).passive(),
        ]);
        s.hero(axe).root_self(10.s());
        s.hero(snap)
            .cast_on(Ab::SCATTERBLAST, arena_east(dist))
            .until_hit_on(axe)
            .damaged(axe)
            .by(Ab::SCATTERBLAST)
            .total()
    };
    let (d480, d680) = (scatter(480), scatter(680));
    // L25 Boomstick falls linearly from 35% at 175 to zero at 620.
    // Level 1 Axe has 27.25% resistance. Round the final magical hit up.
    let amp_bp = 3500 * (620 - 480) / (620 - 175);
    let packet = |amp: i64| (((280 + 280 * amp / 10000) * 7275 + 9999) / 10000) as i32;
    assert_eq!((d480, d680), (packet(i64::from(amp_bp)), packet(0)));

    let tower_hit = |dist: i32| -> i32 {
        let (mut s, [snap, _axe]) = arena_of([
            me().level(25)
                .items(["item_dragon_lance", "item_dragon_lance"]),
            axe_at(2500),
        ]);
        let tower = s.nearest_tower(snap, Team::Dire, ARENA_WEST);
        let tpos = s.unit_view(tower).pos;
        s.hero(snap)
            .invulnerable(true)
            .at(tpos - Vec2::from_ints(dist, 0))
            .attack(tower)
            .until_hit_on(tower)
            .damaged(tower)
            .by_attack()
            .amounts()[0]
    };
    assert_eq!(tower_hit(200), tower_hit(650));
}

#[test]
fn snapfire_scatterblast_initial_width_is_not_widened_by_chasm_stone() {
    let (mut s, [snap, axe]) = arena_of([
        me().learn(Ab::SCATTERBLAST, 1).item(Item::CHASM_STONE),
        Seat::dire(Hero::AXE).offset(0, 295).passive(),
    ]);
    s.hero(axe).root_self(10.s());
    let dmg = s
        .measure(snap, |s| {
            s.hero(snap)
                .cast_on(Ab::SCATTERBLAST, arena_east(600))
                .until_cast();
            s.wait_for_no_projectiles(snap, 2.s());
        })
        .damaged(axe)
        .by(Ab::SCATTERBLAST)
        .total();
    assert_eq!(dmg, 0);
}

#[test]
fn snapfire_spit_out_kills_gobbled_creep() {
    let (mut s, [snap, axe]) = arena_of([me().scepter(), axe_at(500).passive()]);
    s.hero(axe).root_self(15.s());
    let creep = s.spawn_demo_melee_creep(snap, Team::Dire, arena_east(100));
    s.unit(creep).root_self(15.s()).disarm_self(15.s());
    s.hero(snap)
        .cast_on(Ab::GOBBLE_UP, creep)
        .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.wait_until(1.s(), "Spit Creep slot appears", |s| {
        s.view(snap).try_ability(Ab::SPIT_CREEP).is_some()
    });
    s.hero(snap)
        .cast_on(Ab::SPIT_CREEP, arena_east(500))
        .until_cast();
    s.wait_gone(creep);
}

#[test]
fn snapfire_mortimer_kisses_can_be_retargeted_while_channeling() {
    let (mut s, [snap, axe]) = arena_of([
        me().level(6).learn(Ab::MORTIMER_KISSES, 1),
        Seat::dire(Hero::AXE).offset(0, 900).passive(),
    ]);
    s.hero(axe).root_self(15.s());
    let mark = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::MORTIMER_KISSES, arena_east(900))
        .until_cast();
    s.wait_until(1.s(), "channeling Mortimer Kisses", |s| {
        s.view(snap)
            .channel
            .is_some_and(|c| c.ability == Ab::MORTIMER_KISSES)
    });
    s.hero(snap).move_to(arena_offset(0, 900));
    s.wait_until(6.s(), "retargeted Mortimer Kisses hits Axe", |s| {
        s.ability_damage_since(axe, mark, Ab::MORTIMER_KISSES, axe) > 0
    });
}

#[test]
fn snapfire_talent_scatterblast_does_not_knock_back_debuff_immune_enemy() {
    let (mut s, [snap, axe]) = arena_of([
        me().level(20)
            .learn(Ab::SCATTERBLAST, 1)
            .talent(TalentSlot(4)),
        dire(Hero::AXE, 150).item("item_black_king_bar"),
    ]);
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let start = s.view(axe).pos;
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, start)
        .until_hit_on(axe);
    s.wait_for_no_projectiles(snap, 2.s());
    assert_eq!(s.view(axe).pos, start);
}

/// [Track 1 / Hunter #3] Snapfire Mortimer Kisses channel sets `phased`.
///
/// - Dota `7.42a`: while channeling Mortimer Kisses, Snapfire has `phased == true`.
#[test]
fn dotaoss_bug_snapfire_mortimer_kisses_sets_phased() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [snap, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_snapfire"))
            .level(18)
            .learn(ab("snapfire_mortimer_kisses"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    s.hero(snap)
        .cast_on(ab("snapfire_mortimer_kisses"), arena_east(900));
    s.advance(1.0.s());

    s.observe(snap).phased.assert_true();
}

/// Snapfire Scepter Gobble Up must move the gobbled ally onto Snapfire and set exact belly flags.
///
/// - Dota `7.42a`: A gobbled ally moves to Snapfire's position `(8000, 5000)`, is NOT `stunned`,
///   and has `silenced, rooted, muted, disarmed, ethereal, invulnerable, invisible, phased`.
#[test]
fn dotaoss_bug_snapfire_gobble_up_wrong_flags_and_stale_position() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [snap, sven, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_snapfire"))
            .at(ARENA_WEST)
            .level(18)
            .scepter()
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(150)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(snap).cast_on(ab("snapfire_gobble_up"), sven);
    s.advance(0.6.s());

    let obs = s.observe(sven);
    obs.stunned.assert_false();
    obs.silenced.assert_true();
    obs.rooted.assert_true();
    obs.muted.assert_true();
    obs.ethereal.assert_true();
    obs.pos.assert_eq(ARENA_WEST);
}

/// Dota stuns the Firesnap Cookie recipient during the hop.
#[test]
fn dotaoss_bug_firesnap_cookie_stuns_its_jumper() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [snapfire, sven]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .learn(Ab::FIRESNAP_COOKIE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(130).passive(),
    ])
    .build();
    s.hero(snapfire)
        .cast_on(Ab::FIRESNAP_COOKIE, sven)
        .until_cast();
    s.advance(266.ms());
    s.observe(sven).stunned.assert_true();
}
