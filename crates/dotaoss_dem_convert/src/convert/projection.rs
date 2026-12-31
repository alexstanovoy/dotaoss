//! Derived per-tick unit projection helpers matching `dotaoss_server::game::project`:
//! deny eligibility, objective readiness, standing-zone gathering, unit templates,
//! summon attribution, action phases, derived animation activity, and spatial cast events.

use dotaoss_core::{
    BarRule, UnitIdentity,
    disclosure::own_side_ability_swap,
    rules,
    visibility::{breaks_disguise, mischief_revealed_to},
};
#[cfg(feature = "viewer")]
use dotaoss_proto::ActivityView;
use dotaoss_proto::{
    AbilityId, ActionPhase, Aim, Beat, DenyEligibility, EffectId, EffectView, EntityId, EventKind,
    Fixed, ForcedPhase, ForcedView, GatheringView, HeroId, Inflictor, ItemId, NeutralId,
    ObjectiveReadiness, SceneAudience, SeenBy, SlotId, StatusFlags, Team, Tick, Ticks,
    UnitActionView, UnitKind, UnitTemplateId, UnitView, Vec2, WorldView,
};
use rustc_hash::FxHashMap;

use crate::catalogue::DOOM_SHARD_GOLEM;
use crate::convert::combat_state::RecentAimTracker;
use crate::fields::secs_to_ticks;
use crate::kit::ChannelInProgress;
use crate::map_data::classify_structure;
use crate::modifiers::UnitModifierFlags;

/// Source 2 `GameActivity_t` constants used for attack & cast animation phase detection.
const ACT_DOTA_ATTACK: i32 = 1503;
const ACT_DOTA_ATTACK2: i32 = 1504;
const ACT_DOTA_CAST_ABILITY_1: i32 = 1510;
const ACT_DOTA_CAST_ABILITY_6: i32 = 1515;

fn is_private_bar_grant(id: AbilityId) -> bool {
    dotaoss_core::ability_def(id).is_some_and(|def| {
        def.granted_by_scepter
            || def.granted_by_shard
            || matches!(
                def.bar,
                BarRule::WithUpgrade(_)
                    | BarRule::WhileEffectWithUpgrade(_, _)
                    | BarRule::WhileCompanionReady
                    | BarRule::InParentButton
            )
    })
}

/// The foreign HUD keeps native base buttons when allied buttons change to private actions.
pub(super) fn opposing_ability_bar(unit: &UnitView) -> Option<Vec<AbilityId>> {
    let native = dotaoss_core::hero_def(unit.hero?)?.abilities;
    let shown = unit.abilities.iter().map(|ability| ability.id);
    let opposing = shown.clone().filter_map(|id| {
        let base = own_side_ability_swap(id)
            .map(|(base, _)| base)
            .unwrap_or(id);
        let private_grant = native.contains(&base) && is_private_bar_grant(base);
        (!private_grant).then_some(base)
    });
    (!shown.eq(opposing.clone())).then(|| opposing.collect())
}

/// Computes `UnitView::deny` matching `dotaoss_server::World::project_deny_eligibility`.
pub(super) fn compute_deny_eligibility(
    kind: UnitKind,
    team: Team,
    hp: i32,
    max_hp: i32,
    status_bits: u32,
    effects: &[EffectView],
    untargetable: bool,
) -> Option<DenyEligibility> {
    if !matches!(team, Team::Radiant | Team::Dire) || hp <= 0 || max_hp <= 0 {
        return None;
    }
    let blocked = StatusFlags::INVULNERABLE
        | StatusFlags::OUT_OF_GAME
        | StatusFlags::UNTARGETABLE
        | StatusFlags::ETHEREAL;
    if untargetable
        || (status_bits & blocked != 0)
        || effects
            .iter()
            .any(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT)
    {
        return None;
    }
    let hp_fixed = Fixed::from_int(hp);
    let max_hp_fixed = Fixed::from_int(max_hp);
    let deniable = if kind == UnitKind::Hero {
        hero_deny_pct(status_bits, effects).is_some_and(|pct| {
            i64::from(hp_fixed.raw) * 100 < i64::from(max_hp_fixed.raw) * i64::from(pct)
        })
    } else {
        dotaoss_core::deniable(kind, hp_fixed, max_hp_fixed)
    };
    deniable.then_some(DenyEligibility::AnyAlly)
}

fn hero_deny_pct(status_bits: u32, effects: &[EffectView]) -> Option<i32> {
    let debuff_immune = status_bits & StatusFlags::DEBUFF_IMMUNE != 0;
    effects
        .iter()
        .filter_map(|effect| match effect.id {
            EffectId::QOP_SHADOW_STRIKE if !debuff_immune => Some(rules::SHADOW_STRIKE_DENY_HP_PCT),
            EffectId::VENOMANCER_VENOMOUS_GALE if !debuff_immune => Some(25),
            _ => None,
        })
        .max()
}

/// Tracks Shrine of Wisdom charge readiness across the 7:00 cadence and activations.
#[derive(Default)]
pub(super) struct ShrineReadinessTracker {
    prev_activations: u32,
    ready: FxHashMap<EntityId, bool>,
}

impl ShrineReadinessTracker {
    /// Advances clock-driven Shrine activations for all live shrines on the current tick.
    pub(super) fn sync_clock(
        &mut self,
        dotaoss_tick: u32,
        schedule: rules::Schedule,
        shrine_ids: &[EntityId],
    ) {
        let activations = dotaoss_core::shrine_activations(dotaoss_tick, schedule);
        let activated_now = activations > self.prev_activations;
        if activated_now {
            self.prev_activations = activations;
        }
        for &id in shrine_ids {
            let entry = self.ready.entry(id).or_insert(activations > 0);
            if activated_now {
                *entry = true;
            }
        }
    }

    pub(super) fn is_ready(&self, shrine: EntityId) -> bool {
        self.ready.get(&shrine).copied().unwrap_or(false)
    }

    pub(super) fn mark_consumed(&mut self, shrine: EntityId) {
        self.ready.insert(shrine, false);
    }
}

