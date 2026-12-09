//! Deterministic synthetic `.dem` -> `.brp` tests for cosmetic/dummy additive filtering,
//! summon/ward classification & templates, Meat Hook tethers, hero control-modifier
//! attribution, extended forced movement, and illusion/dying-caster ability casts.

#![forbid(unsafe_code)]

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use bota_brp_from_dem::{ConvertOptions, convert_reader};
use bota_client_core::{ClientSession, MatchStatic, SessionOptions};
use bota_proto::{
    AbilityId, EffectId, EventKind, ForcedPhase, FrameReader, HeroId, Inflictor, ReplayRecord,
    ServerMsg, SlotId, StatusFlags, Team, UnitKind, UnitTemplateId, WorldView,
};
use bota_replay::project::TeamProjector;
use bota_replay::reader::UnpackedReplay;
use dotadem::{FieldOp, Handle};

const DEM_STOP: u32 = 0;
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

const MAX_CLASSES: i32 = 17;
const CLASS_ID_BITS: u32 = 5;

const CLS_GAMERULES: u32 = 0;
const CLS_PLAYER_RESOURCE: u32 = 1;
const CLS_DATA_RADIANT: u32 = 2;
const CLS_DATA_DIRE: u32 = 3;
const CLS_PLAYER_CONTROLLER: u32 = 4;
const CLS_ABILITY: u32 = 5;
const CLS_ADDITIVE: u32 = 6;
const CLS_POOGIE: u32 = 7;
const CLS_CLINKZ_SKELETON: u32 = 8;
const CLS_TECHIES_MINE: u32 = 9;
const CLS_HERO_PUDGE: u32 = 10;
const CLS_HERO_SVEN: u32 = 11;
const CLS_HERO_VENGEFUL: u32 = 12;
const CLS_HERO_PL: u32 = 13;
const CLS_HERO_EARTH_SPIRIT: u32 = 14;
const CLS_HERO_MONKEY_KING: u32 = 15;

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

