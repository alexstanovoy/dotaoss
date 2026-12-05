//! End-to-end tests for Bane (`npc_dota_hero_bane`).

use bota_core::{ModifierKind as Mk, NeutralKind, rules};
use bota_proto::{
    AbilityId as Ab, AbilitySlot, Cheat, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, Order,
    SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard};
use crate::game::{Entity, Hit, UnitOrder, World, wire_id};

fn set_bane_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::ENFEEBLE => q,
                    Ab::BRAIN_SAP => w,
                    Ab::NIGHTMARE => e,
                    Ab::FIENDS_GRIP => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
    f.world.sync_shard_abilities();
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn slot_of(world: &World, unit: Entity, id: Ab) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

#[test]
fn bane_spawn_stats_and_ichor_of_nyctasha_innate() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 500);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(23));
    assert_eq!(s1.attributes.agility, Fixed::from_int(23));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(23));
    assert_eq!(s1.move_speed, Fixed::from_int(305));
    assert_eq!(f.world.carried_level(f.hero, Ab::ICHOR_OF_NYCTASHA), 1);

    set_bane_skills(&mut f, 7, 4, 4, 0, 0);
    let q = slot_of(&f.world, f.hero, Ab::ENFEEBLE);
    let enemy = Target::Unit(wire_id(f.foe));
    f.cast(0, q, enemy);
    f.step(10);
    assert!(f.has_effect(f.foe, Ef::BANE_ENFEEBLE));
    assert_eq!(terrors(&f, f.foe), 0);

    f.world.cheats = true;
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (420, 0));
    f.world.health.get_mut(f.foe).unwrap().hp = Fixed::ONE;
    f.order(2, Order::Attack { target: enemy });
    f.step(25);
    assert!(!f.world.alive(f.foe));
    assert_eq!(terrors(&f, f.foe), 1);

    f.order(
        1,
        Order::Cheat {
            cheat: Cheat::Respawn,
        },
    );
    assert!(f.world.alive(f.foe));
    assert_eq!(terrors(&f, f.foe), 1);
    assert_eq!(f.world.stats.get(f.foe).unwrap().status_resist_bp, 0);

    let creep =
        super::hero_harness::spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(300, 0));
    refresh_bane(&mut f);
    f.cast(0, q, Target::Unit(wire_id(creep)));
    f.step(12);
    assert!(f.has_effect(creep, Ef::BANE_ENFEEBLE));
    assert_eq!(terrors(&f, creep), 0);
    assert!(f.world.alive(ally));
}

fn terrors(f: &HeroTestFixture, victim: Entity) -> u32 {
    f.world
        .modifiers
        .get(victim)
        .into_iter()
        .flat_map(|mods| mods.active())
        .find(|held| held.kind.effect_id() == Ef::BANE_ICHOR_DEBUFF && held.source == Some(f.hero))
        .and_then(|held| held.kind.stacks())
        .unwrap_or(0)
}

/// Amounts of every blow `victim` took over `ticks`, in the order they landed.
fn damage_over(victim: Entity, f: &mut HeroTestFixture, ticks: u32) -> Vec<i32> {
    let mut taken = Vec::new();
    for _ in 0..ticks {
        for event in f.world.advance_trusted(&[]) {
            if let bota_proto::EventKind::Damaged { target, amount, .. } = event.kind()
                && target == wire_id(victim)
            {
                taken.push(amount);
            }
        }
    }
    taken
}

/// Amounts of every blow of `ability` that `victim` took over `ticks`, an auto-attack left out.
fn ability_damage_over(
    victim: Entity,
    f: &mut HeroTestFixture,
    ability: Ab,
    ticks: u32,
) -> Vec<i32> {
    let mut taken = Vec::new();
    for _ in 0..ticks {
        for event in f.world.advance_trusted(&[]) {
            if let bota_proto::EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(from)),
                ..
            } = event.kind()
                && target == wire_id(victim)
                && from == ability
            {
                taken.push(amount);
            }
        }
    }
    taken
}

/// What `unit` mends by itself over `ticks`.
fn regeneration_over(f: &HeroTestFixture, unit: Entity, ticks: i32) -> Fixed {
    f.world.stats.get(unit).unwrap().hp_regen * Fixed::from_int(ticks)
}

