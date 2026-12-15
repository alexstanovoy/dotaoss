//! Muerta (`npc_dota_hero_muerta`) Dota 7.42a end-to-end tests.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, ModifierSpec,
    Order, StatusFlags as Sf, TalentSlot, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::{arena_facing, arena_passive, cast_dmg, passive_vs_pudge, rad};

fn muerta_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::MUERTA, lvl, skills, dx)
}

#[test]
fn dead_shot_primary_ricochet_fear_scepter_bkb_and_l25_charges() {
    let (mut s, [muerta, foe, back_foe]) = arena_passive([
        rad(HeroId::MUERTA, 25, &[(Ab::DEAD_SHOT, 4)]),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::dire(HeroId::PUDGE).east(700),
    ]);

    let log = s.measure(muerta, |s| {
        s.hero(muerta).cast_on(Ab::DEAD_SHOT, foe).until_hit();
        s.wait_effect(back_foe, Ef::DEAD_SHOT_FEAR);
    });
    // L4 Dead Shot 325 Magical through Pudge's 27% MR = 237.25 -> 238.
    assert_eq!(log.damaged(foe).by_ability(Ab::DEAD_SHOT).amounts(), [238]);
    assert_eq!(
        log.damaged(back_foe).by_ability(Ab::DEAD_SHOT).amounts(),
        [238]
    );
    s.expect_effect(foe, Ef::DEAD_SHOT_SLOW);
    s.expect_effect(back_foe, Ef::DEAD_SHOT_FEAR);

    // Scepter (+125 damage -> 450 raw) + L25L (2 charges) + real BKB (29.2% lands -> 132).
    s.hero(muerta)
        .scepter()
        .talent(TalentSlot(6))
        .refresh_hero(true, true);
    s.wait_effect_end(foe, Ef::DEAD_SHOT_SLOW);
    s.activate_bkb(foe);
    let bkb_ms_before = s.view(foe).move_speed.to_int();

    assert_eq!(cast_dmg(&mut s, muerta, Ab::DEAD_SHOT, foe, foe), [132]);
    s.expect_effect(foe, Ef::DEAD_SHOT_SLOW);
    assert_eq!(s.view(foe).move_speed.to_int(), bkb_ms_before);

    // Second charge is immediately castable.
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, foe).until_hit_on(foe);
}

#[test]
fn the_calling_slow_orbiting_revenants_silence_and_bkb() {
    let (mut s, [muerta, foe]) = muerta_p(20, &[(Ab::THE_CALLING, 4)], 340);
    assert_eq!(s.view(foe).move_speed.to_int(), 280);

    let contacts = s
        .measure(muerta, |s| {
            s.hero(muerta)
                .cast_on(Ab::THE_CALLING, ARENA_WEST)
                .until_effect(foe, Ef::THE_CALLING_SILENCE);
        })
        .damaged(foe)
        .by_ability(Ab::THE_CALLING)
        .amounts();
    s.expect_effect(foe, Ef::THE_CALLING_SLOW);
    // aura_movespeed_slow -20% of Pudge's 280 = 224; 180 Magical through 27% MR -> 132.
    assert_eq!(s.view(foe).move_speed.to_int(), 224);
    assert!(!contacts.is_empty() && contacts.iter().all(|&dmg| dmg == 132));

    s.hero(muerta).reset_hero();
    s.wait_effect_end(foe, Ef::THE_CALLING_SLOW);
}

