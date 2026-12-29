//! What the next cast of an ability or an item costs its owner.
//!
//! An entity holds the cost as Dota last worked it out, which is when it was cast or learned. A
//! Kaya bought since, or a rune run out since, does not show there until the next cast. So the
//! cost is worked out anew from the table, and the entity tells only whether there is any.

use dotaoss_core::ability_charges::ability_charge_spec;
use dotaoss_core::rules::NOMINAL_BP;
use dotaoss_core::{
    AbilityValue, SCEPTER_BONUS, SHARD_BONUS, ability_cooldown, ability_data, ability_def,
    ability_mana_cost, ability_passive, cost_after, cut_rate, has_talent_key_of, item_def,
    upgrade_option,
};
use dotaoss_proto::{
    AbilityId, AbilityView, EffectId, EntityId, HeroId, HeroUpgrades, ItemId, ItemView,
    NeutralEquipmentView, PlayerView, SlotId, Talents, UnitView, WorldView,
};
use rustc_hash::FxHashMap;
use std::sync::LazyLock;

/// Abilities whose cost stands under another name than the usual, and where.
const COSTS_ELSEWHERE: [(AbilityId, AbilityId, &str); 5] = [
    (AbilityId::OVERLOAD, AbilityId::OVERLOAD, "shard_manacost"),
    (
        AbilityId::GRAVEKEEPERS_CLOAK,
        AbilityId::GRAVEKEEPERS_CLOAK,
        "shard_manacost",
    ),
    (
        AbilityId::CLOAK_STONE_FORM,
        AbilityId::GRAVEKEEPERS_CLOAK,
        "shard_manacost",
    ),
    (
        AbilityId::DISPERSION,
        AbilityId::DISPERSION,
        "activation_manacost",
    ),
    (
        AbilityId::BRISTLEBACK,
        AbilityId::BRISTLEBACK,
        "activation_manacost",
    ),
];

/// What a Croak of Genius takes off a cost, in basis points.
const CROAK_CUT_BP: i32 = dotaoss_core::heroes::largo::data::LARGO_CROAK_OF_GENIUS_V
    .mana_cost_reduction
    .at(0)
    .int()
    * 100;

/// The rows that tell the cost of an ability with the talents that change it, by its number.
static COST_ROWS: LazyLock<Vec<Option<&'static AbilityValue>>> = LazyLock::new(|| {
    let row = |ability: AbilityId, key: &str| ability_data(ability_def(ability)?.key)?.find(key);
    (0..dotaoss_core::ABILITIES.len())
        .map(|number| {
            let ability = AbilityId(u16::try_from(number).ok()?);
            let elsewhere = COSTS_ELSEWHERE.iter().find(|(id, ..)| *id == ability);
            match elsewhere {
                Some(&(_, owner, key)) => row(owner, key),
                None => row(ability, "AbilityManaCost").or_else(|| row(ability, "AbilityManacost")),
            }
        })
        .collect()
});

/// Extra per-tick Source 2 facts that `WorldView` alone does not carry.
#[derive(Default)]
pub(super) struct TickManaContext {
    /// Whether `stolen` comes from authoritative Source 2 `m_bIsStolen` flags.
    pub(super) has_source_stolen: bool,
    /// Stolen abilities per unit (`m_bIsStolen == true`).
    pub(super) stolen: FxHashMap<EntityId, Vec<AbilityId>>,
    /// Neutral artifact Dormant Curio potency per standing unit (when != 100).
    pub(super) neutral_potency: FxHashMap<EntityId, i32>,
    /// Current mana cost rate in basis points for dead heroes (excluding dispelled buffs).
    pub(super) dead_rates: FxHashMap<SlotId, i32>,
    /// Neutral artifact Dormant Curio potency per dead hero seat (when != 100).
    pub(super) dead_neutral_potency: FxHashMap<SlotId, i32>,
}

impl TickManaContext {
    fn stolen_for(&self, unit_id: EntityId) -> Option<&[AbilityId]> {
        self.has_source_stolen
            .then(|| self.stolen.get(&unit_id).map_or(&[][..], Vec::as_slice))
    }

    fn potency_for(&self, unit_id: EntityId) -> i32 {
        self.neutral_potency.get(&unit_id).copied().unwrap_or(100)
    }
}

/// What of a hero bears on the costs of its spells.
struct Payer {
    hero: Option<HeroId>,
    talents: Talents,
    upgrades: HeroUpgrades,
    /// What the hero paid of a cost when it last stood, in basis points.
    rate: i32,
    /// What Rubick had stolen before he learned to cast stolen spells for less: those he pays in
    /// full until he loses them.
    dear: Vec<AbilityId>,
    /// Abilities currently marked stolen on Rubick when he last stood.
    stolen: Vec<AbilityId>,
}

