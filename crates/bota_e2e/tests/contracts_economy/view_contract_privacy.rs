//! Protocol-only E2E migration of `view_contract/{control_table,cross_team_illusions,
//! fow_and_bounds,hidden_bodies,item_procs,legality_parity}.rs` (46 legacy tests).
//!
//! Verifies full 26-order × 11-control legality parity, cross-team illusion ownership,
//! fog-of-war byte-identity & Infest privacy, all 22 hidden-body mechanics, offensive/reactive/
//! fogged `ItemProc` events with replay parity, and order-legality edge cases.

use bota_client_core::order_legality::{OrderContext, UnknownReason, Verdict};
use bota_core::{DOTA_ID, NeutralKind, RuneSpotKind, item_by_key, map_of, rules};
use bota_proto::{
    AbilityId as Ab, AbilitySlot, Cheat, ControlKind, DamageKind, EffectId as Ef, EffectView,
    EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order, RejectReason,
    RulePreset, ServerMsg, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, UpgradeKind,
    Vec2, WorldView, encode_frame_to_vec,
};
use bota_testkit::{SeatHandle, SeatSpec, TestServer, ms, neutral_tier_of, secs};

const MID: Vec2 = Vec2::from_ints(7500, 7500);

fn item_id(key: &str) -> ItemId {
    item_by_key(key).unwrap_or_else(|| panic!("unknown item key {key}"))
}

fn ability_slot(srv: &TestServer, seat: SeatHandle, ab: Ab) -> AbilitySlot {
    let idx = srv
        .view(seat)
        .abilities
        .iter()
        .position(|a| a.id == ab)
        .unwrap_or_else(|| panic!("seat {} missing {ab:?}", seat.index()));
    AbilitySlot(u8::try_from(idx).unwrap())
}

fn item_slot(srv: &TestServer, seat: SeatHandle, item: ItemId) -> ItemSlot {
    let idx = srv
        .view(seat)
        .items
        .iter()
        .position(|s| s.is_some_and(|it| it.id == item))
        .unwrap_or_else(|| panic!("seat {} missing {item:?}", seat.index()));
    ItemSlot(u8::try_from(idx).unwrap())
}

fn snapshot_bytes(srv: &TestServer, seat: SeatHandle) -> Vec<u8> {
    encode_frame_to_vec(&ServerMsg::Snapshot {
        view: srv.view_of(seat).as_view().clone(),
    })
    .expect("encode snapshot")
}

// =========================================================================
// 1. Control Table (all 26 Order variants × 11 control states × queued)
// =========================================================================

const ORDER_KINDS: usize = 26;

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
        Order::Glyph => 19,
        Order::Scan { .. } => 20,
        Order::Buyback => 21,
        Order::CraftNeutral { .. } => 22,
        Order::Cheat { .. } => 23,
        Order::EjectFromStash { .. } => 24,
        Order::ChooseUpgrade { .. } => 25,
    }
}

#[test]
fn control_table_all_26_orders_across_11_control_states_and_solo_loot_attack_parity() {
    #[derive(Clone, Copy)]
    enum Ctrl {
        Clear,
        Dead,
        Stun,
        Fear,
        Taunt,
        Silence,
        Mute,
        Hex,
        Root,
        Disarm,
        Leash,
    }
    let sheep = item_id("item_sheepstick");
    let states = [
        ("clear", Ctrl::Clear, HeroId::AXE),
        ("dead", Ctrl::Dead, HeroId::AXE),
        ("stunned", Ctrl::Stun, HeroId::AXE),
        ("feared", Ctrl::Fear, HeroId::LONE_DRUID),
        ("taunted", Ctrl::Taunt, HeroId::AXE),
        ("silenced", Ctrl::Silence, HeroId::AXE),
        ("muted", Ctrl::Mute, HeroId::DISRUPTOR),
        ("hexed", Ctrl::Hex, HeroId::AXE),
        ("rooted", Ctrl::Root, HeroId::AXE),
        ("disarmed", Ctrl::Disarm, HeroId::AXE),
        ("leashed", Ctrl::Leash, HeroId::PUCK),
    ];

    let mut covered = [false; ORDER_KINDS];
    let mut decided = 0usize;
    let failures: Vec<String> = Vec::new();

    for (name, ctrl, foe_hero) in states {
        let (mut srv, [pudge, am, foe]) = TestServer::builder()
            .map(DOTA_ID)
            .preset(RulePreset::SoloMid)
            .no_creeps()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::PUDGE)
                    .at(MID)
                    .level(18)
                    .max_abilities()
                    .item(ItemId::MANGO)
                    .item(ItemId::TANGO)
                    .item(ItemId::IRON_BRANCH),
                SeatSpec::radiant(HeroId::ANTIMAGE)
                    .at(MID + Vec2::from_ints(110, 0))
                    .level(18)
                    .max_abilities()
                    .item(ItemId::IRON_BRANCH),
                SeatSpec::dire(foe_hero)
                    .at(MID + Vec2::from_ints(220, 0))
                    .level(18)
                    .max_abilities(),
            ])
            .build();
        for s in [pudge, am] {
            let slot = item_slot(&srv, s, ItemId::IRON_BRANCH);
            let at = srv.view(s).pos;
            srv.hero(s).order(Order::Put {
                slot,
                target: Target::Pos(at),
            });
        }
        srv.hero(pudge).buy(ItemId::CIRCLET);
        srv.wait_until(secs(2.0), "Circlet in stash", |s| {
            s.player(pudge)
                .stash
                .as_ref()
                .is_some_and(|st| st[0].is_some_and(|it| it.id == ItemId::CIRCLET))
        });

        let foe_id = srv.entity_of(pudge, foe).unwrap();
        let am_id = srv.entity_of(pudge, am).unwrap();
        let own_pos = srv.view(pudge).pos;
        let am_pos = srv.view_of(pudge).unit(am_id).unwrap().pos;
        let own_loot = srv
            .view_of(pudge)
            .as_view()
            .loot
            .iter()
            .min_by_key(|l| l.pos.distance_squared(own_pos))
            .unwrap()
            .id;
        let mate_loot = srv
            .view_of(pudge)
            .as_view()
            .loot
            .iter()
            .min_by_key(|l| l.pos.distance_squared(am_pos))
            .unwrap()
            .id;
        let hook = ability_slot(&srv, pudge, Ab::MEAT_HOOK);
        let rot = ability_slot(&srv, pudge, Ab::ROT);
        let dismember = ability_slot(&srv, pudge, Ab::DISMEMBER);
        let mango = item_slot(&srv, pudge, ItemId::MANGO);
        let tango = item_slot(&srv, pudge, ItemId::TANGO);

        match ctrl {
            Ctrl::Clear => {}
            Ctrl::Dead => {
                srv.hero(pudge).suicide();
            }
            Ctrl::Stun => {
                srv.hero(pudge).stun(pudge, secs(20.0));
            }
            Ctrl::Fear => {
                srv.hero(foe).cast(Ab::LONE_DRUID_SAVAGE_ROAR);
                srv.wait_for_status(pudge, StatusFlags::FEARED, secs(2.0));
            }
            Ctrl::Taunt => {
                srv.hero(foe).cast(Ab::BERSERKERS_CALL);
                srv.wait_for_effect(pudge, Ef::BERSERKERS_CALL, secs(2.0));
            }
            Ctrl::Silence => {
                srv.hero(pudge)
                    .control(pudge, ControlKind::Silence, secs(20.0));
            }
            Ctrl::Mute => {
                srv.hero(foe).scepter();
                srv.hero(foe).cast_on(Ab::STATIC_STORM, own_pos);
                srv.wait_for_status(pudge, StatusFlags::MUTED, secs(2.0));
            }
            Ctrl::Hex => {
                srv.hero(foe).item(sheep);
                srv.hero(foe).use_item_on(sheep, pudge);
                srv.wait_for_status(pudge, StatusFlags::HEXED, secs(2.0));
            }
            Ctrl::Root => {
                srv.hero(pudge)
                    .control(pudge, ControlKind::Root, secs(20.0));
            }
            Ctrl::Disarm => {
                srv.hero(pudge)
                    .control(pudge, ControlKind::Disarm, secs(20.0));
            }
            Ctrl::Leash => {
                srv.hero(foe).cast_on(Ab::DREAM_COIL, own_pos);
                srv.wait_until(secs(3.0), "Dream Coil leashes without stun", |s| {
                    let u = s.view(pudge);
                    u.has_effect(Ef::DREAM_COIL) && u.statuses.bits & StatusFlags::STUNNED == 0
                });
            }
        }

        let rows: Vec<(&str, Order, bool)> = vec![
            (
                "move_ground",
                Order::Move {
                    target: Target::Pos(MID),
                },
                true,
            ),
            (
                "move_foe",
                Order::Move {
                    target: Target::Unit(foe_id),
                },
                true,
            ),
            ("move_dir", Order::MoveDirection { toward: MID }, true),
            ("patrol", Order::Patrol { to: MID }, true),
            (
                "attack_ground",
                Order::Attack {
                    target: Target::Pos(MID),
                },
                true,
            ),
            (
                "attack_foe",
                Order::Attack {
                    target: Target::Unit(foe_id),
                },
                true,
            ),
            (
                "attack_mate_loot",
                Order::Attack {
                    target: Target::Unit(mate_loot),
                },
                false,
            ),
            (
                "attack_own_loot",
                Order::Attack {
                    target: Target::Unit(own_loot),
                },
                false,
            ),
            (
                "cast_ground",
                Order::Cast {
                    slot: hook,
                    target: Target::Pos(MID),
                },
                false,
            ),
            (
                "cast_none",
                Order::Cast {
                    slot: rot,
                    target: Target::None,
                },
                false,
            ),
            (
                "cast_foe",
                Order::Cast {
                    slot: dismember,
                    target: Target::Unit(foe_id),
                },
                false,
            ),
            (
                "use_item",
                Order::Use {
                    slot: mango,
                    target: Target::None,
                },
                false,
            ),
            (
                "put_feet",
                Order::Put {
                    slot: tango,
                    target: Target::None,
                },
                true,
            ),
            (
                "take_loot",
                Order::Take {
                    target: Target::Unit(own_loot),
                },
                false,
            ),
            (
                "learn",
                Order::Learn {
                    slot: AbilitySlot(4),
                },
                false,
            ),
            (
                "learn_talent",
                Order::LearnTalent {
                    talent: TalentSlot(0),
                },
                false,
            ),
            ("learn_attr", Order::LearnAttributeBonus, false),
            (
                "buy",
                Order::Buy {
                    item: ItemId::TANGO,
                },
                false,
            ),
            ("sell", Order::Sell { slot: tango }, false),
            (
                "eject_stash",
                Order::EjectFromStash {
                    slot: ItemSlot(bota_core::BAG_SLOTS as u8),
                },
                true,
            ),
            (
                "swap",
                Order::Swap {
                    from: mango,
                    to: tango,
                },
                false,
            ),
            ("switch_ward", Order::SwitchWard { slot: tango }, false),
            ("toggle_auto", Order::ToggleAuto { slot: rot }, false),
            ("disassemble", Order::Disassemble { slot: tango }, false),
            (
                "combine_lock",
                Order::SetCombineLock {
                    slot: tango,
                    locked: true,
                },
                false,
            ),
            (
                "consume_edda",
                Order::ConsumeEdda {
                    slot: AbilitySlot(0),
                },
                false,
            ),
            (
                "choose_upgrade",
                Order::ChooseUpgrade {
                    upgrade: UpgradeKind::Shard,
                    option: 1,
                },
                false,
            ),
            ("glyph", Order::Glyph, false),
            ("scan", Order::Scan { at: MID }, false),
            ("buyback", Order::Buyback, false),
            (
                "craft_neutral",
                Order::CraftNeutral {
                    artifact: 0,
                    enchantment: 0,
                },
                false,
            ),
            (
                "cheat",
                Order::Cheat {
                    cheat: Cheat::Gold { amount: 1 },
                },
                false,
            ),
        ];

        for (row_name, order, exact) in rows {
            covered[order_kind(&order)] = true;
            for queue in [false, true] {
                let verdict = if exact {
                    srv.assert_exact_parity(pudge, None, order, queue)
                } else {
                    srv.assert_order_parity_queued(pudge, None, order, queue)
                };
                if !matches!(verdict, Verdict::Unknown(_)) {
                    decided += 1;
                }
                let _ = (name, row_name);
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(covered.iter().all(|&c| c), "all 26 Order variants covered");
    assert!(decided > 300, "decided only {decided} cells");

    // Solo Radiant seat attacking both own and enemy dropped Branches is Legal with exact parity.
    let (mut srv2, [p2, a2]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(MID)
                .item(ItemId::IRON_BRANCH),
            SeatSpec::dire(HeroId::AXE)
                .at(MID + Vec2::from_ints(110, 0))
                .item(ItemId::IRON_BRANCH),
        ])
        .build();
    for s in [p2, a2] {
        let slot = item_slot(&srv2, s, ItemId::IRON_BRANCH);
        let at = srv2.view(s).pos;
        srv2.hero(s).order(Order::Put {
            slot,
            target: Target::Pos(at),
        });
    }
    srv2.wait_until(secs(2.0), "both branches on ground", |s| {
        s.view_of(p2).as_view().loot.len() == 2
    });
    let loot_ids: Vec<EntityId> = srv2
        .view_of(p2)
        .as_view()
        .loot
        .iter()
        .map(|l| l.id)
        .collect();
    for id in loot_ids {
        assert_eq!(
            srv2.assert_exact_parity(
                p2,
                None,
                Order::Attack {
                    target: Target::Unit(id),
                },
                false,
            ),
            Verdict::Legal
        );
    }
}

