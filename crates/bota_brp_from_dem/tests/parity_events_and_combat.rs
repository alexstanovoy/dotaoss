//! Deterministic synthetic `.dem` -> `.brp` combat, lifecycle, forced-movement,
//! aggro, projectile, and death-recap parity tests verified through `bota_client_core`
//! and `bota_replay`.

#![forbid(unsafe_code)]

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use bota_brp_from_dem::{ConvertOptions, convert_reader};
use bota_client_core::{ClientSession, MatchStatic, SessionOptions};
use bota_proto::{
    AbilityId, EventKind, Fixed, FlightEnd, ForcedPhase, FrameReader, HeroId, Inflictor, ItemId,
    RecapAttacker, RelocationCause, ReplayRecord, ServerMsg, SlotId, Team, UnitKind,
    UnitTemplateId, Vec2, WorldView,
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
const SVC_PACKET_ENTITIES: u32 = 55;
const DOTA_UM_CREATE_LINEAR_PROJECTILE: u32 = 471;
const DOTA_UM_DESTROY_LINEAR_PROJECTILE: u32 = 472;
const DOTA_UM_SPECTATOR_UNIT_ORDERS: u32 = 547;
const DOTA_UM_COMBAT_LOG_DATA_HLTV: u32 = 554;
const DOTA_UM_TE_PROJECTILE: u32 = 518;

const MAX_CLASSES: i32 = 15;
const CLASS_ID_BITS: u32 = 4;

const CLS_GAMERULES: u32 = 0;
const CLS_PLAYER_RESOURCE: u32 = 1;
const CLS_DATA_RADIANT: u32 = 2;
const CLS_DATA_DIRE: u32 = 3;
const CLS_PLAYER_CONTROLLER: u32 = 4;
const CLS_ABILITY: u32 = 5;
const CLS_ITEM: u32 = 6;
const CLS_TOWER: u32 = 7;
const CLS_CREEP_LANE: u32 = 8;
const CLS_PLAGUE_WARD: u32 = 9;
const CLS_HERO_ANTIMAGE: u32 = 10;
const CLS_HERO_LINA: u32 = 11;
const CLS_HERO_LIFESTEALER: u32 = 12;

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
        "CDOTA_Item",
        &[
            ("CEntityIdentity*", "m_pEntity", Some("CEntityIdentity")),
            ("int32", "m_iLevel", None),
            ("float32", "m_fCooldown", None),
            ("PlayerID_t", "m_iPlayerOwnerID", None),
        ],
    );

    let npc_fields: &[(&'static str, &'static str, Option<&'static str>)] = &[
        ("CBodyComponent*", "CBodyComponent", Some("CBodyComponent")),
        ("CEntityIdentity*", "m_pEntity", Some("CEntityIdentity")),
        ("int32", "m_iTeamNum", None),
        ("uint64", "m_nUnitState64", None),
        ("int32", "m_lifeState", None),
        ("int32", "m_iHealth", None),
        ("int32", "m_iMaxHealth", None),
        ("int32", "m_iMoveSpeed", None),
        ("int32", "m_NetworkActivity", None),
        ("GameTime_t", "m_flLastAttackTime", None),
        ("CHandle< CBaseEntity >", "m_hTowerAttackTarget", None),
        ("CHandle< CBaseEntity >", "m_hOwnerEntity", None),
        ("PlayerID_t", "m_nPlayerOwnerID", None),
    ];

    for cname in [
        "CDOTA_BaseNPC_Tower",
        "CDOTA_BaseNPC_Creep_Lane",
        "CDOTA_BaseNPC_Venomancer_PlagueWard",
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
        ("int32", "m_NetworkActivity", None),
        ("GameTime_t", "m_flLastAttackTime", None),
        ("PlayerID_t", "m_nPlayerOwnerID", None),
        ("CHandle< CDOTABaseAbility >[8]", "m_vecAbilities", None),
        ("CHandle< CBaseEntity >[16]", "m_hItems", None),
    ];

    let classes: &[(u32, &'static str)] = &[
        (CLS_GAMERULES, "CDOTAGamerulesProxy"),
        (CLS_PLAYER_RESOURCE, "CDOTA_PlayerResource"),
        (CLS_DATA_RADIANT, "CDOTA_DataRadiant"),
        (CLS_DATA_DIRE, "CDOTA_DataDire"),
        (CLS_PLAYER_CONTROLLER, "CDOTAPlayerController"),
        (CLS_ABILITY, "CDOTABaseAbility"),
        (CLS_ITEM, "CDOTA_Item"),
        (CLS_TOWER, "CDOTA_BaseNPC_Tower"),
        (CLS_CREEP_LANE, "CDOTA_BaseNPC_Creep_Lane"),
        (CLS_PLAGUE_WARD, "CDOTA_BaseNPC_Venomancer_PlagueWard"),
        (CLS_HERO_ANTIMAGE, "CDOTA_Unit_Hero_AntiMage"),
        (CLS_HERO_LINA, "CDOTA_Unit_Hero_Lina"),
        (CLS_HERO_LIFESTEALER, "CDOTA_Unit_Hero_Life_Stealer"),
    ];

    for &(cid, cname) in classes {
        if cid >= CLS_HERO_ANTIMAGE {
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
    network_activity: i32,
    last_attack_time: f32,
    abilities: Vec<u32>,
    items: Vec<(usize, u32)>,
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
            network_activity: 1500,
            last_attack_time: 0.0,
            abilities: Vec::new(),
            items: Vec::new(),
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
            (&[5], Val::I32(0)),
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
            (&[20], Val::F32(0.0)),
            (&[21], Val::I32(self.network_activity)),
            (&[22], Val::F32(self.last_attack_time)),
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
        for (slot, &h) in self.abilities.iter().take(8).enumerate() {
            out.push((AB_PATHS[slot], Val::U32(h)));
        }
        const ITEM_PATHS: [&[u16]; 16] = [
            &[25, 0],
            &[25, 1],
            &[25, 2],
            &[25, 3],
            &[25, 4],
            &[25, 5],
            &[25, 6],
            &[25, 7],
            &[25, 8],
            &[25, 9],
            &[25, 10],
            &[25, 11],
            &[25, 12],
            &[25, 13],
            &[25, 14],
            &[25, 15],
        ];
        for &(slot, h) in &self.items {
            if slot < ITEM_PATHS.len() {
                out.push((ITEM_PATHS[slot], Val::U32(h)));
            }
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
    tower_target: u32,
    owner_handle: u32,
    player_id: u32,
}

impl NpcSpec {
    fn new(idx: u32, class_id: u32, team: i32, pos: (f32, f32)) -> Self {
        Self {
            idx,
            class_id,
            team,
            pos,
            hp: 1000,
            max_hp: 1000,
            name_idx: None,
            tower_target: 0x00FF_FFFF,
            owner_handle: 0x00FF_FFFF,
            player_id: 0,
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
        ];
        if let Some(ni) = self.name_idx {
            out.push((&[1], Val::Bool(true)));
            out.push((&[1, 0], Val::I32(ni)));
        } else {
            out.push((&[1], Val::Bool(false)));
        }
        out.extend_from_slice(&[
            (&[2], Val::I32(self.team)),
            (&[3], Val::U64(0)),
            (&[4], Val::I32(0)),
            (&[5], Val::I32(self.hp)),
            (&[6], Val::I32(self.max_hp)),
            (&[7], Val::I32(300)),
            (&[8], Val::I32(1500)),
            (&[9], Val::F32(0.0)),
            (&[10], Val::U32(self.tower_target)),
            (&[11], Val::U32(self.owner_handle)),
            (&[12], Val::U32(self.player_id << 1)),
        ]);
        out
    }
}

enum DeltaEnt {
    Create(u32, u32, Vec<FieldWrite>),
    Update(u32, Vec<FieldWrite>),
    #[allow(dead_code)]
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
    npcs: Vec<NpcSpec>,
    abilities: Vec<(u32, i32, i32)>, // (idx, name_idx, level)
    items: Vec<(u32, i32, u32)>,     // (idx, name_idx, owner_pid)
    entity_names: Vec<&'static str>,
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
            npcs: Vec::new(),
            abilities: Vec::new(),
            items: Vec::new(),
            entity_names: Vec::new(),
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
            CLS_HERO_ANTIMAGE => 1,
            CLS_HERO_LINA => 25,
            CLS_HERO_LIFESTEALER => 54,
            _ => 1,
        }
    }

    fn build(self) -> Vec<u8> {
        let (send_tables, class_info) = build_schema();
        let server_info = pb_msg(&[pb_i32(11, MAX_CLASSES)]);
        let st_baseline = create_string_table("instancebaseline", &[]);
        let ent_pairs: Vec<(&str, Option<&[u8]>)> =
            self.entity_names.iter().map(|&n| (n, None)).collect();
        let st_ent = create_string_table("EntityNames", &ent_pairs);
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
                    (&[3], Val::I32(60)),
                    (&[4], Val::Bool(false)),
                ],
            ));
        }
        for &(idx, ni, pid) in &self.items {
            creates.push((
                idx,
                CLS_ITEM,
                vec![
                    (&[0], Val::Bool(true)),
                    (&[0, 0], Val::I32(ni)),
                    (&[1], Val::I32(1)),
                    (&[2], Val::F32(0.0)),
                    (&[3], Val::U32(pid << 1)),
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
        dem.extend_from_slice(b"PBDEMS2\0");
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
    let path = std::env::temp_dir().join(format!(
        "bota-parity-events-{}-{seq}.brp",
        std::process::id()
    ));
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
fn tower_and_hero_aggro_populate_world_view_aggro() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let tower_name = m.add_entity_name("npc_dota_goodguys_tower1_mid");
    m.rad_hero.pos = (100.0, 0.0);
    m.rad_hero.network_activity = 1503;
    m.dire_hero.pos = (200.0, 0.0);

    let mut tower = NpcSpec::new(20, CLS_TOWER, TEAM_RADIANT, (0.0, 0.0));
    tower.name_idx = Some(tower_name);
    tower.tower_target = Handle::new(11, 1).raw();
    m.npcs.push(tower);

    // Radiant hero issues attack order on Dire hero (idx 11).
    let attack_ord = pb_msg(&[
        pb_i32(1, 5),  // entindex = controller 0
        pb_i32(2, 4),  // DOTA_UNIT_ORDER_ATTACK_TARGET = 4
        pb_i32(3, 10), // units = [10]
        pb_i32(4, 11), // target_index = 11
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, attack_ord)],
    });

    let replay = convert_and_validate(m.build());
    let snap = replay.snapshots.last().expect("snapshot");
    let tower_aggro = snap
        .aggro
        .iter()
        .find(|a| a.unit.idx == 20)
        .expect("tower must emit AggroView from m_hTowerAttackTarget");
    assert_eq!(tower_aggro.target.map(|id| id.idx), Some(11));
    assert!(tower_aggro.engaged);

    let hero_aggro = snap
        .aggro
        .iter()
        .find(|a| a.unit.idx == 10)
        .expect("hero must emit AggroView after attack order");
    assert_eq!(hero_aggro.target.map(|id| id.idx), Some(11));
    assert!(hero_aggro.swing.is_some());
}

#[test]
fn melee_attack_emits_attack_launched_from_last_attack_time() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    m.rad_hero.pos = (0.0, 0.0);
    m.rad_hero.last_attack_time = 98.0;
    m.dire_hero.pos = (100.0, 0.0);

    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            10,
            vec![(&[21], Val::I32(1503)), (&[22], Val::F32(100.05))],
        )],
        msgs: Vec::new(),
    });

    let replay = convert_and_validate(m.build());
    let launched = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                ev,
                EventKind::AttackLaunched { attacker, target }
                    if attacker.idx == 10 && target.map(|t| t.idx) == Some(11)
            )
        });
    assert!(
        launched,
        "melee m_flLastAttackTime increase must emit EventKind::AttackLaunched"
    );
}

