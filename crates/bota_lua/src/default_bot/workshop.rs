//! Full-map native mode execution for Workshop packs that delegate modes to the default bot.
use bota_client_core::IssuedOrder;
use bota_core::rules::{LANE_BOT, LANE_MID, LANE_TOP, TICKS_PER_SECOND};
use bota_proto::{Fixed, Order, StatusFlags, Target, Team, UnitKind, UnitView, Vec2};
use luagee::{LuaError, Value, Vm};

use crate::state::{Lane, LaneDesires, Snapshot, State};

const BLOCKED: u16 =
    StatusFlags::STUNNED | StatusFlags::FEARED | StatusFlags::CASTING | StatusFlags::CHANNELLING;
const TOWER_DANGER_RANGE: i32 = 850;
const TOWER_CREEP_SUPPORT_RANGE: i32 = 850;
const PUSH_LANE_START_SECS: u32 = 360;
const PUSH_GROUP_START_SECS: u32 = 720;

/// Native 5v5 lane push/defend/farm baseline exposed to Workshop scripts when corresponding
/// `team_desires.lua` hooks are absent.
pub(crate) fn baseline_lane_desires(
    snapshot: &Snapshot,
    team: Team,
) -> Option<(LaneDesires, LaneDesires, LaneDesires)> {
    if snapshot.map.id != bota_core::DOTA_ID
        || snapshot.rules().preset != bota_proto::RulePreset::Default
        || snapshot.game_tick < snapshot.horn
    {
        return None;
    }
    let elapsed_secs = snapshot.game_tick.saturating_sub(snapshot.horn) / TICKS_PER_SECOND;
    let rally = rally_push_lane(snapshot, team);
    let push_for = |lane: u8| {
        if elapsed_secs < PUSH_LANE_START_SECS {
            0.10
        } else if elapsed_secs < PUSH_GROUP_START_SECS {
            if lane == rally { 0.45 } else { 0.35 }
        } else if lane == rally {
            0.75
        } else {
            0.50
        }
    };
    let ancient = ancient_threatened(snapshot, team).is_some();
    let defend_for = |lane: u8| {
        if lane == LANE_MID && ancient {
            0.90
        } else if threatened_structure(snapshot, team, lane).is_some() {
            0.70
        } else {
            0.0
        }
    };
    Some((
        LaneDesires::from_engine_order([
            push_for(LANE_TOP),
            push_for(LANE_MID),
            push_for(LANE_BOT),
        ]),
        LaneDesires::from_engine_order([
            defend_for(LANE_TOP),
            defend_for(LANE_MID),
            defend_for(LANE_BOT),
        ]),
        LaneDesires::from_engine_order([0.25, 0.25, 0.25]),
    ))
}

pub(super) fn callback(
    vm: &mut Vm,
    state: &mut State,
    mode: &str,
    thinking: bool,
) -> Result<usize, LuaError> {
    let supported = matches!(
        mode,
        "laning"
            | "retreat"
            | "attack"
            | "push_tower_top"
            | "push_tower_mid"
            | "push_tower_bot"
            | "defend_tower_top"
            | "defend_tower_mid"
            | "defend_tower_bot"
    );
    vm.charge_fuel(8)?;
    if !supported {
        return vm.results(&[Value::Number(0.0)]);
    }
    let Some(snapshot) = &state.snapshot else {
        return if thinking {
            Ok(0)
        } else {
            vm.results(&[Value::Number(0.0)])
        };
    };
    if !thinking && snapshot.game_tick < snapshot.horn {
        return vm.results(&[Value::Number(if mode == "laning" { 0.35 } else { 0.0 })]);
    }
    let units = snapshot.units.len() as u64;
    let players = snapshot.players.len() as u64;
    vm.charge_fuel(if snapshot.game_tick < snapshot.horn {
        16 + players
    } else if thinking {
        128 + 3 * (units + players)
    } else {
        16 + 2 * (units + players)
    })?;
    let Some(own) = state
        .own_id()
        .and_then(|id| state.unit(id))
        .filter(|unit| unit.hp > 0 && unit.max_hp > 0)
    else {
        return if thinking {
            Ok(0)
        } else {
            vm.results(&[Value::Number(0.0)])
        };
    };
    let assigned = assigned_lane(state, snapshot);
    if !thinking {
        let value = desire(state, snapshot, own, mode, assigned);
        return vm.results(&[Value::Number(value)]);
    }
    if !state.orders.is_empty() || !own.queue.is_empty() || own.statuses.bits & BLOCKED != 0 {
        return Ok(0);
    }
    let own = own.clone();
    match mode {
        "retreat" => {
            let home = bota_core::fountain_pos(snapshot.map, own.team);
            let hp_pct = i64::from(own.hp).saturating_mul(100) / i64::from(own.max_hp.max(1));
            let dest = if hp_pct < 40 {
                home
            } else {
                bota_core::point_along(own.pos, home, Fixed::from_int(450))
            };
            move_to(vm, state, &own, dest)
        }
        "attack" => think_attack(vm, state, &own),
        "push_tower_top" => think_push(vm, state, &own, LANE_TOP),
        "push_tower_mid" => think_push(vm, state, &own, LANE_MID),
        "push_tower_bot" => think_push(vm, state, &own, LANE_BOT),
        "defend_tower_top" => think_defend(vm, state, &own, LANE_TOP),
        "defend_tower_mid" => think_defend(vm, state, &own, LANE_MID),
        "defend_tower_bot" => think_defend(vm, state, &own, LANE_BOT),
        _ => think_laning(vm, state, &own, assigned),
    }
}

