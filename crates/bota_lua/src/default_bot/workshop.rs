//! Full-map native mode execution for Workshop packs that delegate modes to the default bot.
use bota_client_core::IssuedOrder;
use bota_core::rules::{LANE_BOT, LANE_MID, LANE_TOP, TICKS_PER_SECOND};
use bota_proto::{EntityId, Fixed, Order, StatusFlags, Target, Team, UnitKind, UnitView, Vec2};
use luagee::{LuaError, Value, Vm};

use crate::state::{KnownUnit, Lane, LaneDesires, Snapshot, State};

const TOWER_DANGER_RANGE: i32 = 850;
const TOWER_CREEP_SUPPORT_RANGE: i32 = 850;
const PUSH_LANE_START_SECS: u32 = 360;
const PUSH_GROUP_START_SECS: u32 = 720;

#[derive(Clone, Copy)]
enum WorkshopMode {
    Laning,
    Retreat,
    Attack,
    Push(u8, Lane),
    Defend(u8, Lane),
}

impl WorkshopMode {
    fn parse(mode: &str) -> Option<Self> {
        Some(match mode {
            "laning" => Self::Laning,
            "retreat" => Self::Retreat,
            "attack" => Self::Attack,
            "push_tower_top" => Self::Push(LANE_TOP, Lane::Top),
            "push_tower_mid" => Self::Push(LANE_MID, Lane::Mid),
            "push_tower_bot" => Self::Push(LANE_BOT, Lane::Bot),
            "defend_tower_top" => Self::Defend(LANE_TOP, Lane::Top),
            "defend_tower_mid" => Self::Defend(LANE_MID, Lane::Mid),
            "defend_tower_bot" => Self::Defend(LANE_BOT, Lane::Bot),
            _ => return None,
        })
    }
}

enum Action {
    None,
    Move(Vec2),
    Hero(Order),
}

fn attack_unit(target: EntityId) -> Action {
    Action::Hero(Order::Attack {
        target: Target::Unit(target),
    })
}

fn hp_pct(unit: &UnitView) -> i64 {
    i64::from(unit.hp).saturating_mul(100) / i64::from(unit.max_hp.max(1))
}

fn team_towers(snapshot: &Snapshot, team: Team) -> &'static [(u8, u8, Vec2)] {
    if team == Team::Dire {
        snapshot.map.dire_towers
    } else {
        snapshot.map.radiant_towers
    }
}

fn is_visible_enemy(known: &KnownUnit, team: Team) -> bool {
    known.visible
        && known.unit.team != team
        && known.unit.team != Team::Neutral
        && known.unit.hp > 0
}

fn is_attackable_enemy(known: &KnownUnit, team: Team, center: Vec2, radius: Fixed) -> bool {
    is_visible_enemy(known, team)
        && known.unit.statuses.bits & StatusFlags::INVULNERABLE == 0
        && center.within(known.unit.pos, radius)
}

fn is_lane_threat(kind: UnitKind) -> bool {
    kind == UnitKind::Hero || bota_core::kind_def(kind).lane_creep
}

fn living_structure_at(
    snapshot: &Snapshot,
    team: Team,
    kind: UnitKind,
    at: Option<Vec2>,
) -> Option<EntityId> {
    snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.team == team
                && known.unit.kind == kind
                && known.unit.hp > 0
                && at.is_none_or(|pos| known.unit.pos == pos)
        })
        .map(|known| known.unit.id)
}

fn enemy_threat_near(snapshot: &Snapshot, team: Team, point: Vec2, radius: Fixed) -> bool {
    snapshot.units.iter().any(|known| {
        is_visible_enemy(known, team)
            && is_lane_threat(known.unit.kind)
            && point.within(known.unit.pos, radius)
    })
}

