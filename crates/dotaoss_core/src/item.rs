//! The catalog's shape: what an item costs, what it carries, and what using
//! it does.
//!
//! Every entry answers to an [`ItemId`], which is its place in
//! [`ITEMS`]. What a use of an item does to a world is the
//! server's, found by the entry's [`UseSpec`].

use dotaoss_proto::{Aim, Attribute, Attributes, Fixed, ItemId};

use crate::{Behavior, Dec, ITEMS, Odds, ScriptValue, Strike, rules};

/// Which pool an item mends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pool {
    Health,
    Mana,
}

/// What one item adds to whoever carries it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Carried {
    /// Attributes added.
    pub attributes: Attributes,
    /// Movement speed added by boots. Of several carried, the best counts.
    pub move_speed: i32,
    /// Movement speed added by a Wind Lace. Of several carried, the best
    /// counts, on top of the boots.
    pub lace_speed: i32,
    /// Attack damage added.
    pub damage: i32,
    /// Attack speed added.
    pub attack_speed: i32,
    /// Armor added.
    pub armor: Fixed,
    /// Maximum health added.
    pub hp: i32,
    /// Maximum mana added.
    pub mana: i32,
    /// Health per tick added.
    pub hp_regen: Fixed,
    /// Mana per tick added.
    pub mana_regen: Fixed,
    /// Attack damage added against lane and neutral creeps.
    pub damage_to_creeps: i32,
    /// Percent added to the base attack speed and to what agility adds.
    /// Attack speed from items and from what is on the carrier is left
    /// alone.
    pub base_attack_speed_pct: i32,
    /// Chance an attack at the carrier misses. Several carried stack as
    /// Dota's evasion does, each taking its share of what the others let
    /// through ([`Odds::or`]).
    pub evasion: Odds,
    /// Chance an attack of the carrier pierces: goes through evasion and an
    /// uphill miss, and lands bonus magical damage. Every item carried rolls
    /// its own ([`carried_pierces`]); a carrier's total holds none.
    pub pierce: Odds,
    /// Magical damage a pierce lands alongside the attack.
    pub pierce_damage: i32,
    /// Whether several of this item carried pierce as one: Dota's Monkey
    /// King Bar.
    pub pierce_unique: bool,
    /// Whether several of this item carried give their passive bonuses once: Dota 7.42a shows
    /// two Armlets of Mordiggian giving one `bonus_armor` (Sven with both: 3 + 6 = 9 armor).
    pub unique: bool,
    /// Attack range added to a melee carrier and to nobody else.
    pub melee_range: i32,
    /// Percent added to the carrier's maximum mana, attributes included.
    pub mana_pct: i32,
    /// Magic resistance, in basis points of [`rules::NOMINAL_BP`]. Several
    /// carried stack as Dota's magic resistance does, each keeping out its
    /// share of what the others let through, and all of them of what the
    /// carrier's own resistance lets through.
    pub magic_resist_bp: i32,
    /// Percent of the physical damage the carrier's attacks deal healed
    /// back, [`rules::LIFESTEAL_CREEP_PCT`] of it off what is no hero.
    /// Several carried add up.
    pub lifesteal_pct: i32,
    /// Percent of the damage the carrier's spells deal healed back (and of
    /// the magical damage riding with its attacks), pure damage aside;
    /// [`rules::SPELL_LIFESTEAL_CREEP_PCT`] of it off what is no hero.
    /// Several of one item count once, of different items add up.
    pub spell_lifesteal_pct: i32,
    /// World units added to every radius of the carrier's that an AoE bonus widens
    /// ([`widened`](crate::widened)): Dota's Chasm Stone. Of several carried, the best counts ("Area of Effect
    /// bonuses from multiple Chasm Stones or its upgrades do not stack").
    pub aoe_bonus: i32,
    /// Percent added to the carrier's movement speed, summed with every other
    /// percent change of it. An item and what is built of it count once, the
    /// best of them ([`lineage`]): Dota's Yasha-based items.
    pub move_speed_pct: i32,
    /// Fractional movement speed basis points beyond [`Carried::move_speed_pct`] (0..100 for
    /// positive bonuses), preserving amplified enchantment fractions such as Enchanter's Bauble +
    /// Nimble (+8.8% -> `move_speed_pct: 8`, `move_speed_bp: 80`).
    pub move_speed_bp: i32,
    /// Slow resistance, in basis points of [`rules::NOMINAL_BP`]: the share of every slow of the
    /// carrier's pace kept off. Lineages stack as resistances do, each keeping off its share of
    /// what the others let through; an item and what is built of it count once ([`lineage`]):
    /// Dota's Sange-based items.
    pub slow_resist_bp: i32,
    /// Health Restoration amplification, in basis points of [`rules::NOMINAL_BP`]: more of what
    /// the carrier regenerates, steals back and is healed. Lineages stack diminishingly (Dota
    /// 7.39: "the final value will be calculated as: 1 - (1 - n0) * (1 - n1)"); an item and what
    /// is built of it count once: Dota's Sange-based items.
    pub restoration_amp_bp: i32,
    /// Outgoing heal amplification in basis points (Holy Locket's Holy Blessing passive).
    pub outgoing_heal_amp_bp: i32,
    /// Percent added to the damage of the carrier's spells, summed with every other spell
    /// amplification; an item and what is built of it count once ([`lineage`]): Dota's
    /// Kaya-based items.
    pub spell_amp_pct: i32,
    /// Percent added to all the mana the carrier regenerates, summed with every other mana
    /// regeneration amplification; an item and what is built of it count once: Dota's Kaya-based
    /// items.
    pub mana_regen_amp_pct: i32,
    /// Status resistance, in basis points of [`rules::NOMINAL_BP`]: the share taken off the
    /// durations of what disables the carrier, stacking as resistances do; an item and what is
    /// built of it count once ([`lineage`]): Dota's Sange-based items.
    pub status_resist_bp: i32,
    /// Share of every mana cost the carrier pays (and of every loss of its mana) taken off, in
    /// basis points of [`rules::NOMINAL_BP`], stacking as cuts of a rate do; an item and what is
    /// built of it count once: Dota's Kaya and Sange.
    pub mana_cost_cut_bp: i32,
    /// Percent added to the carrier's cast speed: its cast points and backswings take
    /// `100 / (100 + percent)` of their length. Summed with every other cast speed; an item and
    /// what is built of it count once: Dota's Yasha and Kaya.
    pub cast_speed_pct: i32,
    /// World units added to every reach of the carrier's casts ([`lengthened_reach`]). Aether Lens
    /// and Dagon share one bonus, the best (Dota 7.41: "Cast Range Bonus does not stack with Aether
    /// Lens or multiple Dagons"); other sources add (`STACKING_STATS`).
    pub cast_range_bonus: i32,
    /// Share of every cooldown the carrier starts taken off, in basis points of
    /// [`rules::NOMINAL_BP`]. Sources multiply (Dota 7.31); several of one lineage count once:
    /// Dota's Octarine Core.
    pub cooldown_cut_bp: i32,
    /// Attack range added to a ranged carrier and to nobody else. Dragon Lance and what is built of
    /// it count once.
    pub ranged_range: i32,
    /// Health regenerated a second, in basis points of the carrier's maximum health. Several
    /// carried add up: Dota's Heart of Tarrasque (`hp_regen`, "Max Health Regen").
    pub max_hp_regen_bp: i32,
    /// Health regenerated a second, in basis points of the health the carrier is missing. Several
    /// of one lineage count once: Dota's Heart of Tarrasque's Behemoth's Blood ("Multiple
    /// instances of Behemoth's Blood don't stack", 7.40).
    pub missing_hp_regen_bp: i32,
    /// What the item does on its carrier's attacks: Dota's critical strikes, bashes, cleaves,
    /// chain lightning and split shots, each rolled and laid by the one pipeline a neutral's
    /// passives go through ([`carried_strikes`]). A carrier's total holds none.
    pub strikes: &'static [Strike],
    /// A chance to block a share of each attack that lands on the carrier. Of several carried
    /// the one that blocks most sits first in [`Carried::damage_blocks`].
    pub damage_block: Option<DamageBlock>,
    /// Up to [`MAX_DAMAGE_BLOCKS`] carried damage-block sources sorted by descending block
    /// `amount` (rolling independently from highest to lowest until one procs).
    pub damage_blocks: [Option<DamageBlock>; MAX_DAMAGE_BLOCKS],
    /// Flat movement speed added that stacks with boots and Wind Lace (neutral enchantments such
    /// as Quickened).
    pub flat_move_speed: i32,
    /// Bonus night vision radius, in world units (neutral enchantments such as Alert and Vampiric).
    pub night_vision: i32,
    /// Percent added to the carrier's base attack damage (neutral enchantments such as Titanic).
    pub base_damage_pct: i32,
    /// Percent added to the carrier's maximum health (neutral enchantments such as Hulking).
    pub hp_pct: i32,
    /// Flat health healed on each landed attack against an enemy unit (Possessed Mask).
    pub attack_heal: i32,
    /// Flat damage dealt back to the attacker of each attack that lands on the carrier, when the
    /// attacker is a hero (Chipped Vest's Chipper, Blade Mail's passive).
    pub attack_return_hero: i32,
    /// The same, when the attacker is any other unit.
    pub attack_return_creep: i32,
    /// Percent of incoming pre-reduction attack damage reflected back as Physical damage (Blade Mail).
    pub attack_return_pct: i32,
    /// How many times the carrier's attack damage and last-hit bounty are rolled, the highest
    /// roll kept (Weighted Dice's Loaded). Zero for an item that adds no rolls; of several the
    /// most counts.
    pub roll_count: i32,
    /// Flat addition to the most a roll of the carrier's attack damage can give.
    pub max_damage: i32,
    /// Attack projectile speed added to a ranged carrier (Witch Blade / Parasma lineage).
    pub projectile_speed_bonus: i32,
    /// Maximum bonus attack damage contributed by kill-stack modifiers (Desolator Soul Stealer).
    pub kill_stack_cap: i32,
    /// Passive reliable gold per minute (Greedy neutral enchantment).
    pub bonus_gpm: i32,
    /// Bonus to hero's primary attribute (Evolved neutral enchantment).
    pub primary_stat: i32,
    /// Bonus to all three attributes for Universal heroes (Evolved neutral enchantment).
    pub primary_stat_universal: i32,
    /// Percent bonus attack Item Potency from Evolved.
    pub bonus_potency_pct: i32,
    /// Percent added to outgoing debuff durations (Timeless neutral enchantment).
    pub debuff_amp_pct: i32,
    /// Bonus magical damage riding on landed attacks against enemy units (Audacious enchantment).
    pub attack_magic_damage: i32,
    /// Percent added to incoming damage taken (Audacious enchantment).
    pub incoming_damage_pct: i32,
    /// Percent reduction to Base Attack Time (Crude, Manic enchantments).
    pub bat_reduce_pct: i32,
    /// Percent change to total Intelligence (Crude enchantment: -9%).
    pub intelligence_pct: i32,
    /// Percent reduction to day and night vision radius (Manic enchantment: 20%).
    pub vision_reduce_pct: i32,
    /// Enemy-only knockback resistance in basis points (Tough L3: 4000).
    pub knockback_resist_bp: i32,
    /// Universal signed forced-movement resistance in basis points (Stonefeather Satchel: ±3000).
    pub all_knockback_resist_bp: i32,
    /// Percent added to all outgoing damage (Partisan's Brand: 7%, Divine Regalia: 25%).
    pub outgoing_damage_pct: i32,
    /// Percent added to AoE radii (Dezun Bloodrite: 20%).
    pub aoe_pct: i32,
    /// Unobstructed movement over trees, cliffs, and units (Giant's Ring).
    pub unobstructed: bool,
    /// Percentage modification to total attack speed (Hulking `-30%`).
    pub attack_speed_pct: i32,
    /// Linear cast-time reduction percent (`1 - pct/100`, e.g. Manic `20%`).
    pub cast_time_reduction_pct: i32,
}

/// Most strikes one item carries ([`Carried::strikes`]).
pub const MAX_ITEM_STRIKES: usize = 4;

/// Most independent damage-block sources tracked on a carrier ([`Carried::damage_blocks`]).
pub const MAX_DAMAGE_BLOCKS: usize = 3;

/// Inserts `block` into `blocks`, keeping up to [`MAX_DAMAGE_BLOCKS`] sources sorted by descending
/// block `amount` (breaking ties by higher `chance`).
pub fn push_damage_block(
    blocks: &mut [Option<DamageBlock>; MAX_DAMAGE_BLOCKS],
    block: DamageBlock,
) {
    if block.amount <= 0 || block.chance == Odds::NEVER {
        return;
    }
    let mut at = MAX_DAMAGE_BLOCKS;
    for (idx, existing) in blocks.iter().enumerate() {
        let beats = existing
            .is_none_or(|had| (block.amount, block.chance.get()) > (had.amount, had.chance.get()));
        if beats {
            at = idx;
            break;
        }
    }
    if at < MAX_DAMAGE_BLOCKS {
        let mut shift = MAX_DAMAGE_BLOCKS - 1;
        while shift > at {
            blocks[shift] = blocks[shift - 1];
            shift -= 1;
        }
        blocks[at] = Some(block);
    }
}

/// A chance to take a fixed amount off each attack on the carrier, before its armor: Dota's
/// Damage Block (Vanguard: "Grants a 60% chance to block 50 damage from incoming attacks on melee
/// heroes, and 25 damage on ranged").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageBlock {
    /// Its chance, rolled on a pseudo-random sequence of the carrier's own.
    pub chance: Odds,
    /// The damage it takes off an attack.
    pub amount: i32,
}

