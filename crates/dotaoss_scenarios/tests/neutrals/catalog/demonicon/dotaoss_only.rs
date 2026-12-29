//! What the client is told of Book of the Dead (`item_demonicon`) beside live Dota 7.42a
//! (`build 7029`): each expected modifier name, ability bar, inflictor, and stat row was read
//! off live by script.

use dotaoss_core::{Laying, NECRONOMICON_ARCHER_PURGE, effect_stat};
use dotaoss_proto::{EffectId as Ef, EventKind, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

/// Live Dota 7029: Demonic Archer's Purge applies `modifier_necronomicon_archer_purge`, not
/// `modifier_satyr_trickster_purge`.
#[test]
#[ignore = "pv3 RED: Demonic Archer Purge reuses NeutralAbility::Purge modifier key (live modifier_necronomicon_archer_purge; dotaoss modifier_satyr_trickster_purge)"]
fn demonicon_archer_purge_is_told_under_its_own_modifier_name() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::LION).east(400),
    ])
    .passive()
    .build();

    s.hero(lion).use_neutral().until_cast();
    let archer = s.summoned_by_template(lion, "npc_dota_necronomicon_archer_3", 0);
    s.unit(archer)
        .cast_on(NECRONOMICON_ARCHER_PURGE, foe)
        .until_cast();
    s.advance(150.ms());
    // Control: Purge slowed the target in both engines.
    assert_eq!(s.view(foe).move_speed.to_int(), 100);
    let keys: Vec<&'static str> = s
        .view(foe)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .collect();
    assert_eq!(keys, ["modifier_necronomicon_archer_purge"]);
}

/// Live Dota 7029: Demonic Warrior shows `[necronomicon_warrior_mana_burn,
/// necronomicon_warrior_last_will, creep_irresolute]` and Demonic Archer shows
/// `[necronomicon_archer_purge, necronomicon_archer_aoe, creep_piercing]`.
#[test]
#[ignore = "pv3 RED: Demonicon summons omit passive abilities from their visible ability bars (live Warrior 3 abilities, Archer 3 abilities; dotaoss Warrior [] and Archer 1)"]
fn demonicon_warrior_and_archer_ability_bars_show_all_three_abilities() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).neutral(4, "item_demonicon", None)]).build();
    s.hero(lion).use_neutral().until_cast();
    s.advance(200.ms());
    let warrior = s.summoned_by_template(lion, "npc_dota_necronomicon_warrior_3", 0);
    let archer = s.summoned_by_template(lion, "npc_dota_necronomicon_archer_3", 0);
    let bar = |unit| -> Vec<&'static str> {
        s.unit_view(unit)
            .visible_abilities()
            .map(|a| a.id.key().unwrap_or_default())
            .collect()
    };
    assert_eq!(
        bar(warrior),
        [
            "necronomicon_warrior_mana_burn",
            "necronomicon_warrior_last_will",
            "creep_irresolute",
        ]
    );
    assert_eq!(
        bar(archer),
        [
            "necronomicon_archer_purge",
            "necronomicon_archer_aoe",
            "creep_piercing",
        ]
    );
}

/// Live Dota 7029: Demonic Warrior's Last Will damage event is attributed to
/// `necronomicon_warrior_last_will`, not an unattributed (`None`) inflictor.
#[test]
fn demonicon_warrior_last_will_is_attributed_to_last_will_ability() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(10)
            .items(["item_dagon_5", "item_heart"]),
    ])
    .passive()
    .build();

    s.hero(sven).use_neutral().until_cast();
    let w0 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 0);
    s.unit(w0).at(arena_east(180)).set_vitals(Some(100), None);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon_5", w0).until_cast();
    s.advance(200.ms());
    let events: Vec<_> = s.events_for(foe).since(m).damaged(foe).iter().collect();
    // Control: Last Will dealt ~550..590 damage.
    assert!(!events.is_empty());
    let infl_keys: Vec<Option<&'static str>> = events
        .iter()
        .map(|ev| match ev.kind {
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } => id.key(),
            _ => None,
        })
        .collect();
    assert_eq!(infl_keys, [Some("necronomicon_warrior_last_will")]);
}

/// Fog privacy: when a hero kills an enemy Demonic Warrior her side never saw (at night, from fog),
/// Last Will still deals damage, but her side's damage event must scrub both `source` and
/// `inflictor` to `None`.
#[test]
fn demonicon_warrior_killed_unseen_in_fog_is_not_named_by_last_will() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_testkit::ARENA_WEST;

    let (mut s, [lina, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(ARENA_WEST)
            .level(12)
            .learn(Ab::DRAGON_SLAVE, 4)
            .item("item_heart"),
        Seat::dire(HeroId::SVEN)
            .at(arena_east(2600))
            .level(6)
            .neutral(4, "item_demonicon", None),
    ])
    .with_fog()
    .night()
    .passive()
    .build();
    s.hero(sven).use_neutral().until_cast();
    let warrior = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 0);
    let archer = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 0);
    s.unit(archer).at(arena_east(2600)).hold();
    s.unit(warrior)
        .at(arena_east(980))
        .hold()
        .set_vitals(Some(50), None);
    s.advance(300.ms());
    assert!(
        !s.can_see(lina, warrior),
        "control: warrior stands unseen in night fog"
    );
    let mark = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(980))
        .until_cast();
    let mut ever_seen = false;
    for _ in 0..60 {
        s.advance(34.ms());
        ever_seen |= s.can_see(lina, warrior);
    }
    assert!(!ever_seen, "control: warrior was never revealed to Lina");
    assert!(
        s.try_unit_view(warrior).is_none(),
        "control: warrior died to Dragon Slave"
    );
    let told: Vec<_> = s
        .events_for(lina)
        .since(mark)
        .damaged(lina)
        .iter()
        .filter_map(|event| match event.kind {
            EventKind::Damaged {
                source,
                inflictor,
                amount,
                ..
            } => Some((source, inflictor, amount)),
            _ => None,
        })
        .collect();
    assert!(!told.is_empty(), "control: Last Will damaged Lina");
    assert!(
        told.iter()
            .all(|(source, inflictor, _)| source.is_none() && inflictor.is_none()),
        "a unit killed unseen in fog must not reveal source or inflictor to the unseen side: {told:?}"
    );
}

/// Live Dota 7029: Demonic Archer Aura gives +9% movement speed at rank 3, which `effect_stat`
/// should report for its tooltip row.
#[test]
#[ignore = "pv3 RED: NECRONOMICON_ARCHER_AURA has no with_stat row for effect_stat tooltips (live rank 3 +9% MS = 900 bp; dotaoss None)"]
fn demonicon_archer_aura_has_a_stat_row_for_its_move_speed() {
    let row = effect_stat(Ef::NECRONOMICON_ARCHER_AURA, &Laying::unbonused(2));
    assert_eq!(row.map(|s| s.delta.move_speed_bp), Some(900));
}
