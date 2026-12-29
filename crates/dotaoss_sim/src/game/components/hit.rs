//! A blow on its way to being felt.

use dotaoss_core::{AmpRule, Credit, Damage, DamageFlags, ItemPotency, rules};
use dotaoss_proto::{AbilityId, DamageKind, Inflictor, ItemId};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{CastOrigin, Entity};

/// Damage that has been dealt and not yet taken off anybody, queued on
/// [`World::hits`](crate::game::World::hits) and felt within the tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Hit {
    /// Who dealt it. The handle may outlive the body.
    pub source: Option<Entity>,
    /// Explicit non-default attribution for this blow. Wire [`Inflictor`] is derived via
    /// [`Hit::inflictor`].
    pub credit: Credit,
    pub target: Entity,
    /// Before amplification, armor and resistance.
    pub amount: Damage,
    pub kind: DamageKind,
    /// Which of its dealer's amplifications it takes. One that no amplification touches says so
    /// with [`DamageFlags::NO_SPELL_AMPLIFICATION`], see [`Hit::unamplified`].
    pub amp: AmpRule,
    /// What a copied cast bound into it: an echo's potency, a soulbound copy's bonus.
    #[state_hash(ext = 0xBE)]
    pub origin: CastOrigin,
    /// Whether it is a swing of the attacker's weapon. Only such a blow can
    /// be evaded.
    pub attack: bool,
    /// Whether a spell dealt it: an ability or an item used, or what one
    /// laid. False for an attack's own blow and for what rides with or
    /// splashes off one, so Dota's spell lifesteal knows it apart.
    pub spell: bool,
    /// Who swung it, for health counted in hits: set on a swing's own blow,
    /// absent for whatever no swing dealt.
    pub striker: Option<dotaoss_core::Striker>,
    /// Whether it goes through evasion.
    pub pierces: bool,
    /// Whether it was thrown at a target on higher ground, which adds
    /// Dota's 25% uphill miss to what the target evades with.
    pub uphill: bool,
    /// What else the blow does.
    pub effect: HitEffect,
    /// The items whose passive the blow lays on the struck before its damage
    /// lands: an attack's, its own blow only.
    pub laid: Laid,
    /// Whether it removes health rather than dealing damage (Dota's HP
    /// Removal): it sets off nothing that answers to damage.
    pub removal: bool,
    /// Whether it stops one short of the last point (Dota's non-lethal
    /// damage): held to that after every amplification and cut, so no
    /// amplification makes it lethal.
    pub spares: bool,
    /// The REACTIVE damage flag (`DOTA_DAMAGE_FLAG_REFLECTION` or
    /// ward-owned attack): never reflects damage back to `source` and never
    /// triggers hero-owned attack/spell lifesteal or on-attack procs.
    pub reflected: bool,
    /// Whether this spell damage pierces Debuff Immunity (relevant for Pure spell damage).
    pub pierces_immunity: bool,
    /// Allegiance captured by a blockable spell projectile.
    pub blockable_source_team: Option<dotaoss_proto::Team>,
    pub proc: Option<AttackProc>,
    /// What the attack's item procs let loose once it lands: its own blow only.
    pub riders: Riders,
    /// What the blow is besides an attack's own, where a rule answers to it.
    pub category: Category,
    /// Suppresses attack lifesteal on this blow (e.g. Flak Cannon secondary projectiles).
    #[state_hash(ext = 0xB9)]
    pub no_lifesteal: bool,
    /// True only when Chaos Knight's Chaos Strike was the winning critical strike on this blow.
    #[state_hash(ext = 0xBC)]
    pub chaos_strike: bool,
    /// Vendetta travels with the breaking attack independently of its attack modifier.
    #[state_hash(ext = 0x88)]
    pub vendetta: Option<VendettaStrike>,
    #[state_hash(ext = 0x90)]
    pub tidebringer: Option<TidebringerStrike>,
    /// Item proc attributed to this blow for client `EventKind::ItemProc` projection.
    #[state_hash(skip = "client item-proc event provenance")]
    pub proc_item: Option<ItemId>,
    /// Bonus debuff duration amplification (%) carried by a reflected cast onto hit-borne debuffs.
    #[state_hash(ext = 0xCA, default = 0)]
    pub reflect_debuff_amp_pct: i16,
}

/// The outgoing share an attack is dealt at, in basis points: its attacker's as it swings, which its
/// missile carries along ([`AmpRule::Attack`]). No spell has one, which reads its dealer's
/// amplification as it lands ([`AmpRule::Live`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AttackShare(pub i32);

impl AttackShare {
    pub const NOMINAL: Self = Self(rules::NOMINAL_BP);
}

impl Hit {
    /// Explicit attribution stored on this blow.
    #[must_use]
    pub const fn credit(&self) -> Credit {
        self.credit
    }

    /// Wire [`Inflictor`] projected from [`Self::credit`].
    #[must_use]
    pub const fn inflictor(&self) -> Option<Inflictor> {
        self.credit.inflictor()
    }