// =========================================================================
// 2. Cross-Team Illusions (Disruption, Reflection, Wall of Replica, Dark Portrait)
// =========================================================================

fn copy_owners(
    view: &WorldView,
    hero: HeroId,
    team: Team,
    real: Option<EntityId>,
) -> Vec<Option<SlotId>> {
    view.units
        .iter()
        .filter(|u| {
            u.kind == UnitKind::Hero && u.hero == Some(hero) && u.team == team && Some(u.id) != real
        })
        .map(|u| u.owner)
        .collect()
}

#[test]
fn cross_team_illusions_disruption_reflection_wall_and_dark_portrait_owner_contracts() {
    let build_gathered = |picks: Vec<(Team, HeroId)>| {
        let specs: Vec<_> = picks
            .into_iter()
            .enumerate()
            .map(|(i, (t, h))| {
                SeatSpec::new(t, h)
                    .at(MID + Vec2::from_ints(220 * i as i32, 0))
                    .level(25)
                    .scepter()
            })
            .collect();
        TestServer::builder()
            .map(DOTA_ID)
            .preset(RulePreset::SoloMid)
            .no_creeps()
            .with_spectator()
            .seats_vec(specs)
            .build()
    };

    // 1) Disruption of enemy hero -> 2 Radiant Axe illusions owned by Shadow Demon to all views.
    let (mut s1, seats1) = build_gathered(vec![
        (Team::Radiant, HeroId::SHADOW_DEMON),
        (Team::Dire, HeroId::AXE),
    ]);
    s1.hero(seats1[0]).learn(Ab::DISRUPTION, 1).refresh();
    s1.hero(seats1[0]).cast_on(Ab::DISRUPTION, seats1[1]);
    s1.wait_until(secs(5.0), "Disruption illusions spawn", |s| {
        copy_owners(
            s.view_of(seats1[0]).as_view(),
            HeroId::AXE,
            Team::Radiant,
            None,
        )
        .len()
            == 2
    });
    for view in [
        s1.view_of(seats1[0]).as_view(),
        s1.view_of(seats1[1]).as_view(),
        s1.full_view().as_view(),
    ] {
        assert_eq!(
            copy_owners(view, HeroId::AXE, Team::Radiant, None),
            vec![Some(SlotId(0)), Some(SlotId(0))]
        );
    }

    // 2) Disruption of ally -> Radiant sees SD owner; Dire sees all 3 masked under Axe's seat.
    let (mut s2, seats2) = build_gathered(vec![
        (Team::Radiant, HeroId::SHADOW_DEMON),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::LION),
    ]);
    s2.hero(seats2[0]).learn(Ab::DISRUPTION, 1).refresh();
    s2.hero(seats2[0]).cast_on(Ab::DISRUPTION, seats2[1]);
    s2.wait_until(secs(5.0), "ally Disruption illusions spawn", |s| {
        copy_owners(
            s.view_of(seats2[2]).as_view(),
            HeroId::AXE,
            Team::Radiant,
            None,
        )
        .len()
            == 3
    });
    let real_axe = s2.view_of(seats2[0]).player(SlotId(1)).unwrap().unit;
    assert_eq!(
        copy_owners(
            s2.view_of(seats2[0]).as_view(),
            HeroId::AXE,
            Team::Radiant,
            real_axe
        ),
        vec![Some(SlotId(0)), Some(SlotId(0))]
    );
    assert_eq!(
        copy_owners(
            s2.view_of(seats2[2]).as_view(),
            HeroId::AXE,
            Team::Radiant,
            None
        ),
        vec![Some(SlotId(1)), Some(SlotId(1)), Some(SlotId(1))]
    );

    // 3) Disruption of Shadow Demon self -> Dire sees 3 SD bodies under SlotId(0).
    let (mut s3, seats3) = build_gathered(vec![
        (Team::Radiant, HeroId::SHADOW_DEMON),
        (Team::Dire, HeroId::AXE),
    ]);
    s3.hero(seats3[0]).learn(Ab::DISRUPTION, 1).refresh();
    s3.hero(seats3[0]).cast_on(Ab::DISRUPTION, seats3[0]);
    s3.wait_until(secs(5.0), "self Disruption illusions spawn", |s| {
        copy_owners(
            s.view_of(seats3[1]).as_view(),
            HeroId::SHADOW_DEMON,
            Team::Radiant,
            None,
        )
        .len()
            == 3
    });
    assert_eq!(
        copy_owners(
            s3.view_of(seats3[1]).as_view(),
            HeroId::SHADOW_DEMON,
            Team::Radiant,
            None
        ),
        vec![Some(SlotId(0)); 3]
    );

    // 4) Terrorblade Reflection -> owner None to both views.
    let (mut s4, seats4) = build_gathered(vec![
        (Team::Radiant, HeroId::TERRORBLADE),
        (Team::Dire, HeroId::AXE),
    ]);
    s4.hero(seats4[0]).learn(Ab::REFLECTION, 1).refresh();
    s4.hero(seats4[0])
        .cast_on(Ab::REFLECTION, MID + Vec2::from_ints(220, 0));
    s4.wait_until(secs(2.0), "Reflection spawns", |s| {
        copy_owners(
            s.view_of(seats4[0]).as_view(),
            HeroId::AXE,
            Team::Radiant,
            None,
        )
        .len()
            == 1
    });
    for seat in [seats4[0], seats4[1]] {
        assert_eq!(
            copy_owners(s4.view_of(seat).as_view(), HeroId::AXE, Team::Radiant, None),
            vec![None]
        );
    }

    // 5) Dark Seer Wall of Replica -> owner Some(SlotId(0)) to both views.
    let (mut s5, seats5) = build_gathered(vec![
        (Team::Radiant, HeroId::DARK_SEER),
        (Team::Dire, HeroId::AXE),
    ]);
    s5.hero(seats5[0]).learn(Ab::WALL_OF_REPLICA, 1).refresh();
    s5.hero(seats5[0])
        .cast_on(Ab::WALL_OF_REPLICA, MID + Vec2::from_ints(220, 0));
    s5.wait_until(secs(2.0), "Wall of Replica spawns", |s| {
        !copy_owners(
            s.view_of(seats5[0]).as_view(),
            HeroId::AXE,
            Team::Radiant,
            None,
        )
        .is_empty()
    });
    for seat in [seats5[0], seats5[1]] {
        let owners = copy_owners(s5.view_of(seat).as_view(), HeroId::AXE, Team::Radiant, None);
        assert!(!owners.is_empty() && owners.iter().all(|&o| o == Some(SlotId(0))));
    }

    // 6) Grimstroke Scepter Dark Portrait -> owner Some(SlotId(0)) to both views.
    let (mut s6, seats6) = build_gathered(vec![
        (Team::Radiant, HeroId::GRIMSTROKE),
        (Team::Dire, HeroId::AXE),
    ]);
    s6.hero(seats6[0]).refresh();
    s6.hero(seats6[0]).cast_on(Ab::DARK_PORTRAIT, seats6[1]);
    s6.wait_until(secs(2.0), "Dark Portrait spawns", |s| {
        copy_owners(
            s.view_of(seats6[0]).as_view(),
            HeroId::AXE,
            Team::Radiant,
            None,
        )
        .len()
            == 1
    });
    for seat in [seats6[0], seats6[1]] {
        assert_eq!(
            copy_owners(s6.view_of(seat).as_view(), HeroId::AXE, Team::Radiant, None),
            vec![Some(SlotId(0))]
        );
    }
}

// =========================================================================
// 3. Fog of War Byte-Identity, Diagonal MoveDirection, and Infest Privacy
// =========================================================================

fn fog_illusion_bytes(
    hero: HeroId,
    dur: std::time::Duration,
    expected_illusions: usize,
    action: impl FnOnce(&mut TestServer, SeatHandle),
) -> Vec<Vec<u8>> {
    let rad_home = map_of(DOTA_ID).fountains[0] + Vec2::from_ints(500, 500);
    let dire_home = map_of(DOTA_ID).fountains[1] - Vec2::from_ints(500, 500);
    let (mut srv, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(hero).at(MID).level(13).max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(MID + Vec2::from_ints(500, 0)),
        ])
        .build();
    srv.hero(rad).at(rad_home);
    srv.hero(dire).at(dire_home);
    srv.advance(ms(100));
    assert!(srv.view_of(dire).player(SlotId(0)).unwrap().unit.is_none());

    action(&mut srv, rad);

    let mut frames = Vec::new();
    let t0 = srv.game_time();
    while srv.game_time() - t0 < dur {
        srv.advance(ms(50));
        frames.push(snapshot_bytes(&srv, dire));
    }
    let hero_bodies = srv
        .full_view()
        .units()
        .filter(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::Hero)
        .count();
    assert_eq!(hero_bodies, 1 + expected_illusions, "{hero:?}");
    frames
}

