//! Meepo (`npc_dota_hero_meepo`) Dota 7.42a end-to-end tests, cross-checked against the build
//! 6997 clone inventory, linked death and experience controls.

use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, EntityId, Fixed, HeroId, Target, Team, Vec2,
};

use crate::game::{Entity, Event, HeroBodyRole, Modifier, World, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item_key, grant_scepter, grant_shard, spawn_creep, stats_of,
};

const EARTHBIND: u8 = 0;
const POOF: u8 = 1;
const PETRIFY: u8 = 3;
const FLING: u8 = 6;

/// Meepo at the arena's centre at `level`, Divided We Stand at `clones`.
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
    let went = f.world.begin_ability(unit, AbilitySlot(slot), target);
    f.step(1);
    went
}

fn deaths(events: &[Event]) -> Vec<EntityId> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Fact {
                kind: bota_proto::EventKind::Died { unit, .. },
                ..
            } => Some(*unit),
            _ => None,
        })
        .collect()
}

#[test]
fn meepo_kit_follows_the_6997_slots_and_draft_pool() {
    let f = HeroTestFixture::new(HeroId::MEEPO, 400);
    let ids: Vec<AbilityId> = f.world.abilities.get(f.hero).unwrap().slots[..7]
        .iter()
        .map(|held| held.id)
        .collect();
    assert_eq!(
        ids,
        [
            AbilityId::EARTHBIND,
            AbilityId::POOF,
            AbilityId::RANSACK,
            AbilityId::MEEPO_PETRIFY,
            AbilityId::GEOMANCY,
            AbilityId::DIVIDED_WE_STAND,
            AbilityId::FLING_RELEASE
        ]
    );
    let pool = bota_core::draftable_kit(HeroId::MEEPO).expect("a draft pool");
    assert_eq!(
        pool.basics,
        [AbilityId::EARTHBIND, AbilityId::POOF, AbilityId::RANSACK]
    );
    assert_eq!(pool.ultimate, AbilityId::DIVIDED_WE_STAND);
    assert!(bota_core::is_hero_innate(AbilityId::GEOMANCY));
}

#[test]
fn earthbind_roots_where_it_lands() {
    let mut f = meepo(600, 7, [4, 0, 0], 0);
    let hero = f.hero;
    let net = Target::Pos(f.pos(f.foe));
    assert!(cast(&mut f, hero, EARTHBIND, net));
    assert!(
        !f.has_effect(f.foe, EffectId::EARTHBIND),
        "the net still flies"
    );
    f.step(15);
    assert!(f.has_effect(f.foe, EffectId::EARTHBIND));
    assert!(f.world.rooted(f.foe));
    f.step(2 * 30);
    assert!(!f.has_effect(f.foe, EffectId::EARTHBIND));
}

#[test]
fn earthbind_breaks_a_teleport_it_catches() {
    let (mut world, hero) = super::support::a_hero_with_a_scroll();
    let to = super::support::beside_own_tower(&world);
    let read = bota_proto::Order::Use {
        slot: bota_proto::ItemSlot::TOWN_PORTAL,
        target: Target::Pos(to),
    };
    super::support::advance_validated(&mut world, None, read);
    for _ in 0..60 {
        if world.is_channelling(hero) {
            break;
        }
        world.step();
    }
    assert!(world.is_channelling(hero), "the scroll is being read");
    let at = world.pos(hero).expect("on the map");
    let side = world.team.get(hero).expect("a side").enemy();
    let meepo = world.spawn_hero(
        side,
        at + Vec2::from_ints(300, 0),
        bota_proto::SlotId(9),
        HeroId::MEEPO,
    );
    world.abilities.get_mut(meepo).unwrap().slots[usize::from(EARTHBIND)].level = 1;
    world.settle();
    assert!(world.cast_earthbind(meepo, 0, Target::Pos(at)));
    for _ in 0..15 {
        world.step();
    }
    assert!(world.rooted(hero));
    assert!(!world.is_channelling(hero), "the net breaks the teleport");
}

#[test]
fn poof_burns_where_meepo_leaves_and_where_it_lands_across_the_map() {
    let mut f = meepo(200, 10, [0, 4, 0], 1);
    let [clone] = clones(&f.world, f.hero)[..] else {
        panic!("one clone at level one");
    };
    let far = f.mid + Vec2::from_ints(-6000, 0);
    f.world.transform.get_mut(clone).unwrap().pos = far;
    let other = spawn_creep(&mut f.world, Team::Dire, far + Vec2::from_ints(150, 0));
    f.world.settle();
    let (here, there) = (f.hp(f.foe), f.hp(other));
    let hero = f.hero;
    assert!(cast(&mut f, hero, POOF, Target::Unit(wire_id(clone))));
    f.step(1);
    assert!(f.pos(f.hero).within(far, Fixed::from_int(300)));
    assert!(f.hp(f.foe) < here, "departure damage");
    assert!(f.hp(other) < there, "arrival damage");
}

#[test]
fn ransack_steals_from_the_target_and_heals_every_meepo() {
    let mut f = meepo(150, 10, [0, 0, 4], 2);
    let bodies = f.world.meepo_bodies(f.hero);
    assert_eq!(bodies.len(), 3);
    for &body in &bodies {
        f.world.health.get_mut(body).unwrap().hp = Fixed::from_int(100);
    }
    let hp = f.hp(f.foe);
    let clone = bodies[1];
    f.world.on_attack_landed_meepo(clone, f.foe);
    f.step(1);
    assert!(f.hp(f.foe) <= hp - Fixed::from_int(16));
    for &body in &bodies {
        assert!(f.hp(body) >= Fixed::from_int(116), "every Meepo heals");
    }
}

