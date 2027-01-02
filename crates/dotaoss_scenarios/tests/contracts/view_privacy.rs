//! Protocol-only E2E tests for view-contract privacy & legality parity:
//! full 27-order x 11-control legality parity, cross-team illusion ownership,
//! fog-of-war byte-identity & Infest privacy, all 22 hidden-body mechanics,
//! offensive/reactive/fogged `ItemProc` events with replay parity, and order-legality edge cases.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::admission::{Facts, UnknownReason, Verdict};
use dotaoss_core::projection::SideProjector;
use dotaoss_core::{DOTA_ID, NeutralKind, RuneSpotKind, map_of, rules};
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, ActivityFlags, AggroView, Cheat, ControlKind as Ck, DamageKind,
    EffectId as Ef, EffectView, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot,
    Order, RejectReason as Rj, RulePreset, RuneKind, ServerMsg, SlotId, StatusFlags as Sf,
    TalentSlot, Target, Team, UnitKind as Uk, UpgradeKind, Vec2, WorldView, encode_frame_to_vec,
};
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, ScenarioBuilder, Seat, SeatHandle, TestServer, arena_east,
    item, neutral_tier_of, offset,
};

const MID: Vec2 = Vec2::from_ints(7500, 7500);
const FAR_FOG: Vec2 = Vec2::from_ints(2000, 14000);

fn snapshot_bytes(s: &TestServer, seat: SeatHandle) -> Vec<u8> {
    let view = s.view_of(seat).as_view().clone();
    let team = view.viewer.unwrap_or(Team::Radiant);
    encode_frame_to_vec(&ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
        view.tick,
        team,
        view,
        Vec::new(),
        Vec::new(),
    ))))
    .expect("encode snapshot")
}

// =========================================================================
// 1. Control Table (all 27 Order variants x 11 control states x queued)
// =========================================================================

const ORDER_KINDS: usize = 21;
const SEAT_ORDER_KINDS: usize = 4;

const fn order_kind(order: &Order) -> usize {
    match order {
        Order::Move { .. } => 0,
        Order::MoveDirection { .. } => 1,
        Order::Patrol { .. } => 2,
        Order::Attack { .. } => 3,
        Order::Cast { .. } => 4,
        Order::Use { .. } => 5,
        Order::Put { .. } => 6,
        Order::Take { .. } => 7,
        Order::Learn { .. } => 8,
        Order::LearnTalent { .. } => 9,
        Order::LearnAttributeBonus => 10,
        Order::Buy { .. } => 11,
        Order::Sell { .. } => 12,
        Order::Swap { .. } => 13,
        Order::SwitchWard { .. } => 14,
        Order::ToggleAuto { .. } => 15,
        Order::Disassemble { .. } => 16,
        Order::SetCombineLock { .. } => 17,
        Order::ConsumeEdda { .. } => 18,
        Order::CraftNeutral { .. } => 19,
        Order::ChooseUpgrade { .. } => 20,
    }
}

const fn seat_order_kind(order: &dotaoss_proto::SeatOrder) -> usize {
    match order {
        dotaoss_proto::SeatOrder::Glyph => 0,
        dotaoss_proto::SeatOrder::Buyback => 1,
        dotaoss_proto::SeatOrder::Scan { .. } => 2,
        dotaoss_proto::SeatOrder::EjectFromStash { .. } => 3,
    }
}

#[test]
fn control_table_all_27_orders_across_11_control_states() {
    #[derive(Clone, Copy)]
    enum Ctrl {
        Clear,
        Dead,
        Ctl(Ck),
        Fear,
        Taunt,
        Mute,
        Hex,
        Leash,
    }
    let sheep = item("item_sheepstick");
    let states = [
        (Ctrl::Clear, HeroId::AXE),
        (Ctrl::Dead, HeroId::AXE),
        (Ctrl::Ctl(Ck::Stun), HeroId::AXE),
        (Ctrl::Fear, HeroId::LONE_DRUID),
        (Ctrl::Taunt, HeroId::AXE),
        (Ctrl::Ctl(Ck::Silence), HeroId::AXE),
        (Ctrl::Mute, HeroId::DISRUPTOR),
        (Ctrl::Hex, HeroId::AXE),
        (Ctrl::Ctl(Ck::Root), HeroId::AXE),
        (Ctrl::Ctl(Ck::Disarm), HeroId::AXE),
        (Ctrl::Leash, HeroId::PUCK),
    ];

    let mut covered = [false; ORDER_KINDS];
    let mut decided = 0usize;
    let (s0, s4, t0) = (
        AbilitySlot::of::<0>(),
        AbilitySlot::of::<4>(),
        TalentSlot::of::<0>(),
    );
    let stash0 = ItemSlot::new(dotaoss_core::BAG_SLOTS as u8).expect("slot");

    for (ctrl, foe_hero) in states {
        let (mut s, [pudge, am, foe]) = solo_arena([
            lvl18(Team::Radiant, HeroId::PUDGE, 0).items([
                ItemId::MANGO,
                ItemId::TANGO,
                ItemId::IRON_BRANCH,
            ]),
            lvl18(Team::Radiant, HeroId::ANTIMAGE, 110).item(ItemId::IRON_BRANCH),
            lvl18(Team::Dire, foe_hero, 220),
        ]);
        for seat in [pudge, am] {
            let at = s.view(seat).pos;
            s.hero(seat).put_item(ItemId::IRON_BRANCH, at);
        }
        s.hero(pudge).buy(ItemId::CIRCLET);
        s.wait_until(2.s(), "Circlet in stash", |s| {
            s.player(pudge).stash_slot_of(ItemId::CIRCLET).is_some()
        });

        let foe_id = s.entity_of(pudge, foe).unwrap();
        let (own_pos, am_pos) = (s.view(pudge).pos, s.seen_hero(pudge, am).pos);
        let loot_near = |pos: Vec2| {
            s.view_of(pudge)
                .loot
                .iter()
                .min_by_key(|l| l.pos.distance_squared(pos))
                .unwrap()
                .id
        };
        let (own_loot, mate_loot) = (loot_near(own_pos), loot_near(am_pos));
        let (hook, rot, dismember) = (
            s.view(pudge).ability_slot(Ab::MEAT_HOOK),
            s.view(pudge).ability_slot(Ab::ROT),
            s.view(pudge).ability_slot(Ab::DISMEMBER),
        );
        let (mango, tango) = (
            s.view(pudge).item_slot(ItemId::MANGO),
            s.view(pudge).item_slot(ItemId::TANGO),
        );

        match ctrl {
            Ctrl::Clear => {}
            Ctrl::Dead => {
                s.hero(pudge).suicide();
            }
            Ctrl::Ctl(ck) => {
                s.hero(pudge).control(pudge, ck, 20.s());
            }
            Ctrl::Fear => {
                s.hero(foe).cast(Ab::LONE_DRUID_SAVAGE_ROAR);
                s.wait_status(pudge, Sf::FEARED);
            }
            Ctrl::Taunt => {
                s.hero(foe).cast(Ab::BERSERKERS_CALL);
                s.wait_effect(pudge, Ef::BERSERKERS_CALL);
            }
            Ctrl::Mute => {
                s.hero(foe).scepter().cast_on(Ab::STATIC_STORM, own_pos);
                s.wait_status(pudge, Sf::MUTED);
            }
            Ctrl::Hex => {
                s.hero(foe).item(sheep).use_item_on(sheep, pudge);
                s.wait_status(pudge, Sf::HEXED);
            }
            Ctrl::Leash => {
                s.hero(foe).cast_on(Ab::DREAM_COIL, own_pos);
                s.wait_until(3.s(), "Dream Coil leashes without stun", |s| {
                    let u = s.view(pudge);
                    u.has_effect(Ef::DREAM_COIL) && !u.is_stunned()
                });
            }
        }

        let (t_mid, t_foe, t_none) = (Target::Pos(MID), Target::Unit(foe_id), Target::None);
        let cast = |slot, target| Order::Cast { slot, target };
        let use_ = |slot, target| Order::Use { slot, target };
        let swap = |from, to| Order::Swap { from, to };
        let lock = |slot, locked| Order::SetCombineLock { slot, locked };
        let upg = |upgrade, option: u8| Order::ChooseUpgrade {
            upgrade,
            option: core::num::NonZeroU8::new(option).expect("nonzero"),
        };
        let craft = |artifact, enchantment| Order::CraftNeutral {
            artifact: dotaoss_proto::ArtifactIndex::new(artifact).expect("artifact < 8"),
            enchantment: dotaoss_proto::EnchantmentIndex::new(enchantment)
                .expect("enchantment < 8"),
        };
        let buy = |item| Order::Buy { item };
        let mut seat_covered = [false; SEAT_ORDER_KINDS];
        let check_seat = |order: dotaoss_proto::SeatOrder,
                          exact: bool,
                          seat_covered: &mut [bool; SEAT_ORDER_KINDS],
                          decided: &mut usize| {
            seat_covered[seat_order_kind(&order)] = true;
            let v = if exact {
                s.assert_exact_seat_parity(pudge, order)
            } else {
                s.assert_seat_order_parity(pudge, order)
            };
            if !matches!(v, Verdict::Unknown(_)) {
                *decided += 1;
            }
        };
        let check_cheat = |cheat: Cheat, decided: &mut usize| {
            let v = s.assert_cheat_parity(pudge, None, cheat);
            if !matches!(v, Verdict::Unknown(_)) {
                *decided += 1;
            }
        };
        let mut check = |order: Order, exact: bool| {
            covered[order_kind(&order)] = true;
            for queue in [
                dotaoss_proto::QueueMode::Now,
                dotaoss_proto::QueueMode::Append,
                dotaoss_proto::QueueMode::ReplaceQueued,
            ] {
                let v = if exact {
                    s.assert_exact_parity(pudge, None, order, queue)
                } else {
                    s.assert_order_parity_queued(pudge, None, order, queue)
                };
                if !matches!(v, Verdict::Unknown(_)) {
                    decided += 1;
                }
            }
        };
        check(
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(MID),
            },
            true,
        );
        check(
            Order::Move {
                target: dotaoss_proto::NavTarget::Unit(foe_id),
            },
            true,
        );
        check(Order::MoveDirection { toward: MID }, true);
        check(Order::Patrol { to: MID }, true);
        check(
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Pos(MID),
            },
            true,
        );
        check(
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(foe_id),
            },
            true,
        );
        check(
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(mate_loot),
            },
            false,
        );
        check(
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(own_loot),
            },
            false,
        );
        check(cast(hook, t_mid), false);
        check(cast(rot, t_none), false);
        check(cast(dismember, t_foe), false);
        check(use_(mango, t_none), false);
        check(
            Order::Put {
                slot: tango,
                target: dotaoss_proto::PutTarget::None,
            },
            true,
        );
        check(
            Order::Take {
                target: dotaoss_proto::TakeTarget(own_loot),
            },
            false,
        );
        check(Order::Learn { slot: s4 }, false);
        check(Order::LearnTalent { talent: t0 }, false);
        check(Order::LearnAttributeBonus, false);
        check(buy(ItemId::TANGO), false);
        check(Order::Sell { slot: tango }, false);
        check(swap(mango, tango), false);
        check(Order::SwitchWard { slot: tango }, false);
        check(Order::ToggleAuto { slot: rot }, false);
        check(Order::Disassemble { slot: tango }, false);
        check(lock(tango, true), false);
        check(Order::ConsumeEdda { slot: s0 }, false);
        check(upg(UpgradeKind::Shard, 1), false);
        check(craft(0, 0), false);
        check_seat(
            dotaoss_proto::SeatOrder::EjectFromStash {
                slot: dotaoss_proto::StashSlot::from_item_slot(stash0).expect("stash slot"),
            },
            true,
            &mut seat_covered,
            &mut decided,
        );
        check_seat(
            dotaoss_proto::SeatOrder::Glyph,
            false,
            &mut seat_covered,
            &mut decided,
        );
        check_seat(
            dotaoss_proto::SeatOrder::Scan {
                at: dotaoss_proto::MapPos::clamped(MID),
            },
            false,
            &mut seat_covered,
            &mut decided,
        );
        check_seat(
            dotaoss_proto::SeatOrder::Buyback,
            false,
            &mut seat_covered,
            &mut decided,
        );
        check_cheat(
            Cheat::Gold {
                amount: dotaoss_proto::CheatGold::of::<1>(),
            },
            &mut decided,
        );
        assert!(
            seat_covered.iter().all(|&c| c),
            "all 4 SeatOrder variants covered"
        );
    }
    assert!(covered.iter().all(|&c| c), "all 21 Order variants covered");
    assert!(decided > 300, "decided only {decided} cells");
}

#[test]
fn control_table_solo_loot_attack_parity() {
    let (mut s, [p, a]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).at(MID).item(ItemId::IRON_BRANCH),
        Seat::dire(HeroId::AXE)
            .at(offset(MID, 110, 0))
            .item(ItemId::IRON_BRANCH),
    ])
    .preset(RulePreset::SoloMid)
    .build();
    for seat in [p, a] {
        let at = s.view(seat).pos;
        s.hero(seat).put_item(ItemId::IRON_BRANCH, at);
    }
    s.wait_until(2.s(), "both branches on ground", |s| {
        s.view_of(p).loot.len() == 2
    });
    let loot_ids: Vec<EntityId> = s.view_of(p).loot.iter().map(|l| l.id).collect();
    for id in loot_ids {
        assert_eq!(
            s.assert_exact_parity(
                p,
                None,
                Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(id)
                },
                dotaoss_proto::QueueMode::Now
            ),
            Verdict::Legal
        );
    }
}

// =========================================================================
// 2. Cross-Team Illusions (Disruption, Reflection, Wall of Replica, Dark Portrait)
// =========================================================================

fn copy_owners(v: &WorldView, hero: HeroId, real: Option<EntityId>) -> Vec<Option<SlotId>> {
    v.units
        .iter()
        .filter(|u| {
            u.kind == Uk::Hero
                && u.hero == Some(hero)
                && u.team == Team::Radiant
                && Some(u.id) != real
        })
        .map(|u| u.owner)
        .collect()
}

fn seat_owners(
    s: &TestServer,
    seat: SeatHandle,
    hero: HeroId,
    real: Option<EntityId>,
) -> Vec<Option<SlotId>> {
    copy_owners(s.view_of(seat).as_view(), hero, real)
}

fn wait_copies(s: &mut TestServer, viewer: SeatHandle, hero: HeroId, want: usize) {
    s.wait_until(5.s(), "Disruption illusions spawn", |srv| {
        seat_owners(srv, viewer, hero, None).len() == want
    });
}

fn gathered_arena(picks: &[(Team, HeroId)]) -> (TestServer, Vec<SeatHandle>) {
    let specs: Vec<_> = picks
        .iter()
        .enumerate()
        .map(|(i, &(t, h))| {
            Seat::new(t, h)
                .at(offset(MID, 220 * i as i32, 0))
                .level(25)
                .scepter()
        })
        .collect();
    TestServer::builder()
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .with_spectator()
        .seats_vec(specs)
        .build()
}

fn sd_disrupt(
    picks: &[(Team, HeroId)],
    target_idx: usize,
    viewer_idx: usize,
    hero: HeroId,
    want: usize,
) -> (TestServer, Vec<SeatHandle>) {
    let (mut s, st) = gathered_arena(picks);
    s.hero(st[0])
        .learn(Ab::DISRUPTION, 1)
        .refresh()
        .cast_on(Ab::DISRUPTION, st[target_idx]);
    wait_copies(&mut s, st[viewer_idx], hero, want);
    (s, st)
}

#[test]
fn cross_team_illusions_disruption_enemy_and_self_owners() {
    let pair = [
        (Team::Radiant, HeroId::SHADOW_DEMON),
        (Team::Dire, HeroId::AXE),
    ];
    let (s, st) = sd_disrupt(&pair, 1, 0, HeroId::AXE, 2);
    for v in [
        s.view_of(st[0]).as_view(),
        s.view_of(st[1]).as_view(),
        s.full_view().as_view(),
    ] {
        assert_eq!(
            copy_owners(v, HeroId::AXE, None),
            vec![Some(SlotId::of::<0>()); 2]
        );
    }

    let (s, st) = sd_disrupt(&pair, 0, 1, HeroId::SHADOW_DEMON, 3);
    assert_eq!(
        seat_owners(&s, st[1], HeroId::SHADOW_DEMON, None),
        vec![Some(SlotId::of::<0>()); 3]
    );
}

