//! Missiles in the air, and what they leave behind when they arrive.

use std::collections::VecDeque;

use dotaoss_core::{facing_towards, move_towards, per_tick};
use dotaoss_proto::{DamageKind, Fixed, FlightEnd, Inflictor, Team, UnitKind, Vec2};

use crate::game::{
    Entity, EntityAllocator, Ground, Health, Hit, Hull, Projectile, Stats, Table, Transform,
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

/// The last position of a retired flight, before its handle is reclaimed.
#[derive(Clone, Copy)]
pub struct ResolvedMissile {
    pub missile: Entity,
    pub team: Team,
    pub at: Vec2,
    pub target: Option<Entity>,
    pub reason: FlightEnd,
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
    /// Ground runes that may be destroyed by an arriving deny attack projectile.
    pub rune: &'a Table<crate::game::Rune>,
    /// Whether a target is ethereal: an attack's missile in flight at one is given up.
    pub stats: &'a Table<Stats>,
    /// Distortion Field slows attacks aimed at heroes; surely-struck targets and
    /// lane creeps attacking structures never evade uphill.
    pub kind: &'a Table<UnitKind>,
    /// Target hull bounds for ranged-attack hull-edge impact.
    pub hull: &'a Table<Hull>,
    /// Terrain elevation for the target's impact uphill check.
    pub ground: &'a Ground,
    /// Where an arriving missile leaves its blow.
    pub hits: &'a mut VecDeque<Hit>,
    /// Ground runes struck by an arriving ranged deny projectile: `(attacker, rune)`.
    pub denied_runes: &'a mut Vec<(Entity, Entity)>,
    /// Where an attack's missile whose target fell before it arrived leaves the procs it
    /// carried.
    pub orphans: &'a mut Vec<crate::game::Orphan>,
    pub resolved: &'a mut Vec<ResolvedMissile>,
    pub distortion_fields: &'a [DistortionField],
}

/// Moves every missile along and turns the ones that arrive into blows.
///
/// A missile whose target has fallen is given up in the air. One that
/// arrives thrown up at higher ground says so on its blow, whose target
/// evades it with the uphill miss besides its own evasion.
pub fn missile_system(mut cx: MissileCx<'_>) {
    // Flight can remove its current missile. It never adds a projectile,
    // so the table's starting slot bound preserves the original visit order.
    for index in 0..cx.projectile.slot_bound() {
        let Some(missile) = cx.entities.at_slot(crate::engine::Index(index as u32)) else {
            continue;
        };
        step_missile(&mut cx, missile);
    }
}

fn step_missile(cx: &mut MissileCx<'_>, missile: Entity) {
    // Flight reads a few fields; the payload, pierces and all, moves out only on arrival.
    let Some(shot) = cx.projectile.get(missile) else {
        return;
    };
    let (target, source, speed, riders) = (shot.target, shot.source, shot.speed, shot.riders);
    let attack = shot.striker.is_some();
    // A Physical attack's missile does not reach an ethereal target, however far it has flown
    // (Dota 6.87: "Ethereal now blocks in-flight attack projectiles fully"). Magical attack
    // projectiles (Muerta's Supernatural / Pierce the Veil) pass through ethereal immunity.
    let attack_blocked = attack
        && shot.kind == DamageKind::Physical
        && cx.stats.get(target).is_some_and(|stats| stats.ethereal);
    let standing = (cx
        .health
        .get(target)
        .is_some_and(|health| health.hp > Fixed::ZERO)
        || cx.rune.contains(target))
        && !attack_blocked;
    let to = cx.transform.get(target).map(|t| t.pos);
    let (true, Some(to)) = (standing, to) else {
        let fallen = !attack_blocked
            && cx
                .health
                .get(target)
                .is_none_or(|health| health.hp <= Fixed::ZERO);
        if fallen
            && riders != crate::game::Riders::NONE
            && let Some(source) = source
        {
            cx.orphans.push(crate::game::Orphan {
                source,
                target,
                at: to.unwrap_or(cx.transform.get(missile).map_or(Vec2::ZERO, |at| at.pos)),
                riders,
            });
        }
        give_up(cx, missile, None, FlightEnd::Expired);
        return;
    };
    if let Some(shot) = cx.projectile.get_mut(missile)
        && shot.launch_wait
    {
        shot.launch_wait = false;
        return;
    }
    let Some(at) = cx.transform.get_mut(missile) else {
        return;
    };
    let mut speed = speed;
    if attack
        && cx.kind.get(target) == Some(&UnitKind::Hero)
        && let Some(field) = cx.distortion_fields.iter().find(|field| {
            cx.team.get(target) == Some(&field.team)
                && cx.team.get(missile).is_some_and(|side| *side != field.team)
                && to.within(field.center, field.ally_radius)
                && at.pos.within(to, field.target_radius)
        })
    {
        speed = Fixed {
            raw: (i64::from(speed.raw) * i64::from(field.speed_pct) / 100) as i32,
        };
    }
    let strike_radius = if attack {
        cx.hull.get(target).map_or(Fixed::ZERO, |h| h.bound)
    } else {
        Fixed::ZERO
    };
    let aim = if strike_radius > Fixed::ZERO {
        move_towards(to, at.pos, strike_radius)
    } else {
        to
    };
    let next = move_towards(at.pos, aim, per_tick(speed));
    at.step_to(next);
    if next != to {
        at.facing = facing_towards(next, to);
    }
    if next != aim {
        return;
    }
    let Some(shot) = cx.projectile.remove(missile) else {
        return;
    };
    if cx.rune.contains(target) {
        if let Some(attacker) = shot.source {
            cx.denied_runes.push((attacker, target));
        }
        give_up(cx, missile, Some(target), FlightEnd::Impact);
        return;
    }
    let building = cx
        .kind
        .get(target)
        .is_some_and(|&kind| dotaoss_core::kind_def(kind).structure);
    let uphill = (!shot.pierces || building) && thrown_uphill(&shot, to, cx.stats, cx.ground);
    land(&shot, uphill, cx.team.get(missile).copied(), cx.hits);
    give_up(cx, missile, Some(target), FlightEnd::Impact);
}

/// Lays the blows a missile that arrived deals: its own, and the magical
/// damage of each pierce riding with it.
fn land(shot: &Projectile, uphill: bool, side: Option<Team>, hits: &mut VecDeque<Hit>) {
    let blockable = matches!(shot.inflictor,Some(Inflictor::Ability(id)) if dotaoss_core::ability_def(id).is_some_and(|def|def.block==dotaoss_core::BlockTiming::Impact));
    hits.push_back(Hit {
        proc: shot.proc,
        blockable_source_team: if blockable { side } else { None },
        attack: shot.striker.is_some(),
        spell: shot.striker.is_none(),
        striker: shot.striker,
        pierces: shot.pierces,
        uphill,
        effect: shot.effect,
        laid: shot.laid,
        riders: shot.riders,
        category: shot.category,
        no_lifesteal: shot.no_lifesteal,
        chaos_strike: shot.chaos_strike,
        vendetta: shot.vendetta,
        tidebringer: shot.tidebringer,
        proc_item: shot.crit_item,
        ..Hit::spell_damage(
            shot.source,
            dotaoss_core::Credit::from_option(
                shot.inflictor,
                if shot.striker.is_some() {
                    dotaoss_core::Credit::Attack
                } else if shot.source.is_some() {
                    dotaoss_core::Credit::Body
                } else {
                    dotaoss_core::Credit::World
                },
            ),
            shot.target,
            shot.damage,
            shot.kind,
        )
        .swung_at(shot.share)
    });
    hits.extend(shot.pierced.iter().map(|&(damage, item)| {
        Hit::pierce(shot.source, shot.target, damage, item, shot.pierce_share.0)
    }));
}

/// Whether a missile arriving at `target_pos` was thrown uphill: compares
/// the shooter's elevation sampled at release (`shot.launch_tier`) against the
/// target's elevation at impact (`target_pos`), excluding exempt targets.
fn thrown_uphill(
    shot: &Projectile,
    target_pos: Vec2,
    stats: &Table<Stats>,
    ground: &Ground,
) -> bool {
    let target_tier = ground.tier(target_pos).saturating_add(u8::from(
        stats
            .get(shot.target)
            .is_some_and(|s| s.glacier_high_ground),
    ));
    shot.can_miss_uphill && shot.source.is_some() && target_tier > shot.launch_tier
}

/// Takes a missile out of the air and out of the world.
fn give_up(cx: &mut MissileCx<'_>, missile: Entity, target: Option<Entity>, reason: FlightEnd) {
    if let (Some(&team), Some(at)) = (cx.team.get(missile), cx.transform.get(missile)) {
        cx.resolved.push(ResolvedMissile {
            missile,
            team,
            at: at.pos,
            target,
            reason,
        });
    }
    crate::game::free_missile_after_teardown(
        missile,
        cx.entities,
        cx.projectile,
        cx.transform,
        cx.team,
        cx.visibility,
    );
}