fn create_string_table(name: &str, entries: &[(&str, Option<&[u8]>)]) -> Vec<u8> {
    let data = encode_st_entries(entries);
    pb_msg(&[
        pb_text(1, name),
        pb_varint(2, entries.len() as u64),
        pb_bytes(7, &data),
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

fn update_string_table(table_id: i32, entries: &[(u32, &str, Option<&[u8]>)]) -> Vec<u8> {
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
        "CDOTAGamerulesProxy",
        &[("CDOTAGamerules*", "m_pGameRules", Some("CDOTAGamerules"))],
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
            ("int32", "m_iKills", None),
            ("int32", "m_iLevel", None),
            ("int32", "m_iDeaths", None),
        ],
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
    sb.serializer(
        "CDOTA_DataRadiant",
        &[("uint64[16]", "m_iWorldTreeState", None)],
    );
    sb.serializer(
        "CDOTA_DataDire",
        &[("uint64[16]", "m_iWorldTreeState", None)],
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
        ("CHandle< CBaseEntity >", "m_hOwnerEntity", None),
        ("PlayerID_t", "m_nPlayerOwnerID", None),
    ];

    for cname in [
        "CDOTA_BaseNPC_Additive",
        "CDOTA_Unit_Poogie",
        "CDOTA_BaseNPC_Clinkz_Skeleton_Army",
        "CDOTA_NPC_TechiesMines",
    ] {
        sb.serializer(cname, npc_fields);
    }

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
        ("PlayerID_t", "m_nPlayerOwnerID", None),
        ("CHandle< CDOTABaseAbility >[8]", "m_vecAbilities", None),
        (
            "CHandle< CBaseEntity >",
            "m_hReplicatingOtherHeroModel",
            None,
        ),
    ];

    let classes: &[(u32, &'static str)] = &[
        (CLS_GAMERULES, "CDOTAGamerulesProxy"),
        (CLS_PLAYER_RESOURCE, "CDOTA_PlayerResource"),
        (CLS_DATA_RADIANT, "CDOTA_DataRadiant"),
        (CLS_DATA_DIRE, "CDOTA_DataDire"),
        (CLS_PLAYER_CONTROLLER, "CDOTAPlayerController"),
        (CLS_ABILITY, "CDOTABaseAbility"),
        (CLS_ADDITIVE, "CDOTA_BaseNPC_Additive"),
        (CLS_POOGIE, "CDOTA_Unit_Poogie"),
        (CLS_CLINKZ_SKELETON, "CDOTA_BaseNPC_Clinkz_Skeleton_Army"),
        (CLS_TECHIES_MINE, "CDOTA_NPC_TechiesMines"),
        (CLS_HERO_PUDGE, "CDOTA_Unit_Hero_Pudge"),
        (CLS_HERO_SVEN, "CDOTA_Unit_Hero_Sven"),
        (CLS_HERO_VENGEFUL, "CDOTA_Unit_Hero_VengefulSpirit"),
        (CLS_HERO_PL, "CDOTA_Unit_Hero_PhantomLancer"),
        (CLS_HERO_EARTH_SPIRIT, "CDOTA_Unit_Hero_EarthSpirit"),
        (CLS_HERO_MONKEY_KING, "CDOTA_Unit_Hero_MonkeyKing"),
    ];
    for &(cid, cname) in classes {
        if cid >= CLS_HERO_PUDGE {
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
fn s2_pos(x: f32, y: f32) -> (u32, u32, f32, f32) {
    let cx = ((x + 16384.0) / 128.0).floor() as i32;
    let cy = ((y + 16384.0) / 128.0).floor() as i32;
    let vx = (x + 16384.0) - (cx as f32) * 128.0;
    let vy = (y + 16384.0) - (cy as f32) * 128.0;
    (cx.max(0) as u32, cy.max(0) as u32, vx, vy)
}

fn pos_updates(x: f32, y: f32) -> Vec<FieldWrite> {
    let (cx, cy, vx, vy) = s2_pos(x, y);
    vec![
        (&[0, 0], Val::U32(cx)),
        (&[0, 1], Val::U32(cy)),
        (&[0, 2], Val::F32(vx)),
        (&[0, 3], Val::F32(vy)),
    ]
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
}

impl ModSpec {
    fn encode(&self) -> Vec<u8> {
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

struct HeroSpec {
    idx: u32,
    class_id: u32,
    team: i32,
    player_id: u32,
    pos: (f32, f32),
    hp: i32,
    max_hp: i32,
    level: i32,
    state64: u64,
    life_state: i32,
    respawn_time: f32,
    abilities: Vec<u32>,
    replicating: Option<u32>,
}

impl HeroSpec {
    fn new(idx: u32, class_id: u32, team: i32, player_id: u32) -> Self {
        Self {
            idx,
            class_id,
            team,
            player_id,
            pos: (0.0, 0.0),
            hp: 1000,
            max_hp: 1000,
            level: 10,
            state64: 0,
            life_state: 0,
            respawn_time: 0.0,
            abilities: Vec::new(),
            replicating: None,
        }
    }

    fn fields(&self) -> Vec<FieldWrite> {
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
            (&[8], Val::F32(500.0)),
            (&[9], Val::F32(500.0)),
            (&[10], Val::I32(310)),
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
            (&[21], Val::U32(self.player_id << 1)),
        ];
        const AB_PATHS: [&[u16]; 8] = [
            &[22, 0],
            &[22, 1],
            &[22, 2],
            &[22, 3],
            &[22, 4],
            &[22, 5],
            &[22, 6],
            &[22, 7],
        ];
        for (slot, &h) in self.abilities.iter().take(8).enumerate() {
            out.push((AB_PATHS[slot], Val::U32(h)));
        }
        if let Some(rep) = self.replicating {
            out.push((&[23], Val::U32(rep)));
        }
        out
    }
}

struct NpcSpec {
    idx: u32,
    class_id: u32,
    team: i32,
    pos: (f32, f32),
    hp: i32,
    max_hp: i32,
    name_idx: Option<i32>,
    unit_name_idx: i32,
    owner_handle: u32,
    player_id: u32,
}

impl NpcSpec {
    fn fields(&self) -> Vec<FieldWrite> {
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
            (&[2], Val::I32(self.unit_name_idx)),
            (&[3], Val::I32(self.team)),
            (&[4], Val::U64(0)),
            (&[5], Val::I32(0)),
            (&[6], Val::I32(self.hp)),
            (&[7], Val::I32(self.max_hp)),
            (&[8], Val::I32(300)),
            (&[9], Val::U32(self.owner_handle)),
            (&[10], Val::U32(self.player_id << 1)),
        ]);
        out
    }
}

#[allow(dead_code)]
enum DeltaEnt {
    Create(u32, u32, Vec<FieldWrite>),
    Update(u32, Vec<FieldWrite>),
    Delete(u32),
}

struct ExtraTick {
    server_tick: u32,
    ops: Vec<DeltaEnt>,
    msgs: Vec<(u32, Vec<u8>)>,
}

struct SyntheticMatch {
    base_server_tick: u32,
    rad_hero: HeroSpec,
    dire_hero: HeroSpec,
    extra_heroes: Vec<HeroSpec>,
    npcs: Vec<NpcSpec>,
    abilities: Vec<(u32, i32, i32)>,
    entity_names: Vec<&'static str>,
    unit_names: Vec<&'static str>,
    modifier_names: Vec<&'static str>,
    combat_log_names: Vec<&'static str>,
    modifiers: Vec<ModSpec>,
    tick1_msgs: Vec<(u32, Vec<u8>)>,
    extra_ticks: Vec<ExtraTick>,
}

impl SyntheticMatch {
    fn new(rad_class: u32, dire_class: u32) -> Self {
        Self {
            base_server_tick: 3000,
            rad_hero: HeroSpec::new(10, rad_class, TEAM_RADIANT, 0),
            dire_hero: HeroSpec::new(11, dire_class, TEAM_DIRE, 1),
            extra_heroes: Vec::new(),
            npcs: Vec::new(),
            abilities: Vec::new(),
            entity_names: Vec::new(),
            unit_names: Vec::new(),
            modifier_names: Vec::new(),
            combat_log_names: Vec::new(),
            modifiers: Vec::new(),
            tick1_msgs: Vec::new(),
            extra_ticks: Vec::new(),
        }
    }

    fn add_entity_name(&mut self, name: &'static str) -> i32 {
        let idx = self.entity_names.len() as i32;
        self.entity_names.push(name);
        idx
    }

    fn add_unit_name(&mut self, name: &'static str) -> i32 {
        let idx = self.unit_names.len() as i32;
        self.unit_names.push(name);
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

    fn valve_hero_id(class_id: u32) -> i32 {
        match class_id {
            CLS_HERO_PUDGE => 14,
            CLS_HERO_SVEN => 18,
            CLS_HERO_VENGEFUL => 20,
            CLS_HERO_PL => 12,
            CLS_HERO_EARTH_SPIRIT => 107,
            CLS_HERO_MONKEY_KING => 114,
            _ => 14,
        }
    }

    fn build(self) -> Vec<u8> {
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
        let mod_blobs: Vec<Vec<u8>> = self.modifiers.iter().map(ModSpec::encode).collect();
        let mod_keys: Vec<String> = (0..mod_blobs.len()).map(|i| format!("{i}")).collect();
        let active_pairs: Vec<(&str, Option<&[u8]>)> = mod_keys
            .iter()
            .zip(&mod_blobs)
            .map(|(k, b)| (k.as_str(), Some(b.as_slice())))
            .collect();
        // Table IDs: 0=instancebaseline, 1=EntityNames, 2=UnitNames, 3=ModifierNames, 4=CombatLogNames, 5=ActiveModifiers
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
            (&[0, 1], Val::Bool(false)),
            (&[0, 2], Val::I32(0)),
            (&[0, 3], Val::F32(90.0)),
            (&[0, 4], Val::F32(0.0)),
            (&[0, 5], Val::I32(0)),
            (&[0, 6], Val::U64(99)),
        ];
        let rad_h = Handle::new(self.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(self.dire_hero.idx, 1).raw();
        let pr_fields: Vec<FieldWrite> = vec![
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
        let vis_mask = !0u64;
        let vis_fields: Vec<FieldWrite> =
            vec![(&[0, 0], Val::U64(vis_mask)), (&[0, 1], Val::U64(vis_mask))];
        let ctrl0: Vec<FieldWrite> = vec![(&[0], Val::I32(TEAM_RADIANT)), (&[1], Val::U32(0))];
        let ctrl1: Vec<FieldWrite> = vec![(&[0], Val::I32(TEAM_DIRE)), (&[1], Val::U32(2))];

        let mut creates: Vec<(u32, u32, Vec<FieldWrite>)> = vec![
            (1, CLS_GAMERULES, gr_fields),
            (2, CLS_PLAYER_RESOURCE, pr_fields),
            (3, CLS_DATA_RADIANT, vis_fields.clone()),
            (4, CLS_DATA_DIRE, vis_fields),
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
        for h in &self.extra_heroes {
            creates.push((h.idx, h.class_id, h.fields()));
        }
        for n in &self.npcs {
            creates.push((n.idx, n.class_id, n.fields()));
        }
        for &(idx, ni, lvl) in &self.abilities {
            creates.push((
                idx,
                CLS_ABILITY,
                vec![
                    (&[0], Val::Bool(true)),
                    (&[0, 0], Val::I32(ni)),
                    (&[1], Val::I32(lvl)),
                    (&[2], Val::F32(0.0)),
                    (&[3], Val::I32(110)),
                    (&[4], Val::Bool(false)),
                ],
            ));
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
        dem.extend_from_slice(b"PBDEMS2 ");
        dem.extend_from_slice(&[0u8; 8]);
        dem.extend(dem_frame(DEM_SIGNON_PACKET, NO_TICK, &signon));
        dem.extend(dem_frame(DEM_SEND_TABLES, NO_TICK, &send_tables));
        dem.extend(dem_frame(DEM_CLASS_INFO, NO_TICK, &class_info));
        dem.extend(dem_frame(DEM_SYNC_TICK, 0, &[]));
        dem.extend(dem_frame(DEM_PACKET, 1, &pkt1));

        let mut demo_tick = 3u32;
        let mut last_srv = self.base_server_tick;
        for extra in self.extra_ticks {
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
        let nt_end = pb_msg(&[pb_varint(1, u64::from(last_srv + 2))]);
        let end_pkt = packet_payload(&[(NET_TICK, &nt_end)]);
        dem.extend(dem_frame(DEM_PACKET, demo_tick, &end_pkt));
        dem.extend(dem_frame(DEM_STOP, demo_tick + 2, &[]));
        dem
    }
}

fn encode_combat_log_ability(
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

fn encode_order_cast_pos(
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
struct DecodedReplay {
    snapshots: Vec<WorldView>,
    events: Vec<(u32, Vec<EventKind>)>,
}

struct TempBrp(PathBuf);
impl Drop for TempBrp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn convert_and_validate(dem_bytes: Vec<u8>) -> DecodedReplay {
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("bota-parity-r3-{}-{seq}.brp", std::process::id()));
    let guard = TempBrp(path);
    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    convert_reader(Cursor::new(dem_bytes), &guard.0, &opts)
        .expect("synthetic demo must convert cleanly");

    let mut unpacked = UnpackedReplay::new(File::open(&guard.0).expect("open brp"));
    let mut reader = FrameReader::new();
    let mut chunk = vec![0u8; 64 * 1024];

    let mut full_session: Option<ClientSession> = None;
    let mut rad_proj = TeamProjector::new(Team::Radiant);
    let mut dire_proj = TeamProjector::new(Team::Dire);
    let mut team_sessions: Option<[ClientSession; 2]> = None;

    let mut snapshots = Vec::new();
    let mut events = Vec::new();

    loop {
        let Some(record) = reader.next_message::<ReplayRecord>().expect("decode") else {
            let n = unpacked.read(&mut chunk).expect("decompress");
            if n == 0 {
                break;
            }
            reader.push(&chunk[..n]);
            continue;
        };
        if let Some(proj_r) = rad_proj.project_record(&record)
            && let Some(ts) = team_sessions.as_mut()
        {
            ts[0]
                .ingest(proj_r, &mut ())
                .expect("Radiant ClientSession");
        }
        if let Some(proj_d) = dire_proj.project_record(&record)
            && let Some(ts) = team_sessions.as_mut()
        {
            ts[1].ingest(proj_d, &mut ()).expect("Dire ClientSession");
        }
        if let ReplayRecord::Msg(msg) = record {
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
                    ClientSession::seat(st.clone(), SlotId(0), None, SessionOptions::default())
                        .expect("rad seat"),
                    ClientSession::seat(st, dire_slot, None, SessionOptions::default())
                        .expect("dire seat"),
                ]);
            } else if let Some(s) = full_session.as_mut() {
                s.ingest(msg.clone(), &mut ()).expect("full ClientSession");
            }
            match msg {
                ServerMsg::Snapshot { view } => snapshots.push(view),
                ServerMsg::Events { tick, events: evs } => events.push((tick, evs)),
                _ => {}
            }
        }
    }

    DecodedReplay { snapshots, events }
}

#[test]
fn non_combat_additives_and_cosmetic_pets_are_excluded_from_units() {
    let mut m = SyntheticMatch::new(CLS_HERO_PUDGE, CLS_HERO_SVEN);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (400.0, 0.0);
    let pudge_h = Handle::new(10, 1).raw();
    let en_add = m.add_entity_name("npc_dota_base_additive");
    let en_poogie = m.add_entity_name("npc_dota_poogie");
    let u_slark = m.add_unit_name("npc_dota_slark_visual");
    let u_vis = m.add_unit_name("npc_dota_invisible_vision_source");
    let u_troll = m.add_unit_name("npc_dota_troll_warlord_axe");
    let u_bm = m.add_unit_name("npc_dota_beastmaster_axe");
    let u_cog = m.add_unit_name("npc_dota_rattletrap_cog");
    let u_poogie = m.add_unit_name("npc_dota_poogie");

    for (idx, cls, en, un, hp) in [
        (50, CLS_ADDITIVE, en_add, u_slark, 100),
        (51, CLS_ADDITIVE, en_add, u_vis, 150),
        (52, CLS_ADDITIVE, en_add, u_troll, 100),
        (53, CLS_ADDITIVE, en_add, u_bm, 100),
        (54, CLS_ADDITIVE, en_add, u_cog, 8),
        (55, CLS_POOGIE, en_poogie, u_poogie, 150),
    ] {
        m.npcs.push(NpcSpec {
            idx,
            class_id: cls,
            team: TEAM_RADIANT,
            pos: (50.0 + idx as f32, 0.0),
            hp,
            max_hp: hp,
            name_idx: Some(en),
            unit_name_idx: un,
            owner_handle: pudge_h,
            player_id: 0,
        });
    }
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![],
    });
    let res = convert_and_validate(m.build());
    let snap = res.snapshots.last().expect("snapshot");
    let non_heroes: Vec<_> = snap
        .units
        .iter()
        .filter(|u| u.kind != UnitKind::Hero)
        .collect();
    assert_eq!(
        non_heroes.len(),
        1,
        "only genuine combat additive (cog) must appear, got: {non_heroes:?}"
    );
    assert_eq!(non_heroes[0].kind, UnitKind::WardCombat);
    assert_eq!(
        non_heroes[0].template,
        UnitTemplateId::of_key("npc_dota_rattletrap_cog")
    );
}

#[test]
fn clinkz_skeleton_army_classifies_as_ward_combat_and_techies_mines_have_templates() {
    let mut m = SyntheticMatch::new(CLS_HERO_PUDGE, CLS_HERO_SVEN);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (400.0, 0.0);
    let pudge_h = Handle::new(10, 1).raw();
    let en_skel = m.add_entity_name("npc_dota_clinkz_skeleton_archer");
    let en_mine = m.add_entity_name("npc_dota_techies_mines");
    let u_skel = m.add_unit_name("npc_dota_clinkz_skeleton_archer");
    let u_remote = m.add_unit_name("npc_dota_techies_remote_mine");
    let u_innate = m.add_unit_name("npc_dota_techies_innate_mine");
    m.npcs.push(NpcSpec {
        idx: 60,
        class_id: CLS_CLINKZ_SKELETON,
        team: TEAM_RADIANT,
        pos: (100.0, 0.0),
        hp: 8,
        max_hp: 8,
        name_idx: Some(en_skel),
        unit_name_idx: u_skel,
        owner_handle: pudge_h,
        player_id: 0,
    });
    m.npcs.push(NpcSpec {
        idx: 61,
        class_id: CLS_TECHIES_MINE,
        team: TEAM_RADIANT,
        pos: (150.0, 0.0),
        hp: 200,
        max_hp: 200,
        name_idx: Some(en_mine),
        unit_name_idx: u_remote,
        owner_handle: pudge_h,
        player_id: 0,
    });
    m.npcs.push(NpcSpec {
        idx: 62,
        class_id: CLS_TECHIES_MINE,
        team: TEAM_RADIANT,
        pos: (200.0, 0.0),
        hp: 12,
        max_hp: 12,
        name_idx: Some(en_mine),
        unit_name_idx: u_innate,
        owner_handle: pudge_h,
        player_id: 0,
    });
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![],
    });
    let res = convert_and_validate(m.build());
    let snap = res.snapshots.last().expect("snapshot");
    let skel = snap
        .units
        .iter()
        .find(|u| u.max_hp == 8)
        .expect("skeleton archer");
    assert_eq!(skel.kind, UnitKind::WardCombat);
    assert_eq!(
        skel.template,
        UnitTemplateId::of_key("npc_dota_clinkz_skeleton_archer")
    );
    let land_mine_tpl = UnitTemplateId::of_key("npc_dota_techies_land_mine");
    for hp in [200, 12] {
        let mine = snap
            .units
            .iter()
            .find(|u| u.max_hp == hp)
            .unwrap_or_else(|| panic!("techies mine hp={hp}"));
        assert_eq!(mine.kind, UnitKind::WardCombat);
        assert_eq!(mine.template, land_mine_tpl);
    }
}

#[test]
fn pudge_meat_hook_emits_world_tethers_for_outbound_and_caught_return() {
    let mut m = SyntheticMatch::new(CLS_HERO_PUDGE, CLS_HERO_SVEN);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (600.0, 0.0);
    let hook_ab_en = m.add_entity_name("pudge_meat_hook");
    let hook_ab_h = Handle::new(20, 1).raw();
    m.abilities.push((20, hook_ab_en, 4));
    m.rad_hero.abilities.push(hook_ab_h);

    let cl_pudge = m.add_combat_log_name("npc_dota_hero_pudge");
    let cl_hook = m.add_combat_log_name("pudge_meat_hook");
    let mod_hook = m.add_modifier_name("modifier_pudge_meat_hook");
    let pudge_h = Handle::new(10, 1).raw();
    let sven_h = Handle::new(11, 1).raw();

    // Tick 3002: cast order + combat log pudge_meat_hook
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_cast_pos(5, 10, 20, 600.0, 0.0),
            ),
            (
                DOTA_UM_COMBAT_LOG_DATA_HLTV,
                encode_combat_log_ability(
                    cl_pudge,
                    None,
                    cl_hook,
                    TEAM_RADIANT as u32,
                    false,
                    100.07,
                ),
            ),
        ],
    });
    // Tick 3004: outbound flight
    m.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![],
        msgs: vec![],
    });
    // Tick 3006: Sven caught via modifier_pudge_meat_hook in ActiveModifiers (table 5)
    let caught_blob = ModSpec {
        parent_handle: sven_h,
        index: 0,
        serial_num: 1,
        modifier_class: mod_hook,
        ability_level: 4,
        creation_time: 100.2,
        duration: 2.0,
        caster_handle: Some(pudge_h),
        ability_handle: Some(hook_ab_h),
    }
    .encode();
    m.extra_ticks.push(ExtraTick {
        server_tick: 3006,
        ops: vec![],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(5, &[(0, "0", Some(&caught_blob))]),
        )],
    });
    // Tick 3008: Sven dragged halfway back
    m.extra_ticks.push(ExtraTick {
        server_tick: 3008,
        ops: vec![DeltaEnt::Update(11, pos_updates(300.0, 0.0))],
        msgs: vec![],
    });
    // Tick 3010: modifier ends -> hook finishes
    m.extra_ticks.push(ExtraTick {
        server_tick: 3010,
        ops: vec![],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(5, &[(0, "0", None)]),
        )],
    });

    let res = convert_and_validate(m.build());
    let saw_outbound = res.snapshots.iter().any(|v| {
        v.tethers.iter().any(|t| {
            t.inflictor == Inflictor::Ability(AbilityId::MEAT_HOOK)
                && t.head.is_some_and(|h| !h.returning && h.caught.is_none())
                && !t.spans.is_empty()
        })
    });
    let saw_caught_return = res.snapshots.iter().any(|v| {
        let sven_id = v
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::SVEN))
            .map(|u| u.id);
        v.tethers.iter().any(|t| {
            t.inflictor == Inflictor::Ability(AbilityId::MEAT_HOOK)
                && t.head
                    .is_some_and(|h| h.returning && h.caught.is_some() && h.caught == sven_id)
        })
    });
    assert!(saw_outbound, "must emit outbound Meat Hook TetherView");
    assert!(
        saw_caught_return,
        "must emit returning Meat Hook TetherView with caught=Some(sven)"
    );
    assert!(
        res.snapshots.last().unwrap().tethers.is_empty(),
        "tether must clear after caught drag ends"
    );
}