#[test]
fn three_clones_mirror_the_b17_items_and_share_dagons_cooldown() {
    let mut f = meepo(400, 20, [0, 0, 0], 3);
    give_item_key(&mut f.world, f.hero, 0, "item_phase_boots");
    let dagon = give_item_key(&mut f.world, f.hero, 1, "item_dagon");
    give_item_key(&mut f.world, f.hero, 2, "item_hand_of_midas");
    give_item_key(&mut f.world, f.hero, 6, "item_energy_booster");
    let worth = f.world.owned_net_worth(&f.world.seats[0]);
    f.step(2);
    let bodies = clones(&f.world, f.hero);
    assert_eq!(bodies.len(), 3);
    assert_eq!(
        f.world.owned_net_worth(&f.world.seats[0]),
        worth,
        "no double count"
    );
    let main_bag = f.world.inventory.get(f.hero).unwrap().clone();
    for &clone in &bodies {
        let bag = f.world.inventory.get(clone).unwrap();
        for slot in [0, 1, 2, 6] {
            assert_eq!(
                bag.slots[slot].map(|s| s.id),
                main_bag.slots[slot].map(|s| s.id)
            );
        }
        assert!(
            bag.town_portal.flatten().is_some(),
            "its own scroll at slot 15"
        );
    }
    let foe = Target::Unit(wire_id(f.foe));
    assert!(f.world.begin_item(bodies[0], 1, foe));
    let cooldown = |world: &World, unit| {
        world.inventory.get(unit).unwrap().slots[1]
            .unwrap()
            .cooldown
    };
    let expected = f.world.item_cooldown(bodies[0], dagon);
    assert!(expected > 0);
    assert_eq!(cooldown(&f.world, f.hero), expected);
    for &body in &bodies {
        assert_eq!(cooldown(&f.world, body), expected);
        assert!(!f.world.begin_item(body, 1, foe));
    }
    let ground = f.world.lay_loot(main_bag.slots[0].unwrap(), f.mid);
    assert!(
        !f.world.take_item(bodies[0], wire_id(ground)),
        "clones pick nothing up"
    );
}

#[test]
fn killing_any_meepo_kills_all_four_for_one_kill_and_one_bounty() {
    let control = {
        let mut f = meepo(300, 20, [0, 0, 0], 3);
        let foe = f.foe;
        for clone in clones(&f.world, f.hero) {
            f.world.despawn(clone);
        }
        f.world.kill_by_hp_removal(foe, f.hero);
        (f.world.seats[1].gold, f.world.seats[1].xp)
    };
    for victim in 0..4 {
        let mut f = meepo(300, 20, [0, 0, 0], 3);
        let bodies = f.world.meepo_bodies(f.hero);
        assert_eq!(bodies.len(), 4);
        let foe = f.foe;
        f.world.kill_by_hp_removal(foe, bodies[victim]);
        assert_eq!(deaths(&f.world.events), [wire_id(f.hero)], "{victim}");
        assert!(!f.world.alive(f.hero));
        assert!(
            bodies[1..]
                .iter()
                .all(|&clone| !f.world.entities.contains(clone))
        );
        assert_eq!(f.world.seats[0].deaths, 1);
        assert_eq!(f.world.seats[1].kills, 1);
        assert_eq!((f.world.seats[1].gold, f.world.seats[1].xp), control);
    }
}

#[test]
fn an_aegis_brings_the_main_back_and_its_clones_with_it() {
    let mut f = meepo(300, 20, [0, 0, 0], 3);
    give_item_key(&mut f.world, f.hero, 0, "item_aegis");
    let foe = f.foe;
    let clone = clones(&f.world, f.hero)[2];
    f.world.kill_by_hp_removal(foe, clone);
    assert!(f.world.seats[0].reincarnating_at.is_some());
    assert_eq!(f.world.seats[0].deaths, 0);
    assert_eq!(f.world.seats[1].kills, 0);
    f.world.seats[0].respawn_left = 1;
    f.world.tick_respawns();
    f.step(2);
    assert!(f.world.alive(f.hero));
    assert_eq!(clones(&f.world, f.hero).len(), 3);
}

#[test]
fn a_kill_beside_a_lone_clone_pays_the_seat_its_experience() {
    let mut f = meepo(4000, 10, [0, 0, 0], 1);
    let clone = clones(&f.world, f.hero)[0];
    let near = f.mid + Vec2::from_ints(-3000, 0);
    f.world.transform.get_mut(clone).unwrap().pos = near;
    let ally = spawn_creep(&mut f.world, Team::Radiant, near);
    let enemy = spawn_creep(&mut f.world, Team::Dire, near);
    f.world.settle();
    let xp = f.world.bounty.get(enemy).unwrap().xp;
    let before = f.world.seats[0].xp;
    f.world.kill_by_hp_removal(ally, enemy);
    assert_eq!(f.world.seats[0].xp - before, xp);
}

#[test]
fn clones_follow_the_main_s_level_and_ranks() {
    let mut f = meepo(4000, 10, [1, 0, 0], 1);
    let clone = clones(&f.world, f.hero)[0];
    f.set_level_and_skills(f.hero, 12, [3, 2, 1, 0, 1, 1, 1]);
    f.step(1);
    assert_eq!(f.world.level.get(clone).unwrap().0, 12);
    assert_eq!(f.world.carried_level(clone, AbilityId::EARTHBIND), 3);
    assert_eq!(f.world.carried_level(clone, AbilityId::POOF), 2);
    assert_eq!(
        stats_of(&f.world, clone).max_hp,
        stats_of(&f.world, f.hero).max_hp
    );
}

