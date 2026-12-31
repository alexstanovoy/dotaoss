use crate::kits::LoneDruidKit2 as _;
use dotaoss_core::{NeutralKind, Odds, rules, ticks_of_ms};
use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, Cheat, EventKind, Fixed, HeroId, Inflictor, Order, RejectReason,
    SlotId, Target, Team, Vec2,
};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{
    AbilityBook, AbilityState, Command, DeathGroup, DelayLine, Entity, Event, HeroBodyRole,
    Inventory, InventoryRole, MAX_BOOK_ENTRIES, OrderDelay, PersuasionSpec, PrdKey, PrdScope,
    Route, SlotProvenance, SpecialistState, SubstitutionGroup, UnitOrder, World, wire_id,
};

use super::support::{HeroTestFixture, give_item_key};

fn spell(id: Ab, cooldown: u32) -> AbilityState {
    AbilityState {
        id,
        level: 1,
        cooldown,
        auto_cast: false,
    }
}

fn hud_ability(book: &AbilityBook, slot: usize) -> Option<&AbilityState> {
    book.hud_entries()?.nth(slot)?.map(|(_, ability)| ability)
}

#[test]
fn ten_invocations_keep_internal_cooldowns_with_two_spells_mounted() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let native = [Ab(1), Ab(2), Ab(3), Ab(4)];
    assert!(f.world.edit_ability_book(f.hero, |book| {
        *book = AbilityBook::default();
        for id in native {
            book.push_entry(spell(id, 0), SlotProvenance::NativeFixed)
                .unwrap();
        }
        for order in 0..10 {
            book.push_entry(
                spell(Ab(40 + u16::from(order)), 100 + u32::from(order)),
                SlotProvenance::DynamicInvoked { order },
            )
            .unwrap();
        }
        book.set_hud_slots([
            Some(0),
            Some(1),
            Some(2),
            Some(4),
            Some(5),
            Some(3),
            None,
            None,
        ])
    }));
    let book = f.world.abilities.get(f.hero).unwrap();
    let old_epoch = book.layout_epoch();
    assert_eq!(book.slots.len(), 14);
    assert_eq!(book.hud_entries().unwrap().flatten().count(), 6);
    assert_eq!(hud_ability(book, 3).unwrap().id, Ab(40));
    assert!(f.world.edit_ability_book(f.hero, |book| {
        book.set_hud_slots([
            Some(0),
            Some(1),
            Some(2),
            Some(13),
            Some(4),
            Some(3),
            None,
            None,
        ])
    }));
    let book = f.world.abilities.get(f.hero).unwrap();
    assert_eq!(book.layout_epoch(), old_epoch + 1);
    assert_eq!(book.slot(5).unwrap().cooldown, 101);
    assert_eq!(hud_ability(book, 3).unwrap().id, Ab(49));
    assert_eq!(hud_ability(book, 4).unwrap().id, Ab(40));
    f.world.assert_carrier_index();
}

#[test]
fn internal_book_cap_and_invalid_layout_leave_existing_entries_intact() {
    let mut book = AbilityBook::default();
    for at in 0..MAX_BOOK_ENTRIES {
        assert_eq!(
            book.push_entry(spell(Ab(at as u16), 0), SlotProvenance::NativeFixed),
            Some(at as u8)
        );
    }
    assert_eq!(
        book.push_entry(spell(Ab(90), 0), SlotProvenance::NativeFixed),
        None
    );
    assert!(!book.set_hud_slots([Some(32); MAX_ABILITY_SLOTS]));
    assert!(!book.set_hud_slots([Some(0); MAX_ABILITY_SLOTS]));
    assert_eq!(book.layout_epoch(), 0);
    assert!(book.set_hud_slots(std::array::from_fn(|at| Some(at as u8))));
    assert_eq!(
        book.hud_entries().unwrap().flatten().count(),
        MAX_ABILITY_SLOTS
    );
}

fn stance_layout(discipline: u8) -> [Option<u8>; MAX_ABILITY_SLOTS] {
    let start = 1 + discipline * 4;
    [
        Some(start),
        Some(start + 1),
        Some(start + 2),
        Some(0),
        None,
        Some(start + 3),
        None,
        None,
    ]
}

#[test]
fn stance_swaps_four_wire_slots_and_keeps_both_disciplines() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    assert!(f.world.edit_ability_book(f.hero, |book| {
        *book = AbilityBook::default();
        book.push_entry(spell(Ab::WARCRY, 0), SlotProvenance::NativeFixed)
            .unwrap();
        for discipline in 0..2 {
            for hud_slot in [0, 1, 2, 5] {
                let id = Ab(60 + u16::from(discipline) * 8 + u16::from(hud_slot));
                book.push_entry(
                    spell(id, u32::from(id.0)),
                    SlotProvenance::StanceBound {
                        discipline,
                        hud_slot,
                    },
                )
                .unwrap();
            }
        }
        book.set_hud_slots(stance_layout(0))
    }));
    assert!(
        f.world
            .edit_ability_book(f.hero, |book| book.set_hud_slots(stance_layout(1)))
    );
    let view = f.world.view(Team::Radiant);
    let spells = &view.unit(wire_id(f.hero)).unwrap().abilities;
    assert_eq!(
        spells.iter().map(|slot| slot.id).collect::<Vec<_>>(),
        [Ab(68), Ab(69), Ab(70), Ab::WARCRY, Ab::EMPTY, Ab(73)]
    );
    let book = f.world.abilities.get(f.hero).unwrap();
    assert_eq!(book.slot(1).unwrap().cooldown, 60);
    assert_eq!(book.slot(5).unwrap().cooldown, 68);
    f.world.assert_carrier_index();
}

#[test]
fn stolen_companion_keeps_last_hud_index_and_expires_with_its_grant() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    assert!(f.world.edit_ability_book(f.hero, |book| {
        let source = SlotProvenance::Stolen {
            grant_id: 1,
            expires_at: 1,
            cast_point_ms: 150,
            scepter_second: false,
            companion_of: None,
            donor_orbs: [0; 3],
        };
        let companion = SlotProvenance::Stolen {
            grant_id: 1,
            expires_at: 1,
            cast_point_ms: 150,
            scepter_second: false,
            companion_of: Some(Ab::ILLUSORY_ORB),
            donor_orbs: [0; 3],
        };
        let orb = book
            .push_entry(spell(Ab::ILLUSORY_ORB, 51), source)
            .unwrap();
        let jaunt = book
            .push_entry(spell(Ab::ETHEREAL_JAUNT, 13), companion)
            .unwrap();
        let second = book
            .push_entry(
                spell(Ab::WARCRY, 7),
                SlotProvenance::Stolen {
                    grant_id: 2,
                    expires_at: 2,
                    cast_point_ms: 150,
                    scepter_second: true,
                    companion_of: None,
                    donor_orbs: [0; 3],
                },
            )
            .unwrap();
        book.set_hud_slots([
            Some(0),
            Some(1),
            Some(2),
            Some(orb),
            Some(second),
            None,
            None,
            Some(jaunt),
        ])
    }));
    let view = f.world.view(Team::Radiant);
    let slots = &view.unit(wire_id(f.hero)).unwrap().abilities;
    assert_eq!(slots.len(), MAX_ABILITY_SLOTS);
    assert_eq!(slots[3].id, Ab::ILLUSORY_ORB);
    assert_eq!(slots[7].id, Ab::ETHEREAL_JAUNT);
    assert_eq!(
        f.world
            .base_ability_cast_point(f.hero, Ab::ILLUSORY_ORB, 500),
        150
    );
    assert_eq!(f.world.carried_level(f.hero, Ab::ETHEREAL_JAUNT), 1);
    let carrier = crate::game::carriers::Carrier::Ability(Ab::ETHEREAL_JAUNT);
    assert!(f.world.snapshot_carrier(carrier, false).contains(&f.hero));
    f.world.assert_carrier_index();
    f.world.tick = 1;
    f.world.tick_ability_grants();
    let book = f.world.abilities.get(f.hero).unwrap();
    assert_eq!(hud_ability(book, 3), None);
    assert_eq!(hud_ability(book, 4).unwrap().id, Ab::WARCRY);
    assert_eq!(hud_ability(book, 7), None);
    assert_eq!(f.world.carried_level(f.hero, Ab::ETHEREAL_JAUNT), 0);
    assert!(!f.world.snapshot_carrier(carrier, false).contains(&f.hero));
    f.world.assert_carrier_index();
    f.world.despawn(f.hero);
    f.world.assert_carrier_index();
}

