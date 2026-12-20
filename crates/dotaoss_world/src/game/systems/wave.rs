//! Waves: putting them on the map and walking them down their lane.

use dotaoss_core::{
    FLAGBEARER_CREEP, Laying, MEGA_FLAGBEARER_CREEP, MEGA_MELEE_CREEP, MEGA_RANGED_CREEP,
    MEGA_SIEGE_CREEP, MELEE_CREEP, ModFlags, ModifierKind, RANGED_CREEP, SIEGE_CREEP,
    SUPER_FLAGBEARER_CREEP, SUPER_MELEE_CREEP, SUPER_RANGED_CREEP, SUPER_SIEGE_CREEP, StructureId,
    UnitDef, WavePlan, creep_spawn_pos, latest_wave, rules, spawn_offsets, team_index, wave_at,
    wave_plan,
};
use dotaoss_proto::{CreepTier, EffectId, Team, Vec2};

use crate::game::{
    Entity, LandingBody, March, Modifier, Purpose, UnitOrder, World, advance_waypoint,
};

impl World {
    /// Puts a wave in each enabled lane when the clock calls for one, unless
    /// a cheat holds the creeps back.
    pub fn spawn_waves(&mut self) {
        if self.creeps_halted {
            return;
        }
        let Some(wave) = wave_at(self.clock(), self.schedule()) else {
            return;
        };
        self.spawn_wave(wave);
    }

    /// Puts wave `wave` in each enabled lane now.
    pub(crate) fn spawn_wave(&mut self, wave: u32) {
        let plan = wave_plan(wave);
        let lanes = self.rules.wave_lanes;
        for team in [Team::Radiant, Team::Dire] {
            for lane in lanes.iter().map(dotaoss_proto::LaneKind::index) {
                let flag_slot = self.flag_slot(plan.melee);
                let tiers = self.wave_creep_tiers(team, lane);
                let early_speed = early_creep_speed_modifier(wave, team, lane);
                self.spawn_lane_wave(team, lane, &plan, flag_slot, tiers, early_speed, wave == 1);
            }
        }
        self.settle();
    }

