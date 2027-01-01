//! What a match's host decides of the map beyond its geometry: which lanes
//! spawn waves, which objectives stand, which runes spawn, shop access, end
//! conditions, respawn rules and sandbox conveniences.
//!
//! Each kind set is a bitmask, one bit a kind; a kind's bit is its variant
//! index, so kinds are append-only like every other wire enum, and a set has
//! room for sixteen.

use serde::{Deserialize, Serialize};

use crate::HeroId;

/// A set of kinds of one rule, one bit a kind.
macro_rules! kind_set {
    ($(#[$doc:meta])* $set:ident of $kind:ident) => {
        $(#[$doc])*
        #[derive(
            Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
        )]
        pub struct $set {
            /// Bit `n` holds the kind whose variant index is `n`.
            pub bits: u16,
        }

        impl $set {
            /// No kind at all.
            pub const NONE: $set = $set { bits: 0 };

            /// Every kind there is.
            pub const ALL: $set = $set {
                bits: (1 << $kind::ALL.len()) - 1,
            };

            /// The set of one kind.
            pub const fn of(kind: $kind) -> $set {
                $set { bits: 1 << kind as u16 }
            }

            /// Whether the set holds a kind.
            pub const fn has(self, kind: $kind) -> bool {
                self.bits & $set::of(kind).bits != 0
            }

            /// The set with a kind added.
            pub const fn with(self, kind: $kind) -> $set {
                $set {
                    bits: self.bits | $set::of(kind).bits,
                }
            }

            /// The kinds both sets hold.
            pub const fn and(self, other: $set) -> $set {
                $set {
                    bits: self.bits & other.bits,
                }
            }

            /// The kinds this set holds and `other` does not, bits that name
            /// no kind included.
            pub const fn without(self, other: $set) -> $set {
                $set {
                    bits: self.bits & !other.bits,
                }
            }

            /// Whether the set holds nothing.
            pub const fn is_empty(self) -> bool {
                self.bits == 0
            }

            /// Whether every bit names a kind.
            pub const fn is_valid(self) -> bool {
                self.without($set::ALL).is_empty()
            }

            /// The kinds it holds, in variant order.
            pub fn iter(self) -> impl Iterator<Item = $kind> {
                $kind::ALL.into_iter().filter(move |kind| self.has(*kind))
            }

            /// The set named by a list of kind names separated by commas, or
            /// `all`, or `none`.
            pub fn parse(text: &str) -> Result<$set, String> {
                match text.trim() {
                    "all" => return Ok($set::ALL),
                    "none" | "" => return Ok($set::NONE),
                    _ => {}
                }
                text.split(',').try_fold($set::NONE, |set, name| {
                    let name = name.trim();
                    $kind::ALL
                        .into_iter()
                        .find(|kind| kind.name() == name)
                        .map(|kind| set.with(kind))
                        .ok_or_else(|| format!("no such kind: {name:?}"))
                })
            }
        }

        impl core::fmt::Display for $set {
            /// The names of its kinds, separated by commas; `none` for none.
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                if self.is_empty() {
                    return f.write_str("none");
                }
                for (at, kind) in self.iter().enumerate() {
                    if at > 0 {
                        f.write_str(",")?;
                    }
                    f.write_str(kind.name())?;
                }
                Ok(())
            }
        }
    };
}

/// One of the map's objectives: what stands on the map besides the lanes,
/// the bases and the jungle camps, as Dota 7.41f has them.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjectiveKind {
    /// Roshan in his pit, and what he drops.
    Roshan,
    /// The Tormentors in their chasms.
    Tormentor,
    /// The Watchers: lanterns a hero lights for its side's vision.
    Watchers,
    /// The Outposts: buildings a side captures and teleports to.
    Outposts,
    /// The Shrines of Wisdom: experience for the side that gathers one.
    Shrines,
    /// The Lotus Pools: healing lotuses a hero plucks by standing in a pool.
    LotusPools,
    /// The Twin Gates: two portals at the map's corners that carry a unit
    /// channelling at one to the other.
    TwinGates,
}

impl ObjectiveKind {
    /// Every kind, in variant order: bit `n` of an [`ObjectiveSet`] is
    /// `ALL[n]`.
    pub const ALL: [ObjectiveKind; 7] = [
        ObjectiveKind::Roshan,
        ObjectiveKind::Tormentor,
        ObjectiveKind::Watchers,
        ObjectiveKind::Outposts,
        ObjectiveKind::Shrines,
        ObjectiveKind::LotusPools,
        ObjectiveKind::TwinGates,
    ];

    /// What a host calls it.
    pub const fn name(self) -> &'static str {
        match self {
            ObjectiveKind::Roshan => "roshan",
            ObjectiveKind::Tormentor => "tormentor",
            ObjectiveKind::Watchers => "watchers",
            ObjectiveKind::Outposts => "outposts",
            ObjectiveKind::Shrines => "shrines",
            ObjectiveKind::LotusPools => "lotus_pools",
            ObjectiveKind::TwinGates => "twin_gates",
        }
    }
}

