use std::collections::BTreeSet;

use dotaoss_proto::{
    AbilityId, ActionPhaseView, ActivityView, EffectId, EffectView, EntityId, Fixed, Inflictor,
    LotusTier, StatusFlags, Team, UnitActionPhase, UnitKind, UnitView, Vec2,
};

use crate::{GrowthClock, POOL_MAX_LOTUSES, pool_growth, rules, rules::MatchSchedule};

/// The actor named by a public objective event belongs to the acting side.
pub fn objective_actor(
    viewer: Team,
    acting_side: Team,
    actor: Option<EntityId>,
) -> Option<EntityId> {
    actor.filter(|_| viewer == acting_side)
}

/// A visible body can be linked to an enemy seat while the viewer sees no same-side image of it:
/// what the viewer cannot see tells it nothing, not even that it stands.
pub fn enemy_seat_hero_visible(visible: bool, has_image: bool) -> bool {
    visible && !has_image
}

/// An event affecting a unit is known to the unit's side and to sides that witnessed it.
pub fn knows_unit_event(viewer: Team, subject: Option<Team>, witnessed: bool) -> bool {
    subject == Some(viewer) || witnessed
}

/// An attack's target is identified by sight of either a unit or a ground object.
pub fn attack_target(target: &mut Option<EntityId>, visible: impl FnOnce(EntityId) -> bool) {
    *target = target.filter(|&id| visible(id));
}

/// The base button and the contextual action shown only to its own side.
/// Either member of the pair can identify the swap.
pub const fn own_side_ability_swap(id: AbilityId) -> Option<(AbilityId, AbilityId)> {
    use AbilityId as A;
    Some(match id {
        A::CATCHY_LICK | A::LARGO_SONG_FIGHT_SONG => (A::CATCHY_LICK, A::LARGO_SONG_FIGHT_SONG),
        A::FROGSTOMP | A::LARGO_SONG_DOUBLE_TIME => (A::FROGSTOMP, A::LARGO_SONG_DOUBLE_TIME),
        A::CROAK_OF_GENIUS | A::LARGO_SONG_GOOD_VIBRATIONS => {
            (A::CROAK_OF_GENIUS, A::LARGO_SONG_GOOD_VIBRATIONS)
        }
        A::CHAKRAM | A::RETURN_CHAKRAM => (A::CHAKRAM, A::RETURN_CHAKRAM),
        A::BURROW | A::UNBURROW => (A::BURROW, A::UNBURROW),
        A::BEX_SHRIEK | A::BEX_SHRIEK_STOP => (A::BEX_SHRIEK, A::BEX_SHRIEK_STOP),
        A::BEX_HOWLING_MASS | A::BEX_ENGORGE => (A::BEX_HOWLING_MASS, A::BEX_ENGORGE),
        _ => return None,
    })
}

/// Whether an effect contributes a stun disclosed only to the wearer's side.
pub fn wearer_only_stun(effect: EffectId) -> bool {
    effect == EffectId::HOOK_FOLLOWTHROUGH
}

/// The wearer's side needs its hidden stun for order admission.
pub fn wearer_statuses(bits: u32, own_side: bool, wearer_only: bool) -> u32 {
    if own_side {
        bits | if wearer_only { StatusFlags::STUNNED } else { 0 }
    } else {
        let hidden = if wearer_only { StatusFlags::STUNNED } else { 0 };
        bits & !(StatusFlags::PRIVATE | hidden)
    }
}

/// The modifiers visible on an identified illusion.
pub fn shown_illusion(effects: &[EffectView]) -> bool {
    effects.iter().any(|effect| {
        matches!(
            effect.id,
            EffectId::ILLUSION | EffectId::REFLECTION_ILLUSION | EffectId::VENGEANCE_HYBRID
        )
    })
}

/// The effects of visibly distinct ability images. Ability-stamped markers keep these
/// distinguishable without revealing camouflaged illusions of the same hero.
pub fn public_illusion_effect(id: EffectId, inflictor: Option<Inflictor>) -> bool {
    match (id, inflictor) {
        (EffectId::REFLECTION_ILLUSION | EffectId::VENGEANCE_HYBRID, _)
        | (
            EffectId::ILLUSION,
            Some(Inflictor::Ability(
                AbilityId::REFLECTION
                | AbilityId::WALL_OF_REPLICA
                | AbilityId::NORMAL_PUNCH
                | AbilityId::DARK_PORTRAIT
                | AbilityId::VENGEANCE_AURA,
            )),
        ) => true,
        (EffectId::ILLUSION, Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE))) => {
            crate::heroes::terrorblade::data::TERRORBLADE_CONJURE_IMAGE_V
                .appear_as_illusion
                .first()
                .int()
                > 0
        }
        _ => false,
    }
}

