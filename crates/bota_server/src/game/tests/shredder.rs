//! End-to-end simulation tests for Timbersaw (`npc_dota_hero_shredder`, Dota 7.42).

use bota_core::{ModFlags, ModifierKind, StatDelta, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, DamageKind, DraftedKit, EffectId, EventKind, Fixed, HeroId,
    Inflictor, Order, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, stats_of};
use crate::game::{
    Command, Dispel, DispelPower, Entity, Event, Hit, Modifier, RemovalReason, TeardownReason,
    Tree, wire_id,
};

/// The events of the next `ticks` ticks.
fn run(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks).flat_map(|_| f.world.step()).collect()
}

/// What `ability` dealt to `target` in `events`, hit by hit, as damage events tell it.
fn hits_of(events: &[Event], target: Entity, ability: AbilityId) -> Vec<(DamageKind, i32)> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: hit,
                kind,
                amount,
                inflictor: Some(Inflictor::Ability(by)),
                ..
            } if hit == wire_id(target) && by == ability => Some((kind, amount)),
            _ => None,
        })
        .collect()
}

/// Whether two fixed-point values differ by no more than float rounding.
fn near(a: Fixed, b: Fixed) -> bool {
    (a - b).abs() <= Fixed::from_ratio(1, 1000)
}

fn mana_of(f: &HeroTestFixture, e: crate::game::Entity) -> Fixed {
    f.world.mana.get(e).map_or(Fixed::ZERO, |m| m.mana)
}

#[test]
fn shredder_l1_stats_and_exposure_therapy_match_742_vpk_and_replay() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 300);
    let st = stats_of(&f.world, f.hero);

    assert_eq!(st.primary, Some(Attribute::Strength));
    assert_eq!(st.attributes.strength, Fixed::from_int(23));
    assert_eq!(st.attributes.agility, Fixed::from_int(13));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(24));
    assert_eq!(st.move_speed, Fixed::from_int(280));
    assert_eq!(st.attack_range, Fixed::from_int(150));
    assert_eq!(st.attack_time, 1700);
    assert_eq!(
        f.world.carried_level(f.hero, AbilityId::EXPOSURE_THERAPY),
        1
    );

    // Exposure Therapy restores mana per tree felled and respects Break; L20R also heals HP.
    let tree_pos = f.mid + Vec2::from_ints(120, 0);
    f.world.trees.plant(tree_pos, 600);
    if let Some(m) = f.world.mana.get_mut(f.hero) {
        m.mana = Fixed::from_int(100);
    }
    let mana_before = mana_of(&f, f.hero);
    f.world.fell_trees_along(tree_pos, tree_pos, 64, f.hero);
    // mana_restore is 4 plus 0.5 per hero level: 4.5 at level 1.
    assert_eq!(
        mana_of(&f, f.hero),
        mana_before + Fixed::from_ratio(9, 2),
        "Exposure Therapy must restore mana when Timbersaw fells a tree"
    );

    // While broken, Exposure Therapy restores nothing.
    let tree_pos2 = f.mid + Vec2::from_ints(160, 0);
    f.world.trees.plant(tree_pos2, 600);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(120)),
    );
    let mana_broken = mana_of(&f, f.hero);
    f.world.fell_trees_along(tree_pos2, tree_pos2, 64, f.hero);
    assert_eq!(
        mana_of(&f, f.hero),
        mana_broken,
        "Exposure Therapy must respect Break"
    );

    // Remove Break, grant L20R talent (`special_bonus_unique_timbersaw_exposure_therapy_health` = slot 5),
    // verify HP heal on tree fell.
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Dispelled, |h| {
            matches!(h.kind, ModifierKind::Broken)
        });
    f.set_level_and_skills(f.hero, 20, [1, 1, 1, 0, 1, 1, 1]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(5)));
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(300);
    }
    let hp_before = f.hp(f.hero);
    let tree_pos3 = f.mid + Vec2::from_ints(180, 0);
    f.world.trees.plant(tree_pos3, 600);
    f.world.fell_trees_along(tree_pos3, tree_pos3, 64, f.hero);
    assert!(
        f.hp(f.hero) >= hp_before + Fixed::from_int(12),
        "L20R talent must heal 12 HP per tree destroyed"
    );
}

