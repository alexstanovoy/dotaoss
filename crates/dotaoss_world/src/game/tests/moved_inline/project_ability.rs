mod ability_roster_tests {
    use crate::game::tests::support::{
        HeroTestFixture, config_on, grant_scepter, grant_shard, order_for, shown,
    };
    use crate::game::{Entity, World};
    use dotaoss_core::ModifierKind;
    use dotaoss_core::ability_mana_cost;
    use dotaoss_core::contextual_swap::{BAR_SWAPS, BarPlace, BarSwap};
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
                hidden.map(|held| (held.level, held.learnable())),
                Some((Some(1), Some(false))),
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
            for &BarSwap {
                primary,
                sub,
                place,
                ..
            } in BAR_SWAPS
            {
                if place != BarPlace::InsteadOf {
                    continue;
                }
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
    }

    #[test]
    fn open_ground_mischief_unifies_view_event_and_order_target_visibility() {
        let mut fixture = HeroTestFixture::new(HeroId::MONKEY_KING, 500);
        grow(&mut fixture);
        let mk = fixture.hero;
        let dire_seat = fixture
            .world
            .seats
            .iter()
            .find(|seat| seat.team == Team::Dire)
            .cloned()
            .expect("Dire seat");
        assert!(fixture.world.shows(Team::Dire, mk));
        assert!(fixture.world.shows_unit(Team::Dire, mk));
        assert!(fixture.world.carried(Some(Team::Dire), mk));
        assert!(fixture.world.sees_now(Team::Dire, mk));
        assert_eq!(
            fixture.world.seen_by(&dire_seat, crate::game::wire_id(mk)),
            Ok(mk)
        );

        press(&mut fixture, AbilityId::MISCHIEF);
        assert!(fixture.world.is_mischief_active(mk));
        assert!(!fixture.world.mischief_is_creep(mk));
        assert!(
            fixture.world.shows(Team::Dire, mk),
            "enemy still has optical sight of the spot"
        );
        assert!(!fixture.world.shows_unit(Team::Dire, mk));
        assert!(!fixture.world.carried(Some(Team::Dire), mk));
        assert!(!fixture.world.sees_now(Team::Dire, mk));
        assert_eq!(
            fixture.world.seen_by(&dire_seat, crate::game::wire_id(mk)),
            Err(dotaoss_proto::RejectReason::UnknownTarget)
        );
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
        let mut fixture = HeroTestFixture::new(HeroId::NAGA_SIREN, 900);
        grow(&mut fixture);
        press(&mut fixture, AbilityId::SONG_OF_THE_SIREN);
        fixture.step(30);
        let away = dotaoss_proto::NavTarget::Pos(fixture.mid + Vec2::from_ints(0, 2000));
        order_for(&mut fixture.world, 0, Order::Move { target: away });
        let slot = button_of(&fixture, AbilityId::SONG_OF_THE_SIREN_CANCEL);
        let cancel = Order::Cast {
            slot,
            target: Target::None,
        };
        fixture.world.advance_trusted(&[crate::game::Command::unit(
            dotaoss_proto::SlotId::of::<0>(),
            None,
            cancel,
            dotaoss_proto::QueueMode::Append,
            0,
        )
        .into()]);
        assert_eq!(own_view(&fixture).queue(), [cancel], "during Song");

        fixture.world.remove_effect(
            fixture.hero,
            crate::game::RemovalReason::Consumed,
            dotaoss_proto::EffectId::SONG_OF_THE_SIREN_AURA,
        );
        assert_eq!(button_of(&fixture, AbilityId::SONG_OF_THE_SIREN), slot);
        assert_eq!(own_view(&fixture).queue(), [cancel], "after Song ends");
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

/// Ability-bar swap parity tests against live Dota 7.42a (build 7029).
mod bar_swaps_7029 {
    use std::collections::BTreeSet;

    use dotaoss_core::contextual_swap::{
        BAR_SWAPS, BarPlace, bar_swap_for_primary, bar_swap_for_sub,
    };
    use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Order, Target, Team, Vec2};

    use crate::game::tests::support::{
        HeroTestFixture, grant_scepter, grant_shard, order_for, shown,
    };
    use crate::game::{Command, Entity, wire_id};
    use dotaoss_proto::{AbilitySlot, QueueMode, RejectReason, SlotId};

    fn own_bar(f: &HeroTestFixture, unit: Entity) -> Vec<Ab> {
        shown(&f.world, Some(Team::Radiant), unit)
            .abilities
            .into_iter()
            .map(|a| a.id)
            .collect()
    }

    fn enemy_bar(f: &HeroTestFixture, unit: Entity) -> Option<Vec<Ab>> {
        f.world
            .view(Team::Dire)
            .units
            .into_iter()
            .find(|u| u.id == wire_id(unit))
            .map(|u| u.abilities.into_iter().map(|a| a.id).collect())
    }

    fn assert_no_duplicate_buttons(bar: &[Ab], label: &str) {
        let mut seen = BTreeSet::new();
        for &id in bar {
            if id != Ab::EMPTY {
                assert!(
                    seen.insert(id),
                    "{label}: duplicate ability {id:?} in {bar:?}"
                );
            }
        }
    }

    fn max_hero_skills(f: &mut HeroTestFixture) {
        let entity = f.hero;
        let ranks: Vec<u8> = f
            .world
            .abilities
            .get(entity)
            .expect("book")
            .slots
            .iter()
            .map(|held| dotaoss_core::ability_def(held.id).map_or(0, |def| def.max_level))
            .collect();
        f.set_level_and_skills(entity, 25, ranks);
        f.world.refresh_stats();
    }

    fn cast_bar_ability(f: &mut HeroTestFixture, id: Ab, target: Target) {
        let slot = f.projected_slot(id);
        order_for(&mut f.world, 0, Order::Cast { slot, target });
    }

    fn cast_offset(f: &mut HeroTestFixture, id: Ab, dx: i32, dy: i32) {
        let pos = f.mid + Vec2::from_ints(dx, dy);
        cast_bar_ability(f, id, Target::Pos(pos));
    }

    fn cast_on_foe(f: &mut HeroTestFixture, id: Ab) {
        let foe = f.foe;
        cast_bar_ability(f, id, Target::Unit(wire_id(foe)));
    }

    fn assert_replaces_in_place(
        label: &str,
        before: &[Ab],
        after: &[Ab],
        enemy_after: Option<&[Ab]>,
        primary: Ab,
        sub: Ab,
        expected_slot: usize,
    ) {
        assert_no_duplicate_buttons(before, label);
        assert_no_duplicate_buttons(after, label);
        assert_eq!(
            before.get(expected_slot),
            Some(&primary),
            "{label}: expected {primary:?} at slot {expected_slot}, got {before:?}"
        );
        let mut expected_after = before.to_vec();
        expected_after[expected_slot] = sub;
        assert_eq!(
            after, expected_after,
            "{label}: {sub:?} must replace {primary:?} in slot {expected_slot} without shifting or duplicating"
        );
        if let Some(enemy_after) = enemy_after {
            assert!(
                !enemy_after.contains(&sub),
                "{label}: enemy view must not leak {sub:?}: {enemy_after:?}"
            );
        }
    }

    #[test]
    fn bar_swap_alchemist_replaces_concoction_in_place() {
        let mut f = HeroTestFixture::new(HeroId::ALCHEMIST, 500);
        max_hero_skills(&mut f);
        let before = own_bar(&f, f.hero);
        assert_eq!(
            before,
            [
                Ab::ACID_SPRAY,
                Ab::UNSTABLE_CONCOCTION,
                Ab::CORROSIVE_WEAPONRY,
                Ab::CHEMICAL_RAGE,
            ]
        );
        cast_bar_ability(&mut f, Ab::UNSTABLE_CONCOCTION, Target::None);
        f.step(15);
        assert_replaces_in_place(
            "alchemist",
            &before,
            &own_bar(&f, f.hero),
            enemy_bar(&f, f.hero).as_deref(),
            Ab::UNSTABLE_CONCOCTION,
            Ab::UNSTABLE_CONCOCTION_THROW,
            1,
        );
    }

    #[test]
    fn bar_swap_ancient_apparition_replaces_ice_blast_in_place() {
        let mut f = HeroTestFixture::new(HeroId::ANCIENT_APPARITION, 2000);
        max_hero_skills(&mut f);
        let before = own_bar(&f, f.hero);
        assert_eq!(
            before,
            [
                Ab::COLD_FEET,
                Ab::ICE_VORTEX,
                Ab::CHILLING_TOUCH,
                Ab::ICE_BLAST,
            ]
        );
        cast_offset(&mut f, Ab::ICE_BLAST, 2000, 0);
        f.step(15);
        assert_replaces_in_place(
            "ancient_apparition",
            &before,
            &own_bar(&f, f.hero),
            enemy_bar(&f, f.hero).as_deref(),
            Ab::ICE_BLAST,
            Ab::ICE_BLAST_RELEASE,
            3,
        );
    }

    #[test]
    fn bar_swap_bane_replaces_nightmare_in_place() {
        let mut f = HeroTestFixture::new(HeroId::BANE, 400);
        max_hero_skills(&mut f);
        let before = own_bar(&f, f.hero);
        cast_on_foe(&mut f, Ab::NIGHTMARE);
        f.step(20);
        assert_replaces_in_place(
            "bane",
            &before,
            &own_bar(&f, f.hero),
            enemy_bar(&f, f.hero).as_deref(),
            Ab::NIGHTMARE,
            Ab::NIGHTMARE_END,
            2,
        );
    }

    #[test]
    fn bar_swap_centaur_scepter_replaces_work_horse_with_mount() {
        let mut f = HeroTestFixture::new(HeroId::CENTAUR, 500);
        max_hero_skills(&mut f);
        grant_scepter(&mut f.world, f.hero);
        f.step(1);
        let before = own_bar(&f, f.hero);
        let work_horse_slot = before
            .iter()
            .position(|&id| id == Ab::WORK_HORSE)
            .expect("Work Horse on bar with Scepter");
        cast_bar_ability(&mut f, Ab::WORK_HORSE, Target::None);
        f.step(10);
        assert_replaces_in_place(
            "centaur",
            &before,
            &own_bar(&f, f.hero),
            enemy_bar(&f, f.hero).as_deref(),
            Ab::WORK_HORSE,
            Ab::CENTAUR_MOUNT,
            work_horse_slot,
        );
    }

    #[test]
    fn bar_swap_chaos_knight_replaces_armageddon_during_charge_only() {
        let mut f = HeroTestFixture::new(HeroId::CHAOS_KNIGHT, 1200);
        max_hero_skills(&mut f);
        let before = own_bar(&f, f.hero);
        let arm_slot = before
            .iter()
            .position(|&id| id == Ab::ARMAGEDDON)
            .expect("Armageddon on bar");
        cast_bar_ability(&mut f, Ab::PHANTASM, Target::None);
        f.step(30);
        cast_offset(&mut f, Ab::ARMAGEDDON, 900, 0);
        for _ in 0..45 {
            f.step(1);
            if f.has_effect(f.hero, Ef::ARMAGEDDON_WINDUP) {
                break;
            }
        }
        assert!(f.has_effect(f.hero, Ef::ARMAGEDDON_WINDUP));
        assert_eq!(
            own_bar(&f, f.hero),
            before,
            "Chaos Knight must keep Armageddon during windup"
        );
        for _ in 0..90 {
            f.step(1);
            if f.has_effect(f.hero, Ef::ARMAGEDDON_CHARGE) {
                break;
            }
        }
        assert!(f.has_effect(f.hero, Ef::ARMAGEDDON_CHARGE));
        assert_replaces_in_place(
            "chaos_knight_charge",
            &before,
            &own_bar(&f, f.hero),
            enemy_bar(&f, f.hero).as_deref(),
            Ab::ARMAGEDDON,
            Ab::ARMAGEDDON_END,
            arm_slot,
        );
    }

    #[test]
    fn bar_swap_clockwerk_shard_replaces_jetpack_with_toggle() {
        let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 500);
        max_hero_skills(&mut f);
        grant_shard(&mut f.world, f.hero);
        f.step(1);
        let before = own_bar(&f, f.hero);
        let jetpack_slot = before
            .iter()
            .position(|&id| id == Ab::JETPACK)
            .expect("Jetpack on bar with Shard");
        cast_bar_ability(&mut f, Ab::JETPACK, Target::None);
        f.step(10);
        assert_replaces_in_place(
            "rattletrap",
            &before,
            &own_bar(&f, f.hero),
            enemy_bar(&f, f.hero).as_deref(),
            Ab::JETPACK,
            Ab::JETPACK_TOGGLE,
            jetpack_slot,
        );
    }

    #[test]
    fn bar_swap_crystal_maiden_requires_scepter_for_freezing_field_stop() {
        // Without Scepter: channeling Freezing Field keeps FREEZING_FIELD on the bar.
        {
            let mut f = HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, 500);
            max_hero_skills(&mut f);
            let before = own_bar(&f, f.hero);
            cast_bar_ability(&mut f, Ab::FREEZING_FIELD, Target::None);
            f.step(10);
            assert!(f.has_effect(f.hero, Ef::FREEZING_FIELD));
            assert_eq!(
                own_bar(&f, f.hero),
                before,
                "bare Crystal Maiden must not swap Freezing Field to Stop"
            );
        }
        // With Scepter: Freezing Field swaps in-place to FREEZING_FIELD_STOP.
        {
            let mut f = HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, 500);
            max_hero_skills(&mut f);
            grant_scepter(&mut f.world, f.hero);
            f.step(1);
            let before = own_bar(&f, f.hero);
            let ff_slot = before
                .iter()
                .position(|&id| id == Ab::FREEZING_FIELD)
                .expect("Freezing Field on bar");
            cast_bar_ability(&mut f, Ab::FREEZING_FIELD, Target::None);
            f.step(10);
            assert_replaces_in_place(
                "crystal_maiden_scepter",
                &before,
                &own_bar(&f, f.hero),
                enemy_bar(&f, f.hero).as_deref(),
                Ab::FREEZING_FIELD,
                Ab::FREEZING_FIELD_STOP,
                ff_slot,
            );
        }
    }

    #[test]
    fn bar_swap_dawnbreaker_hammer_and_solar_guardian() {
        {
            let mut f = HeroTestFixture::new(HeroId::DAWNBREAKER, 900);
            max_hero_skills(&mut f);
            let before = own_bar(&f, f.hero);
            cast_offset(&mut f, Ab::CELESTIAL_HAMMER, 900, 0);
            f.step(12);
            assert_replaces_in_place(
                "dawnbreaker_hammer",
                &before,
                &own_bar(&f, f.hero),
                enemy_bar(&f, f.hero).as_deref(),
                Ab::CELESTIAL_HAMMER,
                Ab::CONVERGE,
                1,
            );
        }
        {
            let mut f = HeroTestFixture::new(HeroId::DAWNBREAKER, 900);
            let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (900, 0));
            max_hero_skills(&mut f);
            let before = own_bar(&f, f.hero);
            let ally_pos = f.pos(ally);
            cast_bar_ability(&mut f, Ab::SOLAR_GUARDIAN, Target::Pos(ally_pos));
            for _ in 0..80 {
                f.step(1);
                if f.has_effect(f.hero, Ef::SOLAR_GUARDIAN_AIR) {
                    break;
                }
            }
            assert!(f.has_effect(f.hero, Ef::SOLAR_GUARDIAN_AIR));
            assert_eq!(
                own_bar(&f, f.hero),
                before,
                "bare Dawnbreaker must not add an extra button while airborne"
            );
        }
        {
            let mut f = HeroTestFixture::new(HeroId::DAWNBREAKER, 900);
            let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (900, 0));
            max_hero_skills(&mut f);
            grant_scepter(&mut f.world, f.hero);
            f.step(1);
            let before = own_bar(&f, f.hero);
            let sg_slot = before
                .iter()
                .position(|&id| id == Ab::SOLAR_GUARDIAN)
                .expect("Solar Guardian on bar");
            let ally_pos = f.pos(ally);
            cast_bar_ability(&mut f, Ab::SOLAR_GUARDIAN, Target::Pos(ally_pos));
            for _ in 0..80 {
                f.step(1);
                if f.has_effect(f.hero, Ef::SOLAR_GUARDIAN_AIR) {
                    break;
                }
            }
            assert!(f.has_effect(f.hero, Ef::SOLAR_GUARDIAN_AIR));
            assert_replaces_in_place(
                "dawnbreaker_scepter_land",
                &before,
                &own_bar(&f, f.hero),
                enemy_bar(&f, f.hero).as_deref(),
                Ab::SOLAR_GUARDIAN,
                Ab::DAWNBREAKER_LAND,
                sg_slot,
            );
        }
    }

    #[test]
    fn bar_swap_dazzle_soul_replaces_nothl_projection_while_body_keeps_it() {
        let mut f = HeroTestFixture::new(HeroId::DAZZLE, 600);
        max_hero_skills(&mut f);
        let before = own_bar(&f, f.hero);
        let np_slot = before
            .iter()
            .position(|&id| id == Ab::NOTHL_PROJECTION)
            .expect("Nothl Projection on bar");
        cast_offset(&mut f, Ab::NOTHL_PROJECTION, 300, 0);
        f.step(15);
        assert_eq!(
            own_bar(&f, f.hero),
            before,
            "Dazzle's main hero body must keep Nothl Projection on its bar"
        );
        let soul = f
            .world
            .dazzle
            .projections
            .iter()
            .find(|link| link.body == f.hero)
            .map(|link| link.soul)
            .expect("Nothl Projection soul spawned");
        assert_replaces_in_place(
            "dazzle_soul",
            &before,
            &own_bar(&f, soul),
            enemy_bar(&f, soul).as_deref(),
            Ab::NOTHL_PROJECTION,
            Ab::NOTHL_PROJECTION_END,
            np_slot,
        );
    }

    #[test]
    fn bar_swap_hoodwink_replaces_sharpshooter_with_release() {
        let mut f = HeroTestFixture::new(HeroId::HOODWINK, 800);
        max_hero_skills(&mut f);
        let before = own_bar(&f, f.hero);
        let ss_slot = before
            .iter()
            .position(|&id| id == Ab::HOODWINK_SHARPSHOOTER)
            .expect("Sharpshooter on bar");
        cast_offset(&mut f, Ab::HOODWINK_SHARPSHOOTER, 800, 0);
        f.step(12);
        assert_replaces_in_place(
            "hoodwink",
            &before,
            &own_bar(&f, f.hero),
            enemy_bar(&f, f.hero).as_deref(),
            Ab::HOODWINK_SHARPSHOOTER,
            Ab::HOODWINK_SHARPSHOOTER_RELEASE,
            ss_slot,
        );
    }

    #[test]
    fn bar_swap_kunkka_replaces_x_marks_with_return() {
        let mut f = HeroTestFixture::new(HeroId::KUNKKA, 400);
        max_hero_skills(&mut f);
        let before = own_bar(&f, f.hero);
        cast_on_foe(&mut f, Ab::X_MARKS_THE_SPOT);
        f.step(20);
        assert_replaces_in_place(
            "kunkka",
            &before,
            &own_bar(&f, f.hero),
            enemy_bar(&f, f.hero).as_deref(),
            Ab::X_MARKS_THE_SPOT,
            Ab::KUNKKA_RETURN,
            2,
        );
    }

    #[test]
    fn bar_swap_primal_beast_replaces_onslaught_during_windup_only() {
        let mut f = HeroTestFixture::new(HeroId::PRIMAL_BEAST, 1000);
        max_hero_skills(&mut f);
        let before = own_bar(&f, f.hero);
        cast_offset(&mut f, Ab::ONSLAUGHT, 1000, 0);
        f.step(15);
        assert_replaces_in_place(
            "primal_beast_windup",
            &before,
            &own_bar(&f, f.hero),
            enemy_bar(&f, f.hero).as_deref(),
            Ab::ONSLAUGHT,
            Ab::ONSLAUGHT_RELEASE,
            0,
        );
        cast_bar_ability(&mut f, Ab::ONSLAUGHT_RELEASE, Target::None);
        f.step(3);
        assert_eq!(
            own_bar(&f, f.hero),
            before,
            "Onslaught Release must leave the bar once the rush begins"
        );
    }

    #[test]
    fn bar_swap_tiny_replaces_tree_grab_with_toss_tree() {
        let mut f = HeroTestFixture::new(HeroId::TINY, 600);
        max_hero_skills(&mut f);
        let before = own_bar(&f, f.hero);
        let tree_pos = f.mid + Vec2::from_ints(0, 120);
        f.world.trees.plant(tree_pos, f.world.tick + 300);
        cast_bar_ability(&mut f, Ab::TINY_TREE_GRAB, Target::Pos(tree_pos));
        f.step(15);
        assert_replaces_in_place(
            "tiny",
            &before,
            &own_bar(&f, f.hero),
            enemy_bar(&f, f.hero).as_deref(),
            Ab::TINY_TREE_GRAB,
            Ab::TINY_TOSS_TREE,
            2,
        );
    }

    #[test]
    fn bar_swap_troll_warlord_keeps_both_whirling_axes_in_either_stance() {
        let mut f = HeroTestFixture::new(HeroId::TROLL_WARLORD, 400);
        max_hero_skills(&mut f);
        let expected = [
            Ab::SWITCH_STANCE,
            Ab::WHIRLING_AXES_RANGED,
            Ab::WHIRLING_AXES_MELEE,
            Ab::FERVOR,
            Ab::BERSERKERS_RAGE,
            Ab::BATTLE_TRANCE,
        ];
        assert_eq!(own_bar(&f, f.hero), expected, "ranged stance");
        cast_bar_ability(&mut f, Ab::SWITCH_STANCE, Target::None);
        f.step(10);
        assert_eq!(own_bar(&f, f.hero), expected, "melee stance");
    }

    #[test]
    fn bar_swap_tusk_replaces_snowball_with_launch() {
        let mut f = HeroTestFixture::new(HeroId::TUSK, 600);
        max_hero_skills(&mut f);
        let before = own_bar(&f, f.hero);
        cast_on_foe(&mut f, Ab::SNOWBALL);
        f.step(10);
        assert_replaces_in_place(
            "tusk",
            &before,
            &own_bar(&f, f.hero),
            enemy_bar(&f, f.hero).as_deref(),
            Ab::SNOWBALL,
            Ab::LAUNCH_SNOWBALL,
            1,
        );
    }

    #[test]
    fn bar_swap_lifestealer_isolates_consume_while_infested() {
        let mut f = HeroTestFixture::new(HeroId::LIFE_STEALER, 600);
        let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (120, 0));
        max_hero_skills(&mut f);
        let before = own_bar(&f, f.hero);
        assert_eq!(before, [Ab::RAGE, Ab::OPEN_WOUNDS, Ab::FEAST, Ab::INFEST]);
        cast_bar_ability(&mut f, Ab::INFEST, Target::Unit(wire_id(ally)));
        f.step(10);
        assert_eq!(
            own_bar(&f, f.hero),
            [Ab::CONSUME],
            "Lifestealer inside a host must show only Consume"
        );
        cast_bar_ability(&mut f, Ab::CONSUME, Target::None);
        f.step(10);
        assert_eq!(
            own_bar(&f, f.hero),
            before,
            "Lifestealer's normal bar must return after Consume"
        );
    }

    #[test]
    fn bar_swap_preserves_beside_always_but_off_and_table_invariants() {
        // KotL Spirit Form adds Solar Bind beside Spirit Form.
        {
            let mut f = HeroTestFixture::new(HeroId::KEEPER_OF_THE_LIGHT, 600);
            max_hero_skills(&mut f);
            let before = own_bar(&f, f.hero);
            assert!(!before.contains(&Ab::SOLAR_BIND));
            cast_bar_ability(&mut f, Ab::SPIRIT_FORM, Target::None);
            f.step(10);
            let during = own_bar(&f, f.hero);
            assert!(during.contains(&Ab::SPIRIT_FORM));
            assert!(during.contains(&Ab::SOLAR_BIND));
            assert_no_duplicate_buttons(&during, "kotl_spirit_form");
        }
        // Elder Titan Ancestral Spirit swaps to Return Spirit and adds Move Spirit beside.
        {
            let mut f = HeroTestFixture::new(HeroId::ELDER_TITAN, 600);
            max_hero_skills(&mut f);
            let before = own_bar(&f, f.hero);
            assert_eq!(before[1], Ab::ANCESTRAL_SPIRIT);
            assert!(!before.contains(&Ab::MOVE_SPIRIT));
            cast_offset(&mut f, Ab::ANCESTRAL_SPIRIT, 500, 0);
            f.step(20);
            let during = own_bar(&f, f.hero);
            assert_eq!(during[1], Ab::RETURN_SPIRIT);
            assert!(!during.contains(&Ab::ANCESTRAL_SPIRIT));
            assert!(during.contains(&Ab::MOVE_SPIRIT));
            assert_no_duplicate_buttons(&during, "elder_titan");
        }
        // Io Spirits adds Spirits In & Out beside Spirits.
        {
            let mut f = HeroTestFixture::new(HeroId::WISP, 600);
            max_hero_skills(&mut f);
            let before = own_bar(&f, f.hero);
            assert!(!before.contains(&Ab::WISP_SPIRITS_IN));
            assert!(!before.contains(&Ab::WISP_SPIRITS_OUT));
            cast_bar_ability(&mut f, Ab::WISP_SPIRITS, Target::None);
            f.step(10);
            let during = own_bar(&f, f.hero);
            assert!(during.contains(&Ab::WISP_SPIRITS));
            assert!(during.contains(&Ab::WISP_SPIRITS_IN));
            assert!(during.contains(&Ab::WISP_SPIRITS_OUT));
            assert_no_duplicate_buttons(&during, "wisp_spirits");
        }
        // Puck Ethereal Jaunt stays on bar (off -> on) and Windranger Focus Fire does not swap.
        {
            let mut f = HeroTestFixture::new(HeroId::PUCK, 600);
            max_hero_skills(&mut f);
            let before_view = shown(&f.world, Some(Team::Radiant), f.hero);
            let jaunt_before = before_view
                .abilities
                .iter()
                .find(|a| a.id == Ab::ETHEREAL_JAUNT)
                .expect("Ethereal Jaunt always on Puck's bar");
            assert_eq!(jaunt_before.enabled(), Some(false));
            cast_offset(&mut f, Ab::ILLUSORY_ORB, 600, 0);
            f.step(10);
            let after_view = shown(&f.world, Some(Team::Radiant), f.hero);
            let jaunt_after = after_view
                .abilities
                .iter()
                .find(|a| a.id == Ab::ETHEREAL_JAUNT)
                .expect("Ethereal Jaunt remains on bar");
            assert_eq!(jaunt_after.enabled(), Some(true));
        }
        {
            let mut f = HeroTestFixture::new(HeroId::WINDRUNNER, 400);
            max_hero_skills(&mut f);
            let before = own_bar(&f, f.hero);
            cast_on_foe(&mut f, Ab::FOCUSFIRE);
            f.step(10);
            assert_eq!(
                own_bar(&f, f.hero),
                before,
                "Windranger must not swap Focus Fire on cast"
            );
        }
        // Table lookup completeness.
        for row in BAR_SWAPS {
            assert_eq!(bar_swap_for_sub(row.sub), Some(row));
            if row.place == BarPlace::InsteadOf {
                assert_eq!(bar_swap_for_primary(row.primary), Some(row));
            }
        }
    }

    /// Per-slot `shown_at` admission tracking: after an in-place swap, a stale press on the
    /// swapped slot is refused with `EmptySlot` while a stale press on an unmoved neighbour button
    /// is accepted (and a fresh press on the swapped slot is accepted).
    #[test]
    fn in_place_swap_rejects_stale_press_on_swapped_slot_and_accepts_unmoved_neighbor() {
        #[derive(Clone, Copy)]
        enum SwapTarget {
            None,
            PosOffset(i32, i32),
            Ally,
        }
        let cases: &[(&str, HeroId, Ab, Ab, SwapTarget, Ab)] = &[
            (
                "io_tether_overcharge",
                HeroId::WISP,
                Ab::WISP_TETHER,
                Ab::WISP_TETHER_BREAK,
                SwapTarget::Ally,
                Ab::WISP_OVERCHARGE,
            ),
            (
                "kotl_illuminate_blinding_light",
                HeroId::KEEPER_OF_THE_LIGHT,
                Ab::ILLUMINATE,
                Ab::ILLUMINATE_END,
                SwapTarget::PosOffset(600, 0),
                Ab::BLINDING_LIGHT,
            ),
            (
                "monkey_king_mischief_boundless",
                HeroId::MONKEY_KING,
                Ab::MISCHIEF,
                Ab::UNTRANSFORM,
                SwapTarget::None,
                Ab::BOUNDLESS_STRIKE,
            ),
            (
                "naga_song_mirror_image",
                HeroId::NAGA_SIREN,
                Ab::SONG_OF_THE_SIREN,
                Ab::SONG_OF_THE_SIREN_CANCEL,
                SwapTarget::None,
                Ab::MIRROR_IMAGE,
            ),
            (
                "ringmaster_tame_impalement",
                HeroId::RINGMASTER,
                Ab::TAME_THE_BEASTS,
                Ab::TAME_THE_BEASTS_CRACK,
                SwapTarget::PosOffset(500, 0),
                Ab::IMPALEMENT_ARTS,
            ),
            (
                "alchemist_concoction_acid_spray",
                HeroId::ALCHEMIST,
                Ab::UNSTABLE_CONCOCTION,
                Ab::UNSTABLE_CONCOCTION_THROW,
                SwapTarget::None,
                Ab::ACID_SPRAY,
            ),
        ];

        for &(label, hero, opener, swapped_in, opener_target, neighbor) in cases {
            let mut f = HeroTestFixture::new(hero, 800);
            let ally = matches!(opener_target, SwapTarget::Ally)
                .then(|| f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (300, 0)));
            max_hero_skills(&mut f);
            f.step(1);

            let before_bar = own_bar(&f, f.hero);
            let swapped_slot = before_bar
                .iter()
                .position(|&id| id == opener)
                .unwrap_or_else(|| panic!("{label}: expected {opener:?} on bar {before_bar:?}"));
            let neighbor_slot = before_bar
                .iter()
                .position(|&id| id == neighbor)
                .unwrap_or_else(|| panic!("{label}: expected {neighbor:?} on bar {before_bar:?}"));
            assert_ne!(swapped_slot, neighbor_slot, "{label}: distinct slots");

            let target = match opener_target {
                SwapTarget::None => Target::None,
                SwapTarget::PosOffset(dx, dy) => Target::Pos(f.mid + Vec2::from_ints(dx, dy)),
                SwapTarget::Ally => Target::Unit(wire_id(ally.expect("ally"))),
            };
            let mut seen_before_swap = f.world.tick;
            cast_bar_ability(&mut f, opener, target);
            for _ in 0..45 {
                if own_bar(&f, f.hero).get(swapped_slot) == Some(&swapped_in) {
                    break;
                }
                seen_before_swap = f.world.tick;
                f.step(1);
            }
            let after_bar = own_bar(&f, f.hero);
            assert_eq!(
                after_bar.get(swapped_slot),
                Some(&swapped_in),
                "{label}: {swapped_in:?} did not replace {opener:?}: {after_bar:?}"
            );
            assert_eq!(
                after_bar.get(neighbor_slot),
                Some(&neighbor),
                "{label}: neighbor {neighbor:?} must stay in slot {neighbor_slot}: {after_bar:?}"
            );
            assert!(
                seen_before_swap < f.world.tick,
                "{label}: expected swap on a later tick than seen_before_swap"
            );

            let cast_cmd = |slot: usize| {
                Command::unit(
                    SlotId::of::<0>(),
                    None,
                    Order::Cast {
                        slot: AbilitySlot::new(slot as u8).expect("slot"),
                        target: Target::None,
                    },
                    QueueMode::Now,
                    1,
                )
            };

            // Stale press on the swapped slot is refused with EmptySlot.
            assert_eq!(
                f.world
                    .stamp_ability_order(&cast_cmd(swapped_slot), Some(seen_before_swap))
                    .err(),
                Some(RejectReason::EmptySlot),
                "{label}: stale press on swapped slot {swapped_slot} must be rejected"
            );
            // Stale press on the unmoved neighbour button is accepted.
            assert!(
                f.world
                    .stamp_ability_order(&cast_cmd(neighbor_slot), Some(seen_before_swap))
                    .is_ok(),
                "{label}: stale press on unmoved neighbor slot {neighbor_slot} must be accepted"
            );
            // Fresh press on the swapped slot is accepted.
            assert!(
                f.world
                    .stamp_ability_order(&cast_cmd(swapped_slot), Some(f.world.tick))
                    .is_ok(),
                "{label}: fresh press on swapped slot {swapped_slot} must be accepted"
            );
        }
    }

    /// Non-cast slot orders (`Learn`, `ToggleAuto`) target the slot's owning ability, so a stale
    /// press on the last pre-swap view is accepted across an in-place swap (while a stale `Cast`
    /// on that swapped slot is still refused), and a truly moved owning slot still refuses both.
    #[test]
    fn in_place_swap_accepts_stale_learn_and_toggle_auto_while_refusing_stale_cast_and_moved_slots()
    {
        #[derive(Clone, Copy)]
        enum SwapTarget {
            None,
            PosOffset(i32, i32),
            Ally,
        }
        let cases: &[(&str, HeroId, Ab, Ab, SwapTarget)] = &[
            (
                "io_tether",
                HeroId::WISP,
                Ab::WISP_TETHER,
                Ab::WISP_TETHER_BREAK,
                SwapTarget::Ally,
            ),
            (
                "kotl_illuminate",
                HeroId::KEEPER_OF_THE_LIGHT,
                Ab::ILLUMINATE,
                Ab::ILLUMINATE_END,
                SwapTarget::PosOffset(600, 0),
            ),
            (
                "alchemist_concoction",
                HeroId::ALCHEMIST,
                Ab::UNSTABLE_CONCOCTION,
                Ab::UNSTABLE_CONCOCTION_THROW,
                SwapTarget::None,
            ),
        ];

        for &(label, hero, opener, swapped_in, opener_target) in cases {
            let mut f = HeroTestFixture::new(hero, 800);
            let ally = matches!(opener_target, SwapTarget::Ally)
                .then(|| f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (300, 0)));
            let slots: Vec<Ab> = f
                .world
                .abilities
                .get(f.hero)
                .expect("book")
                .slots
                .iter()
                .map(|held| held.id)
                .collect();
            let opener_book = slots
                .iter()
                .position(|&id| id == opener)
                .expect("opener in book");
            let sub_book = slots
                .iter()
                .position(|&id| id == swapped_in)
                .expect("sub in book");
            let mut ranks = vec![0u8; slots.len()];
            ranks[opener_book] = 1;
            ranks[sub_book] = 1;
            f.set_level_and_skills(f.hero, 6, ranks);
            f.step(1);

            let before_bar = own_bar(&f, f.hero);
            let swapped_slot = before_bar
                .iter()
                .position(|&id| id == opener)
                .unwrap_or_else(|| panic!("{label}: expected {opener:?} on bar {before_bar:?}"));
            let target = match opener_target {
                SwapTarget::None => Target::None,
                SwapTarget::PosOffset(dx, dy) => Target::Pos(f.mid + Vec2::from_ints(dx, dy)),
                SwapTarget::Ally => Target::Unit(wire_id(ally.expect("ally"))),
            };

            let mut seen_before_swap = f.world.tick;
            cast_bar_ability(&mut f, opener, target);
            for _ in 0..45 {
                if own_bar(&f, f.hero).get(swapped_slot) == Some(&swapped_in) {
                    break;
                }
                seen_before_swap = f.world.tick;
                f.step(1);
            }
            assert_eq!(
                own_bar(&f, f.hero).get(swapped_slot),
                Some(&swapped_in),
                "{label}: {swapped_in:?} did not replace {opener:?}"
            );
            assert!(
                seen_before_swap < f.world.tick,
                "{label}: swap on later tick"
            );

            let hud_slot = AbilitySlot::new(swapped_slot as u8).expect("slot");
            let cast_cmd = Command::unit(
                SlotId::of::<0>(),
                None,
                Order::Cast {
                    slot: hud_slot,
                    target: Target::None,
                },
                QueueMode::Now,
                1,
            );
            let learn_cmd = Command::unit(
                SlotId::of::<0>(),
                None,
                Order::Learn { slot: hud_slot },
                QueueMode::Now,
                2,
            );
            let toggle_cmd = Command::unit(
                SlotId::of::<0>(),
                None,
                Order::ToggleAuto { slot: hud_slot },
                QueueMode::Now,
                3,
            );

            // Stale Cast on the swapped button is still refused.
            assert_eq!(
                f.world
                    .stamp_ability_order(&cast_cmd, Some(seen_before_swap))
                    .err(),
                Some(RejectReason::EmptySlot),
                "{label}: stale Cast on swapped slot must be refused"
            );
            // Stale Learn and ToggleAuto target the owning ability and are accepted.
            assert!(
                f.world
                    .stamp_ability_order(&learn_cmd, Some(seen_before_swap))
                    .is_ok(),
                "{label}: stale Learn on in-place swapped slot must be accepted"
            );
            assert!(
                f.world
                    .stamp_ability_order(&toggle_cmd, Some(seen_before_swap))
                    .is_ok(),
                "{label}: stale ToggleAuto on in-place swapped slot must be accepted"
            );
            // Executing the Learn order resolves to and ranks up the owning ability.
            let mapped = f
                .world
                .resolve_order_slots(SlotId::of::<0>(), None, learn_cmd.order.clone())
                .expect("resolve Learn slot");
            assert_eq!(
                mapped,
                crate::game::WorldOrder::Unit(crate::game::ResolvedOrder::Learn {
                    slot: crate::game::BookSlot::new(opener_book as u8),
                }),
                "{label}: Learn must resolve to the owning ability"
            );
            f.order(0, Order::Learn { slot: hud_slot });
            f.step(1);
            assert_eq!(
                f.world.abilities.get(f.hero).expect("book").slots[opener_book].level,
                2,
                "{label}: Learn while swapped must rank up the owning ability"
            );
        }

        // Truly moved owning slot: Lifestealer Infest isolates slot 0 from Rage to Infest/Consume,
        // so stale Learn, ToggleAuto, and Cast on slot 0 must all be refused.
        {
            let mut f = HeroTestFixture::new(HeroId::LIFE_STEALER, 600);
            let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (120, 0));
            max_hero_skills(&mut f);
            f.step(1);
            assert_eq!(own_bar(&f, f.hero)[0], Ab::RAGE);
            let mut seen_before_move = f.world.tick;
            cast_bar_ability(&mut f, Ab::INFEST, Target::Unit(wire_id(ally)));
            for _ in 0..45 {
                if own_bar(&f, f.hero) == [Ab::CONSUME] {
                    break;
                }
                seen_before_move = f.world.tick;
                f.step(1);
            }
            assert_eq!(own_bar(&f, f.hero), [Ab::CONSUME]);
            assert!(seen_before_move < f.world.tick);

            let slot0 = AbilitySlot::new(0).expect("slot 0");
            for (kind, order) in [
                (
                    "Cast",
                    Order::Cast {
                        slot: slot0,
                        target: Target::None,
                    },
                ),
                ("Learn", Order::Learn { slot: slot0 }),
                ("ToggleAuto", Order::ToggleAuto { slot: slot0 }),
            ] {
                let cmd = Command::unit(SlotId::of::<0>(), None, order, QueueMode::Now, 1);
                assert_eq!(
                    f.world
                        .stamp_ability_order(&cmd, Some(seen_before_move))
                        .err(),
                    Some(RejectReason::EmptySlot),
                    "Lifestealer Infest truly moved slot 0: stale {kind} must be refused"
                );
            }
        }
    }
}
