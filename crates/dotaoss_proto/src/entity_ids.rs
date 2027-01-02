//! Entity references mapped to the names visible to each side.

use crate::{EntityId, EventKind, LaterFact, SlotOrder, WorkshopCastabilityView, WorldView};

impl LaterFact {
    /// Calls `visit` on every entity handle carried by a post-freeze fact.
    /// Matched without `_` so any new variant declares its handle translation at compile time.
    pub fn visit_ids(&mut self, visit: &mut dyn FnMut(&mut EntityId)) {
        match self {
            LaterFact::Reserved => {}
            LaterFact::ChannelTotal {
                unit, resisted_by, ..
            } => {
                visit(unit);
                resisted_by.iter_mut().for_each(visit);
            }
            LaterFact::AoeBonus { unit, .. } => visit(unit),
            LaterFact::ExtraTeleport(teleport) => visit(&mut teleport.building),
        }
    }
}

impl EventKind {
    /// Calls `visit` on every entity handle the event carries.
    pub fn visit_ids(&mut self, visit: &mut dyn FnMut(&mut EntityId)) {
        match self {
            EventKind::AttackLaunched { attacker, target } => {
                visit(attacker);
                target.iter_mut().for_each(visit);
            }
            EventKind::Damaged { source, target, .. }
            | EventKind::Missed { source, target }
            | EventKind::Healed { source, target, .. } => {
                source.iter_mut().for_each(&mut *visit);
                visit(target);
            }
            EventKind::Died {
                unit,
                killer,
                credited_hero,
                ..
            } => {
                visit(unit);
                killer.iter_mut().for_each(&mut *visit);
                credited_hero.as_deref_mut().into_iter().for_each(visit);
            }
            EventKind::Landed {
                caster, missile, ..
            } => {
                caster.iter_mut().for_each(&mut *visit);
                missile.iter_mut().for_each(visit);
            }
            EventKind::TreeFelled { by, .. } => by.iter_mut().for_each(visit),
            EventKind::ItemUsed { caster, target, .. } => {
                caster.iter_mut().for_each(&mut *visit);
                target.iter_mut().for_each(visit);
            }
            EventKind::ProjectileLaunched {
                missile,
                source,
                target,
                ..
            } => {
                visit(missile);
                source.as_deref_mut().into_iter().for_each(&mut *visit);
                target.as_deref_mut().into_iter().for_each(visit);
            }
            EventKind::ProjectileEnded {
                missile, target, ..
            } => {
                visit(missile);
                target.iter_mut().for_each(visit);
            }
            EventKind::UnitSpawned { unit, source, .. } => {
                visit(unit);
                source.as_deref_mut().into_iter().for_each(visit);
            }
            EventKind::UnitRespawned { unit, .. } => visit(unit),
            EventKind::Captured { unit, by, .. } | EventKind::ShrineActivated { unit, by, .. } => {
                visit(unit);
                by.iter_mut().for_each(visit);
            }
            EventKind::AbilityCast { caster, target, .. } => {
                visit(caster);
                target.as_deref_mut().into_iter().for_each(visit);
            }
            EventKind::LevelUp { unit, .. }
            | EventKind::StructureDestroyed { unit, .. }
            | EventKind::RuneActivated { unit, .. }
            | EventKind::RuneBottled { unit, .. }
            | EventKind::RuneDenied { unit, .. } => visit(unit),
            EventKind::LotusPlucked { pool, unit, .. } => {
                visit(pool);
                unit.iter_mut().for_each(visit);
            }
            EventKind::GateWarped { from, to, unit } => {
                visit(from);
                visit(to);
                unit.iter_mut().for_each(visit);
            }
            EventKind::PositionDiscontinuity { entity, .. } => visit(entity),
            EventKind::Paid { from, .. } => from.iter_mut().for_each(visit),
            EventKind::Proc {
                carrier, target, ..
            } => {
                carrier.iter_mut().for_each(&mut *visit);
                target.iter_mut().for_each(visit);
            }
            EventKind::BossFell { killer, .. } => killer.iter_mut().for_each(visit),
            EventKind::BossRoared { .. }
            | EventKind::ItemPlaced { .. }
            | EventKind::ItemDestroyed { .. }
            | EventKind::ItemTaken { .. }
            | EventKind::ItemBought { .. }
            | EventKind::Teleported { .. }
            | EventKind::TreeGrew { .. }
            | EventKind::MegaCreeps { .. }
            | EventKind::BoughtBack { .. } => {}
        }
    }
}

impl SlotOrder {
    /// Calls `visit` on every entity handle the order carries: the unit it
    /// is for and the one it names.
    pub fn visit_ids(&mut self, visit: &mut dyn FnMut(&mut EntityId)) {
        self.order.visit_ids(visit);
    }
}