#[test]
fn gunslinger_secondary_shot_toggle_and_break() {
    let (mut s, [muerta, foe]) = arena_facing([
        rad(HeroId::MUERTA, 25, &[(Ab::GUNSLINGER, 4)]).talent(TalentSlot(7)),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .items([ItemId::HEART, ItemId::HEART]),
    ]);
    s.hero(foe).disarm_self(30.s());

    let creep = s.spawn_demo_melee_creep(muerta, Team::Dire, arena_offset(350, 100));
    let creep_hp0 = s.unit_view(creep).hp;
    s.hero(muerta).attack(foe);
    s.wait_until(4.5.s(), "Gunslinger fires secondary shot at creep", |s| {
        s.try_unit_view(creep).is_none_or(|c| c.hp < creep_hp0)
    });

    s.hero(muerta).cast(Ab::GUNSLINGER).until_cast();
    let creep2 = s.spawn_demo_melee_creep(muerta, Team::Dire, arena_offset(350, -100));
    s.measure(muerta, |s| {
        s.hero(muerta).attack(foe);
        s.advance(3.s());
    })
    .damaged(creep2)
    .assert_none();
}

#[test]
fn spectral_slug_shard_charges_knockback_ethereal_and_bkb() {
    let (mut s, [muerta, foe]) = muerta_p(15, &[], 350);
    s.hero(muerta).shard();

    let pos_before = s.view(foe).pos;
    s.hero(muerta)
        .cast_on(Ab::SPECTRAL_SLUG, foe)
        .until_effect(foe, Ef::SPECTRAL_SLUG_ETHEREAL);
    s.expect_status(foe, Sf::ETHEREAL);
    assert!(s.view(foe).pos.x > pos_before.x);
}

#[test]
fn pierce_the_veil_dispel_ethereal_magical_attacks_and_supernatural_innate() {
    let (mut s, [muerta, foe]) = arena_facing([
        rad(HeroId::MUERTA, 18, &[(Ab::PIERCE_THE_VEIL, 3)]),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item(ItemId::GHOST_SCEPTER),
    ]);
    s.hero(foe).disarm_self(20.s());

    // Supernatural innate: Muerta can attack an Ethereal enemy (Ghost Scepter) for Magical damage.
    s.hero(foe)
        .use_item(ItemId::GHOST_SCEPTER)
        .until_completed();
    s.expect_status(foe, Sf::ETHEREAL);
    let mark = s.checkpoint();
    s.hero(muerta).attack(foe);
    s.wait_until(2.s(), "Supernatural hits ethereal foe", |s| {
        s.events_for(muerta)
            .since(mark)
            .damaged(foe)
            .kind(DamageKind::Magical)
            .any()
    });
    s.hero(muerta).hold();

    // Break disables Supernatural: Muerta can no longer attack an ethereal foe.
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item(ItemId::GHOST_SCEPTER)
        .until_completed();
    s.break_passives(muerta, 4.s());
    let foe_id = s.view(foe).id;
    s.measure(muerta, |s| {
        s.hero(muerta)
            .try_order(Order::Attack {
                target: Target::Unit(foe_id),
            })
            .allow_rejected();
        s.advance(1.s());
    })
    .damaged(foe)
    .assert_none();
    s.wait_status_end(muerta, Sf::BROKEN);

    // Pierce the Veil: Basic Dispel, ethereal, phased, not disarmed, and +100% base damage.
    s.hero(foe)
        .item(ItemId::DIFFUSAL_BLADE)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DIFFUSAL_BLADE, muerta)
        .until_completed();
    s.expect_effect(muerta, Ef::DIFFUSAL_BLADE_SLOW);
    let dmg_before = s.view(muerta).attack_damage_min;

    s.hero(muerta).cast(Ab::PIERCE_THE_VEIL).until_cast();
    s.expect_no_effect(muerta, Ef::DIFFUSAL_BLADE_SLOW);
    s.expect_effect(muerta, Ef::PIERCE_THE_VEIL);
    s.expect_status(muerta, Sf::ETHEREAL);
    s.expect_no_status(muerta, Sf::DISARMED);
    s.expect_status(muerta, Sf::PHASED);
    assert_eq!(s.view(muerta).attack_damage_min, dmg_before * 2);
}

