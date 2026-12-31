//! Every ability a hero may carry: what it is called, how it is aimed, and
//! what it asks for. What it does is the server's: it keeps a hook table
//! with one row to each entry here.

use dotaoss_proto::{AbilityId, Aim, UnitKind};

use crate::heroes::REGISTERED_HEROES;
use crate::{Aura, Behavior, NEUTRAL_ABILITIES, UNIT_KINDS, objective, rules};

/// The functional role of a courier ability slot so clients can bind courier commands and icons
/// without hard-coding ability identifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CourierAbilityRole {
    /// Return to base and put carried cargo back in the owner's stash (`courier_return_to_base`).
    ReturnToBase,
    /// Move to the team's secret shop (`courier_go_to_secretshop`).
    GoToSecretShop,
    /// Put carried cargo back in the stash (`courier_return_stash_items`).
    ReturnStash,
    /// Retrieve items from the owner's stash (`courier_take_stash_items`).
    TakeStash,
    /// Deliver carried cargo to the owner (`courier_transfer_items`).
    Deliver,
    /// Speed burst (`courier_burst`).
    SpeedBurst,
    /// Invulnerability shield (`courier_shield`).
    Shield,
    /// Toggle automatic delivery (`courier_autodeliver`).
    AutoDeliver,
    /// Retrieve from stash and deliver to owner (`courier_take_stash_and_transfer_items`).
    RetrieveAndDeliver,
    /// Transfer carried items to another allied hero (`courier_transfer_items_to_other_player`).
    TransferToOther,
}

/// Whether an ability reaches an enemy that is spell immune: its
/// `SpellImmunityType` in Dota's ability files, and the extra protection
/// couriers have against a few that pierce (Liquipedia, Courier, "Pierce
/// Spell Immunity, affect ancient creeps, but can't affect courier").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pierces {
    /// `SPELL_IMMUNITY_ENEMIES_NO`: it passes a spell-immune enemy by.
    No,
    /// `SPELL_IMMUNITY_ENEMIES_YES`: it reaches one all the same.
    Yes,
    /// `SPELL_IMMUNITY_ENEMIES_YES`, but a spell-immune courier it does not.
    NotCouriers,
}

impl Pierces {
    /// Whether this spell-immunity piercing policy reaches a spell-immune unit of `kind`.
    pub const fn reaches(self, kind: Option<UnitKind>) -> bool {
        match self {
            Self::No => false,
            Self::Yes => true,
            Self::NotCouriers => !matches!(kind, Some(UnitKind::Courier)),
        }
    }
}

/// Which units an ability aimed at a unit may be aimed at, beyond what
/// [`AbilityDef::at_an_enemy`] asks: Dota's `AbilityUnitTargetType` and
/// `AbilityUnitTargetTeam` where they narrow it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetFilter {
    /// The kinds it may be aimed at, bit `n` the [`UnitKind`] of variant
    /// index `n`. Zero: any kind.
    pub(crate) kinds: u32,
    /// Whether a unit of its caster's own side may be the target.
    pub(crate) own_side: bool,
}

impl TargetFilter {
    /// Any unit at all.
    pub const ANY: TargetFilter = TargetFilter {
        kinds: 0,
        own_side: true,
    };

    /// Dota's `DOTA_UNIT_TARGET_HERO | DOTA_UNIT_TARGET_BASIC` of the other
    /// side: the kinds [`KindDef::struck_by_area_spells`](crate::KindDef)
    /// names, so never a building or a ward.
    pub const ENEMY_HEROES_AND_BASIC: TargetFilter = {
        let mut bits = 0;
        let mut at = 0;
        while at < UNIT_KINDS.len() {
            if UNIT_KINDS[at].struck_by_area_spells
                || UNIT_KINDS[at].kind as u8 == UnitKind::Courier as u8
            {
                bits |= 1 << UNIT_KINDS[at].kind as u32;
            }
            at += 1;
        }
        TargetFilter {
            kinds: bits,
            own_side: false,
        }
    };

    /// Dota's `DOTA_UNIT_TARGET_HERO | DOTA_UNIT_TARGET_BASIC` of either side:
    /// heroes and creeps/couriers, allies or enemies.
    pub const HEROES_AND_BASIC: TargetFilter = TargetFilter {
        own_side: true,
        ..Self::ENEMY_HEROES_AND_BASIC
    };

    /// Units of these kinds, of the caster's own side too when `own_side`.
    pub const fn of(kinds: &[UnitKind], own_side: bool) -> TargetFilter {
        let mut bits = 0;
        let mut at = 0;
        while at < kinds.len() {
            assert!((kinds[at] as u32) < u32::BITS);
            bits |= 1 << kinds[at] as u32;
            at += 1;
        }
        TargetFilter {
            kinds: bits,
            own_side,
        }
    }

    /// Whether it narrows the kinds at all.
    pub const fn any_kind(&self) -> bool {
        self.kinds == 0
    }

    /// Whether a unit of a kind, on the caster's side or not, passes.
    pub const fn takes(&self, kind: UnitKind, own: bool) -> bool {
        (self.any_kind() || self.kinds & (1 << kind as u32) != 0) && (self.own_side || !own)
    }
}

/// Where an otherwise eligible enemy unit-target spell can be absorbed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockTiming {
    Never,
    Cast,
    Impact,
}

/// When Dota's own bar shows an ability that its script reveals later than the hero's spawn,
/// beyond the grant flags that [`AbilityDef::granted_by_scepter`] and `granted_by_shard` carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarRule {
    /// By the ordinary rules: the grant flags, its parent's button, the hero's level.
    Ordinary,
    /// Once the hero holds the upgrade, though the upgrade does not grant the ability: Dota
    /// keeps an innate hidden until then.
    WithUpgrade(crate::HeroUpgrade),
    /// While the unit wears the effect, as a stop or a toggle is shown while it applies.
    WhileEffect(dotaoss_proto::EffectId),
    /// While the unit wears the effect and holds the upgrade (e.g. Scepter Freezing Field Stop).
    WhileEffectWithUpgrade(dotaoss_proto::EffectId, crate::HeroUpgrade),
    /// While the unit wears any of the listed effects, as a stop shown across windup and active phases.
    WhileAnyEffect(&'static [dotaoss_proto::EffectId]),
    /// While the server's live companion state for this sub-ability is active.
    WhileCompanionReady,
    /// Never on its own: the button of its parent takes its place.
    InParentButton,
}

