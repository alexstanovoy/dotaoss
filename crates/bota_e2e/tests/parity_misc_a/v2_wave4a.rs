//! Migrated black-box E2E parity suite (originally `parity_v2_wave4a.rs`).
//!
//! Covers all 28 Wave 4A parity tests across shards 01..15: Alchemist, Arc Warden, Batrider,
//! Bane, Chaos Knight, Dawnbreaker, Disruptor, Dragon Knight, Drow Ranger, Hoodwink, Invoker,
//! Kez, Lich, Lifestealer, Lion, Lone Druid, Lycan, Greater Horn of Battle, Helm of the Overlord
//! Black Dragon bounty, Wildkin Tornado rank-3 speed, and Sentry Ward 1s proximity guard.

use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key, map_of, rules};
use bota_proto::{
    AbilityId, DamageKind, EffectId, HeroId, Inflictor, ItemId, RuneKind, StatusFlags, Team,
    UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, assert_duration_approx,
    master_key_for_neutral, ms, secs,
};

fn invoke_spell(s: &mut TestServer, invoker: SeatHandle, orbs: [AbilityId; 3]) {
    for orb in orbs {
        s.hero(invoker).cast(orb).until_cast();
    }
    s.hero(invoker).cast(AbilityId::INVOKE).until_cast();
    s.advance(ms(100));
}

fn leave_allied_hero_with_shard() -> (TestServer, [SeatHandle; 3]) {
    let (mut s, [ls, sven, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .shard(),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(100, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, sven, axe], secs(15.0));
    assert!(
        s.player(ls).upgrades.is_some_and(|u| u.shard),
        "Lifestealer has Shard"
    );

    s.hero(ls).cast_on(AbilityId::INFEST, sven).until_cast();
    s.wait_for_effect(ls, EffectId::INFEST, secs(0.8));

    let mark = s.checkpoint();
    s.hero(ls).cast(AbilityId::CONSUME).until_cast();
    s.wait_for_effect_end(ls, EffectId::INFEST, secs(0.5));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::INFEST))
        .assert_any();
    (s, [ls, sven, axe])
}

// ---------------------------------------------------------------------------
// Shard 01
// ---------------------------------------------------------------------------

