use dotaoss_proto::{AbilityId, HeroId, TalentSide, TalentSlot};

use crate::ability_draft_data::{VPK_HERO_DRAFT_ABILITIES, VPK_SCEPTER_GRANTS, VPK_SHARD_GRANTS};
use crate::{
    ABILITIES, ABILITY_COUNT, HEROES, ability_data, ability_def, hero_def, hero_talent_keys,
    stat_talent,
};

/// Dota 7.42a Ability Draft gold fallback awarded when learning a hero talent whose
/// corresponding ability is not owned (`ad_special_bonus_gold_lvl{10,15,20,25}_l`).
pub use crate::ability_draft_data::AD_TALENT_GOLD;

const fn lookup_pair(table: &[(AbilityId, AbilityId)], key: AbilityId) -> Option<AbilityId> {
    let mut i = 0;
    while i < table.len() {
        if table[i].0.0 == key.0 {
            return Some(table[i].1);
        }
        i += 1;
    }
    None
}

/// Returns the resolved VPK `AbilityDraftAbilities` list for `hero` (empty if absent).
#[must_use]
const fn vpk_hero_draft_abilities(hero: HeroId) -> &'static [AbilityId] {
    let mut i = 0;
    while i < VPK_HERO_DRAFT_ABILITIES.len() {
        if VPK_HERO_DRAFT_ABILITIES[i].0.0 == hero.0 {
            return VPK_HERO_DRAFT_ABILITIES[i].1;
        }
        i += 1;
    }
    &[]
}

/// The 4 draftable abilities contributed by a hero to the Ability Draft pool:
/// 3 non-ultimate basic abilities and 1 ultimate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeroDraftPool {
    pub hero: HeroId,
    pub basics: [AbilityId; 3],
    pub ultimate: AbilityId,
}

impl HeroDraftPool {
    /// Returns all 4 draftable abilities in pool order (`basics[0..3]` followed by `ultimate`).
    #[must_use]
    pub const fn all_abilities(&self) -> [AbilityId; 4] {
        [
            self.basics[0],
            self.basics[1],
            self.basics[2],
            self.ultimate,
        ]
    }

    /// Returns whether `ability` is one of this hero's 4 draftable pool entries.
    #[must_use]
    pub fn contains(&self, ability: AbilityId) -> bool {
        self.basics.contains(&ability) || self.ultimate == ability
    }
}

const HERO_INNATES: [bool; ABILITY_COUNT] = {
    let mut innate = [false; ABILITY_COUNT];
    let mut ability = 0;
    while ability < ABILITY_COUNT {
        innate[ability] = ABILITIES[ability].innate && !ABILITIES[ability].retired;
        ability += 1;
    }
    let mut hero = 0;
    while hero < HEROES.len() {
        if let Some(id) = HEROES[hero].innate {
            innate[id.0 as usize] = true;
        }
        hero += 1;
    }
    innate
};

/// Returns whether `ability` is a hero innate ability across the registered hero roster.
///
/// Hero innates remain permanently bound to their hero body in Ability Draft and are never
/// placed into the shared draftable ability pool.
#[must_use]
#[inline]
pub fn is_hero_innate(ability: AbilityId) -> bool {
    HERO_INNATES
        .get(usize::from(ability.0))
        .copied()
        .unwrap_or(false)
}

const LINKED_SUB_ABILITIES: [bool; ABILITY_COUNT] = {
    let mut linked = [false; ABILITY_COUNT];
    let mut index = 0;
    while index < ABILITY_COUNT {
        let parent = AbilityId(index as u16);
        if let Some(action) = replacement_action(parent) {
            linked[action.0 as usize] = true;
        }
        let actions = companion_actions(parent);
        let mut at = 0;
        while at < actions.len() {
            let action = actions[at];
            // Strength Shift is a companion with its own base-kit eligibility.
            if action.0 != AbilityId::ATTRIBUTE_SHIFT_STR.0 {
                linked[action.0 as usize] = true;
            }
            at += 1;
        }
        if matches!(
            parent,
            AbilityId::RAZE_NEAR
                | AbilityId::LIQUID_FIRE
                | AbilityId::TERRORIZE
                | AbilityId::WHIRLING_AXES_RANGED
                | AbilityId::ENSNARE
                | AbilityId::REARM
        ) {
            let bundle = draft_bundle(parent);
            let mut at = 0;
            while at < bundle.len() {
                linked[bundle[at].0 as usize] = true;
                at += 1;
            }
        }
        index += 1;
    }
    // These linked actions are installed by their hero's runtime code.
    let runtime_actions = [
        AbilityId::DESTROY_SPIN_WEB,
        AbilityId::FUNHOUSE_MIRROR,
        AbilityId::GYROSHELL_STOP,
        AbilityId::ICARUS_DIVE_STOP,
        AbilityId::LAUNCH_FIRE_SPIRIT,
        AbilityId::REEL_IN,
        AbilityId::ROLLUP_STOP,
        AbilityId::SHADOW_POISON_RELEASE,
        AbilityId::STRONGMAN_TONIC,
        AbilityId::SUMMON_UNICYCLE,
        AbilityId::SUN_RAY_STOP,
        AbilityId::WHOOPEE_CUSHION,
    ];
    let mut at = 0;
    while at < runtime_actions.len() {
        linked[runtime_actions[at].0 as usize] = true;
        at += 1;
    }
    linked
};

/// Returns whether `ability` is excluded from standalone drafts as a linked sub-ability.
#[must_use]
pub const fn is_linked_sub_ability(ability: AbilityId) -> bool {
    let index = ability.0 as usize;
    index < ABILITY_COUNT && LINKED_SUB_ABILITIES[index]
}

/// DotaOSS's Ability Draft pool for a registered hero: driven directly from the generated
/// build-7029 VPK `AbilityDraftAbilities` table ([`VPK_HERO_DRAFT_ABILITIES`]) for all 122 heroes
/// with a 4-entry VPK pool (with Shadow Fiend's `RAZE_MID` canonicalized to bundle anchor
/// `RAZE_NEAR`, and Kez's comma-pairs resolved to his 4 Katana abilities whose Sai counterparts
/// are granted by [`draft_bundle`]).
///
/// The 6 heroes whose VPK list does not hold 4 entries (Morphling `[2]`, Crystal Maiden `[3]`,
/// Rubick `[3]`, Arc Warden `[3]`, Meepo `[3]`, and Invoker `[10]` standalone `_ad` spells) fall
/// back to the hero's registered kit so DotaOSS's 4-slot draft pool stays complete (retaining
/// Brilliance Aura, Spell Steal, Tempest Double, and Divided We Stand where existing AD rules and
/// tests draft them); every divergence from raw VPK is explicitly pinned by
/// `vpk_ability_draft_tables_cover_all_heroes_and_pin_exact_divergences`.
#[must_use]
pub fn draftable_kit(hero: HeroId) -> Option<HeroDraftPool> {
    let vpk = vpk_hero_draft_abilities(hero);
    if vpk.len() == 4 {
        let mut basics = [AbilityId(0); 3];
        let mut basic_count = 0usize;
        let mut ultimate = None;
        for &raw_id in vpk {
            // VPK lists `nevermore_shadowraze2` as Shadow Fiend's AD entry; DotaOSS bundles
            // all three Shadowrazes from `RAZE_NEAR` (`nevermore_shadowraze1`).
            let id = if raw_id == AbilityId::RAZE_MID {
                AbilityId::RAZE_NEAR
            } else {
                raw_id
            };
            let ab = ability_def(id)?;
            if ab.ultimate {
                if ultimate.is_some() {
                    return None;
                }
                ultimate = Some(id);
            } else {
                if basic_count >= 3 {
                    return None;
                }
                basics[basic_count] = id;
                basic_count += 1;
            }
        }
        if basic_count == 3
            && let Some(ult) = ultimate
        {
            return Some(HeroDraftPool {
                hero,
                basics,
                ultimate: ult,
            });
        }
    }
    draftable_kit_from_hero_def(hero)
}

fn draftable_kit_from_hero_def(hero: HeroId) -> Option<HeroDraftPool> {
    let def = hero_def(hero)?;
    let mut basics = [AbilityId(0); 3];
    let mut basic_count = 0usize;
    let mut ultimate = None;

    for &ability in def.abilities {
        if def.innate == Some(ability) || is_linked_sub_ability(ability) {
            continue;
        }
        let ab = ability_def(ability)?;
        if (ab.innate && ability != AbilityId::INVOKE)
            || ab.granted_by_shard
            || ab.granted_by_scepter
            || ab.hidden
            || ab.retired
            || ability == AbilityId::SIDE_GUNNER
        {
            continue;
        }
        if ab.ultimate {
            if ultimate.is_some() {
                return None;
            }
            ultimate = Some(ability);
        } else {
            if basic_count >= 3 {
                return None;
            }
            basics[basic_count] = ability;
            basic_count += 1;
        }
    }

    if basic_count != 3 {
        return None;
    }
    Some(HeroDraftPool {
        hero,
        basics,
        ultimate: ultimate?,
    })
}

/// Returns the reduced two-basic, no-ultimate draft pool from VPK `AbilityDraftAbilities`
/// (build 7029: Morphling's `[WAVEFORM, ADAPTIVE_STRIKE]`), or `None` for normal-pool heroes.
#[must_use]
pub const fn reduced_draft_pool(hero: HeroId) -> Option<&'static [AbilityId]> {
    let vpk = vpk_hero_draft_abilities(hero);
    if vpk.len() == 2 { Some(vpk) } else { None }
}

/// Whether `hero` contributes a reduced two-basic, no-ultimate draft pool (2 entries in
/// VPK `AbilityDraftAbilities`: Morphling).
#[cfg(test)]
const fn uses_reduced_draft_pool(hero: HeroId) -> bool {
    reduced_draft_pool(hero).is_some()
}

pub const AD_POOF_RANGE: i32 = 2000;

/// Sai actions in build 7029 use visible AD aliases of the existing actions.
pub const fn ad_sai_action(id: AbilityId) -> bool {
    matches!(
        id,
        AbilityId::FALCON_RUSH
            | AbilityId::TALON_TOSS
            | AbilityId::SHODO_SAI
            | AbilityId::RAVENS_VEIL
    )
}

