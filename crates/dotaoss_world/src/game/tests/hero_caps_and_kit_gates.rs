//! Internal white-box kit-gate, summon-capacity, and cleanup tests for heroes.

/// Internal engine unit test for Brewmaster (`KEPT_INTERNAL`: white-box kit-gate and carrier-index
/// idle check). Behavioral tests live in `crates/dotaoss_scenarios/tests/heroes_a_d/brewmaster.rs`.
mod brewmaster {
    use dotaoss_proto::{HeroId, Target};

    use crate::game::{Entity, HeroBodyRole};

    use super::super::support::HeroTestFixture;

    const THUNDER_CLAP: u8 = 0;
    const CINDER_BREW: u8 = 1;
    const PRIMAL_SPLIT: u8 = 4;

    fn brewmaster(enemy_offset: i32, level: u8, skills: [u8; 5]) -> HeroTestFixture {
        let mut f = HeroTestFixture::new(HeroId::BREWMASTER, enemy_offset);
        f.set_level_and_skills(f.hero, level, skills);
        f
    }

    fn cast_hero(f: &mut HeroTestFixture, slot: u8, target: Target) -> bool {
        let went = f
            .world
            .begin_ability(f.hero, crate::game::BookSlot::new(slot), target);
        f.step(1);
        went
    }

    fn split(f: &mut HeroTestFixture) -> [Entity; 3] {
        assert!(cast_hero(f, PRIMAL_SPLIT, Target::None));
        f.step(20);
        let brewlings: Vec<(u8, Entity)> = f
            .world
            .hero_body_role
            .iter()
            .filter_map(|(unit, role)| match *role {
                HeroBodyRole::PrimalSplitSpirit { main, priority, .. } if main == f.hero => {
                    Some((priority, unit))
                }
                _ => None,
            })
            .collect();
        assert_eq!(brewlings.len(), 3, "three Brewlings and no Void");
        std::array::from_fn(|at| {
            brewlings
                .iter()
                .find(|(priority, _)| usize::from(*priority) == at)
                .expect("one Brewling a priority")
                .1
        })
    }

    #[test]
    fn brewmaster_kit_gates_hold_and_the_state_returns_to_idle() {
        crate::game::kit_ticks::with_kit_gate_checks(|| {
            let mut f = brewmaster(400, 18, [4, 4, 0, 1, 3]);
            let at = Target::Pos(f.pos(f.foe));
            assert!(cast_hero(&mut f, CINDER_BREW, at));
            assert!(cast_hero(&mut f, THUNDER_CLAP, Target::None));
            split(&mut f);
            f.step(25 * 30);
            assert!(!f.world.is_out_of_world(f.hero));
            f.world.assert_carrier_index();
            assert!(f.world.specialist.is_idle());
            assert!(f.world.brewmaster.barrels.is_empty() && f.world.brewmaster.splits.is_empty());
        });
    }
}

/// Internal engine unit tests for Chen (`KEPT_INTERNAL`: white-box kit-gate/carrier-index check
/// and static `LANE_ZEALOTS` uniqueness table invariant). Behavioral tests live in
/// `crates/dotaoss_scenarios/tests/heroes_a_d/chen.rs`.
mod chen {
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::{Fixed, HeroId, Target, Team, Vec2};

    use crate::game::{Entity, wire_id};

    use super::super::support::HeroTestFixture;

    const PENITENCE: u8 = 0;
    const HOLY_PERSUASION: u8 = 1;
    const HAND_OF_GOD: u8 = 4;

    fn chen(enemy_offset: i32, level: u8, skills: [u8; 5]) -> HeroTestFixture {
        let mut f = HeroTestFixture::new(HeroId::CHEN, enemy_offset);
        f.set_level_and_skills(f.hero, level, skills);
        f
    }

    fn neutral(f: &mut HeroTestFixture, kind: NeutralKind, x: i32) -> Entity {
        let unit = f
            .world
            .spawn_neutral(kind, f.mid + Vec2::from_ints(x, 0), 0, 0);
        f.world.settle();
        unit
    }

    fn cast(f: &mut HeroTestFixture, slot: u8, target: Target) -> bool {
        let went = f
            .world
            .begin_ability(f.hero, crate::game::BookSlot::new(slot), target);
        f.step(20);
        went
    }

