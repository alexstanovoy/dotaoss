use dotaoss_core::ModifierKind;
use dotaoss_proto::{
    AbilityId, Angle, Cheat, DamageKind, Fixed, HeroId, ItemId, ItemSlot, Order, ServerMsg, SlotId,
    Target, Team, Vec2, encode_frame_to_vec,
};

use crate::engine::{OwnerBoundedVec, Specimen, StateHash, TeardownPolicy};
use crate::game::CastCx;
use crate::game::owned_effect::MAX_CONTACTS;
use crate::game::{
    Command, DeathGroup, Entity, Fnv, HeroBodyRole, Hit, Modifier, OwnedEffect, OwnedEffectRuntime,
    OwnedLifetime, OwnedMover, OwnedMoverKind, OwnedZone, TeardownReason, TrustedCommand, World,
};

use super::support::{HeroTestFixture, hand_item};

const POLICY: TeardownPolicy = TeardownPolicy::UNTIL_DESPAWN;

#[test]
fn owner_cap_evicts_its_oldest_entry_and_preserves_other_owners() {
    let mut world = World::new(&crate::KITS);
    let first = world.spawn();
    let second = world.spawn();
    let mut entries = OwnerBoundedVec::<_, 2, 4>::default();
    for (owner, data) in [(second, 1), (first, 2), (first, 3)] {
        assert!(
            entries
                .push_owned(owner, Team::Radiant, POLICY, data)
                .is_none()
        );
    }
    let evicted = entries.push_owned(first, Team::Dire, POLICY, 4).unwrap();
    assert_eq!(
        (evicted.owner, evicted.team, evicted.data),
        (first, Team::Radiant, 2)
    );
    assert_eq!(
        entries.iter().map(|entry| entry.data).collect::<Vec<_>>(),
        [1, 3, 4]
    );
}

#[test]
fn match_fifo_evicts_the_oldest_record_across_teams() {
    let mut world = World::new(&crate::KITS);
    let first = world.spawn();
    let second = world.spawn();
    let mut entries = OwnerBoundedVec::<_, 3, 3>::default();
    for (owner, team, data) in [
        (first, Team::Dire, 1),
        (second, Team::Radiant, 2),
        (second, Team::Radiant, 3),
    ] {
        assert!(entries.push_owned_fifo(owner, team, POLICY, data).is_none());
    }
    let evicted = entries
        .push_owned_fifo(second, Team::Radiant, POLICY, 4)
        .unwrap();
    assert_eq!(
        (evicted.owner, evicted.team, evicted.data),
        (first, Team::Dire, 1)
    );
    assert_eq!(
        entries.iter().map(|entry| entry.data).collect::<Vec<_>>(),
        [2, 3, 4]
    );
}

#[test]
fn team_spam_evicts_its_largest_owner_before_an_opponents_sole_effect() {
    let mut world = World::new(&crate::KITS);
    let ultimate = world.spawn();
    let early = world.spawn();
    let larger = world.spawn();
    let mut entries = OwnerBoundedVec::<_, 3, 4>::default();
    for (owner, team, data) in [
        (ultimate, Team::Dire, 0),
        (early, Team::Radiant, 1),
        (larger, Team::Radiant, 2),
        (larger, Team::Radiant, 3),
    ] {
        assert!(entries.push_owned(owner, team, POLICY, data).is_none());
    }
    assert_eq!(
        entries
            .push_owned(early, Team::Radiant, POLICY, 4)
            .unwrap()
            .data,
        2
    );
    assert_eq!(
        entries
            .push_owned(larger, Team::Radiant, POLICY, 5)
            .unwrap()
            .data,
        1
    );
    for value in 6..24 {
        let evicted = entries
            .push_owned(larger, Team::Radiant, POLICY, value)
            .unwrap();
        assert_eq!(evicted.team, Team::Radiant);
    }
    assert_eq!(entries.iter().next().unwrap().data, 0);
}

#[test]
fn full_opposing_team_falls_back_to_largest_owner_with_oldest_first_ties() {
    let mut world = World::new(&crate::KITS);
    let [early, late, smallest, incoming] = std::array::from_fn(|_| world.spawn());
    let mut entries = OwnerBoundedVec::<_, 3, 5>::default();
    for (data, owner) in [smallest, early, late, late, early].into_iter().enumerate() {
        assert!(
            entries
                .push_owned(owner, Team::Dire, POLICY, data)
                .is_none()
        );
    }
    let evicted = entries
        .push_owned(incoming, Team::Radiant, POLICY, 5)
        .unwrap();
    assert_eq!((evicted.owner, evicted.data), (early, 1));
}

