//! Read-only ability projections from catalogue metadata and the mechanics' own values.
#![allow(
    clippy::float_arithmetic,
    reason = "finite observation projections do not change simulation state"
)]

use dotaoss_core::{
    AbilityData, AbilityValue, Act, Afflicts, Bonus, Buff, Dec, NeutralAbility, Spell, Stat,
    Strike, TalentTree, Throe, at_level, rules,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, HeroId, HeroUpgrades, PlayerView, TalentView, Talents,
    UnitKind, UnitView, WorldView,
};

/// Hero context for evaluating ability bonuses (hero level, Aghanim's Scepter/Shard, talents,
/// and Area of Effect bonus).
#[derive(Clone, Copy, Debug, Default)]
pub struct AbilityEvalContext<'a> {
    pub hero_level: u8,
    pub scepter: bool,
    pub shard: bool,
    pub scepter_option: u8,
    pub shard_option: u8,
    pub aoe_bonus: i32,
    /// Innate flat AoE bonus in milli-units (e.g. Leshrac Defilement `0.6 * int`, Rubick Curiosity `2 * level`).
    pub aoe_bonus_milli: i32,
    /// Innate multiplicative AoE bonus in per-mille (e.g. Primal Beast Colossal `5 * (max_hp / 100)`).
    pub aoe_pct_permille: i32,
    pub talent_tree: Option<&'static TalentTree>,
    pub talent_keys: Option<&'static [&'static str; 8]>,
    pub learned_talents: Talents,
    pub extra_bonus_keys: &'a [&'static str],
}

impl AbilityEvalContext<'_> {
    /// Builds an evaluation context from public observations on `actor`.
    pub fn from_unit(actor: &UnitView) -> Self {
        let mut ctx = Self::from_unit_for_targeting(actor);
        ctx.aoe_bonus = crate::lasthit::carried_of(actor).aoe_bonus;
        let (aoe_bonus_milli, aoe_pct_permille) = match actor.hero {
            Some(HeroId::LESHRAC) => {
                // Leshrac Defilement: +0.6 AoE per intelligence point (600 milli-units per int).
                let milli =
                    (i64::from(actor.attributes.intelligence.raw.max(0)) * 600 + 32_768) / 65_536;
                (i32::try_from(milli).unwrap_or(0), 0)
            }
            Some(HeroId::RUBICK) => {
                // Rubick Curiosity: +2 AoE per hero level.
                (i32::from(actor.level).saturating_mul(2_000), 0)
            }
            Some(HeroId::PRIMAL_BEAST) => {
                // Primal Beast Colossal: +0.5% AoE per 100 max HP (5 per-mille per stack).
                (0, (actor.max_hp / 100).max(0).saturating_mul(5))
            }
            _ => (0, 0),
        };
        ctx.aoe_bonus_milli = aoe_bonus_milli;
        ctx.aoe_pct_permille = aoe_pct_permille;
        ctx
    }

    /// Builds the subset of [`Self::from_unit`] used by [`Self::targeting`], avoiding item bonus
    /// summation for callers that do not evaluate numeric radius values.
    pub(crate) fn from_unit_for_targeting(actor: &UnitView) -> Self {
        let talent_tree = actor
            .hero
            .and_then(dotaoss_core::hero_def)
            .and_then(|def| def.talents);
        let talent_keys = actor.hero.and_then(dotaoss_core::hero_talent_keys);
        Self {
            hero_level: actor.level,
            scepter: crate::order_legality::carries_scepter(actor),
            shard: false,
            scepter_option: 0,
            shard_option: 0,
            aoe_bonus: 0,
            aoe_bonus_milli: 0,
            aoe_pct_permille: 0,
            talent_tree,
            talent_keys,
            learned_talents: Talents::default(),
            extra_bonus_keys: &[],
        }
    }

    /// The context of `actor` with what a seat's view tells of the hero that owns it: its own
    /// side's [`PlayerView`] says whether a Scepter is in effect (a consumed Blessing included) and
    /// whether a Shard was consumed, and every side is told learned talents. An enemy's consumed
    /// upgrades stay unknown: only what its unit shows (a carried Scepter) counts.
    pub fn observed(actor: &UnitView, view: &WorldView) -> Self {
        Self::from_unit(actor).with_owner(OwnerUpgrades::of(actor, &view.players, &view.talents))
    }

    /// Like [`Self::observed`], skipping `aoe_bonus` calculation for targeting-only queries.
    pub(crate) fn observed_for_targeting(actor: &UnitView, view: &WorldView) -> Self {
        Self::from_unit_for_targeting(actor).with_owner(OwnerUpgrades::of(
            actor,
            &view.players,
            &view.talents,
        ))
    }

    /// Applies what is known of the owner's upgrades and talents.
    #[must_use]
    pub fn with_owner(mut self, owner: OwnerUpgrades) -> Self {
        if let Some(active) = owner.scepter_active {
            self.scepter = active;
        } else if owner
            .upgrades
            .is_some_and(|upgrades| upgrades.scepter_blessing)
        {
            self.scepter = true;
        }
        if let Some(upgrades) = owner.upgrades {
            self.shard = upgrades.shard;
            self.scepter_option = upgrades.scepter_option;
            self.shard_option = upgrades.shard_option;
        }
        if let Some(talents) = owner.talents {
            self.learned_talents = talents;
        }
        self
    }

    pub fn targeting(
        &self,
        def: &dotaoss_core::AbilityDef,
        alt_cast: bool,
    ) -> dotaoss_core::AbilityDef {
        dotaoss_core::effective_targeting(
            def,
            HeroUpgrades {
                scepter_blessing: self.scepter,
                shard: self.shard,
                scepter_option: self.scepter_option,
                shard_option: self.shard_option,
                ..Default::default()
            },
            alt_cast,
            |key| self.has_bonus(key),
        )
    }

    fn has_bonus(&self, key: &str) -> bool {
        (key == "special_bonus_scepter" && self.scepter)
            || (key == "special_bonus_shard" && self.shard)
            || self
                .talent_tree
                .is_some_and(|tree| dotaoss_core::has_talent_key(tree, self.learned_talents, key))
            || self.talent_keys.is_some_and(|keys| {
                dotaoss_core::has_talent_key_in(keys, self.learned_talents, key)
            })
            || self.extra_bonus_keys.contains(&key)
    }
}

/// What a view tells of the upgrades of the hero a unit is (its illusions and clones included),
/// read from the seat it belongs to. Each fact is absent where the view withholds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OwnerUpgrades {
    /// Whether a Scepter is in effect: [`PlayerView::scepter_active`], own side only.
    pub scepter_active: Option<bool>,
    /// The consumed upgrades: [`PlayerView::upgrades`], own side only.
    pub upgrades: Option<HeroUpgrades>,
    /// The learned talents, from the view's talent table.
    pub talents: Option<Talents>,
}

impl OwnerUpgrades {
    /// The facts of the seat whose hero `actor` is; none for a summon, a creep or a ward.
    pub fn of(actor: &UnitView, players: &[PlayerView], talents: &[TalentView]) -> Self {
        let Some(owner) = actor.owner else {
            return Self::default();
        };
        let Some(player) = players
            .iter()
            .find(|player| player.slot == owner && actor.hero == Some(player.hero))
        else {
            return Self::default();
        };
        Self {
            scepter_active: player.scepter_active,
            upgrades: player.upgrades,
            talents: talents
                .iter()
                .find(|talent| talent.slot == owner)
                .map(|talent| talent.learned),
        }
    }
}

