//! Synthetic adversarial red-team reproduction tests for confirmed defects in `dotaoss_dem_convert`.
//!
//! Every test constructs a self-contained synthetic Source 2 `.dem` byte stream, converts it
//! through the public [`dotaoss_dem_convert::convert_reader`] pipeline, and asserts the target
//! `DotaOSS` wire/gameplay contract.

#![forbid(unsafe_code)]

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use dotadem::{FieldOp, Handle};
use dotaoss_client_sdk::{ClientSession, MatchStatic, SessionOptions};
use dotaoss_core::Catalogue;
use dotaoss_core::admission::{Facts, UnknownReason, Verdict};
use dotaoss_core::projection::SideProjector;
use dotaoss_dem_convert::{ConvertOptions, convert_reader};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Aim, EffectId, EventKind, FrameReader, HeroId, MatchInfo, Order,
    ReplayRecord, ServerMsg, SlotId, SlotOrder, StatusFlags, Target, Team, UnitKind, WorldView,
};
use dotaoss_replay::reader::UnpackedReplay;

// =============================================================================
// Minimal synthetic Source 2 `.dem` wire encoder
// =============================================================================

const DEM_STOP: u32 = 0;
const DEM_FILE_HEADER: u32 = 1;
const DEM_SYNC_TICK: u32 = 3;
const DEM_SEND_TABLES: u32 = 4;
const DEM_CLASS_INFO: u32 = 5;
const DEM_PACKET: u32 = 7;
const DEM_SIGNON_PACKET: u32 = 8;
const NO_TICK: u32 = u32::MAX;

const NET_TICK: u32 = 4;
const SVC_SERVER_INFO: u32 = 40;
const SVC_CREATE_STRING_TABLE: u32 = 44;
const SVC_UPDATE_STRING_TABLE: u32 = 45;
const SVC_PACKET_ENTITIES: u32 = 55;
const DOTA_UM_SPECTATOR_UNIT_ORDERS: u32 = 547;
const DOTA_UM_COMBAT_LOG_DATA_HLTV: u32 = 554;

const MAX_CLASSES: i32 = 28;
const CLASS_ID_BITS: u32 = 5;

// Class IDs in our synthetic schema (0..28 < 32).
const CLS_GAMERULES: u32 = 0;
const CLS_PLAYER_RESOURCE: u32 = 1;
const CLS_DATA_RADIANT: u32 = 2;
const CLS_DATA_DIRE: u32 = 3;
const CLS_PLAYER_CONTROLLER: u32 = 4;
const CLS_THINKER: u32 = 5;
const CLS_NEUTRAL_CREEP: u32 = 6;
const CLS_ABILITY: u32 = 7;
const CLS_WARD_SENTRY: u32 = 8;
const CLS_HERO_DOOM: u32 = 9;
const CLS_HERO_WINDRUNNER: u32 = 10;
const CLS_HERO_PA: u32 = 11;
const CLS_HERO_MONKEY_KING: u32 = 12;
const CLS_HERO_VENGE: u32 = 13;
const CLS_HERO_ABADDON: u32 = 14;
const CLS_HERO_DARK_SEER: u32 = 15;
const CLS_HERO_KEZ: u32 = 16;
const CLS_HERO_FACELESS_VOID: u32 = 17;
const CLS_HERO_LESHRAC: u32 = 18;
const CLS_HERO_KUNKKA: u32 = 19;
const CLS_HERO_WRAITH_KING: u32 = 20;
const CLS_HERO_CHEN: u32 = 21;
const CLS_HERO_MUERTA: u32 = 22;
const CLS_HERO_RUBICK: u32 = 23;
const CLS_HERO_TREANT: u32 = 24;
const CLS_HERO_TROLL: u32 = 25;
const CLS_HERO_AXE: u32 = 26;
const CLS_HERO_TINY: u32 = 27;
const CLS_HERO_SHADOW_SHAMAN: u32 = 28;

// Source 2 `modifierstate` bits (verified against Dota 7.42a).
const S2_ROOTED: u64 = 1 << 0;
const S2_DISARMED: u64 = 1 << 1;
const S2_ATTACK_IMMUNE: u64 = 1 << 2;
const S2_SILENCED: u64 = 1 << 3;
const S2_MUTED: u64 = 1 << 4;
const S2_STUNNED: u64 = 1 << 5;
const S2_HEXED: u64 = 1 << 6;
const S2_INVISIBLE: u64 = 1 << 7;
const S2_INVULNERABLE: u64 = 1 << 8;
const S2_PASSIVES_DISABLED: u64 = 1 << 30;
const S2_OUT_OF_GAME: u64 = 1 << 33;
const S2_UNTARGETABLE: u64 = 1 << 37;
const S2_TETHERED: u64 = 1 << 45;
const S2_FEARED: u64 = 1 << 47;
const S2_TAUNTED: u64 = 1 << 48;
const S2_DEBUFF_IMMUNE: u64 = 1 << 56;
const S2_EF_NODRAW: u32 = 1 << 5;

const TEAM_RADIANT: i32 = 2;
const TEAM_DIRE: i32 = 3;

fn varint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while value >= 0x80 {
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
    out
}

fn pb_varint(number: u32, value: u64) -> Vec<u8> {
    let mut out = varint(u64::from(number) << 3);
    out.extend(varint(value));
    out
}

fn pb_i32(number: u32, value: i32) -> Vec<u8> {
    pb_varint(number, i64::from(value) as u64)
}

fn pb_bytes(number: u32, bytes: &[u8]) -> Vec<u8> {
    let mut out = varint((u64::from(number) << 3) | 2);
    out.extend(varint(bytes.len() as u64));
    out.extend_from_slice(bytes);
    out
}

fn pb_text(number: u32, value: &str) -> Vec<u8> {
    pb_bytes(number, value.as_bytes())
}

fn pb_f32(number: u32, value: f32) -> Vec<u8> {
    let mut out = varint((u64::from(number) << 3) | 5);
    out.extend_from_slice(&value.to_bits().to_le_bytes());
    out
}

fn pb_msg(fields: &[Vec<u8>]) -> Vec<u8> {
    fields.concat()
}

fn dem_frame(command: u32, tick: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = varint(u64::from(command));
    out.extend(varint(u64::from(tick)));
    out.extend(varint(payload.len() as u64));
    out.extend_from_slice(payload);
    out
}

#[derive(Default)]
struct BitWriter {
    bytes: Vec<u8>,
    bits: usize,
}

impl BitWriter {
    fn bits(&mut self, value: u32, count: u32) -> &mut Self {
        for bit in 0..count {
            if self.bits.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if bit < 32 && (value >> bit) & 1 == 1 {
                *self.bytes.last_mut().expect("pushed byte") |= 1 << (self.bits % 8);
            }
            self.bits += 1;
        }
        self
    }

    fn ubitvar(&mut self, value: u32) -> &mut Self {
        if value < 16 {
            self.bits(value, 6)
        } else if value < 1 << 8 {
            self.bits((value & 15) | 0x10, 6).bits(value >> 4, 4)
        } else if value < 1 << 12 {
            self.bits((value & 15) | 0x20, 6).bits(value >> 4, 8)
        } else {
            self.bits((value & 15) | 0x30, 6).bits(value >> 4, 28)
        }
    }

    fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        for &byte in bytes {
            self.bits(u32::from(byte), 8);
        }
        self
    }

    fn varint64(&mut self, value: u64) -> &mut Self {
        self.bytes(&varint(value))
    }

    fn varint32(&mut self, value: u32) -> &mut Self {
        self.varint64(u64::from(value))
    }

    fn signed_varint32(&mut self, value: i32) -> &mut Self {
        self.varint32(((value << 1) ^ (value >> 31)) as u32)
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

    fn write_paths(&mut self, paths: &[&[u16]]) -> &mut Self {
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

    fn net_message(&mut self, kind: u32, payload: &[u8]) -> &mut Self {
        self.ubitvar(kind)
            .varint32(payload.len() as u32)
            .bytes(payload)
    }

    fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

#[derive(Clone, Copy)]
enum Val {
    I32(i32),
    U32(u32),
    U64(u64),
    F32(f32),
    Bool(bool),
}

type FieldWrite = (&'static [u16], Val);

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
}

fn encode_packet_entities(entries: &[(u32, EntityOp<'_>)], delta: bool) -> Vec<u8> {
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
        }
    }
    let data = writer.finish();
    let mut fields = vec![
        pb_i32(2, entries.len() as i32),
        pb_varint(3, u64::from(delta)),
        pb_varint(4, 0),
        pb_i32(5, 0),
    ];
    if delta {
        fields.push(pb_i32(6, 3000));
    }
    fields.push(pb_bytes(7, &data));
    pb_msg(&fields)
}

fn encode_st_entries(entries: &[(&str, Option<&[u8]>)]) -> Vec<u8> {
    let mut writer = BitWriter::default();
    for &(key, value) in entries {
        writer
            .bits(1, 1) // next index
            .bits(1, 1) // has key
            .bits(0, 1) // fresh key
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

fn create_string_table(name: &str, entries: &[(&str, Option<&[u8]>)]) -> Vec<u8> {
    let data = encode_st_entries(entries);
    pb_msg(&[
        pb_text(1, name),
        pb_varint(2, entries.len() as u64),
        pb_bytes(7, &data),
    ])
}

fn update_string_table(table_id: u64, entries: &[(&str, Option<&[u8]>)]) -> Vec<u8> {
    let data = encode_st_entries(entries);
    pb_msg(&[
        pb_varint(1, table_id),
        pb_varint(2, entries.len() as u64),
        pb_bytes(3, &data),
    ])
}

fn packet_payload(messages: &[(u32, &[u8])]) -> Vec<u8> {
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

fn build_schema() -> (Vec<u8>, Vec<u8>) {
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
        "CDOTAGamerules",
        &[
            ("int32", "m_nGameState", None),
            ("bool", "m_bGamePaused", None),
            ("int32", "m_nTotalPausedTicks", None),
            ("GameTime_t", "m_flGameStartTime", None),
            ("GameTime_t", "m_flPreGameStartTime", None),
            ("int32", "m_nGameWinner", None),
            ("uint64", "m_unMatchID64", None),
        ],
    );
    sb.serializer(
        "PlayerData",
        &[
            ("int32", "m_iPlayerTeam", None),
            ("int32", "m_iConnectionState", None),
        ],
    );
    sb.serializer(
        "PlayerTeamData",
        &[
            ("int32", "m_nSelectedHeroID", None),
            ("CHandle< CBaseEntity >", "m_hSelectedHero", None),
            ("int32", "m_iTeamSlot", None),
            ("int32", "m_iLevel", None),
            ("int32", "m_iRespawnSeconds", None),
        ],
    );

    sb.serializer(
        "CDOTAGamerulesProxy",
        &[("CDOTAGamerules*", "m_pGameRules", Some("CDOTAGamerules"))],
    );
    sb.serializer(
        "CDOTA_PlayerResource",
        &[
            ("PlayerData[2]", "m_vecPlayerData", Some("PlayerData")),
            (
                "PlayerTeamData[2]",
                "m_vecPlayerTeamData",
                Some("PlayerTeamData"),
            ),
        ],
    );
    sb.serializer(
        "CDOTA_DataRadiant",
        &[("uint64[16]", "m_bNPCVisibleState", None)],
    );
    sb.serializer(
        "CDOTA_DataDire",
        &[("uint64[16]", "m_bNPCVisibleState", None)],
    );
    sb.serializer(
        "CDOTAPlayerController",
        &[
            ("int32", "m_iTeamNum", None),
            ("PlayerID_t", "m_nPlayerID", None),
        ],
    );
    sb.serializer(
        "CDOTA_BaseNPC",
        &[
            ("CBodyComponent*", "CBodyComponent", Some("CBodyComponent")),
            ("int32", "m_iTeamNum", None),
        ],
    );
    sb.serializer(
        "CDOTA_BaseNPC_Creep_Neutral",
        &[
            ("CBodyComponent*", "CBodyComponent", Some("CBodyComponent")),
            ("CEntityIdentity*", "m_pEntity", Some("CEntityIdentity")),
            ("int32", "m_iTeamNum", None),
            ("int32", "m_lifeState", None),
            ("int32", "m_iHealth", None),
            ("int32", "m_iMaxHealth", None),
            ("int32", "m_iCurrentLevel", None),
            ("PlayerID_t", "m_nPlayerOwnerID", None),
            ("CHandle< CDOTABaseAbility >[4]", "m_vecAbilities", None),
        ],
    );
    sb.serializer(
        "CDOTABaseAbility",
        &[
            ("CEntityIdentity*", "m_pEntity", Some("CEntityIdentity")),
            ("int32", "m_iLevel", None),
            ("float32", "m_fCooldown", None),
            ("int32", "m_iManaCost", None),
            ("bool", "m_bHidden", None),
        ],
    );
    sb.serializer(
        "CDOTA_NPC_Observer_Ward_TrueSight",
        &[
            ("CBodyComponent*", "CBodyComponent", Some("CBodyComponent")),
            ("int32", "m_iTeamNum", None),
            ("int32", "m_lifeState", None),
            ("int32", "m_iHealth", None),
            ("int32", "m_iMaxHealth", None),
        ],
    );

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
        ("bool", "m_bIsPhantom", None),
        ("bool", "m_bReincarnating", None),
        ("GameTime_t", "m_flRespawnTime", None),
        ("PlayerID_t", "m_nPlayerOwnerID", None),
        ("CHandle< CDOTABaseAbility >[8]", "m_vecAbilities", None),
    ];

    let classes: &[(u32, &'static str)] = &[
        (CLS_GAMERULES, "CDOTAGamerulesProxy"),
        (CLS_PLAYER_RESOURCE, "CDOTA_PlayerResource"),
        (CLS_DATA_RADIANT, "CDOTA_DataRadiant"),
        (CLS_DATA_DIRE, "CDOTA_DataDire"),
        (CLS_PLAYER_CONTROLLER, "CDOTAPlayerController"),
        (CLS_THINKER, "CDOTA_BaseNPC"),
        (CLS_NEUTRAL_CREEP, "CDOTA_BaseNPC_Creep_Neutral"),
        (CLS_ABILITY, "CDOTABaseAbility"),
        (CLS_WARD_SENTRY, "CDOTA_NPC_Observer_Ward_TrueSight"),
        (CLS_HERO_DOOM, "CDOTA_Unit_Hero_DoomBringer"),
        (CLS_HERO_WINDRUNNER, "CDOTA_Unit_Hero_Windrunner"),
        (CLS_HERO_PA, "CDOTA_Unit_Hero_PhantomAssassin"),
        (CLS_HERO_MONKEY_KING, "CDOTA_Unit_Hero_MonkeyKing"),
        (CLS_HERO_VENGE, "CDOTA_Unit_Hero_VengefulSpirit"),
        (CLS_HERO_ABADDON, "CDOTA_Unit_Hero_Abaddon"),
        (CLS_HERO_DARK_SEER, "CDOTA_Unit_Hero_DarkSeer"),
        (CLS_HERO_KEZ, "CDOTA_Unit_Hero_Kez"),
        (CLS_HERO_FACELESS_VOID, "CDOTA_Unit_Hero_FacelessVoid"),
        (CLS_HERO_LESHRAC, "CDOTA_Unit_Hero_Leshrac"),
        (CLS_HERO_KUNKKA, "CDOTA_Unit_Hero_Kunkka"),
        (CLS_HERO_WRAITH_KING, "CDOTA_Unit_Hero_SkeletonKing"),
        (CLS_HERO_CHEN, "CDOTA_Unit_Hero_Chen"),
        (CLS_HERO_MUERTA, "CDOTA_Unit_Hero_Muerta"),
        (CLS_HERO_RUBICK, "CDOTA_Unit_Hero_Rubick"),
        (CLS_HERO_TREANT, "CDOTA_Unit_Hero_Treant"),
        (CLS_HERO_TROLL, "CDOTA_Unit_Hero_TrollWarlord"),
        (CLS_HERO_AXE, "CDOTA_Unit_Hero_Axe"),
        (CLS_HERO_TINY, "CDOTA_Unit_Hero_Tiny"),
        (CLS_HERO_SHADOW_SHAMAN, "CDOTA_Unit_Hero_ShadowShaman"),
    ];

    for &(cid, cname) in classes {
        if cid >= CLS_HERO_DOOM {
            sb.serializer(cname, hero_fields);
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

#[derive(Clone, Copy)]
struct ModSpec {
    parent_handle: u32,
    index: i32,
    serial_num: i32,
    modifier_class: i32,
    ability_level: i32,
    creation_time: f32,
    duration: f32,
    caster_handle: Option<u32>,
    ability_handle: Option<u32>,
    aura: bool,
    active: Option<bool>,
}

impl ModSpec {
    fn encode(&self) -> Vec<u8> {
        let mut fields = vec![
            pb_varint(1, 1), // DOTA_MODIFIER_ENTRY_TYPE_ACTIVE
            pb_varint(2, u64::from(self.parent_handle)),
            pb_i32(3, self.index),
            pb_i32(4, self.serial_num),
            pb_i32(5, self.modifier_class),
            pb_i32(6, self.ability_level),
            pb_f32(8, self.creation_time),
            pb_f32(9, self.duration),
        ];
        if let Some(caster) = self.caster_handle {
            fields.push(pb_varint(10, u64::from(caster)));
        }
        if let Some(ability) = self.ability_handle {
            fields.push(pb_varint(11, u64::from(ability)));
        }
        if self.aura {
            fields.push(pb_varint(23, 1));
        }
        if let Some(active) = self.active {
            fields.push(pb_varint(30, u64::from(active)));
        }
        pb_msg(&fields)
    }
}

struct HeroConfig {
    entity_idx: u32,
    class_id: u32,
    team: i32,
    player_id: u32,
    life_state: i32,
    hp: i32,
    max_hp: i32,
    mana: f32,
    max_mana: f32,
    dmg_min: i32,
    dmg_max: i32,
    level: i32,
    ability_points: i32,
    effects_bits: u32,
    state64: u64,
    is_phantom: bool,
    reincarnating: bool,
    respawn_time: f32,
    abilities: Vec<u32>,
}

impl HeroConfig {
    fn alive(entity_idx: u32, class_id: u32, team: i32, player_id: u32) -> Self {
        Self {
            entity_idx,
            class_id,
            team,
            player_id,
            life_state: 0,
            hp: 600,
            max_hp: 600,
            mana: 300.0,
            max_mana: 300.0,
            dmg_min: 50,
            dmg_max: 56,
            level: 10,
            ability_points: 0,
            effects_bits: 0,
            state64: 0,
            is_phantom: false,
            reincarnating: false,
            respawn_time: 0.0,
            abilities: Vec::new(),
        }
    }

    fn fields(&self) -> Vec<(&'static [u16], Val)> {
        let mut out = vec![
            (&[0u16][..], Val::Bool(true)),
            (&[0, 0], Val::U32(128)),
            (&[0, 1], Val::U32(128)),
            (&[0, 2], Val::F32(0.0)),
            (&[0, 3], Val::F32(0.0)),
            (&[1], Val::Bool(false)),
            (&[2], Val::I32(self.team)),
            (&[3], Val::U32(self.effects_bits)),
            (&[4], Val::U64(self.state64)),
            (&[5], Val::I32(self.life_state)),
            (&[6], Val::I32(self.hp)),
            (&[7], Val::I32(self.max_hp)),
            (&[8], Val::F32(self.mana)),
            (&[9], Val::F32(self.max_mana)),
            (&[10], Val::I32(300)),
            (&[11], Val::I32(self.dmg_min)),
            (&[12], Val::I32(self.dmg_max)),
            (&[13], Val::I32(0)),
            (&[14], Val::I32(self.level)),
            (&[15], Val::F32(25.0)),
            (&[16], Val::F32(25.0)),
            (&[17], Val::F32(25.0)),
            (&[18], Val::I32(1)),
            (&[19], Val::I32(self.ability_points)),
            (&[20], Val::Bool(self.is_phantom)),
            (&[21], Val::Bool(self.reincarnating)),
            (&[22], Val::F32(self.respawn_time)),
            (&[23], Val::U32(self.player_id << 1)),
        ];
        const AB_PATHS: [&[u16]; 8] = [
            &[24, 0],
            &[24, 1],
            &[24, 2],
            &[24, 3],
            &[24, 4],
            &[24, 5],
            &[24, 6],
            &[24, 7],
        ];
        for (slot, &ab_handle) in self.abilities.iter().take(8).enumerate() {
            out.push((AB_PATHS[slot], Val::U32(ab_handle)));
        }
        out
    }
}

struct ConvertedReplay {
    match_info: MatchInfo,
    snapshots: Vec<WorldView>,
    orders: Vec<(u32, Vec<SlotOrder>)>,
    events: Vec<(u32, Vec<EventKind>)>,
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

fn convert_and_decode(dem_bytes: Vec<u8>) -> ConvertedReplay {
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "dotaoss-audit-redteam-{}-{seq}.drp",
        std::process::id()
    ));
    let guard = TempDrp(path.clone());

    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let stats = convert_reader(Cursor::new(dem_bytes), &guard.0, &opts)
        .expect("synthetic demo must convert cleanly");
    assert!(
        stats.snapshots_emitted >= 1,
        "synthetic demo must emit at least one snapshot"
    );

    let mut unpacked = UnpackedReplay::new(File::open(&guard.0).expect("open drp"));
    let mut reader = FrameReader::new();
    let mut buf = vec![0u8; 64 * 1024];

    let mut match_info = None;
    let mut snapshots = Vec::new();
    let mut orders = Vec::new();
    let mut events = Vec::new();

    let mut join = dotaoss_replay::keyframes::JoinSkip::default();
    loop {
        if let Some(rec) = reader
            .next_message::<ReplayRecord>()
            .expect("decode ReplayRecord")
        {
            if !join.admits(&rec) {
                continue;
            }
            match rec {
                ReplayRecord::Msg(ServerMsg::MatchStart { info }) => {
                    match_info = Some(info);
                }
                ReplayRecord::Msg(ServerMsg::Spectate(record)) => {
                    snapshots.push(record.view);
                    events.push((record.tick.index(), record.events));
                }
                ReplayRecord::Orders { tick, orders: ords } => {
                    orders.push((tick.index(), ords));
                }
                _ => {}
            }
            continue;
        }
        let limit = buf.len().min(reader.remaining_room());
        let n = unpacked.read(&mut buf[..limit]).expect("decompress replay");
        if n == 0 {
            break;
        }
        reader.push(&buf[..n]).expect("push");
    }

    ConvertedReplay {
        match_info: *match_info.expect("MatchStart must be emitted"),
        snapshots,
        orders,
        events,
    }
}

struct SyntheticMatch {
    entity_names: Vec<&'static str>,
    modifier_names: Vec<&'static str>,
    combat_log_names: Vec<&'static str>,
    initial_modifiers: Vec<ModSpec>,
    rad_pr_level: i32,
    dire_pr_level: i32,
    rad_pr_respawn: i32,
    dire_pr_respawn: i32,
    rad_vis_mask: u64,
    dire_vis_mask: u64,
    rad_hero: HeroConfig,
    dire_hero: HeroConfig,
    extra_heroes: Vec<HeroConfig>,
    abilities: Vec<(u32, i32, i32, i32, bool)>, // (ent_idx, name_idx, level, mana_cost, hidden)
    thinkers: Vec<(u32, i32)>,                  // (ent_idx, team)
    sentry_wards: Vec<(u32, i32, i32, i32)>,    // (ent_idx, team, life_state, hp)
    neutral_creeps: Vec<(u32, i32, i32, u32, Vec<u32>)>, // (ent_idx, name_idx, team, player_id, ab_handles)
    tick2_entity_updates: Vec<(u32, Vec<FieldWrite>)>,
    tick2_unit_orders: Vec<Vec<u8>>,
    tick2_combat_logs: Vec<Vec<u8>>,
    tick2_new_modifiers: Vec<ModSpec>,
}

impl SyntheticMatch {
    fn new(rad_class: u32, dire_class: u32) -> Self {
        Self {
            entity_names: Vec::new(),
            modifier_names: Vec::new(),
            combat_log_names: Vec::new(),
            initial_modifiers: Vec::new(),
            rad_pr_level: 10,
            dire_pr_level: 10,
            rad_pr_respawn: 0,
            dire_pr_respawn: 0,
            rad_vis_mask: u64::MAX,
            dire_vis_mask: u64::MAX,
            rad_hero: HeroConfig::alive(10, rad_class, TEAM_RADIANT, 0),
            dire_hero: HeroConfig::alive(11, dire_class, TEAM_DIRE, 1),
            extra_heroes: Vec::new(),
            abilities: Vec::new(),
            thinkers: Vec::new(),
            sentry_wards: Vec::new(),
            neutral_creeps: Vec::new(),
            tick2_entity_updates: Vec::new(),
            tick2_unit_orders: Vec::new(),
            tick2_combat_logs: Vec::new(),
            tick2_new_modifiers: Vec::new(),
        }
    }

    fn add_entity_name(&mut self, name: &'static str) -> i32 {
        let idx = self.entity_names.len() as i32;
        self.entity_names.push(name);
        idx
    }

    fn add_modifier_name(&mut self, name: &'static str) -> i32 {
        let idx = self.modifier_names.len() as i32;
        self.modifier_names.push(name);
        idx
    }

    fn add_combat_log_name(&mut self, name: &'static str) -> u32 {
        let idx = self.combat_log_names.len() as u32;
        self.combat_log_names.push(name);
        idx
    }

    fn build(self) -> Vec<u8> {
        let (send_tables, class_info) = build_schema();

        let server_info = pb_msg(&[pb_i32(11, MAX_CLASSES)]);
        let st_baseline = create_string_table("instancebaseline", &[]);
        let ent_name_pairs: Vec<(&str, Option<&[u8]>)> =
            self.entity_names.iter().map(|&n| (n, None)).collect();
        let st_entity_names = create_string_table("EntityNames", &ent_name_pairs);
        let mod_name_pairs: Vec<(&str, Option<&[u8]>)> =
            self.modifier_names.iter().map(|&n| (n, None)).collect();
        let st_modifier_names = create_string_table("ModifierNames", &mod_name_pairs);
        let cl_name_pairs: Vec<(&str, Option<&[u8]>)> =
            self.combat_log_names.iter().map(|&n| (n, None)).collect();
        let st_combat_log_names = create_string_table("CombatLogNames", &cl_name_pairs);

        let encoded_mods: Vec<(String, Vec<u8>)> = self
            .initial_modifiers
            .iter()
            .enumerate()
            .map(|(i, m)| (i.to_string(), m.encode()))
            .collect();
        let mod_entries: Vec<(&str, Option<&[u8]>)> = encoded_mods
            .iter()
            .map(|(k, v)| (k.as_str(), Some(v.as_slice())))
            .collect();
        // Table IDs: 0=instancebaseline, 1=EntityNames, 2=ModifierNames, 3=CombatLogNames, 4=ActiveModifiers
        let st_active_mods = create_string_table("ActiveModifiers", &mod_entries);

        let signon_pkt = packet_payload(&[
            (SVC_SERVER_INFO, &server_info),
            (SVC_CREATE_STRING_TABLE, &st_baseline),
            (SVC_CREATE_STRING_TABLE, &st_entity_names),
            (SVC_CREATE_STRING_TABLE, &st_modifier_names),
            (SVC_CREATE_STRING_TABLE, &st_combat_log_names),
            (SVC_CREATE_STRING_TABLE, &st_active_mods),
        ]);

        // Tick 1 (server_tick = 3000 -> now_secs = 100.0, horn = 90.0 -> dotaoss_tick = 3000).
        let tick1_msg = pb_varint(1, 3000);
        let rad_h = Handle::new(self.rad_hero.entity_idx, 1).raw();
        let dire_h = Handle::new(self.dire_hero.entity_idx, 1).raw();

        let gr_vals: Vec<(&[u16], Val)> = vec![
            (&[0], Val::Bool(true)),
            (&[0, 0], Val::I32(5)), // DOTA_GAMERULES_STATE_GAME_IN_PROGRESS
            (&[0, 1], Val::Bool(false)), // not paused
            (&[0, 2], Val::I32(0)), // total paused ticks
            (&[0, 3], Val::F32(90.0)), // game start time (horn)
            (&[0, 4], Val::F32(0.0)), // pregame start time
            (&[0, 5], Val::I32(0)), // winner
            (&[0, 6], Val::U64(1)), // synthetic match ID
        ];
        let pr_vals: Vec<(&[u16], Val)> = vec![
            (&[0, 0, 0], Val::I32(TEAM_RADIANT)),
            (&[0, 0, 1], Val::I32(2)),
            (&[0, 1, 0], Val::I32(TEAM_DIRE)),
            (&[0, 1, 1], Val::I32(2)),
            (&[1, 0, 0], Val::I32(0)),
            (&[1, 0, 1], Val::U32(rad_h)),
            (&[1, 0, 2], Val::I32(0)),
            (&[1, 0, 3], Val::I32(self.rad_pr_level)),
            (&[1, 0, 4], Val::I32(self.rad_pr_respawn)),
            (&[1, 1, 0], Val::I32(0)),
            (&[1, 1, 1], Val::U32(dire_h)),
            (&[1, 1, 2], Val::I32(0)),
            (&[1, 1, 3], Val::I32(self.dire_pr_level)),
            (&[1, 1, 4], Val::I32(self.dire_pr_respawn)),
        ];
        let rad_data_vals: Vec<(&[u16], Val)> = vec![(&[0, 0], Val::U64(self.rad_vis_mask))];
        let dire_data_vals: Vec<(&[u16], Val)> = vec![(&[0, 0], Val::U64(self.dire_vis_mask))];
        let ctrl0_vals: Vec<(&[u16], Val)> =
            vec![(&[0], Val::I32(TEAM_RADIANT)), (&[1], Val::U32(0))];
        let ctrl1_vals: Vec<(&[u16], Val)> = vec![(&[0], Val::I32(TEAM_DIRE)), (&[1], Val::U32(2))];

        let rad_hero_vals = self.rad_hero.fields();
        let dire_hero_vals = self.dire_hero.fields();
        let extra_hero_vals: Vec<(u32, u32, Vec<FieldWrite>)> = self
            .extra_heroes
            .iter()
            .map(|h| (h.entity_idx, h.class_id, h.fields()))
            .collect();
        let ability_vals: Vec<(u32, Vec<FieldWrite>)> = self
            .abilities
            .iter()
            .map(|&(idx, name_idx, level, mana_cost, hidden)| {
                (
                    idx,
                    vec![
                        (&[0u16][..], Val::Bool(true)),
                        (&[0, 0], Val::I32(name_idx)),
                        (&[1], Val::I32(level)),
                        (&[2], Val::F32(0.0)),
                        (&[3], Val::I32(mana_cost)),
                        (&[4], Val::Bool(hidden)),
                    ],
                )
            })
            .collect();
        let thinker_vals: Vec<(u32, Vec<FieldWrite>)> = self
            .thinkers
            .iter()
            .map(|&(idx, team)| {
                (
                    idx,
                    vec![
                        (&[0u16][..], Val::Bool(true)),
                        (&[0, 0], Val::U32(128)),
                        (&[0, 1], Val::U32(128)),
                        (&[0, 2], Val::F32(0.0)),
                        (&[0, 3], Val::F32(0.0)),
                        (&[1], Val::I32(team)),
                    ],
                )
            })
            .collect();
        let sentry_vals: Vec<(u32, Vec<FieldWrite>)> = self
            .sentry_wards
            .iter()
            .map(|&(idx, team, life_state, hp)| {
                (
                    idx,
                    vec![
                        (&[0u16][..], Val::Bool(true)),
                        (&[0, 0], Val::U32(128)),
                        (&[0, 1], Val::U32(128)),
                        (&[0, 2], Val::F32(0.0)),
                        (&[0, 3], Val::F32(0.0)),
                        (&[1], Val::I32(team)),
                        (&[2], Val::I32(life_state)),
                        (&[3], Val::I32(hp)),
                        (&[4], Val::I32(8)),
                    ],
                )
            })
            .collect();
        const CREEP_AB_PATHS: [&[u16]; 4] = [&[8, 0], &[8, 1], &[8, 2], &[8, 3]];
        let creep_vals: Vec<(u32, Vec<FieldWrite>)> = self
            .neutral_creeps
            .iter()
            .map(|(idx, name_idx, team, pid, ab_handles)| {
                let mut vals: Vec<(&[u16], Val)> = vec![
                    (&[0u16][..], Val::Bool(true)),
                    (&[0, 0], Val::U32(128)),
                    (&[0, 1], Val::U32(128)),
                    (&[0, 2], Val::F32(0.0)),
                    (&[0, 3], Val::F32(0.0)),
                    (&[1], Val::Bool(true)),
                    (&[1, 0], Val::I32(*name_idx)),
                    (&[2], Val::I32(*team)),
                    (&[3], Val::I32(0)),
                    (&[4], Val::I32(400)),
                    (&[5], Val::I32(400)),
                    (&[6], Val::I32(3)),
                    (&[7], Val::U32(pid << 1)),
                ];
                for (slot, &abh) in ab_handles.iter().take(4).enumerate() {
                    vals.push((CREEP_AB_PATHS[slot], Val::U32(abh)));
                }
                (*idx, vals)
            })
            .collect();

        // Collect all initial entity creations sorted strictly by entity index!
        let mut creations: Vec<(u32, EntityOp<'_>)> = vec![
            (
                1,
                EntityOp::Create {
                    class: CLS_GAMERULES,
                    serial: 1,
                    values: &gr_vals,
                },
            ),
            (
                2,
                EntityOp::Create {
                    class: CLS_PLAYER_RESOURCE,
                    serial: 1,
                    values: &pr_vals,
                },
            ),
            (
                3,
                EntityOp::Create {
                    class: CLS_DATA_RADIANT,
                    serial: 1,
                    values: &rad_data_vals,
                },
            ),
            (
                4,
                EntityOp::Create {
                    class: CLS_DATA_DIRE,
                    serial: 1,
                    values: &dire_data_vals,
                },
            ),
            (
                5,
                EntityOp::Create {
                    class: CLS_PLAYER_CONTROLLER,
                    serial: 1,
                    values: &ctrl0_vals,
                },
            ),
            (
                6,
                EntityOp::Create {
                    class: CLS_PLAYER_CONTROLLER,
                    serial: 1,
                    values: &ctrl1_vals,
                },
            ),
            (
                self.rad_hero.entity_idx,
                EntityOp::Create {
                    class: self.rad_hero.class_id,
                    serial: 1,
                    values: &rad_hero_vals,
                },
            ),
            (
                self.dire_hero.entity_idx,
                EntityOp::Create {
                    class: self.dire_hero.class_id,
                    serial: 1,
                    values: &dire_hero_vals,
                },
            ),
        ];
        for (idx, cid, vals) in &extra_hero_vals {
            creations.push((
                *idx,
                EntityOp::Create {
                    class: *cid,
                    serial: 1,
                    values: vals,
                },
            ));
        }
        for (idx, vals) in &ability_vals {
            creations.push((
                *idx,
                EntityOp::Create {
                    class: CLS_ABILITY,
                    serial: 1,
                    values: vals,
                },
            ));
        }
        for (idx, vals) in &thinker_vals {
            creations.push((
                *idx,
                EntityOp::Create {
                    class: CLS_THINKER,
                    serial: 1,
                    values: vals,
                },
            ));
        }
        for (idx, vals) in &sentry_vals {
            creations.push((
                *idx,
                EntityOp::Create {
                    class: CLS_WARD_SENTRY,
                    serial: 1,
                    values: vals,
                },
            ));
        }
        for (idx, vals) in &creep_vals {
            creations.push((
                *idx,
                EntityOp::Create {
                    class: CLS_NEUTRAL_CREEP,
                    serial: 1,
                    values: vals,
                },
            ));
        }
        creations.sort_by_key(|&(idx, _)| idx);

        let pkt_ents1 = encode_packet_entities(&creations, false);
        let pkt1 = packet_payload(&[(NET_TICK, &tick1_msg), (SVC_PACKET_ENTITIES, &pkt_ents1)]);

        // Tick 2 (server_tick = 3002 -> now_secs = 100.066..., dotaoss_tick = 3002).
        let tick2_msg = pb_varint(1, 3002);
        let mut tick2_msgs: Vec<(u32, Vec<u8>)> = vec![(NET_TICK, tick2_msg)];
        if !self.tick2_entity_updates.is_empty() {
            let mut updates: Vec<(u32, EntityOp<'_>)> = self
                .tick2_entity_updates
                .iter()
                .map(|(idx, vals)| (*idx, EntityOp::Update { values: vals }))
                .collect();
            updates.sort_by_key(|&(idx, _)| idx);
            tick2_msgs.push((SVC_PACKET_ENTITIES, encode_packet_entities(&updates, true)));
        }
        if !self.tick2_new_modifiers.is_empty() {
            let base = self.initial_modifiers.len();
            let encoded: Vec<(String, Vec<u8>)> = self
                .tick2_new_modifiers
                .iter()
                .enumerate()
                .map(|(i, m)| ((base + i).to_string(), m.encode()))
                .collect();
            let pairs: Vec<(&str, Option<&[u8]>)> = encoded
                .iter()
                .map(|(k, v)| (k.as_str(), Some(v.as_slice())))
                .collect();
            tick2_msgs.push((SVC_UPDATE_STRING_TABLE, update_string_table(4, &pairs)));
        }
        for ord in self.tick2_unit_orders {
            tick2_msgs.push((DOTA_UM_SPECTATOR_UNIT_ORDERS, ord));
        }
        for cl in self.tick2_combat_logs {
            tick2_msgs.push((DOTA_UM_COMBAT_LOG_DATA_HLTV, cl));
        }
        let refs: Vec<(u32, &[u8])> = tick2_msgs.iter().map(|(k, v)| (*k, v.as_slice())).collect();
        let pkt2 = packet_payload(&refs);

        let tick3_msg = pb_varint(1, 3004);
        let pkt3 = packet_payload(&[(NET_TICK, &tick3_msg)]);

        // The header a recording opens with, naming the supported build.
        let header = pb_msg(&[
            pb_bytes(1, b"PBDEMS2\0"),
            pb_varint(13, dotaoss_dem_convert::SUPPORTED_BUILD_NUM as u64),
        ]);
        let frames = vec![
            dem_frame(DEM_FILE_HEADER, NO_TICK, &header),
            dem_frame(DEM_SIGNON_PACKET, NO_TICK, &signon_pkt),
            dem_frame(DEM_SEND_TABLES, NO_TICK, &send_tables),
            dem_frame(DEM_CLASS_INFO, NO_TICK, &class_info),
            dem_frame(DEM_SYNC_TICK, 0, &[]),
            dem_frame(DEM_PACKET, 1, &pkt1),
            dem_frame(DEM_PACKET, 3, &pkt2),
            dem_frame(DEM_PACKET, 5, &pkt3),
            dem_frame(DEM_STOP, 7, &[]),
        ];

        let mut out = b"PBDEMS2\0".to_vec();
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for f in frames {
            out.extend_from_slice(&f);
        }
        out
    }
}

// =============================================================================
// Confirmed RED reproduction tests (expected to FAIL on current code)
// =============================================================================

/// BUG-01 [P0]: `is_reveal_modifier` falsely includes `modifier_doom_bringer_doom` and
/// `modifier_legion_commander_duel`, causing `seen_by.enemy = true` for invisible enemies
/// even when the enemy team has ZERO True Sight.
#[test]
fn red_doom_and_duel_must_not_reveal_invisible_enemies_without_true_sight() {
    let mut leaked = Vec::new();
    for reveal_mod in [
        "modifier_doom_bringer_doom",
        "modifier_legion_commander_duel",
    ] {
        let mut m = SyntheticMatch::new(CLS_HERO_DOOM, CLS_HERO_WINDRUNNER);
        m.dire_hero.state64 = S2_INVISIBLE;
        let mod_idx = m.add_modifier_name(reveal_mod);
        let invis_idx = m.add_modifier_name("modifier_bounty_hunter_wind_walk");
        let rad_h = Handle::new(10, 1).raw();
        let dire_h = Handle::new(11, 1).raw();
        m.initial_modifiers.push(ModSpec {
            parent_handle: dire_h,
            index: 0,
            serial_num: 1,
            modifier_class: mod_idx,
            ability_level: 1,
            creation_time: 99.0,
            duration: 16.0,
            caster_handle: Some(rad_h),
            ability_handle: None,
            aura: false,
            active: None,
        });
        m.initial_modifiers.push(ModSpec {
            parent_handle: dire_h,
            index: 1,
            serial_num: 2,
            modifier_class: invis_idx,
            ability_level: 4,
            creation_time: 99.0,
            duration: 20.0,
            caster_handle: Some(dire_h),
            ability_handle: None,
            aura: false,
            active: None,
        });

        let replay = convert_and_decode(m.build());
        let view = &replay.snapshots[0];
        let wr = view
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::WINDRUNNER))
            .expect("Windrunner must exist in fogless snapshot");
        assert!(
            wr.statuses.bits & StatusFlags::INVISIBLE != 0,
            "fixture must mark target invisible"
        );
        let seen_by_rad = wr.seen_by.expect("seen_by present").radiant;
        let mut rad_proj = SideProjector::for_replay(Team::Radiant);
        let projected =
            match rad_proj.project_record(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
                dotaoss_proto::FullRecord::new(view.tick, view.clone(), Vec::new()),
            )))) {
                Some(ServerMsg::Tick(record)) => record.view,
                other => panic!("expected Tick, got {other:?}"),
            };
        let proj_sees = projected
            .units
            .iter()
            .any(|u| u.hero == Some(HeroId::WINDRUNNER));
        if seen_by_rad || proj_sees {
            leaked.push((reveal_mod, seen_by_rad, proj_sees));
        }
    }
    assert!(
        leaked.is_empty(),
        "Doom/Duel do NOT grant True Sight, so invisible enemies must NOT leak to Radiant: {leaked:?}"
    );
}

/// BUG-02 [P1]: `unit_state::ATTACK_IMMUNE` is unconditionally mapped to `StatusFlags::ETHEREAL`
/// and `StatusFlags::DISARMED`, corrupting Phantom Assassin Blur, Shadow Realm, Guardian Angel,
/// Cold Embrace, Fountain Spawn Invulnerability, Watchers, and Outposts.
#[test]
fn red_attack_immune_without_ethereal_modifier_must_not_set_ethereal_or_disarmed() {
    let mut m = SyntheticMatch::new(CLS_HERO_PA, CLS_HERO_ABADDON);
    m.rad_hero.state64 = S2_ATTACK_IMMUNE;
    let blur_idx = m.add_modifier_name("modifier_phantom_assassin_blur_active");
    let rad_h = Handle::new(10, 1).raw();
    m.initial_modifiers.push(ModSpec {
        parent_handle: rad_h,
        index: 0,
        serial_num: 1,
        modifier_class: blur_idx,
        ability_level: 1,
        creation_time: 99.0,
        duration: 20.0,
        caster_handle: Some(rad_h),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let pa = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::PHANTOM_ASSASSIN))
        .expect("PA must exist");
    assert_eq!(
        pa.statuses.bits & (StatusFlags::ETHEREAL | StatusFlags::DISARMED),
        0,
        "ATTACK_IMMUNE from PA Blur must NOT set StatusFlags::ETHEREAL or StatusFlags::DISARMED (ethereal={}, disarmed={})",
        pa.statuses.bits & StatusFlags::ETHEREAL != 0,
        pa.statuses.bits & StatusFlags::DISARMED != 0
    );
}

/// BUG-03 [P1]: Pre-allocated dormant Monkey King Wukong's Command soldier entities carrying
/// `EF_NODRAW | OUT_OF_GAME` and `modifier_monkey_king_fur_army_soldier_hidden` are emitted as
/// live `UnitKind::Hero` illusions from Level 1.
#[test]
fn red_dormant_monkey_king_wukong_soldiers_must_not_appear_as_live_units() {
    let mut m = SyntheticMatch::new(CLS_HERO_MONKEY_KING, CLS_HERO_ABADDON);
    let hidden_mod = m.add_modifier_name("modifier_monkey_king_fur_army_soldier_hidden");
    let mut soldier = HeroConfig::alive(15, CLS_HERO_MONKEY_KING, TEAM_RADIANT, 0);
    soldier.effects_bits = S2_EF_NODRAW;
    soldier.state64 = S2_OUT_OF_GAME | S2_INVULNERABLE | S2_UNTARGETABLE | S2_ATTACK_IMMUNE;
    soldier.is_phantom = true;
    m.extra_heroes.push(soldier);
    m.initial_modifiers.push(ModSpec {
        parent_handle: Handle::new(15, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: hidden_mod,
        ability_level: 0,
        creation_time: 1.0,
        duration: -1.0,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let mk_units: Vec<_> = view
        .units
        .iter()
        .filter(|u| u.hero == Some(HeroId::MONKEY_KING))
        .collect();
    assert_eq!(
        mk_units.len(),
        1,
        "dormant pre-spawned Wukong soldier with EF_NODRAW + OUT_OF_GAME + fur_army_soldier_hidden must not appear in WorldView::units, got {} Monkey King units",
        mk_units.len()
    );
}

/// BUG-04 [P1]: Vengeful Spirit Aghanim's Scepter Vengeance Illusion carries
/// `modifier_vengefulspirit_hybrid_special` in Dota 7.42a, which is not mapped to
/// `EffectId::VENGEANCE_HYBRID`, causing `dotaoss_core::admission` to reject every spell
/// cast on the Aghs illusion as `Illegal(NotCastable)`.
#[test]
fn red_vengeful_spirit_aghs_hybrid_illusion_must_emit_vengeance_hybrid_effect() {
    let mut m = SyntheticMatch::new(CLS_HERO_VENGE, CLS_HERO_ABADDON);
    // Primary Vengeful Spirit hero is dead; Aghs Vengeance Illusion (entity 15) is alive with Magic Missile.
    m.rad_hero.life_state = 2;
    m.rad_hero.hp = 0;
    m.rad_hero.respawn_time = 140.0;
    m.rad_pr_respawn = 40;

    let mm_name = m.add_entity_name("vengefulspirit_magic_missile");
    m.abilities.push((20, mm_name, 4, 100, false));

    let mut hybrid = HeroConfig::alive(15, CLS_HERO_VENGE, TEAM_RADIANT, 0);
    hybrid.abilities.push(Handle::new(20, 1).raw());
    m.extra_heroes.push(hybrid);

    let hybrid_mod = m.add_modifier_name("modifier_vengefulspirit_hybrid_special");
    let ill_mod = m.add_modifier_name("modifier_illusion");
    let primary_h = Handle::new(10, 1).raw();
    let hybrid_h = Handle::new(15, 1).raw();
    m.initial_modifiers.push(ModSpec {
        parent_handle: hybrid_h,
        index: 0,
        serial_num: 1,
        modifier_class: hybrid_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: -1.0,
        caster_handle: Some(primary_h),
        ability_handle: None,
        aura: false,
        active: None,
    });
    m.initial_modifiers.push(ModSpec {
        parent_handle: hybrid_h,
        index: 1,
        serial_num: 2,
        modifier_class: ill_mod,
        ability_level: 0,
        creation_time: 99.0,
        duration: 40.0,
        caster_handle: Some(primary_h),
        ability_handle: None,
        aura: false,
        active: Some(false),
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let hybrid_unit = view
        .units
        .iter()
        .find(|u| u.id.index() == 15)
        .expect("Venge Aghs illusion must exist");
    assert!(
        hybrid_unit
            .effects
            .iter()
            .any(|e| e.id == EffectId::VENGEANCE_HYBRID),
        "Venge Aghs hybrid illusion must carry EffectId::VENGEANCE_HYBRID, got {:?}",
        hybrid_unit.effects
    );

    let player = view.player(SlotId::of::<0>()).expect("Radiant player");
    let target = view
        .units
        .iter()
        .find(|u| u.team == Team::Dire)
        .expect("Dire target");
    let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let ctx = Facts::new(
        view,
        player,
        map,
        replay.match_info.rules,
        Catalogue::FULL,
        false,
    );
    let verdict = ctx.admit(
        Some(hybrid_unit.id),
        Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::Unit(target.id),
        },
        dotaoss_proto::QueueMode::Now,
    );
    assert_eq!(
        verdict,
        Verdict::Unknown(UnknownReason::HostilitySight),
        "Venge Aghs hybrid illusion casting enemy-targeted Magic Missile must pass castability (not Illegal(NotCastable))"
    );
}

/// BUG-05 [P1]: `UnitView::barriers` is hardcoded to `Vec::new()` in `convert.rs:5153`, violating
/// `dotaoss_proto::contract` and starving `dotaoss_bot_sdk::tactics::effective_hp` of active shields.
#[test]
fn red_active_barrier_modifier_must_populate_unit_barriers() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WINDRUNNER);
    let shield_mod = m.add_modifier_name("modifier_abaddon_aphotic_shield");
    let rad_h = Handle::new(10, 1).raw();
    m.initial_modifiers.push(ModSpec {
        parent_handle: rad_h,
        index: 0,
        serial_num: 1,
        modifier_class: shield_mod,
        ability_level: 4,
        creation_time: 99.0,
        duration: 15.0,
        caster_handle: Some(rad_h),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let abaddon = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ABADDON))
        .expect("Abaddon must exist");
    assert!(
        abaddon
            .effects
            .iter()
            .any(|e| e.id == EffectId::APHOTIC_SHIELD),
        "fixture must emit APHOTIC_SHIELD effect"
    );
    assert!(
        !abaddon.barriers.is_empty(),
        "active Aphotic Shield must populate UnitView::barriers per dotaoss_proto::contract"
    );
}

/// BUG-06 [P1]: `EffectView::effective_controls` is hardcoded to `0` on every emitted effect in
/// `modifiers.rs:904, 925`, violating `dotaoss_proto::contract`.
#[test]
fn red_control_effects_must_populate_effective_controls() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WINDRUNNER);
    m.dire_hero.state64 = S2_STUNNED;
    let stun_mod = m.add_modifier_name("modifier_stunned");
    m.initial_modifiers.push(ModSpec {
        parent_handle: Handle::new(11, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: stun_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: 2.0,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let wr = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::WINDRUNNER))
        .expect("Windrunner must exist");
    let stun = wr
        .effects
        .iter()
        .find(|e| e.id == EffectId::STUNNED)
        .expect("fixture must emit EffectId::STUNNED");
    assert!(
        stun.effective_controls & StatusFlags::STUNNED != 0,
        "stun effect on non-debuff-immune hero must report StatusFlags::STUNNED in effective_controls, got {}",
        stun.effective_controls
    );
}

/// BUG-07a [P1]: `PlayerView::level` reads lagging `CDOTA_PlayerResource.m_iLevel` while
/// `UnitView::level` and `TalentView::may_learn` read hero entity `m_iCurrentLevel`, emitting
/// self-contradictory snapshots (`player.level < unit.level`).
#[test]
fn red_player_view_level_must_not_lag_hero_entity_level() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WINDRUNNER);
    m.rad_pr_level = 14;
    m.rad_hero.level = 15;

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let unit = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ABADDON))
        .expect("Abaddon must exist");
    let player = view.player(SlotId::of::<0>()).expect("Radiant player");
    assert_eq!(unit.level, 15, "fixture hero entity is level 15");
    assert_eq!(
        player.level, unit.level,
        "PlayerView::level ({}) must not lag hero UnitView::level ({})",
        player.level, unit.level
    );
}

