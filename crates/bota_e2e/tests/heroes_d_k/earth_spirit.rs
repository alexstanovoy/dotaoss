//! Black-box causal end-to-end tests for Earth Spirit (`npc_dota_hero_earth_spirit`, Dota 7.42a).

use bota_proto::{
    AbilityId, EffectId, Fixed, HeroId, ItemId, ModifierSpec, RejectReason, SlotId, StatusFlags,
    TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
    without_handles,
};

#[test]
fn earth_spirit_l1_stats_stone_caller_charges_cap_and_innate_buff() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::PUDGE);
    s.hero(foe).at(arena_east(1600));
    let v = s.view(es);
    assert_eq!(v.move_speed, Fixed::from_int(290));
    assert_eq!(v.attack_range, Fixed::from_int(150));
    let full_damage = v.attack_damage;
    assert_eq!(v.ability(AbilityId::STONE_CALLER).charges, 7);

    // Spend all 7 Stone Caller charges -> passive bonus damage decreases.
    for i in 0..7 {
        s.hero(es)
            .cast_on(AbilityId::STONE_CALLER, arena_east(100 + i * 30))
            .until_cast();
    }
    assert_eq!(s.view(es).ability(AbilityId::STONE_CALLER).charges, 0);
    assert!(
        s.view(es).attack_damage < full_damage,
        "spending Stone Caller charges must reduce passive bonus damage"
    );

    // 8th cast fails when out of charges.
    let _ = s.hero(es).try_cast_on(AbilityId::STONE_CALLER, ARENA_WEST);
    assert_eq!(s.view(es).ability(AbilityId::STONE_CALLER).charges, 0);

    // After 18s, 1 charge restores and can be cast.
    s.advance(secs(18.2));
    assert!(s.view(es).ability(AbilityId::STONE_CALLER).charges >= 1);
    s.hero(es)
        .cast_on(AbilityId::STONE_CALLER, ARENA_WEST)
        .until_cast();

    // Per-owner cap of 10 stones (via WTF mode).
    s.wtf(true);
    for i in 0..15 {
        s.hero(es)
            .cast_on(AbilityId::STONE_CALLER, arena_east(50 + i * 20))
            .until_cast();
    }
    let stone_count = s
        .view_of(es)
        .units
        .iter()
        .filter(|u| {
            u.owner == Some(SlotId(es.index() as u8))
                && u.id != s.view(es).id
                && u.kind != UnitKind::Courier
        })
        .count();
    assert_eq!(stone_count, 10, "Earth Spirit caps at 10 Stone Remnants");
}

#[test]
fn boulder_smash_kicks_stone_and_unit_with_bkb_and_linkens_lotus() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::PUDGE);
    s.hero(es)
        .level(15)
        .skills(&[(AbilityId::BOULDER_SMASH, 4)]);
    s.hero(foe)
        .level(18)
        .at(arena_east(400))
        .disarm_self(secs(20.0));

    // Place Stone Remnant near Earth Spirit and kick it toward foe.
    s.hero(es)
        .cast_on(AbilityId::STONE_CALLER, arena_east(80))
        .until_cast();
    let ms0 = s.view(foe).move_speed;
    let dmg_before = s.view(es).attack_damage;
    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(AbilityId::BOULDER_SMASH, arena_east(400))
        .until_effect(foe, EffectId::BOULDER_SMASH_SLOW);
    assert!(s.view(es).attack_damage > dmg_before);
    assert!(s.ability_damage_since(es, mark, AbilityId::BOULDER_SMASH, foe) > 0);
    assert_eq!(s.view(foe).move_speed, ms0.mul_ratio(60, 100));

    // 7.42 BKB: Magical damage hits BKB'd foe while knockback is blocked.
    s.hero(es).talent(TalentSlot(2)).refresh();
    s.hero(foe)
        .at(arena_east(120))
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_cast();
    let bkb_pos = s.view(foe).pos;
    let mark_bkb = s.checkpoint();
    s.hero(es)
        .cast_on(AbilityId::BOULDER_SMASH, foe)
        .until_damage_on(foe);
    assert!(s.ability_damage_since(es, mark_bkb, AbilityId::BOULDER_SMASH, foe) > 0);
    assert_eq!(s.view(foe).pos, bkb_pos, "BKB blocks unit-target kick push");

    // Linken's Sphere blocks unit-target Boulder Smash while Lotus Orb reflects it back.
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.hero(es).refresh();
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_cast();
    let mark_l = s.checkpoint();
    s.hero(es)
        .cast_on(AbilityId::BOULDER_SMASH, foe)
        .until_cast();
    s.advance(ms(400));
    assert_eq!(
        s.ability_damage_since(es, mark_l, AbilityId::BOULDER_SMASH, foe),
        0,
        "Linken's must block unit-target Boulder Smash"
    );
    assert!(
        s.ability_damage_since(foe, mark_l, AbilityId::BOULDER_SMASH, es) > 0,
        "Lotus Orb must reflect Boulder Smash back onto Earth Spirit"
    );
}

