//! What a neutral's passives do on its own attacks: chances rolled at the
//! attack point, and what a blow that landed leaves on its target.

use dotaoss_core::{
    AttackClass, AttackMoment, ItemPotency, MAX_ITEM_STRIKES, ModifierKind, NeutralAbility, Odds,
    ProcTargets, Spell, Strike, ability_cooldown, at_level, carried_strikes, class_pct_between,
    item_def, kind_def, laid_wait_from, rules, ticks_of_ms,
};
use dotaoss_proto::{AbilityId, DamageKind, Fixed, Inflictor, ItemId, UnitKind, Vec2};

use super::cadence::{beats, period_of};
use crate::game::area_scratch::AreaTargets;
use crate::game::specialist::AttackPrd;
use crate::game::{
    AttackShare, Category, Entity, Hit, HitEffect, Laid, Landed, Modifier, Orphan, PrdBankKey,
    Radius, Rider, RiderKind, Riders, Stats, World,
};

use super::actions::Swing;
use super::modifiers::resisted_ticks;
use dotaoss_core::heroes::brewmaster::data::BREWMASTER_DRUNKEN_BRAWLER_V;
use dotaoss_core::heroes::chaos_knight::data::CHAOS_KNIGHT_CHAOS_STRIKE_V as CHAOS_STRIKE_V;
use dotaoss_core::heroes::dawnbreaker::data::DAWNBREAKER_LUMINOSITY_V as LUMINOSITY_V;
use dotaoss_core::heroes::juggernaut::data::JUGGERNAUT_BLADE_DANCE_V as BLADE_DANCE_V;
use dotaoss_core::heroes::legion_commander::data::LEGION_COMMANDER_MOMENT_OF_COURAGE_V;
use dotaoss_core::heroes::lina::data::LINA_SLOW_BURN_V as SLOW_BURN_V;
use dotaoss_core::heroes::lycan::data::LYCAN_SHAPESHIFT_V;
use dotaoss_core::heroes::phantom_assassin::data::PHANTOM_ASSASSIN_COUP_DE_GRACE_V as COUP_V;
use dotaoss_core::heroes::wraith_king::data::SKELETON_KING_MORTAL_STRIKE_V as MORTAL_STRIKE_V;

/// Parameters for an instant or auxiliary attack routed through [`World::perform_instant_attack`].
#[derive(Clone, Copy, Debug)]
pub struct InstantAttackSpec {
    pub attacker: Entity,
    pub target: Entity,
    /// Explicit non-default attribution for this instant attack.
    pub credit: dotaoss_core::Credit,
    /// When `true`, rolls attack modifiers (`boost_of`: crit/bash/chain/accuracy, `laid_by`:
    /// Desolator/Diffusal/Skadi/etc., and `roll_pierces`: MKB/Javelin). When `false`, deals plain
    /// attack damage without rolling on-hit item modifiers (e.g. Flak Cannon secondary shots).
    pub proc_modifiers: bool,
    /// When `true`, the attack ignores evasion/blind/uphill miss (`pierces = true`).
    pub true_strike: bool,
    /// Whether the attack can miss via evasion/blind/uphill (`false` forces true strike).
    pub can_miss: bool,
    /// Whether a granted attack still needs the attacker's permission to swing.
    pub requires_attack_permission: bool,
    /// An exact source amount for repeated attacks, before the remaining multipliers.
    pub fixed_damage_override: Option<dotaoss_core::Damage>,
    /// Optional explicit base damage (before `bonus_flat_damage`, `damage_scale_bp`, crit, and
    /// attack-class scaling). When `None`, uses `stats.damage` (plus `roll_damage` if enabled).
    pub damage_override: Option<i32>,
    /// Whether to add `self.roll_damage(stats.damage_spread, stats.roll_count)` when
    /// `damage_override` is `None`.
    pub roll_damage: bool,
    /// Flat bonus damage added to the base damage before scaling, crit, and attack-class scaling.
    pub bonus_flat_damage: i32,
    /// Flat bonus damage added AFTER `damage_scale_bp` and BEFORE crit (e.g. Hoodwink Acorn Shot).
    pub post_scale_bonus_damage: i32,
    /// Damage multiplier in basis points (`rules::NOMINAL_BP` = 10_000 = 100%).
    pub damage_scale_bp: u16,
    /// Optional guaranteed minimum critical strike percentage (e.g., God's Rebuke `160..345%`).
    /// Resolved against rolled crits via Dota's highest-crit rule (never double-multiplied).
    pub min_crit_pct: u16,
    /// Flat bonus damage no critical strike multiplies (e.g. Boundless Strike, God's Rebuke).
    pub after_crit_bonus_damage: i32,
    /// Optional item potency override (defaults to `backstab_potency(item_potency)`).
    pub item_potency: Option<ItemPotency>,
    /// When `Some(speed)`, launches a ranged projectile at `speed`; when `None`, delivers the hit
    /// immediately via `strike_home`.
    pub projectile_speed: Option<Fixed>,
    pub projectile_origin: Option<Vec2>,
    pub no_cleave: bool,
    pub no_crit: bool,
    /// Whether this instant attack breaks attack-breaking invisibility (`reveal_from_attack`).
    pub reveal_attacker: bool,
    /// Whether this instant attack comes from Phantom Assassin's Stifling Dagger (uses
    /// `dagger_crit_chance` for Coup de Grace).
    pub is_dagger: bool,
    /// Suppresses attack lifesteal on this instant attack (e.g. Flak Cannon secondary shots).
    pub no_lifesteal: bool,
    /// Optional attack-carried [`HitEffect`] (e.g. `HitEffect::DoubleTrouble` to ignore Damage Block).
    pub hit_effect: HitEffect,
}

impl InstantAttackSpec {
    /// Full instant attack with attack modifiers enabled (crit, bash, lifesteal, MKB, Diffusal,
    /// Desolator, Skadi, Maelstrom) and explicit [`dotaoss_core::Credit`].
    pub const fn with_procs(
        attacker: Entity,
        target: Entity,
        credit: dotaoss_core::Credit,
    ) -> Self {
        Self {
            attacker,
            target,
            credit,
            proc_modifiers: true,
            true_strike: false,
            can_miss: true,
            requires_attack_permission: false,
            fixed_damage_override: None,
            damage_override: None,
            roll_damage: false,
            bonus_flat_damage: 0,
            post_scale_bonus_damage: 0,
            damage_scale_bp: rules::NOMINAL_BP as u16,
            min_crit_pct: 0,
            after_crit_bonus_damage: 0,
            item_potency: None,
            projectile_speed: None,
            projectile_origin: None,
            no_cleave: false,
            no_crit: false,
            reveal_attacker: false,
            is_dagger: false,
            no_lifesteal: false,
            hit_effect: HitEffect::None,
        }
    }

    /// Plain instant attack without attack modifiers (no crit, bash, chain, pierces, or on-hit
    /// item debuffs) and explicit [`dotaoss_core::Credit`].
    pub const fn plain(attacker: Entity, target: Entity, credit: dotaoss_core::Credit) -> Self {
        Self {
            proc_modifiers: false,
            no_lifesteal: true,
            ..Self::with_procs(attacker, target, credit)
        }
    }
}

/// What an attack takes from the moment its windup starts. One broken off loses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, crate::engine::StateHash, crate::engine::Specimen)]
pub struct AttackWindup {
    pub target: Entity,
    /// Whether the attacker qualified to Petrify; absent for one that never does.
    pub petrify: Option<bool>,
    /// The critical strikes of a swing that could spend an item's, resolved as it began.
    pub crits: Option<SwingCrits>,
}

impl AttackWindup {
    pub const fn plain(target: Entity) -> Self {
        Self {
            target,
            petrify: None,
            crits: None,
        }
    }
}

/// How the critical strikes of a swing came out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, crate::engine::StateHash, crate::engine::Specimen)]
pub struct SwingCrits {
    pub crit_pct: i32,
    pub critical: bool,
    pub crit_item: Option<ItemId>,
    pub chaos_strike: bool,
    pub phantom: Option<(i32, ItemId)>,
    /// Whether it is the one a Mark of Death gives, which the attack uses up as it is let go.
    pub of_mark: bool,
}

#[derive(Clone, Copy)]
struct AttackReactionPolicy {
    /// The passive that reacts, for one a Break may keep from it.
    passive: Option<AbilityId>,
    living_source: bool,
    living_target: bool,
    combat_target: bool,
}

const WITCHCRAFT: AttackReactionPolicy = AttackReactionPolicy {
    passive: Some(AbilityId::WITCHCRAFT),
    living_source: true,
    living_target: false,
    combat_target: false,
};
const FEAST: AttackReactionPolicy = AttackReactionPolicy {
    passive: Some(AbilityId::MIDNIGHT_FEAST),
    ..WITCHCRAFT
};
const HAMMER: AttackReactionPolicy = AttackReactionPolicy {
    passive: Some(AbilityId::HAMMER_OF_PURITY),
    living_source: false,
    living_target: true,
    combat_target: true,
};
const TAG_TEAM: AttackReactionPolicy = AttackReactionPolicy {
    passive: None,
    ..HAMMER
};

/// What a unit's passives add to one swing, rolled at its attack point.
#[derive(Clone, Copy)]
pub struct Boost {
    /// The percent of its damage the swing deals: 100 for a plain one.
    pub crit_pct: i32,
    /// Whether the roll that set [`Boost::crit_pct`] was a critical strike's: told by the roll
    /// itself, so that a multiplier of 100 or a source of another kind is no different.
    pub critical: bool,
    /// The item whose physical critical strike won on this swing, if any.
    pub crit_item: Option<ItemId>,
    /// True only when Chaos Knight's Chaos Strike was the winning critical strike.
    pub chaos_strike: bool,
    /// A critical strike landed as magic on top of the swing: the percent of its damage, and the
    /// item (Revenant's Brooch).
    pub phantom: Option<(i32, ItemId)>,
    /// The item whose chain lightning the swing lets loose where it lands.
    pub chain: Option<ItemId>,
    /// The split shot the swing throws besides itself.
    pub split: Option<SplitShot>,
    /// Whether the swing goes through evasion for an accuracy aura's sake (a chain lightning
    /// that went off takes it through too: [`Boost::chain`]).
    pub accurate: bool,
    pub proc: Option<crate::game::AttackProc>,
    /// Bonus physical damage from Drow Ranger's Marksmanship proc.
    pub marksmanship_bonus: i32,
    /// Whether this swing pierces the target's positive base armor (Drow Marksmanship).
    pub ignore_base_armor: bool,
}

impl Boost {
    const PLAIN: Self = Self {
        crit_pct: 100,
        critical: false,
        crit_item: None,
        chaos_strike: false,
        phantom: None,
        chain: None,
        split: None,
        accurate: false,
        proc: None,
        marksmanship_bonus: 0,
        ignore_base_armor: false,
    };

    const fn crits(&self, of_mark: bool) -> SwingCrits {
        SwingCrits {
            crit_pct: self.crit_pct,
            critical: self.critical,
            crit_item: self.crit_item,
            chaos_strike: self.chaos_strike,
            phantom: self.phantom,
            of_mark,
        }
    }

    /// A swing with the critical strikes it was begun with, or the one `forced` on it if that is
    /// the stronger.
    const fn begun_with(crits: SwingCrits, forced: i32) -> Self {
        let begun = Self {
            crit_pct: crits.crit_pct,
            critical: crits.critical,
            crit_item: crits.crit_item,
            chaos_strike: crits.chaos_strike,
            phantom: crits.phantom,
            ..Self::PLAIN
        };
        if forced > begun.crit_pct {
            Self {
                crit_pct: forced,
                critical: true,
                ..Self::PLAIN
            }
        } else {
            begun
        }
    }
}

/// A split shot that went off on a swing: [`Strike::Split`]'s numbers.
#[derive(Clone, Copy)]
pub struct SplitShot {
    pub inflictor: Inflictor,
    pub count: u8,
    pub range_bonus: i32,
    pub angle: i32,
    pub base_damage: i32,
    pub pct: i32,
}

/// Where a strike comes from, which keeps its rolls and its wait: a neutral's passive in an
/// ability slot, or an item carried in an inventory slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Ability {
        slot: usize,
        ability: NeutralAbility,
        level: u8,
    },
    Item {
        slot: usize,
        /// Which of the item's strikes.
        index: usize,
        item: ItemId,
    },
}

/// Where the items' strikes keep their rolls among a unit's chance procs: past every ability
/// slot, [`MAX_ITEM_STRIKES`] places to each carried slot (inventory proper plus the neutral slot).
const ITEM_PLACE: usize = 64;
const CARRIED_STRIKE_SLOTS: usize = rules::INVENTORY_SLOTS + 1;
const _: () = assert!(ITEM_PLACE + CARRIED_STRIKE_SLOTS * MAX_ITEM_STRIKES <= u8::MAX as usize);

const fn carried_prd_slot(slot: usize) -> usize {
    if slot == dotaoss_proto::NEUTRAL_SLOT {
        rules::INVENTORY_SLOTS
    } else {
        slot
    }
}

impl Origin {
    /// Its place among the unit's chance procs, which keys its sequence.
    const fn place(self) -> usize {
        match self {
            Origin::Ability { slot, .. } => slot,
            Origin::Item { slot, index, .. } => {
                ITEM_PLACE + carried_prd_slot(slot) * MAX_ITEM_STRIKES + index
            }
        }
    }

    /// The level its numbers are read at: an item's have one.
    const fn level(self) -> u8 {
        match self {
            Origin::Ability { level, .. } => level,
            Origin::Item { .. } => 1,
        }
    }

    /// What the damage and the modifiers it deals are laid to.
    fn inflictor(self) -> Inflictor {
        match self {
            Origin::Ability { ability, .. } => Inflictor::Ability(ability.id()),
            Origin::Item { item, .. } => Inflictor::Item(item),
        }
    }
}

/// One strike a unit holds, and where it comes from.
#[derive(Clone, Copy)]
struct Source {
    origin: Origin,
    strike: Strike,
}

