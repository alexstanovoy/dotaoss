//! Migrated black-box E2E parity suite (originally `parity_v4_s09.rs`).
//!
//! Covers Dazzle, Earth Spirit, Muerta, Ogre Magi, Omniknight, Pangolier, Warlock,
//! Shiva's Guard, Witchbane + Dormant Curio, 7.42 spell lifesteal duplicate stacking,
//! Ogre Seal Flop AoE bonus, Shadowraze Shard + Timeless, Silence vs Channel, Illusion Rune
//! disjoint, 7.42a reflected vector targeting, 7.41 diminishing restoration stacking,
//! Tormentor summon reflect, late-pick gold clamping, wire snapshot decoded-bytes cap,
//! live/replay FoW privacy, and spectator `Inbox` viewer-switch isolation.

use std::time::Duration;

use bota_client_core::{ClientSession, Inbox, Observer, SessionOptions};
use bota_core::{NeutralAbility, NeutralKind, item_by_key, rules};
use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor,
    ItemId, MAX_DECODED_BYTES, MAX_PAYLOAD_LEN, ObjectiveKind, ObjectiveSet, Order, RuneKind,
    ServerMsg, SkippedTick, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
    decode_payload, encode_frame_to_vec,
};
use bota_replay::project::TeamProjector;
use bota_testkit::{
    ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, master_key_for_neutral, ms, secs,
};

const FAR_FOG: Vec2 = Vec2::from_ints(2000, 14000);

fn fixed_dist(a: Vec2, b: Vec2) -> Fixed {
    Fixed {
        raw: bota_core::isqrt64(a.distance_squared(b)) as i32,
    }
}

// ============================================================================
// A. HEROES (Dazzle, Earth Spirit, Muerta, Ogre Magi, Omniknight, Pangolier, Warlock)
// ============================================================================

/// S09-01: Dazzle Nothl Projection preserves active physical-body stuns when projection ends.
#[test]
fn s09_01_dazzle_nothl_projection_end_preserves_body_stun() {
    let (mut s, [dazzle, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::NOTHL_PROJECTION, 1),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[dazzle, lion], secs(15.0));

    s.hero(dazzle)
        .cast_on(
            AbilityId::NOTHL_PROJECTION,
            ARENA_WEST + Vec2::from_ints(-450, 0),
        )
        .until_cast();
    s.wait_for_effect(dazzle, EffectId::NOTHL_PROJECTION_SOUL, secs(1.0));

    // Past the 1.0s minimum projection duration, stun the physical body for 6.0s.
    s.advance(secs(1.1));
    let body_id = s
        .view_of(lion)
        .units()
        .find(|u| u.team == Team::Radiant && u.has_effect(EffectId::NOTHL_PROJECTION_BODY))
        .expect("Dazzle physical body visible to Dire")
        .id;
    let body = s.unit_handle(lion, body_id);
    s.hero(lion).control(body, ControlKind::Stun, secs(6.0));
    assert!(s.unit_view(body).is_stunned());

    s.hero(dazzle)
        .cast(AbilityId::NOTHL_PROJECTION_END)
        .until_cast();
    s.wait_for_effect_end(dazzle, EffectId::NOTHL_PROJECTION_SOUL, secs(2.0));
    assert!(
        s.view(dazzle).is_stunned(),
        "Dazzle must inherit the physical body's remaining stun when Nothl Projection ends"
    );
}

/// S09-02: Non-Dazzle ally heals on Dazzle's Nothl Projection physical body persist on shared HP.
#[test]
fn s09_02_dazzle_nothl_projection_body_preserves_ally_heal() {
    let (mut s, [dazzle, omni, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::NOTHL_PROJECTION, 1),
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(7)
                .learn(AbilityId::PURIFICATION, 4),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[dazzle, omni, axe], secs(15.0));

    s.hero(dazzle).set_pools(40, 100);
    let hp_before = s.view(dazzle).hp;

    s.hero(dazzle)
        .cast_on(
            AbilityId::NOTHL_PROJECTION,
            ARENA_WEST + Vec2::from_ints(-450, 0),
        )
        .until_cast();
    s.wait_for_effect(dazzle, EffectId::NOTHL_PROJECTION_SOUL, secs(1.0));

    let body_id = s
        .view_of(omni)
        .units()
        .find(|u| u.team == Team::Radiant && u.has_effect(EffectId::NOTHL_PROJECTION_BODY))
        .expect("physical body visible to ally Omniknight")
        .id;
    let body = s.unit_handle(omni, body_id);
    s.hero(omni)
        .cast_on(AbilityId::PURIFICATION, body)
        .until_cast();
    s.advance(secs(1.0));

    let expected_hp = (hp_before + 270).min(s.view(dazzle).max_hp);
    assert!(
        s.view(dazzle).hp >= expected_hp,
        "ally L4 Purification on physical body must persist onto Dazzle's shared HP: before={hp_before}, after={}, expected>={expected_hp}",
        s.view(dazzle).hp
    );
}

/// S09-03: Nothl Projection travels at 1700 u/s rather than instant-blinking 450u.
#[test]
fn s09_03_dazzle_nothl_projection_travels_at_1700_speed_not_instant_blink() {
    let (mut s, [dazzle, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::NOTHL_PROJECTION, 1),
            SeatSpec::dire(HeroId::AXE).at(FAR_FOG),
        ])
        .build();
    s.hold_and_disarm_all(&[dazzle, axe], secs(15.0));

    let start_pos = s.view(dazzle).pos;
    let dest = ARENA_WEST + Vec2::from_ints(450, 0);
    s.hero(dazzle)
        .cast_on(AbilityId::NOTHL_PROJECTION, dest)
        .until_cast();
    s.wait_for_effect(dazzle, EffectId::NOTHL_PROJECTION_SOUL, secs(1.0));

    let dist = fixed_dist(s.view(dazzle).pos, start_pos);
    assert!(
        dist > Fixed::ZERO && dist < Fixed::from_int(120),
        "Nothl Projection must travel at 1700 u/s (~57 u/tick), not instant-blink 450u; got dist={dist:?}"
    );
    s.advance(secs(0.35));
    assert_eq!(s.view(dazzle).pos, dest);
}

