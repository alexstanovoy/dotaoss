//! What each kind of unit is worth before anything is done to it.
//!
//! Every entity that fights points at one of these. The numbers here are the
//! plain form of its type; level, upgrades, items and whatever is on it are
//! added by the server as it works out what a unit fights by.

use dotaoss_proto::{AbilityId, Attribute, Attributes, CreepTier, Fixed, Team, UnitKind};

use crate::{
    Aura, AuraModifier, Dec, GoldRange, HitCount, ModifierKind, Reach, Whom, percent_to_bp, rules,
};

/// The attributes one step gives, in the thousandths Dota's scripts write them in. A [`Fixed`]
/// holds no tenth exactly, so steps are counted here and only their total becomes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttributeGain {
    pub strength: Dec,
    pub agility: Dec,
    pub intelligence: Dec,
}

impl AttributeGain {
    pub const NONE: Self = Self {
        strength: Dec::ZERO,
        agility: Dec::ZERO,
        intelligence: Dec::ZERO,
    };

    /// What `steps` steps give in all: the exact total, cut to a [`Fixed`] once.
    #[must_use]
    pub const fn over(self, steps: i32) -> Attributes {
        const fn total(gain: Dec, steps: i32) -> Fixed {
            Fixed::from_ratio(gain.0.saturating_mul(steps), 1000)
        }
        Attributes {
            strength: total(self.strength, steps),
            agility: total(self.agility, steps),
            intelligence: total(self.intelligence, steps),
        }
    }
}

impl Default for AttributeGain {
    fn default() -> Self {
        Self::NONE
    }
}

/// What an entity gains for each step of whatever raises it: a level past the
/// first, or an upgrade interval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Growth {
    /// Attributes added.
    pub attributes: AttributeGain,
    /// Health added.
    pub hp: i32,
    /// Mana added.
    pub mana: i32,
    /// Attack damage added.
    pub damage: i32,
    /// Half points of armor added, so an odd number is half a point a step.
    pub armor_halves: i32,
    /// Attack speed added.
    pub attack_speed: i32,
    /// Half points of gold added to both ends of the bounty, so an odd
    /// number is half a gold a step; a part gold left over is not paid.
    pub gold_halves: i32,
    /// Whether the gold goes to one end of the bounty a step, the greatest end first and then the
    /// least in turn, rather than to both (Dota 7.42: "now gold bounty upgrade alternates between
    /// +1 min gold bounty and +1 max bounty"): then `gold_halves` is two of the gold each step adds
    /// to its end.
    pub gold_alternates: bool,
    /// Experience added to the bounty.
    pub xp: i32,
    /// World units a second added to its pace.
    pub move_speed: i32,
    /// Gold added to the bounty its fall pays every enemy seat.
    pub team_gold: i32,
}

/// Where a building's backdoor protection looks for enemy lane creeps:
/// Dota's `backdoor_protection` and `backdoor_protection_in_base`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackdoorWatch {
    /// Round itself, out to `radius` world units: a tier two tower's own.
    Own { radius: i32 },
    /// Round itself, out to `radius` world units, for its whole base: the
    /// Ancient's, which every [`InBase`](Self::InBase) building of its side
    /// holds by.
    Base { radius: i32 },
    /// Through its side's [`Base`](Self::Base) watch.
    InBase,
}

/// Which unit of Dota's a definition stands for, by the keys of the wire's unit registry
/// (`registry/ids.txt`): what its model, animations and sounds are named after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    /// No unit of Dota's: a definition a test makes up.
    None,
    /// One unit, whichever side it fights for.
    Unit(&'static str),
    /// A unit of each side, Radiant's first (`npc_dota_goodguys_*`, then `npc_dota_badguys_*`).
    Sided(&'static str, &'static str),
    /// A lane tower, which its place on the map names ([`tower_key`](crate::tower_key)).
    Tower,
    /// A barracks, which its place on the map names ([`barracks_key`](crate::barracks_key)).
    Barracks,
}

/// The plain form of one kind of unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitDef {
    /// What kind of thing it is.
    pub kind: UnitKind,
    /// Which unit of Dota's it is.
    pub template: Template,
    /// The NPC level at creation, before player experience.
    pub base_level: u8,
    /// How strong it is, for a lane creep. Absent for any other unit.
    pub tier: Option<CreepTier>,
    /// Attributes it spawns with. All zero for whatever has none.
    pub attributes: Attributes,
    /// Which attribute pays its attack damage. Absent for whatever has none.
    pub primary: Option<Attribute>,
    /// Health it spawns with, before strength.
    pub max_hp: i32,
    /// Mana it spawns with, before intelligence. Zero for whatever casts
    /// nothing.
    pub max_mana: i32,
    /// Health mended each tick.
    pub hp_regen: Fixed,
    /// Mana mended each tick.
    pub mana_regen: Fixed,
    /// The least damage one attack deals, before the primary attribute.
    /// Zero for whatever does not attack.
    pub damage: i32,
    /// How much more one attack may deal: each swing adds a whole number
    /// drawn evenly from `0..=damage_spread`. Zero for a fixed amount.
    pub damage_spread: i32,
    /// How far it reaches, edge to edge, in world units.
    pub attack_range: i32,
    /// How far it looks for something to attack, in world units.
    pub acquisition: i32,
    /// Milliseconds between the starts of two attacks at
    /// [`rules::BASE_ATTACK_SPEED`].
    pub attack_time: u32,
    /// The attack speed it has before anything raises it.
    pub attack_speed: i32,
    /// Milliseconds from the start of an attack to the hit.
    pub attack_point: u32,
    /// Milliseconds after the hit before it may move again.
    pub attack_backswing: u32,
    /// Speed of the missile it throws, in world units per second. Absent for a
    /// melee attack.
    pub projectile_speed: Option<i32>,
    /// Armor, reducing physical damage, before agility.
    pub armor: i32,
    /// Minimum effective armor floor enforced on derived stats and physical mitigation.
    pub min_armor: Option<i32>,
    /// Magic resistance, percent.
    pub magic_resist_pct: i32,
    /// World units per second on the ground. Zero for whatever cannot walk.
    pub move_speed: i32,
    /// Brads per tick it turns.
    pub turn_rate: u16,
    /// Native class override when a semantic kind contains several facing policies (wards).
    pub facing_class: Option<crate::UnitFacingClass>,
    /// How far it sees by day, in world units.
    pub day_vision: i32,
    /// How far it sees by night, in world units.
    pub night_vision: i32,
    /// How far it reveals what hides, in world units. Zero for whatever gives
    /// no true sight.
    pub true_sight: i32,
    /// Whether the other side sees it only through true sight.
    pub hides: bool,
    /// Ordinary vision is suppressed inside a boss pit.
    pub pit_blind: bool,
    /// Whether neutrals with a ward-clearing policy seek this unit.
    pub neutral_ward_target: bool,
    /// Whether it flies: closed ground is nothing to it.
    pub flies: bool,
    /// Passes terrain and pathing obstacles while its vision remains grounded.
    pub pathing_flight: bool,
    /// Trees are passable; terrain, structures and ground vision still apply.
    pub tree_walking: bool,
    /// Other units cannot carry this body with forced movement.
    pub forced_move_immune: bool,
    /// Whether it only carries for another: what is in its bag is worth
    /// nothing to it.
    pub porter: bool,
    /// Whether its pace knows no upper limit, as Dota's courier's does: no
    /// haste of it stops at [`rules::MAX_MOVE_SPEED`].
    pub unbounded_pace: bool,
    /// Collision size: how near another body's centre may come, less that
    /// body's own, in world units. Zero for what has no body.
    pub collision: i32,
    /// Bound radius: where its edge is for attack range, cast range and
    /// areas, in world units.
    pub bound: i32,
    /// Whether damage passes it by.
    pub invulnerable: bool,
    /// Whether the fountain's Rejuvenation Aura shelters it while it wears the
    /// aura's buff, as it does Dota's couriers: invulnerable, and moving at
    /// [`rules::COURIER_FOUNTAIN_SPEED`].
    pub fountain_shelters: bool,
    /// Whether it is spell immune: an enemy's spell passes it by unless the
    /// spell [`pierces`](crate::AbilityDef::pierces) it.
    pub spell_immune: bool,
    /// Its health counted in hits, `max_hp` of them in all: Dota's hits to
    /// kill. Absent for health that damage takes.
    pub hit_count: Option<HitCount>,
    /// Whether it counts as ancient.
    pub ancient: bool,
    /// Whether it is a Dota creep-hero (`ConsideredHero = 1`: Brewlings, Familiars, Warlock
    /// Golems, Astral Spirit, Spirit Bear).
    pub creep_hero: bool,
    /// Whether creep conversion spells and items (`Holy Persuasion`, `Helm of the Dominator`)
    /// may dominate this unit (`CanBeDominated`, defaulting to `true`).
    pub can_be_dominated: bool,
    /// Whether this unit is flagged as a summoned unit (`IsSummoned = 1`), taking summon bonus
    /// damage from effects like Storm Brewling's Dispel Magic.
    pub is_summoned: bool,
    /// Whether this unit accepts player orders rather than being purely AI- or script-driven.
    pub takes_orders: bool,
    /// Whether standing inside a neutral camp's trigger volume blocks the camp from spawning.
    pub blocks_camp: bool,
    /// Attacks only land when launched from one of the map's boss zones.
    pub pit_attacked: bool,
    /// Gold killing it pays.
    pub bounty_gold: GoldRange,
    /// Gold its fall pays every seat of the side that brought it down, half
    /// to every seat of both sides on a deny. Zero for whatever pays none.
    pub bounty_team: i32,
    /// Experience killing it pays.
    pub bounty_xp: i32,
    /// What each level past the first adds.
    pub per_level: Growth,
    /// What each upgrade interval adds.
    pub per_upgrade: Growth,
    /// The auras it carries of its own, beside those of its abilities.
    pub auras: &'static [Aura],
    /// Whether this body permanently hides its overhead health bar (`StatusFlags::NO_HEALTH_BAR`).
    pub no_health_bar: bool,
    /// Its backdoor protection. Absent for whatever has none.
    pub backdoor: Option<BackdoorWatch>,
    /// What its own passives have it wear from the start and for good, as
    /// Dota's intrinsic modifiers: the fountain's
    /// [`ModifierKind::FountainPassive`].
    pub innate: &'static [ModifierKind],
    /// Passive abilities carried in this unit's ability book at spawn (e.g. lane creep passives).
    pub abilities: &'static [dotaoss_proto::AbilityId],
}