impl Source {
    /// Whether it is an item's critical strike the item waits after (Imp Claw's). A swing takes it
    /// as it begins, and it is its carrier's own: no illusion has it (Dota 7.42a, build 7029).
    fn waits_to_crit(self) -> bool {
        matches!(self.strike, Strike::Crit { .. })
            && matches!(self.origin, Origin::Item { item, .. }
                if item_def(item).is_some_and(|def| def.cooldown > 0))
    }
}

struct SourceList {
    buf: [Option<Source>; 24],
    len: u8,
}

impl SourceList {
    const fn new() -> Self {
        Self {
            buf: [None; 24],
            len: 0,
        }
    }
    fn push(&mut self, source: Source) {
        if usize::from(self.len) < self.buf.len() {
            self.buf[usize::from(self.len)] = Some(source);
            self.len += 1;
        }
    }
    fn iter(&self) -> impl Iterator<Item = Source> + '_ {
        self.buf[..usize::from(self.len)].iter().flatten().copied()
    }
    fn get(&self, idx: u8) -> Source {
        self.buf[usize::from(idx)].expect("valid source index")
    }
    fn without(&self, turned_down: impl Fn(Source) -> bool) -> Self {
        let mut kept = Self::new();
        for source in self.iter().filter(|&source| !turned_down(source)) {
            kept.push(source);
        }
        kept
    }
}

#[derive(Clone, Copy)]
enum CritOrigin {
    Source(u8, i32, i32, bool),
    /// One the attack brings itself (Walrus Punch).
    Forced(i32),
    Guaranteed(i32),
    HeroPrd(usize, u8, i32),
    DrunkenBrawler,
    MarkOfDeath(i32),
    ChaosStrike,
    Luminosity,
}

/// Zero-allocation stack pool of `(strength, place, origin)` crit candidates for one attack.
struct CritPool {
    buf: [Option<(i32, usize, CritOrigin)>; 16],
    len: u8,
}

impl CritPool {
    const fn new() -> Self {
        Self {
            buf: [None; 16],
            len: 0,
        }
    }
    fn push(&mut self, strength: i32, place: usize, origin: CritOrigin) {
        if usize::from(self.len) < self.buf.len() {
            self.buf[usize::from(self.len)] = Some((strength, place, origin));
            self.len += 1;
        }
    }
    fn sorted_mut(&mut self) -> &mut [Option<(i32, usize, CritOrigin)>] {
        let slice = &mut self.buf[..usize::from(self.len)];
        slice.sort_unstable_by_key(|c| {
            let (strength, place, _) = c.expect("filled");
            (std::cmp::Reverse(strength), place)
        });
        slice
    }
}

/// Of several strikes of one kind that do not stack, the one that counts: the largest `worth`,
/// then the first place.
fn strongest(
    sources: &SourceList,
    worth: impl Fn(Strike, u8) -> Option<i32>,
) -> Option<(Source, i32)> {
    sources
        .iter()
        .filter_map(|source| Some((source, worth(source.strike, source.origin.level())?)))
        .min_by_key(|(source, worth)| (std::cmp::Reverse(*worth), source.origin.place()))
}

/// One strike of one unit, aimed at what its blow landed on.
#[derive(Clone, Copy)]
struct Proc {
    by: Entity,
    on: Entity,
    slot: usize,
    ability: NeutralAbility,
    level: u8,
}

impl Proc {
    /// The passive, as what it does names it.
    fn inflictor(self) -> Option<Inflictor> {
        Some(Inflictor::Ability(self.ability.id()))
    }
}

/// A cleave's trapezoid: it opens at the attacker towards the struck, `start_radius` to either
/// side of its axis there and `end_radius` at `distance` along it.
struct Cone {
    from: Vec2,
    towards: Vec2,
    start_radius: Fixed,
    end_radius: Fixed,
    distance: Fixed,
}

impl Cone {
    /// Whether a spot lies within it.
    fn holds(&self, at: Vec2) -> bool {
        let axis = self.towards - self.from;
        let length = dotaoss_core::isqrt64(axis.length_squared());
        if length == 0 {
            return false;
        }
        let off = at - self.from;
        let (ax, ay) = (i128::from(axis.x.raw), i128::from(axis.y.raw));
        let (ox, oy) = (i128::from(off.x.raw), i128::from(off.y.raw));
        // Raw units along the axis and away from it.
        let along = (ox * ax + oy * ay) / i128::from(length);
        let aside = (ox * ay - oy * ax).abs() / i128::from(length);
        let distance = i128::from(self.distance.raw);
        if along < 0 || along > distance || distance == 0 {
            return false;
        }
        let (start, end) = (
            i128::from(self.start_radius.raw),
            i128::from(self.end_radius.raw),
        );
        aside <= start + (end - start) * along / distance
    }
}

/// Ticks of a petrify's damage beat: a tenth of a second.
const PETRIFY_BEAT: u32 = ticks_of_ms(100);

impl World {
    /// Executes an instant or auxiliary attack from `spec.attacker` onto `spec.target`,
    /// unifying crit/bash/chain/MKB/Desolator/Diffusal/Skadi/lifesteal procs across abilities and
    /// items (Riki Tricks of the Trade / Blink Strike, Echo Sabre, Gyrocopter Flak / Side Gunner,
    /// Shadow Fiend L25 Shadowraze).
    pub fn perform_instant_attack_with_effect(
        &mut self,
        mut spec: InstantAttackSpec,
        effect: HitEffect,
    ) {
        spec.hit_effect = effect;
        self.perform_instant_attack(spec);
    }

    pub fn perform_instant_attack(&mut self, spec: InstantAttackSpec) {
        let soldier = matches!(spec.hit_effect, HitEffect::WukongSoldier { .. });
        if !self.alive(spec.target)
            || self.is_out_of_world(spec.target)
            || self.stats.get(spec.target).is_some_and(|s| s.invulnerable)
            || !self.attack_form_allows_target(spec.attacker, spec.target)
            || (spec.requires_attack_permission
                && (!self.can_attack(spec.attacker)
                    || self.disarmed(spec.attacker)
                    || self.held(spec.attacker)))
        {
            return;
        }
        if spec.reveal_attacker {
            self.reveal_from_attack(spec.attacker, spec.target);
        }
        let Some(stats) = self.stats.get(spec.attacker).copied() else {
            return;
        };
        let base_damage = self.instant_base_damage(spec, &stats, soldier);
        let class_pct = self.class_pct_of(spec.attacker, spec.target);
        let swing = self.instant_swing(spec, &stats, base_damage, class_pct, soldier);
        if let Some(speed) = spec.projectile_speed {
            if spec.projectile_origin.is_some() {
                self.throw_raw_projectile_from(
                    spec.attacker,
                    spec.target,
                    swing,
                    speed,
                    spec.projectile_origin,
                );
            } else {
                self.throw_at(spec.attacker, spec.target, swing, speed);
            }
        } else {
            self.strike_home(spec.attacker, spec.target, swing);
        }
    }

    /// Takes what the swing of `by` at `target` has from its start: a plain one, or the one that
    /// `orb_ability` was cast for.
    pub fn capture_attack_windup(
        &mut self,
        by: Entity,
        target: Entity,
        orb_ability: Option<dotaoss_proto::AbilityId>,
    ) {
        let manual_petrify = orb_ability == Some(NeutralAbility::Petrify.id());
        let petrifies = self.knows_neutral(by, NeutralAbility::Petrify)
            && (manual_petrify || self.ability_auto_cast(by, NeutralAbility::Petrify.id()));
        let petrify = petrifies.then(|| {
            let Spell::Strike(Strike::Petrify { below_pct, .. }) = *NeutralAbility::Petrify.spell()
            else {
                unreachable!("Petrify declares its health threshold");
            };
            self.below_petrify_threshold(by, below_pct)
        });
        let crits = self.crits_from_the_start(by, target, orb_ability);
        if petrify.is_some() || crits.is_some() {
            self.attack_windup.insert(
                by,
                AttackWindup {
                    target,
                    petrify,
                    crits,
                },
            );
        }
    }

    /// Hands over what the swing of `by` at `target` took from the start of its windup.
    pub fn take_attack_windup(&mut self, by: Entity, target: Entity) -> Option<AttackWindup> {
        self.attack_windup
            .get(by)
            .is_some_and(|windup| windup.target == target)
            .then(|| self.attack_windup.remove(by))?
    }

    /// Resolves the critical strikes of a swing that begins with an item's ready that waits once it
    /// has struck, so that the wait runs from here. Dota 7.42a (build 7029): Imp Claw's cooldown
    /// starts with the swing and is gone with one that is broken off, and stays unspent where a
    /// stronger critical strike wins, the one a Walrus Punch is to give too.
    fn crits_from_the_start(
        &mut self,
        by: Entity,
        target: Entity,
        orb_ability: Option<dotaoss_proto::AbilityId>,
    ) -> Option<SwingCrits> {
        let bag = self.inventory.get(by)?;
        let neutral = bag.neutral.iter().map(|slot| &slot.artifact);
        if !bag.slots.iter().flatten().chain(neutral).any(|stack| {
            item_def(stack.id).is_some_and(|def| {
                let mut strikes = def.carried.strikes.iter();
                def.cooldown > 0 && strikes.any(|strike| matches!(strike, Strike::Crit { .. }))
            })
        }) {
            return None;
        }
        let sources = self.sources(by);
        let due = sources.iter().any(|source| {
            source.waits_to_crit()
                && self.aimed_at(by, target, source.strike.rolls_at())
                && self.strike_ready(by, target, source)
        });
        if !due {
            return None;
        }
        let forced_crit = self.walrus_punch_due(by, target, orb_ability);
        let mut boost = Boost::PLAIN;
        match self.resolve_crits(by, target, &sources, forced_crit, &mut boost) {
            // The attack brings it as it is let go, if it still can.
            Some(CritOrigin::Forced(_)) => Some(Boost::PLAIN.crits(false)),
            won => Some(boost.crits(matches!(won, Some(CritOrigin::MarkOfDeath(_))))),
        }
    }

    /// Bonus attack damage against enemy creeps (Quelling Blade / Battle Fury); never applies on
    /// allied creep denies.
    pub fn creep_bonus_damage(&self, attacker: Entity, target: Entity, stats: &Stats) -> i32 {
        if self.foes(attacker, target)
            && self
                .kind
                .get(target)
                .copied()
                .is_some_and(|kind| dotaoss_core::kind_def(kind).creep)
        {
            stats.damage_to_creeps
        } else {
            0
        }
    }

    fn instant_base_damage(
        &mut self,
        spec: InstantAttackSpec,
        stats: &Stats,
        soldier: bool,
    ) -> (i32, Option<dotaoss_core::Damage>) {
        let raw_base = match spec.damage_override {
            Some(dmg) => dmg,
            None if spec.fixed_damage_override.is_some() => 0,
            None => {
                let creep_bonus = self.creep_bonus_damage(spec.attacker, spec.target, stats);
                let forest_pct = self.spirit_of_the_forest_pct(spec.attacker, spec.target);
                stats.damage
                    + stats.base_attack_damage * forest_pct / 100
                    + creep_bonus
                    + if spec.roll_damage {
                        self.roll_damage(
                            stats.damage_spread + stats.base_attack_spread * forest_pct / 100,
                            stats.roll_count,
                        )
                    } else {
                        0
                    }
            }
        };
        let mut base_damage = raw_base.saturating_add(spec.bonus_flat_damage);
        if spec.damage_override.is_none() && spec.fixed_damage_override.is_none() {
            base_damage += self.bonus_attack_damage_against(spec.attacker, spec.target);
        }
        if !soldier {
            base_damage =
                base_damage.saturating_add(self.feast_bonus_damage(spec.attacker, spec.target));
        }
        if let Some(exact) = spec.fixed_damage_override {
            let exact = exact
                .saturating_add(dotaoss_core::Damage::whole(base_damage))
                .basis_points(i32::from(spec.damage_scale_bp))
                .saturating_add(dotaoss_core::Damage::whole(spec.post_scale_bonus_damage));
            return (exact.floor(), Some(exact));
        }
        if i32::from(spec.damage_scale_bp) != rules::NOMINAL_BP {
            base_damage = (i64::from(base_damage) * i64::from(spec.damage_scale_bp)
                / i64::from(rules::NOMINAL_BP)) as i32;
        }
        (
            base_damage.saturating_add(spec.post_scale_bonus_damage),
            None,
        )
    }

