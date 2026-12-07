//! Protocol-only causal E2E migrations of `parity_v3_s12`..`parity_v3_s15` (Dota 7.42a build 6997).

use std::time::Duration;

use bota_core::{DOTA_RUNE_SPOTS, rules};
use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    Order, RuneKind, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, ms, secs};

// ============================================================================
// parity_v3_s12 (10 tests)
// ============================================================================

#[test]
fn disarmed_dazzle_deals_spell_damage_without_a_scepter_shadow_wave_attack() {
    let (mut s, [dazzle, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hero(dazzle)
        .control(dazzle, ControlKind::Disarm, secs(4.0));
    let mark = s.checkpoint();
    s.hero(dazzle)
        .cast_on(AbilityId::SHADOW_WAVE, dazzle)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.5));
    assert!(s.view(dazzle).has_status(StatusFlags::DISARMED));
    s.events_for(dazzle)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::SHADOW_WAVE)
        .assert_any();
    let auto_hits = s
        .events_for(dazzle)
        .since(mark)
        .all()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { source: Some(src), target, inflictor: None, .. }
                    if src == s.view(dazzle).id && target == s.entity_of(dazzle, axe).unwrap()
            )
        })
        .count();
    assert_eq!(auto_hits, 0);
}

#[test]
fn scepter_shadow_wave_accepts_an_enemy_hero_as_its_primary_target() {
    let (mut s, [dazzle, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hero(dazzle)
        .cast_on(AbilityId::SHADOW_WAVE, axe)
        .until_cast_within(secs(1.0));
}

#[test]
fn through_the_realm_cannot_pull_dazzles_rooted_body() {
    let (mut s, [dazzle, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .shard()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9000, 5000)),
        ])
        .build();
    s.hero(dazzle)
        .cast_on(AbilityId::NOTHL_PROJECTION, Vec2::from_ints(8400, 5000))
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Nothl body exists", |srv| {
        srv.try_controlled_unit(dazzle, |u| {
            u.effects
                .iter()
                .any(|e| e.id == EffectId::NOTHL_PROJECTION_BODY)
        })
        .is_some()
    });
    let body = s.controlled_unit(dazzle, |u| {
        u.effects
            .iter()
            .any(|e| e.id == EffectId::NOTHL_PROJECTION_BODY)
    });
    let start = s.unit_view(body).pos;
    s.wait_until(secs(2.0), "Nothl spirit separates from body", |srv| {
        !srv.view(dazzle).pos.within(start, Fixed::from_int(200))
    });
    s.hero(dazzle).control(body, ControlKind::Root, secs(4.0));
    assert!(s.unit_view(body).has_status(StatusFlags::ROOTED));
    assert!(!s.view(dazzle).pos.within(start, Fixed::from_int(200)));

    let _ = s.hero(dazzle).try_cast(AbilityId::THROUGH_THE_REALM);
    s.advance(secs(0.4));
    assert!(
        s.unit_view(body)
            .pos
            .within(start, Fixed::from_ratio(1, 100))
    );
}

#[test]
fn press_the_attack_keeps_each_overlapping_casts_movement_bonus() {
    let (mut s, [lc, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(8150, 5000)),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(9200, 5000)),
        ])
        .build();
    let base = s.view(axe).move_speed;
    s.hero(lc)
        .cast_on(AbilityId::PRESS_THE_ATTACK, axe)
        .until_effect(axe, EffectId::PRESS_THE_ATTACK);
    let single = s.view(axe).move_speed;
    assert!(single > base);
    s.hero(lc).refresh_hero(true, false);
    s.hero(lc)
        .cast_on(AbilityId::PRESS_THE_ATTACK, axe)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.2));
    let expected = single + (single - base);
    assert!((s.view(axe).move_speed - expected).abs() <= Fixed::from_ratio(1, 100));
}

#[test]
fn scepter_press_the_attack_can_cleanse_an_ally_by_targeting_the_ground() {
    let (mut s, [lc, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(8350, 5000)),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(9200, 5000)),
        ])
        .build();
    s.hero(axe).stun(axe, secs(5.0));
    assert!(s.view(axe).is_stunned());
    s.hero(lc)
        .cast_on(AbilityId::PRESS_THE_ATTACK, Vec2::from_ints(8300, 5000))
        .until_effect(axe, EffectId::PRESS_THE_ATTACK);
    assert!(!s.view(axe).is_stunned());
}

