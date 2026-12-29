use crate::support;
use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{GcStress, LuaTeam, ScriptKind};
use dotaoss_proto::{AbilityId, AbilitySlot, Cheat, HeroId, Order, SlotId, Target, Team, Vec2};

use crate::support::step_accepted as step;

fn seen_unit(session: &BotSession, slot: usize) -> dotaoss_proto::EntityId {
    session
        .current()
        .expect("view")
        .player(SlotId::new(slot as u8).expect("slot"))
        .expect("player")
        .unit
        .expect("visible unit")
}

fn reader(side: Team, slot: SlotId, caster: usize) -> LuaTeam {
    let mut lua = crate::support::default_team(side, slot, HeroId::SHADOW_FIEND);
    lua.set_gc_stress(GcStress::Full);
    let key = dotaoss_core::ability_def(AbilityId::RAZE_NEAR)
        .expect("raze")
        .key;
    let source = r#"
        local phase,caster,active=0,nil,nil
        function Think()
            phase=phase+1
            local bot=GetBot()
            assert(not pcall(bot.GetCurrentActiveAbility,{}))
            if phase==1 then
                for _,u in ipairs(GetUnitList(UNIT_LIST_ALL)) do
                    if u:IsHero() and u:GetPlayerID()==__CASTER__ then caster=u end
                end
                assert(caster and caster:GetCurrentActiveAbility()==nil)
            elseif phase==2 then
                active=caster:GetCurrentActiveAbility()
                assert(active and active:GetName()=='__KEY__')
                assert(active==caster:GetAbilityByName('__KEY__'))
                if caster==bot then
                    assert(not pcall(bot.GetCurrentActiveAbility,active))
                end
            elseif phase==3 then
                if caster==bot then assert(caster:GetCurrentActiveAbility()==nil)
                else assert(caster:GetCurrentActiveAbility()==nil) end
            else
                if caster==bot then assert(caster:GetCurrentActiveAbility()==nil)
                else
                    assert(not caster:IsNull(), 'public roster identity survives body-track expiry')
                    assert(caster:GetCurrentActiveAbility()==nil)
                end
            end
            if phase>=3 then
                local p=bot:GetLocation()
                bot:Action_MoveToLocation(Vector(p.x+phase,p.y,0))
            end
        end
    "#
    .replace("__CASTER__", if caster == 0 { "0" } else { "5" })
    .replace("__KEY__", key);
    lua.add_script(
        slot,
        ScriptKind::Takeover,
        "active_ability_queries",
        source.as_bytes(),
    )
    .expect("script");
    lua
}
fn think(
    readers: &mut [LuaTeam],
    sessions: &[BotSession],
    expect_move: bool,
) -> Vec<Vec<IssuedOrder>> {
    readers
        .iter_mut()
        .zip(sessions)
        .map(|(lua, session)| {
            let turn = lua.think(session).expect("think");
            support::assert_ran_clean(&turn);
            assert_eq!(turn.bots[0].orders.len(), usize::from(expect_move));
            turn.bots[0].orders.clone()
        })
        .collect()
}

