//! Internal `DamageLedger` ring-buffer, windowing, and sorting unit tests.
//! All behavioral death-recap E2E & view-contract tests live in `dotaoss_scenarios::contracts_economy`.

use dotaoss_proto::{
    AbilityId, DamageKind, HeroId, Inflictor, ItemId, RECAP_WINDOW_TICKS, RecapAttacker,
    RecapEntry, RecapKiller, RecapRow, SlotId, UnitKind,
};

use crate::game::{DamageLedger, LedgerBlow};

fn hero(id: HeroId) -> RecapAttacker {
    RecapAttacker::Hero(id)
}

fn melee_creep() -> RecapAttacker {
    RecapAttacker::Unit {
        kind: UnitKind::CreepMelee,
        neutral: None,
        tier: None,
    }
}

fn by_the(attacker: RecapAttacker) -> RecapKiller {
    RecapKiller {
        attacker,
        player: Some(SlotId::of::<1>()),
        level: 5,
    }
}

fn blow(
    tick: u32,
    attacker: RecapAttacker,
    inflictor: Option<Inflictor>,
    kind: DamageKind,
    amount: i32,
) -> LedgerBlow {
    LedgerBlow {
        tick,
        attacker,
        inflictor,
        kind,
        amount,
    }
}

fn ledger_of(blows: impl IntoIterator<Item = LedgerBlow>) -> DamageLedger {
    let mut ledger = DamageLedger::default();
    for one in blows {
        ledger.record(one);
    }
    ledger
}

fn ability(id: AbilityId) -> Option<Inflictor> {
    Some(Inflictor::Ability(id))
}

fn item(id: ItemId) -> Option<Inflictor> {
    Some(Inflictor::Item(id))
}

fn entry(source: Option<Inflictor>, damage: i32) -> RecapEntry {
    RecapEntry {
        source: source.expect("an entry names its ability or item"),
        damage,
    }
}

fn row(attacker: RecapAttacker, attack: i32, entries: Vec<RecapEntry>) -> RecapRow {
    let total = attack + entries.iter().map(|entry| entry.damage).sum::<i32>();
    RecapRow {
        attacker,
        attack,
        entries,
        total,
    }
}

const SPEC_HEROES: [HeroId; 6] = [
    HeroId::AXE,
    HeroId::LINA,
    HeroId::LION,
    HeroId::PUDGE,
    HeroId::JUGGERNAUT,
    HeroId::ZEUS,
];

// The window.

#[test]
fn a_blow_ten_seconds_old_at_the_fall_counts_and_one_tick_older_does_not() {
    let fell_at = 1_000;
    let ledger = ledger_of([
        blow(
            fell_at - RECAP_WINDOW_TICKS - 1,
            hero(HeroId::AXE),
            None,
            DamageKind::Physical,
            11,
        ),
        blow(
            fell_at - RECAP_WINDOW_TICKS,
            hero(HeroId::AXE),
            None,
            DamageKind::Physical,
            22,
        ),
    ]);
    let recap = ledger.recap(fell_at, by_the(hero(HeroId::AXE)));
    assert_eq!(recap.rows, vec![row(hero(HeroId::AXE), 22, vec![])]);
    assert_eq!(recap.total, 22);
}

#[test]
fn a_blow_on_the_tick_of_the_fall_counts() {
    let ledger = ledger_of([blow(40, hero(HeroId::AXE), None, DamageKind::Pure, 7)]);
    let recap = ledger.recap(40, by_the(hero(HeroId::AXE)));
    assert_eq!((recap.pure, recap.total), (7, 7));
}

#[test]
fn blows_that_are_too_old_for_any_later_fall_are_forgotten() {
    let mut ledger = ledger_of([blow(0, hero(HeroId::AXE), None, DamageKind::Pure, 5)]);
    ledger.record(blow(
        RECAP_WINDOW_TICKS + 1,
        hero(HeroId::AXE),
        None,
        DamageKind::Pure,
        6,
    ));
    let recap = ledger.recap(RECAP_WINDOW_TICKS + 1, by_the(hero(HeroId::AXE)));
    assert_eq!(recap.total, 6);
    assert_eq!(ledger.len(), 1, "the old blow was dropped on the next one");
}

#[test]
fn the_ledger_keeps_a_bounded_number_of_blows_dropping_the_oldest() {
    let mut ledger = DamageLedger::default();
    for tick in 0..=crate::game::MAX_LEDGER_BLOWS as u32 {
        ledger.record(blow(
            0,
            hero(HeroId::AXE),
            None,
            DamageKind::Pure,
            1 + tick as i32,
        ));
    }
    assert_eq!(ledger.len(), crate::game::MAX_LEDGER_BLOWS);
    let recap = ledger.recap(0, by_the(hero(HeroId::AXE)));
    let first_kept = 2;
    let kept_sum: i64 = (first_kept..=crate::game::MAX_LEDGER_BLOWS as i64 + 1).sum();
    assert_eq!(i64::from(recap.total), kept_sum);
}