#[test]
fn full_dire_pool_makes_room_for_all_five_radiant_owners() {
    let mut world = World::new(&crate::KITS);
    let mut entries = OwnerBoundedVec::<u32, 16, 128>::default();
    for _ in 0..8 {
        let owner = world.spawn();
        for data in 0..16 {
            assert!(
                entries
                    .push_owned(owner, Team::Dire, POLICY, data)
                    .is_none()
            );
        }
    }
    for data in 0..5 {
        let owner = world.spawn();
        let evicted = entries
            .push_owned(owner, Team::Radiant, POLICY, data)
            .unwrap();
        assert_eq!(evicted.team, Team::Dire);
    }
    let radiant = entries.iter().filter(|entry| entry.team == Team::Radiant);
    assert_eq!(
        radiant.map(|entry| entry.data).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4]
    );
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry.team == Team::Dire)
            .count(),
        123
    );
}

#[test]
fn tied_teams_evict_on_the_pushers_team_and_rank_mixed_owners_by_team() {
    let mut world = World::new(&crate::KITS);
    let [mixed, radiant, dire, incoming] = std::array::from_fn(|_| world.spawn());
    let mut entries = OwnerBoundedVec::<_, 4, 6>::default();
    for (data, (owner, team)) in [
        (mixed, Team::Dire),
        (mixed, Team::Dire),
        (mixed, Team::Radiant),
        (radiant, Team::Radiant),
        (radiant, Team::Radiant),
        (dire, Team::Dire),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(entries.push_owned(owner, team, POLICY, data).is_none());
    }
    let evicted = entries
        .push_owned(incoming, Team::Radiant, POLICY, 6)
        .unwrap();
    assert_eq!(
        (evicted.owner, evicted.team, evicted.data),
        (radiant, Team::Radiant, 3)
    );
}

#[test]
fn teardown_policy_selects_only_the_exact_lifecycle_reason_and_owner() {
    let mut world = World::new(&crate::KITS);
    let owner = world.spawn();
    let other = world.spawn();
    let spell = AbilityId::IMPETUS;
    let cases = [
        (TeardownReason::Death, [1, 4].as_slice()),
        (TeardownReason::Reincarnation, &[2]),
        (TeardownReason::Reset, &[0, 1, 2, 3, 4]),
        (TeardownReason::SpellLost(spell), &[3]),
        (TeardownReason::SpellLost(AbilityId::HEX), &[]),
        (TeardownReason::Despawn, &[0, 1, 2, 3, 4]),
    ];
    let mut original = OwnerBoundedVec::<_, 5, 10>::default();
    for (data, policy) in [
        POLICY,
        TeardownPolicy::UNTIL_DEATH,
        TeardownPolicy::UNTIL_REINCARNATION,
        TeardownPolicy::until_spell_lost(spell),
        TeardownPolicy::UNTIL_DEATH,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            original
                .push_owned(owner, Team::Radiant, policy, data)
                .is_none()
        );
        assert!(
            original
                .push_owned(other, Team::Radiant, policy, data + 5)
                .is_none()
        );
    }
    for (reason, expected) in cases {
        let mut entries = original.clone();
        let mut removed = Vec::new();
        entries.teardown_owner(owner, reason, |entry| removed.push(entry.data));
        assert_eq!(removed, expected, "{reason:?}");
        assert_eq!(
            entries.iter().filter(|entry| entry.owner == other).count(),
            5
        );
    }
}

fn register(world: &mut World, owner: Entity, policy: TeardownPolicy, effect: OwnedEffect) {
    assert!(world.register_owned_effect(owner, Team::Radiant, policy, effect));
}

fn timer(entity: Entity, fires_at: u32) -> OwnedEffect {
    OwnedEffect::Lifetime(OwnedLifetime {
        entity,
        fires_at,
        on_fire: None,
    })
}

