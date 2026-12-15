//! The world fingerprint and the match randomness it covers.

use crate::game::{MatchRng, PseudoRandom, Purpose, World};

#[test]
fn global_random_streams_advance_between_draws() {
    let mut rng = MatchRng::new(&[7; 32], 11);
    let first = rng.global(Purpose::Wave).next_u32();
    let second = rng.global(Purpose::Wave).next_u32();

    assert_ne!(
        first, second,
        "a global stream must not restart for every draw"
    );
}

#[test]
fn world_hash_changes_when_hidden_random_state_advances() {
    let mut world = World::new();
    let before = world.hash();
    world.rng.global(Purpose::Wave).next_u32();
    assert_ne!(world.hash(), before);
}

#[test]
fn world_hash_changes_when_an_evasion_sequence_advances() {
    let mut world = World::new();
    let entity = world.spawn();
    let stream = world
        .rng
        .for_unit(Purpose::Evasion, crate::game::wire_id(entity), 1);
    world.prd.insert(
        entity,
        crate::game::PrdBank {
            evasion: Some(PseudoRandom::new(stream)),
            ..Default::default()
        },
    );
    let before = world.hash();
    world
        .prd
        .get_mut(entity)
        .and_then(|bank| bank.evasion.as_mut())
        .expect("sequence")
        .roll(dotaoss_core::rules::UPHILL_MISS);
    assert_ne!(world.hash(), before);
}

#[test]
fn modifier_kind_hash_tags_do_not_collide() {
    use std::collections::BTreeSet;

    use dotaoss_core::ModifierKind;

    let mut tags = BTreeSet::new();
    for &(name, tag) in ModifierKind::HASH_TAG_TABLE {
        assert_ne!(tag, 0, "ModifierKind::{name} must have a non-zero hash tag");
        assert!(
            tags.insert(tag),
            "duplicate ModifierKind hash tag {tag} for {name}"
        );
    }
    assert_eq!(tags.len(), ModifierKind::HASH_TAG_TABLE.len());
    assert_ne!(ModifierKind::Phased.hash_tag(), 0);
}