#[test]
fn a_hidden_charged_entry_keeps_its_streak_and_a_regrant_starts_full() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let source = SlotProvenance::DynamicInvoked { order: 0 };
    let mut entry = 0;
    assert!(f.world.edit_ability_book(f.hero, |book| {
        entry = book.push_entry(spell(Ab::FIRE_REMNANT, 0), source).unwrap();
        book.set_hud_slots([Some(entry), None, None, None, None, None, None, None])
    }));
    let full = f.world.remaining_charges(f.hero, Ab::FIRE_REMNANT).unwrap();
    assert!(f.world.begin_ability(
        f.hero,
        crate::game::BookSlot::new(entry),
        Target::Pos(f.mid)
    ));
    assert!(
        f.world
            .edit_ability_book(f.hero, |book| book.set_hud_slots([None; MAX_ABILITY_SLOTS]))
    );
    assert!(!f.world.begin_ability(
        f.hero,
        crate::game::BookSlot::new(entry),
        Target::Pos(f.mid)
    ));
    f.world.step();
    assert_eq!(
        f.world.remaining_charges(f.hero, Ab::FIRE_REMNANT),
        Some(full - 1)
    );
    assert!(f.world.edit_ability_book(f.hero, |book| {
        book.remove_grants(|held| held == source);
        entry = book
            .push_entry(
                spell(Ab::FIRE_REMNANT, 0),
                SlotProvenance::MorphedOverlay { original_slot: 0 },
            )
            .unwrap();
        book.set_hud_slots([Some(entry), None, None, None, None, None, None, None])
    }));
    assert_eq!(
        f.world.remaining_charges(f.hero, Ab::FIRE_REMNANT),
        Some(full)
    );
}

#[test]
fn reverting_an_overlay_restores_the_native_cd_and_removes_the_copied_spell() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    assert!(f.world.edit_ability_book(f.hero, |book| {
        book.slots[0].cooldown = 66;
        let copied = book
            .push_entry(
                AbilityState {
                    level: 3,
                    ..spell(Ab::WARCRY, 12)
                },
                SlotProvenance::MorphedOverlay { original_slot: 0 },
            )
            .unwrap();
        book.set_hud_slots([Some(copied), Some(1), Some(2), None, None, None, None, None])
    }));
    assert_eq!(f.world.carried_level(f.hero, Ab::WARCRY), 3);
    assert!(f.world.edit_ability_book(f.hero, |book| {
        book.remove_grants(|source| matches!(source, SlotProvenance::MorphedOverlay { .. }));
        book.set_hud_slots([Some(0), Some(1), Some(2), None, None, None, None, None])
    }));
    let book = f.world.abilities.get(f.hero).unwrap();
    assert_eq!(hud_ability(book, 0).unwrap().cooldown, 66);
    assert_eq!(f.world.carried_level(f.hero, Ab::WARCRY), 0);
    f.world.assert_carrier_index();
}

#[test]
fn a_creep_with_lifestealer_inside_keeps_consume_in_its_slot_when_chen_loses_it() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    assert!(f.world.edit_ability_book(f.hero, |book| {
        *book = AbilityBook::default();
        for (id, source) in [
            (Ab::WARCRY, SlotProvenance::NativeFixed),
            (Ab::ANOINT, SlotProvenance::NativeFixed),
            (Ab::CONSUME, SlotProvenance::InfestHost),
        ] {
            book.push_entry(spell(id, 0), source).unwrap();
        }
        book.set_hud_slots([Some(0), Some(2), None, Some(1), None, None, None, None])
    }));
    f.world.remove_zealot_button(f.hero);
    let book = f.world.abilities.get(f.hero).unwrap();
    let shown = |slot| hud_ability(book, slot).map(|held| held.id);
    assert_eq!(
        std::array::from_fn(shown),
        [Some(Ab::WARCRY), Some(Ab::CONSUME), None, None]
    );
    assert_eq!(book.provenance(1), SlotProvenance::InfestHost);
}

fn swappable_book(world: &mut World, hero: Entity) {
    assert!(world.edit_ability_book(hero, |book| {
        *book = AbilityBook::default();
        book.push_entry(spell(Ab::BERSERKERS_CALL, 0), SlotProvenance::NativeFixed)
            .unwrap();
        book.push_entry(spell(Ab::WARCRY, 0), SlotProvenance::NativeFixed)
            .unwrap();
        book.set_hud_slots([Some(0), None, None, None, None, None, None, None])
    }));
}

fn swap_hud(world: &mut World, hero: Entity) {
    assert!(world.edit_ability_book(hero, |book| {
        book.set_hud_slots([Some(1), None, None, None, None, None, None, None])
    }));
}

#[test]
fn a_delayed_click_and_a_new_click_on_the_old_view_are_refused() {
    let cfg = super::support::config();
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    swappable_book(&mut f.world, f.hero);
    let mut line = DelayLine::new(&cfg, &[OrderDelay { base: 2, jitter: 0 }]).unwrap();
    let cmd = Command::unit(
        SlotId::of::<0>(),
        None,
        Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::None,
        },
        dotaoss_proto::QueueMode::Now,
        1,
    );
    f.world.step();
    let seen = f.world.tick;
    line.give(&f.world, cmd.clone(), Some(seen)).unwrap();
    f.world.step();
    swap_hud(&mut f.world, f.hero);
    assert_eq!(
        line.give(&f.world, cmd, Some(seen)),
        Err(RejectReason::EmptySlot)
    );
    let mut refused = Vec::new();
    for _ in 0..2 {
        let (recorded, _) = line.advance(&mut f.world, &mut refused);
        assert!(recorded.is_empty());
    }
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].reason, RejectReason::EmptySlot);
    assert_eq!(
        f.world
            .abilities
            .get(f.hero)
            .unwrap()
            .slot(1)
            .unwrap()
            .cooldown,
        0
    );
}