/// Native 5v5 lane push/defend/farm baseline exposed to Workshop scripts when corresponding
/// `team_desires.lua` hooks are absent.
pub(crate) fn baseline_lane_desires(
    snapshot: &Snapshot,
    team: Team,
) -> Option<(LaneDesires, LaneDesires, LaneDesires)> {
    if snapshot.map.id != bota_core::DOTA_ID
        || !snapshot.rules().preset.is_standard_dota()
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
    let parsed = WorkshopMode::parse(mode);
    vm.charge_fuel(8)?;
    let Some(mode) = parsed else {
        return vm.results(&[Value::Number(0.0)]);
    };
    let empty = |vm: &mut Vm| {
        if thinking {
            Ok(0)
        } else {
            vm.results(&[Value::Number(0.0)])
        }
    };
    let Some(snapshot) = &state.snapshot else {
        return empty(vm);
    };
    if !thinking && snapshot.game_tick < snapshot.horn {
        return vm.results(&[Value::Number(if matches!(mode, WorkshopMode::Laning) {
            0.35
        } else {
            0.0
        })]);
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
        if thinking && matches!(mode, WorkshopMode::Attack) {
            let seat = state.bot_index();
            if state.bots[seat].default_target {
                state.bots[seat].target = None;
                state.bots[seat].default_target = false;
            }
        }
        return empty(vm);
    };
    let assigned = assigned_lane(state, snapshot);
    if !thinking {
        return vm.results(&[Value::Number(desire(state, snapshot, own, mode, assigned))]);
    }
    let (own_id, own_pos, tick) = (own.id, own.pos, snapshot.tick);
    let attack_target = matches!(mode, WorkshopMode::Attack).then(|| {
        let reach = own.attack_range.max(Fixed::from_int(750));
        nearby_enemy_hero(snapshot, own, reach)
            .map(|hero| hero.id)
            .or_else(|| combat_target(snapshot, own, reach, true))
    });
    let action = if super::busy(state, own) {
        Action::None
    } else {
        think(snapshot, own, mode, assigned)
    };
    if let Some(target) = attack_target {
        let seat = state.bot_index();
        state.bots[seat].target = target;
        state.bots[seat].default_target = target.is_some();
    }
    match action {
        Action::None => Ok(0),
        Action::Move(at) => {
            let previous = state.bots[state.bot_index()].native_laning;
            let action = super::laning::movement(previous, own_id, own_pos, at, tick);
            super::laning::publish(vm, state, action)
        }
        Action::Hero(order) => {
            state.order(vm, IssuedOrder::hero(order))?;
            Ok(0)
        }
    }
}