#[test]
fn whirling_death_destroys_trees_deals_bonus_pure_damage_and_reduces_primary_stat() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 200);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 0, 1, 1, 1]);
    // Plant 2 trees within Whirling Death radius (325).
    f.world.trees.plant(f.mid + Vec2::from_ints(100, 0), 600);
    f.world.trees.plant(f.mid + Vec2::from_ints(-100, 0), 600);

    let foe_str_before = stats_of(&f.world, f.foe).attributes.strength;
    let foe_hp_before = f.hp(f.foe);

    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    let events = run(&mut f, 2);

    // Base L4 = 240 + 2 * 28 = 296 Pure damage (plus stat loss reduces STR hero's max HP).
    assert_eq!(
        hits_of(&events, f.foe, AbilityId::WHIRLING_DEATH),
        [(DamageKind::Pure, 296)],
        "Whirling Death must deal base + per-tree Pure damage once"
    );
    assert!(
        f.hp(f.foe) <= foe_hp_before - Fixed::from_int(296),
        "Whirling Death must deal base + per-tree Pure damage"
    );
    assert!(
        f.has_effect(f.foe, EffectId::WHIRLING_DEATH_DEBUFF),
        "Whirling Death must apply primary-stat reduction debuff"
    );
    assert!(
        stats_of(&f.world, f.foe).attributes.strength < foe_str_before,
        "Whirling Death must reduce enemy STR hero's Strength"
    );
    assert_eq!(
        f.world.trees.planted().len(),
        0,
        "Whirling Death must destroy trees within radius"
    );

    // Basic dispel removes Whirling Death debuff.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(!f.has_effect(f.foe, EffectId::WHIRLING_DEATH_DEBUFF));
}

#[test]
fn timber_chain_latches_tree_pulls_damages_path_and_stun_interrupts() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 300);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 0, 1, 1, 1]);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::TIMBER_CHAIN, 4, false),
        1200
    );

    // Plant a tree behind `f.foe` at +600x so Timber Chain pulls Timbersaw through `f.foe`.
    let tree_pos = f.mid + Vec2::from_ints(600, 0);
    f.world.trees.plant(tree_pos, 600);
    let foe_hp_before = f.hp(f.foe);

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Pos(tree_pos))
    );
    let events = run(&mut f, 25);

    let hero_pos = f.world.pos(f.hero).expect("hero pos");
    assert!(
        hero_pos.x.to_int() > f.mid.x.to_int() + 400,
        "Timber Chain must pull Timbersaw to the latched tree"
    );
    assert_eq!(
        f.world.trees.planted().len(),
        0,
        "Timber Chain must destroy the latched tree upon arrival"
    );
    assert_eq!(
        hits_of(&events, f.foe, AbilityId::TIMBER_CHAIN),
        [(DamageKind::Pure, 225)],
        "Timber Chain must deal L4 225 Pure damage to enemies along the path"
    );
    assert!(
        f.hp(f.foe) <= foe_hp_before - Fixed::from_int(215),
        "Timber Chain must deal L4 225 Pure damage to enemies along the path"
    );

    // Stun during pull interrupts Timber Chain immediately.
    let tree_pos2 = f.mid + Vec2::from_ints(0, 800);
    f.world.trees.plant(tree_pos2, 600);
    f.world.fill_pools(f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[1].cooldown = 0;
    }
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Pos(tree_pos2))
    );
    for _ in 0..20 {
        if f.has_effect(f.hero, EffectId::TIMBER_CHAIN) {
            break;
        }
        f.step(1);
    }
    assert!(
        f.has_effect(f.hero, EffectId::TIMBER_CHAIN),
        "stun must hit an active pull"
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Stunned, None, None, Some(30)),
    );
    f.step(2);
    assert!(
        !f.has_effect(f.hero, EffectId::TIMBER_CHAIN),
        "Stun must interrupt active Timber Chain pull"
    );
}

#[test]
fn reactive_armor_stacks_on_attacks_and_active_requires_scepter() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 200);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 0, 1, 1, 1]);
    let armor_before = stats_of(&f.world, f.hero).armor;
    let regen_before = stats_of(&f.world, f.hero).hp_regen;

    // Without Scepter, Reactive Armor cannot be actively cast.
    assert!(
        !f.world.begin_ability(f.hero, AbilitySlot(2), Target::None),
        "Reactive Armor active requires Aghanim's Scepter"
    );

    // Hero attack grants `stacks_per_hero_attack` (4) stacks.
    f.world.on_attack_resolved_shredder(f.foe, f.hero);
    f.world.ensure_stats(f.hero);
    assert!(f.has_effect(f.hero, EffectId::REACTIVE_ARMOR_STACK));
    // Four stacks of L4 Reactive Armor: +0.7 armor and +0.8 health regeneration per second each
    // (confirmed on the real 7.42a server: 3.9667 -> 6.7667 armor, 4.71 -> 7.91 regen per second).
    let after = stats_of(&f.world, f.hero);
    assert!(near(after.armor, armor_before + Fixed::from_ratio(28, 10)));
    assert!(near(
        after.hp_regen,
        regen_before + Fixed::from_ratio(32, 10).mul_ratio(1, 30)
    ));
}

