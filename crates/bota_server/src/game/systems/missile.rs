//! Missiles in the air, and what they leave behind when they arrive.

use std::collections::VecDeque;

use bota_core::{facing_towards, kind_def, move_towards, per_tick};
use bota_proto::{DamageKind, Fixed, Inflictor, Team, UnitKind, Vec2};

use crate::game::{
    Entity, EntityAllocator, Ground, Health, Hit, HitEffect, Projectile, Stats, Table, Transform,
    Visibility,
};

/// An aura protecting allied heroes from nearby enemy attack projectiles.
pub struct DistortionField {
    pub center: Vec2,
    pub team: Team,
    pub ally_radius: Fixed,
    pub target_radius: Fixed,
    pub speed_pct: i32,
}

/// What flight reads and writes.
pub struct MissileCx<'a> {
    /// Which entities exist; a missile given up is freed here.
    pub entities: &'a mut EntityAllocator,
    pub projectile: &'a mut Table<Projectile>,
    /// Where everything stands, missiles included.
    pub transform: &'a mut Table<Transform>,
    pub team: &'a mut Table<Team>,
    /// Who sees what; a missile given up loses its row here.
    pub visibility: &'a mut Table<Visibility>,
    /// Health, for telling whether a missile still has anybody to reach.
    pub health: &'a Table<Health>,
    /// Whether a target is ethereal: an attack's missile in flight at one is given up.
    pub stats: &'a Table<Stats>,
    /// What each target is: a structure never evades an uphill attack.
    pub kind: &'a Table<UnitKind>,
    /// Elevation under a missile's source and target when it arrives.
    pub ground: &'a Ground,
    /// Where an arriving missile leaves its blow.
    pub hits: &'a mut VecDeque<Hit>,
    /// Where an attack's missile whose target fell before it arrived leaves the procs it
    /// carried.
    pub orphans: &'a mut Vec<crate::game::Orphan>,
    pub distortion_fields: &'a [DistortionField],
}

/// Moves every missile along and turns the ones that arrive into blows.
///
/// A missile whose target has fallen is given up in the air. One that
/// arrives thrown up at higher ground says so on its blow, whose target
/// evades it with the uphill miss besides its own evasion.
pub fn missile_system(cx: MissileCx<'_>) {
    let MissileCx {
        entities,
        projectile,
        transform,
        team,
        visibility,
        health,
        stats,
        kind,
        ground,
        hits,
        orphans,
        distortion_fields,
    } = cx;
    for missile in entities.iter().collect::<Vec<_>>() {
        let Some(shot) = projectile.get(missile).cloned() else {
            continue;
        };
        // A Physical attack's missile does not reach an ethereal target, however far it has flown
        // (Dota 6.87: "Ethereal now blocks in-flight attack projectiles fully"). Magical attack
        // projectiles (Muerta's Supernatural / Pierce the Veil) pass through ethereal immunity.
        let attack_blocked = shot.striker.is_some()
            && shot.kind == DamageKind::Physical
            && stats.get(shot.target).is_some_and(|stats| stats.ethereal);
        let standing = health
            .get(shot.target)
            .is_some_and(|health| health.hp > Fixed::ZERO)
            && !attack_blocked;
        let to = transform.get(shot.target).map(|t| t.pos);
        let (true, Some(to)) = (standing, to) else {
            let fallen = !attack_blocked
                && health
                    .get(shot.target)
                    .is_none_or(|health| health.hp <= Fixed::ZERO);
            if fallen
                && shot.riders != crate::game::Riders::NONE
                && let Some(source) = shot.source
            {
                orphans.push(crate::game::Orphan {
                    source,
                    target: shot.target,
                    at: to.unwrap_or(transform.get(missile).map_or(Vec2::ZERO, |at| at.pos)),
                    riders: shot.riders,
                });
            }
            give_up(missile, entities, projectile, transform, team, visibility);
            continue;
        };
        let Some(at) = transform.get_mut(missile) else {
            continue;
        };
        let mut speed = shot.speed;
        if shot.striker.is_some()
            && kind.get(shot.target) == Some(&UnitKind::Hero)
            && let Some(field) = distortion_fields.iter().find(|field| {
                team.get(shot.target) == Some(&field.team)
                    && team.get(missile).is_some_and(|side| *side != field.team)
                    && to.within(field.center, field.ally_radius)
                    && at.pos.within(to, field.target_radius)
            })
        {
            speed = Fixed {
                raw: (i64::from(speed.raw) * i64::from(field.speed_pct) / 100) as i32,
            };
        }
        let next = move_towards(at.pos, to, per_tick(speed));
        at.pos = next;
        at.facing = facing_towards(next, to);
        if next != to {
            continue;
        }
        let uphill = !shot.pierces && thrown_uphill(&shot, to, transform, stats, kind, ground);
        land(&shot, uphill, team.get(missile).copied(), hits);
        give_up(missile, entities, projectile, transform, team, visibility);
    }
}