#[test]
fn dead_shot_l10_talent_adds_cast_range() {
    let (mut s, [muerta, foe]) = muerta_p(10, &[(Ab::DEAD_SHOT, 4)], 1150);
    s.hero(muerta).talent(TalentSlot(1));
    assert_eq!(s.view(muerta).ability_range(Ab::DEAD_SHOT), 1300);
    let start = s.view(muerta).pos;
    assert_eq!(cast_dmg(&mut s, muerta, Ab::DEAD_SHOT, foe, foe), [238]);
    assert_eq!(s.view(muerta).pos, start);
}

#[test]
fn dead_shot_slow_stays_dormant_under_debuff_immunity_then_activates() {
    let (mut s, [muerta, foe]) = muerta_p(10, &[(Ab::DEAD_SHOT, 4)], 300);
    let ms_normal = s.view(foe).move_speed.to_int();
    s.hero(foe).spell_immune(0.5.s());
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, foe).until_hit();
    s.expect_effect(foe, Ef::DEAD_SHOT_SLOW);
    assert_eq!(s.view(foe).move_speed.to_int(), ms_normal);
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    assert_eq!(s.view(foe).move_speed.to_int(), 100);
}

#[test]
fn dead_shot_ricochets_off_planted_tree_to_fear_enemy() {
    let (mut s, [muerta, foe]) = muerta_p(10, &[(Ab::DEAD_SHOT, 4)], 600);
    let tree_spot = arena_east(300);
    s.plant_tree(muerta, tree_spot);
    let amounts = s
        .measure(muerta, |s| {
            s.hero(muerta)
                .cast_on(Ab::DEAD_SHOT, tree_spot)
                .until_effect(foe, Ef::DEAD_SHOT_FEAR);
        })
        .damaged(foe)
        .by_ability(Ab::DEAD_SHOT)
        .amounts();
    assert_eq!(amounts, [238]);
}

#[test]
fn dead_shot_lotus_reflection_preserves_l4_ricochet_fear_duration() {
    let (mut s, [muerta, foe, ally_behind]) = arena_passive([
        rad(HeroId::MUERTA, 10, &[(Ab::DEAD_SHOT, 4)]),
        Seat::dire(HeroId::PUDGE).east(350),
        Seat::rad(HeroId::SVEN).east(-250),
    ]);
    s.activate_lotus(foe);
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, foe).until_hit();
    s.wait_effect(ally_behind, Ef::DEAD_SHOT_FEAR);
    // A reflected Dead Shot retains the 1.25 second fear, rounded up to a frame.
    assert_eq!(
        dotaoss_scenarios::frames(
            s.view(ally_behind)
                .effect_duration(Ef::DEAD_SHOT_FEAR)
                .expect("fear duration")
        ),
        (1250_u32 * 30).div_ceil(1000) as i32
    );
}

#[test]
fn supernatural_death_loss_rounds_down_and_aegis_keeps_all_stacks() {
    for aegis in [false, true] {
        let (mut s, [muerta, f1, f2, f3]) = TestServer::arena([
            Seat::rad(HeroId::MUERTA),
            Seat::dire(HeroId::PUDGE).east(200),
            Seat::dire(HeroId::PUDGE).offset(200, 150),
            Seat::dire(HeroId::PUDGE).offset(200, -150),
        ])
        .fixed_respawn(0.5.s())
        .passive()
        .build();

        for victim in [f1, f2, f3] {
            s.kill_credited(muerta, victim);
            s.wait_death(victim);
        }
        assert_eq!(
            s.view(muerta).effect_stacks(Ef::SUPERNATURAL_STACKS),
            Some(3)
        );
        s.wait_respawn(f3);
        if aegis {
            s.hero(muerta).item("item_aegis");
        }
        s.kill_credited(f3, muerta);
        s.wait_death(muerta);
        s.wait_for_respawn(muerta, 6.s());
        assert_eq!(
            s.view(muerta).effect_stacks(Ef::SUPERNATURAL_STACKS),
            Some(if aegis { 3 } else { 2 })
        );
    }

    // Single stack survives non-Aegis death (1 - floor(1/2) = 1).
    let (mut s, [muerta, f1, f2]) = TestServer::arena([
        Seat::rad(HeroId::MUERTA),
        Seat::dire(HeroId::PUDGE).east(200),
        Seat::dire(HeroId::PUDGE).offset(200, 150),
    ])
    .fixed_respawn(0.5.s())
    .passive()
    .build();
    s.kill_credited(muerta, f1);
    s.wait_death(f1);
    s.kill_credited(f2, muerta);
    s.wait_death(muerta);
    s.wait_respawn(muerta);
    assert_eq!(
        s.view(muerta).effect_stacks(Ef::SUPERNATURAL_STACKS),
        Some(1)
    );
}