/// A linked action that occupies its parent's displayed slot while available,
/// derived from [`crate::contextual_swap::BAR_SWAPS`].
pub const fn replacement_action(ability: AbilityId) -> Option<AbilityId> {
    crate::contextual_swap::const_instead_of_sub(ability)
}

/// The runtime sub-actions of an ability: what its holder casts to steer or end it while it
/// runs (Ethereal Jaunt, Activate Fire Remnant, Return, Release, Throw, Telekinesis Land), held
/// beside it wherever it is held, stolen ones included.
///
/// - Crystal Maiden's `FREEZING_FIELD` holds `FREEZING_FIELD_STOP` so the channel can be
///   cancelled cleanly.
/// - Monkey King's `TREE_DANCE` holds both `PRIMAL_SPRING` and `PRIMAL_SPRING_EARLY`.
///
/// A spell and its companions are one spell, never two: a basic ability's companion is never an
/// ultimate, and a companion that is one (its ultimate's stop, release or cancel) costs no mana.
#[must_use]
pub const fn companion_actions(ability: AbilityId) -> &'static [AbilityId] {
    if let Some(def) = crate::ability_def(ability)
        && let crate::Recast::SubAbility(sub) = &def.recast
    {
        return core::slice::from_ref(sub);
    }
    match ability {
        AbilityId::FREEZING_FIELD => &[AbilityId::FREEZING_FIELD_STOP],
        AbilityId::NOTHL_PROJECTION => &[AbilityId::NOTHL_PROJECTION_END],
        AbilityId::ARMAGEDDON => &[AbilityId::ARMAGEDDON_END],
        AbilityId::SNOWBALL => &[AbilityId::LAUNCH_SNOWBALL],
        AbilityId::GOBBLE_UP => &[AbilityId::SPIT_CREEP],
        AbilityId::CELESTIAL_HAMMER => &[AbilityId::CONVERGE],
        AbilityId::SOLAR_GUARDIAN => &[AbilityId::DAWNBREAKER_LAND],
        AbilityId::ONSLAUGHT => &[AbilityId::ONSLAUGHT_RELEASE],
        AbilityId::WORK_HORSE => &[AbilityId::CENTAUR_MOUNT],
        AbilityId::UNSTABLE_CONCOCTION => &[AbilityId::UNSTABLE_CONCOCTION_THROW],
        AbilityId::FOCUSFIRE => &[AbilityId::FOCUSFIRE_CANCEL],
        AbilityId::INFEST => &[AbilityId::CONSUME],
        AbilityId::BURROW => &[AbilityId::UNBURROW],
        AbilityId::ICE_BLAST => &[AbilityId::ICE_BLAST_RELEASE],
        AbilityId::TINY_TREE_GRAB => &[AbilityId::TINY_TOSS_TREE],
        AbilityId::HOODWINK_SHARPSHOOTER => &[AbilityId::HOODWINK_SHARPSHOOTER_RELEASE],
        AbilityId::CHAKRAM => &[AbilityId::RETURN_CHAKRAM],
        AbilityId::JETPACK => &[AbilityId::JETPACK_TOGGLE],
        AbilityId::NIGHTMARE => &[AbilityId::NIGHTMARE_END],
        AbilityId::SHADOW_STEP | AbilityId::HAUNT => &[AbilityId::REALITY],
        AbilityId::PSIONIC_TRAP => &[AbilityId::PSIONIC_TRAP_SPRING],
        AbilityId::FIRE_REMNANT => &[AbilityId::ACTIVATE_FIRE_REMNANT],
        AbilityId::SUN_RAY => &[AbilityId::SUN_RAY_TOGGLE_MOVE],
        AbilityId::TREE_DANCE => &[AbilityId::PRIMAL_SPRING, AbilityId::PRIMAL_SPRING_EARLY],
        AbilityId::MISCHIEF => &[AbilityId::UNTRANSFORM],
        AbilityId::WUKONGS_COMMAND => &[AbilityId::TRANSFIGURATION],
        AbilityId::SONG_OF_THE_SIREN => &[AbilityId::SONG_OF_THE_SIREN_CANCEL],
        AbilityId::REACTIVE_TAZER => &[AbilityId::REACTIVE_TAZER_STOP],
        AbilityId::ILLUMINATE => &[AbilityId::ILLUMINATE_END],
        AbilityId::SPIRIT_FORM => &[AbilityId::SOLAR_BIND],
        AbilityId::ANCESTRAL_SPIRIT => &[AbilityId::MOVE_SPIRIT, AbilityId::RETURN_SPIRIT],
        AbilityId::TAME_THE_BEASTS => &[AbilityId::TAME_THE_BEASTS_CRACK],
        AbilityId::DARK_CARNIVAL_SOUVENIRS => &[AbilityId::EMPTY_SOUVENIR],
        AbilityId::AMPHIBIAN_RHAPSODY => &[
            AbilityId::LARGO_SONG_FIGHT_SONG,
            AbilityId::LARGO_SONG_DOUBLE_TIME,
            AbilityId::LARGO_SONG_GOOD_VIBRATIONS,
        ],
        AbilityId::WISP_TETHER => &[AbilityId::WISP_TETHER_BREAK],
        AbilityId::WISP_SPIRITS => &[AbilityId::WISP_SPIRITS_IN, AbilityId::WISP_SPIRITS_OUT],
        AbilityId::SUMMON_FAMILIARS => &[AbilityId::STONE_FORM_SELF_CAST],
        AbilityId::MAGNETIZE => &[AbilityId::STONE_CALLER],
        AbilityId::ATTRIBUTE_SHIFT_AGI => &[AbilityId::ATTRIBUTE_SHIFT_STR],
        AbilityId::TELEKINESIS => &[
            AbilityId::TELEKINESIS_LAND,
            AbilityId::TELEKINESIS_LAND_SELF,
        ],
        AbilityId::SHODO_SAI => &[AbilityId::SHODO_SAI_PARRY_CANCEL],
        AbilityId::BEX_SHRIEK => &[AbilityId::BEX_SHRIEK_STOP],
        _ => &[],
    }
}

/// What drafting an ability in Ability Draft also deals the drafter: its
/// [`companion_actions`], or for a kit whose abilities come in sets, the rest of the set.
///
/// - Drafting Shadow Fiend's `RAZE_NEAR` (`nevermore_shadowraze1`) grants `RAZE_MID` and
///   `RAZE_FAR`, and leveling any Shadowraze levels all three in lockstep.
/// - Drafting Invoke grants the ten spells the drafter's orbs make; Kez's Katana abilities
///   bring their Sai counterparts, and Morph its Replicate.
/// - Spells of their own a kit deals as a pair: Terrorize's Bedlam, Rearm's Keen Conveyance,
///   Liquid Fire's Liquid Ice, the melee Whirling Axes, and Ensnare's Ability Draft Reel In.
///
/// A bundle member is a spell of its own: Spell Steal takes the spell cast, never its bundle.
#[must_use]
pub const fn draft_bundle(ability: AbilityId) -> &'static [AbilityId] {
    match ability {
        AbilityId::RAZE_NEAR => &[AbilityId::RAZE_MID, AbilityId::RAZE_FAR],
        AbilityId::WUKONGS_COMMAND => &[
            AbilityId::TRANSFIGURATION,
            AbilityId::MISCHIEF,
            AbilityId::UNTRANSFORM,
        ],
        AbilityId::INVOKE => &crate::heroes::invoker::INVOKED_SPELLS,
        AbilityId::ECHO_SLASH => &[AbilityId::FALCON_RUSH],
        AbilityId::GRAPPLING_CLAW => &[AbilityId::TALON_TOSS],
        AbilityId::KAZURAI_KATANA => &[AbilityId::SHODO_SAI, AbilityId::SHODO_SAI_PARRY_CANCEL],
        AbilityId::RAPTOR_DANCE => &[AbilityId::RAVENS_VEIL],
        AbilityId::MORPH => &[AbilityId::MORPH_REPLICATE],
        AbilityId::LIQUID_FIRE => &[AbilityId::LIQUID_ICE],
        AbilityId::TERRORIZE => &[AbilityId::BEDLAM],
        AbilityId::WHIRLING_AXES_RANGED => &[AbilityId::WHIRLING_AXES_MELEE],
        AbilityId::ENSNARE => &[AbilityId::REEL_IN_AD],
        AbilityId::REARM => &[AbilityId::KEEN_TELEPORT],
        AbilityId::BEX_HOWLING_MASS => &[AbilityId::BEX_ENGORGE],
        _ => companion_actions(ability),
    }
}