fn refresh_bane(f: &mut HeroTestFixture) {
    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::RefreshHero {
                spells: true,
                health: false,
            },
        },
    );
}

#[test]
fn enfeeble_damage_cast_range_reduction_dot_bkb_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 500);
    set_bane_skills(&mut f, 15, 4, 0, 0, 0);
    let foe_dmg_before = f.world.stats.get(f.foe).unwrap().damage;
    let foe_reach_before = f.world.reach_of(f.foe, 1000);

    let q_slot = slot_of(&f.world, f.hero, Ab::ENFEEBLE);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    let blows = ability_damage_over(f.foe, &mut f, Ab::ENFEEBLE, 40);

    assert!(f.has_effect(f.foe, Ef::BANE_ENFEEBLE));
    // 70% attack damage reduction at level 4.
    assert_eq!(
        f.world.stats.get(f.foe).unwrap().damage,
        foe_dmg_before * 30 / 100
    );
    // 30% cast range reduction -> 700.
    assert_eq!(foe_reach_before, 1000);
    assert_eq!(f.world.reach_of(f.foe, 1000), 700);
    // Pure ticks of 30 a second. How many land in these 40 ticks is held: bota now lands two,
    // a second apart from the cast point would be one.
    assert!(
        !blows.is_empty() && blows.iter().all(|&blow| blow == 30),
        "{blows:?}"
    );

    // L10L (+20% Enfeeble cast range reduction -> 50% total).
    learn_slot(&mut f.world, f.hero, 0);
    assert_eq!(f.world.reach_of(f.foe, 1000), 500);

    let mut immune = HeroTestFixture::new(HeroId::BANE, 500);
    set_bane_skills(&mut immune, 7, 4, 0, 0, 0);
    let bkb = bota_core::item_by_key("item_black_king_bar").unwrap();
    give_item(&mut immune.world, immune.foe, SlotId(1), bkb);
    immune.use_item(1, 0, Target::None);
    immune.world.set_order(immune.hero, UnitOrder::Stand);
    immune.world.set_order(immune.foe, UnitOrder::Stand);
    assert!(immune.world.is_debuff_immune(immune.foe));
    immune.step(170);
    let q = slot_of(&immune.world, immune.hero, Ab::ENFEEBLE);
    let reach = immune.world.reach_of(immune.foe, 1000);
    immune.cast(0, q, Target::Unit(wire_id(immune.foe)));
    assert!(!enfeeble_dealt_damage(&mut immune, 40));
    assert!(immune.world.is_debuff_immune(immune.foe));
    assert!(immune.has_effect(immune.foe, Ef::BANE_ENFEEBLE));
    assert_eq!(immune.world.reach_of(immune.foe, 1000), reach);
    assert_eq!(reach, 1000);
    assert!(enfeeble_dealt_damage(&mut immune, 90));
    assert!(!immune.world.is_debuff_immune(immune.foe));
    assert_eq!(immune.world.reach_of(immune.foe, 1000), 700);
}

fn enfeeble_dealt_damage(f: &mut HeroTestFixture, ticks: u32) -> bool {
    let mut dealt = false;
    for _ in 0..ticks {
        dealt |= f.world.advance_trusted(&[]).iter().any(|event| {
            matches!(event.kind(), bota_proto::EventKind::Damaged {
                inflictor: Some(bota_proto::Inflictor::Ability(Ab::ENFEEBLE)), amount, ..
            } if amount > 0)
        });
    }
    dealt
}

