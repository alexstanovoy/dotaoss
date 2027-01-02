//! Taking blows off the health they landed on.

use dotaoss_core::{
    AmpRule, Damage, DamageFlags, Defender, Effects, INTERCEPTORS, Interceptor, ItemDef,
    ItemPotency, ModifierKind, Odds, Outcome, Packet, Soaked, Stage, Step, bite_share,
    cooldown_after, item_def, kind_def, rules,
};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Team, UnitKind, Vec2};

use crate::game::{
    BarrierEvent, BarrierSpend, CastOrigin, Category, Entity, Fear, Health, Hit, HitEffect,
    Illusion, Inventory, MatchRng, Modifier, Modifiers, PoolId, PrdBank, PseudoRandom, Purpose,
    RiderKind, Riders, Stats, Table, Transform, World, wire_id,
};

use super::clinkz::ArmorShred;
use super::modifiers::resisted_with_amp;

/// Partisan's Brand (`item_partisans_brand`).
pub const PARTISANS_BRAND: dotaoss_proto::ItemId = dotaoss_proto::ItemId(191);

use dotaoss_core::heroes::abaddon::data::ABADDON_BORROWED_TIME_V as BORROWED_TIME_V;
use dotaoss_core::heroes::marci::data::MARCI_BODYGUARD_V;
use dotaoss_core::heroes::medusa::data::MEDUSA_MANA_SHIELD_V as MANA_SHIELD_V;
use dotaoss_core::heroes::ogre_magi::data::OGRE_MAGI_SMASH_V as SHIELD_V;
use dotaoss_core::heroes::shadow_shaman::data::SHADOW_SHAMAN_FOWL_PLAY_V as FOWL_PLAY_V;
use std::collections::VecDeque;

/// An attack whose target was dead before it reached it, with the item procs it carried: what
/// still goes off on a dead target (chain lightning) goes off where the target fell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Orphan {
    pub source: Entity,
    pub target: Entity,
    pub at: Vec2,
    pub riders: Riders,
}

/// One attack that did not land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Missed {
    /// Who swung. The handle may outlive the body.
    pub source: Option<Entity>,
    pub target: Entity,
}

/// Which of a blow's amounts a reader takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageBasis {
    /// As it was dealt, before amplification, armor and resistance.
    Raw,
    /// With its dealer's amplification.
    AfterAmp,
    /// After all the target takes off it, barriers among it: what was left for the health.
    AfterMitigation,
    /// The health it took.
    HealthLost,
}

/// One blow once it has been felt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landed {
    /// Who dealt it. The handle may outlive the body.
    pub source: Option<Entity>,
    /// The ability or item that dealt it. Absent for an attack's own blow.
    pub inflictor: Option<Inflictor>,
    pub target: Entity,
    /// The target’s health immediately before this blow.
    pub target_hp_before: Fixed,
    /// Health lost after mitigation and absorption.
    pub health_lost: Fixed,
    /// Damage paid by the target's barriers, before health removal and saves.
    pub barrier_absorbed: Damage,
    /// Ceiling of paid damage for combat events and damage-presence checks.
    pub amount: i32,
    pub kind: DamageKind,
    /// Where it happened.
    pub at: Vec2,
    /// The side that took it.
    pub side: Team,
    /// Whether it brought the target down.
    pub fatal: bool,
    /// Whether it was a swing of the source's weapon, rather than a spell,
    /// a burn or the magic riding with a swing.
    pub attack: bool,
    /// Whether a spell dealt it, see [`Hit::spell`].
    pub spell: bool,
    /// Whether it removed health rather than dealt damage, see
    /// [`Hit::removal`].
    pub removal: bool,
    /// Non-reflecting / reflected damage, see [`Hit::reflected`].
    pub reflected: bool,
    /// Whether it was an attack's critical strike, see [`Category::Critical`].
    pub critical: bool,
    pub damage_bonus: bool,
    /// True only when Chaos Knight's Chaos Strike was the winning critical strike on this blow.
    pub chaos_strike: bool,
    /// Item potency at the attack point.
    pub item_potency: ItemPotency,
    /// What the attack's item procs let loose where it landed: its own blow only.
    pub riders: Riders,
    /// Whole lifesteal basis for the legacy Spirit Link consumer.
    pub stolen: i32,
    /// Lifesteal basis after mitigation and absorption, without the illusion multiplier.
    pub stolen_damage: Damage,
    /// The blow as it was dealt, before amplification, armor and
    /// resistance: what a splash takes its share of.
    pub dealt: i32,
    pub dealt_damage: Damage,
    /// Amplified outgoing packet sampled by damage return.
    pub raw_amount: Damage,
    /// Damage remaining after armor and resistance, before barriers and incoming multipliers.
    pub resisted: Damage,
    /// What the target's defenses left for the health.
    pub mitigated: Damage,
    /// Whether Visage's Gravekeeper's Cloak reduced this blow (damage met `minimum_damage`).
    pub cloak_reduced: bool,
    pub dispersed: Damage,
    /// Attack-carried hit effect (e.g. Poison Attack orb).
    pub effect: HitEffect,
    pub vendetta: Option<crate::game::VendettaStrike>,
    pub tidebringer: bool,
    /// Already processed by [`World::steal_spell_life`] before the tick's trailing damage wave.
    pub spell_lifestolen: bool,
}

/// Ownership classification of a damage source relative to a victim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageSourceClass {
    SelfInflicted,
    Ally,
    HostileHero,
    HostilePlayerControlled,
    Roshan,
    HostileNeutral,
    HostileLaneCreep,
    HostileStructure,
    Unknown,
}

impl DamageSourceClass {
    #[must_use]
    pub const fn is_hostile(self) -> bool {
        matches!(
            self,
            Self::HostileHero
                | Self::HostilePlayerControlled
                | Self::Roshan
                | Self::HostileNeutral
                | Self::HostileLaneCreep
                | Self::HostileStructure
        )
    }

    #[must_use]
    pub const fn is_hostile_player_controlled_or_roshan(self) -> bool {
        matches!(
            self,
            Self::HostileHero | Self::HostilePlayerControlled | Self::Roshan
        )
    }
}

impl Landed {
    /// One of the blow's amounts.
    #[must_use]
    pub fn amount(&self, basis: DamageBasis) -> Damage {
        match basis {
            DamageBasis::Raw => self.dealt_damage,
            DamageBasis::AfterAmp => self.raw_amount,
            DamageBasis::AfterMitigation => self.mitigated,
            DamageBasis::HealthLost => Damage::fixed(self.health_lost),
        }
    }

    /// The report, suitable for damage-presence checks.
    #[must_use]
    pub const fn reported_damage(&self) -> i32 {
        self.amount
    }

    pub const fn is_ability_damage(self) -> bool {
        self.spell && matches!(self.inflictor, Some(Inflictor::Ability(_)))
    }

    pub fn spell_amp_eligible(self) -> bool {
        self.spell
            || (self.critical
                && self.inflictor == Some(Inflictor::Item(dotaoss_proto::ItemId::REVENANTS_BROOCH)))
    }

    pub const fn has_flag(self, flag: DamageFlags) -> bool {
        DamageFlags(self.riders.landed_flags).contains(flag)
    }
}

pub enum HitTrigger {
    Ability(super::spell_block::BlockActivation),
    AeonDisk(Entity),
    FowlPlay(Entity),
    BorrowedTime(Entity),
    BorrowedTimeHeal(Entity, Fixed),
    Carapace(crate::game::CarapaceTrigger),
    Objurgation(Entity),
    SpentBubble(Entity),
    FireShield {
        target: Entity,
        caster: Entity,
        attacker: Entity,
    },
    BarrierAbsorbed {
        target: Entity,
        effect: EffectId,
        absorbed: Damage,
        reflected: bool,
        depleted: bool,
    },
    ItemProc {
        item: dotaoss_proto::ItemId,
        carrier: Entity,
        target: Option<Entity>,
    },
    AbilityProc {
        ability: AbilityId,
        carrier: Entity,
        target: Option<Entity>,
    },
    ManaBreakEmpowered {
        attacker: Entity,
        target: Entity,
        debuff_ticks: u32,
    },
    /// An item gave a blow that landed what it waits for from the impact (`World::start_item_waits`).
    ImpactWait {
        item: dotaoss_proto::ItemId,
        carrier: Entity,
        target: Entity,
    },
    /// A carried magic block has spent itself on a blow, and waits with its other copies
    /// (`World::start_item_waits`).
    MagicBlock {
        item: dotaoss_proto::ItemId,
        carrier: Entity,
        attacker: Option<Entity>,
    },
}

/// What resolving blows reads and writes.
pub struct HitCx<'a> {
    /// The blows waiting to be felt.
    pub hits: &'a mut VecDeque<Hit>,
    /// Where a blow that was felt is left for whatever answers to it.
    pub landed: &'a mut VecDeque<Landed>,
    pub transform: &'a Table<Transform>,
    pub bodies: &'a crate::game::BodyIndex,
    pub timed_summons: &'a crate::game::TimedSummons,
    pub team: &'a Table<Team>,
    pub owner: &'a Table<dotaoss_proto::SlotId>,
    /// Armor and resistance.
    pub stats: &'a mut Table<Stats>,
    /// What the blow comes off.
    pub health: &'a mut Table<Health>,
    /// Mana pool, read and drained by Mana Break on landed attacks and Mana Shield.
    pub mana: &'a mut Table<crate::game::Mana>,
    /// Hero levels, read by level-scaled defensive innates (Mana Shield).
    pub level: &'a Table<crate::game::Level>,
    /// What is on each entity, read and added to by successful blows.
    pub modifiers: &'a mut crate::game::ModifierTable,
    pub kind: &'a Table<UnitKind>,
    /// Whether a blow never takes a structure below 1 hp.
    pub immortal_structures: bool,
    /// Whether a blow never takes a hero below 1 hp.
    pub immortal_heroes: bool,
    /// Hidden streams, for a target's first evasion roll.
    pub rng: &'a MatchRng,
    /// Per-entity pseudo-random sequences (evasion, block, procs).
    pub prd: &'a mut Table<PrdBank>,
    /// Where an attack whose target was dead already leaves the procs it carried.
    pub orphans: &'a mut Vec<Orphan>,
    /// Where an attack that was evaded is left for whatever answers to it.
    pub missed: &'a mut VecDeque<Missed>,
    /// The tick the blows are felt on.
    pub tick: u32,
    pub broodmother: &'a crate::game::BroodmotherState,
    pub abilities: &'a mut Table<crate::game::AbilityBook>,
    pub triggers: &'a mut Vec<HitTrigger>,
    pub fling_holds: &'a [crate::game::FlingHold],
    pub nyx: &'a mut crate::game::NyxAssassinState,
    pub od_scepter_cds: &'a mut Vec<(Entity, u32)>,
    pub seats: &'a [crate::game::Seat],
    /// The waits a body without a seat owes on kinds of items.
    pub body_item_clocks: &'a crate::engine::SparseTable<crate::game::ItemClocks>,
    /// Which bodies are a seat's second heroes, for the consumed upgrades they carry.
    pub hero_body_role: &'a crate::engine::SparseTable<crate::game::HeroBodyRole>,
    pub free_spells: bool,
    /// What is carried: a magic block's charges and cooldown are spent by the blows it blocks.
    pub inventory: &'a mut Table<Inventory>,
    /// Which units are illusions: an illusion's items block nothing.
    pub illusion: &'a Table<Illusion>,
    /// Active Requiem of Souls lines: returning Scepter lines accumulate heal for arrival.
    pub requiem_line: &'a mut crate::engine::SparseTable<crate::game::RequiemLine>,
    /// Neutral artifact runtime defenses (Prophet's Pendulum delay).
    pub neutral_items_rt: &'a mut super::item_runtime::neutral::NeutralItemsState,
    /// Barrier pool drain ledger populated by [`ModifierTable::spend_barriers`].
    pub drained_pools: &'a mut Vec<(PoolId, Fixed)>,
    /// Active Treant Protector Living Armor decaying damage blocks.
    pub living_armor_blocks: &'a mut Vec<super::treant::LivingArmorBlock>,
    /// Whether every cooldown comes to nothing (`-wtf`).
    pub wtf: bool,
}

fn entity_has_scepter(
    inventory: &Table<Inventory>,
    owner: &Table<dotaoss_proto::SlotId>,
    seats: &[crate::game::Seat],
    hero_body_role: &crate::engine::SparseTable<crate::game::HeroBodyRole>,
    entity: Entity,
) -> bool {
    let holder = owner.get(entity).copied();
    inventory.get(entity).is_some_and(|bag| {
        bag.slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .any(|stack| {
                stack.mute == 0
                    && stack.id == dotaoss_core::SCEPTER_ITEM
                    && !super::gear::item_muted_for_foreign_owner(holder, stack)
            })
    }) || crate::game::body_upgrade_seat(seats, hero_body_role.get(entity), entity)
        .is_some_and(|seat| seat.upgrades.scepter_blessing)
}

struct ObjurgationHit<'a> {
    level: u8,
    tick: u32,
    cooldowns: &'a mut Vec<(Entity, u32)>,
    has_scepter: bool,
    modifiers: &'a mut crate::game::ModifierTable,
}

impl World {
    /// Classifies `source` relative to `target` for damage-triggered combat rules.
    #[must_use]
    pub fn classify_damage_source(
        &self,
        source: Option<Entity>,
        target: Entity,
    ) -> DamageSourceClass {
        let Some(src) = source else {
            return DamageSourceClass::Unknown;
        };
        if src == target {
            return DamageSourceClass::SelfInflicted;
        }
        let (team, kind, owner) = self.entities.death_attribution(src).map_or_else(
            || {
                (
                    self.team.get(src).copied(),
                    self.kind.get(src).copied(),
                    self.owner.get(src).copied(),
                )
            },
            |source| (source.team, source.kind, source.owner),
        );
        let (Some(src_team), Some(src_kind)) = (team, kind) else {
            return DamageSourceClass::Unknown;
        };
        if self.team.get(target) == Some(&src_team) {
            return DamageSourceClass::Ally;
        }
        if src_kind == UnitKind::Roshan {
            return DamageSourceClass::Roshan;
        }
        if src_kind == UnitKind::Hero || self.is_spirit_bear(src) {
            return DamageSourceClass::HostileHero;
        }
        if owner.is_some() {
            return DamageSourceClass::HostilePlayerControlled;
        }
        let def = kind_def(src_kind);
        if def.structure {
            DamageSourceClass::HostileStructure
        } else if def.lane_creep {
            DamageSourceClass::HostileLaneCreep
        } else if def.creep {
            DamageSourceClass::HostileNeutral
        } else {
            DamageSourceClass::Unknown
        }
    }

    /// Whether `landed` breaks Blink Dagger and breakable consumables (Bottle, Clarity, Salve,
    /// Urn). Unlike [`Self::is_positive_hostile_harm`], reflected damage (`REFLECTION`, e.g.
    /// Blade Mail or Fatal Bonds) still breaks Blink/consumables while `HPLOSS` never does.
    #[must_use]
    pub fn breaks_blink_and_consumables(&self, landed: &Landed) -> bool {
        landed.health_lost > Fixed::ZERO
            && !landed.removal
            && !landed.has_flag(DamageFlags::NO_CANCEL)
            && self
                .classify_damage_source(landed.source, landed.target)
                .is_hostile_player_controlled_or_roshan()
    }

    /// Whether `landed` is positive, non-removal, non-reflected damage from a hostile
    /// player-controlled unit or Roshan.
    #[must_use]
    pub fn is_positive_hostile_harm(&self, landed: &Landed) -> bool {
        !landed.reflected && self.breaks_blink_and_consumables(landed)
    }

    /// Attaches the barrier and starts its cooldown before the next queued hit.
    fn trigger_objurgation_scepter_on_hit(
        unit: Entity,
        stats: &Stats,
        hp_after: Fixed,
        hit: ObjurgationHit<'_>,
    ) -> bool {
        if hit.level == 0
            || hit
                .cooldowns
                .iter()
                .any(|&(on, ready)| on == unit && ready > hit.tick)
        {
            return false;
        }
        let data =
            &dotaoss_core::heroes::obsidian_destroyer::data::OBSIDIAN_DESTROYER_OBJURGATION_V;
        let rank = usize::from(hit.level - 1);
        let value = |held: &dotaoss_core::Lv| {
            held.value
                .talented_at_rank(rank, |bonus| bonus == "special_bonus_scepter")
        };
        let threshold = value(&data.automatic_trigger_threshold).trunc();
        if i64::from(hp_after.raw) * 100 >= i64::from(stats.max_hp.raw) * i64::from(threshold) {
            return false;
        }
        if !hit.has_scepter {
            return false;
        }
        let amount = value(&data.barrier_flat).trunc()
            + stats.max_mana.to_int() * value(&data.mana_to_barrier).trunc() / 100;
        hit.modifiers.put_raw(
            unit,
            Modifier::new(
                ModifierKind::Barrier {
                    effect: EffectId::OBJURGATION_BARRIER,
                    dispel: dotaoss_core::Dispel::No,
                    kind: dotaoss_core::BarrierKind::All,
                    remaining: amount,
                },
                Some(unit),
                Some(Inflictor::Ability(AbilityId::OBJURGATION)),
                Some(value(&data.barrier_duration).secs().ticks()),
            ),
        );
        let cd_ticks = value(&data.automatic_trigger_cd).secs().ticks().max(1);
        hit.cooldowns.retain(|&(on, _)| on != unit);
        if hit.cooldowns.len() >= super::obsidian_destroyer::MAX_OD_SCEPTER_CDS {
            hit.cooldowns.remove(0);
        }
        hit.cooldowns
            .push((unit, hit.tick.saturating_add(cd_ticks)));
        true
    }
}

fn curse_caster(modifiers: &crate::game::ModifierTable, primary: Entity) -> Option<Entity> {
    modifiers.get(primary)?.active().find_map(|held| {
        if held.kind.effect_id() == EffectId::WINTERS_CURSE_AURA {
            held.source
        } else {
            None
        }
    })
}

struct HealthLoss {
    lost: Fixed,
    stolen: Damage,
    /// What the blow attempted before the target's defenses: what a redirection takes.
    attempted: Damage,
    /// What the blow takes once mitigated: what a False Promise defers.
    raw: Damage,
}

struct ResolvedLoss {
    loss: HealthLoss,
    attempted: Damage,
    resisted: Damage,
    dispersed: Damage,
    barrier_absorbed: Damage,
    cloak_reduced: bool,
}

/// A settled blow on its way to the health, as its interceptors find it.
struct Due<'a> {
    blow: Hit,
    stat: &'a Stats,
    /// The target's health before it.
    hp: Fixed,
    loss: &'a HealthLoss,
    spared: bool,
    enemy_player: bool,
    passives_broken: bool,
}

/// What a blow takes off the health, as each interceptor leaves it.
struct Payment {
    lost: Fixed,
    /// What lifesteal takes its share of.
    stolen: Damage,
    /// Whether the blow may still finish off a target it leaves below a threshold.
    executes: bool,
    /// Whether the blow has gone elsewhere: nothing of it is left to pay.
    redirected: bool,
}

impl Payment {
    /// A blow that takes nothing off the health.
    const NOTHING: Self = Self {
        lost: Fixed::ZERO,
        stolen: Damage::ZERO,
        executes: false,
        redirected: false,
    };
    const REDIRECTED: Self = Self {
        redirected: true,
        ..Self::NOTHING
    };
}

/// Nothing steps in for health that is removed rather than damaged, but Aeon Disk for what a False
/// Promise settles (Dota 7.42a, build 7029: the 1500 it kept from a full 3570 take 1071 as it ends,
/// down to the 70 % Aeon Disk goes off at).
fn steps_in(interceptor: Interceptor, blow: Hit) -> bool {
    let settles = blow.effect == HitEffect::PromiseSettlement;
    !blow.removal || (settles && interceptor == Interceptor::AeonDisk)
}

struct HitReductions {
    bulwark: u8,
    retribution: i32,
    physical_taken_pct: i32,
    bristleback: u8,
    /// In thousandths.
    ink_trail: i32,
}

struct MitigatedHit {
    outcome: Outcome,
    non_illusion: Damage,
    dispersed: Damage,
    cloak_reduced: bool,
}