    fn instant_swing(
        &mut self,
        spec: InstantAttackSpec,
        stats: &Stats,
        (base_damage, exact_base): (i32, Option<dotaoss_core::Damage>),
        class_pct: i32,
        soldier: bool,
    ) -> Swing {
        let (attacker, target) = (spec.attacker, spec.target);
        let ranged =
            spec.projectile_speed.is_some() || stats.is_ranged(dotaoss_core::AttackForm::Missile);
        let striker = self.striker_of(attacker, target, ranged);
        let effect = if spec.proc_modifiers && spec.hit_effect == HitEffect::None {
            self.autocast_quiver(attacker, target)
        } else {
            spec.hit_effect
        };
        let (boost, mut laid, mut riders, pierced) = if spec.proc_modifiers {
            let potency = self.instant_attack_potency(spec, effect);
            let boost = self.boost_with_potency(
                attacker,
                target,
                stats,
                spec.is_dagger,
                potency,
                (!spec.no_crit).then_some(i32::from(spec.min_crit_pct)),
                None,
                !soldier,
            );
            let mut riders =
                self.attack_riders(attacker, target, (base_damage, class_pct), &boost, None);
            riders.serrated_shiv = self.roll_serrated_shiv(attacker, target, potency);
            (
                boost,
                self.laid_by(attacker, target, potency),
                riders,
                self.roll_pierces(attacker, target, stats, potency),
            )
        } else {
            (Boost::PLAIN, Laid::NONE, Riders::NONE, Vec::new())
        };
        riders.no_cleave = spec.no_cleave;
        let laid_true_strike = super::item_runtime::laid_has_true_strike(&laid);
        let tidebringer = if spec.proc_modifiers && !soldier {
            self.instant_tidebringer(spec, (base_damage, boost.crit_pct, class_pct))
        } else {
            None
        };
        let fury_swipes = if spec.proc_modifiers && !soldier {
            self.fury_swipes_bonus_damage(attacker, target)
        } else {
            0
        };
        let bonus = fury_swipes + spec.after_crit_bonus_damage;
        let (damage, effect) = self.class_attack_damage(
            spec.target,
            dotaoss_core::amplify(base_damage, boost.crit_pct.saturating_mul(100))
                + boost.marksmanship_bonus
                + bonus,
            class_pct,
            effect,
            &mut laid,
        );
        let mut damage = dotaoss_core::Damage::whole(damage);
        if let Some(base) = exact_base {
            let exact = base
                .percent(boost.crit_pct)
                .saturating_add(dotaoss_core::Damage::whole(
                    boost.marksmanship_bonus + bonus,
                ));
            damage = if self.structure(target) {
                exact
            } else {
                exact.percent(class_pct)
            };
        }
        let proc_pct = if self.structure(spec.target) {
            100
        } else {
            class_pct
        };
        Swing {
            proc: boost.proc.map(|proc| crate::game::AttackProc {
                bonus_damage: proc.bonus_damage * proc_pct / 100,
                ..proc
            }),
            striker,
            inflictor: spec.credit.inflictor(),
            damage,
            category: if boost.critical {
                Category::Critical
            } else {
                Category::Plain
            },
            crit_item: boost.crit_item,
            accurate: spec.true_strike
                || !spec.can_miss
                || boost.accurate
                || boost.chain.is_some()
                || laid_true_strike
                || riders.serrated_shiv,
            pierced,
            physical_share: AttackShare(stats.damage_amp_bp(DamageKind::Physical)),
            magical_share: AttackShare(stats.damage_amp_bp(DamageKind::Magical)),
            pierce_share: AttackShare(stats.unamplified_spell_damage_amp_bp(DamageKind::Magical)),
            effect,
            laid,
            riders,
            echo_slow_item: None,
            no_lifesteal: soldier || spec.no_lifesteal || !spec.proc_modifiers,
            chaos_strike: boost.chaos_strike,
            vendetta: None,
            tidebringer,
        }
    }

    fn instant_attack_potency(
        &self,
        spec: InstantAttackSpec,
        effect: HitEffect,
    ) -> dotaoss_core::ItemPotency {
        let base_potency = spec.item_potency.unwrap_or_else(|| {
            let base = self.item_potency(spec.attacker);
            self.backstab_potency(spec.attacker, spec.target, base)
        });
        self.quiver_potency(spec.attacker, effect, base_potency)
    }

    fn instant_tidebringer(
        &mut self,
        spec: InstantAttackSpec,
        (base_damage, crit_pct, class_pct): (i32, i32, i32),
    ) -> Option<crate::game::TidebringerStrike> {
        if spec.no_cleave {
            return None;
        }
        let mut tide = self.prepare_tidebringer(spec.attacker, spec.target, false)?;
        tide.bonus_damage = (i64::from(tide.bonus_damage) * i64::from(spec.damage_scale_bp)
            / i64::from(rules::NOMINAL_BP)) as i32;
        Some(tide.scaled(base_damage, crit_pct, class_pct))
    }

    pub fn attack_riders(
        &mut self,
        attacker: Entity,
        on: Entity,
        (damage, class_pct): (i32, i32),
        boost: &Boost,
        shadow_realm: Option<i32>,
    ) -> Riders {
        let mut riders = Riders::NONE;
        riders.shadow_realm = shadow_realm;
        if let Some((pct, item)) = boost.phantom {
            riders.add(Rider {
                inflictor: Inflictor::Item(item),
                kind: RiderKind::Magic {
                    damage: damage * pct / 100 * class_pct / 100,
                },
            });
        }
        if let Some(item) = boost.chain {
            riders.add(Rider {
                inflictor: Inflictor::Item(item),
                kind: RiderKind::Chain,
            });
        }
        self.phase_shift_attack_rider(attacker, on, &mut riders);
        riders
    }

