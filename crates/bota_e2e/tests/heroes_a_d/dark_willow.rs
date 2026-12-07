//! End-to-end causal tests for Dark Willow.

use bota_proto::{
    AbilityId as Ab, Attribute, ControlKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    ModifierSpec, StatusFlags, TalentSlot,
};
use bota_testkit::{ARENA_WEST, TestServer, dist_units, east, secs};

#[test]
fn dark_willow_l1_stats_pixie_dust_and_linked_terrorize_bedlam() {
    let (mut s, [dw, foe]) = TestServer::arena_duel_at(HeroId::DARK_WILLOW, HeroId::PUDGE, 500);
    s.hero(dw).hold();
    s.hero(foe).hold();

    let v = s.view(dw);
    assert_eq!(v.primary, Some(Attribute::Intelligence));
    assert_eq!(v.attributes.strength, Fixed::from_int(19));
    assert_eq!(v.attributes.agility, Fixed::from_int(18));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(22));
    assert_eq!(v.move_speed, Fixed::from_int(290));
    assert_eq!(v.attack_range, Fixed::from_int(475));
    assert_eq!(v.ability_level(Ab::PIXIE_DUST), Some(1));

    // Bedlam cannot be raised directly; learning Terrorize raises Bedlam in lockstep!
    s.hero(dw).level(6);
    assert_eq!(s.view(dw).ability(Ab::BEDLAM).learnable, Some(false));
    s.hero(dw)
        .learn(Ab::BRAMBLE_MAZE, 1)
        .learn(Ab::SHADOW_REALM, 1)
        .learn(Ab::CURSED_CROWN, 1)
        .learn_ability_order(Ab::TERRORIZE);
    assert_eq!(s.view(dw).ability_level(Ab::BEDLAM), Some(1));

    // Pixie Dust: +20% regen normally, +100% (2x) during Shadow Realm untargetable, 0% when Broken!
    let (normal_hp, normal_mp) = (s.view(dw).hp_regen, s.view(dw).mana_regen);
    s.hero(dw).cast(Ab::SHADOW_REALM).until_cast();
    let (realm_hp, realm_mp) = (s.view(dw).hp_regen, s.view(dw).mana_regen);
    s.wait_for_effect_end(dw, Ef::SHADOW_REALM_BUFF, secs(6.0));
    s.apply_silver_edge_break(dw);
    let (broken_hp, broken_mp) = (s.view(dw).hp_regen, s.view(dw).mana_regen);
    for (norm, realm, brk) in [
        (normal_hp, realm_hp, broken_hp),
        (normal_mp, realm_mp, broken_mp),
    ] {
        assert!(
            (norm.raw - brk.raw * 120 / 100).abs() <= 64,
            "norm={norm}, brk={brk}"
        );
        assert!(
            (realm.raw - brk.raw * 2).abs() <= 64,
            "realm={realm}, brk={brk}"
        );
    }
}