impl Landed {
    fn from_hit(
        blow: Hit,
        hp: Fixed,
        at: Vec2,
        side: Team,
        (dealt, raw_amount, resisted, mitigated): (Damage, Damage, Damage, Damage),
        (dispersed, cloak_reduced): (Damage, bool),
        tidebringer: bool,
    ) -> Self {
        let mut riders = blow.riders;
        riders.landed_flags |= blow.flags().bits();
        Self {
            source: blow.source,
            inflictor: blow.inflictor(),
            target: blow.target,
            target_hp_before: hp,
            health_lost: Fixed::ZERO,
            barrier_absorbed: Damage::ZERO,
            amount: 0,
            kind: blow.kind,
            at,
            side,
            fatal: false,
            attack: blow.attack,
            spell: blow.spell,
            removal: blow.removal,
            reflected: blow.reflected,
            critical: blow.category == Category::Critical,
            damage_bonus: blow.category == Category::DamageBonus,
            chaos_strike: blow.chaos_strike,
            item_potency: blow.laid.potency,
            riders,
            stolen: 0,
            stolen_damage: Damage::ZERO,
            dealt: dealt.floor(),
            dealt_damage: dealt,
            raw_amount,
            resisted,
            mitigated,
            cloak_reduced,
            dispersed,
            effect: blow.effect,
            vendetta: blow.vendetta,
            tidebringer,
            spell_lifestolen: false,
        }
    }
}

impl World {
    /// Spends an ability's health cost (`AbilityHealthCost`): the health is gone without a blow,
    /// so there is no damage event and nothing that answers to damage answers to it (Dota 7.42a,
    /// build 6997: Demonic Conversion takes Enigma from 620 to 546 with no damage taken). A cost
    /// never kills.
    pub fn spend_health(&mut self, unit: Entity, amount: impl Into<Damage>) {
        let whole = Fixed::from_int(amount.into().ceil());
        let Some(pool) = self.health.get_mut(unit).filter(|_| whole > Fixed::ZERO) else {
            return;
        };
        let spendable = (pool.hp - Fixed::ONE).max(Fixed::ZERO);
        pool.hp -= whole.min(spendable);
        self.refresh_shallow_grave_amp(unit);
    }

    pub fn pay_hp_cost(
        &mut self,
        unit: Entity,
        inflictor: Inflictor,
        amount: Fixed,
        hp_removal: bool,
    ) {
        if amount > Fixed::ZERO {
            self.resolve_single_hit_now(
                Hit::health_cost(
                    Some(unit),
                    dotaoss_core::Credit::from_inflictor(inflictor),
                    unit,
                    amount,
                    DamageKind::Pure,
                )
                .with_removal(hp_removal),
            );
        }
    }

    pub fn pay_current_hp_pct(
        &mut self,
        unit: Entity,
        inflictor: Inflictor,
        (numerator, denominator): (i32, i32),
        hp_removal: bool,
    ) {
        if let Some(pool) = self.health.get(unit) {
            let cost = Damage::fixed(pool.hp)
                .ratio(numerator.into(), denominator.into())
                .health();
            self.pay_hp_cost(unit, inflictor, cost, hp_removal);
        }
    }

    /// Resolves a single `Hit` synchronously without draining the rest of `self.hits`.
    ///
    /// Leaves the resulting `Landed` entry in `self.landed` so the tick's `step_damage` phase
    /// still emits `EventKind::Damaged`, runs death/burial, and settles reactions cleanly.
    pub fn resolve_single_hit_now(&mut self, mut hit: Hit) {
        if hit.origin == CastOrigin::Primary {
            hit.origin = self.running_cast_origin(hit.source);
        }
        let landed_before = self.landed.len();
        let waiting = std::mem::replace(&mut self.hits, VecDeque::from([hit]));
        self.prepare_hits();
        let mut one = std::mem::replace(&mut self.hits, waiting);
        let (orphans, triggers) = self.settle_hit_queue(&mut one);
        let grave_targets: Vec<Entity> = self
            .landed
            .iter()
            .skip(landed_before)
            .filter(|blow| blow.amount > 0)
            .map(|blow| blow.target)
            .collect();
        for target in grave_targets {
            self.refresh_shallow_grave_amp(target);
        }
        self.apply_hit_triggers(triggers);
        self.let_loose_orphans(orphans);
    }

    /// Takes every blow of `hits` off the health it lands on, and those they lay behind them.
    ///
    /// A blow at something already down, or at something damage passes by, is given up unfelt.
    /// Every blow leaves the queue either way: none survives the tick that resolves it.
    ///
    /// Each blow takes the amplification its dealer has as it is felt (see [`AmpRule`]), one that
    /// another blow of the queue has laid too.
    pub fn settle_hit_queue(&mut self, hits: &mut VecDeque<Hit>) -> (Vec<Orphan>, Vec<HitTrigger>) {
        let mut orphans = Vec::new();
        let mut triggers = Vec::new();
        let mut drained_pools = Vec::new();
        if hits.is_empty() {
            return (orphans, triggers);
        }
        let rabblerousers = self.rabblerousers();
        let mut confirmed_attack = false;
        while let Some(mut blow) = hits.pop_front() {
            if !self.read_items_at_impact(&mut blow) {
                continue;
            }
            self.sync_safety_bubble_pool(blow.target);
            let dealer = self.dealer_of(&blow, &rabblerousers);
            let projected_kind = self
                .kind
                .get(blow.target)
                .copied()
                .map(|kind| self.project_unit_kind(blow.target, kind));
            let answered = triggers.len();
            self.hit_cx(hits, &mut orphans, &mut triggers, &mut drained_pools)
                .settle_hit(blow, dealer, projected_kind, &mut confirmed_attack);
            if !drained_pools.is_empty() {
                self.apply_pool_drains(&drained_pools, true);
                drained_pools.clear();
            }
            // One it broke meets the blow again without the armor and resistance of its passives.
            if confirmed_attack && blow.riders.backstab_break.is_some() {
                self.ensure_stats(blow.target);
            }
            self.start_item_waits(&triggers[answered..]);
        }
        (orphans, triggers)
    }

    /// Dispatches drained [`BarrierPool`](crate::game::BarrierPool) amounts to consumers
    /// (Bex Howling Mass Shard accumulation and Safety Bubble hit-timer resets).
    fn apply_pool_drains(&mut self, drained: &[(PoolId, Fixed)], from_hit: bool) {
        if !self.bex.is_idle() {
            super::bex::HowlingMassState::record_drained(&mut self.bex.howling_masses, drained);
        }
        if from_hit && !self.neutral_items_rt.is_idle() {
            self.reset_safety_bubble_timers(drained);
        }
    }

    /// Has the items a blow set off wait before the next blow meets them: what an attack took from
    /// one at its impact, and every copy of a magic block that answered. Dota 7.42a (build 7029): of
    /// two Infused Raindrops one blocks one blow of a tick, and for 7 s neither the other nor one
    /// bought meanwhile blocks any.
    fn start_item_waits(&mut self, answers: &[HitTrigger]) {
        for answer in answers {
            match *answer {
                HitTrigger::MagicBlock { item, carrier, .. } => {
                    let cooldown = self.item_cooldown(carrier, item);
                    self.start_item_cooldown(carrier, item, cooldown);
                }
                HitTrigger::ImpactWait {
                    item,
                    carrier,
                    target,
                } => self.wait_from_impact(carrier, target, item),
                _ => {}
            }
        }
    }

    /// What one blow reads and writes.
    fn hit_cx<'a>(
        &'a mut self,
        hits: &'a mut VecDeque<Hit>,
        orphans: &'a mut Vec<Orphan>,
        triggers: &'a mut Vec<HitTrigger>,
        drained_pools: &'a mut Vec<(PoolId, Fixed)>,
    ) -> HitCx<'a> {
        HitCx {
            timed_summons: &self.timed_summons,
            broodmother: &self.broodmother,
            abilities: &mut self.abilities,
            triggers,
            fling_holds: &self.meepo.holds,
            nyx: &mut self.nyx,
            od_scepter_cds: &mut self.obsidian_destroyer.scepter_cd,
            seats: &self.seats,
            body_item_clocks: &self.body_item_clocks,
            hero_body_role: &self.hero_body_role,
            free_spells: self.wtf,
            hits,
            landed: &mut self.landed,
            transform: &self.transform,
            team: &self.team,
            owner: &self.owner,
            stats: &mut self.stats,
            health: &mut self.health,
            mana: &mut self.mana,
            level: &self.level,
            modifiers: &mut self.modifiers,
            kind: &self.kind,
            bodies: &self.bodies,
            immortal_structures: self.immortal_structures,
            immortal_heroes: self.immortal_heroes,
            rng: &self.rng,
            prd: &mut self.prd,
            orphans,
            missed: &mut self.missed,
            tick: self.tick,
            inventory: &mut self.inventory,
            illusion: &self.illusion,
            requiem_line: &mut self.requiem_line,
            neutral_items_rt: &mut self.neutral_items_rt,
            drained_pools,
            living_armor_blocks: &mut self.treant.living_armor_blocks,
            wtf: self.wtf,
        }
    }

    /// What the dealer's own state makes of a blow as it is felt.
    fn dealer_of(&self, blow: &Hit, rabblerousers: &[super::enchantress::RabbleRouser]) -> Dealer {
        Dealer {
            prickly_milli: self.prickly_on(blow),
            amp_bp: self.amplification(blow, rabblerousers),
        }
    }

    /// What Prickly adds to a blow of Bristleback's at an enemy, whatever it is but a removal of
    /// health.
    fn prickly_on(&self, blow: &Hit) -> i32 {
        let hostile = |source: Entity| {
            source != blow.target
                && self
                    .team
                    .get(source)
                    .is_some_and(|side| self.team.get(blow.target) != Some(side))
        };
        blow.source
            .filter(|&source| !blow.removal && hostile(source))
            .map_or(0, |source| self.prickly_amp_milli(source, blow.target))
    }

    /// The amplification a blow lands with, in basis points: what its dealer has now, unless the
    /// blow carries its own (see [`AmpRule`]), and what raises it besides.
    fn amplification(&self, blow: &Hit, rabblerousers: &[super::enchantress::RabbleRouser]) -> i32 {
        let bp = match blow.amp {
            AmpRule::Attack(bp) => bp,
            AmpRule::MagicalAttack(share) => blow
                .source
                .and_then(|source| self.stats.get(source))
                .map_or(share, |stats| stats.with_spell_amp(share)),
            AmpRule::Live if blow.is_unamplified() => rules::NOMINAL_BP,
            AmpRule::Live => {
                let dealer = blow.source.and_then(|source| self.stats.get(source));
                blow.origin
                    .amplification(dealer.map_or(rules::NOMINAL_BP, |stats| {
                        if blow.spell {
                            stats.spell_damage_amp_bp(blow.kind)
                        } else {
                            stats.attack_rider_amp_bp(blow.kind)
                        }
                    }))
            }
        };
        let Some(source) = blow.source else {
            return bp;
        };
        let bp = bp
            .saturating_add(self.spell_amp_bonus_bp(blow))
            .saturating_add(super::enchantress::rabblerouser_damage_amp(
                rabblerousers,
                source,
                (blow.target, self.is_hero(blow.target)),
                &self.kind,
                &self.team,
                &self.owner,
            ));
        self.raised_by_soulbind(blow, bp)
    }

    /// What raises a spell's blow besides the stats of its dealer, in basis points: Partisan's
    /// Brand against this target, and what adds to this one ability of the dealer's.
    fn spell_amp_bonus_bp(&self, blow: &Hit) -> i32 {
        if !blow.takes_spell_amp() {
            return 0;
        }
        self.partisans_brand_amp_bp(blow.source, blow.target)
            .saturating_add(self.inflictor_spell_amp_bp(blow.source, blow.inflictor()))
    }

    /// What the cast being dispatched binds into the blows and effects `source` leaves.
    pub fn running_cast_origin(&self, source: Option<Entity>) -> CastOrigin {
        let echo = self.cast_origin_for(source, None);
        if echo == CastOrigin::Primary {
            self.grimstroke.soulbound_origin(source)
        } else {
            echo
        }
    }

    /// Binds `origin`, that of the cast that left an effect, into the blows of `source`'s the
    /// effect has queued since `first`.
    pub fn bind_origin(&mut self, first: usize, source: Option<Entity>, origin: CastOrigin) {
        if origin == CastOrigin::Primary {
            return;
        }
        for blow in self.hits.iter_mut().skip(first) {
            if blow.source == source && blow.origin == CastOrigin::Primary {
                blow.origin = origin;
            }
        }
    }

    /// Binds the running cast into the blows queued since `first`, as it ends.
    pub fn bind_cast_into_hits(&mut self, first: usize) {
        for at in first..self.hits.len() {
            if self.hits[at].origin == CastOrigin::Primary {
                self.hits[at].origin = self.running_cast_origin(self.hits[at].source);
            }
        }
    }

    /// Partisan's Brand: spell damage its carrier deals to a player-controlled target (a hero,
    /// or a unit a player summoned or converted) is raised by `bonus_damage_pct`, with Artifact
    /// Potency [LOC `DOTA_Tooltip_Ability_item_partisans_brand_Description`, `_Note0`]. Attacks,
    /// and spells on Roshan, lane and neutral creeps, are not.
    fn partisans_brand_amp_bp(&self, source: Option<Entity>, target: Entity) -> i32 {
        let Some(source) = source else {
            return 0;
        };
        if self.owner.get(target).is_none() || self.wears_illusion(source) {
            return 0;
        }
        let Some(def) = self
            .inventory
            .get(source)
            .and_then(|bag| bag.neutral.as_ref())
            .filter(|slot| slot.artifact.id == PARTISANS_BRAND && slot.artifact.mute == 0)
            .and_then(|_| item_def(PARTISANS_BRAND))
        else {
            return 0;
        };
        def.curio_value_bp("bonus_damage_pct", self.neutral_potency_mult(source))
    }
}

