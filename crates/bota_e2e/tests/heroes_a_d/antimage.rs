//! Causal, protocol-only migration of `antimage.rs` (7 tests).

use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, StatusFlags,
    TalentSlot,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, dist_units, east, offset, secs};

fn stacked_resistance(bp: i32, pct: i32) -> i32 {
    10_000 - (10_000 - bp) * (100 - pct) / 100
}

#[test]
fn antimage_base_stats_innate_persecutor_and_stat_talents() {
    let (mut s, [am, foe]) = TestServer::arena_duel_at(HeroId::ANTIMAGE, HeroId::PUDGE, 150);
    let v = s.view(am);
    assert_eq!(v.max_hp, 620);
    assert_eq!(v.max_mana, 219);
    assert_eq!(v.attack_damage_min, 54);
    assert_eq!(v.move_speed, Fixed::from_int(315));
    let eff_bat = ((i64::from(v.attack_time) * i64::from(v.attack_speed) + 50) / 100) as i32;
    assert!(
        (eff_bat - 1400).abs() <= 5,
        "AM base BAT 1400ms, got {eff_bat}ms"
    );
    assert_eq!(v.attack_range, Fixed::from_int(150));
    assert_eq!(
        ((i64::from(v.magic_resist.raw) * 10_000 + i64::from(Fixed::ONE.raw) / 2)
            / i64::from(Fixed::ONE.raw)) as i32,
        2650
    );

    // Persecutor does not slow when enemy mana >= 60%.
    s.hero(foe).set_pools(100, 70);
    s.hero(am).attack(foe).until_hit();
    s.hero(am).stop();
    assert!(!s.view(foe).has_effect(EffectId::PERSECUTOR_SLOW));

    // At 30% mana, Persecutor slows and is Basic dispellable (Lotus Orb).
    let base_ms = s.view(foe).move_speed;
    s.hero(foe)
        .item("item_soul_booster")
        .set_pools(100, 30)
        .item(ItemId::LOTUS_ORB);
    s.hero(am)
        .attack(foe)
        .until_effect(foe, EffectId::PERSECUTOR_SLOW);
    s.hero(am).stop();
    let slowed_half = s.view(foe).move_speed;
    assert!(slowed_half < base_ms);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    assert!(!s.view(foe).has_effect(EffectId::PERSECUTOR_SLOW));

    // At 0% mana, slow is stronger; L15R Persecutor talent (slot 3) slows even further.
    s.hero(foe).set_pools(100, 0);
    s.hero(am)
        .attack(foe)
        .until_effect(foe, EffectId::PERSECUTOR_SLOW);
    s.hero(am).stop();
    let slowed_zero = s.view(foe).move_speed;
    assert!(slowed_zero < slowed_half);

    s.wait_for_effect_end(foe, EffectId::PERSECUTOR_SLOW, secs(2.0));
    s.hero(am).level(15).talent(TalentSlot(3));
    s.hero(foe).refresh().set_pools(100, 0);
    s.hero(am)
        .attack(foe)
        .until_effect(foe, EffectId::PERSECUTOR_SLOW);
    s.hero(am).stop();
    assert!(s.view(foe).move_speed < slowed_zero);

    // Break prevents Persecutor application.
    s.wait_for_effect_end(foe, EffectId::PERSECUTOR_SLOW, secs(2.0));
    s.hero(foe).set_pools(100, 100);
    s.apply_silver_edge_break(am);
    s.hero(foe).set_pools(100, 0);
    s.hero(am).attack(foe).until_hit();
    assert!(!s.view(foe).has_effect(EffectId::PERSECUTOR_SLOW));
}

