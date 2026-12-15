//! Black-box causal end-to-end tests for Earth Spirit (`npc_dota_hero_earth_spirit`, Dota 7.42a).

use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, ModifierSpec,
    RejectReason, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, without_handles,
};

fn es_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).passive(),
    ])
    .build()
}

#[test]
fn earth_spirit_l1_stats_stone_caller_charges_cap_and_innate_buff() {
    let (mut s, [es, _]) = es_duel(1, &[], HeroId::PUDGE, 1600);
    let v = s.view(es);
    assert_eq!(
        (v.move_speed, v.attack_range),
        (Fixed::from_int(290), Fixed::from_int(150))
    );
    let full_damage = v.attack_damage;
    assert_eq!(v.ability_charges(Ab::STONE_CALLER), 7);

    // Spend all 7 Stone Caller charges -> passive bonus damage decreases.
    for i in 0..7 {
        s.hero(es)
            .cast_on(Ab::STONE_CALLER, arena_east(100 + i * 30))
            .until_cast();
    }
    assert_eq!(s.view(es).ability_charges(Ab::STONE_CALLER), 0);
    assert!(s.view(es).attack_damage < full_damage);

    s.hero(es)
        .try_cast_on(Ab::STONE_CALLER, ARENA_WEST)
        .allow_rejected();
    assert_eq!(s.view(es).ability_charges(Ab::STONE_CALLER), 0);

    // After 18s, 1 charge restores and can be cast.
    s.wait_charges_within(es, Ab::STONE_CALLER, 1, 19.s());
    s.hero(es)
        .cast_on(Ab::STONE_CALLER, ARENA_WEST)
        .until_cast();

    // Per-owner cap of 10 stones (via WTF mode).
    s.wtf(true);
    for i in 0..15 {
        s.hero(es)
            .cast_on(Ab::STONE_CALLER, arena_east(50 + i * 20))
            .until_cast();
    }
    let stone_count = s
        .find_units(es, |u| {
            u.owner == Some(SlotId(es.index() as u8))
                && u.id != s.view(es).id
                && u.kind != UnitKind::Courier
        })
        .len();
    assert_eq!(stone_count, 10, "Earth Spirit caps at 10 Stone Remnants");
}

#[test]
fn boulder_smash_kicks_stone_and_unit_with_bkb_and_linkens_lotus() {
    let (mut s, [es, foe]) = es_duel(15, &[(Ab::BOULDER_SMASH, 4)], HeroId::PUDGE, 400);
    s.hero(foe).level(18);

    // Place Stone Remnant near Earth Spirit and kick it toward foe.
    s.hero(es)
        .cast_on(Ab::STONE_CALLER, arena_east(80))
        .until_cast();
    let (ms0, dmg_before) = (s.view(foe).move_speed, s.view(es).attack_damage);
    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::BOULDER_SMASH, arena_east(400))
        .until_effect(foe, Ef::BOULDER_SMASH_SLOW);
    assert!(s.view(es).attack_damage > dmg_before);
    s.expect_damaged_by(es, mark, foe, Ab::BOULDER_SMASH);
    assert_eq!(s.view(foe).move_speed, ms0.mul_ratio(60, 100));

    // 7.42 BKB: Magical damage hits BKB'd foe while knockback is blocked.
    s.hero(es).talent(TalentSlot(2)).refresh();
    s.hero(foe).at(arena_east(120));
    s.activate_bkb(foe);
    let bkb_pos = s.view(foe).pos;
    let hit = s.hero(es).cast_on(Ab::BOULDER_SMASH, foe).until_hit_on(foe);
    assert!(hit.damage_on(foe) > 0);
    s.assert_stays(200.ms(), "BKB blocks unit-target kick push", |s| {
        s.view(foe).pos == bkb_pos
    });

    // Linken's Sphere blocks unit-target Boulder Smash while Lotus Orb reflects it back.
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.activate_lotus(foe);
    let mark_l = s.checkpoint();
    s.hero(es)
        .refresh()
        .cast_on(Ab::BOULDER_SMASH, foe)
        .until_cast();
    s.wait_until(1.s(), "Lotus reflects Boulder Smash", |s| {
        s.ability_damage_since(foe, mark_l, Ab::BOULDER_SMASH, es) > 0
    });
    s.expect_no_damage(es, mark_l, foe);
    s.expect_damaged_by(foe, mark_l, es, Ab::BOULDER_SMASH);
}