#[test]
fn brain_sap_pure_damage_heal_bkb_pierce_shard_aoe_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 500);
    set_bane_skills(&mut f, 25, 0, 4, 0, 0);
    // Hurt Bane so heal is observable.
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(300);
    // Put BKB on foe — Brain Sap pierces debuff immunity (Pure).
    f.world.put_modifier(
        f.foe,
        crate::game::Modifier::new(Mk::SpellImmunity, Some(f.foe), None, Some(180)),
    );
    f.world.ensure_stats(f.foe);

    let bane_hp_before = f.hp(f.hero);
    // The cast order itself takes one tick on top of the twelve watched.
    let regeneration = regeneration_over(&f, f.hero, 13);
    let w_slot = slot_of(&f.world, f.hero, Ab::BRAIN_SAP);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    let blows = damage_over(f.foe, &mut f, 12);

    assert_eq!(blows, [300], "300 Pure damage through BKB");
    assert_eq!(
        f.hp(f.hero),
        bane_hp_before + Fixed::from_int(300) + regeneration
    );

    // L10R (+125 Brain Sap cast range -> 750) and L25R (+275 Brain Sap damage -> 575).
    learn_slot(&mut f.world, f.hero, 1);
    learn_slot(&mut f.world, f.hero, 7);
    assert_eq!(
        f.world.ability_cast_range(f.hero, Ab::BRAIN_SAP, 4, false),
        750
    );

    // Shard adds 550 AoE around primary target with 30% secondary heal and -4s CD.
    grant_shard(&mut f.world, f.hero);
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(w_slot)].cooldown = 0;
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(200);
    let foe2_pos = f.pos(f.foe) + Vec2::from_ints(200, 0);
    let foe2 = f
        .world
        .spawn_hero(Team::Dire, foe2_pos, SlotId(2), HeroId::SVEN);
    f.world.refresh_stats();
    f.world.health.get_mut(f.foe).unwrap().hp = f.max_hp(f.foe);

    let regeneration = regeneration_over(&f, f.hero, 13);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    let mut secondary = Vec::new();
    for _ in 0..12 {
        for event in f.world.advance_trusted(&[]) {
            if let bota_proto::EventKind::Damaged { target, amount, .. } = event.kind()
                && target == wire_id(foe2)
            {
                secondary.push(amount);
            }
        }
    }
    // 300 + 275 damage on both.
    assert_eq!(secondary, [575], "shard secondary damage");
    // Bane heals 575 from the main target and 30% of 575 from the secondary.
    assert_eq!(
        f.hp(f.hero),
        Fixed::from_int(200 + 575) + Fixed::from_ratio(345, 2) + regeneration
    );
}

#[test]
fn nightmare_invuln_sleep_end_caster_attack_and_transfer() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 350);
    set_bane_skills(&mut f, 7, 0, 0, 4, 0);
    let e_slot = slot_of(&f.world, f.hero, Ab::NIGHTMARE);
    let end_slot = slot_of(&f.world, f.hero, Ab::NIGHTMARE_END);
    assert_eq!(f.world.carried_level(f.hero, Ab::NIGHTMARE_END), 1);

    f.cast(0, e_slot, Target::Unit(wire_id(f.foe)));
    f.step(18);
    assert!(f.has_effect(f.foe, Ef::BANE_NIGHTMARE_INVULN));
    assert!(f.has_effect(f.foe, Ef::BANE_NIGHTMARE));

    // Wait for 1s invulnerability to expire while sleep remains active.
    f.step(35);
    assert!(!f.has_effect(f.foe, Ef::BANE_NIGHTMARE_INVULN));
    assert!(f.has_effect(f.foe, Ef::BANE_NIGHTMARE));

    let before = f.hp(f.foe);
    let attack = Order::Attack {
        target: Target::Unit(wire_id(f.foe)),
    };
    f.order(0, attack);
    f.step(30);
    assert!(f.hp(f.foe) < before);
    assert!(f.has_effect(f.foe, Ef::BANE_NIGHTMARE));
    assert!(!f.has_effect(f.hero, Ef::BANE_NIGHTMARE));

    let pos = f.pos(f.foe) - f.mid;
    let ally = f.spawn_seated(
        2,
        Team::Radiant,
        HeroId::SVEN,
        (pos.x.to_int() + 100, pos.y.to_int()),
    );
    f.order(2, attack);
    f.step(24);
    assert!(!f.has_effect(f.foe, Ef::BANE_NIGHTMARE));
    assert!(f.has_effect(ally, Ef::BANE_NIGHTMARE));

    // Nightmare End cancels active Nightmare immediately.
    f.cast(0, end_slot, Target::None);
    f.step(2);
    assert!(!f.has_effect(ally, Ef::BANE_NIGHTMARE));
}