/// Evaluates one imported [`AbilityValue`] at zero-based `rank`, applying `Bonus::HeroLevels`,
/// `special_bonus_scepter`, `special_bonus_shard`, learned talents, and AoE widening when `val.aoe`.
pub fn eval_ability_value(val: &AbilityValue, rank: usize, ctx: &AbilityEvalContext<'_>) -> Dec {
    let mut out = val.at(rank);
    for &(bonus_key, bonus) in val.bonuses {
        match bonus {
            Bonus::HeroLevels { add, every } => {
                if ctx.hero_level > 0 && every > 0 {
                    let steps = i32::from(ctx.hero_level / every);
                    out = Dec(out.0.saturating_add(add.0.saturating_mul(steps)));
                }
            }
            _ => {
                if ctx.has_bonus(bonus_key) {
                    out = bonus.applied(out, rank);
                }
            }
        }
    }
    if val.aoe && out.0 > 0 {
        if ctx.aoe_bonus != 0 {
            out = Dec(dotaoss_core::widened(out.0 / 1000, ctx.aoe_bonus)
                .saturating_mul(1000)
                .saturating_add(out.0 % 1000));
        }
        if ctx.aoe_bonus_milli != 0 {
            out = Dec(out.0.saturating_add(ctx.aoe_bonus_milli));
        }
        if ctx.aoe_pct_permille != 0 {
            let scaled = i64::from(out.0) * (1000 + i64::from(ctx.aoe_pct_permille)) / 1000;
            out = Dec(i32::try_from(scaled).unwrap_or(i32::MAX));
        }
    }
    out
}

/// How an ability contributes damage to an observation-based estimate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageCadence {
    Cast,
    Continuous,
    Attack,
}

#[derive(Clone, Copy, Debug)]
pub struct AbilityDamage {
    pub amount: f64,
    pub kind: DamageKind,
    pub cadence: DamageCadence,
}

/// Public observations needed by an ability's damage model.
#[derive(Clone, Copy, Debug)]
pub struct AbilityObservation<'a> {
    pub actor: &'a UnitView,
    pub target: &'a UnitView,
    pub clock: u32,
    pub schedule: rules::Schedule,
}

fn hit(amount: f64, kind: DamageKind) -> Option<AbilityDamage> {
    Some(AbilityDamage {
        amount,
        kind,
        cadence: DamageCadence::Cast,
    })
}
fn continuous(amount: f64) -> Option<AbilityDamage> {
    Some(AbilityDamage {
        amount,
        kind: DamageKind::Magical,
        cadence: DamageCadence::Continuous,
    })
}

/// Damage of one application during `seconds`, before mitigation. The supplied views and
/// clock are observations; no world or hidden state is read. Non-damaging abilities return None.
/// Its actor's upgrades are what its unit shows; see [`ability_damage_projection_with`].
pub fn ability_damage_projection(
    id: AbilityId,
    level: u8,
    seconds: f64,
    observation: AbilityObservation<'_>,
) -> Option<AbilityDamage> {
    let ctx = AbilityEvalContext::from_unit(observation.actor);
    ability_damage_projection_with(id, level, seconds, observation, &ctx)
}

/// [`ability_damage_projection`] under a context that knows more of the actor's upgrades and
/// talents, such as [`AbilityEvalContext::observed`].
pub fn ability_damage_projection_with(
    id: AbilityId,
    level: u8,
    seconds: f64,
    observation: AbilityObservation<'_>,
    ctx: &AbilityEvalContext<'_>,
) -> Option<AbilityDamage> {
    let AbilityObservation {
        actor,
        target: _,
        clock: _,
        schedule: _,
    } = observation;
    if level == 0 || !seconds.is_finite() || seconds <= 0.0 {
        return None;
    }
    let def = dotaoss_core::ability_def(id)?;
    if let Some(ability) = NeutralAbility::of(id) {
        return neutral_damage(ability.spell(), level, seconds, observation);
    }
    let rank = usize::from(level - 1);
    let souls = actor
        .effects
        .iter()
        .find(|effect| effect.id == EffectId::SOULS)
        .and_then(|effect| effect.stacks)
        .unwrap_or(0);
    // Hero-specific formulas that depend on non-table runtime stacks or multi-bite scheduling.
    match id {
        AbilityId::RAZE_NEAR | AbilityId::RAZE_MID | AbilityId::RAZE_FAR => {
            return hit(
                f64::from(dotaoss_core::heroes::shadow_fiend::raze_damage(
                    rank.min(rules::RAZE_DAMAGE.len() - 1),
                    souls,
                )),
                DamageKind::Magical,
            );
        }
        AbilityId::REQUIEM => {
            return hit(
                f64::from(dotaoss_core::heroes::shadow_fiend::requiem_line_damage(
                    rank,
                )) * f64::from(dotaoss_core::heroes::shadow_fiend::requiem_lines(souls)),
                DamageKind::Magical,
            );
        }
        AbilityId::DISMEMBER => {
            let at = rank.min(rules::DISMEMBER_DAMAGE_PER_SECOND.len() - 1);
            let channel = rules::DISMEMBER_CHANNEL_VALUE.at(at).secs();
            let bites = u32::try_from(rules::DISMEMBER_BITES_VALUE.at(at).int())
                .expect("a dismember bites a handful of times");
            let landed = (0..bites)
                .filter(|&bite| {
                    f64::from(dotaoss_core::heroes::pudge::dismember_bite_tick(
                        bite, bites, channel,
                    )) < seconds * f64::from(rules::TICKS_PER_SECOND)
                })
                .count();
            let bite = dotaoss_core::heroes::pudge::dismember_bite_damage(
                rules::DISMEMBER_DAMAGE_VALUE.at(at),
                rules::DISMEMBER_STRENGTH_VALUE.at(at),
                actor.attributes.strength,
                channel,
                bites,
            );
            return hit(f64::from(bite) * landed as f64, DamageKind::Magical);
        }
        _ => {}
    }

    let data = dotaoss_core::ability_data(def.key)?;
    let kind = data.damage?;
    let dec_f64 = |val: &AbilityValue| f64::from(eval_ability_value(val, rank, ctx).0) / 1000.0;

    // Initial hit + periodic tick DoT (e.g. Queen of Pain Shadow Strike).
    if let (Some(strike), Some(tick_dmg)) =
        (data.find("strike_damage"), data.find("duration_damage"))
    {
        let initial = dec_f64(strike);
        let per_tick = dec_f64(tick_dmg);
        let interval = data.find("damage_interval").map_or(0.0, dec_f64);
        let duration = data
            .find("duration")
            .or_else(|| data.find("AbilityDuration"))
            .map_or(seconds, dec_f64);
        let ticks = if interval > 0.0 {
            (seconds.min(duration) / interval).floor().max(0.0)
        } else {
            0.0
        };
        let total = initial + per_tick * ticks;
        return (total > 0.0).then_some(AbilityDamage {
            amount: total,
            kind,
            cadence: DamageCadence::Cast,
        });
    }

    // Continuous toggle aura DoT (e.g. Pudge Rot).
    if def.toggle() {
        let val = primary_damage_value(data)?;
        let dps = dec_f64(val);
        return (dps > 0.0).then_some(AbilityDamage {
            amount: dps * seconds,
            kind,
            cadence: DamageCadence::Continuous,
        });
    }

    // Pure damage-per-second debuff (e.g. Axe Battle Hunger).
    if let Some(dps_val) = data.find("damage_per_second") {
        let dps = dec_f64(dps_val);
        let duration = data
            .find("duration")
            .or_else(|| data.find("AbilityDuration"))
            .map_or(seconds, dec_f64);
        return (dps > 0.0).then_some(AbilityDamage {
            amount: dps * seconds.min(duration),
            kind,
            cadence: DamageCadence::Continuous,
        });
    }

    // Periodic DoT keyed by `AbilityDamage` + `AbilityDuration` + `ticks` (e.g. Witch Doctor Maledict).
    if let (Some(dps_val), Some(dur_val), Some(_)) = (
        data.find("AbilityDamage"),
        data.find("AbilityDuration"),
        data.find("ticks"),
    ) {
        let dps = dec_f64(dps_val);
        let duration = dec_f64(dur_val);
        return (dps > 0.0).then_some(AbilityDamage {
            amount: dps * seconds.min(duration),
            kind,
            cadence: DamageCadence::Cast,
        });
    }

    // Standard single-application damaging ability (Storm Bolt, Impale, Finger of Death,
    // Scream of Pain, Sonic Wave, Culling Blade, Counter Helix, Paralyzing Cask, Fissure,
    // Aftershock, Echo Slam, Meat Hook, Death Ward, and every future hero ability).
    let val = primary_damage_value(data)?;
    let amount = dec_f64(val);
    (amount > 0.0).then_some(AbilityDamage {
        amount,
        kind,
        cadence: DamageCadence::Cast,
    })
}