#[test]
fn reactive_armor_bomb_explodes_for_base_damage_plus_its_unspent_shield() {
    for break_early in [false, true] {
        let mut f = HeroTestFixture::new(HeroId::SHREDDER, 375);
        f.set_level_and_skills(f.foe, 18, [0, 0, 0, 0, 1]);
        f.set_level_and_skills(f.hero, 7, [0, 0, 4, 0, 0, 0, 1]);
        grant_scepter(&mut f.world, f.hero);
        f.world.fill_pools(f.hero);
        assert!(f.world.begin_ability(f.hero, AbilitySlot(2), Target::None));
        assert!(f.has_effect(f.hero, EffectId::REACTIVE_ARMOR_BOMB));
        if break_early {
            f.world
                .push_hit(Some(f.foe), f.hero, 151, DamageKind::Pure, None);
        }
        let foe = wire_id(f.foe);
        let expected_damage = if break_early { 200 } else { 1000 };
        let expected = expected_damage_at(&f, expected_damage);
        let results: Vec<_> = (0..if break_early { 2 } else { 240 })
            .flat_map(|_| f.world.step())
            .filter_map(|event| match event.kind() {
                EventKind::Damaged {
                    target,
                    kind: DamageKind::Magical,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::REACTIVE_ARMOR)),
                    ..
                } if target == foe => Some(amount),
                _ => None,
            })
            .collect();
        assert_eq!(results, [expected]);
        assert!(!f.has_effect(f.hero, EffectId::REACTIVE_ARMOR_BOMB));
        assert!(f.world.shredder.bombs.is_empty());
    }
}

fn expected_damage_at(f: &HeroTestFixture, damage: i32) -> i32 {
    let target = stats_of(&f.world, f.foe);
    super::hero_harness::reported_damage(
        damage,
        DamageKind::Magical,
        target.armor,
        target.magic_resist_bp,
    )
}

#[test]
fn flamethrower_shard_and_chakram_with_return_and_reset_teardown() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 250);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 0, 3, 3, 1]);
    grant_shard(&mut f.world, f.hero);
    f.world.fill_pools(f.hero);

    if let (Some(hp), Some(fp)) = (f.world.pos(f.hero), f.world.pos(f.foe))
        && let Some(t) = f.world.transform.get_mut(f.hero)
    {
        t.facing = bota_core::facing_towards(hp, fp);
    }
    let foe_hp_before = f.hp(f.foe);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(3), Target::None));
    assert!(f.has_effect(f.hero, EffectId::FLAMETHROWER));
    f.step(20);
    assert!(
        f.has_effect(f.foe, EffectId::FLAMETHROWER_DAMAGE),
        "Flamethrower cone must apply burn + slow debuff to enemy in front"
    );
    assert!(f.hp(f.foe) < foe_hp_before);

    // Cast Chakram (slot 4) at `f.foe`'s position.
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(4), Target::Pos(foe_pos))
    );
    assert!(
        f.has_effect(f.hero, EffectId::CHAKRAM_DISARM),
        "Chakram must disarm Timbersaw while saw is out"
    );
    assert!(f.world.disarmed(f.hero));
    f.step(20);
    assert!(
        f.has_effect(f.foe, EffectId::CHAKRAM_DEBUFF),
        "Chakram must apply missing-HP slow debuff to enemy"
    );

    // Cast Return Chakram (slot 5) and verify disarm clears when saw returns.
    assert!(f.world.begin_ability(f.hero, AbilitySlot(5), Target::None));
    f.step(25);
    assert!(
        !f.has_effect(f.hero, EffectId::CHAKRAM_DISARM),
        "Return Chakram must remove disarm when saw reaches Timbersaw"
    );

    // ResetHero cleanly tears down active Chakram & Flamethrower state.
    f.world.fill_pools(f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[4].cooldown = 0;
    }
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(4), Target::Pos(foe_pos))
    );
    f.world
        .teardown_unit_combat_state(f.hero, TeardownReason::Reset);
    assert!(f.world.shredder.chakrams.is_empty());
    assert!(f.world.shredder.flamethrowers.is_empty());
    assert!(!f.has_effect(f.hero, EffectId::CHAKRAM_DISARM));
}