#[test]
fn antimage_mana_break_scepter_empowered_illusions_bkb_and_talent() {
    let (mut s, [am, foe, ab]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ANTIMAGE)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::MANA_BREAK, 4)
                .learn(AbilityId::ANTIMAGE_BLINK, 4),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 150)),
            SeatSpec::dire(HeroId::ABADDON)
                .at(east(ARENA_WEST, 450))
                .learn(AbilityId::APHOTIC_SHIELD, 1),
        ])
        .build();
    let foe_max = s.view(foe).max_mana;
    let expected_burn = 40 + (foe_max * 45 / 1000);
    s.hero(am).attack(foe).until_hit();
    s.hero(am).stop();
    assert!((foe_max - s.view(foe).mana - expected_burn).abs() <= 2);

    // Under BKB, Mana Break & Persecutor do not burn mana or slow.
    s.hero(foe).set_pools(100, 40).spell_immune(secs(2.0));
    let mp_bkb0 = s.view(foe).mana;
    s.hero(am).attack(foe).until_hit();
    s.hero(am).stop();
    assert!(s.view(foe).mana >= mp_bkb0);
    assert!(!s.view(foe).has_effect(EffectId::PERSECUTOR_SLOW));
    s.wait_until(secs(2.5), "BKB expires", |s| {
        !s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE)
    });

    // Scepter: Blink grants Empowered Mana Break (+20% max mana burn + 1.5% passive) & undispellable mana lock.
    s.hero(am).hold().talent(TalentSlot(0)).scepter();
    s.hero(foe).hold().refresh().item("item_arcane_boots");
    s.hero(ab).hold();
    s.hero(am)
        .cast_on(AbilityId::ANTIMAGE_BLINK, east(ARENA_WEST, 100))
        .until_effect(am, EffectId::EMPOWERED_MANA_BREAK);
    s.hero(am).hold();
    s.hero(foe).set_pools(100, 100);
    let foe_max_arc = s.view(foe).max_mana;
    let mp_before_emp = s.view(foe).mana;
    s.hero(am).attack(foe).until_hit();
    s.hero(am).hold();
    assert!(!s.view(am).has_effect(EffectId::EMPOWERED_MANA_BREAK));
    assert!(
        s.view(foe)
            .has_effect(EffectId::EMPOWERED_MANA_BREAK_DEBUFF)
    );
    let expected_emp = 40 + (foe_max_arc * 260 / 1000);
    assert!(
        (mp_before_emp - s.view(foe).mana - expected_emp).abs() <= 2,
        "mp_before={mp_before_emp}, mp_after={}, expected_emp={expected_emp}",
        s.view(foe).mana
    );

    // Undispellable by Strong Dispel (Aphotic Shield), locks mana regen to 0, blocks Arcane Boots;
    // BKB suppresses mana lock so Arcane Boots works under Debuff Immunity.
    s.hero(ab)
        .cast_on(AbilityId::APHOTIC_SHIELD, foe)
        .until_cast();
    assert!(
        s.view(foe)
            .has_effect(EffectId::EMPOWERED_MANA_BREAK_DEBUFF)
    );
    assert_eq!(s.view(foe).mana_regen, Fixed::ZERO);
    let locked_mp = s.view(foe).mana;
    s.hero(foe).use_item("item_arcane_boots").until_cast();
    assert_eq!(s.view(foe).mana, locked_mp);
    s.hero(foe)
        .refresh_hero(true, false)
        .spell_immune(secs(1.0));
    s.hero(foe).use_item("item_arcane_boots").until_cast();
    assert!(s.view(foe).mana > locked_mp);

    // Manta illusion burns 25% of normal Scepter Mana Break.
    s.wait_until(secs(1.5), "BKB expires", |s| {
        !s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE)
    });
    s.hero(am).item(ItemId::MANTA).use_item(ItemId::MANTA);
    s.wait_until(secs(0.5), "Manta illusions spawn", |s| {
        !s.illusions_of(am).is_empty()
    });
    let ill = s.illusions_of(am)[0];
    s.hero(am).at(east(ARENA_WEST, -2000));
    s.hero(foe).set_pools(100, 100);
    let mp_pre_ill = s.view(foe).mana;
    s.unit(ill).attack(foe).until_hit();
    s.unit(ill).stop();
    let normal_scepter = 40 + (foe_max_arc * 60 / 1000);
    assert!((mp_pre_ill - s.view(foe).mana - normal_scepter * 25 / 100).abs() <= 2);
}

