use crate::support;
use dotaoss_bot::BotSession;
use dotaoss_client::{IssuedOrder};
use dotaoss_lua::{LuaTeam, ScriptKind};
use dotaoss_proto::{Cheat, HeroId, ItemId, ItemSlot, Order, SlotId, Target, Team, UnitKind, Vec2};
use dotaoss_world::local::LocalMatch;
fn step(
    world: &mut LocalMatch,
    sessions: &mut [BotSession],
    commands: &[Vec<dotaoss_proto::OutgoingOrder>],
) {
    support::step_accepted(world, sessions, &[&commands[0], &commands[1]]);
}
fn reader(side: Team, slot: SlotId) -> LuaTeam {
    let mut lua = crate::support::default_team(side, slot, HeroId::SHADOW_FIEND);
    lua.add_script(slot,ScriptKind::Takeover,"observations",br#"
 local enemy=nil
 function Think()
  local bot=GetBot();local front=GetLaneFrontAmount(GetOpposingTeam(),LANE_MID,true)
  if enemy==nil then
   enemy=GetUnitList(UNIT_LIST_ENEMY_HEROES)[1];assert(enemy)
   assert(type(enemy:GetNearbyTrees(256))=='table');assert(front>0 and front<1)
  else
   assert(enemy:GetNearbyTrees(256)==nil);assert(front==1)
   assert(enemy:GetAbilityPoints()==-1 and enemy:GetStashValue()==-1)
   assert(enemy:GetAttackProjectileSpeed()==-1 and enemy:GetBaseDamageVariance()==-1)
   assert(enemy:GetAttackTarget()==nil and enemy:GetExtrapolatedLocation(1)==nil)
   assert(#enemy:GetNearbyLaneCreeps(1600,true)==0 and #enemy:GetNearbyNeutralCreeps(1600)==0)
  end
  assert(enemy:NumQueuedActions()==-1)
  assert(GetNumCouriers()==1 and GetCourier(1)==nil)
  assert(GetCourier(0):GetTeam()==GetTeam())
  local trees=bot:GetNearbyTrees(256)
  bot:Action_MoveToLocation(Vector(100+#trees+GetNumCouriers(),100+front+enemy:NumQueuedActions(),0))
 end"#).unwrap();
    lua
}
#[test]
fn hidden_trees_creeps_courier_orders_and_foreign_queues_cannot_change_observations() {
    for observer in 0..2 {
        let enemy = 1 - observer;
        let (mut base, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        let map = sessions[observer].map();
        let towers = if enemy == 0 {
            map.radiant_towers
        } else {
            map.dire_towers
        };
        let spot = towers
            .iter()
            .find(|&&(lane, tier, _)| lane == dotaoss_core::rules::LANE_MID && tier == 3)
            .unwrap()
            .2;
        let mut commands = [Vec::new(), Vec::new()];
        for index in 0..2 {
            commands[index].push(crate::support::issue(
                &mut sessions[index],
                IssuedOrder::hero(Order::Cheat {
                    cheat: Cheat::Teleport { at: spot },
                }),
            ));
        }
        commands[enemy].push(crate::support::issue(
            &mut sessions[enemy],
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::CreateCreeps {
                    enemy: false,
                    at: spot,
                },
            }),
        ));
        step(&mut base, &mut sessions, &commands);
        let mut a = base.clone();
        let mut b = base;
        let mut sa = sessions.clone();
        let mut sb = sessions;
        let side = sa[observer].team();
        let mut la = reader(side, SlotId(observer as u8));
        let mut lb = reader(side, SlotId(observer as u8));
        for (lua, session) in [(&mut la, &sa[observer]), (&mut lb, &sb[observer])] {
            let turn = lua.think(session).unwrap();
            support::assert_ran_clean(&turn);
        }
        let mut ca = [Vec::new(), Vec::new()];
        let mut cb = [Vec::new(), Vec::new()];
        for (session, commands) in [
            (&mut sa[observer], &mut ca[observer]),
            (&mut sb[observer], &mut cb[observer]),
        ] {
            commands.push(crate::support::issue(
                session,
                IssuedOrder::hero(Order::Cheat {
                    // Use the hero start on open ground below the Dire fountain.
                    cheat: Cheat::Teleport {
                        at: dotaoss_core::fountain_landing_aim(
                            map,
                            [dotaoss_proto::Team::Radiant, dotaoss_proto::Team::Dire][observer],
                        ),
                    },
                }),
            ));
        }
        let gloves = dotaoss_core::item_by_key("item_gloves").unwrap();
        cb[enemy].push(crate::support::issue(
            &mut sb[enemy],
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Item { item: gloves },
            }),
        ));
        let destination = map.fountains[enemy];
        cb[enemy].push(crate::support::issue(
            &mut sb[enemy],
            IssuedOrder::hero(Order::Move {
                target: Target::Pos(destination),
            }),
        ));
        let mut queued = IssuedOrder::hero(Order::Move {
            target: Target::Pos(destination + Vec2::from_ints(300, 0)),
        });
        queued.queue = true;
        cb[enemy].push(crate::support::issue(&mut sb[enemy], queued));
        let courier = sb[enemy].own_courier().unwrap();
        let courier_id = courier.id;
        let courier_at = courier.pos;
        cb[enemy].push(crate::support::issue(
            &mut sb[enemy],
            IssuedOrder::courier(
                courier_id,
                Order::Move {
                    target: Target::Pos(courier_at + Vec2::from_ints(512, 0)),
                },
            ),
        ));
        step(&mut a, &mut sa, &ca);
        step(&mut b, &mut sb, &cb);
        assert_ne!(
            sa[enemy].own_hero().unwrap().attack_speed,
            sb[enemy].own_hero().unwrap().attack_speed
        );
        assert_ne!(
            sa[enemy].own_hero().unwrap().queue.len(),
            sb[enemy].own_hero().unwrap().queue.len()
        );
        let felled_a = a.full_view().felled_trees;
        let (tree, tree_pos) = sa[observer]
            .statics()
            .trees()
            .iter()
            .enumerate()
            .filter(|(index, at)| {
                !felled_a.contains(&(*index as u32)) && !sa[observer].observes_locally(**at)
            })
            .min_by_key(|(_, at)| at.distance_squared(spot))
            .map(|(index, &at)| (index as u32, at))
            .unwrap();
        support::apply_cheats(
            &mut b,
            &mut sb,
            enemy,
            &[
                Cheat::Teleport { at: tree_pos },
                Cheat::Item {
                    item: ItemId::QUELLING_BLADE,
                },
            ],
        );
        let qb_slot = sb[enemy]
            .own_hero()
            .unwrap()
            .items
            .iter()
            .position(|it| it.is_some_and(|i| i.id == ItemId::QUELLING_BLADE))
            .expect("quelling blade slot");
        let chop = IssuedOrder::hero(Order::Use {
            slot: ItemSlot(qb_slot as u8),
            target: Target::Pos(tree_pos),
        });
        support::step_issued(&mut b, &mut sb, enemy, &[chop]);
        for _ in 0..30 {
            if b.full_view().felled_trees.contains(&tree) {
                break;
            }
            step(&mut b, &mut sb, &[Vec::new(), Vec::new()]);
        }
        assert!(
            b.full_view().felled_trees.contains(&tree),
            "enemy felled hidden tree {tree}"
        );
        assert!(
            !a.full_view().felled_trees.contains(&tree),
            "baseline match kept tree {tree} standing"
        );
        step(&mut a, &mut sa, &[Vec::new(), Vec::new()]);
        step(&mut b, &mut sb, &[Vec::new(), Vec::new()]);
        assert_ne!(
            sa[enemy].own_courier().unwrap().pos,
            sb[enemy].own_courier().unwrap().pos
        );
        assert_eq!(
            sa[observer].current().unwrap().felled_trees,
            sb[observer].current().unwrap().felled_trees
        );
        for session in [&sa[observer], &sb[observer]] {
            assert!(
                !session
                    .current()
                    .unwrap()
                    .units
                    .iter()
                    .any(|u| u.team == side.enemy()
                        && (u.kind == UnitKind::Hero || dotaoss_core::kind_def(u.kind).lane_creep))
            );
            let enemy_slot = session
                .current()
                .unwrap()
                .players
                .iter()
                .find(|p| p.team == side.enemy())
                .unwrap()
                .slot;
            let entity = session.body_of(enemy_slot).unwrap();
            assert!(
                session.entity(entity).is_some(),
                "the fogged body is remembered, not absent"
            );
        }
        let aa = la.think(&sa[observer]).unwrap();
        let bb = lb.think(&sb[observer]).unwrap();
        support::assert_ran_clean(&aa);
        support::assert_ran_clean(&bb);
        assert_eq!(aa.bots[0].orders, bb.bots[0].orders);
    }
}