#[test]
fn hero_self_control_modifiers_populate_effective_controls() {
    let mut m = SyntheticMatch::new(CLS_HERO_PL, CLS_HERO_EARTH_SPIRIT);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (300.0, 0.0);
    // Source 2 unit_state bits: 0=ROOTED, 1=DISARMED, 5=STUNNED
    m.rad_hero.state64 = (1 << 5) | (1 << 1);
    m.dire_hero.state64 = (1 << 0) | (1 << 1) | (1 << 3);
    let pl_h = Handle::new(10, 1).raw();
    let es_h = Handle::new(11, 1).raw();
    let m_doppel = m.add_modifier_name("modifier_phantom_lancer_doppelwalk_phase");
    let m_trample = m.add_modifier_name("modifier_primal_beast_trample");
    let m_rb = m.add_modifier_name("modifier_earth_spirit_rolling_boulder_caster");
    let m_clone = m.add_modifier_name("modifier_crystal_maiden_crystal_clone_statue");
    m.modifiers.push(ModSpec {
        parent_handle: pl_h,
        index: 0,
        serial_num: 1,
        modifier_class: m_doppel,
        ability_level: 1,
        creation_time: 100.0,
        duration: 1.5,
        caster_handle: Some(pl_h),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: pl_h,
        index: 1,
        serial_num: 2,
        modifier_class: m_trample,
        ability_level: 1,
        creation_time: 100.0,
        duration: 3.0,
        caster_handle: Some(pl_h),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: es_h,
        index: 0,
        serial_num: 3,
        modifier_class: m_rb,
        ability_level: 1,
        creation_time: 100.0,
        duration: 2.0,
        caster_handle: Some(es_h),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: es_h,
        index: 1,
        serial_num: 4,
        modifier_class: m_clone,
        ability_level: 1,
        creation_time: 100.0,
        duration: 2.0,
        caster_handle: Some(es_h),
        ability_handle: None,
    });
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![],
    });
    let res = convert_and_validate(m.build());
    let snap = res.snapshots.last().expect("snapshot");
    let pl = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::PHANTOM_LANCER))
        .expect("PL");
    let doppel = pl
        .effects
        .iter()
        .find(|e| e.id == EffectId::DOPPELGANGER_PHASE)
        .expect("doppelwalk");
    assert_ne!(doppel.effective_controls & StatusFlags::STUNNED, 0);
    let trample = pl
        .effects
        .iter()
        .find(|e| e.id == EffectId::TRAMPLE)
        .expect("trample");
    assert_ne!(trample.effective_controls & StatusFlags::DISARMED, 0);

    let es = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::EARTH_SPIRIT))
        .expect("ES");
    let rb = es
        .effects
        .iter()
        .find(|e| e.id == EffectId::ROLLING_BOULDER_CASTER)
        .expect("rolling boulder");
    assert_eq!(
        rb.effective_controls & (StatusFlags::ROOTED | StatusFlags::DISARMED),
        StatusFlags::ROOTED | StatusFlags::DISARMED
    );
    let clone_statue = es
        .effects
        .iter()
        .find(|e| e.id == EffectId::CRYSTAL_CLONE_STATUE)
        .expect("crystal clone statue");
    assert_eq!(
        clone_statue.effective_controls & (StatusFlags::SILENCED | StatusFlags::DISARMED),
        StatusFlags::SILENCED | StatusFlags::DISARMED
    );
}