/// What a carrier with `max` health, of which `missing` is missing, regenerates a tick by the
/// shares of them it carries ([`Carried::max_hp_regen_bp`], [`Carried::missing_hp_regen_bp`]).
pub fn share_regen(carried: &Carried, max: Fixed, missing: Fixed) -> Fixed {
    let per_second = |of: Fixed, bp: i32| i64::from(of.raw.max(0)) * i64::from(bp);
    let raw = (per_second(max, carried.max_hp_regen_bp)
        + per_second(missing, carried.missing_hp_regen_bp))
        / (i64::from(rules::NOMINAL_BP) * i64::from(rules::TICKS_PER_SECOND));
    Fixed {
        raw: raw.clamp(0, i64::from(i32::MAX)) as i32,
    }
}

/// How far a cast whose own reach is `reach` goes for a caster with a cast range bonus of
/// `bonus`: Dota adds the bonus to every cast range, a Blink Dagger's and a Meat Hook's travel
/// among them. A cast that reaches nowhere (aimed at the caster) takes none.
pub const fn lengthened_reach(reach: i32, bonus: i32) -> i32 {
    if reach > 0 {
        reach.saturating_add(bonus)
    } else {
        reach
    }
}

/// Nothing carried at all, so an entry names only what it adds.
pub(crate) const NOTHING: Carried = Carried {
    attributes: Attributes::ZERO,
    move_speed: 0,
    lace_speed: 0,
    damage: 0,
    attack_speed: 0,
    armor: Fixed::ZERO,
    hp: 0,
    mana: 0,
    hp_regen: Fixed::ZERO,
    mana_regen: Fixed::ZERO,
    damage_to_creeps: 0,
    base_attack_speed_pct: 0,
    evasion: Odds::NEVER,
    pierce: Odds::NEVER,
    pierce_damage: 0,
    pierce_unique: false,
    unique: false,
    melee_range: 0,
    mana_pct: 0,
    magic_resist_bp: 0,
    lifesteal_pct: 0,
    spell_lifesteal_pct: 0,
    aoe_bonus: 0,
    move_speed_pct: 0,
    move_speed_bp: 0,
    slow_resist_bp: 0,
    restoration_amp_bp: 0,
    outgoing_heal_amp_bp: 0,
    spell_amp_pct: 0,
    mana_regen_amp_pct: 0,
    status_resist_bp: 0,
    mana_cost_cut_bp: 0,
    cast_speed_pct: 0,
    cast_range_bonus: 0,
    cooldown_cut_bp: 0,
    ranged_range: 0,
    max_hp_regen_bp: 0,
    missing_hp_regen_bp: 0,
    strikes: &[],
    damage_block: None,
    damage_blocks: [None; MAX_DAMAGE_BLOCKS],
    flat_move_speed: 0,
    night_vision: 0,
    base_damage_pct: 0,
    hp_pct: 0,
    attack_heal: 0,
    attack_return_hero: 0,
    attack_return_creep: 0,
    attack_return_pct: 0,
    roll_count: 0,
    max_damage: 0,
    projectile_speed_bonus: 0,
    kill_stack_cap: 0,
    bonus_gpm: 0,
    primary_stat: 0,
    primary_stat_universal: 0,
    bonus_potency_pct: 0,
    debuff_amp_pct: 0,
    attack_magic_damage: 0,
    incoming_damage_pct: 0,
    bat_reduce_pct: 0,
    intelligence_pct: 0,
    vision_reduce_pct: 0,
    knockback_resist_bp: 0,
    all_knockback_resist_bp: 0,
    outgoing_damage_pct: 0,
    aoe_pct: 0,
    unobstructed: false,
    attack_speed_pct: 0,
    cast_time_reduction_pct: 0,
};

/// Whole points of one attribute and none of the others.
pub(crate) const fn points(which: Attribute, count: i32) -> Attributes {
    points_with(which, count, 0)
}

/// Whole points of every attribute, and `count` rather than `rest` of one.
pub(crate) const fn points_with(which: Attribute, count: i32, rest: i32) -> Attributes {
    let (count, rest) = (Fixed::from_int(count), Fixed::from_int(rest));
    match which {
        Attribute::Strength => Attributes {
            strength: count,
            agility: rest,
            intelligence: rest,
        },
        Attribute::Agility => Attributes {
            strength: rest,
            agility: count,
            intelligence: rest,
        },
        Attribute::Intelligence => Attributes {
            strength: rest,
            agility: rest,
            intelligence: count,
        },
    }
}

/// Health or mana per tick, from hundredths of a point per second.
pub(crate) const fn hundredths_per_second(hundredths: i32) -> Fixed {
    Fixed::from_ratio(hundredths, 100 * rules::TICKS_PER_SECOND as i32)
}

/// How many charges one use costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spends {
    /// None at all.
    Nothing,
    /// One of them.
    One,
    /// Every one it holds.
    All,
}

/// What one drink of an item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mend {
    /// Which pool it mends.
    pub pool: Pool,
    /// How much it mends over the whole of it.
    pub total: i32,
    /// How long it runs, in ticks.
    pub ticks: u32,
    /// Whether it takes a tree down to work.
    pub eats_a_tree: bool,
    /// Whether a blow that [`breaks_regen`](crate::breaks_regen) puts it out.
    pub breaks: bool,
}

/// What one drink of a Bottle does: health and mana mended together over
/// the same time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drink {
    /// Health it mends over the whole of it.
    pub health: i32,
    /// Mana it mends over the whole of it.
    pub mana: i32,
    /// How long it runs, in ticks.
    pub ticks: u32,
    /// How far it reaches an allied hero, in world units.
    pub range: i32,
}

/// What a use of an item does, with the numbers that tune it. The server
/// turns each variant into the change it makes to the world.
#[derive(Clone, Copy, Debug)]
pub enum UseSpec {
    /// Resets ability cooldowns, optionally the items too.
    Refresh { items: bool },
    /// Nothing: the item cannot be used.
    None,
    /// Mends a pool over time.
    Mend(Mend),
    /// Recovers nearby allies and grants timed effects from this item's templates.
    Support(crate::AreaSupport),
    /// A unit-targeted active (instant or homing tracking projectile).
    TargetEffect(crate::TargetEffectSpec),
    /// An area-of-effect active (self-centered for `Aim::Own`, point-targeted for `Aim::Point`).
    AreaEffect(crate::AreaEffectSpec),
    /// A circular damage wave whose centre follows the caster.
    Wave(crate::AreaWaveSpec),
    /// Switches this physical item's emitted effects on or off.
    Toggle,
    /// Plants a tree that lasts `ticks`.
    PlantTree {
        /// How long the tree stands.
        ticks: u32,
    },
    /// Fells the tree it is aimed at.
    FellTree,
    /// Stands a ward of a kind.
    Ward {
        /// What the ward is.
        units: &'static [crate::WardDef],
        /// How long it stands.
        ticks: u32,
    },
    /// Stands the kind of ward the item holds and has switched to: a Ward
    /// Dispenser plants an Observer Ward or a Sentry Ward by the entries
    /// of those two items.
    Dispense,
    /// Reads a teleport to a building. Channels for the entry's `duration`
    /// and is owed one wait per user when the entry's `shared_wait` is set.
    Teleport(Scroll),
    /// Switches the attribute the item is set to, round Dota's wheel:
    /// strength, intelligence, agility.
    SwitchMode,
    /// Lets the user walk through units.
    Phase {
        /// Movement speed added to a melee user, percent.
        pct: i32,
        /// Movement speed added to a ranged user, percent.
        ranged_pct: i32,
        /// How long it lasts.
        ticks: u32,
    },
    /// Carries the user to a spot, optionally applying a post-land effect.
    Blink {
        /// The farthest it carries (clamped to this effective range on over-range clicks).
        range: i32,
        /// Optional post-land effect (Arcane, Swift, Overwhelming Blink).
        on_land: Option<BlinkLand>,
    },
    /// Restores health and mana for every charge held, and spends them all.
    Restore {
        /// Health per charge.
        hp_per_charge: i32,
        mana_per_charge: i32,
        /// How near an enemy hero's cast must be for the item to gain a
        /// charge from it, in world units.
        charge_radius: i32,
    },
    /// Restores mana to the user or the one it is aimed at.
    Replenish {
        /// Mana restored.
        mana: i32,
    },
    /// Throws a Blood Grenade.
    Grenade(Grenade),
    /// Turns the user ethereal for a while ([`ModifierKind::Ethereal`](crate::ModifierKind::Ethereal)):
    /// Dota's Ghost Form.
    Ethereal {
        /// How long it lasts.
        ticks: u32,
        /// Percent added to the share of magic damage the user's resistance lets through.
        magic_pct: i32,
    },
    /// Eats a charge: mends the user (or, for an item that may be aimed at
    /// one, an allied hero in reach) by this much health and mana at once:
    /// Dota's lotuses, Cheese and Royale with Cheese.
    Eat {
        /// Health restored.
        health: i32,
        /// Mana restored.
        mana: i32,
    },
    /// Drinks a charge, or lets out the rune the item holds instead:
    /// Dota's `item_bottle`. It also stores the rune its holder takes
    /// (see [`ItemDef::stores_runes`]).
    Bottle(Drink),
    /// Consumes Witch Doctor's Gris-Gris to grant accumulated gold.
    GrisGris,
    /// Instant unit-targeted nuke (Dagon 1–5): deals `damage` of `kind`, optionally kills
    /// illusions instantly, and optionally heals the caster by `heal_pct`% of damage dealt.
    TargetNuke {
        damage: i32,
        kind: dotaoss_proto::DamageKind,
        kills_illusions: bool,
        heal_pct: i32,
    },
    /// Unit-targeted purge slow on enemies (Diffusal Blade Inhibit / Disperser Suppress), and
    /// optionally basic dispel + phased hasted speed burst on self or allied units (in `radius`
    /// AoE when non-zero).
    Purge(PurgeSpec),
    /// Pushes or pulls units along a line, felling trees along the way.
    ForcePush(ForceKind),
    /// Lifts a unit into an invulnerable cyclone after a basic dispel, with optional drop damage.
    Cyclone {
        ticks: u32,
        drop_damage: i32,
        ally_castable: bool,
        movable_speed: i32,
    },
    /// Active spell block transfer (Linken's Sphere) or spell reflection (Lotus Orb).
    SpellShield(SpellShieldSpec),
    /// Grants fade invisibility with optional speed, backstab, Break, or magic barrier.
    Invisibility(InvisSpec),
    /// Lingering True Sight + slow + damage zone (Dust of Appearance).
    Dust {
        radius: i32,
        duration: u32,
        linger: u32,
        slow_pct: i32,
        damage: i32,
    },
    /// Active ground True Sight + flying vision scan (Gem of True Sight).
    GemScan { active_radius: i32, duration: u32 },
    /// Team disguise immune to True Sight, breaking near enemy heroes or towers.
    Smoke {
        radius: i32,
        break_radius: i32,
        move_pct: i32,
        ticks: u32,
    },
    /// Urn of Shadows, Spirit Vessel, and Essence Distiller active Soul Release.
    SoulRelease(SoulRelease),
    /// Holy Locket active Energy Charge on self or allied hero.
    HolyLocket(HolyLocket),
    /// Bloodslinger reusable projectile grenade with decaying slow.
    Bloodslinger(Bloodslinger),
    /// Manta Style Mirror Image: 0.1s invulnerable split + basic dispel + 2 illusions.
    Manta,
    /// Armlet of Mordiggian / Berserker's Sabatons Unholy Strength toggle.
    UnholyToggle,
    /// Hand of Midas Transmute: instant non-ancient creep kill for 160 unreliable gold and solo creep XP.
    Transmute,
    /// Helm of the Dominator / Overlord Dominate: take over a creep.
    Dominate { overlord: bool },
    /// Meteor Hammer / Starforge channelled meteor strike.
    Meteor { radius: i32, impact_hp_pct: i32 },
    /// Mjollnir Static Charge ally buff.
    StaticCharge,
    /// Divine Rapier 7.42 toggle between attack damage and spell amp + base damage.
    RapierToggle,
    /// Greater Horn of Battle: summons Mega Creep wave(s) across the user's active lanes.
    GreaterHorn { mega_waves: u8 },
    /// Active whose effect uses neutral-artifact potency or runtime state.
    NeutralActive(NeutralActive),
}

/// Enemy slow and optional allied dispel and speed burst.
#[derive(Clone, Copy, Debug)]
pub struct PurgeSpec {
    pub enemy_ticks: u32,
    pub enemy_rate: u8,
    pub ally_ticks: u32,
    pub ally_speed_pct: i32,
    pub ally_rate: u8,
    pub allow_ally: bool,
    pub radius: i32,
}

/// Decaying step percentage across `rate` equal buckets (e.g. `rate = 5` gives 100/80/60/40/20%).
pub fn decaying_step_pct(
    base_pct: i32,
    rate: u8,
    ticks_left: Option<u32>,
    ticks_total: Option<u32>,
) -> i32 {
    let steps = u32::from(rate.max(1));
    let total = ticks_total.unwrap_or(1).max(1);
    let left = ticks_left.unwrap_or(0).min(total);
    let elapsed = total.saturating_sub(left);
    let bucket = (elapsed.saturating_mul(steps) / total).min(steps.saturating_sub(1));
    let remaining_steps = steps - bucket;
    (i64::from(base_pct) * i64::from(remaining_steps) / i64::from(steps)) as i32
}