#[test]
fn current_active_ability_follows_real_casts_and_returns_nil_when_the_enemy_leaves_sight() {
    for caster in [0, 1] {
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        support::apply_cheats(
            &mut local,
            &mut sessions,
            0,
            &[Cheat::AllVision { on: true }],
        );
        let learn = crate::support::issue(
            &mut sessions[caster],
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot::of::<0>(),
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[caster].push(learn);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        assert_eq!(
            sessions[caster].own_hero().expect("hero").abilities[0].id,
            AbilityId::RAZE_NEAR
        );
        assert_eq!(
            sessions[caster].own_hero().expect("hero").abilities[0].level,
            Some(1)
        );
        let mut readers = [
            reader(Team::Radiant, SlotId::of::<0>(), caster),
            reader(Team::Dire, SlotId::of::<1>(), caster),
        ];
        think(&mut readers, &sessions, false);
        let cast = crate::support::issue(
            &mut sessions[caster],
            IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: Target::None,
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[caster].push(cast);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        assert_eq!(
            sessions[caster]
                .own_hero()
                .expect("casting hero")
                .action
                .expect("windup")
                .inflictor,
            Some(dotaoss_proto::Inflictor::Ability(AbilityId::RAZE_NEAR))
        );
        think(&mut readers, &sessions, false);
        let id = seen_unit(&sessions[1 - caster], caster);
        let fog_off = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::cheat(Cheat::AllVision { on: false }),
        );
        let stop = crate::support::issue(
            &mut sessions[caster],
            IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::None,
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[0].push(fog_off);
        commands[caster].push(stop);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        assert!(
            !sessions[caster]
                .own_hero()
                .expect("hero")
                .action
                .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::CastPoint)
        );
        assert!(
            !sessions[1 - caster]
                .current()
                .expect("view")
                .units
                .iter()
                .any(|unit| unit.id == id)
        );
        assert_eq!(
            sessions[1 - caster]
                .known(id)
                .expect("remembered body")
                .0
                .action
                .and_then(|action| action.inflictor),
            Some(dotaoss_proto::Inflictor::Ability(AbilityId::RAZE_NEAR))
        );
        let orders = think(&mut readers, &sessions, true);
        for (index, batch) in orders.iter().enumerate() {
            let p = sessions[index].own_hero().expect("hero").pos;
            assert_eq!(
                batch,
                &[IssuedOrder::hero(Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(Vec2 {
                        x: p.x + dotaoss_proto::Fixed::from_int(3),
                        y: p.y
                    })
                })]
            );
        }
        let outgoing: Vec<Vec<_>> = orders
            .iter()
            .zip(&mut sessions)
            .map(|(batch, session)| {
                batch
                    .iter()
                    .map(|order| crate::support::issue(session, order.clone()))
                    .collect()
            })
            .collect();
        step(&mut local, &mut sessions, &[&outgoing[0], &outgoing[1]]);
        for _ in 0..481 {
            step(&mut local, &mut sessions, &[&[], &[]]);
        }
        assert!(
            !sessions[1 - caster]
                .entities()
                .iter()
                .any(|track| track.id == id)
        );
        let orders = think(&mut readers, &sessions, true);
        for (index, batch) in orders.iter().enumerate() {
            let p = sessions[index].own_hero().expect("hero").pos;
            assert_eq!(
                batch,
                &[IssuedOrder::hero(Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(Vec2 {
                        x: p.x + dotaoss_proto::Fixed::from_int(4),
                        y: p.y
                    })
                })]
            );
        }
    }
}

#[test]
fn channel_identity_unobserved_items_and_owned_death_have_distinct_results() {
    for (index, side) in [(0, Team::Radiant), (1, Team::Dire)] {
        let heroes = if index == 0 {
            [
                (Team::Radiant, HeroId::PUDGE),
                (Team::Dire, HeroId::SHADOW_FIEND),
            ]
        } else {
            [
                (Team::Radiant, HeroId::SHADOW_FIEND),
                (Team::Dire, HeroId::PUDGE),
            ]
        };
        let (_, mut sessions) = support::local_with_modifiers(&heroes, Vec::new());
        let own = sessions[index].own_hero().expect("hero").id;
        let mut view = sessions[index].current().expect("view").clone();
        let slot = SlotId::new(index as u8).expect("slot");
        let mut lua = crate::support::default_team(side, slot, HeroId::PUDGE);
        lua.set_gc_stress(GcStress::Full);
        let key = dotaoss_core::ability_def(AbilityId::DISMEMBER)
            .expect("dismember")
            .key;
        let source=r#"
            local phase=0
            function Think()
                phase=phase+1
                local bot=GetBot()
                if phase==1 then
                    local active=bot:GetCurrentActiveAbility()
                    assert(active and active:GetName()=='__KEY__')
                    assert(active==bot:GetAbilityByName('__KEY__'))
                elseif phase==2 then
                    local ok,reason=pcall(bot.GetCurrentActiveAbility,bot)
                    assert(not ok and string.find(tostring(reason),'active ability is not observed',1,true))
                else assert(bot:GetCurrentActiveAbility()==nil) end
                bot:ActionImmediate_SwapItems(phase,phase)
            end
        "#.replace("__KEY__",key);
        lua.add_script(
            slot,
            ScriptKind::Takeover,
            "active_ability_observation",
            source.as_bytes(),
        )
        .expect("script");
        for phase in 1..=3 {
            view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
            if phase < 3 {
                let unit = view
                    .units
                    .iter_mut()
                    .find(|unit| unit.id == own)
                    .expect("hero");
                unit.abilities
                    .iter_mut()
                    .find(|entry| entry.id == AbilityId::DISMEMBER)
                    .expect("dismember slot")
                    .level = Some(1);
                unit.statuses.bits &= !dotaoss_proto::StatusFlags::CHANNELLING;
                if phase == 1 {
                    unit.statuses.bits |= dotaoss_proto::StatusFlags::CHANNELLING;
                }
                unit.action = Some(if phase == 1 {
                    dotaoss_proto::UnitActionView {
                        began: view.tick,
                        phase: dotaoss_proto::ActionPhase::Channel,
                        phase_zero: dotaoss_proto::Beat::new(
                            dotaoss_proto::Beat::at(view.tick)
                                .get()
                                .saturating_sub(dotaoss_proto::Beat::PER_TICK),
                        ),
                        inflictor: Some(dotaoss_proto::Inflictor::Ability(AbilityId::DISMEMBER)),
                    }
                } else {
                    dotaoss_proto::UnitActionView {
                        began: view.tick,
                        phase: dotaoss_proto::ActionPhase::CastPoint,
                        phase_zero: dotaoss_proto::Beat::at(view.tick),
                        inflictor: None,
                    }
                });
            } else {
                let unit = view.units.iter().find(|unit| unit.id == own).expect("hero");
                let kit = dotaoss_proto::Kit {
                    abilities: unit.abilities.clone(),
                    items: unit.items.clone(),
                    town_portal: unit.town_portal,
                    sellable_slots: 0,
                    reincarnating: false,
                    neutral: None,
                    max_hp: 0,
                    max_mana: 0,
                    recap: None,
                };
                view.units.retain(|unit| unit.id != own);
                view.aggro.clear();
                let player = view
                    .players
                    .iter_mut()
                    .find(|player| player.slot == slot)
                    .expect("player");
                player.respawn_left = dotaoss_proto::Ticks::new(100);
                player.deaths = 1;
                player.set_kit(Some(kit));
            }
            support::ingest_tick(&mut sessions[index], view.clone(), Vec::new());
            if phase == 3 {
                assert!(
                    sessions[index]
                        .known(own)
                        .expect("remembered body")
                        .0
                        .action
                        .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::CastPoint)
                );
            }
            let turn = lua.think(&sessions[index]).expect("think");
            support::assert_ran_clean(&turn);
            assert_eq!(
                turn.bots[0].orders,
                vec![IssuedOrder::hero(Order::Swap {
                    from: dotaoss_proto::ItemSlot::new(phase as u8).expect("slot"),
                    to: dotaoss_proto::ItemSlot::new(phase as u8).expect("slot")
                })]
            );
        }
    }
}

