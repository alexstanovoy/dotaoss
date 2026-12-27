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
    AbilityId, AbilityView, EffectId, HeroId, HeroUpgrades, ItemId, ItemView, PlayerView, SlotId,
    Talents, UnitView, WorldView,
};
use rustc_hash::FxHashMap;
use std::sync::LazyLock;

/// Abilities whose cost stands under another name than the usual, and where.
const COSTS_ELSEWHERE: [(AbilityId, AbilityId, &str); 6] = [
    (
        AbilityId::TIME_LAPSE_ALLY,
        AbilityId::TIME_LAPSE,
        "AbilityManaCost",
    ),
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

/// All that can make a passive castable.
const EVERY_UPGRADE: HeroUpgrades = HeroUpgrades {
    shard: true,
    scepter_blessing: true,
    moon_shard: true,
    scepter_option: 0,
    shard_option: 0,
};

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
                None => row(ability, "AbilityManaCost"),
            }
        })
        .collect()
});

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
}

impl Default for Payer {
    fn default() -> Self {
        Self {
            hero: None,
            talents: Talents::default(),
            upgrades: HeroUpgrades::default(),
            rate: NOMINAL_BP,
            dear: Vec::new(),
        }
    }
}

impl Payer {
    fn holds(&self, key: &str) -> bool {
        let chose = |option: u8, chosen: u8| option == 0 || option == chosen;
        if let Some(option) = upgrade_option(key, SCEPTER_BONUS) {
            return self.upgrades.scepter_blessing && chose(option, self.upgrades.scepter_option);
        }
        if let Some(option) = upgrade_option(key, SHARD_BONUS) {
            return self.upgrades.shard && chose(option, self.upgrades.shard_option);
        }
        self.hero
            .is_some_and(|hero| has_talent_key_of(hero, self.talents, key))
    }

    /// The number an ability has under `key` at a rank, in thousandths. Zero when it has none.
    fn thousandths(&self, ability: AbilityId, key: &str, rank: u8) -> i64 {
        let row = ability_def(ability).and_then(|def| ability_data(def.key)?.find(key));
        row.map_or(0, |value| {
            let rank = usize::from(rank.saturating_sub(1));
            i64::from(value.talented(rank, |key| self.holds(key)).0)
        })
    }

    /// What a stolen spell costs Rubick less, in thousandths of a percent.
    fn stolen_discount(&self) -> i64 {
        self.thousandths(AbilityId::SPELL_STEAL, "stolen_mana_reduction", 1)
    }

