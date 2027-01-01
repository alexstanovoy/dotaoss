//! Genuinely non-VScript-exportable legacy Vengeful Spirit tests:
//! - Ability Draft (`ability_draft(...)` with Divided We Stand clone)
//! - Vision-radius introspection (`unit_view(ill).vision_radius`)
//! - Vengeance Aura (`vengefulspirit_command_aura`) & Scepter Strong Illusion on death:
//!   on headless Dota 7029 under `CreateUnitByName` (`GetPlayerOwnerID() == -1`),
//!   `vengefulspirit_command_aura` requires `IsControllableByAnyPlayer() == true` to apply
//!   `modifier_vengefulspirit_command_aura_effect` and spawn the Scepter Strong Illusion on death
//!   (same `vscript_oracle.py` player-owner limitation as Luna `lunar_blessing` and Gyrocopter `side_gunner`).

use dotaoss_proto::{
    AbilityId as Ab, DraftedKit, EffectId as Ef, HeroId, ItemId, SlotId, StatusFlags, TalentSlot,
    Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{fx, prelude::*};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

fn me() -> Seat {
    Seat::rad(Hero::VENGEFUL_SPIRIT)
}

#[test]
fn vengeance_aura_ranks_1_to_4_self_scepter_l25r_heroes_only_break_gleipnir_and_manta() {
    let (mut s, [vs, ally, far_ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(25)
            .item(ItemId::MANTA)
            .passive(),
        Seat::rad(HeroId::PUDGE).east(300).level(10).passive(),
        Seat::rad(HeroId::PUDGE).east(1245).level(10).passive(),
        Seat::dire(HeroId::PUDGE).east(1600).passive(),
    ])
    .build();

    s.observe(ally)
        .attack_damage
        .assert_in(Interval::data("L10 Pudge bare avg dmg (100)", 99..=101));
    s.observe(vs).attack_damage.assert_in(Interval::data(
        "L25 VS + Manta bare avg dmg (147)",
        146..=148,
    ));

    for exp_ally in [110, 115, 120, 125] {
        s.hero(vs).learn(Ab::VENGEANCE_AURA, 1);
        s.advance(600.ms());
        s.observe(ally).has_effect(Ef::VENGEANCE_AURA).assert_true();
        s.observe(ally).attack_damage.assert_in(Interval::data(
            "Vengeance Aura rank ally damage",
            (exp_ally - 1)..=(exp_ally + 1),
        ));
    }
    s.observe(vs).attack_damage.assert_in(Interval::data(
        "R4 Vengeance Aura self avg dmg (~193)",
        190..=196,
    ));

    s.hero(vs).scepter();
    s.advance(600.ms());
    s.observe(vs).attack_damage.assert_in(Interval::data(
        "R4 Vengeance Aura + Scepter self avg dmg",
        193..=214,
    ));

    let creep = s.spawn_demo_melee_creep(vs, Team::Radiant, arena_offset(0, -180));
    s.advance(600.ms());
    s.observe(creep)
        .has_effect(Ef::VENGEANCE_AURA)
        .assert_false();

    s.observe(far_ally)
        .has_effect(Ef::VENGEANCE_AURA)
        .assert_false();
    s.hero(vs).item("item_gungir");
    s.advance(600.ms());
    s.observe(far_ally)
        .has_effect(Ef::VENGEANCE_AURA)
        .assert_true();

    s.hero(vs).talent(TalentSlot::of::<7>());
    s.advance(600.ms());
    s.observe(ally).attack_damage.assert_in(Interval::data(
        "L25R Vengeance Aura +41% ally (141)",
        140..=142,
    ));

    s.apply_silver_edge_break(vs);
    s.observe(vs).broken.assert_true();
    s.advance(1.0.s());
    s.observe(ally)
        .has_effect(Ef::VENGEANCE_AURA)
        .assert_false();
    s.wait_status_end(vs, StatusFlags::BROKEN);
    s.advance(600.ms());
    s.observe(ally).has_effect(Ef::VENGEANCE_AURA).assert_true();

    s.hero(vs).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(vs, 0);
    s.unit(illu0).at(arena_east(250)).hold();
    s.hero(vs).at(arena_east(-1500)).hold();
    s.advance(1.0.s());
    s.observe(ally)
        .has_effect(Ef::VENGEANCE_AURA)
        .assert_false();
}

#[test]
fn vengeance_aura_scepter_strong_illusion_hex_mana_drain_shard_cast_and_respawn() {
    let (mut s, [vs, foe, lion]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(1)
            .skills(&[(Ab::MAGIC_MISSILE, 4), (Ab::VENGEANCE_AURA, 4)])
            .scepter()
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .items([ItemId::HEART; 2])
            .item(ItemId::DAGON_5)
            .passive(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(300, -180))
            .level(10)
            .skills(&[(Ab::HEX, 1), (Ab::MANA_DRAIN, 1)])
            .passive(),
    ])
    .build();

    s.hero(vs).set_vitals(Some(10), None);
    s.hero(foe).use_item_on(ItemId::DAGON_5, vs).until_cast();
    s.advance(400.ms());
    s.observe(vs).alive.assert_false();
    s.observe(foe)
        .has_effect(Ef::RETRIBUTION_TRACKER)
        .assert_true();

    let ill = s.illusion(vs, 0);
    s.observe(ill).alive.assert_true();
    s.observe(ill)
        .has_effect(Ef::VENGEANCE_HYBRID)
        .assert_true();

    // Strong Illusion survives Lion Hex and Mana Drain.
    s.hero(lion)
        .cast_on(Ab::HEX, ill)
        .until_effect(ill, Ef::LION_VOODOO);
    s.observe(ill).alive.assert_true();
    s.hero(lion).cast_on(Ab::MANA_DRAIN, ill).until_cast();
    s.advance(400.ms());
    s.observe(ill).alive.assert_true();
    s.hero(lion).stop().at(arena_east(1600)).hold();
    s.dispel(ill, true, false);

    // Strong Illusion casts Shard Magic Missile on marked Pudge -> +20% Retribution dmg & bounces to Dire creep.
    let creep = s.spawn_demo_melee_creep(vs, Team::Dire, arena_offset(550, 0));
    s.advance(100.ms());
    let m_mm = s.checkpoint();
    s.unit(ill).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_mm, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Strong Illusion Magic Missile with Retribution +20% (~281)",
            268..=294,
        ));
    s.observe_damage_since(m_mm, creep)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Strong Illusion Shard Magic Missile bounces to creep (~340)",
            330..=350,
        ));

    // VS respawns at Strong Illusion's location!
    let respawn_spot = arena_east(250);
    s.unit(ill).at(respawn_spot).hold();
    s.advance(14.0.s());
    s.observe(vs).alive.assert_true();
    s.observe(vs).pos.assert_within(
        respawn_spot,
        Interval::data(
            "VS respawns at Scepter Strong Illusion location",
            fx(0)..=fx(80),
        ),
    );
    let _ = ARENA_WEST;
}