impl WorkshopCastabilityView {
    /// Keeps the rows that can be named to the receiver, in its handle order.
    pub fn remap(&mut self, mut name: impl FnMut(EntityId) -> Option<EntityId>) {
        self.units.retain_mut(|(id, _)| {
            let Some(named) = name(*id) else { return false };
            *id = named;
            true
        });
        self.units.sort_unstable_by_key(|&(id, _)| id);
    }
}

impl WorldView {
    /// Calls `visit` on every entity handle the view carries, those of its
    /// skipped ticks' events included: the one walk that puts a side's own
    /// names into a view, so a field that adds a handle is walked here.
    pub fn visit_ids(&mut self, visit: &mut dyn FnMut(&mut EntityId)) {
        for unit in &mut self.units {
            visit(&mut unit.id);
            unit.host.iter_mut().for_each(&mut *visit);
            if let Some(own) = &mut unit.own {
                for order in &mut own.queue {
                    order.visit_ids(visit);
                }
                if let Some(crate::DenyEligibility::Only(issuers)) = &mut own.deny {
                    issuers.iter_mut().for_each(&mut *visit);
                }
            }
            for effect in &mut unit.effects {
                effect.caster.iter_mut().for_each(&mut *visit);
            }
        }
        for zone in &mut self.ground_zones {
            zone.host.iter_mut().for_each(&mut *visit);
        }
        for portal in &mut self.portals {
            for endpoint in &mut portal.endpoints {
                endpoint.iter_mut().for_each(&mut *visit);
            }
        }
        for shot in &mut self.projectiles {
            visit(&mut shot.id);
            shot.source.iter_mut().for_each(&mut *visit);
            shot.target.iter_mut().for_each(&mut *visit);
        }
        for tether in &mut self.tethers {
            visit(&mut tether.id);
            tether.source.iter_mut().for_each(&mut *visit);
            if let Some(head) = &mut tether.head {
                head.caught.iter_mut().for_each(&mut *visit);
            }
        }
        for player in &mut self.players {
            player.unit.iter_mut().for_each(&mut *visit);
        }
        for loot in &mut self.loot {
            visit(&mut loot.id);
        }
        for rune in &mut self.runes {
            visit(&mut rune.id);
        }
        for pool in &mut self.pools {
            visit(&mut pool.id);
        }
        for entry in &mut self.aggro {
            visit(&mut entry.unit);
            entry.target.iter_mut().for_each(&mut *visit);
            if let Some(swing) = &mut entry.swing {
                visit(&mut swing.target);
            }
        }
        for teleport in &mut self.teleports {
            visit(&mut teleport.building);
        }
        for skipped in &mut self.skipped_ticks {
            for event in &mut skipped.events {
                event.visit_ids(visit);
            }
        }
        for fact in &mut self.later {
            fact.visit_ids(visit);
        }
    }

    /// Restores canonical wire order for every entity-handle-bearing collection
    /// after simulation handles are renamed into viewer-local handles.
    ///
    /// Exhaustively destructures `WorldView` without `..` so adding any new
    /// collection requires specifying its post-rename ordering at compile time.
    pub fn canonicalize_after_rename(&mut self) {
        let Self {
            tick: _,
            viewer: _,
            units,
            projectiles,
            players: _,
            felled_trees: _,
            planted_trees: _,
            loot,
            aggro,
            order_delays: _,
            skipped_ticks: _,
            stock: _,
            talents: _,
            teleports: _,
            glyphs: _,
            clock: _,
            scores: _,
            runes,
            pools,
            lairs: _,
            tethers,
            cheats: _,
            predicted_power_rune: _,
            relocate_warnings: _,
            ground_zones: _,
            portals: _,
            sights: _,
            pause: _,
            scans: _,
            later,
        } = self;
        units.sort_unstable_by_key(|unit| unit.id);
        for unit in units.iter_mut() {
            if let Some(crate::DenyEligibility::Only(issuers)) = unit.deny_mut() {
                issuers.sort_unstable();
            }
        }
        projectiles.sort_unstable_by_key(|shot| shot.id);
        loot.sort_unstable_by_key(|item| item.id);
        runes.sort_unstable_by_key(|rune| rune.id);
        pools.sort_unstable_by_key(|pool| pool.id);
        aggro.sort_unstable_by_key(|entry| entry.unit);
        tethers.sort_unstable_by_key(|tether| tether.id);
        later.sort_unstable_by_key(|fact| match *fact {
            LaterFact::Reserved => (0u8, EntityId::new(0, 0), None),
            LaterFact::ChannelTotal {
                unit, resisted_by, ..
            } => (1u8, unit, resisted_by),
            LaterFact::AoeBonus { unit, .. } => (2u8, unit, None),
            LaterFact::ExtraTeleport(teleport) => (3u8, teleport.building, None),
        });
    }
}