#[test]
fn fiends_grip_channel_bkb_pierce_mana_drain_scepter_illusions_and_reset() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 450);
    f.world.cheats = true;
    set_bane_skills(&mut f, 18, 0, 0, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    // BKB on foe — Fiend's Grip pierces debuff immunity.
    f.world.put_modifier(
        f.foe,
        crate::game::Modifier::new(Mk::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.ensure_stats(f.foe);
    f.world.health.get_mut(f.foe).unwrap().hp = Fixed::from_int(2000);
    f.world.mana.get_mut(f.hero).unwrap().mana = Fixed::from_int(500);
    // A twin that does not cast, with the foe's mana half spent so that nothing is capped:
    // what it regenerates the gripped foe regenerates too.
    let max_mana = f.world.stats.get(f.foe).unwrap().max_mana;
    f.world.mana.get_mut(f.foe).unwrap().mana = max_mana / Fixed::from_int(2);
    let mut twin = f.world.clone();

    let r_slot = slot_of(&f.world, f.hero, Ab::FIENDS_GRIP);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    let blows = damage_over(f.foe, &mut f, 24);
    super::hero_harness::step_ticks(&mut twin, 25);

    assert!(f.has_effect(f.foe, Ef::BANE_FIENDS_GRIP));
    assert_eq!(f.world.bane.grips.len(), 1);
    assert_eq!(f.world.bane.grips[0].illusions.len(), 2);
    // 150 a second in beats of half a second, the first as the channel begins.
    assert_eq!(blows, [75, 75]);
    // 5% of its maximum mana a second, in the same beats.
    let drained = twin.mana.get(f.foe).unwrap().mana - f.world.mana.get(f.foe).unwrap().mana;
    let five_percent = max_mana * Fixed::from_int(5) / Fixed::from_int(100);
    assert!(
        (drained - five_percent).abs() <= Fixed::from_ratio(1, 1000),
        "drained {drained:?}, 5% of the maximum is {five_percent:?}"
    );

    // Bane cancels his channel (moves away) — Scepter illusions keep gripping!
    let move_pos = f.pos(f.hero) + Vec2::from_ints(300, 0);
    f.order(
        0,
        Order::Move {
            target: Target::Pos(move_pos),
        },
    );
    f.step(25);
    assert!(
        f.has_effect(f.foe, Ef::BANE_FIENDS_GRIP),
        "Scepter illusions should maintain Fiend's Grip after Bane moves"
    );

    let illusions = f.world.bane.grips[0].illusions.clone();
    for &illusion in &illusions {
        assert_eq!(f.world.illusion.get(illusion).unwrap().taken_bp, 20_000);
    }
    f.world.put_modifier(
        illusions[0],
        crate::game::Modifier::new(Mk::Stunned, Some(f.foe), None, Some(60)),
    );
    f.world.ensure_stats(illusions[0]);
    f.step(1);
    assert!(!f.world.alive(illusions[0]));
    assert!(f.world.alive(illusions[1]));
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    assert!(!f.world.alive(illusions[1]));
    assert!(!f.has_effect(f.foe, Ef::BANE_FIENDS_GRIP));
    assert!(f.world.bane.grips.is_empty());
    assert!(!f.world.has_live_nightmare(f.hero));

    // Linked sub-ability NIGHTMARE_END cannot be raised directly.
    let end_idx = usize::from(slot_of(&f.world, f.hero, Ab::NIGHTMARE_END));
    let book = f.world.abilities.get(f.hero).unwrap();
    assert!(!book.can_raise(end_idx, 18));
}

#[test]
fn nightmare_reflects_in_reverse_and_lotus_dispels_sleep() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 300);
    set_bane_skills(&mut f, 7, 0, 0, 4, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (0, 150));
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LOTUS_ORB);
    give_item(&mut f.world, ally, SlotId(2), ItemId::LOTUS_ORB);
    f.use_item_on(1, 0, f.foe);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let (bane_start, enemy_start) = (f.pos(f.hero), f.pos(f.foe));
    let nightmare = slot_of(&f.world, f.hero, Ab::NIGHTMARE);
    f.cast(0, nightmare, Target::Unit(wire_id(f.foe)));
    f.step(22);
    assert!(f.has_effect(f.hero, Ef::BANE_NIGHTMARE));
    assert!(f.pos(f.hero).x < bane_start.x);
    assert!(f.pos(f.foe).x > enemy_start.x);
    f.step(31);
    f.use_item_on(2, 0, f.hero);
    f.step(20);
    assert!(f.has_effect(f.hero, Ef::LOTUS_ORB_ACTIVE));
    assert!(!f.has_effect(f.hero, Ef::BANE_NIGHTMARE));
    assert!(!f.has_effect(f.hero, Ef::BANE_NIGHTMARE_INVULN));
}