/// S09-04: Earth Spirit L25 self-Magnetize aura applies remaining duration and Stone Remnants refresh it.
#[test]
fn s09_04_earth_spirit_self_magnetize_duration_and_stone_refresh() {
    let (mut s, [es, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EARTH_SPIRIT)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::MAGNETIZE, 3)
                .talent(TalentSlot(7)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[es, axe], secs(20.0));

    s.hero(es).cast(AbilityId::MAGNETIZE).until_cast();
    s.wait_for_effect(es, EffectId::EARTH_SPIRIT_MAGNETIZE_SELF, secs(1.0));
    let initial_self = s
        .view(es)
        .effect_remaining(EffectId::EARTH_SPIRIT_MAGNETIZE_SELF)
        .expect("initial self-Magnetize duration");
    assert_duration_approx(
        initial_self,
        secs(6.0),
        ms(200),
        "self-Magnetize initial 6s",
    );

    s.advance(secs(4.0));
    let self_left = s
        .view(es)
        .effect_remaining(EffectId::EARTH_SPIRIT_MAGNETIZE_SELF)
        .expect("self-Magnetize still active at 4s");
    let enemy_left = s
        .view(axe)
        .effect_remaining(EffectId::EARTH_SPIRIT_MAGNETIZE)
        .expect("enemy Magnetize active at 4s");
    assert!(
        enemy_left <= self_left + ms(100),
        "self-Magnetize aura must apply remaining duration (~{self_left:?}), not reset enemy to 6s (got {enemy_left:?})"
    );

    let es_pos = s.view(es).pos;
    s.hero(es)
        .cast_on(AbilityId::STONE_CALLER, es_pos + Vec2::from_ints(50, 0))
        .until_cast();
    s.advance(secs(0.5));
    let after_stone = s
        .view(es)
        .effect_remaining(EffectId::EARTH_SPIRIT_MAGNETIZE_SELF)
        .unwrap_or(Duration::ZERO);
    assert!(
        after_stone > self_left && after_stone >= secs(5.3),
        "Stone Remnant near self-Magnetized ES must refresh to ~6s: before={self_left:?}, after={after_stone:?}"
    );
}

/// S09-05: Earth Spirit Rolling Boulder stuns enemy creeps it rolls through.
#[test]
fn s09_05_earth_spirit_rolling_boulder_stuns_enemy_creeps() {
    let (mut s, [es, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EARTH_SPIRIT)
                .at(ARENA_WEST)
                .learn(AbilityId::ROLLING_BOULDER, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[es, axe], secs(15.0));

    let creep = s.spawn_wave_creep_at(es, true, ARENA_WEST + Vec2::from_ints(300, 0));
    s.hero(es).control(creep, ControlKind::Root, secs(10.0));
    let creep_pos = s.unit_view(creep).pos;

    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(AbilityId::ROLLING_BOULDER, creep_pos)
        .until_cast();
    s.wait_until(secs(2.0), "Rolling Boulder stuns enemy creep", |s| {
        s.try_unit_view(creep).is_some_and(|u| u.is_stunned())
    });
    assert!(
        s.events_for(es)
            .since(mark)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(AbilityId::ROLLING_BOULDER))
            .any(),
        "Rolling Boulder must hit the enemy creep"
    );
}

/// S09-06: Earth Spirit Rolling Boulder cooldown begins on roll completion, not cast start.
#[test]
fn s09_06_earth_spirit_rolling_boulder_cooldown_starts_on_roll_completion() {
    let (mut s, [es, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EARTH_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ROLLING_BOULDER, 4),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[es, axe], secs(15.0));

    s.hero(es)
        .cast_on(
            AbilityId::ROLLING_BOULDER,
            ARENA_WEST + Vec2::from_ints(750, 0),
        )
        .until_cast();
    s.wait_for_effect(es, EffectId::ROLLING_BOULDER_CASTER, secs(2.0));
    s.wait_for_effect_end(es, EffectId::ROLLING_BOULDER_CASTER, secs(3.0));

    let cd = s
        .view(es)
        .ability_cooldown_remaining(AbilityId::ROLLING_BOULDER);
    assert_duration_approx(
        cd,
        secs(4.0),
        ms(100),
        "L4 Rolling Boulder 4.0s cooldown must start when the roll completes",
    );
}

/// S09-07: Earth Spirit Enchant Remnant (Petrify) reveals invisible enemy units without True Sight.
#[test]
fn s09_07_earth_spirit_enchant_remnant_reveals_invisibility() {
    let (mut s, [es, axe]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::EARTH_SPIRIT)
                .at(ARENA_WEST)
                .scepter()
                .item("item_ward_sentry"),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item("item_invis_sword"),
        ])
        .build();
    s.hold_and_disarm_all(&[es, axe], secs(15.0));

    s.hero(es)
        .use_item_on("item_ward_sentry", ARENA_WEST + Vec2::from_ints(60, 0))
        .until_cast();
    s.hero(axe).use_item("item_invis_sword").until_cast();
    s.wait_for_status(axe, StatusFlags::INVISIBLE, secs(1.0));

    s.hero(es).cast_on(AbilityId::PETRIFY, axe).until_cast();
    s.wait_for_effect(axe, EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY, secs(1.0));

    let ward_id = s
        .view_of(es)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardSentry)
        .expect("Sentry Ward present")
        .id;
    let ward = s.unit_handle(es, ward_id);
    s.hero(es).destroy(ward);

    // Advance past Sentry Ward's 0.5s True Sight linger, within Petrify's 3.0s duration.
    s.advance(secs(1.0));
    assert!(
        s.view(axe)
            .has_effect(EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY)
    );
    assert!(
        s.entity_of(es, axe).is_some(),
        "Enchant Remnant must keep invisible target revealed without True Sight"
    );
}