/// BUG-07b [P1]: `synthesize_talent_orders` emits `Order::LearnAttributeBonus` whenever
/// `special_bonus_attributes` increments even when `T_prev` had `may_learn_attribute_bonus == Some(false)`
/// (`ability_points == 0`), producing `Illegal(CannotLearn)` orders.
#[test]
fn red_synthesize_attribute_bonus_must_not_emit_illegal_order_without_skill_point() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WINDRUNNER);
    let attr_name = m.add_entity_name("special_bonus_attributes");
    m.abilities.push((20, attr_name, 0, 0, true));
    m.rad_hero.level = 15;
    m.rad_pr_level = 15;
    m.rad_hero.ability_points = 0;
    m.rad_hero.abilities.push(Handle::new(20, 1).raw());

    // On tick 2, `special_bonus_attributes` increments 0 -> 1 without an available skill point on tick 1.
    m.tick2_entity_updates.push((20, vec![(&[1], Val::I32(1))]));

    let replay = convert_and_decode(m.build());
    assert!(replay.snapshots.len() >= 2, "must emit at least 2 ticks");
    let prev = &replay.snapshots[0];
    let player = prev.player(SlotId::of::<0>()).expect("Radiant player");
    let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let ctx = Facts::new(
        prev,
        player,
        map,
        replay.match_info.rules,
        Catalogue::FULL,
        false,
    );

    for (tick, batch) in &replay.orders {
        for rec in batch {
            if rec.slot == SlotId::of::<0>()
                && let dotaoss_proto::RecordedOrder::Unit {
                    unit,
                    order: ref ord @ Order::LearnAttributeBonus,
                    queue,
                } = rec.order
            {
                let verdict = ctx.admit(unit, *ord, queue);
                assert_eq!(
                    verdict,
                    Verdict::Legal,
                    "synthesized Order::LearnAttributeBonus at tick {tick} must not be illegal against T_prev (got {verdict:?})"
                );
            }
        }
    }
}

