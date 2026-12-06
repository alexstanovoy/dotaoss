//! What Dota's kill cam tells of a seat's fall: whom the damage of the last ten seconds came
//! from, and how it adds up. The rules are those the 7.42a client's panel was probed to follow.

use bota_core::{MELEE_CREEP, rules};
use bota_proto::{
    AbilityId, CreepTier, DamageKind, DeathRecap, EventKind, Fixed, HeroId, Inflictor, ItemId,
    RECAP_WINDOW_TICKS, RecapAttacker, RecapEntry, RecapKiller, RecapRow, SlotId, Team, UnitKind,
    Vec2,
};

use crate::game::{
    DamageLedger, Entity, IllusionLifetime, IllusionSpec, LedgerBlow, Seat, UnitOrder, World,
    wire_id,
};

const HOME: Vec2 = Vec2::from_ints(5000, 5000);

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

/// The first row's creep as a lane told it: a plain creep, the tier it was spawned at.
fn lane_creep() -> RecapAttacker {
    RecapAttacker::Unit {
        kind: UnitKind::CreepMelee,
        neutral: None,
        tier: Some(CreepTier::Normal),
    }
}

fn by_the(attacker: RecapAttacker) -> RecapKiller {
    RecapKiller {
        attacker,
        player: Some(SlotId(1)),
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

// The fall in a world.

struct Fight {
    world: World,
    victim: Entity,
    axe: Entity,
    lina: Entity,
    creep: Entity,
}

fn seated(world: &mut World, slot: u8, team: Team, id: HeroId, at: Vec2) -> Entity {
    let unit = world.spawn_hero(team, at, SlotId(slot), id);
    let mut seat = Seat::new(SlotId(slot), team, id, 0, rules::STASH_SLOTS);
    seat.unit = Some(unit);
    world.seats.push(seat);
    unit
}

fn fight() -> Fight {
    let mut world = World::new();
    world.creeps_halted = true;
    let victim = seated(&mut world, 0, Team::Radiant, HeroId::SHADOW_FIEND, HOME);
    let axe = seated(
        &mut world,
        1,
        Team::Dire,
        HeroId::AXE,
        HOME + Vec2::from_ints(900, 0),
    );
    let lina = seated(
        &mut world,
        2,
        Team::Dire,
        HeroId::LINA,
        HOME + Vec2::from_ints(0, 900),
    );
    let creep = world.spawn_unit(&MELEE_CREEP, Team::Dire, HOME + Vec2::from_ints(-900, 0));
    world.settle();
    for unit in [victim, axe, lina, creep] {
        world.set_order(unit, UnitOrder::Stand);
    }
    Fight {
        world,
        victim,
        axe,
        lina,
        creep,
    }
}

/// The health the events of one tick tell `victim` lost.
fn taken_by(victim: Entity, events: &[crate::game::Event]) -> i32 {
    events
        .iter()
        .map(|event| match event.kind() {
            EventKind::Damaged { target, amount, .. } if target == wire_id(victim) => amount,
            _ => 0,
        })
        .sum()
}

impl Fight {
    /// Lands one blow for a tick and tells the health it took, as the events tell it.
    fn hit(&mut self, from: Entity, amount: i32, kind: DamageKind, by: Option<Inflictor>) -> i32 {
        self.world
            .push_hit(Some(from), self.victim, amount, kind, by);
        let events = self.world.step();
        taken_by(self.victim, &events)
    }

    /// The blow that takes what health is left, and the health it took.
    fn finish(&mut self, from: Entity) -> i32 {
        let taken = self.hit(from, 100_000, DamageKind::Pure, None);
        assert!(self.world.seats[0].dead(), "the hero fell");
        taken
    }

    fn recap_of(&self, team: Team) -> Option<DeathRecap> {
        self.world
            .view(team)
            .player(SlotId(0))?
            .kit
            .as_ref()?
            .recap
            .clone()
    }

    /// Stands the fallen hero up as its respawn does, and steps once to let it.
    fn respawn(&mut self) {
        self.world.seats[0].respawn_left = 1;
        self.world.step();
        assert!(!self.world.seats[0].dead(), "the hero stood up");
    }
}

#[test]
fn a_fallen_hero_is_told_each_source_of_the_last_ten_seconds_with_exact_damage() {
    let mut fight = fight();
    let (axe, lina, creep) = (fight.axe, fight.lina, fight.creep);
    assert_eq!(fight.hit(axe, 100, DamageKind::Pure, None), 100);
    assert_eq!(
        fight.hit(
            lina,
            150,
            DamageKind::Pure,
            ability(AbilityId::LAGUNA_BLADE)
        ),
        150
    );
    assert_eq!(fight.hit(creep, 40, DamageKind::Pure, None), 40);
    assert_eq!(
        fight.hit(lina, 60, DamageKind::Pure, item(ItemId::DAGON)),
        60
    );
    assert_eq!(
        fight.hit(lina, 25, DamageKind::Pure, ability(AbilityId::LAGUNA_BLADE)),
        25
    );
    let killing = fight.finish(axe);

    let recap = fight
        .recap_of(Team::Radiant)
        .expect("its side is told of its fall");
    assert_eq!(recap.fell_at, fight.world.tick);
    assert_eq!(
        recap.killer,
        RecapKiller {
            attacker: hero(HeroId::AXE),
            player: Some(SlotId(1)),
            level: 1,
        }
    );
    assert_eq!(
        recap.rows,
        vec![
            row(hero(HeroId::AXE), 100 + killing, vec![]),
            row(
                hero(HeroId::LINA),
                0,
                vec![
                    entry(ability(AbilityId::LAGUNA_BLADE), 175),
                    entry(item(ItemId::DAGON), 60),
                ],
            ),
            row(lane_creep(), 40, vec![]),
        ]
    );
    assert_eq!(recap.pure, 375 + killing);
    assert_eq!((recap.physical, recap.magical), (0, 0));
    assert_eq!(recap.total, 375 + killing);
}

#[test]
fn a_fallen_hero_is_told_its_maximum_health_and_mana_to_its_own_side_only() {
    let mut fight = fight();
    let axe = fight.axe;
    let stats = fight.world.stats.get(fight.victim).expect("it stands");
    let (max_hp, max_mana) = (stats.max_hp.to_int(), stats.max_mana.to_int());
    assert_eq!((max_hp, max_mana), (580, 267), "a level one Shadow Fiend");
    let alive = fight.world.view(Team::Radiant);
    assert!(
        alive
            .player(SlotId(0))
            .is_some_and(|player| player.kit.is_none()),
        "a standing hero has its numbers on its unit and no kit"
    );
    fight.finish(axe);

    let view = fight.world.view(Team::Radiant);
    let kit = view.player(SlotId(0)).and_then(|p| p.kit.as_ref());
    assert_eq!(
        kit.map(|kit| (kit.max_hp, kit.max_mana)),
        Some((max_hp, max_mana)),
        "the dead hero keeps its maxima"
    );
    let full = fight.world.view_full();
    let kit = full.player(SlotId(0)).and_then(|p| p.kit.as_ref());
    assert!(
        kit.is_some_and(|kit| kit.recap.is_some()),
        "the full view carries the recap"
    );
    let foe = fight.world.view(Team::Dire);
    assert_eq!(
        foe.player(SlotId(0)).map(|player| player.kit.is_none()),
        Some(true),
        "the enemy side is told no kit of the fallen hero, so no recap and no maxima"
    );
}

#[test]
fn a_recap_is_gone_when_the_hero_stands_up_again() {
    let mut fight = fight();
    let axe = fight.axe;
    fight.finish(axe);
    assert!(fight.recap_of(Team::Radiant).is_some());
    fight.respawn();
    assert_eq!(fight.recap_of(Team::Radiant), None);
}

#[test]
fn blows_of_the_last_life_still_count_when_the_hero_falls_again_within_the_window() {
    let mut fight = fight();
    let (axe, lina, creep) = (fight.axe, fight.lina, fight.creep);
    fight.hit(axe, 100, DamageKind::Pure, None);
    let first_killing = fight.finish(axe);
    fight.respawn();
    assert_eq!(fight.hit(lina, 400, DamageKind::Pure, None), 400);
    let second_killing = fight.finish(creep);

    let recap = fight
        .recap_of(Team::Radiant)
        .expect("told of the second fall");
    assert_eq!(
        recap.rows,
        vec![
            row(hero(HeroId::AXE), 100 + first_killing, vec![]),
            row(hero(HeroId::LINA), 400, vec![]),
            row(lane_creep(), second_killing, vec![]),
        ]
    );
    assert_eq!(recap.total, 100 + first_killing + 400 + second_killing);
}

#[test]
fn damage_from_nobody_is_not_in_the_recap() {
    let mut fight = fight();
    let axe = fight.axe;
    fight
        .world
        .push_hit(None, fight.victim, 90, DamageKind::Pure, None);
    fight.world.step();
    let killing = fight.finish(axe);
    let recap = fight.recap_of(Team::Radiant).expect("told of its fall");
    assert_eq!(recap.rows, vec![row(hero(HeroId::AXE), killing, vec![])]);
    assert_eq!(recap.total, killing);
}

#[test]
fn an_illusion_of_a_hero_deals_the_row_of_the_hero() {
    let mut fight = fight();
    let (axe, victim) = (fight.axe, fight.victim);
    let at = *fight.world.transform.get(axe).expect("it stands");
    let illusion = fight
        .world
        .spawn_illusion(IllusionSpec {
            owner: axe,
            template_unit: axe,
            pos: at.pos,
            facing: at.facing,
            dealt_bp: 3300,
            taken_bp: 30000,
            item_potency: bota_core::ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .expect("an illusion of Axe");
    assert_eq!(fight.hit(axe, 100, DamageKind::Pure, None), 100);
    assert_eq!(fight.hit(illusion, 30, DamageKind::Pure, None), 30);
    let killing = fight.finish(illusion);

    let recap = fight.recap_of(Team::Radiant).expect("told of its fall");
    assert_eq!(
        recap.rows,
        vec![row(hero(HeroId::AXE), 130 + killing, vec![])]
    );
    assert_eq!(recap.killer.attacker, hero(HeroId::AXE));
    assert!(fight.world.seats[0].unit == Some(victim));
}

#[test]
fn a_creep_that_kills_a_hero_is_the_killer_with_no_player() {
    let mut fight = fight();
    let creep = fight.creep;
    let killing = fight.finish(creep);
    let recap = fight.recap_of(Team::Radiant).expect("told of its fall");
    assert_eq!(
        recap.killer,
        RecapKiller {
            attacker: lane_creep(),
            player: None,
            level: 3,
        }
    );
    assert_eq!(recap.rows, vec![row(lane_creep(), killing, vec![])]);
}

#[test]
fn damage_is_told_by_the_kind_that_took_the_health() {
    let mut fight = fight();
    let (axe, lina) = (fight.axe, fight.lina);
    let physical = fight.hit(axe, 200, DamageKind::Physical, None);
    let magical = fight.hit(
        lina,
        200,
        DamageKind::Magical,
        ability(AbilityId::DRAGON_SLAVE),
    );
    assert_eq!(
        (physical, magical),
        (160, 146),
        "what the armor and the resistance of a level one Shadow Fiend leave of 200"
    );
    let pure = fight.finish(axe);
    let recap = fight.recap_of(Team::Radiant).expect("told of its fall");
    assert_eq!(
        (recap.physical, recap.magical, recap.pure),
        (physical, magical, pure)
    );
    assert_eq!(recap.total, physical + magical + pure);
}

#[test]
fn a_blow_still_counts_after_exactly_ten_seconds_and_not_after_one_tick_more() {
    for (idle_ticks, counted) in [(RECAP_WINDOW_TICKS - 1, true), (RECAP_WINDOW_TICKS, false)] {
        let mut fight = fight();
        let (axe, lina) = (fight.axe, fight.lina);
        assert_eq!(fight.hit(lina, 100, DamageKind::Pure, None), 100);
        for _ in 0..idle_ticks {
            fight.world.step();
        }
        let killing = fight.finish(axe);
        let recap = fight.recap_of(Team::Radiant).expect("told of its fall");
        let listed: Vec<_> = recap.rows.iter().map(|row| row.attacker).collect();
        let expected = if counted {
            vec![hero(HeroId::AXE), hero(HeroId::LINA)]
        } else {
            vec![hero(HeroId::AXE)]
        };
        let mut seen = listed.clone();
        seen.sort_by_key(|attacker| attacker != &hero(HeroId::AXE));
        assert_eq!(seen, expected, "after {idle_ticks} idle ticks");
        assert_eq!(recap.total, killing + if counted { 100 } else { 0 });
    }
}

#[test]
fn a_hero_a_creep_hits_to_death_is_told_the_attacks_as_they_landed() {
    let mut fight = fight();
    let (victim, creep) = (fight.victim, fight.creep);
    let beside = HOME + Vec2::from_ints(90, 0);
    fight.world.transform.get_mut(creep).expect("it stands").pos = beside;
    fight.world.health.get_mut(victim).expect("it lives").hp = Fixed::from_int(60);
    fight.world.set_order(
        creep,
        UnitOrder::Attack {
            target: victim,
            last_seen: HOME,
        },
    );
    let mut taken = 0;
    for _ in 0..300 {
        taken += taken_by(victim, &fight.world.step());
        if fight.world.seats[0].dead() {
            break;
        }
    }
    assert!(fight.world.seats[0].dead(), "the creep killed the hero");
    let recap = fight.recap_of(Team::Radiant).expect("told of its fall");
    assert_eq!(recap.rows, vec![row(lane_creep(), taken, vec![])]);
    assert_eq!((recap.physical, recap.total), (taken, taken));
    assert_eq!(recap.killer.attacker, lane_creep());
}

#[test]
fn map_rule_inflictor_counts_as_non_ability_damage_rather_than_an_entry() {
    let mut ledger = DamageLedger::default();
    let source = hero(HeroId::AXE);
    ledger.record(LedgerBlow {
        tick: 10,
        attacker: source,
        inflictor: Some(Inflictor::MapRule(bota_proto::MapRuleSource::FountainAura)),
        kind: DamageKind::Pure,
        amount: 75,
    });
    let recap = ledger.recap(10, by_the(source));
    assert_eq!(recap.rows, vec![row(source, 75, vec![])]);
    assert_eq!((recap.pure, recap.total), (75, 75));
}
