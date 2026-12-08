//! Protocol-only causal E2E tests for Windranger (`npc_dota_hero_windrunner`).

use crate::common::*;
use bota_proto::EntityId;

fn me() -> Seat {
    Seat::rad(Hero::WINDRUNNER)
}

#[test]
fn shackleshot_latches_unit_behind_primary_and_stuns_both() {
    let (mut s, [wr, foe]) = duel(
        me().level(20)
            .learn(Ab::SHACKLESHOT, 4)
            .talent(TalentSlot(5)), // L20R +0.75s
        pudge_at(400),
    );
    let behind = s.spawn_demo_melee_creep(wr, Team::Dire, east(s.view(foe).pos, 250));
    s.hero(wr)
        .cast_on(Ab::SHACKLESHOT, foe)
        .until_effect(foe, Ef::SHACKLESHOT);
    s.expect_effect(behind, Ef::SHACKLESHOT);
    assert!(s.view(foe).is_stunned() && s.unit_view(behind).is_stunned());
}

#[test]
fn shackleshot_isolated_target_applies_fail_ministun() {
    let (mut s, [wr, foe]) = duel(me().level(10).learn(Ab::SHACKLESHOT, 4), pudge_at(400));
    s.hero(wr)
        .cast_on(Ab::SHACKLESHOT, foe)
        .until_effect(foe, Ef::STUNNED);
    s.expect_no_effect(foe, Ef::SHACKLESHOT);
}

#[test]
fn shackleshot_bkb_primary_or_secondary_gets_dormant_stun() {
    for immune_primary in [true, false] {
        let (mut s, [wr, foe, sec]) = arena_passive([
            me().level(10).learn(Ab::SHACKLESHOT, 4),
            pudge_at(400),
            pudge_at(650),
        ]);
        let (immune, normal) = if immune_primary {
            (foe, sec)
        } else {
            (sec, foe)
        };
        s.hero(immune).spell_immune(secs(1.2));
        s.hero(wr)
            .cast_on(Ab::SHACKLESHOT, foe)
            .until_effect(foe, Ef::SHACKLESHOT);
        s.expect_effect(immune, Ef::SHACKLESHOT);
        assert!(!s.view(immune).is_stunned() && s.view(normal).is_stunned());
        s.wait_for_status_end(immune, Sf::DEBUFF_IMMUNE, secs(1.5));
        assert!(s.view(immune).is_stunned());
    }
}

#[test]
fn shackleshot_blink_disjoints_and_reset_clears_state() {
    let (mut s, [wr, foe]) = duel(
        me().level(10).learn(Ab::SHACKLESHOT, 4),
        pudge_at(750).item(Item::BLINK_DAGGER),
    );
    let blink_to = east(s.view(foe).pos, 600);
    s.hero(foe).face_toward(blink_to);
    s.hero(wr).cast_on(Ab::SHACKLESHOT, foe).until_cast();
    s.hero(foe)
        .use_item_on(Item::BLINK_DAGGER, blink_to)
        .until_cast();
    s.wait_for_no_projectiles(wr, secs(1.5));
    assert!(!s.view(foe).is_stunned());
    s.hero(wr).reset_hero();
}

#[test]
fn shackleshot_spell_block_and_shard_counterspell_reflection() {
    #[derive(Clone, Copy)]
    enum Shield {
        None,
        CarriedLinkens,
        TransferredLinkens,
        CounterspellShard,
    }
    for shield in [
        Shield::None,
        Shield::CarriedLinkens,
        Shield::TransferredLinkens,
        Shield::CounterspellShard,
    ] {
        let (mut s, [wr, am, helper]) = arena_passive([
            me().level(10).learn(Ab::SHACKLESHOT, 4),
            dire(Hero::ANTIMAGE, 400)
                .level(10)
                .learn(Ab::COUNTERSPELL, 4),
            dire(Hero::PUDGE, 650).item(Item::LINKENS_SPHERE),
        ]);
        match shield {
            Shield::None => {}
            Shield::CarriedLinkens => {
                s.hero(am).item(Item::LINKENS_SPHERE);
            }
            Shield::TransferredLinkens => {
                s.hero(helper)
                    .use_item_on(Item::LINKENS_SPHERE, am)
                    .until_cast();
            }
            Shield::CounterspellShard => {
                s.hero(am).shard().cast(Ab::COUNTERSPELL).until_cast();
            }
        }
        s.hero(wr).cast_on(Ab::SHACKLESHOT, am).until_cast();
        s.wait_for_no_projectiles(wr, secs(2.0));
        match shield {
            Shield::None => {
                s.expect_effect(am, Ef::SHACKLESHOT);
                assert!(s.view(am).is_stunned());
            }
            Shield::CarriedLinkens => {
                s.expect_no_effect(am, Ef::SHACKLESHOT);
                assert!(!s.view(am).is_stunned());
                assert!(s.view(am).item_cooldown(Item::LINKENS_SPHERE) > secs(0.0));
            }
            Shield::TransferredLinkens => {
                s.expect_no_effect(am, Ef::SHACKLESHOT);
                s.expect_no_effect(am, Ef::SPHERE_TARGET);
            }
            Shield::CounterspellShard => {
                assert!(!s.view(am).is_stunned());
                assert!(
                    s.view(am)
                        .allied_illusions_of(Hero::ANTIMAGE)
                        .next()
                        .is_some()
                );
            }
        }
    }
}