/// S09-08: Ethereal attacking requires Pierce the Veil learned and works while Muerta is ethereal.
#[test]
fn s09_08_muerta_ethereal_attack_requires_pierce_the_veil_and_works_while_ethereal() {
    let (mut s, [muerta, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MUERTA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item("item_ghost"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(20.0));
    s.hero(muerta).hold();

    // Level 1 Muerta (Pierce the Veil unlearned) cannot attack ethereal Axe.
    s.hero(axe).use_item("item_ghost").until_cast();
    s.wait_for_effect(axe, EffectId::GHOST_FORM, secs(1.0));
    let mark = s.checkpoint();
    let axe_id = s.entity_of(muerta, axe).unwrap();
    let _ = s.hero(muerta).try_order(Order::Attack {
        target: Target::Unit(axe_id),
    });
    s.advance(secs(2.0));
    assert_eq!(
        s.events_for(muerta)
            .since(mark)
            .damaged(axe)
            .by_attack()
            .count(),
        0,
        "L1 Muerta without Pierce the Veil must not attack ethereal targets"
    );

    // Level 6 Muerta (Pierce the Veil learned) can attack with magical damage while herself ethereal.
    s.wait_for_effect_end(axe, EffectId::GHOST_FORM, secs(4.0));
    s.hero(muerta)
        .level(6)
        .learn(AbilityId::PIERCE_THE_VEIL, 1)
        .item("item_ghost");
    s.hero(muerta).use_item("item_ghost").until_cast();
    s.wait_for_effect(muerta, EffectId::GHOST_FORM, secs(1.0));
    let mark2 = s.checkpoint();
    let axe_id = s.entity_of(muerta, axe).unwrap();
    let _ = s.hero(muerta).try_order(Order::Attack {
        target: Target::Unit(axe_id),
    });
    s.wait_until(secs(2.0), "ethereal Muerta lands magical attack", |s| {
        s.events_for(muerta)
            .since(mark2)
            .damaged(axe)
            .kind(DamageKind::Magical)
            .any()
    });
}

/// S09-09: Muerta's physical lifesteal converts to spell lifesteal during Pierce the Veil.
#[test]
fn s09_09_muerta_pierce_the_veil_converts_physical_lifesteal_to_spell_lifesteal() {
    let (mut s, [muerta, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MUERTA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PIERCE_THE_VEIL, 1)
                .item("item_lifesteal"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));
    s.hero(muerta).hold().set_pools(40, 100);

    s.hero(muerta).cast(AbilityId::PIERCE_THE_VEIL).until_cast();
    s.wait_for_effect(muerta, EffectId::PIERCE_THE_VEIL, secs(1.0));

    let hp_before = s.view(muerta).hp;
    let mark = s.checkpoint();
    s.hero(muerta).attack(axe).until_hit();
    let hp_gain = s.view(muerta).hp - hp_before;
    let dmg = s
        .events_for(muerta)
        .since(mark)
        .damaged(axe)
        .kind(DamageKind::Magical)
        .amounts()
        .into_iter()
        .next()
        .expect("Pierce the Veil magical attack landed");
    // Morbid Mask = 18% lifesteal; passive HP regen over the single attack windup is <= 2 HP.
    let expected_ls = dmg * 18 / 100;
    assert!(
        (expected_ls..=expected_ls + 2).contains(&hp_gain),
        "Morbid Mask during Pierce the Veil must lifesteal 18% ({expected_ls} HP on {dmg} magic dmg), got {hp_gain}"
    );
}

/// S09-11: Muerta's Pierce the Veil disjoints incoming projectiles on transformation.
#[test]
fn s09_11_muerta_pierce_the_veil_disjoints_incoming_projectiles() {
    let (mut s, [muerta, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MUERTA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PIERCE_THE_VEIL, 1),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(550, 0))
                .learn(AbilityId::STORM_BOLT, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[muerta, sven], secs(15.0));

    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, muerta)
        .until_cast();
    s.wait_until(secs(1.0), "Storm Hammer projectile in flight", |s| {
        s.view_of(muerta)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::STORM_BOLT)))
    });

    let mark = s.checkpoint();
    s.hero(muerta).cast(AbilityId::PIERCE_THE_VEIL).until_cast();
    s.advance(secs(2.0));
    s.events_for(muerta)
        .since(mark)
        .damaged(muerta)
        .by(Inflictor::Ability(AbilityId::STORM_BOLT))
        .assert_none();
}

/// S09-12: Muerta's Spectral Slug knockback clamps to her attack range.
#[test]
fn s09_12_muerta_spectral_slug_knockback_clamps_to_attack_range() {
    let (mut s, [muerta, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MUERTA).at(ARENA_WEST).shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[muerta, axe], secs(15.0));

    let muerta_pos = s.view(muerta).pos;
    let atk_range = s.view(muerta).attack_range.to_int();
    s.hero(axe)
        .at(muerta_pos + Vec2::from_ints(atk_range - 20, 0))
        .hold();

    s.hero(muerta)
        .cast_on(AbilityId::SPECTRAL_SLUG, axe)
        .until_cast();
    s.wait_for_effect(axe, EffectId::SPECTRAL_SLUG_ETHEREAL, secs(2.0));
    s.advance(secs(0.35));

    let dist = fixed_dist(s.view(axe).pos, muerta_pos);
    let edge_dist = dist - (s.view(muerta).bound + s.view(axe).bound);
    assert!(
        edge_dist <= Fixed::from_int(atk_range) && edge_dist >= Fixed::from_int(atk_range - 15),
        "Spectral Slug must clamp knockback to Muerta's attack range ({atk_range}), ended at {edge_dist:?}"
    );
}

/// S09-13: Ogre Magi Bloodlust rejects invulnerable Cycloned allied heroes.
#[test]
fn s09_13_ogre_magi_bloodlust_rejects_invulnerable_hero() {
    let (mut s, [ogre, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OGRE_MAGI)
                .at(ARENA_WEST)
                .learn(AbilityId::BLOODLUST, 1),
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .item("item_cyclone"),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(2250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ogre, axe, lion], secs(15.0));

    s.hero(axe).use_item_on("item_cyclone", axe).until_cast();
    s.wait_for_effect(axe, EffectId::CYCLONE, secs(1.0));

    let _ = s.hero(ogre).try_cast_on(AbilityId::BLOODLUST, axe);
    s.advance(secs(1.0));
    assert!(
        !s.view(axe).has_effect(EffectId::BLOODLUST),
        "Bloodlust must not target an invulnerable Cycloned hero"
    );
}

