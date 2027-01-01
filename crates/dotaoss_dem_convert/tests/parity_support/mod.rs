//! Shared synthetic Source 2 `.dem` builder and full/team `ClientSession` + `TeamProjector`
//! validation harness for `dotaoss_dem_convert` parity integration tests.

#![allow(
    dead_code,
    reason = "each integration test crate compiles this shared support module independently and uses a subset of helpers"
)]

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use dotadem::{FieldOp, Handle};
use dotaoss_client_sdk::{ClientSession, MatchStatic, SessionOptions};
use dotaoss_core::admission::Verdict;
use dotaoss_core::projection::SideProjector;
use dotaoss_dem_convert::{ConvertOptions, convert_reader};
use dotaoss_proto::{
    EventKind, FrameReader, PauseView, ReplayRecord, ServerMsg, SideFacts, SlotId, SlotOrder, Team,
    WorldView,
};
use dotaoss_replay::reader::UnpackedReplay;

pub const DEM_STOP: u32 = 0;
pub const DEM_FILE_HEADER: u32 = 1;
pub const DEM_SYNC_TICK: u32 = 3;
pub const DEM_SEND_TABLES: u32 = 4;
pub const DEM_CLASS_INFO: u32 = 5;
pub const DEM_PACKET: u32 = 7;
pub const DEM_SIGNON_PACKET: u32 = 8;
pub const NO_TICK: u32 = u32::MAX;

pub const NET_TICK: u32 = 4;
pub const SVC_SERVER_INFO: u32 = 40;
pub const SVC_CREATE_STRING_TABLE: u32 = 44;
pub const SVC_UPDATE_STRING_TABLE: u32 = 45;
pub const SVC_PACKET_ENTITIES: u32 = 55;
pub const DOTA_UM_CHAT_EVENT: u32 = 466;
pub const DOTA_UM_CREATE_LINEAR_PROJECTILE: u32 = 471;
pub const DOTA_UM_DESTROY_LINEAR_PROJECTILE: u32 = 472;
pub const DOTA_UM_TE_PROJECTILE: u32 = 518;
pub const DOTA_UM_SPECTATOR_UNIT_ORDERS: u32 = 547;
pub const DOTA_UM_COMBAT_LOG_DATA_HLTV: u32 = 554;

/// String table ID of `ActiveModifiers` created in `SyntheticMatch::build`.
pub const ST_ACTIVE_MODIFIERS: i32 = 5;

pub const MAX_CLASSES: i32 = 44;
pub const CLASS_ID_BITS: u32 = 6;

pub const CLS_GAMERULES: u32 = 0;
pub const CLS_PLAYER_RESOURCE: u32 = 1;
pub const CLS_DATA_RADIANT: u32 = 2;
pub const CLS_DATA_DIRE: u32 = 3;
pub const CLS_PLAYER_CONTROLLER: u32 = 4;
pub const CLS_ABILITY: u32 = 5;
pub const CLS_ITEM: u32 = 6;
pub const CLS_CREEP_LANE: u32 = 7;
pub const CLS_TOWER: u32 = 8;
pub const CLS_WARD_OBS: u32 = 9;
pub const CLS_PLAGUE_WARD: u32 = 10;
pub const CLS_SHRINE: u32 = 11;
pub const CLS_OUTPOST: u32 = 12;
pub const CLS_WATCHER: u32 = 13;
pub const CLS_LOTUS_POOL: u32 = 14;
pub const CLS_TWIN_GATE: u32 = 15;
pub const CLS_ADDITIVE: u32 = 16;
pub const CLS_POOGIE: u32 = 17;
pub const CLS_CLINKZ_SKELETON: u32 = 18;
pub const CLS_TECHIES_MINE: u32 = 19;
pub const CLS_HERO_ANTIMAGE: u32 = 20;
pub const CLS_HERO_LINA: u32 = 21;
pub const CLS_HERO_PL: u32 = 22;
pub const CLS_HERO_CLOCKWERK: u32 = 23;
pub const CLS_HERO_JUGGERNAUT: u32 = 24;
pub const CLS_HERO_LIFESTEALER: u32 = 25;
pub const CLS_HERO_PUDGE: u32 = 26;
pub const CLS_HERO_SVEN: u32 = 27;
pub const CLS_HERO_VENGEFUL: u32 = 28;
pub const CLS_HERO_EARTH_SPIRIT: u32 = 29;
pub const CLS_HERO_MONKEY_KING: u32 = 30;
pub const CLS_CREEP_NEUTRAL: u32 = 31;
pub const CLS_HERO_LARGO: u32 = 32;
pub const CLS_HERO_SHREDDER: u32 = 33;
pub const CLS_HERO_NYX: u32 = 34;
pub const CLS_HERO_RUBICK: u32 = 35;
pub const CLS_LARGO_FROGLING: u32 = 36;
pub const CLS_CREEP_GENERIC: u32 = 37;
pub const CLS_HERO_CHEN: u32 = 38;
pub const CLS_HERO_DOOM: u32 = 39;
pub const CLS_HERO_ORACLE: u32 = 40;
pub const CLS_DOTA_TEAM: u32 = 41;
pub const CLS_POWER_RUNE_SPAWNER: u32 = 42;
pub const CLS_DATA_SPECTATOR: u32 = 43;
pub const CLS_ASTRAL_SPIRIT: u32 = 44;
pub const CLS_DEATH_WARD: u32 = 45;