#[test]
fn cross_team_illusions_disruption_ally_masks_owner_for_enemy() {
    let (s, st) = sd_disrupt(
        &[
            (Team::Radiant, HeroId::SHADOW_DEMON),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        1,
        2,
        HeroId::AXE,
        3,
    );
    let real_axe = s.view_of(st[0]).player(SlotId::of::<1>()).unwrap().unit;
    assert_eq!(
        seat_owners(&s, st[0], HeroId::AXE, real_axe),
        vec![Some(SlotId::of::<0>()); 2]
    );
    assert_eq!(
        seat_owners(&s, st[2], HeroId::AXE, None),
        vec![Some(SlotId::of::<1>()); 3]
    );
}

#[test]
fn cross_team_illusions_reflection_wall_and_dark_portrait_owners() {
    for (caster, ability, target_unit, want) in [
        (HeroId::TERRORBLADE, Some(Ab::REFLECTION), false, None),
        (
            HeroId::DARK_SEER,
            Some(Ab::WALL_OF_REPLICA),
            false,
            Some(SlotId::of::<0>()),
        ),
        (HeroId::GRIMSTROKE, None, true, Some(SlotId::of::<0>())),
    ] {
        let (mut s, st) = gathered_arena(&[(Team::Radiant, caster), (Team::Dire, HeroId::AXE)]);
        if let Some(ab) = ability {
            s.hero(st[0]).learn(ab, 1);
        }
        s.hero(st[0]).refresh();
        let ab = ability.unwrap_or(Ab::DARK_PORTRAIT);
        if target_unit {
            s.hero(st[0]).cast_on(ab, st[1]);
        } else {
            s.hero(st[0]).cast_on(ab, offset(MID, 220, 0));
        }
        s.wait_until(2.s(), "cross-team copy spawns", |srv| {
            !seat_owners(srv, st[0], HeroId::AXE, None).is_empty()
        });
        for seat in [st[0], st[1]] {
            let owners = seat_owners(&s, seat, HeroId::AXE, None);
            assert!(
                !owners.is_empty() && owners.iter().all(|&o| o == want),
                "{caster:?}"
            );
        }
    }
}

// =========================================================================
// 3. Fog of War Byte-Identity, Diagonal MoveDirection, and Infest Privacy
// =========================================================================

fn fog_fountain_pair(
    builder: ScenarioBuilder,
    hero: HeroId,
    level: u8,
) -> (TestServer, [SeatHandle; 2]) {
    let rad_home = offset(map_of(DOTA_ID).fountains[0], 500, 500);
    let dire_home = offset(map_of(DOTA_ID).fountains[1], -500, -500);
    let (mut s, [rad, dire]) = builder
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .seats([
            Seat::rad(hero).at(MID).level(level).max_abilities(),
            Seat::dire(HeroId::AXE).at(offset(MID, 500, 0)),
        ])
        .build();
    s.hero(rad).at(rad_home);
    s.hero(dire).at(dire_home);
    s.advance(100.ms());
    (s, [rad, dire])
}

fn fog_illusion_bytes(
    hero: HeroId,
    dur: Duration,
    expected_illusions: usize,
    action: impl FnOnce(&mut TestServer, SeatHandle),
) -> Vec<Vec<u8>> {
    let (mut s, [rad, dire]) = fog_fountain_pair(TestServer::builder().with_spectator(), hero, 13);
    assert!(
        s.view_of(dire)
            .player(SlotId::of::<0>())
            .unwrap()
            .unit
            .is_none()
    );

    action(&mut s, rad);

    let mut frames = Vec::new();
    let t0 = s.game_time();
    while s.game_time() - t0 < dur {
        s.advance(50.ms());
        frames.push(snapshot_bytes(&s, dire));
    }
    let hero_bodies = s
        .full_view()
        .units()
        .filter(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == Uk::Hero)
        .count();
    assert_eq!(hero_bodies, 1 + expected_illusions, "{hero:?}");
    frames
}

fn pad_to(s: &mut TestServer, t_before: Duration, target: Duration) {
    let rem = target.saturating_sub(s.game_time() - t_before);
    if !rem.is_zero() {
        s.advance(rem);
    }
}

#[test]
fn fow_byte_identity_manta_illusion_rune_and_mirror_image() {
    let quiet_manta = fog_illusion_bytes(HeroId::ANTIMAGE, 400.ms(), 0, |s, r| {
        s.hero(r).item(ItemId::MANTA);
        s.advance(100.ms());
    });
    let active_manta = fog_illusion_bytes(HeroId::ANTIMAGE, 400.ms(), 2, |s, r| {
        s.hero(r).item(ItemId::MANTA);
        let t0 = s.game_time();
        s.hero(r).use_item(ItemId::MANTA);
        pad_to(s, t0, 100.ms());
    });
    assert_eq!(quiet_manta, active_manta, "fogged Manta leaked");

    let rune_fog = |pick_up: bool| {
        let spot = map_of(DOTA_ID)
            .rune_spots
            .iter()
            .find(|r| matches!(r.kind, RuneSpotKind::River))
            .unwrap()
            .at;
        let (mut s, [sf, dire]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([
                Seat::rad(HeroId::SHADOW_FIEND).at(spot),
                Seat::dire(HeroId::AXE),
            ])
            .build();
        s.spawn_rune(RuneKind::Illusion, spot);
        s.advance(100.ms());
        let t0 = s.game_time();
        if pick_up {
            let rune = s.view_of(sf).runes[0].id;
            s.hero(sf).take(Target::Unit(rune));
        }
        pad_to(&mut s, t0, 100.ms());
        let mut frames = Vec::new();
        for _ in 0..6 {
            s.advance(50.ms());
            frames.push(snapshot_bytes(&s, dire));
        }
        let bodies = s
            .full_view()
            .units()
            .filter(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == Uk::Hero)
            .count();
        assert_eq!(bodies, 1 + usize::from(pick_up) * 2);
        frames
    };
    assert_eq!(
        rune_fog(false),
        rune_fog(true),
        "fogged Illusion Rune leaked"
    );

    let quiet_naga = fog_illusion_bytes(HeroId::NAGA_SIREN, 1.2.s(), 0, |s, _| {
        s.advance(100.ms());
    });
    let active_naga = fog_illusion_bytes(HeroId::NAGA_SIREN, 1.2.s(), 3, |s, r| {
        let t0 = s.game_time();
        s.hero(r).cast(Ab::MIRROR_IMAGE);
        pad_to(s, t0, 100.ms());
    });
    assert_eq!(quiet_naga, active_naga, "fogged Mirror Image leaked");
}

#[test]
fn fow_byte_identity_monkey_king_mischief_including_reentry() {
    let mischief_run = |cast_it: bool| {
        let (mut s, [mk, dire]) = fog_fountain_pair(
            TestServer::builder().with_replay_parity(),
            HeroId::MONKEY_KING,
            11,
        );
        let cast_m = Order::Cast {
            slot: s.view(mk).ability_slot(Ab::MISCHIEF),
            target: Target::None,
        };
        let t0 = s.game_time();
        if cast_it {
            s.hero(mk).order(cast_m);
            s.wait_effect(mk, Ef::MISCHIEF_TRANSFORM);
            s.advance(150.ms());
            s.hero(mk).order(cast_m);
            s.wait_effect_end(mk, Ef::MISCHIEF_TRANSFORM);
        }
        pad_to(&mut s, t0, 600.ms());
        let fog_bytes = snapshot_bytes(&s, dire);
        let fog_castability = s.session(dire).workshop_castability().to_vec();
        assert!(s.entity_of(dire, mk).is_none(), "Monkey King is in fog");
        s.hero(mk).at(MID);
        s.hero(dire).at(offset(MID, 500, 0));
        s.advance(100.ms());
        let unit = s.seen_hero(dire, mk);
        let slot = unit.ability_slot(Ab::MISCHIEF);
        let ready = s
            .session(dire)
            .workshop_castability()
            .iter()
            .any(|(id, ready)| *id == unit.id && ready.ability(slot));
        let returned_bytes = snapshot_bytes(&s, dire);
        let tick = s.view_of(dire).tick;
        let mut projector = SideProjector::for_replay(Team::Dire);
        let mut replay_id = None;
        let mut replay_ready = false;
        for record in s.replay_records() {
            match projector.project_record(&record) {
                Some(ServerMsg::Tick(rec)) if rec.tick == tick => {
                    let unit = rec
                        .view
                        .units
                        .iter()
                        .find(|unit| unit.hero == Some(HeroId::MONKEY_KING))
                        .expect("Monkey King re-enters sight in the replay");
                    assert_eq!(unit.abilities[usize::from(slot.index())].id, Ab::MISCHIEF);
                    replay_id = Some(unit.id);
                }
                Some(ServerMsg::WorkshopCastability(observation)) => {
                    assert_eq!(observation.team, Team::Dire);
                    if observation.tick == tick {
                        let id = replay_id.expect("the replay snapshot precedes its readiness");
                        replay_ready = observation
                            .units
                            .iter()
                            .any(|row| row.0 == id && row.1.ability(slot));
                    }
                }
                _ => {}
            }
        }
        assert!(replay_id.is_some());
        assert_eq!(
            replay_ready, ready,
            "replay readiness agrees with the live view"
        );
        ((fog_bytes, fog_castability, returned_bytes), ready)
    };
    let (quiet, ready) = mischief_run(false);
    let (cast, cooling_down) = mischief_run(true);
    // Headless Dota 7.42a answers Mischief's readiness once its owner is in sight again.
    assert!(ready);
    assert!(!cooling_down);
    assert_eq!(quiet, cast, "fogged Mischief leaked into the snapshots");
}

#[test]
fn diagonal_move_direction_avoids_fixed_point_overflow() {
    let (mut s, [axe, _]) = TestServer::builder()
        .no_creeps()
        .seats([Seat::rad(HeroId::AXE).at(MID), Seat::dire(HeroId::SVEN)])
        .build();
    s.hero(axe)
        .move_direction(Vec2::from_ints(rules::MAP_SIZE, rules::MAP_SIZE));
    s.advance(300.ms());
    let (before, t0) = (s.view(axe).pos, s.game_time());
    s.advance(500.ms());
    let frames = dotaoss_scenarios::frames(s.game_time() - t0);
    // Both axes take the same Q16.16 step, truncating 315 / (30 × sqrt(2)) once per frame.
    let step = Fixed::from_ratio(315, 30);
    let component = Fixed {
        raw: (step.squared_raw() / 2).isqrt() as i32,
    }
    .mul_ratio(frames, 1);
    assert_eq!(
        s.view(axe).pos - before,
        Vec2 {
            x: component,
            y: component
        }
    );
}

#[test]
fn infest_allied_hero_privacy_and_replay_parity() {
    let (mut s, [ls, sven, foe]) = TestServer::builder()
        .no_creeps()
        .with_replay_parity()
        .seats([
            Seat::rad(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .facing(arena_east(100))
                .level(6)
                .learn(Ab::INFEST, 1),
            Seat::rad(HeroId::SVEN).east(100),
            Seat::dire(HeroId::AXE).east(400),
        ])
        .build();
    let mark = s.checkpoint();
    assert!(s.can_see(foe, ls));
    let (ls_id, sven_id) = (s.view(ls).id, s.entity_of(ls, sven).unwrap());
    s.hero(ls).cast_on(Ab::INFEST, sven);
    s.wait_until(2.s(), "Lifestealer enters Sven", |s| {
        !s.view(ls).has_world_body()
    });
    assert_eq!(s.view(ls).host, None);
    let host_v = s.view_of(ls).unit(sven_id).unwrap();
    assert!(host_v.has_world_body() && s.view(ls).pos == host_v.pos);
    let eff = host_v
        .effect(Ef::INFEST_EFFECT)
        .expect("INFEST_EFFECT on host");
    assert_eq!(
        (eff.caster, eff.inflictor),
        (Some(ls_id), Some(Inflictor::Ability(Ab::INFEST)))
    );
    assert!(
        s.view_of(ls)
            .units
            .iter()
            .filter(|u| u.has_world_body())
            .all(|u| u.id != ls_id)
    );
    assert!(
        s.view_of(foe)
            .player(SlotId::of::<0>())
            .unwrap()
            .unit
            .is_none()
    );
    assert!(!s.seen_hero(foe, sven).has_effect(Ef::INFEST_EFFECT));
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_until(1.s(), "Consume restores body", |s| {
        s.view(ls).has_world_body()
    });
    s.expect_no_effect(sven, Ef::INFEST_EFFECT);
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn infest_enemy_creep_privacy_and_replay_parity() {
    let (mut s, [ls, foe]) = TestServer::builder()
        .no_creeps()
        .with_replay_parity()
        .seats([
            Seat::rad(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::INFEST, 1),
            Seat::dire(HeroId::AXE).east(400),
        ])
        .build();
    let mark = s.checkpoint();
    let creep = s.spawn_wave_creep_at(ls, true, arena_east(120));
    let creep_rad_id = s.unit_view(creep).id;
    s.hero(ls).cast_on(Ab::INFEST, creep);
    s.wait_until(2.s(), "Lifestealer infests Dire creep", |s| {
        s.view(ls).host == Some(creep_rad_id)
    });
    let own_c = s.unit_view(creep);
    let dire_melee_tpl = dotaoss_proto::UnitTemplateId::of_key("npc_dota_creep_badguys_melee");
    assert_eq!(
        (own_c.team, own_c.template),
        (Team::Radiant, dire_melee_tpl)
    );
    assert_eq!((own_c.owner, own_c.max_hp), (Some(SlotId::of::<0>()), 950));
    assert!(own_c.try_ability(Ab::CONSUME).is_some());
    let dire_c = s
        .view_of(foe)
        .units()
        .find(|u| u.kind == Uk::CreepMelee && u.team == Team::Radiant)
        .expect("Dire sees converted creep");
    assert_eq!(
        (dire_c.team, dire_c.template),
        (Team::Radiant, dire_melee_tpl)
    );
    assert!(dire_c.owner.is_none());
    assert_eq!(
        dire_c
            .abilities
            .iter()
            .map(|held| held.id)
            .collect::<Vec<_>>(),
        [Ab::CREEP_IRRESOLUTE],
        "the enemy sees the creep's own passive and never the granted Consume"
    );
    assert!(!dire_c.has_effect(Ef::INFEST_EFFECT));
    assert!(
        s.view_of(foe)
            .player(SlotId::of::<0>())
            .unwrap()
            .unit
            .is_none()
    );
    s.assert_all_replay_parity_since(mark);
}

// =========================================================================
// 4. Hidden Bodies (all 22 banish / hide / ride / split / egg / neutral cases)
// =========================================================================

struct HiddenArena {
    s: TestServer,
    seats: Vec<SeatHandle>,
    foe: SeatHandle,
    mark: Checkpoint,
}

impl HiddenArena {
    fn new(caster: HeroId, ally: Option<HeroId>) -> Self {
        Self::with_opponent(caster, ally, HeroId::AXE, true)
    }

    fn with_opponent(
        caster: HeroId,
        ally: Option<HeroId>,
        opponent: HeroId,
        immortal: bool,
    ) -> Self {
        let gem = item("item_gem");
        let mut specs = vec![
            Seat::rad(caster)
                .at(MID)
                .level(30)
                .max_abilities()
                .item(gem)
                .refresh(),
        ];
        if let Some(a) = ally {
            specs.push(Seat::rad(a).at(offset(MID, 100, 0)).level(18));
        }
        specs.push(Seat::dire(opponent).at(offset(MID, 450, 0)).item(gem));
        let (s, seats) = TestServer::builder()
            .arena_defaults()
            .immortal_heroes(immortal)
            .with_replay_parity()
            .seats_vec(specs)
            .build();
        let foe = *seats.last().unwrap();
        let mark = s.checkpoint();
        Self {
            s,
            seats,
            foe,
            mark,
        }
    }

    fn assert_body(&self, seat: SeatHandle, body: bool, out_of_game: bool) {
        let own = self.s.view(seat);
        let opp = if seat == self.foe {
            self.seats[0]
        } else {
            self.foe
        };
        let enemy = self.s.view_of(opp);
        let sb_has = enemy
            .player(SlotId::new(seat.index() as u8).expect("slot"))
            .unwrap()
            .unit
            .is_some();
        assert_eq!(
            (
                own.has_world_body(),
                own.is_out_of_game(),
                enemy.seat_hero(seat).is_some(),
                sb_has
            ),
            (body, out_of_game, body, body),
            "{:?}",
            own.hero
        );
    }

    fn assert_dur(&self, seat: SeatHandle, eff: Ef, ticks: u32) {
        let got = self
            .s
            .view(seat)
            .effect(eff)
            .unwrap_or_else(|| panic!("missing {eff:?}"))
            .time
            .map(|t| t.total);
        assert_eq!(got, Some(dotaoss_proto::Ticks::new(ticks)), "{eff:?}");
    }

    fn visible(&self, seat: SeatHandle) {
        self.assert_body(seat, true, false);
    }

    fn hidden(&self, seat: SeatHandle) {
        self.assert_body(seat, false, true);
    }

    fn replay(&mut self) {
        self.s.assert_all_replay_parity_since(self.mark);
    }

    fn hide_check(&self, seat: SeatHandle, eff: Ef, dur: Option<u32>) {
        if let Some(t) = dur {
            self.assert_dur(seat, eff, t);
        }
        self.hidden(seat);
    }

    fn end_hide(&mut self, seat: SeatHandle, eff: Ef) {
        self.s.wait_effect_end(seat, eff);
        self.visible(seat);
    }

    fn hide_cycle(&mut self, seat: SeatHandle, eff: Ef, dur: Option<u32>) {
        self.hide_check(seat, eff, dur);
        self.end_hide(seat, eff);
    }
}

#[test]
fn hidden_body_puck_phase_shift_collision_and_replay() {
    let mut a = HiddenArena::new(HeroId::PUCK, None);
    let (puck, foe) = (a.seats[0], a.foe);
    a.visible(puck);
    let (coll, pos) = (a.s.view(puck).collision, a.s.view(puck).pos);
    let atk = Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(a.s.entity_of(foe, puck).unwrap()),
    };
    assert_eq!(
        a.s.assert_exact_parity(foe, None, atk, dotaoss_proto::QueueMode::Now),
        Verdict::Legal
    );

    a.s.hero(puck)
        .cast(Ab::PHASE_SHIFT)
        .until_effect(puck, Ef::PHASE_SHIFT);
    a.hide_check(puck, Ef::PHASE_SHIFT, Some(98));
    assert_eq!((a.s.view(puck).collision, a.s.view(puck).pos), (coll, pos));
    a.s.expect_no_status(puck, Sf::PHASED);
    assert_eq!(
        a.s.assert_exact_parity(foe, None, atk, dotaoss_proto::QueueMode::Now),
        Verdict::Illegal(Rj::UnknownTarget)
    );
    a.end_hide(puck, Ef::PHASE_SHIFT);
    a.replay();
}

#[test]
fn hidden_body_dissimilate_doppelganger_and_phantasm() {
    for (hero, ab, eff) in [
        (HeroId::VOID_SPIRIT, Ab::DISSIMILATE, Ef::DISSIMILATE_PHASE),
        (
            HeroId::PHANTOM_LANCER,
            Ab::DOPPELGANGER,
            Ef::DOPPELGANGER_PHASE,
        ),
        (HeroId::CHAOS_KNIGHT, Ab::PHANTASM, Ef::PHANTASM_INVULN),
    ] {
        let mut a = HiddenArena::new(hero, None);
        let c = a.seats[0];
        a.visible(c);
        if ab == Ab::DOPPELGANGER {
            let to = offset(a.s.view(c).pos, 220, 0);
            a.s.hero(c).cast_on(ab, to).until_effect(c, eff);
        } else {
            a.s.hero(c).cast(ab).until_effect(c, eff);
        }
        a.hide_check(c, eff, None);
        a.s.wait_effect_end(c, eff);
        assert!(a.s.view(c).has_world_body());
        a.s.expect_no_status(c, Sf::OUT_OF_GAME);
    }
}

#[test]
fn hidden_body_astral_imprisonment_and_disruption() {
    for shard in [false, true] {
        let mut a = HiddenArena::new(HeroId::OBSIDIAN_DESTROYER, Some(HeroId::SVEN));
        let (od, sv) = (a.seats[0], a.seats[1]);
        if shard {
            a.s.hero(od).shard();
        }
        let base_ms = a.s.view(sv).move_speed;
        a.s.hero(od)
            .cast_on(Ab::ASTRAL_IMPRISONMENT, sv)
            .until_effect(sv, Ef::ASTRAL_IMPRISONMENT_PRISON);
        a.assert_dur(sv, Ef::ASTRAL_IMPRISONMENT_PRISON, 120);
        a.assert_body(sv, shard, true);
        if shard {
            assert_eq!(a.s.view(sv).move_speed, base_ms.mul_ratio(70, 100));
        }
        a.end_hide(sv, Ef::ASTRAL_IMPRISONMENT_PRISON);
    }

    let mut a = HiddenArena::new(HeroId::SHADOW_DEMON, Some(HeroId::SVEN));
    let (sd, sv) = (a.seats[0], a.seats[1]);
    a.s.hero(sd)
        .cast_on(Ab::DISRUPTION, sv)
        .until_effect(sv, Ef::SHADOW_DEMON_DISRUPTION);
    a.hide_check(sv, Ef::SHADOW_DEMON_DISRUPTION, Some(83));
    a.s.wait_effect_end(sv, Ef::SHADOW_DEMON_DISRUPTION);
    assert!(a.s.view(sv).has_world_body());
}

#[test]
fn hidden_body_centaur_hitch_a_ride_and_ringmaster_escape_act() {
    let mut a = HiddenArena::new(HeroId::CENTAUR, Some(HeroId::SVEN));
    let (ct, sv) = (a.seats[0], a.seats[1]);
    a.s.hero(ct).scepter();
    a.s.hero(sv).learn(Ab::WARCRY, 1);
    let base_rng = a.s.view(sv).attack_range;
    a.s.hero(ct)
        .cast(Ab::WORK_HORSE)
        .until_effect(ct, Ef::CENTAUR_WORK_HORSE);
    a.s.hero(ct)
        .cast_on(Ab::CENTAUR_MOUNT, sv)
        .until_effect(sv, Ef::CENTAUR_CART);
    a.assert_dur(sv, Ef::CENTAUR_CART, 240);
    a.visible(sv);
    assert_eq!(a.s.view(sv).attack_range, base_rng + Fixed::from_int(200));
    a.s.hero(sv)
        .assert_cast_parity(Ab::WARCRY, Target::None, Verdict::Legal);

    let mut a = HiddenArena::new(HeroId::RINGMASTER, Some(HeroId::SVEN));
    let (rm, sv, foe) = (a.seats[0], a.seats[1], a.foe);
    let base_ms = a.s.view(sv).move_speed;
    a.s.hero(rm)
        .cast_on(Ab::ESCAPE_ACT, sv)
        .until_effect(sv, Ef::RINGMASTER_ESCAPE_ACT);
    a.assert_dur(sv, Ef::RINGMASTER_ESCAPE_ACT, 96);
    a.visible(sv);
    assert_eq!(a.s.view(sv).move_speed, base_ms.mul_ratio(124, 100));
    let mark = a.s.checkpoint();
    a.s.hero(foe).attack(sv);
    a.s.advance(1.s());
    a.s.events_for(foe)
        .since(mark)
        .attack_launched()
        .on(sv)
        .assert_none();
    a.s.wait_effect_end(sv, Ef::RINGMASTER_ESCAPE_ACT);
    a.s.hero(foe).attack(sv).until_launched();
}

#[test]
fn hidden_body_meepo_fling_and_snapfire_gobble() {
    let mut a = HiddenArena::new(HeroId::MEEPO, None);
    let (mp, foe) = (a.seats[0], a.foe);
    let creep = a.s.spawn_wave_creep_at(mp, false, offset(MID, 140, 0));
    a.s.hero(mp)
        .shard()
        .cast_on(Ab::DIVIDED_WE_STAND, creep)
        .until_effect(mp, Ef::FLING_CARRIER);
    a.assert_dur(mp, Ef::FLING_CARRIER, 150);
    a.s.wait_status(creep, Sf::STUNNED);
    assert!(a.s.unit_view(creep).has_world_body());
    let foe_c =
        a.s.require_unit(foe, |u| u.kind == Uk::CreepMelee && u.team == Team::Radiant);
    let atk = Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(a.s.unit_view(foe_c).id),
    };
    assert_eq!(
        a.s.assert_exact_parity(foe, None, atk, dotaoss_proto::QueueMode::Now),
        Verdict::Legal
    );
    a.s.wait_effect_end(mp, Ef::FLING_CARRIER);
    a.s.expect_no_status(creep, Sf::STUNNED);

    let mut a = HiddenArena::new(HeroId::SNAPFIRE, Some(HeroId::SVEN));
    let (sn, sv) = (a.seats[0], a.seats[1]);
    a.s.hero(sn).scepter();
    let orig_sv = a.s.view(sv).id;
    a.s.hero(sn)
        .cast_on(Ab::GOBBLE_UP, sv)
        .until_effect(sv, Ef::SNAPFIRE_GOBBLE_UP_UNIT);
    a.assert_dur(sn, Ef::SNAPFIRE_GOBBLE_UP_BELLY, 90);
    a.s.wait_until(1.s(), "gobbled ally hidden and synced", |s| {
        !s.view(sv).has_world_body() && s.view(sn).pos == s.view(sv).pos
    });
    a.hidden(sv);
    let spit_aim = offset(a.s.view(sn).pos, 0, 250);
    a.s.hero(sn).cast_on(Ab::SPIT_CREEP, spit_aim);
    a.end_hide(sv, Ef::SNAPFIRE_GOBBLE_UP_UNIT);
    assert_eq!(a.s.view(sv).id, orig_sv);
}

#[test]
fn hidden_body_riki_tricks_of_the_trade_ally_and_ground() {
    let mut a = HiddenArena::new(HeroId::RIKI, Some(HeroId::SVEN));
    let (rk, sv) = (a.seats[0], a.seats[1]);
    a.s.hero(rk).scepter();
    let base_ms = a.s.view(sv).move_speed;
    a.s.hero(rk)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, sv)
        .until_effect(rk, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE);
    a.hide_check(rk, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE, Some(90));
    a.visible(sv);
    assert_eq!(a.s.view(rk).pos, a.s.view(sv).pos);
    assert_eq!(a.s.view(sv).move_speed, base_ms.mul_ratio(115, 100));
    a.end_hide(rk, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE);

    let mut a = HiddenArena::new(HeroId::RIKI, None);
    let rk = a.seats[0];
    let at = offset(a.s.view(rk).pos, 200, 0);
    a.s.hero(rk)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, at)
        .until_effect(rk, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE);
    a.hide_cycle(rk, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE, Some(60));
}

#[test]
fn hidden_body_tusk_snowball_and_phoenix_supernova() {
    let mut a = HiddenArena::new(HeroId::TUSK, Some(HeroId::SVEN));
    let (tk, sv, foe) = (a.seats[0], a.seats[1], a.foe);
    a.s.hero(tk)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(tk, Ef::TUSK_SNOWBALL_MOVEMENT);
    a.hidden(tk);
    let sv_id = a.s.entity_of(tk, sv).unwrap();
    a.s.hero(tk).order(Order::Move {
        target: dotaoss_proto::NavTarget::Unit(sv_id),
    });
    a.s.wait_effect(sv, Ef::TUSK_SNOWBALL_MOVEMENT);
    a.hidden(sv);
    a.s.hero(tk).cast(Ab::LAUNCH_SNOWBALL);
    a.s.advance(50.ms());
    assert_eq!(a.s.view(tk).pos, a.s.view(sv).pos);
    a.end_hide(sv, Ef::TUSK_SNOWBALL_MOVEMENT);
    a.visible(tk);

    let mut a = HiddenArena::new(HeroId::PHOENIX, Some(HeroId::SVEN));
    let (ph, sv, foe) = (a.seats[0], a.seats[1], a.foe);
    a.s.hero(ph)
        .scepter()
        .cast_on(Ab::SUPERNOVA, sv)
        .until_effect(ph, Ef::SUPERNOVA_HIDING);
    a.hidden(ph);
    a.hidden(sv);
    for v in [ph, foe] {
        assert!(a.s.view_of(v).units().any(|u| {
            u.team == Team::Radiant
                && u.hero.is_none()
                && matches!(u.kind, Uk::Summon | Uk::Ward | Uk::WardCombat)
                && u.has_world_body()
        }));
    }
    a.end_hide(ph, Ef::SUPERNOVA_HIDING);
    a.visible(sv);
}

#[test]
fn hidden_body_wd_switcheroo_and_solar_guardian() {
    let mut a = HiddenArena::new(HeroId::WITCH_DOCTOR, None);
    let (wd, foe) = (a.seats[0], a.foe);
    a.s.hero(wd)
        .shard()
        .cast(Ab::VOODOO_SWITCHEROO)
        .until_effect(wd, Ef::VOODOO_SWITCHEROO);
    a.hide_check(wd, Ef::VOODOO_SWITCHEROO, Some(75));
    for v in [wd, foe] {
        let n =
            a.s.view_of(v)
                .units()
                .filter(|u| u.kind == Uk::Summon && u.team == Team::Radiant && u.has_world_body())
                .count();
        assert_eq!(n, 1);
    }
    a.end_hide(wd, Ef::VOODOO_SWITCHEROO);

    let mut a = HiddenArena::new(HeroId::DAWNBREAKER, Some(HeroId::SVEN));
    let (db, sv) = (a.seats[0], a.seats[1]);
    let to = offset(a.s.view(sv).pos, 0, 210);
    a.s.hero(db)
        .cast_on(Ab::SOLAR_GUARDIAN, to)
        .until_effect(db, Ef::SOLAR_GUARDIAN_AIR);
    a.hide_cycle(db, Ef::SOLAR_GUARDIAN_AIR, None);
}

#[test]
fn hidden_body_traveling_storm_bolt_and_death_seeker() {
    for (hero, ab, eff, scepter) in [
        (HeroId::SVEN, Ab::STORM_BOLT, Ef::STORMBOLT_HIDE, true),
        (
            HeroId::NECROPHOS,
            Ab::DEATH_SEEKER,
            Ef::NECROPHOS_DEATH_SEEKER_HIDE,
            false,
        ),
    ] {
        let mut a = HiddenArena::new(hero, None);
        let (c, f) = (a.seats[0], a.foe);
        if scepter {
            // Sven goes along with the hammer only by its alt-cast.
            a.s.hero(c).scepter().toggle_auto(ab);
        } else {
            a.s.hero(c).shard();
        }
        a.s.hero(f).stop();
        a.s.hero(c).cast_on(ab, f).until_effect(c, eff);
        a.hidden(c);
        let proj_pos =
            a.s.view_of(c)
                .projectiles
                .iter()
                .find(|p| p.inflictor == Some(Inflictor::Ability(ab)))
                .expect("flight published")
                .pos;
        assert_eq!(a.s.view(c).pos, proj_pos);
        a.end_hide(c, eff);
    }
}

#[test]
fn hidden_body_sleight_of_fist_and_manta_split() {
    let mut a = HiddenArena::new(HeroId::EMBER_SPIRIT, None);
    let (es, foe) = (a.seats[0], a.foe);
    let start = a.s.view(es).pos;
    a.s.hero(foe).at(offset(start, 900, 0)).stop();
    a.s.hero(es)
        .stop()
        .cast_on(Ab::SLEIGHT_OF_FIST, offset(start, 450, 0))
        .until_effect(es, Ef::SLEIGHT_OF_FIST_CASTER)
        .stop();
    a.assert_body(es, false, false);
    a.end_hide(es, Ef::SLEIGHT_OF_FIST_CASTER);
    assert_eq!(a.s.view(es).pos, start);

    let mut a = HiddenArena::new(HeroId::ANTIMAGE, None);
    let am = a.seats[0];
    a.s.hero(am)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_effect(am, Ef::MANTA_PHASE);
    a.hide_check(am, Ef::MANTA_PHASE, Some(3));
    a.s.wait_effect_end(am, Ef::MANTA_PHASE);
    assert!(a.s.view(am).has_world_body());
}