#[test]
fn public_foreign_death_overrides_a_cast_even_when_a_body_row_remains_visible() {
    use dotaoss_proto::ModifierSpec;
    for caster in [0, 1] {
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        support::apply_cheats(
            &mut local,
            &mut sessions,
            0,
            &[Cheat::StartGame, Cheat::AllVision { on: true }],
        );
        for (index, at) in [
            (caster, Vec2::from_ints(9000, 9000)),
            (1 - caster, Vec2::from_ints(9100, 9000)),
        ] {
            let scale = if index == caster {
                ModifierSpec {
                    max_hp: ModifierSpec::MIN_SCALE,
                    ..ModifierSpec::NOMINAL
                }
            } else {
                ModifierSpec {
                    physical_damage: ModifierSpec::MAX_SCALE,
                    ..ModifierSpec::NOMINAL
                }
            };
            support::apply_cheats(
                &mut local,
                &mut sessions,
                index,
                &[
                    Cheat::Levels {
                        count: if index == caster { 5 } else { 24 },
                    },
                    Cheat::Teleport { at },
                    Cheat::ApplyModifier {
                        target: Target::None,
                        spec: dotaoss_proto::BoundedModifierSpec::new(scale).expect("bounded spec"),
                        ticks: dotaoss_proto::ModifierTicks::of::<4000>(),
                    },
                ],
            );
        }
        let stops: Vec<_> = sessions
            .iter_mut()
            .map(|session| {
                crate::support::issue(
                    session,
                    IssuedOrder::hero(Order::Move {
                        target: dotaoss_proto::NavTarget::None,
                    }),
                )
            })
            .collect();
        step(&mut local, &mut sessions, &[&stops[0..1], &stops[1..2]]);
        // Start the fight outside fountain protection; there is no aura-clearing cheat.
        for _ in 0..120 {
            if sessions.iter().all(|session| {
                session.own_hero().expect("hero").statuses.bits
                    & dotaoss_proto::StatusFlags::INVULNERABLE
                    == 0
            }) {
                break;
            }
            step(&mut local, &mut sessions, &[&[], &[]]);
        }
        assert!(
            sessions
                .iter()
                .all(|session| session.own_hero().expect("hero").statuses.bits
                    & dotaoss_proto::StatusFlags::INVULNERABLE
                    == 0)
        );
        let victim = seen_unit(&sessions[1 - caster], caster);
        let ultimate = dotaoss_core::hero_def(HeroId::SHADOW_FIEND)
            .expect("hero")
            .abilities
            .last()
            .copied()
            .expect("ultimate slot");
        let ability_slot = AbilitySlot::of::<5>();
        assert_eq!(
            sessions[caster].own_hero().expect("caster").abilities[5].id,
            ultimate
        );
        let learn = crate::support::issue(
            &mut sessions[caster],
            IssuedOrder::hero(Order::Learn { slot: ability_slot }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[caster].push(learn);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        let observer = 1 - caster;
        let before_hp = sessions[caster].own_hero().expect("caster").hp;
        let attack = crate::support::issue(
            &mut sessions[observer],
            IssuedOrder::hero(Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(victim),
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[observer].push(attack);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        for _ in 0..90 {
            if sessions[caster]
                .own_hero()
                .expect("survives first attack")
                .hp
                < before_hp
            {
                break;
            }
            step(&mut local, &mut sessions, &[&[], &[]]);
        }
        assert!(sessions[caster].own_hero().expect("wounded caster").hp < before_hp);
        let cast = crate::support::issue(
            &mut sessions[caster],
            IssuedOrder::hero(Order::Cast {
                slot: ability_slot,
                target: Target::None,
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[caster].push(cast);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        assert_eq!(
            sessions[caster]
                .own_hero()
                .expect("caster")
                .action
                .expect("cast underway")
                .inflictor,
            Some(dotaoss_proto::Inflictor::Ability(ultimate))
        );
        let observer = 1 - caster;
        let side = if observer == 0 {
            Team::Radiant
        } else {
            Team::Dire
        };
        let slot = SlotId::new(observer as u8).expect("slot");
        let mut lua = crate::support::default_team(side, slot, HeroId::SHADOW_FIEND);
        lua.set_gc_stress(GcStress::Full);
        let ult_key = dotaoss_core::ability_def(ultimate).expect("ultimate").key;
        let source = r#"
            local phase,enemy=0,nil
            function Think()
                phase=phase+1
                if phase==1 then
                    enemy=GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
                    local active=enemy and enemy:GetCurrentActiveAbility()
                    assert(active and active:GetName()=='__ULT__', 'visible enemy ability cast point is disclosed on the wire')
                else
                    assert(enemy:GetCurrentActiveAbility()==nil,'public death must override a retained cast')
                    GetBot():Action_MoveToLocation(Vector(phase,100,0))
                end
            end
        "#
        .replace("__ULT__", ult_key);
        lua.add_script(
            slot,
            ScriptKind::Takeover,
            "foreign_death_during_cast",
            source.as_bytes(),
        )
        .expect("script");
        let turn = lua.think(&sessions[observer]).expect("observed cast");
        support::assert_ran_clean(&turn);
        for _ in 0..90 {
            if !sessions[caster]
                .own_player()
                .expect("player")
                .respawn_left
                .is_zero()
            {
                break;
            }
            assert!(
                sessions[caster]
                    .own_hero()
                    .expect("alive caster")
                    .action
                    .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::CastPoint),
                "death must occur before the cast finishes: tick={} hp={} attacker={:?} aggro={:?}",
                sessions[caster].current().expect("view").tick.index(),
                sessions[caster].own_hero().expect("caster").hp,
                sessions[observer].own_hero().expect("attacker").statuses,
                sessions[observer].current().expect("view").aggro
            );
            step(&mut local, &mut sessions, &[&[], &[]]);
        }
        assert!(
            !sessions[caster]
                .own_player()
                .expect("dead player")
                .respawn_left
                .is_zero()
        );
        let remembered = sessions[observer]
            .known(victim)
            .expect("last visible body")
            .0
            .clone();
        assert_eq!(
            remembered.action.and_then(|action| action.inflictor),
            Some(dotaoss_proto::Inflictor::Ability(ultimate)),
            "remembered last-visible snapshot retains the ability cast point"
        );
        assert!(
            sessions[observer]
                .current()
                .expect("view")
                .players
                .iter()
                .any(
                    |player| player.slot == SlotId::new(caster as u8).expect("slot")
                        && !player.respawn_left.is_zero()
                )
        );
        let turn = lua.think(&sessions[observer]).expect("public death");
        support::assert_ran_clean(&turn);
        assert_eq!(
            turn.bots[0].orders,
            vec![IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9218, 9316))
            })]
        );
        let movement =
            crate::support::issue(&mut sessions[observer], turn.bots[0].orders[0].clone());
        let mut commands = [Vec::new(), Vec::new()];
        commands[observer].push(movement);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        // Public death wins even if an accepted snapshot also carries a stale body row.
        support::advance(&mut sessions[observer], |view| {
            view.units.retain(|unit| unit.id != victim);
            view.units.push(remembered);
            view.units.sort_by_key(|unit| unit.id);
        });
        let turn = lua
            .think(&sessions[observer])
            .expect("public death with visible row");
        support::assert_ran_clean(&turn);
        assert_eq!(
            turn.bots[0].orders,
            vec![IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9219, 9316))
            })]
        );
    }
}

