//! Protocol-only causal E2E tests for Troll Warlord (`npc_dota_hero_troll_warlord`, Dota 7.42a).

use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, Order,
    RejectReason, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs, without_handles};

#[test]
fn troll_warlord_l1_stats_switch_stance_melee_bat_armor_and_ad_kit() {
    let (mut s, [hero, foe]) =
        TestServer::arena_duel_facing(HeroId::TROLL_WARLORD, HeroId::PUDGE, 250);
    s.disarm_all(&[hero, foe], secs(15.0));

    let st_ranged = s.view(hero);
    assert_eq!(st_ranged.move_speed, Fixed::from_int(290));
    assert_eq!(st_ranged.attack_range, Fixed::from_int(500));
    let ranged_armor = st_ranged.armor;
    let ranged_attack_time = st_ranged.attack_time;

    // Switch Stance works even while silenced, switches to melee (150 range, faster 1.4s BAT, same armor).
    s.hero(foe).control(hero, ControlKind::Silence, secs(3.0));
    assert!(s.view(hero).is_silenced());
    s.hero(hero).cast(AbilityId::SWITCH_STANCE).until_cast();
    let st_melee = s.view(hero);
    assert_eq!(st_melee.attack_range, Fixed::from_int(150));
    assert!(st_melee.attack_time < ranged_attack_time);
    assert_eq!(st_melee.armor, ranged_armor);

    // Switching stance while invisible does NOT break invisibility!
    s.hero(hero).item("item_invis_sword");
    s.hero(hero).use_item("item_invis_sword").until_cast();
    s.wait_until(secs(1.0), "Troll invisible", |srv| {
        srv.view(hero).is_invisible()
    });
    s.hero(hero).cast(AbilityId::SWITCH_STANCE).until_cast();
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(500));
    assert!(s.view(hero).is_invisible());

    // Ability Draft bundle verification.
    let pool = bota_core::draftable_kit(HeroId::TROLL_WARLORD).expect("troll ad pool");
    assert_eq!(
        pool.basics,
        [
            AbilityId::WHIRLING_AXES_RANGED,
            AbilityId::FERVOR,
            AbilityId::BERSERKERS_RAGE,
        ]
    );
    assert_eq!(pool.ultimate, AbilityId::BATTLE_TRANCE);
    assert_eq!(
        bota_core::draft_bundle(AbilityId::WHIRLING_AXES_RANGED),
        &[AbilityId::WHIRLING_AXES_MELEE]
    );
}

#[test]
fn berserkers_rage_melee_ms_ensnare_ranged_maim_and_break() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::BERSERKERS_RAGE, 4)
                .item("item_moon_shard"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));
    let ms_ranged = s.view(hero).move_speed;

    // Melee stance gives +30 MS, and L10L talent adds +20 -> +50 MS.
    s.hero(hero).cast(AbilityId::SWITCH_STANCE).until_cast();
    assert_eq!(s.view(hero).move_speed, ms_ranged + Fixed::from_int(30));
    s.hero(hero).talent(TalentSlot(0));
    assert_eq!(s.view(hero).move_speed, ms_ranged + Fixed::from_int(50));

    // Melee attacks proc Ensnare root piercing BKB!
    s.hero(foe).spell_immune(secs(15.0));
    for _ in 0..40 {
        s.hero(hero).attack(foe).until_hit();
        if s.view(foe).has_effect(EffectId::BERSERKERS_RAGE_ENSNARE) {
            break;
        }
    }
    s.hero(hero).stop();
    assert!(s.view(foe).has_effect(EffectId::BERSERKERS_RAGE_ENSNARE));
    assert!(
        s.view(foe).is_rooted(),
        "Berserker's Rage Ensnare pierces BKB"
    );

    // Switch to ranged: attacks proc Maim slow.
    s.hero(foe).clear_modifiers(foe);
    s.hero(hero).cast(AbilityId::SWITCH_STANCE).until_cast();
    for _ in 0..40 {
        s.hero(hero).attack(foe).until_hit();
        if s.view(foe).has_effect(EffectId::BERSERKERS_RAGE_MAIM) {
            break;
        }
    }
    s.hero(hero).stop();
    assert!(s.view(foe).has_effect(EffectId::BERSERKERS_RAGE_MAIM));

    // Pure Break (without Silver Edge's 200 MS cap) disables melee MS bonus (returns to ranged MS).
    s.hero(hero).cast(AbilityId::SWITCH_STANCE).until_cast();
    s.apply_pure_break(hero);
    assert_eq!(s.view(hero).move_speed, ms_ranged);
}