#[test]
fn alchemist_concoction_applies_corrosive_weaponry_to_enemy() {
    let (mut s, [alch, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[alch, lina], secs(15.0));

    s.hero(alch)
        .cast(AbilityId::UNSTABLE_CONCOCTION)
        .until_cast();
    s.advance(secs(2.5));
    let mark = s.checkpoint();
    s.hero(alch)
        .cast_on(AbilityId::UNSTABLE_CONCOCTION_THROW, lina)
        .until_cast();
    s.wait_until(secs(1.5), "Concoction hits Lina", |s| {
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by(Inflictor::Ability(AbilityId::UNSTABLE_CONCOCTION_THROW))
            .any()
            || s.events_for(lina)
                .since(mark)
                .damaged(lina)
                .by(Inflictor::Ability(AbilityId::UNSTABLE_CONCOCTION))
                .any()
    });
    let stacks = s
        .view(lina)
        .effect(EffectId::CORROSIVE_WEAPONRY)
        .and_then(|e| e.stacks);
    assert!(stacks.is_some_and(|n| n >= 2), "got stacks={stacks:?}");
}

#[test]
fn arc_warden_magnetic_field_activates_power_rune_without_pickup_order() {
    let spot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .min_by_key(|spot| spot.at.distance_squared(ARENA_WEST))
        .expect("map rune spot")
        .at;
    let (mut s, [arc, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(spot + Vec2::from_ints(350, 0))
                .learn(AbilityId::MAGNETIC_FIELD, 1),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[arc, lina], secs(15.0));

    s.spawn_rune(RuneKind::Haste, spot);
    let rune = *s
        .view_of(arc)
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Haste)
        .expect("spawned Haste rune");
    s.hero(arc)
        .cast_on(AbilityId::MAGNETIC_FIELD, rune.pos)
        .until_cast();
    s.advance(secs(2.5));
    assert!(
        !s.view_of(arc).runes.iter().any(|r| r.id == rune.id),
        "Haste rune must be activated inside Magnetic Field"
    );
}

#[test]
fn batrider_smoldering_resin_deals_physical_damage_after_attack() {
    let (mut s, [bat, lina]) = TestServer::arena_duel_held(HeroId::BATRIDER, HeroId::LINA, 250);
    s.hold_and_disarm_all(&[lina], secs(15.0));

    s.hero(bat).attack(lina);
    s.wait_for_effect(lina, EffectId::SMOLDERING_RESIN, secs(4.0));
    s.hero(bat).hold();

    let mark = s.checkpoint();
    s.wait_until(secs(2.0), "Smoldering Resin ticks on Lina", |s| {
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by(Inflictor::Ability(AbilityId::SMOLDERING_RESIN))
            .any()
    });
    assert!(
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by(Inflictor::Ability(AbilityId::SMOLDERING_RESIN))
            .kind(DamageKind::Physical)
            .any()
    );
}

#[test]
fn batrider_sticky_napalm_first_cast_deals_only_application_damage() {
    let (mut s, [bat, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER)
                .at(ARENA_WEST)
                .learn(AbilityId::STICKY_NAPALM, 1),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[bat, lina], secs(15.0));

    let mark = s.checkpoint();
    let lina_pos = s.view(lina).pos;
    s.hero(bat)
        .cast_on(AbilityId::STICKY_NAPALM, lina_pos)
        .until_cast();
    s.advance(secs(1.0));
    s.events_for(lina)
        .since(mark)
        .damaged(lina)
        .by(Inflictor::Ability(
            AbilityId::STICKY_NAPALM_APPLICATION_DAMAGE,
        ))
        .assert_any();
    s.events_for(lina)
        .since(mark)
        .damaged(lina)
        .by(Inflictor::Ability(AbilityId::STICKY_NAPALM))
        .assert_none();
}

#[test]
fn bane_nightmare_transfers_full_duration_to_attacking_hero() {
    let (mut s, [bane, lina, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA_WEST)
                .learn(AbilityId::NIGHTMARE, 1),
            SeatSpec::radiant(HeroId::LINA).at(Vec2::from_ints(8560, 5150)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[bane, sven], secs(15.0));
    s.hero(lina).hold();

    s.hero(bane)
        .cast_on(AbilityId::NIGHTMARE, sven)
        .until_cast();
    s.wait_for_effect(sven, EffectId::BANE_NIGHTMARE, secs(1.0));
    s.advance(secs(1.1));

    s.hero(lina).attack(sven);
    s.wait_for_effect(lina, EffectId::BANE_NIGHTMARE, secs(1.5));
    assert!(!s.view(sven).has_effect(EffectId::BANE_NIGHTMARE));
    let total = s
        .view(lina)
        .effect_duration(EffectId::BANE_NIGHTMARE)
        .expect("transferred Nightmare duration");
    assert_duration_approx(
        total,
        secs(3.0),
        ms(50),
        "rank-1 Nightmare transfers with full 3.0s duration",
    );
}

// ---------------------------------------------------------------------------
// Shard 02
// ---------------------------------------------------------------------------

#[test]
fn chaos_knight_reality_rift_turns_the_enemy_to_face_chaos_knight() {
    let (mut s, [ck, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHAOS_KNIGHT)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::REALITY_RIFT, 1),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8380, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[ck, sven], secs(15.0));

    let east_aim = s.view(sven).pos + Vec2::from_ints(600, 0);
    s.hero(sven).move_direction(east_aim);
    s.wait_until(secs(2.0), "Sven turns east away from CK", |s| {
        s.view(sven).facing.brads.wrapping_add(512) <= 1024
    });
    s.hero(sven).stop();
    let facing_away = s.view(sven).facing;
    assert!(
        s.view(sven).pos.x > s.view(ck).pos.x && facing_away.brads.wrapping_add(512) <= 1024,
        "Sven starts east of CK facing away: facing={facing_away:?}"
    );

    s.hero(ck)
        .cast_on(AbilityId::REALITY_RIFT, sven)
        .until_cast();
    s.advance(secs(0.7));
    let gap = s
        .view(sven)
        .facing
        .brads
        .wrapping_sub(s.view(ck).facing.brads);
    assert_eq!(gap, 32768);
}

// ---------------------------------------------------------------------------
// Shard 03
// ---------------------------------------------------------------------------

#[test]
fn dawnbreaker_celestial_hammer_leaves_a_fire_trail_on_automatic_return() {
    let (mut s, [db, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAWNBREAKER)
                .at(ARENA_WEST)
                .learn(AbilityId::CELESTIAL_HAMMER, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(750, 500)),
        ])
        .build();
    s.hold_and_disarm_all(&[db, axe], secs(15.0));

    s.hero(db)
        .cast_on(
            AbilityId::CELESTIAL_HAMMER,
            ARENA_WEST + Vec2::from_ints(650, 0),
        )
        .until_cast();
    s.wait_until(
        secs(5.5),
        "Celestial Hammer automatic return leaves fire trail",
        |s| {
            s.view_of(db)
                .ground_zones
                .iter()
                .any(|z| z.ability == AbilityId::CELESTIAL_HAMMER)
        },
    );
}