    fn persuade(f: &mut HeroTestFixture, creep: Entity) -> bool {
        f.world.mana.get_mut(f.hero).unwrap().mana = Fixed::from_int(1000);
        let book = f.world.abilities.get_mut(f.hero).unwrap();
        book.slots[usize::from(HOLY_PERSUASION)].cooldown = 0;
        cast(f, HOLY_PERSUASION, Target::Unit(wire_id(creep)))
            && f.world.team.get(creep) == Some(&Team::Radiant)
    }

    #[test]
    fn chen_kit_gates_hold_and_the_state_returns_to_idle() {
        crate::game::kit_ticks::with_kit_gate_checks(|| {
            let mut f = chen(700, 12, [4, 4, 4, 1, 3]);
            let kobold = neutral(&mut f, NeutralKind::Kobold, 200);
            assert!(persuade(&mut f, kobold));
            let foe = Target::Unit(wire_id(f.foe));
            assert!(cast(&mut f, PENITENCE, foe));
            assert!(cast(&mut f, HAND_OF_GOD, Target::None));
            f.world.kill_by_hp_removal(f.foe, kobold);
            f.step(12 * 30);
            assert!(f.world.chen.is_idle());
            f.world.assert_carrier_index();
        });
    }

    #[test]
    fn every_lane_zealot_is_named_by_its_own_kind_and_tier() {
        let lanes = crate::game::LANE_ZEALOTS;
        for (at, lane) in lanes.iter().enumerate() {
            assert!(dotaoss_core::kind_def(lane.kind).lane_creep);
            for other in &lanes[..at] {
                assert_ne!((lane.kind, lane.tier), (other.kind, other.tier));
            }
        }
    }
}

/// Internal engine unit tests for Clinkz (`KEPT_INTERNAL`: white-box DoS capacity bounds
/// `MAX_BARRAGE_WAVES` and `MAX_BURNING_ARMIES`). Behavioral tests live in
/// `crates/dotaoss_scenarios/tests/heroes_a_d/clinkz.rs`.
mod clinkz {
    use dotaoss_proto::{HeroId, Target};

    use super::super::support::{HeroTestFixture, grant_scepter, grant_shard};

    #[test]
    fn burning_barrage_drops_new_waves_at_capacity() {
        use crate::game::MAX_BARRAGE_WAVES;

        let mut f = HeroTestFixture::new(HeroId::CLINKZ, 400);
        f.world.wtf = true;
        grant_shard(&mut f.world, f.hero);
        let target = Target::Pos(f.pos(f.foe));
        for _ in 0..=MAX_BARRAGE_WAVES {
            assert!(
                f.world
                    .cast_burning_barrage(crate::game::CastCx::at_level(
                        f.hero,
                        dotaoss_proto::AbilityId::BURNING_BARRAGE,
                        0,
                        target
                    ))
                    .is_some()
            );
            assert!(f.world.burning_barrage_holds(f.hero, target));
        }
        assert_eq!(f.world.clinkz.waves.len(), MAX_BARRAGE_WAVES);
    }

    #[test]
    fn burning_army_refuses_new_spawn_sequences_at_capacity() {
        use crate::game::MAX_BURNING_ARMIES;

        let mut f = HeroTestFixture::new(HeroId::CLINKZ, 400);
        f.world.wtf = true;
        grant_scepter(&mut f.world, f.hero);
        let target = Target::Pos(f.pos(f.foe));
        for _ in 0..MAX_BURNING_ARMIES {
            assert!(
                f.world
                    .cast_burning_army(crate::game::CastCx::at_level(
                        f.hero,
                        dotaoss_proto::AbilityId::BURNING_ARMY,
                        0,
                        target
                    ))
                    .is_some()
            );
        }
        assert!(
            f.world
                .cast_burning_army(crate::game::CastCx::at_level(
                    f.hero,
                    dotaoss_proto::AbilityId::BURNING_ARMY,
                    0,
                    target
                ))
                .is_none()
        );
        assert_eq!(f.world.clinkz.armies.len(), MAX_BURNING_ARMIES);
    }
}

