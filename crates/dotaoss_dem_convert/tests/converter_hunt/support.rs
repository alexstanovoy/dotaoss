//! Synthetic Source 2 `.dem` builder and replay validation harness for converter parity tests.

#![allow(
    dead_code,
    reason = "each integration test crate includes this shared helper and uses a subset of it"
)]

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use dotadem::{FieldOp, Handle};
use dotaoss_client_sdk::{ClientSession, MatchStatic, SessionOptions};
use dotaoss_core::projection::SideProjector;
use dotaoss_dem_convert::{ConvertOptions, ConvertStats, convert_reader};
use dotaoss_proto::{
    EventKind, FrameReader, ReplayRecord, ServerMsg, SlotId, SlotOrder, Team, WorldView,
};
use dotaoss_replay::meta::{MetaRecord, decode as decode_meta};
use dotaoss_replay::reader::{UnpackedReplay, meta_in_replay};

pub const DEM_STOP: u32 = 0;
pub const DEM_FILE_HEADER: u32 = 1;
pub const DEM_SYNC_TICK: u32 = 3;
pub const DEM_SEND_TABLES: u32 = 4;
pub const DEM_CLASS_INFO: u32 = 5;
pub const DEM_STRING_TABLES: u32 = 6;
pub const DEM_PACKET: u32 = 7;
pub const DEM_SIGNON_PACKET: u32 = 8;
pub const NO_TICK: u32 = u32::MAX;

pub const NET_TICK: u32 = 4;
pub const SVC_SERVER_INFO: u32 = 40;
pub const SVC_CREATE_STRING_TABLE: u32 = 44;
pub const SVC_UPDATE_STRING_TABLE: u32 = 45;
pub const SVC_PACKET_ENTITIES: u32 = 55;
pub const DOTA_UM_CHAT_EVENT: u32 = 466;
pub const DOTA_UM_COMBAT_LOG_BULK_DATA: u32 = 470;
pub const DOTA_UM_CREATE_LINEAR_PROJECTILE: u32 = 471;
pub const DOTA_UM_DESTROY_LINEAR_PROJECTILE: u32 = 472;
pub const DOTA_UM_DODGE_TRACKING_PROJECTILES: u32 = 473;
pub const DOTA_UM_PARTICLE_MANAGER: u32 = 489;
pub const DOTA_UM_CHAT_WHEEL: u32 = 501;
pub const DOTA_UM_TE_PROJECTILE: u32 = 518;
pub const DOTA_UM_TE_PROJECTILE_LOC: u32 = 519;
pub const DOTA_UM_SPECTATOR_UNIT_ORDERS: u32 = 547;
pub const DOTA_UM_COMBAT_LOG_DATA_HLTV: u32 = 554;
pub const DOTA_UM_TE_DESTROY_PROJECTILE: u32 = 571;
pub const DOTA_UM_CHAT_MESSAGE: u32 = 612;

/// String table ID of `ActiveModifiers` created in `SyntheticDemo::build`.
pub const ST_ACTIVE_MODIFIERS: i32 = 5;

pub const HEADER_BUILD: u32 = dotaoss_dem_convert::SUPPORTED_BUILD_NUM as u32;
pub const CLASS_ID_BITS: u32 = 7;
pub const MAX_CLASSES: i32 = 96;

pub const TEAM_RADIANT: i32 = 2;
pub const TEAM_DIRE: i32 = 3;
pub const TEAM_NEUTRAL: i32 = 4;

pub const S2_ROOTED: u64 = 1 << 0;
pub const S2_DISARMED: u64 = 1 << 1;
pub const S2_ATTACK_IMMUNE: u64 = 1 << 2;
pub const S2_SILENCED: u64 = 1 << 3;
pub const S2_MUTED: u64 = 1 << 4;
pub const S2_STUNNED: u64 = 1 << 5;
pub const S2_HEXED: u64 = 1 << 6;
pub const S2_INVISIBLE: u64 = 1 << 7;
pub const S2_INVULNERABLE: u64 = 1 << 8;
pub const S2_MAGIC_IMMUNE: u64 = 1 << 9;
pub const S2_FLYING: u64 = 1 << 26;
pub const S2_PASSIVES_DISABLED: u64 = 1 << 30;
pub const S2_OUT_OF_GAME: u64 = 1 << 33;
pub const S2_FLYING_FOR_PATHING: u64 = 1 << 35;
pub const S2_TRUESIGHT_IMMUNE: u64 = 1 << 36;
pub const S2_TETHERED: u64 = 1 << 45;
pub const S2_FEARED: u64 = 1 << 47;
pub const S2_TAUNTED: u64 = 1 << 48;
pub const S2_DEBUFF_IMMUNE: u64 = 1 << 56;

/// Field paths on `CDOTABaseAbility` for delta updates.
pub const ABILITY_HIDDEN: &[u16] = &[4];

// Fixed core class IDs.
pub const CLS_GAMERULES: u32 = 0;
pub const CLS_PLAYER_RESOURCE: u32 = 1;
pub const CLS_DATA_RADIANT: u32 = 2;
pub const CLS_DATA_DIRE: u32 = 3;
pub const CLS_PLAYER_CONTROLLER: u32 = 4;
pub const CLS_ABILITY: u32 = 5;
pub const CLS_ITEM: u32 = 6;
pub const CLS_CREEP_LANE: u32 = 7;
pub const CLS_COURIER: u32 = 8;
pub const CLS_TORMENTOR: u32 = 9;
pub const CLS_OUTPOST: u32 = 10;
pub const CLS_TWIN_GATE: u32 = 11;
pub const CLS_TOWER: u32 = 12;
pub const CLS_ADDITIVE: u32 = 13;
pub const CLS_COSMIC_HORROR: u32 = 14;
pub const CLS_SPIRIT_BEAR: u32 = 15;
pub const CLS_GROUND_ITEM: u32 = 16;
pub const CLS_TIDEHUNTER_FISH: u32 = 17;
pub const CLS_ROSHAN: u32 = 18;
pub const CLS_RUNE: u32 = 19;
pub const CLS_SHOP: u32 = 20;
pub const CLS_SUMMON: u32 = 21;
pub const CLS_THINKER: u32 = 22;
pub const CLS_UNDERLORD_PORTAL: u32 = 23;
pub const CLS_UNDERLORD_PORTAL_WARP: u32 = 24;
pub const CLS_NPC_SHOP: u32 = 25;
pub const CLS_LOTUS_POOL: u32 = 26;
pub const CLS_TEMP_TREE: u32 = 27;
pub const CLS_CREEP_NEUTRAL: u32 = 28;
pub const CLS_BARRACKS: u32 = 29;

/// Hero class descriptor for registering arbitrary heroes in a synthetic recording.
#[derive(Clone, Copy)]
pub struct HeroClass {
    pub class_name: &'static str,
    pub valve_id: i32,
}

pub const HERO_ANTIMAGE: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_AntiMage",
    valve_id: 1,
};
pub const HERO_LINA: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Lina",
    valve_id: 25,
};
pub const HERO_TINY: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Tiny",
    valve_id: 19,
};
pub const HERO_KUNKKA: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Kunkka",
    valve_id: 23,
};
pub const HERO_RIKI: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Riki",
    valve_id: 32,
};
pub const HERO_QUEEN_OF_PAIN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_QueenOfPain",
    valve_id: 39,
};
pub const HERO_VIPER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Viper",
    valve_id: 47,
};
pub const HERO_BROODMOTHER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Broodmother",
    valve_id: 61,
};
pub const HERO_NYX_ASSASSIN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Nyx_Assassin",
    valve_id: 88,
};
pub const HERO_TROLL_WARLORD: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_TrollWarlord",
    valve_id: 95,
};
pub const HERO_SKYWRATH_MAGE: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Skywrath_Mage",
    valve_id: 101,
};
pub const HERO_WINTER_WYVERN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Winter_Wyvern",
    valve_id: 112,
};
pub const HERO_PANGOLIER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Pangolier",
    valve_id: 120,
};
pub const HERO_CRYSTAL_MAIDEN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_CrystalMaiden",
    valve_id: 5,
};
pub const HERO_MORPHLING: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Morphling",
    valve_id: 10,
};
pub const HERO_CLOCKWERK: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Rattletrap",
    valve_id: 51,
};
pub const HERO_CHAOS_KNIGHT: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_ChaosKnight",
    valve_id: 81,
};
pub const HERO_VISAGE: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Visage",
    valve_id: 92,
};
pub const HERO_BRISTLEBACK: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Bristleback",
    valve_id: 99,
};
pub const HERO_VENGEFUL: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_VengefulSpirit",
    valve_id: 20,
};
pub const HERO_RAZOR: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Razor",
    valve_id: 15,
};
pub const HERO_STORM_SPIRIT: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_StormSpirit",
    valve_id: 17,
};
pub const HERO_LUNA: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Luna",
    valve_id: 48,
};
pub const HERO_ALCHEMIST: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Alchemist",
    valve_id: 73,
};
pub const HERO_LEGION_COMMANDER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Legion_Commander",
    valve_id: 104,
};
pub const HERO_MARCI: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Marci",
    valve_id: 136,
};
pub const HERO_BEX: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Bex",
    valve_id: 150,
};
pub const HERO_TECHIES: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Techies",
    valve_id: 105,
};
pub const HERO_DOOM: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_DoomBringer",
    valve_id: 69,
};
pub const HERO_WEAVER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Weaver",
    valve_id: 63,
};
pub const HERO_SHADOW_FIEND: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Nevermore",
    valve_id: 11,
};
pub const HERO_LONE_DRUID: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_LoneDruid",
    valve_id: 80,
};
pub const HERO_DRAGON_KNIGHT: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_DragonKnight",
    valve_id: 49,
};
pub const HERO_LIFE_STEALER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Life_Stealer",
    valve_id: 54,
};
pub const HERO_ANCIENT_APPARITION: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_AncientApparition",
    valve_id: 68,
};
pub const HERO_OBSIDIAN_DESTROYER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Obsidian_Destroyer",
    valve_id: 76,
};
pub const HERO_MUERTA: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Muerta",
    valve_id: 138,
};
pub const HERO_TIDEHUNTER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Tidehunter",
    valve_id: 29,
};
pub const HERO_SHADOW_SHAMAN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_ShadowShaman",
    valve_id: 27,
};
pub const HERO_ABADDON: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Abaddon",
    valve_id: 102,
};
pub const HERO_UNDERLORD: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_AbyssalUnderlord",
    valve_id: 108,
};
pub const HERO_MARS: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Mars",
    valve_id: 129,
};
pub const HERO_SLARDAR: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Slardar",
    valve_id: 28,
};
pub const HERO_LION: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Lion",
    valve_id: 26,
};
pub const HERO_WITCH_DOCTOR: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_WitchDoctor",
    valve_id: 30,
};
pub const HERO_SNIPER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Sniper",
    valve_id: 35,
};
pub const HERO_NECROPHOS: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Necrolyte",
    valve_id: 36,
};
pub const HERO_PUGNA: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Pugna",
    valve_id: 45,
};
pub const HERO_SILENCER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Silencer",
    valve_id: 75,
};
pub const HERO_MONKEY_KING: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_MonkeyKing",
    valve_id: 114,
};
pub const HERO_GRIMSTROKE: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Grimstroke",
    valve_id: 121,
};
pub const HERO_HOODWINK: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Hoodwink",
    valve_id: 123,
};
pub const HERO_AXE: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Axe",
    valve_id: 2,
};
pub const HERO_BLOODSEEKER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Bloodseeker",
    valve_id: 4,
};
pub const HERO_MIRANA: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Mirana",
    valve_id: 9,
};
pub const HERO_PUDGE: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Pudge",
    valve_id: 14,
};
pub const HERO_WARLOCK: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Warlock",
    valve_id: 37,
};
pub const HERO_PHOENIX: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Phoenix",
    valve_id: 110,
};
pub const HERO_TERRORBLADE: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Terrorblade",
    valve_id: 109,
};
pub const HERO_ENIGMA: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Enigma",
    valve_id: 33,
};
pub const HERO_MEEPO: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Meepo",
    valve_id: 82,
};
pub const HERO_KEZ: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Kez",
    valve_id: 145,
};
pub const HERO_PUCK: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Puck",
    valve_id: 13,
};
pub const HERO_INVOKER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Invoker",
    valve_id: 74,
};
pub const HERO_ARC_WARDEN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_ArcWarden",
    valve_id: 113,
};
pub const HERO_SVEN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Sven",
    valve_id: 18,
};
pub const HERO_DARK_SEER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_DarkSeer",
    valve_id: 55,
};
pub const HERO_PHANTOM_ASSASSIN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_PhantomAssassin",
    valve_id: 44,
};
pub const HERO_HUSKAR: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Huskar",
    valve_id: 59,
};
pub const HERO_BOUNTY_HUNTER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_BountyHunter",
    valve_id: 62,
};
pub const HERO_RUBICK: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Rubick",
    valve_id: 86,
};
pub const HERO_RINGMASTER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Ringmaster",
    valve_id: 131,
};
pub const HERO_SLARK: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Slark",
    valve_id: 93,
};
pub const HERO_BANE: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Bane",
    valve_id: 3,
};
pub const HERO_LYCAN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Lycan",
    valve_id: 77,
};
pub const HERO_UNDYING: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Undying",
    valve_id: 85,
};
pub const HERO_DAWNBREAKER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Dawnbreaker",
    valve_id: 135,
};
pub const HERO_SPIRIT_BREAKER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_SpiritBreaker",
    valve_id: 71,
};
pub const HERO_DEATH_PROPHET: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_DeathProphet",
    valve_id: 43,
};
pub const HERO_CENTAUR: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Centaur",
    valve_id: 96,
};
pub const HERO_DISRUPTOR: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Disruptor",
    valve_id: 87,
};
pub const HERO_SHADOW_DEMON: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Shadow_Demon",
    valve_id: 79,
};
pub const HERO_TEMPLAR_ASSASSIN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_TemplarAssassin",
    valve_id: 46,
};
pub const HERO_EARTHSHAKER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Earthshaker",
    valve_id: 7,
};
pub const HERO_SAND_KING: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_SandKing",
    valve_id: 16,
};
pub const HERO_EMBER_SPIRIT: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_EmberSpirit",
    valve_id: 106,
};
pub const HERO_ELDER_TITAN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Elder_Titan",
    valve_id: 103,
};
pub const HERO_SNAPFIRE: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Snapfire",
    valve_id: 128,
};
pub const HERO_DROW_RANGER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_DrowRanger",
    valve_id: 6,
};
pub const HERO_BATRIDER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Batrider",
    valve_id: 65,
};
pub const HERO_NAGA_SIREN: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Naga_Siren",
    valve_id: 89,
};
pub const HERO_LICH: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Lich",
    valve_id: 31,
};
pub const HERO_VOID_SPIRIT: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Void_Spirit",
    valve_id: 126,
};
pub const HERO_TREANT: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Treant",
    valve_id: 83,
};
pub const HERO_PRIMAL_BEAST: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_PrimalBeast",
    valve_id: 137,
};
pub const HERO_VENOMANCER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Venomancer",
    valve_id: 40,
};