/// The gold a unit's fall pays after `steps` upgrade intervals: its `base` raised by what its
/// `growth` adds each step. The one place that says how an upgrade adds gold: to both ends of the
/// range, or (a neutral, Dota 7.42: "Now gold bounty upgrade alternates between +1 min gold bounty
/// and +1 max bounty") to the greatest end and the least in turn, the greatest first: at upgrade
/// level `L` the least end holds `L / 2` times the gold of a step and the greatest `(L + 1) / 2`
/// times, so level one raises the greatest end by 1, level two both, level three the greatest by
/// 2 and the least by 1.
pub const fn upgraded_bounty_gold(base: GoldRange, growth: &Growth, steps: i32) -> GoldRange {
    let gold = growth.gold_halves / 2;
    if growth.gold_alternates {
        GoldRange::new(
            base.min + gold * (steps / 2),
            base.max + gold * ((steps + 1) / 2),
        )
    } else {
        base.raised(growth.gold_halves * steps / 2)
    }
}

macro_rules! unit_setters {
    ($($method:ident: $field:ident: $ty:ty),* $(,)?) => {
        $(
            #[must_use]
            pub const fn $method(mut self, $field: $ty) -> Self {
                self.$field = $field;
                self
            }
        )*
    };
}

impl UnitDef {
    /// The gold range and experience awarded for killing this creep after
    /// `upgrades` intervals ([`upgraded_bounty_gold`]).
    #[must_use]
    pub fn upgraded_bounty(&self, upgrades: u32) -> (GoldRange, i32) {
        let steps = i32::try_from(upgrades).expect("upgrade count fits an i32");
        let gold = upgraded_bounty_gold(self.bounty_gold, &self.per_upgrade, steps);
        let experience = self.bounty_xp + self.per_upgrade.xp * steps;
        (gold, experience)
    }

    unit_setters! {
        with_innate: innate: &'static [ModifierKind],
        with_abilities: abilities: &'static [dotaoss_proto::AbilityId],
        with_collision: collision: i32,
        with_bound: bound: i32,
        with_auras: auras: &'static [Aura],
        with_base_level: base_level: u8,
        with_tier: tier: Option<CreepTier>,
        with_max_hp: max_hp: i32,
        with_max_mana: max_mana: i32,
        with_attack_range: attack_range: i32,
        with_acquisition: acquisition: i32,
        with_attack_time: attack_time: u32,
        with_attack_speed: attack_speed: i32,
        with_attack_point: attack_point: u32,
        with_attack_backswing: attack_backswing: u32,
        with_projectile_speed: projectile_speed: Option<i32>,
        with_armor: armor: i32,
        with_min_armor: min_armor: Option<i32>,
        with_magic_resist_pct: magic_resist_pct: i32,
        with_move_speed: move_speed: i32,
        with_turn_rate: turn_rate: u16,
        with_facing_class: facing_class: Option<crate::UnitFacingClass>,
        with_true_sight: true_sight: i32,
        with_hides: hides: bool,
        with_pit_blind: pit_blind: bool,
        with_neutral_ward_target: neutral_ward_target: bool,
        with_flies: flies: bool,
        with_tree_walking: tree_walking: bool,
        with_forced_move_immune: forced_move_immune: bool,
        with_porter: porter: bool,
        with_unbounded_pace: unbounded_pace: bool,
        with_invulnerable: invulnerable: bool,
        with_fountain_shelters: fountain_shelters: bool,
        with_spell_immune: spell_immune: bool,
        with_hit_count: hit_count: Option<HitCount>,
        with_ancient: ancient: bool,
        with_creep_hero: creep_hero: bool,
        with_can_be_dominated: can_be_dominated: bool,
        with_is_summoned: is_summoned: bool,
        with_takes_orders: takes_orders: bool,
        with_blocks_camp: blocks_camp: bool,
        with_pit_attacked: pit_attacked: bool,
        with_bounty_gold: bounty_gold: GoldRange,
        with_bounty_team: bounty_team: i32,
        with_bounty_xp: bounty_xp: i32,
        with_per_level: per_level: Growth,
        with_per_upgrade: per_upgrade: Growth,
        with_backdoor: backdoor: Option<BackdoorWatch>,
    }

    #[must_use]
    pub const fn with_template(mut self, template: Template) -> Self {
        self.template = template;
        self.no_health_bar = self.no_health_bar
            || crate::effect::no_health_bar::template_def_hides_health_bar(template);
        self
    }

    #[must_use]
    pub const fn with_kind(mut self, kind: UnitKind) -> Self {
        self.kind = kind;
        self.no_health_bar =
            self.no_health_bar || crate::effect::no_health_bar::kind_hides_health_bar(kind);
        self
    }

    #[must_use]
    pub const fn with_hp_regen(mut self, rate: crate::PerSecond) -> Self {
        self.hp_regen = rate.per_tick().fixed();
        self
    }

    #[must_use]
    pub const fn with_hp_regen_per_tick(mut self, rate: crate::PerTick) -> Self {
        self.hp_regen = rate.fixed();
        self
    }

    #[must_use]
    pub const fn with_mana_regen(mut self, rate: crate::PerSecond) -> Self {
        self.mana_regen = rate.per_tick().fixed();
        self
    }

    #[must_use]
    pub const fn with_attributes(
        mut self,
        attributes: Attributes,
        primary: Option<Attribute>,
    ) -> Self {
        self.attributes = attributes;
        self.primary = primary;
        self
    }

    #[must_use]
    pub const fn with_damage(mut self, damage: i32, damage_spread: i32) -> Self {
        self.damage = damage;
        self.damage_spread = damage_spread;
        self
    }

    #[must_use]
    pub const fn with_no_attack(mut self) -> Self {
        self.damage = 0;
        self.damage_spread = 0;
        self.attack_range = 0;
        self.acquisition = 0;
        self.attack_time = 0;
        self.attack_point = 0;
        self.attack_backswing = 0;
        self.projectile_speed = None;
        self
    }

    #[must_use]
    pub const fn with_vision(mut self, day_vision: i32, night_vision: i32) -> Self {
        self.day_vision = day_vision;
        self.night_vision = night_vision;
        self
    }

    #[must_use]
    pub const fn with_hull(mut self, collision: i32, bound: i32) -> Self {
        self.collision = collision;
        self.bound = bound;
        self
    }

    /// Whether this unit definition is a Dota creep-hero (`ConsideredHero = 1`,
    /// `DOTA_NPC_UNIT_RELATIONSHIP_TYPE_HERO` non-hero body: Spirit Bear, Brewlings,
    /// Visage Familiars, Warlock Golems, Astral Spirit).
    #[must_use]
    pub const fn is_creep_hero(&self) -> bool {
        self.creep_hero
    }
}

/// No gain at all.
pub(crate) const NO_GROWTH: Growth = Growth {
    attributes: AttributeGain::NONE,
    hp: 0,
    mana: 0,
    damage: 0,
    armor_halves: 0,
    attack_speed: 0,
    gold_halves: 0,
    gold_alternates: false,
    xp: 0,
    move_speed: 0,
    team_gold: 0,
};