// The sums.

#[test]
fn damage_is_summed_by_kind_and_in_all() {
    let ledger = ledger_of([
        blow(1, hero(HeroId::AXE), None, DamageKind::Physical, 100),
        blow(
            2,
            hero(HeroId::LINA),
            ability(AbilityId::DRAGON_SLAVE),
            DamageKind::Magical,
            80,
        ),
        blow(
            3,
            hero(HeroId::LINA),
            ability(AbilityId::LAGUNA_BLADE),
            DamageKind::Pure,
            30,
        ),
        blow(4, hero(HeroId::AXE), None, DamageKind::Physical, 20),
    ]);
    let recap = ledger.recap(10, by_the(hero(HeroId::LINA)));
    assert_eq!(
        (recap.physical, recap.magical, recap.pure, recap.total),
        (120, 80, 30, 230)
    );
}

#[test]
fn a_row_keeps_what_no_ability_dealt_as_attack_and_the_rest_by_ability_and_item() {
    let ledger = ledger_of([
        blow(1, hero(HeroId::LINA), None, DamageKind::Physical, 50),
        blow(
            2,
            hero(HeroId::LINA),
            ability(AbilityId::DRAGON_SLAVE),
            DamageKind::Magical,
            90,
        ),
        blow(
            3,
            hero(HeroId::LINA),
            item(ItemId::DAGON),
            DamageKind::Magical,
            400,
        ),
        blow(
            4,
            hero(HeroId::LINA),
            ability(AbilityId::DRAGON_SLAVE),
            DamageKind::Magical,
            60,
        ),
        blow(5, hero(HeroId::LINA), None, DamageKind::Physical, 25),
    ]);
    let recap = ledger.recap(10, by_the(hero(HeroId::LINA)));
    assert_eq!(
        recap.rows,
        vec![row(
            hero(HeroId::LINA),
            75,
            vec![
                entry(item(ItemId::DAGON), 400),
                entry(ability(AbilityId::DRAGON_SLAVE), 150),
            ],
        )]
    );
}

#[test]
fn entries_of_equal_damage_keep_the_order_of_their_first_blow() {
    let ledger = ledger_of([
        blow(
            1,
            hero(HeroId::LINA),
            ability(AbilityId::LAGUNA_BLADE),
            DamageKind::Pure,
            100,
        ),
        blow(
            2,
            hero(HeroId::LINA),
            ability(AbilityId::DRAGON_SLAVE),
            DamageKind::Magical,
            100,
        ),
    ]);
    let recap = ledger.recap(10, by_the(hero(HeroId::LINA)));
    assert_eq!(
        recap.rows[0].entries,
        vec![
            entry(ability(AbilityId::LAGUNA_BLADE), 100),
            entry(ability(AbilityId::DRAGON_SLAVE), 100),
        ]
    );
}

#[test]
fn a_row_lists_five_entries_and_its_total_still_counts_the_dropped_one() {
    let abilities = [
        AbilityId::DRAGON_SLAVE,
        AbilityId::LIGHT_STRIKE_ARRAY,
        AbilityId::LAGUNA_BLADE,
        AbilityId::FLAME_CLOAK,
        AbilityId::FIERY_SOUL,
        AbilityId::FINGER_OF_DEATH,
    ];
    let ledger = ledger_of(
        abilities
            .iter()
            .zip([60, 50, 40, 30, 20, 10])
            .enumerate()
            .map(|(at, (id, damage))| {
                blow(
                    at as u32,
                    hero(HeroId::LINA),
                    ability(*id),
                    DamageKind::Magical,
                    damage,
                )
            }),
    );
    let recap = ledger.recap(10, by_the(hero(HeroId::LINA)));
    let listed: Vec<_> = recap.rows[0]
        .entries
        .iter()
        .map(|entry| entry.damage)
        .collect();
    assert_eq!(
        listed,
        vec![60, 50, 40, 30, 20],
        "the weakest of six is dropped"
    );
    assert_eq!(recap.rows[0].total, 210, "yet the row adds it up");
    assert_eq!(recap.total, 210);
}

// The rows.

