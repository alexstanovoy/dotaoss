//! Phantom Assassin (`npc_dota_hero_phantom_assassin`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, StatusFlags,
    Vec2,
};
use bota_testkit::{
    ARENA_WEST, IntoItem, ScenarioBuilder, SeatSpec, TestServer, assert_duration_approx, ms, secs,
};

const FOE_150: Vec2 = Vec2::from_ints(8150, 5000);
const FOE_300: Vec2 = Vec2::from_ints(8300, 5000);
const FOE_900: Vec2 = Vec2::from_ints(8900, 5000);
const FOE_1050: Vec2 = Vec2::from_ints(9050, 5000);

#[test]
fn phantom_assassin_base_stats_immaterial_evasion_break_and_talent() {
    let (mut s, [pa, _foe]) = TestServer::arena_duel(HeroId::PHANTOM_ASSASSIN, HeroId::PUDGE);
    let st = s.view(pa);
    assert_eq!(st.max_hp, 580);
    assert_eq!(st.max_mana, 255);
    assert_eq!(st.attack_damage_min, 57);
    assert_eq!(st.attack_damage_max, 59);
    assert_eq!(st.move_speed, Fixed::from_int(310));
    assert_eq!(st.attack_time, 1287); // 1.7s BAT / (100 + 32 AGI) = 1287ms effective attack time
    assert_eq!(st.attack_range, Fixed::from_int(150));
    assert_eq!(st.ability_level(Ab::BLUR), Some(1));

    // Immaterial L4: 50% evasion; L15 talent (+15%) -> 65%; Break -> 0%.
    s.hero(pa).level(15).learn(Ab::IMMATERIAL, 4);
    assert!((f64::from(s.view(pa).evasion.to_f32()) - 0.50).abs() < 0.01);
    s.hero(pa).talent("special_bonus_unique_phantom_assassin_3");
    assert!((f64::from(s.view(pa).evasion.to_f32()) - 0.65).abs() < 0.01);

    s.apply_pure_break(pa);
    assert_eq!(
        s.view(pa).evasion,
        Fixed::ZERO,
        "Break must suspend Immaterial evasion"
    );
}

