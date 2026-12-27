//! `dotaoss`-only Oracle tests covering engine/protocol features outside VScript export:
//! Prognosticate map-clock rune & Roshan lair prediction, Ability Draft, Demo `reset_hero`,
//! protocol `ground_zones` publication, and all 5 RNG-drawn Diviner's Deck (Scepter) Tarot cards.

use dotaoss_core::POWER_ROTATION;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ObjectiveKind, ObjectiveSet, RuneKind,
    UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, item};

use dotaoss_scenarios::helpers::{draft_arena, pt};

const DECK_CARDS: [Ef; 5] = [
    Ef::ORACLE_DECK_DEATH,
    Ef::ORACLE_DECK_THE_FOOL,
    Ef::ORACLE_DECK_THE_WORLD,
    Ef::ORACLE_DECK_THE_LOVERS,
    Ef::ORACLE_DECK_THE_TOWER,
];

fn current_deck_card(s: &TestServer, oracle: SeatHandle) -> Option<Ef> {
    let view = s.view(oracle);
    DECK_CARDS.into_iter().find(|&c| view.has_effect(c))
}

/// Builds a spectator-backed arena with Oracle Scepter having drawn `want` (deterministic seed).
/// Uses `.with_spectator()` so VScript export cleanly skips RNG-coupled card draws as unsupported
/// rather than exporting seed-dependent assertions against Dota's independent RNG.
fn oracle_with_card(want: Ef) -> (TestServer, SeatHandle, SeatHandle, SeatHandle) {
    for seed in 1u64..=128 {
        let (mut s, [oracle, ally, foe]) = TestServer::arena([
            Seat::rad(HeroId::ORACLE).level(12).scepter(),
            Seat::rad(HeroId::SVEN).east(250).no_auto_attack(),
            Seat::dire(HeroId::LINA).east(400).no_auto_attack(),
        ])
        .with_spectator()
        .seed(seed)
        .build();
        s.wait_until(1.s(), "Diviner's Deck draws card", |s| {
            current_deck_card(s, oracle).is_some()
        });
        if current_deck_card(&s, oracle) == Some(want) {
            return (s, oracle, ally, foe);
        }
    }
    panic!("failed to find deterministic seed drawing {want:?}");
}

fn mek_heal(s: &mut TestServer, caster: SeatHandle, target: SeatHandle) -> i32 {
    s.measure(caster, |s| {
        s.hero(caster).use_item("item_mekansm").until_cast();
    })
    .heals()
    .on(target)
    .by(item("item_mekansm"))
    .total()
}

#[test]
fn diviners_deck_scepter_rotates_tarot_cards_and_card_returns_on_buyback() {
    let (mut s, oracle, _, _) = oracle_with_card(Ef::ORACLE_DECK_DEATH);
    let first = Ef::ORACLE_DECK_DEATH;
    let left_start = s.view(oracle).effect_remaining(first).unwrap();
    assert_eq!(left_start, 90.s(), "Diviner's Deck 90s");

    s.hero(oracle).set_gold(10_000).suicide();
    assert!(!s.is_alive(oracle));
    s.advance(1.s());
    s.hero(oracle).buyback();
    s.wait_respawn(oracle);
    s.expect_effect(oracle, first);
    let left_after_bb = s.view(oracle).effect_remaining(first).unwrap();
    assert!(left_after_bb < left_start && left_after_bb > 85.s());

    s.wait_for_effect_end(oracle, first, 95.s());
    assert_ne!(current_deck_card(&s, oracle).expect("rotated"), first);
}

#[test]
fn diviners_deck_death_grants_40_pct_spell_amp() {
    // Death card: +40% spell amplification.
    // L4 Purifying Flames (360) on L1 Lina (28.5% MR): 360 * 1.40 * 0.715 = 360.36 -> 360..=361.
    let (mut s, oracle, _, foe) = oracle_with_card(Ef::ORACLE_DECK_DEATH);
    s.hero(oracle).learn(Ab::PURIFYING_FLAMES, 4);
    let dmg = s
        .measure(oracle, |s| {
            s.hero(oracle)
                .cast_on(Ab::PURIFYING_FLAMES, foe)
                .until_cast();
        })
        .damaged(foe)
        .by(Ab::PURIFYING_FLAMES)
        .total();
    assert!(
        (359..=362).contains(&dmg),
        "expected Death +40% spell amp Purifying Flames ~360, got {dmg}"
    );
}