    /// Summons waves of upgraded lane creeps for `user`'s side across all enabled lanes,
    /// always including at least one siege creep and one flagbearer (Greater Horn of Battle, 7.42a).
    pub(crate) fn spawn_greater_horn_waves(&mut self, user: Entity, waves: u8) -> bool {
        let Some(team) = self
            .team
            .get(user)
            .copied()
            .filter(|&t| matches!(t, Team::Radiant | Team::Dire))
        else {
            return false;
        };
        if waves == 0 {
            return false;
        }
        let mut plan = wave_plan(latest_wave(self.clock(), self.schedule()).unwrap_or(1));
        plan.flagbearer = true;
        plan.siege = plan.siege.max(1);
        let tier = if self.all_enemy_barracks_down(team) {
            CreepTier::Mega
        } else {
            CreepTier::Super
        };
        let user_wire = crate::game::wire_id(user);
        let lanes = self.rules.wave_lanes;
        for wave_idx in 0..waves {
            for lane in lanes.iter().map(dotaoss_proto::LaneKind::index) {
                let flag_slot = if plan.melee == 0 {
                    0
                } else {
                    let step = wave_idx.saturating_mul(8).saturating_add(lane);
                    self.rng
                        .for_greater_horn(user_wire, self.tick, step)
                        .below(plan.melee)
                };
                self.spawn_lane_wave(team, lane, &plan, flag_slot, [tier; 3], None, false);
            }
        }
        let horn_id = dotaoss_proto::ItemId::HORN_OF_BATTLE_GREATER;
        let shared_cd =
            dotaoss_core::item_def(horn_id).map_or(30 * rules::TICKS_PER_SECOND, |d| d.cooldown);
        for seat in &mut self.seats {
            if seat.team != team {
                continue;
            }
            for stack in seat.stash.every_stack_mut() {
                if stack.id == horn_id {
                    stack.cooldown = stack.cooldown.max(shared_cd);
                }
            }
        }
        let allied_bags: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| self.team.get(e) == Some(&team) && self.inventory.contains(e))
            .collect();
        for holder in allied_bags {
            if let Some(bag) = self.inventory.get_mut(holder) {
                for stack in bag.every_stack_mut() {
                    if stack.id == horn_id {
                        stack.cooldown = stack.cooldown.max(shared_cd);
                    }
                }
            }
        }
        self.settle();
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_lane_wave(
        &mut self,
        team: Team,
        lane: u8,
        plan: &WavePlan,
        flag_slot: u32,
        tiers: [CreepTier; 3],
        early_speed: Option<dotaoss_core::DeltaModifier>,
        first_wave: bool,
    ) {
        let at = creep_spawn_pos(self.map, team, lane);
        let forward = {
            let route = &self.walked_lanes()[team_index(team)][usize::from(lane)];
            route
                .iter()
                .find(|w| !w.within(at, rules::units(rules::WAVE_FACING_LOOKAHEAD)))
                .map_or(Vec2::ZERO, |w| *w - at)
        };
        let offsets = spawn_offsets(plan, forward);
        for (index, def) in wave_tiers(plan, flag_slot, tiers).into_iter().enumerate() {
            let desired = at + offsets.get(index).copied().unwrap_or(Vec2::ZERO);
            let Some(pos) = self.place_body(LandingBody::of_def(def, team), desired) else {
                continue;
            };
            let creep = self.spawn_creep_with_next(def, team, pos, lane, plan.upgrades, 0);
            if first_wave && let Some(ai) = self.lane_ai.get_mut(creep) {
                ai.first_wave = true;
            }
            if let Some(kind) = early_speed {
                self.put_modifier(
                    creep,
                    Modifier::from_delta(kind, None, None, Some(rules::EARLY_CREEP_SPEED_TICKS)),
                );
            }
        }
    }

    /// Puts a wave of a side's lane creeps, as strong as the wave due now,
    /// at a spot: they march the lane whose route passes nearest, on from
    /// its waypoint nearest the spot.
    pub(crate) fn spawn_wave_at(&mut self, team: Team, at: Vec2) {
        let side = team_index(team);
        let lanes = self.rules.wave_lanes;
        let routes = self.walked_lanes();
        let nearest = lanes
            .iter()
            .map(dotaoss_proto::LaneKind::index)
            .flat_map(|lane| {
                routes[side][usize::from(lane)]
                    .iter()
                    .enumerate()
                    .map(move |(index, waypoint)| (waypoint.distance_squared(at), lane, index))
            })
            .min_by_key(|&(distance, lane, index)| (distance, lane, index));
        let Some((_, lane, index)) = nearest else {
            return;
        };
        let route = &self.walked_lanes()[side][usize::from(lane)];
        let forward = route.get(index + 1).map_or(Vec2::ZERO, |next| *next - at);
        let plan = wave_plan(latest_wave(self.clock(), self.schedule()).unwrap_or(1));
        let offsets = spawn_offsets(&plan, forward);
        let flag_slot = self.flag_slot(plan.melee);
        let tiers = self.wave_creep_tiers(team, lane);
        for (place, def) in wave_tiers(&plan, flag_slot, tiers).into_iter().enumerate() {
            let desired = at + offsets.get(place).copied().unwrap_or(Vec2::ZERO);
            let Some(pos) = self.place_body(LandingBody::of_def(def, team), desired) else {
                continue;
            };
            self.spawn_creep_with_next(
                def,
                team,
                pos,
                lane,
                plan.upgrades,
                u16::try_from(index).unwrap_or(u16::MAX),
            );
        }
        self.settle();
    }

    /// Which melee creep of a wave carries the flag.
    fn flag_slot(&mut self, melee: u32) -> u32 {
        if melee == 0 {
            return 0;
        }
        self.rng.global(Purpose::Wave).below(melee)
    }