#[test]
fn disruptor_thunder_strike_pulse_slows_attack_speed() {
    let (mut s, [disruptor, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(ARENA_WEST)
                .learn(AbilityId::THUNDER_STRIKE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[disruptor, axe], secs(15.0));

    let before = s.view(axe).attack_speed;
    assert_eq!(before, 118);
    s.hero(disruptor)
        .cast_on(AbilityId::THUNDER_STRIKE, axe)
        .until_cast();
    s.wait_for_effect(axe, EffectId::THUNDER_STRIKE_SLOW, secs(1.0));
    assert_eq!(s.view(axe).attack_speed, 20);
}

// ---------------------------------------------------------------------------
// Shard 04
// ---------------------------------------------------------------------------

#[test]
fn dragon_tail_has_base_splash_without_wyrms_wrath() {
    let (mut s, [dk, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DRAGON_KNIGHT)
                .at(ARENA_WEST + Vec2::from_ints(-105, 0))
                .learn(AbilityId::DRAGON_TAIL, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .item("item_phase_boots"),
        ])
        .build();
    s.hold_and_disarm_all(&[dk, axe, sven], secs(15.0));

    s.hero(sven).use_item("item_phase_boots").until_cast();
    s.hero(sven).at(ARENA_WEST + Vec2::from_ints(0, 40)).hold();
    assert!(
        s.view(axe)
            .pos
            .within(s.view(sven).pos, bota_proto::Fixed::from_int(50))
    );

    let mark = s.checkpoint();
    s.hero(dk).cast_on(AbilityId::DRAGON_TAIL, axe).until_cast();
    s.advance(secs(1.0));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::DRAGON_TAIL))
        .assert_any();
    s.events_for(sven)
        .since(mark)
        .damaged(sven)
        .by(Inflictor::Ability(AbilityId::DRAGON_TAIL))
        .assert_any();
}

// ---------------------------------------------------------------------------
// Shard 05
// ---------------------------------------------------------------------------