#[test]
fn whirling_axes_ranged_and_melee_damage_slow_blind_and_scepter_dispels() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::WHIRLING_AXES_RANGED, 4),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(20)
                .learn(AbilityId::WARCRY, 4)
                .learn(AbilityId::STORM_BOLT, 1),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));

    // Base mana cost 50, CD 9s; with Scepter: mana cost 20 (ranged) / 25 (melee), CD 4s!
    assert_eq!(
        s.view(hero)
            .ability(AbilityId::WHIRLING_AXES_RANGED)
            .mana_cost,
        Some(50)
    );
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::WHIRLING_AXES_RANGED, foe_pos)
        .until_cast();
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::WHIRLING_AXES_RANGED),
        secs(9.0)
    );

    s.hero(hero).scepter().refresh();
    assert_eq!(
        s.view(hero)
            .ability(AbilityId::WHIRLING_AXES_RANGED)
            .mana_cost,
        Some(20)
    );

    // Enemy Sven casts Warcry; Scepter Whirling Axes (Ranged) damages, slows, and basic-dispels Warcry!
    s.hero(foe)
        .cast(AbilityId::WARCRY)
        .until_effect(foe, EffectId::WARCRY);
    let hp_before = s.view(foe).hp;
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::WHIRLING_AXES_RANGED, foe_pos)
        .until_cast();
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::WHIRLING_AXES_RANGED),
        secs(4.0)
    );
    s.wait_until(
        secs(1.0),
        "Scepter ranged axes hit and dispel Warcry",
        |srv| !srv.view(foe).has_effect(EffectId::WARCRY),
    );
    assert!(s.view(foe).hp < hp_before);

    // Scepter Whirling Axes (Melee) basic-dispels caster and blinds nearby enemies!
    s.hero(hero).at(ARENA_WEST).hold();
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(150, 0)).hold();
    s.hero(hero).cast(AbilityId::SWITCH_STANCE).until_cast();
    assert_eq!(
        s.view(hero)
            .ability(AbilityId::WHIRLING_AXES_MELEE)
            .mana_cost,
        Some(25)
    );
    s.hero(foe).item("item_rod_of_atos");
    s.hero(foe)
        .use_item_on("item_rod_of_atos", hero)
        .until_cast();
    s.wait_until(secs(1.0), "Atos roots Troll", |srv| {
        srv.view(hero).is_rooted()
    });
    s.hero(hero)
        .cast(AbilityId::WHIRLING_AXES_MELEE)
        .until_effect(foe, EffectId::WHIRLING_AXES_BLIND);
    assert!(
        !s.view(hero).is_rooted(),
        "Scepter Whirling Axes (Melee) must basic-dispel caster"
    );
}

#[test]
fn axes_hit_bkb_once_and_only_talented_debuffs_apply_neither_hits_roshan() {
    for melee in [false, true] {
        for talented in [false, true] {
            let (mut s, [hero, foe]) = TestServer::builder()
                .no_creeps()
                .all_vision(true)
                .seats([
                    SeatSpec::radiant(HeroId::TROLL_WARLORD)
                        .level(25)
                        .learn(AbilityId::WHIRLING_AXES_RANGED, 4),
                    SeatSpec::dire(HeroId::PUDGE),
                ])
                .build();
            let (roshan, rosh_pos) = s.find_roshan_in_pit(hero);
            let origin = rosh_pos + Vec2::from_ints(-80, 0);
            s.hero(hero).at(origin);
            s.hero(foe).at(origin + Vec2::from_ints(75, 0));
            s.disarm_all(&[hero, foe], secs(15.0));
            if talented {
                s.hero(hero).talent(TalentSlot(7));
            }
            s.activate_bkb(foe);
            s.hero(hero).control(roshan, ControlKind::Stun, secs(5.0));
            let speed = s.view(foe).move_speed;
            let roshan_hp = s.unit_view(roshan).hp;
            let mark = s.checkpoint();

            if melee {
                s.hero(hero).cast(AbilityId::SWITCH_STANCE).until_cast();
                s.hero(hero)
                    .cast(AbilityId::WHIRLING_AXES_MELEE)
                    .until_cast();
            } else {
                let foe_pos = s.view(foe).pos;
                s.hero(hero)
                    .cast_on(AbilityId::WHIRLING_AXES_RANGED, foe_pos)
                    .until_cast();
            }
            s.advance(secs(0.8));
            let ability = if melee {
                AbilityId::WHIRLING_AXES_MELEE
            } else {
                AbilityId::WHIRLING_AXES_RANGED
            };
            let axes_dmg = s
                .events_for(hero)
                .since(mark)
                .damaged(foe)
                .by(Inflictor::Ability(ability))
                .total();
            assert!(
                axes_dmg > 0 && axes_dmg < 300,
                "axes hit BKB foe once ({axes_dmg})"
            );
            assert_eq!(s.unit_view(roshan).hp, roshan_hp);
            let effect = if melee {
                EffectId::WHIRLING_AXES_BLIND
            } else {
                EffectId::WHIRLING_AXES_SLOW
            };
            assert!(!s.unit_view(roshan).has_effect(effect));
            assert!(s.view(foe).has_effect(effect));
            if !melee {
                assert_eq!(s.view(foe).move_speed < speed, talented);
            }
        }
    }
}