#[test]
fn hidden_body_brewmaster_primal_split() {
    let mut a = HiddenArena::new(HeroId::BREWMASTER, None);
    let bm = a.seats[0];
    let orig = a.s.view(bm).id;
    a.s.hero(bm).cast(Ab::PRIMAL_SPLIT);
    a.s.wait_until(3.s(), "Primal Split hides Brewmaster", |s| {
        !s.view(bm).has_world_body()
    });
    a.hidden(bm);
    assert_eq!(
        (a.s.view(bm).controllable_by(), a.s.view(bm).vision_radius()),
        (Some(0), Some(Fixed::ZERO))
    );
    for ab in [Ab::HURL_BOULDER, Ab::DISPEL_MAGIC, Ab::CINDER_DASH] {
        assert!(
            a.s.find_unit(bm, |u| u.has_world_body()
                && u.abilities.iter().any(|r| r.id == ab))
                .is_some()
        );
    }
    a.s.advance(23.5.s());
    a.hidden(bm);
    a.s.wait_until(1.5.s(), "Primal Split ends", |s| {
        s.view(bm).has_world_body()
    });
    assert_eq!(a.s.view(bm).id, orig);
    a.replay();
}

#[test]
fn hidden_body_lone_druid_stored_spirit_and_wk_bone_guard_reincarnation() {
    let mut a = HiddenArena::with_opponent(HeroId::LONE_DRUID, None, HeroId::BANE, false);
    let (ld, bane) = (a.seats[0], a.foe);
    a.s.hero(ld).cast(Ab::SPIRIT_BEAR);
    let bear =
        a.s.wait_spawn(ld, "Spirit Bear spawns", |u| u.kind == Uk::CreepHero);
    a.s.hero(ld)
        .item("item_ultimate_scepter")
        .put_item("item_ultimate_scepter", bear);
    a.s.hero(bane).level(30).max_abilities().refresh();
    a.s.advance(6.2.s());
    a.s.hero(ld).set_pools(1, 1);
    a.s.hero(bane)
        .cast_on(Ab::BRAIN_SAP, ld)
        .until_effect(ld, Ef::LONE_DRUID_STORED_SPIRIT);
    a.hidden(ld);
    assert_eq!(
        (
            a.s.view(ld).hp,
            a.s.view(ld).vision_radius(),
            a.s.player(ld).deaths
        ),
        (1, Some(Fixed::ZERO), 0)
    );
    a.s.advance(500.ms());
    a.s.unit(bear).cast(Ab::SPIRIT_BEAR_SUMMON_DRUID);
    a.end_hide(ld, Ef::LONE_DRUID_STORED_SPIRIT);
    assert_eq!(a.s.view(ld).hp, a.s.view(ld).max_hp);
    a.replay();

    let mut a = HiddenArena::new(HeroId::WRAITH_KING, None);
    let (wk, foe) = (a.seats[0], a.foe);
    for c in
        a.s.spawn_wave_creeps_at(wk, true, offset(MID, 180, 0))
            .into_iter()
            .take(2)
    {
        a.s.hero(wk).destroy(c);
    }
    a.s.hero(wk).cast(Ab::BONE_GUARD);
    let is_skel = |u: &dotaoss_proto::UnitView| u.kind == Uk::Summon && u.team == Team::Radiant;
    let skel = a.s.wait_spawn(wk, "Bone Guard skeleton spawns", is_skel);
    let skel_foe = a.s.require_unit(foe, is_skel);
    a.s.hero(foe).damage_on(skel_foe, 1000, DamageKind::Pure);
    a.s.wait_until(1.s(), "skeleton enters reincarnation", |s| {
        !s.unit_view(skel).has_world_body()
    });
    a.s.expect_status(skel, Sf::OUT_OF_GAME);
    assert!(a.s.try_unit_view(skel_foe).is_none());
    a.s.advance(2.7.s());
    assert!(!a.s.unit_view(skel).has_world_body());
    a.s.wait_until(1.s(), "skeleton reincarnates", |s| {
        s.unit_view(skel).has_world_body()
    });
    assert_eq!(a.s.unit_view(skel).hp, a.s.unit_view(skel).max_hp);
    a.replay();
}

#[test]
fn hidden_body_fallen_sky_and_ringmaster_funhouse_mirror() {
    let fs = item("item_fallen_sky");
    let mut a = HiddenArena::new(HeroId::AXE, None);
    let axe = a.seats[0];
    a.s.hero(axe).stop().equip_neutral(
        neutral_tier_of(fs).expect("Fallen Sky tier"),
        fs,
        None,
        false,
    );
    a.s.hero(a.foe).stop();
    let aim = offset(a.s.view(axe).pos, 0, 250);
    a.s.hero(axe)
        .use_neutral_on(aim)
        .until_effect(axe, Ef::MANTA_PHASE)
        .stop();
    a.hide_cycle(axe, Ef::MANTA_PHASE, Some(30));
    assert_eq!(a.s.view(axe).pos, aim);

    let mut a = HiddenArena::with_opponent(HeroId::RINGMASTER, None, HeroId::AXE, false);
    let (rm, foe) = (a.seats[0], a.foe);
    let (start_rm, start_foe) = (a.s.view(rm).pos, a.s.view(foe).pos);
    let mut tested_mirror = false;
    for _ in 0..16 {
        a.s.hero(foe).suicide();
        a.s.wait_death(foe);
        let souvenir =
            a.s.view(rm)
                .ability_bar()
                .into_iter()
                .find(|ab| {
                    matches!(
                        *ab,
                        Ab::FUNHOUSE_MIRROR
                            | Ab::STRONGMAN_TONIC
                            | Ab::WHOOPEE_CUSHION
                            | Ab::SUMMON_UNICYCLE
                    )
                })
                .expect("souvenir granted");
        a.s.hero(foe).respawn().at(start_foe);
        a.s.hero(rm).refresh();
        if souvenir == Ab::FUNHOUSE_MIRROR {
            a.visible(rm);
            a.s.hero(rm)
                .cast(Ab::FUNHOUSE_MIRROR)
                .until_effect(rm, Ef::MANTA_PHASE);
            a.hide_check(rm, Ef::MANTA_PHASE, Some(6));
            a.s.wait_effect_end(rm, Ef::MANTA_PHASE);
            assert!(a.s.view(rm).has_world_body());
            tested_mirror = true;
            break;
        }
        if souvenir == Ab::STRONGMAN_TONIC {
            a.s.hero(rm).cast_on(souvenir, rm);
        } else {
            a.s.hero(rm).cast(souvenir);
        }
        a.s.advance(700.ms());
        a.s.hero(rm).at(start_rm);
    }
    assert!(
        tested_mirror,
        "souvenir sequence never granted Funhouse Mirror"
    );
}

// =========================================================================
// 5. Item Procs (offensive, Battle Fury cleave, reactive, fog redaction & replay)
// =========================================================================

fn has_proc(s: &TestServer, seat: SeatHandle, it: ItemId) -> bool {
    s.events_for(seat).item_procs().item(it).any()
}

fn item_procs_for(
    s: &TestServer,
    seat: SeatHandle,
    it: ItemId,
) -> Vec<(Option<EntityId>, Option<EntityId>)> {
    s.events_for(seat)
        .item_procs()
        .item(it)
        .iter()
        .filter_map(|ev| match ev.kind {
            EventKind::Proc {
                carrier, target, ..
            } => Some((carrier, target)),
            _ => None,
        })
        .collect()
}

fn proc_arena(immortal: bool, seats: [Seat; 2]) -> (TestServer, [SeatHandle; 2], Checkpoint) {
    let mut b = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .with_replay_parity();
    if immortal {
        b = b.immortal_heroes(true);
    }
    let (s, handles) = b.seats(seats).build();
    let mark = s.checkpoint();
    (s, handles, mark)
}

#[test]
fn item_procs_offensive_on_hit_items_and_replay_parity() {
    let items = [
        item("item_diffusal_blade"),
        item("item_greater_crit"),
        item("item_maelstrom"),
        item("item_basher"),
        item("item_monkey_king_bar"),
        item("item_echo_sabre"),
    ];
    let mid8 = Vec2::from_ints(8000, 8000);
    let (mut s, [axe, pudge], mark) = proc_arena(
        true,
        [
            Seat::rad(HeroId::AXE).at(mid8).level(25).items(items),
            Seat::dire(HeroId::PUDGE)
                .at(offset(mid8, 120, 0))
                .level(25)
                .items(["item_heart", "item_heart"]),
        ],
    );
    s.hero(axe).attack(pudge);
    for _ in 0..10 {
        s.advance(1.s());
        s.hero(pudge).refresh_hero(true, true);
    }
    let (rad_axe, rad_pudge, dire_axe, dire_pudge) = (
        s.view(axe).id,
        s.entity_of(axe, pudge).unwrap(),
        s.entity_of(pudge, axe).unwrap(),
        s.view(pudge).id,
    );
    for it in items {
        let (r, d) = (item_procs_for(&s, axe, it), item_procs_for(&s, pudge, it));
        assert!(!r.is_empty() && d.len() == r.len(), "{it:?}");
        assert!(r.iter().all(|&p| p == (Some(rad_axe), Some(rad_pudge))));
        assert!(d.iter().all(|&p| p == (Some(dire_axe), Some(dire_pudge))));
    }
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn item_procs_battle_fury_cleave_requires_secondary_target() {
    let bfury = item("item_bfury");
    let mid8 = Vec2::from_ints(8000, 8000);
    let (mut s, [axe, pudge], mark) = proc_arena(
        true,
        [
            Seat::rad(HeroId::AXE).at(mid8).level(11).item(bfury),
            Seat::dire(HeroId::PUDGE).at(offset(mid8, 120, 0)).level(11),
        ],
    );
    s.hero(axe).attack(pudge);
    s.advance(1.2.s());
    s.events_for(axe).item_procs().item(bfury).assert_none();
    s.create_creeps(axe, true, offset(mid8, 240, 0));
    s.wait_until(2.5.s(), "Battle Fury cleave proc fires", |s| {
        has_proc(s, axe, bfury)
    });
    let r = item_procs_for(&s, axe, bfury);
    assert_eq!(
        r[0],
        (Some(s.view(axe).id), Some(s.entity_of(axe, pudge).unwrap()))
    );
    assert_eq!(item_procs_for(&s, pudge, bfury).len(), r.len());
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn item_procs_reactive_linkens_lotus_raindrops_and_aeon_disk() {
    let (linkens, lotus, aeon, raindrops) = (
        item("item_sphere"),
        item("item_lotus_orb"),
        item("item_aeon_disk"),
        item("item_infused_raindrop"),
    );
    let mid8 = Vec2::from_ints(8000, 8000);
    let (mut s, [lion, axe], mark) = proc_arena(
        false,
        [
            Seat::rad(HeroId::LION)
                .at(mid8)
                .level(18)
                .skills(&[(Ab::HEX, 1), (Ab::FINGER_OF_DEATH, 1)])
                .refresh(),
            Seat::dire(HeroId::AXE)
                .at(offset(mid8, 350, 0))
                .level(18)
                .items([linkens, lotus])
                .refresh(),
        ],
    );
    s.hero(axe).use_item_on(lotus, axe);
    s.hero(lion).cast_on(Ab::HEX, axe);
    s.wait_until(2.s(), "Linken's and Lotus proc", |s| {
        has_proc(s, lion, linkens) && has_proc(s, lion, lotus)
    });
    s.hero(axe).at(offset(mid8, 1800, 0));
    s.wait_until(8.s(), "Lotus Echo Shell and Lion Hex expire", |s| {
        !s.view(axe)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Item(lotus)))
            && !s.view(lion).has_status(Sf::HEXED)
    });
    let drop_at = offset(mid8, 450, 0);
    s.hero(axe)
        .at(offset(mid8, 350, 0))
        .put_item(linkens, drop_at)
        .items(&[raindrops, aeon]);
    s.hero(lion).refresh();
    s.hero(axe).set_pools(75, 100);
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, axe);
    s.wait_until(2.s(), "Raindrops and Aeon Disk proc", |s| {
        has_proc(s, lion, raindrops) && has_proc(s, lion, aeon)
    });
    let (rad_lion, rad_axe) = (s.view(lion).id, s.entity_of(lion, axe).unwrap());
    for (it, has_target) in [
        (linkens, false),
        (lotus, true),
        (raindrops, true),
        (aeon, false),
    ] {
        let (r, d) = (item_procs_for(&s, lion, it), item_procs_for(&s, axe, it));
        assert!(!r.is_empty() && d.len() == r.len(), "{it:?}");
        assert_eq!(r[0], (Some(rad_axe), has_target.then_some(rad_lion)));
    }
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn item_procs_fog_redaction_phylactery_and_hidden_neutral_diffusal() {
    let (phylactery, diffusal) = (item("item_phylactery"), item("item_diffusal_blade"));
    let (axe_pos, sniper_pos) = (MID, offset(MID, -2200, 0));
    let (mut s, [sniper, axe], mark) = proc_arena(
        false,
        [
            Seat::rad(HeroId::SNIPER)
                .at(offset(axe_pos, 150, 0))
                .level(18)
                .learn(Ab::ASSASSINATE, 1)
                .items([ItemId::OBSERVER_WARD, phylactery]),
            Seat::dire(HeroId::AXE).at(axe_pos).level(18),
        ],
    );
    s.hero(sniper)
        .use_item_on(ItemId::OBSERVER_WARD, offset(axe_pos, 0, 150))
        .until_cast();
    s.hero(sniper).at(sniper_pos);
    s.wait_until(1.s(), "Sniper in fog", |s| !s.can_see(axe, sniper));
    s.hero(sniper).cast_on(Ab::ASSASSINATE, axe);
    s.wait_until(3.5.s(), "Phylactery proc fires", |s| {
        has_proc(s, sniper, phylactery)
    });
    let (rad_ph, dire_ph) = (
        item_procs_for(&s, sniper, phylactery),
        item_procs_for(&s, axe, phylactery),
    );
    assert_eq!(
        rad_ph[0],
        (
            Some(s.view(sniper).id),
            Some(s.entity_of(sniper, axe).unwrap())
        )
    );
    assert_eq!(
        (dire_ph.len(), dire_ph[0]),
        (rad_ph.len(), (None, Some(s.view(axe).id)))
    );

    let (_, satyr_pos) = s.spawn_camp_neutral(sniper, NeutralKind::SatyrSoulstealer);
    s.hero(sniper).item(diffusal).at(offset(satyr_pos, 150, 0));
    let satyr = s.require_unit(sniper, |u| {
        u.team == Team::Neutral && u.pos.within(satyr_pos, Fixed::from_int(300))
    });
    s.hero(sniper).attack(satyr);
    s.wait_until(3.s(), "fogged Diffusal proc fires", |s| {
        has_proc(s, sniper, diffusal)
    });
    s.events_for(axe).item_procs().item(diffusal).assert_none();
    s.assert_all_replay_parity_since(mark);
}

// =========================================================================
// 6. Legality Parity (5v5 batch, Battle Trance, Infest, Astral Spirit / Swallow,
//    Duel + Berserker's Call Overwhelming Odds, Ball Lightning recast)
// =========================================================================

fn lvl18(team: Team, hero: HeroId, dx: i32) -> Seat {
    Seat::new(team, hero)
        .at(offset(MID, dx, 0))
        .level(18)
        .max_abilities()
}

fn solo_arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).preset(RulePreset::SoloMid).build()
}

fn assert_move_disabled(s: &TestServer, seat: SeatHandle) {
    let mv = Order::Move {
        target: dotaoss_proto::NavTarget::Pos(MID),
    };
    assert_eq!(
        s.assert_order_parity(seat, None, mv),
        Verdict::Illegal(Rj::Disabled)
    );
}

#[test]
fn legality_parity_5v5_live_batch() {
    let mid5 = Vec2::from_ints(9200, 9200);
    let heroes = [
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::TROLL_WARLORD),
        (Team::Radiant, HeroId::LIFE_STEALER),
        (Team::Radiant, HeroId::ELDER_TITAN),
        (Team::Radiant, HeroId::PUDGE),
        (Team::Dire, HeroId::LEGION_COMMANDER),
        (Team::Dire, HeroId::HUSKAR),
        (Team::Dire, HeroId::ALCHEMIST),
        (Team::Dire, HeroId::LION),
        (Team::Dire, HeroId::SVEN),
    ];
    let specs: Vec<_> = heroes
        .iter()
        .enumerate()
        .map(|(i, &(t, h))| {
            Seat::new(t, h)
                .at(offset(
                    mid5,
                    if i < 5 { -200 } else { 200 },
                    (i as i32 % 5) * 80,
                ))
                .level(13)
                .max_abilities()
                .gold(10_000)
        })
        .collect();
    let (mut s, seats) = TestServer::builder().no_creeps().seats_vec(specs).build();
    let (t_none, s0, i0) = (Target::None, AbilitySlot::of::<0>(), ItemSlot::of::<0>());
    const TANGO: ItemId = ItemId::TANGO;
    for _ in 0..8 {
        s.advance(100.ms());
        for (i, &seat) in seats.iter().enumerate() {
            let mut orders = vec![
                Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(mid5),
                },
                Order::MoveDirection { toward: mid5 },
                Order::Attack {
                    target: dotaoss_proto::AttackTarget::Pos(mid5),
                },
                Order::Cast {
                    slot: s0,
                    target: t_none,
                },
                Order::Use {
                    slot: i0,
                    target: t_none,
                },
                Order::Put {
                    slot: i0,
                    target: dotaoss_proto::PutTarget::Pos(mid5),
                },
                Order::Buy { item: TANGO },
            ];
            if let Some(id) = s.entity_of(seat, seats[if i < 5 { 5 } else { 0 }]) {
                orders.push(Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(id),
                });
                orders.push(Order::Cast {
                    slot: s0,
                    target: Target::Unit(id),
                });
            }
            for order in orders {
                assert_ne!(
                    s.assert_order_parity(seat, None, order),
                    Verdict::Unknown(UnknownReason::MalformedView)
                );
            }
        }
    }
}

#[test]
fn legality_parity_troll_battle_trance_disables_move() {
    let (mut s, [troll, _]) = solo_arena([
        lvl18(Team::Radiant, HeroId::TROLL_WARLORD, 0),
        Seat::dire(HeroId::AXE).at(offset(MID, 110, 0)),
    ]);
    s.hero(troll)
        .cast(Ab::BATTLE_TRANCE)
        .until_effect(troll, Ef::BATTLE_TRANCE);
    s.advance(100.ms());
    assert_move_disabled(&s, troll);
    let md = Order::MoveDirection { toward: MID };
    assert_eq!(
        s.assert_order_parity(troll, None, md),
        Verdict::Illegal(Rj::Disabled)
    );
}

#[test]
fn legality_parity_lifestealer_infest_allows_only_consume() {
    let (mut s, [troll, ls, _]) = solo_arena([
        Seat::rad(HeroId::TROLL_WARLORD).at(MID).level(18),
        lvl18(Team::Radiant, HeroId::LIFE_STEALER, 110).facing(MID),
        Seat::dire(HeroId::AXE).at(offset(MID, 220, 0)),
    ]);
    s.hero(ls).cast_on(Ab::INFEST, troll);
    s.wait_until(2.s(), "Infest enters host", |s| {
        !s.view(ls).has_world_body()
    });
    assert_move_disabled(&s, ls);
    assert_eq!(s.view(ls).ability_bar(), [Ab::CONSUME]);
    assert!(s.view(ls).try_ability(Ab::RAGE).is_none());
    assert_eq!(
        s.assert_order_parity(
            ls,
            None,
            Order::Cast {
                slot: AbilitySlot::of::<1>(),
                target: Target::None,
            }
        ),
        Verdict::Illegal(Rj::Disabled)
    );
    s.hero(ls)
        .assert_cast_parity(Ab::CONSUME, Target::None, Verdict::Legal);
}

#[test]
fn legality_parity_returning_astral_spirit_and_pudge_swallow_hide() {
    let (mut s, [_, et, _]) = solo_arena([
        Seat::rad(HeroId::PUDGE).at(MID).level(18),
        lvl18(Team::Radiant, HeroId::ELDER_TITAN, 110),
        Seat::dire(HeroId::AXE).at(offset(MID, 220, 0)),
    ]);
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, offset(MID, 500, 0));
    let sp = s.wait_spawn(et, "Astral Spirit", |u| {
        u.owner == Some(SlotId::of::<1>()) && u.kind == Uk::CreepHero
    });
    s.hero(et).cast(Ab::RETURN_SPIRIT).until_cast();
    let mv = Order::Move {
        target: dotaoss_proto::NavTarget::Pos(MID),
    };
    assert!(
        !s.assert_order_parity(et, Some(s.unit_view(sp).id), mv)
            .is_legal()
    );

    // Client legality contract for PUDGE_SWALLOW_HIDE (removed from 7.42a Shard, kept as guard).
    let mut view = s.view_of(et).as_view().clone();
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
    let et_uid = s.view(et).id;
    view.units
        .iter_mut()
        .find(|u| u.id == et_uid)
        .unwrap()
        .effects
        .push(EffectView {
            key: 0,
            id: Ef::PUDGE_SWALLOW_HIDE,
            time: Some(dotaoss_proto::CooldownView {
                left: dotaoss_proto::Ticks::new(60),
                total: dotaoss_proto::Ticks::new(90),
            }),
            stacks: None,
            caster: None,
            inflictor: Some(Inflictor::Ability(Ab::DISMEMBER)),
            effective_controls: 0,
        });
    let mut sess = s.session(et).clone();
    let tick = view.tick;
    let team = view.viewer.unwrap_or(Team::Radiant);
    sess.ingest(
        ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
            tick,
            team,
            view,
            Vec::new(),
            Vec::new(),
        ))),
        &mut (),
    )
    .unwrap();
    let sw_v = sess.current().unwrap();
    let ctx = Facts::new(
        sw_v,
        sw_v.player(SlotId::new(et.index() as u8).expect("slot"))
            .unwrap(),
        map_of(DOTA_ID),
        sess.statics().metadata().rules,
        dotaoss_core::Catalogue::FULL,
        true,
    );
    assert_eq!(
        ctx.admit(None, mv, dotaoss_proto::QueueMode::Now),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
}

#[test]
fn legality_parity_duel_with_berserkers_call_allows_overwhelming_odds() {
    let (mut s, [lc, pudge, axe]) = solo_arena([
        lvl18(Team::Radiant, HeroId::LEGION_COMMANDER, 0),
        Seat::dire(HeroId::PUDGE).at(offset(MID, 110, 0)).level(18),
        lvl18(Team::Dire, HeroId::AXE, 220),
    ]);
    s.hero(lc)
        .cast_on(Ab::DUEL, pudge)
        .until_effect(lc, Ef::DUEL);
    s.hero(axe)
        .cast(Ab::BERSERKERS_CALL)
        .until_effect(lc, Ef::BERSERKERS_CALL);
    let v_oo = s
        .hero(lc)
        .check_cast_parity(Ab::OVERWHELMING_ODDS, Target::None);
    assert!(!matches!(v_oo, Verdict::Illegal(_)), "{v_oo:?}");
    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.expect_cooldown(lc, Ab::OVERWHELMING_ODDS);

    let (mut s, [p, a, lc]) = solo_arena([
        Seat::rad(HeroId::PUDGE).at(MID).level(18),
        lvl18(Team::Dire, HeroId::AXE, 110),
        lvl18(Team::Dire, HeroId::LEGION_COMMANDER, 220),
    ]);
    s.hero(a)
        .cast(Ab::BERSERKERS_CALL)
        .until_effect(p, Ef::BERSERKERS_CALL);
    assert_move_disabled(&s, p);
    s.hero(lc).cast_on(Ab::DUEL, p).until_effect(lc, Ef::DUEL);
    assert_eq!(
        s.hero(lc)
            .check_cast_parity(Ab::OVERWHELMING_ODDS, Target::None),
        Verdict::Legal
    );
}