/// Lays the blows a missile that arrived deals: its own, and the magical
/// damage of each pierce riding with it.
fn land(shot: &Projectile, uphill: bool, side: Option<Team>, hits: &mut VecDeque<Hit>) {
    let blockable = matches!(shot.inflictor,Some(Inflictor::Ability(id)) if bota_core::ability_def(id).is_some_and(|def|def.block==bota_core::BlockTiming::Impact));
    hits.push_back(Hit {
        proc: shot.proc,
        blockable_source_team: if blockable { side } else { None },
        source: shot.source,
        inflictor: shot.inflictor,
        target: shot.target,
        amount: shot.damage,
        kind: shot.kind,
        damage_amp_bp: shot.damage_amp_bp,
        attack: shot.striker.is_some(),
        spell: shot.striker.is_none(),
        striker: shot.striker,
        pierces: shot.pierces,
        uphill,
        effect: shot.effect,
        laid: shot.laid,
        removal: false,
        spares: false,
        reflected: false,
        pierces_immunity: false,
        riders: shot.riders,
        category: shot.category,
        no_lifesteal: shot.no_lifesteal,
        chaos_strike: shot.chaos_strike,
        vendetta: shot.vendetta,
        tidebringer: shot.tidebringer,
    });
    for &(damage, item) in &shot.pierced {
        hits.push_back(Hit {
            proc: None,
            blockable_source_team: None,
            source: shot.source,
            inflictor: Some(Inflictor::Item(item)),
            target: shot.target,
            amount: damage,
            kind: DamageKind::Magical,
            damage_amp_bp: shot.pierce_amp_bp,
            attack: false,
            spell: false,
            striker: None,
            pierces: false,
            uphill: false,
            effect: HitEffect::None,
            laid: crate::game::Laid::NONE,
            removal: false,
            spares: false,
            reflected: false,
            pierces_immunity: false,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
            no_lifesteal: false,
            chaos_strike: false,
            vendetta: None,
            tidebringer: None,
        });
    }
}

/// Whether a missile arriving at `target_pos` was thrown up at higher
/// ground: its attacker, where it stands now (where it was thrown from once
/// gone), lower than its target, which is no structure, and the missile one
/// that can miss so.
fn thrown_uphill(
    shot: &Projectile,
    target_pos: Vec2,
    transform: &Table<Transform>,
    stats: &Table<Stats>,
    kind: &Table<UnitKind>,
    ground: &Ground,
) -> bool {
    let base_source_tier = shot
        .source
        .and_then(|source| transform.get(source))
        .map_or(shot.launch_tier, |source| ground.tier(source.pos));
    let source_tier = base_source_tier.saturating_add(u8::from(
        shot.source
            .and_then(|source| stats.get(source))
            .is_some_and(|s| s.glacier_high_ground),
    ));
    let target_tier = ground.tier(target_pos).saturating_add(u8::from(
        stats
            .get(shot.target)
            .is_some_and(|s| s.glacier_high_ground),
    ));
    shot.can_miss_uphill
        && shot.source.is_some()
        && !kind.get(shot.target).copied().is_some_and(|target_kind| {
            // An attack at what falls to a count of attacks never misses; ranged
            // lane creeps are exempt from uphill miss against structures (live 7.42),
            // whereas ranged heroes suffer the standard 25% uphill miss vs buildings.
            kind_def(target_kind).surely_struck
                || (kind_def(target_kind).structure
                    && shot
                        .source
                        .and_then(|s| kind.get(s).copied())
                        .is_some_and(|source_kind| kind_def(source_kind).lane_creep))
        })
        && target_tier > source_tier
}

/// Takes a missile out of the air and out of the world.
fn give_up(
    missile: Entity,
    entities: &mut EntityAllocator,
    projectile: &mut Table<Projectile>,
    transform: &mut Table<Transform>,
    team: &mut Table<Team>,
    visibility: &mut Table<Visibility>,
) {
    projectile.remove(missile);
    transform.remove(missile);
    team.remove(missile);
    visibility.remove(missile);
    entities.free(missile);
}