pub fn redact_illusion_timer(effects: &mut Vec<EffectView>) {
    effects.retain(|effect| effect.id != EffectId::TIMED_LIFE);
    for effect in effects
        .iter_mut()
        .filter(|effect| effect.id == EffectId::ILLUSION)
    {
        effect.ticks_left = None;
        effect.ticks_total = None;
    }
}

/// A rooted tree can be learned from any cell the trunk covers.
pub fn sees_rooted_tree(at: Vec2, sees_cell: impl FnMut((usize, usize)) -> bool) -> bool {
    crate::tree_cells(at).any(sees_cell)
}

/// A pool's visible or estimated count advances only by the public conversion and growth rules.
pub fn advance_lotuses(held: u8, from: LotusTier, to: LotusTier, growths: u32) -> u8 {
    let converted = crate::rounded_up(held, from, to);
    u32::from(converted)
        .saturating_add(growths)
        .min(u32::from(POOL_MAX_LOTUSES)) as u8
}

/// The growth a side can infer between samples, using the public game clock.
pub fn infer_lotuses(
    held: u8,
    mut tier: LotusTier,
    before: u32,
    now: u32,
    schedule: impl Into<MatchSchedule>,
) -> u8 {
    let schedule = schedule.into();
    let cadence = pool_growth(schedule.tick_rate());
    let growth = GrowthClock {
        first_after_horn: cadence.first,
        period: cadence.period,
        cap: u32::MAX,
    };
    let mut count = held;
    let mut clock = before;
    for (after_horn, next_tier) in [
        (crate::GREAT_LOTUS, LotusTier::Great),
        (crate::GREATER_LOTUS, LotusTier::Greater),
    ] {
        let Some(change) = schedule.after_horn(after_horn) else {
            continue;
        };
        let change = change.index();
        if change > now || next_tier <= tier {
            continue;
        }
        let end = change.saturating_sub(1).max(clock);
        let blooms = growth
            .count(end, schedule)
            .saturating_sub(growth.count(clock, schedule));
        count = advance_lotuses(count, tier, tier, blooms);
        count = advance_lotuses(count, tier, next_tier, 0);
        tier = next_tier;
        clock = end;
    }
    let blooms = growth
        .count(now, schedule)
        .saturating_sub(growth.count(clock, schedule));
    advance_lotuses(count, tier, tier, blooms)
}

/// The estimate's timer follows the public schedule and its own capacity.
pub fn lotus_next_growth(
    estimated: u8,
    clock: u32,
    schedule: impl Into<MatchSchedule>,
) -> Option<u32> {
    let schedule = schedule.into();
    (estimated < POOL_MAX_LOTUSES).then(|| crate::next_growth_in(clock, schedule))
}

/// Whether `unit` carries objective state or modifiers that must be redacted outside sight.
pub fn has_sighted_state(unit: &UnitView) -> bool {
    matches!(
        unit.kind,
        UnitKind::Shrine | UnitKind::Watcher | UnitKind::LotusPool
    ) || unit
        .effects
        .iter()
        .any(|effect| crate::effect_def(effect.id).is_some_and(|def| def.sighted_only))
}

/// Strips fog-hidden objective state and `sighted_only` effects from an unsighted unit.
pub fn redact_fogged_objective(unit: &mut UnitView, viewer: Team) {
    unit.effects
        .retain(|effect| crate::effect_def(effect.id).is_none_or(|def| !def.sighted_only));
    match unit.kind {
        UnitKind::Shrine => {
            unit.gathering = None;
            unit.objective_ready = None;
        }
        UnitKind::Watcher => {
            unit.lit_for = None;
            unit.objective_ready = None;
            unit.team = Team::Neutral;
        }
        UnitKind::LotusPool if unit.gathering.is_some_and(|g| g.side != viewer) => {
            unit.gathering = None;
        }
        _ => {}
    }
}

/// Puts a hero's sheet on the view of an illusion of it: everything that says what the visible
/// hero is and holds, leaving the illusion's own position, facing, health, statuses, effects,
/// cast, forced movement, channel, action phase, and queue.
pub fn wear_sheet(illusion: &mut UnitView, hero: UnitView) {
    let body = UnitView {
        id: illusion.id,
        team: illusion.team,
        pos: illusion.pos,
        facing: illusion.facing,
        hp: illusion.hp,
        max_hp: illusion.max_hp,
        statuses: illusion.statuses,
        effects: core::mem::take(&mut illusion.effects),
        cast: illusion.cast(),
        forced: illusion.forced,
        channel: illusion.channel(),
        action_phase: illusion.action_phase(),
        queue: illusion.queue_mut().map_or_else(Vec::new, core::mem::take),
        barriers: core::mem::take(&mut illusion.barriers),
        activity: illusion.activity,
        objective_ready: illusion.objective_ready,
        deny: illusion.take_deny(),
        ability_layout_epoch: illusion.ability_layout_epoch(),
        active_item: illusion.active_item(),
        is_illusion: illusion.is_illusion,
        control_host: None,
        summoned_by: None,
        ..hero
    };
    *illusion = body;
}

