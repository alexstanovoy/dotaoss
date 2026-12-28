#![cfg(kani)]
//! Bounded Kani formal proofs for `dotaoss_core` admission and geometry kernels.
//!
//! Covers harnesses `C1`-`C5`, `C10` and `C11`. Every proof runs under `#[cfg(test)]`
//! and `#![cfg(kani)]` so it is excluded from production builds and `BUILD_ID`.

use core::mem::ManuallyDrop;
use core::sync::atomic::{AtomicUsize, Ordering};

use dotaoss_proto::{
    AbilityId, AbilityListIndex, AbilitySlot, AbilityView, ActivityView, Aim, Angle, ArtifactIndex,
    AttackTarget, Attributes, BoundedModifierSpec, Cheat, CheatDamage, CheatExperience,
    CheatGameTime, CheatGold, CheatHealthPct, CheatHitDamage, CheatHp, CheatMadstone, CheatMana,
    CheatManaPct, CheatNeutralTier, CheatRestore, CheatRestoreBp, CheatVitals, ControlKind,
    CooldownView, CreepSide, CreepTier, DamageKind, DemoUnit, EffectId, EffectView,
    EnchantmentIndex, EntityId, Fixed, GameSpan, HeroId, HeroUpgrades, ItemId, ItemSlot, ItemView,
    LaneCreepKind, LootView, MAX_CHEAT_EXPERIENCE, MAX_CHEAT_GAME_TIME_SECS, MAX_CHEAT_HIT_DAMAGE,
    MAX_CHEAT_MADSTONE, MAX_CHEAT_VITALS, MapPos, MatchRules, ModifierSpec, ModifierTicks,
    NEUTRAL_SLOT, NavTarget, NeutralEnchantmentView, NeutralId, Order, OwnAbilityView, OwnItemView,
    PauseView, PlayerView, PutTarget, QueueMode, RefreshWhat, RejectReason, RuneKind, RuneView,
    SeatOrder, SeenBy, SlotId, StashSlot, StatusFlags, TakeTarget, TalentSlot, Target, Team, Ticks,
    UnitKind, UnitUpgrades, UnitView, UpgradeKind, Vec2, WorldView, modifier_ticks_bounded,
};

use crate::admission::{Facts, UnknownReason, Verdict, admit, admit_cheat, admit_seat};
use crate::control::Act;
use crate::{
    ABILITIES, AbilityData, AbilityDef, AllyUse, Behavior, Catalogue, EFFECT_COUNT, HERO_COUNT,
    HEROES, HeroData, HeroDef, ITEM_COUNT, ITEM_DEBUFF_IMMUNITY_EFFECT, ITEMS, ItemDef, MAPS,
    MapDef, Mend, ModFlags, NEUTRAL_CRAFTING, OrderItemFacts, Pool, SCYTHE_HEX_EFFECT,
    SUPER_MELEE_CREEP, SwapConditions, UnitDef, UseSpec, cheat_access, cheat_refusal, clamp_to_map,
    demo_unit_def, hero_def, in_backpack, in_inventory, in_neutral, in_stash, in_town_portal,
    isqrt64, item_def, neutral_artifact_tier, neutral_enchantment_level, projected_order_controls,
    rules, solo_mid_rules, swap_refusal, valid_item_slot,
};

// Single-entry const-evaluated descriptors used by `-Z stubbing` so CBMC does not
// materialize the 300+ entry static `ITEMS`/`HEROES`/`NEUTRALS` tables during
// GOTO property instrumentation. Each constant evaluates at compile time, leaving
// the full tables unreferenced in the GOTO binary while covering every limit bit.
const STUB_ITEM_ANY: ItemDef = {
    let mut def = ITEMS[0];
    def.retired = false;
    def.limits.backpack = true;
    def.limits.droppable = true;
    def
};

const STUB_ITEM_NO_BP: ItemDef = {
    let mut def = ITEMS[0];
    def.retired = false;
    def.limits.backpack = false;
    def.limits.droppable = true;
    def
};

const STUB_ITEM_NO_STASH: ItemDef = {
    let mut def = ITEMS[0];
    def.retired = false;
    def.limits.backpack = false;
    def.limits.droppable = false;
    def
};

const STUB_HERO: HeroDef = HEROES[0];
const STUB_UNIT: UnitDef = SUPER_MELEE_CREEP;

fn stub_item_def_unreachable(_id: ItemId) -> Option<&'static ItemDef> {
    unreachable!("cheat_refusal(false, ...) must return Err(NoCheats) before reading item tables")
}

fn stub_hero_def_unreachable(_id: HeroId) -> Option<&'static HeroDef> {
    unreachable!("cheat_refusal(false, ...) must return Err(NoCheats) before reading hero tables")
}

fn stub_demo_unit_def_unreachable(_unit: DemoUnit) -> Option<&'static UnitDef> {
    unreachable!("cheat_refusal(false, ...) must return Err(NoCheats) before reading unit tables")
}

fn stub_neutral_artifact_tier_unreachable(_item: ItemId) -> Option<u8> {
    unreachable!(
        "cheat_refusal(false, ...) must return Err(NoCheats) before reading neutral tables"
    )
}

fn stub_neutral_enchantment_level_unreachable(_tier: u8, _item: ItemId) -> Option<u8> {
    unreachable!(
        "cheat_refusal(false, ...) must return Err(NoCheats) before reading neutral tables"
    )
}

/// Pure deterministic `item_def` model spanning `None` and all three reachable
/// `(backpack, stash)` combinations of [`crate::ItemLimits`].
fn stub_item_def(id: ItemId) -> Option<&'static ItemDef> {
    if usize::from(id.0) >= ITEM_COUNT {
        return None;
    }
    match id.0 % 4 {
        0 => None,
        1 => Some(&STUB_ITEM_ANY),
        2 => Some(&STUB_ITEM_NO_BP),
        _ => Some(&STUB_ITEM_NO_STASH),
    }
}

fn stub_hero_def(id: HeroId) -> Option<&'static HeroDef> {
    if usize::from(id.0) < HERO_COUNT && (id.0 & 1) == 0 {
        Some(&STUB_HERO)
    } else {
        None
    }
}

fn stub_demo_unit_def(unit: DemoUnit) -> Option<&'static UnitDef> {
    match unit {
        DemoUnit::Neutral { id } => ((id.0 & 1) == 0).then_some(&STUB_UNIT),
        DemoUnit::LaneCreep { .. } => Some(&STUB_UNIT),
    }
}

fn stub_neutral_artifact_tier(item: ItemId) -> Option<u8> {
    let max_tier = NEUTRAL_CRAFTING.tiers.len() as u8;
    if (item.0 & 1) == 0 && max_tier > 0 {
        Some((item.0 % u16::from(max_tier)) as u8 + 1)
    } else {
        None
    }
}

fn stub_neutral_enchantment_level(tier: u8, item: ItemId) -> Option<u8> {
    if tier >= 1 && usize::from(tier) <= NEUTRAL_CRAFTING.tiers.len() && (item.0 & 1) == 0 {
        Some(1)
    } else {
        None
    }
}

/// Narrows the search to the values a checked constructor accepts.
fn assume_some<T>(checked: Option<T>) -> T {
    kani::assume(checked.is_some());
    checked.expect("assumed in domain")
}

fn any_fixed() -> Fixed {
    Fixed { raw: kani::any() }
}

/// Where the statics that proofs write to start. Kani 0.68 may keep a static and a constant of the
/// same bytes as one: a write to a static that starts at zero can change what `Vec::new` takes for
/// its capacity. No constant has this value.
const UNSHARED: usize = 0x5ca1_ab1e_0dd5_eed5;

/// Map positions built so far, so that a proof can tell whether a visitor reached every one.
static SPOTS_BUILT: AtomicUsize = AtomicUsize::new(UNSHARED);

fn any_vec2() -> Vec2 {
    SPOTS_BUILT.fetch_add(1, Ordering::Relaxed);
    Vec2 {
        x: any_fixed(),
        y: any_fixed(),
    }
}

fn any_entity() -> EntityId {
    EntityId::new(kani::any(), kani::any())
}

fn any_target() -> Target {
    let tag: u8 = kani::any();
    match tag % 5 {
        0 => Target::None,
        1 => Target::Pos(any_vec2()),
        2 => Target::Unit(any_entity()),
        3 => Target::Vector {
            start: any_vec2(),
            end: any_vec2(),
        },
        _ => Target::VectorUnit {
            unit: any_entity(),
            end: any_vec2(),
        },
    }
}

fn any_modifier_ticks() -> ModifierTicks {
    assume_some(ModifierTicks::new(kani::any()))
}

fn any_modifier_spec() -> BoundedModifierSpec {
    assume_some(BoundedModifierSpec::new(ModifierSpec {
        magic_resist: kani::any(),
        status_resist: kani::any(),
        physical_damage: kani::any(),
        magic_damage: kani::any(),
        pure_damage: kani::any(),
        cooldown_rate: kani::any(),
        mana_cost_rate: kani::any(),
        move_speed: kani::any(),
        max_hp: kani::any(),
        max_mana: kani::any(),
        gold_income: kani::any(),
        attack_speed: kani::any(),
    }))
}

fn any_creep_side() -> CreepSide {
    let tag: u8 = kani::any();
    match tag % 4 {
        0 => CreepSide::Radiant,
        1 => CreepSide::Dire,
        2 => CreepSide::Neutral,
        _ => CreepSide::All,
    }
}

fn any_rune_kind() -> RuneKind {
    let idx: usize = kani::any();
    kani::assume(idx < RuneKind::ALL.len());
    RuneKind::ALL[idx]
}

fn any_damage_kind() -> DamageKind {
    let tag: u8 = kani::any();
    match tag % 3 {
        0 => DamageKind::Physical,
        1 => DamageKind::Magical,
        _ => DamageKind::Pure,
    }
}

fn any_control_kind() -> ControlKind {
    let tag: u8 = kani::any();
    match tag % 8 {
        0 => ControlKind::Stun,
        1 => ControlKind::Root,
        2 => ControlKind::Disarm,
        3 => ControlKind::Silence,
        4 => ControlKind::Break,
        5 => ControlKind::Mute,
        6 => ControlKind::Hex,
        _ => ControlKind::Ethereal,
    }
}

fn any_creep_tier() -> CreepTier {
    let tag: u8 = kani::any();
    match tag % 3 {
        0 => CreepTier::Normal,
        1 => CreepTier::Super,
        _ => CreepTier::Mega,
    }
}