#[test]
fn chakram_recall_replaces_its_projected_slot_in_a_full_draft_bar() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 200);
    let kit = DraftedKit {
        slot: SlotId(0),
        abilities: vec![
            AbilityId::RAZE_NEAR,
            AbilityId::FLAK_CANNON,
            AbilityId::WHIRLING_DEATH,
            AbilityId::CHAKRAM,
        ],
    };
    f.world
        .abilities
        .insert(f.hero, crate::game::drafted_hero_kit(HeroId::SVEN, &kit));
    f.world.drafted_kits.enabled = true;
    f.world.drafted_kits.kits.push(kit);
    f.set_level_and_skills(f.hero, 18, [1, 1, 4, 3, 1, 1]);
    grant_shard(&mut f.world, f.hero);
    grant_scepter(&mut f.world, f.hero);
    f.world.fill_pools(f.hero);
    let cast = |f: &mut HeroTestFixture, ability, target| {
        let view = f.world.view(Team::Radiant);
        let bar = &view
            .units
            .iter()
            .find(|unit| unit.id == wire_id(f.hero))
            .unwrap()
            .abilities;
        assert_eq!(bar.len(), bota_proto::game_limits::MAX_ABILITY_SLOTS);
        let index = bar
            .iter()
            .position(|held| held.id == ability)
            .expect("slot on projected bar");
        if ability == AbilityId::RETURN_CHAKRAM {
            assert_eq!(bar[index].level, Some(3));
            assert_eq!(bar[index].learnable, Some(false));
        }
        f.world.advance_checked(&[Command {
            slot: SlotId(0),
            unit: None,
            order: Order::Cast {
                slot: AbilitySlot(index as u8),
                target,
            },
            queue: false,
            seq: 0,
        }]);
        assert!(f.world.refused.is_empty(), "{:?}", f.world.refused);
        index
    };

    cast(&mut f, AbilityId::FLAMETHROWER, Target::None);
    f.step(12);
    assert!(f.has_effect(f.hero, EffectId::FLAMETHROWER));
    let aim = f.pos(f.foe);
    let chakram = cast(&mut f, AbilityId::CHAKRAM, Target::Pos(aim));
    f.step(20);
    assert!(f.has_effect(f.hero, EffectId::CHAKRAM_DISARM));
    let recall = cast(&mut f, AbilityId::RETURN_CHAKRAM, Target::None);
    assert_eq!(chakram, recall);
    f.step(20);
    assert!(!f.has_effect(f.hero, EffectId::CHAKRAM_DISARM));
    let view = f.world.view(Team::Radiant);
    let bar = &view
        .units
        .iter()
        .find(|unit| unit.id == wire_id(f.hero))
        .unwrap()
        .abilities;
    assert_eq!(bar[chakram].id, AbilityId::CHAKRAM);
    assert!(bar[chakram].cooldown_left > 0);
}

#[test]
fn timber_chain_uses_stable_tree_identity_when_an_earlier_tree_is_removed() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 300);
    f.set_level_and_skills(f.hero, 7, [0, 4, 0, 0, 0, 0, 1]);
    let earlier = f.mid + Vec2::from_ints(0, 400);
    let latch = f.mid + Vec2::from_ints(900, 0);
    let unrelated = f.mid + Vec2::from_ints(900, 200);
    for at in [earlier, latch, unrelated] {
        f.world.trees.plant(at, 600);
    }
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Pos(latch))
    );
    for _ in 0..20 {
        if f.has_effect(f.hero, EffectId::TIMBER_CHAIN) {
            break;
        }
        f.step(1);
    }
    assert!(f.has_effect(f.hero, EffectId::TIMBER_CHAIN));
    let earlier_id = f.world.trees.planted()[0].id;
    f.world.fell_tree(Tree::Planted(earlier_id), f.foe);
    f.step(30);
    assert_eq!(
        f.world
            .trees
            .planted()
            .iter()
            .map(|tree| tree.at)
            .collect::<Vec<_>>(),
        [unrelated]
    );
}