#[test]
fn phantom_assassin_stifling_dagger_slow_evasion_bkb_linkens_and_talents() {
    let (mut s, [pa, foe, extra1, extra2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::STIFLING_DAGGER, 4),
            SeatSpec::dire(HeroId::WINDRUNNER)
                .at(FOE_300)
                .level(15)
                .learn(Ab::WINDRUN, 4)
                .item(ItemId::LOTUS_ORB)
                .item("item_black_king_bar"),
            SeatSpec::dire(HeroId::PUDGE).at(Vec2::from_ints(8350, 5100)),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8350, 4900)),
        ])
        .build();
    s.hero(pa).control(pa, ControlKind::Root, secs(30.0));
    for u in [foe, extra1, extra2] {
        s.hero(u).control(u, ControlKind::Disarm, secs(30.0));
    }

    // L4 Stifling Dagger: deals physical damage and applies Basic-dispellable slow.
    let m1 = s.checkpoint();
    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, foe).until_hit();
    assert!(s.view(foe).has_effect(Ef::STIFLING_DAGGER_SLOW));
    let dmg1 = s.events_for(pa).since(m1).damaged(foe).total();
    assert!(
        dmg1 > 60,
        "Stifling Dagger must deal physical damage, got {dmg1}"
    );
    // Basic dispel via Lotus Orb removes Stifling Dagger slow.
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    assert!(!s.view(foe).has_effect(Ef::STIFLING_DAGGER_SLOW));

    // L10 -2.5s CD (6s -> 3.5s) and L15 +20% damage talent.
    s.hero(pa)
        .talent("special_bonus_unique_phantom_assassin_7")
        .talent("special_bonus_unique_phantom_assassin_5")
        .refresh();

    // 100% evasion (Windrun) causes Stifling Dagger to miss (no True Strike).
    s.hero(foe).cast(Ab::WINDRUN).until_cast();
    let m_eva = s.checkpoint();
    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, foe).until_cast();
    s.advance(secs(0.6));
    s.events_for(pa).since(m_eva).damaged(foe).assert_none();
    s.wait_for_effect_end(foe, Ef::WINDRUN, secs(7.0));

    // BKB: damage lands (increased by L15 talent), slow is blocked (MS unchanged), CD is 3.5s.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let ms_bkb = s.view(foe).move_speed;
    let m_bkb = s.checkpoint();
    s.hero(pa)
        .refresh()
        .cast_on(Ab::STIFLING_DAGGER, foe)
        .until_cast();
    assert_duration_approx(
        s.view(pa).ability_cooldown_remaining(Ab::STIFLING_DAGGER),
        secs(3.5),
        ms(150),
        "L10 Stifling Dagger CD (3.5s)",
    );
    s.wait_for_damage_on(pa, foe, secs(1.0));
    let dmg2 = s.events_for(pa).since(m_bkb).damaged(foe).total();
    assert!(
        dmg2 > dmg1,
        "L15 +20% dagger talent must raise damage ({dmg2} > {dmg1})"
    );
    assert_eq!(s.view(foe).move_speed, ms_bkb, "BKB blocks dagger slow");

    // L25 Triple Strike + Linken's on primary: primary blocked, both secondary daggers land.
    s.hero(pa)
        .talent("special_bonus_unique_phantom_assassin")
        .refresh();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    let m_tri = s.checkpoint();
    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, foe).until_cast();
    s.advance(secs(0.8));
    s.events_for(pa).since(m_tri).damaged(foe).assert_none();
    s.events_for(pa).since(m_tri).damaged(extra1).assert_any();
    s.events_for(pa).since(m_tri).damaged(extra2).assert_any();
}

#[test]
fn phantom_assassin_phantom_strike_charges_ally_no_buff_lotus_and_dead_recharge() {
    let (mut s, [pa, ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN)
                .at(ARENA_WEST)
                .level(30)
                .learn(Ab::PHANTOM_STRIKE, 4)
                .talent("special_bonus_unique_phantom_assassin_4")
                .talent("special_bonus_unique_phantom_assassin_strike_aspd")
                .talent("special_bonus_unique_phantom_assassin_6"),
            SeatSpec::radiant(HeroId::SVEN).at(Vec2::from_ints(8000, 5400)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_1050)
                .item(ItemId::LOTUS_ORB),
        ])
        .build();
    s.hero(pa).control(pa, ControlKind::Disarm, secs(15.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    let base_as = s.view(pa).attack_speed;
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();

    // Charge 1: blink 1050u (within talented 1150u range) -> +210 AS for 3.5s.
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, foe).until_cast();
    assert!(s.view(pa).has_effect(Ef::PHANTOM_STRIKE));
    assert_eq!(s.view(pa).attack_speed, base_as + 210);
    s.advance(secs(3.1));
    assert!(
        s.view(pa).has_effect(Ef::PHANTOM_STRIKE),
        "L10 +0.5s talent keeps Phantom Strike active past 3.0s"
    );
    s.wait_for_effect_end(pa, Ef::PHANTOM_STRIKE, secs(1.0));

    // Charge 2: blink to allied hero -> NO Phantom Strike attack speed buff, 0 charges left.
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, ally).until_cast();
    assert!(s.view(pa).dist_to(s.view(ally).pos) <= 120.0);
    assert!(
        !s.view(pa).has_effect(Ef::PHANTOM_STRIKE),
        "Phantom Strike on ally must not grant attack speed buff"
    );
    assert_eq!(s.view(pa).ability_charges(Ab::PHANTOM_STRIKE), 0);

    // Kill PA while charges == 0; wait > recharge time and respawn -> charges continued recharging while dead.
    let restore_before = s
        .view(pa)
        .ability_charge_restore_remaining(Ab::PHANTOM_STRIKE);
    assert!(restore_before > secs(1.0));
    s.hero(pa).suicide();
    assert!(!s.is_alive(pa));
    s.advance(secs(2.0));
    s.hero(pa).respawn();
    let restore_after = s
        .view(pa)
        .ability_charge_restore_remaining(Ab::PHANTOM_STRIKE);
    assert!(
        restore_after < restore_before || s.view(pa).ability_charges(Ab::PHANTOM_STRIKE) > 0,
        "Phantom Strike charges must recharge while dead ({restore_after:?} vs {restore_before:?})"
    );
}

