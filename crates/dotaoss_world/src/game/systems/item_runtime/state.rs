//! Match state for item cooldowns, visibility, reflection, and displacement.

#[cfg(test)]
use dotaoss_proto::Team;
use dotaoss_proto::{AbilityId, Fixed, ItemId, SlotId, Talents, Target, Vec2};

use super::vision::{DustZone, SmokeSpread};
use crate::engine::{Fnv, StateHash};
use crate::game::{Entity, FowViewer};

/// Per-entity pathing capability and deferred landing state (covered by world fingerprint).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PathingCapState {
    pub entity: Entity,
    pub caps: u8,
    pub tree_radius: i32,
    pub last_valid: Option<Vec2>,
}

/// Active unit-targeted Grappling Claw pull metadata owned by `Push` arbitration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GrapplePull {
    pub owner: Entity,
    pub target: Entity,
    pub land_distance: i32,
    pub break_distance: i32,
    pub slow_pct: i32,
    pub slow_ticks: u32,
}

/// The upgrades and talents of a cast's caster as it cast: a copy reads them wherever it lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CasterUpgrades {
    pub scepter: bool,
    pub shard: bool,
    pub tree: Option<&'static dotaoss_core::TalentTree>,
    pub talent_keys: Option<&'static [&'static str; 8]>,
    pub talents: Talents,
}

/// The channel a cast's executor holds for it, ended by its ability's hooks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct InstanceChannel {
    pub target: Target,
    pub ends_at: u32,
    /// Whether the channel has run a tick yet.
    pub ticked: bool,
}

/// One cast as it carries on past the moment it was cast (G-ARCH-8): who cast it at what
/// level with which upgrades, who executes it in which role, and what still holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CastInstance {
    pub id: u32,
    pub caster: Entity,
    /// The unit whose body runs the cast: the caster for its own cast, the shield's wearer for
    /// a reflected copy.
    pub executor: Entity,
    pub ability: AbilityId,
    pub level: u8,
    pub role: dotaoss_core::CastRole,
    pub upgrades: CasterUpgrades,
    /// The debuff duration bonus (%) of the shield that sent a reflected copy back.
    pub debuff_amp_pct: i16,
    /// Missiles in flight that land as this cast.
    pub carriers: Vec<Entity>,
    pub channel: Option<InstanceChannel>,
}

impl StateHash for CastInstance {
    fn state_hash(&self, fnv: &mut Fnv) {
        fnv.u32(self.id);
        self.caster.state_hash(fnv);
        self.executor.state_hash(fnv);
        self.ability.state_hash(fnv);
        fnv.u8(self.level);
        fnv.u8(match self.role {
            dotaoss_core::CastRole::Primary => 0,
            dotaoss_core::CastRole::Reflected => 1,
            dotaoss_core::CastRole::Soulbound => 2,
        });
        fnv.u8(u8::from(self.upgrades.scepter) | u8::from(self.upgrades.shard) << 1);
        self.upgrades.talents.state_hash(fnv);
        fnv.i32(i32::from(self.debuff_amp_pct));
        fnv.u32(self.carriers.len() as u32);
        for missile in &self.carriers {
            missile.state_hash(fnv);
        }
        match &self.channel {
            None => fnv.u8(0),
            Some(channel) => {
                fnv.u8(1);
                channel.target.state_hash(fnv);
                fnv.u32(channel.ends_at);
                fnv.u8(u8::from(channel.ticked));
            }
        }
    }
}

/// Match state for item cooldowns and persistent item effects.
/// Empty by default, contributing zero bytes to the world fingerprint when unused.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemWaveCState {
    pub dust_zones: Vec<DustZone>,
    pub(in crate::game::systems) gem_scans: Vec<(FowViewer, SlotId)>,
    pub(in crate::game::systems) attack_proc_waits: Vec<(Entity, ItemId, u32)>,
    pub smoke_spreads: Vec<SmokeSpread>,
    /// Per-entity passive Echo Strike (Echo Sabre / Harpoon) remaining cooldown ticks.
    pub echo_cooldowns: Vec<(Entity, u32)>,
    /// Per-entity passive Phylactery / Caduceus cooldowns: `(entity, enemy_cd, ally_cd)`.
    pub spell_proc_cooldowns: Vec<(Entity, u32, u32)>,
    /// Sorted list of living entities hidden/invis at the previous disjoint check.
    pub(crate) hidden_entities: Vec<Entity>,
    /// Sorted per-entity flight/tree-walk capability and pending landing state.
    pub(crate) pathing_caps: Vec<PathingCapState>,
    /// Unit-targeted Grappling Claw pulls owned by forced-motion `Push`.
    pub(crate) grapple_pulls: Vec<GrapplePull>,
    /// Last legally observed target positions for pending unit-targeted casts.
    pub(crate) cast_last_seen: Vec<(Entity, Vec2)>,
    /// Sorted per-unit share of a whole unit of temporary mana spent but not yet taken off its
    /// grant, kept only while a grant lasts.
    pub(crate) temp_mana_fractions: Vec<(Entity, Fixed)>,
    /// Casts that carry on past their cast: a reflected copy, while a missile or a channel holds
    /// it. In the order they were made.
    pub(crate) cast_instances: Vec<CastInstance>,
    /// The casts running now, innermost last: never left over at a tick's end.
    pub(crate) executing: Vec<u32>,
    /// Read by the hero code while a reflected copy is cast; mirrors [`Self::executing`] and
    /// goes with it once the heroes read their cast instance.
    pub reflecting: bool,
    /// True only while an Echo Shell or Counterspell copy is cast; goes with [`Self::reflecting`].
    pub echo_cast: bool,
    /// The debuff duration bonus (%) of the shield that sent the running copy back.
    pub reflect_debuff_amp_pct: i16,
}