#[test]
fn legality_parity_storm_spirit_ball_lightning_recast_disabled() {
    let (mut s, [storm, _]) = solo_arena([
        lvl18(Team::Radiant, HeroId::STORM_SPIRIT, 0).refresh(),
        Seat::dire(HeroId::AXE).at(offset(MID, 110, 0)),
    ]);
    let back = offset(MID, -1500, 0);
    s.hero(storm)
        .assert_cast_parity(Ab::BALL_LIGHTNING, back, Verdict::Legal);
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, offset(MID, 2000, 0))
        .until_effect(storm, Ef::BALL_LIGHTNING);
    s.hero(storm)
        .assert_cast_parity(Ab::BALL_LIGHTNING, back, Verdict::Illegal(Rj::Disabled));
}

// =========================================================================
// 7. Focused Privacy Regressions (Shard, Fogged Illusions, Aggro, Activity)
// =========================================================================

fn stage_fogged_manta_lion() -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::LION).at(FAR_FOG).item("item_manta"),
    ])
    .with_fog()
    .with_replay_parity()
    .passive()
    .build();
    let _ = s.spawn_manta_illusions(lion);
    s.hero(lion).at(arena_east(200)).hold();
    s.wait_until(1.s(), "Lion visible to Radiant", |s| s.can_see(axe, lion));
    (s, [axe, lion])
}

#[test]
fn enemy_ability_bar_does_not_leak_hidden_shard_upgrade() {
    let (mut s, [axe, drow]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::DROW_RANGER).east(300).passive(),
    ])
    .build();
    assert!(s.seen_hero(axe, drow).try_ability(Ab::GLACIER).is_none());
    s.hero(drow).shard();
    assert!(
        s.view_of(axe)
            .player(SlotId::of::<1>())
            .unwrap()
            .upgrades()
            .is_none()
    );
    assert!(s.seen_hero(axe, drow).try_ability(Ab::GLACIER).is_none());
}

#[test]
fn level_up_does_not_leak_fogged_enemy_illusions() {
    let (mut s, [axe, lion]) = stage_fogged_manta_lion();
    assert_eq!(
        s.view_of(axe)
            .units()
            .filter(|u| u.team == Team::Dire && u.hero.is_some())
            .count(),
        1
    );
    let level_ups = s
        .measure(axe, |s| {
            s.hero(lion).experience(500);
        })
        .all()
        .filter(|ev| matches!(ev.kind, EventKind::LevelUp { .. }))
        .count();
    assert_eq!(level_ups, 1);
}

#[test]
fn fogged_illusion_expiry_does_not_rotate_visible_hero_handle() {
    let (mut s, [axe, lion]) = stage_fogged_manta_lion();
    let id_before = s.entity_of(axe, lion).expect("Lion visible");
    let fog_ills = s.illusions_of(lion);
    assert_eq!(fog_ills.len(), 2);
    for ill in fog_ills {
        s.hero(lion).destroy(ill);
    }
    s.wait_until(1.s(), "fogged illusions destroyed", |s| {
        s.illusions_of(lion).is_empty()
    });
    assert_eq!(s.entity_of(axe, lion), Some(id_before));
}

#[test]
fn aggro_chasing_does_not_leak_fogged_target_low_hp() {
    let run_escape = |dire_hp_pct: u8| -> (bool, Option<AggroView>) {
        let (low_axe, low_lion, high_fog) = (
            Vec2::from_ints(7906, 10338),
            Vec2::from_ints(7906, 10050),
            Vec2::from_ints(8192, 10624),
        );
        let (mut s, [axe, lion]) = TestServer::arena([
            Seat::rad(HeroId::AXE).at(low_axe),
            Seat::dire(HeroId::LION)
                .at(low_lion)
                .item("item_blink")
                .pools(dire_hp_pct, 100),
        ])
        .with_fog()
        .build();
        s.hero(axe).attack(lion);
        s.advance(100.ms());
        s.hero(lion)
            .face_toward(high_fog)
            .use_item_on("item_blink", high_fog);
        let axe_id = s.view(axe).id;
        let aggro = s
            .view_of(axe)
            .aggro
            .iter()
            .find(|a| a.unit == axe_id)
            .cloned();
        (s.can_see(axe, lion), aggro)
    };
    let ((vis_low, aggro_low), (vis_high, aggro_high)) = (run_escape(20), run_escape(80));
    assert!(!vis_low && !vis_high);
    assert_eq!(aggro_low, aggro_high);
    assert_ne!(aggro_low.as_ref().map(|a| a.chasing), Some(true));
}

#[test]
fn live_enemy_view_activity_does_not_unmask_disguising_illusion() {
    let (mut s, [axe, lich]) = TestServer::arena([
        Seat::rad(HeroId::AXE).items(["item_manta", "item_phase_boots"]),
        Seat::dire(HeroId::LICH).east(400),
    ])
    .with_fog()
    .passive()
    .build();
    let _ = s.spawn_manta_illusions(axe);
    s.hero(axe).use_item("item_phase_boots").until_cast();

    let dire_axes: Vec<_> = s
        .view_of(lich)
        .units()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::AXE))
        .collect();
    assert_eq!(dire_axes.len(), 3);
    assert!(
        dire_axes
            .windows(2)
            .all(|p| p[0].move_speed == p[1].move_speed)
    );
    let rates: Vec<(u32, ActivityFlags)> = dire_axes
        .iter()
        .map(|u| (u.activity.rate_bp, u.activity.modifiers))
        .collect();
    assert!(rates.windows(2).all(|p| p[0] == p[1]), "rates={rates:?}");
}

#[test]
fn wall_zone_clips_to_visible_segment_without_revealing_fogged_caster() {
    use dotaoss_proto::{GroundZoneView, ZoneShape};

    let macropyre_zones = |s: &TestServer, seat: SeatHandle| -> Vec<GroundZoneView> {
        s.view_of(seat)
            .as_view()
            .ground_zones
            .iter()
            .copied()
            .filter(|z| z.inflictor == Inflictor::Ability(Ab::MACROPYRE))
            .collect()
    };

    // 1. Viewer near the far end at night: caster and start circle are beyond night vision.
    let mut observed_far_offsets = 0usize;
    for (dx, dy) in [
        (1400, 700),
        (1400, -700),
        (1500, 600),
        (1500, -600),
        (1300, 720),
        (1600, 500),
        (1600, -500),
    ] {
        let (mut s, [jak, foe]) = TestServer::arena([
            Seat::rad(HeroId::JAKIRO)
                .level(20)
                .skills(&[(Ab::MACROPYRE, 1)]),
            Seat::dire(HeroId::SVEN).at(offset(ARENA_WEST, dx, dy)),
        ])
        .with_fog()
        .night()
        .with_replay_parity()
        .passive()
        .build();
        s.advance(300.ms());
        let mark = s.checkpoint();
        let caster_pos = s.view(jak).pos;
        s.hero(jak)
            .cast_on(Ab::MACROPYRE, arena_east(500))
            .until_cast();
        s.advance(200.ms());
        let viewer_pos = s.view(foe).pos;
        let vision = s.view(foe).vision_radius().map(Fixed::to_int).unwrap_or(0);
        let sees_caster = s
            .view_of(foe)
            .as_view()
            .units
            .iter()
            .any(|u| u.hero == Some(HeroId::JAKIRO));
        let told = macropyre_zones(&s, foe);
        if !told.is_empty() {
            observed_far_offsets += 1;
        }
        for z in &told {
            let ZoneShape::Wall { end, half_width } = z.shape else {
                panic!("Macropyre must project ZoneShape::Wall, got {:?}", z.shape);
            };
            if !sees_caster {
                assert_ne!(
                    z.at, caster_pos,
                    "wall start must be clipped and not reveal fogged caster at ({dx},{dy})"
                );
            }
            for pt in [z.at, end] {
                let d_x = i64::from(viewer_pos.x.to_int() - pt.x.to_int());
                let d_y = i64::from(viewer_pos.y.to_int() - pt.y.to_int());
                let dist = ((d_x * d_x + d_y * d_y) as f64).sqrt();
                assert!(
                    dist <= f64::from(vision + half_width + 4),
                    "clipped wall endpoint {pt:?} exceeds viewer sight {vision}+{half_width} at ({dx},{dy}): dist={dist}"
                );
            }
        }
        s.assert_all_replay_parity_since(mark);
    }
    assert!(
        observed_far_offsets >= 6,
        "expected at least 6 far-end offsets to observe the clipped wall, got {observed_far_offsets}"
    );

    // 2. Viewer positioned beside the middle of a long wall (both ends in fog) still sees the visible middle.
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(20)
            .scepter()
            .skills(&[(Ab::MACROPYRE, 3)]),
        Seat::dire(HeroId::SVEN).at(offset(ARENA_WEST, 900, 700)),
    ])
    .with_fog()
    .night()
    .passive()
    .build();
    s.advance(300.ms());
    let caster_pos = s.view(jak).pos;
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_east(500))
        .until_cast();
    s.advance(200.ms());
    let own = macropyre_zones(&s, jak);
    let ZoneShape::Wall { end: full_end, .. } = own[0].shape else {
        panic!("expected Wall");
    };
    let told = macropyre_zones(&s, foe);
    assert!(
        !told.is_empty(),
        "viewer seeing only the middle of a long wall must receive the clipped middle segment"
    );
    let ZoneShape::Wall {
        end: clipped_end, ..
    } = told[0].shape
    else {
        panic!("expected Wall");
    };
    assert_ne!(told[0].at, caster_pos);
    assert_ne!(clipped_end, full_end);
}

#[test]
fn illusion_hides_upgrades_hero_consumes_in_fog() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SVEN).level(20).east(400),
    ])
    .with_fog()
    .passive()
    .build();
    s.advance(300.ms());
    let images = s.spawn_manta_illusions(sven);
    assert!(!images.is_empty());
    s.hero(sven).at(FAR_FOG);
    s.advance(500.ms());
    let seen_upgrades = |s: &TestServer| {
        s.view_of(axe)
            .as_view()
            .units
            .iter()
            .filter(|u| u.hero == Some(HeroId::SVEN))
            .map(|u| u.upgrades)
            .collect::<Vec<_>>()
    };
    let before = seen_upgrades(&s);
    assert!(!before.is_empty());
    s.hero(sven).shard();
    s.hero(sven).scepter();
    s.advance(500.ms());
    let after = seen_upgrades(&s);
    assert_eq!(
        before, after,
        "an illusion in sight must not reveal upgrades consumed by its fogged hero"
    );
}

#[test]
fn illusion_keeps_upgrades_hero_held_at_creation_when_hero_enters_fog() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SVEN).level(20).east(400),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(sven).shard();
    s.hero(sven).scepter();
    s.advance(300.ms());
    s.spawn_manta_illusions(sven);
    let seen_upgrades = |s: &TestServer| {
        s.view_of(axe)
            .as_view()
            .units
            .iter()
            .filter(|u| u.hero == Some(HeroId::SVEN))
            .map(|u| u.upgrades)
            .collect::<Vec<_>>()
    };
    let with_hero = seen_upgrades(&s);
    assert_eq!(with_hero.len(), 3);
    assert!(with_hero.iter().all(|u| u.shard && u.scepter));
    s.hero(sven).at(FAR_FOG);
    s.advance(500.ms());
    let in_fog = seen_upgrades(&s);
    assert_eq!(in_fog.len(), 2);
    assert!(
        in_fog.iter().all(|u| u.shard && u.scepter),
        "illusions must keep their hero's creation-time upgrades when the hero enters fog"
    );
}

#[test]
fn morphed_morphling_illusion_keeps_copied_hero_template_in_fog_and_replay() {
    let axe_template = dotaoss_proto::UnitTemplateId::of_key("npc_dota_hero_axe");
    assert!(axe_template.is_some());
    let (mut s, [morph, axe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(18)
            .learn(Ab::MORPH, 3)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).east(400).level(18),
    ])
    .with_fog()
    .with_replay_parity()
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(morph).cast_on(Ab::MORPH, axe).until_cast();
    s.advance(300.ms());
    s.spawn_manta_illusions(morph);
    let seen_templates = |s: &TestServer| {
        s.view_of(axe)
            .as_view()
            .units
            .iter()
            .filter(|u| u.team == Team::Radiant && u.kind == Uk::Hero)
            .map(|u| u.template)
            .collect::<Vec<_>>()
    };
    let with_hero = seen_templates(&s);
    assert_eq!(with_hero.len(), 3);
    assert!(
        with_hero.iter().all(|&t| t == axe_template),
        "morphed Morphling and Manta illusions must share the copied hero template while visible: {with_hero:?}"
    );
    s.hero(morph).at(FAR_FOG);
    s.advance(300.ms());
    let in_fog = seen_templates(&s);
    assert_eq!(in_fog.len(), 2);
    assert!(
        in_fog.iter().all(|&t| t == axe_template),
        "morphed Morphling illusions must keep the copied hero template when the real hero enters fog: {in_fog:?}"
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn mischief_beside_creep_matches_a_real_lane_creep_sheet_in_live_and_replay() {
    // Minute 0:00 (wave 1, 0 upgrades) and minute 10:30 (wave 22, 1 upgrade after 7:30,
    // even wave without a Flagbearer aura so plain melee lane creeps carry no aura buff).
    for (seconds, expected_hp, expected_dmg) in [(0u32, 550, 21), (630u32, 562, 22)] {
        for walking in [false, true] {
            // For the standing case, place passive Dire Axe 400u east so a Radiant melee creep
            // stops beside him (MOVING unset) while MK stands 160u east (inside 200u mimic radius
            // of the creep and outside 200u reveal radius of Axe).
            // For the walking case, place Axe 900u east so real melee creeps march (`MOVING` set)
            // while MK walks (`MOVING` set).
            let (mk_spot, creep_spawn, foe_spot) = if walking {
                (ARENA_WEST, offset(ARENA_WEST, 60, 60), arena_east(900))
            } else {
                (arena_east(160), arena_east(260), arena_east(400))
            };
            let (mut s, [mk, foe]) = TestServer::arena([
                Seat::rad(HeroId::MONKEY_KING).at(mk_spot).level(10),
                Seat::dire(HeroId::AXE).at(foe_spot).level(18),
            ])
            .with_replay_parity()
            .passive()
            .build();
            if seconds > 0 {
                s.set_game_time(seconds);
                s.advance(200.ms());
            }
            s.create_creeps(mk, false, creep_spawn);
            if !walking {
                s.wait_until(
                    3.s(),
                    "a real melee lane creep stops in range of passive Axe",
                    |s| {
                        s.view_of(foe).units.iter().any(|u| {
                            u.kind == Uk::CreepMelee
                                && u.team == Team::Radiant
                                && (u.activity.modifiers.bits & ActivityFlags::MOVING) == 0
                        })
                    },
                );
                let creep_pos = s
                    .view_of(foe)
                    .units
                    .iter()
                    .find(|u| {
                        u.kind == Uk::CreepMelee
                            && u.team == Team::Radiant
                            && (u.activity.modifiers.bits & ActivityFlags::MOVING) == 0
                    })
                    .expect("stationary real melee lane creep present")
                    .pos;
                s.hero(mk).at(offset(creep_pos, -140, 0)).hold();
                s.advance(100.ms());
            } else {
                s.advance(100.ms());
            }
            let mark = s.checkpoint();
            s.hero(mk).cast(Ab::MISCHIEF).until_cast();
            if walking {
                s.hero(mk).move_to(offset(mk_spot, 0, 700));
            }
            s.advance(500.ms());
            let at = s.view(mk).pos;
            let enemy_view = s.view_of(foe);
            let mut creeps = enemy_view
                .units
                .iter()
                .filter(|u| u.kind == Uk::CreepMelee && u.team == Team::Radiant)
                .cloned();
            let (fake, real): (Vec<_>, Vec<_>) = creeps.by_ref().partition(|u| u.pos == at);
            let mut fake = fake
                .into_iter()
                .next()
                .expect("creep-disguised Monkey King visible");
            let mut real = real
                .into_iter()
                .find(|u| ((u.activity.modifiers.bits & ActivityFlags::MOVING) != 0) == walking)
                .unwrap_or_else(|| {
                    panic!(
                        "t={seconds}s walking={walking}: no real melee lane creep matching walking state"
                    )
                });
            assert_eq!(
                (fake.activity.modifiers.bits & ActivityFlags::MOVING) != 0,
                walking,
                "t={seconds}s walking={walking}: Mischief creep MOVING flag must match MK movement"
            );
            assert_eq!(fake.max_hp, expected_hp);
            assert_eq!(fake.attack_damage, expected_dmg);
            assert_eq!(fake.action, None);
            // Normalize only identity, placement, and facing — never overwrite `activity`.
            // In the standing case the real creep is stationary because it is swinging at passive
            // Axe (attack_point + attack_backswing fills the cycle), so clear only its live swing
            // action while keeping `activity` untouched.
            fake.id = real.id;
            fake.pos = real.pos;
            fake.facing = real.facing;
            if !walking {
                real.action = None;
            }
            assert_eq!(
                fake, real,
                "t={seconds}s walking={walking}: Mischief beside a lane creep must match every field of a real melee lane creep sheet including activity and wave upgrades"
            );
            assert!(
                enemy_view.planted_trees.is_empty(),
                "creep-disguised Mischief must not emit an open-ground tree"
            );
            s.assert_all_replay_parity_since(mark);
        }
    }
}

#[test]
fn mischief_open_ground_tree_does_not_provoke_enemy_hero_aggro_in_live_and_replay() {
    let run = |real_tree: bool| {
        let (mut s, [rad, drow, _axe]) = TestServer::arena([
            Seat::rad(if real_tree {
                HeroId::LION
            } else {
                HeroId::MONKEY_KING
            })
            .at(ARENA_WEST)
            .level(10)
            .item(ItemId::IRON_BRANCH),
            Seat::dire(HeroId::DROW_RANGER)
                .at(offset(ARENA_WEST, 550, 0))
                .level(18),
            Seat::dire(HeroId::AXE)
                .at(offset(ARENA_WEST, -300, 0))
                .level(18),
        ])
        .day()
        .with_fog()
        .with_replay_parity()
        .passive()
        .build();
        s.advance(100.ms());
        let mark = s.checkpoint();
        if real_tree {
            s.hero(rad)
                .use_item_on(ItemId::IRON_BRANCH, ARENA_WEST)
                .until_cast();
            s.hero(rad).at(FAR_FOG);
            s.advance(300.ms());
        } else {
            s.hero(rad).cast(Ab::MISCHIEF).until_cast();
            s.advance(300.ms());
        }

        let dire_view = s.view_of(drow).as_view();
        assert_eq!(
            dire_view.planted_trees.len(),
            1,
            "real_tree={real_tree}: Dire must see one planted tree at ARENA_WEST"
        );
        assert!(
            dire_view.units.iter().all(|u| {
                u.hero != Some(HeroId::MONKEY_KING)
                    && !u.pos.within(ARENA_WEST, Fixed::from_int(250))
            }),
            "real_tree={real_tree}: Dire must carry no unit at ARENA_WEST"
        );
        assert!(
            !dire_view.aggro.iter().any(|entry| entry.aggressive),
            "real_tree={real_tree}: neither Drow (550u) nor Axe (300u) may report aggressive=true beside a tree: {:?}",
            dire_view.aggro
        );
        s.assert_all_replay_parity_since(mark);

        if !real_tree {
            // Control: untransforming immediately provokes Drow Ranger (550u < 625 + 150).
            let mark_reveal = s.checkpoint();
            s.hero(rad).cast(Ab::UNTRANSFORM).until_cast();
            s.advance(200.ms());
            let drow_id = s.view(drow).id;
            assert!(
                s.view_of(drow)
                    .as_view()
                    .aggro
                    .iter()
                    .any(|entry| entry.unit == drow_id && entry.aggressive),
                "control: revealing Monkey King at 550u must provoke Drow Ranger"
            );
            s.assert_all_replay_parity_since(mark_reveal);
        }
    };
    run(false);
    run(true);
}

#[test]
fn mischief_beside_flagbearer_super_mega_and_across_upgrade_boundary() {
    use dotaoss_proto::{CreepSide, CreepTier};

    let assert_matches_real_melee = |s: &TestServer,
                                     mk: SeatHandle,
                                     foe: SeatHandle,
                                     expected_tier: CreepTier,
                                     expected_hp: i32,
                                     expected_dmg: i32,
                                     expect_inspired: bool,
                                     walking: bool,
                                     label: &str| {
        let at = s.view(mk).pos;
        let enemy_view = s.view_of(foe);
        let (fake, real): (Vec<_>, Vec<_>) = enemy_view
            .units
            .iter()
            .filter(|u| u.kind == Uk::CreepMelee && u.team == Team::Radiant)
            .cloned()
            .partition(|u| u.pos == at);
        let mut fake = fake
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("{label}: creep-disguised Monkey King must be visible"));
        let mut real = real
            .into_iter()
            .filter(|u| {
                u.creep_tier == Some(expected_tier)
                    && ((u.activity.modifiers.bits & ActivityFlags::MOVING) != 0) == walking
            })
            .min_by_key(|u| u.pos.distance_squared(at))
            .unwrap_or_else(|| {
                panic!("{label}: real {expected_tier:?} melee creep (walking={walking}) must exist")
            });
        assert_eq!(fake.creep_tier, Some(expected_tier), "{label}: tier");
        assert_eq!(fake.max_hp, expected_hp, "{label}: max_hp");
        assert_eq!(fake.attack_damage, expected_dmg, "{label}: attack_damage");
        assert_eq!(
            (fake.activity.modifiers.bits & ActivityFlags::MOVING) != 0,
            walking,
            "{label}: MOVING flag"
        );
        assert_eq!(
            fake.effects.iter().any(|e| e.id == Ef::INSPIRED),
            expect_inspired,
            "{label}: Flagbearer Inspiration Aura presence"
        );
        // Normalize only identity, placement, facing, live damage/action, and per-unit effect key;
        // never overwrite `activity`.
        fake.id = real.id;
        fake.pos = real.pos;
        fake.facing = real.facing;
        real.action = None;
        real.hp = real.max_hp;
        if let (Some(fe), Some(re)) = (fake.effects.first_mut(), real.effects.first()) {
            fe.key = re.key;
        }
        assert_eq!(
            fake, real,
            "{label}: Mischief disguise must match every field of the nearby real melee creep"
        );
    };

    // 1. Minute 8 (480s) & Minute 16 (960s) with Flagbearer Inspiration Aura active.
    for (seconds, expected_hp, expected_dmg, expected_mr_bp) in
        [(480u32, 562, 22, 400), (960u32, 574, 23, 800)]
    {
        let (mut s, [mk, foe]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING).level(10),
            Seat::dire(HeroId::AXE).level(18),
        ])
        .at_game_time(seconds)
        .with_replay_parity()
        .passive()
        .build();
        s.spawn_creeps();
        s.advance(100.ms());
        let fb_pos = s
            .view_of(foe)
            .units
            .iter()
            .find(|u| u.kind == Uk::CreepFlagbearer && u.team == Team::Radiant)
            .expect("Flagbearer spawns on even-minute wave")
            .pos;
        let melee_pos = s
            .view_of(foe)
            .units
            .iter()
            .filter(|u| u.kind == Uk::CreepMelee && u.team == Team::Radiant)
            .min_by_key(|u| u.pos.distance_squared(fb_pos))
            .expect("Radiant melee creep beside Flagbearer")
            .pos;
        s.hero(mk).at(offset(melee_pos, -80, 0)).hold();
        s.hero(foe).at(offset(melee_pos, 450, 0)).hold();
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.hero(mk).move_to(offset(melee_pos, 250, 250));
        s.advance(200.ms());
        assert_matches_real_melee(
            &s,
            mk,
            foe,
            CreepTier::Normal,
            expected_hp,
            expected_dmg,
            true,
            true,
            &format!("t={seconds}s flagbearer"),
        );
        let at = s.view(mk).pos;
        let mk_view = s
            .view_of(foe)
            .units
            .iter()
            .find(|u| u.pos == at)
            .cloned()
            .expect("disguised MK");
        assert_eq!(
            mk_view.magic_resist,
            dotaoss_core::MagicResist::basis_points(expected_mr_bp).shown(),
            "t={seconds}s: Flagbearer aura magic resist must match real creeps"
        );
        s.assert_all_replay_parity_since(mark);
    }

    // 2. Super creeps (enemy mid melee barracks fallen: 700/45) and Mega creeps (all Dire
    //    barracks fallen: 1270/105).
    {
        let (mut s, [mk, foe]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING).level(10),
            Seat::dire(HeroId::AXE).level(18),
        ])
        .immortal_structures(false)
        .at_game_time(0)
        .with_replay_parity()
        .passive()
        .build();
        for tier in 1..=3 {
            let t = s.tower(mk, Team::Dire, rules::LANE_MID, tier);
            s.hero(mk).destroy(t);
        }
        let mid_melee_rax = s.barracks(mk, Team::Dire, rules::LANE_MID, false);
        s.hero(mk).destroy(mid_melee_rax);
        s.kill_creeps(CreepSide::All);
        s.spawn_creeps();
        s.advance(100.ms());

        let super_pos = s
            .view_of(foe)
            .units
            .iter()
            .find(|u| {
                u.kind == Uk::CreepMelee
                    && u.team == Team::Radiant
                    && u.creep_tier == Some(CreepTier::Super)
            })
            .expect("Super Radiant melee creep spawned in mid lane")
            .pos;
        s.hero(mk).at(offset(super_pos, -80, 0)).hold();
        s.hero(foe).at(offset(super_pos, 450, 0)).hold();
        s.advance(100.ms());
        let mark_super = s.checkpoint();
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.hero(mk).move_to(offset(super_pos, 250, 250));
        s.advance(200.ms());
        assert_matches_real_melee(
            &s,
            mk,
            foe,
            CreepTier::Super,
            700,
            45,
            false,
            true,
            "super melee lane",
        );
        s.assert_all_replay_parity_since(mark_super);

        s.hero(mk).cast(Ab::UNTRANSFORM).until_cast();
        s.hero(mk).refresh();
        s.advance(100.ms());
        for lane in [rules::LANE_TOP, rules::LANE_MID, rules::LANE_BOT] {
            for tier in 1..=3 {
                if let Some(t) = s.try_tower(mk, Team::Dire, lane, tier) {
                    s.hero(mk).destroy(t);
                }
            }
            for ranged in [false, true] {
                if let Some(rax) = s.try_barracks(mk, Team::Dire, lane, ranged) {
                    s.hero(mk).destroy(rax);
                }
            }
        }
        s.kill_creeps(CreepSide::All);
        s.spawn_creeps();
        s.advance(100.ms());
        let mega_pos = s
            .view_of(foe)
            .units
            .iter()
            .find(|u| {
                u.kind == Uk::CreepMelee
                    && u.team == Team::Radiant
                    && u.creep_tier == Some(CreepTier::Mega)
                    && u.effects.is_empty()
                    && u.move_speed == Fixed::from_int(325)
            })
            .expect("Mega Radiant melee creep spawned")
            .pos;
        s.hero(mk).at(offset(mega_pos, -80, 0)).hold();
        s.hero(foe).at(offset(mega_pos, 450, 0)).hold();
        s.advance(100.ms());
        let mark_mega = s.checkpoint();
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.hero(mk).move_to(offset(mega_pos, 250, 250));
        s.advance(200.ms());
        assert_matches_real_melee(
            &s,
            mk,
            foe,
            CreepTier::Mega,
            1270,
            105,
            false,
            true,
            "mega melee lane",
        );
        s.assert_all_replay_parity_since(mark_mega);
    }

    // 3. Cast Mischief at 7:27 (447s) beside the 7:00 wave (550/21) and hold past 7:30 (450s):
    //    MK must keep 550/21 matching the 7:00 wave beside him instead of jumping to 562/22.
    {
        let rad_mid_t2 = map_of(DOTA_ID)
            .radiant_towers
            .iter()
            .find(|&&(lane, tier, _)| lane == rules::LANE_MID && tier == 2)
            .expect("Radiant mid tier-2 tower")
            .2;
        let wave_spot = offset(rad_mid_t2, 200, 200);
        let (mut s, [mk, foe]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING).at(wave_spot).level(10),
            Seat::dire(HeroId::AXE)
                .at(offset(wave_spot, 900, -400))
                .level(18),
        ])
        .at_game_time(420)
        .with_replay_parity()
        .passive()
        .build();
        s.create_creeps(mk, false, offset(wave_spot, 80, 80));
        s.advance(100.ms());
        s.set_game_time(447);
        s.advance(100.ms());

        let creep_pos = s
            .view_of(foe)
            .units
            .iter()
            .find(|u| u.kind == Uk::CreepMelee && u.team == Team::Radiant)
            .expect("7:00 wave Radiant melee creep")
            .pos;
        s.hero(mk).at(offset(creep_pos, -80, -80)).hold();
        s.hero(foe).at(offset(creep_pos, 900, -400)).hold();
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.hero(mk).move_to(offset(creep_pos, 1800, 1800));
        s.advance(200.ms());
        assert_matches_real_melee(
            &s,
            mk,
            foe,
            CreepTier::Normal,
            550,
            21,
            true,
            true,
            "7:27 before boundary",
        );

        // Advance past 7:30 (450s) while holding Mischief.
        s.advance(4.s());
        assert!(
            s.view_of(foe).as_view().clock.game > 450 * rules::TICKS_PER_SECOND as i32,
            "game clock must have crossed 7:30"
        );
        assert_matches_real_melee(
            &s,
            mk,
            foe,
            CreepTier::Normal,
            550,
            21,
            true,
            true,
            "7:31 after boundary",
        );
        let at_731 = s.view(mk).pos;
        let mk_731 = s
            .view_of(foe)
            .units
            .iter()
            .find(|u| u.pos == at_731)
            .cloned()
            .expect("disguised MK at 7:31");
        assert_eq!(
            mk_731.magic_resist,
            dotaoss_core::MagicResist::basis_points(400).shown(),
            "7:31: Flagbearer aura magic resist must tick to 4% while wave HP/damage stays 550/21"
        );
        s.assert_all_replay_parity_since(mark);
    }
}