#[test]
fn a_command_phase_edit_rejects_the_previous_view_and_accepts_unstamped_orders() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let mut line = DelayLine::new(&super::support::config(), &[]).unwrap();
    swappable_book(&mut f.world, f.hero);
    f.world.step();
    let seen = f.world.tick;
    swap_hud(&mut f.world, f.hero);
    f.world.step();
    let cmd = Command::unit(
        SlotId::of::<0>(),
        None,
        Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::None,
        },
        dotaoss_proto::QueueMode::Now,
        1,
    );
    assert_eq!(
        line.give(&f.world, cmd.clone(), Some(seen)),
        Err(RejectReason::EmptySlot)
    );
    let mut refused = Vec::new();
    assert!(line.advance(&mut f.world, &mut refused).0.is_empty());
    assert_eq!(
        f.world
            .abilities
            .get(f.hero)
            .unwrap()
            .slot(1)
            .unwrap()
            .cooldown,
        0
    );
    assert!(line.give(&f.world, cmd.clone(), None).is_ok());
    assert_eq!(line.advance(&mut f.world, &mut refused).0.len(), 1);
    f.step(15);
    assert!(
        f.world
            .abilities
            .get(f.hero)
            .unwrap()
            .slot(1)
            .unwrap()
            .cooldown
            > 0
    );
    assert_eq!(
        line.give(&f.world, cmd, Some(seen)),
        Err(RejectReason::EmptySlot)
    );
}

#[test]
fn a_dormant_stance_passive_leaves_the_carrier_index_until_mounted_again() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let passive = Ab::GREAT_CLEAVE;
    let mut entry = 0;
    assert!(f.world.edit_ability_book(f.hero, |book| {
        entry = book
            .push_entry(
                spell(passive, 42),
                SlotProvenance::StanceBound {
                    discipline: 1,
                    hud_slot: 0,
                },
            )
            .unwrap();
        book.set_hud_slots([None; MAX_ABILITY_SLOTS])
    }));
    let carrier = crate::game::carriers::Carrier::Ability(passive);
    assert_eq!(f.world.carried_level(f.hero, passive), 0);
    assert!(!f.world.snapshot_carrier(carrier, false).contains(&f.hero));
    assert!(
        f.world
            .ability_state(f.hero, crate::game::BookSlot::new(entry))
            .is_none()
    );
    f.world.step();
    assert!(f.world.edit_ability_book(f.hero, |book| {
        book.set_hud_slots([Some(entry), None, None, None, None, None, None, None])
    }));
    assert_eq!(f.world.carried_level(f.hero, passive), 1);
    assert!(f.world.snapshot_carrier(carrier, false).contains(&f.hero));
    assert_eq!(
        f.world
            .ability_state(f.hero, crate::game::BookSlot::new(entry))
            .unwrap()
            .cooldown,
        41
    );
}

#[test]
fn a_shift_queued_cast_cannot_jump_to_the_replacement() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    swappable_book(&mut f.world, f.hero);
    f.world.set_order(f.hero, UnitOrder::Hold);
    let cmd = Command::unit(
        SlotId::of::<0>(),
        None,
        Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::None,
        },
        dotaoss_proto::QueueMode::Append,
        1,
    );
    f.world.advance_checked(&[cmd]);
    assert!(f.world.has_queued(f.hero));
    swap_hud(&mut f.world, f.hero);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.advance_checked(&[]);
    assert!(!f.world.has_queued(f.hero));
    assert_eq!(f.world.refused[0].reason, RejectReason::EmptySlot);
}

fn linked_clone(f: &mut HeroTestFixture, clone_index: u8) -> Entity {
    let body = f
        .world
        .spawn_hero(Team::Radiant, f.mid, SlotId::of::<0>(), HeroId::AXE);
    assert!(f.world.set_hero_body_role(
        body,
        HeroBodyRole::MeepoClone {
            main: f.hero,
            clone_index
        }
    ));
    // Specialist bodies receive their first TP scroll with their inventory policy.
    f.world.inventory.remove(body);
    f.world.set_order(body, UnitOrder::Stand);
    f.world.settle();
    body
}

fn deaths(events: &[Event]) -> Vec<dotaoss_proto::EntityId> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Fact {
                kind: EventKind::Died { unit, .. },
                ..
            } => Some(*unit),
            _ => None,
        })
        .collect()
}

#[test]
fn linked_bodies_settle_once_when_two_members_fall_in_the_same_batch() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let first = linked_clone(&mut f, 0);
    let second = linked_clone(&mut f, 1);
    assert!(f.world.register_linked_death(
        4,
        DeathGroup {
            main: f.hero,
            members: vec![first, second]
        }
    ));
    let before = (f.world.seats[1].gold, f.world.seats[1].xp);
    let mut events = Vec::new();
    f.world.health.get_mut(first).unwrap().hp = Fixed::ZERO;
    f.world.health.get_mut(second).unwrap().hp = Fixed::ZERO;
    f.world.bury(
        vec![
            (second, Some(f.foe)),
            (first, Some(f.foe)),
            (f.hero, Some(f.foe)),
        ],
        &mut events,
    );
    assert_eq!(deaths(&events), [wire_id(f.hero)]);
    assert_eq!(f.world.seats[0].deaths, 1);
    assert_eq!(f.world.seats[1].kills, 1);
    assert!(f.world.seats[1].gold > before.0);
    assert!(f.world.seats[1].xp > before.1);
    assert!(!f.world.alive(f.hero));
    assert!(!f.world.entities.contains(first) && !f.world.entities.contains(second));
    assert!(f.world.specialist.is_idle());
}

#[test]
fn mirrored_bag_copies_slots_zero_through_six_with_shared_cooldowns() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let first = linked_clone(&mut f, 0);
    let second = linked_clone(&mut f, 1);
    let phase = give_item_key(&mut f.world, f.hero, 0, "item_phase_boots");
    let dagon = give_item_key(&mut f.world, f.hero, 1, "item_dagon");
    let backpack = give_item_key(&mut f.world, f.hero, 6, "item_staff_of_wizardry");
    give_item_key(&mut f.world, f.hero, 7, "item_energy_booster");
    for body in [first, second] {
        assert!(
            f.world
                .set_inventory_role(body, InventoryRole::CloneMirroredCDs)
        );
        let bag = f.world.inventory.get(body).unwrap();
        assert_eq!(bag.slots[0].unwrap().id, phase);
        assert_eq!(bag.slots[1].unwrap().id, dagon);
        assert_eq!(bag.slots[6].unwrap().id, backpack);
        assert!(bag.slots[7].is_none() && bag.neutral.is_none());
    }
    assert!(f.world.begin_item(first, 1, Target::Unit(wire_id(f.foe))));
    let expected = f.world.item_cooldown(first, dagon);
    assert!(expected > 0);
    for unit in [first, second, f.hero] {
        assert_eq!(
            f.world.inventory.get(unit).unwrap().slots[1]
                .unwrap()
                .cooldown,
            expected
        );
    }
    f.world.inventory.get_mut(f.hero).unwrap().slots[0]
        .as_mut()
        .unwrap()
        .cooldown = 81;
    f.world.inventory.get_mut(f.hero).unwrap().slots.swap(0, 5);
    let new = give_item_key(&mut f.world, f.hero, 0, "item_blink");
    f.world.assemble_bags();
    let stack = |body, slot: usize| f.world.inventory.get(body).unwrap().slots[slot].unwrap();
    assert_eq!(stack(first, 0).id, new);
    assert_eq!(stack(first, 5).cooldown, 81);
    assert_eq!(stack(second, 5).cooldown, 81);
    assert_eq!(stack(f.hero, 5).cooldown, 81);
    let ground = f.world.lay_loot(stack(f.hero, 0), f.mid);
    assert!(!f.world.take_item(first, wire_id(ground)));
    assert!(f.world.take_item(f.hero, wire_id(ground)));
}