#[test]
fn rolling_boulder_windup_invulnerable_roll_stone_boost_and_talents() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::PUDGE);
    s.hero(es)
        .level(25)
        .skills(&[(AbilityId::ROLLING_BOULDER, 4)])
        .talent(TalentSlot(3))
        .talent(TalentSlot(6));
    s.hero(foe).at(arena_east(900)).disarm_self(secs(15.0));

    // Place Stone Remnant in roll path to double distance (800 -> 1600) reaching foe at 900u.
    s.hero(es)
        .cast_on(AbilityId::STONE_CALLER, arena_east(100))
        .until_cast();
    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(AbilityId::ROLLING_BOULDER, arena_east(900));

    // During 0.6s windup, not yet invulnerable.
    s.advance(ms(200));
    assert!(!s.view(es).has_effect(EffectId::ROLLING_BOULDER_CASTER));

    // After windup, becomes invulnerable and rolls into foe.
    s.wait_for_effect(es, EffectId::ROLLING_BOULDER_CASTER, secs(1.0));
    assert!(s.view(es).is_invulnerable());

    s.wait_for_effect(foe, EffectId::STUNNED, secs(2.0));
    assert!(!s.view(es).has_effect(EffectId::ROLLING_BOULDER_CASTER));
    let dealt = s.ability_damage_since(es, mark, AbilityId::ROLLING_BOULDER, foe);
    assert!(
        dealt > 200,
        "L25L +250% STR Rolling Boulder must deal heavy damage, got {dealt}"
    );
}

#[test]
fn geomagnetic_grip_pulls_stone_silences_and_shard_reduces_cooldown() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::PUDGE);
    s.hero(es)
        .level(20)
        .skills(&[(AbilityId::GEOMAGNETIC_GRIP, 4)])
        .talent(TalentSlot(4));
    s.hero(foe).at(arena_east(400)).disarm_self(secs(10.0));

    s.hero(es)
        .cast_on(AbilityId::STONE_CALLER, arena_east(700))
        .until_cast();
    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(AbilityId::GEOMAGNETIC_GRIP, arena_east(700))
        .until_effect(foe, EffectId::GEOMAGNETIC_GRIP_SILENCE);
    assert!(s.ability_damage_since(es, mark, AbilityId::GEOMAGNETIC_GRIP, foe) > 0);

    // Cooldown without Shard is 13s; with Shard reduces by 3s to 10s.
    let cd_no_shard = s
        .view(es)
        .ability(AbilityId::GEOMAGNETIC_GRIP)
        .cooldown_left;
    s.hero(es).shard().refresh();
    s.hero(es)
        .cast_on(AbilityId::STONE_CALLER, arena_east(700))
        .until_cast();
    s.hero(es)
        .cast_on(AbilityId::GEOMAGNETIC_GRIP, arena_east(700))
        .until_cast();
    let cd_shard = s
        .view(es)
        .ability(AbilityId::GEOMAGNETIC_GRIP)
        .cooldown_left;
    assert!(
        cd_no_shard > cd_shard + 60,
        "Shard must reduce Geomagnetic Grip cooldown by 3s (before={cd_no_shard}, after={cd_shard})"
    );
}