fn any_unit_kind() -> UnitKind {
    let tag: u8 = kani::any();
    match tag % 24 {
        0 => UnitKind::Hero,
        1 => UnitKind::CreepMelee,
        2 => UnitKind::CreepFlagbearer,
        3 => UnitKind::CreepRanged,
        4 => UnitKind::CreepSiege,
        5 => UnitKind::CreepNeutral,
        6 => UnitKind::Tower,
        7 => UnitKind::Ancient,
        8 => UnitKind::Barracks,
        9 => UnitKind::Fountain,
        10 => UnitKind::Ward,
        11 => UnitKind::Courier,
        12 => UnitKind::Filler,
        13 => UnitKind::Outpost,
        14 => UnitKind::Watcher,
        15 => UnitKind::Shrine,
        16 => UnitKind::LotusPool,
        17 => UnitKind::Roshan,
        18 => UnitKind::Banner,
        19 => UnitKind::TwinGate,
        20 => UnitKind::Tormentor,
        21 => UnitKind::WardSentry,
        22 => UnitKind::WardCombat,
        _ => {
            let sub: u8 = kani::any();
            match sub % 3 {
                0 => UnitKind::CreepHero,
                1 => UnitKind::Summon,
                _ => UnitKind::TargetDummy,
            }
        }
    }
}

fn any_team() -> Team {
    let tag: u8 = kani::any();
    match tag % 4 {
        0 => Team::Radiant,
        1 => Team::Dire,
        2 => Team::Neutral,
        _ => Team::Demo,
    }
}

fn any_demo_unit() -> DemoUnit {
    if kani::any() {
        DemoUnit::LaneCreep {
            kind: assume_some(LaneCreepKind::new(any_unit_kind())),
            tier: any_creep_tier(),
        }
    } else {
        DemoUnit::Neutral {
            id: NeutralId(kani::any()),
        }
    }
}

fn any_ability_slot() -> AbilitySlot {
    assume_some(AbilitySlot::new(kani::any()))
}

fn any_item_slot() -> ItemSlot {
    assume_some(ItemSlot::new(kani::any()))
}

fn any_option_item_id() -> Option<ItemId> {
    if kani::any() {
        Some(ItemId(kani::any()))
    } else {
        None
    }
}

/// Symbolic constructor covering all 55 [`Cheat`] variants over every value their fields admit.
fn any_cheat() -> Cheat {
    let tag: u8 = kani::any();
    kani::assume(tag < 57);
    match tag {
        0 => Cheat::Gold {
            amount: assume_some(CheatGold::new(kani::any())),
        },
        1 => Cheat::Levels { count: kani::any() },
        2 => Cheat::Refresh,
        3 => Cheat::Item {
            item: ItemId(kani::any()),
        },
        4 => Cheat::ApplyModifier {
            target: any_target(),
            spec: any_modifier_spec(),
            ticks: any_modifier_ticks(),
        },
        5 => Cheat::ClearModifiers {
            target: any_target(),
        },
        6 => Cheat::LevelBots { count: kani::any() },
        7 => Cheat::Wtf { on: kani::any() },
        8 => Cheat::Respawn,
        9 => Cheat::CreateHero {
            hero: HeroId(kani::any()),
            enemy: kani::any(),
            at: any_vec2(),
        },
        10 => Cheat::SpawnCreeps,
        11 => Cheat::CreepSpawning { on: kani::any() },
        12 => Cheat::SpawnNeutrals,
        13 => Cheat::KillCreeps {
            which: any_creep_side(),
        },
        14 => Cheat::StartGame,
        15 => Cheat::AllVision { on: kani::any() },
        16 => Cheat::Invulnerable { on: kani::any() },
        17 => Cheat::Teleport { at: any_vec2() },
        18 => Cheat::ResetHero,
        19 => Cheat::TimeOfDay { night: kani::any() },
        20 => Cheat::CreateCreeps {
            enemy: kani::any(),
            at: any_vec2(),
        },
        21 => Cheat::SpawnRune {
            kind: any_rune_kind(),
            at: any_vec2(),
        },
        22 => Cheat::Suicide,
        23 => Cheat::ResetBuyback,
        24 => Cheat::SetPools {
            health: assume_some(CheatHealthPct::new(kani::any())),
            mana: assume_some(CheatManaPct::new(kani::any())),
        },
        25 => Cheat::Damage {
            target: any_target(),
            amount: assume_some(CheatDamage::new(kani::any())),
            kind: any_damage_kind(),
        },
        26 => Cheat::SpellImmunity {
            target: any_target(),
            ticks: any_modifier_ticks(),
        },
        27 => Cheat::RemoveHero,
        28 => Cheat::MaxAbilities,
        29 => Cheat::UnlearnAbilities,
        30 => Cheat::Stun {
            target: any_target(),
            ticks: any_modifier_ticks(),
        },
        31 => Cheat::Control {
            target: any_target(),
            control: any_control_kind(),
            ticks: any_modifier_ticks(),
        },
        32 => Cheat::Experience {
            amount: assume_some(CheatExperience::new(kani::any())),
        },
        33 => Cheat::Restore {
            amounts: assume_some(CheatRestore::from_bps(kani::any(), kani::any())),
            ticks: any_modifier_ticks(),
        },
        34 => Cheat::Destroy {
            target: any_target(),
        },
        35 => Cheat::LearnAbility {
            slot: assume_some(AbilityListIndex::new(kani::any())),
        },
        36 => Cheat::Madstone {
            amount: assume_some(CheatMadstone::new(kani::any())),
        },
        37 => Cheat::SetGameTime {
            seconds: assume_some(CheatGameTime::new(kani::any())),
        },
        38 => Cheat::ToggleUpgrade {
            scepter: kani::any(),
        },
        39 => Cheat::RefreshHero {
            what: assume_some(RefreshWhat::from_flags(kani::any(), kani::any())),
        },
        40 => Cheat::DemoTowers { on: kani::any() },
        41 => Cheat::DemoSwapTeam,
        42 => Cheat::DemoDummy,
        43 => Cheat::DemoChangeHero {
            hero: HeroId(kani::any()),
        },
        44 => Cheat::DemoCreeps { on: kani::any() },
        45 => Cheat::DemoRune {
            kind: any_rune_kind(),
        },
        46 => Cheat::DemoSpawnUnit {
            unit: any_demo_unit(),
        },
        47 => Cheat::SetVitals {
            target: any_target(),
            vitals: assume_some(CheatVitals::from_options(
                kani::any::<Option<i32>>().map(|hp| assume_some(CheatHp::new(hp))),
                kani::any::<Option<i32>>().map(|mana| assume_some(CheatMana::new(mana))),
            )),
        },
        48 => Cheat::SetFacing {
            target: any_target(),
            toward: any_vec2(),
        },
        49 => Cheat::Dispel {
            target: any_target(),
            strong: kani::any(),
            buffs: kani::any(),
        },
        50 => Cheat::EquipNeutral {
            tier: kani::any::<Option<u8>>().map(|t| assume_some(CheatNeutralTier::new(t))),
            artifact: any_option_item_id(),
            enchantment: any_option_item_id().map(|item| NeutralEnchantmentView {
                item,
                level: kani::any(),
            }),
            curio_boost: kani::any(),
        },
        51 => Cheat::Hit {
            target: any_target(),
            amount: assume_some(CheatHitDamage::new(kani::any())),
            kind: any_damage_kind(),
            attributed: kani::any(),
        },
        52 => Cheat::SpawnUnit {
            unit: any_demo_unit(),
            team: any_team(),
            at: any_vec2(),
        },
        53 => Cheat::PlantTree { at: any_vec2() },
        54 => Cheat::ReliableGold {
            amount: assume_some(CheatGold::new(kani::any())),
        },
        55 => Cheat::DemoRegen { on: kani::any() },
        _ => Cheat::DemoXp { on: kani::any() },
    }
}

fn any_catalogue() -> Catalogue {
    let count: u16 = kani::any();
    kani::assume(usize::from(count) <= ITEM_COUNT);
    Catalogue::first(count).expect("bounded item count constructs Catalogue")
}

// ---------------------------------------------------------------------------
// C1: cheats_off_rejects_all (gate; requires `-Z stubbing`)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::stub(crate::item::item_def, stub_item_def_unreachable)]
#[kani::stub(crate::hero::hero_def, stub_hero_def_unreachable)]
#[kani::stub(crate::order_rules::demo_unit_def, stub_demo_unit_def_unreachable)]
#[kani::stub(
    crate::neutral_crafting::neutral_artifact_tier,
    stub_neutral_artifact_tier_unreachable
)]
#[kani::stub(
    crate::neutral_crafting::neutral_enchantment_level,
    stub_neutral_enchantment_level_unreachable
)]
fn cheats_off_rejects_all() {
    assert_eq!(cheat_access(false), Err(RejectReason::NoCheats));
    assert_eq!(cheat_access(true), Ok(()));

    let cheat = any_cheat();
    let catalogue = any_catalogue();
    let has_rune_spots: bool = kani::any();

    assert_eq!(
        cheat_refusal(false, cheat, catalogue, has_rune_spots),
        Err(RejectReason::NoCheats)
    );
    kani::cover!(
        matches!(cheat, Cheat::ApplyModifier { .. }),
        "ApplyModifier rejected when cheats disabled"
    );
    kani::cover!(
        matches!(cheat, Cheat::Gold { .. }),
        "Gold rejected when cheats disabled"
    );
    kani::cover!(
        matches!(cheat, Cheat::EquipNeutral { .. }),
        "EquipNeutral rejected when cheats disabled"
    );
}