#[test]
fn double_starts_refresher_on_cooldown_and_midas_pays_the_main() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let double = f
        .world
        .spawn_hero(Team::Radiant, f.mid, SlotId::of::<0>(), HeroId::AXE);
    assert!(f.world.set_hero_body_role(
        double,
        HeroBodyRole::TempestDouble {
            main: f.hero,
            spawned_at: 0,
            bkb_uses: 0,
        }
    ));
    f.world.inventory.remove(double);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (0, 100));
    let artifact = give_item_key(&mut f.world, f.hero, 2, "item_blink");
    let mut neutral = crate::game::ItemStack::granted(artifact, SlotId::of::<0>(), f.world.tick, 0);
    neutral.cooldown = 93;
    f.world.inventory.get_mut(f.hero).unwrap().neutral = Some(crate::game::NeutralSlot {
        artifact: neutral,
        enchantment: neutral,
        tier: 1,
    });
    give_item_key(&mut f.world, f.hero, 0, "item_refresher");
    give_item_key(&mut f.world, f.hero, 1, "item_hand_of_midas");
    let net_worth = f.world.owned_net_worth(&f.world.seats[0]);
    assert!(
        f.world
            .set_inventory_role(double, InventoryRole::DoubleClonedCDs)
    );
    assert_eq!(f.world.owned_net_worth(&f.world.seats[0]), net_worth);
    assert_eq!(
        f.world.inventory.get(double).unwrap().slots[0]
            .unwrap()
            .cooldown,
        ticks_of_ms(180_000)
    );
    assert_eq!(
        f.world.inventory.get(f.hero).unwrap().slots[0]
            .unwrap()
            .cooldown,
        0
    );
    let copied = f.world.inventory.get(double).unwrap().neutral.unwrap();
    assert_eq!(
        (copied.artifact.cooldown, copied.enchantment.cooldown),
        (0, 0)
    );
    assert_eq!(
        f.world
            .inventory
            .get(f.hero)
            .unwrap()
            .neutral
            .unwrap()
            .artifact
            .cooldown,
        93
    );
    assert_transmute_rewards(&mut f, double, ally);
}

#[test]
fn main_hero_midas_pays_the_same_unreliable_gold_and_solo_xp() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let hero = f.hero;
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (0, 100));
    give_item_key(&mut f.world, hero, 1, "item_hand_of_midas");
    assert_transmute_rewards(&mut f, hero, ally);
}

#[test]
fn spirit_bear_midas_pays_the_owner_unreliable_gold_and_solo_xp() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (0, 100));
    let bear = f
        .world
        .spawn_creep(&dotaoss_core::MELEE_CREEP, Team::Radiant, f.mid, 0, 0);
    let role = HeroBodyRole::SpiritBear { main: f.hero };
    assert!(f.world.set_hero_body_role(bear, role));
    f.world
        .inventory
        .insert(bear, Inventory::empty(crate::game::BAG_SLOTS));
    assert!(f.world.set_inventory_role(bear, InventoryRole::BearWealth));
    give_item_key(&mut f.world, bear, 1, "item_hand_of_midas");
    assert_transmute_rewards(&mut f, bear, ally);
}

fn assert_transmute_rewards(f: &mut HeroTestFixture, caster: Entity, ally: Entity) {
    let victim = f
        .world
        .spawn_creep(&dotaoss_core::MELEE_CREEP, Team::Dire, f.mid, 0, 0);
    f.world.settle();
    let rewards = |seat: &crate::game::Seat| {
        let unreliable = seat.unreliable_gold();
        (seat.gold - unreliable, unreliable, seat.xp)
    };
    let ally = f.world.owner_seat_of(ally).unwrap();
    let (reliable, unreliable, xp) = rewards(&f.world.seats[0]);
    let ally_before = rewards(f.world.seat(ally).unwrap());
    assert!(f.world.begin_item(caster, 1, Target::Unit(wire_id(victim))));
    assert_eq!(
        rewards(&f.world.seats[0]),
        (reliable, unreliable + 160, xp + 57)
    );
    assert_eq!(rewards(f.world.seat(ally).unwrap()), ally_before);
}

#[test]
fn a_mirrored_mango_is_spent_from_the_main_and_every_clone() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    give_item_key(&mut f.world, f.hero, 0, "item_enchanted_mango");
    let first = linked_clone(&mut f, 0);
    let second = linked_clone(&mut f, 1);
    for clone in [first, second] {
        assert!(
            f.world
                .set_inventory_role(clone, InventoryRole::CloneMirroredCDs)
        );
        assert_eq!(f.world.charges_in(clone, 0), 1);
        f.world.mana.get_mut(clone).unwrap().mana = Fixed::ZERO;
    }
    assert!(f.world.begin_item(first, 0, Target::None));
    f.world.settle();
    for unit in [f.hero, first, second] {
        assert!(f.world.inventory.get(unit).unwrap().slots[0].is_none());
        assert!(!f.world.begin_item(unit, 0, Target::None));
    }
}

#[test]
fn mirrored_tp_updates_keep_local_wait_and_spend_the_source_charge() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let clone = linked_clone(&mut f, 0);
    assert!(
        f.world
            .set_inventory_role(clone, InventoryRole::CloneMirroredCDs)
    );
    let scroll = |world: &World, unit| world.inventory.get(unit).unwrap().town_portal.flatten();
    f.world
        .inventory
        .get_mut(clone)
        .unwrap()
        .town_portal
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .cooldown = 68;
    f.world
        .inventory
        .get_mut(f.hero)
        .unwrap()
        .town_portal
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .charges = 2;
    f.world.sync_mirrored_inventories();
    assert_eq!(scroll(&f.world, clone).unwrap().cooldown, 68);
    assert_eq!(scroll(&f.world, clone).unwrap().charges, 2);
    f.world.spend_charge(clone, rules::TOWN_PORTAL_SLOT);
    assert_eq!(scroll(&f.world, clone).unwrap().charges, 1);
    assert_eq!(scroll(&f.world, f.hero).unwrap().charges, 1);
}

#[test]
fn inventory_role_refuses_to_replace_physical_stacks() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let clone = linked_clone(&mut f, 0);
    let mut bag = Inventory::empty(crate::game::BAG_SLOTS);
    bag.slots[0] = Some(crate::game::ItemStack::free_scroll(
        SlotId::of::<0>(),
        f.world.tick,
    ));
    f.world.inventory.insert(clone, bag.clone());
    assert!(
        !f.world
            .set_inventory_role(clone, InventoryRole::CloneMirroredCDs)
    );
    assert!(!f.world.set_inventory_role(clone, InventoryRole::None));
    assert_eq!(f.world.inventory.get(clone), Some(&bag));
}

#[test]
fn bear_bag_assembles_and_its_property_counts_toward_owner_wealth() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let bear = f
        .world
        .spawn_creep(&dotaoss_core::MELEE_CREEP, Team::Radiant, f.mid, 0, 0);
    assert!(
        f.world
            .set_hero_body_role(bear, HeroBodyRole::SpiritBear { main: f.hero })
    );
    f.world
        .inventory
        .insert(bear, Inventory::empty(crate::game::BAG_SLOTS));
    assert!(f.world.set_inventory_role(bear, InventoryRole::BearWealth));
    let wealth = f.world.owned_net_worth(&f.world.seats[0]);
    give_item_key(&mut f.world, bear, 0, "item_boots");
    give_item_key(&mut f.world, bear, 1, "item_blades_of_attack");
    give_item_key(&mut f.world, bear, 2, "item_chainmail");
    assert!(f.world.owned_net_worth(&f.world.seats[0]) > wealth);
    f.world.assemble_bags();
    let bag = f.world.inventory.get(bear).unwrap();
    let phase = dotaoss_core::item_by_key("item_phase_boots").unwrap();
    assert!(bag.held().any(|stack| stack.id == phase));
    assert_eq!(
        f.world.driven_by(SlotId::of::<0>(), Some(wire_id(bear))),
        Some(bear)
    );
}