    /// A spell's blow with standard defaults, requiring explicit [`Credit`], amplified by what
    /// its dealer has when it lands.
    pub fn spell_damage(
        source: Option<Entity>,
        credit: Credit,
        target: Entity,
        amount: impl Into<Damage>,
        kind: DamageKind,
    ) -> Self {
        Self {
            source,
            credit,
            target,
            amount: amount.into(),
            kind,
            amp: AmpRule::Live,
            origin: CastOrigin::Primary,
            attack: false,
            spell: true,
            striker: None,
            pierces: false,
            uphill: false,
            effect: HitEffect::None,
            laid: Laid::NONE,
            proc: None,
            riders: Riders::NONE,
            category: Category::Plain,
            blockable_source_team: None,
            removal: false,
            spares: false,
            reflected: false,
            pierces_immunity: false,
            no_lifesteal: false,
            chaos_strike: false,
            vendetta: None,
            tidebringer: None,
            proc_item: None,
            reflect_debuff_amp_pct: 0,
        }
    }

    /// Damage that rides or splashes off an attack: no spell's, requiring explicit [`Credit`],
    /// dealt at the attacker's outgoing share as the attack itself is.
    pub fn attack_bonus(
        source: Option<Entity>,
        credit: Credit,
        target: Entity,
        amount: impl Into<Damage>,
        kind: DamageKind,
        share_bp: i32,
    ) -> Self {
        Self {
            spell: false,
            ..Self::spell_damage(source, credit, target, amount, kind).at_share(share_bp)
        }
    }

    /// Deals this blow at an attack's outgoing share, leaving its dealer's spell amplification out.
    pub const fn at_share(mut self, share_bp: i32) -> Self {
        self.amp = AmpRule::Attack(share_bp);
        self
    }

    /// Deals an attack's own blow at the share of its swing: a magical one takes the spell
    /// amplification its dealer has as it lands besides.
    pub const fn swung_at(mut self, share: AttackShare) -> Self {
        self.amp = match self.kind {
            DamageKind::Magical => AmpRule::MagicalAttack(share.0),
            DamageKind::Physical | DamageKind::Pure => AmpRule::Attack(share.0),
        };
        self
    }

    /// Marks this blow so no amplification of its dealer's raises it.
    pub const fn unamplified(self) -> Self {
        self.with_flags(DamageFlags::NO_SPELL_AMPLIFICATION)
    }

    /// Whether spell amplification leaves this blow alone. Dota 7.42a (build 7029): no other flag
    /// stops it, neither reflection's nor health removal's.
    pub const fn is_unamplified(&self) -> bool {
        self.laid.damage_flags & DamageFlags::NO_SPELL_AMPLIFICATION.bits() != 0
    }

    /// Whether spell amplification raises this blow: its dealer's, and what its target takes more
    /// of spells. One dealt at an attack's share takes neither, whatever it is besides.
    pub const fn takes_spell_amp(&self) -> bool {
        self.spell
            && !self.is_unamplified()
            && !matches!(self.amp, AmpRule::Attack(_) | AmpRule::MagicalAttack(_))
    }

    /// Binds what a copied cast makes of this blow.
    pub const fn with_origin(mut self, origin: CastOrigin) -> Self {
        self.origin = origin;
        self
    }

    /// Marks this blow so it does not break Blink Dagger or breakable consumables.
    pub const fn with_no_cancel(self) -> Self {
        self.with_flags(DamageFlags::NO_CANCEL)
    }

    /// What an item sends back of a blow at its wearer (Blade Mail, Chipped Vest): a reflection a
    /// damage block answers to.
    pub fn returned(
        source: Entity,
        target: Entity,
        amount: impl Into<Damage>,
        kind: DamageKind,
        credit: Credit,
    ) -> Self {
        Self {
            category: Category::Returned,
            ..Self::reflection(Some(source), target, amount, kind, credit)
        }
    }

    /// Damage sent back at whoever dealt it: neither an attack's nor a spell's, and unamplified.
    pub fn reflection(
        source: Option<Entity>,
        target: Entity,
        amount: impl Into<Damage>,
        kind: DamageKind,
        credit: Credit,
    ) -> Self {
        let mut hit = Self::spell_damage(source, credit, target, amount, kind)
            .with_reactive()
            .unamplified();
        hit.spell = false;
        hit
    }

    /// The magical damage `item`'s pierce adds to an attack. It is the attack's own damage: nobody
    /// is told of an inflictor (Dota 7.42a, build 7029: Javelin's and Monkey King Bar's alike).
    pub fn pierce(
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        item: ItemId,
        share_bp: i32,
    ) -> Self {
        Self {
            proc_item: Some(item),
            ..Self::attack_bonus(
                source,
                Credit::Attack,
                target,
                amount,
                DamageKind::Magical,
                share_bp,
            )
        }
        .unamplified()
    }

    /// The item whose pierce this blow is ([`Hit::pierce`]).
    pub const fn pierced_by(&self) -> Option<ItemId> {
        if self.attack || self.inflictor().is_some() {
            None
        } else {
            self.proc_item
        }
    }

    pub const fn structure_class_pct(self) -> Option<i32> {
        match self.effect {
            HitEffect::CreepBuildingAttack { class_pct } => Some(class_pct),
            _ => self.laid.structure_class_pct,
        }
    }

    pub const fn with_reactive(self) -> Self {
        self.with_flags(
            DamageFlags::REFLECTION
                .union(DamageFlags::NO_LIFESTEAL)
                .union(DamageFlags::NO_SPELL_LIFESTEAL),
        )
    }

