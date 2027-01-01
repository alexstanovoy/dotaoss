//! E2E tests for Blink upgrades, Force Staff, Hurricane Pike, Harpoon, Caduceus,
//! Eul's Scepter, Wind Waker, Linken's Sphere, Lotus Orb, Shadow Amulet, Glimmer Cape,
//! Shadow Blade, Silver Edge, Dust of Appearance, Gem of True Sight, Smoke of Deceit,
//! Phase Boots, Gleipnir, and Nullifier interactions.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::{NeutralKind, effect_def, facing_gap};
use dotaoss_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, ItemSlot,
    ModifierSpec, Order, RulePreset, StatusFlags, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
    dist_units, east, item, neutral_tier_of, offset,
};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

// =============================================================================
// 1. Blink Upgrades, Force Staff, Hurricane Pike, Harpoon & Caduceus
// =============================================================================

#[test]
fn arcane_and_swift_blink_upgrade_effects() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(15)
            .item("item_arcane_blink")
            .pools(40, 40),
        Seat::dire(HeroId::PUDGE).east(700),
    ])
    .build();
    let (hp0, mp0) = (s.view(hero).hp, s.view(hero).mana);
    let dest = arena_east(-400);
    s.hero(hero)
        .use_item_on("item_arcane_blink", dest)
        .until_cast();
    s.observe(hero).pos.assert_eq(dest);
    assert!(s.view(hero).hp >= hp0 + 245 && s.view(hero).mana >= mp0 + 95);
    assert!((8.5.s()..=9.2.s()).contains(&s.view(hero).item_cooldown("item_arcane_blink")));

    let (mut sw, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_swift_blink"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .build();
    let (ms0, as0) = (sw.view(sven).move_speed, sw.view(sven).attack_speed);
    sw.hero(sven)
        .use_item_on("item_swift_blink", arena_east(-400))
        .until_cast();
    sw.expect_status(sven, StatusFlags::PHASED);
    sw.expect_effect(sven, EffectId::SWIFT_BLINK);
    assert!(
        sw.view(sven).move_speed > ms0 && sw.view(sven).attack_speed - as0 == Fixed::from_int(35)
    );
}

#[test]
fn overwhelming_blink_bkb_damage_and_dormant_slow() {
    let (mut sov, [pudge, target]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).item("item_overwhelming_blink"),
        Seat::dire(HeroId::LION).east(500),
    ])
    .build();
    sov.hero(target).spell_immune(1.s());
    let (t_hp0, t_ms_bkb, t_pos) = (
        sov.view(target).hp,
        sov.view(target).move_speed,
        sov.view(target).pos,
    );
    sov.hero(pudge)
        .use_item_on("item_overwhelming_blink", offset(t_pos, -60, 0))
        .until_cast();
    sov.advance(100.ms());
    assert!(sov.view(target).hp < t_hp0 && sov.view(target).move_speed == t_ms_bkb);
    sov.advance(1.2.s());
    assert!(sov.view(target).move_speed < t_ms_bkb);
    let hp_mid = sov.view(target).hp;
    sov.advance(2.s());
    assert!(sov.view(target).hp < hp_mid);
}

#[test]
fn force_staff_enemy_cast_range_and_self_push_tree_felling() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(15).item(ItemId::FORCE_STAFF),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .build();
    let (start, foe0) = (s.view(lion).pos, s.view(foe).pos);
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, foe)
        .until_cast();
    assert_eq!(s.view(lion).pos, start);
    s.wait_forced_move_end_within(foe, 1.s());
    assert_ne!(s.view(foe).pos, foe0);

    // Park foe far away so Lion does not auto-acquire and turn; self-push fells planted tree.
    s.hero(foe).at(offset(ARENA_WEST, 0, 1500)).hold();
    s.hero(lion)
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .face_toward(ARENA_EAST)
        .hold();
    let tree = arena_east(120);
    s.plant_tree(lion, tree);
    s.hero(lion).at(ARENA_WEST).face_toward(ARENA_EAST).hold();
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, lion)
        .until_cast();
    s.wait_forced_move_end_within(lion, 1.s());
    assert!(s.view(lion).pos.x > ARENA_WEST.x + Fixed::from_int(500));
    assert!(
        s.view_of(lion)
            .planted_trees
            .iter()
            .all(|p| !p.pos.within(tree, Fixed::from_int(40)))
    );
}

#[test]
fn hurricane_pike_walks_in_pushes_apart_and_grants_unlimited_range() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .item(ItemId::HURRICANE_PIKE),
        Seat::dire(HeroId::PUDGE).east(550),
    ])
    .build();
    s.hero(sf)
        .use_item_on(ItemId::HURRICANE_PIKE, foe)
        .until_cast();
    s.wait_forced_move_end_within(sf, 1.s());
    s.wait_forced_move_end_within(foe, 1.s());
    assert!((s.view(foe).pos.x - s.view(sf).pos.x).to_int().abs() > 900);
    let hp0 = s.view(foe).hp;
    s.hero(sf).attack(foe).until_hit();
    assert!(s.view(foe).hp < hp0);
}

#[test]
fn harpoon_pulls_enemy_echo_slows_and_pulls_to_tree() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(15).item(ItemId::HARPOON),
        Seat::dire(HeroId::LION).east(550),
    ])
    .build();
    s.hero(sven).use_item_on(ItemId::HARPOON, foe).until_cast();
    s.advance(0.6.s());
    // Harpoon draws the two together until `min_distance` 100 apart.
    assert_eq!((s.view(foe).pos.x - s.view(sven).pos.x).to_int().abs(), 100);

    let (as0, fpos) = (s.view(foe).attack_speed, s.view(foe).pos);
    s.hero(sven)
        .at(offset(fpos, -90, 0))
        .attack(foe)
        .until_hit();
    s.hero(sven).hold();
    s.expect_effect(foe, EffectId::HARPOON_SLOW);
    assert_eq!(s.view(foe).attack_speed, as0);

    // Harpoon targeting a planted tree pulls caster to tree.
    s.hero(foe).at(offset(ARENA_WEST, 0, 600));
    s.set_seat_no_auto_attack(sven, true);
    s.hero(sven).refresh_hero(true, true).at(ARENA_WEST);
    let tree = arena_east(450);
    s.plant_tree(sven, tree);
    s.hero(sven).use_item_on(ItemId::HARPOON, tree).until_cast();
    s.advance(0.6.s());
    // A stationary tree cannot meet the caster halfway. Sven stops at min_distance.
    s.observe(sven).pos.assert_eq(arena_east(450 - 100));
}

#[test]
fn caduceus_enemy_ally_spell_procs_status_resist_and_active_heal() {
    let (mut s, [lion, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(15)
            .learn(AbilityId::MANA_DRAIN, 1)
            .item("item_caduceus"),
        Seat::dire(HeroId::PUDGE).east(350),
        Seat::rad(HeroId::SVEN).east(150),
    ])
    .build();
    s.hero(foe).apply_modifier(
        foe,
        ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        30.s(),
    );
    let f_hp0 = s.view(foe).hp;
    s.hero(lion)
        .cast_on(AbilityId::MANA_DRAIN, foe)
        .until_cast();
    assert!(s.view(foe).hp < f_hp0);
    let slow_rem = s
        .view(foe)
        .effect_remaining(EffectId::CADUCEUS_SLOW)
        .unwrap();
    assert!(
        (900.ms()..=1050.ms()).contains(&slow_rem),
        "got {slow_rem:?}"
    );

    // Independent ally spell proc (+200 heal).
    s.hero(lion).stop().refresh_hero(true, true);
    s.hero(ally).set_pools(30, 100);
    let a_hp0 = s.view(ally).hp;
    s.hero(lion)
        .cast_on(AbilityId::MANA_DRAIN, ally)
        .until_cast();
    assert!(s.view(ally).hp >= a_hp0 + 195);

    // Active self-push heals 200 HP.
    s.hero(lion)
        .stop()
        .refresh_hero(true, true)
        .set_pools(30, 100);
    let l_hp0 = s.view(lion).hp;
    s.hero(lion).use_item_on("item_caduceus", lion).until_cast();
    assert!(s.view(lion).hp >= l_hp0 + 195);
}

