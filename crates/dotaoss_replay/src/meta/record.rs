//! The records of a metadata file, and what makes them durable.
//!
//! A file is frames, `u32` little endian length then a postcard [`MetaRecord`], the first the
//! [`MetaHeader`]. The layouts here are listed in `registry/meta.txt`, which a test holds to
//! append-only: a released record, field or variant never changes or moves, and a fact the
//! records cannot tell yet is a new variant or a new [`stat`] id. A reader skips a frame it does
//! not know by its length, and ignores a stat id it does not know. The records carry primitives
//! only, never a wire type, whose layout moves with the wire.

use serde::{Deserialize, Serialize};

/// The first record of every file, frozen: no field is ever added to it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MetaHeader {
    /// [`MetaHeader::MAGIC`].
    pub magic: [u8; 8],
    /// The version of this format the file was written in; raised only if a released layout had
    /// to break, which the append-only rule is there to avoid.
    pub schema: u16,
    /// The wire fingerprint of the build that wrote it: where it came from, never a gate.
    pub wire_fingerprint: u64,
    /// The legacy rules counter; zero for content identities, which the appended
    /// [`MetaRecord::RulesIdentity`] records without changing this frozen header.
    pub rules_version: u32,
    pub match_id: u64,
    pub map: u16,
    /// Ticks per second.
    pub tick_rate: u16,
    /// Ticks before the game clock reaches zero.
    pub pregame_ticks: u32,
    /// How many item ids the match played on, from the first, and the digest of those items:
    /// the catalogue its seats shared, which prices what the file's values were worked out with.
    pub catalogue_items: u16,
    pub catalogue_digest: u64,
}

impl MetaHeader {
    pub const MAGIC: [u8; 8] = *b"dota.met";
    /// The version this build writes.
    pub const SCHEMA: u16 = 2;
}

/// Provenance of a match recording.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Origin {
    /// Recorded natively by `dotaoss_server`. Older files without [`MetaRecord::Origin`] default to
    /// this value.
    #[default]
    LiveServer,
    /// Converted from a Dota 2 Source 2 `.dem` replay.
    DotaDem,
}

impl Origin {
    /// Kept in step with the append-only registry by the layout contract.
    pub(crate) const LAST_KIND: u32 = 1;
}

/// Who did a thing in the match.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// A seat's hero, by slot.
    Hero(u8),
    /// Anything else: a creep, a building.
    Other,
}

/// Kind of step recorded in [`MetaRecord::DraftStep`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DraftStepKind {
    Ban,
    Pick,
    AbilityPick,
    Captain,
}

impl DraftStepKind {
    /// Kept in step with the append-only registry by the layout contract.
    pub(crate) const LAST_KIND: u32 = 3;
}

