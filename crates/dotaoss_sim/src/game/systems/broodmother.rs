//! Broodmother (`npc_dota_hero_broodmother`) abilities: Insatiable Hunger, Spin Web,
//! Incapacitating Bite, Spinner's Snare (Scepter), Spider's Milk (innate), and Spawn Spiderlings.

use dotaoss_core::{ModFlags, ModifierKind, StatDelta, rules, segment_distance_squared};
use dotaoss_proto::{AbilityId, EffectId, Inflictor, Team, UnitKind, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, Hit, IdleState, Modifier, ModifierRuntime, Stats, World};
use dotaoss_core::heroes::broodmother::data::{
    BROODMOTHER_INSATIABLE_HUNGER_V, BROODMOTHER_SPAWN_SPIDERITE_V, BROODMOTHER_SPIN_WEB_V,
};

/// Hard per-owner cap on Spin Web zones.
pub const MAX_WEBS_PER_OWNER: usize = 9;

/// Hard per-owner cap on Spinner's Snare tripwires.
pub const MAX_SNARES_PER_OWNER: usize = 5;

/// Hard per-victim cap on independent Spawn Spiderlings mark rows.
pub const MAX_SPIDERLING_MARKS_PER_VICTIM: usize = 16;

/// Proximity threshold (world units) for an enemy hero triggering a Spinner's Snare tripwire.
pub const SNARE_TRIGGER_RADIUS: i32 = 80;

/// A permanent Spin Web zone placed by Broodmother.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpinWebZone {
    pub entity: Entity,
    pub destroyed: bool,
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
}