fn lifetime(world: &mut World, owner: Entity, policy: TeardownPolicy, fires_at: u32) -> Entity {
    let entity = world.spawn();
    world.set_team(entity, Team::Radiant);
    register(world, owner, policy, timer(entity, fires_at));
    entity
}

#[test]
fn full_lifetime_pool_keeps_the_parent_of_a_new_effect() {
    let mut world = World::new(&crate::KITS);
    let parent = world.spawn();
    let child = lifetime(&mut world, parent, POLICY, 100);
    let next_oldest = lifetime(&mut world, parent, POLICY, 100);
    for _ in 2..16 {
        lifetime(&mut world, parent, POLICY, 100);
    }
    for _ in 0..7 {
        let owner = world.spawn();
        for _ in 0..16 {
            lifetime(&mut world, owner, POLICY, 100);
        }
    }
    let grandchild = lifetime(&mut world, child, POLICY, 100);
    assert!(world.entities.contains(child));
    assert!(world.entities.contains(grandchild));
    assert!(!world.entities.contains(next_oldest));
}

fn lifetime_chain(world: &mut World, root: Entity, links: usize) -> Entity {
    (0..links).fold(root, |owner, _| lifetime(world, owner, POLICY, 100))
}

#[test]
fn full_lifetime_pool_rejects_insertion_when_every_entry_is_an_ancestor() {
    let mut world = World::new(&crate::KITS);
    let root = world.spawn();
    let owner = lifetime_chain(&mut world, root, 128);
    let incoming = world.spawn();
    assert!(!world.register_owned_effect(owner, Team::Radiant, POLICY, timer(incoming, 100)));
    assert!(world.entities.contains(owner));
    assert_eq!(world.entities.len(), 130);
    world.despawn(root);
    assert!(world.owned_effects.is_idle());
    assert!(world.entities.contains(incoming));
}

#[test]
fn a_protected_majority_cannot_evict_the_opponents_sole_effect() {
    let mut world = World::new(&crate::KITS);
    let root = world.spawn();
    let owner = lifetime_chain(&mut world, root, 127);
    let opponent = world.spawn();
    world.set_team(opponent, Team::Dire);
    let sole_effect = world.spawn();
    assert!(world.register_owned_effect(opponent, Team::Dire, POLICY, timer(sole_effect, 100)));

    let incoming = world.spawn();
    assert!(!world.register_owned_effect(owner, Team::Radiant, POLICY, timer(incoming, 100)));
    assert!(world.entities.contains(owner));
    assert!(world.entities.contains(sole_effect));
}

#[test]
#[should_panic(expected = "effect entity is already owned")]
fn registering_the_same_effect_twice_panics() {
    let mut world = World::new(&crate::KITS);
    let owner = world.spawn();
    let child = lifetime(&mut world, owner, POLICY, 100);
    register(&mut world, owner, POLICY, timer(child, 100));
}

#[test]
#[should_panic(expected = "effect ownership must be acyclic")]
fn registering_an_ancestor_as_an_effect_panics() {
    let mut world = World::new(&crate::KITS);
    let root = world.spawn();
    let child = lifetime(&mut world, root, POLICY, 100);
    let grandchild = lifetime(&mut world, child, POLICY, 100);
    register(&mut world, grandchild, POLICY, timer(root, 100));
}

#[test]
#[should_panic(expected = "effect team must match its owner")]
fn registering_with_the_wrong_team_panics() {
    let mut world = World::new(&crate::KITS);
    let owner = world.spawn();
    world.set_team(owner, Team::Dire);
    let entity = world.spawn();
    register(&mut world, owner, POLICY, timer(entity, 100));
}

#[test]
fn eviction_and_expiry_despawn_the_linked_entity_with_its_sight_row() {
    let mut world = World::new(&crate::KITS);
    let owner = world.spawn();
    let effects: [Entity; 17] = std::array::from_fn(|_| lifetime(&mut world, owner, POLICY, 1));
    assert!(!world.entities.contains(effects[0]));
    assert!(!world.visibility.contains(effects[0]));
    for &effect in &effects[1..] {
        assert!(world.entities.contains(effect));
    }
    world.step();
    assert!(world.owned_effects.is_idle());
    for effect in effects {
        assert!(!world.entities.contains(effect));
        assert!(!world.visibility.contains(effect));
    }
}