impl Default for Payer {
    fn default() -> Self {
        Self {
            hero: None,
            talents: Talents::default(),
            upgrades: HeroUpgrades::default(),
            rate: NOMINAL_BP,
            dear: Vec::new(),
            stolen: Vec::new(),
        }
    }
}

impl Payer {
    fn effective_upgrades(&self, unit: Option<&UnitView>) -> HeroUpgrades {
        let Some(unit) = unit else {
            return self.upgrades;
        };
        HeroUpgrades {
            scepter_blessing: self.upgrades.scepter_blessing || unit.upgrades.scepter,
            shard: self.upgrades.shard || unit.upgrades.shard,
            ..self.upgrades
        }
    }

    fn holds(&self, key: &str, upgrades: HeroUpgrades) -> bool {
        let chose = |option: u8, chosen: u8| option == 0 || option == chosen;
        if let Some(option) = upgrade_option(key, SCEPTER_BONUS) {
            return upgrades.scepter_blessing && chose(option, upgrades.scepter_option);
        }
        if let Some(option) = upgrade_option(key, SHARD_BONUS) {
            return upgrades.shard && chose(option, upgrades.shard_option);
        }
        self.hero
            .is_some_and(|hero| has_talent_key_of(hero, self.talents, key))
    }

    /// The number an ability has under `key` at a rank, in thousandths. Zero when it has none.
    fn thousandths(&self, ability: AbilityId, key: &str, rank: u8, upgrades: HeroUpgrades) -> i64 {
        let row = ability_def(ability).and_then(|def| ability_data(def.key)?.find(key));
        row.map_or(0, |value| {
            let rank = usize::from(rank.saturating_sub(1));
            i64::from(value.talented(rank, |key| self.holds(key, upgrades)).0)
        })
    }

    /// What a stolen spell costs Rubick less, in thousandths of a percent.
    fn stolen_discount(&self, upgrades: HeroUpgrades) -> i64 {
        self.thousandths(AbilityId::SPELL_STEAL, "stolen_mana_reduction", 1, upgrades)
    }

    fn stands(&mut self, unit: &UnitView, ctx: &TickManaContext) {
        let upgrades = self.effective_upgrades(Some(unit));
        self.rate = rate_of(unit, self, upgrades, ctx.potency_for(unit.id));
        if self.hero != Some(HeroId::RUBICK) {
            return;
        }
        let learned = self.stolen_discount(upgrades) > 0;
        let stolen_set = ctx.stolen_for(unit.id);
        let held = unit.abilities.iter().chain(unit.hidden_abilities());
        let stolen: Vec<AbilityId> = held
            .map(|held| held.id)
            .filter(|&held| is_stolen_on(held, stolen_set))
            .collect();
        self.dear = stolen
            .iter()
            .copied()
            .filter(|spell| !learned || self.dear.contains(spell))
            .collect();
        self.stolen = stolen;
    }
}

/// Works out the costs told, and remembers what each hero pays by.
#[derive(Default)]
pub(super) struct ManaCosts {
    payers: FxHashMap<SlotId, Payer>,
}

