//! Protocol-only causal E2E tests for Templar Assassin (`npc_dota_hero_templar_assassin`, Dota 7.42a).
//!
//! Note: `ramped_inner_peace_does_not_rederive_a_meditating_templar_each_tick` remains in
//! `dotaoss_server` as `KEPT_INTERNAL` (`World::stats_were_flushed` dirty-cache invariant).

use dotaoss_scenarios::helpers::prelude::*;

use dotaoss_core::DOTA_ID;
use dotaoss_proto::{AbilitySlot, BarrierKind, ItemId, Order, Target};

fn me() -> Seat {
    Seat::rad(Hero::TEMPLAR_ASSASSIN)
}

#[test]
fn templar_assassin_spawn_stats_and_inner_peace_innate() {
    let (mut s, [hero, foe]) = arena_facing([me(), pudge_at(1500)]);
    let s1 = s.view(hero);
    assert_eq!(s1.attributes.strength, Fixed::from_int(21));
    assert_eq!(s1.attributes.agility, Fixed::from_int(23));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(20));
    assert_eq!(s1.move_speed, Fixed::from_int(315));
    assert_eq!(s1.attack_range, Fixed::from_int(250));
    assert_eq!(s1.ability_level(Ab::INNER_PEACE), Some(1));

    // Reset meditation to 0 before sampling base regen (startup time already began ramping).
    s.hero(foe).damage_on(hero, 1, Dk::Pure);
    let (base_hp_regen, base_mp_regen) = (s.view(hero).hp_regen, s.view(hero).mana_regen);
    // Standing still past 0.2s + 1.85s ramp gives +3.0 HP/s and +2.4 MP/s at L1.
    s.advance(3.s());
    s.expect_effect(hero, Ef::INNER_PEACE);
    assert_eq!(
        s.view(hero).hp_regen - base_hp_regen,
        Fixed::from_ratio(30, 10 * 30).mul_ratio(30, 1),
        "L1 Inner Peace +3.0 HP/s"
    );
    assert_eq!(
        s.view(hero).mana_regen - base_mp_regen,
        Fixed::from_ratio(24, 10 * 30).mul_ratio(30, 1),
        "L1 Inner Peace +2.4 MP/s"
    );

    // Taking damage resets meditation; resumes after standing still.
    s.hero(foe).damage_on(hero, 100, Dk::Pure);
    s.expect_no_effect(hero, Ef::INNER_PEACE);
    s.wait_for_effect(hero, Ef::INNER_PEACE, 2.5.s());

    // Break disables Inner Peace meditation buff.
    s.break_passives(hero, 2.s());
    s.wait_effect_end(hero, Ef::INNER_PEACE);
}

#[test]
fn refraction_barrier_damage_instances_shard_and_talents() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(25).learn(Ab::REFRACTION, 4),
        dire(Hero::NECROPHOS, 220)
            .level(6)
            .learn(Ab::HEARTSTOPPER_AURA, 1)
            .passive(),
    ]);
    let base_dmg = s.view(hero).attack_damage;
    s.hero(hero)
        .cast(Ab::REFRACTION)
        .until_effect(hero, Ef::REFRACTION_ABSORB);
    s.expect_effect(hero, Ef::REFRACTION_DAMAGE);
    assert_eq!(s.view(hero).attack_damage, base_dmg + 60);
    assert_eq!(s.view(hero).barrier_of_kind(BarrierKind::All), 180);

    // One oversized hit consumes exactly 1 barrier instance (30) with zero spillover.
    s.measure(hero, |s| {
        s.hero(foe).damage_on(hero, 100, Dk::Pure);
    })
    .damaged(hero)
    .kind(Dk::Pure)
    .positive()
    .assert_none();
    assert_eq!(s.view(hero).barrier_remaining(Ef::REFRACTION_ABSORB), 150);

    // HP Removal (Heartstopper Aura) bypasses Refraction without consuming barrier instances.
    s.advance(0.6.s());
    assert_eq!(s.view(hero).barrier_remaining(Ef::REFRACTION_ABSORB), 150);

    // Attacking enemy consumes 1 Refraction damage instance (6 -> 5).
    s.hero(hero).attack(foe).until_hit().stop();
    assert_eq!(s.view(hero).effect_stacks(Ef::REFRACTION_DAMAGE), Some(5));

    // Shard (+30 dmg, castable while stunned) + L20R (basic dispel) + L25L (+4 instances -> 300 barrier).
    s.hero(hero)
        .shard()
        .talent(TalentSlot(5))
        .talent(TalentSlot(6))
        .refresh();
    s.hero(foe).control(hero, ControlKind::Stun, 3.s());
    s.hero(foe).control(hero, ControlKind::Root, 3.s());
    assert!(s.view(hero).is_stunned() && s.view(hero).is_rooted());
    s.hero(hero).cast(Ab::REFRACTION).until_cast();
    assert!(s.view(hero).is_stunned() && !s.view(hero).is_rooted());
    assert_eq!(s.view(hero).barrier_remaining(Ef::REFRACTION_ABSORB), 300);
    assert_eq!(s.view(hero).attack_damage, base_dmg + 90);
}

