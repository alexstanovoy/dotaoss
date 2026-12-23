//! Genuinely non-VScript-oracle-replayable legacy tests for Omniknight:
//! - Ability Draft universal hero Hammer of Purity
//! - ResetHero pending Shard Purification teardown
//! - Holy Locket Snapfire cross-check.

use dotaoss_proto::{AbilityId as Ab, DamageKind, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Seat};

use dotaoss_scenarios::helpers::{arena, assert_no_dmg_by, draft_arena};

fn omni() -> Seat {
    Seat::rad(HeroId::OMNIKNIGHT)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).east(dx)
}

#[test]
fn holy_locket_amplifies_snapfire_shard_cookie_heal_by_ten_percent() {
    let cookie = [false, true].map(|locket| {
        let mut spec = Seat::rad(HeroId::SNAPFIRE)
            .learn(Ab::FIRESNAP_COOKIE, 1)
            .shard()
            .pools(20, 100);
        if locket {
            spec = spec.item(ItemId::HOLY_LOCKET);
        }
        let (mut s, [caster, _]) = arena([spec, pudge(1500)]);
        let mark = s.checkpoint();
        s.hero(caster)
            .cast_on(Ab::FIRESNAP_COOKIE, caster)
            .until_cast();
        s.wait_until(1.5.s(), "self-heal lands", |s| {
            s.healed_on(caster, caster, mark) > 0
        });
        s.healed_on(caster, caster, mark)
    });
    assert!(cookie[0] > 0 && cookie[1] == cookie[0] + cookie[0] / 10);
}

#[test]
fn resetting_omniknight_clears_pending_shard_purification() {
    let (mut s, [omni, foe]) = arena([
        omni().level(7).learn(Ab::PURIFICATION, 4).shard(),
        pudge(180),
    ]);
    s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
    s.hero(omni).reset_hero();
    assert_no_dmg_by(&mut s, foe, foe, Ab::PURIFICATION, |s| s.advance(4.s()));
}

#[test]
fn hammer_of_purity_universal_hero_ability_draft() {
    let (mut s, [dazzle, foe]) = draft_arena(
        [
            (
                [Ab::PURIFICATION, Ab::REPEL, Ab::HAMMER_OF_PURITY],
                Ab::GUARDIAN_ANGEL,
            ),
            (
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ],
        [
            Seat::rad(HeroId::DAZZLE)
                .east(0)
                .learn(Ab::HAMMER_OF_PURITY, 1),
            Seat::dire(HeroId::LION).east(150),
        ],
    );
    assert_eq!(s.view(dazzle).primary, None);
    let view = s.view(dazzle);
    let (least, most) = (view.attack_damage_min, view.attack_damage_max);
    let dealt = s
        .hero(dazzle)
        .cast_on(Ab::HAMMER_OF_PURITY, foe)
        .capture_hit()
        .damaged(foe)
        .by(Ab::HAMMER_OF_PURITY)
        .kind(DamageKind::Pure)
        .total();
    let hammer = dotaoss_core::heroes::omniknight::data::OMNIKNIGHT_HAMMER_OF_PURITY_V;
    let of_white =
        |white: i32| hammer.bonus_damage.at(0).int() + white * hammer.base_damage.at(0).int() / 100;
    let expected = of_white(least)..=of_white(most);
    assert!(
        expected.contains(&dealt),
        "{dealt} is no roll of {expected:?}"
    );
}