#[test]
fn fow_byte_identity_mischief_diagonal_move_and_infest_hero_and_creep_privacy() {
    // 1) Fogged Manta, Illusion Rune, and Naga Mirror Image leave enemy wire frames byte-identical.
    let quiet_manta = fog_illusion_bytes(HeroId::ANTIMAGE, ms(400), 0, |s, r| {
        s.hero(r).item(ItemId::MANTA);
        s.advance(ms(100));
    });
    let active_manta = fog_illusion_bytes(HeroId::ANTIMAGE, ms(400), 2, |s, r| {
        s.hero(r).item(ItemId::MANTA);
        let t_before = s.game_time();
        s.hero(r).use_item(ItemId::MANTA);
        let rem = ms(100).saturating_sub(s.game_time() - t_before);
        if !rem.is_zero() {
            s.advance(rem);
        }
    });
    assert_eq!(quiet_manta, active_manta, "fogged Manta leaked");

    let rune_fog = |pick_up: bool| {
        let spot = map_of(DOTA_ID)
            .rune_spots
            .iter()
            .find(|s| matches!(s.kind, RuneSpotKind::River))
            .unwrap()
            .at;
        let (mut srv, [sf, dire]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(spot),
                SeatSpec::dire(HeroId::AXE),
            ])
            .build();
        srv.spawn_rune(bota_proto::RuneKind::Illusion, spot);
        srv.advance(ms(100));
        let t_before = srv.game_time();
        if pick_up {
            let rune = srv.view_of(sf).as_view().runes[0].id;
            srv.hero(sf).take(Target::Unit(rune));
        }
        let rem = ms(100).saturating_sub(srv.game_time() - t_before);
        if !rem.is_zero() {
            srv.advance(rem);
        }
        let mut frames = Vec::new();
        for _ in 0..8 {
            srv.advance(ms(34));
            frames.push(snapshot_bytes(&srv, dire));
        }
        let bodies = srv
            .full_view()
            .units()
            .filter(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::Hero)
            .count();
        assert_eq!(bodies, 1 + if pick_up { 2 } else { 0 });
        frames
    };
    assert_eq!(
        rune_fog(false),
        rune_fog(true),
        "fogged Illusion Rune leaked"
    );

    let quiet_naga = fog_illusion_bytes(HeroId::NAGA_SIREN, secs(1.2), 0, |s, _| {
        s.advance(ms(100));
    });
    let active_naga = fog_illusion_bytes(HeroId::NAGA_SIREN, secs(1.2), 3, |s, r| {
        let t_before = s.game_time();
        s.hero(r).cast(Ab::MIRROR_IMAGE);
        let rem = ms(100).saturating_sub(s.game_time() - t_before);
        if !rem.is_zero() {
            s.advance(rem);
        }
    });
    assert_eq!(quiet_naga, active_naga, "fogged Mirror Image leaked");

    // 2) Fogged Monkey King Mischief (enter & cancel in fog) is byte-identical even on re-entry.
    let mischief_run = |cast_it: bool| {
        let rad_home = map_of(DOTA_ID).fountains[0] + Vec2::from_ints(500, 500);
        let dire_home = map_of(DOTA_ID).fountains[1] - Vec2::from_ints(500, 500);
        let (mut srv, [mk, dire]) = TestServer::builder()
            .map(DOTA_ID)
            .preset(RulePreset::SoloMid)
            .no_creeps()
            .seats([
                SeatSpec::radiant(HeroId::MONKEY_KING)
                    .at(MID)
                    .level(11)
                    .max_abilities(),
                SeatSpec::dire(HeroId::AXE).at(MID + Vec2::from_ints(500, 0)),
            ])
            .build();
        srv.hero(mk).at(rad_home);
        srv.hero(dire).at(dire_home);
        srv.advance(ms(100));
        let m_slot = ability_slot(&srv, mk, Ab::MISCHIEF);
        let t_before = srv.game_time();
        if cast_it {
            srv.hero(mk).order(Order::Cast {
                slot: m_slot,
                target: Target::None,
            });
            srv.wait_for_effect(mk, Ef::MISCHIEF_TRANSFORM, secs(1.0));
            srv.advance(ms(167));
            srv.hero(mk).order(Order::Cast {
                slot: m_slot,
                target: Target::None,
            });
            srv.wait_for_effect_end(mk, Ef::MISCHIEF_TRANSFORM, secs(1.0));
        }
        let rem = ms(600).saturating_sub(srv.game_time() - t_before);
        if !rem.is_zero() {
            srv.advance(rem);
        }
        let fog_bytes = snapshot_bytes(&srv, dire);
        srv.hero(mk).at(MID);
        srv.hero(dire).at(MID + Vec2::from_ints(500, 0));
        srv.advance(ms(100));
        let re_bytes = snapshot_bytes(&srv, dire);
        (fog_bytes, re_bytes)
    };
    assert_eq!(
        mischief_run(false),
        mischief_run(true),
        "fogged Mischief leaked"
    );

    // 3) Diagonal MoveDirection across full map without fixed-point overflow.
    let (mut s_diag, [axe_d, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(MID),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    s_diag.hero(axe_d).order(Order::MoveDirection {
        toward: Vec2::from_ints(rules::MAP_SIZE, rules::MAP_SIZE),
    });
    s_diag.advance(ms(300));
    let before = s_diag.view(axe_d).pos;
    let t0 = s_diag.game_time();
    s_diag.advance(ms(500));
    let elapsed_secs = (s_diag.game_time() - t0).as_secs_f32();
    let after = s_diag.view(axe_d).pos;
    let (to_x, to_y) = (
        rules::MAP_SIZE as f32 - before.x.to_f32(),
        rules::MAP_SIZE as f32 - before.y.to_f32(),
    );
    let len = to_x.hypot(to_y);
    let dist = elapsed_secs * 315.0;
    assert!(((after.x - before.x).to_f32() - dist * to_x / len).abs() < 2.0);
    assert!(((after.y - before.y).to_f32() - dist * to_y / len).abs() < 2.0);

    // 4) Infest hero hides body, publishes INFEST_EFFECT to Radiant only, replay parity, Consume restores.
    let (mut s_ih, [ls, sven, foe_ih]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(Vec2::from_ints(8_000, 5_000))
                .facing(Vec2::from_ints(8_100, 5_000))
                .level(6)
                .learn(Ab::INFEST, 1),
            SeatSpec::radiant(HeroId::SVEN).at(Vec2::from_ints(8_100, 5_000)),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(8_400, 5_000)),
        ])
        .build();
    let mark_ih = s_ih.checkpoint();
    assert!(s_ih.view_of(foe_ih).seat_hero(ls).is_some());
    let ls_id = s_ih.view(ls).id;
    let sven_id = s_ih.entity_of(ls, sven).unwrap();
    s_ih.hero(ls).cast_on(Ab::INFEST, sven);
    s_ih.wait_until(secs(2.0), "Lifestealer enters Sven", |s| {
        !s.view(ls).has_world_body()
    });
    assert_eq!(s_ih.view(ls).control_host, None);
    let host_v = s_ih.view_of(ls).unit(sven_id).unwrap();
    assert!(host_v.has_world_body());
    assert_eq!(s_ih.view(ls).pos, host_v.pos);
    let mark = host_v
        .effects
        .iter()
        .find(|e| e.id == Ef::INFEST_EFFECT)
        .expect("INFEST_EFFECT on host");
    assert_eq!(
        (mark.caster, mark.inflictor),
        (Some(ls_id), Some(Inflictor::Ability(Ab::INFEST)))
    );
    assert!(
        bota_client_core::ui::bodies(s_ih.view_of(ls).as_view(), None, 1.0)
            .iter()
            .all(|b| b.unit.id != ls_id)
    );
    assert!(
        s_ih.view_of(foe_ih)
            .player(SlotId(0))
            .unwrap()
            .unit
            .is_none()
    );
    assert!(
        !s_ih
            .view_of(foe_ih)
            .seat_hero(sven)
            .unwrap()
            .has_effect(Ef::INFEST_EFFECT)
    );
    s_ih.hero(ls).cast(Ab::CONSUME);
    s_ih.wait_until(secs(1.0), "Consume restores body", |s| {
        s.view(ls).has_world_body()
    });
    assert!(!s_ih.view(sven).has_effect(Ef::INFEST_EFFECT));
    s_ih.assert_all_replay_parity_since(mark_ih);

    // 5) Infest enemy creep keeps Dire spawn model, grants Consume & +400 HP to Radiant, hides rider from Dire.
    let at_c = Vec2::from_ints(8_000, 5_000);
    let (mut s_ic, [ls_c, foe_c]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(at_c)
                .level(6)
                .learn(Ab::INFEST, 1),
            SeatSpec::dire(HeroId::AXE).at(at_c + Vec2::from_ints(400, 0)),
        ])
        .build();
    let mark_ic = s_ic.checkpoint();
    s_ic.create_creeps(ls_c, true, at_c + Vec2::from_ints(120, 0));
    let creep = s_ic
        .find_unit(ls_c, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Dire
        })
        .expect("Dire melee creep");
    let creep_rad_id = s_ic.unit_view(creep).id;
    s_ic.hero(ls_c).cast_on(Ab::INFEST, creep);
    s_ic.wait_until(secs(2.0), "Lifestealer infests Dire creep", |s| {
        s.view(ls_c).control_host == Some(creep_rad_id)
    });
    let own_c = s_ic.unit_view(creep);
    assert_eq!(
        (own_c.team, own_c.model_team()),
        (Team::Radiant, Team::Dire)
    );
    assert_eq!(own_c.owner, Some(SlotId(0)));
    assert_eq!(own_c.max_hp, 950);
    assert!(own_c.abilities.iter().any(|a| a.id == Ab::CONSUME));
    let dire_c = s_ic
        .view_of(foe_c)
        .units()
        .find(|u| u.kind == UnitKind::CreepMelee && u.team == Team::Radiant)
        .expect("Dire sees converted creep");
    assert_eq!(
        (dire_c.team, dire_c.model_team()),
        (Team::Radiant, Team::Dire)
    );
    assert_eq!(dire_c.owner, None);
    assert!(dire_c.abilities.is_empty());
    assert!(!dire_c.has_effect(Ef::INFEST_EFFECT));
    assert!(
        s_ic.view_of(foe_c)
            .player(SlotId(0))
            .unwrap()
            .unit
            .is_none()
    );
    s_ic.assert_all_replay_parity_since(mark_ic);
}

// =========================================================================
// 4. Hidden Bodies (all 22 banish / hide / ride / split / egg / neutral cases)
// =========================================================================

struct HiddenArena {
    srv: TestServer,
    seats: Vec<SeatHandle>,
    foe: SeatHandle,
    mark: bota_testkit::Checkpoint,
}

impl HiddenArena {
    fn new(caster: HeroId, ally: Option<HeroId>) -> Self {
        Self::with_opponent(caster, ally, HeroId::AXE, true, None)
    }

    fn with_opponent(
        caster: HeroId,
        ally: Option<HeroId>,
        opponent: HeroId,
        immortal: bool,
        master_key: Option<[u8; 32]>,
    ) -> Self {
        let gem = item_id("item_gem");
        let mut specs = vec![
            SeatSpec::radiant(caster)
                .at(MID)
                .level(30)
                .max_abilities()
                .item(gem)
                .refresh(),
        ];
        if let Some(a) = ally {
            specs.push(
                SeatSpec::radiant(a)
                    .at(MID + Vec2::from_ints(100, 0))
                    .level(18),
            );
        }
        specs.push(
            SeatSpec::dire(opponent)
                .at(MID + Vec2::from_ints(450, 0))
                .item(gem),
        );
        let mut b = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .all_vision(true)
            .neutral_items(true)
            .immortal_heroes(immortal)
            .with_replay_parity();
        if let Some(k) = master_key {
            b = b.seed(7).master_key(k);
        }
        let (srv, seats) = b.seats_vec(specs).build();
        let foe = *seats.last().unwrap();
        let mark = srv.checkpoint();
        Self {
            srv,
            seats,
            foe,
            mark,
        }
    }

