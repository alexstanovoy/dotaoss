//! Non-VScript-exportable legacy tests for Spirit Breaker (`npc_dota_hero_spirit_breaker`):
//! 1. Ability Draft kit without Greater Bash can proc Skull Basher (Ability Draft unsupported in VScript).
//! 2. Charge of Darkness target indicator (`CHARGE_OF_DARKNESS_TARGET`) is visible to Radiant
//!    and hidden from Dire's view (per-team effect audience visibility unsupported in VScript).

use dotaoss_proto::{DraftedKit, SlotId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

#[test]
fn spirit_breaker_ability_draft_without_greater_bash_can_bash_with_skull_basher() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId::of::<0>(),
            [Ab::CHARGE_OF_DARKNESS, Ab::BULLDOZE, Ab::WARCRY],
            Ab::NETHER_STRIKE,
        ),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut ad, [ad_hero, ad_foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            Seat::rad(Hero::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .items(["item_basher", "item_moon_shard"]),
            pudge_at(120).passive(),
        ])
        .build();
    let mut bashed = false;
    for _ in 0..30 {
        ad.hero(ad_hero).attack(ad_foe).until_hit();
        if ad.view(ad_foe).has_effect(Ef::BASHED) {
            bashed = true;
            break;
        }
    }
    assert!(
        bashed,
        "Ability Draft Spirit Breaker without Greater Bash must proc Skull Basher"
    );
}

#[test]
fn charge_of_darkness_target_indicator_hidden_from_enemy_view() {
    let (mut s, [hero, foe]) = arena_facing([
        Seat::rad(Hero::SPIRIT_BREAKER)
            .level(7)
            .learn(Ab::CHARGE_OF_DARKNESS, 4),
        pudge_at(1200).level(15),
    ]);
    s.hero(hero)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(hero, Ef::CHARGE_OF_DARKNESS);
    assert!(
        s.view_of(hero)
            .seat_hero(foe)
            .unwrap()
            .has_effect(Ef::CHARGE_OF_DARKNESS_TARGET)
    );
    s.expect_no_effect(foe, Ef::CHARGE_OF_DARKNESS_TARGET);
}