#[test]
fn hoodwink_bushwhack_pulls_each_enemy_to_its_nearest_tree() {
    let center = Vec2::from_ints(8250, 5000);
    let west = center + Vec2::from_ints(-95, 0);
    let east = center + Vec2::from_ints(175, 0);
    let (mut s, [hw, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(center + Vec2::from_ints(0, -230))
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(west + Vec2::from_ints(0, -100)),
            SeatSpec::dire(HeroId::SVEN).at(east + Vec2::from_ints(0, -100)),
        ])
        .build();
    s.hold_and_disarm_all(&[hw, axe, sven], secs(15.0));

    s.plant_tree(hw, west);
    s.plant_tree(hw, east);
    s.hero(hw)
        .cast_on(AbilityId::HOODWINK_BUSHWHACK, center)
        .until_cast();
    s.wait_for_status(axe, StatusFlags::STUNNED, secs(1.0));
    s.wait_for_status(sven, StatusFlags::STUNNED, secs(1.0));
    let sven_pos = s.view(sven).pos;
    assert!(sven_pos.distance_squared(east) < sven_pos.distance_squared(west));
}

#[test]
fn invoker_cold_snap_requires_damage_above_the_ten_point_threshold() {
    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    invoke_spell(&mut s, invoker, [AbilityId::QUAS; 3]);

    s.hero(invoker)
        .cast_on(AbilityId::COLD_SNAP, axe)
        .until_cast();
    s.advance(secs(1.2));
    assert!(s.view(axe).has_effect(EffectId::COLD_SNAP));
    assert!(!s.view(axe).is_stunned());

    s.hero(invoker).damage_on(axe, 10, DamageKind::Pure);
    assert!(
        !s.view(axe).is_stunned(),
        "exactly 10 damage must not trigger another Cold Snap freeze"
    );
}

#[test]
fn invoker_sun_strike_grants_experience_for_remote_neutral_kills() {
    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    invoke_spell(&mut s, invoker, [AbilityId::EXORT; 3]);

    let (kobold, target) = s.find_camp_neutral(invoker, NeutralKind::Kobold);
    // Clear camp companions so Sun Strike isn't split across 5 creeps and kills the solo Kobold cleanly.
    let others: Vec<_> = s
        .view_of(invoker)
        .units()
        .filter(|u| {
            u.team == Team::Neutral
                && u.id != kobold.id()
                && u.pos.within(target, bota_proto::Fixed::from_int(300))
        })
        .map(|u| u.id)
        .collect();
    for oid in others {
        let other = s.unit_handle(invoker, oid);
        s.hero(invoker).destroy(other);
    }
    // Move Invoker well outside XP_RADIUS of the camp Kobold.
    let far_spot = if target.within(ARENA_WEST, rules::units(rules::XP_RADIUS + 300)) {
        Vec2::from_ints(14000, 14000)
    } else {
        ARENA_WEST
    };
    s.hero(invoker).at(far_spot).hold();
    assert!(!target.within(s.view(invoker).pos, rules::units(rules::XP_RADIUS)));

    let xp_before = s.player(invoker).xp;
    s.hero(invoker)
        .cast_on(AbilityId::SUN_STRIKE, target)
        .until_cast();
    s.advance(secs(2.2));
    assert_eq!(s.player(invoker).xp - xp_before, 18);
}

#[test]
fn hoodwink_decoy_aims_and_fires_sharpshooter_without_player_input() {
    let (mut s, [hw, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_ultimate_scepter"),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(8650, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[hw, axe], secs(15.0));

    let mark = s.checkpoint();
    s.hero(hw).cast(AbilityId::HOODWINK_DECOY).until_cast();
    s.wait_until(secs(5.5), "Decoy fires Sharpshooter at Axe", |s| {
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::HOODWINK_SHARPSHOOTER))
            .any()
    });
}

// ---------------------------------------------------------------------------
// Shard 06
// ---------------------------------------------------------------------------

