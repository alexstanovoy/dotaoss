//! Mirana (`npc_dota_hero_mirana`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, HeroId, ItemId, Order, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, InstantAttackSpec, Modifier, World, wire_id};

fn mirana_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::MIRANA, enemy_offset)
}

fn set_mirana_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::STARFALL => q,
                    AbilityId::SACRED_ARROW => w,
                    AbilityId::LEAP => e,
                    AbilityId::MOONLIGHT_SHADOW => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn mirana_slot_index(world: &World, hero: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(hero)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("mirana slot") as u8
}

fn is_stunned(world: &World, unit: Entity) -> bool {
    world.modifiers.get(unit).is_some_and(|m| {
        m.active().any(|h| {
            matches!(h.kind, ModifierKind::Stunned)
                || matches!(
                    h.kind,
                    ModifierKind::StatMod { flags, .. } if flags.has(bota_core::ModFlags::STUNNED)
                )
        })
    })
}

#[test]
fn mirana_starstorm_primary_secondary_bkb_and_talents() {
    let mut f = mirana_arena(300);
    set_mirana_skills(&mut f, 20, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let q_slot = mirana_slot_index(&f.world, f.hero, AbilityId::STARFALL);
    let hp_before = f.hp(f.foe);
    f.cast(0, q_slot, Target::None);
    f.step(20);

    // Primary 300 + secondary 80% (240) = 540 raw Magical -> ~405 after 25% MR.
    let dealt = (hp_before - f.hp(f.foe)).to_int();
    assert!(
        (360..=440).contains(&dealt),
        "expected ~405 Starstorm primary+secondary damage, got {dealt}"
    );

    // L10R (-2s CD) & L20R (+150 damage) + 7.42 BKB magical damage check.
    grant_talent(&mut f.world, f.hero, 1); // L10R: -2s Starstorm CD
    grant_talent(&mut f.world, f.hero, 5); // L20R: +150 Starstorm damage
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(q_slot)].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();

    let hp_bkb = f.hp(f.foe);
    f.cast(0, q_slot, Target::None);
    f.step(20);
    let cd = f.world.abilities.get(f.hero).unwrap().slots[usize::from(q_slot)].cooldown;
    assert!(
        cd <= 310,
        "L10R -2s CD must reduce 12s CD to 10s (~300 ticks), got {cd}"
    );
    assert!(
        f.hp(f.foe) < hp_bkb,
        "7.42 Starstorm magical damage must still hit BKB'd enemy"
    );
}

#[test]
fn mirana_sacred_arrow_distance_scaling_creep_instakill_bkb_scepter_and_l25() {
    let mut f = mirana_arena(1200);
    set_mirana_skills(&mut f, 25, 4, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1200)),
    );
    f.world.refresh_stats();

    let w_slot = mirana_slot_index(&f.world, f.hero, AbilityId::SACRED_ARROW);
    let foe_pos = f.world.pos(f.foe).unwrap();
    let hp_before = f.hp(f.foe);
    f.cast(0, w_slot, Target::Pos(foe_pos));
    f.step(60);

    // At ~1200u, arrow deals 360 + 180*(1200/1500) = ~504 raw Magical -> ~378 after 25% MR and stuns ~4s.
    let dealt = (hp_before - f.hp(f.foe)).to_int();
    assert!(
        dealt >= 320,
        "expected long-range Sacred Arrow bonus damage >= 320, got {dealt}"
    );
    assert!(
        is_stunned(&f.world, f.foe),
        "Sacred Arrow must stun enemy hero on hit"
    );

    // Non-ancient creep is instantly killed by Sacred Arrow.
    let mirana_pos = f.world.pos(f.hero).unwrap();
    let creep_pos = Vec2 {
        x: mirana_pos.x + rules::units(350),
        y: mirana_pos.y,
    };
    let creep = spawn_creep(&mut f.world, Team::Dire, creep_pos);
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(w_slot)].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.cast(0, w_slot, Target::Pos(creep_pos));
    f.step(35);
    assert!(
        !f.world.alive(creep),
        "Sacred Arrow must instantly kill non-ancient creeps"
    );

    // 7.42 BKB: arrow deals Magical damage without stunning; Scepter adds Starstorm; L25R fires 3 arrows.
    grant_scepter(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 7); // L25R: +2 extra arrows
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(w_slot)].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Dispelled, |m| {
            matches!(m.kind, ModifierKind::Stunned)
        });
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();

    let hp_bkb = f.hp(f.foe);
    f.cast(0, w_slot, Target::Pos(foe_pos));
    f.step(17); // Right after cast point: 3 arrows must be in flight!
    assert_eq!(
        f.world.mirana.arrows.len(),
        3,
        "L25R must spawn 3 Sacred Arrows"
    );
    f.step(55);
    assert!(
        f.hp(f.foe) < hp_bkb,
        "7.42 Sacred Arrow (+ Scepter Starstorm) must deal Magical damage to BKB'd enemy"
    );
    assert!(
        !is_stunned(&f.world, f.foe),
        "Sacred Arrow stun must NOT pierce Debuff Immunity"
    );
}