#[test]
fn directly_despawning_a_child_unlinks_it_and_despawns_its_descendants() {
    let mut world = World::new(&crate::KITS);
    let owner = world.spawn();
    let child = lifetime(&mut world, owner, POLICY, 100);
    let descendant = lifetime(&mut world, child, POLICY, 100);
    assert!(world.despawn(child));
    assert!(!world.visibility.contains(descendant));
    assert!(!world.entities.contains(descendant));
    assert!(world.entities.contains(owner));
    assert!(world.owned_effects.is_idle());

    let child = lifetime(&mut world, owner, POLICY, 100);
    assert!(world.despawn(owner));
    assert!(!world.entities.contains(child));
    assert!(world.owned_effects.is_idle());
}

#[test]
fn aegis_obeys_the_reincarnation_policy() {
    let mut fixture = HeroTestFixture::new(HeroId::LION, 40);
    hand_item(&mut fixture.world, fixture.hero, ItemId::AEGIS, 1);
    assert_reincarnation_policy(fixture);
}

/// Wraith King at level 25, his Reincarnation learned.
fn wraith_king() -> HeroTestFixture {
    let mut fixture = HeroTestFixture::new(HeroId::WRAITH_KING, 40);
    let skills: Vec<_> = fixture
        .world
        .abilities
        .get(fixture.hero)
        .unwrap()
        .slots
        .iter()
        .map(|slot| {
            if slot.id == AbilityId::REINCARNATION {
                1
            } else {
                slot.level
            }
        })
        .collect();
    fixture.set_level_and_skills(fixture.hero, 25, skills);
    assert_eq!(
        fixture
            .world
            .carried_level(fixture.hero, AbilityId::REINCARNATION),
        1
    );
    fixture
}

#[test]
fn wraith_king_reincarnation_obeys_the_same_policy() {
    assert_reincarnation_policy(wraith_king());
}

fn assert_reincarnation_policy(mut fixture: HeroTestFixture) {
    let owner = fixture.hero;
    let reincarnation = lifetime(
        &mut fixture.world,
        owner,
        TeardownPolicy::UNTIL_REINCARNATION,
        100,
    );
    let death = lifetime(&mut fixture.world, owner, TeardownPolicy::UNTIL_DEATH, 100);
    fixture
        .world
        .push_hit(Some(fixture.foe), owner, 10_000, DamageKind::Pure, None);
    fixture.step(1);
    assert!(fixture.world.seats[0].reincarnating_at.is_some());
    assert!(!fixture.world.entities.contains(reincarnation));
    assert!(fixture.world.entities.contains(death));
}

#[test]
fn world_teardown_applies_spell_loss_and_reset_to_linked_entities() {
    let mut world = World::new(&crate::KITS);
    let owner = world.spawn();
    let spell = AbilityId::IMPETUS;
    let spell_effect = lifetime(
        &mut world,
        owner,
        TeardownPolicy::until_spell_lost(spell),
        100,
    );
    let reset_effect = lifetime(&mut world, owner, POLICY, 100);
    world.teardown_unit_combat_state(owner, TeardownReason::SpellLost(AbilityId::HEX));
    assert!(world.entities.contains(spell_effect));
    world.teardown_unit_combat_state(owner, TeardownReason::SpellLost(spell));
    assert!(!world.visibility.contains(spell_effect));
    assert!(!world.entities.contains(spell_effect));
    assert!(world.entities.contains(reset_effect));
    world.teardown_unit_combat_state(owner, TeardownReason::Reset);
    assert!(!world.visibility.contains(reset_effect));
    assert!(!world.entities.contains(reset_effect));
    assert!(world.owned_effects.is_idle());
}