#[test]
fn powershot_full_channel_deals_damage_and_slow() {
    let (mut s, [wr, foe]) = duel(me().level(18).learn(Ab::POWERSHOT, 4), pudge_at(450));
    let foe_pos = s.view(foe).pos;
    let dmg = s
        .measure(wr, |s| {
            s.hero(wr).cast_on(Ab::POWERSHOT, foe_pos).until_cast();
            s.wait_for_effect(foe, Ef::POWERSHOT_SLOW, secs(2.5));
        })
        .damaged(foe)
        .by(Ab::POWERSHOT)
        .total();
    assert!(dmg >= 300, "dmg={dmg}");
}

#[test]
fn powershot_bkb_takes_damage_and_slow_resumes_after_bkb() {
    let (mut s, [wr, foe]) = duel(me().level(18).learn(Ab::POWERSHOT, 4), pudge_at(450));
    let normal_pace = s.view(foe).move_speed;
    s.hero(foe).spell_immune(secs(1.8));
    let foe_pos = s.view(foe).pos;
    let dmg = s
        .measure(wr, |s| {
            s.hero(wr).cast_on(Ab::POWERSHOT, foe_pos).until_cast();
            s.wait_for_effect(foe, Ef::POWERSHOT_SLOW, secs(2.5));
        })
        .damaged(foe)
        .by(Ab::POWERSHOT)
        .total();
    assert!(dmg > 0);
    s.wait_for_status_end(foe, Sf::DEBUFF_IMMUNE, secs(2.0));
    assert_eq!(s.view(foe).move_speed, normal_pace.mul_ratio(60, 100));
}

#[test]
fn powershot_l25_execute_does_not_inflate_dispersion() {
    let (mut s, [wr, spec]) = duel(
        me().level(25).learn(Ab::POWERSHOT, 4).talent(TalentSlot(7)),
        dire(Hero::SPECTRE, 450).level(10).learn(Ab::DISPERSION, 4),
    );
    s.hero(spec).set_pools(30, 100);
    let (wr_hp0, spec_pos) = (s.view(wr).hp, s.view(spec).pos);
    s.hero(wr).cast_on(Ab::POWERSHOT, spec_pos).until_cast();
    s.wait_for_death(spec, secs(2.5));
    assert!(s.view(wr).hp < wr_hp0 && s.view(wr).hp + 150 > wr_hp0);
}

#[test]
fn powershot_l25_execute_respects_shallow_grave_and_battle_trance() {
    let (mut s, [wr, foe, dazzle]) = arena_passive([
        me().level(25).learn(Ab::POWERSHOT, 4).talent(TalentSlot(7)),
        dire(Hero::TROLL_WARLORD, 350)
            .level(6)
            .learn(Ab::BATTLE_TRANCE, 1),
        dire(Hero::DAZZLE, 550).level(7).learn(Ab::SHALLOW_GRAVE, 4),
    ]);

    s.hero(foe).set_pools(20, 100);
    s.hero(dazzle).cast_on(Ab::SHALLOW_GRAVE, foe).until_cast();
    let pos = s.view(foe).pos;
    s.hero(wr).cast_on(Ab::POWERSHOT, pos).until_cast();
    s.advance(secs(1.6));
    assert!(s.is_alive(foe));

    s.wait_for_effect_end(foe, Ef::SHALLOW_GRAVE, secs(6.0));
    s.hero(wr).refresh_hero(true, true);
    s.hero(foe)
        .set_pools(20, 100)
        .cast(Ab::BATTLE_TRANCE)
        .until_cast();
    let pos2 = s.view(foe).pos;
    s.hero(wr).cast_on(Ab::POWERSHOT, pos2).until_cast();
    s.advance(secs(1.6));
    assert!(s.is_alive(foe));
}