fn desire(state: &State, snapshot: &Snapshot, own: &UnitView, mode: &str, assigned: u8) -> f64 {
    let post_horn = snapshot.game_tick >= snapshot.horn;
    let elapsed_secs = snapshot.game_tick.saturating_sub(snapshot.horn) / TICKS_PER_SECOND;
    let hp_pct = i64::from(own.hp).saturating_mul(100) / i64::from(own.max_hp.max(1));
    match mode {
        "laning" => 0.35,
        "retreat" => {
            if !post_horn {
                0.0
            } else if hp_pct < 32 {
                0.92
            } else if tower_aggro_unsafe(snapshot, own) && hp_pct < 85 {
                0.88
            } else if hp_pct < 48
                && nearby_enemy_hero(snapshot, own, Fixed::from_int(700)).is_some()
            {
                0.78
            } else {
                0.0
            }
        }
        "attack" => {
            if !post_horn || hp_pct < 55 || tower_aggro_unsafe(snapshot, own) {
                return 0.0;
            }
            let reach = own.attack_range.max(Fixed::from_int(650));
            let Some(target) = nearby_enemy_hero(snapshot, own, reach) else {
                return 0.0;
            };
            let target_pct =
                i64::from(target.hp).saturating_mul(100) / i64::from(target.max_hp.max(1));
            if target_pct < 35 { 0.62 } else { 0.48 }
        }
        "push_tower_top" | "push_tower_mid" | "push_tower_bot" => {
            if !post_horn {
                return 0.0;
            }
            let (lane, engine_lane) = mode_lane(mode);
            if let Some(desires) = state.team_desires.push {
                let capped = desires.get(engine_lane).clamp(0.0, 0.72);
                if elapsed_secs < PUSH_LANE_START_SECS {
                    let (_, objective_pos) = next_enemy_objective(snapshot, own.team, lane);
                    let wave_ready = furthest_allied_lane_creep(snapshot, own.team, lane)
                        .is_some_and(|creep| {
                            creep.within(objective_pos, Fixed::from_int(TOWER_CREEP_SUPPORT_RANGE))
                        });
                    return if lane == assigned && wave_ready {
                        capped
                    } else {
                        0.0
                    };
                }
                if lane == assigned || elapsed_secs >= PUSH_GROUP_START_SECS {
                    return capped;
                }
                return if capped >= 0.70 { 0.50 } else { 0.0 };
            }
            if elapsed_secs < PUSH_LANE_START_SECS {
                0.0
            } else if elapsed_secs < PUSH_GROUP_START_SECS {
                if lane == assigned { 0.55 } else { 0.0 }
            } else if lane == rally_push_lane(snapshot, own.team) {
                0.65
            } else if lane == assigned {
                0.40
            } else {
                0.0
            }
        }
        "defend_tower_top" | "defend_tower_mid" | "defend_tower_bot" => {
            if !post_horn {
                return 0.0;
            }
            let (lane, engine_lane) = mode_lane(mode);
            if lane == LANE_MID && ancient_threatened(snapshot, own.team).is_some() {
                return 0.85;
            }
            let threat = threatened_structure(snapshot, own.team, lane);
            if let Some(desires) = state.team_desires.defend {
                let capped = desires.get(engine_lane).clamp(0.0, 0.84);
                if threat.is_some() {
                    return capped.max(0.60);
                }
                return if lane == assigned { capped } else { 0.0 };
            }
            if let Some(at) = threat
                && (lane == assigned || own.pos.within(at, Fixed::from_int(3200)))
            {
                0.62
            } else {
                0.0
            }
        }
        _ => 0.0,
    }
}

