//! Deterministic synthetic `.dem` -> `.brp` projection parity tests verifying snapshot,
//! kit, objective, illusion side-fact, and event fidelity against `bota_client_core`
//! and `bota_replay`.

#![forbid(unsafe_code)]

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use bota_brp_from_dem::{ConvertOptions, convert_reader};
use bota_client_core::{ClientSession, MatchStatic, SessionOptions};
use bota_proto::{
    AbilityId, ActivityFlags, ActivityView, AlternateAction, DenyEligibility, EntityId, EventKind,
    FrameReader, Inflictor, ItemId, ItemSlot, ObjectiveReadiness, PauseView, ReplayRecord,
    ServerMsg, SideFacts, SlotId, Team, UnitActionPhase, UnitTemplateId, WorldView,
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
const DOTA_UM_CHAT_EVENT: u32 = 466;
const DOTA_UM_COMBAT_LOG_DATA_HLTV: u32 = 554;

const MAX_CLASSES: i32 = 24;
const CLASS_ID_BITS: u32 = 5;

const CLS_GAMERULES: u32 = 0;
const CLS_PLAYER_RESOURCE: u32 = 1;
const CLS_DATA_RADIANT: u32 = 2;
const CLS_DATA_DIRE: u32 = 3;
const CLS_ABILITY: u32 = 4;
const CLS_ITEM: u32 = 5;
const CLS_CREEP_LANE: u32 = 6;
const CLS_TOWER: u32 = 7;
const CLS_WARD_OBS: u32 = 8;
const CLS_PLAGUE_WARD: u32 = 9;
const CLS_SHRINE: u32 = 10;
const CLS_OUTPOST: u32 = 11;
const CLS_WATCHER: u32 = 12;
const CLS_LOTUS_POOL: u32 = 13;
const CLS_TWIN_GATE: u32 = 14;
const CLS_HERO_ANTIMAGE: u32 = 15;
const CLS_HERO_LINA: u32 = 16;
const CLS_HERO_PL: u32 = 17;
const CLS_HERO_CLOCKWERK: u32 = 18;
const CLS_HERO_JUGGERNAUT: u32 = 19;

const S2_ATTACK_IMMUNE: u64 = 1 << 2;
const S2_INVULNERABLE: u64 = 1 << 8;
const S2_FLYING: u64 = 1 << 26;

const TEAM_RADIANT: i32 = 2;
const TEAM_DIRE: i32 = 3;
const TEAM_NEUTRAL: i32 = 4;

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

fn pb_sint32(number: u32, value: i32) -> Vec<u8> {
    pb_varint(number, u64::from(((value << 1) ^ (value >> 31)) as u32))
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
            ("int32", "m_nPauseStartTick", None),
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
        &[
            ("uint64[16]", "m_bNPCVisibleState", None),
            ("DataTeamPlayer[2]", "m_vecDataTeam", Some("DataTeamPlayer")),
        ],
    );
    sb.serializer(
        "CDOTA_DataDire",
        &[
            ("uint64[16]", "m_bNPCVisibleState", None),
            ("DataTeamPlayer[2]", "m_vecDataTeam", Some("DataTeamPlayer")),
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
        ("int32", "m_iTeamNum", None),
        ("uint64", "m_nUnitState64", None),
        ("int32", "m_lifeState", None),
        ("int32", "m_iHealth", None),
        ("int32", "m_iMaxHealth", None),
        ("int32", "m_iMoveSpeed", None),
        ("int32", "m_NetworkActivity", None),
        ("GameTime_t", "m_flLastAttackTime", None),
        ("int32", "m_nFoWTeam", None),
        ("CHandle< CBaseEntity >", "m_hOwnerEntity", None),
        ("PlayerID_t", "m_nPlayerOwnerID", None),
        ("CHandle< CBaseEntity >[16]", "m_hItems", None),
    ];

    for cname in [
        "CDOTA_BaseNPC_Creep_Lane",
        "CDOTA_BaseNPC_Tower",
        "CDOTA_NPC_Observer_Ward",
        "CDOTA_BaseNPC_Venomancer_PlagueWard",
        "CDOTA_BaseNPC_XP_Fountain",
        "CDOTA_BaseNPC_Watch_Tower",
        "CDOTA_NPC_Lantern",
        "CDOTA_BaseNPC_LotusPool",
        "CDOTA_Unit_Twin_Gate",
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
        ("float32", "m_flRespawnTimePenalty", None),
        ("bool", "m_bIsPhantom", None),
        ("bool", "m_bShouldDoFlyHeightVisual", None),
        ("int32", "m_NetworkActivity", None),
        ("GameTime_t", "m_flLastAttackTime", None),
        (
            "CHandle< CBaseEntity >",
            "m_hReplicatingOtherHeroModel",
            None,
        ),
        ("PlayerID_t", "m_nPlayerOwnerID", None),
        ("CHandle< CDOTABaseAbility >[8]", "m_vecAbilities", None),
        ("CHandle< CBaseEntity >[16]", "m_hItems", None),
    ];

    let classes: &[(u32, &'static str)] = &[
        (CLS_GAMERULES, "CDOTAGamerulesProxy"),
        (CLS_PLAYER_RESOURCE, "CDOTA_PlayerResource"),
        (CLS_DATA_RADIANT, "CDOTA_DataRadiant"),
        (CLS_DATA_DIRE, "CDOTA_DataDire"),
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
        (CLS_HERO_ANTIMAGE, "CDOTA_Unit_Hero_AntiMage"),
        (CLS_HERO_LINA, "CDOTA_Unit_Hero_Lina"),
        (CLS_HERO_PL, "CDOTA_Unit_Hero_PhantomLancer"),
        (CLS_HERO_CLOCKWERK, "CDOTA_Unit_Hero_Rattletrap"),
        (CLS_HERO_JUGGERNAUT, "CDOTA_Unit_Hero_Juggernaut"),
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
    move_speed: i32,
    level: i32,
    respawn_penalty: i32,
    state64: u64,
    is_phantom: bool,
    fly_visual: bool,
    network_activity: i32,
    last_attack_time: f32,
    replicating_handle: u32,
    name_idx: Option<i32>,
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
            move_speed: 310,
            level: 10,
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
            (&[3], Val::U32(0)),
            (&[4], Val::U64(self.state64)),
            (&[5], Val::I32(0)),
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
            (&[20], Val::F32(self.respawn_penalty as f32)),
            (&[21], Val::Bool(self.is_phantom)),
            (&[22], Val::Bool(self.fly_visual)),
            (&[23], Val::I32(self.network_activity)),
            (&[24], Val::F32(self.last_attack_time)),
            (&[25], Val::U32(self.replicating_handle)),
            (&[26], Val::U32(self.player_id << 1)),
        ]);
        const AB_PATHS: [&[u16]; 8] = [
            &[27, 0],
            &[27, 1],
            &[27, 2],
            &[27, 3],
            &[27, 4],
            &[27, 5],
            &[27, 6],
            &[27, 7],
        ];
        for (slot, &h) in self.abilities.iter().take(8).enumerate() {
            out.push((AB_PATHS[slot], Val::U32(h)));
        }
        const ITEM_PATHS: [&[u16]; 16] = [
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
    state64: u64,
    fow_team: i32,
    name_idx: Option<i32>,
    owner_handle: u32,
    player_id: u32,
    items: Vec<(usize, u32)>,
}

impl NpcSpec {
    fn new(idx: u32, class_id: u32, team: i32, pos: (f32, f32)) -> Self {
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
            owner_handle: 0x00FF_FFFF,
            player_id: 0,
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
        ];
        if let Some(ni) = self.name_idx {
            out.push((&[1], Val::Bool(true)));
            out.push((&[1, 0], Val::I32(ni)));
        } else {
            out.push((&[1], Val::Bool(false)));
        }
        out.extend_from_slice(&[
            (&[2], Val::I32(self.team)),
            (&[3], Val::U64(self.state64)),
            (&[4], Val::I32(0)),
            (&[5], Val::I32(self.hp)),
            (&[6], Val::I32(self.max_hp)),
            (&[7], Val::I32(325)),
            (&[8], Val::I32(1500)),
            (&[9], Val::F32(0.0)),
            (&[10], Val::I32(self.fow_team)),
            (&[11], Val::U32(self.owner_handle)),
            (&[12], Val::U32(self.player_id << 1)),
        ]);
        const ITEM_PATHS: [&[u16]; 16] = [
            &[13, 0],
            &[13, 1],
            &[13, 2],
            &[13, 3],
            &[13, 4],
            &[13, 5],
            &[13, 6],
            &[13, 7],
            &[13, 8],
            &[13, 9],
            &[13, 10],
            &[13, 11],
            &[13, 12],
            &[13, 13],
            &[13, 14],
            &[13, 15],
        ];
        for &(slot, h) in &self.items {
            if slot < ITEM_PATHS.len() {
                out.push((ITEM_PATHS[slot], Val::U32(h)));
            }
        }
        out
    }
}

struct AbilitySpec {
    idx: u32,
    name_idx: i32,
    level: i32,
    cooldown: f32,
    mana_cost: i32,
    hidden: bool,
    activated: bool,
    in_phase: bool,
    cast_start: f32,
    override_cast_point: f32,
    channel_start: f32,
    autocast: bool,
}

impl AbilitySpec {
    fn new(idx: u32, name_idx: i32, level: i32) -> Self {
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

    fn fields(&self) -> Vec<FieldWrite> {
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

struct ItemSpec {
    idx: u32,
    name_idx: i32,
    charges: i32,
    initial_charges: i32,
    valueless_charges: i32,
    purchased_price: i32,
    purchase_time: f32,
    sellable: bool,
    force_unsellable: bool,
    in_phase: bool,
    cast_start: f32,
    channel_start: f32,
    owner_pid: u32,
}

impl ItemSpec {
    fn new(idx: u32, name_idx: i32, owner_pid: u32) -> Self {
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

    fn fields(&self) -> Vec<FieldWrite> {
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

struct ExtraTick {
    server_tick: u32,
    updates: Vec<(u32, Vec<FieldWrite>)>,
    extra_msgs: Vec<(u32, Vec<u8>)>,
}

struct SyntheticMatch {
    base_server_tick: u32,
    game_start_time: f32,
    rad_hero: HeroSpec,
    dire_hero: HeroSpec,
    rad_gold: (i32, i32, i32), // (reliable, unreliable, net_worth)
    dire_gold: (i32, i32, i32),
    extra_heroes: Vec<HeroSpec>,
    npcs: Vec<NpcSpec>,
    abilities: Vec<AbilitySpec>,
    items: Vec<ItemSpec>,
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
            game_start_time: 90.0,
            rad_hero: HeroSpec::new(10, rad_class, TEAM_RADIANT, 0),
            dire_hero: HeroSpec::new(11, dire_class, TEAM_DIRE, 1),
            rad_gold: (200, 800, 4000),
            dire_gold: (100, 500, 2000),
            extra_heroes: Vec::new(),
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
            CLS_HERO_PL => 12,
            CLS_HERO_CLOCKWERK => 51,
            CLS_HERO_JUGGERNAUT => 8,
            _ => 1,
        }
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

        let mod_blobs: Vec<Vec<u8>> = self.modifiers.iter().map(ModSpec::encode).collect();
        let mod_keys: Vec<String> = (0..mod_blobs.len()).map(|i| format!("{i}")).collect();
        let mod_pairs: Vec<(&str, Option<&[u8]>)> = mod_keys
            .iter()
            .zip(&mod_blobs)
            .map(|(k, b)| (k.as_str(), Some(b.as_slice())))
            .collect();
        let st_active_mods = create_string_table("ActiveModifiers", &mod_pairs);

        let signon = packet_payload(&[
            (SVC_SERVER_INFO, &server_info),
            (SVC_CREATE_STRING_TABLE, &st_baseline),
            (SVC_CREATE_STRING_TABLE, &st_entity_names),
            (SVC_CREATE_STRING_TABLE, &st_modifier_names),
            (SVC_CREATE_STRING_TABLE, &st_combat_log_names),
            (SVC_CREATE_STRING_TABLE, &st_active_mods),
        ]);

        let gr_fields: Vec<FieldWrite> = vec![
            (&[0], Val::Bool(true)),
            (&[0, 0], Val::I32(5)),
            (&[0, 1], Val::Bool(false)),
            (&[0, 2], Val::I32(0)),
            (&[0, 3], Val::I32(0)),
            (&[0, 4], Val::F32(self.game_start_time)),
            (&[0, 5], Val::F32(0.0)),
            (&[0, 6], Val::I32(0)),
            (&[0, 7], Val::U64(42)),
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

        let mut rad_vis = [0u64; 16];
        let mut dire_vis = [0u64; 16];
        for idx in 10u32..120u32 {
            rad_vis[(idx / 64) as usize] |= 1u64 << (idx % 64);
            dire_vis[(idx / 64) as usize] |= 1u64 << (idx % 64);
        }
        let rad_data_fields: Vec<FieldWrite> = vec![
            (&[0, 0], Val::U64(rad_vis[0])),
            (&[0, 1], Val::U64(rad_vis[1])),
            (&[1, 0, 0], Val::I32(self.rad_gold.0)),
            (&[1, 0, 1], Val::I32(self.rad_gold.1)),
            (&[1, 0, 2], Val::I32(self.rad_gold.2)),
        ];
        let dire_data_fields: Vec<FieldWrite> = vec![
            (&[0, 0], Val::U64(dire_vis[0])),
            (&[0, 1], Val::U64(dire_vis[1])),
            (&[1, 0, 0], Val::I32(self.dire_gold.0)),
            (&[1, 0, 1], Val::I32(self.dire_gold.1)),
            (&[1, 0, 2], Val::I32(self.dire_gold.2)),
        ];

        let mut all_creates: Vec<(u32, u32, Vec<FieldWrite>)> = vec![
            (1, CLS_GAMERULES, gr_fields),
            (2, CLS_PLAYER_RESOURCE, pr_fields),
            (3, CLS_DATA_RADIANT, rad_data_fields),
            (4, CLS_DATA_DIRE, dire_data_fields),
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
            all_creates.push((h.idx, h.class_id, h.fields()));
        }
        for n in &self.npcs {
            all_creates.push((n.idx, n.class_id, n.fields()));
        }
        for a in &self.abilities {
            all_creates.push((a.idx, CLS_ABILITY, a.fields()));
        }
        for it in &self.items {
            all_creates.push((it.idx, CLS_ITEM, it.fields()));
        }
        all_creates.sort_by_key(|(idx, _, _)| *idx);

        let ent_ops: Vec<(u32, EntityOp<'_>)> = all_creates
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
        let pkt_ents1 = encode_packet_entities(&ent_ops, false);
        let net_tick1 = pb_msg(&[pb_varint(1, u64::from(self.base_server_tick))]);
        let mut t1_msgs: Vec<(u32, &[u8])> =
            vec![(NET_TICK, &net_tick1), (SVC_PACKET_ENTITIES, &pkt_ents1)];
        for (k, p) in &self.tick1_msgs {
            t1_msgs.push((*k, p.as_slice()));
        }
        let tick1_pkt = packet_payload(&t1_msgs);

        let mut dem = Vec::new();
        dem.extend_from_slice(b"PBDEMS2\0");
        dem.extend_from_slice(&[0u8; 8]);
        dem.extend(dem_frame(DEM_SIGNON_PACKET, NO_TICK, &signon));
        dem.extend(dem_frame(DEM_SEND_TABLES, NO_TICK, &send_tables));
        dem.extend(dem_frame(DEM_CLASS_INFO, NO_TICK, &class_info));
        dem.extend(dem_frame(DEM_SYNC_TICK, 0, &[]));
        dem.extend(dem_frame(DEM_PACKET, 1, &tick1_pkt));

        let mut demo_tick = 3u32;
        if self.extra_ticks.is_empty() {
            let net_tick2 = pb_msg(&[pb_varint(1, u64::from(self.base_server_tick + 2))]);
            let tick2_pkt = packet_payload(&[(NET_TICK, &net_tick2)]);
            dem.extend(dem_frame(DEM_PACKET, demo_tick, &tick2_pkt));
        } else {
            for extra in self.extra_ticks {
                let net_t = pb_msg(&[pb_varint(1, u64::from(extra.server_tick))]);
                let mut sorted = extra.updates;
                sorted.sort_by_key(|(idx, _)| *idx);
                let ops: Vec<(u32, EntityOp<'_>)> = sorted
                    .iter()
                    .map(|(idx, vals)| {
                        (
                            *idx,
                            EntityOp::Update {
                                values: vals.as_slice(),
                            },
                        )
                    })
                    .collect();
                let pe = (!ops.is_empty()).then(|| encode_packet_entities(&ops, true));
                let mut msgs: Vec<(u32, &[u8])> = vec![(NET_TICK, &net_t)];
                if let Some(ref bytes) = pe {
                    msgs.push((SVC_PACKET_ENTITIES, bytes.as_slice()));
                }
                for (k, p) in &extra.extra_msgs {
                    msgs.push((*k, p.as_slice()));
                }
                let pkt = packet_payload(&msgs);
                dem.extend(dem_frame(DEM_PACKET, demo_tick, &pkt));
                demo_tick += 2;
            }
        }
        let last_srv = self.base_server_tick + 200;
        let net_end = pb_msg(&[pb_varint(1, u64::from(last_srv))]);
        let end_pkt = packet_payload(&[(NET_TICK, &net_end)]);
        dem.extend(dem_frame(DEM_PACKET, demo_tick, &end_pkt));
        dem.extend(dem_frame(DEM_STOP, demo_tick + 2, &[]));
        dem
    }
}

struct DecodedReplay {
    snapshots: Vec<WorldView>,
    events: Vec<(u32, Vec<EventKind>)>,
    side_facts: Vec<SideFacts>,
    pauses: Vec<(u32, PauseView)>,
    records: Vec<ReplayRecord>,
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
        "bota-parity-projection-{}-{seq}.brp",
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
    let mut side_facts = Vec::new();
    let mut pauses = Vec::new();
    let mut records = Vec::new();

    loop {
        let Some(record) = reader.next_message::<ReplayRecord>().expect("decode") else {
            let n = unpacked.read(&mut chunk).expect("decompress");
            if n == 0 {
                break;
            }
            reader.push(&chunk[..n]);
            continue;
        };
        records.push(record.clone());

        if let Some(proj_r) = rad_proj.project_record(&record)
            && let Some(ts) = team_sessions.as_mut()
        {
            ts[0]
                .ingest(proj_r, &mut ())
                .expect("Radiant ClientSession must validate");
        }
        if let Some(proj_d) = dire_proj.project_record(&record)
            && let Some(ts) = team_sessions.as_mut()
        {
            ts[1]
                .ingest(proj_d, &mut ())
                .expect("Dire ClientSession must validate");
        }

        match record {
            ReplayRecord::SideFacts(facts) => side_facts.push(facts),
            ReplayRecord::Msg(msg) => {
                if let ServerMsg::MatchStart { ref info } = msg {
                    let st = MatchStatic::new(info).expect("MatchStatic");
                    full_session = Some(ClientSession::spectator(
                        st.clone(),
                        SessionOptions::default(),
                    ));
                    team_sessions = Some([
                        ClientSession::seat(st.clone(), SlotId(0), None, SessionOptions::default())
                            .expect("rad seat session"),
                        ClientSession::seat(
                            st.clone(),
                            st.roster()
                                .iter()
                                .find(|p| p.team == Team::Dire)
                                .expect("dire pick")
                                .slot,
                            None,
                            SessionOptions::default(),
                        )
                        .expect("dire seat session"),
                    ]);
                } else if let Some(s) = full_session.as_mut() {
                    s.ingest(msg.clone(), &mut ())
                        .expect("full ClientSession must validate");
                }
                match msg {
                    ServerMsg::Snapshot { view } => snapshots.push(view),
                    ServerMsg::Events { tick, events: evs } => events.push((tick, evs)),
                    ServerMsg::PauseChanged { tick, pause } => pauses.push((tick, pause)),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    DecodedReplay {
        snapshots,
        events,
        side_facts,
        pauses,
        records,
    }
}

#[test]
fn player_death_cost_and_death_time_match_economy_rules() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    m.rad_hero.level = 12;
    m.rad_hero.respawn_penalty = 25;
    m.rad_gold = (500, 1200, 8000); // death_cost = min(8000 / 40, 1200) = 200
    m.dire_hero.level = 6;
    m.dire_gold = (500, 40, 8000); // capped by unreliable gold = 40

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let rad = view.player(SlotId(0)).expect("Radiant seat");
    let dire = view
        .players
        .iter()
        .find(|p| p.team == Team::Dire)
        .expect("Dire seat");

    assert_eq!(rad.death_cost, Some(200));
    assert_eq!(dire.death_cost, Some(40));
    assert_eq!(
        rad.death_time,
        Some(bota_core::respawn_wait(12, 25 * 30, false))
    );
    assert_eq!(dire.death_time, Some(bota_core::respawn_wait(6, 0, false)));
}

#[test]
fn unit_deny_eligibility_matches_creep_tower_and_hero_debuff_rules() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let creep_name = m.add_entity_name("npc_dota_creep_goodguys_melee");
    let tower_name = m.add_entity_name("npc_dota_goodguys_tower1_mid");
    let doom_mod = m.add_modifier_name("modifier_doom_bringer_doom");

    // Low-HP Radiant lane creep (<50%) -> deniable by any ally.
    let mut low_creep = NpcSpec::new(20, CLS_CREEP_LANE, TEAM_RADIANT, (100.0, 0.0));
    low_creep.hp = 200;
    low_creep.max_hp = 550;
    low_creep.name_idx = Some(creep_name);
    // Healthy Radiant lane creep (>=50%) -> not deniable.
    let mut full_creep = NpcSpec::new(21, CLS_CREEP_LANE, TEAM_RADIANT, (200.0, 0.0));
    full_creep.hp = 500;
    full_creep.max_hp = 550;
    full_creep.name_idx = Some(creep_name);
    // Low-HP Radiant tower (<10%) -> deniable by any ally.
    let mut low_tower = NpcSpec::new(22, CLS_TOWER, TEAM_RADIANT, (-1544.0, -1408.0));
    low_tower.hp = 150;
    low_tower.max_hp = 1800;
    low_tower.name_idx = Some(tower_name);
    // Attack-immune low creep -> not AnyAlly.
    let mut immune_creep = NpcSpec::new(23, CLS_CREEP_LANE, TEAM_RADIANT, (300.0, 0.0));
    immune_creep.hp = 100;
    immune_creep.max_hp = 550;
    immune_creep.state64 = S2_ATTACK_IMMUNE;
    immune_creep.name_idx = Some(creep_name);
    m.npcs = vec![low_creep, full_creep, low_tower, immune_creep];

    // Radiant hero <25% HP with Doom -> deniable by any ally.
    m.rad_hero.hp = 200;
    m.rad_hero.max_hp = 1000;
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(10, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: doom_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: 16.0,
        caster_handle: Some(Handle::new(11, 1).raw()),
        ability_handle: None,
    });

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let deny_of = |idx: u32| {
        view.units
            .iter()
            .find(|u| u.id.idx == idx)
            .expect("unit present")
            .deny
            .clone()
    };

    assert_eq!(deny_of(20), Some(DenyEligibility::AnyAlly));
    assert_eq!(deny_of(21), None);
    assert_eq!(deny_of(22), Some(DenyEligibility::AnyAlly));
    assert_eq!(deny_of(23), None);
    assert_eq!(deny_of(10), Some(DenyEligibility::AnyAlly));
}

#[test]
fn objective_readiness_covers_shrine_outpost_watcher_and_twin_gate() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    // 7:10 game time -> shrines activated once (7:00 = 420s after 90s horn = 510s).
    m.base_server_tick = 520 * 30;
    m.game_start_time = 90.0;

    let guard_mod = m.add_modifier_name("modifier_watch_tower_invulnerable");
    let lamp_off_mod = m.add_modifier_name("modifier_lamp_off");

    let shrine = NpcSpec::new(30, CLS_SHRINE, TEAM_NEUTRAL, (500.0, 500.0));
    let mut open_outpost = NpcSpec::new(31, CLS_OUTPOST, TEAM_RADIANT, (600.0, 500.0));
    open_outpost.state64 = S2_INVULNERABLE;
    let mut guarded_outpost = NpcSpec::new(32, CLS_OUTPOST, TEAM_DIRE, (700.0, 500.0));
    guarded_outpost.state64 = S2_INVULNERABLE;
    let mut lit_watcher = NpcSpec::new(33, CLS_WATCHER, TEAM_NEUTRAL, (800.0, 500.0));
    lit_watcher.fow_team = TEAM_RADIANT;
    let off_watcher = NpcSpec::new(34, CLS_WATCHER, TEAM_NEUTRAL, (900.0, 500.0));
    let gate_a = NpcSpec::new(35, CLS_TWIN_GATE, TEAM_NEUTRAL, (-6000.0, 6000.0));
    let gate_b = NpcSpec::new(36, CLS_TWIN_GATE, TEAM_NEUTRAL, (6000.0, -6000.0));
    m.npcs = vec![
        shrine,
        open_outpost,
        guarded_outpost,
        lit_watcher,
        off_watcher,
        gate_a,
        gate_b,
    ];
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(32, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: guard_mod,
        ability_level: 0,
        creation_time: 90.0,
        duration: -1.0,
        caster_handle: None,
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(34, 1).raw(),
        index: 1,
        serial_num: 2,
        modifier_class: lamp_off_mod,
        ability_level: 0,
        creation_time: 515.0,
        duration: 120.0,
        caster_handle: None,
        ability_handle: None,
    });

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let ready_of = |idx: u32| {
        view.units
            .iter()
            .find(|u| u.id.idx == idx)
            .expect("objective present")
            .objective_ready
    };

    assert_eq!(
        ready_of(30),
        Some(ObjectiveReadiness {
            radiant: true,
            dire: true,
        })
    );
    assert_eq!(
        ready_of(31),
        Some(ObjectiveReadiness {
            radiant: false,
            dire: true,
        })
    );
    assert_eq!(
        ready_of(32),
        Some(ObjectiveReadiness {
            radiant: false,
            dire: false,
        })
    );
    assert_eq!(
        ready_of(33),
        Some(ObjectiveReadiness {
            radiant: false,
            dire: true,
        })
    );
    assert_eq!(
        ready_of(34),
        Some(ObjectiveReadiness {
            radiant: false,
            dire: false,
        })
    );
    assert_eq!(
        ready_of(35),
        Some(ObjectiveReadiness {
            radiant: true,
            dire: true,
        })
    );
}

#[test]
fn item_sell_price_and_alternate_action_match_shop_rules() {
    let mut m = SyntheticMatch::new(CLS_HERO_CLOCKWERK, CLS_HERO_LINA);
    m.base_server_tick = 200 * 30; // now_secs = 200.0
    m.game_start_time = 90.0;

    let blink_name = m.add_entity_name("item_blink");
    let force_name = m.add_entity_name("item_force_staff");
    let chainmail_name = m.add_entity_name("item_chainmail");
    let tp_name = m.add_entity_name("item_tpscroll");

    // Fresh Blink (bought 2s ago -> full 2250g refund, Fountain alternate action).
    let mut blink = ItemSpec::new(40, blink_name, 0);
    blink.purchased_price = 2250;
    blink.purchase_time = 198.0;
    // Stale Force Staff (bought 40s ago -> 50% refund = 1100g, SelfUnit alternate action).
    let mut force = ItemSpec::new(41, force_name, 0);
    force.purchased_price = 2200;
    force.purchase_time = 160.0;
    // Clockwerk Chainmail -> promoted to Aim::Unit + SelfUnit alternate action.
    let mut chainmail = ItemSpec::new(42, chainmail_name, 0);
    chainmail.purchased_price = 550;
    chainmail.purchase_time = 150.0;
    // Free TP scroll (valueless_charges = 1, force_unsellable = true -> sell_price: None, Fountain alt).
    let mut tp = ItemSpec::new(43, tp_name, 0);
    tp.charges = 1;
    tp.initial_charges = 1;
    tp.valueless_charges = 1;
    tp.force_unsellable = true;

    m.items = vec![blink, force, chainmail, tp];
    m.rad_hero.items = vec![
        (0, Handle::new(40, 1).raw()),
        (1, Handle::new(41, 1).raw()),
        (2, Handle::new(42, 1).raw()),
        (15, Handle::new(43, 1).raw()),
    ];

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let hero = view
        .units
        .iter()
        .find(|u| u.id.idx == 10)
        .expect("Clockwerk");

    let item0 = hero.items[0].as_ref().expect("Blink");
    assert_eq!(item0.sell_price, Some(2250));
    assert_eq!(item0.alternate_action, Some(AlternateAction::Fountain));

    let item1 = hero.items[1].as_ref().expect("Force Staff");
    assert_eq!(item1.sell_price, Some(1100));
    assert_eq!(item1.alternate_action, Some(AlternateAction::SelfUnit));

    let item2 = hero.items[2].as_ref().expect("Chainmail");
    assert_eq!(item2.sell_price, Some(275));
    assert_eq!(item2.alternate_action, Some(AlternateAction::SelfUnit));

    let tp_view = hero.town_portal.as_ref().expect("TP scroll");
    assert_eq!(tp_view.sell_price, None);
    assert_eq!(tp_view.alternate_action, Some(AlternateAction::Fountain));
}

#[test]
fn ability_enabled_and_alternate_action_reflect_activation_and_targeting() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_JUGGERNAUT);
    let am_break = m.add_entity_name("antimage_mana_break");
    let am_blink = m.add_entity_name("antimage_blink");
    let jugg_spin = m.add_entity_name("juggernaut_blade_fury");
    let jugg_omni = m.add_entity_name("juggernaut_omni_slash");

    // Passive ability -> enabled: Some(false)
    let ab_break = AbilitySpec::new(50, am_break, 1);
    // Learned active Blink -> enabled: Some(true), alternate_action: Some(Fountain)
    let ab_blink = AbilitySpec::new(51, am_blink, 2);
    // Unlearned Blade Fury (level 0) -> enabled: Some(false)
    let ab_spin = AbilitySpec::new(52, jugg_spin, 0);
    // Learned Omnislash deactivated by server (`m_bActivated = false`) -> enabled: Some(false)
    let mut ab_omni = AbilitySpec::new(53, jugg_omni, 1);
    ab_omni.activated = false;

    m.abilities = vec![ab_break, ab_blink, ab_spin, ab_omni];
    m.rad_hero.abilities = vec![Handle::new(50, 1).raw(), Handle::new(51, 1).raw()];
    m.dire_hero.abilities = vec![Handle::new(52, 1).raw(), Handle::new(53, 1).raw()];

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let am = view.units.iter().find(|u| u.id.idx == 10).expect("AM");
    let jugg = view.units.iter().find(|u| u.id.idx == 11).expect("Jugg");

    let find_ab = |u: &bota_proto::UnitView, id: AbilityId| {
        u.abilities
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .expect("ability present")
    };

    assert_eq!(find_ab(am, AbilityId::MANA_BREAK).enabled, Some(false));
    assert_eq!(find_ab(am, AbilityId::ANTIMAGE_BLINK).enabled, Some(true));
    assert_eq!(
        find_ab(am, AbilityId::ANTIMAGE_BLINK).alternate_action,
        Some(AlternateAction::Fountain)
    );
    assert_eq!(find_ab(jugg, AbilityId::BLADE_FURY).enabled, Some(false));
    assert_eq!(find_ab(jugg, AbilityId::OMNISLASH).enabled, Some(false));
}

#[test]
fn unit_action_phase_active_item_and_activity_reflect_combat_and_movement() {
    let mut m = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    m.base_server_tick = 100 * 30; // now_secs = 100.0
    m.game_start_time = 90.0;

    let tp_name = m.add_entity_name("item_tpscroll");
    let mut tp = ItemSpec::new(40, tp_name, 0);
    tp.charges = 1;
    tp.channel_start = 99.5; // channeling TP for 0.5s = 15 ticks

    m.items = vec![tp];
    m.rad_hero.items = vec![(15, Handle::new(40, 1).raw())];
    m.rad_hero.move_speed = 550;
    m.rad_hero.state64 = S2_FLYING;

    // Dire AM is mid-attack windup (`m_NetworkActivity = 1503`, last attack was long ago).
    m.dire_hero.network_activity = 1503;
    m.dire_hero.last_attack_time = 90.0;

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let lina = view.units.iter().find(|u| u.id.idx == 10).expect("Lina");
    let am = view.units.iter().find(|u| u.id.idx == 11).expect("AM");

    assert_eq!(lina.active_item, Some(ItemSlot(15)));
    assert_eq!(
        lina.action_phase.map(|p| p.phase),
        Some(UnitActionPhase::Channel)
    );
    assert_ne!(lina.activity.modifiers.bits & ActivityFlags::FLYING, 0);
    assert_ne!(lina.activity, ActivityView::default());

    assert_eq!(
        am.action_phase.map(|p| p.phase),
        Some(UnitActionPhase::AttackWindup)
    );
    assert_ne!(am.activity, ActivityView::default());
}

#[test]
fn unit_template_and_summoned_by_identify_models_and_causes() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let creep_name = m.add_entity_name("npc_dota_creep_goodguys_melee");
    let tower_name = m.add_entity_name("npc_dota_goodguys_tower1_mid");
    let obs_name = m.add_entity_name("npc_dota_observer_wards");
    let plague_name = m.add_entity_name("npc_dota_venomancer_plague_ward_1");
    let plague_ab_name = m.add_entity_name("venomancer_plague_ward");
    let kill_mod = m.add_modifier_name("modifier_kill");

    let mut creep = NpcSpec::new(20, CLS_CREEP_LANE, TEAM_RADIANT, (100.0, 0.0));
    creep.name_idx = Some(creep_name);
    let mut tower = NpcSpec::new(21, CLS_TOWER, TEAM_RADIANT, (-1544.0, -1408.0));
    tower.name_idx = Some(tower_name);
    let mut ward = NpcSpec::new(22, CLS_WARD_OBS, TEAM_RADIANT, (200.0, 0.0));
    ward.name_idx = Some(obs_name);
    ward.owner_handle = Handle::new(10, 1).raw();
    let mut plague = NpcSpec::new(23, CLS_PLAGUE_WARD, TEAM_RADIANT, (300.0, 0.0));
    plague.name_idx = Some(plague_name);
    plague.owner_handle = Handle::new(10, 1).raw();

    m.npcs = vec![creep, tower, ward, plague];
    m.abilities = vec![AbilitySpec::new(50, plague_ab_name, 1)];
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(23, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: kill_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: 40.0,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: Some(Handle::new(50, 1).raw()),
    });

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let unit = |idx: u32| view.units.iter().find(|u| u.id.idx == idx).expect("unit");

    assert_eq!(
        unit(10).template,
        UnitTemplateId::of_key("npc_dota_hero_antimage")
    );
    assert_eq!(
        unit(20).template,
        UnitTemplateId::of_key("npc_dota_creep_goodguys_melee")
    );
    assert_eq!(
        unit(21).template,
        UnitTemplateId::of_key("npc_dota_goodguys_tower1_mid")
    );
    assert_eq!(
        unit(22).summoned_by,
        Some(Inflictor::Item(ItemId::OBSERVER_WARD))
    );
    assert_eq!(
        unit(23).summoned_by,
        Some(Inflictor::Ability(AbilityId::PLAGUE_WARD))
    );
}

#[test]
fn illusion_emits_side_facts_images_before_snapshot() {
    let mut m = SyntheticMatch::new(CLS_HERO_PL, CLS_HERO_LINA);
    let ill_mod = m.add_modifier_name("modifier_illusion");

    // Cross-hero illusion on Radiant replicating Dire's Lina (idx 11).
    let mut ill = HeroSpec::new(12, CLS_HERO_LINA, TEAM_RADIANT, 0);
    ill.pos = (200.0, 200.0);
    ill.replicating_handle = Handle::new(11, 1).raw();
    m.extra_heroes.push(ill);
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(12, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: ill_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: 20.0,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: None,
    });

    let replay = convert_and_validate(m.build());
    assert!(
        !replay.side_facts.is_empty(),
        "illusion tick must emit ReplayRecord::SideFacts"
    );
    let first_tick = replay.snapshots[0].tick;
    let facts = replay
        .side_facts
        .iter()
        .find(|f| f.tick == first_tick)
        .expect("SideFacts matching snapshot tick");
    assert_eq!(
        facts.images,
        vec![(
            EntityId {
                idx: 12,
                generation: 1
            },
            EntityId {
                idx: 11,
                generation: 1
            }
        )]
    );

    let facts_pos = replay
        .records
        .iter()
        .position(|r| matches!(r, ReplayRecord::SideFacts(f) if f.tick == first_tick))
        .expect("SideFacts record");
    let snap_pos = replay
        .records
        .iter()
        .position(|r| matches!(r, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if view.tick == first_tick))
        .expect("Snapshot record");
    assert_eq!(
        facts_pos + 1,
        snap_pos,
        "SideFacts must immediately precede its Snapshot"
    );
}

#[test]
fn shrine_and_lotus_pool_populate_gathering_progress() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    // 7:10 game time -> Shrine ready, Lotus pool has a lotus item.
    m.base_server_tick = 520 * 30;
    m.game_start_time = 90.0;

    let lotus_name = m.add_entity_name("item_famango");
    let mut lotus_item = ItemSpec::new(45, lotus_name, 0);
    lotus_item.charges = 1;
    m.items.push(lotus_item);

    // Radiant hero stands right next to Shrine; Dire hero stands right next to Lotus Pool.
    m.rad_hero.pos = (500.0, 500.0);
    m.dire_hero.pos = (-500.0, -500.0);
    let shrine = NpcSpec::new(30, CLS_SHRINE, TEAM_NEUTRAL, (500.0, 500.0));
    let mut pool = NpcSpec::new(31, CLS_LOTUS_POOL, TEAM_NEUTRAL, (-500.0, -500.0));
    pool.items = vec![(0, Handle::new(45, 1).raw())];
    m.npcs = vec![shrine, pool];

    m.extra_ticks.push(ExtraTick {
        server_tick: 520 * 30 + 2,
        updates: Vec::new(),
        extra_msgs: Vec::new(),
    });
    m.extra_ticks.push(ExtraTick {
        server_tick: 520 * 30 + 4,
        updates: Vec::new(),
        extra_msgs: Vec::new(),
    });

    let replay = convert_and_validate(m.build());
    let last = replay.snapshots.last().expect("snapshot");
    let shrine_u = last.units.iter().find(|u| u.id.idx == 30).expect("Shrine");
    let pool_u = last.units.iter().find(|u| u.id.idx == 31).expect("Pool");

    let sg = shrine_u.gathering.expect("Shrine gathering progress");
    assert_eq!(sg.side, Team::Radiant);
    assert!(sg.progress > 0 && sg.progress <= sg.ticks);
    assert_eq!(sg.ticks, bota_core::SHRINE_COUNTDOWN_TICKS);

    let pg = pool_u.gathering.expect("Lotus Pool gathering progress");
    assert_eq!(pg.side, Team::Dire);
    assert!(pg.progress > 0 && pg.progress <= pg.ticks);
    assert_eq!(pg.ticks, bota_core::FIRST_PLUCK_TICKS);
}

#[test]
fn ability_cast_event_populates_spatial_details_and_pause_tracks_pauser() {
    let mut m = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    m.base_server_tick = 100 * 30;
    m.game_start_time = 90.0;

    let lina_cl = m.add_combat_log_name("npc_dota_hero_lina");
    let am_cl = m.add_combat_log_name("npc_dota_hero_antimage");
    let laguna_cl = m.add_combat_log_name("lina_laguna_blade");

    // Emit CombatLog ABILITY with target, level=2, location=(400, 300), visible to both teams.
    let cl_ability = pb_msg(&[
        pb_varint(1, 5), // DOTA_COMBATLOG_ABILITY
        pb_varint(2, u64::from(am_cl)),
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(6, u64::from(laguna_cl)),
        pb_varint(8, 1),  // is_attacker_hero
        pb_varint(10, 1), // is_target_hero
        pb_varint(11, 1), // visible radiant
        pb_varint(12, 1), // visible dire
        pb_f32(15, 100.0),
        pb_varint(20, 2), // ability_level = 2
        pb_f32(21, 400.0),
        pb_f32(22, 300.0),
        pb_varint(28, TEAM_RADIANT as u64),
        pb_varint(29, TEAM_DIRE as u64),
    ]);
    m.tick1_msgs
        .push((DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_ability));

    // Tick 2: player 0 sends ChatEvent PAUSED and game enters pause.
    let chat_paused = pb_msg(&[
        pb_varint(1, 34), // CHAT_MESSAGE_PAUSED
        pb_sint32(3, 0),  // playerid_1 = 0 -> SlotId(0)
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 100 * 30 + 2,
        updates: vec![(
            1,
            vec![
                (&[0, 1], Val::Bool(true)),
                (&[0, 3], Val::I32(100 * 30 + 2)),
            ],
        )],
        extra_msgs: vec![(DOTA_UM_CHAT_EVENT, chat_paused)],
    });
    // Tick 3: unpause.
    m.extra_ticks.push(ExtraTick {
        server_tick: 100 * 30 + 62,
        updates: vec![(
            1,
            vec![
                (&[0, 1], Val::Bool(false)),
                (&[0, 2], Val::I32(60)),
                (&[0, 3], Val::I32(0)),
            ],
        )],
        extra_msgs: Vec::new(),
    });

    let replay = convert_and_validate(m.build());
    let cast_ev = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::AbilityCast {
                ability,
                point,
                target,
                facing,
                level,
                audience,
                ..
            } if *ability == AbilityId::LAGUNA_BLADE => Some((
                *point,
                target.as_deref().copied(),
                *facing,
                *level,
                *audience,
            )),
            _ => None,
        })
        .expect("AbilityCast event for Laguna Blade");

    assert!(cast_ev.0.is_some(), "AbilityCast must carry cast point");
    assert_eq!(
        cast_ev.1,
        Some(EntityId {
            idx: 11,
            generation: 1
        }),
        "AbilityCast must resolve target unit"
    );
    assert!(cast_ev.2.is_some(), "AbilityCast must carry caster facing");
    assert_eq!(cast_ev.3, Some(2), "AbilityCast must carry ability level");
    assert!(cast_ev.4.is_some(), "AbilityCast must carry SceneAudience");

    assert!(
        replay.pauses.len() >= 2,
        "pause entry and unpause must emit PauseChanged"
    );
    assert_eq!(
        replay.pauses[0].1.paused_by,
        Some(SlotId(0)),
        "pause entry must attribute paused_by from CHAT_MESSAGE_PAUSED"
    );
    assert_eq!(
        replay.pauses[1].1.paused_by,
        Some(SlotId(0)),
        "pause resume must preserve paused_by"
    );
}