/// Neutral artifact actions whose parameters come from the owning catalogue row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeutralActive {
    GoldMark,
    RegenZone,
    Forage,
    Leap,
    Push,
    Projectile,
    Pollen,
    RestoreMana,
    MeteorBlink,
    DispelBlink,
    AreaDispel,
    Summon,
    Illusion,
    ForagedFood,
}

/// Extra passive hooks for neutral artifacts with combat state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeutralPassive {
    OnAttack { effect: NeutralAttack, waits: bool },
    Counterattack,
    OnCast(NeutralCast),
    RegeneratingBarrier,
    Lightning,
    Trample,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeutralAttack {
    Splash,
    HitCounter,
    Bleed,
    Silence,
    ManaDamage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeutralCast {
    RestoreMana,
    SpendHealth,
    HealOnRestoration,
}

/// What an upgraded Blink Dagger does immediately upon landing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlinkLand {
    /// Arcane Blink: restores health and mana.
    Restore { heal: i32, mana: i32 },
    /// Swift Blink: grants phased movement speed and bonus Agility.
    Swift {
        move_pct: i32,
        bonus_agi: i32,
        ticks: u32,
    },
    /// Overwhelming Blink: AoE Strength-scaled burst + DoT + move/attack slow.
    Overwhelming {
        radius: i32,
        damage_base: i32,
        pct_instant: i32,
        pct_dot: i32,
        move_slow: i32,
        attack_slow: i32,
        ticks: u32,
    },
}

/// How a forced-movement item moves its target(s).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForceKind {
    /// Force Staff / Caduceus: pushes target forward along its facing.
    Force {
        push_length: i32,
        push_ticks: u32,
        enemy_range: i32,
        breaks_leash: bool,
    },
    /// Hurricane Pike: ally/self = Force push; enemy = pushes both apart + unlimited-range buff.
    Pike {
        push_length: i32,
        enemy_length: i32,
        push_ticks: u32,
        enemy_push_ticks: u32,
        enemy_range: i32,
        max_attacks: u8,
        bonus_attack_speed: i32,
        buff_ticks: u32,
        breaks_leash: bool,
    },
    /// Harpoon: enemy-only mutual pull toward each other.
    Harpoon {
        pull_ticks: u32,
        pull_distance_pct: i32,
        min_distance: i32,
        max_distance: i32,
    },
}

/// Active spell-shield behaviour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpellShieldSpec {
    /// Linken's Sphere: transfers passive spell block to an allied hero for `duration` ticks.
    Block { duration: u32 },
    /// Lotus Orb: basic dispel + reflects targeted enemy spells for `duration` ticks.
    Reflect { duration: u32 },
}

/// Active invisibility specification (Shadow Amulet, Glimmer Cape, Shadow Blade, Silver Edge).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvisSpec {
    pub effect: dotaoss_proto::EffectId,
    pub fade_ticks: u32,
    pub duration: u32,
    pub move_pct: i32,
    pub backstab_damage: i32,
    pub break_ticks: u32,
    pub magic_barrier: i32,
    pub phased: bool,
    pub ally_castable: bool,
}

/// Passive melee double-strike specification (Echo Sabre, Harpoon).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EchoStrike {
    pub cooldown_ticks: u32,
    pub slow_pct: i32,
    pub attack_slow: i32,
    pub slow_ticks: u32,
}

/// Passive unit-targeted spell-cast proc specification (Phylactery, Caduceus).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpellCastProc {
    pub enemy_effect: dotaoss_proto::EffectId,
    pub enemy_damage: i32,
    pub enemy_slow_pct: i32,
    pub enemy_slow_ticks: u32,
    pub enemy_cooldown: u32,
    pub ally_heal: i32,
    pub ally_haste_pct: i32,
    pub ally_haste_ticks: u32,
    pub ally_cooldown: u32,
}

/// Active parameters for Urn of Shadows, Spirit Vessel, and Essence Distiller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoulRelease {
    pub heal_per_second: i32,
    pub damage_per_second: i32,
    pub current_hp_drain_pct: u8,
    pub restoration_cut_pct: u8,
    pub duration_ticks: u32,
    pub heal_effect: dotaoss_proto::EffectId,
    pub damage_effect: dotaoss_proto::EffectId,
    pub ground_duration_ticks: u32,
    pub latch_range: i32,
    pub latch_vision: i32,
    pub linger_vision_ticks: u32,
    pub true_sight_and_vision: bool,
}

/// Active parameters for Holy Locket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HolyLocket {
    pub hp_per_charge: i32,
    pub mana_per_charge: i32,
    pub charge_radius: i32,
    pub active_heal_amp_pct: i32,
    pub active_buff_ticks: u32,
    pub recharge_ticks: u32,
}

/// Active parameters for Bloodslinger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bloodslinger {
    pub speed: i32,
    pub radius: i32,
    pub impact_damage: i32,
    pub damage_per_second: i32,
    pub slow_min_pct: i32,
    pub slow_max_pct: i32,
    pub debuff_ticks: u32,
}

/// How an item with [`DeathCharge`] reacts when its own bearer dies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelfDeathCharge {
    /// Gains no charge on its own bearer's death.
    None,
    /// Gains full death charges on its own bearer's death (Spirit Vessel).
    Full,
    /// Gains 1 charge on its own bearer's death only when currently empty (Urn of Shadows, 7.33+).
    OneIfEmpty,
}

/// Passive enemy-hero death charge acquisition (Urn, Spirit Vessel, Essence Distiller).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeathCharge {
    pub radius: i32,
    pub initial_charges: u8,
    pub additional_charges: u8,
    pub self_death: SelfDeathCharge,
    /// Whether it takes the charge an Urn of Shadows held beside it would have gained.
    pub takes_urn_charge: bool,
}

/// Passive recharging barrier charges on player/Roshan damage (Consecrated Wraps).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChargeBarrier {
    pub max_charges: u8,
    pub recharge_ticks: u32,
    pub barrier_per_stack: i32,
    pub max_barrier: i32,
    pub duration_ticks: u32,
    pub move_speed_pct: u8,
}

/// Where a scroll carries and what it shows on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scroll {
    /// The nearest it lands to the centre of the building it carries to.
    pub min_distance: i32,
    /// The furthest it lands from that centre.
    pub max_distance: i32,
    /// Radius of the flying sight its side has around where it lands while
    /// it is channelled.
    pub sight_radius: i32,
}

/// A thrown grenade: its flight, its blast and the debuff it leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grenade {
    /// World units a second it flies.
    pub speed: i32,
    /// How far from where it lands it reaches, in world units.
    pub radius: i32,
    /// Magical damage it lands on each it reaches.
    pub impact_damage: i32,
    /// Magical damage its debuff lands on every whole second.
    pub damage_per_second: i32,
    /// Percent its debuff takes off movement speed.
    pub slow_pct: i32,
    /// Ticks its debuff lasts.
    pub debuff_ticks: u32,
}

/// How a shop keeps an item sold from a limited stock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stock {
    /// How many it holds when the match starts.
    pub initial: u8,
    /// How many it holds at most.
    pub max: u8,
    /// Ticks it takes to gain one more while it holds fewer than `max`.
    pub restock_ticks: u32,
    /// The tick, counted from the start of the pregame, its first one comes in at, after which
    /// it restocks as usual; zero for one stocked from the start. Dota's `ItemInitialStockTime`
    /// counts game time from the pregame's start: its 990 s for Aghanim's Shard is the 15:00 of
    /// a game clock that starts at -1:30.
    pub opens_ticks: u32,
}

/// One set of parts an item is built from, and the attribute the build is
/// set to when it comes of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recipe<'a> {
    pub parts: &'a [ItemId],
    /// Whether each part is one charge of a stack, which the build takes, and
    /// not a whole item: Dota's `ItemRecipeConsumesCharges`.
    pub by_charges: bool,
    /// The attribute the built item is set to. Absent for one set to none.
    pub mode: Option<Attribute>,
}

/// Most parts one recipe of the catalog asks for: the server assembles a build
/// from parts held in a fixed set of slots this wide, and the catalog's
/// build-time checks refuse a row whose recipe asks for more. Dota's Battle Fury asks for five:
/// Perseverance, two Broadswords, a Quelling Blade and its recipe.
pub const MAX_COMPONENTS: usize = 5;

/// Who may receive the physical item; copied illusion inventory is never a carrier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupEligibility {
    InventoryCarrier,
    RealHero,
}

/// The attribute points a used-up Forager's Stats gives, in the script's units (points, not
/// tenths).
#[derive(Clone, Copy, Debug)]
pub struct ForagedStats {
    /// Points of the user's primary attribute.
    pub primary: ScriptValue,
    /// Points of each attribute for a user without a primary one.
    pub universal: ScriptValue,
}