pub const S2_ATTACK_IMMUNE: u64 = 1 << 2;
pub const S2_INVULNERABLE: u64 = 1 << 8;
pub const S2_FLYING: u64 = 1 << 26;

pub const TEAM_RADIANT: i32 = 2;
pub const TEAM_DIRE: i32 = 3;
pub const TEAM_NEUTRAL: i32 = 4;

/// Named hero field paths for delta entity updates.
pub const HERO_LIFE_STATE: &[u16] = &[5];
pub const HERO_HP: &[u16] = &[6];
pub const HERO_MOVE_SPEED: &[u16] = &[10];
pub const HERO_RESPAWN_TIME: &[u16] = &[20];
pub const HERO_NETWORK_ACTIVITY: &[u16] = &[21];
pub const HERO_LAST_ATTACK_TIME: &[u16] = &[22];
pub const HERO_REINCARNATING: &[u16] = &[30];

/// Named non-hero unit field paths for delta entity updates.
pub const NPC_LIFE_STATE: &[u16] = &[5];
pub const NPC_HP: &[u16] = &[6];
pub const NPC_ABILITY: &[u16] = &[19, 0];
pub const NPC_EFFECTS: &[u16] = &[18];

/// Source 2 `EF_NODRAW` in `m_fEffects`: the entity is networked but not drawn.
pub const S2_EF_NODRAW: u32 = 1 << 5;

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
    pb_fixed32(number, value.to_bits())
}