// ---------------------------------------------------------------------------
// C2: cheat_bounds (gate; requires `-Z stubbing`)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::stub(crate::item::item_def, stub_item_def)]
#[kani::stub(crate::hero::hero_def, stub_hero_def)]
#[kani::stub(crate::order_rules::demo_unit_def, stub_demo_unit_def)]
#[kani::stub(
    crate::neutral_crafting::neutral_artifact_tier,
    stub_neutral_artifact_tier
)]
#[kani::stub(
    crate::neutral_crafting::neutral_enchantment_level,
    stub_neutral_enchantment_level
)]
fn cheat_bounds() {
    let cheat = any_cheat();
    let catalogue = any_catalogue();
    let has_rune_spots: bool = kani::any();

    match cheat_refusal(true, cheat, catalogue, has_rune_spots) {
        Ok(()) => {
            if let Some(ticks) = cheat.modifier_duration() {
                assert!(modifier_ticks_bounded(ticks.ticks()));
            }
            match cheat {
                Cheat::ApplyModifier { spec, .. } => {
                    assert!(spec.get().is_bounded());
                }
                Cheat::Item { item } => {
                    assert!(catalogue.item(item).is_some());
                }
                Cheat::DemoChangeHero { hero, .. } | Cheat::CreateHero { hero, .. } => {
                    assert!(hero_def(hero).is_some());
                }
                Cheat::SpawnRune { .. } => {
                    assert!(has_rune_spots);
                }
                Cheat::RefreshHero { what } => {
                    assert!(what.spells() || what.health());
                }
                Cheat::Experience { amount } => {
                    assert!((1..=MAX_CHEAT_EXPERIENCE).contains(&amount.get()));
                }
                Cheat::Madstone { amount } => {
                    assert!((1..=MAX_CHEAT_MADSTONE).contains(&amount.get()));
                }
                Cheat::SetGameTime { seconds } => {
                    assert!(seconds.get() <= MAX_CHEAT_GAME_TIME_SECS);
                }
                Cheat::Restore { amounts, .. } => {
                    assert!(amounts.health_bp() <= 10_000);
                    assert!(amounts.mana_bp() <= 10_000);
                    assert!(amounts.health_bp() > 0 || amounts.mana_bp() > 0);
                }
                Cheat::SetPools { health, mana } => {
                    assert!((1..=100).contains(&health.get()));
                    assert!(mana.get() <= 100);
                }
                Cheat::Damage { amount, .. } => {
                    assert!((1..=1000).contains(&amount.get()));
                }
                Cheat::LearnAbility { slot } => {
                    assert!(slot.index() < 32);
                }
                Cheat::SetVitals { vitals, .. } => {
                    assert!(vitals.hp().is_some() || vitals.mana().is_some());
                    if let Some(hp) = vitals.hp() {
                        assert!((1..=MAX_CHEAT_VITALS).contains(&hp.get()));
                    }
                    if let Some(mana) = vitals.mana() {
                        assert!((0..=MAX_CHEAT_VITALS).contains(&mana.get()));
                    }
                }
                Cheat::EquipNeutral {
                    tier,
                    artifact,
                    enchantment,
                    ..
                } => {
                    assert!(artifact.is_some() || enchantment.is_some());
                    if let Some(t) = tier {
                        let tier = t.get();
                        assert!(tier >= 1 && usize::from(tier) <= NEUTRAL_CRAFTING.tiers.len());
                    }
                    if let Some(art) = artifact {
                        assert!(
                            neutral_artifact_tier(art)
                                .is_some_and(|at| { tier.is_none_or(|t| at <= t.get()) })
                        );
                    }
                    if let Some(ench) = enchantment {
                        assert!(ench.level >= 1);
                    }
                }
                Cheat::Hit { amount, .. } => {
                    assert!((1..=MAX_CHEAT_HIT_DAMAGE).contains(&amount.get()));
                }
                Cheat::SpawnUnit { unit, .. } => {
                    assert!(demo_unit_def(unit).is_some());
                }
                _ => {}
            }
            kani::cover!(
                matches!(cheat, Cheat::ApplyModifier { .. }),
                "bounded ApplyModifier accepted"
            );
            kani::cover!(
                matches!(cheat, Cheat::Experience { .. }),
                "bounded Experience accepted"
            );
            kani::cover!(
                matches!(cheat, Cheat::EquipNeutral { .. }),
                "bounded EquipNeutral accepted"
            );
        }
        Err(reason) => {
            assert_eq!(reason, RejectReason::BadCheat);
            // The wire types bound every number, so only match data or an empty request is left
            // to refuse.
            assert!(matches!(
                cheat,
                Cheat::Item { .. }
                    | Cheat::DemoChangeHero { .. }
                    | Cheat::CreateHero { .. }
                    | Cheat::SpawnRune { .. }
                    | Cheat::RefreshHero { .. }
                    | Cheat::Restore { .. }
                    | Cheat::SetVitals { .. }
                    | Cheat::EquipNeutral { .. }
                    | Cheat::SpawnUnit { .. }
            ));
            kani::cover!(true, "inadmissible cheat rejected with BadCheat");
        }
    }
}

// ---------------------------------------------------------------------------
// C3: swap_refusal_safe (gate; requires `-Z stubbing`)
// ---------------------------------------------------------------------------
fn any_owner() -> SlotId {
    if kani::any() {
        SlotId::UNOWNED
    } else {
        assume_some(SlotId::new(kani::any()))
    }
}

fn any_item_facts() -> Option<OrderItemFacts> {
    if kani::any() {
        Some(OrderItemFacts {
            id: ItemId(kani::any()),
            owner: any_owner(),
            rune: kani::any(),
            free_charges: kani::any(),
            fresh: kani::any(),
        })
    } else {
        None
    }
}

