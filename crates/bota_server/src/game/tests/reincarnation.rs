use bota_proto::{AbilityId, Fixed, HeroId, Target};

use super::hero_harness::{HeroTestFixture, give_item_key, grant_scepter};

fn use_refresher(fixture: &mut HeroTestFixture) {
    let hero = fixture.hero;
    give_item_key(&mut fixture.world, hero, 0, "item_refresher");
    fixture.world.mana.get_mut(hero).expect("mana").mana = Fixed::from_int(1000);
    assert!(
        fixture
            .world
            .use_item(hero, 0, Target::None, &mut Vec::new())
    );
}

#[test]
fn refresher_orb_leaves_ceaseless_dirge_on_cooldown() {
    let mut fixture = HeroTestFixture::new(HeroId::UNDYING, 800);
    let hero = fixture.hero;
    let book = fixture.world.abilities.get_mut(hero).expect("abilities");
    let dirge = book
        .slots
        .iter_mut()
        .find(|state| state.id == AbilityId::CEASELESS_DIRGE)
        .expect("Ceaseless Dirge");
    dirge.cooldown = 300;

    use_refresher(&mut fixture);

    let book = fixture.world.abilities.get(hero).expect("abilities");
    let dirge = book
        .slots
        .iter()
        .find(|state| state.id == AbilityId::CEASELESS_DIRGE)
        .expect("Ceaseless Dirge");
    assert_eq!(dirge.cooldown, 300);
}

#[test]
fn refresher_orb_restores_all_shrapnel_charges() {
    check_refresh_pool(HeroId::SNIPER, AbilityId::SHRAPNEL, false);
}

#[test]
fn refresher_orb_restores_both_scepter_pounce_charges() {
    check_refresh_pool(HeroId::SLARK, AbilityId::POUNCE, true);
}

fn check_refresh_pool(hero_id: HeroId, ability: AbilityId, scepter: bool) {
    let mut fixture = HeroTestFixture::new(hero_id, 800);
    let hero = fixture.hero;
    fixture.set_level_and_skills(hero, 6, [1, 1, 1, 1]);
    if scepter {
        grant_scepter(&mut fixture.world, hero);
    }
    let max = fixture.world.remaining_charges(hero, ability).unwrap();
    for _ in 0..max {
        assert!(
            fixture
                .world
                .consume_ability_charge(hero, ability)
                .is_some()
        );
    }
    assert_eq!(fixture.world.remaining_charges(hero, ability), Some(0));

    use_refresher(&mut fixture);

    assert_eq!(fixture.world.remaining_charges(hero, ability), Some(max));
}