#[test]
fn empowered_mana_break_on_a_two_thousand_mana_foe_deals_sixty_five_percent_of_the_burn() {
    let (mut s, [am, foe]) = TestServer::arena_duel_at(HeroId::ANTIMAGE, HeroId::PUDGE, 150);
    s.hero(am)
        .level(10)
        .learn(AbilityId::MANA_BREAK, 4)
        .learn(AbilityId::ANTIMAGE_BLINK, 4)
        .scepter();
    for _ in 0..5 {
        s.hero(foe).item("item_soul_booster");
    }
    s.hero(foe).refresh();
    let foe_max = s.view(foe).max_mana;
    assert_eq!(foe_max, 75 + 16 * 12 + 5 * 425);
    s.hero(am)
        .cast_on(AbilityId::ANTIMAGE_BLINK, east(ARENA_WEST, 100))
        .until_effect(am, EffectId::EMPOWERED_MANA_BREAK);
    let armor = s.view(foe).armor;
    let mark = s.checkpoint();
    s.hero(am).attack(foe).until_hit();
    s.hero(am).stop();
    let expected = Fixed::from_int(40) + Fixed::from_int(foe_max).mul_ratio(260, 1000);
    let dealt = s
        .events_for(am)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MANA_BREAK))
        .amounts()[0];
    let expected_dmg = bota_core::Damage::whole(expected.scale_pct(65).to_int())
        .mitigate(DamageKind::Physical, armor, 0)
        .ceil();
    assert_eq!(dealt, expected_dmg);
}

#[test]
fn antimage_blink_clamp_disjoint_and_cast_range_talent() {
    let mid = bota_proto::Vec2::from_ints(8192, 8192);
    let (mut s, [am, sven]) = TestServer::arena_duel_at(HeroId::ANTIMAGE, HeroId::SVEN, 500);
    s.hero(am)
        .at(mid)
        .level(20)
        .learn(AbilityId::ANTIMAGE_BLINK, 4)
        .hold();
    s.hero(sven)
        .at(offset(mid, -600, -600))
        .learn(AbilityId::STORM_BOLT, 1)
        .hold();
    let start = s.view(am).pos;

    // Short blink (< 200u) clamps out to 200u minimum.
    s.hero(am)
        .cast_on(AbilityId::ANTIMAGE_BLINK, offset(start, 50, 50))
        .until_cast();
    let pos1 = s.view(am).pos;
    assert!(
        (dist_units(start, pos1) - 200).abs() <= 2,
        "short blink clamped to 200u, got {}",
        dist_units(start, pos1)
    );

    // L4 max range clamp (1100u) + disjoints in-flight Storm Bolt (blink NE along wide-open mid lane).
    s.hero(am).refresh().hold();
    s.hero(sven).at(offset(pos1, -450, -450)).hold();
    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, am)
        .until_launched();
    let hp_before = s.view(am).hp;
    s.hero(am)
        .cast_on(AbilityId::ANTIMAGE_BLINK, offset(pos1, 2000, 2000))
        .until_cast();
    let pos2 = s.view(am).pos;
    assert!(
        (dist_units(pos1, pos2) - 1100).abs() <= 2,
        "L4 max blink clamped to 1100u, got {}",
        dist_units(pos1, pos2)
    );
    s.advance(secs(1.5));
    assert_eq!(s.view(am).hp, hp_before);

    // L20R +125 Blink cast range talent (slot 5 -> 1225u; blink NE along open mid lane).
    s.hero(am).at(mid).talent(TalentSlot(5)).refresh().hold();
    let pos3 = s.view(am).pos;
    s.hero(am)
        .cast_on(AbilityId::ANTIMAGE_BLINK, offset(pos3, 2000, 2000))
        .until_cast();
    let pos4 = s.view(am).pos;
    assert!(
        (dist_units(pos3, pos4) - 1225).abs() <= 2,
        "L20R max blink clamped to 1225u, got {}",
        dist_units(pos3, pos4)
    );
}