fn neutral_damage(
    spell: &Spell,
    level: u8,
    seconds: f64,
    observation: AbilityObservation<'_>,
) -> Option<AbilityDamage> {
    let AbilityObservation {
        actor,
        target,
        clock,
        schedule,
    } = observation;
    match *spell {
        Spell::Cast { act, .. } => cast_damage(act, level, target, seconds, clock, schedule),
        Spell::Storm {
            radius,
            near_radius,
            near_dps,
            far_dps,
            ..
        } => {
            let distance = (dotaoss_core::isqrt64(actor.pos.distance_squared(target.pos)) / 65536)
                .min(i64::from(i32::MAX)) as i32;
            let dps = if distance <= near_radius {
                near_dps
            } else {
                let span = i64::from(radius - near_radius).max(1);
                (i64::from(far_dps)
                    + i64::from(near_dps - far_dps) * i64::from((radius - distance).max(0)) / span)
                    as i32
            };
            continuous(f64::from(dps) * seconds)
        }
        Spell::Strike(Strike::Bash {
            chance_pct, damage, ..
        }) => Some(AbilityDamage {
            amount: f64::from(at_level(&damage, level)) * f64::from(chance_pct) / 100.0,
            kind: DamageKind::Physical,
            cadence: DamageCadence::Attack,
        }),
        Spell::Strike(Strike::Crit {
            chance_pct,
            mult_pct,
            ..
        }) => Some(AbilityDamage {
            amount: f64::from(actor.attack_damage.max(0))
                * f64::from((at_level(&mult_pct, level) - 100).max(0))
                * f64::from(chance_pct)
                / 10000.0,
            kind: DamageKind::Physical,
            cadence: DamageCadence::Attack,
        }),
        Spell::Strike(Strike::Lay {
            dps,
            hero_ms,
            other_ms,
            ..
        }) => continuous(
            f64::from(at_level(&dps, level))
                * seconds.min(
                    f64::from(if target.kind == UnitKind::Hero {
                        hero_ms
                    } else {
                        other_ms
                    }) / 1000.0,
                ),
        ),
        Spell::Strike(Strike::Petrify {
            below_pct, ms, dps, ..
        }) if i64::from(actor.hp) * 100 < i64::from(actor.max_hp) * i64::from(below_pct) => {
            Some(AbilityDamage {
                amount: f64::from(dps) * seconds.min(f64::from(at_level(&ms, level)) / 1000.0),
                kind: DamageKind::Physical,
                cadence: DamageCadence::Continuous,
            })
        }
        Spell::Uncast
        | Spell::Idle
        | Spell::GoldUpgrade { .. }
        | Spell::Upgrade
        | Spell::Piercing
        | Spell::Aura(_)
        | Spell::Intrinsic { .. }
        | Spell::Block { .. }
        | Spell::Throe(_)
        | Spell::Strike(_) => None,
    }
}

fn cast_damage(
    act: Act,
    level: u8,
    target: &UnitView,
    seconds: f64,
    clock: u32,
    schedule: rules::Schedule,
) -> Option<AbilityDamage> {
    match act {
        Act::Eggs(eggs) => hit(
            f64::from(at_level(&eggs.damage, level)),
            DamageKind::Magical,
        ),
        Act::Stomp {
            damage,
            growth,
            other_pct,
            kind,
            ..
        } => {
            let base = at_level(&damage, level);
            let amount = growth.map_or(base, |growth| growth.amount(base, level, clock, schedule));
            let scale = if target.kind == UnitKind::Hero {
                100
            } else {
                other_pct
            };
            hit(f64::from(amount) * f64::from(scale) / 100.0, kind)
        }
        Act::Bolt {
            hero_damage,
            other_damage,
            ..
        } => hit(
            f64::from(if target.kind == UnitKind::Hero {
                hero_damage
            } else {
                other_damage
            }),
            DamageKind::Magical,
        ),
        Act::Chain { damage, .. } | Act::Spikes { damage, .. } | Act::Shockwave { damage, .. } => {
            hit(f64::from(at_level(&damage, level)), DamageKind::Magical)
        }
        Act::Boulder { damage, kind, .. } => hit(f64::from(at_level(&damage, level)), kind),
        Act::Smash {
            damage,
            current_pct,
            ..
        } => hit(
            f64::from(at_level(&damage, level))
                + f64::from(target.hp.max(0)) * f64::from(current_pct) / 100.0,
            DamageKind::Magical,
        ),
        Act::Pulses { damage, .. } => hit(f64::from(at_level(&damage, level)), DamageKind::Magical),
        Act::Leap { damage, .. } => hit(f64::from(damage), DamageKind::Magical),
        swoop @ Act::Swoop { .. } => continuous(swoop_burn(swoop, level, seconds)),
        Act::Burn { dps, ms, .. } => {
            let secs = seconds.min(f64::from(ms) / 1000.0);
            continuous(f64::from(at_level(&dps, level)) * secs)
        }
        Act::ManaBurn { base, .. } => hit(f64::from(at_level(&base, level)), DamageKind::Magical),
        Act::Heal { .. } | Act::IceArmor { .. } | Act::Vex { .. } | Act::TakeOff { .. } => None,
        Act::Ricochet { damage, .. } => {
            hit(f64::from(at_level(&damage, level)), DamageKind::Magical)
        }
        Act::Roar(spec) => {
            if seconds * f64::from(rules::TICKS_PER_SECOND) <= f64::from(spec.windup) {
                None
            } else {
                hit(
                    f64::from(spec.growth.amount(spec.damage, level, clock, schedule)),
                    DamageKind::Magical,
                )
            }
        }
        Act::Grab(spec) => {
            if target.kind != UnitKind::Hero
                || target
                    .effects
                    .iter()
                    .any(|effect| effect.id == EffectId::ILLUSION)
                || seconds * f64::from(rules::TICKS_PER_SECOND)
                    < f64::from(spec.duration.saturating_add(spec.flight))
            {
                return None;
            }
            hit(
                f64::from(spec.damage)
                    + f64::from(target.hp.max(0))
                        * f64::from(spec.health_growth.amount(0, level, clock, schedule))
                        / 10000.0,
                DamageKind::Pure,
            )
        }
        Act::Summon { .. }
        | Act::Enrage { .. }
        | Act::Bubble { .. }
        | Act::Push { .. }
        | Act::Purge { .. }
        | Act::Tornado { .. } => None,
    }
}

/// The base damage reported by an ability's catalogue, without caster-dependent bonuses.
pub fn ability_base_damage(id: AbilityId, level: u8) -> i32 {
    let Some(def) = dotaoss_core::ability_def(id) else {
        return 0;
    };
    if let Some(ability) = NeutralAbility::of(id) {
        return match *ability.spell() {
            Spell::Cast {
                act:
                    Act::Stomp { damage, .. }
                    | Act::Chain { damage, .. }
                    | Act::Smash { damage, .. }
                    | Act::Pulses { damage, .. }
                    | Act::Ricochet { damage, .. }
                    | Act::Spikes { damage, .. },
                ..
            } => at_level(&damage, level),
            Spell::Cast {
                act: Act::Bolt { hero_damage, .. },
                ..
            } => hero_damage,
            Spell::Cast {
                act: Act::Roar(spec),
                ..
            } => spec.damage,
            Spell::Cast {
                act: Act::Grab(spec),
                ..
            } => spec.damage,
            Spell::Storm { near_dps, .. } => near_dps,
            Spell::Strike(Strike::Bash { damage, .. }) => at_level(&damage, level),
            Spell::Strike(Strike::Lay { dps, .. }) => at_level(&dps, level),
            Spell::Strike(Strike::Petrify { dps, .. }) => dps,
            _ => 0,
        };
    }
    let Some(data) = dotaoss_core::ability_data(def.key) else {
        return 0;
    };
    if data.damage.is_none() {
        return 0;
    }
    let rank = usize::from(level.saturating_sub(1));
    primary_damage_value(data).map_or(0, |val| val.at(rank).0 / 1000)
}

fn integer(value: i32) -> Dec {
    Dec(value.saturating_mul(1000))
}
fn ticks(value: u32) -> Dec {
    Dec((u64::from(value) * 1000 / u64::from(rules::TICKS_PER_SECOND)).min(i32::MAX as u64) as i32)
}