/// Computes `UnitView::objective_ready` for Shrines, Outposts, Watchers, and Twin Gates.
pub(super) fn compute_objective_ready(
    unit: &UnitView,
    dotaoss_tick: u32,
    schedule: rules::Schedule,
    shrine_ready: bool,
    live_twin_gates: usize,
) -> Option<ObjectiveReadiness> {
    let objectives_open = dotaoss_tick >= schedule.horn + dotaoss_core::OBJECTIVES_OPEN_AFTER_HORN;
    match unit.kind {
        UnitKind::Shrine => Some(ObjectiveReadiness {
            radiant: shrine_ready,
            dire: shrine_ready,
        }),
        UnitKind::Outpost => {
            let guarded = unit.effects.iter().any(|e| e.id == EffectId::CAPTURE_GUARD);
            let open = objectives_open && !guarded;
            Some(ObjectiveReadiness {
                radiant: open && unit.team != Team::Radiant,
                dire: open && unit.team != Team::Dire,
            })
        }
        UnitKind::Watcher => {
            let lamp_off = unit.effects.iter().any(|e| e.id == EffectId::LAMP_OFF);
            let open = objectives_open && !lamp_off;
            Some(ObjectiveReadiness {
                radiant: open && unit.lit_for != Some(Team::Radiant),
                dire: open && unit.lit_for != Some(Team::Dire),
            })
        }
        UnitKind::TwinGate => {
            if matches!(unit.team, Team::Radiant | Team::Dire) {
                Some(ObjectiveReadiness {
                    radiant: unit.team == Team::Radiant,
                    dire: unit.team == Team::Dire,
                })
            } else {
                let ready = live_twin_gates >= 2;
                Some(ObjectiveReadiness {
                    radiant: ready,
                    dire: ready,
                })
            }
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Default)]
struct ZoneState {
    side: Option<Team>,
    progress: u32,
    /// Lotuses plucked in a row by heroes that have not left the pool since.
    streak: usize,
}

/// Who stands in an objective's radius and can work it, by side: `[Radiant, Dire]`.
fn standing_in(
    units: &[UnitView],
    at: Vec2,
    radius: i32,
    counts: impl Fn(&UnitView) -> bool,
) -> [bool; 2] {
    [Team::Radiant, Team::Dire].map(|side| {
        units.iter().any(|unit| {
            unit.team == side
                && unit.kind == UnitKind::Hero
                && !unit.is_illusion
                && unit.hp > 0
                && unit.statuses.bits & StatusFlags::OUT_OF_GAME == 0
                && unit.pos.within(at, Fixed::from_int(radius))
                && counts(unit)
        })
    })
}

/// Tracks standing-zone countdowns for Shrines of Wisdom and Lotus Pools matching `dotaoss_server`.
#[derive(Default)]
pub(super) struct GatheringTracker {
    zones: FxHashMap<EntityId, ZoneState>,
}

impl GatheringTracker {
    pub(super) fn reset(&mut self, unit: EntityId) {
        self.zones.remove(&unit);
    }

    /// Advances standing-zone progress by `dt_ticks` and writes `UnitView::gathering` on
    /// active Shrines and non-empty Lotus Pools. `pools` and `events` tell what this tick has
    /// already grown and plucked.
    pub(super) fn step_and_project(
        &mut self,
        units: &mut [UnitView],
        pools: &[dotaoss_proto::PoolView],
        lotus_tier: dotaoss_proto::LotusTier,
        events: &[EventKind],
        dt_ticks: u32,
    ) {
        for index in 0..units.len() {
            let gathering = self.step(
                units,
                &units[index],
                pools,
                lotus_tier,
                events,
                dt_ticks.clamp(1, 30),
            );
            units[index].gathering = gathering;
        }
    }

    fn step(
        &mut self,
        units: &[UnitView],
        objective: &UnitView,
        pools: &[dotaoss_proto::PoolView],
        lotus_tier: dotaoss_proto::LotusTier,
        events: &[EventKind],
        step: u32,
    ) -> Option<GatheringView> {
        let (id, at) = (objective.id, objective.pos);
        let present = match objective.kind {
            UnitKind::Shrine => objective
                .objective_ready
                .is_some_and(|ready| ready.radiant || ready.dire)
                .then(|| standing_in(units, at, dotaoss_core::SHRINE_RADIUS, |_| true)),
            UnitKind::LotusPool => pools
                .iter()
                .find(|pool| pool.id == id && pool.lotuses > 0)
                .map(|_| {
                    let lotus = dotaoss_core::lotus_item(lotus_tier);
                    let stack_limit = dotaoss_core::item_def(lotus).map_or(0, |d| d.stack_limit);
                    standing_in(units, at, dotaoss_core::POOL_RADIUS, |hero| {
                        let owner = hero.owner.unwrap_or(SlotId::of::<0>());
                        hero.items.iter().any(|slot| match slot {
                            None => true,
                            Some(item) => {
                                let charges = item.charges.unwrap_or(1);
                                item.id == lotus
                                    && item.owner == owner
                                    && !item.own.is_some_and(|own| own.selling)
                                    && stack_limit > 0
                                    && charges > 0
                                    && charges < stack_limit
                            }
                        })
                    })
                }),
            _ => None,
        };
        let Some(present) = present else {
            self.zones.remove(&id);
            return None;
        };
        let zone = self.zones.entry(id).or_default();
        let plucked = events
            .iter()
            .filter(|event| matches!(event, EventKind::LotusPlucked { pool, .. } if *pool == id))
            .count();
        zone.streak = if present == [false; 2] {
            0
        } else {
            (zone.streak + plucked).min(dotaoss_core::PLUCK_TICKS.len() - 1)
        };
        if plucked > 0 {
            zone.side = None;
            zone.progress = 0;
            return None;
        }
        let ticks = if objective.kind == UnitKind::Shrine {
            dotaoss_core::SHRINE_COUNTDOWN_TICKS
        } else {
            dotaoss_core::PLUCK_TICKS[zone.streak]
        };
        match present {
            [true, true] => zone.progress = zone.progress.saturating_sub(2 * step),
            [false, false] => zone.progress = zone.progress.saturating_sub(step),
            [radiant, _] => {
                zone.side = Some(if radiant { Team::Radiant } else { Team::Dire });
                zone.progress = (zone.progress + step).min(ticks);
            }
        }
        if zone.progress == 0 {
            zone.side = None;
        }
        zone.side.map(|side| GatheringView {
            side,
            progress: Ticks::new(zone.progress),
            ticks: Ticks::new(ticks),
        })
    }
}

/// Resolves a unit's `UnitTemplateId` from Source 2 NPC name and `dotaoss_core` catalogues.
pub(super) fn resolve_unit_template(
    npc_name: Option<&str>,
    kind: UnitKind,
    hero: Option<HeroId>,
    neutral: Option<NeutralId>,
    team: Team,
    pos: Vec2,
) -> Option<UnitTemplateId> {
    if kind == UnitKind::Fountain {
        return dotaoss_core::template_key(dotaoss_core::fountain_of(team), team)
            .and_then(UnitTemplateId::of_key);
    }
    if let Some(name) = npc_name
        && let Some(id) = resolve_npc_template_key(name)
    {
        return Some(id);
    }
    if let Some(hid) = hero
        && let Some(def) = dotaoss_core::hero_def(hid)
        && let Some(id) = UnitTemplateId::of_key(def.key)
    {
        return Some(id);
    }
    if matches!(kind, UnitKind::Tower | UnitKind::Barracks) {
        let (lane, tier, ranged) = classify_structure(team, kind, pos);
        let key = match kind {
            UnitKind::Tower => dotaoss_core::tower_key(team, lane.unwrap_or(0), tier.unwrap_or(1)),
            UnitKind::Barracks => {
                dotaoss_core::barracks_key(team, lane.unwrap_or(0), ranged.unwrap_or(false))
            }
            _ => None,
        };
        if let Some(id) = key.and_then(UnitTemplateId::of_key) {
            return Some(id);
        }
    }
    let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let identity = UnitIdentity {
        kind,
        hero,
        neutral,
        team,
        pos,
    };
    dotaoss_core::unit_definition(map, identity)
        .and_then(|def| dotaoss_core::template_key(def, team))
        .and_then(UnitTemplateId::of_key)
}

/// Resolves `UnitView::summoned_by` for non-illusion summons and wards.
///
/// Matches `dotaoss_server::World::tell_unit_spawned`: illusions never populate `summoned_by`
/// so enemy views cannot infer illusion identity from summon metadata.
pub(super) fn resolve_summoned_by(
    kind: UnitKind,
    class_name: &str,
    npc_name: Option<&str>,
    is_illusion: bool,
    modifier_inflictor: Option<Inflictor>,
) -> Option<Inflictor> {
    if is_illusion {
        return None;
    }
    if let Some(inf) = modifier_inflictor {
        return Some(inf);
    }
    match kind {
        UnitKind::Ward => return Some(Inflictor::Item(ItemId::OBSERVER_WARD)),
        UnitKind::WardSentry => return Some(Inflictor::Item(ItemId::SENTRY_WARD)),
        _ => {}
    }
    let npc = npc_name.unwrap_or_default();
    if class_name == "CDOTA_Unit_SpiritBear" || npc.starts_with("npc_dota_lone_druid_bear") {
        return Some(Inflictor::Ability(AbilityId::SPIRIT_BEAR));
    }
    if class_name == "CDOTA_Unit_VisageFamiliar" || npc.starts_with("npc_dota_visage_familiar") {
        return Some(Inflictor::Ability(AbilityId::SUMMON_FAMILIARS));
    }
    if class_name == "CDOTA_BaseNPC_Warlock_Golem" || npc.starts_with("npc_dota_warlock_golem") {
        return Some(Inflictor::Ability(AbilityId::CHAOTIC_OFFERING));
    }
    if class_name == "CDOTA_BaseNPC_Venomancer_PlagueWard"
        || npc.starts_with("npc_dota_venomancer_plague_ward")
    {
        return Some(Inflictor::Ability(AbilityId::PLAGUE_WARD));
    }
    if class_name == "CDOTA_BaseNPC_ShadowShaman_SerpentWard"
        || npc.starts_with("npc_dota_shadow_shaman_ward")
    {
        return Some(Inflictor::Ability(AbilityId::MASS_SERPENT_WARD));
    }
    if class_name == "CDOTA_BaseNPC_Invoker_Forged_Spirit"
        || npc == "npc_dota_invoker_forged_spirit"
    {
        return Some(Inflictor::Ability(AbilityId::FORGE_SPIRIT));
    }
    if class_name == "CDOTA_Unit_Undying_Tombstone" || npc.starts_with("npc_dota_unit_tombstone") {
        return Some(Inflictor::Ability(AbilityId::TOMBSTONE));
    }
    None
}

#[derive(Clone, Copy, Default)]
struct UnitPhaseMemory {
    windup_start_tick: Option<u32>,
    cast_backswing_start_tick: Option<u32>,
}

/// Tracks per-entity attack windup & cast backswing onset ticks for `UnitView::action`.
#[derive(Default)]
pub(super) struct ActionPhaseTracker {
    by_entity: FxHashMap<EntityId, UnitPhaseMemory>,
}

impl ActionPhaseTracker {
    #[allow(
        clippy::too_many_arguments,
        clippy::float_arithmetic,
        reason = "deriving action phase from Source 2 network activity and attack/cast timing"
    )]
    pub(super) fn derive(
        &mut self,
        entity: EntityId,
        dotaoss_tick: u32,
        now_secs: f32,
        cast: Option<&crate::kit::CastInProgress>,
        channel: Option<ChannelInProgress>,
        item_channel_elapsed: Option<u32>,
        active_item_id: Option<ItemId>,
        network_activity: Option<i32>,
        last_attack_time: Option<f32>,
        attack_point_ms: u32,
        attack_time_ms: u32,
    ) -> Option<UnitActionView> {
        let mem = self.by_entity.entry(entity).or_default();
        if let Some(ch) = channel {
            mem.windup_start_tick = None;
            mem.cast_backswing_start_tick = None;
            let began = Tick::new(dotaoss_tick.saturating_sub(ch.elapsed.count()));
            return Some(UnitActionView {
                began,
                phase: ActionPhase::Channel,
                phase_zero: Beat::at(began),
                inflictor: Some(Inflictor::Ability(ch.ability)),
            });
        }
        if let Some(elapsed) = item_channel_elapsed {
            mem.windup_start_tick = None;
            mem.cast_backswing_start_tick = None;
            let began = Tick::new(dotaoss_tick.saturating_sub(elapsed));
            return Some(UnitActionView {
                began,
                phase: ActionPhase::Channel,
                phase_zero: Beat::at(began),
                inflictor: active_item_id.map(Inflictor::Item),
            });
        }
        if let Some(cast) = cast {
            mem.windup_start_tick = None;
            mem.cast_backswing_start_tick = None;
            let elapsed = cast.elapsed.unwrap_or(0);
            let began = Tick::new(dotaoss_tick.saturating_sub(elapsed));
            return Some(UnitActionView {
                began,
                phase: ActionPhase::CastPoint,
                phase_zero: Beat::at(began),
                inflictor: cast
                    .ability
                    .map(Inflictor::Ability)
                    .or_else(|| active_item_id.map(Inflictor::Item)),
            });
        }
        let act = network_activity.unwrap_or(0);
        if matches!(act, ACT_DOTA_ATTACK | ACT_DOTA_ATTACK2) {
            mem.cast_backswing_start_tick = None;
            let point_secs = (attack_point_ms as f32).max(1.0) / 1000.0;
            let total_secs = (attack_time_ms as f32).max(attack_point_ms as f32 + 50.0) / 1000.0;
            let backswing_secs = (total_secs - point_secs).clamp(0.05, 1.5);
            if let Some(lat) = last_attack_time
                && lat > 0.0
                && now_secs >= lat
                && (now_secs - lat) < backswing_secs
            {
                mem.windup_start_tick = None;
                let elapsed = secs_to_ticks(now_secs - lat);
                let began = Tick::new(dotaoss_tick.saturating_sub(elapsed));
                return Some(UnitActionView {
                    began,
                    phase: ActionPhase::AttackBackswing,
                    phase_zero: Beat::at(began),
                    inflictor: None,
                });
            }
            let start = *mem.windup_start_tick.get_or_insert(dotaoss_tick);
            let max_windup = (attack_point_ms.saturating_mul(rules::TICKS_PER_SECOND))
                .div_ceil(1000)
                .max(1);
            let elapsed = dotaoss_tick.saturating_sub(start).min(max_windup);
            let began = Tick::new(dotaoss_tick.saturating_sub(elapsed));
            return Some(UnitActionView {
                began,
                phase: ActionPhase::AttackWindup,
                phase_zero: Beat::at(began),
                inflictor: None,
            });
        }
        mem.windup_start_tick = None;
        if (ACT_DOTA_CAST_ABILITY_1..=ACT_DOTA_CAST_ABILITY_6).contains(&act) {
            let start = *mem.cast_backswing_start_tick.get_or_insert(dotaoss_tick);
            let elapsed = dotaoss_tick.saturating_sub(start).min(60);
            let began = Tick::new(dotaoss_tick.saturating_sub(elapsed));
            return Some(UnitActionView {
                began,
                phase: ActionPhase::CastBackswing,
                phase_zero: Beat::at(began),
                inflictor: None,
            });
        }
        mem.cast_backswing_start_tick = None;
        None
    }

    pub(super) fn retain_live(
        &mut self,
        live: &rustc_hash::FxHashMap<u32, (EntityId, (f64, f64), usize)>,
    ) {
        self.by_entity.retain(|id, _| {
            live.get(&id.index())
                .is_some_and(|(current, _, _)| current == id)
        });
    }
}

