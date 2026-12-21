use crate::support;

use dotaoss_bot_sdk::BotSession;
use dotaoss_client::IssuedOrder;
use dotaoss_lua::{GcStress, LuaTeam, ScriptKind};
use dotaoss_proto::{
    Cheat, EntityId, HeroId, ItemId, ModifierSpec, Order, SlotId, Target, Team, Vec2,
};
use dotaoss_world::local::LocalMatch;

use crate::support::step_accepted as step;

fn prepare_heroes(local: &mut LocalMatch, sessions: &mut [BotSession], index: usize) {
    let other = 1 - index;
    support::apply_cheats(
        local,
        sessions,
        index,
        &[
            Cheat::Levels { count: 9 },
            Cheat::Gold {
                amount: dotaoss_proto::CheatGold::of::<1000>(),
            },
            Cheat::Teleport {
                at: Vec2::from_ints(9536, 9440),
            },
            Cheat::ApplyModifier {
                target: Target::None,
                spec: dotaoss_proto::BoundedModifierSpec::new(ModifierSpec {
                    max_hp: ModifierSpec::MIN_SCALE,
                    ..ModifierSpec::NOMINAL
                })
                .expect("bounded spec"),
                ticks: dotaoss_proto::ModifierTicks::of::<4000>(),
            },
        ],
    );
    support::apply_cheats(
        local,
        sessions,
        other,
        &[
            Cheat::Levels { count: 24 },
            Cheat::ApplyModifier {
                target: Target::None,
                spec: dotaoss_proto::BoundedModifierSpec::new(ModifierSpec {
                    physical_damage: ModifierSpec::MAX_SCALE,
                    ..ModifierSpec::NOMINAL
                })
                .expect("bounded spec"),
                ticks: dotaoss_proto::ModifierTicks::of::<4000>(),
            },
            Cheat::Teleport {
                at: Vec2::from_ints(9936, 9440),
            },
        ],
    );
}

fn kill_and_expire(
    local: &mut LocalMatch,
    sessions: &mut [BotSession],
    index: usize,
    own: EntityId,
) {
    let stop = crate::support::issue(
        &mut sessions[index],
        IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        }),
    );
    let enemy_target = sessions[1 - index]
        .current()
        .expect("opponent view")
        .units
        .iter()
        .find(|unit| {
            unit.owner == Some(SlotId::new(index as u8).expect("slot")) && unit.hero.is_some()
        })
        .expect("visible target")
        .id;
    let attack = crate::support::issue(
        &mut sessions[1 - index],
        IssuedOrder::hero(Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(enemy_target),
        }),
    );
    let mut commands = [Vec::new(), Vec::new()];
    commands[index].push(stop);
    commands[1 - index].push(attack);
    step(local, sessions, &[&commands[0], &commands[1]]);
    for _ in 0..90 {
        if !sessions[index]
            .own_player()
            .expect("player")
            .respawn_left
            .is_zero()
        {
            break;
        }
        step(local, sessions, &[&[], &[]]);
    }
    // A level 10 hero waits 34 seconds to respawn.
    assert_eq!(
        sessions[index]
            .own_player()
            .expect("player")
            .respawn_left
            .count(),
        34 * 30,
        "the real death leaves enough time for track expiry"
    );
    let home = dotaoss_core::fountain_pos(sessions[1 - index].map(), sessions[1 - index].team());
    let retreat = crate::support::issue(
        &mut sessions[1 - index],
        IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(home),
        }),
    );
    let mut commands = [Vec::new(), Vec::new()];
    commands[1 - index].push(retreat);
    step(local, sessions, &[&commands[0], &commands[1]]);
    for _ in 0..481 {
        step(local, sessions, &[&[], &[]]);
    }
    assert_eq!(
        sessions[index]
            .own_player()
            .expect("player")
            .respawn_left
            .count(),
        34 * 30 - 482,
        "the retreat order and the 481 ticks after it have passed"
    );
    assert!(sessions[index].entity(own).is_none());
}

fn script(side: Team, slot: SlotId, position: Vec2) -> LuaTeam {
    let mut lua = crate::support::default_team(side, slot, HeroId::SHADOW_FIEND);
    lua.set_gc_stress(GcStress::Full);
    let source = format!(
        r#"
        function Think()
            local bot=GetBot()
            assert(not bot:IsAlive())
            assert(bot:GetCurrentActiveAbility()==nil)
            local location,origin=bot:GetLocation(),bot:GetOrigin()
            assert(location.x == ({}/65536-9216) and location.y == ({}/65536-9216))
            assert(origin.x == location.x and origin.y == location.y and origin.z == location.z)
            assert(GetUnitToLocationDistance(bot,location)==0 and GetUnitToUnitDistanceSqr(bot,bot)==0)
            assert(bot:ActionImmediate_PurchaseItem('item_branches') == PURCHASE_ITEM_SUCCESS)
        end
    "#,
        position.x.raw, position.y.raw
    );
    lua.add_script(
        slot,
        ScriptKind::Takeover,
        "dead_owned_position",
        source.as_bytes(),
    )
    .expect("script");
    lua
}

#[test]
fn owned_dead_position_survives_track_expiry_and_purchase_reaches_the_server() {
    for (index, side) in [(0, Team::Radiant), (1, Team::Dire)] {
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        prepare_heroes(&mut local, &mut sessions, index);
        let body = sessions[index].own_hero().expect("hero");
        let (own, position) = (body.id, body.pos);
        assert_ne!(
            position,
            Vec2::from_ints(9216, 9216),
            "the expected position is not the zero-vector fallback"
        );
        kill_and_expire(&mut local, &mut sessions, index, own);
        assert_eq!(
            sessions[index]
                .known(own)
                .expect("received body memory")
                .0
                .pos,
            position
        );
        let mut lua = script(side, SlotId::new(index as u8).expect("slot"), position);
        let turn = lua.think(&sessions[index]).expect("dead think");
        support::assert_ran_clean(&turn);
        assert_eq!(
            turn.bots[0].orders,
            vec![IssuedOrder::hero(Order::Buy {
                item: ItemId::IRON_BRANCH
            })]
        );
        let buy = crate::support::issue(&mut sessions[index], turn.bots[0].orders[0].clone());
        let mut commands = [Vec::new(), Vec::new()];
        commands[index].push(buy);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        let player = sessions[index].own_player().expect("player");
        assert_eq!(
            player.respawn_left.count(),
            34 * 30 - 483,
            "the purchase step is one tick past the expiry stretch"
        );
        let kit = player.kit.as_ref().expect("owned dead kit");
        let purchased = kit
            .items
            .iter()
            .flatten()
            .chain(player.stash.as_ref().expect("stash").iter().flatten())
            .filter(|item| item.id == ItemId::IRON_BRANCH)
            .count();
        assert_eq!(
            purchased, 1,
            "the real server grants exactly one item to the dead player"
        );
    }
}