fn desire(
    state: &State,
    snapshot: &Snapshot,
    own: &UnitView,
    mode: WorkshopMode,
    assigned: u8,
) -> f64 {
    let post_horn = snapshot.game_tick >= snapshot.horn;
    let elapsed_secs = snapshot.game_tick.saturating_sub(snapshot.horn) / TICKS_PER_SECOND;
    let own_hp_pct = hp_pct(own);
    match mode {
        WorkshopMode::Laning => 0.35,
        WorkshopMode::Retreat => {
            if !post_horn {
                0.0
            } else if own_hp_pct < 32 {
                0.92
            } else if !point_safe_from_tower(snapshot, own, own.pos) && own_hp_pct < 85 {
                0.88
            } else if own_hp_pct < 48
                && nearby_enemy_hero(snapshot, own, Fixed::from_int(700)).is_some()
            {
                0.78
            } else {
                0.0
            }
        }
        WorkshopMode::Attack => {
            if !post_horn || own_hp_pct < 55 || !point_safe_from_tower(snapshot, own, own.pos) {
                return 0.0;
            }
            let reach = own.attack_range.max(Fixed::from_int(650));
            let Some(target) = nearby_enemy_hero(snapshot, own, reach) else {
                return 0.0;
            };
            if hp_pct(target) < 35 { 0.62 } else { 0.48 }
        }
        WorkshopMode::Push(lane, engine_lane) => {
            if !post_horn {
                return 0.0;
            }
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
        WorkshopMode::Defend(lane, engine_lane) => {
            if !post_horn {
                return 0.0;
            }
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
    }
}

fn think(snapshot: &Snapshot, own: &UnitView, mode: WorkshopMode, assigned: u8) -> Action {
    if matches!(mode, WorkshopMode::Laning) && snapshot.game_tick < snapshot.horn {
        return Action::Move(own_tier_one(snapshot, assigned, own.team));
    }
    if matches!(
        mode,
        WorkshopMode::Laning | WorkshopMode::Attack | WorkshopMode::Push(..)
    ) && !point_safe_from_tower(snapshot, own, own.pos)
    {
        return Action::Move(bota_core::fountain_pos(snapshot.map, own.team));
    }
    match mode {
        WorkshopMode::Retreat => {
            let home = bota_core::fountain_pos(snapshot.map, own.team);
            Action::Move(if hp_pct(own) < 40 {
                home
            } else {
                bota_core::point_along(own.pos, home, Fixed::from_int(450))
            })
        }
        WorkshopMode::Laning => {
            let reach = own.attack_range.max(Fixed::from_int(550));
            combat_target(snapshot, own, reach, true).map_or_else(
                || Action::Move(lane_wave_goal(snapshot, assigned, own.team)),
                attack_unit,
            )
        }
        WorkshopMode::Attack => {
            let reach = own.attack_range.max(Fixed::from_int(750));
            nearby_enemy_hero(snapshot, own, reach)
                .map(|hero| hero.id)
                .or_else(|| combat_target(snapshot, own, reach, true))
                .map_or(Action::None, attack_unit)
        }
        WorkshopMode::Push(lane, _) => think_push(snapshot, own, lane),
        WorkshopMode::Defend(lane, _) => think_defend(snapshot, own, lane),
    }
}

fn think_push(snapshot: &Snapshot, own: &UnitView, lane: u8) -> Action {
    let (objective_id, objective_pos) = next_enemy_objective(snapshot, own.team, lane);
    let objective_is_tower = objective_id
        .and_then(|id| snapshot.known_unit(id))
        .is_some_and(|known| known.unit.kind == UnitKind::Tower);
    let safe_to_siege = if objective_is_tower {
        point_safe_from_tower(snapshot, own, objective_pos)
    } else {
        point_safe_from_tower(snapshot, own, own.pos)
    };
    let reach = own.attack_range.max(Fixed::from_int(700));
    if let Some(target) = combat_target(snapshot, own, reach, safe_to_siege) {
        return attack_unit(target);
    }
    if safe_to_siege
        && let Some(id) = objective_id
        && own.pos.within(objective_pos, reach)
    {
        return attack_unit(id);
    }
    let dest = push_waypoint(snapshot, own, lane, objective_pos);
    if !safe_to_siege {
        return Action::Move(dest);
    }
    Action::Hero(Order::Attack {
        target: Target::Pos(dest),
    })
}

fn think_defend(snapshot: &Snapshot, own: &UnitView, lane: u8) -> Action {
    let defend_at = ancient_threatened(snapshot, own.team)
        .or_else(|| threatened_structure(snapshot, own.team, lane))
        .unwrap_or_else(|| own_tier_one(snapshot, lane, own.team));
    let reach = own.attack_range.max(Fixed::from_int(700));
    if let Some(target) = enemy_near_point(snapshot, own, defend_at, Fixed::from_int(1100))
        .or_else(|| combat_target(snapshot, own, reach, false))
    {
        return attack_unit(target);
    }
    Action::Hero(Order::Attack {
        target: Target::Pos(defend_at),
    })
}

fn assigned_lane(state: &State, snapshot: &Snapshot) -> u8 {
    let rank = snapshot
        .players
        .iter()
        .filter(|player| player.team == state.team)
        .position(|player| Some(player.slot) == state.current_slot)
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
    team_towers(snapshot, team)
        .iter()
        .find(|&&(at, tier, _)| at == lane && tier == 1)
        .map_or(
            snapshot.map.creep_spawns[usize::from(team == Team::Dire)][usize::from(lane)],
            |&(_, _, at)| at,
        )
}

fn rally_push_lane(snapshot: &Snapshot, team: Team) -> u8 {
    let enemy = team.enemy();
    let towers = team_towers(snapshot, enemy);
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
        super::is_allied_lane_creep(ally, team) && ally.unit.pos.within(tower_pos, support)
    })
}

