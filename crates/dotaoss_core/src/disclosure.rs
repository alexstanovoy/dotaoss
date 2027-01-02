use std::collections::{BTreeMap, BTreeSet};

use dotaoss_proto::{
    AbilityId, ActionPhase, ActivityFlags, ActivityView, Beat, EffectId, EffectView, EntityId,
    Fixed, GroundZoneView, Inflictor, LotusTier, ObjectiveReadiness, PlantedTreeView, StatusFlags,
    Team, Tick, UnitActionView, UnitKind, UnitView, Vec2,
};

use crate::{GrowthClock, POOL_MAX_LOTUSES, pool_growth, rules, rules::MatchSchedule};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EffectKeyEntry {
    raw: (EntityId, u32),
    local: u32,
    stamp: u32,
}

/// Viewer-local monotonic instance key mapper for [`EffectView::key`].
///
/// Shared by live team projection and replay [`SideProjector`](crate::projection::SideProjector)
/// so hidden enemy effects never bump a viewer's counter and both paths emit identical keys.
/// Uses a retained sorted `Vec` with generation stamps so steady-state ticks allocate zero memory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectKeyMap {
    entries: Vec<EffectKeyEntry>,
    next: u32,
    stamp: u32,
}

impl EffectKeyMap {
    /// Remap every effect's `key` across `units` into viewer-local monotonic keys, pruning any
    /// previously mapped keys that are no longer visible in `units`.
    pub fn remap_units(&mut self, units: &mut [UnitView]) {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            for entry in &mut self.entries {
                entry.stamp = 0;
            }
            self.stamp = 1;
        }
        let stamp = self.stamp;
        for unit in units.iter_mut() {
            for effect in &mut unit.effects {
                let raw = (unit.id, effect.key);
                match self.entries.binary_search_by_key(&raw, |entry| entry.raw) {
                    Ok(idx) => {
                        let entry = &mut self.entries[idx];
                        entry.stamp = stamp;
                        effect.key = entry.local;
                    }
                    Err(idx) => {
                        self.next = self.next.saturating_add(1);
                        let local = self.next;
                        self.entries.insert(idx, EffectKeyEntry { raw, local, stamp });
                        effect.key = local;
                    }
                }
            }
        }
        self.entries.retain(|entry| entry.stamp == stamp);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.next = 0;
        self.stamp = 0;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ZoneKeyEntry {
    raw: u32,
    local: u32,
    stamp: u32,
}

/// Viewer-local monotonic identity mapper for [`GroundZoneView::id`].
///
/// Shared by live team projection and replay [`SideProjector`](crate::projection::SideProjector)
/// so hidden enemy zones never advance a viewer's counter and adding or retiring other zones
/// never renumbers standing zones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ZoneKeyMap {
    entries: Vec<ZoneKeyEntry>,
    next: u32,
    stamp: u32,
}

