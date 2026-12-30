//! Spectre (`npc_dota_hero_spectre`): Spectral Dagger, Shadow Step, Dispersion,
//! Reality, Desolate (innate), and Haunt.

use dotaoss_core::{ItemPotency, ModifierKind as Mk, rules};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Team, UnitKind, Vec2,
};

use crate::engine::{Entity, Specimen, StateHash, Table};
use crate::game::{AbilityBook, CastOrigin, Hit, IdleState, Modifiers, World};

use dotaoss_core::heroes::spectre::data::{SPECTRE_DESOLATE_V, SPECTRE_DISPERSION_V};

pub const MAX_SPECTRAL_DAGGERS: usize = 16;
pub const MAX_SPECTRAL_PATHS: usize = 256;
pub const MAX_SPECTRAL_TRACKED: usize = 16;
pub const MAX_SPECTRE_ILLUSIONS: usize = 16;
pub const MAX_DAGGER_FLIGHT_TICKS: u32 = 10 * rules::TICKS_PER_SECOND;
pub const MAX_DAGGER_HITS: usize = 128;
pub const SPECTRE_ILLUSION_VISION: i32 = 400;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpectralDaggerFlight {
    pub caster: Entity,
    pub team: Team,
    pub ticks_left: u32,
    pub pos: Vec2,
    pub last_node: Vec2,
    pub target_unit: Option<Entity>,
    pub dest: Vec2,
    pub speed_per_tick: Fixed,
    pub damage: i32,
    pub dagger_radius: i32,
    pub path_radius: i32,
    pub path_duration: u32,
    pub vision_radius: i32,
    pub hero_path_duration: u32,
    pub bonus_ms_pct: i16,
    pub origin: CastOrigin,
    pub hit: Vec<Entity>,
}

