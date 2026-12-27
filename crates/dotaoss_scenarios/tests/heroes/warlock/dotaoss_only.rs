//! What the client is told of Warlock beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: the burn of a Chaotic Offering golem is not told on whom it burns: live Dota 7029 shows modifier_warlock_golem_permanent_immolation_debuff for half a second at a time, dotaoss nothing"]
fn the_burn_of_a_golem_shows_on_whom_it_burns() {
    let (mut s, [warlock, sven]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(6)
            .learn(Ab::CHAOTIC_OFFERING, 1),
        Seat::dire(HeroId::SVEN).east(400).item(ItemId::HEART),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(400))
        .until_cast();
    s.advance(1500.ms());
    // Control: the golem is there, and burns and beats him.
    s.observe(sven).alive.assert_true();
    assert!(s.view(sven).hp < s.view(sven).max_hp, "unhurt");
    let burns: Vec<_> = s
        .view(sven)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("golem"))
        .collect();
    assert_eq!(
        burns,
        ["modifier_warlock_golem_permanent_immolation_debuff"]
    );
}

#[test]
#[ignore = "pv3 RED: Warlock Golem ability bar is empty; live 7029 exposes [warlock_golem_flaming_fists, warlock_golem_permanent_immolation], dotaoss []"]
fn warlock_golem_shows_flaming_fists_and_permanent_immolation_on_its_bar() {
    // Live Dota 7029: R3 Chaotic Offering Golem shows
    // `[0]warlock_golem_flaming_fists(lv=3)` and `[1]warlock_golem_permanent_immolation(lv=3)`.
    let (mut s, [warlock, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(18)
            .learn(Ab::CHAOTIC_OFFERING, 3),
        Seat::dire(HeroId::SVEN).east(800),
    ])
    .passive()
    .build();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(250))
        .until_cast();
    s.advance(1.2.s());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    let view = s.unit_view(golem);
    // Control: R3 Golem is alive with 3000 max HP.
    assert_eq!(view.max_hp, 3000);
    let keys: Vec<_> = view
        .abilities
        .iter()
        .filter(|a| a.visible())
        .filter_map(|a| dotaoss_core::ability_def(a.id).map(|d| d.key))
        .collect();
    assert_eq!(
        keys,
        [
            "warlock_golem_flaming_fists",
            "warlock_golem_permanent_immolation"
        ]
    );
}

#[test]
#[ignore = "pv3 RED: Warlock Golem Flaming Fists Pure splash damage is attributed to warlock_rain_of_chaos instead of warlock_golem_flaming_fists (live 7029 inflictor: warlock_golem_flaming_fists)"]
fn warlock_golem_flaming_fists_damage_event_names_flaming_fists() {
    use dotaoss_proto::{DamageKind, EventKind, Inflictor};

    let (mut s, [warlock, primary, bystander]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(18)
            .learn(Ab::CHAOTIC_OFFERING, 3),
        Seat::dire(HeroId::SVEN)
            .east(260)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(440)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(160))
        .until_cast();
    s.advance(1.5.s());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).hold();
    s.advance(100.ms());
    let bystander_id = s.view(bystander).id;

    let start = s.checkpoint();
    s.unit(golem).attack(primary).until_hit_on(primary);
    s.unit(golem).hold();
    s.advance(100.ms());

    let pure_hits: Vec<_> = s
        .events_for(bystander)
        .since(start)
        .raw()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                kind: DamageKind::Pure,
                amount,
                inflictor,
                ..
            } if target == bystander_id => Some((
                amount,
                inflictor.and_then(|inf| match inf {
                    Inflictor::Ability(ab) => dotaoss_core::ability_def(ab).map(|d| d.key),
                    _ => None,
                }),
            )),
            _ => None,
        })
        .collect();
    // Positive control: bystander took exactly one 60-Pure Flaming Fists splash hit.
    assert_eq!(
        pure_hits.len(),
        1,
        "expected 1 Pure hit on bystander; all bystander events={:?}",
        s.events_for(bystander).since(start).raw()
    );
    assert_eq!(pure_hits[0].0, 60);
    assert_eq!(pure_hits[0].1, Some("warlock_golem_flaming_fists"));
}