/// A fact of the match.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum MetaRecord {
    Header(MetaHeader),
    /// A seat, once at the start.
    Seat {
        slot: u8,
        /// 0 Radiant, 1 Dire.
        team: u8,
        /// The hero's id.
        hero: u16,
    },
    /// What a seat held and had earned at a tick: one for every seat at the start of each
    /// whole game minute, and at the end. `(stat id, value)`, see [`stat`].
    Sample {
        tick: u32,
        slot: u8,
        #[serde(deserialize_with = "dotaoss_proto::deserialize_bounded_seq::<_, _, 64>")]
        stats: Vec<(u16, i64)>,
    },
    /// A hero fell: a seat's, or one the match created for no seat.
    Kill {
        tick: u32,
        victim: Who,
        killer: Option<Who>,
        /// The gold the kill paid its killer's seat.
        gold: i32,
    },
    /// A seat bought an item.
    Purchase {
        tick: u32,
        slot: u8,
        item: u16,
    },
    /// A hero gained a level.
    LevelUp {
        tick: u32,
        slot: u8,
        level: u8,
    },
    /// A building fell, with its map location merged inline in schema 2.
    Structure {
        tick: u32,
        /// The wire's unit kind, by its index (`Tower`, `Barracks`, `Ancient`, …).
        kind: u8,
        /// The side that lost it: 0 Radiant, 1 Dire.
        team: u8,
        lane: Option<u8>,
        tier: Option<u8>,
        ranged: Option<bool>,
    },
    /// What a seat's hero held at the end: hero inventory (6), backpack (3), town portal (1),
    /// stash (6), courier (6), neutral artifact (1), neutral enchantment (1), each an item id.
    Inventory {
        tick: u32,
        slot: u8,
        #[serde(deserialize_with = "dotaoss_proto::deserialize_bounded_seq::<_, _, 32>")]
        items: Vec<Option<u16>>,
    },
    /// The match was decided.
    End {
        tick: u32,
        /// 0 Radiant, 1 Dire; none for a draw.
        winner: Option<u8>,
    },
    /// The complete content identity of the rules, recorded after the header.
    RulesIdentity {
        identity: u64,
    },
    /// A seated player explicitly left for good, at the server's acceptance tick.
    Leave {
        tick: u32,
        slot: u8,
    },
    /// Public profile provenance; never authority to contact the named service.
    Profiles {
        #[serde(deserialize_with = "super::profiles::read_matchmaker")]
        matchmaker: Option<String>,
        #[serde(deserialize_with = "super::profiles::read_seats")]
        seats: Vec<(u8, Option<u64>)>,
    },
    /// The same public seat fact stored in the game recording.
    SeatIdentity(SeatIdentity),
    /// The authoritative match rules layered on top of the map geometry.
    MatchRules(MatchRulesMeta),
    /// Provenance of the recording. Older files omit this record and default to
    /// [`Origin::LiveServer`].
    Origin(Origin),
    /// A seek target observed from Dota's replay transport, and the converted snapshot that
    /// presents the corresponding demo state.
    DotaHighlight {
        tick: u32,
        demo_tick: u32,
    },
    /// The original demo's team showcase preceding the first converted gameplay snapshot.
    DotaShowcase(DotaShowcase),
    /// A cosmetic worn by a showcased hero. Economy account and instance IDs stay in the demo.
    DotaShowcaseWearable {
        slot: u8,
        equip_slot: u32,
        item_def: u32,
        style: Option<u32>,
    },
    /// A Zstandard frame of the replay that a player may start reading at: it begins at byte
    /// `offset` of the file with a [`dotaoss_proto::ReplayRecord::Keyframe`] of `tick`.
    Keyframe {
        tick: u32,
        offset: u64,
    },
    /// The name a Dota demo gives one side (`team` 0 for Radiant, 1 for Dire): a registered
    /// team's name, which its victory is announced by.
    DotaTeamName {
        team: u8,
        #[serde(deserialize_with = "read_team_name")]
        name: String,
    },
    /// Unified draft opener shared by live servers and replay converters.
    DraftOpened {
        /// Game mode code (Dota's `DOTA_GameMode` or lobby rule preset mode).
        mode: u32,
        /// 0 Radiant, 1 Dire; absent when no team holds first pick.
        first_pick: Option<u8>,
    },
    /// One chronological step in the draft (ban, pick, ability pick, or captain claim).
    DraftStep {
        /// Milliseconds elapsed since the lobby opened.
        at_ms: u32,
        kind: DraftStepKind,
        /// 0 Radiant, 1 Dire; absent for side-less bans.
        team: Option<u8>,
        slot: Option<u8>,
        hero: Option<u16>,
        ability: Option<u16>,
    },
    /// Chronological transition into a draft phase (see [`crate::draft::phase`]).
    DraftPhase {
        /// Milliseconds elapsed since the lobby opened.
        at_ms: u32,
        phase: u8,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DotaShowcase {
    pub start_demo_tick: u32,
    /// The first demo tick after the showcase.
    pub end_demo_tick: u32,
    /// Radiant then Dire. A missing scene is not replaced with a different item.
    pub scenes: [Option<DotaShowcaseScene>; 2],
    #[serde(deserialize_with = "dotaoss_proto::deserialize_bounded_seq::<_, _, 10>")]
    pub players: Vec<DotaShowcasePlayer>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DotaShowcaseScene {
    /// The installed game's economy item defining the team's scene.
    pub item_def: u32,
    /// The recorded team showcase duration, in demo ticks.
    pub duration_ticks: u32,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DotaShowcasePlayer {
    pub slot: u8,
    /// The hero selected when the showcase began, before any later pregame swaps.
    pub hero: u16,
    pub hero_badge_xp: Option<u32>,
    /// The demo's three accolade type and data pairs, in their authored order.
    pub accolades: [Option<(i32, u64)>; 3],
}

/// Durable primitive encoding of `dotaoss_proto::MatchRules` so a later wire
/// change never shifts released metadata files.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchRulesMeta {
    /// Named preset (`0 = default`, `1 = solo_mid`, `2 = hero_demo`, `3 = captains_mode`).
    pub preset: u8,
    /// Bitmask of lanes spawning creep waves (`LaneSet::bits`).
    pub wave_lanes: u16,
    /// Bitmask of enabled objectives (`ObjectiveSet::bits`).
    pub objectives: u16,
    /// Bitmask of enabled runes (`RuneSet::bits`).
    pub runes: u16,
    pub opening_runes: bool,
    pub universal_shop: bool,
    pub shop_range: i32,
    pub free_purchases: bool,
    pub death_limit: u16,
    pub tower_ends_it: bool,
    pub side_towers_invulnerable: bool,
    pub base_blockers: bool,
    pub simultaneous_end: bool,
    pub default_hero: Option<u16>,
    pub fixed_respawn_ticks: Option<u32>,
    pub respawn_where_fell: bool,
    pub use_hero_starts: bool,
    pub needs_cheats: bool,
}

/// A seat's public identity: the fact the wire's `SeatIdentity` tells, in this format's own
/// layout, so a field the wire appends later never shifts a file's bytes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SeatIdentity {
    pub slot: SlotId,
    #[serde(deserialize_with = "read_seat_name")]
    pub name: String,
    pub bot: bool,
    #[serde(deserialize_with = "read_version")]
    pub version: Option<String>,
}

/// A seat, by its slot: a [`SeatIdentity`]'s, laid out as the wire's slot was when the record was
/// released.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotId(pub u8);

/// The longest seat name schema 1 holds, in bytes. The format's own, as the next: a wire that
/// later takes other names does not change what a released file holds.
pub const MAX_SEAT_NAME_BYTES: usize = 32;
/// The longest seat version schema 1 holds, in bytes.
pub const MAX_SEAT_VERSION_BYTES: usize = 32;

/// Whether schema 1 holds `version`: 1 to [`MAX_SEAT_VERSION_BYTES`] printable ASCII bytes and
/// spaces, none of them leading or trailing.
pub fn valid_seat_version(version: &str) -> bool {
    (1..=MAX_SEAT_VERSION_BYTES).contains(&version.len())
        && version == version.trim()
        && version
            .bytes()
            .all(|byte| byte.is_ascii_graphic() || byte == b' ')
}

/// The longest team name schema 1 holds, in bytes: Dota's `m_szTeamname` is a `char[129]`.
pub const MAX_TEAM_NAME_BYTES: usize = 128;

/// A team name, refused by its length before its bytes are copied.
fn read_team_name<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    use serde::de::{Error, Visitor};
    use std::fmt;
    struct Name;
    impl Visitor<'_> for Name {
        type Value = String;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "a team name of at most {MAX_TEAM_NAME_BYTES} bytes")
        }
        fn visit_str<E: Error>(self, value: &str) -> Result<String, E> {
            if value.len() > MAX_TEAM_NAME_BYTES {
                return Err(E::invalid_length(value.len(), &self));
            }
            Ok(value.to_owned())
        }
    }
    deserializer.deserialize_str(Name)
}