#[test]
fn bramble_maze_bushes_root_dot_bkb_and_l20_cooldown_talent() {
    let (mut s, [dw, foe]) = TestServer::arena_duel_at(HeroId::DARK_WILLOW, HeroId::PUDGE, 500);
    s.hero(dw)
        .level(7)
        .learn(Ab::BRAMBLE_MAZE, 4)
        .control(dw, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();

    // Place foe directly on inner cardinal bush (+200 X from center).
    let center = east(ARENA_WEST, 300);
    s.hero(foe).at(east(center, 200)).hold();
    let m1 = s.checkpoint();
    s.hero(dw).cast_on(Ab::BRAMBLE_MAZE, center).until_cast();
    s.wait_for_effect(foe, Ef::BRAMBLE_MAZE_ROOT, secs(1.2));
    assert!(s.view(foe).is_rooted());
    s.advance(secs(1.4));
    assert!(
        s.events_for(dw)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BRAMBLE_MAZE))
            .total()
            > 50
    );

    // L20L (-7s CD: 22s -> 15s).
    s.hero(dw)
        .level(20)
        .talent(TalentSlot(4))
        .refresh_hero(true, true);
    s.hero(dw).cast_on(Ab::BRAMBLE_MAZE, center).until_cast();
    let cd = s.ticks_to_dur(s.view(dw).ability(Ab::BRAMBLE_MAZE).cooldown_left);
    assert!(
        (cd.as_secs_f64() - 15.0).abs() < 0.25,
        "L20L Bramble CD 15s, got {cd:?}"
    );

    // BKB: Bramble Maze damages BKB'd enemy with dormant root, then roots once BKB expires!
    let (mut s2, [dw2, foe2]) = TestServer::arena_duel_at(HeroId::DARK_WILLOW, HeroId::PUDGE, 500);
    s2.hero(dw2)
        .level(7)
        .learn(Ab::BRAMBLE_MAZE, 4)
        .control(dw2, ControlKind::Disarm, secs(30.0))
        .hold();
    let c2 = east(ARENA_WEST, 300);
    s2.hero(foe2)
        .at(east(c2, 200))
        .spell_immune(secs(1.3))
        .control(foe2, ControlKind::Disarm, secs(30.0))
        .hold();
    let m2 = s2.checkpoint();
    s2.hero(dw2).cast_on(Ab::BRAMBLE_MAZE, c2).until_cast();
    s2.wait_for_effect(foe2, Ef::BRAMBLE_MAZE_ROOT, secs(1.0));
    assert!(!s2.view(foe2).is_rooted(), "root dormant under BKB");
    s2.advance(secs(0.6));
    assert!(s2.events_for(dw2).since(m2).damaged(foe2).total() > 0);
    s2.wait_for_status(foe2, StatusFlags::ROOTED, secs(1.5));
}

#[test]
fn shadow_realm_untargetable_ramping_damage_scepter_and_disjoint() {
    let (mut s, [dw, foe]) = TestServer::arena_duel_at(HeroId::DARK_WILLOW, HeroId::PUDGE, 700);
    s.hero(dw).level(7).learn(Ab::SHADOW_REALM, 4).hold();
    s.hero(foe)
        .item(ItemId::HEART)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();
    let base_range = s.view(dw).attack_range;

    s.hero(dw).control(dw, ControlKind::Disarm, secs(3.1));
    s.hero(dw).cast(Ab::SHADOW_REALM).until_cast();
    assert!(s.view(dw).is_untargetable());
    assert!(s.view(dw).is_phased());
    assert_eq!(s.view(dw).attack_range, base_range + Fixed::from_int(600));
    let m_ut = s.checkpoint();
    s.hero(foe).attack(dw);
    s.advance(secs(0.5));
    assert_eq!(
        s.events_for(dw)
            .since(m_ut)
            .damaged(dw)
            .by_source_seat(foe)
            .total(),
        0,
        "untargetable Dark Willow cannot be attacked"
    );

    // Wait for full 3.0s ramp while disarmed (so DW never breaks Shadow Realm early), then attack!
    s.wait_for_status_end(dw, StatusFlags::DISARMED, secs(3.5));
    assert!(
        s.view(dw).is_untargetable(),
        "Shadow Realm still active at full ramp"
    );
    let m1 = s.checkpoint();
    s.hero(dw).attack(foe);
    s.wait_until(secs(2.0), "full-charge Shadow Realm attack lands", |s| {
        s.events_for(dw)
            .since(m1)
            .damaged(foe)
            .by_source_seat(dw)
            .total()
            > 170
    });
    assert!(!s.view(dw).is_untargetable());
    s.hero(dw).hold();

    // With Scepter, attacking does NOT end Shadow Realm!
    s.hero(dw)
        .scepter()
        .refresh_hero(true, true)
        .cast(Ab::SHADOW_REALM)
        .until_cast();
    s.advance(secs(1.5));
    let m2 = s.checkpoint();
    s.hero(dw).attack(foe);
    s.wait_until(secs(2.0), "Scepter Shadow Realm attack lands", |s| {
        s.events_for(dw)
            .since(m2)
            .damaged(foe)
            .by_source_seat(dw)
            .total()
            > 80
    });
    assert!(
        s.view(dw).is_untargetable(),
        "Scepter preserves Shadow Realm on attack"
    );

    // Disjointing Shadow Realm attack leaves NO bonus damage on the next attack!
    let (mut s2, [dw2, foe2]) = TestServer::arena_duel_at(HeroId::DARK_WILLOW, HeroId::PUDGE, 450);
    s2.hero(dw2)
        .level(7)
        .learn(Ab::SHADOW_REALM, 4)
        .control(dw2, ControlKind::Disarm, secs(3.1))
        .hold();
    s2.hero(foe2)
        .item(ItemId::BLINK_DAGGER)
        .control(foe2, ControlKind::Disarm, secs(30.0))
        .hold();
    s2.hero(dw2).cast(Ab::SHADOW_REALM).until_cast();
    s2.wait_for_status_end(dw2, StatusFlags::DISARMED, secs(3.5));
    s2.hero(dw2).attack(foe2);
    s2.wait_until(secs(1.5), "Shadow Realm projectile in flight", |s| {
        !s.view_of(dw2).projectiles.is_empty()
    });
    s2.hero(dw2).hold();
    s2.hero(foe2)
        .use_item_on(ItemId::BLINK_DAGGER, east(ARENA_WEST, 850));
    s2.advance(secs(0.6));
    // Next plain attack deals <100 total damage (Shadow Realm charge was spent on disjointed missile).
    s2.hero(foe2).at(east(ARENA_WEST, 300)).hold();
    let m3 = s2.checkpoint();
    s2.hero(dw2).attack(foe2);
    s2.wait_until(secs(2.0), "next plain attack lands", |s| {
        s.events_for(dw2)
            .since(m3)
            .damaged(foe2)
            .by_source_seat(dw2)
            .total()
            > 0
    });
    let dmg = s2
        .events_for(dw2)
        .since(m3)
        .damaged(foe2)
        .by_source_seat(dw2)
        .total();
    assert!(
        dmg > 0 && dmg < 100,
        "disjointed SR leaves no bonus on next hit: {dmg}"
    );
}

