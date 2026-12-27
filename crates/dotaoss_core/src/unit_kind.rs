//! What a kind of unit is, by its kind alone: one row per [`UnitKind`].
//!
//! Every rule that asks "what sort of thing is this" reads a column here
//! instead of matching on the kind, so a new kind is one proto variant and
//! one row.

/// Rules for facts a match tells to a team.
pub mod disclosure {
    include!("disclosure.rs");
}

use dotaoss_proto::{AbilityId, HeroId, Inflictor, ItemId, NeutralId, ProjectileModel, UnitKind};

use crate::{AttackClass, PriorityOrder, TargetClass, rules};

/// Who counts as a hero. A rule names one of the three tests instead of comparing directly
/// against `UnitKind::Hero`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeroTest {
    /// Heroes, clones, and Lone Druid's Spirit Bear (bounty charges, Consecrated Wraps, cleave).
    Real,
    /// Non-illusion heroes and creep-heroes (Warlock's Golem, Brewlings, Familiars).
    ///
    /// Note: unlike `World::is_considered_hero` (which includes illusions for legacy callers),
    /// `HeroTest::Considered` excludes illusions (`!body.illusion`).
    Considered,
    /// Any hero body, illusions included.
    Shaped,
}

/// Minimal body traits needed to answer [`is_hero`] without holding a world handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Body {
    pub kind: UnitKind,
    pub illusion: bool,
    pub real_hero_creep: bool,
}

/// Pure answer to Dota's `IsRealHero`, `IsConsideredHero`, and hero-shaped checks.
#[must_use]
pub const fn is_hero(body: Body, test: HeroTest) -> bool {
    let hero = matches!(body.kind, UnitKind::Hero);
    let creep_hero = matches!(body.kind, UnitKind::CreepHero);
    match test {
        HeroTest::Real => !body.illusion && (hero || (creep_hero && body.real_hero_creep)),
        HeroTest::Considered => !body.illusion && (hero || creep_hero),
        HeroTest::Shaped => hero,
    }
}

/// Which form of an attack a rule inspects: Vengeful Spirit answers the two differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackForm {
    /// Whether the attack launches a missile.
    Missile,
    /// Whether the attacker counts as ranged for item/mechanic scaling.
    Counted,
}

/// Who or what a blow or instant attack is credited to. Non-default by design so no constructor
/// silently drops attribution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Credit {
    /// An attack's own blow or attack-originated proc.
    Attack,
    /// Attributed to an ability.
    Ability(AbilityId),
    /// Attributed to an item.
    Item(ItemId),
    /// Attributed to a map rule (fountain aura, tower guard, glyph, backdoor, outpost guard).
    MapRule(dotaoss_proto::MapRuleSource),
    /// Attributed directly to a unit body without a specific spell or item.
    Body,
    /// Attributed to the environment/world without a unit body (or a synthetic test blow).
    World,
}

impl Credit {
    /// Projects this credit onto the optional wire [`Inflictor`].
    #[must_use]
    pub const fn inflictor(self) -> Option<Inflictor> {
        match self {
            Self::Ability(id) => Some(Inflictor::Ability(id)),
            Self::Item(id) => Some(Inflictor::Item(id)),
            Self::MapRule(rule) => Some(Inflictor::MapRule(rule)),
            Self::Attack | Self::Body | Self::World => None,
        }
    }

    /// Converts a known [`Inflictor`] into its corresponding [`Credit`] losslessly.
    #[must_use]
    pub const fn from_inflictor(inflictor: Inflictor) -> Self {
        match inflictor {
            Inflictor::Ability(id) => Self::Ability(id),
            Inflictor::Item(id) => Self::Item(id),
            Inflictor::MapRule(rule) => Self::MapRule(rule),
        }
    }

    /// Converts an optional [`Inflictor`] into [`Credit`], requiring an explicit `fallback`.
    #[must_use]
    pub const fn from_option(inflictor: Option<Inflictor>, fallback: Self) -> Self {
        match inflictor {
            Some(inflictor) => Self::from_inflictor(inflictor),
            None => fallback,
        }
    }
}

/// What kind of fall a unit underwent when reduced to zero health.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fall {
    /// A true death (bounty, respawn timer, post-death hooks).
    Death,
    /// The unit is reincarnating where it fell rather than dying.
    Reincarnating(Rebirth),
}

/// What triggers a unit's reincarnation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rebirth {
    /// Aegis of the Immortal (or equivalent reincarnation item).
    Aegis,
    /// A spell such as Wraith King's Reincarnation.
    Spell,
}