    fn assert_body(&self, seat: SeatHandle, body: bool, out_of_game: bool) {
        let own = self.srv.view(seat);
        assert_eq!(own.has_world_body(), body, "{:?} live body", own.hero);
        assert_eq!(
            own.statuses.bits & StatusFlags::OUT_OF_GAME != 0,
            out_of_game,
            "{:?} OUT_OF_GAME",
            own.hero
        );
        let opp = if seat == self.foe {
            self.seats[0]
        } else {
            self.foe
        };
        let enemy = self.srv.view_of(opp);
        assert_eq!(
            enemy.seat_hero(seat).is_some(),
            body,
            "{:?} enemy body",
            own.hero
        );
        assert_eq!(
            enemy
                .player(SlotId(seat.index() as u8))
                .unwrap()
                .unit
                .is_some(),
            body,
            "{:?} enemy scoreboard handle",
            own.hero
        );
    }

    fn assert_dur(&self, seat: SeatHandle, eff: Ef, ticks: u32) {
        let view = self.srv.view(seat);
        let e = view
            .effects
            .iter()
            .find(|e| e.id == eff)
            .unwrap_or_else(|| panic!("missing {eff:?}"));
        assert_eq!(e.ticks_total, Some(ticks), "{eff:?}");
    }
}

#[test]
fn hidden_bodies_banishes_rides_flights_splits_and_neutral_meteor_match_replay() {
    // 1) Puck Phase Shift (98t, collision preserved, !PHASED, enemy attack rejected UnknownTarget).
    let mut a = HiddenArena::new(HeroId::PUCK, None);
    let puck = a.seats[0];
    let foe = a.foe;
    a.assert_body(puck, true, false);
    let (coll, pos) = (a.srv.view(puck).collision, a.srv.view(puck).pos);
    let atk = Order::Attack {
        target: Target::Unit(a.srv.entity_of(foe, puck).unwrap()),
    };
    assert_eq!(
        a.srv.assert_exact_parity(foe, None, atk, false),
        Verdict::Legal
    );
    a.srv.hero(puck).cast(Ab::PHASE_SHIFT);
    a.srv.wait_for_effect(puck, Ef::PHASE_SHIFT, secs(1.0));
    a.assert_dur(puck, Ef::PHASE_SHIFT, 98);
    a.assert_body(puck, false, true);
    assert_eq!(
        (a.srv.view(puck).collision, a.srv.view(puck).pos),
        (coll, pos)
    );
    assert_eq!(a.srv.view(puck).statuses.bits & StatusFlags::PHASED, 0);
    assert_eq!(
        a.srv.assert_exact_parity(foe, None, atk, false),
        Verdict::Illegal(RejectReason::UnknownTarget)
    );
    a.srv.wait_for_effect_end(puck, Ef::PHASE_SHIFT, secs(5.0));
    a.assert_body(puck, true, false);
    a.srv.assert_all_replay_parity_since(a.mark);

    // 2) Dissimilate (33t), Doppelganger (30t), Phantasm (15t).
    for (hero, ab, eff) in [
        (HeroId::VOID_SPIRIT, Ab::DISSIMILATE, Ef::DISSIMILATE_PHASE),
        (
            HeroId::PHANTOM_LANCER,
            Ab::DOPPELGANGER,
            Ef::DOPPELGANGER_PHASE,
        ),
        (HeroId::CHAOS_KNIGHT, Ab::PHANTASM, Ef::PHANTASM_INVULN),
    ] {
        let mut ar = HiddenArena::new(hero, None);
        let c = ar.seats[0];
        ar.assert_body(c, true, false);
        if ab == Ab::DOPPELGANGER {
            let to = ar.srv.view(c).pos + Vec2::from_ints(220, 0);
            ar.srv.hero(c).cast_on(ab, to);
        } else {
            ar.srv.hero(c).cast(ab);
        }
        ar.srv.wait_for_effect(c, eff, secs(2.0));
        ar.assert_body(c, false, true);
        ar.srv.wait_for_effect_end(c, eff, secs(3.0));
        assert!(ar.srv.view(c).has_world_body());
        assert_eq!(ar.srv.view(c).statuses.bits & StatusFlags::OUT_OF_GAME, 0);
    }

    // 3) Astral Imprisonment (without Shard hidden; with Shard visible + 70% MS) & Disruption (83t).
    for shard in [false, true] {
        let mut ar = HiddenArena::new(HeroId::OBSIDIAN_DESTROYER, Some(HeroId::SVEN));
        let (od, sven) = (ar.seats[0], ar.seats[1]);
        if shard {
            ar.srv.hero(od).shard();
        }
        let base_ms = ar.srv.view(sven).move_speed;
        ar.srv.hero(od).cast_on(Ab::ASTRAL_IMPRISONMENT, sven);
        ar.srv
            .wait_for_effect(sven, Ef::ASTRAL_IMPRISONMENT_PRISON, secs(2.0));
        ar.assert_dur(sven, Ef::ASTRAL_IMPRISONMENT_PRISON, 120);
        ar.assert_body(sven, shard, true);
        if shard {
            assert_eq!(ar.srv.view(sven).move_speed, base_ms.mul_ratio(70, 100));
        }
        ar.srv
            .wait_for_effect_end(sven, Ef::ASTRAL_IMPRISONMENT_PRISON, secs(5.5));
        ar.assert_body(sven, true, false);
    }
    let mut a_sd = HiddenArena::new(HeroId::SHADOW_DEMON, Some(HeroId::SVEN));
    let (sd, sv_sd) = (a_sd.seats[0], a_sd.seats[1]);
    a_sd.srv.hero(sd).cast_on(Ab::DISRUPTION, sv_sd);
    a_sd.srv
        .wait_for_effect(sv_sd, Ef::SHADOW_DEMON_DISRUPTION, secs(2.0));
    a_sd.assert_dur(sv_sd, Ef::SHADOW_DEMON_DISRUPTION, 83);
    a_sd.assert_body(sv_sd, false, true);
    a_sd.srv
        .wait_for_effect_end(sv_sd, Ef::SHADOW_DEMON_DISRUPTION, secs(4.0));
    assert!(a_sd.srv.view(sv_sd).has_world_body());

    // 4) Centaur Hitch a Ride (+200 range, visible, Warcry legal) & Ringmaster Escape Act (+24% MS, untargetable).
    let mut a_ct = HiddenArena::new(HeroId::CENTAUR, Some(HeroId::SVEN));
    let (ct, sv_ct) = (a_ct.seats[0], a_ct.seats[1]);
    a_ct.srv.hero(ct).scepter();
    a_ct.srv.hero(sv_ct).learn(Ab::WARCRY, 1);
    let base_rng = a_ct.srv.view(sv_ct).attack_range;
    a_ct.srv.hero(ct).cast(Ab::WORK_HORSE);
    a_ct.srv
        .wait_for_effect(ct, Ef::CENTAUR_WORK_HORSE, secs(2.0));
    a_ct.srv.hero(ct).cast_on(Ab::CENTAUR_MOUNT, sv_ct);
    a_ct.srv.wait_for_effect(sv_ct, Ef::CENTAUR_CART, secs(2.0));
    a_ct.assert_dur(sv_ct, Ef::CENTAUR_CART, 240);
    a_ct.assert_body(sv_ct, true, false);
    assert_eq!(
        a_ct.srv.view(sv_ct).attack_range,
        base_rng + Fixed::from_int(200)
    );
    let wc = ability_slot(&a_ct.srv, sv_ct, Ab::WARCRY);
    assert_eq!(
        a_ct.srv.assert_exact_parity(
            sv_ct,
            None,
            Order::Cast {
                slot: wc,
                target: Target::None,
            },
            false,
        ),
        Verdict::Legal
    );

    let mut a_rm = HiddenArena::new(HeroId::RINGMASTER, Some(HeroId::SVEN));
    let (rm, sv_rm, foe_rm) = (a_rm.seats[0], a_rm.seats[1], a_rm.foe);
    let rm_base_ms = a_rm.srv.view(sv_rm).move_speed;
    a_rm.srv.hero(rm).cast_on(Ab::ESCAPE_ACT, sv_rm);
    a_rm.srv
        .wait_for_effect(sv_rm, Ef::RINGMASTER_ESCAPE_ACT, secs(2.0));
    a_rm.assert_dur(sv_rm, Ef::RINGMASTER_ESCAPE_ACT, 96);
    a_rm.assert_body(sv_rm, true, false);
    assert_eq!(
        a_rm.srv.view(sv_rm).move_speed,
        rm_base_ms.mul_ratio(124, 100)
    );
    // Boxed Sven is untargetable: Axe cannot launch an attack against Sven while boxed.
    let sv_id_for_foe = a_rm.srv.entity_of(foe_rm, sv_rm).unwrap();
    a_rm.srv.clear_events();
    a_rm.srv.hero(foe_rm).attack(sv_rm);
    a_rm.srv.advance(secs(1.0));
    assert!(
        a_rm.srv
            .events_for(foe_rm)
            .raw()
            .iter()
            .all(|e| !matches!(e.kind, EventKind::AttackLaunched { target: Some(t), .. } if t == sv_id_for_foe)),
        "enemy must not attack unit inside Escape Act"
    );
    a_rm.srv
        .wait_for_effect_end(sv_rm, Ef::RINGMASTER_ESCAPE_ACT, secs(4.5));
    a_rm.srv.hero(foe_rm).attack(sv_rm);
    a_rm.srv.wait_until(secs(2.0), "enemy attacks after Escape Act ends", |s| {
        s.events_for(foe_rm)
            .raw()
            .iter()
            .any(|e| matches!(e.kind, EventKind::AttackLaunched { target: Some(t), .. } if t == sv_id_for_foe))
    });

    // 5) Meepo Shard Fling (allied creep visible & stunned 5s), Snapfire Gobble Up/Spit, Pocket Riki, ordinary Tricks.
    let mut a_mp = HiddenArena::new(HeroId::MEEPO, None);
    let (mp, foe_mp) = (a_mp.seats[0], a_mp.foe);
    a_mp.srv
        .create_creeps(mp, false, MID + Vec2::from_ints(140, 0));
    let creep = a_mp
        .srv
        .find_unit(mp, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .unwrap();
    a_mp.srv.hero(mp).shard();
    a_mp.srv.hero(mp).cast_on(Ab::DIVIDED_WE_STAND, creep);
    a_mp.srv.wait_for_effect(mp, Ef::FLING_CARRIER, secs(2.0));
    a_mp.assert_dur(mp, Ef::FLING_CARRIER, 150);
    a_mp.srv.advance(ms(50));
    assert!(a_mp.srv.unit_view(creep).has_world_body());
    assert_ne!(
        a_mp.srv.unit_view(creep).statuses.bits & StatusFlags::STUNNED,
        0
    );
    let enemy_creep = a_mp
        .srv
        .find_unit(foe_mp, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .unwrap();
    assert_eq!(
        a_mp.srv.assert_exact_parity(
            foe_mp,
            None,
            Order::Attack {
                target: Target::Unit(a_mp.srv.unit_view(enemy_creep).id),
            },
            false,
        ),
        Verdict::Legal
    );
    a_mp.srv
        .wait_for_effect_end(mp, Ef::FLING_CARRIER, secs(6.0));
    assert_eq!(
        a_mp.srv.unit_view(creep).statuses.bits & StatusFlags::STUNNED,
        0
    );

    let mut a_sn = HiddenArena::new(HeroId::SNAPFIRE, Some(HeroId::SVEN));
    let (sn, sv_sn) = (a_sn.seats[0], a_sn.seats[1]);
    a_sn.srv.hero(sn).scepter();
    let orig_sv = a_sn.srv.view(sv_sn).id;
    a_sn.srv.hero(sn).cast_on(Ab::GOBBLE_UP, sv_sn);
    a_sn.srv
        .wait_for_effect(sv_sn, Ef::SNAPFIRE_GOBBLE_UP_UNIT, secs(2.0));
    a_sn.assert_dur(sn, Ef::SNAPFIRE_GOBBLE_UP_BELLY, 90);
    a_sn.srv.advance(ms(50));
    a_sn.assert_body(sv_sn, false, true);
    assert_eq!(a_sn.srv.view(sn).pos, a_sn.srv.view(sv_sn).pos);
    let spit_aim = a_sn.srv.view(sn).pos + Vec2::from_ints(0, 250);
    a_sn.srv.hero(sn).cast_on(Ab::SPIT_CREEP, spit_aim);
    a_sn.srv
        .wait_for_effect_end(sv_sn, Ef::SNAPFIRE_GOBBLE_UP_UNIT, secs(4.0));
    a_sn.assert_body(sv_sn, true, false);
    assert_eq!(a_sn.srv.view(sv_sn).id, orig_sv);

    let mut a_rk = HiddenArena::new(HeroId::RIKI, Some(HeroId::SVEN));
    let (rk, sv_rk) = (a_rk.seats[0], a_rk.seats[1]);
    a_rk.srv.hero(rk).scepter();
    let rk_base_ms = a_rk.srv.view(sv_rk).move_speed;
    a_rk.srv.hero(rk).cast_on(Ab::TRICKS_OF_THE_TRADE, sv_rk);
    a_rk.srv
        .wait_for_effect(rk, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE, secs(2.0));
    a_rk.assert_dur(rk, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE, 90);
    a_rk.assert_body(rk, false, true);
    a_rk.assert_body(sv_rk, true, false);
    assert_eq!(a_rk.srv.view(rk).pos, a_rk.srv.view(sv_rk).pos);
    assert_eq!(
        a_rk.srv.view(sv_rk).move_speed,
        rk_base_ms.mul_ratio(115, 100)
    );
    a_rk.srv
        .wait_for_effect_end(rk, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE, secs(4.0));
    a_rk.assert_body(rk, true, false);

    let mut a_rk2 = HiddenArena::new(HeroId::RIKI, None);
    let rk2 = a_rk2.seats[0];
    let rk2_at = a_rk2.srv.view(rk2).pos + Vec2::from_ints(200, 0);
    a_rk2.srv.hero(rk2).cast_on(Ab::TRICKS_OF_THE_TRADE, rk2_at);
    a_rk2
        .srv
        .wait_for_effect(rk2, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE, secs(2.0));
    a_rk2.assert_dur(rk2, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE, 60);
    a_rk2.assert_body(rk2, false, true);
    a_rk2
        .srv
        .wait_for_effect_end(rk2, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE, secs(3.0));
    a_rk2.assert_body(rk2, true, false);

    // 6) Tusk Snowball (ally boarding + launch), Phoenix Scepter Supernova (egg), WD Switcheroo.
    let mut a_tk = HiddenArena::new(HeroId::TUSK, Some(HeroId::SVEN));
    let (tk, sv_tk, foe_tk) = (a_tk.seats[0], a_tk.seats[1], a_tk.foe);
    a_tk.srv.hero(tk).cast_on(Ab::SNOWBALL, foe_tk);
    a_tk.srv
        .wait_for_effect(tk, Ef::TUSK_SNOWBALL_MOVEMENT, secs(2.0));
    a_tk.assert_body(tk, false, true);
    let sv_tk_id = a_tk.srv.entity_of(tk, sv_tk).unwrap();
    a_tk.srv.hero(tk).order(Order::Move {
        target: Target::Unit(sv_tk_id),
    });
    a_tk.srv
        .wait_for_effect(sv_tk, Ef::TUSK_SNOWBALL_MOVEMENT, secs(2.0));
    a_tk.assert_body(sv_tk, false, true);
    a_tk.srv.hero(tk).cast(Ab::LAUNCH_SNOWBALL);
    a_tk.srv.advance(ms(50));
    assert_eq!(a_tk.srv.view(tk).pos, a_tk.srv.view(sv_tk).pos);
    a_tk.srv
        .wait_for_effect_end(sv_tk, Ef::TUSK_SNOWBALL_MOVEMENT, secs(4.0));
    a_tk.assert_body(tk, true, false);
    a_tk.assert_body(sv_tk, true, false);

    let mut a_ph = HiddenArena::new(HeroId::PHOENIX, Some(HeroId::SVEN));
    let (ph, sv_ph, foe_ph) = (a_ph.seats[0], a_ph.seats[1], a_ph.foe);
    a_ph.srv.hero(ph).scepter();
    a_ph.srv.hero(ph).cast_on(Ab::SUPERNOVA, sv_ph);
    a_ph.srv
        .wait_for_effect(ph, Ef::SUPERNOVA_HIDING, secs(2.0));
    a_ph.assert_body(ph, false, true);
    a_ph.assert_body(sv_ph, false, true);
    for viewer in [ph, foe_ph] {
        assert!(a_ph.srv.view_of(viewer).units().any(|u| {
            u.team == Team::Radiant
                && u.hero.is_none()
                && matches!(
                    u.kind,
                    UnitKind::Summon | UnitKind::Ward | UnitKind::WardCombat
                )
                && u.has_world_body()
        }));
    }
    a_ph.srv
        .wait_for_effect_end(ph, Ef::SUPERNOVA_HIDING, secs(7.5));
    a_ph.assert_body(ph, true, false);
    a_ph.assert_body(sv_ph, true, false);

    let mut a_wd = HiddenArena::new(HeroId::WITCH_DOCTOR, None);
    let (wd, foe_wd) = (a_wd.seats[0], a_wd.foe);
    a_wd.srv.hero(wd).shard();
    a_wd.srv.hero(wd).cast(Ab::VOODOO_SWITCHEROO);
    a_wd.srv
        .wait_for_effect(wd, Ef::VOODOO_SWITCHEROO, secs(2.0));
    a_wd.assert_dur(wd, Ef::VOODOO_SWITCHEROO, 75);
    a_wd.assert_body(wd, false, true);
    for v in [wd, foe_wd] {
        assert_eq!(
            a_wd.srv
                .view_of(v)
                .units()
                .filter(|u| u.kind == UnitKind::Summon
                    && u.team == Team::Radiant
                    && u.has_world_body())
                .count(),
            1
        );
    }
    a_wd.srv
        .wait_for_effect_end(wd, Ef::VOODOO_SWITCHEROO, secs(4.0));
    a_wd.assert_body(wd, true, false);

    // 7) Traveling Sven Scepter Storm Bolt & Necrophos Shard Death Seeker, Dawnbreaker Solar Guardian,
    //    Ember Sleight of Fist, Manta 3-tick split, Brewmaster Primal Split.
    for (hero, ab, eff, scepter) in [
        (HeroId::SVEN, Ab::STORM_BOLT, Ef::STORMBOLT_HIDE, true),
        (
            HeroId::NECROPHOS,
            Ab::DEATH_SEEKER,
            Ef::NECROPHOS_DEATH_SEEKER_HIDE,
            false,
        ),
    ] {
        let mut ar = HiddenArena::new(hero, None);
        let (c, f) = (ar.seats[0], ar.foe);
        if scepter {
            ar.srv.hero(c).scepter();
        } else {
            ar.srv.hero(c).shard();
        }
        ar.srv.hero(f).stop();
        ar.srv.hero(c).cast_on(ab, f);
        ar.srv.wait_for_effect(c, eff, secs(2.0));
        ar.assert_body(c, false, true);
        let proj = ar
            .srv
            .view_of(c)
            .as_view()
            .projectiles
            .iter()
            .find(|p| p.inflictor == Some(Inflictor::Ability(ab)))
            .expect("flight published");
        assert_eq!(ar.srv.view(c).pos, proj.pos);
        ar.srv.wait_for_effect_end(c, eff, secs(3.0));
        ar.assert_body(c, true, false);
    }

    let mut a_db = HiddenArena::new(HeroId::DAWNBREAKER, Some(HeroId::SVEN));
    let (db, sv_db) = (a_db.seats[0], a_db.seats[1]);
    let db_pos = a_db.srv.view(sv_db).pos + Vec2::from_ints(0, 210);
    a_db.srv.hero(db).cast_on(Ab::SOLAR_GUARDIAN, db_pos);
    a_db.srv
        .wait_for_effect(db, Ef::SOLAR_GUARDIAN_AIR, secs(4.0));
    a_db.assert_body(db, false, true);
    a_db.srv
        .wait_for_effect_end(db, Ef::SOLAR_GUARDIAN_AIR, secs(2.0));
    a_db.assert_body(db, true, false);

    let mut a_es = HiddenArena::new(HeroId::EMBER_SPIRIT, None);
    let (es, foe_es) = (a_es.seats[0], a_es.foe);
    let es_start = a_es.srv.view(es).pos;
    a_es.srv
        .hero(foe_es)
        .at(es_start + Vec2::from_ints(900, 0))
        .stop();
    a_es.srv.hero(es).stop();
    a_es.srv
        .hero(es)
        .cast_on(Ab::SLEIGHT_OF_FIST, es_start + Vec2::from_ints(450, 0));
    a_es.srv
        .wait_for_effect(es, Ef::SLEIGHT_OF_FIST_CASTER, secs(2.0));
    a_es.srv.hero(es).stop();
    a_es.assert_body(es, false, false);
    a_es.srv
        .wait_for_effect_end(es, Ef::SLEIGHT_OF_FIST_CASTER, secs(2.0));
    a_es.assert_body(es, true, false);
    assert_eq!(a_es.srv.view(es).pos, es_start);

    let mut a_mn = HiddenArena::new(HeroId::ANTIMAGE, None);
    let am_mn = a_mn.seats[0];
    a_mn.srv.hero(am_mn).item(ItemId::MANTA);
    a_mn.srv.hero(am_mn).use_item(ItemId::MANTA);
    a_mn.srv.wait_for_effect(am_mn, Ef::MANTA_PHASE, secs(1.0));
    a_mn.assert_dur(am_mn, Ef::MANTA_PHASE, 3);
    a_mn.assert_body(am_mn, false, true);
    a_mn.srv
        .wait_for_effect_end(am_mn, Ef::MANTA_PHASE, secs(1.0));
    assert!(a_mn.srv.view(am_mn).has_world_body());

    let mut a_bm = HiddenArena::new(HeroId::BREWMASTER, None);
    let bm = a_bm.seats[0];
    let orig_bm = a_bm.srv.view(bm).id;
    a_bm.srv.hero(bm).cast(Ab::PRIMAL_SPLIT);
    a_bm.srv
        .wait_until(secs(3.0), "Primal Split hides Brewmaster", |s| {
            !s.view(bm).has_world_body()
        });
    a_bm.assert_body(bm, false, true);
    assert_eq!(a_bm.srv.view(bm).controllable_by, Some(0));
    assert_eq!(a_bm.srv.view(bm).vision_radius, Some(Fixed::ZERO));
    for ab in [Ab::HURL_BOULDER, Ab::DISPEL_MAGIC, Ab::CINDER_DASH] {
        assert!(
            a_bm.srv
                .find_unit(bm, |u| u.has_world_body()
                    && u.abilities.iter().any(|s| s.id == ab))
                .is_some(),
            "missing brewling with {ab:?}"
        );
    }
    a_bm.srv.advance(secs(23.5));
    a_bm.assert_body(bm, false, true);
    a_bm.srv.wait_until(secs(1.5), "Primal Split ends", |s| {
        s.view(bm).has_world_body()
    });
    assert_eq!(a_bm.srv.view(bm).id, orig_bm);
    a_bm.srv.assert_all_replay_parity_since(a_bm.mark);

    // 8) Lone Druid Stored Spirit (Scepter on Bear -> fatal Bane Brain Sap -> hp=1, vision=0, deaths=0 -> Summon Druid).
    let mut a_ld = HiddenArena::with_opponent(HeroId::LONE_DRUID, None, HeroId::BANE, false, None);
    let (ld, bane) = (a_ld.seats[0], a_ld.foe);
    a_ld.srv.hero(ld).cast(Ab::SPIRIT_BEAR);
    a_ld.srv.wait_until(secs(2.0), "Spirit Bear spawns", |s| {
        s.find_unit(ld, |u| u.kind == UnitKind::CreepHero).is_some()
    });
    let bear = a_ld
        .srv
        .find_unit(ld, |u| u.kind == UnitKind::CreepHero)
        .unwrap();
    let scep = item_id("item_ultimate_scepter");
    a_ld.srv.hero(ld).item(scep);
    let scep_slot = item_slot(&a_ld.srv, ld, scep);
    let bear_id = a_ld.srv.unit_view(bear).id;
    a_ld.srv.hero(ld).order(Order::Put {
        slot: scep_slot,
        target: Target::Unit(bear_id),
    });
    a_ld.srv.hero(bane).level(30).max_abilities().refresh();
    a_ld.srv.advance(secs(6.2));
    a_ld.srv.hero(ld).set_pools(1, 1);
    a_ld.srv.hero(bane).cast_on(Ab::BRAIN_SAP, ld);
    a_ld.srv
        .wait_for_effect(ld, Ef::LONE_DRUID_STORED_SPIRIT, secs(2.0));
    a_ld.assert_body(ld, false, true);
    assert_eq!(a_ld.srv.view(ld).hp, 1);
    assert_eq!(a_ld.srv.view(ld).vision_radius, Some(Fixed::ZERO));
    assert_eq!(a_ld.srv.player(ld).deaths, 0);
    a_ld.srv.advance(ms(500));
    a_ld.srv.unit(bear).cast(Ab::SPIRIT_BEAR_SUMMON_DRUID);
    a_ld.srv
        .wait_for_effect_end(ld, Ef::LONE_DRUID_STORED_SPIRIT, secs(3.0));
    a_ld.assert_body(ld, true, false);
    assert_eq!(a_ld.srv.view(ld).hp, a_ld.srv.view(ld).max_hp);
    a_ld.srv.assert_all_replay_parity_since(a_ld.mark);

    // 9) Wraith King Bone Guard skeleton reincarnation hidden 3s from Dire, kept for Radiant + replay.
    let mut a_wk = HiddenArena::new(HeroId::WRAITH_KING, None);
    let (wk, foe_wk) = (a_wk.seats[0], a_wk.foe);
    a_wk.srv
        .create_creeps(wk, true, MID + Vec2::from_ints(180, 0));
    let dire_creeps = a_wk.srv.find_units(wk, |u| {
        u.kind == UnitKind::CreepMelee && u.team == Team::Dire
    });
    for c in dire_creeps.into_iter().take(2) {
        a_wk.srv.hero(wk).destroy(c);
    }
    a_wk.srv.hero(wk).cast(Ab::BONE_GUARD);
    a_wk.srv
        .wait_until(secs(2.0), "Bone Guard skeleton spawns", |s| {
            s.find_unit(wk, |u| {
                u.kind == UnitKind::Summon && u.team == Team::Radiant
            })
            .is_some()
        });
    let skel = a_wk
        .srv
        .find_unit(wk, |u| {
            u.kind == UnitKind::Summon && u.team == Team::Radiant
        })
        .unwrap();
    let skel_foe = a_wk
        .srv
        .find_unit(foe_wk, |u| {
            u.kind == UnitKind::Summon && u.team == Team::Radiant
        })
        .unwrap();
    a_wk.srv
        .hero(foe_wk)
        .damage_on(skel_foe, 1000, DamageKind::Pure);
    a_wk.srv
        .wait_until(secs(1.0), "skeleton enters reincarnation", |s| {
            !s.unit_view(skel).has_world_body()
        });
    assert_ne!(
        a_wk.srv.unit_view(skel).statuses.bits & StatusFlags::OUT_OF_GAME,
        0
    );
    assert!(a_wk.srv.try_unit_view(skel_foe).is_none());
    a_wk.srv.advance(secs(2.7));
    assert!(!a_wk.srv.unit_view(skel).has_world_body());
    a_wk.srv
        .wait_until(secs(1.0), "skeleton reincarnates", |s| {
            s.unit_view(skel).has_world_body()
        });
    assert_eq!(a_wk.srv.unit_view(skel).hp, a_wk.srv.unit_view(skel).max_hp);
    a_wk.srv.assert_all_replay_parity_since(a_wk.mark);

    // 10) Neutral Tier 5 Fallen Sky hides caster for 1s (30t MANTA_PHASE) & lands at aim.
    let fallen_sky = item_id("item_fallen_sky");
    let fs_tier = neutral_tier_of(fallen_sky).expect("Fallen Sky tier");
    let mut a_fs = HiddenArena::with_opponent(HeroId::AXE, None, HeroId::AXE, true, None);
    let axe_fs = a_fs.seats[0];
    a_fs.srv.hero(axe_fs).stop();
    a_fs.srv.hero(a_fs.foe).stop();
    a_fs.srv
        .hero(axe_fs)
        .equip_neutral(fs_tier, fallen_sky, None, false);
    let fs_aim = a_fs.srv.view(axe_fs).pos + Vec2::from_ints(0, 250);
    a_fs.srv.hero(axe_fs).order(Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: Target::Pos(fs_aim),
    });
    a_fs.srv.wait_for_effect(axe_fs, Ef::MANTA_PHASE, secs(1.0));
    a_fs.srv.hero(axe_fs).stop();
    a_fs.assert_dur(axe_fs, Ef::MANTA_PHASE, 30);
    a_fs.assert_body(axe_fs, false, true);
    a_fs.srv
        .wait_for_effect_end(axe_fs, Ef::MANTA_PHASE, secs(2.0));
    a_fs.assert_body(axe_fs, true, false);
    assert_eq!(a_fs.srv.view(axe_fs).pos, fs_aim);

    // 11) Ringmaster Funhouse Mirror (6t MANTA_PHASE) via natural souvenir grants on nearby enemy deaths.
    let mut a_fm = HiddenArena::with_opponent(HeroId::RINGMASTER, None, HeroId::AXE, false, None);
    let (rm_f, foe_f) = (a_fm.seats[0], a_fm.foe);
    let start_rm = a_fm.srv.view(rm_f).pos;
    let start_foe = a_fm.srv.view(foe_f).pos;
    let mut tested_mirror = false;
    for _ in 0..16 {
        a_fm.srv.hero(foe_f).suicide();
        a_fm.srv.advance(ms(50));
        let souvenir = a_fm
            .srv
            .view(rm_f)
            .abilities
            .iter()
            .map(|s| s.id)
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
        a_fm.srv.hero(foe_f).respawn();
        a_fm.srv.hero(foe_f).at(start_foe);
        a_fm.srv.hero(rm_f).refresh();
        if souvenir == Ab::FUNHOUSE_MIRROR {
            a_fm.assert_body(rm_f, true, false);
            a_fm.srv.hero(rm_f).cast(Ab::FUNHOUSE_MIRROR);
            a_fm.srv.wait_for_effect(rm_f, Ef::MANTA_PHASE, secs(1.0));
            a_fm.assert_dur(rm_f, Ef::MANTA_PHASE, 6);
            a_fm.assert_body(rm_f, false, true);
            a_fm.srv
                .wait_for_effect_end(rm_f, Ef::MANTA_PHASE, secs(1.0));
            assert!(a_fm.srv.view(rm_f).has_world_body());
            tested_mirror = true;
            break;
        }
        if souvenir == Ab::STRONGMAN_TONIC {
            a_fm.srv.hero(rm_f).cast_on(souvenir, rm_f);
        } else {
            a_fm.srv.hero(rm_f).cast(souvenir);
        }
        a_fm.srv.advance(ms(700));
        a_fm.srv.hero(rm_f).at(start_rm);
    }
    assert!(
        tested_mirror,
        "souvenir sequence never granted Funhouse Mirror"
    );
}

// =========================================================================
// 5. Item Procs (offensive, Battle Fury cleave, reactive, fog redaction & replay)
// =========================================================================

fn item_procs_for(
    srv: &TestServer,
    seat: SeatHandle,
    item: ItemId,
) -> Vec<(Option<EntityId>, Option<EntityId>)> {
    srv.events_for(seat)
        .raw()
        .iter()
        .map(|ev| &ev.kind)
        .filter_map(|e| match *e {
            EventKind::ItemProc {
                item: i,
                carrier,
                target,
            } if i == item => Some((carrier, target)),
            _ => None,
        })
        .collect()
}

#[test]
fn item_procs_offensive_cleave_reactive_fog_redaction_and_replay_parity() {
    let diffusal = item_id("item_diffusal_blade");
    let daedalus = item_id("item_greater_crit");
    let maelstrom = item_id("item_maelstrom");
    let basher = item_id("item_basher");
    let mkb = item_id("item_monkey_king_bar");
    let echo = item_id("item_echo_sabre");
    let heart = item_id("item_heart");
    let bfury = item_id("item_bfury");
    let linkens = item_id("item_sphere");
    let lotus = item_id("item_lotus_orb");
    let aeon = item_id("item_aeon_disk");
    let raindrops = item_id("item_infused_raindrop");
    let phylactery = item_id("item_phylactery");

    // 1) Offensive procs (Diffusal, Daedalus, Maelstrom, Basher, MKB, Echo Sabre) + replay parity.
    let mid8 = Vec2::from_ints(8000, 8000);
    let (mut s1, [axe, pudge]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .immortal_heroes(true)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(mid8)
                .level(25)
                .item(diffusal)
                .item(daedalus)
                .item(maelstrom)
                .item(basher)
                .item(mkb)
                .item(echo),
            SeatSpec::dire(HeroId::PUDGE)
                .at(mid8 + Vec2::from_ints(120, 0))
                .level(25)
                .item(heart)
                .item(heart),
        ])
        .build();
    let mark1 = s1.checkpoint();
    s1.hero(axe).attack(pudge);
    for _ in 0..10 {
        s1.advance(secs(1.0));
        s1.hero(pudge).refresh_hero(true, true);
    }
    let rad_axe = s1.view(axe).id;
    let rad_pudge = s1.entity_of(axe, pudge).unwrap();
    let dire_axe = s1.entity_of(pudge, axe).unwrap();
    let dire_pudge = s1.view(pudge).id;
    for item in [diffusal, daedalus, maelstrom, basher, mkb, echo] {
        let r = item_procs_for(&s1, axe, item);
        let d = item_procs_for(&s1, pudge, item);
        assert!(!r.is_empty(), "expected ItemProc for {item:?}");
        assert!(
            r.iter()
                .all(|&(c, t)| c == Some(rad_axe) && t == Some(rad_pudge))
        );
        assert_eq!(d.len(), r.len());
        assert!(
            d.iter()
                .all(|&(c, t)| c == Some(dire_axe) && t == Some(dire_pudge))
        );
    }
    s1.assert_all_replay_parity_since(mark1);

    // 2) Battle Fury cleave emits ItemProc ONLY when secondary target sits in cleave cone.
    let (mut s2, [axe2, pudge2]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .immortal_heroes(true)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(mid8)
                .level(11)
                .item(bfury),
            SeatSpec::dire(HeroId::PUDGE)
                .at(mid8 + Vec2::from_ints(120, 0))
                .level(11),
        ])
        .build();
    let mark2 = s2.checkpoint();
    s2.hero(axe2).attack(pudge2);
    s2.advance(secs(1.2));
    assert!(
        item_procs_for(&s2, axe2, bfury).is_empty(),
        "isolated attack must not cleave"
    );
    s2.create_creeps(axe2, true, mid8 + Vec2::from_ints(240, 0));
    s2.wait_until(secs(2.5), "Battle Fury cleave proc fires", |s| {
        !item_procs_for(s, axe2, bfury).is_empty()
    });
    assert_eq!(
        item_procs_for(&s2, axe2, bfury)[0],
        (
            Some(s2.view(axe2).id),
            Some(s2.entity_of(axe2, pudge2).unwrap())
        )
    );
    assert_eq!(
        item_procs_for(&s2, pudge2, bfury).len(),
        item_procs_for(&s2, axe2, bfury).len()
    );
    s2.assert_all_replay_parity_since(mark2);

    // 3) Reactive procs: Linken's Sphere, Lotus Orb, Infused Raindrops, Aeon Disk + replay parity.
    let (mut s3, [lion, axe3]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(mid8)
                .level(18)
                .learn(Ab::HEX, 1)
                .learn(Ab::FINGER_OF_DEATH, 1)
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(mid8 + Vec2::from_ints(350, 0))
                .level(18)
                .item(linkens)
                .item(lotus)
                .refresh(),
        ])
        .build();
    let mark3 = s3.checkpoint();
    s3.hero(axe3).use_item_on(lotus, axe3);
    s3.hero(lion).cast_on(Ab::HEX, axe3);
    s3.advance(ms(200));
    s3.hero(axe3).at(mid8 + Vec2::from_ints(1800, 0));
    s3.advance(secs(7.0));
    s3.hero(axe3).at(mid8 + Vec2::from_ints(350, 0));
    let link_slot = item_slot(&s3, axe3, linkens);
    let drop_at = s3.view(axe3).pos + Vec2::from_ints(100, 0);
    s3.hero(axe3).order(Order::Put {
        slot: link_slot,
        target: Target::Pos(drop_at),
    });
    s3.hero(axe3).item(raindrops).item(aeon);
    s3.hero(lion).refresh();
    s3.hero(axe3).set_pools(75, 100);
    s3.hero(lion).cast_on(Ab::FINGER_OF_DEATH, axe3);
    s3.advance(secs(1.2));
    let rad_lion = s3.view(lion).id;
    let rad_axe3 = s3.entity_of(lion, axe3).unwrap();
    for (item, has_target) in [
        (linkens, false),
        (lotus, true),
        (raindrops, true),
        (aeon, false),
    ] {
        let r = item_procs_for(&s3, lion, item);
        let d = item_procs_for(&s3, axe3, item);
        assert!(!r.is_empty(), "expected reactive proc {item:?}");
        assert_eq!(r[0].0, Some(rad_axe3));
        assert_eq!(r[0].1, has_target.then_some(rad_lion));
        assert_eq!(d.len(), r.len());
    }
    s3.assert_all_replay_parity_since(mark3);

    // 4) Fog redaction: carrier in fog (Sniper Assassinate + Phylactery) redacts carrier to None;
    //    completely fogged Diffusal proc on neutral creep emits nothing to Dire live & replay.
    let axe_pos = MID;
    let sniper_pos = MID - Vec2::from_ints(2200, 0);
    let (mut s4, [sniper, axe4]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(axe_pos + Vec2::from_ints(150, 0))
                .level(18)
                .learn(Ab::ASSASSINATE, 1)
                .item(ItemId::OBSERVER_WARD)
                .item(phylactery),
            SeatSpec::dire(HeroId::AXE).at(axe_pos).level(18),
        ])
        .build();
    let mark4 = s4.checkpoint();
    s4.hero(sniper)
        .use_item_on(ItemId::OBSERVER_WARD, axe_pos + Vec2::from_ints(0, 150))
        .until_cast();
    s4.hero(sniper).at(sniper_pos);
    s4.advance(ms(200));
    assert!(
        s4.view_of(axe4).seat_hero(sniper).is_none(),
        "Sniper in fog"
    );
    s4.hero(sniper).cast_on(Ab::ASSASSINATE, axe4);
    s4.wait_until(secs(3.5), "Phylactery proc fires", |s| {
        !item_procs_for(s, sniper, phylactery).is_empty()
    });
    let rad_ph = item_procs_for(&s4, sniper, phylactery);
    let dire_ph = item_procs_for(&s4, axe4, phylactery);
    assert_eq!(
        rad_ph[0],
        (
            Some(s4.view(sniper).id),
            Some(s4.entity_of(sniper, axe4).unwrap())
        )
    );
    assert_eq!(dire_ph.len(), rad_ph.len());
    assert_eq!(dire_ph[0], (None, Some(s4.view(axe4).id)));

    // Completely fogged Diffusal proc on a neutral creep in Radiant jungle.
    let (_satyr_spec, satyr_pos) = s4.spawn_camp_neutral(sniper, NeutralKind::SatyrSoulstealer);
    s4.hero(sniper)
        .item(diffusal)
        .at(satyr_pos + Vec2::from_ints(150, 0));
    let satyr = s4
        .find_unit(sniper, |u| {
            u.team == Team::Neutral && u.pos.within(satyr_pos, Fixed::from_int(300))
        })
        .expect("visible neutral satyr");
    s4.hero(sniper).attack(satyr);
    s4.wait_until(secs(3.0), "fogged Diffusal proc fires", |s| {
        !item_procs_for(s, sniper, diffusal).is_empty()
    });
    assert!(
        item_procs_for(&s4, axe4, diffusal).is_empty(),
        "fogged Diffusal leaked"
    );
    s4.assert_all_replay_parity_since(mark4);
}

