mod tests {
    use dotaoss_proto::AbilityId as A;
    use dotaoss_proto::{HeroId, TalentSlot};

    use crate::game::tests::support::HeroTestFixture;

    /// `hero` at level 25 with `ability` at `rank`, its pool counted.
    fn holder(hero: HeroId, ability: A, rank: u8) -> HeroTestFixture {
        let mut fx = HeroTestFixture::new(hero, 900);
        fx.set_level_and_skills(fx.hero, 25, []);
        set_rank(&mut fx, ability, rank);
        fx.step(2);
        fx
    }

    fn set_rank(fx: &mut HeroTestFixture, ability: A, rank: u8) {
        let book = fx.world.abilities.get_mut(fx.hero).expect("a hero's book");
        let slot = book.slots.iter_mut().find(|held| held.id == ability);
        slot.expect("the hero's own ability").level = rank;
    }

    fn charges(fx: &HeroTestFixture, ability: A) -> u8 {
        let held = fx.world.remaining_charges(fx.hero, ability);
        held.expect("a pool")
    }

    /// Hoodwink's talent of one more Scurry charge.
    fn take_scurry_talent(fx: &mut HeroTestFixture) {
        let book = fx.world.abilities.get_mut(fx.hero).expect("a hero's book");
        let talents = book.talents.with(TalentSlot::of::<3>());
        book.talents = talents.expect("the other talent of its tier is untaken");
    }

    /// Dota 7.42a (build 7029): a full Scurry still holds two charges as its talent makes room for
    /// a third.
    #[test]
    fn room_a_talent_adds_to_a_full_pool_comes_empty_and_recharges() {
        let mut fx = holder(HeroId::HOODWINK, A::HOODWINK_SCURRY, 4);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 2);
        take_scurry_talent(&mut fx);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 2);
        let period = fx
            .world
            .ability_recharge_period(fx.hero, A::HOODWINK_SCURRY);
        fx.step(period);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 2);
        fx.step(1);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 3);
    }

    #[test]
    fn a_refresh_fills_a_grown_pool_to_its_present_size() {
        let mut fx = holder(HeroId::HOODWINK, A::HOODWINK_SCURRY, 4);
        take_scurry_talent(&mut fx);
        fx.step(2);
        fx.world.refresh_ability_charges(fx.hero);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 3);
        fx.step(2);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 3);
    }

    /// Dota 7.42a (build 7029): Spin Web goes from three charges to five as it is ranked up, and
    /// from four to six with one of them spent.
    #[test]
    fn a_rank_brings_its_new_charges_at_once() {
        let mut fx = holder(HeroId::BROODMOTHER, A::SPIN_WEB, 1);
        assert_eq!(charges(&fx, A::SPIN_WEB), 3);
        set_rank(&mut fx, A::SPIN_WEB, 2);
        assert_eq!(charges(&fx, A::SPIN_WEB), 5);
        assert!(
            fx.world
                .consume_ability_charge(fx.hero, A::SPIN_WEB)
                .is_some()
        );
        set_rank(&mut fx, A::SPIN_WEB, 3);
        assert_eq!(charges(&fx, A::SPIN_WEB), 6);
    }
}