pub fn varint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while value >= 0x80 {
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
    out
}

pub fn pb_varint(number: u32, value: u64) -> Vec<u8> {
    let mut out = varint(u64::from(number) << 3);
    out.extend(varint(value));
    out
}

pub fn pb_i32(number: u32, value: i32) -> Vec<u8> {
    pb_varint(number, i64::from(value) as u64)
}

pub fn pb_sint32(number: u32, value: i32) -> Vec<u8> {
    let zigzag = ((value << 1) ^ (value >> 31)) as u32;
    pb_varint(number, u64::from(zigzag))
}

pub fn pb_bytes(number: u32, bytes: &[u8]) -> Vec<u8> {
    let mut out = varint((u64::from(number) << 3) | 2);
    out.extend(varint(bytes.len() as u64));
    out.extend_from_slice(bytes);
    out
}

pub fn pb_text(number: u32, value: &str) -> Vec<u8> {
    pb_bytes(number, value.as_bytes())
}

pub fn pb_f32(number: u32, value: f32) -> Vec<u8> {
    let mut out = varint((u64::from(number) << 3) | 5);
    out.extend_from_slice(&value.to_le_bytes());
    out
}

pub fn pb_fixed64(number: u32, value: u64) -> Vec<u8> {
    let mut out = varint((u64::from(number) << 3) | 1);
    out.extend_from_slice(&value.to_le_bytes());
    out
}

pub fn pb_msg(fields: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for field in fields {
        out.extend_from_slice(field);
    }
    out
}

pub fn dem_frame(command: u32, tick: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(varint(u64::from(command)));
    out.extend(varint(u64::from(tick)));
    out.extend(varint(payload.len() as u64));
    out.extend_from_slice(payload);
    out
}

pub fn dem_file_header(build: u32) -> Vec<u8> {
    let header = pb_msg(&[pb_bytes(1, b"PBDEMS2\0"), pb_varint(13, u64::from(build))]);
    dem_frame(DEM_FILE_HEADER, NO_TICK, &header)
}

#[derive(Default)]
pub struct BitWriter {
    bytes: Vec<u8>,
    bit_pos: usize,
}

impl BitWriter {
    pub fn bits(&mut self, value: u32, count: u32) -> &mut Self {
        for bit in 0..count {
            let byte_index = self.bit_pos / 8;
            let bit_index = self.bit_pos % 8;
            if byte_index == self.bytes.len() {
                self.bytes.push(0);
            }
            if (value >> bit) & 1 != 0 {
                self.bytes[byte_index] |= 1 << bit_index;
            }
            self.bit_pos += 1;
        }
        self
    }

    pub fn bytes(&mut self, data: &[u8]) -> &mut Self {
        for &byte in data {
            self.bits(u32::from(byte), 8);
        }
        self
    }

    pub fn varint32(&mut self, mut value: u32) -> &mut Self {
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            self.bits(u32::from(byte | if value != 0 { 0x80 } else { 0 }), 8);
            if value == 0 {
                return self;
            }
        }
    }

    pub fn varint64(&mut self, mut value: u64) -> &mut Self {
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            self.bits(u32::from(byte | if value != 0 { 0x80 } else { 0 }), 8);
            if value == 0 {
                return self;
            }
        }
    }

    pub fn signed_varint32(&mut self, value: i32) -> &mut Self {
        let zigzag = ((value << 1) ^ (value >> 31)) as u32;
        self.varint32(zigzag)
    }

    pub fn ubitvar(&mut self, value: u32) -> &mut Self {
        let (code, extra_bits) = if value < 16 {
            (0, 0)
        } else if value < 256 {
            (1, 4)
        } else if value < 4096 {
            (2, 8)
        } else {
            (3, 28)
        };
        self.bits(value & 0x0f, 4).bits(code, 2);
        if extra_bits > 0 {
            self.bits(value >> 4, extra_bits);
        }
        self
    }

    fn path_count(&mut self, value: u32) -> &mut Self {
        let widths = [2, 4, 10, 17, 31];
        let class = widths
            .iter()
            .position(|&width| u64::from(value) < (1u64 << width))
            .expect("path count fits 31 bits");
        for _ in 0..class {
            self.bits(0, 1);
        }
        if class < 4 {
            self.bits(1, 1);
        }
        self.bits(value, widths[class])
    }

    fn field_op(&mut self, op: FieldOp) -> &mut Self {
        let (code, length) = op.code();
        for bit in 0..length {
            self.bits(((code >> bit) & 1) as u32, 1);
        }
        self
    }

    pub fn write_paths(&mut self, paths: &[&[u16]]) -> &mut Self {
        let mut previous: Vec<i64> = vec![-1];
        for path in paths {
            let cur: Vec<i64> = path.iter().map(|&c| i64::from(c)).collect();
            let push = cur.len() > previous.len();
            if push {
                self.field_op(FieldOp::PushNAndNonTopographical);
            } else {
                self.field_op(FieldOp::PopNAndNonTopographical)
                    .path_count((previous.len() - cur.len()) as u32);
            }
            let shared = cur.len().min(previous.len());
            for level in 0..shared {
                let delta = cur[level] - previous[level];
                if delta == 0 {
                    self.bits(0, 1);
                } else {
                    let adj = delta - i64::from(push);
                    self.bits(1, 1).varint32(((adj << 1) ^ (adj >> 63)) as u32);
                }
            }
            if push {
                self.ubitvar((cur.len() - previous.len()) as u32);
                for &component in &cur[previous.len()..] {
                    self.path_count(component as u32);
                }
            }
            previous = cur;
        }
        self.field_op(FieldOp::FieldPathEncodeFinish)
    }

    pub fn net_message(&mut self, kind: u32, payload: &[u8]) -> &mut Self {
        self.ubitvar(kind)
            .varint32(payload.len() as u32)
            .bytes(payload)
    }

    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

#[derive(Clone, Copy)]
pub enum Val {
    I32(i32),
    U32(u32),
    U64(u64),
    F32(f32),
    Bool(bool),
}

pub type FieldWrite = (&'static [u16], Val);

fn write_val(writer: &mut BitWriter, value: Val) {
    match value {
        Val::I32(v) => {
            writer.signed_varint32(v);
        }
        Val::U32(v) => {
            writer.varint32(v);
        }
        Val::U64(v) => {
            writer.varint64(v);
        }
        Val::F32(v) => {
            writer.bits(v.to_bits(), 32);
        }
        Val::Bool(v) => {
            writer.bits(u32::from(v), 1);
        }
    }
}

fn write_entity_fields(writer: &mut BitWriter, entries: &[(&[u16], Val)]) {
    let paths: Vec<&[u16]> = entries.iter().map(|&(path, _)| path).collect();
    writer.write_paths(&paths);
    for &(_, val) in entries {
        write_val(writer, val);
    }
}

enum EntityOp<'a> {
    Create {
        class: u32,
        serial: u32,
        values: &'a [(&'a [u16], Val)],
    },
    Update {
        values: &'a [(&'a [u16], Val)],
    },
    Delete,
}