#[test]
fn mars_dauntless_keeps_the_same_regen_when_an_allied_hero_arrives() {
    let (mut s, [mars, ally, _sven, _lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARS).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(6500, 5000)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
            SeatSpec::dire(HeroId::LION).at(Vec2::from_ints(8500, 5000)),
        ])
        .build();
    s.advance(secs(0.15));
    assert!(s.view(mars).has_effect(EffectId::MARS_DAUNTLESS));
    let without_ally = s.view(mars).hp_regen;
    s.hero(ally).at(Vec2::from_ints(7750, 5000));
    s.advance(secs(0.15));
    let with_ally = s.view(mars).hp_regen;
    assert!((with_ally - without_ally).abs() <= Fixed::from_ratio(1, 100));
}

#[test]
fn scepter_morph_echo_hex_expires_before_the_primary_hex() {
    let (mut s, [morph, lion, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_EAST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(8600, 5000)),
        ])
        .build();
    s.hero(morph)
        .cast_on(AbilityId::MORPH, lion)
        .until_effect(morph, EffectId::MORPH);
    s.hero(morph)
        .cast_on(AbilityId::HEX, lion)
        .until_effect(lion, EffectId::LION_VOODOO);
    assert_eq!(
        s.view(lion).effect_remaining(EffectId::LION_VOODOO),
        Some(secs(3.2))
    );
    s.advance(ms(160));
    assert_eq!(s.view(axe).effect_remaining(EffectId::LION_VOODOO), None);
    s.wait_for_effect(axe, EffectId::LION_VOODOO, ms(100));
    assert_eq!(
        s.view(lion).effect_remaining(EffectId::LION_VOODOO),
        Some(secs(3.0))
    );
    assert_eq!(
        s.view(axe).effect_remaining(EffectId::LION_VOODOO),
        Some(secs(1.6))
    );
}

#[test]
fn techies_shard_mad_does_no_damage_until_the_detonation_fuse_runs_out() {
    let (mut s, [tech, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES).at(ARENA_WEST).shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hero(tech)
        .cast_on(AbilityId::MUTUALLY_ASSURED_DESTRUCTION, ARENA_WEST)
        .until_cast_within(secs(1.5));
    let mark = s.checkpoint();
    s.hero(tech)
        .cast(AbilityId::FOCUSED_DETONATE)
        .until_cast_within(secs(0.5));
    // 1.5s fuse (45 ticks): zero damage at 1.466s (44 ticks), 1 blast at 1.5s (45 ticks).
    s.advance(Duration::from_nanos(44 * 1_000_000_000 / 30));
    s.events_for(tech)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION)
        .assert_none();
    s.advance(ms(34));
    assert_eq!(
        s.events_for(tech)
            .since(mark)
            .damaged(axe)
            .by_ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION)
            .count(),
        1
    );
}

#[test]
fn techies_shard_mad_stays_hidden_from_enemies_before_detonation() {
    let (mut s, [tech, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES).at(ARENA_WEST).shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    assert!(s.entity_of(axe, tech).is_some());
    let site = Vec2::from_ints(8130, 5000);
    s.hero(tech)
        .cast_on(AbilityId::MUTUALLY_ASSURED_DESTRUCTION, site)
        .until_cast_within(secs(1.5));
    s.advance(secs(2.0));
    let barrel = |seat: SeatHandle| {
        s.view_of(seat).units().any(|u| {
            u.kind == UnitKind::WardCombat
                && u.team == Team::Radiant
                && u.pos.within(site, Fixed::from_int(48))
        })
    };
    assert!(barrel(tech));
    assert!(!barrel(axe));
}

#[test]
fn io_tether_latch_stops_pulling_when_io_is_stunned() {
    let (mut s, [io, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WISP)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(9050, 5000)),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(9850, 5000)),
        ])
        .build();
    let origin = s.view(io).pos;
    s.hero(io).cast_on(AbilityId::WISP_TETHER, axe);
    s.advance(ms(68));
    assert_ne!(s.view(io).pos, origin);
    assert!(!s.view(io).pos.within(s.view(axe).pos, Fixed::from_int(500)));
    s.hero(io).stun(io, secs(2.0));
    let stunned_at = s.view(io).pos;
    s.advance(secs(0.27));
    assert!(s.view(io).is_stunned());
    assert!(s.view(io).pos.within(stunned_at, Fixed::from_ratio(1, 100)));
}

// ============================================================================
// parity_v3_s13 (8 tests)
// ============================================================================