#[test]
fn meld_invis_armor_before_damage_true_strike_and_talents() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(25)
            .learn(Ab::MELD, 4)
            .talent(TalentSlot(3))
            .talent(TalentSlot(4))
            .talent(TalentSlot(7)),
        dire(Hero::WINDRUNNER, 220)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .passive(),
    ]);
    let base_range = s.view(hero).attack_range;
    s.hero(hero).cast(Ab::MELD).until_effect(hero, Ef::MELD);
    assert!(s.view(hero).is_invisible());
    assert_eq!(s.view(hero).attack_range, base_range + Fixed::from_int(225));

    // Windrun gives 100% evasion; Meld strike has True Strike.
    s.hero(foe).cast(Ab::WINDRUN).until_cast();
    assert_eq!(s.view(foe).evasion, Fixed::ONE);
    let (armor0, hp0) = (s.view(foe).armor, s.view(foe).hp);
    let meld_dmg = s
        .measure(hero, |s| {
            s.hero(hero).attack(foe).until_hit().stop();
        })
        .damaged(foe)
        .by(Ab::MELD)
        .total();
    s.expect_no_effect(hero, Ef::MELD);
    s.expect_effect(foe, Ef::MELD_ARMOR);
    s.expect_effect(foe, Ef::STUNNED);
    // L4 (-8) + L20L (-4) = -12 armor.
    assert_eq!(armor0 - s.view(foe).armor, Fixed::from_int(12));
    assert!(meld_dmg > 200 && s.view(foe).hp < hp0 - 200);
}

#[test]
fn psi_blades_range_pure_spill_break_and_illusion_safety() {
    let (mut s, [hero, foe, behind]) = arena_facing([
        me().level(7).learn(Ab::PSI_BLADES, 4).item(Item::MANTA),
        pudge_at(250).passive(),
        sven_at(450).passive(),
    ]);
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(450));

    // Psi Blades spills 100% Pure damage through BKB behind primary target.
    s.activate_bkb(behind);
    let behind_hp = s.view(behind).hp;
    s.measure(hero, |s| {
        s.hero(hero).attack(foe).until_hit().stop();
    })
    .damaged(behind)
    .by(Ab::PSI_BLADES)
    .kind(Dk::Pure)
    .positive()
    .assert_any();
    assert!(s.view(behind).hp < behind_hp);

    // Illusions never spill Psi Blades.
    let ill = s.spawn_manta_illusions(hero)[0];
    s.unit(ill).at(ARENA_WEST);
    assert_no_ab_dmg(&mut s, hero, behind, Ab::PSI_BLADES, |s| {
        s.unit(ill).attack(foe).until_hit().stop();
    });

    // Break disables Psi Blades bonus attack range (450 -> 250).
    s.break_passives(hero, 2.s());
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(250));
}