/// Parent of a linked ability whose rank follows its learned rank.
pub const fn linked_rank_parent(ability: AbilityId) -> Option<AbilityId> {
    match ability {
        AbilityId::FREEZING_FIELD_STOP => Some(AbilityId::FREEZING_FIELD),
        AbilityId::NOTHL_PROJECTION_END => Some(AbilityId::NOTHL_PROJECTION),
        AbilityId::REEL_IN | AbilityId::REEL_IN_AD => Some(AbilityId::ENSNARE),
        AbilityId::SONG_OF_THE_SIREN_CANCEL => Some(AbilityId::SONG_OF_THE_SIREN),
        AbilityId::ILLUMINATE_END => Some(AbilityId::ILLUMINATE),
        AbilityId::FALCON_RUSH => Some(AbilityId::ECHO_SLASH),
        AbilityId::ECHO_SLASH => Some(AbilityId::FALCON_RUSH),
        AbilityId::TALON_TOSS => Some(AbilityId::GRAPPLING_CLAW),
        AbilityId::GRAPPLING_CLAW => Some(AbilityId::TALON_TOSS),
        AbilityId::SHODO_SAI => Some(AbilityId::KAZURAI_KATANA),
        AbilityId::KAZURAI_KATANA => Some(AbilityId::SHODO_SAI),
        AbilityId::RAVENS_VEIL => Some(AbilityId::RAPTOR_DANCE),
        AbilityId::RAPTOR_DANCE => Some(AbilityId::RAVENS_VEIL),
        AbilityId::ICARUS_DIVE_STOP => Some(AbilityId::ICARUS_DIVE),
        AbilityId::ICARUS_DIVE => Some(AbilityId::ICARUS_DIVE_STOP),
        AbilityId::TAME_THE_BEASTS_CRACK => Some(AbilityId::TAME_THE_BEASTS),
        AbilityId::BEX_SHRIEK_STOP => Some(AbilityId::BEX_SHRIEK),
        AbilityId::BEX_ENGORGE => Some(AbilityId::BEX_HOWLING_MASS),
        AbilityId::TELEKINESIS_LAND | AbilityId::TELEKINESIS_LAND_SELF => {
            Some(AbilityId::TELEKINESIS)
        }
        AbilityId::WHIRLING_AXES_MELEE => Some(AbilityId::WHIRLING_AXES_RANGED),
        AbilityId::WHIRLING_AXES_RANGED => Some(AbilityId::WHIRLING_AXES_MELEE),
        AbilityId::WISP_TETHER_BREAK => Some(AbilityId::WISP_TETHER),
        AbilityId::ICE_BLAST_RELEASE => Some(AbilityId::ICE_BLAST),
        AbilityId::NIGHTMARE_END => Some(AbilityId::NIGHTMARE),
        AbilityId::CONVERGE => Some(AbilityId::CELESTIAL_HAMMER),
        AbilityId::DAWNBREAKER_LAND => Some(AbilityId::SOLAR_GUARDIAN),
        AbilityId::KUNKKA_RETURN => Some(AbilityId::X_MARKS_THE_SPOT),
        AbilityId::CONSUME => Some(AbilityId::INFEST),
        AbilityId::ONSLAUGHT_RELEASE => Some(AbilityId::ONSLAUGHT),
        AbilityId::LAUNCH_SNOWBALL => Some(AbilityId::SNOWBALL),
        AbilityId::WISP_SPIRITS_IN | AbilityId::WISP_SPIRITS_OUT => Some(AbilityId::WISP_SPIRITS),
        AbilityId::FOCUSFIRE_CANCEL => Some(AbilityId::FOCUSFIRE),
        _ => None,
    }
}

/// Scepter-granted sub-ability attached in C++ without a VPK `AbilityDraftExtraAbilities` block:
/// `faceless_void_time_walk` (`HasScepterUpgrade = 1`) dynamically swaps to
/// `faceless_void_time_walk_reverse` (`IsGrantedByScepter = 1`).
const NON_VPK_SCEPTER_GRANTS: &[(AbilityId, AbilityId)] =
    &[(AbilityId::TIME_WALK, AbilityId::TIME_WALK_REVERSE)];

/// Sub-ability granted by Aghanim's Scepter when a hero owns `ability` in Ability Draft
/// (generated from 7029 VPK `AbilityDraftExtraAbilities` `"scepter"` entries + C++ attachment).
#[must_use]
pub const fn scepter_granted_ability(ability: AbilityId) -> Option<AbilityId> {
    if let Some(granted) = lookup_pair(VPK_SCEPTER_GRANTS, ability) {
        return Some(granted);
    }
    lookup_pair(NON_VPK_SCEPTER_GRANTS, ability)
}

/// Shard-granted sub-abilities attached in C++ / synthetic active slots without a VPK
/// `AbilityDraftExtraAbilities` or `DependentOnAbility` block:
/// - `MUTUALLY_ASSURED_DESTRUCTION -> FOCUSED_DETONATE`: Techies innate (`HasShardUpgrade = 1`)
///   enables Focused Detonate for MAD barrels.
/// - `GRAVEKEEPERS_CLOAK -> CLOAK_STONE_FORM`: Visage Cloak (`HasShardUpgrade = 1`) becomes
///   active in Dota 7.42a, modeled via synthetic `CLOAK_STONE_FORM`.
const NON_VPK_SHARD_GRANTS: &[(AbilityId, AbilityId)] = &[
    (
        AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
        AbilityId::FOCUSED_DETONATE,
    ),
    (AbilityId::GRAVEKEEPERS_CLOAK, AbilityId::CLOAK_STONE_FORM),
];

/// Sub-ability granted by Aghanim's Shard when a hero owns `ability` in Ability Draft
/// (generated from 7029 VPK `AbilityDraftExtraAbilities` `"shard"`, `AbilityDraftUltShardAbility`,
/// and `DependentOnAbility` + `IsGrantedByShard` entries + C++ attachments).
#[must_use]
pub const fn shard_granted_ability(ability: AbilityId) -> Option<AbilityId> {
    if let Some(granted) = lookup_pair(VPK_SHARD_GRANTS, ability) {
        return Some(granted);
    }
    lookup_pair(NON_VPK_SHARD_GRANTS, ability)
}

fn ability_references_talent(ability: AbilityId, talent_key: &str) -> bool {
    use crate::heroes::faceless_void::{BACKTRACK_ABILITY, BACKTRACK_TALENT};

    // The VPK defines `special_bonus_unique_shadow_shaman_7`, `special_bonus_unique_undying_3`,
    // and `special_bonus_unique_faceless_void_4` on the talent block rather than inside an
    // ability's `AbilityValues`.
    if matches!(
        (ability, talent_key),
        (
            AbilityId::SHADOW_SHAMAN_VOODOO,
            "special_bonus_unique_shadow_shaman_7"
        ) | (AbilityId::TOMBSTONE, "special_bonus_unique_undying_3")
            | (AbilityId::TRACK, "special_bonus_unique_bounty_hunter_8")
            | (AbilityId::TINY_TOSS, "special_bonus_unique_tiny_5")
            | (BACKTRACK_ABILITY, BACKTRACK_TALENT)
            | (
                AbilityId::INNER_BEAST,
                "special_bonus_unique_beastmaster_5" | "special_bonus_unique_beastmaster_6"
            )
    ) {
        return true;
    }
    let data_ability = if ability == AbilityId::REEL_IN_AD {
        AbilityId::REEL_IN
    } else {
        ability
    };
    let Some(def) = ability_def(data_ability) else {
        return false;
    };
    let Some(data) = ability_data(def.key) else {
        return false;
    };
    data.values.iter().any(|val| {
        val.bonuses
            .iter()
            .any(|(bonus_key, _)| *bonus_key == talent_key)
    })
}

/// Returns whether a hero body's talent at `(tier, side)` (`tier` in `0..4`) applies to any
/// ability in `owned` (or is a universal stat talent that applies to any kit).
///
/// In Dota 7.42 Ability Draft, when a player learns a talent for which this function returns
/// `false`, the hero automatically receives [`AD_TALENT_GOLD`]`[tier]` bonus gold (`+250`,
/// `+500`, `+750`, `+1250`).
#[must_use]
pub fn talent_applies_to_abilities(
    hero: HeroId,
    tier: u8,
    side: TalentSide,
    owned: &[AbilityId],
) -> bool {
    if tier >= 4 {
        return false;
    }
    let slot_idx = tier * 2 + u8::from(side.is_right());
    let Some(keys) = hero_talent_keys(hero) else {
        return false;
    };
    let talent_key = keys[usize::from(slot_idx)];
    if stat_talent(talent_key).is_some() {
        return true;
    }

    for &ability in owned {
        if ability_references_talent(ability, talent_key) {
            return true;
        }
        for &sub in draft_bundle(ability) {
            if ability_references_talent(sub, talent_key) {
                return true;
            }
        }
        if let Some(scepter_sub) = scepter_granted_ability(ability)
            && ability_references_talent(scepter_sub, talent_key)
        {
            return true;
        }
        if let Some(shard_sub) = shard_granted_ability(ability)
            && ability_references_talent(shard_sub, talent_key)
        {
            return true;
        }
    }

    false
}

