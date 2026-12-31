//! The numbers an entity fights by, worked out afresh every tick.

use dotaoss_core::rules::NOMINAL_BP;
use dotaoss_core::{MagicResist, Odds};
use dotaoss_proto::{Attribute, Attributes, DamageKind, Fixed};

/// Everything the type an entity is, its level, its items and what is on it
/// add up to.
///
/// Written by [`derive_stats`](crate::game::derive_stats), then by
/// [`World::guard_structures`](crate::game::World::guard_structures) for a
/// guarded structure; a value put in by hand is gone next tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stats {
    /// The three attributes, after everything that adds to them.
    pub attributes: Attributes,
    /// Which attribute pays its attack damage. Absent for whatever has none.
    pub primary: Option<Attribute>,
    pub max_hp: Fixed,
    pub max_mana: Fixed,
    /// Health mended each tick.
    pub hp_regen: Fixed,
    /// Candidate restoration diverted from one regeneration tick, before the HP cap.
    pub hp_regen_redirect: Fixed,
    /// Mana mended each tick.
    pub mana_regen: Fixed,
    /// The least damage one attack deals.
    pub damage: i32,
    /// How much more one attack may deal, drawn evenly from `0..=` this on
    /// every swing.
    pub damage_spread: i32,
    /// Base attack damage and spread after outgoing damage reductions.
    pub base_attack_damage: i32,
    pub base_attack_spread: i32,
    /// Unreduced white base attack damage and spread (before outgoing damage reductions such as
    /// Enfeeble or Breathe Fire), for HUD stat-panel splitting.
    pub panel_base_attack_damage: i32,
    pub panel_base_attack_spread: i32,
    /// The attack damage Dota shows, which takes a cut of outgoing damage of the base alone.
    pub shown_attack_damage: i32,
    /// Attack damage added against a creep and nothing else.
    pub damage_to_creeps: i32,
    /// How far it reaches, edge to edge.
    pub attack_range: Fixed,
    /// The share of attack range supplied by a ready autocast Chilling Touch.
    pub chilling_touch_range: Fixed,
    /// How far it looks for something to attack.
    pub acquisition: Fixed,
    /// Milliseconds between the starts of two attacks at the base attack
    /// speed.
    pub attack_time: u32,
    /// How fast it swings, where [`rules::BASE_ATTACK_SPEED`] is its own pace
    /// and twice that is twice the pace. Clamped to
    /// `MIN_ATTACK_SPEED..=MAX_ATTACK_SPEED` where read.
    ///
    /// [`rules::BASE_ATTACK_SPEED`]: dotaoss_core::rules::BASE_ATTACK_SPEED
    pub attack_speed: Fixed,
    /// Milliseconds from the start of an attack to the hit at the base
    /// attack speed.
    pub attack_point: u32,
    /// Milliseconds after the hit before it may move again at the base
    /// attack speed.
    pub attack_backswing: u32,
    /// Speed of the missile it throws. Absent for a melee attack.
    pub projectile_speed: Option<Fixed>,
    pub armor: Fixed,
    /// Fraction of one raw `Fixed` armor unit, kept for physical settlement.
    pub armor_subunits: i32,
    /// Base armor from hero base + agility (before item/aura/debuff bonus armor),
    /// pierced by effects like Drow Ranger's Marksmanship.
    pub base_armor: Fixed,
    /// Minimum effective armor floor enforced on derived stats and physical mitigation.
    pub min_armor: Option<Fixed>,
    /// Whether this unit stands on a Glacier hilltop (grants high-ground advantage).
    pub glacier_high_ground: bool,
    /// Magic resistance. Below zero, magic damage lands amplified.
    pub magic_resist: MagicResist,
    pub immunity_magic_resist: MagicResist,
    /// Share taken off the durations of stuns, fears and slows, in basis
    /// points where 10_000 is everything and zero is nothing.
    pub status_resist_bp: i32,
    /// Percent added to the duration of outgoing debuffs applied by this unit.
    pub debuff_amp_pct: i32,
    /// Scale on physical damage it deals, in basis points where 10_000 is
    /// nominal.
    pub physical_amp_bp: i32,
    /// Scale on magical damage it deals, in basis points where 10_000 is
    /// nominal.
    pub magic_amp_bp: i32,
    /// Scale on pure damage it deals, in basis points where 10_000 is
    /// nominal.
    pub pure_amp_bp: i32,
    /// A spell's amplification before an illusion's attack share, in physical/magical/pure order.
    pub illusion_spell_amp_bp: Option<[i32; 3]>,
    /// Scale on every cooldown set on it, in basis points where 10_000 is
    /// nominal.
    pub cooldown_rate_bp: i32,
    /// Scale on every mana cost it pays, in basis points where 10_000 is
    /// nominal.
    pub mana_cost_rate_bp: i32,
    /// Scale on involuntary mana loss, in basis points.
    pub mana_loss_rate_bp: i32,
    /// Chance an attack at it misses: every source of it stacked as Dota
    /// stacks evasion.
    pub evasion: Odds,
    /// Chance its own attacks miss (e.g. Riki's Smoke Screen).
    pub blind: Odds,
    /// Basis points of the physical damage its attacks deal healed back off a
    /// hero, and [`rules::LIFESTEAL_CREEP_PCT`] of it off anything else:
    /// every lifesteal, an item's or an ability's.
    ///
    /// [`rules::LIFESTEAL_CREEP_PCT`]: dotaoss_core::rules::LIFESTEAL_CREEP_PCT
    pub lifesteal_bp: i32,
    /// Flat health healed on each landed attack against an enemy unit (Possessed Mask).
    pub attack_heal: i32,
    /// How many times a swing's damage and a last hit's bounty are rolled, the highest kept.
    pub roll_count: i32,
    /// Percent of the damage its spells deal healed back, and of the
    /// magical damage riding with its attacks, pure damage aside;
    /// [`rules::SPELL_LIFESTEAL_CREEP_PCT`] of it off anything but a hero.
    ///
    /// [`rules::SPELL_LIFESTEAL_CREEP_PCT`]: dotaoss_core::rules::SPELL_LIFESTEAL_CREEP_PCT
    pub spell_lifesteal_pct: i32,
    /// Percent more damage its spells deal ([`Hit::spell`](crate::game::Hit::spell)), on top of
    /// every other amplification of what it deals.
    pub spell_amp_pct: i32,
    /// Additional spell amplification with basis-point precision.
    pub spell_amp_bonus_bp: i32,
    /// Outgoing spell damage reduction in basis points (Mage Slayer debuff).
    pub spell_amp_debuff_bp: i32,
    /// Percent added to how fast it casts: a cast point and a backswing take
    /// `100 / (100 + this)` of their length.
    pub cast_speed_pct: i32,
    /// Linear cast-time reduction percent (`1 - pct/100`, e.g. Manic `20%`).
    pub cast_time_reduction_pct: i32,
    /// The highest damage block its items or buffs give it: a chance to take a fixed amount off an
    /// attack on it, before armor.
    pub damage_block: Option<dotaoss_core::DamageBlock>,
    /// Up to [`dotaoss_core::MAX_DAMAGE_BLOCKS`] damage-block sources sorted by descending block
    /// `amount`, rolled independently in descending order until one procs.
    pub damage_blocks: [Option<dotaoss_core::DamageBlock>; dotaoss_core::MAX_DAMAGE_BLOCKS],
    /// Percent more magical damage it takes.
    pub magic_taken_pct: i32,
    /// Percent more spell damage it takes (Veil of Discord, Bloodstone aura, Bloodthorn).
    pub spell_amp_taken_pct: i32,
    /// Percent of incoming pre-reduction damage reflected back to the attacker (Blade Mail active).
    pub damage_return_pct: i32,
    /// Whether attacks targeting this unit have True Strike (Bloodthorn active).
    pub true_strike_taken: bool,
    /// Bonus magical damage dealt by hero attacks landing on this unit (Bloodthorn active).
    pub attack_proc_hero_magic: i32,
    /// Bonus magical damage dealt by non-hero attacks landing on this unit (Bloodthorn active).
    pub attack_proc_creep_magic: i32,
    /// The room that the grants of temporary mana (Soul Ring's) on it made past its maximum, spent
    /// or not: none without a grant.
    pub temp_mana_room: Option<Fixed>,
    /// The part of `max_mana` that is there only for the temporary mana that overflowed the rest.
    pub overflow_mana: Fixed,
    /// Flat max-HP contribution from Morphling Attribute Shift (tracked for 1:1 HP follow).
    pub shift_hp_bonus: i32,
    /// Flat max-HP bonuses that add whole HP on gain and clamp without subtracting on loss
    /// (Dota `MODIFIER_PROPERTY_EXTRA_HEALTH_BONUS`, e.g. Infest, Shapeshift, Wolf Bite).
    pub extra_hp_bonus: i32,
    /// Net max-mana change from Outworld Destroyer Astral Imprisonment (preserves current mana).
    pub astral_mana_delta: i32,
    /// Share of the damage that reaches it, after armor and resistance, that
    /// it takes, in basis points where 10_000 is all of it: an illusion
    /// takes more than that.
    pub damage_taken_bp: i32,
    /// What comes of its regeneration and lifesteal: Dota's Health Restoration.
    pub restoration: Restoration,
    /// What comes of every heal it takes: the same with the amplification of heals alone.
    pub heal_restoration: Restoration,
    /// Amplification of healing this unit produces.
    pub outgoing_heal_bp: i32,
    /// Extra healing amplification when healing another unit, in basis points.
    pub outgoing_ally_heal_amp_bp: i32,
    /// Whether this unit receives melee item bonuses (melee units, or Vengeful Spirit with her
    /// Retribution, broken or not).
    pub counts_as_melee: bool,
    pub illusion_attack_taken_bp: i32,
    pub slow_resist_bp: i32,
    /// Chance an attack of its goes through evasion: every source of it
    /// stacked as Dota stacks accuracy.
    pub accuracy: Odds,
    /// World units per second on the ground.
    pub move_speed: Fixed,
    /// The speed it would walk at, while a cyclone it steers carries it at `move_speed` instead.
    pub speed_outside_cyclone: Option<Fixed>,
    /// Whether an unslowable haste rule or haste speed floor holds on this unit.
    pub hasted: bool,
    /// Brads per tick it turns.
    pub turn_rate: u16,
    /// How far it sees.
    pub vision: Fixed,
    /// How far it reveals what hides. Zero for whatever gives no true sight.
    pub true_sight: Fixed,
    /// Whether the other side sees it only through true sight.
    pub hides: bool,
    /// Whether the body disappears from the scene even to its own side.
    pub hidden_body: bool,
    /// Whether True Sight leaves this hidden unit unrevealed.
    pub true_sight_immune: bool,
    pub pit_blind: bool,
    pub neutral_ward_target: bool,
    /// Whether it flies over closed ground.
    pub flies: bool,
    /// Whether flight removes terrain and tree occlusion from this unit’s line of sight.
    pub flying_vision: bool,
    /// Whether this unit is perched atop a tree (Monkey King Tree Dance), requiring flying
    /// vision or higher terrain elevation for enemies to see it.
    pub tree_perched: bool,
    /// Unobstructed movement over cliffs, trees, and units WITHOUT flying vision (Giant's Ring).
    pub unobstructed_movement: bool,
    pub tree_walking: bool,
    pub forced_move_immune: bool,
    /// Whether it walks through the bodies in its way.
    pub phased: bool,
    /// Temporarily outside normal targeting and damage resolution.
    /// A movable Astral Imprisonment can still show its body.
    pub out_of_world: bool,
    /// A banished unit still blocks other bodies with its hull.
    pub banished_hull: bool,
    /// Whether Disruption is the only source of banishment or invulnerability.
    pub disrupted: bool,
    /// Whether it is currently lifted in a Cyclone (Eul's Scepter or Wind Waker).
    pub cyclone: bool,
    /// Whether damage passes it by.
    pub invulnerable: bool,
    /// Hero Demo `ABSOLUTE_NO_DAMAGE_*` switch: takes zero damage while remaining targetable
    /// and stunnable.
    pub take_no_damage: bool,
    pub song_sleep_only: bool,
    pub target_reveal: crate::game::Visibility,
    pub target_detected: crate::game::Visibility,
    /// Whether an enemy's spell passes it by unless the spell pierces it.
    pub spell_immune: bool,
    /// World units added to every radius of its that an AoE bonus widens: what it carries
    /// ([`Carried::aoe_bonus`](dotaoss_core::Carried::aoe_bonus)).
    pub aoe_bonus: i32,
    /// The portion of the flat AoE bonus below one whole world unit.
    pub aoe_bonus_fraction: Fixed,
    /// Percent added to AoE radii (Dezun Bloodrite).
    pub aoe_pct: i32,
    /// Passive reliable gold per minute (Greedy enchantment).
    pub bonus_gpm: i32,
    /// Percent bonus attack Item Potency from Evolved.
    pub bonus_potency_pct: i32,
    /// Bonus magical damage riding on landed attacks against enemy units (Audacious enchantment).
    pub attack_magic_damage: i32,
    /// Enemy-only knockback resistance in basis points (Magnus Solid Core, Tough L3).
    pub enemy_knockback_resist_bp: i32,
    /// Universal signed forced-movement resistance in basis points (Stonefeather Satchel).
    pub all_knockback_resist_bp: i32,
    /// World units added to the reach of its casts: what it carries
    /// ([`Carried::cast_range_bonus`](dotaoss_core::Carried::cast_range_bonus)).
    pub cast_range_bonus: i32,
    /// Whether it is ethereal ([`ModifierKind::Ethereal`](dotaoss_core::ModifierKind::Ethereal)):
    /// no attack lands on it or leaves it, and physical damage passes it by.
    pub ethereal: bool,
    /// Its health counted in hits, see [`UnitDef::hit_count`].
    ///
    /// [`UnitDef::hit_count`]: dotaoss_core::UnitDef::hit_count
    pub hit_count: Option<dotaoss_core::HitCount>,
    /// Whether the side's Glyph of Fortification holds on it: damage does
    /// nothing to it.
    pub glyph: bool,
    /// The side it sees for besides its own, and how far: what a
    /// [`ModifierKind::VisionGrant`](dotaoss_core::ModifierKind::VisionGrant)
    /// on it gives.
    pub vision_grant: Option<(dotaoss_proto::Team, Fixed)>,
}