#[test]
fn drafted_vengeance_illusion_from_clone_death_belongs_to_main_and_sets_respawn() {
    let (mut s, [vs, killer]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(2.s())
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId::of::<0>(),
                [Ab::MAGIC_MISSILE, Ab::WAVE_OF_TERROR, Ab::VENGEANCE_AURA],
                Ab::DIVIDED_WE_STAND,
            ),
            DraftedKit::from_picks(
                SlotId::of::<1>(),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            me().at(ARENA_WEST)
                .level(12)
                .skills(&[
                    (Ab::MAGIC_MISSILE, 1),
                    (Ab::WAVE_OF_TERROR, 1),
                    (Ab::VENGEANCE_AURA, 1),
                    (Ab::DIVIDED_WE_STAND, 1),
                ])
                .scepter(),
            pudge_at(400),
        ])
        .build();

    let main_id = s.view(vs).id;
    let clone = s.wait_spawn(vs, "Meepo clone", |u| {
        u.id != main_id && u.hero == Some(Hero::VENGEFUL_SPIRIT) && !u.is_illusion
    });
    let death_spot = arena_east(1500);
    s.unit(clone).at(death_spot);
    s.kill_credited(killer, clone);
    s.wait_death(vs);

    let ill = s.wait_spawn(vs, "Scepter Strong Illusion", |u| {
        u.is_illusion && u.effects.iter().any(|e| e.id == Ef::VENGEANCE_HYBRID)
    });
    assert_eq!(s.unit_view(ill).pos, death_spot);
    s.expect_effect(killer, Ef::RETRIBUTION_TRACKER);

    let respawn_spot = east(death_spot, -500);
    s.unit(ill).at(respawn_spot);
    s.wait_for_respawn(vs, 3.s());
    assert_eq!(s.view(vs).pos, respawn_spot);
    assert!(s.try_unit_view(ill).is_none());
}

#[test]
fn vengeful_spirit_retribution_treads_and_scepter_illusion_vision() {
    let (mut s, [vs, _axe]) = arena_of([me().level(7).learn(Ab::VENGEANCE_AURA, 1), axe_at(2500)]);
    s.time_of_day(false);
    let ms0 = s.view(vs).move_speed;
    s.hero(vs).item("item_power_treads");
    s.advance(100.ms());
    assert_eq!(s.view(vs).move_speed - ms0, Fixed::from_int(55));

    s.hero(vs).scepter().suicide();
    let ill = s.wait_spawn(vs, "Scepter Strong Illusion", |u| {
        u.effects.iter().any(|e| e.id == Ef::VENGEANCE_HYBRID)
    });
    assert_eq!(
        s.unit_view(ill).vision_radius(),
        Some(Fixed::from_int(1800))
    );
}

#[test]
#[ignore = "pv3 RED: the aura of an image of Vengeful Spirit reaches nobody"]
fn vengeance_aura_of_a_manta_image_reaches_real_allies() {
    let (mut s, [vengeful, ally]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(20)
            .learn(Ab::VENGEANCE_AURA, 4)
            .item(ItemId::MANTA)
            .passive(),
        Seat::rad(HeroId::JUGGERNAUT)
            .level(10)
            .offset(300, 0)
            .passive(),
    ])
    .build();
    let image = s.spawn_manta_illusions(vengeful)[0];
    s.unit(image).at(arena_offset(200, 150)).hold();
    s.hero(vengeful).at(arena_offset(300, -2600)).hold();
    s.advance(1.5.s());
    s.observe(ally).has_effect(Ef::VENGEANCE_AURA).assert_true();
}

#[test]
#[ignore = "pv3 RED: Vengeful Spirit's own share of her aura is cut to whole percents"]
fn vengeance_aura_gives_its_carrier_a_quarter_more_to_the_fraction() {
    let carrier = |rank: u8| {
        let mut seat = Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(30)
            .items([ItemId::BUTTERFLY; 3])
            .passive();
        if rank > 0 {
            seat = seat.learn(Ab::VENGEANCE_AURA, rank);
        }
        let (mut s, [vengeful]) = TestServer::arena([seat]).build();
        s.advance(1.s());
        s.observe(vengeful).attack_damage.into_inner()
    };
    // 225 damage of her own, 12.5%, 18.75%, 25% and 31.25% of it.
    let bare = carrier(0);
    let gained = [1, 2, 3, 4].map(|rank| carrier(rank) - bare);
    assert_eq!(gained, [28, 42, 56, 70]);
}