/// Nothing at all, so a definition names only the fields that differ.
pub(crate) const BARE_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    template: crate::Template::None,
    base_level: 1,
    tier: None,
    attributes: Attributes::ZERO,
    primary: None,
    max_hp: 0,
    max_mana: 0,
    hp_regen: Fixed::ZERO,
    mana_regen: Fixed::ZERO,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    attack_time: 0,
    attack_speed: rules::BASE_ATTACK_SPEED,
    attack_point: 0,
    attack_backswing: 0,
    projectile_speed: None,
    armor: 0,
    min_armor: None,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: 0,
    facing_class: None,
    day_vision: 0,
    night_vision: 0,
    true_sight: 0,
    hides: false,
    pit_blind: false,
    neutral_ward_target: false,
    flies: false,
    pathing_flight: false,
    tree_walking: false,
    forced_move_immune: false,
    porter: false,
    unbounded_pace: false,
    collision: 0,
    bound: 0,
    invulnerable: false,
    fountain_shelters: false,
    spell_immune: false,
    hit_count: None,
    ancient: false,
    creep_hero: false,
    can_be_dominated: true,
    is_summoned: false,
    takes_orders: true,
    blocks_camp: true,
    pit_attacked: false,
    bounty_gold: GoldRange::ZERO,
    bounty_team: 0,
    bounty_xp: 0,
    per_level: NO_GROWTH,
    per_upgrade: NO_GROWTH,
    auras: &[],
    no_health_bar: false,
    backdoor: None,
    innate: &[],
    abilities: &[],
};

// The lane creeps' numbers are the game's `scripts/npc/npc_units.txt`
// (client 6874, 2026-07-31) and the creep abilities of its
// `npc_abilities.txt`, checked against Liquipedia's *Lane Creeps* (oldid
// 2401399, read 2026-10-10) and *Flagbearer Creep* (oldid 2364908) and dated
// by Valve's patch notes 7.39 to 7.41; hull radii from the Valve Developer
// Community's *BoundsHullName Size Reference*.

/// A melee lane creep.
pub const MELEE_CREEP: UnitDef = BARE_UNIT
    .with_template(crate::Template::Sided(
        "npc_dota_creep_goodguys_melee",
        "npc_dota_creep_badguys_melee",
    ))
    .with_kind(UnitKind::CreepMelee)
    .with_abilities(&[dotaoss_proto::AbilityId::CREEP_IRRESOLUTE])
    .with_base_level(crate::creep_data::GOODGUYS_MELEE.first("Level").int() as u8)
    .with_tier(Some(CreepTier::Normal))
    .with_max_hp(rules::MELEE_CREEP_HP)
    .with_damage(
        rules::MELEE_CREEP_ATTACK_DAMAGE,
        rules::MELEE_CREEP_DAMAGE_SPREAD,
    )
    .with_attack_range(rules::MELEE_CREEP_ATTACK_RANGE)
    .with_acquisition(rules::MELEE_CREEP_ACQUISITION)
    .with_attack_time(rules::CREEP_ATTACK_TIME)
    .with_attack_point(rules::MELEE_CREEP_ATTACK_POINT)
    .with_attack_backswing(rules::MELEE_CREEP_ATTACK_BACKSWING)
    .with_armor(rules::MELEE_CREEP_ARMOR)
    .with_move_speed(rules::CREEP_MOVE_SPEED)
    .with_turn_rate(rules::TURN_RATE_BRADS)
    .with_vision(rules::CREEP_VISION, rules::CREEP_VISION)
    .with_hull(rules::MELEE_CREEP_COLLISION, rules::MELEE_CREEP_BOUND)
    .with_bounty_gold(rules::MELEE_CREEP_BOUNTY)
    .with_bounty_xp(rules::MELEE_CREEP_XP)
    .with_hp_regen(rules::MELEE_CREEP_HP_REGEN)
    .with_per_upgrade(Growth {
        hp: rules::MELEE_UPGRADE_HP,
        damage: rules::MELEE_UPGRADE_DAMAGE,
        gold_halves: 2 * rules::MELEE_UPGRADE_GOLD,
        ..NO_GROWTH
    });

/// What a flagbearer mends in the creeps marching with it, and the magic
/// resistance it grows into with the upgrade intervals it spawned after:
/// Dota's `flagbearer_creep_aura_effect`, a passive a Break silences.
const FLAGBEARER_AURAS: [Aura; 1] = [Aura {
    growth_clock: Some(crate::GrowthClock {
        first_after_horn: rules::WAVE_UPGRADE_PERIOD * rules::WAVE_PERIOD_TICKS,
        period: rules::WAVE_UPGRADE_PERIOD * rules::WAVE_PERIOD_TICKS,
        cap: rules::FLAGBEARER_AURA_MAGIC_RESIST_CAP,
    }),
    whom: Whom::Allies,
    reaches: Reach::Units,
    radius: rules::FLAGBEARER_AURA_RADIUS,
    linger: rules::AURA_LINGER_TICKS,
    breakable: true,
    invulnerable: false,
    water: false,
    modifier: AuraModifier::Kind(ModifierKind::Inspired {
        hp_per_second: rules::FLAGBEARER_AURA_REGEN,
        magic_resist_pct: 0,
    }),
}];

/// A melee lane creep carrying the flag. Upgrades as a melee creep does.
pub const FLAGBEARER_CREEP: UnitDef = MELEE_CREEP
    .with_template(crate::Template::Sided(
        "npc_dota_creep_goodguys_flagbearer",
        "npc_dota_creep_badguys_flagbearer",
    ))
    .with_kind(UnitKind::CreepFlagbearer)
    .with_magic_resist_pct(rules::FLAGBEARER_MAGIC_RESIST_PCT)
    .with_bounty_xp(rules::FLAGBEARER_XP)
    .with_auras(&FLAGBEARER_AURAS)
    .with_abilities(&[
        dotaoss_proto::AbilityId::CREEP_IRRESOLUTE,
        dotaoss_proto::AbilityId::FLAGBEARER_CREEP_AURA_EFFECT,
    ]);

/// A super flagbearer creep: what spawns once the enemy melee barracks of
/// the lane has fallen.
pub const SUPER_FLAGBEARER_CREEP: UnitDef = SUPER_MELEE_CREEP
    .with_template(crate::Template::Sided(
        "npc_dota_creep_goodguys_flagbearer_upgraded",
        "npc_dota_creep_badguys_flagbearer_upgraded",
    ))
    .with_kind(UnitKind::CreepFlagbearer)
    .with_magic_resist_pct(rules::FLAGBEARER_MAGIC_RESIST_PCT)
    .with_bounty_xp(rules::SUPER_FLAGBEARER_XP)
    .with_auras(&FLAGBEARER_AURAS)
    .with_abilities(&[
        dotaoss_proto::AbilityId::CREEP_IRRESOLUTE,
        dotaoss_proto::AbilityId::FLAGBEARER_CREEP_AURA_EFFECT,
    ]);

/// A mega flagbearer creep, once every enemy barracks has fallen.
pub const MEGA_FLAGBEARER_CREEP: UnitDef = MEGA_MELEE_CREEP
    .with_template(crate::Template::Sided(
        "npc_dota_creep_goodguys_flagbearer_upgraded_mega",
        "npc_dota_creep_badguys_flagbearer_upgraded_mega",
    ))
    .with_kind(UnitKind::CreepFlagbearer)
    .with_magic_resist_pct(rules::FLAGBEARER_MAGIC_RESIST_PCT)
    .with_bounty_xp(rules::SUPER_FLAGBEARER_XP)
    .with_auras(&FLAGBEARER_AURAS)
    .with_abilities(&[
        dotaoss_proto::AbilityId::CREEP_IRRESOLUTE,
        dotaoss_proto::AbilityId::FLAGBEARER_CREEP_AURA_EFFECT,
    ]);

/// A ranged lane creep.
pub const RANGED_CREEP: UnitDef = MELEE_CREEP
    .with_template(crate::Template::Sided(
        "npc_dota_creep_goodguys_ranged",
        "npc_dota_creep_badguys_ranged",
    ))
    .with_kind(UnitKind::CreepRanged)
    .with_abilities(&[crate::NeutralAbility::Piercing.id()])
    .with_base_level(crate::creep_data::GOODGUYS_RANGED.first("Level").int() as u8)
    .with_max_mana(crate::creep_data::GOODGUYS_RANGED.first("StatusMana").int())
    .with_mana_regen(
        crate::creep_data::GOODGUYS_RANGED
            .first("StatusManaRegen")
            .per_second(),
    )
    .with_max_hp(rules::RANGED_CREEP_HP)
    .with_damage(
        rules::RANGED_CREEP_ATTACK_DAMAGE,
        rules::RANGED_CREEP_DAMAGE_SPREAD,
    )
    .with_attack_range(rules::RANGED_CREEP_ATTACK_RANGE)
    .with_acquisition(rules::RANGED_CREEP_ACQUISITION)
    .with_attack_point(rules::RANGED_CREEP_ATTACK_POINT)
    .with_armor(rules::RANGED_CREEP_ARMOR)
    .with_attack_backswing(rules::RANGED_CREEP_ATTACK_BACKSWING)
    .with_projectile_speed(Some(rules::RANGED_CREEP_PROJECTILE_SPEED))
    .with_hull(rules::RANGED_CREEP_COLLISION, rules::RANGED_CREEP_BOUND)
    .with_bounty_gold(rules::RANGED_CREEP_BOUNTY)
    .with_bounty_xp(rules::RANGED_CREEP_XP)
    .with_hp_regen(rules::RANGED_CREEP_HP_REGEN)
    .with_per_upgrade(Growth {
        hp: rules::RANGED_UPGRADE_HP,
        damage: rules::RANGED_UPGRADE_DAMAGE,
        gold_halves: 2 * rules::RANGED_UPGRADE_GOLD,
        xp: rules::RANGED_UPGRADE_XP,
        ..NO_GROWTH
    });