/// One entry of the catalog.
#[derive(Clone, Copy, Debug)]
pub struct ItemDef {
    /// Permanently upgrades the recipient when acquired or used in the declared way.
    pub permanent: Option<crate::PermanentItem>,
    pub attack_break: Option<crate::AttackBreak>,
    /// Stat auras emitted by each active copy through the ordinary aura system.
    pub auras: &'static [crate::ItemAura],
    /// The templates referenced by its auras and active grants.
    pub modifiers: &'static [crate::ItemModifier],
    /// Rules declared by this row for carrying and destroying the item.
    pub limits: crate::ItemLimits,
    pub pickup: PickupEligibility,
    /// Automatic collection distance in world units. Zero requires a Take order.
    pub auto_pickup_radius: i32,
    /// Dota's `ItemCastOnPickup`: see [`crate::AcquireMode::CastOnPickup`].
    pub cast_on_pickup: bool,
    /// Whether an illusion carrying this item triggers its passive/on-attack runtime effects
    /// (e.g. Vile Phial Toxic Tincture; false for Specialist's Array).
    pub works_on_illusions: bool,
    /// Picking up or destroying it is public information for both sides.
    pub public_loot: bool,
    /// Placement is a public map event, including its location.
    pub public_placement: bool,
    /// Its stack cooldown advances only in a hero's active inventory.
    pub cooldown_in_inventory: bool,
    /// Optional cooldown acceleration when an enemy hero is within range (Skypiercer).
    pub proximity_cooldown: Option<crate::ProximityCooldown>,
    /// Lifetime begun when an unowned ground item is first picked up.
    pub pickup_lifetime: u32,
    /// Delay before its hero returns at the death position.
    pub reincarnation: Option<u32>,
    /// Recovery applied to its carrier when its lifetime ends or it is reclaimed.
    pub expiry_recovery: Option<Recovery>,
    /// The id it answers to on the wire, which [`ITEMS`]
    /// places it at.
    pub id: ItemId,
    /// Dota's internal name of the item, its line of the id registry: what
    /// every data file and asset knows it by.
    pub key: &'static str,
    /// Price in gold.
    pub cost: i32,
    /// Dota's `SecretShop`: the item needs a carrier at a secret shop.
    pub secret_shop: bool,
    /// Uses it is bought with. Zero for one that is never used up.
    ///
    /// A stack left holding none is gone, unless it may gain them again
    /// through [`ItemDef::cast_charges`].
    pub charges: u8,
    /// Maximum recharge-based charges (e.g. Hand of Midas's 2 charges). Zero if not charge-recharging.
    pub max_charges: u8,
    /// Ticks to restore one recharge-based charge. Zero if not charge-recharging.
    pub charge_restore_ticks: u32,
    /// Maximum merged charges; zero disables merging and per-charge value and regeneration.
    pub stack_limit: u8,
    /// Charges it may hold, each one gained from an enemy cast within its
    /// [`charge_radius`](ItemDef::charge_radius). Zero for one that gains none.
    pub cast_charges: u8,
    /// Ticks before it may be used again.
    pub cooldown: u32,
    /// Whether that wait is owed by whoever used it rather than by the stack:
    /// buying another does not buy a fresh wait.
    pub shared_wait: bool,
    /// Mana using it costs.
    pub mana_cost: i32,
    /// Health using it costs, never the last point.
    pub health_cost: i32,
    /// How each side's shop keeps it. Absent for one sold without limit.
    pub stock: Option<Stock>,
    /// Ticks of waiting a blow that [`breaks_regen`](crate::breaks_regen)
    /// puts on it. Zero for one that answers to no blow.
    pub breaks_on_damage: u32,
    /// Which attribute it is set to when bought. Absent for one that is set
    /// to none.
    pub mode: Option<Attribute>,
    /// Points of whichever attribute it is set to that it adds.
    pub mode_bonus: i32,
    /// What it is built from. Empty for one that is bought whole.
    pub components: &'static [ItemId],
    /// Other sets of parts it is built from as well, each setting the build
    /// to an attribute of its own. Empty for one with a single recipe.
    pub alternatives: &'static [Recipe<'static>],
    /// One bit per part position in each native recipe, set on starred requirements.
    pub recipe_starred_parts: &'static [u8],
    /// What it adds to whoever carries it; health regeneration is per charge when mergeable.
    pub carried: Carried,
    /// What it adds to a carrier with a ranged attack instead. Absent for
    /// one that adds the same to every carrier.
    pub ranged: Option<Carried>,
    /// Per-level carried stats for items whose passive stats scale by physical item level
    /// (neutral enchantments levels 1..=3). Empty for items that use `carried` / `ranged`.
    pub carried_levels: &'static [Carried],
    /// Whether the entry is retired: its id keeps its place, but nothing
    /// sells, builds or carries it any more.
    pub retired: bool,
    /// How a use of it is aimed. Absent for one that cannot be used.
    pub aim: Option<Aim>,
    /// Targeting fields from the item script. Some item effects refine these at runtime.
    pub target_team: Option<crate::TargetTeam>,
    pub target_types: crate::UnitTargets,
    pub target_flags: crate::TargetFlags,
    /// How far one use reaches, in world units: Dota's `AbilityCastRange`.
    /// Zero for one that reaches nowhere of its own.
    pub cast_range: i32,
    /// Dota's `AbilityBehavior` flags.
    pub behavior: Behavior,
    /// Whether the pierce chance uses the attack's item potency.
    pub pierce_uses_potency: bool,
    /// Dota's `AbilityValues`: each a number a level, by Dota's key.
    pub values: &'static [(&'static str, &'static [Dec])],
    /// Charges one use costs.
    pub spends: Spends,
    /// Milliseconds of cast point. Zero: the effect lands in the same tick.
    pub point: u32,
    /// Milliseconds of animation after. Zero: the body is not held.
    pub backswing: u32,
    /// Ticks it runs on after the use. Zero: over at once.
    pub duration: u32,
    /// Imported channel duration in milliseconds when sub-second precision matters.
    pub channel_ms: u32,
    /// Whether a use wants mana missing, and takes its user as the target.
    pub mana_deficit: bool,
    /// Whether a use goes off beside whatever the body is doing and breaks
    /// none of it off: Dota's `DOTA_ABILITY_BEHAVIOR_IMMEDIATE`. A channel it
    /// does not ignore it still breaks. Only an item with no cast point,
    /// backswing or duration may.
    pub immediate: bool,
    /// Whether ordering it while a channel runs leaves the channel be:
    /// Dota's `DOTA_ABILITY_BEHAVIOR_IGNORE_CHANNEL`. Only an item with no
    /// cast point, backswing or duration may.
    pub ignores_channel: bool,
    /// Whether no shop sells it: it only ever comes of what a seat holds.
    pub unbuyable: bool,
    /// Whether a stack that has spent its last charge stays, to be refilled:
    /// the Bottle's, filled again at the fountain. Any other is gone.
    pub kept_empty: bool,
    /// Whether an order may also aim it at an allied hero in reach, besides
    /// the nothing its [`aim`](ItemDef::aim) names: Dota's
    /// `DOTA_ABILITY_BEHAVIOR_OPTIONAL_UNIT_TARGET`.
    pub ally_target: bool,
    /// The item whose wait this one is owed under, when it shares one with
    /// others: the first of the catalogue naming its [`wait_group`](Self::wait_group).
    /// Absent: its own. Worked out from the groups when the catalogue is placed.
    pub wait_key: Option<ItemId>,
    /// Dota's `AbilitySharedCooldown`: the name of the cooldown it shares with every item
    /// naming the same one (the Magic Stick's and the Magic Wand's "magicwand"). Absent for one
    /// that names none; identical items share theirs anyway.
    pub wait_group: Option<&'static str>,
    /// The sets of parts it is built from by charges, one charge of each
    /// part listed (the lotuses, Royale with Cheese): the build takes those
    /// charges wherever the bag holds them, whichever stacks, and is one
    /// charge of this item. Unlike [`ItemDef::components`] they are not sold.
    pub charge_recipes: &'static [&'static [ItemId]],
    /// How near a unit must stand to take it off the ground, in world
    /// units. Zero for the usual [`rules::TAKE_ITEM_RANGE`].
    pub take_range: i32,
    /// What using it does.
    pub effect: UseSpec,
    /// What a use aimed at an allied unit does, within [`cast_range`](Self::cast_range) of
    /// the user. Absent for one that cannot be used on an ally.
    pub ally: Option<AllyUse>,
    /// Ticks a stack of it lives once it is made, then it is gone from wherever it lies.
    /// Zero: it lasts.
    pub lifetime: u32,
    /// When a build of it may be taken apart again: Dota's
    /// `ItemDisassembleRule`.
    pub disassemble: DisassembleRule,
    /// What its passive lays on whatever its carrier's attacks strike, as a
    /// modifier ([`ModifierKind::Laid`](crate::ModifierKind::Laid)). Absent
    /// for an item whose passive lays nothing.
    pub on_attack: Option<OnAttack>,
    /// Extra combat hook associated with carrying a neutral artifact.
    pub neutral_passive: Option<NeutralPassive>,
    /// The magical damage its passive blocks off a blow on its carrier, a charge a block: Dota's
    /// Infused Raindrops. Absent for an item that blocks nothing.
    pub magic_block: Option<MagicBlock>,
    /// Passive melee double-strike (Echo Sabre, Harpoon).
    pub echo_strike: Option<EchoStrike>,
    /// The percent of movement speed a neutral item slows its enemies by, a number for each of
    /// its levels (Rattlecage, Stormcrafter): what its slow effect's stat table reads.
    pub slow_pct: Option<ScriptValue>,
    /// What a Forager's Stats gives its user when it is used up: what the table of its effect
    /// reads.
    pub foraged_stats: Option<ForagedStats>,
    /// Passive unit-targeted spell-cast proc (Phylactery, Caduceus).
    pub spell_cast_proc: Option<SpellCastProc>,
    /// Passive carried True Sight radius (Gem of True Sight).
    pub passive_true_sight: i32,
    /// `IsTempestDoubleClonable`: whether a Tempest Double's bag gets a copy of it. The script
    /// says no for most consumables, the wards, Bottle, Refresher Shard, Aegis and Rapier.
    pub tempest_clonable: bool,
    /// Whether this item drops on the ground when its carrier dies (Gem of True Sight).
    pub drops_on_death: bool,
    /// Nearby enemy hero death charge gain (Urn, Spirit Vessel, Essence Distiller).
    pub death_charge: Option<DeathCharge>,
    /// Passive recharging damage barrier (Consecrated Wraps).
    pub charge_barrier: Option<ChargeBarrier>,
}

/// A carried passive that blocks a fixed share of a large magical blow from an enemy, a charge
/// and its item's cooldown a block: Dota's Infused Raindrops' Magical Damage Block ("Consumes a
/// charge to block 120 magic damage from damage instances over 75 damage").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MagicBlock {
    /// The magical damage it blocks of one blow, after the carrier's magic resistance:
    /// `magic_damage_block`.
    pub amount: i32,
    /// The least magical damage a blow must deal, before reductions and after the dealer's
    /// amplification, for it to block: `min_damage`.
    pub min_damage: i32,
}

/// What an item's passive lays on whatever its carrier's attack strikes: Dota's attack
/// modifiers. The struck wears it before the attack's own damage lands (Dota: "The attacks first
/// apply the debuff, then their own attack damage"); another attack of the same item freshens it,
/// and several of one item carried lay it once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnAttack {
    /// The effect the struck wears.
    pub effect: dotaoss_proto::EffectId,
    /// How long it holds, in ticks.
    pub ticks: u32,
    /// Armor it takes off: Dota's Corruption.
    pub armor: Fixed,
    /// Magical damage it removes from the struck's health every second it
    /// is worn, the first a second after it is laid: Dota's Poison Attack, an
    /// HP removal that sets off nothing that answers to damage and never takes
    /// the last point.
    pub dps: i32,
    /// How often it removes its share of `dps`, in ticks: the item's
    /// `tick_interval`; zero for one that removes nothing.
    pub beat_ticks: u32,
    /// Percent of its pace a melee wearer walks slower: Dota's Frost slows
    /// "13% (6% against melee targets)".
    pub slow_pct: i32,
    /// Percent of its pace a ranged wearer walks slower.
    pub ranged_slow_pct: i32,
    /// Percent taken off the wearer's Health Restoration: what it
    /// regenerates and every heal it takes.
    pub restoration_cut_pct: i32,
    /// What it lands on.
    pub affects: Affects,
    pub building_effectiveness_pct: i32,
    /// Whether it goes through spell immunity: the item's `SpellImmunityType`.
    pub pierces_immunity: bool,
    /// Whether an illusion can lay the effect with its attacks.
    pub by_illusions: bool,
    pub armor_uses_potency: bool,
    pub melee_slow_uses_potency: bool,
    pub ranged_slow_uses_potency: bool,
    pub restoration_uses_potency: bool,
    /// Attack speed taken off a melee wearer (Eye of Skadi).
    pub attack_slow: i32,
    /// Attack speed taken off a ranged wearer.
    pub ranged_attack_slow: i32,
    pub attack_slow_uses_potency: bool,
    /// Percent reduction to outgoing spell damage (Mage Slayer).
    pub spell_amp_debuff_pct: i32,
    pub spell_amp_debuff_uses_potency: bool,
    /// Attacker-intelligence-scaled periodic magical damage in thousandths of INT per second
    /// (Witch Blade 750, Parasma 850).
    pub int_dps_milli: i32,
    /// Target max-HP-scaled periodic magical damage in thousandths of a percent per second
    /// (Hydra's Breath 2500 = 2.5% of target max HP per second).
    pub max_hp_dps_milli: i32,
    /// Whether periodic damage from this debuff is lethal normal magical damage (true for Mage
    /// Slayer, Witch Blade, Parasma) rather than non-lethal HP removal (Orb of Venom, Hydra's Breath).
    pub lethal_dps: bool,
    /// Whether that lethal periodic damage is physical rather than magical (Mage Slayer).
    pub physical_dps: bool,
    /// Whether an attack that triggers this cooldown-gated proc gains True Strike (Witch Blade, Parasma).
    pub true_strike_on_proc: bool,
    /// Separate non-cooldown-gated magic resistance reduction percent applied on attack (Parasma).
    pub magic_resist_cut_pct: i32,
    /// Duration of the separate magic resistance reduction debuff, in ticks.
    pub magic_resist_cut_ticks: u32,
    /// Effect shown by the separate magic resistance reduction debuff.
    pub magic_resist_cut_effect: Option<dotaoss_proto::EffectId>,
    pub magic_resist_cut_uses_potency: bool,
    /// Whether illusions apply the separate magic resistance reduction debuff (Parasma Magic Corruption).
    pub magic_resist_cut_by_illusions: bool,
    /// Mana burned per landed attack (Diffusal Blade, Disperser).
    pub mana_burn: i32,
    pub mana_burn_uses_potency: bool,
    /// Physical bonus damage dealt per point of mana burned, in thousandths (1000 = 1.0x).
    pub damage_per_burn_milli: i32,
    /// Permanent bonus attack damage gained on enemy hero kill while debuffed (Desolator Soul Stealer).
    pub kill_stack_damage: i32,
    /// Permanent bonus attack damage gained on enemy hero assist while debuffed.
    pub assist_stack_damage: i32,
    /// Cap on accumulated kill/assist stack damage.
    pub max_stack_damage: i32,
}

impl OnAttack {
    pub const PLAIN: Self = Self {
        effect: dotaoss_proto::EffectId(0),
        ticks: 0,
        armor: Fixed::ZERO,
        dps: 0,
        beat_ticks: 0,
        slow_pct: 0,
        ranged_slow_pct: 0,
        restoration_cut_pct: 0,
        affects: Affects::EnemyUnits,
        building_effectiveness_pct: 0,
        pierces_immunity: false,
        by_illusions: false,
        armor_uses_potency: false,
        melee_slow_uses_potency: false,
        ranged_slow_uses_potency: false,
        restoration_uses_potency: false,
        attack_slow: 0,
        ranged_attack_slow: 0,
        attack_slow_uses_potency: false,
        spell_amp_debuff_pct: 0,
        spell_amp_debuff_uses_potency: false,
        int_dps_milli: 0,
        max_hp_dps_milli: 0,
        lethal_dps: false,
        physical_dps: false,
        true_strike_on_proc: false,
        magic_resist_cut_pct: 0,
        magic_resist_cut_ticks: 0,
        magic_resist_cut_effect: None,
        magic_resist_cut_uses_potency: false,
        magic_resist_cut_by_illusions: false,
        mana_burn: 0,
        mana_burn_uses_potency: false,
        damage_per_burn_milli: 0,
        kill_stack_damage: 0,
        assist_stack_damage: 0,
        max_stack_damage: 0,
    };
    pub fn takes(self, foe: bool, kind: Option<dotaoss_proto::UnitKind>) -> bool {
        self.affects.takes(foe, kind)
            || (foe
                && self.building_effectiveness_pct > 0
                && kind.is_some_and(|kind| crate::kind_def(kind).structure))
    }

    pub fn building_effectiveness(self, structure: bool) -> ItemPotency {
        if structure && self.building_effectiveness_pct > 0 {
            ItemPotency::from_percent(self.building_effectiveness_pct as u8)
        } else {
            ItemPotency::FULL
        }
    }

    /// Armor removed by this application of the debuff.
    pub fn armor_at(self, potency: ItemPotency) -> Fixed {
        Fixed {
            raw: potency
                .for_value(self.armor_uses_potency)
                .scale(self.armor.raw),
        }
    }

    /// Slow in basis points. An illusion's slow can be a fractional percent.
    pub fn slow_bp_at(self, ranged: bool, potency: ItemPotency) -> i32 {
        let (pct, marked) = if ranged {
            (self.ranged_slow_pct, self.ranged_slow_uses_potency)
        } else {
            (self.slow_pct, self.melee_slow_uses_potency)
        };
        potency.for_value(marked).scale(pct * 100)
    }

    /// Attack speed removed by this application of the debuff.
    pub fn attack_slow_at(self, ranged: bool, potency: ItemPotency) -> i32 {
        let amount = if ranged {
            self.ranged_attack_slow
        } else {
            self.attack_slow
        };
        potency
            .for_value(self.attack_slow_uses_potency)
            .scale(amount)
    }

