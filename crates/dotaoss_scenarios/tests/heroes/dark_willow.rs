//! End-to-end causal tests for Dark Willow.

use dotaoss_proto::{
    AbilityId as Ab, Attribute, ControlKind, EffectId as Ef, HeroId, ItemId, ModifierSpec,
    StatusFlags, TalentSlot, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TestServer, arena_east, dist_units, east,
};

use dotaoss_scenarios::helpers::{
    ab_dmg, assert_cast_on_refused, assert_cast_refused, duel, fx, pvs_pudge, vs_pudge,
};

fn pdw(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    pvs_pudge(HeroId::DARK_WILLOW, dx, lvl, skills)
}

#[test]
fn dark_willow_l1_stats_pixie_dust_and_linked_terrorize_bedlam() {
    let (mut s, [d, _]) = vs_pudge(HeroId::DARK_WILLOW, 500, 1, &[]);
    let v = s.view(d);
    let a = v.attributes;
    assert_eq!(
        (
            v.primary,
            a.strength,
            a.agility,
            a.intelligence,
            v.move_speed,
            v.attack_range,
            v.ability_level(Ab::PIXIE_DUST)
        ),
        (
            Some(Attribute::Intelligence),
            fx(19),
            fx(18),
            fx(22),
            fx(290),
            fx(475),
            Some(1)
        )
    );

    // Bedlam cannot be raised directly; learning Terrorize raises Bedlam in lockstep.
    s.hero(d).level(6);
    assert_eq!(s.view(d).ability(Ab::BEDLAM).learnable, Some(false));
    s.hero(d)
        .skills(&[
            (Ab::BRAMBLE_MAZE, 1),
            (Ab::SHADOW_REALM, 1),
            (Ab::CURSED_CROWN, 1),
        ])
        .learn_ability_order(Ab::TERRORIZE);
    assert_eq!(s.view(d).ability_level(Ab::BEDLAM), Some(1));

    // Pixie Dust: +20% regen normally, 2x during Shadow Realm, 0% when Broken.
    let (n_hp, n_mp) = (s.view(d).hp_regen, s.view(d).mana_regen);
    s.hero(d).cast(Ab::SHADOW_REALM).until_cast();
    let (r_hp, r_mp) = (s.view(d).hp_regen, s.view(d).mana_regen);
    s.wait_effect_end(d, Ef::SHADOW_REALM_BUFF);
    s.apply_silver_edge_break(d);
    let (b_hp, b_mp) = (s.view(d).hp_regen, s.view(d).mana_regen);
    for (n, r, b) in [(n_hp, r_hp, b_hp), (n_mp, r_mp, b_mp)] {
        // Apply Pixie Dust to the per-frame grant before projecting a full second.
        assert_eq!(n.raw, (b.raw / 30 * 120 / 100) * 30);
        assert_eq!(r.raw, b.raw * 2);
    }
}

#[test]
fn bramble_maze_bushes_root_dot_bkb_and_l20_cooldown_talent() {
    let center = arena_east(300);
    let (mut s, [d, foe]) = pdw(500, 7, &[(Ab::BRAMBLE_MAZE, 4)]);
    let m1 = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::BRAMBLE_MAZE, center)
        .until_effect(foe, Ef::BRAMBLE_MAZE_ROOT);
    assert!(s.view(foe).is_rooted());
    s.advance(1.4.s());
    assert!(ab_dmg(&s, d, m1, foe, Ab::BRAMBLE_MAZE) > 50);

    // L20L (-7s CD: 22s -> 15s).
    s.hero(d)
        .level(20)
        .talent(TalentSlot(4))
        .refresh_hero(true, true)
        .cast_on(Ab::BRAMBLE_MAZE, center)
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(d).ability_cooldown_remaining(Ab::BRAMBLE_MAZE),
        15.s(),
        "L20L CD"
    );

    // BKB: Bramble Maze damages with dormant root, then roots once BKB expires.
    let (mut s2, [d2, f2]) = pdw(500, 7, &[(Ab::BRAMBLE_MAZE, 4)]);
    s2.hero(f2).spell_immune(1.3.s());
    let m2 = s2.checkpoint();
    s2.hero(d2)
        .cast_on(Ab::BRAMBLE_MAZE, center)
        .until_effect(f2, Ef::BRAMBLE_MAZE_ROOT);
    assert!(!s2.view(f2).is_rooted());
    s2.advance(0.6.s());
    assert!(s2.events_for(d2).since(m2).damaged(f2).any());
    s2.wait_status(f2, StatusFlags::ROOTED);
}

