mod tests {
    use dotaoss_core::{MELEE_CREEP, UnitTargets};
    use dotaoss_proto::{Fixed, HeroId, SlotId, Team, Vec2};

    use crate::game::area::{Allegiance, AreaQuery, Pierce, Radius};
    use crate::game::{Entity, World};

    const AT: Vec2 = Vec2::from_ints(6000, 6000);

    /// A Radiant hero and creep, a Dire creep and a neutral one, all at `AT`, and a Dire creep
    /// far off, with the buckets laid.
    fn crowd() -> (World, [Entity; 5]) {
        let mut world = World::new(&crate::KITS);
        let units = [
            world.spawn_hero(Team::Radiant, AT, SlotId::of::<0>(), HeroId::PUDGE),
            world.spawn_unit(&MELEE_CREEP, Team::Radiant, AT + Vec2::from_ints(30, 0)),
            world.spawn_unit(&MELEE_CREEP, Team::Dire, AT + Vec2::from_ints(0, 30)),
            world.spawn_unit(&MELEE_CREEP, Team::Neutral, AT + Vec2::from_ints(-30, 0)),
            world.spawn_unit(&MELEE_CREEP, Team::Dire, AT + Vec2::from_ints(3000, 0)),
        ];
        world.settle();
        world.lay_bodies();
        (world, units)
    }

    fn found(world: &World, query: AreaQuery) -> Vec<Entity> {
        world.area_targets(query).to_vec()
    }

    #[test]
    fn an_area_query_takes_foes_friends_or_both_in_slot_order() {
        let (world, [hero, ally, foe, neutral, _]) = crowd();
        let reach = Fixed::from_int(200);
        let enemies = AreaQuery::enemies(Team::Radiant, AT, reach, Pierce::NoBkb);
        let allies = AreaQuery::allies(Team::Radiant, AT, reach, Pierce::NoBkb);
        let both = AreaQuery::both(Team::Radiant, AT, reach, Pierce::NoBkb);
        assert_eq!(found(&world, enemies), [foe, neutral]);
        assert_eq!(found(&world, allies), [hero, ally]);
        assert_eq!(found(&world, both), [hero, ally, foe, neutral]);
    }

    #[test]
    fn an_area_query_of_heroes_leaves_the_creeps_out() {
        let (world, [hero, ..]) = crowd();
        let allies = AreaQuery::allies(Team::Radiant, AT, Fixed::from_int(200), Pierce::NoBkb)
            .of_kinds(UnitTargets::HERO);
        assert_eq!(found(&world, allies), [hero]);
    }

    #[test]
    fn an_area_query_finds_what_moved_in_since_the_buckets_were_laid_and_not_what_left() {
        let (mut world, [_, _, foe, neutral, far]) = crowd();
        world.transform.get_mut(far).expect("standing").pos = AT;
        world.transform.get_mut(foe).expect("standing").pos = AT + Vec2::from_ints(0, 3000);
        let enemies = AreaQuery::enemies(Team::Radiant, AT, Fixed::from_int(200), Pierce::NoBkb);
        assert_eq!(found(&world, enemies), [neutral, far]);
        assert!(world.any_in_area(enemies));
    }

    #[test]
    fn an_area_with_nobody_in_it_holds_no_unit_and_nothing_positioned() {
        let (world, _) = crowd();
        let away = AT + Vec2::from_ints(-2000, -2000);
        let both = AreaQuery::both(Team::Radiant, away, Fixed::from_int(200), Pierce::Bkb);
        assert!(!world.any_in_area(both));
        assert!(
            world
                .positioned_within(away, Fixed::from_int(200))
                .is_empty()
        );
    }

    #[test]
    fn a_fixed_radius_ignores_the_aoe_bonus_an_aoe_radius_takes() {
        let (mut world, [hero, ..]) = crowd();
        world.stats.get_mut(hero).expect("stats").aoe_bonus = 100;
        let reach = |radius| {
            let query = world.area_query(hero, Allegiance::Both, AT, radius, Pierce::NoBkb);
            query.expect("the hero has a side").reach
        };
        assert_eq!(reach(Radius::fixed(150)), Fixed::from_int(150));
        assert_eq!(reach(Radius::aoe(150)), Fixed::from_int(250));
    }
}