#[test]
fn blood_rite_survives_death_and_aegis_until_reset_or_despawn() {
    for has_aegis in [false, true] {
        let mut fixture = HeroTestFixture::new(HeroId::BLOODSEEKER, 300);
        let (owner, foe) = (fixture.hero, fixture.foe);
        let at = fixture.pos(foe);
        if has_aegis {
            hand_item(&mut fixture.world, owner, ItemId::AEGIS, 1);
        }
        assert!(
            fixture
                .world
                .cast_blood_rite(CastCx::at_level(
                    owner,
                    AbilityId::BLOOD_RITE,
                    0,
                    Target::Pos(at)
                ))
                .is_some()
        );
        assert_eq!(fixture.world.owned_effects.records.blood_rites.len(), 1);

        fixture
            .world
            .push_hit(Some(foe), owner, 10_000, DamageKind::Pure, None);
        fixture.step(1);
        assert!(!fixture.world.alive(owner));
        assert_eq!(fixture.world.seats[0].reincarnating_at.is_some(), has_aegis);
        assert_eq!(fixture.world.owned_effects.records.blood_rites.len(), 1);

        if has_aegis {
            assert!(fixture.world.despawn(owner));
        } else {
            fixture.world.cheats = true;
            fixture.cheat(0, Cheat::ResetHero);
            assert!(fixture.world.alive(owner));
        }
        assert!(fixture.world.owned_effects.records.blood_rites.is_empty());
    }
}

#[test]
fn migrated_effects_replay_to_pinned_gameplay_streams() {
    // These pins cover encoded atomic `ServerMsg::Tick` streams (Protocol v2.1).
    let cases: [(HeroId, Option<AbilityId>, u64); 5] = [
        (
            HeroId::JAKIRO,
            Some(AbilityId::MACROPYRE),
            // Macropyre publishes its active ground zones in WorldView.ground_zones. Jakiro's own
            // attack damage is shown as the share that Double Trouble leaves each of his heads,
            // and his native ability bar includes Liquid Frost.
            0xcdda_6eae_f770_5a16,
        ),
        (
            HeroId::BLOODSEEKER,
            Some(AbilityId::BLOOD_RITE),
            // Blood Rite publishes its active ground zone in WorldView.ground_zones.
            0xe228_956d_b854_5766,
        ),
        (
            HeroId::LESHRAC,
            Some(AbilityId::SPLIT_EARTH),
            // Split Earth stun duration is 1.7s (51 ticks) in Dota 7.42a, projects its initial
            // delayed blast as a ground zone in WorldView.ground_zones, and emits
            // EventKind::Landed on detonation.
            0x9d96_1757_b884_5953,
        ),
        (
            HeroId::ANCIENT_APPARITION,
            Some(AbilityId::ICE_VORTEX),
            // Ice Vortex no longer drags enemies in Dota 7.42a. Its burn beats every 1.0s (30 ticks),
            // counted from when its debuff was first worn; folded Bone Chill carries a stable key
            // and the active vortex projects as a visible zone to whoever sees it.
            0xc9c9_a850_08ef_d5fb,
        ),
        (
            HeroId::SVEN,
            None,
            // BackpackView.used marks the Meteor Hammer, which its hero has held, and its burn
            // projects live `modifier_item_meteor_hammer_burn` (`EffectId(1125)`).
            0x1ec2_6098_0672_63dd,
        ),
    ];
    let actual = cases.map(|(hero, ability, _)| migrated_effect_stream(hero, ability));
    assert_eq!(
        actual,
        cases.map(|(_, _, expected)| expected),
        "encoded effect gameplay streams"
    );
}

fn migrated_effect_stream(hero: HeroId, ability: Option<AbilityId>) -> u64 {
    let mut fixture = HeroTestFixture::new(hero, 300);
    for unit in [fixture.hero, fixture.foe] {
        fixture.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(200)),
        );
    }
    let target = Target::Pos(fixture.pos(fixture.foe));
    let order = if let Some(ability) = ability {
        let skills: Vec<_> = fixture
            .world
            .abilities
            .get(fixture.hero)
            .unwrap()
            .slots
            .iter()
            .map(|slot| if slot.id == ability { 1 } else { slot.level })
            .collect();
        fixture.set_level_and_skills(fixture.hero, 18, skills);
        Order::Cast {
            slot: fixture.projected_slot(ability),
            target,
        }
    } else {
        hand_item(&mut fixture.world, fixture.hero, ItemId::METEOR_HAMMER, 1);
        Order::Use {
            slot: ItemSlot::of::<0>(),
            target,
        }
    };
    fixture.world.settle();

    let hp = fixture.hp(fixture.foe);
    let mut digest = Fnv::new();
    let mut saw_record = false;
    let mut commands: &[TrustedCommand] = &[Command::unit(
        SlotId::of::<0>(),
        None,
        order,
        dotaoss_proto::QueueMode::Now,
        0,
    )
    .into()][..];
    for _ in 0..120 {
        let events = fixture.world.advance_trusted(commands);
        assert!(fixture.world.refused.is_empty(), "{order:?} was refused");
        commands = &[];
        saw_record |= !fixture.world.owned_effects.is_idle();
        let view = fixture.world.view(Team::Radiant);
        fold_gameplay_frame(
            &mut digest,
            &ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
                view.tick,
                Team::Radiant,
                view,
                crate::game::perspective::visible_events(&events, Some(Team::Radiant)),
                Vec::new(),
            ))),
        );
    }
    assert!(saw_record, "{hero:?} {order:?} must register an effect");
    assert!(
        fixture.hp(fixture.foe) < hp,
        "{hero:?} {order:?} must damage its target"
    );
    digest.done()
}