#[test]
fn psionic_trap_spring_charge_cap_scepter_projection_and_reset() {
    let (mut s, [hero, foe, proj_victim]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::MELD, 1), (Ab::PSIONIC_TRAP, 3)])
            .scepter(),
        pudge_at(300).level(18),
        sven_at(1150),
    ]);
    let foe_pos = s.view(foe).pos;

    // Undercharged trap (< 3.5s) slows & silences (Scepter) with ZERO Magical DoT.
    s.hero(hero).cast_on(Ab::PSIONIC_TRAP, foe_pos).until_cast();
    s.advance(2.3.s());
    assert_no_ab_dmg(&mut s, hero, foe, Ab::PSIONIC_TRAP, |s| {
        s.hero(hero)
            .cast(Ab::PSIONIC_TRAP_SPRING)
            .until_effect(foe, Ef::PSIONIC_TRAP_SLOW);
        s.expect_effect(foe, Ef::SILENCED);
        s.advance(1.2.s());
    });

    // Charged trap (>= 3.5s) deals Magical DoT on spring.
    s.hero(hero)
        .refresh()
        .cast_on(Ab::PSIONIC_TRAP, foe_pos)
        .until_cast();
    s.advance(3.6.s());
    s.measure(hero, |s| {
        s.hero(hero)
            .cast(Ab::PSIONIC_TRAP_SPRING)
            .until_damage_on(foe);
    })
    .damaged(foe)
    .by(Ab::PSIONIC_TRAP)
    .kind(Dk::Magical)
    .positive()
    .assert_any();

    // Scepter Psionic Projection channels without breaking Meld, teleports to trap, and springs full charge.
    let far = east(foe_pos, 600);
    s.hero(hero)
        .refresh()
        .cast_on(Ab::PSIONIC_TRAP, far)
        .until_cast();
    let proj_hp = s.view(proj_victim).hp;
    s.hero(hero).cast(Ab::MELD).until_effect(hero, Ef::MELD);
    s.hero(hero)
        .cast_on(Ab::PSIONIC_PROJECTION, far)
        .until_cast();
    s.wait_until(1.s(), "TA channels Projection", |s| {
        s.view(hero).is_channeling()
    });
    s.expect_effect(hero, Ef::MELD);
    s.wait_until(2.5.s(), "Projection completes", |s| {
        !s.view(hero).is_channeling()
    });
    assert!(s.view(hero).pos.within(far, Fixed::from_int(120)));
    s.expect_effect(proj_victim, Ef::SILENCED);
    s.wait_for_damage_on(hero, proj_victim, 1.5.s());
    assert!(s.view(proj_victim).hp < proj_hp);

    // Trap cap (11 at L3) evicts oldest trap, and ResetHero cleans up all traps.
    let mut first_id = None;
    for i in 0..12 {
        s.hero(hero)
            .refresh()
            .cast_on(Ab::PSIONIC_TRAP, east(far, i * 15))
            .until_cast();
        if i == 0 {
            first_id = s
                .view(hero)
                .allied_summons_by(Inflictor::Ability(Ab::PSIONIC_TRAP))
                .next()
                .map(|u| u.id);
        }
    }
    let trap_ids: Vec<_> = s
        .view(hero)
        .allied_summons_by(Inflictor::Ability(Ab::PSIONIC_TRAP))
        .map(|u| u.id)
        .collect();
    assert_eq!(trap_ids.len(), 11);
    assert!(!trap_ids.contains(&first_id.unwrap()));

    s.hero(hero).reset_hero();
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(Ab::PSIONIC_TRAP))
            .count(),
        0
    );
}

#[test]
fn psionic_trap_learn_order_spends_one_point_for_parent_and_link() {
    let (mut s, [hero, _foe]) = arena_facing([me().level(6), pudge_at(400)]);
    // Spend first 5 points via real Order::Learn (3 Refraction + 2 Meld), leaving 1 point.
    for _ in 0..3 {
        s.hero(hero).learn_ability_order(Ab::REFRACTION);
    }
    for _ in 0..2 {
        s.hero(hero).learn_ability_order(Ab::MELD);
    }
    // 6th and final point unlocks Psionic Trap + linked Trap at L1.
    s.hero(hero).learn_ability_order(Ab::PSIONIC_TRAP);
    assert_eq!(s.view(hero).ability_level(Ab::PSIONIC_TRAP), Some(1));
    assert_eq!(s.view(hero).ability_level(Ab::PSIONIC_TRAP_SPRING), Some(1));
    // Zero skill points left -> Psi Blades stays unlearned.
    let slot = s
        .view(hero)
        .abilities
        .iter()
        .position(|a| a.id == Ab::PSI_BLADES)
        .unwrap();
    assert!(
        !s.hero(hero)
            .try_order(Order::Learn {
                slot: AbilitySlot(slot as u8)
            })
            .is_accepted()
    );
    assert_eq!(s.view(hero).ability_level(Ab::PSI_BLADES), Some(0));
}

