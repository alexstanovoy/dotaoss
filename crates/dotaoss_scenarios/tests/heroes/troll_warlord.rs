//! Protocol-only causal E2E tests for Troll Warlord (`npc_dota_hero_troll_warlord`, Dota 7.42a).

use dotaoss_proto::{Order, RejectReason, Target};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::without_handles;

fn me() -> Seat {
    Seat::rad(Hero::TROLL_WARLORD)
}

#[test]
fn troll_warlord_l1_stats_switch_stance_melee_bat_armor_and_ad_kit() {
    let (mut s, [hero, foe]) = duel(me(), pudge_at(250));
    let st_ranged = s.view(hero);
    assert_eq!(st_ranged.move_speed, Fixed::from_int(290));
    assert_eq!(st_ranged.attack_range, Fixed::from_int(500));
    let (ranged_armor, ranged_bat) = (st_ranged.armor, st_ranged.attack_time);

    // Switch Stance works while silenced, switches to melee (150 range, faster 1.4s BAT, same armor).
    s.hero(foe).control(hero, ControlKind::Silence, 3.s());
    assert!(s.view(hero).is_silenced());
    s.hero(hero).cast(Ab::SWITCH_STANCE).until_cast();
    let st_melee = s.view(hero);
    assert_eq!(st_melee.attack_range, Fixed::from_int(150));
    assert!(st_melee.attack_time < ranged_bat);
    assert_eq!(st_melee.armor, ranged_armor);

    // Switching stance while invisible does NOT break invisibility.
    s.hero(hero)
        .item("item_invis_sword")
        .use_item("item_invis_sword")
        .until_cast();
    s.wait_until(1.s(), "Troll invisible", |s| s.view(hero).is_invisible());
    s.hero(hero).cast(Ab::SWITCH_STANCE).until_cast();
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(500));
    assert!(s.view(hero).is_invisible());

    // Ability Draft bundle verification.
    let pool = dotaoss_core::draftable_kit(Hero::TROLL_WARLORD).expect("troll ad pool");
    assert_eq!(
        pool.basics,
        [Ab::WHIRLING_AXES_RANGED, Ab::FERVOR, Ab::BERSERKERS_RAGE]
    );
    assert_eq!(pool.ultimate, Ab::BATTLE_TRANCE);
    assert_eq!(
        dotaoss_core::draft_bundle(Ab::WHIRLING_AXES_RANGED),
        &[Ab::WHIRLING_AXES_MELEE]
    );
}

#[test]
fn berserkers_rage_melee_ms_ensnare_ranged_maim_and_break() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(15)
            .learn(Ab::BERSERKERS_RAGE, 4)
            .item("item_moon_shard"),
        pudge_at(120).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    let ms_ranged = s.view(hero).move_speed;

    // Melee stance gives +30 MS, L10L talent adds +20 -> +50 MS.
    s.hero(hero).cast(Ab::SWITCH_STANCE).until_cast();
    assert_eq!(s.view(hero).move_speed, ms_ranged + Fixed::from_int(30));
    s.hero(hero).talent(TalentSlot(0));
    assert_eq!(s.view(hero).move_speed, ms_ranged + Fixed::from_int(50));

    // Melee attacks proc Ensnare root piercing BKB.
    s.hero(foe).spell_immune(15.s());
    for _ in 0..40 {
        s.hero(hero).attack(foe).until_hit();
        if s.view(foe).has_effect(Ef::BERSERKERS_RAGE_ENSNARE) {
            break;
        }
    }
    s.hero(hero).stop();
    s.expect_effect(foe, Ef::BERSERKERS_RAGE_ENSNARE);
    assert!(s.view(foe).is_rooted());

    // Switch to ranged: attacks proc Maim slow.
    s.hero(foe).clear_modifiers(foe);
    s.hero(hero).cast(Ab::SWITCH_STANCE).until_cast();
    for _ in 0..40 {
        s.hero(hero).attack(foe).until_hit();
        if s.view(foe).has_effect(Ef::BERSERKERS_RAGE_MAIM) {
            break;
        }
    }
    s.hero(hero).stop();
    s.expect_effect(foe, Ef::BERSERKERS_RAGE_MAIM);

    // Pure Break disables melee MS bonus (returns to ranged MS).
    s.hero(hero).cast(Ab::SWITCH_STANCE).until_cast();
    s.break_passives(hero, 2.s());
    assert_eq!(s.view(hero).move_speed, ms_ranged);
}