    /// Outgoing spell damage reduction in basis points.
    pub fn spell_amp_debuff_bp_at(self, potency: ItemPotency) -> i32 {
        potency
            .for_value(self.spell_amp_debuff_uses_potency)
            .scale(self.spell_amp_debuff_pct * 100)
    }

    /// Magic resistance reduction percent for the separate MR debuff.
    pub fn magic_resist_cut_pct_at(self, potency: ItemPotency) -> i32 {
        potency
            .for_value(self.magic_resist_cut_uses_potency)
            .scale(self.magic_resist_cut_pct)
    }

    /// Whether this debuff deals periodic damage over time.
    pub const fn has_periodic_damage(self) -> bool {
        self.dps > 0 || self.max_hp_dps_milli > 0 || self.int_dps_milli > 0
    }

    /// Health restoration lost, in basis points.
    pub fn restoration_cut_bp_at(self, potency: ItemPotency) -> i32 {
        potency
            .for_value(self.restoration_uses_potency)
            .scale(self.restoration_cut_pct * 100)
    }
}

/// The share of potency-marked item values an attack applies, in basis points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ItemPotency(u16);

impl ItemPotency {
    pub const FULL: Self = Self(rules::NOMINAL_BP as u16);
    pub const ILLUSION: Self = Self(crate::engine_constants::ILLUSION_POTENCY_BP);
    pub const ILLUSION_RUNE: Self = Self(crate::engine_constants::ILLUSION_RUNE_POTENCY_BP);

    pub const fn basis_points(self) -> u16 {
        self.0
    }

    pub const fn from_percent(pct: u8) -> Self {
        Self((pct as u16) * 100)
    }

    pub fn from_bonus_percent(bonus: i32) -> Self {
        Self(
            100_i32
                .saturating_add(bonus)
                .saturating_mul(100)
                .clamp(0, i32::from(u16::MAX)) as u16,
        )
    }

    pub const fn from_bp(bp: u16) -> Self {
        Self(bp)
    }

    pub const fn for_value(self, uses_potency: bool) -> Self {
        if uses_potency { self } else { Self::FULL }
    }

    pub fn scale(self, amount: i32) -> i32 {
        (i64::from(amount) * i64::from(self.0) / i64::from(rules::NOMINAL_BP)) as i32
    }

    pub fn odds(self, odds: Odds) -> Odds {
        Odds::parts((self.scale(odds.get() as i32) as u32).min(Odds::WHOLE))
    }
}

/// What an item's attack passive lands on, of what its carrier strikes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Affects {
    /// Enemy units, summoned wards (`UnitKind::WardCombat`), and buildings; excludes allies,
    /// Observer/Sentry Wards, banners, and couriers.
    EnemyUnitsAndBuildings,
    /// Enemy units alone: no ally, building, ward or courier.
    EnemyUnits,
    /// Enemy units excluding Roshan, buildings, wards and couriers.
    EnemyUnitsNoRoshan,
    /// Enemy hero bodies, including hero illusions, and creep-heroes.
    EnemyHeroes,
}

impl Affects {
    pub fn takes(self, foe: bool, kind: Option<dotaoss_proto::UnitKind>) -> bool {
        use dotaoss_proto::UnitKind;
        match self {
            Self::EnemyUnitsAndBuildings => {
                foe && kind.is_some_and(|kind| {
                    !matches!(
                        kind,
                        UnitKind::Ward
                            | UnitKind::WardSentry
                            | UnitKind::Banner
                            | UnitKind::Courier
                    )
                })
            }
            Self::EnemyUnits => {
                foe && kind.is_some_and(|kind| {
                    !crate::kind_def(kind).structure
                        && !matches!(
                            kind,
                            UnitKind::Ward
                                | UnitKind::WardSentry
                                | UnitKind::WardCombat
                                | UnitKind::Courier
                        )
                })
            }
            Self::EnemyUnitsNoRoshan => {
                foe && kind.is_some_and(|kind| {
                    !crate::kind_def(kind).structure
                        && !matches!(
                            kind,
                            UnitKind::Ward
                                | UnitKind::WardSentry
                                | UnitKind::WardCombat
                                | UnitKind::Courier
                                | UnitKind::Roshan
                        )
                })
            }
            Self::EnemyHeroes => foe && matches!(kind, Some(UnitKind::Hero | UnitKind::CreepHero)),
        }
    }
}

/// What a use of an item aimed at an allied unit does, where Dota lets it: the cast on a hero
/// ("Hold Control to use on a nearby allied hero") or the give of one charge ("Hold Control to
/// give one Observer Ward to an allied hero"; a Tango cast on an allied hero).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllyUse {
    /// The item's own effect lands on the ally instead of its user, at `percent` of its amount.
    /// It costs what a use costs.
    Effect { percent: i32 },
    /// One charge goes into the ally's bag, as `item` or, absent, as the kind it is. It costs
    /// no mana, starts no wait and keeps no other use of the stack from going on.
    Give { item: Option<ItemId> },
}

pub use dotaoss_data::{DisassembleRule, ItemShareability};

impl Carried {
    /// Total percentage movement speed bonus in basis points (`move_speed_pct * 100 + move_speed_bp`).
    pub fn total_move_speed_bp(&self) -> i32 {
        let bp_per_pct = crate::percent_to_bp(1);
        self.move_speed_pct * bp_per_pct + self.move_speed_bp
    }

    fn set_total_move_speed_bp(&mut self, value: i32) {
        let bp_per_pct = crate::percent_to_bp(1);
        self.move_speed_pct = value / bp_per_pct;
        self.move_speed_bp = value % bp_per_pct;
    }
}

impl ItemDef {
    /// Whether this stack's current charges are shown and checked before use.
    pub const fn tracks_charges(&self) -> bool {
        self.charges > 0
            || self.cast_charges > 0
            || self.death_charge.is_some()
            || self.carried.kill_stack_cap > 0
    }

    /// Whether a stack is gone from its slot with its last charge, rather than wait there to be
    /// charged again.
    pub const fn leaves_once_spent(&self) -> bool {
        self.cast_charges == 0 && !self.kept_empty
    }

    /// Whether the wait lives only on the seat, as for a standard teleport scroll.
    pub const fn seat_cooldown_only(&self) -> bool {
        self.shared_wait && !self.cooldown_in_inventory
    }

    /// Dota 7.42a `ItemShareability` class for this item.
    pub fn shareability(&self) -> ItemShareability {
        match self.key {
            "item_bottle" => ItemShareability::PartiallyShareable,
            "item_tango_single"
            | "item_tpscroll"
            | "item_ward_observer"
            | "item_ward_sentry"
            | "item_ward_dispenser"
            | "item_smoke_of_deceit"
            | "item_dust"
            | "item_cheese"
            | "item_royale_with_cheese"
            | "item_refresher_shard"
            | "item_famango"
            | "item_great_famango"
            | "item_greater_famango"
            | "item_aegis"
            | "item_gem"
            | "item_aghanims_shard_roshan"
            | "item_ultimate_scepter_roshan"
            | "item_roshans_banner"
            | "item_horn_of_battle_greater" => ItemShareability::FullyShareable,
            _ => ItemShareability::NotShareable,
        }
    }

    /// Whether an item purchased by one seat still grants passive/active effects when carried by
    /// an allied seat.
    pub fn shareable_with_allies(&self) -> bool {
        self.shareability() != ItemShareability::NotShareable
    }

    /// Whether a foreign enemy carrier may use this item (Gem, Roshan drops, Healing Lotuses).
    pub fn usable_by_enemies(&self) -> bool {
        self.shareability() == ItemShareability::FullyShareable
            && !matches!(
                self.key,
                "item_tango_single"
                    | "item_tpscroll"
                    | "item_ward_observer"
                    | "item_ward_sentry"
                    | "item_ward_dispenser"
                    | "item_smoke_of_deceit"
                    | "item_dust"
            )
    }

    /// Whether a Tempest Double's bag gets a copy of it: never for what the script keeps from
    /// the double, nor for what would spill or hand over a real item or upgrade from a copy (a
    /// drop on death, an immediate-upgrade item, a reincarnation). Consumable permanent-upgrade
    /// items that are `tempest_clonable` (Moon Shard) are carried for their stats while active use
    /// refuses non-physical copies.
    pub fn copyable_by_double(&self) -> bool {
        self.tempest_clonable
            && !self.drops_on_death
            && !matches!(
                self.permanent.map(|grant| grant.on),
                Some(crate::UpgradeOn::Purchase | crate::UpgradeOn::Assemble)
            )
            && self.reincarnation.is_none()
            && !matches!(
                self.id,
                ItemId::RAPIER | ItemId::REFRESHER_SHARD | ItemId::WARD_DISPENSER
            )
    }

    /// The radius of the area a use at a point takes in, in world units:
    /// Dota's `AbilityAOERadius`. Absent for one that takes in no area round
    /// its point.
    /// Area preview for the physical item's level, including a ward's aura or sight.
    pub fn radius_at(&self, level: u8) -> Option<i32> {
        if let UseSpec::Ward { units, .. } = self.effect {
            let unit = units[usize::from(level.saturating_sub(1)).min(units.len() - 1)].unit();
            Some(unit.auras.first().map_or(
                if unit.true_sight > 0 {
                    unit.true_sight
                } else {
                    unit.day_vision
                },
                |a| a.radius,
            ))
        } else {
            self.radius()
        }
    }
    pub const fn radius(&self) -> Option<i32> {
        match self.effect {
            UseSpec::Grenade(grenade) => Some(grenade.radius),
            UseSpec::Bloodslinger(spec) => Some(spec.radius),
            UseSpec::SoulRelease(spec) if spec.latch_range > 0 => Some(spec.latch_range),
            UseSpec::Support(support) => {
                let mut radius = support.radius;
                let mut at = 0;
                while at < support.grants.len() {
                    if let Some(steal) = self.modifiers[support.grants[at] as usize].movement_steal
                        && steal.radius > radius
                    {
                        radius = steal.radius;
                    }
                    at += 1;
                }
                Some(radius)
            }
            UseSpec::Wave(wave) => Some(wave.radius),
            UseSpec::AreaEffect(area) => Some(area.radius),
            UseSpec::Purge(spec) if spec.radius > 0 => Some(spec.radius),
            UseSpec::Meteor { radius, .. } => Some(radius),
            UseSpec::Toggle => match self.auras.first() {
                Some(aura) => Some(aura.radius),
                None => None,
            },
            UseSpec::Blink {
                on_land: Some(BlinkLand::Overwhelming { radius, .. }),
                ..
            } => Some(radius),
            UseSpec::Dust { radius, .. } => Some(radius),
            UseSpec::GemScan { active_radius, .. } => Some(active_radius),
            UseSpec::Smoke { radius, .. } => Some(radius),
            _ => None,
        }
    }