    /// Canonical non-lethal health cost (`HEALTH_COST | NON_LETHAL | NO_SPELL_AMPLIFICATION |
    /// NO_SPELL_LIFESTEAL | IGNORES_BARRIERS`), mitigated by `kind` (e.g. MR for Magical).
    pub fn health_cost(
        source: Option<Entity>,
        credit: Credit,
        target: Entity,
        amount: impl Into<Damage>,
        kind: DamageKind,
    ) -> Self {
        let mut hit = Self::spell_damage(source, credit, target, amount, kind).with_flags(
            DamageFlags::HEALTH_COST
                .union(DamageFlags::NON_LETHAL)
                .union(DamageFlags::NO_SPELL_AMPLIFICATION)
                .union(DamageFlags::NO_SPELL_LIFESTEAL)
                .union(DamageFlags::IGNORES_BARRIERS),
        );
        hit.spell = false;
        hit
    }

    pub const fn with_flags(mut self, flags: DamageFlags) -> Self {
        self.laid.damage_flags |= flags.bits();
        self.removal |= flags.contains(DamageFlags::HPLOSS);
        self.reflected |= flags.contains(DamageFlags::REFLECTION);
        self.spares |= flags.contains(DamageFlags::NON_LETHAL);
        self.no_lifesteal |= flags.contains(DamageFlags::NO_LIFESTEAL);
        self
    }

    /// Unified orthogonal damage flags, merging `DamageFlags` bits with legacy bool fields.
    pub const fn flags(self) -> DamageFlags {
        let mut bits = self.laid.damage_flags;
        if self.removal {
            bits |= DamageFlags::HPLOSS.bits();
        }
        if self.reflected {
            bits |= DamageFlags::REFLECTION.bits();
        }
        if self.spares {
            bits |= DamageFlags::NON_LETHAL.bits();
        }
        if self.no_lifesteal {
            bits |= DamageFlags::NO_LIFESTEAL.bits();
        }
        DamageFlags(bits)
    }

    pub const fn set_flag(&mut self, flag: DamageFlags, on: bool) {
        if on {
            self.laid.damage_flags |= flag.bits();
        } else {
            self.laid.damage_flags &= !flag.bits();
        }
    }

    pub const fn with_effect(mut self, effect: HitEffect) -> Self {
        self.effect = effect;
        self
    }

    pub const fn with_pierces(mut self, pierces: bool) -> Self {
        self.pierces = pierces;
        self
    }

    pub const fn with_removal(mut self, removal: bool) -> Self {
        self.removal = removal;
        self.set_flag(DamageFlags::HPLOSS, removal);
        self
    }

    pub const fn with_reflected(mut self, reflected: bool) -> Self {
        self.reflected = reflected;
        self.set_flag(DamageFlags::REFLECTION, reflected);
        self
    }

    pub const fn with_spares(mut self, spares: bool) -> Self {
        self.spares = spares;
        self.set_flag(DamageFlags::NON_LETHAL, spares);
        self
    }

    pub const fn with_no_lifesteal(mut self, no_lifesteal: bool) -> Self {
        self.no_lifesteal = no_lifesteal;
        self.set_flag(DamageFlags::NO_LIFESTEAL, no_lifesteal);
        self
    }

    pub const fn with_pierces_immunity(mut self, pierces_immunity: bool) -> Self {
        self.pierces_immunity = pierces_immunity;
        self
    }
}

/// Explicit blow attribution hashes distinctly across every [`Credit`] variant.
impl StateHash for Credit {
    fn state_hash(&self, fnv: &mut Fnv) {
        match *self {
            Self::Attack => fnv.u8(0),
            Self::Ability(id) => {
                fnv.u8(1);
                id.state_hash(fnv);
            }
            Self::Item(id) => {
                fnv.u8(2);
                id.state_hash(fnv);
            }
            Self::MapRule(rule) => {
                fnv.u8(3);
                (rule as u8).state_hash(fnv);
            }
            Self::Body => fnv.u8(4),
            Self::World => fnv.u8(5),
        }
    }
}

#[cfg(any(test, feature = "testing"))]
impl Specimen for Credit {
    fn low() -> Self {
        Self::Attack
    }

    fn high() -> Self {
        Self::World
    }
}

/// Whole damage hashes as the whole points it is.
impl StateHash for Damage {
    fn state_hash(&self, fnv: &mut Fnv) {
        let (whole, fraction) = self.parts();
        whole.state_hash(fnv);
        if fraction != 0 {
            fnv.u8(0xC1);
            fraction.state_hash(fnv);
        }
    }
}

#[cfg(any(test, feature = "testing"))]
impl Specimen for Damage {
    fn low() -> Self {
        Self::ZERO
    }

    fn high() -> Self {
        Self::fixed(dotaoss_proto::Fixed::from_ratio(3, 2))
    }
}

impl StateHash for AmpRule {
    fn state_hash(&self, fnv: &mut Fnv) {
        match self {
            Self::Live => fnv.u8(0),
            Self::Attack(bp) => {
                fnv.u8(1);
                bp.state_hash(fnv);
            }
            Self::MagicalAttack(bp) => {
                fnv.u8(3);
                bp.state_hash(fnv);
            }
        }
    }
}

#[cfg(any(test, feature = "testing"))]
impl Specimen for AmpRule {
    fn low() -> Self {
        Self::Live
    }

    fn high() -> Self {
        Self::MagicalAttack(1)
    }
}

pub const EMPTY_LAID_ITEM: u16 = u16::MAX;

