#![cfg(kani)]
//! Bounded Kani formal proofs for `dotaoss_core` admission and geometry kernels.
//!
//! Covers harnesses `C1`-`C5` and `C10`. Every proof runs under `#[cfg(test)]`
//! and `#![cfg(kani)]` so it is excluded from production builds and `BUILD_ID`.

use core::sync::atomic::{AtomicUsize, Ordering};

use dotaoss_proto::{
    AbilityListIndex, AbilitySlot, ArtifactIndex, AttackTarget, BoundedModifierSpec, Cheat,
    CheatDamage, CheatExperience, CheatGameTime, CheatGold, CheatHealthPct, CheatHitDamage,
    CheatHp, CheatMadstone, CheatMana, CheatManaPct, CheatNeutralTier, CheatRestoreBp, ControlKind,
    CreepSide, CreepTier, DamageKind, DemoUnit, EffectId, EnchantmentIndex, EntityId, Fixed,
    HeroId, ItemId, ItemSlot, LaneCreepKind, MAX_CHEAT_EXPERIENCE, MAX_CHEAT_GAME_TIME_SECS,
    MAX_CHEAT_HIT_DAMAGE, MAX_CHEAT_MADSTONE, MAX_CHEAT_VITALS, MapPos, ModifierSpec,
    ModifierTicks, NEUTRAL_SLOT, NavTarget, NeutralId, Order, PutTarget, RejectReason, RuneKind,
    SlotId, TakeTarget, TalentSlot, Target, Team, UnitKind, UpgradeKind, Vec2,
    modifier_ticks_bounded,
};

use crate::{
    Catalogue, EFFECT_COUNT, HERO_COUNT, HEROES, HeroDef, ITEM_COUNT, ITEM_DEBUFF_IMMUNITY_EFFECT,
    ITEMS, ItemDef, ModFlags, NEUTRAL_CRAFTING, OrderItemFacts, SCYTHE_HEX_EFFECT,
    SUPER_MELEE_CREEP, SwapConditions, UnitDef, cheat_access, cheat_refusal, clamp_to_map,
    demo_unit_def, hero_def, in_backpack, in_inventory, in_neutral, in_stash, in_town_portal,
    isqrt64, item_def, neutral_artifact_tier, neutral_enchantment_level, projected_order_controls,
    rules, swap_refusal, valid_item_slot,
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
    kani::assume(tag < 55);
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
            health_bp: assume_some(CheatRestoreBp::new(kani::any())),
            mana_bp: assume_some(CheatRestoreBp::new(kani::any())),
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
            spells: kani::any(),
            health: kani::any(),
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
            hp: kani::any::<Option<i32>>().map(|hp| assume_some(CheatHp::new(hp))),
            mana: kani::any::<Option<i32>>().map(|mana| assume_some(CheatMana::new(mana))),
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
            tier: assume_some(CheatNeutralTier::new(kani::any())),
            artifact: ItemId(kani::any()),
            enchantment: any_option_item_id(),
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
        _ => Cheat::ReliableGold {
            amount: assume_some(CheatGold::new(kani::any())),
        },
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
                Cheat::RefreshHero { spells, health } => {
                    assert!(spells || health);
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
                Cheat::Restore {
                    health_bp, mana_bp, ..
                } => {
                    assert!(health_bp.get() <= 10_000);
                    assert!(mana_bp.get() <= 10_000);
                    assert!(health_bp.get() > 0 || mana_bp.get() > 0);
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
                Cheat::SetVitals { hp, mana, .. } => {
                    assert!(hp.is_some() || mana.is_some());
                    if let Some(hp) = hp {
                        assert!((1..=MAX_CHEAT_VITALS).contains(&hp.get()));
                    }
                    if let Some(mana) = mana {
                        assert!((0..=MAX_CHEAT_VITALS).contains(&mana.get()));
                    }
                }
                Cheat::EquipNeutral {
                    tier,
                    artifact,
                    enchantment,
                    ..
                } => {
                    let tier = tier.get();
                    assert!(tier >= 1 && usize::from(tier) <= NEUTRAL_CRAFTING.tiers.len());
                    assert!(neutral_artifact_tier(artifact).is_some_and(|t| t <= tier));
                    if let Some(ench) = enchantment {
                        assert!(neutral_enchantment_level(tier, ench).is_some());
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

    match swap_refusal(from, to, source, target, facts) {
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
            if src.rune {
                assert!(in_inventory(to));
            }
            if let Some(dst) = target
                && dst.rune
            {
                assert!(in_inventory(from));
            }
            if in_town_portal(to) {
                assert!(facts.has_portal);
                assert_eq!(src.id, ItemId::TOWN_PORTAL_SCROLL);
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
            kani::cover!(true, "valid swap accepted");
            kani::cover!(in_town_portal(to), "valid town portal swap accepted");
        }
        Err(reason) => {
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
