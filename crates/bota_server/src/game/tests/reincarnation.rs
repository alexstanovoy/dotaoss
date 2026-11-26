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
    let mut fixture = HeroTestFixture::new(HeroId::SNIPER, 800);
    let hero = fixture.hero;
    let max = bota_core::rules::SHRAPNEL_CHARGES;
    let restore = 300;
    for _ in 0..max {
        assert!(
            fixture
                .world
                .sniper
                .spend_shrapnel_charge(hero, max, restore)
                .is_some()
        );
    }
    assert_eq!(fixture.world.sniper.charges_of(hero, max), 0);

    use_refresher(&mut fixture);

    assert_eq!(fixture.world.sniper.charges_of(hero, max), max);
}

#[test]
fn refresher_orb_restores_both_scepter_pounce_charges() {
    let mut fixture = HeroTestFixture::new(HeroId::SLARK, 800);
    let hero = fixture.hero;
    grant_scepter(&mut fixture.world, hero);
    let restore = 300;
    assert_eq!(
        fixture.world.slark.spend_pounce_charge(hero, 2, restore),
        Some(0)
    );
    assert_eq!(
        fixture.world.slark.spend_pounce_charge(hero, 2, restore),
        Some(u32::from(restore))
    );
    assert_eq!(
        fixture.world.slark.spend_pounce_charge(hero, 2, restore),
        None
    );

    use_refresher(&mut fixture);

    assert_eq!(
        fixture.world.slark.spend_pounce_charge(hero, 2, restore),
        Some(0)
    );
    assert_eq!(
        fixture.world.slark.spend_pounce_charge(hero, 2, restore),
        Some(u32::from(restore))
    );
}