/// S09-15: Omniknight Hammer of Purity deals flat bonus pure damage + base attack damage percent.
#[test]
fn s09_15_omniknight_hammer_of_purity_flat_vs_base_damage_percent() {
    let (mut s, [omni, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::HAMMER_OF_PURITY, 4)
                .talent(TalentSlot(6)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));
    s.hero(omni).hold();

    // With zero bonus-damage items, attack_damage_min equals base_attack_damage.
    let base_dmg = s.view(omni).attack_damage_min;
    let mark = s.checkpoint();
    s.hero(omni)
        .cast_on(AbilityId::HAMMER_OF_PURITY, axe)
        .until_cast();
    s.wait_until(secs(2.0), "Hammer of Purity Pure damage lands", |s| {
        s.events_for(omni)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY))
            .kind(DamageKind::Pure)
            .any()
    });
    let actual_pure = s
        .events_for(omni)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY))
        .kind(DamageKind::Pure)
        .amounts()[0];
    // L4 KV: 85 flat + (90 + 75 L25 talent) = 165% of base attack damage.
    let expected_pure = 85 + (base_dmg * 165) / 100;
    assert_eq!(
        actual_pure, expected_pure,
        "Hammer of Purity L4 + L25 (base_dmg={base_dmg}) expected {expected_pure} Pure, got {actual_pure}"
    );
}

/// S09-16: Pangolier Shield Crash barrier is a flat 240 at rank 4 regardless of hero count hit.
#[test]
fn s09_16_pangolier_shield_crash_barrier_does_not_multiply_by_heroes_hit() {
    let (mut s, [pango, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SHIELD_CRASH, 4)
                .facing(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(225, 0)),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(225, 60)),
        ])
        .build();
    s.hold_and_disarm_all(&[pango, axe, lion], secs(15.0));

    s.hero(pango).cast(AbilityId::SHIELD_CRASH).until_cast();
    s.wait_for_effect(pango, EffectId::SHIELD_CRASH_BUFF, secs(2.0));
    let barrier = s
        .view(pango)
        .barriers
        .iter()
        .find(|b| b.effect == Some(EffectId::SHIELD_CRASH_BUFF))
        .expect("Shield Crash barrier present")
        .maximum;
    assert_eq!(
        barrier, 240,
        "L4 Shield Crash hitting 2 enemy heroes must grant flat 240 barrier, got {barrier}"
    );
}

/// S09-17: Pangolier is disarmed while Rolling Thunder (Gyroshell) is active.
#[test]
fn s09_17_pangolier_rolling_thunder_disarms_caster() {
    let (mut s, [pango, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::GYROSHELL, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));
    s.hero(pango).hold();

    s.hero(pango).cast(AbilityId::GYROSHELL).until_cast();
    s.wait_for_effect(pango, EffectId::GYROSHELL, secs(2.0));
    assert!(
        s.view(pango).is_disarmed(),
        "Pangolier must be disarmed during Rolling Thunder"
    );
}

/// S09-20: Warlock Minor Imp explodes when killed by enemy lane creeps (non-hero kill).
#[test]
fn s09_20_warlock_minor_imp_explodes_when_killed_by_creeps() {
    let (mut s, [warlock, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WARLOCK)
                .at(ARENA_WEST)
                .learn(AbilityId::FATAL_BONDS, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[warlock, axe], secs(20.0));

    let victim = s.spawn_demo_melee_creep(axe, Team::Dire, ARENA_WEST + Vec2::from_ints(180, 0));
    let killer = s.spawn_demo_melee_creep(axe, Team::Dire, ARENA_WEST + Vec2::from_ints(210, 0));
    s.hero(warlock)
        .control(victim, ControlKind::Root, secs(20.0));
    s.hero(warlock)
        .control(killer, ControlKind::Root, secs(20.0));

    // Bond and destroy `victim` so a Radiant Minor Imp spawns right beside Dire Axe & `killer`.
    let victim_for_warlock = s.unit_handle(
        warlock,
        s.view_of(warlock)
            .units()
            .find(|u| {
                u.team == Team::Dire
                    && u.pos
                        .within(ARENA_WEST + Vec2::from_ints(180, 0), Fixed::from_int(30))
            })
            .expect("victim creep visible to Warlock")
            .id,
    );
    s.hero(warlock)
        .cast_on(AbilityId::FATAL_BONDS, victim_for_warlock)
        .until_cast();
    s.wait_for_unit_effect(victim_for_warlock, EffectId::FATAL_BONDS, secs(1.0));
    s.hero(warlock).destroy(victim_for_warlock);
    s.wait_until(secs(1.0), "Minor Imp spawns from Fatal Bonds kill", |s| {
        s.view_of(warlock)
            .units()
            .any(|u| u.team == Team::Radiant && u.has_effect(EffectId::WARLOCK_IMP_SPEED))
    });

    let imp_for_warlock = s.unit_handle(
        warlock,
        s.view_of(warlock)
            .units()
            .find(|u| u.team == Team::Radiant && u.has_effect(EffectId::WARLOCK_IMP_SPEED))
            .unwrap()
            .id,
    );
    let imp_for_axe = s.unit_handle(
        axe,
        s.view_of(axe)
            .units()
            .find(|u| u.team == Team::Radiant && u.has_effect(EffectId::WARLOCK_IMP_SPEED))
            .expect("Minor Imp visible to Dire")
            .id,
    );
    // Root the Imp so it doesn't run off, chip it to low HP, and let the Dire creep deliver the killing blow.
    s.hero(axe)
        .control(imp_for_axe, ControlKind::Root, secs(10.0));
    let imp_pos = s.unit_view(imp_for_axe).pos;
    s.unit(killer).at(imp_pos + Vec2::from_ints(60, 0)).hold();
    if s.unit_view(imp_for_axe).hp > 25 {
        let chip = (s.unit_view(imp_for_axe).hp - 15) as u16;
        s.hero(axe).damage_on(imp_for_axe, chip, DamageKind::Pure);
    }

    let mark = s.checkpoint();
    s.unit(killer).attack(imp_for_axe);
    s.wait_for_unit_gone(imp_for_warlock, secs(3.0));
    s.advance(ms(150));
    s.events_for(warlock)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::ELDRITCH_SUMMONING))
        .assert_any();
}

// ============================================================================
// B. ITEMS & NEUTRALS
// ============================================================================