/// Derives `UnitView::activity` matching `dotaoss_server::World::project_activity`.
#[cfg(feature = "viewer")]
#[allow(clippy::too_many_arguments)]
pub(super) fn derive_unit_activity(
    kind: UnitKind,
    hero: Option<HeroId>,
    neutral: Option<NeutralId>,
    team: Team,
    pos: Vec2,
    move_speed: Fixed,
    moving: bool,
    hasted: bool,
    flies: bool,
    action: Option<UnitActionView>,
    attack_speed: Fixed,
    cast_speed: crate::derived_stats::CastSpeed,
) -> ActivityView {
    let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let base_move_speed = dotaoss_core::unit_definition(
        map,
        UnitIdentity {
            kind,
            hero,
            neutral,
            team,
            pos,
        },
    )
    .map_or(0, |def| def.move_speed);
    let min_as = Fixed::from_int(rules::MIN_ATTACK_SPEED);
    let max_as = Fixed::from_int(rules::MAX_ATTACK_SPEED);

    dotaoss_core::derive_activity(dotaoss_core::ActivityFacts {
        move_speed,
        base_move_speed,
        moving,
        hasted,
        flies,
        move_speed_modifiers: dotaoss_core::move_speed_activity_modifiers(hero, kind),
        action_phase: action.map(|a| a.phase),
        attack_speed: attack_speed.clamp(min_as, max_as),
        cast_speed_pct: cast_speed.speed_pct,
        cast_time_reduction_pct: cast_speed.time_cut_pct,
    })
}

/// Normalizes versioned or variant Source 2 NPC keys to registry `UnitTemplateId` entries.
pub(super) fn resolve_npc_template_key(name: &str) -> Option<UnitTemplateId> {
    if let Some(id) = UnitTemplateId::of_key(name) {
        return Some(id);
    }
    if name.starts_with("dota_") {
        let prefixed = format!("npc_{name}");
        if let Some(id) = UnitTemplateId::of_key(&prefixed) {
            return Some(id);
        }
    }
    // Strip trailing level suffixes (`_1`..`_4` or trailing digits, e.g. `npc_dota_venomancer_plague_ward_3`).
    let stripped = name
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_end_matches('_');
    if !stripped.is_empty() && stripped != name {
        if let Some(id) = UnitTemplateId::of_key(stripped) {
            return Some(id);
        }
        let with_one = format!("{stripped}1");
        if let Some(id) = UnitTemplateId::of_key(&with_one) {
            return Some(id);
        }
        let with_u_one = format!("{stripped}_1");
        if let Some(id) = UnitTemplateId::of_key(&with_u_one) {
            return Some(id);
        }
    }
    let normalized = if name == DOOM_SHARD_GOLEM {
        Some("npc_dota_hero_doom_bringer")
    } else if name.contains("eidolon") {
        Some("npc_dota_eidolon")
    } else if name.contains("undying_zombie") {
        Some("npc_dota_unit_undying_zombie")
    } else if name.contains("treant") && name.contains("furion") {
        Some("npc_dota_furion_treant")
    } else if name.contains("plague_ward") {
        Some("npc_dota_venomancer_plague_ward")
    } else if name.contains("beastmaster_boar") {
        Some("npc_dota_beastmaster_boar")
    } else if name.contains("beastmaster_hawk") {
        Some("npc_dota_beastmaster_hawk")
    } else if name.contains("techies") && name.contains("mine") {
        Some("npc_dota_techies_land_mine")
    } else {
        None
    };
    normalized.and_then(UnitTemplateId::of_key)
}

fn parabolic_arc_height(peak_units: i32, total_ticks: u32, left_ticks: u32) -> Fixed {
    if peak_units <= 0 {
        return Fixed::ZERO;
    }
    let total = i128::from(total_ticks.max(1));
    let left = i128::from(left_ticks).clamp(1, total);
    let done = (total - left).max(1);
    let peak = i128::from(peak_units) * i128::from(Fixed::ONE.raw);
    let raw = (4 * peak * done * left / (total * total)).clamp(1, peak) as i32;
    Fixed { raw }
}

