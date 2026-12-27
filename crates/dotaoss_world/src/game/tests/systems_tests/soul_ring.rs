//! The room Soul Ring's mana makes in the maximum. Every settlement here also checks the cached
//! stats against stats worked out from nothing.

use dotaoss_core::{item_by_key, item_def};
use dotaoss_proto::{Fixed, HeroId};

use crate::game::tests::support::{HeroTestFixture, give_item_key};

const GIVEN: i32 = 170;
/// Longer than a grant holds.
const LAPSE: u32 = 301;
/// The ticks between the first use and the second.
const APART: u32 = 60;

fn filled(hero: HeroId) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(hero, 900);
    let hero = f.hero;
    let full = f.world.stats.get(hero).expect("stats").max_mana;
    f.world.mana.get_mut(hero).expect("mana").mana = full;
    f.world.refresh_stats();
    f
}

fn use_ring(f: &mut HeroTestFixture) {
    let item = item_by_key("item_soul_ring").expect("registered");
    let def = item_def(item).expect("defined");
    let grants = |template: &dotaoss_core::ItemModifier| template.temp_mana > 0;
    let index = def.modifiers.iter().position(grants).expect("gives mana") as u8;
    f.world.grant_modifier(f.hero, f.hero, (item, def), index);
    f.world.ensure_stats(f.hero);
}

/// Changes the mana held as a burn does, which touches nothing else the stats are made of.
fn change_mana(f: &mut HeroTestFixture, by: i32) {
    f.world.mana.get_mut(f.hero).expect("mana").mana += Fixed::from_int(by);
    f.world.refresh_stats();
}

fn mana(f: &HeroTestFixture) -> Fixed {
    f.world.mana.get(f.hero).expect("mana").mana
}

fn most(f: &HeroTestFixture) -> Fixed {
    f.world.stats.get(f.hero).expect("stats").max_mana
}

#[test]
fn a_second_grant_keeps_all_its_room_once_the_first_has_lapsed() {
    let mut f = filled(HeroId::LION);
    let lasting = most(&f);
    let given = Fixed::from_int(GIVEN);
    use_ring(&mut f);
    f.world.spend_mana(f.hero, Fixed::from_int(120));
    f.step(APART);
    use_ring(&mut f);
    f.step(LAPSE - APART);
    assert_eq!(most(&f), lasting + given);

    change_mana(&mut f, -120);
    f.step(1);
    assert_eq!(most(&f), lasting + given);
    f.step(APART);
    assert_eq!(most(&f), lasting);
}

#[test]
fn mana_regained_in_the_room_of_a_lapsed_grant_leaves_no_stale_maximum() {
    let mut f = filled(HeroId::LION);
    let lasting = most(&f);
    use_ring(&mut f);
    f.world.spend_mana(f.hero, Fixed::from_int(GIVEN));
    change_mana(&mut f, 100);
    f.step(APART);
    use_ring(&mut f);
    f.step(LAPSE - APART);

    change_mana(&mut f, -120);
    f.step(1);
    assert_eq!(most(&f), lasting + Fixed::from_int(GIVEN));
}

#[test]
fn soul_ring_used_in_the_tick_of_a_swap_counts_from_the_maximum_after_it() {
    let mut f = filled(HeroId::LION);
    let hero = f.hero;
    let lasting = most(&f);
    give_item_key(&mut f.world, hero, 1, "item_mystic_staff");
    f.world.refresh_stats();
    assert!(most(&f) > lasting);
    let raised = most(&f);
    f.world.mana.get_mut(hero).expect("mana").mana = raised;
    f.world.refresh_stats();

    f.world.inventory.get_mut(hero).expect("a bag").slots[1] = None;
    use_ring(&mut f);
    let given = Fixed::from_int(GIVEN);
    assert_eq!(most(&f), lasting + given);
    assert_eq!(mana(&f), lasting + given);
}