/// S09-21: Shiva's Guard Arctic Blast flying vision (800 radius) follows the caster after Blink.
#[test]
fn s09_21_shivas_guard_arctic_blast_vision_follows_caster() {
    let low_start = Vec2::from_ints(7906, 9400);
    let low_near = Vec2::from_ints(7906, 10338);
    let high_target = Vec2::from_ints(8192, 10624);
    let (mut s, [axe, lion]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(low_start)
                .facing(low_near)
                .item("item_shivas_guard")
                .item("item_blink"),
            SeatSpec::dire(HeroId::LION).at(high_target),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, lion], secs(15.0));
    s.time_of_day(true);
    s.advance(ms(150));
    assert!(
        s.entity_of(axe, lion).is_none(),
        "Lion on high ground must start in fog"
    );

    s.hero(axe).use_item("item_shivas_guard").until_cast();
    s.hero(axe).use_item_on("item_blink", low_near).until_cast();
    s.advance(ms(200));
    assert!(
        s.entity_of(axe, lion).is_some(),
        "Arctic Blast flying vision must follow caster after Blink and reveal Lion uphill"
    );
}

/// S09-22: Witchbane (`item_heavy_blade`) + Dormant Curio (+30% potency) deals 5.2% max mana damage.
#[test]
fn s09_22_witchbane_dormant_curio_preserves_5_2_percent_max_mana_damage() {
    let witchbane = item_by_key("item_heavy_blade").expect("item_heavy_blade");
    let seed = 1u64;
    let key = master_key_for_neutral(0, HeroId::AXE, seed, 4, witchbane, None, true);
    let (mut s, [axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item("item_energy_booster")
                .item("item_energy_booster")
                .item("item_energy_booster")
                .item("item_energy_booster")
                .item("item_energy_booster")
                .item("item_energy_booster"),
        ])
        .build();
    s.hold_and_disarm_all(&[lion], secs(30.0));
    s.hero(axe).hold();
    s.hero(axe).craft_neutral_item(4, witchbane, None, true);
    s.advance(ms(100));

    let max_mana = s.view(lion).max_mana;
    let magic_resist = s.view(lion).magic_resist;
    assert!(max_mana >= 1800, "Lion max_mana={max_mana}");

    let mark = s.checkpoint();
    s.hero(axe).attack(lion).until_hit();
    let actual = s
        .events_for(axe)
        .since(mark)
        .damaged(lion)
        .by(Inflictor::Item(witchbane))
        .amounts()
        .into_iter()
        .next()
        .expect("Witchbane Subjugate proc damaged Lion");
    let mr = f64::from(magic_resist.raw) / f64::from(Fixed::ONE.raw);
    let expected = (f64::from(max_mana) * 0.052 * (1.0 - mr)).ceil() as i32;
    let truncated_5pct = (f64::from(max_mana) * 0.05 * (1.0 - mr)).ceil() as i32;
    assert!(expected > truncated_5pct);
    assert!(
        (expected - 1..=expected).contains(&actual),
        "Witchbane + Curio must deal 5.2% max mana ({expected} post-MR, vs 5%={truncated_5pct}), got {actual}"
    );
}

/// S09-23: Duplicate spell-lifesteal items (two Bloodstones) stack additively to 40%.
#[test]
fn s09_23_duplicate_spell_lifesteal_items_stack_additively() {
    let (mut s, [lion, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .item("item_bloodstone")
                .item("item_bloodstone")
                .item("item_dagon"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lion, axe], secs(15.0));
    s.hero(lion).set_pools(30, 100);

    let hp_before = s.view(lion).hp;
    let mark = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon", axe).until_hit();
    let hp_gain = s.view(lion).hp - hp_before;
    let dealt = s
        .events_for(lion)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];
    let expected_two = dealt * 40 / 100;
    assert!(
        (expected_two - 2..=expected_two + 3).contains(&hp_gain),
        "two Bloodstones must stack spell lifesteal to 40% ({expected_two} HP on {dealt} dealt), got {hp_gain}"
    );
}

/// S09-25: Ogre Seal `ogre_seal_flop` slam radius widens with AoE bonus (+60 Shiva's: 275 -> 335).
#[test]
fn s09_25_ogre_seal_flop_radius_widens_with_aoe_bonus() {
    let (mut s, [doom, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DOOM_BRINGER)
                .at(ARENA_WEST)
                .level(10)
                .shard()
                .learn(AbilityId::DEVOUR, 4)
                .item("item_shivas_guard"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[doom, axe], secs(20.0));

    let seal = s.spawn_demo_neutral_at(
        doom,
        NeutralKind::OgreSeal,
        ARENA_WEST + Vec2::from_ints(120, 0),
    );
    s.hero(doom).cast_on(AbilityId::DEVOUR, seal).until_cast();
    let flop_id = NeutralAbility::SealFlop.id();
    s.wait_until(secs(1.0), "Doom acquires ogre_seal_flop", |s| {
        s.view(doom).abilities.iter().any(|a| a.id == flop_id)
    });

    s.hero(doom)
        .at(ARENA_WEST)
        .face_toward(ARENA_WEST + Vec2::from_ints(1000, 0))
        .hold();
    s.hero(axe)
        .at(ARENA_WEST + Vec2::from_ints(400, 310))
        .hold();
    s.hero(doom).control(axe, ControlKind::Stun, secs(5.0));

    let mark = s.checkpoint();
    s.hero(doom).cast(flop_id).until_cast();
    s.advance(secs(3.0));
    s.events_for(doom)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(flop_id))
        .assert_any();
}

// ============================================================================
// C. CORE GAMEPLAY & INFRASTRUCTURE
// ============================================================================