#[test]
fn trap_cursor_cast_and_self_detonation_target_the_selected_traps() {
    let (mut s, [hero, _foe]) =
        arena_facing([me().level(6).learn(Ab::PSIONIC_TRAP, 1), pudge_at(900)]);
    let far = arena_east(500);
    s.hero(hero)
        .cast_on(Ab::PSIONIC_TRAP, ARENA_WEST)
        .until_cast();
    let near = s.wait_summons(hero, Ab::PSIONIC_TRAP, 1)[0];
    s.hero(hero)
        .refresh()
        .cast_on(Ab::PSIONIC_TRAP, far)
        .until_cast();
    let far_trap = s
        .wait_summons(hero, Ab::PSIONIC_TRAP, 2)
        .into_iter()
        .find(|&u| u != near)
        .unwrap();

    // Alt-cast (toggle_auto) Trap targets cursor trap (`far_trap`), leaving `near` alive.
    s.hero(hero)
        .toggle_auto(Ab::PSIONIC_TRAP_SPRING)
        .cast_on(Ab::PSIONIC_TRAP_SPRING, far)
        .until_cast();
    assert!(s.try_unit_view(far_trap).is_none() && s.try_unit_view(near).is_some());

    // Self-detonating `near` via the trap's own ability slot 0 springs it cleanly.
    s.unit(near).order(Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    });
    s.wait_gone(near);
}

#[test]
fn psionic_trap_does_not_block_camps_and_has_fragile_pips() {
    let camp = &dotaoss_core::map_of(DOTA_ID).camps[0];
    let at = camp.pos;
    let caster_at = camp.spawn_box.min - Vec2::from_ints(160, 0);
    let (mut s, [hero, foe]) = TestServer::arena([
        me().at(caster_at).level(6).learn(Ab::PSIONIC_TRAP, 1),
        Seat::dire(Hero::SVEN).at(east(caster_at, -120)),
    ])
    .at_game_time(59)
    .build();
    s.disarm_all(&[hero, foe], 10.s());

    s.hero(hero).cast_on(Ab::PSIONIC_TRAP, at).until_cast();
    let trap = s.wait_summons(hero, Ab::PSIONIC_TRAP, 1)[0];
    assert_eq!(s.unit_view(trap).vision_radius, Some(Fixed::from_int(250)));

    // Neutral spawn still populates camp 0 despite the trap inside the spawn box.
    s.spawn_neutrals();
    assert!(
        s.view_of(hero)
            .units()
            .any(|u| u.kind == UnitKind::CreepNeutral && u.pos.within(at, Fixed::from_int(500)))
    );

    // One melee attack from Sven destroys the fragile trap; his Gem shows him the hidden trap.
    s.hero(foe)
        .clear_modifiers(foe)
        .item(ItemId::GEM_OF_TRUE_SIGHT)
        .at(east(at, 80));
    s.advance(100.ms());
    s.hero(foe).attack(trap).until_hit();
    s.wait_gone(trap);
}