#[test]
fn instant_position_jump_emits_position_discontinuity() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let am_cl = m.add_combat_log_name("npc_dota_hero_antimage");
    let blink_cl = m.add_combat_log_name("item_blink");
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (3000.0, 3000.0);

    let cl_blink = pb_msg(&[
        pb_varint(1, 6), // DOTA_COMBATLOG_ITEM
        pb_varint(4, u64::from(am_cl)),
        pb_varint(6, u64::from(blink_cl)),
        pb_varint(8, 1),
        pb_f32(15, 100.06),
        pb_varint(28, TEAM_RADIANT as u64),
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(10, pos_updates(1100.0, 0.0))],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_blink)],
    });

    let replay = convert_and_validate(m.build());
    let jump = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::PositionDiscontinuity {
                entity,
                from,
                to,
                cause,
                inflictor,
            } if entity.idx == 10 => Some((from, to, cause, inflictor)),
            _ => None,
        })
        .expect("Blink jump must emit EventKind::PositionDiscontinuity");
    assert!(jump.0.is_some() && jump.1.is_some());
    assert_eq!(jump.2, RelocationCause::Blink);
    assert_eq!(jump.3, Some(Inflictor::Item(ItemId::BLINK_DAGGER)));
}

#[test]
fn tracking_and_linear_projectiles_emit_launched_and_ended_events() {
    let mut m = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (300.0, 0.0);

    // Tracking projectile (is_attack = true) + Linear projectile creation then destruction.
    let te_proj = pb_msg(&[
        pb_varint(1, u64::from(Handle::new(10, 1).raw())), // source
        pb_varint(2, u64::from(Handle::new(11, 1).raw())), // target
        pb_i32(3, 1000),                                   // move_speed
        pb_varint(7, 1),                                   // is_attack = true
        pb_i32(13, 701),                                   // handle
    ]);
    let lin_origin = pb_msg(&[pb_f32(1, 0.0), pb_f32(2, 0.0), pb_f32(3, 128.0)]);
    let lin_vel = pb_msg(&[pb_f32(1, 1200.0), pb_f32(2, 0.0)]);
    let create_lin = pb_msg(&[
        pb_bytes(1, &lin_origin),
        pb_bytes(2, &lin_vel),
        pb_i32(4, 10),    // entindex
        pb_i32(5, 801),   // handle
        pb_f32(8, 900.0), // distance
        pb_f32(12, 1200.0),
    ]);
    let destroy_lin = pb_msg(&[pb_i32(1, 801)]);

    m.tick1_msgs.push((DOTA_UM_TE_PROJECTILE, te_proj));
    m.tick1_msgs
        .push((DOTA_UM_CREATE_LINEAR_PROJECTILE, create_lin));
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(DOTA_UM_DESTROY_LINEAR_PROJECTILE, destroy_lin)],
    });

    let replay = convert_and_validate(m.build());
    let launched = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter(|ev| {
            matches!(
                ev,
                EventKind::ProjectileLaunched {
                    audience: Some(_),
                    ..
                }
            )
        })
        .count();
    let ended = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter(|ev| {
            matches!(
                ev,
                EventKind::ProjectileEnded {
                    reason: FlightEnd::Impact | FlightEnd::Expired,
                    audience: Some(_),
                    ..
                }
            )
        })
        .count();

    assert!(
        launched >= 2,
        "tracking and linear projectiles must emit ProjectileLaunched, got {launched}"
    );
    assert!(
        ended >= 1,
        "destroyed linear projectile must emit ProjectileEnded, got {ended}"
    );
}