impl ManaCosts {
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.payers.is_empty()
    }

    #[cfg(test)]
    pub(super) fn settle(&mut self, view: &mut WorldView) {
        self.settle_in_tick(view, &TickManaContext::default());
    }

    pub(super) fn settle_in_tick(&mut self, view: &mut WorldView, ctx: &TickManaContext) {
        for player in &view.players {
            let payer = self.payers.entry(player.slot).or_default();
            let talents = view.talents.iter().find(|held| held.slot == player.slot);
            payer.hero = Some(player.hero);
            payer.talents = talents.map(|held| held.learned).unwrap_or_default();
            payer.upgrades = player.upgrades().unwrap_or_default();
        }
        let nobody = Payer::default();
        for unit in &mut view.units {
            if unit.hero.is_none() {
                settle_unit(unit, &nobody, ctx);
                continue;
            }
            let seat = seat_of(&view.players, unit);
            let payer = seat.and_then(|seat| self.payers.get_mut(&seat.slot));
            if let Some(payer) = payer {
                if seat.is_some_and(|seat| seat.unit == Some(unit.id)) {
                    payer.stands(unit, ctx);
                }
                settle_unit(unit, payer, ctx);
            } else {
                settle_unit(unit, &nobody, ctx);
            }
        }
        for player in &mut view.players {
            let player_slot = player.slot;
            let payer = self.payers.get(&player_slot).unwrap_or(&nobody);
            let dead_rate = ctx.dead_rates.get(&player_slot).copied();
            let dead_potency = ctx
                .dead_neutral_potency
                .get(&player_slot)
                .copied()
                .unwrap_or(100);
            let (dead_upgrades, effective_rate) = if let Some(kit) = player.kit() {
                let has_scepter_item = kit
                    .items
                    .iter()
                    .take(dotaoss_proto::limits::INVENTORY_SLOTS)
                    .flatten()
                    .any(|item| {
                        item.id == dotaoss_core::SCEPTER_ITEM && item.mute_left().is_zero()
                    });
                let upgrades = HeroUpgrades {
                    scepter_blessing: payer.upgrades.scepter_blessing || has_scepter_item,
                    ..payer.upgrades
                };
                let rate = match dead_rate {
                    Some(base_rate) => cut_rate(
                        base_rate,
                        harmonizer_cut_of(
                            kit.neutral,
                            &kit.abilities,
                            false,
                            payer,
                            upgrades,
                            dead_potency,
                        ),
                    ),
                    None => payer.rate,
                };
                (upgrades, rate)
            } else {
                (payer.upgrades, dead_rate.unwrap_or(payer.rate))
            };
            if let Some(stash) = player.stash_mut() {
                for item in stash.iter_mut().flatten() {
                    settle_item(item, effective_rate);
                }
            }
            if let Some(bag) = player.courier_bag_mut() {
                for item in bag.iter_mut().flatten() {
                    settle_item(item, effective_rate);
                }
            }
            if let Some(kit) = player.kit_mut() {
                let upgrades = dead_upgrades;
                let rate = effective_rate;
                let mana = (0, kit.max_mana);
                let time_lapse_level = carried_time_lapse_level(kit.abilities.iter());
                let stolen_set = ctx.has_source_stolen.then_some(payer.stolen.as_slice());
                for ability in &mut kit.abilities {
                    settle_ability(
                        ability,
                        payer,
                        upgrades,
                        rate,
                        0,
                        mana,
                        time_lapse_level,
                        stolen_set,
                    );
                }
                let items = kit.items.iter_mut().flatten();
                items
                    .chain(&mut kit.town_portal)
                    .for_each(|item| settle_item(item, rate));
                if let Some(neutral) = &mut kit.neutral
                    && let Some(artifact) = neutral.artifact
                    && let Some(cost) = neutral.mana_cost()
                {
                    neutral.set_mana_cost(Some(item_cost(artifact, cost, rate)));
                }
            }
        }
    }
}

/// The seat whose hero a unit is: the hero itself, a body or an illusion of it that its own seat
/// controls, or one that another seat got of it. Two seats may play the same hero.
fn seat_of<'a>(players: &'a [PlayerView], unit: &UnitView) -> Option<&'a PlayerView> {
    let plays = |seat: &&PlayerView| unit.hero == Some(seat.hero);
    let mut seats = players.iter();
    let itself = seats.find(|seat| seat.unit == Some(unit.id)).filter(plays);
    let controls = |seat: &&PlayerView| unit.owner == Some(seat.slot);
    itself
        .or_else(|| players.iter().filter(plays).find(controls))
        .or_else(|| players.iter().find(plays))
}

/// Whether anything a unit has may cost it mana. Most of what stands on the map has nothing.
fn may_pay(unit: &UnitView) -> bool {
    let mut abilities = unit.abilities.iter().chain(unit.hidden_abilities());
    let mut items = unit.items.iter().flatten().chain(&unit.town_portal);
    abilities.any(|held| held.level == Some(0) || held.mana_cost().is_some_and(|told| told > 0))
        || items.any(|item| item.mana_cost() > 0)
        || unit
            .neutral
            .is_some_and(|neutral| neutral.mana_cost().is_some())
}

fn carried_time_lapse_level<'a>(abilities: impl Iterator<Item = &'a AbilityView>) -> u8 {
    abilities
        .filter(|ability| ability.id == AbilityId::TIME_LAPSE)
        .filter_map(|ability| ability.level)
        .max()
        .unwrap_or(0)
}

fn settle_unit(unit: &mut UnitView, payer: &Payer, ctx: &TickManaContext) {
    if !may_pay(unit) {
        return;
    }
    let upgrades = payer.effective_upgrades(Some(unit));
    let rate = rate_of(unit, payer, upgrades, ctx.potency_for(unit.id));
    let songs = effect_stacks(unit, EffectId::LARGO_GROOVIN);
    let mana = (unit.mana, unit.max_mana);
    let time_lapse_level =
        carried_time_lapse_level(unit.abilities.iter().chain(unit.hidden_abilities()));
    let stolen_set = ctx.stolen_for(unit.id);
    for ability in &mut unit.abilities {
        settle_ability(
            ability,
            payer,
            upgrades,
            rate,
            songs,
            mana,
            time_lapse_level,
            stolen_set,
        );
    }
    if let Some(hidden) = unit.hidden_abilities_mut() {
        for ability in hidden {
            settle_ability(
                ability,
                payer,
                upgrades,
                rate,
                songs,
                mana,
                time_lapse_level,
                stolen_set,
            );
        }
    }
    let items = unit.items.iter_mut().flatten();
    items
        .chain(&mut unit.town_portal)
        .for_each(|item| settle_item(item, rate));
    if let Some(neutral) = &mut unit.neutral
        && let Some(artifact) = neutral.artifact
        && let Some(cost) = neutral.mana_cost()
    {
        neutral.set_mana_cost(Some(item_cost(artifact, cost, rate)));
    }
}