fn point_safe_from_tower(snapshot: &Snapshot, own: &UnitView, point: Vec2) -> bool {
    if own.hp >= 1600 && hp_pct(own) >= 70 {
        return true;
    }
    let danger = Fixed::from_int(TOWER_DANGER_RANGE);
    snapshot
        .units
        .iter()
        .find_map(|known| {
            (is_visible_enemy(known, own.team)
                && known.unit.kind == UnitKind::Tower
                && point.within(known.unit.pos, danger))
            .then_some(known.unit.pos)
        })
        .is_none_or(|tower_pos| tower_has_creep_support(snapshot, own.team, tower_pos))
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
            is_attackable_enemy(known, own.team, own.pos, reach)
                && known.unit.kind == UnitKind::Hero
        })
        .min_by_key(|known| (known.unit.hp, known.unit.id))
        .map(|known| &known.unit)
}

fn combat_target(
    snapshot: &Snapshot,
    own: &UnitView,
    reach: Fixed,
    include_structures: bool,
) -> Option<EntityId> {
    snapshot
        .units
        .iter()
        .filter_map(|known| {
            if !is_attackable_enemy(known, own.team, own.pos, reach) {
                return None;
            }
            let rank = if bota_core::kind_def(known.unit.kind).lane_creep {
                0u8
            } else if known.unit.kind == UnitKind::Hero {
                1
            } else if include_structures {
                match known.unit.kind {
                    UnitKind::Ancient => 2,
                    UnitKind::Tower => 3,
                    UnitKind::Barracks => 4,
                    _ => return None,
                }
            } else {
                return None;
            };
            Some((rank, known.unit.hp, known.unit.id))
        })
        .min()
        .map(|(_, _, id)| id)
}

fn enemy_near_point(
    snapshot: &Snapshot,
    own: &UnitView,
    point: Vec2,
    radius: Fixed,
) -> Option<EntityId> {
    snapshot
        .units
        .iter()
        .filter(|known| {
            is_attackable_enemy(known, own.team, point, radius) && is_lane_threat(known.unit.kind)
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
    enemy_threat_near(snapshot, team, at, Fixed::from_int(1600)).then_some(at)
}

fn threatened_structure(snapshot: &Snapshot, team: Team, lane: u8) -> Option<Vec2> {
    let towers = team_towers(snapshot, team);
    let threat = Fixed::from_int(1100);
    (1..=3).find_map(|tier| {
        let &(_, _, pos) = towers.iter().find(|&&(l, t, _)| l == lane && t == tier)?;
        (living_structure_at(snapshot, team, UnitKind::Tower, Some(pos)).is_some()
            && enemy_threat_near(snapshot, team, pos, threat))
        .then_some(pos)
    })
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
            let pos = known.unit.pos;
            super::is_allied_lane_creep(known, team)
                && (line
                    .windows(2)
                    .any(|seg| within_segment(pos, seg[0], seg[1], band))
                    || (line.len() == 1 && pos.within(line[0], band))
                    || pos.within(enemy_ancient, base_band))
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

fn next_enemy_objective(snapshot: &Snapshot, team: Team, lane: u8) -> (Option<EntityId>, Vec2) {
    let enemy = team.enemy();
    let towers = team_towers(snapshot, enemy);
    for tier in 1..=3 {
        if let Some(&(_, _, pos)) = towers.iter().find(|&&(l, t, _)| l == lane && t == tier)
            && let Some(id) = living_structure_at(snapshot, enemy, UnitKind::Tower, Some(pos))
        {
            return (Some(id), pos);
        }
    }
    let enemy_idx = usize::from(enemy == Team::Dire);
    for &(l, _, pos) in snapshot.map.barracks[enemy_idx] {
        if l == lane
            && let Some(id) = living_structure_at(snapshot, enemy, UnitKind::Barracks, Some(pos))
        {
            return (Some(id), pos);
        }
    }
    for &(_, tier, pos) in towers {
        if tier == 4
            && let Some(id) = living_structure_at(snapshot, enemy, UnitKind::Tower, Some(pos))
        {
            return (Some(id), pos);
        }
    }
    let ancient_pos = snapshot.map.ancients[enemy_idx]
        .unwrap_or_else(|| bota_core::fountain_pos(snapshot.map, enemy));
    (
        living_structure_at(snapshot, enemy, UnitKind::Ancient, None),
        ancient_pos,
    )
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