// =========================================================================
// 6. Legality Parity (5v5 batch, Battle Trance, Infest, Astral Spirit / Swallow,
//    Duel + Berserker's Call Overwhelming Odds, Ball Lightning recast)
// =========================================================================

#[test]
fn legality_parity_5v5_trance_infest_spirit_swallow_duel_taunt_and_ball_lightning() {
    // 1) 5v5 live batch legality parity across all 10 seats.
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
            let side = if i < 5 { -200 } else { 200 };
            SeatSpec::new(t, h)
                .at(mid5 + Vec2::from_ints(side, (i as i32 % 5) * 80))
                .level(13)
                .max_abilities()
                .gold(10_000)
        })
        .collect();
    let (mut s5, seats5) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats_vec(specs)
        .build();
    for _ in 0..8 {
        s5.advance(ms(100));
        for (i, &seat) in seats5.iter().enumerate() {
            let foe = s5.entity_of(seat, seats5[if i < 5 { 5 } else { 0 }]);
            let mut orders = vec![
                Order::Move {
                    target: Target::Pos(mid5),
                },
                Order::MoveDirection { toward: mid5 },
                Order::Attack {
                    target: Target::Pos(mid5),
                },
                Order::Cast {
                    slot: AbilitySlot(0),
                    target: Target::None,
                },
                Order::Use {
                    slot: ItemSlot(0),
                    target: Target::None,
                },
                Order::Put {
                    slot: ItemSlot(0),
                    target: Target::Pos(mid5),
                },
                Order::Buy {
                    item: ItemId::TANGO,
                },
            ];
            if let Some(id) = foe {
                orders.push(Order::Attack {
                    target: Target::Unit(id),
                });
                orders.push(Order::Cast {
                    slot: AbilitySlot(0),
                    target: Target::Unit(id),
                });
            }
            for order in orders {
                let _ = s5.assert_order_parity(seat, None, order);
            }
        }
    }

    // 2) Troll Battle Trance -> Move / MoveDirection Disabled.
    let (mut s_bt, [troll, _]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD)
                .at(MID)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(MID + Vec2::from_ints(110, 0)),
        ])
        .build();
    s_bt.hero(troll).cast(Ab::BATTLE_TRANCE);
    s_bt.advance(ms(100));
    assert_eq!(
        s_bt.assert_order_parity(
            troll,
            None,
            Order::Move {
                target: Target::Pos(MID)
            }
        ),
        Verdict::Illegal(RejectReason::Disabled)
    );
    assert_eq!(
        s_bt.assert_order_parity(troll, None, Order::MoveDirection { toward: MID }),
        Verdict::Illegal(RejectReason::Disabled)
    );

    // 3) Lifestealer Infest -> Move & Rage Disabled, Consume Legal.
    let (mut s_inf, [tr_i, ls_i, _]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD).at(MID).level(18),
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(MID + Vec2::from_ints(110, 0))
                .facing(MID)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(MID + Vec2::from_ints(220, 0)),
        ])
        .build();
    s_inf.hero(ls_i).cast_on(Ab::INFEST, tr_i);
    s_inf.wait_until(secs(2.0), "Infest enters host", |s| {
        !s.view(ls_i).has_world_body()
    });
    assert_eq!(
        s_inf.assert_order_parity(
            ls_i,
            None,
            Order::Move {
                target: Target::Pos(MID)
            }
        ),
        Verdict::Illegal(RejectReason::Disabled)
    );
    let rage = ability_slot(&s_inf, ls_i, Ab::RAGE);
    assert_eq!(
        s_inf.assert_order_parity(
            ls_i,
            None,
            Order::Cast {
                slot: rage,
                target: Target::None
            }
        ),
        Verdict::Illegal(RejectReason::Disabled)
    );
    let consume = ability_slot(&s_inf, ls_i, Ab::CONSUME);
    assert_eq!(
        s_inf.assert_order_parity(
            ls_i,
            None,
            Order::Cast {
                slot: consume,
                target: Target::None
            }
        ),
        Verdict::Legal
    );

    // 4) Returning Astral Spirit never reports Legal; PUDGE_SWALLOW_HIDE client legality yields Unknown(HiddenState).
    let (mut s_et, [_, et, _]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(MID).level(18),
            SeatSpec::radiant(HeroId::ELDER_TITAN)
                .at(MID + Vec2::from_ints(110, 0))
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(MID + Vec2::from_ints(220, 0)),
        ])
        .build();
    s_et.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, MID + Vec2::from_ints(500, 0));
    s_et.wait_until(secs(2.0), "Astral Spirit spawns", |s| {
        s.find_unit(et, |u| {
            u.owner == Some(SlotId(1)) && u.kind == UnitKind::Summon
        })
        .is_some()
    });
    s_et.hero(et).cast(Ab::RETURN_SPIRIT);
    s_et.advance(ms(67));
    let spirit = s_et
        .find_unit(et, |u| {
            u.owner == Some(SlotId(1)) && u.kind == UnitKind::Summon
        })
        .expect("returning Astral Spirit");
    let v_sp = s_et.assert_order_parity(
        et,
        Some(s_et.unit_view(spirit).id),
        Order::Move {
            target: Target::Pos(MID),
        },
    );
    assert!(
        !v_sp.is_legal(),
        "returning Astral Spirit must not be Legal"
    );
    // Client legality contract for PUDGE_SWALLOW_HIDE (removed from 7.42a Shard, kept as guard).
    let mut swallow_view = s_et.view_of(et).as_view().clone();
    swallow_view.tick += 1;
    let et_uid = s_et.view(et).id;
    let et_u = swallow_view
        .units
        .iter_mut()
        .find(|u| u.id == et_uid)
        .unwrap();
    et_u.effects.push(EffectView {
        id: Ef::PUDGE_SWALLOW_HIDE,
        ticks_left: Some(60),
        ticks_total: Some(90),
        stacks: None,
        caster: None,
        inflictor: Some(Inflictor::Ability(Ab::DISMEMBER)),
        effective_controls: 0,
    });
    let mut swallow_sess = s_et.session(et).clone();
    swallow_sess
        .ingest(ServerMsg::Snapshot { view: swallow_view }, &mut ())
        .expect("swallow view valid");
    let sw_v = swallow_sess.current().expect("current view");
    let sw_p = sw_v.player(SlotId(et.index() as u8)).expect("et player");
    let ctx = OrderContext::new(
        sw_v,
        sw_p,
        map_of(DOTA_ID),
        swallow_sess.statics().metadata().rules,
        bota_core::Catalogue::FULL,
        true,
    );
    assert_eq!(
        ctx.check(
            None,
            Order::Move {
                target: Target::Pos(MID)
            },
            false
        ),
        Verdict::Unknown(UnknownReason::HiddenState)
    );

    // 5) Overwhelming Odds during Duel + overlapping Berserker's Call is legal & executes; plain taunts disable Move.
    let (mut s_lc, [lc, pudge_lc, axe_lc]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(MID)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(MID + Vec2::from_ints(110, 0))
                .level(18),
            SeatSpec::dire(HeroId::AXE)
                .at(MID + Vec2::from_ints(220, 0))
                .level(18)
                .max_abilities(),
        ])
        .build();
    s_lc.hero(lc).cast_on(Ab::DUEL, pudge_lc);
    s_lc.wait_for_effect(lc, Ef::DUEL, secs(2.0));
    s_lc.hero(axe_lc).cast(Ab::BERSERKERS_CALL);
    s_lc.wait_for_effect(lc, Ef::BERSERKERS_CALL, secs(2.0));
    let oo = ability_slot(&s_lc, lc, Ab::OVERWHELMING_ODDS);
    let oo_ord = Order::Cast {
        slot: oo,
        target: Target::None,
    };
    let v_oo = s_lc.assert_order_parity(lc, None, oo_ord);
    assert!(!matches!(v_oo, Verdict::Illegal(_)), "{v_oo:?}");
    s_lc.hero(lc).order(oo_ord);
    s_lc.wait_until(
        secs(1.0),
        "Overwhelming Odds executes during Duel + Call",
        |s| s.view(lc).abilities[usize::from(oo.0)].cooldown_left > 500,
    );

    let (mut s_t, [p_t, a_t, lc_t]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(MID).level(18),
            SeatSpec::dire(HeroId::AXE)
                .at(MID + Vec2::from_ints(110, 0))
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::LEGION_COMMANDER)
                .at(MID + Vec2::from_ints(220, 0))
                .level(18)
                .max_abilities(),
        ])
        .build();
    s_t.hero(a_t).cast(Ab::BERSERKERS_CALL);
    s_t.wait_for_effect(p_t, Ef::BERSERKERS_CALL, secs(2.0));
    assert_eq!(
        s_t.assert_order_parity(
            p_t,
            None,
            Order::Move {
                target: Target::Pos(MID)
            }
        ),
        Verdict::Illegal(RejectReason::Disabled)
    );
    s_t.hero(lc_t).cast_on(Ab::DUEL, p_t);
    s_t.wait_for_effect(lc_t, Ef::DUEL, secs(2.0));
    let oo_d = ability_slot(&s_t, lc_t, Ab::OVERWHELMING_ODDS);
    let _ = s_t.assert_order_parity(
        lc_t,
        None,
        Order::Cast {
            slot: oo_d,
            target: Target::None,
        },
    );

    // 6) Storm Spirit Ball Lightning recast mid-zip is Disabled and matches server.
    let (mut s_ss, [storm, _]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(MID)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(MID + Vec2::from_ints(110, 0)),
        ])
        .build();
    let ball = ability_slot(&s_ss, storm, Ab::BALL_LIGHTNING);
    let recast = Order::Cast {
        slot: ball,
        target: Target::Pos(MID + Vec2::from_ints(-1500, 0)),
    };
    assert_eq!(
        s_ss.assert_order_parity(storm, None, recast),
        Verdict::Legal
    );
    s_ss.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, MID + Vec2::from_ints(2000, 0));
    s_ss.wait_for_effect(storm, Ef::BALL_LIGHTNING, secs(2.0));
    assert_eq!(
        s_ss.assert_order_parity(storm, None, recast),
        Verdict::Illegal(RejectReason::Disabled)
    );
}