fn fold_gameplay_frame(digest: &mut Fnv, message: &ServerMsg) {
    for byte in encode_frame_to_vec(message).expect("test message fits a frame") {
        digest.u8(byte);
    }
}

fn units(value: i32) -> Fixed {
    Fixed::from_int(value)
}

fn mover(entity: Entity, at: Vec2, kind: OwnedMoverKind) -> OwnedMover {
    OwnedMover {
        entity,
        pos: at,
        dir: Angle { brads: 0 },
        speed: units(10 * dotaoss_core::rules::TICKS_PER_SECOND as i32),
        distance_left: units(30),
        width: units(3),
        hit: Vec::new(),
        kind,
        on_hit: None,
    }
}

#[test]
fn linear_curved_and_homing_movers_step_in_fixed_point_and_expire() {
    let mut fixture = HeroTestFixture::new(HeroId::LION, 20);
    let world = &mut fixture.world;
    let linear = world.spawn();
    let curved = world.spawn();
    let homing = world.spawn();
    let at = fixture.mid;
    for (entity, kind) in [
        (linear, OwnedMoverKind::Linear),
        (
            curved,
            OwnedMoverKind::Curved {
                turn_per_tick: 16384,
            },
        ),
        (
            homing,
            OwnedMoverKind::Homing {
                target: fixture.foe,
            },
        ),
    ] {
        register(
            world,
            fixture.hero,
            POLICY,
            OwnedEffect::Mover(mover(entity, at, kind)),
        );
    }
    world.tick_owned_effects();
    assert_eq!(world.pos(linear), Some(at + Vec2::from_ints(10, 0)));
    assert_eq!(world.pos(curved), Some(at + Vec2::from_ints(0, 10)));
    assert_eq!(world.pos(homing), Some(at + Vec2::from_ints(10, 0)));
    world.tick_owned_effects();
    assert!(!world.entities.contains(homing));
    assert_eq!(world.pos(curved), Some(at + Vec2::from_ints(-10, 10)));
    world.tick_owned_effects();
    assert!(!world.entities.contains(linear));
    assert!(!world.entities.contains(curved));
    assert!(world.owned_effects.is_idle());
}

/// Two movers of the hero's that chase the foe: the second ends with whom it chases.
fn chase(fixture: &mut HeroTestFixture) -> [Entity; 2] {
    let foe = fixture.foe;
    chase_unit(fixture, foe)
}

fn chase_unit(fixture: &mut HeroTestFixture, target: Entity) -> [Entity; 2] {
    [POLICY, POLICY.or_anchor_death()].map(|policy| {
        let entity = fixture.world.spawn();
        let at = fixture.mid - Vec2::from_ints(5_000, 0);
        let chasing = mover(entity, at, OwnedMoverKind::Homing { target });
        let owner = fixture.hero;
        register(
            &mut fixture.world,
            owner,
            policy,
            OwnedEffect::Mover(chasing),
        );
        entity
    })
}

fn bring_down(fixture: &mut HeroTestFixture, unit: Entity) {
    let hero = Some(fixture.hero);
    fixture
        .world
        .push_hit(hero, unit, 100_000, DamageKind::Pure, None);
    fixture.step(1);
    assert!(!fixture.world.alive(unit));
}

#[test]
fn an_effect_ends_with_whom_it_hangs_on_where_its_policy_says_so() {
    let mut fixture = HeroTestFixture::new(HeroId::LION, 20);
    let [follows, ends] = chase(&mut fixture);
    let foe = fixture.foe;
    bring_down(&mut fixture, foe);
    assert!(fixture.world.entities.contains(follows));
    assert!(!fixture.world.entities.contains(ends));
}