#[test]
fn phantom_assassin_blur_active_true_sight_immunity_vanish_buffer_and_attack_break() {
    let (mut s, [pa, foe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN)
                .at(ARENA_WEST)
                .level(12)
                .learn(Ab::STIFLING_DAGGER, 4),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_900).item("item_gem"),
        ])
        .build();
    let base_ms = s.view(pa).move_speed;

    // Cast Blur: invisible (even vs Gem), bonus MS; Stifling Dagger does NOT break Blur.
    s.hero(pa).cast(Ab::BLUR).until_cast();
    assert!(s.view(pa).has_effect(Ef::BLUR_ACTIVE));
    assert!(s.view(pa).has_effect(Ef::BLURRED));
    assert!(s.view(pa).is_invisible());
    assert!(s.view(pa).move_speed > base_ms);
    assert!(
        s.entity_of(foe, pa).is_none(),
        "Blur hides PA even from Gem True Sight"
    );

    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, foe).until_cast();
    assert!(
        s.view(pa).has_effect(Ef::BLUR_ACTIVE),
        "Stifling Dagger does not break Blur"
    );

    // Enemy enters 600u -> 0.8s vanish buffer: PA becomes visible to foe yet untargetable.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(400, 0));
    s.advance(ms(200));
    assert!(s.view(pa).has_effect(Ef::BLUR_ACTIVE));
    assert!(
        !s.view(pa).is_invisible(),
        "PA becomes visible during 0.8s vanish buffer"
    );
    assert!(
        s.view(pa).is_untargetable(),
        "PA stays untargetable during vanish buffer"
    );
    s.wait_for_effect_end(pa, Ef::BLUR_ACTIVE, secs(1.2));

    // Normal attack breaks Blur immediately.
    s.hero(foe).at(FOE_900);
    s.hero(pa).refresh().cast(Ab::BLUR).until_cast();
    assert!(s.view(pa).has_effect(Ef::BLUR_ACTIVE));
    s.hero(foe).at(FOE_150);
    s.hero(pa).attack(foe).until_hit();
    assert!(
        !s.view(pa).has_effect(Ef::BLUR_ACTIVE),
        "attack must break Blur"
    );
}