#[test]
fn whirling_axes_ranged_and_melee_damage_slow_blind_and_scepter_dispels() {
    let (mut s, [hero, foe]) = duel(
        me().level(25).learn(Ab::WHIRLING_AXES_RANGED, 4),
        sven_at(300)
            .level(20)
            .skills(&[(Ab::WARCRY, 4), (Ab::STORM_BOLT, 1)]),
    );
    // Base mana cost 50, CD 9s; with Scepter: mana cost 20 (ranged) / 25 (melee), CD 4s.
    assert_eq!(
        s.view(hero).ability(Ab::WHIRLING_AXES_RANGED).mana_cost,
        Some(50)
    );
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::WHIRLING_AXES_RANGED, foe_pos)
        .until_cast();
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(Ab::WHIRLING_AXES_RANGED),
        9.s()
    );

    s.hero(hero).scepter().refresh();
    assert_eq!(
        s.view(hero).ability(Ab::WHIRLING_AXES_RANGED).mana_cost,
        Some(20)
    );

    // Scepter Whirling Axes (Ranged) damages, slows, and basic-dispels enemy Warcry.
    s.hero(foe).cast(Ab::WARCRY).until_effect(foe, Ef::WARCRY);
    let (hp0, foe_pos) = (s.view(foe).hp, s.view(foe).pos);
    s.hero(hero)
        .cast_on(Ab::WHIRLING_AXES_RANGED, foe_pos)
        .until_cast();
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(Ab::WHIRLING_AXES_RANGED),
        4.s()
    );
    s.wait_effect_end(foe, Ef::WARCRY);
    assert!(s.view(foe).hp < hp0);

    // Scepter Whirling Axes (Melee) basic-dispels caster and blinds nearby enemies.
    s.hero(hero)
        .at(ARENA_WEST)
        .hold()
        .cast(Ab::SWITCH_STANCE)
        .until_cast();
    s.hero(foe).at(arena_east(150)).hold();
    assert_eq!(
        s.view(hero).ability(Ab::WHIRLING_AXES_MELEE).mana_cost,
        Some(25)
    );
    s.hero(foe)
        .item("item_rod_of_atos")
        .use_item_on("item_rod_of_atos", hero)
        .until_cast();
    s.wait_status(hero, Sf::ROOTED);
    s.hero(hero)
        .cast(Ab::WHIRLING_AXES_MELEE)
        .until_effect(foe, Ef::WHIRLING_AXES_BLIND);
    assert!(!s.view(hero).is_rooted());
}

#[test]
fn axes_hit_bkb_once_and_only_talented_debuffs_apply_neither_hits_roshan() {
    for melee in [false, true] {
        for talented in [false, true] {
            let (mut s, [hero, foe]) = duel(
                {
                    let h = me().level(25).learn(Ab::WHIRLING_AXES_RANGED, 4);
                    if talented { h.talent(TalentSlot(7)) } else { h }
                },
                pudge_at(250),
            );
            let (roshan, rosh_pos) = s.find_roshan_in_pit(hero);
            let origin = east(rosh_pos, -80);
            s.hero(hero).at(origin);
            s.hero(foe).at(east(origin, 75));
            s.activate_bkb(foe);
            s.hero(hero).control(roshan, ControlKind::Stun, 5.s());
            let (speed, rosh_hp) = (s.view(foe).move_speed, s.unit_view(roshan).hp);
            let (ability, effect) = if melee {
                (Ab::WHIRLING_AXES_MELEE, Ef::WHIRLING_AXES_BLIND)
            } else {
                (Ab::WHIRLING_AXES_RANGED, Ef::WHIRLING_AXES_SLOW)
            };

            let dmg = s
                .measure(hero, |s| {
                    if melee {
                        s.hero(hero)
                            .cast(Ab::SWITCH_STANCE)
                            .until_cast()
                            .cast(Ab::WHIRLING_AXES_MELEE)
                            .until_cast();
                    } else {
                        let foe_pos = s.view(foe).pos;
                        s.hero(hero)
                            .cast_on(Ab::WHIRLING_AXES_RANGED, foe_pos)
                            .until_cast();
                    }
                    s.advance(0.8.s());
                })
                .damaged(foe)
                .by(ability)
                .total();
            assert!(dmg > 0 && dmg < 300, "axes hit BKB foe once ({dmg})");
            assert_eq!(s.unit_view(roshan).hp, rosh_hp);
            s.expect_no_effect(roshan, effect);
            s.expect_effect(foe, effect);
            if !melee {
                assert_eq!(s.view(foe).move_speed < speed, talented);
            }
        }
    }
}