#[test]
fn diviners_deck_the_fool_doubles_bounty_rune_gold() {
    let (mut s, oracle, _, _) = oracle_with_card(Ef::ORACLE_DECK_THE_FOOL);
    let rune_pos = dotaoss_core::DOTA_RUNE_SPOTS
        .iter()
        .map(|spot| spot.at)
        .min_by_key(|at| at.distance_squared(ARENA_WEST))
        .expect("the Dota map has rune spots");
    s.hero(oracle).at(rune_pos + pt(-80, 0));
    let gold0 = s.player(oracle).gold();
    s.spawn_rune(RuneKind::Bounty, rune_pos);
    let rune = *s
        .view_of(oracle)
        .runes
        .iter()
        .filter(|r| r.kind == RuneKind::Bounty)
        .min_by_key(|r| r.pos.distance_squared(rune_pos))
        .expect("spawned bounty rune");
    s.hero(oracle).at(rune.pos + pt(-40, 0)).take(rune.id);
    s.wait_until(3.s(), "Oracle picks up Bounty Rune", |s| {
        s.view_of(oracle).runes.iter().all(|r| r.id != rune.id)
    });
    assert!(s.player(oracle).gold() - gold0 >= rune.gold.unwrap_or(40) * 2 - 2);
}

#[test]
fn diviners_deck_the_world_grants_150_pct_int_and_magic_resist() {
    let (s_base, [o_base, _]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(12)
            .item("item_mystic_staff")
            .disarmed(),
        Seat::dire(HeroId::LINA).east(1500).disarmed(),
    ])
    .with_spectator()
    .passive()
    .build();
    let (mut s_world, o_world, _, _) = oracle_with_card(Ef::ORACLE_DECK_THE_WORLD);
    s_world.hero(o_world).item("item_mystic_staff");

    let base_int = s_base.view(o_base).attributes.intelligence.to_int();
    let world_int = s_world.view(o_world).attributes.intelligence.to_int();
    // +150% INT -> 2.5x base INT (L12 Oracle 65.6 + 25 Mystic Staff = 90.6 * 2.5 = 226.5).
    assert!(
        world_int >= (base_int * 5) / 2 - 2 && world_int <= (base_int * 5) / 2 + 2,
        "expected The World 2.5x INT (~{}), got {world_int}",
        (base_int * 5) / 2
    );
    assert!(s_world.view(o_world).magic_resist_bp() > s_base.view(o_base).magic_resist_bp());
}

#[test]
fn diviners_deck_the_lovers_amplifies_only_outgoing_healing() {
    // The Lovers: +40% outgoing heal amp (Mekansm 250 * 1.40 = 350 outgoing, 250 incoming).
    let (mut s, oracle, ally, _) = oracle_with_card(Ef::ORACLE_DECK_THE_LOVERS);
    s.hero(oracle).item("item_mekansm");
    s.hero(ally).set_vitals(Some(200), None);
    let out = mek_heal(&mut s, oracle, ally);
    assert!(
        (348..=352).contains(&out),
        "expected The Lovers outgoing Mekansm ~350, got {out}"
    );

    // Fresh arena so Oracle does not have Mekansm Restoration non-stack debuff from his own cast.
    let (mut s_in, o_in, sven_in, _) = oracle_with_card(Ef::ORACLE_DECK_THE_LOVERS);
    s_in.hero(o_in).set_vitals(Some(300), None);
    s_in.hero(sven_in).item("item_mekansm");
    assert_eq!(mek_heal(&mut s_in, sven_in, o_in), 250);
}

#[test]
fn diviners_deck_the_tower_grants_400_all_damage_barrier_and_restores_after_7s() {
    // The Tower: 400 all-damage barrier that restores 7.0s after taking damage.
    let (mut s, oracle, _, foe) = oracle_with_card(Ef::ORACLE_DECK_THE_TOWER);
    let hp0 = s.view(oracle).hp;
    // 350 pure damage fully absorbed by 400 barrier.
    s.hero(foe).damage_on(oracle, 350, DamageKind::Pure);
    assert_eq!(s.view(oracle).hp, hp0);
    // Another 200 pure breaks remaining 50 barrier and deals ~150 HP damage.
    s.hero(foe).damage_on(oracle, 200, DamageKind::Pure);
    let hp_after_break = s.view(oracle).hp;
    assert!(
        hp0 - hp_after_break >= 145 && hp0 - hp_after_break <= 155,
        "expected ~150 overflow through 50 remaining barrier, got {}",
        hp0 - hp_after_break
    );

    // Wait 7.2s without taking damage: 400 barrier restores and fully absorbs 350 pure damage!
    s.advance(7200.ms());
    let hp_before_retest = s.view(oracle).hp;
    s.hero(foe).damage_on(oracle, 350, DamageKind::Pure);
    assert_eq!(s.view(oracle).hp, hp_before_retest);
}