fn encode_packet_entities(entries: &[(u32, EntityOp<'_>)], delta_from: Option<i32>) -> Vec<u8> {
    let mut writer = BitWriter::default();
    let mut prev: i64 = -1;
    for &(index, ref op) in entries {
        writer.ubitvar((i64::from(index) - prev - 1) as u32);
        prev = i64::from(index);
        match op {
            EntityOp::Create {
                class,
                serial,
                values,
            } => {
                writer
                    .bits(2, 2)
                    .bits(*class, CLASS_ID_BITS)
                    .bits(*serial, 17)
                    .varint32(0);
                write_entity_fields(&mut writer, values);
            }
            EntityOp::Update { values } => {
                writer.bits(0, 2);
                write_entity_fields(&mut writer, values);
            }
            EntityOp::Delete => {
                writer.bits(3, 2);
            }
        }
    }
    let data = writer.finish();
    let mut fields = vec![
        pb_i32(2, entries.len() as i32),
        pb_varint(3, u64::from(delta_from.is_some())),
        pb_varint(4, 0),
        pb_i32(5, 0),
    ];
    if let Some(base) = delta_from {
        fields.push(pb_i32(6, base));
    }
    fields.push(pb_bytes(7, &data));
    pb_msg(&fields)
}

fn encode_st_entries(entries: &[(&str, Option<&[u8]>)]) -> Vec<u8> {
    let mut writer = BitWriter::default();
    for &(key, value) in entries {
        writer
            .bits(1, 1)
            .bits(1, 1)
            .bits(0, 1)
            .bytes(key.as_bytes())
            .bits(0, 8);
        if let Some(bytes) = value {
            writer.bits(1, 1).bits(bytes.len() as u32, 17).bytes(bytes);
        } else {
            writer.bits(0, 1);
        }
    }
    writer.finish()
}

pub fn create_string_table(name: &str, entries: &[(&str, Option<&[u8]>)]) -> Vec<u8> {
    let data = encode_st_entries(entries);
    pb_msg(&[
        pb_text(1, name),
        pb_varint(2, entries.len() as u64),
        pb_bytes(7, &data),
    ])
}

pub fn update_string_table(table_id: i32, entries: &[(u32, &str, Option<&[u8]>)]) -> Vec<u8> {
    let mut writer = BitWriter::default();
    let mut prev: i64 = -1;
    for &(idx, key, value) in entries {
        if i64::from(idx) == prev + 1 {
            writer.bits(1, 1);
        } else {
            writer.bits(0, 1).varint32(idx);
        }
        prev = i64::from(idx);
        writer
            .bits(1, 1)
            .bits(0, 1)
            .bytes(key.as_bytes())
            .bits(0, 8);
        if let Some(bytes) = value {
            writer.bits(1, 1).bits(bytes.len() as u32, 17).bytes(bytes);
        } else {
            writer.bits(0, 1);
        }
    }
    let data = writer.finish();
    pb_msg(&[
        pb_i32(1, table_id),
        pb_i32(2, entries.len() as i32),
        pb_bytes(3, &data),
    ])
}

pub fn packet_payload(messages: &[(u32, &[u8])]) -> Vec<u8> {
    let mut writer = BitWriter::default();
    for &(kind, payload) in messages {
        writer.net_message(kind, payload);
    }
    pb_bytes(3, &writer.finish())
}

#[derive(Default)]
struct SchemaBuilder {
    symbols: Vec<&'static str>,
    fields: Vec<Vec<u8>>,
    serializers: Vec<Vec<u8>>,
}

impl SchemaBuilder {
    fn sym(&mut self, text: &'static str) -> u64 {
        self.symbols
            .iter()
            .position(|&s| s == text)
            .unwrap_or_else(|| {
                self.symbols.push(text);
                self.symbols.len() - 1
            }) as u64
    }

    fn field(
        &mut self,
        var_type: &'static str,
        name: &'static str,
        serializer: Option<&'static str>,
    ) -> usize {
        let mut parts = vec![
            pb_varint(1, self.sym(var_type)),
            pb_varint(2, self.sym(name)),
        ];
        if let Some(ser) = serializer {
            parts.push(pb_varint(7, self.sym(ser)));
            parts.push(pb_i32(8, 0));
        }
        self.fields.push(pb_msg(&parts));
        self.fields.len() - 1
    }

    fn serializer(
        &mut self,
        name: &'static str,
        specs: &[(&'static str, &'static str, Option<&'static str>)],
    ) {
        let indices: Vec<usize> = specs
            .iter()
            .map(|&(ty, fname, ser)| self.field(ty, fname, ser))
            .collect();
        let mut parts = vec![pb_varint(1, self.sym(name)), pb_i32(2, 0)];
        for idx in indices {
            parts.push(pb_varint(3, idx as u64));
        }
        self.serializers.push(pb_msg(&parts));
    }

    fn to_send_tables_payload(&self) -> Vec<u8> {
        let mut parts = Vec::new();
        for ser in &self.serializers {
            parts.push(pb_bytes(1, ser));
        }
        for &sym in &self.symbols {
            parts.push(pb_text(2, sym));
        }
        for fld in &self.fields {
            parts.push(pb_bytes(3, fld));
        }
        let flat = pb_msg(&parts);
        let mut inner = varint(flat.len() as u64);
        inner.extend_from_slice(&flat);
        pb_bytes(1, &inner)
    }
}

fn build_schema(extra_hero_classes: &[(u32, &'static str)]) -> (Vec<u8>, Vec<u8>) {
    let mut sb = SchemaBuilder::default();
    sb.serializer(
        "CBodyComponent",
        &[
            ("uint32", "m_cellX", None),
            ("uint32", "m_cellY", None),
            ("float32", "m_vecX", None),
            ("float32", "m_vecY", None),
        ],
    );
    sb.serializer(
        "CEntityIdentity",
        &[("int32", "m_nameStringTableIndex", None)],
    );
    sb.serializer(
        "CDOTA_AbilityDraftHeroState",
        &[
            ("int32", "m_nHeroID", None),
            ("PlayerID_t", "m_unPlayerID", None),
        ],
    );
    sb.serializer(
        "CDOTA_AbilityDraftAbilityState",
        &[
            ("PlayerID_t", "m_unPlayerID", None),
            ("int32", "m_unAbilityPlayerSlot", None),
        ],
    );
    sb.serializer(
        "CDOTAGamerules",
        &[
            ("int32", "m_nGameState", None),
            ("bool", "m_bGamePaused", None),
            ("int32", "m_nTotalPausedTicks", None),
            ("int32", "m_nPauseStartTick", None),
            ("GameTime_t", "m_flGameStartTime", None),
            ("GameTime_t", "m_flPreGameStartTime", None),
            ("int32", "m_nGameWinner", None),
            ("uint64", "m_unMatchID64", None),
            ("int32", "m_iGameMode", None),
            (
                "CDOTA_AbilityDraftHeroState[12]",
                "m_AbilityDraftHeroes",
                Some("CDOTA_AbilityDraftHeroState"),
            ),
            (
                "CDOTA_AbilityDraftAbilityState[48]",
                "m_AbilityDraftAbilities",
                Some("CDOTA_AbilityDraftAbilityState"),
            ),
            ("int32", "m_iGoodRadarCharges", None),
            ("int32", "m_iBadRadarCharges", None),
            ("GameTime_t", "m_fGoodRadarCooldown", None),
            ("GameTime_t", "m_fBadRadarCooldown", None),
            ("int32[24]", "m_BannedHeroes", None),
            ("int32[10]", "m_SelectedHeroes", None),
            ("uint32[4]", "m_nTeamVersusScreen", None),
            ("float32[4]", "m_flShowcaseTime", None),
        ],
    );
    sb.serializer(
        "PlayerResourcePlayerData_t",
        &[
            ("int32", "m_iPlayerTeam", None),
            ("int32", "m_iConnectionState", None),
        ],
    );
    sb.serializer(
        "PlayerResourcePlayerTeamData_t",
        &[
            ("int32", "m_nSelectedHeroID", None),
            ("CHandle< CBaseEntity >", "m_hSelectedHero", None),
            ("int32", "m_iTeamSlot", None),
            ("int32", "m_iLevel", None),
            ("int32", "m_iRespawnSeconds", None),
        ],
    );
    sb.serializer(
        "DataTeamPlayer",
        &[
            ("int32", "m_iReliableGold", None),
            ("int32", "m_iUnreliableGold", None),
            ("int32", "m_iNetWorth", None),
            ("CHandle< CBaseEntity >", "m_hCourier", None),
            ("int32", "m_iWisdomShrinesTaken", None),
            ("int32", "m_iLotusesTaken", None),
        ],
    );
    sb.serializer(
        "CDOTAGamerulesProxy",
        &[("CDOTAGamerules*", "m_pGameRules", Some("CDOTAGamerules"))],
    );
    sb.serializer(
        "CDOTA_PlayerResource",
        &[
            (
                "PlayerResourcePlayerData_t[24]",
                "m_vecPlayerData",
                Some("PlayerResourcePlayerData_t"),
            ),
            (
                "PlayerResourcePlayerTeamData_t[24]",
                "m_vecPlayerTeamData",
                Some("PlayerResourcePlayerTeamData_t"),
            ),
        ],
    );
    for side in ["CDOTA_DataRadiant", "CDOTA_DataDire"] {
        sb.serializer(
            side,
            &[
                ("uint64[16]", "m_iWorldTreeState", None),
                ("uint64[16]", "m_bNPCVisibleState", None),
                ("DataTeamPlayer[2]", "m_vecDataTeam", Some("DataTeamPlayer")),
                ("uint64[40]", "m_bWorldTreeState", None),
            ],
        );
    }
    sb.serializer(
        "CDOTAPlayerController",
        &[
            ("int32", "m_iTeamNum", None),
            ("PlayerID_t", "m_nPlayerID", None),
        ],
    );
    let ability_fields: &[(&'static str, &'static str, Option<&'static str>)] = &[
        ("CEntityIdentity*", "m_pEntity", Some("CEntityIdentity")),
        ("int32", "m_iLevel", None),
        ("float32", "m_fCooldown", None),
        ("int32", "m_iManaCost", None),
        ("bool", "m_bHidden", None),
        ("bool", "m_bActivated", None),
        ("bool", "m_bInAbilityPhase", None),
        ("GameTime_t", "m_flCastStartTime", None),
        ("float32", "m_flOverrideCastPoint", None),
        ("GameTime_t", "m_flChannelStartTime", None),
        ("bool", "m_bAutoCastState", None),
        ("bool", "m_bAltCastState", None),
        ("bool", "m_bToggleState", None),
        ("bool", "m_bStolen", None),
        ("bool", "m_bReplicated", None),
        ("int32", "m_nAbilityCurrentCharges", None),
        ("float32", "m_fAbilityChargeRestoreTimeRemaining", None),
    ];
    sb.serializer("CDOTABaseAbility", ability_fields);
    sb.serializer("CDOTA_Ability_AbyssalUnderlord_Portal_Warp", ability_fields);
    sb.serializer(
        "CDOTA_Item",
        &[
            ("CEntityIdentity*", "m_pEntity", Some("CEntityIdentity")),
            ("int32", "m_iLevel", None),
            ("float32", "m_fCooldown", None),
            ("int32", "m_iManaCost", None),
            ("int32", "m_iCurrentCharges", None),
            ("int32", "m_iInitialCharges", None),
            ("int32", "m_iValuelessCharges", None),
            ("int32", "m_nPurchasedPrice", None),
            ("GameTime_t", "m_flPurchaseTime", None),
            ("bool", "m_bSellable", None),
            ("bool", "m_bForceUnsellable", None),
            ("bool", "m_bInAbilityPhase", None),
            ("GameTime_t", "m_flCastStartTime", None),
            ("GameTime_t", "m_flChannelStartTime", None),
            ("PlayerID_t", "m_iPlayerOwnerID", None),
            ("bool", "m_bPurchasedWhileDead", None),
            ("GameTime_t", "m_flEnableTime", None),
            ("bool", "m_bDisassemblable", None),
            ("GameTime_t", "m_flAssembledTime", None),
        ],
    );

    sb.serializer(
        "CDOTA_Item_Physical",
        &[
            ("CBodyComponent*", "CBodyComponent", Some("CBodyComponent")),
            ("CHandle< CBaseEntity >", "m_hItem", None),
        ],
    );
    sb.serializer(
        "CDOTA_Item_Tidehunter_Fish",
        &[("CEntityIdentity*", "m_pEntity", Some("CEntityIdentity"))],
    );
    sb.serializer(
        "CDOTA_Item_Rune",
        &[
            ("CBodyComponent*", "CBodyComponent", Some("CBodyComponent")),
            ("int32", "m_iRuneType", None),
        ],
    );
    sb.serializer(
        "CDOTA_ShopTrigger",
        &[("CBodyComponent*", "CBodyComponent", Some("CBodyComponent"))],
    );
    sb.serializer(
        "CDOTA_TempTree",
        &[("CBodyComponent*", "CBodyComponent", Some("CBodyComponent"))],
    );

    let npc_fields: &[(&'static str, &'static str, Option<&'static str>)] = &[
        ("CBodyComponent*", "CBodyComponent", Some("CBodyComponent")),
        ("CEntityIdentity*", "m_pEntity", Some("CEntityIdentity")),
        ("int32", "m_iUnitNameStringTableIndex", None),
        ("int32", "m_iTeamNum", None),
        ("uint64", "m_nUnitState64", None),
        ("int32", "m_lifeState", None),
        ("int32", "m_iHealth", None),
        ("int32", "m_iMaxHealth", None),
        ("int32", "m_iMoveSpeed", None),
        ("int32", "m_NetworkActivity", None),
        ("GameTime_t", "m_flLastAttackTime", None),
        ("int32", "m_nFoWTeam", None),
        ("CHandle< CBaseEntity >", "m_hTowerAttackTarget", None),
        ("CHandle< CBaseEntity >", "m_hOwnerEntity", None),
        ("PlayerID_t", "m_nPlayerOwnerID", None),
        ("CHandle< CBaseEntity >[16]", "m_hItems", None),
        ("int32", "m_iDayTimeVisionRange", None),
        ("int32", "m_iNightTimeVisionRange", None),
        ("uint32", "m_fEffects", None),
        ("CHandle< CDOTABaseAbility >[8]", "m_vecAbilities", None),
        ("GameTime_t", "m_flRespawnTime", None),
        ("int32", "m_iCurrentLevel", None),
        ("float32", "m_flHealthThinkRegen", None),
        ("float32", "m_flManaThinkRegen", None),
        ("float32", "m_flMana", None),
        ("float32", "m_flMaxMana", None),
        ("float32", "m_flPhysicalArmorValue", None),
        ("int32", "m_iDamageMin", None),
        ("int32", "m_iDamageMax", None),
    ];

    let hero_fields: &[(&'static str, &'static str, Option<&'static str>)] = &[
        ("CBodyComponent*", "CBodyComponent", Some("CBodyComponent")),
        ("CEntityIdentity*", "m_pEntity", Some("CEntityIdentity")),
        ("int32", "m_iTeamNum", None),
        ("uint32", "m_fEffects", None),
        ("uint64", "m_nUnitState64", None),
        ("int32", "m_lifeState", None),
        ("int32", "m_iHealth", None),
        ("int32", "m_iMaxHealth", None),
        ("float32", "m_flMana", None),
        ("float32", "m_flMaxMana", None),
        ("int32", "m_iMoveSpeed", None),
        ("int32", "m_iDamageMin", None),
        ("int32", "m_iDamageMax", None),
        ("int32", "m_iDamageBonus", None),
        ("int32", "m_iCurrentLevel", None),
        ("float32", "m_flStrengthTotal", None),
        ("float32", "m_flAgilityTotal", None),
        ("float32", "m_flIntellectTotal", None),
        ("int32", "m_iPrimaryAttribute", None),
        ("int32", "m_iAbilityPoints", None),
        ("GameTime_t", "m_flRespawnTime", None),
        ("int32", "m_NetworkActivity", None),
        ("GameTime_t", "m_flLastAttackTime", None),
        ("float32", "m_flRespawnTimePenalty", None),
        ("bool", "m_bIsPhantom", None),
        ("bool", "m_bShouldDoFlyHeightVisual", None),
        (
            "CHandle< CBaseEntity >",
            "m_hReplicatingOtherHeroModel",
            None,
        ),
        ("PlayerID_t", "m_nPlayerOwnerID", None),
        ("CHandle< CDOTABaseAbility >[24]", "m_vecAbilities", None),
        ("CHandle< CBaseEntity >[18]", "m_hItems", None),
        ("bool", "m_bReincarnating", None),
        ("int32", "m_iDayTimeVisionRange", None),
        ("int32", "m_iNightTimeVisionRange", None),
        ("int32", "m_iAttackRange", None),
        ("int32", "m_iTotalAbilityPoints", None),
        ("float32", "m_flHealthThinkRegen", None),
        ("bool", "m_bIsClone", None),
    ];

    let mut classes: Vec<(u32, &'static str)> = vec![
        (CLS_GAMERULES, "CDOTAGamerulesProxy"),
        (CLS_PLAYER_RESOURCE, "CDOTA_PlayerResource"),
        (CLS_DATA_RADIANT, "CDOTA_DataRadiant"),
        (CLS_DATA_DIRE, "CDOTA_DataDire"),
        (CLS_PLAYER_CONTROLLER, "CDOTAPlayerController"),
        (CLS_ABILITY, "CDOTABaseAbility"),
        (CLS_ITEM, "CDOTA_Item"),
        (CLS_CREEP_LANE, "CDOTA_BaseNPC_Creep_Lane"),
        (CLS_COURIER, "CDOTA_Unit_Courier"),
        (CLS_TORMENTOR, "CDOTA_Unit_Miniboss"),
        (CLS_OUTPOST, "CDOTA_BaseNPC_Watch_Tower"),
        (CLS_TWIN_GATE, "CDOTA_Unit_Twin_Gate"),
        (CLS_TOWER, "CDOTA_BaseNPC_Tower"),
        (CLS_ADDITIVE, "CDOTA_BaseNPC_Additive"),
        (CLS_COSMIC_HORROR, "CDOTA_Unit_Bex_CosmicHorror"),
        (CLS_SPIRIT_BEAR, "CDOTA_Unit_SpiritBear"),
        (CLS_GROUND_ITEM, "CDOTA_Item_Physical"),
        (CLS_TIDEHUNTER_FISH, "CDOTA_Item_Tidehunter_Fish"),
        (CLS_ROSHAN, "CDOTA_Unit_Roshan"),
        (CLS_RUNE, "CDOTA_Item_Rune"),
        (CLS_SHOP, "CDOTA_ShopTrigger"),
        (CLS_SUMMON, "CDOTA_BaseNPC_Creep"),
        (CLS_THINKER, "CDOTA_BaseNPC"),
        (CLS_UNDERLORD_PORTAL, "CDOTA_Unit_Underlord_Portal"),
        (
            CLS_UNDERLORD_PORTAL_WARP,
            "CDOTA_Ability_AbyssalUnderlord_Portal_Warp",
        ),
        (CLS_NPC_SHOP, "CDOTA_BaseNPC_Shop"),
        (CLS_LOTUS_POOL, "CDOTA_BaseNPC_LotusPool"),
        (CLS_TEMP_TREE, "CDOTA_TempTree"),
        (CLS_CREEP_NEUTRAL, "CDOTA_BaseNPC_Creep_Neutral"),
        (CLS_BARRACKS, "CDOTA_BaseNPC_Barracks"),
    ];
    for &(cid, cname) in extra_hero_classes {
        classes.push((cid, cname));
    }

    for &(cid, cname) in &classes {
        if matches!(
            cid,
            CLS_CREEP_LANE
                | CLS_CREEP_NEUTRAL
                | CLS_BARRACKS
                | CLS_COURIER
                | CLS_TORMENTOR
                | CLS_OUTPOST
                | CLS_TWIN_GATE
                | CLS_TOWER
                | CLS_ADDITIVE
                | CLS_COSMIC_HORROR
                | CLS_SPIRIT_BEAR
                | CLS_ROSHAN
                | CLS_SUMMON
                | CLS_THINKER
                | CLS_UNDERLORD_PORTAL
                | CLS_NPC_SHOP
                | CLS_LOTUS_POOL
        ) {
            sb.serializer(cname, npc_fields);
        } else if cname.starts_with("CDOTA_Unit_Hero_") {
            sb.serializer(cname, hero_fields);
        } else if cname == "CDOTA_DataSpectator" {
            sb.serializer(
                cname,
                &[
                    ("CHandle< CBaseEntity >", "m_hNextPowerRuneSpawner", None),
                    ("uint32", "m_eRoshanPhase", None),
                    ("GameTime_t", "m_flRoshanPhaseEndTime", None),
                ],
            );
        } else if cid >= 30 && cname.starts_with("CDOTA_Ability_") {
            sb.serializer(cname, ability_fields);
        } else if cid >= 30 {
            sb.serializer(cname, npc_fields);
        }
    }

    let send_tables = sb.to_send_tables_payload();
    let class_entries: Vec<Vec<u8>> = classes
        .iter()
        .map(|&(id, name)| pb_bytes(1, &pb_msg(&[pb_i32(1, id as i32), pb_text(2, name)])))
        .collect();
    let class_info = pb_msg(&class_entries);
    (send_tables, class_info)
}

#[allow(
    clippy::float_arithmetic,
    reason = "encoding Source 2 cell+offset coordinates in synthetic demo"
)]
pub fn s2_pos(x: f32, y: f32) -> (u32, u32, f32, f32) {
    let cx = ((x + 16384.0) / 128.0).floor() as i32;
    let cy = ((y + 16384.0) / 128.0).floor() as i32;
    let vx = (x + 16384.0) - (cx as f32) * 128.0;
    let vy = (y + 16384.0) - (cy as f32) * 128.0;
    (cx.max(0) as u32, cy.max(0) as u32, vx, vy)
}

#[derive(Clone, Copy)]
pub struct ModSpec {
    pub parent_handle: u32,
    pub index: i32,
    pub serial_num: i32,
    pub modifier_class: i32,
    pub ability_level: i32,
    pub stack_count: i32,
    pub creation_time: f32,
    pub duration: f32,
    pub caster_handle: Option<u32>,
    pub ability_handle: Option<u32>,
    pub aura_owner: Option<u32>,
    pub armor: Option<i32>,
    pub movement_speed: Option<i32>,
    pub damage: Option<i32>,
    pub v_start: Option<(f32, f32, f32)>,
    pub v_end: Option<(f32, f32, f32)>,
    pub custom_entity: Option<u32>,
    pub aura: bool,
    pub has_scepter: bool,
    pub has_shard: bool,
    pub subtle: Option<bool>,
    pub fade_time: Option<f32>,
    pub channel_time: Option<f32>,
}

impl ModSpec {
    pub fn new(parent_handle: u32, index: i32, modifier_class: i32) -> Self {
        Self {
            parent_handle,
            index,
            serial_num: index + 1,
            modifier_class,
            ability_level: 1,
            stack_count: 0,
            creation_time: 99.0,
            duration: 10.0,
            caster_handle: None,
            ability_handle: None,
            aura_owner: None,
            armor: None,
            movement_speed: None,
            damage: None,
            v_start: None,
            v_end: None,
            custom_entity: None,
            aura: false,
            has_scepter: false,
            has_shard: false,
            subtle: None,
            fade_time: None,
            channel_time: None,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut fields = vec![
            pb_varint(1, 1),
            pb_varint(2, u64::from(self.parent_handle)),
            pb_i32(3, self.index),
            pb_i32(4, self.serial_num),
            pb_i32(5, self.modifier_class),
            pb_i32(6, self.ability_level),
            pb_f32(8, self.creation_time),
            pb_f32(9, self.duration),
        ];
        if self.stack_count != 0 {
            fields.push(pb_i32(7, self.stack_count));
        }
        if let Some(caster) = self.caster_handle {
            fields.push(pb_varint(10, u64::from(caster)));
        }
        if let Some(ability) = self.ability_handle {
            fields.push(pb_varint(11, u64::from(ability)));
        }
        if let Some(armor) = self.armor {
            fields.push(pb_i32(12, armor));
        }
        if let Some(fade_time) = self.fade_time {
            fields.push(pb_f32(13, fade_time));
        }
        if let Some(subtle) = self.subtle {
            fields.push(pb_varint(14, u64::from(subtle)));
        }
        if let Some(channel_time) = self.channel_time {
            fields.push(pb_f32(15, channel_time));
        }
        if let Some((x, y, z)) = self.v_start {
            let v = pb_msg(&[pb_f32(1, x), pb_f32(2, y), pb_f32(3, z)]);
            fields.push(pb_bytes(16, &v));
        }
        if let Some((x, y, z)) = self.v_end {
            let v = pb_msg(&[pb_f32(1, x), pb_f32(2, y), pb_f32(3, z)]);
            fields.push(pb_bytes(17, &v));
        }
        if let Some(movement_speed) = self.movement_speed {
            fields.push(pb_i32(22, movement_speed));
        }
        if self.aura {
            fields.push(pb_varint(23, 1));
        }
        if let Some(damage) = self.damage {
            fields.push(pb_i32(25, damage));
        }
        if let Some(aura_owner) = self.aura_owner {
            fields.push(pb_varint(34, u64::from(aura_owner)));
        }
        if let Some(custom) = self.custom_entity {
            fields.push(pb_varint(38, u64::from(custom)));
        }
        if self.has_scepter {
            fields.push(pb_varint(41, 1));
        }
        if self.has_shard {
            fields.push(pb_varint(42, 1));
        }
        pb_msg(&fields)
    }
}

pub struct HeroSpec {
    pub idx: u32,
    pub class_id: u32,
    pub team: i32,
    pub player_id: u32,
    pub pos: (f32, f32),
    pub hp: i32,
    pub max_hp: i32,
    pub mana: (f32, f32),
    pub move_speed: i32,
    pub damage: (i32, i32, i32),
    pub level: i32,
    pub ability_points: i32,
    pub total_ability_points: Option<i32>,
    pub strength: f32,
    pub agility: f32,
    pub intelligence: f32,
    pub life_state: i32,
    pub respawn_time: f32,
    pub state64: u64,
    pub is_phantom: bool,
    pub is_clone: bool,
    pub replicating_hero: Option<u32>,
    pub vision: Option<(i32, i32)>,
    pub attack_range: Option<i32>,
    pub hp_regen: Option<f32>,
    pub abilities: Vec<u32>,
    pub items: Vec<(usize, u32)>,
}

impl HeroSpec {
    pub fn new(idx: u32, class_id: u32, team: i32, player_id: u32) -> Self {
        Self {
            idx,
            class_id,
            team,
            player_id,
            pos: (0.0, 0.0),
            hp: 1000,
            max_hp: 1000,
            mana: (500.0, 500.0),
            move_speed: 310,
            damage: (60, 66, 0),
            level: 10,
            ability_points: 0,
            total_ability_points: None,
            strength: 25.0,
            agility: 25.0,
            intelligence: 25.0,
            life_state: 0,
            respawn_time: 0.0,
            state64: 0,
            is_phantom: false,
            is_clone: false,
            replicating_hero: None,
            vision: None,
            attack_range: None,
            hp_regen: None,
            abilities: Vec::new(),
            items: Vec::new(),
        }
    }

    pub fn fields(&self) -> Vec<FieldWrite> {
        let (cx, cy, vx, vy) = s2_pos(self.pos.0, self.pos.1);
        let mut out: Vec<FieldWrite> = vec![
            (&[0], Val::Bool(true)),
            (&[0, 0], Val::U32(cx)),
            (&[0, 1], Val::U32(cy)),
            (&[0, 2], Val::F32(vx)),
            (&[0, 3], Val::F32(vy)),
            (&[1], Val::Bool(false)),
            (&[2], Val::I32(self.team)),
            (&[3], Val::U32(0)),
            (&[4], Val::U64(self.state64)),
            (&[5], Val::I32(self.life_state)),
            (&[6], Val::I32(self.hp)),
            (&[7], Val::I32(self.max_hp)),
            (&[8], Val::F32(self.mana.0)),
            (&[9], Val::F32(self.mana.1)),
            (&[10], Val::I32(self.move_speed)),
            (&[11], Val::I32(self.damage.0)),
            (&[12], Val::I32(self.damage.1)),
            (&[13], Val::I32(self.damage.2)),
            (&[14], Val::I32(self.level)),
            (&[15], Val::F32(self.strength)),
            (&[16], Val::F32(self.agility)),
            (&[17], Val::F32(self.intelligence)),
            (&[18], Val::I32(1)),
            (&[19], Val::I32(self.ability_points)),
            (&[20], Val::F32(self.respawn_time)),
            (&[21], Val::I32(1500)),
            (&[22], Val::F32(0.0)),
            (&[23], Val::F32(0.0)),
            (&[24], Val::Bool(self.is_phantom)),
            (&[25], Val::Bool(false)),
            (
                &[26],
                Val::U32(self.replicating_hero.unwrap_or(0x00FF_FFFF)),
            ),
            (&[27], Val::U32(self.player_id << 1)),
        ];
        const AB_PATHS: [&[u16]; 24] = [
            &[28, 0],
            &[28, 1],
            &[28, 2],
            &[28, 3],
            &[28, 4],
            &[28, 5],
            &[28, 6],
            &[28, 7],
            &[28, 8],
            &[28, 9],
            &[28, 10],
            &[28, 11],
            &[28, 12],
            &[28, 13],
            &[28, 14],
            &[28, 15],
            &[28, 16],
            &[28, 17],
            &[28, 18],
            &[28, 19],
            &[28, 20],
            &[28, 21],
            &[28, 22],
            &[28, 23],
        ];
        for (slot, &h) in self.abilities.iter().take(24).enumerate() {
            out.push((AB_PATHS[slot], Val::U32(h)));
        }
        const ITEM_PATHS: [&[u16]; 18] = [
            &[29, 0],
            &[29, 1],
            &[29, 2],
            &[29, 3],
            &[29, 4],
            &[29, 5],
            &[29, 6],
            &[29, 7],
            &[29, 8],
            &[29, 9],
            &[29, 10],
            &[29, 11],
            &[29, 12],
            &[29, 13],
            &[29, 14],
            &[29, 15],
            &[29, 16],
            &[29, 17],
        ];
        for &(slot, h) in &self.items {
            if slot < ITEM_PATHS.len() {
                out.push((ITEM_PATHS[slot], Val::U32(h)));
            }
        }
        if let Some((day, night)) = self.vision {
            out.push((&[31], Val::I32(day)));
            out.push((&[32], Val::I32(night)));
        }
        if let Some(range) = self.attack_range {
            out.push((&[33], Val::I32(range)));
        }
        if let Some(total_pts) = self.total_ability_points {
            out.push((&[34], Val::I32(total_pts)));
        }
        if let Some(hp_regen) = self.hp_regen {
            out.push((&[35], Val::F32(hp_regen)));
        }
        if self.is_clone {
            out.push((&[36], Val::Bool(true)));
        }
        out
    }
}

pub struct NpcSpec {
    pub idx: u32,
    pub class_id: u32,
    pub team: i32,
    pub pos: (f32, f32),
    pub hp: i32,
    pub max_hp: i32,
    pub life_state: i32,
    pub respawn_time: f32,
    pub state64: u64,
    pub owner_handle: u32,
    pub player_id: u32,
    pub entity_name_idx: Option<i32>,
    pub unit_name_idx: Option<i32>,
    pub items: Vec<(usize, u32)>,
    pub abilities: Vec<u32>,
    pub vision: Option<(i32, i32)>,
    pub level: Option<i32>,
    pub hp_regen: Option<f32>,
    pub mana_regen: Option<f32>,
    pub mana: Option<(f32, f32)>,
    pub physical_armor: Option<f32>,
    pub damage: Option<(i32, i32)>,
}

impl NpcSpec {
    pub fn new(idx: u32, class_id: u32, team: i32, pos: (f32, f32)) -> Self {
        Self {
            idx,
            class_id,
            team,
            pos,
            hp: 550,
            max_hp: 550,
            life_state: 0,
            respawn_time: 0.0,
            state64: 0,
            owner_handle: 0x00FF_FFFF,
            player_id: 0,
            entity_name_idx: None,
            unit_name_idx: None,
            items: Vec::new(),
            abilities: Vec::new(),
            vision: None,
            level: None,
            hp_regen: None,
            mana_regen: None,
            mana: None,
            physical_armor: None,
            damage: None,
        }
    }

    pub fn fields(&self) -> Vec<FieldWrite> {
        let (cx, cy, vx, vy) = s2_pos(self.pos.0, self.pos.1);
        let mut out: Vec<FieldWrite> = vec![
            (&[0], Val::Bool(true)),
            (&[0, 0], Val::U32(cx)),
            (&[0, 1], Val::U32(cy)),
            (&[0, 2], Val::F32(vx)),
            (&[0, 3], Val::F32(vy)),
        ];
        if let Some(ename) = self.entity_name_idx {
            out.push((&[1], Val::Bool(true)));
            out.push((&[1, 0], Val::I32(ename)));
        } else {
            out.push((&[1], Val::Bool(false)));
        }
        out.extend::<[FieldWrite; 13]>([
            (&[2], Val::I32(self.unit_name_idx.unwrap_or(-1))),
            (&[3], Val::I32(self.team)),
            (&[4], Val::U64(self.state64)),
            (&[5], Val::I32(self.life_state)),
            (&[6], Val::I32(self.hp)),
            (&[7], Val::I32(self.max_hp)),
            (&[8], Val::I32(325)),
            (&[9], Val::I32(1500)),
            (&[10], Val::F32(0.0)),
            (&[11], Val::I32(0)),
            (&[12], Val::U32(0x00FF_FFFF)),
            (&[13], Val::U32(self.owner_handle)),
            (&[14], Val::U32(self.player_id << 1)),
        ]);
        const ITEM_PATHS: [&[u16]; 16] = [
            &[15, 0],
            &[15, 1],
            &[15, 2],
            &[15, 3],
            &[15, 4],
            &[15, 5],
            &[15, 6],
            &[15, 7],
            &[15, 8],
            &[15, 9],
            &[15, 10],
            &[15, 11],
            &[15, 12],
            &[15, 13],
            &[15, 14],
            &[15, 15],
        ];
        for &(slot, h) in &self.items {
            if slot < ITEM_PATHS.len() {
                out.push((ITEM_PATHS[slot], Val::U32(h)));
            }
        }
        if let Some((day, night)) = self.vision {
            out.push((&[16], Val::I32(day)));
            out.push((&[17], Val::I32(night)));
        }
        const AB_PATHS: [&[u16]; 8] = [
            &[19, 0],
            &[19, 1],
            &[19, 2],
            &[19, 3],
            &[19, 4],
            &[19, 5],
            &[19, 6],
            &[19, 7],
        ];
        for (slot, &h) in self.abilities.iter().take(8).enumerate() {
            out.push((AB_PATHS[slot], Val::U32(h)));
        }
        if self.respawn_time > 0.0 {
            out.push((&[20], Val::F32(self.respawn_time)));
        }
        if let Some(level) = self.level {
            out.push((&[21], Val::I32(level)));
        }
        if let Some(hp_regen) = self.hp_regen {
            out.push((&[22], Val::F32(hp_regen)));
        }
        if let Some(mana_regen) = self.mana_regen {
            out.push((&[23], Val::F32(mana_regen)));
        }
        if let Some((mana, max_mana)) = self.mana {
            out.push((&[24], Val::F32(mana)));
            out.push((&[25], Val::F32(max_mana)));
        }
        if let Some(armor) = self.physical_armor {
            out.push((&[26], Val::F32(armor)));
        }
        if let Some((min_dmg, max_dmg)) = self.damage {
            out.push((&[27], Val::I32(min_dmg)));
            out.push((&[28], Val::I32(max_dmg)));
        }
        out
    }
}

pub struct AbilitySpec {
    pub idx: u32,
    pub class_id: u32,
    pub name_idx: i32,
    pub level: i32,
    pub mana_cost: i32,
    pub hidden: bool,
    pub activated: bool,
    pub in_phase: bool,
    pub cast_start: f32,
    pub channel_start_time: f32,
    pub autocast: bool,
    pub altcast: bool,
    pub toggle_state: bool,
    pub stolen: bool,
    pub replicated: bool,
    pub charges: i32,
    pub charge_restore: f32,
}

impl AbilitySpec {
    pub fn new(idx: u32, name_idx: i32, level: i32) -> Self {
        Self {
            idx,
            class_id: CLS_ABILITY,
            name_idx,
            level,
            mana_cost: 60,
            hidden: false,
            activated: true,
            in_phase: false,
            cast_start: 0.0,
            channel_start_time: 0.0,
            autocast: false,
            altcast: false,
            toggle_state: false,
            stolen: false,
            replicated: false,
            charges: 0,
            charge_restore: 0.0,
        }
    }

    pub fn fields(&self) -> Vec<FieldWrite> {
        vec![
            (&[0], Val::Bool(true)),
            (&[0, 0], Val::I32(self.name_idx)),
            (&[1], Val::I32(self.level)),
            (&[2], Val::F32(0.0)),
            (&[3], Val::I32(self.mana_cost)),
            (&[4], Val::Bool(self.hidden)),
            (&[5], Val::Bool(self.activated)),
            (&[6], Val::Bool(self.in_phase)),
            (&[7], Val::F32(self.cast_start)),
            (&[8], Val::F32(0.0)),
            (&[9], Val::F32(self.channel_start_time)),
            (&[10], Val::Bool(self.autocast)),
            (&[11], Val::Bool(self.altcast)),
            (&[12], Val::Bool(self.toggle_state)),
            (&[13], Val::Bool(self.stolen)),
            (&[14], Val::Bool(self.replicated)),
            (&[15], Val::I32(self.charges)),
            (&[16], Val::F32(self.charge_restore)),
        ]
    }
}

pub struct ItemSpec {
    pub idx: u32,
    pub name_idx: i32,
    pub owner_pid: u32,
    pub level: i32,
    pub cooldown: f32,
    pub mana_cost: i32,
    pub current_charges: i32,
    pub valueless_charges: i32,
    pub purchased_price: i32,
    pub purchase_time: f32,
    pub sellable: bool,
    pub purchased_while_dead: bool,
    pub enable_time: f32,
    pub disassemblable: bool,
    pub assembled_time: f32,
}

impl ItemSpec {
    pub fn new(idx: u32, name_idx: i32, owner_pid: u32) -> Self {
        Self {
            idx,
            name_idx,
            owner_pid,
            level: 1,
            cooldown: 0.0,
            mana_cost: 0,
            current_charges: 0,
            valueless_charges: 0,
            purchased_price: 50,
            purchase_time: 100.0,
            sellable: true,
            purchased_while_dead: false,
            enable_time: 0.0,
            disassemblable: false,
            assembled_time: 0.0,
        }
    }

    pub fn fields(&self) -> Vec<FieldWrite> {
        vec![
            (&[0], Val::Bool(true)),
            (&[0, 0], Val::I32(self.name_idx)),
            (&[1], Val::I32(self.level)),
            (&[2], Val::F32(self.cooldown)),
            (&[3], Val::I32(self.mana_cost)),
            (&[4], Val::I32(self.current_charges)),
            (&[5], Val::I32(0)),
            (&[6], Val::I32(self.valueless_charges)),
            (&[7], Val::I32(self.purchased_price)),
            (&[8], Val::F32(self.purchase_time)),
            (&[9], Val::Bool(self.sellable)),
            (&[10], Val::Bool(false)),
            (&[11], Val::Bool(false)),
            (&[12], Val::F32(0.0)),
            (&[13], Val::F32(0.0)),
            (&[14], Val::U32(self.owner_pid << 1)),
            (&[15], Val::Bool(self.purchased_while_dead)),
            (&[16], Val::F32(self.enable_time)),
            (&[17], Val::Bool(self.disassemblable)),
            (&[18], Val::F32(self.assembled_time)),
        ]
    }
}

pub struct GroundItemSpec {
    pub idx: u32,
    pub pos: (f32, f32),
    pub item_handle: u32,
}

impl GroundItemSpec {
    pub fn fields(&self) -> Vec<FieldWrite> {
        let (cx, cy, vx, vy) = s2_pos(self.pos.0, self.pos.1);
        vec![
            (&[0], Val::Bool(true)),
            (&[0, 0], Val::U32(cx)),
            (&[0, 1], Val::U32(cy)),
            (&[0, 2], Val::F32(vx)),
            (&[0, 3], Val::F32(vy)),
            (&[1], Val::U32(self.item_handle)),
        ]
    }
}

pub enum DeltaEnt {
    Create(u32, u32, Vec<FieldWrite>),
    Update(u32, Vec<FieldWrite>),
    Delete(u32),
}

pub struct ExtraTick {
    pub server_tick: u32,
    pub ops: Vec<DeltaEnt>,
    pub msgs: Vec<(u32, Vec<u8>)>,
}

pub struct SyntheticDemo {
    pub base_server_tick: u32,
    pub game_start_time: f32,
    pub initial_game_state: i32,
    pub game_mode: i32,
    pub extra_gr_fields: Vec<(Vec<u16>, Val)>,
    pub rad_hero: HeroSpec,
    pub dire_hero: HeroSpec,
    pub rad_reliable_gold: i32,
    pub rad_unreliable_gold: i32,
    pub rad_net_worth: i32,
    pub rad_courier_handle: Option<u32>,
    pub rad_wisdom_shrines_taken: i32,
    pub rad_selected_hero_override: Option<u32>,
    rad_valve_id: i32,
    dire_valve_id: i32,
    extra_hero_classes: Vec<(u32, &'static str)>,
    pub extra_heroes: Vec<HeroSpec>,
    pub extra_pr_fields: Vec<(Vec<u16>, Val)>,
    pub npcs: Vec<NpcSpec>,
    pub abilities: Vec<AbilitySpec>,
    pub items: Vec<ItemSpec>,
    pub ground_items: Vec<GroundItemSpec>,
    pub fish_items: Vec<(u32, i32)>,
    pub runes: Vec<(u32, (f32, f32), i32)>,
    pub shops: Vec<(u32, (f32, f32))>,
    pub entity_names: Vec<&'static str>,
    pub unit_names: Vec<&'static str>,
    pub modifier_names: Vec<&'static str>,
    pub combat_log_names: Vec<&'static str>,
    pub modifiers: Vec<ModSpec>,
    pub rad_hidden_indices: Vec<u32>,
    pub dire_hidden_indices: Vec<u32>,
    pub world_trees: Option<[u64; 40]>,
    pub mid_frames: Vec<(usize, u32, Vec<u8>)>,
    pub extra_ticks: Vec<ExtraTick>,
}

impl SyntheticDemo {
    pub fn new(rad: HeroClass, dire: HeroClass) -> Self {
        let rad_cls = 30;
        let (dire_cls, extra_hero_classes) = if rad.class_name == dire.class_name {
            (rad_cls, vec![(rad_cls, rad.class_name)])
        } else {
            (31, vec![(rad_cls, rad.class_name), (31, dire.class_name)])
        };
        Self {
            base_server_tick: 3000,
            game_start_time: 90.0,
            initial_game_state: 5,
            game_mode: 1,
            extra_gr_fields: Vec::new(),
            rad_hero: HeroSpec::new(10, rad_cls, TEAM_RADIANT, 0),
            dire_hero: HeroSpec::new(11, dire_cls, TEAM_DIRE, 1),
            rad_reliable_gold: 200,
            rad_unreliable_gold: 800,
            rad_net_worth: 4000,
            rad_courier_handle: None,
            rad_wisdom_shrines_taken: 0,
            rad_selected_hero_override: None,
            rad_valve_id: rad.valve_id,
            dire_valve_id: dire.valve_id,
            extra_hero_classes,
            extra_heroes: Vec::new(),
            extra_pr_fields: Vec::new(),
            npcs: Vec::new(),
            abilities: Vec::new(),
            items: Vec::new(),
            ground_items: Vec::new(),
            fish_items: Vec::new(),
            runes: Vec::new(),
            shops: Vec::new(),
            entity_names: Vec::new(),
            unit_names: Vec::new(),
            modifier_names: Vec::new(),
            combat_log_names: Vec::new(),
            modifiers: Vec::new(),
            rad_hidden_indices: Vec::new(),
            dire_hidden_indices: Vec::new(),
            world_trees: None,
            mid_frames: Vec::new(),
            extra_ticks: Vec::new(),
        }
    }

    pub fn register_hero_class(&mut self, hero: HeroClass) -> u32 {
        self.register_custom_class(hero.class_name)
    }

    pub fn register_npc_class(&mut self, class_name: &'static str) -> u32 {
        self.register_custom_class(class_name)
    }

    fn register_custom_class(&mut self, class_name: &'static str) -> u32 {
        if let Some(&(cid, _)) = self
            .extra_hero_classes
            .iter()
            .find(|&&(_, name)| name == class_name)
        {
            return cid;
        }
        let next = self
            .extra_hero_classes
            .iter()
            .map(|&(cid, _)| cid + 1)
            .max()
            .unwrap_or(30);
        self.extra_hero_classes.push((next, class_name));
        next
    }

    pub fn add_entity_name(&mut self, name: &'static str) -> i32 {
        if let Some(pos) = self.entity_names.iter().position(|&n| n == name) {
            return pos as i32;
        }
        let idx = self.entity_names.len() as i32;
        self.entity_names.push(name);
        idx
    }

    pub fn add_unit_name(&mut self, name: &'static str) -> i32 {
        if let Some(pos) = self.unit_names.iter().position(|&n| n == name) {
            return pos as i32;
        }
        let idx = self.unit_names.len() as i32;
        self.unit_names.push(name);
        idx
    }

    pub fn add_modifier_name(&mut self, name: &'static str) -> i32 {
        if let Some(pos) = self.modifier_names.iter().position(|&n| n == name) {
            return pos as i32;
        }
        let idx = self.modifier_names.len() as i32;
        self.modifier_names.push(name);
        idx
    }

    pub fn give_rad_ability(&mut self, idx: u32, key: &'static str, level: i32) -> u32 {
        let name_idx = self.add_entity_name(key);
        self.abilities.push(AbilitySpec::new(idx, name_idx, level));
        let h = Handle::new(idx, 1).raw();
        self.rad_hero.abilities.push(h);
        h
    }

    pub fn give_dire_ability(&mut self, idx: u32, key: &'static str, level: i32) -> u32 {
        let name_idx = self.add_entity_name(key);
        self.abilities.push(AbilitySpec::new(idx, name_idx, level));
        let h = Handle::new(idx, 1).raw();
        self.dire_hero.abilities.push(h);
        h
    }

    pub fn give_rad_hidden_ability(&mut self, idx: u32, key: &'static str, level: i32) -> u32 {
        let name_idx = self.add_entity_name(key);
        let mut spec = AbilitySpec::new(idx, name_idx, level);
        spec.hidden = true;
        self.abilities.push(spec);
        let h = Handle::new(idx, 1).raw();
        self.rad_hero.abilities.push(h);
        h
    }

    pub fn give_rad_item(&mut self, idx: u32, slot: usize, key: &'static str) -> u32 {
        let name_idx = self.add_entity_name(key);
        self.items.push(ItemSpec::new(idx, name_idx, 0));
        let h = Handle::new(idx, 1).raw();
        self.rad_hero.items.push((slot, h));
        h
    }

    pub fn give_dire_item(&mut self, idx: u32, slot: usize, key: &'static str) -> u32 {
        let name_idx = self.add_entity_name(key);
        self.items.push(ItemSpec::new(idx, name_idx, 1));
        let h = Handle::new(idx, 1).raw();
        self.dire_hero.items.push((slot, h));
        h
    }

    pub fn build(self) -> Vec<u8> {
        let (send_tables, class_info) = build_schema(&self.extra_hero_classes);
        let server_info = pb_msg(&[pb_i32(11, MAX_CLASSES)]);
        let st_baseline = create_string_table("instancebaseline", &[]);
        let ent_pairs: Vec<(&str, Option<&[u8]>)> =
            self.entity_names.iter().map(|&n| (n, None)).collect();
        let st_ent = create_string_table("EntityNames", &ent_pairs);
        let unit_pairs: Vec<(&str, Option<&[u8]>)> =
            self.unit_names.iter().map(|&n| (n, None)).collect();
        let st_unit = create_string_table("UnitNames", &unit_pairs);
        let mod_pairs: Vec<(&str, Option<&[u8]>)> =
            self.modifier_names.iter().map(|&n| (n, None)).collect();
        let st_mod = create_string_table("ModifierNames", &mod_pairs);
        let cl_pairs: Vec<(&str, Option<&[u8]>)> =
            self.combat_log_names.iter().map(|&n| (n, None)).collect();
        let st_cl = create_string_table("CombatLogNames", &cl_pairs);
        let mod_blobs: Vec<Vec<u8>> = self.modifiers.iter().map(ModSpec::encode).collect();
        let mod_keys: Vec<String> = (0..mod_blobs.len()).map(|i| format!("{i}")).collect();
        let active_pairs: Vec<(&str, Option<&[u8]>)> = mod_keys
            .iter()
            .zip(&mod_blobs)
            .map(|(k, b)| (k.as_str(), Some(b.as_slice())))
            .collect();
        let st_active = create_string_table("ActiveModifiers", &active_pairs);

        let signon = packet_payload(&[
            (SVC_SERVER_INFO, &server_info),
            (SVC_CREATE_STRING_TABLE, &st_baseline),
            (SVC_CREATE_STRING_TABLE, &st_ent),
            (SVC_CREATE_STRING_TABLE, &st_unit),
            (SVC_CREATE_STRING_TABLE, &st_mod),
            (SVC_CREATE_STRING_TABLE, &st_cl),
            (SVC_CREATE_STRING_TABLE, &st_active),
        ]);

        let mut gr_fields: Vec<(Vec<u16>, Val)> = vec![
            (vec![0], Val::Bool(true)),
            (vec![0, 0], Val::I32(self.initial_game_state)),
            (vec![0, 1], Val::Bool(false)),
            (vec![0, 2], Val::I32(0)),
            (vec![0, 3], Val::I32(0)),
            (vec![0, 4], Val::F32(self.game_start_time)),
            (vec![0, 5], Val::F32(0.0)),
            (vec![0, 6], Val::I32(0)),
            (vec![0, 7], Val::U64(99)),
            (vec![0, 8], Val::I32(self.game_mode)),
        ];
        gr_fields.extend(self.extra_gr_fields.iter().cloned());
        gr_fields.sort_by(|(a, _), (b, _)| a.cmp(b));
        let rad_h = self
            .rad_selected_hero_override
            .unwrap_or_else(|| Handle::new(self.rad_hero.idx, 1).raw());
        let dire_h = Handle::new(self.dire_hero.idx, 1).raw();
        let mut pr_fields: Vec<(Vec<u16>, Val)> = vec![
            (vec![0, 0, 0], Val::I32(TEAM_RADIANT)),
            (vec![0, 0, 1], Val::I32(2)),
            (vec![0, 1, 0], Val::I32(TEAM_DIRE)),
            (vec![0, 1, 1], Val::I32(2)),
            (vec![1, 0, 0], Val::I32(self.rad_valve_id)),
            (vec![1, 0, 1], Val::U32(rad_h)),
            (vec![1, 0, 2], Val::I32(0)),
            (vec![1, 0, 3], Val::I32(self.rad_hero.level)),
            (vec![1, 0, 4], Val::I32(0)),
            (vec![1, 1, 0], Val::I32(self.dire_valve_id)),
            (vec![1, 1, 1], Val::U32(dire_h)),
            (vec![1, 1, 2], Val::I32(0)),
            (vec![1, 1, 3], Val::I32(self.dire_hero.level)),
            (vec![1, 1, 4], Val::I32(0)),
        ];
        pr_fields.extend(self.extra_pr_fields.iter().cloned());
        pr_fields.sort_by(|(a, _), (b, _)| a.cmp(b));

        let mut rad_vis = [0u64; 16];
        let mut dire_vis = [0u64; 16];
        for idx in 10u32..120u32 {
            rad_vis[(idx / 64) as usize] |= 1u64 << (idx % 64);
            dire_vis[(idx / 64) as usize] |= 1u64 << (idx % 64);
        }
        for &idx in &self.rad_hidden_indices {
            if (idx as usize) < 16 * 64 {
                rad_vis[(idx / 64) as usize] &= !(1u64 << (idx % 64));
            }
        }
        for &idx in &self.dire_hidden_indices {
            if (idx as usize) < 16 * 64 {
                dire_vis[(idx / 64) as usize] &= !(1u64 << (idx % 64));
            }
        }
        let mut rad_data_fields: Vec<FieldWrite> = vec![
            (&[0, 0], Val::U64(!0u64)),
            (&[0, 1], Val::U64(!0u64)),
            (&[1, 0], Val::U64(rad_vis[0])),
            (&[1, 1], Val::U64(rad_vis[1])),
            (&[2, 0, 0], Val::I32(self.rad_reliable_gold)),
            (&[2, 0, 1], Val::I32(self.rad_unreliable_gold)),
            (&[2, 0, 2], Val::I32(self.rad_net_worth)),
        ];
        if let Some(ch) = self.rad_courier_handle {
            rad_data_fields.push((&[2, 0, 3], Val::U32(ch)));
        }
        rad_data_fields.push((&[2, 0, 4], Val::I32(self.rad_wisdom_shrines_taken)));
        let mut rad_data_owned: Vec<(Vec<u16>, Val)> = rad_data_fields
            .into_iter()
            .map(|(p, v)| (p.to_vec(), v))
            .collect();
        if let Some(tree_words) = self.world_trees {
            for (word_idx, word) in tree_words.into_iter().enumerate() {
                rad_data_owned.push((vec![3, word_idx as u16], Val::U64(word)));
            }
        }
        let dire_data_fields: Vec<FieldWrite> = vec![
            (&[0, 0], Val::U64(!0u64)),
            (&[0, 1], Val::U64(!0u64)),
            (&[1, 0], Val::U64(dire_vis[0])),
            (&[1, 1], Val::U64(dire_vis[1])),
            (&[2, 0, 0], Val::I32(100)),
            (&[2, 0, 1], Val::I32(500)),
            (&[2, 0, 2], Val::I32(2000)),
        ];
        let ctrl0: Vec<FieldWrite> = vec![(&[0], Val::I32(TEAM_RADIANT)), (&[1], Val::U32(0))];
        let ctrl1: Vec<FieldWrite> = vec![(&[0], Val::I32(TEAM_DIRE)), (&[1], Val::U32(2))];

        type OwnedCreate = (u32, u32, Vec<(Vec<u16>, Val)>);
        type BorrowedCreate<'a> = (u32, u32, Vec<(&'a [u16], Val)>);
        let mut creates: Vec<OwnedCreate> = vec![
            (1, CLS_GAMERULES, gr_fields),
            (2, CLS_PLAYER_RESOURCE, pr_fields),
            (3, CLS_DATA_RADIANT, rad_data_owned),
            (
                4,
                CLS_DATA_DIRE,
                dire_data_fields
                    .into_iter()
                    .map(|(p, v)| (p.to_vec(), v))
                    .collect(),
            ),
            (
                5,
                CLS_PLAYER_CONTROLLER,
                ctrl0.into_iter().map(|(p, v)| (p.to_vec(), v)).collect(),
            ),
            (
                6,
                CLS_PLAYER_CONTROLLER,
                ctrl1.into_iter().map(|(p, v)| (p.to_vec(), v)).collect(),
            ),
            (
                self.rad_hero.idx,
                self.rad_hero.class_id,
                self.rad_hero
                    .fields()
                    .into_iter()
                    .map(|(p, v)| (p.to_vec(), v))
                    .collect(),
            ),
            (
                self.dire_hero.idx,
                self.dire_hero.class_id,
                self.dire_hero
                    .fields()
                    .into_iter()
                    .map(|(p, v)| (p.to_vec(), v))
                    .collect(),
            ),
        ];
        for h in &self.extra_heroes {
            creates.push((
                h.idx,
                h.class_id,
                h.fields()
                    .into_iter()
                    .map(|(p, v)| (p.to_vec(), v))
                    .collect(),
            ));
        }
        for n in &self.npcs {
            creates.push((
                n.idx,
                n.class_id,
                n.fields()
                    .into_iter()
                    .map(|(p, v)| (p.to_vec(), v))
                    .collect(),
            ));
        }
        for a in &self.abilities {
            creates.push((
                a.idx,
                a.class_id,
                a.fields()
                    .into_iter()
                    .map(|(p, v)| (p.to_vec(), v))
                    .collect(),
            ));
        }
        for it in &self.items {
            creates.push((
                it.idx,
                CLS_ITEM,
                it.fields()
                    .into_iter()
                    .map(|(p, v)| (p.to_vec(), v))
                    .collect(),
            ));
        }
        for gi in &self.ground_items {
            creates.push((
                gi.idx,
                CLS_GROUND_ITEM,
                gi.fields()
                    .into_iter()
                    .map(|(p, v)| (p.to_vec(), v))
                    .collect(),
            ));
        }
        for &(idx, name_idx) in &self.fish_items {
            creates.push((
                idx,
                CLS_TIDEHUNTER_FISH,
                vec![(vec![0], Val::Bool(true)), (vec![0, 0], Val::I32(name_idx))],
            ));
        }
        for &(idx, (x, y), rune_type) in &self.runes {
            let (cx, cy, vx, vy) = s2_pos(x, y);
            creates.push((
                idx,
                CLS_RUNE,
                vec![
                    (vec![0], Val::Bool(true)),
                    (vec![0, 0], Val::U32(cx)),
                    (vec![0, 1], Val::U32(cy)),
                    (vec![0, 2], Val::F32(vx)),
                    (vec![0, 3], Val::F32(vy)),
                    (vec![1], Val::I32(rune_type)),
                ],
            ));
        }
        for &(idx, (x, y)) in &self.shops {
            let (cx, cy, vx, vy) = s2_pos(x, y);
            creates.push((
                idx,
                CLS_SHOP,
                vec![
                    (vec![0], Val::Bool(true)),
                    (vec![0, 0], Val::U32(cx)),
                    (vec![0, 1], Val::U32(cy)),
                    (vec![0, 2], Val::F32(vx)),
                    (vec![0, 3], Val::F32(vy)),
                ],
            ));
        }
        creates.sort_by_key(|(idx, _, _)| *idx);

        let borrowed: Vec<BorrowedCreate<'_>> = creates
            .iter()
            .map(|(idx, cls, vals)| {
                (
                    *idx,
                    *cls,
                    vals.iter().map(|(p, v)| (p.as_slice(), *v)).collect(),
                )
            })
            .collect();
        let ops: Vec<(u32, EntityOp<'_>)> = borrowed
            .iter()
            .map(|(idx, cls, vals)| {
                (
                    *idx,
                    EntityOp::Create {
                        class: *cls,
                        serial: 1,
                        values: vals.as_slice(),
                    },
                )
            })
            .collect();
        let pe1 = encode_packet_entities(&ops, None);
        let nt1 = pb_msg(&[pb_varint(1, u64::from(self.base_server_tick))]);
        let pkt1 = packet_payload(&[(NET_TICK, &nt1), (SVC_PACKET_ENTITIES, &pe1)]);

        let mut dem = Vec::new();
        dem.extend_from_slice(b"PBDEMS2\0");
        dem.extend_from_slice(&[0u8; 8]);
        dem.extend(dem_file_header(HEADER_BUILD));
        dem.extend(dem_frame(DEM_SIGNON_PACKET, NO_TICK, &signon));
        dem.extend(dem_frame(DEM_SEND_TABLES, NO_TICK, &send_tables));
        dem.extend(dem_frame(DEM_CLASS_INFO, NO_TICK, &class_info));
        dem.extend(dem_frame(DEM_SYNC_TICK, 0, &[]));
        dem.extend(dem_frame(DEM_PACKET, 1, &pkt1));

        let mut demo_tick = 3u32;
        let mut last_srv = self.base_server_tick;
        let mut last_pe_srv = self.base_server_tick;
        if self.extra_ticks.is_empty() {
            last_srv = self.base_server_tick + 2;
            let nt2 = pb_msg(&[pb_varint(1, u64::from(last_srv))]);
            let pkt2 = packet_payload(&[(NET_TICK, &nt2)]);
            dem.extend(dem_frame(DEM_PACKET, demo_tick, &pkt2));
            demo_tick += 2;
        } else {
            for (extra_idx, extra) in self.extra_ticks.into_iter().enumerate() {
                for &(at_idx, cmd, ref payload) in &self.mid_frames {
                    if at_idx == extra_idx {
                        dem.extend(dem_frame(cmd, demo_tick, payload));
                    }
                }
                last_srv = extra.server_tick;
                let nt = pb_msg(&[pb_varint(1, u64::from(extra.server_tick))]);
                let mut sorted = extra.ops;
                sorted.sort_by_key(|op| match op {
                    DeltaEnt::Create(i, _, _) | DeltaEnt::Update(i, _) | DeltaEnt::Delete(i) => *i,
                });
                let eops: Vec<(u32, EntityOp<'_>)> = sorted
                    .iter()
                    .map(|op| match op {
                        DeltaEnt::Create(i, cls, vals) => (
                            *i,
                            EntityOp::Create {
                                class: *cls,
                                serial: 1,
                                values: vals.as_slice(),
                            },
                        ),
                        DeltaEnt::Update(i, vals) => (
                            *i,
                            EntityOp::Update {
                                values: vals.as_slice(),
                            },
                        ),
                        DeltaEnt::Delete(i) => (*i, EntityOp::Delete),
                    })
                    .collect();
                let pe = (!eops.is_empty())
                    .then(|| encode_packet_entities(&eops, Some(last_pe_srv as i32)));
                if pe.is_some() {
                    last_pe_srv = extra.server_tick;
                }
                let mut msgs: Vec<(u32, &[u8])> = vec![(NET_TICK, &nt)];
                if let Some(ref b) = pe {
                    msgs.push((SVC_PACKET_ENTITIES, b.as_slice()));
                }
                for (k, p) in &extra.msgs {
                    msgs.push((*k, p.as_slice()));
                }
                let pkt = packet_payload(&msgs);
                dem.extend(dem_frame(DEM_PACKET, demo_tick, &pkt));
                demo_tick += 2;
            }
        }
        let nt_end = pb_msg(&[pb_varint(1, u64::from(last_srv + 2))]);
        let end_pkt = packet_payload(&[(NET_TICK, &nt_end)]);
        dem.extend(dem_frame(DEM_PACKET, demo_tick, &end_pkt));
        dem.extend(dem_frame(DEM_STOP, demo_tick + 2, &[]));
        dem
    }
}

pub fn encode_order_cast_no_target(entindex: i32, unit_idx: i32, ability_idx: i32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, 8), // DOTA_UNIT_ORDER_CAST_NO_TARGET
        pb_i32(3, unit_idx),
        pb_i32(5, ability_idx),
    ])
}

pub fn encode_order_train_ability(entindex: i32, unit_idx: i32, ability_idx: i32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, 11), // DOTA_UNIT_ORDER_TRAIN_ABILITY
        pb_i32(3, unit_idx),
        pb_i32(5, ability_idx),
    ])
}

pub fn encode_order_sell_item(entindex: i32, units: &[i32], item_idx: i32) -> Vec<u8> {
    let mut parts = vec![
        pb_i32(1, entindex),
        pb_i32(2, 17), // DOTA_UNIT_ORDER_SELL_ITEM
        pb_i32(5, item_idx),
    ];
    for &u in units {
        parts.push(pb_i32(3, u));
    }
    pb_msg(&parts)
}

pub fn encode_order_give_item(
    entindex: i32,
    units: &[i32],
    target_idx: i32,
    item_idx: i32,
) -> Vec<u8> {
    let mut parts = vec![
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::GIVE_ITEM),
        pb_i32(4, target_idx),
        pb_i32(5, item_idx),
    ];
    for &u in units {
        parts.push(pb_i32(3, u));
    }
    pb_msg(&parts)
}

pub fn encode_order_buyback(entindex: i32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::BUYBACK),
    ])
}

