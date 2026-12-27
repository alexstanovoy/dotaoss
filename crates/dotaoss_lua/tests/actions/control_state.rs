use crate::support;
use dotaoss_lua::{Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{HeroId, SlotId, Team};

fn seen_unit(session: &dotaoss_bot_sdk::BotSession, slot: usize) -> dotaoss_proto::EntityId {
    session
        .current()
        .unwrap()
        .player(SlotId::new(slot as u8).expect("slot"))
        .unwrap()
        .unit
        .unwrap()
}

#[test]
fn control_queries_read_the_visible_rule_facts() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId::of::<0>(),ScriptKind::Takeover,"controls",b"function Think() local bot=GetBot(); assert(not bot:IsSilenced()); assert(not bot:IsRooted()); assert(not bot:IsDisarmed()) end").unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
}
fn step(
    local: &mut dotaoss_world::local::LocalMatch,
    sessions: &mut [dotaoss_bot_sdk::BotSession],
    commands: &[Vec<dotaoss_proto::OutgoingOrder>; 2],
) -> Vec<Vec<dotaoss_proto::ServerMsg>> {
    let streams = local.step(&[&commands[0], &commands[1]]).unwrap();
    for (session, stream) in sessions.iter_mut().zip(&streams) {
        support::fold(session, stream.clone());
    }
    streams
}
#[test]
fn bounded_control_cheats_project_all_three_states_and_expire_through_real_orders() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Cheat, ControlKind, Target};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    for (control, bit) in [
        (ControlKind::Silence, 13),
        (ControlKind::Root, 14),
        (ControlKind::Disarm, 15),
    ] {
        let order = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::cheat(Cheat::Control {
                target: Target::None,
                control,
                ticks: dotaoss_proto::ModifierTicks::of::<3>(),
            }),
        );
        let streams = step(&mut local, &mut sessions, &[vec![order], vec![]]);
        assert!(
            !streams[0]
                .iter()
                .any(|message| matches!(message, dotaoss_proto::ServerMsg::OrderRejected { .. })),
            "control order accepted"
        );
        assert_ne!(
            sessions[0].own_hero().unwrap().statuses.bits & (1 << bit),
            0
        );
        for _ in 0..3 {
            step(&mut local, &mut sessions, &[vec![], vec![]]);
        }
        assert_eq!(
            sessions[0].own_hero().unwrap().statuses.bits & (1 << bit),
            0
        );
    }
}
#[test]
fn control_cheats_reject_zero_or_unbounded_ticks_and_rated_matches() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Cheat, ControlKind, ModifierTicks, RejectReason, Target};
    for bad_ticks in [0u32, dotaoss_proto::MAX_MODIFIER_TICKS + 1] {
        assert_eq!(ModifierTicks::new(bad_ticks), None);
        let raw = dotaoss_proto::encode_frame_to_vec(&(
            31u8,
            Target::None,
            ControlKind::Silence,
            dotaoss_proto::Ticks::new(bad_ticks),
        ))
        .expect("encode bad control ticks");
        assert_eq!(
            dotaoss_proto::decode_payload::<Cheat>(&raw[dotaoss_proto::LEN_PREFIX..]),
            Err(dotaoss_proto::CodecError::Malformed)
        );
    }
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let order = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::cheat(Cheat::Control {
            target: Target::None,
            control: ControlKind::Silence,
            ticks: ModifierTicks::of::<3>(),
        }),
    );
    let streams = step(&mut local, &mut sessions, &[vec![order], vec![]]);
    assert!(
        streams[0].iter().any(|message| matches!(
            message,
            dotaoss_proto::ServerMsg::OrderRejected {
                reason: RejectReason::NoCheats,
                ..
            }
        )),
        "{streams:?}"
    );
    assert_eq!(
        sessions[0].own_hero().unwrap().statuses.bits & dotaoss_proto::StatusFlags::SILENCED,
        0
    );
}
#[test]
fn a_real_basic_dispel_clears_the_projected_silence_state() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Cheat, ControlKind, ItemSlot, Order, Target};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let item = dotaoss_core::item_by_key("item_guardian_greaves").unwrap();
    let commands = [
        Cheat::Item { item },
        Cheat::Control {
            target: Target::None,
            control: ControlKind::Silence,
            ticks: dotaoss_proto::ModifierTicks::of::<300>(),
        },
    ]
    .into_iter()
    .map(|cheat| crate::support::issue(&mut sessions[0], IssuedOrder::cheat(cheat)))
    .collect();
    step(&mut local, &mut sessions, &[commands, vec![]]);
    assert!(dotaoss_client_sdk::unit_state::is_silenced(
        sessions[0].own_hero().unwrap()
    ));
    let use_item = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::None,
        }),
    );
    let streams = step(&mut local, &mut sessions, &[vec![use_item], vec![]]);
    assert!(
        !streams[0]
            .iter()
            .any(|message| matches!(message, dotaoss_proto::ServerMsg::OrderRejected { .. })),
        "dispel item accepted"
    );
    assert!(!dotaoss_client_sdk::unit_state::is_silenced(
        sessions[0].own_hero().unwrap()
    ));
}
fn fog_reader(side: Team, slot: SlotId) -> LuaTeam {
    let mut lua = crate::support::default_team(side, slot, HeroId::SHADOW_FIEND);
    lua.add_script(slot,ScriptKind::Takeover,"fogged_controls",b"local enemy function Think() if not enemy then enemy=GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]; assert(enemy) else assert(not enemy:IsSilenced()); assert(not enemy:IsRooted()); assert(not enemy:IsDisarmed()); assert(enemy:GetModifierStackCount(0)==-1); assert(enemy:GetCurrentActionType()==BOT_ACTION_TYPE_NONE); assert(enemy:NumQueuedActions()==-1); GetBot():Action_MoveToLocation(Vector(5,6,0)) end end").unwrap();
    lua
}
#[test]
fn hidden_control_changes_never_change_the_other_seats_script_results() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Cheat, ControlKind, Fixed, Target, Vec2};
    for observer in 0..2 {
        let enemy = 1 - observer;
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        let at = dotaoss_core::move_towards(
            sessions[enemy].map().fountains[enemy],
            Vec2::from_ints(9216, 9216),
            Fixed::from_int(2000),
        );
        let mut commands = [vec![], vec![]];
        for index in 0..2 {
            commands[index].push(crate::support::issue(
                &mut sessions[index],
                IssuedOrder::cheat(Cheat::Teleport { at }),
            ));
        }
        step(&mut local, &mut sessions, &commands);
        let enemy_id = seen_unit(&sessions[observer], enemy);
        let mut a = local.clone();
        let mut b = local;
        let mut sa = sessions.clone();
        let mut sb = sessions;
        let mut la = fog_reader(
            sa[observer].team(),
            SlotId::new(observer as u8).expect("slot"),
        );
        let mut lb = fog_reader(
            sb[observer].team(),
            SlotId::new(observer as u8).expect("slot"),
        );
        assert!(la.think(&sa[observer]).unwrap().failures.is_empty());
        assert!(lb.think(&sb[observer]).unwrap().failures.is_empty());
        let mut ca = [vec![], vec![]];
        let mut cb = [vec![], vec![]];
        for (session, commands) in [
            (&mut sa[observer], &mut ca[observer]),
            (&mut sb[observer], &mut cb[observer]),
        ] {
            // The hero start is walkable. The raised fountain itself can reject a teleport.
            let at = dotaoss_core::hero_start_pos(session.map(), session.team());
            commands.push(crate::support::issue(
                session,
                IssuedOrder::cheat(Cheat::Teleport { at }),
            ));
        }
        step(&mut a, &mut sa, &ca);
        step(&mut b, &mut sb, &cb);
        assert!(sa[observer].current().unwrap().unit(enemy_id).is_none());
        assert!(sb[observer].current().unwrap().unit(enemy_id).is_none());
        let mut hidden = [vec![], vec![]];
        for control in [ControlKind::Silence, ControlKind::Root, ControlKind::Disarm] {
            hidden[enemy].push(crate::support::issue(
                &mut sb[enemy],
                IssuedOrder::cheat(Cheat::Control {
                    target: Target::None,
                    control,
                    ticks: dotaoss_proto::ModifierTicks::of::<300>(),
                }),
            ));
        }
        step(&mut a, &mut sa, &[vec![], vec![]]);
        step(&mut b, &mut sb, &hidden);
        assert!(dotaoss_client_sdk::unit_state::is_silenced(
            sb[enemy].own_hero().unwrap()
        ));
        assert!(!dotaoss_client_sdk::unit_state::is_silenced(
            sa[enemy].own_hero().unwrap()
        ));
        let aa = la.think(&sa[observer]).unwrap();
        let bb = lb.think(&sb[observer]).unwrap();
        support::assert_ran_clean(&aa);
        support::assert_ran_clean(&bb);
        assert_eq!(aa.bots[0].orders, bb.bots[0].orders);
    }
}

#[test]
fn ethereal_item_use_sets_the_cannot_attack_fact_for_every_client() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Cheat, ItemId, ItemSlot, Order, StatusFlags, Target};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let give = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::cheat(Cheat::Item {
            item: ItemId::GHOST_SCEPTER,
        }),
    );
    step(&mut local, &mut sessions, &[vec![give], vec![]]);
    let cast = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::None,
        }),
    );
    step(&mut local, &mut sessions, &[vec![cast], vec![]]);
    let received = sessions[0].own_hero().unwrap();
    assert_ne!(received.statuses.bits & StatusFlags::ETHEREAL, 0);
    assert_ne!(received.statuses.bits & StatusFlags::DISARMED, 0);
    assert!(dotaoss_client_sdk::unit_state::is_disarmed(received));
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "ethereal_state",
        b"function Think() assert(GetBot():IsDisarmed()) end",
    )
    .unwrap();
    assert!(lua.think(&sessions[0]).unwrap().failures.is_empty());
}