#[test]
fn state_hash_distinguishes_relocated_item_prd_streams() {
    use dotaoss_core::{DOTA_ID, rules};
    use dotaoss_proto::{
        Cheat, EntityId, EventKind, HeroId, ItemId, ItemSlot, Order, OutgoingOrder, Pick,
        RulePreset, ServerMsg, SlotId, Target, Team, Vec2,
    };

    use crate::game::OrderDelay;
    use crate::local::LocalMatch;

    const WEST: Vec2 = Vec2::from_ints(8000, 5000);
    const FAR_FOG: Vec2 = Vec2::from_ints(2000, 14000);
    const SECOND: u32 = rules::TICKS_PER_SECOND;

    let mut found = None;
    for seed_byte in 1u8..32 {
        let make_world = || {
            let mut cfg = super::support::config_with_rules(DOTA_ID, RulePreset::Default);
            cfg.cheats = true;
            cfg.master_key = [seed_byte; 32];
            cfg.immortal_heroes = true;
            cfg.picks = vec![
                Pick {
                    slot: SlotId(0),
                    team: Team::Radiant,
                    hero: HeroId::SHADOW_FIEND,
                },
                Pick {
                    slot: SlotId(1),
                    team: Team::Dire,
                    hero: HeroId::SHADOW_FIEND,
                },
            ];
            let (mut local, _) =
                LocalMatch::new(&cfg, &[OrderDelay::NONE, OrderDelay::NONE]).expect("match");
            let setup = [
                OutgoingOrder {
                    seq: 1,
                    seen: dotaoss_proto::Tick::ZERO,
                    unit: None,
                    order: Order::Cheat {
                        cheat: Cheat::CreepSpawning { on: false },
                    },
                    queue: false,
                },
                OutgoingOrder {
                    seq: 2,
                    seen: dotaoss_proto::Tick::ZERO,
                    unit: None,
                    order: Order::Cheat {
                        cheat: Cheat::Teleport { at: WEST },
                    },
                    queue: false,
                },
                OutgoingOrder {
                    seq: 3,
                    seen: dotaoss_proto::Tick::ZERO,
                    unit: None,
                    order: Order::Cheat {
                        cheat: Cheat::Item {
                            item: ItemId::CRYSTALYS,
                        },
                    },
                    queue: false,
                },
            ];
            let dire_tp = [OutgoingOrder {
                seq: 1,
                seen: dotaoss_proto::Tick::ZERO,
                unit: None,
                order: Order::Cheat {
                    cheat: Cheat::Teleport { at: FAR_FOG },
                },
                queue: false,
            }];
            let _ = local.step(&[&setup, &dire_tp]).unwrap();
            for _ in 0..(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2) {
                let _ = local.step(&[&[], &[]]).unwrap();
            }
            local
        };

        let mut a = make_world();
        let mut a_ctrl = make_world();
        let mut b = make_world();

        let bring_dire_in = |m: &mut LocalMatch| {
            let tp = [OutgoingOrder {
                seq: m.tick(),
                seen: dotaoss_proto::Tick::new(m.tick()),
                unit: None,
                order: Order::Cheat {
                    cheat: Cheat::Teleport {
                        at: WEST + Vec2::from_ints(120, 0),
                    },
                },
                queue: false,
            }];
            let _ = m.step(&[&[], &tp]).unwrap();
        };

        let step_attack_until_hit = |m: &mut LocalMatch| -> bool {
            let dire_h = m.handle_of(0, m.hero_of(1).unwrap()).unwrap();
            let atk = [OutgoingOrder {
                seq: m.tick(),
                seen: dotaoss_proto::Tick::new(m.tick()),
                unit: None,
                order: Order::Attack {
                    target: Target::Unit(dire_h),
                },
                queue: false,
            }];
            let mut streams = m.step(&[&atk, &[]]).unwrap();
            for _ in 0..(3 * SECOND) {
                let landed = streams[0].iter().any(|msg| {
                    matches!(msg, ServerMsg::Tick(record) if record.events.iter().any(|e| matches!(e, EventKind::Damaged { target, inflictor: None, .. } if *target == dire_h)))
                });
                if landed {
                    let crit = streams[0].iter().any(|msg| {
                        matches!(msg, ServerMsg::Tick(record) if record.events.iter().any(|e| matches!(e, EventKind::Damaged { target, critical: true, .. } if *target == dire_h)))
                    });
                    let stop = [OutgoingOrder {
                        seq: m.tick(),
                        seen: dotaoss_proto::Tick::new(m.tick()),
                        unit: None,
                        order: Order::Move {
                            target: Target::None,
                        },
                        queue: false,
                    }];
                    let _ = m.step(&[&stop, &[]]).unwrap();
                    return !crit;
                }
                streams = m.step(&[&[], &[]]).unwrap();
            }
            false
        };

        let swap01 = |m: &mut LocalMatch| {
            let sw = [OutgoingOrder {
                seq: m.tick(),
                seen: dotaoss_proto::Tick::new(m.tick()),
                unit: None,
                order: Order::Swap {
                    from: ItemSlot(0),
                    to: ItemSlot(1),
                },
                queue: false,
            }];
            let _ = m.step(&[&sw, &[]]).unwrap();
        };

        let _ = a.step(&[&[], &[]]).unwrap();
        bring_dire_in(&mut a);
        let a_miss1 = step_attack_until_hit(&mut a);
        swap01(&mut a);
        let a_miss2 = step_attack_until_hit(&mut a);

        let _ = a_ctrl.step(&[&[], &[]]).unwrap();
        bring_dire_in(&mut a_ctrl);
        let ctrl_miss1 = step_attack_until_hit(&mut a_ctrl);
        swap01(&mut a_ctrl);
        let ctrl_miss2 = step_attack_until_hit(&mut a_ctrl);

        swap01(&mut b);
        bring_dire_in(&mut b);
        let b_miss1 = step_attack_until_hit(&mut b);
        let _ = b.step(&[&[], &[]]).unwrap();
        let b_miss2 = step_attack_until_hit(&mut b);

        for _ in 0..(2 * SECOND) {
            let _ = a.step(&[&[], &[]]).unwrap();
            let _ = a_ctrl.step(&[&[], &[]]).unwrap();
            let _ = b.step(&[&[], &[]]).unwrap();
        }

        if a_miss1
            && a_miss2
            && ctrl_miss1
            && ctrl_miss2
            && b_miss1
            && b_miss2
            && a.tick() == b.tick()
        {
            found = Some((a, a_ctrl, b));
            break;
        }
    }

    let (mut a, mut a_ctrl, mut b) =
        found.expect("setup precondition: matching post-swap draw/miss counts");
    assert_eq!(a.world().hash(), a_ctrl.world().hash());
    assert_ne!(
        a.world().hash(),
        b.world().hash(),
        "relocated item PRD stream (slot 0 -> slot 1) must hash distinctly from a stream opened in slot 1"
    );

    let dire_a = a.handle_of(0, a.hero_of(1).unwrap()).unwrap();
    let dire_ctrl = a_ctrl.handle_of(0, a_ctrl.hero_of(1).unwrap()).unwrap();
    let dire_b = b.handle_of(0, b.hero_of(1).unwrap()).unwrap();
    let issue_attack = |m: &mut LocalMatch, target: EntityId| {
        let atk = [OutgoingOrder {
            seq: m.tick(),
            seen: dotaoss_proto::Tick::new(m.tick()),
            unit: None,
            order: Order::Attack {
                target: Target::Unit(target),
            },
            queue: false,
        }];
        let _ = m.step(&[&atk, &[]]).unwrap();
    };
    issue_attack(&mut a, dire_a);
    issue_attack(&mut a_ctrl, dire_ctrl);
    issue_attack(&mut b, dire_b);

    let mut post_hits_a = 0u32;
    let mut crit_diverged = false;
    for step in 0..(30 * SECOND) {
        let sa = a.step(&[&[], &[]]).unwrap();
        let _ = a_ctrl.step(&[&[], &[]]).unwrap();
        let sb = b.step(&[&[], &[]]).unwrap();
        assert_eq!(
            a.world().hash(),
            a_ctrl.world().hash(),
            "identical-seed control diverged from world A at tick +{step}"
        );
        let crit_in = |stream: &[ServerMsg], target_h: EntityId| -> Option<bool> {
            stream.iter().find_map(|msg| match msg {
                ServerMsg::Tick(record) => record.events.iter().find_map(|e| match e {
                    EventKind::Damaged {
                        target,
                        inflictor: None,
                        critical,
                        ..
                    } if *target == target_h => Some(*critical),
                    _ => None,
                }),
                _ => None,
            })
        };
        if let Some(crit_a) = crit_in(&sa[0], dire_a) {
            post_hits_a += 1;
            if crit_in(&sb[0], dire_b) != Some(crit_a) {
                crit_diverged = true;
            }
        }
    }
    assert!(post_hits_a >= 10);
    assert!(crit_diverged);
}