#[test]
fn tidehunter_eats_a_leviathans_catch_fish_250_units_away() {
    let (mut s, [tide, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .learn(AbilityId::GUSH, 1),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    s.hero(tide)
        .cast_on(AbilityId::GUSH, lion)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Gush landed", |srv| {
        srv.view(lion)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::GUSH)))
    });
    s.hero(tide).stop().at(ARENA_WEST - Vec2::from_ints(150, 0));
    let hp_before = s.view(tide).max_hp;
    s.hero(lion)
        .set_pools(1, 100)
        .damage(1000, DamageKind::Pure);
    s.wait_for_death(lion, secs(1.0));
    let fish_pos = s
        .view_of(tide)
        .units()
        .find(|u| u.kind == UnitKind::WardCombat && u.team == Team::Radiant)
        .expect("Leviathan's Catch fish spawned")
        .pos;
    // Outside 275 pickup radius -> still uneaten.
    s.hero(tide).at(fish_pos - Vec2::from_ints(300, 0)).stop();
    s.advance(ms(68));
    assert_eq!(s.view(tide).max_hp, hp_before);
    // Within 275 pickup radius (250u) -> eaten for +5 max HP!
    s.hero(tide).at(fish_pos - Vec2::from_ints(250, 0)).stop();
    s.wait_until(secs(0.5), "fish eaten within 275u", |srv| {
        srv.view(tide).max_hp > hp_before
    });
    assert_eq!(s.view(tide).max_hp - hp_before, 5);
}

#[test]
fn alchemist_grants_aghanims_scepter_to_an_ally_across_the_map() {
    let (mut s, [alch, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA_WEST)
                .item("item_ultimate_scepter"),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(-3000, 0)),
        ])
        .build();
    s.hero(alch).face_toward(axe);
    s.hero(alch).use_item_on("item_ultimate_scepter", axe);
    s.wait_until(
        secs(1.0),
        "Alchemist grants Scepter blessing globally",
        |srv| srv.player(axe).has_scepter_blessing(),
    );
    assert!(s.player(axe).has_scepter_blessing());
}

#[test]
fn destroying_a_tombstone_gives_no_experience() {
    let (mut s, [und, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING)
                .at(ARENA_WEST)
                .learn(AbilityId::TOMBSTONE, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    s.hero(und)
        .cast_on(AbilityId::TOMBSTONE, ARENA_WEST + Vec2::from_ints(500, 0))
        .until_cast_within(secs(1.0));
    let stone = s.controlled_unit(und, |u| {
        u.owner == Some(SlotId(0)) && u.kind == UnitKind::WardCombat
    });
    let xp_before = s.player(sven).xp;
    s.hero(sven).attack(stone);
    s.wait_for_unit_gone(stone, secs(20.0));
    assert_eq!(s.player(sven).xp - xp_before, 0);
}

#[test]
fn tombstone_zombies_die_with_their_target() {
    let (mut s, [und, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING)
                .at(ARENA_WEST)
                .learn(AbilityId::TOMBSTONE, 1),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hero(und)
        .cast_on(AbilityId::TOMBSTONE, ARENA_WEST + Vec2::from_ints(400, 0))
        .until_cast_within(secs(1.0));
    s.wait_until(secs(2.0), "zombie spawns at Lion", |srv| {
        srv.view_of(und)
            .units()
            .any(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::Summon)
    });
    s.hero(lion)
        .set_pools(1, 100)
        .damage(1000, DamageKind::Pure);
    s.wait_for_death(lion, secs(1.0));
    s.advance(secs(0.15));
    assert_eq!(
        s.view_of(und)
            .units()
            .filter(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::Summon)
            .count(),
        0
    );
}

#[test]
fn a_tango_off_a_sprout_tree_lasts_the_ordinary_16_seconds() {
    let (mut s, [np, _lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FURION)
                .at(ARENA_WEST)
                .learn(AbilityId::SPROUT, 1)
                .item(ItemId::TANGO),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.hero(np)
        .cast_on(AbilityId::SPROUT, ARENA_WEST + Vec2::from_ints(300, 0))
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Sprout planted trees", |srv| {
        !srv.view_of(np).planted_trees.is_empty()
    });
    let tree = *s
        .view_of(np)
        .planted_trees
        .iter()
        .min_by_key(|t| t.distance_squared(ARENA_WEST))
        .unwrap();
    s.hero(np)
        .use_item_on(ItemId::TANGO, tree)
        .until_cast_within(secs(2.0));
    let dur = s
        .view(np)
        .effects
        .iter()
        .find(|e| e.inflictor == Some(Inflictor::Item(ItemId::TANGO)))
        .and_then(|e| e.ticks_total);
    assert_eq!(dur, Some(16 * rules::TICKS_PER_SECOND));
}

#[test]
fn every_liquid_frost_instance_deals_its_full_damage() {
    let (mut s, [jak, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::JAKIRO)
                .at(ARENA_WEST)
                .learn(AbilityId::LIQUID_FIRE, 1),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    assert_eq!(s.view(jak).ability_level(AbilityId::LIQUID_ICE), Some(1));
    s.hero(jak).toggle_auto(AbilityId::LIQUID_ICE);
    let mark = s.checkpoint();
    s.hero(jak).attack(lion).until_hit_within(secs(3.0));
    s.hero(jak).stop();
    s.advance(secs(6.0));
    let frost = s
        .events_for(jak)
        .since(mark)
        .damaged(lion)
        .by_ability(AbilityId::LIQUID_ICE)
        .amounts();
    assert!(frost.len() >= 10, "Liquid Frost ticks 10+ times: {frost:?}");
    assert!(
        frost.iter().all(|&a| a == frost[0]),
        "all instances deal full damage: {frost:?}"
    );
}

#[test]
fn macropyre_leaves_trees_on_its_line_standing() {
    let (mut s, [jak, _lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::JAKIRO)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::MACROPYRE, 1),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    let tree_at = ARENA_WEST + Vec2::from_ints(400, 0);
    s.plant_tree(jak, tree_at);
    let felled_before = s.view_of(jak).felled_trees.len();
    s.hero(jak)
        .cast_on(AbilityId::MACROPYRE, ARENA_WEST + Vec2::from_ints(800, 0))
        .until_cast_within(secs(1.0));
    s.advance(secs(1.0));
    assert_eq!(s.view_of(jak).planted_trees.len(), 1);
    assert_eq!(s.view_of(jak).felled_trees.len(), felled_before);
}

#[test]
fn raptors_turn_invisible_with_a_shadow_bladed_beastmaster() {
    let (mut s, [bm, lion]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::BEASTMASTER)
                .at(ARENA_WEST)
                .learn(AbilityId::SUMMON_RAPTOR, 1)
                .item(ItemId::SHADOW_BLADE),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(-500, 0)),
        ])
        .build();
    s.hero(bm)
        .cast(AbilityId::SUMMON_RAPTOR)
        .until_cast_within(secs(1.0));
    s.advance(secs(2.0));
    let count = |srv: &TestServer| {
        srv.view_of(lion)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
            .count()
    };
    assert!(count(&s) > 0, "Lion sees raptors before Shadow Blade");
    s.hero(bm)
        .use_item(ItemId::SHADOW_BLADE)
        .until_cast_within(secs(1.0));
    s.advance(secs(3.0));
    assert!(s.entity_of(lion, bm).is_none());
    assert_eq!(count(&s), 0);
}