pub fn pb_fixed32(number: u32, value: u32) -> Vec<u8> {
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

/// The header a recording opens with, carrying `build` when present.
pub fn dem_file_header_opt(build: Option<i32>) -> Vec<u8> {
    let mut fields = vec![pb_bytes(1, b"PBDEMS2\0")];
    if let Some(build) = build {
        fields.push(pb_i32(13, build));
    }
    let header = pb_msg(&fields);
    dem_frame(DEM_FILE_HEADER, NO_TICK, &header)
}

/// The header a recording opens with, carrying the build number `build`.
pub fn dem_file_header(build: i32) -> Vec<u8> {
    dem_file_header_opt(Some(build))
}

/// The demo header build number supported by the converter.
pub const HEADER_BUILD: i32 = dotaoss_dem_convert::SUPPORTED_BUILD_NUM;

pub fn dem_frame(command: u32, tick: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(varint(u64::from(command)));
    out.extend(varint(u64::from(tick)));
    out.extend(varint(payload.len() as u64));
    out.extend_from_slice(payload);
    out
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
    Leave,
    Delete,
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
            EntityOp::Leave => {
                writer.bits(1, 2);
            }
            EntityOp::Delete => {
                writer.bits(3, 2);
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

fn build_schema() -> (Vec<u8>, Vec<u8>) {
    let mut sb = SchemaBuilder::default();
    sb.serializer(
        "CBodyComponent",
        &[
            ("uint32", "m_cellX", None),
            ("uint32", "m_cellY", None),
            ("float32", "m_vecX", None),
            ("float32", "m_vecY", None),
            ("CGameSceneNodeHandle", "m_hParent", None),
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
            ("int32", "m_nPauseStartTick", None),
            ("GameTime_t", "m_flGameStartTime", None),
            ("GameTime_t", "m_flPreGameStartTime", None),
            ("int32", "m_nGameWinner", None),
            ("uint64", "m_unMatchID64", None),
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
            ("int32", "m_iKills", None),
        ],
    );
    sb.serializer(
        "DataTeamPlayer",
        &[
            ("int32", "m_iReliableGold", None),
            ("int32", "m_iUnreliableGold", None),
            ("int32", "m_iNetWorth", None),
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
    for side in ["CDOTA_DataRadiant", "CDOTA_DataDire", "CDOTA_DataSpectator"] {
        sb.serializer(
            side,
            &[
                ("uint64[16]", "m_iWorldTreeState", None),
                ("uint64[16]", "m_bNPCVisibleState", None),
                ("DataTeamPlayer[2]", "m_vecDataTeam", Some("DataTeamPlayer")),
                ("CHandle< CBaseEntity >", "m_hNextPowerRuneSpawner", None),
                ("uint32", "m_eRoshanPhase", None),
                ("GameTime_t", "m_flRoshanPhaseEndTime", None),
            ],
        );
    }
    sb.serializer(
        "CDOTATeam",
        &[
            ("uint32", "m_iTeamNum", None),
            ("bool", "m_bTeamCanSeeNextPowerRune", None),
            ("bool", "m_bTeamCanSeeExactRoshanTimer", None),
        ],
    );
    sb.serializer(
        "CDOTA_Item_RuneSpawner_Powerup",
        &[("CBodyComponent*", "CBodyComponent", Some("CBodyComponent"))],
    );
    sb.serializer(
        "CDOTAPlayerController",
        &[
            ("int32", "m_iTeamNum", None),
            ("PlayerID_t", "m_nPlayerID", None),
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
            ("bool", "m_bActivated", None),
            ("bool", "m_bInAbilityPhase", None),
            ("GameTime_t", "m_flCastStartTime", None),
            ("float32", "m_flOverrideCastPoint", None),
            ("GameTime_t", "m_flChannelStartTime", None),
            ("bool", "m_bAutoCastState", None),
        ],
    );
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
        ],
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
        ("CHandle< CDOTABaseAbility >[8]", "m_vecAbilities", None),
        ("CHandle< CBaseEntity >[16]", "m_hItems", None),
        ("bool", "m_bReincarnating", None),
    ];

    let classes: &[(u32, &'static str)] = &[
        (CLS_GAMERULES, "CDOTAGamerulesProxy"),
        (CLS_PLAYER_RESOURCE, "CDOTA_PlayerResource"),
        (CLS_DATA_RADIANT, "CDOTA_DataRadiant"),
        (CLS_DATA_DIRE, "CDOTA_DataDire"),
        (CLS_PLAYER_CONTROLLER, "CDOTAPlayerController"),
        (CLS_ABILITY, "CDOTABaseAbility"),
        (CLS_ITEM, "CDOTA_Item"),
        (CLS_CREEP_LANE, "CDOTA_BaseNPC_Creep_Lane"),
        (CLS_TOWER, "CDOTA_BaseNPC_Tower"),
        (CLS_WARD_OBS, "CDOTA_NPC_Observer_Ward"),
        (CLS_PLAGUE_WARD, "CDOTA_BaseNPC_Venomancer_PlagueWard"),
        (CLS_SHRINE, "CDOTA_BaseNPC_XP_Fountain"),
        (CLS_OUTPOST, "CDOTA_BaseNPC_Watch_Tower"),
        (CLS_WATCHER, "CDOTA_NPC_Lantern"),
        (CLS_LOTUS_POOL, "CDOTA_BaseNPC_LotusPool"),
        (CLS_TWIN_GATE, "CDOTA_Unit_Twin_Gate"),
        (CLS_ADDITIVE, "CDOTA_BaseNPC_Additive"),
        (CLS_POOGIE, "CDOTA_Unit_Poogie"),
        (CLS_CLINKZ_SKELETON, "CDOTA_BaseNPC_Clinkz_Skeleton_Army"),
        (CLS_TECHIES_MINE, "CDOTA_NPC_TechiesMines"),
        (CLS_HERO_ANTIMAGE, "CDOTA_Unit_Hero_AntiMage"),
        (CLS_HERO_LINA, "CDOTA_Unit_Hero_Lina"),
        (CLS_HERO_PL, "CDOTA_Unit_Hero_PhantomLancer"),
        (CLS_HERO_CLOCKWERK, "CDOTA_Unit_Hero_Rattletrap"),
        (CLS_HERO_JUGGERNAUT, "CDOTA_Unit_Hero_Juggernaut"),
        (CLS_HERO_LIFESTEALER, "CDOTA_Unit_Hero_Life_Stealer"),
        (CLS_HERO_PUDGE, "CDOTA_Unit_Hero_Pudge"),
        (CLS_HERO_SVEN, "CDOTA_Unit_Hero_Sven"),
        (CLS_HERO_VENGEFUL, "CDOTA_Unit_Hero_VengefulSpirit"),
        (CLS_HERO_EARTH_SPIRIT, "CDOTA_Unit_Hero_EarthSpirit"),
        (CLS_HERO_MONKEY_KING, "CDOTA_Unit_Hero_MonkeyKing"),
        (CLS_CREEP_NEUTRAL, "CDOTA_BaseNPC_Creep_Neutral"),
        (CLS_HERO_LARGO, "CDOTA_Unit_Hero_Largo"),
        (CLS_HERO_SHREDDER, "CDOTA_Unit_Hero_Shredder"),
        (CLS_HERO_NYX, "CDOTA_Unit_Hero_Nyx_Assassin"),
        (CLS_HERO_RUBICK, "CDOTA_Unit_Hero_Rubick"),
        (CLS_LARGO_FROGLING, "CDOTA_BaseNPC_Largo_Frogling"),
        (CLS_CREEP_GENERIC, "CDOTA_BaseNPC_Creep"),
        (CLS_HERO_CHEN, "CDOTA_Unit_Hero_Chen"),
        (CLS_HERO_DOOM, "CDOTA_Unit_Hero_DoomBringer"),
        (CLS_HERO_ORACLE, "CDOTA_Unit_Hero_Oracle"),
        (CLS_DOTA_TEAM, "CDOTATeam"),
        (CLS_POWER_RUNE_SPAWNER, "CDOTA_Item_RuneSpawner_Powerup"),
        (CLS_DATA_SPECTATOR, "CDOTA_DataSpectator"),
        (CLS_ASTRAL_SPIRIT, "CDOTA_Unit_Elder_Titan_AncestralSpirit"),
        (CLS_DEATH_WARD, "CDOTA_NPC_WitchDoctor_Ward"),
    ];

    for &(cid, cname) in classes {
        if (CLS_CREEP_LANE..CLS_HERO_ANTIMAGE).contains(&cid)
            || matches!(
                cid,
                CLS_CREEP_NEUTRAL
                    | CLS_LARGO_FROGLING
                    | CLS_CREEP_GENERIC
                    | CLS_ASTRAL_SPIRIT
                    | CLS_DEATH_WARD
            )
        {
            sb.serializer(cname, npc_fields);
        } else if cname.starts_with("CDOTA_Unit_Hero_") {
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

pub fn pos_updates(x: f32, y: f32) -> Vec<FieldWrite> {
    let (cx, cy, vx, vy) = s2_pos(x, y);
    vec![
        (&[0, 0], Val::U32(cx)),
        (&[0, 1], Val::U32(cy)),
        (&[0, 2], Val::F32(vx)),
        (&[0, 3], Val::F32(vy)),
    ]
}

pub fn update_entity_packet(index: u32, fields: &[FieldWrite]) -> Vec<u8> {
    encode_packet_entities(&[(index, EntityOp::Update { values: fields })], true)
}

#[derive(Clone, Copy)]
pub struct ModSpec {
    pub parent_handle: u32,
    pub index: i32,
    pub serial_num: i32,
    pub modifier_class: i32,
    pub ability_level: i32,
    pub creation_time: f32,
    pub duration: f32,
    pub caster_handle: Option<u32>,
    pub ability_handle: Option<u32>,
}

impl ModSpec {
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
        if let Some(caster) = self.caster_handle {
            fields.push(pb_varint(10, u64::from(caster)));
        }
        if let Some(ability) = self.ability_handle {
            fields.push(pb_varint(11, u64::from(ability)));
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
    pub move_speed: i32,
    pub level: i32,
    pub life_state: i32,
    pub respawn_time: f32,
    pub respawn_penalty: i32,
    pub state64: u64,
    pub is_phantom: bool,
    pub fly_visual: bool,
    pub network_activity: i32,
    pub last_attack_time: f32,
    pub replicating_handle: u32,
    pub name_idx: Option<i32>,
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
            move_speed: 310,
            level: 10,
            life_state: 0,
            respawn_time: 0.0,
            respawn_penalty: 0,
            state64: 0,
            is_phantom: false,
            fly_visual: false,
            network_activity: 1500,
            last_attack_time: 0.0,
            replicating_handle: 0x00FF_FFFF,
            name_idx: None,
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
        ];
        if let Some(ni) = self.name_idx {
            out.push((&[1], Val::Bool(true)));
            out.push((&[1, 0], Val::I32(ni)));
        } else {
            out.push((&[1], Val::Bool(false)));
        }
        out.extend_from_slice(&[
            (&[2], Val::I32(self.team)),
            (&[3], Val::U32(0)),
            (&[4], Val::U64(self.state64)),
            (&[5], Val::I32(self.life_state)),
            (&[6], Val::I32(self.hp)),
            (&[7], Val::I32(self.max_hp)),
            (&[8], Val::F32(500.0)),
            (&[9], Val::F32(500.0)),
            (&[10], Val::I32(self.move_speed)),
            (&[11], Val::I32(60)),
            (&[12], Val::I32(66)),
            (&[13], Val::I32(0)),
            (&[14], Val::I32(self.level)),
            (&[15], Val::F32(25.0)),
            (&[16], Val::F32(25.0)),
            (&[17], Val::F32(25.0)),
            (&[18], Val::I32(1)),
            (&[19], Val::I32(0)),
            (&[20], Val::F32(self.respawn_time)),
            (&[21], Val::I32(self.network_activity)),
            (&[22], Val::F32(self.last_attack_time)),
            (&[23], Val::F32(self.respawn_penalty as f32)),
            (&[24], Val::Bool(self.is_phantom)),
            (&[25], Val::Bool(self.fly_visual)),
            (&[26], Val::U32(self.replicating_handle)),
            (&[27], Val::U32(self.player_id << 1)),
        ]);
        const AB_PATHS: [&[u16]; 8] = [
            &[28, 0],
            &[28, 1],
            &[28, 2],
            &[28, 3],
            &[28, 4],
            &[28, 5],
            &[28, 6],
            &[28, 7],
        ];
        for (slot, &h) in self.abilities.iter().take(8).enumerate() {
            out.push((AB_PATHS[slot], Val::U32(h)));
        }
        const ITEM_PATHS: [&[u16]; 16] = [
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
        ];
        for &(slot, h) in &self.items {
            if slot < ITEM_PATHS.len() {
                out.push((ITEM_PATHS[slot], Val::U32(h)));
            }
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
    pub state64: u64,
    pub fow_team: i32,
    pub name_idx: Option<i32>,
    pub unit_name_idx: Option<i32>,
    pub tower_target: u32,
    pub owner_handle: u32,
    pub player_id: u32,
    pub items: Vec<(usize, u32)>,
    pub ability: Option<u32>,
    pub vision: Option<(i32, i32)>,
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
            state64: 0,
            fow_team: 0,
            name_idx: None,
            unit_name_idx: None,
            tower_target: 0x00FF_FFFF,
            owner_handle: 0x00FF_FFFF,
            player_id: 0,
            items: Vec::new(),
            ability: None,
            vision: None,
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
        if let Some(ni) = self.name_idx {
            out.push((&[1], Val::Bool(true)));
            out.push((&[1, 0], Val::I32(ni)));
        } else {
            out.push((&[1], Val::Bool(false)));
        }
        if let Some(uni) = self.unit_name_idx {
            out.push((&[2], Val::I32(uni)));
        } else {
            out.push((&[2], Val::I32(-1)));
        }
        out.extend_from_slice(&[
            (&[3], Val::I32(self.team)),
            (&[4], Val::U64(self.state64)),
            (&[5], Val::I32(0)),
            (&[6], Val::I32(self.hp)),
            (&[7], Val::I32(self.max_hp)),
            (&[8], Val::I32(325)),
            (&[9], Val::I32(1500)),
            (&[10], Val::F32(0.0)),
            (&[11], Val::I32(self.fow_team)),
            (&[12], Val::U32(self.tower_target)),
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
        if let Some(ability) = self.ability {
            out.push((NPC_ABILITY, Val::U32(ability)));
        }
        out
    }
}

pub struct AbilitySpec {
    pub idx: u32,
    pub name_idx: i32,
    pub level: i32,
    pub cooldown: f32,
    pub mana_cost: i32,
    pub hidden: bool,
    pub activated: bool,
    pub in_phase: bool,
    pub cast_start: f32,
    pub override_cast_point: f32,
    pub channel_start: f32,
    pub autocast: bool,
}

impl AbilitySpec {
    pub fn new(idx: u32, name_idx: i32, level: i32) -> Self {
        Self {
            idx,
            name_idx,
            level,
            cooldown: 0.0,
            mana_cost: 60,
            hidden: false,
            activated: true,
            in_phase: false,
            cast_start: 0.0,
            override_cast_point: 0.0,
            channel_start: 0.0,
            autocast: false,
        }
    }

    pub fn fields(&self) -> Vec<FieldWrite> {
        vec![
            (&[0], Val::Bool(true)),
            (&[0, 0], Val::I32(self.name_idx)),
            (&[1], Val::I32(self.level)),
            (&[2], Val::F32(self.cooldown)),
            (&[3], Val::I32(self.mana_cost)),
            (&[4], Val::Bool(self.hidden)),
            (&[5], Val::Bool(self.activated)),
            (&[6], Val::Bool(self.in_phase)),
            (&[7], Val::F32(self.cast_start)),
            (&[8], Val::F32(self.override_cast_point)),
            (&[9], Val::F32(self.channel_start)),
            (&[10], Val::Bool(self.autocast)),
        ]
    }
}

pub struct ItemSpec {
    pub idx: u32,
    pub name_idx: i32,
    pub charges: i32,
    pub initial_charges: i32,
    pub valueless_charges: i32,
    pub purchased_price: i32,
    pub purchase_time: f32,
    pub sellable: bool,
    pub force_unsellable: bool,
    pub in_phase: bool,
    pub cast_start: f32,
    pub channel_start: f32,
    pub owner_pid: u32,
}

impl ItemSpec {
    pub fn new(idx: u32, name_idx: i32, owner_pid: u32) -> Self {
        Self {
            idx,
            name_idx,
            charges: 0,
            initial_charges: 0,
            valueless_charges: 0,
            purchased_price: 0,
            purchase_time: 100.0,
            sellable: true,
            force_unsellable: false,
            in_phase: false,
            cast_start: 0.0,
            channel_start: 0.0,
            owner_pid,
        }
    }

    pub fn fields(&self) -> Vec<FieldWrite> {
        vec![
            (&[0], Val::Bool(true)),
            (&[0, 0], Val::I32(self.name_idx)),
            (&[1], Val::I32(1)),
            (&[2], Val::F32(0.0)),
            (&[3], Val::I32(0)),
            (&[4], Val::I32(self.charges)),
            (&[5], Val::I32(self.initial_charges)),
            (&[6], Val::I32(self.valueless_charges)),
            (&[7], Val::I32(self.purchased_price)),
            (&[8], Val::F32(self.purchase_time)),
            (&[9], Val::Bool(self.sellable)),
            (&[10], Val::Bool(self.force_unsellable)),
            (&[11], Val::Bool(self.in_phase)),
            (&[12], Val::F32(self.cast_start)),
            (&[13], Val::F32(self.channel_start)),
            (&[14], Val::U32(self.owner_pid << 1)),
        ]
    }
}

pub enum DeltaEnt {
    Create(u32, u32, Vec<FieldWrite>),
    CreateWithSerial(u32, u32, u32, Vec<FieldWrite>),
    Update(u32, Vec<FieldWrite>),
    Leave(u32),
    Delete(u32),
}

pub struct ExtraTick {
    pub server_tick: u32,
    pub ops: Vec<DeltaEnt>,
    pub msgs: Vec<(u32, Vec<u8>)>,
}

pub struct SyntheticMatch {
    pub base_server_tick: u32,
    pub game_start_time: f32,
    pub rad_hero: HeroSpec,
    pub dire_hero: HeroSpec,
    pub dire_ally: Option<HeroSpec>,
    pub rad_gold: (i32, i32, i32),
    pub dire_gold: (i32, i32, i32),
    pub extra_heroes: Vec<HeroSpec>,
    pub npcs: Vec<NpcSpec>,
    pub abilities: Vec<AbilitySpec>,
    pub items: Vec<ItemSpec>,
    pub entity_names: Vec<&'static str>,
    pub unit_names: Vec<&'static str>,
    pub modifier_names: Vec<&'static str>,
    pub combat_log_names: Vec<&'static str>,
    pub modifiers: Vec<ModSpec>,
    /// Entries of the modifier table besides those, each as it is on the wire.
    pub raw_modifiers: Vec<Vec<u8>>,
    pub tick1_msgs: Vec<(u32, Vec<u8>)>,
    pub extra_ticks: Vec<ExtraTick>,
    pub start_paused: bool,
}

impl SyntheticMatch {
    pub fn new(rad_class: u32, dire_class: u32) -> Self {
        Self {
            base_server_tick: 3000,
            game_start_time: 90.0,
            rad_hero: HeroSpec::new(10, rad_class, TEAM_RADIANT, 0),
            dire_hero: HeroSpec::new(11, dire_class, TEAM_DIRE, 1),
            dire_ally: None,
            rad_gold: (200, 800, 4000),
            dire_gold: (100, 500, 2000),
            extra_heroes: Vec::new(),
            npcs: Vec::new(),
            abilities: Vec::new(),
            items: Vec::new(),
            entity_names: Vec::new(),
            unit_names: Vec::new(),
            modifier_names: Vec::new(),
            combat_log_names: Vec::new(),
            modifiers: Vec::new(),
            raw_modifiers: Vec::new(),
            tick1_msgs: Vec::new(),
            extra_ticks: Vec::new(),
            start_paused: false,
        }
    }

    pub fn add_entity_name(&mut self, name: &'static str) -> i32 {
        let idx = self.entity_names.len() as i32;
        self.entity_names.push(name);
        idx
    }

    pub fn add_unit_name(&mut self, name: &'static str) -> i32 {
        let idx = self.unit_names.len() as i32;
        self.unit_names.push(name);
        idx
    }

    pub fn add_modifier_name(&mut self, name: &'static str) -> i32 {
        let idx = self.modifier_names.len() as i32;
        self.modifier_names.push(name);
        idx
    }

    pub fn add_combat_log_name(&mut self, name: &'static str) -> u32 {
        let idx = self.combat_log_names.len() as u32;
        self.combat_log_names.push(name);
        idx
    }

    fn valve_hero_id(class_id: u32) -> i32 {
        match class_id {
            CLS_HERO_ANTIMAGE => 1,
            CLS_HERO_JUGGERNAUT => 8,
            CLS_HERO_PL => 12,
            CLS_HERO_PUDGE => 14,
            CLS_HERO_SVEN => 18,
            CLS_HERO_VENGEFUL => 20,
            CLS_HERO_LINA => 25,
            CLS_HERO_CLOCKWERK => 51,
            CLS_HERO_LIFESTEALER => 54,
            CLS_HERO_RUBICK => 86,
            CLS_HERO_CHEN => 66,
            CLS_HERO_DOOM => 69,
            CLS_HERO_NYX => 88,
            CLS_HERO_SHREDDER => 98,
            CLS_HERO_EARTH_SPIRIT => 107,
            CLS_HERO_ORACLE => 111,
            CLS_HERO_MONKEY_KING => 114,
            CLS_HERO_LARGO => 155,
            _ => 1,
        }
    }

    pub fn build(self) -> Vec<u8> {
        let (send_tables, class_info) = build_schema();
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
        let mut mod_blobs: Vec<Vec<u8>> = self.modifiers.iter().map(ModSpec::encode).collect();
        mod_blobs.extend(self.raw_modifiers);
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

        let gr_fields: Vec<FieldWrite> = vec![
            (&[0], Val::Bool(true)),
            (&[0, 0], Val::I32(5)),
            (&[0, 1], Val::Bool(self.start_paused)),
            (&[0, 2], Val::I32(0)),
            (&[0, 3], Val::I32(0)),
            (&[0, 4], Val::F32(self.game_start_time)),
            (&[0, 5], Val::F32(0.0)),
            (&[0, 6], Val::I32(0)),
            (&[0, 7], Val::U64(99)),
        ];
        let rad_h = Handle::new(self.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(self.dire_hero.idx, 1).raw();
        let mut pr_fields: Vec<FieldWrite> = vec![
            (&[0, 0, 0], Val::I32(TEAM_RADIANT)),
            (&[0, 0, 1], Val::I32(2)),
            (&[0, 1, 0], Val::I32(TEAM_DIRE)),
            (&[0, 1, 1], Val::I32(2)),
            (
                &[1, 0, 0],
                Val::I32(Self::valve_hero_id(self.rad_hero.class_id)),
            ),
            (&[1, 0, 1], Val::U32(rad_h)),
            (&[1, 0, 2], Val::I32(0)),
            (&[1, 0, 3], Val::I32(self.rad_hero.level)),
            (&[1, 0, 4], Val::I32(0)),
            (
                &[1, 1, 0],
                Val::I32(Self::valve_hero_id(self.dire_hero.class_id)),
            ),
            (&[1, 1, 1], Val::U32(dire_h)),
            (&[1, 1, 2], Val::I32(0)),
            (&[1, 1, 3], Val::I32(self.dire_hero.level)),
            (&[1, 1, 4], Val::I32(0)),
        ];
        if let Some(ally) = &self.dire_ally {
            let ally_h = Handle::new(ally.idx, 1).raw();
            pr_fields.extend_from_slice(&[
                (&[0, 2, 0], Val::I32(TEAM_DIRE)),
                (&[0, 2, 1], Val::I32(2)),
                (&[1, 2, 0], Val::I32(Self::valve_hero_id(ally.class_id))),
                (&[1, 2, 1], Val::U32(ally_h)),
                (&[1, 2, 2], Val::I32(1)),
                (&[1, 2, 3], Val::I32(ally.level)),
                (&[1, 2, 4], Val::I32(0)),
            ]);
            pr_fields.sort_by_key(|(path, _)| *path);
        }

        let mut vis = [0u64; 16];
        for idx in 10u32..120u32 {
            vis[(idx / 64) as usize] |= 1u64 << (idx % 64);
        }
        let rad_data_fields: Vec<FieldWrite> = vec![
            (&[0, 0], Val::U64(!0u64)),
            (&[0, 1], Val::U64(!0u64)),
            (&[1, 0], Val::U64(vis[0])),
            (&[1, 1], Val::U64(vis[1])),
            (&[2, 0, 0], Val::I32(self.rad_gold.0)),
            (&[2, 0, 1], Val::I32(self.rad_gold.1)),
            (&[2, 0, 2], Val::I32(self.rad_gold.2)),
        ];
        let dire_data_fields: Vec<FieldWrite> = vec![
            (&[0, 0], Val::U64(!0u64)),
            (&[0, 1], Val::U64(!0u64)),
            (&[1, 0], Val::U64(vis[0])),
            (&[1, 1], Val::U64(vis[1])),
            (&[2, 0, 0], Val::I32(self.dire_gold.0)),
            (&[2, 0, 1], Val::I32(self.dire_gold.1)),
            (&[2, 0, 2], Val::I32(self.dire_gold.2)),
        ];
        let ctrl0: Vec<FieldWrite> = vec![(&[0], Val::I32(TEAM_RADIANT)), (&[1], Val::U32(0))];
        let ctrl1: Vec<FieldWrite> = vec![(&[0], Val::I32(TEAM_DIRE)), (&[1], Val::U32(2))];

        let mut creates: Vec<(u32, u32, Vec<FieldWrite>)> = vec![
            (1, CLS_GAMERULES, gr_fields),
            (2, CLS_PLAYER_RESOURCE, pr_fields),
            (3, CLS_DATA_RADIANT, rad_data_fields),
            (4, CLS_DATA_DIRE, dire_data_fields),
            (5, CLS_PLAYER_CONTROLLER, ctrl0),
            (6, CLS_PLAYER_CONTROLLER, ctrl1),
            (
                self.rad_hero.idx,
                self.rad_hero.class_id,
                self.rad_hero.fields(),
            ),
            (
                self.dire_hero.idx,
                self.dire_hero.class_id,
                self.dire_hero.fields(),
            ),
        ];
        if let Some(ally) = &self.dire_ally {
            creates.push((ally.idx, ally.class_id, ally.fields()));
        }
        for h in &self.extra_heroes {
            creates.push((h.idx, h.class_id, h.fields()));
        }
        for n in &self.npcs {
            creates.push((n.idx, n.class_id, n.fields()));
        }
        for a in &self.abilities {
            creates.push((a.idx, CLS_ABILITY, a.fields()));
        }
        for it in &self.items {
            creates.push((it.idx, CLS_ITEM, it.fields()));
        }
        creates.sort_by_key(|(idx, _, _)| *idx);

        let ops: Vec<(u32, EntityOp<'_>)> = creates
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
        let pe1 = encode_packet_entities(&ops, false);
        let nt1 = pb_msg(&[pb_varint(1, u64::from(self.base_server_tick))]);
        let mut t1_msgs: Vec<(u32, &[u8])> = vec![(NET_TICK, &nt1), (SVC_PACKET_ENTITIES, &pe1)];
        for (k, p) in &self.tick1_msgs {
            t1_msgs.push((*k, p.as_slice()));
        }
        let pkt1 = packet_payload(&t1_msgs);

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
        if self.extra_ticks.is_empty() {
            last_srv = self.base_server_tick + 2;
            let nt2 = pb_msg(&[pb_varint(1, u64::from(last_srv))]);
            let pkt2 = packet_payload(&[(NET_TICK, &nt2)]);
            dem.extend(dem_frame(DEM_PACKET, demo_tick, &pkt2));
            demo_tick += 2;
        } else {
            for extra in self.extra_ticks {
                last_srv = extra.server_tick;
                let nt = pb_msg(&[pb_varint(1, u64::from(extra.server_tick))]);
                let mut sorted = extra.ops;
                sorted.sort_by_key(|op| match op {
                    DeltaEnt::Create(i, _, _)
                    | DeltaEnt::CreateWithSerial(i, _, _, _)
                    | DeltaEnt::Update(i, _)
                    | DeltaEnt::Leave(i)
                    | DeltaEnt::Delete(i) => *i,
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
                        DeltaEnt::CreateWithSerial(i, cls, serial, vals) => (
                            *i,
                            EntityOp::Create {
                                class: *cls,
                                serial: *serial,
                                values: vals.as_slice(),
                            },
                        ),
                        DeltaEnt::Update(i, vals) => (
                            *i,
                            EntityOp::Update {
                                values: vals.as_slice(),
                            },
                        ),
                        DeltaEnt::Leave(i) => (*i, EntityOp::Leave),
                        DeltaEnt::Delete(i) => (*i, EntityOp::Delete),
                    })
                    .collect();
                let pe = (!eops.is_empty()).then(|| encode_packet_entities(&eops, true));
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

pub fn encode_combat_log_ability(
    attacker_name: u32,
    target_name: Option<u32>,
    inflictor_name: u32,
    attacker_team: u32,
    is_attacker_illusion: bool,
    timestamp: f32,
) -> Vec<u8> {
    let mut parts = vec![
        pb_varint(1, 5), // DOTA_COMBATLOG_ABILITY
        pb_varint(4, u64::from(attacker_name)),
        pb_varint(6, u64::from(inflictor_name)),
        pb_varint(7, u64::from(is_attacker_illusion)),
        pb_varint(8, 1),
        pb_f32(15, timestamp),
        pb_varint(20, 4), // ability_level
        pb_varint(28, u64::from(attacker_team)),
    ];
    if let Some(t) = target_name {
        parts.push(pb_varint(2, u64::from(t)));
    }
    pb_msg(&parts)
}

pub fn encode_order_cast_pos(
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

pub struct DecodedReplay {
    pub snapshots: Vec<WorldView>,
    pub team_snapshots: [Vec<WorldView>; 2],
    pub order_verdicts: [Vec<(SlotOrder, Verdict)>; 2],
    pub events: Vec<(u32, Vec<EventKind>)>,
    pub side_facts: Vec<SideFacts>,
    pub pauses: Vec<(u32, PauseView)>,
    pub records: Vec<ReplayRecord>,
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

pub fn convert_and_validate(dem_bytes: Vec<u8>) -> DecodedReplay {
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "dotaoss-parity-test-{}-{seq}.drp",
        std::process::id()
    ));
    let guard = TempDrp(path);
    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    convert_reader(Cursor::new(dem_bytes), &guard.0, &opts)
        .expect("synthetic demo must convert cleanly");

    let mut unpacked = UnpackedReplay::new(File::open(&guard.0).expect("open drp"));
    let mut reader = FrameReader::new();
    let mut chunk = vec![0u8; 64 * 1024];

    let mut full_session: Option<ClientSession> = None;
    let mut projectors = [
        SideProjector::for_replay(Team::Radiant),
        SideProjector::for_replay(Team::Dire),
    ];
    let mut team_sessions: Option<[ClientSession; 2]> = None;

    let mut snapshots: Vec<WorldView> = Vec::new();
    let mut team_snapshots: [Vec<WorldView>; 2] = [Vec::new(), Vec::new()];
    let mut order_verdicts = [Vec::new(), Vec::new()];
    let mut events = Vec::new();
    let mut side_facts = Vec::new();
    let mut pauses = Vec::new();
    let mut records = Vec::new();

    let mut join = dotaoss_replay::keyframes::JoinSkip::default();
    loop {
        let Some(record) = reader.next_message::<ReplayRecord>().expect("decode") else {
            let limit = chunk.len().min(reader.remaining_room());
            let n = unpacked.read(&mut chunk[..limit]).expect("decompress");
            if n == 0 {
                break;
            }
            reader.push(&chunk[..n]).expect("push");
            continue;
        };
        if !join.admits(&record) {
            continue;
        }
        records.push(record.clone());

        for (side, projector) in projectors.iter_mut().enumerate() {
            let Some(message) = projector.project_record(&record) else {
                continue;
            };
            let Some(sessions) = team_sessions.as_mut() else {
                continue;
            };
            let session = &mut sessions[side];
            match &message {
                ServerMsg::Tick(record) => {
                    if team_snapshots[side]
                        .last()
                        .is_none_or(|prev| prev.tick != record.tick)
                    {
                        team_snapshots[side].push(record.view.clone());
                    }
                }
                ServerMsg::Orders { orders, .. } => {
                    if let Some(facts) = session.admission_facts() {
                        order_verdicts[side].extend(
                            orders
                                .iter()
                                .filter(|order| Some(order.slot) == session.slot())
                                .map(|order| {
                                    let verdict = match &order.order {
                                        dotaoss_proto::RecordedOrder::Unit {
                                            unit,
                                            order: unit_order,
                                            queue,
                                        } => facts.admit(*unit, *unit_order, *queue),
                                        dotaoss_proto::RecordedOrder::Seat(seat_order) => {
                                            facts.admit_seat(*seat_order)
                                        }
                                        dotaoss_proto::RecordedOrder::Cheat { .. } => {
                                            Verdict::Legal
                                        }
                                    };
                                    (order.clone(), verdict)
                                }),
                        );
                    }
                }
                _ => {}
            }
            session
                .ingest(message, &mut ())
                .expect("team ClientSession must validate");
        }

        match record {
            ReplayRecord::SideFacts(facts) => side_facts.push(facts),
            ReplayRecord::Msg(msg) => {
                if let ServerMsg::MatchStart { ref info } = msg {
                    let st = MatchStatic::new(info).expect("MatchStatic");
                    let dire_slot = st
                        .roster()
                        .iter()
                        .find(|p| p.team == Team::Dire)
                        .expect("dire pick")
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
                        .expect("rad seat session"),
                        ClientSession::seat(st, dire_slot, None, SessionOptions::default())
                            .expect("dire seat session"),
                    ]);
                } else if let Some(s) = full_session.as_mut() {
                    s.ingest(msg.clone(), &mut ())
                        .expect("full ClientSession must validate");
                }
                if let ServerMsg::Spectate(record) = msg {
                    let same_tick_pause = record.view.pause.is_some()
                        && snapshots
                            .last()
                            .is_some_and(|prev| prev.tick == record.tick);
                    if let Some(pause) = record.view.pause {
                        pauses.push((record.tick.index(), pause));
                    }
                    if !same_tick_pause {
                        snapshots.push(record.view);
                        events.push((record.tick.index(), record.events));
                    }
                }
            }
            _ => {}
        }
    }

    DecodedReplay {
        snapshots,
        team_snapshots,
        order_verdicts,
        events,
        side_facts,
        pauses,
        records,
    }
}
