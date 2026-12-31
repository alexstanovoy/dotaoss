//! Item effects use the same buffs and aura emitters as abilities.

use dotaoss_proto::{DamageKind, EffectId, ItemId};

use crate::{Aura, AuraModifier, Buff, ModifierKind, Reach, Whom, rules};

/// What becomes of an item as a hero comes by it, whatever the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquireMode {
    /// It takes a slot.
    Keep,
    /// It goes off at once and takes no slot: Dota's `ItemCastOnPickup` (Madstone Bundle).
    CastOnPickup,
    /// It turns into this permanent upgrade at once and takes no slot (Aghanim's Shard).
    Upgrade(crate::HeroUpgrade),
}

impl crate::ItemDef {
    /// How a hero that gets hold of it takes it in.
    #[must_use]
    pub const fn acquire_mode(&self) -> AcquireMode {
        match self.permanent {
            Some(crate::PermanentItem {
                upgrade,
                on: crate::UpgradeOn::Purchase,
            }) => AcquireMode::Upgrade(upgrade),
            _ if self.cast_on_pickup => AcquireMode::CastOnPickup,
            _ => AcquireMode::Keep,
        }
    }
}

/// The homing missile an item sends at each of its targets. It has no default, so that every row
/// that throws one says whether it can be shaken off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemMissile {
    /// World units a second.
    pub speed: i32,
    /// Whether a target that blinks away or turns invisible in time escapes it.
    pub disjointable: bool,
}

/// A passive lost for a while once its carrier takes an attack, or lands one on a hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttackBreak {
    pub ticks: u32,
    pub broken: crate::Carried,
}

/// A periodic damage effect; illusion carriers may have a different rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamagePulse {
    pub damage: i32,
    pub illusion_damage: i32,
    pub kind: DamageKind,
    pub period: u32,
}

/// A damage barrier uses the same ordered soak path as a Water Bubble.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemBarrier {
    pub kind: DamageKind,
    pub amount: i32,
}

/// A receiver's restoration callback changes while this source's active template is present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestorationAura {
    pub passive_cut_pct: i32,
    pub active_redirect_pct: i32,
    pub active: u8,
}

/// Active damage block buff (e.g. Crimson Guard Guard): 100% chance to block
/// `flat + caster_max_hp * caster_max_hp_bp / 10_000` physical attack damage (reduced by
/// `ranged_penalty` for ranged wearers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveBlock {
    pub flat: i32,
    pub caster_max_hp_bp: i32,
    pub ranged_penalty: i32,
}

/// Target allegiance filter for [`crate::UseSpec::TargetEffect`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemTargetTeam {
    Enemy,
    Ally,
    Both,
}

/// Direct damage dealt by a [`TargetEffectSpec`] on an enemy target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectDamage {
    pub base: i32,
    pub kind: DamageKind,
    /// Hundredths of the caster's Strength, Agility and Intelligence together added to `base`
    /// (Ether Blast's `blast_stat_multiplier`, 100 = 1.0x).
    pub caster_attributes_pct: i32,
}

/// A unit-targeted item active (instant or homing tracking projectile).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetEffectSpec {
    pub team: ItemTargetTeam,
    pub pierces_immunity: bool,
    /// `None` applies instantly.
    pub missile: Option<ItemMissile>,
    pub enemy_grants: &'static [u8],
    pub ally_grants: &'static [u8],
    /// Optional separate templates when cast on self (e.g. Solar Crest 50% self efficacy).
    pub self_grants: &'static [u8],
    pub enemy_damage: Option<EffectDamage>,
    /// A successful use on an enemy orders the user to attack it (Overwhelm).
    pub attack_after_use: bool,
}

impl TargetEffectSpec {
    pub(crate) const fn enemy(grants: &'static [u8]) -> Self {
        Self {
            team: ItemTargetTeam::Enemy,
            enemy_grants: grants,
            ..Self::ally(&[])
        }
    }

    pub(crate) const fn ally(grants: &'static [u8]) -> Self {
        Self {
            team: ItemTargetTeam::Ally,
            pierces_immunity: false,
            missile: None,
            enemy_grants: &[],
            ally_grants: grants,
            self_grants: &[],
            enemy_damage: None,
            attack_after_use: false,
        }
    }
}

/// An area-of-effect item active (self-centered for `Aim::Own`, point-targeted for `Aim::Point`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaEffectSpec {
    pub radius: i32,
    pub pierces_immunity: bool,
    /// Launched to each enemy in radius (Gleipnir); `None` applies instantly.
    pub missile: Option<ItemMissile>,
    pub enemy_grants: &'static [u8],
    pub include_invulnerable: bool,
}