#[test]
fn nightmare_self_cast_and_alt_cast_honor_allied_immunity() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 350);
    set_bane_skills(&mut f, 7, 0, 0, 4, 0);
    let nightmare = slot_of(&f.world, f.hero, Ab::NIGHTMARE);
    let start = f.pos(f.hero);
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(nightmare),
        },
    );
    f.cast(0, nightmare, Target::Unit(wire_id(f.hero)));
    f.step(17);
    assert!(f.has_effect(f.hero, Ef::BANE_NIGHTMARE));
    assert_eq!(f.pos(f.hero), start);
    let end = slot_of(&f.world, f.hero, Ab::NIGHTMARE_END);
    f.cast(0, end, Target::None);
    refresh_bane(&mut f);
    let bkb = bota_core::item_by_key("item_black_king_bar").unwrap();
    give_item(&mut f.world, f.hero, SlotId(0), bkb);
    f.use_item(0, 0, Target::None);
    let order = Order::Cast {
        slot: AbilitySlot(nightmare),
        target: Target::Unit(wire_id(f.hero)),
    };
    assert!(f.world.validate_order(SlotId(0), None, &order).is_err());
    assert!(!f.has_effect(f.hero, Ef::BANE_NIGHTMARE));
}

#[test]
fn reflected_fiends_grip_pulses_and_releases_on_move() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 350);
    set_bane_skills(&mut f, 18, 0, 0, 0, 3);
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LOTUS_ORB);
    f.use_item_on(1, 0, f.foe);
    let grip = slot_of(&f.world, f.hero, Ab::FIENDS_GRIP);
    f.cast(0, grip, Target::Unit(wire_id(f.foe)));
    let blows = damage_over(f.hero, &mut f, 25);
    assert!(f.has_effect(f.hero, Ef::BANE_FIENDS_GRIP));
    assert!(!f.has_effect(f.foe, Ef::BANE_FIENDS_GRIP));
    assert!(f.world.is_channelling(f.foe));
    // The reflected channel is the foe's own, at level 3's 150 a second in beats of half a second.
    assert_eq!(blows, [75, 75]);
    f.order(
        1,
        Order::Move {
            target: Target::Pos(f.pos(f.foe) + Vec2::from_ints(200, 0)),
        },
    );
    assert!(!f.has_effect(f.hero, Ef::BANE_FIENDS_GRIP));
}

#[test]
fn nightmare_survives_caster_death_and_reincarnation_until_full_teardown() {
    for lifecycle in ["death", "aegis", "reset", "despawn"] {
        let mut f = HeroTestFixture::new(HeroId::BANE, 350);
        set_bane_skills(&mut f, 7, 0, 0, 4, 0);
        f.world.cheats = true;
        if lifecycle == "aegis" {
            super::hero_harness::give_item_slot(&mut f.world, f.hero, ItemId::AEGIS);
        }
        let nightmare = slot_of(&f.world, f.hero, Ab::NIGHTMARE);
        f.cast(0, nightmare, Target::Unit(wire_id(f.foe)));
        f.step(17);
        assert!(f.has_effect(f.foe, Ef::BANE_NIGHTMARE));
        assert!(f.has_effect(f.foe, Ef::BANE_NIGHTMARE_INVULN));
        match lifecycle {
            "reset" => f.order(
                0,
                Order::Cheat {
                    cheat: Cheat::ResetHero,
                },
            ),
            "despawn" => {
                assert!(f.world.despawn(f.hero));
            }
            _ => {
                f.world.hits.push_back(Hit::spell(
                    Some(f.foe),
                    None,
                    f.hero,
                    10_000,
                    DamageKind::Pure,
                    rules::NOMINAL_BP,
                ));
                f.step(1);
                assert!(!f.world.alive(f.hero));
                assert_eq!(
                    f.world.seats[0].reincarnating_at.is_some(),
                    lifecycle == "aegis"
                );
            }
        }
        let alive_across_teardown = matches!(lifecycle, "death" | "aegis");
        assert_eq!(
            f.has_effect(f.foe, Ef::BANE_NIGHTMARE),
            alive_across_teardown,
            "{lifecycle}"
        );
        assert_eq!(
            f.has_effect(f.foe, Ef::BANE_NIGHTMARE_INVULN),
            alive_across_teardown,
            "{lifecycle}"
        );
        assert_eq!(
            f.world.has_live_nightmare(f.hero),
            alive_across_teardown,
            "{lifecycle}"
        );
    }
}