impl HitCx<'_> {
    fn settle_hit(
        &mut self,
        mut blow: Hit,
        dealer: Dealer,
        projected_kind: Option<UnitKind>,
        confirmed_attack: &mut bool,
    ) {
        let confirmed = blow.attack && std::mem::take(confirmed_attack);
        let Some(stat) = self.stats.get(blow.target).copied() else {
            return;
        };
        let at = self
            .transform
            .get(blow.target)
            .map_or(Vec2::ZERO, |t| t.pos);
        let side = self.team.get(blow.target).copied().unwrap_or(Team::Neutral);
        if blow.flags().contains(DamageFlags::HEALTH_COST) {
            self.settle_health_cost(blow, &stat, at, side);
            return;
        }
        if !self.can_hit(blow, &stat) {
            let ethereal_physical = stat.ethereal && blow.kind == DamageKind::Physical;
            let immunity_blocked_pure = stat.spell_immune
                && blow.spell
                && blow.kind == DamageKind::Pure
                && !blow.pierces_immunity;
            if (ethereal_physical || immunity_blocked_pure)
                && !blow.reflected
                && !blow.removal
                && stat.damage_return_pct > 0
                && self.can_hit_inner(blow, &stat, true)
            {
                self.reflect_blocked_damage(blow, dealer, &stat);
            }
            return;
        }
        if self.target_avoids(blow) {
            return;
        }
        if stat.hit_count.is_some() && blow.striker.is_none() {
            return;
        }
        if self.attack_misses(blow, &stat, confirmed) {
            return;
        }
        if !confirmed && self.precede_with_desolate(blow, side, at) {
            *confirmed_attack = true;
            return;
        }
        if self.precede_with_break(blow, &stat) {
            *confirmed_attack = true;
            return;
        }
        let (mut stat, attacker_amp, tidebringer) =
            self.prepare_strike(&mut blow, stat, side, projected_kind);
        let foe = blow.source.and_then(|by| self.team.get(by)) != Some(&side);
        let target_kind = self.kind.get(blow.target).copied();
        self.apply_meld(blow, dealer, &mut stat, foe, target_kind, attacker_amp);
        self.shred_with_lil_shredder(blow, &mut stat, attacker_amp);
        self.apply_shadow_demon_menace(blow, &mut stat, foe, target_kind, attacker_amp);
        self.queue_attack_riders(blow, &stat, foe, target_kind);
        let Some(landed) = self.damage_health(blow, dealer, &stat, at, side, tidebringer) else {
            return;
        };
        self.finish_hit(blow, &stat, landed, projected_kind);
    }

    fn settle_health_cost(&mut self, blow: Hit, stat: &Stats, at: Vec2, side: Team) {
        let Some(hp) = self.health.get(blow.target).map(|pool| pool.hp) else {
            return;
        };
        let cost = stacked_damage(blow, None);
        let defender = Defender {
            armor: stat.armor_for_damage(),
            armor_subunits: Stats::ARMOR_SUBUNITS,
            magic_resist: stat.magic_resist,
        };
        let due = Packet::new(cost, blow.kind)
            .mitigate(defender, &Effects::new(), Soaked::nothing_of)
            .mitigated;
        // Dota 7.42a (build 7029): the Pendulum delays its share of every cost, a removal of health
        // too: Soul Ring's 170 takes 119 at once.
        let taken = self.delay_with_pendulum(blow, due, true);
        let loss = landed_health_loss(hp, (cost, taken), Damage::ZERO, true);
        if loss.lost > Fixed::ZERO {
            let amounts = (cost, cost, due, taken);
            let mut landed =
                Landed::from_hit(blow, hp, at, side, amounts, (Damage::ZERO, false), false);
            self.pay_health(&mut landed, loss.lost, Damage::ZERO);
            self.queue_ice_blast_shatter(landed, stat);
            self.landed.push_back(landed);
        }
    }

    fn damage_health(
        &mut self,
        blow: Hit,
        dealer: Dealer,
        stat: &Stats,
        at: Vec2,
        side: Team,
        tidebringer: bool,
    ) -> Option<Landed> {
        let blocked_off = self.attack_block(blow, stat);
        let on_it = self.modifiers.get(blow.target);
        let stacked = stacked_damage(blow, on_it);
        if !blow.removal && damage_immune(on_it) {
            if blow.effect.holds() {
                apply_hit_effect(blow, self.stats, self.modifiers);
            }
            return None;
        }
        let hp = self.health.get(blow.target)?.hp;
        let spared = self.hit_spares(blow);
        let enemy_player = self.hostile_player_source(blow, side);
        let resolved =
            self.resolve_health_loss(blow, dealer, stat, hp, (enemy_player, blocked_off, spared))?;
        let mut landed = Landed::from_hit(
            blow,
            hp,
            at,
            side,
            (
                stacked,
                resolved.attempted,
                resolved.resisted,
                resolved.loss.raw,
            ),
            (resolved.dispersed, resolved.cloak_reduced),
            tidebringer,
        );
        if blow.attack && self.has_enchant_totem(blow.source) {
            landed.riders.landed_flags |= DamageFlags::ENCHANT_TOTEM.bits();
        }
        landed.barrier_absorbed = resolved.barrier_absorbed;
        self.apply_health_loss(
            blow,
            &mut landed,
            stat,
            resolved.loss,
            spared,
            enemy_player.is_some(),
        );
        Some(landed)
    }

    fn hostile_player_source(&self, blow: Hit, side: Team) -> Option<Entity> {
        blow.source.filter(|&source| {
            self.enemy_source(source, blow.target, side)
                && (self.owner.contains(source)
                    || self.kind.get(source) == Some(&UnitKind::Hero)
                    || self.illusion.contains(source))
        })
    }

    fn has_enchant_totem(&self, source: Option<Entity>) -> bool {
        source
            .and_then(|source| self.modifiers.get(source))
            .is_some_and(|mods| {
                mods.active()
                    .any(|held| matches!(held.kind, ModifierKind::EnchantTotem { .. }))
            })
    }

    fn resolve_health_loss(
        &mut self,
        blow: Hit,
        dealer: Dealer,
        stat: &Stats,
        hp: Fixed,
        (enemy_player, blocked_off, spared): (Option<Entity>, i32, bool),
    ) -> Option<ResolvedLoss> {
        if let Some(count) = stat.hit_count {
            let attempted = dealer.attempt(blow, self.modifiers.get(blow.target));
            let loss = self.hit_count_loss(blow, count, stat.max_hp, hp, spared);
            return Some(ResolvedLoss {
                loss,
                attempted,
                resisted: attempted,
                dispersed: Damage::ZERO,
                barrier_absorbed: Damage::ZERO,
                cloak_reduced: false,
            });
        }
        let borrowed_pre = self.borrowed_time_active(blow.target);
        let result =
            self.health_damage(blow, dealer, stat, enemy_player, borrowed_pre, blocked_off)?;
        let outcome = result.outcome;
        let taken = self.soak_special_defenses(blow, outcome.mitigated, borrowed_pre, spared);
        let stolen = result
            .non_illusion
            .remaining_share(taken, outcome.mitigated);
        Some(ResolvedLoss {
            loss: landed_health_loss(hp, (outcome.attempted, taken), stolen, spared),
            attempted: outcome.attempted,
            resisted: outcome.resisted,
            dispersed: result.dispersed,
            barrier_absorbed: outcome.absorbed,
            cloak_reduced: result.cloak_reduced,
        })
    }

    fn can_hit(&mut self, blow: Hit, stat: &Stats) -> bool {
        self.can_hit_inner(blow, stat, false)
    }

    fn can_hit_inner(&mut self, blow: Hit, stat: &Stats, ignore_reflectable_blocks: bool) -> bool {
        let Self {
            health,
            modifiers,
            orphans,
            transform,
            ..
        } = self;
        let standing = health
            .get(blow.target)
            .is_some_and(|health| health.hp > Fixed::ZERO);
        let on_it = modifiers.get(blow.target);
        let hp_loss = blow.flags().contains(DamageFlags::HPLOSS);
        let shielded = on_it.is_some_and(|on_it| {
            on_it.active().any(|held| {
                held.kind == ModifierKind::Shielded
                    || matches!(
                        held.kind,
                        ModifierKind::StatMod { flags, .. }
                            if flags.has(dotaoss_core::ModFlags::INVULNERABLE)
                    )
            })
        });
        // Aeon Disk Combo Breaker blocks regular damage, NEVER HP Removal (`DOTA_DAMAGE_FLAG_HPLOSS`).
        let combo_blocked = Self::blocked_by_combo_breaker(modifiers, blow, hp_loss);
        if !standing
            && blow.riders != Riders::NONE
            && let Some(source) = blow.source
        {
            orphans.push(Orphan {
                source,
                target: blow.target,
                at: transform.get(blow.target).map_or(Vec2::ZERO, |t| t.pos),
                riders: blow.riders,
            });
        }
        let hits_astral = blow.inflictor() == Some(Inflictor::Ability(AbilityId::SANITY_ECLIPSE))
            && on_it.is_some_and(|mods| {
                mods.active()
                    .any(|h| h.kind.effect_id() == EffectId::ASTRAL_IMPRISONMENT_PRISON)
            });
        let bypasses_banish =
            hits_astral || (stat.disrupted && blow.flags().contains(DamageFlags::HITS_DISRUPTED));
        if stat.take_no_damage && !blow.removal {
            return false;
        }
        if blow.effect == HitEffect::PromiseSettlement {
            return standing;
        }
        standing
            && (!(stat.out_of_world || stat.invulnerable) || bypasses_banish)
            && !shielded
            && !combo_blocked
            && !(blow.reflected
                && blow.effect != HitEffect::FlingShare
                && !blow.pierces_immunity
                && stat.spell_immune)
            && !self.damage_passes_by(blow, stat, ignore_reflectable_blocks)
    }

    fn blocked_by_combo_breaker(
        modifiers: &crate::game::ModifierTable,
        blow: Hit,
        hp_loss: bool,
    ) -> bool {
        if hp_loss {
            return false;
        }
        let has_cb = |unit| {
            modifiers.get(unit).is_some_and(|m| {
                m.active()
                    .any(|held| held.kind == ModifierKind::ComboBreaker)
            })
        };
        has_cb(blow.target)
            || (blow.effect != HitEffect::PendulumRepayment && blow.source.is_some_and(has_cb))
    }

    fn reflect_blocked_damage(&mut self, blow: Hit, dealer: Dealer, stat: &Stats) {
        let victim = blow.target;
        let Some(attacker) = blow.source else {
            return;
        };
        if attacker == victim
            || self.illusion.contains(victim)
            || self
                .kind
                .get(attacker)
                .is_some_and(|&k| dotaoss_core::kind_def(k).structure)
            || !self
                .team
                .get(victim)
                .zip(self.team.get(attacker))
                .is_some_and(|(a, b)| a != b)
            || self.stats.get(attacker).is_some_and(|s| s.spell_immune)
        {
            return;
        }
        let outgoing = dealer.attempt(blow, self.modifiers.get(victim));
        if outgoing == Damage::ZERO {
            return;
        }
        let amount = outgoing.percent(stat.damage_return_pct);
        if amount == Damage::ZERO {
            return;
        }
        let inflictor = self.modifiers.get(victim).and_then(|on_it| {
            on_it.active().find_map(|h| match h.kind {
                ModifierKind::ItemBuff { item, .. }
                    if self.modifiers.stat_buff(h).is_some_and(|(b, l)| {
                        b.get(dotaoss_core::Stat::DamageReturnPct, l) > 0
                    }) =>
                {
                    Some(Inflictor::Item(item))
                }
                _ => None,
            })
        });
        self.hits.push_back(Hit::returned(
            victim,
            attacker,
            amount,
            blow.kind,
            dotaoss_core::Credit::from_option(inflictor, dotaoss_core::Credit::Body),
        ));
    }

    fn damage_passes_by(
        &mut self,
        blow: Hit,
        stat: &Stats,
        ignore_reflectable_blocks: bool,
    ) -> bool {
        let Self {
            modifiers,
            owner,
            team,
            ..
        } = self;
        let on_it = modifiers.get(blow.target);
        // Physical damage passes an ethereal unit by (Dota's Ghost Form: "immune to physical
        // damage"). Non-piercing Pure spell damage is blocked by Debuff Immunity (7.33+);
        // Magical spell damage passes through reduced by BKB's multiplicative +60% MR.
        let pierces = if blow.pierces_immunity {
            dotaoss_core::Pierces::Yes
        } else {
            dotaoss_core::Pierces::No
        };
        let blocked_pure_spell = !ignore_reflectable_blocks
            && blow.spell
            && !blow.removal
            && !dotaoss_core::spell_damage_reaches(pierces, None, stat.spell_immune, blow.kind);
        let cold_embrace_phys = blow.kind == DamageKind::Physical
            && !blow.removal
            && on_it.is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == dotaoss_proto::EffectId::COLD_EMBRACE)
            });
        let winters_curse_immune = !blow.removal
            && blow.source.is_some_and(|source| {
                team.get(source)
                    .zip(team.get(blow.target))
                    .is_some_and(|(from, to)| from != to)
                    && on_it.is_some_and(|mods| {
                        mods.active().any(|held| {
                            let caster = match held.kind.effect_id() {
                                EffectId::WINTERS_CURSE_AURA => held.source,
                                EffectId::WINTERS_CURSE_TAUNT if !stat.spell_immune => held
                                    .source
                                    .and_then(|primary| curse_caster(modifiers, primary)),
                                _ => None,
                            };
                            caster.is_some_and(|caster| {
                                source != caster
                                    && !owner
                                        .get(caster)
                                        .is_some_and(|slot| owner.get(source) == Some(slot))
                            })
                        })
                    })
            });
        let physical_immune = on_it.is_some_and(|on_it| {
            on_it.active().any(|held| {
                matches!(
                    held.kind,
                    ModifierKind::StatMod { flags, .. } if flags.has(dotaoss_core::ModFlags::PHYSICAL_IMMUNE)
                )
            })
        });
        (((!ignore_reflectable_blocks && stat.ethereal) || physical_immune)
            && blow.kind == DamageKind::Physical)
            || cold_embrace_phys
            || winters_curse_immune
            || blocked_pure_spell
    }

    /// Whether a spell missile blocked at impact is absorbed where it lands, in the order a
    /// tracked spell's impact is ([`World::try_spell_block`]): a neutral Spell Block, an
    /// active Counterspell, which nothing spends, then a transferred Linken's Sphere and last
    /// a carried one, which goes on its cooldown.
    fn absorb_impact_shield(&mut self, target: Entity, from: Team) -> bool {
        if let Some(blocked) = super::spell_block::absorb(
            target,
            from,
            self.abilities,
            self.stats,
            self.modifiers,
            self.team,
            self.free_spells,
        ) {
            self.triggers.push(HitTrigger::Ability(blocked));
            return true;
        }
        if self.team.get(target).is_none_or(|&side| side == from) {
            return false;
        }
        if let Some(on_it) = self.modifiers.get_mut(target) {
            if super::item_runtime::wears_counterspell(on_it) {
                return true;
            }
            // A spent transferred block lapses with the expiries, as one at its end does.
            if let Some(block) = on_it
                .iter_mut()
                .find(|held| held.kind == ModifierKind::SpellBlock && held.ticks_left != Some(0))
            {
                block.ticks_left = crate::game::OptTicks::some(0);
                return true;
            }
        }
        if !self.is_real_hero(target) {
            return false;
        }
        let rate = self
            .stats
            .get(target)
            .map_or(rules::NOMINAL_BP, |stats| stats.cooldown_rate_bp);
        let holder = self.owner.get(target).copied();
        let Some(bag) = self.inventory.get_mut(target) else {
            return false;
        };
        let Some(stack) = bag
            .slots
            .iter_mut()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .find(|stack| {
                stack.id == dotaoss_proto::ItemId::LINKENS_SPHERE
                    && stack.mute == 0
                    && stack.cooldown == 0
                    && !super::gear::item_muted_for_foreign_owner(holder, stack)
            })
        else {
            return false;
        };
        let base = item_def(stack.id).map_or(0, |def| def.cooldown);
        stack.cooldown = if self.wtf {
            0
        } else {
            cooldown_after(base, rate.max(1))
        };
        stack.touched = true;
        true
    }

    fn target_avoids(&mut self, blow: Hit) -> bool {
        if let Some(side) = blow.blockable_source_team
            && self.absorb_impact_shield(blow.target, side)
        {
            return true;
        }
        let Self {
            abilities,
            modifiers,
            prd,
            rng,
            ..
        } = self;
        // Faceless Void L25R Backtrack (`special_bonus_unique_faceless_void_4`): 20% chance to
        // negate any non-HP-removal damage instance.
        if !blow.removal
            && blow.amount > Damage::ZERO
            && abilities.get(blow.target).is_some_and(|book| {
                use dotaoss_core::heroes::faceless_void::{BACKTRACK_ABILITY, BACKTRACK_TALENT};
                book.has_talent_key(BACKTRACK_TALENT)
                    && book.slots.iter().any(|slot| slot.id == BACKTRACK_ABILITY)
            })
            && !modifiers
                .get(blow.target)
                .is_some_and(crate::game::has_break)
        {
            let bank = prd.get_or_insert_with(blow.target, Default::default);
            let roll = bank.get_or_insert_prd(crate::game::PrdBankKey::Crit(243), || {
                PseudoRandom::new(rng.for_unit(Purpose::Crit, wire_id(blow.target), 243))
            });
            if roll.roll(Odds::percent(20)) {
                return true;
            }
        }
        false
    }

    /// A unit's Artifact Potency in percent, as `World::neutral_potency_mult` has it: nominal
    /// 100, plus a Dormant Curio's next-craft boost and Evolved's bonus (including illusions).
    fn artifact_potency(&self, unit: Entity) -> i32 {
        let curio = self
            .owner
            .get(unit)
            .map_or(0, |&slot| self.neutral_items_rt.curio_bonus(slot));
        let evolved = self
            .stats
            .get(unit)
            .map_or(0, |stats| stats.bonus_potency_pct);
        super::item_runtime::neutral::artifact_potency(curio, evolved)
    }

    fn attack_misses(&mut self, blow: Hit, stat: &Stats, confirmed: bool) -> bool {
        if confirmed || !blow.attack {
            return false;
        }
        let Self {
            stats,
            kind,
            rng,
            prd,
            missed,
            ..
        } = self;
        let target_kind = kind.get(blow.target).map(|&kind| kind_def(kind));
        let building = target_kind.is_some_and(|kind| kind.structure);
        let attacker = blow.source.unwrap_or(blow.target);
        use crate::game::HeroBodyRole;
        let ordinary_miss = !target_kind.is_some_and(|kind| kind.surely_struck)
            && !blow.pierces
            && !stat.true_strike_taken
            && self.modifiers.get(blow.target).is_none_or(|mods| {
                !super::item_runtime::true_strike_from_debuffs(mods, stat.spell_immune, |caster| {
                    caster == attacker
                        || match self.hero_body_role.get(attacker).copied() {
                            Some(
                                HeroBodyRole::TempestDouble { main, .. }
                                | HeroBodyRole::SpiritBear { main, .. }
                                | HeroBodyRole::MeepoClone { main, .. }
                                | HeroBodyRole::PrimalSplitSpirit { main, .. },
                            ) => caster == main,
                            _ => self.owner.get(attacker).is_some_and(|slot| {
                                self.seats
                                    .iter()
                                    .any(|seat| seat.slot == *slot && seat.unit == Some(caster))
                            }),
                        }
                })
            });
        // Uphill miss is 25% True RNG (no PRD, never touches target evasion PRD);
        // against buildings it is not bypassed by True Strike.
        let uphill_miss = blow.uphill
            && (building || ordinary_miss)
            && true_rng_miss(blow.target, rules::UPHILL_MISS, rng, prd);
        let attacker_blind = blow
            .source
            .and_then(|by| stats.get(by))
            .map_or(Odds::NEVER, |s| s.blind);
        let blind_miss = !uphill_miss
            && ordinary_miss
            && attacker_blind != Odds::NEVER
            && rolls_blind(attacker, attacker_blind, rng, prd);
        let evasion_miss = !uphill_miss
            && !blind_miss
            && ordinary_miss
            && evades(blow.target, stat.evasion, rng, prd);
        if uphill_miss || blind_miss || evasion_miss {
            missed.push_back(Missed {
                source: blow.source,
                target: blow.target,
            });
            return true;
        }
        false
    }

    fn precede_with_desolate(&mut self, blow: Hit, side: Team, at: Vec2) -> bool {
        let Self {
            bodies,
            abilities,
            health,
            illusion,
            kind,
            level,
            modifiers,
            stats,
            team,
            transform,
            hits,
            ..
        } = self;
        if !blow.attack || blow.removal {
            return false;
        }
        let ctx = super::spectre::DesolateContext {
            bodies,
            abilities,
            health,
            illusion,
            kind,
            level,
            modifiers,
            stats,
            team,
            transform,
        };
        if let Some(desolate) = super::spectre::desolate_hit(&ctx, blow, side, at) {
            hits.push_front(blow);
            hits.push_front(desolate);
            return true;
        }
        false
    }

    /// Breaks whoever an attack out of Silver Edge's Shadow Walk hits and has the attack come again,
    /// for its damage to meet them broken: neither Kraken Shell nor the armor of Dragon Blood stops
    /// any of it, and an ally it denies is broken too (Dota 7.42a, build 7029).
    fn precede_with_break(&mut self, mut blow: Hit, struck: &Stats) -> bool {
        let Some(broken) = blow.riders.backstab_break.take().filter(|_| blow.attack) else {
            return false;
        };
        let kind = ModifierKind::SilverEdgeBreak;
        let attacker_amp = hit_debuff_amp(self.stats, &blow);
        let ticks = resisted_with_amp(Some(struck), kind, broken.ticks, attacker_amp);
        self.modifiers.put_raw(
            blow.target,
            Modifier::new(
                kind,
                blow.source,
                broken.item.map(Inflictor::Item),
                Some(ticks),
            ),
        );
        self.hits.push_front(blow);
        true
    }

    fn apply_serrated_shiv(&mut self, blow: &mut Hit) {
        if !blow.attack || !blow.riders.serrated_shiv {
            return;
        }
        let Some(carrier) = blow.source else {
            return;
        };
        let Some(hp_before) = self.health.get(blow.target).map(|pool| pool.hp) else {
            return;
        };
        let potency = self.artifact_potency(carrier);
        let shiv_bonus = super::item_runtime::neutral::serrated_shiv_bonus(
            self.kind.get(blow.target).copied(),
            hp_before,
            potency,
        );
        if shiv_bonus > 0 {
            blow.amount = blow.amount.saturating_add(Damage::whole(shiv_bonus));
            self.triggers.push(HitTrigger::ItemProc {
                item: super::item_runtime::neutral::SERRATED_SHIV,
                carrier,
                target: Some(blow.target),
            });
        }
    }

    fn apply_strike_mana_burn(&mut self, blow: &mut Hit, struck: Struck<'_>, spell_immune: bool) {
        let (mana_burn_bonus, mana_burn_item) = super::item_runtime::apply_mana_burn(
            blow.source
                .and_then(|attacker| self.abilities.get(attacker)),
            blow,
            struck.foe,
            struck.kind,
            spell_immune,
            self.mana,
            struck.stat.mana_loss_rate_bp,
        );
        if let (Some(item), Some(carrier)) = (mana_burn_item, blow.source) {
            self.triggers.push(HitTrigger::ItemProc {
                item,
                carrier,
                target: Some(blow.target),
            });
        }
        blow.amount = blow.amount.saturating_add(Damage::whole(mana_burn_bonus));
    }

    fn apply_antimage_mana_break(
        &mut self,
        blow: &mut Hit,
        struck: Struck<'_>,
        spell_immune: bool,
    ) {
        let (inventory, owner, seats, hero_body_role) = (
            &*self.inventory,
            self.owner,
            self.seats,
            self.hero_body_role,
        );
        super::antimage::apply_antimage_mana_break(
            blow,
            struck.foe,
            struck.kind,
            struck.stat.max_mana,
            struck.stat.mana_loss_rate_bp,
            spell_immune,
            self.abilities,
            self.illusion,
            self.mana,
            self.modifiers,
            self.triggers,
            |entity| entity_has_scepter(inventory, owner, seats, hero_body_role, entity),
        );
    }

    fn apply_bounty_hunter_jinada(&self, blow: &mut Hit, struck: Struck<'_>) {
        let HitEffect::Jinada { level } = blow.effect else {
            return;
        };
        if !blow.attack || blow.removal || !struck.foe {
            return;
        }
        let Some(by) = blow.source else { return };
        if self.modifiers.get(by).is_some_and(crate::game::has_break) {
            return;
        }
        let bonus = dotaoss_core::heroes::bounty_hunter::data::BOUNTY_HUNTER_JINADA_V
            .bonus_damage
            .at(usize::from(level))
            .trunc();
        if bonus > 0 {
            blow.amount = blow.amount.saturating_add(Damage::whole(bonus));
        }
    }

    fn prepare_strike(
        &mut self,
        blow: &mut Hit,
        stat: Stats,
        side: Team,
        projected_kind: Option<UnitKind>,
    ) -> (Stats, i32, bool) {
        self.apply_serrated_shiv(blow);
        let foe = blow.source.and_then(|by| self.team.get(by)) != Some(&side);
        let struck = Struck {
            stat: &stat,
            kind: projected_kind,
            foe,
        };
        let attacker_amp = hit_debuff_amp(self.stats, blow);
        // What the attack lays is on before its own damage lands (Dota: "The attacks first apply
        // the debuff, then their own attack damage"): armor it takes off that the target's stats
        // do not hold yet counts against this blow.
        let cut = lay(*blow, struck, attacker_amp, self.modifiers, self.tick);
        if let Some(carrier) = blow.source {
            self.triggers.extend(
                blow.laid
                    .items()
                    .filter(|&item| {
                        dotaoss_core::laid_wait_from(item) == dotaoss_core::AttackMoment::Impact
                    })
                    .map(|item| HitTrigger::ImpactWait {
                        item,
                        carrier,
                        target: blow.target,
                    }),
            );
        }
        self.apply_strike_mana_burn(blow, struck, stat.spell_immune);
        self.apply_antimage_mana_break(blow, struck, stat.spell_immune);
        self.apply_bounty_hunter_jinada(blow, struck);
        stack_wild_axes(*blow, &stat, attacker_amp, self.modifiers);
        self.broodmother.mark_spiderling_victim(
            *blow,
            &stat,
            self.kind.get(blow.target).copied(),
            struck.foe,
            self.modifiers,
        );
        let mut stat = stat;
        let on_it = self.modifiers.get(blow.target);
        apply_hit_armor_cut(&mut stat, self.stats, on_it, blow.target, cut);
        let tidebringer = self.prepare_tidebringer_hit(blow, &mut stat);
        (stat, attacker_amp, tidebringer)
    }

    fn prepare_tidebringer_hit(&self, blow: &mut Hit, stat: &mut Stats) -> bool {
        if let Some(tide) = blow.tidebringer
            && let Some(source) = blow.source
            && self.abilities.get(source).is_some_and(|book| {
                book.slots.iter().any(|slot| {
                    slot.id == dotaoss_proto::AbilityId::TIDEBRINGER
                        && slot.level > 0
                        && slot.cooldown == 0
                })
            })
            && (self.wtf
                || !self
                    .landed
                    .iter()
                    .any(|hit| hit.source == Some(source) && hit.tidebringer))
        {
            if blow.structure_class_pct().is_none() {
                blow.amount = blow.amount.saturating_add(Damage::whole(tide.bonus_damage));
            }
            let armor = stat.armor_for_damage();
            stat.set_armor_for_damage(
                armor - armor.max(0) * i64::from(tide.armor_pierce_pct) / 100,
            );
            true
        } else {
            blow.tidebringer = None;
            false
        }
    }

    fn apply_meld(
        &mut self,
        blow: Hit,
        dealer: Dealer,
        stat: &mut Stats,
        foe: bool,
        target_kind: Option<UnitKind>,
        attacker_amp: i32,
    ) {
        // Templar Assassin Meld: apply armor reduction BEFORE attack damage and emit Meld bonus Physical damage.
        if let HitEffect::Meld {
            bonus_damage,
            armor_reduction,
            debuff_ticks,
            bash_ticks,
        } = blow.effect
            && blow.attack
            && foe
            && target_kind.is_some_and(|k| kind_def(k).struck_by_area_spells)
        {
            self.lay_meld(
                blow,
                stat,
                armor_reduction,
                debuff_ticks,
                bash_ticks,
                attacker_amp,
            );
            if bonus_damage > 0 {
                let bonus = Hit::attack_bonus(
                    blow.source,
                    dotaoss_core::Credit::Ability(AbilityId::MELD),
                    blow.target,
                    bonus_damage,
                    DamageKind::Physical,
                    dealer.amp_bp,
                )
                .with_pierces(true)
                .with_pierces_immunity(true);
                self.hits.push_back(bonus);
            }
        }
    }

    fn lay_meld(
        &mut self,
        blow: Hit,
        stat: &mut Stats,
        armor_reduction: i16,
        debuff_ticks: u16,
        bash_ticks: u16,
        attacker_amp: i32,
    ) {
        let Self {
            modifiers, stats, ..
        } = self;
        let prev_cut_tenths = modifiers.get(blow.target).map_or(0i32, |m| {
            m.active()
                .find_map(|h| match h.kind {
                    ModifierKind::StatMod {
                        effect: dotaoss_proto::EffectId::MELD_ARMOR,
                        ..
                    } => Some(-i32::from(modifiers.delta(h).armor_tenths)),
                    _ => None,
                })
                .unwrap_or(0)
        });
        let new_cut_tenths = i32::from(armor_reduction) * 10;
        let kind_mod = super::templar_assassin::meld_armor(armor_reduction);
        let stacks_independently = matches!(
            kind_mod.kind,
            ModifierKind::StatMod {
                stackable: true,
                ..
            }
        );
        if modifiers.contains(blow.target) {
            let dur = resisted_with_amp(
                Some(stat),
                kind_mod.kind,
                u32::from(debuff_ticks),
                attacker_amp,
            );
            modifiers.put_raw(
                blow.target,
                Modifier::from_delta(
                    kind_mod,
                    blow.source,
                    Some(Inflictor::Ability(dotaoss_proto::AbilityId::MELD)),
                    Some(dur),
                ),
            );
            if bash_ticks > 0 {
                let stun_dur = resisted_with_amp(
                    Some(stat),
                    ModifierKind::Stunned,
                    u32::from(bash_ticks),
                    attacker_amp,
                );
                modifiers.put_raw(
                    blow.target,
                    Modifier::new(
                        ModifierKind::Stunned,
                        blow.source,
                        Some(Inflictor::Ability(dotaoss_proto::AbilityId::MELD)),
                        Some(stun_dur),
                    ),
                );
            }
        }
        let delta_tenths = if stacks_independently {
            new_cut_tenths
        } else {
            new_cut_tenths - prev_cut_tenths
        };
        apply_hit_armor_cut(
            stat,
            stats,
            modifiers.get(blow.target),
            blow.target,
            Fixed::from_ratio(delta_tenths, 10),
        );
    }

    fn queue_attack_riders(
        &mut self,
        blow: Hit,
        stat: &Stats,
        foe: bool,
        target_kind: Option<UnitKind>,
    ) {
        let Self {
            kind,
            stats,
            modifiers,
            hits,
            triggers,
            ..
        } = self;
        if let (Some(item), Some(carrier)) = (blow.proc_item, blow.source) {
            triggers.push(HitTrigger::ItemProc {
                item,
                carrier,
                target: Some(blow.target),
            });
        }
        if let Some(proc) = blow.proc {
            let applied = apply_attack_proc(blow, proc, stat, kind, stats, modifiers);
            if applied && let (Inflictor::Item(item), Some(carrier)) = (proc.inflictor, blow.source)
            {
                triggers.push(HitTrigger::ImpactWait {
                    item,
                    carrier,
                    target: blow.target,
                });
                triggers.push(HitTrigger::ItemProc {
                    item,
                    carrier,
                    target: Some(blow.target),
                });
            }
        }
        // What the attack's procs land rides with it, felt after it.
        if foe && let Some(damage) = blow.riders.shadow_realm {
            hits.push_back(Hit::spell_damage(
                blow.source,
                dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::SHADOW_REALM),
                blow.target,
                damage,
                DamageKind::Magical,
            ));
        }
        for rider in blow.riders.iter() {
            if let RiderKind::Magic { damage } = rider.kind {
                hits.push_back(riding_magic(&blow, damage, rider.inflictor));
                if let (Inflictor::Item(item), Some(carrier)) = (rider.inflictor, blow.source) {
                    triggers.push(HitTrigger::ItemProc {
                        item,
                        carrier,
                        target: Some(blow.target),
                    });
                }
            }
        }
        // The attack hit: Retaliate strikes back at its attacker, as reflected damage.
        if let Some(answer) = blow.riders.retaliation
            && let Some(attacker) = blow.source
        {
            hits.push_back(answer.blow(attacker));
        }
        // Attacker-side attack magic damage (Audacious neutral enchantment: +80 magic on attack).
        if blow.attack
            && !blow.removal
            && foe
            && target_kind.is_some_and(|k| kind_def(k).struck_by_area_spells)
            && let Some(src) = blow.source
            && let Some(atk_magic) = stats
                .get(src)
                .map(|s| s.attack_magic_damage)
                .filter(|&d| d > 0)
        {
            let audacious = super::item_runtime::neutral::ENHANCEMENT_AUDACIOUS;
            hits.push_back(
                riding_magic(&blow, atk_magic, Inflictor::Item(audacious)).unamplified(),
            );
            triggers.push(HitTrigger::ItemProc {
                item: audacious,
                carrier: src,
                target: Some(blow.target),
            });
        }
        // Incapacitating Bite bonus damage is dealt as a separate unamplified magical attack hit.
        if blow.attack
            && !blow.removal
            && foe
            && !matches!(blow.effect, HitEffect::WukongSoldier { .. })
            && let Some(src) = blow.source
            && !self.illusion.contains(src)
        {
            let bite_dmg =
                super::broodmother::incapacitating_bite_bonus(modifiers, src, blow.target);
            if bite_dmg > 0 {
                hits.push_back(
                    Hit::attack_bonus(
                        blow.source,
                        dotaoss_core::Credit::Attack,
                        blow.target,
                        bite_dmg,
                        DamageKind::Magical,
                        rules::NOMINAL_BP,
                    )
                    .unamplified(),
                );
            }
        }
        self.queue_target_attack_proc(blow, stat);
    }

    fn queue_target_attack_proc(&mut self, blow: Hit, stat: &Stats) {
        let Self {
            kind,
            hero_body_role,
            modifiers,
            hits,
            ..
        } = self;
        // Target-side attack magic procs (e.g. Bloodthorn Soul Rend: +50 from heroes, +20 from creeps).
        if blow.attack && !blow.removal {
            let from_hero = blow.source.is_some_and(|s| {
                kind.get(s) == Some(&UnitKind::Hero)
                    || crate::game::hero_bodies::role_is_spirit_bear(hero_body_role.get(s))
            });
            let proc_dmg = if from_hero {
                stat.attack_proc_hero_magic
            } else {
                stat.attack_proc_creep_magic
            };
            if proc_dmg > 0 {
                let proc_item = modifiers
                    .get(blow.target)
                    .and_then(|on_it| {
                        on_it.active().find_map(|h| match h.kind {
                            ModifierKind::ItemBuff { item, .. }
                                if modifiers.stat_buff(h).is_some_and(|(b, l)| {
                                    b.get(dotaoss_core::Stat::AttackProcHeroMagic, l) > 0
                                        || b.get(dotaoss_core::Stat::AttackProcCreepMagic, l) > 0
                                }) =>
                            {
                                Some(item)
                            }
                            _ => None,
                        })
                    })
                    .unwrap_or(dotaoss_proto::ItemId(0));
                hits.push_back(riding_magic(&blow, proc_dmg, Inflictor::Item(proc_item)));
            }
        }
    }

    fn is_spirit_bear(&self, entity: Entity) -> bool {
        crate::game::hero_bodies::role_is_spirit_bear(self.hero_body_role.get(entity))
    }

    fn is_real_hero(&self, entity: Entity) -> bool {
        crate::game::hero_bodies::is_real_hero_body(
            self.kind.get(entity),
            self.illusion.contains(entity),
            self.hero_body_role.get(entity),
        )
    }

    fn attack_block(&mut self, blow: Hit, stat: &Stats) -> i32 {
        let is_spirit_bear = self.is_spirit_bear(blow.target);
        let Self {
            modifiers,
            abilities,
            kind,
            illusion,
            rng,
            prd,
            stats,
            ..
        } = self;
        let blocked_off = blocked_attack(
            blow,
            stat,
            stats,
            modifiers.get(blow.target),
            abilities.get(blow.target),
            kind,
            illusion.get(blow.target).is_some(),
            is_spirit_bear,
            rng,
            prd,
        );
        if let HitEffect::FountainDamage { .. } = blow.effect
            && let Some(on_it) = modifiers.get(blow.target)
        {
            let stacks = on_it.fountain_damage_stacks().saturating_add(1);
            modifiers.put_raw(
                blow.target,
                Modifier::new(
                    ModifierKind::FountainDamage { stacks },
                    blow.source,
                    None,
                    Some(rules::FOUNTAIN_STACK_TICKS),
                ),
            );
        }
        blocked_off
    }

    fn hit_spares(&mut self, blow: Hit) -> bool {
        let Self {
            modifiers, kind, ..
        } = self;
        let immortal_structures = self.immortal_structures;
        let immortal_heroes = self.immortal_heroes;
        // A blow that spares stops one short of the last point after every amplification and
        // cut, as an immortal unit does.
        blow.spares
            || modifiers.get(blow.target).is_some_and(|m| {
                m.active().any(|h| {
                    matches!(h.kind, ModifierKind::WraithDelay { .. })
                        || h.kind.effect_id() == dotaoss_proto::EffectId::SHALLOW_GRAVE
                        || h.kind.effect_id() == dotaoss_proto::EffectId::BATTLE_TRANCE
                })
            })
            || kind.get(blow.target).is_some_and(|k| {
                kind_def(*k).minimum_health_bp > 0
                    || (immortal_structures && kind_def(*k).structure)
                    || (immortal_heroes && *k == UnitKind::Hero)
            })
    }

    fn borrowed_time_active(&self, target: Entity) -> bool {
        self.modifiers.get(target).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == dotaoss_proto::EffectId::BORROWED_TIME)
        })
    }

    fn enemy_source(&self, source: Entity, target: Entity, side: Team) -> bool {
        source != target && self.team.get(source).is_some_and(|&theirs| theirs != side)
    }

    fn hit_count_loss(
        &mut self,
        blow: Hit,
        count: dotaoss_core::HitCount,
        max_hp: Fixed,
        hp: Fixed,
        spared: bool,
    ) -> HealthLoss {
        let Self { modifiers, .. } = self;
        let owner_launch = blow.source.is_some_and(|source| {
            modifiers.get(blow.target).is_some_and(|mods| {
                mods.active().any(|held| {
                    held.source == Some(source)
                        && held.kind.effect_id() == dotaoss_proto::EffectId::POWER_COG
                })
            })
        });
        let lost = if owner_launch {
            Fixed::ZERO
        } else {
            bite_share(
                hp,
                count.taken(
                    blow.striker.expect("hit-count damage requires a striker"),
                    max_hp,
                ),
                spared,
            )
        };
        HealthLoss {
            lost,
            stolen: Damage::ZERO,
            attempted: Damage::fixed(lost),
            raw: Damage::fixed(lost),
        }
    }

    fn carapace_source(&mut self, blow: Hit, enemy_player: Option<Entity>) -> Option<Entity> {
        let Self { modifiers, nyx, .. } = self;
        let on_it = modifiers.get(blow.target);
        enemy_player.filter(|&attacker| {
            !blow.removal
                && !blow.reflected
                && on_it.is_some_and(|mods| {
                    mods.active().any(|held| {
                        held.kind.effect_id() == dotaoss_proto::EffectId::NYX_SPIKED_CARAPACE
                    })
                })
                && nyx.can_reflect(blow.target, attacker)
        })
    }

    fn bulwark_reduction(&self, blow: Hit, target_broken: bool) -> u8 {
        let Self {
            transform,
            abilities,
            illusion,
            ..
        } = self;
        if blow.attack
            && blow.kind == DamageKind::Physical
            && !blow.removal
            && !target_broken
            && illusion.get(blow.target).is_none()
            && let Some(src_pos) = blow.source.and_then(|s| transform.get(s)).map(|t| t.pos)
            && let Some(tgt_t) = transform.get(blow.target)
            && let Some(book) = abilities.get(blow.target)
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == dotaoss_proto::AbilityId::BULWARK && s.level > 0)
        {
            let lvl = usize::from(slot.level - 1);
            let gap = dotaoss_core::facing_gap(
                tgt_t.facing,
                dotaoss_core::facing_towards(tgt_t.pos, src_pos),
            );
            let bulwark = &dotaoss_core::heroes::mars::data::MARS_BULWARK_V;
            let key = if gap <= super::mars::bulwark_front_half_brads() {
                Some(&bulwark.physical_damage_reduction)
            } else if gap <= super::mars::bulwark_side_half_brads() {
                Some(&bulwark.physical_damage_reduction_side)
            } else {
                None
            };
            key.map_or(0, |k| {
                k.value
                    .talented(lvl, |b| book.has_talent_key(b))
                    .int()
                    .clamp(0, 100) as u8
            })
        } else {
            0
        }
    }

    fn hit_reductions(&self, blow: Hit, enemy: bool) -> HitReductions {
        let target_broken = self
            .modifiers
            .get(blow.target)
            .is_some_and(crate::game::has_break);
        let bulwark = self.bulwark_reduction(blow, target_broken);
        let Self {
            modifiers,
            illusion,
            abilities,
            transform,
            stats,
            ..
        } = self;
        let retribution_pct = crate::game::World::retribution_bonus_pct(
            blow.source,
            modifiers.get(blow.target),
            illusion,
        );
        let physical_taken_pct = stone_gaze_damage_amp(blow, modifiers.get(blow.target), abilities)
            - counter_helix_damage_reduction(blow, modifiers, stats);
        let bristleback = if enemy && !blow.removal && !target_broken {
            bristleback_reduction(blow, abilities, transform)
        } else {
            0
        };
        HitReductions {
            bulwark,
            retribution: retribution_pct,
            physical_taken_pct,
            bristleback,
            ink_trail: ink_trail_reduction(blow, modifiers, self.level, illusion),
        }
    }

    fn health_damage(
        &mut self,
        blow: Hit,
        dealer: Dealer,
        stat: &Stats,
        enemy_player: Option<Entity>,
        borrowed: bool,
        blocked_off: i32,
    ) -> Option<MitigatedHit> {
        let side = self.team.get(blow.target).copied().unwrap_or(Team::Neutral);
        let enemy = blow
            .source
            .is_some_and(|source| self.enemy_source(source, blow.target, side));
        let carapace = self.carapace_source(blow, enemy_player);
        let reductions = self.hit_reductions(blow, enemy);
        let dispersed = self.dispersed_damage(blow, dealer, stat.spell_immune);
        let blocked_off = Damage::whole(blocked_off).saturating_add(dispersed);
        let mana_shield = soak_mana_shield(
            blow,
            dealer,
            self.modifiers.get(blow.target),
            self.abilities,
            self.mana,
            self.level,
            self.illusion.get(blow.target).map(|il| il.taken_bp),
            blocked_off,
        );
        let shred = ArmorShred::of(
            &blow,
            self.timed_summons,
            self.illusion,
            self.team,
            self.abilities,
            self.modifiers,
        );
        let wild_axes = super::beastmaster::wild_axes_amp(blow, self.owner, self.modifiers);
        let artifact_potency = self.artifact_potency(blow.target);
        let hostile = blow
            .source
            .is_none_or(|source| self.team.get(source) != Some(&side));
        let holder = self.owner.get(blow.target).copied();
        let guard = MagicGuard {
            artifact_potency,
            bag: self
                .inventory
                .get_mut(blow.target)
                .filter(|_| enemy && carapace.is_none() && !self.illusion.contains(blow.target)),
            holder,
            waits: super::gear::item_clocks(self.seats, self.body_item_clocks, blow.target),
        };
        let hero_attacker = enemy
            && blow
                .source
                .is_some_and(|src| self.kind.get(src) == Some(&UnitKind::Hero));
        let source_is_illusion = blow.striker == Some(dotaoss_core::Striker::Illusion)
            || blow.source.is_some_and(|src| {
                self.illusion.contains(src)
                    || self
                        .modifiers
                        .get(src)
                        .is_some_and(super::econ::wears_illusion)
            });
        let target_is_structure = self
            .kind
            .get(blow.target)
            .is_some_and(|&k| kind_def(k).structure);
        let mut frost_shields = [0i32; 5];
        let mut frost_shield_count = 0usize;
        if blow.attack
            && let Some(mods) = self.modifiers.get(blow.target)
        {
            for held in mods.active() {
                if matches!(
                    held.kind,
                    ModifierKind::Periodic {
                        effect: dotaoss_proto::EffectId::LICH_FROST_SHIELD,
                        ..
                    }
                ) {
                    let pct = i32::from(self.modifiers.delta(held).incoming_damage_pct());
                    if pct != 0 && frost_shield_count < frost_shields.len() {
                        frost_shields[frost_shield_count] = pct;
                        frost_shield_count += 1;
                    }
                }
            }
        }
        let defended = damage_taken(
            blow,
            dealer,
            stat,
            self.modifiers,
            Defense {
                shred,
                guard,
                blocked_off: blocked_off.saturating_add(mana_shield),
                reductions,
                wild_axes_amp_tenths: wild_axes,
                illusion_taken_bp: self.illusion.get(blow.target).map(|il| il.taken_bp),
                hero_attacker,
                source_is_illusion,
                target_is_structure,
                skip_barriers: borrowed || carapace.is_some(),
                hostile,
                frost_shields,
                frost_shield_count,
            },
            self.drained_pools,
            self.triggers,
        );
        if self.emit_damage_triggers(blow, defended.fire_shield, carapace, defended.outcome) {
            return None;
        }
        Some(MitigatedHit {
            outcome: defended.outcome,
            non_illusion: defended.non_illusion,
            dispersed,
            cloak_reduced: defended.cloak_reduced,
        })
    }

    /// Fire Shield's retaliation, and Spiked Carapace, which takes the blow elsewhere: the
    /// attacker takes back the damage the blow attempted, before Nyx's own armor or resistance
    /// (Dota 7.42a, build 6997: Laguna Blade's 690 magical comes back as 140 % of 690, which Lina's
    /// own 48.34 % resistance then takes to 499).
    fn emit_damage_triggers(
        &mut self,
        blow: Hit,
        fire_shield: Option<Entity>,
        carapace: Option<Entity>,
        outcome: Outcome,
    ) -> bool {
        if let (Some(caster), Some(attacker)) = (fire_shield, blow.source) {
            self.triggers.push(HitTrigger::FireShield {
                target: blow.target,
                caster,
                attacker,
            });
        }
        if let Some(attacker) = carapace.filter(|_| outcome.attempted > Damage::ZERO) {
            self.nyx.record_reflection(blow.target, attacker);
            self.triggers
                .push(HitTrigger::Carapace(crate::game::CarapaceTrigger {
                    wearer: blow.target,
                    attacker,
                    amount: outcome.attempted.health(),
                    kind: blow.kind,
                }));
            return true;
        }
        false
    }

    fn dispersed_damage(&self, blow: Hit, dealer: Dealer, spell_immune: bool) -> Damage {
        if blow.removal || blow.reflected {
            return Damage::ZERO;
        }
        let bp = super::spectre::dispersion_bp_of(
            self.abilities.get(blow.target),
            self.modifiers.get(blow.target),
            self.illusion.contains(blow.target),
            spell_immune,
        );
        dealer
            .attempt(blow, self.modifiers.get(blow.target))
            .basis_points(bp)
    }

    /// The neutral artifact its bearer carries, where it is this one.
    fn worn_artifact(
        &self,
        bearer: Entity,
        artifact: dotaoss_proto::ItemId,
    ) -> Option<&'static ItemDef> {
        self.inventory
            .get(bearer)
            .and_then(|bag| bag.neutral)
            .filter(|slot| slot.artifact.id == artifact)
            .and_then(|_| item_def(artifact))
    }

    /// What of the damage a blow's target is due comes off it now: Prophet's Pendulum delays a
    /// share.
    fn delay_with_pendulum(&mut self, blow: Hit, due: Damage, spared: bool) -> Damage {
        let pendulum = super::item_runtime::neutral::PROPHETS_PENDULUM;
        let broken = self
            .modifiers
            .get(blow.target)
            .is_some_and(crate::game::has_break);
        let Some(def) = self
            .worn_artifact(blow.target, pendulum)
            .filter(|_| !broken && !self.illusion.contains(blow.target))
        else {
            return due;
        };
        let potency = self.artifact_potency(blow.target);
        let left = World::delay_with_pendulum(
            self.neutral_items_rt,
            def,
            potency,
            &blow,
            due,
            spared,
            self.tick,
        );
        World::sync_pendulum_modifier_in(self.modifiers, self.neutral_items_rt, blow.target);
        left
    }

    /// What Prophet's Pendulum and Living Armor leave of the damage the health is due.
    fn soak_special_defenses(
        &mut self,
        blow: Hit,
        due: Damage,
        borrowed: bool,
        spared: bool,
    ) -> Damage {
        if blow.removal {
            return due;
        }
        let due = if borrowed {
            due
        } else {
            self.delay_with_pendulum(blow, due, spared)
        };
        if blow
            .source
            .is_none_or(|source| !self.owner.contains(source))
        {
            return due;
        }
        World::soak_living_armor(
            self.living_armor_blocks,
            self.modifiers.get_mut(blow.target),
            blow.target,
            due,
        )
    }

    /// Pays what a blow is due out of the health, each of [`INTERCEPTORS`] asked in turn.
    fn apply_health_loss(
        &mut self,
        blow: Hit,
        landed: &mut Landed,
        stat: &Stats,
        loss: HealthLoss,
        spared: bool,
        enemy_player: bool,
    ) {
        let minimum = self
            .kind
            .get(blow.target)
            .map_or(0, |kind| kind_def(*kind).minimum_health_bp);
        let floor = stat.max_hp.mul_ratio(minimum, rules::NOMINAL_BP);
        let steals = !blow.no_lifesteal && !blow.reflected && stat.hit_count.is_none();
        let due = Due {
            blow,
            stat,
            hp: landed.target_hp_before,
            loss: &loss,
            spared,
            enemy_player,
            passives_broken: self
                .modifiers
                .get(blow.target)
                .is_some_and(crate::game::has_break),
        };
        let mut payment = Payment {
            lost: loss.lost.min((due.hp - floor).max(Fixed::ZERO)),
            stolen: if steals { loss.stolen } else { Damage::ZERO },
            executes: !spared,
            redirected: false,
        };
        for (_, interceptor) in INTERCEPTORS {
            if steps_in(interceptor, blow) {
                self.intercept(interceptor, &due, &mut payment);
            }
        }
        self.pay_health(landed, payment.lost, payment.stolen);
        self.answer_payment(blow, landed, stat, payment.executes, due.passives_broken);
    }

    /// Lets one interceptor act on the payment a blow is due.
    fn intercept(&mut self, interceptor: Interceptor, due: &Due<'_>, payment: &mut Payment) {
        let (blow, stat, target) = (due.blow, due.stat, due.blow.target);
        let hurts = payment.lost > Fixed::ZERO;
        match interceptor {
            // Dota 7.42a, build 6997: 300 physical Slithereen Crush heals 300 through 27 armor.
            Interceptor::BorrowedTime => {
                let attempted = due.loss.attempted;
                if attempted > Damage::ZERO && self.borrowed_time_active(target) {
                    self.heal_by_borrowed_time(target, attempted.health());
                    *payment = Payment::REDIRECTED;
                }
            }
            Interceptor::FalsePromise => {
                if !payment.redirected && delay_promise_damage(self.modifiers, blow, due.loss.raw) {
                    *payment = Payment::REDIRECTED;
                }
            }
            Interceptor::AeonDisk => {
                let hp = self.health.get(target).map_or(due.hp, |pool| pool.hp);
                if (hurts || payment.redirected)
                    && due.enemy_player
                    && let Some(clamped) = self.aeon_clamp(target, stat.max_hp, hp, payment.lost)
                {
                    payment.lost = clamped;
                    payment.stolen = payment.stolen.min(Damage::fixed(clamped));
                    payment.executes = false;
                }
            }
            Interceptor::FowlPlay => {
                if !due.spared
                    && due.hp <= payment.lost
                    && super::shadow_shaman::fowl_play_can_save(blow.inflictor())
                    && !due.passives_broken
                    && self.trigger_fowl_play(target, stat.cooldown_rate_bp)
                {
                    payment.lost = (due.hp - Fixed::ONE).max(Fixed::ZERO);
                }
            }
            Interceptor::Objurgation => {
                if hurts
                    && !due.passives_broken
                    && self.trigger_objurgation(target, stat, due.hp - payment.lost)
                {
                    *payment = Payment::NOTHING;
                }
            }
            Interceptor::FlingShare => {
                let from_roshan = blow
                    .source
                    .is_some_and(|source| self.kind.get(source) == Some(&UnitKind::Roshan));
                if hurts && !blow.reflected && (due.enemy_player || from_roshan) {
                    payment.lost = self.share_fling_damage(due, payment.lost);
                }
            }
        }
    }

    /// Borrowed Time heals as it takes the blow, before anything else looks at the health.
    fn heal_by_borrowed_time(&mut self, unit: Entity, amount: Fixed) {
        let healed = super::restoration::heal_from(
            Some(unit),
            unit,
            amount,
            None,
            self.stats,
            self.health,
            self.modifiers,
        );
        self.triggers
            .push(HitTrigger::BorrowedTimeHeal(unit, healed));
    }

    /// What answers the health a blow took once it is paid: an execution below its threshold,
    /// then Borrowed Time's passive, which answers the blow that took Abaddon below its threshold
    /// once that blow has landed (Dota 7.42a, build 6997: Laguna Blade takes him from 500 to 37).
    fn answer_payment(
        &mut self,
        blow: Hit,
        landed: &mut Landed,
        stat: &Stats,
        executable: bool,
        passives_broken: bool,
    ) {
        let after = landed.target_hp_before - landed.health_lost;
        if let HitEffect::ExecuteBelowHealth { percent } = blow.effect
            && executable
            && !landed.fatal
            && i64::from(after.raw) * 100 <= i64::from(stat.max_hp.raw) * i64::from(percent)
        {
            self.health
                .get_mut(landed.target)
                .expect("target health")
                .hp = Fixed::ZERO;
            landed.fatal = true;
        }
        if !landed.removal && !landed.fatal && landed.health_lost > Fixed::ZERO && !passives_broken
        {
            self.trigger_borrowed_time(landed.target, stat, after);
        }
    }

    fn share_fling_damage(&mut self, due: &Due<'_>, lost: Fixed) -> Fixed {
        let blow = due.blow;
        let Some((partner, both_heroes)) = self.fling_holds.iter().find_map(|hold| {
            let heroes = self.kind.get(hold.carrier) == Some(&UnitKind::Hero)
                && self.kind.get(hold.carried) == Some(&UnitKind::Hero);
            if hold.carrier == blow.target {
                Some((hold.carried, heroes))
            } else if hold.carried == blow.target && heroes {
                Some((hold.carrier, true))
            } else {
                None
            }
        }) else {
            return lost;
        };
        if self
            .health
            .get(partner)
            .is_none_or(|pool| pool.hp <= Fixed::ZERO)
            || self
                .stats
                .get(partner)
                .is_none_or(|stat| stat.out_of_world || stat.invulnerable)
        {
            return lost;
        }
        // Dota 7.42a: carrying another Meepo splits incoming damage 50/50 between carrier and
        // carried; carrying a non-hero creep keeps full damage on Meepo and forwards the full
        // post-mitigation hit to the carried creep (Dagon 1: Meepo -282, creep 550 -> 268).
        // Halve before whole-point rounding so carrier and clone pay and report identical points.
        let unrounded = if lost < due.loss.lost {
            Damage::fixed(lost)
        } else {
            due.loss.raw
        };
        let shared = if both_heroes {
            unrounded.ratio(1, 2)
        } else {
            unrounded
        };
        if shared > Damage::ZERO {
            self.hits.push_back(
                Hit::reflection(
                    blow.source,
                    partner,
                    shared,
                    blow.kind,
                    dotaoss_core::Credit::from_option(blow.inflictor(), dotaoss_core::Credit::Body),
                )
                .with_effect(HitEffect::FlingShare)
                .with_spares(blow.spares),
            );
        }
        if both_heroes {
            bite_share(due.hp, Fixed::from_int(shared.ceil()), due.spared).min(lost)
        } else {
            lost
        }
    }

    fn pay_health(&mut self, landed: &mut Landed, lost: Fixed, stolen: Damage) {
        let pool = self
            .health
            .get_mut(landed.target)
            .expect("hit target has a health pool");
        pool.hp -= lost;
        landed.fatal = pool.hp <= Fixed::ZERO;
        landed.health_lost = lost;
        landed.amount = Damage::fixed(lost).ceil();
        landed.stolen = stolen.floor();
        landed.stolen_damage = stolen;
    }

    fn aeon_clamp(
        &mut self,
        target: Entity,
        max_hp: Fixed,
        hp: Fixed,
        lost: Fixed,
    ) -> Option<Fixed> {
        use dotaoss_proto::ItemId;
        let disk = item_def(ItemId::AEON_DISK).expect("Aeon Disk definition");
        let threshold = Damage::fixed(max_hp)
            .percent(disk.value_int("health_threshold_pct"))
            .health();
        let holder = self.owner.get(target).copied();
        let waits = super::gear::item_clocks(self.seats, self.body_item_clocks, target);
        if hp - lost > threshold
            || !self.is_real_hero(target)
            || waits.iter().any(|&(held, _)| held == ItemId::AEON_DISK)
            || !self.inventory.get(target).is_some_and(|bag| {
                bag.slots
                    .iter()
                    .take(rules::INVENTORY_SLOTS)
                    .flatten()
                    .any(|stack| {
                        stack.id == ItemId::AEON_DISK
                            && stack.mute == 0
                            && stack.cooldown == 0
                            && !super::gear::item_muted_for_foreign_owner(holder, stack)
                    })
            })
        {
            return None;
        }
        self.modifiers.put_raw(
            target,
            Modifier::new(
                ModifierKind::ComboBreaker,
                Some(target),
                Some(Inflictor::Item(ItemId::AEON_DISK)),
                Some(disk.value_ticks("buff_duration").max(1)),
            ),
        );
        if !self
            .triggers
            .iter()
            .any(|trigger| matches!(trigger, HitTrigger::AeonDisk(unit) if *unit == target))
        {
            self.triggers.push(HitTrigger::AeonDisk(target));
        }
        Some((hp - threshold).max(Fixed::ZERO))
    }

    fn trigger_fowl_play(&mut self, target: Entity, cooldown_rate_bp: i32) -> bool {
        let Self {
            illusion,
            abilities,
            modifiers,
            triggers,
            ..
        } = self;
        let wtf = self.wtf;
        if illusion.get(target).is_none()
            && let Some(book) = abilities.get_mut(target)
            && let Some(slot) = book.slots.iter_mut().find(|s| {
                s.id == dotaoss_proto::AbilityId::FOWL_PLAY && s.level > 0 && s.cooldown == 0
            })
        {
            let base_cd =
                dotaoss_core::ability_cooldown(dotaoss_proto::AbilityId::FOWL_PLAY, slot.level);
            slot.cooldown = if wtf {
                0
            } else {
                cooldown_after(base_cd, cooldown_rate_bp)
            };
            if modifiers.contains(target) {
                let invuln_ticks = FOWL_PLAY_V.invuln_duration.at(0).secs().ticks().max(1);
                modifiers.put_raw(
                    target,
                    Modifier::from_delta(
                        ModifierKind::state(
                            dotaoss_proto::EffectId::FOWL_PLAY_INVULN,
                            dotaoss_core::ModFlags::INVULNERABLE,
                        ),
                        Some(target),
                        Some(Inflictor::Ability(dotaoss_proto::AbilityId::FOWL_PLAY)),
                        Some(invuln_ticks),
                    ),
                );
            }
            if !triggers
                .iter()
                .any(|trigger| matches!(trigger, HitTrigger::FowlPlay(unit) if *unit == target))
            {
                triggers.push(HitTrigger::FowlPlay(target));
            }
            return true;
        }
        false
    }

    fn trigger_borrowed_time(&mut self, target: Entity, stat: &Stats, after_hp: Fixed) {
        let Self {
            illusion,
            abilities,
            modifiers,
            triggers,
            ..
        } = self;
        let wtf = self.wtf;
        if illusion.get(target).is_none()
            && let Some(book) = abilities.get_mut(target)
            && let Some(slot_idx) = book.slots.iter().position(|s| {
                s.id == dotaoss_proto::AbilityId::BORROWED_TIME && s.level > 0 && s.cooldown == 0
            })
        {
            let lvl = usize::from(book.slots[slot_idx].level - 1);
            let value = |base: &dotaoss_core::Lv| book.lv_talented(base, lvl);
            let threshold = Fixed::from_int(value(&BORROWED_TIME_V.hp_threshold).trunc());
            if after_hp < threshold {
                let base_cd = value(&BORROWED_TIME_V.ability_cooldown).secs().ticks();
                let bt_ticks = value(&BORROWED_TIME_V.duration).secs().ticks().max(1);
                book.slots[slot_idx].cooldown = if wtf {
                    0
                } else {
                    cooldown_after(base_cd, stat.cooldown_rate_bp)
                };
                modifiers.put_raw(
                    target,
                    Modifier::from_delta(
                        ModifierKind::state(
                            dotaoss_proto::EffectId::BORROWED_TIME,
                            dotaoss_core::ModFlags::NONE,
                        ),
                        Some(target),
                        Some(Inflictor::Ability(dotaoss_proto::AbilityId::BORROWED_TIME)),
                        Some(bt_ticks),
                    ),
                );
                if !triggers.iter().any(
                    |trigger| matches!(trigger, HitTrigger::BorrowedTime(unit) if *unit == target),
                ) {
                    triggers.push(HitTrigger::BorrowedTime(target));
                }
            }
        }
    }

    fn trigger_objurgation(&mut self, target: Entity, stat: &Stats, after: Fixed) -> bool {
        let Self {
            kind,
            illusion,
            abilities,
            od_scepter_cds,
            inventory,
            owner,
            seats,
            hero_body_role,
            modifiers,
            triggers,
            ..
        } = self;
        let tick = self.tick;
        if kind.get(target) == Some(&UnitKind::Hero)
            && illusion.get(target).is_none()
            && World::trigger_objurgation_scepter_on_hit(
                target,
                stat,
                after,
                ObjurgationHit {
                    level: abilities
                        .get(target)
                        .and_then(|book| book.slots.iter().find(|s| s.id == AbilityId::OBJURGATION))
                        .map_or(0, |s| s.level),
                    tick,
                    cooldowns: od_scepter_cds,
                    has_scepter: entity_has_scepter(
                        inventory,
                        owner,
                        seats,
                        hero_body_role,
                        target,
                    ),
                    modifiers,
                },
            )
        {
            triggers.push(HitTrigger::Objurgation(target));
            return true;
        }
        false
    }

    fn finish_hit(
        &mut self,
        blow: Hit,
        stat: &Stats,
        landed: Landed,
        projected_kind: Option<UnitKind>,
    ) {
        self.record_paid_damage(blow, landed.side, landed.health_lost, projected_kind);
        self.heal_on_hit(blow, &landed);
        if !landed.fatal
            && !landed.reflected
            && (landed.health_lost > Fixed::ZERO || blow.effect.holds())
        {
            apply_hit_effect(blow, self.stats, self.modifiers);
        }
        if landed.fatal {
            self.reset_night_stalker_scepter_on_hero_kill(landed);
        } else if landed.health_lost > Fixed::ZERO {
            self.queue_ice_blast_shatter(landed, stat);
        }
        self.landed.push_back(landed);
    }

    fn queue_ice_blast_shatter(&mut self, landed: Landed, stat: &Stats) {
        let target = landed.target;
        let Some(held) = self.modifiers.get(target).and_then(|mods| {
            mods.active()
                .find(|held| matches!(held.kind, ModifierKind::IceBlast { .. }))
        }) else {
            return;
        };
        let hp = self
            .health
            .get(target)
            .expect("the target survived the hit")
            .hp;
        let credit = landed.source.filter(|&source| {
            self.team
                .get(source)
                .is_some_and(|&team| team != landed.side)
        });
        if let Some(shatter) = super::ancient_apparition::ice_blast_shatter(
            target,
            hp,
            stat,
            self.kind.get(target).copied(),
            held,
            credit,
        ) {
            self.hits.push_front(shatter);
        }
    }

    fn reset_night_stalker_scepter_on_hero_kill(&mut self, landed: Landed) {
        if self.kind.get(landed.target) != Some(&UnitKind::Hero)
            || self.illusion.contains(landed.target)
        {
            return;
        }
        let Some(killer) = landed.source else {
            return;
        };
        if self.team.get(killer) == Some(&landed.side)
            || self.illusion.contains(killer)
            || self
                .modifiers
                .get(killer)
                .is_some_and(crate::game::has_break)
        {
            return;
        }
        let scepter = entity_has_scepter(
            self.inventory,
            self.owner,
            self.seats,
            self.hero_body_role,
            killer,
        );
        if scepter && let Some(book) = self.abilities.get_mut(killer) {
            super::night_stalker::reset_scepter_basic_cooldowns(book, true);
        }
    }

    fn record_paid_damage(
        &mut self,
        blow: Hit,
        side: Team,
        applied: Fixed,
        projected_kind: Option<UnitKind>,
    ) {
        let Self {
            team, modifiers, ..
        } = self;
        if blow.attack
            && applied > Fixed::ZERO
            && !blow.removal
            && matches!(projected_kind, Some(UnitKind::Hero | UnitKind::CreepHero))
            && let Some(caster) = blow
                .source
                .filter(|&caster| team.get(caster) != Some(&side))
            && let Some(pool_id) = modifiers.get(caster).and_then(|mods| {
                mods.active().find_map(|modifier| {
                    (modifier.kind.effect_id() == EffectId::MARCI_BODYGUARDED
                        && modifier.source == Some(caster))
                    .then(|| modifiers.extra(modifier).barrier_store().pool_id())
                    .flatten()
                })
            })
        {
            let pct = MARCI_BODYGUARD_V
                .shared_barrier_replenish_amount
                .first()
                .int();
            modifiers.replenish_barrier_pool(pool_id, applied.scale_pct(pct));
        }
        // Record damage taken for end-of-duration burn debuffs (Orchid / Bloodthorn).
        if applied > Fixed::ZERO
            && !blow.removal
            && let Some(on_it) = modifiers.get_mut(blow.target)
        {
            for held in on_it.iter_mut() {
                let burns = crate::game::checked_item_modifier(held.kind)
                    .is_some_and(|template| template.damage_burn_end_pct > 0);
                // The burst a silence's end lets out is not itself recorded, or it would burst
                // again from its own damage.
                if held.ticks_left != Some(0)
                    && let ModifierKind::ItemBuff {
                        item,
                        ref mut amount,
                        ..
                    } = held.kind
                    && burns
                    && (!blow.spell || blow.inflictor() != Some(Inflictor::Item(item)))
                {
                    let total = Modifier::damage_amount(*amount, held.damage_fraction)
                        .saturating_add(Damage::fixed(applied));
                    (*amount, held.damage_fraction) = Modifier::split_damage_amount(total);
                }
            }
        }
    }

    fn heal_on_hit(&mut self, blow: Hit, landed: &Landed) {
        if blow.reflected {
            return;
        }
        let Self {
            health,
            stats,
            modifiers,
            illusion,
            requiem_line,
            ..
        } = self;
        // A dismember heals its holder by the bite's full damage, whatever
        // the target's resistance took off (Liquipedia, *Pudge*).
        if blow.effect == HitEffect::Dismember {
            heal_source(blow.source, blow.amount.health(), health, stats, modifiers);
        } else if let HitEffect::Requiem { heal_pct, line, .. } = blow.effect
            && heal_pct > 0
            && illusion.get(blow.target).is_none()
        {
            // A returning line heals its caster by the damage it was dealt with, once it is home
            // (Dota 7.42a, build 7029: 80 for rank 1's 80, with a Kaya and through a shield that
            // took all of it).
            let healed = landed.amount(DamageBasis::Raw).percent(heal_pct).health();
            match line {
                Some(line_entity) => {
                    if let Some(l) = requiem_line.get_mut(line_entity) {
                        l.healed += healed;
                    }
                }
                None => heal_source(blow.source, healed, health, stats, modifiers),
            }
        }
    }
}