// ============================================================================
// parity_v3_s14 (12 tests)
// ============================================================================

#[test]
fn cinder_dash_pulls_target_and_fire_brewling_along_the_aimed_vector() {
    let (mut s, [brew, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BREWMASTER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PRIMAL_SPLIT, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hero(brew)
        .cast(AbilityId::PRIMAL_SPLIT)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(1.5), "Fire Brewling spawned", |srv| {
        srv.try_controlled_unit(brew, |u| {
            u.owner == Some(SlotId(0)) && u.abilities.iter().any(|a| a.id == AbilityId::CINDER_DASH)
        })
        .is_some()
    });
    let fire = s.controlled_with_ability(brew, AbilityId::CINDER_DASH);
    // Open flat arena spot (clear northwards 400u for both fire and axe).
    let start = ARENA_WEST;
    let offset = Vec2::from_ints(120, 0);
    let pull = Vec2::from_ints(0, 400);
    s.unit(fire).at(start);
    s.hero(axe).at(start + offset);
    let fire_start = s.unit_view(fire).pos;
    let axe_start = s.view(axe).pos;
    let axe_id = s.entity_of(brew, axe).unwrap();
    let slot = s
        .unit_view(fire)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::CINDER_DASH)
        .unwrap() as u8;
    let mark = s.checkpoint();
    s.unit(fire).order(Order::Cast {
        slot: bota_proto::AbilitySlot(slot),
        target: Target::VectorUnit {
            unit: axe_id,
            end: axe_start + Vec2::from_ints(0, 600),
        },
    });
    s.wait_until(secs(1.0), "Cinder Dash committed", |srv| {
        srv.events_for(brew)
            .since(mark)
            .casts()
            .ability(AbilityId::CINDER_DASH)
            .any()
    });
    // pull_duration = 0.5s.
    s.advance(secs(0.5));
    let eps = Fixed::from_ratio(1, 100);
    let near = |a: Vec2, b: Vec2| (a.x - b.x).abs() < eps && (a.y - b.y).abs() < eps;
    assert!(
        near(s.view(axe).pos, axe_start + pull),
        "axe={:?} vs {:?}",
        s.view(axe).pos,
        axe_start + pull
    );
    assert!(
        near(s.unit_view(fire).pos, fire_start + pull),
        "fire={:?} vs {:?}",
        s.unit_view(fire).pos,
        fire_start + pull
    );
}