#[test]
fn scepter_dig_makes_an_invulnerable_stone_that_restores_health() {
    let mut f = meepo(300, 12, [0, 0, 0], 0);
    super::hero_harness::purchase_upgrade(&mut f.world, f.hero, bota_core::SCEPTER_ITEM);
    let view = f.world.view(Team::Radiant);
    let dig = view
        .unit(wire_id(f.hero))
        .unwrap()
        .abilities
        .iter()
        .find(|ability| ability.id == AbilityId::MEEPO_PETRIFY)
        .expect("purchased Dig in HUD");
    assert_eq!(dig.level, Some(1));
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(100);
    let hero = f.hero;
    assert!(cast(&mut f, hero, PETRIFY, Target::None));
    assert!(f.has_effect(f.hero, EffectId::MEEPO_PETRIFY));
    assert!(f.world.stats.get(f.hero).unwrap().invulnerable);
    f.step(4 * 30);
    assert!(f.hp(f.hero) > Fixed::from_int(400));
}

const DIVIDED_WE_STAND: u8 = 5;

fn cooldown(world: &World, unit: Entity, slot: u8) -> u32 {
    world.abilities.get(unit).unwrap().slots[usize::from(slot)].cooldown
}

#[test]
fn the_shard_pick_up_spends_its_mana_and_cooldown_and_the_throw_keeps_to_its_range() {
    let mut f = meepo(600, 11, [0, 0, 0], 2);
    let hero = f.hero;
    let carried = clones(&f.world, hero)[0];
    let pick_up = Target::Unit(wire_id(carried));
    assert!(
        !cast(&mut f, hero, DIVIDED_WE_STAND, pick_up),
        "passive without a Shard"
    );
    grant_shard(&mut f.world, hero);
    f.world.mana.get_mut(hero).unwrap().mana = Fixed::from_int(300);
    assert!(cast(&mut f, hero, DIVIDED_WE_STAND, pick_up));
    let spent = Fixed::from_int(300) - f.world.mana.get(hero).unwrap().mana;
    assert!(
        spent > Fixed::from_int(39) && spent <= Fixed::from_int(40),
        "40 mana: {spent:?}"
    );
    let wait = cooldown(&f.world, hero, DIVIDED_WE_STAND);
    assert!(
        (19 * 30..=20 * 30).contains(&wait),
        "rank two waits 20 s: {wait}"
    );
    assert!(f.has_effect(carried, EffectId::FLING_CARRIED));
    assert!(f.world.held(carried));
    assert!(
        !cast(&mut f, hero, DIVIDED_WE_STAND, pick_up),
        "on cooldown"
    );
    let from = f.pos(hero);
    let far = Target::Pos(from + Vec2::from_ints(3000, 0));
    assert!(cast(&mut f, hero, FLING, far));
    assert!(f.world.meepo.holds.is_empty());
    assert!(!cast(&mut f, hero, FLING, far), "nothing left to throw");
    // Rank two throws 700u at 1000 speed (~21 ticks flight), not instant teleport.
    assert!(
        f.pos(carried).within(from, Fixed::from_int(150)),
        "flung clone must still be in flight on cast tick"
    );
    f.step(25);
    let landed = f.pos(carried);
    assert!(
        landed.within(from, Fixed::from_int(700 + 100)),
        "rank two throws 700 at most"
    );
    assert!(!landed.within(from, Fixed::from_int(500)));
    assert!(!f.has_effect(carried, EffectId::FLING_CARRIED));
}

#[test]
fn a_thrown_meepo_hurts_and_slows_and_an_unthrown_one_is_set_down_after_its_hold() {
    let mut f = meepo(400, 11, [0, 0, 0], 2);
    grant_shard(&mut f.world, f.hero);
    let hero = f.hero;
    let carried = clones(&f.world, hero)[0];
    assert!(cast(
        &mut f,
        hero,
        DIVIDED_WE_STAND,
        Target::Unit(wire_id(carried))
    ));
    let at = f.pos(f.foe);
    let hp = f.hp(f.foe);
    assert!(cast(&mut f, hero, FLING, Target::Pos(at)));
    // 400u throw at 1000 speed lands after ~12 ticks.
    f.step(16);
    assert!(f.has_effect(f.foe, EffectId::FLING_SLOW));
    assert!(f.hp(f.foe) < hp);
    f.world.abilities.get_mut(hero).unwrap().slots[usize::from(DIVIDED_WE_STAND)].cooldown = 0;
    let other = clones(&f.world, hero)[1];
    f.world.transform.get_mut(other).unwrap().pos = f.pos(hero) + Vec2::from_ints(100, 0);
    assert!(cast(
        &mut f,
        hero,
        DIVIDED_WE_STAND,
        Target::Unit(wire_id(other))
    ));
    f.step(5 * 30 + 1);
    assert!(
        f.world.meepo.holds.is_empty(),
        "dropped after the five-second hold"
    );
    assert!(!f.world.held(other));
}

