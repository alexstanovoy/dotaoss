//! Lua source and filtered game-state variations through the public binding API.
#![no_main]
use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{BotSeat, GcStress, Keys, Limits, LuaTeam, ModuleBank, ScriptKind};
use dotaoss_proto::{EventKind, HeroId, ItemId, Order, ServerMsg, SlotId, Team};
use libfuzzer_sys::fuzz_target;
use std::sync::{Mutex, OnceLock};
#[path = "../../tests/support/mod.rs"]
mod support;

fn fresh() -> BotSession {
    static INITIAL: OnceLock<Mutex<BotSession>> = OnceLock::new();
    INITIAL
        .get_or_init(|| {
            let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
            let buy = support::issue(
                &mut sessions[0],
                IssuedOrder::hero(Order::Buy {
                    item: ItemId::HEALING_SALVE,
                }),
            );
            let streams = local.step(&[&[buy], &[]]).expect("fixture step");
            for (session, stream) in sessions.iter_mut().zip(streams) {
                support::fold(session, stream);
            }
            assert!(
                sessions[0]
                    .own_hero()
                    .expect("hero")
                    .items
                    .iter()
                    .flatten()
                    .any(|item| item.id == ItemId::HEALING_SALVE),
                "fixture owns an active item handle"
            );
            Mutex::new(sessions.remove(0))
        })
        .lock()
        .expect("one fuzzing thread")
        .clone()
}
fuzz_target!(|data: &[u8]| {
    if data.len() < 32 || data.len() > 8192 {
        return;
    }
    let limits = Limits::DEFAULT
        .with_fuel_per_call(20_000)
        .with_fuel_per_tick(80_000)
        .with_memory(32 << 20)
        .with_string_length(4096)
        .with_module_size(8192)
        .with_scripts_size(32768)
        .with_module_count(64)
        .with_syntax_depth(32)
        .with_pattern_depth(32)
        .with_call_depth(256);
    let mut lua = LuaTeam::new(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        limits,
        Keys {
            hash: [17, 19],
            random: 23,
        },
    )
    .expect("bounded team");
    let mut modules = ModuleBank::new(limits);
    if data[1] % 3 != 1 {
        modules.prepare_workshop();
    }
    modules
        .insert("bots/module", b"return {number=17}")
        .expect("fixture module");
    lua.set_modules(modules).expect("module budget");
    let source = if data[0] & 1 == 0 {
        data[32..].to_vec()
    } else if data[31] & 32 != 0 {
        structured_team(data)
    } else {
        structured(data)
    };
    let kind = if data[31] & 32 != 0 {
        ScriptKind::TeamDesires
    } else if data[31] & 128 == 0 {
        ScriptKind::Takeover
    } else {
        ScriptKind::Mode(1)
    };
    if lua
        .add_script(SlotId::of::<0>(), kind, "fuzz", &source)
        .is_err()
    {
        return;
    }
    lua.set_gc_stress(match data[1] % 3 {
        0 => GcStress::Off,
        1 => GcStress::Full,
        _ => GcStress::Incremental,
    });
    let mut session = fresh();
    for frame in 0..2u32 {
        let mut view = session.current().expect("fixture view").clone();
        view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(
            if frame > 0 && data[29] & 1 != 0 {
                20_000
            } else {
                1
            },
        ));
        view.units
            .retain(|unit| unit.kind != dotaoss_proto::UnitKind::CreepMelee);
        if let Some(actor) = session.own_hero() {
            for index in 0..u32::from(data[30] % 41) {
                let mut creep = actor.clone();
                creep.id = dotaoss_proto::EntityId::new(100_000 + frame * 64 + index, 0);
                creep.kind = dotaoss_proto::UnitKind::CreepMelee;
                creep.team = Team::Dire;
                creep.hero = None;
                creep.owner = None;
                creep.abilities.clear();
                creep.items.clear();
                creep.town_portal = None;
                creep.effects.clear();
                if let Some(queue) = creep.queue_mut() {
                    queue.clear();
                }
                creep.pos.x.raw += (index as i32 % 7) * 40 * 65536;
                creep.pos.y.raw += (index as i32 / 7) * 40 * 65536;
                view.units.push(creep);
            }
        }
        view.units.sort_by_key(|unit| unit.id);
        for (index, unit) in view.units.iter_mut().enumerate() {
            let byte = data[2 + index % 28];
            unit.hp = 1 + i32::from(byte) * 3;
            unit.max_hp = unit.max_hp.max(unit.hp);
            unit.mana = i32::from(byte);
            unit.max_mana = unit.max_mana.max(unit.mana);
            if data[31] & 64 != 0 {
                unit.armor = dotaoss_proto::Fixed::MIN;
                unit.attack_damage = i32::MAX;
                unit.attack_damage_min = i32::MAX;
                unit.attack_damage_max = i32::MAX;
                unit.max_hp = 40_000;
                unit.statuses.bits &= !dotaoss_proto::StatusFlags::INVULNERABLE;
            }
            for ability in &mut unit.abilities {
                ability.set_cooldown_left(dotaoss_proto::Ticks::new(u32::from(byte % 3)));
            }
        }
        let tick = view.tick;
        let events = if data[31] & 2 != 0 {
            view.units
                .iter()
                .find(|unit| unit.hero.is_some())
                .map(|unit| EventKind::AttackLaunched {
                    attacker: unit.id,
                    target: if data[31] & 4 != 0 {
                        view.units.last().map(|unit| unit.id)
                    } else {
                        None
                    },
                })
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        if session
            .ingest(
                ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
                    tick,
                    Team::Radiant,
                    view,
                    events,
                    Vec::new(),
                ))),
                &mut (),
            )
            .is_err()
        {
            return;
        }
        if let Ok(turn) = lua.think(&session) {
            assert_eq!(turn.bots.len(), 1);
            assert!(turn.bots[0].orders.len() <= 64);
        }
    }
});
fn structured(data: &[u8]) -> Vec<u8> {
    let values = [
        "nil",
        "false",
        "true",
        "0",
        "-1",
        "1e308",
        "0/0",
        "math.huge",
        "'x'",
        "{}",
        "bot",
        "Vector(0,0,0)",
        "ability",
        "item",
        "courier",
    ];
    let methods = [
        "GetHealth",
        "IsNull",
        "GetItemInSlot",
        "GetNearbyHeroes",
        "GetNearbyCreeps",
        "GetNearbyTowers",
        "FindAoELocation",
        "SetTarget",
        "SetNextItemPurchaseValue",
        "Action_MoveToLocation",
        "Action_AttackUnit",
        "Action_UseAbility",
        "Action_UseAbilityOnEntity",
        "ActionImmediate_PurchaseItem",
        "GetEstimatedDamageToTarget",
        "GetMaxHealth",
        "IsAlive",
        "GetLevel",
        "GetUnitName",
        "GetGold",
        "GetRespawnTime",
        "GetLocation",
        "DistanceFromFountain",
        "GetActiveMode",
        "GetActiveModeDesire",
        "GetTarget",
        "CanBeSeen",
        "IsHero",
        "IsInvulnerable",
        "IsMagicImmune",
        "HasScepter",
        "WasRecentlyDamagedByHero",
        "Action_ClearActions",
        "ActionImmediate_LevelAbility",
        "Action_AttackMove",
        "GetAbilityInSlot",
        "WasRecentlyDamagedByAnyHero",
        "WasRecentlyDamagedByTower",
        "IsFacingLocation",
        "ActionImmediate_Courier",
        "GetDifficulty",
        "GetLastAttackTime",
        "GetNetWorth",
        "GetCourierValue",
        "IsHexed",
        "IsMuted",
        "IsNightmared",
        "IsAncientCreep",
        "IsBuilding",
        "IsCourier",
        "GetRawOffensivePower",
        "GetNearbyBarracks",
        "ActionQueue_MoveToLocation",
        "ActionQueue_UseAbility",
        "ActionQueue_UseAbilityOnEntity",
        "ActionQueue_UseAbilityOnLocation",
        "ActionQueue_UseAbilityOnTree",
        "ActionQueue_AttackMove",
        "ActionPush_UseAbility",
        "Action_PickUpRune",
        "Action_PickUpItem",
        "Action_DropItem",
        "Action_MoveToUnit",
        "ActionImmediate_SellItem",
        "ActionImmediate_DisassembleItem",
        "IsAttackImmune",
        "IsBlind",
        "IsDominated",
        "GetSpellAmp",
        "GetOffensivePower",
        "GetMagicResist",
        "GetNearbyFillers",
        "WasRecentlyDamagedByPlayer",
    ];
    let value = |index: usize| values[usize::from(data[index]) % values.len()];
    let method = methods[usize::from(data[3]) % methods.len()];
    let ability_methods = [
        "GetName",
        "GetLevel",
        "GetCastRange",
        "GetAbilityDamage",
        "GetSpecialValueInt",
        "IsFullyCastable",
        "CanAbilityBeUpgraded",
        "GetCastPoint",
        "GetBehavior",
        "GetToggleState",
        "GetAutoCastState",
        "GetMaxLevel",
        "IsPassive",
        "IsHidden",
        "IsChanneling",
        "GetSpecialValueFloat",
        "GetDamageType",
        "GetAOERadius",
        "GetCooldown",
        "GetDuration",
        "GetHeroLevelRequiredToUpgrade",
        "GetTargetTeam",
        "GetTargetType",
        "GetTargetFlags",
        "IsActivated",
        "IsItem",
        "ToggleAutoCast",
    ];
    let ability_method = ability_methods[usize::from(data[7]) % ability_methods.len()];
    let globals = [
        "GetHeroPickState",
        "IsTeamPlayer",
        "IsPlayerInHeroSelectionControl",
        "GetItemComponents",
        "GetLaneFrontLocation",
        "RandomInt",
        "RandomVector",
        "RollPercentage",
        "GetAmountAlongLane",
        "GetLaneFrontAmount",
        "GetRoshanDesire",
        "GetRuneSpawnLocation",
        "GetRuneStatus",
        "GetRuneType",
        "GetRuneTimeSinceSeen",
        "IsLocationPassable",
        "PointToLineDistance",
        "InstallChatCallback",
        "GetWorldBounds",
        "GetShrine",
        "GetCourierState",
        "IsCMBannedHero",
        "IsCMPickedHero",
        "GetCMCaptain",
        "SetCMCaptain",
        "GetCMPhaseTimeRemaining",
        "IsInCMBanPhase",
        "IsInCMPickPhase",
        "CMBanHero",
        "CMPickHero",
        "IsItemPurchasedFromSecretShop",
        "GetHeroKills",
        "GetHeroAssists",
        "IsCourierAvailable",
        "IsFlyingCourier",
        "GetDroppedItemList",
        "GetNeutralSpawners",
        "GetRoshanKillTime",
        "GetLinearProjectiles",
        "GetIncomingTeleports",
    ];
    let global = globals[usize::from(data[8]) % globals.len()];
    format!(
        r#"function Think()
        local bot=GetBot()
        local ability=bot:GetAbilityByName('nevermore_shadowraze1')
        local item=bot:GetItemInSlot(0)
        local courier=GetCourier(0)
        local a,b,c={},{},{}
        pcall(function() bot:{}(a,b,c,a,b,c,a) end)
        pcall(function() ability:{}(a,b,c) end)
        pcall(function() item:{}(a,b,c) end)
        pcall(function() {}(a,b,c) end)
        pcall(function() bot:ActionImmediate_Courier(courier, {}, nil, nil) end)
        pcall(function() return Vector(1,2,3)*a end)
        collectgarbage()
        assert(require('bots/module').number==17)
    end"#,
        value(4),
        value(5),
        value(6),
        method,
        ability_method,
        ability_method,
        global,
        data[9] % 8
    )
    .into_bytes()
}

fn structured_team(data: &[u8]) -> Vec<u8> {
    let values = [
        "nil",
        "false",
        "true",
        "0",
        "-0.0",
        "0.5",
        "1",
        "-1",
        "1e308",
        "0/0",
        "math.huge",
        "'x'",
        "{}",
        "bot",
        "Vector(0,0,0)",
    ];
    let value = |index: usize| values[usize::from(data[index]) % values.len()];
    let extra = if data[31] & 8 == 0 { "nil" } else { value(7) };
    let unrelated = if data[31] & 16 == 0 {
        ""
    } else {
        "function UpdateRoshanDesire() error('unrelated team hook') end"
    };
    format!("local bot=GetBot() function UpdatePushLaneDesires() return {{{},{},{},{}}} end function UpdateDefendLaneDesires() return {{{},{},{}}} end {}", value(4), value(5), value(6), extra, value(8), value(9), value(10), unrelated).into_bytes()
}