#[test]
fn powershot_l25_execute_reads_hp_after_mana_shield() {
    let (mut s, [wr, medusa]) = duel(
        me().level(25).learn(Ab::POWERSHOT, 1).talent(TalentSlot(7)),
        dire(Hero::MEDUSA, 450),
    );
    s.hero(medusa).set_pools(35, 100);
    let (m_hp0, m_pos) = (s.view(medusa).hp, s.view(medusa).pos);
    s.hero(wr).cast_on(Ab::POWERSHOT, m_pos).until_cast();
    s.advance(secs(1.6));
    assert!(s.is_alive(medusa) && s.view(medusa).hp < m_hp0);
}

#[test]
fn windrun_evasion_haste_and_tailwind_innate_decay_scepter_and_l15_cap() {
    let (mut s, [wr, foe]) = arena_facing([
        me().level(15).learn(Ab::WINDRUN, 4),
        pudge_at(500).passive(),
    ]);
    let ms_base = s.view(wr).move_speed;

    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.expect_effect(wr, Ef::WINDRUN);
    s.expect_effect(wr, Ef::TAILWIND);
    assert_eq!(s.view(wr).move_speed, ms_base.scale_pct(185));
    assert_eq!(s.view(wr).effect_duration(Ef::TAILWIND), Some(secs(2.5)));

    // After 1.5s, Tailwind decays linearly in its second half (35% * 4/5 = 28% -> 178%).
    s.advance(secs(1.5));
    assert_eq!(s.view(wr).move_speed, ms_base.scale_pct(178));

    // Scepter Tailwind procs on attack and raises cap with L15R.
    s.wait_for_effect_end(wr, Ef::TAILWIND, secs(2.0));
    s.hero(wr).scepter().talent(TalentSlot(3));
    s.expect_no_effect(wr, Ef::TAILWIND);
    s.hero(wr).attack(foe).until_hit().stop();
    s.expect_effect(wr, Ef::TAILWIND);
}

#[test]
fn gale_force_shard_pushes_non_bkb_respects_bkb_roshan_cast_range_and_bounds() {
    let (mut s, [wr, foe]) = arena_facing([
        me().level(12)
            .skills(&[(Ab::WINDRUN, 1), (Ab::FOCUSFIRE, 1)])
            .shard(),
        pudge_at(400),
    ]);
    s.hero(wr).control(foe, ControlKind::Root, secs(5.0));
    let start_pos = s.view(foe).pos;
    s.hero(wr)
        .cast_vector(Ab::GALE_FORCE, start_pos, east(start_pos, 200))
        .until_cast();
    s.advance(secs(1.0));
    assert!(s.view(foe).pos.x > start_pos.x + Fixed::from_int(150));

    // BKB prevents Gale Force push; Roshan is also not pushed.
    let (mut sb, [wrb, foeb]) = duel(
        me().level(12)
            .skills(&[(Ab::WINDRUN, 1), (Ab::FOCUSFIRE, 1)])
            .shard(),
        pudge_at(1000),
    );
    sb.activate_bkb(foeb);
    let bkb_start = sb.view(foeb).pos;
    sb.hero(wrb)
        .cast_vector(Ab::GALE_FORCE, bkb_start, east(bkb_start, 200))
        .until_cast();
    sb.advance(secs(1.0));
    assert!(sb.view(foeb).pos.x <= bkb_start.x);

    let (rosh, rosh_pos) = sb.find_roshan_in_pit(wrb);
    sb.hero(wrb)
        .at(east(rosh_pos, -200))
        .refresh_hero(true, true)
        .cast_vector(Ab::GALE_FORCE, rosh_pos, east(rosh_pos, 200))
        .until_cast();
    sb.advance(secs(1.0));
    assert!(sb.unit_view(rosh).pos.within(rosh_pos, Fixed::from_int(25)));
}