/// BUG-08 [P2]: `ModFlagTag::Reincarnating` matches `modifier_aegis_regen` (unused Aegis expiry
/// heal) and `modifier_skeleton_king_reincarnation_scepter_active` (Wraith Delay), falsely setting
/// `Kit::reincarnating = true` on real deaths where `m_bReincarnating == false`.
#[test]
fn red_aegis_regen_and_wraith_delay_must_not_mark_dead_hero_as_reincarnating() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WRAITH_KING);
    m.rad_hero.life_state = 2;
    m.rad_hero.hp = 0;
    m.rad_hero.reincarnating = false;
    m.rad_hero.respawn_time = 130.0;
    m.rad_pr_respawn = 30;

    m.dire_hero.life_state = 2;
    m.dire_hero.hp = 0;
    m.dire_hero.reincarnating = false;
    m.dire_hero.respawn_time = 130.0;
    m.dire_pr_respawn = 30;

    let aegis_regen = m.add_modifier_name("modifier_aegis_regen");
    let wraith_delay = m.add_modifier_name("modifier_skeleton_king_reincarnation_scepter_active");
    m.initial_modifiers.push(ModSpec {
        parent_handle: Handle::new(10, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: aegis_regen,
        ability_level: 0,
        creation_time: 99.0,
        duration: 5.0,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: None,
        aura: false,
        active: None,
    });
    m.initial_modifiers.push(ModSpec {
        parent_handle: Handle::new(11, 1).raw(),
        index: 0,
        serial_num: 2,
        modifier_class: wraith_delay,
        ability_level: 3,
        creation_time: 99.0,
        duration: 7.0,
        caster_handle: Some(Handle::new(11, 1).raw()),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let rad_kit = view
        .player(SlotId::of::<0>())
        .expect("Radiant player")
        .kit()
        .expect("dead Radiant hero must have Kit");
    let dire_kit = view
        .player(SlotId::of::<5>())
        .expect("Dire player")
        .kit()
        .expect("dead Dire hero must have Kit");
    assert!(
        !rad_kit.reincarnating && !dire_kit.reincarnating,
        "neither modifier_aegis_regen (rad={}) nor modifier_skeleton_king_reincarnation_scepter_active (dire={}) may mark a dead hero with m_bReincarnating=false as reincarnating",
        rad_kit.reincarnating,
        dire_kit.reincarnating
    );
}

/// BUG-09a [P2]: Both `modifier_faceless_void_chronosphere` and
/// `modifier_faceless_void_chronosphere_selfbuff` map to `(AbilityId::CHRONOSPHERE, 500)` while
/// `active_ground_zones` only deduplicates by `(parent_handle, ability, radius)`, emitting
/// duplicate Chronosphere `GroundZoneView` entries at the same position.
#[test]
fn red_chronosphere_thinker_and_selfbuff_must_not_emit_duplicate_ground_zones() {
    let mut m = SyntheticMatch::new(CLS_HERO_FACELESS_VOID, CLS_HERO_ABADDON);
    m.thinkers.push((25, TEAM_RADIANT));
    let thinker_h = Handle::new(25, 1).raw();
    let void_h = Handle::new(10, 1).raw();
    let chrono_mod = m.add_modifier_name("modifier_faceless_void_chronosphere");
    let selfbuff_mod = m.add_modifier_name("modifier_faceless_void_chronosphere_selfbuff");
    m.initial_modifiers.push(ModSpec {
        parent_handle: thinker_h,
        index: 0,
        serial_num: 1,
        modifier_class: chrono_mod,
        ability_level: 3,
        creation_time: 99.0,
        duration: 5.0,
        caster_handle: Some(void_h),
        ability_handle: None,
        aura: false,
        active: None,
    });
    // Second thinker carrying the selfbuff modifier at the same world position.
    m.thinkers.push((26, TEAM_RADIANT));
    m.initial_modifiers.push(ModSpec {
        parent_handle: Handle::new(26, 1).raw(),
        index: 0,
        serial_num: 2,
        modifier_class: selfbuff_mod,
        ability_level: 3,
        creation_time: 99.0,
        duration: 5.0,
        caster_handle: Some(void_h),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let chronos: Vec<_> = view
        .ground_zones
        .iter()
        .filter(|gz| gz.inflictor == dotaoss_proto::Inflictor::Ability(AbilityId::CHRONOSPHERE))
        .collect();
    assert_eq!(
        chronos.len(),
        1,
        "a single Chronosphere must emit exactly 1 GroundZoneView, got {}",
        chronos.len()
    );
}

/// BUG-09b [P2]: `ground_zone_spec` hardcodes level-1 Split Earth radius (`.first()` = 150)
/// instead of scaling with `m.ability_level` (level 4 Split Earth has radius 225).
#[test]
fn red_split_earth_ground_zone_radius_must_scale_with_ability_level() {
    let mut m = SyntheticMatch::new(CLS_HERO_LESHRAC, CLS_HERO_ABADDON);
    m.thinkers.push((25, TEAM_RADIANT));
    let se_mod = m.add_modifier_name("modifier_leshrac_split_earth_thinker");
    m.initial_modifiers.push(ModSpec {
        parent_handle: Handle::new(25, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: se_mod,
        ability_level: 4,
        creation_time: 99.0,
        duration: 2.0,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let se = view
        .ground_zones
        .iter()
        .find(|gz| gz.inflictor == dotaoss_proto::Inflictor::Ability(AbilityId::SPLIT_EARTH))
        .expect("Split Earth ground zone must be emitted");
    let expected_l4 = dotaoss_core::heroes::leshrac::data::LESHRAC_SPLIT_EARTH_V
        .radius
        .at(3)
        .int();
    let se_radius = match se.shape {
        dotaoss_proto::ZoneShape::Circle { radius } => radius,
        dotaoss_proto::ZoneShape::Ring { outer, .. } => outer,
        dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width,
    };
    assert_eq!(
        se_radius, expected_l4,
        "level-4 Split Earth ground zone must have radius {expected_l4}, not hardcoded level-1 radius {se_radius}"
    );
}

/// BUG-10 [P2]: `is_hp_removal_damage` checks obsolete `"kunkka_ghostship"` instead of Dota 7.42a's
/// `"kunkka_admirals_rum"` (and omits `"item_berserkers_sabatons"` etc.), emitting `damage_type == 0`
/// HP-removal ticks as `DamageKind::Physical` with `removal: false`.
#[test]
fn red_kunkka_admirals_rum_damage_type_zero_must_set_hp_removal() {
    let mut m = SyntheticMatch::new(CLS_HERO_KUNKKA, CLS_HERO_ABADDON);
    let kunkka_cl = m.add_combat_log_name("npc_dota_hero_kunkka");
    let rum_cl = m.add_combat_log_name("kunkka_admirals_rum");

    // Emit DOTA_COMBATLOG_DAMAGE (0) on tick 2 with damage_type = 0 (HP removal) and inflictor = kunkka_admirals_rum.
    let cl_entry = pb_msg(&[
        pb_i32(1, 0),                       // DOTA_COMBATLOG_DAMAGE
        pb_varint(2, u64::from(kunkka_cl)), // target_name
        pb_varint(4, u64::from(kunkka_cl)), // attacker_name
        pb_varint(6, u64::from(rum_cl)),    // inflictor_name
        pb_varint(8, 1),                    // is_attacker_hero
        pb_varint(10, 1),                   // is_target_hero
        pb_varint(13, 45),                  // value (damage amount)
        pb_f32(15, 10.0),                   // timestamp
        pb_varint(28, 2),                   // attacker_team = Radiant
        pb_varint(29, 2),                   // target_team = Radiant
        pb_varint(48, 1),                   // target_is_self = true
        pb_varint(49, 0),                   // damage_type = 0 (HP removal)
    ]);
    m.tick2_combat_logs.push(cl_entry);

    let replay = convert_and_decode(m.build());
    let dmg = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::Damaged {
                amount: 45,
                removal,
                ..
            } => Some(*removal),
            _ => None,
        })
        .expect("Damaged event for kunkka_admirals_rum must be emitted");
    assert!(
        dmg,
        "kunkka_admirals_rum with damage_type == 0 must emit EventKind::Damaged {{ removal: true }}"
    );
}

/// BUG-11 [P2]: `orders.rs:638-647` omits `AbilityId::SURGE` from the `CAST_TOGGLE_ALT` /
/// `CAST_TOGGLE_AUTO` allowlist even though `dotaoss_core::order_rules::ability_alt_cast` explicitly
/// enables Surge alt-cast with Aghanim's Shard.
#[test]
fn red_dark_seer_shard_surge_alt_cast_must_emit_toggle_auto() {
    let mut m = SyntheticMatch::new(CLS_HERO_DARK_SEER, CLS_HERO_ABADDON);
    let vacuum_name = m.add_entity_name("dark_seer_vacuum");
    let shell_name = m.add_entity_name("dark_seer_ion_shell");
    let surge_name = m.add_entity_name("dark_seer_surge");
    m.abilities.push((20, vacuum_name, 1, 60, false));
    m.abilities.push((21, shell_name, 1, 100, false));
    m.abilities.push((22, surge_name, 4, 50, false));
    m.rad_hero.abilities.extend([
        Handle::new(20, 1).raw(),
        Handle::new(21, 1).raw(),
        Handle::new(22, 1).raw(),
    ]);
    let shard_mod = m.add_modifier_name("modifier_item_aghanims_shard");
    m.initial_modifiers.push(ModSpec {
        parent_handle: Handle::new(10, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: shard_mod,
        ability_level: 0,
        creation_time: 50.0,
        duration: -1.0,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: None,
        aura: false,
        active: None,
    });

    // Tick 2: player 0 (controller entity 5) sends a control Stop order (proving order decoding is
    // live) AND toggles Surge alt-cast (order_type = CAST_TOGGLE_ALT = 40).
    let packed_units = varint(10); // hero entity index 10
    let stop_msg = pb_msg(&[
        pb_i32(1, 5), // entindex = Radiant controller
        pb_i32(2, dotadem::kinds::unit_orders::STOP),
        pb_bytes(3, &packed_units),
    ]);
    let order_msg = pb_msg(&[
        pb_i32(1, 5), // entindex = Radiant controller
        pb_i32(2, dotadem::kinds::unit_orders::CAST_TOGGLE_ALT),
        pb_bytes(3, &packed_units),
        pb_i32(5, 22), // ability_id = Surge entity index
    ]);
    m.tick2_unit_orders.push(stop_msg);
    m.tick2_unit_orders.push(order_msg);

    let replay = convert_and_decode(m.build());
    assert!(
        replay
            .orders
            .iter()
            .any(
                |(_, batch)| batch.iter().any(|ord| ord.slot == SlotId::of::<0>()
                    && matches!(
                        ord.order,
                        dotaoss_proto::RecordedOrder::Unit {
                            order: Order::Move {
                                target: dotaoss_proto::NavTarget::None
                            },
                            ..
                        }
                    ))
            ),
        "fixture sanity check: control Order::Stop on tick 2 must be decoded, got {:?}",
        replay.orders
    );
    let has_toggle = replay.orders.iter().any(|(_, batch)| {
        batch.iter().any(|ord| {
            ord.slot == SlotId::of::<0>()
                && matches!(
                    ord.order,
                    dotaoss_proto::RecordedOrder::Unit {
                        order: Order::ToggleAuto { slot },
                        ..
                    } if slot == AbilitySlot::of::<2>()
                )
        })
    });
    assert!(
        has_toggle,
        "Dark Seer Shard Surge CAST_TOGGLE_ALT must emit Order::ToggleAuto {{ slot: AbilitySlot::of::<2>() }}, got orders={:?}",
        replay.orders
    );
}

/// BUG-12 [P2]: `layout_kez_hud` unconditionally discards every non-Kez ability drafted onto Kez
/// in Ability Draft, and `catalogue.rs` lacks aliases for `kez_falcon_rush_ad` / `kez_shodo_sai_ad`.
#[test]
fn red_ability_draft_kez_keeps_drafted_abilities_and_ad_aliases() {
    let mut m = SyntheticMatch::new(CLS_HERO_KEZ, CLS_HERO_ABADDON);
    let rift_name = m.add_entity_name("puck_waning_rift");
    let rush_ad_name = m.add_entity_name("kez_falcon_rush_ad");
    m.abilities.push((20, rift_name, 4, 100, false));
    m.abilities.push((21, rush_ad_name, 4, 100, false));
    m.rad_hero
        .abilities
        .extend([Handle::new(20, 1).raw(), Handle::new(21, 1).raw()]);

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let kez = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::KEZ))
        .expect("Kez must exist");
    assert!(
        kez.abilities.iter().any(|a| a.id == AbilityId::WANING_RIFT),
        "Kez in Ability Draft must retain drafted non-Kez ability WANING_RIFT, got {:?}",
        kez.abilities
    );
    assert!(
        kez.abilities.iter().any(|a| a.id == AbilityId::FALCON_RUSH),
        "Kez Ability Draft variant kez_falcon_rush_ad must map to AbilityId::FALCON_RUSH, got {:?}",
        kez.abilities
    );
}

/// BUG-13 [P3]: When a newly spawned hero has `m_iDamageMin == 0` and `m_iDamageMax == 0` before
/// Source 2's first stat recalculation, `UnitStats::read` emits `attack_damage = 0` (`0..0`)
/// instead of falling back to hero base damage.
#[test]
fn red_spawn_tick_zero_source2_damage_must_not_emit_zero_hero_attack_damage() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WINDRUNNER);
    m.rad_hero.level = 1;
    m.rad_pr_level = 1;
    m.rad_hero.dmg_min = 0;
    m.rad_hero.dmg_max = 0;

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let abaddon = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ABADDON))
        .expect("Abaddon must exist");
    assert!(
        abaddon.attack_damage > 0 && abaddon.attack_damage_min > 0 && abaddon.attack_damage_max > 0,
        "live hero must never emit 0..0 attack damage on initial spawn ticks, got dmg={} ({}..{})",
        abaddon.attack_damage,
        abaddon.attack_damage_min,
        abaddon.attack_damage_max
    );
}