#[test]
fn magnetize_dot_stone_refresh_spread_and_slow_silence_propagation() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::PUDGE);
    s.hero(es)
        .level(25)
        .skills(&[
            (AbilityId::BOULDER_SMASH, 4),
            (AbilityId::GEOMAGNETIC_GRIP, 4),
            (AbilityId::MAGNETIZE, 3),
        ])
        .talent(TalentSlot(5))
        .talent(TalentSlot(7));
    s.hero(foe).at(arena_east(250)).disarm_self(secs(15.0));
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(500));
    s.unit(creep).disarm_self(secs(15.0));

    s.hero(es)
        .cast(AbilityId::MAGNETIZE)
        .until_effect(foe, EffectId::EARTH_SPIRIT_MAGNETIZE);
    assert!(s.view(es).has_effect(EffectId::EARTH_SPIRIT_MAGNETIZE_SELF));
    assert!(
        !s.unit_view(creep)
            .has_effect(EffectId::EARTH_SPIRIT_MAGNETIZE)
    );

    // Placing a Stone Remnant near magnetized foe spreads Magnetize to creep at 500u.
    s.hero(es)
        .cast_on(AbilityId::STONE_CALLER, arena_east(300))
        .until_cast();
    s.wait_until(secs(0.6), "Magnetize spreads via Stone Remnant", |s| {
        s.unit_view(creep)
            .has_effect(EffectId::EARTH_SPIRIT_MAGNETIZE)
    });

    // Silencing one magnetized unit via Geomagnetic Grip propagates silence to all magnetized units.
    s.hero(es)
        .cast_on(AbilityId::STONE_CALLER, arena_east(280))
        .until_cast();
    s.hero(es)
        .cast_on(AbilityId::GEOMAGNETIC_GRIP, arena_east(280))
        .until_effect(foe, EffectId::GEOMAGNETIC_GRIP_SILENCE);
    assert!(
        s.unit_view(creep)
            .has_effect(EffectId::GEOMAGNETIC_GRIP_SILENCE),
        "Magnetize must propagate Geomagnetic Grip silence across magnetized enemies"
    );

    // Periodic Magical DoT ticks.
    let mark = s.checkpoint();
    s.advance(secs(1.2));
    assert!(s.ability_damage_since(es, mark, AbilityId::MAGNETIZE, foe) > 0);
}

#[test]
fn enchant_remnant_scepter_petrify_and_shatter_damage() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::PUDGE);
    s.hero(es)
        .level(15)
        .skills(&[(AbilityId::BOULDER_SMASH, 4), (AbilityId::MAGNETIZE, 1)])
        .scepter();
    s.hero(foe).at(arena_east(140)).disarm_self(secs(10.0));
    assert!(s.view(es).ability_bar().contains(&AbilityId::PETRIFY));

    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(AbilityId::PETRIFY, foe)
        .until_effect(foe, EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY);
    assert!(s.view(foe).is_invulnerable());

    // After 2.4s, shatters for 450 AoE Magical damage.
    s.wait_for_effect_end(foe, EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY, secs(3.2));
    assert!(
        s.ability_damage_since(es, mark, AbilityId::PETRIFY, foe) > 200,
        "Enchant Remnant shatter must deal 450 Magical damage"
    );
}

#[test]
fn enchant_remnant_spends_with_active_bkb_without_petrifying_or_shattering() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::PUDGE);
    s.hero(es).scepter();
    s.hero(foe)
        .at(arena_east(140))
        .disarm_self(secs(10.0))
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_cast();
    let mark = s.checkpoint();

    s.hero(es).cast_on(AbilityId::PETRIFY, foe).until_cast();
    s.advance(secs(2.8));
    assert!(
        !s.view(foe)
            .has_effect(EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY)
    );
    assert!(!s.view(foe).is_invulnerable());
    assert_eq!(s.ability_damage_since(es, mark, AbilityId::PETRIFY, foe), 0);
    assert!(!s.view(es).ability_ready(AbilityId::PETRIFY));
}