/// A Spinner's Snare tripwire line placed by Broodmother (Scepter).
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StickySnareWire {
    pub owner: Entity,
    pub team: Team,
    pub a: Vec2,
    pub b: Vec2,
    pub arm_ticks: u16,
    pub root_ticks: u32,
    pub dps: i32,
    pub closing_at: Option<u32>,
    pub caught: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpiderlingPayload {
    pub level: u8,
    pub damage: i32,
    pub reflected: bool,
    pub count: u8,
    pub summon_ticks: u32,
    pub health_bonus: i32,
    pub mark_ticks: u32,
    pub slow_ticks: u32,
    pub slow_pct: i16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpiderlingMark {
    pub victim: Entity,
    pub owner: Entity,
    pub payload: SpiderlingPayload,
    pub expires_at: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HungerClock {
    pub caster: Entity,
    pub level: u8,
    pub started: u32,
    /// The tick its aura goes out. What it put on lingers past that as any aura's does.
    pub ends_at: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Spiderling {
    pub unit: Entity,
    pub owner: Entity,
    pub level: u8,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x47)]
pub struct BroodmotherState {
    #[idle_state(skip = "only tests name it")]
    #[state_hash(skip = "test-only field excluded from production StateHash")]
    #[cfg(any(test, feature = "testing"))]
    pub charges: Vec<u8>,
    pub webs: Vec<SpinWebZone>,
    pub snares: Vec<StickySnareWire>,
    pub active_hungers: Vec<HungerClock>,
    pub spiderling_marks: Vec<SpiderlingMark>,
    pub spiderlings: Vec<Spiderling>,
}

pub fn brood_debuff(effect: EffectId, delta: StatDelta) -> dotaoss_core::DeltaModifier {
    ModifierKind::stat_mod(effect, delta, ModFlags::NONE)
}

pub fn hunger_kind(damage_bp: i32) -> dotaoss_core::DeltaModifier {
    ModifierKind::stat_mod(
        EffectId::INSATIABLE_HUNGER,
        StatDelta {
            damage_bp,
            ..StatDelta::ZERO
        },
        ModFlags::NONE,
    )
}

pub fn hunger_modifier(
    owner: Entity,
    damage_bp: i32,
    lifesteal: i32,
    bat_cut_ms: u32,
    duration: u32,
) -> crate::game::ModifierWithExtra {
    Modifier::from_delta(
        hunger_kind(damage_bp),
        Some(owner),
        Some(Inflictor::Ability(AbilityId::INSATIABLE_HUNGER)),
        Some(duration),
    )
    .with_extra(crate::game::ModifierExtra {
        cached_radius: Some(lifesteal),
        runtime: (bat_cut_ms > 0).then_some(ModifierRuntime::AttackTimeCut(bat_cut_ms)),
        ..Default::default()
    })
}

pub fn apply_broodmother_stats<'a>(
    now: &mut Stats,
    bat: &mut super::stats::BatPlan,
    active: impl Iterator<Item = &'a Modifier>,
    book: Option<&crate::game::AbilityBook>,
    table: &crate::game::ModifierTable,
) {
    for held in active {
        match held.kind {
            ModifierKind::StatMod {
                effect: EffectId::SPIN_WEB,
                ..
            } => {
                let turn_rate = BROODMOTHER_SPIN_WEB_V.bonus_turn_rate.at(0);
                now.turn_rate = now
                    .turn_rate
                    .saturating_add(dotaoss_core::turn_rate_brads(turn_rate));
            }
            ModifierKind::StatMod {
                effect: EffectId::INSATIABLE_HUNGER,
                ..
            } => {
                let extra = table.extra(held);
                now.lifesteal_bp += extra.cached_radius.unwrap_or(0) * 100;
                let cut = if let Some(ModifierRuntime::AttackTimeCut(cut)) = extra.runtime {
                    cut
                } else if let Some(book) = book
                    && book
                        .slots
                        .iter()
                        .any(|slot| slot.id == AbilityId::INSATIABLE_HUNGER && slot.level > 0)
                {
                    book.lv_talented(&BROODMOTHER_INSATIABLE_HUNGER_V.bat_bonus, 0)
                        .0
                        .max(0) as u32
                } else {
                    0
                };
                if cut > 0 {
                    bat.cut_for_insatiable_hunger(cut);
                }
            }
            _ => {}
        }
    }
}

impl BroodmotherState {
    pub fn mark_spiderling_victim(
        &self,
        blow: Hit,
        stats: &Stats,
        kind: Option<UnitKind>,
        enemy: bool,
        modifiers: &mut crate::game::ModifierTable,
    ) {
        if !blow.attack
            || blow.reflected
            || !enemy
            || kind
                .is_none_or(|kind| dotaoss_core::kind_def(kind).structure || kind == UnitKind::Ward)
        {
            return;
        }
        let Some(source) = blow.source else { return };
        let Some(spider) = self.spiderlings.iter().find(|spider| spider.unit == source) else {
            return;
        };
        if modifiers.get(source).is_some_and(crate::game::has_break) {
            return;
        }
        if modifiers.contains(blow.target) {
            let kind = brood_debuff(EffectId::SPAWN_SPIDERITE_DEBUFF, StatDelta::ZERO);
            let debuff_ticks =
                dotaoss_core::ticks_of_ms(BROODMOTHER_SPAWN_SPIDERITE_V.buff_duration.first().0);
            let duration =
                super::modifiers::resisted_with_amp(Some(stats), kind.kind, debuff_ticks, 0);
            modifiers.put_raw(
                blow.target,
                Modifier::from_delta(
                    kind,
                    Some(spider.owner),
                    Some(Inflictor::Ability(AbilityId::SPAWN_SPIDERLINGS)),
                    Some(duration),
                ),
            );
        }
    }
}

impl World {
    pub fn touches_spin_web(&self, caster: Entity, at: Vec2) -> bool {
        let level = self
            .carried_level(caster, AbilityId::SPIN_WEB)
            .saturating_sub(1);
        let radius = self.lv_aoe(caster, &BROODMOTHER_SPIN_WEB_V.radius, usize::from(level));
        self.broodmother.webs.iter().any(|web| {
            web.owner == caster
                && !web.destroyed
                && at.within(web.center, rules::units(web.radius + radius))
        })
    }
    pub fn snare_touches_spin_web(&self, caster: Entity, start: Vec2, end: Vec2) -> bool {
        self.broodmother.webs.iter().any(|web| {
            web.owner == caster
                && !web.destroyed
                && segment_distance_squared(web.center, start, end)
                    <= i64::from(rules::units(web.radius).raw).pow(2)
        })
    }
    /// Visits every Sticky Snare root sight without heap allocations.
    pub fn visit_sticky_snare_sights(
        &self,
        mut visit: impl FnMut(Team, Vec2, i32, i32, bool) -> bool,
    ) -> bool {
        for seat in &self.seats {
            let hit = self.visit_seat_bodies(
                seat.slot,
                seat.unit,
                crate::game::BodyFilter::HEROES,
                |unit| {
                    if self.wears_illusion(unit) {
                        return core::ops::ControlFlow::Continue(());
                    }
                    let Some(mods) = self.modifiers.get(unit) else {
                        return core::ops::ControlFlow::Continue(());
                    };
                    let Some(held) = mods.active().find(|held| {
                        held.kind.effect_id() == EffectId::STICKY_SNARE_ROOT
                            && !crate::game::modifier_suppressed_by_immunity(
                                held,
                                crate::game::has_debuff_immunity(mods),
                            )
                    }) else {
                        return core::ops::ControlFlow::Continue(());
                    };
                    let Some(source) = held.source else {
                        return core::ops::ControlFlow::Continue(());
                    };
                    let (Some(&team), Some(pos)) = (self.team.get(source), self.pos(unit)) else {
                        return core::ops::ControlFlow::Continue(());
                    };
                    if visit(team, pos, 80, 80, true) {
                        core::ops::ControlFlow::Break(())
                    } else {
                        core::ops::ControlFlow::Continue(())
                    }
                },
            );
            if hit.is_break() {
                return true;
            }
        }
        false
    }
}

pub fn incapacitating_bite_bonus(
    modifiers: &crate::game::ModifierTable,
    by: Entity,
    on: Entity,
) -> i32 {
    if modifiers.get(by).is_some_and(super::econ::wears_illusion) {
        return 0;
    }
    modifiers
        .get(on)
        .and_then(|mods| {
            let immune = crate::game::has_debuff_immunity(mods);
            mods.active()
                .find(|held| {
                    held.kind.effect_id() == EffectId::INCAPACITATING_BITE
                        && !crate::game::modifier_suppressed_by_immunity(held, immune)
                })
                .and_then(|held| modifiers.cached_radius(held))
        })
        .unwrap_or(0)
}
