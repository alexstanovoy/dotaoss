//! Team-perspective Fog-of-War projection for spectator [`WorldView`] snapshots and [`ServerMsg`]
//! streams (e.g. `.brp` replay playback and pretrain dataset projection).
//!
//! Mirrors `bota_server`'s side-projection rules so no enemy private cooldowns, mutes, cast rates,
//! economy, aggro, tethers, talents, or fogged units leak across teams.

use std::collections::{BTreeMap, BTreeSet};

use bota_proto::{
    AbilityId, EffectId, EntityId, EventKind, Fixed, HeroId, SeenBy, ServerMsg, SlotId, Team,
    UnitKind, Vec2, WorldView,
};

/// Projects a fogless spectator [`WorldView`] into a strict single-team FoW view for `team`.
///
/// Strips:
/// - units, loot, runes, and projectiles not seen by `team` (`seen_by.by(team) == false`),
///   then clears `seen_by` on every surviving entry;
/// - enemy ability cooldowns, `learnable`, charges, and charge restore timers;
/// - enemy item & Town Portal cooldowns, `mute_left`, `selling`, `locked`, `disassembly`, and
///   stored `rune`;
/// - enemy `queue`, `ability_layout_epoch`, `active_item`, `cast_rates`, non-neutral `cast`,
///   wrong-side `vision_grant`, and `own_side_only` effects (including enemy `ILLUSION` tags);
/// - invisible effect casters (scrubbed to `None` while keeping the effect, matching
///   `bota_server::World::project_effect`) and projectile sources/targets (preserving attack
///   missiles on visible loot);
/// - enemy hero `aggro` target/draw_wait, all enemy/neutral windup swings, and holds on unseen
///   targets;
/// - enemy player private economy/xp/stash/kit/upgrades/buyback/courier state, fogged/illusion-
///   ambiguous `PlayerView::unit`, and fogged `seen_at`;
/// - opposing `order_delays`, `stock`, `glyphs` cooldown/charges, fogged enemy `talents` and
///   enemy `may_learn*`, opposing `tethers`, opposing `lairs.alive_known_by`, unowned
///   Prognosticate predictions, hidden enemy fountain `teleports`, and fogged enemy `ground_zones`.
#[must_use]
pub fn project_view_for_team(src: &WorldView, team: Team) -> WorldView {
    let mut v = src.clone();
    v.viewer = Some(team);

    let all_vision = v.cheats.is_some_and(|c| c.all_vision);
    v.units.retain(|u| {
        u.seen_by.is_none_or(|s| s.by(team))
            && (all_vision
                || u.team == team
                || !u.effects.iter().any(|e| e.id == EffectId::SHADOW_DANCE))
    });
    let visible_units: BTreeSet<EntityId> = v.units.iter().map(|u| u.id).collect();
    let unit_meta: BTreeMap<EntityId, (Team, UnitKind)> =
        v.units.iter().map(|u| (u.id, (u.team, u.kind))).collect();

    // Capture visible enemy hero & illusion presence BEFORE stripping `own_side_only` effects.
    let mut visible_enemy_heroes: BTreeSet<(Team, HeroId)> = BTreeSet::new();
    let mut enemy_has_illusion: BTreeSet<(Team, HeroId)> = BTreeSet::new();
    let mut own_vision_sources: Vec<(Vec2, Fixed)> = Vec::new();
    let mut has_prognosticate = false;
    for u in &v.units {
        if u.team == team {
            if u.vision_radius > Fixed::ZERO {
                own_vision_sources.push((u.pos, u.vision_radius));
            }
            if !has_prognosticate
                && u.abilities
                    .iter()
                    .any(|ab| ab.id == AbilityId::PROGNOSTICATE)
            {
                has_prognosticate = true;
            }
        } else if u.kind == UnitKind::Hero
            && let Some(hid) = u.hero
        {
            visible_enemy_heroes.insert((u.team, hid));
            if u.effects.iter().any(|e| e.id == EffectId::ILLUSION) {
                enemy_has_illusion.insert((u.team, hid));
            }
        }
    }

    for u in &mut v.units {
        u.seen_by = None;
        u.vision_grant = u.vision_grant.filter(|(side, _)| *side == team);
        for e in &mut u.effects {
            if let Some(c) = e.caster {
                let keep = visible_units.contains(&c)
                    && (e.id != EffectId::NAGA_EELSKIN
                        || unit_meta.get(&c).is_some_and(|&(t, _)| t == team));
                if !keep {
                    e.caster = None;
                }
            }
        }
        if u.team != team {
            u.queue.clear();
            u.ability_layout_epoch = 0;
            u.active_item = None;
            u.cast_rates = None;
            if u.team != Team::Neutral {
                u.cast = None;
            }
            for ab in &mut u.abilities {
                ab.cooldown_left = 0;
                ab.learnable = None;
                ab.charges = 0;
                ab.charge_restore_left = 0;
            }
            for it in u.items.iter_mut().flatten().chain(&mut u.town_portal) {
                it.cooldown_left = 0;
                it.mute_left = 0;
                it.selling = None;
                it.locked = None;
                it.disassembly = None;
                it.rune = None;
            }
            u.effects
                .retain(|e| bota_core::effect_def(e.id).is_none_or(|d| !d.own_side_only));
            let sighted_objective = matches!(
                u.kind,
                UnitKind::Shrine | UnitKind::Watcher | UnitKind::LotusPool
            );
            let has_sighted_effect = u
                .effects
                .iter()
                .any(|e| bota_core::effect_def(e.id).is_some_and(|d| d.sighted_only));
            if (sighted_objective || has_sighted_effect)
                && !own_vision_sources
                    .iter()
                    .any(|&(pos, rad)| pos.within(u.pos, rad))
            {
                u.effects
                    .retain(|e| bota_core::effect_def(e.id).is_none_or(|d| !d.sighted_only));
                match u.kind {
                    UnitKind::Shrine => u.gathering = None,
                    UnitKind::Watcher => u.lit_for = None,
                    UnitKind::LotusPool if u.gathering.is_some_and(|g| g.side != team) => {
                        u.gathering = None;
                    }
                    _ => {}
                }
            }
        }
    }

    v.loot.retain(|l| l.seen_by.is_none_or(|s| s.by(team)));
    let visible_loot: BTreeSet<EntityId> = v.loot.iter().map(|l| l.id).collect();
    for l in &mut v.loot {
        l.seen_by = None;
    }

    v.runes.retain(|r| r.seen_by.is_none_or(|s| s.by(team)));
    for r in &mut v.runes {
        r.seen_by = None;
    }

    v.projectiles
        .retain(|p| p.seen_by.is_none_or(|s| s.by(team)));
    for p in &mut v.projectiles {
        p.seen_by = None;
        if let Some(s) = p.source
            && !visible_units.contains(&s)
        {
            p.source = None;
        }
        if let Some(t) = p.target
            && !visible_units.contains(&t)
            && !(p.inflictor.is_none() && visible_loot.contains(&t))
        {
            p.target = None;
        }
    }

    v.aggro.retain_mut(|entry| {
        let Some(&(u_team, u_kind)) = unit_meta.get(&entry.unit) else {
            return false;
        };
        let own = u_team == team;
        if !own {
            entry.swing = None;
        }
        if !own && u_kind == UnitKind::Hero {
            entry.target = None;
            entry.draw_wait = None;
        }
        if entry
            .target
            .is_some_and(|t| !visible_units.contains(&t) && !visible_loot.contains(&t))
        {
            entry.target = None;
        }
        if entry.target.is_none() {
            entry.held_for = None;
        }
        if entry.swing.is_some_and(|s| {
            !visible_units.contains(&s.target) && !visible_loot.contains(&s.target)
        }) {
            entry.swing = None;
        }
        let quiet = entry.target.is_none()
            && entry.swing.is_none()
            && entry.draw_wait.is_none_or(|w| w == 0)
            && !entry.returning;
        !quiet
    });

    let mut team_slots: BTreeSet<SlotId> = BTreeSet::new();
    let mut enemy_visible_slots: BTreeSet<SlotId> = BTreeSet::new();
    let mut visible_player_body_by_slot: BTreeSet<SlotId> = BTreeSet::new();
    for pl in &mut v.players {
        if pl.team == team {
            team_slots.insert(pl.slot);
            if pl.unit.is_some_and(|uid| visible_units.contains(&uid)) {
                visible_player_body_by_slot.insert(pl.slot);
            }
        } else {
            let real_visible = pl.unit.is_some_and(|uid| visible_units.contains(&uid));
            if real_visible {
                visible_player_body_by_slot.insert(pl.slot);
            }
            let has_illusion = enemy_has_illusion.contains(&(pl.team, pl.hero));
            let any_body_visible =
                real_visible || visible_enemy_heroes.contains(&(pl.team, pl.hero));
            if any_body_visible {
                enemy_visible_slots.insert(pl.slot);
            }
            if !real_visible || has_illusion {
                pl.unit = None;
            }
            if !any_body_visible {
                pl.seen_at = None;
            }
            pl.xp = 0;
            pl.creep_score = None;
            pl.gold = None;
            pl.backpack = None;
            pl.buyback = None;
            pl.stash = None;
            pl.kit = None;
            pl.upgrades = None;
            pl.scepter_active = None;
            pl.current_net_worth = None;
            pl.courier_bag = None;
            pl.courier_respawn_left = None;
        }
    }

    v.order_delays.retain(|d| team_slots.contains(&d.slot));
    v.stock.retain(|s| s.team == team);

    for g in &mut v.glyphs {
        if g.team != team {
            g.ready_after = None;
            g.charges = None;
        }
    }

    v.talents
        .retain(|t| team_slots.contains(&t.slot) || enemy_visible_slots.contains(&t.slot));
    for t in &mut v.talents {
        if !team_slots.contains(&t.slot) {
            t.may_learn = None;
            t.may_learn_attribute_bonus = None;
        }
    }

    v.tethers.retain(|t| t.viewer == team);

    if !has_prognosticate {
        v.predicted_power_rune = None;
    }
    for l in &mut v.lairs {
        match team {
            Team::Radiant => l.alive_known_by.dire = false,
            Team::Dire => l.alive_known_by.radiant = false,
            Team::Neutral => l.alive_known_by = SeenBy::default(),
        }
        if !has_prognosticate {
            l.predicted_respawn_at = None;
        }
    }

    v.teleports.retain(|tp| {
        if tp.team == team {
            return true;
        }
        match unit_meta.get(&tp.building) {
            Some(&(_, UnitKind::Fountain)) => {
                visible_player_body_by_slot.contains(&tp.slot)
                    || own_vision_sources
                        .iter()
                        .any(|&(pos, rad)| pos.within(tp.destination, rad))
            }
            Some(_) => true,
            None => false,
        }
    });

    v.ground_zones.retain(|z| {
        z.team == team
            || own_vision_sources
                .iter()
                .any(|&(pos, rad)| pos.within(z.center, rad))
    });

    if !v.skipped_ticks.is_empty() {
        let ev_ctx = EventProjectionCtx {
            team,
            team_slots: &team_slots,
            enemy_visible_slots: &enemy_visible_slots,
            visible_units: &visible_units,
            unit_meta: &unit_meta,
            own_vision_sources: &own_vision_sources,
        };
        for skipped in &mut v.skipped_ticks {
            skipped.events = project_events_inner(&skipped.events, &ev_ctx);
        }
    }

    v
}