    /// The value Dota keys `key`, one number a level; none for an item
    /// without it.
    pub fn value(&self, key: &str) -> Option<&'static [Dec]> {
        self.values
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, levels)| *levels)
    }

    /// What it adds to a carrier, ranged or not.
    pub const fn carried_by(&self, ranged: bool) -> &Carried {
        match &self.ranged {
            Some(carried) if ranged => carried,
            _ => &self.carried,
        }
    }

    /// What it adds to a carrier at physical item `level` (1-based), given melee/ranged form flags.
    /// A unit that counts as both melee and ranged (e.g. Vengeful Spirit's Retribution) takes the
    /// melee bonus while keeping ranged-only strikes (e.g. Hydra's Breath / Specialist's Array), and
    /// blocks damage as a ranged one.
    pub const fn carried_for_forms(&self, melee: bool, ranged: bool, level: u8) -> Carried {
        if melee && ranged && self.carried_levels.is_empty() {
            let mut best = self.carried;
            best.damage_block = self.carried_by(true).damage_block;
            if best.strikes.is_empty()
                && let Some(ranged_carried) = &self.ranged
                && !ranged_carried.strikes.is_empty()
            {
                best.strikes = ranged_carried.strikes;
            }
            return best;
        }
        *self.carried_at(ranged && !melee, level)
    }

    /// What it adds to a carrier at physical item `level` (1-based), ranged or not.
    pub const fn carried_at(&self, ranged: bool, level: u8) -> &Carried {
        if !self.carried_levels.is_empty() {
            let index = (level.saturating_sub(1)) as usize;
            let last = self.carried_levels.len() - 1;
            return &self.carried_levels[if index < last { index } else { last }];
        }
        self.carried_by(ranged)
    }

    /// Every set of parts it is built from: its components, set to its
    /// [`mode`](ItemDef::mode), then its alternatives. Nothing for one that
    /// is bought whole.
    pub fn recipes(&self) -> impl Iterator<Item = Recipe<'static>> + '_ {
        let first = (!self.components.is_empty()).then_some(Recipe {
            parts: self.components,
            by_charges: false,
            mode: self.mode,
        });
        let by_charges = self.charge_recipes.iter().map(|&parts| Recipe {
            parts,
            by_charges: true,
            mode: None,
        });
        first
            .into_iter()
            .chain(self.alternatives.iter().copied())
            .chain(by_charges)
    }

    /// What a drink of it mends, if it is drunk.
    pub const fn mend(&self) -> Option<Mend> {
        match self.effect {
            UseSpec::Mend(mend) => Some(mend),
            _ => None,
        }
    }

    /// Whether this item is a unit-targeted allied mend without an `AllyUse` split (Polliwog
    /// Charm): targets only living allied combatants (heroes and creeps — never enemies,
    /// structures, wards, or couriers).
    pub const fn is_allied_unit_mend(&self) -> bool {
        matches!(self.aim, Some(Aim::Unit))
            && self.ally.is_none()
            && matches!(self.effect, UseSpec::Mend(_))
    }

    /// How near a unit must stand to take it off the ground.
    pub const fn take_reach(&self) -> i32 {
        if self.take_range > 0 {
            self.take_range
        } else {
            rules::TAKE_ITEM_RANGE
        }
    }

    /// What a drink of it does, if it is a Bottle.
    pub const fn drink(&self) -> Option<Drink> {
        match self.effect {
            UseSpec::Bottle(drink) => Some(drink),
            _ => None,
        }
    }

    /// Whether it keeps the rune its holder takes: a Bottle does, in place of
    /// letting the rune take effect.
    pub const fn stores_runes(&self) -> bool {
        self.drink().is_some()
    }

    /// Health and mana restored per charge, if it restores.
    pub const fn restore(&self) -> Option<(i32, i32)> {
        match self.effect {
            UseSpec::Restore {
                hp_per_charge,
                mana_per_charge,
                ..
            } => Some((hp_per_charge, mana_per_charge)),
            _ => None,
        }
    }

    /// How far an enemy cast charges it, if it gains charges.
    pub const fn charge_radius(&self) -> Option<i32> {
        match self.effect {
            UseSpec::Restore { charge_radius, .. } => Some(charge_radius),
            UseSpec::HolyLocket(spec) => Some(spec.charge_radius),
            _ => None,
        }
    }

    /// The mana a use restores, if it replenishes.
    pub const fn replenish(&self) -> Option<i32> {
        match self.effect {
            UseSpec::Replenish { mana } => Some(mana),
            _ => None,
        }
    }

    /// Where it carries, if it is a scroll.
    pub const fn scroll(&self) -> Option<Scroll> {
        match self.effect {
            UseSpec::Teleport(scroll) => Some(scroll),
            _ => None,
        }
    }

    /// What it does thrown, if it is a grenade.
    pub const fn grenade(&self) -> Option<Grenade> {
        match self.effect {
            UseSpec::Grenade(grenade) => Some(grenade),
            _ => None,
        }
    }

    /// Identifies shared attack-proc waits independently of an item's active cooldown.
    pub fn attack_proc_wait_group(&self, strike: crate::Strike) -> Option<ItemId> {
        match strike {
            crate::Strike::Chain { .. } => Some(ItemId::MAELSTROM),
            crate::Strike::Bash { .. }
                if self.id == ItemId::SKULL_BASHER || self.key == "item_abyssal_blade" =>
            {
                Some(ItemId::SKULL_BASHER)
            }
            _ => None,
        }
    }

    /// Whether `key` declares a Dormant Curio potency scaling flag.
    pub fn curio_scaled(&self, key: &str) -> bool {
        self.values
            .iter()
            .any(|(name, _)| name.strip_prefix(crate::ITEM_CURIO_PREFIX) == Some(key))
    }

    /// Scales a scripted value once, only when its native value has the Curio flag.
    pub fn curio_value(&self, key: &str, raw: i32, percent: i32) -> i32 {
        if percent == 100 {
            return raw;
        }
        let mark = self.values.iter().find_map(|(name, value)| {
            (name.strip_prefix(crate::ITEM_CURIO_PREFIX) == Some(key))
                .then(|| value.first())
                .flatten()
        });
        mark.map_or(raw, |direction| {
            let multiplier = 100 + (percent - 100) * direction.int();
            raw.saturating_mul(multiplier) / 100
        })
    }

    /// First-level percentage value in basis points, including Curio potency.
    pub fn curio_value_bp(&self, key: &str, percent: i32) -> i32 {
        let raw = self
            .value(key)
            .and_then(|values| values.first())
            .map_or(0, |value| value.0 / 10);
        self.curio_value(key, raw, percent)
    }

    /// First-level integer value of `key`, or `0` when absent.
    pub fn value_int(&self, key: &str) -> i32 {
        self.value(key)
            .and_then(|vals| vals.first())
            .map_or(0, |d| d.0 / 1000)
    }

    /// First-level duration in ticks of `key`, or `0` when absent.
    pub fn value_ticks(&self, key: &str) -> u32 {
        self.value(key)
            .and_then(|vals| vals.first())
            .map_or(0, |d| d.secs().ticks())
    }
}

/// An item that costs nothing, carries nothing and does nothing, so an entry
/// names only what sets it apart.
pub(crate) const PLAIN: ItemDef = ItemDef {
    permanent: None,
    attack_break: None,
    auras: &[],
    modifiers: &[],
    limits: crate::ItemLimits::UNRESTRICTED,
    pickup: PickupEligibility::InventoryCarrier,
    auto_pickup_radius: 0,
    cast_on_pickup: false,
    works_on_illusions: false,
    public_loot: false,
    public_placement: false,
    cooldown_in_inventory: false,
    proximity_cooldown: None,
    pickup_lifetime: 0,
    reincarnation: None,
    expiry_recovery: None,
    id: ItemId(u16::MAX),
    key: "",
    cost: 0,
    secret_shop: false,
    charges: 0,
    max_charges: 0,
    charge_restore_ticks: 0,
    stack_limit: 0,
    cast_charges: 0,
    cooldown: 0,
    shared_wait: false,
    mana_cost: 0,
    health_cost: 0,
    stock: None,
    breaks_on_damage: 0,
    mode: None,
    mode_bonus: 0,
    components: &[],
    alternatives: &[],
    recipe_starred_parts: &[],
    carried: NOTHING,
    ranged: None,
    carried_levels: &[],
    retired: false,
    aim: None,
    target_team: None,
    target_types: crate::UnitTargets::NONE,
    target_flags: crate::TargetFlags::NONE,
    cast_range: 0,
    behavior: Behavior::NONE,
    pierce_uses_potency: false,
    values: &[],
    spends: Spends::Nothing,
    point: 0,
    backswing: 0,
    duration: 0,
    channel_ms: 0,
    mana_deficit: false,
    immediate: false,
    ignores_channel: false,
    unbuyable: false,
    kept_empty: false,
    ally_target: false,
    wait_key: None,
    wait_group: None,
    charge_recipes: &[],
    take_range: 0,
    effect: UseSpec::None,
    ally: None,
    lifetime: 0,
    disassemble: DisassembleRule::Window,
    on_attack: None,
    neutral_passive: None,
    magic_block: None,
    echo_strike: None,
    slow_pct: None,
    foraged_stats: None,
    spell_cast_proc: None,
    passive_true_sight: 0,
    tempest_clonable: true,
    drops_on_death: false,
    death_charge: None,
    charge_barrier: None,
};

/// Key used for the shared wait, including a stack whose item has no catalogue entry.
pub fn item_wait_key(id: ItemId) -> ItemId {
    item_def(id).and_then(|def| def.wait_key).unwrap_or(id)
}

/// What one item is, or nothing if no such item exists or it is retired.
#[inline]
pub fn item_def(id: ItemId) -> Option<&'static ItemDef> {
    ITEMS.get(usize::from(id.0)).filter(|def| !def.retired)
}

/// Whether using this item can start a tracking projectile.
pub fn item_casts_tracking_projectile(id: ItemId) -> bool {
    item_def(id).is_some_and(|def| match def.effect {
        UseSpec::TargetEffect(spec) => spec.missile.is_some(),
        UseSpec::AreaEffect(spec) => spec.missile.is_some(),
        UseSpec::ForcePush(ForceKind::Harpoon { .. }) => true,
        UseSpec::NeutralActive(NeutralActive::Projectile) => true,
        _ => false,
    })
}

/// Whether an explicit projectile handle can name the item. Reverberate fires
/// when the wearer is damaged, so there is no matching player cast to infer it from.
pub fn item_has_projectile(id: ItemId) -> bool {
    item_casts_tracking_projectile(id)
        || item_def(id).is_some_and(|def| {
            matches!(def.effect, UseSpec::Grenade(_) | UseSpec::Bloodslinger(_))
                || def.key == "item_rattlecage"
        })
}

/// The live item a Dota key names, if there is one.
pub fn item_by_key(key: &str) -> Option<ItemId> {
    ITEMS
        .iter()
        .find(|def| !def.retired && def.key == key)
        .map(|def| def.id)
}

/// Ticks Armlet of Mordiggian's and Berserker's Sabatons' Unholy Strength takes to ramp to
/// its full strength: `0.6s` at 30 Hz.
pub const UNHOLY_RAMP_TICKS: u8 = 18;
const _: () = assert!(UNHOLY_RAMP_TICKS as u32 * 10 == 6 * rules::TICKS_PER_SECOND);

/// The strength Unholy Strength of `item` grants after `ramp_ticks` of its ramp: its
/// `unholy_bonus_strength` in even steps, whole at [`UNHOLY_RAMP_TICKS`].
pub fn unholy_strength_bonus_str(item: ItemId, ramp_ticks: u8) -> Fixed {
    let max_str = item_def(item).map_or(0, |def| def.value_int("unholy_bonus_strength"));
    Fixed::from_ratio(
        max_str * i32::from(ramp_ticks.min(UNHOLY_RAMP_TICKS)),
        i32::from(UNHOLY_RAMP_TICKS),
    )
}

/// The armor Unholy Strength of `item` grants after `ramp_ticks` of its ramp: its
/// `unholy_bonus_armor`, once the ramp completes ([`UNHOLY_RAMP_TICKS`]). Dota 7.42a (build 7029)
/// shows a level 1 Mars at 9 armor through the 0.6 s of Armlet of Mordiggian's ramp, its passive
/// armor alone, and at 13 as it ends.
pub fn unholy_strength_bonus_armor(item: ItemId, ramp_ticks: u8) -> Fixed {
    if ramp_ticks < UNHOLY_RAMP_TICKS {
        return Fixed::ZERO;
    }
    Fixed::from_int(item_def(item).map_or(0, |def| def.value_int("unholy_bonus_armor")))
}

/// The health Unholy Strength of `item` has lent its bearer after `ramp_ticks`: what each
/// ramp tick added, and what turning it off takes back.
pub fn unholy_borrowed_hp(item: ItemId, ramp_ticks: u8) -> Fixed {
    Fixed::from_int(crate::strength_health(unholy_strength_bonus_str(
        item, ramp_ticks,
    )))
}

/// One item sold by the match shop, derived locally from the static item catalogue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShopEntry {
    pub id: ItemId,
    /// What it costs whole, in gold.
    pub cost: i32,
    /// What it is built from. Empty for one bought whole.
    pub components: Vec<ItemId>,
    /// Other sets of parts it is built from as well. Empty for one with a single recipe.
    pub alternatives: Vec<Vec<ItemId>>,
    /// Sold only at a secret shop unless the match uses universal shops.
    pub secret_shop: bool,
}

/// Maximum stock on a limited-stock shop shelf, or `None` for unlimited items.
#[inline]
#[must_use]
pub fn stock_max(id: ItemId) -> Option<u8> {
    item_def(id)?.stock.map(|stock| stock.max)
}

/// The shop of a match on `catalogue`, in item id order: what
/// [`Catalogue::sold_items`](crate::Catalogue::sold_items) lists.
pub fn shop_entries(catalogue: crate::Catalogue) -> Vec<ShopEntry> {
    catalogue
        .sold_items()
        .filter_map(|id| crate::sold(id).map(|def| (id, def)))
        .map(|(id, def)| ShopEntry {
            id,
            cost: def.cost,
            secret_shop: def.secret_shop,
            components: def.components.to_vec(),
            alternatives: def
                .alternatives
                .iter()
                .map(|recipe| recipe.parts.to_vec())
                .collect(),
        })
        .collect()
}

/// One stack of an inventory as far as the sum of what is carried cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CarriedItem {
    pub id: ItemId,
    /// Physical item level (1-based; used by multi-level neutral enchantments).
    pub level: u8,
    /// Charges it holds.
    pub charges: u8,
    /// Whether a breakable passive is intact.
    pub passive: bool,
    /// The attribute it is set to, for an item with a mode.
    pub mode: Option<Attribute>,
}

/// One pierce a carrier rolls on each of its attacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pierce {
    /// Its chance.
    pub chance: Odds,
    /// The magical damage it lands.
    pub damage: i32,
    /// A separate magic damage value also makes this pierce available to illusions.
    pub illusion_damage: Option<i32>,
    pub chance_uses_potency: bool,
    /// The item it is.
    pub item: ItemId,
}

/// The pierces carried items roll, each with where it was given: as Dota's
/// Javelin-based items, every item that pierces rolls its own and several
/// may land on one attack, but several of an item that pierces alone (the
/// Monkey King Bar) roll once. Pass only the stacks that count: the
/// inventory proper, none muted.
pub fn carried_pierces(
    items: impl IntoIterator<Item = (usize, ItemId)>,
    ranged: bool,
) -> impl Iterator<Item = (usize, Pierce)> {
    let mut seen: Vec<ItemId> = Vec::new();
    items.into_iter().filter_map(move |(at, id)| {
        let def = item_def(id)?;
        let carried = def.carried_by(ranged);
        if carried.pierce == Odds::NEVER || (carried.pierce_unique && seen.contains(&id)) {
            return None;
        }
        seen.push(id);
        Some((
            at,
            Pierce {
                chance: carried.pierce,
                damage: carried.pierce_damage,
                illusion_damage: def
                    .value("bonus_chance_damage_illu")
                    .and_then(|value| value.first())
                    .map(|value| value.int()),
                chance_uses_potency: def.pierce_uses_potency,
                item: id,
            },
        ))
    })
}