#[test]
fn brain_sap_reaches_roshan_without_awarding_terror() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 500);
    set_bane_skills(&mut f, 7, 0, 4, 0, 0);
    let roshan = f.world.spawn_neutral_home(
        NeutralKind::Roshan,
        f.mid + Vec2::from_ints(300, 0),
        None,
        0,
    );
    f.world.refresh_stats();
    f.world.refresh_sight();
    let hp = f.hp(roshan);
    let sap = slot_of(&f.world, f.hero, Ab::BRAIN_SAP);
    let target = Target::Unit(wire_id(roshan));
    let block = bota_core::NeutralAbility::SpellBlock.id();
    let block_slot = slot_of(&f.world, roshan, block);
    f.cast(0, sap, target);
    f.step(12);
    assert_eq!(f.hp(roshan), hp);
    assert!(f.world.abilities.get(roshan).unwrap().slots[usize::from(block_slot)].cooldown > 0);

    refresh_bane(&mut f);
    super::hero_harness::full_mana(&mut f.world, f.hero);
    f.cast(0, sap, target);
    let mut taken = Vec::new();
    for _ in 0..12 {
        for event in f.world.advance_trusted(&[]) {
            if let bota_proto::EventKind::Damaged { target, amount, .. } = event.kind()
                && target == wire_id(roshan)
            {
                taken.push(amount);
            }
        }
    }
    assert_eq!(taken, [300], "Brain Sap's Pure 300");
    assert_eq!(terrors(&f, roshan), 0);
}

#[test]
fn linkens_absorbs_the_return_grip_without_ending_the_original_channel() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 350);
    set_bane_skills(&mut f, 18, 0, 0, 0, 3);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::LINKENS_SPHERE);
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LOTUS_ORB);
    f.use_item_on(1, 0, f.foe);
    let grip = slot_of(&f.world, f.hero, Ab::FIENDS_GRIP);
    f.cast(0, grip, Target::Unit(wire_id(f.foe)));
    f.step(25);
    assert!(f.world.is_channelling(f.hero));
    assert!(f.has_effect(f.foe, Ef::BANE_FIENDS_GRIP));
    assert!(!f.has_effect(f.hero, Ef::BANE_FIENDS_GRIP));
    assert!(
        f.world.inventory.get(f.hero).unwrap().slots[0]
            .unwrap()
            .cooldown
            > 0
    );
}

#[test]
fn tower_attack_wakes_the_victim_without_transferring_nightmare() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 350);
    set_bane_skills(&mut f, 7, 0, 0, 4, 0);
    let target = Target::Unit(wire_id(f.foe));
    f.cast(0, slot_of(&f.world, f.hero, Ab::NIGHTMARE), target);
    f.step(48);
    assert!(f.has_effect(f.foe, Ef::BANE_NIGHTMARE));
    assert!(!f.has_effect(f.foe, Ef::BANE_NIGHTMARE_INVULN));

    let position = f.pos(f.foe) + Vec2::from_ints(0, 350);
    let tower = f.world.spawn_building(
        bota_core::tower_def(1),
        Team::Radiant,
        position,
        crate::game::Place::Tower {
            lane: rules::LANE_MID,
            tier: 1,
        },
    );
    f.world.refresh_stats();
    let tower_id = wire_id(tower);
    let victim_id = wire_id(f.foe);
    let landed = (0..75).any(|_| {
        f.world.advance_trusted(&[]).iter().any(|event| {
            matches!(event.kind(), bota_proto::EventKind::Damaged {
                source: Some(source), target, amount, ..
            } if source == tower_id && target == victim_id && amount > 0)
        })
    });
    assert!(landed, "the tower must actually hit the sleeping victim");
    assert!(!f.has_effect(f.foe, Ef::BANE_NIGHTMARE));
    f.step(5);
    assert!(!f.has_effect(tower, Ef::BANE_NIGHTMARE));
    assert!(!f.world.held(tower));
    assert_eq!(f.pos(tower), position);
}