#[test]
fn enemy_largo_ability_bar_during_amphibian_rhapsody_matches_live_and_team_replay() {
    let (mut s, [axe, largo]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LARGO)
                .at(ARENA_EAST)
                .level(12)
                .max_abilities(),
        ])
        .build();
    s.hero(largo)
        .cast(AbilityId::AMPHIBIAN_RHAPSODY)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.3));
    assert!(
        s.view_of(largo)
            .hero_ability_bar(HeroId::LARGO)
            .unwrap()
            .contains(&AbilityId::LARGO_SONG_FIGHT_SONG)
    );
    assert!(s.view_of(axe).hero_ability_bar(HeroId::LARGO).is_some());
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.hero_ability_bar(HeroId::LARGO));
}

#[test]
fn largo_in_amphibian_rhapsody_reads_the_same_live_and_in_both_team_replays_on_every_tick() {
    let (mut s, [_axe, largo]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LARGO)
                .at(ARENA_EAST)
                .level(12)
                .max_abilities(),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(largo).cast(AbilityId::AMPHIBIAN_RHAPSODY);
    s.advance(secs(1.6));
    s.assert_all_replay_parity_since(mark);
}

fn fire_brewling_attack_speed(brawler: u8) -> i32 {
    let mut brew_spec = SeatSpec::radiant(HeroId::BREWMASTER)
        .at(ARENA_WEST)
        .level(12)
        .learn(AbilityId::PRIMAL_SPLIT, 1);
    if brawler > 0 {
        brew_spec = brew_spec.learn(AbilityId::DRUNKEN_BRAWLER, brawler);
    }
    let (mut s, [brew, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([brew_spec, SeatSpec::dire(HeroId::AXE).at(ARENA_EAST)])
        .build();
    s.hero(brew)
        .cast(AbilityId::PRIMAL_SPLIT)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(1.5), "Fire Brewling", |srv| {
        srv.try_controlled_unit(brew, |u| {
            u.owner == Some(SlotId(0)) && u.abilities.iter().any(|a| a.id == AbilityId::CINDER_DASH)
        })
        .is_some()
    });
    let fire = s.controlled_with_ability(brew, AbilityId::CINDER_DASH);
    s.unit_view(fire).attack_speed
}

#[test]
fn fire_brewling_gains_brewmasters_fire_stance_attack_speed() {
    let without = fire_brewling_attack_speed(0);
    let with = fire_brewling_attack_speed(4);
    assert_eq!(with - without, 40);
}

#[test]
fn earth_element_resists_eighty_percent_of_thunder_clap_slow() {
    let (mut s, [b1, b2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BREWMASTER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PRIMAL_SPLIT, 1),
            SeatSpec::dire(HeroId::BREWMASTER)
                .at(ARENA_EAST)
                .level(12)
                .learn(AbilityId::THUNDER_CLAP, 4),
        ])
        .build();
    s.hero(b1)
        .cast(AbilityId::PRIMAL_SPLIT)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(1.5), "Earth Brewling", |srv| {
        srv.try_controlled_unit(b1, |u| {
            u.owner == Some(SlotId(0))
                && u.abilities.iter().any(|a| a.id == AbilityId::EARTH_ELEMENT)
        })
        .is_some()
    });
    let earth = s.controlled_with_ability(b1, AbilityId::EARTH_ELEMENT);
    let base = s.unit_view(earth).move_speed;
    let at = s.unit_view(earth).pos;
    s.hero(b2).at(at + Vec2::from_ints(150, 0));
    s.hero(b2).cast(AbilityId::THUNDER_CLAP);
    s.wait_for_unit_effect(earth, EffectId::THUNDER_CLAP, secs(1.0));
    let expected = base * Fixed::from_ratio(90, 100);
    assert!((s.unit_view(earth).move_speed - expected).abs() < Fixed::from_ratio(1, 100));
}

#[test]
fn liquid_courage_alternates_faster_and_slower_after_four_hundred_damage() {
    let (mut s, [brew, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BREWMASTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_EAST)
                .level(12)
                .item("item_dagon_5"),
        ])
        .build();
    assert_eq!(s.view(brew).move_speed, Fixed::from_int(310));
    s.hero(axe)
        .use_item_on("item_dagon_5", brew)
        .until_effect(brew, EffectId::LIQUID_COURAGE);
    assert!(
        (s.view(brew).move_speed - Fixed::from_int(403)).abs() < Fixed::from_ratio(1, 100),
        "Liquid Courage starts fast (403 MS), got {:?}",
        s.view(brew).move_speed
    );
    s.advance(ms(900));
    assert!(
        (s.view(brew).move_speed - Fixed::from_int(403)).abs() < Fixed::from_ratio(1, 100),
        "Liquid Courage stays fast near end of first second"
    );
    s.wait_until(
        ms(200),
        "Liquid Courage toggles to slow phase (279 MS)",
        |srv| (srv.view(brew).move_speed - Fixed::from_int(279)).abs() < Fixed::from_ratio(1, 100),
    );
    s.advance(ms(900));
    assert!(
        (s.view(brew).move_speed - Fixed::from_int(279)).abs() < Fixed::from_ratio(1, 100),
        "Liquid Courage stays slow near end of second second"
    );
    s.wait_until(
        ms(200),
        "Liquid Courage toggles back to fast phase (403 MS)",
        |srv| (srv.view(brew).move_speed - Fixed::from_int(403)).abs() < Fixed::from_ratio(1, 100),
    );
}