fn think_laning(
    vm: &mut Vm,
    state: &mut State,
    own: &UnitView,
    lane: u8,
) -> Result<usize, LuaError> {
    let snapshot = state.snapshot.as_ref().expect("active snapshot");
    if snapshot.game_tick < snapshot.horn {
        let at = own_tier_one(snapshot, lane, own.team);
        return move_to(vm, state, own, at);
    }
    if tower_aggro_unsafe(snapshot, own) {
        let home = bota_core::fountain_pos(snapshot.map, own.team);
        return move_to(vm, state, own, home);
    }
    let reach = own.attack_range.max(Fixed::from_int(550));
    if let Some(target) = combat_target(snapshot, own, reach, true) {
        return attack_unit(vm, state, target);
    }
    let at = lane_wave_goal(snapshot, lane, own.team);
    move_to(vm, state, own, at)
}

fn think_attack(vm: &mut Vm, state: &mut State, own: &UnitView) -> Result<usize, LuaError> {
    let snapshot = state.snapshot.as_ref().expect("active snapshot");
    if tower_aggro_unsafe(snapshot, own) {
        let home = bota_core::fountain_pos(snapshot.map, own.team);
        return move_to(vm, state, own, home);
    }
    let reach = own.attack_range.max(Fixed::from_int(750));
    if let Some(hero) = nearby_enemy_hero(snapshot, own, reach) {
        return attack_unit(vm, state, hero.id);
    }
    if let Some(target) = combat_target(snapshot, own, reach, true) {
        return attack_unit(vm, state, target);
    }
    Ok(0)
}

fn think_push(vm: &mut Vm, state: &mut State, own: &UnitView, lane: u8) -> Result<usize, LuaError> {
    let snapshot = state.snapshot.as_ref().expect("active snapshot");
    if tower_aggro_unsafe(snapshot, own) {
        let home = bota_core::fountain_pos(snapshot.map, own.team);
        return move_to(vm, state, own, home);
    }
    let (objective_id, objective_pos) = next_enemy_objective(snapshot, own.team, lane);
    let safe_to_siege = objective_safe_to_siege(snapshot, own, objective_pos);
    let reach = own.attack_range.max(Fixed::from_int(700));
    if let Some(target) = combat_target(snapshot, own, reach, safe_to_siege) {
        return attack_unit(vm, state, target);
    }
    if safe_to_siege
        && let Some(id) = objective_id
        && own.pos.within(objective_pos, reach)
    {
        return attack_unit(vm, state, id);
    }
    let dest = push_waypoint(snapshot, own, lane, objective_pos);
    if !safe_to_siege {
        return move_to(vm, state, own, dest);
    }
    state.order(
        vm,
        IssuedOrder::hero(Order::Attack {
            target: Target::Pos(dest),
        }),
    )?;
    Ok(0)
}