/// The strikes the items carried roll and lay on their carrier's attacks, each with the slot of
/// the item and the item: every item carried its own, however many of one kind (what does not
/// stack among them, the strike's own rule sorts out). Pass only the stacks that count: the
/// inventory proper, none muted.
pub fn carried_strikes(
    items: impl IntoIterator<Item = (usize, ItemId)>,
    ranged: bool,
) -> impl Iterator<Item = (usize, ItemId, Strike)> {
    items.into_iter().flat_map(move |(at, id)| {
        item_def(id)
            .map_or(&[][..], |def| def.carried_by(ranged).strikes)
            .iter()
            .map(move |strike| (at, id, *strike))
    })
}

/// Two magic resistances in basis points as one: what the first lets
/// through, the second lets its share of through.
pub const fn resist_both(first_bp: i32, second_bp: i32) -> i32 {
    assert!(first_bp <= rules::NOMINAL_BP);
    assert!(second_bp <= rules::NOMINAL_BP);
    let nominal = rules::NOMINAL_BP as i64;
    let through = (nominal - first_bp as i64) * (nominal - second_bp as i64) / nominal;
    let combined = nominal - through;
    let min = rules::MIN_MAGIC_RESIST_BP as i64;
    if combined < min {
        rules::MIN_MAGIC_RESIST_BP
    } else {
        combined as i32
    }
}

/// Two positive diminishing-return modifiers in basis points as one:
/// `1 - (1 - first) * (1 - second)`.
pub const fn diminishing_both(first_bp: i32, second_bp: i32) -> i32 {
    let nominal = rules::NOMINAL_BP as i64;
    let a = if first_bp < 0 {
        0
    } else if first_bp > rules::NOMINAL_BP {
        nominal
    } else {
        first_bp as i64
    };
    let b = if second_bp < 0 {
        0
    } else if second_bp > rules::NOMINAL_BP {
        nominal
    } else {
        second_bp as i64
    };
    (nominal - (nominal - a) * (nominal - b) / nominal) as i32
}

/// Two multiplicative amplification/reduction modifiers in basis points as one:
/// `(1 + first) * (1 + second) - 1`.
pub const fn amp_both(first_bp: i32, second_bp: i32) -> i32 {
    let nominal = rules::NOMINAL_BP as i64;
    let a = nominal + first_bp as i64;
    let b = nominal + second_bp as i64;
    let a = if a < 0 { 0 } else { a };
    let b = if b < 0 { 0 } else { b };
    (a * b / nominal - nominal) as i32
}

/// What the items carried add up to, for a carrier with a ranged attack
/// or not: an item with a [`ranged`](ItemDef::ranged) variant adds that to
/// a ranged one. Pass only the stacks that count: the inventory proper,
/// none muted.
///
/// Of the boots carried only the fastest counts, and of the laces only the
/// fastest, the two added up.
pub fn carried_bonus(items: impl Iterator<Item = CarriedItem>, ranged: bool) -> Carried {
    carried_bonus_with(items, ranged, |_, carried| carried)
}

/// Enchanter's Bauble, whose charges raise the bonuses of its equipped enchantment.
pub const ENCHANTERS_BAUBLE: ItemId = ItemId(204);

pub const STONEFEATHER_SATCHEL: ItemId = ItemId(174);

/// What Stonefeather Satchel carries in the mode it is switched to, Feathers or Stones.
/// Build 6997: Feathers "increase ... distance of forced movement effects applied to the wearer
/// by %knockback_resistance%%%", Rocks decrease it as much: a signed resistance.
pub fn stonefeather_bonus(feathers: bool, potency: i32) -> Carried {
    let Some(def) = item_def(STONEFEATHER_SATCHEL) else {
        return Carried::default();
    };
    let resistance = def.curio_value(
        "knockback_resistance",
        def.value_int("knockback_resistance") * 100,
        potency,
    );
    if feathers {
        Carried {
            flat_move_speed: def.value_int("feather_movespeed"),
            all_knockback_resist_bp: -resistance,
            ..Carried::default()
        }
    } else {
        Carried {
            armor: Fixed::from_int(def.value_int("rocks_armor")),
            all_knockback_resist_bp: resistance,
            ..Carried::default()
        }
    }
}

/// The percentage of an enchantment granted by Enchanter’s Bauble.
pub fn enchantment_multiplier(artifact_level: u8, potency: i32) -> i32 {
    let Some(def) = item_def(ENCHANTERS_BAUBLE) else {
        return 100;
    };
    let base = def.value_int("enchantment_bonus_base");
    let growth = def.curio_value(
        "enchantment_bonus_growth",
        def.value_int("enchantment_bonus_growth"),
        potency,
    );
    let steps = i32::from(artifact_level.saturating_sub(1));
    100 + base + growth * steps
}

/// Scales the positive contributions of an enchantment before stacking it with other items.
pub fn amplify_enchantment(c: Carried, mult: i32) -> Carried {
    let scale = |v: i32| v * mult / 100;
    let scale_pos = |v: i32| if v > 0 { scale(v) } else { v };
    let scale_fixed = |f: Fixed| {
        if f > Fixed::ZERO {
            Fixed {
                raw: (i64::from(f.raw) * i64::from(mult) / 100) as i32,
            }
        } else {
            f
        }
    };
    let move_speed_total_bp = scale_pos(c.total_move_speed_bp());
    Carried {
        attributes: dotaoss_proto::Attributes {
            strength: scale_fixed(c.attributes.strength),
            agility: scale_fixed(c.attributes.agility),
            intelligence: scale_fixed(c.attributes.intelligence),
        },
        move_speed: scale_pos(c.move_speed),
        flat_move_speed: scale_pos(c.flat_move_speed),
        move_speed_pct: move_speed_total_bp / 100,
        move_speed_bp: move_speed_total_bp % 100,
        damage: scale_pos(c.damage),
        base_damage_pct: scale_pos(c.base_damage_pct),
        attack_speed: scale_pos(c.attack_speed),
        armor: scale_fixed(c.armor),
        hp: scale_pos(c.hp),
        hp_pct: scale_pos(c.hp_pct),
        mana: scale_pos(c.mana),
        mana_pct: scale_pos(c.mana_pct),
        hp_regen: scale_fixed(c.hp_regen),
        mana_regen: scale_fixed(c.mana_regen),
        evasion: Odds::parts(
            ((u64::from(c.evasion.get()) * mult.max(0) as u64) / 100).min(u64::from(Odds::WHOLE))
                as u32,
        ),
        magic_resist_bp: scale_pos(c.magic_resist_bp),
        lifesteal_pct: scale_pos(c.lifesteal_pct),
        spell_lifesteal_pct: scale_pos(c.spell_lifesteal_pct),
        restoration_amp_bp: scale_pos(c.restoration_amp_bp),
        spell_amp_pct: scale_pos(c.spell_amp_pct),
        status_resist_bp: scale_pos(c.status_resist_bp),
        mana_cost_cut_bp: scale_pos(c.mana_cost_cut_bp),
        cast_speed_pct: scale_pos(c.cast_speed_pct),
        cast_time_reduction_pct: scale_pos(c.cast_time_reduction_pct),
        cast_range_bonus: scale_pos(c.cast_range_bonus),
        cooldown_cut_bp: scale_pos(c.cooldown_cut_bp),
        melee_range: scale_pos(c.melee_range),
        ranged_range: scale_pos(c.ranged_range),
        night_vision: scale_pos(c.night_vision),
        max_hp_regen_bp: scale_pos(c.max_hp_regen_bp),
        bonus_gpm: scale_pos(c.bonus_gpm),
        primary_stat: scale_pos(c.primary_stat),
        primary_stat_universal: scale_pos(c.primary_stat_universal),
        debuff_amp_pct: scale_pos(c.debuff_amp_pct),
        attack_magic_damage: scale_pos(c.attack_magic_damage),
        bat_reduce_pct: scale_pos(c.bat_reduce_pct),
        knockback_resist_bp: scale_pos(c.knockback_resist_bp),
        ..c
    }
}

/// Allows a carrier to apply its artifact potency before comparing stacking winners.
pub fn carried_bonus_with(
    items: impl Iterator<Item = CarriedItem>,
    ranged: bool,
    adjust: impl Fn(&ItemDef, Carried) -> Carried,
) -> Carried {
    carried_bonus_with_forms(items, !ranged, ranged, adjust)
}

/// Like [`carried_bonus_with`], separating melee and ranged bonus eligibility so a carrier that
/// counts as both melee and ranged (e.g. Vengeful Spirit's Retribution) receives melee values
/// while keeping ranged-only properties.
pub fn carried_bonus_with_forms(
    items: impl Iterator<Item = CarriedItem>,
    melee: bool,
    ranged: bool,
    adjust: impl Fn(&ItemDef, Carried) -> Carried,
) -> Carried {
    let mut total = Carried::default();
    let mut lineages = [Lineages::NONE; STACKING_STATS.len()];
    let lineage_ranged = ranged && !melee;
    let mut uniques = [None; UNIQUE_CARRIED_KINDS];
    for stack in items {
        let Some(def) = item_def(stack.id) else {
            continue;
        };
        let carried = match &def.attack_break {
            Some(passive) if !stack.passive => passive.broken,
            _ => def.carried_for_forms(melee, ranged, stack.level),
        };
        let carried = &adjust(def, carried);
        if carried.unique && !first_of_kind(&mut uniques, stack.id) {
            continue;
        }
        // A client passes the charges a view shows; a stream it cannot trust
        // must not panic it, and the server never exceeds the limit.
        let stack_charges = if def.stack_limit > 0 {
            i32::from(stack.charges.min(def.stack_limit))
        } else {
            1
        };
        sum_carried(&mut total, carried, stack_charges);
        for (stat, best) in STACKING_STATS.iter().zip(&mut lineages) {
            // Most stacks carry few of these stats: only a bonus that counts walks the build tree.
            let value = (stat.get)(carried);
            if value > 0 {
                best.add(stat.source(stack.id, lineage_ranged), value);
            }
        }
        // What an item is set to is worth points of that attribute alone.
        if let Some(mode) = stack.mode {
            total.attributes += points(mode, def.mode_bonus);
        }
    }
    for (stat, best) in STACKING_STATS.iter().zip(&lineages) {
        let value = best.values().fold(0, stat.stack);
        (stat.set)(&mut total, value);
    }
    total
}

/// The most kinds of unique items one inventory tells apart: more than a carrier's slots, its
/// neutral slot's two included. A list longer than any inventory (a stream that cannot be
/// trusted) counts every kind past these.
const UNIQUE_CARRIED_KINDS: usize = 16;

/// Whether `id` is the first of its kind `seen` meets, which then remembers it.
fn first_of_kind(seen: &mut [Option<ItemId>; UNIQUE_CARRIED_KINDS], id: ItemId) -> bool {
    if seen.contains(&Some(id)) {
        return false;
    }
    if let Some(free) = seen.iter_mut().find(|slot| slot.is_none()) {
        *free = Some(id);
    }
    true
}

fn sum_carried(total: &mut Carried, carried: &Carried, stack_charges: i32) {
    total.attributes += carried.attributes;
    total.move_speed = total.move_speed.max(carried.move_speed);
    total.lace_speed = total.lace_speed.max(carried.lace_speed);
    total.flat_move_speed += carried.flat_move_speed * stack_charges;
    total.base_damage_pct += carried.base_damage_pct;
    total.hp_pct += carried.hp_pct;
    total.damage += carried.damage * stack_charges;
    total.attack_speed += carried.attack_speed;
    total.attack_speed_pct += carried.attack_speed_pct;
    total.cast_time_reduction_pct += carried.cast_time_reduction_pct;
    total.armor += carried.armor;
    total.hp += carried.hp * stack_charges;
    total.mana += carried.mana;
    total.hp_regen += carried.hp_regen * Fixed::from_int(stack_charges);
    total.mana_regen += carried.mana_regen;
    total.base_attack_speed_pct += carried.base_attack_speed_pct;
    total.evasion = total.evasion.or(carried.evasion);
    total.mana_pct += carried.mana_pct;
    total.magic_resist_bp = resist_both(total.magic_resist_bp, carried.magic_resist_bp);
    total.max_hp_regen_bp += carried.max_hp_regen_bp;
    total.lifesteal_pct += carried.lifesteal_pct;
    total.attack_heal += carried.attack_heal;
    total.roll_count = total.roll_count.max(carried.roll_count);
    total.max_damage += carried.max_damage;
    total.kill_stack_cap = total.kill_stack_cap.max(carried.kill_stack_cap);
    total.bonus_gpm += carried.bonus_gpm;
    total.primary_stat += carried.primary_stat;
    total.primary_stat_universal += carried.primary_stat_universal;
    total.bonus_potency_pct += carried.bonus_potency_pct;
    total.debuff_amp_pct += carried.debuff_amp_pct;
    total.attack_magic_damage += carried.attack_magic_damage;
    total.incoming_damage_pct += carried.incoming_damage_pct;
    total.bat_reduce_pct += carried.bat_reduce_pct;
    total.intelligence_pct += carried.intelligence_pct;
    total.vision_reduce_pct += carried.vision_reduce_pct;
    total.knockback_resist_bp = resist_both(total.knockback_resist_bp, carried.knockback_resist_bp);
    total.all_knockback_resist_bp = resist_both(
        total.all_knockback_resist_bp,
        carried.all_knockback_resist_bp,
    );
    total.outgoing_damage_pct += carried.outgoing_damage_pct;
    total.aoe_pct += carried.aoe_pct;
    total.unobstructed |= carried.unobstructed;
    if let Some(block) = carried.damage_block {
        push_damage_block(&mut total.damage_blocks, block);
        total.damage_block = total.damage_blocks[0];
    }
}