#[test]
fn catchy_lick_on_a_rune_refunds_its_mana() {
    let spot = DOTA_RUNE_SPOTS[0].at;
    let (mut s, [largo, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(spot + Vec2::from_ints(350, 0))
                .level(4)
                .learn(AbilityId::CATCHY_LICK, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.spawn_rune(RuneKind::Haste, spot);
    let rune = s.view_of(largo).rune_of_kind(RuneKind::Haste).unwrap().id;
    s.hero(largo).refresh();
    let before = s.view(largo).mana;
    assert_eq!(before, s.view(largo).max_mana);
    let mark = s.checkpoint();
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, rune)
        .until_cast_within(secs(1.0));
    let cast_t = s
        .events_for(largo)
        .since(mark)
        .casts()
        .ability(AbilityId::CATCHY_LICK)
        .first_time()
        .unwrap();
    s.advance(secs(0.5));
    let elapsed = s.game_time() - cast_t;
    assert_eq!(
        s.view(largo)
            .ability_cooldown_remaining(AbilityId::CATCHY_LICK),
        secs(15.0) - elapsed
    );
    assert_eq!(s.view(largo).mana, before);
}

#[test]
fn objurgation_barriers_stack_instead_of_replacing() {
    let (mut s, [od, _axe]) = TestServer::builder()
        .arena_defaults()
        .wtf(true)
        .seats([
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hero(od)
        .cast(AbilityId::OBJURGATION)
        .until_cast_within(secs(0.5));
    s.advance(secs(0.15));
    s.hero(od)
        .cast(AbilityId::OBJURGATION)
        .until_cast_within(secs(0.5));
    s.advance(secs(0.15));
    let barrier = (300 + s.view(od).max_mana * 12 / 100) as u16;
    let mark = s.checkpoint();
    s.hero(od).damage(barrier + 1, DamageKind::Pure);
    s.hero(od).damage(barrier, DamageKind::Pure);
    assert_eq!(
        s.events_for(od).since(mark).damaged(od).amounts(),
        vec![0, 1]
    );
}

#[test]
fn objurgation_scepter_trigger_refreshes_on_death() {
    let (mut s, [od, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .item("item_ultimate_scepter"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hero(od).set_pools(30, 100);
    let first = s.view(od).hp;
    s.hero(od).damage(1000, DamageKind::Pure);
    s.advance(ms(68));
    assert!(s.try_view(od).is_some_and(|u| u.hp >= first));

    s.hero(od).suicide();
    s.wait_for_death(od, secs(1.0));
    s.hero(od).respawn();
    s.wait_for_respawn(od, secs(1.0));
    s.hero(od).at(ARENA_WEST).set_pools(30, 100);
    let second = s.view(od).hp;
    s.hero(od).damage(1000, DamageKind::Pure);
    s.advance(ms(68));
    assert!(s.try_view(od).is_some_and(|u| u.hp >= second));
}

#[test]
fn demon_zeal_reaches_a_conjure_image_made_after_the_cast() {
    let (mut s, [tb, _axe]) = TestServer::builder()
        .arena_defaults()
        .wtf(true)
        .at_game_time(905)
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .gold(2000),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hero(tb).buy("item_aghanims_shard");
    s.advance(ms(68));
    s.hero(tb)
        .cast(AbilityId::DEMON_ZEAL)
        .until_effect(tb, EffectId::DEMON_ZEAL);
    s.hero(tb)
        .cast(AbilityId::CONJURE_IMAGE)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.5));
    let main_id = s.view(tb).id;
    let img = s.controlled_unit(tb, |u| {
        u.id != main_id
            && u.hero == Some(HeroId::TERRORBLADE)
            && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
    });
    assert!(s.unit_view(img).has_effect(EffectId::DEMON_ZEAL));
}

#[test]
fn enemy_terrorblade_seat_hero_handle_with_a_conjure_image_matches_live_and_team_replay() {
    let (mut s, [axe, tb]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::TERRORBLADE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(12)
                .max_abilities(),
        ])
        .build();
    s.hero(tb).face_toward(axe);
    s.hero(tb)
        .cast(AbilityId::CONJURE_IMAGE)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.3));
    assert_eq!(s.view_of(axe).units_of_hero(HeroId::TERRORBLADE).count(), 2);
    assert!(s.view_of(axe).seat_player(tb).unwrap().unit.is_none());
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        v.seat_player(tb).unwrap().unit.is_some()
    });
}