#[test]
fn active_item_uses_the_received_physical_slot() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let slot = SlotId::of::<0>();
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::Item {
            item: dotaoss_proto::ItemId::TANGO,
        }],
    );

    let session = &mut sessions[0];
    let own = session.own_hero().unwrap().id;
    let mut view = session.current().unwrap().clone();
    let mut lua = support::default_team(Team::Radiant, slot, HeroId::SHADOW_FIEND);
    lua.add_script(
        slot,
        ScriptKind::Takeover,
        "active_item",
        br#"
        local phase = 0
        function Think()
            phase = phase + 1
            local bot = GetBot()
            local active = bot:GetCurrentActiveAbility()
            if phase < 3 then
                assert(active and active == bot:GetItemInSlot(0))
                assert(active:GetName() == 'item_tango')
            else
                assert(active == nil)
            end
        end
    "#,
    )
    .unwrap();
    for phase in 1..=3 {
        view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
        let hero = view.units.iter_mut().find(|unit| unit.id == own).unwrap();
        hero.set_active_item((phase < 3).then_some(dotaoss_proto::ItemSlot::of::<0>()));
        hero.action = (phase == 1).then_some(dotaoss_proto::UnitActionView {
            began: view.tick,
            phase: dotaoss_proto::ActionPhase::CastPoint,
            phase_zero: dotaoss_proto::Beat::at(view.tick),
            inflictor: None,
        });
        support::ingest_tick(session, view.clone(), Vec::new());
        let turn = lua.think(session).unwrap();
        support::assert_ran_clean(&turn);
    }
}