/// What a hostile spell shield does with the cast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReflectPolicy {
    Reflect,
    /// As [`Self::Reflect`], once the spell lands: a spell block met it as it was cast
    /// ([`ShieldPolicy`](crate::ShieldPolicy)) and stops nothing there.
    ReflectLanded,
    /// Echo Shell absorbs the cast without producing a return cast.
    BlockOnly,
    /// Skip reflection. Ordinary spell block still applies.
    Ignore,
}

#[derive(Clone, Copy, Debug)]
pub struct ChannelPolicy {
    pub move_speed_pct: i32,
    pub allows_items: bool,
}

impl ChannelPolicy {
    pub const STATIONARY: Self = Self {
        move_speed_pct: 0,
        allows_items: false,
    };
}

/// Declarative second-press / sub-ability recast metadata on an ability row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recast {
    /// No second-press recast behavior.
    None,
    /// Pressing the companion or recast button invokes `AbilityId` while active.
    SubAbility(AbilityId),
    /// Pressing the same button again stops or releases the active effect.
    StopSelf,
}

/// How far a cast reaches at each level, as its script gives it.
#[derive(Clone, Copy, Debug)]
pub enum CastRange {
    /// Reaches as far as [`AbilityDef::range`] and the upgrades the caster holds say.
    Base,
    /// The list, the last level held past its end.
    Levels(&'static [i32]),
    /// The list read with Edda's half-step at its extra level.
    EddaLevels(&'static [i32]),
    /// A typed value with the caster's bonuses.
    Value(&'static crate::Lv),
}

/// One entry of the ability list.
#[derive(Clone, Copy, Debug)]
pub struct AbilityDef {
    /// The id it answers to on the wire: its line of the protocol's id
    /// registry, which [`ABILITIES`] places it at.
    pub id: AbilityId,
    /// Dota's internal name of the ability, its line of the id registry:
    /// what every data file and asset knows it by.
    pub key: &'static str,
    /// How it is aimed.
    pub aim: Aim,
    pub behavior: Behavior,
    /// The replay converter reads these two public fields from the base catalogue.
    pub alt_cast: bool,
    pub point_or_unit: bool,
    /// Levels it may reach.
    pub max_level: u8,
    /// Whether it works on its own and is never cast.
    pub passive: bool,
    /// Whether it is the ultimate, which waits on higher hero levels.
    pub ultimate: bool,
    /// Whether what it is aimed at has to be something its caster fights.
    pub at_an_enemy: bool,
    /// Whether this spell can begin despite a stun or silence.
    pub cast_while_stunned: bool,
    /// Modifiers placed on its caster while its effect travels, with their tick limits.
    pub caster_modifiers: &'static [(crate::ModifierKind, u32)],
    /// Mana each level costs.
    pub mana: &'static [i32],
    /// Ticks between casts, by level.
    pub cooldown: &'static [u32],
    /// Milliseconds between casts, by level, when read directly from [`AbilityData::cooldown`](crate::AbilityData::cooldown).
    pub cooldown_ms: &'static [crate::Ms],
    /// How far it reaches, in world units. Zero for one that reaches nowhere.
    pub range: i32,
    /// How far a cast reaches at each level, where the script says so.
    pub cast_range: CastRange,
    /// Milliseconds of cast point. Zero: the effect lands in the same tick.
    pub point: u32,
    /// Milliseconds of animation after. Zero: the body is not held.
    pub backswing: u32,
    /// Ticks it runs on after the cast. Zero: over at once.
    pub duration: u32,
    pub channel: ChannelPolicy,
    /// The target's status resistance shortens this channel.
    pub resisted_channel: bool,
    /// Whether it reaches an enemy that is spell immune.
    pub pierces: Pierces,
    /// Whether it is an innate ability (`Innate = 1`).
    pub innate: bool,
    /// Whether Break suspends its passive effect (`IsBreakable = 1`).
    pub breakable: bool,
    /// Its primary damage kind (`AbilityUnitDamageType`), when stated.
    pub damage: Option<dotaoss_proto::DamageKind>,
    /// How its modifiers are dispelled (`SpellDispellableType`), when stated.
    pub dispel: crate::Dispel,
    /// What its passive hands out to the units standing near its carrier:
    /// Dota's `DOTA_ABILITY_BEHAVIOR_AURA`. Absent for one that hands out
    /// nothing.
    pub aura: Option<Aura>,
    /// The level of its bearer from which it holds its one level, which no
    /// point ever buys: Dota's courier abilities, opening with the
    /// courier's level (Liquipedia, Courier: Speed Burst "Requires hero
    /// level 10"). Absent for one a point learns.
    pub granted_at: Option<u8>,
    /// Whether the entry is retired: its id keeps its place, but nothing
    /// carries it and the wire never names it again.
    pub retired: bool,
    /// Dota's initial `DOTA_ABILITY_BEHAVIOR_HIDDEN` flag. Upgrade grants and
    /// contextual commands may reveal the ability at runtime. An
    /// order at a unit whose kind names it as its
    /// [`interact`](crate::KindDef::interact) casts it.
    pub hidden: bool,
    pub block: BlockTiming,
    pub reflect: ReflectPolicy,
    /// Which units it may be aimed at.
    pub targets: TargetFilter,
    /// Whether debuff immunity makes a unit on either team ineligible for this cast.
    pub refuses_debuff_immune: bool,
    /// A manual order uses the attack windup and releases this ability with the swing.
    pub attack_windup: bool,
    /// Whether a caster with no mana at all casts it for nothing, as Dota's
    /// Twin Gates let "units without mana" through free (7.35).
    pub free_without_mana: bool,
    /// Whether every unit a seat drives holds it, its courier too, and not
    /// its hero alone: one of the [`hidden`](Self::hidden) abilities of the
    /// map's objectives that Dota gives every unit.
    pub every_unit: bool,
    /// Whether its channel is a teleport: Dota's Teleport Classification
    /// (7.37), which the "Teleports Require Hold/Stop to Cancel" setting
    /// goes by.
    pub teleport: bool,
    /// Whether a cast of it charges the enemy Magic Sticks about its caster:
    /// Dota's `ProcsMagicStick`, which most abilities do.
    pub procs_magic_stick: bool,
    /// Functional role when this is a courier ability.
    pub courier_role: Option<CourierAbilityRole>,
    /// Whether this ability is unlocked at level 1 by Aghanim's Shard (`IsGrantedByShard = 1`).
    pub granted_by_shard: bool,
    /// Whether this ability is unlocked at level 1 by Aghanim's Scepter (`IsGrantedByScepter = 1`).
    pub granted_by_scepter: bool,
    /// When the bar shows it, apart from the two grants above.
    pub bar: BarRule,
    /// Declarative second-press / sub-ability recast rule.
    pub recast: Recast,
    /// Maximum charges per level for charge-based abilities, when configured on the definition.
    pub max_charges: &'static [u8],
    /// Ticks to restore one charge per level for charge-based abilities, when configured.
    pub charge_restore_time: &'static [u32],
    /// Whose units it is aimed at (`AbilityUnitTargetTeam`), when the script says.
    pub target_team: Option<crate::TargetTeam>,
    /// What kinds of unit it is aimed at (`AbilityUnitTargetType`).
    pub target_types: crate::UnitTargets,
    /// What else its aim allows or refuses (`AbilityUnitTargetFlags`).
    pub target_flags: crate::TargetFlags,
    /// Whether Rubick's Spell Steal may take it once it is cast: not an innate of the script
    /// (`Innate = 1`, read before Ability Draft's overrides), and not a spell whose kit state
    /// outlives the steal (orbs, Invoke, Morph, Meepo's clones, stances, the bear, doubles).
    pub stealable: bool,
    /// Keeps this ability on its own cooldown/charge pool instead of sharing a sibling ability's
    /// Scepter charge pool (used when hero upgrades grant independent cooldowns).
    pub independent_charges: bool,
    /// Unit states granted to the caster while winding up this ability's cast point.
    pub windup_states: crate::State,
    /// Companion or summon ability whose cast/channel hooks delegate to another ability's hooks.
    pub delegates_hooks_to: Option<AbilityId>,
}

/// Nothing at all, so an entry names only what sets it apart.
/// Its id is no id: [`ABILITIES`] refuses an entry that names none.
pub(crate) const BARE_ABILITY: AbilityDef = AbilityDef {
    id: AbilityId(u16::MAX),
    key: "",

    aim: Aim::Own,
    behavior: Behavior::NONE,
    alt_cast: false,
    point_or_unit: false,
    max_level: 0,
    passive: true,
    ultimate: false,
    at_an_enemy: false,
    cast_while_stunned: false,
    caster_modifiers: &[],
    mana: &[],
    cooldown: &[],
    cooldown_ms: &[],
    range: 0,
    cast_range: CastRange::Base,
    point: 0,
    backswing: 0,
    duration: 0,
    channel: ChannelPolicy::STATIONARY,
    resisted_channel: false,
    pierces: Pierces::No,
    innate: false,
    breakable: false,
    damage: None,
    dispel: crate::Dispel::Unstated,
    aura: None,
    granted_at: None,
    retired: false,
    hidden: false,
    block: BlockTiming::Never,
    reflect: ReflectPolicy::Reflect,
    targets: TargetFilter::ANY,
    refuses_debuff_immune: false,
    attack_windup: false,
    free_without_mana: false,
    every_unit: false,
    teleport: false,
    procs_magic_stick: true,
    courier_role: None,
    granted_by_shard: false,
    granted_by_scepter: false,
    bar: BarRule::Ordinary,
    recast: Recast::None,
    max_charges: &[],
    charge_restore_time: &[],
    target_team: None,
    target_types: crate::UnitTargets::NONE,
    target_flags: crate::TargetFlags::NONE,
    stealable: true,
    independent_charges: false,
    windup_states: crate::State::NONE,
    delegates_hooks_to: None,
};

/// A courier's ability: one level, cast for no mana, held from its owner's
/// first level.
const fn courier(
    id: AbilityId,
    key: &'static str,
    cooldown: &'static [u32],
    role: CourierAbilityRole,
) -> AbilityDef {
    AbilityDef {
        id,
        key,

        max_level: 1,
        passive: false,
        mana: &[0],
        cooldown,
        granted_at: Some(1),
        courier_role: Some(role),
        ..BARE_ABILITY
    }
}

const fn hero_ability_count() -> usize {
    let mut count = 0;
    let mut at = 0;
    while at < REGISTERED_HEROES.len() {
        count += REGISTERED_HEROES[at].abilities.len();
        at += 1;
    }
    count
}

/// How many abilities the game has: every table indexed by [`AbilityId`] is
/// this long.
pub const ABILITY_COUNT: usize = SYSTEM_ABILITIES.len()
    + hero_ability_count()
    + NEUTRAL_ABILITIES.len()
    + REPLAY_ABILITY_IDS.len();

/// Every ability, indexed by [`AbilityId`]: each entry placed at the id it
/// carries, the heroes', the couriers' and the neutrals' alike. Replay-only
/// ids reserve unavailable slots so their existing ids can gain gameplay.
#[allow(clippy::large_const_arrays)]
pub const ABILITIES: [AbilityDef; ABILITY_COUNT] = {
    let mut every = [BARE_ABILITY; ABILITY_COUNT];
    let mut placed = [false; ABILITY_COUNT];
    let mut at = 0;
    while at < SYSTEM_ABILITIES.len() {
        let def = SYSTEM_ABILITIES[at];
        let id = def.id.0 as usize;
        assert!(id < ABILITY_COUNT, "an ability id runs past the table");
        assert!(!placed[id], "two abilities share an id");
        assert!(!def.key.is_empty(), "an ability has no key");
        placed[id] = true;
        every[id] = def.finalized();
        at += 1;
    }
    let mut hero = 0;
    while hero < REGISTERED_HEROES.len() {
        let abilities = REGISTERED_HEROES[hero].abilities;
        let mut slot = 0;
        while slot < abilities.len() {
            let def = abilities[slot];
            let id = def.id.0 as usize;
            assert!(id < ABILITY_COUNT, "an ability id runs past the table");
            assert!(!placed[id], "two abilities share an id");
            assert!(!def.key.is_empty(), "an ability has no key");
            placed[id] = true;
            every[id] = def.finalized();
            slot += 1;
        }
        hero += 1;
    }
    let mut neutral = 0;
    while neutral < NEUTRAL_ABILITIES.len() {
        let def = NEUTRAL_ABILITIES[neutral].def;
        let id = def.id.0 as usize;
        assert!(id < ABILITY_COUNT, "an ability id runs past the table");
        assert!(!placed[id], "two abilities share an id");
        assert!(!def.key.is_empty(), "an ability has no key");
        placed[id] = true;
        every[id] = def.finalized();
        neutral += 1;
    }
    let mut replay = 0;
    while replay < REPLAY_ABILITY_IDS.len() {
        let id = REPLAY_ABILITY_IDS[replay].0;
        assert!(
            !placed[id.0 as usize],
            "replay ability also has a gameplay row"
        );
        placed[id.0 as usize] = true;
        every[id.0 as usize] = AbilityDef {
            id,
            retired: true,
            ..BARE_ABILITY
        };
        replay += 1;
    }
    every
};

/// Active Purge ability carried by Book of the Dead's Demonic Archer (`necronomicon_archer_purge`).
pub const NECRONOMICON_ARCHER_PURGE: AbilityId = AbilityId(927);

/// Registered Source 2 abilities whose execution the simulator does not implement.
pub const REPLAY_ABILITY_IDS: [(AbilityId, &str); 13] = [
    (AbilityId(909), "abyssal_underlord_portal_warp"),
    (AbilityId(912), "beastmaster_boar_poison"),
    (AbilityId(914), "beastmaster_hawk_dive"),
    (AbilityId(915), "item_dust"),
    (AbilityId(916), "item_seeds_of_serenity"),
    (AbilityId(917), "item_essence_distiller"),
    (AbilityId(918), "item_meteor_hammer"),
    (AbilityId(919), "item_gem"),
    (AbilityId(920), "warlock_imp_explode"),
    (AbilityId(921), "grimstroke_return"),
    (AbilityId(922), "jakiro_ice_path_detonate"),
    (AbilityId(923), "sniper_take_aim_stop"),
    (AbilityId(924), "templar_assassin_self_trap"),
];

/// The non-hero abilities: objectives, couriers, and retired placeholders.
const SYSTEM_ABILITIES: &[AbilityDef] = &[
    objective::CAPTURE,
    objective::LAMP_USE,
    objective::TWIN_GATE_WARP,
    objective::MINIBOSS_UNYIELDING_SHIELD_DEF,
    objective::MINIBOSS_REFLECT_DEF,
    objective::MINIBOSS_RADIANCE_DEF,
    objective::MINIBOSS_ALLEVIATION_DEF,
    // Burst and Shield are Dota's DOTA_ABILITY_BEHAVIOR_IMMEDIATE
    // (`courier_burst`, `courier_shield`): they break off nothing.
    AbilityDef {
        behavior: Behavior::IMMEDIATE,
        granted_at: Some(rules::COURIER_BURST_LEVEL),
        ..courier(
            AbilityId::BURST,
            "courier_burst",
            &[rules::COURIER_BURST_COOLDOWN],
            CourierAbilityRole::SpeedBurst,
        )
    },
    courier(
        AbilityId::RETURN_ITEMS,
        "courier_return_to_base",
        &[0],
        CourierAbilityRole::ReturnToBase,
    ),
    courier(
        AbilityId::TAKE_STASH,
        "courier_take_stash_items",
        &[0],
        CourierAbilityRole::TakeStash,
    ),
    courier(
        AbilityId::DELIVER,
        "courier_transfer_items",
        &[0],
        CourierAbilityRole::Deliver,
    ),
    AbilityDef {
        behavior: Behavior::IMMEDIATE,
        granted_at: Some(rules::COURIER_SHIELD_LEVEL),
        ..courier(
            AbilityId::SHIELD,
            "courier_shield",
            &[rules::COURIER_SHIELD_COOLDOWN],
            CourierAbilityRole::Shield,
        )
    },
    // Additional courier abilities reserved on wire for M09B (`COUR-07`).
    courier(
        AbilityId::COURIER_GO_TO_SECRET_SHOP,
        "courier_go_to_secretshop",
        &[0],
        CourierAbilityRole::GoToSecretShop,
    ),
    AbilityDef {
        behavior: Behavior::NO_TARGET
            .and(Behavior::TOGGLE)
            .and(Behavior::AUTOCAST)
            .and(Behavior::IMMEDIATE)
            .and(Behavior::IGNORE_SILENCE)
            .and(Behavior::IGNORE_BACKSWING),
        ..courier(
            AbilityId::COURIER_AUTODELIVER,
            "courier_autodeliver",
            &[0],
            CourierAbilityRole::AutoDeliver,
        )
    },
    courier(
        AbilityId::COURIER_TAKE_STASH_AND_TRANSFER,
        "courier_take_stash_and_transfer_items",
        &[0],
        CourierAbilityRole::RetrieveAndDeliver,
    ),
    courier(
        AbilityId::COURIER_RETURN_STASH,
        "courier_return_stash_items",
        &[0],
        CourierAbilityRole::ReturnStash,
    ),
    AbilityDef {
        aim: Aim::Unit,
        hidden: true,
        at_an_enemy: false,
        target_team: Some(crate::TargetTeam::Friendly),
        targets: TargetFilter::of(&[UnitKind::Hero], true),
        range: 0,
        behavior: Behavior::UNIT_TARGET
            .and(Behavior::IGNORE_SILENCE)
            .and(Behavior::IGNORE_BACKSWING)
            .and(Behavior::IGNORE_CAST_ANGLE)
            .and(Behavior::UNRESTRICTED),
        ..courier(
            AbilityId::COURIER_TRANSFER_TO_OTHER,
            "courier_transfer_items_to_other_player",
            &[0],
            CourierAbilityRole::TransferToOther,
        )
    },
    // Book of the Dead Demonic Archer active Purge (600 range, 0.3s cast point,
    // 15s cooldown, 4s decaying slow, basic enemy dispel).
    AbilityDef {
        id: NECRONOMICON_ARCHER_PURGE,
        key: "necronomicon_archer_purge",
        max_level: 3,
        passive: false,
        aim: Aim::Unit,
        point: 300,
        backswing: 500,
        cooldown: &[rules::dota_ticks(rules::seconds(15)); 3],
        mana: &[0, 0, 0],
        range: 600,
        at_an_enemy: true,
        targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
        block: BlockTiming::Cast,
        behavior: Behavior::UNIT_TARGET,
        ..BARE_ABILITY
    },
    // Book of the Dead Demonic Warrior passive Last Will death retaliation.
    AbilityDef {
        id: AbilityId::NECRONOMICON_WARRIOR_LAST_WILL,
        key: "necronomicon_warrior_last_will",
        max_level: 3,
        passive: true,
        breakable: true,
        damage: Some(dotaoss_proto::DamageKind::Magical),
        behavior: Behavior::PASSIVE,
        ..BARE_ABILITY
    },
    // Book of the Dead Demonic Warrior passive Mana Break.
    AbilityDef {
        id: AbilityId::NECRONOMICON_WARRIOR_MANA_BURN,
        key: "necronomicon_warrior_mana_burn",
        max_level: 3,
        passive: true,
        breakable: true,
        damage: Some(dotaoss_proto::DamageKind::Physical),
        behavior: Behavior::PASSIVE,
        ..BARE_ABILITY
    },
    // Book of the Dead Demonic Archer passive movement speed aura.
    AbilityDef {
        id: AbilityId::NECRONOMICON_ARCHER_AOE,
        key: "necronomicon_archer_aoe",
        max_level: 3,
        passive: true,
        breakable: true,
        behavior: Behavior::PASSIVE,
        ..BARE_ABILITY
    },
    // Lane melee and flagbearer creep passive (-25% attack damage dealt to heroes; `creep_irresolute`).
    AbilityDef {
        id: AbilityId::CREEP_IRRESOLUTE,
        key: "creep_irresolute",
        max_level: 1,
        passive: true,
        behavior: Behavior::PASSIVE,
        ..BARE_ABILITY
    },
    // Flagbearer lane creep Inspiration Aura ability (`flagbearer_creep_aura_effect`).
    AbilityDef {
        id: AbilityId::FLAGBEARER_CREEP_AURA_EFFECT,
        key: "flagbearer_creep_aura_effect",
        max_level: 1,
        passive: true,
        breakable: true,
        behavior: Behavior::PASSIVE,
        ..BARE_ABILITY
    },
    // Siege lane creep passive (`creep_siege`).
    AbilityDef {
        id: AbilityId::CREEP_SIEGE,
        key: "creep_siege",
        max_level: 1,
        passive: true,
        behavior: Behavior::PASSIVE,
        ..BARE_ABILITY
    },
    // Retired: a Blood Grenade in flight named a pseudo-ability; it names
    // its item now. Its id is never handed out again.
    AbilityDef {
        id: AbilityId(16),
        key: "bota_throw_grenade",

        retired: true,
        ..BARE_ABILITY
    },
    AbilityDef {
        id: AbilityId(97),
        key: "bota_kobold_steal_weapon",
        retired: true,
        ..BARE_ABILITY
    },
    AbilityDef {
        id: AbilityId(98),
        key: "bota_odobenus_snowball_shot",
        retired: true,
        ..BARE_ABILITY
    },
    AbilityDef {
        id: AbilityId(99),
        key: "bota_black_dragon_searing_swoop",
        retired: true,
        ..BARE_ABILITY
    },
];

const _: () = {
    let mut at = 0;
    while at < ABILITIES.len() {
        let def = &ABILITIES[at];
        assert!(!def.immediate() || (def.point == 0 && def.backswing == 0 && def.duration == 0));
        assert!(
            !def.ignores_channel() || (def.point == 0 && def.backswing == 0 && def.duration == 0)
        );
        at += 1;
    }
};

/// What one ability is, or nothing if no such ability exists or it is
/// retired.
#[inline]
pub const fn ability_def(id: AbilityId) -> Option<&'static AbilityDef> {
    let AbilityId(raw) = id;
    let idx = raw as usize;
    if idx < ABILITIES.len() && !ABILITIES[idx].retired {
        Some(&ABILITIES[idx])
    } else {
        None
    }
}

/// Functional courier role of `id`, or `None` for non-courier abilities.
#[must_use]
#[inline]
pub fn courier_ability_role(id: AbilityId) -> Option<CourierAbilityRole> {
    ability_def(id).and_then(|def| def.courier_role)
}

/// What one cast costs at a level.
///
/// Zero for a slot that holds nothing castable.
#[inline]
pub fn ability_mana_cost(id: AbilityId, level: u8) -> i32 {
    ability_def(id).map_or(0, |def| pick(def.mana, level))
}

/// What one cast puts on the clock at a level.
#[inline]
pub fn ability_cooldown(id: AbilityId, level: u8) -> u32 {
    ability_def(id).map_or(0, |def| {
        if !def.cooldown.is_empty() {
            pick(def.cooldown, level)
        } else if !def.cooldown_ms.is_empty() {
            let idx = usize::from(level.max(1) - 1).min(def.cooldown_ms.len() - 1);
            def.cooldown_ms[idx].ticks()
        } else {
            0
        }
    })
}

pub use dotaoss_data::{EDDA_RANKS, edda_value};

/// How many ranks the cooldown table of an ability holds, for [`edda_value`].
#[inline]
pub fn ability_cooldown_ranks(id: AbilityId) -> usize {
    ability_def(id).map_or(0, |def| def.cooldown.len().max(def.cooldown_ms.len()))
}

/// How far a cast reaches at a level (from one), as its script gives it: what the caster's
/// upgrades and talents add is the world's to know.
#[inline]
pub fn ability_cast_range(id: AbilityId, level: u8) -> i32 {
    ability_def(id).map_or(0, |def| {
        let rank = usize::from(level.max(1) - 1);
        match def.cast_range {
            CastRange::Base => def.range,
            CastRange::Levels(ranges) => ranges[rank.min(ranges.len() - 1)],
            CastRange::EddaLevels(ranges) => ability_rank_value(ranges, rank),
            CastRange::Value(value) => value.at(rank).int(),
        }
    })
}

/// Extra motion buffer permitted while a unit-targeted cast completes its windup.
#[inline]
pub fn ability_cast_range_buffer(id: AbilityId) -> i32 {
    ability_def(id)
        .and_then(|def| crate::ability_data(def.key))
        .map(|data| data.cast_range_buffer)
        .filter(|&buffer| buffer > 0)
        .unwrap_or(rules::CAST_RANGE_MOTION_BUFFER)
}

/// Read a numeric ability table at a zero-based rank, including Edda's extra rank.
pub fn ability_rank_value<T>(values: &[T], level: usize) -> T
where
    T: Copy + Default + Into<i64> + TryFrom<i64>,
{
    let at = |rank| {
        values
            .get(rank)
            .or_else(|| values.last())
            .copied()
            .unwrap_or_default()
    };
    T::try_from(edda_value(values.len(), level, |rank| at(rank).into())).unwrap_or_else(|_| {
        if at(3).into() < at(2).into() {
            T::default()
        } else {
            at(3)
        }
    })
}

/// The entry of a per-level table for a level, the last one standing for
/// everything past it.
#[inline]
fn pick<T: Copy + Default>(table: &[T], level: u8) -> T {
    let level = usize::from(level.max(1) - 1);
    table
        .get(level)
        .copied()
        .unwrap_or_else(|| table.last().copied().unwrap_or_default())
}

/// The ability whose level a whole group of slots stands at.
///
/// The three razes are one skill worn as three slots: a point into any of
/// them levels all three, and the group costs points as one ability. Every
/// other learnable ability is a group of itself.
pub fn learn_group(id: AbilityId) -> AbilityId {
    match id {
        AbilityId::ICARUS_DIVE_STOP => AbilityId::ICARUS_DIVE,
        AbilityId::LAUNCH_FIRE_SPIRIT => AbilityId::FIRE_SPIRITS,
        AbilityId::SUN_RAY_STOP => AbilityId::SUN_RAY,
        AbilityId::GYROSHELL_STOP => AbilityId::GYROSHELL,
        AbilityId::ROLLUP_STOP => AbilityId::ROLLUP,
        AbilityId::RAZE_MID | AbilityId::RAZE_FAR => AbilityId::RAZE_NEAR,
        AbilityId::FREEZING_FIELD_STOP => AbilityId::FREEZING_FIELD,
        AbilityId::NOTHL_PROJECTION_END => AbilityId::NOTHL_PROJECTION,
        AbilityId::LIQUID_ICE => AbilityId::LIQUID_FIRE,
        AbilityId::TINY_TOSS_TREE => AbilityId::TINY_TREE_GRAB,
        AbilityId::HOODWINK_SHARPSHOOTER_RELEASE => AbilityId::HOODWINK_SHARPSHOOTER,
        AbilityId::BEDLAM => AbilityId::TERRORIZE,
        AbilityId::RETURN_CHAKRAM => AbilityId::CHAKRAM,
        AbilityId::TIME_LAPSE_ALLY => AbilityId::TIME_LAPSE,
        AbilityId::SHADOW_POISON_RELEASE => AbilityId::SHADOW_POISON,
        AbilityId::PSIONIC_TRAP_SPRING => AbilityId::PSIONIC_TRAP,
        AbilityId::ETHEREAL_JAUNT => AbilityId::ILLUSORY_ORB,
        AbilityId::REACTIVE_TAZER_STOP => AbilityId::REACTIVE_TAZER,
        AbilityId::KEEN_TELEPORT => AbilityId::REARM,
        AbilityId::ILLUMINATE_END => AbilityId::ILLUMINATE,
        AbilityId::SOLAR_BIND => AbilityId::SPIRIT_FORM,
        AbilityId::MOVE_SPIRIT | AbilityId::RETURN_SPIRIT => AbilityId::ANCESTRAL_SPIRIT,
        AbilityId::FALCON_RUSH => AbilityId::ECHO_SLASH,
        AbilityId::TALON_TOSS => AbilityId::GRAPPLING_CLAW,
        AbilityId::SHODO_SAI | AbilityId::SHODO_SAI_PARRY_CANCEL => AbilityId::KAZURAI_KATANA,
        AbilityId::RAVENS_VEIL => AbilityId::RAPTOR_DANCE,
        AbilityId::ATTRIBUTE_SHIFT_STR => AbilityId::ATTRIBUTE_SHIFT_AGI,
        _ => id,
    }
}

/// Abilities whose script sets its own learn levels (`RequiredLevel`, `LevelsBetweenUpgrades`):
/// `(ability, first level, levels between ranks)`.
const LEARN_SCHEDULES: &[(AbilityId, u8, u8)] = &[crate::heroes::meepo::DIVIDED_WE_STAND_LEARNING];

/// Abilities whose holder fields clone bodies of its own hero: heroes of its seat that are no
/// illusions and hold the ability as the main does (Divided We Stand's Meepos, Arc Warden's
/// Tempest Double, Dazzle's Nothl Projection soul).
const CLONE_BODY_ABILITIES: &[AbilityId] = &[
    AbilityId::DIVIDED_WE_STAND,
    AbilityId::TEMPEST_DOUBLE,
    AbilityId::NOTHL_PROJECTION,
];

/// Whether a hero holding `id` may stand beside clone bodies of itself, so a seat's view may
/// show more than one of its hero.
pub fn fields_clone_bodies(id: AbilityId) -> bool {
    CLONE_BODY_ABILITIES.contains(&learn_group(id))
}

/// How many numbered options the Aghanim's Scepter and Shard of a hero holding `id` each offer to
/// choose from (`ScepterUpgradeID`, `ShardUpgradeID`), zero for a hero whose upgrades offer none.
/// Until a hero chooses, the upgrade has no effect on it.
pub fn numbered_upgrade_options(id: AbilityId) -> u8 {
    match id {
        AbilityId::INVOKE => crate::heroes::invoker::UPGRADE_OPTIONS,
        _ => 0,
    }
}

/// How many numbered options a hero holding `abilities` has to choose from for each of its
/// upgrades: the most any of them offers.
pub fn numbered_upgrade_options_among(abilities: impl IntoIterator<Item = AbilityId>) -> u8 {
    abilities
        .into_iter()
        .map(numbered_upgrade_options)
        .max()
        .unwrap_or(0)
}

/// What refuses a hero the choice of numbered `option` of one Aghanim's upgrade: it does not
/// `held` the upgrade, the upgrade offers no numbered options (`offered` is 0), the hero
/// `chosen` one already (a nonzero option, chosen for good), or `option` is none of those offered.
pub fn upgrade_choice_refusal(
    held: bool,
    offered: u8,
    chosen: u8,
    option: core::num::NonZeroU8,
) -> Result<(), dotaoss_proto::RejectReason> {
    use dotaoss_proto::RejectReason;
    if !held || offered == 0 || chosen != 0 {
        return Err(RejectReason::NoUpgradeToChoose);
    }
    if option.get() > offered {
        return Err(RejectReason::InvalidUpgradeOption);
    }
    Ok(())
}

/// Abilities carried by a non-hero unit whose own bag counts as a hero-grade physical inventory
/// (Lone Druid's Spirit Bear).
const HERO_BAG_NON_HERO_ABILITIES: &[AbilityId] = &[AbilityId::SPIRIT_BEAR_RETURN];

/// Whether a non-hero unit holding `id` carries a hero-grade physical inventory.
pub fn carries_hero_bag(id: AbilityId) -> bool {
    HERO_BAG_NON_HERO_ABILITIES.contains(&id)
}

/// The hero level one more level of an ability waits for.
///
/// A basic one opens on every other level from the first; the ultimate waits
/// on [`rules::ULT_LEVEL_FLOORS`]; one in [`LEARN_SCHEDULES`] keeps its own.
pub fn level_floor(def: &AbilityDef, level: u8) -> u8 {
    if let Some(&(_, first, every)) = LEARN_SCHEDULES.iter().find(|(id, ..)| *id == def.id) {
        return first.saturating_add(level.saturating_mul(every));
    }
    if def.ultimate {
        rules::ULT_LEVEL_FLOORS
            .get(usize::from(level))
            .copied()
            .unwrap_or(u8::MAX)
    } else {
        level.saturating_mul(2).saturating_add(1)
    }
}

impl AbilityDef {
    /// The primary aim includes the two-click interaction even when a plain cast is legal.
    pub(crate) const fn finalized(mut self) -> Self {
        self.behavior = self
            .behavior
            .without(Behavior::PASSIVE.and(Behavior::HIDDEN))
            .and(Behavior::PASSIVE.when(self.passive))
            .and(Behavior::HIDDEN.when(self.hidden));
        if !self.passive {
            self.behavior = self.behavior.and(Behavior::from_aim(self.aim));
        }
        // Dota's code classes Keen Conveyance as a teleport; its script does not say so.
        self.teleport = self.teleport || matches!(self.id, AbilityId::KEEN_TELEPORT);
        // Any spell block met this one before its caster set off for the target: where it lands
        // only an Echo Shell is left to answer it.
        if matches!(
            (self.reflect, self.block),
            (ReflectPolicy::Reflect, BlockTiming::Impact)
        ) && crate::shield::takes_its_caster_to_the_target(self.id)
        {
            self.reflect = ReflectPolicy::ReflectLanded;
        }
        self.with_behavior_flags(Behavior::NONE)
    }

    #[must_use]
    pub const fn with_behavior_flags(mut self, behavior: Behavior) -> Self {
        self.behavior = self.behavior.and(behavior);
        self.alt_cast = self.alt_cast();
        self.point_or_unit = self.point_or_unit();
        if self.immediate() || self.ignores_channel() {
            self.point = 0;
            self.backswing = 0;
            self.duration = 0;
        }
        self
    }

    pub const fn unit_targeted(&self) -> bool {
        self.behavior.has(Behavior::UNIT_TARGET)
            || self.behavior.has(Behavior::OPTIONAL_UNIT_TARGET)
    }

    pub const fn point_or_unit(&self) -> bool {
        self.behavior.has(Behavior::POINT) && self.unit_targeted()
    }

    pub const fn alt_cast(&self) -> bool {
        self.behavior.has(Behavior::AUTOCAST) || self.behavior.has(Behavior::ALT_CASTABLE)
    }

    pub const fn immediate(&self) -> bool {
        self.behavior.has(Behavior::IMMEDIATE)
    }

    pub const fn cast_while_silenced(&self) -> bool {
        self.behavior.has(Behavior::IGNORE_SILENCE)
    }

    pub const fn ignores_channel(&self) -> bool {
        self.behavior.has(Behavior::IGNORE_CHANNEL)
    }

    pub const fn ignores_cast_angle(&self) -> bool {
        self.behavior.has(Behavior::IGNORE_CAST_ANGLE)
    }

    pub const fn toggle(&self) -> bool {
        self.behavior.has(Behavior::TOGGLE)
    }

    /// Whether a root bars the cast: Dota's `ROOT_DISABLES` as its code reports it, see
    /// [`crate::admission::native_behavior`].
    pub fn root_disables(&self) -> bool {
        crate::admission::native_behavior(self.key, 1, self.behavior).has(Behavior::ROOT_DISABLES)
    }

    pub const fn dont_cancel_channel(&self) -> bool {
        self.behavior.has(Behavior::DONT_CANCEL_CHANNEL)
    }

    /// Whether its caster can have admission blocked without a public status bit.
    pub fn hidden_caster_control(&self) -> bool {
        self.caster_modifiers.iter().any(|&(kind, _)| {
            kind.mutes()
                || (kind.controls(crate::Control::Stun)
                    && kind.statuses() & dotaoss_proto::StatusFlags::STUNNED == 0)
                || kind.controls(crate::Control::Root)
        })
    }

    #[must_use]
    pub const fn with_aim(mut self, aim: Aim) -> Self {
        let shape = if matches!(aim, Aim::Vector) {
            Behavior::VECTOR_TARGETING.and(Behavior::UNIT_TARGET.when(self.unit_targeted()))
        } else {
            Behavior::from_aim(aim)
        };
        self.behavior = self.behavior.without(Behavior::TARGETING).and(shape);
        self.aim = aim;
        self.point_or_unit = self.point_or_unit();
        self
    }

    #[must_use]
    pub const fn with_max_level(mut self, max_level: u8) -> Self {
        self.max_level = max_level;
        self
    }

    /// One Spell Steal never takes ([`AbilityDef::stealable`]).
    #[must_use]
    pub const fn unstealable(mut self) -> Self {
        self.stealable = false;
        self
    }

    #[must_use]
    pub const fn with_passive(mut self, passive: bool) -> Self {
        self.passive = passive;
        self.finalized()
    }

    #[must_use]
    pub const fn with_ultimate(mut self, ultimate: bool) -> Self {
        self.ultimate = ultimate;
        self
    }

    #[must_use]
    pub const fn with_at_an_enemy(mut self, at_an_enemy: bool) -> Self {
        self.at_an_enemy = at_an_enemy;
        self
    }

    #[must_use]
    pub const fn with_cast_while_stunned(mut self, cast_while_stunned: bool) -> Self {
        self.cast_while_stunned = cast_while_stunned;
        self
    }

    #[must_use]
    pub const fn with_caster_modifiers(
        mut self,
        caster_modifiers: &'static [(crate::ModifierKind, u32)],
    ) -> Self {
        self.caster_modifiers = caster_modifiers;
        self
    }

    #[must_use]
    pub const fn with_mana(mut self, mana: &'static [i32]) -> Self {
        self.mana = mana;
        self
    }

    #[must_use]
    pub const fn with_cooldown(mut self, cooldown: &'static [u32]) -> Self {
        self.cooldown = cooldown;
        self.cooldown_ms = &[];
        self
    }

    /// One reach at every level, in place of the script's.
    #[must_use]
    pub const fn with_range(mut self, range: i32) -> Self {
        self.range = range;
        self.cast_range = CastRange::Base;
        self
    }

    #[must_use]
    pub const fn with_cast_range(mut self, cast_range: CastRange) -> Self {
        self.cast_range = cast_range;
        self
    }

    #[must_use]
    pub const fn with_point(mut self, point: u32) -> Self {
        self.point = point;
        self
    }

    #[must_use]
    pub const fn with_backswing(mut self, backswing: u32) -> Self {
        self.backswing = backswing;
        self
    }

    #[must_use]
    pub const fn with_duration(mut self, duration: u32) -> Self {
        self.duration = duration;
        self
    }

    /// Canonical Dota 2 script key for this ability.
    pub const fn dota_key(&self) -> &'static str {
        self.key
    }

    #[must_use]
    pub const fn with_resisted_channel(mut self, resisted_channel: bool) -> Self {
        self.resisted_channel = resisted_channel;
        self
    }

    #[must_use]
    pub const fn with_pierces(mut self, pierces: Pierces) -> Self {
        self.pierces = pierces;
        self
    }

    #[must_use]
    pub const fn with_aura(mut self, aura: Aura) -> Self {
        self.aura = Some(aura);
        self
    }

    #[must_use]
    pub const fn with_granted_at(mut self, granted_at: u8) -> Self {
        self.granted_at = Some(granted_at);
        self
    }

    #[must_use]
    pub const fn with_hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self.behavior = self
            .behavior
            .without(Behavior::HIDDEN)
            .and(Behavior::HIDDEN.when(hidden));
        self
    }