#[test]
fn divided_we_stand_is_learned_at_three_ten_seventeen_and_twenty_four() {
    let def = bota_core::ability_def(AbilityId::DIVIDED_WE_STAND).unwrap();
    assert_eq!(def.max_level, 4, "DWS max_level must be 4 (H2-136)");
    let floors: Vec<u8> = (0..4)
        .map(|rank| bota_core::level_floor(def, rank))
        .collect();
    assert_eq!(floors, [3, 10, 17, 24]);
    for (level, rank, open) in [
        (2, 0, false),
        (3, 0, true),
        (9, 1, false),
        (10, 1, true),
        (16, 2, false),
        (17, 2, true),
        (23, 3, false),
        (24, 3, true),
    ] {
        let mut f = HeroTestFixture::new(HeroId::MEEPO, 3000);
        f.set_level_and_skills(f.hero, level, [0, 0, 0, 0, 1, rank, 0]);
        let book = f.world.abilities.get(f.hero).unwrap();
        assert_eq!(
            book.can_raise(usize::from(DIVIDED_WE_STAND), level),
            open,
            "{level}"
        );
    }
    // Rank 4 Divided We Stand spawns 4 clones (5 Meepos total).
    let f = meepo(400, 24, [0, 0, 0], 4);
    assert_eq!(clones(&f.world, f.hero).len(), 4);
}