fn think_defend(
    vm: &mut Vm,
    state: &mut State,
    own: &UnitView,
    lane: u8,
) -> Result<usize, LuaError> {
    let snapshot = state.snapshot.as_ref().expect("active snapshot");
    let defend_at = ancient_threatened(snapshot, own.team)
        .or_else(|| threatened_structure(snapshot, own.team, lane))
        .unwrap_or_else(|| own_tier_one(snapshot, lane, own.team));
    let reach = own.attack_range.max(Fixed::from_int(700));
    if let Some(target) = enemy_near_point(snapshot, own, defend_at, Fixed::from_int(1100))
        .or_else(|| combat_target(snapshot, own, reach, false))
    {
        return attack_unit(vm, state, target);
    }
    state.order(
        vm,
        IssuedOrder::hero(Order::Attack {
            target: Target::Pos(defend_at),
        }),
    )?;
    Ok(0)
}

fn attack_unit(
    vm: &mut Vm,
    state: &mut State,
    target: bota_proto::EntityId,
) -> Result<usize, LuaError> {
    state.order(
        vm,
        IssuedOrder::hero(Order::Attack {
            target: Target::Unit(target),
        }),
    )?;
    Ok(0)
}

fn move_to(vm: &mut Vm, state: &mut State, own: &UnitView, at: Vec2) -> Result<usize, LuaError> {
    let tick = state.snapshot.as_ref().expect("active snapshot").tick;
    let previous = state.bots[state.bot_index()].native_laning;
    let action = super::laning::movement(previous, own.id, own.pos, at, tick);
    super::laning::publish(vm, state, action)
}

fn mode_lane(mode: &str) -> (u8, Lane) {
    match mode {
        "push_tower_top" | "defend_tower_top" => (LANE_TOP, Lane::Top),
        "push_tower_bot" | "defend_tower_bot" => (LANE_BOT, Lane::Bot),
        _ => (LANE_MID, Lane::Mid),
    }
}

fn assigned_lane(state: &State, snapshot: &Snapshot) -> u8 {
    let rank = snapshot
        .players
        .iter()
        .filter(|player| player.team == state.team)
        .position(|player| player.slot == state.current_slot)
        .unwrap_or(0);
    let assigned = state.assigned_lanes.get(rank).copied().unwrap_or(0);
    match assigned {
        1 => LANE_TOP,
        2 => LANE_MID,
        3 => LANE_BOT,
        _ if state.team == Team::Dire => {
            [LANE_TOP, LANE_MID, LANE_BOT, LANE_BOT, LANE_TOP][rank % 5]
        }
        _ => [LANE_BOT, LANE_MID, LANE_TOP, LANE_TOP, LANE_BOT][rank % 5],
    }
}

fn own_tier_one(snapshot: &Snapshot, lane: u8, team: Team) -> Vec2 {
    let towers = if team == Team::Dire {
        snapshot.map.dire_towers
    } else {
        snapshot.map.radiant_towers
    };
    towers
        .iter()
        .find(|&&(at, tier, _)| at == lane && tier == 1)
        .map_or(
            snapshot.map.creep_spawns[usize::from(team == Team::Dire)][usize::from(lane)],
            |&(_, _, at)| at,
        )
}

fn enemy_towers_slice(snapshot: &Snapshot, team: Team) -> &'static [(u8, u8, Vec2)] {
    if team == Team::Dire {
        snapshot.map.radiant_towers
    } else {
        snapshot.map.dire_towers
    }
}

fn rally_push_lane(snapshot: &Snapshot, team: Team) -> u8 {
    let enemy = team.enemy();
    let towers = enemy_towers_slice(snapshot, team);
    let mut standing = [0usize; 3];
    for known in &snapshot.units {
        if known.visible
            && known.unit.team == enemy
            && known.unit.kind == UnitKind::Tower
            && known.unit.hp > 0
            && let Some(&(lane, _, _)) = towers
                .iter()
                .find(|&&(_, tier, pos)| tier <= 3 && pos == known.unit.pos)
        {
            standing[usize::from(lane)] += 1;
        }
    }
    [LANE_MID, LANE_BOT, LANE_TOP]
        .into_iter()
        .min_by_key(|&lane| (standing[usize::from(lane)], usize::from(lane)))
        .unwrap_or(LANE_MID)
}

fn tower_has_creep_support(snapshot: &Snapshot, team: Team, tower_pos: Vec2) -> bool {
    let support = Fixed::from_int(TOWER_CREEP_SUPPORT_RANGE);
    snapshot.units.iter().any(|ally| {
        ally.visible
            && ally.unit.team == team
            && ally.unit.hp > 0
            && bota_core::kind_def(ally.unit.kind).lane_creep
            && ally.unit.pos.within(tower_pos, support)
    })
}