fn timed_arc_view(
    ability: AbilityId,
    peak: i32,
    default_ticks: u32,
    time: Option<dotaoss_proto::CooldownView>,
) -> ForcedView {
    let total = time
        .map(|t| t.total.count())
        .unwrap_or(default_ticks)
        .max(1);
    let left = time.map(|t| t.left.count()).unwrap_or(1).clamp(1, total);
    ForcedView {
        phase: ForcedPhase::Airborne,
        height: parabolic_arc_height(peak, total, left),
        inflictor: Some(Inflictor::Ability(ability)),
    }
}

fn effect_forced_arc(held: &EffectView) -> Option<ForcedView> {
    if let dotaoss_core::Spell::Cast {
        act: dotaoss_core::Act::Grab(spec),
        ..
    } = dotaoss_core::NeutralAbility::GrabAndThrow.spell()
    {
        let grab_id = dotaoss_core::NeutralAbility::GrabAndThrow.id();
        if held.id == spec.grabbed_effect {
            return Some(ForcedView {
                phase: ForcedPhase::Held,
                height: Fixed::ZERO,
                inflictor: Some(Inflictor::Ability(grab_id)),
            });
        }
        if held.id == spec.thrown_effect {
            return Some(timed_arc_view(grab_id, spec.height, spec.flight, held.time));
        }
    }
    let (ability, peak, default_ticks) = match held.id {
        EffectId::POUNCE => (AbilityId::POUNCE, dotaoss_core::POUNCE_FORCED_HEIGHT, 15),
        EffectId::ENCHANT_TOTEM_LEAP => (
            AbilityId::ENCHANT_TOTEM,
            dotaoss_core::ENCHANT_TOTEM_FORCED_HEIGHT,
            dotaoss_core::ENCHANT_TOTEM_LEAP_TOTAL_TICKS,
        ),
        EffectId::MARCI_DISPOSE_MOTION => (
            AbilityId::MARCI_DISPOSE,
            dotaoss_core::MARCI_FORCED_HEIGHT,
            15,
        ),
        EffectId::TUSK_WALRUS_KICK_AIR => (AbilityId::WALRUS_KICK, 0, 15),
        EffectId::BUNNY_HOP => (AbilityId::BUNNY_HOP, 0, 12),
        _ => return None,
    };
    Some(timed_arc_view(ability, peak, default_ticks, held.time))
}

#[allow(
    clippy::float_arithmetic,
    reason = "computing remaining duration from Source 2 float modifier timestamps"
)]
fn forced_arc_candidate(
    effects: &[EffectView],
    mod_flags: UnitModifierFlags,
    now_secs: f32,
    push_inflictor: Option<Inflictor>,
) -> Option<ForcedView> {
    if let Some(arc) = effects.iter().find_map(effect_forced_arc) {
        return Some(arc);
    }
    let (ability, creation_time, duration) = if let Some(airborne) = mod_flags.forced_airborne {
        airborne
    } else {
        let (_, creation_time, duration) = mod_flags.shoved?;
        match push_inflictor? {
            Inflictor::Ability(ability) => (ability, creation_time, duration),
            inflictor => return Some(pushed_by(inflictor)),
        }
    };
    let airborne = ForcedPhase::Airborne;
    let Some(bounds) = dotaoss_core::forced_movement_bounds(ability, airborne, false) else {
        return Some(pushed_by(Inflictor::Ability(ability)));
    };
    let dur_secs = if duration.is_finite() && duration > 0.0 {
        duration
    } else {
        0.5
    };
    let rem_secs = (creation_time + dur_secs - now_secs).max(0.0);
    let total = secs_to_ticks(dur_secs).max(1);
    let left = secs_to_ticks(rem_secs).clamp(1, total);
    Some(ForcedView {
        phase: ForcedPhase::Airborne,
        height: parabolic_arc_height(bounds.max_height, total, left),
        inflictor: Some(Inflictor::Ability(ability)),
    })
}

/// Moved along the ground, as whatever no ability lifts its unit with is told.
fn pushed_by(inflictor: Inflictor) -> ForcedView {
    ForcedView {
        phase: ForcedPhase::Pushed,
        height: Fixed::ZERO,
        inflictor: Some(inflictor),
    }
}

/// Derives `UnitView::forced` for cyclones, Force Staff pushes, and airborne/knockback
/// displacements, strictly bounded by `dotaoss_core::forced_movement_bounds`.
pub(super) fn derive_forced_view(
    status_bits: u32,
    now_secs: f32,
    effects: &[EffectView],
    mod_flags: UnitModifierFlags,
    push_inflictor: Option<Inflictor>,
) -> Option<ForcedView> {
    let has_cyclone = effects.iter().any(|e| dotaoss_core::lifts_as_cyclone(e.id));
    let candidate = if let Some(held) = effects
        .iter()
        .find(|e| dotaoss_core::lifts_as_cyclone(e.id))
    {
        let total = held.time.map(|t| t.total.count()).unwrap_or(1).max(1);
        let left = held
            .time
            .map(|t| t.left.count())
            .unwrap_or(1)
            .clamp(1, total);
        let elapsed = total.saturating_sub(left).max(1);
        let ramp = (total / 4).clamp(1, 9);
        let progress = elapsed.min(left).min(ramp);
        let raw = (i64::from(dotaoss_core::CYCLONE_FORCED_HEIGHT)
            * i64::from(Fixed::ONE.raw)
            * i64::from(progress)
            / i64::from(ramp))
        .clamp(0, i64::from(i32::MAX)) as i32;
        Some(ForcedView {
            phase: ForcedPhase::Airborne,
            height: Fixed { raw },
            inflictor: held.inflictor,
        })
    } else if mod_flags.forced_pushed {
        let item = push_inflictor.filter(|by| matches!(by, Inflictor::Item(_)));
        Some(pushed_by(
            item.unwrap_or(Inflictor::Item(ItemId::FORCE_STAFF)),
        ))
    } else {
        forced_arc_candidate(effects, mod_flags, now_secs, push_inflictor)
    };

    let forced = candidate?;
    let ability = match forced.inflictor {
        Some(Inflictor::Ability(ability)) => ability,
        _ => AbilityId(0),
    };
    let bounds = dotaoss_core::forced_movement_bounds(ability, forced.phase, has_cyclone)?;
    if forced.height < Fixed::ZERO
        || forced.height > Fixed::from_int(bounds.max_height)
        || (bounds.needs_stun && status_bits & StatusFlags::STUNNED == 0)
    {
        return None;
    }
    Some(forced)
}

/// Links each controlled infested host (`EffectId::INFEST_EFFECT`) back to its rider's
/// `UnitView::host` field and finalizes cross-unit projections (deny eligibility, objective
/// readiness for team Twin Gates and active Outpost captures, and summon activity rates).
pub(super) fn populate_control_hosts(units: &mut [UnitView]) {
    let mut rider_hosts: Vec<(EntityId, EntityId)> = Vec::new();
    for host in units.iter() {
        let controlled_creep = !matches!(host.kind, UnitKind::Hero | UnitKind::CreepHero)
            && (dotaoss_core::kind_def(host.kind).creep || host.kind == UnitKind::Summon);
        if !controlled_creep {
            continue;
        }
        for effect in &host.effects {
            if effect.id == EffectId::INFEST_EFFECT
                && let Some(rider) = effect.caster
                && rider != host.id
            {
                rider_hosts.push((rider, host.id));
            }
        }
    }
    for (rider, host_id) in rider_hosts {
        if let Some(unit) = units.iter_mut().find(|u| u.id == rider) {
            unit.host = Some(host_id);
        }
    }
    finalize_objective_readiness(units);
    finalize_deny_eligibility(units);
    #[cfg(feature = "viewer")]
    finalize_summon_activity_rates(units);
}