/// A super melee creep: what spawns once the enemy melee barracks of the
/// lane has fallen.
pub const SUPER_MELEE_CREEP: UnitDef = MELEE_CREEP
    .with_template(crate::Template::Sided(
        "npc_dota_creep_goodguys_melee_upgraded",
        "npc_dota_creep_badguys_melee_upgraded",
    ))
    .with_tier(Some(CreepTier::Super))
    .with_base_level(
        crate::creep_data::GOODGUYS_MELEE_UPGRADED
            .first("Level")
            .int() as u8,
    )
    .with_max_hp(rules::SUPER_MELEE_HP)
    .with_damage(
        rules::SUPER_MELEE_ATTACK_DAMAGE,
        rules::SUPER_MELEE_DAMAGE_SPREAD,
    )
    .with_armor(rules::SUPER_MELEE_ARMOR)
    .with_bounty_gold(rules::SUPER_MELEE_BOUNTY)
    .with_bounty_xp(rules::SUPER_MELEE_XP)
    .with_per_upgrade(Growth {
        hp: rules::SUPER_MELEE_UPGRADE_HP,
        damage: rules::SUPER_MELEE_UPGRADE_DAMAGE,
        gold_halves: rules::SUPER_MELEE_UPGRADE_GOLD_HALVES,
        ..NO_GROWTH
    });

/// A mega melee creep, once every enemy barracks has fallen: a fully
/// upgraded super one whose bounty alone still grows.
pub const MEGA_MELEE_CREEP: UnitDef = SUPER_MELEE_CREEP
    .with_template(crate::Template::Sided(
        "npc_dota_creep_goodguys_melee_upgraded_mega",
        "npc_dota_creep_badguys_melee_upgraded_mega",
    ))
    .with_tier(Some(CreepTier::Mega))
    .with_max_hp(rules::MEGA_MELEE_HP)
    .with_damage(
        rules::MEGA_MELEE_ATTACK_DAMAGE,
        rules::SUPER_MELEE_DAMAGE_SPREAD,
    )
    .with_per_upgrade(Growth {
        gold_halves: rules::SUPER_MELEE_UPGRADE_GOLD_HALVES,
        ..NO_GROWTH
    });

pub const SUPER_RANGED_CREEP: UnitDef = RANGED_CREEP
    .with_template(crate::Template::Sided(
        "npc_dota_creep_goodguys_ranged_upgraded",
        "npc_dota_creep_badguys_ranged_upgraded",
    ))
    .with_tier(Some(CreepTier::Super))
    .with_max_hp(rules::SUPER_RANGED_HP)
    .with_damage(
        rules::SUPER_RANGED_ATTACK_DAMAGE,
        rules::SUPER_RANGED_DAMAGE_SPREAD,
    )
    .with_armor(rules::SUPER_RANGED_ARMOR)
    .with_bounty_gold(rules::SUPER_RANGED_BOUNTY)
    .with_bounty_xp(rules::SUPER_RANGED_XP)
    .with_per_upgrade(Growth {
        hp: rules::SUPER_RANGED_UPGRADE_HP,
        damage: rules::SUPER_RANGED_UPGRADE_DAMAGE,
        gold_halves: 2 * rules::SUPER_RANGED_UPGRADE_GOLD,
        ..NO_GROWTH
    });

/// A mega ranged creep, once every enemy barracks has fallen: a fully
/// upgraded super one whose bounty alone still grows.
pub const MEGA_RANGED_CREEP: UnitDef = SUPER_RANGED_CREEP
    .with_template(crate::Template::Sided(
        "npc_dota_creep_goodguys_ranged_upgraded_mega",
        "npc_dota_creep_badguys_ranged_upgraded_mega",
    ))
    .with_tier(Some(CreepTier::Mega))
    .with_max_hp(rules::MEGA_RANGED_HP)
    .with_damage(
        rules::MEGA_RANGED_ATTACK_DAMAGE,
        rules::SUPER_RANGED_DAMAGE_SPREAD,
    )
    .with_per_upgrade(Growth {
        gold_halves: 2 * rules::SUPER_RANGED_UPGRADE_GOLD,
        ..NO_GROWTH
    });

/// A siege creep. Takes no upgrades.
pub const SIEGE_CREEP: UnitDef = MELEE_CREEP
    .with_template(crate::Template::Sided(
        "npc_dota_goodguys_siege",
        "npc_dota_badguys_siege",
    ))
    .with_kind(UnitKind::CreepSiege)
    .with_abilities(&[dotaoss_proto::AbilityId::CREEP_SIEGE])
    .with_base_level(crate::creep_data::GOODGUYS_SIEGE.first("Level").int() as u8)
    .with_max_hp(rules::SIEGE_CREEP_HP)
    .with_damage(
        rules::SIEGE_CREEP_ATTACK_DAMAGE,
        rules::SIEGE_CREEP_DAMAGE_SPREAD,
    )
    .with_attack_range(rules::SIEGE_CREEP_ATTACK_RANGE)
    .with_acquisition(rules::SIEGE_CREEP_ACQUISITION)
    .with_attack_time(rules::SIEGE_CREEP_ATTACK_TIME)
    .with_attack_point(rules::SIEGE_CREEP_ATTACK_POINT)
    .with_attack_backswing(rules::SIEGE_CREEP_ATTACK_BACKSWING)
    .with_projectile_speed(Some(rules::SIEGE_CREEP_PROJECTILE_SPEED))
    .with_armor(rules::SIEGE_CREEP_ARMOR)
    .with_magic_resist_pct(rules::SIEGE_CREEP_MAGIC_RESIST_PCT)
    .with_hull(rules::SIEGE_CREEP_COLLISION, rules::SIEGE_CREEP_BOUND)
    .with_bounty_gold(rules::SIEGE_CREEP_BOUNTY)
    .with_bounty_xp(rules::SIEGE_CREEP_XP)
    .with_hp_regen(crate::PerSecond::ZERO)
    .with_can_be_dominated(
        crate::creep_data::GOODGUYS_SIEGE
            .first("CanBeDominated")
            .int()
            != 0,
    )
    .with_per_upgrade(NO_GROWTH);

/// Standard hero hull `(collision, bound)` for `DOTA_HULL_SIZE_HERO` (`(27, 24)`).
pub const HERO_HULL: (i32, i32) = (rules::HERO_COLLISION, rules::HERO_BOUND);

/// Small hero hull `(collision, bound)` for `DOTA_HULL_SIZE_SMALL` (`(18, 8)`).
pub const SMALL_HULL: (i32, i32) = (rules::RANGED_CREEP_COLLISION, rules::RANGED_CREEP_BOUND);

/// A hero at level one.
pub const HERO: UnitDef = BARE_UNIT
    .with_kind(UnitKind::Hero)
    .with_attributes(rules::HERO_ATTRIBUTES, Some(Attribute::Agility))
    .with_max_hp(rules::HERO_HP)
    .with_max_mana(rules::HERO_MANA)
    .with_hp_regen(rules::HERO_HP_REGEN)
    .with_mana_regen(rules::HERO_MANA_REGEN)
    .with_damage(rules::HERO_ATTACK_DAMAGE, 0)
    .with_attack_range(rules::HERO_ATTACK_RANGE)
    .with_acquisition(rules::ACQUISITION_RANGE)
    .with_attack_time(rules::HERO_ATTACK_TIME)
    .with_attack_point(rules::HERO_ATTACK_POINT)
    .with_attack_backswing(rules::HERO_ATTACK_BACKSWING)
    .with_projectile_speed(Some(rules::HERO_PROJECTILE_SPEED))
    .with_armor(rules::HERO_ARMOR)
    .with_magic_resist_pct(rules::HERO_MAGIC_RESIST_PCT)
    .with_move_speed(rules::HERO_MOVE_SPEED)
    .with_turn_rate(rules::TURN_RATE_BRADS)
    .with_vision(rules::HERO_DAY_VISION, rules::HERO_NIGHT_VISION)
    .with_hull(rules::HERO_COLLISION, rules::HERO_BOUND)
    .with_per_level(Growth {
        attributes: rules::HERO_ATTRIBUTES_PER_LEVEL,
        hp: rules::HERO_HP_PER_LEVEL,
        mana: rules::HERO_MANA_PER_LEVEL,
        damage: rules::HERO_ATTACK_DAMAGE_PER_LEVEL,
        ..NO_GROWTH
    });

/// A super siege creep: the same wagon hitting harder.
pub const SUPER_SIEGE_CREEP: UnitDef = SIEGE_CREEP
    .with_template(crate::Template::Sided(
        "npc_dota_goodguys_siege_upgraded",
        "npc_dota_badguys_siege_upgraded",
    ))
    .with_tier(Some(CreepTier::Super))
    .with_base_level(
        crate::creep_data::GOODGUYS_SIEGE_UPGRADED
            .first("Level")
            .int() as u8,
    )
    .with_damage(
        rules::SUPER_SIEGE_ATTACK_DAMAGE,
        rules::SUPER_SIEGE_DAMAGE_SPREAD,
    );