pub fn encode_order_eject_from_stash(entindex: i32, item_idx: i32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::EJECT_ITEM_FROM_STASH),
        pb_i32(5, item_idx),
    ])
}

pub fn encode_order_cast_target(
    entindex: i32,
    units: &[i32],
    ability_idx: i32,
    target_idx: i32,
) -> Vec<u8> {
    let mut parts = vec![
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::CAST_TARGET),
    ];
    for &u in units {
        parts.push(pb_i32(3, u));
    }
    parts.push(pb_i32(4, target_idx));
    parts.push(pb_i32(5, ability_idx));
    pb_msg(&parts)
}

pub fn encode_order_pickup_rune(entindex: i32, units: &[i32], rune_idx: i32) -> Vec<u8> {
    let mut parts = vec![
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::PICKUP_RUNE),
    ];
    for &u in units {
        parts.push(pb_i32(3, u));
    }
    parts.push(pb_i32(4, rune_idx));
    pb_msg(&parts)
}

pub fn encode_order_consume_item(
    entindex: i32,
    unit_idx: i32,
    item_idx: i32,
    target_idx: Option<i32>,
) -> Vec<u8> {
    let mut parts = vec![
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::CONSUME_ITEM),
        pb_i32(3, unit_idx),
        pb_i32(5, item_idx),
    ];
    if let Some(t) = target_idx {
        parts.push(pb_i32(4, t));
    }
    pb_msg(&parts)
}