kind_set!(
    /// Which of the map's objectives a match stands up.
    ObjectiveSet of ObjectiveKind
);

/// One kind of rune, Dota 7.41f's.
///
/// Water and bounty runes take effect at once; the rest are power runes,
/// one of which spawns at a river spot every two minutes from 6:00.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RuneKind {
    /// Mends health and mana at once; at the river spots at 2:00 and 4:00.
    Water,
    /// Gold to whoever takes it; at the jungle bounty spots every 4:00.
    Bounty,
    /// Moves at the haste speed and cannot be slowed below it.
    Haste,
    /// More attack damage and spell damage: Dota's old Double Damage.
    AmplifyDamage,
    /// Shorter cooldowns and cheaper spells.
    Arcane,
    /// Mends a share of health and mana every second until both are full.
    Regeneration,
    /// Two illusions of whoever takes it.
    Illusion,
    /// Fades out of sight until it attacks or casts.
    Invisibility,
    /// A barrier that takes damage before health does.
    Shield,
}

impl RuneKind {
    /// Every kind, in variant order: bit `n` of a [`RuneSet`] is `ALL[n]`.
    pub const ALL: [RuneKind; 9] = [
        RuneKind::Water,
        RuneKind::Bounty,
        RuneKind::Haste,
        RuneKind::AmplifyDamage,
        RuneKind::Arcane,
        RuneKind::Regeneration,
        RuneKind::Illusion,
        RuneKind::Invisibility,
        RuneKind::Shield,
    ];

    /// Whether it is a power rune: one of the two-minute river runes.
    pub const fn is_power(self) -> bool {
        !matches!(self, RuneKind::Water | RuneKind::Bounty)
    }

    /// What a host calls it.
    pub const fn name(self) -> &'static str {
        match self {
            RuneKind::Water => "water",
            RuneKind::Bounty => "bounty",
            RuneKind::Haste => "haste",
            RuneKind::AmplifyDamage => "amplify_damage",
            RuneKind::Arcane => "arcane",
            RuneKind::Regeneration => "regeneration",
            RuneKind::Illusion => "illusion",
            RuneKind::Invisibility => "invisibility",
            RuneKind::Shield => "shield",
        }
    }

    /// The game's own name of the kind: the `DOTA_RUNE_*` constant its scripts pass
    /// (`CreateRune( origin, DOTA_RUNE_HASTE )`).
    pub const fn dota_constant(self) -> &'static str {
        match self {
            RuneKind::Water => "DOTA_RUNE_WATER",
            RuneKind::Bounty => "DOTA_RUNE_BOUNTY",
            RuneKind::Haste => "DOTA_RUNE_HASTE",
            RuneKind::AmplifyDamage => "DOTA_RUNE_DOUBLEDAMAGE",
            RuneKind::Arcane => "DOTA_RUNE_ARCANE",
            RuneKind::Regeneration => "DOTA_RUNE_REGENERATION",
            RuneKind::Illusion => "DOTA_RUNE_ILLUSION",
            RuneKind::Invisibility => "DOTA_RUNE_INVISIBILITY",
            RuneKind::Shield => "DOTA_RUNE_SHIELD",
        }
    }

    /// The kind a `DOTA_RUNE_*` constant of the game's scripts names.
    pub fn from_dota_constant(constant: &str) -> Option<RuneKind> {
        RuneKind::ALL
            .into_iter()
            .find(|kind| kind.dota_constant() == constant)
    }
}

kind_set!(
    /// Which kinds of rune a match spawns.
    RuneSet of RuneKind
);

/// One lane on a map that can spawn creep waves, matching `dotaoss_core::rules::LANE_*` indices.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LaneKind {
    /// Middle lane (index 0).
    Mid,
    /// Top lane (index 1).
    Top,
    /// Bottom lane (index 2).
    Bot,
}

impl LaneKind {
    /// Every lane kind, in variant and lane-index order.
    pub const ALL: [LaneKind; 3] = [LaneKind::Mid, LaneKind::Top, LaneKind::Bot];

    /// Zero-based lane index used by map geometry (`0 = mid`, `1 = top`, `2 = bot`).
    pub const fn index(self) -> u8 {
        self as u8
    }

    /// Converts a zero-based geometric lane index into a [`LaneKind`].
    pub const fn from_index(lane: u8) -> Option<LaneKind> {
        match lane {
            0 => Some(LaneKind::Mid),
            1 => Some(LaneKind::Top),
            2 => Some(LaneKind::Bot),
            _ => None,
        }
    }

    /// What a host calls it.
    pub const fn name(self) -> &'static str {
        match self {
            LaneKind::Mid => "mid",
            LaneKind::Top => "top",
            LaneKind::Bot => "bot",
        }
    }
}

kind_set!(
    /// Which lanes spawn creep waves in a match.
    LaneSet of LaneKind
);

impl LaneSet {
    /// Whether the zero-based geometric lane spawns creep waves.
    pub const fn has_lane(self, lane: u8) -> bool {
        match LaneKind::from_index(lane) {
            Some(kind) => self.has(kind),
            None => false,
        }
    }
}