#[test]
fn unit_lifecycle_emits_spawned_death_pose_and_respawned_events() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let ward_name = m.add_entity_name("npc_dota_venomancer_plague_ward_1");
    let mut ward = NpcSpec::new(25, CLS_PLAGUE_WARD, TEAM_RADIANT, (150.0, 0.0));
    ward.name_idx = Some(ward_name);
    ward.owner_handle = Handle::new(10, 1).raw();

    // Tick 2: spawn Plague Ward (25) and kill Dire hero (11).
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Create(25, CLS_PLAGUE_WARD, ward.fields()),
            DeltaEnt::Update(
                11,
                vec![
                    (&[5], Val::I32(2)), // life_state = DEAD
                    (&[6], Val::I32(0)),
                    (&[20], Val::F32(115.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 1, 4], Val::I32(15))]),
        ],
        msgs: Vec::new(),
    });
    // Tick 3: respawn Dire hero (11).
    m.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![
            DeltaEnt::Update(
                11,
                vec![
                    (&[5], Val::I32(0)), // life_state = ALIVE
                    (&[6], Val::I32(1000)),
                    (&[20], Val::F32(0.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 1, 4], Val::I32(0))]),
        ],
        msgs: Vec::new(),
    });

    let replay = convert_and_validate(m.build());
    let all: Vec<&EventKind> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .collect();
    assert!(
        all.iter().any(|ev| matches!(
            ev,
            EventKind::UnitSpawned {
                unit,
                kind: UnitKind::WardCombat,
                audience: Some(_),
                ..
            } if unit.idx == 25
        )),
        "new summon must emit UnitSpawned"
    );
    assert!(
        all.iter().any(|ev| matches!(
            ev,
            EventKind::UnitDeathPose {
                unit,
                audience: Some(_),
                ..
            } if unit.idx == 11
        )),
        "dying hero must emit UnitDeathPose"
    );
    assert!(
        all.iter().any(|ev| matches!(
            ev,
            EventKind::UnitRespawned {
                unit,
                audience: Some(_),
                ..
            } if unit.idx == 11
        )),
        "respawning hero must emit UnitRespawned"
    );
}