#[test]
fn enemy_ability_bar_does_not_leak_hidden_shard_upgrade() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [axe, drow]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::DROW_RANGER, 300);
    s.hero(drow)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(300));
    let sees_glacier = |s: &bota_testkit::TestServer| {
        let did = s.entity_of(axe, drow).unwrap();
        s.view_of(axe)
            .unit(did)
            .unwrap()
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::GLACIER)
    };
    assert!(!sees_glacier(&s));
    s.hero(drow).shard();
    s.advance(ms(100));
    assert!(s.view_of(axe).player(SlotId(1)).unwrap().upgrades.is_none());
    assert!(
        !sees_glacier(&s),
        "enemy ability bar must not leak hidden Aghanim's Shard"
    );
}

/// S09-36: `EventKind::LevelUp` for a visible enemy hero does not leak fogged enemy illusions.
#[test]
fn level_up_does_not_leak_fogged_enemy_illusions() {
    use bota_proto::EffectId;
    use bota_proto::EntityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const FAR_FOG: Vec2 = Vec2::from_ints(2000, 14000);

    let (mut s, [axe, lion]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION).at(FAR_FOG).item("item_manta"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, lion], secs(15.0));

    s.hero(lion).use_item("item_manta").until_cast();
    s.wait_until(secs(1.0), "2 fogged Dire illusions exist", |s| {
        s.view_of(lion)
            .units()
            .filter(|u| u.team == Team::Dire && u.has_effect(EffectId::ILLUSION))
            .count()
            >= 2
    });
    s.hero(lion).at(ARENA_WEST + Vec2::from_ints(200, 0)).hold();
    s.advance(ms(100));
    assert_eq!(
        s.view_of(axe)
            .units()
            .filter(|u| u.team == Team::Dire && u.hero.is_some())
            .count(),
        1
    );

    let mark = s.checkpoint();
    s.hero(lion).experience(500);
    s.advance(ms(100));
    let level_ups: Vec<EntityId> = s
        .events_for(axe)
        .since(mark)
        .raw()
        .iter()
        .filter_map(|ev| match ev.kind {
            EventKind::LevelUp { unit, .. } => Some(unit),
            _ => None,
        })
        .collect();
    assert_eq!(
        level_ups.len(),
        1,
        "Radiant must receive exactly 1 LevelUp for the 1 visible enemy hero: {level_ups:?}"
    );
}