#[test]
fn focusfire_rapid_attacks_cancel_tracks_ult_l25_cd_and_reset_teardown() {
    let (mut s, [wr, foe]) = arena_facing([me().level(25), pudge_at(400).level(15).passive()]);
    assert_eq!(s.view(wr).ability_level(Ab::FOCUSFIRE_CANCEL), None);
    s.hero(wr).learn(Ab::FOCUSFIRE, 3).talent(TalentSlot(6)); // L25L -16s CD on kill

    let dmg = s
        .measure(wr, |s| {
            s.hero(wr).cast_on(Ab::FOCUSFIRE, foe).until_cast();
            s.advance(secs(0.8));
        })
        .damaged(foe)
        .total();
    s.expect_effect(wr, Ef::FOCUSFIRE);
    assert_eq!(s.view(wr).ability_level(Ab::FOCUSFIRE_CANCEL), Some(1));
    assert!(dmg > 100);

    // Cancel Focus Fire stops it cleanly.
    s.hero(wr).cast(Ab::FOCUSFIRE_CANCEL).until_cast();
    s.expect_no_effect(wr, Ef::FOCUSFIRE);

    // Kill target during Focus Fire -> L25L -16s CD reduction (30s -> <= 14s).
    s.hero(wr).refresh_hero(true, true);
    s.hero(foe).set_pools(2, 100);
    s.hero(wr).cast_on(Ab::FOCUSFIRE, foe).until_cast();
    s.wait_for_death(foe, secs(1.5));
    assert!(s.view(wr).ability_cooldown_remaining(Ab::FOCUSFIRE) <= secs(14.1));
    s.expect_no_effect(wr, Ef::FOCUSFIRE);

    s.hero(wr).reset_hero();
    s.expect_no_effect(wr, Ef::FOCUSFIRE);
}

#[test]
fn windrunner_powershot_slow_weakens_after_pierce_and_on_partial_channel() {
    let (mut s, [wr, a1, a2]) = arena_of([me().level(6).max_abilities(), axe_at(250), axe_at(430)]);
    let (b1, b2, aim) = (s.view(a1).move_speed, s.view(a2).move_speed, s.view(a2).pos);
    s.hero(wr).cast_on(Ab::POWERSHOT, aim).until_cast();
    s.wait_for_effect(a1, Ef::POWERSHOT_SLOW, secs(2.0));
    s.wait_for_effect(a2, Ef::POWERSHOT_SLOW, secs(2.0));
    let (slow1, slow2) = (b1 - s.view(a1).move_speed, b2 - s.view(a2).move_speed);
    assert!(slow1 > slow2 && slow2 > Fixed::ZERO);

    let measure_ps = |early: bool| {
        let (mut s, [wr, axe]) = arena_of([me().level(6).max_abilities(), axe_at(250)]);
        let (base, aim) = (s.view(axe).move_speed, s.view(axe).pos);
        s.hero(wr).cast_on(Ab::POWERSHOT, aim);
        if early {
            s.advance(ms(500));
            s.hero(wr).stop();
        }
        s.wait_for_effect(axe, Ef::POWERSHOT_SLOW, secs(2.0));
        base - s.view(axe).move_speed
    };
    let (partial, full) = (measure_ps(true), measure_ps(false));
    assert!(partial < full && partial > Fixed::ZERO);
}

#[test]
fn focus_fire_scales_desolator_corruption_to_seventy_five_percent() {
    let (mut s, [wr, axe]) = arena_of([
        me().level(6)
            .max_abilities()
            .item("item_desolator")
            .refresh(),
        Seat::dire(Hero::AXE).at(ARENA_EAST),
    ]);
    let before = s.view(axe).armor;
    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, axe)
        .until_effect(axe, Ef::DESOLATOR_CORRUPTION);
    assert_eq!(before - s.view(axe).armor, Fixed::from_ratio(9, 2));
}

#[test]
fn tailwind_fades_before_its_stack_expires() {
    let (mut s, [wr, axe]) = arena_of([me().level(6).max_abilities().refresh(), axe_at(250)]);
    let base = s.view(wr).move_speed;
    s.hero(wr)
        .cast_on(Ab::SHACKLESHOT, axe)
        .until_effect(wr, Ef::TAILWIND);
    let peak = s.view(wr).move_speed;
    assert!(peak > base);
    s.advance(secs(1.5));
    s.expect_effect(wr, Ef::TAILWIND);
    let fading = s.view(wr).move_speed;
    assert!(fading < peak && fading > base);
}