#[test]
fn terror_extends_grip_only_when_the_victim_lacks_debuff_immunity() {
    let grip_ticks = |immune, stacks| {
        let mut f = HeroTestFixture::new(HeroId::BANE, 350);
        set_bane_skills(&mut f, 18, 0, 0, 0, 3);
        if stacks > 0 {
            f.world.add_modifier_stacks(
                f.foe,
                Some(f.hero),
                Some(bota_proto::Inflictor::Ability(Ab::ICHOR_OF_NYCTASHA)),
                Ef::BANE_ICHOR_DEBUFF,
                bota_core::Dispel::No,
                stacks,
                6,
                bota_core::StatDelta::ZERO,
                None,
            );
        }
        if immune {
            let bkb = bota_core::item_by_key("item_black_king_bar").unwrap();
            give_item(&mut f.world, f.foe, SlotId(1), bkb);
            f.use_item(1, 0, Target::None);
            assert!(f.world.is_debuff_immune(f.foe));
        }
        f.cast(
            0,
            slot_of(&f.world, f.hero, Ab::FIENDS_GRIP),
            Target::Unit(wire_id(f.foe)),
        );
        f.step(12);
        f.world
            .modifiers
            .get(f.foe)
            .unwrap()
            .active()
            .find(|held| held.kind.effect_id() == Ef::BANE_FIENDS_GRIP)
            .expect("Grip pierces immunity")
            .ticks_left
            .unwrap()
    };
    assert!(grip_ticks(false, 6) > grip_ticks(false, 0));
    assert_eq!(grip_ticks(true, 6), grip_ticks(true, 0));
}

#[test]
fn bane_and_the_drafter_can_hit_the_drafted_nightmare_without_transferring_it() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let bane = f.spawn_seated(2, Team::Radiant, HeroId::BANE, (100, 0));
    assert_eq!(f.world.carried_level(bane, Ab::NIGHTMARE), 0);
    f.world.drafted_kits.enabled = true;
    assert!(
        f.world
            .cast_nightmare(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    f.step(31);

    for attacker in [f.hero, bane] {
        let block = super::support::next_innate_block(&f.world, f.foe);
        let events = super::hero_harness::attack_hit_events(&mut f.world, attacker, f.foe, 25);
        // The fixed attack spends Pudge’s innate block, if rolled, then pays 13/6 armor.
        let expected = ((25 - block) * 100 + 112) / 113;
        assert_eq!(
            super::hero_harness::damage_from(&events, attacker, f.foe, None),
            Some(expected)
        );
        assert!(f.has_effect(f.foe, Ef::BANE_NIGHTMARE));
        assert!(!f.has_effect(attacker, Ef::BANE_NIGHTMARE));
    }
}

#[test]
fn nightmare_transfer_uses_base_duration_despite_prior_victims_status_resistance() {
    let mut f = HeroTestFixture::new(HeroId::BANE, 350);
    set_bane_skills(&mut f, 7, 0, 0, 1, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LINA, (200, 0));
    super::modifier_funnel::half_status_resistance(&mut f.world, f.foe);
    f.world.refresh_stats();

    assert!(
        f.world
            .cast_nightmare(f.hero, 0, Target::Unit(wire_id(f.foe)))
    );
    let initial_total = f
        .world
        .modifiers
        .get(f.foe)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == Ef::BANE_NIGHTMARE)
        .expect("initial Nightmare on foe")
        .ticks_total;
    assert_eq!(
        initial_total,
        Some(45),
        "setup: 50% status resistance halves rank-1 90-tick Nightmare to 45 ticks"
    );

    f.step(32);
    super::hero_harness::push_attack_hit(&mut f.world, ally, f.foe, 25);
    let transferred_total = f
        .world
        .modifiers
        .get(ally)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == Ef::BANE_NIGHTMARE)
        .expect("Nightmare transferred to ally")
        .ticks_total;
    assert_eq!(
        transferred_total,
        Some(90),
        "transferred Nightmare must use full rank-1 base duration (90 ticks) instead of the previous victim's resisted duration"
    );
}