#[test]
fn meepo_geomancy_grants_land_movespeed_and_respects_break() {
    let mut f = meepo(400, 1, [0, 0, 0], 0);
    // Stand on dry land (not mid river water) so Geomancy dirt_move_speed (+2%) applies.
    f.world.transform.get_mut(f.hero).expect("t").pos = Vec2::from_ints(8000, 5000);
    f.world.refresh_stats();
    assert!(!f.world.ground.water(f.pos(f.hero)));
    let ms_active = stats_of(&f.world, f.hero).move_speed;
    f.world.put_modifier(
        f.hero,
        Modifier::new(bota_core::ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    let ms_broken = stats_of(&f.world, f.hero).move_speed;
    assert!(
        ms_active > ms_broken,
        "Geomancy must grant bonus movement speed on land when unbroken (active={ms_active}, broken={ms_broken})"
    );
}

#[test]
fn the_poof_talent_shortens_its_cast_point_by_three_quarters_of_a_second() {
    let mut f = meepo(3000, 15, [0, 4, 0], 0);
    assert_eq!(f.world.poof_cast_point(f.hero), 1500);
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    book.talents = book.talents.with(bota_proto::TalentSlot(6));
    assert_eq!(f.world.poof_cast_point(f.hero), 750);
}

#[test]
fn the_earthbind_talent_makes_attacks_on_the_netted_unit_true_strikes() {
    for talent in [false, true] {
        let mut f = meepo(600, 15, [4, 0, 0], 0);
        if talent {
            let book = f.world.abilities.get_mut(f.hero).unwrap();
            book.talents = book.talents.with(bota_proto::TalentSlot(5));
        }
        let hero = f.hero;
        let net = Target::Pos(f.pos(f.foe));
        assert!(cast(&mut f, hero, EARTHBIND, net));
        f.step(15);
        assert!(f.world.rooted(f.foe));
        assert_eq!(stats_of(&f.world, f.foe).true_strike_taken, talent);
    }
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

/// The seat's client, fed its stream after Meepo reaches level 25 with every rank.
fn meepo_seat_session(
    strip_clone_books: bool,
) -> Result<bota_client_core::ClientSession, bota_client_core::IngestError<core::convert::Infallible>>
{
    use bota_client_core::{ClientSession, MatchStatic, SessionOptions};
    use bota_proto::{Cheat, Order, OutgoingOrder, ServerMsg, SlotId};
    let mut config = super::local::mid_config();
    config.picks[0].hero = HeroId::MEEPO;
    config.cheats = true;
    let (mut local, _) = crate::local::LocalMatch::new(&config, &[]).expect("local match");
    let cheats = [
        Cheat::StartGame,
        Cheat::Levels { count: 25 },
        Cheat::MaxAbilities,
    ];
    let orders: Vec<_> = cheats
        .into_iter()
        .enumerate()
        .map(|(at, cheat)| OutgoingOrder {
            seq: at as u32 + 1,
            unit: None,
            order: Order::Cheat { cheat },
            queue: false,
            seen: local.tick(),
        })
        .collect();
    local.step(&[&orders, &[]]).expect("setup");
    let main = local.hero_of(0).expect("Meepo");
    assert_eq!(clones(local.world(), main).len(), 4, "a clone a rank");
    let statics = MatchStatic::new(&config.info()).expect("statics");
    let mut session =
        ClientSession::seat(statics, SlotId(0), None, SessionOptions::default()).expect("seat");
    for mut message in local.restate().remove(0) {
        if strip_clone_books && let ServerMsg::Snapshot { view, .. } = &mut message {
            for unit in &mut view.units {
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
fn the_seat_s_client_takes_meepo_s_clones_beside_its_one_hero() {
    let session = meepo_seat_session(false).expect("the clones fold into the seat's view");
    let own = session.own_hero().expect("the scoreboard hero");
    assert_eq!(own.hero, Some(HeroId::MEEPO));
    let view = session.current().expect("a view");
    let meepos = view
        .units
        .iter()
        .filter(|unit| unit.hero == Some(HeroId::MEEPO))
        .count();
    assert_eq!(meepos, 5);
}

#[test]
fn a_second_own_meepo_without_the_clone_kit_is_still_refused() {
    let refused = meepo_seat_session(true).expect_err("an untagged extra hero");
    assert!(
        matches!(
            refused,
            bota_client_core::IngestError::Session(
                bota_client_core::SessionError::AmbiguousOwnHero { .. }
            )
        ),
        "{refused:?}"
    );
}

#[test]
fn meepo_clone_has_shard_fling_and_double_inherits_scepter_and_moon_shard() {
    let mut f = meepo(600, 12, [0, 0, 0], 2);
    let hero = f.hero;
    let [thrower, carried] = clones(&f.world, hero)[..] else {
        panic!("two clones");
    };
    assert!(!f.world.has_shard(thrower));
    let speed = stats_of(&f.world, thrower).attack_speed;
    for upgrade in [
        bota_core::HeroUpgrade::Shard,
        bota_core::HeroUpgrade::Scepter,
        bota_core::HeroUpgrade::MoonShard,
    ] {
        assert!(f.world.grant_upgrade_on(hero, upgrade));
    }
    f.world.refresh_stats();
    assert!(f.world.has_shard(thrower), "the consumed Aghanim's Shard");
    assert!(
        f.world.has_scepter(thrower),
        "the consumed Aghanim's Blessing"
    );
    assert_eq!(f.world.upgrades_of(thrower), f.world.upgrades_of(hero));
    assert_eq!(
        stats_of(&f.world, thrower).attack_speed - speed,
        Fixed::from_int(bota_core::MOON_SHARD_CONSUMED_AS),
        "the consumed Moon Shard's attack speed"
    );
    f.world.mana.get_mut(thrower).unwrap().mana = Fixed::from_int(300);
    assert!(
        cast(
            &mut f,
            thrower,
            DIVIDED_WE_STAND,
            Target::Unit(wire_id(carried))
        ),
        "a clone picks up with the main's consumed Shard"
    );
    assert!(f.has_effect(carried, EffectId::FLING_CARRIED));
    let view = f.world.view(Team::Radiant);
    let clone = view.unit(wire_id(thrower)).unwrap();
    assert!(
        clone
            .abilities
            .iter()
            .any(|spell| spell.id == AbilityId::FLING_RELEASE)
    );
}

#[test]
fn meepo_poof_targets_own_illusion() {
    let mut f = meepo(5000, 10, [0, 1, 0], 0);
    let hero = f.hero;
    f.world.make_rune_illusions(hero);
    let illusion = f
        .world
        .illusion
        .iter()
        .find(|(_, illusion)| illusion.of == hero)
        .map(|(unit, _)| unit)
        .expect("a rune illusion of Meepo");
    let far = f.mid + Vec2::from_ints(-3000, 0);
    f.world.transform.get_mut(illusion).unwrap().pos = far;
    f.world.settle();
    f.world.mana.get_mut(hero).unwrap().mana = Fixed::from_int(500);
    assert!(f.world.begin_ability(
        hero,
        bota_proto::AbilitySlot(POOF),
        Target::Unit(wire_id(illusion))
    ));
    f.step(3 * 30);
    assert!(
        f.pos(hero).within(far, Fixed::from_int(300)),
        "Meepo lands beside his own illusion"
    );
}

/// Meepo at level 18 with three clones, a Scepter Wraith King beside him.
fn meepo_beside_scepter_wraith_king() -> HeroTestFixture {
    let mut f = meepo(2500, 18, [0, 0, 0], 3);
    let king = f.spawn_seated(2, Team::Radiant, HeroId::WRAITH_KING, (300, 300));
    grant_scepter(&mut f.world, king);
    f.step(1);
    f
}

#[test]
fn wraith_delay_breaks_meepo_linked_death() {
    for struck in 0..2 {
        let mut f = meepo_beside_scepter_wraith_king();
        let bodies = f.world.meepo_bodies(f.hero);
        assert_eq!(bodies.len(), 4);
        let foe = f.foe;
        f.world
            .push_hit(Some(foe), bodies[struck], 100_000, DamageKind::Pure, None);
        f.step(1);
        assert!(f.world.has_wraith_delay(bodies[struck]), "{struck}");
        assert!(
            bodies.iter().all(|&body| f.world.alive(body)),
            "{struck}: every Meepo lives while one is a wraith"
        );
        assert_eq!(f.world.seats[0].deaths, 0);
        f.step(8 * 30);
        assert!(
            !f.world.alive(f.hero),
            "{struck}: the main dies with the wraith"
        );
        assert!(
            bodies[1..]
                .iter()
                .all(|&clone| !f.world.entities.contains(clone)),
            "{struck}: every clone dies with it"
        );
        assert_eq!(f.world.seats[0].deaths, 1, "{struck}: one death");
        assert_eq!(f.world.seats[1].kills, 1, "{struck}: one kill");
    }
}

#[test]
fn meepo_clone_death_credits_duel_finger_flesh_heap_and_centers_xp_on_clone() {
    use bota_core::ModifierKind;
    let mut f = meepo(2500, 18, [0, 0, 0], 3);
    let clone = clones(&f.world, f.hero)[1];
    let far = f.mid + Vec2::from_ints(-4000, 0);
    f.world.transform.get_mut(clone).unwrap().pos = far;
    let pudge = f.foe;
    let lion = f.spawn_seated(3, Team::Dire, HeroId::LION, (-3800, 200));
    let duelist = f.spawn_seated(5, Team::Dire, HeroId::LEGION_COMMANDER, (-3900, 0));
    let beside_main = f.spawn_seated(7, Team::Dire, HeroId::AXE, (300, 0));
    f.world.transform.get_mut(pudge).unwrap().pos = far + Vec2::from_ints(150, -150);
    f.set_level_and_skills(duelist, 6, [0, 0, 0, 0, 1]);
    f.world.settle();
    let grace = Modifier::new(ModifierKind::FingerOfDeathGrace, Some(lion), None, Some(90));
    f.world.put_modifier(clone, grace);
    super::hero_harness::full_mana(&mut f.world, duelist);
    let book = f.world.abilities.get(duelist).unwrap();
    let duel = book
        .slots
        .iter()
        .position(|held| held.id == AbilityId::DUEL);
    let duel = AbilitySlot(u8::try_from(duel.expect("Duel")).unwrap());
    assert_eq!(f.world.carried_level(duelist, AbilityId::DUEL), 1);
    assert!(
        f.world
            .begin_ability(duelist, duel, Target::Unit(wire_id(clone)))
    );
    f.step(15);
    assert!(
        f.has_effect(clone, EffectId::DUEL),
        "the duel is on the clone"
    );
    let xp = |f: &HeroTestFixture, unit| {
        let slot = f.world.owner_seat_of(unit).unwrap();
        f.world.seat(slot).unwrap().xp
    };
    let before = [xp(&f, lion), xp(&f, beside_main)];
    f.world.kill_by_hp_removal(duelist, clone);
    assert!(!f.world.alive(f.hero), "the linked death takes the main");
    let counter =
        |unit, kind: fn(u32) -> ModifierKind| f.world.modifiers.get(unit).unwrap().count_of(kind);
    assert_eq!(
        counter(lion, ModifierKind::finger_kills),
        1,
        "Finger of Death"
    );
    assert_eq!(counter(pudge, ModifierKind::flesh_heap), 1, "Flesh Heap");
    let boosted = f
        .world
        .modifiers
        .get(duelist)
        .unwrap()
        .active()
        .any(|held| {
            matches!(held.kind, ModifierKind::Counter { effect, count }
            if effect == EffectId::DUEL_DAMAGE_BOOST && count > 0)
        });
    assert!(boosted, "the duel's reward");
    assert!(xp(&f, lion) > before[0], "experience around the clone");
    assert_eq!(xp(&f, beside_main), before[1], "none around the main");
    assert_eq!(f.world.seats[0].deaths, 1);
}

#[test]
fn clone_death_gives_main_meepo_the_permanent_brain_drain_loss() {
    let mut f = meepo(5000, 4, [0, 0, 0], 1);
    let silencer = f.spawn_seated(3, Team::Dire, HeroId::SILENCER, (3500, 0));
    let main = f.hero;
    let clone = clones(&f.world, main)[0];
    f.world.transform.get_mut(clone).unwrap().pos = f.pos(silencer) + Vec2::from_ints(100, 0);
    f.world.settle();
    let intelligence = stats_of(&f.world, main).attributes.intelligence;

    f.world.kill_by_hp_removal(silencer, clone);
    assert!(f.has_effect(silencer, EffectId::BRAIN_DRAIN_GAIN));
    assert!(f.has_effect(main, EffectId::BRAIN_DRAIN_LOSS));
    f.world.seats[0].respawn_left = 1;
    f.step(2);
    assert!(f.world.alive(main));
    assert!(stats_of(&f.world, main).attributes.intelligence < intelligence);
}

#[test]
fn clone_death_gives_main_meepo_banes_persistent_terror_stack() {
    let mut f = meepo(5000, 4, [0, 0, 0], 1);
    let bane = f.spawn_seated(3, Team::Dire, HeroId::BANE, (1000, 0));
    let main = f.hero;
    let clone = clones(&f.world, main)[0];
    f.step(1);

    f.world.kill_by_hp_removal(bane, clone);
    f.world.seats[0].respawn_left = 1;
    f.step(2);
    assert!(f.world.alive(main));
    assert!(f.has_modifier(main, |held| {
        held.source == Some(bane) && held.kind.effect_id() == EffectId::BANE_ICHOR_DEBUFF
    }));
}

#[test]
fn killing_a_sibling_clone_resolves_the_duel_on_another_clone() {
    let mut f = meepo(5000, 11, [0, 0, 0], 2);
    let legion = f.spawn_seated(3, Team::Dire, HeroId::LEGION_COMMANDER, (200, 0));
    f.set_level_and_skills(legion, 6, [0, 0, 0, 0, 1]);
    let main = f.hero;
    let copies = clones(&f.world, main);
    f.world.settle();
    assert!(
        f.world
            .cast_duel(legion, 0, Target::Unit(wire_id(copies[0])))
    );
    assert!(f.has_effect(legion, EffectId::DUEL));

    f.world.kill_by_hp_removal(legion, copies[1]);
    assert!(!f.world.alive(main));
    assert!(!f.has_effect(legion, EffectId::DUEL));
    assert!(f.has_effect(legion, EffectId::DUEL_DAMAGE_BOOST));
}

#[test]
fn culling_a_clone_with_aegis_on_main_meepo_spends_cooldown_without_granting_armor() {
    let mut f = meepo(5000, 4, [0, 0, 0], 1);
    let main = f.hero;
    let clone = clones(&f.world, main)[0];
    let axe = f.spawn_seated(3, Team::Dire, HeroId::AXE, (120, 0));
    f.set_level_and_skills(axe, 6, [0, 0, 0, 1]);
    give_item_key(&mut f.world, main, 0, "item_aegis");
    f.world.settle();
    f.world.health.get_mut(clone).unwrap().hp = Fixed::from_int(100);
    assert!(
        f.world
            .begin_ability(axe, AbilitySlot(3), Target::Unit(wire_id(clone)))
    );
    f.step(12);

    assert!(f.world.seats[0].reincarnating_at.is_some());
    assert!(!f.world.entities.contains(clone));
    assert!(cooldown(&f.world, axe, 3) > 0);
    assert!(!f.has_effect(axe, EffectId::CULLING_BLADE_PERMANENT));
    assert!(!f.has_effect(axe, EffectId::CULLING_BLADE_BOOST));
}

#[test]
fn closest_clone_credits_main_meepos_urn_or_vessel() {
    for item in [
        bota_proto::ItemId::URN_OF_SHADOWS,
        bota_proto::ItemId::SPIRIT_VESSEL,
    ] {
        let mut f = meepo(2500, 4, [0, 0, 0], 1);
        let (main, foe) = (f.hero, f.foe);
        let clone = clones(&f.world, main)[0];
        super::hero_harness::give_item_charges(&mut f.world, main, 0, item, 0);
        f.world.transform.get_mut(clone).unwrap().pos = f.pos(foe) + Vec2::from_ints(100, 0);
        f.step(1);
        let charges =
            |world: &World, unit| world.inventory.get(unit).unwrap().slots[0].unwrap().charges;
        assert_eq!(
            charges(&f.world, clone),
            0,
            "the clone mirrors an empty item"
        );
        f.world.kill_by_hp_removal(clone, foe);
        assert_eq!(charges(&f.world, main), 2, "{item:?} credits the real bag");
        f.step(1);
        assert_eq!(
            charges(&f.world, clone),
            2,
            "the mirror picks up the charges"
        );
    }
}

#[test]
fn poof_rejects_an_enemy_hero_illusion_owned_by_meepo() {
    let mut f = meepo(2500, 4, [0, 1, 0], 1);
    let (main, enemy) = (f.hero, f.foe);
    let copy = f
        .world
        .spawn_illusion(crate::game::IllusionSpec {
            owner: main,
            template_unit: enemy,
            pos: f.pos(enemy),
            facing: bota_proto::Angle::default(),
            dealt_bp: 10_000,
            taken_bp: 10_000,
            item_potency: bota_core::ItemPotency::FULL,
            inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::DISRUPTION)),
            lifetime: crate::game::IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: false,
        })
        .expect("a copy of the enemy");
    assert!(
        f.world
            .seat_bodies(bota_proto::SlotId(0), crate::game::BodyFilter::HEROES)
            .contains(&copy)
    );
    assert!(!f.world.cast_poof(main, 0, Target::Unit(wire_id(copy))));
}

#[test]
fn drafted_poof_can_land_at_an_allied_creep_exactly_two_thousand_units_away() {
    let mut f = meepo(5000, 6, [0, 1, 0], 0);
    f.world.drafted_kits.enabled = true;
    let from = f.pos(f.hero);
    let at = from + Vec2::from_ints(2000, 0);
    let near = spawn_creep(&mut f.world, Team::Radiant, at);
    let far = spawn_creep(&mut f.world, Team::Radiant, at + Vec2::from_ints(1, 0));
    let enemy = spawn_creep(&mut f.world, Team::Dire, from + Vec2::from_ints(1000, 0));
    let slot = AbilitySlot(POOF);
    let far_position = at + Vec2::from_ints(1, 0);
    assert!(
        !f.world
            .begin_ability(f.hero, slot, Target::Pos(far_position))
    );
    f.world.make_rune_illusions(f.hero);
    let main = f.hero;
    let illusion = f
        .world
        .illusion
        .iter()
        .find(|(_, copy)| copy.of == main)
        .unwrap()
        .0;
    f.world.transform.get_mut(illusion).unwrap().pos = far_position;
    assert!(
        !f.world
            .begin_ability(main, slot, Target::Unit(wire_id(illusion)))
    );

    assert!(
        !f.world
            .begin_ability(f.hero, slot, Target::Unit(wire_id(far)))
    );
    assert!(
        !f.world
            .begin_ability(f.hero, slot, Target::Unit(wire_id(enemy)))
    );
    assert!(
        f.world
            .begin_ability(f.hero, slot, Target::Unit(wire_id(near)))
    );
    assert!(f.pos(f.hero).within(at, Fixed::from_int(100)));
}

#[test]
fn fling_partner_share_resolves_through_saves_without_feeding_fatal_bonds() {
    use bota_core::{BarrierKind, Dispel, ModifierKind};
    use bota_proto::{ItemId, SlotId};
    for save in [
        EffectId::APHOTIC_SHIELD,
        EffectId::BORROWED_TIME,
        EffectId::AEON_DISK_BUFF,
        EffectId::FATAL_BONDS,
    ] {
        let mut fx = HeroTestFixture::new(HeroId::MEEPO, 500);
        let (by, carrier) = (fx.foe, fx.hero);
        let partner = fx.spawn_seated(2, Team::Radiant, HeroId::ABADDON, (20, 0));
        let distant = fx.spawn_seated(3, Team::Radiant, HeroId::LION, (1200, 0));
        fx.world.refresh_stats();
        fx.world.health.get_mut(partner).unwrap().hp = Fixed::from_int(400);
        fx.world.meepo.holds.push(crate::game::FlingHold {
            carrier,
            carried: partner,
            until: fx.world.tick + 100,
        });
        match save {
            EffectId::BORROWED_TIME => assert!(fx.world.cast_borrowed_time(partner, 0)),
            EffectId::AEON_DISK_BUFF => {
                super::hero_harness::give_item(
                    &mut fx.world,
                    partner,
                    SlotId(2),
                    ItemId::AEON_DISK,
                );
            }
            EffectId::FATAL_BONDS => {}
            _ => super::support::put_on(
                &mut fx.world,
                partner,
                ModifierKind::Barrier {
                    effect: save,
                    kind: BarrierKind::All,
                    remaining: 80,
                    dispel: Dispel::Basic,
                },
                100,
            ),
        }
        for target in [partner, distant] {
            super::support::put_fatal_bond(&mut fx.world, by, target);
        }
        fx.world.refresh_stats();
        fx.world
            .push_hit(Some(by), carrier, 120, DamageKind::Pure, None);
        let events = fx.world.step();
        let paid = |unit| first_hit_on(&events, unit);
        assert_eq!(paid(carrier), Some(60));
        let expected = if save == EffectId::FATAL_BONDS { 60 } else { 0 };
        assert_eq!(paid(partner), Some(expected), "{save:?}");
        if save == EffectId::BORROWED_TIME {
            assert!(fx.hp(partner) >= Fixed::from_int(460));
        }
        if save == EffectId::AEON_DISK_BUFF {
            assert!(fx.wears(partner, ModifierKind::ComboBreaker));
        }
        assert_eq!(paid(distant), None);
    }
    // Carrying a non-Meepo unit (allied lane creep) does not share damage with it.
    let mut fx = HeroTestFixture::new(HeroId::MEEPO, 500);
    let (by, carrier) = (fx.foe, fx.hero);
    let creep = fx
        .world
        .spawn_unit(&bota_core::MELEE_CREEP, Team::Radiant, fx.pos(carrier));
    fx.world.refresh_stats();
    let creep_hp_before = fx.hp(creep);
    fx.world.meepo.holds.push(crate::game::FlingHold {
        carrier,
        carried: creep,
        until: fx.world.tick + 100,
    });
    fx.world
        .push_hit(Some(by), carrier, 120, DamageKind::Pure, None);
    let events = fx.world.step();
    assert_eq!(first_hit_on(&events, carrier), Some(120));
    assert_eq!(first_hit_on(&events, creep), None);
    assert_eq!(fx.hp(creep), creep_hp_before);
}

fn first_hit_on(events: &[Event], unit: Entity) -> Option<i32> {
    events.iter().find_map(|event| match event.kind() {
        bota_proto::EventKind::Damaged { target, amount, .. } if target == wire_id(unit) => {
            Some(amount)
        }
        _ => None,
    })
}

#[test]
fn area_earthbind_and_poof_leave_dormant_root_and_damage_through_bkb() {
    let mut f = meepo(200, 10, [4, 4, 0], 1);
    let foe = f.foe;
    let hero = f.hero;
    f.world.put_modifier(
        foe,
        Modifier::new(
            bota_core::ModifierKind::SpellImmunity,
            Some(foe),
            None,
            Some(25),
        ),
    );
    f.world.refresh_stats();
    let foe_pos = f.pos(foe);
    assert!(cast(&mut f, hero, EARTHBIND, Target::Pos(foe_pos)));
    f.step(12);
    assert!(
        f.has_effect(foe, EffectId::EARTHBIND),
        "Earthbind must attach dormantly during Debuff Immunity"
    );
    assert!(
        !f.world.rooted(foe),
        "Earthbind root must stay dormant while Debuff Immune"
    );
    f.step(18);
    assert!(
        f.world.rooted(foe),
        "Earthbind root must activate once Debuff Immunity expires"
    );
    f.world.put_modifier(
        foe,
        Modifier::new(
            bota_core::ModifierKind::SpellImmunity,
            Some(foe),
            None,
            Some(60),
        ),
    );
    f.world.refresh_stats();
    let hp_before = f.hp(foe);
    assert!(cast(&mut f, hero, POOF, Target::Unit(wire_id(hero))));
    f.step(40);
    assert!(
        f.hp(foe) < hp_before,
        "Poof must still deal reduced magical damage to Debuff-Immune targets"
    );
}

#[test]
fn divided_we_stand_apportions_flat_item_bonuses_across_meepo_bodies() {
    let mut f = meepo(400, 10, [0, 0, 0], 1);
    let clone = clones(&f.world, f.hero)[0];
    let main_before = stats_of(&f.world, f.hero);
    let clone_before = stats_of(&f.world, clone);
    give_item_key(&mut f.world, f.hero, 0, "item_hyperstone");
    give_item_key(&mut f.world, f.hero, 1, "item_ring_of_health");
    give_item_key(&mut f.world, f.hero, 2, "item_sobi_mask");
    f.step(2);
    let main_after = stats_of(&f.world, f.hero);
    let clone_after = stats_of(&f.world, clone);
    assert_eq!(
        main_after.attack_speed - main_before.attack_speed,
        Fixed::from_int(30)
    );
    assert_eq!(
        clone_after.attack_speed - clone_before.attack_speed,
        Fixed::from_int(30)
    );
    let roh = bota_core::item_def(bota_core::item_by_key("item_ring_of_health").unwrap())
        .unwrap()
        .carried_at(false, 1)
        .hp_regen;
    let mask = bota_core::item_def(bota_core::item_by_key("item_sobi_mask").unwrap())
        .unwrap()
        .carried_at(false, 1)
        .mana_regen;
    let expected_hp_r = Fixed { raw: roh.raw / 2 };
    let expected_mp_r = Fixed { raw: mask.raw / 2 };
    assert_eq!(main_after.hp_regen - main_before.hp_regen, expected_hp_r);
    assert_eq!(clone_after.hp_regen - clone_before.hp_regen, expected_hp_r);
    assert_eq!(
        main_after.mana_regen - main_before.mana_regen,
        expected_mp_r
    );
    assert_eq!(
        clone_after.mana_regen - clone_before.mana_regen,
        expected_mp_r
    );
}