#[test]
fn mischief_open_ground_landed_event_parity_for_enemy_storm_bolt_and_allied_mist_coil() {
    fn normalize_event(mut ev: EventKind) -> EventKind {
        ev.visit_ids(&mut |id| *id = EntityId::new(0, 0));
        ev
    }

    // 1. Enemy Sven Storm Bolt cast before MK hides: MK hides as an open-ground tree while the
    //    bolt is in flight, and Dire still receives its own Storm Bolt Landed in both live and
    //    replay views when the bolt arrives.
    {
        let (mut s, [mk, sven]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING).at(ARENA_WEST).level(10),
            Seat::dire(HeroId::SVEN)
                .at(offset(ARENA_WEST, 550, 0))
                .level(18)
                .learn(Ab::STORM_BOLT, 1),
        ])
        .day()
        .with_fog()
        .with_replay_parity()
        .passive()
        .build();
        s.advance(100.ms());
        s.hero(sven).cast_on(Ab::STORM_BOLT, mk).until_cast();
        let mark = s.checkpoint();
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.advance(100.ms());
        assert!(
            s.view_of(sven).as_view().units.iter().all(|u| {
                u.hero != Some(HeroId::MONKEY_KING)
                    && !u.pos.within(ARENA_WEST, Fixed::from_int(250))
            }) && s.view_of(sven).as_view().planted_trees.len() == 1,
            "MK must be hidden as an open-ground tree while Storm Bolt is in flight"
        );
        s.advance(1500.ms());
        let live_events: Vec<_> = s
            .events_for(sven)
            .since(mark)
            .all()
            .map(|ev| (ev.time, normalize_event(ev.kind.clone())))
            .collect();
        let replay_events: Vec<_> = s
            .project_replay_events(Team::Dire)
            .into_iter()
            .filter(|ev| ev.time > mark.time())
            .map(|ev| (ev.time, normalize_event(ev.kind)))
            .collect();
        assert_eq!(
            live_events, replay_events,
            "Dire live and replay events must match for Storm Bolt landing on disguised MK"
        );
        let dire_landed = live_events
            .iter()
            .filter(|(_, kind)| {
                matches!(
                    kind,
                    EventKind::Landed {
                        inflictor: Inflictor::Ability(Ab::STORM_BOLT),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            dire_landed, 1,
            "Dire must receive its own Storm Bolt Landed event in live and replay"
        );
        s.assert_all_replay_parity_since(mark);
    }

    // 2. Allied Abaddon Mist Coil landing on open-ground tree-disguised MK:
    //    Radiant receives Landed while Dire receives zero Landed events in both live and replay.
    {
        let (mut s, [mk, abaddon, axe]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING).at(ARENA_WEST).level(10),
            Seat::rad(HeroId::ABADDON)
                .at(offset(ARENA_WEST, -350, 0))
                .level(18)
                .learn(Ab::MIST_COIL, 4),
            Seat::dire(HeroId::AXE)
                .at(offset(ARENA_WEST, 450, 0))
                .level(18),
        ])
        .day()
        .with_fog()
        .with_replay_parity()
        .passive()
        .build();
        s.advance(100.ms());
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.advance(300.ms());

        let mark = s.checkpoint();
        s.hero(abaddon).cast_on(Ab::MIST_COIL, mk).until_cast();
        s.wait_until(2.s(), "allied Mist Coil lands on disguised MK", |s| {
            s.events_for(abaddon).since(mark).all().any(|ev| {
                matches!(
                    ev.kind,
                    EventKind::Landed {
                        inflictor: Inflictor::Ability(Ab::MIST_COIL),
                        ..
                    }
                )
            })
        });
        s.advance(100.ms());

        let live_events: Vec<_> = s
            .events_for(axe)
            .since(mark)
            .all()
            .map(|ev| (ev.time, normalize_event(ev.kind.clone())))
            .collect();
        let replay_events: Vec<_> = s
            .project_replay_events(Team::Dire)
            .into_iter()
            .filter(|ev| ev.time > mark.time())
            .map(|ev| (ev.time, normalize_event(ev.kind)))
            .collect();
        assert_eq!(
            live_events, replay_events,
            "Dire live and replay events must match for allied Mist Coil on disguised MK"
        );
        let dire_landed: Vec<_> = live_events
            .iter()
            .filter(|(_, kind)| matches!(kind, EventKind::Landed { .. }))
            .collect();
        assert!(
            dire_landed.is_empty(),
            "Dire must not receive allied Mist Coil Landed on tree-disguised MK: {dire_landed:?}"
        );
        s.assert_all_replay_parity_since(mark);
    }
}

#[test]
fn qop_scream_of_pain_fogged_invisible_target_landed_event_parity() {
    fn normalize_event(mut ev: EventKind) -> EventKind {
        ev.visit_ids(&mut |id| *id = EntityId::new(0, 0));
        ev
    }

    let count_scream_landed = |events: &[(Duration, EventKind)]| {
        events
            .iter()
            .filter(|(_, kind)| {
                matches!(
                    kind,
                    EventKind::Landed {
                        inflictor: Inflictor::Ability(Ab::SCREAM_OF_PAIN),
                        ..
                    }
                )
            })
            .count()
    };

    // 1. Invisible enemy in fog: QoP receives zero Scream of Pain projectiles or Landed events in
    //    both live and replay views, while Dire receives the Landed event in both live and replay.
    {
        let (mut s, [qop, foe]) = TestServer::arena([
            Seat::rad(HeroId::QUEEN_OF_PAIN)
                .level(20)
                .learn(Ab::SCREAM_OF_PAIN, 4),
            Seat::dire(HeroId::PUDGE).east(400),
        ])
        .with_fog()
        .day()
        .with_replay_parity()
        .passive()
        .build();
        s.grant_rune(foe, RuneKind::Invisibility);
        s.wait_status(foe, Sf::INVISIBLE);
        s.hero(foe).at(arena_east(400));
        s.advance(50.ms());
        assert!(!s.can_see(qop, foe));

        let mark = s.checkpoint();
        let hp0 = s.view(foe).hp;
        s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
        assert!(s.view_of(qop).projectiles.is_empty());
        s.advance(800.ms());
        assert!(hp0 - s.view(foe).hp >= 200);

        let rad_live: Vec<_> = s
            .events_for(qop)
            .since(mark)
            .all()
            .map(|ev| (ev.time, normalize_event(ev.kind.clone())))
            .collect();
        let rad_replay: Vec<_> = s
            .project_replay_events(Team::Radiant)
            .into_iter()
            .filter(|ev| ev.time > mark.time())
            .map(|ev| (ev.time, normalize_event(ev.kind)))
            .collect();
        assert_eq!(
            rad_live, rad_replay,
            "Radiant live and replay events must match for Scream hitting invisible enemy"
        );
        assert_eq!(
            count_scream_landed(&rad_live),
            0,
            "Radiant must not receive Scream of Pain Landed for invisible enemy in live or replay"
        );

        let dire_live: Vec<_> = s
            .events_for(foe)
            .since(mark)
            .all()
            .map(|ev| (ev.time, normalize_event(ev.kind.clone())))
            .collect();
        let dire_replay: Vec<_> = s
            .project_replay_events(Team::Dire)
            .into_iter()
            .filter(|ev| ev.time > mark.time())
            .map(|ev| (ev.time, normalize_event(ev.kind)))
            .collect();
        assert_eq!(
            dire_live, dire_replay,
            "Dire live and replay events must match for Scream hitting invisible enemy"
        );
        assert_eq!(
            count_scream_landed(&dire_live),
            1,
            "Dire must receive Scream of Pain Landed in both live and replay"
        );
        s.assert_all_replay_parity_since(mark);
    }

    // 2. Visible enemy control: both sides receive Scream of Pain Landed in live and replay.
    {
        let (mut s, [qop, foe]) = TestServer::arena([
            Seat::rad(HeroId::QUEEN_OF_PAIN)
                .level(20)
                .learn(Ab::SCREAM_OF_PAIN, 4),
            Seat::dire(HeroId::PUDGE).east(400),
        ])
        .with_fog()
        .day()
        .with_replay_parity()
        .passive()
        .build();
        s.advance(50.ms());
        assert!(s.can_see(qop, foe));

        let mark = s.checkpoint();
        s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
        s.advance(800.ms());

        let rad_live: Vec<_> = s
            .events_for(qop)
            .since(mark)
            .all()
            .map(|ev| (ev.time, normalize_event(ev.kind.clone())))
            .collect();
        let rad_replay: Vec<_> = s
            .project_replay_events(Team::Radiant)
            .into_iter()
            .filter(|ev| ev.time > mark.time())
            .map(|ev| (ev.time, normalize_event(ev.kind)))
            .collect();
        assert_eq!(rad_live, rad_replay);
        assert_eq!(
            count_scream_landed(&rad_live),
            1,
            "Radiant must receive Scream of Pain Landed for visible enemy in live and replay"
        );

        let dire_live: Vec<_> = s
            .events_for(foe)
            .since(mark)
            .all()
            .map(|ev| (ev.time, normalize_event(ev.kind.clone())))
            .collect();
        let dire_replay: Vec<_> = s
            .project_replay_events(Team::Dire)
            .into_iter()
            .filter(|ev| ev.time > mark.time())
            .map(|ev| (ev.time, normalize_event(ev.kind)))
            .collect();
        assert_eq!(dire_live, dire_replay);
        assert_eq!(count_scream_landed(&dire_live), 1);
        s.assert_all_replay_parity_since(mark);
    }
}

#[test]
fn shuriken_toss_fogged_target_landed_event_parity() {
    fn normalize_event(mut ev: EventKind) -> EventKind {
        ev.visit_ids(&mut |id| *id = EntityId::new(0, 0));
        ev
    }

    let count_shuriken_landed = |events: &[(Duration, EventKind)]| {
        events
            .iter()
            .filter(|(_, kind)| {
                matches!(
                    kind,
                    EventKind::Landed {
                        inflictor: Inflictor::Ability(Ab::SHURIKEN_TOSS),
                        ..
                    }
                )
            })
            .count()
    };

    // 1. Bounty Hunter throws Shuriken Toss at a visible enemy and loses sight during flight:
    //    `land_shuriken` removes the missile from `self.tracking` before announcing impact, yet
    //    Bounty Hunter's side must still receive 0 `Landed` events in both live and replay while
    //    Dire receives 1 in both live and replay with exact event parity on both sides.
    {
        let (mut s, [bh, foe]) = TestServer::arena([
            Seat::rad(HeroId::BOUNTY_HUNTER)
                .level(20)
                .learn(Ab::SHURIKEN_TOSS, 4),
            Seat::dire(HeroId::PUDGE).east(400),
        ])
        .with_fog()
        .day()
        .with_replay_parity()
        .passive()
        .build();
        s.advance(50.ms());
        assert!(s.can_see(bh, foe));

        let mark = s.checkpoint();
        let hp0 = s.view(foe).hp;
        s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
        s.hero(bh).at(FAR_FOG);
        s.advance(100.ms());
        assert!(
            !s.can_see(bh, foe),
            "Bounty Hunter must lose sight of the target while Shuriken Toss is still in flight"
        );
        assert_eq!(
            s.view(foe).hp,
            hp0,
            "Shuriken Toss must still be in flight after Bounty Hunter loses sight"
        );
        s.advance(600.ms());
        assert!(
            hp0 - s.view(foe).hp >= 200,
            "Shuriken Toss must still hit the fogged enemy (hp0={hp0}, now={})",
            s.view(foe).hp
        );

        let rad_live: Vec<_> = s
            .events_for(bh)
            .since(mark)
            .all()
            .map(|ev| (ev.time, normalize_event(ev.kind.clone())))
            .collect();
        let rad_replay: Vec<_> = s
            .project_replay_events(Team::Radiant)
            .into_iter()
            .filter(|ev| ev.time > mark.time())
            .map(|ev| (ev.time, normalize_event(ev.kind)))
            .collect();
        assert_eq!(
            rad_live, rad_replay,
            "Radiant live and replay events must match for Shuriken Toss landing in fog"
        );
        assert_eq!(
            count_shuriken_landed(&rad_live),
            0,
            "Radiant must not receive Shuriken Toss Landed for a fogged enemy in live or replay"
        );

        let dire_live: Vec<_> = s
            .events_for(foe)
            .since(mark)
            .all()
            .map(|ev| (ev.time, normalize_event(ev.kind.clone())))
            .collect();
        let dire_replay: Vec<_> = s
            .project_replay_events(Team::Dire)
            .into_iter()
            .filter(|ev| ev.time > mark.time())
            .map(|ev| (ev.time, normalize_event(ev.kind)))
            .collect();
        assert_eq!(
            dire_live, dire_replay,
            "Dire live and replay events must match for Shuriken Toss landing in fog"
        );
        assert_eq!(
            count_shuriken_landed(&dire_live),
            1,
            "Dire must receive Shuriken Toss Landed in both live and replay"
        );
        s.assert_all_replay_parity_since(mark);
    }

    // 2. Visible enemy control: both sides receive Shuriken Toss Landed in live and replay.
    {
        let (mut s, [bh, foe]) = TestServer::arena([
            Seat::rad(HeroId::BOUNTY_HUNTER)
                .level(20)
                .learn(Ab::SHURIKEN_TOSS, 4),
            Seat::dire(HeroId::PUDGE).east(400),
        ])
        .with_fog()
        .day()
        .with_replay_parity()
        .passive()
        .build();
        s.advance(50.ms());
        assert!(s.can_see(bh, foe));

        let mark = s.checkpoint();
        s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
        s.advance(700.ms());

        let rad_live: Vec<_> = s
            .events_for(bh)
            .since(mark)
            .all()
            .map(|ev| (ev.time, normalize_event(ev.kind.clone())))
            .collect();
        let rad_replay: Vec<_> = s
            .project_replay_events(Team::Radiant)
            .into_iter()
            .filter(|ev| ev.time > mark.time())
            .map(|ev| (ev.time, normalize_event(ev.kind)))
            .collect();
        assert_eq!(rad_live, rad_replay);
        assert_eq!(
            count_shuriken_landed(&rad_live),
            1,
            "Radiant must receive Shuriken Toss Landed for visible enemy in live and replay"
        );

        let dire_live: Vec<_> = s
            .events_for(foe)
            .since(mark)
            .all()
            .map(|ev| (ev.time, normalize_event(ev.kind.clone())))
            .collect();
        let dire_replay: Vec<_> = s
            .project_replay_events(Team::Dire)
            .into_iter()
            .filter(|ev| ev.time > mark.time())
            .map(|ev| (ev.time, normalize_event(ev.kind)))
            .collect();
        assert_eq!(dire_live, dire_replay);
        assert_eq!(count_shuriken_landed(&dire_live), 1);
        s.assert_all_replay_parity_since(mark);
    }
}