#[test]
fn rolling_boulder_windup_invulnerable_roll_stone_boost_and_talents() {
    let (mut s, [es, foe]) = es_duel(25, &[(Ab::ROLLING_BOULDER, 4)], HeroId::PUDGE, 900);
    s.hero(es).talent(TalentSlot(3)).talent(TalentSlot(6));

    // Place Stone Remnant in roll path to double distance (800 -> 1600) reaching foe at 900u.
    s.hero(es)
        .cast_on(Ab::STONE_CALLER, arena_east(100))
        .until_cast();
    let mark = s.checkpoint();
    s.hero(es).cast_on(Ab::ROLLING_BOULDER, arena_east(900));

    s.advance(200.ms());
    s.expect_no_effect(es, Ef::ROLLING_BOULDER_CASTER);
    s.wait_effect(es, Ef::ROLLING_BOULDER_CASTER);
    s.expect_status(es, StatusFlags::INVULNERABLE);

    s.wait_effect(foe, Ef::STUNNED);
    s.expect_no_effect(es, Ef::ROLLING_BOULDER_CASTER);
    assert!(s.ability_damage_since(es, mark, Ab::ROLLING_BOULDER, foe) > 200);
}

#[test]
fn geomagnetic_grip_pulls_stone_silences_and_shard_reduces_cooldown() {
    let (mut s, [es, foe]) = es_duel(20, &[(Ab::GEOMAGNETIC_GRIP, 4)], HeroId::PUDGE, 400);
    s.hero(es).talent(TalentSlot(4));

    s.hero(es)
        .cast_on(Ab::STONE_CALLER, arena_east(700))
        .until_cast();
    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::GEOMAGNETIC_GRIP, arena_east(700))
        .until_effect(foe, Ef::GEOMAGNETIC_GRIP_SILENCE);
    s.expect_damaged_by(es, mark, foe, Ab::GEOMAGNETIC_GRIP);

    // Cooldown without Shard is 13s; with Shard reduces by 3s to 10s.
    let cd_no_shard = s.view(es).ability_cooldown_remaining(Ab::GEOMAGNETIC_GRIP);
    s.hero(es)
        .shard()
        .refresh()
        .cast_on(Ab::STONE_CALLER, arena_east(700))
        .until_cast()
        .cast_on(Ab::GEOMAGNETIC_GRIP, arena_east(700))
        .until_cast();
    let cd_shard = s.view(es).ability_cooldown_remaining(Ab::GEOMAGNETIC_GRIP);
    assert!(
        cd_no_shard > cd_shard + 2.s(),
        "{cd_no_shard:?} -> {cd_shard:?}"
    );
}

#[test]
fn magnetize_dot_stone_refresh_spread_and_slow_silence_propagation() {
    let (mut s, [es, foe]) = es_duel(
        25,
        &[
            (Ab::BOULDER_SMASH, 4),
            (Ab::GEOMAGNETIC_GRIP, 4),
            (Ab::MAGNETIZE, 3),
        ],
        HeroId::PUDGE,
        250,
    );
    s.hero(es).talent(TalentSlot(5)).talent(TalentSlot(7));
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(500));
    s.unit(creep).disarm_self(15.s());

    s.hero(es)
        .cast(Ab::MAGNETIZE)
        .until_effect(foe, Ef::EARTH_SPIRIT_MAGNETIZE);
    s.expect_effect(es, Ef::EARTH_SPIRIT_MAGNETIZE_SELF);
    s.expect_no_effect(creep, Ef::EARTH_SPIRIT_MAGNETIZE);

    // Placing a Stone Remnant near magnetized foe spreads Magnetize to creep at 500u.
    s.hero(es)
        .cast_on(Ab::STONE_CALLER, arena_east(300))
        .until_cast();
    s.wait_effect(creep, Ef::EARTH_SPIRIT_MAGNETIZE);

    // Silencing one magnetized unit via Geomagnetic Grip propagates silence to all magnetized units.
    s.hero(es)
        .cast_on(Ab::STONE_CALLER, arena_east(280))
        .until_cast()
        .cast_on(Ab::GEOMAGNETIC_GRIP, arena_east(280))
        .until_effect(foe, Ef::GEOMAGNETIC_GRIP_SILENCE);
    s.expect_effect(creep, Ef::GEOMAGNETIC_GRIP_SILENCE);

    let mark = s.checkpoint();
    s.wait_until(1.5.s(), "Magnetize DoT ticks", |s| {
        s.ability_damage_since(es, mark, Ab::MAGNETIZE, foe) > 0
    });
    s.expect_damaged_by(es, mark, foe, Ab::MAGNETIZE);
}