fn substitute(f: &mut HeroTestFixture) -> [(Entity, Vec2); 3] {
    let alternatives = std::array::from_fn(|at| {
        let pos = f.mid + Vec2::from_ints(240 + at as i32 * 150, 100);
        let spirit = f
            .world
            .spawn_creep(&dotaoss_core::MELEE_CREEP, Team::Radiant, pos, 0, 0);
        f.world.march.remove(spirit);
        assert!(f.world.set_hero_body_role(
            spirit,
            HeroBodyRole::PrimalSplitSpirit {
                main: f.hero,
                priority: at as u8,
            }
        ));
        (spirit, pos)
    });
    f.world.settle();
    let order = alternatives.map(|(unit, _)| unit);
    assert!(f.world.substitute_entity(
        SubstitutionGroup {
            original: f.hero,
            alternatives: order.iter().copied().rev().collect(),
            priority_order: order.to_vec(),
        },
        2,
        None
    ));
    alternatives
}

#[test]
fn substitution_returns_to_earth_then_storm_then_fire_among_survivors() {
    for fallen in 0..3 {
        let mut f = HeroTestFixture::new(HeroId::AXE, 300);
        let spirits = substitute(&mut f);
        let hp = f.world.health.get(f.hero).unwrap().hp;
        assert!(f.world.is_out_of_world(f.hero));
        assert!(!f.world.shows(Team::Radiant, f.hero));
        assert!(f.world.pos(f.hero).is_none());
        for &(unit, _) in &spirits[..fallen] {
            f.world.kill_by_hp_removal(f.foe, unit);
        }
        for _ in 0..2 {
            f.world.tick += 1;
            f.world.tick_gear();
            f.world.tick_substitutions();
        }
        assert_eq!(f.world.pos(f.hero), Some(spirits[fallen].1));
        assert!(f.world.landing_clear(f.hero, spirits[fallen].1));
        assert_eq!(f.world.health.get(f.hero).unwrap().hp, hp);
        assert!(!f.world.is_out_of_world(f.hero));
        assert!(
            spirits
                .iter()
                .all(|&(unit, _)| !f.world.entities.contains(unit))
        );
        assert!(f.world.specialist.is_idle());
    }
}

#[test]
fn losing_the_last_substitute_credits_one_death_on_the_original() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let spirits = substitute(&mut f);
    for (unit, _) in spirits {
        f.world.kill_by_hp_removal(f.foe, unit);
    }
    assert_eq!(deaths(&f.world.events), [wire_id(f.hero)]);
    assert_eq!(f.world.seats[1].kills, 1);
    assert_eq!(f.world.seats[0].deaths, 1);
    assert!(f.world.specialist.is_idle());
}

fn persuasion() -> PersuasionSpec {
    PersuasionSpec {
        family: Ab::ENCHANT,
        quota: 2,
        hp_floor: Some(450),
        max_hp: Some(450),
    }
}

#[test]
fn persuasion_preserves_the_entity_bounty_and_mana_and_detaches_former_ai() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let centaur = f.world.spawn_neutral(NeutralKind::CentaurKhan, f.mid, 0, 0);
    let lane = f
        .world
        .spawn_creep(&dotaoss_core::MELEE_CREEP, Team::Dire, f.mid, 0, 0);
    f.world.settle();
    f.world.route.insert(centaur, Route::none());
    f.world.health.get_mut(centaur).unwrap().hp = Fixed::from_int(100);
    let id = wire_id(centaur);
    let bounty = f.world.bounty.get(centaur).copied();
    let mana = f.world.mana.get(centaur).copied();
    let xp = f.world.seats[0].xp;
    assert!(f.world.persuade_unit(f.hero, centaur, persuasion()));
    assert_eq!(f.world.of_wire(id), Some(centaur));
    assert_eq!(f.world.team.get(centaur), Some(&Team::Radiant));
    assert_eq!(
        f.world.driven_by(SlotId::of::<0>(), Some(id)),
        Some(centaur)
    );
    assert!(!f.world.neutral_ai.contains(centaur) && !f.world.camp_home.contains(centaur));
    assert!(!f.world.route.contains(centaur));
    assert_eq!(f.world.bounty.get(centaur).copied(), bounty);
    assert_eq!(f.world.mana.get(centaur).copied(), mana);
    assert_eq!(
        f.world.stats.get(centaur).unwrap().max_hp,
        Fixed::from_int(450)
    );
    assert_eq!(
        f.world.health.get(centaur).unwrap().hp,
        Fixed::from_int(450)
    );
    assert_eq!(f.world.seats[0].xp, xp);
    assert!(f.world.persuade_unit(f.hero, lane, persuasion()));
    assert!(!f.world.march.contains(lane) && !f.world.lane_ai.contains(lane));
}

#[test]
fn persuasion_quota_evicts_the_oldest_body_in_its_own_pool() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let units: [Entity; 4] =
        std::array::from_fn(|_| f.world.spawn_neutral(NeutralKind::CentaurKhan, f.mid, 0, 0));
    f.world.settle();
    let other = PersuasionSpec {
        family: Ab::DEVOUR,
        ..persuasion()
    };
    for (unit, spec) in units
        .into_iter()
        .zip([persuasion(), other, persuasion(), persuasion()])
    {
        assert!(f.world.persuade_unit(f.hero, unit, spec));
    }
    assert!(!f.world.entities.contains(units[0]));
    assert!(units[1..].iter().all(|&unit| f.world.alive(unit)));
    assert!(deaths(&f.world.events).is_empty());
    f.world.despawn(f.hero);
    assert!(units.iter().all(|&unit| !f.world.entities.contains(unit)));
    assert!(f.world.specialist.is_idle());
}

fn key(scope: PrdScope) -> PrdKey {
    PrdKey {
        scope,
        origin: Inflictor::Ability(Ab::BERSERKERS_CALL),
        purpose: 13,
    }
}

#[test]
fn prd_scopes_are_isolated_and_body_streams_ignore_slot_allocation_order() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let clone = linked_clone(&mut f, 2);
    assert!(f.world.register_linked_death(
        9,
        DeathGroup {
            main: f.hero,
            members: vec![clone]
        }
    ));
    assert!(f.world.bind_prd_item(9, clone));
    let mut shifted = HeroTestFixture::new(HeroId::AXE, 300);
    shifted.world.spawn();
    let shifted_clone = linked_clone(&mut shifted, 2);
    assert_ne!(clone, shifted_clone);
    let odds = Odds::percent(35);
    let clone_key = key(PrdScope::Entity(clone));
    let mut control = f.world.clone();
    for _ in 0..50 {
        let expected = control.roll_specialist_prd(clone_key, None, odds);
        assert_eq!(
            shifted
                .world
                .roll_specialist_prd(key(PrdScope::Entity(shifted_clone)), None, odds),
            expected
        );
        assert!(
            f.world
                .roll_specialist_prd(key(PrdScope::LinkedGroup(9)), None, odds)
                .is_some()
        );
        assert!(
            f.world
                .roll_specialist_prd(key(PrdScope::ItemInstance(9)), None, odds)
                .is_some()
        );
        assert!(
            f.world
                .roll_specialist_prd(key(PrdScope::Entity(f.hero)), None, odds)
                .is_some()
        );
        assert_eq!(f.world.roll_specialist_prd(clone_key, None, odds), expected);
    }
    f.world.despawn(clone);
    for scope in [
        PrdScope::Entity(clone),
        PrdScope::LinkedGroup(9),
        PrdScope::ItemInstance(9),
    ] {
        assert_eq!(f.world.roll_specialist_prd(key(scope), None, odds), None);
    }
}

