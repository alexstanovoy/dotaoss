//! Legacy non-VScript Necrophos coverage preserved intact:
//! Fog privacy, invisible enemy under Fog, Eldwurm's Edda rank 5, Neutral Kobold/BlackDragon,
//! Meepo linked-clone Scythe kill, BKB TP channel, and moving-ally Death Seeker cast-position landing.

use dotaoss_core::{NeutralKind, rules};
use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order,
    RulePreset, StatusFlags as Sf, Target, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, arena_offset};

use dotaoss_scenarios::helpers::{arena_passive, dire, passive_vs_pudge, rad};

#[test]
fn necrophos_legacy_fog_invisible_edda_neutrals_meepo_clone_tp_and_moving_ally() {
    // 1. Death Pulse fog privacy (Dire sees no Landed event for unseen Radiant)
    let (mut s, [necro, foe, _]) = TestServer::arena([
        rad(HeroId::NECROPHOS, 7, &[(Ab::DEATH_PULSE, 4)]),
        Seat::dire(HeroId::PUDGE).east(3000),
        Seat::rad(HeroId::SVEN).east(200),
    ])
    .all_vision(false)
    .passive()
    .build();
    s.measure(foe, |s| {
        s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
        s.advance(1.s());
    })
    .assert_never(
        "Dire sees Death Pulse Landed for unseen Radiant units",
        |k| matches!(k, EventKind::Landed { .. }),
    );

    // 2. Death Pulse ignores invisible enemy under Fog of War
    let (mut s, [necro, bh]) = TestServer::arena([
        rad(HeroId::NECROPHOS, 15, &[(Ab::DEATH_PULSE, 4)]),
        dire(HeroId::BOUNTY_HUNTER, 220, 15, &[(Ab::SHADOW_WALK, 4)]),
    ])
    .preset(RulePreset::SoloMid)
    .immortal_heroes(true)
    .with_fog()
    .build();
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.wait_status(bh, Sf::INVISIBLE);
    let hp_before = s.view(bh).hp;
    s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
    s.advance(1.5.s());
    assert_eq!(s.view(bh).hp, hp_before);

    // 3. Heartstopper ignores Ancient neutral (Black Dragon) & Sadist grants 1x stack on Kobold kill
    let (mut s, [necro, _]) =
        passive_vs_pudge(HeroId::NECROPHOS, 10, &[(Ab::HEARTSTOPPER_AURA, 4)], 600);
    let ancient = s.spawn_demo_neutral_at(necro, NeutralKind::BlackDragon, arena_offset(0, 300));
    let ancient_hp0 = s.unit_view(ancient).hp;
    s.advance(1.5.s());
    assert_eq!(s.unit_view(ancient).hp, ancient_hp0);
    let (base_hp, base_mp) = (s.view(necro).hp_regen, s.view(necro).mana_regen);
    let kobold = s.spawn_demo_neutral_at(necro, NeutralKind::Kobold, arena_offset(150, 0));
    s.kill_credited(necro, kobold);
    s.wait_gone(kobold);
    let grant = Fixed::from_ratio(53, 10 * 30).mul_ratio(30, 1);
    assert_eq!(s.view(necro).hp_regen - base_hp, grant);
    assert_eq!(s.view(necro).mana_regen - base_mp, grant);

    // 4. Eldwurm's Edda rank 5 Heartstopper exceeds rank 4
    let measure_loss = |edda: bool| {
        let (mut s, [necro, foe]) =
            passive_vs_pudge(HeroId::NECROPHOS, 10, &[(Ab::HEARTSTOPPER_AURA, 4)], 300);
        s.hero(foe).items(&[ItemId::HEART; 4]);
        if edda {
            s.hero(necro)
                .item(ItemId::ELDWURMS_EDDA)
                .consume_edda(Ab::HEARTSTOPPER_AURA);
            assert_eq!(s.view(necro).ability_level(Ab::HEARTSTOPPER_AURA), Some(5));
        }
        s.hero(foe).refresh_hero(false, true);
        s.measure(necro, |s| s.advance(2.s()))
            .damaged(foe)
            .by_ability(Ab::HEARTSTOPPER_AURA)
            .total()
    };
    assert!(measure_loss(true) > measure_loss(false));

    // 5. Reaper's Scythe credits Necro & grants regen on linked Meepo clone death
    let (mut s, [necro, meepo, ally]) = arena_passive([
        rad(HeroId::NECROPHOS, 18, &[(Ab::REAPERS_SCYTHE, 2)]),
        dire(HeroId::MEEPO, 400, 4, &[(Ab::DIVIDED_WE_STAND, 1)]),
        Seat::rad(HeroId::SVEN).east(200),
    ]);
    let main_id = s.view(meepo).id;
    let is_clone = |u: &dotaoss_proto::UnitView| u.hero == Some(HeroId::MEEPO) && u.id != main_id;
    s.wait_until(0.5.s(), "Meepo clone spawns", |s| {
        s.find_unit(meepo, is_clone).is_some()
    });
    let clone = s.require_unit(meepo, is_clone);
    s.unit(clone).at(arena_east(350)).hold();
    let base_regen = s.view(necro).hp_regen;
    s.hero(necro)
        .cast_on(Ab::REAPERS_SCYTHE, clone)
        .until_cast();
    s.expect_effect(clone, Ef::NECROPHOS_REAPERS_SCYTHE);
    s.kill_credited(ally, clone);
    s.wait_death(meepo);
    assert_eq!((s.player(necro).kills, s.player(ally).kills), (1, 0));
    s.advance(9.s());
    assert_eq!(
        s.view(necro).hp_regen - base_regen,
        Fixed::from_ratio(2, 30).mul_ratio(30, 1)
    );

    // 6. Reaper's Scythe does not cancel debuff-immune TP channel
    let (mut s, [necro, axe]) = TestServer::arena([
        rad(HeroId::NECROPHOS, 6, &[(Ab::REAPERS_SCYTHE, 1)]),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .passive()
    .build();
    s.activate_bkb(axe);
    s.hero(axe).refresh_hero(true, false).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::None,
    });
    s.wait_status(axe, Sf::CHANNELLING);
    s.hero(necro)
        .face_toward(axe)
        .cast_on(Ab::REAPERS_SCYTHE, axe)
        .until_cast();
    s.advance(0.85.s());
    s.expect_status(axe, Sf::CHANNELLING);

    // 7. Death Seeker lands at cast position of moving ally (`rules::DEATH_SEEKER_SPEED == 1100`)
    assert_eq!(rules::DEATH_SEEKER_SPEED, 1100);
    let (mut s, [necro, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(18)
            .max_abilities()
            .shard()
            .refresh(),
        Seat::rad(HeroId::SVEN).east(590),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .build();
    let cast_pos = s.view(sven).pos;
    let landed = s
        .measure(necro, |s| {
            s.hero(necro)
                .cast_on(Ab::DEATH_SEEKER, sven)
                .until_cast_within(1.s());
            s.hero(sven).at(cast_pos + Vec2::from_ints(0, 480));
            s.advance(2.2.s());
        })
        .all()
        .find_map(|e| match e.kind {
            EventKind::Landed {
                at,
                inflictor: Inflictor::Ability(Ab::DEATH_SEEKER),
                ..
            } => Some(at),
            _ => None,
        })
        .expect("Death Seeker landed");
    assert!(landed.within(cast_pos, rules::units(80)));
}