#[test]
fn enchant_remnant_scepter_petrify_and_shatter_damage() {
    let (mut s, [es, foe]) = es_duel(
        15,
        &[(Ab::BOULDER_SMASH, 4), (Ab::MAGNETIZE, 1)],
        HeroId::PUDGE,
        140,
    );
    s.hero(es).scepter();
    assert!(s.view(es).ability_bar().contains(&Ab::PETRIFY));

    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::PETRIFY, foe)
        .until_effect(foe, Ef::EARTH_SPIRIT_PETRIFIED_ENEMY);
    s.expect_status(foe, StatusFlags::INVULNERABLE);

    s.wait_effect_end(foe, Ef::EARTH_SPIRIT_PETRIFIED_ENEMY);
    assert!(s.ability_damage_since(es, mark, Ab::PETRIFY, foe) > 200);
}

#[test]
fn enchant_remnant_spends_with_active_bkb_without_petrifying_or_shattering() {
    let (mut s, [es, foe]) = es_duel(1, &[], HeroId::PUDGE, 140);
    s.hero(es).scepter();
    s.activate_bkb(foe);
    let mark = s.checkpoint();

    s.hero(es).cast_on(Ab::PETRIFY, foe).until_cast();
    s.advance(2.8.s());
    s.expect_no_effect(foe, Ef::EARTH_SPIRIT_PETRIFIED_ENEMY);
    s.expect_no_status(foe, StatusFlags::INVULNERABLE);
    assert_eq!(s.ability_damage_since(es, mark, Ab::PETRIFY, foe), 0);
    s.expect_cooldown(es, Ab::PETRIFY);
}

#[test]
fn enchant_remnant_on_stone_applies_cooldown_reduction_once() {
    let (mut s, [es, _]) = es_duel(1, &[], HeroId::PUDGE, 400);
    s.hero(es)
        .scepter()
        .cast_on(Ab::STONE_CALLER, ARENA_WEST)
        .until_cast()
        .apply_modifier(
            Target::None,
            ModifierSpec {
                cooldown_rate: 8_000,
                ..ModifierSpec::NOMINAL
            },
            10.s(),
        )
        .cast_on(Ab::PETRIFY, ARENA_WEST)
        .until_cast();

    // Casting Petrify on a Stone Remnant sets 5s base CD * 0.80 = 4.0s (not double-reduced to 3.2s).
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(es).ability_cooldown_remaining(Ab::PETRIFY),
        4.s(),
        "Petrify on stone with 20% CDR must set ~4.0s CD once"
    );
}

#[test]
fn boulder_smash_point_fallback_damages_without_slowing() {
    let (mut s, [es, foe]) = es_duel(1, &[(Ab::BOULDER_SMASH, 1)], HeroId::PUDGE, 120);
    let start = s.view(foe).pos;
    let hit = s
        .hero(es)
        .cast_on(Ab::BOULDER_SMASH, start)
        .until_hit_on(foe);
    assert!(hit.damage_on(foe) > 0);
    s.wait_until(1.s(), "Boulder Smash displaces foe", |s| {
        s.view(foe).pos.distance_squared(start) > 0
    });
    s.expect_no_effect(foe, Ef::BOULDER_SMASH_SLOW);
}