    #[must_use]
    pub const fn with_block(mut self, block: BlockTiming) -> Self {
        self.block = block;
        self
    }

    #[must_use]
    pub const fn with_reflect(mut self, reflect: ReflectPolicy) -> Self {
        self.reflect = reflect;
        self
    }

    #[must_use]
    pub const fn with_target_team(mut self, team: crate::TargetTeam) -> Self {
        self.target_team = Some(team);
        self.at_an_enemy = matches!(team, crate::TargetTeam::Enemy);
        self.targets.own_side = !self.at_an_enemy;
        self
    }

    #[must_use]
    pub const fn with_targets(mut self, targets: TargetFilter) -> Self {
        self.targets = targets;
        self
    }

    #[must_use]
    pub const fn with_attack_windup(mut self) -> Self {
        self.attack_windup = true;
        self
    }

    #[must_use]
    pub const fn refusing_debuff_immune(mut self) -> Self {
        self.refuses_debuff_immune = true;
        self
    }

    #[must_use]
    pub const fn with_free_without_mana(mut self, free_without_mana: bool) -> Self {
        self.free_without_mana = free_without_mana;
        self
    }

    #[must_use]
    pub const fn with_teleport(mut self, teleport: bool) -> Self {
        self.teleport = teleport;
        self
    }

