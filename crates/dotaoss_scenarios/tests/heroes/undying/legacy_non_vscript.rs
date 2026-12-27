//! Genuinely non-VScript-replayable legacy scenarios for Undying
//! (Ability Draft, `Order::Buyback`, `.with_fog()`, fountain shop purchase,
//! neutral/wave creep conversion, Tombstone pip heal / XP / `exact_attack_speed`).

use dotaoss_core::{NeutralKind, QUARTERS_A_PIP, exact_attack_speed, rules};
use dotaoss_proto::{DraftedKit, SlotId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::UNDYING)
}

#[test]
fn undying_abilities_work_on_non_undying_body_in_ability_draft() {
    let (mut s, [u, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId::of::<0>(),
                [Ab::DECAY, Ab::SOUL_RIP, Ab::TOMBSTONE],
                Ab::FLESH_GOLEM,
            ),
            DraftedKit::from_picks(
                SlotId::of::<1>(),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            Seat::rad(Hero::SVEN)
                .at(ARENA_WEST)
                .level(18)
                .skills(&[
                    (Ab::DECAY, 4),
                    (Ab::SOUL_RIP, 4),
                    (Ab::TOMBSTONE, 4),
                    (Ab::FLESH_GOLEM, 3),
                ])
                .shard(),
            pudge_at(300),
        ])
        .build();

    assert_eq!(s.view(u).ability_level(Ab::UNDYING_BITE), Some(1));
    let (str0, foe_pos) = (s.view(u).attributes.strength, s.view(foe).pos);
    s.hero(u).cast_on(Ab::DECAY, foe_pos).until_cast();
    assert_eq!(s.view(u).attributes.strength, str0 + Fixed::from_int(4));
    s.hero(u)
        .cast_on(Ab::UNDYING_BITE, foe)
        .until_effect(foe, Ef::UNDYING_BITE);
}