/// Where a restoration goes, in basis points of what was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Restoration {
    /// The share its owner gains.
    pub kept_bp: i32,
    /// The share a redirection takes to whoever laid it.
    pub redirected_bp: i32,
}

impl Restoration {
    /// All of it, to its owner.
    pub const WHOLE: Self = Self {
        kept_bp: NOMINAL_BP,
        redirected_bp: 0,
    };

    /// `total_bp` of what was asked for, of which a redirection takes `redirect_pct` percent.
    pub fn split(total_bp: i32, redirect_pct: i32) -> Self {
        let kept_bp = total_bp * (100 - redirect_pct) / 100;
        Self {
            kept_bp,
            redirected_bp: total_bp - kept_bp,
        }
    }
}

impl Stats {
    /// The speed Dota shows: the unit's own, even while a cyclone it steers carries it.
    pub fn shown_move_speed(&self) -> Fixed {
        self.speed_outside_cyclone.unwrap_or(self.move_speed)
    }

    /// The maximum mana without the room its temporary mana overflows into.
    pub fn lasting_max_mana(&self) -> Fixed {
        self.max_mana - self.overflow_mana
    }

    /// Carried through agility's division by six and percentage armor adjustments.
    pub const ARMOR_SUBUNITS: i64 = 6 * dotaoss_core::rules::NOMINAL_BP as i64;