/// Convenience wrapper over [`talent_applies_to_abilities`] taking a [`TalentSlot`].
#[must_use]
pub fn talent_slot_applies_to_abilities(
    hero: HeroId,
    slot: TalentSlot,
    owned: &[AbilityId],
) -> bool {
    if slot.index() >= TalentSlot::COUNT {
        return false;
    }
    let side = if slot.index() % 2 == 1 {
        TalentSide::Right
    } else {
        TalentSide::Left
    };
    talent_applies_to_abilities(hero, slot.index() / 2, side, owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HERO_COUNT;

    /// A spell and its companion actions are one spell: an ultimate's stop or release is an
    /// ultimate as its spell is, but a basic ability's companion never is one, so no steal of a
    /// basic deals an ultimate with it.
    #[test]
    fn a_basic_abilitys_companions_are_never_ultimates() {
        let basics = crate::ABILITIES
            .iter()
            .filter(|def| !def.retired && !def.ultimate);
        for def in basics {
            for &companion in companion_actions(def.id) {
                let held = ability_def(companion).expect("a live companion");
                assert!(!held.ultimate, "{} of {}", held.key, def.key);
            }
        }
    }

    /// A companion that is an ultimate steers or ends its ultimate for free (Freezing Field's
    /// stop, Ice Blast's release); an ultimate with a mana cost of its own is a second spell
    /// (Bedlam, Raven's Veil), which a steal must never deal with the first.
    #[test]
    fn an_ultimate_companion_costs_no_mana() {
        for def in crate::ABILITIES.iter().filter(|def| !def.retired) {
            for &companion in companion_actions(def.id) {
                let held = ability_def(companion).expect("a live companion");
                let free = held.mana.iter().all(|&mana| mana == 0);
                assert!(!held.ultimate || free, "{} of {}", held.key, def.key);
            }
        }
    }

    /// Spells of their own that Ability Draft deals in pairs are bundle members only.
    #[test]
    fn kit_pairs_are_drafted_together_but_never_companions() {
        for (parent, member) in [
            (AbilityId::TERRORIZE, AbilityId::BEDLAM),
            (AbilityId::REARM, AbilityId::KEEN_TELEPORT),
            (AbilityId::LIQUID_FIRE, AbilityId::LIQUID_ICE),
            (
                AbilityId::WHIRLING_AXES_RANGED,
                AbilityId::WHIRLING_AXES_MELEE,
            ),
            (AbilityId::ENSNARE, AbilityId::REEL_IN_AD),
        ] {
            assert_eq!(draft_bundle(parent), [member]);
            assert!(companion_actions(parent).is_empty(), "{member:?}");
        }
    }

    /// Shodo Sai's parry cancel is a sub-action of Shodo Sai, cast with it and never alone.
    #[test]
    fn shodo_sais_parry_cancel_is_its_companion_and_a_linked_sub_ability() {
        let companions = companion_actions(AbilityId::SHODO_SAI);
        assert_eq!(companions, [AbilityId::SHODO_SAI_PARRY_CANCEL]);
        assert!(is_linked_sub_ability(AbilityId::SHODO_SAI_PARRY_CANCEL));
    }

    /// A draft bundle deals its members with the drafted ability; the runtime relation knows
    /// only true sub-actions, and every one of those is drafted too.
    #[test]
    fn draft_bundles_hold_every_companion_and_kit_sets_only_in_the_draft() {
        for (bundled, member) in [
            (AbilityId::RAPTOR_DANCE, AbilityId::RAVENS_VEIL),
            (AbilityId::ECHO_SLASH, AbilityId::FALCON_RUSH),
            (AbilityId::INVOKE, AbilityId::SUN_STRIKE),
            (AbilityId::MORPH, AbilityId::MORPH_REPLICATE),
            (AbilityId::RAZE_NEAR, AbilityId::RAZE_FAR),
        ] {
            assert!(draft_bundle(bundled).contains(&member));
            assert!(companion_actions(bundled).is_empty());
        }
        for def in crate::ABILITIES {
            for companion in companion_actions(def.id) {
                assert!(draft_bundle(def.id).contains(companion));
            }
        }
        let tree_dance = companion_actions(AbilityId::TREE_DANCE);
        assert_eq!(
            tree_dance,
            [AbilityId::PRIMAL_SPRING, AbilityId::PRIMAL_SPRING_EARLY]
        );
    }

    #[test]
    fn innate_lookup_matches_the_ability_definitions_and_hero_roster() {
        for id in (0..=ABILITY_COUNT as u16).chain([u16::MAX]).map(AbilityId) {
            let expected = ability_def(id).is_some_and(|def| def.innate)
                || HEROES.iter().any(|hero| hero.innate == Some(id));
            assert_eq!(is_hero_innate(id), expected, "{id:?}");
        }
    }

    #[test]
    fn all_registered_heroes_have_valid_four_ability_draft_pool() {
        assert_eq!(HEROES.len(), HERO_COUNT);
        for hero_def in HEROES {
            let pool = draftable_kit(hero_def.id)
                .unwrap_or_else(|| panic!("missing draftable_kit for {}", hero_def.key));
            assert_eq!(pool.hero, hero_def.id);

            // 3 distinct non-ultimate basics
            for i in 0..3 {
                let b = pool.basics[i];
                let def = ability_def(b).expect("basic ability def");
                assert!(
                    !def.ultimate,
                    "{} basic {} is ultimate",
                    hero_def.key, def.key
                );
                assert!(!def.innate, "{} basic {} is innate", hero_def.key, def.key);
                assert!(
                    !is_hero_innate(b),
                    "{} basic {} is hero innate",
                    hero_def.key,
                    def.key
                );
                assert!(
                    !def.granted_by_shard,
                    "{} basic {} is shard",
                    hero_def.key, def.key
                );
                assert!(
                    !def.granted_by_scepter,
                    "{} basic {} is scepter",
                    hero_def.key, def.key
                );
                assert!(!is_linked_sub_ability(b));
                for &other in &pool.basics[(i + 1)..] {
                    assert_ne!(b, other, "duplicate basic in {}", hero_def.key);
                }
            }

            // 1 ultimate
            let ult_def = ability_def(pool.ultimate).expect("ultimate ability def");
            assert!(
                ult_def.ultimate,
                "{} ultimate {} is not marked ultimate",
                hero_def.key, ult_def.key
            );
            assert_eq!(ult_def.innate, pool.ultimate == AbilityId::INVOKE);
            assert_eq!(
                is_hero_innate(pool.ultimate),
                pool.ultimate == AbilityId::INVOKE
            );
            assert!(!pool.basics.contains(&pool.ultimate));
        }
    }

    #[test]
    fn shadow_fiend_and_sub_abilities_mappings_match_742() {
        let sf = draftable_kit(HeroId::SHADOW_FIEND).expect("sf pool");
        assert_eq!(
            sf.basics,
            [
                AbilityId::RAZE_NEAR,
                AbilityId::FEAST_OF_SOULS,
                AbilityId::PRESENCE
            ]
        );
        assert_eq!(sf.ultimate, AbilityId::REQUIEM);
        assert_eq!(
            draft_bundle(AbilityId::RAZE_NEAR),
            &[AbilityId::RAZE_MID, AbilityId::RAZE_FAR]
        );
        assert_eq!(
            draft_bundle(AbilityId::FREEZING_FIELD),
            &[AbilityId::FREEZING_FIELD_STOP]
        );
        assert_eq!(
            draft_bundle(AbilityId::LIQUID_FIRE),
            &[AbilityId::LIQUID_ICE]
        );
        assert!(is_linked_sub_ability(AbilityId::LIQUID_ICE));
        assert_eq!(
            scepter_granted_ability(AbilityId::VIPER_STRIKE),
            Some(AbilityId::NOSE_DIVE)
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::FLAK_CANNON),
            Some(AbilityId::SIDE_GUNNER)
        );
        assert_eq!(
            shard_granted_ability(AbilityId::FROSTBITE),
            Some(AbilityId::CRYSTAL_CLONE)
        );
        assert_eq!(shard_granted_ability(AbilityId::FREEZING_FIELD), None);
        assert_eq!(
            shard_granted_ability(AbilityId::SHADOW_DANCE),
            Some(AbilityId::DEPTH_SHROUD)
        );
        assert_eq!(
            shard_granted_ability(AbilityId::DEATH_WARD),
            Some(AbilityId::VOODOO_SWITCHEROO)
        );
        assert_eq!(
            shard_granted_ability(AbilityId::ASSASSINATE),
            Some(AbilityId::CONCUSSIVE_GRENADE)
        );
        assert_eq!(
            shard_granted_ability(AbilityId::RAVAGE),
            Some(AbilityId::DEAD_IN_THE_WATER)
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::THUNDERGODS_WRATH),
            Some(AbilityId::NIMBUS)
        );
        assert_eq!(
            shard_granted_ability(AbilityId::ARC_LIGHTNING),
            Some(AbilityId::LIGHTNING_HANDS)
        );
        assert_eq!(shard_granted_ability(AbilityId::THUNDERGODS_WRATH), None);
        assert_eq!(
            shard_granted_ability(AbilityId::CHAIN_FROST),
            Some(AbilityId::ICE_SPIRE)
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::COUP_DE_GRACE),
            Some(AbilityId::FAN_OF_KNIVES)
        );
        assert_eq!(shard_granted_ability(AbilityId::COUP_DE_GRACE), None);
        assert_eq!(shard_granted_ability(AbilityId::BLUR), None);
        assert_eq!(
            shard_granted_ability(AbilityId::MASS_SERPENT_WARD),
            Some(AbilityId::URNACONDA)
        );
        let ss = draftable_kit(HeroId::SHADOW_SHAMAN).expect("shadow shaman pool");
        assert_eq!(
            ss.basics,
            [
                AbilityId::ETHER_SHOCK,
                AbilityId::SHADOW_SHAMAN_VOODOO,
                AbilityId::SHACKLES,
            ]
        );
        assert_eq!(ss.ultimate, AbilityId::MASS_SERPENT_WARD);
        let mars = draftable_kit(HeroId::MARS).expect("mars pool");
        assert_eq!(
            mars.basics,
            [
                AbilityId::MARS_SPEAR,
                AbilityId::GODS_REBUKE,
                AbilityId::BULWARK,
            ]
        );
        assert_eq!(mars.ultimate, AbilityId::ARENA_OF_BLOOD);
        let sb = draftable_kit(HeroId::SPIRIT_BREAKER).expect("spirit breaker pool");
        assert_eq!(
            sb.basics,
            [
                AbilityId::CHARGE_OF_DARKNESS,
                AbilityId::BULLDOZE,
                AbilityId::GREATER_BASH,
            ]
        );
        assert_eq!(sb.ultimate, AbilityId::NETHER_STRIKE);
        assert_eq!(
            shard_granted_ability(AbilityId::NETHER_STRIKE),
            Some(AbilityId::PLANAR_POCKET)
        );
        let dazzle = draftable_kit(HeroId::DAZZLE).expect("dazzle pool");
        assert_eq!(
            dazzle.basics,
            [
                AbilityId::POISON_TOUCH,
                AbilityId::SHALLOW_GRAVE,
                AbilityId::SHADOW_WAVE,
            ]
        );
        assert_eq!(dazzle.ultimate, AbilityId::NOTHL_PROJECTION);
        assert_eq!(
            draft_bundle(AbilityId::NOTHL_PROJECTION),
            &[AbilityId::NOTHL_PROJECTION_END]
        );
        assert_eq!(
            shard_granted_ability(AbilityId::NOTHL_PROJECTION),
            Some(AbilityId::THROUGH_THE_REALM)
        );
        let dk = draftable_kit(HeroId::DRAGON_KNIGHT).expect("dragon knight pool");
        assert_eq!(
            dk.basics,
            [
                AbilityId::BREATHE_FIRE,
                AbilityId::DRAGON_TAIL,
                AbilityId::WYRMS_WRATH,
            ]
        );
        assert_eq!(dk.ultimate, AbilityId::ELDER_DRAGON_FORM);
        assert_eq!(
            shard_granted_ability(AbilityId::ELDER_DRAGON_FORM),
            Some(AbilityId::FIREBALL)
        );
        let undying = draftable_kit(HeroId::UNDYING).expect("undying pool");
        assert_eq!(
            undying.basics,
            [AbilityId::DECAY, AbilityId::SOUL_RIP, AbilityId::TOMBSTONE,]
        );
        assert_eq!(undying.ultimate, AbilityId::FLESH_GOLEM);
        assert_eq!(
            shard_granted_ability(AbilityId::FLESH_GOLEM),
            Some(AbilityId::UNDYING_BITE)
        );
        assert_eq!(shard_granted_ability(AbilityId::TOMBSTONE), None);
        let lesh = draftable_kit(HeroId::LESHRAC).expect("leshrac pool");
        assert_eq!(
            lesh.basics,
            [
                AbilityId::SPLIT_EARTH,
                AbilityId::DIABOLIC_EDICT,
                AbilityId::LIGHTNING_STORM,
            ]
        );
        assert_eq!(lesh.ultimate, AbilityId::PULSE_NOVA);
        assert_eq!(
            scepter_granted_ability(AbilityId::PULSE_NOVA),
            Some(AbilityId::GREATER_LIGHTNING_STORM)
        );
        let bb = draftable_kit(HeroId::BRISTLEBACK).expect("bristleback pool");
        assert_eq!(
            bb.basics,
            [
                AbilityId::VISCOUS_NASAL_GOO,
                AbilityId::QUILL_SPRAY,
                AbilityId::BRISTLEBACK,
            ]
        );
        assert_eq!(bb.ultimate, AbilityId::WARPATH);
        assert_eq!(
            shard_granted_ability(AbilityId::QUILL_SPRAY),
            Some(AbilityId::HAIRBALL)
        );
        assert_eq!(shard_granted_ability(AbilityId::WARPATH), None);
    }

    #[test]
    fn dawnbreaker_and_primal_beast_keep_their_linked_and_upgrade_abilities() {
        let db = draftable_kit(HeroId::DAWNBREAKER).expect("dawnbreaker pool");
        assert_eq!(
            db.basics,
            [
                AbilityId::STARBREAKER,
                AbilityId::CELESTIAL_HAMMER,
                AbilityId::LUMINOSITY,
            ]
        );
        assert_eq!(db.ultimate, AbilityId::SOLAR_GUARDIAN);
        assert_eq!(
            draft_bundle(AbilityId::CELESTIAL_HAMMER),
            &[AbilityId::CONVERGE]
        );
        assert_eq!(
            draft_bundle(AbilityId::SOLAR_GUARDIAN),
            &[AbilityId::DAWNBREAKER_LAND]
        );
        let pb = draftable_kit(HeroId::PRIMAL_BEAST).expect("primal beast pool");
        assert_eq!(
            pb.basics,
            [AbilityId::ONSLAUGHT, AbilityId::TRAMPLE, AbilityId::UPROAR]
        );
        assert_eq!(pb.ultimate, AbilityId::PULVERIZE);
        assert_eq!(
            draft_bundle(AbilityId::ONSLAUGHT),
            &[AbilityId::ONSLAUGHT_RELEASE]
        );
        assert_eq!(
            shard_granted_ability(AbilityId::PULVERIZE),
            Some(AbilityId::ROCK_THROW)
        );
    }

    #[test]
    fn tusk_and_snapfire_keep_their_linked_and_upgrade_abilities() {
        let tusk = draftable_kit(HeroId::TUSK).expect("tusk pool");
        assert_eq!(
            tusk.basics,
            [
                AbilityId::ICE_SHARDS,
                AbilityId::SNOWBALL,
                AbilityId::TAG_TEAM,
            ]
        );
        assert_eq!(tusk.ultimate, AbilityId::WALRUS_PUNCH);
        assert_eq!(
            draft_bundle(AbilityId::SNOWBALL),
            &[AbilityId::LAUNCH_SNOWBALL]
        );
        assert_eq!(
            shard_granted_ability(AbilityId::TAG_TEAM),
            Some(AbilityId::DRINKING_BUDDIES)
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::WALRUS_PUNCH),
            Some(AbilityId::WALRUS_KICK)
        );
        let snap = draftable_kit(HeroId::SNAPFIRE).expect("snapfire pool");
        assert_eq!(
            snap.basics,
            [
                AbilityId::SCATTERBLAST,
                AbilityId::FIRESNAP_COOKIE,
                AbilityId::LIL_SHREDDER,
            ]
        );
        assert_eq!(snap.ultimate, AbilityId::MORTIMER_KISSES);
        assert_eq!(
            scepter_granted_ability(AbilityId::MORTIMER_KISSES),
            Some(AbilityId::GOBBLE_UP)
        );
        assert_eq!(draft_bundle(AbilityId::GOBBLE_UP), &[AbilityId::SPIT_CREEP]);
    }

    #[test]
    fn dark_seer_and_huskar_keep_their_draft_kits() {
        assert_eq!(
            scepter_granted_ability(AbilityId::WALL_OF_REPLICA),
            Some(AbilityId::NORMAL_PUNCH)
        );
        let ds = draftable_kit(HeroId::DARK_SEER).expect("dark seer pool");
        assert_eq!(
            ds.basics,
            [AbilityId::VACUUM, AbilityId::ION_SHELL, AbilityId::SURGE]
        );
        assert_eq!(ds.ultimate, AbilityId::WALL_OF_REPLICA);
        let huskar = draftable_kit(HeroId::HUSKAR).expect("huskar pool");
        assert_eq!(
            huskar.basics,
            [
                AbilityId::INNER_FIRE,
                AbilityId::BURNING_SPEAR,
                AbilityId::BERSERKERS_BLOOD,
            ]
        );
        assert_eq!(huskar.ultimate, AbilityId::LIFE_BREAK);
    }

    #[test]
    fn medusa_and_centaur_keep_their_linked_and_upgrade_abilities() {
        let medusa = draftable_kit(HeroId::MEDUSA).expect("medusa pool");
        assert_eq!(
            medusa.basics,
            [
                AbilityId::SPLIT_SHOT,
                AbilityId::MYSTIC_SNAKE,
                AbilityId::GORGON_GRASP,
            ]
        );
        assert_eq!(medusa.ultimate, AbilityId::STONE_GAZE);
        assert_eq!(
            shard_granted_ability(AbilityId::MYSTIC_SNAKE),
            Some(AbilityId::COLD_BLOODED)
        );
        let centaur = draftable_kit(HeroId::CENTAUR).expect("centaur pool");
        assert_eq!(
            centaur.basics,
            [
                AbilityId::HOOF_STOMP,
                AbilityId::DOUBLE_EDGE,
                AbilityId::RETALIATE,
            ]
        );
        assert_eq!(centaur.ultimate, AbilityId::STAMPEDE);
        assert_eq!(
            scepter_granted_ability(AbilityId::STAMPEDE),
            Some(AbilityId::WORK_HORSE)
        );
        assert_eq!(
            draft_bundle(AbilityId::WORK_HORSE),
            &[AbilityId::CENTAUR_MOUNT]
        );
        let mirana = draftable_kit(HeroId::MIRANA).expect("mirana pool");
        assert_eq!(
            mirana.basics,
            [
                AbilityId::STARFALL,
                AbilityId::SACRED_ARROW,
                AbilityId::LEAP,
            ]
        );
        assert_eq!(mirana.ultimate, AbilityId::MOONLIGHT_SHADOW);
        let enigma = draftable_kit(HeroId::ENIGMA).expect("enigma pool");
        assert_eq!(
            enigma.basics,
            [
                AbilityId::MALEFICE,
                AbilityId::DEMONIC_CONVERSION,
                AbilityId::MIDNIGHT_PULSE,
            ]
        );
        assert_eq!(enigma.ultimate, AbilityId::BLACK_HOLE);
        let shredder = draftable_kit(HeroId::SHREDDER).expect("shredder pool");
        assert_eq!(
            shredder.basics,
            [
                AbilityId::WHIRLING_DEATH,
                AbilityId::TIMBER_CHAIN,
                AbilityId::REACTIVE_ARMOR,
            ]
        );
        assert_eq!(shredder.ultimate, AbilityId::CHAKRAM);
        assert_eq!(
            draft_bundle(AbilityId::CHAKRAM),
            &[AbilityId::RETURN_CHAKRAM]
        );
        assert_eq!(
            shard_granted_ability(AbilityId::CHAKRAM),
            Some(AbilityId::FLAMETHROWER)
        );
        let silencer = draftable_kit(HeroId::SILENCER).expect("silencer pool");
        assert_eq!(
            silencer.basics,
            [
                AbilityId::ARCANE_CURSE,
                AbilityId::GLAIVES_OF_WISDOM,
                AbilityId::LAST_WORD,
            ]
        );
        assert_eq!(silencer.ultimate, AbilityId::GLOBAL_SILENCE);
        let od = draftable_kit(HeroId::OBSIDIAN_DESTROYER).expect("obsidian destroyer pool");
        assert_eq!(
            od.basics,
            [
                AbilityId::ARCANE_ORB,
                AbilityId::ASTRAL_IMPRISONMENT,
                AbilityId::OBJURGATION,
            ]
        );
        assert_eq!(od.ultimate, AbilityId::SANITY_ECLIPSE);
        let ww = draftable_kit(HeroId::WINTER_WYVERN).expect("winter wyvern pool");
        assert_eq!(
            ww.basics,
            [
                AbilityId::ARCTIC_BURN,
                AbilityId::SPLINTER_BLAST,
                AbilityId::COLD_EMBRACE,
            ]
        );
        assert_eq!(ww.ultimate, AbilityId::WINTERS_CURSE);
        let weaver = draftable_kit(HeroId::WEAVER).expect("weaver pool");
        assert_eq!(
            weaver.basics,
            [
                AbilityId::THE_SWARM,
                AbilityId::SHUKUCHI,
                AbilityId::GEMINATE_ATTACK,
            ]
        );
        assert_eq!(weaver.ultimate, AbilityId::TIME_LAPSE);
        assert_eq!(
            scepter_granted_ability(AbilityId::TIME_LAPSE),
            Some(AbilityId::TIME_LAPSE_ALLY)
        );
        let sd = draftable_kit(HeroId::SHADOW_DEMON).expect("shadow demon pool");
        assert_eq!(
            sd.basics,
            [
                AbilityId::DISRUPTION,
                AbilityId::DISSEMINATE,
                AbilityId::SHADOW_POISON,
            ]
        );
        assert_eq!(sd.ultimate, AbilityId::DEMONIC_PURGE);
        assert_eq!(draft_bundle(AbilityId::SHADOW_POISON), &[]);
        assert_eq!(
            shard_granted_ability(AbilityId::DEMONIC_PURGE),
            Some(AbilityId::DEMONIC_CLEANSE)
        );
        let fv = draftable_kit(HeroId::FACELESS_VOID).expect("faceless void pool");
        assert_eq!(
            fv.basics,
            [
                AbilityId::TIME_WALK,
                AbilityId::TIME_DILATION,
                AbilityId::TIME_LOCK,
            ]
        );
        assert_eq!(fv.ultimate, AbilityId::CHRONOSPHERE);
        assert_eq!(
            scepter_granted_ability(AbilityId::TIME_WALK),
            Some(AbilityId::TIME_WALK_REVERSE)
        );
        let furion = draftable_kit(HeroId::FURION).expect("furion pool");
        assert_eq!(
            furion.basics,
            [
                AbilityId::SPROUT,
                AbilityId::TELEPORTATION,
                AbilityId::FORCE_OF_NATURE,
            ]
        );
        assert_eq!(furion.ultimate, AbilityId::WRATH_OF_NATURE);
        assert_eq!(
            shard_granted_ability(AbilityId::WRATH_OF_NATURE),
            Some(AbilityId::CURSE_OF_THE_FOREST)
        );
        let clinkz = draftable_kit(HeroId::CLINKZ).expect("clinkz pool");
        assert_eq!(
            clinkz.basics,
            [
                AbilityId::STRAFE,
                AbilityId::SEARING_ARROWS,
                AbilityId::DEATH_PACT,
            ]
        );
        assert_eq!(clinkz.ultimate, AbilityId::SKELETON_WALK);
        assert_eq!(
            shard_granted_ability(AbilityId::SKELETON_WALK),
            Some(AbilityId::BURNING_BARRAGE)
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::SKELETON_WALK),
            Some(AbilityId::BURNING_ARMY)
        );
        let cw = draftable_kit(HeroId::RATTLETRAP).expect("rattletrap pool");
        assert_eq!(
            cw.basics,
            [
                AbilityId::BATTERY_ASSAULT,
                AbilityId::POWER_COGS,
                AbilityId::ROCKET_FLARE,
            ]
        );
        assert_eq!(cw.ultimate, AbilityId::HOOKSHOT);
        assert_eq!(
            scepter_granted_ability(AbilityId::HOOKSHOT),
            Some(AbilityId::OVERCLOCKING)
        );
        assert_eq!(
            shard_granted_ability(AbilityId::HOOKSHOT),
            Some(AbilityId::JETPACK)
        );
        assert_eq!(
            draft_bundle(AbilityId::JETPACK),
            &[AbilityId::JETPACK_TOGGLE]
        );
        assert_eq!(shard_granted_ability(AbilityId::STRAFE), None);
        assert_eq!(shard_granted_ability(AbilityId::POWER_COGS), None);
        let bane = draftable_kit(HeroId::BANE).expect("bane pool");
        assert_eq!(
            bane.basics,
            [
                AbilityId::ENFEEBLE,
                AbilityId::BRAIN_SAP,
                AbilityId::NIGHTMARE
            ]
        );
        assert_eq!(bane.ultimate, AbilityId::FIENDS_GRIP);
        assert_eq!(
            draft_bundle(AbilityId::NIGHTMARE),
            &[AbilityId::NIGHTMARE_END]
        );
        let spectre = draftable_kit(HeroId::SPECTRE).expect("spectre pool");
        assert_eq!(
            spectre.basics,
            [
                AbilityId::SPECTRAL_DAGGER,
                AbilityId::SHADOW_STEP,
                AbilityId::DISPERSION,
            ]
        );
        assert_eq!(spectre.ultimate, AbilityId::HAUNT);
        assert_eq!(draft_bundle(AbilityId::SHADOW_STEP), &[AbilityId::REALITY]);
        assert_eq!(draft_bundle(AbilityId::HAUNT), &[AbilityId::REALITY]);
        let ta = draftable_kit(HeroId::TEMPLAR_ASSASSIN).expect("templar assassin pool");
        assert_eq!(
            ta.basics,
            [
                AbilityId::REFRACTION,
                AbilityId::MELD,
                AbilityId::PSI_BLADES,
            ]
        );
        assert_eq!(ta.ultimate, AbilityId::PSIONIC_TRAP);
        assert_eq!(
            draft_bundle(AbilityId::PSIONIC_TRAP),
            &[AbilityId::PSIONIC_TRAP_SPRING]
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::PSIONIC_TRAP),
            Some(AbilityId::PSIONIC_PROJECTION)
        );
        let puck = draftable_kit(HeroId::PUCK).expect("puck pool");
        assert_eq!(
            puck.basics,
            [
                AbilityId::ILLUSORY_ORB,
                AbilityId::WANING_RIFT,
                AbilityId::PHASE_SHIFT,
            ]
        );
        assert_eq!(puck.ultimate, AbilityId::DREAM_COIL);
        assert_eq!(
            draft_bundle(AbilityId::ILLUSORY_ORB),
            &[AbilityId::ETHEREAL_JAUNT]
        );
        let batrider = draftable_kit(HeroId::BATRIDER).expect("batrider pool");
        assert_eq!(
            batrider.basics,
            [
                AbilityId::STICKY_NAPALM,
                AbilityId::FLAMEBREAK,
                AbilityId::FIREFLY,
            ]
        );
        assert_eq!(batrider.ultimate, AbilityId::FLAMING_LASSO);
        let treant = draftable_kit(HeroId::TREANT).expect("treant pool");
        assert_eq!(
            treant.basics,
            [
                AbilityId::NATURES_GRASP,
                AbilityId::LEECH_SEED,
                AbilityId::LIVING_ARMOR,
            ]
        );
        assert_eq!(treant.ultimate, AbilityId::OVERGROWTH);
        assert_eq!(
            shard_granted_ability(AbilityId::OVERGROWTH),
            Some(AbilityId::EYES_IN_THE_FOREST)
        );
        let ench = draftable_kit(HeroId::ENCHANTRESS).expect("enchantress pool");
        assert_eq!(
            ench.basics,
            [
                AbilityId::IMPETUS,
                AbilityId::ENCHANT,
                AbilityId::NATURES_ATTENDANTS,
            ]
        );
        assert_eq!(ench.ultimate, AbilityId::UNTOUCHABLE);
        assert_eq!(
            shard_granted_ability(AbilityId::UNTOUCHABLE),
            Some(AbilityId::BUNNY_HOP)
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::ENCHANT),
            Some(AbilityId::LITTLE_FRIENDS)
        );
        let ul = draftable_kit(HeroId::ABYSSAL_UNDERLORD).expect("underlord pool");
        assert_eq!(
            ul.basics,
            [
                AbilityId::FIRESTORM,
                AbilityId::PIT_OF_MALICE,
                AbilityId::ATROPHY_AURA,
            ]
        );
        assert_eq!(ul.ultimate, AbilityId::DARK_PORTAL);
        let ember = draftable_kit(HeroId::EMBER_SPIRIT).expect("ember spirit pool");
        assert_eq!(
            ember.basics,
            [
                AbilityId::SEARING_CHAINS,
                AbilityId::SLEIGHT_OF_FIST,
                AbilityId::FLAME_GUARD,
            ]
        );
        assert_eq!(ember.ultimate, AbilityId::FIRE_REMNANT);
        assert_eq!(
            draft_bundle(AbilityId::FIRE_REMNANT),
            &[AbilityId::ACTIVATE_FIRE_REMNANT]
        );
        let vs = draftable_kit(HeroId::VOID_SPIRIT).expect("void spirit pool");
        assert_eq!(
            vs.basics,
            [
                AbilityId::AETHER_REMNANT,
                AbilityId::DISSIMILATE,
                AbilityId::RESONANT_PULSE,
            ]
        );
        assert_eq!(vs.ultimate, AbilityId::ASTRAL_STEP);
        let phoenix = draftable_kit(HeroId::PHOENIX).expect("phoenix pool");
        assert_eq!(
            phoenix.basics,
            [
                AbilityId::ICARUS_DIVE,
                AbilityId::FIRE_SPIRITS,
                AbilityId::SUN_RAY,
            ]
        );
        assert_eq!(phoenix.ultimate, AbilityId::SUPERNOVA);
        assert_eq!(
            draft_bundle(AbilityId::SUN_RAY),
            &[AbilityId::SUN_RAY_TOGGLE_MOVE]
        );
        let pango = draftable_kit(HeroId::PANGOLIER).expect("pangolier pool");
        assert_eq!(
            pango.basics,
            [
                AbilityId::SWASHBUCKLE,
                AbilityId::SHIELD_CRASH,
                AbilityId::LUCKY_SHOT,
            ]
        );
        assert_eq!(pango.ultimate, AbilityId::GYROSHELL);
        assert_eq!(
            shard_granted_ability(AbilityId::GYROSHELL),
            Some(AbilityId::ROLLUP)
        );
        let marci = draftable_kit(HeroId::MARCI).expect("marci pool");
        assert_eq!(
            marci.basics,
            [
                AbilityId::MARCI_DISPOSE,
                AbilityId::MARCI_REBOUND,
                AbilityId::MARCI_BODYGUARD,
            ]
        );
        assert_eq!(marci.ultimate, AbilityId::MARCI_UNLEASH);
        let grimstroke = draftable_kit(HeroId::GRIMSTROKE).expect("grimstroke pool");
        assert_eq!(
            grimstroke.basics,
            [
                AbilityId::STROKE_OF_FATE,
                AbilityId::PHANTOMS_EMBRACE,
                AbilityId::INK_SWELL,
            ]
        );
        assert_eq!(grimstroke.ultimate, AbilityId::SOULBIND);
        assert_eq!(
            scepter_granted_ability(AbilityId::SOULBIND),
            Some(AbilityId::DARK_PORTRAIT)
        );
        let mk = draftable_kit(HeroId::MONKEY_KING).expect("monkey king pool");
        assert_eq!(
            mk.basics,
            [
                AbilityId::BOUNDLESS_STRIKE,
                AbilityId::TREE_DANCE,
                AbilityId::JINGU_MASTERY,
            ]
        );
        assert_eq!(mk.ultimate, AbilityId::WUKONGS_COMMAND);
        assert_eq!(
            draft_bundle(AbilityId::TREE_DANCE),
            &[AbilityId::PRIMAL_SPRING, AbilityId::PRIMAL_SPRING_EARLY]
        );
        let troll = draftable_kit(HeroId::TROLL_WARLORD).expect("troll warlord pool");
        assert_eq!(
            troll.basics,
            [
                AbilityId::FERVOR,
                AbilityId::WHIRLING_AXES_RANGED,
                AbilityId::BERSERKERS_RAGE,
            ]
        );
        assert_eq!(troll.ultimate, AbilityId::BATTLE_TRANCE);
        assert_eq!(
            draft_bundle(AbilityId::WHIRLING_AXES_RANGED),
            &[AbilityId::WHIRLING_AXES_MELEE]
        );
        let naga = draftable_kit(HeroId::NAGA_SIREN).expect("naga siren pool");
        assert_eq!(
            naga.basics,
            [
                AbilityId::MIRROR_IMAGE,
                AbilityId::ENSNARE,
                AbilityId::RIP_TIDE,
            ]
        );
        assert_eq!(naga.ultimate, AbilityId::SONG_OF_THE_SIREN);
        assert_eq!(draft_bundle(AbilityId::ENSNARE), &[AbilityId::REEL_IN_AD]);
        assert_eq!(
            draft_bundle(AbilityId::SONG_OF_THE_SIREN),
            &[AbilityId::SONG_OF_THE_SIREN_CANCEL]
        );
        let lycan = draftable_kit(HeroId::LYCAN).expect("lycan pool");
        assert_eq!(
            lycan.basics,
            [
                AbilityId::SUMMON_WOLVES,
                AbilityId::HOWL,
                AbilityId::FERAL_IMPULSE,
            ]
        );
        assert_eq!(lycan.ultimate, AbilityId::SHAPESHIFT);
        assert_eq!(
            scepter_granted_ability(AbilityId::SHAPESHIFT),
            Some(AbilityId::WOLF_BITE)
        );
        let es = draftable_kit(HeroId::EARTH_SPIRIT).expect("earth spirit pool");
        assert_eq!(
            es.basics,
            [
                AbilityId::BOULDER_SMASH,
                AbilityId::ROLLING_BOULDER,
                AbilityId::GEOMAGNETIC_GRIP,
            ]
        );
        assert_eq!(es.ultimate, AbilityId::MAGNETIZE);
        assert_eq!(
            draft_bundle(AbilityId::MAGNETIZE),
            &[AbilityId::STONE_CALLER]
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::MAGNETIZE),
            Some(AbilityId::PETRIFY)
        );
        let visage = draftable_kit(HeroId::VISAGE).expect("visage pool");
        assert_eq!(
            visage.basics,
            [
                AbilityId::GRAVE_CHILL,
                AbilityId::SOUL_ASSUMPTION,
                AbilityId::GRAVEKEEPERS_CLOAK,
            ]
        );
        assert_eq!(visage.ultimate, AbilityId::SUMMON_FAMILIARS);
        assert_eq!(
            draft_bundle(AbilityId::SUMMON_FAMILIARS),
            &[AbilityId::STONE_FORM_SELF_CAST]
        );
        assert_eq!(
            shard_granted_ability(AbilityId::GRAVEKEEPERS_CLOAK),
            Some(AbilityId::CLOAK_STONE_FORM)
        );
    }

    #[test]
    fn talent_applicability_covers_all_registered_heroes() {
        for hero_def in HEROES {
            let pool = draftable_kit(hero_def.id).expect("draft pool");
            let mut native_owned = pool.all_abilities().to_vec();
            if let Some(innate) = hero_def.innate {
                native_owned.push(innate);
            }
            // With native kit + innate, every single one of the 8 talents must apply!
            for tier in 0..4 {
                for side in [TalentSide::Left, TalentSide::Right] {
                    assert!(
                        talent_applies_to_abilities(hero_def.id, tier, side, &native_owned),
                        "native talent ({}, tier={}, {:?}) did not match native kit",
                        hero_def.key,
                        tier,
                        side
                    );
                }
            }

            // With an empty owned list, only stat talents should return true, and any
            // ability-specific talent must return false.
            let keys = hero_talent_keys(hero_def.id).expect("talent keys");
            for slot_idx in 0..8u8 {
                let slot = TalentSlot::new(slot_idx).expect("talent slot");
                let is_stat = stat_talent(keys[usize::from(slot_idx)]).is_some();
                assert_eq!(
                    talent_slot_applies_to_abilities(hero_def.id, slot, &[]),
                    is_stat,
                    "empty kit mismatch on {} slot {} ({})",
                    hero_def.key,
                    slot_idx,
                    keys[usize::from(slot_idx)]
                );
            }
        }
    }
    #[test]
    fn magnus_and_nyx_keep_their_linked_and_upgrade_abilities() {
        let mag = draftable_kit(HeroId::MAGNATAUR).expect("magnataur pool");
        assert_eq!(
            mag.basics,
            [AbilityId::SHOCKWAVE, AbilityId::EMPOWER, AbilityId::SKEWER]
        );
        assert_eq!(mag.ultimate, AbilityId::REVERSE_POLARITY);
        assert_eq!(
            scepter_granted_ability(AbilityId::REVERSE_POLARITY),
            Some(AbilityId::HORN_TOSS)
        );
        let nyx = draftable_kit(HeroId::NYX_ASSASSIN).expect("nyx pool");
        assert_eq!(
            nyx.basics,
            [
                AbilityId::NYX_IMPALE,
                AbilityId::MIND_FLARE,
                AbilityId::SPIKED_CARAPACE,
            ]
        );
        assert_eq!(nyx.ultimate, AbilityId::VENDETTA);
        assert_eq!(
            scepter_granted_ability(AbilityId::VENDETTA),
            Some(AbilityId::BURROW)
        );
        assert_eq!(draft_bundle(AbilityId::BURROW), &[AbilityId::UNBURROW]);
    }
    #[test]
    fn ancient_apparition_and_disruptor_keep_their_linked_and_upgrade_abilities() {
        let aa = draftable_kit(HeroId::ANCIENT_APPARITION).expect("aa pool");
        assert_eq!(
            aa.basics,
            [
                AbilityId::COLD_FEET,
                AbilityId::ICE_VORTEX,
                AbilityId::CHILLING_TOUCH,
            ]
        );
        assert_eq!(aa.ultimate, AbilityId::ICE_BLAST);
        assert_eq!(
            draft_bundle(AbilityId::ICE_BLAST),
            &[AbilityId::ICE_BLAST_RELEASE]
        );
        let dis = draftable_kit(HeroId::DISRUPTOR).expect("disruptor pool");
        assert_eq!(
            dis.basics,
            [
                AbilityId::THUNDER_STRIKE,
                AbilityId::GLIMPSE,
                AbilityId::KINETIC_FIELD,
            ]
        );
        assert_eq!(dis.ultimate, AbilityId::STATIC_STORM);
        assert_eq!(
            shard_granted_ability(AbilityId::KINETIC_FIELD),
            Some(AbilityId::KINETIC_FENCE)
        );
    }
    #[test]
    fn tiny_and_hoodwink_keep_their_linked_and_upgrade_abilities() {
        let tiny = draftable_kit(HeroId::TINY).expect("tiny pool");
        assert_eq!(
            tiny.basics,
            [
                AbilityId::TINY_AVALANCHE,
                AbilityId::TINY_TOSS,
                AbilityId::TINY_TREE_GRAB,
            ]
        );
        assert_eq!(tiny.ultimate, AbilityId::TINY_GROW);
        assert_eq!(
            draft_bundle(AbilityId::TINY_TREE_GRAB),
            &[AbilityId::TINY_TOSS_TREE]
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::TINY_TREE_GRAB),
            Some(AbilityId::TINY_TREE_CHANNEL)
        );
        let hw = draftable_kit(HeroId::HOODWINK).expect("hoodwink pool");
        assert_eq!(
            hw.basics,
            [
                AbilityId::HOODWINK_ACORN_SHOT,
                AbilityId::HOODWINK_BUSHWHACK,
                AbilityId::HOODWINK_SCURRY,
            ]
        );
        assert_eq!(hw.ultimate, AbilityId::HOODWINK_SHARPSHOOTER);
        assert_eq!(
            draft_bundle(AbilityId::HOODWINK_SHARPSHOOTER),
            &[AbilityId::HOODWINK_SHARPSHOOTER_RELEASE]
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::HOODWINK_SHARPSHOOTER),
            Some(AbilityId::HOODWINK_DECOY)
        );
        assert_eq!(
            shard_granted_ability(AbilityId::HOODWINK_SHARPSHOOTER),
            Some(AbilityId::HOODWINK_HUNTERS_BOOMERANG)
        );
    }
    #[test]
    fn kunkka_and_sand_king_keep_their_linked_and_upgrade_abilities() {
        let kunkka = draftable_kit(HeroId::KUNKKA).expect("kunkka pool");
        assert_eq!(
            kunkka.basics,
            [
                AbilityId::TORRENT,
                AbilityId::TIDEBRINGER,
                AbilityId::X_MARKS_THE_SPOT,
            ]
        );
        assert_eq!(kunkka.ultimate, AbilityId::GHOSTSHIP);
        assert_eq!(
            draft_bundle(AbilityId::X_MARKS_THE_SPOT),
            &[AbilityId::KUNKKA_RETURN]
        );
        assert_eq!(
            shard_granted_ability(AbilityId::GHOSTSHIP),
            Some(AbilityId::TIDAL_WAVE)
        );
        let sk = draftable_kit(HeroId::SAND_KING).expect("sand king pool");
        assert_eq!(
            sk.basics,
            [
                AbilityId::BURROWSTRIKE,
                AbilityId::SAND_STORM,
                AbilityId::SCORPION_STRIKE,
            ]
        );
        assert_eq!(sk.ultimate, AbilityId::EPICENTER);
    }
    #[test]
    fn pugna_and_dark_willow_keep_their_draft_kits() {
        let pugna = draftable_kit(HeroId::PUGNA).expect("pugna pool");
        assert_eq!(
            pugna.basics,
            [
                AbilityId::NETHER_BLAST,
                AbilityId::DECREPIFY,
                AbilityId::NETHER_WARD,
            ]
        );
        assert_eq!(pugna.ultimate, AbilityId::LIFE_DRAIN);
        let dw = draftable_kit(HeroId::DARK_WILLOW).expect("dark willow pool");
        assert_eq!(
            dw.basics,
            [
                AbilityId::BRAMBLE_MAZE,
                AbilityId::SHADOW_REALM,
                AbilityId::CURSED_CROWN,
            ]
        );
        assert_eq!(dw.ultimate, AbilityId::TERRORIZE);
        assert_eq!(draft_bundle(AbilityId::TERRORIZE), &[AbilityId::BEDLAM]);
    }
    #[test]
    fn storm_spirit_and_doom_keep_their_draft_kits() {
        let storm = draftable_kit(HeroId::STORM_SPIRIT).expect("storm spirit pool");
        assert_eq!(
            storm.basics,
            [
                AbilityId::STATIC_REMNANT,
                AbilityId::ELECTRIC_VORTEX,
                AbilityId::OVERLOAD,
            ]
        );
        assert_eq!(storm.ultimate, AbilityId::BALL_LIGHTNING);
        let doom = draftable_kit(HeroId::DOOM_BRINGER).expect("doom bringer pool");
        assert_eq!(
            doom.basics,
            [
                AbilityId::DEVOUR,
                AbilityId::SCORCHED_EARTH,
                AbilityId::INFERNAL_BLADE,
            ]
        );
        assert_eq!(doom.ultimate, AbilityId::DOOM);
        let bm = draftable_kit(HeroId::BEASTMASTER).expect("beastmaster pool");
        assert_eq!(
            bm.basics,
            [
                AbilityId::WILD_AXES,
                AbilityId::SUMMON_RAZORBACK,
                AbilityId::SUMMON_RAPTOR,
            ]
        );
        assert_eq!(bm.ultimate, AbilityId::PRIMAL_ROAR);
        assert_eq!(
            scepter_granted_ability(AbilityId::PRIMAL_ROAR),
            Some(AbilityId::SUMMON_THUNDERHIDE)
        );
        let brood = draftable_kit(HeroId::BROODMOTHER).expect("broodmother pool");
        assert_eq!(
            brood.basics,
            [
                AbilityId::INSATIABLE_HUNGER,
                AbilityId::SPIN_WEB,
                AbilityId::INCAPACITATING_BITE,
            ]
        );
        assert_eq!(brood.ultimate, AbilityId::SPAWN_SPIDERLINGS);
        assert_eq!(
            scepter_granted_ability(AbilityId::SPAWN_SPIDERLINGS),
            Some(AbilityId::STICKY_SNARE)
        );
        let techies = draftable_kit(HeroId::TECHIES).expect("techies pool");
        assert_eq!(
            techies.basics,
            [
                AbilityId::STICKY_BOMB,
                AbilityId::REACTIVE_TAZER,
                AbilityId::BLAST_OFF,
            ]
        );
        assert_eq!(techies.ultimate, AbilityId::PROXIMITY_MINES);
        assert_eq!(
            draft_bundle(AbilityId::REACTIVE_TAZER),
            &[AbilityId::REACTIVE_TAZER_STOP]
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::PROXIMITY_MINES),
            Some(AbilityId::MINEFIELD_SIGN)
        );
        let tinker = draftable_kit(HeroId::TINKER).expect("tinker pool");
        assert_eq!(
            tinker.basics,
            [
                AbilityId::LASER,
                AbilityId::MARCH_OF_THE_MACHINES,
                AbilityId::DEPLOY_TURRETS,
            ]
        );
        assert_eq!(tinker.ultimate, AbilityId::REARM);
        assert_eq!(draft_bundle(AbilityId::REARM), &[AbilityId::KEEN_TELEPORT]);
        assert_eq!(
            shard_granted_ability(AbilityId::REARM),
            Some(AbilityId::WARP_GRENADE)
        );
        let oracle = draftable_kit(HeroId::ORACLE).expect("oracle pool");
        assert_eq!(
            oracle.basics,
            [
                AbilityId::FORTUNES_END,
                AbilityId::FATES_EDICT,
                AbilityId::PURIFYING_FLAMES,
            ]
        );
        assert_eq!(oracle.ultimate, AbilityId::FALSE_PROMISE);
        assert_eq!(
            shard_granted_ability(AbilityId::FALSE_PROMISE),
            Some(AbilityId::RAIN_OF_DESTINY)
        );
        assert_eq!(
            scepter_granted_ability(AbilityId::FALSE_PROMISE),
            Some(AbilityId::DIVINERS_DECK)
        );
        let wisp = draftable_kit(HeroId::WISP).expect("wisp pool");
        assert_eq!(
            wisp.basics,
            [
                AbilityId::WISP_TETHER,
                AbilityId::WISP_SPIRITS,
                AbilityId::WISP_OVERCHARGE,
            ]
        );
        assert_eq!(wisp.ultimate, AbilityId::WISP_RELOCATE);
        assert_eq!(
            draft_bundle(AbilityId::WISP_TETHER),
            &[AbilityId::WISP_TETHER_BREAK]
        );
        assert_eq!(
            draft_bundle(AbilityId::WISP_SPIRITS),
            &[AbilityId::WISP_SPIRITS_IN, AbilityId::WISP_SPIRITS_OUT]
        );
    }

    #[test]
    fn arc_warden_drafts_flux_magnetic_field_and_spark_wraith_with_tempest_double() {
        let pool = draftable_kit(HeroId::ARC_WARDEN).expect("arc warden pool");
        assert_eq!(
            pool.basics,
            [
                AbilityId::FLUX,
                AbilityId::MAGNETIC_FIELD,
                AbilityId::SPARK_WRAITH,
            ]
        );
        assert_eq!(pool.ultimate, AbilityId::TEMPEST_DOUBLE);
    }

    #[test]
    fn lone_druid_drafts_four_abilities_and_keeps_the_spirit_bear_as_an_innate() {
        let druid = draftable_kit(HeroId::LONE_DRUID).expect("lone druid pool");
        assert_eq!(
            druid.basics,
            [
                AbilityId::LONE_DRUID_ENTANGLE,
                AbilityId::LONE_DRUID_SPIRIT_LINK,
                AbilityId::LONE_DRUID_SAVAGE_ROAR,
            ]
        );
        assert_eq!(druid.ultimate, AbilityId::LONE_DRUID_TRUE_FORM);
        assert!(is_hero_innate(AbilityId::SPIRIT_BEAR));
    }

    #[test]
    fn vpk_ability_draft_tables_cover_all_heroes_and_pin_exact_divergences() {
        use crate::ability_draft_data::{
            VPK_HERO_DRAFT_ABILITIES, VPK_SCEPTER_GRANTS, VPK_SHARD_GRANTS,
        };
        assert_eq!(VPK_HERO_DRAFT_ABILITIES.len(), HERO_COUNT);
        assert_eq!(
            reduced_draft_pool(HeroId::MORPHLING),
            Some(&[AbilityId::WAVEFORM, AbilityId::ADAPTIVE_STRIKE][..])
        );
        assert_eq!(reduced_draft_pool(HeroId::PUDGE), None);
        assert!(uses_reduced_draft_pool(HeroId::MORPHLING));
        assert!(!uses_reduced_draft_pool(HeroId::PUDGE));

        // Pin the exact set of heroes whose `draftable_kit` differs from raw VPK
        // `AbilityDraftAbilities` (no silent drift allowed on any of the 128 heroes).
        let mut diverged = Vec::new();
        for &(hero, vpk) in VPK_HERO_DRAFT_ABILITIES {
            let kit = draftable_kit(hero).expect("registered draftable kit");
            if kit.all_abilities().as_slice() != vpk {
                diverged.push((hero, vpk.len()));
            }
        }
        assert_eq!(
            diverged,
            vec![
                (HeroId::SHADOW_FIEND, 4), // VPK lists RAZE_MID; DotaOSS anchors bundle on RAZE_NEAR
                (HeroId::CRYSTAL_MAIDEN, 3), // VPK omits Brilliance Aura; DotaOSS includes 4th slot
                (HeroId::INVOKER, 10), // VPK lists 10 *_ad spells; DotaOSS drafts Quas/Wex/Exort/Invoke
                (HeroId::MORPHLING, 2), // VPK reduced 2-basic pool (served by reduced_draft_pool)
                (HeroId::RUBICK, 3),   // VPK omits Spell Steal; DotaOSS includes 4th slot
                (HeroId::ARC_WARDEN, 3), // VPK omits Tempest Double; DotaOSS includes 4th slot
                (HeroId::MEEPO, 3),    // VPK omits Divided We Stand; DotaOSS includes 4th slot
            ]
        );

        for &(parent, child) in VPK_SCEPTER_GRANTS {
            // Snapfire lists both gobble_up and spit_creep; spit_creep is gobble_up's companion.
            if child == AbilityId::SPIT_CREEP {
                assert!(companion_actions(AbilityId::GOBBLE_UP).contains(&child));
            } else {
                assert_eq!(scepter_granted_ability(parent), Some(child));
            }
        }
        for &(parent, child) in VPK_SHARD_GRANTS {
            assert_eq!(shard_granted_ability(parent), Some(child));
        }

        // Retired non-VPK fallback aliases that contradicted 7029 VPK must stay absent.
        for wrong_scepter in [
            AbilityId::LIGHTNING_BOLT,
            AbilityId::BLUR,
            AbilityId::LIGHTNING_STORM,
        ] {
            assert_eq!(
                scepter_granted_ability(wrong_scepter),
                None,
                "{wrong_scepter:?}"
            );
        }
        for wrong_shard in [
            AbilityId::FREEZING_FIELD,
            AbilityId::REAPERS_SCYTHE,
            AbilityId::THUNDERGODS_WRATH,
            AbilityId::FROST_SHIELD,
            AbilityId::TOMBSTONE,
            AbilityId::WARPATH,
            AbilityId::VISCOUS_NASAL_GOO,
            AbilityId::UNSTABLE_CONCOCTION,
            AbilityId::WINDRUN,
            AbilityId::STATIC_STORM,
        ] {
            assert_eq!(shard_granted_ability(wrong_shard), None, "{wrong_shard:?}");
        }
    }
}