// ============================================================================
// parity_v3_s15 (10 tests)
// ============================================================================

#[test]
fn team_replay_learns_a_felled_rooted_tree_from_a_visible_covered_cell() {
    let at = Vec2::from_ints(1600, 5376);
    let (mut s, [axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN)
                .at(at + Vec2::from_ints(104, 0))
                .item("item_tango"),
        ])
        .build();
    s.hero(sven)
        .use_item_on("item_tango", at)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.5));
    let tree_idx = *s
        .view_of(sven)
        .felled_trees
        .first()
        .expect("Sven felled the selected tree");
    assert!(s.view_of(axe).felled_trees.contains(&tree_idx));
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.felled_trees.contains(&tree_idx));
}

#[test]
fn firesnap_cookie_leaves_the_ally_in_place_until_the_projectile_arrives() {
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
fn illusory_orb_pulses_around_its_current_position() {
    let damage_at = |distance: i32| {
        let (mut s, [puck, sven]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::PUCK)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(AbilityId::ILLUSORY_ORB, 4)
                    .talent(TalentSlot(1)),
                SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(distance, 0)),
            ])
            .build();
        let mark = s.checkpoint();
        s.hero(puck)
            .cast_on(
                AbilityId::ILLUSORY_ORB,
                ARENA_WEST + Vec2::from_ints(700, 0),
            )
            .until_cast_within(secs(1.0));
        s.advance(secs(2.2));
        s.events_for(puck)
            .since(mark)
            .damaged(sven)
            .by_ability(AbilityId::ILLUSORY_ORB)
            .amounts()
    };
    assert_eq!(damage_at(115), vec![230]);
    assert_eq!(damage_at(350), vec![230, 7]);
}

#[test]
fn starstorm_retargets_its_second_meteor_when_the_first_target_dies() {
    let (mut s, [mirana, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MIRANA)
                .at(ARENA_WEST)
                .learn(AbilityId::STARFALL, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(100, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(240, 0)),
        ])
        .build();
    s.hero(axe).set_pools(1, 100);
    let mark = s.checkpoint();
    s.hero(mirana)
        .cast(AbilityId::STARFALL)
        .until_cast_within(secs(1.0));
    s.advance(secs(2.2));
    s.events_for(mirana)
        .since(mark)
        .deaths()
        .of_seat(axe)
        .assert_any();
    assert_eq!(
        s.events_for(mirana)
            .since(mark)
            .damaged(sven)
            .by_ability(AbilityId::STARFALL)
            .count(),
        2
    );
}

#[test]
fn solar_guardian_recalls_celestial_hammer_before_takeoff() {
    let (mut s, [db, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAWNBREAKER)
                .at(ARENA_WEST)
                .learn(AbilityId::CELESTIAL_HAMMER, 1)
                .learn(AbilityId::SOLAR_GUARDIAN, 1),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-1600, 0)),
        ])
        .build();
    s.hero(db)
        .cast_on(
            AbilityId::CELESTIAL_HAMMER,
            ARENA_WEST + Vec2::from_ints(650, 0),
        )
        .until_cast_within(secs(1.0));
    assert!(
        s.view(db)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::CONVERGE)
    );
    let axe_pos = s.view(axe).pos;
    s.hero(db).cast_on(AbilityId::SOLAR_GUARDIAN, axe_pos);
    s.wait_until(secs(1.0), "Solar Guardian channeling", |srv| {
        srv.view(db)
            .channel
            .is_some_and(|c| c.ability == AbilityId::SOLAR_GUARDIAN)
    });
    s.hero(db).stop();
    assert!(s.view(db).channel.is_none());
    // Solar Guardian recalled the Celestial Hammer before takeoff, so Converge is gone.
    assert!(
        !s.view(db)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::CONVERGE)
    );
    assert!(
        s.view(db)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::CELESTIAL_HAMMER)
    );
}

fn damage_savory_shield() -> (TestServer, SeatHandle, u32) {
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_royale_with_cheese"),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .item("item_dagon"),
        ])
        .build();
    let cap = |srv: &TestServer| {
        srv.view(axe)
            .effect(EffectId::ROYALE_WITH_CHEESE_SHIELD)
            .and_then(|e| e.stacks)
            .expect("Savory Shield capacity")
    };
    s.hero(axe)
        .use_item("item_royale_with_cheese")
        .until_effect(axe, EffectId::ROYALE_WITH_CHEESE_SHIELD);
    assert_eq!(cap(&s), 500);
    let hp = s.view(axe).hp;
    s.hero(sven).use_item_on("item_dagon", axe);
    s.wait_until(secs(1.0), "barrier absorbed Dagon", |srv| cap(srv) < 500);
    assert_eq!(s.view(axe).hp, hp);
    let c = cap(&s);
    (s, axe, c)
}