fn finalize_objective_readiness(units: &mut [UnitView]) {
    let mut team_gates = [0usize; 2];
    let mut channelers: Vec<(Team, Vec2, Fixed)> = Vec::new();
    for u in units.iter() {
        if u.hp <= 0 {
            continue;
        }
        if u.kind == UnitKind::TwinGate {
            match u.team {
                Team::Radiant => team_gates[0] += 1,
                Team::Dire => team_gates[1] += 1,
                _ => {}
            }
        }
        if matches!(u.team, Team::Radiant | Team::Dire)
            && u.action.is_some_and(|a| {
                a.phase == ActionPhase::Channel
                    && a.inflictor == Some(Inflictor::Ability(AbilityId::CAPTURE))
            })
        {
            channelers.push((u.team, u.pos, u.collision));
        }
    }

    let mut capturing_outposts: Vec<(EntityId, Team)> = Vec::new();
    if !channelers.is_empty() {
        let base_reach =
            rules::units(dotaoss_core::CAPTURE_RANGE) + rules::units(rules::ATTACK_RANGE_LEEWAY);
        for &(team, pos, hull) in &channelers {
            let nearest = units
                .iter()
                .filter(|u| {
                    u.kind == UnitKind::Outpost
                        && u.hp > 0
                        && u.team != team
                        && u.pos.within(pos, base_reach + hull + u.collision)
                })
                .min_by_key(|u| super::dist_sq_vec2(u.pos, pos));
            if let Some(outpost) = nearest {
                capturing_outposts.push((outpost.id, team));
            }
        }
    }

    for u in units.iter_mut() {
        if u.kind == UnitKind::TwinGate && matches!(u.team, Team::Radiant | Team::Dire) {
            let side = usize::from(u.team == Team::Dire);
            let ready = team_gates[side] >= 2;
            u.objective_ready = Some(ObjectiveReadiness {
                radiant: ready && u.team == Team::Radiant,
                dire: ready && u.team == Team::Dire,
            });
        } else if u.kind == UnitKind::Outpost
            && let Some(ready) = u.objective_ready.as_mut()
        {
            for &(outpost_id, capturer_team) in &capturing_outposts {
                if outpost_id == u.id {
                    if capturer_team == Team::Radiant {
                        ready.dire = false;
                    } else if capturer_team == Team::Dire {
                        ready.radiant = false;
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct DenyIssuer {
    id: EntityId,
    slot: Option<SlotId>,
    is_primary_hero: bool,
    can_attack_ethereal: bool,
    blocked_structures: bool,
    feast_deny_pct: Option<i32>,
}

fn learned_ability_level(unit: &UnitView, id: AbilityId) -> u8 {
    unit.abilities
        .iter()
        .chain(unit.hidden_abilities().iter())
        .find(|ab| ab.id == id)
        .and_then(|ab| ab.level)
        .unwrap_or(0)
}

pub(super) fn unit_can_attack_ethereal(unit: &UnitView) -> bool {
    if unit
        .effects
        .iter()
        .any(|e| e.id == EffectId::PIERCE_THE_VEIL)
    {
        return true;
    }
    if unit.is_illusion || learned_ability_level(unit, AbilityId::PIERCE_THE_VEIL) == 0 {
        return false;
    }
    let broken = unit.statuses.bits & StatusFlags::BROKEN != 0;
    !broken || dotaoss_core::ability_def(AbilityId::PIERCE_THE_VEIL).is_none_or(|d| !d.breakable)
}

fn unit_feast_deny_pct(unit: &UnitView) -> Option<i32> {
    if unit.is_illusion || unit.statuses.bits & StatusFlags::BROKEN != 0 {
        return None;
    }
    let level = learned_ability_level(unit, AbilityId::FEAST);
    if level == 0 {
        return None;
    }
    let values = dotaoss_core::heroes::life_stealer::data::LIFE_STEALER_FEAST_V
        .creep_deny_percent
        .value
        .levels;
    let idx = usize::from(level - 1).min(values.len().saturating_sub(1));
    values.get(idx).map(|v| v.int())
}

struct DenyTeamScan {
    issuers: [Vec<DenyIssuer>; 2],
    restricted_structures: [Vec<EntityId>; 2],
    has_feast_above_base: [bool; 2],
}

fn scan_deny_issuers(units: &[UnitView]) -> DenyTeamScan {
    let mut scan = DenyTeamScan {
        issuers: [Vec::new(), Vec::new()],
        restricted_structures: [Vec::new(), Vec::new()],
        has_feast_above_base: [false; 2],
    };
    for u in units {
        if u.hp <= 0 {
            continue;
        }
        let side = match u.team {
            Team::Radiant => 0,
            Team::Dire => 1,
            _ => continue,
        };
        let blocked_structures = u.effects.iter().any(|e| e.id == EffectId::PIERCE_THE_VEIL);
        if blocked_structures {
            scan.restricted_structures[side].push(u.id);
        }
        if u.kind != UnitKind::Courier && u.owner.is_some() {
            let feast_deny_pct = unit_feast_deny_pct(u);
            if feast_deny_pct.is_some_and(|pct| pct > rules::DENY_HP_PCT) {
                scan.has_feast_above_base[side] = true;
            }
            scan.issuers[side].push(DenyIssuer {
                id: u.id,
                slot: u.owner,
                is_primary_hero: u.kind == UnitKind::Hero && !u.is_illusion,
                can_attack_ethereal: unit_can_attack_ethereal(u),
                blocked_structures,
                feast_deny_pct,
            });
        }
    }
    scan
}

fn resolve_special_deny(
    u: &UnitView,
    side: usize,
    scan: &DenyTeamScan,
) -> Option<Option<DenyEligibility>> {
    const HARD_BLOCKED: u32 =
        StatusFlags::INVULNERABLE | StatusFlags::OUT_OF_GAME | StatusFlags::UNTARGETABLE;
    if u.hp <= 0
        || u.max_hp <= 0
        || u.statuses.bits & HARD_BLOCKED != 0
        || u.effects
            .iter()
            .any(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT)
    {
        return None;
    }
    let is_power_cog = u.template.and_then(|id| id.key()) == Some("npc_dota_rattletrap_cog");
    let is_ethereal = u.statuses.bits & StatusFlags::ETHEREAL != 0;
    let is_structure = dotaoss_core::kind_def(u.kind).structure;
    let structure_restricted = is_structure
        && scan.restricted_structures[side]
            .iter()
            .any(|&ally| ally != u.id);
    let is_lane_creep = dotaoss_core::kind_def(u.kind).lane_creep;
    let base_deniable = if u.kind == UnitKind::Hero {
        hero_deny_pct(u.statuses.bits, &u.effects)
            .is_some_and(|pct| i64::from(u.hp) * 100 < i64::from(u.max_hp) * i64::from(pct))
    } else {
        dotaoss_core::deniable(u.kind, Fixed::from_int(u.hp), Fixed::from_int(u.max_hp))
    };
    if !is_ethereal && base_deniable && u.deny().is_none() {
        return None;
    }
    let needs_only = (base_deniable && (is_ethereal || structure_restricted))
        || is_power_cog
        || (is_lane_creep && scan.has_feast_above_base[side]);
    if !needs_only || (base_deniable && !is_ethereal && !structure_restricted) {
        return None;
    }
    let cog_owner = is_power_cog.then(|| {
        u.effects.iter().find_map(|e| e.caster).or_else(|| {
            scan.issuers[side]
                .iter()
                .find(|issuer| issuer.is_primary_hero && issuer.slot == u.owner)
                .map(|issuer| issuer.id)
        })
    });
    let mut allowed: Vec<EntityId> = scan.issuers[side]
        .iter()
        .filter(|issuer| {
            issuer.id != u.id
                && (!is_ethereal || issuer.can_attack_ethereal)
                && !(is_structure && issuer.blocked_structures)
                && (base_deniable
                    || cog_owner.flatten() == Some(issuer.id)
                    || (is_lane_creep
                        && issuer.feast_deny_pct.is_some_and(|pct| {
                            i64::from(u.hp) * 100 < i64::from(u.max_hp) * i64::from(pct)
                        })))
        })
        .map(|issuer| issuer.id)
        .collect();
    allowed.sort_unstable();
    allowed.truncate(dotaoss_proto::limits::MAX_DENY_ISSUERS);
    Some((!allowed.is_empty()).then_some(DenyEligibility::Only(allowed)))
}

fn finalize_deny_eligibility(units: &mut [UnitView]) {
    let scan = scan_deny_issuers(units);
    for u in units.iter_mut() {
        let side = match u.team {
            Team::Radiant => 0,
            Team::Dire => 1,
            _ => continue,
        };
        if let Some(updated) = resolve_special_deny(u, side, &scan)
            && let Some(own) = u.own.as_mut()
        {
            own.deny = updated;
        }
    }
}

#[cfg(feature = "viewer")]
fn finalize_summon_activity_rates(units: &mut [UnitView]) {
    let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    for unit in units.iter_mut() {
        if unit.action.is_some() || unit.hero.is_some() || unit.template.is_none() {
            continue;
        }
        let identity = UnitIdentity {
            kind: unit.kind,
            hero: unit.hero,
            neutral: unit.neutral_creep,
            team: unit.team,
            pos: unit.pos,
        };
        if dotaoss_core::unit_definition(map, identity).is_some() {
            continue;
        }
        let Some(body) = super::unit_bodies::body_of(unit.template, map, identity) else {
            continue;
        };
        if body.def.move_speed <= 0 {
            continue;
        }
        let derived = dotaoss_core::derive_activity(dotaoss_core::ActivityFacts {
            move_speed: unit.move_speed,
            base_move_speed: body.def.move_speed,
            moving: false,
            hasted: false,
            flies: false,
            move_speed_modifiers: &[],
            action_phase: None,
            attack_speed: unit.attack_speed,
            cast_speed_pct: 0,
            cast_time_reduction_pct: 0,
        });
        unit.activity.rate_bp = derived.rate_bp;
    }
}

fn resolve_cast_actor<'a>(
    view: &'a WorldView,
    hero_entity_slot: &FxHashMap<EntityId, (dotaoss_proto::SlotId, Team)>,
    caster: &mut EntityId,
    ability: AbilityId,
    audience: &mut Option<Box<SceneAudience>>,
) -> Option<&'a UnitView> {
    if let Some(live) = view.unit(*caster) {
        return Some(live);
    }
    let &(slot, team) = hero_entity_slot.get(caster)?;
    // Live Vengeance Illusion or casting clone acting while the primary hero body is absent.
    let proxy = view
        .units
        .iter()
        .find(|u| {
            u.owner == Some(slot)
                && u.team == team
                && u.effects.iter().any(|e| e.id == EffectId::VENGEANCE_HYBRID)
        })
        .or_else(|| {
            view.units.iter().find(|u| {
                u.owner == Some(slot)
                    && u.team == team
                    && u.kind == UnitKind::Hero
                    && u.is_illusion
                    && u.abilities
                        .iter()
                        .chain(u.hidden_abilities().iter())
                        .any(|ab| ab.id == ability)
            })
        });
    if let Some(ill) = proxy {
        *caster = ill.id;
        return Some(ill);
    }
    if audience.is_none() {
        let own = SeenBy {
            radiant: team == Team::Radiant,
            dire: team == Team::Dire,
        };
        *audience = Some(Box::new(SceneAudience {
            event: own,
            source: own,
            target: own,
            point: own,
            level: own,
        }));
    }
    None
}

fn cast_scene_audience(unit: &UnitView, view: &WorldView) -> SceneAudience {
    let own = SeenBy {
        radiant: unit.team == Team::Radiant,
        dire: unit.team == Team::Dire,
    };
    let mut visible = unit.seen_by.unwrap_or(SeenBy {
        radiant: true,
        dire: true,
    });
    if unit.team == Team::Radiant && is_mischief_disguised_from(unit, Team::Dire, view) {
        visible.dire = false;
    } else if unit.team == Team::Dire && is_mischief_disguised_from(unit, Team::Radiant, view) {
        visible.radiant = false;
    }
    SceneAudience {
        event: visible,
        source: visible,
        target: own,
        point: own,
        level: own,
    }
}

/// Tells what each item was used on and where: at the unit aimed at, or at the spot its order named.
/// And enriches `EventKind::AbilityCast` events emitted from the combat log with caster facing,
/// ability level fallback, recovered order target, and visibility-scoped `SceneAudience`.
/// When a dead hero's Scepter Vengeance Illusion casts an ability, remaps `caster` to the live
/// illusion body; when a hero casts on the exact tick it dies, preserves own-team `SceneAudience`.
pub(super) fn enrich_ability_cast_events(
    view: &WorldView,
    recent_aims: &RecentAimTracker,
    hero_entity_slot: &FxHashMap<EntityId, (dotaoss_proto::SlotId, Team)>,
    events: &mut [EventKind],
) {
    for ev in events.iter_mut() {
        if recent_aims.only_switched_wards(ev) {
            continue;
        }
        if let EventKind::ItemUsed {
            caster: Some(user),
            item,
            at,
            target,
        } = ev
            && at.is_none()
        {
            let aim = recent_aims.take(view.tick.index(), *user, Inflictor::Item(*item));
            *target = target.or(aim.unit);
            *at = match *target {
                Some(aimed) => view.unit(aimed).map(|unit| unit.pos),
                None => aim.spot,
            };
            continue;
        }
        let EventKind::AbilityCast {
            caster,
            ability,
            point,
            aim_end: _,
            target,
            facing,
            level,
            audience,
        } = ev
        else {
            continue;
        };
        let Some(unit) = resolve_cast_actor(view, hero_entity_slot, caster, *ability, audience)
        else {
            continue;
        };
        if point.is_none() {
            let aim = recent_aims.take(view.tick.index(), *caster, Inflictor::Ability(*ability));
            if target.is_none() {
                *target = aim.unit.map(Box::new);
            }
            if target.as_deref() == aim.unit.as_ref() {
                *point = aim.spot;
            }
        }
        if facing.is_none() {
            *facing = Some(unit.facing);
        }
        if level.is_none() {
            *level = unit
                .abilities
                .iter()
                .chain(unit.hidden_abilities().iter())
                .find(|ab| ab.id == *ability)
                .and_then(|ab| ab.level)
                .filter(|&lvl| lvl > 0);
        }
        if audience.is_none() {
            *audience = Some(Box::new(cast_scene_audience(unit, view)));
        }
    }
}

fn is_mischief_disguised_from(unit: &UnitView, viewer: Team, view: &WorldView) -> bool {
    unit.team != viewer
        && unit.effects.iter().any(|effect| match effect.id {
            EffectId::WUKONGS_COMMAND_SOLDIER | EffectId::TRANSFIGURATION_HIDDEN => true,
            EffectId::MISCHIEF_TRANSFORM => !mischief_revealed_to(unit.team, viewer, |radius| {
                view.units.iter().any(|enemy| {
                    enemy.team != unit.team
                        && enemy.team != Team::Neutral
                        && enemy.hp > 0
                        && breaks_disguise(
                            enemy.kind,
                            (enemy.kind == UnitKind::Hero && !enemy.is_illusion)
                                || (enemy.kind == UnitKind::CreepHero
                                    && enemy
                                        .abilities
                                        .iter()
                                        .any(|ab| ab.id == AbilityId::SPIRIT_BEAR_RETURN)),
                            unit.pos,
                            enemy.pos,
                            radius,
                        )
                })
            }),
            _ => false,
        })
}

fn item_fells_tree(item: ItemId) -> bool {
    dotaoss_core::item_def(item).is_some_and(|def| {
        def.aim == Some(Aim::Tree)
            || matches!(def.effect, dotaoss_core::UseSpec::FellTree)
            || def.target_types.has(dotaoss_core::UnitTargets::TREE)
    })
}

fn ability_fells_tree(ability: AbilityId) -> bool {
    matches!(ability, AbilityId::TINY_TREE_GRAB)
}

/// Names who brought a tree down with an item or tree-targeting ability: a replay tells the trees
/// that stand and no more. The use of an axe, Tango, or Tree Grab is told at the tree, in the tick
/// it falls.
pub(super) fn name_who_felled(events: &mut [EventKind]) {
    let at_the_tree = Fixed::from_int(40);
    let uses: Vec<(EntityId, Vec2)> = events
        .iter()
        .filter_map(|event| match event {
            EventKind::ItemUsed {
                caster: Some(user),
                item,
                at: Some(at),
                target: None,
            } if item_fells_tree(*item) => Some((*user, *at)),
            EventKind::AbilityCast {
                caster,
                ability,
                point: Some(at),
                target: None,
                ..
            } if ability_fells_tree(*ability) => Some((*caster, *at)),
            _ => None,
        })
        .collect();
    for event in events {
        if let EventKind::TreeFelled { at, by } = event {
            let mut uses = uses.iter();
            *by = by.or(uses
                .find(|(_, spot)| spot.within(*at, at_the_tree))
                .map(|&(user, _)| user));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect_view(id: EffectId, ticks_total: u32, ticks_left: u32) -> EffectView {
        EffectView {
            id,
            key: 0,
            time: Some(dotaoss_proto::CooldownView {
                left: Ticks::new(ticks_left),
                total: Ticks::new(ticks_total),
            }),
            stacks: None,
            caster: None,
            inflictor: None,
            effective_controls: 0,
        }
    }

    const POOL: EntityId = EntityId::new(1017, 1);

    fn at_pool(kind: UnitKind, team: Team, index: u32) -> UnitView {
        let mut unit = crate::convert::combat_state::tests::minimal_unit(EntityId::new(index, 1));
        unit.kind = kind;
        unit.team = team;
        unit.hp = 100;
        unit.pos = Vec2::from_ints(1500, 12000);
        unit.items = vec![None; 9];
        unit
    }

    fn a_pool_with(heroes: &[Team]) -> Vec<UnitView> {
        let mut pool = at_pool(UnitKind::LotusPool, Team::Neutral, 1017);
        pool.items.clear();
        let heroes = (1..).zip(heroes);
        std::iter::once(pool)
            .chain(heroes.map(|(index, team)| at_pool(UnitKind::Hero, *team, index)))
            .collect()
    }

    fn holding(lotuses: u8) -> [dotaoss_proto::PoolView; 1] {
        [dotaoss_proto::PoolView { id: POOL, lotuses }]
    }

    fn countdown(units: &[UnitView]) -> Option<(Team, u32, u32)> {
        units[0]
            .gathering
            .map(|g| (g.side, g.progress.count(), g.ticks.count()))
    }

    #[test]
    fn an_item_is_told_used_on_its_unit_or_at_the_spot_its_order_named() {
        let seat = dotaoss_proto::SlotId::of::<0>();
        let mut user = at_pool(UnitKind::Hero, Team::Radiant, 1);
        user.items[0] = Some(crate::kit::tests::equipped_stat_item(ItemId::BLINK_DAGGER));
        let aimed = at_pool(UnitKind::Hero, Team::Dire, 2);
        let (user_id, aimed_id, aimed_pos) = (user.id, aimed.id, aimed.pos);
        let view = WorldView {
            units: vec![user, aimed],
            ..WorldView::default()
        };
        let spot = Vec2::from_ints(900, 700);
        let blink = dotaoss_proto::SlotOrder {
            slot: seat,
            order: dotaoss_proto::RecordedOrder::unit(
                Some(user_id),
                dotaoss_proto::Order::Use {
                    slot: dotaoss_proto::ItemSlot::new(0).expect("a slot"),
                    target: dotaoss_proto::Target::Pos(spot),
                },
                dotaoss_proto::QueueMode::Now,
            ),
        };
        let mut aims = RecentAimTracker::default();
        aims.observe_orders(0, (Some(&view), &view), &[blink]);
        let used = |item, target| EventKind::ItemUsed {
            caster: Some(user_id),
            item,
            at: None,
            target,
        };
        let mut events = [
            used(ItemId::BLINK_DAGGER, None),
            used(ItemId::FORCE_STAFF, Some(aimed_id)),
            used(ItemId::PHASE_BOOTS, None),
        ];
        enrich_ability_cast_events(&view, &aims, &FxHashMap::default(), &mut events);
        let places = events.map(|event| match event {
            EventKind::ItemUsed { at, .. } => at,
            _ => None,
        });
        assert_eq!(places, [Some(spot), Some(aimed_pos), None]);
    }

    #[test]
    fn what_a_log_leaves_out_of_a_cast_and_of_a_use_is_what_the_order_aimed_at() {
        use dotaoss_proto::{Order, QueueMode, RecordedOrder, SlotOrder, Target};
        let mut user = at_pool(UnitKind::Hero, Team::Radiant, 1);
        user.items[0] = Some(crate::kit::tests::equipped_stat_item(ItemId::HAND_OF_MIDAS));
        user.items[1] = Some(crate::kit::tests::equipped_stat_item(ItemId::OBSERVER_WARD));
        user.abilities = vec![crate::kit::held_for_good(AbilityId::PHANTOM_STRIKE, true)];
        let creep = at_pool(UnitKind::CreepNeutral, Team::Neutral, 2);
        let (user_id, creep_id, creep_pos) = (user.id, creep.id, creep.pos);
        let mut view = WorldView {
            units: vec![user, creep],
            ..WorldView::default()
        };
        let before = view.clone();
        let order = |order| SlotOrder {
            slot: dotaoss_proto::SlotId::of::<0>(),
            order: RecordedOrder::unit(Some(user_id), order, QueueMode::Now),
        };
        let spot = Vec2::from_ints(900, 700);
        let orders = [
            order(Order::Use {
                slot: dotaoss_proto::ItemSlot::of::<0>(),
                target: Target::Unit(creep_id),
            }),
            order(Order::Use {
                slot: dotaoss_proto::ItemSlot::of::<1>(),
                target: Target::Pos(spot),
            }),
            order(Order::Cast {
                slot: dotaoss_proto::AbilitySlot::of::<0>(),
                target: Target::Unit(creep_id),
            }),
        ];
        // The last ward leaves its slot in the very tick it is planted.
        view.units[0].items[1] = None;
        let mut aims = RecentAimTracker::default();
        aims.observe_orders(1, (Some(&before), &view), &orders);
        let used = |item| EventKind::ItemUsed {
            caster: Some(user_id),
            item,
            at: None,
            target: None,
        };
        let mut events = [
            used(ItemId::HAND_OF_MIDAS),
            used(ItemId::OBSERVER_WARD),
            EventKind::AbilityCast {
                caster: user_id,
                ability: AbilityId::PHANTOM_STRIKE,
                point: None,
                aim_end: None,
                target: None,
                facing: None,
                level: None,
                audience: None,
            },
        ];
        enrich_ability_cast_events(&view, &aims, &FxHashMap::default(), &mut events);
        let aimed = events.map(|event| match event {
            EventKind::ItemUsed { at, target, .. } => (target, at),
            EventKind::AbilityCast { point, target, .. } => (target.map(|unit| *unit), point),
            _ => (None, None),
        });
        assert_eq!(
            aimed,
            [
                (Some(creep_id), Some(creep_pos)),
                (None, Some(spot)),
                (Some(creep_id), None),
            ]
        );
    }

    #[test]
    fn a_unit_ordered_to_cast_on_its_first_tick_is_taken_to_hold_what_it_does_at_its_end() {
        use dotaoss_proto::{Order, QueueMode, RecordedOrder, SlotOrder, Target};
        let mut user = at_pool(UnitKind::Hero, Team::Radiant, 1);
        user.items[0] = Some(crate::kit::tests::equipped_stat_item(ItemId::HAND_OF_MIDAS));
        let creep = at_pool(UnitKind::CreepNeutral, Team::Neutral, 2);
        let (user_id, creep_id) = (user.id, creep.id);
        let view = WorldView {
            units: vec![user, creep],
            ..WorldView::default()
        };
        let midas = SlotOrder {
            slot: dotaoss_proto::SlotId::of::<0>(),
            order: RecordedOrder::unit(
                Some(user_id),
                Order::Use {
                    slot: dotaoss_proto::ItemSlot::of::<0>(),
                    target: Target::Unit(creep_id),
                },
                QueueMode::Now,
            ),
        };
        let empty = WorldView::default();
        for before in [None, Some(&empty)] {
            let mut aims = RecentAimTracker::default();
            aims.observe_orders(1, (before, &view), std::slice::from_ref(&midas));
            let aim = aims.take(1, user_id, Inflictor::Item(ItemId::HAND_OF_MIDAS));
            assert_eq!(aim.unit, Some(creep_id));
        }
    }

    #[test]
    fn a_tree_is_felled_by_who_used_an_item_on_it() {
        let (user, tree) = (EntityId::new(1, 1), Vec2::from_ints(6912, 10432));
        let felled = |at| EventKind::TreeFelled { at, by: None };
        let mut events = [
            felled(tree),
            felled(Vec2::from_ints(6912, 10560)),
            EventKind::ItemUsed {
                caster: Some(user),
                item: ItemId::TANGO,
                at: Some(tree),
                target: None,
            },
        ];
        name_who_felled(&mut events);
        let by = |event: &EventKind| match event {
            EventKind::TreeFelled { by, .. } => *by,
            _ => None,
        };
        assert_eq!(events.each_ref().map(by), [Some(user), None, None]);
    }

    #[test]
    fn choosing_the_other_ward_of_a_dispenser_is_no_use_of_it() {
        use dotaoss_proto::{Order, QueueMode, RecordedOrder, SlotOrder};
        let mut user = at_pool(UnitKind::Hero, Team::Radiant, 1);
        user.items[0] = Some(crate::kit::tests::equipped_stat_item(
            ItemId::WARD_DISPENSER,
        ));
        let used = EventKind::ItemUsed {
            caster: Some(user.id),
            item: ItemId::WARD_DISPENSER,
            at: None,
            target: None,
        };
        let switched = SlotOrder {
            slot: dotaoss_proto::SlotId::of::<0>(),
            order: RecordedOrder::unit(
                Some(user.id),
                Order::SwitchWard {
                    slot: dotaoss_proto::ItemSlot::of::<0>(),
                },
                QueueMode::Now,
            ),
        };
        let view = WorldView {
            units: vec![user],
            ..WorldView::default()
        };
        let mut aims = RecentAimTracker::default();
        aims.observe_orders(1, (Some(&view), &view), &[switched]);
        assert!(aims.only_switched_wards(&used));
        aims.observe_orders(2, (Some(&view), &view), &[]);
        assert!(!aims.only_switched_wards(&used));
    }

    #[test]
    fn each_lotus_of_a_row_is_plucked_faster_until_nobody_stands_in_the_pool() {
        let mut tracker = GatheringTracker::default();
        let mut units = a_pool_with(&[Team::Dire]);
        let plucked = EventKind::LotusPlucked {
            pool: POOL,
            unit: None,
            tier: dotaoss_proto::LotusTier::Healing,
        };
        let tier = dotaoss_proto::LotusTier::Healing;
        for ticks in [45, 32, 22, 15, 11, 9, 9] {
            tracker.step_and_project(&mut units, &holding(6), tier, &[], 2);
            assert_eq!(countdown(&units), Some((Team::Dire, 2, ticks)));
            tracker.step_and_project(
                &mut units,
                &holding(6),
                tier,
                std::slice::from_ref(&plucked),
                2,
            );
            assert_eq!(countdown(&units), None);
        }
        units[1].pos = Vec2::ZERO;
        tracker.step_and_project(&mut units, &holding(6), tier, &[], 2);
        units[1].pos = units[0].pos;
        tracker.step_and_project(&mut units, &holding(6), tier, &[], 2);
        assert_eq!(countdown(&units), Some((Team::Dire, 2, 45)));
    }

    #[test]
    fn a_pluck_runs_back_while_the_pool_is_left_and_twice_as_fast_while_it_is_contested() {
        let mut tracker = GatheringTracker::default();
        let mut units = a_pool_with(&[Team::Radiant, Team::Dire]);
        let away = Vec2::ZERO;
        let tier = dotaoss_proto::LotusTier::Healing;
        let mut told = Vec::new();
        for (radiant, dire) in [(true, false), (false, false), (true, true), (false, true)] {
            units[1].pos = if radiant { units[0].pos } else { away };
            units[2].pos = if dire { units[0].pos } else { away };
            tracker.step_and_project(&mut units, &holding(1), tier, &[], 10);
            tracker.step_and_project(&mut units, &holding(1), tier, &[], 2);
            told.push(countdown(&units));
        }
        assert_eq!(
            told,
            [
                Some((Team::Radiant, 12, 45)),
                None,
                None,
                Some((Team::Dire, 12, 45)),
            ]
        );
    }

    #[test]
    fn only_a_hero_with_room_for_the_lotus_plucks_it() {
        let item = |id| Some(crate::kit::tests::equipped_stat_item(id));
        let mut units = a_pool_with(&[Team::Radiant]);
        units[1].items = vec![item(ItemId::IRON_BRANCH); 9];
        let mut tracker = GatheringTracker::default();
        let tier = dotaoss_proto::LotusTier::Healing;
        tracker.step_and_project(&mut units, &holding(1), tier, &[], 2);
        assert_eq!(countdown(&units), None);

        units[1].items[8] = item(ItemId::HEALING_LOTUS);
        tracker.step_and_project(&mut units, &holding(1), tier, &[], 2);
        assert_eq!(countdown(&units), Some((Team::Radiant, 2, 45)));
    }

    #[test]
    fn whoever_is_shoved_is_told_by_what_shoves_them() {
        let shove = |status_bits, by| {
            let flags = UnitModifierFlags {
                shoved: Some((1, 10.0, 0.6)),
                ..UnitModifierFlags::default()
            };
            derive_forced_view(status_bits, 10.2, &[], flags, Some(by))
                .map(|forced| (forced.phase, forced.inflictor))
        };
        let bash = Inflictor::Ability(AbilityId::GREATER_BASH);
        assert_eq!(shove(0, bash), Some((ForcedPhase::Pushed, Some(bash))));
        let harpoon = Inflictor::Item(ItemId::HARPOON);
        assert_eq!(
            shove(0, harpoon),
            Some((ForcedPhase::Pushed, Some(harpoon)))
        );
        let roar = Inflictor::Ability(AbilityId::PRIMAL_ROAR);
        assert_eq!(
            shove(StatusFlags::STUNNED, roar),
            Some((ForcedPhase::Airborne, Some(roar)))
        );
        assert_eq!(shove(0, roar), None, "no client accepts it unstunned");
    }

    #[test]
    fn derive_forced_view_projects_unstunned_flamebreak_and_sproink() {
        let flamebreak_flags = UnitModifierFlags {
            forced_airborne: Some((AbilityId::FLAMEBREAK, 10.0, 0.35)),
            ..UnitModifierFlags::default()
        };
        let fb = derive_forced_view(0, 10.17, &[], flamebreak_flags, None)
            .expect("unstunned Flamebreak knockback must project ForcedView");
        assert_eq!(
            fb.inflictor,
            Some(Inflictor::Ability(AbilityId::FLAMEBREAK))
        );
        assert_eq!(fb.phase, ForcedPhase::Airborne);
        assert!(fb.height > Fixed::ZERO);
        assert!(fb.height <= Fixed::from_int(dotaoss_core::FLAMEBREAK_KNOCKBACK_HEIGHT));

        let hop_effects = [effect_view(EffectId::BUNNY_HOP, 12, 6)];
        let hop = derive_forced_view(0, 10.0, &hop_effects, UnitModifierFlags::default(), None)
            .expect("unstunned Sproink must project ForcedView");
        assert_eq!(
            hop.inflictor,
            Some(Inflictor::Ability(AbilityId::BUNNY_HOP))
        );
        assert_eq!(hop.phase, ForcedPhase::Airborne);
        assert_eq!(hop.height, Fixed::ZERO);

        let dispose_effects = [effect_view(EffectId::MARCI_DISPOSE_MOTION, 15, 8)];
        assert_eq!(
            derive_forced_view(
                0,
                10.0,
                &dispose_effects,
                UnitModifierFlags::default(),
                None
            ),
            None,
            "stun-required airborne motions must still withhold ForcedView when unstunned"
        );
        let dispose = derive_forced_view(
            StatusFlags::STUNNED,
            10.0,
            &dispose_effects,
            UnitModifierFlags::default(),
            None,
        )
        .expect("stunned Marci Dispose must project ForcedView");
        assert_eq!(
            dispose.inflictor,
            Some(Inflictor::Ability(AbilityId::MARCI_DISPOSE))
        );
        assert_eq!(dispose.phase, ForcedPhase::Airborne);
    }

    #[test]
    fn opposing_ability_bar_restores_every_instead_of_swap_and_omits_private_grants() {
        use dotaoss_core::contextual_swap::{BAR_SWAPS, BarPlace};
        use dotaoss_proto::AbilityView;

        let make_ab = |id| AbilityView {
            id,
            level: Some(1),
            max_level: 4,
            aim: dotaoss_proto::Aim::Own,
            passive: false,
            on: false,
            own: None,
        };
        let hero_with = |hero: HeroId, abilities: &[AbilityId]| {
            let mut unit = crate::convert::combat_state::tests::minimal_unit(EntityId::new(1, 1));
            unit.kind = UnitKind::Hero;
            unit.team = Team::Radiant;
            unit.hero = Some(hero);
            unit.abilities = abilities.iter().copied().map(make_ab).collect();
            unit
        };

        for row in BAR_SWAPS.iter().filter(|r| r.place == BarPlace::InsteadOf) {
            let owner = dotaoss_core::HEROES
                .iter()
                .find(|h| h.abilities.contains(&row.primary))
                .expect("every InsteadOf primary belongs to a hero");
            let primary_is_grant = is_private_bar_grant(row.primary);
            let with_sub = hero_with(owner.id, &[row.sub]);
            let opposing = opposing_ability_bar(&with_sub);
            if primary_is_grant {
                assert_eq!(
                    opposing,
                    Some(vec![]),
                    "private grant {:?} -> {:?} must be omitted from opposing bar",
                    row.primary,
                    row.sub
                );
            } else {
                assert_eq!(
                    opposing,
                    Some(vec![row.primary]),
                    "InsteadOf {:?} -> {:?} must restore primary on opposing bar",
                    row.primary,
                    row.sub
                );
                let with_primary = hero_with(owner.id, &[row.primary]);
                assert_eq!(
                    opposing_ability_bar(&with_primary),
                    None,
                    "primary {:?} needs no opposing-bar rewrite",
                    row.primary
                );
            }
        }
    }
}