/// A mega siege creep, once every enemy barracks has fallen: the super one under another name
/// (Liquipedia, *Siege Creep*: "the same unit with a different name"; `npc_units.txt` gives
/// both the same numbers).
pub const MEGA_SIEGE_CREEP: UnitDef = SUPER_SIEGE_CREEP
    .with_template(crate::Template::Sided(
        "npc_dota_goodguys_siege_upgraded_mega",
        "npc_dota_badguys_siege_upgraded_mega",
    ))
    .with_tier(Some(CreepTier::Mega));

pub const BARRACKS_MELEE: UnitDef = BARE_UNIT
    .with_template(crate::Template::Barracks)
    .with_kind(UnitKind::Barracks)
    .with_max_hp(rules::RAX_MELEE_HP)
    .with_hp_regen(rules::RAX_MELEE_HP_REGEN)
    .with_armor(rules::RAX_MELEE_ARMOR)
    .with_vision(rules::RAX_DAY_VISION, rules::RAX_NIGHT_VISION)
    .with_hull(rules::RAX_COLLISION, rules::RAX_BOUND)
    .with_bounty_gold(rules::RAX_BOUNTY)
    .with_bounty_team(rules::RAX_MELEE_TEAM_BOUNTY)
    .with_backdoor(Some(BackdoorWatch::InBase));

pub const BARRACKS_RANGED: UnitDef = BARE_UNIT
    .with_template(crate::Template::Barracks)
    .with_kind(UnitKind::Barracks)
    .with_max_hp(rules::RAX_RANGED_HP)
    .with_armor(rules::RAX_RANGED_ARMOR)
    .with_vision(rules::RAX_DAY_VISION, rules::RAX_NIGHT_VISION)
    .with_hull(rules::RAX_COLLISION, rules::RAX_BOUND)
    .with_bounty_gold(rules::RAX_BOUNTY)
    .with_bounty_team(rules::RAX_RANGED_TEAM_BOUNTY)
    .with_backdoor(Some(BackdoorWatch::InBase));

/// A filler statue: it pays its bounty when it falls and does nothing else.
pub const FILLER: UnitDef = BARE_UNIT
    .with_template(crate::Template::Sided(
        "npc_dota_goodguys_fillers",
        "npc_dota_badguys_fillers",
    ))
    .with_kind(UnitKind::Filler)
    .with_max_hp(rules::FILLER_HP)
    .with_armor(rules::FILLER_ARMOR)
    .with_vision(rules::FILLER_DAY_VISION, rules::FILLER_NIGHT_VISION)
    .with_hull(rules::FILLER_COLLISION, rules::FILLER_BOUND)
    .with_bounty_gold(GoldRange::exactly(rules::FILLER_BOUNTY))
    .with_backdoor(Some(BackdoorWatch::InBase));

pub const RADIANT_ANCIENT: UnitDef = BARE_UNIT
    .with_template(crate::Template::Unit("npc_dota_goodguys_fort"))
    .with_kind(UnitKind::Ancient)
    .with_max_hp(rules::ANCIENT_HP)
    .with_hp_regen(rules::ANCIENT_HP_REGEN)
    .with_armor(rules::ANCIENT_ARMOR)
    .with_vision(rules::ANCIENT_VISION, rules::ANCIENT_VISION)
    .with_hull(
        rules::RADIANT_ANCIENT_COLLISION,
        rules::RADIANT_ANCIENT_BOUND,
    )
    .with_backdoor(Some(BackdoorWatch::Base {
        radius: rules::BACKDOOR_BASE_RADIUS,
    }));

/// The Dire Ancient: the same building on a wider footprint.
pub const DIRE_ANCIENT: UnitDef = RADIANT_ANCIENT
    .with_template(crate::Template::Unit("npc_dota_badguys_fort"))
    .with_hull(rules::DIRE_ANCIENT_COLLISION, rules::DIRE_ANCIENT_BOUND);

/// The Ancient a side raises. The jungle raises the Radiant one.
pub fn ancient_of(team: Team) -> &'static UnitDef {
    match team {
        Team::Radiant | Team::Neutral | Team::Demo => &RADIANT_ANCIENT,
        Team::Dire => &DIRE_ANCIENT,
    }
}

/// What a fountain mends on its own side standing in it: Dota's
/// `modifier_fountain_aura`, a building's. It mends heroes, creeps and
/// couriers, the invulnerable among them, but no building and no ward.
const FOUNTAIN_AURAS: [Aura; 1] = [Aura {
    growth_clock: None,
    whom: Whom::Allies,
    reaches: Reach::Living,
    radius: rules::FOUNTAIN_HEAL_RADIUS,
    linger: rules::FOUNTAIN_HEAL_LINGER_TICKS,
    breakable: false,
    invulnerable: true,
    water: false,
    modifier: AuraModifier::Kind(ModifierKind::Fountain {
        hp_pct: rules::FOUNTAIN_HEAL_HP_PCT,
        mana_pct: rules::FOUNTAIN_HEAL_MANA_PCT,
    }),
}];

const DIRE_FOUNTAIN_AURAS: [Aura; 1] = [Aura {
    radius: rules::DIRE_FOUNTAIN_HEAL_RADIUS,
    ..FOUNTAIN_AURAS[0]
}];

pub const FOUNTAIN: UnitDef = crate::unit_data::FOUNTAIN_DEF
    .with_template(crate::Template::Unit("ent_dota_fountain_good"))
    .with_kind(UnitKind::Fountain)
    .with_auras(&FOUNTAIN_AURAS)
    .with_attack_backswing(rules::FOUNTAIN_ATTACK_BACKSWING)
    .with_true_sight(rules::FOUNTAIN_TRUE_SIGHT)
    .with_invulnerable(true)
    .with_innate(&[ModifierKind::FountainPassive]);

pub const DIRE_FOUNTAIN: UnitDef = FOUNTAIN
    .with_template(crate::Template::Unit("ent_dota_fountain_bad"))
    .with_auras(&DIRE_FOUNTAIN_AURAS);

/// The fountain a side raises (Dire reaches 1400u per 7.41d+).
pub fn fountain_of(team: Team) -> &'static UnitDef {
    match team {
        Team::Dire => &DIRE_FOUNTAIN,
        Team::Radiant | Team::Neutral | Team::Demo => &FOUNTAIN,
    }
}

/// A courier (`npc_dota_courier`): it carries and does not fight. It walks
/// and levels with its owner, and flies from [`rules::COURIER_FLYING_LEVEL`]
/// on (`modifier_courier_flying`); `modifier_courier_passive_bonus` adds to
/// its pace and its bounty with every level (Liquipedia, Courier).
pub const COURIER: UnitDef = crate::unit_data::COURIER_DEF
    .with_kind(UnitKind::Courier)
    .with_pit_blind(true)
    .with_blocks_camp(false)
    .with_porter(true)
    .with_unbounded_pace(true)
    // "Couriers are spell immune" (Liquipedia, Courier), from the start;
    // their magic resistance is 0%.
    .with_spell_immune(true)
    // "Couriers are invulnerable while affected by the fountain's
    // Rejuvenation Aura" (Liquipedia, Courier; Fountain: "Turns couriers
    // invulnerable while affected by the buff").
    .with_fountain_shelters(true)
    .with_hit_count(Some(rules::COURIER_HITS))
    .with_bounty_gold(GoldRange::ZERO)
    .with_bounty_team(rules::COURIER_TEAM_BOUNTY)
    .with_per_level(Growth {
        move_speed: rules::COURIER_MOVE_SPEED_PER_LEVEL,
        team_gold: rules::COURIER_TEAM_BOUNTY_PER_LEVEL,
        ..NO_GROWTH
    });

/// The slots a courier carries on its HUD, in the order they are shown.
pub const COURIER_ABILITIES: [AbilityId; 7] = [
    AbilityId::TAKE_STASH,
    AbilityId::COURIER_GO_TO_SECRET_SHOP,
    AbilityId::COURIER_RETURN_STASH,
    AbilityId::BURST,
    AbilityId::DELIVER,
    AbilityId::SHIELD,
    AbilityId::COURIER_AUTODELIVER,
];

/// Hidden courier abilities kept in the courier's ability book beyond the 7 HUD slots
/// (Dota 7.42a `npc_dota_courier` `Ability9`: `courier_transfer_items_to_other_player`).
pub const COURIER_HIDDEN_ABILITIES: [AbilityId; 1] = [AbilityId::COURIER_TRANSFER_TO_OTHER];

/// An observer ward: it sees far and the other side cannot see it.
/// Build 7029 live probe (`npc_dota_observer_wards`): `hull=8, pad=18, NoUnitCollision=true`
/// (`modifier_item_buff_ward`), so `collision` is zeroed while preserving VPK `bound = 8`.
pub const OBSERVER_WARD: UnitDef = crate::unit_data::OBSERVER_WARD_DEF
    .with_facing_class(Some(crate::UnitFacingClass::ObserverWard))
    .with_neutral_ward_target(true)
    .with_kind(UnitKind::Ward)
    .with_hit_count(Some(rules::WARD_HITS))
    .with_collision(0)
    .with_bounty_gold(GoldRange::ZERO)
    .with_bounty_xp(0)
    .with_hides(true);