#[test]
fn shadow_realm_untargetable_ramping_damage_scepter_and_disjoint() {
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(7)
            .learn(Ab::SHADOW_REALM, 4)
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(700)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();
    let r0 = s.view(d).attack_range;
    s.hero(d)
        .control(d, ControlKind::Disarm, 3.1.s())
        .cast(Ab::SHADOW_REALM)
        .until_cast();
    assert!(
        s.view(d).is_untargetable()
            && !s.view(d).is_phased()
            && s.view(d).attack_range == r0 + fx(600)
    );
    let m0 = s.checkpoint();
    s.hero(foe).attack(d);
    s.advance(0.5.s());
    assert!(s.view(d).is_phased());
    assert_eq!(
        s.events_for(d)
            .since(m0)
            .damaged(d)
            .by_source_seat(foe)
            .total(),
        0
    );

    // Wait 3.0s full ramp, attack ends Shadow Realm; Scepter preserves Shadow Realm on attack.
    s.wait_status_end(d, StatusFlags::DISARMED);
    assert!(s.view(d).is_untargetable());
    let m1 = s.checkpoint();
    s.hero(d).attack(foe);
    s.wait_until(2.s(), "full SR attack", |s| {
        s.events_for(d)
            .since(m1)
            .damaged(foe)
            .by_source_seat(d)
            .total()
            > 170
    });
    assert!(!s.view(d).is_untargetable());
    s.hero(d).hold();

    s.hero(d)
        .scepter()
        .refresh_hero(true, true)
        .cast(Ab::SHADOW_REALM)
        .until_cast();
    s.advance(1.5.s());
    let m2 = s.checkpoint();
    s.hero(d).attack(foe);
    s.wait_until(2.s(), "Scepter SR attack", |s| {
        s.events_for(d)
            .since(m2)
            .damaged(foe)
            .by_source_seat(d)
            .total()
            > 80
    });
    assert!(s.view(d).is_untargetable());

    // Disjointing Shadow Realm attack leaves NO bonus damage on next attack.
    let (mut s2, [d2, f2]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(7)
            .learn(Ab::SHADOW_REALM, 4)
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .item(ItemId::BLINK_DAGGER)
            .passive(),
    ])
    .build();
    s2.hero(d2)
        .control(d2, ControlKind::Disarm, 3.1.s())
        .cast(Ab::SHADOW_REALM)
        .until_cast();
    s2.wait_status_end(d2, StatusFlags::DISARMED);
    s2.hero(d2).attack(f2);
    s2.wait_until(1.5.s(), "SR shot in flight", |s| {
        !s.view_of(d2).projectiles.is_empty()
    });
    s2.hero(d2).hold();
    s2.hero(f2)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(850));
    s2.advance(0.6.s());
    s2.hero(f2).at(arena_east(300)).hold();
    let dmg = s2.hero(d2).attack(f2).until_hit_on(f2).damage_on(f2);
    assert!(dmg > 0 && dmg < 100, "dmg={dmg}");
}