pub fn encode_order_interact(entindex: i32, unit_idx: i32, target_idx: i32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::INTERACT),
        pb_i32(3, unit_idx),
        pb_i32(4, target_idx),
    ])
}

pub fn encode_order_move_target(entindex: i32, unit_idx: i32, target_idx: i32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, 2), // DOTA_UNIT_ORDER_MOVE_TO_TARGET
        pb_i32(3, unit_idx),
        pb_i32(4, target_idx),
    ])
}

pub fn encode_chat_message(source_player_id: i32, channel_type: u32, text: &str) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, source_player_id),
        pb_varint(2, u64::from(channel_type)),
        pb_text(3, text),
    ])
}

pub fn encode_chat_wheel(
    chat_message_id: u32,
    player_id: i32,
    param_hero_id: Option<i32>,
) -> Vec<u8> {
    let mut fields = vec![
        pb_varint(1, u64::from(chat_message_id)),
        pb_i32(2, player_id),
    ];
    if let Some(hero_id) = param_hero_id {
        fields.push(pb_i32(4, hero_id));
    }
    pb_msg(&fields)
}

pub fn encode_order_attack_target(entindex: i32, unit_idx: i32, target_idx: i32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::ATTACK_TARGET),
        pb_i32(3, unit_idx),
        pb_i32(4, target_idx),
    ])
}