    #[must_use]
    pub const fn with_procs_magic_stick(mut self, procs_magic_stick: bool) -> Self {
        self.procs_magic_stick = procs_magic_stick;
        self
    }

    #[must_use]
    pub const fn with_shard(mut self, granted_by_shard: bool) -> Self {
        self.granted_by_shard = granted_by_shard;
        self
    }

    #[must_use]
    pub const fn with_independent_charges(mut self, independent_charges: bool) -> Self {
        self.independent_charges = independent_charges;
        self
    }

    #[must_use]
    pub const fn with_granted_by_shard(mut self, granted_by_shard: bool) -> Self {
        self.granted_by_shard = granted_by_shard;
        self
    }

    #[must_use]
    pub const fn with_scepter(mut self, granted_by_scepter: bool) -> Self {
        self.granted_by_scepter = granted_by_scepter;
        self
    }

    #[must_use]
    pub const fn with_granted_by_scepter(mut self, granted_by_scepter: bool) -> Self {
        self.granted_by_scepter = granted_by_scepter;
        self
    }

    #[must_use]
    pub const fn with_bar(mut self, bar: BarRule) -> Self {
        self.bar = bar;
        self
    }

    #[must_use]
    pub const fn with_recast(mut self, recast: Recast) -> Self {
        self.recast = recast;
        self
    }

    #[must_use]
    pub const fn with_charges(
        mut self,
        max_charges: &'static [u8],
        charge_restore_time: &'static [u32],
    ) -> Self {
        self.max_charges = max_charges;
        self.charge_restore_time = charge_restore_time;
        self.cooldown = &[0];
        self.cooldown_ms = &[];
        self
    }

    #[must_use]
    pub const fn with_breakable(mut self, breakable: bool) -> Self {
        self.breakable = breakable;
        self
    }
}

#[cfg(test)]
mod recast_tests {
    use super::*;

    #[test]
    fn declarative_recast_column_maps_companion_sub_abilities() {
        assert_eq!(
            ability_def(AbilityId::ILLUSORY_ORB)
                .expect("illusory_orb")
                .recast,
            Recast::SubAbility(AbilityId::ETHEREAL_JAUNT)
        );
        assert_eq!(
            ability_def(AbilityId::X_MARKS_THE_SPOT)
                .expect("x_marks_the_spot")
                .recast,
            Recast::SubAbility(AbilityId::KUNKKA_RETURN)
        );
        assert_eq!(
            ability_def(AbilityId::MIST_COIL).expect("mist_coil").recast,
            Recast::None
        );
    }
}