impl ZoneKeyMap {
    /// Remap every ground zone's `id` into a stable viewer-local monotonic id, pruning any
    /// previously mapped ids that are no longer present in `zones`.
    pub fn remap_zones(&mut self, zones: &mut [GroundZoneView]) {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            for entry in &mut self.entries {
                entry.stamp = 0;
            }
            self.stamp = 1;
        }
        let stamp = self.stamp;
        for zone in zones.iter_mut() {
            let raw = zone.id;
            match self.entries.binary_search_by_key(&raw, |entry| entry.raw) {
                Ok(idx) => {
                    let entry = &mut self.entries[idx];
                    entry.stamp = stamp;
                    zone.id = entry.local;
                }
                Err(idx) => {
                    self.next = self.next.saturating_add(1);
                    let local = self.next;
                    self.entries.insert(idx, ZoneKeyEntry { raw, local, stamp });
                    zone.id = local;
                }
            }
        }
        self.entries.retain(|entry| entry.stamp == stamp);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.next = 0;
        self.stamp = 0;
    }
}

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
///
/// Derived from [`crate::contextual_swap::BAR_SWAPS`] (`BarPlace::InsteadOf`) plus
/// in-place relabelling pairs that share a single book entry.
pub const fn own_side_ability_swap(id: AbilityId) -> Option<(AbilityId, AbilityId)> {
    if let Some(pair) = crate::contextual_swap::const_instead_of_pair(id) {
        return Some(pair);
    }
    use AbilityId as A;
    Some(match id {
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
        effect.time = None;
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
///
/// Watchers wake at the horn publicly (`watchers_awake`): outside sight they report awake
/// readiness for both sides once woken, while hiding `lit_for`, team ownership, and lamp-off
/// captures in the fog.
pub fn redact_fogged_objective(unit: &mut UnitView, viewer: Team, watchers_awake: bool) {
    unit.effects
        .retain(|effect| crate::effect_def(effect.id).is_none_or(|def| !def.sighted_only));
    match unit.kind {
        UnitKind::Shrine => {
            unit.gathering = None;
            unit.objective_ready = None;
        }
        UnitKind::Watcher => {
            unit.lit_for = None;
            unit.team = Team::Neutral;
            unit.objective_ready = watchers_awake.then_some(ObjectiveReadiness {
                radiant: true,
                dire: true,
            });
        }
        UnitKind::LotusPool if unit.gathering.is_some_and(|g| g.side != viewer) => {
            unit.gathering = None;
        }
        _ => {}
    }
}

/// Puts a hero's sheet on the view of an illusion of it: everything that says what the visible
/// hero is and holds, leaving the illusion's own position, facing, health, statuses, effects,
/// forced movement, active action, barriers, activity, and own state.
pub fn wear_sheet(illusion: &mut UnitView, hero: UnitView) {
    let mana = scaled_sheet_mana(illusion.mana, illusion.max_mana, hero.max_mana);
    let body = UnitView {
        id: illusion.id,
        team: illusion.team,
        pos: illusion.pos,
        facing: illusion.facing,
        hp: illusion.hp,
        max_hp: illusion.max_hp,
        mana,
        statuses: illusion.statuses,
        effects: core::mem::take(&mut illusion.effects),
        forced: illusion.forced,
        action: illusion.action,
        barriers: core::mem::take(&mut illusion.barriers),
        activity: illusion.activity,
        objective_ready: illusion.objective_ready,
        is_illusion: illusion.is_illusion,
        vision_grant: illusion.vision_grant,
        host: None,
        look: illusion.look,
        summoned_by: None,
        own: illusion.own.take(),
        ..hero
    };
    *illusion = body;
}

/// Applies `hero`'s sheet onto `illusion` by reference, reusing `illusion`'s existing `abilities`
/// and `items` buffers so steady-state projection performs zero heap allocations.
pub fn wear_sheet_ref(illusion: &mut UnitView, hero: &UnitView) {
    let mana = scaled_sheet_mana(illusion.mana, illusion.max_mana, hero.max_mana);
    let mut abilities = core::mem::take(&mut illusion.abilities);
    abilities.clear();
    abilities.extend_from_slice(&hero.abilities);
    let mut items = core::mem::take(&mut illusion.items);
    items.clear();
    items.extend_from_slice(&hero.items);
    let UnitView {
        id: _,
        kind,
        team: _,
        pos: _,
        facing: _,
        hp: _,
        max_hp: _,
        mana: _,
        max_mana,
        move_speed,
        attack_damage,
        attack_range,
        attack_time,
        attack_point,
        attack_speed,
        armor,
        magic_resist,
        collision,
        bound,
        statuses: _,
        attributes,
        primary,
        hero: hero_id,
        owner,
        level,
        abilities: _,
        items: _,
        effects: _,
        attack_damage_min,
        attack_damage_max,
        hp_regen,
        mana_regen,
        town_portal,
        neutral_creep,
        status_resist,
        evasion,
        seen_by,
        hit_health,
        vision_grant: _,
        gathering,
        lit_for,
        forced: _,
        creep_tier,
        neutral,
        is_illusion: _,
        barriers: _,
        activity: _,
        summoned_by: _,
        template,
        objective_ready: _,
        action: _,
        host: _,
        look: _,
        upgrades,
        own: _,
    } = *hero;
    *illusion = UnitView {
        id: illusion.id,
        kind,
        team: illusion.team,
        pos: illusion.pos,
        facing: illusion.facing,
        hp: illusion.hp,
        max_hp: illusion.max_hp,
        mana,
        max_mana,
        move_speed,
        attack_damage,
        attack_range,
        attack_time,
        attack_point,
        attack_speed,
        armor,
        magic_resist,
        collision,
        bound,
        statuses: illusion.statuses,
        attributes,
        primary,
        hero: hero_id,
        owner,
        level,
        abilities,
        items,
        effects: core::mem::take(&mut illusion.effects),
        attack_damage_min,
        attack_damage_max,
        hp_regen,
        mana_regen,
        town_portal,
        neutral_creep,
        status_resist,
        evasion,
        seen_by,
        hit_health,
        vision_grant: illusion.vision_grant,
        gathering,
        lit_for,
        forced: illusion.forced,
        creep_tier,
        neutral,
        is_illusion: illusion.is_illusion,
        barriers: core::mem::take(&mut illusion.barriers),
        activity: illusion.activity,
        summoned_by: None,
        template,
        objective_ready: illusion.objective_ready,
        action: illusion.action,
        host: None,
        look: illusion.look,
        upgrades,
        own: illusion.own.take(),
    };
}

fn scaled_sheet_mana(illusion_mana: i32, illusion_max_mana: i32, hero_max_mana: i32) -> i32 {
    if illusion_max_mana == hero_max_mana {
        illusion_mana.clamp(0, hero_max_mana)
    } else if illusion_max_mana > 0 && hero_max_mana > 0 {
        let scaled =
            (i64::from(illusion_mana) * i64::from(hero_max_mana)) / i64::from(illusion_max_mana);
        let lo = if illusion_mana > 0 { 1 } else { 0 };
        scaled.clamp(lo, i64::from(hero_max_mana)) as i32
    } else {
        illusion_mana.clamp(0, hero_max_mana)
    }
}

fn clone_sheet_body_with_buffers(
    src: &UnitView,
    mut abilities: Vec<dotaoss_proto::AbilityView>,
    mut items: Vec<Option<dotaoss_proto::ItemView>>,
    mut effects: Vec<EffectView>,
    mut barriers: Vec<dotaoss_proto::BarrierView>,
) -> UnitView {
    abilities.clear();
    abilities.extend_from_slice(&src.abilities);
    items.clear();
    items.extend_from_slice(&src.items);
    effects.clear();
    barriers.clear();
    let UnitView {
        id,
        kind,
        team,
        pos,
        facing,
        hp,
        max_hp,
        mana,
        max_mana,
        move_speed,
        attack_damage,
        attack_range,
        attack_time,
        attack_point,
        attack_speed,
        armor,
        magic_resist,
        collision,
        bound,
        statuses,
        attributes,
        primary,
        hero,
        owner,
        level,
        abilities: _,
        items: _,
        effects: _,
        attack_damage_min,
        attack_damage_max,
        hp_regen,
        mana_regen,
        town_portal,
        neutral_creep,
        status_resist,
        evasion,
        seen_by,
        hit_health,
        vision_grant,
        gathering,
        lit_for,
        forced,
        creep_tier,
        neutral,
        is_illusion,
        barriers: _,
        activity,
        summoned_by,
        template,
        objective_ready,
        action,
        host,
        look,
        upgrades,
        own: _,
    } = *src;
    UnitView {
        id,
        kind,
        team,
        pos,
        facing,
        hp,
        max_hp,
        mana,
        max_mana,
        move_speed,
        attack_damage,
        attack_range,
        attack_time,
        attack_point,
        attack_speed,
        armor,
        magic_resist,
        collision,
        bound,
        statuses,
        attributes,
        primary,
        hero,
        owner,
        level,
        abilities,
        items,
        effects,
        attack_damage_min,
        attack_damage_max,
        hp_regen,
        mana_regen,
        town_portal,
        neutral_creep,
        status_resist,
        evasion,
        seen_by,
        hit_health,
        vision_grant,
        gathering,
        lit_for,
        forced,
        creep_tier,
        neutral,
        is_illusion,
        barriers,
        activity,
        summoned_by,
        template,
        objective_ready,
        action,
        host,
        look,
        upgrades,
        own: None,
    }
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
    action: Option<UnitActionView>,
    now: Tick,
    actual_speed: Fixed,
    actual_point_ms: u32,
    shown_speed: Fixed,
    shown_point_ms: u32,
    shown_backswing_ms: u32,
) -> Option<UnitActionView> {
    let observed = action?;
    let actual_gain = u64::from(crate::attack_gain(actual_speed));
    let shown_gain = u64::from(crate::attack_gain(shown_speed));
    if actual_gain == 0 || shown_gain == 0 {
        return Some(observed);
    }
    let now_beats = Beat::at(now).get();
    let elapsed_clock = now_beats.saturating_sub(observed.phase_zero.get());
    let phase_progress = elapsed_clock.saturating_mul(actual_gain) / Beat::PER_TICK;
    let progress = match observed.phase {
        ActionPhase::AttackWindup => phase_progress,
        ActionPhase::AttackBackswing => {
            phase_progress.saturating_add(u64::from(crate::beats(actual_point_ms)))
        }
        _ => return Some(observed),
    };
    let displayed = progress.saturating_mul(shown_gain) / actual_gain;
    let point = u64::from(crate::beats(shown_point_ms));
    let (phase, shown_progress) = if displayed < point {
        (ActionPhase::AttackWindup, displayed)
    } else if displayed < point.saturating_add(u64::from(crate::beats(shown_backswing_ms))) {
        (ActionPhase::AttackBackswing, displayed - point)
    } else {
        return None;
    };
    let shown_clock = shown_progress.saturating_mul(Beat::PER_TICK) / shown_gain;
    Some(UnitActionView {
        began: observed.began,
        phase,
        phase_zero: Beat::new(now_beats.saturating_sub(shown_clock)),
        inflictor: observed.inflictor,
    })
}

/// Derives a disguising illusion's displayed `ActivityView` from its worn hero sheet and its own
/// (already worn-scaled) `action` phase and `MOVING` flag, preventing move-speed or attack-speed
/// activity unmasking.
pub fn wear_disguise_activity(
    hero_activity: ActivityView,
    illusion_moving: bool,
    hero_move_speed: Fixed,
    hero_base_move_speed: i32,
    hero_attack_speed: Fixed,
    illusion_phase: Option<ActionPhase>,
) -> ActivityView {
    let nominal = i64::from(ActivityView::NOMINAL_RATE_BP);
    let min_as = Fixed::from_int(rules::MIN_ATTACK_SPEED);
    let max_as = Fixed::from_int(rules::MAX_ATTACK_SPEED);
    let rate_bp = match illusion_phase {
        None => {
            if hero_base_move_speed > 0 {
                let base_raw = i64::from(Fixed::from_int(hero_base_move_speed).raw);
                let speed_raw = i64::from(hero_move_speed.raw.max(0));
                ((speed_raw * nominal) / base_raw).clamp(0, i64::from(u32::MAX)) as u32
            } else {
                ActivityView::NOMINAL_RATE_BP
            }
        }
        Some(ActionPhase::AttackWindup | ActionPhase::AttackBackswing) => {
            let base_as_raw = i64::from(Fixed::from_int(rules::BASE_ATTACK_SPEED).raw);
            let as_raw = i64::from(hero_attack_speed.clamp(min_as, max_as).raw.max(0));
            ((as_raw * nominal) / base_as_raw).clamp(1, i64::from(u32::MAX)) as u32
        }
        Some(ActionPhase::Channel) => ActivityView::NOMINAL_RATE_BP,
        Some(ActionPhase::CastPoint | ActionPhase::CastBackswing) => hero_activity.rate_bp,
    };
    let mut bits = hero_activity.modifiers.bits & !ActivityFlags::MOVING;
    if illusion_moving {
        bits |= ActivityFlags::MOVING;
    }
    ActivityView {
        modifiers: ActivityFlags { bits },
        rate_bp,
    }
}

/// Reusable `Vec` allocations backing a [`CachedHeroSheet`]'s [`UnitView`].
#[derive(Clone, Debug, Default)]
pub struct SheetBuffers {
    pub abilities: Vec<dotaoss_proto::AbilityView>,
    pub items: Vec<Option<dotaoss_proto::ItemView>>,
    pub effects: Vec<EffectView>,
    pub barriers: Vec<dotaoss_proto::BarrierView>,
}

/// Cached enemy-redacted hero sheet worn by a disguising illusion when its real hero is hidden.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedHeroSheet {
    pub body: UnitView,
    pub base_move_speed: i32,
    pub attack_point_ms: u32,
    pub attack_backswing_ms: u32,
    override_evasion: bool,
    mana_offset_fp: i64,
    last_tick: u32,
}

impl CachedHeroSheet {
    /// Builds a cached sheet from a hero's [`UnitView`], redacting own-side fields and clearing
    /// body-specific vectors that [`wear_sheet`] never copies.
    #[must_use]
    pub fn from_hero(
        mut body: UnitView,
        base_move_speed: i32,
        attack_point_ms: u32,
        attack_backswing_ms: u32,
        illusion_mana: i32,
        illusion_evasion: Fixed,
        tick: Tick,
    ) -> Self {
        body.seen_by = None;
        body.vision_grant = None;
        body.effects.clear();
        body.barriers.clear();
        let look = body.look;
        body.scrub_enemy_fields(|ability| crate::redact_enemy_ability_for_look(ability, look));
        crate::redact_enemy_cast(&mut body);
        for item in body.items.iter_mut().flatten().chain(&mut body.town_portal) {
            item.aim = crate::item_def(item.id).and_then(|def| def.aim);
        }
        let override_evasion = body.evasion != illusion_evasion;
        let mana_offset_fp = (i64::from(body.mana.clamp(0, body.max_mana))
            - i64::from(illusion_mana.clamp(0, body.max_mana)))
            * i64::from(Fixed::ONE.raw);
        Self {
            body,
            base_move_speed,
            attack_point_ms,
            attack_backswing_ms,
            override_evasion,
            mana_offset_fp,
            last_tick: tick.index(),
        }
    }

    /// Accumulates the difference between the worn hero's `mana_regen` and the illusion's own
    /// `mana_regen` so displayed mana matches the worn sheet's regen rate while reflecting real
    /// mana drain on the illusion.
    pub fn advance_mana(
        &mut self,
        illusion_mana: i32,
        illusion_mana_regen: Fixed,
        tick: Tick,
        tick_rate: u32,
    ) {
        let dt = tick.index().saturating_sub(self.last_tick);
        if dt == 0 {
            return;
        }
        let one = i64::from(Fixed::ONE.raw);
        let rate = i64::from(tick_rate.max(1));
        let delta_regen = i64::from(self.body.mana_regen.raw) - i64::from(illusion_mana_regen.raw);
        let step = (delta_regen * i64::from(dt)) / rate;
        let base = i64::from(illusion_mana.max(0)) * one;
        let cap = i64::from(self.body.max_mana.max(0)) * one;
        let total = (base + self.mana_offset_fp + step).clamp(0, cap);
        self.mana_offset_fp = total - base;
        self.last_tick = tick.index();
    }

    /// Builds a per-illusion [`CachedHeroSheet`] from a projected hero template, reusing
    /// caller-supplied vectors so illusion churn performs zero steady-state heap allocations.
    #[must_use]
    pub fn from_template_with_buffers(
        template: &Self,
        buffers: SheetBuffers,
        illusion_mana: i32,
        illusion_evasion: Fixed,
        tick: Tick,
    ) -> Self {
        let body = clone_sheet_body_with_buffers(
            &template.body,
            buffers.abilities,
            buffers.items,
            buffers.effects,
            buffers.barriers,
        );
        let override_evasion = body.evasion != illusion_evasion;
        let mana_offset_fp = (i64::from(body.mana.clamp(0, body.max_mana))
            - i64::from(illusion_mana.clamp(0, body.max_mana)))
            * i64::from(Fixed::ONE.raw);
        Self {
            body,
            base_move_speed: template.base_move_speed,
            attack_point_ms: template.attack_point_ms,
            attack_backswing_ms: template.attack_backswing_ms,
            override_evasion,
            mana_offset_fp,
            last_tick: tick.index(),
        }
    }

    /// Refreshes the cached sheet's stats and equipment from a newly-seen hero row while keeping
    /// the illusion's displayed mana evolving smoothly without snapping to the hero's current pool.
    pub fn refresh_from_hero(
        &mut self,
        next: Self,
        illusion_mana: i32,
        illusion_mana_regen: Fixed,
        illusion_evasion: Fixed,
        tick: Tick,
        tick_rate: u32,
    ) {
        self.refresh_from_hero_ref(
            &next,
            illusion_mana,
            illusion_mana_regen,
            illusion_evasion,
            tick,
            tick_rate,
        );
    }

    /// Same as [`Self::refresh_from_hero`], reusing `self.body`'s existing `Vec` buffers in place.
    pub fn refresh_from_hero_ref(
        &mut self,
        next: &Self,
        illusion_mana: i32,
        illusion_mana_regen: Fixed,
        illusion_evasion: Fixed,
        tick: Tick,
        tick_rate: u32,
    ) {
        self.advance_mana(illusion_mana, illusion_mana_regen, tick, tick_rate);
        let one = i64::from(Fixed::ONE.raw);
        let base = i64::from(illusion_mana.max(0)) * one;
        let cap = i64::from(next.body.max_mana.max(0)) * one;
        self.mana_offset_fp = (base + self.mana_offset_fp).clamp(0, cap) - base;
        self.override_evasion = next.body.evasion != illusion_evasion;
        let abilities = core::mem::take(&mut self.body.abilities);
        let items = core::mem::take(&mut self.body.items);
        let effects = core::mem::take(&mut self.body.effects);
        let barriers = core::mem::take(&mut self.body.barriers);
        self.body =
            clone_sheet_body_with_buffers(&next.body, abilities, items, effects, barriers);
        self.base_move_speed = next.base_move_speed;
        self.attack_point_ms = next.attack_point_ms;
        self.attack_backswing_ms = next.attack_backswing_ms;
    }

    /// Whole-point displayed mana combining the illusion's own pool with accumulated regen delta.
    #[must_use]
    pub fn shown_mana(&self, illusion_mana: i32, illusion_max_mana: i32) -> i32 {
        let base_mana = if illusion_max_mana == self.body.max_mana {
            illusion_mana.clamp(0, self.body.max_mana)
        } else if illusion_max_mana > 0 && self.body.max_mana > 0 {
            let scaled = (i64::from(illusion_mana) * i64::from(self.body.max_mana))
                / i64::from(illusion_max_mana);
            let lo = if illusion_mana > 0 { 1 } else { 0 };
            scaled.clamp(lo, i64::from(self.body.max_mana)) as i32
        } else {
            illusion_mana.clamp(0, self.body.max_mana)
        };
        if self.mana_offset_fp == 0 {
            return base_mana;
        }
        let one = i64::from(Fixed::ONE.raw);
        let cap = i64::from(self.body.max_mana.max(0)) * one;
        let total = (i64::from(base_mana) * one + self.mana_offset_fp).clamp(0, cap);
        if total <= 0 || self.body.max_mana <= 0 {
            0
        } else {
            (((total + one / 2) / one) as i32)
                .max(1)
                .min(self.body.max_mana)
        }
    }
}

/// Applies a [`CachedHeroSheet`] onto a visible opposing disguising illusion, scaling its attack
/// progress and activity rate to the worn hero's stats without revealing the hero's hidden state.
pub fn apply_cached_hero_sheet(
    illusion: &mut UnitView,
    now: Tick,
    actual_attack_speed: Fixed,
    actual_attack_point_ms: u32,
    sheet: &CachedHeroSheet,
) {
    let illusion_mana = illusion.mana;
    let illusion_max_mana = illusion.max_mana;
    let illusion_evasion = illusion.evasion;
    let illusion_moving = (illusion.activity.modifiers.bits & ActivityFlags::MOVING) != 0;
    illusion.action = worn_attack_phase(
        illusion.action,
        now,
        actual_attack_speed,
        actual_attack_point_ms,
        sheet.body.attack_speed,
        sheet.attack_point_ms,
        sheet.attack_backswing_ms,
    );
    let hero_activity = sheet.body.activity;
    let hero_move_speed = sheet.body.move_speed;
    let hero_attack_speed = sheet.body.attack_speed;
    wear_sheet_ref(illusion, &sheet.body);
    if !sheet.override_evasion {
        illusion.evasion = illusion_evasion;
    }
    illusion.mana = sheet.shown_mana(illusion_mana, illusion_max_mana);
    illusion.activity = wear_disguise_activity(
        hero_activity,
        illusion_moving,
        hero_move_speed,
        sheet.base_move_speed,
        hero_attack_speed,
        illusion.action.map(|action| action.phase),
    );
}

/// Updates a viewer's known planted trees with viewer-local ids, retaining fogged trees until
/// their spot is seen empty again.
pub fn project_planted_trees(
    known: &mut BTreeMap<u32, PlantedTreeView>,
    raw_to_local: &mut BTreeMap<u32, u32>,
    next_id: &mut u32,
    raw: &[PlantedTreeView],
    sees_point: impl Fn(Vec2) -> bool,
) -> Vec<PlantedTreeView> {
    let raw_ids: BTreeSet<u32> = raw.iter().map(|tree| tree.id).collect();
    for tree in raw {
        if sees_point(tree.pos) {
            let local_id = *raw_to_local.entry(tree.id).or_insert_with(|| {
                let id = *next_id;
                *next_id = id.saturating_add(1);
                id
            });
            let mut local = *tree;
            local.id = local_id;
            known.insert(tree.id, local);
        }
    }
    known.retain(|id, tree| raw_ids.contains(id) || !sees_point(tree.pos));
    raw_to_local.retain(|id, _| known.contains_key(id));
    let mut out: Vec<PlantedTreeView> = known.values().copied().collect();
    out.sort_unstable_by_key(|tree| tree.id);
    out
}