#[test]
fn mischief_beside_ranged_creep_copies_allied_melee_tier_and_two_flagbearers_match_real_caster() {
    use dotaoss_proto::{CreepSide, CreepTier};

    // 1. One enemy barracks down in mid lane, MK hides nearest to a mid ranged creep:
    //    - Melee barracks only down -> Super melee disguise (700/45), matching real mid melee creeps.
    //    - Ranged barracks only down -> Normal melee disguise (550/21), matching real mid melee creeps.
    for (ranged_down, expected_tier, expected_hp, expected_dmg) in [
        (false, CreepTier::Super, 700, 45),
        (true, CreepTier::Normal, 550, 21),
    ] {
        let (mut s, [mk, foe]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING).level(10),
            Seat::dire(HeroId::AXE).level(18),
        ])
        .immortal_structures(false)
        .at_game_time(0)
        .with_replay_parity()
        .passive()
        .build();
        for tier in 1..=3 {
            let t = s.tower(mk, Team::Dire, rules::LANE_MID, tier);
            s.hero(mk).destroy(t);
        }
        let rax = s.barracks(mk, Team::Dire, rules::LANE_MID, ranged_down);
        s.hero(mk).destroy(rax);
        s.kill_creeps(CreepSide::All);
        s.spawn_creeps();
        s.advance(100.ms());

        let ranged_pos = s
            .view_of(foe)
            .units
            .iter()
            .filter(|u| u.team == Team::Radiant && u.kind == Uk::CreepRanged)
            .min_by_key(|u| (u.pos.x.to_int() - u.pos.y.to_int()).abs())
            .expect("Radiant mid ranged creep")
            .pos;
        s.hero(mk).at(ranged_pos).hold();
        s.hero(foe).at(offset(ranged_pos, 700, -500)).hold();
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.advance(200.ms());
        let at = s.view(mk).pos;
        let enemy_view = s.view_of(foe);
        let fake = enemy_view
            .units
            .iter()
            .find(|u| u.kind == Uk::CreepMelee && u.team == Team::Radiant && u.pos == at)
            .cloned()
            .expect("creep-disguised MK beside ranged creep");
        let real_melee = enemy_view
            .units
            .iter()
            .filter(|u| u.kind == Uk::CreepMelee && u.team == Team::Radiant && u.pos != at)
            .min_by_key(|u| u.pos.distance_squared(at))
            .cloned()
            .expect("real mid Radiant melee creep");
        assert_eq!(fake.creep_tier, Some(expected_tier));
        assert_eq!(
            (fake.max_hp, fake.attack_damage),
            (expected_hp, expected_dmg)
        );
        assert_eq!(
            (fake.creep_tier, fake.max_hp, fake.attack_damage),
            (
                real_melee.creep_tier,
                real_melee.max_hp,
                real_melee.attack_damage
            ),
            "ranged_down={ranged_down}: disguise beside ranged creep must match real allied melee creeps"
        );
        s.assert_all_replay_parity_since(mark);
    }

    // 2. Enemy super melee creep only within mimic radius (Radiant barracks down, Dire barracks
    //    intact): disguise still copies allied Radiant Normal melee creeps (550/21), never enemy.
    {
        let (mut s, [mk, foe]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING).level(10),
            Seat::dire(HeroId::AXE).level(18),
        ])
        .immortal_structures(false)
        .at_game_time(0)
        .with_replay_parity()
        .passive()
        .build();
        for tier in 1..=3 {
            let rad_t = s.tower(foe, Team::Radiant, rules::LANE_MID, tier);
            s.hero(foe).destroy(rad_t);
            let dire_t = s.tower(mk, Team::Dire, rules::LANE_MID, tier);
            s.hero(mk).destroy(dire_t);
        }
        let rax = s.barracks(foe, Team::Radiant, rules::LANE_MID, false);
        s.hero(foe).destroy(rax);
        s.kill_creeps(CreepSide::All);
        s.spawn_creeps();
        s.advance(100.ms());

        let enemy_super_pos = s
            .view_of(foe)
            .units
            .iter()
            .find(|u| {
                u.team == Team::Dire
                    && u.kind == Uk::CreepMelee
                    && u.creep_tier == Some(CreepTier::Super)
            })
            .expect("Dire Super melee creep")
            .pos;
        s.hero(mk).at(offset(enemy_super_pos, -140, 0)).hold();
        s.hero(foe).at(offset(enemy_super_pos, 700, -500)).hold();
        s.advance(100.ms());
        let mark = s.checkpoint();
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.advance(100.ms());
        let at = s.view(mk).pos;
        let fake = s
            .view_of(foe)
            .units
            .iter()
            .find(|u| u.kind == Uk::CreepMelee && u.team == Team::Radiant && u.pos == at)
            .cloned()
            .expect("MK disguised beside enemy Super melee creep");
        assert_eq!(fake.creep_tier, Some(CreepTier::Normal));
        assert_eq!((fake.max_hp, fake.attack_damage), (550, 21));
        s.assert_all_replay_parity_since(mark);
    }

    // 3. Two allied Flagbearers in reach (simultaneous and staggered by 2s):
    //    MK's disguise must name the exact same INSPIRED caster as all real melee creeps in both
    //    live and replay views.
    for gap_ms in [0u64, 2000] {
        let (mut s, [mk, foe]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING).level(10),
            Seat::dire(HeroId::AXE).at(arena_east(2500)).level(25),
        ])
        .with_replay_parity()
        .passive()
        .build();
        s.set_game_time(1800);
        s.advance(200.ms());
        s.create_creeps(mk, false, offset(ARENA_WEST, 60, 60));
        if gap_ms > 0 {
            s.advance(Duration::from_millis(gap_ms));
        }
        s.create_creeps(mk, false, offset(ARENA_WEST, 60, -60));
        s.advance(700.ms());

        let first_melee_pos = s
            .view_of(foe)
            .units
            .iter()
            .find(|u| u.kind == Uk::CreepMelee && u.team == Team::Radiant)
            .expect("Radiant melee creep")
            .pos;
        s.hero(mk).at(offset(first_melee_pos, -60, -60)).hold();
        s.advance(100.ms());
        let mark = s.checkpoint();
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.advance(200.ms());

        let at = s.view(mk).pos;
        let enemy_view = s.view_of(foe);
        let flagbearers: Vec<_> = enemy_view
            .units
            .iter()
            .filter(|u| u.kind == Uk::CreepFlagbearer && u.team == Team::Radiant)
            .collect();
        assert_eq!(
            flagbearers.len(),
            2,
            "gap_ms={gap_ms}: two allied Flagbearers must be present"
        );
        let inspired_caster = |u: &dotaoss_proto::UnitView| {
            u.effects
                .iter()
                .find(|e| e.id == Ef::INSPIRED)
                .and_then(|e| e.caster)
        };
        let fake = enemy_view
            .units
            .iter()
            .find(|u| u.kind == Uk::CreepMelee && u.team == Team::Radiant && u.pos == at)
            .expect("disguised MK beside two Flagbearers");
        let fake_caster = inspired_caster(fake);
        assert!(
            fake_caster.is_some(),
            "gap_ms={gap_ms}: disguised MK must carry visible Flagbearer INSPIRED caster"
        );
        let real_melees: Vec<_> = enemy_view
            .units
            .iter()
            .filter(|u| u.kind == Uk::CreepMelee && u.team == Team::Radiant && u.pos != at)
            .collect();
        assert!(!real_melees.is_empty());
        for real in &real_melees {
            assert_eq!(
                fake_caster,
                inspired_caster(real),
                "gap_ms={gap_ms}: disguised MK INSPIRED caster must match every real melee creep"
            );
        }
        s.assert_all_replay_parity_since(mark);
    }
}

#[test]
fn mischief_open_ground_hides_unit_from_events_and_rejects_targeted_orders_in_live_and_replay() {
    fn normalize_event(mut ev: EventKind) -> EventKind {
        ev.visit_ids(&mut |id| *id = EntityId::new(0, 0));
        ev
    }

    fn event_ids(ev: &EventKind) -> Vec<EntityId> {
        let mut copy = ev.clone();
        let mut out = Vec::new();
        copy.visit_ids(&mut |id| out.push(*id));
        out
    }

    #[derive(Clone, Copy)]
    enum AllyAction {
        Purification,
        HolyLocket,
        ForceStaff,
        HealingSalve,
    }

    for action in [
        AllyAction::Purification,
        AllyAction::HolyLocket,
        AllyAction::ForceStaff,
        AllyAction::HealingSalve,
    ] {
        let ally_seat = match action {
            AllyAction::Purification => Seat::rad(HeroId::OMNIKNIGHT)
                .offset(0, 200)
                .level(18)
                .learn(Ab::PURIFICATION, 1),
            AllyAction::HolyLocket => Seat::rad(HeroId::LION)
                .offset(0, 200)
                .level(18)
                .item(ItemId::HOLY_LOCKET),
            AllyAction::ForceStaff => Seat::rad(HeroId::LION)
                .offset(0, 200)
                .level(18)
                .item(ItemId::FORCE_STAFF),
            AllyAction::HealingSalve => Seat::rad(HeroId::LION)
                .offset(0, 200)
                .level(18)
                .item(ItemId::HEALING_SALVE),
        };
        let (mut s, [mk, foe, ally]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING).level(18),
            Seat::dire(HeroId::AXE).east(500).level(18),
            ally_seat,
        ])
        .with_replay_parity()
        .passive()
        .build();
        s.set_hp(mk, 600);
        s.advance(100.ms());
        let pre_mischief_handle = s
            .entity_of(foe, mk)
            .expect("enemy sees Monkey King before Mischief");
        if matches!(action, AllyAction::HealingSalve) {
            s.hero(ally)
                .use_item_on(ItemId::HEALING_SALVE, mk)
                .until_cast();
        }
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.advance(500.ms());
        let mark = s.checkpoint();
        match action {
            AllyAction::Purification => {
                s.hero(ally).cast_on(Ab::PURIFICATION, mk).until_cast();
            }
            AllyAction::HolyLocket => {
                s.hero(ally)
                    .use_item_on(ItemId::HOLY_LOCKET, mk)
                    .until_cast();
            }
            AllyAction::ForceStaff => {
                s.hero(ally)
                    .use_item_on(ItemId::FORCE_STAFF, mk)
                    .until_cast();
            }
            AllyAction::HealingSalve => {}
        }
        s.advance(1.s());

        assert!(
            s.view(mk).has_effect(Ef::MISCHIEF_TRANSFORM),
            "Monkey King stays disguised under allied support"
        );
        let foe_view = s.view_of(foe);
        let mut known_ids: Vec<EntityId> = foe_view
            .units
            .iter()
            .map(|u| u.id)
            .chain(foe_view.players.iter().filter_map(|p| p.unit))
            .chain(foe_view.loot.iter().map(|l| l.id))
            .chain(foe_view.runes.iter().map(|r| r.id))
            .collect();
        known_ids.sort_unstable();
        known_ids.dedup();

        let live_events: Vec<(Duration, EventKind)> = s
            .events_for(foe)
            .since(mark)
            .all()
            .map(|e| (e.time, e.kind.clone()))
            .collect();
        for (_, ev) in &live_events {
            assert!(
                !matches!(ev, EventKind::Healed { .. }),
                "enemy must not receive Healed for open-ground Mischief hero: {ev:?}"
            );
            if let EventKind::ItemUsed { at, target, .. } = ev {
                assert_eq!(
                    *at, None,
                    "ItemUsed on hidden Mischief hero must redact spot"
                );
                assert_eq!(
                    *target, None,
                    "ItemUsed on hidden Mischief hero must redact target"
                );
            }
            for id in event_ids(ev) {
                assert!(
                    known_ids.contains(&id),
                    "enemy event leaked untold entity ID {id:?}: {ev:?}"
                );
            }
        }

        // Live and replay events since `mark` must match identically (not just views).
        let live_norm: Vec<(Duration, EventKind)> = live_events
            .iter()
            .map(|(t, ev)| (*t, normalize_event(ev.clone())))
            .collect();
        let replay_norm: Vec<(Duration, EventKind)> = s
            .project_replay_events(Team::Dire)
            .into_iter()
            .filter(|e| e.time > mark.time())
            .map(|e| (e.time, normalize_event(e.kind)))
            .collect();
        assert_eq!(
            replay_norm, live_norm,
            "live and replay enemy events must match identically for open-ground Mischief"
        );

        // Pre-Mischief handle and every untold side handle in 0..200 must be rejected by both
        // client SDK and authoritative server admission without touching MK's HP or disguise.
        let hp_before = s.view(mk).hp;
        for candidate in core::iter::once(pre_mischief_handle).chain(
            (0..200u32)
                .map(|idx| EntityId::new(idx, 0))
                .filter(|id| !known_ids.contains(id)),
        ) {
            let attack = Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(candidate),
            };
            let (client_verdict, server_verdict) =
                s.order_parity(foe, None, attack, dotaoss_proto::QueueMode::Now);
            assert_eq!(
                server_verdict,
                Err(Rj::UnknownTarget),
                "server must reject untold handle {candidate:?}"
            );
            assert_eq!(client_verdict, Ok(Verdict::Illegal(Rj::UnknownTarget)));
        }
        assert!(
            !s.hero(foe)
                .try_order(Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(pre_mischief_handle),
                })
                .is_accepted(),
            "server must reject enemy attack order naming pre-Mischief handle"
        );
        s.advance(1.s());
        assert!(
            s.view(mk).hp >= hp_before,
            "rejected attack orders must not damage disguised Monkey King"
        );
        assert!(
            s.view(mk).has_effect(Ef::MISCHIEF_TRANSFORM),
            "rejected attack orders must not break Mischief"
        );
        s.assert_all_replay_parity_since(mark);
    }
}

#[test]
fn mischief_open_ground_tree_keeps_stable_id_when_real_trees_are_planted() {
    let (mut s, [mk, foe]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING).level(10),
        Seat::dire(HeroId::AXE).east(700).item(ItemId::IRON_BRANCH),
    ])
    .with_replay_parity()
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(mk).cast(Ab::MISCHIEF).until_cast();
    s.advance(300.ms());
    let mk_pos_before = s.view(mk).pos;
    let fake_before = s
        .view_of(foe)
        .planted_trees
        .iter()
        .find(|t| t.pos == mk_pos_before)
        .copied()
        .expect("open-ground Mischief fake tree visible");
    assert_eq!(fake_before.id, 0);

    // Planting a real Iron Branch tree must allocate the next ID (1) and leave MK's fake tree ID at 0.
    let branch_spot = arena_east(600);
    s.hero(foe)
        .use_item_on(ItemId::IRON_BRANCH, branch_spot)
        .until_cast();
    s.advance(300.ms());
    let trees_after = &s.view_of(foe).planted_trees;
    let fake_after = trees_after
        .iter()
        .find(|t| t.pos == mk_pos_before)
        .copied()
        .expect("Mischief fake tree still visible after real tree planted");
    let real_tree = trees_after
        .iter()
        .find(|t| t.pos != mk_pos_before)
        .copied()
        .expect("real Iron Branch tree visible");
    assert_eq!(
        fake_after.id, fake_before.id,
        "planting a real Iron Branch tree must not shift Monkey King's disguise tree ID"
    );
    assert_eq!(real_tree.id, fake_before.id + 1);

    // Moving while disguised keeps the same stable ID.
    s.hero(mk).move_to(offset(ARENA_WEST, 0, 350));
    s.advance(400.ms());
    let moved_pos = s.view(mk).pos;
    assert_ne!(moved_pos, mk_pos_before);
    let fake_moved = s
        .view_of(foe)
        .planted_trees
        .iter()
        .find(|t| t.pos == moved_pos)
        .copied()
        .expect("moving Mischief fake tree visible at new spot");
    assert_eq!(fake_moved.id, fake_before.id);
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn mischief_open_ground_tree_vanishes_in_fog_unlike_real_planted_trees() {
    let (mut s, [mk, foe]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING).level(10),
        Seat::dire(HeroId::AXE).east(700),
    ])
    .with_fog()
    .with_replay_parity()
    .passive()
    .build();
    let real_spot = offset(ARENA_WEST, 0, 300);
    s.plant_tree(mk, real_spot);
    let mark = s.checkpoint();
    s.hero(mk).cast(Ab::MISCHIEF).until_cast();
    s.advance(500.ms());
    let mk_spot = s.view(mk).pos;
    assert!(
        s.view_of(foe)
            .planted_trees
            .iter()
            .any(|t| t.pos == real_spot),
        "real planted tree visible in sight"
    );
    assert!(
        s.view_of(foe)
            .planted_trees
            .iter()
            .any(|t| t.pos == mk_spot),
        "Mischief fake tree visible in sight"
    );

    // Losing sight remembers the real planted tree in KnownForest but immediately drops the
    // disguised hero's fake tree in both live and replay views.
    s.hero(foe).at(FAR_FOG).hold();
    s.advance(500.ms());
    let fogged_trees = &s.view_of(foe).planted_trees;
    assert!(
        fogged_trees.iter().any(|t| t.pos == real_spot),
        "real planted tree remains remembered in fog"
    );
    assert!(
        fogged_trees.iter().all(|t| t.pos != mk_spot),
        "open-ground Mischief fake tree must vanish immediately when the enemy loses sight"
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn monkey_king_transfiguration_hides_hero_without_tree_or_unit_leak_in_live_and_replay() {
    fn normalize_event(mut ev: EventKind) -> EventKind {
        ev.visit_ids(&mut |id| *id = EntityId::new(0, 0));
        ev
    }

    let (mut s, [mk, foe]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(25)
            .learn(Ab::WUKONGS_COMMAND, 3),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .with_replay_parity()
    .passive()
    .build();
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, arena_east(100))
        .until_cast();
    s.wait_ready(mk, Ab::TRANSFIGURATION);
    let mark = s.checkpoint();
    s.hero(mk)
        .cast_on(Ab::TRANSFIGURATION, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    assert!(
        s.view(mk).has_effect(Ef::TRANSFIGURATION_HIDDEN),
        "Monkey King must be hidden by Transfiguration"
    );
    let mk_pos = s.view(mk).pos;
    let enemy_view = s.view_of(foe);
    assert!(
        enemy_view
            .units
            .iter()
            .all(|u| u.hero != Some(HeroId::MONKEY_KING) && u.pos != mk_pos),
        "Transfiguration must omit Monkey King from enemy units (no hero or fake creep at his spot)"
    );
    assert!(
        enemy_view.planted_trees.is_empty(),
        "Transfiguration must not emit an open-ground Mischief planted tree"
    );
    s.advance(500.ms());
    s.assert_all_replay_parity_since(mark);
    let live_events: Vec<(Duration, EventKind)> = s
        .events_for(foe)
        .since(mark)
        .all()
        .map(|e| (e.time, normalize_event(e.kind.clone())))
        .collect();
    let replay_events: Vec<(Duration, EventKind)> = s
        .project_replay_events(Team::Dire)
        .into_iter()
        .filter(|e| e.time > mark.time())
        .map(|e| (e.time, normalize_event(e.kind)))
        .collect();
    assert_eq!(
        replay_events, live_events,
        "live and replay enemy events must match during Transfiguration"
    );
}

#[test]
fn mischief_open_ground_tree_matches_a_real_planted_tree_and_reappears_on_reveal() {
    let (mut s, [mk, foe]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .item(ItemId::IRON_BRANCH),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .with_fog()
    .with_replay_parity()
    .passive()
    .build();
    let mark = s.checkpoint();
    let branch_spot = offset(ARENA_WEST, 0, 140);
    s.hero(mk)
        .use_item_on(ItemId::IRON_BRANCH, branch_spot)
        .until_cast();
    s.advance(200.ms());
    s.hero(mk).cast(Ab::MISCHIEF).until_cast();
    s.advance(300.ms());

    let at = s.view(mk).pos;
    let disguised_view = s.view_of(foe);
    assert!(
        disguised_view
            .units
            .iter()
            .all(|u| u.pos != at && u.hero != Some(HeroId::MONKEY_KING)),
        "open-ground Mischief must omit Monkey King from enemy units"
    );
    let real_tree = disguised_view
        .planted_trees
        .iter()
        .find(|t| t.pos == branch_spot)
        .copied()
        .expect("real Iron Branch planted tree visible");
    let fake_tree = disguised_view
        .planted_trees
        .iter()
        .find(|t| t.pos == at)
        .copied()
        .expect("open-ground Mischief tree visible");
    assert_eq!(fake_tree.kind, real_tree.kind);
    assert_eq!(
        fake_tree.id,
        real_tree.id + 1,
        "disguise tree ID must follow sequential planted-tree IDs without a distinctive sentinel"
    );

    // Walking within reveal radius restores Monkey King's real hero unit and removes the tree.
    s.hero(foe).at(arena_east(160)).hold();
    s.advance(200.ms());
    let revealed = s.view_of(foe);
    assert!(
        revealed
            .units
            .iter()
            .any(|u| u.hero == Some(HeroId::MONKEY_KING) && u.pos == at),
        "enemy hero within reveal radius must reveal Monkey King"
    );
    assert!(
        revealed.planted_trees.iter().all(|t| t.pos != at),
        "revealing Monkey King must remove the disguise tree while keeping the real tree"
    );
    assert!(
        revealed.planted_trees.iter().any(|t| t.pos == branch_spot),
        "real Iron Branch tree must remain intact after Mischief reveal"
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn enemy_cast_rate_reflects_real_speed_while_item_inflictor_stays_withheld_in_live_and_replay() {
    use dotaoss_proto::{ActionPhase, ActivityView};

    // 1. Withheld item CastPoint (Blood Grenade with Yasha and Kaya cast speed): the item
    //    inflictor remains withheld while the real cast animation speed is reported.
    let (mut s, [caster, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(18)
            .item(ItemId::YASHA_AND_KAYA)
            .item(ItemId::BLOOD_GRENADE),
        Seat::dire(HeroId::SVEN).east(350).level(18),
    ])
    .day()
    .with_replay_parity()
    .passive()
    .build();
    s.advance(200.ms());
    let mark = s.checkpoint();
    s.hero(caster)
        .use_item_on(ItemId::BLOOD_GRENADE, arena_east(350));
    s.wait_until(2.s(), "caster enters CastPoint for Blood Grenade", |s| {
        s.view(caster).action.map(|a| a.phase) == Some(ActionPhase::CastPoint)
    });
    let own = s.view(caster);
    let seen = s.seen_hero(foe, caster);
    assert!(
        own.activity.rate_bp > ActivityView::NOMINAL_RATE_BP,
        "own Yasha and Kaya item cast rate must remain elevated, got {}",
        own.activity.rate_bp
    );
    assert_eq!(
        seen.action.and_then(|a| a.inflictor),
        None,
        "enemy must not see withheld item cast inflictor"
    );
    assert_eq!(
        seen.activity.rate_bp, own.activity.rate_bp,
        "enemy cast animation must report real cast speed"
    );
    s.advance(500.ms());
    s.assert_all_replay_parity_since(mark);

    // 2. Ogre Magi with Scepter: Fireblast discloses both the ability inflictor and real cast speed.
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(18)
            .skills(&[(Ab::FIREBLAST, 4)]),
        Seat::dire(HeroId::SVEN).east(350).level(18),
    ])
    .day()
    .with_replay_parity()
    .passive()
    .build();
    s.hero(ogre).scepter();
    s.advance(200.ms());
    let mark = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe);
    s.wait_until(2.s(), "Ogre Magi enters CastPoint for Fireblast", |s| {
        s.view(ogre).action.map(|a| a.phase) == Some(ActionPhase::CastPoint)
    });
    let own = s.view(ogre);
    let seen = s.seen_hero(foe, ogre);
    assert!(
        own.activity.rate_bp > ActivityView::NOMINAL_RATE_BP,
        "own Ogre Scepter Fireblast cast rate must remain elevated, got {}",
        own.activity.rate_bp
    );
    assert_eq!(
        seen.action.and_then(|a| a.inflictor),
        Some(Inflictor::Ability(Ab::FIREBLAST)),
        "visible enemy ability CastPoint discloses the ability being wound up"
    );
    assert_eq!(
        seen.activity.rate_bp, own.activity.rate_bp,
        "enemy must see real cast speed on Ogre Scepter Fireblast"
    );
    s.advance(500.ms());
    s.assert_all_replay_parity_since(mark);

    // 3. Rubick casting stolen Shadowraze: stolen ability inflictor and real cast speed are disclosed.
    let (mut s, [rubick, sf]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(18)
            .skills(&[(Ab::SPELL_STEAL, 3)]),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(350)
            .level(18)
            .skills(&[(Ab::RAZE_NEAR, 4)]),
    ])
    .day()
    .with_replay_parity()
    .passive()
    .facing_each_other()
    .build();
    s.advance(200.ms());
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, sf).until_cast();
    s.wait_until(2.s(), "Rubick steals Shadowraze", |s| {
        s.view(rubick)
            .abilities
            .iter()
            .any(|ab| ab.id == Ab::RAZE_NEAR)
    });
    let mark = s.checkpoint();
    s.hero(rubick).cast(Ab::RAZE_NEAR);
    s.wait_until(
        2.s(),
        "Rubick enters CastPoint for stolen Shadowraze",
        |s| s.view(rubick).action.map(|a| a.phase) == Some(ActionPhase::CastPoint),
    );
    let own = s.view(rubick);
    let seen = s.seen_hero(sf, rubick);
    assert!(
        own.activity.rate_bp > ActivityView::NOMINAL_RATE_BP,
        "own Rubick stolen Shadowraze cast rate must remain elevated, got {}",
        own.activity.rate_bp
    );
    assert_eq!(
        seen.action.and_then(|a| a.inflictor),
        Some(Inflictor::Ability(Ab::RAZE_NEAR)),
        "visible enemy stolen ability CastPoint discloses the ability being wound up"
    );
    assert_eq!(
        seen.activity.rate_bp, own.activity.rate_bp,
        "enemy must see real cast speed on Rubick stolen Shadowraze"
    );
    s.advance(500.ms());
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn later_facts_are_told_to_someone() {
    use dotaoss_proto::{ActionPhase, LaterFact, Ticks};

    // 1. ChannelTotal: visible enemy channel is disclosed to both sides; fogged channel is withheld.
    let (mut s, [cm, foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(18)
            .learn(Ab::FREEZING_FIELD, 3),
        Seat::dire(HeroId::AXE).east(350).level(18),
    ])
    .day()
    .with_fog()
    .with_replay_parity()
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(cm).cast(Ab::FREEZING_FIELD);
    s.wait_until(2.s(), "Crystal Maiden enters Freezing Field channel", |s| {
        s.view(cm).action.map(|a| a.phase) == Some(ActionPhase::Channel)
    });
    let own_cm_id = s.view(cm).id;
    let foe_cm_id = s.seen_hero(foe, cm).id;
    let own_total = s
        .view_of(cm)
        .as_view()
        .later
        .iter()
        .find_map(|fact| match *fact {
            LaterFact::ChannelTotal {
                unit,
                total,
                resisted_by: None,
            } if unit == own_cm_id => Some(total),
            _ => None,
        });
    let enemy_total = s
        .view_of(foe)
        .as_view()
        .later
        .iter()
        .find_map(|fact| match *fact {
            LaterFact::ChannelTotal {
                unit,
                total,
                resisted_by: None,
            } if unit == foe_cm_id => Some(total),
            _ => None,
        });
    assert!(
        own_total.is_some_and(|t| t > Ticks::ZERO),
        "own view must report positive ChannelTotal while channeling: {:?}",
        s.view_of(cm).as_view().later
    );
    assert_eq!(
        enemy_total, own_total,
        "enemy must receive matching ChannelTotal with remapped unit handle while caster is visible"
    );
    s.advance(200.ms());
    s.assert_all_replay_parity_since(mark);

    // Move caster into fog and channel again: own team sees ChannelTotal, enemy sees none.
    s.hero(cm).stop();
    s.hero(cm).at(FAR_FOG).refresh_hero(true, true);
    s.advance(200.ms());
    assert!(!s.can_see(foe, cm), "Crystal Maiden must be hidden in fog");
    let mark_fog = s.checkpoint();
    s.hero(cm).cast(Ab::FREEZING_FIELD);
    s.wait_until(
        2.s(),
        "fogged Crystal Maiden channels Freezing Field",
        |s| s.view(cm).action.map(|a| a.phase) == Some(ActionPhase::Channel),
    );
    assert!(
        s.view_of(cm).as_view().later.iter().any(|fact| matches!(
            *fact,
            LaterFact::ChannelTotal {
                unit,
                total,
                resisted_by: None,
            } if unit == own_cm_id && total > Ticks::ZERO
        )),
        "own view must still report ChannelTotal in fog"
    );
    assert!(
        !s.view_of(foe)
            .as_view()
            .later
            .iter()
            .any(|fact| matches!(*fact, LaterFact::ChannelTotal { .. })),
        "enemy must NOT receive ChannelTotal while channeling unit is hidden in fog: {:?}",
        s.view_of(foe).as_view().later
    );
    s.advance(200.ms());
    s.assert_all_replay_parity_since(mark_fog);

    // 2. AoeBonus: team sees its own hero's fractional units and pct; enemy NEVER sees it even when visible.
    let dezun = item("item_dezun_bloodrite");
    let dezun_tier = neutral_tier_of(dezun).expect("Dezun Bloodrite tier");
    let (mut s, [lesh, foe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(10)
            .item(item("item_gungir"))
            .neutral(dezun_tier, dezun, None),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(10)
            .item(item("item_gungir")),
    ])
    .day()
    .with_fog()
    .with_replay_parity()
    .passive()
    .build();
    let mark_aoe = s.checkpoint();
    s.advance(200.ms());
    assert!(s.can_see(foe, lesh), "Leshrac must be visible to Dire");
    assert!(s.can_see(lesh, foe), "Axe must be visible to Radiant");

    let rad_later = &s.view_of(lesh).as_view().later;
    let dire_later = &s.view_of(foe).as_view().later;
    let lesh_id = s.view(lesh).id;
    let axe_id = s.view(foe).id;
    let gungir_aoe = dotaoss_core::item_aoe_units(core::iter::once(item("item_gungir")));
    assert!(gungir_aoe > 0, "Gleipnir must grant a positive AoE bonus");

    let rad_aoe: Vec<_> = rad_later
        .iter()
        .filter_map(|fact| match *fact {
            LaterFact::AoeBonus {
                unit,
                team,
                units,
                pct,
            } => Some((unit, team, units, pct)),
            _ => None,
        })
        .collect();
    assert_eq!(
        rad_aoe.len(),
        1,
        "Radiant must see only its own AoeBonus: {rad_aoe:?}"
    );
    assert_eq!(rad_aoe[0].0, lesh_id);
    assert_eq!(rad_aoe[0].1, Team::Radiant);
    assert!(
        rad_aoe[0].2 > Fixed::from_int(gungir_aoe),
        "Leshrac with Gleipnir + Defilement must keep fractional AoE units above {gungir_aoe}: {:?}",
        rad_aoe[0].2
    );
    assert_ne!(
        rad_aoe[0].2.raw & ((1 << Fixed::FRAC_BITS) - 1),
        0,
        "Defilement fractional AoE bonus must not be truncated on the wire: {:?}",
        rad_aoe[0].2
    );
    assert!(
        rad_aoe[0].3 > 0,
        "Dezun Bloodrite must populate positive AoeBonus.pct: {:?}",
        rad_aoe[0]
    );

    let dire_aoe: Vec<_> = dire_later
        .iter()
        .filter_map(|fact| match *fact {
            LaterFact::AoeBonus {
                unit,
                team,
                units,
                pct,
            } => Some((unit, team, units, pct)),
            _ => None,
        })
        .collect();
    assert_eq!(
        dire_aoe.len(),
        1,
        "Dire must see only its own AoeBonus: {dire_aoe:?}"
    );
    assert_eq!(dire_aoe[0].0, axe_id);
    assert_eq!(dire_aoe[0].1, Team::Dire);
    assert_eq!(dire_aoe[0].2, Fixed::from_int(gungir_aoe));
    assert_eq!(dire_aoe[0].3, 0);
    s.assert_all_replay_parity_since(mark_aoe);
}

#[test]
fn enemy_learned_talents_visible_while_private_details_and_fog_hidden() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(18),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(20)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<3>()),
    ])
    .day()
    .with_fog()
    .with_replay_parity()
    .passive()
    .build();
    let mark = s.checkpoint();
    s.advance(200.ms());
    assert!(
        s.can_see(rad, dire),
        "Dire Pudge must be visible to Radiant"
    );

    let dire_slot = s.view_of(dire).seat_player(dire).expect("Dire seat").slot;

    // Own side sees learned talents AND private learnability flags (unspent points at L20).
    let own_row = s
        .view_of(dire)
        .as_view()
        .talents
        .iter()
        .find(|row| row.slot == dire_slot)
        .copied()
        .expect("Dire sees own TalentView");
    assert!(own_row.learned.has(TalentSlot::of::<0>()));
    assert!(own_row.learned.has(TalentSlot::of::<3>()));
    assert!(
        own_row.may_learn.is_some_and(|open| open.bits != 0),
        "Control: L20 Pudge with unspent skill points has learnable talents: {own_row:?}"
    );
    assert_eq!(own_row.may_learn_attribute_bonus, Some(true));

    // Enemy sees learned talents while private learnability flags remain withheld.
    let enemy_row = s
        .view_of(rad)
        .as_view()
        .talents
        .iter()
        .find(|row| row.slot == dire_slot)
        .copied()
        .expect("Radiant sees visible Dire Pudge's learned talents");
    assert_eq!(enemy_row.learned, own_row.learned);
    assert_eq!(enemy_row.attribute_bonus, own_row.attribute_bonus);
    assert_eq!(enemy_row.may_learn, None);
    assert_eq!(enemy_row.may_learn_attribute_bonus, None);

    // Move Dire Pudge into fog and learn a third talent: row is withheld from Radiant.
    s.hero(dire).at(FAR_FOG).talent(TalentSlot::of::<4>());
    s.advance(200.ms());
    assert!(!s.can_see(rad, dire), "Dire Pudge must be hidden in fog");
    assert!(
        !s.view_of(rad)
            .as_view()
            .talents
            .iter()
            .any(|row| row.slot == dire_slot),
        "Fogged enemy's talents must be withheld"
    );
    assert!(
        s.view_of(dire)
            .as_view()
            .talents
            .iter()
            .find(|row| row.slot == dire_slot)
            .is_some_and(|row| row.learned.has(TalentSlot::of::<4>())),
        "Dire still sees its own newly learned talent in fog"
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn resisted_channel_total_withheld_when_target_hidden_and_delivered_when_visible() {
    use dotaoss_proto::{ActionPhase, LaterFact, Ticks};

    // Spawn real neutral camp creeps (not demo_shared), pick a camp far from Radiant structures,
    // place a Radiant Sentry Ward (150u vision) seeing Dire Pudge (<= 115u) without seeing the
    // neutral target (> 180u), park Radiant at fountain, then enable fog-of-war.
    let (mut s, [rad, pudge]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(18).item(ItemId::SENTRY_WARD),
        Seat::dire(HeroId::PUDGE).level(18).learn(Ab::DISMEMBER, 3),
    ])
    .day()
    .with_replay_parity()
    .passive()
    .build();
    s.spawn_neutrals();
    s.advance(100.ms());

    let map = map_of(DOTA_ID);
    let terrain = dotaoss_core::Terrain::of(DOTA_ID).expect("dota terrain");
    let all_view = s.view_of(rad).as_view().clone();
    let rad_buildings: Vec<Vec2> = all_view
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.hero.is_none() && u.kind != Uk::Courier)
        .map(|u| u.pos)
        .collect();
    let (creep_pos, creep_kind, pudge_pos, ward_pos) = all_view
        .units
        .iter()
        .filter(|u| {
            u.neutral_creep.is_some()
                && !rad_buildings
                    .iter()
                    .any(|b| b.within(u.pos, Fixed::from_int(2200)))
        })
        .find_map(|creep| {
            for (pdx, pdy) in [(-110, 0), (110, 0), (0, -110), (0, 110)] {
                let ppos = offset(creep.pos, pdx, pdy);
                if !terrain.walkable(ppos) {
                    continue;
                }
                for (wdx, wdy) in [(-105, 0), (105, 0), (0, -105), (0, 105)] {
                    let wpos = offset(ppos, wdx, wdy);
                    if terrain.walkable(wpos) && !creep.pos.within(wpos, Fixed::from_int(180)) {
                        return Some((creep.pos, creep.neutral_creep?, ppos, wpos));
                    }
                }
            }
            None
        })
        .expect("Dire-side neutral creep with offset Sentry Ward spot");

    let rad_home = dotaoss_core::fountain_landing_aim(map, Team::Radiant);
    let dire_home = dotaoss_core::fountain_landing_aim(map, Team::Dire);
    s.hero(pudge).at(dire_home);
    s.hero(rad).at(ward_pos);
    s.hero(rad)
        .use_item_on(ItemId::SENTRY_WARD, ward_pos)
        .until_cast();
    s.hero(rad).at(rad_home);
    s.hero(pudge).at(pudge_pos);
    s.hero(rad).cheat(Cheat::AllVision { on: false });
    s.advance(100.ms());

    let creep = s.require_unit(pudge, |u| {
        u.neutral_creep == Some(creep_kind) && u.pos.within(creep_pos, Fixed::from_int(32))
    });
    assert!(
        s.can_see(rad, pudge),
        "Radiant Sentry Ward must see Dire Pudge"
    );
    assert!(
        s.try_unit_view_for(rad, creep).is_none(),
        "Neutral creep > 180u from Sentry Ward must be hidden from Radiant"
    );

    // 1. Hidden target: Dire receives ChannelTotal with resisted_by == Some(creep);
    //    Radiant sees Pudge channeling but MUST NOT receive ChannelTotal.
    let mark_hidden = s.checkpoint();
    s.hero(pudge).cast_on(Ab::DISMEMBER, creep);
    s.wait_until(
        2.s(),
        "Pudge enters Dismember channel on hidden creep",
        |s| s.view(pudge).action.map(|a| a.phase) == Some(ActionPhase::Channel),
    );
    assert!(s.can_see(rad, pudge), "Pudge remains visible to Radiant");
    assert_eq!(
        s.seen_hero(rad, pudge).action.map(|a| a.phase),
        Some(ActionPhase::Channel)
    );
    assert!(
        s.try_unit_view_for(rad, creep).is_none(),
        "Neutral creep must remain hidden from Radiant during Dismember"
    );

    let dire_pudge_id = s.view(pudge).id;
    let dire_creep_id = s
        .try_unit_view_for(pudge, creep)
        .expect("Dire sees Dismember target")
        .id;
    let dire_total = s
        .view_of(pudge)
        .as_view()
        .later
        .iter()
        .find_map(|fact| match *fact {
            LaterFact::ChannelTotal {
                unit,
                total,
                resisted_by,
            } if unit == dire_pudge_id => Some((total, resisted_by)),
            _ => None,
        });
    assert!(
        matches!(dire_total, Some((t, Some(target))) if t > Ticks::ZERO && target == dire_creep_id),
        "Dire must receive resisted ChannelTotal naming its remapped target: {:?}",
        s.view_of(pudge).as_view().later
    );
    assert!(
        !s.view_of(rad)
            .as_view()
            .later
            .iter()
            .any(|fact| matches!(*fact, LaterFact::ChannelTotal { .. })),
        "Radiant must NOT receive resisted ChannelTotal while target is hidden: {:?}",
        s.view_of(rad).as_view().later
    );
    s.advance(200.ms());
    s.assert_all_replay_parity_since(mark_hidden);

    // 2. Visible target: move Radiant observer to ward_pos (1800u day vision covers both Pudge
    //    and the neutral creep); Radiant now receives matching ChannelTotal with its remapped IDs.
    let mark_visible = s.checkpoint();
    s.hero(rad).at(ward_pos);
    s.advance(100.ms());
    assert_eq!(
        s.view(pudge).action.map(|a| a.phase),
        Some(ActionPhase::Channel),
        "Pudge must still be channeling Dismember"
    );
    let rad_pudge_id = s.seen_hero(rad, pudge).id;
    let rad_creep_id = s
        .try_unit_view_for(rad, creep)
        .expect("Radiant now sees Dismember target")
        .id;
    let rad_total = s
        .view_of(rad)
        .as_view()
        .later
        .iter()
        .find_map(|fact| match *fact {
            LaterFact::ChannelTotal {
                unit,
                total,
                resisted_by,
            } if unit == rad_pudge_id => Some((total, resisted_by)),
            _ => None,
        });
    assert_eq!(
        rad_total,
        Some((dire_total.unwrap().0, Some(rad_creep_id))),
        "Radiant must receive matching resisted ChannelTotal once target is visible"
    );
    s.advance(200.ms());
    s.assert_all_replay_parity_since(mark_visible);
}