#[test]
fn mirana_leap_respects_root_and_applies_distance_and_attack_speed_talents() {
    let mut f = mirana_arena(500);
    set_mirana_skills(&mut f, 20, 0, 0, 4, 0);
    let e_slot = mirana_slot_index(&f.world, f.hero, AbilityId::LEAP);

    // Root disables Leap at cast validation.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Rooted, Some(f.foe), None, Some(40)),
    );
    f.world.refresh_stats();
    let leap_order = Order::Cast {
        slot: AbilitySlot(e_slot),
        target: Target::None,
    };
    assert!(
        f.world
            .validate_order(SlotId(0), None, &leap_order)
            .is_err(),
        "Rooted Mirana must not cast Leap"
    );
    f.step(45);

    // L10L (+150 distance) + L15L (+100 AS): leaps ~800u forward and grants MS + AS buff.
    grant_talent(&mut f.world, f.hero, 0); // L10L: +150 leap distance
    grant_talent(&mut f.world, f.hero, 2); // L15L: +100 leap AS
    let start_pos = f.world.pos(f.hero).unwrap();
    let as_before = stats_of(&f.world, f.hero).attack_speed.to_int();
    let ms_before = stats_of(&f.world, f.hero).move_speed.to_int();

    f.cast(0, e_slot, Target::None);
    f.step(25);
    let end_pos = f.world.pos(f.hero).unwrap();
    let dist = (end_pos.x - start_pos.x).to_int().abs() + (end_pos.y - start_pos.y).to_int().abs();
    assert!(
        dist >= 650,
        "L10L Leap must move Mirana forward (~800u), moved {dist}u"
    );
    assert!(
        stats_of(&f.world, f.hero).attack_speed.to_int() >= as_before + 180,
        "L15L Leap buff must grant +200 AS (100 base + 100 talent)"
    );
    assert!(
        stats_of(&f.world, f.hero).move_speed.to_int() > ms_before,
        "Leap buff must grant bonus MS"
    );
}

#[test]
fn mirana_shard_leaps_stack_three_temporary_quiver_charges_until_buff_expires() {
    let mut f = mirana_arena(2000);
    set_mirana_skills(&mut f, 7, 0, 0, 1, 0);
    grant_shard(&mut f.world, f.hero);
    let slot = mirana_slot_index(&f.world, f.hero, AbilityId::LEAP);
    f.cast(0, slot, Target::None);
    f.step(20);
    f.cast(0, slot, Target::None);
    f.step(20);

    let hero = f.hero;
    let quiver = |world: &World| {
        world
            .mirana
            .quiver_charges
            .iter()
            .find(|charges| charges.unit == hero)
            .copied()
            .unwrap()
    };
    assert_eq!(quiver(&f.world).charges, 3);
    assert_eq!(quiver(&f.world).temporary_charges, 6);
    f.step(150);
    assert_eq!(quiver(&f.world).charges, 3);
    assert_eq!(quiver(&f.world).temporary_charges, 0);
}

#[test]
fn mirana_celestial_quiver_innate_charges_level_scaling_break_and_l20() {
    let mut f = mirana_arena(350);
    set_mirana_skills(&mut f, 20, 0, 0, 0, 0);
    grant_talent(&mut f.world, f.hero, 4); // L20L: +50 Celestial Quiver damage
    let slot = mirana_slot_index(&f.world, f.hero, AbilityId::CELESTIAL_QUIVER);
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(slot),
        },
    );
    let attack = InstantAttackSpec {
        damage_override: Some(10),
        ..InstantAttackSpec::with_procs(f.hero, f.foe)
    };

    // Normal attack consumes 1 quiver charge and deals bonus Magical damage (5 + 3*20 + 50 = 115 raw -> ~86).
    let hp_before = f.hp(f.foe);
    f.world.perform_instant_attack(attack);
    f.step(2);
    let dealt_normal = (hp_before - f.hp(f.foe)).to_int();
    assert!(
        dealt_normal >= 70,
        "Celestial Quiver must add bonus Magical damage on attack, total dealt {dealt_normal}"
    );

    // While Broken, Celestial Quiver must NOT proc.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    let hp_broken = f.hp(f.foe);
    f.world.perform_instant_attack(attack);
    f.step(2);
    let dealt_broken = (hp_broken - f.hp(f.foe)).to_int();
    assert!(
        dealt_broken < 20,
        "Broken Mirana must not proc Celestial Quiver, dealt {dealt_broken}"
    );
}