pub fn encode_order_patrol(entindex: i32, unit_idx: i32, x: f32, y: f32) -> Vec<u8> {
    let pos = pb_msg(&[pb_f32(1, x), pb_f32(2, y), pb_f32(3, 128.0)]);
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::PATROL),
        pb_i32(3, unit_idx),
        pb_bytes(6, &pos),
    ])
}

pub fn encode_order_move_item(
    entindex: i32,
    unit_idx: i32,
    item_idx: i32,
    target_slot: i32,
) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::MOVE_ITEM),
        pb_i32(3, unit_idx),
        pb_i32(4, target_slot),
        pb_i32(5, item_idx),
    ])
}

pub fn encode_order_cast_position_queued(
    entindex: i32,
    unit_idx: i32,
    ability_idx: i32,
    x: f32,
    y: f32,
    queue: bool,
) -> Vec<u8> {
    let pos = pb_msg(&[pb_f32(1, x), pb_f32(2, y), pb_f32(3, 128.0)]);
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::CAST_POSITION),
        pb_i32(3, unit_idx),
        pb_i32(5, ability_idx),
        pb_bytes(6, &pos),
        pb_varint(7, u64::from(queue)),
    ])
}

pub fn encode_order_cast_toggle_alt(entindex: i32, unit_idx: i32, ability_idx: i32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::CAST_TOGGLE_ALT),
        pb_i32(3, unit_idx),
        pb_i32(5, ability_idx),
    ])
}