#[test]
fn phantom_assassin_blur_kill_cooldown_refund_matrix() {
    for (scepter, shard, expect_refund) in [
        (false, false, false),
        (true, false, false),
        (false, true, true),
        (true, true, true),
    ] {
        let mut spec = SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN)
            .at(ARENA_WEST)
            .level(12)
            .learn(Ab::STIFLING_DAGGER, 4);
        if scepter {
            spec = spec.scepter();
        }
        if shard {
            spec = spec.shard();
        }
        let (mut s, [pa, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([spec, SeatSpec::dire(HeroId::PUDGE).at(FOE_300)])
            .build();
        // Put Stifling Dagger (6s CD) on cooldown, then PA kills foe via lethal damage.
        s.hero(pa).cast_on(Ab::STIFLING_DAGGER, foe).until_cast();
        let cd_before = s.view(pa).ability_cooldown_remaining(Ab::STIFLING_DAGGER);
        s.hero(pa).destroy(foe);
        s.wait_for_death(foe, secs(1.0));
        let cd_after = s.view(pa).ability_cooldown_remaining(Ab::STIFLING_DAGGER);
        if expect_refund {
            // Shard refunds 60% of max CD (3.6s off ~5.9s -> ~2.3s).
            assert!(
                cd_before.saturating_sub(cd_after) >= secs(3.2),
                "Shard (scepter={scepter}) must refund 60% max CD on kill (before={cd_before:?}, after={cd_after:?})"
            );
        } else {
            assert!(
                cd_before.saturating_sub(cd_after) < secs(0.5),
                "Without Shard (scepter={scepter}) kill must NOT refund CD (before={cd_before:?}, after={cd_after:?})"
            );
        }
    }
}

#[test]
fn phantom_assassin_fan_of_knives_scepter_only_bkb_break_and_coup_de_grace() {
    let (mut s, [pa, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN)
                .at(ARENA_WEST)
                .level(25)
                .max_abilities()
                .talent("special_bonus_unique_phantom_assassin_2")
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_150)
                .level(20)
                .item("item_black_king_bar")
                .item("item_mekansm"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));

    // Fan of Knives is granted by Scepter ONLY (level 0 with Shard only).
    assert_eq!(s.view(pa).ability_level(Ab::FAN_OF_KNIVES).unwrap_or(0), 0);
    s.hero(pa).scepter();
    assert_eq!(s.view(pa).ability_level(Ab::FAN_OF_KNIVES), Some(1));

    // 7.42a Fan of Knives pierces BKB, deals ~30% max HP Physical burst, applies 4s Break,
    // NO heal reduction, and NO periodic DoT.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let hp0 = s.view(foe).hp;
    let m_fok = s.checkpoint();
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_hit();
    s.wait_for_effect(foe, Ef::FAN_OF_KNIVES, secs(1.0));
    assert!(s.view(foe).is_broken());
    assert!(hp0 - s.view(foe).hp > 100);

    // No heal reduction: Mekansm heals full 250 HP.
    s.hero(foe).set_pools(40, 100);
    let m_heal = s.checkpoint();
    s.hero(foe).use_item("item_mekansm").until_cast();
    assert_eq!(
        s.healed_on_by(
            foe,
            foe,
            Inflictor::Item("item_mekansm".resolve_item()),
            m_heal
        ),
        250,
        "7.42a Fan of Knives must NOT reduce healing"
    );

    // No periodic DoT after initial burst.
    let m_dot = s.checkpoint();
    s.advance(secs(1.5));
    s.events_for(pa)
        .since(m_dot)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::FAN_OF_KNIVES))
        .assert_none();
    let _ = m_fok;

    // Coup de Grace: Mark of Death (Deadly Focus) is undispellable, consumed on next crit attack,
    // and the consuming attack never re-procs Mark of Death on the same swing.
    s.hero(pa).item("item_nullifier");
    s.hero(foe).item("item_nullifier").refresh();
    s.hero(foe).set_pools(100, 100);
    for _ in 0..30 {
        s.hero(pa).attack(foe).until_hit();
        if s.view(pa).has_effect(Ef::MARK_OF_DEATH) {
            break;
        }
    }
    assert!(s.view(pa).has_effect(Ef::MARK_OF_DEATH));
    // Basic/strong dispel attempt (Nullifier) cannot remove Mark of Death.
    s.hero(foe).use_item_on("item_nullifier", pa).until_hit();
    assert!(
        s.view(pa).has_effect(Ef::MARK_OF_DEATH),
        "MARK_OF_DEATH must be undispellable"
    );
    // Consuming swing lands a massive crit and cannot immediately re-proc MARK_OF_DEATH.
    let m_crit = s.checkpoint();
    s.hero(pa).attack(foe).until_hit();
    assert!(
        !s.view(pa).has_effect(Ef::MARK_OF_DEATH),
        "Attack consuming MARK_OF_DEATH must not re-proc it on the same swing"
    );
    let crit_dmg = s
        .events_for(pa)
        .since(m_crit)
        .damaged(foe)
        .by_attack()
        .total();
    assert!(
        crit_dmg > 300,
        "L3 Coup de Grace crit (450%) must deal heavy damage, got {crit_dmg}"
    );

    // ResetHero cleans up PA state.
    s.hero(pa).reset_hero();
    assert!(!s.view(pa).has_effect(Ef::MARK_OF_DEATH));
}