/// The items whose passive an attack's blow lays on the struck (Dota's
/// attack modifiers), each item once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct Laid {
    pub items: [u16; rules::INVENTORY_SLOTS],
    pub potency: ItemPotency,
    /// Packed [`DamageFlags`] carried by the enclosing [`Hit`].
    pub damage_flags: u16,
    /// Separate non-cooldown-gated magic resistance reduction item laid on this attack (Parasma).
    pub mr_item: Option<ItemId>,
    /// Captured class coefficient when a structure attack carries another effect.
    pub structure_class_pct: Option<i32>,
}

impl Laid {
    /// Nothing laid.
    pub const NONE: Laid = Self::new(ItemPotency::FULL);

    pub const fn new(potency: ItemPotency) -> Self {
        Self {
            items: [EMPTY_LAID_ITEM; rules::INVENTORY_SLOTS],
            potency,
            damage_flags: 0,
            mr_item: None,
            structure_class_pct: None,
        }
    }

    /// The items, in the order they were added.
    pub fn items(&self) -> impl Iterator<Item = ItemId> + '_ {
        self.items
            .iter()
            .copied()
            .filter(|&raw| raw != EMPTY_LAID_ITEM)
            .map(ItemId)
    }

    /// Adds `item` unless it is in already; past an inventory's worth, none.
    pub fn add(&mut self, item: ItemId) {
        if item.0 == EMPTY_LAID_ITEM || self.items.contains(&item.0) {
            return;
        }
        if let Some(free) = self.items.iter_mut().find(|slot| **slot == EMPTY_LAID_ITEM) {
            *free = item.0;
        }
    }

    /// Takes out every item `keep` turns down; the rest stay in their order.
    pub fn retain(&mut self, keep: impl Fn(ItemId) -> bool) {
        let kept = *self;
        self.items = [EMPTY_LAID_ITEM; rules::INVENTORY_SLOTS];
        for item in kept.items().filter(|&item| keep(item)) {
            self.add(item);
        }
    }
}

impl Default for Laid {
    fn default() -> Self {
        Self::NONE
    }
}

/// A blow that lays nothing or uses full potency keeps its existing hash.
impl StateHash for Laid {
    fn state_hash(&self, fnv: &mut Fnv) {
        for item in self.items() {
            item.0.state_hash(fnv);
        }
        if self.items[0] != EMPTY_LAID_ITEM && self.potency != ItemPotency::FULL {
            u16::MAX.state_hash(fnv);
            self.potency.state_hash(fnv);
        }
        if let Some(mr) = self.mr_item {
            (u16::MAX - 1).state_hash(fnv);
            mr.0.state_hash(fnv);
        }
        if let Some(class_pct) = self.structure_class_pct {
            (u16::MAX - 2).state_hash(fnv);
            class_pct.state_hash(fnv);
        }
        if self.damage_flags != 0 {
            (u16::MAX - 3).state_hash(fnv);
            self.damage_flags.state_hash(fnv);
        }
    }
}

/// What a blow is, where a rule answers to it: a damage block takes its share off an attack's own
/// blow, off a cleave of one and off what an item sends back, off no other blow; the match tells
/// which of its blows struck critically.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Specimen)]
#[specimen(low = Plain, high = Cleave)]
pub enum Category {
    /// Anything but a cleave or a critical strike: a spell's, what rides with an attack, a splash.
    #[default]
    Plain,
    /// What a cleave deals off an attack that landed.
    Cleave,
    /// An attack's own blow when it struck critically.
    Critical,
    /// Bonus damage emitted by an on-damage amplifier.
    DamageBonus,
    /// What an item sends back of a blow at its wearer.
    Returned,
    /// What a glaive in orbit deals of its owner's attack damage.
    Glaive,
    /// Attack-damage physical bonus emitted by an ability (blocked by physical damage block).
    AttackDamage,
}

impl Category {
    /// Whether a damage block answers to such a blow of no attack's own. Dota 7.42a (build 7029):
    /// Kraken Shell stops what Blade Mail and Chipped Vest send back, and nothing of Retaliate,
    /// Slithereen Crush, Quill Spray, Wild Axes or Shadow Wave. A melee hero's own block stops
    /// part of what Lunar Orbit deals, and physical blocks also answer to ability-emitted attack
    /// damage (such as Shadowraze's level 25 attack-damage bonus).
    pub const fn meets_damage_block(self) -> bool {
        matches!(
            self,
            Category::Cleave | Category::Returned | Category::Glaive | Category::AttackDamage
        )
    }
}

/// A plain blow hashes as one before the field was.
impl StateHash for Category {
    fn state_hash(&self, fnv: &mut Fnv) {
        match self {
            Category::Plain => {}
            Category::Cleave => fnv.u8(1),
            Category::Critical => fnv.u8(2),
            Category::DamageBonus => fnv.u8(3),
            Category::Returned => fnv.u8(4),
            Category::Glaive => fnv.u8(5),
            Category::AttackDamage => fnv.u8(6),
        }
    }
}

/// An attack can carry a magical critical strike, chain lightning, and an ability damage bonus.
pub const MAX_RIDERS: usize = 3;

