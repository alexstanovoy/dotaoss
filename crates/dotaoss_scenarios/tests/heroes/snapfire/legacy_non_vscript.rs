//! Legacy non-VScript coverage preserved from the previous suite: the Ability Draft Scepter slots
//! and Boomstick against buildings. These scenarios use fog of war, Ability Draft, buildings or
//! gold, which the live VScript oracle (`dota_all_vision 1`, fixed hero kits) cannot replay, so
//! they run in dotaoss only.

use dotaoss_proto::{DraftedKit, MAX_ABILITY_SLOTS, SlotId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::SNAPFIRE)
}

#[test]
fn ability_draft_mortimer_kisses_scepter_grants_gobble_up_and_spit_creep_within_max_slots() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId::of::<0>(),
            [Ab::SCATTERBLAST, Ab::FIRESNAP_COOKIE, Ab::LIL_SHREDDER],
            Ab::MORTIMER_KISSES,
        ),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY],
            Ab::GODS_STRENGTH,
        ),
    ];
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            Seat::rad(Hero::SVEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::MORTIMER_KISSES, 1)
                .scepter(),
            axe_at(400),
        ])
        .build();
    assert_eq!(s.view(hero).ability_level(Ab::GOBBLE_UP), Some(1));
    assert!(s.view(hero).abilities.len() <= MAX_ABILITY_SLOTS);
    let creep = s.spawn_demo_melee_creep(hero, Team::Radiant, arena_east(100));
    s.hero(hero)
        .cast_on(Ab::GOBBLE_UP, creep)
        .until_effect(hero, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    assert_eq!(s.view(hero).ability_level(Ab::SPIT_CREEP), Some(1));
    assert!(s.view(hero).abilities.len() <= MAX_ABILITY_SLOTS);
    let foe_pos = s.view(foe).pos;
    s.hero(hero).cast_on(Ab::SPIT_CREEP, foe_pos).until_cast();
}

#[test]
fn snapfire_boomstick_amplifies_abilities_and_ignores_buildings() {
    let scatter = |dist: i32| -> i32 {
        let (mut s, [snap, axe]) = arena_of([
            // She stays where she casts: the blast takes time to arrive, and Boomstick reads how
            // far she is as it hits.
            me().level(25).learn(Ab::SCATTERBLAST, 4).passive(),
            axe_at(dist).passive(),
        ]);
        s.hero(axe).root_self(10.s());
        s.hero(snap)
            .cast_on(Ab::SCATTERBLAST, arena_east(dist))
            .until_hit_on(axe)
            .damaged(axe)
            .by(Ab::SCATTERBLAST)
            .total()
    };
    let (d480, d680) = (scatter(480), scatter(680));
    // L25 Boomstick falls linearly from 35% at 175 to zero at 620.
    // Level 1 Axe has 27.25% resistance. Round the final magical hit up.
    let amp_bp = 3500 * (620 - 480) / (620 - 175);
    let packet = |amp: i64| (((280 + 280 * amp / 10000) * 7275 + 9999) / 10000) as i32;
    assert_eq!((d480, d680), (packet(i64::from(amp_bp)), packet(0)));

    let tower_hit = |dist: i32| -> i32 {
        let (mut s, [snap, _axe]) = arena_of([
            me().level(25)
                .items(["item_dragon_lance", "item_dragon_lance"]),
            axe_at(2500),
        ]);
        let tower = s.nearest_tower(snap, Team::Dire, ARENA_WEST);
        let tpos = s.unit_view(tower).pos;
        s.hero(snap)
            .invulnerable(true)
            .at(tpos - Vec2::from_ints(dist, 0))
            .attack(tower)
            .until_hit_on(tower)
            .damaged(tower)
            .by_attack()
            .amounts()[0]
    };
    assert_eq!(tower_hit(200), tower_hit(650));
}