/// What a kind of unit is, by its kind alone: one row per [`UnitKind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KindDef {
    /// The kind the row is for: its place in [`UNIT_KINDS`].
    pub kind: UnitKind,
    /// A fixed NPC model key; dynamic neutral and ward subtypes select their own.
    pub npc: Option<&'static str>,
    /// The kind's hit-count rule, if its health is counted in hits.
    pub hit_count: Option<crate::HitCount>,
    /// Minimum health in basis points of maximum health; damage cannot cross it.
    pub minimum_health_bp: i32,
    /// A building: it stands still and blocks the ground.
    pub structure: bool,
    /// Both sides always know where it is, whatever their vision.
    pub always_seen: bool,
    /// One of what a wave is made of.
    pub lane_creep: bool,
    /// What a wave is made of, or what the jungle grows.
    pub creep: bool,
    /// Uses a neutral mind and home, including bosses outside camps.
    pub neutral: bool,
    /// Stands where it was put: nothing pulls or drags it, and an aura for
    /// ordinary units passes it by.
    pub fixed: bool,
    /// Leaves anything to what is gathered from deaths: the flesh heap and
    /// the souls.
    pub leaves_a_death: bool,
    /// How its attacks answer the attack class table.
    pub attack_class: AttackClass,
    /// How its body answers the attack class table: its attack class but for a kind whose
    /// defense Dota sets apart from its attack.
    pub defense_class: AttackClass,
    /// The class it falls in when a unit picks what to attack.
    pub target_class: TargetClass,
    /// The class order it picks its own targets by.
    pub priority: PriorityOrder,
    /// Percent of its health below which its own side may put it out.
    /// Absent for a kind that is never denied.
    pub deny_below_pct: Option<i32>,
    /// A building a town portal scroll may carry to: Dota's allied
    /// `DOTA_UNIT_TARGET_BUILDING`.
    pub takes_scrolls: bool,
    /// What an area spell aimed at units strikes: Dota's hero and basic unit
    /// types. Not a building, and not a ward, which only attacks bring down.
    pub struck_by_area_spells: bool,
    /// Its fall is announced to both sides wherever it stands: Dota's kill
    /// feed and announcer tell every hero kill and deny, a tower's,
    /// a barracks' and an Ancient's fall and a courier's loss.
    pub death_announced: bool,
    /// Attacks at it never miss and melee attackers reach
    /// [`rules::WARD_MELEE_RANGE_BONUS`] further at it, as at a ward in Dota.
    pub surely_struck: bool,
    /// Who brought it down is announced with its fall when a hero did: the
    /// kill feed names the hero that killed a hero, a tower or a barracks
    /// (and only the side of any other killer), but not a courier's.
    pub killer_announced: bool,
    /// Its blows on the other side break what breaks on damage. Read through
    /// [`breaks_regen`](crate::breaks_regen), the one rule for it.
    pub(crate) breaks_regen: bool,
    /// Ticks its side's Glyph of Fortification holds on it, put on what
    /// stands when the Glyph is used: "all friendly buildings and lane
    /// creeps" (Liquipedia, *Glyph of Fortification*), the base's buildings
    /// with the fountain and the Effigies, its fillers (Liquipedia, *Map*),
    /// among them. Absent for a kind the Glyph leaves bare: the neutral
    /// buildings, "permanently invulnerable" and "immune to any ability"
    /// (Liquipedia, *Buildings*), an Outpost a side holds included.
    pub glyphed_for: Option<u32>,
    /// The hidden ability a hero casts at it when ordered to attack it or to
    /// move to it, as Dota turns a click on an Outpost or a Watcher into
    /// `ability_capture` or `ability_lamp_use`. Absent for a kind a click
    /// only attacks or follows.
    pub interact: Option<AbilityId>,
    /// A player may pick it with the mouse: select it, hover it, aim at it. Not a Shrine of
    /// Wisdom or a Lotus Pool, untargetable objectives that are part of the map in Dota
    /// ([PN 7.38]: Lotus Pools "are no longer targetable buildings, and are now part of the
    /// map"; Liquipedia, *Shrine of Wisdom* and *Lotus Pool*: "Untargetable").
    pub selectable: bool,
    /// Heroes walk onto it and stand in it: it is neither an obstacle laid on the ground nor a
    /// body to bump into, whatever its hull. A Shrine of Wisdom, a plaza in Dota 7.41f.
    pub walkable: bool,
}