#[test]
fn teleport_channel_total_is_omitted_and_hides_hidden_ally_destination() {
    use dotaoss_proto::{ActionPhase, LaterFact, Ticks};

    let map = map_of(DOTA_ID);
    let rad_home = dotaoss_core::fountain_landing_aim(map, Team::Radiant);
    let tower_a = map
        .radiant_towers
        .iter()
        .find(|&&(lane, tier, _)| lane == rules::LANE_TOP && tier == 2)
        .expect("Radiant top tier-2 tower")
        .2;
    let tower_b = map
        .radiant_towers
        .iter()
        .find(|&&(lane, tier, _)| lane == rules::LANE_MID && tier == 2)
        .expect("Radiant mid tier-2 tower")
        .2;

    let run = |ally_dest: Vec2, expected_ticks: u32| -> Vec<u8> {
        let (mut s, [mars, ally, foe]) = TestServer::arena([
            Seat::rad(HeroId::MARS).item(ItemId::TOWN_PORTAL_SCROLL),
            Seat::rad(HeroId::SVEN)
                .at(rad_home)
                .item(ItemId::TOWN_PORTAL_SCROLL),
            Seat::dire(HeroId::AXE).east(350),
        ])
        .day()
        .with_fog()
        .with_replay_parity()
        .passive()
        .build();
        s.hero(mars).refresh();
        s.hero(ally).refresh();
        s.advance(100.ms());
        assert!(s.can_see(foe, mars), "Mars must be visible to Dire");
        assert!(!s.can_see(foe, ally), "Ally must be hidden in fog");

        let mark = s.checkpoint();
        s.hero(ally).order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(ally_dest),
        });
        s.advance(500.ms());
        s.hero(mars).order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(tower_a),
        });
        s.wait_until(1.s(), "Mars enters TP channel", |s| {
            s.view(mars).action.map(|a| a.phase) == Some(ActionPhase::Channel)
        });
        s.advance(100.ms());

        let mars_slot = s.view_of(mars).seat_player(mars).expect("Mars seat").slot;
        let own_tp = s
            .view_of(mars)
            .as_view()
            .teleports
            .iter()
            .find(|tp| tp.slot == mars_slot)
            .copied()
            .expect("Radiant sees Mars's TeleportView");
        assert_eq!(
            own_tp.ticks_total,
            Ticks::new(expected_ticks),
            "Mars TP duration must reflect whether the hidden ally targeted the same tower"
        );
        assert!(
            !s.view_of(mars)
                .as_view()
                .later
                .iter()
                .any(|fact| matches!(*fact, LaterFact::ChannelTotal { .. })),
            "Teleport duration is reported solely through TeleportView::ticks_total"
        );

        assert!(s.can_see(foe, mars), "Mars remains visible to Dire");
        assert_eq!(
            s.seen_hero(foe, mars).action.map(|a| a.phase),
            Some(ActionPhase::Channel),
            "Dire still sees Mars channeling"
        );
        assert_eq!(
            s.seen_hero(foe, mars).action.and_then(|a| a.inflictor),
            Some(Inflictor::Item(ItemId::TOWN_PORTAL_SCROLL)),
            "Dire sees the channeled Town Portal Scroll item inflictor"
        );
        assert!(
            s.view_of(foe).as_view().teleports.is_empty(),
            "Dire must not receive TeleportView for a fogged tower destination"
        );
        assert!(
            !s.view_of(foe)
                .as_view()
                .later
                .iter()
                .any(|fact| matches!(*fact, LaterFact::ChannelTotal { .. })),
            "Dire must not receive ChannelTotal during a teleport"
        );

        let enemy_view = snapshot_bytes(&s, foe);
        s.assert_all_replay_parity_since(mark);
        enemy_view
    };

    let same_tower = run(tower_a, 150);
    let other_tower = run(tower_b, 90);
    assert_eq!(
        same_tower, other_tower,
        "opposing team's view must be identical regardless of a hidden ally's teleport destination"
    );
}

#[test]
fn enemy_player_controlled_summon_withholds_aggro_target_until_engaged_and_omits_draw_wait() {
    let (mut s, [ld, axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .at(ARENA_WEST)
            .level(7)
            .max_abilities()
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::AXE)
            .at(offset(ARENA_WEST, 650, 0))
            .level(7)
            .no_auto_attack()
            .held(),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    let mark = s.checkpoint();
    s.hero(ld).cast(Ab::SPIRIT_BEAR);
    let bear = s.wait_spawn(ld, "Spirit Bear spawns", |u| u.kind == Uk::CreepHero);
    s.unit(bear).at(ARENA_WEST);
    s.advance(100.ms());
    let axe_for_ld = s.entity_of(ld, axe).expect("Axe visible to Radiant");
    s.unit(bear).attack(axe);
    let mut saw_walking = false;
    let mut saw_engaged = false;
    for _ in 0..90 {
        s.advance(33.ms());
        let own_bear_id = bear.id();
        let own_aggro = s
            .view_of(ld)
            .as_view()
            .aggro
            .iter()
            .find(|a| a.unit == own_bear_id);
        let dire_bear_id = s
            .view_of(axe)
            .as_view()
            .units
            .iter()
            .find(|u| u.kind == Uk::CreepHero && u.team == Team::Radiant)
            .map(|u| u.id);
        let dire_aggro = dire_bear_id
            .and_then(|id| s.view_of(axe).as_view().aggro.iter().find(|a| a.unit == id));
        if let Some(own) = own_aggro {
            assert_eq!(
                own.draw_wait, None,
                "non-hero/non-tower player-controlled unit must not report meaningless draw_wait"
            );
            if own.target == Some(axe_for_ld) && !own.engaged {
                saw_walking = true;
                assert!(
                    dire_aggro.is_none_or(|a| a.target.is_none() && a.draw_wait.is_none()),
                    "opposing view must withhold Spirit Bear attack target while walking up: {dire_aggro:?}"
                );
            }
        }
        if let Some(dire) = dire_aggro {
            assert_eq!(dire.draw_wait, None);
            if dire.engaged {
                assert_eq!(dire.target, Some(s.view(axe).id));
                saw_engaged = true;
                break;
            }
        }
    }
    assert!(
        saw_walking,
        "expected Spirit Bear walking-up ticks before engaging"
    );
    assert!(saw_engaged, "expected Spirit Bear to engage Axe");
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn damage_from_fogged_dealer_discloses_inflictor_with_hidden_source_in_live_and_replay() {
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(ARENA_WEST)
            .level(18)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 4)
            .item(ItemId::OBSERVER_WARD)
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::AXE)
            .at(offset(ARENA_WEST, 400, 0))
            .level(18)
            .no_auto_attack()
            .held(),
    ])
    .night()
    .with_fog()
    .with_replay_parity()
    .build();
    let mark = s.checkpoint();
    let axe_pos = s.view(axe).pos;
    // Place an observer ward so Lina sees Axe, then step out of Axe's night vision (800) while
    // staying inside Light Strike Array's cast range (625 + AoE 250 = 875).
    s.hero(lina)
        .use_item_on(ItemId::OBSERVER_WARD, offset(axe_pos, -200, 0))
        .until_cast();
    s.hero(lina).at(offset(axe_pos, -850, 0));
    s.advance(100.ms());
    assert!(s.can_see(lina, axe), "Lina must see Axe via ward");
    assert!(!s.can_see(axe, lina), "Lina must stand in fog from Axe");

    let cast_mark = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, offset(axe_pos, -230, 0));
    s.wait_until(2.s(), "Axe takes Light Strike Array damage from fog", |s| {
        s.events_for(axe).since(cast_mark).all().any(|ev| {
            matches!(
                ev.kind,
                EventKind::Damaged {
                    target,
                    amount,
                    ..
                } if target == s.view(axe).id && amount > 0
            )
        })
    });
    let hit = s
        .events_for(axe)
        .since(cast_mark)
        .all()
        .find_map(|ev| match ev.kind {
            EventKind::Damaged {
                source,
                target,
                inflictor,
                amount,
                ..
            } if target == s.view(axe).id && amount > 0 => Some((source, inflictor)),
            _ => None,
        })
        .expect("Damaged event on Axe");
    assert_eq!(
        hit,
        (None, Some(Inflictor::Ability(Ab::LIGHT_STRIKE_ARRAY))),
        "damage from a fogged dealer must hide source while keeping inflictor"
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn assassinate_mark_and_hidden_cooldown_effects_never_leak_to_opponents_in_live_and_replay() {
    // 1. Fogged Sniper casting Assassinate discloses ASSASSINATE_TARGET only to Sniper's side.
    let (mut s, [sniper, victim]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .at(ARENA_WEST)
            .level(18)
            .learn(Ab::ASSASSINATE, 1)
            .item(ItemId::OBSERVER_WARD)
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::LION)
            .at(offset(ARENA_WEST, 400, 0))
            .level(18)
            .no_auto_attack()
            .held(),
    ])
    .night()
    .with_fog()
    .with_replay_parity()
    .build();
    let mark = s.checkpoint();
    let victim_pos = s.view(victim).pos;
    s.hero(sniper)
        .use_item_on(ItemId::OBSERVER_WARD, offset(victim_pos, -200, 0))
        .until_cast();
    s.hero(sniper).at(offset(victim_pos, -1_500, 0));
    s.advance(100.ms());
    assert!(!s.can_see(victim, sniper));
    assert!(s.can_see(sniper, victim));
    s.hero(sniper).cast_on(Ab::ASSASSINATE, victim);
    s.wait_until(2.s(), "Sniper sees Assassinate mark on victim", |s| {
        s.seen_hero(sniper, victim)
            .has_effect(Ef::ASSASSINATE_TARGET)
    });
    assert!(
        !s.view(victim).has_effect(Ef::ASSASSINATE_TARGET),
        "victim must never see Assassinate mark"
    );
    s.advance(300.ms());
    assert!(!s.view(victim).has_effect(Ef::ASSASSINATE_TARGET));
    s.assert_all_replay_parity_since(mark);

    // 2. Wisp Tether cooldown modifier is hidden from opponents (and never leaks cooldown ticks).
    let (mut s, [wisp, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .at(ARENA_WEST)
            .level(18)
            .max_abilities()
            .no_auto_attack()
            .held(),
        Seat::rad(HeroId::SVEN)
            .at(offset(ARENA_WEST, 0, 250))
            .level(18)
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::AXE)
            .at(offset(ARENA_WEST, 350, 0))
            .level(18)
            .no_auto_attack()
            .held(),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    let mark = s.checkpoint();
    s.hero(wisp).cast_on(Ab::WISP_TETHER, ally).until_cast();
    s.advance(1.15.s());
    assert!(
        !s.seen_hero(foe, wisp).has_effect(Ef::WISP_TETHER_COOLDOWN),
        "opposing view must never see Wisp's hidden Tether cooldown modifier while tethered"
    );
    s.hero(wisp).cast(Ab::WISP_TETHER_BREAK).until_cast();
    s.advance(200.ms());
    let seen_wisp = s.seen_hero(foe, wisp);
    assert!(
        !seen_wisp.has_effect(Ef::WISP_TETHER_COOLDOWN),
        "opposing view must never see Wisp's hidden Tether cooldown modifier"
    );
    for eff in &seen_wisp.effects {
        let def = dotaoss_core::effect_def(eff.id).expect("live effect def");
        assert!(
            !def.hidden || def.shown_in_world,
            "opposing view disclosed hidden non-world effect {:?}",
            def.key
        );
    }
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn illusion_wears_cached_told_hero_sheet_through_fog_without_leaking_or_snapping() {
    let fog = Vec2::from_ints(5_000, 5_000);
    let east = dotaoss_testkit::ARENA_EAST;
    let near = offset(east, -320, 0);
    let platemail = ItemId::from_key("item_platemail").expect("platemail");
    let relic = ItemId::from_key("item_relic").expect("relic");
    let butterfly = ItemId::from_key("item_butterfly").expect("butterfly");
    let daedalus = ItemId::from_key("item_greater_crit").expect("daedalus");

    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(fog)
            .level(12)
            .max_abilities()
            .items([ItemId::MANTA, platemail, relic])
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::PUDGE).at(east).no_auto_attack().held(),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    let mark = s.checkpoint();
    s.advance(100.ms());
    assert!(!s.can_see(foe, sf), "hero starts hidden in fog");
    let hero_armor_at_split = s.view(sf).armor;
    let hero_dmg_max_at_split = s.view(sf).attack_damage_max;

    // Spawn Manta illusions while hero is in fog, then hero buys Butterfly and levels up in fog.
    let ills = s.spawn_manta_illusions(sf);
    s.advance(100.ms());
    s.hero(sf).level(18).item(butterfly);
    s.advance(100.ms());
    let hero_armor_after_buy = s.view(sf).armor;
    assert!(hero_armor_after_buy > hero_armor_at_split);

    // Send one illusion out alone: it must show the hero's creation-time armor/damage (Platemail
    // + Relic), NOT bare illusion stats and NOT the fogged Butterfly or level 18!
    s.unit(ills[0]).at(near);
    s.advance(100.ms());
    let seen_ill = s
        .view_of(foe)
        .as_view()
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::SHADOW_FIEND))
        .expect("lone illusion visible to Dire")
        .clone();
    assert_eq!(seen_ill.level, 12, "fogged level-up must not leak");
    assert_eq!(
        seen_ill.armor, hero_armor_at_split,
        "lone illusion must wear hero's creation-time armor including flat Platemail"
    );
    assert_eq!(
        seen_ill.attack_damage_max, hero_dmg_max_at_split,
        "lone illusion must wear hero's creation-time damage including flat Relic"
    );
    assert!(
        !seen_ill.items.iter().flatten().any(|it| it.id == butterfly),
        "fogged Butterfly purchase after split must not leak onto illusion"
    );

    // Now the real hero walks into sight: the illusion's sheet refreshes to the newly told hero
    // row (level 18 + Butterfly) without dropping its mana pool.
    let ill_mana_before_hero = seen_ill.mana;
    s.hero(sf).at(offset(near, 0, 120));
    s.advance(100.ms());
    let seen_both: Vec<_> = s
        .view_of(foe)
        .as_view()
        .units
        .iter()
        .filter(|u| u.hero == Some(HeroId::SHADOW_FIEND))
        .cloned()
        .collect();
    assert_eq!(seen_both.len(), 2);
    assert!(
        seen_both
            .iter()
            .all(|u| u.level == 18 && u.armor == hero_armor_after_buy),
        "both bodies must reflect the newly-seen hero sheet"
    );
    assert!(
        seen_both.iter().all(|u| u.mana >= ill_mana_before_hero),
        "hero entering sight must not snap an illusion's mana downward"
    );

    // Hero returns to fog and buys Daedalus: the illusion retains the last told sheet (level 18 +
    // Butterfly) and does not snap back to spawn stats or leak Daedalus.
    s.hero(sf).at(fog);
    s.advance(100.ms());
    s.hero(sf).item(daedalus);
    s.advance(100.ms());
    let seen_after_fog = s
        .view_of(foe)
        .as_view()
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::SHADOW_FIEND))
        .expect("illusion still visible to Dire")
        .clone();
    assert_eq!(seen_after_fog.level, 18);
    assert_eq!(seen_after_fog.armor, hero_armor_after_buy);
    assert!(
        seen_after_fog
            .items
            .iter()
            .flatten()
            .any(|it| it.id == butterfly),
        "illusion must keep last told Butterfly after hero re-enters fog"
    );
    assert!(
        !seen_after_fog
            .items
            .iter()
            .flatten()
            .any(|it| it.id == daedalus),
        "fogged Daedalus purchase must not leak onto illusion"
    );

    s.assert_all_replay_parity_since(mark);
}