fn objective_safe_to_siege(snapshot: &Snapshot, own: &UnitView, objective_pos: Vec2) -> bool {
    let hp_pct = i64::from(own.hp).saturating_mul(100) / i64::from(own.max_hp.max(1));
    if own.hp >= 1600 && hp_pct >= 70 {
        return true;
    }
    let danger = Fixed::from_int(TOWER_DANGER_RANGE);
    let guarding_tower = snapshot.units.iter().find_map(|known| {
        let tower = &known.unit;
        (known.visible
            && tower.team != own.team
            && tower.team != Team::Neutral
            && tower.kind == UnitKind::Tower
            && tower.hp > 0
            && objective_pos.within(tower.pos, danger))
        .then_some(tower.pos)
    });
    match guarding_tower {
        Some(tower_pos) => tower_has_creep_support(snapshot, own.team, tower_pos),
        None => true,
    }
}

fn tower_aggro_unsafe(snapshot: &Snapshot, own: &UnitView) -> bool {
    let hp_pct = i64::from(own.hp).saturating_mul(100) / i64::from(own.max_hp.max(1));
    if own.hp >= 1600 && hp_pct >= 70 {
        return false;
    }
    let danger = Fixed::from_int(TOWER_DANGER_RANGE);
    let Some(tower_pos) = snapshot.units.iter().find_map(|known| {
        let tower = &known.unit;
        (known.visible
            && tower.team != own.team
            && tower.team != Team::Neutral
            && tower.kind == UnitKind::Tower
            && tower.hp > 0
            && own.pos.within(tower.pos, danger))
        .then_some(tower.pos)
    }) else {
        return false;
    };
    !tower_has_creep_support(snapshot, own.team, tower_pos)
}

fn nearby_enemy_hero<'a>(
    snapshot: &'a Snapshot,
    own: &UnitView,
    reach: Fixed,
) -> Option<&'a UnitView> {
    snapshot
        .units
        .iter()
        .filter(|known| {
            let unit = &known.unit;
            known.visible
                && unit.team != own.team
                && unit.team != Team::Neutral
                && unit.hp > 0
                && unit.kind == UnitKind::Hero
                && unit.statuses.bits & StatusFlags::INVULNERABLE == 0
                && own.pos.within(unit.pos, reach)
        })
        .min_by_key(|known| (known.unit.hp, known.unit.id))
        .map(|known| &known.unit)
}

fn combat_target(
    snapshot: &Snapshot,
    own: &UnitView,
    reach: Fixed,
    include_structures: bool,
) -> Option<bota_proto::EntityId> {
    let creep = snapshot
        .units
        .iter()
        .filter(|known| {
            let unit = &known.unit;
            known.visible
                && unit.team != own.team
                && unit.team != Team::Neutral
                && unit.hp > 0
                && bota_core::kind_def(unit.kind).lane_creep
                && unit.statuses.bits & StatusFlags::INVULNERABLE == 0
                && own.pos.within(unit.pos, reach)
        })
        .min_by_key(|known| (known.unit.hp, known.unit.id))
        .map(|known| known.unit.id);
    if creep.is_some() {
        return creep;
    }
    if let Some(hero) = nearby_enemy_hero(snapshot, own, reach) {
        return Some(hero.id);
    }
    if !include_structures {
        return None;
    }
    snapshot
        .units
        .iter()
        .filter(|known| {
            let unit = &known.unit;
            known.visible
                && unit.team != own.team
                && unit.team != Team::Neutral
                && unit.hp > 0
                && matches!(
                    unit.kind,
                    UnitKind::Tower | UnitKind::Barracks | UnitKind::Ancient
                )
                && unit.statuses.bits & StatusFlags::INVULNERABLE == 0
                && own.pos.within(unit.pos, reach)
        })
        .min_by_key(|known| {
            let rank = match known.unit.kind {
                UnitKind::Ancient => 0u8,
                UnitKind::Tower => 1,
                _ => 2,
            };
            (rank, known.unit.hp, known.unit.id)
        })
        .map(|known| known.unit.id)
}