#[test]
fn mirana_moonlight_shadow_global_invis_fade_refade_talents_and_reset() {
    let mut f = mirana_arena(500);
    set_mirana_skills(&mut f, 25, 0, 0, 0, 3);
    // Disarm Mirana so auto-attacks on the nearby foe do not break invisibility while fading.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    grant_talent(&mut f.world, f.hero, 3); // L15R: +20% Moonlight Shadow evasion
    grant_talent(&mut f.world, f.hero, 6); // L25L: -30s Moonlight Shadow CD
    let r_slot = mirana_slot_index(&f.world, f.hero, AbilityId::MOONLIGHT_SHADOW);

    let ev_before = stats_of(&f.world, f.hero).evasion;
    let ms_before = stats_of(&f.world, f.hero).move_speed.to_int();
    f.cast(0, r_slot, Target::None);
    f.step(20); // Past 0.5s cast point, still inside 1.5s fade delay.

    assert!(
        stats_of(&f.world, f.hero).move_speed.to_int() > ms_before,
        "Moonlight Shadow must grant bonus MS immediately"
    );
    assert!(
        stats_of(&f.world, f.hero).evasion != ev_before,
        "L15R must grant +20% evasion during Moonlight Shadow"
    );
    assert!(
        !stats_of(&f.world, f.hero).hides,
        "Hero must not be invisible before fade delay finishes"
    );
    let cd = f.world.abilities.get(f.hero).unwrap().slots[usize::from(r_slot)].cooldown;
    assert!(
        cd <= 2150,
        "L25L -30s CD must reduce 100s CD to 70s (~2100 ticks), got {cd}"
    );

    // Wait for 1.5s (45 ticks) fade delay to complete -> invisible!
    f.step(50);
    assert!(
        stats_of(&f.world, f.hero).hides,
        "Hero must turn invisible after fade delay"
    );

    // Breaking invisibility resets fade timer, then re-fades while duration remains.
    f.world.reveal(f.hero, false);
    assert!(
        !stats_of(&f.world, f.hero).hides,
        "Attacking/casting must break Moonlight Shadow invisibility"
    );
    f.step(50);
    assert!(
        stats_of(&f.world, f.hero).hides,
        "Moonlight Shadow must re-fade to invisible while duration remains"
    );

    // ResetHero cleanly tears down all Mirana runtime state.
    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    f.step(2);
    assert!(
        f.world.mirana.moonlight.is_empty(),
        "ResetHero must clear Moonlight Shadow state"
    );
    assert!(
        !f.world.modifiers.get(f.hero).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == EffectId::MOONLIGHT_SHADOW)
        }),
        "ResetHero must strip Moonlight Shadow modifier"
    );
}

#[test]
fn mirana_celestial_quiver_empowers_items_only_on_its_own_attack() {
    for (auto_cast, manual, expected_bp) in [
        (false, false, 10_000),
        (true, false, 12_000),
        (false, true, 12_000),
    ] {
        let mut f = mirana_arena(350);
        give_item(&mut f.world, f.hero, SlotId(0), ItemId::DESOLATOR);
        let slot = mirana_slot_index(&f.world, f.hero, AbilityId::CELESTIAL_QUIVER);
        if auto_cast {
            f.order(
                0,
                Order::ToggleAuto {
                    slot: AbilitySlot(slot),
                },
            );
        }
        let target = Target::Unit(wire_id(f.foe));
        if manual {
            f.cast(0, slot, target);
        } else {
            f.order(0, Order::Attack { target });
        }
        f.step(30);
        let potency = f
            .world
            .modifiers
            .get(f.foe)
            .unwrap()
            .active()
            .find_map(|m| {
                if let ModifierKind::Laid {
                    item: ItemId::DESOLATOR,
                    potency,
                    ..
                } = m.kind
                {
                    Some(potency.basis_points())
                } else {
                    None
                }
            });
        assert_eq!(potency, Some(expected_bp));
    }
}