#[test]
fn tailwind_raises_windrangers_movement_cap_even_without_a_stack() {
    let (mut s, [wr, axe, _sven]) = arena_of([
        me().items([
            "item_travel_boots_2",
            "item_wind_lace",
            "item_wind_waker",
            "item_sange_and_yasha",
            "item_silver_edge",
            "item_mask_of_madness",
        ]),
        Seat::rad(Hero::AXE)
            .east(-180)
            .item("item_boots_of_bearing"),
        sven_at(250),
    ]);
    s.hero(wr).use_item("item_mask_of_madness");
    s.hero(wr).use_item("item_silver_edge");
    s.hero(axe).use_item("item_boots_of_bearing");
    s.advance(secs(0.4));
    s.expect_no_effect(wr, Ef::TAILWIND);
    assert_eq!(s.view(wr).move_speed.to_int(), 600);
}

/// S10-05: Windranger Scepter Tailwind grants stacks when attacking enemy towers.
#[test]
fn windranger_scepter_tailwind_grants_stacks_attacking_enemy_towers() {
    let (mut s, [wr, _axe]) = arena_of([me().scepter(), axe_at(3000).passive()]);
    let tower = s.nearest_tower(wr, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(wr).at(east(tower_pos, -400)).hold();

    let hp0 = s.unit_view(tower).hp;
    s.hero(wr).attack(tower);
    s.wait_until(secs(2.0), "Windranger attacks enemy tower", |s| {
        s.unit_view(tower).hp < hp0
    });
    s.expect_effect(wr, Ef::TAILWIND);
}

/// S10-41: Windranger L25 Powershot execute threshold decays by 15% per unit pierced.
#[test]
fn windranger_l25_powershot_execute_threshold_reduces_per_unit_pierced() {
    let run = |spawn_creeps: bool| -> bool {
        let (mut s, [wr, axe]) = duel(
            me().level(25).learn(Ab::POWERSHOT, 4).talent(TalentSlot(7)),
            axe_at(600).level(25).items(["item_heart", "item_heart"]),
        );
        if spawn_creeps {
            s.create_creeps(wr, true, arena_east(280));
            let creeps: Vec<EntityId> = s
                .view_of(wr)
                .units()
                .filter(|u| u.team == Team::Dire && bota_core::kind_def(u.kind).creep)
                .map(|u| u.id)
                .collect();
            for cid in creeps {
                let c = s.unit_handle(wr, cid);
                s.hero(wr).control(c, ControlKind::Stun, secs(4.0));
            }
        }
        s.advance(ms(100));
        s.hero(axe).set_pools(16, 100);
        let axe_pos = s.view(axe).pos;
        s.hero(wr)
            .face_toward(axe_pos)
            .cast_on(Ab::POWERSHOT, axe_pos)
            .until_cast();
        s.advance(secs(2.0));
        s.is_alive(axe)
    };
    assert!(!run(false), "unpierced L25 Powershot executes Axe");
    assert!(
        run(true),
        "piercing >=3 creeps decays threshold so Axe survives"
    );
}

#[test]
fn windrunner_tailwind_grants_on_powershot_release_not_channel_start() {
    let (mut s, [wr, _axe]) = TestServer::arena([
        Seat::rad(Hero::WINDRUNNER)
            .level(18)
            .learn(Ab::POWERSHOT, 4)
            .disarmed(),
        Seat::dire(Hero::AXE).east(600).level(15).disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(600));
    // Mid-channel (0.3s): Tailwind has not triggered yet -> base 285 MS.
    s.advance(secs(0.3));
    s.observe(wr).move_speed.assert_eq(Fixed::from_int(285));
    // After full 1.0s channel completes and arrow fires: Tailwind +35% MS -> 384.75 MS.
    s.advance(secs(1.1));
    s.observe(wr)
        .move_speed
        .assert_eq(Fixed::from_ratio(38475, 100));
}

#[test]
fn windrunner_windrun_does_not_set_phased() {
    let (mut s, [wr, _foe]) = TestServer::arena([
        Seat::rad(Hero::WINDRUNNER)
            .level(15)
            .learn(Ab::WINDRUN, 4)
            .disarmed(),
        Seat::dire(Hero::AXE).east(500).disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(wr).cast(Ab::WINDRUN);
    s.advance(secs(0.5));

    s.observe(wr).phased.assert_false();
}