/// Bristleback reduces damage from enemies striking his sides or rear, or those of his illusions
/// (Dota 7.42a, build 7029: a Dragon Slave from behind takes 291 off one, and 485 from the front).
fn bristleback_reduction(
    blow: Hit,
    abilities: &Table<crate::game::AbilityBook>,
    transform: &Table<Transform>,
) -> u8 {
    if let Some(src) = blow.source
        && let Some(src_pos) = transform.get(src).map(|t| t.pos)
        && let Some(tgt_t) = transform.get(blow.target)
        && src_pos != tgt_t.pos
        && let Some(book) = abilities.get(blow.target)
        && let Some(slot) = book
            .slots
            .iter()
            .find(|s| s.id == dotaoss_proto::AbilityId::BRISTLEBACK && s.level > 0)
    {
        let lvl = usize::from(slot.level - 1);
        let gap_from_rear = dotaoss_core::facing_gap(
            super::bristleback::opposite_facing(tgt_t.facing),
            dotaoss_core::facing_towards(tgt_t.pos, src_pos),
        );
        let key = if gap_from_rear <= super::bristleback::bristleback_back_half_brads() {
            Some(
                &dotaoss_core::heroes::bristleback::data::BRISTLEBACK_BRISTLEBACK_V
                    .back_damage_reduction,
            )
        } else if gap_from_rear <= super::bristleback::bristleback_side_half_brads() {
            Some(
                &dotaoss_core::heroes::bristleback::data::BRISTLEBACK_BRISTLEBACK_V
                    .side_damage_reduction,
            )
        } else {
            None
        };
        key.map_or(0, |k| {
            k.value
                .talented(lvl, |b| book.has_talent_key(b))
                .int()
                .clamp(0, 100) as u8
        })
    } else {
        0
    }
}