/// A named numeric value that existing core metadata or a typed mechanic supplies.
/// Unknown fields remain absent rather than inventing data not present in the catalogue.
pub fn ability_value(id: AbilityId, level: u8, key: &str) -> Option<Dec> {
    ability_value_with(id, level, key, &AbilityEvalContext::default())
}

/// A named numeric value evaluated with hero-level, Scepter, Shard, talent, and AoE bonuses.
pub fn ability_value_with(
    id: AbilityId,
    level: u8,
    key: &str,
    ctx: &AbilityEvalContext<'_>,
) -> Option<Dec> {
    let def = dotaoss_core::ability_def(id)?;
    let common = match key {
        "AbilityManaCost" | "mana_cost" => {
            Some(integer(dotaoss_core::ability_mana_cost(id, level)))
        }
        "AbilityCooldown" | "cooldown" => Some(ticks(dotaoss_core::ability_cooldown(id, level))),
        "AbilityCastRange" | "cast_range" => {
            Some(integer(dotaoss_core::ability_cast_range(id, level)))
        }
        "AbilityCastPoint" | "cast_point" => Some(Dec(def.point.min(i32::MAX as u32) as i32)),
        "AbilityChannelTime" | "channel_time" => dotaoss_core::ability_channel_time(id, level)
            .map(|time| Dec(time.0.min(i32::MAX as u32) as i32)),
        _ => None,
    };
    common
        .or_else(|| NeutralAbility::of(id).and_then(|ability| neutral_value(ability, key, level)))
        .or_else(|| utility_value(id, key))
        .or_else(|| hero_value(def.key, key, level, ctx))
}

/// Exact `AbilityValues` / `Ability*` KV property lookup matching Dota 7.42a's Workshop
/// `GetSpecialValueInt`/`GetSpecialValueFloat`, without inventing cross-key aliases.
pub fn ability_exact_value_with(
    id: AbilityId,
    level: u8,
    key: &str,
    ctx: &AbilityEvalContext<'_>,
) -> Option<Dec> {
    let def = dotaoss_core::ability_def(id)?;
    let rank = usize::from(level.saturating_sub(1));
    if let Some(data) = dotaoss_core::ability_data(def.key) {
        if let Some(val) = data.find(key) {
            return Some(eval_ability_value(val, rank, ctx));
        }
        let kv_prop = match key {
            "AbilityManaCost" | "AbilityManacost" => data
                .find("AbilityManacost")
                .or_else(|| data.find("AbilityManaCost"))
                .map(|val| eval_ability_value(val, rank, ctx))
                .or_else(|| {
                    data.mana
                        .get(rank)
                        .or(data.mana.last())
                        .copied()
                        .map(integer)
                }),
            "AbilityCooldown" => data
                .cooldown
                .get(rank)
                .or(data.cooldown.last())
                .map(|ms| Dec(ms.0.min(i32::MAX as u32) as i32)),
            "AbilityCastRange" => data
                .cast_range
                .get(rank)
                .or(data.cast_range.last())
                .copied()
                .map(integer),
            "AbilityCastPoint" => data
                .cast_point
                .get(rank)
                .or(data.cast_point.last())
                .map(|ms| Dec(ms.0.min(i32::MAX as u32) as i32)),
            "AbilityChannelTime" => data
                .channel
                .get(rank)
                .or(data.channel.last())
                .map(|ms| Dec(ms.0.min(i32::MAX as u32) as i32)),
            _ => None,
        };
        if kv_prop.is_some() {
            return kv_prop;
        }
        return None;
    }
    NeutralAbility::of(id)
        .and_then(|ability| neutral_value(ability, key, level))
        .or_else(|| utility_value(id, key))
}

fn neutral_value(ability: NeutralAbility, key: &str, level: u8) -> Option<Dec> {
    let raw = match ability {
        NeutralAbility::StrengthOfTheImmortal => Some(&crate::roshan_data::ROSHAN_INHERENT_BUFFS),
        NeutralAbility::Devotion => Some(&crate::roshan_data::ROSHAN_DEVOTION),
        NeutralAbility::SpellBlock => Some(&crate::roshan_data::ROSHAN_SPELL_BLOCK),
        NeutralAbility::Bash => Some(&crate::roshan_data::ROSHAN_BASH),
        NeutralAbility::RoshanSlam => Some(&crate::roshan_data::ROSHAN_SLAM),
        NeutralAbility::RevengeRoar => Some(&crate::roshan_data::ROSHAN_REVENGEROAR),
        NeutralAbility::GrabAndThrow => Some(&crate::roshan_data::ROSHAN_GRAB),
        _ => None,
    };
    if let Some(value) = raw.and_then(|data| {
        data.values
            .iter()
            .find(|(name, _)| *name == key)
            .and_then(|(_, values)| {
                values
                    .get(usize::from(level.saturating_sub(1)))
                    .or_else(|| values.last())
            })
            .copied()
    }) {
        return Some(value);
    }
    match *ability.spell() {
        Spell::Cast { act, .. } => act_value(act, key, level),
        Spell::Aura(aura) => {
            if key == "radius" {
                Some(integer(aura.radius))
            } else {
                buff_value(aura.buff, key, level)
            }
        }
        Spell::Intrinsic { buff, aura, .. } => {
            if key == "radius" {
                aura.map(|aura| integer(aura.radius))
            } else {
                buff_value(buff, key, level)
            }
        }
        Spell::Block { buff, .. } => buff_value(buff, key, level),
        Spell::Storm {
            radius,
            near_radius,
            near_dps,
            far_dps,
            period_ms,
            buff,
            ..
        } => match key {
            "radius" => Some(integer(radius)),
            "near_radius" => Some(integer(near_radius)),
            "damage" | "damage_per_second" => Some(integer(near_dps)),
            "far_damage_per_second" => Some(integer(far_dps)),
            "interval" => Some(Dec(period_ms)),
            _ => buff_value(buff, key, level),
        },
        Spell::Strike(strike) => strike_value(strike, key, level),
        Spell::Throe(Throe::Rouse {
            radius, ms, buff, ..
        }) => match key {
            "radius" => Some(integer(radius)),
            "duration" => Some(Dec(ms)),
            _ => buff_value(buff, key, level),
        },
        Spell::Throe(Throe::Split {
            count,
            hp,
            damage,
            life_ms,
            radius,
            slow_pct,
            slow_ms,
            ..
        }) => match key {
            "count" => Some(integer(at_level(&count, level))),
            "health" => Some(integer(at_level(&hp, level))),
            "damage" => Some(integer(at_level(&damage, level))),
            "duration" => Some(Dec(life_ms)),
            "radius" => Some(integer(radius)),
            "slow_amount" => Some(integer(slow_pct)),
            "slow_duration" => Some(Dec(slow_ms)),
            _ => None,
        },
        Spell::Uncast
        | Spell::Idle
        | Spell::GoldUpgrade { .. }
        | Spell::Upgrade
        | Spell::Piercing => None,
    }
}

fn egg_value(eggs: dotaoss_core::Eggs, key: &str, level: u8) -> Option<Dec> {
    match key {
        "egg_count" => Some(integer(eggs.count)),
        "egg_distance" => Some(integer(eggs.distance)),
        "egg_spread_angle" => Some(integer(eggs.spread_degrees)),
        "fuse_duration" => Some(Dec(eggs.fuse_ms)),
        "damage" => Some(integer(at_level(&eggs.damage, level))),
        "radius" => Some(integer(at_level(&eggs.radius, level))),
        "slow_duration" => Some(Dec(eggs.silence_ms)),
        _ => None,
    }
}

/// What a Searing Swoop's fire burns into one standing in it for `seconds`, before mitigation.
fn swoop_burn(act: Act, level: u8, seconds: f64) -> f64 {
    let Act::Swoop { dps, burn_ms, .. } = act else {
        return 0.0;
    };
    f64::from(at_level(&dps, level)) * seconds.min(f64::from(at_level(&burn_ms, level)) / 1000.0)
}