#[test]
fn fervor_stacking_target_switch_reset_l15_talent_and_shard_extra_attack() {
    let (mut s, [hero, foe, other_foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::FERVOR, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(420, 0)),
        ])
        .build();
    s.disarm_all(&[foe, other_foe], secs(30.0));
    let base_as = s.view(hero).attack_speed;

    // 13 hits cap Fervor at 12 stacks (+300 AS at L4).
    for _ in 0..13 {
        s.hero(hero).attack(foe).until_hit();
    }
    s.hero(hero).stop();
    assert_eq!(s.view(hero).attack_speed, base_as + 300);

    // L15R (+4 max stacks -> +340 AS after additional hits on same target).
    s.hero(hero).talent(TalentSlot(3));
    for _ in 0..4 {
        s.hero(hero).attack(foe).until_hit();
    }
    s.hero(hero).stop();
    assert_eq!(s.view(hero).attack_speed, base_as + 340);

    // Switching targets resets Fervor stacks to 0!
    s.hero(hero).attack(other_foe).until_hit();
    s.hero(hero).stop();
    assert_eq!(s.view(hero).attack_speed, base_as);

    // Shard Fervor procs extra ranged attacks against nearby `other_foe` when attacking `foe`!
    s.hero(hero).shard();
    let mark = s.checkpoint();
    for _ in 0..25 {
        s.hero(hero).attack(foe).until_hit();
        if s.events_for(hero).since(mark).damaged(other_foe).any() {
            break;
        }
    }
    s.hero(hero).stop();
    s.events_for(hero)
        .since(mark)
        .damaged(other_foe)
        .positive()
        .assert_any();
}

#[test]
fn battle_trance_immortal_floor_lifesteal_forced_attack_l20_ally_l25_stun_and_reset_determinism() {
    let run = || {
        let (mut s, [hero, foe, ally]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::TROLL_WARLORD)
                    .at(ARENA_WEST)
                    .level(25)
                    .learn(AbilityId::BATTLE_TRANCE, 3)
                    .talent(TalentSlot(5))
                    .talent(TalentSlot(6)),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
                SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(0, 100)),
            ])
            .build();
        s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
        let ally_as_before = s.view(ally).attack_speed;

        // L25 Battle Trance is castable while stunned and strong-dispels stun!
        s.hero(foe).control(hero, ControlKind::Stun, secs(4.0));
        assert!(s.view(hero).is_stunned());
        s.hero(hero)
            .cast(AbilityId::BATTLE_TRANCE)
            .until_effect(hero, EffectId::BATTLE_TRANCE);
        assert!(!s.view(hero).is_stunned());
        assert_eq!(s.view(ally).attack_speed, ally_as_before + 200);

        // Immortal floor at 1 HP against lethal damage; lifesteal heals back on next hit!
        s.deal_damage(foe, hero, 50_000, DamageKind::Pure);
        assert!(s.is_alive(hero));
        assert_eq!(s.view(hero).hp, 1);

        // Forced attack hits foe and lifesteals Troll back up from 1 HP!
        s.wait_until(
            secs(2.0),
            "Troll forced attack lifesteals above 1 HP",
            |srv| srv.view(hero).hp > 50,
        );

        s.hero(hero).reset_hero();
        assert!(!s.view(hero).has_effect(EffectId::BATTLE_TRANCE));
        assert!(!s.view(ally).has_effect(EffectId::BATTLE_TRANCE_ALLY));
        without_handles(s.view_of(hero).as_view())
    };
    assert_eq!(
        run(),
        run(),
        "Troll Warlord simulation must be deterministic"
    );
}