#[test]
fn reactive_armor_stacks_on_evasion_blind_and_uphill_misses() {
    for (evasion, blind, uphill) in [(100, 0, false), (0, -100, false), (0, 0, true)] {
        let mut f = HeroTestFixture::new(HeroId::SHREDDER, 200);
        f.set_level_and_skills(f.hero, 1, [0, 0, 1, 0, 0, 0, 1]);
        f.world.put_modifier(
            f.foe,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
        );
        for (unit, evasion_pct) in [(f.hero, evasion), (f.foe, blind)] {
            f.world.put_modifier(
                unit,
                Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::GHOST_FORM,
                        delta: StatDelta {
                            evasion_pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::UNDISPELLABLE,
                        stackable: false,
                    },
                    None,
                    None,
                    None,
                ),
            );
        }
        let mut missed = false;
        for _ in 0..40 {
            let mut hit = Hit::spell(
                Some(f.foe),
                None,
                f.hero,
                1,
                DamageKind::Physical,
                rules::NOMINAL_BP,
            );
            hit.attack = true;
            hit.spell = false;
            hit.uphill = uphill;
            f.world.hits.push_back(hit);
            let events = f.world.step();
            if events.iter().any(|event| matches!(event.kind(), EventKind::Missed { target, .. } if target == wire_id(f.hero))) {
                assert!(f.has_modifier(f.hero, |held| matches!(held.kind, ModifierKind::Stacks {
                    effect: EffectId::REACTIVE_ARMOR_STACK, stacks: 4, ..
                })));
                missed = true;
                break;
            }
            f.world
                .remove_modifiers_where(f.hero, RemovalReason::Consumed, |held| {
                    held.kind.effect_id() == EffectId::REACTIVE_ARMOR_STACK
                });
        }
        assert!(missed, "evasion {evasion}, blind {blind}, uphill {uphill}");
    }
}

#[test]
fn reactive_armor_keeps_fractional_regen_and_counts_debuff_immune_heroes() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 375);
    f.set_level_and_skills(f.hero, 10, [0, 0, 1, 0, 0, 0, 1]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(1)));
    let regen = stats_of(&f.world, f.hero).hp_regen;
    f.world.on_attack_resolved_shredder(f.foe, f.hero);
    assert_eq!(
        stats_of(&f.world, f.hero).hp_regen - regen,
        Fixed::from_ratio(3, 30)
    );

    grant_scepter(&mut f.world, f.hero);
    f.world.fill_pools(f.hero);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    assert!(f.world.begin_ability(f.hero, AbilitySlot(2), Target::None));
    f.world.settle();
    for _ in 0..rules::TICKS_PER_SECOND {
        f.world.tick_shredder();
    }
    let remaining = f
        .world
        .modifiers
        .get(f.hero)
        .unwrap()
        .active()
        .find_map(|held| match held.kind {
            ModifierKind::Barrier {
                effect: EffectId::REACTIVE_ARMOR_BOMB,
                remaining,
                ..
            } => Some(remaining),
            _ => None,
        });
    assert_eq!(remaining, Some(325));
    f.world
        .push_hit(Some(f.foe), f.hero, 326, DamageKind::Pure, None);
    let expected = expected_damage_at(&f, 200);
    assert!(
        f.world
            .step()
            .iter()
            .any(|event| matches!(event.kind(), EventKind::Damaged {
        target, kind: DamageKind::Magical, amount,
        inflictor: Some(Inflictor::Ability(AbilityId::REACTIVE_ARMOR)), ..
    } if target == wire_id(f.foe) && amount == expected && amount > 0))
    );
}

#[test]
fn whirling_death_and_stationary_chakram_leave_dormant_debuffs_during_immunity() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 200);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0, 1, 1, 1]);
    let original = stats_of(&f.world, f.foe);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(30)),
    );
    f.world.settle();
    let foe_pos = f.pos(f.foe);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(4), Target::Pos(foe_pos))
    );
    f.step(18);
    assert_eq!(f.hp(f.foe), f.max_hp(f.foe));
    assert_eq!(stats_of(&f.world, f.foe).move_speed, original.move_speed);
    assert_eq!(stats_of(&f.world, f.foe).attributes, original.attributes);
    assert!(f.has_effect(f.foe, EffectId::WHIRLING_DEATH_DEBUFF));
    // Drop HP and let the travel modifier expire. The stationary saw refreshes the dormant slow.
    f.world.health.get_mut(f.foe).unwrap().hp = Fixed::from_int(500);
    f.step(11);
    assert!(f.has_effect(f.foe, EffectId::CHAKRAM_DEBUFF));
    assert_eq!(stats_of(&f.world, f.foe).move_speed, original.move_speed);
    f.step(2);
    assert!(stats_of(&f.world, f.foe).move_speed < original.move_speed);
    assert!(stats_of(&f.world, f.foe).attributes.strength < original.attributes.strength);
}