impl SpectralDaggerFlight {
    pub fn node(&self, pos: Vec2) -> SpectralPathNode {
        SpectralPathNode {
            caster: self.caster,
            team: self.team,
            pos,
            radius: self.path_radius,
            vision_radius: self.vision_radius,
            bonus_ms_pct: self.bonus_ms_pct,
            ticks_left: self.path_duration,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpectralPathNode {
    pub caster: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub radius: i32,
    pub vision_radius: i32,
    pub bonus_ms_pct: i16,
    pub ticks_left: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpectreIllusionEntry {
    pub owner: Entity,
    pub illusion: Entity,
    pub target: Entity,
    /// World units a second it still runs at to get to its target: Shadow Step's, which sets out
    /// from its caster. Zero once there.
    pub run_speed: i32,
    pub haunt: Option<HauntCast>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HauntCast {
    pub serial: u32,
    pub used_reality: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RealityFlight {
    pub caster: Entity,
    pub entry: SpectreIllusionEntry,
    pub start_pos: Vec2,
    pub dest_pos: Vec2,
    pub total_ticks: u16,
    pub elapsed_ticks: u16,
}

/// Active Spectre runtime state (Spectral Dagger flights, tracked trail targets,
/// dark path nodes, Shadow Step / Haunt illusions, and Reality flights).
/// Empty by default, contributing zero bytes to `StateHash` when unused.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x76)]
pub struct SpectreState {
    pub daggers: Vec<SpectralDaggerFlight>,
    pub tracked: Vec<(Entity, Entity)>,
    pub paths: Vec<SpectralPathNode>,
    pub illusions: Vec<SpectreIllusionEntry>,
    pub reality_flights: Vec<RealityFlight>,
}

/// Computes Spectre's active Dispersion reflection/reduction in basis points (`0` when unlearned,
/// broken, or on an illusion). Shared by `hitting.rs` (pre-mitigation reduction) and
/// `on_damage_spectre` (AoE reflection).
pub fn dispersion_bp_of(
    book: Option<&AbilityBook>,
    modifiers: Option<&Modifiers>,
    is_illusion: bool,
    spell_immune: bool,
) -> i32 {
    if is_illusion {
        return 0;
    }
    let Some(book) = book else {
        return 0;
    };
    let Some(slot) = book
        .slots
        .iter()
        .find(|s| s.id == Ab::DISPERSION && s.level > 0)
    else {
        return 0;
    };
    let broken = modifiers.is_some_and(|m| crate::game::break_with_immunity(m, spell_immune));
    if broken {
        return 0;
    }
    let lvl = usize::from(slot.level - 1);
    let base_bp = SPECTRE_DISPERSION_V
        .damage_reflection_pct
        .value
        .talented(lvl, |k| book.has_talent_key(k))
        .0
        .clamp(0, 100_000)
        / 10;
    let boosted = modifiers.is_some_and(|m| {
        m.active()
            .any(|h| h.kind.effect_id() == Ef::DISPERSION_BOOST)
    });
    if boosted {
        let bonus_pct = SPECTRE_DISPERSION_V
            .activation_bonus_pct
            .value
            .talented(lvl, |k| k == "special_bonus_shard")
            .int()
            .max(0);
        ((i64::from(base_bp) * i64::from(100 + bonus_pct)) / 100)
            .clamp(0, i64::from(rules::NOMINAL_BP)) as i32
    } else {
        base_bp
    }
}

pub struct SpectreIllusionSpawn {
    pub at: Vec2,
    pub run_speed: i32,
    pub owner: Entity,
    pub target: Entity,
    pub dealt_bp: i32,
    pub taken_bp: i32,
    pub duration: u32,
    pub haunt: Option<HauntCast>,
    pub item_potency: ItemPotency,
    pub inflictor: Ab,
}

pub fn spectre_illusion_vision(modifiers: Option<&Modifiers>) -> Option<Fixed> {
    modifiers?
        .active()
        .any(|held| {
            held.kind == Mk::Illusion
                && matches!(
                    held.inflictor,
                    Some(Inflictor::Ability(Ab::SHADOW_STEP | Ab::HAUNT))
                )
        })
        .then(|| rules::units(SPECTRE_ILLUSION_VISION))
}

pub fn illusion_damage_bonus(book: Option<&AbilityBook>) -> i32 {
    SPECTRE_DESOLATE_V
        .illusion_damage_outgoing
        .value
        .talented(0, |key| book.is_some_and(|book| book.has_talent_key(key)))
        .int()
        * 100
}

pub struct DesolateContext<'a> {
    pub bodies: &'a crate::game::BodyIndex,
    pub abilities: &'a Table<AbilityBook>,
    pub health: &'a Table<crate::game::Health>,
    pub illusion: &'a Table<crate::game::Illusion>,
    pub kind: &'a Table<UnitKind>,
    pub level: &'a Table<crate::game::Level>,
    pub modifiers: &'a Table<Modifiers>,
    pub stats: &'a Table<crate::game::Stats>,
    pub team: &'a Table<Team>,
    pub transform: &'a Table<crate::game::Transform>,
}

pub fn desolate_hit(
    cx: &DesolateContext<'_>,
    blow: Hit,
    enemy_team: Team,
    at: Vec2,
) -> Option<Hit> {
    let DesolateContext {
        illusion,
        abilities,
        kind,
        modifiers,
        stats,
        team,
        level,
        ..
    } = cx;
    let attacker = blow.source?;
    let owner = illusion
        .get(attacker)
        .map_or(attacker, |illusion| illusion.owner());
    let book = abilities.get(owner)?;
    if !book
        .slots
        .iter()
        .any(|slot| slot.id == Ab::DESOLATE && slot.level > 0)
        || team.get(attacker) == Some(&enemy_team)
        || !kind
            .get(blow.target)
            .is_some_and(|&kind| desolate_unit(kind))
        || modifiers.get(attacker).is_some_and(|mods| {
            let immune = stats.get(attacker).is_some_and(|stat| stat.spell_immune);
            crate::game::break_with_immunity(mods, immune)
        })
    {
        return None;
    }
    if !desolate_isolated(cx, blow.target, enemy_team, at) {
        return None;
    }
    let hero_level = level.get(owner).map_or(1, |level| level.0);
    let damage_milli = SPECTRE_DESOLATE_V
        .bonus_damage
        .held_at_hero_level(0, hero_level, |bonus| match bonus {
            dotaoss_core::BonusRef::Talent { key, .. } => book.has_talent_key(key),
            _ => false,
        })
        .0;
    let damage = dotaoss_core::Damage::whole(damage_milli).ratio(1, 1000);
    let mut hit = Hit::spell_damage(
        Some(attacker),
        dotaoss_core::Credit::Ability(Ab::DESOLATE),
        blow.target,
        damage,
        Dk::Pure,
    )
    .unamplified();
    hit.spell = false;
    hit.pierces_immunity = true;
    Some(hit)
}

pub fn desolate_isolated(cx: &DesolateContext<'_>, target: Entity, side: Team, at: Vec2) -> bool {
    let DesolateContext {
        bodies,
        kind,
        transform,
        team,
        health,
        stats,
        ..
    } = cx;
    let radius = rules::units(SPECTRE_DESOLATE_V.radius.first().int());
    let mut isolated = true;
    bodies.near(at, radius, |body| {
        let unit = body.entity;
        if isolated
            && unit != target
            && team.get(unit) == Some(&side)
            && kind.get(unit).is_some_and(|&kind| desolate_unit(kind))
            && health.get(unit).is_some_and(|pool| pool.hp > Fixed::ZERO)
            && stats.get(unit).is_some_and(|stat| !stat.out_of_world)
            && transform
                .get(unit)
                .is_some_and(|transform| transform.pos.within(at, radius + body.bound))
        {
            isolated = false;
        }
    });
    isolated
}

pub fn desolate_unit(kind: dotaoss_proto::UnitKind) -> bool {
    !dotaoss_core::kind_def(kind).structure
        && !matches!(
            kind,
            dotaoss_proto::UnitKind::Ward | dotaoss_proto::UnitKind::Courier
        )
}

impl World {
    pub fn is_scripted_illusion(&self, unit: Entity) -> bool {
        self.spectre
            .illusions
            .iter()
            .any(|entry| entry.illusion == unit)
            || self
                .bane
                .grips
                .iter()
                .any(|grip| grip.illusions.contains(&unit))
    }
    pub fn spectral_path_sights(&self) -> impl Iterator<Item = (Team, Vec2, i32, bool)> + '_ {
        self.spectre
            .paths
            .iter()
            .map(|path| (path.team, path.pos, path.vision_radius, true))
    }
}