/// BUG-14 [P3]: `kit.rs:1586-1592` defaults `chen_martyrdom` (`AbilityId(925)`) to `Aim::Own`
/// instead of `Aim::Unit` even though Chen's Martyrdom is unit-targeted on persuaded creeps.
#[test]
fn red_chen_martyrdom_must_emit_unit_aim_not_own_aim() {
    let mut m = SyntheticMatch::new(CLS_HERO_CHEN, CLS_HERO_ABADDON);
    let creep_name = m.add_entity_name("npc_dota_neutral_kobold");
    let martyrdom_name = m.add_entity_name("chen_martyrdom");
    m.abilities.push((20, martyrdom_name, 1, 0, false));
    m.neutral_creeps.push((
        16,
        creep_name,
        TEAM_RADIANT,
        0,
        vec![Handle::new(20, 1).raw()],
    ));

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let creep = view
        .units
        .iter()
        .find(|u| u.id.index() == 16 && u.kind == UnitKind::CreepNeutral)
        .expect("Chen's persuaded creep must exist");
    let martyrdom = creep
        .abilities
        .iter()
        .find(|a| a.id == AbilityId(925))
        .expect("fixture creep must carry chen_martyrdom (AbilityId(925))");
    assert_eq!(
        martyrdom.aim,
        Aim::Unit,
        "chen_martyrdom is unit-targeted and must emit Aim::Unit, not {:?}",
        martyrdom.aim
    );
}

/// Provenance contract: `.drp` files emitted by `dotaoss_dem_convert` keep the `.drp` extension
/// and carry `MetaRecord::Origin(Origin::DotaDem)` in both their embedded trailer (O(1) readable
/// via `dotaoss_replay::reader::replay_origin`) and sibling `.meta` file.
#[test]
fn converted_drp_carries_origin_dota_dem_in_trailer_and_sibling_meta() {
    let m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WINDRUNNER);
    let dem_bytes = m.build();
    static ORIGIN_COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = ORIGIN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let drp_path = std::env::temp_dir().join(format!(
        "dotaoss_audit_origin_{}_{id}.drp",
        std::process::id()
    ));
    let meta_path = drp_path.with_extension("meta");
    let opts = ConvertOptions {
        meta_path: Some(meta_path.clone()),
        trailer: true,
        ..ConvertOptions::default()
    };
    convert_reader(Cursor::new(dem_bytes), &drp_path, &opts).expect("convert_reader must succeed");

    let mut file = File::open(&drp_path).expect("open .drp");
    let origin =
        dotaoss_replay::reader::replay_origin(&mut file).expect("O(1) trailer provenance read");
    assert_eq!(
        origin,
        dotaoss_replay::meta::Origin::DotaDem,
        "converted .drp must report Origin::DotaDem via replay_origin"
    );
    let trailer_bytes = dotaoss_replay::reader::meta_in_replay(&mut file)
        .expect("trailer scan")
        .expect("trailer must exist");
    let sibling_bytes = std::fs::read(&meta_path).expect("read sibling .meta");
    assert_eq!(
        trailer_bytes, sibling_bytes,
        "embedded trailer and sibling .meta must be byte-identical"
    );
    let decoded = dotaoss_replay::meta::decode(&sibling_bytes).expect("decode sibling .meta");
    assert_eq!(decoded.origin, dotaoss_replay::meta::Origin::DotaDem);
    assert!(
        decoded
            .records
            .contains(&dotaoss_replay::meta::MetaRecord::Origin(
                dotaoss_replay::meta::Origin::DotaDem
            ))
    );

    if let Err(err) = std::fs::remove_file(&drp_path) {
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound, "{err}");
    }
    if let Err(err) = std::fs::remove_file(&meta_path) {
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound, "{err}");
    }
}