/// Internal global summon-cap eviction test for Enchantress (`KEPT_INTERNAL`).
/// All behavioral Enchantress tests live in `crates/dotaoss_scenarios/tests/heroes_d_k/enchantress.rs`.
mod enchantress {
    use dotaoss_proto::{AbilityId as Ab, HeroId, Target, Team, Vec2};

    use super::super::support::{HeroTestFixture, spawn_creep};
    use crate::game::{UnitOrder, wire_id};

    fn set_ench_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
        let skills: Vec<u8> = f
            .world
            .abilities
            .get(f.hero)
            .map(|book| {
                book.slots
                    .iter()
                    .map(|slot| match slot.id {
                        Ab::IMPETUS => q,
                        Ab::ENCHANT => w,
                        Ab::NATURES_ATTENDANTS => e,
                        Ab::UNTOUCHABLE => r,
                        _ => slot.level,
                    })
                    .collect()
            })
            .unwrap_or_default();
        f.set_level_and_skills(f.hero, hero_level, &skills);
    }

    #[test]
    fn enchant_at_global_summon_cap_evicts_oldest_same_team_summon() {
        let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 600);
        set_ench_skills(&mut f, 7, 0, 4, 0, 0);
        f.world.set_order(f.foe, UnitOrder::Stand);

        let ally = spawn_creep(&mut f.world, Team::Radiant, f.mid);
        let neutral_owner = spawn_creep(&mut f.world, Team::Neutral, f.mid);
        let mut spawn = |owner, count| {
            (0..count)
                .map(|i| {
                    f.world.spawn_timed_summon(
                        owner,
                        Ab::MASS_SERPENT_WARD,
                        &dotaoss_core::MELEE_CREEP,
                        f.mid - Vec2::from_ints(600 + (i % 16) * 20, (i / 16) * 20),
                        1_200,
                        Some(2),
                        0,
                    )
                })
                .collect::<Vec<_>>()
        };
        let dire = spawn(f.foe, 60);
        let radiant = spawn(ally, 60);
        let neutrals = spawn(neutral_owner, 8);
        let cap = crate::game::MAX_TIMED_SUMMONS;
        assert_eq!(f.world.timed_summons.len(), cap);
        assert_eq!(
            f.world
                .timed_summons
                .0
                .iter()
                .map(|s| s.entity)
                .collect::<Vec<_>>(),
            [&dire[..], &radiant, &neutrals].concat(),
            "the global FIFO starts with Dire, and each side is at its cap"
        );

        let neutral = f.world.spawn_neutral(
            dotaoss_core::NeutralKind::Kobold,
            f.mid + Vec2::from_ints(250, 0),
            1,
            0,
        );
        f.world.settle();
        assert!(
            f.world
                .cast_enchant(crate::game::CastCx::at_level(
                    f.hero,
                    dotaoss_proto::AbilityId::ENCHANT,
                    3,
                    Target::Unit(wire_id(neutral))
                ))
                .is_some()
        );
        assert!(!f.world.entities.contains(radiant[0]));
        assert!(
            dire.iter()
                .chain(&radiant[1..])
                .chain(&neutrals)
                .all(|&summon| f.world.alive(summon))
        );
        assert_eq!(f.world.timed_summons.len(), cap);
        assert_eq!(f.world.team.get(neutral), Some(&Team::Radiant));
    }
}

/// Lone Druid (`npc_dota_hero_lone_druid`) internal invariants.
///
/// Gameplay tests live in `crates/dotaoss_scenarios/tests/heroes_k_o/lone_druid.rs`.
mod lone_druid {
    use dotaoss_core::ModifierKind;
    use dotaoss_proto::HeroId;

    use crate::game::Modifier;

    use super::super::support::{HeroTestFixture, full_mana};