/// The stacks of an effect a unit wears, zero without it.
fn effect_stacks(unit: &UnitView, effect: EffectId) -> i32 {
    let worn = unit.effects.iter().find(|worn| worn.id == effect);
    worn.map_or(0, |worn| {
        i32::try_from(worn.stacks.unwrap_or(1)).unwrap_or(i32::MAX)
    })
}

/// What a unit pays of a cost, in basis points: its own rate, and what is counted at the cast
/// alone: a Harmonizer it wears and a Croak of Genius it is under.
fn rate_of(unit: &UnitView, payer: &Payer, upgrades: HeroUpgrades, potency: i32) -> i32 {
    let mut rate = unit.cast_rates().map_or(NOMINAL_BP, |(_, mana)| mana);
    rate = cut_rate(
        rate,
        harmonizer_cut_of(
            unit.neutral,
            &unit.abilities,
            unit.is_illusion,
            payer,
            upgrades,
            potency,
        ),
    );
    if unit
        .effects
        .iter()
        .any(|worn| worn.id == EffectId::LARGO_CROAK_OF_GENIUS_BUFF)
    {
        rate = cut_rate(rate, CROAK_CUT_BP);
    }
    rate
}

fn harmonizer_ability_cools(
    ability: AbilityId,
    level: u8,
    payer: &Payer,
    upgrades: HeroUpgrades,
) -> bool {
    if ability == AbilityId::ARCTIC_BURN && upgrades.scepter_blessing {
        return false;
    }
    if ability == AbilityId::BRISTLEBACK && !upgrades.scepter_blessing {
        return false;
    }
    if matches!(
        ability,
        AbilityId::OVERLOAD | AbilityId::DISPERSION | AbilityId::GRAVEKEEPERS_CLOAK
    ) && !upgrades.shard
    {
        return false;
    }
    let cd_ticks = ability_def(ability)
        .and_then(|def| ability_data(def.key))
        .and_then(|data| data.find("AbilityCooldown"))
        .map(|value| {
            let idx = usize::from(level.max(1) - 1);
            let dec = value.talented(idx, |key| payer.holds(key, upgrades));
            if dec.0 > 0 { dec.secs().ticks() } else { 0 }
        })
        .unwrap_or_else(|| ability_cooldown(ability, level));
    cd_ticks > 0 || ability_charge_spec(ability).is_some()
}

/// What a Harmonizer takes off a cost, in basis points: a share for each spell that is ready.
fn harmonizer_cut_of(
    neutral: Option<NeutralEquipmentView>,
    abilities: &[AbilityView],
    is_illusion: bool,
    payer: &Payer,
    upgrades: HeroUpgrades,
    potency: i32,
) -> i32 {
    let worn = neutral
        .and_then(|neutral| neutral.artifact)
        .and_then(item_def)
        .filter(|item| item.key == "item_harmonizer")
        .filter(|item| !is_illusion || item.works_on_illusions);
    let Some(harmonizer) = worn else {
        return 0;
    };
    let ready = abilities.iter().filter(|ability| {
        let level = ability.level.unwrap_or(0);
        let active = ability_def(ability.id).is_some_and(|def| !def.passive);
        let cools = harmonizer_ability_cools(ability.id, level, payer, upgrades);
        let cooling =
            ability.cooldown_left().count() > 0 || ability.charge_restore_left().count() > 0;
        level > 0 && active && cools && !cooling
    });
    let ready = i32::try_from(ready.count()).unwrap_or(0);
    let per_ready = harmonizer.curio_value(
        "manacost_reduction",
        harmonizer.value_int("manacost_reduction") * 100,
        if is_illusion { 100 } else { potency },
    );
    (per_ready * ready).clamp(0, NOMINAL_BP)
}

fn settle_item(item: &mut ItemView, rate: i32) {
    item.set_mana_cost(item_cost(item.id, item.mana_cost(), rate));
}