struct EventProjectionCtx<'a> {
    team: Team,
    team_slots: &'a BTreeSet<SlotId>,
    enemy_visible_slots: &'a BTreeSet<SlotId>,
    visible_units: &'a BTreeSet<EntityId>,
    unit_meta: &'a BTreeMap<EntityId, (Team, UnitKind)>,
    own_vision_sources: &'a [(Vec2, Fixed)],
}

impl EventProjectionCtx<'_> {
    fn sees_point(&self, at: Vec2) -> bool {
        self.own_vision_sources
            .iter()
            .any(|&(pos, rad)| pos.within(at, rad))
    }

    fn is_own_unit(&self, id: EntityId) -> bool {
        self.unit_meta
            .get(&id)
            .is_some_and(|&(t, _)| t == self.team)
    }
}

fn project_events_inner(events: &[EventKind], ctx: &EventProjectionCtx<'_>) -> Vec<EventKind> {
    let mut out = Vec::with_capacity(events.len());
    for ev in events {
        let mut ev = ev.clone();
        let keep = match &mut ev {
            EventKind::Scan { team, .. } => *team == ctx.team,
            EventKind::ItemBought { slot, .. } => ctx.team_slots.contains(slot),
            EventKind::NeutralCrafting(view) => ctx.team_slots.contains(&view.slot),
            EventKind::NeutralEquipped { slot, .. } => {
                ctx.team_slots.contains(slot) || ctx.enemy_visible_slots.contains(slot)
            }
            EventKind::NeutralSlotState { slot, ready_at, .. } => {
                if ctx.team_slots.contains(slot) {
                    true
                } else if ctx.enemy_visible_slots.contains(slot) {
                    *ready_at = 0;
                    true
                } else {
                    false
                }
            }
            EventKind::Died { awards, .. } => {
                if let Some(list) = awards {
                    list.retain(|award| award.team == ctx.team);
                    if list.is_empty() {
                        *awards = None;
                    }
                }
                true
            }
            EventKind::AbilityCast { caster, .. } => ctx.visible_units.contains(caster),
            EventKind::LevelUp { unit, .. } | EventKind::RuneActivated { unit, .. } => {
                ctx.visible_units.contains(unit)
            }
            EventKind::RuneBottled { unit, .. } => ctx.is_own_unit(*unit),
            EventKind::Damaged {
                source,
                target,
                inflictor,
                ..
            }
            | EventKind::Healed {
                source,
                target,
                inflictor,
                ..
            } => {
                if !ctx.visible_units.contains(target) {
                    false
                } else {
                    if source.is_some_and(|s| !ctx.visible_units.contains(&s)) {
                        *source = None;
                        *inflictor = None;
                    }
                    true
                }
            }
            EventKind::Missed { source, target } => {
                if !ctx.visible_units.contains(target) {
                    false
                } else {
                    if source.is_some_and(|s| !ctx.visible_units.contains(&s)) {
                        *source = None;
                    }
                    true
                }
            }
            EventKind::AttackLaunched { attacker, target } => {
                if !ctx.visible_units.contains(attacker) {
                    false
                } else {
                    if target.is_some_and(|t| !ctx.visible_units.contains(&t)) {
                        *target = None;
                    }
                    true
                }
            }
            EventKind::ItemUsed {
                caster, at, target, ..
            } => {
                let caster_vis = caster.is_some_and(|c| ctx.visible_units.contains(&c));
                let target_vis = target.is_some_and(|t| ctx.visible_units.contains(&t));
                let at_vis = at.is_some_and(|p| ctx.sees_point(p));
                if !caster_vis && !target_vis && !at_vis {
                    false
                } else {
                    if !caster_vis {
                        *caster = None;
                    }
                    if !target_vis {
                        *target = None;
                    }
                    if !caster_vis && !at_vis {
                        *at = None;
                    }
                    true
                }
            }
            EventKind::Landed { caster, at, .. } => {
                let caster_vis = caster.is_some_and(|c| ctx.visible_units.contains(&c));
                if !caster_vis && !ctx.sees_point(*at) {
                    false
                } else {
                    if !caster_vis {
                        *caster = None;
                    }
                    true
                }
            }
            EventKind::TreeFelled { at, by } => {
                let by_own = by.is_some_and(|b| ctx.is_own_unit(b));
                if !by_own && !ctx.sees_point(*at) {
                    false
                } else {
                    if by.is_some_and(|b| !ctx.visible_units.contains(&b)) {
                        *by = None;
                    }
                    true
                }
            }
            EventKind::TreeGrew { at } | EventKind::RuneSpawned { at, .. } => ctx.sees_point(*at),
            EventKind::RuneDenied { unit, team, at, .. } => {
                *team == ctx.team || (ctx.visible_units.contains(unit) && ctx.sees_point(*at))
            }
            EventKind::Captured { by, .. } | EventKind::ShrineActivated { by, .. } => {
                if by.is_some_and(|b| !ctx.visible_units.contains(&b)) {
                    *by = None;
                }
                true
            }
            EventKind::LotusPlucked { unit, .. } | EventKind::GateWarped { unit, .. } => {
                if unit.is_some_and(|u| !ctx.visible_units.contains(&u)) {
                    *unit = None;
                }
                true
            }
            EventKind::StructureDestroyed { .. }
            | EventKind::Teleported { .. }
            | EventKind::LotusGrown { .. }
            | EventKind::BossFell { .. }
            | EventKind::ItemDestroyed { .. }
            | EventKind::ItemTaken { .. }
            | EventKind::ItemPlaced { .. }
            | EventKind::BossRoared { .. }
            | EventKind::MegaCreeps { .. }
            | EventKind::BoughtBack { .. }
            | EventKind::RetiredItemState { .. } => true,
        };
        if keep {
            out.push(ev);
        }
    }
    out
}