/// A sentry ward: it sees nothing of itself, and what it gives is true sight.
/// Build 7029 live probe (`npc_dota_sentry_wards`): `hull=8, pad=18, NoUnitCollision=true`
/// (`modifier_item_buff_ward`), so `collision` is zeroed while preserving VPK `bound = 8`.
pub const SENTRY_WARD: UnitDef = crate::unit_data::SENTRY_WARD_DEF
    .with_facing_class(Some(crate::UnitFacingClass::SentryWard))
    .with_neutral_ward_target(true)
    .with_kind(UnitKind::Ward)
    .with_hit_count(Some(rules::WARD_HITS))
    .with_collision(0)
    .with_true_sight(
        crate::data::ITEM_WARD_SENTRY
            .first("true_sight_range")
            .int(),
    )
    .with_hides(true);

/// A projected, non-interactive Stone Remnant (`npc_dota_earth_spirit_stone`).
pub static REMNANT_UNIT: UnitDef = crate::unit_data::EARTH_SPIRIT_STONE_DEF
    .with_kind(UnitKind::WardCombat)
    .with_max_hp(1)
    .with_hull(0, 0)
    .with_invulnerable(true)
    .with_forced_move_immune(true)
    .with_takes_orders(false);

/// Ember Spirit's Fire Remnant (`npc_dota_ember_spirit_remnant`), which looks and is handled like
/// the Stone one.
pub static FIRE_REMNANT_UNIT: UnitDef = crate::unit_data::EMBER_SPIRIT_REMNANT_DEF
    .with_kind(UnitKind::WardCombat)
    .with_max_hp(1)
    .with_hull(0, 0)
    .with_invulnerable(true)
    .with_forced_move_immune(true)
    .with_takes_orders(false);

/// Whether a definition is one of the projected, non-interactive remnants.
#[must_use]
pub fn is_remnant(def: &UnitDef) -> bool {
    core::ptr::eq(def, &REMNANT_UNIT) || core::ptr::eq(def, &FIRE_REMNANT_UNIT)
}

/// Death Ward (`npc_dota_witch_doctor_death_ward`) uses its own spell-attributed, pure-damage
/// attacks. Vision (`1200/800`) is inherited directly from `WITCH_DOCTOR_DEATH_WARD_DEF`
/// (verified live on Dota 7.42a build 7029).
pub const DEATH_WARD_UNIT: UnitDef = crate::unit_data::WITCH_DOCTOR_DEATH_WARD_DEF
    .with_kind(UnitKind::Summon)
    .with_no_attack()
    .with_max_hp(1)
    .with_hull(0, 0)
    .with_invulnerable(true)
    .with_forced_move_immune(true);

/// What a tower of each tier keeps its own heroes in, indexed by tier less
/// one.
const TOWER_AURAS: [[Aura; 1]; 4] = [tower_aura(0), tower_aura(1), tower_aura(2), tower_aura(3)];

/// One tier's protection: Dota's `modifier_tower_aura`, a building's.
const fn tower_aura(index: usize) -> [Aura; 1] {
    [Aura {
        growth_clock: None,
        whom: Whom::Allies,
        reaches: Reach::Heroes,
        radius: rules::TOWER_AURA_RADIUS,
        linger: rules::AURA_LINGER_TICKS,
        breakable: false,
        invulnerable: true,
        water: false,
        modifier: AuraModifier::Kind(ModifierKind::Guarded {
            armor: rules::TOWER_AURA_ARMOR[index],
            hp_per_second: rules::TOWER_AURA_REGEN[index],
        }),
    }]
}

/// A lane tower, by tier less one.
const fn tower_of(index: usize) -> UnitDef {
    BARE_UNIT
        .with_template(Template::Tower)
        .with_kind(UnitKind::Tower)
        .with_auras(&TOWER_AURAS[index])
        .with_true_sight(rules::TOWER_TRUE_SIGHT)
        .with_max_hp(rules::TOWER_TIER_HP[index])
        .with_damage(rules::TOWER_TIER_DAMAGE[index], rules::TOWER_DAMAGE_SPREAD)
        .with_attack_range(rules::TOWER_ATTACK_RANGE)
        .with_acquisition(rules::TOWER_ATTACK_RANGE)
        .with_attack_time(rules::TOWER_ATTACK_TIME)
        .with_attack_speed(rules::TOWER_ATTACK_SPEED)
        .with_attack_point(rules::TOWER_ATTACK_POINT)
        .with_attack_backswing(rules::TOWER_ATTACK_BACKSWING)
        .with_projectile_speed(Some(rules::TOWER_PROJECTILE_SPEED))
        .with_armor(rules::TOWER_TIER_ARMOR[index])
        .with_turn_rate(rules::TOWER_TURN_RATE_BRADS)
        .with_vision(rules::TOWER_DAY_VISION, rules::TOWER_NIGHT_VISION[index])
        .with_hull(rules::TOWER_COLLISION, rules::TOWER_BOUND)
        .with_bounty_gold(rules::TOWER_TIER_BOUNTY[index])
        .with_bounty_team(rules::TOWER_TIER_TEAM_BOUNTY[index])
        .with_backdoor(match index {
            0 => None,
            1 => Some(BackdoorWatch::Own {
                radius: rules::BACKDOOR_TOWER_RADIUS,
            }),
            _ => Some(BackdoorWatch::InBase),
        })
}

// The buildings' numbers are the game's `npc_units.txt` (client 6957,
// 2026-10-09) where it holds them; the bounties and the Ancient's collision
// are Liquipedia's *Tower (Tier 1)* to *(Tier 4)*, *Melee Barracks* and
// *Ancient* (read 2026-10-18).

/// Lane towers, indexed by tier less one.
pub const TOWERS: [UnitDef; 4] = [tower_of(0), tower_of(1), tower_of(2), tower_of(3)];

/// The farthest any unit of the game sees, by day or by night, in world units: the most of every
/// kind of unit there is. The server asserts each unit it works out sight for is within it, so a
/// kind left out of [`max_vision`] fails a test the day it sees farther; a client works out sight
/// within it, whatever a view tells.
pub const MAX_VISION: i32 = max_vision();

/// The kinds of unit that stand on their own, not one of a table's rows: with the heroes, the
/// neutrals and the wards the items stand, every kind of unit there is. Listed by hand: a new
/// kind goes here too, or the server's sight pass asserts once one of it sees farther.
pub const FIXED_UNIT_DEFS: [&UnitDef; 32] = [
    &BARE_UNIT,
    &MELEE_CREEP,
    &FLAGBEARER_CREEP,
    &SUPER_FLAGBEARER_CREEP,
    &MEGA_FLAGBEARER_CREEP,
    &RANGED_CREEP,
    &SUPER_MELEE_CREEP,
    &MEGA_MELEE_CREEP,
    &SUPER_RANGED_CREEP,
    &MEGA_RANGED_CREEP,
    &SIEGE_CREEP,
    &SUPER_SIEGE_CREEP,
    &HERO,
    &BARRACKS_MELEE,
    &BARRACKS_RANGED,
    &FILLER,
    &RADIANT_ANCIENT,
    &DIRE_ANCIENT,
    &FOUNTAIN,
    &COURIER,
    &OBSERVER_WARD,
    &SENTRY_WARD,
    &TOWERS[0],
    &TOWERS[1],
    &TOWERS[2],
    &TOWERS[3],
    &crate::LOTUS_POOL,
    &crate::OUTPOST,
    &crate::WATCHER,
    &crate::SHRINE,
    &crate::ROSHAN,
    &MEGA_SIEGE_CREEP,
];

const fn max_vision() -> i32 {
    const fn sight(most: i32, def: &UnitDef) -> i32 {
        let farther = if def.day_vision > def.night_vision {
            def.day_vision
        } else {
            def.night_vision
        };
        if farther > most { farther } else { most }
    }
    let mut most = 0;
    let mut at = 0;
    while at < FIXED_UNIT_DEFS.len() {
        most = sight(most, FIXED_UNIT_DEFS[at]);
        at += 1;
    }
    let mut at = 0;
    while at < crate::HEROES.len() {
        most = sight(most, crate::HEROES[at].unit);
        at += 1;
    }
    let mut at = 0;
    while at < crate::NEUTRALS.len() {
        most = sight(most, &crate::NEUTRALS[at].def);
        at += 1;
    }
    let mut at = 0;
    while at < crate::ITEMS.len() {
        if let crate::UseSpec::Ward { units, .. } = crate::ITEMS[at].effect {
            let mut level = 0;
            while level < units.len() {
                most = sight(most, units[level].unit());
                level += 1;
            }
        }
        at += 1;
    }
    // Take Aim active grants up to +1250 bonus vision on top of Sniper's 1800 day vision.
    let sniper_take_aim = crate::SNIPER.day_vision + crate::rules::TAKE_AIM_BONUS_VISION[3];
    if sniper_take_aim > most {
        most = sniper_take_aim;
    }
    most
}

/// The plain form of a tower of this tier, counted from one.
#[inline]
pub fn tower_def(tier: u8) -> &'static UnitDef {
    &TOWERS[usize::from(tier.clamp(1, 4)) - 1]
}

/// The definition of a lane creep kind. Absent for every other kind.
#[inline]
pub const fn lane_creep_def(kind: UnitKind) -> Option<&'static UnitDef> {
    lane_creep_def_for_tier(kind, CreepTier::Normal)
}