#[test]
fn counterspell_absorbs_and_reflects_unit_boulder_smash() {
    let (mut s, [es, am]) = es_duel(10, &[(Ab::BOULDER_SMASH, 4)], HeroId::ANTIMAGE, 120);
    s.hero(am)
        .level(10)
        .learn(Ab::COUNTERSPELL, 4)
        .cast(Ab::COUNTERSPELL)
        .until_effect(am, Ef::COUNTERSPELL);
    let mark = s.checkpoint();
    s.hero(es).cast_on(Ab::BOULDER_SMASH, am).until_cast();
    s.wait_until(1.s(), "Counterspell reflects Boulder Smash", |s| {
        s.ability_damage_since(am, mark, Ab::BOULDER_SMASH, es) > 0
    });
    s.expect_no_damage(es, mark, am);
    s.expect_damaged_by(am, mark, es, Ab::BOULDER_SMASH);
}

#[test]
fn earth_spirit_reset_clears_active_motion_petrify_and_magnetize() {
    let run = || {
        let (mut s, [es, foe]) = es_duel(
            15,
            &[
                (Ab::BOULDER_SMASH, 4),
                (Ab::ROLLING_BOULDER, 1),
                (Ab::GEOMAGNETIC_GRIP, 1),
                (Ab::MAGNETIZE, 1),
            ],
            HeroId::PUDGE,
            140,
        );
        s.hero(es)
            .scepter()
            .cast(Ab::MAGNETIZE)
            .until_cast()
            .cast_on(Ab::PETRIFY, foe)
            .until_cast()
            .cast_on(Ab::STONE_CALLER, arena_east(50))
            .until_cast()
            .cast_on(Ab::BOULDER_SMASH, arena_east(400))
            .until_cast();
        s.advance(1.s());
        let snap = without_handles(s.view_of(es).as_view());
        s.hero(es).reset_hero();
        s.wait_effect_end(foe, Ef::EARTH_SPIRIT_PETRIFIED_ENEMY);
        s.expect_no_effect(foe, Ef::EARTH_SPIRIT_MAGNETIZE);
        snap
    };
    assert_eq!(
        run(),
        run(),
        "Earth Spirit simulation must be deterministic"
    );
}

#[test]
fn geomagnetic_grip_refuses_and_cannot_extract_duelist() {
    let (mut s, [es, ally, lc]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .skills(&[(Ab::GEOMAGNETIC_GRIP, 4), (Ab::MAGNETIZE, 3)])
            .shard()
            .scepter(),
        Seat::rad(HeroId::SVEN).east(1050),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .east(800)
            .level(6)
            .learn(Ab::DUEL, 1),
    ])
    .passive()
    .build();
    // Debuff Immunity prevents Grip pass-through silence from stopping Duel.
    s.hero(lc).spell_immune(5.s());

    s.hero(es).cast_on(Ab::GEOMAGNETIC_GRIP, ally);
    s.hero(lc)
        .cast_on(Ab::DUEL, ally)
        .until_effect(ally, Ef::DUEL);
    let duel_pos = s.view(ally).pos;
    s.assert_stays(250.ms(), "Duel terminates active Grip pull", |s| {
        s.view(ally).pos == duel_pos
    });

    s.hero(es)
        .refresh()
        .try_cast_on(Ab::GEOMAGNETIC_GRIP, ally)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Petrified duelist also cannot be gripped.
    s.hero(es)
        .at(duel_pos - Vec2::from_ints(120, 0))
        .cast_on(Ab::PETRIFY, ally)
        .until_effect(ally, Ef::EARTH_SPIRIT_PETRIFIED)
        .try_cast_on(Ab::GEOMAGNETIC_GRIP, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(es)
        .try_cast_on(Ab::GEOMAGNETIC_GRIP, duel_pos)
        .allow_rejected();
    s.assert_stays(150.ms(), "petrified duelist stays in place", |s| {
        s.view(ally).pos == duel_pos
    });
}