#[test]
fn antimage_counterspell_passive_active_reflect_talents_and_shard_illusion() {
    let (mut s, [am, _foe, lion, pa]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ANTIMAGE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 400)),
            SeatSpec::dire(HeroId::LION)
                .at(east(ARENA_WEST, 350))
                .level(12)
                .learn(AbilityId::HEX, 4),
            SeatSpec::dire(HeroId::PHANTOM_ASSASSIN)
                .at(east(ARENA_WEST, 300))
                .level(12)
                .learn(AbilityId::PHANTOM_STRIKE, 4),
        ])
        .build();
    let mr_bp = |s: &TestServer| -> i32 {
        (i64::from(s.view(am).magic_resist.raw) * 10_000 / i64::from(Fixed::ONE.raw)) as i32
    };
    let base_mr = mr_bp(&s);
    s.hero(am)
        .level(25)
        .learn(AbilityId::MANA_BREAK, 4)
        .learn(AbilityId::ANTIMAGE_BLINK, 4)
        .learn(AbilityId::COUNTERSPELL, 4)
        .learn(AbilityId::MANA_VOID, 3);
    let l4_mr = mr_bp(&s);
    assert!(l4_mr > base_mr);

    // L15L +10% Counterspell MR talent (slot 2) & Break disables passive MR.
    s.hero(am).talent(TalentSlot(2));
    let tal_mr = mr_bp(&s);
    s.apply_silver_edge_break(am);
    let broken_mr = mr_bp(&s);
    assert!((l4_mr - stacked_resistance(broken_mr, 35)).abs() <= 2);
    assert!((tal_mr - stacked_resistance(broken_mr, 45)).abs() <= 2);
    s.wait_until(secs(5.0), "Break expires", |s| {
        !s.view(am).has_status(StatusFlags::BROKEN)
    });

    // L10R +25% Reflected Debuff Duration (slot 1) + Shard + Linken's priority.
    s.hero(am)
        .talent(TalentSlot(1))
        .shard()
        .item(ItemId::LINKENS_SPHERE);
    s.hero(am)
        .cast(AbilityId::COUNTERSPELL)
        .until_effect(am, EffectId::COUNTERSPELL);
    s.hero(lion).cast_on(AbilityId::HEX, am).until_cast();
    assert!(!s.view(am).has_effect(EffectId::LION_VOODOO));
    assert!(s.view(lion).has_effect(EffectId::LION_VOODOO));
    assert_eq!(s.view(am).item_cooldown(ItemId::LINKENS_SPHERE), secs(0.0));
    let hex_total = s
        .view(lion)
        .effect_duration(EffectId::LION_VOODOO)
        .expect("reflected hex duration");
    assert!((hex_total.as_millis() as i64 - 4000).abs() <= 100);

    // Reflecting Phantom Strike succeeds cleanly and does not corrupt AM.
    // Shard illusion disguises AM to enemies, so locate AM's real wire EntityId at its position.
    let find_real_am = |s: &TestServer, viewer: bota_testkit::SeatHandle| {
        let am_pos = s.view(am).pos;
        s.view_of(viewer)
            .units()
            .find(|u| u.hero == Some(HeroId::ANTIMAGE) && u.pos == am_pos)
            .expect("real AM visible to enemy")
            .id
    };
    s.hero(am).hold();
    s.hero(pa).hold();
    s.hero(lion).hold();
    let am_for_pa = find_real_am(&s, pa);
    s.hero(pa)
        .cast_on(AbilityId::PHANTOM_STRIKE, am_for_pa)
        .until_cast();

    // Shard illusions capped at 8, and ResetHero despawns them.
    // Give Lion Debuff Immunity so reflected Hexes do not disable Lion while stacking 8 illusions within 4s.
    s.hero(lion)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .spell_immune(secs(20.0));
    s.wait_until(secs(5.0), "Lion unhexed", |s| {
        !s.view(lion).has_effect(EffectId::LION_VOODOO)
    });
    s.wtf(true);
    for _ in 0..12 {
        s.hero(lion).set_pools(100, 100);
        s.hero(am).cast(AbilityId::COUNTERSPELL);
        let am_for_lion = find_real_am(&s, lion);
        s.hero(lion)
            .cast_on(AbilityId::HEX, am_for_lion)
            .until_cast();
        s.hero(lion).refresh();
    }
    assert_eq!(s.illusions_of(am).len(), 8);
    s.hero(am).reset_hero();
    assert_eq!(s.illusions_of(am).len(), 0);
}