/// S09-26: Shard Shadowraze with Timeless debuff amplification extends stack duration without panic.
#[test]
fn s09_26_shadowraze_shard_with_debuff_amp_does_not_panic_server() {
    let artifact = item_by_key("item_heavy_blade").expect("item_heavy_blade");
    let timeless = item_by_key("item_enhancement_timeless").expect("item_enhancement_timeless");
    let seed = 1u64;
    let key = master_key_for_neutral(
        0,
        HeroId::SHADOW_FIEND,
        seed,
        4,
        artifact,
        Some(timeless),
        false,
    );
    let (mut s, [sf, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .shard()
                .learn(AbilityId::RAZE_NEAR, 1)
                .facing(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[sf, axe], secs(30.0));
    s.hero(sf)
        .craft_neutral_item(4, artifact, Some(timeless), false);
    s.hero(sf).at(ARENA_WEST).face_toward(axe).hold();

    s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    s.wait_for_effect(axe, EffectId::SHADOWRAZE, secs(1.0));
    // Base Shadowraze stack duration is 6.0s; Timeless (+15% debuff amp -> 6.9s) extends past 6.0s.
    s.advance(secs(6.2));
    assert!(
        s.view(axe).has_effect(EffectId::SHADOWRAZE),
        "Timeless-amplified Shard Shadowraze stack must outlast base 6.0s without panicking"
    );
}

/// S09-27: Silence immediately interrupts channeled hero abilities (Black Hole).
#[test]
fn s09_27_silence_interrupts_channeled_hero_ability() {
    let (mut s, [enigma, silencer]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ENIGMA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::BLACK_HOLE, 1),
            SeatSpec::dire(HeroId::SILENCER)
                .at(ARENA_WEST + Vec2::from_ints(800, 0))
                .level(6)
                .learn(AbilityId::GLOBAL_SILENCE, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[enigma, silencer], secs(15.0));

    s.hero(enigma)
        .cast_on(AbilityId::BLACK_HOLE, ARENA_WEST + Vec2::from_ints(150, 0))
        .until_cast();
    s.wait_until(secs(1.0), "Enigma channeling Black Hole", |s| {
        s.view(enigma).channel.is_some()
    });

    s.hero(silencer)
        .cast(AbilityId::GLOBAL_SILENCE)
        .until_cast();
    s.wait_for_effect(enigma, EffectId::GLOBAL_SILENCE, secs(1.0));
    s.advance(ms(100));
    assert!(
        s.view(enigma).channel.is_none(),
        "Global Silence must interrupt channeled Black Hole"
    );
}

/// S09-29: Activating an Illusion Rune disjoints incoming disjointable projectiles.
#[test]
fn s09_29_illusion_rune_disjoints_incoming_projectiles() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_bottle"),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(550, 0))
                .learn(AbilityId::STORM_BOLT, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, sven], secs(15.0));

    s.hero(axe).demo_rune(RuneKind::Illusion);
    let rune_id = s
        .view_of(axe)
        .runes
        .first()
        .expect("Illusion Rune spawned")
        .id;
    s.hero(axe).take(rune_id);
    s.wait_until(secs(2.0), "Axe bottles Illusion Rune", |s| {
        s.view(axe)
            .items
            .iter()
            .flatten()
            .any(|it| it.rune.is_some())
    });
    s.hero(axe).at(ARENA_WEST).hold();
    s.hero(sven).at(ARENA_WEST + Vec2::from_ints(550, 0)).hold();

    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, axe)
        .until_cast();
    s.wait_until(secs(1.0), "Storm Hammer projectile in flight", |s| {
        s.view_of(axe)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::STORM_BOLT)))
    });

    let mark = s.checkpoint();
    s.hero(axe).use_item("item_bottle").until_cast();
    s.advance(secs(2.0));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::STORM_BOLT))
        .assert_none();
}

/// S09-30: Reflected vector-targeted Bane Nightmare reverses the initial cast vector (North -> South).
#[test]
fn s09_30_reflected_bane_nightmare_reverses_initial_cast_vector() {
    let bane_spot = Vec2::from_ints(8000, 8000);
    let axe_spot = Vec2::from_ints(8300, 8000);
    let (mut s, [bane, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(bane_spot)
                .level(7)
                .learn(AbilityId::NIGHTMARE, 4),
            SeatSpec::dire(HeroId::AXE)
                .at(axe_spot)
                .item("item_lotus_orb"),
        ])
        .build();
    s.hold_and_disarm_all(&[bane, axe], secs(15.0));

    s.hero(axe).use_item_on("item_lotus_orb", axe).until_cast();
    s.wait_for_effect(axe, EffectId(210), secs(1.0));

    let bane_start = s.view(bane).pos;
    let axe_pos = s.view(axe).pos;
    s.hero(bane)
        .cast_vector(AbilityId::NIGHTMARE, axe, axe_pos + Vec2::from_ints(0, 200))
        .until_cast();
    s.wait_for_effect(bane, EffectId::BANE_NIGHTMARE, secs(1.0));
    s.advance(secs(2.0));

    let delta = s.view(bane).pos - bane_start;
    assert!(
        delta.y < Fixed::from_int(-200) && delta.x.abs() < Fixed::from_int(10),
        "reflected North Nightmare must sleepwalk Bane strictly South (-Y), got delta={delta:?}"
    );
}

/// S09-31: Incoming Heal Amp (Holy Locket +15%) stacks diminishingly with Health Restoration (Sange +16%).
#[test]
fn s09_31_incoming_heal_amp_stacks_diminishingly_with_health_restoration() {
    let (mut s, [omni, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::PURIFICATION, 4)
                .item("item_holy_locket"),
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .item("item_sange"),
            SeatSpec::dire(HeroId::LION).at(FAR_FOG),
        ])
        .build();
    s.hold_and_disarm_all(&[omni, axe, lion], secs(30.0));

    // Wait for Holy Locket's passive 10s charge generation so it holds >= 1 charge.
    s.wait_until(secs(12.0), "Holy Locket gains at least 1 charge", |s| {
        s.view(omni).item("item_holy_locket").charges.unwrap_or(0) >= 1
    });
    s.hero(axe).set_pools(20, 100);
    s.hero(omni)
        .use_item_on("item_holy_locket", axe)
        .until_cast();
    s.wait_for_effect(axe, EffectId::HOLY_LOCKET_BUFF, secs(1.0));

    let mark = s.checkpoint();
    s.hero(omni)
        .cast_on(AbilityId::PURIFICATION, axe)
        .until_cast();
    s.advance(secs(1.0));
    let axe_id = s.entity_of(omni, axe).unwrap();
    let healed = s
        .events_for(omni)
        .since(mark)
        .raw()
        .iter()
        .find_map(|ev| match ev.kind {
            EventKind::Healed {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::PURIFICATION)),
                amount,
                ..
            } if target == axe_id => Some(amount),
            _ => None,
        })
        .expect("Purification healed Axe");
    // 300 * 1.10 (Locket outgoing) = 330; diminishing 1 + (1 - 0.84*0.85) = 1.286 -> 424 HP (not 440).
    assert_eq!(healed, 424);
}