#[test]
fn geomagnetic_grip_refuses_and_cannot_extract_an_ally_frozen_in_chronosphere() {
    let (mut s, [es, ally, void]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .learn(Ab::GEOMAGNETIC_GRIP, 4)
            .shard(),
        Seat::rad(HeroId::SVEN).east(1050),
        // Void 250u north of pull line so Grip does not silence Void before Chronosphere.
        Seat::dire(HeroId::FACELESS_VOID)
            .offset(650, 250)
            .level(6)
            .learn(Ab::CHRONOSPHERE, 1),
    ])
    .passive()
    .build();

    s.hero(es).cast_on(Ab::GEOMAGNETIC_GRIP, ally);
    s.hero(void)
        .cast_on(Ab::CHRONOSPHERE, arena_east(550))
        .until_effect(ally, Ef::CHRONOSPHERE_FREEZE);
    s.expect_no_effect(es, Ef::CHRONOSPHERE_FREEZE);
    let frozen_at = s.view(ally).pos;
    s.assert_stays(200.ms(), "Chronosphere terminates Grip pull", |s| {
        s.view(ally).pos == frozen_at
    });
    s.hero(es)
        .refresh()
        .try_cast_on(Ab::GEOMAGNETIC_GRIP, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn geomagnetic_grip_refuses_an_ally_held_in_black_hole() {
    let (mut s, [es, ally, enigma]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .learn(Ab::GEOMAGNETIC_GRIP, 4)
            .shard(),
        Seat::rad(HeroId::SVEN).east(700),
        Seat::dire(HeroId::ENIGMA)
            .east(950)
            .level(6)
            .learn(Ab::BLACK_HOLE, 1),
    ])
    .build();

    let ally_pos = s.view(ally).pos;
    s.hero(enigma)
        .cast_on(Ab::BLACK_HOLE, ally_pos)
        .until_effect(ally, Ef::ENIGMA_BLACK_HOLE);
    s.hero(es)
        .try_cast_on(Ab::GEOMAGNETIC_GRIP, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn earth_spirit_stone_remnant_position_is_published_to_its_owner() {
    let (mut s, [es, _]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::AXE);
    let position = arena_east(400);
    s.hero(es).cast_on(Ab::STONE_CALLER, position).until_cast();
    s.wait_spawn(es, "Stone Remnant published in owner snapshot", |u| {
        u.team == Team::Radiant && u.pos == position
    });
}

#[test]
fn geomagnetic_grip_leaves_an_earthbound_ally_in_place() {
    let (mut s, [es, ally, meepo]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).learn(Ab::GEOMAGNETIC_GRIP, 1),
        Seat::rad(HeroId::SVEN).east(350),
        Seat::dire(HeroId::MEEPO)
            .offset(440, 185)
            .learn(Ab::EARTHBIND, 1),
    ])
    .build();
    let ally_pos = s.view(ally).pos;
    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, ally_pos)
        .until_effect(ally, Ef::EARTHBIND);
    let rooted_at = s.view(ally).pos;
    s.hero(es)
        .try_cast_on(Ab::GEOMAGNETIC_GRIP, ally)
        .allow_rejected();
    s.advance(0.5.s());
    s.expect_effect(ally, Ef::EARTHBIND);
    assert_eq!(s.view(ally).pos, rooted_at);
}

#[test]
fn earth_spirit_self_magnetize_duration_and_stone_refresh() {
    let (mut s, [es, axe]) = es_duel(25, &[(Ab::MAGNETIZE, 3)], HeroId::AXE, 150);
    s.hero(es).talent(TalentSlot(7));

    s.hero(es)
        .cast(Ab::MAGNETIZE)
        .until_effect(es, Ef::EARTH_SPIRIT_MAGNETIZE_SELF);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(es)
            .effect_remaining(Ef::EARTH_SPIRIT_MAGNETIZE_SELF)
            .unwrap(),
        6.s(),
        "self-Magnetize initial 6s"
    );

    s.advance(4.s());
    let self_left = s
        .view(es)
        .effect_remaining(Ef::EARTH_SPIRIT_MAGNETIZE_SELF)
        .unwrap();
    let enemy_left = s
        .view(axe)
        .effect_remaining(Ef::EARTH_SPIRIT_MAGNETIZE)
        .unwrap();
    assert!(
        enemy_left <= self_left + 100.ms(),
        "{enemy_left:?} vs {self_left:?}"
    );

    let es_pos = s.view(es).pos;
    s.hero(es)
        .cast_on(Ab::STONE_CALLER, es_pos + Vec2::from_ints(50, 0))
        .until_cast();
    s.wait_until(1.s(), "Stone Remnant refreshes self-Magnetize", |s| {
        s.view(es)
            .effect_remaining(Ef::EARTH_SPIRIT_MAGNETIZE_SELF)
            .unwrap_or(Duration::ZERO)
            >= 5.3.s()
    });
}