#[test]
fn oracle_reset_hero_clears_rain_promise_and_deck() {
    let (mut s, [oracle, _]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(12)
            .learn(Ab::FALSE_PROMISE, 2)
            .shard()
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .build();
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.hero(oracle)
        .cast_on(Ab::FALSE_PROMISE, oracle)
        .until_cast();
    s.expect_effect(oracle, Ef::ORACLE_FALSE_PROMISE);
    s.hero(oracle).reset_hero();
    s.expect_no_effect(oracle, Ef::ORACLE_FALSE_PROMISE);
    s.expect_no_effect(oracle, Ef::ORACLE_RAIN_OF_DESTINY);
    assert!(current_deck_card(&s, oracle).is_none());
}

#[test]
fn oracle_ability_draft_fates_edict_learns_and_casts() {
    let (mut s, [hero, foe]) = draft_arena(
        [
            (
                [Ab::RAZE_NEAR, Ab::FATES_EDICT, Ab::PURIFYING_FLAMES],
                Ab::FALSE_PROMISE,
            ),
            (
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ],
        [
            Seat::rad(HeroId::SVEN).east(0).level(10),
            Seat::dire(HeroId::LION).east(400),
        ],
    );
    s.hero(hero)
        .learn_ability_order(Ab::FATES_EDICT)
        .cast_on(Ab::FATES_EDICT, foe)
        .until_cast();
    s.expect_effect(foe, Ef::ORACLE_FATES_EDICT);
}

#[test]
fn prognosticate_matches_spawned_power_runes_and_reveals_roshan_timer_to_team() {
    let (mut s, [oracle, foe]) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .rule(|r| r.objectives = ObjectiveSet::NONE.with(ObjectiveKind::Roshan))
        .seats([
            Seat::rad(HeroId::ORACLE).at(ARENA_WEST),
            Seat::dire(HeroId::PUDGE).east(1500),
        ])
        .build();

    for minute in [6u32, 8, 10] {
        s.set_game_time(minute * 60 - 2);
        let predicted = s.view_of(oracle).predicted_power_rune;
        assert!(predicted.is_some());
        assert_eq!(s.view_of(foe).predicted_power_rune, None);
        assert_eq!(s.full_view().predicted_power_rune, predicted);

        s.wait_for_game_clock((minute * 60) as i32, 4.s());
        s.wait_until(1.s(), "power rune spawned", |s| {
            s.full_view()
                .runes
                .iter()
                .any(|r| POWER_ROTATION.has(r.kind))
        });
        let spawned = s
            .full_view()
            .runes
            .iter()
            .find(|r| POWER_ROTATION.has(r.kind))
            .map(|r| r.pos);
        assert_eq!(predicted, spawned, "min {minute}");
    }

    let roshan_pos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .unwrap()
        .pos;
    s.hero(oracle).at(roshan_pos + pt(-150, 0));
    let roshan = s.require_unit(oracle, |u| u.kind == UnitKind::Roshan);
    s.hero(oracle).destroy(roshan);
    s.wait_until(1.s(), "Roshan respawn predicted", |s| {
        s.view_of(oracle).lairs[0].predicted_respawn_at.is_some()
    });
    let rad_pred = s.view_of(oracle).lairs[0].predicted_respawn_at;
    assert_eq!(s.view_of(foe).lairs[0].predicted_respawn_at, None);
    assert_eq!(s.full_view().lairs[0].predicted_respawn_at, rad_pred);
}

#[test]
fn oracle_rain_of_destiny_published_in_world_view_zones() {
    let (mut s, [oracle, axe]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE).shard(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .with_spectator()
    .build();
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, arena_east(250))
        .until_effect(axe, Ef::ORACLE_RAIN_OF_DESTINY);
    assert!(s.ground_zone_count(oracle, Ab::RAIN_OF_DESTINY) > 0);
    assert!(
        s.full_view()
            .ground_zones
            .iter()
            .any(|z| z.ability == Ab::RAIN_OF_DESTINY)
    );
}

#[test]
#[ignore = "pv3 RED: False Promise's told reach stays at its first rank's: live 800/850/900 by rank, dotaoss 800 at every rank"]
fn false_promise_reach_grows_with_its_rank() {
    let (mut s, [oracle]) = TestServer::arena([Seat::rad(HeroId::ORACLE).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..3 {
        s.hero(oracle).learn(Ab::FALSE_PROMISE, 1);
        s.advance(100.ms());
        told.push(s.view(oracle).ability(Ab::FALSE_PROMISE).range());
    }
    assert_eq!(told[0], Some(800), "rank 1 is told right");
    assert_eq!(told, [800, 850, 900].map(Some));
}

#[test]
fn oracle_hides_shard_and_scepter_abilities_until_granted() {
    // Live Dota 7029: bare L12 Oracle hides `oracle_rain_of_destiny` and `oracle_diviners_deck`.
    let (s, [oracle]) = TestServer::arena([Seat::rad(HeroId::ORACLE).level(12)])
        .with_spectator()
        .build();
    let hero = s.view(oracle);
    let bar: Vec<_> = hero
        .abilities
        .iter()
        .filter(|a| a.visible())
        .map(|a| a.id)
        .collect();
    assert!(bar.contains(&Ab::FORTUNES_END), "basic abilities are shown");
    assert!(
        !bar.contains(&Ab::RAIN_OF_DESTINY),
        "Rain of Destiny hidden without Shard"
    );
    assert!(
        !bar.contains(&Ab::DIVINERS_DECK),
        "Diviner's Deck hidden without Scepter"
    );
}

/// Fortune's End with L25R publishes `modifier_oracle_fortunes_end_purge` (live's tooltip-less
/// `modifier_oracle_fortunes_end_purge_repeatedly` is an internal C++ ticker duplicating the visible row).
#[test]
fn fortunes_end_l25r_publishes_visible_purge_modifier() {
    let (mut s, [oracle, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(25)
            .learn(Ab::FORTUNES_END, 4)
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(250).held().no_auto_attack(),
        Seat::dire(HeroId::LINA).east(450).held().no_auto_attack(),
    ])
    .with_spectator()
    .build();
    s.hero(oracle).talent("special_bonus_unique_oracle_7");
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe);
    s.advance(2.9.s());
    let told: Vec<_> = s
        .view(foe)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .collect();
    assert!(
        told.contains(&"modifier_oracle_fortunes_end_purge"),
        "base purge debuff present on enemy: {told:?}"
    );
    let _ = ally;
}

#[test]
#[ignore = "pv3 RED: Diviner's Deck The Tower reports barrier capacity as stacks and omits the upcoming *_next card modifier (live 7029 stacks=0 + modifier_oracle_diviners_deck_*_next; dotaoss stacks=400, no *_next)"]
fn diviners_deck_the_tower_reports_zero_stacks_and_exposes_next_card() {
    // Live Dota 7029: `modifier_oracle_diviners_deck_the_tower` reports `GetStackCount() == 0`,
    // and Scepter always publishes a `modifier_oracle_diviners_deck_*_next` modifier for the
    // upcoming card.
    let (s, oracle, _, _) = oracle_with_card(Ef::ORACLE_DECK_THE_TOWER);
    let view = s.view(oracle);
    let tower = view
        .effects
        .iter()
        .find(|row| row.id == Ef::ORACLE_DECK_THE_TOWER)
        .expect("The Tower active");
    assert_eq!(
        tower.stacks.unwrap_or(0),
        0,
        "live modifier_oracle_diviners_deck_the_tower has 0 stacks"
    );
    let keys: Vec<_> = view
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .collect();
    assert!(
        keys.iter()
            .any(|k| k.starts_with("modifier_oracle_diviners_deck_") && k.ends_with("_next")),
        "expected upcoming *_next Tarot card modifier, got {keys:?}"
    );
}

#[test]
#[ignore = "pv3 RED: modifier_oracle_diviners_deck_the_world has no effect_stat row for its stock +150% INT tooltip (dotaoss stat=None)"]
fn diviners_deck_the_world_has_an_effect_stat_row_for_its_tooltip() {
    use dotaoss_core::{Laying, effect_stat};
    use dotaoss_proto::{Attribute, Attributes, Fixed};

    // Stock tooltip: "Intelligence increased by %dMODIFIER_PROPERTY_STATS_INTELLECT_BONUS_PERCENTAGE%%%."
    // On a wearer with 40 INT, +150% INT adds +60 INT (600 tenths).
    let attrs = Attributes {
        strength: Fixed::from_int(20),
        agility: Fixed::from_int(20),
        intelligence: Fixed::from_int(40),
    };
    let laying = Laying::unbonused(0).with_wearer_attributes(attrs, Some(Attribute::Intelligence));
    let int_tenths = effect_stat(Ef::ORACLE_DECK_THE_WORLD, &laying).map(|s| s.delta.int_tenths);
    assert_eq!(
        int_tenths,
        Some(600),
        "expected +150% of 40 INT (+600 tenths) for modifier_oracle_diviners_deck_the_world"
    );
}