#[test]
fn cursed_crown_delayed_stun_status_resist_linkens_and_shard_brambles() {
    let mid = Vec2::from_ints(7000, 7000);
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .at(mid)
            .level(7)
            .skills(&[(Ab::BRAMBLE_MAZE, 2), (Ab::CURSED_CROWN, 4)])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .at(east(mid, 400))
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // 1. Base 4.0s delay; 2. 25% SR leaves the countdown at 4.0s (Dota resists the stun it ends in, not the countdown);
    // 3. Linken's blocks; 4. Shard -1.5s CD & early-dispel brambles.
    s.hero(d).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.expect_effect(foe, Ef::CURSED_CROWN);
    s.advance(2.s());
    assert!(!s.view(foe).is_stunned());
    s.wait_status(foe, StatusFlags::STUNNED);
    s.wait_status_end(foe, StatusFlags::STUNNED);

    s.hero(d).apply_modifier(
        foe,
        ModifierSpec {
            status_resist: 2500,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::CURSED_CROWN, foe)
        .until_cast();
    s.advance(3.7.s());
    assert!(!s.view(foe).is_stunned());
    s.wait_for_status(foe, StatusFlags::STUNNED, 0.5.s());
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(d)
        .clear_modifiers(foe)
        .control(foe, ControlKind::Disarm, 30.s());

    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::CURSED_CROWN, foe)
        .until_cast();
    s.expect_no_effect(foe, Ef::CURSED_CROWN);

    s.hero(d)
        .shard()
        .refresh_hero(true, true)
        .cast_on(Ab::CURSED_CROWN, foe)
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(d).ability_cooldown_remaining(Ab::CURSED_CROWN),
        9.5.s(),
        "Shard CD"
    );
    s.expect_effect(foe, Ef::CURSED_CROWN);
    let center = s.view(foe).pos;
    s.activate_lotus(foe);
    s.hero(foe).hold();
    s.wait_effect_end(foe, Ef::CURSED_CROWN);
    s.hero(foe).at(east(center, 175)).hold();
    s.wait_effect(foe, Ef::BRAMBLE_MAZE_ROOT);
}

#[test]
fn bedlam_and_terrorize_mutually_exclusive_fountain_fear_and_reset() {
    let (mut s, [d, foe]) = pdw(200, 25, &[(Ab::TERRORIZE, 3)]);
    s.hero(d).talent(TalentSlot(6));
    s.hero(foe).item(ItemId::HEART);

    let m1 = s.checkpoint();
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.expect_effect(d, Ef::DARK_WILLOW_BEDLAM);
    let fpos = s.view(foe).pos;
    assert_cast_on_refused(&mut s, d, Ab::TERRORIZE, fpos, 0.3.s());
    s.advance(1.1.s());
    assert!(ab_dmg(&s, d, m1, foe, Ab::BEDLAM) > 200);
    s.wait_effect_end(d, Ef::DARK_WILLOW_BEDLAM);

    let dire_f = s.map_fountains()[1];
    let (d0, m2, fpos2) = (
        dist_units(s.view(foe).pos, dire_f),
        s.checkpoint(),
        s.view(foe).pos,
    );
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::TERRORIZE, fpos2)
        .until_cast();
    assert_cast_refused(&mut s, d, Ab::BEDLAM, 0.3.s());
    s.wait_effect(foe, Ef::DARK_WILLOW_FEAR);
    s.advance(0.5.s());
    assert!(
        ab_dmg(&s, d, m2, foe, Ab::TERRORIZE) > 250 && dist_units(s.view(foe).pos, dire_f) < d0
    );

    s.hero(d).reset_hero();
    s.expect_no_effect(d, Ef::DARK_WILLOW_BEDLAM);
    s.expect_no_effect(d, Ef::SHADOW_REALM_BUFF);
}

#[test]
fn dark_willow_terrorize_already_in_flight_survives_caster_death() {
    let (mut s, [d, axe]) = duel(
        HeroId::DARK_WILLOW,
        HeroId::AXE,
        750,
        6,
        &[(Ab::TERRORIZE, 1)],
    );
    let pos = s.view(axe).pos;
    s.hero(d).cast_on(Ab::TERRORIZE, pos).until_cast();
    s.expect_no_effect(axe, Ef::DARK_WILLOW_FEAR);
    s.hero(d).suicide();
    assert!(!s.is_alive(d));
    s.wait_effect(axe, Ef::DARK_WILLOW_FEAR);
}