#[test]
fn cursed_crown_delayed_stun_status_resist_linkens_and_shard_brambles() {
    let mid = bota_proto::Vec2::from_ints(7000, 7000);
    let (mut s, [dw, foe]) = TestServer::arena_duel_at(HeroId::DARK_WILLOW, HeroId::PUDGE, 400);
    s.hero(dw)
        .at(mid)
        .level(7)
        .learn(Ab::BRAMBLE_MAZE, 2)
        .learn(Ab::CURSED_CROWN, 4)
        .control(dw, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe)
        .at(east(mid, 400))
        .item(ItemId::HEART)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();

    // 1. Base 4.0s delay -> not stunned at 2s, stunned after 4s.
    s.hero(dw).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    assert!(s.view(foe).has_effect(Ef::CURSED_CROWN));
    s.advance(secs(2.0));
    assert!(!s.view(foe).is_stunned());
    s.wait_for_status(foe, StatusFlags::STUNNED, secs(2.5));
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(3.5));

    // 2. Status resistance (25%) shortens 4.0s countdown to 3.0s and detonates right on expiry!
    s.hero(dw).apply_modifier(
        foe,
        ModifierSpec {
            status_resist: 2500,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    s.hero(dw)
        .refresh_hero(true, true)
        .cast_on(Ab::CURSED_CROWN, foe)
        .until_cast();
    s.advance(secs(2.85));
    assert!(!s.view(foe).is_stunned());
    s.wait_for_status(foe, StatusFlags::STUNNED, secs(0.4));
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(3.0));
    s.hero(dw).clear_modifiers(foe);
    s.hero(dw).control(foe, ControlKind::Disarm, secs(30.0));

    // 3. Linken's Sphere blocks Cursed Crown.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(dw)
        .refresh_hero(true, true)
        .cast_on(Ab::CURSED_CROWN, foe)
        .until_cast();
    assert!(!s.view(foe).has_effect(Ef::CURSED_CROWN));

    // 4. Shard: -1.5s CD (11s -> 9.5s) & spawns 4 brambles on early dispel (roots nearby enemy)!
    s.hero(dw)
        .shard()
        .refresh_hero(true, true)
        .cast_on(Ab::CURSED_CROWN, foe)
        .until_cast();
    let cd = s.ticks_to_dur(s.view(dw).ability(Ab::CURSED_CROWN).cooldown_left);
    assert!(
        (cd.as_secs_f64() - 9.5).abs() < 0.25,
        "Shard Cursed Crown CD 9.5s, got {cd:?}"
    );
    assert!(s.view(foe).has_effect(Ef::CURSED_CROWN));
    let center = s.view(foe).pos;
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed()
        .hold();
    s.wait_for_effect_end(foe, Ef::CURSED_CROWN, secs(1.0));
    // Walk foe onto one of the 4 Shard brambles (+175u) -> gets rooted!
    s.hero(foe).at(east(center, 175)).hold();
    s.wait_for_effect(foe, Ef::BRAMBLE_MAZE_ROOT, secs(1.5));
}