#[test]
fn stationary_chakram_does_not_cut_new_trees_or_slow_a_full_health_target() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 250);
    f.set_level_and_skills(f.hero, 7, [0, 0, 0, 0, 1, 1, 1]);
    let aim = f.pos(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(4), Target::Pos(aim))
    );
    for _ in 0..20 {
        if f.world.shredder.chakrams[0].phase == 1 {
            break;
        }
        f.step(1);
    }
    assert_eq!(f.world.shredder.chakrams[0].phase, 1);
    let tree = aim + Vec2::from_ints(0, 30);
    f.world.trees.plant(tree, 600);
    f.world.fill_pools(f.foe);
    let base_move = bota_core::hero_def(HeroId::PUDGE).unwrap().unit.move_speed;
    f.step(1);
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        Fixed::from_int(base_move)
    );
    assert_eq!(f.world.trees.planted()[0].at, tree);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(5), Target::None));
    f.step(1);
    assert!(f.world.trees.planted().is_empty());
}

#[test]
fn chakram_tree_felling_is_only_told_to_sides_that_see_the_spot() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 1100);
    f.set_level_and_skills(f.hero, 7, [0, 0, 0, 0, 1, 1, 1]);
    f.world.all_vision = false;
    let tree = f.pos(f.foe) + Vec2::from_ints(0, 140);
    f.world.trees.plant(tree, 600);
    f.world.settle();
    assert!(!f.world.can_see_point(Team::Radiant, tree));
    assert!(f.world.can_see_point(Team::Dire, tree));
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(4), Target::Pos(tree))
    );
    let fallen = (0..40)
        .flat_map(|_| f.world.step())
        .find(|event| matches!(event.kind(), EventKind::TreeFelled { at, .. } if at == tree))
        .expect("travel cuts the tree");
    assert!(!fallen.visible_to().tells(Team::Radiant));
    assert!(fallen.visible_to().tells(Team::Dire));
}

#[test]
fn flamethrower_faces_forward_and_keeps_half_point_building_damage() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 175);
    grant_shard(&mut f.world, f.hero);
    let behind = f.spawn_seated(2, Team::Dire, HeroId::LION, (-50, 0));
    let tower = f.world.spawn_unit(
        &bota_core::TOWERS[0],
        Team::Dire,
        f.mid + Vec2::from_ints(370, 30),
    );
    f.world.settle();
    f.world.transform.get_mut(f.hero).unwrap().facing =
        bota_core::facing_towards(f.mid, f.pos(f.foe));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(3), Target::None));
    for _ in 0..16 {
        f.world.tick_shredder();
    }
    let damage: Vec<_> = f
        .world
        .hits
        .iter()
        .filter_map(|hit| {
            (hit.target == tower
                && hit.inflictor == Some(Inflictor::Ability(AbilityId::FLAMETHROWER)))
            .then_some(hit.amount)
        })
        .collect();
    assert_eq!(damage, [17, 18]);
    assert!(f.has_effect(f.foe, EffectId::FLAMETHROWER_DAMAGE));
    assert!(!f.has_effect(behind, EffectId::FLAMETHROWER_DAMAGE));
}

fn start_timber_pull(f: &mut HeroTestFixture) {
    f.set_level_and_skills(f.hero, 7, [0, 4, 0, 0, 0, 0, 1]);
    let tree = f.mid + Vec2::from_ints(900, 0);
    f.world.trees.plant(tree, 600);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Pos(tree))
    );
    for _ in 0..20 {
        if f.has_effect(f.hero, EffectId::TIMBER_CHAIN) {
            return;
        }
        f.step(1);
    }
    panic!("Timber Chain must latch before the test changes the caster's orders");
}

#[test]
fn timber_chain_locks_walking_until_the_pull_ends() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 400);
    start_timber_pull(&mut f);
    let before = f.pos(f.hero);
    let toward = before + Vec2::from_ints(0, 400);
    f.world.transform.get_mut(f.hero).unwrap().facing = bota_core::facing_towards(before, toward);
    f.order(0, Order::MoveDirection { toward });

    assert!(f.has_effect(f.hero, EffectId::TIMBER_CHAIN));
    assert!(f.pos(f.hero).x > before.x);
    assert_eq!(
        f.pos(f.hero).y,
        before.y,
        "walking must not move the caster off the pull path"
    );
    f.step(25);
    assert!(!f.has_effect(f.hero, EffectId::TIMBER_CHAIN));
    assert!(
        f.pos(f.hero).y > before.y,
        "the move order must resume after the pull"
    );
}