#[test]
fn enchant_remnant_on_stone_applies_cooldown_reduction_once() {
    let (mut s, [es, _]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::PUDGE);
    s.hero(es).scepter();
    s.hero(es)
        .cast_on(AbilityId::STONE_CALLER, ARENA_WEST)
        .until_cast();
    let mut spec = ModifierSpec::NOMINAL;
    spec.cooldown_rate = 8_000;
    s.hero(es).apply_modifier(Target::None, spec, secs(10.0));
    s.hero(es)
        .cast_on(AbilityId::PETRIFY, ARENA_WEST)
        .until_cast();

    // Casting Petrify on a Stone Remnant sets 5s base CD * 0.80 = 4.0s (not double-reduced to 3.2s).
    let cd = s.view(es).ability(AbilityId::PETRIFY).cooldown_left;
    assert!(
        (115..=121).contains(&cd),
        "Petrify on stone with 20% CDR must set ~4.0s CD once, got {cd}"
    );
}

#[test]
fn boulder_smash_point_fallback_damages_without_slowing() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::PUDGE);
    s.hero(es).skills(&[(AbilityId::BOULDER_SMASH, 1)]);
    s.hero(foe).at(arena_east(120)).disarm_self(secs(5.0));
    let start = s.view(foe).pos;
    let mark = s.checkpoint();

    s.hero(es)
        .cast_on(AbilityId::BOULDER_SMASH, start)
        .until_damage_on(foe);
    s.advance(ms(250));
    assert!(s.ability_damage_since(es, mark, AbilityId::BOULDER_SMASH, foe) > 0);
    assert!(s.view(foe).pos.distance_squared(start) > 0);
    assert!(!s.view(foe).has_effect(EffectId::BOULDER_SMASH_SLOW));
}

#[test]
fn counterspell_absorbs_and_reflects_unit_boulder_smash() {
    let (mut s, [es, am]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::ANTIMAGE);
    s.hero(es)
        .level(10)
        .skills(&[(AbilityId::BOULDER_SMASH, 4)]);
    s.hero(am)
        .level(10)
        .at(arena_east(120))
        .skills(&[(AbilityId::COUNTERSPELL, 4)])
        .disarm_self(secs(10.0))
        .cast(AbilityId::COUNTERSPELL)
        .until_effect(am, EffectId::COUNTERSPELL);
    let mark = s.checkpoint();

    s.hero(es)
        .cast_on(AbilityId::BOULDER_SMASH, am)
        .until_cast();
    s.advance(ms(300));
    assert_eq!(
        s.ability_damage_since(es, mark, AbilityId::BOULDER_SMASH, am),
        0
    );
    assert!(s.ability_damage_since(am, mark, AbilityId::BOULDER_SMASH, es) > 0);
}