    /// What a swing is worth in damage class: a neutral with the Piercing
    /// ability attacks as a piercing creep, any other unit as its kind.
    pub fn class_pct_of(&self, attacker: Entity, on: Entity) -> i32 {
        let (Some(&from), Some(&to)) = (self.kind.get(attacker), self.kind.get(on)) else {
            return 100;
        };
        // Keep the neutral-body gate intact until the dedicated Doom Devour parity pass lifts it.
        let piercing = (self.neutral.contains(attacker)
            && self.knows_neutral(attacker, NeutralAbility::Piercing))
            || self.modifiers.get(attacker).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == dotaoss_proto::EffectId::SERPENT_WARD)
            });
        let attack_class = if piercing {
            AttackClass::Piercing
        } else {
            self.unit_attack_class(attacker, from)
        };
        let base_pct = class_pct_between(attack_class, self.unit_defense_class(on, to));
        if let Some(hero_bonus_pct) = self.modifiers.get(attacker).and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::BoneGuardSummon {
                    bonus_hero_dmg_pct, ..
                } => Some(i32::from(bonus_hero_dmg_pct)),
                _ => None,
            })
        }) {
            if dotaoss_core::kind_def(to).structure {
                return base_pct * 65 / 100;
            } else if to == UnitKind::Hero {
                return base_pct * (100 + hero_bonus_pct) / 100;
            }
        }
        if dotaoss_core::kind_def(to).structure
            && self.has_effect(
                attacker,
                dotaoss_proto::EffectId::BEX_COSMIC_HORROR_BEHAVIOR,
            )
        {
            return base_pct * self.bex_horror_building_damage_pct(attacker) / 100;
        }
        base_pct
    }

    /// The class a unit's attack answers the table with: its kind's, but a neutral's of the jungle,
    /// wild or dominated, and a Thunderhide's [`AttackClass::Basic`] (build 7029: 63 of a
    /// Thunderhide's 90 on a siege creep), and a summon's of the families build 6997 sets apart
    /// from their kind. A Treant or a Bone Guard skeleton of a player's strikes as
    /// [`AttackClass::Summoned`], one of no player and a Warlock Golem as the jungle.
    fn unit_attack_class(&self, unit: Entity, kind: UnitKind) -> AttackClass {
        if kind == UnitKind::CreepNeutral
            && (self.neutral.get(unit).is_some() || self.is_thunderhide(unit))
        {
            return AttackClass::Basic;
        }
        if let Some(def) = self.def.get(unit)
            && let dotaoss_core::Template::Unit(key) = def.0.template
        {
            match key {
                "npc_dota_necronomicon_warrior_1"
                | "npc_dota_necronomicon_warrior_2"
                | "npc_dota_necronomicon_warrior_3" => return AttackClass::Runty,
                "npc_dota_necronomicon_archer_1"
                | "npc_dota_necronomicon_archer_2"
                | "npc_dota_necronomicon_archer_3"
                | "npc_dota_venomancer_plague_ward" => return AttackClass::Piercing,
                _ => {}
            }
        }
        match self.summoned_by(unit) {
            Some(AbilityId::FORCE_OF_NATURE | AbilityId::BONE_GUARD)
                if self.owner.get(unit).is_some() =>
            {
                AttackClass::Summoned
            }
            Some(
                AbilityId::FORCE_OF_NATURE | AbilityId::BONE_GUARD | AbilityId::CHAOTIC_OFFERING,
            ) => AttackClass::Basic,
            _ => kind_def(kind).attack_class,
        }
    }

    /// The class a unit's body answers the table with: its kind's, except creep-heroes
    /// (`ConsideredHero: 1` — Spirit Bear, Primal Split Brewlings, Visage Familiars, Warlock
    /// Golems, Helm-dominated creeps) and Thunderhides, which receive [`AttackClass::Hero`].
    fn unit_defense_class(&self, unit: Entity, kind: UnitKind) -> AttackClass {
        if self.is_creep_hero(unit) || (kind == UnitKind::CreepNeutral && self.is_thunderhide(unit))
        {
            return AttackClass::Hero;
        }
        match self.summoned_by(unit) {
            Some(AbilityId::CHAOTIC_OFFERING) => AttackClass::Hero,
            _ => kind_def(kind).defense_class,
        }
    }

    /// The ability whose timed summon a unit is.
    fn summoned_by(&self, unit: Entity) -> Option<AbilityId> {
        self.timed_summons
            .iter()
            .find(|summon| summon.entity == unit)
            .map(|summon| summon.ability)
    }

    fn is_hero_or_spirit_bear(&self, entity: Entity) -> bool {
        self.kind.get(entity) == Some(&UnitKind::Hero) || self.is_real_hero(entity)
    }

    /// The strikes a unit holds, by place: its own passives (a neutral's, unless Break stops it), then
    /// those of the items it carries ([`carried_strikes`]), a ranged attacker's as an item gives
    /// them to one, and an illusion's only those it goes through ([`Strike::by_illusions`]) that no
    /// item waits after.
    fn sources(&self, entity: Entity) -> SourceList {
        let mut sources = SourceList::new();
        let illusion = self.wears_illusion(entity);
        if !illusion
            && self.knows_neutral_matching(entity, |ability| {
                matches!(ability.spell(), Spell::Strike(_))
            })
            && let Some(book) = self.abilities.get(entity)
        {
            for (slot, state) in book.active_entries() {
                if state.level > 0
                    && let Some(ability) = NeutralAbility::of(state.id)
                    && let Spell::Strike(strike) = *ability.spell()
                    && self.passive_active(entity, state.id)
                {
                    sources.push(Source {
                        origin: Origin::Ability {
                            slot,
                            ability,
                            level: state.level,
                        },
                        strike,
                    });
                }
            }
        }
        let ranged = self.stats.get(entity).is_some_and(|stats| {
            stats.is_ranged(dotaoss_core::AttackForm::Missile)
                && stats.is_ranged(dotaoss_core::AttackForm::Counted)
        });
        // Build 6997: the standard kits of Faceless Void, Slardar and Spirit
        // Breaker never bash with an item, whatever their passive's rank.
        let excludes_item_bash = self.cannot_proc_item_bash(entity);
        let mut index = (usize::MAX, 0);
        for (slot, item, strike) in carried_strikes(self.carried_slots(entity), ranged) {
            index = if index.0 == slot {
                (slot, index.1 + 1)
            } else {
                (slot, 0)
            };
            // The strike keeps its item's index whether or not an illusion goes through it.
            let source = Source {
                origin: Origin::Item {
                    slot,
                    index: index.1,
                    item,
                },
                strike,
            };
            if (illusion && (!strike.by_illusions() || source.waits_to_crit()))
                || (excludes_item_bash && matches!(strike, Strike::Bash { .. }))
            {
                continue;
            }
            sources.push(source);
        }
        sources
    }

    /// Passive Bash item exclusions (Dota 7.42a: a Tempest Double and a Nothl Projection soul, plus
    /// Faceless Void, Slardar, and Spirit Breaker; Patch 7.41 removed Kez's Sai-mode Shodo Sai restriction).
    fn cannot_proc_item_bash(&self, entity: Entity) -> bool {
        self.is_tempest_double(entity)
            || (!self.drafted_kits.enabled
                && [
                    dotaoss_proto::AbilityId::TIME_LOCK,
                    dotaoss_proto::AbilityId::BASH_OF_THE_DEEP,
                    dotaoss_proto::AbilityId::GREATER_BASH,
                ]
                .into_iter()
                .any(|bash| self.has_ability_slot(entity, bash)))
    }

    /// Whether a source of `by`'s hits at `chance_pct` percent this time, on its own
    /// pseudo-random sequence: a neutral's passive on its ability slot's, an item's on its place's.
    fn rolls(&mut self, by: Entity, on: Entity, origin: Origin, chance_pct: i32) -> bool {
        let odds = Odds::percent(u8::try_from(chance_pct.clamp(0, 100)).unwrap_or(0));
        self.rolls_with_odds(by, on, origin, odds)
    }

    /// Reconciles item-instance PRD entries whenever items with active PRD state change slots.
    pub fn sync_item_prd(&mut self, entity: Entity) {
        if self.prd.get(entity).is_none_or(|b| !b.has_item_prd()) {
            return;
        }
        let mut cur = [0u32; CARRIED_STRIKE_SLOTS];
        if let Some(bag) = self.inventory.get(entity) {
            for (slot, uid) in cur.iter_mut().take(rules::INVENTORY_SLOTS).enumerate() {
                *uid = bag
                    .slots
                    .get(slot)
                    .and_then(|s| s.as_ref())
                    .map_or(0, |s| s.uid);
            }
            cur[rules::INVENTORY_SLOTS] = bag.neutral.as_ref().map_or(0, |n| n.artifact.uid);
        }
        let Some(bank) = self
            .prd
            .get_mut(entity)
            .filter(|b| b.items().is_some_and(|m| m.slot_uids != cur))
        else {
            return;
        };
        let old_slot_uids = bank
            .items()
            .map_or([0; CARRIED_STRIKE_SLOTS], |m| m.slot_uids);
        for (slot, old_uid) in old_slot_uids.into_iter().enumerate() {
            if old_uid == 0 {
                continue;
            }
            let base = ITEM_PLACE + slot * MAX_ITEM_STRIKES;
            let crits = std::array::from_fn(|i| {
                bank.replace_prd(PrdBankKey::Crit((base + i) as u16), None)
            });
            let pierce = bank.replace_prd(PrdBankKey::Pierce(slot as u16), None);
            if crits.iter().any(Option::is_some) || pierce.is_some() {
                let detached = &mut bank.items_mut().detached_items;
                detached.retain(|(u, _, _)| *u != old_uid);
                if detached.len() >= 16 {
                    detached.remove(0);
                }
                detached.push((old_uid, crits, pierce));
            }
        }
        for (slot, &uid) in cur.iter().enumerate() {
            let entry = (uid != 0).then(|| {
                let detached = &mut bank.items_mut().detached_items;
                detached
                    .iter()
                    .position(|(u, _, _)| *u == uid)
                    .map(|pos| detached.swap_remove(pos))
            });
            if let Some(Some((_, crits, pierce))) = entry {
                let base = ITEM_PLACE + slot * MAX_ITEM_STRIKES;
                for (i, item_prd) in crits.into_iter().enumerate() {
                    bank.replace_prd(PrdBankKey::Crit((base + i) as u16), item_prd);
                }
                bank.replace_prd(PrdBankKey::Pierce(slot as u16), pierce);
            }
        }
        bank.items_mut().slot_uids = cur;
    }

    /// Assigns a monotonic instance UID to the carried item in `slot` if needed and binds its slot.
    pub fn bind_item_prd_slot(&mut self, entity: Entity, slot: usize) {
        self.sync_item_prd(entity);
        let existing = self
            .inventory
            .get(entity)
            .and_then(|bag| bag.carried_stack(slot))
            .map_or(0, |s| s.uid);
        let bank = self.prd.get_or_insert_with(entity, Default::default);
        let items = bank.items_mut();
        let uid = if existing != 0 {
            existing
        } else {
            items.next_item_uid = items.next_item_uid.wrapping_add(1).max(1);
            let next = items.next_item_uid;
            if let Some(s) = self
                .inventory
                .get_mut(entity)
                .and_then(|b| b.carried_stack_mut(slot))
            {
                s.uid = next;
            }
            next
        };
        self.prd
            .get_or_insert_with(entity, Default::default)
            .items_mut()
            .slot_uids[carried_prd_slot(slot)] = uid;
    }

    fn rolls_with_odds(&mut self, by: Entity, on: Entity, origin: Origin, odds: Odds) -> bool {
        let place = origin.place();
        let roll = match origin {
            Origin::Ability { .. } => AttackPrd::Crit(place, place as u8),
            Origin::Item { slot, .. } => {
                self.bind_item_prd_slot(by, slot);
                AttackPrd::Item(place)
            }
        };
        self.roll_attack_prd(by, on, roll, odds)
    }

    /// Whether a source is off its wait: an ability's slot, a strike's own timer (a chain's,
    /// which no item shows and nothing cuts or refreshes), or else the item's stack.
    fn strike_ready(&self, by: Entity, on: Entity, source: Source) -> bool {
        match (source.origin, source.strike) {
            (
                Origin::Ability {
                    slot,
                    ability,
                    level,
                },
                _,
            ) => {
                !(ability == NeutralAbility::Bash && self.has_active_roshan_bash(on))
                    && self.cooled_down(Proc {
                        by,
                        on,
                        slot,
                        ability,
                        level,
                    })
            }
            (origin @ Origin::Item { item, .. }, Strike::Bash { .. })
                if dotaoss_core::item_def(item).is_some_and(|def| def.aim.is_some()) =>
            {
                self.prd
                    .get(by)
                    .and_then(|bank| bank.get_prd(PrdBankKey::Crit(origin.place() as u16)))
                    .is_none_or(|roll| roll.ready(self.tick))
            }
            (origin @ Origin::Item { .. }, Strike::Chain { .. }) => self
                .prd
                .get(by)
                .and_then(|bank| bank.get_prd(PrdBankKey::Crit(origin.place() as u16)))
                .is_none_or(|roll| roll.ready(self.tick)),
            (Origin::Item { slot, .. }, _) => self
                .inventory
                .get(by)
                .and_then(|bag| bag.carried_stack(slot))
                .is_some_and(|stack| stack.cooldown == 0),
        }
    }

    /// Starts a source's wait: an ability's cooldown; a chain's own timer of `wait_ms`, as it is
    /// (Maelstrom's internal wait: neither shown on the item nor touched by cooldown cuts); or
    /// the item's cooldown, shortened as every cooldown of the unit is.
    fn start_wait(&mut self, by: Entity, on: Entity, source: Source) {
        match (source.origin, source.strike) {
            (
                Origin::Ability {
                    slot,
                    ability,
                    level,
                },
                _,
            ) => self.start_cooldown(Proc {
                by,
                on,
                slot,
                ability,
                level,
            }),
            (origin @ Origin::Item { item, .. }, Strike::Bash { .. })
                if dotaoss_core::item_def(item).is_some_and(|def| def.aim.is_some()) =>
            {
                let wait_ticks = dotaoss_core::item_def(item)
                    .and_then(|def| def.value("bash_cooldown"))
                    .and_then(|vals| vals.first())
                    .map_or(0, |d| d.secs().ticks());
                let until = self.tick + self.cooldown_after_rate(by, wait_ticks);
                if let Some(roll) = self
                    .prd
                    .get_mut(by)
                    .and_then(|bank| bank.get_prd_mut(PrdBankKey::Crit(origin.place() as u16)))
                {
                    roll.wait_until(until);
                }
            }
            (origin @ Origin::Item { .. }, Strike::Chain { wait_ms, .. }) => {
                let until = self.tick + ticks_of_ms(wait_ms);
                if let Some(roll) = self
                    .prd
                    .get_mut(by)
                    .and_then(|bank| bank.get_prd_mut(PrdBankKey::Crit(origin.place() as u16)))
                {
                    roll.wait_until(until);
                }
            }
            (Origin::Item { slot, item, .. }, _) => {
                let base = dotaoss_core::item_def(item).map_or(0, |def| def.cooldown);
                self.hold_back_stack(by, slot, self.cooldown_after_rate(by, base));
            }
        }
    }

    /// Whether `on` already carries an active Roshan Bash stun (`NeutralAbility::Bash`), gating
    /// overlapping stun-lock bash rolls during the stun window (live Dota 7.42, `REM-10`).
    fn has_active_roshan_bash(&self, on: Entity) -> bool {
        let bash_inflictor = Some(Inflictor::Ability(NeutralAbility::Bash.id()));
        self.modifiers.get(on).is_some_and(|mods| {
            mods.active().any(|held| {
                held.inflictor == bash_inflictor
                    || (held.kind
                        == ModifierKind::Control {
                            control: dotaoss_core::Control::Stun,
                            effect: dotaoss_proto::EffectId::BASHED,
                        }
                        && held
                            .source
                            .is_some_and(|src| self.kind.get(src) == Some(&UnitKind::Roshan)))
            })
        })
    }

    /// Whether a unit is a building.
    pub fn structure(&self, entity: Entity) -> bool {
        self.kind
            .get(entity)
            .is_some_and(|kind| dotaoss_core::kind_def(*kind).structure)
    }

    /// Rolls what a swing of `attacker` adds at its attack point, as Dota
    /// rolls it: the accuracy its auras give it, on a pseudo-random sequence
    /// of its own, and a critical strike. Its crits roll from the strongest
    /// down, each on a sequence of its own (its ability's slot, its item's
    /// place), and stop at the first that hits: one that did not roll keeps
    /// its run. A critical strike landed as magic ranks by the share of the
    /// swing the struck takes in all.
    pub fn boost_of_forced(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        forced_crit: i32,
        windup: Option<AttackWindup>,
    ) -> Boost {
        let potency = self.backstab_potency(attacker, on, self.item_potency(attacker));
        self.boost_with_potency(
            attacker,
            on,
            stats,
            false,
            potency,
            Some(forced_crit),
            windup,
            true,
        )
    }

    /// `windup` is what the swing took from its start, absent for an attack that had none: that one
    /// takes a critical strike its item waits after as it goes off.
    #[allow(clippy::too_many_arguments)]
    fn boost_with_potency(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        is_dagger: bool,
        potency: ItemPotency,
        forced_crit: Option<i32>,
        windup: Option<AttackWindup>,
        allow_item_bash: bool,
    ) -> Boost {
        let begun = windup.and_then(|windup| windup.crits);
        let mut boost = begun.map_or(Boost::PLAIN, |crits| {
            Boost::begun_with(crits, forced_crit.unwrap_or(0))
        });
        if stats.accuracy != Odds::NEVER {
            boost.accurate =
                self.roll_attack_prd(attacker, on, AttackPrd::Accuracy, stats.accuracy);
        }
        let sources = self.sources(attacker);
        let of_mark = if let Some(crits) = begun {
            Some(crits.of_mark && boost.crit_pct == crits.crit_pct)
        } else {
            forced_crit.map(|forced_crit| {
                let rolled = sources.without(|source| windup.is_some() && source.waits_to_crit());
                let won = self.resolve_crits(attacker, on, &rolled, forced_crit, &mut boost);
                matches!(won, Some(CritOrigin::MarkOfDeath(_)))
            })
        };
        if let Some(of_mark) = of_mark {
            self.settle_mark_of_death(attacker, on, is_dagger, of_mark);
        }
        self.lose_armageddon_speed(attacker);
        self.apply_marksmanship(attacker, on, &mut boost);
        boost.proc = self.conditional_proc(attacker, on, &sources, potency, allow_item_bash);
        boost.chain = self.roll_chain(attacker, on, &sources, potency);
        boost.split = self.roll_split(attacker, on, &sources);
        boost
    }

    fn collect_crits(
        &self,
        attacker: Entity,
        on: Entity,
        sources: &SourceList,
        forced_crit: i32,
    ) -> CritPool {
        use dotaoss_proto::EffectId as Ef;
        let mut pool = CritPool::new();
        if forced_crit > 0 {
            pool.push(forced_crit, 0, CritOrigin::Forced(forced_crit));
        }
        for (idx, source) in sources.iter().enumerate() {
            if let Strike::Crit {
                chance_pct,
                mult_pct,
                magic,
                ..
            } = source.strike
                && self.aimed_at(attacker, on, source.strike.rolls_at())
                && self.strike_ready(attacker, on, source)
            {
                let mult = at_level(&mult_pct, source.origin.level());
                let mult = match source.origin {
                    Origin::Item { item, .. } => item_def(item).map_or(mult, |def| {
                        def.curio_value(
                            "crit_multiplier",
                            mult,
                            self.neutral_potency_mult(attacker),
                        )
                    }),
                    Origin::Ability { .. } => mult,
                };
                pool.push(
                    if magic { 100 + mult } else { mult },
                    source.origin.place(),
                    CritOrigin::Source(idx as u8, chance_pct, mult, magic),
                );
            }
        }
        let foes = self.foes(attacker, on);
        let proc_target = self.proc_target(attacker, on);
        if foes
            && self.carried_level(attacker, AbilityId::SLOW_BURN) > 0
            && self.modifiers.get(on).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == Ef::LINA_SLOW_BURN && h.source == Some(attacker))
            })
        {
            let mult = self.lv_int(attacker, &SLOW_BURN_V.target_crit_multiplier, 0);
            if mult > 100 {
                pool.push(mult, 0, CritOrigin::Guaranteed(mult));
            }
        }
        if proc_target
            && let Some(ss_lvl) = self.modifiers.get(attacker).and_then(|m| {
                m.active().find_map(|h| {
                    matches!(h.kind.effect_id(), Ef::SHAPESHIFT | Ef::SHAPESHIFT_SPEED)
                        .then_some(self.modifiers.cached_radius(h).unwrap_or(0).max(0) as usize)
                })
            })
        {
            let chance = LYCAN_SHAPESHIFT_V
                .crit_chance
                .at(ss_lvl)
                .int()
                .clamp(0, 100) as u8;
            let mult = LYCAN_SHAPESHIFT_V.crit_multiplier.at(ss_lvl).int();
            if chance > 0 && mult > 100 {
                pool.push(mult, 7, CritOrigin::HeroPrd(7, chance, mult));
            }
        }
        if foes && let Some(book) = self.abilities.get(attacker) {
            let illusion = self.wears_illusion(attacker);
            let owner = self.illusion.get(attacker).map_or(attacker, |i| i.owner());
            let working = book
                .active_entries()
                .filter(|(_, s)| s.level > 0 && self.passive_active(attacker, s.id));
            for (slot, s) in working {
                let lvl = usize::from(s.level - 1);
                match s.id {
                    AbilityId::MORTAL_STRIKE if !illusion && s.cooldown == 0 => {
                        let m = self.lv_int(attacker, &MORTAL_STRIKE_V.crit_mult, lvl);
                        pool.push(m, slot, CritOrigin::Guaranteed(m));
                    }
                    AbilityId::BLADE_DANCE => {
                        let ch = self.lv_int(attacker, &BLADE_DANCE_V.blade_dance_crit_chance, lvl);
                        let m = self.lv_int(attacker, &BLADE_DANCE_V.blade_dance_crit_mult, lvl);
                        pool.push(
                            m,
                            slot,
                            CritOrigin::HeroPrd(slot, ch.clamp(0, 100) as u8, m),
                        );
                    }
                    AbilityId::DRUNKEN_BRAWLER
                        if matches!(self.brawler_stance(attacker), Some((2, _))) =>
                    {
                        let m = self.lv_int(
                            attacker,
                            &BREWMASTER_DRUNKEN_BRAWLER_V.crit_multiplier,
                            lvl,
                        );
                        pool.push(m, slot, CritOrigin::DrunkenBrawler);
                    }
                    AbilityId::MOMENT_OF_COURAGE
                        if !illusion
                            && self.has_effect(attacker, Ef::MOMENT_OF_COURAGE_LIFESTEAL) =>
                    {
                        let m = self.lv_int(
                            attacker,
                            &LEGION_COMMANDER_MOMENT_OF_COURAGE_V.crit_mult,
                            lvl,
                        );
                        if m > 100 {
                            pool.push(m, slot, CritOrigin::Guaranteed(m));
                        }
                    }
                    AbilityId::COUP_DE_GRACE
                        if proc_target && self.has_effect(attacker, Ef::MARK_OF_DEATH) =>
                    {
                        let mult = self.lv_int(owner, &COUP_V.crit_bonus, lvl);
                        pool.push(mult, 3, CritOrigin::MarkOfDeath(mult));
                    }
                    AbilityId::CHAOS_STRIKE if proc_target => {
                        pool.push(
                            self.lv_int(owner, &CHAOS_STRIKE_V.crit_max, lvl),
                            4,
                            CritOrigin::ChaosStrike,
                        );
                    }
                    AbilityId::LUMINOSITY if !illusion => {
                        let needed = self
                            .lv_int(attacker, &LUMINOSITY_V.attack_count, lvl)
                            .max(1) as u16;
                        let stacks = self.modifiers.get(attacker).and_then(|m| {
                            m.active().find_map(|h| match h.kind {
                                ModifierKind::Stacks {
                                    effect: Ef::LUMINOSITY_BUFF,
                                    stacks,
                                    ..
                                } => Some(stacks),
                                _ => None,
                            })
                        });
                        if stacks.unwrap_or(0) >= needed {
                            pool.push(
                                self.lv_int(attacker, &LUMINOSITY_V.bonus_damage, lvl),
                                5,
                                CritOrigin::Luminosity,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        self.push_shodo_sai_crit(attacker, on, foes, proc_target, &mut pool);
        pool
    }

    fn push_shodo_sai_crit(
        &self,
        attacker: Entity,
        on: Entity,
        foes: bool,
        proc_target: bool,
        pool: &mut CritPool,
    ) {
        if !foes || self.wears_illusion(attacker) {
            return;
        }
        let Some((slot, lvl)) = self.shodo_sai_slot(attacker) else {
            return;
        };
        let data = &dotaoss_core::heroes::kez::data::KEZ_SHODO_SAI_V;
        if self.has_effect(on, dotaoss_proto::EffectId::SHODO_SAI_MARK) {
            let riposte = self
                .kez
                .ripostes
                .iter()
                .find(|r| r.owner == attacker && r.target == on)
                .map_or(0, |r| r.bonus_crit);
            let mult = self.lv_int(attacker, &data.base_crit_pct, lvl) + riposte;
            if mult > 100 {
                pool.push(mult, slot, CritOrigin::Guaranteed(mult));
            }
            return;
        }
        if proc_target && self.passive_active(attacker, AbilityId::SHODO_SAI) {
            let chance = self
                .lv_int(attacker, &data.sai_proc_vuln_chance, lvl)
                .clamp(0, 100) as u8;
            let mult = self.lv_int(attacker, &data.base_crit_pct, lvl);
            if chance > 0 && mult > 100 {
                pool.push(mult, slot, CritOrigin::HeroPrd(slot, chance, mult));
            }
        }
    }

    /// Lets the strongest critical strike that goes off have the attack, and answers which it was.
    fn resolve_crits(
        &mut self,
        attacker: Entity,
        on: Entity,
        sources: &SourceList,
        forced_crit: i32,
        boost: &mut Boost,
    ) -> Option<CritOrigin> {
        let mut pool = self.collect_crits(attacker, on, sources, forced_crit);
        for entry in pool.sorted_mut() {
            let (_, _, origin) = entry.expect("filled");
            let won = match origin {
                CritOrigin::Source(idx, chance_pct, mult, magic) => {
                    let source = sources.get(idx);
                    if self.rolls(attacker, on, source.origin, chance_pct) {
                        if let Origin::Item { item, .. } = source.origin
                            && dotaoss_core::item_def(item).is_some_and(|def| def.cooldown > 0)
                        {
                            self.start_wait(attacker, on, source);
                        }
                        if let Origin::Item { item, .. } = source.origin {
                            if magic {
                                boost.phantom = Some((mult, item));
                            } else {
                                boost.crit_pct = mult;
                                boost.critical = true;
                                boost.crit_item = Some(item);
                            }
                        } else {
                            boost.crit_pct = mult;
                            boost.critical = true;
                        }
                        true
                    } else {
                        false
                    }
                }
                CritOrigin::Forced(mult)
                | CritOrigin::Guaranteed(mult)
                | CritOrigin::MarkOfDeath(mult) => {
                    boost.crit_pct = mult;
                    boost.critical = true;
                    true
                }
                CritOrigin::HeroPrd(slot, chance, mult) => {
                    if self.roll_attack_prd(
                        attacker,
                        on,
                        AttackPrd::Crit(slot, slot as u8),
                        Odds::percent(chance),
                    ) {
                        boost.crit_pct = mult;
                        boost.critical = true;
                        true
                    } else {
                        false
                    }
                }
                CritOrigin::DrunkenBrawler => {
                    if let Some(mult) = self.drunken_brawler_crit(attacker, on) {
                        boost.crit_pct = mult;
                        boost.critical = true;
                        true
                    } else {
                        false
                    }
                }
                CritOrigin::ChaosStrike => {
                    self.apply_chaos_strike(attacker, on, boost);
                    boost.critical
                }
                CritOrigin::Luminosity => {
                    self.apply_luminosity_crit(attacker, on, boost);
                    boost.critical
                }
            };
            if won {
                return Some(origin);
            }
        }
        None
    }

    /// Conditional attack bonuses roll once at the attack point and survive flight: a bash, of a
    /// unit's bashes the one that deals most, rolled while it is off its wait on what its
    /// `rolls_at` allows, and landing only on what its `lands_on` does (an item's: rolled on every
    /// swing, landing on a hero or a creep of either side). No illusion bashes. An ability waits from
    /// the roll, an item from the blow that lands ([`World::read_items_at_impact`]).
    fn conditional_proc(
        &mut self,
        attacker: Entity,
        on: Entity,
        sources: &SourceList,
        potency: ItemPotency,
        allow_item_bash: bool,
    ) -> Option<crate::game::AttackProc> {
        if self.wears_illusion(attacker) {
            return None;
        }
        let source = Self::strongest_bash(sources, allow_item_bash)?;
        let Strike::Bash {
            chance_pct,
            damage,
            stun_ms,
            effect,
            rolls_at,
            lands_on,
        } = source.strike
        else {
            return None;
        };
        let odds = Odds::percent(chance_pct.clamp(0, 100) as u8);
        let odds = if matches!(source.origin, Origin::Item { .. }) {
            self.apportion_item_proc_potency(attacker, potency)
                .odds(odds)
        } else {
            odds
        };
        if !self.aimed_at(attacker, on, rolls_at)
            || !self.strike_ready(attacker, on, source)
            || !self.rolls_with_odds(attacker, on, source.origin, odds)
            || !self.aimed_at(attacker, on, lands_on)
        {
            return None;
        }
        let pierces = match source.origin {
            Origin::Ability { ability, .. } => {
                self.start_wait(attacker, on, source);
                self.tell_ability_triggered(attacker, ability.id());
                ability.entry().def.pierces
            }
            // Skull Basher's bash goes through spell immunity (`SPELL_IMMUNITY_ENEMIES_YES`, held
            // at its row).
            Origin::Item { .. } => dotaoss_core::Pierces::Yes,
        };
        let level = source.origin.level();
        Some(crate::game::AttackProc {
            inflictor: source.origin.inflictor(),
            bonus_damage: at_level(&damage, level),
            modifier: Some(
                ModifierKind::Control {
                    control: dotaoss_core::Control::Stun,
                    effect,
                }
                .into(),
            ),
            ticks: ticks_of_ms(at_level(&stun_ms, level)),
            pierces,
        })
    }

    fn strongest_bash(sources: &SourceList, allow_item_bash: bool) -> Option<Source> {
        let filtered = (!allow_item_bash).then(|| {
            sources.without(|source| {
                matches!(source.origin, Origin::Item { .. })
                    && matches!(source.strike, Strike::Bash { .. })
            })
        });
        let list = filtered.as_ref().unwrap_or(sources);
        let (source, _) = strongest(list, |strike, level| match strike {
            Strike::Bash { damage, .. } => Some(at_level(&damage, level)),
            _ => None,
        })?;
        Some(source)
    }

    /// The chain lightning a swing at `on` lets loose where it lands: of the chains a unit
    /// carries, the one that deals most, rolled while off its wait, and only at an enemy unit (no
    /// building, no ward) its bolt reaches (no spell-immune one, for a bolt that does not go
    /// through spell immunity). Its item waits from the roll that hit.
    fn roll_chain(
        &mut self,
        attacker: Entity,
        on: Entity,
        sources: &SourceList,
        potency: ItemPotency,
    ) -> Option<ItemId> {
        let (source, _) = strongest(sources, |strike, _| match strike {
            Strike::Chain { damage, .. } => Some(damage),
            _ => None,
        })?;
        let (Strike::Chain { chance_pct, .. }, Origin::Item { item, .. }) =
            (source.strike, source.origin)
        else {
            return None;
        };
        if !self.aimed_at(attacker, on, source.strike.rolls_at()) {
            return None;
        }
        let odds = self
            .apportion_item_proc_potency(attacker, potency)
            .odds(Odds::percent(chance_pct.clamp(0, 100) as u8));
        if !self.strike_ready(attacker, on, source)
            || !self.rolls_with_odds(attacker, on, source.origin, odds)
        {
            return None;
        }
        self.start_wait(attacker, on, source);
        Some(item)
    }

    /// The split shot a swing at `on` throws besides itself: of the split shots a unit carries,
    /// the one that throws most, rolled only on a swing at an enemy unit (no building, ward or
    /// courier: Splitshot never goes off on one).
    fn roll_split(
        &mut self,
        attacker: Entity,
        on: Entity,
        sources: &SourceList,
    ) -> Option<SplitShot> {
        if self.modifiers.get(attacker).is_some_and(|m| {
            m.active().any(|h| {
                matches!(
                    h.kind.effect_id(),
                    dotaoss_proto::EffectId::FLAK_CANNON
                        | dotaoss_proto::EffectId::MEDUSA_SPLIT_SHOT
                )
            })
        }) {
            return None;
        }
        let (source, _) = strongest(sources, |strike, _| match strike {
            Strike::Split { count, .. } => Some(i32::from(count)),
            _ => None,
        })?;
        let Strike::Split {
            chance_pct,
            count,
            range_bonus,
            angle,
            base_damage,
            pct,
        } = source.strike
        else {
            return None;
        };
        if !self.aimed_at(attacker, on, source.strike.rolls_at()) {
            return None;
        }
        self.rolls(attacker, on, source.origin, chance_pct)
            .then_some(SplitShot {
                inflictor: source.origin.inflictor(),
                count,
                range_bonus,
                angle,
                base_damage,
                pct,
            })
    }

    /// The enemies a split shot of `attacker` throws its extra missiles at, besides `on`: up to
    /// its count of the enemy units it may attack (no building, ward or courier), heroes before
    /// the rest and the nearest first, within its attack range and the shot's `range_bonus` and
    /// within `angle` degrees in front of it.
    pub fn split_targets(
        &self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        shot: SplitShot,
    ) -> Vec<Entity> {
        let Some(from) = self.transform.get(attacker).copied() else {
            return Vec::new();
        };
        let reach = stats.attack_range + rules::units(shot.range_bonus);
        let half_angle = (i64::from(shot.angle.clamp(0, 360)) * 65_536 / 720) as u16;
        // Heroes first, the nearest first among each.
        let mut found: Vec<(bool, i64, Entity)> = self
            .entities
            .iter()
            .filter(|&other| other != on && self.proc_target(attacker, other))
            .filter(|&other| self.reachable(attacker, reach, other))
            .filter_map(|other| {
                let at = self.pos(other)?;
                let gap = dotaoss_core::facing_gap(
                    from.facing,
                    dotaoss_core::facing_towards(from.pos, at),
                );
                let hero = self.kind.get(other) == Some(&UnitKind::Hero);
                (gap <= half_angle).then_some((!hero, at.distance_squared(from.pos), other))
            })
            .collect();
        found.sort();
        found
            .into_iter()
            .take(usize::from(shot.count))
            .map(|(_, _, other)| other)
            .collect()
    }

    /// Whether an item's attack proc reaches `on`: a unit `by` fights, no building, ward or
    /// courier.
    pub fn proc_target(&self, by: Entity, on: Entity) -> bool {
        self.aimed_at(by, on, ProcTargets::EnemyUnits)
    }

    /// Whether a swing of `by` at `on` is one a strike of `targets` rolls on or lands on.
    fn aimed_at(&self, by: Entity, on: Entity, targets: ProcTargets) -> bool {
        let kind = self.kind.get(on).copied();
        let ward = kind.is_some_and(|kind| {
            dotaoss_core::kind_def(kind).target_class == dotaoss_core::TargetClass::Ward
        });
        let unit =
            !ward && !self.structure(on) && kind.is_some() && kind != Some(UnitKind::Courier);
        match targets {
            ProcTargets::Any => true,
            ProcTargets::NoWards => !ward,
            ProcTargets::Units => unit,
            ProcTargets::EnemyUnits => unit && self.foes(by, on),
        }
    }

    fn handle_special_bonus_strike(&mut self, by: Entity, on: Entity, blow: &Landed) -> bool {
        if blow.damage_bonus
            && blow.inflictor == Some(Inflictor::Ability(dotaoss_proto::AbilityId::HEADSHOT))
        {
            if self.foes(by, on) {
                self.lifesteal(by, on, blow.stolen_damage, blow.kind);
            }
            return true;
        }
        if let HitEffect::WukongSoldier { spawned_at, .. } = blow.effect {
            self.on_wukong_soldier_hit(by, spawned_at, on);
            for rider in blow
                .riders
                .iter()
                .filter(|rider| rider.kind == RiderKind::Chain)
            {
                self.let_loose_chain(
                    by,
                    match rider.inflictor {
                        Inflictor::Item(item) => item,
                        Inflictor::Ability(_) | Inflictor::MapRule(_) => continue,
                    },
                    on,
                    blow.at,
                );
            }
            return true;
        }
        false
    }

    fn attack_reaction_allowed(
        &self,
        by: Entity,
        on: Entity,
        policy: AttackReactionPolicy,
    ) -> bool {
        !((policy.living_source && !self.alive(by))
            || (policy.living_target && !self.alive(on))
            || policy
                .passive
                .is_some_and(|passive| !self.passive_active(by, passive))
            || (policy.combat_target
                && (self.structure(on) || self.kind.get(on) == Some(&UnitKind::Ward))))
    }

    /// Answers to the blows that landed this tick: what their attackers'
    /// lifesteal mends, the chain lightning they let loose, and what their
    /// strikes lay on the struck. A swing that missed is not among them; a
    /// strike needs a target that is a unit the attacker's side fights, and
    /// one that lays something a target that lives.
    pub fn land_strikes(&mut self, felt: &[Landed]) {
        for blow in felt.iter().filter(|blow| blow.attack && !blow.reflected) {
            let Some(by) = blow.source.filter(|by| self.entities.contains(*by)) else {
                continue;
            };
            let on = blow.target;
            if self.handle_special_bonus_strike(by, on, blow) {
                continue;
            }
            self.end_wind_walk_on_hit(by, on);
            let allow_cleave = !blow.riders.no_cleave;
            let totem_cleave = self.modifiers.get(by).and_then(|mods| {
                mods.active().find_map(|held| match held.kind {
                    ModifierKind::EnchantTotem { cleave_pct, .. } => Some(i32::from(cleave_pct)),
                    _ => None,
                })
            });
            if let Some(cleave_pct) = totem_cleave {
                self.remove_modifiers_where(by, crate::game::RemovalReason::Consumed, |held| {
                    matches!(held.kind, ModifierKind::EnchantTotem { .. })
                });
                if allow_cleave && self.foes(by, on) && cleave_pct > 0 && !self.wears_illusion(by) {
                    self.cleave_cone(
                        by,
                        Inflictor::Ability(dotaoss_proto::AbilityId::ENCHANT_TOTEM),
                        blow,
                        (cleave_pct, cleave_pct),
                        (
                            Radius::aoe(rules::ENCHANT_TOTEM_SCEPTER_CLEAVE_START),
                            Radius::aoe(rules::ENCHANT_TOTEM_SCEPTER_CLEAVE_END),
                            Radius::aoe(rules::ENCHANT_TOTEM_SCEPTER_CLEAVE_DISTANCE),
                        ),
                    );
                }
                self.ensure_stats(by);
            }
            if self.team.get(by) != self.team.get(on) {
                self.on_attack_landed_viper(by, on, blow.effect, blow.target_hp_before);
                self.on_attack_landed_clinkz(by, on);
                self.on_attack_landed_enchantress(by, on, blow.effect);
                if self.team.get(on).is_some()
                    && blow.inflictor
                        != Some(Inflictor::Ability(dotaoss_proto::AbilityId::HEADSHOT))
                {
                    self.on_attack_landed_dragon_knight(by, on, blow);
                    self.on_attack_landed_batrider(by, on, blow);
                    self.on_attack_landed_treant(by, on, blow);
                    self.on_attack_landed_marci(by, on, blow);
                }
                self.on_attack_landed_venomancer(by, on);
                self.on_attack_landed_bounty_hunter(by, on, blow.effect);
                self.on_attack_landed_drow_ranger(by, on, blow.effect);
                self.on_attack_landed_jakiro(by, on, blow.effect);
                self.on_attack_landed_tusk(by, on, blow.effect);
                if self.attack_reaction_allowed(by, on, TAG_TEAM) {
                    self.on_attack_landed_tag_team(blow);
                }
                self.on_attack_landed_huskar(by, on, blow.effect);
                self.on_attack_landed_ancient_apparition(by, on, blow.effect);
                self.on_attack_landed_overload(blow);
                self.on_attack_landed_doom(by, on, blow.effect);
                self.on_attack_landed_silencer(by, on, blow.effect);
                self.on_attack_landed_obsidian_destroyer(by, on, blow.effect);
            }
            self.on_attack_landed_rattletrap(by, on);
            self.on_attack_landed_templar_assassin(by, on, blow);
            let force_behind = self.wears(by, ModifierKind::TricksOfTheTradePhase);
            self.apply_backstab_hit(by, on, force_behind);
            self.on_attack_landed_life_stealer(by, on, blow.target_hp_before);
            if blow.inflictor != Some(Inflictor::Ability(dotaoss_proto::AbilityId::HEADSHOT))
                && blow.effect != HitEffect::FervorShard
            {
                self.on_attack_landed_troll_warlord(by, on);
            }
            if !self.foes(by, on) {
                self.consume_overpower_charge(by);
                if self.structure(on)
                    && self.team.get(by) != self.team.get(on)
                    && self.team.get(on).is_some()
                {
                    self.on_attack_landed_enemy_structure(by, on, blow);
                }
                continue;
            }
            self.on_attack_landed_bex(by, on);
            self.on_attack_landed_demonicon_warrior(by, on);
            if let Some(item) = blow.riders.echo_slow_item {
                self.on_attack_landed_echo_sabre(by, on, item);
            }
            self.lifesteal(by, on, blow.stolen_damage, blow.kind);
            self.apply_attack_heal(by, on, blow.dealt_damage.ceil());
            self.on_mortal_strike_landed(by, on, blow);
            self.on_blade_dance_crit_landed(by, blow);
            self.on_attack_landed_legion_commander(by, on, blow);
            self.on_attack_landed_ursa(by, on);
            self.on_chaos_strike_landed(by, on, blow);
            self.on_attack_landed_alchemist(by, on);
            self.on_attack_landed_windrunner(by);
            if allow_cleave {
                self.empower_cleave_on_attack(by, on, blow);
            }
            if let Some(vendetta) = blow.vendetta {
                self.on_vendetta_attack_landed(by, on, vendetta);
            }
            self.on_attack_resolved_shredder(by, on);
            if blow.inflictor != Some(Inflictor::Ability(dotaoss_proto::AbilityId::HEADSHOT)) {
                self.return_attack(by, on, blow);
                self.on_attack_landed_counter_helix(by, on);
                self.on_attack_landed_headshot(by, on);
                if self.attack_reaction_allowed(by, on, WITCHCRAFT) {
                    self.on_attack_landed_witchcraft(blow);
                }
                self.on_attack_landed_slark(by, on);
                self.on_attack_landed_storm_surge(by, on);
                self.on_attack_landed_moon_glaives(blow);
                self.on_attack_landed_zeus(by, on, blow.target_hp_before);
                self.on_attack_landed_antimage(by, on);
                self.on_attack_landed_greater_bash(by, on);
                self.on_attack_landed_poison_touch(by, on);
                self.on_attack_landed_winter_wyvern(by, on);
                self.on_quiver_landed(by, on, blow.effect);
                self.on_attack_landed_enigma(by, on);
                self.on_attack_landed_undying(by, on);
                let time_lock_depth = match blow.effect {
                    HitEffect::TimeLockFollowUp { depth } => depth,
                    _ => 0,
                };
                self.on_attack_landed_faceless_void(by, on, time_lock_depth);
                self.on_attack_landed_furion(by, on);
                if self.attack_reaction_allowed(by, on, FEAST)
                    && let Some(factor) =
                        self.attack_lifesteal_factor(by, on, blow.dealt_damage.ceil())
                {
                    self.on_attack_landed_night_stalker(blow, factor);
                }
                self.on_attack_landed_warlock(by, on, blow.dealt_damage.ceil());
                self.on_attack_landed_visage(by, on, blow.dealt_damage.ceil());
                self.on_attack_landed_largo(by, on, blow.dealt_damage);
                self.on_attack_landed_wisp(by, on, blow.inflictor);
                self.on_attack_landed_ogre_magi(by, on);
                self.on_attack_landed_monkey_king(by, on, blow.stolen_damage);
                self.on_attack_landed_abaddon(by, on);
                if matches!(blow.effect, HitEffect::HammerOfPurity { .. })
                    && self.attack_reaction_allowed(by, on, HAMMER)
                {
                    let factor = self.attack_lifesteal_factor(by, on, blow.dealt_damage.ceil());
                    self.on_attack_landed_omniknight(blow, factor);
                }
                self.on_attack_landed_dawnbreaker(by, on, blow.stolen_damage);
                self.on_attack_landed_dark_seer(by, on);
                self.on_attack_landed_bloodseeker(by, on);
                self.on_attack_landed_slardar(by, on);
                self.on_attack_landed_tiny(by, blow);
                self.on_attack_landed_sand_king(by, on);
                self.on_attack_landed_neutral(by, on, blow.dealt_damage, blow.item_potency);
                self.on_attack_landed_phantom_lancer(by, on);
                self.on_attack_landed_naga_siren(by, on);
                self.on_attack_landed_lycan(by, on, blow);
                self.on_attack_landed_beastmaster(by, on);
                self.on_attack_landed_broodmother(by, on);
                self.on_attack_landed_specialists(by, on);
            }
            self.on_attack_landed_techies(by, on);
            if self.wears_fountain_passive(by) {
                let splash = (rules::FOUNTAIN_SPLASH_RADIUS, rules::FOUNTAIN_SPLASH_PCT);
                self.splash(by, None, blow, splash);
            }
            for rider in blow.riders.iter() {
                if let (RiderKind::Chain, Inflictor::Item(item)) = (rider.kind, rider.inflictor) {
                    self.let_loose_chain(by, item, blow.target, blow.at);
                }
            }
            if allow_cleave && !self.wears_illusion(by) {
                let cleave_level = self.carried_level(by, AbilityId::GREAT_CLEAVE);
                if cleave_level > 0 && self.passive_active(by, AbilityId::GREAT_CLEAVE) {
                    let at = usize::from(cleave_level - 1);
                    let pct = self
                        .talented(by, rules::GREAT_CLEAVE_DAMAGE_VALUE, at)
                        .trunc();
                    self.cleave_cone(
                        by,
                        Inflictor::Ability(dotaoss_proto::AbilityId::GREAT_CLEAVE),
                        blow,
                        (pct, pct),
                        (
                            Radius::fixed(rules::GREAT_CLEAVE_START_WIDTH),
                            Radius::aoe(dotaoss_core::ability_rank_value(
                                &rules::GREAT_CLEAVE_END_WIDTH,
                                at,
                            )),
                            Radius::aoe(dotaoss_core::ability_rank_value(
                                &rules::GREAT_CLEAVE_DISTANCE,
                                at,
                            )),
                        ),
                    );
                }
                self.apply_talent_cleave(by, blow);
            }
            if !self.wears_illusion(by)
                && let Some(cleave_pct) = self.modifiers.get(by).and_then(|mods| {
                    mods.active().find_map(|held| match held.kind {
                        ModifierKind::FingerPunch { cleave_pct, .. } => Some(i32::from(cleave_pct)),
                        _ => None,
                    })
                })
            {
                if self.is_non_illusion_hero(on) && self.foes(by, on) {
                    self.apply_finger_grace(by, on, rules::FINGER_GRACE_TICKS);
                }
                let cleaved = self.cleave_cone(
                    by,
                    Inflictor::Ability(dotaoss_proto::AbilityId::FINGER_OF_DEATH),
                    blow,
                    (cleave_pct, cleave_pct),
                    (
                        Radius::aoe(rules::FINGER_CLEAVE_START_WIDTH),
                        Radius::aoe(rules::FINGER_CLEAVE_END_WIDTH),
                        Radius::aoe(rules::FINGER_CLEAVE_DISTANCE),
                    ),
                );
                for other in cleaved {
                    if self.is_non_illusion_hero(other) {
                        self.apply_finger_grace(by, other, rules::FINGER_GRACE_TICKS);
                    }
                }
            }
            for source in self.sources(by).iter() {
                match (source.strike, source.origin) {
                    (Strike::Splash { radius, pct }, _) => {
                        self.splash(by, Some(source.origin.inflictor()), blow, (radius, pct));
                    }
                    (
                        Strike::Cleave {
                            hero_pct,
                            creep_pct,
                            start_radius,
                            end_radius,
                            distance,
                        },
                        Origin::Item { slot, item, .. },
                    ) if allow_cleave => {
                        let reach = |units| self.carried_reach(by, slot, units);
                        let widths = (reach(start_radius), reach(end_radius));
                        let cleaved = self.cleave_within(
                            by,
                            Inflictor::Item(item),
                            blow,
                            (hero_pct, creep_pct),
                            (widths.0, widths.1, rules::units(distance)),
                        );
                        if !cleaved.is_empty() {
                            self.tell_item_proc(item, by, Some(on));
                        }
                    }
                    (_, _) if blow.fatal => {}
                    (
                        strike,
                        Origin::Ability {
                            slot,
                            ability,
                            level,
                        },
                    ) => self.lay_strike(
                        Proc {
                            by,
                            on,
                            slot,
                            ability,
                            level,
                        },
                        strike,
                        blow.riders.petrify_at_windup,
                        matches!(blow.effect, HitEffect::Petrify { .. }),
                    ),
                    // What an item's other strikes do, they did as the swing went off.
                    (_, Origin::Item { .. }) => {}
                }
            }
        }
    }

    /// Lets loose the chain lightning of `item` a swing of `by` carried, where it reached `on`
    /// standing at `at`: it strikes the struck and leaps on from it (its numbers are the item's
    /// [`Strike::Chain`]), and stops as its wielder dies. A dead wielder lets loose none.
    fn apply_talent_cleave(&mut self, attacker: Entity, blow: &Landed) {
        use dotaoss_proto::{AbilityId, TalentSlot};
        let Some(book) = self.abilities.get(attacker) else {
            return;
        };
        let talent = AbilityId::TALENT_CLEAVE_40;
        let Some(def) = dotaoss_core::ability_def(talent) else {
            return;
        };
        let learned = (0..TalentSlot::COUNT)
            .filter_map(TalentSlot::new)
            .any(|slot| book.talents.has(slot) && book.talent_key(slot) == Some(def.key));
        if let Some(dotaoss_core::StatTalent::Cleave(pct)) = learned
            .then(|| dotaoss_core::stat_talent(def.key))
            .flatten()
        {
            self.cleave_cone(
                attacker,
                Inflictor::Ability(talent),
                blow,
                (pct, pct),
                (Radius::aoe(150), Radius::aoe(360), Radius::aoe(650)),
            );
        }
    }

    pub fn let_loose_chain(&mut self, by: Entity, item: ItemId, on: Entity, at: Vec2) {
        if !self.alive(by) {
            return;
        }
        let chain = dotaoss_core::item_def(item).and_then(|def| {
            def.carried.strikes.iter().find_map(|strike| match *strike {
                Strike::Chain {
                    damage,
                    strikes,
                    radius,
                    delay_ms,
                    ..
                } => Some(super::spell_strike::Bolt {
                    damage,
                    targets: strikes,
                    radius,
                    delay_ms,
                    keep_pct: 100,
                    life: crate::game::ChainLife::EndsWithSource,
                }),
                _ => None,
            })
        });
        if let Some(bolt) = chain {
            self.tell_item_proc(item, by, Some(on));
            self.chain_from(by, Inflictor::Item(item), on, at, bolt);
        }
    }

    /// Takes off a blow what its attacker's items do not give it any more as it lands. An attack is
    /// as sure and as critical as it was let go, but what an item adds to it (what it lays, a bash,
    /// a pierce, chain lightning, a critical strike landed as magic) is gone with an item put away
    /// in its flight; its attacker's death takes nothing off. A bash, and what
    /// [`laid_wait_from`] has wait from the impact, comes to nothing too where the item waits by
    /// then (Dota 7.42a, build 7029). Answers whether anything is left of the blow.
    pub fn read_items_at_impact(&self, blow: &mut Hit) -> bool {
        let Some(by) = blow.source else {
            return true;
        };
        if let Some(item) = blow.pierced_by() {
            return self.holds_working(by, item);
        }
        if !blow.attack {
            return true;
        }
        blow.laid.retain(|item| {
            self.holds_working(by, item)
                && (laid_wait_from(item) == AttackMoment::Launch || self.item_rested(by, item))
        });
        blow.laid.mr_item = blow
            .laid
            .mr_item
            .filter(|&item| self.holds_working(by, item));
        blow.riders.retain(|rider| match rider.inflictor {
            Inflictor::Item(item) => self.holds_working(by, item),
            Inflictor::Ability(_) | Inflictor::MapRule(_) => true,
        });
        blow.proc = blow.proc.filter(|proc| match proc.inflictor {
            Inflictor::Item(item) => self
                .item_bash(by, item)
                .is_some_and(|bash| self.strike_ready(by, blow.target, bash)),
            Inflictor::Ability(_) | Inflictor::MapRule(_) => true,
        });
        true
    }

    /// Has an item wait from the blow that just landed with what it gave it.
    pub fn wait_from_impact(&mut self, by: Entity, on: Entity, item: ItemId) {
        if let Some(bash) = self.item_bash(by, item) {
            self.start_wait(by, on, bash);
        } else {
            let slot = self
                .active_item_stacks(by)
                .find_map(|(slot, stack)| (stack.id == item).then_some(slot));
            if let Some(slot) = slot {
                self.hold_back_stack(by, slot, self.item_cooldown(by, item));
            }
        }
    }

    /// Whether a unit carries an item whose passives work. One that has left the match, as an
    /// illusion does when it falls, put nothing away.
    fn holds_working(&self, by: Entity, item: ItemId) -> bool {
        self.inventory.get(by).is_none_or(|bag| {
            bag.neutral
                .as_ref()
                .is_some_and(|slot| slot.artifact.id == item)
                || self
                    .active_item_stacks(by)
                    .any(|(_, stack)| stack.id == item)
        })
    }

    /// Whether no working copy of an item waits.
    fn item_rested(&self, by: Entity, item: ItemId) -> bool {
        self.active_item_stacks(by)
            .all(|(_, stack)| stack.id != item || stack.cooldown == 0)
    }

    /// The bash a unit has of an item it carries.
    fn item_bash(&self, by: Entity, item: ItemId) -> Option<Source> {
        self.sources(by).iter().find(|source| {
            matches!(source.strike, Strike::Bash { .. })
                && matches!(source.origin, Origin::Item { item: had, .. } if had == item)
        })
    }

    /// Lets loose the chain lightning of attacks whose target was dead before they reached it:
    /// Chain Lightning procs "On already dead enemies (i.e. target died before projectile
    /// impact)" (Liquipedia, Maelstrom), from where the target fell.
    pub fn let_loose_orphans(&mut self, orphans: impl IntoIterator<Item = Orphan>) {
        for orphan in orphans {
            for rider in orphan.riders.iter() {
                if let (RiderKind::Chain, Inflictor::Item(item)) = (rider.kind, rider.inflictor)
                    && self.holds_working(orphan.source, item)
                {
                    self.let_loose_chain(orphan.source, item, orphan.target, orphan.at);
                }
            }
        }
    }

    /// Cleaves a swing of `by` that landed ([`World::cleave_within`]) with widths its AoE bonus
    /// widens as it lands.
    pub fn cleave_cone(
        &mut self,
        by: Entity,
        inflictor: Inflictor,
        blow: &Landed,
        shares: (i32, i32),
        (start, end, distance): (Radius, Radius, Radius),
    ) -> AreaTargets {
        let cone = (
            self.resolve_radius(by, start),
            self.resolve_radius(by, end),
            self.resolve_radius(by, distance),
        );
        self.cleave_within(by, inflictor, blow, shares, cone)
    }

    /// How far the item `by` carries in `slot` reaches by being carried, `units` as its script has
    /// them.
    fn carried_reach(&self, by: Entity, slot: usize, units: i32) -> Fixed {
        let stack = self
            .inventory
            .get(by)
            .and_then(|bag| bag.carried_stack(slot));
        stack.map_or(rules::units(units), |stack| {
            self.item_passive_reach(by, stack, units)
        })
    }

    /// Cleaves a swing of `by` that landed: every enemy unit but the struck, no building, ward or
    /// courier, in a trapezoid takes a share of the blow as dealt as physical damage, laid to
    /// `inflictor`, a cleave a damage block answers to. The share goes by what was struck and not
    /// by who stands behind it: `hero_pct` off a hero and `creep_pct` off anything else (Dota
    /// 7.42a, build 7029: a creep behind a hero takes Battle Fury's 60%, a hero behind a creep its
    /// 40%). The trapezoid opens at the attacker towards where the blow landed, `start_radius` to
    /// either side there and `end_radius` at `distance`.
    fn cleave_within(
        &mut self,
        by: Entity,
        inflictor: Inflictor,
        blow: &Landed,
        (hero_pct, creep_pct): (i32, i32),
        (start_radius, end_radius, distance): (Fixed, Fixed, Fixed),
    ) -> AreaTargets {
        let mut hit = self.area_scratch.take();
        if self
            .stats
            .get(by)
            .is_none_or(|stats| !stats.counts_as_melee)
        {
            return hit;
        }
        let Some(from) = self
            .pos(by)
            .filter(|_| self.aimed_at(by, blow.target, ProcTargets::EnemyUnits))
        else {
            return hit;
        };
        let cone = Cone {
            from,
            towards: blow.at,
            start_radius,
            end_radius,
            distance,
        };
        let pct = if self.is_hero_or_spirit_bear(blow.target) {
            hero_pct
        } else {
            creep_pct
        };
        for other in self.positioned_within(from, cone.distance + cone.end_radius) {
            if other == blow.target
                || !self.proc_target(by, other)
                || !self.alive(other)
                || !self.pos(other).is_some_and(|at| cone.holds(at))
            {
                continue;
            }
            hit.push(other);
            self.push_splash_fixed(
                Some(by),
                other,
                blow.dealt_damage.percent(pct).health(),
                Some(inflictor),
                crate::game::Category::Cleave,
            );
        }
        hit
    }

    pub fn push_splash_fixed(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: Fixed,
        inflictor: Option<Inflictor>,
        category: crate::game::Category,
    ) {
        let kind = DamageKind::Physical;
        let share_bp = self.outgoing_damage_amp_bp(source, kind);
        self.hits.push_back(Hit {
            category,
            ..Hit::attack_bonus(
                source,
                dotaoss_core::Credit::from_option(inflictor, dotaoss_core::Credit::Attack),
                target,
                amount,
                kind,
                share_bp,
            )
        });
    }

    /// Whether `by` fights `on` and `on` is a unit its blows leave
    /// something on: another side's, alive, no building and no ward.
    pub fn foes(&self, by: Entity, on: Entity) -> bool {
        self.team.get(by) != self.team.get(on)
            && self.team.get(on).is_some()
            && self.kind.get(on).is_some_and(|kind| {
                !dotaoss_core::kind_def(*kind).structure
                    && dotaoss_core::kind_def(*kind).target_class != dotaoss_core::TargetClass::Ward
            })
    }

    /// Mends an attacker by its lifesteal share of the physical damage it
    /// dealt `on` a foe (see [`Landed::stolen`]). Every lifesteal heals
    /// [`rules::LIFESTEAL_CREEP_PCT`] of itself off what is no hero (an
    /// illusion counts as one) and nothing off a courier (Dota 7.38:
    /// "Lifesteal mechanics are now consistent across every ability", and
    /// "Attack damage against wards, buildings, or couriers" gives none).
    pub fn attack_lifesteal_factor(&self, by: Entity, on: Entity, dealt: i32) -> Option<i32> {
        let &target = self.kind.get(on)?;
        let target_def = dotaoss_core::kind_def(target);
        (dealt > 0
            && target != UnitKind::Courier
            && !target_def.structure
            && target_def.target_class != dotaoss_core::TargetClass::Ward
            && self.living_unit(by))
        .then_some(if self.is_considered_hero(on) {
            100
        } else {
            rules::LIFESTEAL_CREEP_PCT
        })
    }

    fn lifesteal(&mut self, by: Entity, on: Entity, dealt: dotaoss_core::Damage, kind: DamageKind) {
        let veil_magic = kind == DamageKind::Magical && self.pierce_the_veil_magical_attack(by, on);
        if kind != DamageKind::Physical && !veil_magic {
            return;
        }
        let Some(stats) = self.stats.get(by).copied() else {
            return;
        };
        if stats.lifesteal_bp <= 0 {
            return;
        }
        if veil_magic && self.wears_illusion(on) {
            return;
        }
        let Some(creep_pct) = self.attack_lifesteal_factor(by, on, dealt.ceil()) else {
            return;
        };
        let creep_pct = if veil_magic && !self.is_considered_hero(on) {
            rules::SPELL_LIFESTEAL_CREEP_PCT
        } else {
            creep_pct
        };
        super::restoration::lifesteal(
            by,
            dealt
                .ratio(
                    i64::from(stats.lifesteal_bp) * i64::from(creep_pct),
                    i64::from(rules::NOMINAL_BP) * 100,
                )
                .health(),
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
    }

    /// Flat on-attack heal (Possessed Mask): triggers on valid enemy unit attacks even when
    /// attack damage is fully absorbed by a barrier, but never against Fortified/Glyphed targets,
    /// towers, wards, or couriers.
    fn apply_attack_heal(&mut self, by: Entity, on: Entity, dealt: i32) {
        let Some(amount) = self.stats.get(by).map(|s| s.attack_heal).filter(|&a| a > 0) else {
            return;
        };
        if self.attack_lifesteal_factor(by, on, dealt).is_none()
            || self.stats.get(on).is_some_and(|s| s.glyph)
        {
            return;
        }
        let healed = super::restoration::lifesteal(
            by,
            Fixed::from_int(amount),
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        if healed > Fixed::ZERO
            && let Some(item) = self
                .inventory
                .get(by)
                .and_then(|bag| bag.neutral.as_ref())
                .map(|slot| &slot.artifact)
                .filter(|s| {
                    s.mute == 0 && item_def(s.id).is_some_and(|d| d.carried.attack_heal > 0)
                })
                .map(|s| s.id)
        {
            self.tell_healed((by, Inflictor::Item(item)), by, healed.to_int(), 0);
        }
    }

    /// Deals back to `attacker` what the items `victim` carries return of an attack that landed
    /// on it (Blade Mail passive / Chipped Vest): deduplicated per `ItemId` so multiple copies
    /// of the same item (e.g. 2x Blade Mail) never stack passive return.
    fn return_attack(&mut self, attacker: Entity, victim: Entity, blow: &Landed) {
        if self.wears_illusion(victim)
            || self.structure(attacker)
            || !self.foes(victim, attacker)
            || self.stats.get(attacker).is_some_and(|s| s.spell_immune)
        {
            return;
        }
        self.return_ice_armor(attacker, victim);
        let from_hero = self.is_hero_or_spirit_bear(attacker);
        let mut seen = [ItemId(0); rules::INVENTORY_SLOTS + 1];
        let mut seen_len = 0usize;
        for (_, item) in self.carried_slots(victim) {
            if seen[..seen_len].contains(&item) {
                continue;
            }
            if seen_len < seen.len() {
                seen[seen_len] = item;
                seen_len += 1;
            }
            let Some(carried) = item_def(item).map(|def| def.carried) else {
                continue;
            };
            let flat = if from_hero {
                carried.attack_return_hero
            } else {
                carried.attack_return_creep
            };
            let pct = blow.dealt_damage.percent(carried.attack_return_pct);
            let amount = dotaoss_core::Damage::whole(flat).saturating_add(pct);
            if amount > dotaoss_core::Damage::ZERO {
                self.hits.push_back(Hit::returned(
                    victim,
                    attacker,
                    amount,
                    blow.kind,
                    dotaoss_core::Credit::Item(item),
                ));
            }
        }
    }

    fn return_ice_armor(&mut self, attacker: Entity, victim: Entity) {
        const OGRE_ICE_ARMOR: AbilityId = NeutralAbility::IceArmor.id();
        let source = self
            .working_modifiers(victim)
            .find(|held| held.inflictor == Some(Inflictor::Ability(OGRE_ICE_ARMOR)))
            .and_then(|held| held.source);
        let Some(source) = source else {
            return;
        };
        let delta = Self::neutral_stat(
            dotaoss_proto::EffectId::OGRE_MAGI_FROST_ARMOR_SLOW,
            NeutralAbility::IceArmor,
            self.carried_level(source, OGRE_ICE_ARMOR),
        )
        .delta;
        self.lay_stat_mod(
            attacker,
            ModifierKind::stat_mod(
                dotaoss_proto::EffectId::OGRE_MAGI_FROST_ARMOR_SLOW,
                delta,
                dotaoss_core::ModFlags::NONE,
            ),
            source,
            OGRE_ICE_ARMOR,
            dotaoss_core::ogre_ice_armor_slow_ticks(),
        );
    }

    /// Active damage reflection (Blade Mail): returns `damage_return_pct`% of pre-reduction
    /// non-reflected, non-removal damage back to the attacker as the same damage kind.
    pub fn return_active_damage(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.reflected || blow.removal || blow.raw_amount == dotaoss_core::Damage::ZERO {
                continue;
            }
            let Some(attacker) = blow.source.filter(|&by| self.entities.contains(by)) else {
                continue;
            };
            let victim = blow.target;
            if attacker == victim
                || self.wears_illusion(victim)
                || self.structure(attacker)
                || !self.foes(victim, attacker)
                || self.stats.get(attacker).is_some_and(|s| s.spell_immune)
            {
                continue;
            }
            let return_pct = self
                .stats
                .get(victim)
                .map_or(0, |stats| stats.damage_return_pct);
            if return_pct <= 0 {
                continue;
            }
            let amount = blow.raw_amount.percent(return_pct);
            if amount == dotaoss_core::Damage::ZERO {
                continue;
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
    }

    /// Mends the dealers of the blows felt by their spell lifesteal share of
    /// what each took (Dota 7.38): physical and magical damage of spells
    /// ([`Landed::spell`]) and the magic riding with an attack, pure damage of spells only for
    /// a dealer with an active Succubus (build 6997: a pure Laser mends Tinker nothing through
    /// a Voodoo Mask), never an attack's own blow or what splashes off one, and nothing off
    /// an ally, an illusion, a building or a ward (nor a courier, whose
    /// health counted in hits no spell takes). Lifesteal uses the health the blow took.
    pub fn steal_spell_life(&mut self, felt: &[Landed]) {
        let eligible;
        let felt = if felt.iter().any(|blow| blow.spell_lifestolen) {
            eligible = felt
                .iter()
                .copied()
                .filter(|blow| !blow.spell_lifestolen)
                .collect::<Vec<_>>();
            eligible.as_slice()
        } else {
            felt
        };
        if felt.is_empty() {
            return;
        }
        self.on_damage_landed_open_wounds(felt);
        for blow in felt {
            self.heal_target_nuke(blow);
            let Some(by) = blow.source.filter(|by| self.entities.contains(*by)) else {
                continue;
            };
            let has_succubus = self.has_active_succubus(by);
            let spell = match blow.kind {
                DamageKind::Pure => blow.spell && has_succubus,
                DamageKind::Physical => blow.spell,
                DamageKind::Magical => true,
            };
            let base_pct = self
                .stats
                .get(by)
                .map_or(0, |stats| stats.spell_lifesteal_pct);
            let on = blow.target;
            let target = self.kind.get(on).copied();
            if !spell
                || blow.removal
                || blow.reflected
                || blow.amount <= 0
                || !self.foes(by, on)
                || self.wears(on, ModifierKind::Illusion)
                || !self.living_unit(by)
            {
                continue;
            }
            let (proximity, scale) = if has_succubus {
                self.succubus_lifesteal_pct_ratio(by, on)
            } else {
                (0, 1)
            };
            let total = i64::from(base_pct) * scale + proximity;
            if total <= 0 {
                continue;
            }
            let creep_pct = if target == Some(UnitKind::Hero) {
                100
            } else {
                rules::SPELL_LIFESTEAL_CREEP_PCT
            };
            let basis = if blow.fatal {
                blow.mitigated
            } else {
                dotaoss_core::Damage::fixed(blow.health_lost.min(blow.target_hp_before))
            };
            super::restoration::lifesteal(
                by,
                basis
                    .ratio(total * i64::from(creep_pct), scale * 10_000)
                    .health(),
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
        }
    }

    /// One strike besides the splash, on a target that lives.
    fn lay_strike(
        &mut self,
        given: Proc,
        strike: Strike,
        petrify_at_windup: Option<bool>,
        manual_petrify: bool,
    ) {
        match strike {
            Strike::Disarm { hits, ms, .. } => {
                self.steal_weapon(given, hits, at_level(&ms, given.level));
            }
            Strike::Break { ms } => {
                if self.cooled_down(given) {
                    self.start_cooldown(given);
                    let ticks = ticks_of_ms(ms);
                    self.put_modifier(
                        given.on,
                        Modifier::new(
                            ModifierKind::Broken,
                            Some(given.by),
                            given.inflictor(),
                            Some(ticks),
                        ),
                    );
                }
            }
            Strike::Lay {
                hero_ms, other_ms, ..
            } => {
                let hero = self.is_hero_or_spirit_bear(given.on);
                self.lay_debuff(given, ticks_of_ms(if hero { hero_ms } else { other_ms }));
            }
            Strike::Petrify { below_pct, ms, .. } => self.petrify(
                given,
                below_pct,
                at_level(&ms, given.level),
                petrify_at_windup,
                manual_petrify,
            ),
            Strike::Crit { .. }
            | Strike::Splash { .. }
            | Strike::Bash { .. }
            | Strike::Cleave { .. }
            | Strike::Chain { .. }
            | Strike::Split { .. } => {}
        }
    }

    /// Counts a blow towards a disarm; the `hits`th, with the ability off
    /// its wait, disarms the target for `ms` and starts the wait. The count
    /// is only kept while the ability is ready.
    fn steal_weapon(&mut self, given: Proc, hits: u8, ms: i32) {
        if !self.cooled_down(given) {
            return;
        }
        let counted = self
            .modifiers
            .get(given.on)
            .and_then(|on_it| on_it.spell(given.ability, Some(given.by)))
            .map_or(0, |held| match held.kind {
                ModifierKind::Spell { amount, .. } => amount,
                _ => 0,
            })
            + 1;
        if counted >= u16::from(hits) {
            self.take_spell(given.on, given.ability, given.by);
            self.start_cooldown(given);
            self.put_modifier(
                given.on,
                Modifier::new(
                    ModifierKind::Disarmed,
                    Some(given.by),
                    given.inflictor(),
                    Some(ticks_of_ms(ms)),
                ),
            );
            return;
        }
        let kind = ModifierKind::Spell {
            ability: given.ability,
            level: given.level,
            amount: counted,
        };
        let held = Modifier::new(
            kind,
            Some(given.by),
            given.inflictor(),
            Some(rules::STRIKE_COUNTER_TICKS),
        );
        self.modifiers.put_raw(given.on, held);
    }

    /// Takes a spell's modifier from one source off a unit.
    fn take_spell(&mut self, on: Entity, ability: NeutralAbility, source: Entity) {
        self.remove_modifiers_where(on, crate::game::RemovalReason::Removed, |held| {
            matches!(held.kind, ModifierKind::Spell { ability: it, .. } if it == ability)
                && held.source == Some(source)
        });
    }

    /// Lays a strike's debuff for `ticks`. Its damage beats on whole
    /// seconds counted from the first blow: a blow that refreshes it keeps
    /// the beat it had.
    fn lay_debuff(&mut self, given: Proc, ticks: u32) {
        let phase = self
            .modifiers
            .get(given.on)
            .and_then(|on_it| on_it.spell(given.ability, Some(given.by)))
            .map_or(
                (self.tick % rules::TICKS_PER_SECOND) as u16,
                |held| match held.kind {
                    ModifierKind::Spell { amount, .. } => amount,
                    _ => 0,
                },
            );
        let kind = ModifierKind::Spell {
            ability: given.ability,
            level: given.level,
            amount: phase,
        };
        let held = Modifier::new(kind, Some(given.by), given.inflictor(), Some(ticks));
        self.put_modifier(given.on, held);
    }

    fn on_attack_landed_enemy_structure(&mut self, by: Entity, on: Entity, blow: &Landed) {
        if blow.inflictor != Some(Inflictor::Ability(dotaoss_proto::AbilityId::HEADSHOT)) {
            self.on_attack_landed_tiny(by, blow);
        }
        self.on_attack_landed_windrunner(by);
        self.on_attack_landed_abaddon(by, on);
    }

    /// Book of the Dead Demonic Warrior passive Mana Break (build 6997 rank 3: burns 50 mana
    /// and deals 50% of burned mana as physical bonus damage; respects Break and Debuff Immunity).
    fn on_attack_landed_demonicon_warrior(&mut self, by: Entity, on: Entity) {
        let is_warrior = self
            .def
            .get(by)
            .is_some_and(|def| def.0.template == dotaoss_core::NECRONOMICON_WARRIOR.template);
        if !is_warrior || self.broken(by) || !self.alive(on) || self.is_debuff_immune(on) {
            return;
        }
        let Some(pool) = self.mana.get_mut(on) else {
            return;
        };
        let burn = Fixed::from_int(50).min(pool.mana.max(Fixed::ZERO));
        if burn <= Fixed::ZERO {
            return;
        }
        pool.mana -= burn;
        let bonus = burn.mul_ratio(50, 100);
        if bonus > Fixed::ZERO {
            self.hits.push_back(Hit {
                spell: false,
                ..Hit::spell_damage(
                    Some(by),
                    dotaoss_core::Credit::World,
                    on,
                    bonus,
                    DamageKind::Physical,
                )
                .unamplified()
            });
        }
    }

    pub(crate) fn below_petrify_threshold(&self, by: Entity, below_pct: i32) -> bool {
        if self.is_player_owned_unit(by) {
            return true;
        }
        self.stats
            .get(by)
            .zip(self.health.get(by))
            .is_some_and(|(stats, health)| {
                i64::from(health.hp.raw) * 100 < i64::from(stats.max_hp.raw) * i64::from(below_pct)
            })
    }

    /// A blow off its wait, begun below `below_pct` of the bearer's health,
    /// roots the target and burns it. An instant strike samples at release.
    fn petrify(
        &mut self,
        given: Proc,
        below_pct: i32,
        ms: i32,
        at_windup: Option<bool>,
        manual: bool,
    ) {
        if !manual {
            if !self.ability_auto_cast(given.by, given.ability.id()) {
                return;
            }
            let hurt =
                at_windup.unwrap_or_else(|| self.below_petrify_threshold(given.by, below_pct));
            if !hurt || self.silenced(given.by) || !self.cooled_down(given) {
                return;
            }
            self.start_cooldown(given);
        }
        let base = ticks_of_ms(ms);
        let probe = ModifierKind::Spell {
            ability: given.ability,
            level: given.level,
            amount: 0,
        };
        let ticks = resisted_ticks(&self.stats, given.on, probe, base);
        let burn = ModifierKind::Spell {
            ability: given.ability,
            level: given.level,
            amount: ticks as u16,
        };
        if self.modifiers.contains(given.on) {
            self.modifiers.put_raw(
                given.on,
                Modifier::new(burn, Some(given.by), given.inflictor(), Some(ticks)),
            );
        }
    }

    /// Every other enemy of `by` within `radius` of the struck, no building
    /// and no ward, takes `pct` percent of the blow as physical damage, laid
    /// to `inflictor`: a neutral's passive, or nothing for the fountain's own
    /// shot.
    fn splash(
        &mut self,
        by: Entity,
        inflictor: Option<Inflictor>,
        blow: &Landed,
        (radius, pct): (i32, i32),
    ) {
        let reach = rules::units(self.devour_ability_radius(by, inflictor, radius));
        for other in self.entities.iter().collect::<Vec<_>>() {
            if other != blow.target
                && self.foes(by, other)
                && self.alive(other)
                && self.pos(other).is_some_and(|at| at.within(blow.at, reach))
            {
                self.push_splash_fixed(
                    Some(by),
                    other,
                    blow.dealt_damage.percent(pct).health(),
                    inflictor,
                    crate::game::Category::Plain,
                );
            }
        }
    }

    /// Whether a strike's ability is off its wait.
    fn cooled_down(&self, given: Proc) -> bool {
        self.abilities
            .get(given.by)
            .and_then(|book| book.slot(given.slot))
            .is_some_and(|state| state.cooldown == 0)
    }

    /// Starts the wait of a strike's ability.
    fn start_cooldown(&mut self, given: Proc) {
        let base = ability_cooldown(given.ability.id(), given.level);
        let ticks = self.cooldown_after_rate(given.by, base);
        if let Some(state) = self
            .abilities
            .get_mut(given.by)
            .and_then(|book| book.slots.get_mut(given.slot))
        {
            state.cooldown = ticks;
        }
    }

    /// The damage a debuff laid by a strike does on this tick, if it is
    /// due: a lay's magical beat each whole second, a petrify's physical
    /// one every tenth.
    pub fn spell_pulse(
        &mut self,
        on: Entity,
        modifier: Modifier,
        (ability, level, amount): (NeutralAbility, u8, u16),
    ) {
        let Spell::Strike(strike) = *ability.spell() else {
            return;
        };
        let left = modifier.ticks_left.unwrap_or(0);
        match strike {
            Strike::Lay { dps, .. } => {
                let damage = at_level(&dps, level);
                let due = self.tick % rules::TICKS_PER_SECOND == u32::from(amount);
                if damage > 0 && due && self.alive(on) {
                    self.push_hit(
                        modifier.source,
                        on,
                        damage,
                        DamageKind::Magical,
                        modifier.inflictor,
                    );
                }
            }
            Strike::Petrify { dps, .. } => {
                let elapsed = u32::from(amount).saturating_sub(left);
                if elapsed > 0 && beats(elapsed, period_of(PETRIFY_BEAT)) && self.alive(on) {
                    let damage = dps * PETRIFY_BEAT as i32 / rules::TICKS_PER_SECOND as i32;
                    self.push_hit(
                        modifier.source,
                        on,
                        damage,
                        DamageKind::Physical,
                        modifier.inflictor,
                    );
                }
            }
            _ => {}
        }
    }
}