/// [`act_value`] of a Searing Swoop.
fn swoop_value(act: Act, key: &str, level: u8) -> Option<Dec> {
    let Act::Swoop {
        length,
        width,
        dive_ms,
        spacing,
        ahead,
        radius,
        dps,
        burn_ms,
        interval_ms,
    } = act
    else {
        return None;
    };
    match key {
        "dive_length" => Some(integer(length)),
        "dive_width" => Some(integer(width)),
        "dive_duration" => Some(Dec(dive_ms)),
        "fireball_spacing" => Some(integer(spacing)),
        "fireball_forward_offset" => Some(integer(ahead)),
        "radius" => Some(integer(radius)),
        "damage" => Some(integer(at_level(&dps, level))),
        "duration" => Some(Dec(at_level(&burn_ms, level))),
        "burn_interval" => Some(Dec(interval_ms)),
        _ => None,
    }
}

fn act_value(act: Act, key: &str, level: u8) -> Option<Dec> {
    match act {
        Act::Eggs(eggs) => egg_value(eggs, key, level),
        Act::Stomp {
            radius,
            damage,
            hero_ms,
            other_ms,
            then,
            ..
        } => match key {
            "radius" => Some(integer(at_level(&radius, level))),
            "damage" => Some(integer(at_level(&damage, level))),
            "duration" | "stomp_duration" => Some(Dec(at_level(&hero_ms, level))),
            "creep_duration" => Some(Dec(at_level(&other_ms, level))),
            _ => match then {
                dotaoss_core::Then::Wear { buff, .. } => buff_value(buff, key, level),
                dotaoss_core::Then::Stun => None,
            },
        },
        Act::Bolt {
            speed,
            hero_damage,
            other_damage,
            ms,
            ..
        } => match key {
            "speed" => Some(integer(speed)),
            "damage" | "hero_damage" => Some(integer(hero_damage)),
            "creep_damage" => Some(integer(other_damage)),
            "duration" => Some(Dec(ms)),
            _ => None,
        },
        Act::Chain {
            damage,
            targets,
            radius,
            delay_ms,
            keep_pct,
        } => match key {
            "damage" => Some(integer(at_level(&damage, level))),
            "targets" => Some(integer(i32::from(targets))),
            "radius" => Some(integer(radius)),
            "jump_delay" => Some(Dec(delay_ms)),
            "damage_keep_pct" => Some(integer(at_level(&keep_pct, level))),
            _ => None,
        },
        Act::Summon {
            count,
            hp,
            damage,
            life_ms,
            ..
        } => match key {
            "count" => Some(integer(i32::from(count))),
            "health" => Some(integer(at_level(&hp, level))),
            "damage" => Some(integer(at_level(&damage, level))),
            "duration" => Some(Dec(life_ms)),
            _ => None,
        },
        Act::Enrage { buff, ms, .. } => {
            if key == "duration" {
                Some(Dec(ms))
            } else {
                buff_value(buff, key, level)
            }
        }
        Act::Smash {
            reach,
            radius,
            damage,
            current_pct,
            ms,
        } => match key {
            "range" => Some(integer(reach)),
            "radius" => Some(integer(at_level(&radius, level))),
            "damage" => Some(integer(at_level(&damage, level))),
            "current_health_pct" => Some(integer(current_pct)),
            "duration" => Some(Dec(ms)),
            _ => None,
        },
        Act::Spikes {
            speed,
            lines,
            spread_deg,
            length,
            width,
            damage,
            afflicts,
            ms,
        } => match key {
            "lines" => Some(integer(i32::from(lines))),
            "speed" => Some(integer(speed)),
            "spread" => Some(integer(spread_deg)),
            "length" => Some(integer(length)),
            "width" => Some(integer(width)),
            "damage" => Some(integer(at_level(&damage, level))),
            "duration" => Some(Dec(at_level(&ms, level))),
            "break_duration" if afflicts == Afflicts::Break => Some(Dec(at_level(&ms, level))),
            _ => None,
        },
        Act::Shockwave {
            distance,
            speed,
            start_radius,
            end_radius,
            damage,
        } => match key {
            "distance" => Some(integer(distance)),
            "speed" => Some(integer(speed)),
            "radius_start" => Some(integer(start_radius)),
            "radius_end" => Some(integer(end_radius)),
            "damage" => Some(integer(at_level(&damage, level))),
            _ => None,
        },
        Act::Boulder {
            radius, damage, ms, ..
        } => match key {
            "impact_radius" => Some(integer(radius)),
            "base_damage" => Some(integer(at_level(&damage, level))),
            "stun_duration" => Some(Dec(at_level(&ms, level))),
            _ => None,
        },
        Act::Bubble {
            absorb,
            ms,
            heal_pct,
            radius,
        } => match key {
            "damage_absorb" => Some(integer(at_level(&absorb, level))),
            "duration" => Some(Dec(ms)),
            "heal_pct" => Some(integer(heal_pct)),
            "radius" => Some(integer(radius)),
            _ => None,
        },
        Act::Push { distance, speed } => match key {
            "distance" => Some(integer(distance)),
            "speed" => Some(integer(speed)),
            _ => None,
        },
        Act::Purge { start_pct, ms, .. } => match key {
            "slow_amount" => Some(integer(start_pct)),
            "duration" => Some(Dec(ms)),
            _ => None,
        },
        Act::Tornado { life_ms, .. } => (key == "duration").then_some(Dec(life_ms)),
        Act::Pulses {
            radius,
            damage,
            count,
            interval_ms,
            slow,
            slow_ms,
            ..
        } => match key {
            "radius" => Some(integer(radius)),
            "damage" => Some(integer(at_level(&damage, level))),
            "pulse_count" => Some(integer(i32::from(count))),
            "pulse_interval" => Some(Dec(interval_ms)),
            "slow_pct" => Some(integer(-slow.get(Stat::MovePct, level))),
            "slow_duration" => Some(Dec(slow_ms)),
            _ => None,
        },
        Act::Ricochet {
            damage,
            bounces,
            range,
            delay_ms,
            slow,
            slow_ms,
            ..
        } => match key {
            "damage" => Some(integer(at_level(&damage, level))),
            "bounces" => Some(integer(at_level(&bounces, level))),
            "bounce_range" => Some(integer(range)),
            "bounce_delay" => Some(Dec(delay_ms)),
            "slow" => Some(integer(-slow.get(Stat::MovePct, level))),
            "duration" => Some(Dec(slow_ms)),
            _ => None,
        },
        Act::Leap {
            distance,
            speed,
            acceleration,
            radius,
            damage,
            leaps,
            slow,
            slow_ms,
            ..
        } => match key {
            "leap_distance" => Some(integer(distance)),
            "leap_speed" => Some(integer(speed)),
            "leap_acceleration" => Some(integer(acceleration)),
            "radius" => Some(integer(radius)),
            "flop_damage" => Some(integer(damage)),
            "max_bounces" => Some(integer(i32::from(leaps))),
            "slow" => Some(integer(slow.get(Stat::MovePct, level))),
            "slow_duration" => Some(Dec(slow_ms)),
            _ => None,
        },
        swoop @ Act::Swoop { .. } => swoop_value(swoop, key, level),
        Act::Heal { health } => (key == "health").then_some(integer(at_level(&health, level))),
        Act::ManaBurn { base, int_milli } => match key {
            "burn_amount" => Some(integer(at_level(&base, level))),
            "int_multiplier" => Some(Dec(at_level(&int_milli, level))),
            _ => None,
        },
        Act::IceArmor { armor, ms } => match key {
            "armor_bonus" => Some(integer(at_level(&armor, level))),
            "duration" => Some(Dec(ms)),
            _ => None,
        },
        Act::Burn {
            dps,
            ms,
            building_pct,
            ..
        } => match key {
            "burn_damage" => Some(integer(at_level(&dps, level))),
            "duration" => Some(Dec(ms)),
            "building_damage_pct" => Some(integer(building_pct)),
            _ => None,
        },
        Act::Vex { speed, ms } => match key {
            "projectile_speed" => Some(integer(at_level(&speed, level))),
            "duration" => Some(Dec(ms)),
            _ => None,
        },
        Act::TakeOff {
            move_penalty_pct,
            mana_per_sec,
        } => match key {
            "move_speed_penalty" => Some(integer(at_level(&move_penalty_pct, level))),
            "cost_per_second" => Some(integer(mana_per_sec)),
            _ => None,
        },
        Act::Roar(spec) => match key {
            "radius" => Some(integer(spec.radius)),
            "damage" => Some(integer(spec.damage)),
            "windup_time" => Some(ticks(spec.windup)),
            "duration" => Some(ticks(spec.aura_duration)),
            _ => None,
        },
        Act::Grab(spec) => match key {
            "damage" => Some(integer(spec.damage)),
            "damage_per_combo" => Some(integer(spec.damage_per_throw)),
            "channel_time" => Some(ticks(spec.duration)),
            "interval" => Some(ticks(spec.contact_after)),
            "max_knockback_distance" => Some(integer(spec.distance)),
            "knockback_height" => Some(integer(spec.height)),
            "stun_duration" => Some(ticks(spec.stun)),
            _ => None,
        },
    }
}