// =============================================================================
// 2. Eul's, Wind Waker, Linken's, Lotus Orb & Nullifier Interactions
// =============================================================================

#[test]
fn euls_scepter_and_wind_waker_targeting_invuln_drop_damage_and_move() {
    let (mut s, [lion, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(15).item(ItemId::CYCLONE),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::rad(HeroId::SVEN).offset(0, 120),
    ])
    .build();
    let cyc_slot = s.view(lion).slot_of(ItemId::CYCLONE).unwrap();
    let ally_id = s.entity_of(lion, ally).unwrap();
    s.hero(lion).order(Order::Use {
        slot: cyc_slot,
        target: Target::Unit(ally_id),
    });
    s.advance(200.ms());
    s.expect_no_effect(ally, EffectId::CYCLONE);
    assert_eq!(s.view(lion).item_cooldown(ItemId::CYCLONE), Duration::ZERO);

    let l_hp0 = s.view(lion).hp;
    s.hero(lion).use_item_on(ItemId::CYCLONE, lion).until_cast();
    s.expect_effect(lion, EffectId::CYCLONE);
    s.expect_status(lion, StatusFlags::INVULNERABLE);
    s.wait_effect_end(lion, EffectId::CYCLONE);
    assert!(s.view(lion).hp >= l_hp0);

    let f_hp0 = s.view(foe).hp;
    s.hero(lion)
        .refresh_hero(true, true)
        .use_item_on(ItemId::CYCLONE, foe)
        .until_cast();
    s.expect_status(foe, StatusFlags::INVULNERABLE);
    s.wait_effect_end(foe, EffectId::CYCLONE);
    assert!(s.view(foe).hp < f_hp0);

    // Wind Waker casts on allies, and its own carrier steers the self-cyclone at its own speed
    // (Dota 7.42a reports Elder Titan's unchanged speed inside it).
    let (mut sw, [lw, _, aw]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(15).item("item_wind_waker"),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
        Seat::rad(HeroId::SVEN).offset(0, 120),
    ])
    .build();
    sw.hero(lw).use_item_on("item_wind_waker", aw).until_cast();
    sw.expect_status(aw, StatusFlags::INVULNERABLE);
    let own_speed = sw.view(lw).move_speed;
    sw.hero(lw)
        .refresh_hero(true, true)
        .use_item_on("item_wind_waker", lw)
        .until_cast();
    assert_eq!(sw.view(lw).move_speed, own_speed);
    let start = sw.view(lw).pos;
    sw.hero(lw).move_to(offset(start, -400, 0));
    sw.advance(1.s());
    assert!(sw.view(lw).pos.x < start.x - Fixed::from_int(200));
}

#[test]
fn linkens_sphere_passive_block_and_ally_transfer() {
    let (mut s, [caster, holder, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(15).learn(AbilityId::HEX, 1),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(15)
            .item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::SVEN).east(450).level(15),
    ])
    .build();
    s.hero(caster).cast_on(AbilityId::HEX, holder).until_cast();
    s.expect_no_status(holder, StatusFlags::MUTED);
    assert!(s.view(holder).item_cooldown(ItemId::LINKENS_SPHERE) >= 13.5.s());

    s.hero(holder)
        .refresh_hero(true, true)
        .use_item_on(ItemId::LINKENS_SPHERE, ally)
        .until_cast();
    s.hero(caster)
        .refresh_hero(true, true)
        .cast_on(AbilityId::HEX, ally)
        .until_cast();
    s.expect_no_status(ally, StatusFlags::MUTED);
}

#[test]
fn lotus_orb_reflects_hex_aether_dagon_and_linkens_blocks_reflected_eblade() {
    let (mut s, [c, t]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(15)
            .learn(AbilityId::HEX, 1)
            .items([
                "item_lotus_orb",
                "item_dagon",
                "item_aether_lens",
                "item_ethereal_blade",
            ]),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(15)
            .item(ItemId::LOTUS_ORB),
    ])
    .build();
    s.hero(c).use_item_on(ItemId::LOTUS_ORB, c).until_cast();
    s.hero(t).use_item_on(ItemId::LOTUS_ORB, t).until_cast();
    s.hero(c).cast_on(AbilityId::HEX, t).until_cast();
    s.expect_status(t, StatusFlags::MUTED);
    s.expect_status(c, StatusFlags::MUTED);
    s.advance(3.s());

    // Out-of-range Aether Lens Dagon (800u) still reflects onto caster.
    s.hero(t)
        .at(arena_east(800))
        .refresh_hero(true, true)
        .use_item_on(ItemId::LOTUS_ORB, t)
        .until_cast();
    let c_hp0 = s.view(c).hp;
    s.hero(c).use_item_on("item_dagon", t).until_cast();
    assert!(s.view(c).hp < c_hp0);

    // Caster Linken's blocks reflected Ethereal Blade projectile.
    s.hero(c).item(ItemId::LINKENS_SPHERE);
    s.hero(t)
        .at(arena_east(350))
        .refresh_hero(true, true)
        .use_item_on(ItemId::LOTUS_ORB, t)
        .until_cast();
    let c_hp_eb0 = s.view(c).hp;
    s.hero(c).use_item_on("item_ethereal_blade", t).until_cast();
    s.advance(1.2.s());
    assert!(s.view(c).hp >= c_hp_eb0);
    assert!(s.view(c).item_cooldown(ItemId::LINKENS_SPHERE) > 10.s());
}