#[test]
fn a_visible_enemys_active_item_is_withheld_during_its_cast_point() {
    use dotaoss_proto::{ActionPhase, ItemId, ItemSlot};

    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let seat = SlotId::of::<0>();
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::AllVision { on: true },
            Cheat::Item {
                item: ItemId::BLOOD_GRENADE,
            },
        ],
    );
    let hero = sessions[0].own_hero().unwrap();
    let aim = hero.pos + Vec2::from_ints(250, 0);
    let use_item = Order::Use {
        slot: ItemSlot::of::<0>(),
        target: Target::Pos(aim),
    };
    support::step_issued(&mut local, &mut sessions, 0, &[IssuedOrder::hero(use_item)]);
    for _ in 0..10 {
        if sessions[0].own_hero().unwrap().active_item().is_some() {
            break;
        }
        support::advance_sessions(&mut local, &mut sessions, 1);
    }
    assert_eq!(
        sessions[0].own_hero().unwrap().active_item(),
        Some(ItemSlot::of::<0>())
    );
    let id = seen_unit(&sessions[1], usize::from(seat.index()));
    let enemy = sessions[1].current().unwrap().unit(id).unwrap();
    assert_eq!(
        enemy.action.map(|action| action.phase),
        Some(ActionPhase::CastPoint)
    );
    assert_eq!(enemy.active_item(), None);

    let slot = SlotId::of::<1>();
    let mut lua = support::default_team(Team::Dire, slot, HeroId::SHADOW_FIEND);
    lua.add_script(
        slot,
        ScriptKind::Takeover,
        "enemy_active_item",
        br#"
        function Think()
            local enemy = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
            assert(enemy and enemy:CanBeSeen())
            assert(enemy:GetItemInSlot(0):GetName() == 'item_blood_grenade')
            assert(enemy:GetCurrentActiveAbility() == nil)
        end
    "#,
    )
    .unwrap();
    let turn = lua.think(&sessions[1]).unwrap();
    support::assert_ran_clean(&turn);
}