#[kani::proof]
#[kani::stub(crate::item::item_def, stub_item_def)]
fn swap_refusal_safe() {
    let from: usize = kani::any();
    let to: usize = kani::any();
    let source = any_item_facts();
    let target = any_item_facts();
    let stash_slots: usize = kani::any();
    kani::assume(stash_slots <= rules::STASH_SLOTS);
    let facts = SwapConditions {
        copied: kani::any(),
        stash_slots,
        stash_access: kani::any(),
        has_portal: kani::any(),
    };

    let result = swap_refusal(from, to, source, target, facts);
    match result {
        Ok(()) => {
            assert_ne!(from, to);
            assert!(valid_item_slot(from));
            assert!(valid_item_slot(to));
            assert!(!in_neutral(from));
            assert!(!in_neutral(to));
            assert!(!in_town_portal(from));
            let src = source.expect("accepted swap requires non-empty source slot");
            if in_stash(from) || in_stash(to) {
                assert!(facts.stash_access);
            }
            if !(in_stash(from) && in_stash(to)) {
                assert!(!facts.copied);
            }
            if in_town_portal(to) {
                assert!(facts.has_portal);
                assert_eq!(src.id, ItemId::TOWN_PORTAL_SCROLL);
            }
            // A TP scroll on a unit with a dedicated portal slot never moves into a regular bag
            // slot and never displaces `target` into `from`: it stows into `TOWN_PORTAL_SLOT`,
            // which is outside main inventory and cannot hold a rune.
            let lands_in_portal =
                facts.has_portal && !in_stash(to) && src.id == ItemId::TOWN_PORTAL_SCROLL;
            if lands_in_portal {
                assert!(!src.rune);
            } else {
                if src.rune {
                    assert!(in_inventory(to));
                }
                if let Some(dst) = target
                    && dst.rune
                {
                    assert!(in_inventory(from));
                }
                if let Some(def) = item_def(src.id) {
                    assert!(!(in_backpack(to) && !def.limits.backpack));
                    assert!(!(in_stash(to) && !def.limits.stash()));
                }
                if let Some(dst) = target
                    && let Some(def) = item_def(dst.id)
                {
                    assert!(!(in_backpack(from) && !def.limits.backpack));
                    assert!(!(in_stash(from) && !def.limits.stash()));
                }
            }
            kani::cover!(true, "valid swap accepted");
            kani::cover!(in_town_portal(to), "valid town portal swap accepted");
            kani::cover!(
                lands_in_portal && !in_town_portal(to),
                "scroll stow via bag slot accepted"
            );
            kani::cover!(
                lands_in_portal
                    && !in_town_portal(to)
                    && target.is_some_and(|dst| dst.rune)
                    && in_stash(from),
                "stashed scroll stows onto rune-holding target without moving target"
            );
        }
        Err(reason) => {
            // Completeness check for TP scroll stow: a reachable, non-rune TP scroll on a
            // physical portal-bearing hero targeting any bag or portal slot must never be refused
            // because of `target` (e.g. a rune-holding or un-stashable item in `to`).
            let valid_scroll_stow = from != to
                && from < crate::BAG_SLOTS + stash_slots
                && (to < crate::BAG_SLOTS || in_town_portal(to))
                && facts.has_portal
                && !facts.copied
                && (!in_stash(from) || facts.stash_access)
                && source.is_some_and(|src| src.id == ItemId::TOWN_PORTAL_SCROLL && !src.rune);
            assert!(
                !valid_scroll_stow,
                "valid TP scroll stow must be accepted regardless of target slot contents"
            );
            kani::cover!(reason == RejectReason::EmptySlot, "EmptySlot reachable");
            kani::cover!(reason == RejectReason::NotAtShop, "NotAtShop reachable");
            kani::cover!(reason == RejectReason::HoldsRune, "HoldsRune reachable");
            kani::cover!(
                reason == RejectReason::ItemRestricted,
                "ItemRestricted reachable"
            );
            kani::cover!(
                reason == RejectReason::WrongTargetKind,
                "WrongTargetKind reachable"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// C4: slot_partition (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
fn slot_partition() {
    let slot: usize = kani::any();
    let inv = in_inventory(slot);
    let bag = in_backpack(slot);
    let stash = in_stash(slot);
    let tp = in_town_portal(slot);
    let neutral = in_neutral(slot);
    let count = usize::from(inv)
        + usize::from(bag)
        + usize::from(stash)
        + usize::from(tp)
        + usize::from(neutral);

    assert_eq!(valid_item_slot(slot), slot <= NEUTRAL_SLOT);
    if slot <= NEUTRAL_SLOT {
        assert_eq!(count, 1, "every valid slot belongs to exactly one region");
    } else {
        assert_eq!(count, 0, "invalid slots belong to no region");
    }
    kani::cover!(inv, "inventory region");
    kani::cover!(bag, "backpack region");
    kani::cover!(stash, "stash region");
    kani::cover!(tp, "town portal region");
    kani::cover!(neutral, "neutral region");
    kani::cover!(!valid_item_slot(slot), "out-of-range slot");
}

// ---------------------------------------------------------------------------
// C5a: geometry_map_clamp (gate)
// ---------------------------------------------------------------------------
fn on_map(pos: Vec2) -> bool {
    let max = Fixed::from_int(rules::MAP_SIZE).raw;
    pos.x.raw >= 0 && pos.x.raw <= max && pos.y.raw >= 0 && pos.y.raw <= max
}

/// Symbolic constructor covering all 21 [`Order`] variants over every value their fields admit.
fn any_order() -> Order {
    let tag: u8 = kani::any();
    kani::assume(tag < 21);
    match tag {
        0 => Order::Move {
            target: assume_some(NavTarget::try_from(any_target()).ok()),
        },
        1 => Order::Attack {
            target: assume_some(AttackTarget::try_from(any_target()).ok()),
        },
        2 => Order::Cast {
            slot: any_ability_slot(),
            target: any_target(),
        },
        3 => Order::Use {
            slot: any_item_slot(),
            target: any_target(),
        },
        4 => Order::Put {
            slot: any_item_slot(),
            target: assume_some(PutTarget::try_from(any_target()).ok()),
        },
        5 => Order::Take {
            target: TakeTarget::unit(any_entity()),
        },
        6 => Order::Buy {
            item: ItemId(kani::any()),
        },
        7 => Order::Sell {
            slot: any_item_slot(),
        },
        8 => Order::Swap {
            from: any_item_slot(),
            to: any_item_slot(),
        },
        9 => Order::Learn {
            slot: any_ability_slot(),
        },
        10 => Order::LearnTalent {
            talent: assume_some(TalentSlot::new(kani::any())),
        },
        11 => Order::LearnAttributeBonus,
        12 => Order::SwitchWard {
            slot: any_item_slot(),
        },
        13 => Order::MoveDirection { toward: any_vec2() },
        14 => Order::Disassemble {
            slot: any_item_slot(),
        },
        15 => Order::SetCombineLock {
            slot: any_item_slot(),
            locked: kani::any(),
        },
        16 => Order::CraftNeutral {
            artifact: assume_some(ArtifactIndex::new(kani::any())),
            enchantment: assume_some(EnchantmentIndex::new(kani::any())),
        },
        17 => Order::ToggleAuto {
            slot: any_ability_slot(),
        },
        18 => Order::ConsumeEdda {
            slot: any_ability_slot(),
        },
        19 => Order::Patrol { to: any_vec2() },
        _ => Order::ChooseUpgrade {
            upgrade: if kani::any() {
                UpgradeKind::Scepter
            } else {
                UpgradeKind::Shard
            },
            option: kani::any(),
        },
    }
}

#[kani::proof]
fn geometry_map_clamp() {
    // 1. clamp_to_map stays in bounds, is idempotent, preserves on-map points and agrees with
    //    the wire's own on-map type.
    let pos = any_vec2();
    let clamped = clamp_to_map(pos);
    assert!(on_map(clamped));
    assert_eq!(clamp_to_map(clamped), clamped);
    assert_eq!(MapPos::clamped(pos).pos(), clamped);
    assert_eq!(MapPos::new(pos).is_some(), on_map(pos));
    if on_map(pos) {
        assert_eq!(clamped, pos);
        kani::cover!(true, "already on-map point preserved");
    } else {
        kani::cover!(true, "off-map point clamped");
    }

    // 2. Clamping through the visitors, as a server does on receipt, reaches every spot an Order
    //    or a Cheat was built with and leaves each on the map.
    SPOTS_BUILT.store(0, Ordering::Relaxed);
    let mut visited = 0usize;
    let mut clamp = |spot: &mut Vec2| {
        *spot = clamp_to_map(*spot);
        assert!(on_map(*spot));
        visited = visited.saturating_add(1);
    };
    if kani::any() {
        any_order().visit_spots(&mut clamp);
    } else {
        any_cheat().visit_spots(&mut clamp);
    }
    assert_eq!(visited, SPOTS_BUILT.load(Ordering::Relaxed));
    kani::cover!(visited == 0, "order without spots preserved");
    kani::cover!(visited == 1, "single-spot order clamped");
    kani::cover!(visited == 2, "two-spot order clamped");
    kani::cover!(visited == 3, "three-spot cheat clamped");
}

// ---------------------------------------------------------------------------
// C5b: geometry_isqrt64 (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
fn geometry_isqrt64() {
    // Exact algebraic floor-sqrt specification r^2 <= n < (r + 1)^2 and panic-freedom
    // across four 2^16-width symbolic bands (262,144 inputs total) covering key corners
    // of 0..=i64::MAX (bit-blasting std's u64::isqrt over all 63 bits exceeds SAT budget):
    //   0) 0..=65_535 (small / 32-bit fast path),
    //   1) (2^32 - 256)..=(2^32 + 65_279) (32-bit -> 64-bit algorithm transition),
    //   2) (MAX_ROOT^2 - 256)..=(MAX_ROOT^2 + 65_279) (highest root increment 3_037_000_498 -> 3_037_000_499),
    //   3) (i64::MAX - 65_535)..=i64::MAX (top 63-bit boundary, where (r + 1)^2 still fits u64).
    const MAX_ROOT: u64 = 3_037_000_499;
    const MAX_ROOT_SQ: i64 = (MAX_ROOT * MAX_ROOT) as i64;

    let band: u8 = kani::any();
    let offset: u16 = kani::any();
    let n: i64 = match band % 4 {
        0 => i64::from(offset),
        1 => ((1i64 << 32) - 256) + i64::from(offset),
        2 => (MAX_ROOT_SQ - 256) + i64::from(offset),
        _ => (i64::MAX - i64::from(u16::MAX)) + i64::from(offset),
    };
    let r = isqrt64(n);
    assert!(r >= 0);
    let r_u64 = r as u64;
    let n_u64 = n as u64;
    let r_next = r_u64 + 1;
    assert!(r_u64 <= MAX_ROOT);
    assert!(r_u64 * r_u64 <= n_u64);
    assert!(n_u64 < r_next * r_next);
    kani::cover!(n == 0, "isqrt64(0)");
    kani::cover!(n == (1i64 << 32), "isqrt64(2^32)");
    kani::cover!(n == MAX_ROOT_SQ - 1, "isqrt64(MAX_ROOT^2 - 1)");
    kani::cover!(n == MAX_ROOT_SQ, "isqrt64(MAX_ROOT^2)");
    kani::cover!(n == i64::MAX, "isqrt64(i64::MAX)");
}

// ---------------------------------------------------------------------------
// C10: order_controls_total (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
fn order_controls_total() {
    let raw: u16 = kani::any();
    let effect = EffectId(raw);
    let flags = projected_order_controls(effect);

    if usize::from(raw) >= EFFECT_COUNT {
        assert_eq!(flags, ModFlags::NONE);
        kani::cover!(true, "out-of-table EffectId returns NONE");
    } else {
        kani::cover!(flags != ModFlags::NONE, "in-table control effect non-empty");
        kani::cover!(flags == ModFlags::NONE, "in-table non-control effect empty");
    }

    // Spot-check pinned control mappings so the lookup table cannot silently collapse to NONE.
    assert!(projected_order_controls(EffectId::DOOM).has(ModFlags::MUTED));
    assert!(projected_order_controls(EffectId::LION_VOODOO).has(ModFlags::HEXED));
    assert!(projected_order_controls(EffectId::INVOKER_TORNADO).has(ModFlags::STUNNED));
    assert!(projected_order_controls(SCYTHE_HEX_EFFECT).has(ModFlags::HEXED));
    assert!(projected_order_controls(ITEM_DEBUFF_IMMUNITY_EFFECT).has(ModFlags::DEBUFF_IMMUNE));
}

// ---------------------------------------------------------------------------
// C11: admission_universal_rejections (night; requires `-Z stubbing`)
// ---------------------------------------------------------------------------
// What `admit` refuses whatever else a view tells. A view holds one unit of the seat with at most one ability, one item and
// one effect, and beside it at most a unit, an item on the ground and a rune in the fog. The tables of abilities and items are
// stubbed: each answers one row, or none, whose flags are drawn anew for every proof. A proof holds for every row that differs
// from the drawn ones in nothing it reads.
//
// A draft has no view, so `admit` is never asked then: `Match` refuses every order itself.

/// What the one row of the stubbed tables says: the bits named below, then its aim. With [`MISSING`] there is no such row.
static ROW: AtomicUsize = AtomicUsize::new(UNSHARED + 1);

const NO_TARGET: usize = 1 << 0;
const UNIT_TARGET: usize = 1 << 1;
const POINT: usize = 1 << 2;
const VECTOR: usize = 1 << 3;
const ROOT_DISABLES: usize = 1 << 4;
const IGNORE_SILENCE: usize = 1 << 5;
const AFFECTED_BY_MUTE: usize = 1 << 6;
const IMMEDIATE: usize = 1 << 7;
const CAST_WHILE_STUNNED: usize = 1 << 8;
const HOLDS_CHARGES: usize = 1 << 9;
const MISSING: usize = 1 << 10;
const AIM_SHIFT: usize = 11;
const KIND_SHIFT: usize = 14;
const AIMS: [Aim; 8] = [
    Aim::Own,
    Aim::Point,
    Aim::Unit,
    Aim::Tree,
    Aim::Building,
    Aim::Vector,
    Aim::Own,
    Aim::Unit,
];
const STUB_ABILITY: AbilityDef = ABILITIES[0];

/// Draws the row anew and answers it.
fn any_row() -> usize {
    let row: usize = kani::any();
    ROW.store(row, Ordering::Relaxed);
    row
}

fn aim_of(row: usize) -> Aim {
    AIMS[(row >> AIM_SHIFT) % AIMS.len()]
}

fn behavior_of(row: usize) -> Behavior {
    // Not a loop: the longest one sets how far the prover unrolls every other.
    let flag = |bit: usize, flag: Behavior| if row & bit != 0 { flag } else { Behavior::NONE };
    flag(NO_TARGET, Behavior::NO_TARGET)
        .and(flag(UNIT_TARGET, Behavior::UNIT_TARGET))
        .and(flag(POINT, Behavior::POINT))
        .and(flag(VECTOR, Behavior::VECTOR_TARGETING))
        .and(flag(ROOT_DISABLES, Behavior::ROOT_DISABLES))
        .and(flag(IGNORE_SILENCE, Behavior::IGNORE_SILENCE))
        .and(flag(AFFECTED_BY_MUTE, Behavior::AFFECTED_BY_MUTE))
        .and(flag(IMMEDIATE, Behavior::IMMEDIATE))
}

fn stub_ability_row(id: AbilityId) -> Option<&'static AbilityDef> {
    let row = ROW.load(Ordering::Relaxed);
    if row & MISSING != 0 {
        return None;
    }
    Some(Box::leak(Box::new(AbilityDef {
        id,
        aim: aim_of(row),
        behavior: behavior_of(row),
        cast_while_stunned: row & CAST_WHILE_STUNNED != 0,
        every_unit: false,
        ..STUB_ABILITY
    })))
}

const ITEM_ROW: ItemDef = {
    let mut def = STUB_ITEM_ANY;
    def.charges = 0;
    def.cast_charges = 0;
    def.ally = None;
    def.behavior = Behavior::NONE;
    def
};
const ROOTED_ITEM_ROW: ItemDef = ItemDef {
    behavior: Behavior::ROOT_DISABLES,
    ..ITEM_ROW
};
const CHARGED_ITEM_ROW: ItemDef = ItemDef {
    charges: 1,
    ..ITEM_ROW
};
const ROOTED_CHARGED_ITEM_ROW: ItemDef = ItemDef {
    charges: 1,
    ..ROOTED_ITEM_ROW
};

fn stub_item_row(_id: ItemId) -> Option<&'static ItemDef> {
    let row = ROW.load(Ordering::Relaxed);
    match (
        row & MISSING != 0,
        row & ROOT_DISABLES != 0,
        row & HOLDS_CHARGES != 0,
    ) {
        (true, ..) => None,
        (_, false, false) => Some(&ITEM_ROW),
        (_, true, false) => Some(&ROOTED_ITEM_ROW),
        (_, false, true) => Some(&CHARGED_ITEM_ROW),
        (_, true, true) => Some(&ROOTED_CHARGED_ITEM_ROW),
    }
}

/// Rows of items that do something for the unit they are used on.
const SHARED_ITEM_ROW: ItemDef = ItemDef {
    ally: Some(AllyUse::Effect { percent: 100 }),
    ..ITEM_ROW
};
const GIVEN_ITEM_ROW: ItemDef = ItemDef {
    ally: Some(AllyUse::Give { item: None }),
    ..CHARGED_ITEM_ROW
};
const REPLENISHING_ITEM_ROW: ItemDef = ItemDef {
    mana_deficit: true,
    ..CHARGED_ITEM_ROW
};
const MENDING_ITEM_ROW: ItemDef = ItemDef {
    aim: Some(Aim::Unit),
    effect: UseSpec::Mend(Mend {
        pool: Pool::Health,
        total: 1,
        ticks: 1,
        eats_a_tree: false,
        breaks: false,
    }),
    ..CHARGED_ITEM_ROW
};
const _: () = assert!(MENDING_ITEM_ROW.is_allied_unit_mend());

/// [`stub_item_row`] with those as well.
fn stub_item_row_for_another(id: ItemId) -> Option<&'static ItemDef> {
    match (ROW.load(Ordering::Relaxed) >> KIND_SHIFT) % 8 {
        0 => Some(&SHARED_ITEM_ROW),
        1 => Some(&GIVEN_ITEM_ROW),
        2 => Some(&REPLENISHING_ITEM_ROW),
        3 => Some(&MENDING_ITEM_ROW),
        _ => stub_item_row(id),
    }
}

fn no_ability_row(_id: AbilityId) -> Option<&'static AbilityDef> {
    unreachable!("a unit the seat may not order is refused before any table is read")
}