#[test]
fn bedlam_and_terrorize_mutually_exclusive_fountain_fear_and_reset() {
    let (mut s, [dw, foe]) = TestServer::arena_duel_at(HeroId::DARK_WILLOW, HeroId::PUDGE, 200);
    s.hero(dw)
        .level(25)
        .learn(Ab::TERRORIZE, 3)
        .talent(TalentSlot(6)) // L25L +500 Terrorize impact damage
        .control(dw, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe)
        .item(ItemId::HEART)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();

    // Bedlam zaps nearby enemy & blocks Terrorize while active.
    let m1 = s.checkpoint();
    s.hero(dw).cast(Ab::BEDLAM).until_cast();
    assert!(s.view(dw).has_effect(Ef::DARK_WILLOW_BEDLAM));
    let m_ex1 = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(dw).cast_on(Ab::TERRORIZE, __v1);
    s.advance(secs(0.3));
    s.events_for(dw)
        .since(m_ex1)
        .casts()
        .by_seat(dw)
        .ability(Ab::TERRORIZE)
        .assert_none();
    s.advance(secs(1.1));
    assert!(
        s.events_for(dw)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BEDLAM))
            .total()
            > 200
    );
    s.wait_for_effect_end(dw, Ef::DARK_WILLOW_BEDLAM, secs(6.0));

    // Terrorize blocks Bedlam while wisp is out, deals L25L 500 Magical impact, and fears toward Dire fountain!
    let dire_fountain = s.map_fountains()[1];
    let dist0 = dist_units(s.view(foe).pos, dire_fountain);
    let m2 = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(dw)
        .refresh_hero(true, true)
        .cast_on(Ab::TERRORIZE, __v1)
        .until_cast();
    let m_ex2 = s.checkpoint();
    s.hero(dw).cast(Ab::BEDLAM);
    s.advance(secs(0.3));
    s.events_for(dw)
        .since(m_ex2)
        .casts()
        .by_seat(dw)
        .ability(Ab::BEDLAM)
        .assert_none();
    s.wait_for_effect(foe, Ef::DARK_WILLOW_FEAR, secs(2.0));
    s.advance(secs(0.5));
    assert!(
        s.events_for(dw)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::TERRORIZE))
            .total()
            > 250
    );
    assert!(dist_units(s.view(foe).pos, dire_fountain) < dist0);

    // ResetHero cleans all Dark Willow state cleanly.
    s.hero(dw).reset_hero();
    assert!(!s.view(dw).has_effect(Ef::DARK_WILLOW_BEDLAM));
    assert!(!s.view(dw).has_effect(Ef::SHADOW_REALM_BUFF));
}

#[test]
fn dark_willow_terrorize_already_in_flight_survives_caster_death() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dw, axe]) = TestServer::arena_duel_at(HeroId::DARK_WILLOW, HeroId::AXE, 750);
    s.hero(dw).level(6).learn(AbilityId::TERRORIZE, 1);
    let pos = s.view(axe).pos;
    s.hero(dw).cast_on(AbilityId::TERRORIZE, pos).until_cast();
    assert!(!s.view(axe).has_effect(EffectId::DARK_WILLOW_FEAR));
    s.hero(dw).suicide();
    assert!(!s.is_alive(dw));
    s.wait_for_effect(axe, EffectId::DARK_WILLOW_FEAR, secs(1.5));
}