#[test]
fn nullifier_vs_bkb_friendly_force_staff_and_cyclone() {
    let (mut s, [c, v, a]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(15).item("item_nullifier"),
        Seat::dire(HeroId::PUDGE).east(350).level(15).items([
            "item_black_king_bar",
            "item_glimmer_cape",
            "item_cyclone",
        ]),
        Seat::dire(HeroId::SVEN).east(450).item(ItemId::FORCE_STAFF),
    ])
    .build();
    s.hero(v).use_item("item_black_king_bar").until_cast();
    s.hero(v).use_item_on(ItemId::GLIMMER_CAPE, v).until_cast();
    s.hero(c).use_item_on("item_nullifier", v).until_cast();
    s.advance(0.6.s());
    s.expect_effect(v, EffectId::GLIMMER_CAPE_FADE);

    // Nullifier cuts friendly Force Staff 600 -> ~240u after BKB expires.
    s.advance(9.5.s());
    s.hero(v).face_toward(arena_east(1200));
    s.hero(c)
        .refresh_hero(true, true)
        .use_item_on("item_nullifier", v)
        .until_cast();
    s.wait_for_effect(v, EffectId::NULLIFIER_MUTE, 1.5.s());
    let v_pos0 = s.view(v).pos;
    s.hero(a).use_item_on(ItemId::FORCE_STAFF, v).until_cast();
    s.wait_forced_move_end_within(v, 1.s());
    let pushed = (s.view(v).pos.x - v_pos0.x).to_int().abs();
    // `knockback_reduction` 60 leaves 40% of the 600 push.
    assert_eq!(pushed, 240, "pushed={pushed}");

    // Cannot acquire airborne self-Cyclone, while in-flight missile strips self-Cyclone.
    s.wait_effect_end(v, EffectId::NULLIFIER_MUTE);
    s.hero(v)
        .at(arena_east(600))
        .use_item_on(ItemId::CYCLONE, v)
        .until_cast();
    s.expect_effect(v, EffectId::CYCLONE);
    let n_slot = s.view(c).slot_of("item_nullifier").unwrap();
    let v_ent = s.entity_of(c, v).unwrap();
    // A Cycloned unit is invulnerable: the order is refused (Dota's default target rule).
    s.hero(c)
        .refresh_hero(true, true)
        .try_order(Order::Use {
            slot: n_slot,
            target: Target::Unit(v_ent),
        })
        .allow_rejected();
    s.advance(150.ms());
    assert_eq!(s.view(c).item_cooldown("item_nullifier"), Duration::ZERO);
    s.expect_no_effect(v, EffectId::NULLIFIER_MUTE);

    s.wait_effect_end(v, EffectId::CYCLONE);
    s.hero(v).refresh_hero(true, true);
    s.hero(c).use_item_on("item_nullifier", v).until_cast();
    s.advance(60.ms());
    s.hero(v).use_item_on(ItemId::CYCLONE, v).until_cast();
    s.expect_effect(v, EffectId::CYCLONE);
    s.advance(0.9.s());
    s.expect_no_effect(v, EffectId::CYCLONE);
}

// =============================================================================
// 3. Invisibility, Dust, Gem (+ Deward Credit) & Smoke of Deceit
// =============================================================================

#[test]
fn shadow_amulet_glimmer_cape_and_shadow_blade_invis_and_barrier() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(15).items([
            ItemId::SHADOW_AMULET,
            ItemId::GLIMMER_CAPE,
            ItemId::SHADOW_BLADE,
        ]),
        Seat::dire(HeroId::PUDGE).east(200).level(15),
    ])
    .with_fog()
    .build();
    let ms0 = s.view(hero).move_speed;
    s.hero(hero)
        .use_item_on(ItemId::SHADOW_AMULET, hero)
        .until_cast();
    assert_eq!(s.view(hero).move_speed, ms0.scale_pct(65));
    s.wait_for_status(hero, StatusFlags::INVISIBLE, 1.6.s());
    assert!(!s.can_see(foe, hero));

    s.hero(hero).attack(foe).until_launched();
    s.hero(hero).hold();
    s.hero(hero)
        .use_item_on(ItemId::GLIMMER_CAPE, hero)
        .until_cast();
    s.wait_for_status(hero, StatusFlags::INVISIBLE, 1.s());
    assert_eq!(s.view(hero).move_speed, ms0 + Fixed::from_int(20));
    s.hero(hero).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(400.ms());
    let hp0 = s.view(hero).hp;
    s.hero(foe).damage_on(hero, 200, DamageKind::Magical);
    assert!(s.view(hero).hp >= hp0);

    // Shadow Blade (+175 backstab, phased, breaks invis on attack).
    let (mut sb, [sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(ItemId::SHADOW_BLADE),
        Seat::dire(HeroId::PUDGE).east(100),
    ])
    .build();
    sb.hero(sven).use_item(ItemId::SHADOW_BLADE).until_cast();
    sb.wait_for_status(sven, StatusFlags::INVISIBLE, 0.6.s());
    sb.expect_status(sven, StatusFlags::PHASED);
    let dmg = sb
        .measure(sven, |s| {
            s.hero(sven).attack(pudge).until_hit();
            s.hero(sven).hold();
        })
        .damaged(pudge)
        .total();
    sb.expect_no_status(sven, StatusFlags::INVISIBLE);
    assert!(dmg > 175);
}

#[test]
fn silver_edge_backstab_break_duration_evolved_vs_curio() {
    let tier = neutral_tier_of("item_mind_breaker").unwrap();
    for (ench, with_curio) in [
        (Some(item("item_enhancement_evolved")), false),
        (None, true),
    ] {
        let (mut s, [hero, foe]) = TestServer::arena([
            Seat::rad(HeroId::SVEN).level(15).item(ItemId::SILVER_EDGE),
            Seat::dire(HeroId::PUDGE).east(100).level(15),
        ])
        .seed(401)
        .build();
        s.hero(hero)
            .equip_neutral(tier, "item_mind_breaker", ench, with_curio);
        s.hero(hero).use_item(ItemId::SILVER_EDGE).until_cast();
        s.wait_for_status(hero, StatusFlags::INVISIBLE, 0.6.s());
        let dmg = s
            .measure(hero, |s| {
                s.hero(hero).attack(foe).until_hit();
                s.hero(hero).hold();
            })
            .damaged(foe)
            .total();
        s.expect_status(foe, StatusFlags::BROKEN);
        assert!(dmg > 280);
        let dur = s.view(foe).effect_remaining_at_least(4.s()).unwrap();
        if ench.is_some() {
            assert!(dur >= 5.8.s(), "Evolved Break={dur:?}");
        } else {
            assert!(dur <= 5.15.s(), "Curio Break={dur:?}");
        }
    }
}

#[test]
fn dust_of_appearance_damages_and_slows_invis_not_visible_enemies() {
    let (mut s, [seeker, vis, stealth]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items([ItemId::DUST_OF_APPEARANCE, ItemId::SENTRY_WARD]),
        Seat::dire(HeroId::LION)
            .east(300)
            .items([ItemId::HEALING_SALVE, ItemId::BLINK_DAGGER])
            .pools(50, 100),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .items([
                ItemId::SHADOW_BLADE,
                ItemId::HEALING_SALVE,
                ItemId::BLINK_DAGGER,
            ])
            .pools(50, 100),
    ])
    .with_fog()
    .build();
    s.hero(vis)
        .use_item_on(ItemId::HEALING_SALVE, vis)
        .until_cast();
    s.hero(stealth)
        .use_item_on(ItemId::HEALING_SALVE, stealth)
        .until_cast();
    s.hero(seeker)
        .use_item_on(ItemId::SENTRY_WARD, arena_east(350))
        .until_cast();
    s.hero(stealth).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.wait_for_status(stealth, StatusFlags::INVISIBLE, 0.6.s());

    let (v_ms0, st_ms0, st_hp0) = (
        s.view(vis).move_speed,
        s.view(stealth).move_speed,
        s.view(stealth).hp,
    );
    s.hero(seeker)
        .use_item(ItemId::DUST_OF_APPEARANCE)
        .until_cast();
    s.expect_effect(vis, EffectId::DUST_OF_APPEARANCE);
    s.expect_effect(vis, EffectId::MENDING);
    assert_eq!(
        s.view(vis).item_cooldown(ItemId::BLINK_DAGGER),
        Duration::ZERO
    );
    assert_eq!(s.view(vis).move_speed, v_ms0);

    s.expect_effect(stealth, EffectId::DUST_OF_APPEARANCE);
    s.expect_no_effect(stealth, EffectId::MENDING);
    assert!(s.view(stealth).hp < st_hp0 && s.view(stealth).move_speed < st_ms0);
    assert!(s.view(stealth).item_cooldown(ItemId::BLINK_DAGGER) > 2.s());
}