#[test]
fn timber_chain_recast_that_misses_clears_the_old_pull_modifier() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 400);
    start_timber_pull(&mut f);
    f.step(2);
    assert!(f.world.disarmed(f.hero));
    assert!(stats_of(&f.world, f.hero).phased);

    f.world.fill_pools(f.hero);
    f.world.abilities.get_mut(f.hero).unwrap().slots[1].cooldown = 0;
    let aim = f.pos(f.hero) + Vec2::from_ints(0, 900);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Pos(aim))
    );
    assert!(!f.has_effect(f.hero, EffectId::TIMBER_CHAIN));
    f.step(30);
    assert!(
        f.world.shredder.chains.is_empty(),
        "the second shot must miss"
    );
    assert_eq!(f.world.trees.planted().len(), 1);
    assert!(!f.world.disarmed(f.hero));
    assert!(!stats_of(&f.world, f.hero).phased);
}

/// A Flamethrower burn refreshed on a status-resistant foe lasts what a fresh one would: the
/// resisted linger time, which is its full length too, so every view a client is shown holds.
#[test]
fn flamethrower_refresh_on_a_resistant_foe_keeps_the_resisted_length_within_its_full_length() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 175);
    grant_shard(&mut f.world, f.hero);
    f.world.settle();
    f.world.transform.get_mut(f.hero).expect("a body").facing =
        bota_core::facing_towards(f.mid, f.pos(f.foe));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(3), Target::None));
    let mut lengths = Vec::new();
    for tick in 0..30 {
        f.world
            .stats
            .get_mut(f.foe)
            .expect("stats")
            .status_resist_bp = 5000;
        f.world.tick_shredder();
        let burn = f.world.modifiers.get(f.foe).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::FLAMETHROWER_DAMAGE)
                .copied()
        });
        if let Some(burn) = burn {
            assert!(burn.ticks_left <= burn.ticks_total, "tick {tick}: {burn:?}");
            lengths.push(burn.ticks_total.expect("a timed burn"));
        }
        let _ = f.world.view_full();
    }
    assert!(lengths.len() > 1, "the burn was put on and refreshed");
    assert!(
        lengths.iter().all(|&length| length == 30),
        "a refresh is resisted as the first burn was: 2 s of linger at 50% status resistance is 1 s: {lengths:?}"
    );
}

#[test]
fn timber_chain_aimed_at_an_unseen_unit_is_refused() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 300);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 0, 1, 1, 1]);
    f.world.all_vision = false;
    let invis = ModifierKind::StatMod {
        effect: EffectId::SHADOW_BLADE_INVIS,
        stackable: false,
        delta: StatDelta::ZERO,
        flags: ModFlags::INVISIBLE,
    };
    f.world
        .put_modifier(f.foe, Modifier::new(invis, None, None, Some(60)));
    f.world.refresh_stats();
    f.world.refresh_sight();
    let at_foe = Target::Unit(wire_id(f.foe));
    assert!(
        !f.world.cast_timber_chain(f.hero, 3, at_foe),
        "Timber Chain must not aim at a unit the caster cannot see"
    );
    assert!(f.world.shredder.chains.is_empty());

    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Expired, |held| {
            held.kind.effect_id() == EffectId::SHADOW_BLADE_INVIS
        });
    f.world.refresh_stats();
    f.world.refresh_sight();
    assert!(f.world.cast_timber_chain(f.hero, 3, at_foe));
}