#[test]
fn block_of_cheese_regenerates_one_hundred_barrier_per_second() {
    let (mut s, axe, mut before) = damage_savory_shield();
    let cap = |srv: &TestServer| {
        srv.view(axe)
            .effect(EffectId::ROYALE_WITH_CHEESE_SHIELD)
            .and_then(|e| e.stacks)
            .unwrap()
    };
    s.wait_until(secs(6.2), "Savory Shield starts recharging", |srv| {
        cap(srv) > before
    });
    before = cap(&s);
    assert!(before < 400);
    s.advance(secs(1.0));
    assert_eq!(cap(&s) - before, 100);
}

#[test]
fn block_of_cheese_waits_to_recharge_after_an_absorbed_enemy_hit() {
    let (mut s, axe, before) = damage_savory_shield();
    s.advance(secs(1.0));
    let after = s
        .view(axe)
        .effect(EffectId::ROYALE_WITH_CHEESE_SHIELD)
        .and_then(|e| e.stacks)
        .unwrap();
    assert_eq!(after, before);
}

#[test]
fn spirit_bear_return_stops_when_rod_of_atos_roots_the_bear() {
    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(950, 0))
                .item("item_rod_of_atos"),
        ])
        .build();
    s.hero(ld)
        .cast(AbilityId::SPIRIT_BEAR)
        .until_cast_within(secs(1.0));
    let bear = s.controlled_unit(ld, |u| {
        u.abilities
            .iter()
            .any(|a| a.id == AbilityId::SPIRIT_BEAR_RETURN)
    });
    let start = s.unit_view(bear).pos;
    s.hero(ld).at(ARENA_WEST + Vec2::from_ints(1100, 0));
    s.unit(bear).cast(AbilityId::SPIRIT_BEAR_RETURN);
    s.advance(secs(0.1));
    assert!(
        s.unit_view(bear)
            .channel
            .is_some_and(|c| c.ability == AbilityId::SPIRIT_BEAR_RETURN)
    );
    s.hero(axe).use_item_on("item_rod_of_atos", bear);
    s.wait_until(secs(1.0), "Atos rooted bear", |srv| {
        srv.unit_view(bear).has_status(StatusFlags::ROOTED)
    });
    assert!(s.unit_view(bear).channel.is_none());
    s.advance(secs(3.2));
    assert_eq!(s.unit_view(bear).pos, start);
}

#[test]
fn falcon_rush_echo_scales_with_bonus_attack_damage() {
    let (mut s, [kez, sky]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .learn(AbilityId::ECHO_SLASH, 1)
                .item("item_demon_edge")
                .item("item_demon_edge")
                .item("item_demon_edge")
                .item("item_demon_edge"),
            SeatSpec::dire(HeroId::SKYWRATH_MAGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hero(kez)
        .cast(AbilityId::SWITCH_DISCIPLINE)
        .until_cast_within(secs(0.5));
    s.hero(kez)
        .cast(AbilityId::FALCON_RUSH)
        .until_cast_within(secs(0.5));
    let mark = s.checkpoint();
    s.hero(kez).attack(sky);
    s.wait_until(secs(1.2), "Falcon Rush echo hit", |srv| {
        srv.events_for(kez)
            .since(mark)
            .damaged(sky)
            .by_ability(AbilityId::FALCON_RUSH)
            .any()
    });
    let echo = s
        .events_for(kez)
        .since(mark)
        .damaged(sky)
        .by_ability(AbilityId::FALCON_RUSH)
        .amounts()[0];
    let kez_id = s.view(kez).id;
    let sky_id = s.entity_of(kez, sky).unwrap();
    let attack = s
        .events_for(kez)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                inflictor: None,
                ..
            } if src == kez_id && target == sky_id => Some(amount),
            _ => None,
        })
        .unwrap();
    let (min_raw, max_raw) = (22 + 27 + 4 * 40, 28 + 27 + 4 * 40);
    assert_eq!(
        (s.view(kez).attack_damage_min, s.view(kez).attack_damage_max),
        (min_raw, max_raw)
    );
    let landed_report = |raw_tenths: i32| (raw_tenths * 100 + 1009) / 1010;
    let possible: Vec<i32> = (min_raw..=max_raw)
        .filter(|&r| landed_report(r * 10) == attack)
        .map(|r| landed_report(r * 3))
        .collect();
    let expected = *possible
        .first()
        .expect("weapon roll explains attack report");
    assert!(possible.iter().all(|&x| x == expected));
    assert_eq!(echo, expected);
}

#[test]
fn spit_out_burn_scales_with_mortimer_kisses_rank() {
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
