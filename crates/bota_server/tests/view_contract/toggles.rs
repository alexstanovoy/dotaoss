//! Armlet of Mordiggian and Berserker's Sabatons as their own side's sessions see them: the
//! Unholy Strength effect counts its ramp from 0 to 18, which names exactly the health the
//! server's trusted `unholy_borrowed_hp` reads, and `item_slot_active` follows each toggle.

use bota_core::UNHOLY_RAMP_TICKS;
use bota_proto::{Cheat, EffectId, Fixed, HeroId, ItemId, ItemSlot, Order, SlotId, Target, Team};

use crate::harness::{ContractHarness, MAP0, config_for, pick};

fn sven() -> ContractHarness {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::SVEN),
        pick(1, Team::Dire, HeroId::PUCK),
    ];
    let mut h = ContractHarness::new(config_for(MAP0, picks, true));
    h.cheat(0, Cheat::StartGame);
    h
}

/// The slot of the seat's hero that holds `item`, as its session sees it.
fn slot_of(h: &ContractHarness, item: ItemId) -> usize {
    let view = h.seat_view(0);
    let hero = view
        .unit(view.player(SlotId(0)).unwrap().unit.unwrap())
        .unwrap();
    hero.items
        .iter()
        .position(|held| held.is_some_and(|held| held.id == item))
        .expect("the item is carried")
}

/// What the seat's session shows of the hero's Unholy Strength, and its ramp count.
fn shown_ramp(h: &ContractHarness, seat: usize) -> Option<Option<u32>> {
    let view = h.seat_view(seat);
    let hero = view.unit(view.player(SlotId(0)).unwrap().unit?)?;
    hero.effects
        .iter()
        .find(|effect| effect.id == EffectId::UNHOLY_STRENGTH)
        .map(|effect| effect.stacks)
}

fn toggle(h: &mut ContractHarness, slot: usize) {
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot: ItemSlot(slot as u8),
            target: Target::None,
        },
    )]);
}

#[test]
fn unholy_strength_ramp_is_shown_and_matches_the_borrowed_health_through_toggles() {
    for item in [ItemId::ARMLET, ItemId::BERSERKERS_SABATONS] {
        let mut h = sven();
        h.cheat(0, Cheat::Item { item });
        h.step_idle(1);
        let slot = slot_of(&h, item);
        let hero = h.local.hero_of(0).expect("Sven");
        assert!(!h.local.world().item_slot_active(hero, slot), "never used");
        assert_eq!(shown_ramp(&h, 0), None);
        toggle(&mut h, slot);
        for tick in 0..UNHOLY_RAMP_TICKS + 5 {
            let ramp = tick.min(UNHOLY_RAMP_TICKS);
            assert_eq!(
                shown_ramp(&h, 0),
                Some(Some(u32::from(ramp))),
                "{item:?} {tick} ticks after the toggle"
            );
            let world = h.local.world();
            assert_eq!(
                world.unholy_borrowed_hp(hero),
                bota_core::unholy_borrowed_hp(item, ramp),
                "{item:?} at ramp {ramp}"
            );
            assert!(world.item_slot_active(hero, slot));
            h.step_idle(1);
        }
        toggle(&mut h, slot);
        assert_eq!(shown_ramp(&h, 0), None, "{item:?} off");
        assert_eq!(h.local.world().unholy_borrowed_hp(hero), Fixed::ZERO);
        assert!(!h.local.world().item_slot_active(hero, slot));
    }
}