fn stone_gaze_damage_amp(
    blow: Hit,
    on_it: Option<&Modifiers>,
    abilities: &Table<crate::game::AbilityBook>,
) -> i32 {
    if blow.kind == DamageKind::Physical
        && !blow.removal
        && let Some((effect, src)) = on_it.and_then(|m| {
            m.active().find_map(|h| {
                let id = h.kind.effect_id();
                (id == dotaoss_proto::EffectId::STONE_GAZE_STONE)
                    .then_some(h.source)
                    .flatten()
                    .map(|src| (id, src))
            })
        })
    {
        abilities.get(src).map_or(35, |book| {
            let lvl = book
                .slots
                .iter()
                .find(|s| s.id == dotaoss_proto::AbilityId::STONE_GAZE)
                .map_or(0, |s| {
                    dotaoss_core::Rank::learned(s.level).map_or(0, dotaoss_core::Rank::index)
                });
            let lookup = |value: &dotaoss_core::Lv, rank: usize| {
                value.value.talented(rank, |key| book.has_talent_key(key))
            };
            let laying = dotaoss_core::Laying::new(lvl, &lookup);
            i32::from(World::effect_stat(effect, &laying).incoming_physical_damage_pct)
        })
    } else {
        0
    }
}

/// What Counter Helix's Scepter takes off the physical damage its victim deals Axe, its spells'
/// too (Dota 7.42a, build 7029: five stacks take Slithereen Crush from 205 to 82). It shares one
/// multiplier with Stone Gaze (build 6997).
fn counter_helix_damage_reduction(
    blow: Hit,
    modifiers: &crate::game::ModifierTable,
    stats: &Table<Stats>,
) -> i32 {
    if blow.kind != DamageKind::Physical || blow.removal {
        return 0;
    }
    let Some(attacker) = blow.source else {
        return 0;
    };
    let immune = stats.get(attacker).is_some_and(|stats| stats.spell_immune);
    modifiers
        .get(attacker)
        .and_then(|mods| {
            mods.working(immune).find_map(|held| match held.kind {
                ModifierKind::CounterHelixDamageReduction { stacks }
                    if held.source == Some(blow.target) =>
                {
                    Some(stacks)
                }
                _ => None,
            })
        })
        .map_or(0, |stacks| {
            i32::from(stacks) * rules::COUNTER_HELIX_SCEPTER_DAMAGE_REDUCTION_PCT
        })
}