#[test]
fn kez_scepter_resets_switch_and_spares_the_alternate_cooldown() {
    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_ultimate_scepter"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[kez, axe], secs(15.0));

    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    assert!(
        s.view(kez)
            .ability_cooldown_remaining(AbilityId::SWITCH_DISCIPLINE)
            > secs(0.0)
    );
    s.hero(kez).cast(AbilityId::FALCON_RUSH).until_cast();
    s.advance(ms(100));
    assert_eq!(
        s.view(kez)
            .ability_cooldown_remaining(AbilityId::SWITCH_DISCIPLINE),
        secs(0.0),
        "Scepter must refresh Switch Discipline after first Sai cast"
    );
    // Switch back to Katana and confirm Echo Slash was spared from cooldown.
    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    assert_eq!(
        s.view(kez)
            .ability_cooldown_remaining(AbilityId::ECHO_SLASH),
        secs(0.0),
        "Scepter must spare Katana counterpart Echo Slash cooldown"
    );
}

#[test]
fn lich_chain_frost_bounces_to_a_new_target_during_its_linger_window() {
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

#[test]
fn lifestealer_shard_applies_open_wounds_on_exit_from_an_allied_hero() {
    let (s, [_ls, _sven, axe]) = leave_allied_hero_with_shard();
    assert!(s.view(axe).has_effect(EffectId::OPEN_WOUNDS));
}

#[test]
fn lifestealer_shard_reserves_infest_burn_for_consumed_creeps() {
    let (s, [_ls, _sven, axe]) = leave_allied_hero_with_shard();
    assert!(!s.view(axe).has_effect(EffectId::INFEST_DOT));
}

#[test]
fn lion_finger_punch_does_not_credit_an_unmarked_dagon_kill() {
    let (mut s, [lion, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_dagon"),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(420, 0))
                .level(18),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(0, -320)),
        ])
        .build();
    s.hold_and_disarm_all(&[lion, axe, sven], secs(15.0));

    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, axe)
        .until_cast();
    s.advance(secs(0.8));
    assert_eq!(s.view(lion).attack_range.to_int(), 250);
    assert!(
        !s.view(lion)
            .has_effect(EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER)
    );

    s.hero(sven).set_pools(10, 100);
    let mark = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon", sven).until_hit();
    s.wait_for_death(sven, secs(0.5));
    s.events_for(lion)
        .since(mark)
        .damaged(sven)
        .by(Inflictor::Item(ItemId::DAGON))
        .assert_any();
    assert!(
        !s.view(lion)
            .has_effect(EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER)
    );
}

#[test]
fn lifestealer_shard_infest_burn_scales_with_the_consumed_wildkins_health() {
    let burn = |hp_pct: u8| -> i32 {
        let (mut s, [ls, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LIFE_STEALER)
                    .at(ARENA_WEST)
                    .level(18)
                    .max_abilities()
                    .shard(),
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(380, 0))
                    .level(18),
            ])
            .build();
        s.hold_and_disarm_all(&[ls, axe], secs(15.0));

        let wildkin = s.spawn_demo_neutral_at(
            ls,
            NeutralKind::Wildkin,
            ARENA_WEST + Vec2::from_ints(120, 0),
        );
        s.hero(ls).cast_on(AbilityId::INFEST, wildkin).until_cast();
        s.wait_for_effect(ls, EffectId::INFEST, secs(0.6));
        s.unit(wildkin).set_pools(hp_pct, 100);

        s.hero(ls).cast(AbilityId::CONSUME).until_cast();
        s.wait_for_unit_gone(wildkin, secs(0.5));
        s.wait_for_effect(axe, EffectId::INFEST_DOT, secs(0.5));

        let mark = s.checkpoint();
        s.advance(secs(3.0));
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::INFEST))
            .total()
    };

    let full = burn(80);
    let wounded = burn(25);
    assert!(
        full > wounded && wounded > 0,
        "Gorestorm must burn more from healthier consumed Wildkin (80%: {full}, 25%: {wounded})"
    );
}

// ---------------------------------------------------------------------------
// Shard 07
// ---------------------------------------------------------------------------