/// S09-32: Tormentor Reflect instantly kills an isolated summon when no heroes are within 1200u.
#[test]
fn s09_32_tormentor_reflect_kills_isolated_summon_with_no_hero_nearby() {
    let (mut s, [lycan, axe]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Tormentor))
        .seats([
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA_WEST)
                .learn(AbilityId::SUMMON_WOLVES, 1),
            SeatSpec::dire(HeroId::AXE).at(FAR_FOG),
        ])
        .build();
    s.hold_and_disarm_all(&[lycan, axe], secs(20.0));
    s.start_game();
    s.set_game_time(15 * 60 + 5);
    s.advance(ms(200));

    let torm_pos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Tormentor)
        .expect("Tormentor spawned after 15:00")
        .pos;
    s.hero(lycan).at(torm_pos + Vec2::from_ints(-250, 0)).hold();
    let torm_id = s
        .view_of(lycan)
        .units()
        .find(|u| u.kind == UnitKind::Tormentor)
        .expect("Tormentor visible to Lycan")
        .id;
    let tormentor = s.unit_handle(lycan, torm_id);

    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();
    s.wait_until(secs(2.0), "Lycan summons a Wolf", |s| {
        s.view_of(lycan)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
    });
    let wolf = s.unit_handle(
        lycan,
        s.view_of(lycan)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
            .unwrap()
            .id,
    );

    // Move Lycan >1200u away from Tormentor so zero heroes stand inside reflect radius.
    s.hero(lycan).at(ARENA_WEST).hold();
    assert!(!s.view(lycan).pos.within(torm_pos, rules::units(1200)));

    let mark = s.checkpoint();
    s.unit(wolf).attack(tormentor);
    s.wait_until(secs(4.0), "Wolf damages Tormentor", |s| {
        s.events_for(lycan)
            .since(mark)
            .damaged_unit(torm_id)
            .by_source(wolf.id())
            .any()
    });
    s.wait_for_unit_gone(wolf, secs(1.0));
}

/// S09-33: Late-pick gold penalty exceeding STARTING_GOLD clamps to 0 without panicking on passive gold.
#[test]
fn s09_33_late_pick_gold_penalty_clamps_to_zero_without_panicking() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .starting_gold_lost(vec![(SlotId(0), 602)])
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    assert_eq!(s.player(rad).gold(), 0);
    assert_eq!(s.player(rad).current_net_worth, Some(0));
    assert_eq!(s.player(dire).gold(), rules::STARTING_GOLD);

    s.start_game();
    s.advance(secs(2.0));
    assert!(
        s.player(rad).gold() > 0,
        "seat 0 must earn passive gold cleanly from clamped 0 starting gold"
    );
}

/// S09-34: Single valid `<= MAX_PAYLOAD_LEN` Snapshot carrying `skipped_ticks` respects `MAX_DECODED_BYTES`.
#[test]
fn s09_34_snapshot_skipped_ticks_respects_max_decoded_bytes_cap() {
    let (s, [axe, _lion]) = TestServer::arena_duel_held(HeroId::AXE, HeroId::LION, 250);
    let mut view = (*s.view_of(axe)).clone();
    view.skipped_ticks.clear();
    let per_tick = 1_045_000;
    let payload_events = vec![EventKind::BoughtBack { slot: SlotId(0) }; per_tick];
    view.skipped_ticks = vec![
        SkippedTick {
            tick: view.tick.saturating_sub(2),
            events: payload_events.clone(),
        },
        SkippedTick {
            tick: view.tick.saturating_sub(1),
            events: payload_events,
        },
    ];
    let frame = encode_frame_to_vec(&ServerMsg::Snapshot { view }).expect("encode snapshot");
    let wire = &frame[4..];
    assert!(wire.len() <= MAX_PAYLOAD_LEN);
    if let Ok(ServerMsg::Snapshot { view: decoded }) = decode_payload::<ServerMsg>(wire) {
        let live_bytes: usize = decoded
            .skipped_ticks
            .iter()
            .map(|st| st.events.len() * std::mem::size_of::<EventKind>())
            .sum();
        assert!(
            live_bytes <= MAX_DECODED_BYTES,
            "decoded {live_bytes} live bytes > MAX_DECODED_BYTES ({MAX_DECODED_BYTES})"
        );
    }
}

/// S09-36: `EventKind::LevelUp` for a visible enemy hero does not leak fogged enemy illusions.
#[test]
fn s09_36_level_up_does_not_leak_fogged_enemy_illusions() {
    let (mut s, [axe, lion]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION).at(FAR_FOG).item("item_manta"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, lion], secs(15.0));

    s.hero(lion).use_item("item_manta").until_cast();
    s.wait_until(secs(1.0), "2 fogged Dire illusions exist", |s| {
        s.view_of(lion)
            .units()
            .filter(|u| u.team == Team::Dire && u.has_effect(EffectId::ILLUSION))
            .count()
            >= 2
    });
    s.hero(lion).at(ARENA_WEST + Vec2::from_ints(200, 0)).hold();
    s.advance(ms(100));
    assert_eq!(
        s.view_of(axe)
            .units()
            .filter(|u| u.team == Team::Dire && u.hero.is_some())
            .count(),
        1
    );

    let mark = s.checkpoint();
    s.hero(lion).experience(500);
    s.advance(ms(100));
    let level_ups: Vec<EntityId> = s
        .events_for(axe)
        .since(mark)
        .raw()
        .iter()
        .filter_map(|ev| match ev.kind {
            EventKind::LevelUp { unit, .. } => Some(unit),
            _ => None,
        })
        .collect();
    assert_eq!(
        level_ups.len(),
        1,
        "Radiant must receive exactly 1 LevelUp for the 1 visible enemy hero: {level_ups:?}"
    );
}

/// S09-37: Expiring/destroying fogged enemy illusions does not rotate visible enemy hero's handle.
#[test]
fn s09_37_fogged_illusion_expiry_does_not_rotate_visible_hero_handle() {
    let (mut s, [axe, lion]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION).at(FAR_FOG).item("item_manta"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, lion], secs(15.0));

    s.hero(lion).use_item("item_manta").until_cast();
    s.wait_until(secs(1.0), "2 fogged Dire illusions exist", |s| {
        s.view_of(lion)
            .units()
            .filter(|u| u.team == Team::Dire && u.has_effect(EffectId::ILLUSION))
            .count()
            >= 2
    });
    s.hero(lion).at(ARENA_WEST + Vec2::from_ints(200, 0)).hold();
    s.advance(ms(100));

    let id_before = s.entity_of(axe, lion).expect("Lion visible to Radiant");
    let fog_ills: Vec<EntityId> = s
        .view_of(lion)
        .units()
        .filter(|u| u.team == Team::Dire && u.has_effect(EffectId::ILLUSION))
        .map(|u| u.id)
        .collect();
    assert_eq!(fog_ills.len(), 2);
    for ill_id in fog_ills {
        let ill = s.unit_handle(lion, ill_id);
        s.hero(lion).destroy(ill);
    }
    s.advance(ms(150));

    let id_after = s
        .entity_of(axe, lion)
        .expect("Lion still visible to Radiant");
    assert_eq!(id_after, id_before);
}