#[test]
fn gem_of_true_sight_stock_deward_bounty_and_death_drop_parity() {
    let (mut s, [sup, carry, enemy]) = TestServer::arena([
        Seat::rad(HeroId::LION).items([ItemId::SENTRY_WARD, ItemId::GEM_OF_TRUE_SIGHT]),
        Seat::rad(HeroId::SVEN).east(120),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .items([ItemId::OBSERVER_WARD, ItemId::SHADOW_BLADE]),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    assert_eq!(
        s.view_of(sup)
            .stock_of(Team::Radiant, ItemId::GEM_OF_TRUE_SIGHT)
            .unwrap()
            .left,
        1
    );
    s.start_game();
    s.set_game_time(744);
    let ward_pos = arena_east(150);
    s.hero(enemy)
        .use_item_on(ItemId::OBSERVER_WARD, ward_pos)
        .until_cast();
    s.hero(sup)
        .use_item_on(ItemId::SENTRY_WARD, offset(ward_pos, -40, 0))
        .until_cast();

    let (sup_g0, car_g0) = (
        s.player(sup).unreliable_gold().unwrap(),
        s.player(carry).gold(),
    );
    let obs_id = s
        .view_of(carry)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Ward)
        .unwrap()
        .id;
    s.hero(carry).attack(obs_id);
    s.wait_until(6.s(), "carry destroys enemy Observer Ward", |s| {
        s.view_of(carry).unit(obs_id).is_none()
    });
    assert!(s.player(sup).unreliable_gold().unwrap() - sup_g0 >= 149);
    assert!(s.player(carry).gold() - car_g0 <= 10);

    let mk = s.checkpoint();
    s.hero(enemy).destroy(sup);
    s.wait_for_death(sup, 1.s());
    assert!(
        s.view_of(carry)
            .loot_of(ItemId::GEM_OF_TRUE_SIGHT)
            .is_some()
    );
    s.assert_replay_parity_since(Team::Radiant, mk);
}

#[test]
fn smoke_of_deceit_spread_break_and_ward_placement_cooldowns() {
    let (mut s, [u1, ally, late, foe_gem]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_smoke_of_deceit", "item_manta"]),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::rad(HeroId::PUDGE).east(-1800),
        Seat::dire(HeroId::AXE)
            .east(1400)
            .item(ItemId::GEM_OF_TRUE_SIGHT),
    ])
    .with_fog()
    .build();
    let a_ms0 = s.view(ally).move_speed;
    s.hero(u1).use_item("item_smoke_of_deceit").until_cast();
    s.expect_effect(u1, EffectId::RUNE_DISGUISE);
    s.expect_effect(ally, EffectId::RUNE_DISGUISE);
    s.expect_no_effect(late, EffectId::RUNE_DISGUISE);
    assert_eq!(s.view(ally).move_speed, a_ms0.scale_pct(125));
    assert!(!s.can_see(foe_gem, u1));

    s.hero(late).at(arena_east(-150));
    s.advance(100.ms());
    s.expect_effect(late, EffectId::RUNE_DISGUISE);

    let kobold = s.spawn_demo_neutral_at(foe_gem, NeutralKind::Kobold, offset(ARENA_WEST, 0, 200));
    s.hero(u1).attack(kobold).until_launched();
    s.expect_no_effect(u1, EffectId::RUNE_DISGUISE);

    s.hero(foe_gem).at(arena_east(800));
    s.advance(100.ms());
    s.expect_no_effect(ally, EffectId::RUNE_DISGUISE);

    // Ward placement cooldowns (1.0s Obs / 1.0s Sentry / 0.5s Dispenser).
    s.hero(ally)
        .items(&[ItemId::OBSERVER_WARD, ItemId::OBSERVER_WARD])
        .use_item_on(ItemId::OBSERVER_WARD, arena_east(150))
        .until_cast();
    assert!((800.ms()..=1050.ms()).contains(&s.view(ally).item_cooldown(ItemId::OBSERVER_WARD)));

    s.hero(late)
        .at(ARENA_WEST)
        .items(&[ItemId::SENTRY_WARD, ItemId::SENTRY_WARD])
        .use_item_on(ItemId::SENTRY_WARD, arena_east(220))
        .until_cast();
    assert!((800.ms()..=1050.ms()).contains(&s.view(late).item_cooldown(ItemId::SENTRY_WARD)));

    s.hero(u1)
        .at(arena_east(450))
        .items(&[
            ItemId::OBSERVER_WARD,
            ItemId::OBSERVER_WARD,
            ItemId::SENTRY_WARD,
        ])
        .use_item_on("item_ward_dispenser", arena_east(550))
        .until_cast();
    assert!((350.ms()..=550.ms()).contains(&s.view(u1).item_cooldown("item_ward_dispenser")));
}

// =============================================================================
// 4. Targeted Regressions (Harpoon, Shadow Blade, Blink, Phase, Lotus, Force, Cyclone, etc.)
// =============================================================================

#[test]
fn harpoon_from_rooted_caster_pulls_enemy_without_moving_caster() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(arena_offset(0, 0))
            .item(ItemId::HARPOON),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .build();
    s.hero(sven).control(sven, ControlKind::Root, 4.s());
    let (caster_at, enemy_at) = (s.view(sven).pos, s.view(axe).pos);
    s.hero(sven).use_item_on(ItemId::HARPOON, axe).until_cast();
    s.wait_until(1.5.s(), "Harpoon pulls Axe", |s| {
        s.view(axe).pos != enemy_at
    });
    s.advance(400.ms());
    s.expect_status(sven, StatusFlags::ROOTED);
    assert_eq!(s.view(sven).pos, caster_at);
}

#[test]
fn harpoon_waits_for_projectile_impact_before_pulling_an_enemy() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(ItemId::HARPOON),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .build();
    let before = (s.view(sven).pos, s.view(axe).pos);
    s.hero(sven).use_item_on(ItemId::HARPOON, axe);
    s.advance(68.ms());
    let early_axe = s.view(axe).pos;
    let early_pulled = s.view(sven).is_forced_moving() || s.view(axe).is_forced_moving();
    s.advance(0.8.s());
    assert!(
        s.view(sven).pos.distance_squared(s.view(axe).pos) < before.0.distance_squared(before.1)
    );
    assert_eq!(early_axe, before.1);
    assert!(!early_pulled);
}

#[test]
fn shadow_blade_backstab_does_not_add_damage_to_the_first_attack_on_a_tower() {
    let tower_dmg = |shadow_walk: bool| -> i32 {
        let (mut s, [axe, _]) = TestServer::arena([
            Seat::rad(HeroId::AXE).item(ItemId::SHADOW_BLADE),
            Seat::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .immortal_structures(false)
        .build();
        let tower = s.nearest_tower(axe, Team::Dire, ARENA_WEST);
        let tpos = s.unit_view(tower).pos;
        s.hero(axe).at(offset(tpos, -175, 0)).invulnerable(true);
        if shadow_walk {
            s.hero(axe).use_item(ItemId::SHADOW_BLADE);
        }
        s.advance(1.s());
        assert_eq!(
            s.view(axe).effects.iter().any(|e| {
                effect_def(e.id)
                    .is_some_and(|d| d.key == "modifier_item_invisibility_edge_windwalk")
            }),
            shadow_walk
        );
        s.measure(axe, |s| {
            s.hero(axe).attack(tower);
            s.advance(1.5.s());
        })
        .damaged_unit(tower.id())
        .by_source_seat(axe)
        .kind(DamageKind::Physical)
        .amounts()[0]
    };
    let ordinary = tower_dmg(false);
    let from_sw = tower_dmg(true);
    assert!(from_sw <= ordinary + 6, "ordinary={ordinary}, sw={from_sw}");
}

#[test]
fn swift_blink_waits_three_seconds_of_cooldown_after_hero_damage() {
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_swift_blink"),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(18)
            .max_abilities()
            .refresh(),
    ])
    .build();
    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, axe)
        .until_damage_on(axe);
    let cooldown = s.view(axe).item_cooldown("item_swift_blink");
    assert!(
        (2.85.s()..=3.s()).contains(&cooldown),
        "Finger of Death leaves Swift Blink a 3 s cooldown, not {cooldown:?}"
    );
    assert_eq!(s.view(axe).item_mute("item_swift_blink"), Duration::ZERO);
}