impl AreaEffectSpec {
    pub(crate) const fn enemies(radius: i32, grants: &'static [u8]) -> Self {
        Self {
            radius,
            pierces_immunity: false,
            missile: None,
            enemy_grants: grants,
            include_invulnerable: false,
        }
    }
}

/// Cooldown acceleration while an enemy hero is within `radius` (Skypiercer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProximityCooldown {
    pub radius: i32,
    /// Extra cooldown progress percent (e.g. 125 = +125% speed, i.e. 2.25x total rate).
    pub accel_pct: i32,
}

/// One modifier template. Runtime modifiers hold its item and index, not a copy of its stats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemModifier {
    pub effect: EffectId,
    pub buff: Buff,
    /// Optional alternate stat buff for ranged wearers (e.g. Mask of Madness).
    pub ranged_buff: Option<Buff>,
    pub ticks: u32,
    /// Optional escalating duration tiers indexed by hero uses (e.g. BKB 9/8/7s).
    pub duration_tiers: &'static [u32],
    /// A neutral artifact's duration its `apply_curio_bonus` mark lets Dormant Curio and the
    /// carrier's artifact potency lengthen (Minotaur Horn's Lesser Avatar: 3 s, 3.9 s).
    pub potent_ticks: bool,
    pub priority: i32,
    pub pierces_immunity: bool,
    /// Grants Debuff Immunity while active (e.g. Black King Bar).
    pub debuff_immune: bool,
    /// Optional control state applied while active (Silence, Disarm, Root, Stun).
    pub control: Option<crate::Control>,
    /// When set, applies `ModifierKind::Hexed` with this base movespeed and destroys illusions.
    pub hex_movespeed: Option<i32>,
    /// Strips basic-dispellable buffs on apply and periodically while active (Nullifier).
    pub continuous_dispel: bool,
    /// Accumulates damage taken while active and deals this percent as Magical damage on expiry.
    pub damage_burn_end_pct: i32,
    /// Active physical damage block computed on cast and stored in runtime `amount`.
    pub active_damage_block: Option<ActiveBlock>,
    /// Temporary bonus mana granted on apply and removed (if unspent) on expiry (Soul Ring).
    pub temp_mana: i32,
    pub barrier: Option<ItemBarrier>,
    /// A basic dispel of this modifier's polarity removes it.
    pub basic_dispel: bool,
    pub pulse: Option<DamagePulse>,
    pub restoration: Option<RestorationAura>,
    /// Ticks between payouts of restoration collected in the runtime modifier's amount.
    pub collection_period: Option<u32>,
    /// Recovery history shared by different effects of one family.
    pub lockout_family: Option<EffectId>,
    pub emitters: &'static [ItemAura],
    pub ethereal_pct: Option<i32>,
    pub movement_steal: Option<MovementSteal>,
    pub stacking: bool,
    /// Only the strongest live member contributes stats; weaker instances keep their timers.
    pub buff_family: Option<EffectId>,
    /// Optional compact stat delta (supports fractional armor tenths and move speed basis points).
    pub delta: Option<crate::StatDelta>,
    /// Declarative modifier flags (e.g. `PHASED`, `REVEALED`, `UNSLOWABLE`).
    pub flags: crate::ModFlags,
    /// Lets the caster's team detect the wearer within ordinary sight.
    pub reveals_invis: bool,
    /// Initial ticks during which this modifier grants slow immunity (`ModFlags::UNSLOWABLE`), e.g. Boots of Bearing.
    pub unslowable_ticks: u32,
    /// Whether buff duration amplification and status resistance leave its duration fixed (e.g. BKB Avatar).
    pub fixed_duration: bool,
    /// Whether the modifier only grants its effect while its source item stays active in inventory (e.g. Bloodstone).
    pub requires_active_item: bool,
}

impl ItemModifier {
    pub const fn move_slow_fades(&self) -> bool {
        matches!(self.effect, EffectId::CRIPPLING_CROSSBOW)
    }

    pub const fn buff(effect: EffectId, buff: Buff) -> Self {
        Self {
            effect,
            buff,
            ranged_buff: None,
            ticks: rules::AURA_LINGER_TICKS,
            duration_tiers: &[],
            potent_ticks: false,
            priority: 0,
            pierces_immunity: false,
            debuff_immune: false,
            control: None,
            hex_movespeed: None,
            continuous_dispel: false,
            damage_burn_end_pct: 0,
            active_damage_block: None,
            temp_mana: 0,
            barrier: None,
            basic_dispel: false,
            pulse: None,
            restoration: None,
            collection_period: None,
            lockout_family: None,
            emitters: &[],
            ethereal_pct: None,
            movement_steal: None,
            stacking: false,
            buff_family: None,
            delta: None,
            flags: crate::ModFlags::NONE,
            reveals_invis: false,
            unslowable_ticks: 0,
            fixed_duration: false,
            requires_active_item: false,
        }
    }