/// What an attack's procs let loose if it lands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Specimen)]
pub struct Riders {
    pub items: [Option<Rider>; MAX_RIDERS],
    /// Shadow Realm's magical damage, let loose where the attack lands.
    pub shadow_realm: Option<i32>,
    pub no_cleave: bool,
    pub serrated_shiv: bool,
    pub echo_slow_item: Option<ItemId>,
    /// Retaliate's answer, struck back at the attacker only if the attack hits.
    pub retaliation: Option<Retaliation>,
    /// Whether the attacker qualified to Petrify when this attack began.
    pub petrify_at_windup: Option<bool>,
    /// The Break an attack out of Silver Edge's Shadow Walk puts on whoever it hits.
    pub backstab_break: Option<BackstabBreak>,
    /// Damage flag bits forwarded onto [`Landed`](crate::game::Landed) for post-hit consumers.
    pub landed_flags: u16,
}

/// The Break of an attack out of Silver Edge's Shadow Walk, as long as it was at the launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BackstabBreak {
    pub ticks: u32,
    pub item: Option<ItemId>,
}

/// Retaliate's answer to an attack: who strikes back, and for how much.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct Retaliation {
    pub holder: Entity,
    pub damage: Damage,
}

/// A proc an attack carries to impact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct Rider {
    /// The item or ability that added this proc.
    pub inflictor: Inflictor,
    pub kind: RiderKind,
}

/// What a proc lets loose where its attack lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub enum RiderKind {
    /// `damage` magical damage on the struck, amplified as a spell of the attacker's: a critical
    /// strike landed as magic (Revenant's Brooch's Phantom Critical).
    Magic { damage: i32 },
    /// A bolt of lightning that strikes the struck and leaps on (Maelstrom's Chain Lightning).
    Chain,
}

impl Riders {
    /// Nothing let loose.
    pub const NONE: Riders = Riders {
        items: [None; MAX_RIDERS],
        shadow_realm: None,
        no_cleave: false,
        serrated_shiv: false,
        echo_slow_item: None,
        retaliation: None,
        petrify_at_windup: None,
        backstab_break: None,
        landed_flags: 0,
    };

    /// The procs, in the order they went off.
    pub fn iter(&self) -> impl Iterator<Item = Rider> + '_ {
        self.items.iter().flatten().copied()
    }

    /// Takes out every proc `keep` turns down; the rest stay in their order.
    pub fn retain(&mut self, keep: impl Fn(Rider) -> bool) {
        for slot in &mut self.items {
            *slot = slot.filter(|&rider| keep(rider));
        }
    }

    /// Adds a proc; an attack holds at most one of each kind, so there is always room.
    pub fn add(&mut self, rider: Rider) {
        let free = self.items.iter_mut().find(|slot| slot.is_none());
        *free.expect("an attack carries one proc of each kind at most") = Some(rider);
    }
}

/// Only the procs carried: an attack that carries none hashes as one before the field was.
impl StateHash for Riders {
    fn state_hash(&self, fnv: &mut Fnv) {
        if let Some(damage) = self.shadow_realm {
            fnv.u8(0xBC);
            damage.state_hash(fnv);
        }
        if let Some(Retaliation { holder, damage }) = self.retaliation {
            fnv.u8(0xBD);
            holder.state_hash(fnv);
            damage.state_hash(fnv);
        }
        if self.no_cleave {
            fnv.u8(0xBE);
        }
        if self.serrated_shiv {
            fnv.u8(0xBF);
        }
        if let Some(item) = self.echo_slow_item {
            fnv.u8(0xC0);
            item.state_hash(fnv);
        }
        if let Some(eligible) = self.petrify_at_windup {
            fnv.u8(0xC2);
            eligible.state_hash(fnv);
        }
        if let Some(broken) = self.backstab_break {
            fnv.u8(0xC4);
            broken.state_hash(fnv);
        }
        if self.landed_flags != 0 {
            fnv.u8(0xC3);
            self.landed_flags.state_hash(fnv);
        }
        for rider in self.iter() {
            match rider.inflictor {
                Inflictor::Item(item) => item.state_hash(fnv),
                Inflictor::Ability(ability) => {
                    u16::MAX.state_hash(fnv);
                    ability.state_hash(fnv);
                }
                Inflictor::MapRule(rule) => {
                    (u16::MAX - 1).state_hash(fnv);
                    (rule as u8).state_hash(fnv);
                }
            }
            match rider.kind {
                RiderKind::Magic { damage } => {
                    fnv.u8(0);
                    damage.state_hash(fnv);
                }
                RiderKind::Chain => fnv.u8(1),
            }
        }
    }
}