// =============================================================================
// Round 2 iterative audit findings (BUG-15..BUG-20)
// =============================================================================

/// BUG-15 [P1]: Muerta's permanent passive carrier `modifier_muerta_pierce_the_veil` was listed in
/// `ModFlagTag::Ethereal` alongside the active buff `modifier_muerta_pierce_the_veil_buff`, causing
/// `ATTACK_IMMUNE` (e.g. fountain spawn invulnerability) to falsely set `ETHEREAL | DISARMED`.
#[test]
fn red_muerta_passive_pierce_the_veil_carrier_must_not_set_ethereal_or_disarmed() {
    let mut m = SyntheticMatch::new(CLS_HERO_MUERTA, CLS_HERO_ABADDON);
    m.rad_hero.state64 = S2_ATTACK_IMMUNE | S2_INVULNERABLE;
    let passive_mod = m.add_modifier_name("modifier_muerta_pierce_the_veil");
    let fountain_invuln = m.add_modifier_name("modifier_fountain_invulnerability");
    let rad_h = Handle::new(10, 1).raw();
    m.initial_modifiers.push(ModSpec {
        parent_handle: rad_h,
        index: 0,
        serial_num: 1,
        modifier_class: passive_mod,
        ability_level: 1,
        creation_time: 10.0,
        duration: -1.0,
        caster_handle: Some(rad_h),
        ability_handle: None,
        aura: false,
        active: None,
    });
    m.initial_modifiers.push(ModSpec {
        parent_handle: rad_h,
        index: 1,
        serial_num: 2,
        modifier_class: fountain_invuln,
        ability_level: 1,
        creation_time: 99.0,
        duration: -1.0,
        caster_handle: Some(rad_h),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let muerta = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::MUERTA))
        .expect("Muerta must exist");
    assert_eq!(
        muerta.statuses.bits & (StatusFlags::ETHEREAL | StatusFlags::DISARMED),
        0,
        "Muerta passive pierce_the_veil carrier with fountain ATTACK_IMMUNE must NOT set ETHEREAL or DISARMED, got 0x{:x}",
        muerta.statuses.bits
    );
}

/// BUG-16 [P1]: A Rubick-stolen Tempest Double carries `modifier_arc_warden_tempest_double` (and
/// `m_bIsPhantom = false`, NO `modifier_illusion`) without having `arc_warden_tempest_double` on
/// its own ability bar. It must project as a clone (`is_illusion == false`, no synthetic
/// `EffectId::ILLUSION`), validate cleanly in `ClientSession`, and pass `order_legality` for casts.
#[test]
fn red_rubick_stolen_tempest_double_is_clone_not_illusion_and_can_cast() {
    let mut m = SyntheticMatch::new(CLS_HERO_RUBICK, CLS_HERO_ABADDON);
    let tk_name = m.add_entity_name("rubick_telekinesis");
    let fb_name = m.add_entity_name("rubick_fade_bolt");
    let as_name = m.add_entity_name("rubick_arcane_supremacy");
    let ss_name = m.add_entity_name("rubick_spell_steal");
    m.abilities.push((20, tk_name, 1, 110, false));
    m.abilities.push((21, fb_name, 4, 155, false));
    m.abilities.push((22, as_name, 2, 0, false));
    m.abilities.push((23, ss_name, 1, 25, false));
    m.rad_hero.abilities = vec![
        Handle::new(20, 1).raw(),
        Handle::new(21, 1).raw(),
        Handle::new(22, 1).raw(),
        Handle::new(23, 1).raw(),
    ];

    // Clone entity 15: Rubick Tempest Double (does not carry arc_warden_tempest_double on its bar).
    m.abilities.push((24, tk_name, 1, 110, false));
    m.abilities.push((25, fb_name, 4, 155, false));
    m.abilities.push((26, as_name, 2, 0, false));
    m.abilities.push((27, ss_name, 0, 25, false));
    let mut clone = HeroConfig::alive(15, CLS_HERO_RUBICK, TEAM_RADIANT, 0);
    clone.abilities = vec![
        Handle::new(24, 1).raw(),
        Handle::new(25, 1).raw(),
        Handle::new(26, 1).raw(),
        Handle::new(27, 1).raw(),
    ];
    m.extra_heroes.push(clone);

    let td_mod = m.add_modifier_name("modifier_arc_warden_tempest_double");
    let rad_h = Handle::new(10, 1).raw();
    let clone_h = Handle::new(15, 1).raw();
    m.initial_modifiers.push(ModSpec {
        parent_handle: clone_h,
        index: 0,
        serial_num: 1,
        modifier_class: td_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: -1.0,
        caster_handle: Some(rad_h),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let clone_unit = view
        .units
        .iter()
        .find(|u| u.id.index() == 15)
        .expect("Rubick Tempest Double clone must exist");
    assert!(
        !clone_unit.is_illusion,
        "Rubick Tempest Double must not be marked is_illusion"
    );
    assert!(
        !clone_unit
            .effects
            .iter()
            .any(|e| e.id == EffectId::ILLUSION),
        "Rubick Tempest Double must not synthesize EffectId::ILLUSION"
    );
    assert!(
        clone_unit
            .effects
            .iter()
            .any(|e| e.id == EffectId::TEMPEST_DOUBLE_PENALTY),
        "Rubick Tempest Double must carry EffectId::TEMPEST_DOUBLE_PENALTY"
    );

    // ClientSession must accept the Rubick Tempest Double without AmbiguousOwnHero.
    let statics = MatchStatic::new(&replay.match_info).expect("MatchStatic");
    let mut session = ClientSession::seat(
        std::sync::Arc::clone(&statics),
        SlotId::of::<0>(),
        Some(HeroId::RUBICK),
        SessionOptions::default(),
    )
    .expect("seat session");
    let mut rad_proj =
        SideProjector::with_statics(Team::Radiant, std::sync::Arc::clone(statics.geometry()));
    let mut msgs = Vec::new();
    rad_proj.project_record_into(
        &ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
            dotaoss_proto::FullRecord::new(view.tick, view.clone(), Vec::new()),
        ))),
        &mut msgs,
    );
    for msg in &msgs {
        session
            .ingest(msg.clone(), &mut ())
            .expect("ClientSession must accept Rubick Tempest Double clone");
    }

    // Order legality must allow Rubick Tempest Double to cast Fade Bolt (not Illegal(NotCastable)).
    let player = view.player(SlotId::of::<0>()).expect("Radiant player");
    let target = view
        .units
        .iter()
        .find(|u| u.team == Team::Dire)
        .expect("Dire target");
    let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let ctx = Facts::new(
        view,
        player,
        map,
        replay.match_info.rules,
        Catalogue::FULL,
        false,
    );
    let verdict = ctx.admit(
        Some(clone_unit.id),
        Order::Cast {
            slot: AbilitySlot::of::<1>(),
            target: Target::Unit(target.id),
        },
        dotaoss_proto::QueueMode::Now,
    );
    assert_eq!(
        verdict,
        Verdict::Unknown(UnknownReason::HostilitySight),
        "Rubick Tempest Double casting enemy-targeted Fade Bolt must pass castability (not Illegal(NotCastable))"
    );
}

/// BUG-17a [P1]: A dead Sentry Ward (`m_lifeState = 1`, `hp = 0`) leaves a stale aura
/// `modifier_truesight` in Source 2 `ActiveModifiers` past its 0.5s linger; `is_revealed_to` must
/// NOT let a dead True Sight aura source reveal an invisible enemy hero.
#[test]
fn red_dead_sentry_ward_stale_truesight_aura_must_not_reveal_invisible_hero() {
    let mut m = SyntheticMatch::new(CLS_HERO_WINDRUNNER, CLS_HERO_ABADDON);
    m.rad_hero.state64 = S2_INVISIBLE;
    // Dead Dire Sentry Ward (`life_state = 1`, `hp = 0`) at entity index 18.
    m.sentry_wards.push((18, TEAM_DIRE, 1, 0));
    let ts_mod = m.add_modifier_name("modifier_truesight");
    let rad_h = Handle::new(10, 1).raw();
    let ward_h = Handle::new(18, 1).raw();
    m.initial_modifiers.push(ModSpec {
        parent_handle: rad_h,
        index: 0,
        serial_num: 1,
        modifier_class: ts_mod,
        ability_level: 0,
        creation_time: 98.5, // age = 1.5s > 0.5s linger at t = 100.0s
        duration: 0.5,
        caster_handle: Some(ward_h),
        ability_handle: None,
        aura: true,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let wr = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::WINDRUNNER))
        .expect("Windrunner must exist");
    assert!(
        !wr.seen_by.expect("fogless seen_by").dire,
        "dead Sentry Ward's stale modifier_truesight aura must NOT reveal invisible Radiant hero to Dire"
    );
}

/// BUG-17b [P1]: Phantom Assassin with `modifier_phantom_assassin_blur_active` must not have
/// `seen_by.enemy == true` in fogless snapshots (matching `dotaoss_server` and `TeamProjector`).
#[test]
fn red_blurred_phantom_assassin_must_not_be_seen_by_enemy() {
    let mut m = SyntheticMatch::new(CLS_HERO_PA, CLS_HERO_ABADDON);
    let blur_active = m.add_modifier_name("modifier_phantom_assassin_blur_active");
    let rad_h = Handle::new(10, 1).raw();
    m.initial_modifiers.push(ModSpec {
        parent_handle: rad_h,
        index: 0,
        serial_num: 1,
        modifier_class: blur_active,
        ability_level: 4,
        creation_time: 99.0,
        duration: 25.0,
        caster_handle: Some(rad_h),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let pa = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::PHANTOM_ASSASSIN))
        .expect("Phantom Assassin must exist");
    assert!(
        !pa.seen_by.expect("fogless seen_by").dire,
        "Phantom Assassin with active Blur must have seen_by.dire == false"
    );
}

/// An enemy near Phantom Assassin breaks her Blur at once, while the modifier of the Blur itself lies
/// on her for a moment more.
#[test]
fn a_blur_an_enemy_has_broken_no_longer_hides_phantom_assassin() {
    let mut m = SyntheticMatch::new(CLS_HERO_PA, CLS_HERO_ABADDON);
    let rad_h = Handle::new(10, 1).raw();
    for (index, name) in [
        "modifier_phantom_assassin_blur_active",
        "modifier_phantom_assassin_blur_revealed",
    ]
    .into_iter()
    .enumerate()
    {
        let modifier_class = m.add_modifier_name(name);
        m.initial_modifiers.push(ModSpec {
            parent_handle: rad_h,
            index: index as i32,
            serial_num: index as i32 + 1,
            modifier_class,
            ability_level: 4,
            creation_time: 99.0,
            duration: 25.0,
            caster_handle: Some(rad_h),
            ability_handle: None,
            aura: false,
            active: None,
        });
    }

    let replay = convert_and_decode(m.build());
    let pa = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::PHANTOM_ASSASSIN))
        .expect("Phantom Assassin must exist");
    assert!(pa.seen_by.expect("fogless seen_by").dire);
}

/// BUG-18 [P2]: In Ability Draft, a hero can draft `troll_warlord_whirling_axes_melee` standalone
/// without `troll_warlord_whirling_axes_ranged`; it must report `learnable == Some(true)` when
/// skill points are available (while remaining `Some(false)` when paired with Ranged on Troll).
#[test]
fn red_ability_draft_standalone_whirling_axes_melee_must_be_learnable() {
    let mut m = SyntheticMatch::new(CLS_HERO_TREANT, CLS_HERO_TROLL);
    let melee_name = m.add_entity_name("troll_warlord_whirling_axes_melee");
    let ranged_name = m.add_entity_name("troll_warlord_whirling_axes_ranged");
    // Radiant Treant (AD): only whirling_axes_melee at lvl 0 with 1 skill point.
    m.abilities.push((20, melee_name, 0, 50, false));
    m.rad_hero.level = 3;
    m.rad_pr_level = 3;
    m.rad_hero.ability_points = 1;
    m.rad_hero.abilities = vec![Handle::new(20, 1).raw()];

    // Dire Troll Warlord (normal): carries BOTH ranged and melee at lvl 0 with 1 skill point.
    m.abilities.push((21, ranged_name, 0, 50, false));
    m.abilities.push((22, melee_name, 0, 50, false));
    m.dire_hero.level = 3;
    m.dire_pr_level = 3;
    m.dire_hero.ability_points = 1;
    m.dire_hero.abilities = vec![Handle::new(21, 1).raw(), Handle::new(22, 1).raw()];

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let treant = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::TREANT))
        .expect("Treant must exist");
    let ad_melee = treant
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::WHIRLING_AXES_MELEE)
        .expect("Treant must carry WHIRLING_AXES_MELEE");
    assert_eq!(
        ad_melee.learnable(),
        Some(true),
        "standalone AD whirling_axes_melee must be learnable"
    );

    let troll = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::TROLL_WARLORD))
        .expect("Troll Warlord must exist");
    // In his ranged stance the button of the two is that of the ranged axes.
    let troll_melee = troll
        .abilities
        .iter()
        .chain(troll.hidden_abilities())
        .find(|a| a.id == AbilityId::WHIRLING_AXES_MELEE)
        .expect("Troll must carry WHIRLING_AXES_MELEE");
    assert_eq!(
        troll_melee.learnable(),
        Some(false),
        "paired Troll Warlord whirling_axes_melee must remain non-learnable directly"
    );
}