    fn druid(enemy_offset: i32) -> HeroTestFixture {
        let mut fx = HeroTestFixture::new(HeroId::LONE_DRUID, enemy_offset);
        fx.set_level_and_skills(fx.hero, 1, [0, 0, 0, 1, 0]);
        fx.world.put_modifier(
            fx.foe,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(100_000)),
        );
        fx.world.refresh_stats();
        fx
    }

    #[test]
    fn summoning_a_bear_without_a_seated_druid_fails_and_leaves_no_bear_behind() {
        let mut fx = druid(2000);
        let bodies = fx.world.entities.len();
        fx.world.seats[0].unit = None;
        full_mana(&mut fx.world, fx.hero);
        assert!(
            fx.world
                .cast_spirit_bear(crate::game::CastCx::at_level(
                    fx.hero,
                    dotaoss_proto::AbilityId::SPIRIT_BEAR,
                    0,
                    dotaoss_proto::Target::None
                ))
                .is_none()
        );
        assert_eq!(fx.world.entities.len(), bodies);
        assert!(fx.world.lone_druid.bears.is_empty());
    }
}

/// Lycan (`npc_dota_hero_lycan`) internal invariants.
///
/// Gameplay tests live in `crates/dotaoss_scenarios/tests/heroes_k_o/lycan.rs`.
mod lycan {
    use dotaoss_proto::{AbilityId, HeroId};

    use crate::game::MAX_LYCAN_WOLVES_PER_OWNER;

    use super::super::support::HeroTestFixture;

    #[test]
    fn lycan_timed_wolf_cap_evicts_oldest_independently_of_replacement() {
        let mut fx = HeroTestFixture::new(HeroId::LYCAN, 500);
        let mut wolves = Vec::new();
        for _ in 0..=MAX_LYCAN_WOLVES_PER_OWNER {
            wolves.push(fx.world.spawn_timed_summon(
                fx.hero,
                AbilityId::SUMMON_WOLVES,
                &dotaoss_core::heroes::LYCAN_WOLF_UNITS[0],
                fx.mid,
                1500,
                None,
                MAX_LYCAN_WOLVES_PER_OWNER,
            ));
        }
        assert!(!fx.world.entities.contains(wolves[0]));
        assert!(
            wolves[1..]
                .iter()
                .all(|&wolf| fx.world.entities.contains(wolf))
        );
        assert!(fx.world.despawn(fx.hero));
        assert!(wolves.iter().all(|&wolf| !fx.world.entities.contains(wolf)));
    }
}

/// Meepo (`npc_dota_hero_meepo`) internal kit-gate and protocol invariants.
///
/// Gameplay tests live in `crates/dotaoss_scenarios/tests/heroes_k_o/meepo.rs`.
mod meepo {
    use dotaoss_proto::{HeroId, Target};

    use crate::game::{Entity, HeroBodyRole, World, wire_id};

    use super::super::support::HeroTestFixture;

    const EARTHBIND: u8 = 0;

    fn meepo(enemy_offset: i32, level: u8, ranks: [u8; 3], clones: u8) -> HeroTestFixture {
        let mut f = HeroTestFixture::new(HeroId::MEEPO, enemy_offset);
        f.set_level_and_skills(
            f.hero,
            level,
            [ranks[0], ranks[1], ranks[2], 0, 1, clones, 1],
        );
        f.step(1);
        f
    }

    fn clones(world: &World, main: Entity) -> Vec<Entity> {
        let mut found: Vec<(u8, Entity)> = world
            .hero_body_role
            .iter()
            .filter_map(|(unit, role)| match *role {
                HeroBodyRole::MeepoClone {
                    main: of,
                    clone_index,
                } if of == main => Some((clone_index, unit)),
                _ => None,
            })
            .collect();
        found.sort_unstable();
        found.into_iter().map(|(_, unit)| unit).collect()
    }

    fn cast(f: &mut HeroTestFixture, unit: Entity, slot: u8, target: Target) -> bool {
        let went = f
            .world
            .begin_ability(unit, crate::game::BookSlot::new(slot), target);
        f.step(1);
        went
    }

    #[test]
    fn meepo_kit_gates_hold_and_the_state_returns_to_idle() {
        crate::game::kit_ticks::with_kit_gate_checks(|| {
            let mut f = meepo(500, 20, [4, 4, 4], 3);
            let hero = f.hero;
            let net = Target::Pos(f.pos(f.foe));
            assert!(cast(&mut f, hero, EARTHBIND, net));
            f.step(60);
            let foe = f.foe;
            f.world.kill_by_hp_removal(foe, clones(&f.world, hero)[0]);
            f.step(30);
            assert!(f.world.meepo.is_idle());
            f.world.assert_carrier_index();
        });
    }