#[test]
fn rows_come_most_damaging_first_and_ties_keep_the_order_of_the_first_blow() {
    let ledger = ledger_of([
        blow(1, hero(HeroId::LINA), None, DamageKind::Physical, 100),
        blow(2, hero(HeroId::AXE), None, DamageKind::Physical, 300),
        blow(3, melee_creep(), None, DamageKind::Physical, 100),
        blow(4, hero(HeroId::LION), None, DamageKind::Physical, 50),
    ]);
    let recap = ledger.recap(10, by_the(hero(HeroId::AXE)));
    let order: Vec<_> = recap.rows.iter().map(|row| row.attacker).collect();
    assert_eq!(
        order,
        vec![
            hero(HeroId::AXE),
            hero(HeroId::LINA),
            melee_creep(),
            hero(HeroId::LION)
        ]
    );
}

#[test]
fn the_blows_of_one_kind_of_creep_are_one_row_whichever_creep_dealt_them() {
    let ledger = ledger_of([
        blow(1, melee_creep(), None, DamageKind::Physical, 19),
        blow(2, melee_creep(), None, DamageKind::Physical, 21),
        blow(
            3,
            RecapAttacker::Unit {
                kind: UnitKind::Tower,
                neutral: None,
                tier: None,
            },
            None,
            DamageKind::Physical,
            110,
        ),
    ]);
    let recap = ledger.recap(10, by_the(melee_creep()));
    assert_eq!(recap.rows.len(), 2);
    assert_eq!(recap.rows[1], row(melee_creep(), 40, vec![]));
}

#[test]
fn more_than_five_kinds_of_unit_list_the_heroes_alone() {
    let mut blows = vec![blow(1, hero(HeroId::AXE), None, DamageKind::Physical, 10)];
    for (tick, kind) in [
        UnitKind::CreepMelee,
        UnitKind::CreepRanged,
        UnitKind::Tower,
        UnitKind::Barracks,
        UnitKind::Roshan,
        UnitKind::Ancient,
    ]
    .into_iter()
    .enumerate()
    {
        blows.push(blow(
            2 + tick as u32,
            RecapAttacker::Unit {
                kind,
                neutral: None,
                tier: None,
            },
            None,
            DamageKind::Physical,
            1_000,
        ));
    }
    let recap = ledger_of(blows).recap(10, by_the(hero(HeroId::AXE)));
    assert_eq!(recap.rows, vec![row(hero(HeroId::AXE), 10, vec![])]);
    assert_eq!(
        recap.total, 6_010,
        "what the unlisted units dealt is in the total"
    );
}

#[test]
fn exactly_five_kinds_of_unit_are_all_listed() {
    let kinds = [
        UnitKind::CreepMelee,
        UnitKind::CreepRanged,
        UnitKind::Tower,
        UnitKind::Barracks,
        UnitKind::Roshan,
    ];
    let blows = kinds.into_iter().enumerate().map(|(tick, kind)| {
        blow(
            tick as u32,
            RecapAttacker::Unit {
                kind,
                neutral: None,
                tier: None,
            },
            None,
            DamageKind::Physical,
            10 + tick as i32,
        )
    });
    let recap = ledger_of(blows).recap(10, by_the(melee_creep()));
    assert_eq!(recap.rows.len(), 5);
}

#[test]
fn six_heroes_list_the_five_most_damaging() {
    let blows = SPEC_HEROES
        .iter()
        .zip([10, 60, 20, 50, 30, 40])
        .enumerate()
        .map(|(at, (id, damage))| blow(at as u32, hero(*id), None, DamageKind::Physical, damage));
    let recap = ledger_of(blows).recap(10, by_the(hero(HeroId::LINA)));
    let totals: Vec<_> = recap.rows.iter().map(|row| row.total).collect();
    assert_eq!(
        totals,
        vec![60, 50, 40, 30, 20],
        "the weakest hero is dropped"
    );
    assert_eq!(recap.total, 210);
}

#[test]
fn the_killers_row_is_sorted_like_any_other() {
    let ledger = ledger_of([
        blow(1, hero(HeroId::AXE), None, DamageKind::Physical, 500),
        blow(2, hero(HeroId::LINA), None, DamageKind::Physical, 5),
    ]);
    let recap = ledger.recap(10, by_the(hero(HeroId::LINA)));
    assert_eq!(recap.rows[0].attacker, hero(HeroId::AXE));
    assert_eq!(recap.killer.attacker, hero(HeroId::LINA));
}

#[test]
fn map_rule_inflictor_counts_as_non_ability_damage_rather_than_an_entry() {
    let mut ledger = DamageLedger::default();
    let source = hero(HeroId::AXE);
    ledger.record(LedgerBlow {
        tick: 10,
        attacker: source,
        inflictor: Some(Inflictor::MapRule(
            dotaoss_proto::MapRuleSource::FountainAura,
        )),
        kind: DamageKind::Pure,
        amount: 75,
    });
    let recap = ledger.recap(10, by_the(source));
    assert_eq!(recap.rows, vec![row(source, 75, vec![])]);
    assert_eq!((recap.pure, recap.total), (75, 75));
}