    pub fn armor_for_damage(&self) -> i64 {
        i64::from(self.armor.raw) * Self::ARMOR_SUBUNITS + i64::from(self.armor_subunits)
    }

    pub fn set_armor_for_damage(&mut self, armor: i64) {
        let raw = armor.clamp(
            i64::from(i32::MIN) * Self::ARMOR_SUBUNITS,
            i64::from(i32::MAX) * Self::ARMOR_SUBUNITS,
        );
        // Rounding the positive Agility contribution down commutes with a flat armor
        // bonus or reduction, including when it crosses zero armor.
        self.armor.raw = raw.div_euclid(Self::ARMOR_SUBUNITS) as i32;
        self.armor_subunits = raw.rem_euclid(Self::ARMOR_SUBUNITS) as i32;
    }

    pub fn base_armor_for_damage(&self) -> i64 {
        // A body's authored base armor is in half points. Only agility adds a remainder.
        i64::from(self.base_armor.raw) * Self::ARMOR_SUBUNITS
            + i64::from(self.attributes.agility.raw % 6) * (Self::ARMOR_SUBUNITS / 6)
    }

    /// Effective forced-movement / knockback resistance in basis points (`10_000 = 100%`),
    /// combining enemy-only sources (Solid Core, Tough) when `enemy` is true with universal
    /// signed sources (Stonefeather Satchel).
    pub fn knockback_resist_bp(&self, enemy: bool) -> i32 {
        let base = if enemy {
            self.enemy_knockback_resist_bp
        } else {
            0
        };
        dotaoss_core::resist_both(base, self.all_knockback_resist_bp)
    }