/// The definition of a lane creep kind at a specific [`CreepTier`]. Absent for every other kind.
#[inline]
pub const fn lane_creep_def_for_tier(kind: UnitKind, tier: CreepTier) -> Option<&'static UnitDef> {
    match (kind, tier) {
        (UnitKind::CreepMelee, CreepTier::Normal) => Some(&MELEE_CREEP),
        (UnitKind::CreepMelee, CreepTier::Super) => Some(&SUPER_MELEE_CREEP),
        (UnitKind::CreepMelee, CreepTier::Mega) => Some(&MEGA_MELEE_CREEP),
        (UnitKind::CreepFlagbearer, CreepTier::Normal) => Some(&FLAGBEARER_CREEP),
        (UnitKind::CreepFlagbearer, CreepTier::Super) => Some(&SUPER_FLAGBEARER_CREEP),
        (UnitKind::CreepFlagbearer, CreepTier::Mega) => Some(&MEGA_FLAGBEARER_CREEP),
        (UnitKind::CreepRanged, CreepTier::Normal) => Some(&RANGED_CREEP),
        (UnitKind::CreepRanged, CreepTier::Super) => Some(&SUPER_RANGED_CREEP),
        (UnitKind::CreepRanged, CreepTier::Mega) => Some(&MEGA_RANGED_CREEP),
        (UnitKind::CreepSiege, CreepTier::Normal) => Some(&SIEGE_CREEP),
        (UnitKind::CreepSiege, CreepTier::Super) => Some(&SUPER_SIEGE_CREEP),
        (UnitKind::CreepSiege, CreepTier::Mega) => Some(&MEGA_SIEGE_CREEP),
        _ => None,
    }
}

/// A destroyable ground item: one attack, unaffected by spells or damage amount.
pub const GROUND_ITEM: UnitDef = BARE_UNIT
    .with_kind(UnitKind::Ward)
    .with_max_hp(1)
    .with_hit_count(Some(crate::HitCount::hits(1, 1, 1)));
pub const UNBREAKABLE_ITEM: UnitDef = GROUND_ITEM.with_invulnerable(true);

/// The Radigull's one-pip egg (`npc_dota_radigull_egg`). An illusion attack spends a quarter-pip.
pub const RADIGULL_EGG: UnitDef = crate::unit_data::RADIGULL_EGG_DEF
    .with_kind(UnitKind::Ward)
    .with_hit_count(Some(HitCount::pips(false)))
    .with_takes_orders(false);

// Book of the Dead's summons (`item_demonicon`): the level 3 Necronomicon bodies of the game's
// `npc_units.txt` (client 7029), at the doubled health (2 * StatusHealth: 1600 for the Warrior,
// 1300 for the Archer) and mean attack damage its shipped tooltip gives them
// (`DOTA_Tooltip_Ability_item_demonicon_Note0`/`Note1`: 134 for the Warrior, 131 for the Archer).
// Warrior carries Mana Break, Last Will, and True Sight; Archer carries active Purge and the
// attack/move speed aura.

/// A Demonic Warrior (`npc_dota_necronomicon_warrior_3`), carrying `modifier_demonicon_bonus`
/// (2x HP and `+DEMONICON_WARRIOR_BONUS_DAMAGE` verified live on build 7029) and
/// `necronomicon_warrior_sight` True Sight from `npc_abilities.txt`.
pub const NECRONOMICON_WARRIOR: UnitDef = crate::unit_data::NECRONOMICON_WARRIOR_3_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_max_hp(crate::unit_data::NECRONOMICON_WARRIOR_3_DEF.max_hp * 2)
    .with_damage(
        crate::unit_data::NECRONOMICON_WARRIOR_3_DEF.damage
            + crate::engine_constants::DEMONICON_WARRIOR_BONUS_DAMAGE,
        crate::unit_data::NECRONOMICON_WARRIOR_3_DEF.damage_spread,
    )
    .with_attack_backswing(300)
    .with_true_sight(
        crate::unit_data::NECRONOMICON_WARRIOR_SIGHT
            .first("radius")
            .int(),
    )
    .with_abilities(&[
        dotaoss_proto::AbilityId::NECRONOMICON_WARRIOR_MANA_BURN,
        dotaoss_proto::AbilityId::NECRONOMICON_WARRIOR_LAST_WILL,
        dotaoss_proto::AbilityId::CREEP_IRRESOLUTE,
    ]);

/// Movement speed bonus of `necronomicon_archer_aoe` by trained rank (`npc_abilities.txt`).
pub const fn necronomicon_archer_aura(rank: u8) -> crate::StatDelta {
    if rank == 0 {
        return crate::StatDelta::ZERO;
    }
    let level = (rank as usize).saturating_sub(1);
    let ms = crate::unit_data::NECRONOMICON_ARCHER_AOE.value("ms_bonus");
    let ms_idx = if level < ms.len() {
        level
    } else {
        ms.len() - 1
    };
    let ms_val = ms[ms_idx].int();
    assert!(ms_val >= i16::MIN as i32 && ms_val <= i16::MAX as i32);
    crate::StatDelta {
        move_speed_bp: percent_to_bp(ms_val as i16),
        ..crate::StatDelta::ZERO
    }
}

/// Build 7029 `necronomicon_archer_aoe` carries the rank-three values on the Demonic Archer.
const DEMONIC_ARCHER_AURAS: [Aura; 1] = [Aura {
    growth_clock: None,
    whom: Whom::Allies,
    reaches: Reach::Living,
    radius: crate::unit_data::NECRONOMICON_ARCHER_AOE
        .first("radius")
        .int(),
    linger: rules::AURA_LINGER_TICKS,
    breakable: true,
    invulnerable: false,
    water: false,
    modifier: AuraModifier::StatMod {
        effect: dotaoss_proto::EffectId::NECRONOMICON_ARCHER_AURA,
        delta: necronomicon_archer_aura(3),
        flags: crate::ModFlags::NONE,
    },
}];

/// A Demonic Archer (`npc_dota_necronomicon_archer_3`), carrying `modifier_demonicon_bonus`
/// (2x HP and `+DEMONICON_ARCHER_BONUS_DAMAGE` verified live on build 7029).
pub const NECRONOMICON_ARCHER: UnitDef = crate::unit_data::NECRONOMICON_ARCHER_3_DEF
    .with_auras(&DEMONIC_ARCHER_AURAS)
    .with_kind(UnitKind::CreepNeutral)
    .with_max_hp(crate::unit_data::NECRONOMICON_ARCHER_3_DEF.max_hp * 2)
    .with_damage(
        crate::unit_data::NECRONOMICON_ARCHER_3_DEF.damage
            + crate::engine_constants::DEMONICON_ARCHER_BONUS_DAMAGE,
        crate::unit_data::NECRONOMICON_ARCHER_3_DEF.damage_spread,
    )
    .with_attack_backswing(300)
    .with_abilities(&[
        crate::NECRONOMICON_ARCHER_PURGE,
        dotaoss_proto::AbilityId::NECRONOMICON_ARCHER_AOE,
        crate::NeutralAbility::Piercing.id(),
    ]);

/// Hero Demo's target dummy (`npc_dota_hero_target_dummy` over `npc_dota_hero_base`).
pub const TARGET_DUMMY: UnitDef = crate::unit_data::TARGET_DUMMY_DEF
    .with_kind(UnitKind::TargetDummy)
    .with_template(crate::Template::Unit("npc_dota_hero_target_dummy"))
    .with_attack_backswing(HERO.attack_backswing)
    .with_bounty_xp(HERO.bounty_xp);

#[cfg(test)]
mod hull_parity_tests {
    use super::*;
    use crate::heroes;
    use crate::unit_data as ud;