#[test]
fn phantom_assassin_l1_blur_grants_12_4_pct_move_speed() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 2. L1 PA Blur grants +12.4% movement speed.
    let (mut sp, [pa, _axep]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9400, 5000)),
        ])
        .build();
    let pa_base = sp.view(pa).move_speed;
    sp.hero(pa).cast(Ab::BLUR).until_effect(pa, Ef::BLUR_ACTIVE);
    let pa_exp = pa_base * Fixed::from_ratio(11_240, 10_000);
    assert!((sp.view(pa).move_speed - pa_exp).abs() < Fixed::from_ratio(1, 100));
}

#[test]
fn phantom_assassin_blur_survives_a_regular_attack_on_a_neutral_creep() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EntityId;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    fn camp_neutral_id(
        s: &bota_testkit::TestServer,
        viewer: bota_testkit::SeatHandle,
        kind: NeutralKind,
        near: Vec2,
    ) -> EntityId {
        s.view_of(viewer)
            .units
            .iter()
            .filter(|u| u.neutral_creep == Some(kind.id()))
            .min_by_key(|u| u.pos.distance_squared(near))
            .expect("neutral visible to hero")
            .id
    }

    let (mut s, [pa, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    let (_golem_h, golem_pos) = s.spawn_camp_neutral(pa, NeutralKind::FrostbittenGolem);
    s.hero(pa).at(golem_pos + Vec2::from_ints(-115, 0)).stop();
    let golem_id = camp_neutral_id(&s, pa, NeutralKind::FrostbittenGolem, golem_pos);
    s.hero(pa).cast(AbilityId::BLUR).until_cast();
    s.wait_for_effect(pa, EffectId::BLUR_ACTIVE, secs(1.0));
    let mark = s.checkpoint();
    s.hero(pa).order(Order::Attack {
        target: Target::Unit(golem_id),
    });
    s.wait_until(secs(1.5), "PA hits Frostbitten Golem", |s| {
        s.events_for(pa)
            .since(mark)
            .damaged_unit(golem_id)
            .by_attack()
            .count()
            >= 1
    });
    assert!(s.view(pa).has_effect(EffectId::BLUR_ACTIVE));
}

#[test]
fn pa_blur_vanish_buffer_visible_and_fan_of_knives_ring_travel() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [pa, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN)
                .at(ARENA)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(900)),
        ])
        .build();
    s.hero(pa).cast(Ab::BLUR).until_cast();
    s.advance(ms(100));
    assert!(
        s.view_of(axe)
            .units()
            .all(|u| u.team != Team::Radiant || u.kind != UnitKind::Hero),
        "PA invisible outside 600u vanish radius"
    );
    s.hero(pa).at(arena_east(600)).stop();
    s.advance(ms(200));
    assert!(s.view(pa).has_effect(Ef::BLUR_ACTIVE));
    assert!(
        s.view_of(axe)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero),
        "7.42 Blur renders PA visible during 0.8s vanish buffer"
    );

    // 08: Fan of Knives travels as 1000-speed expanding ring (not instant hit at 500u).
    s.hero(pa).at(ARENA).stop();
    s.hero(axe).at(arena_east(500)).stop();
    s.advance(secs(1.0));
    let hp0 = s.view(axe).hp;
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    assert_eq!(
        s.view(axe).hp,
        hp0,
        "Fan of Knives does not hit instantly at 500u"
    );
    assert!(!s.view(axe).has_effect(Ef::FAN_OF_KNIVES));
    s.wait_until(secs(1.0), "expanding ring reaches Axe at 500u", |s| {
        s.view(axe).has_effect(Ef::FAN_OF_KNIVES) && s.view(axe).hp < hp0
    });
}