/// S09-37: Expiring/destroying fogged enemy illusions does not rotate visible enemy hero's handle.
#[test]
fn fogged_illusion_expiry_does_not_rotate_visible_hero_handle() {
    use bota_proto::EffectId;
    use bota_proto::EntityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const FAR_FOG: Vec2 = Vec2::from_ints(2000, 14000);

    let (mut s, [axe, lion]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION).at(FAR_FOG).item("item_manta"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, lion], secs(15.0));

    s.hero(lion).use_item("item_manta").until_cast();
    s.wait_until(secs(1.0), "2 fogged Dire illusions exist", |s| {
        s.view_of(lion)
            .units()
            .filter(|u| u.team == Team::Dire && u.has_effect(EffectId::ILLUSION))
            .count()
            >= 2
    });
    s.hero(lion).at(ARENA_WEST + Vec2::from_ints(200, 0)).hold();
    s.advance(ms(100));

    let id_before = s.entity_of(axe, lion).expect("Lion visible to Radiant");
    let fog_ills: Vec<EntityId> = s
        .view_of(lion)
        .units()
        .filter(|u| u.team == Team::Dire && u.has_effect(EffectId::ILLUSION))
        .map(|u| u.id)
        .collect();
    assert_eq!(fog_ills.len(), 2);
    for ill_id in fog_ills {
        let ill = s.unit_handle(lion, ill_id);
        s.hero(lion).destroy(ill);
    }
    s.advance(ms(150));

    let id_after = s
        .entity_of(axe, lion)
        .expect("Lion still visible to Radiant");
    assert_eq!(id_after, id_before);
}