#[test]
fn reset_tears_down_the_substitution_army_inventory_roles_and_prd() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    f.world.cheats = true;
    let clone = linked_clone(&mut f, 0);
    f.world
        .set_inventory_role(clone, InventoryRole::CloneMirroredCDs);
    assert!(f.world.bind_prd_item(14, clone));
    let spirits = substitute(&mut f);
    let neutral = f.world.spawn_neutral(NeutralKind::CentaurKhan, f.mid, 0, 0);
    f.world.settle();
    assert!(f.world.persuade_unit(f.hero, neutral, persuasion()));
    f.world.cheat(
        SlotId::of::<0>(),
        Some(f.hero),
        Cheat::ResetHero,
        &mut Vec::new(),
    );
    assert!(f.world.specialist.is_idle());
    assert!(f.world.hero_body_role.is_empty() && f.world.inventory_role.is_empty());
    assert!(!f.world.entities.contains(clone) && !f.world.entities.contains(neutral));
    assert!(
        spirits
            .iter()
            .all(|&(body, _)| !f.world.entities.contains(body))
    );
    assert!(f.world.alive(f.hero));
    f.world.assert_carrier_index();
}

fn fingerprint(value: &impl StateHash) -> u64 {
    let mut hasher = Fnv::new();
    value.state_hash(&mut hasher);
    hasher.done()
}

#[test]
fn every_native_hero_book_uses_the_historical_hash_encoding() {
    for hero in dotaoss_core::HEROES {
        let book = crate::game::hero_kit(hero.id);
        let mut historical = Fnv::new();
        book.slots.state_hash(&mut historical);
        book.talents.state_hash(&mut historical);
        book.attribute_bonus.state_hash(&mut historical);
        assert_eq!(fingerprint(&book), historical.done(), "{}", hero.key);
    }
}

#[test]
fn specialist_defaults_hash_zero_bytes_and_key_fields_are_sensitive() {
    assert_eq!(fingerprint(&SpecialistState::default()), Fnv::new().done());
    assert!(SpecialistState::default().is_idle());
    assert!(!SpecialistState::high().is_idle());
    let book = AbilityBook::default();
    let mut historical = Fnv::new();
    book.slots.state_hash(&mut historical);
    book.talents.state_hash(&mut historical);
    book.attribute_bonus.state_hash(&mut historical);
    assert_eq!(fingerprint(&book), historical.done());
    let source = SlotProvenance::Stolen {
        grant_id: 11,
        expires_at: 2,
        cast_point_ms: 150,
        scepter_second: false,
        companion_of: None,
        donor_orbs: [0; 3],
    };
    let mut changed = source;
    if let SlotProvenance::Stolen { grant_id, .. } = &mut changed {
        *grant_id += 1;
    }
    assert_ne!(fingerprint(&source), fingerprint(&changed));
    let first = key(PrdScope::ItemInstance(1));
    let second = PrdKey {
        purpose: first.purpose + 1,
        ..first
    };
    assert_ne!(fingerprint(&first), fingerprint(&second));
    assert_ne!(
        fingerprint(&first),
        fingerprint(&key(PrdScope::LinkedGroup(1)))
    );
    assert_eq!(rules::INVENTORY_SLOTS, 6);
}

fn assert_aegis_reincarnation(f: &mut HeroTestFixture) {
    assert!(f.world.inventory.get(f.hero).unwrap().slots[0].is_none());
    assert!(f.world.seats[0].reincarnating_at.is_some());
    assert_eq!(f.world.seats[0].deaths, 0);
    assert_eq!(f.world.seats[1].kills, 0);
    assert!(deaths(&f.world.events).is_empty());
    f.world.seats[0].respawn_left = 1;
    f.world.tick_respawns();
    assert!(f.world.alive(f.hero));
}

#[test]
fn lethal_hits_on_main_or_clone_retire_the_group_and_consume_the_mains_aegis() {
    for hit_clone in [false, true] {
        let mut f = HeroTestFixture::new(HeroId::AXE, 300);
        let clone = linked_clone(&mut f, 0);
        assert!(f.world.register_linked_death(
            40,
            DeathGroup {
                main: f.hero,
                members: vec![clone]
            }
        ));
        give_item_key(&mut f.world, f.hero, 0, "item_aegis");
        let victim = if hit_clone { clone } else { f.hero };
        f.world.kill_by_hp_removal(f.foe, victim);
        assert!(!f.world.entities.contains(clone));
        assert!(f.world.specialist.is_idle());
        assert_aegis_reincarnation(&mut f);
    }
}

#[test]
fn a_clone_death_without_reincarnation_pays_the_same_bounty_as_one_hero_death() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let clone = linked_clone(&mut f, 0);
    let mut solo = f.world.clone();
    solo.despawn(clone);
    solo.kill_by_hp_removal(f.foe, f.hero);
    assert!(f.world.register_linked_death(
        1,
        DeathGroup {
            main: f.hero,
            members: vec![clone],
        }
    ));
    f.world.kill_by_hp_removal(f.foe, clone);
    assert_eq!(deaths(&f.world.events), [wire_id(f.hero)]);
    assert!(!f.world.entities.contains(clone));
    assert_eq!(f.world.seats[0].deaths, 1);
    assert_eq!(f.world.seats[1].kills, 1);
    assert_eq!(f.world.seats[1].gold, solo.seats[1].gold);
    assert_eq!(f.world.seats[1].xp, solo.seats[1].xp);
}

#[test]
fn a_substituted_original_reincarnates_with_aegis_on_either_death_path() {
    for kill_original in [false, true] {
        let mut f = HeroTestFixture::new(HeroId::AXE, 300);
        give_item_key(&mut f.world, f.hero, 0, "item_aegis");
        let spirits = substitute(&mut f);
        if kill_original {
            f.world.kill_by_hp_removal(f.foe, f.hero);
        } else {
            for (spirit, _) in spirits {
                f.world.kill_by_hp_removal(f.foe, spirit);
            }
        }
        assert!(
            spirits
                .iter()
                .all(|&(spirit, _)| !f.world.entities.contains(spirit))
        );
        assert!(f.world.specialist.is_idle());
        assert_aegis_reincarnation(&mut f);
    }
}