/// S11-01: Bramble Maze provides True Sight over rooted invisible enemies.
#[test]
fn dark_willow_bramble_maze_reveals_rooted_invisible_enemy() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let maze_center = Vec2::from_ints(8150, 5000);
    let target_pos = Vec2::from_ints(8350, 5000);
    let (mut s, [dw, bh]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::DARK_WILLOW)
                .at(ARENA_WEST)
                .learn(AbilityId::BRAMBLE_MAZE, 1),
            SeatSpec::dire(HeroId::BOUNTY_HUNTER)
                .at(target_pos)
                .learn(AbilityId::SHADOW_WALK, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[dw, bh], secs(15.0));

    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.advance(secs(2.0));
    s.hero(bh).at(target_pos).hold();
    assert!(s.view(bh).is_invisible());
    assert!(s.entity_of(dw, bh).is_none());

    s.hero(dw).face_toward(maze_center);
    s.hero(dw)
        .cast_on(AbilityId::BRAMBLE_MAZE, maze_center)
        .until_cast();
    s.wait_for_effect(bh, EffectId::BRAMBLE_MAZE_ROOT, secs(2.0));
    assert!(
        s.entity_of(dw, bh).is_some(),
        "Bramble Maze must provide True Sight over rooted invisible enemies"
    );
}

/// S11-02: Shadow Realm blocks ally ability and item targeting while allowing self-targeting.
#[test]
fn dark_willow_shadow_realm_blocks_ally_ability_and_item_targeting() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [dw, lich, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_WILLOW)
                .at(ARENA_WEST)
                .learn(AbilityId::SHADOW_REALM, 1)
                .item("item_glimmer_cape"),
            SeatSpec::radiant(HeroId::LICH)
                .at(Vec2::from_ints(8180, 5000))
                .learn(AbilityId::FROST_SHIELD, 1)
                .item("item_glimmer_cape"),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9200, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[dw, lich, axe], secs(15.0));

    s.hero(dw).cast(AbilityId::SHADOW_REALM).until_cast();
    s.wait_for_effect(dw, EffectId::SHADOW_REALM_BUFF, secs(0.5));

    let _ = s.hero(lich).try_cast_on(AbilityId::FROST_SHIELD, dw);
    s.advance(secs(0.5));
    assert!(!s.view(dw).has_effect(EffectId::LICH_FROST_SHIELD));

    let _ = s.hero(lich).try_use_item_on("item_glimmer_cape", dw);
    s.advance(ms(200));
    assert!(!s.view(dw).has_effect(EffectId::GLIMMER_CAPE_FADE));

    // Self-casting Glimmer Cape during Shadow Realm remains allowed.
    s.hero(dw).use_item_on("item_glimmer_cape", dw).until_cast();
    s.wait_for_effect(dw, EffectId::GLIMMER_CAPE_FADE, secs(0.5));
}

/// S11-03: Pixie Dust empowers to 100% whenever Dark Willow becomes untargetable (Escape Act).
#[test]
fn dark_willow_pixie_dust_empowers_inside_ringmaster_escape_act() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dw, rm, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_WILLOW)
                .at(ARENA_WEST)
                .learn(AbilityId::SHADOW_REALM, 1)
                .item("item_ring_of_tarrasque"),
            SeatSpec::radiant(HeroId::RINGMASTER)
                .at(Vec2::from_ints(8180, 5000))
                .learn(AbilityId::ESCAPE_ACT, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9200, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[dw, rm, axe], secs(20.0));

    let baseline_regen = s.view(dw).hp_regen;
    s.hero(dw).cast(AbilityId::SHADOW_REALM).until_cast();
    s.wait_for_effect(dw, EffectId::SHADOW_REALM_BUFF, secs(0.5));
    let realm_regen = s.view(dw).hp_regen;
    assert!(realm_regen > baseline_regen);

    s.wait_for_effect_end(dw, EffectId::SHADOW_REALM_BUFF, secs(6.0));
    assert_eq!(s.view(dw).hp_regen, baseline_regen);

    s.hero(rm).face_toward(dw);
    s.hero(rm).cast_on(AbilityId::ESCAPE_ACT, dw).until_cast();
    s.wait_for_effect(dw, EffectId::RINGMASTER_ESCAPE_ACT, secs(0.8));
    assert_eq!(s.view(dw).hp_regen, realm_regen);
}