#[test]
fn cyclone_and_force_staff_populate_unit_forced_view() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let cyc_mod = m.add_modifier_name("modifier_eul_cyclone");
    let force_mod = m.add_modifier_name("modifier_item_forcestaff_active");

    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(10, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: cyc_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: 2.5,
        caster_handle: Some(Handle::new(11, 1).raw()),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(11, 1).raw(),
        index: 1,
        serial_num: 2,
        modifier_class: force_mod,
        ability_level: 1,
        creation_time: 99.9,
        duration: 0.5,
        caster_handle: Some(Handle::new(11, 1).raw()),
        ability_handle: None,
    });

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let am = view.units.iter().find(|u| u.id.idx == 10).expect("AM");
    let lina = view.units.iter().find(|u| u.id.idx == 11).expect("Lina");

    let am_forced = am.forced.expect("Cyclone must populate UnitView::forced");
    assert_eq!(am_forced.phase, ForcedPhase::Airborne);
    assert!(am_forced.height > Fixed::ZERO && am_forced.height <= Fixed::from_int(250));

    let lina_forced = lina
        .forced
        .expect("Force Staff push must populate UnitView::forced");
    assert_eq!(lina_forced.phase, ForcedPhase::Pushed);
    assert_eq!(lina_forced.height, Fixed::ZERO);
}