#[test]
fn a_substituted_seat_earns_one_xp_share_through_one_or_two_nearby_spirits() {
    for nearby in [1, 2] {
        let mut f = HeroTestFixture::new(HeroId::AXE, 300);
        let spirits = substitute(&mut f);
        let near = spirits[0].1;
        let far = near + Vec2::from_ints(rules::XP_RADIUS * 2, 0);
        for &(unit, _) in &spirits[nearby..] {
            f.world.transform.get_mut(unit).unwrap().pos = far;
        }
        let allied = f
            .world
            .spawn_creep(&dotaoss_core::MELEE_CREEP, Team::Radiant, near, 0, 0);
        let enemy = f
            .world
            .spawn_creep(&dotaoss_core::MELEE_CREEP, Team::Dire, near, 0, 0);
        f.world.settle();
        let xp = f.world.bounty.get(enemy).unwrap().xp;
        assert!(xp > 0 && f.world.pos(f.hero).is_none());
        f.world.kill_by_hp_removal(allied, enemy);
        assert_eq!(f.world.seats[0].xp, xp);
    }
}

fn specialist_illusion(f: &mut HeroTestFixture) -> Entity {
    let unit = f
        .world
        .spawn_hero(Team::Radiant, f.mid, SlotId::of::<0>(), HeroId::AXE);
    assert!(f.world.set_hero_body_role(
        unit,
        HeroBodyRole::Illusion {
            source_ability: Ab::MIRROR_IMAGE,
            strong: false,
        }
    ));
    f.world.settle();
    unit
}

#[test]
fn illusion_rolls_are_distinct_and_reproducible_after_allocation_shifts() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let first = specialist_illusion(&mut f);
    let second = specialist_illusion(&mut f);
    let mut shifted = HeroTestFixture::new(HeroId::AXE, 300);
    shifted.world.spawn();
    let shifted_first = specialist_illusion(&mut shifted);
    shifted.world.spawn();
    let shifted_second = specialist_illusion(&mut shifted);
    let rolls = |world: &mut World, body| {
        (0..64)
            .map(|_| {
                world.roll_specialist_prd(key(PrdScope::Entity(body)), None, Odds::percent(35))
            })
            .collect::<Vec<_>>()
    };
    let first_rolls = rolls(&mut f.world, first);
    let second_rolls = rolls(&mut f.world, second);
    assert_ne!(first_rolls, second_rolls);
    assert_eq!(first_rolls, rolls(&mut shifted.world, shifted_first));
    assert_eq!(second_rolls, rolls(&mut shifted.world, shifted_second));
    f.world.despawn(first);
    let third = specialist_illusion(&mut f);
    assert_eq!(f.world.illusion_prd_serial.get(third), Some(&3));
    assert!(!f.world.illusion_prd_serial.contains(first));
    f.world.despawn(f.hero);
    assert!(f.world.specialist.is_idle());
    assert!(f.world.illusion_prd_serial.is_empty());
}

#[test]
fn linked_death_refuses_illusions_and_substitution_refuses_linked_bodies() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let illusion = specialist_illusion(&mut f);
    let group = |member| DeathGroup {
        main: f.hero,
        members: vec![member],
    };
    assert!(!f.world.register_linked_death(1, group(illusion)));
    let clone = linked_clone(&mut f, 0);
    assert!(f.world.register_linked_death(
        1,
        DeathGroup {
            main: f.hero,
            members: vec![clone]
        }
    ));
    assert!(!f.world.substitute_entity(
        SubstitutionGroup {
            original: f.hero,
            alternatives: vec![clone],
            priority_order: vec![clone],
        },
        1,
        None
    ));
}

#[test]
fn substitution_refuses_unbounded_lifetimes_and_transfers_sole_aura_donor() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let spirits: [Entity; 2] = std::array::from_fn(|priority| {
        let unit = f
            .world
            .spawn_creep(&dotaoss_core::MELEE_CREEP, Team::Radiant, f.mid, 0, 0);
        assert!(f.world.set_hero_body_role(
            unit,
            HeroBodyRole::PrimalSplitSpirit {
                main: f.hero,
                priority: priority as u8,
            }
        ));
        unit
    });
    f.world.settle();
    // Unbounded lifetimes are refused.
    assert!(!f.world.substitute_entity(
        SubstitutionGroup {
            original: f.hero,
            priority_order: vec![spirits[0]],
            alternatives: vec![spirits[0]],
        },
        u32::MAX,
        None
    ));
    assert_eq!(f.world.pos(f.hero), Some(f.mid));
    // Aura donation is derived strictly from the first living spirit in `priority_order`,
    // so two spirits can never carry auras simultaneously and donation transfers on death.
    assert!(f.world.substitute_entity(
        SubstitutionGroup {
            original: f.hero,
            priority_order: spirits.to_vec(),
            alternatives: spirits.to_vec(),
        },
        10,
        None
    ));
    assert_eq!(f.world.substitution_aura_source(spirits[0]), Some(f.hero));
    assert_eq!(f.world.substitution_aura_source(spirits[1]), None);
    f.world.kill_by_hp_removal(f.foe, spirits[0]);
    assert_eq!(f.world.substitution_aura_source(spirits[0]), None);
    assert_eq!(f.world.substitution_aura_source(spirits[1]), Some(f.hero));
}

#[test]
fn despawning_the_last_spirit_returns_the_original_to_open_ground_and_refreshes_sight() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let spirits = substitute(&mut f);
    f.world
        .clearance
        .set_circles(vec![(f.mid, Fixed::from_int(48))]);
    for (unit, _) in spirits {
        assert!(f.world.despawn(unit));
    }
    let at = f.world.pos(f.hero).unwrap();
    assert_ne!(at, f.mid);
    assert!(f.world.landing_clear(f.hero, at));
    assert!(f.world.shows(Team::Radiant, f.hero));
    assert!(f.world.specialist.is_idle());
}

#[test]
fn expired_substitution_uses_the_clamped_fallback_when_no_landing_is_clear() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    substitute(&mut f);
    let mut blocked = dotaoss_core::CellGrid::open();
    for y in 0..rules::GRID_CELLS {
        for x in 0..rules::GRID_CELLS {
            blocked.close_cell(x, y);
        }
    }
    *f.world.clearance = crate::game::Clearance::from_cells(blocked);
    assert!(f.world.open_landing_for(f.hero, f.mid).is_none());
    for _ in 0..2 {
        f.world.tick += 1;
        f.world.tick_gear();
        f.world.tick_substitutions();
    }
    assert_eq!(f.world.pos(f.hero), Some(f.mid));
    assert!(f.world.shows(Team::Radiant, f.hero));
    assert!(f.world.specialist.is_idle());
}

#[test]
fn removing_a_created_seat_skips_bodies_already_despawned_with_its_main() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    f.world.cheats = true;
    f.world.seats[0].created = true;
    let clone = linked_clone(&mut f, 0);
    assert!(f.world.register_linked_death(
        1,
        DeathGroup {
            main: f.hero,
            members: vec![clone]
        }
    ));
    f.world.cheat(
        SlotId::of::<1>(),
        Some(f.hero),
        Cheat::RemoveHero,
        &mut Vec::new(),
    );
    assert!(!f.world.entities.contains(f.hero) && !f.world.entities.contains(clone));
    assert!(f.world.specialist.is_idle());
    assert!(f.world.seat(SlotId::of::<0>()).is_none());
}

// A body without a seat reads its own scrolls