    pub const fn kind(self, item: ItemId, index: u8, since: u32, illusion: bool) -> ModifierKind {
        if let Some(pct) = self.ethereal_pct {
            return ModifierKind::Ethereal {
                effect: self.effect,
                pct,
            };
        }
        let amount = match (self.barrier, self.pulse) {
            (Some(barrier), _) => barrier.amount,
            (_, Some(pulse)) if illusion => pulse.illusion_damage,
            (_, Some(pulse)) => pulse.damage,
            _ if self.temp_mana > 0 => self.temp_mana,
            _ if self.stacking => 1,
            _ => 0,
        };
        ModifierKind::ItemBuff {
            item,
            index,
            amount,
            since,
        }
    }
}

/// A periodic transfer of movement speed from enemy heroes to the emitter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovementSteal {
    pub period: u32,
    pub radius: i32,
    pub debuff: u8,
    pub buff: u8,
}

/// An emission policy bound to one of an item's modifier templates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemAura {
    pub index: u8,
    pub radius: i32,
    pub whom: Whom,
    pub reaches: Reach,
    pub health_below_pct: Option<i32>,
    pub affects_invulnerable: bool,
    /// Auras this one gives way to: it is not handed to whoever already stands in one of them.
    /// What it put on before runs out in its own time, so the two add up until then.
    pub yields_to: &'static [EffectId],
}

impl ItemAura {
    pub const fn allies(index: u8, radius: i32) -> Self {
        Self {
            index,
            radius,
            whom: Whom::Allies,
            reaches: Reach::Combatants,
            health_below_pct: None,
            affects_invulnerable: false,
            yields_to: &[],
        }
    }

    pub const fn enemies(index: u8, radius: i32) -> Self {
        Self {
            whom: Whom::Enemies,
            ..Self::allies(index, radius)
        }
    }

    pub const fn emitter(self, modifier: ModifierKind, linger: u32) -> Aura {
        Aura {
            growth_clock: None,
            whom: self.whom,
            reaches: self.reaches,
            radius: self.radius,
            linger,
            breakable: false,
            invulnerable: self.affects_invulnerable,
            water: false,
            modifier: AuraModifier::Kind(modifier),
        }
    }
}

/// Which part of an area support cast a receiver timer suppresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupportLockout {
    All,
    Health,
}

/// Recovery and timed modifier grants to nearby allies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaSupport {
    pub radius: i32,
    pub health: i32,
    pub mana: i32,
    pub grants: &'static [u8],
    /// Templates laid on the user alone, besides `grants`: a cost of the use that only its user
    /// pays (Ash Legion Shield's slow).
    pub self_grants: &'static [u8],
    pub lockout: Option<u8>,
    /// The margin subtracted from the successful caster's cooldown when its receiver timer is created.
    pub lockout_margin: u32,
    pub dispel_self: bool,
    pub reaches: Reach,
    pub lockout_scope: SupportLockout,
    /// Whether caster AoE bonuses widen `radius` (`false` for Kobold Cup's `buff_radius`).
    pub widens_radius: bool,
    /// Whether the active still reaches invulnerable (non-banished) allies (`true` for Pipe).
    pub affects_invulnerable: bool,
}

impl AreaSupport {
    pub(crate) const fn bearer(grants: &'static [u8]) -> Self {
        Self {
            grants,
            reaches: Reach::Bearer,
            ..Self::recovery(0, 0, 0)
        }
    }

    pub const fn recovery(radius: i32, health: i32, mana: i32) -> Self {
        Self {
            radius,
            health,
            mana,
            grants: &[],
            self_grants: &[],
            lockout: None,
            lockout_margin: 0,
            dispel_self: false,
            reaches: Reach::Combatants,
            lockout_scope: SupportLockout::All,
            widens_radius: true,
            affects_invulnerable: false,
        }
    }
}

/// A circular wave that follows its caster and reaches each enemy once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaWaveSpec {
    pub pierces_immunity: bool,
    pub radius: i32,
    pub speed: i32,
    pub damage: i32,
    pub debuff: u8,
    pub vision_radius: i32,
    pub vision_ticks: u32,
}

/// The item data behind a live modifier, if this is one.
pub const fn item_modifier(kind: ModifierKind) -> Option<ItemModifier> {
    match kind {
        ModifierKind::ItemBuff { item, index, .. } => {
            Some(crate::ITEMS[item.0 as usize].modifiers[index as usize])
        }
        _ => None,
    }
}