impl ItemWaveCState {
    pub fn is_idle(&self) -> bool {
        self.dust_zones.is_empty()
            && self.gem_scans.is_empty()
            && self.attack_proc_waits.is_empty()
            && self.smoke_spreads.is_empty()
            && self.echo_cooldowns.is_empty()
            && self.spell_proc_cooldowns.is_empty()
            && self.hidden_entities.is_empty()
            && self.pathing_caps.is_empty()
            && self.grapple_pulls.is_empty()
            && self.cast_last_seen.is_empty()
            && self.temp_mana_fractions.is_empty()
            && self.cast_instances.is_empty()
            && self.executing.is_empty()
            && !self.reflecting
            && !self.echo_cast
            && self.reflect_debuff_amp_pct == 0
    }
}

impl StateHash for ItemWaveCState {
    fn state_hash(&self, fnv: &mut Fnv) {
        // The running casts and their mirrors live on the call stack only: none is left at a
        // tick's end, so none is hashed.
        debug_assert!(
            self.executing.is_empty(),
            "a cast instance still runs at a state hash"
        );
        debug_assert!(
            !self.reflecting && !self.echo_cast && self.reflect_debuff_amp_pct == 0,
            "a reflected copy still runs at a state hash"
        );
        if !self.attack_proc_waits.is_empty() {
            fnv.u8(0x6E);
            fnv.u32(self.attack_proc_waits.len() as u32);
            for &(unit, group, until) in &self.attack_proc_waits {
                unit.state_hash(fnv);
                group.0.state_hash(fnv);
                fnv.u32(until);
            }
        }
        if !self.gem_scans.is_empty() {
            fnv.u8(0x6D);
            self.gem_scans.state_hash(fnv);
        }
        self.hash_transition_state(fnv);
        if self.dust_zones.is_empty()
            && self.smoke_spreads.is_empty()
            && self.echo_cooldowns.is_empty()
            && self.spell_proc_cooldowns.is_empty()
        {
            return;
        }
        fnv.u8(0xa5);
        fnv.u32(self.dust_zones.len() as u32);
        for z in &self.dust_zones {
            fnv.team(z.team);
            z.source.state_hash(fnv);
            z.item.0.state_hash(fnv);
            z.at.state_hash(fnv);
            fnv.i32(z.radius);
            fnv.i32(z.slow_pct);
            fnv.i32(z.damage);
            fnv.u32(z.linger);
            fnv.u32(z.ticks_left);
        }
        fnv.u32(self.smoke_spreads.len() as u32);
        for s in &self.smoke_spreads {
            fnv.team(s.team);
            s.source.state_hash(fnv);
            s.item.0.state_hash(fnv);
            fnv.i32(s.radius);
            fnv.i32(s.break_radius);
            fnv.i32(s.move_pct);
            fnv.u32(s.affected.len() as u32);
            for entity in &s.affected {
                entity.state_hash(fnv);
            }
        }
        fnv.u32(self.echo_cooldowns.len() as u32);
        for &(entity, cd) in &self.echo_cooldowns {
            entity.state_hash(fnv);
            fnv.u32(cd);
        }
        fnv.u32(self.spell_proc_cooldowns.len() as u32);
        for &(entity, enemy_cd, ally_cd) in &self.spell_proc_cooldowns {
            entity.state_hash(fnv);
            fnv.u32(enemy_cd);
            fnv.u32(ally_cd);
        }
    }
}