#[test]
fn additional_forced_movement_modifiers_emit_bounded_forced_view() {
    let mut m = SyntheticMatch::new(CLS_HERO_MONKEY_KING, CLS_HERO_SVEN);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (300.0, 0.0);
    m.rad_hero.state64 = 1 << 5; // STUNNED
    m.dire_hero.state64 = 1 << 5; // STUNNED
    let mk_h = Handle::new(10, 1).raw();
    let sven_h = Handle::new(11, 1).raw();
    let m_leap = m.add_modifier_name("modifier_monkey_king_bounce_leap");
    let m_marci = m.add_modifier_name("modifier_marci_grapple_victim_motion");
    m.modifiers.push(ModSpec {
        parent_handle: mk_h,
        index: 0,
        serial_num: 1,
        modifier_class: m_leap,
        ability_level: 1,
        creation_time: 99.8,
        duration: 1.0,
        caster_handle: Some(mk_h),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: sven_h,
        index: 0,
        serial_num: 2,
        modifier_class: m_marci,
        ability_level: 1,
        creation_time: 99.8,
        duration: 0.8,
        caster_handle: Some(mk_h),
        ability_handle: None,
    });
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![],
    });
    let res = convert_and_validate(m.build());
    let snap = res.snapshots.last().expect("snapshot");
    let mk = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::MONKEY_KING))
        .expect("MK");
    let mk_f = mk.forced.expect("MK Tree Dance leap must emit ForcedView");
    assert_eq!(mk_f.ability, AbilityId::TREE_DANCE);
    assert_eq!(mk_f.phase, ForcedPhase::Airborne);

    let sven = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::SVEN))
        .expect("Sven");
    let sven_f = sven
        .forced
        .expect("Marci Dispose motion must emit ForcedView");
    assert_eq!(sven_f.ability, AbilityId::MARCI_DISPOSE);
    assert_eq!(sven_f.phase, ForcedPhase::Airborne);
}

