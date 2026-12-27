mod ability_roster_tests {
    use crate::game::tests::support::{
        HeroTestFixture, config_on, grant_scepter, grant_shard, order_for, shown,
    };
    use crate::game::{Entity, World};
    use dotaoss_core::ModifierKind;
    use dotaoss_core::ability_mana_cost;
    use dotaoss_core::contextual_swap::{CONTEXTUAL_SWAPS, ContextualSwap};
    use dotaoss_proto::Order;
    use dotaoss_proto::{AbilityId, AbilityView, Inflictor, Ticks};
    use dotaoss_proto::{
        AbilitySlot, Aim, HeroId, MapId, StatusFlags, Target, Team, UnitView, Vec2,
    };

    /// Seat 0's hero of each kind as it spawns, then with every rank and both upgrades.
    fn every_hero_fresh_and_grown(mut check: impl FnMut(&str, &HeroTestFixture)) {
        for def in &dotaoss_core::HEROES {
            let mut fixture = HeroTestFixture::new(def.id, 900);
            check(def.key, &fixture);
            grow(&mut fixture);
            check(def.key, &fixture);
        }
    }

    fn grow(fixture: &mut HeroTestFixture) {
        let ranks: Vec<u8> = book_of(fixture)
            .slots
            .iter()
            .map(|held| dotaoss_core::ability_def(held.id).map_or(0, |def| def.max_level))
            .collect();
        fixture.set_level_and_skills(fixture.hero, 30, ranks);
        grant_scepter(&mut fixture.world, fixture.hero);
        grant_shard(&mut fixture.world, fixture.hero);
    }

    fn book_of(fixture: &HeroTestFixture) -> &crate::game::AbilityBook {
        fixture.world.abilities.get(fixture.hero).expect("a kit")
    }

    fn own_view(fixture: &HeroTestFixture) -> UnitView {
        shown(&fixture.world, Some(Team::Radiant), fixture.hero)
    }

    /// Asserts that `view` tells of every ability of `unit` once, and of no other: those of its book
    /// and the innate it may hold beside it.
    #[track_caller]
    fn assert_tells_every_ability(world: &World, unit: Entity, view: &UnitView, whose: &str) {
        let mut told: Vec<AbilityId> = view
            .abilities
            .iter()
            .chain(view.hidden_abilities())
            .map(|ability| ability.id)
            .filter(|&id| id != AbilityId::EMPTY)
            .collect();
        let book = world.abilities.get(unit).expect("a kit");
        let mut held: Vec<AbilityId> = book.slots.iter().map(|slot| slot.id).collect();
        held.extend(world.hero_innate(unit).filter(|id| !held.contains(id)));
        told.sort_unstable();
        held.sort_unstable();
        assert_eq!(told, held, "{whose}");
    }

    /// Where the bar of seat 0's hero shows `id`.
    #[track_caller]
    fn button_of(fixture: &HeroTestFixture, id: AbilityId) -> AbilitySlot {
        let bar = own_view(fixture).abilities;
        let at = bar.iter().position(|button| button.id == id);
        at.and_then(|at| AbilitySlot::new(at as u8))
            .unwrap_or_else(|| panic!("{id:?} has no button: {bar:?}"))
    }

    /// Presses the button of `id`, at a spot nearby if it takes one.
    #[track_caller]
    fn press(fixture: &mut HeroTestFixture, id: AbilityId) {
        let slot = button_of(fixture, id);
        // Bulwark is raised at a point, and keeps up when called at another: no point lowers it.
        let lowers = |def: &dotaoss_core::AbilityDef| def.toggle() && reads_on(fixture, id);
        let target = match dotaoss_core::ability_def(id) {
            Some(def) if def.aim == Aim::Point && !lowers(def) => {
                Target::Pos(fixture.mid + Vec2::from_ints(0, 600))
            }
            _ => Target::None,
        };
        order_for(&mut fixture.world, 0, Order::Cast { slot, target });
    }

    #[track_caller]
    fn reads_on(fixture: &HeroTestFixture, id: AbilityId) -> bool {
        let slot = button_of(fixture, id);
        own_view(fixture).abilities[usize::from(slot.index())].on
    }

    #[test]
    fn a_side_is_told_every_ability_of_its_hero_once_on_the_bar_or_hidden() {
        every_hero_fresh_and_grown(|key, fixture| {
            for viewer in [Some(Team::Radiant), None] {
                let view = shown(&fixture.world, viewer, fixture.hero);
                assert_tells_every_ability(&fixture.world, fixture.hero, &view, key);
            }
        });
    }

    #[test]
    fn a_side_is_told_the_innate_of_its_hero_at_level_1_from_the_start() {
        let mut slotless = 0;
        for def in &dotaoss_core::HEROES {
            let Some(innate) = def.innate else { continue };
            let fixture = HeroTestFixture::new(def.id, 900);
            let view = own_view(&fixture);
            let mut told = view.abilities.iter().chain(view.hidden_abilities());
            let held = told.find(|held| held.id == innate);
            assert_eq!(held.and_then(|held| held.level), Some(1), "{}", def.key);
            slotless += usize::from(!def.abilities.contains(&innate));
        }
        assert!(slotless > 0, "some innates sit in no slot");
    }

    /// The projection does not ask what an ability costs that nobody can cast.
    #[test]
    fn an_ability_passive_with_every_upgrade_costs_no_mana() {
        let mut passives = 0;
        for def in dotaoss_core::ABILITIES.iter().filter(|def| !def.retired) {
            if dotaoss_core::ability_passive(def.id, crate::game::project::test_every_upgrade()) {
                let costs = (0..=def.max_level).map(|level| ability_mana_cost(def.id, level));
                assert_eq!(costs.max(), Some(0), "{}", def.key);
                passives += 1;
            }
        }
        assert!(passives > 100, "only {passives} passives");
    }

    #[test]
    fn the_enemy_is_told_of_no_hidden_ability() {
        every_hero_fresh_and_grown(|key, fixture| {
            let view = shown(&fixture.world, Some(Team::Dire), fixture.hero);
            assert!(!view.abilities.is_empty(), "{key} is seen");
            assert_eq!(view.hidden_abilities(), [], "{key}");
        });
    }

    #[test]
    fn a_match_tells_its_side_of_the_objectives_abilities_it_holds_hidden() {
        let config = config_on(MapId(0));
        let mut world = World::for_match(&crate::KITS, &config, config.rng());
        world.step();
        let interactions: Vec<AbilityId> = world.interactions().collect();
        assert!(!interactions.is_empty(), "the map has objectives");
        let hero = world.seats[0].unit.expect("stood up");
        let view = shown(&world, Some(Team::Radiant), hero);
        for id in interactions {
            let hidden = view.hidden_abilities().iter().find(|held| held.id == id);
            assert_eq!(
                hidden.map(|held| (held.level, held.visible(), held.learnable())),
                Some((Some(1), false, Some(false))),
                "{id:?}"
            );
        }
        for (unit, _) in world.abilities.iter() {
            if world.team.get(unit) == Some(&Team::Radiant) && world.pos(unit).is_some() {
                let view = shown(&world, Some(Team::Radiant), unit);
                assert_tells_every_ability(&world, unit, &view, "a Radiant unit");
            }
        }
    }

    #[test]
    fn a_book_holds_both_abilities_of_a_swap_or_neither() {
        every_hero_fresh_and_grown(|key, fixture| {
            let holds = |id| book_of(fixture).slots.iter().any(|held| held.id == id);
            for &ContextualSwap { primary, sub } in CONTEXTUAL_SWAPS {
                assert_eq!(holds(primary), holds(sub), "{key}: {primary:?}, {sub:?}");
            }
        });
    }

    #[test]
    fn an_ability_swapped_off_the_bar_keeps_its_rank_and_cooldown_in_the_hidden_list() {
        let mut fixture = HeroTestFixture::new(HeroId::MONKEY_KING, 900);
        grow(&mut fixture);
        press(&mut fixture, AbilityId::MISCHIEF);
        let view = own_view(&fixture);
        let on_bar = |id| view.abilities.iter().any(|button| button.id == id);
        assert!(on_bar(AbilityId::UNTRANSFORM));
        assert!(!on_bar(AbilityId::MISCHIEF));
        let mischief = view
            .hidden_abilities()
            .iter()
            .find(|held| held.id == AbilityId::MISCHIEF)
            .expect("hidden behind Untransform");
        let held = book_of(&fixture)
            .slots
            .iter()
            .find(|held| held.id == AbilityId::MISCHIEF)
            .expect("in the book");
        assert!(held.cooldown > 0, "the cast put it on cooldown");
        assert_eq!(mischief.level, Some(held.level));
        assert_eq!(mischief.cooldown_left(), Ticks::new(held.cooldown));
        assert_eq!(mischief.learnable(), Some(false));
        assert!(!mischief.visible());
    }

    /// Phoenix, Pangolier and Bex hold an ability and its action in one entry of their book.
    #[test]
    fn an_ability_whose_entry_is_its_action_for_now_is_hidden_with_its_cooldown_running() {
        for (hero, ability, action) in [
            (
                HeroId::PHOENIX,
                AbilityId::ICARUS_DIVE,
                AbilityId::ICARUS_DIVE_STOP,
            ),
            (
                HeroId::PHOENIX,
                AbilityId::FIRE_SPIRITS,
                AbilityId::LAUNCH_FIRE_SPIRIT,
            ),
            (HeroId::PHOENIX, AbilityId::SUN_RAY, AbilityId::SUN_RAY_STOP),
            (HeroId::PANGOLIER, AbilityId::ROLLUP, AbilityId::ROLLUP_STOP),
            (
                HeroId::PANGOLIER,
                AbilityId::GYROSHELL,
                AbilityId::GYROSHELL_STOP,
            ),
            (
                HeroId::BEX,
                AbilityId::BEX_SHRIEK,
                AbilityId::BEX_SHRIEK_STOP,
            ),
            (
                HeroId::BEX,
                AbilityId::BEX_HOWLING_MASS,
                AbilityId::BEX_ENGORGE,
            ),
        ] {
            let mut fixture = HeroTestFixture::new(hero, 900);
            grow(&mut fixture);
            let bar = own_view(&fixture).abilities;
            let rank = bar
                .iter()
                .find(|held| held.id == ability)
                .expect("on the bar")
                .level;
            press(&mut fixture, ability);
            let mut hidden_at = Vec::new();
            for _ in 0..1_500 {
                fixture.step(1);
                let view = own_view(&fixture);
                let on = |list: &[AbilityView], id| list.iter().find(|held| held.id == id).copied();
                let (button, hidden) = (
                    on(&view.abilities, ability),
                    on(view.hidden_abilities(), ability),
                );
                assert_ne!(
                    button.is_some(),
                    hidden.is_some(),
                    "{ability:?} is told once"
                );
                if let Some(hidden) = hidden {
                    assert!(on(&view.abilities, action).is_some(), "behind {action:?}");
                    assert_eq!(hidden.level, rank, "{ability:?}");
                }
                let told = button.or(hidden).expect("told").cooldown_left().count();
                if let Some(&before) = hidden_at.last() {
                    assert_eq!(told, before - 1, "{ability:?} cools down as time passes");
                }
                match hidden {
                    Some(_) => hidden_at.push(told),
                    None if hidden_at.is_empty() => {}
                    None => break,
                }
            }
            assert!(
                hidden_at.len() > 1,
                "{action:?} took the entry of {ability:?}"
            );
            button_of(&fixture, ability);
        }
    }

    #[test]
    fn an_action_granted_with_a_hero_level_is_told_at_level_1_before_its_parent_is_learned() {
        let fixture = HeroTestFixture::new(HeroId::ELDER_TITAN, 900);
        let view = own_view(&fixture);
        for (id, level) in [
            (AbilityId::ANCESTRAL_SPIRIT, 0),
            (AbilityId::MOVE_SPIRIT, 1),
            (AbilityId::RETURN_SPIRIT, 1),
        ] {
            let mut told = view.abilities.iter().chain(view.hidden_abilities());
            let held = told.find(|held| held.id == id).expect("in the book");
            assert_eq!(held.level, Some(level), "{id:?}");
            assert_ne!(held.enabled(), Some(true), "{id:?} cannot be used yet");
        }
    }

    #[test]
    fn a_planted_barrel_has_its_detonation_on_the_button_that_planted_it_alone() {
        let buttons = |fixture: &HeroTestFixture| -> Vec<AbilityId> {
            let bar = own_view(fixture).abilities;
            bar.iter().map(|button| button.id).collect()
        };
        let mut fixture = HeroTestFixture::new(HeroId::TECHIES, 900);
        grow(&mut fixture);
        let mut expected = buttons(&fixture);
        let barrel = button_of(&fixture, AbilityId::MUTUALLY_ASSURED_DESTRUCTION);
        press(&mut fixture, AbilityId::MUTUALLY_ASSURED_DESTRUCTION);
        fixture.step(90);
        assert!(fixture.world.has_planted_mad_barrel(fixture.hero));
        expected[usize::from(barrel.index())] = AbilityId::FOCUSED_DETONATE;
        assert_eq!(buttons(&fixture), expected);
    }

    #[test]
    fn a_queued_action_stays_on_the_button_it_was_pressed_on_once_its_state_ends() {
        let mut fixture = HeroTestFixture::new(HeroId::TROLL_WARLORD, 900);
        grow(&mut fixture);
        press(&mut fixture, AbilityId::SWITCH_STANCE);
        let away = dotaoss_proto::NavTarget::Pos(fixture.mid + Vec2::from_ints(0, 2000));
        order_for(&mut fixture.world, 0, Order::Move { target: away });
        let slot = button_of(&fixture, AbilityId::WHIRLING_AXES_MELEE);
        let axes = Order::Cast {
            slot,
            target: Target::None,
        };
        fixture.world.advance_trusted(&[crate::game::Command::unit(
            dotaoss_proto::SlotId::of::<0>(),
            None,
            axes,
            dotaoss_proto::QueueMode::Append,
            0,
        )
        .into()]);
        assert_eq!(own_view(&fixture).queue(), [axes], "in melee stance");

        fixture.world.remove_effect(
            fixture.hero,
            crate::game::RemovalReason::Consumed,
            dotaoss_proto::EffectId::TROLL_MELEE_STANCE,
        );
        assert_eq!(button_of(&fixture, AbilityId::WHIRLING_AXES_RANGED), slot);
        assert_eq!(own_view(&fixture).queue(), [axes], "back in ranged stance");
    }

    /// Voodoo Restoration heals its own caster for a moment after it is switched off, and Attribute
    /// Shift leaves the points it moved.
    #[test]
    fn a_toggle_reads_on_from_the_press_that_starts_it_to_the_press_that_ends_it() {
        // Longer than the cooldown of any toggle, so that every press counts.
        const APART: u32 = 45;
        // Io's Spirits In and Out steer the orbs and wear no modifier, so neither ever reads on.
        const STEERING: [AbilityId; 2] = [AbilityId::WISP_SPIRITS_IN, AbilityId::WISP_SPIRITS_OUT];
        let (mut toggles, mut wrong) = (0, Vec::new());
        for def in &dotaoss_core::HEROES {
            let mut fixture = HeroTestFixture::new(def.id, 900);
            grow(&mut fixture);
            // Phantom Rush is switched on by the tick after it is learned.
            fixture.step(1);
            let buttons: Vec<AbilityId> = own_view(&fixture)
                .abilities
                .iter()
                .map(|button| button.id)
                .filter(|id| !STEERING.contains(id))
                .filter(|&id| dotaoss_core::ability_def(id).is_some_and(|def| def.toggle()))
                .collect();
            for id in buttons {
                let before = reads_on(&fixture, id);
                for on in [!before, before] {
                    press(&mut fixture, id);
                    let at_once = reads_on(&fixture, id);
                    fixture.step(APART);
                    let later = reads_on(&fixture, id);
                    if (at_once, later) != (on, on) {
                        wrong.push((def.key, id, on, at_once, later));
                    }
                }
                toggles += 1;
            }
        }
        assert!(toggles >= 10, "only {toggles} toggles pressed");
        assert_eq!(
            wrong,
            [],
            "hero, toggle, pressed to, read at once, read later"
        );
    }

    #[test]
    fn a_modifier_a_toggle_hands_its_own_caster_does_not_read_as_the_toggle() {
        let mut fixture = HeroTestFixture::new(HeroId::LARGO, 900);
        grow(&mut fixture);
        fixture.world.put_modifier(
            fixture.hero,
            crate::game::Modifier::from_delta(
                ModifierKind::state(
                    dotaoss_proto::EffectId::LARGO_GROOVIN_ALLY_ARMOR,
                    dotaoss_core::ModFlags::NONE,
                ),
                Some(fixture.hero),
                Some(Inflictor::Ability(AbilityId::AMPHIBIAN_RHAPSODY)),
                Some(15),
            ),
        );
        assert!(!reads_on(&fixture, AbilityId::AMPHIBIAN_RHAPSODY));
    }

    #[test]
    fn a_hero_split_into_others_is_stunned_and_hidden_but_not_invisible() {
        let mut fixture = HeroTestFixture::new(HeroId::BREWMASTER, 900);
        grow(&mut fixture);
        press(&mut fixture, AbilityId::PRIMAL_SPLIT);
        fixture.step(60);
        assert!(fixture.world.specialist_substituted(fixture.hero));
        let split = own_view(&fixture).statuses.bits;
        for (flag, name) in [
            (StatusFlags::HIDDEN_BODY, "hidden"),
            (StatusFlags::INVULNERABLE, "invulnerable"),
            (StatusFlags::OUT_OF_GAME, "out of the game"),
            (StatusFlags::STUNNED, "stunned"),
        ] {
            assert_ne!(split & flag, 0, "the split hero is {name}");
        }
        assert_eq!(split & StatusFlags::INVISIBLE, 0, "it is not invisible");
    }
}