#[test]
fn fiends_gate_and_split_earth_disclose_only_by_sight_in_live_and_replay() {
    use dotaoss_proto::UnitTemplateId;

    let portal_tpl = UnitTemplateId::of_key("npc_dota_unit_underlord_portal")
        .expect("underlord portal template");
    let ul_spot = ARENA_WEST;
    let exit_spot = arena_east(2500);
    let far_dire = Vec2::from_ints(15_500, 15_000);

    let (mut s, [ul, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .at(ul_spot)
            .level(18)
            .learn(Ab::DARK_PORTAL, 3)
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::AXE)
            .at(far_dire)
            .level(18)
            .no_auto_attack()
            .held(),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    let mark = s.checkpoint();
    s.hero(ul).cast_on(Ab::DARK_PORTAL, exit_spot).until_cast();
    s.advance(300.ms());

    // Own side sees both portal endpoints and one PortalView with both ends.
    let rad_view = s.view_of(ul).as_view().clone();
    assert_eq!(rad_view.portals.len(), 1);
    let own_portal = rad_view.portals[0];
    assert_ne!(own_portal.entry, own_portal.exit);
    assert!(own_portal.endpoints[0].is_some() && own_portal.endpoints[1].is_some());

    // 1. Neither end in Dire's sight: Dire sees zero portals and zero Fiend's Gate units.
    let dire_view = s.view_of(foe).as_view();
    assert!(
        dire_view.portals.is_empty(),
        "fogged Fiend's Gate must not be disclosed to Dire: {:?}",
        dire_view.portals
    );
    assert!(
        dire_view
            .units
            .iter()
            .all(|u| u.template != Some(portal_tpl)),
        "fogged Fiend's Gate endpoint units must not be disclosed to Dire"
    );

    // 2. Dire sees ONLY the exit end (entry stays in fog): Dire sees only the exit unit and a
    //    PortalView disclosing only the exit coordinates (entry coordinate stays hidden).
    s.hero(foe).at(offset(own_portal.exit, 250, 0));
    s.advance(200.ms());
    let dire_view = s.view_of(foe).as_view().clone();
    let visible_gates: Vec<_> = dire_view
        .units
        .iter()
        .filter(|u| u.template == Some(portal_tpl))
        .collect();
    assert_eq!(
        visible_gates.len(),
        1,
        "Dire must see only the sighted Fiend's Gate endpoint"
    );
    assert_eq!(dire_view.portals.len(), 1);
    let half_portal = dire_view.portals[0];
    assert_eq!(half_portal.entry, own_portal.exit);
    assert_eq!(half_portal.exit, own_portal.exit);
    assert_eq!(half_portal.endpoints[0], None);
    assert_eq!(half_portal.endpoints[1], Some(visible_gates[0].id));

    // 3. Dire moves to see the entry end instead (exit returns to fog): Dire sees only entry.
    s.hero(foe).at(offset(own_portal.entry, 250, 0));
    s.advance(200.ms());
    let dire_view = s.view_of(foe).as_view().clone();
    let visible_gates: Vec<_> = dire_view
        .units
        .iter()
        .filter(|u| u.template == Some(portal_tpl))
        .collect();
    assert_eq!(visible_gates.len(), 1);
    assert_eq!(dire_view.portals.len(), 1);
    let other_half = dire_view.portals[0];
    assert_eq!(other_half.entry, own_portal.entry);
    assert_eq!(other_half.exit, own_portal.entry);
    assert_eq!(other_half.endpoints[0], Some(visible_gates[0].id));
    assert_eq!(other_half.endpoints[1], None);

    s.assert_all_replay_parity_since(mark);
}

#[test]
fn multi_body_tp_dedup_enemy_tp_channel_and_invoker_orb_stacks_in_live_and_replay() {
    use dotaoss_proto::{ActionPhase, ItemSlot, Order, Target};

    // 1. Multiple bodies of one seat (Arc Warden + Tempest Double) channeling TP scrolls emit a
    //    single TeleportView row for the seat so ClientSession accepts every snapshot.
    let map = dotaoss_core::map_of(DOTA_ID);
    let rad_t1 = map
        .radiant_towers
        .iter()
        .find(|&&(lane, tier, _)| lane == rules::LANE_MID && tier == 1)
        .expect("Radiant mid T1")
        .2;
    let (mut s, [arc, foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .at(ARENA_WEST)
            .level(18)
            .max_abilities()
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::AXE)
            .at(arena_east(350))
            .level(18)
            .no_auto_attack()
            .held(),
    ])
    .day()
    .with_fog()
    .with_replay_parity()
    .build();
    s.hero(arc).refresh();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, offset(ARENA_WEST, 0, 150))
        .until_cast();
    s.advance(200.ms());
    let double = s
        .view_of(arc)
        .as_view()
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::ARC_WARDEN) && u.id != s.view(arc).id
        })
        .expect("Tempest Double spawned")
        .id;
    let double_handle = s.unit_handle(arc, double);
    s.hero(arc).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(rad_t1),
    });
    s.unit(double_handle).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(rad_t1),
    });
    s.wait_until(1.s(), "both Arc Warden bodies channel TP", |s| {
        s.view(arc).action.map(|a| a.phase) == Some(ActionPhase::Channel)
            && s.unit_view(double_handle).action.map(|a| a.phase) == Some(ActionPhase::Channel)
    });
    let arc_slot = s.view_of(arc).seat_player(arc).expect("arc seat").slot;
    let tp_rows = s
        .view_of(arc)
        .as_view()
        .teleports
        .iter()
        .filter(|tp| tp.slot == arc_slot)
        .count();
    assert_eq!(
        tp_rows, 1,
        "multiple channeling bodies of one seat must emit exactly one TeleportView row"
    );
    assert_eq!(
        s.seen_hero(foe, arc).action.and_then(|a| a.inflictor),
        Some(Inflictor::Item(ItemId::TOWN_PORTAL_SCROLL)),
        "opposing view sees channeled Town Portal Scroll item inflictor"
    );
    s.advance(200.ms());
    s.assert_all_replay_parity_since(mark);

    // 2. Invoker orb modifiers fold into one row per orb kind carrying stacks (1..=3) for both
    //    own and opposing sides in live and replay views.
    let (mut s, [inv, foe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .at(ARENA_WEST)
            .level(18)
            .skills(&[(Ab::QUAS, 4), (Ab::WEX, 4), (Ab::EXORT, 4)])
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::AXE)
            .at(arena_east(350))
            .level(18)
            .no_auto_attack()
            .held(),
    ])
    .day()
    .with_fog()
    .with_replay_parity()
    .build();
    let mark = s.checkpoint();
    s.hero(inv).cast(Ab::QUAS).until_cast();
    s.hero(inv).cast(Ab::QUAS).until_cast();
    s.hero(inv).cast(Ab::EXORT).until_cast();
    s.advance(100.ms());
    for effects in [&s.view(inv).effects, &s.seen_hero(foe, inv).effects] {
        let quas: Vec<_> = effects
            .iter()
            .filter(|e| e.id == Ef::INVOKER_QUAS_INSTANCE)
            .collect();
        let exort: Vec<_> = effects
            .iter()
            .filter(|e| e.id == Ef::INVOKER_EXORT_INSTANCE)
            .collect();
        assert_eq!(quas.len(), 1, "Quas instances fold into one counted row");
        assert_eq!(quas[0].stacks, Some(2));
        assert_eq!(exort.len(), 1, "Exort instance folds into one counted row");
        assert_eq!(exort[0].stacks, Some(1));
        assert!(effects.iter().all(|e| e.id != Ef::INVOKER_WEX_INSTANCE));
    }
    for _ in 0..3 {
        s.hero(inv).cast(Ab::WEX).until_cast();
    }
    s.advance(100.ms());
    let seen_enemy = s.seen_hero(foe, inv);
    let wex: Vec<_> = seen_enemy
        .effects
        .iter()
        .filter(|e| e.id == Ef::INVOKER_WEX_INSTANCE)
        .collect();
    assert_eq!(wex.len(), 1);
    assert_eq!(wex[0].stacks, Some(3));
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn multi_body_tp_split_destinations_preserve_live_and_replay_parity() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{ActionPhase, ItemSlot, Order, Target};
    use std::collections::BTreeMap;

    let map = dotaoss_core::map_of(DOTA_ID);
    let tower = |lane, tier| {
        map.radiant_towers
            .iter()
            .find(|&&(l, t, _)| l == lane && t == tier)
            .expect("Radiant tower")
            .2
    };
    let mid1 = tower(rules::LANE_MID, 1);
    let far = tower(rules::LANE_MID, 3);

    for (label, hero_to, double_to, double_first) in [
        ("hero fogged, double seen (hero first)", far, mid1, false),
        ("hero seen, double fogged (double first)", mid1, far, true),
        ("hero fogged, double seen (double first)", far, mid1, true),
        ("hero seen, double fogged (hero first)", mid1, far, false),
    ] {
        let (mut s, [arc, foe]) = TestServer::arena([
            Seat::rad(HeroId::ARC_WARDEN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item(ItemId::TOWN_PORTAL_SCROLL)
                .no_auto_attack()
                .held(),
            Seat::dire(HeroId::AXE)
                .at(offset(mid1, 500, 500))
                .level(18)
                .no_auto_attack()
                .held(),
        ])
        .day()
        .with_fog()
        .with_replay_parity()
        .build();
        s.hero(arc).refresh();
        s.advance(100.ms());
        s.hero(arc)
            .cast_on(Ab::TEMPEST_DOUBLE, offset(ARENA_WEST, 0, 150))
            .until_cast();
        s.advance(200.ms());
        let me = s.view(arc).id;
        let double = s
            .view_of(arc)
            .as_view()
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::ARC_WARDEN) && u.id != me)
            .expect("Tempest Double spawned")
            .id;
        let dh = s.unit_handle(arc, double);

        // Face each body directly toward its target tower so both begin channelling on the exact
        // same tick when ordered simultaneously and land on the exact same tick.
        s.hero(arc).face_toward(hero_to);
        s.unit(dh).face_toward(double_to);
        s.advance(33.ms());

        let mark = s.checkpoint();
        let hero_tp = IssuedOrder::hero(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(hero_to),
        });
        let double_tp = IssuedOrder::unit(
            Some(double),
            Order::Use {
                slot: ItemSlot::TOWN_PORTAL,
                target: Target::Pos(double_to),
            },
        );
        if double_first {
            s.step_issued(arc, &[double_tp, hero_tp]);
        } else {
            s.step_issued(arc, &[hero_tp, double_tp]);
        }
        s.wait_until(1.s(), "both Arc Warden bodies channel TP", |s| {
            s.view(arc).action.map(|a| a.phase) == Some(ActionPhase::Channel)
                && s.unit_view(dh).action.map(|a| a.phase) == Some(ActionPhase::Channel)
        });
        s.advance(200.ms());

        let live_own = s.view_of(arc).as_view().clone();
        let live_foe = s.view_of(foe).as_view().clone();
        assert_eq!(
            live_own.teleports.len(),
            1,
            "{label}: own view must keep one deduplicated TeleportView row per seat"
        );
        assert_eq!(
            live_foe.teleports.len(),
            1,
            "{label}: live enemy view must see the sighted teleport destination"
        );

        let replayed_foe = s
            .project_replay_views(Team::Dire)
            .into_values()
            .find(|v| v.tick == live_foe.tick)
            .expect("replayed Dire snapshot while both bodies channel");
        assert_eq!(
            replayed_foe.teleports.len(),
            1,
            "{label}: replayed enemy view must match live enemy's sighted teleport row"
        );

        // Advance through completion to verify same-tick Teleported event parity.
        s.advance(4.s());

        let mut own_lands_by_time: BTreeMap<Duration, Vec<bool>> = BTreeMap::new();
        for ev in s.events_for(arc).since(mark).all() {
            if let EventKind::Teleported { landed, .. } = ev.kind {
                own_lands_by_time.entry(ev.time).or_default().push(landed);
            }
        }
        let (&same_time, own_flags) = own_lands_by_time
            .iter()
            .find(|(_, flags)| flags.len() == 2)
            .unwrap_or_else(|| {
                panic!(
                    "{label}: expected both bodies to land on the exact same tick, got {own_lands_by_time:?}"
                )
            });
        assert_eq!(
            own_flags.as_slice(),
            &[true, true],
            "{label}: expected both same-tick own Teleported events to have landed=true"
        );

        let live_foe_tps: Vec<bool> = s
            .events_for(foe)
            .since(mark)
            .all()
            .filter_map(|ev| match ev.kind {
                EventKind::Teleported { landed, .. } if ev.time == same_time => Some(landed),
                _ => None,
            })
            .collect();
        let replay_foe_tps: Vec<bool> = s
            .project_replay_events(Team::Dire)
            .into_iter()
            .filter_map(|ev| match ev.kind {
                EventKind::Teleported { landed, .. } if ev.time == same_time => Some(landed),
                _ => None,
            })
            .collect();
        assert_eq!(
            live_foe_tps,
            vec![true],
            "{label}: live enemy must see exactly one Teleported on the shared landing tick"
        );
        assert_eq!(
            replay_foe_tps,
            vec![true],
            "{label}: replayed enemy must see exactly one Teleported on the shared landing tick"
        );

        s.assert_all_replay_parity_since(mark);
    }
}

#[test]
fn multi_body_tp_same_tick_land_and_interrupt_preserves_live_and_replay_parity() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{ActionPhase, ItemSlot, Order, Target, Ticks};
    use std::collections::BTreeMap;

    let map = dotaoss_core::map_of(DOTA_ID);
    let tower = |lane, tier| {
        map.radiant_towers
            .iter()
            .find(|&&(l, t, _)| l == lane && t == tier)
            .expect("Radiant tower")
            .2
    };
    let mid1 = tower(rules::LANE_MID, 1);
    let far = tower(rules::LANE_MID, 3);

    // Covers both early interruption (ticks_left > 1) and final-tick interruption (ticks_left == 1)
    // alongside a same-tick natural landing, in both visibility polarities.
    for (label, hero_to, double_to, staggered, want_landed) in [
        (
            "sighted lands, fogged interrupted early",
            mid1,
            far,
            true,
            true,
        ),
        (
            "fogged lands, sighted interrupted early",
            far,
            mid1,
            true,
            false,
        ),
        (
            "sighted lands, fogged interrupted on final tick",
            mid1,
            far,
            false,
            true,
        ),
        (
            "fogged lands, sighted interrupted on final tick",
            far,
            mid1,
            false,
            false,
        ),
    ] {
        let (mut s, [arc, foe]) = TestServer::arena([
            Seat::rad(HeroId::ARC_WARDEN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item(ItemId::TOWN_PORTAL_SCROLL)
                .no_auto_attack()
                .held(),
            Seat::dire(HeroId::AXE)
                .at(offset(mid1, 500, 500))
                .level(18)
                .no_auto_attack()
                .held(),
        ])
        .day()
        .with_fog()
        .with_replay_parity()
        .build();
        s.hero(arc).refresh();
        s.advance(100.ms());
        s.hero(arc)
            .cast_on(Ab::TEMPEST_DOUBLE, offset(ARENA_WEST, 0, 150))
            .until_cast();
        s.advance(200.ms());
        let me = s.view(arc).id;
        let double = s
            .view_of(arc)
            .as_view()
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::ARC_WARDEN) && u.id != me)
            .expect("Tempest Double spawned")
            .id;
        let dh = s.unit_handle(arc, double);

        // Face each body directly toward its target tower so TP channels begin with zero turn
        // delay.
        s.hero(arc).face_toward(hero_to);
        s.unit(dh).face_toward(double_to);
        s.advance(33.ms());

        let mark = s.checkpoint();
        let hero_tp = Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(hero_to),
        };
        let double_tp = Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(double_to),
        };
        if staggered {
            s.hero(arc).order(hero_tp);
            s.advance(1.s());
            s.unit(dh).order(double_tp);
        } else {
            s.step_issued(
                arc,
                &[
                    IssuedOrder::hero(hero_tp),
                    IssuedOrder::unit(Some(double), double_tp),
                ],
            );
        }
        s.wait_until(1.s(), "both Arc Warden bodies channel TP", |s| {
            s.view(arc).action.map(|a| a.phase) == Some(ActionPhase::Channel)
                && s.unit_view(dh).action.map(|a| a.phase) == Some(ActionPhase::Channel)
        });

        // Advance until the hero's primary TeleportView row has 1 tick left, then cancel the
        // Tempest Double so hero lands and double breaks off on the exact same tick.
        s.wait_until(4.s(), "hero TP reaches final tick", |s| {
            s.view_of(arc)
                .as_view()
                .teleports
                .iter()
                .any(|tp| tp.ticks_left == Ticks::new(1))
        });
        if !staggered {
            // Confirm both bodies genuinely reached ticks_left == 1 on the exact same tick
            // (foe sees whichever body goes to mid1).
            assert_eq!(
                s.view_of(foe)
                    .as_view()
                    .teleports
                    .iter()
                    .map(|tp| tp.ticks_left)
                    .collect::<Vec<_>>(),
                vec![Ticks::new(1)],
                "{label}: expected sighted body to also be at ticks_left == 1"
            );
        } else if hero_to != mid1 {
            // When the sighted double started 1s later, confirm it is still well above 1 tick.
            assert!(
                s.view_of(foe)
                    .as_view()
                    .teleports
                    .iter()
                    .all(|tp| tp.ticks_left.count() > 1),
                "{label}: expected staggered sighted double to still have ticks_left > 1"
            );
        }
        s.unit(dh).stop();
        s.advance(500.ms());

        let mut own_by_time: BTreeMap<Duration, Vec<bool>> = BTreeMap::new();
        for ev in s.events_for(arc).since(mark).all() {
            if let EventKind::Teleported { landed, .. } = ev.kind {
                own_by_time.entry(ev.time).or_default().push(landed);
            }
        }
        let (&same_time, own_flags) = own_by_time
            .iter()
            .find(|(_, flags)| flags.contains(&true) && flags.contains(&false))
            .unwrap_or_else(|| {
                panic!(
                    "{label}: expected hero landing and double interrupt on the same tick, got {own_by_time:?}"
                )
            });
        assert_eq!(
            own_flags.len(),
            2,
            "{label}: expected exactly two own Teleported events on the mixed tick"
        );

        let live_foe_tps: Vec<bool> = s
            .events_for(foe)
            .since(mark)
            .all()
            .filter_map(|ev| match ev.kind {
                EventKind::Teleported { landed, .. } if ev.time == same_time => Some(landed),
                _ => None,
            })
            .collect();
        let replay_foe_tps: Vec<bool> = s
            .project_replay_events(Team::Dire)
            .into_iter()
            .filter_map(|ev| match ev.kind {
                EventKind::Teleported { landed, .. } if ev.time == same_time => Some(landed),
                _ => None,
            })
            .collect();
        assert_eq!(
            live_foe_tps,
            vec![want_landed],
            "{label}: live enemy must observe landed={want_landed} only"
        );
        assert_eq!(
            replay_foe_tps,
            vec![want_landed],
            "{label}: replayed enemy must observe landed={want_landed} only"
        );

        s.assert_all_replay_parity_since(mark);
    }
}
