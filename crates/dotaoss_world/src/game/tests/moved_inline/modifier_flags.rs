mod tests {
    use crate::game::Modifier;
    use dotaoss_core::ModifierKind;
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::HeroId;

    use crate::game::tests::support::HeroTestFixture;

    #[test]
    fn break_stops_a_passive_as_the_live_game_does_and_not_always_as_its_data_says() {
        let mut fx = HeroTestFixture::new(HeroId::AXE, 600);
        let passives = [
            (AbilityId::STATIC_FIELD, false),
            // The data calls it breakable and the live game does not break it.
            (AbilityId::PACK_HUNTER, true),
            // The data does not call it breakable and the live game breaks it.
            (AbilityId::KAZURAI_KATANA, false),
        ];
        for (ability, _) in passives {
            assert!(fx.world.passive_active(fx.hero, ability), "{ability:?}");
        }
        fx.world.put_modifier(
            fx.hero,
            Modifier::new(ModifierKind::Broken, None, None, Some(90)),
        );
        for (ability, works) in passives {
            let active = fx.world.passive_active(fx.hero, ability);
            assert_eq!(active, works, "{ability:?}");
        }
    }

    #[test]
    fn a_player_without_auto_attack_holds_back_the_hero_and_not_its_wards() {
        let mut fx = HeroTestFixture::new(HeroId::SHADOW_SHAMAN, 600);
        let ward = fx.world.spawn_timed_summon(
            fx.hero,
            AbilityId::MASS_SERPENT_WARD,
            &dotaoss_core::MELEE_CREEP,
            fx.mid,
            600,
            None,
            0,
        );
        assert!(!fx.world.seat_auto_attack_disabled(fx.hero));
        fx.world.seats[0].no_auto_attack = true;
        assert!(fx.world.seat_auto_attack_disabled(fx.hero));
        assert!(!fx.world.seat_auto_attack_disabled(ward));
        assert!(!fx.world.seat_auto_attack_disabled(fx.foe));
    }
}