#[test]
fn dead_hero_kit_populates_validated_death_recap() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let am_cl = m.add_combat_log_name("npc_dota_hero_antimage");
    let lina_cl = m.add_combat_log_name("npc_dota_hero_lina");
    let laguna_cl = m.add_combat_log_name("lina_laguna_blade");

    // Tick 1: Lina deals 150 physical attack + 450 magical Laguna Blade to AM.
    let dmg_atk = pb_msg(&[
        pb_varint(1, 0), // DAMAGE
        pb_varint(2, u64::from(am_cl)),
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(8, 1),
        pb_varint(10, 1),
        pb_varint(13, 150),
        pb_f32(15, 100.0),
        pb_varint(28, TEAM_DIRE as u64),
        pb_varint(29, TEAM_RADIANT as u64),
        pb_varint(49, 1), // PHYSICAL
    ]);
    let dmg_spell = pb_msg(&[
        pb_varint(1, 0), // DAMAGE
        pb_varint(2, u64::from(am_cl)),
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(6, u64::from(laguna_cl)),
        pb_varint(8, 1),
        pb_varint(10, 1),
        pb_varint(13, 450),
        pb_f32(15, 100.0),
        pb_varint(28, TEAM_DIRE as u64),
        pb_varint(29, TEAM_RADIANT as u64),
        pb_varint(49, 2), // MAGICAL
    ]);
    m.tick1_msgs.push((DOTA_UM_COMBAT_LOG_DATA_HLTV, dmg_atk));
    m.tick1_msgs.push((DOTA_UM_COMBAT_LOG_DATA_HLTV, dmg_spell));

    // Tick 2: AM dies to Lina's Laguna Blade.
    let cl_death = pb_msg(&[
        pb_varint(1, 4), // DEATH
        pb_varint(2, u64::from(am_cl)),
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(6, u64::from(laguna_cl)),
        pb_varint(8, 1),
        pb_varint(10, 1),
        pb_f32(15, 100.06),
        pb_varint(28, TEAM_DIRE as u64),
        pb_varint(29, TEAM_RADIANT as u64),
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (&[5], Val::I32(2)),
                    (&[6], Val::I32(0)),
                    (&[20], Val::F32(120.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(20))]),
        ],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_death)],
    });

    let replay = convert_and_validate(m.build());
    let dead_snap = replay
        .snapshots
        .iter()
        .find(|v| v.player(SlotId(0)).is_some_and(|p| p.respawn_left > 0))
        .expect("dead snapshot");
    let recap = dead_snap
        .player(SlotId(0))
        .and_then(|p| p.kit.as_ref())
        .and_then(|k| k.recap.as_ref())
        .expect("dead hero Kit::recap must be populated");

    assert_eq!(recap.total, 600);
    assert_eq!(recap.physical, 150);
    assert_eq!(recap.magical, 450);
    assert_eq!(recap.pure, 0);
    assert_eq!(recap.killer.attacker, RecapAttacker::Hero(HeroId::LINA));
    assert_eq!(recap.rows.len(), 1);
    assert_eq!(recap.rows[0].attack, 150);
    assert_eq!(
        recap.rows[0].entries[0].source,
        Inflictor::Ability(AbilityId::LAGUNA_BLADE)
    );
    assert_eq!(recap.rows[0].entries[0].damage, 450);
}