#[test]
fn mana_void_keeps_fractional_missing_mana_through_resistance() {
    let (mut s, [am, foe]) = TestServer::arena_duel_at(HeroId::ANTIMAGE, HeroId::PUDGE, 150);
    s.hero(am)
        .level(10)
        .learn(AbilityId::MANA_BREAK, 4)
        .learn(AbilityId::MANA_VOID, 1);
    let mr = s.view(foe).magic_resist;
    let max_mp = s.view(foe).max_mana;
    // L4 Mana Break burns 40 + 4.5% of max_mana (267 * 0.045 = 12.015 -> fractional missing mana!).
    s.hero(am).attack(foe).until_hit();
    s.hero(am).stop();
    let missing = Fixed::from_int(max_mp - s.view(foe).mana);
    let mark = s.checkpoint();
    s.hero(am).cast_on(AbilityId::MANA_VOID, foe).until_hit();
    let dealt = s
        .events_for(am)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MANA_VOID))
        .amounts()[0];
    let mr_bp = (i64::from(mr.raw) * 10_000 / i64::from(Fixed::ONE.raw)) as i32;
    let loss = missing.mul_ratio(10_000 - mr_bp, 10_000);
    let expected = (loss.raw + Fixed::ONE.raw - 1) / Fixed::ONE.raw;
    assert!(
        (dealt - expected).abs() <= 1,
        "dealt={dealt}, exp={expected}"
    );
}

#[test]
fn antimage_mana_void_ministun_aoe_bkb_single_widening_linkens_lotus_and_talents() {
    let (mut s, [am, foe, neighbor, in_widened, out_double]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ANTIMAGE)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::MANA_BREAK, 4)
                .learn(AbilityId::ANTIMAGE_BLINK, 4)
                .learn(AbilityId::COUNTERSPELL, 4)
                .learn(AbilityId::MANA_VOID, 3)
                .item("item_gungir")
                .talent(TalentSlot(4)) // +0.8s ministun
                .talent(TalentSlot(6)), // -50s CD -> 20s
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 400)),
            SeatSpec::dire(HeroId::PUDGE).at(offset(ARENA_WEST, 400, 400)),
            SeatSpec::dire(HeroId::SVEN).at(offset(ARENA_WEST, 400, 560)),
            SeatSpec::dire(HeroId::LION).at(offset(ARENA_WEST, 400, 620)),
        ])
        .build();
    for u in [foe, neighbor, in_widened, out_double] {
        s.hero(am).control(u, ControlKind::Root, secs(6.0));
    }
    s.hero(neighbor).spell_immune(secs(4.0));
    s.hero(foe).set_pools(100, 0);
    let (f0, n0, i0, o0) = (
        s.view(foe).hp,
        s.view(neighbor).hp,
        s.view(in_widened).hp,
        s.view(out_double).hp,
    );

    s.hero(am).cast_on(AbilityId::MANA_VOID, foe).until_hit();
    assert!(s.view(foe).has_status(StatusFlags::STUNNED));
    assert!(s.view(foe).hp < f0 - 150);
    assert!(s.view(neighbor).hp < n0 - 30);
    assert!(s.view(in_widened).hp < i0 - 100);
    assert!(s.view(out_double).hp >= o0);
    let mv_cd = s.view(am).ability_cooldown_remaining(AbilityId::MANA_VOID);
    assert!(
        mv_cd >= secs(19.5) && mv_cd <= secs(20.1),
        "mv_cd={mv_cd:?}"
    );

    // Linken's Sphere blocks Mana Void.
    s.hero(am).refresh();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let m1 = s.checkpoint();
    s.hero(am).cast_on(AbilityId::MANA_VOID, foe).until_cast();
    s.events_for(am)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MANA_VOID))
        .assert_none();

    // Lotus Orb reflects Mana Void onto Anti-Mage (wait for Mana Void's ministun to wear off first).
    s.wait_until(secs(2.0), "Mana Void ministun expires", |s| {
        !s.view(foe).is_stunned()
    });
    s.hero(am).refresh().set_pools(100, 40);
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .refresh_hero(false, true)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_effect(foe, EffectId::LOTUS_ORB_ACTIVE);
    let m2 = s.checkpoint();
    s.hero(am).cast_on(AbilityId::MANA_VOID, foe).until_cast();
    s.advance(secs(0.5));
    s.events_for(am)
        .since(m2)
        .damaged(am)
        .by(Inflictor::Ability(AbilityId::MANA_VOID))
        .positive()
        .assert_any();

    // ResetHero clears Mana Void cooldown.
    s.hero(am).reset_hero();
    assert_eq!(
        s.view(am).ability_cooldown_remaining(AbilityId::MANA_VOID),
        secs(0.0)
    );
}