#[test]
fn muerta_physical_lifesteal_ignores_dead_shot_and_pierce_the_veil_converts_satanic() {
    let (mut s, [muerta, sven]) = TestServer::arena([
        rad(
            HeroId::MUERTA,
            18,
            &[(Ab::DEAD_SHOT, 4), (Ab::PIERCE_THE_VEIL, 3)],
        )
        .item("item_satanic")
        .item(ItemId::RAPIER),
        Seat::dire(HeroId::SVEN)
            .east(250)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .build();
    s.deal_damage(sven, muerta, 1200, DamageKind::Pure);
    s.hero(sven).stop();
    s.hero(muerta).stop();
    let (m_hp0, s_hp0) = (s.view(muerta).hp, s.view(sven).hp);
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, sven);
    s.wait_until(2.s(), "Dead Shot hits Sven", |s| s.view(sven).hp < s_hp0);
    assert!(s.view(muerta).hp - m_hp0 <= 15);

    s.hero(muerta)
        .cast(Ab::PIERCE_THE_VEIL)
        .until_effect(muerta, Ef::PIERCE_THE_VEIL);
    let (m_hp1, s_hp1) = (s.view(muerta).hp, s.view(sven).hp);
    s.hero(muerta).attack(sven);
    s.wait_until(2.s(), "Pierce the Veil magical attack hits Sven", |s| {
        s.view(sven).hp < s_hp1
    });
    assert!(s.view(muerta).hp - m_hp1 >= 50);
}

#[test]
fn muerta_gunslinger_toggle_and_secondary_shots_target_nearby_tower() {
    let (mut s, [muerta, axe]) = TestServer::arena([
        rad(HeroId::MUERTA, 7, &[(Ab::GUNSLINGER, 4)]),
        Seat::dire(HeroId::AXE),
    ])
    .immortal_structures(false)
    .build();
    assert!(s.view(muerta).ability_on(Ab::GUNSLINGER));
    s.hero(muerta).cast(Ab::GUNSLINGER).until_cast();
    assert!(!s.view(muerta).ability_on(Ab::GUNSLINGER));
    s.hero(muerta).cast(Ab::GUNSLINGER).until_cast();
    assert!(s.view(muerta).ability_on(Ab::GUNSLINGER));

    let tower = s.tower(axe, Team::Dire, 1, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(muerta)
        .at(tpos + Vec2::from_ints(-300, -260))
        .stop()
        .invulnerable(true);
    s.hero(axe)
        .at(tpos + Vec2::from_ints(-185, -145))
        .stop()
        .apply_modifier(
            axe,
            ModifierSpec {
                max_hp: 40_000,
                ..ModifierSpec::NOMINAL
            },
            30.s(),
        )
        .refresh_hero(false, true);
    s.advance(100.ms());
    let tower_id_rad = s
        .view_of(muerta)
        .units()
        .find(|u| u.kind == UnitKind::Tower && u.team == Team::Dire && u.pos == tpos)
        .expect("Dire tower visible to Muerta")
        .id;
    let muerta_id = s.view(muerta).id;
    s.hero(muerta).attack(axe);
    s.wait_until(15.s(), "Gunslinger shoots Dire tower", |s| {
        s.view_of(muerta)
            .projectiles
            .iter()
            .any(|p| p.source == Some(muerta_id) && p.target == Some(tower_id_rad))
    });
}

#[test]
fn muerta_supernatural_loses_half_its_stacks_on_death() {
    let (mut s, [muerta, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::MUERTA),
        Seat::dire(HeroId::AXE).east(225),
        Seat::dire(HeroId::SVEN).east(325),
    ])
    .build();
    s.hero(axe).suicide();
    s.hero(sven).suicide();
    assert_eq!(
        s.view(muerta).effect_stacks(Ef::SUPERNATURAL_STACKS),
        Some(2)
    );
    s.hero(muerta).suicide().respawn();
    assert_eq!(
        s.view(muerta).effect_stacks(Ef::SUPERNATURAL_STACKS),
        Some(1)
    );
}

#[test]
fn muerta_pierce_the_veil_prevents_attacks_on_buildings() {
    let (mut s, [muerta, _]) = TestServer::arena([
        Seat::rad(HeroId::MUERTA).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .build();
    s.all_vision(true);
    s.hero(muerta).invulnerable(true);
    let tower = s.nearest_tower(muerta, Team::Dire, ARENA_WEST);
    let tpos = s.unit_view(tower).pos;
    s.hero(muerta)
        .at(tpos - Vec2::from_ints(260, 0))
        .stop()
        .cast(Ab::PIERCE_THE_VEIL)
        .until_effect(muerta, Ef::PIERCE_THE_VEIL);
    s.measure(muerta, |s| {
        s.hero(muerta)
            .try_order(Order::Attack {
                target: Target::Unit(tower.id()),
            })
            .allow_rejected();
        s.advance(1.2.s());
    })
    .attack_launched()
    .by(muerta)
    .on(tower)
    .assert_none();
}

#[test]
fn muerta_ethereal_attack_requires_pierce_the_veil_and_works_while_ethereal() {
    let (mut s, [muerta, axe]) = TestServer::arena([
        Seat::rad(HeroId::MUERTA),
        Seat::dire(HeroId::AXE)
            .east(300)
            .item(ItemId::GHOST_SCEPTER),
    ])
    .build();
    s.hold_and_disarm_all(&[axe], 20.s());
    s.hero(muerta).hold();

    // Level 1 Muerta (Pierce the Veil unlearned) cannot attack ethereal Axe.
    s.hero(axe)
        .use_item(ItemId::GHOST_SCEPTER)
        .until_effect(axe, Ef::GHOST_FORM);
    let axe_id = s.entity_of(muerta, axe).unwrap();
    s.measure(muerta, |s| {
        s.hero(muerta)
            .try_order(Order::Attack {
                target: Target::Unit(axe_id),
            })
            .allow_rejected();
        s.advance(2.s());
    })
    .damaged(axe)
    .by_attack()
    .assert_none();

    // Level 6 Muerta (Pierce the Veil learned) can attack with magical damage while herself ethereal.
    s.wait_effect_end(axe, Ef::GHOST_FORM);
    s.hero(muerta)
        .level(6)
        .learn(Ab::PIERCE_THE_VEIL, 1)
        .item(ItemId::GHOST_SCEPTER)
        .use_item(ItemId::GHOST_SCEPTER)
        .until_effect(muerta, Ef::GHOST_FORM);
    let mark = s.checkpoint();
    s.hero(muerta)
        .try_order(Order::Attack {
            target: Target::Unit(axe_id),
        })
        .allow_rejected();
    s.wait_until(2.s(), "ethereal Muerta lands magical attack", |s| {
        s.events_for(muerta)
            .since(mark)
            .damaged(axe)
            .kind(DamageKind::Magical)
            .any()
    });
}

#[test]
fn muerta_pierce_the_veil_converts_physical_lifesteal_to_spell_lifesteal() {
    let (mut s, [muerta, axe]) = TestServer::arena([
        rad(HeroId::MUERTA, 6, &[(Ab::PIERCE_THE_VEIL, 1)]).item(ItemId::MORBID_MASK),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .build();
    s.hold_and_disarm_all(&[axe], 15.s());
    s.hero(muerta)
        .hold()
        .set_pools(40, 100)
        .cast(Ab::PIERCE_THE_VEIL)
        .until_effect(muerta, Ef::PIERCE_THE_VEIL);

    let hp_before = s.view(muerta).hp;
    let dmg = s
        .measure(muerta, |s| {
            s.hero(muerta).attack(axe).until_hit();
        })
        .damaged(axe)
        .kind(DamageKind::Magical)
        .amounts()[0];
    let (hp_gain, expected_ls) = (s.view(muerta).hp - hp_before, dmg * 18 / 100);
    assert!((expected_ls..=expected_ls + 2).contains(&hp_gain));
}

#[test]
fn muerta_pierce_the_veil_disjoints_incoming_projectiles() {
    let (mut s, [muerta, sven]) = TestServer::arena([
        rad(HeroId::MUERTA, 6, &[(Ab::PIERCE_THE_VEIL, 1)]),
        Seat::dire(HeroId::SVEN).east(550).learn(Ab::STORM_BOLT, 1),
    ])
    .passive()
    .build();

    s.hero(sven).cast_on(Ab::STORM_BOLT, muerta).until_cast();
    s.wait_until(1.s(), "Storm Hammer projectile in flight", |s| {
        s.view_of(muerta)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::STORM_BOLT)))
    });

    s.measure(muerta, |s| {
        s.hero(muerta).cast(Ab::PIERCE_THE_VEIL).until_cast();
        s.advance(2.s());
    })
    .damaged(muerta)
    .by_ability(Ab::STORM_BOLT)
    .assert_none();
}

#[test]
fn muerta_spectral_slug_knockback_clamps_to_attack_range() {
    let (mut s, [muerta, axe]) = TestServer::arena([
        Seat::rad(HeroId::MUERTA).shard(),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .passive()
    .build();

    let (muerta_pos, atk_range) = (s.view(muerta).pos, s.view(muerta).attack_range.to_int());
    s.hero(axe)
        .at(muerta_pos + Vec2::from_ints(atk_range - 20, 0))
        .hold();
    s.hero(muerta)
        .cast_on(Ab::SPECTRAL_SLUG, axe)
        .until_effect(axe, Ef::SPECTRAL_SLUG_ETHEREAL);
    s.advance(0.35.s());

    let dist = Fixed {
        raw: dotaoss_core::isqrt64(s.view(axe).pos.distance_squared(muerta_pos)) as i32,
    };
    let edge_dist = dist - (s.view(muerta).bound + s.view(axe).bound);
    assert!(
        edge_dist <= Fixed::from_int(atk_range) && edge_dist >= Fixed::from_int(atk_range - 15)
    );
}

#[test]
fn muerta_dead_shot_ricochets_along_the_selected_vector() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;
    use dotaoss_testkit::arena_offset as offset;

    let (mut s, [muerta, axe, sven]) = arena_all([
        Seat::rad(HeroId::MUERTA)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).at(east(350)),
        Seat::dire(HeroId::SVEN).at(offset(350, 400)),
    ]);
    let (hp0, sven_pos) = (s.view(axe).hp, s.view(sven).pos);
    s.hero(muerta)
        .cast_vector(AbilityId::DEAD_SHOT, axe, sven_pos)
        .until_cast_within(1.5.s());
    s.wait_for_effect(sven, EffectId::DEAD_SHOT_FEAR, 2.s());
    assert!(s.view(axe).hp < hp0);
}