#[test]
fn battle_trance_locks_orders_and_reveals_target_while_ignoring_slows() {
    let (mut s, [hero, foe]) =
        TestServer::arena_duel_fog(HeroId::TROLL_WARLORD, HeroId::PUDGE, 270);
    s.hero(hero)
        .level(6)
        .learn(AbilityId::WHIRLING_AXES_RANGED, 1)
        .learn(AbilityId::BATTLE_TRANCE, 1)
        .item("item_black_king_bar");
    s.hero(foe).item("item_invis_sword");

    s.hero(hero)
        .cast(AbilityId::BATTLE_TRANCE)
        .until_effect(hero, EffectId::BATTLE_TRANCE);
    s.advance(ms(100));
    let aim = Target::Pos(ARENA_WEST + Vec2::from_ints(-400, 0));
    s.hero(hero)
        .try_order(Order::Move { target: aim })
        .expect_rejected(RejectReason::Disabled);
    s.hero(hero)
        .try_order(Order::Attack {
            target: Target::None,
        })
        .expect_rejected(RejectReason::Disabled);
    // Switch Stance and BKB ARE permitted during Battle Trance!
    s.hero(hero).cast(AbilityId::SWITCH_STANCE).until_cast();
    s.hero(hero).cast(AbilityId::SWITCH_STANCE).until_cast();
    s.hero(hero).use_item("item_black_king_bar").until_cast();

    // Unslowable (stays at 377 MS even under Shiva's Guard slow) and reveals invisible target!
    let before = s.view(hero).move_speed;
    assert_eq!(before, Fixed::from_int(377));
    s.hero(foe).item("item_shivas_guard");
    s.hero(foe)
        .use_item("item_shivas_guard")
        .until_effect(hero, EffectId::SHIVAS_GUARD_BLAST);
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.advance(secs(0.4));
    assert_eq!(s.view(hero).move_speed, before);
    assert!(
        s.entity_of(hero, foe).is_some(),
        "Battle Trance reveals its invisible target"
    );
}

#[test]
fn allied_battle_trance_survives_enemy_dispel() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::BATTLE_TRANCE, 3)
                .talent(TalentSlot(5)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(0, 100)),
        ])
        .build();
    s.hero(hero)
        .cast(AbilityId::BATTLE_TRANCE)
        .until_effect(ally, EffectId::BATTLE_TRANCE_ALLY);
    s.basic_dispel_buffs_on(foe, ally);
    assert!(s.view(ally).has_effect(EffectId::BATTLE_TRANCE_ALLY));
}

#[test]
fn fervor_stacks_on_attacks_that_land_on_a_building() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD)
                .level(18)
                .learn(AbilityId::FERVOR, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    let tower_view = s
        .view_of(hero)
        .units
        .iter()
        .find(|u| {
            u.kind == UnitKind::Tower
                && u.team == Team::Dire
                && (u.statuses.bits & StatusFlags::INVULNERABLE) == 0
        })
        .expect("Dire tier-1 tower")
        .clone();
    let tower = s.unit_handle(hero, tower_view.id);
    s.hero(hero).at(tower_view.pos + Vec2::from_ints(-250, 0));

    for _ in 0..3 {
        s.hero(hero).attack(tower).until_hit();
    }
    s.hero(hero).stop();
    assert_eq!(
        s.view(hero).effect_stacks(EffectId::FERVOR_STACKS),
        Some(2),
        "repeat attacks on a tower add Fervor stacks after target acquisition"
    );
    let _ = ItemId::BOOTS;
    let _ = ms(1);
}

#[test]
fn troll_warlord_battle_stance_grants_armor_per_bonus_attack_speed() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [troll, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
        ])
        .build();
    s.hero(troll).cast(Ab::SWITCH_STANCE).until_cast();
    s.advance(ms(100));
    let armor0 = s.view(troll).armor;
    s.hero(troll).item("item_hyperstone");
    s.advance(ms(100));
    assert_eq!(
        s.view(troll).armor,
        armor0 + Fixed::from_int(2),
        "+60 bonus AS grants exact +2 armor in Battle Stance"
    );
}

#[test]
fn troll_battle_trance_phased_and_move_orders_without_targets() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::StatusFlags;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
    fn dist(a: Vec2, b: Vec2) -> i32 {
        let raw = bota_core::isqrt64(a.distance_squared(b).max(0));
        (raw / i64::from(Fixed::ONE.raw)) as i32
    }

    let (mut s, [troll, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD)
                .at(ARENA)
                .level(7)
                .learn(Ab::BATTLE_TRANCE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(3500)),
        ])
        .build();
    s.hero(troll)
        .cast(Ab::BATTLE_TRANCE)
        .until_effect(troll, Ef::BATTLE_TRANCE);
    assert!(
        s.view(troll).has_status(StatusFlags::PHASED),
        "Battle Trance grants phased movement"
    );
    let start = s.view(troll).pos;
    s.hero(troll).move_to(arena_east(500));
    s.advance(ms(700));
    assert!(
        dist(start, s.view(troll).pos) > 100,
        "Battle Trance accepts Move orders when no valid enemy within 900u"
    );
    let tpos = s.view(troll).pos;
    s.hero(axe).at(tpos + Vec2::from_ints(500, 0)).stop();
    s.advance(ms(100));
    s.hero(troll)
        .try_order(Order::Move {
            target: Target::Pos(tpos - Vec2::from_ints(400, 0)),
        })
        .expect_any_rejected();
}