#[test]
fn earth_spirit_rolling_boulder_stuns_enemy_creeps() {
    let (mut s, [es, _]) = es_duel(1, &[(Ab::ROLLING_BOULDER, 1)], HeroId::AXE, 2250);
    let creep = s.spawn_wave_creep_at(es, true, arena_east(300));
    s.hero(es).control(creep, ControlKind::Root, 10.s());
    let creep_pos = s.unit_view(creep).pos;

    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, creep_pos)
        .until_cast();
    s.wait_status(creep, StatusFlags::STUNNED);
    s.expect_damaged_by(es, mark, creep, Ab::ROLLING_BOULDER);
}

#[test]
fn earth_spirit_rolling_boulder_cooldown_starts_on_roll_completion() {
    let (mut s, [es, _]) = es_duel(7, &[(Ab::ROLLING_BOULDER, 4)], HeroId::AXE, 2250);
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(750))
        .until_effect(es, Ef::ROLLING_BOULDER_CASTER);
    s.wait_effect_end(es, Ef::ROLLING_BOULDER_CASTER);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(es).ability_cooldown_remaining(Ab::ROLLING_BOULDER),
        4.s(),
        "L4 Rolling Boulder 4.0s cooldown must start when the roll completes"
    );
}

#[test]
fn earth_spirit_enchant_remnant_reveals_invisibility() {
    let (mut s, [es, axe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .scepter()
            .item("item_ward_sentry"),
        Seat::dire(HeroId::AXE).east(120).item("item_invis_sword"),
    ])
    .with_fog()
    .passive()
    .build();

    s.hero(es)
        .use_item_on("item_ward_sentry", arena_east(60))
        .until_cast();
    s.hero(axe).use_item("item_invis_sword").until_cast();
    s.wait_status(axe, StatusFlags::INVISIBLE);

    s.hero(es)
        .cast_on(Ab::PETRIFY, axe)
        .until_effect(axe, Ef::EARTH_SPIRIT_PETRIFIED_ENEMY);
    let ward = s.require_unit(es, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::WardSentry
    });
    s.hero(es).destroy(ward);

    // Advance past Sentry Ward's 0.5s True Sight linger, within Petrify's 3.0s duration.
    s.advance(1.s());
    s.expect_effect(axe, Ef::EARTH_SPIRIT_PETRIFIED_ENEMY);
    assert!(s.can_see(es, axe));
}

/// Earth Spirit Enchant Remnant (Petrify) must set `ethereal` and `phased` on the stone target.
///
/// - Dota `7.42a`: Petrified hero has `stunned, disarmed, ethereal, invulnerable, phased`.
/// - `DotaOSS`: `earth_spirit.rs:850` omits `ModFlags::ETHEREAL` and `ModFlags::PHASED`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/earth_spirit.rs:850-852`.
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn dotaoss_bug_earth_spirit_enchant_remnant_missing_ethereal_and_phased() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [es, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_earth_spirit"))
            .at(ARENA_WEST)
            .level(18)
            .scepter()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(200)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(es).cast_on(ab("earth_spirit_petrify"), axe);
    s.advance(0.6.s());

    let obs = s.observe(axe);
    obs.stunned.assert_true();
    obs.invulnerable.assert_true();
    obs.ethereal.assert_true();
    obs.phased.assert_true();
}

/// Earth Spirit Rolling Boulder must set `rooted` and `phased` during the roll.
///
/// - Dota `7.42a`: While rolling, Earth Spirit has `rooted=true, invulnerable=true, phased=true`.
/// - `DotaOSS`: `ROLLING_BOULDER_CASTER` only sets `ModFlags::INVULNERABLE`, omitting `ROOTED` and
///   `PHASED`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/earth_spirit.rs:1221`.
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn dotaoss_bug_earth_spirit_rolling_boulder_missing_rooted_and_phased() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [es, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_earth_spirit"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("earth_spirit_rolling_boulder"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(es)
        .cast_on(ab("earth_spirit_rolling_boulder"), arena_east(700));
    s.advance(0.8.s());

    let obs = s.observe(es);
    obs.invulnerable.assert_true();
    obs.rooted.assert_true();
    obs.phased.assert_true();
}