#[test]
fn priority_event_clamp_preserves_deaths_over_damage_flood() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let am_cl = m.add_combat_log_name("npc_dota_hero_antimage");
    let lina_cl = m.add_combat_log_name("npc_dota_hero_lina");

    // Flood 280 low-priority DAMAGE entries BEFORE a priority-0 DEATH entry on the same tick.
    for _ in 0..280 {
        let dmg = pb_msg(&[
            pb_varint(1, 0),
            pb_varint(2, u64::from(am_cl)),
            pb_varint(4, u64::from(lina_cl)),
            pb_varint(8, 1),
            pb_varint(10, 1),
            pb_varint(13, 5),
            pb_f32(15, 100.0),
            pb_varint(28, TEAM_DIRE as u64),
            pb_varint(29, TEAM_RADIANT as u64),
            pb_varint(49, 1),
        ]);
        m.tick1_msgs.push((DOTA_UM_COMBAT_LOG_DATA_HLTV, dmg));
    }
    // Post-combat-log ChatEvent ROSHAN_KILL + ROSHAN_ROAR (priority 1, emitted after 280 Damaged events).
    let kill = pb_msg(&[
        pb_varint(1, 9), // CHAT_MESSAGE_ROSHAN_KILL
        pb_varint(3, (TEAM_RADIANT << 1) as u64),
    ]);
    let roar = pb_msg(&[
        pb_varint(1, 123), // CHAT_MESSAGE_ROSHAN_ROAR
        pb_varint(3, (TEAM_RADIANT << 1) as u64),
    ]);
    m.tick1_msgs.push((466, kill));
    m.tick1_msgs.push((466, roar));

    let replay = convert_and_validate(m.build());
    let has_roar = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| matches!(ev, EventKind::BossRoared { .. }));
    assert!(
        has_roar,
        "priority clamping must preserve post-combat-log high-priority events over >256 Damaged events"
    );
}