pub fn encode_order_cast_toggle_auto(entindex: i32, unit_idx: i32, ability_idx: i32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, dotadem::kinds::unit_orders::CAST_TOGGLE_AUTO),
        pb_i32(3, unit_idx),
        pb_i32(5, ability_idx),
    ])
}

#[allow(clippy::too_many_arguments)]
pub fn encode_combat_log_attack_hit(
    kind: u32,
    attacker_name_idx: u32,
    target_name_idx: u32,
    value: u32,
    health: i32,
    is_attacker_illusion: bool,
    is_target_illusion: bool,
    attacker_team: u32,
    target_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, u64::from(kind)),
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(7, u64::from(is_attacker_illusion)),
        pb_varint(8, 1),
        pb_varint(9, u64::from(is_target_illusion)),
        pb_varint(10, 1),
        pb_varint(13, u64::from(value)),
        pb_i32(14, health),
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
        pb_varint(29, u64::from(target_team)),
        pb_varint(49, 1), // DOTA_DAMAGE_TYPE_PHYSICAL
        pb_varint(51, 1), // DOTA_DAMAGE_CATEGORY_ATTACK
    ])
}

pub fn encode_combat_log_death_illusion(
    attacker_name_idx: u32,
    target_name_idx: u32,
    is_attacker_hero: bool,
    attacker_team: u32,
    target_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 4), // DOTA_COMBATLOG_DEATH
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(8, u64::from(is_attacker_hero)),
        pb_varint(9, 1),  // is_target_illusion
        pb_varint(10, 1), // is_target_hero
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
        pb_varint(29, u64::from(target_team)),
    ])
}

pub fn encode_chat_event(event_type: i32, value: u32, playerid_1: i32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, event_type),
        pb_varint(2, u64::from(value)),
        pb_sint32(3, playerid_1),
    ])
}

pub fn encode_chat_event_wisdom(playerid_1: i32, xp: u32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, dotadem::message::dota::ChatEventType::RUNE_PICKUP.0),
        pb_varint(2, 8),
        pb_sint32(3, playerid_1),
        pb_varint(9, u64::from(xp)),
        pb_varint(10, u64::from(xp)),
    ])
}

#[allow(clippy::too_many_arguments)]
pub fn encode_combat_log_item_ex(
    attacker_name_idx: u32,
    target_name_idx: Option<u32>,
    inflictor_name_idx: u32,
    attacker_team: u32,
    target_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    let mut fields = vec![
        pb_varint(1, 6), // DOTA_COMBATLOG_ITEM
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(6, u64::from(inflictor_name_idx)),
        pb_varint(8, 1), // is_attacker_hero
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
        pb_varint(29, u64::from(target_team)),
    ];
    if let Some(target) = target_name_idx {
        fields.push(pb_varint(2, u64::from(target)));
        fields.push(pb_varint(10, 1)); // is_target_hero
    }
    pb_msg(&fields)
}

#[allow(clippy::too_many_arguments)]
pub fn encode_combat_log_damage_with_source(
    attacker_name_idx: u32,
    damage_source_name_idx: u32,
    target_name_idx: u32,
    inflictor_name_idx: Option<u32>,
    value: u32,
    damage_type: u32,
    is_attacker_hero: bool,
    is_target_hero: bool,
    attacker_team: u32,
    target_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    let mut fields = vec![
        pb_varint(1, 0), // DOTA_COMBATLOG_DAMAGE
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(5, u64::from(damage_source_name_idx)),
        pb_varint(8, u64::from(is_attacker_hero)),
        pb_varint(10, u64::from(is_target_hero)),
        pb_varint(13, u64::from(value)),
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
        pb_varint(29, u64::from(target_team)),
        pb_varint(49, u64::from(damage_type)),
    ];
    if let Some(infl) = inflictor_name_idx {
        fields.push(pb_varint(6, u64::from(infl)));
    }
    pb_msg(&fields)
}

pub fn encode_combat_log_death_no_attacker(
    target_name_idx: u32,
    target_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 4), // DOTA_COMBATLOG_DEATH
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(10, 1), // is_target_hero
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(29, u64::from(target_team)),
    ])
}

pub fn encode_combat_log_building_death(
    attacker_name_idx: u32,
    target_name_idx: u32,
    attacker_team: u32,
    target_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 4), // DOTA_COMBATLOG_DEATH
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(8, 1), // is_attacker_hero
        pb_varint(10, 0),
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
        pb_varint(29, u64::from(target_team)),
        pb_varint(37, 1), // is_target_building
    ])
}

pub type StringTableEntry<'a> = (&'a str, Option<&'a [u8]>);

pub fn encode_string_tables_snapshot(tables: &[(&str, &[StringTableEntry<'_>])]) -> Vec<u8> {
    let table_msgs: Vec<Vec<u8>> = tables
        .iter()
        .map(|&(name, items)| {
            let mut fields = vec![pb_text(1, name)];
            for &(key, data) in items {
                let mut item_fields = vec![pb_bytes(1, key.as_bytes())];
                if let Some(raw) = data {
                    item_fields.push(pb_bytes(2, raw));
                }
                fields.push(pb_bytes(2, &pb_msg(&item_fields)));
            }
            pb_bytes(1, &pb_msg(&fields))
        })
        .collect();
    pb_msg(&table_msgs)
}

#[allow(clippy::too_many_arguments)]
pub fn encode_combat_log_damage_ex(
    attacker_name_idx: u32,
    target_name_idx: u32,
    inflictor_name_idx: Option<u32>,
    value: u32,
    damage_type: u32,
    is_attacker_hero: bool,
    is_target_hero: bool,
    target_is_self: bool,
    attacker_team: u32,
    target_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    let mut fields = vec![
        pb_varint(1, 0), // DOTA_COMBATLOG_DAMAGE
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(8, u64::from(is_attacker_hero)),
        pb_varint(10, u64::from(is_target_hero)),
        pb_varint(13, u64::from(value)),
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
        pb_varint(29, u64::from(target_team)),
        pb_varint(48, u64::from(target_is_self)),
        pb_varint(49, u64::from(damage_type)),
    ];
    if let Some(infl) = inflictor_name_idx {
        fields.push(pb_varint(6, u64::from(infl)));
    }
    pb_msg(&fields)
}

pub fn encode_combat_log_unit_death(
    attacker_name_idx: u32,
    target_name_idx: u32,
    attacker_team: u32,
    target_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 4), // DOTA_COMBATLOG_DEATH
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(8, 1),
        pb_varint(10, 0),
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
        pb_varint(29, u64::from(target_team)),
    ])
}

pub fn encode_combat_log_gold(
    target_name_idx: u32,
    value: u32,
    gold_reason: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 8), // DOTA_COMBATLOG_GOLD
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(10, 1),
        pb_varint(13, u64::from(value)),
        pb_f32(15, timestamp),
        pb_varint(23, u64::from(gold_reason)),
        pb_f32(24, timestamp),
    ])
}

pub fn encode_modifier_removed(parent_handle: u32, index: i32, serial_num: i32) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 2), // DOTA_MODIFIER_ENTRY_TYPE_REMOVED
        pb_varint(2, u64::from(parent_handle)),
        pb_i32(3, index),
        pb_i32(4, serial_num),
    ])
}

pub fn encode_particle_create_on_entity(
    index: u32,
    resource_path: &str,
    entity_handle: u32,
) -> Vec<u8> {
    let hash = dotadem::name_hash::resource_id(resource_path);
    let create = pb_msg(&[pb_fixed64(1, hash), pb_varint(3, u64::from(entity_handle))]);
    pb_msg(&[
        pb_varint(1, 0), // GAME_PARTICLE_MANAGER_EVENT_CREATE
        pb_varint(2, u64::from(index)),
        pb_bytes(4, &create),
    ])
}

pub fn encode_tracking_projectile(
    source: u32,
    target: u32,
    move_speed: i32,
    is_attack: bool,
    ability: Option<u32>,
    handle: i32,
    launch_tick: i32,
) -> Vec<u8> {
    let mut fields = vec![
        pb_varint(1, u64::from(source)),
        pb_varint(2, u64::from(target)),
        pb_i32(3, move_speed),
        pb_varint(6, 1),
        pb_varint(7, u64::from(is_attack)),
        pb_i32(12, launch_tick),
        pb_i32(13, handle),
    ];
    if let Some(ab) = ability {
        fields.push(pb_varint(18, u64::from(ab)));
    }
    pb_msg(&fields)
}

pub fn encode_order_radar(entindex: i32, x: f32, y: f32) -> Vec<u8> {
    let pos = pb_msg(&[pb_f32(1, x), pb_f32(2, y), pb_f32(3, 128.0)]);
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, 31), // DOTA_UNIT_ORDER_RADAR
        pb_bytes(6, &pos),
    ])
}

pub fn encode_order_cast_position(
    entindex: i32,
    unit_idx: i32,
    ability_idx: i32,
    x: f32,
    y: f32,
) -> Vec<u8> {
    let pos = pb_msg(&[pb_f32(1, x), pb_f32(2, y), pb_f32(3, 128.0)]);
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, 5), // DOTA_UNIT_ORDER_CAST_POSITION
        pb_i32(3, unit_idx),
        pb_i32(5, ability_idx),
        pb_bytes(6, &pos),
    ])
}

pub fn encode_create_linear_projectile(
    entindex: i32,
    handle: i32,
    origin: (f32, f32),
    velocity: (f32, f32),
    max_speed: f32,
    distance: f32,
) -> Vec<u8> {
    let orig = pb_msg(&[pb_f32(1, origin.0), pb_f32(2, origin.1), pb_f32(3, 128.0)]);
    let vel = pb_msg(&[pb_f32(1, velocity.0), pb_f32(2, velocity.1)]);
    pb_msg(&[
        pb_bytes(1, &orig),
        pb_bytes(2, &vel),
        pb_i32(4, entindex),
        pb_i32(6, handle),
        pb_f32(8, max_speed),
        pb_f32(11, distance),
    ])
}

pub fn encode_tracking_projectile_loc(
    source: u32,
    target: u32,
    source_loc: (f32, f32),
    move_speed: i32,
    is_attack: bool,
    handle: i32,
    launch_tick: i32,
) -> Vec<u8> {
    let loc = pb_msg(&[
        pb_f32(1, source_loc.0),
        pb_f32(2, source_loc.1),
        pb_f32(3, 128.0),
    ]);
    pb_msg(&[
        pb_bytes(1, &loc),
        pb_varint(2, u64::from(target)),
        pb_i32(3, move_speed),
        pb_varint(5, 1), // dodgeable
        pb_varint(6, u64::from(is_attack)),
        pb_i32(12, launch_tick),
        pb_i32(13, handle),
        pb_varint(14, u64::from(source)),
    ])
}

pub fn encode_tracking_projectile_loc_to_pos(
    source: u32,
    source_loc: (f32, f32),
    target_loc: (f32, f32),
    move_speed: i32,
    handle: i32,
    launch_tick: i32,
) -> Vec<u8> {
    let sloc = pb_msg(&[
        pb_f32(1, source_loc.0),
        pb_f32(2, source_loc.1),
        pb_f32(3, 128.0),
    ]);
    let tloc = pb_msg(&[
        pb_f32(1, target_loc.0),
        pb_f32(2, target_loc.1),
        pb_f32(3, 128.0),
    ]);
    pb_msg(&[
        pb_bytes(1, &sloc),
        pb_i32(3, move_speed),
        pb_varint(5, 0),
        pb_varint(6, 0),
        pb_bytes(10, &tloc),
        pb_i32(12, launch_tick),
        pb_i32(13, handle),
        pb_varint(14, u64::from(source)),
    ])
}

pub fn encode_order_cast_target_tree(
    entindex: i32,
    unit_idx: i32,
    ability_idx: i32,
    tree_id: i32,
) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, entindex),
        pb_i32(2, 7), // DOTA_UNIT_ORDER_CAST_TARGET_TREE
        pb_i32(3, unit_idx),
        pb_i32(4, tree_id),
        pb_i32(5, ability_idx),
    ])
}