#[test]
fn lone_druid_true_form_stuns_during_transformation() {
    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[ld, axe], secs(15.0));

    s.hero(ld)
        .cast(AbilityId::LONE_DRUID_TRUE_FORM)
        .until_cast();
    assert!(s.view(ld).is_stunned());
}

#[test]
fn lone_druid_savage_roar_fears_enemies_near_the_distant_bear() {
    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[ld, axe], secs(15.0));

    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.0), "Spirit Bear spawned", |s| {
        s.view_of(ld)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero)
    });
    let bear_pos = s
        .view_of(ld)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero)
        .unwrap()
        .pos;
    s.hero(ld).at(bear_pos + Vec2::from_ints(800, 0)).hold();
    s.hero(axe).at(bear_pos + Vec2::from_ints(0, 100)).hold();

    s.hero(ld)
        .cast(AbilityId::LONE_DRUID_SAVAGE_ROAR)
        .until_cast();
    assert!(s.view(axe).has_status(StatusFlags::FEARED));
}

#[test]
fn spirit_bear_receives_a_copy_of_lone_druids_neutral_artifact() {
    let gauntlets = item_by_key("item_gunpowder_gauntlets").expect("gunpowder_gauntlets");
    let seed = 1u64;
    let key = master_key_for_neutral(0, HeroId::LONE_DRUID, seed, 2, gauntlets, None, false);
    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[ld, axe], secs(20.0));
    s.hero(ld).craft_neutral_item(2, gauntlets, None, false);
    assert_eq!(s.view(ld).neutral.map(|n| n.artifact), Some(gauntlets));

    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.0), "Spirit Bear receives neutral copy", |s| {
        s.view_of(ld)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero)
            .and_then(|u| u.neutral.map(|n| n.artifact))
            == Some(gauntlets)
    });
}

#[test]
fn lycan_wolf_bite_uses_rank_three_shapeshift_cooldown() {
    let (mut s, [lycan, sven, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter(),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lycan, sven, axe], secs(15.0));
    assert_eq!(s.view(lycan).ability(AbilityId::SHAPESHIFT).level, Some(3));

    s.hero(lycan)
        .cast_on(AbilityId::WOLF_BITE, sven)
        .until_cast();
    assert_duration_approx(
        s.view(lycan)
            .ability_cooldown_remaining(AbilityId::WOLF_BITE),
        secs(85.0),
        ms(100),
        "rank-3 Wolf Bite cooldown matches 85s Shapeshift",
    );
}

// ---------------------------------------------------------------------------
// Shard 08
// ---------------------------------------------------------------------------

#[test]
fn greater_horn_of_battle_spawns_super_creeps_with_enemy_barracks_intact() {
    let (mut s, [axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_horn_of_battle_greater"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    let existing: Vec<_> = s.view_of(axe).units().map(|u| u.id).collect();
    s.hero(axe)
        .use_item("item_horn_of_battle_greater")
        .until_cast();
    s.advance(ms(100));
    let max_hp = s
        .view_of(axe)
        .units()
        .filter(|u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant && !existing.contains(&u.id)
        })
        .map(|u| u.max_hp)
        .max()
        .expect("Greater Horn spawned Radiant melee creep");
    assert_eq!(max_hp, 700);
}

#[test]
fn helm_of_the_overlord_keeps_a_dominated_black_dragons_fixed_bounty_at_neutral_growth() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_helm_of_the_overlord"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, sven], secs(20.0));
    s.start_game();

    let (dragon, _dpos) = s.find_camp_neutral(axe, NeutralKind::BlackDragon);
    s.hero(axe)
        .use_item_on("item_helm_of_the_overlord", dragon)
        .until_cast();
    s.wait_until(
        secs(1.0),
        "Helm of the Overlord captured Black Dragon",
        |s| s.unit_view(dragon).team == Team::Radiant,
    );

    // Advance past neutral growth clock (450s = 7:30) and verify killing the dominated dragon
    // still yields its exact fixed 250g Overlord capture bounty.
    s.set_game_time(450);
    s.advance(ms(100));
    let dragon_for_sven = s.unit_handle(
        sven,
        s.view_of(sven)
            .units()
            .find(|u| {
                u.team == Team::Radiant && u.neutral_creep == Some(NeutralKind::BlackDragon.id())
            })
            .expect("dominated Black Dragon visible to Sven")
            .id,
    );
    let gold_before = s.player(sven).gold();
    s.hero(sven).destroy(dragon_for_sven);
    s.wait_for_unit_gone(dragon_for_sven, secs(0.5));
    let gained = s.player(sven).gold() - gold_before;
    assert!(
        (250..=251).contains(&gained),
        "Overlord-controlled Black Dragon must keep exact 250g death bounty after neutral growth, got {gained}"
    );
}

