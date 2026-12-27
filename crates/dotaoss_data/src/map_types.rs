//! Pure geometric and landmark data types imported from Dota map packages (`dota.vpk` and
//! `hero_demo_main.vpk`).

use dotaoss_proto::{Angle, Fixed, ShopZoneView, Team, Vec2};

/// Mid lane index.
pub const LANE_MID: u8 = 0;
/// Top lane index.
pub const LANE_TOP: u8 = 1;
/// Bottom lane index.
pub const LANE_BOT: u8 = 2;

/// Distance south of a Twin Gate where a warped unit exits before clear-space resolution.
pub const WARP_EXIT_SOUTH: i32 = 140;

/// Which Dota 7.42a map revision a replay or forest table belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MapEdition {
    /// Current 7.42a map revision (builds 7023+, `CDemoFileHeader::build_num == 10_996`).
    Current,
    /// Earlier 7.42a map revision up to build 6999 (`CDemoFileHeader::build_num == 10_982`).
    Until6999,
}

impl MapEdition {
    /// Replay header build number (`CDemoFileHeader::build_num`) for builds up to 6999.
    pub const BUILD_UNTIL_6999: i32 = 10_982;
    /// Replay header build number (`CDemoFileHeader::build_num`) for builds from 7023 on.
    pub const BUILD_CURRENT: i32 = 10_996;

    /// Resolves a replay header build number to its known map edition.
    #[must_use]
    pub const fn from_replay_build(header_build: i32) -> Option<Self> {
        match header_build {
            Self::BUILD_UNTIL_6999 => Some(Self::Until6999),
            Self::BUILD_CURRENT => Some(Self::Current),
            _ => None,
        }
    }
}

/// Authored facing yaw and world elevation (`z`, rounded to whole units) of a map building.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildingPose {
    /// Map-authored yaw angle.
    pub facing: Angle,
    /// Map-authored entity elevation `z`, rounded to whole world units.
    pub height: i16,
}

/// A stretch of the ground as the map's volumes bound it: a convex polygon,
/// its corners in turn round it, anticlockwise. Height is not read: what
/// stands over it stands in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PitZone {
    pub corners: &'static [Vec2],
}

impl PitZone {
    /// Whether a spot is in it, its edge included.
    pub fn contains(&self, at: Vec2) -> bool {
        let n = self.corners.len();
        n >= 3
            && (0..n).all(|i| {
                let (a, b) = (self.corners[i], self.corners[(i + 1) % n]);
                let cross = (i128::from(b.x.raw) - i128::from(a.x.raw))
                    * (i128::from(at.y.raw) - i128::from(a.y.raw))
                    - (i128::from(b.y.raw) - i128::from(a.y.raw))
                        * (i128::from(at.x.raw) - i128::from(a.x.raw));
                cross >= 0
            })
    }
}

/// One player start from the map's entity list.
#[derive(Clone, Copy, Debug)]
pub struct HeroStart {
    pub at: Vec2,
    /// The map's one-based team slot, when the start names one.
    pub team_slot: Option<u8>,
}

/// Where a side's couriers stand up, as the game looks it up: by the player's
/// slot in the side, else the side's own spawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CourierSpots {
    /// The side's courier spawn, for a slot that has none of its own.
    pub team: Vec2,
    /// The side's authored courier spawn facing angle.
    pub team_facing: Angle,
    /// The spawns of the side's slots, the first slot's first.
    pub slots: &'static [Vec2],
    /// The authored facing angle of each slot's courier spawn, matching `slots`.
    pub slot_facings: &'static [Angle],
}

/// The size class of a neutral camp: which rosters it draws from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CampKind {
    /// Three creeps, four in the Kobold camp. Six rosters.
    Small,
    /// Two to four creeps. Five rosters.
    Medium,
    /// Two or three creeps. Six rosters.
    Large,
    /// Three creeps of the ancient unit type.
    Ancient,
}

impl CampKind {
    /// How many sizes there are.
    pub const COUNT: usize = 4;
}

const _: () = assert!(CampKind::Ancient as usize + 1 == CampKind::COUNT);

/// A camp's spawn box: the footprint of the map's `trigger_multiple` named
/// like the camp, an axis-aligned rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpawnBox {
    /// The corner of least x and y.
    pub min: Vec2,
    /// The corner of greatest x and y.
    pub max: Vec2,
}

impl SpawnBox {
    /// Whether a point lies in the box, edges included.
    pub fn contains(&self, point: Vec2) -> bool {
        self.min.x <= point.x
            && point.x <= self.max.x
            && self.min.y <= point.y
            && point.y <= self.max.y
    }
}