/// A seat name, refused by its length before its bytes are copied.
fn read_seat_name<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    use serde::de::{Error, Visitor};
    use std::fmt;
    struct Name;
    impl Visitor<'_> for Name {
        type Value = String;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "a seat name of at most {MAX_SEAT_NAME_BYTES} bytes")
        }
        fn visit_str<E: Error>(self, value: &str) -> Result<String, E> {
            if value.len() > MAX_SEAT_NAME_BYTES {
                return Err(E::invalid_length(value.len(), &self));
            }
            Ok(value.to_owned())
        }
    }
    deserializer.deserialize_str(Name)
}

/// An optional version, refused by its length before its bytes are copied, and refused unless
/// schema 1 holds it.
fn read_version<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    use serde::de::{Error, Visitor};
    use std::fmt;
    struct Optional;
    struct Version;
    impl Visitor<'_> for Version {
        type Value = String;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(
                f,
                "a valid version of at most {MAX_SEAT_VERSION_BYTES} bytes"
            )
        }
        fn visit_str<E: Error>(self, value: &str) -> Result<String, E> {
            if value.len() > MAX_SEAT_VERSION_BYTES {
                return Err(E::invalid_length(value.len(), &self));
            }
            if !valid_seat_version(value) {
                return Err(E::custom("invalid version"));
            }
            Ok(value.to_owned())
        }
    }
    impl<'de> Visitor<'de> for Optional {
        type Value = Option<String>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an optional version")
        }
        fn visit_none<E: Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_some<D: serde::Deserializer<'de>>(
            self,
            deserializer: D,
        ) -> Result<Self::Value, D::Error> {
            deserializer.deserialize_str(Version).map(Some)
        }
    }
    deserializer.deserialize_option(Optional)
}

impl MetaRecord {
    /// Kept in step with the append-only registry by the layout contract.
    pub(crate) const LAST_KIND: u32 = 22;
    /// Wire discriminant of [`MetaRecord::Origin`], checked for forward-compatible future origins.
    pub(crate) const ORIGIN_KIND: u32 = 14;
    /// Wire discriminant of [`MetaRecord::DraftStep`], checked for forward-compatible step kinds.
    pub(crate) const DRAFT_STEP_KIND: u32 = 21;
}

/// The ids of the values of a [`MetaRecord::Sample`]. Append-only: a retired id stays reserved.
pub mod stat {
    /// Gold in hand.
    pub const GOLD: u16 = 0;
    /// Gold earned over the match, spent or not; only in the sample at the end.
    pub const GOLD_EARNED: u16 = 1;
    /// Gold in hand and the value of everything carried and stashed.
    pub const NET_WORTH: u16 = 2;
    /// Experience earned.
    pub const XP: u16 = 3;
    pub const LEVEL: u16 = 4;
    pub const KILLS: u16 = 5;
    pub const DEATHS: u16 = 6;
    pub const ASSISTS: u16 = 7;
    pub const LAST_HITS: u16 = 8;
    pub const DENIES: u16 = 9;
    /// Damage dealt to enemy heroes.
    pub const HERO_DAMAGE: u16 = 10;
    /// Damage dealt to enemy buildings.
    pub const STRUCTURE_DAMAGE: u16 = 11;
    /// Health the seat's units restored to hero bodies other than the restoring unit itself,
    /// illusions and the Spirit Bear included, whichever side the recipient is on.
    pub const HEALING: u16 = 12;
}