#[test]
fn ability_cast_point_from_order_infest_control_host_and_summon_template() {
    let mut m = SyntheticMatch::new(CLS_HERO_LIFESTEALER, CLS_HERO_LINA);
    let lsa_ent = m.add_entity_name("lina_light_strike_array");
    let ward_ent = m.add_entity_name("npc_dota_venomancer_plague_ward_3");
    let creep_ent = m.add_entity_name("npc_dota_creep_goodguys_melee");
    let infest_mod = m.add_modifier_name("modifier_life_stealer_infest_effect");
    let lina_cl = m.add_combat_log_name("npc_dota_hero_lina");
    let lsa_cl = m.add_combat_log_name("lina_light_strike_array");

    // Dire Lina has Light Strike Array (entity 50).
    m.abilities.push((50, lsa_ent, 2));
    m.dire_hero.abilities = vec![Handle::new(50, 1).raw()];

    // Radiant creep (idx 20) hosted by Lifestealer (idx 10), plus versioned Plague Ward (idx 21).
    let mut creep = NpcSpec::new(20, CLS_CREEP_LANE, TEAM_RADIANT, (100.0, 0.0));
    creep.name_idx = Some(creep_ent);
    let mut ward = NpcSpec::new(21, CLS_PLAGUE_WARD, TEAM_RADIANT, (200.0, 0.0));
    ward.name_idx = Some(ward_ent);
    m.npcs = vec![creep, ward];
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(20, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: infest_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: -1.0,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: None,
    });

    // Tick 2: Dire Lina issues CAST_POSITION (opcode 5) at (600, 400), followed by CombatLog ABILITY with no location_x/y.
    let pos_msg = pb_msg(&[pb_f32(1, 600.0), pb_f32(2, 400.0), pb_f32(3, 128.0)]);
    let cast_ord = pb_msg(&[
        pb_i32(1, 6),  // entindex = controller 1 (Dire)
        pb_i32(2, 5),  // DOTA_UNIT_ORDER_CAST_POSITION = 5
        pb_i32(3, 11), // units = [11]
        pb_i32(5, 50), // ability_id = entity 50
        pb_bytes(6, &pos_msg),
    ]);
    let cl_lsa = pb_msg(&[
        pb_varint(1, 5), // ABILITY
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(6, u64::from(lsa_cl)),
        pb_varint(8, 1),
        pb_f32(15, 100.06),
        pb_varint(20, 2),
        pb_varint(28, TEAM_DIRE as u64),
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, cast_ord),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_lsa),
        ],
    });

    let replay = convert_and_validate(m.build());
    let snap0 = &replay.snapshots[0];
    let naix = snap0.units.iter().find(|u| u.id.idx == 10).expect("Naix");
    assert_eq!(
        naix.control_host.map(|id| id.idx),
        Some(20),
        "Infest must populate Lifestealer's UnitView::control_host"
    );
    let ward_u = snap0.units.iter().find(|u| u.id.idx == 21).expect("ward");
    assert_eq!(
        ward_u.template,
        UnitTemplateId::of_key("npc_dota_venomancer_plague_ward_1")
            .or_else(|| UnitTemplateId::of_key("npc_dota_venomancer_plague_ward")),
        "versioned summon NPC name must resolve to UnitTemplateId"
    );

    let lsa_point = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::AbilityCast {
                ability: AbilityId::LIGHT_STRIKE_ARRAY,
                point,
                ..
            } => Some(point),
            _ => None,
        })
        .expect("AbilityCast for Light Strike Array");
    assert!(
        lsa_point.is_some_and(|p: Vec2| p != Vec2::ZERO),
        "AbilityCast must inherit cast point from preceding Cast order when CombatLog omits coordinates"
    );
}