fn item_cost(item: ItemId, told: i32, rate: i32) -> i32 {
    match item_def(item).map(|def| def.mana_cost) {
        Some(cost) if cost > 0 && told > 0 => cost_after(cost, rate),
        _ => told,
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "passing per-unit ability settlement context directly without an intermediate wrapper struct"
)]
fn settle_ability(
    ability: &mut AbilityView,
    payer: &Payer,
    upgrades: HeroUpgrades,
    rate: i32,
    songs: i32,
    mana: (i32, i32),
    time_lapse_level: u8,
    stolen_set: Option<&[AbilityId]>,
) {
    let (Some(told), Some(level)) = (ability.mana_cost(), ability.level) else {
        return;
    };
    if ability.id == AbilityId::SUMMON_FAMILIARS && ability.on {
        ability.set_mana_cost(Some(0));
        return;
    }
    if ability.on
        && (ability_def(ability.id).is_some_and(dotaoss_core::AbilityDef::toggle)
            || (ability.id == AbilityId::ARCTIC_BURN && upgrades.scepter_blessing))
    {
        ability.set_mana_cost(Some(0));
        return;
    }
    // Dota prices nothing before it is learned, where the live server tells what its first level
    // costs. One that is off, or paid for in health, costs nothing whatever its table says.
    let unpriced = level == 0 && !ability_passive(ability.id, upgrades);
    if told <= 0 && !unpriced {
        return;
    }
    if let Some(cost) = own_cost(
        ability.id,
        level,
        payer,
        upgrades,
        songs,
        mana,
        time_lapse_level,
        stolen_set,
    ) {
        ability.set_mana_cost(Some(cost_after(cost, rate)));
    }
}

/// What an ability costs before any rate, when its table tells.
#[allow(
    clippy::too_many_arguments,
    reason = "passing per-unit ability pricing context directly without an intermediate wrapper struct"
)]
fn own_cost(
    ability: AbilityId,
    level: u8,
    payer: &Payer,
    upgrades: HeroUpgrades,
    songs: i32,
    mana: (i32, i32),
    time_lapse_level: u8,
    stolen_set: Option<&[AbilityId]>,
) -> Option<i32> {
    let (ability, level) = if ability == AbilityId::TIME_LAPSE_ALLY {
        (AbilityId::TIME_LAPSE, time_lapse_level.max(level))
    } else {
        (ability, level)
    };
    if ability == AbilityId::BRISTLEBACK && !upgrades.scepter_blessing {
        return Some(0);
    }
    if matches!(
        ability,
        AbilityId::OVERLOAD | AbilityId::DISPERSION | AbilityId::GRAVEKEEPERS_CLOAK
    ) && !upgrades.shard
    {
        return Some(0);
    }
    let share_of = |amount: i32, key: &str| {
        let share = i64::from(amount) * payer.thousandths(ability, key, level, upgrades);
        i32::try_from(share / 100_000).unwrap_or(i32::MAX)
    };
    if ability == AbilityId::BALL_LIGHTNING {
        let base = payer.thousandths(ability, "ball_lightning_initial_mana_base", level, upgrades);
        let share = share_of(mana.1, "ball_lightning_initial_mana_percentage");
        return Some(i32::try_from(base / 1000).ok()? + share);
    }
    if ability == AbilityId::UNREFINED_FIREBLAST {
        return Some(share_of(mana.0, "scepter_mana"));
    }
    let def = ability_def(ability)?;
    if mana.1 <= 0 && def.free_without_mana {
        return Some(0);
    }
    let level = level.min(def.max_level);
    let row = COST_ROWS.get(usize::from(ability.0)).copied().flatten();
    let rank = usize::from(level.saturating_sub(1));
    let cost = row.map_or_else(
        || ability_mana_cost(ability, level),
        |row| row.talented(rank, |key| payer.holds(key, upgrades)).trunc(),
    );
    if cost <= 0 {
        return (row.is_some() || !def.mana.is_empty()).then_some(0);
    }
    let mut spared = 0;
    let steals = payer.hero == Some(HeroId::RUBICK);
    if steals && is_stolen_on(ability, stolen_set) && !payer.dear.contains(&ability) {
        let whole = i64::from(ability_mana_cost(ability, level));
        spared += whole * payer.stolen_discount(upgrades) / 100_000;
    }
    if songs > 0 {
        let each = payer.thousandths(ability, "song_cost_reduction_per_stack", level, upgrades);
        spared += each * i64::from(songs) / 1000;
    }
    Some((cost - i32::try_from(spared).unwrap_or(cost)).max(0))
}