fn no_item_row(_id: ItemId) -> Option<&'static ItemDef> {
    unreachable!("a unit the seat may not order is refused before any table is read")
}

fn stub_item_reaches_kind(_item: ItemId, _kind: UnitKind) -> bool {
    kani::any()
}

/// What an upgrade makes of a row is another row, and any is drawn.
fn stub_effective_targeting(
    def: &AbilityDef,
    _upgrades: HeroUpgrades,
    _alt_cast: bool,
    _has_talent: impl Fn(&str) -> bool,
) -> AbilityDef {
    *def
}

fn stub_ability_data(_key: &str) -> Option<&'static AbilityData> {
    None
}

/// Stubs of the methods of [`Facts`], which must be generic as those are.
impl<'a> Facts<'a> {
    fn no_body_order(&self, _: &UnitView, _: &Order) -> Verdict {
        unreachable!("a unit the seat may not order is refused before the order is looked at")
    }

    fn no_craft(&self, _: ArtifactIndex, _: EnchantmentIndex) -> Verdict {
        unreachable!("a fallen hero is given only what needs a living body")
    }

    fn no_learning(&self, _: &Order) -> Verdict {
        unreachable!("a fallen hero is given only what needs a living body")
    }

    fn no_purchase(&self, _: ItemId) -> Verdict {
        unreachable!("nothing is bought")
    }

    fn no_use(&self, _: &UnitView, _: ItemSlot, _: Target) -> Verdict {
        unreachable!("no item is used")
    }

    fn no_item_view(&self, _: &UnitView, _: ItemSlot, _: &ItemView, _: Target) -> Verdict {
        unreachable!("the slot holds nothing")
    }

    fn no_ability(
        &self,
        _: &UnitView,
        _: AbilitySlot,
        _: &AbilityView,
    ) -> Option<(Verdict, Verdict)> {
        unreachable!("the slot holds nothing")
    }

    fn no_seen_target(
        &self,
        _: &UnitView,
        _: &UnitView,
        _: &AbilityDef,
        _: bool,
        _: bool,
        _: Verdict,
        _: Verdict,
    ) -> Verdict {
        unreachable!("the seat sees no unit but its own")
    }
}

/// [`WorldView::unit`] without its search: of two units in the order of their ids it finds the same one, at a place the prover
/// knows.
fn stub_unit(view: &WorldView, id: EntityId) -> Option<&UnitView> {
    match view.units.as_slice() {
        [unit, ..] if unit.id == id => Some(unit),
        [_, unit] if unit.id == id => Some(unit),
        _ => None,
    }
}

fn no_hero_row(_id: HeroId) -> Option<&'static HeroDef> {
    unreachable!("the unit is of no hero")
}

fn no_hero_data(_id: HeroId) -> Option<&'static HeroData> {
    unreachable!("the unit is of no hero")
}

fn no_sale(_id: ItemId) -> Option<&'static ItemDef> {
    unreachable!("nothing is sold")
}

const SEAT: SlotId = SlotId::of::<0>();
const HERO: EntityId = EntityId::new(1, 1);

/// A healthy hero of [`SEAT`] with nothing on its bar, in its bag or on it.
fn quiet_unit() -> UnitView {
    UnitView {
        id: HERO,
        kind: UnitKind::Hero,
        team: Team::Radiant,
        pos: Vec2::ZERO,
        facing: Angle::default(),
        hp: 500,
        max_hp: 500,
        mana: 500,
        max_mana: 500,
        move_speed: Fixed::ZERO,
        attack_damage: 0,
        attack_range: Fixed::ZERO,
        attack_time: GameSpan::from_millis(1700),
        attack_point: GameSpan::from_millis(500),
        attack_speed: Fixed::from_int(crate::rules::BASE_ATTACK_SPEED),
        armor: Fixed::ZERO,
        magic_resist: Fixed::ZERO,
        collision: Fixed::ZERO,
        bound: Fixed::ZERO,
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero: None,
        owner: Some(SEAT),
        level: 1,
        abilities: Vec::new(),
        items: Vec::new(),
        effects: Vec::new(),
        attack_damage_min: 0,
        attack_damage_max: 0,
        hp_regen: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        town_portal: None,
        neutral_creep: None,
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        seen_by: None,
        hit_health: None,
        vision_grant: None,
        gathering: None,
        lit_for: None,
        forced: None,
        creep_tier: None,
        neutral: None,
        is_illusion: false,
        barriers: Vec::new(),
        activity: ActivityView::default(),
        summoned_by: None,
        template: None,
        objective_ready: None,
        action: None,
        host: None,
        look: 0,
        upgrades: UnitUpgrades::default(),
        own: None,
    }
}

/// The scoreboard's row of [`SEAT`], whose hero stands.
fn quiet_player() -> PlayerView {
    PlayerView {
        slot: SEAT,
        team: Team::Radiant,
        hero: HeroId(0),
        unit: Some(HERO),
        level: 1,
        kills: 0,
        deaths: 0,
        assists: 0,
        respawn_left: Ticks::ZERO,
        seen_at: None,
        bought_back_at: None,
        abandoned: false,
        connected: true,
        own: None,
    }
}

/// A map with nothing on it: none of the orders below ask where a shop or a building is.
const EMPTY_MAP: MapDef = MapDef {
    name: "",
    home_shops: &[],
    secret_shops: &[],
    radiant_towers: &[],
    dire_towers: &[],
    barracks: [&[]; 2],
    fillers: [&[]; 2],
    protection: &[],
    lane_corners: &[],
    lairs: &[],
    boss_zones: &[],
    no_wards: &[],
    camps: &[],
    outposts: &[],
    watchers: &[],
    shrines: &[],
    lotus_pools: &[],
    base_blockers: &[],
    twin_gates: &[],
    ..MAPS[0]
};
const RULES: MatchRules = solo_mid_rules(&EMPTY_MAP);

/// What `admit` says of an order. The view is not taken down afterwards, which proves nothing and takes long.
fn verdict_of(
    view: WorldView,
    player: PlayerView,
    cheats: bool,
    named: Option<EntityId>,
    order: Order,
    queue: QueueMode,
) -> Verdict {
    let (view, player) = (ManuallyDrop::new(view), ManuallyDrop::new(player));
    let facts = ManuallyDrop::new(facts_of(&view, &player, cheats));
    assert!(facts.bounded());
    admit(&facts, named, order, queue)
}

fn facts_of<'a>(view: &'a WorldView, player: &'a PlayerView, cheats: bool) -> Facts<'a> {
    Facts::new(view, player, &EMPTY_MAP, RULES, Catalogue::FULL, cheats)
}

fn any_queue_mode() -> QueueMode {
    if kani::any() {
        QueueMode::Append
    } else {
        QueueMode::Now
    }
}

#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(dotaoss_proto::WorldView::unit, stub_unit)]
#[kani::stub(crate::ability::ability_def, no_ability_row)]
#[kani::stub(crate::item::item_def, no_item_row)]
#[kani::stub(
    crate::admission::Facts::body_order,
    crate::admission::Facts::no_body_order
)]
#[kani::stub(crate::admission::Facts::buy, crate::admission::Facts::no_purchase)]
#[kani::stub(
    crate::admission::Facts::craft_neutral,
    crate::admission::Facts::no_craft
)]
#[kani::stub(
    crate::admission::Facts::learn_while_dead,
    crate::admission::Facts::no_learning
)]
fn admission_refuses_foreign_and_fallen_units() {
    if kani::any() {
        refuses_the_seat_in_a_pause();
        return;
    }
    let controllable_by: Option<u16> = kani::any();
    let unit = UnitView {
        id: any_entity(),
        team: any_team(),
        hp: kani::any(),
        owner: kani::any::<bool>().then(any_owner),
        own: controllable_by.map(|cb| dotaoss_proto::OwnUnitView {
            controllable_by: Some(cb),
            ..Default::default()
        }),
        ..quiet_unit()
    };
    let player = PlayerView {
        slot: assume_some(SlotId::new(kani::any())),
        team: any_team(),
        unit: kani::any::<bool>().then(any_entity),
        respawn_left: Ticks::new(kani::any()),
        ..quiet_player()
    };
    let named: Option<EntityId> = kani::any::<bool>().then(any_entity);
    let viewer = kani::any::<bool>().then(any_team);
    let foreign_view = viewer.is_some_and(|side| side != player.team);
    let pause = kani::any::<bool>().then(any_pause);
    let cheats: bool = kani::any();
    let order = any_order();

    let of_the_hero = named.is_none() || named == player.unit;
    let fallen = player.respawn_left > Ticks::ZERO && of_the_hero;
    let found = named.or(player.unit) == Some(unit.id);
    let ally = unit.team == player.team;
    let drives = match unit.controllable_by() {
        Some(seats) => (u32::from(seats) >> player.slot.index()) & 1 == 1 && (ally || cheats),
        None => ally && unit.owner == Some(player.slot),
    };
    if foreign_view {
        // Its owner is told nothing, whatever the order.
    } else if pause.is_some() {
        // Nor is any order taken, not even one to a unit of the seat that stands.
    } else if fallen {
        kani::assume(!matches!(Act::of(&order), Act::Learn | Act::SeatOrder));
    } else {
        kani::assume(!found || !drives || unit.hp <= 0);
    }

    let withheld = cheats && !ally && unit.owner.is_some();
    let stands = found && drives && unit.hp > 0 && !fallen;
    let view = WorldView {
        viewer,
        pause,
        units: vec![unit],
        ..WorldView::default()
    };
    let verdict = verdict_of(view, player, cheats, named, order, any_queue_mode());
    assert!(!verdict.is_legal());
    if foreign_view {
        assert_eq!(verdict, Verdict::Unknown(UnknownReason::HiddenState));
        kani::cover!(true, "a view of the other side");
    } else if pause.is_some() {
        assert_eq!(verdict, Verdict::Illegal(RejectReason::NotReady));
        kani::cover!(stands, "a pause refuses an order to a hero that stands");
    } else if fallen {
        assert_eq!(verdict, Verdict::Illegal(RejectReason::HeroDead));
        kani::cover!(true, "the fallen hero acts");
    } else if !found {
        kani::cover!(true, "a unit the view does not hold");
    } else if !drives {
        assert_eq!(
            verdict,
            if withheld {
                Verdict::Unknown(UnknownReason::HiddenState)
            } else {
                Verdict::Illegal(RejectReason::NotYourUnit)
            }
        );
        kani::cover!(ally && !withheld, "a teammate's unit");
        kani::cover!(!ally && !withheld, "an enemy's unit");
    } else {
        assert_eq!(verdict, Verdict::Illegal(RejectReason::HeroDead));
        kani::cover!(true, "a dead unit of the seat");
    }
}