    fn stands(&mut self, unit: &UnitView) {
        self.rate = rate_of(unit);
        if self.hero != Some(HeroId::RUBICK) {
            return;
        }
        let learned = self.stolen_discount() > 0;
        let held = unit.abilities.iter().chain(unit.hidden_abilities());
        let stolen = held.map(|held| held.id).filter(|&held| is_stolen(held));
        self.dear = stolen
            .filter(|spell| !learned || self.dear.contains(spell))
            .collect();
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

    pub(super) fn settle(&mut self, view: &mut WorldView) {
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
                settle_unit(unit, &nobody);
                continue;
            }
            let seat = seat_of(&view.players, unit);
            let payer = seat.and_then(|seat| self.payers.get_mut(&seat.slot));
            if let Some(payer) = payer {
                if seat.is_some_and(|seat| seat.unit == Some(unit.id)) {
                    payer.stands(unit);
                }
                settle_unit(unit, payer);
            } else {
                settle_unit(unit, &nobody);
            }
        }
        for player in &mut view.players {
            let payer = self.payers.get(&player.slot).unwrap_or(&nobody);
            if let Some(stash) = player.stash_mut() {
                for item in stash.iter_mut().flatten() {
                    settle_item(item, payer.rate);
                }
            }
            if let Some(bag) = player.courier_bag_mut() {
                for item in bag.iter_mut().flatten() {
                    settle_item(item, payer.rate);
                }
            }
            if let Some(kit) = player.kit_mut() {
                let mana = (0, kit.max_mana);
                for ability in &mut kit.abilities {
                    settle_ability(ability, payer, payer.rate, 0, mana);
                }
                let items = kit.items.iter_mut().flatten();
                items
                    .chain(&mut kit.town_portal)
                    .for_each(|item| settle_item(item, payer.rate));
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

fn settle_unit(unit: &mut UnitView, payer: &Payer) {
    if !may_pay(unit) {
        return;
    }
    let rate = rate_of(unit);
    let songs = effect_stacks(unit, EffectId::LARGO_GROOVIN);
    let mana = (unit.mana, unit.max_mana);
    for ability in &mut unit.abilities {
        settle_ability(ability, payer, rate, songs, mana);
    }
    if let Some(hidden) = unit.hidden_abilities_mut() {
        for ability in hidden {
            settle_ability(ability, payer, rate, songs, mana);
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
fn rate_of(unit: &UnitView) -> i32 {
    let mut rate = unit.cast_rates().map_or(NOMINAL_BP, |(_, mana)| mana);
    rate = cut_rate(rate, harmonizer_cut(unit));
    if unit
        .effects
        .iter()
        .any(|worn| worn.id == EffectId::LARGO_CROAK_OF_GENIUS_BUFF)
    {
        rate = cut_rate(rate, CROAK_CUT_BP);
    }
    rate
}

/// What a Harmonizer takes off a cost, in basis points: a share for each spell that is ready.
fn harmonizer_cut(unit: &UnitView) -> i32 {
    let worn = unit
        .neutral
        .and_then(|neutral| neutral.artifact)
        .and_then(item_def)
        .filter(|item| item.key == "item_harmonizer")
        .filter(|item| !unit.is_illusion || item.works_on_illusions);
    let Some(harmonizer) = worn else {
        return 0;
    };
    let ready = unit.abilities.iter().filter(|ability| {
        let level = ability.level.unwrap_or(0);
        let active = ability_def(ability.id).is_some_and(|def| !def.passive);
        let cools =
            ability_cooldown(ability.id, level) > 0 || ability_charge_spec(ability.id).is_some();
        let cooling =
            ability.cooldown_left().count() > 0 || ability.charge_restore_left().count() > 0;
        level > 0 && active && cools && !cooling
    });
    let ready = i32::try_from(ready.count()).unwrap_or(0);
    (harmonizer.value_int("manacost_reduction") * 100 * ready).min(NOMINAL_BP)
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

fn settle_ability(
    ability: &mut AbilityView,
    payer: &Payer,
    rate: i32,
    songs: i32,
    mana: (i32, i32),
) {
    let (Some(told), Some(level)) = (ability.mana_cost(), ability.level) else {
        return;
    };
    // Dota prices nothing before it is learned, where the live server tells what its first level
    // costs. One that is off, or paid for in health, costs nothing whatever its table says.
    let unpriced = level == 0 && !ability_passive(ability.id, EVERY_UPGRADE);
    if told <= 0 && !unpriced {
        return;
    }
    if let Some(cost) = own_cost(ability.id, level, payer, songs, mana) {
        ability.set_mana_cost(Some(cost_after(cost, rate)));
    }
}

/// What an ability costs before any rate, when its table tells.
fn own_cost(
    ability: AbilityId,
    level: u8,
    payer: &Payer,
    songs: i32,
    mana: (i32, i32),
) -> Option<i32> {
    let share_of = |amount: i32, key: &str| {
        let share = i64::from(amount) * payer.thousandths(ability, key, level);
        i32::try_from(share / 100_000).unwrap_or(i32::MAX)
    };
    if ability == AbilityId::BALL_LIGHTNING {
        let base = payer.thousandths(ability, "ball_lightning_initial_mana_base", level);
        let share = share_of(mana.1, "ball_lightning_initial_mana_percentage");
        return Some(i32::try_from(base / 1000).ok()? + share);
    }
    if ability == AbilityId::UNREFINED_FIREBLAST {
        return Some(share_of(mana.0, "scepter_mana"));
    }
    let def = ability_def(ability)?;
    let level = level.min(def.max_level);
    let row = COST_ROWS.get(usize::from(ability.0)).copied().flatten();
    let rank = usize::from(level.saturating_sub(1));
    let cost = row.map_or_else(
        || ability_mana_cost(ability, level),
        |row| row.talented(rank, |key| payer.holds(key)).trunc(),
    );
    if cost <= 0 {
        return None;
    }
    let mut spared = 0;
    let steals = payer.hero == Some(HeroId::RUBICK);
    if steals && is_stolen(ability) && !payer.dear.contains(&ability) {
        let whole = i64::from(ability_mana_cost(ability, level));
        spared += whole * payer.stolen_discount() / 100_000;
    }
    if songs > 0 {
        let each = payer.thousandths(ability, "song_cost_reduction_per_stack", level);
        spared += each * i64::from(songs) / 1000;
    }
    Some((cost - i32::try_from(spared).unwrap_or(cost)).max(0))
}

/// Whether Rubick got a spell from somebody else.
fn is_stolen(ability: AbilityId) -> bool {
    dotaoss_core::hero_def(HeroId::RUBICK)
        .is_some_and(|rubick| !rubick.abilities.contains(&ability))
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
}