fn enemy_near_point(
    snapshot: &Snapshot,
    own: &UnitView,
    point: Vec2,
    radius: Fixed,
) -> Option<bota_proto::EntityId> {
    snapshot
        .units
        .iter()
        .filter(|known| {
            let unit = &known.unit;
            known.visible
                && unit.team != own.team
                && unit.team != Team::Neutral
                && unit.hp > 0
                && (unit.kind == UnitKind::Hero || bota_core::kind_def(unit.kind).lane_creep)
                && unit.statuses.bits & StatusFlags::INVULNERABLE == 0
                && point.within(unit.pos, radius)
        })
        .min_by_key(|known| {
            (
                known.unit.kind != UnitKind::Hero,
                known.unit.hp,
                known.unit.id,
            )
        })
        .map(|known| known.unit.id)
}

fn ancient_threatened(snapshot: &Snapshot, team: Team) -> Option<Vec2> {
    let at = snapshot.map.ancients[usize::from(team == Team::Dire)]?;
    let threat = Fixed::from_int(1600);
    snapshot
        .units
        .iter()
        .any(|known| {
            let unit = &known.unit;
            known.visible
                && unit.team != team
                && unit.team != Team::Neutral
                && unit.hp > 0
                && (unit.kind == UnitKind::Hero || bota_core::kind_def(unit.kind).lane_creep)
                && at.within(unit.pos, threat)
        })
        .then_some(at)
}

fn threatened_structure(snapshot: &Snapshot, team: Team, lane: u8) -> Option<Vec2> {
    let towers = if team == Team::Dire {
        snapshot.map.dire_towers
    } else {
        snapshot.map.radiant_towers
    };
    let threat = Fixed::from_int(1100);
    for tier in 1..=3 {
        let Some(&(_, _, pos)) = towers.iter().find(|&&(l, t, _)| l == lane && t == tier) else {
            continue;
        };
        let alive = snapshot.units.iter().any(|known| {
            known.visible
                && known.unit.team == team
                && known.unit.kind == UnitKind::Tower
                && known.unit.hp > 0
                && known.unit.pos == pos
        });
        if !alive {
            continue;
        }
        let endangered = snapshot.units.iter().any(|known| {
            let unit = &known.unit;
            known.visible
                && unit.team != team
                && unit.team != Team::Neutral
                && unit.hp > 0
                && (unit.kind == UnitKind::Hero || bota_core::kind_def(unit.kind).lane_creep)
                && pos.within(unit.pos, threat)
        });
        if endangered {
            return Some(pos);
        }
    }
    None
}

fn within_segment(point: Vec2, a: Vec2, b: Vec2, radius: Fixed) -> bool {
    let abx = i128::from(b.x.raw) - i128::from(a.x.raw);
    let aby = i128::from(b.y.raw) - i128::from(a.y.raw);
    let ab_len2 = abx * abx + aby * aby;
    if ab_len2 == 0 {
        return point.within(a, radius);
    }
    let apx = i128::from(point.x.raw) - i128::from(a.x.raw);
    let apy = i128::from(point.y.raw) - i128::from(a.y.raw);
    let dot = apx * abx + apy * aby;
    if dot <= 0 {
        return point.within(a, radius);
    }
    if dot >= ab_len2 {
        return point.within(b, radius);
    }
    let closest = Vec2 {
        x: Fixed {
            raw: (i128::from(a.x.raw) + (abx * dot) / ab_len2) as i32,
        },
        y: Fixed {
            raw: (i128::from(a.y.raw) + (aby * dot) / ab_len2) as i32,
        },
    };
    point.within(closest, radius)
}