/// What a seat asks for itself and a cheat are refused in a pause as an order to a unit is.
fn refuses_the_seat_in_a_pause() {
    let player = ManuallyDrop::new(PlayerView {
        team: any_team(),
        ..quiet_player()
    });
    let viewer = kani::any::<bool>().then(any_team);
    let view = ManuallyDrop::new(WorldView {
        viewer,
        pause: Some(any_pause()),
        ..WorldView::default()
    });
    let facts = ManuallyDrop::new(facts_of(&view, &player, kani::any()));
    let cheats: bool = kani::any();
    let verdict = if cheats {
        admit_cheat(&facts, kani::any::<bool>().then(any_entity), &any_cheat())
    } else {
        admit_seat(&facts, any_seat_order())
    };
    if viewer.is_some_and(|side| side != player.team) {
        assert_eq!(verdict, Verdict::Unknown(UnknownReason::HiddenState));
    } else {
        assert_eq!(verdict, Verdict::Illegal(RejectReason::NotReady));
        kani::cover!(cheats, "a cheat in a pause");
        kani::cover!(!cheats, "an order of the seat in a pause");
    }
}

fn any_pause() -> PauseView {
    PauseView {
        paused_by: kani::any::<bool>().then(any_owner),
        resume_countdown: Ticks::new(kani::any()),
        unpause_lock: Ticks::new(kani::any()),
    }
}

fn any_seat_order() -> SeatOrder {
    match kani::any::<u8>() {
        0 => SeatOrder::Glyph,
        1 => SeatOrder::Buyback,
        2 => SeatOrder::Scan {
            at: MapPos::clamped(any_vec2()),
        },
        _ => SeatOrder::EjectFromStash {
            slot: assume_some(StashSlot::new(kani::any())),
        },
    }
}

/// Abilities with rules of their own, for which no reason is claimed below.
fn ordinary(id: AbilityId) -> bool {
    use AbilityId as Ab;
    !matches!(
        id,
        Ab::EMPTY
            | Ab::ARMAGEDDON
            | Ab::FREEZING_FIELD_STOP
            | Ab::NOTHL_PROJECTION_END
            | Ab::BERSERKERS_BLOOD
            | Ab::DISPERSION
            | Ab::URSA_ENRAGE
            | Ab::REFRACTION
            | Ab::BATTLE_TRANCE
            | Ab::OVERWHELMING_ODDS
            | Ab::PRESS_THE_ATTACK
            | Ab::CAPTURE
            | Ab::LAMP_USE
            | Ab::TWIN_GATE_WARP
            | Ab::BLOOD_MAGIC
            | Ab::REINCARNATION
            | Ab::STATIC_REMNANT
            | Ab::WISP_RELOCATE
            | Ab::KEEN_TELEPORT
    )
}

fn any_ability() -> AbilityView {
    let cd = Ticks::new(kani::any());
    AbilityView {
        id: AbilityId(kani::any()),
        level: kani::any(),
        max_level: 4,
        aim: aim_of(ROW.load(Ordering::Relaxed)),
        passive: kani::any(),
        on: kani::any(),
        own: Some(OwnAbilityView {
            cooldown: (!cd.is_zero()).then_some(CooldownView {
                left: cd,
                total: cd,
            }),
            mana_cost: any_cost(),
            range: None,
            learnable: false,
            enabled: true,
            charges: 0,
            charge_restore: None,
        }),
    }
}

fn any_item() -> ItemView {
    let cd = Ticks::new(kani::any());
    ItemView {
        id: ItemId(kani::any()),
        level: 1,
        charges: kani::any(),
        mode: None,
        aim: kani::any::<bool>().then_some(aim_of(ROW.load(Ordering::Relaxed))),
        owner: SEAT,
        dispenser: None,
        rune: None,
        expires_in: None,
        on: None,
        own: Some(OwnItemView {
            cooldown: (!cd.is_zero()).then_some(CooldownView {
                left: cd,
                total: cd,
            }),
            mute_left: Ticks::new(kani::any()),
            mana_cost: any_cost(),
            range: Some(0),
            recharge_left: Ticks::ZERO,
            selling: false,
            locked: false,
            disassembly: None,
            sell_price: None,
            rune_left: None,
        }),
    }
}

fn any_cost() -> i32 {
    let cost = kani::any();
    kani::assume(cost >= 0);
    cost
}

fn any_controls() -> StatusFlags {
    StatusFlags {
        bits: kani::any::<u32>() & StatusFlags::CONTROLS,
    }
}

/// What the seat of `unit` is told of an order to it, seeing nothing else.
fn verdict_for(unit: UnitView, order: Order) -> Verdict {
    let view = WorldView {
        viewer: Some(Team::Radiant),
        units: vec![unit],
        ..WorldView::default()
    };
    verdict_of(view, quiet_player(), false, None, order, QueueMode::Now)
}

#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(dotaoss_proto::WorldView::unit, stub_unit)]
#[kani::stub(crate::ability::ability_def, stub_ability_row)]
#[kani::stub(crate::item::item_def, stub_item_row)]
#[kani::stub(crate::hero::hero_def, no_hero_row)]
#[kani::stub(crate::hero::hero_data, no_hero_data)]
#[kani::stub(crate::hero_data::ability_data, stub_ability_data)]
#[kani::stub(crate::economy::sold, no_sale)]
#[kani::stub(crate::admission::Facts::buy, crate::admission::Facts::no_purchase)]
#[kani::stub(
    crate::admission::Facts::cast_unit_target,
    crate::admission::Facts::no_seen_target
)]
#[kani::stub(crate::admission::Facts::use_item, crate::admission::Facts::no_use)]
#[kani::stub(crate::admission::rules::effective_targeting, stub_effective_targeting)]
fn admission_refuses_a_cast_for_its_reason() {
    let row = any_row();
    let ability = any_ability();
    let statuses = any_controls();
    let on = |flag: u32| statuses.bits & flag != 0;
    let mana: i32 = kani::any();
    let unit = UnitView {
        mana,
        statuses,
        abilities: vec![ability],
        ..quiet_unit()
    };
    let order = Order::Cast {
        slot: AbilitySlot::of::<0>(),
        target: Target::None,
    };
    let verdict = verdict_for(unit, order);

    let level = ability.level.unwrap_or(0);
    let waits = ability.cooldown_left() > Ticks::ZERO;
    assert!(!(verdict.is_legal() && (ability.passive || level == 0 || waits)));
    kani::assume(ordinary(ability.id));

    let cost = ability.mana_cost().unwrap_or(0);
    let through_stun = row & (CAST_WHILE_STUNNED | MISSING) == CAST_WHILE_STUNNED;
    let roots = on(StatusFlags::ROOTED) || on(StatusFlags::LEASHED);
    let expected = if on(StatusFlags::TAUNTED) && !through_stun {
        Verdict::Illegal(RejectReason::Disabled)
    } else if row & MISSING != 0 {
        Verdict::Illegal(RejectReason::EmptySlot)
    } else if ability.passive {
        Verdict::Illegal(RejectReason::NotCastable)
    } else if level == 0 {
        Verdict::Illegal(RejectReason::NotLearned)
    } else if waits {
        Verdict::Illegal(RejectReason::OnCooldown)
    } else if (on(StatusFlags::FEARED) && !through_stun)
        || on(StatusFlags::HEXED)
        || (roots && row & ROOT_DISABLES != 0)
        || (on(StatusFlags::MUTED) && row & AFFECTED_BY_MUTE != 0)
    {
        Verdict::Illegal(RejectReason::Disabled)
    } else if on(StatusFlags::SILENCED) && row & IGNORE_SILENCE == 0 {
        // What fears silences as well: whether a silence of its own holds beside it the view does not say.
        if on(StatusFlags::FEARED) {
            Verdict::Unknown(UnknownReason::HiddenState)
        } else {
            Verdict::Illegal(RejectReason::Silenced)
        }
    } else if row & NO_TARGET == 0 && !matches!(aim_of(row), Aim::Own | Aim::Building) {
        Verdict::Illegal(RejectReason::WrongTargetKind)
    } else if mana == 1 && cost == 1 {
        Verdict::Unknown(UnknownReason::RoundedMana)
    } else {
        Verdict::from_check(mana >= cost, RejectReason::NotEnoughMana)
    };
    assert_eq!(verdict, expected);
    let refused = |reason| verdict == Verdict::Illegal(reason);
    kani::cover!(refused(RejectReason::NotLearned), "an unlearned ability");
    kani::cover!(refused(RejectReason::OnCooldown), "an ability on cooldown");
    kani::cover!(
        refused(RejectReason::Disabled) && statuses.bits == StatusFlags::HEXED,
        "a hexed caster"
    );
    kani::cover!(refused(RejectReason::Silenced), "a silenced caster");
    kani::cover!(refused(RejectReason::NotEnoughMana), "too little mana");
    kani::cover!(
        verdict.is_legal() && on(StatusFlags::STUNNED),
        "a stun holds a cast back and refuses none"
    );
}