/// BUG-19 [P1]: Cross-player `TRAIN_ABILITY` (e.g. player A with allied hero B selected clicking
/// hero B's slot 4 ability) previously resolved `ability_id` against `actor_src` (hero B) while
/// forcing `dotaoss_unit = None` (player A's hero), emitting a corrupted `Order::Learn { slot: 4 }`
/// for player A (whose hero only has 4 abilities `0..3` -> `Illegal(EmptySlot)`).
#[test]
fn red_cross_player_train_ability_must_not_emit_learn_for_wrong_seat() {
    let mut m = SyntheticMatch::new(CLS_HERO_AXE, CLS_HERO_TINY);
    let call_name = m.add_entity_name("axe_berserkers_call");
    let hunger_name = m.add_entity_name("axe_battle_hunger");
    let helix_name = m.add_entity_name("axe_counter_helix");
    let cull_name = m.add_entity_name("axe_culling_blade");
    m.abilities.push((20, call_name, 2, 80, false));
    m.abilities.push((21, hunger_name, 0, 50, false));
    m.abilities.push((22, helix_name, 3, 0, false));
    m.abilities.push((23, cull_name, 0, 100, false));
    m.rad_hero.abilities = vec![
        Handle::new(20, 1).raw(),
        Handle::new(21, 1).raw(),
        Handle::new(22, 1).raw(),
        Handle::new(23, 1).raw(),
    ];

    // Another allied Radiant hero (Tiny, idx 15) with 5 abilities so slot 4 is `tiny_grow` (entity 28).
    let ava_name = m.add_entity_name("tiny_avalanche");
    let toss_name = m.add_entity_name("tiny_toss");
    let tree_name = m.add_entity_name("tiny_tree_grab");
    let crag_name = m.add_entity_name("tiny_craggy_exterior");
    let grow_name = m.add_entity_name("tiny_grow");
    m.abilities.push((24, ava_name, 2, 120, false));
    m.abilities.push((25, toss_name, 2, 110, false));
    m.abilities.push((26, tree_name, 1, 40, false));
    m.abilities.push((27, crag_name, 1, 0, false));
    m.abilities.push((28, grow_name, 0, 0, false));
    let mut allied_tiny = HeroConfig::alive(15, CLS_HERO_TINY, TEAM_RADIANT, 2);
    allied_tiny.abilities = vec![
        Handle::new(24, 1).raw(),
        Handle::new(25, 1).raw(),
        Handle::new(26, 1).raw(),
        Handle::new(27, 1).raw(),
        Handle::new(28, 1).raw(),
    ];
    m.extra_heroes.push(allied_tiny);

    // Radiant controller (entindex = 5, Axe) sends TRAIN_ABILITY targeting allied Tiny (15)
    // and Tiny's `tiny_grow` (entity 28, Tiny's slot 4).
    let packed_units = varint(15);
    let train_order = pb_msg(&[
        pb_i32(1, 5), // entindex = Radiant controller (Axe)
        pb_i32(2, dotadem::kinds::unit_orders::TRAIN_ABILITY),
        pb_bytes(3, &packed_units), // units = [15] (allied Tiny)
        pb_i32(5, 28),              // ability_id = 28 (tiny_grow)
    ]);
    m.tick2_unit_orders.push(train_order);

    let replay = convert_and_decode(m.build());
    let axe_learns: Vec<&SlotOrder> = replay
        .orders
        .iter()
        .flat_map(|(_, os)| os.iter())
        .filter(|o| {
            o.slot == SlotId::of::<0>()
                && matches!(
                    o.order,
                    dotaoss_proto::RecordedOrder::Unit {
                        order: Order::Learn { .. },
                        ..
                    }
                )
        })
        .collect();
    assert!(
        axe_learns.is_empty(),
        "cross-hero TRAIN_ABILITY must NOT emit Order::Learn for Axe's seat, got {axe_learns:?}"
    );
}

/// BUG-20 [P1]: `populate_effective_controls` missed major control effects (Bramble Maze root,
/// Enigma Black Hole silence+leash, Fear silence+disarm+mute, Silver Edge Break alias, and
/// debuff-immunity-piercing Nyx Vendetta Break & Huskar Life Break Taunt).
#[test]
fn red_effective_controls_covers_bramble_black_hole_fear_break_and_piercing_taunt() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WINDRUNNER);
    m.dire_hero.state64 = S2_ROOTED
        | S2_STUNNED
        | S2_SILENCED
        | S2_DISARMED
        | S2_MUTED
        | S2_FEARED
        | S2_TETHERED
        | S2_PASSIVES_DISABLED
        | S2_TAUNTED
        | S2_DEBUFF_IMMUNE;

    let bramble = m.add_modifier_name("modifier_dark_willow_bramble_maze");
    let black_hole = m.add_modifier_name("modifier_enigma_black_hole_pull");
    let savage_roar = m.add_modifier_name("modifier_lone_druid_savage_roar");
    let nyx_break = m.add_modifier_name("modifier_nyx_assassin_vendetta_break");
    let huskar_taunt = m.add_modifier_name("modifier_huskar_life_break_taunt");
    let silver_break = m.add_modifier_name("modifier_silver_edge_debuff");

    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    for (idx, mcls) in [
        (0, bramble),
        (1, black_hole),
        (2, savage_roar),
        (3, nyx_break),
        (4, huskar_taunt),
        (5, silver_break),
    ] {
        m.initial_modifiers.push(ModSpec {
            parent_handle: dire_h,
            index: idx,
            serial_num: idx + 1,
            modifier_class: mcls,
            ability_level: 1,
            creation_time: 99.0,
            duration: 4.0,
            caster_handle: Some(rad_h),
            ability_handle: None,
            aura: false,
            active: None,
        });
    }

    // Radiant hero (NOT debuff immune) gets Bramble Maze, Savage Roar, Silver Edge Break.
    m.rad_hero.state64 =
        S2_ROOTED | S2_FEARED | S2_SILENCED | S2_DISARMED | S2_MUTED | S2_PASSIVES_DISABLED;
    for (idx, mcls) in [(6, bramble), (7, savage_roar), (8, silver_break)] {
        m.initial_modifiers.push(ModSpec {
            parent_handle: rad_h,
            index: idx,
            serial_num: idx + 1,
            modifier_class: mcls,
            ability_level: 1,
            creation_time: 99.0,
            duration: 4.0,
            caster_handle: Some(dire_h),
            ability_handle: None,
            aura: false,
            active: None,
        });
    }

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let abaddon = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ABADDON))
        .expect("Abaddon must exist");
    let wr = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::WINDRUNNER))
        .expect("Windrunner must exist");

    // Non-immune checks on Abaddon:
    let bramble_eff = abaddon
        .effects
        .iter()
        .find(|e| e.id == EffectId::BRAMBLE_MAZE_ROOT)
        .expect("Bramble Maze effect must exist");
    assert_eq!(
        bramble_eff.effective_controls & StatusFlags::ROOTED,
        StatusFlags::ROOTED,
        "Bramble Maze must report ROOTED in effective_controls"
    );
    let roar_eff = abaddon
        .effects
        .iter()
        .find(|e| e.id == EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR)
        .expect("Savage Roar effect must exist");
    assert_eq!(
        roar_eff.effective_controls,
        StatusFlags::FEARED | StatusFlags::SILENCED | StatusFlags::DISARMED | StatusFlags::MUTED,
        "Savage Roar fear must report FEARED | SILENCED | DISARMED | MUTED"
    );
    let se_eff = abaddon
        .effects
        .iter()
        .find(|e| e.id == EffectId::SILVER_EDGE_DEBUFF)
        .expect("modifier_silver_edge_debuff must project as EffectId::SILVER_EDGE_DEBUFF");
    assert_eq!(
        se_eff.effective_controls & StatusFlags::BROKEN,
        StatusFlags::BROKEN,
        "Silver Edge Break must report BROKEN in effective_controls"
    );

    // Debuff-immune checks on Windrunner:
    let bh_eff = wr
        .effects
        .iter()
        .find(|e| e.id == EffectId::ENIGMA_BLACK_HOLE)
        .expect("Black Hole effect must exist");
    assert_eq!(
        bh_eff.effective_controls,
        StatusFlags::STUNNED | StatusFlags::SILENCED | StatusFlags::LEASHED,
        "Black Hole must pierce debuff immunity and report STUNNED | SILENCED | LEASHED"
    );
    let nyx_eff = wr
        .effects
        .iter()
        .find(|e| e.id == EffectId::NYX_VENDETTA_BREAK)
        .expect("Nyx Vendetta Break effect must exist");
    assert_eq!(
        nyx_eff.effective_controls & StatusFlags::BROKEN,
        StatusFlags::BROKEN,
        "Nyx Vendetta Break must pierce debuff immunity"
    );
    let huskar_eff = wr
        .effects
        .iter()
        .find(|e| e.id == EffectId::HUSKAR_LIFE_BREAK_TAUNT)
        .expect("Huskar Life Break Taunt effect must exist");
    assert_eq!(
        huskar_eff.effective_controls & StatusFlags::TAUNTED,
        StatusFlags::TAUNTED,
        "Huskar Life Break Taunt must pierce debuff immunity"
    );
}

/// BUG-21 [P1]: Source 2 emits `modifier_radigull_eggstremism_slow` for Radigull Eggstremism's
/// silence, which `dotaoss_server::World::detonate_radigull_egg` projects as `EffectId::SILENCED`.
/// Without an alias in `catalogue.rs`, the modifier is dropped as unmapped, leaving
/// `StatusFlags::SILENCED` unexplained on affected heroes.
#[test]
fn red_bug21_radigull_eggstremism_projects_to_silenced_effect() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WINDRUNNER);
    m.rad_hero.state64 = S2_SILENCED;
    let egg_mod = m.add_modifier_name("modifier_radigull_eggstremism_slow");
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    m.initial_modifiers.push(ModSpec {
        parent_handle: rad_h,
        index: 0,
        serial_num: 1,
        modifier_class: egg_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: 2.0,
        caster_handle: Some(dire_h),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let abaddon = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ABADDON))
        .expect("Abaddon must exist");
    let silenced = abaddon
        .effects
        .iter()
        .find(|e| e.id == EffectId::RADIGULL_EGGSTREMISM_SLOW)
        .expect(
            "modifier_radigull_eggstremism_slow must project as EffectId::RADIGULL_EGGSTREMISM_SLOW",
        );
    assert_eq!(
        silenced.effective_controls,
        StatusFlags::SILENCED,
        "Radigull Eggstremism silence must report StatusFlags::SILENCED in effective_controls"
    );
}

/// BUG-22 [P1]: Round 3 corpus & `dotaoss_server` parity audit uncovered remaining gaps in
/// `populate_effective_controls`:
/// - `CHRONOSPHERE_FREEZE` missed `LEASHED` (piercing debuff immunity),
/// - `AETHER_REMNANT_PULL` missed `SILENCED`,
/// - `modifier_roshan_revengeroar` missed `FEARED | SILENCED | DISARMED | MUTED` and
///   `modifier_roshan_revengeroar_disarm` missed `DISARMED`,
/// - Hex (`SHADOW_SHAMAN_VOODOO`, etc.) missed `BROKEN` when the hex breaks passives
///   (while non-breaking hexes must keep `BROKEN == 0`),
/// - `modifier_spawnlord_master_freeze_root` missed `DISARMED`,
/// - `COLD_EMBRACE`, `MEEPO_PETRIFY`, `JETPACK` missed their `dotaoss_server` control bits.
#[test]
fn red_bug22_round3_control_effects_chronosphere_roar_remnant_hex_break_prowler() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_SHADOW_SHAMAN);
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    let ss_break_talent = m.add_entity_name("special_bonus_unique_shadow_shaman_7");
    m.abilities.push((20, ss_break_talent, 1, 0, true));
    m.dire_hero.abilities.push(Handle::new(20, 1).raw());

    // Abaddon (NOT debuff-immune): Roshan Roar fear + disarm, Aether Remnant pull,
    // Shadow Shaman Hex WITH Break, Prowler Freeze Root, Cold Embrace, Meepo Dig, Jetpack.
    m.rad_hero.state64 = S2_STUNNED
        | S2_ROOTED
        | S2_DISARMED
        | S2_SILENCED
        | S2_MUTED
        | S2_HEXED
        | S2_FEARED
        | S2_PASSIVES_DISABLED;
    // Windrunner (DEBUFF-IMMUNE): Chronosphere (pierces with STUNNED | LEASHED),
    // and non-breaking Shadow Shaman Hex (no PASSIVES_DISABLED bit on unit).
    m.dire_hero.state64 = S2_STUNNED | S2_TETHERED | S2_DEBUFF_IMMUNE;

    let roar_fear = m.add_modifier_name("modifier_roshan_revengeroar");
    let roar_disarm = m.add_modifier_name("modifier_roshan_revengeroar_disarm");
    let remnant = m.add_modifier_name("modifier_void_spirit_aether_remnant_pull");
    let ss_hex = m.add_modifier_name("modifier_shadow_shaman_voodoo");
    let prowler = m.add_modifier_name("modifier_spawnlord_master_freeze_root");
    let cold_embrace = m.add_modifier_name("modifier_winter_wyvern_cold_embrace");
    let meepo_dig = m.add_modifier_name("modifier_meepo_petrify");
    let jetpack = m.add_modifier_name("modifier_rattletrap_jetpack");
    let chrono = m.add_modifier_name("modifier_faceless_void_chronosphere_freeze");

    for (idx, (parent, mcls, caster)) in [
        (rad_h, roar_fear, dire_h),
        (rad_h, roar_disarm, dire_h),
        (rad_h, remnant, dire_h),
        (rad_h, ss_hex, dire_h),
        (rad_h, prowler, dire_h),
        (rad_h, cold_embrace, rad_h),
        (rad_h, meepo_dig, rad_h),
        (rad_h, jetpack, rad_h),
        (dire_h, chrono, rad_h),
    ]
    .into_iter()
    .enumerate()
    {
        m.initial_modifiers.push(ModSpec {
            parent_handle: parent,
            index: idx as i32,
            serial_num: idx as i32 + 1,
            modifier_class: mcls,
            ability_level: 1,
            creation_time: 99.0,
            duration: 4.0,
            caster_handle: Some(caster),
            ability_handle: None,
            aura: false,
            active: None,
        });
    }

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let abaddon = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ABADDON))
        .expect("Abaddon must exist");
    let wr = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::SHADOW_SHAMAN))
        .expect("Shadow Shaman must exist");

    let ctrl_of = |unit: &dotaoss_proto::UnitView, key: &str| {
        unit.effects
            .iter()
            .find(|e| dotaoss_core::effect_def(e.id).is_some_and(|d| d.key == key))
            .unwrap_or_else(|| panic!("missing effect {key} on {:?}", unit.hero))
            .effective_controls
    };

    assert_eq!(
        ctrl_of(wr, "modifier_faceless_void_chronosphere_freeze"),
        StatusFlags::STUNNED | StatusFlags::LEASHED,
        "Chronosphere must pierce debuff immunity and report STUNNED | LEASHED"
    );
    assert_eq!(
        ctrl_of(abaddon, "modifier_roshan_revengeroar"),
        StatusFlags::FEARED | StatusFlags::SILENCED | StatusFlags::DISARMED | StatusFlags::MUTED,
        "Roshan Roar fear must report FEARED | SILENCED | DISARMED | MUTED"
    );
    assert_eq!(
        ctrl_of(abaddon, "modifier_roshan_revengeroar_disarm"),
        StatusFlags::DISARMED,
        "Roshan Roar disarm must report DISARMED"
    );
    assert_eq!(
        ctrl_of(abaddon, "modifier_void_spirit_aether_remnant_pull"),
        StatusFlags::SILENCED,
        "Aether Remnant pull must report SILENCED alone, as the simulation has it"
    );
    assert_eq!(
        ctrl_of(abaddon, "modifier_shadow_shaman_voodoo"),
        StatusFlags::HEXED
            | StatusFlags::SILENCED
            | StatusFlags::DISARMED
            | StatusFlags::MUTED
            | StatusFlags::BROKEN,
        "Breaking Shadow Shaman Hex must report BROKEN alongside HEXED | SILENCED | DISARMED | MUTED"
    );
    assert_eq!(
        ctrl_of(abaddon, "modifier_spawnlord_master_freeze_root"),
        StatusFlags::ROOTED | StatusFlags::DISARMED,
        "Ancient Prowler freeze root must report ROOTED | DISARMED"
    );
    assert_eq!(
        ctrl_of(abaddon, "modifier_winter_wyvern_cold_embrace"),
        StatusFlags::STUNNED,
        "Cold Embrace must report STUNNED"
    );
    // Dota 7.42a build 6997: Meepo Dig (`modifier_meepo_petrify`) sets STUNNED and ROOTED
    // alongside INVULNERABLE and ETHEREAL.
    assert_eq!(
        ctrl_of(abaddon, "modifier_meepo_petrify"),
        StatusFlags::STUNNED | StatusFlags::ROOTED,
        "Meepo Dig must report STUNNED | ROOTED"
    );
    assert_eq!(
        ctrl_of(abaddon, "modifier_rattletrap_jetpack"),
        StatusFlags::DISARMED,
        "Clockwerk Jetpack must report DISARMED"
    );
}