fn strike_value(strike: Strike, key: &str, level: u8) -> Option<Dec> {
    match strike {
        Strike::Disarm { hits, ms, .. } => match key {
            "hits" => Some(integer(i32::from(hits))),
            "duration" => Some(Dec(at_level(&ms, level))),
            _ => None,
        },
        Strike::Break { ms } => (key == "duration").then_some(Dec(ms)),
        Strike::Lay {
            buff,
            hero_ms,
            other_ms,
            dps,
            ..
        } => match key {
            "damage" | "damage_per_second" => Some(integer(at_level(&dps, level))),
            "duration" => Some(Dec(hero_ms)),
            "creep_duration" => Some(Dec(other_ms)),
            _ => buff_value(buff, key, level),
        },
        Strike::Crit {
            chance_pct,
            mult_pct,
            ..
        } => match key {
            "crit_chance" => Some(integer(chance_pct)),
            "crit_multiplier" => Some(integer(at_level(&mult_pct, level))),
            _ => None,
        },
        Strike::Splash { radius, pct } => match key {
            "radius" => Some(integer(radius)),
            "damage_pct" => Some(integer(pct)),
            _ => None,
        },
        Strike::Petrify {
            below_pct, ms, dps, ..
        } => match key {
            "health_threshold" => Some(integer(below_pct)),
            "duration" => Some(Dec(at_level(&ms, level))),
            "damage" | "damage_per_second" => Some(integer(dps)),
            _ => None,
        },
        Strike::Bash {
            chance_pct,
            damage,
            stun_ms,
            ..
        } => match key {
            "bash_chance" => Some(integer(chance_pct)),
            "damage" | "bonus_damage" => Some(integer(at_level(&damage, level))),
            "stun_duration" => Some(Dec(at_level(&stun_ms, level))),
            _ => None,
        },
        // Strikes only items carry: no neutral's ability holds one.
        Strike::Cleave { .. } | Strike::Chain { .. } | Strike::Split { .. } => None,
    }
}

fn buff_value(buff: Buff, key: &str, level: u8) -> Option<Dec> {
    let has = |stat| buff.stats.iter().any(|(held, _)| *held == stat);
    let stat = match key {
        "bonus_movement_speed" | "movement_speed_pct" => Stat::MovePct,
        "bonus_attack_speed" => Stat::AttackSpeed,
        "bonus_armor" => Stat::Armor,
        "base_armor_pct" => Stat::BaseArmorPct,
        "bonus_damage" => Stat::Damage,
        "damage_pct" if has(Stat::OutgoingAttackPct) => Stat::OutgoingAttackPct,
        "damage_pct" => Stat::DamagePct,
        "outgoing_damage_pct" => Stat::OutgoingPct,
        "bonus_health_pct" => Stat::MaxHpPct,
        "magic_resistance" => Stat::MagicResistPct,
        "magic_resistance_creeps" => Stat::MagicResistCreepPct,
        "health_regen" => Stat::HpRegen,
        "mana_regen" => Stat::ManaRegen,
        "regen_reduction_pct" => Stat::RegenCutPct,
        "restoration_reduction" => Stat::RestorationCutPct,
        "heal_amp" if has(Stat::OutgoingHealAmpPct) => Stat::OutgoingHealAmpPct,
        "heal_amp" => Stat::RestorationAmpPct,
        "lifesteal_pct" => Stat::LifestealPct,
        "magic_damage_taken_pct" if has(Stat::MagicTakenPct) => Stat::MagicTakenPct,
        "spell_amp" | "magic_damage_taken_pct" => Stat::SpellAmpTakenPct,
        "cooldown_reduction_pct" => Stat::CooldownPct,
        "accuracy_pct" => Stat::AccuracyPct,
        "slow_resistance" => Stat::SlowResistPct,
        "status_resistance" => Stat::StatusResistPct,
        "illusion_attack_reduction_pct" => Stat::IllusionAttackReductionPct,
        "incoming_damage_pct" => Stat::IncomingDamagePct,
        _ => return None,
    };
    if !has(stat) {
        return None;
    }
    let value = buff.get(stat, level);
    Some(match stat {
        Stat::HpRegen => Dec(value.saturating_mul(100)),
        Stat::ManaRegen => Dec(value.saturating_mul(10)),
        _ => integer(value),
    })
}

fn utility_value(id: AbilityId, key: &str) -> Option<Dec> {
    match id {
        AbilityId::BURST => match key {
            "duration" => Some(ticks(rules::COURIER_BURST_TICKS)),
            "bonus_movement_speed" | "movement_speed_pct" => {
                Some(integer(rules::COURIER_BURST_PCT))
            }
            _ => None,
        },
        AbilityId::SHIELD => (key == "duration").then_some(ticks(rules::COURIER_SHIELD_TICKS)),
        AbilityId::TAKE_STASH => {
            (key == "stash_range").then_some(integer(rules::COURIER_STASH_RANGE))
        }
        AbilityId::DELIVER => {
            (key == "deliver_range").then_some(integer(rules::COURIER_HANDOFF_RANGE))
        }
        AbilityId::CAPTURE => {
            (key == "base_capture_time").then_some(ticks(dotaoss_core::CAPTURE_TICKS))
        }
        AbilityId::LAMP_USE => match key {
            "active_duration" => Some(ticks(dotaoss_core::LAMP_LIT_TICKS)),
            "inactive_duration" => Some(ticks(dotaoss_core::LAMP_OFF_TICKS)),
            _ => None,
        },
        _ => None,
    }
}

/// Selects the primary damage value from an imported hero [`AbilityData`].
fn primary_damage_value(data: &AbilityData) -> Option<&'static AbilityValue> {
    for candidate in [
        "damage",
        "AbilityDamage",
        "base_damage",
        "strike_damage",
        "damage_per_second",
    ] {
        if let Some(val) = data.find(candidate) {
            return Some(val);
        }
    }
    if let Some(val) = data
        .values
        .iter()
        .find(|v| v.name.ends_with("_initial_damage"))
    {
        return Some(val);
    }
    data.values.iter().find(|v| {
        v.name.ends_with("_damage")
            && !v.name.starts_with("bonus_")
            && !v.name.starts_with("scepter_")
            && !v.name.starts_with("shard_")
            && !v.name.starts_with("stack_")
            && !v.name.starts_with("bounce_")
            && !v.name.starts_with("strength_")
            && !v.name.starts_with("duration_")
            && !v.name.starts_with("cleave_")
            && !v.name.contains("_bonus_")
            && !v.name.contains("_echo_")
            && !v.name.contains("_per_")
    })
}

fn is_primary_aoe_value(name: &str) -> bool {
    !name.contains("vision")
        && !name.contains("cleave")
        && !name.starts_with("knockback_")
        && !name.contains("_line_width_")
        && !name.ends_with("_width_creep")
        && !name.ends_with("_width_hero")
}