fn furthest_allied_lane_creep(snapshot: &Snapshot, team: Team, lane: u8) -> Option<Vec2> {
    let line = bota_core::lane_polyline(snapshot.map, lane);
    let enemy_ancient = snapshot.map.ancients[usize::from(team == Team::Radiant)]
        .unwrap_or_else(|| bota_core::fountain_pos(snapshot.map, team.enemy()));
    let band = Fixed::from_int(1100);
    let base_band = Fixed::from_int(1800);
    snapshot
        .units
        .iter()
        .filter(|known| {
            let unit = &known.unit;
            known.visible
                && unit.team == team
                && unit.hp > 0
                && bota_core::kind_def(unit.kind).lane_creep
                && (line
                    .windows(2)
                    .any(|seg| within_segment(unit.pos, seg[0], seg[1], band))
                    || (line.len() == 1 && unit.pos.within(line[0], band))
                    || unit.pos.within(enemy_ancient, base_band))
        })
        .min_by_key(|known| {
            (
                known.unit.pos.distance_squared(enemy_ancient),
                known.unit.id,
            )
        })
        .map(|known| known.unit.pos)
}

fn lane_wave_goal(snapshot: &Snapshot, lane: u8, team: Team) -> Vec2 {
    let home = bota_core::fountain_pos(snapshot.map, team);
    if let Some(creep) = furthest_allied_lane_creep(snapshot, team, lane) {
        return bota_core::point_along(creep, home, Fixed::from_int(220));
    }
    let line = bota_core::lane_polyline(snapshot.map, lane);
    line.get(line.len() / 2)
        .copied()
        .unwrap_or_else(|| own_tier_one(snapshot, lane, team))
}

fn next_enemy_objective(
    snapshot: &Snapshot,
    team: Team,
    lane: u8,
) -> (Option<bota_proto::EntityId>, Vec2) {
    let enemy = team.enemy();
    let towers = enemy_towers_slice(snapshot, team);
    for tier in 1..=3 {
        if let Some(&(_, _, pos)) = towers.iter().find(|&&(l, t, _)| l == lane && t == tier)
            && let Some(known) = snapshot.units.iter().find(|known| {
                known.visible
                    && known.unit.team == enemy
                    && known.unit.kind == UnitKind::Tower
                    && known.unit.hp > 0
                    && known.unit.pos == pos
            })
        {
            return (Some(known.unit.id), pos);
        }
    }
    let enemy_idx = usize::from(enemy == Team::Dire);
    for &(l, _, pos) in snapshot.map.barracks[enemy_idx] {
        if l != lane {
            continue;
        }
        if let Some(known) = snapshot.units.iter().find(|known| {
            known.visible
                && known.unit.team == enemy
                && known.unit.kind == UnitKind::Barracks
                && known.unit.hp > 0
                && known.unit.pos == pos
        }) {
            return (Some(known.unit.id), pos);
        }
    }
    for &(_, tier, pos) in towers {
        if tier != 4 {
            continue;
        }
        if let Some(known) = snapshot.units.iter().find(|known| {
            known.visible
                && known.unit.team == enemy
                && known.unit.kind == UnitKind::Tower
                && known.unit.hp > 0
                && known.unit.pos == pos
        }) {
            return (Some(known.unit.id), pos);
        }
    }
    let ancient_pos = snapshot.map.ancients[enemy_idx]
        .unwrap_or_else(|| bota_core::fountain_pos(snapshot.map, enemy));
    let ancient_id = snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.team == enemy
                && known.unit.kind == UnitKind::Ancient
                && known.unit.hp > 0
        })
        .map(|known| known.unit.id);
    (ancient_id, ancient_pos)
}

fn push_waypoint(snapshot: &Snapshot, own: &UnitView, lane: u8, objective: Vec2) -> Vec2 {
    let home = bota_core::fountain_pos(snapshot.map, own.team);
    if let Some(creep) = furthest_allied_lane_creep(snapshot, own.team, lane) {
        // When the allied wave is tanking the objective, stand at safe attack range instead of
        // walking onto the tower center.
        if creep.within(objective, Fixed::from_int(TOWER_CREEP_SUPPORT_RANGE)) {
            let standoff = (own.attack_range.raw / 65536 - 40).clamp(180, 550);
            return bota_core::point_along(objective, home, Fixed::from_int(standoff));
        }
        // Walk behind the live creep wave so creeps absorb tower and enemy creep aggro first.
        return bota_core::point_along(creep, home, Fixed::from_int(180));
    }
    // No visible allied wave in this lane yet: stage safely outside enemy tower range.
    bota_core::point_along(objective, home, Fixed::from_int(1150))
}