pub fn encode_destroy_tracking_projectile(handle: i32) -> Vec<u8> {
    pb_msg(&[pb_i32(1, handle)])
}

pub fn encode_destroy_linear_projectile(handle: i32) -> Vec<u8> {
    pb_msg(&[pb_i32(1, handle)])
}

pub fn encode_dodge_tracking_projectiles(entindex: i32, attacks_only: bool) -> Vec<u8> {
    pb_msg(&[pb_i32(1, entindex), pb_varint(2, u64::from(attacks_only))])
}

pub fn encode_particle_create_for_modifiers(
    index: u32,
    resource_path: &str,
    carrier_handle: u32,
) -> Vec<u8> {
    let hash = dotadem::name_hash::resource_id(resource_path);
    let create = pb_msg(&[
        pb_fixed64(1, hash),
        pb_i32(2, 2),
        pb_varint(4, u64::from(carrier_handle)),
    ]);
    pb_msg(&[
        pb_varint(1, 0), // GAME_PARTICLE_MANAGER_EVENT_CREATE
        pb_varint(2, u64::from(index)),
        pb_bytes(4, &create),
    ])
}

pub fn encode_particle_update_ent(index: u32, control_point: i32, entity_handle: u32) -> Vec<u8> {
    let update = pb_msg(&[
        pb_i32(1, control_point),
        pb_varint(2, u64::from(entity_handle)),
    ]);
    pb_msg(&[
        pb_varint(1, 5), // GAME_PARTICLE_MANAGER_EVENT_UPDATE_ENT
        pb_varint(2, u64::from(index)),
        pb_bytes(12, &update),
    ])
}

pub fn encode_order_move_position(entindex: i32, units: &[i32], x: f32, y: f32) -> Vec<u8> {
    let pos = pb_msg(&[pb_f32(1, x), pb_f32(2, y), pb_f32(3, 128.0)]);
    let mut parts = vec![pb_i32(1, entindex), pb_i32(2, 1)]; // DOTA_UNIT_ORDER_MOVE_TO_POSITION
    for &u in units {
        parts.push(pb_i32(3, u));
    }
    parts.push(pb_bytes(6, &pos));
    pb_msg(&parts)
}

pub fn encode_order_cast_no_target_units(
    entindex: i32,
    units: &[i32],
    ability_idx: i32,
) -> Vec<u8> {
    let mut parts = vec![pb_i32(1, entindex), pb_i32(2, 8)]; // DOTA_UNIT_ORDER_CAST_NO_TARGET
    for &u in units {
        parts.push(pb_i32(3, u));
    }
    parts.push(pb_i32(5, ability_idx));
    pb_msg(&parts)
}

pub fn encode_order_cast_position_units(
    entindex: i32,
    units: &[i32],
    ability_idx: i32,
    x: f32,
    y: f32,
) -> Vec<u8> {
    let pos = pb_msg(&[pb_f32(1, x), pb_f32(2, y), pb_f32(3, 128.0)]);
    let mut parts = vec![pb_i32(1, entindex), pb_i32(2, 5)]; // DOTA_UNIT_ORDER_CAST_POSITION
    for &u in units {
        parts.push(pb_i32(3, u));
    }
    parts.push(pb_i32(5, ability_idx));
    parts.push(pb_bytes(6, &pos));
    pb_msg(&parts)
}

pub fn encode_combat_log_ability(
    attacker_name_idx: u32,
    inflictor_name_idx: u32,
    attacker_team: u32,
    ability_level: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 5), // DOTA_COMBATLOG_ABILITY
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(6, u64::from(inflictor_name_idx)),
        pb_varint(8, 1), // is_attacker_hero
        pb_f32(15, timestamp),
        pb_varint(20, u64::from(ability_level)),
        pb_varint(28, u64::from(attacker_team)),
    ])
}

pub fn encode_combat_log_ability_target(
    attacker_name_idx: u32,
    target_name_idx: u32,
    inflictor_name_idx: u32,
    attacker_team: u32,
    target_team: u32,
    ability_level: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 5), // DOTA_COMBATLOG_ABILITY
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(6, u64::from(inflictor_name_idx)),
        pb_varint(8, 1),  // is_attacker_hero
        pb_varint(10, 1), // is_target_hero
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(20, u64::from(ability_level)),
        pb_varint(28, u64::from(attacker_team)),
        pb_varint(29, u64::from(target_team)),
    ])
}

pub fn encode_combat_log_damage(
    attacker_name_idx: u32,
    target_name_idx: u32,
    value: u32,
    damage_type: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 0), // DOTA_COMBATLOG_DAMAGE
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(8, 1),  // is_attacker_hero
        pb_varint(10, 1), // is_target_hero
        pb_varint(13, u64::from(value)),
        pb_f32(15, timestamp),
        pb_varint(49, u64::from(damage_type)),
    ])
}

pub fn encode_combat_log_death(
    attacker_name_idx: u32,
    target_name_idx: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 4), // DOTA_COMBATLOG_DEATH
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(8, 1),  // is_attacker_hero
        pb_varint(10, 1), // is_target_hero
        pb_f32(15, timestamp),
    ])
}

#[allow(clippy::too_many_arguments)]
pub fn encode_combat_log_death_ex(
    attacker_name_idx: u32,
    target_name_idx: u32,
    inflictor_name_idx: Option<u32>,
    is_attacker_hero: bool,
    is_target_hero: bool,
    attacker_team: u32,
    target_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    let mut fields = vec![
        pb_varint(1, 4), // DOTA_COMBATLOG_DEATH
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(8, u64::from(is_attacker_hero)),
        pb_varint(10, u64::from(is_target_hero)),
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
        pb_varint(29, u64::from(target_team)),
    ];
    if let Some(infl) = inflictor_name_idx {
        fields.push(pb_varint(6, u64::from(infl)));
    }
    pb_msg(&fields)
}

pub fn encode_combat_log_item(
    attacker_name_idx: u32,
    inflictor_name_idx: u32,
    attacker_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 6), // DOTA_COMBATLOG_ITEM
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(6, u64::from(inflictor_name_idx)),
        pb_varint(8, 1), // is_attacker_hero
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
    ])
}

pub fn encode_combat_log_pickup_rune(
    attacker_name_idx: u32,
    attacker_team: u32,
    rune_type: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_varint(1, 21), // DOTA_COMBATLOG_PICKUP_RUNE
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(8, 1), // is_attacker_hero
        pb_varint(13, u64::from(rune_type)),
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
    ])
}

pub fn encode_combat_log_bulk(entries: &[Vec<u8>]) -> Vec<u8> {
    let fields: Vec<Vec<u8>> = entries.iter().map(|e| pb_bytes(1, e)).collect();
    pb_msg(&fields)
}

pub fn encode_particle_create(index: u32, resource_path: &str, owner_handle: u32) -> Vec<u8> {
    let hash = dotadem::name_hash::resource_id(resource_path);
    let create = pb_msg(&[pb_fixed64(1, hash), pb_varint(4, u64::from(owner_handle))]);
    pb_msg(&[
        pb_varint(1, 0), // GAME_PARTICLE_MANAGER_EVENT_CREATE
        pb_varint(2, u64::from(index)),
        pb_bytes(4, &create),
    ])
}

pub fn encode_particle_update_transform(
    index: u32,
    control_point: i32,
    x: f32,
    y: f32,
    z: f32,
) -> Vec<u8> {
    let vec = pb_msg(&[pb_f32(1, x), pb_f32(2, y), pb_f32(3, z)]);
    let update = pb_msg(&[pb_i32(1, control_point), pb_bytes(2, &vec)]);
    pb_msg(&[
        pb_varint(1, 27), // GAME_PARTICLE_MANAGER_EVENT_UPDATE_TRANSFORM
        pb_varint(2, u64::from(index)),
        pb_bytes(30, &update),
    ])
}

pub struct DecodedDemo {
    pub match_info: Option<dotaoss_proto::MatchInfo>,
    pub snapshots: Vec<WorldView>,
    pub rad_views: Vec<WorldView>,
    pub dire_views: Vec<WorldView>,
    pub rad_events: Vec<(u32, Vec<EventKind>)>,
    pub dire_events: Vec<(u32, Vec<EventKind>)>,
    pub orders: Vec<SlotOrder>,
    pub events: Vec<(u32, Vec<EventKind>)>,
    pub seat_names: Vec<(SlotId, String)>,
    pub heard: Vec<dotaoss_proto::Heard>,
}

struct TempDrp(PathBuf);
impl Drop for TempDrp {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_file(&self.0)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("failed to remove temp file {}: {err}", self.0.display());
        }
    }
}

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

pub fn convert_and_validate(dem_bytes: Vec<u8>) -> DecodedDemo {
    try_convert_and_validate_with_opts(
        dem_bytes,
        ConvertOptions {
            trailer: false,
            ..ConvertOptions::default()
        },
    )
    .expect("synthetic demo must convert and validate cleanly")
    .0
}

pub fn convert_and_validate_full(
    dem_bytes: Vec<u8>,
) -> (DecodedDemo, ConvertStats, Vec<MetaRecord>) {
    try_convert_and_validate_with_opts(
        dem_bytes,
        ConvertOptions {
            trailer: true,
            ..ConvertOptions::default()
        },
    )
    .expect("synthetic demo must convert and validate cleanly")
}

pub fn try_convert_and_validate_with_opts(
    dem_bytes: Vec<u8>,
    opts: ConvertOptions,
) -> Result<(DecodedDemo, ConvertStats, Vec<MetaRecord>), String> {
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "dotaoss-convert-hunt-{}-{seq}.drp",
        std::process::id()
    ));
    let guard = TempDrp(path);
    let trailer = opts.trailer;
    let stats = convert_reader(Cursor::new(dem_bytes), &guard.0, &opts)
        .map_err(|e| format!("convert_reader error: {e}"))?;

    let meta_records = if trailer {
        let mut f = File::open(&guard.0).map_err(|e| format!("open drp: {e}"))?;
        meta_in_replay(&mut f)
            .map_err(|e| format!("meta_in_replay: {e}"))?
            .map(|bytes| {
                decode_meta(&bytes)
                    .map(|m| m.records)
                    .map_err(|e| format!("decode_meta: {e}"))
            })
            .transpose()?
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut unpacked = UnpackedReplay::new(File::open(&guard.0).map_err(|e| format!("open: {e}"))?);
    let mut reader = FrameReader::new();
    let mut chunk = vec![0u8; 64 * 1024];

    let mut full_session: Option<ClientSession> = None;
    let mut projectors = [
        SideProjector::for_replay(Team::Radiant),
        SideProjector::for_replay(Team::Dire),
    ];
    let mut team_sessions: Option<[ClientSession; 2]> = None;

    let mut match_info: Option<dotaoss_proto::MatchInfo> = None;
    let mut snapshots: Vec<WorldView> = Vec::new();
    let mut rad_views: Vec<WorldView> = Vec::new();
    let mut dire_views: Vec<WorldView> = Vec::new();
    let mut rad_events: Vec<(u32, Vec<EventKind>)> = Vec::new();
    let mut dire_events: Vec<(u32, Vec<EventKind>)> = Vec::new();
    let mut orders: Vec<SlotOrder> = Vec::new();
    let mut events: Vec<(u32, Vec<EventKind>)> = Vec::new();
    let mut seat_names: Vec<(SlotId, String)> = Vec::new();
    let mut heard: Vec<dotaoss_proto::Heard> = Vec::new();

    let mut join = dotaoss_replay::keyframes::JoinSkip::default();
    loop {
        let Some(record) = reader
            .next_message::<ReplayRecord>()
            .map_err(|e| format!("FrameReader: {e}"))?
        else {
            let limit = chunk.len().min(reader.remaining_room());
            let n = unpacked
                .read(&mut chunk[..limit])
                .map_err(|e| format!("decompress: {e}"))?;
            if n == 0 {
                break;
            }
            reader
                .push(&chunk[..n])
                .map_err(|e| format!("frame push: {e}"))?;
            continue;
        };
        if !join.admits(&record) {
            continue;
        }
        for (side, projector) in projectors.iter_mut().enumerate() {
            let Some(message) = projector.project_record(&record) else {
                continue;
            };
            if let ServerMsg::Tick(ref tick) = message {
                if side == 0 {
                    rad_views.push(tick.view.clone());
                    rad_events.push((tick.tick.index(), tick.events.clone()));
                } else {
                    dire_views.push(tick.view.clone());
                    dire_events.push((tick.tick.index(), tick.events.clone()));
                }
            }
            if let Some(sessions) = team_sessions.as_mut() {
                sessions[side]
                    .ingest(message, &mut ())
                    .map_err(|e| format!("team[{side}] ClientSession ingest: {e:?}"))?;
            }
        }
        match record {
            ReplayRecord::Heard(line) => {
                heard.push(line);
            }
            ReplayRecord::Orders {
                orders: tick_orders,
                ..
            } => {
                orders.extend(tick_orders);
            }
            ReplayRecord::Msg(msg) => {
                if let ServerMsg::SeatIdentity(ref identity) = msg {
                    seat_names.push((identity.slot, identity.name.clone()));
                }
                if let ServerMsg::MatchStart { ref info } = msg {
                    match_info = Some(info.as_ref().clone());
                    let st = MatchStatic::new(info).map_err(|e| format!("MatchStatic: {e:?}"))?;
                    let dire_slot = st
                        .roster()
                        .iter()
                        .find(|p| p.team == Team::Dire)
                        .ok_or_else(|| "missing dire pick".to_string())?
                        .slot;
                    full_session = Some(ClientSession::spectator(
                        st.clone(),
                        SessionOptions::default(),
                    ));
                    team_sessions = Some([
                        ClientSession::seat(
                            st.clone(),
                            SlotId::of::<0>(),
                            None,
                            SessionOptions::default(),
                        )
                        .map_err(|e| format!("rad seat session: {e:?}"))?,
                        ClientSession::seat(st, dire_slot, None, SessionOptions::default())
                            .map_err(|e| format!("dire seat session: {e:?}"))?,
                    ]);
                } else if let Some(s) = full_session.as_mut() {
                    s.ingest(msg.clone(), &mut ())
                        .map_err(|e| format!("full ClientSession ingest: {e:?}"))?;
                }
                match msg {
                    ServerMsg::Spectate(record) => {
                        snapshots.push(record.view);
                        events.push((record.tick.index(), record.events));
                    }
                    ServerMsg::Orders {
                        orders: tick_orders,
                        ..
                    } => {
                        orders.extend(tick_orders);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    Ok((
        DecodedDemo {
            match_info,
            snapshots,
            rad_views,
            dire_views,
            rad_events,
            dire_events,
            orders,
            events,
            seat_names,
            heard,
        },
        stats,
        meta_records,
    ))
}