    /// Every VPK-backed `UnitDef` must preserve `unit_data::*_DEF.bound` verbatim unless on the
    /// explicit evidence-backed allowlist of invulnerable non-interactive marker units.
    #[test]
    fn vpk_derived_units_preserve_vpk_bound() {
        let checked: &[(&str, &UnitDef, &UnitDef)] = &[
            ("OBSERVER_WARD", &OBSERVER_WARD, &ud::OBSERVER_WARD_DEF),
            ("SENTRY_WARD", &SENTRY_WARD, &ud::SENTRY_WARD_DEF),
            ("COURIER", &COURIER, &ud::COURIER_DEF),
            ("FOUNTAIN", &FOUNTAIN, &ud::FOUNTAIN_DEF),
            ("DIRE_FOUNTAIN", &DIRE_FOUNTAIN, &ud::FOUNTAIN_DEF),
            (
                "NECRONOMICON_WARRIOR",
                &NECRONOMICON_WARRIOR,
                &ud::NECRONOMICON_WARRIOR_3_DEF,
            ),
            (
                "NECRONOMICON_ARCHER",
                &NECRONOMICON_ARCHER,
                &ud::NECRONOMICON_ARCHER_3_DEF,
            ),
            ("TARGET_DUMMY", &TARGET_DUMMY, &ud::TARGET_DUMMY_DEF),
            ("ROSHAN", &crate::roshan::ROSHAN, &ud::ROSHAN_DEF),
            ("TORMENTOR", &crate::TORMENTOR, &ud::MINIBOSS_DEF),
            (
                "BANNERS[0]",
                &crate::banner::BANNERS[0],
                &ud::ROSHANS_BANNER_DEF,
            ),
            ("LOTUS_POOL", &crate::lotus::LOTUS_POOL, &ud::LOTUS_POOL_DEF),
            ("OUTPOST", &crate::objective::OUTPOST, &ud::WATCH_TOWER_DEF),
            ("WATCHER", &crate::objective::WATCHER, &ud::LANTERN_DEF),
            ("SHRINE", &crate::objective::SHRINE, &ud::XP_FOUNTAIN_DEF),
            (
                "TWIN_GATE",
                &crate::objective::TWIN_GATE,
                &ud::TWIN_GATE_DEF,
            ),
            (
                "HOMING_MISSILE_UNIT",
                &heroes::gyrocopter::HOMING_MISSILE_UNIT,
                &ud::GYROCOPTER_HOMING_MISSILE_DEF,
            ),
            (
                "ICE_SPIRE_UNIT",
                &heroes::lich::ICE_SPIRE_UNIT,
                &ud::LICH_ICE_SPIRE_DEF,
            ),
            (
                "DEAD_IN_THE_WATER_ANCHOR",
                &heroes::tidehunter::DEAD_IN_THE_WATER_ANCHOR,
                &ud::TIDEHUNTER_ANCHOR_DEF,
            ),
            (
                "NIMBUS_UNIT",
                &heroes::zeus::NIMBUS_UNIT,
                &ud::ZEUS_CLOUD_DEF,
            ),
            (
                "PROXIMITY_MINE_UNIT",
                &heroes::techies::PROXIMITY_MINE_UNIT,
                &ud::TECHIES_LAND_MINE_DEF,
            ),
            (
                "MAD_BARREL_UNIT",
                &heroes::techies::MAD_BARREL_UNIT,
                &ud::TECHIES_INNATE_MINE_DEF,
            ),
            (
                "PSIONIC_TRAP_UNIT",
                &heroes::templar_assassin::PSIONIC_TRAP_UNIT,
                &ud::TEMPLAR_ASSASSIN_PSIONIC_TRAP_DEF,
            ),
            (
                "SKELETON_WARRIOR_UNIT",
                &heroes::wraith_king::SKELETON_WARRIOR_UNIT,
                &ud::WRAITH_KING_SKELETON_WARRIOR_DEF,
            ),
            (
                "SKELETON_ARCHER_UNIT",
                &heroes::clinkz::SKELETON_ARCHER_UNIT,
                &ud::CLINKZ_SKELETON_ARCHER_DEF,
            ),
            (
                "WARLOCK_IMP_UNIT",
                &heroes::warlock::WARLOCK_IMP_UNIT,
                &ud::WARLOCK_MINOR_IMP_DEF,
            ),
            (
                "WARLOCK_GOLEM_UNITS[0]",
                &heroes::warlock::WARLOCK_GOLEM_UNITS[0],
                &ud::WARLOCK_GOLEM_DEF,
            ),
            (
                "SPIRIT_BEAR_UNIT",
                &heroes::lone_druid::SPIRIT_BEAR_UNIT,
                &ud::LONE_DRUID_BEAR_1_DEF,
            ),
            (
                "TREANT_UNIT",
                &heroes::furion::TREANT_UNIT,
                &ud::FURION_TREANT_DEF,
            ),
            (
                "SERPENT_WARD_UNIT",
                &heroes::shadow_shaman::SERPENT_WARD_UNIT,
                &ud::SHADOW_SHAMAN_WARD_1_DEF,
            ),
            (
                "PLAGUE_WARD_UNIT",
                &heroes::venomancer::PLAGUE_WARD_UNIT,
                &ud::VENOMANCER_PLAGUE_WARD_DEF,
            ),
            (
                "PHANTOM_UNIT",
                &heroes::grimstroke::PHANTOM_UNIT,
                &ud::GRIMSTROKE_INK_CREATURE_DEF,
            ),
            (
                "NETHER_WARD_UNIT",
                &heroes::pugna::NETHER_WARD_UNIT,
                &ud::PUGNA_NETHER_WARD_DEF,
            ),
            (
                "PHOENIX_SUN_UNIT",
                &heroes::phoenix::PHOENIX_SUN_UNIT,
                &ud::PHOENIX_SUN_DEF,
            ),
            (
                "POWER_COG_UNIT",
                &heroes::rattletrap::POWER_COG_UNIT,
                &ud::RATTLETRAP_COG_DEF,
            ),
            (
                "HEALING_WARD_UNIT",
                &heroes::juggernaut::HEALING_WARD_UNIT,
                &ud::JUGGERNAUT_HEALING_WARD_DEF,
            ),
            (
                "WILL_O_WISP_UNIT",
                &heroes::keeper_of_the_light::WILL_O_WISP_UNIT,
                &ud::IGNIS_FATUUS_DEF,
            ),
            (
                "SWARM_BEETLE_UNIT",
                &heroes::weaver::SWARM_BEETLE_UNIT,
                &ud::WEAVER_SWARM_DEF,
            ),
            (
                "SPIDERLING_UNITS[0]",
                &heroes::broodmother::SPIDERLING_UNITS[0],
                &ud::BROODMOTHER_SPIDERLING_DEF,
            ),
            (
                "SPIDERITE_UNIT",
                &heroes::broodmother::SPIDERITE_UNIT,
                &ud::BROODMOTHER_SPIDERITE_DEF,
            ),
            (
                "TOMBSTONE_UNITS[0]",
                &heroes::undying::TOMBSTONE_UNITS[0],
                &ud::UNDYING_TOMBSTONE_1_DEF,
            ),
            (
                "TOMBSTONE_ZOMBIE_UNIT",
                &heroes::undying::TOMBSTONE_ZOMBIE_UNIT,
                &ud::UNDYING_TOMBSTONE_ZOMBIE_DEF,
            ),
            (
                "EIDOLON_UNITS[0]",
                &heroes::enigma::EIDOLON_UNITS[0],
                &ud::LESSER_EIDOLON_DEF,
            ),
            (
                "LYCAN_WOLF_UNITS[0]",
                &heroes::lycan::LYCAN_WOLF_UNITS[0],
                &ud::LYCAN_WOLF_1_DEF,
            ),
            (
                "VISAGE_FAMILIAR_UNITS[0]",
                &heroes::visage::VISAGE_FAMILIAR_UNITS[0],
                &ud::VISAGE_FAMILIAR_1_DEF,
            ),
            (
                "TURRET_UNITS[0]",
                &heroes::tinker::TURRET_UNITS[0],
                &ud::TINKER_TURRET_1_DEF,
            ),
            (
                "ASTRAL_SPIRIT_UNIT",
                &heroes::elder_titan::ASTRAL_SPIRIT_UNIT,
                &ud::ELDER_TITAN_ANCESTRAL_SPIRIT_DEF,
            ),
            (
                "CHEN_ZEALOT_UNIT",
                &heroes::chen::CHEN_ZEALOT_UNIT,
                &ud::CHEN_ZEALOT_DEF,
            ),
            (
                "RAZORBACK_UNITS[0]",
                &heroes::beastmaster::RAZORBACK_UNITS[0],
                &ud::BEASTMASTER_BOAR_DEF,
            ),
            (
                "RAPTOR_UNITS[0]",
                &heroes::beastmaster::RAPTOR_UNITS[0],
                &ud::BEASTMASTER_HAWK_DEF,
            ),
            (
                "THUNDERHIDE_UNIT",
                &heroes::beastmaster::THUNDERHIDE_UNIT,
                &ud::BEASTMASTER_THUNDERHIDE_DEF,
            ),
            (
                "BEX_COSMIC_HORROR_UNIT",
                &heroes::bex::BEX_COSMIC_HORROR_UNIT,
                &ud::BEX_COSMIC_HORROR_DEF,
            ),
            (
                "BEX_TENDRIL_UNIT",
                &heroes::bex::BEX_TENDRIL_UNIT,
                &ud::BEX_TENDRIL_DEF,
            ),
        ];
        for &(name, unit, vpk) in checked {
            assert_eq!(
                unit.bound, vpk.bound,
                "{name} overrides VPK bound ({} vs VPK {})",
                unit.bound, vpk.bound
            );
        }

        // Explicit evidence-backed allowlist: invulnerable non-interactive marker units that
        // never participate in targetable bound/AoE hitboxes in DotaOSS.
        let invulnerable_zero_bound: &[(&str, &UnitDef)] = &[
            ("REMNANT_UNIT", &REMNANT_UNIT),
            ("FIRE_REMNANT_UNIT", &FIRE_REMNANT_UNIT),
            ("DEATH_WARD_UNIT", &DEATH_WARD_UNIT),
            ("WEB_UNIT", &heroes::broodmother::WEB_UNIT),
        ];
        for &(name, unit) in invulnerable_zero_bound {
            assert!(
                unit.invulnerable,
                "{name} allowlisted as zero-bound must be invulnerable"
            );
            assert_eq!(unit.bound, 0, "{name} stale allowlist entry");
        }
    }
}