/// A carried stat whose sources do not all stack: of the items of one source, the best counts, and
/// sources combine by `stack`. An item's source is its lineage ([`lineage`]: an item and what is
/// built of it hold one bonus, Dota's "multiple sources of ... do not stack" of the Yasha-, Sange-
/// and Kaya-based items), or the stacking group its lineage belongs to; for a stat counted by
/// [`By::Item`], the item itself.
pub(crate) struct StackingStat {
    pub(crate) get: fn(&Carried) -> i32,
    set: fn(&mut Carried, i32),
    /// Two values of different sources as one.
    pub(crate) stack: fn(i32, i32) -> i32,
    /// Items, by Dota key, whose lineages share one bonus of the stat although neither is built
    /// of the other, as Dota's notes group them. A key DotaOSS does not carry yet names nothing.
    groups: &'static [&'static [&'static str]],
    /// What one source of the stat is.
    by: By,
}

/// What one source of a carried stat is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum By {
    /// An item and what is built of it ([`lineage`]), or a stacking group of lineages.
    Lineage,
    /// Each kind of item on its own: several of one count once, and an item adds to what it is
    /// built of.
    Item,
    /// Every carried copy counts independently and combines via `stack`.
    Each,
}

/// Where one item's bonus of a stat counts: its lineage, a stacking group, or each copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Lineage(ItemId),
    Group(usize),
    Copy,
}

impl StackingStat {
    /// Where `item`'s bonus of this stat counts.
    pub(crate) fn source(&self, item: ItemId, ranged: bool) -> Source {
        let root = match self.by {
            By::Lineage => lineage(item, ranged, self.get),
            By::Item => item,
            By::Each => return Source::Copy,
        };
        let key = item_def(root).map(|def| def.key);
        match self
            .groups
            .iter()
            .position(|group| key.is_some_and(|key| group.contains(&key)))
        {
            Some(group) => Source::Group(group),
            None => Source::Lineage(root),
        }
    }
}

/// Summed across sources.
const fn add(first: i32, second: i32) -> i32 {
    first + second
}

/// Every carried stat whose sources do not all stack, and how its sources combine.
pub(crate) const STACKING_STATS: [StackingStat; 19] = [
    StackingStat {
        get: Carried::total_move_speed_bp,
        set: Carried::set_total_move_speed_bp,
        stack: add,
        groups: &[],
        by: By::Lineage,
    },
    StackingStat {
        get: |carried| carried.slow_resist_bp,
        set: |carried, value| carried.slow_resist_bp = value,
        stack: resist_both,
        groups: &[],
        by: By::Lineage,
    },
    StackingStat {
        get: |carried| carried.restoration_amp_bp,
        set: |carried, value| carried.restoration_amp_bp = value,
        stack: diminishing_both,
        groups: &[],
        by: By::Lineage,
    },
    StackingStat {
        get: |carried| carried.outgoing_heal_amp_bp,
        set: |carried, value| carried.outgoing_heal_amp_bp = value,
        stack: diminishing_both,
        groups: &[],
        by: By::Lineage,
    },
    StackingStat {
        get: |carried| carried.spell_amp_pct,
        set: |carried, value| carried.spell_amp_pct = value,
        stack: add,
        groups: &[],
        by: By::Lineage,
    },
    StackingStat {
        get: |carried| carried.mana_regen_amp_pct,
        set: |carried, value| carried.mana_regen_amp_pct = value,
        stack: add,
        groups: &[],
        by: By::Lineage,
    },
    StackingStat {
        get: |carried| carried.status_resist_bp,
        set: |carried, value| carried.status_resist_bp = value,
        stack: resist_both,
        groups: &[],
        by: By::Lineage,
    },
    StackingStat {
        get: |carried| carried.mana_cost_cut_bp,
        set: |carried, value| carried.mana_cost_cut_bp = value,
        stack: resist_both,
        groups: &[],
        by: By::Lineage,
    },
    StackingStat {
        get: |carried| carried.cast_speed_pct,
        set: |carried, value| carried.cast_speed_pct = value,
        stack: add,
        groups: &[],
        by: By::Lineage,
    },
    // Dota 7.41, Dagon: "Cast Range Bonus does not stack with Aether Lens or multiple Dagons"; a
    // source outside the group (a neutral enhancement, a talent) adds.
    StackingStat {
        get: |carried| carried.cast_range_bonus,
        set: |carried, value| carried.cast_range_bonus = value,
        stack: add,
        groups: &[&["item_aether_lens", "item_dagon"]],
        by: By::Lineage,
    },
    // Cooldown reductions of different sources multiply (Dota 7.31: "Cooldown Reduction stacking
    // is now multiplicative"); several Octarine Cores count once.
    StackingStat {
        get: |carried| carried.cooldown_cut_bp,
        set: |carried, value| carried.cooldown_cut_bp = value,
        stack: resist_both,
        groups: &[],
        by: By::Lineage,
    },
    // Dragon Lance and what is built of it (Hurricane Pike, Hydra's Breath) count once.
    StackingStat {
        get: |carried| carried.ranged_range,
        set: |carried, value| carried.ranged_range = value,
        stack: add,
        groups: &[],
        by: By::Lineage,
    },
    // "Area of Effect bonuses from multiple Chasm Stones or its upgrades do not stack".
    StackingStat {
        get: |carried| carried.aoe_bonus,
        set: |carried, value| carried.aoe_bonus = value,
        stack: add,
        groups: &[],
        by: By::Lineage,
    },
    // "Multiple instances of Behemoth's Blood don't stack" (7.40).
    StackingStat {
        get: |carried| carried.missing_hp_regen_bp,
        set: |carried, value| carried.missing_hp_regen_bp = value,
        stack: add,
        groups: &[],
        by: By::Lineage,
    },
    // Quelling Blade and its upgrades share one Quell bonus.
    StackingStat {
        get: |carried| carried.damage_to_creeps,
        set: |carried, value| carried.damage_to_creeps = value,
        stack: add,
        groups: &[],
        by: By::Lineage,
    },
    // Dota 7.42a: duplicate spell lifesteal items (Voodoo Mask, Bloodstone, Veil of Discord)
    // stack additively per carried copy.
    StackingStat {
        get: |carried| carried.spell_lifesteal_pct,
        set: |carried, value| carried.spell_lifesteal_pct = value,
        stack: add,
        groups: &[],
        by: By::Each,
    },
    StackingStat {
        get: |carried| carried.melee_range,
        set: |carried, value| carried.melee_range = value,
        stack: add,
        groups: &[],
        by: By::Lineage,
    },
    // Witch Blade and Parasma share one attack projectile speed bonus.
    StackingStat {
        get: |carried| carried.projectile_speed_bonus,
        set: |carried, value| carried.projectile_speed_bonus = value,
        stack: add,
        groups: &[],
        by: By::Lineage,
    },
    // Multiple copies of the same night-vision item (e.g. Moon Shard) do not stack.
    StackingStat {
        get: |carried| carried.night_vision,
        set: |carried, value| carried.night_vision = value,
        stack: add,
        groups: &[],
        by: By::Item,
    },
];

/// Most parts down a build tree [`lineage`] walks; Dota's deepest build is far shallower.
const MAX_BUILD_DEPTH: usize = 8;

/// The item whose bonus of a stat `item`'s bonus of it is: the first of its parts, down the build
/// tree, that carries the stat (`stat` above zero), or `item` itself. Two items of one lineage
/// hold the same bonus, which Dota counts once (Sange and Yasha's movement speed is its Yasha's).
pub fn lineage(item: ItemId, ranged: bool, stat: fn(&Carried) -> i32) -> ItemId {
    let mut root = item;
    for _ in 0..MAX_BUILD_DEPTH {
        let part = item_def(root).and_then(|def| {
            def.components
                .iter()
                .copied()
                .find(|part| item_def(*part).is_some_and(|part| stat(part.carried_by(ranged)) > 0))
        });
        match part {
            Some(part) => root = part,
            None => return root,
        }
    }
    panic!("{item:?}: a build deeper than {MAX_BUILD_DEPTH} parts");
}

/// The best value of one stat each source carried holds, for an inventory plus neutral artifact
/// and enchantment; past that, no more are counted.
const MAX_CARRIED_SOURCES: usize = dotaoss_proto::INVENTORY_SLOTS + 2;

#[derive(Clone, Copy)]
struct Lineages {
    best: [Option<(Source, i32)>; MAX_CARRIED_SOURCES],
}

impl Lineages {
    const NONE: Lineages = Lineages {
        best: [None; MAX_CARRIED_SOURCES],
    };

    fn add(&mut self, root: Source, value: i32) {
        if value <= 0 {
            return;
        }
        if let Some((_, best)) = self.best.iter_mut().flatten().find(|(of, _)| *of == root) {
            if root == Source::Copy {
                *best += value;
            } else {
                *best = (*best).max(value);
            }
        } else if let Some(free) = self.best.iter_mut().find(|entry| entry.is_none()) {
            *free = Some((root, value));
        }
    }

    fn values(&self) -> impl Iterator<Item = i32> + '_ {
        self.best.iter().flatten().map(|(_, value)| *value)
    }
}

/// Maximum-pool recovery over time, used by expired reincarnation items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recovery {
    pub ticks: u32,
    pub health_pct: i32,
    pub mana_pct: i32,
}

impl UseSpec {
    pub const fn breaks_leash(self) -> bool {
        match self {
            Self::ForcePush(
                ForceKind::Force { breaks_leash, .. } | ForceKind::Pike { breaks_leash, .. },
            ) => breaks_leash,
            Self::NeutralActive(NeutralActive::Push) => true,
            _ => false,
        }
    }

    /// Whether this use's cast range is fixed (not lengthened by cast range bonuses such as Aether Lens).
    /// Observer/Sentry Wards and Ward Dispenser have fixed placement range; Roshan's Banner takes
    /// cast range bonuses.
    pub const fn ignores_cast_range_bonus(self) -> bool {
        match self {
            Self::Dispense => true,
            Self::Ward {
                units: [first, ..], ..
            } => matches!(
                first.kind(),
                dotaoss_proto::UnitKind::Ward | dotaoss_proto::UnitKind::WardSentry
            ),
            _ => false,
        }
    }

    /// Map exclusions are independent of range, terrain and current inventory.
    pub fn placement_allowed(self, map: &crate::MapDef, at: dotaoss_proto::Vec2) -> bool {
        match self {
            Self::Ward { .. } | Self::Dispense => crate::ward_placement_allowed(map, at),
            Self::PlantTree { .. } => !map.boss_zones.iter().any(|zone| zone.contains(at)),
            _ => true,
        }
    }
}

#[cfg(test)]
mod projectile_item_tests {
    use super::{item_by_key, item_casts_tracking_projectile, item_has_projectile};

    #[test]
    fn projectile_item_classification_covers_tracking_and_thrown_items() {
        for key in [
            "item_harpoon",
            "item_rod_of_atos",
            "item_gungir",
            "item_ethereal_blade",
            "item_nullifier",
            "item_crippling_crossbow",
            "item_brick",
        ] {
            let id = item_by_key(key).expect(key);
            assert!(item_casts_tracking_projectile(id), "{key} should track");
            assert!(item_has_projectile(id), "{key} should have projectile");
        }
        for key in ["item_blood_grenade", "item_bloodslinger", "item_rattlecage"] {
            let id = item_by_key(key).expect(key);
            assert!(
                !item_casts_tracking_projectile(id),
                "{key} is not a cast tracking projectile"
            );
            assert!(item_has_projectile(id), "{key} should have projectile");
        }
        for key in [
            "item_bottle",
            "item_blink",
            "item_witch_blade",
            "item_devastator",
        ] {
            let id = item_by_key(key).expect(key);
            assert!(!item_casts_tracking_projectile(id), "{key}");
            assert!(!item_has_projectile(id), "{key}");
        }
    }

    #[test]
    fn affects_targets_summoned_wards_for_corruption_but_skips_observers_sentries_and_allies() {
        use super::Affects;
        use dotaoss_proto::UnitKind;

        let both = Affects::EnemyUnitsAndBuildings;
        assert!(both.takes(true, Some(UnitKind::Hero)));
        assert!(both.takes(true, Some(UnitKind::Tower)));
        assert!(both.takes(true, Some(UnitKind::WardCombat)));
        assert!(!both.takes(true, Some(UnitKind::Ward)));
        assert!(!both.takes(true, Some(UnitKind::WardSentry)));
        assert!(!both.takes(true, Some(UnitKind::Banner)));
        assert!(!both.takes(true, Some(UnitKind::Courier)));
        assert!(!both.takes(false, Some(UnitKind::CreepMelee)));
        assert!(!both.takes(false, Some(UnitKind::WardCombat)));

        let units = Affects::EnemyUnits;
        assert!(units.takes(true, Some(UnitKind::Hero)));
        assert!(units.takes(true, Some(UnitKind::Roshan)));
        assert!(!units.takes(true, Some(UnitKind::Tower)));
        assert!(!units.takes(true, Some(UnitKind::Ward)));
        assert!(!units.takes(true, Some(UnitKind::WardSentry)));
        assert!(!units.takes(true, Some(UnitKind::WardCombat)));
        assert!(!units.takes(true, Some(UnitKind::Courier)));
    }
}