#[test]
fn an_effect_ends_with_whom_it_hangs_on_though_an_aegis_raises_it() {
    let mut fixture = HeroTestFixture::new(HeroId::LION, 20);
    let foe = fixture.foe;
    hand_item(&mut fixture.world, foe, ItemId::AEGIS, 1);
    let [follows, ends] = chase(&mut fixture);
    bring_down(&mut fixture, foe);
    let rising = |seat: &crate::game::Seat| seat.reincarnating_at.is_some();
    assert!(fixture.world.seats.iter().any(rising));
    assert!(fixture.world.entities.contains(follows));
    assert!(!fixture.world.entities.contains(ends));
}

#[test]
fn an_effect_ends_with_whom_it_hangs_on_when_wraith_king_lays_himself_down() {
    let mut fixture = wraith_king();
    let king = fixture.hero;
    let [follows, ends] = chase_unit(&mut fixture, king);
    fixture.world.finish_wk_reincarnation_cast(king, 0);
    assert!(fixture.world.seats[0].reincarnating_at.is_some());
    assert!(fixture.world.entities.contains(follows));
    assert!(!fixture.world.entities.contains(ends));
}

/// Two clones of the foe's: the three live and die together.
fn link_clones(fixture: &mut HeroTestFixture) -> [Entity; 2] {
    let main = fixture.foe;
    let at = fixture.pos(main);
    let clones = [0, 1].map(|clone_index| {
        let clone = fixture
            .world
            .spawn_hero(Team::Dire, at, SlotId::of::<1>(), HeroId::PUDGE);
        let role = HeroBodyRole::MeepoClone { main, clone_index };
        assert!(fixture.world.set_hero_body_role(clone, role));
        clone
    });
    fixture.world.settle();
    let members = clones.to_vec();
    assert!(
        fixture
            .world
            .register_linked_death(4, DeathGroup { main, members })
    );
    clones
}

#[test]
fn an_effect_ends_with_every_body_that_falls_with_the_one_struck_down() {
    let mut fixture = HeroTestFixture::new(HeroId::LION, 20);
    let [struck, other] = link_clones(&mut fixture);
    let bodies = [struck, fixture.foe, other];
    let hung = bodies.map(|body| chase_unit(&mut fixture, body)[1]);
    let hero = Some(fixture.hero);
    fixture.world.health.get_mut(struck).expect("alive").hp = Fixed::ZERO;
    let mut events = Vec::new();
    fixture.world.bury(vec![(struck, hero)], &mut events);
    for (body, effect) in ["struck", "main", "other"].iter().zip(hung) {
        assert!(!fixture.world.entities.contains(effect), "{body}");
    }
}

#[test]
fn an_effect_outlives_its_owner_where_only_the_death_of_its_anchor_ends_it() {
    let mut fixture = HeroTestFixture::new(HeroId::LION, 20);
    let movers = chase(&mut fixture);
    let hero = fixture.hero;
    bring_down(&mut fixture, hero);
    assert!(
        movers
            .iter()
            .all(|&mover| fixture.world.entities.contains(mover))
    );
}