/// Laying the forest from nothing must give what laying it only about the
/// trees that came or went left: the same sight block, the same circles and
/// room on the ground, and the same lane routes.
pub(super) fn assert_forest_laid_as_from_scratch(world: &mut crate::game::World) {
    let planted: Vec<Vec2> = world.trees.planted().iter().map(|tree| tree.at).collect();
    let sight = bota_core::SightBlock::lay(
        &|at| world.ground.tier(at),
        &crate::game::build_fow_walls(world.terrain),
        world.trees.rooted_standing(),
        planted.iter().copied(),
    );
    assert!(
        world.sight_block == sight,
        "the sight block differs from one laid afresh"
    );

    let mut circles = Vec::new();
    for entity in world.entities.iter() {
        let structure = world
            .kind
            .get(entity)
            .is_some_and(|kind| bota_core::kind_def(*kind).structure);
        if !structure || !world.alive(entity) || world.walked_through(entity) {
            continue;
        }
        if let (Some(at), Some(hull)) = (world.transform.get(entity), world.hull.get(entity)) {
            circles.push((at.pos, hull.collision));
        }
    }
    let mut ground = world.clearance.terrain_only();
    ground.set_trees(world.trees.rooted_standing(), planted.iter().copied());
    ground.set_circles(circles);
    assert_eq!(world.clearance.circles(), ground.circles());
    for ny in 0..rules::WALK_CELLS {
        for nx in 0..rules::WALK_CELLS {
            assert_eq!(
                world.clearance.room_at((nx, ny)),
                ground.room_at((nx, ny)),
                "room at node {nx},{ny}"
            );
        }
    }

    let lanes = crate::game::lane_routes_on(
        world.map,
        &world.rules,
        &ground,
        &mut crate::game::Planner::new(),
    )
    .map(|side| side.map(|route| route.unwrap_or_else(|blocked| blocked.prefix)));
    assert!(
        world.walked_lanes() == &lanes,
        "the lane routes differ from ones laid afresh"
    );
}

fn map_world() -> (crate::game::World, crate::game::Entity) {
    let world = crate::game::World::on_map(bota_core::map_of(bota_proto::MapId(0)));
    let feller = world.entities.iter().next().expect("a map has buildings");
    (world, feller)
}

#[test]
fn felling_one_map_tree_lays_sight_and_ground_as_from_scratch() {
    let (mut world, feller) = map_world();
    let index = world.trees.spots().len() / 2;
    let before = world.sight_block.clone();
    world.fell_tree(Tree::Rooted(index), feller);
    assert!(!world.trees.rooted_stands(index));
    assert!(
        world.sight_block != before,
        "felling a tree must open sight"
    );
    assert_forest_laid_as_from_scratch(&mut world);
}

#[test]
fn felling_one_of_two_overlapping_map_trees_keeps_their_shared_cells_closed() {
    let (mut world, feller) = map_world();
    let spots = world.trees.spots().to_vec();
    let (felled, kept, shared) = (0..spots.len())
        .find_map(|i| {
            world.trees.rooted_near(spots[i], 4096 << 16).find_map(|j| {
                let shared = bota_core::tree_cells(spots[i])
                    .find(|cell| bota_core::tree_cells(spots[j]).any(|other| other == *cell));
                (j != i).then_some(()).and(shared).map(|cell| (i, j, cell))
            })
        })
        .expect("the map has trees close enough to share a cell");
    world.fell_tree(Tree::Rooted(felled), feller);
    let tier = world.ground.tier(spots[kept]);
    assert!(
        world.sight_block.stops(shared, tier),
        "the tree still standing must keep its cells closed"
    );
    assert_forest_laid_as_from_scratch(&mut world);

    world.tick += rules::TREE_REGROW_TICKS + rules::TICKS_PER_SECOND;
    world.tick_forest();
    assert!(
        world.trees.rooted_stands(felled),
        "the felled tree grows back"
    );
    assert_forest_laid_as_from_scratch(&mut world);
}

#[test]
fn laying_ground_that_did_not_change_keeps_every_route() {
    let (mut world, _) = map_world();
    world.walked_lanes();
    world.lay_passability();
    assert!(
        world.lane_routes.is_some(),
        "unchanged ground must keep the lane routes"
    );
    world.lay_sight_block();
    assert_forest_laid_as_from_scratch(&mut world);
}

#[test]
fn timber_chain_felling_its_tree_lays_sight_and_ground_as_from_scratch() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 300);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 0, 1, 1, 1]);
    let tree_pos = f.mid + Vec2::from_ints(600, 0);
    for offset in [0, 48, 96] {
        f.world
            .trees
            .plant(tree_pos + Vec2::from_ints(offset, offset), 600);
    }
    f.world.lay_forest();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Pos(tree_pos))
    );
    f.step(25);
    assert_eq!(
        f.world.trees.planted().len(),
        2,
        "the latched tree is felled"
    );
    assert_forest_laid_as_from_scratch(&mut f.world);

    f.world.fell_trees_along(tree_pos, tree_pos, 300, f.hero);
    assert!(f.world.trees.planted().is_empty());
    assert_forest_laid_as_from_scratch(&mut f.world);
}