    /// An illusion's explicit spell damage is independent of its attack share.
    pub fn spell_damage_amp_bp(&self, kind: DamageKind) -> i32 {
        self.with_spell_amp(self.unamplified_spell_damage_amp_bp(kind))
    }

    /// Outgoing amplification for non-spell-amplified effects (e.g., MKB/Javelin pierce)
    /// that keep an illusion's explicit flat damage instead of its attack-damage share.
    pub fn unamplified_spell_damage_amp_bp(&self, kind: DamageKind) -> i32 {
        match self.illusion_spell_amp_bp {
            Some([physical, magical, pure]) => match kind {
                DamageKind::Physical => physical,
                DamageKind::Magical => magical,
                DamageKind::Pure => pure,
            },
            None => self.damage_amp_bp(kind),
        }
    }

    /// Magic riding an attack keeps its attack share and adds spell amplification once.
    pub fn attack_rider_amp_bp(&self, kind: DamageKind) -> i32 {
        self.with_spell_amp(self.damage_amp_bp(kind))
    }

    /// Whether this unit counts as ranged under `form`:
    /// - [`AttackForm::Missile`]: attacks launch a missile (`projectile_speed.is_some()`).
    /// - [`AttackForm::Counted`]: treated as ranged for item/mechanic scaling (`!counts_as_melee`).
    ///
    /// Vengeful Spirit (with Retribution, broken or not) answers `true` for `Missile` and `false` for
    /// `Counted`.
    #[inline]
    #[must_use]
    pub const fn is_ranged(&self, form: dotaoss_core::AttackForm) -> bool {
        match form {
            dotaoss_core::AttackForm::Missile => self.projectile_speed.is_some(),
            dotaoss_core::AttackForm::Counted => !self.counts_as_melee,
        }
    }

    /// Outgoing damage amplification of one kind, in basis points.
    pub fn damage_amp_bp(&self, kind: DamageKind) -> i32 {
        match kind {
            DamageKind::Physical => self.physical_amp_bp,
            DamageKind::Magical => self.magic_amp_bp,
            DamageKind::Pure => self.pure_amp_bp,
        }
    }

    pub fn spell_amp_bp(&self) -> i32 {
        self.spell_amp_pct
            .saturating_mul(100)
            .saturating_add(self.spell_amp_bonus_bp)
    }

    /// What a share of `base` comes to with this body's spell amplification.
    pub fn with_spell_amp(&self, base: i32) -> i32 {
        base.saturating_add(self.spell_amp_bp())
            .saturating_sub(self.spell_amp_debuff_bp)
            .max(0)
    }
}