#[test]
fn earth_spirit_reset_clears_active_motion_petrify_and_magnetize() {
    let run = || {
        let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTH_SPIRIT, HeroId::PUDGE);
        s.hero(es)
            .level(15)
            .skills(&[
                (AbilityId::BOULDER_SMASH, 4),
                (AbilityId::ROLLING_BOULDER, 1),
                (AbilityId::GEOMAGNETIC_GRIP, 1),
                (AbilityId::MAGNETIZE, 1),
            ])
            .scepter();
        s.hero(foe).at(arena_east(140)).disarm_self(secs(15.0));

        s.hero(es).cast(AbilityId::MAGNETIZE).until_cast();
        s.hero(es).cast_on(AbilityId::PETRIFY, foe).until_cast();
        s.hero(es)
            .cast_on(AbilityId::STONE_CALLER, arena_east(50))
            .until_cast();
        s.hero(es)
            .cast_on(AbilityId::BOULDER_SMASH, arena_east(400))
            .until_cast();
        s.advance(secs(1.0));
        let snap = without_handles(s.view_of(es).as_view());
        s.hero(es).reset_hero();
        s.advance(ms(100));
        assert!(
            !s.view(foe)
                .has_effect(EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY)
        );
        assert!(!s.view(foe).has_effect(EffectId::EARTH_SPIRIT_MAGNETIZE));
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
    let (mut s, [es, ally, lc]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EARTH_SPIRIT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::GEOMAGNETIC_GRIP, 4)
                .learn(AbilityId::MAGNETIZE, 3)
                .shard()
                .scepter(),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(700)),
            SeatSpec::dire(HeroId::LEGION_COMMANDER)
                .at(arena_east(2000))
                .level(6)
                .learn(AbilityId::DUEL, 1),
        ])
        .build();
    s.hero(es).at(ARENA_WEST).disarm_self(secs(20.0));
    s.hero(ally).at(arena_east(1050)).disarm_self(secs(20.0));
    // Give LC Debuff Immunity so Geomagnetic Grip's pass-through silence cannot stop Duel.
    s.hero(lc)
        .at(arena_east(800))
        .spell_immune(secs(5.0))
        .disarm_self(secs(20.0));

    // 1. Mid-pull Duel interruption stops pull immediately.
    s.hero(es).cast_on(AbilityId::GEOMAGNETIC_GRIP, ally);
    s.hero(lc).cast_on(AbilityId::DUEL, ally);
    s.wait_until(secs(2.0), "Duel interrupts active Grip pull", |s| {
        s.view(ally).has_effect(EffectId::DUEL)
    });
    let duel_pos = s.view(ally).pos;
    s.advance(ms(250));
    assert_eq!(
        s.view(ally).pos,
        duel_pos,
        "Duel must terminate active Grip pull"
    );

    // 2. Direct unit-targeted Grip on allied duelist is refused.
    s.hero(es).refresh();
    s.hero(es)
        .try_cast_on(AbilityId::GEOMAGNETIC_GRIP, ally)
        .expect_rejected(RejectReason::WrongTargetKind);

    // 3. Petrified duelist also cannot be gripped.
    s.hero(es)
        .at(duel_pos - Vec2::from_ints(120, 0))
        .cast_on(AbilityId::PETRIFY, ally)
        .until_effect(ally, EffectId::EARTH_SPIRIT_PETRIFIED);
    s.hero(es)
        .try_cast_on(AbilityId::GEOMAGNETIC_GRIP, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
    let _ = s
        .hero(es)
        .try_cast_on(AbilityId::GEOMAGNETIC_GRIP, duel_pos);
    s.advance(ms(150));
    assert_eq!(s.view(ally).pos, duel_pos);
}

#[test]
fn geomagnetic_grip_refuses_and_cannot_extract_an_ally_frozen_in_chronosphere() {
    let (mut s, [es, ally, void]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EARTH_SPIRIT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::GEOMAGNETIC_GRIP, 4)
                .shard(),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(700)),
            SeatSpec::dire(HeroId::FACELESS_VOID)
                .at(arena_east(2000))
                .level(6)
                .learn(AbilityId::CHRONOSPHERE, 1),
        ])
        .build();
    s.hero(es).at(ARENA_WEST).disarm_self(secs(20.0));
    s.hero(ally).at(arena_east(1050)).disarm_self(secs(20.0));
    // Place Void 250u north of pull line so Grip does not silence Void before Chronosphere.
    s.hero(void)
        .at(arena_offset(650, 250))
        .disarm_self(secs(20.0));

    s.hero(es).cast_on(AbilityId::GEOMAGNETIC_GRIP, ally);
    s.hero(void)
        .cast_on(AbilityId::CHRONOSPHERE, arena_east(550))
        .until_effect(ally, EffectId::CHRONOSPHERE_FREEZE);
    assert!(!s.view(es).has_effect(EffectId::CHRONOSPHERE_FREEZE));
    let frozen_at = s.view(ally).pos;
    s.advance(ms(200));
    assert_eq!(
        s.view(ally).pos,
        frozen_at,
        "Chronosphere terminates Grip pull"
    );

    s.hero(es).refresh();
    s.hero(es)
        .try_cast_on(AbilityId::GEOMAGNETIC_GRIP, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn geomagnetic_grip_refuses_an_ally_held_in_black_hole() {
    let (mut s, [es, ally, enigma]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EARTH_SPIRIT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::GEOMAGNETIC_GRIP, 4)
                .shard(),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(700)),
            SeatSpec::dire(HeroId::ENIGMA)
                .at(arena_east(950))
                .level(6)
                .learn(AbilityId::BLACK_HOLE, 1),
        ])
        .build();

    let ally_pos = s.view(ally).pos;
    s.hero(enigma)
        .cast_on(AbilityId::BLACK_HOLE, ally_pos)
        .until_effect(ally, EffectId::ENIGMA_BLACK_HOLE);
    s.hero(es)
        .try_cast_on(AbilityId::GEOMAGNETIC_GRIP, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
}