/// A Tempest Double (`with_boots`: carrying Arc Warden's copied Boots of Travel), out of the cast.
fn a_tempest_double(with_boots: bool) -> (HeroTestFixture, Entity) {
    let mut fx = HeroTestFixture::new(HeroId::ARC_WARDEN, 6000);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 1, 1]);
    if with_boots {
        give_item_key(&mut fx.world, fx.hero, 0, "item_travel_boots");
    }
    let at = Target::Pos(fx.mid + Vec2::from_ints(300, 0));
    assert!(
        fx.world
            .begin_ability(fx.hero, crate::game::BookSlot::new(4), at)
    );
    for _ in 0..60 {
        if !fx.world.arc_warden.doubles.is_empty() {
            break;
        }
        fx.step(1);
    }
    let body = fx.world.arc_warden.doubles.first().expect("a double").body;
    (fx, body)
}

fn a_meepo_clone() -> (HeroTestFixture, Entity) {
    let mut fx = HeroTestFixture::new(HeroId::MEEPO, 6000);
    fx.set_level_and_skills(fx.hero, 10, [0, 0, 0, 0, 1, 1, 1]);
    fx.step(1);
    let clone = fx
        .world
        .hero_body_role
        .iter()
        .find_map(|(unit, role)| matches!(role, HeroBodyRole::MeepoClone { .. }).then_some(unit))
        .expect("a clone");
    (fx, clone)
}

/// A Spirit Bear carrying a scroll of its own in its first slot.
fn a_spirit_bear() -> (HeroTestFixture, Entity) {
    let mut fx = HeroTestFixture::new(HeroId::LONE_DRUID, 6000);
    fx.set_level_and_skills(fx.hero, 1, [0, 0, 0, 1, 0]);
    super::support::full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, crate::game::BookSlot::new(3), Target::None)
    );
    fx.step(20);
    let bear = fx.world.spirit_bear_of(fx.hero).expect("a bear");
    give_item_key(&mut fx.world, bear, 0, "item_tpscroll");
    (fx, bear)
}

/// `body` reads what it holds in `slot` to an allied tower 2500 west: the channel is shown to
/// its side as its seat's, and the body arrives by the tower.
fn reads_to_a_tower(
    fx: &mut HeroTestFixture,
    body: Entity,
    slot: dotaoss_proto::ItemSlot,
    boots: bool,
) {
    let at = fx.mid - Vec2::from_ints(2500, 0);
    let tower = fx.world.spawn_building(
        dotaoss_core::tower_def(1),
        Team::Radiant,
        at,
        crate::game::Place::Tower {
            lane: rules::LANE_MID,
            tier: 1,
        },
    );
    fx.step(1);
    assert!(fx.world.alive(tower));
    // Boots of Travel, read through the scroll slot, are aimed at the building; a scroll at the
    // ground by it.
    let target = if boots {
        Target::Unit(wire_id(tower))
    } else {
        Target::Pos(at + Vec2::from_ints(300, 0))
    };
    let order = Order::Use { slot, target };
    assert_eq!(
        fx.world
            .validate_order(SlotId::of::<0>(), Some(wire_id(body)), &order),
        Ok(()),
        "{:?} {slot:?}",
        fx.world.hero_body_role.get(body)
    );
    fx.world.advance_trusted(&[Command::unit(
        SlotId::of::<0>(),
        Some(wire_id(body)),
        order,
        dotaoss_proto::QueueMode::Now,
        0,
    )
    .into()]);
    let mut shown = false;
    for _ in 0..200 {
        shown |= fx
            .world
            .view(Team::Radiant)
            .teleports
            .iter()
            .any(|view| view.slot == SlotId::of::<0>());
        fx.step(1);
        if fx.pos(body).within(at, rules::units(600)) {
            break;
        }
    }
    assert!(shown, "the channel is shown");
    assert!(fx.pos(body).within(at, rules::units(600)), "it arrives");
    assert!(!fx.world.body_teleport.get(body).is_some_and(|t| t.live));
}

#[test]
fn tempest_double_and_meepo_clone_can_channel_tp_scroll_and_bot() {
    let (mut fx, double) = a_tempest_double(false);
    reads_to_a_tower(&mut fx, double, dotaoss_proto::ItemSlot::TOWN_PORTAL, false);

    let (mut fx, double) = a_tempest_double(true);
    reads_to_a_tower(&mut fx, double, dotaoss_proto::ItemSlot::TOWN_PORTAL, true);

    let (mut fx, clone) = a_meepo_clone();
    reads_to_a_tower(&mut fx, clone, dotaoss_proto::ItemSlot::TOWN_PORTAL, false);

    let (mut fx, bear) = a_spirit_bear();
    reads_to_a_tower(&mut fx, bear, dotaoss_proto::ItemSlot::of::<0>(), false);
}

/// A body's teleport row goes with it: a double that falls mid-channel leaves none behind.
#[test]
fn a_tempest_double_that_falls_mid_channel_leaves_no_teleport_behind() {
    let (mut fx, double) = a_tempest_double(false);
    let tower = fx.world.spawn_building(
        dotaoss_core::tower_def(1),
        Team::Radiant,
        fx.mid - Vec2::from_ints(2500, 0),
        crate::game::Place::Tower {
            lane: rules::LANE_MID,
            tier: 1,
        },
    );
    let order = Order::Use {
        slot: dotaoss_proto::ItemSlot::TOWN_PORTAL,
        target: Target::Pos(fx.world.pos(tower).expect("standing") + Vec2::from_ints(300, 0)),
    };
    fx.world.advance_trusted(&[Command::unit(
        SlotId::of::<0>(),
        Some(wire_id(double)),
        order,
        dotaoss_proto::QueueMode::Now,
        0,
    )
    .into()]);
    fx.step(10);
    assert!(fx.world.body_teleport.get(double).is_some_and(|t| t.live));
    fx.world.push_hit(
        Some(fx.foe),
        double,
        100_000,
        dotaoss_proto::DamageKind::Pure,
        None,
    );
    fx.step(2);
    assert!(!fx.world.entities.contains(double));
    assert!(fx.world.body_teleport.iter().next().is_none());
    assert!(fx.world.teleport_views(Some(Team::Radiant)).is_empty());
}

/// A body that lives and dies with others (an Ability Draft Meepo casting Primal Split) is
/// never substituted: its group's shared death needs it where it stands.
#[test]
fn substitution_refuses_an_original_with_linked_death() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let clone = linked_clone(&mut f, 0);
    assert!(f.world.register_linked_death(
        1,
        DeathGroup {
            main: f.hero,
            members: vec![clone]
        }
    ));
    let spirit = f
        .world
        .spawn_creep(&dotaoss_core::MELEE_CREEP, Team::Radiant, f.mid, 0, 0);
    assert!(f.world.set_hero_body_role(
        spirit,
        HeroBodyRole::PrimalSplitSpirit {
            main: f.hero,
            priority: 0,
        }
    ));
    f.world.settle();
    assert!(!f.world.substitute_entity(
        SubstitutionGroup {
            original: f.hero,
            alternatives: vec![spirit],
            priority_order: vec![spirit],
        },
        1,
        None
    ));
    assert_eq!(
        f.world.pos(f.hero),
        Some(f.mid),
        "the original stays in place"
    );
}

#[test]
fn kit_carrying_heroes_into_matches_owned_and_distortion_field_gates_on_carriers() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    let _clone = linked_clone(&mut f, 0);
    let owned = f.world.kit_carrying_heroes();
    let mut into = Vec::new();
    f.world.kit_carrying_heroes_into(&mut into);
    assert_eq!(into, owned);
    assert!(f.world.active_distortion_fields().is_empty());

    let mut void = HeroTestFixture::new(HeroId::FACELESS_VOID, 300);
    assert_eq!(void.world.active_distortion_fields().len(), 1);
}