/// Whether Rubick got a spell from somebody else.
fn is_stolen_on(ability: AbilityId, stolen_set: Option<&[AbilityId]>) -> bool {
    match stolen_set {
        Some(stolen) => stolen.contains(&ability),
        None => dotaoss_core::hero_def(HeroId::RUBICK)
            .is_some_and(|rubick| !rubick.abilities.contains(&ability)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::combat_state::tests::minimal_unit;
    use super::super::tests::test_player_view;
    use super::*;
    use crate::kit::tests::{equipped_stat_item, stub_ability};
    use dotaoss_proto::{EntityId, Kit, NeutralEquipmentView, TalentView, Team, Ticks, UnitKind};

    fn seat() -> SlotId {
        SlotId::new(3).expect("a seat in range")
    }

    fn spell(id: AbilityId, level: u8, told: i32) -> AbilityView {
        let mut ability = stub_ability(id);
        ability.level = Some(level);
        ability.set_mana_cost(Some(told));
        ability
    }

    /// A view of one hero with these spells, each told at the cost its entity holds.
    fn view_of(hero: HeroId, abilities: Vec<AbilityView>) -> WorldView {
        let mut unit = minimal_unit(EntityId::new(7, 1));
        unit.kind = UnitKind::Hero;
        unit.hero = Some(hero);
        unit.abilities = abilities;
        let mut player = test_player_view(seat(), Team::Radiant);
        player.hero = hero;
        player.unit = Some(unit.id);
        WorldView {
            units: vec![unit],
            players: vec![player],
            ..WorldView::default()
        }
    }

    fn settled(view: &mut WorldView) -> Vec<i32> {
        ManaCosts::default().settle(view);
        costs_of(view)
    }

    fn costs_of(view: &WorldView) -> Vec<i32> {
        let spells = view.units[0].abilities.iter();
        spells.filter_map(|spell| spell.mana_cost()).collect()
    }

    #[test]
    fn a_kaya_cuts_a_cost_before_the_next_cast() {
        let remnant = |told| vec![spell(AbilityId::STATIC_REMNANT, 4, told)];
        let mut view = view_of(HeroId::STORM_SPIRIT, remnant(100));
        view.units[0].set_rates(dotaoss_proto::CastRates {
            cooldown_bp: NOMINAL_BP,
            item_cooldown_bp: NOMINAL_BP,
            mana_cost_bp: 7_500,
        });
        assert_eq!(settled(&mut view), [75]);
    }

    #[test]
    fn a_rune_run_out_since_the_last_cast_cuts_no_cost() {
        let remnant = vec![spell(AbilityId::STATIC_REMNANT, 4, 70)];
        let mut view = view_of(HeroId::STORM_SPIRIT, remnant);
        let bar = dotaoss_core::item_by_key("item_black_king_bar").expect("a known item");
        let mut bar = equipped_stat_item(bar);
        bar.set_mana_cost(35);
        view.units[0].items.push(Some(bar));
        assert_eq!(settled(&mut view), [100]);
        let bar = view.units[0].items[0].expect("the bar is still held");
        assert_eq!(
            Some(bar.mana_cost()),
            item_def(bar.id).map(|def| def.mana_cost)
        );
    }

    #[test]
    fn what_costs_nothing_now_stays_free() {
        let remnant = vec![spell(AbilityId::STATIC_REMNANT, 4, 0)];
        assert_eq!(settled(&mut view_of(HeroId::STORM_SPIRIT, remnant)), [0]);
    }

    #[test]
    fn what_is_not_learned_yet_is_told_at_the_cost_of_its_first_level() {
        let spells = vec![
            spell(AbilityId::STATIC_REMNANT, 0, 0),
            spell(AbilityId::GALVANIZED, 0, 0),
        ];
        let mut view = view_of(HeroId::STORM_SPIRIT, spells);
        view.units[0].set_rates(dotaoss_proto::CastRates {
            cooldown_bp: NOMINAL_BP,
            item_cooldown_bp: NOMINAL_BP,
            mana_cost_bp: 7_500,
        });
        let first = ability_mana_cost(AbilityId::STATIC_REMNANT, 1);
        assert_eq!(settled(&mut view), [cost_after(first, 7_500), 0]);
    }

    #[test]
    fn a_harmonizer_cuts_a_cost_for_each_spell_that_is_ready() {
        let mut spent = spell(AbilityId::ELECTRIC_VORTEX, 4, 90);
        spent.set_cooldown_left(Ticks::new(20));
        let spells = vec![
            spell(AbilityId::STATIC_REMNANT, 4, 100),
            spell(AbilityId::BALL_LIGHTNING, 0, 0),
            spent,
        ];
        let mut view = view_of(HeroId::STORM_SPIRIT, spells);
        view.units[0].neutral = Some(NeutralEquipmentView {
            artifact: Some(dotaoss_core::item_by_key("item_harmonizer").expect("a known item")),
            enchantment: None,
            own: Some(dotaoss_proto::OwnNeutralView::default()),
        });
        assert_eq!(settled(&mut view)[0], 93);
        view.units[0].abilities[2].set_cooldown_left(Ticks::ZERO);
        assert_eq!(settled(&mut view)[0], 86);
    }

    /// What a seat has learned that has the talent of Rubick's to pay less for what he steals.
    fn thriftily(slot: SlotId) -> TalentView {
        let talent = dotaoss_core::hero_talent_keys(HeroId::RUBICK)
            .and_then(|keys| {
                keys.iter()
                    .position(|&key| key == "special_bonus_unique_rubick_6")
            })
            .and_then(|slot| dotaoss_proto::TalentSlot::new(u8::try_from(slot).ok()?))
            .expect("his talent has a slot");
        TalentView {
            slot,
            learned: Talents::default().with(talent).expect("a slot in range"),
            attribute_bonus: 0,
            may_learn: None,
            may_learn_attribute_bonus: None,
        }
    }

    #[test]
    fn of_two_seats_with_one_hero_each_pays_by_what_its_own_has_learned() {
        let other = SlotId::new(8).expect("a seat in range");
        let stolen = || vec![spell(AbilityId::STATIC_REMNANT, 4, 100)];
        let mut view = view_of(HeroId::RUBICK, stolen());
        let theirs = view_of(HeroId::RUBICK, stolen());
        let mut illusion = theirs.units[0].clone();
        view.talents.push(thriftily(seat()));
        for (mut unit, index) in theirs.units.into_iter().zip([8]) {
            unit.id = EntityId::new(index, 1);
            unit.owner = Some(other);
            view.units.push(unit);
        }
        illusion.id = EntityId::new(9, 1);
        illusion.owner = Some(other);
        illusion.is_illusion = true;
        view.units.push(illusion);
        for mut player in theirs.players {
            player.slot = other;
            player.unit = Some(EntityId::new(8, 1));
            view.players.push(player);
        }
        ManaCosts::default().settle(&mut view);
        let costs = view.units.iter().map(|unit| unit.abilities[0].mana_cost());
        let [first, second, illusion] = costs.collect::<Vec<_>>()[..] else {
            panic!("three units");
        };
        assert!(first < Some(100), "{first:?}");
        assert_eq!([second, illusion], [Some(100); 2]);
    }

    #[test]
    fn rubicks_talent_spares_him_mana_on_what_he_steals_from_then_on() {
        let own = ability_mana_cost(AbilityId::TELEKINESIS, 4);
        let spells = vec![
            spell(AbilityId::STATIC_REMNANT, 4, 100),
            spell(AbilityId::TELEKINESIS, 4, own),
        ];
        let mut view = view_of(HeroId::RUBICK, spells);
        let mut costs = ManaCosts::default();
        costs.settle(&mut view);
        assert_eq!(costs_of(&view), [100, own]);
        view.talents.push(thriftily(seat()));
        costs.settle(&mut view);
        assert_eq!(costs_of(&view), [100, own], "stolen before the talent");
        assert_eq!(settled(&mut view), [60, own], "stolen after it");
    }

    #[test]
    fn the_fallen_hero_s_kit_costs_what_he_paid_when_he_stood() {
        let remnant = spell(AbilityId::STATIC_REMNANT, 4, 100);
        let mut costs = ManaCosts::default();
        let mut standing = view_of(HeroId::STORM_SPIRIT, vec![remnant]);
        standing.units[0].set_rates(dotaoss_proto::CastRates {
            cooldown_bp: NOMINAL_BP,
            item_cooldown_bp: NOMINAL_BP,
            mana_cost_bp: 7_500,
        });
        costs.settle(&mut standing);
        let mut fallen = view_of(HeroId::STORM_SPIRIT, Vec::new());
        fallen.units.clear();
        fallen.players[0].set_kit(Some(Kit {
            abilities: vec![remnant],
            items: Vec::new(),
            town_portal: None,
            sellable_slots: 0,
            reincarnating: false,
            neutral: None,
            max_hp: 1,
            max_mana: 1,
            recap: None,
        }));
        costs.settle(&mut fallen);
        let kit = fallen.players[0].kit().expect("the kit is told");
        assert_eq!(kit.abilities[0].mana_cost(), Some(75));
    }

    #[test]
    fn dead_hero_harmonizer_discounts_bag_stash_and_courier_equally() {
        let bkb_id = dotaoss_core::item_by_key("item_black_king_bar").expect("bkb");
        let bkb_base = item_def(bkb_id).expect("bkb def").mana_cost;
        let make_bkb = || {
            let mut item = equipped_stat_item(bkb_id);
            item.set_mana_cost(bkb_base);
            item
        };
        let harmonizer = NeutralEquipmentView {
            artifact: Some(dotaoss_core::item_by_key("item_harmonizer").expect("harmonizer")),
            enchantment: None,
            own: Some(dotaoss_proto::OwnNeutralView::default()),
        };
        let remnant = spell(AbilityId::STATIC_REMNANT, 4, 100);
        let mut fallen = view_of(HeroId::STORM_SPIRIT, Vec::new());
        fallen.units.clear();
        fallen.players[0].set_kit(Some(Kit {
            abilities: vec![remnant],
            items: vec![Some(make_bkb())],
            town_portal: None,
            sellable_slots: 0,
            reincarnating: false,
            neutral: Some(harmonizer),
            max_hp: 1,
            max_mana: 1,
            recap: None,
        }));
        fallen.players[0].set_stash(Some(vec![Some(make_bkb())]));
        fallen.players[0].set_courier_bag(Some(vec![Some(make_bkb())]));

        let mut ctx = TickManaContext::default();
        ctx.dead_rates.insert(seat(), NOMINAL_BP);
        ManaCosts::default().settle_in_tick(&mut fallen, &ctx);

        let expected = cost_after(bkb_base, NOMINAL_BP - 700);
        let bag_cost = fallen.players[0].kit().unwrap().items[0]
            .unwrap()
            .mana_cost();
        let stash_cost = fallen.players[0].stash().unwrap()[0].unwrap().mana_cost();
        let courier_cost = fallen.players[0].courier_bag().unwrap()[0]
            .unwrap()
            .mana_cost();
        assert_eq!(bag_cost, expected, "dead bag BKB gets Harmonizer cut");
        assert_eq!(
            stash_cost, expected,
            "dead stash BKB must receive the same Harmonizer cut as bag"
        );
        assert_eq!(
            courier_cost, expected,
            "dead courier bag BKB must receive the same Harmonizer cut as bag"
        );
    }

    #[test]
    fn harmonizer_ignores_scepter_zero_cooldown_chilling_touch() {
        let cold_feet_cost = ability_mana_cost(AbilityId::COLD_FEET, 4);
        let spells = vec![
            spell(AbilityId::COLD_FEET, 4, cold_feet_cost),
            spell(AbilityId::CHILLING_TOUCH, 4, 30),
        ];
        let harmonizer = NeutralEquipmentView {
            artifact: Some(dotaoss_core::item_by_key("item_harmonizer").expect("harmonizer")),
            enchantment: None,
            own: Some(dotaoss_proto::OwnNeutralView::default()),
        };

        let mut without_scepter = view_of(HeroId::ANCIENT_APPARITION, spells.clone());
        without_scepter.units[0].neutral = Some(harmonizer);
        let two_ready = settled(&mut without_scepter)[0];
        assert_eq!(two_ready, cost_after(cold_feet_cost, NOMINAL_BP - 1_400));

        let mut with_scepter = view_of(HeroId::ANCIENT_APPARITION, spells);
        with_scepter.units[0].neutral = Some(harmonizer);
        with_scepter.players[0].set_upgrades(Some(HeroUpgrades {
            scepter_blessing: true,
            ..HeroUpgrades::default()
        }));
        let one_ready = settled(&mut with_scepter)[0];
        assert_eq!(
            one_ready,
            cost_after(cold_feet_cost, NOMINAL_BP - 700),
            "Scepter Chilling Touch has 0 cooldown and must not count as a ready Harmonizer spell"
        );
    }

    #[test]
    fn harmonizer_ignores_talent_zero_cooldown_jinada() {
        let shuriken_cost = ability_mana_cost(AbilityId::SHURIKEN_TOSS, 4);
        let spells = vec![
            spell(AbilityId::SHURIKEN_TOSS, 4, shuriken_cost),
            spell(AbilityId::JINADA, 4, 0),
        ];
        let harmonizer = NeutralEquipmentView {
            artifact: Some(dotaoss_core::item_by_key("item_harmonizer").expect("harmonizer")),
            enchantment: None,
            own: Some(dotaoss_proto::OwnNeutralView::default()),
        };

        let mut without_talent = view_of(HeroId::BOUNTY_HUNTER, spells.clone());
        without_talent.units[0].neutral = Some(harmonizer);
        let two_ready = settled(&mut without_talent)[0];
        assert_eq!(two_ready, cost_after(shuriken_cost, NOMINAL_BP - 1_400));

        let jinada_talent = dotaoss_core::hero_talent_keys(HeroId::BOUNTY_HUNTER)
            .and_then(|keys| {
                keys.iter()
                    .position(|&key| key == "special_bonus_unique_bounty_hunter_jinada_no_cooldown")
            })
            .and_then(|slot| dotaoss_proto::TalentSlot::new(u8::try_from(slot).ok()?))
            .expect("Jinada no-cooldown talent has a slot");
        let mut with_talent = view_of(HeroId::BOUNTY_HUNTER, spells);
        with_talent.units[0].neutral = Some(harmonizer);
        with_talent.talents.push(TalentView {
            slot: seat(),
            learned: Talents::default()
                .with(jinada_talent)
                .expect("a slot in range"),
            attribute_bonus: 0,
            may_learn: None,
            may_learn_attribute_bonus: None,
        });
        let one_ready = settled(&mut with_talent)[0];
        assert_eq!(
            one_ready,
            cost_after(shuriken_cost, NOMINAL_BP - 700),
            "No-cooldown Jinada talent zeroes Jinada's cooldown and must exclude it from Harmonizer ready count"
        );
    }
}