    /// Returns true once every listed enemy barracks has fallen on a map that has barracks.
    fn all_enemy_barracks_down(&self, team: Team) -> bool {
        let their = match team {
            Team::Radiant => Team::Dire,
            Team::Dire => Team::Radiant,
            Team::Neutral | Team::Demo => return false,
        };
        let listed = self.map.barracks[team_index(their)];
        !listed.is_empty()
            && listed.iter().all(|&(lane, ranged, _)| {
                self.all_down(their, StructureId::Barracks { lane, ranged })
            })
    }

    /// How strong a team's wave in a lane spawns, one tier per creep kind:
    /// melee, ranged, siege.
    ///
    /// Losing a barracks strengthens the creeps marching against it: a
    /// wave's melee go super once the enemy melee barracks of its lane is
    /// down, its ranged and its siege once the enemy ranged barracks of
    /// its lane is (Liquipedia, *Siege Creep*: "when the enemy's respective
    /// Ranged Barracks are destroyed"), and everything goes mega once every
    /// enemy barracks has fallen. A map with no barracks spawns plain waves
    /// for ever.
    ///
    /// The loss counts even on a deny: Liquipedia Buildings, "Lane Creep Upgrades"
    /// and "Barracks Bounty", describe lost barracks and denial bounty separately.
    /// https://liquipedia.net/dota2/Buildings#Lane_Creep_Upgrades
    fn wave_creep_tiers(&self, team: Team, lane: u8) -> [CreepTier; 3] {
        let their = match team {
            Team::Radiant => Team::Dire,
            Team::Dire => Team::Radiant,
            Team::Neutral | Team::Demo => return [CreepTier::Normal; 3],
        };
        if self.map.barracks[team_index(their)].is_empty() {
            return [CreepTier::Normal; 3];
        }
        if self.all_enemy_barracks_down(team) {
            return [CreepTier::Mega; 3];
        }
        let melee_down = self.all_down(
            their,
            StructureId::Barracks {
                lane,
                ranged: false,
            },
        );
        let ranged_down = self.all_down(their, StructureId::Barracks { lane, ranged: true });
        let tier_of = |fallen: bool| {
            if fallen {
                CreepTier::Super
            } else {
                CreepTier::Normal
            }
        };
        [
            tier_of(melee_down),
            tier_of(ranged_down),
            tier_of(ranged_down),
        ]
    }