#[test]
fn movers_pulse_once_per_contact_before_zones_and_timers_in_fifo_order() {
    let mut fixture = HeroTestFixture::new(HeroId::LION, 20);
    let world = &mut fixture.world;
    let owner = fixture.hero;
    let foe = fixture.foe;
    let center = fixture.mid;
    let hit = |amount| {
        Hit::spell_damage(
            Some(owner),
            dotaoss_core::Credit::World,
            foe,
            amount,
            DamageKind::Pure,
        )
        .at_share(10_000)
    };
    let entity = world.spawn();
    let mut traveling = mover(entity, center, OwnedMoverKind::Linear);
    traveling.on_hit = Some(hit(1));
    register(world, owner, POLICY, OwnedEffect::Mover(traveling));

    let zone = world.spawn();
    register(
        world,
        owner,
        POLICY,
        OwnedEffect::Zone(OwnedZone {
            entity: zone,
            center,
            radius: units(100),
            // The foe's centre is 20 units away and its hull overlaps the ring.
            inner_radius: units(25),
            remaining_ticks: 3,
            interval_ticks: 2,
            next_tick_in: 1,
            vision_radius: 500,
            pulse: Some(hit(2)),
        }),
    );
    let fires_at = world.tick;
    for amount in [3, 4] {
        let entity = world.spawn();
        register(
            world,
            owner,
            POLICY,
            OwnedEffect::Lifetime(OwnedLifetime {
                entity,
                fires_at,
                on_fire: Some(hit(amount)),
            }),
        );
    }
    assert_eq!(
        world.owned_zone_sights().collect::<Vec<_>>(),
        [(Team::Radiant, center, 500, false)]
    );
    world.tick_owned_effects();
    assert_eq!(
        world
            .hits
            .drain(..)
            .map(|hit| hit.amount)
            .collect::<Vec<_>>(),
        [1, 2, 3, 4].map(dotaoss_core::Damage::whole)
    );
    world.tick_owned_effects();
    assert!(world.hits.is_empty());
    world.tick_owned_effects();
    assert_eq!(world.hits.pop_front().unwrap().amount, 2.into());
    assert!(world.hits.is_empty());
    assert!(world.owned_effects.is_idle());
    assert_eq!(world.owned_zone_sights().count(), 0);
}

#[test]
fn mover_stops_recording_contacts_at_the_cap() {
    let mut fixture = HeroTestFixture::new(HeroId::LION, 20);
    let second = fixture.spawn_seated(2, Team::Dire, HeroId::SVEN, (20, 5));
    let world = &mut fixture.world;
    let entity = world.spawn();
    let mut traveling = mover(entity, fixture.mid, OwnedMoverKind::Linear);
    traveling.hit = (1..MAX_CONTACTS).map(|_| world.spawn()).collect();
    traveling.on_hit = Some(
        Hit::spell_damage(
            Some(fixture.hero),
            dotaoss_core::Credit::World,
            fixture.foe,
            1,
            DamageKind::Pure,
        )
        .at_share(10_000),
    );
    let mut control = world.clone();
    let mut without_prior_contacts = traveling.clone();
    without_prior_contacts.hit.clear();
    register(
        &mut control,
        fixture.hero,
        POLICY,
        OwnedEffect::Mover(without_prior_contacts),
    );
    control.tick_owned_effects();
    assert_eq!(
        control
            .hits
            .iter()
            .map(|hit| hit.target)
            .collect::<Vec<_>>(),
        [fixture.foe, second]
    );

    register(world, fixture.hero, POLICY, OwnedEffect::Mover(traveling));
    world.tick_owned_effects();
    assert_eq!(world.hits.pop_front().unwrap().target, fixture.foe);
    assert!(world.hits.is_empty());
    world.tick_owned_effects();
    assert!(world.hits.is_empty());
}

#[test]
fn runtime_is_idle_only_with_all_registries_empty_and_hashes_no_bytes_then() {
    let mut world = World::new(&crate::KITS);
    let owner = world.spawn();
    let entity = world.spawn();
    let unregistered_hash = world.hash();
    let idle = OwnedEffectRuntime::default();
    let hash = |runtime: &OwnedEffectRuntime| {
        let mut fnv = Fnv::new();
        runtime.state_hash(&mut fnv);
        fnv.done()
    };
    assert!(idle.is_idle());
    assert_eq!(hash(&idle), Fnv::new().done());
    assert_ne!(hash(&idle), hash(&OwnedEffectRuntime::high()));
    for effect in [
        OwnedEffect::Mover(mover(entity, Vec2::ZERO, OwnedMoverKind::Linear)),
        OwnedEffect::Zone(OwnedZone {
            entity,
            center: Vec2::ZERO,
            radius: units(1),
            inner_radius: Fixed::ZERO,
            remaining_ticks: 1,
            interval_ticks: 1,
            next_tick_in: 1,
            vision_radius: 0,
            pulse: None,
        }),
        OwnedEffect::Lifetime(OwnedLifetime {
            entity,
            fires_at: 1,
            on_fire: None,
        }),
    ] {
        register(&mut world, owner, POLICY, effect);
        assert!(!world.owned_effects.is_idle());
        assert_ne!(world.hash(), unregistered_hash);
        world.owned_effects.reset();
        assert_eq!(world.hash(), unregistered_hash);
    }
}