/// Projects an event batch against a tick's [`WorldView`] (either already team-projected or raw
/// spectator) so enemy private events (`ItemBought`, `NeutralCrafting`, fogged `NeutralEquipped`,
/// enemy `NeutralSlotState::ready_at`, fogged casts/damage/heals/trees/runes, opposing `Scan`,
/// and opposing `Died::awards`) never leak across teams.
#[must_use]
pub fn project_events_for_team(
    events: &[EventKind],
    view: &WorldView,
    team: Team,
) -> Vec<EventKind> {
    let all_vision = view.cheats.is_some_and(|c| c.all_vision);
    let mut visible_units = BTreeSet::new();
    let mut unit_meta = BTreeMap::new();
    let mut visible_enemy_heroes = BTreeSet::new();
    let mut own_vision_sources = Vec::new();
    for u in &view.units {
        let visible = u.seen_by.is_none_or(|s| s.by(team))
            && (all_vision
                || u.team == team
                || !u.effects.iter().any(|e| e.id == EffectId::SHADOW_DANCE));
        if !visible {
            continue;
        }
        visible_units.insert(u.id);
        unit_meta.insert(u.id, (u.team, u.kind));
        if u.team == team {
            if u.vision_radius > Fixed::ZERO {
                own_vision_sources.push((u.pos, u.vision_radius));
            }
        } else if u.kind == UnitKind::Hero
            && let Some(hid) = u.hero
        {
            visible_enemy_heroes.insert((u.team, hid));
        }
    }
    let mut team_slots = BTreeSet::new();
    let mut enemy_visible_slots = BTreeSet::new();
    for pl in &view.players {
        if pl.team == team {
            team_slots.insert(pl.slot);
        } else if pl.unit.is_some_and(|uid| visible_units.contains(&uid))
            || visible_enemy_heroes.contains(&(pl.team, pl.hero))
        {
            enemy_visible_slots.insert(pl.slot);
        }
    }
    let ctx = EventProjectionCtx {
        team,
        team_slots: &team_slots,
        enemy_visible_slots: &enemy_visible_slots,
        visible_units: &visible_units,
        unit_meta: &unit_meta,
        own_vision_sources: &own_vision_sources,
    };
    project_events_inner(events, &ctx)
}