#[test]
fn psi_blades_spill_hits_every_victim_alike_and_carries_meld_without_bash() {
    let (mut s, [hero, foe, near, far]) = arena_facing([
        me().level(25)
            .skills(&[(Ab::MELD, 1), (Ab::PSI_BLADES, 1)])
            .talent(TalentSlot(7)),
        pudge_at(230).passive(),
        sven_at(370).passive(),
        sven_at(500).passive(),
    ]);
    let (base_dmg, near_hp, far_hp) = (s.view(hero).attack_damage, s.view(near).hp, s.view(far).hp);
    s.hero(hero).cast(Ab::MELD).until_effect(hero, Ef::MELD);
    s.hero(hero).attack(foe).until_hit().stop();

    let (near_loss, far_loss) = (near_hp - s.view(near).hp, far_hp - s.view(far).hp);
    assert!(near_loss > base_dmg * 70 / 100 + 15);
    assert_eq!(far_loss, near_loss);
    s.expect_effect(foe, Ef::STUNNED);
    for v in [near, far] {
        s.expect_effect(v, Ef::MELD_ARMOR);
        s.expect_no_effect(v, Ef::STUNNED);
    }
}

#[test]
fn templar_assassin_psionic_projection_is_interrupted_by_root() {
    let (mut s, [ta, cm]) = arena_facing([
        me().level(18).scepter().learn(Ab::PSIONIC_TRAP, 3),
        dire(Hero::CRYSTAL_MAIDEN, 350)
            .level(7)
            .learn(Ab::FROSTBITE, 4)
            .passive(),
    ]);
    let trap_pos = arena_east(-1400);
    s.hero(ta).cast_on(Ab::PSIONIC_TRAP, trap_pos).until_cast();
    s.wait_summons(ta, Ab::PSIONIC_TRAP, 1);
    let start_pos = s.view(ta).pos;
    s.hero(ta)
        .cast_on(Ab::PSIONIC_PROJECTION, trap_pos)
        .until_cast();
    s.wait_until(1.s(), "TA channels Projection", |s| {
        s.view(ta).is_channeling()
    });
    s.hero(cm).cast_on(Ab::FROSTBITE, ta).until_cast();
    s.wait_until(1.s(), "Root interrupts Projection", |s| {
        !s.view(ta).is_channeling()
    });
    s.advance(2.s());
    assert_eq!(s.view(ta).pos, start_pos);
    s.expect_cooldown(ta, Ab::PSIONIC_PROJECTION);
}

#[test]
fn templar_assassin_second_stacking_meld_applies_armor_cut_before_damage() {
    let (mut s, [ta, axe]) = arena_facing([
        me().level(15).learn(Ab::MELD, 4).item("item_refresher"),
        axe_at(180)
            .item("item_platemail")
            .item("item_platemail")
            .passive(),
    ]);
    let armor0 = s.view(axe).armor;

    s.hero(ta).cast(Ab::MELD).until_cast();
    let first = s
        .measure(ta, |s| {
            s.hero(ta).attack(axe).until_hit().stop();
        })
        .damaged(axe)
        .by(Ab::MELD)
        .amounts()[0];
    s.expect_effect(axe, Ef::MELD_ARMOR);
    assert_eq!(s.view(axe).armor, armor0 - Fixed::from_int(8));

    s.hero(ta)
        .use_item("item_refresher")
        .until_cast()
        .cast(Ab::MELD)
        .until_cast();
    let second = s
        .measure(ta, |s| {
            s.hero(ta).attack(axe).until_hit().stop();
        })
        .damaged(axe)
        .by(Ab::MELD)
        .amounts()[0];
    assert_eq!(s.view(axe).effect_count(Ef::MELD_ARMOR), 2);
    assert_eq!(s.view(axe).armor, armor0 - Fixed::from_int(16));
    assert!(
        second >= first + 25,
        "second Meld ({second}) vs first ({first})"
    );
}

/// Dota phases Templar Assassin while Meld persists.
/// `crates/dotaoss_server/src/game/systems/templar_assassin.rs:221` grants invisibility alone.
#[test]
fn dotaoss_bug_meld_phases_templar_assassin() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [templar]) = TestServer::arena([Seat::rad(HeroId::TEMPLAR_ASSASSIN)
        .learn(Ab::MELD, 1)
        .passive()])
    .build();
    s.hero(templar).cast(Ab::MELD).until_cast();
    s.advance(300.ms());
    s.observe(templar).invisible.assert_true();
    s.observe(templar).phased.assert_true();
}