/// A kind that is none of the special things, so a row names only what sets
/// it apart.
const PLAIN: KindDef = KindDef {
    kind: UnitKind::Hero,

    npc: None,
    hit_count: None,
    minimum_health_bp: 0,
    structure: false,
    always_seen: false,
    lane_creep: false,
    creep: false,
    neutral: false,
    fixed: false,
    leaves_a_death: true,
    attack_class: AttackClass::Plain,
    defense_class: AttackClass::Plain,
    target_class: TargetClass::Unit,
    priority: PriorityOrder::Normal,
    deny_below_pct: None,
    takes_scrolls: false,
    struck_by_area_spells: true,
    surely_struck: false,
    death_announced: false,
    killer_announced: false,
    breaks_regen: false,
    glyphed_for: None,
    interact: None,
    selectable: true,
    walkable: false,
};

const fn lane_creep(kind: UnitKind, attack_class: AttackClass) -> KindDef {
    KindDef {
        kind,

        lane_creep: true,
        creep: true,
        attack_class,
        defense_class: attack_class,
        deny_below_pct: Some(rules::DENY_HP_PCT),
        glyphed_for: Some(rules::GLYPH_CREEP_TICKS),
        ..PLAIN
    }
}

/// A building, and whether a scroll carries to it.
const fn building(kind: UnitKind, target_class: TargetClass, takes_scrolls: bool) -> KindDef {
    KindDef {
        kind,

        structure: true,
        always_seen: true,
        fixed: true,
        leaves_a_death: false,
        attack_class: AttackClass::Reinforced,
        defense_class: AttackClass::Reinforced,
        target_class,
        deny_below_pct: Some(rules::DENY_BUILDING_HP_PCT),
        takes_scrolls,
        struck_by_area_spells: false,
        death_announced: true,
        glyphed_for: Some(rules::GLYPH_STRUCTURE_TICKS),
        ..PLAIN
    }
}

/// A neutral building of the map's objectives: invulnerable, it never
/// falls, so nothing denies it and nothing announces its fall, and the
/// Glyph leaves it bare.
const fn objective(kind: UnitKind, takes_scrolls: bool) -> KindDef {
    KindDef {
        deny_below_pct: None,
        death_announced: false,
        glyphed_for: None,
        ..building(kind, TargetClass::Building, takes_scrolls)
    }
}

const OBSERVER: KindDef = KindDef {
    kind: UnitKind::Ward,
    hit_count: Some(rules::WARD_HITS),

    fixed: true,
    leaves_a_death: false,
    target_class: TargetClass::Ward,
    struck_by_area_spells: false,
    surely_struck: true,
    deny_below_pct: Some(rules::WARD_DENY_HP_PCT),
    ..PLAIN
};