/// Mana Shield drains mana before armor and resistance and stays active through Break.
#[allow(clippy::too_many_arguments)]
fn soak_mana_shield(
    blow: Hit,
    dealer: Dealer,
    on_it: Option<&Modifiers>,
    abilities: &Table<crate::game::AbilityBook>,
    mana: &mut Table<crate::game::Mana>,
    level: &Table<crate::game::Level>,
    illusion_taken_bp: Option<i32>,
    blocked_off: Damage,
) -> Damage {
    if !blow.removal
        && let Some(book) = abilities.get(blow.target)
        && book
            .slots
            .iter()
            .any(|s| s.id == dotaoss_proto::AbilityId::MANA_SHIELD && s.level > 0)
        && let Some(mp) = mana.get_mut(blow.target)
        && mp.mana > Fixed::ZERO
    {
        let ignores_incoming = blow.flags().contains(DamageFlags::IGNORE_INCOMING_AMP);
        let illusion_bp = illusion_taken_bp
            .filter(|&bp| bp > 0 && !ignores_incoming)
            .unwrap_or(rules::NOMINAL_BP);
        let pre_shield = dealer
            .attempt(blow, on_it)
            .subtract(blocked_off)
            .ratio(i64::from(illusion_bp), i64::from(rules::NOMINAL_BP));
        let abs_pct = MANA_SHIELD_V.absorption_pct.at(0).int().clamp(0, 100);
        let base_dpm_milli = MANA_SHIELD_V.damage_per_mana.at(0).0;
        let hero_lvl = i32::from(level.get(blow.target).map_or(1, |l| l.0.max(1)));
        let mut dpm_milli = base_dpm_milli + 100 * hero_lvl;
        if illusion_taken_bp.is_some() {
            let ill_pct = MANA_SHIELD_V.illusion_percentage.at(0).int().clamp(1, 100);
            dpm_milli = (dpm_milli * ill_pct / 100).max(1);
        }
        let available = Damage::fixed(mp.mana).ratio(i64::from(dpm_milli), 1000);
        let absorbed = pre_shield.percent(abs_pct).min(available);
        let divisor = i64::from(dpm_milli);
        let cost = (damage_raw(absorbed) * 1000 + divisor - 1) / divisor;
        mp.mana -= Fixed {
            raw: cost.min(i64::from(mp.mana.raw)) as i32,
        };
        absorbed.ratio(i64::from(rules::NOMINAL_BP), i64::from(illusion_bp))
    } else {
        Damage::ZERO
    }
}

/// What Grimstroke takes less of whoever carries his Ink Trail, in thousandths. It is one of his
/// incoming percentages (Dota 7.42a, build 7029): of 1000 pure at 15 % his Aphotic Shield absorbs
/// its 210 first and he loses 672, and his Blade Mail returns the same with a trail as without.
fn ink_trail_reduction(
    blow: Hit,
    modifiers: &crate::game::ModifierTable,
    level: &Table<crate::game::Level>,
    illusion: &Table<Illusion>,
) -> i32 {
    if blow.removal {
        return 0;
    }
    let Some(mods) = blow.source.and_then(|source| modifiers.get(source)) else {
        return 0;
    };
    let Some(trail) = mods.active().find(|held| {
        held.kind.effect_id() == dotaoss_proto::EffectId::INK_TRAIL_DEBUFF
            && (held.source == Some(blow.target)
                || held
                    .source
                    .and_then(|s| illusion.get(s))
                    .is_some_and(|il| il.owner() == blow.target))
    }) else {
        return 0;
    };
    if crate::game::modifier_suppressed_by_immunity(trail, crate::game::has_debuff_immunity(mods)) {
        return 0;
    }
    let level = i32::from(level.get(blow.target).map_or(1, |level| level.0.max(1)));
    50 + 5 * level
}

fn damage_immune(modifiers: Option<&crate::game::Modifiers>) -> bool {
    modifiers.is_some_and(|mods| {
        mods.active().any(|held| {
            matches!(
                held.kind,
                ModifierKind::StatMod { flags, .. } if flags.has(dotaoss_core::ModFlags::DAMAGE_IMMUNE)
            )
        })
    })
}

/// Takes the flat armor that a landing attack cuts off `target` before its own damage: `cut`, which
/// `on_it` holds since. An illusion has no flat armor to lose.
pub fn apply_hit_armor_cut(
    stat: &mut Stats,
    stats: &mut Table<Stats>,
    on_it: Option<&Modifiers>,
    target: Entity,
    cut: Fixed,
) {
    if cut == Fixed::ZERO || on_it.is_some_and(super::econ::wears_illusion) {
        return;
    }
    let mut raw = stat.armor_for_damage() - i64::from(cut.raw) * Stats::ARMOR_SUBUNITS;
    if let Some(floor) = stat.min_armor {
        raw = raw.max(i64::from(floor.raw) * Stats::ARMOR_SUBUNITS);
    }
    stat.set_armor_for_damage(raw);
    if let Some(current) = stats.get_mut(target) {
        current.set_armor_for_damage(raw);
    }
}

fn converged_armor(
    blow: Hit,
    stat: &Stats,
    shred: Option<ArmorShred>,
    on_it: Option<&Modifiers>,
) -> i64 {
    let mut armor = if blow.kind == DamageKind::Physical
        && matches!(
            blow.effect,
            HitEffect::Marksmanship
                | HitEffect::FrostArrows {
                    ignore_base_armor: true,
                    ..
                }
        ) {
        stat.armor_for_damage() - stat.base_armor_for_damage().max(0)
    } else {
        stat.armor_for_damage()
    };
    if blow.attack
        && blow.kind == DamageKind::Physical
        && armor > 0
        && let Some(shred) = shred
    {
        let shred_pct = shred.percent(on_it);
        if shred_pct > 0 {
            let keep = i64::from(100_i32.saturating_sub(i32::from(shred_pct.min(100))));
            armor = armor * keep / 100;
        }
    }
    if let Some(floor) = stat.min_armor {
        armor = armor.max(i64::from(floor.raw) * Stats::ARMOR_SUBUNITS);
    }
    armor
}

/// What the dealer's own state makes of a blow before it meets the target.
#[derive(Clone, Copy)]
struct Dealer {
    /// What Prickly adds, in thousandths of a percent.
    prickly_milli: i32,
    /// Its amplification, in basis points.
    amp_bp: i32,
}

impl Dealer {
    /// What it does to a blow, in the order it acts.
    fn steps(self) -> impl Iterator<Item = Step> {
        let prickly = (self.prickly_milli != 0).then(|| Step::Scale {
            numerator: 100_000 + i64::from(self.prickly_milli),
            denominator: 100_000,
        });
        let amplification =
            (self.amp_bp != rules::NOMINAL_BP).then(|| Step::basis_points(self.amp_bp));
        [prickly, amplification].into_iter().flatten()
    }

    fn amplify(self, damage: Damage) -> Damage {
        self.steps().fold(damage, |damage, step| step.apply(damage))
    }

    /// What it attempts with a blow, before the target takes anything off it: the
    /// [`Outcome::attempted`] the blow settles with.
    fn attempt(self, blow: Hit, on_it: Option<&Modifiers>) -> Damage {
        let proc = Damage::whole(blow.proc.map_or(0, |proc| proc.bonus_damage))
            .percent(blow.structure_class_pct().unwrap_or(100));
        self.amplify(stacked_damage(blow, on_it).saturating_add(proc))
    }
}

/// What the target defends a blow with, gathered before the blow settles.
struct Defense<'a> {
    shred: Option<ArmorShred>,
    guard: MagicGuard<'a>,
    /// The flat blocks before resistance: the attack's damage block, Dispersion and Mana Shield.
    blocked_off: Damage,
    reductions: HitReductions,
    wild_axes_amp_tenths: i32,
    illusion_taken_bp: Option<i32>,
    hero_attacker: bool,
    source_is_illusion: bool,
    target_is_structure: bool,
    /// Whether the blow goes elsewhere before any barrier meets it (Borrowed Time, Spiked Carapace).
    skip_barriers: bool,
    /// Whether the blow originates from a hostile (or sourceless) source.
    hostile: bool,
    frost_shields: [i32; 5],
    frost_shield_count: usize,
}

/// A blow settled up to the health.
struct Defended {
    outcome: Outcome,
    /// What lifesteal takes its share of: the mitigated blow before what an illusion takes extra.
    non_illusion: Damage,
    fire_shield: Option<Entity>,
    cloak_reduced: bool,
}

/// A blow's packet as its dealer made it, with the dealer's amplification and the flat blocks
/// before resistance as effects. A structure's attack composes its own: the block comes before
/// the attack's class against the structure, and Tidebringer's bonus after it.
fn packet_of(
    blow: Hit,
    dealer: Dealer,
    on_it: Option<&Modifiers>,
    defense: &Defense<'_>,
    effects: &mut Effects,
) -> Packet {
    let proc = Damage::whole(blow.proc.map_or(0, |proc| proc.bonus_damage));
    let Some(class_pct) = blow.structure_class_pct() else {
        for step in dealer.steps() {
            effects.push(Stage::Amplify, step);
        }
        if defense.blocked_off > Damage::ZERO {
            effects.push(Stage::FlatBlockPre, Step::Block(defense.blocked_off));
        }
        return Packet::new(stacked_damage(blow, on_it).saturating_add(proc), blow.kind);
    };
    let pre_class = raw_stacked_damage(blow, on_it).saturating_add(proc);
    let tide = Damage::whole(blow.tidebringer.map_or(0, |tide| tide.bonus_damage));
    let amount = dealer
        .amplify(pre_class)
        .subtract(defense.blocked_off)
        .percent(class_pct)
        .saturating_add(dealer.amplify(tide));
    Packet::new(amount, blow.kind)
}

/// Armor and magic resistance the target meets a blow with. Fling Me's partner takes its share
/// of what the primary victim settled already.
fn defender_of(
    blow: Hit,
    stat: &Stats,
    shred: Option<ArmorShred>,
    on_it: Option<&Modifiers>,
) -> Defender {
    if blow.effect == HitEffect::FlingShare {
        return Defender::BARE;
    }
    Defender {
        armor: converged_armor(blow, stat, shred, on_it),
        armor_subunits: Stats::ARMOR_SUBUNITS,
        // Dota 7.42: Debuff Immunity's magic resistance applies to all magical damage, including
        // spells whose control or delivery pierces Debuff Immunity.
        magic_resist: stat.magic_resist,
    }
}

/// What the target takes off or adds to the blow by a percentage. Dota 7.42a (build 7029) puts
/// three of them before the barriers: Retribution, Stone Gaze, and the weakness Counter Helix lays.
fn push_incoming(
    effects: &mut Effects,
    blow: Hit,
    stat: &Stats,
    on_it: Option<&Modifiers>,
    defense: &Defense<'_>,
) {
    if stat.glyph {
        effects.push(Stage::IncomingPct, Step::NULLIFY);
    } else {
        // COMB-01: illusions deal 40% (-60% penalty) attack damage to structures.
        if blow.attack && defense.source_is_illusion && defense.target_is_structure {
            effects.push(Stage::IncomingPct, Step::percent(40));
        }
        // OBJ-14: Backdoor Protection reduces all illusion damage by 75% (25% dealt).
        if on_it.is_some_and(|on_it| {
            on_it
                .active()
                .any(|held| held.kind == ModifierKind::BackdoorProtection)
        }) {
            let pct = if defense.source_is_illusion {
                rules::BACKDOOR_ILLUSION_ATTACK_DAMAGE_PCT
            } else {
                rules::BACKDOOR_DAMAGE_PCT
            };
            effects.push(Stage::IncomingPct, Step::percent(pct));
        }
    }
    if blow.kind == DamageKind::Magical && stat.magic_taken_pct != 0 {
        let pct = 100_i32.saturating_add(stat.magic_taken_pct);
        effects.push(Stage::IncomingPct, Step::percent(pct));
    }
    if blow.takes_spell_amp() && stat.spell_amp_taken_pct != 0 {
        let pct = 100_i32.saturating_add(stat.spell_amp_taken_pct);
        effects.push(Stage::IncomingPct, Step::percent(pct));
    }
    if blow.attack && blow.striker == Some(dotaoss_core::Striker::Illusion) {
        effects.push(
            Stage::IncomingPct,
            Step::basis_points(stat.illusion_attack_taken_bp),
        );
    }
    let reductions = &defense.reductions;
    for red_pct in [reductions.bulwark, reductions.bristleback] {
        if red_pct != 0 {
            effects.push(Stage::IncomingPct, Step::percent(100 - i32::from(red_pct)));
        }
    }
    if reductions.ink_trail != 0 {
        effects.push(
            Stage::IncomingPct,
            Step::Scale {
                numerator: i64::from(1000 - reductions.ink_trail),
                denominator: 1000,
            },
        );
    }
    if reductions.retribution > 0 && !blow.removal {
        effects.push(Stage::Resist, Step::percent(100 + reductions.retribution));
    }
    if reductions.physical_taken_pct != 0 {
        effects.push(
            Stage::Resist,
            Step::percent(100 + reductions.physical_taken_pct),
        );
    }
}