#[test]
fn phase_boots_increase_melee_turn_rate_while_active() {
    let measure = |active: bool| -> u16 {
        let (mut s, [pudge, _]) = TestServer::arena([
            Seat::rad(HeroId::PUDGE)
                .item("item_phase_boots")
                .facing(arena_east(600)),
            Seat::dire(HeroId::AXE).east(1600),
        ])
        .build();
        if active {
            s.hero(pudge).use_item("item_phase_boots");
            s.expect_effect(pudge, EffectId::PHASE_BOOTS_ACTIVE);
        }
        let old = s.view(pudge).facing;
        let behind = east(s.view(pudge).pos, -600);
        s.hero(pudge).move_to(behind);
        s.advance(70.ms());
        facing_gap(s.view(pudge).facing, old)
    };
    let (normal, active) = (measure(false), measure(true));
    assert!(normal > 0 && normal < 32_768 && active > normal);
}

#[test]
fn lotus_orb_reflects_life_drain_as_a_sustained_link() {
    let (mut s, [pugna, axe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA).learn(AbilityId::LIFE_DRAIN, 1),
        Seat::dire(HeroId::AXE).east(330).item(ItemId::LOTUS_ORB),
    ])
    .build();
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe);
    let drain = Inflictor::Ability(AbilityId::LIFE_DRAIN);
    s.hero(pugna).cast_on(AbilityId::LIFE_DRAIN, axe);
    s.advance(1.s());
    assert!(s.events_for(axe).damaged(axe).by(drain).positive().count() >= 2);
    let extra = s
        .measure(pugna, |s| {
            s.hero(pugna).stop();
            s.advance(0.6.s());
        })
        .damaged(pugna)
        .by(drain)
        .positive()
        .count();
    let axe_ent = s.entity_of(pugna, axe).unwrap();
    let reflected = s
        .view(pugna)
        .effects
        .iter()
        .any(|e| e.id == EffectId::PUGNA_LIFE_DRAIN && e.caster == Some(axe_ent));
    assert!(reflected && extra >= 1);
}

#[test]
fn force_staff_pushes_rooted_target_but_not_non_bkb_pounce_leash() {
    let arena = arena_offset(0, 0);
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE).at(arena).item(ItemId::FORCE_STAFF),
        Seat::dire(HeroId::AXE).east(400).item("item_rod_of_atos"),
    ])
    .build();
    s.hero(dire)
        .use_item_on("item_rod_of_atos", rad)
        .until_cast();
    s.wait_for_status(rad, StatusFlags::ROOTED, 1.s());
    let start = s.view(rad).pos;
    s.hero(rad).use_item_on(ItemId::FORCE_STAFF, rad);
    s.advance(850.ms());
    // `push_length` 600, rooted or not; whole units, truncated.
    assert!((599..=600).contains(&dist_units(start, s.view(rad).pos)));

    let (mut s2, [axe, slark]) = TestServer::arena([
        Seat::rad(HeroId::AXE).at(arena).item(ItemId::FORCE_STAFF),
        Seat::dire(HeroId::SLARK)
            .east(180)
            .learn(AbilityId::POUNCE, 1),
    ])
    .facing_each_other()
    .build();
    s2.hero(slark).cast(AbilityId::POUNCE);
    s2.wait_for_status(axe, StatusFlags::LEASHED, 1.s());
    s2.hero(axe)
        .try_use_item_on(ItemId::FORCE_STAFF, axe)
        .allow_rejected();
    s2.advance(850.ms());
    s2.expect_status(axe, StatusFlags::LEASHED);
}

#[test]
fn harpoon_tree_pull_does_not_move_rooted_caster() {
    let mid_open = Vec2::from_ints(9000, 9000);
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).at(mid_open).item(ItemId::HARPOON),
        Seat::dire(HeroId::AXE)
            .at(offset(mid_open, 0, 200))
            .item("item_rod_of_atos"),
    ])
    .build();
    let tree_pos = offset(mid_open, 120, 0);
    s.plant_tree(sven, tree_pos);
    s.hero(sven).at(offset(mid_open, -320, 0)).stop();
    s.hero(axe).at(offset(mid_open, -320, 200)).stop();
    s.advance(100.ms());

    s.hero(axe)
        .use_item_on("item_rod_of_atos", sven)
        .until_cast();
    s.wait_for_status(sven, StatusFlags::ROOTED, 1.s());
    let start = s.view(sven).pos;
    s.hero(sven)
        .try_use_item_on(ItemId::HARPOON, tree_pos)
        .allow_rejected();
    s.advance(850.ms());
    assert_eq!(dist_units(start, s.view(sven).pos), 0);
    assert!(!s.view(sven).item_ready(ItemId::HARPOON));
}

#[test]
fn invisibility_items_order_use_do_not_immediately_self_reveal() {
    let cases = [
        (
            ItemId::SHADOW_BLADE,
            EffectId::SHADOW_BLADE_INVIS,
            false,
            0.6.s(),
        ),
        (
            ItemId::SILVER_EDGE,
            EffectId::SILVER_EDGE_INVIS,
            false,
            0.6.s(),
        ),
        (
            ItemId::SHADOW_AMULET,
            EffectId::SHADOW_AMULET_FADE,
            true,
            1.6.s(),
        ),
    ];
    for (item_id, effect, self_target, wait_dur) in cases {
        let (mut s, [sven, _]) = TestServer::arena([
            Seat::rad(HeroId::SVEN).at(RIVER).level(15).item(item_id),
            Seat::dire(HeroId::AXE).at(offset(RIVER, 1500, 0)).level(15),
        ])
        .preset(RulePreset::SoloMid)
        .seed(49)
        .build();
        if self_target {
            s.hero(sven).use_item_on(item_id, sven);
        } else {
            s.hero(sven).use_item(item_id);
        }
        s.wait_for_status(sven, StatusFlags::INVISIBLE, wait_dur);
        s.expect_effect(sven, effect);
    }
}

#[test]
fn cyclone_early_basic_dispel_still_deals_landing_damage() {
    let (mut s, [lina, axe, oracle, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(15)
            .max_abilities()
            .item(ItemId::CYCLONE),
        Seat::dire(HeroId::AXE).east(250).level(15).max_abilities(),
        Seat::dire(HeroId::ORACLE)
            .east(550)
            .level(15)
            .max_abilities(),
        Seat::dire(HeroId::SVEN).east(300).level(15).max_abilities(),
    ])
    .passive()
    .build();
    let cyc_dmg = s
        .measure(axe, |s| {
            s.hero(lina).use_item_on(ItemId::CYCLONE, axe).until_cast();
            s.wait_status(axe, StatusFlags::INVULNERABLE);
            s.hero(oracle)
                .cast_on(AbilityId::FORTUNES_END, sven)
                .until_cast();
            s.hero(oracle).stop();
            s.wait_status_end(axe, StatusFlags::INVULNERABLE);
        })
        .damaged(axe)
        .by_item(ItemId::CYCLONE)
        .total();
    assert_eq!(cyc_dmg, 35);
}