    fn meepo_seat_session(
        strip_clone_books: bool,
    ) -> Result<
        dotaoss_client_sdk::ClientSession,
        dotaoss_client_sdk::IngestError<core::convert::Infallible>,
    > {
        use dotaoss_client_sdk::{ClientSession, MatchStatic, SessionOptions};
        use dotaoss_proto::{Cheat, OutgoingOrder, ServerMsg, SlotId};
        let mut config = super::super::local::mid_config();
        config.picks[0].hero = HeroId::MEEPO;
        config.cheats = true;
        let (mut local, _) =
            crate::local::LocalMatch::new_with(&crate::KITS, &config, &[]).expect("local match");
        let cheats = [
            Cheat::StartGame,
            Cheat::Levels { count: 25 },
            Cheat::MaxAbilities,
        ];
        let orders: Vec<_> = cheats
            .into_iter()
            .enumerate()
            .map(|(at, cheat)| {
                OutgoingOrder::cheat(
                    at as u32 + 1,
                    None,
                    cheat,
                    dotaoss_proto::Tick::new(local.tick()),
                )
            })
            .collect();
        local.step(&[&orders, &[]]).expect("setup");
        let main = local.hero_of(0).expect("Meepo");
        assert_eq!(clones(local.world(), main).len(), 4, "a clone a rank");
        let statics = MatchStatic::new(&config.info()).expect("statics");
        let mut session =
            ClientSession::seat(statics, SlotId::of::<0>(), None, SessionOptions::default())
                .expect("seat");
        for mut message in local.restate().remove(0) {
            if strip_clone_books && let ServerMsg::Tick(record) = &mut message {
                for unit in &mut record.view.units {
                    if unit.hero == Some(HeroId::MEEPO) && unit.id != wire_id(main) {
                        unit.abilities.clear();
                    }
                }
            }
            session.ingest(message, &mut ())?;
        }
        Ok(session)
    }

    #[test]
    fn a_second_own_meepo_without_the_clone_kit_is_still_refused() {
        let refused = meepo_seat_session(true).expect_err("an untagged extra hero");
        assert!(
            matches!(
                refused,
                dotaoss_client_sdk::IngestError::Session(
                    dotaoss_client_sdk::SessionError::AmbiguousOwnHero { .. }
                )
            ),
            "{refused:?}"
        );
    }
}

/// Internal despawn teardown and whip math unit tests for Ringmaster.
/// Behavioral hero tests live in `crates/dotaoss_scenarios/tests/heroes_o_s/ringmaster.rs`.
mod ringmaster {
    use dotaoss_proto::{Cheat, HeroId, SlotId, Target, Team};

    use super::super::support::HeroTestFixture;
    use crate::game::wire_id;

    const ESCAPE_ACT: u8 = 1;

    #[test]
    fn escape_box_recipient_is_released_when_caster_resets_or_despawns() {
        for despawn in [false, true] {
            let mut fx = HeroTestFixture::new(HeroId::RINGMASTER, 350);
            let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (140, 0));
            fx.world.cheats = true;
            fx.set_level_and_skills(fx.hero, 25, [0, 4, 0, 0, 0, 0]);
            fx.cast(0, ESCAPE_ACT, Target::Unit(wire_id(ally)));
            fx.step(15);
            assert!(fx.world.is_escape_boxed(ally));
            if despawn {
                assert!(fx.world.despawn(fx.hero));
            } else {
                fx.world.cheat(
                    SlotId::of::<0>(),
                    Some(fx.hero),
                    Cheat::ResetHero,
                    &mut Vec::new(),
                );
            }
            assert!(!fx.world.is_escape_boxed(ally));
        }
    }

    #[test]
    fn tame_the_beasts_damage_reaches_four_times_its_minimum_at_full_channel() {
        use crate::game::systems::ringmaster::whip_damage;
        assert_eq!(whip_damage(125, 0), 125);
        assert_eq!(whip_damage(125, 500), 250);
        assert_eq!(whip_damage(125, 1000), 500);
        // The L20 talent adds 75 to the minimum.
        assert_eq!(whip_damage(200, 1000), 800);
        assert_eq!(whip_damage(200, 500), 400);
    }
}