#[test]
fn fervor_stacking_target_switch_reset_l15_talent_and_shard_extra_attack() {
    let (mut s, [hero, foe, other_foe]) = TestServer::arena([
        me().level(18).learn(Ab::FERVOR, 4),
        pudge_at(200).passive(),
        axe_at(420).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    let base_as = s.view(hero).attack_speed;

    // 13 hits cap Fervor at 12 stacks (+300 AS at L4).
    for _ in 0..13 {
        s.hero(hero).attack(foe).until_hit();
    }
    s.hero(hero).stop();
    assert_eq!(s.view(hero).attack_speed, base_as + 300);

    // L15R (+4 max stacks -> +340 AS).
    s.hero(hero).talent(TalentSlot(3));
    for _ in 0..4 {
        s.hero(hero).attack(foe).until_hit();
    }
    s.hero(hero).stop();
    assert_eq!(s.view(hero).attack_speed, base_as + 340);

    // Switching targets resets Fervor stacks to 0.
    s.hero(hero).attack(other_foe).until_hit().stop();
    assert_eq!(s.view(hero).attack_speed, base_as);

    // Shard Fervor procs extra ranged attacks against nearby `other_foe` when attacking `foe`.
    s.hero(hero).shard();
    s.measure(hero, |s| {
        let mark = s.checkpoint();
        for _ in 0..25 {
            s.hero(hero).attack(foe).until_hit();
            if s.events_for(hero).since(mark).damaged(other_foe).any() {
                break;
            }
        }
        s.hero(hero).stop();
    })
    .damaged(other_foe)
    .positive()
    .assert_any();
}

#[test]
fn battle_trance_immortal_floor_lifesteal_forced_attack_l20_ally_l25_stun_and_reset_determinism() {
    let run = || {
        let (mut s, [hero, foe, ally]) = arena_facing([
            me().level(25)
                .learn(Ab::BATTLE_TRANCE, 3)
                .talent(TalentSlot(5))
                .talent(TalentSlot(6)),
            pudge_at(250).passive(),
            Seat::rad(Hero::SVEN).offset(0, 100),
        ]);
        let ally_as0 = s.view(ally).attack_speed;

        // L25 Battle Trance is castable while stunned and strong-dispels stun.
        s.hero(foe).control(hero, ControlKind::Stun, 4.s());
        assert!(s.view(hero).is_stunned());
        s.hero(hero)
            .cast(Ab::BATTLE_TRANCE)
            .until_effect(hero, Ef::BATTLE_TRANCE);
        assert!(!s.view(hero).is_stunned());
        assert_eq!(s.view(ally).attack_speed, ally_as0 + 200);

        // Immortal floor at 1 HP against lethal damage; forced attack lifesteals back up.
        s.deal_damage(foe, hero, 50_000, Dk::Pure);
        assert!(s.is_alive(hero) && s.view(hero).hp == 1);
        s.wait_until(2.s(), "forced attack lifesteals above 1 HP", |s| {
            s.view(hero).hp > 50
        });

        s.hero(hero).reset_hero();
        s.expect_no_effect(hero, Ef::BATTLE_TRANCE);
        s.expect_no_effect(ally, Ef::BATTLE_TRANCE_ALLY);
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
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(6)
            .skills(&[(Ab::WHIRLING_AXES_RANGED, 1), (Ab::BATTLE_TRANCE, 1)])
            .item("item_black_king_bar"),
        pudge_at(270).item("item_invis_sword"),
    ])
    .with_fog()
    .build();

    s.hero(hero)
        .cast(Ab::BATTLE_TRANCE)
        .until_effect(hero, Ef::BATTLE_TRANCE);
    s.advance(100.ms());
    s.hero(hero)
        .try_order(Order::Move {
            target: Target::Pos(arena_east(-400)),
        })
        .expect_rejected(RejectReason::Disabled);
    s.hero(hero)
        .try_order(Order::Attack {
            target: Target::None,
        })
        .expect_rejected(RejectReason::Disabled);

    // Switch Stance and BKB ARE permitted during Battle Trance.
    s.hero(hero)
        .cast(Ab::SWITCH_STANCE)
        .until_cast()
        .cast(Ab::SWITCH_STANCE)
        .until_cast()
        .use_item("item_black_king_bar")
        .until_cast();

    // Unslowable (377 MS under Shiva's slow) and reveals invisible target.
    let before = s.view(hero).move_speed;
    assert_eq!(before, Fixed::from_int(377));
    s.hero(foe)
        .item("item_shivas_guard")
        .use_item("item_shivas_guard")
        .until_effect(hero, Ef::SHIVAS_GUARD_BLAST)
        .use_item("item_invis_sword")
        .until_cast();
    s.advance(0.4.s());
    assert_eq!(s.view(hero).move_speed, before);
    assert!(s.entity_of(hero, foe).is_some());
}

#[test]
fn allied_battle_trance_survives_enemy_dispel() {
    let (mut s, [hero, _foe, ally]) = arena_facing([
        me().level(20)
            .learn(Ab::BATTLE_TRANCE, 3)
            .talent(TalentSlot(5)),
        pudge_at(450),
        Seat::rad(Hero::SVEN).offset(0, 100),
    ]);
    s.hero(hero)
        .cast(Ab::BATTLE_TRANCE)
        .until_effect(ally, Ef::BATTLE_TRANCE_ALLY);
    s.dispel(ally, false, true);
    s.expect_effect(ally, Ef::BATTLE_TRANCE_ALLY);
}

#[test]
fn fervor_stacks_on_attacks_that_land_on_a_building() {
    let (mut s, [hero, _foe]) =
        TestServer::arena([me().level(18).learn(Ab::FERVOR, 4), pudge_at(3000)])
            .immortal_structures(false)
            .build();
    let (tower_id, tower_pos) = s
        .view_of(hero)
        .units()
        .find(|u| {
            u.kind == UnitKind::Tower
                && u.team == Team::Dire
                && (u.statuses.bits & Sf::INVULNERABLE) == 0
        })
        .map(|u| (u.id, u.pos))
        .expect("Dire tier-1 tower");
    let tower = s.unit_handle(hero, tower_id);
    s.hero(hero).at(east(tower_pos, -250));
    for _ in 0..3 {
        s.hero(hero).attack(tower).until_hit();
    }
    s.hero(hero).stop();
    assert_eq!(s.view(hero).effect_stacks(Ef::FERVOR_STACKS), Some(2));
}

#[test]
fn troll_warlord_battle_stance_grants_armor_per_bonus_attack_speed() {
    let (mut s, [troll, _axe]) = duel(me(), axe_at(2000));
    s.hero(troll).cast(Ab::SWITCH_STANCE).until_cast();
    s.advance(100.ms());
    let armor0 = s.view(troll).armor;
    s.hero(troll).item("item_hyperstone");
    s.advance(100.ms());
    // +60 bonus AS grants exact +2 armor in Battle Stance.
    assert_eq!(s.view(troll).armor, armor0 + Fixed::from_int(2));
}

#[test]
fn troll_battle_trance_allows_movement_until_it_locks_and_phases_troll() {
    let (mut s, [troll, axe]) = arena_of([me().level(7).learn(Ab::BATTLE_TRANCE, 1), axe_at(3500)]);
    s.hero(troll)
        .cast(Ab::BATTLE_TRANCE)
        .until_effect(troll, Ef::BATTLE_TRANCE);
    // Dota 7.42a build 6997: Troll phases only while locked onto an enemy within 900 units.
    s.expect_no_status(troll, Sf::PHASED);
    let start = s.view(troll).pos;
    s.hero(troll).move_to(arena_east(500));
    s.wait_until(1.s(), "moves when no enemy within 900u", |s| {
        dist_units(start, s.view(troll).pos) > 100
    });

    let tpos = s.view(troll).pos;
    s.hero(axe).at(east(tpos, 500)).stop();
    s.advance(100.ms());
    s.expect_status(troll, Sf::PHASED);
    s.hero(troll)
        .try_order(Order::Move {
            target: Target::Pos(east(tpos, -400)),
        })
        .expect_any_rejected();
}

#[test]
fn troll_switch_stance_bonus_armor_applies_in_ranged_and_persists_under_break() {
    let (mut s, [troll, foe]) = TestServer::arena([
        Seat::rad(Hero::TROLL_WARLORD)
            .level(1)
            .item("item_hyperstone")
            .item("item_boots_of_elves")
            .no_auto_attack(),
        Seat::dire(Hero::AXE).east(260).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    // Lv1 Troll (24 AGI) + Band of Elvenskin (+6 AGI = 30 AGI -> +5 armor) + Hyperstone (+60 AS):
    // 90 bonus AS / 30 = +3 Battle Stance armor -> -1 + 5 + 3 = 7 exact armor in Ranged stance.
    s.observe(troll).armor.assert_eq(Fixed::from_int(7));
    s.hero(foe).control(troll, ControlKind::Break, 3.s());
    s.advance(0.2.s());
    s.observe(troll).broken.assert_true();
    // Battle Stance is not breakable in Dota 7.42a: armor stays 7 under Break.
    s.observe(troll).armor.assert_eq(Fixed::from_int(7));
}

/// Refutes the DOTA_BUG pin that Dota 7.42a never phases Troll in Battle Trance: Dota phases him
/// while an enemy is inside the trance's `range` 900 (here Axe at 300), as DotaOSS does. The pin's
/// Axe stood 3500 away, where Dota rightly leaves Troll unphased (that half is the red test
/// `skills_dotaoss_bug_battle_trance_does_not_phase_without_an_eligible_target`).
#[test]
fn battle_trance_phases_troll_while_an_enemy_is_in_range() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [troll, _axe]) = TestServer::arena([
        Seat::rad(HeroId::TROLL_WARLORD)
            .level(7)
            .learn(Ab::BATTLE_TRANCE, 1),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .passive()
    .build();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.advance(166.ms());
    s.observe(troll).phased.assert_true();
}

/// Trance phases Troll only while it controls an eligible attack target.
#[test]
fn skills_dotaoss_bug_battle_trance_does_not_phase_without_an_eligible_target() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [troll, enemy]) = TestServer::arena([
        Seat::rad(HeroId::TROLL_WARLORD)
            .level(6)
            .learn(Ab::BATTLE_TRANCE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.hero(enemy).invulnerable(true);
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.advance(166.ms());
    s.observe(troll).has_effect(Ef::BATTLE_TRANCE).assert_true();
    s.observe(troll).phased.assert_false();
}

#[test]
fn skills_battle_trance_prevents_death_only_during_the_buff() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::DamageKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [troll, sven]) = TestServer::arena([
        Seat::rad(HeroId::TROLL_WARLORD)
            .level(6)
            .learn(Ab::BATTLE_TRANCE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.set_hp(troll, 100);
    s.deal_damage(sven, troll, 1000, DamageKind::Pure);
    s.observe(troll).alive.assert_true();
    s.advance(8.s());
    s.set_hp(troll, 100);
    s.deal_damage(sven, troll, 1000, DamageKind::Pure);
    s.observe(troll).alive.assert_false();
}

#[test]
fn skills_extra_battle_trance_survives_a_strong_buff_dispel() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [troll, _]) = TestServer::arena([
        Seat::rad(HeroId::TROLL_WARLORD)
            .level(6)
            .learn(Ab::BATTLE_TRANCE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.dispel(troll, true, true);
    s.observe(troll).has_effect(Ef::BATTLE_TRANCE).assert_true();
}