/// One jungle camp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CampDef {
    /// Where the camp spawns, at the center of its box.
    pub pos: Vec2,
    /// The size class.
    pub kind: CampKind,
    /// Whether lane creeps will engage this camp's neutrals.
    pub pullable: bool,
    /// Whether it stands in a stream (flooded camp with evolving amphibians).
    pub flooded: bool,
    /// The rosters of its size it draws from (`MinSpawnType`, `MaxSpawnType`). `(0, 0)` when flooded.
    pub rosters: (u8, u8),
    /// How many whole sizes a flooded camp grows by (`maxupgradecount`).
    pub evolutions: u8,
    /// Occupancy volume at the minute mark.
    pub spawn_box: SpawnBox,
}

/// One Outpost of a map: where it stands and the side that guards it at the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutpostDef {
    /// Where it stands.
    pub at: Vec2,
    /// The side on whose half it stands.
    pub home: Team,
}

/// One Twin Gate of a map: where it stands, which way it faces, and where a warped unit exits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwinGateDef {
    /// Where it stands.
    pub at: Vec2,
    /// The way it faces.
    pub facing: Angle,
    /// Where a unit carried to it lands before open ground is sought around it.
    pub exit: Vec2,
    /// The side whose visual theme it carries.
    pub look: Team,
}

/// Where a rune spot lies on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuneSpotKind {
    /// A river spot: water and power runes appear here, and the first pair of Bounty Runes.
    River,
    /// A bounty spot in the jungle of a side.
    Jungle(Team),
}

/// One rune spot of a map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuneSpot {
    /// Where runes lie.
    pub at: Vec2,
    /// What appears here.
    pub kind: RuneSpotKind,
}

/// Raw map entity row for a permanent team-conditioned base exit (`npc_dota_base_blocker`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawBaseBlocker {
    pub at: Vec2,
    pub facing: Angle,
    pub team: Team,
    pub height: Fixed,
}

/// A shopkeeper and the counter-clockwise footprint of its trigger volume.
#[derive(Clone, Copy, Debug)]
pub struct ShopZone {
    pub pos: Vec2,
    pub corners: &'static [Vec2],
}

impl ShopZone {
    pub fn view(&self) -> ShopZoneView {
        ShopZoneView {
            pos: self.pos,
            corners: self.corners.to_vec(),
        }
    }
}

/// One node along a `dota_movespeed_modifier_path` stream or lane corridor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamNode {
    pub at: Vec2,
    pub radius: i32,
}

/// A box from its corners' coordinates: least x, least y, greatest x, greatest y.
pub const fn spawn_box(x0: i32, y0: i32, x1: i32, y1: i32) -> SpawnBox {
    SpawnBox {
        min: Vec2::from_ints(x0, y0),
        max: Vec2::from_ints(x1, y1),
    }
}

/// A camp from its fields, in declaration order.
pub const fn camp(
    pos: Vec2,
    kind: CampKind,
    pullable: bool,
    rosters: (u8, u8),
    evolutions: u8,
    spawn_box: SpawnBox,
) -> CampDef {
    CampDef {
        spawn_box,
        pos,
        kind,
        pullable,
        flooded: rosters.1 == 0,
        rosters,
        evolutions,
    }
}

/// A Twin Gate at a world spot in hundredths of a unit, facing `yaw` in hundredths of a degree.
pub const fn twin_gate(
    x_hundredths: i32,
    y_hundredths: i32,
    yaw_hundredths: i32,
    look: Team,
) -> TwinGateDef {
    let at = Vec2 {
        x: Fixed::from_ratio(x_hundredths, 100),
        y: Fixed::from_ratio(y_hundredths, 100),
    };
    TwinGateDef {
        at,
        facing: Angle {
            brads: ((yaw_hundredths as i64 * 65536 + 18_000) / 36_000) as u16,
        },
        exit: Vec2 {
            x: at.x,
            y: Fixed::from_ratio(y_hundredths - WARP_EXIT_SOUTH * 100, 100),
        },
        look,
    }
}

/// A raw base exit row in hundredths of a unit, facing `brads`, with elevation in hundredths.
pub const fn raw_blocker(x: i32, y: i32, brads: u16, team: Team, height: i32) -> RawBaseBlocker {
    RawBaseBlocker {
        at: Vec2 {
            x: Fixed::from_ratio(x, 100),
            y: Fixed::from_ratio(y, 100),
        },
        facing: Angle { brads },
        team,
        height: Fixed::from_ratio(height, 100),
    }
}

/// A raw fixed-point coordinate pair (16 fraction bits) as emitted for shop volumes.
pub const fn shop_point(x_raw: i32, y_raw: i32) -> Vec2 {
    Vec2 {
        x: Fixed { raw: x_raw },
        y: Fixed { raw: y_raw },
    }
}