#[test]
fn antimage_empowered_mana_break_blocks_arcane_blink_mana_gain() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [am, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ANTIMAGE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .item("item_arcane_blink"),
        ])
        .build();
    s.hero(am)
        .cast_on(AbilityId::ANTIMAGE_BLINK, Vec2::from_ints(8140, 5000))
        .until_cast_within(secs(1.0));
    s.hero(am)
        .attack(lina)
        .until_effect(lina, EffectId::EMPOWERED_MANA_BREAK_DEBUFF);
    s.hero(am).stop();
    let before = s.view(lina).mana;
    assert!(s.view(lina).max_mana - before > 20);
    // Wait past Blink's 3s damage cooldown while Empowered Mana Break (6s) is still active.
    s.advance(secs(3.1));
    assert!(
        s.view(lina)
            .has_effect(EffectId::EMPOWERED_MANA_BREAK_DEBUFF)
    );
    let dest = Vec2::from_ints(8400, 5000);
    s.hero(lina)
        .face_toward(dest)
        .use_item_on("item_arcane_blink", dest)
        .until_cast_within(secs(1.0));
    assert_eq!(s.view(lina).pos, dest);
    assert_eq!(s.view(lina).mana, before);
}

#[test]
fn antimage_mana_void_mini_stuns_all_enemies_in_aoe() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [am, sven, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ANTIMAGE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::MANA_VOID, 1),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 200)),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 340)),
        ])
        .build();
    s.hero(sven).set_pools(100, 50);
    s.hero(axe).set_pools(100, 50);
    s.hero(am).cast_on(AbilityId::MANA_VOID, sven);
    s.wait_until(secs(1.0), "Mana Void mini-stuns primary target", |s| {
        s.view(sven).has_status(StatusFlags::STUNNED)
    });
    assert!(
        s.view(axe).has_status(StatusFlags::STUNNED),
        "Mana Void must also mini-stun secondary enemies within 500 AoE"
    );
}

/// M6 / heroes-01 H01-024: Anti-Mage Mana Void cast into Lotus Orb must reflect ONCE, not twice.
#[test]
fn antimage_mana_void_reflects_only_once_against_lotus_orb() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [am, axe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(18)
            .max_abilities()
            .pools(100, 40),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(18)
            .max_abilities()
            .item(ItemId::LOTUS_ORB)
            .pools(100, 20),
    ])
    .passive()
    .build();

    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    let hits = s
        .measure(am, |s| {
            s.hero(am)
                .cast_on(AbilityId::MANA_VOID, axe)
                .until_damage_on(am);
            s.advance(secs(1.0));
        })
        .damaged(am)
        .by_ability(AbilityId::MANA_VOID)
        .positive()
        .amounts();
    assert_eq!(
        hits.len(),
        1,
        "Dota 7.42a: Mana Void vs Lotus Orb must reflect ONCE, not twice; got {} hits: {hits:?}",
        hits.len()
    );
}