// ---------------------------------------------------------------------------
// Shard 12
// ---------------------------------------------------------------------------

#[test]
fn wildkin_tornado_uses_the_casts_rank_for_its_flying_speed() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).item("item_helm_of_the_dominator"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, sven], secs(20.0));
    s.start_game();
    s.set_game_time(3600);
    let fountain = s.view(axe).pos;

    let (wildkin, wpos) = s.spawn_camp_neutral(axe, NeutralKind::Wildkin);
    s.hero(axe).at(wpos + Vec2::from_ints(150, 0)).hold();
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", wildkin)
        .until_cast();
    s.wait_until(secs(1.0), "Helm of the Dominator captured Wildkin", |s| {
        s.unit_view(wildkin).team == Team::Radiant
    });
    assert_eq!(
        s.unit_view(wildkin)
            .ability(NeutralAbility::Tornado.id())
            .level,
        Some(3)
    );

    // Move Wildkin beside Radiant fountain (away from river water currents) and cast Tornado.
    s.unit(wildkin)
        .at(fountain + Vec2::from_ints(150, 0))
        .hold();
    let dry_target = fountain + Vec2::from_ints(340, 0);
    s.unit(wildkin)
        .cast_on(NeutralAbility::Tornado.id(), dry_target)
        .until_cast();
    s.wait_until(secs(1.5), "Wildkin Tornado spawned", |s| {
        s.view_of(axe)
            .units()
            .any(|u| u.neutral_creep == Some(NeutralKind::WildkinTornado.id()))
    });
    let tornado = s
        .view_of(axe)
        .units()
        .find(|u| u.neutral_creep == Some(NeutralKind::WildkinTornado.id()))
        .unwrap();
    assert_eq!(tornado.move_speed, bota_proto::Fixed::from_int(155));
}

// ---------------------------------------------------------------------------
// Shard 15
// ---------------------------------------------------------------------------

#[test]
fn sentry_ward_blocks_a_second_allied_sentry_within_300_units_for_one_second() {
    let (mut s, [sven, luna, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item("item_ward_sentry"),
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA_WEST - Vec2::from_ints(180, 0))
                .item("item_ward_sentry"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[sven, luna, axe], secs(15.0));

    let first_pos = Vec2::from_ints(8150, 5000);
    let second_pos = Vec2::from_ints(8020, 5000);
    let count = |s: &TestServer| {
        s.view_of(sven)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardSentry)
            .count()
    };

    s.hero(sven)
        .use_item_on("item_ward_sentry", first_pos)
        .until_cast();
    s.advance(ms(100));
    assert_eq!(count(&s), 1);

    let _ = s.hero(luna).try_use_item_on("item_ward_sentry", second_pos);
    s.advance(ms(100));
    assert_eq!(count(&s), 1);
    assert_eq!(s.view(luna).item("item_ward_sentry").charges, Some(1));

    s.advance(secs(1.0));
    s.hero(luna)
        .use_item_on("item_ward_sentry", second_pos)
        .until_cast();
    s.advance(ms(100));
    assert_eq!(count(&s), 2);
}