    /// Sends every creep where it should be walking.
    ///
    /// This is the one place a creep's order is written. What it is set on
    /// comes first, then the spot its target was last seen, and only then
    /// the route itself: back on it at the next waypoint it has not passed,
    /// never at where it left.
    pub fn march_lanes(&mut self) {
        self.walked_lanes();
        let entities = self.take_entity_snapshot();
        // March and order writes leave the inputs to time_of_day alone.
        let mut night = None;
        for entity in entities.iter().copied() {
            if self.little_friend(entity).is_some() || self.owner.contains(entity) {
                continue;
            }
            let Some(mut march) = self.march.get(entity).copied() else {
                continue;
            };
            let Some(at) = self.pos(entity) else {
                continue;
            };
            if self.build_off_lane_slow(entity, &mut march) {
                night = None;
            }
            let ai = self.lane_ai.get(entity).copied();
            let chasing = self.target_of(entity).and_then(|target| {
                let remembered = ai.and_then(|ai| ai.last_seen);
                self.sighting(entity, target, remembered).spot()
            });
            if self.clock() < self.schedule().free_aggro()
                && ai.is_some_and(|ai| !ai.aggro_unlocked)
                && self.aggroable_yet(entity)
                && let Some(slot) = self.lane_ai.get_mut(entity)
            {
                slot.aggro_unlocked = true;
            }
            let has_off_lane_chase = chasing.is_some() || ai.and_then(|ai| ai.last_seen).is_some();
            let going = chasing.or_else(|| ai.and_then(|ai| ai.last_seen));
            let going = match going {
                Some(spot) => Some(spot),
                None => {
                    let stop = self.next_lane_stop(entity, &mut march, at);
                    self.march.insert(entity, march);
                    stop
                }
            };
            if has_off_lane_chase {
                self.ensure_stats_caching_night(entity, &mut night);
            }
            let Some(going) = going else {
                continue;
            };
            self.set_order(entity, UnitOrder::AttackMove { pos: going });
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Counts one more tick of a lane creep's time off its lane, or none back in it, and settles
    /// its stats again where that moves its out-of-lane slow. Answers whether it did.
    fn build_off_lane_slow(&mut self, entity: Entity, march: &mut March) -> bool {
        let before = *march;
        march.off_lane_ticks = if self.is_lane_creep_out_of_lane(entity) {
            (march.off_lane_ticks + 1).min(rules::LANE_CREEP_OUT_OF_LANE_FULL_TICKS)
        } else {
            0
        };
        if *march == before {
            return false;
        }
        self.march.insert(entity, *march);
        let slow = rules::lane_creep_out_of_lane_slow_bp;
        if slow(march.off_lane_ticks) == slow(before.off_lane_ticks) {
            return false;
        }
        self.settle_entity_stats(entity);
        true
    }

    /// Whether `entity` is a lane creep outside its lane corridor, whatever it chases or chases
    /// none (build 6997: a creep held off its lane slows with no target, and with a hero for one),
    /// but for one near a side's tier-one safe-lane tower, where pulls apply no slow
    /// (`modifier_lane_creep_out_of_lane_slow`).
    pub(crate) fn is_lane_creep_out_of_lane(&self, entity: Entity) -> bool {
        if !self.march.contains(entity) {
            return false;
        }
        let (Some(at), Some(team), Some(lane)) = (
            self.pos(entity),
            self.team.get(entity).copied(),
            self.lane.get(entity).copied(),
        ) else {
            return false;
        };
        if !self.map.lane_corridors.is_empty() {
            return !dotaoss_core::point_in_stream_corridors(self.map.lane_corridors, at)
                && !self.near_safelane_tier_one(at);
        }
        let corridor_dist_sq = self.lane_route_distance_squared(team, lane.0, at);
        let corridor_sq = rules::units(rules::LANE_CREEP_CORRIDOR_RADIUS).squared_raw();
        corridor_dist_sq > corridor_sq && !self.near_safelane_tier_one(at)
    }

    /// Whether a spot is near either side's tier-one tower of its safe lane: the Radiant's bottom
    /// one or the Dire's top one.
    fn near_safelane_tier_one(&self, at: Vec2) -> bool {
        let radius = rules::units(rules::SAFELANE_TIER_ONE_PULL_RADIUS);
        let safe = [
            (self.map.radiant_towers, rules::LANE_BOT),
            (self.map.dire_towers, rules::LANE_TOP),
        ];
        safe.iter().any(|&(towers, safe_lane)| {
            towers
                .iter()
                .any(|&(lane, tier, pos)| lane == safe_lane && tier == 1 && at.within(pos, radius))
        })
    }

    /// How far, squared, a spot lies from a side's lane: from its walked route, led back to the
    /// spawn the side's creeps of the lane start from in its base, or else from the lane's line.
    fn lane_route_distance_squared(&self, team: Team, lane: u8, at: Vec2) -> i64 {
        let side = team_index(team);
        let lane_idx = usize::from(lane);
        if let Some(routes) = self.lane_routes.as_ref()
            && let Some(route) = routes.get(side).and_then(|s| s.get(lane_idx))
            && let Some(&first) = route.first()
        {
            let spawn = dotaoss_core::creep_spawn_pos(self.map, team, lane);
            let from_base = dotaoss_core::segment_distance_squared(at, spawn, first);
            return route
                .windows(2)
                .map(|w| dotaoss_core::segment_distance_squared(at, w[0], w[1]))
                .fold(from_base, i64::min);
        }
        let polyline = dotaoss_core::lane_polyline(self.map, lane);
        let pts = polyline.as_slice();
        if pts.is_empty() {
            return 0;
        }
        if pts.len() == 1 {
            return at.distance_squared(pts[0]);
        }
        pts.windows(2)
            .map(|w| dotaoss_core::segment_distance_squared(at, w[0], w[1]))
            .min()
            .unwrap_or(0)
    }

    /// The next waypoint of a creep's lane, with its place on the route
    /// moved up past whatever it has reached. None off any lane, or before
    /// the routes are laid.
    fn next_lane_stop(&self, entity: Entity, march: &mut March, at: Vec2) -> Option<Vec2> {
        let (team, lane) = (
            self.team.get(entity).copied()?,
            self.lane.get(entity).copied()?,
        );
        let route = &self.lane_routes.as_ref()?[team_index(team)][usize::from(lane.0)];
        if route.is_empty() {
            return None;
        }
        let room = self.collision(entity);
        let step = advance_waypoint(&self.clearance, route, usize::from(march.next), at, room);
        march.next = step as u16;
        Some(route[step])
    }
}

/// Early-game side-lane move speed modifier for waves 1..=16 (0:00 through 7:30):
/// safe lanes (Radiant Bot, Dire Top) get +30% haste; offlanes (Radiant Top, Dire Bot)
/// get -35% slow; mid lane and waves from 8:00 on get none.
fn early_creep_speed_modifier(
    wave: u32,
    team: Team,
    lane: u8,
) -> Option<dotaoss_core::DeltaModifier> {
    if wave > rules::EARLY_CREEP_SPEED_LAST_WAVE {
        return None;
    }
    let effect = match (team, lane) {
        (Team::Radiant, rules::LANE_BOT) | (Team::Dire, rules::LANE_TOP) => EffectId::CREEP_HASTE,
        (Team::Radiant, rules::LANE_TOP) | (Team::Dire, rules::LANE_BOT) => EffectId::CREEP_SLOW,
        _ => return None,
    };
    let stat = World::effect_stat(effect, &Laying::unbonused(0));
    Some(ModifierKind::stat_mod(effect, stat.delta, ModFlags::NONE))
}

/// The kinds a wave is made of, in the order they are placed.
///
/// `tiers` is how strong each kind spawns: melee (including flagbearer), ranged, siege.
fn wave_tiers(plan: &WavePlan, flag_slot: u32, tiers: [CreepTier; 3]) -> Vec<&'static UnitDef> {
    let melee_def = match tiers[0] {
        CreepTier::Normal => &MELEE_CREEP,
        CreepTier::Super => &SUPER_MELEE_CREEP,
        CreepTier::Mega => &MEGA_MELEE_CREEP,
    };
    let flagbearer_def = match tiers[0] {
        CreepTier::Normal => &FLAGBEARER_CREEP,
        CreepTier::Super => &SUPER_FLAGBEARER_CREEP,
        CreepTier::Mega => &MEGA_FLAGBEARER_CREEP,
    };
    let ranged_def = match tiers[1] {
        CreepTier::Normal => &RANGED_CREEP,
        CreepTier::Super => &SUPER_RANGED_CREEP,
        CreepTier::Mega => &MEGA_RANGED_CREEP,
    };
    let siege_def = match tiers[2] {
        CreepTier::Normal => &SIEGE_CREEP,
        CreepTier::Super => &SUPER_SIEGE_CREEP,
        CreepTier::Mega => &MEGA_SIEGE_CREEP,
    };
    let mut out = Vec::new();
    let front = plan.melee + plan.siege;
    let siege_at = front / 2;
    let mut melee_seen = 0;
    for index in 0..front {
        if index >= siege_at && index < siege_at + plan.siege {
            out.push(siege_def);
            continue;
        }
        let flagged = plan.flagbearer && melee_seen == flag_slot;
        melee_seen += 1;
        out.push(if flagged { flagbearer_def } else { melee_def });
    }
    for _ in 0..plan.ranged {
        out.push(ranged_def);
    }
    out
}