/// Primary area-of-effect radius for a hero ability at `level`, derived generically from
/// `dotaoss_core::ability_data` and its `aoe` flags (widened by `ctx.aoe_bonus` via
/// [`dotaoss_core::widened`] when marked `affected_by_aoe_increase`). Returns `0` when the
/// ability has no active area radius.
pub fn ability_area_radius(id: AbilityId, level: u8, ctx: &AbilityEvalContext<'_>) -> i32 {
    let Some(def) = dotaoss_core::ability_def(id) else {
        return 0;
    };
    let Some(data) = dotaoss_core::ability_data(def.key) else {
        return 0;
    };
    let rank = usize::from(level.saturating_sub(1));

    let eval_int = |val: &AbilityValue| -> i32 {
        if val.aoe && ctx.aoe_pct_permille != 0 {
            let base = eval_ability_value(
                val,
                rank,
                &AbilityEvalContext {
                    aoe_pct_permille: 0,
                    ..*ctx
                },
            );
            if base.0 <= 0 {
                return 0;
            }
            let mult = 1.0_f32 + (ctx.aoe_pct_permille as f32) / 1000.0_f32;
            ((base.0 as f32 / 1000.0_f32) * mult) as i32
        } else {
            eval_ability_value(val, rank, ctx).0 / 1000
        }
    };

    // Tier 1: primary `aoe`-flagged radius/area values (e.g. `radius`, `bolt_aoe`, `rot_radius`,
    // `area_of_effect`, `shadowraze_radius`, `presence_radius`, `requiem_radius`,
    // `flesh_heap_range`, `aftershock_range`, `echo_slam_damage_range`, `speed_aoe`,
    // `splash_radius`, `aoe_radius`, `shard_aoe`, `bounce_range`, `bounce_radius`, `final_aoe`,
    // `width`).
    let mut best_primary = 0;
    let mut has_gated_primary = false;
    for val in data
        .values
        .iter()
        .filter(|v| v.aoe && is_primary_aoe_value(v.name))
    {
        let evaluated = eval_int(val);
        if evaluated > best_primary {
            best_primary = evaluated;
        } else if evaluated == 0 && !val.bonuses.is_empty() {
            has_gated_primary = true;
        }
    }
    if best_primary > 0 {
        return best_primary;
    }
    // If a primary AoE value exists but is gated behind an unowned talent/Scepter/Shard
    // (e.g. Lion Hex L25, Finger Scepter, QoP Shadow Strike Scepter, Blink Shard, Death Ward
    // Scepter), do not fall back to secondary cleave/cone fields.
    if has_gated_primary {
        return 0;
    }

    // Tier 2: non-`aoe`-flagged `*_radius` fields (e.g. Earthshaker Fissure's `fissure_radius`).
    if let Some(val) = data.values.iter().find(|v| {
        v.name.ends_with("_radius")
            && !v.name.contains("vision")
            && !v.name.starts_with("projectile_body_")
            && !v.name.starts_with("spread_")
            && !v.name.starts_with("soul_collection_")
    }) {
        let evaluated = eval_int(val);
        if evaluated > 0 {
            return evaluated;
        }
    }

    // Tier 3: cleave/cone `aoe`-flagged distance values (e.g. Sven Great Cleave, Earthshaker
    // Enchant Totem Scepter cleave).
    let mut best_cleave = 0;
    for val in data
        .values
        .iter()
        .filter(|v| v.aoe && v.name.contains("cleave") && v.name.ends_with("_distance"))
    {
        let evaluated = eval_int(val);
        if evaluated > best_cleave {
            best_cleave = evaluated;
        }
    }
    best_cleave
}

fn hero_value(
    ability_key: &str,
    key: &str,
    level: u8,
    ctx: &AbilityEvalContext<'_>,
) -> Option<Dec> {
    let data = dotaoss_core::ability_data(ability_key)?;
    let rank = usize::from(level.saturating_sub(1));
    if let Some(val) = data.find(key) {
        return Some(eval_ability_value(val, rank, ctx));
    }
    // Generic & legacy key aliases resolved through the imported AbilityData table.
    let val = match key {
        "damage" | "hook_damage" | "requiem_damage" => primary_damage_value(data),
        "damage_per_second" => data
            .find("rot_damage")
            .or_else(|| data.find("dismember_damage")),
        "radius" => data
            .values
            .iter()
            .find(|v| v.aoe && is_primary_aoe_value(v.name))
            .or_else(|| data.find("fissure_radius"))
            .or_else(|| data.find("hook_width"))
            .or_else(|| data.find("soul_collection_radius")),
        "range" => data
            .find("shadowraze_range")
            .or_else(|| data.find("AbilityCastRange")),
        "hook_distance" => data.find("AbilityCastRange"),
        "pull_speed" => data.find("pull_units_per_second"),
        "max_souls" => data.find("necromastery_max_souls"),
        "bonus_movement_speed" => data.find("bonus_move_speed"),
        "max_targets" => data.find("max_collection_count"),
        "duration" => data
            .find("AbilityDuration")
            .or_else(|| data.find("stun_duration"))
            .or_else(|| data.find("bolt_stun_duration"))
            .or_else(|| data.find("fissure_duration"))
            .or_else(|| data.find("hero_duration")),
        _ => None,
    }?;
    Some(eval_ability_value(val, rank, ctx))
}

/// Whether a named spell is the observed cast point. O(1); an item cast is known not to be it.
pub fn spell_in_cast_point(unit: &UnitView, id: AbilityId) -> bool {
    unit.cast.is_some_and(|cast| cast.ability == Some(id))
}
/// No cast point is false. An observed item cast does not identify which item was used.
pub fn item_in_cast_point(unit: &UnitView) -> Option<bool> {
    match unit.cast {
        None => Some(false),
        Some(cast) if cast.ability.is_some() => Some(false),
        Some(_) => None,
    }
}

#[cfg(test)]
mod courier_handoff_tests {
    use super::*;
    use dotaoss_proto::{Angle, Attributes, EntityId, Fixed, HeroId, StatusFlags, Team, Vec2};