/// Named match rule presets applied on top of a map's geometry.
///
/// Append-only on the wire.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub enum RulePreset {
    /// Plain default rules for the selected map (`dota` 5v5 or `demo` sandbox).
    #[default]
    Default,
    /// 1v1 Solo Mid rules: mid-only waves, invulnerable side tier-one towers,
    /// two hero deaths or first tower ends the match, 30s pregame, Shadow Fiend default hero.
    SoloMid,
    /// Dota's Hero Demo rules: Roshan, no pregame, fixed 4s respawn at the side's start,
    /// free universal shop with every shop in range everywhere, cheats required.
    HeroDemo,
    /// Dota 7.42a Captains Mode (`GAMEMODE_CM`): structured 14-ban / 10-pick draft
    /// with reserve timers and hero assignment before standard 5v5 gameplay.
    CaptainsMode,
}

impl RulePreset {
    /// Every named preset, in variant order.
    pub const ALL: [RulePreset; 4] = [
        RulePreset::Default,
        RulePreset::SoloMid,
        RulePreset::HeroDemo,
        RulePreset::CaptainsMode,
    ];

    /// Canonical CLI and wire name.
    pub const fn name(self) -> &'static str {
        match self {
            RulePreset::Default => "default",
            RulePreset::SoloMid => "solo_mid",
            RulePreset::HeroDemo => "hero_demo",
            RulePreset::CaptainsMode => "captains_mode",
        }
    }

    /// Whether this preset plays standard 5v5 Dota match rules once the draft completes.
    pub const fn is_standard_dota(self) -> bool {
        matches!(self, RulePreset::Default | RulePreset::CaptainsMode)
    }

    /// Parses a rule preset name, naming the supported values on failure.
    pub fn parse(text: &str) -> Result<RulePreset, String> {
        let trimmed = text.trim();
        RulePreset::ALL
            .into_iter()
            .find(|preset| preset.name() == trimmed)
            .ok_or_else(|| {
                format!(
                    "unsupported rules '{trimmed}'; expected 'default', 'solo_mid', 'hero_demo', or 'captains_mode'"
                )
            })
    }
}

impl core::fmt::Display for RulePreset {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.name())
    }
}

impl core::str::FromStr for RulePreset {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        RulePreset::parse(s)
    }
}

/// Complete match rules layered on top of a map's geometry.
///
/// Sent with [`crate::MatchInfo`] so every client and replay knows the exact rules
/// a match plays by, independently of map geometry.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MatchRules {
    /// Named rule preset this configuration started from.
    pub preset: RulePreset,
    /// Lanes that spawn creep waves.
    pub wave_lanes: LaneSet,
    /// Objectives that stand in the match.
    pub objectives: ObjectiveSet,
    /// Runes that spawn in the match.
    pub runes: RuneSet,
    /// Whether the first bounty runes (horn) and first water runes (2:00) spawn.
    pub opening_runes: bool,
    /// Ticks before the game clock reaches zero (the horn).
    pub pregame_ticks: crate::Ticks,
    /// Whether each shop sells every item (`SetUseUniversalShopMode`).
    pub universal_shop: bool,
    /// How close to a fountain the base shop, stash and selling work, in world units, unless
    /// [`MatchRules::easy_buy`] puts every shop in range.
    pub shop_range: i32,
    /// Whether every shop purchase costs nothing (Hero Demo).
    pub free_purchases: bool,
    /// Hero deaths on one side that lose it the match. Zero means no death limit.
    pub death_limit: u16,
    /// Whether losing any tower loses the match.
    pub tower_ends_it: bool,
    /// Whether side-lane tier-one towers stand invulnerable all match (Solo Mid).
    pub side_towers_invulnerable: bool,
    /// Whether the map's permanent team-conditioned base blockers are active.
    pub base_blockers: bool,
    /// Whether tower/death win conditions settle simultaneously at end-of-tick,
    /// destroy the loser's Ancient, and halt further ticks once decided.
    pub simultaneous_end: bool,
    /// Default hero assigned to a seat that picks none (Shadow Fiend in Solo Mid).
    pub default_hero: Option<HeroId>,
    /// Fixed respawn duration in ticks regardless of level or buyback (Hero Demo: 4s).
    pub fixed_respawn_ticks: Option<crate::Ticks>,
    /// Whether fallen heroes respawn where they fell rather than at their fountain.
    pub respawn_where_fell: bool,
    /// Whether heroes initially spawn at the map's player-start entities rather than
    /// beside their fountain.
    pub use_hero_starts: bool,
    /// Whether the match may only be played with cheats enabled (Hero Demo sandbox).
    pub needs_cheats: bool,
    /// Whether every shop (home, secret) is in range of every unit everywhere: Dota's
    /// `dota_easybuy`, which the Hero Demo's addon turns on. A purchase then lands in the buyer's
    /// inventory wherever it stands, and the stash, selling and the backpack work everywhere.
    pub easy_buy: bool,
}