#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(dotaoss_proto::WorldView::unit, stub_unit)]
#[kani::stub(crate::ability::ability_def, stub_ability_row)]
#[kani::stub(crate::item::item_def, stub_item_row)]
#[kani::stub(crate::hero::hero_def, no_hero_row)]
#[kani::stub(crate::hero::hero_data, no_hero_data)]
#[kani::stub(crate::hero_data::ability_data, stub_ability_data)]
#[kani::stub(crate::economy::sold, no_sale)]
#[kani::stub(crate::admission::Facts::buy, crate::admission::Facts::no_purchase)]
#[kani::stub(
    crate::admission::Facts::cast_unit_target,
    crate::admission::Facts::no_seen_target
)]
#[kani::stub(
    crate::admission::Facts::use_item_view,
    crate::admission::Facts::no_item_view
)]
#[kani::stub(
    crate::admission::Facts::cast_blocked_and_mana,
    crate::admission::Facts::no_ability
)]
fn admission_refuses_a_slot_that_holds_nothing() {
    any_row();
    let target = Target::None;
    let asked: u8 = kani::any();
    if asked == 0 {
        let slot = any_ability_slot();
        let verdict = verdict_for(quiet_unit(), Order::Cast { slot, target });
        assert_eq!(verdict, Verdict::Illegal(RejectReason::EmptySlot));
        kani::cover!(true, "a cast past the end of the bar");
    } else if asked == 1 {
        let mut unit = quiet_unit();
        unit.statuses = any_controls();
        unit.abilities = vec![AbilityView {
            id: AbilityId::EMPTY,
            ..any_ability()
        }];
        let slot = AbilitySlot::of::<0>();
        let verdict = verdict_for(unit, Order::Cast { slot, target });
        assert_eq!(verdict, Verdict::Illegal(RejectReason::EmptySlot));
        kani::cover!(true, "a cast from a place the bar keeps free");
    } else {
        let slot = any_item_slot();
        let verdict = verdict_for(quiet_unit(), Order::Use { slot, target });
        // What waits in the stash is used by nobody.
        let stash = in_stash(usize::from(slot.index()));
        let reason = if stash {
            RejectReason::WrongTargetKind
        } else {
            RejectReason::EmptySlot
        };
        assert_eq!(verdict, Verdict::Illegal(reason));
        kani::cover!(stash, "a slot of the stash");
        kani::cover!(!stash, "a slot of the bag");
    }
}

#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(dotaoss_proto::WorldView::unit, stub_unit)]
#[kani::stub(crate::ability::ability_def, stub_ability_row)]
#[kani::stub(crate::item::item_def, stub_item_row)]
#[kani::stub(crate::hero::hero_def, no_hero_row)]
#[kani::stub(crate::hero::hero_data, no_hero_data)]
#[kani::stub(crate::hero_data::ability_data, stub_ability_data)]
#[kani::stub(crate::economy::sold, no_sale)]
#[kani::stub(crate::admission::Facts::buy, crate::admission::Facts::no_purchase)]
#[kani::stub(
    crate::admission::Facts::cast_unit_target,
    crate::admission::Facts::no_seen_target
)]
#[kani::stub(crate::order_rules::item_reaches_kind, stub_item_reaches_kind)]
fn admission_refuses_an_item_for_its_reason() {
    let row = any_row();
    let item = any_item();
    let statuses = any_controls();
    let on = |flag: u32| statuses.bits & flag != 0;
    let mana: i32 = kani::any();
    let unit = UnitView {
        mana,
        statuses,
        items: vec![Some(item)],
        ..quiet_unit()
    };
    let order = Order::Use {
        slot: ItemSlot::of::<0>(),
        target: Target::None,
    };
    let verdict = verdict_for(unit, order);

    let roots = on(StatusFlags::ROOTED) || on(StatusFlags::LEASHED);
    let rounded = mana == 1 && item.mana_cost() == 1;
    // A Chainmail is for its carrier alone, which an order without a target does not name.
    let fits = matches!(item.aim, Some(Aim::Own | Aim::Building)) && item.id != ItemId::CHAINMAIL;
    let expected = if on(StatusFlags::TAUNTED) {
        Verdict::Illegal(RejectReason::Disabled)
    } else if row & MISSING != 0 {
        Verdict::Illegal(RejectReason::EmptySlot)
    } else if item.mute_left() > Ticks::ZERO {
        Verdict::Illegal(RejectReason::NotReady)
    } else if item.aim.is_none() {
        Verdict::Illegal(RejectReason::NotCastable)
    } else if row & HOLDS_CHARGES != 0 && item.charges.is_none() {
        Verdict::Unknown(UnknownReason::MalformedView)
    } else if item.cooldown_left() > Ticks::ZERO {
        Verdict::Illegal(RejectReason::OnCooldown)
    } else if item.charges == Some(0) {
        Verdict::Illegal(RejectReason::NoCharges)
    } else if !fits {
        Verdict::Illegal(RejectReason::WrongTargetKind)
    } else if mana < item.mana_cost() {
        Verdict::Illegal(RejectReason::NotEnoughMana)
    } else if on(StatusFlags::FEARED)
        || on(StatusFlags::HEXED)
        || on(StatusFlags::MUTED)
        || (roots && row & ROOT_DISABLES != 0)
    {
        Verdict::Illegal(RejectReason::Disabled)
    } else if rounded {
        Verdict::Unknown(UnknownReason::RoundedMana)
    } else {
        Verdict::Legal
    };
    let malformed = Verdict::Unknown(UnknownReason::MalformedView);
    if expected == malformed || item.aim == Some(Aim::Building) {
        // What a malformed row or a building asks beside comes on top, and never makes the use legal.
        assert!(!verdict.is_legal());
    } else {
        assert_eq!(verdict, expected);
    }
    let refused = |reason| verdict == Verdict::Illegal(reason);
    kani::cover!(
        refused(RejectReason::NotReady),
        "an item out of the backpack"
    );
    kani::cover!(refused(RejectReason::OnCooldown), "an item on cooldown");
    kani::cover!(refused(RejectReason::NoCharges), "a stack that ran out");
    kani::cover!(refused(RejectReason::NotEnoughMana), "too little mana");
    kani::cover!(
        refused(RejectReason::Disabled) && statuses.bits == StatusFlags::HEXED,
        "a hexed carrier"
    );
    kani::cover!(verdict.is_legal(), "an item that is used");
}

/// The seat sees nothing in the fog of a view of the whole map, be it a unit, an item on the ground or a rune, and nothing that
/// its view does not hold. The proofs after this one take it from here.
#[kani::proof]
#[kani::unwind(4)]
fn admission_sees_no_unit_in_the_fog() {
    let dire: bool = kani::any();
    let team = if dire { Team::Dire } else { Team::Radiant };
    let [unit_id, loot_id, rune_id] = [2, 3, 4].map(|index| EntityId::new(index, 1));
    let hidden = UnitView {
        id: unit_id,
        team: any_team(),
        seen_by: Some(fogged(team)),
        ..quiet_unit()
    };
    let loot = LootView {
        id: loot_id,
        pos: Vec2::ZERO,
        item: ItemId(kani::any()),
        charges: None,
        seen_by: Some(fogged(team)),
        level: 1,
    };
    let rune = RuneView {
        id: rune_id,
        pos: Vec2::ZERO,
        kind: any_rune_kind(),
        gold: None,
        seen_by: Some(fogged(team)),
        expires_at: None,
    };
    let player = ManuallyDrop::new(PlayerView {
        team,
        ..quiet_player()
    });
    let named = any_stranger();
    let whole_map = ManuallyDrop::new(WorldView {
        units: vec![quiet_unit(), hidden],
        loot: vec![loot],
        runes: vec![rune],
        ..WorldView::default()
    });
    let facts = ManuallyDrop::new(facts_of(&whole_map, &player, false));
    assert!(facts.bounded());
    assert!(facts.seen_unit(HERO).is_some());
    assert!(facts.seen_unit(named).is_none());
    assert!(!facts.seen(named));
    kani::cover!(!dire && named == unit_id, "a unit Radiant does not see");
    kani::cover!(dire && named == unit_id, "a unit Dire does not see");
    kani::cover!(named == loot_id, "an item in the fog");
    kani::cover!(named == rune_id, "a rune in the fog");
    kani::cover!(named.index() > 4, "nothing at all");
}

/// Kept from `team`, whether the other side sees it or not.
fn fogged(team: Team) -> SeenBy {
    let other = kani::any();
    SeenBy {
        radiant: team != Team::Radiant && other,
        dire: team != Team::Dire && other,
    }
}

/// Any id but the unit's own.
fn any_stranger() -> EntityId {
    let named = any_entity();
    kani::assume(named != HERO);
    named
}

impl<'a> Facts<'a> {
    /// What [`admission_sees_no_unit_in_the_fog`] proves of any id but the unit's own.
    fn sees_no_unit(&self, id: EntityId) -> Option<&UnitView> {
        assert!(id != HERO);
        None
    }
}

/// What the seat of `unit` is told of an order that names a unit it does not see, by its own view or by one of the whole map.
fn verdict_at_unseen(unit: UnitView, order: Order) -> Verdict {
    verdict_by(kani::any::<bool>().then_some(Team::Radiant), unit, order)
}

fn verdict_by(viewer: Option<Team>, unit: UnitView, order: Order) -> Verdict {
    let view = WorldView {
        viewer,
        units: vec![unit],
        ..WorldView::default()
    };
    verdict_of(view, quiet_player(), false, None, order, QueueMode::Now)
}

/// Both ways a cast or a use names a unit.
fn any_target_at(unit: EntityId) -> Target {
    if kani::any() {
        Target::Unit(unit)
    } else {
        let end = any_vec2();
        Target::VectorUnit { unit, end }
    }
}

#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(dotaoss_proto::WorldView::unit, stub_unit)]
#[kani::stub(crate::ability::ability_def, stub_ability_row)]
#[kani::stub(crate::item::item_def, stub_item_row)]
#[kani::stub(crate::hero::hero_def, no_hero_row)]
#[kani::stub(crate::hero::hero_data, no_hero_data)]
#[kani::stub(crate::hero_data::ability_data, stub_ability_data)]
#[kani::stub(crate::economy::sold, no_sale)]
#[kani::stub(crate::admission::Facts::buy, crate::admission::Facts::no_purchase)]
#[kani::stub(
    crate::admission::Facts::cast_unit_target,
    crate::admission::Facts::no_seen_target
)]
#[kani::stub(crate::order_rules::item_reaches_kind, stub_item_reaches_kind)]
#[kani::stub(
    crate::admission::Facts::seen_unit,
    crate::admission::Facts::sees_no_unit
)]
fn admission_refuses_errands_to_an_unseen_unit() {
    any_row();
    let named = any_stranger();
    let errand: u8 = kani::any();
    let verdict = match errand {
        0 => {
            let target = NavTarget::Unit(named);
            verdict_at_unseen(quiet_unit(), Order::Move { target })
        }
        1 => {
            let target = AttackTarget::Unit(named);
            verdict_at_unseen(quiet_unit(), Order::Attack { target })
        }
        _ => {
            let target = TakeTarget::unit(named);
            verdict_at_unseen(quiet_unit(), Order::Take { target })
        }
    };
    assert_eq!(verdict, Verdict::Illegal(RejectReason::UnknownTarget));
    kani::cover!(errand == 0, "a move to it");
    kani::cover!(errand == 1, "an attack on it");
    kani::cover!(errand > 1, "taking it");
}