/// Every kind of unit, indexed by its wire variant.
pub const UNIT_KINDS: [KindDef; 26] = [
    KindDef {
        kind: UnitKind::Hero,
        attack_class: AttackClass::Hero,
        defense_class: AttackClass::Hero,
        target_class: TargetClass::Hero,
        death_announced: true,
        killer_announced: true,
        breaks_regen: true,
        ..PLAIN
    },
    lane_creep(UnitKind::CreepMelee, AttackClass::Runty),
    lane_creep(UnitKind::CreepFlagbearer, AttackClass::Runty),
    lane_creep(UnitKind::CreepRanged, AttackClass::Piercing),
    KindDef {
        target_class: TargetClass::Siege,
        priority: PriorityOrder::SiegeFirst,
        ..lane_creep(UnitKind::CreepSiege, AttackClass::Reinforced)
    },
    KindDef {
        kind: UnitKind::CreepNeutral,

        neutral: true,
        creep: true,
        ..PLAIN
    },
    KindDef {
        killer_announced: true,
        priority: PriorityOrder::Tower,
        ..building(UnitKind::Tower, TargetClass::Building, true)
    },
    building(UnitKind::Ancient, TargetClass::Building, true),
    KindDef {
        killer_announced: true,
        ..building(UnitKind::Barracks, TargetClass::Barracks, true)
    },
    building(UnitKind::Fountain, TargetClass::Building, true),
    OBSERVER,
    KindDef {
        kind: UnitKind::Courier,
        hit_count: Some(rules::COURIER_HITS),
        target_class: TargetClass::Courier,
        npc: Some("npc_dota_courier"),
        leaves_a_death: false,
        struck_by_area_spells: false,
        death_announced: true,
        killer_announced: true,
        ..PLAIN
    },
    // Dota announces no filler building's fall.
    KindDef {
        death_announced: false,
        ..building(UnitKind::Filler, TargetClass::Building, false)
    },
    // A side teleports to the Outposts it holds [LIQ Outpost].
    KindDef {
        interact: Some(AbilityId::CAPTURE),
        npc: Some("npc_dota_watch_tower"),
        ..objective(UnitKind::Outpost, true)
    },
    KindDef {
        interact: Some(AbilityId::LAMP_USE),
        npc: Some("npc_dota_lantern"),
        ..objective(UnitKind::Watcher, false)
    },
    KindDef {
        npc: Some("npc_dota_xp_fountain"),
        selectable: false,
        walkable: true,
        ..objective(UnitKind::Shrine, false)
    },
    KindDef {
        npc: Some("npc_dota_lotus_pool"),
        selectable: false,
        ..objective(UnitKind::LotusPool, false)
    },
    KindDef {
        kind: UnitKind::Roshan,

        attack_class: AttackClass::Hero,
        // Build 6997: a lane creep's attack of 100 takes 100 off a Roshan of no armor, a
        // ranged one's 150, as off any plain body, and not the 75 and 50 a hero's body takes.
        defense_class: AttackClass::Plain,
        neutral: true,
        creep: true,
        death_announced: true,
        breaks_regen: true,
        ..PLAIN
    },
    KindDef {
        kind: UnitKind::Banner,
        hit_count: crate::BANNERS[0].hit_count,

        npc: Some("npc_dota_unit_roshans_banner"),
        fixed: true,
        leaves_a_death: false,
        target_class: TargetClass::Ward,
        struck_by_area_spells: false,
        surely_struck: true,
        ..PLAIN
    },
    // A click on a Twin Gate channels the warp [LIQ Twin Gate: "Right-click
    // the Twin Gate to initiate channeling"].
    KindDef {
        interact: Some(AbilityId::TWIN_GATE_WARP),
        npc: Some("npc_dota_unit_twin_gate"),
        ..objective(UnitKind::TwinGate, false)
    },
    KindDef {
        kind: UnitKind::Tormentor,
        npc: Some("npc_dota_miniboss"),
        neutral: true,
        creep: true,
        fixed: true,
        leaves_a_death: false,
        death_announced: true,
        ..PLAIN
    },
    KindDef {
        kind: UnitKind::WardSentry,
        ..OBSERVER
    },
    KindDef {
        kind: UnitKind::WardCombat,
        hit_count: None,
        deny_below_pct: None,
        ..OBSERVER
    },
    KindDef {
        kind: UnitKind::CreepHero,
        ..PLAIN
    },
    KindDef {
        kind: UnitKind::Summon,
        creep: true,
        ..PLAIN
    },
    KindDef {
        kind: UnitKind::TargetDummy,
        minimum_health_bp: 5_000,
        npc: Some("npc_dota_hero_target_dummy"),
        attack_class: AttackClass::Hero,
        defense_class: AttackClass::Hero,
        target_class: TargetClass::Hero,
        leaves_a_death: false,
        ..PLAIN
    },
];

const _: () = {
    let mut at = 0;
    while at < UNIT_KINDS.len() {
        assert!(row(UNIT_KINDS[at].kind) == at);
        at += 1;
    }
};

/// The public fall rule. Unseated hero bodies have the same audience as ordinary units.
pub fn announced_fall(kind: UnitKind, seated_hero: bool) -> Option<&'static KindDef> {
    let def = kind_def(kind);
    (def.death_announced && (kind != UnitKind::Hero || seated_hero)).then_some(def)
}

/// Whether a unit of `kind` at `hp`/`max_hp` is below its deny health threshold.
pub const fn is_deniable(kind: UnitKind, hp: i32, max_hp: i32) -> bool {
    match kind_def(kind).deny_below_pct {
        Some(share) => (hp as i64) * 100 < (max_hp as i64) * (share as i64),
        None => false,
    }
}

/// The row of a kind in [`UNIT_KINDS`]. Spelled out so that a new kind fails
/// to compile here until it has its row.
const fn row(kind: UnitKind) -> usize {
    match kind {
        UnitKind::Hero
        | UnitKind::CreepMelee
        | UnitKind::CreepFlagbearer
        | UnitKind::CreepRanged
        | UnitKind::CreepSiege
        | UnitKind::CreepNeutral
        | UnitKind::Tower
        | UnitKind::Ancient
        | UnitKind::Barracks
        | UnitKind::Fountain
        | UnitKind::Ward
        | UnitKind::Courier
        | UnitKind::Filler
        | UnitKind::Outpost
        | UnitKind::Watcher
        | UnitKind::Shrine
        | UnitKind::LotusPool
        | UnitKind::Roshan
        | UnitKind::Banner
        | UnitKind::TwinGate
        | UnitKind::Tormentor
        | UnitKind::WardSentry
        | UnitKind::WardCombat
        | UnitKind::CreepHero
        | UnitKind::Summon
        | UnitKind::TargetDummy => kind as usize,
    }
}