/// The incoming percentages of the shields that answer attacks: every Frost Shield (at most one a
/// Lich, so a handful at most), then Fire Shield, which spends a charge.
fn push_attack_shields(
    effects: &mut Effects,
    blow: Hit,
    modifiers: &mut crate::game::ModifierTable,
    defense: &Defense<'_>,
) -> Option<Entity> {
    if !blow.attack {
        return None;
    }
    modifiers.get(blow.target)?;
    for &incoming_pct in &defense.frost_shields[..defense.frost_shield_count] {
        effects.push(Stage::IncomingPct, Step::percent(100 + incoming_pct));
    }
    if !defense.hero_attacker || blow.removal || blow.category == Category::DamageBonus {
        return None;
    }
    let mods = modifiers.get_mut(blow.target)?;
    let idx = mods.iter().position(|h| {
        matches!(
            h.kind,
            ModifierKind::Stacks {
                effect: dotaoss_proto::EffectId::FIRE_SHIELD,
                stacks,
                ..
            } if stacks > 0
        ) && h.ticks_left != Some(0)
    })?;
    let absorb_pct = SHIELD_V.damage_absorb_pct.at(0).int();
    effects.push(Stage::IncomingPct, Step::percent(100 - absorb_pct));
    let caster = mods[idx].source.unwrap_or(blow.target);
    let mut depleted = false;
    if let ModifierKind::Stacks { ref mut stacks, .. } = mods[idx].kind {
        *stacks = stacks.saturating_sub(1);
        depleted = *stacks == 0;
    }
    if depleted {
        modifiers.remove_at(blow.target, idx);
    }
    Some(caster)
}

/// What a blow takes of a target's health before the special defenses, each effect at its
/// stage ([`Packet::mitigate`]).
fn damage_taken(
    blow: Hit,
    dealer: Dealer,
    stat: &Stats,
    modifiers: &mut crate::game::ModifierTable,
    mut defense: Defense<'_>,
    drained: &mut Vec<(PoolId, Fixed)>,
    triggers: &mut Vec<HitTrigger>,
) -> Defended {
    if blow.effect == HitEffect::PendulumRepayment {
        let exact = blow.amount;
        return Defended {
            outcome: Outcome {
                attempted: exact,
                resisted: exact,
                mitigated: exact,
                ..Outcome::default()
            },
            non_illusion: exact,
            fire_shield: None,
            cloak_reduced: false,
        };
    }
    let mut effects = Effects::new();
    let on_it = modifiers.get(blow.target);
    let packet = packet_of(blow, dealer, on_it, &defense, &mut effects);
    let defender = defender_of(blow, stat, defense.shred, on_it);
    if blow.kind == DamageKind::Magical && !blow.removal {
        let dealt = packet.before(Stage::Resist, defender, &effects);
        for (item, block) in defense.guard.blocks(dealt).into_iter().flatten() {
            effects.push(Stage::FlatBlockPre, Step::Block(block));
            triggers.push(HitTrigger::MagicBlock {
                item,
                carrier: blow.target,
                attacker: blow.source,
            });
        }
    }
    push_incoming(&mut effects, blow, stat, on_it, &defense);
    let fire_shield = push_attack_shields(&mut effects, blow, modifiers, &defense);
    if defense.wild_axes_amp_tenths != 0 {
        effects.push(
            Stage::IncomingPct,
            Step::Scale {
                numerator: 1000 + i64::from(defense.wild_axes_amp_tenths),
                denominator: 1000,
            },
        );
    }
    let past_barriers = defense.skip_barriers
        || blow
            .flags()
            .intersects(DamageFlags::HPLOSS.union(DamageFlags::IGNORES_BARRIERS));
    let has_post_illusion =
        !past_barriers && modifiers.has_post_illusion_barrier(blow.target, defense.hostile);
    let ignores_incoming = blow.flags().contains(DamageFlags::IGNORE_INCOMING_AMP);
    // The multiple of a blow an illusion takes, which its `damage_taken_bp` has in it.
    let illusion_bp = defense
        .illusion_taken_bp
        .filter(|&bp| bp > 0 && !ignores_incoming)
        .unwrap_or(rules::NOMINAL_BP);
    let pre = packet.before_barriers(defender, &effects);
    let soaked = if past_barriers {
        Soaked::nothing_of(pre.resisted)
    } else {
        absorb_barriers(
            modifiers,
            pre.resisted,
            blow,
            defense.hostile,
            illusion_bp,
            drained,
            triggers,
        )
    };
    let cloak_bp = super::visage::gravekeepers_cloak_bp(blow, modifiers, soaked.left);
    if !ignores_incoming {
        // Post-illusion barriers absorb of the blow so multiplied, and what that leaves is so
        // already.
        let applied_bp = if has_post_illusion {
            illusion_bp
        } else {
            rules::NOMINAL_BP
        };
        effects.push(
            Stage::IncomingPct,
            Step::Scale {
                numerator: stat.damage_taken_bp.saturating_add(cloak_bp).max(0).into(),
                denominator: applied_bp.into(),
            },
        );
    }
    let meat_shield = meat_shield_block(modifiers.get(blow.target));
    if meat_shield > Damage::ZERO {
        effects.push(Stage::FlatBlockPost, Step::Block(meat_shield));
    }
    let outcome = packet.after_barriers(pre, soaked, defender, &effects);
    let non_illusion = outcome
        .mitigated
        .ratio(i64::from(rules::NOMINAL_BP), i64::from(illusion_bp));
    Defended {
        outcome,
        non_illusion,
        fire_shield,
        cloak_reduced: !ignores_incoming && cloak_bp < 0,
    }
}

fn landed_health_loss(
    hp: Fixed,
    (attempted, taken): (Damage, Damage),
    stolen: Damage,
    spared: bool,
) -> HealthLoss {
    let lost = bite_share(hp, Fixed::from_int(taken.ceil()), spared);
    HealthLoss {
        lost,
        stolen,
        attempted,
        raw: taken,
    }
}

fn attacker_debuff_amp(stats: &Table<Stats>, source: Option<Entity>) -> i32 {
    source
        .and_then(|s| stats.get(s))
        .map_or(0, |st| st.debuff_amp_pct)
}

fn hit_debuff_amp(stats: &Table<Stats>, blow: &Hit) -> i32 {
    attacker_debuff_amp(stats, blow.source).saturating_add(i32::from(blow.reflect_debuff_amp_pct))
}

/// Puts on the struck what the blow lays ([`Hit::laid`]), each item's
/// modifier freshened if it is on already; nothing that spell immunity keeps
/// off, where the item's does not go through it. The armor taken off by what
/// was not on before.
fn lay(
    blow: Hit,
    struck: Struck<'_>,
    attacker_amp: i32,
    modifiers: &mut crate::game::ModifierTable,
    tick: u32,
) -> Fixed {
    if (blow.laid.mr_item.is_none() && blow.laid.items().next().is_none())
        || !modifiers.contains(blow.target)
    {
        return Fixed::ZERO;
    }
    let armor_cut = |modifiers: &crate::game::ModifierTable| {
        super::stats::effective_blight_armor_cut(
            modifiers
                .get(blow.target)
                .into_iter()
                .flat_map(|mods| mods.working(struck.stat.spell_immune)),
        )
    };
    let previous_cut = armor_cut(modifiers);
    if let Some(mr_item) = blow.laid.mr_item
        && let Some(laid) = dotaoss_core::item_def(mr_item).and_then(|def| def.on_attack)
        && laid.magic_resist_cut_pct > 0
        && laid.magic_resist_cut_effect.is_some()
        && struck.takes(laid)
    {
        let worn = modifiers
            .get(blow.target)
            .expect("target modifier entry guarded above")
            .active()
            .find_map(|held| match held.kind {
                ModifierKind::LaidMagicResist { item: had, potency } if had == mr_item => {
                    Some((potency, held.source))
                }
                _ => None,
            });
        let effectiveness =
            laid.building_effectiveness(struck.kind.is_some_and(|kind| kind_def(kind).structure));
        let incoming = ItemPotency::from_bp(
            effectiveness.scale(i32::from(blow.laid.potency.basis_points())) as u16,
        );
        let (potency, source) = merge_item_potency(worn, incoming, blow.source);
        let kind = ModifierKind::LaidMagicResist {
            item: mr_item,
            potency,
        };
        let ticks = resisted_with_amp(
            Some(struck.stat),
            kind,
            laid.magic_resist_cut_ticks,
            attacker_amp,
        );
        modifiers.put_raw(
            blow.target,
            Modifier::new(kind, source, Some(Inflictor::Item(mr_item)), Some(ticks)),
        );
    }
    for item in blow.laid.items() {
        let Some(laid) = dotaoss_core::item_def(item).and_then(|def| def.on_attack) else {
            continue;
        };
        if laid.ticks == 0 || !struck.takes(laid) {
            continue;
        }
        let worn = modifiers
            .get(blow.target)
            .expect("target modifier entry guarded above")
            .active()
            .find_map(|held| match held.kind {
                ModifierKind::Laid { since, potency, .. }
                    if crate::game::laid_replaces(held.kind.effect_id(), laid.effect) =>
                {
                    Some((since, potency, held.source))
                }
                _ => None,
            });
        let (potency, source) = merge_item_potency(
            worn.map(|(_, potency, src)| (potency, src)),
            blow.laid.potency,
            blow.source,
        );
        let kind = ModifierKind::Laid {
            item,
            since: worn.map_or(tick, |(since, _, _)| since),
            potency,
        };
        modifiers.put_raw(
            blow.target,
            Modifier::new(
                kind,
                source,
                Some(Inflictor::Item(item)),
                // One that beats holds the tick of its last beat too, so that beat lands before it
                // lifts: three beats in three seconds (Liquipedia, Orb of Venom: "resulting in 3
                // instances").
                Some(
                    resisted_with_amp(Some(struck.stat), kind, laid.ticks, attacker_amp)
                        + u32::from(laid.has_periodic_damage()),
                ),
            ),
        );
    }
    armor_cut(modifiers) - previous_cut
}

/// Dota 7.42a (build 6997): a weaker-potency on-attack hit preserves the stronger active potency
/// (and its source) while still refreshing the modifier duration; an equal or stronger hit adopts
/// the incoming potency and source and refreshes the duration.
fn merge_item_potency(
    worn: Option<(ItemPotency, Option<Entity>)>,
    incoming: ItemPotency,
    incoming_source: Option<Entity>,
) -> (ItemPotency, Option<Entity>) {
    match worn {
        Some((held, held_source)) if incoming < held => (held, held_source),
        _ => (incoming, incoming_source),
    }
}

/// What a blow lands on, for what an attack lays.
#[derive(Clone, Copy)]
struct Struck<'a> {
    stat: &'a Stats,
    kind: Option<UnitKind>,
    /// Whether it is of another side than the blow's dealer.
    foe: bool,
}

impl Struck<'_> {
    /// Whether what an attack passive lays lands on it. Under Dota 7.33+ Debuff Immunity,
    /// non-piercing attack debuffs still attach dormantly and linger past BKB expiry.
    fn takes(self, laid: dotaoss_core::OnAttack) -> bool {
        laid.takes(self.foe, self.kind)
    }
}

fn push_barrier_trigger(event: BarrierEvent, triggers: &mut Vec<HitTrigger>) {
    match event {
        BarrierEvent::SpentBubble(target) => triggers.push(HitTrigger::SpentBubble(target)),
        BarrierEvent::BarrierAbsorbed {
            target,
            effect,
            absorbed,
            reflected,
            depleted,
        } => triggers.push(HitTrigger::BarrierAbsorbed {
            target,
            effect,
            absorbed,
            reflected,
            depleted,
        }),
    }
}

impl World {
    pub fn drain_barriers(&mut self, target: Entity, damage: Damage) {
        self.sync_safety_bubble_pool(target);
        let mut triggers = Vec::new();
        let mut drained = Vec::new();
        let _ = self.modifiers.spend_barriers(
            BarrierSpend::Shatter(target),
            damage,
            &mut drained,
            &mut |event| push_barrier_trigger(event, &mut triggers),
        );
        if !drained.is_empty() {
            self.apply_pool_drains(&drained, false);
        }
        self.apply_hit_triggers(triggers);
        self.consume_depleted_kit_barriers(target);
    }
}

fn absorb_barriers(
    modifiers: &mut crate::game::ModifierTable,
    taken: Damage,
    blow: Hit,
    hostile: bool,
    illusion_bp: i32,
    drained: &mut Vec<(PoolId, Fixed)>,
    triggers: &mut Vec<HitTrigger>,
) -> Soaked {
    let spending = BarrierSpend::Hit {
        target: blow.target,
        kind: blow.kind,
        attack: blow.attack,
        reflected: blow.flags().intersects(DamageFlags::REFLECTION),
        hostile,
        illusion_bp,
    };
    modifiers.spend_barriers(spending, taken, drained, &mut |event| {
        push_barrier_trigger(event, triggers)
    })
}

/// The magic an attack's critical strike lands on top once the attack landed (Revenant's Brooch's
/// Phantom Critical): riding with the attack, no spell's and no attack of its own. It is the
/// critical strike's damage (the swing itself stays plain), so it is told as critical.
fn riding_magic(attack: &Hit, damage: i32, inflictor: Inflictor) -> Hit {
    Hit {
        spell: false,
        category: match inflictor {
            Inflictor::Item(_) => Category::Critical,
            Inflictor::Ability(_) | Inflictor::MapRule(_) => Category::Plain,
        },
        ..Hit::spell_damage(
            attack.source,
            dotaoss_core::Credit::from_inflictor(inflictor),
            attack.target,
            damage,
            DamageKind::Magical,
        )
    }
}

/// The damage a target's damage block takes off an attack's physical blow, before its armor
/// (Vanguard: "a 60% chance to block 50 damage from incoming attacks"; Dota 7.41, Tidehunter: a
/// damage block applies "to an incoming physical attack"), rolled on independent per-source PRD
/// sequences. It answers to an attack's own blow and to those of
/// [`Category::meets_damage_block`], excludes Ward-type attackers, and rolls nothing where the
/// target has no block.
#[allow(clippy::too_many_arguments)]
fn blocked_attack(
    blow: Hit,
    target: &Stats,
    stats: &Table<Stats>,
    on_target: Option<&Modifiers>,
    target_abilities: Option<&crate::game::AbilityBook>,
    kinds: &Table<UnitKind>,
    is_illusion: bool,
    is_spirit_bear: bool,
    rng: &MatchRng,
    prd: &mut Table<PrdBank>,
) -> i32 {
    let answers = blow.attack || blow.category.meets_damage_block();
    let from_ward = blow
        .source
        .and_then(|s| kinds.get(s))
        .is_some_and(|&k| kind_def(k).target_class == dotaoss_core::TargetClass::Ward);
    if !answers
        || from_ward
        || blow.kind != DamageKind::Physical
        || blow.effect == HitEffect::DoubleTrouble
    {
        return 0;
    }
    let catch_stacks = if is_illusion {
        0
    } else {
        on_target.map_or(0, |m| m.count_of(ModifierKind::leviathans_catch))
    };
    let (_, _, catch_block_bonus) = dotaoss_core::leviathans_catch_bonuses(catch_stacks);
    let mut blocks = target.damage_blocks;
    for held in on_target.into_iter().flat_map(|mods| mods.active()) {
        let Some(block) = crate::game::checked_item_modifier(held.kind)
            .and_then(|template| template.active_damage_block)
        else {
            continue;
        };
        let hp = held
            .source
            .and_then(|source| stats.get(source))
            .map_or(Fixed::ZERO, |stats| stats.max_hp);
        let curve = super::stats::StatCurve::of(held);
        let extra = i64::from(curve.health_factor(Fixed::ZERO, hp).raw)
            * i64::from(block.caster_max_hp_bp)
            / (i64::from(Fixed::ONE.raw) * i64::from(rules::NOMINAL_BP));
        let penalty = if kinds.get(blow.target) == Some(&UnitKind::Hero)
            && target.is_ranged(dotaoss_core::AttackForm::Missile)
        {
            block.ranged_penalty
        } else {
            0
        };
        let amount = block
            .flat
            .saturating_add(extra as i32)
            .saturating_sub(penalty);
        if amount > 0 {
            dotaoss_core::push_damage_block(
                &mut blocks,
                dotaoss_core::DamageBlock {
                    chance: Odds::ALWAYS,
                    amount,
                },
            );
        }
    }
    let item_block = roll_damage_block(blow.target, &blocks, catch_block_bonus, rng, prd);
    let kraken_level = if is_illusion {
        0
    } else {
        target_abilities.map_or(0, |book| {
            book.slots
                .iter()
                .find(|s| s.id == dotaoss_proto::AbilityId::KRAKEN_SHELL)
                .map_or(0, |s| s.level)
        })
    };
    let broken = on_target.is_some_and(crate::game::has_break);
    let kraken_block = if kraken_level > 0 && !broken {
        let active_boost = on_target.is_some_and(|m| {
            m.active().any(|h| {
                h.kind.effect_id() == dotaoss_proto::EffectId::TIDEHUNTER_KRAKEN_SHELL_BOOST
            })
        });
        let vs_creep = blow
            .source
            .and_then(|s| kinds.get(s))
            .is_some_and(|&k| k != UnitKind::Hero);
        dotaoss_core::kraken_shell_block(
            usize::from(kraken_level - 1),
            active_boost,
            vs_creep,
            catch_stacks,
        )
    } else {
        0
    };
    let innate = melee_hero_block(blow.target, target, kinds, is_spirit_bear, rng, prd);
    item_block.max(kraken_block).max(innate)
}

/// Innate block follows the defender's current attack form, including for illusions and Spirit Bear.
fn melee_hero_block(
    target_entity: Entity,
    target: &Stats,
    kinds: &Table<UnitKind>,
    is_spirit_bear: bool,
    rng: &MatchRng,
    prd: &mut Table<PrdBank>,
) -> i32 {
    let block = rules::MELEE_HERO_DAMAGE_BLOCK;
    let melee_hero = (kinds.get(target_entity) == Some(&UnitKind::Hero) || is_spirit_bear)
        && target.projectile_speed.is_none();
    if !melee_hero {
        return 0;
    }
    let bank = prd.get_or_insert_with(target_entity, Default::default);
    let stream = bank.get_or_insert_stream(crate::game::PrdStreamKey::InnateBlock, || {
        rng.for_unit(Purpose::ItemProc, wire_id(target_entity), 129)
    });
    if stream.below(Odds::WHOLE) < block.chance.get() {
        block.amount
    } else {
        0
    }
}

/// Rolls up to [`dotaoss_core::MAX_DAMAGE_BLOCKS`] carried/active damage-block sources in descending
/// `amount` order, each on its own independent PRD counter (`bank.block` for source 0,
/// `bank.extra_blocks` for sources 1+), applying the highest procced amount.
pub fn roll_damage_block(
    target_entity: Entity,
    blocks: &[Option<dotaoss_core::DamageBlock>; dotaoss_core::MAX_DAMAGE_BLOCKS],
    catch_block_bonus: i32,
    rng: &MatchRng,
    prd: &mut Table<PrdBank>,
) -> i32 {
    if blocks[0].is_none() {
        return 0;
    }
    let bank = prd.get_or_insert_with(target_entity, Default::default);
    for (idx, block) in blocks.iter().enumerate() {
        let Some(block) = block else {
            continue;
        };
        let source = if idx == 0 {
            bank.get_or_insert_prd(crate::game::PrdBankKey::Block, || {
                PseudoRandom::new(rng.for_unit(Purpose::ItemProc, wire_id(target_entity), 128))
            })
        } else {
            let stream_id = 130u8.saturating_add((idx - 1) as u8);
            bank.get_or_insert_prd(
                crate::game::PrdBankKey::ExtraBlock((idx - 1) as u16),
                || {
                    PseudoRandom::new(rng.for_unit(
                        Purpose::ItemProc,
                        wire_id(target_entity),
                        stream_id,
                    ))
                },
            )
        };
        if source.roll(block.chance) {
            return block.amount.max(0).saturating_add(catch_block_bonus);
        }
    }
    0
}

/// The disable of a conditional attack occurs before its combined damage instance.
fn apply_attack_proc(
    blow: Hit,
    proc: crate::game::AttackProc,
    _target: &Stats,
    kinds: &Table<UnitKind>,
    stats: &Table<Stats>,
    modifiers: &mut crate::game::ModifierTable,
) -> bool {
    let Some(modifier) = proc.modifier else {
        return false;
    };
    if kinds
        .get(blow.target)
        .is_some_and(|kind| kind_def(*kind).target_class == dotaoss_core::TargetClass::Ward)
    {
        return false;
    }
    let ticks = resisted_with_amp(
        stats.get(blow.target),
        modifier.kind,
        proc.ticks,
        hit_debuff_amp(stats, &blow),
    );
    modifiers.put_raw(
        blow.target,
        Modifier::from_delta(modifier, blow.source, Some(proc.inflictor), Some(ticks)),
    );
    true
}