/// What a blow does besides its damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
#[specimen(low = None, high = Requiem)]
pub enum HitEffect {
    /// Nothing.
    None,
    /// A previously mitigated False Promise ledger payout.
    PromiseSettlement,
    /// A previously mitigated Prophet's Pendulum delayed debt pulse.
    PendulumRepayment,
    /// The partner's share of one paid Fling hit.
    FlingShare,
    /// Finishes a target below the health threshold after the ordinary hit resolves.
    ExecuteBelowHealth {
        percent: i32,
    },
    /// Unscaled attack damage against a structure, rounded after mitigation.
    CreepBuildingAttack {
        class_pct: i32,
    },
    /// Adds `stack_damage` per Shadowraze stack the source already holds on
    /// the target, and stacks one more on a target that takes damage and
    /// survives. `stack_damage` is the cast level's
    /// [`rules::RAZE_STACK_DAMAGE`] and the caster's talent, as the raze went
    /// off.
    ///
    /// [`rules::RAZE_STACK_DAMAGE`]: dotaoss_core::rules::RAZE_STACK_DAMAGE
    Shadowraze {
        stack_damage: i32,
        slow_pct: u8,
    },
    /// Frightens, slows and tears the magic resistance (by `fear.tear_pct`, none since 7.42) of
    /// a target that takes damage and survives: `fear.first` ticks for the requiem's first
    /// line, `fear.line` more for each further one, up to `fear.most`. `level` is the
    /// requiem's, from zero. Returning Scepter lines also heal their caster by `heal_pct`%
    /// of the damage they are dealt with.
    Requiem {
        level: u8,
        fear: Fear,
        heal_pct: i32,
        /// Returning RequiemLine entity that accumulates heal for arrival at SF.
        line: Option<Entity>,
    },
    /// Stuns a target that survives for `ticks`, whether or not the blow
    /// took any health: a neutral's bolt that does no damage still holds.
    Stun {
        ticks: u32,
    },
    /// Roots a target that survives for `ticks`, the same way.
    Root {
        ticks: u32,
    },
    /// Heals the source by the blow's full damage, one bite of a dismember.
    Dismember,
    InkSwellHeal {
        ally: Entity,
        heal_bp: i32,
    },
    /// A shot of the fountain's Fountain Damage: before it deals anything it
    /// stacks one more [`ModifierKind::FountainDamage`] on a target it did not
    /// miss, and deals `stack_damage` more by every stack, the new one too.
    ///
    /// [`ModifierKind::FountainDamage`]: dotaoss_core::ModifierKind::FountainDamage
    FountainDamage {
        stack_damage: i32,
    },
    /// Viper's Poison Attack orb riding on an attack projectile.
    PoisonAttack {
        level: u8,
        shard: bool,
    },
    /// Bounty Hunter's Jinada riding on a swing.
    Jinada {
        level: u8,
    },
    /// Drow Ranger's Frost Arrows orb riding on an attack projectile (optionally combined with Marksmanship).
    FrostArrows {
        level: u8,
        scepter: bool,
        ignore_base_armor: bool,
    },
    /// Drow Ranger's Marksmanship proc (pierces target's positive base armor).
    Marksmanship,
    /// Abaddon Scepter Mist Coil instant attack (does not trigger Cleave).
    MistCoilAttack,
    /// Omniknight's Hammer of Purity attack modifier riding on a swing.
    HammerOfPurity {
        level: u8,
    },
    /// Jakiro's Liquid Fire orb riding on an attack projectile.
    LiquidFire {
        level: u8,
    },
    /// Jakiro's Liquid Ice orb riding on an attack projectile.
    LiquidIce {
        level: u8,
    },
    /// Jakiro's Double Trouble second attack projectile (ignores Damage Block).
    DoubleTrouble,
    /// Tusk's Walrus PUNCH! autocast or L25 passive proc riding on an attack.
    WalrusPunch {
        air_ticks: u32,
    },
    /// Snapfire's Lil' Shredder armor-shredding shot riding on an attack projectile.
    LilShredder {
        armor_tenths: i16,
        armor_ticks: u32,
    },
    /// Huskar's Burning Spear orb riding on an attack projectile.
    BurningSpear {
        level: u8,
    },
    /// Ancient Apparition's Chilling Touch orb riding on an attack projectile.
    ChillingTouch {
        level: u8,
    },
    /// Doom's Infernal Blade orb riding on a melee attack.
    InfernalBlade {
        level: u8,
    },
    /// The magical bonus carried by an empowered Celestial Quiver attack.
    CelestialQuiver {
        damage: i32,
    },
    /// Silencer's Glaives of Wisdom orb riding on an attack projectile.
    GlaivesOfWisdom {
        level: u8,
        bounce_left: u8,
    },
    /// Outworld Destroyer's Arcane Orb riding on an attack projectile: its bonus Pure damage is
    /// told from the mana he has as it lands.
    ArcaneOrb,
    /// Carries the Time Lock chain depth through delayed attack resolution.
    TimeLockFollowUp {
        depth: u8,
    },
    /// Clinkz's Searing Arrows orb riding on an attack projectile.
    SearingArrows {
        bonus_damage: i32,
        multishot: bool,
    },
    /// Templar Assassin's Meld strike: reduces armor before attack damage, deals bonus Physical
    /// damage, and optionally bashes (L25R talent).
    Meld {
        bonus_damage: i32,
        armor_reduction: i16,
        debuff_ticks: u16,
        bash_ticks: u16,
    },
    /// The landed swing carries a Treant Leech Seed.
    LeechSeed {
        level: u8,
    },
    /// Enchantress's Impetus orb riding on an attack projectile.
    Impetus {
        level: u8,
        from: dotaoss_proto::Vec2,
    },
    WukongSoldier {
        at: dotaoss_proto::Vec2,
        spawned_at: Option<u32>,
    },
    FervorShard,
    WildAxes {
        amp: i16,
        duration: u32,
    },
    CatchyLick {
        rank: u8,
    },
    /// The bonus from stacks present before the application damage was queued.
    StickyNapalmApplication {
        bonus: i32,
    },
    /// Prowler Shaman's manually cast Petrify attack modifier orb.
    Petrify {
        level: u8,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct VendettaStrike {
    pub bonus_damage: i32,
    pub break_ticks: u32,
}

impl HitEffect {
    /// Whether it lands on a target that survives a blow taking nothing off
    /// it.
    pub const fn holds(self) -> bool {
        matches!(self, HitEffect::Stun { .. } | HitEffect::Root { .. })
    }

    /// The attack-modifier orb ability carried by this swing, if any.
    ///
    /// Used to project orb missile particles (`ProjectileView.inflictor`) and
    /// `EventKind::ProjectileLaunched.inflictor` without changing the base attack's
    /// damage credit (`Credit::Attack`).
    pub const fn orb_ability(self) -> Option<AbilityId> {
        match self {
            HitEffect::PoisonAttack { .. } => Some(AbilityId::POISON_ATTACK),
            HitEffect::Jinada { .. } => Some(AbilityId::JINADA),
            HitEffect::FrostArrows { .. } => Some(AbilityId::FROST_ARROWS),
            HitEffect::HammerOfPurity { .. } => Some(AbilityId::HAMMER_OF_PURITY),
            HitEffect::LiquidFire { .. } => Some(AbilityId::LIQUID_FIRE),
            HitEffect::LiquidIce { .. } => Some(AbilityId::LIQUID_ICE),
            HitEffect::BurningSpear { .. } => Some(AbilityId::BURNING_SPEAR),
            HitEffect::ChillingTouch { .. } => Some(AbilityId::CHILLING_TOUCH),
            HitEffect::InfernalBlade { .. } => Some(AbilityId::INFERNAL_BLADE),
            HitEffect::CelestialQuiver { .. } => Some(AbilityId::CELESTIAL_QUIVER),
            HitEffect::GlaivesOfWisdom { .. } => Some(AbilityId::GLAIVES_OF_WISDOM),
            HitEffect::ArcaneOrb => Some(AbilityId::ARCANE_ORB),
            HitEffect::SearingArrows { .. } => Some(AbilityId::SEARING_ARROWS),
            HitEffect::LeechSeed { .. } => Some(AbilityId::LEECH_SEED),
            HitEffect::Impetus { .. } => Some(AbilityId::IMPETUS),
            HitEffect::Petrify { .. } => Some(dotaoss_core::NeutralAbility::Petrify.id()),
            HitEffect::None
            | HitEffect::PromiseSettlement
            | HitEffect::PendulumRepayment
            | HitEffect::FlingShare
            | HitEffect::ExecuteBelowHealth { .. }
            | HitEffect::CreepBuildingAttack { .. }
            | HitEffect::Shadowraze { .. }
            | HitEffect::Requiem { .. }
            | HitEffect::Stun { .. }
            | HitEffect::Root { .. }
            | HitEffect::Dismember
            | HitEffect::InkSwellHeal { .. }
            | HitEffect::FountainDamage { .. }
            | HitEffect::Marksmanship
            | HitEffect::MistCoilAttack
            | HitEffect::DoubleTrouble
            | HitEffect::WalrusPunch { .. }
            | HitEffect::LilShredder { .. }
            | HitEffect::TimeLockFollowUp { .. }
            | HitEffect::Meld { .. }
            | HitEffect::WukongSoldier { .. }
            | HitEffect::FervorShard
            | HitEffect::WildAxes { .. }
            | HitEffect::CatchyLick { .. }
            | HitEffect::StickyNapalmApplication { .. } => None,
        }
    }
}

/// How long a requiem line holds what it burns, and how much magic resistance it tears. Set as
/// the requiem is let go, talents included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Fear {
    /// Ticks the first line holds a unit.
    pub first: u32,
    /// Ticks each further line adds.
    pub line: u32,
    /// The most ticks the hold reaches.
    pub most: u32,
    /// Percent added to the share of magic damage a crossed unit lets through: the requiem's
    /// torn resistance, none since 7.42 and kept to be offered again.
    pub tear_pct: i32,
}
impl HitEffect {
    pub fn hash_shadowraze(fnv: &mut Fnv, stack_damage: i32, slow_pct: u8) {
        fnv.u8(1);
        stack_damage.state_hash(fnv);
        if slow_pct != 0 {
            fnv.u8(0xB7);
            slow_pct.state_hash(fnv);
        }
    }