/// S09-38: `AggroView::chasing` does not leak a fogged target's low HP on the escape tick.
#[test]
fn aggro_chasing_does_not_leak_fogged_target_low_hp() {
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let run_escape = |dire_hp_pct: u8| -> (bool, Option<bota_proto::AggroView>) {
        let low_axe = Vec2::from_ints(7906, 10338);
        let low_lion = Vec2::from_ints(7906, 10050);
        let high_fog = Vec2::from_ints(8192, 10624);
        let (mut s, [axe, lion]) = TestServer::builder()
            .arena_defaults()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(low_axe),
                SeatSpec::dire(HeroId::LION).at(low_lion).item("item_blink"),
            ])
            .build();
        s.hero(lion).set_pools(dire_hp_pct, 100);
        s.hero(axe).attack(lion);
        s.advance(ms(100));

        s.hero(lion).face_toward(high_fog);
        s.hero(lion).use_item_on("item_blink", high_fog);
        let lion_visible = s.entity_of(axe, lion).is_some();
        let axe_id = s.view(axe).id;
        let aggro = s
            .view_of(axe)
            .aggro
            .iter()
            .find(|a| a.unit == axe_id)
            .cloned();
        (lion_visible, aggro)
    };

    let (vis_low, aggro_low) = run_escape(20);
    let (vis_high, aggro_high) = run_escape(80);
    assert!(
        !vis_low && !vis_high,
        "Lion must be in fog on the Blink tick"
    );
    assert_eq!(aggro_low, aggro_high);
    assert_ne!(aggro_low.as_ref().map(|a| a.chasing), Some(true));
}

/// S11-18: Live enemy Fog-of-War `UnitView::activity` does not unmask disguising Manta illusions.
#[test]
fn live_enemy_view_activity_does_not_unmask_disguising_illusion() {
    use bota_proto::ActivityFlags;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [axe, lich]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_manta")
                .item("item_phase_boots"),
            SeatSpec::dire(HeroId::LICH).at(Vec2::from_ints(8400, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, lich], secs(15.0));

    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(secs(0.35));
    s.hero(axe).use_item("item_phase_boots").until_cast();
    s.advance(ms(100));

    let dire_axes: Vec<_> = s
        .view_of(lich)
        .units()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::AXE))
        .collect();
    assert_eq!(dire_axes.len(), 3);
    assert!(
        dire_axes
            .windows(2)
            .all(|pair| pair[0].move_speed == pair[1].move_speed)
    );
    let rates: Vec<(u32, ActivityFlags)> = dire_axes
        .iter()
        .map(|u| (u.activity.rate_bp, u.activity.modifiers))
        .collect();
    assert!(
        rates.windows(2).all(|pair| pair[0] == pair[1]),
        "UnitView::activity must not diverge between real hero and disguising illusions: {rates:?}"
    );
}