#[test]
fn mirana_celestial_quiver_autocast_leaves_tower_attacks_unempowered() {
    let mut f = mirana_arena(1200);
    let tower = f.world.spawn_unit(
        &bota_core::TOWERS[0],
        Team::Dire,
        f.mid + Vec2::from_ints(350, 0),
    );
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::DESOLATOR);
    let slot = mirana_slot_index(&f.world, f.hero, AbilityId::CELESTIAL_QUIVER);
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(slot),
        },
    );
    assert!(
        f.world
            .ability_auto_cast(f.hero, AbilityId::CELESTIAL_QUIVER)
    );

    let before = f.hp(tower);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(tower)),
        },
    );
    f.step(30);
    assert!(f.hp(tower) < before);
    assert!(f.world.mirana.quiver_charges.is_empty());
    assert!(f.has_modifier(tower, |modifier| {
        matches!(
            modifier.kind,
            ModifierKind::Laid { item: ItemId::DESOLATOR, potency, .. }
                if potency == bota_core::ItemPotency::FULL
        )
    }));
}

#[test]
fn mirana_moonlight_shadow_amplifies_only_the_casters_attacks_and_spells() {
    let mut f = mirana_arena(800);
    set_mirana_skills(&mut f, 18, 0, 0, 0, 3);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (-300, 0));
    let before = [stats_of(&f.world, f.hero), stats_of(&f.world, ally)];
    let slot = mirana_slot_index(&f.world, f.hero, AbilityId::MOONLIGHT_SHADOW);
    f.cast(0, slot, Target::None);
    f.step(20);

    for (unit, old, bonus) in [(f.hero, before[0], 1500), (ally, before[1], 0)] {
        let now = stats_of(&f.world, unit);
        assert_eq!(
            now.damage_amp_bp(DamageKind::Physical),
            old.damage_amp_bp(DamageKind::Physical) + bonus
        );
        for kind in [DamageKind::Magical, DamageKind::Physical, DamageKind::Pure] {
            assert_eq!(
                now.spell_damage_amp_bp(kind),
                old.spell_damage_amp_bp(kind) + bonus
            );
        }
        assert!(f.has_effect(unit, EffectId::MOONLIGHT_SHADOW));
    }
}

#[test]
fn mirana_scepter_arrow_only_storms_visible_enemies_along_the_primary_path() {
    let mut f = mirana_arena(400);
    set_mirana_skills(&mut f, 25, 4, 4, 0, 0);
    grant_scepter(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 7);
    let hidden = f.spawn_seated(2, Team::Dire, HeroId::PUDGE, (400, 80));
    f.world.all_vision = false;
    f.world.put_modifier(
        hidden,
        Modifier::new(
            ModifierKind::ItemInvis {
                effect: EffectId::SHADOW_BLADE_INVIS,
                fade_left: 0,
                move_pct: 0,
                backstab_damage: 0,
                break_ticks: 0,
                magic_barrier_left: 0,
                phased: false,
            },
            Some(hidden),
            None,
            Some(100),
        ),
    );
    f.world.refresh_stats();
    f.world.refresh_sight();
    assert!(f.world.can_see_of(f.hero, f.foe));
    assert!(!f.world.can_see_of(f.hero, hidden));

    assert!(
        f.world
            .cast_sacred_arrow(f.hero, 3, Target::Pos(f.pos(f.foe)))
    );
    f.world.tick_mirana();
    let targets: Vec<_> = f.world.hits.iter().map(|hit| hit.target).collect();
    assert_eq!(targets, [f.foe]);
}

#[test]
fn mirana_sacred_arrow_impact_leaves_vision_for_3110_ms() {
    let mut f = mirana_arena(150);
    set_mirana_skills(&mut f, 4, 0, 1, 0, 0);
    let impact = f.pos(f.foe);
    assert!(f.world.cast_sacred_arrow(f.hero, 0, Target::Pos(impact)));
    for _ in 0..5 {
        f.world.tick_mirana();
    }
    let ticks = bota_core::Ms::secs("3.11").ticks();
    assert!(f.world.fow_viewers.iter().any(|viewer| {
        viewer.side == Team::Radiant && viewer.at == impact && viewer.until == f.world.tick + ticks
    }));
}