/// What a kind of unit is.
#[inline]
pub const fn kind_def(kind: UnitKind) -> &'static KindDef {
    &UNIT_KINDS[row(kind)]
}

/// How a unit's attack missile looks: Dota's `ProjectileModel` of its kind,
/// a hero's by its `hero` (an illusion's by the hero it copies) and a
/// neutral's by its `neutral`; none for a unit that throws none.
pub fn projectile_model(
    kind: UnitKind,
    hero: Option<HeroId>,
    neutral: Option<NeutralId>,
) -> Option<ProjectileModel> {
    Some(match kind {
        UnitKind::CreepRanged => ProjectileModel::RangedCreep,
        UnitKind::CreepSiege => ProjectileModel::SiegeCreep,
        UnitKind::Tower => ProjectileModel::Tower,
        UnitKind::Fountain => ProjectileModel::Fountain,
        UnitKind::Hero => ProjectileModel::Hero(hero?),
        UnitKind::CreepNeutral => ProjectileModel::Neutral(neutral?),
        _ => return None,
    })
}

#[cfg(test)]
mod hit_seam_tests {
    use super::*;

    fn body(kind: UnitKind, illusion: bool, real_hero_creep: bool) -> Body {
        Body {
            kind,
            illusion,
            real_hero_creep,
        }
    }

    #[test]
    fn bear_is_real_hero_golem_is_considered_and_illusion_is_shaped_only() {
        let hero = body(UnitKind::Hero, false, false);
        let illusion = body(UnitKind::Hero, true, false);
        let bear = body(UnitKind::CreepHero, false, true);
        let golem = body(UnitKind::CreepHero, false, false);
        let creep = body(UnitKind::CreepMelee, false, false);

        assert_eq!(
            [
                is_hero(hero, HeroTest::Real),
                is_hero(hero, HeroTest::Considered),
                is_hero(hero, HeroTest::Shaped),
            ],
            [true, true, true]
        );
        assert_eq!(
            [
                is_hero(illusion, HeroTest::Real),
                is_hero(illusion, HeroTest::Considered),
                is_hero(illusion, HeroTest::Shaped),
            ],
            [false, false, true]
        );
        assert_eq!(
            [
                is_hero(bear, HeroTest::Real),
                is_hero(bear, HeroTest::Considered),
                is_hero(bear, HeroTest::Shaped),
            ],
            [true, true, false]
        );
        assert_eq!(
            [
                is_hero(golem, HeroTest::Real),
                is_hero(golem, HeroTest::Considered),
                is_hero(golem, HeroTest::Shaped),
            ],
            [false, true, false]
        );
        assert_eq!(
            [
                is_hero(creep, HeroTest::Real),
                is_hero(creep, HeroTest::Considered),
                is_hero(creep, HeroTest::Shaped),
            ],
            [false, false, false]
        );
    }

    #[test]
    fn credit_and_fall_preserve_explicit_attribution_and_rebirth_kind() {
        assert_eq!(
            Credit::Ability(AbilityId::MIST_COIL).inflictor(),
            Some(Inflictor::Ability(AbilityId::MIST_COIL))
        );
        assert_eq!(
            Credit::Item(ItemId::HEART).inflictor(),
            Some(Inflictor::Item(ItemId::HEART))
        );
        assert_eq!(
            Credit::MapRule(dotaoss_proto::MapRuleSource::FountainAura).inflictor(),
            Some(Inflictor::MapRule(
                dotaoss_proto::MapRuleSource::FountainAura
            ))
        );
        assert_eq!(
            Credit::from_inflictor(Inflictor::MapRule(dotaoss_proto::MapRuleSource::Fortified)),
            Credit::MapRule(dotaoss_proto::MapRuleSource::Fortified)
        );
        assert_eq!(Credit::Attack.inflictor(), None);
        assert_eq!(Credit::Body.inflictor(), None);
        assert_eq!(Credit::World.inflictor(), None);
        assert_eq!(Credit::from_option(None, Credit::Attack), Credit::Attack);
        assert_eq!(
            Credit::from_option(
                Some(Inflictor::Ability(AbilityId::MIST_COIL)),
                Credit::World
            ),
            Credit::Ability(AbilityId::MIST_COIL)
        );
        assert_ne!(AttackForm::Missile, AttackForm::Counted);
        assert_ne!(
            Fall::Reincarnating(Rebirth::Aegis),
            Fall::Reincarnating(Rebirth::Spell)
        );
        assert_ne!(Fall::Death, Fall::Reincarnating(Rebirth::Aegis));
    }
}