impl ItemWaveCState {
    fn hash_transition_state(&self, fnv: &mut Fnv) {
        if !self.hidden_entities.is_empty() {
            fnv.u8(0x6F);
            fnv.u32(self.hidden_entities.len() as u32);
            for &entity in &self.hidden_entities {
                entity.state_hash(fnv);
            }
        }
        if !self.pathing_caps.is_empty() {
            fnv.u8(0x70);
            fnv.u32(self.pathing_caps.len() as u32);
            for state in &self.pathing_caps {
                state.entity.state_hash(fnv);
                fnv.u8(state.caps);
                fnv.i32(state.tree_radius);
                state.last_valid.state_hash(fnv);
            }
        }
        if !self.grapple_pulls.is_empty() {
            fnv.u8(0x72);
            fnv.u32(self.grapple_pulls.len() as u32);
            for pull in &self.grapple_pulls {
                pull.owner.state_hash(fnv);
                pull.target.state_hash(fnv);
                fnv.i32(pull.land_distance);
                fnv.i32(pull.break_distance);
                fnv.i32(pull.slow_pct);
                fnv.u32(pull.slow_ticks);
            }
        }
        if !self.cast_last_seen.is_empty() {
            fnv.u8(0x73);
            fnv.u32(self.cast_last_seen.len() as u32);
            for &(caster, at) in &self.cast_last_seen {
                caster.state_hash(fnv);
                at.state_hash(fnv);
            }
        }
        // 0x75 and 0x76 held the reflected missiles before cast instances carried them.
        if !self.cast_instances.is_empty() {
            fnv.u8(0x7E);
            fnv.u32(self.cast_instances.len() as u32);
            for instance in &self.cast_instances {
                instance.state_hash(fnv);
            }
        }
        if !self.temp_mana_fractions.is_empty() {
            fnv.u8(0x74);
            fnv.u32(self.temp_mana_fractions.len() as u32);
            for &(unit, fraction) in &self.temp_mana_fractions {
                unit.state_hash(fnv);
                fraction.state_hash(fnv);
            }
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for ItemWaveCState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            dust_zones: vec![DustZone {
                team: Team::Radiant,
                source: crate::engine::Specimen::high(),
                item: ItemId::DUST_OF_APPEARANCE,
                at: Vec2::from_ints(100, 200),
                radius: 1050,
                slow_pct: 20,
                damage: 25,
                linger: 240,
                ticks_left: 360,
            }],
            smoke_spreads: vec![SmokeSpread {
                team: Team::Radiant,
                source: crate::engine::Specimen::high(),
                item: ItemId::SMOKE_OF_DECEIT,
                radius: 300,
                break_radius: 1025,
                move_pct: 25,
                affected: vec![crate::engine::Specimen::high()],
            }],
            attack_proc_waits: vec![(crate::engine::Specimen::high(), ItemId::MAELSTROM, 6)],
            gem_scans: vec![(crate::engine::Specimen::high(), SlotId::of::<1>())],
            echo_cooldowns: vec![(crate::engine::Specimen::high(), 150)],
            spell_proc_cooldowns: vec![(crate::engine::Specimen::high(), 240, 120)],
            hidden_entities: vec![crate::engine::Specimen::high()],
            pathing_caps: vec![PathingCapState {
                entity: crate::engine::Specimen::high(),
                caps: 1,
                tree_radius: 200,
                last_valid: Some(Vec2::from_ints(100, 200)),
            }],
            grapple_pulls: vec![GrapplePull {
                owner: crate::engine::Specimen::high(),
                target: crate::engine::Specimen::high(),
                land_distance: 75,
                break_distance: 2000,
                slow_pct: 70,
                slow_ticks: 21,
            }],
            cast_last_seen: vec![(crate::engine::Specimen::high(), Vec2::from_ints(100, 200))],
            temp_mana_fractions: vec![(crate::engine::Specimen::high(), Fixed::from_ratio(1, 3))],
            cast_instances: vec![CastInstance {
                id: 7,
                caster: crate::engine::Specimen::high(),
                executor: crate::engine::Specimen::high(),
                ability: AbilityId::NOXIOUS_PLAGUE,
                level: 3,
                role: dotaoss_core::CastRole::Reflected,
                upgrades: CasterUpgrades {
                    scepter: true,
                    shard: true,
                    tree: None,
                    talent_keys: None,
                    talents: Talents { bits: 5 },
                },
                debuff_amp_pct: 25,
                carriers: vec![crate::engine::Specimen::high()],
                channel: Some(InstanceChannel {
                    target: crate::engine::Specimen::high(),
                    ends_at: 300,
                    ticked: true,
                }),
            }],
            executing: Vec::new(),
            reflecting: false,
            echo_cast: false,
            reflect_debuff_amp_pct: 0,
        }
    }
}