#[test]
fn ability_cast_from_vengeance_illusion_or_dying_hero_has_valid_audience() {
    let mut m = SyntheticMatch::new(CLS_HERO_VENGEFUL, CLS_HERO_SVEN);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (350.0, 0.0);
    let vs_h = Handle::new(10, 1).raw();
    let ill_h = Handle::new(40, 1).raw();
    let mut ill = HeroSpec::new(40, CLS_HERO_VENGEFUL, TEAM_RADIANT, 0);
    ill.pos = (100.0, 0.0);
    ill.replicating = Some(vs_h);
    m.extra_heroes.push(ill);

    let m_ill = m.add_modifier_name("modifier_illusion");
    let m_veng = m.add_modifier_name("modifier_vengefulspirit_hybrid_special");
    m.modifiers.push(ModSpec {
        parent_handle: ill_h,
        index: 0,
        serial_num: 1,
        modifier_class: m_ill,
        ability_level: 1,
        creation_time: 99.0,
        duration: 20.0,
        caster_handle: Some(vs_h),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: ill_h,
        index: 1,
        serial_num: 2,
        modifier_class: m_veng,
        ability_level: 1,
        creation_time: 99.0,
        duration: 20.0,
        caster_handle: Some(vs_h),
        ability_handle: None,
    });
    let cl_vs = m.add_combat_log_name("npc_dota_hero_vengefulspirit");
    let cl_sven = m.add_combat_log_name("npc_dota_hero_sven");
    let cl_mm = m.add_combat_log_name("vengefulspirit_magic_missile");
    let cl_sb = m.add_combat_log_name("sven_storm_bolt");

    // Tick 3002: primary VS & Sven both die (life_state=2, hp=0); Vengeance Illusion casts Magic Missile,
    // and Sven casts Storm Bolt on the exact same tick he dies.
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (&[5], Val::I32(2)),
                    (&[6], Val::I32(0)),
                    (&[20], Val::F32(130.0)),
                ],
            ),
            DeltaEnt::Update(
                11,
                vec![
                    (&[5], Val::I32(2)),
                    (&[6], Val::I32(0)),
                    (&[20], Val::F32(130.0)),
                ],
            ),
        ],
        msgs: vec![
            (
                DOTA_UM_COMBAT_LOG_DATA_HLTV,
                encode_combat_log_ability(
                    cl_vs,
                    Some(cl_sven),
                    cl_mm,
                    TEAM_RADIANT as u32,
                    true,
                    100.07,
                ),
            ),
            (
                DOTA_UM_COMBAT_LOG_DATA_HLTV,
                encode_combat_log_ability(
                    cl_sven,
                    Some(cl_vs),
                    cl_sb,
                    TEAM_DIRE as u32,
                    false,
                    100.07,
                ),
            ),
        ],
    });

    let res = convert_and_validate(m.build());
    let snap = res.snapshots.last().expect("snapshot");
    let ill_id = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::VENGEFUL_SPIRIT) && u.is_illusion)
        .expect("live vengeance illusion")
        .id;
    let mut saw_mm = false;
    let mut saw_sb = false;
    for (_, evs) in &res.events {
        for ev in evs {
            if let EventKind::AbilityCast {
                caster,
                ability,
                audience,
                ..
            } = ev
            {
                if *ability == AbilityId::MAGIC_MISSILE {
                    saw_mm = true;
                    assert_eq!(
                        *caster, ill_id,
                        "Vengeance Illusion cast while primary hero is dead must attribute to live illusion"
                    );
                    assert!(
                        audience.is_some(),
                        "Vengeance Illusion cast must carry audience"
                    );
                } else if *ability == AbilityId::STORM_BOLT {
                    saw_sb = true;
                    assert!(
                        audience.is_some(),
                        "dying-hero same-tick cast must still carry SceneAudience"
                    );
                }
            }
        }
    }
    assert!(saw_mm, "expected Magic Missile AbilityCast");
    assert!(saw_sb, "expected Storm Bolt AbilityCast");
}