#[test]
fn gleipnir_root_reveals_invisible_target() {
    let (mut s, [lion, bh]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_gungir"),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .east(300)
            .item(ItemId::GLIMMER_CAPE),
    ])
    .immortal_heroes(true)
    .with_fog()
    .build();
    s.hero(bh)
        .use_item_on(ItemId::GLIMMER_CAPE, bh)
        .until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);
    s.hero(lion)
        .use_item_on("item_gungir", arena_east(300))
        .until_cast();
    s.wait_status(bh, StatusFlags::ROOTED);
    assert!(s.can_see(lion, bh));
}

#[test]
fn shadow_blade_backstab_bonus_does_not_multiply_with_crit() {
    let (mut s, [pa, axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(18)
            .learn(AbilityId::COUP_DE_GRACE, 3)
            .items(["item_moon_shard", "item_invis_sword"]),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(20)
            .items([ItemId::HEART; 2]),
    ])
    .immortal_heroes(true)
    .build();

    let crit_strike = |s: &mut TestServer, invis: bool| -> i32 {
        s.hero(pa).attack(axe);
        s.wait_for_effect(pa, EffectId::MARK_OF_DEATH, 20.s());
        s.hero(pa).stop();
        if invis {
            s.hero(pa).use_item(ItemId::SHADOW_BLADE).until_cast();
            s.wait_status(pa, StatusFlags::INVISIBLE);
        }
        s.hero(axe).set_pools(100, 100);
        let hp0 = s.view(axe).hp;
        s.hero(pa).attack(axe);
        s.wait_effect_end(pa, EffectId::MARK_OF_DEATH);
        hp0 - s.view(axe).hp
    };
    let delta = crit_strike(&mut s, true) - crit_strike(&mut s, false);
    assert!(delta > 50 && delta <= 200, "delta={delta}");
}

#[test]
fn glimmer_cape_grants_flat_movespeed_only_after_fade_completes() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items([ItemId::BOOTS, ItemId::GLIMMER_CAPE]),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();
    let ms_base = s.view(sven).move_speed.to_int();
    s.hero(sven)
        .use_item_on(ItemId::GLIMMER_CAPE, sven)
        .until_cast();
    s.expect_no_status(sven, StatusFlags::INVISIBLE);
    assert_eq!(s.view(sven).move_speed.to_int(), ms_base);
    s.wait_status(sven, StatusFlags::INVISIBLE);
    assert_eq!(s.view(sven).move_speed.to_int() - ms_base, 20);
}

#[test]
fn hurricane_pike_attack_speed_applies_only_to_pushed_target() {
    let (mut s, [sniper, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(15)
            .item(ItemId::HURRICANE_PIKE),
        Seat::dire(HeroId::AXE).east(250),
        Seat::dire(HeroId::SVEN).offset(250, 200),
    ])
    .immortal_heroes(true)
    .build();
    let as_base = s.view(sniper).attack_speed;
    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, axe)
        .until_cast();
    s.wait_forced_move_end(sniper);
    s.hero(sniper).attack(sven).until_launched();
    assert_eq!(s.view(sniper).attack_speed, as_base);
}

#[test]
fn harpoon_melee_pull_closes_within_melee_range() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(ItemId::HARPOON),
        Seat::dire(HeroId::AXE).east(650),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(sven).use_item_on(ItemId::HARPOON, axe).until_cast();
    s.wait_forced_move(sven);
    s.wait_forced_move_end(sven);
    s.wait_forced_move_end(axe);
    assert!(dist_units(s.view(sven).pos, s.view(axe).pos) <= 175);
}

#[test]
fn lotus_orb_does_not_reflect_targeted_neutral_items() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(2, "item_crippling_crossbow", None),
        Seat::dire(HeroId::AXE).east(250).item(ItemId::LOTUS_ORB),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.hero(sven).use_neutral_on(axe).until_cast();
    s.advance(0.8.s());
    assert!(
        !s.view(sven)
            .has_effect_from(Inflictor::Item(item("item_crippling_crossbow")))
    );
}

#[test]
fn silver_edge_windwalk_grants_true_strike_and_200_ms_cap() {
    let (mut s, [sven, wr]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .item(ItemId::SILVER_EDGE),
        Seat::dire(HeroId::WINDRUNNER)
            .at(offset(RIVER, 120, 0))
            .level(15)
            .max_abilities()
            .item(ItemId::TRAVEL_BOOTS),
    ])
    .preset(RulePreset::SoloMid)
    .seed(17)
    .build();
    s.hero(wr).cast(AbilityId::WINDRUN).until_cast();
    s.hero(sven).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_status(sven, StatusFlags::INVISIBLE);
    assert_eq!(s.view(wr).evasion, Fixed::ONE);
    assert!(s.view(wr).move_speed > Fixed::from_int(350));

    let hp0 = s.view(wr).hp;
    s.hero(sven).attack(wr).until_hit_on(wr);
    assert!(s.view(wr).hp < hp0);
    assert_eq!(s.view(wr).move_speed, Fixed::from_int(200));
}

#[test]
fn rod_of_atos_shares_cooldown_with_newly_acquired_gleipnir() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .item("item_rod_of_atos"),
        Seat::dire(HeroId::AXE).at(offset(RIVER, 300, 0)).level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(31)
    .build();
    s.hero(lion)
        .use_item_on("item_rod_of_atos", axe)
        .until_cast();
    assert!(s.view(lion).item_cooldown("item_rod_of_atos") > 10.s());
    s.hero(lion).item("item_gungir");
    assert_eq!(
        s.view(lion).item_cooldown("item_gungir"),
        s.view(lion).item_cooldown("item_rod_of_atos")
    );
}