    pub fn hash_requiem(fnv: &mut Fnv, level: u8, fear: Fear, heal_pct: i32, line: Option<Entity>) {
        fnv.u8(2);
        level.state_hash(fnv);
        fear.state_hash(fnv);
        if heal_pct != 0 || line.is_some() {
            fnv.u8(0xB8);
            heal_pct.state_hash(fnv);
            line.state_hash(fnv);
        }
    }
}

impl StateHash for HitEffect {
    fn state_hash(&self, fnv: &mut Fnv) {
        match self {
            HitEffect::None => fnv.u8(0),
            HitEffect::PromiseSettlement => fnv.u8(0xB2),
            HitEffect::FlingShare => fnv.u8(0xB3),
            HitEffect::PendulumRepayment => fnv.u8(0xB4),
            HitEffect::ExecuteBelowHealth { percent } => {
                fnv.u8(0xB5);
                percent.state_hash(fnv);
            }
            HitEffect::CreepBuildingAttack { class_pct } => {
                fnv.u8(0xF0);
                class_pct.state_hash(fnv);
            }
            HitEffect::InkSwellHeal { ally, heal_bp } => {
                fnv.u8(0x37);
                ally.state_hash(fnv);
                heal_bp.state_hash(fnv);
            }
            HitEffect::Shadowraze {
                stack_damage,
                slow_pct,
            } => Self::hash_shadowraze(fnv, *stack_damage, *slow_pct),
            HitEffect::Requiem {
                level,
                fear,
                heal_pct,
                line,
            } => Self::hash_requiem(fnv, *level, *fear, *heal_pct, *line),
            HitEffect::Stun { ticks } => {
                fnv.u8(3);
                ticks.state_hash(fnv);
            }
            HitEffect::Root { ticks } => {
                fnv.u8(4);
                ticks.state_hash(fnv);
            }
            HitEffect::Dismember => fnv.u8(5),
            HitEffect::FountainDamage { stack_damage } => {
                fnv.u8(6);
                stack_damage.state_hash(fnv);
            }
            HitEffect::LeechSeed { level } => {
                fnv.u8(0x30);
                level.state_hash(fnv);
            }
            HitEffect::WukongSoldier { at, spawned_at } => {
                fnv.u8(0x40);
                at.state_hash(fnv);
                spawned_at.state_hash(fnv);
            }
            HitEffect::FervorShard => fnv.u8(0x41),
            HitEffect::PoisonAttack { level, shard } => {
                fnv.u8(7);
                level.state_hash(fnv);
                shard.state_hash(fnv);
            }
            HitEffect::Jinada { level } => {
                fnv.u8(8);
                level.state_hash(fnv);
            }
            HitEffect::FrostArrows {
                level,
                scepter,
                ignore_base_armor,
            } => {
                fnv.u8(9);
                level.state_hash(fnv);
                scepter.state_hash(fnv);
                ignore_base_armor.state_hash(fnv);
            }
            HitEffect::Marksmanship => fnv.u8(10),
            HitEffect::MistCoilAttack => fnv.u8(11),
            HitEffect::HammerOfPurity { level } => {
                fnv.u8(12);
                level.state_hash(fnv);
            }
            HitEffect::LiquidFire { level } => {
                fnv.u8(13);
                level.state_hash(fnv);
            }
            HitEffect::LiquidIce { level } => {
                fnv.u8(14);
                level.state_hash(fnv);
            }
            HitEffect::DoubleTrouble => fnv.u8(15),
            HitEffect::WalrusPunch { air_ticks } => {
                fnv.u8(16);
                air_ticks.state_hash(fnv);
            }
            HitEffect::LilShredder {
                armor_tenths,
                armor_ticks,
            } => {
                fnv.u8(17);
                armor_tenths.state_hash(fnv);
                armor_ticks.state_hash(fnv);
            }
            HitEffect::BurningSpear { level } => {
                fnv.u8(18);
                level.state_hash(fnv);
            }
            HitEffect::ChillingTouch { level } => {
                fnv.u8(19);
                level.state_hash(fnv);
            }
            HitEffect::InfernalBlade { level } => {
                fnv.u8(20);
                level.state_hash(fnv);
            }
            HitEffect::CelestialQuiver { damage } => {
                fnv.u8(0x62);
                damage.state_hash(fnv);
            }
            HitEffect::GlaivesOfWisdom { level, bounce_left } => {
                fnv.u8(0x65);
                level.state_hash(fnv);
                bounce_left.state_hash(fnv);
            }
            HitEffect::ArcaneOrb => fnv.u8(0x69),
            HitEffect::TimeLockFollowUp { depth } => {
                fnv.u8(0x73);
                depth.state_hash(fnv);
            }
            HitEffect::SearingArrows {
                bonus_damage,
                multishot,
            } => {
                fnv.u8(0x74);
                bonus_damage.state_hash(fnv);
                multishot.state_hash(fnv);
            }
            HitEffect::Meld {
                bonus_damage,
                armor_reduction,
                debuff_ticks,
                bash_ticks,
            } => {
                fnv.u8(0x78);
                bonus_damage.state_hash(fnv);
                armor_reduction.state_hash(fnv);
                debuff_ticks.state_hash(fnv);
                bash_ticks.state_hash(fnv);
            }
            HitEffect::Impetus { level, from } => {
                fnv.u8(0x29);
                level.state_hash(fnv);
                from.state_hash(fnv);
            }
            HitEffect::WildAxes { amp, duration } => {
                fnv.u8(0x48);
                amp.state_hash(fnv);
                duration.state_hash(fnv);
            }
            HitEffect::CatchyLick { rank } => {
                fnv.u8(0x5D);
                rank.state_hash(fnv);
            }
            HitEffect::StickyNapalmApplication { bonus } => {
                fnv.u8(0x5E);
                bonus.state_hash(fnv);
            }
            HitEffect::Petrify { level } => {
                fnv.u8(0x5F);
                level.state_hash(fnv);
            }
        }
    }
}

/// A conditional attack bonus captured at the attack point, independent of spell effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AttackProc {
    pub inflictor: Inflictor,
    pub bonus_damage: i32,
    pub modifier: Option<dotaoss_core::DeltaModifier>,
    pub ticks: u32,
    /// Modifier immunity policy; unrelated to an attack's cannot-miss flag.
    pub pierces: dotaoss_core::Pierces,
}
/// Tidebringer's attack bonus, applied only to a connected swing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TidebringerStrike {
    pub bonus_damage: i32,
    pub armor_pierce_pct: i32,
}

impl TidebringerStrike {
    pub fn scaled(self, base: i32, crit_pct: i32, class_pct: i32) -> Self {
        let scale = |damage| damage * crit_pct / 100 * class_pct / 100;
        Self {
            bonus_damage: scale(base + self.bonus_damage) - scale(base),
            ..self
        }
    }
}