    fn dummy_hero(hero: HeroId, level: u8) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
            barriers: Vec::new(),
            id: EntityId {
                idx: 1,
                generation: 1,
            },
            kind: UnitKind::Hero,
            team: Team::Radiant,
            pos: Vec2::ZERO,
            facing: Angle { brads: 0 },
            hp: 1000,
            max_hp: 1000,
            mana: 500,
            max_mana: 500,
            move_speed: Fixed::from_int(300),
            attack_damage: 60,
            attack_damage_min: 58,
            attack_damage_max: 62,
            attack_range: Fixed::from_int(150),
            attack_time: 1700,
            attack_point: 400,
            attack_speed: 100,
            attack_speed_fraction: 0,
            ability_layout_epoch: 0,
            active_item: None,
            armor: Fixed::from_int(3),
            magic_resist: Fixed::from_ratio(25, 100),
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            vision_radius: Some(Fixed::from_int(1800)),
            true_sight_radius: Some(Fixed::ZERO),
            statuses: StatusFlags::default(),
            attributes: Attributes {
                strength: Fixed::from_int(20),
                agility: Fixed::from_int(20),
                intelligence: Fixed::from_int(20),
            },
            primary: None,
            hero: Some(hero),
            owner: None,
            level,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            town_portal: None,
            neutral_creep: None,
            cast: None,
            queue: Vec::new(),
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
        }
    }

    fn obs<'a>(actor: &'a UnitView, target: &'a UnitView) -> AbilityObservation<'a> {
        AbilityObservation {
            actor,
            target,
            clock: 0,
            schedule: rules::Schedule::of(0),
        }
    }

    #[test]
    fn courier_deliver_range_reports_the_handoff_distance_without_a_cast_range() {
        assert_eq!(
            ability_value(AbilityId::DELIVER, 1, "deliver_range"),
            Some(Dec(400_000)),
            "Transfer Items projects its 7.41f handoff distance in world units"
        );
        assert_eq!(
            ability_value(AbilityId::DELIVER, 1, "AbilityCastRange"),
            Some(Dec(0)),
            "a no-target ability has no cast range to substitute for its handoff distance"
        );
        assert_eq!(
            ability_value(AbilityId::TAKE_STASH, 1, "deliver_range"),
            None,
            "a delivery-only value must not become a generic stash/pickup range"
        );
    }

    #[test]
    fn data_driven_ability_values_and_damage_projections_cover_all_heroes() {
        let target = dummy_hero(HeroId::PUDGE, 1);

        // Sven: storm_bolt
        let sven = dummy_hero(HeroId::SVEN, 7);
        assert_eq!(ability_base_damage(AbilityId::STORM_BOLT, 4), 320);
        assert_eq!(
            ability_value(AbilityId::STORM_BOLT, 4, "bolt_aoe"),
            Some(Dec(310_000))
        );
        let bolt = ability_damage_projection(AbilityId::STORM_BOLT, 4, 2.0, obs(&sven, &target))
            .expect("storm_bolt projection");
        assert_eq!(bolt.amount, 320.0);
        assert_eq!(bolt.kind, DamageKind::Magical);
        assert_eq!(bolt.cadence, DamageCadence::Cast);
        // Bonus::HeroLevels on Wrath of God: 0.08 + 0.02 * 7 = 0.22
        let sven_ctx = AbilityEvalContext {
            hero_level: 7,
            ..AbilityEvalContext::default()
        };
        assert_eq!(
            ability_value_with(
                AbilityId::WRATH_OF_GOD,
                1,
                "bonus_damage_per_str",
                &sven_ctx
            ),
            Some(Dec(220))
        );

        // Lion: impale (EARTH_SPIKE) & finger_of_death (including Scepter bonus)
        let lion = dummy_hero(HeroId::LION, 12);
        assert_eq!(ability_base_damage(AbilityId::EARTH_SPIKE, 4), 300);
        assert_eq!(
            ability_value(AbilityId::EARTH_SPIKE, 4, "width"),
            Some(Dec(140_000))
        );
        let impale = ability_damage_projection(AbilityId::EARTH_SPIKE, 4, 2.0, obs(&lion, &target))
            .expect("impale projection");
        assert_eq!(impale.amount, 300.0);
        assert_eq!(impale.kind, DamageKind::Magical);

        assert_eq!(ability_base_damage(AbilityId::FINGER_OF_DEATH, 3), 800);
        let finger =
            ability_damage_projection(AbilityId::FINGER_OF_DEATH, 3, 2.0, obs(&lion, &target))
                .expect("finger projection");
        assert_eq!(finger.amount, 800.0);
        assert_eq!(finger.kind, DamageKind::Magical);
        let scepter_ctx = AbilityEvalContext {
            scepter: true,
            ..AbilityEvalContext::default()
        };
        assert_eq!(
            ability_value_with(AbilityId::FINGER_OF_DEATH, 3, "damage", &scepter_ctx),
            Some(Dec(900_000))
        );

        // Queen of Pain: shadow_strike, scream_of_pain, sonic_wave
        let qop = dummy_hero(HeroId::QUEEN_OF_PAIN, 12);
        assert_eq!(ability_base_damage(AbilityId::SHADOW_STRIKE, 1), 50);
        let strike_6s =
            ability_damage_projection(AbilityId::SHADOW_STRIKE, 1, 6.0, obs(&qop, &target))
                .expect("shadow_strike projection");
        assert_eq!(strike_6s.amount, 100.0); // 50 initial + 2 ticks * 25
        assert_eq!(strike_6s.kind, DamageKind::Magical);

        assert_eq!(ability_base_damage(AbilityId::SCREAM_OF_PAIN, 4), 345);
        assert_eq!(
            ability_value(AbilityId::SCREAM_OF_PAIN, 4, "area_of_effect"),
            Some(Dec(600_000))
        );
        let scream =
            ability_damage_projection(AbilityId::SCREAM_OF_PAIN, 4, 2.0, obs(&qop, &target))
                .expect("scream_of_pain projection");
        assert_eq!(scream.amount, 345.0);
        assert_eq!(scream.kind, DamageKind::Magical);

        assert_eq!(ability_base_damage(AbilityId::SONIC_WAVE, 3), 585);
        let sonic = ability_damage_projection(AbilityId::SONIC_WAVE, 3, 2.0, obs(&qop, &target))
            .expect("sonic_wave projection");
        assert_eq!(sonic.amount, 585.0);
        assert_eq!(sonic.kind, DamageKind::Pure);

        // Axe: berserkers_call (non-damaging) & culling_blade (pure)
        let axe = dummy_hero(HeroId::AXE, 12);
        assert_eq!(ability_base_damage(AbilityId::BERSERKERS_CALL, 4), 0);
        assert!(
            ability_damage_projection(AbilityId::BERSERKERS_CALL, 4, 2.0, obs(&axe, &target))
                .is_none()
        );
        assert_eq!(
            ability_value(AbilityId::BERSERKERS_CALL, 4, "radius"),
            Some(Dec(315_000))
        );
        let axe_aoe_ctx = AbilityEvalContext {
            aoe_bonus: 75,
            extra_bonus_keys: &["special_bonus_unique_axe_2"],
            ..AbilityEvalContext::default()
        };
        assert_eq!(
            ability_value_with(AbilityId::BERSERKERS_CALL, 4, "radius", &axe_aoe_ctx),
            Some(Dec(460_000)) // 315 + 70 talent + 75 aoe_bonus
        );
        assert_eq!(ability_base_damage(AbilityId::CULLING_BLADE, 3), 475);
        let cull = ability_damage_projection(AbilityId::CULLING_BLADE, 3, 2.0, obs(&axe, &target))
            .expect("culling_blade projection");
        assert_eq!(cull.amount, 475.0);
        assert_eq!(cull.kind, DamageKind::Pure);

        // Witch Doctor: paralyzing_cask & maledict
        let wd = dummy_hero(HeroId::WITCH_DOCTOR, 10);
        assert_eq!(ability_base_damage(AbilityId::PARALYZING_CASK, 4), 100);
        let cask = ability_damage_projection(AbilityId::PARALYZING_CASK, 4, 2.0, obs(&wd, &target))
            .expect("paralyzing_cask projection");
        assert_eq!(cask.amount, 100.0);
        assert_eq!(cask.kind, DamageKind::Magical);

        assert_eq!(ability_base_damage(AbilityId::MALEDICT, 4), 30);
        let maledict = ability_damage_projection(AbilityId::MALEDICT, 4, 5.0, obs(&wd, &target))
            .expect("maledict projection");
        assert_eq!(maledict.amount, 150.0); // 30 dps * 5s
        assert_eq!(maledict.kind, DamageKind::Magical);

        // Earthshaker: fissure & echo_slam
        let es = dummy_hero(HeroId::EARTHSHAKER, 12);
        assert_eq!(ability_base_damage(AbilityId::FISSURE, 4), 280);
        assert_eq!(
            ability_value(AbilityId::FISSURE, 4, "fissure_radius"),
            Some(Dec(225_000))
        );
        let fissure = ability_damage_projection(AbilityId::FISSURE, 4, 2.0, obs(&es, &target))
            .expect("fissure projection");
        assert_eq!(fissure.amount, 280.0);
        assert_eq!(fissure.kind, DamageKind::Magical);

        assert_eq!(ability_base_damage(AbilityId::ECHO_SLAM, 3), 180);
        assert_eq!(
            ability_value(AbilityId::ECHO_SLAM, 3, "echo_slam_damage_range"),
            Some(Dec(700_000))
        );
        let echo = ability_damage_projection(AbilityId::ECHO_SLAM, 3, 2.0, obs(&es, &target))
            .expect("echo_slam projection");
        assert_eq!(echo.amount, 180.0);
        assert_eq!(echo.kind, DamageKind::Magical);

        // Shadow Fiend & Pudge regressions preserved
        let sf = dummy_hero(HeroId::SHADOW_FIEND, 12);
        assert_eq!(ability_base_damage(AbilityId::RAZE_NEAR, 4), 280);
        assert_eq!(
            ability_value(AbilityId::RAZE_MID, 1, "range"),
            Some(Dec(450_000))
        );
        let raze = ability_damage_projection(AbilityId::RAZE_NEAR, 4, 1.0, obs(&sf, &target))
            .expect("raze projection");
        assert_eq!(raze.amount, 280.0);

        let pudge = dummy_hero(HeroId::PUDGE, 12);
        assert_eq!(ability_base_damage(AbilityId::MEAT_HOOK, 4), 360);
        let hook = ability_damage_projection(AbilityId::MEAT_HOOK, 4, 1.0, obs(&pudge, &target))
            .expect("hook projection");
        assert_eq!(hook.amount, 360.0);
        assert_eq!(hook.kind, DamageKind::Pure);
        let rot = ability_damage_projection(AbilityId::ROT, 4, 2.0, obs(&pudge, &target))
            .expect("rot projection");
        assert_eq!(rot.amount, 240.0);
        assert_eq!(rot.cadence, DamageCadence::Continuous);
    }
}