#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(dotaoss_proto::WorldView::unit, stub_unit)]
#[kani::stub(crate::ability::ability_def, stub_ability_row)]
#[kani::stub(crate::item::item_def, stub_item_row)]
#[kani::stub(crate::hero::hero_def, no_hero_row)]
#[kani::stub(crate::hero::hero_data, no_hero_data)]
#[kani::stub(crate::hero_data::ability_data, stub_ability_data)]
#[kani::stub(crate::economy::sold, no_sale)]
#[kani::stub(crate::admission::Facts::buy, crate::admission::Facts::no_purchase)]
#[kani::stub(
    crate::admission::Facts::cast_unit_target,
    crate::admission::Facts::no_seen_target
)]
#[kani::stub(crate::order_rules::item_reaches_kind, stub_item_reaches_kind)]
#[kani::stub(
    crate::admission::Facts::seen_unit,
    crate::admission::Facts::sees_no_unit
)]
fn admission_refuses_gifts_to_an_unseen_unit() {
    any_row();
    let unit = UnitView {
        items: vec![Some(any_item())],
        ..quiet_unit()
    };
    let order = Order::Put {
        slot: ItemSlot::of::<0>(),
        target: PutTarget::Unit(any_stranger()),
    };
    let verdict = verdict_at_unseen(unit, order);
    assert!(verdict.is_illegal());
    kani::cover!(
        verdict == Verdict::Illegal(RejectReason::UnknownTarget),
        "nothing but the target bars it"
    );
}

#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(dotaoss_proto::WorldView::unit, stub_unit)]
#[kani::stub(crate::ability::ability_def, stub_ability_row)]
#[kani::stub(crate::item::item_def, stub_item_row)]
#[kani::stub(crate::hero::hero_def, no_hero_row)]
#[kani::stub(crate::hero::hero_data, no_hero_data)]
#[kani::stub(crate::hero_data::ability_data, stub_ability_data)]
#[kani::stub(crate::economy::sold, no_sale)]
#[kani::stub(crate::admission::Facts::buy, crate::admission::Facts::no_purchase)]
#[kani::stub(
    crate::admission::Facts::cast_unit_target,
    crate::admission::Facts::no_seen_target
)]
#[kani::stub(crate::admission::Facts::use_item, crate::admission::Facts::no_use)]
#[kani::stub(crate::admission::rules::effective_targeting, stub_effective_targeting)]
#[kani::stub(
    crate::admission::Facts::seen_unit,
    crate::admission::Facts::sees_no_unit
)]
fn admission_refuses_casts_at_an_unseen_unit() {
    any_row();
    let (ability, mana) = (any_ability(), kani::any());
    let viewer = kani::any::<bool>().then_some(Team::Radiant);
    let verdict_at = |target| {
        let unit = UnitView {
            mana,
            abilities: vec![ability],
            ..quiet_unit()
        };
        let slot = AbilitySlot::of::<0>();
        verdict_by(viewer, unit, Order::Cast { slot, target })
    };
    let target = any_target_at(any_stranger());
    let verdict = verdict_at(target);

    // With Aghanim's Scepter an Electric Vortex is cast around its caster, and a unit named with it is not looked at. That such
    // a cast may be legal tells nothing of the unit: it is answered as one that names none.
    let names_nobody = ability.id == AbilityId::ELECTRIC_VORTEX
        && ability.aim == Aim::Own
        && matches!(target, Target::Unit(_));
    if names_nobody {
        assert_eq!(verdict, verdict_at(Target::None));
        kani::cover!(verdict.is_legal(), "a vortex around its caster");
    } else {
        assert!(!verdict.is_legal());
    }
    let unknown = verdict == Verdict::Illegal(RejectReason::UnknownTarget);
    let vector = matches!(target, Target::VectorUnit { .. });
    kani::cover!(unknown && !vector, "nothing but the unit bars it");
    kani::cover!(
        unknown && vector,
        "nothing but the start of its line bars it"
    );
}

#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(dotaoss_proto::WorldView::unit, stub_unit)]
#[kani::stub(crate::ability::ability_def, stub_ability_row)]
#[kani::stub(crate::item::item_def, stub_item_row_for_another)]
#[kani::stub(crate::hero::hero_def, no_hero_row)]
#[kani::stub(crate::hero::hero_data, no_hero_data)]
#[kani::stub(crate::hero_data::ability_data, stub_ability_data)]
#[kani::stub(crate::economy::sold, no_sale)]
#[kani::stub(crate::admission::Facts::buy, crate::admission::Facts::no_purchase)]
#[kani::stub(
    crate::admission::Facts::cast_unit_target,
    crate::admission::Facts::no_seen_target
)]
#[kani::stub(crate::order_rules::item_reaches_kind, stub_item_reaches_kind)]
#[kani::stub(
    crate::admission::Facts::seen_unit,
    crate::admission::Facts::sees_no_unit
)]
fn admission_refuses_items_at_an_unseen_unit() {
    let row = any_row();
    let target = any_target_at(any_stranger());
    let unit = UnitView {
        mana: kani::any(),
        items: vec![Some(any_item())],
        ..quiet_unit()
    };
    let order = Order::Use {
        slot: ItemSlot::of::<0>(),
        target,
    };
    let verdict = verdict_at_unseen(unit, order);
    assert!(!verdict.is_legal());
    let unknown = verdict == Verdict::Illegal(RejectReason::UnknownTarget);
    let vector = matches!(target, Target::VectorUnit { .. });
    let mends = (row >> KIND_SHIFT) % 8 == 3;
    kani::cover!(unknown && !vector, "nothing but the unit bars it");
    kani::cover!(
        unknown && vector,
        "nothing but the start of its line bars it"
    );
    kani::cover!(unknown && mends, "an item that mends an ally");
}

fn quiet_effect(id: EffectId) -> EffectView {
    EffectView {
        id,
        key: 0,
        time: None,
        stacks: None,
        caster: None,
        inflictor: None,
        effective_controls: 0,
    }
}

/// What bars a whole kind of order, before anything it names is looked at.
#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(dotaoss_proto::WorldView::unit, stub_unit)]
#[kani::stub(crate::ability::ability_def, stub_ability_row)]
#[kani::stub(crate::item::item_def, stub_item_row)]
#[kani::stub(crate::hero::hero_def, no_hero_row)]
#[kani::stub(crate::hero::hero_data, no_hero_data)]
#[kani::stub(crate::hero_data::ability_data, stub_ability_data)]
#[kani::stub(crate::economy::sold, no_sale)]
#[kani::stub(crate::admission::Facts::buy, crate::admission::Facts::no_purchase)]
#[kani::stub(
    crate::admission::Facts::cast_unit_target,
    crate::admission::Facts::no_seen_target
)]
#[kani::stub(crate::order_rules::item_reaches_kind, stub_item_reaches_kind)]
fn admission_refuses_orders_to_a_controlled_unit() {
    any_row();
    let mut trance = quiet_unit();
    trance.effects = vec![quiet_effect(EffectId::BATTLE_TRANCE)];
    let mut taunted = quiet_unit();
    taunted.statuses.bits = StatusFlags::TAUNTED | any_controls().bits;

    let spot = any_vec2();
    let walk = Order::Move {
        target: NavTarget::Pos(spot),
    };
    let attack = Order::Attack {
        target: AttackTarget::Pos(spot),
    };
    let asked: u8 = kani::any();
    let verdict = match asked {
        // A trance picks its own fights.
        0 => verdict_for(trance, walk),
        1 => verdict_for(trance, attack),
        2 => verdict_for(trance, Order::MoveDirection { toward: spot }),
        3 => verdict_for(trance, Order::Patrol { to: spot }),
        // A taunt picks its target.
        4 => verdict_for(taunted, walk),
        5 => verdict_for(taunted, attack),
        6 => verdict_for(
            taunted,
            Order::ToggleAuto {
                slot: any_ability_slot(),
            },
        ),
        _ => verdict_for(
            taunted,
            Order::Take {
                target: TakeTarget::unit(any_entity()),
            },
        ),
    };
    assert_eq!(verdict, Verdict::Illegal(RejectReason::Disabled));
    kani::cover!(asked < 4, "a unit in a trance");
    kani::cover!(asked >= 4, "a taunted unit");
}

/// What is done to an item at once waits for no stun, where a cast and a use do: it is refused.
#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(dotaoss_proto::WorldView::unit, stub_unit)]
#[kani::stub(crate::ability::ability_def, stub_ability_row)]
#[kani::stub(crate::item::item_def, stub_item_row)]
#[kani::stub(crate::hero::hero_def, no_hero_row)]
#[kani::stub(crate::hero::hero_data, no_hero_data)]
#[kani::stub(crate::hero_data::ability_data, stub_ability_data)]
#[kani::stub(crate::economy::sold, no_sale)]
#[kani::stub(crate::admission::Facts::buy, crate::admission::Facts::no_purchase)]
#[kani::stub(
    crate::admission::Facts::cast_unit_target,
    crate::admission::Facts::no_seen_target
)]
#[kani::stub(crate::order_rules::item_reaches_kind, stub_item_reaches_kind)]
fn admission_refuses_a_held_unit_its_bag() {
    any_row();
    let mut unit = quiet_unit();
    unit.statuses = any_controls();
    let bars = StatusFlags::STUNNED | StatusFlags::FEARED | StatusFlags::HEXED | StatusFlags::MUTED;
    kani::assume(unit.statuses.bits & bars != 0);
    kani::cover!(unit.statuses.bits == StatusFlags::STUNNED, "a stun alone");
    unit.items = vec![Some(ItemView {
        id: ItemId::WARD_DISPENSER,
        ..any_item()
    })];
    let verdict = verdict_for(
        unit,
        Order::SwitchWard {
            slot: ItemSlot::of::<0>(),
        },
    );
    assert_eq!(verdict, Verdict::Illegal(RejectReason::Disabled));
}