/// The carried magic blocks of a blow's target, where they may answer to it.
struct MagicGuard<'a> {
    /// The target's Artifact Potency in percent, which a neutral artifact's block scales by.
    artifact_potency: i32,
    /// The target's inventory; absent where no block answers to the blow.
    bag: Option<&'a mut Inventory>,
    holder: Option<dotaoss_proto::SlotId>,
    /// The waits the target owes on kinds of items, those of copies it no longer carries too.
    waits: &'a [(dotaoss_proto::ItemId, u32)],
}

impl MagicGuard<'_> {
    /// Carried magic blocks that answer to a magical blow bringing `dealt` to the target's
    /// resistance: at most one inventory block (in the inventory proper, not muted, with no wait
    /// of its own or its kind left, whose least damage the blow reaches; spends a charge and is
    /// gone with its last while [`World::start_item_waits`] starts the wait) and, if the unblocked
    /// remainder still meets its minimum threshold, the carried neutral artifact block (such as
    /// Dandelion Amulet). The block comes off before magic resistance (Dota 7.42a, build 6997: 400
    /// magical against Infused Raindrops and 30.65 % resistance takes (400 - 120) × 0.6935 =
    /// 194.18).
    fn blocks(&mut self, dealt: Damage) -> [Option<(dotaoss_proto::ItemId, Damage)>; 2] {
        let mut out = [None; 2];
        let (holder, potency, waits) = (self.holder, self.artifact_potency, self.waits);
        let Some(bag) = self.bag.as_deref_mut() else {
            return out;
        };
        let ready = |stack: &crate::game::ItemStack, remaining: Damage| {
            let def = item_def(stack.id)?;
            let guard = def.magic_block?;
            let waits_as = def.wait_key.unwrap_or(def.id);
            let waits = stack.cooldown != 0 || waits.iter().any(|&(kind, _)| kind == waits_as);
            (stack.mute == 0 && !waits && remaining.floor() >= guard.min_damage)
                .then_some((def, guard.amount))
        };
        let mut remaining = dealt;
        for held in bag.slots.iter_mut().take(rules::INVENTORY_SLOTS) {
            let Some(stack) = held
                .as_mut()
                .filter(|stack| !super::gear::item_muted_for_foreign_owner(holder, stack))
            else {
                continue;
            };
            if let Some((def, amount)) = ready(stack, remaining) {
                stack.touched = true;
                stack.disassemble_until = 0;
                stack.spend_one();
                if def.charges > 0 && stack.charges == 0 {
                    *held = None;
                }
                let block = Damage::whole(amount);
                out[0] = Some((def.id, block));
                remaining = remaining.subtract(block);
                break;
            }
        }
        out[1] = bag.neutral.as_ref().and_then(|neutral| {
            let (def, amount) = ready(&neutral.artifact, remaining)?;
            let blocked = def.curio_value("magic_block", amount, potency);
            Some((def.id, Damage::whole(blocked)))
        });
        out
    }
}

/// The fixed amount what the target wears takes off every blow after the incoming percentages
/// (Flesh Heap's block).
fn meat_shield_block(on_it: Option<&Modifiers>) -> Damage {
    let block: i32 = on_it.map_or(0, |on_it| {
        on_it
            .active()
            .map(|held| match held.kind {
                ModifierKind::MeatShield { amount } => amount,
                _ => 0,
            })
            .sum()
    });
    Damage::whole(block)
}

fn damage_raw(amount: Damage) -> i64 {
    let whole = amount.floor();
    let fraction = amount.subtract(Damage::whole(whole)).health();
    (i64::from(whole) << Fixed::FRAC_BITS) + i64::from(fraction.raw)
}

fn delay_promise_damage(
    modifiers: &mut crate::game::ModifierTable,
    blow: Hit,
    amount: Damage,
) -> bool {
    if blow.removal || blow.effect == HitEffect::PromiseSettlement || amount == Damage::ZERO {
        return false;
    }
    let Some(ledger) = modifiers.promise_ledger(blow.target) else {
        return false;
    };
    let raw = damage_raw(amount);
    if blow.spares {
        ledger.nonlethal_damage = ledger.nonlethal_damage.saturating_add(raw);
    } else {
        ledger.lethal_damage = ledger.lethal_damage.saturating_add(raw);
        if blow.source.is_some() {
            ledger.attacker = blow.source;
            ledger.inflictor = blow.inflictor();
        }
    }
    true
}

/// Mends the source of a blow by the health it took, never past its maximum.
fn heal_source(
    source: Option<Entity>,
    amount: Fixed,
    health: &mut Table<Health>,
    stats: &Table<Stats>,
    modifiers: &mut crate::game::ModifierTable,
) {
    if let Some(source) = source.filter(|_| amount > Fixed::ZERO) {
        super::restoration::heal_from(Some(source), source, amount, None, stats, health, modifiers);
    }
}

/// True-RNG miss check for uphill attacks (25%, no PRD, never touches target evasion PRD).
fn true_rng_miss(attacker: Entity, odds: Odds, rng: &MatchRng, prd: &mut Table<PrdBank>) -> bool {
    if odds == Odds::NEVER {
        return false;
    }
    let bank = prd.get_or_insert_with(attacker, Default::default);
    let stream = bank.get_or_insert_stream(crate::game::PrdStreamKey::Uphill, || {
        rng.for_unit(Purpose::Evasion, wire_id(attacker), 2)
    });
    stream.below(Odds::WHOLE) < odds.get()
}

/// Attacker-side blind miss check, independent of target evasion PRD.
fn rolls_blind(attacker: Entity, odds: Odds, rng: &MatchRng, prd: &mut Table<PrdBank>) -> bool {
    let bank = prd.get_or_insert_with(attacker, Default::default);
    let chance = bank.get_or_insert_prd(crate::game::PrdBankKey::Blind, || {
        PseudoRandom::new(rng.for_unit(Purpose::Evasion, wire_id(attacker), 3))
    });
    chance.roll(odds)
}

/// Whether an attack at a target is evaded at `odds`, rolled on the target's own PRD sequence.
pub fn evades(target: Entity, odds: Odds, rng: &MatchRng, prd: &mut Table<PrdBank>) -> bool {
    if odds == Odds::NEVER {
        return false;
    }
    let bank = prd.get_or_insert_with(target, Default::default);
    let chance = bank.get_or_insert_prd(crate::game::PrdBankKey::Evasion, || {
        PseudoRandom::new(rng.for_unit(Purpose::Evasion, wire_id(target), 1))
    });
    chance.roll(odds)
}

/// Pre-mitigation damage including the current valid same-caster stack count:
/// a Shadowraze's stacks from earlier razes, a fountain's shot's own stacks
/// with the one it has just added.
fn raw_stacked_damage(blow: Hit, on_it: Option<&Modifiers>) -> Damage {
    let bonus = match blow.effect {
        HitEffect::FountainDamage { stack_damage } => {
            let stacks = on_it.map_or(0, Modifiers::fountain_damage_stacks);
            i32::try_from(stacks)
                .unwrap_or(i32::MAX)
                .saturating_mul(stack_damage)
        }
        HitEffect::Shadowraze { stack_damage, .. } => {
            assert_eq!(blow.kind, DamageKind::Magical);
            assert!(stack_damage > 0);
            assert!(
                stack_damage <= dotaoss_core::raze_stack_damage(dotaoss_core::EDDA_RANKS, true)
            );
            let caster = blow.source.expect("a Shadowraze hit has a caster");
            let stacks = on_it.map_or(0, |on_it| on_it.working_raze_stacks(caster));
            i32::from(stacks) * stack_damage
        }
        _ => return blow.amount,
    };
    blow.amount.saturating_add(Damage::whole(bonus))
}

fn stacked_damage(blow: Hit, on_it: Option<&Modifiers>) -> Damage {
    let damage = raw_stacked_damage(blow, on_it);
    if let Some(class_pct) = blow.structure_class_pct() {
        let tide = blow.tidebringer.map_or(0, |tide| tide.bonus_damage);
        damage
            .percent(class_pct)
            .saturating_add(Damage::whole(tide))
    } else {
        damage
    }
}

fn stack_wild_axes(
    blow: Hit,
    stat: &Stats,
    attacker_amp: i32,
    modifiers: &mut crate::game::ModifierTable,
) {
    if let HitEffect::WildAxes { amp, duration } = blow.effect
        && let Some(source) = blow.source
        && let Some(mods) = modifiers.get_mut(blow.target)
    {
        let mut modifier = super::beastmaster::wild_axes_stack(mods, source, amp, duration);
        let ticks = super::modifiers::resisted_with_amp(
            Some(stat),
            modifier.modifier.kind,
            duration,
            attacker_amp,
        );
        modifier.modifier.ticks_left = crate::game::OptTicks::some(ticks);
        modifier.modifier.set_ticks_total(ticks);
        modifiers.put_raw(blow.target, modifier);
    }
}

/// Applies a damaging hit's modifier to a surviving target.
fn apply_hit_effect(blow: Hit, stats: &Table<Stats>, modifiers: &mut crate::game::ModifierTable) {
    match blow.effect {
        HitEffect::Shadowraze { slow_pct, .. } => {
            assert_eq!(blow.kind, DamageKind::Magical);
            assert!(blow.amount > Damage::ZERO);
            let caster = blow.source.expect("a Shadowraze hit has a caster");
            let ticks = if slow_pct > 0 {
                resisted_with_amp(
                    stats.get(blow.target),
                    ModifierKind::Shadowraze {
                        stacks: 1,
                        slow_pct,
                    },
                    rules::RAZE_DEBUFF_TICKS,
                    hit_debuff_amp(stats, &blow),
                )
            } else {
                rules::RAZE_DEBUFF_TICKS
            };
            if let Some(on_it) = modifiers.get(blow.target) {
                let stacks = on_it.raze_stacks(caster).saturating_add(1);
                modifiers.put_raw(
                    blow.target,
                    Modifier::new(
                        ModifierKind::Shadowraze { stacks, slow_pct },
                        Some(caster),
                        blow.inflictor(),
                        Some(ticks),
                    ),
                );
            }
        }
        HitEffect::Requiem { level, fear, .. } => {
            frighten(blow, usize::from(level), fear, stats, modifiers);
        }
        HitEffect::Stun { ticks } => hold(blow, ModifierKind::Stunned, ticks, stats, modifiers),
        HitEffect::Root { ticks } => hold(blow, ModifierKind::Rooted, ticks, stats, modifiers),
        _ => {}
    }
}

/// Lays a requiem line's fear, slow and torn magic resistance on what it
/// burnt: the first line of a requiem its hold, each further one its share, each shortened by
/// the target's status resistance. A requiem that tears no resistance (7.42's) lays none.
fn frighten(
    blow: Hit,
    level: usize,
    fear: Fear,
    stats: &Table<Stats>,
    modifiers: &mut crate::game::ModifierTable,
) {
    assert_eq!(blow.kind, DamageKind::Magical);
    assert!(level < rules::REQUIEM_SLOW_PCT.len());
    assert!(fear.line > 0);
    assert!(fear.first >= fear.line);
    assert!(fear.most >= fear.first);
    if modifiers.get_mut(blow.target).is_none() {
        return;
    };
    let attacker_amp = hit_debuff_amp(stats, &blow);
    for kind in World::requiem_holds(level, fear.tear_pct) {
        let held = modifiers
            .get(blow.target)
            .expect("target modifier entry guarded above")
            .held_ticks(kind.kind, blow.source);
        let share = if held == 0 { fear.first } else { fear.line };
        let ticks = resisted_with_amp(stats.get(blow.target), kind.kind, share, attacker_amp);
        modifiers.put_raw(
            blow.target,
            Modifier::from_delta(
                kind,
                blow.source,
                blow.inflictor(),
                Some(held.saturating_add(ticks).min(fear.most)),
            ),
        );
    }
}

/// Lays a disable on what a blow struck, shortened by its status resistance.
fn hold(
    blow: Hit,
    kind: ModifierKind,
    ticks: u32,
    stats: &Table<Stats>,
    modifiers: &mut crate::game::ModifierTable,
) {
    let ticks = resisted_with_amp(
        stats.get(blow.target),
        kind,
        ticks,
        hit_debuff_amp(stats, &blow),
    );
    modifiers.put_raw(
        blow.target,
        Modifier::new(kind, blow.source, blow.inflictor(), Some(ticks)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::soak_capacity;
    use dotaoss_core::BarrierKind;

    #[test]
    fn fractional_damage_rounds_up_health_loss_and_reports_the_same() {
        let target = World::new(&crate::game::systems::kit_calls::STUB_KITS).spawn();
        let hit = Hit::spell_damage(
            None,
            dotaoss_core::Credit::World,
            target,
            25,
            DamageKind::Magical,
        );
        // Frostbite deals 25 per beat. With 27% resistance, each beat is 18.25 -> 19 whole HP.
        let taken = stacked_damage(hit, None).mitigate(DamageKind::Magical, Fixed::ZERO, 2700);
        let start = Fixed::from_int(300);
        let mut hp = start;
        for beat in 1..=12 {
            let loss = landed_health_loss(hp, (taken, taken), Damage::ZERO, false);
            assert_eq!(
                Damage::fixed(loss.lost).ceil(),
                19,
                "damage reported for beat {beat}"
            );
            assert_eq!(loss.lost, Fixed::from_int(19));
            hp -= loss.lost;
        }
        assert_eq!(start - hp, Fixed::from_int(228), "total health lost");
    }

    #[test]
    fn structure_attack_rounds_once_after_class_and_armor() {
        let target = World::new(&crate::game::systems::kit_calls::STUB_KITS).spawn();
        let mut blow = Hit::spell_damage(
            None,
            dotaoss_core::Credit::World,
            target,
            7,
            DamageKind::Physical,
        )
        .unamplified()
        .with_effect(HitEffect::CreepBuildingAttack { class_pct: 70 });
        blow.attack = true;
        let taken =
            stacked_damage(blow, None).mitigate(DamageKind::Physical, Fixed::from_int(10), 0);
        let loss = landed_health_loss(Fixed::from_int(100), (taken, taken), taken, false);
        assert_eq!(Damage::fixed(loss.lost).ceil(), 4, "ceil(7 × 0.7 ÷ 1.6)");
        assert_eq!(loss.lost, Fixed::from_int(4));
    }

    #[test]
    fn structure_rounding_keeps_other_attack_effects() {
        let target = World::new(&crate::game::systems::kit_calls::STUB_KITS).spawn();
        let mut hit = Hit::spell_damage(
            None,
            dotaoss_core::Credit::World,
            target,
            7,
            DamageKind::Physical,
        )
        .unamplified()
        .with_effect(HitEffect::Marksmanship);
        hit.laid.structure_class_pct = Some(70);
        let taken =
            stacked_damage(hit, None).mitigate(DamageKind::Physical, Fixed::from_int(10), 0);
        let loss = landed_health_loss(Fixed::from_int(100), (taken, taken), taken, false);
        assert_eq!(Damage::fixed(loss.lost).ceil(), 4);
        assert_eq!(hit.effect, HitEffect::Marksmanship);
    }

    #[test]
    fn fractional_barrier_spend_keeps_the_capacity_between_hits() {
        let mut whole = 20;
        let mut fraction = 0;
        let hit = Damage::fixed(Fixed::from_ratio(39, 4));
        assert_eq!(soak_capacity(&mut whole, &mut fraction, hit), hit);
        assert_eq!(soak_capacity(&mut whole, &mut fraction, hit), hit);
        assert_eq!(
            soak_capacity(&mut whole, &mut fraction, Damage::whole(1)),
            Damage::fixed(Fixed::from_ratio(1, 2)),
        );
        assert_eq!((whole, fraction), (0, 0));
    }

    #[test]
    fn typed_barriers_spend_before_universal_barriers_in_either_insertion_order() {
        for (kind, typed) in [
            (DamageKind::Physical, BarrierKind::Physical),
            (DamageKind::Magical, BarrierKind::Magical),
        ] {
            for order in [[BarrierKind::All, typed], [typed, BarrierKind::All]] {
                let mut world = World::new(&crate::game::systems::kit_calls::STUB_KITS);
                let target = world.spawn();
                world.modifiers.insert(target, Modifiers::default());
                for tier in order {
                    let effect = if tier == typed {
                        EffectId(1)
                    } else {
                        EffectId(2)
                    };
                    world.modifiers.put_raw(
                        target,
                        Modifier::new(
                            ModifierKind::Barrier {
                                effect,
                                kind: tier,
                                remaining: 100,
                                dispel: dotaoss_core::Dispel::No,
                            },
                            None,
                            None,
                            Some(100),
                        ),
                    );
                }
                let blow = Hit::spell_damage(None, dotaoss_core::Credit::World, target, 125, kind)
                    .unamplified();
                let mut triggers = Vec::new();
                let mut drained = Vec::new();
                assert_eq!(
                    absorb_barriers(
                        &mut world.modifiers,
                        Damage::whole(125),
                        blow,
                        true,
                        rules::NOMINAL_BP,
                        &mut drained,
                        &mut triggers,
                    )
                    .left,
                    Damage::ZERO
                );
                world.modifiers.assert_payload_accounting();
                let capacities: Vec<_> = world
                    .modifiers
                    .get(target)
                    .expect("barrier row")
                    .active()
                    .filter_map(|held| match held.kind {
                        ModifierKind::Barrier {
                            kind, remaining, ..
                        } => Some((kind, remaining)),
                        _ => None,
                    })
                    .collect();
                assert_eq!(capacities, [(BarrierKind::All, 75)]);
            }
        }
    }

    #[test]
    fn physical_attack_barrier_absorbs_attacks_lets_physical_spells_through_and_keeps_fifo() {
        let mut world = World::new(&crate::game::systems::kit_calls::STUB_KITS);
        let target = world.spawn();
        world.modifiers.insert(target, Modifiers::default());
        let make_barrier = |effect, kind, remaining| {
            Modifier::new(
                ModifierKind::Barrier {
                    effect,
                    kind,
                    remaining,
                    dispel: dotaoss_core::Dispel::No,
                },
                None,
                None,
                Some(100),
            )
        };
        world.modifiers.put_raw(
            target,
            make_barrier(EffectId(1), BarrierKind::PhysicalAttack, 100),
        );
        world
            .modifiers
            .put_raw(target, make_barrier(EffectId(2), BarrierKind::All, 100));

        // Physical spell bypasses PhysicalAttack and spends the universal barrier instead.
        let spell = Hit::spell_damage(
            None,
            dotaoss_core::Credit::World,
            target,
            60,
            DamageKind::Physical,
        )
        .unamplified();
        let mut triggers = Vec::new();
        let mut drained = Vec::new();
        assert_eq!(
            absorb_barriers(
                &mut world.modifiers,
                Damage::whole(60),
                spell,
                true,
                rules::NOMINAL_BP,
                &mut drained,
                &mut triggers,
            )
            .left,
            Damage::ZERO
        );
        world.modifiers.assert_payload_accounting();
        let after_spell: Vec<_> = world
            .modifiers
            .get(target)
            .expect("barrier row")
            .active()
            .filter_map(|held| match held.kind {
                ModifierKind::Barrier {
                    kind, remaining, ..
                } => Some((kind, remaining)),
                _ => None,
            })
            .collect();
        assert_eq!(
            after_spell,
            [(BarrierKind::PhysicalAttack, 100), (BarrierKind::All, 40)]
        );

        // Physical attack spends PhysicalAttack before All.
        let mut attack = spell;
        attack.attack = true;
        attack.spell = false;
        assert_eq!(
            absorb_barriers(
                &mut world.modifiers,
                Damage::whole(120),
                attack,
                true,
                rules::NOMINAL_BP,
                &mut drained,
                &mut triggers,
            )
            .left,
            Damage::ZERO
        );
        world.modifiers.assert_payload_accounting();
        let after_attack: Vec<_> = world
            .modifiers
            .get(target)
            .expect("barrier row")
            .active()
            .filter_map(|held| match held.kind {
                ModifierKind::Barrier {
                    kind, remaining, ..
                } => Some((kind, remaining)),
                _ => None,
            })
            .collect();
        assert_eq!(after_attack, [(BarrierKind::All, 20)]);
    }
}