/// Base `(attack_point, attack_backswing)` milliseconds for a hero view, matching `stats.rs`.
pub fn unit_attack_animation_ms(unit: &UnitView) -> Option<(u32, u32)> {
    let def = crate::hero_def(unit.hero?)?;
    let attack_point = if unit
        .effects
        .iter()
        .any(|effect| effect.id == EffectId::ARCTIC_BURN_FLIGHT)
    {
        100
    } else {
        def.unit.attack_point
    };
    Some((attack_point, def.unit.attack_backswing))
}

/// Scales a disguising illusion's displayed attack progress to match its worn hero's attack speed
/// and animation timings, without copying anything about the real hero's current action.
pub fn worn_attack_phase(
    phase: Option<ActionPhaseView>,
    actual_speed: Fixed,
    actual_point_ms: u32,
    shown_speed: Fixed,
    shown_point_ms: u32,
    shown_backswing_ms: u32,
) -> Option<ActionPhaseView> {
    let observed = phase?;
    let progress = match observed.phase {
        UnitActionPhase::AttackWindup => u64::from(observed.elapsed.count()),
        UnitActionPhase::AttackBackswing => {
            u64::from(observed.elapsed.count()) + u64::from(crate::beats(actual_point_ms))
        }
        _ => return Some(observed),
    };
    let actual_gain = u64::from(crate::attack_gain(actual_speed));
    if actual_gain == 0 {
        return Some(observed);
    }
    let displayed = progress * u64::from(crate::attack_gain(shown_speed)) / actual_gain;
    let point = u64::from(crate::beats(shown_point_ms));
    let (kind, elapsed) = if displayed < point {
        (UnitActionPhase::AttackWindup, displayed)
    } else if displayed < point + u64::from(crate::beats(shown_backswing_ms)) {
        (UnitActionPhase::AttackBackswing, displayed - point)
    } else {
        return None;
    };
    Some(ActionPhaseView {
        phase: kind,
        elapsed: dotaoss_proto::Ticks::new(u32::try_from(elapsed).unwrap_or(u32::MAX)),
    })
}

/// Derives a disguising illusion's displayed `ActivityView` from its worn hero sheet and its own
/// (already worn-scaled) `action_phase`, preventing move-speed or attack-speed activity unmasking.
pub fn wear_disguise_activity(
    hero_activity: ActivityView,
    hero_move_speed: Fixed,
    hero_base_move_speed: i32,
    hero_attack_speed: Fixed,
    illusion_phase: Option<UnitActionPhase>,
) -> ActivityView {
    let nominal = i64::from(ActivityView::NOMINAL_RATE_BP);
    let min_as = Fixed::from_int(rules::MIN_ATTACK_SPEED);
    let max_as = Fixed::from_int(rules::MAX_ATTACK_SPEED);
    let rate_bp = match illusion_phase {
        None | Some(UnitActionPhase::IdleMove) => {
            if hero_base_move_speed > 0 {
                let base_raw = i64::from(Fixed::from_int(hero_base_move_speed).raw);
                let speed_raw = i64::from(hero_move_speed.raw.max(0));
                ((speed_raw * nominal) / base_raw).clamp(0, i64::from(u32::MAX)) as u32
            } else {
                ActivityView::NOMINAL_RATE_BP
            }
        }
        Some(UnitActionPhase::AttackWindup | UnitActionPhase::AttackBackswing) => {
            let base_as_raw = i64::from(Fixed::from_int(rules::BASE_ATTACK_SPEED).raw);
            let as_raw = i64::from(hero_attack_speed.clamp(min_as, max_as).raw.max(0));
            ((as_raw * nominal) / base_as_raw).clamp(1, i64::from(u32::MAX)) as u32
        }
        Some(UnitActionPhase::Channel) => ActivityView::NOMINAL_RATE_BP,
        Some(UnitActionPhase::CastPoint | UnitActionPhase::CastBackswing) => hero_activity.rate_bp,
    };
    ActivityView {
        modifiers: hero_activity.modifiers,
        rate_bp,
    }
}

/// Updates a viewer's known planted trees in first-sighting order, retaining fogged trees until
/// their spot is seen empty again.
pub fn project_planted_trees(
    known: &mut Vec<Vec2>,
    known_set: &mut BTreeSet<(i32, i32)>,
    raw: &[Vec2],
    sees_point: impl Fn(Vec2) -> bool,
) {
    let raw_set: BTreeSet<(i32, i32)> = raw.iter().map(|p| (p.x.raw, p.y.raw)).collect();
    for &p in raw {
        if sees_point(p) && known_set.insert((p.x.raw, p.y.raw)) {
            known.push(p);
        }
    }
    known.retain(|&p| {
        let key = (p.x.raw, p.y.raw);
        let keep = raw_set.contains(&key) || !sees_point(p);
        if !keep {
            known_set.remove(&key);
        }
        keep
    });
}