#[test]
fn linkens_sphere_passive_block_puts_second_sphere_on_cooldown() {
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(15)
            .items([ItemId::LINKENS_SPHERE; 2]),
        Seat::dire(HeroId::LION)
            .at(offset(RIVER, 250, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(32)
    .build();
    s.hero(lion).cast_on(AbilityId::HEX, axe).until_cast();
    let s0_cd = s.ticks_to_dur(
        s.view(axe)
            .item_in(ItemSlot::of::<0>())
            .unwrap()
            .cooldown_left(),
    );
    let s1_cd = s.ticks_to_dur(
        s.view(axe)
            .item_in(ItemSlot::of::<1>())
            .unwrap()
            .cooldown_left(),
    );
    assert!(s0_cd > Duration::ZERO && s1_cd > Duration::ZERO);
}

#[test]
fn linkens_sphere_transfer_duration_scales_with_octarine_cdr() {
    let (mut s, [sven, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .items([ItemId::LINKENS_SPHERE, ItemId::OCTARINE_CORE]),
        Seat::rad(HeroId::AXE).at(offset(RIVER, 150, 0)).level(15),
        Seat::dire(HeroId::LION)
            .at(offset(RIVER, 1500, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(46)
    .build();
    s.hero(sven)
        .use_item_on(ItemId::LINKENS_SPHERE, axe)
        .until_effect(axe, EffectId::SPHERE_TARGET);
    let total = s
        .view(axe)
        .effect_duration(EffectId::SPHERE_TARGET)
        .or_else(|| s.view(axe).effect_remaining(EffectId::SPHERE_TARGET))
        .unwrap();
    assert!(total <= 12.s(), "got {total:?}");
}

#[test]
fn blade_mail_ethereal_reflects_physical_spell_damage() {
    let (mut s, [bb, axe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(15)
            .learn(AbilityId::QUILL_SPRAY, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(15)
            .item("item_ghost")
            .item("item_blade_mail")
            .no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item("item_ghost");
    s.hero(axe).use_item("item_blade_mail");
    s.advance(0.15.s());
    let bb_hp0 = s.observe(bb).hp;
    let axe_hp0 = s.observe(axe).hp;
    s.hero(bb).cast(AbilityId::QUILL_SPRAY);
    s.advance(0.25.s());

    // Ethereal Axe takes 0 Physical damage from Quill Spray while Blade Mail reflects 85% pre-reduction.
    s.observe(axe).ethereal.assert_true();
    (axe_hp0 - s.observe(axe).hp).assert_eq(0);
    (bb_hp0 - s.observe(bb).hp).assert_in(Interval::data(
        "85% sent back, less 10 where Bristleback's innate block of 16 answers",
        37..=47,
    ));
}

#[test]
fn hurricane_pike_on_bkb_enemy_pushes_caster_only() {
    let origin = Vec2::from_ints(11_500, 2_500);
    let axe_start = origin + Vec2::from_ints(250, 0);
    let (mut s, [drow, axe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .at(origin)
            .level(15)
            .item(ItemId::HURRICANE_PIKE)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .at(axe_start)
            .level(15)
            .item("item_black_king_bar")
            .no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item("item_black_king_bar");
    s.advance(0.15.s());
    let mana_before = s.observe(drow).mana.value();
    s.hero(drow).use_item_on(ItemId::HURRICANE_PIKE, axe);
    s.advance(0.8.s());

    // Caster spends 150 mana, is pushed enemy_length (425) west, and gains unlimited-range buff; BKB Axe stays put.
    // The push ends in a tree: the nearest clear space is 58 units back, two rings of the search.
    s.observe(drow).mana.assert_le(mana_before - 120);
    s.observe(drow)
        .pos
        .assert_eq(origin + Vec2::from_ints(-425 + 58, 0));
    s.observe(axe).pos.assert_eq(axe_start);
    s.observe(drow)
        .has_effect(EffectId::HURRICANE_PIKE_RANGE)
        .assert_true();
}

#[test]
fn cyclone_status_flags_stunned_not_muted() {
    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(15)
            .item("item_cyclone")
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(600).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on("item_cyclone", axe);
    s.advance(0.5.s());

    s.observe(axe).invulnerable.assert_true();
    s.observe(axe).phased.assert_true();
    s.observe(axe).stunned.assert_true();
    s.observe(axe).muted.assert_false();
}

#[test]
fn wind_waker_status_flags_stunned_not_silenced_muted_disarmed() {
    let (mut s, [dk, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(15)
            .item("item_wind_waker"),
        Seat::dire(HeroId::SVEN).east(600).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(dk).use_item_on("item_wind_waker", dk);
    s.advance(0.5.s());

    s.observe(dk).invulnerable.assert_true();
    s.observe(dk).phased.assert_true();
    s.observe(dk).stunned.assert_true();
    s.observe(dk).muted.assert_false();
    s.observe(dk).silenced.assert_false();
    s.observe(dk).disarmed.assert_false();
}

/// Catalog case DotaOSS already matches: it passes in DotaOSS and in live Dota 7.42a (build 6997).
///
/// [Track 2 / Run #1 C0067 (240 hits)] Harpoon forced pull falsely stuns the caster (`PushKind::Carry`), blocking subsequent spell casts.
///
/// - Dota `7.42a`: during Harpoon's forced pull (`0.25s` after use), the caster is NOT stunned
///   (`stunned == false`) and can immediately cast spells (`Storm Bolt`).
/// - `DotaOSS`: `item_runtime/movement.rs:334` applies a `PushKind::Carry` motion that sets `STUNNED`
///   on the Harpoon user (and target), causing `sven.stunned == true` and rejecting spell casts with `[Disabled]`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/item_runtime/movement.rs:334`.
#[test]
fn harpoon_pull_does_not_drop_subsequent_spell_cast() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::item;

    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_sven"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("sven_storm_bolt"), 4)
            .item("item_harpoon")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(500)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(sven).use_item_on(item("item_harpoon"), axe);
    s.advance(0.25.s());

    // Dota 7.42a: Sven is NOT stunned during Harpoon pull (and can cast Storm Bolt freely).
    // DotaOSS sets STUNNED via PushKind::Carry, rejecting subsequent spell casts with [Disabled].
    s.observe(sven).stunned.assert_false();
    s.observe(axe).stunned.assert_false();
}

/// Glimmer's secondary fade starts at spell release even during its initial fade.
#[test]
fn dotaoss_bug_glimmer_cape_cast_while_fading_triggers_secondary_fade() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::item;

    let (mut s, [oracle, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_oracle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("oracle_fates_edict"), 3)
            .item("item_glimmer_cape")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(oracle)
        .use_item_on(item("item_glimmer_cape"), oracle);
    s.advance(133.ms());
    s.hero(oracle).cast_on(ab("oracle_fates_edict"), oracle);
    // Edict's 0.3 s cast point plus the 0.5 s secondary fade ends at tick 9 + 15.
    // Glimmer is still fading at that boundary and hides the wearer afterwards.
    s.advance(800.ms());

    s.observe(oracle).invisible.assert_false();
    s.wait_status(oracle, dotaoss_proto::StatusFlags::INVISIBLE);
}

/// Dota 7.42a slows the target of Harpoon's Draw Forth to minimum speed as the pull lands.
/// `DotaOSS` only moves the two units in `crates/dotaoss_server/src/game/systems/item_runtime/movement.rs:298`.
/// Bug class: missing item debuff.
#[test]
fn dotaoss_bug_harpoon_draw_forth_slows_its_target() {
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [kunkka, axe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).item("item_harpoon").passive(),
        Seat::dire(HeroId::AXE).east(360).passive(),
    ])
    .build();
    s.hero(kunkka).use_item_on("item_harpoon", axe).until_cast();
    s.advance(600.ms());
    s.observe(axe).move_speed.assert_eq(fixed!(100));
}

/// Dota 7.42a has the melee caster attack the enemy pulled by Draw Forth. `DotaOSS` stops at
/// the pull and returns from `crates/dotaoss_server/src/game/systems/item_runtime/movement.rs:307`
/// without ordering the follow-up attack. Bug class: item-specific attack order after a pull.
#[test]
fn dotaoss_bug_harpoon_draw_forth_starts_attacking_after_pull() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [kunkka, axe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .level(12)
            .item("item_harpoon")
            .passive(),
        Seat::dire(HeroId::AXE).east(360).level(15).passive(),
    ])
    .build();
    let hp_before = s.observe(axe).hp;
    s.hero(kunkka).use_item_on("item_harpoon", axe).until_cast();
    s.advance(1.25.s());
    (hp_before - s.observe(axe).hp).assert_gt(0);
}

/// Dota phases the holder during Silver Edge's fade while they are still visible.
/// `crates/dotaoss_server/src/game/systems/stats.rs:4266` gates collision and invisibility on
/// the same fade timer. Rule class is item status activation timing.
#[test]
fn dotaoss_bug_silver_edge_phases_its_user_during_fade() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [axe]) =
        TestServer::arena([Seat::rad(HeroId::AXE).item("item_silver_edge").passive()]).build();
    s.hero(axe).use_item("item_silver_edge").until_cast();
    s.advance(100.ms());
    let fading = s.observe(axe);
    fading.invisible.assert_false();
    fading.phased.assert_true();
}

#[test]
fn swift_blink_cast_toward_the_teams_fountain_moves_closer_to_fountain() {
    use dotaoss_core::DOTA_ID;
    use dotaoss_core::admission::Verdict;
    use dotaoss_core::item_by_key;
    use dotaoss_core::map_of;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Order;
    use dotaoss_proto::Target;
    use dotaoss_proto::Team;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [axe, _]) = arena_all([
        Seat::rad(HeroId::AXE).at(ARENA).item("item_swift_blink"),
        Seat::dire(HeroId::VIPER).at(east(200)),
    ]);
    let swift_blink = item_by_key("item_swift_blink").unwrap();
    let slot = s.view(axe).slot_of(swift_blink).unwrap();
    let from = s.view(axe).pos;
    let home = dotaoss_core::fountain_pos(map_of(DOTA_ID), Team::Radiant);
    let order = Order::Use {
        slot,
        target: Target::Pos(home),
    };
    assert_eq!(
        s.assert_exact_parity(axe, None, order, dotaoss_proto::QueueMode::Now),
        Verdict::Legal
    );
    s.hero(axe).order(order);
    s.advance(400.ms());
    assert!(home.distance_squared(s.view(axe).pos) < home.distance_squared(from));
}

/// Live Dota 7.42a (`build 7029`): all four Blink Daggers (`item_blink`, `item_overwhelming_blink`,
/// `item_swift_blink`, `item_arcane_blink`) require turning into Dota's dynamic `cast_tolerance`
/// cone before teleporting — neither 0-turn instant nor a full 180-degree turn.
/// Axe (`turn_rate = 0.6`, facing East): 0/15 deg = 1 tick, 45 deg = 2 ticks, 90 deg = 3 ticks,
/// 180 deg = 5 ticks; Shadow Fiend (`turn_rate = 0.9`, 180 deg) = 4 ticks.
#[test]
fn blink_daggers_require_turning_into_cast_tolerance_cone() {
    use dotaoss_proto::{HeroId, Vec2};
    use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

    let measure_ticks = |hero: HeroId, item_key: &str, dx: i32, dy: i32| -> u32 {
        let (mut s, [caster, _]) = TestServer::arena([
            Seat::rad(hero).at(ARENA_WEST).level(18).item(item_key),
            Seat::dire(HeroId::LINA).at(arena_east(1200)),
        ])
        .facing_each_other()
        .passive()
        .build();
        let start = s.view(caster).pos;
        let dst = Vec2::from_ints(start.x.to_int() + dx, start.y.to_int() + dy);
        let moved = |s: &TestServer| s.view(caster).pos.distance_squared(start) > 100 * 100 * 65536;
        // `use_item_on` steps the order tick (tick 1); advance 1 tick (33ms at 30 Hz) per iteration.
        s.hero(caster).use_item_on(item_key, dst);
        if moved(&s) {
            return 1;
        }
        for tick in 2..=20u32 {
            s.advance(33.ms());
            if moved(&s) {
                return tick;
            }
        }
        panic!("{hero:?} {item_key} ({dx},{dy}) never blinked within 20 ticks");
    };

    // Standard Blink Dagger across angles on Axe (facing East, turn_rate 0.6):
    // 0° and 15° execute immediately (1 tick), 90° turns into cone (2-3 ticks), 180° turns further (4-6 ticks),
    // strictly slower than 0° and strictly faster than a full 180° turn (~9 ticks at 0.6 turn_rate).
    let t0 = measure_ticks(HeroId::AXE, "item_blink", 600, 0);
    let t15 = measure_ticks(HeroId::AXE, "item_blink", 580, 155);
    let t90 = measure_ticks(HeroId::AXE, "item_blink", 0, 600);
    let t180 = measure_ticks(HeroId::AXE, "item_blink", -600, 0);
    assert_eq!(t0, 1, "0° Blink executes on tick 1 (got {t0})");
    assert_eq!(t15, 1, "15° Blink executes on tick 1 (got {t15})");
    assert!(
        (2..=4).contains(&t90),
        "90° Blink on Axe must take 2..=4 ticks (live 7029: 3, got {t90})"
    );
    assert!(
        (4..=6).contains(&t180) && t180 > t90,
        "180° Blink on Axe must turn into cone (live 7029: 5, got {t180})"
    );

    // All three upgraded Blink Daggers match standard Blink Dagger on Axe at 180°.
    for upgraded in [
        "item_overwhelming_blink",
        "item_swift_blink",
        "item_arcane_blink",
    ] {
        assert_eq!(
            measure_ticks(HeroId::AXE, upgraded, -600, 0),
            t180,
            "{upgraded} 180° turn ticks must match item_blink ({t180})"
        );
    }

    // Higher turn_rate hero (Shadow Fiend 0.9 vs Axe 0.6) blinks 180° strictly faster (live 7029: 4 vs 5).
    let sf_180 = measure_ticks(HeroId::SHADOW_FIEND, "item_blink", -600, 0);
    assert!(
        sf_180 < t180 && (3..=5).contains(&sf_180),
        "Shadow Fiend (turn_rate 0.9) 180° Blink must be faster than Axe (live 4 vs 5, got {sf_180} vs {t180})"
    );
}

/// Sven with `item`, a second into the Dream Coil of a Puck.
fn sven_in_a_dream_coil(item: &str) -> (TestServer, SeatHandle) {
    let (mut s, [puck, sven]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(20)
            .learn(AbilityId::DREAM_COIL, 3),
        Seat::dire(HeroId::SVEN)
            .east(600)
            .level(20)
            .item(item)
            .item("item_heart")
            .facing(arena_east(2000)),
    ])
    .passive()
    .build();
    s.hero(puck).refresh_hero(true, true);
    s.hero(sven).refresh_hero(true, true);
    s.advance(500.ms());
    s.hero(puck)
        .cast_on(AbilityId::DREAM_COIL, arena_east(600))
        .until_cast();
    s.advance(1.s());
    s.observe(sven)
        .has_effect(EffectId::DREAM_COIL)
        .assert_true();
    (s, sven)
}

#[test]
#[ignore = "pv3 RED: Force Staff moves a hero in a Dream Coil"]
fn force_staff_does_not_move_a_hero_in_a_dream_coil() {
    let (mut s, sven) = sven_in_a_dream_coil("item_force_staff");
    s.hero(sven)
        .try_use_item_on("item_force_staff", sven)
        .allow_rejected();
    s.advance(800.ms());
    s.observe(sven).pos.assert_eq(arena_east(600));
}

#[test]
#[ignore = "pv3 RED: Hurricane Pike pushes its bearer in a Dream Coil"]
fn hurricane_pike_does_not_push_its_bearer_in_a_dream_coil() {
    let (mut s, sven) = sven_in_a_dream_coil("item_hurricane_pike");
    s.hero(sven)
        .try_use_item_on("item_hurricane_pike", sven)
        .allow_rejected();
    s.advance(800.ms());
    s.observe(sven).pos.assert_eq(arena_east(600));
}