/// BUG-23 [P1]: Source 2 emits `modifier_brewmaster_fear` for Brewmaster's Cinder Brew Fear
/// talent (which `dotaoss_server::World::cinder_brew_fear` projects as `EffectId::FEARED`) and
/// `modifier_fear` for generic fear. Without aliases in `catalogue.rs`, those fears were dropped
/// as unmapped.
#[test]
fn red_bug23_brewmaster_cinder_brew_fear_projects_to_feared() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WINDRUNNER);
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    m.rad_hero.state64 = S2_FEARED | S2_SILENCED | S2_DISARMED | S2_MUTED;
    m.dire_hero.state64 = S2_FEARED | S2_SILENCED | S2_DISARMED | S2_MUTED;

    let brew_fear = m.add_modifier_name("modifier_brewmaster_fear");
    let gen_fear = m.add_modifier_name("modifier_fear");
    m.initial_modifiers.push(ModSpec {
        parent_handle: rad_h,
        index: 0,
        serial_num: 1,
        modifier_class: brew_fear,
        ability_level: 4,
        creation_time: 99.0,
        duration: 1.5,
        caster_handle: Some(dire_h),
        ability_handle: None,
        aura: false,
        active: None,
    });
    m.initial_modifiers.push(ModSpec {
        parent_handle: dire_h,
        index: 1,
        serial_num: 2,
        modifier_class: gen_fear,
        ability_level: 1,
        creation_time: 99.0,
        duration: 1.5,
        caster_handle: Some(rad_h),
        ability_handle: None,
        aura: false,
        active: None,
    });

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    for hero in [HeroId::ABADDON, HeroId::WINDRUNNER] {
        let u = view
            .units
            .iter()
            .find(|u| u.hero == Some(hero))
            .expect("hero must exist");
        let feared = u
            .effects
            .iter()
            .find(|e| e.id == EffectId::FEARED)
            .unwrap_or_else(|| panic!("{hero:?} must carry EffectId::FEARED"));
        assert_eq!(
            feared.effective_controls,
            StatusFlags::FEARED
                | StatusFlags::SILENCED
                | StatusFlags::DISARMED
                | StatusFlags::MUTED,
            "{hero:?} fear must report FEARED | SILENCED | DISARMED | MUTED"
        );
    }
}

/// BUG-24 [P2]: Round 4 witness + 27-unseen-replay audit identified 5 final control-bit gaps in
/// `populate_effective_controls`:
/// - `EffectId::DUEL` tethers combatants (`LEASHED`),
/// - `modifier_void_spirit_dissimilate_phase` sets `ROOTED | SILENCED | DISARMED | MUTED`,
/// - `modifier_snapfire_mortimer_kisses` sets `DISARMED`,
/// - `modifier_tusk_snowball_movement` sets `MUTED` alongside `STUNNED | ROOTED | DISARMED`,
/// - `modifier_life_stealer_infest` sets `ROOTED` alongside `STUNNED | SILENCED | DISARMED | MUTED`.
#[test]
fn red_bug24_duel_leash_dissimilate_mortimer_snowball_infest_controls() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WINDRUNNER);
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    m.rad_hero.state64 =
        S2_STUNNED | S2_ROOTED | S2_SILENCED | S2_DISARMED | S2_MUTED | S2_TAUNTED | S2_TETHERED;

    let duel = m.add_modifier_name("modifier_legion_commander_duel");
    let dissim = m.add_modifier_name("modifier_void_spirit_dissimilate_phase");
    let mortimer = m.add_modifier_name("modifier_snapfire_mortimer_kisses");
    let snowball = m.add_modifier_name("modifier_tusk_snowball_movement");
    let infest = m.add_modifier_name("modifier_life_stealer_infest");

    for (idx, mcls) in [duel, dissim, mortimer, snowball, infest]
        .into_iter()
        .enumerate()
    {
        m.initial_modifiers.push(ModSpec {
            parent_handle: rad_h,
            index: idx as i32,
            serial_num: idx as i32 + 1,
            modifier_class: mcls,
            ability_level: 1,
            creation_time: 99.0,
            duration: 4.0,
            caster_handle: Some(dire_h),
            ability_handle: None,
            aura: false,
            active: None,
        });
    }

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let abaddon = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ABADDON))
        .expect("Abaddon must exist");

    let ctrl_of = |key: &str| {
        abaddon
            .effects
            .iter()
            .find(|e| dotaoss_core::effect_def(e.id).is_some_and(|d| d.key == key))
            .unwrap_or_else(|| panic!("missing effect {key}"))
            .effective_controls
    };

    assert_eq!(
        ctrl_of("modifier_legion_commander_duel"),
        StatusFlags::TAUNTED | StatusFlags::SILENCED | StatusFlags::MUTED | StatusFlags::LEASHED,
        "Duel must report TAUNTED | SILENCED | MUTED | LEASHED"
    );
    assert_eq!(
        ctrl_of("modifier_void_spirit_dissimilate_phase"),
        StatusFlags::ROOTED | StatusFlags::SILENCED | StatusFlags::DISARMED | StatusFlags::MUTED,
        "Dissimilate phase must report ROOTED | SILENCED | DISARMED | MUTED"
    );
    assert_eq!(
        ctrl_of("modifier_snapfire_mortimer_kisses"),
        StatusFlags::DISARMED,
        "Mortimer Kisses must report DISARMED"
    );
    assert_eq!(
        ctrl_of("modifier_tusk_snowball_movement"),
        StatusFlags::STUNNED | StatusFlags::ROOTED | StatusFlags::DISARMED | StatusFlags::MUTED,
        "Tusk Snowball movement must report STUNNED | ROOTED | DISARMED | MUTED"
    );
    assert_eq!(
        ctrl_of("modifier_life_stealer_infest"),
        StatusFlags::STUNNED
            | StatusFlags::ROOTED
            | StatusFlags::SILENCED
            | StatusFlags::DISARMED
            | StatusFlags::MUTED,
        "Lifestealer Infest must report STUNNED | ROOTED | SILENCED | DISARMED | MUTED"
    );
}

/// BUG-25 [P2]: Round 5 long-match stress pass caught:
/// - Source 2 `modifier_leshrac_decrepify` (Leshrac Nihilism enemy ethereal debuff) set
///   `StatusFlags::ETHEREAL` via `ModFlagTag::Ethereal` without aliasing to
///   `EffectId::LESHRAC_NIHILISM_DEBUFF` (`modifier_leshrac_greater_lightning_storm_debuff`),
/// - `modifier_viper_nose_dive` missed `STUNNED` (matching `dotaoss_core::ModifierKind::ViperNoseDive`),
/// - `EffectId::HOOKSHOT` missed `SILENCED | DISARMED`,
/// - `modifier_phoenix_supernova_hiding` missed `ROOTED`,
/// - `EffectId::RINGMASTER_ESCAPE_ACT` missed `ROOTED | SILENCED | DISARMED`.
#[test]
fn red_bug25_leshrac_nihilism_ethereal_and_final_control_effects() {
    let mut m = SyntheticMatch::new(CLS_HERO_ABADDON, CLS_HERO_WINDRUNNER);
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    m.rad_hero.state64 =
        S2_STUNNED | S2_ROOTED | S2_SILENCED | S2_DISARMED | S2_MUTED | S2_ATTACK_IMMUNE;

    let nihilism = m.add_modifier_name("modifier_leshrac_decrepify");
    let nose_dive = m.add_modifier_name("modifier_viper_nose_dive");
    let hookshot = m.add_modifier_name("modifier_rattletrap_hookshot");
    let supernova = m.add_modifier_name("modifier_phoenix_supernova_hiding");
    let escape_act = m.add_modifier_name("modifier_ringmaster_the_box_buff");

    for (idx, mcls) in [nihilism, nose_dive, hookshot, supernova, escape_act]
        .into_iter()
        .enumerate()
    {
        m.initial_modifiers.push(ModSpec {
            parent_handle: rad_h,
            index: idx as i32,
            serial_num: idx as i32 + 1,
            modifier_class: mcls,
            ability_level: 1,
            creation_time: 99.0,
            duration: 4.0,
            caster_handle: Some(dire_h),
            ability_handle: None,
            aura: false,
            active: None,
        });
    }

    let replay = convert_and_decode(m.build());
    let view = &replay.snapshots[0];
    let abaddon = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ABADDON))
        .expect("Abaddon must exist");

    assert!(
        abaddon.statuses.bits & StatusFlags::ETHEREAL != 0,
        "Leshrac Nihilism must set StatusFlags::ETHEREAL"
    );
    let nih_eff = abaddon
        .effects
        .iter()
        .find(|e| e.id == EffectId::LESHRAC_NIHILISM_DEBUFF)
        .expect("modifier_leshrac_decrepify must project as EffectId::LESHRAC_NIHILISM_DEBUFF");
    assert_eq!(nih_eff.effective_controls, StatusFlags::DISARMED);

    let ctrl_of = |key: &str| {
        abaddon
            .effects
            .iter()
            .find(|e| dotaoss_core::effect_def(e.id).is_some_and(|d| d.key == key))
            .unwrap_or_else(|| panic!("missing effect {key}"))
            .effective_controls
    };

    assert_eq!(ctrl_of("modifier_viper_nose_dive"), StatusFlags::STUNNED);
    assert_eq!(
        ctrl_of("modifier_rattletrap_hookshot"),
        StatusFlags::STUNNED | StatusFlags::SILENCED | StatusFlags::DISARMED
    );
    assert_eq!(
        ctrl_of("modifier_phoenix_supernova_hiding"),
        StatusFlags::STUNNED
            | StatusFlags::ROOTED
            | StatusFlags::SILENCED
            | StatusFlags::DISARMED
            | StatusFlags::MUTED
    );
    assert_eq!(
        ctrl_of("modifier_ringmaster_the_box_buff"),
        StatusFlags::SILENCED | StatusFlags::DISARMED | StatusFlags::MUTED
    );
}

/// A Tempest Double and a Meepo clone lay their spells as strong as their hero would.
#[test]
fn a_spell_of_a_double_goes_by_the_scepter_of_its_hero() {
    let attack_speed = |scepter: bool| {
        let mut m = SyntheticMatch::new(CLS_HERO_RUBICK, CLS_HERO_ABADDON);
        m.extra_heroes
            .push(HeroConfig::alive(15, CLS_HERO_RUBICK, TEAM_RADIANT, 0));
        let siphon = m.add_modifier_name("modifier_death_prophet_spirit_siphon");
        let upgrade = m.add_modifier_name("modifier_item_ultimate_scepter_consumed");
        let [hero, double] = [10, 15].map(|entity| Handle::new(entity, 1).raw());
        let mut lay = |modifier_class, on| {
            let index = m.initial_modifiers.len() as i32;
            m.initial_modifiers.push(ModSpec {
                parent_handle: on,
                index,
                serial_num: index + 1,
                modifier_class,
                ability_level: 1,
                creation_time: 99.0,
                duration: -1.0,
                caster_handle: Some(on),
                ability_handle: None,
                aura: false,
                active: None,
            });
        };
        lay(siphon, double);
        if scepter {
            lay(upgrade, hero);
        }
        let replay = convert_and_decode(m.build());
        let units = &replay.snapshots[0].units;
        let double = units.iter().find(|unit| unit.id.index() == 15);
        double.expect("the double").attack_speed
    };
    assert_eq!(
        attack_speed(true) - attack_speed(false),
        dotaoss_proto::Fixed::from_int(120)
    );
}