/// Projects a [`ServerMsg`] from a fogless spectator stream into a single-team perspective
/// without view context (filtering snapshots, opposing `Scan`, and opposing `Died::awards`).
///
/// When the current tick's [`WorldView`] is available (e.g. sequential `.brp` replay playback),
/// prefer [`project_msg_for_team_with_view`] to also redact view-dependent events and enemy orders.
#[must_use]
pub fn project_msg_for_team(msg: &ServerMsg, team: Team) -> ServerMsg {
    project_msg_for_team_with_view(msg, None, team)
}

/// Projects a [`ServerMsg`] from a fogless spectator stream into a single-team perspective,
/// using the current tick's [`WorldView`] when available to enforce full event and order FoW.
#[must_use]
pub fn project_msg_for_team_with_view(
    msg: &ServerMsg,
    view: Option<&WorldView>,
    team: Team,
) -> ServerMsg {
    match msg {
        ServerMsg::Snapshot { view } => ServerMsg::Snapshot {
            view: project_view_for_team(view, team),
        },
        ServerMsg::Events { tick, events } => ServerMsg::Events {
            tick: *tick,
            events: match view {
                Some(v) => project_events_for_team(events, v, team),
                None => events
                    .iter()
                    .filter_map(|ev| match ev {
                        EventKind::Scan { team: t, .. } if *t != team => None,
                        EventKind::Died {
                            awards: Some(list), ..
                        } => {
                            let mut cloned = ev.clone();
                            if let EventKind::Died { awards, .. } = &mut cloned {
                                let filtered: Vec<_> =
                                    list.iter().copied().filter(|a| a.team == team).collect();
                                *awards = (!filtered.is_empty()).then(|| Box::new(filtered));
                            }
                            Some(cloned)
                        }
                        _ => Some(ev.clone()),
                    })
                    .collect(),
            },
        },
        ServerMsg::Orders { tick, orders } => ServerMsg::Orders {
            tick: *tick,
            orders: match view {
                Some(v) => {
                    let team_slots: BTreeSet<SlotId> = v
                        .players
                        .iter()
                        .filter(|p| p.team == team)
                        .map(|p| p.slot)
                        .collect();
                    orders
                        .iter()
                        .filter(|o| team_slots.contains(&o.slot))
                        .copied()
                        .collect()
                }
                None => orders.clone(),
            },
        },
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bota_proto::{
        AbilityView, AggroView, Aim, Angle, Attributes, CastView, EffectView, GlyphView,
        GroundZoneView, Inflictor, ItemId, ItemView, LairView, OrderDelayView, PlayerView,
        StatusFlags, StockView, SwingView, TalentView, Talents, TeleportView, TetherView, UnitView,
    };

    fn test_hero(
        id: EntityId,
        team: Team,
        slot: SlotId,
        hero: HeroId,
        seen_by: SeenBy,
    ) -> UnitView {
        UnitView {
            id,
            kind: UnitKind::Hero,
            team,
            pos: Vec2::from_ints(500, 500),
            facing: Angle::default(),
            hp: 600,
            max_hp: 600,
            mana: 300,
            max_mana: 300,
            move_speed: Fixed::from_int(300),
            attack_damage: 50,
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::from_int(150),
            attack_time: 1700,
            attack_point: 300,
            attack_speed: 100,
            attack_speed_fraction: 0,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            vision_radius: Fixed::from_int(1800),
            true_sight_radius: Fixed::ZERO,
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(hero),
            owner: Some(slot),
            level: 10,
            abilities: vec![AbilityView {
                id: AbilityId::MEAT_HOOK,
                level: 4,
                max_level: 4,
                cooldown_left: 150,
                mana_cost: 110,
                range: 1300,
                aim: Aim::Point,
                passive: false,
                on: false,
                can_level: false,
                learnable: Some(true),
                charges: 2,
                charge_restore_left: 40,
            }],
            items: vec![Some(ItemView {
                id: ItemId::BLINK_DAGGER,
                charges: None,
                cooldown_left: 120,
                mute_left: 90,
                mode: None,
                mana_cost: 0,
                range: 1200,
                aim: Some(Aim::Point),
                for_sale: false,
                owner: slot,
                selling: Some(true),
                dispenser: None,
                locked: Some(true),
                disassembly: None,
                rune: None,
                expires_in: None,
                level: 1,
            })],
            effects: vec![EffectView {
                id: EffectId::ILLUSION,
                ticks_left: Some(200),
                stacks: None,
                caster: None,
                inflictor: None,
                ticks_total: Some(200),
            }],
            town_portal: Some(ItemView {
                id: ItemId::TOWN_PORTAL_SCROLL,
                charges: Some(1),
                cooldown_left: 240,
                mute_left: 30,
                mode: None,
                mana_cost: 75,
                range: 0,
                aim: Some(Aim::Building),
                for_sale: false,
                owner: slot,
                selling: Some(false),
                dispenser: None,
                locked: Some(false),
                disassembly: None,
                rune: None,
                expires_in: None,
                level: 1,
            }),
            neutral: None,
            cast: Some(CastView {
                ability: Some(AbilityId::MEAT_HOOK),
                goes_off_in: 5,
            }),
            queue: Vec::new(),
            seen_by: Some(seen_by),
            hit_health: None,
            vision_grant: Some((team, Fixed::from_int(300))),
            cast_rates: Some((8500, 10000)),
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            ability_layout_epoch: 2,
            active_item: None,
        }
    }

    fn test_player(slot: SlotId, team: Team, hero: HeroId, unit: EntityId) -> PlayerView {
        PlayerView {
            slot,
            team,
            hero,
            unit: Some(unit),
            level: 10,
            xp: 4000,
            gold: Some(1200),
            stash: Some(vec![None; 6]),
            kit: None,
            kills: 1,
            deaths: 0,
            assists: 0,
            last_hits: 0,
            denies: 0,
            respawn_left: 0,
            creep_score: None,
            seen_at: Some(50),
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: None,
            scepter_active: Some(true),
            current_net_worth: Some(3000),
            courier_bag: None,
            courier_respawn_left: None,
        }
    }

    #[test]
    fn project_view_for_team_strips_enemy_private_fields_and_preserves_own_side() {
        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let enemy_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let enemy_ill_id = EntityId {
            idx: 3,
            generation: 1,
        };
        let enemy_fog_id = EntityId {
            idx: 4,
            generation: 1,
        };
        let fountain_id = EntityId {
            idx: 5,
            generation: 1,
        };

        let mut own_hero = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        // An own-side effect cast by a fogged enemy must keep the effect and scrub only `caster`
        // (matching `bota_server/src/game/project.rs::project_effect`), preserving debuffs and
        // cross-hero `EffectId::ILLUSION` tags when the enemy hero steps into fog.
        own_hero.effects = vec![EffectView {
            id: EffectId::ILLUSION,
            ticks_left: Some(100),
            stacks: None,
            caster: Some(enemy_fog_id),
            inflictor: None,
            ticks_total: Some(100),
        }];
        let mut enemy_real = test_hero(
            enemy_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        enemy_real.effects.clear();
        let enemy_ill = test_hero(
            enemy_ill_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        let enemy_fog = test_hero(
            enemy_fog_id,
            Team::Dire,
            SlotId(6),
            HeroId::SLARK,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );
        let mut dire_fountain = test_hero(
            fountain_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        dire_fountain.kind = UnitKind::Fountain;
        dire_fountain.hero = None;
        dire_fountain.owner = None;
        dire_fountain.pos = Vec2::from_ints(14000, 14000);

        let view = WorldView {
            tick: 50,
            viewer: None,
            units: vec![own_hero, enemy_real, enemy_ill, enemy_fog, dire_fountain],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::LINA, enemy_id),
                test_player(SlotId(6), Team::Dire, HeroId::SLARK, enemy_fog_id),
            ],
            order_delays: vec![
                OrderDelayView {
                    slot: SlotId(0),
                    ticks: 1,
                    settled: None,
                },
                OrderDelayView {
                    slot: SlotId(5),
                    ticks: 2,
                    settled: None,
                },
            ],
            stock: vec![
                StockView {
                    team: Team::Radiant,
                    item: ItemId::OBSERVER_WARD,
                    left: 2,
                    max: 4,
                    restock_left: 100,
                },
                StockView {
                    team: Team::Dire,
                    item: ItemId::OBSERVER_WARD,
                    left: 1,
                    max: 4,
                    restock_left: 50,
                },
            ],
            glyphs: vec![
                GlyphView {
                    team: Team::Radiant,
                    ready_in: 0,
                    active_for: 0,
                    ready_after: Some(0),
                    charges: Some(1),
                },
                GlyphView {
                    team: Team::Dire,
                    ready_in: 0,
                    active_for: 0,
                    ready_after: Some(900),
                    charges: Some(0),
                },
            ],
            talents: vec![
                TalentView {
                    slot: SlotId(0),
                    learned: Talents::default(),
                    learnable: Talents::default(),
                    attribute_bonus: 0,
                    attribute_bonus_learnable: false,
                    may_learn: Some(Talents::default()),
                    may_learn_attribute_bonus: Some(false),
                },
                TalentView {
                    slot: SlotId(5),
                    learned: Talents::default(),
                    learnable: Talents::default(),
                    attribute_bonus: 0,
                    attribute_bonus_learnable: false,
                    may_learn: Some(Talents::default()),
                    may_learn_attribute_bonus: Some(false),
                },
                TalentView {
                    slot: SlotId(6),
                    learned: Talents::default(),
                    learnable: Talents::default(),
                    attribute_bonus: 0,
                    attribute_bonus_learnable: false,
                    may_learn: Some(Talents::default()),
                    may_learn_attribute_bonus: Some(false),
                },
            ],
            aggro: vec![AggroView {
                unit: enemy_id,
                target: Some(own_id),
                swing: Some(SwingView {
                    target: own_id,
                    strike_in: 4,
                }),
                hold_left: 0,
                chase_left: 0,
                draw_cooldown: 0,
                returning: false,
                held_for: Some(5),
                chased_for: None,
                draw_wait: Some(15),
            }],
            tethers: vec![TetherView {
                id: EntityId {
                    idx: 90,
                    generation: 1,
                },
                inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
                viewer: Team::Dire,
                source: Some(enemy_id),
                head: None,
                spans: Vec::new(),
            }],
            lairs: vec![LairView {
                lair: 0,
                fell_at: Some(10),
                alive_known_by: SeenBy {
                    radiant: true,
                    dire: true,
                },
                falls: 1,
                predicted_respawn_at: Some(5000),
            }],
            predicted_power_rune: Some(Vec2::from_ints(9000, 9000)),
            teleports: vec![TeleportView {
                slot: SlotId(6),
                team: Team::Dire,
                building: fountain_id,
                destination: Vec2::from_ints(14000, 14000),
                ticks_left: 60,
                ticks_total: 90,
            }],
            ground_zones: vec![GroundZoneView {
                id: 0,
                ability: AbilityId::MACROPYRE,
                team: Team::Dire,
                center: Vec2::from_ints(14000, 14000),
                radius: 260,
                remaining_ticks: 100,
            }],
            ..Default::default()
        };

        let rad = project_view_for_team(&view, Team::Radiant);
        assert_eq!(rad.viewer, Some(Team::Radiant));
        assert!(rad.unit(enemy_fog_id).is_none());

        let own = rad.unit(own_id).unwrap();
        assert_eq!(own.effects.len(), 1);
        assert_eq!(own.effects[0].id, EffectId::ILLUSION);
        assert_eq!(own.effects[0].caster, None);
        assert_eq!(own.abilities[0].cooldown_left, 150);
        assert_eq!(own.items[0].as_ref().unwrap().cooldown_left, 120);
        assert_eq!(own.items[0].as_ref().unwrap().mute_left, 90);
        assert_eq!(own.cast_rates, Some((8500, 10000)));
        assert_eq!(
            own.vision_grant,
            Some((Team::Radiant, Fixed::from_int(300)))
        );

        let enemy = rad.unit(enemy_id).unwrap();
        assert_eq!(enemy.abilities[0].cooldown_left, 0);
        assert_eq!(enemy.abilities[0].learnable, None);
        assert_eq!(enemy.abilities[0].charges, 0);
        assert_eq!(enemy.abilities[0].charge_restore_left, 0);
        assert_eq!(enemy.items[0].as_ref().unwrap().cooldown_left, 0);
        assert_eq!(enemy.items[0].as_ref().unwrap().mute_left, 0);
        assert_eq!(enemy.town_portal.as_ref().unwrap().cooldown_left, 0);
        assert_eq!(enemy.town_portal.as_ref().unwrap().mute_left, 0);
        assert_eq!(enemy.cast, None);
        assert_eq!(enemy.cast_rates, None);
        assert_eq!(enemy.vision_grant, None);

        // Enemy illusion tag stripped & PlayerView::unit withheld while same-side illusion is live.
        assert!(rad.unit(enemy_ill_id).unwrap().effects.is_empty());
        assert_eq!(rad.player(SlotId(5)).unwrap().unit, None);
        assert_eq!(rad.player(SlotId(6)).unwrap().unit, None);
        assert_eq!(rad.player(SlotId(6)).unwrap().seen_at, None);

        assert_eq!(rad.order_delays.len(), 1);
        assert_eq!(rad.stock.len(), 1);
        assert_eq!(rad.glyphs[1].ready_after, None);
        assert_eq!(rad.glyphs[1].charges, None);
        assert_eq!(rad.talents.len(), 2);
        assert_eq!(rad.talents[1].may_learn, None);
        assert!(rad.aggro.is_empty());
        assert!(rad.tethers.is_empty());
        assert!(!rad.lairs[0].alive_known_by.dire);
        assert!(rad.lairs[0].alive_known_by.radiant);
        assert_eq!(rad.lairs[0].predicted_respawn_at, None);
        assert_eq!(rad.predicted_power_rune, None);
        assert!(rad.teleports.is_empty());
        assert!(rad.ground_zones.is_empty());

        // Event filtering keeps own Scan and strips enemy Scan.
        let evs = ServerMsg::Events {
            tick: 50,
            events: vec![
                EventKind::Scan {
                    team: Team::Radiant,
                    charges: 1,
                    next_charge_in: None,
                    radars: Vec::new(),
                },
                EventKind::Scan {
                    team: Team::Dire,
                    charges: 0,
                    next_charge_in: Some(300),
                    radars: Vec::new(),
                },
            ],
        };
        let ServerMsg::Events { events, .. } = project_msg_for_team(&evs, Team::Radiant) else {
            panic!("expected Events");
        };
        assert_eq!(events.len(), 1);
        assert!(matches!(
            events[0],
            EventKind::Scan {
                team: Team::Radiant,
                ..
            }
        ));
    }

    #[test]
    fn project_view_and_events_enforce_truesight_immune_sighted_objectives_and_event_fow() {
        use bota_proto::{
            GatheringView, GoldAward, GoldAwardKind, NeutralCraftingView, Order, SkippedTick,
            SlotOrder, Target,
        };

        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let enemy_vis_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let enemy_fog_id = EntityId {
            idx: 3,
            generation: 1,
        };
        let slark_sd_id = EntityId {
            idx: 4,
            generation: 1,
        };
        let gate_id = EntityId {
            idx: 5,
            generation: 1,
        };
        let shrine_id = EntityId {
            idx: 6,
            generation: 1,
        };

        let mut own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        own.effects = vec![EffectView {
            id: EffectId::NAGA_EELSKIN,
            ticks_left: None,
            stacks: None,
            caster: Some(enemy_vis_id),
            inflictor: None,
            ticks_total: None,
        }];

        let mut enemy_vis = test_hero(
            enemy_vis_id,
            Team::Dire,
            SlotId(5),
            HeroId::NAGA_SIREN,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        enemy_vis.effects.clear();

        let enemy_fog = test_hero(
            enemy_fog_id,
            Team::Dire,
            SlotId(6),
            HeroId::LINA,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );

        // Even if `seen_by` were accidentally true, an enemy wearing SHADOW_DANCE must be hidden.
        let mut slark_sd = test_hero(
            slark_sd_id,
            Team::Dire,
            SlotId(7),
            HeroId::SLARK,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        slark_sd.effects = vec![EffectView {
            id: EffectId::SHADOW_DANCE,
            ticks_left: Some(90),
            stacks: None,
            caster: Some(slark_sd_id),
            inflictor: None,
            ticks_total: Some(120),
        }];

        let mut far_gate = test_hero(
            gate_id,
            Team::Neutral,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        far_gate.kind = UnitKind::TwinGate;
        far_gate.hero = None;
        far_gate.owner = None;
        far_gate.pos = Vec2::from_ints(14000, 14000);
        far_gate.effects = vec![EffectView {
            id: EffectId::TWIN_GATE_ACTIVE,
            ticks_left: Some(60),
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: Some(90),
        }];

        let mut far_shrine = far_gate.clone();
        far_shrine.id = shrine_id;
        far_shrine.kind = UnitKind::Shrine;
        far_shrine.effects.clear();
        far_shrine.gathering = Some(GatheringView {
            side: Team::Dire,
            progress: 1,
            ticks: 10,
        });

        let raw_events = vec![
            EventKind::ItemBought {
                slot: SlotId(0),
                item: ItemId::BLINK_DAGGER,
            },
            EventKind::ItemBought {
                slot: SlotId(5),
                item: ItemId::BLINK_DAGGER,
            },
            EventKind::NeutralCrafting(Box::new(NeutralCraftingView {
                slot: SlotId(5),
                madstone: 5,
                madstone_cap: Some(10),
                crafted_tier: 1,
                recrafts: 0,
                offer_tier: None,
                craft_cost: None,
                artifacts: Vec::new(),
                enchantments: Vec::new(),
            })),
            EventKind::NeutralSlotState {
                slot: SlotId(5),
                ready_at: 999,
                active: true,
                mana_cost: 50,
            },
            EventKind::NeutralSlotState {
                slot: SlotId(6),
                ready_at: 888,
                active: true,
                mana_cost: 50,
            },
            EventKind::AbilityCast {
                caster: enemy_fog_id,
                ability: AbilityId::LAGUNA_BLADE,
            },
            EventKind::Died {
                unit: enemy_vis_id,
                killer: Some(own_id),
                denied: false,
                gold: 0,
                bounty: Some(250),
                assists: 0,
                awards: Some(Box::new(vec![
                    GoldAward {
                        recipient: SlotId(0),
                        team: Team::Radiant,
                        kind: GoldAwardKind::KillBounty,
                        amount: 250,
                    },
                    GoldAward {
                        recipient: SlotId(5),
                        team: Team::Dire,
                        kind: GoldAwardKind::AssistGold,
                        amount: 50,
                    },
                ])),
                credited_hero: Some(Box::new(own_id)),
            },
        ];

        let view = WorldView {
            tick: 100,
            viewer: None,
            units: vec![own, enemy_vis, enemy_fog, slark_sd, far_gate, far_shrine],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::NAGA_SIREN, enemy_vis_id),
                test_player(SlotId(6), Team::Dire, HeroId::LINA, enemy_fog_id),
                test_player(SlotId(7), Team::Dire, HeroId::SLARK, slark_sd_id),
            ],
            skipped_ticks: vec![SkippedTick {
                tick: 99,
                events: raw_events.clone(),
            }],
            ..Default::default()
        };

        let rad = project_view_for_team(&view, Team::Radiant);
        assert!(
            rad.unit(slark_sd_id).is_none(),
            "TRUESIGHT_IMMUNE enemy wearing SHADOW_DANCE must be hidden"
        );
        assert_eq!(
            rad.unit(own_id).unwrap().effects[0].caster,
            None,
            "enemy NAGA_EELSKIN caster must be scrubbed"
        );
        assert!(
            rad.unit(gate_id).unwrap().effects.is_empty(),
            "sighted_only TWIN_GATE_FX must be stripped outside own vision"
        );
        assert_eq!(
            rad.unit(shrine_id).unwrap().gathering,
            None,
            "unsighted Shrine gathering must be stripped"
        );

        let check_events = |evs: &[EventKind]| {
            assert!(evs.iter().any(|e| matches!(
                e,
                EventKind::ItemBought {
                    slot: SlotId(0),
                    ..
                }
            )));
            assert!(
                !evs.iter().any(|e| matches!(
                    e,
                    EventKind::ItemBought {
                        slot: SlotId(5),
                        ..
                    }
                )),
                "enemy ItemBought must be stripped"
            );
            assert!(
                !evs.iter()
                    .any(|e| matches!(e, EventKind::NeutralCrafting(_))),
                "enemy NeutralCrafting must be stripped"
            );
            assert!(
                evs.iter().any(|e| matches!(
                    e,
                    EventKind::NeutralSlotState {
                        slot: SlotId(5),
                        ready_at: 0,
                        ..
                    }
                )),
                "visible enemy NeutralSlotState must have ready_at zeroed"
            );
            assert!(
                !evs.iter().any(|e| matches!(
                    e,
                    EventKind::NeutralSlotState {
                        slot: SlotId(6),
                        ..
                    }
                )),
                "fogged enemy NeutralSlotState must be stripped"
            );
            assert!(
                !evs.iter()
                    .any(|e| matches!(e, EventKind::AbilityCast { .. })),
                "fogged enemy AbilityCast must be stripped"
            );
            let died = evs
                .iter()
                .find(|e| matches!(e, EventKind::Died { .. }))
                .expect("Died preserved");
            if let EventKind::Died { awards, .. } = died {
                let awards = awards.as_ref().expect("own award kept");
                assert_eq!(awards.len(), 1);
                assert_eq!(awards[0].team, Team::Radiant);
            }
        };

        check_events(&rad.skipped_ticks[0].events);
        let projected_evs = project_events_for_team(&raw_events, &rad, Team::Radiant);
        check_events(&projected_evs);

        let orders_msg = ServerMsg::Orders {
            tick: 100,
            orders: vec![
                SlotOrder {
                    slot: SlotId(0),
                    unit: None,
                    order: Order::Move {
                        target: Target::None,
                    },
                    queue: false,
                },
                SlotOrder {
                    slot: SlotId(5),
                    unit: None,
                    order: Order::Move {
                        target: Target::None,
                    },
                    queue: false,
                },
            ],
        };
        let ServerMsg::Orders { orders, .. } =
            project_msg_for_team_with_view(&orders_msg, Some(&rad), Team::Radiant)
        else {
            panic!("expected Orders");
        };
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].slot, SlotId(0));
    }
}