/// S09-38: `AggroView::chasing` does not leak a fogged target's low HP on the escape tick.
#[test]
fn s09_38_aggro_chasing_does_not_leak_fogged_target_low_hp() {
    let run_escape = |dire_hp_pct: u8| -> (bool, Option<bota_proto::AggroView>) {
        let low_axe = Vec2::from_ints(7906, 10338);
        let low_lion = Vec2::from_ints(7906, 10050);
        let high_fog = Vec2::from_ints(8192, 10624);
        let (mut s, [axe, lion]) = TestServer::builder()
            .arena_defaults()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(low_axe),
                SeatSpec::dire(HeroId::LION).at(low_lion).item("item_blink"),
            ])
            .build();
        s.hero(lion).set_pools(dire_hp_pct, 100);
        s.hero(axe).attack(lion);
        s.advance(ms(100));

        s.hero(lion).face_toward(high_fog);
        s.hero(lion).use_item_on("item_blink", high_fog);
        let lion_visible = s.entity_of(axe, lion).is_some();
        let axe_id = s.view(axe).id;
        let aggro = s
            .view_of(axe)
            .aggro
            .iter()
            .find(|a| a.unit == axe_id)
            .cloned();
        (lion_visible, aggro)
    };

    let (vis_low, aggro_low) = run_escape(20);
    let (vis_high, aggro_high) = run_escape(80);
    assert!(
        !vis_low && !vis_high,
        "Lion must be in fog on the Blink tick"
    );
    assert_eq!(aggro_low, aggro_high);
    assert_ne!(aggro_low.as_ref().map(|a| a.chasing), Some(true));
}

/// S09-41: Mischief disguise hides `AggroView` in replay (`TeamProjector`) and `LevelUp` live.
#[test]
fn s09_41_mischief_disguise_hides_aggro_in_replay_and_level_up_live() {
    let mk_spot = ARENA_WEST + Vec2::from_ints(450, 0);
    let (mut s, [axe, mk]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::MONKEY_KING).at(mk_spot),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));

    // Spawn a Radiant creep right beside Monkey King to trigger aggressive stance without revealing Mischief.
    let _creep = s.spawn_wave_creep_at(axe, false, mk_spot + Vec2::from_ints(-100, 0));
    s.hero(mk).cast(AbilityId::MISCHIEF).until_cast();
    s.wait_for_effect(mk, EffectId::MISCHIEF_TRANSFORM, secs(1.0));
    s.advance(ms(150));

    let mk_rad_id = s
        .view_of(axe)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::CreepMelee
                && u.pos.within(mk_spot, Fixed::from_int(80))
        })
        .expect("disguised MK visible to Radiant as CreepMelee")
        .id;
    assert!(s.view_of(axe).aggro.iter().all(|a| a.unit != mk_rad_id));

    let mark = s.checkpoint();
    s.hero(mk).experience(500);
    s.advance(ms(100));
    assert!(
        !s.events_for(axe)
            .since(mark)
            .raw()
            .iter()
            .any(|ev| matches!(ev.kind, EventKind::LevelUp { unit, .. } if unit == mk_rad_id)),
        "live Radiant events must not emit LevelUp naming Mischief-disguised MK"
    );

    let mut projector = TeamProjector::new(Team::Radiant);
    let mut leaked_aggro = false;
    for record in s.replay_records() {
        if let Some(ServerMsg::Snapshot { view }) = projector.project_record(&record) {
            for agg in &view.aggro {
                if view
                    .unit(agg.unit)
                    .is_some_and(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
                {
                    leaked_aggro = true;
                }
            }
        }
    }
    assert!(
        !leaked_aggro,
        "TeamProjector must strip AggroView from Mischief-disguised MK"
    );
}

/// S09-43: `Inbox::fold_previous_into` does not fold events across a spectator `ViewAs` viewer switch.
#[test]
fn s09_43_client_inbox_does_not_fold_events_across_spectator_viewer_switch() {
    struct Idle;
    impl Observer for Idle {
        type Error = std::convert::Infallible;
    }

    let (s, [axe, lion]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    let mut session =
        ClientSession::spectator(s.session(axe).statics().clone(), SessionOptions::default());

    let mut inbox = Inbox::default();
    let base_rad = (*s.view_of(axe)).clone();
    let base_dire = (*s.view_of(lion)).clone();
    let rad_hero = s.view(axe).id;

    // Push 34 Radiant Snapshot+Events pairs (>= FOLD_FROM = 64 messages), with a Radiant-only
    // LevelUp event on step 34 right before switching ViewAs to Dire.
    for step in 1u32..=34 {
        let mut rad = base_rad.clone();
        rad.tick = base_rad.tick + step;
        rad.viewer = Some(Team::Radiant);
        inbox
            .push(ServerMsg::Snapshot { view: rad.clone() })
            .expect("push radiant snapshot");
        let events = if step == 34 {
            vec![EventKind::LevelUp {
                unit: rad_hero,
                level: 2,
            }]
        } else {
            Vec::new()
        };
        inbox
            .push(ServerMsg::Events {
                tick: rad.tick,
                events,
            })
            .expect("push radiant events");
    }

    let mut dire = base_dire;
    dire.tick = base_rad.tick + 35;
    dire.viewer = Some(Team::Dire);
    inbox
        .push(ServerMsg::Snapshot { view: dire })
        .expect("push dire snapshot");
    inbox
        .push(ServerMsg::Events {
            tick: base_rad.tick + 35,
            events: Vec::new(),
        })
        .expect("push dire events");

    let mut obs = Idle;
    for msg in inbox.take_all() {
        session
            .ingest(msg, &mut obs)
            .expect("inbox messages ingest");
    }
    assert!(
        !session.recent_events().iter().any(|ev| {
            matches!(ev.kind, EventKind::LevelUp { unit, level: 2 } if unit == rad_hero)
        }),
        "Inbox must not fold Radiant-only events across a ViewAs switch into Dire's skipped_ticks"
    );
}