#[test]
fn undying_ceaseless_dirge_auto_respawn_blocks_buyback() {
    let (mut s, [undying, sven]) =
        arena_of([me().gold(5000), Seat::dire(Hero::SVEN).at(ARENA_EAST)]);
    let und_for_sven = s
        .find_unit(sven, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap();
    s.advance(480.s());
    s.deal_damage_unit(sven, und_for_sven, 3000, Dk::Pure);
    s.wait_death(undying);
    assert!(
        !s.hero(undying)
            .try_seat_order(dotaoss_proto::SeatOrder::Buyback)
            .is_accepted()
    );
}

#[test]
fn soul_rip_does_not_drain_invisible_riki() {
    let (mut s, [undying, axe, riki]) = TestServer::arena([
        me().level(18).max_abilities(),
        axe_at(200),
        dire(Hero::RIKI, 350).item("item_shadow_amulet"),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(riki)
        .use_item_on("item_shadow_amulet", riki)
        .until_cast();
    s.wait_for_status(riki, Sf::INVISIBLE, 2.5.s());
    assert!(s.entity_of(undying, riki).is_none());

    assert_no_ab_dmg(&mut s, riki, riki, Ab::SOUL_RIP, |s| {
        s.hero(undying).cast_on(Ab::SOUL_RIP, axe).until_cast();
        s.advance(1.s());
    });
}

#[test]
fn soul_rip_heals_tombstone_pips_and_tombstone_death_xp_and_zombie_frenzy() {
    let (mut st, [ut, foet]) = arena_facing([
        me().level(7)
            .skills(&[(Ab::SOUL_RIP, 4), (Ab::TOMBSTONE, 4)])
            .passive(),
        pudge_at(300),
    ]);
    let tomb_pos = arena_offset(50, -50);
    st.hero(ut).cast_on(Ab::TOMBSTONE, tomb_pos).until_cast();
    let tomb = st.wait_spawn(ut, "Tombstone", |v| {
        v.kind == UnitKind::WardCombat && v.summoned_by == Some(Inflictor::Ability(Ab::TOMBSTONE))
    });
    st.hero(foet).at(east(tomb_pos, 90));
    let start_hp = st.unit_view(tomb).hp;
    for _ in 0..3 {
        st.hero(foet).attack(tomb).until_hit().stop();
    }
    st.hero(foet).control(foet, ControlKind::Disarm, 30.s());
    let dmg_hp = st.unit_view(tomb).hp;
    assert!(dmg_hp < start_hp);
    st.hero(ut)
        .refresh_hero(true, true)
        .cast_on(Ab::SOUL_RIP, tomb)
        .until_cast();
    assert_eq!(
        st.unit_view(tomb).hp,
        (dmg_hp + 4 * QUARTERS_A_PIP).min(start_hp)
    );

    // Tombstone wave interval, frenzy AS (+180 < 40% HP), and zombies die with target!
    let is_zombie = |v: &dotaoss_proto::UnitView| {
        v.team == Team::Radiant
            && v.kind != UnitKind::WardCombat
            && v.summoned_by == Some(Inflictor::Ability(Ab::UNDYING_BITE))
    };
    let zombie = st.wait_spawn(ut, "first Tombstone Zombie", is_zombie);
    st.wait_until(3.2.s(), "second Tombstone Zombie wave", |s| {
        s.find_units(ut, is_zombie).len() >= 2
    });
    st.hero(foet).set_pools(15, 100);
    st.wait_for_effect(zombie, Ef::TOMBSTONE_ZOMBIE_DEATHLUST, 3.s());
    assert_eq!(
        exact_attack_speed(st.unit_view(zombie).as_view()),
        Fixed::from_int(180)
    );
    st.hero(foet).set_pools(1, 100).damage(1000, Dk::Pure);
    st.wait_death(foet);
    st.wait_until(1.s(), "zombies die with target", |s| {
        s.find_units(ut, is_zombie).is_empty()
    });
}

#[test]
fn destroying_a_tombstone_gives_no_experience() {
    let (mut s, [und, sven]) = arena_of([me().learn(Ab::TOMBSTONE, 1), sven_at(900)]);
    s.hero(und)
        .cast_on(Ab::TOMBSTONE, arena_east(500))
        .until_cast();
    let stone = s.wait_spawn(und, "Tombstone", |u| {
        u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::WardCombat
    });
    let xp0 = s.player(sven).xp();
    s.hero(sven).attack(stone);
    s.wait_for_unit_gone(stone, 20.s());
    assert_eq!(s.player(sven).xp() - xp0, 0);
}

#[test]
fn undying_bite_shop_buy_neutral_convert_and_l15l_zombie_damage() {
    let (mut s, [u, foe]) = TestServer::arena([me().level(7).gold(2000), pudge_at(300)])
        .at_game_time(15 * 60)
        .facing_each_other()
        .passive()
        .build();
    let bite_def = dotaoss_core::ability_def(Ab::UNDYING_BITE).unwrap();
    assert!(bite_def.granted_by_shard && !bite_def.hidden);
    assert!(!s.view(u).ability_bar().contains(&Ab::UNDYING_BITE));
    let fountain = dotaoss_core::fountain_landing_aim(
        dotaoss_core::map_of(dotaoss_core::DOTA_ID),
        Team::Radiant,
    );
    s.hero(u)
        .at(fountain)
        .buy("item_aghanims_shard")
        .at(ARENA_WEST)
        .face_toward(foe);
    assert_eq!(s.view(u).ability_level(Ab::UNDYING_BITE), Some(1));
    assert!(s.view(u).ability_bar().contains(&Ab::UNDYING_BITE));

    // Neutral conversion: executes non-ancient neutral and spawns zombie!
    let khan = s.spawn_demo_neutral_at(u, NeutralKind::CentaurKhan, arena_east(200));
    assert!(s.unit_view(khan).hp > 600);
    s.hero(u).cast_on(Ab::UNDYING_BITE, khan).until_cast();
    s.wait_gone(khan);
    assert!(s.view_of(u).units().any(|unit| {
        unit.owner == Some(SlotId::of::<0>())
            && unit.kind != UnitKind::Hero
            && unit.kind != UnitKind::Courier
            && unit.pos.within(arena_east(200), rules::units(220))
    }));

    // Creep-converted zombies inherit L15L +20 Zombie Damage talent!
    let measure = |with_talent: bool| -> i32 {
        let rad = if with_talent {
            me().level(15).shard().talent(TalentSlot::of::<2>())
        } else {
            me().level(15).shard()
        };
        let (mut s2, [undying, _axe]) = duel(rad, axe_at(1500));
        let creep = s2.spawn_wave_creep_at(undying, true, arena_east(120));
        s2.hero(undying)
            .face_toward(creep)
            .cast_on(Ab::UNDYING_BITE, creep)
            .until_cast();
        let zombie = s2.wait_spawn(undying, "Bite converts creep to Zombie", |u| {
            u.team == Team::Radiant && u.kind == UnitKind::Summon
        });
        s2.unit_view(zombie).attack_damage
    };
    assert_eq!(measure(true) - measure(false), 20);
}