#[test]
fn dark_willow_bramble_maze_reveals_rooted_invisible_enemy() {
    let (center, target) = (arena_east(150), arena_east(350));
    let (mut s, [d, bh]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::DARK_WILLOW)
                .at(ARENA_WEST)
                .learn(Ab::BRAMBLE_MAZE, 1),
            SeatSpec::dire(HeroId::BOUNTY_HUNTER)
                .at(target)
                .learn(Ab::SHADOW_WALK, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[d, bh], 15.s());
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.advance(2.s());
    s.hero(bh).at(target).hold();
    assert!(s.view(bh).is_invisible() && s.entity_of(d, bh).is_none());

    s.hero(d)
        .face_toward(center)
        .cast_on(Ab::BRAMBLE_MAZE, center)
        .until_effect(bh, Ef::BRAMBLE_MAZE_ROOT);
    assert!(s.entity_of(d, bh).is_some());
}

#[test]
fn dark_willow_shadow_realm_blocks_ally_ability_and_item_targeting() {
    let (mut s, [d, lich, _]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .learn(Ab::SHADOW_REALM, 1)
            .item("item_glimmer_cape"),
        Seat::rad(HeroId::LICH)
            .east(180)
            .learn(Ab::FROST_SHIELD, 1)
            .item("item_glimmer_cape"),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    s.hero(d)
        .cast(Ab::SHADOW_REALM)
        .until_effect(d, Ef::SHADOW_REALM_BUFF);
    s.hero(lich)
        .try_cast_on(Ab::FROST_SHIELD, d)
        .allow_rejected();
    s.advance(0.5.s());
    s.expect_no_effect(d, Ef::LICH_FROST_SHIELD);

    s.hero(lich)
        .try_use_item_on("item_glimmer_cape", d)
        .allow_rejected();
    s.advance(200.ms());
    s.expect_no_effect(d, Ef::GLIMMER_CAPE_FADE);
    s.hero(d)
        .use_item_on("item_glimmer_cape", d)
        .until_effect(d, Ef::GLIMMER_CAPE_FADE);
}

#[test]
fn dark_willow_pixie_dust_empowers_inside_ringmaster_escape_act() {
    let (mut s, [d, rm, _]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .learn(Ab::SHADOW_REALM, 1)
            .item("item_ring_of_tarrasque"),
        Seat::rad(HeroId::RINGMASTER)
            .east(180)
            .learn(Ab::ESCAPE_ACT, 1),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let base = s.view(d).hp_regen;
    s.hero(d)
        .cast(Ab::SHADOW_REALM)
        .until_effect(d, Ef::SHADOW_REALM_BUFF);
    let realm = s.view(d).hp_regen;
    assert!(realm > base);
    s.wait_effect_end(d, Ef::SHADOW_REALM_BUFF);
    assert_eq!(s.view(d).hp_regen, base);
    s.hero(rm)
        .face_toward(d)
        .cast_on(Ab::ESCAPE_ACT, d)
        .until_effect(d, Ef::RINGMASTER_ESCAPE_ACT);
    assert_eq!(s.view(d).hp_regen, realm);
}

#[test]
fn dark_willow_terrorize_sets_silenced_muted_disarmed() {
    let (mut s, [dw, axe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(18)
            .learn(Ab::TERRORIZE, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(240).level(15),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(dw).cast_on(Ab::TERRORIZE, arena_east(240));
    s.advance(1.6.s());

    s.observe(axe).silenced.assert_true();
    s.observe(axe).muted.assert_true();
    s.observe(axe).disarmed.assert_true();
}

/// Dota applies phasing when Shadow Realm finishes fading.
/// `crates/dotaoss_server/src/game/systems/dark_willow.rs:306` applies it immediately.
/// Rule class is status activation timing.
#[test]
fn dotaoss_bug_shadow_realm_grants_phasing_after_its_fade() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [willow]) = TestServer::arena([Seat::rad(HeroId::DARK_WILLOW)
        .learn(Ab::SHADOW_REALM, 1)
        .passive()])
    .build();
    s.hero(willow).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(100.ms());
    s.observe(willow).phased.assert_false();
}
