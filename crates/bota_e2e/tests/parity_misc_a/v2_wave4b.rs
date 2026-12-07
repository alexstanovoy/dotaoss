//! Migrated black-box causal E2E tests for `parity_v2_wave4b` (31 behavioral witnesses).

use bota_core::{NeutralKind, effect_def, item_by_key, rules};
use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, ItemSlot, ModifierSpec, Order, SlotId, StatusFlags, Target, UnitKind, Vec2,
};
use bota_testkit::{
    ScenarioBuilder, SeatSpec, arena_east, assert_duration_approx, master_key_for_neutral, ms, secs,
};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

fn effect_by_key(key: &str) -> Ef {
    bota_core::EFFECTS
        .iter()
        .find(|d| d.key == key)
        .unwrap_or_else(|| panic!("unknown effect key: {key}"))
        .id
}

#[test]
fn w4b_conjurers_catalyst_eldwurms_edda_foragers_kit_and_magnus_shockwave() {
    // 1. Conjurer's Catalyst does not pool spell damage across different enemies (<150 each).
    let catalyst = item_by_key("item_conjurers_catalyst").expect("catalyst");
    let cat_key = master_key_for_neutral(0, HeroId::ZEUS, 7, 4, catalyst, None, false);
    let (mut s, [zeus, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .master_key(cat_key)
        .seats([
            SeatSpec::radiant(HeroId::ZEUS)
                .at(ARENA)
                .learn(Ab::LIGHTNING_BOLT, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(400)),
        ])
        .build();
    s.hero(zeus).craft_neutral_item(4, catalyst, None, false);
    let m = s.checkpoint();
    s.hero(zeus).cast_on(Ab::LIGHTNING_BOLT, axe).until_cast();
    s.advance(ms(600));
    s.hero(zeus).refresh_hero(true, true);
    s.hero(zeus).cast_on(Ab::LIGHTNING_BOLT, sven).until_cast();
    s.advance(ms(600));
    let bolts: Vec<i32> = s
        .events_for(zeus)
        .since(m)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(Ab::LIGHTNING_BOLT)),
                amount,
                ..
            } => Some(amount),
            _ => None,
        })
        .collect();
    assert!(
        matches!(bolts.as_slice(), [a, b] if *a < 150 && *b < 150 && a + b >= 150),
        "each bolt is sub-threshold individually: {bolts:?}"
    );
    let procs = s
        .events_for(zeus)
        .since(m)
        .all()
        .filter(|e| matches!(e.kind, EventKind::Damaged { inflictor: Some(Inflictor::Item(it)), .. } if it == catalyst))
        .count();
    assert_eq!(
        procs, 0,
        "Conjurer's Catalyst does not pool damage across enemies"
    );

    // 2. Conjurer's Catalyst uses 20 base creep-tier damage when a lane creep overheats.
    let cat_lina = master_key_for_neutral(0, HeroId::LINA, 7, 4, catalyst, None, false);
    let (mut sc, [lina, axec]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .master_key(cat_lina)
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA)
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
        ])
        .build();
    sc.hero(lina).craft_neutral_item(4, catalyst, None, false);
    let creeps = sc.spawn_wave_creeps_at(lina, true, ARENA + Vec2::from_ints(250, 110));
    let melee = creeps
        .into_iter()
        .find(|&c| sc.unit_view(c).kind == UnitKind::CreepMelee)
        .expect("Dire melee creep");
    let mc = sc.checkpoint();
    sc.hero(lina).use_item_on(ItemId::DAGON, melee).until_cast();
    sc.advance(ms(400));
    let cat_dmg = sc
        .events_for(axec)
        .since(mc)
        .damaged(axec)
        .by(Inflictor::Item(catalyst))
        .total();
    assert!(
        cat_dmg > 0 && cat_dmg <= 40,
        "creep overload uses 20 base dmg per trigger (got {cat_dmg})"
    );

    // 3. Winter Wyvern Eldwurm's Edda includes learned Attribute Bonus ranks in base INT (+25%).
    let (mut se, [ww, _axee]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN).at(ARENA).level(17),
            SeatSpec::dire(HeroId::AXE).at(arena_east(800)),
        ])
        .build();
    let int0 = se.view(ww).attributes.intelligence;
    for _ in 0..4 {
        se.step_issued(
            ww,
            &[bota_client_core::IssuedOrder::hero(
                Order::LearnAttributeBonus,
            )],
        );
    }
    let before_edda = se.view(ww).attributes.intelligence;
    assert_eq!(before_edda - int0, Fixed::from_int(8));
    se.hero(ww).learn_ability_order(Ab::ARCTIC_BURN);
    se.start_game();
    se.set_game_time(601);
    se.advance(ms(50));
    se.hero(ww).consume_edda(Ab::ARCTIC_BURN);
    assert_eq!(se.view(ww).ability(Ab::ARCTIC_BURN).level, Some(2));
    assert_eq!(
        (se.view(ww).attributes.intelligence - before_edda).to_int(),
        before_edda.to_int() / 4,
        "Edda includes Attribute Bonus in base INT"
    );

    // 4. Forager's Kit grants neither gold nor cooldown without a nearby tree.
    let kit = item_by_key("item_foragers_kit").expect("foragers_kit");
    let kit_key = master_key_for_neutral(0, HeroId::LINA, 7, 1, kit, None, false);
    let (mut sf, [linaf, _axef]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .neutral_items(true)
        .with_replay_parity()
        .master_key(kit_key)
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let trees = sf.map_trees().to_vec();
    let open = (7500..=10000)
        .step_by(250)
        .flat_map(|x| {
            (4750..=8000)
                .step_by(250)
                .map(move |y| Vec2::from_ints(x, y))
        })
        .find(|&p| trees.iter().all(|&t| !t.within(p, rules::units(320))))
        .expect("open spot without trees");
    sf.hero(linaf)
        .at(open)
        .stop()
        .craft_neutral_item(1, kit, None, false);
    let gold0 = sf.player(linaf).gold.unwrap();
    let out_kit = sf.issue(
        linaf,
        bota_client_core::IssuedOrder::hero(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        }),
    );
    let _ = sf.step_orders_raw(&[&[out_kit], &[]]);
    sf.advance(ms(100));
    assert_eq!(sf.player(linaf).gold.unwrap() - gold0, 0);
    assert_eq!(sf.view(linaf).item_cooldown(kit), ms(0));

    // 5. Magnus L25 Shockwave +200 return distance talent does not extend outgoing reach.
    let (mut sm, [magnus, axem]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MAGNATAUR)
                .at(ARENA)
                .level(25)
                .max_abilities()
                .talent(bota_proto::TalentSlot(7)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1510)),
        ])
        .build();
    let mm = sm.checkpoint();
    sm.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(800))
        .until_cast();
    sm.advance(secs(1.2));
    assert!(
        !sm.events_for(magnus)
            .since(mm)
            .damaged(axem)
            .by(Inflictor::Ability(Ab::SHOCKWAVE))
            .any(),
        "+200 return distance must not extend outgoing Shockwave"
    );
}

#[test]
fn w4b_morphling_scepter_sf_requiem_nyx_scarab_and_primal_rock_throw() {
    // 1. Morphling Scepter echoes a copied unit-target spell (Storm Hammer = 3 hits).
    let (mut sm, [morph, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .item("item_ultimate_scepter"),
            SeatSpec::dire(HeroId::SVEN)
                .at(arena_east(400))
                .level(18)
                .max_abilities(),
        ])
        .build();
    sm.hero(morph)
        .cast_on(Ab::MORPH, sven)
        .until_effect(morph, Ef::MORPH);
    let mm = sm.checkpoint();
    sm.hero(morph).cast_on(Ab::STORM_BOLT, sven).until_cast();
    sm.advance(secs(2.2));
    assert_eq!(
        sm.events_for(sven)
            .since(mm)
            .damaged(sven)
            .by(Inflictor::Ability(Ab::STORM_BOLT))
            .count(),
        3,
        "copied Storm Hammer lands with two Scepter echoes"
    );

    // 2. Shadow Fiend first R1 Requiem line applies 1.2s base fear duration.
    let (mut ssf, [sf, axesf]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA)
                .level(6)
                .learn(Ab::RAZE_MID, 1)
                .learn(Ab::REQUIEM, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(625)),
        ])
        .build();
    let golem = ssf.spawn_demo_neutral_at(sf, NeutralKind::RockGolem, arena_east(100));
    let hp = ssf.unit_view(golem).hp;
    ssf.unit(golem).damage((hp - 1) as u16, DamageKind::Pure);
    ssf.hero(sf).attack(golem);
    ssf.wait_for_unit_gone(golem, secs(4.0));
    ssf.hero(sf).stop().cast(Ab::REQUIEM).until_cast();
    let fear_id = effect_by_key("modifier_nevermore_requiem_fear");
    ssf.wait_for_effect(axesf, fear_id, secs(3.5));
    assert_duration_approx(
        ssf.view(axesf)
            .effect_duration(fear_id)
            .expect("fear total"),
        secs(1.2),
        ms(40),
        "first R1 Requiem line applies 1.2s fear",
    );

    // 3. Nyx Scarab Metabolism breaks when hit by an enemy lane creep.
    let (mut sn, [nyx, _axen]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::NYX_ASSASSIN).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let scarab_id = effect_by_key("modifier_nyx_assassin_scarab_metabolism");
    sn.wait_for_effect(nyx, scarab_id, secs(5.0));
    sn.create_creeps(nyx, true, arena_east(110));
    sn.wait_for_effect_end(nyx, scarab_id, secs(4.0));

    // 4. Primal Beast Rock Throw forward fragment hits Axe 525u past impact.
    let (mut sp, [pb, centaur, axep]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PRIMAL_BEAST).at(ARENA).shard(),
            SeatSpec::dire(HeroId::CENTAUR).at(arena_east(700)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1225)),
        ])
        .build();
    let impact = sp.view(centaur).pos;
    sp.hero(axep).at(impact + Vec2::from_ints(525, 0)).stop();
    let mp = sp.checkpoint();
    sp.hero(pb).cast_on(Ab::ROCK_THROW, impact).until_cast();
    sp.advance(secs(3.0));
    assert!(
        sp.events_for(centaur)
            .since(mp)
            .damaged(centaur)
            .by(Inflictor::Ability(Ab::ROCK_THROW))
            .any()
    );
    assert!(
        sp.events_for(axep)
            .since(mp)
            .damaged(axep)
            .by(Inflictor::Ability(Ab::ROCK_THROW))
            .any()
    );
}

#[test]
fn w4b_red_ledger_ringmaster_rubick_shadow_shaman_silencer_and_snapfire() {
    // 1 & 2. Red Ledger lists 2 enemies (50g each) and auto-renews when exhausted.
    let ledger_id = item_by_key("item_red_ledger").expect("red_ledger");
    let lkey = master_key_for_neutral(0, HeroId::LINA, 7, 1, ledger_id, None, false);
    let run_ledger = |enemies: &[HeroId], use_ledger: bool| {
        let mut specs = vec![
            SeatSpec::radiant(HeroId::LINA)
                .at(arena_east(-150))
                .level(6)
                .learn(Ab::LAGUNA_BLADE, 1),
        ];
        let offsets = [arena_east(130), ARENA + Vec2::from_ints(130, 130)];
        for (i, &h) in enemies.iter().enumerate() {
            specs.push(SeatSpec::dire(h).at(offsets[i]));
        }
        let (mut s, seats) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .neutral_items(true)
            .master_key(lkey)
            .seats_vec(specs)
            .build();
        let lina = seats[0];
        if use_ledger {
            s.hero(lina).craft_neutral_item(1, ledger_id, None, false);
            s.hero(lina).use_neutral().until_cast();
        } else {
            // Match the post-horn passive gold phase started by craft_neutral_item.
            s.start_game();
            s.advance(ms(200));
        }
        (s, seats)
    };
    let exec_laguna = |s: &mut bota_testkit::TestServer,
                       seats: &[bota_testkit::SeatHandle],
                       victim_idx: usize|
     -> i32 {
        let lina = seats[0];
        let victim = seats[victim_idx];
        s.hero(lina).refresh_hero(true, true);
        s.hero(victim).set_pools(1, 100);
        let gold0 = s.player(lina).gold.unwrap();
        let m = s.checkpoint();
        let v_id = s.seen_hero(lina, victim).id;
        s.hero(lina).cast_on(Ab::LAGUNA_BLADE, victim).until_cast();
        s.wait_until(secs(1.2), "Laguna kills victim", |s| {
            s.player(victim).respawn_left > 0
        });
        let bounty = s
            .events_for(lina)
            .since(m)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Died { unit, bounty, .. } if unit == v_id => bounty,
                _ => None,
            })
            .expect("kill bounty");
        s.player(lina).gold.unwrap() - gold0 - bounty
    };
    {
        let enemies = [HeroId::AXE, HeroId::JUGGERNAUT];
        let (mut plain, p_seats) = run_ledger(&enemies, false);
        let (mut ledger, l_seats) = run_ledger(&enemies, true);
        let r0 = exec_laguna(&mut ledger, &l_seats, 1) - exec_laguna(&mut plain, &p_seats, 1);
        let r1 = exec_laguna(&mut ledger, &l_seats, 2) - exec_laguna(&mut plain, &p_seats, 2);
        assert_eq!(
            [r0, r1],
            [50, 50],
            "Red Ledger pays 50g for each of two targets"
        );
    }
    {
        let enemies = [HeroId::AXE];
        let (mut plain, p_seats) = run_ledger(&enemies, false);
        let (mut ledger, l_seats) = run_ledger(&enemies, true);
        assert_eq!(
            exec_laguna(&mut ledger, &l_seats, 1) - exec_laguna(&mut plain, &p_seats, 1),
            50
        );
        for (battle, seats) in [(&mut plain, &p_seats), (&mut ledger, &l_seats)] {
            let v = seats[1];
            battle.hero(v).respawn().at(arena_east(130)).stop();
        }
        assert_eq!(
            exec_laguna(&mut ledger, &l_seats, 1) - exec_laguna(&mut plain, &p_seats, 1),
            50,
            "Red Ledger auto-renews exhausted list"
        );
    }

    // 3. Ringmaster L4 Tame the Beasts full channel deals 4 * 125 = 500 base dmg (~366 after Axe MR).
    {
        let (mut s, [rm, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::RINGMASTER)
                    .at(ARENA)
                    .level(7)
                    .learn(Ab::TAME_THE_BEASTS, 4),
                SeatSpec::dire(HeroId::AXE).at(arena_east(260)),
            ])
            .build();
        let m = s.checkpoint();
        s.hero(rm)
            .cast_on(Ab::TAME_THE_BEASTS, arena_east(260))
            .until_cast();
        s.advance(secs(2.0));
        let dmg = s
            .events_for(rm)
            .since(m)
            .damaged(axe)
            .by(Inflictor::Ability(Ab::TAME_THE_BEASTS))
            .total();
        assert!(
            dmg >= 360,
            "L4 full-channel Tame deals 4*125 raw (~366 post-MR), got {dmg}"
        );
    }

    // 4. Rubick Spell Steal steals Pudge Rot toggle; Curiosity grants permanent stack on same-tick cast+kill.
    {
        let (mut s, [rubick, pudge]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::RUBICK)
                    .at(ARENA)
                    .level(6)
                    .learn(Ab::SPELL_STEAL, 1),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(arena_east(450))
                    .learn(Ab::ROT, 1),
            ])
            .build();
        s.hero(pudge).cast(Ab::ROT).until_effect(pudge, Ef::ROT);
        s.hero(rubick).cast_on(Ab::SPELL_STEAL, pudge).until_cast();
        s.wait_until(secs(1.5), "Rubick steals Rot", |s| {
            s.view(rubick).try_ability(Ab::ROT).is_some()
        });
    }
    {
        let (mut s, [rubick, slardar]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::RUBICK)
                    .at(ARENA)
                    .level(6)
                    .learn(Ab::FADE_BOLT, 4),
                SeatSpec::dire(HeroId::SLARDAR)
                    .at(arena_east(350))
                    .learn(Ab::GUARDIAN_SPRINT, 1),
            ])
            .build();
        s.hero(rubick)
            .control(rubick, ControlKind::Disarm, secs(30.0));
        s.hero(slardar).set_pools(1, 100);
        s.advance(ms(100));
        let stacks0 = s.view(rubick).effect_stacks(Ef::CURIOSITY).unwrap_or(0);
        s.hero(rubick).cast_on(Ab::FADE_BOLT, slardar);
        // Fade Bolt has 0.1s cast point; Guardian Sprint is instant. Cast Sprint during windup so both resolve together.
        s.advance(ms(65));
        s.hero(slardar).cast(Ab::GUARDIAN_SPRINT);
        s.wait_until(secs(0.6), "Fade Bolt kills Slardar", |s| {
            s.player(slardar).respawn_left > 0
        });
        s.advance(secs(21.0));
        let stacks1 = s.view(rubick).effect_stacks(Ef::CURIOSITY).unwrap_or(0);
        assert!(
            stacks1 > stacks0,
            "same-tick cast+kill leaves permanent Curiosity stack ({stacks0}->{stacks1})"
        );
    }

    // 5. Shadow Shaman Scepter Shackles radiates Ether Shock around shackled target; Fowl Play does NOT stop Reaper's Scythe.
    {
        let (mut s, [ss, axe, pudge, lina]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                    .at(ARENA)
                    .level(7)
                    .learn(Ab::ETHER_SHOCK, 4)
                    .learn(Ab::SHACKLES, 4)
                    .item("item_ultimate_scepter"),
                SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA + Vec2::from_ints(300, 480)),
                SeatSpec::dire(HeroId::LINA).at(ARENA + Vec2::from_ints(300, -480)),
            ])
            .build();
        let m = s.checkpoint();
        s.hero(ss).cast_on(Ab::SHACKLES, axe).until_cast();
        s.advance(secs(1.9));
        assert!(
            s.events_for(ss)
                .since(m)
                .damaged(pudge)
                .by(Inflictor::Ability(Ab::ETHER_SHOCK))
                .any()
        );
        assert!(
            s.events_for(ss)
                .since(m)
                .damaged(lina)
                .by(Inflictor::Ability(Ab::ETHER_SHOCK))
                .any()
        );
    }
    {
        let (mut s, [ss, necro]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_SHAMAN).at(ARENA),
                SeatSpec::dire(HeroId::NECROPHOS)
                    .at(arena_east(350))
                    .level(6)
                    .learn(Ab::REAPERS_SCYTHE, 1),
            ])
            .build();
        s.hero(ss).set_pools(20, 100);
        s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, ss).until_cast();
        s.advance(secs(2.6));
        assert!(
            s.player(ss).respawn_left > 0,
            "Reaper's Scythe kills through Fowl Play"
        );
    }

    // 6. Silencer Brain Drain caps at base INT - 1 (never steals Mystic Staff bonus INT).
    {
        let (mut s, [silencer, pa]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SILENCER).at(ARENA),
                SeatSpec::dire(HeroId::PHANTOM_ASSASSIN)
                    .at(arena_east(300))
                    .item("item_mystic_staff"),
            ])
            .build();
        for _ in 0..16 {
            s.hero(pa).suicide();
            s.advance(ms(100));
            s.hero(pa).respawn().at(arena_east(300)).stop();
        }
        let stolen = s
            .view(silencer)
            .effect_stacks(Ef::BRAIN_DRAIN_GAIN)
            .unwrap_or(0);
        assert!(
            stolen <= 14,
            "Brain Drain caps at 14 from L1 PA (15 base INT), got {stolen}"
        );
    }

    // 7. Snapfire point-blank Scatterblast slows attack speed 50% more (near * 2 == far * 3).
    {
        let (mut s, [snap, axe1, axe2]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SNAPFIRE)
                    .at(ARENA)
                    .level(18)
                    .max_abilities(),
                SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
                SeatSpec::dire(HeroId::AXE).at(arena_east(510)),
            ])
            .build();
        for seat in [axe1, axe2] {
            s.hero(seat).apply_modifier(
                seat,
                ModifierSpec {
                    attack_speed: 300,
                    ..ModifierSpec::NOMINAL
                },
                secs(10.0),
            );
        }
        let near0 = s.view(axe1).attack_speed;
        let far0 = s.view(axe2).attack_speed;
        s.hero(snap)
            .cast_on(Ab::SCATTERBLAST, arena_east(650))
            .until_cast();
        s.wait_for_effect(axe1, Ef::SNAPFIRE_SCATTERBLAST_SLOW, secs(1.0));
        s.wait_for_effect(axe2, Ef::SNAPFIRE_SCATTERBLAST_SLOW, secs(1.0));
        let near_slow = near0 - s.view(axe1).attack_speed;
        let far_slow = far0 - s.view(axe2).attack_speed;
        assert_eq!(near_slow * 2, far_slow * 3);
    }
}

#[test]
fn w4b_undying_bite_venge_venomancer_visage_windrunner_wd_ww_wisp_and_zeus() {
    // 1, 2 & 3. Undying Shard Bite: silence + melee conversion survive Manta basic dispel;
    //           instantly kills non-ancient Centaur Khan and spawns controllable zombie; heals for damage dealt.
    {
        let (mut s, [undying, drow]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::UNDYING)
                    .at(ARENA)
                    .level(18)
                    .max_abilities()
                    .shard(),
                SeatSpec::dire(HeroId::DROW_RANGER)
                    .at(arena_east(200))
                    .item("item_manta"),
            ])
            .build();
        let ranged = s.view(drow).attack_range;
        s.hero(undying).cast_on(Ab::UNDYING_BITE, drow).until_cast();
        assert!(
            s.view(drow).has_status(StatusFlags::SILENCED) && s.view(drow).attack_range < ranged
        );
        s.hero(drow).use_item("item_manta").until_cast();
        s.advance(ms(250));
        assert!(
            s.view(drow).has_status(StatusFlags::SILENCED) && s.view(drow).attack_range < ranged
        );
    }
    {
        let (mut s, [undying, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::UNDYING)
                    .at(ARENA)
                    .level(18)
                    .max_abilities()
                    .shard(),
                SeatSpec::dire(HeroId::AXE).at(arena_east(1500)),
            ])
            .build();
        let khan = s.spawn_demo_neutral_at(undying, NeutralKind::CentaurKhan, arena_east(200));
        assert!(s.unit_view(khan).hp > 600);
        s.hero(undying).cast_on(Ab::UNDYING_BITE, khan).until_cast();
        s.wait_for_unit_gone(khan, secs(1.2));
        assert!(s.view_of(undying).units().any(|u| {
            u.owner == Some(SlotId(0))
                && u.kind != UnitKind::Hero
                && u.kind != UnitKind::Courier
                && u.pos.within(arena_east(200), rules::units(220))
        }));
    }
    {
        let (mut s, [undying, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::UNDYING)
                    .at(ARENA)
                    .level(18)
                    .max_abilities()
                    .shard(),
                SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
            ])
            .build();
        s.hero(undying).set_pools(30, 100);
        let paid_min = bota_core::Damage::whole(250 + s.view(undying).attack_damage_min - 16)
            .mitigate(DamageKind::Physical, s.view(axe).armor, 0);
        let paid_max = bota_core::Damage::whole(250 + s.view(undying).attack_damage_max).mitigate(
            DamageKind::Physical,
            s.view(axe).armor,
            0,
        );
        let m = s.checkpoint();
        s.hero(undying).cast_on(Ab::UNDYING_BITE, axe).until_cast();
        s.advance(ms(600));
        let dmg = s
            .events_for(undying)
            .since(m)
            .damaged(axe)
            .by(Inflictor::Ability(Ab::UNDYING_BITE))
            .total();
        let healed = s.healed_on_by(undying, undying, Inflictor::Ability(Ab::UNDYING_BITE), m);
        assert!((paid_min.ceil()..=paid_max.ceil()).contains(&dmg));
        assert!((dmg - 1..=dmg).contains(&healed));
    }

    // 4. Vengeful Spirit Shard Magic Missile bounce uses Aether Lens cast range (580u).
    {
        let (mut s, [vs, axe, pudge]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::VENGEFUL_SPIRIT)
                    .at(ARENA)
                    .level(18)
                    .max_abilities()
                    .shard()
                    .item("item_aether_lens"),
                SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(780)),
            ])
            .build();
        let m = s.checkpoint();
        s.hero(vs).cast_on(Ab::MAGIC_MISSILE, axe).until_cast();
        s.advance(secs(2.0));
        assert!(
            s.events_for(vs)
                .since(m)
                .damaged(axe)
                .by(Inflictor::Ability(Ab::MAGIC_MISSILE))
                .any()
        );
        assert!(
            s.events_for(vs)
                .since(m)
                .damaged(pudge)
                .by(Inflictor::Ability(Ab::MAGIC_MISSILE))
                .any()
        );
    }

    // 5. Venomancer Poison Sting is lethal after Venomancer stops attacking.
    {
        let (mut s, [veno, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::VENOMANCER)
                    .at(ARENA)
                    .level(18)
                    .max_abilities(),
                SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
            ])
            .build();
        s.hero(veno).attack(axe);
        s.wait_for_effect(axe, Ef::VENOMANCER_POISON_STING, secs(1.5));
        s.hero(veno).at(arena_east(-1450)).stop();
        s.hero(axe).set_pools(1, 100);
        let extra = (s.view(axe).hp - 2) as u16;
        s.hero(axe).damage(extra, DamageKind::Pure);
        s.wait_until(secs(1.5), "Poison Sting finishes Axe", |s| {
            s.try_view(axe).is_none()
        });
    }

    // 6. Visage Scepter Silent as the Grave invisibility is independent for Visage and Familiars.
    {
        let (mut s, [visage, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::VISAGE)
                    .at(ARENA)
                    .level(18)
                    .max_abilities()
                    .scepter(),
                SeatSpec::dire(HeroId::AXE).at(arena_east(1600)),
            ])
            .build();
        s.hero(visage).cast(Ab::SUMMON_FAMILIARS).until_cast();
        s.advance(ms(700));
        s.hero(visage).cast(Ab::SILENT_AS_THE_GRAVE).until_cast();
        s.wait_for_status(visage, StatusFlags::INVISIBLE, secs(1.5));
        let fam = s.controlled_unit(visage, |u| {
            u.owner == Some(SlotId(0))
                && u.effects.iter().any(|e| e.id == Ef::SILENT_AS_THE_GRAVE)
                && u.kind != UnitKind::Hero
        });
        assert!(s.unit_view(fam).has_status(StatusFlags::INVISIBLE));
        s.hero(axe).at(arena_east(520)).stop();
        s.unit(fam).attack(axe);
        s.wait_until(secs(3.0), "familiar breaks its own invisibility", |s| {
            !s.unit_view(fam).has_status(StatusFlags::INVISIBLE)
        });
        assert!(
            s.view(visage).has_status(StatusFlags::INVISIBLE),
            "Visage stays invisible"
        );
    }

    // 7 & 8. Windrunner Powershot slow weakens after passing through first enemy and on partial channel.
    {
        let (mut s, [wr, a1, a2]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::WINDRUNNER)
                    .at(ARENA)
                    .level(6)
                    .max_abilities(),
                SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
                SeatSpec::dire(HeroId::AXE).at(arena_east(430)),
            ])
            .build();
        let b1 = s.view(a1).move_speed;
        let b2 = s.view(a2).move_speed;
        let aim = s.view(a2).pos;
        s.hero(wr).cast_on(Ab::POWERSHOT, aim).until_cast();
        s.wait_for_effect(a1, Ef::POWERSHOT_SLOW, secs(2.0));
        s.wait_for_effect(a2, Ef::POWERSHOT_SLOW, secs(2.0));
        let slow1 = b1 - s.view(a1).move_speed;
        let slow2 = b2 - s.view(a2).move_speed;
        assert!(slow1 > slow2 && slow2 > Fixed::ZERO);
    }
    {
        let measure_ps = |early: bool| {
            let (mut s, [wr, axe]) = ScenarioBuilder::new()
                .arena_defaults()
                .all_vision(true)
                .seats([
                    SeatSpec::radiant(HeroId::WINDRUNNER)
                        .at(ARENA)
                        .level(6)
                        .max_abilities(),
                    SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
                ])
                .build();
            let base = s.view(axe).move_speed;
            let aim = s.view(axe).pos;
            s.hero(wr).cast_on(Ab::POWERSHOT, aim);
            if early {
                s.advance(ms(500));
                s.hero(wr).stop();
            }
            s.wait_for_effect(axe, Ef::POWERSHOT_SLOW, secs(2.0));
            base - s.view(axe).move_speed
        };
        let partial = measure_ps(true);
        let full = measure_ps(false);
        assert!(partial < full && partial > Fixed::ZERO);
    }

    // 9. Witch Doctor L20 Maledict spread talent hits nearby Sven on living Axe's burst.
    {
        let (mut s, [wd, axe, sven]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                    .at(ARENA)
                    .level(20)
                    .max_abilities()
                    .talent(bota_core::Talent::MaledictSpread),
                SeatSpec::dire(HeroId::AXE)
                    .at(arena_east(250))
                    .level(21)
                    .max_abilities()
                    .item("item_vitality_booster"),
                SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8740, 5000)),
            ])
            .build();
        let center = s.view(axe).pos;
        s.hero(wd)
            .cast_on(Ab::MALEDICT, center)
            .until_effect(axe, effect_by_key("modifier_maledict"));
        assert!(!s.view(sven).has_effect(effect_by_key("modifier_maledict")));
        s.hero(axe).damage(190, DamageKind::Pure);
        let m = s.checkpoint();
        s.advance(secs(4.8));
        assert!(s.view(axe).hp > 0);
        assert!(
            s.events_for(wd)
                .since(m)
                .damaged(axe)
                .by(Inflictor::Ability(Ab::MALEDICT))
                .any()
        );
        assert!(
            s.events_for(wd)
                .since(m)
                .damaged(sven)
                .by(Inflictor::Ability(Ab::MALEDICT))
                .any()
        );
    }

    // 10. Winter's Curse dispels Ghost Scepter ethereal buff.
    {
        let (mut s, [ww, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::WINTER_WYVERN)
                    .at(ARENA)
                    .level(19)
                    .max_abilities(),
                SeatSpec::dire(HeroId::AXE)
                    .at(arena_east(250))
                    .item("item_ghost"),
            ])
            .build();
        let ghost_ef = effect_by_key("modifier_ghost_state");
        s.hero(axe)
            .use_item("item_ghost")
            .until_effect(axe, ghost_ef);
        s.hero(ww)
            .cast_on(Ab::WINTERS_CURSE, axe)
            .until_effect(axe, Ef::WINTERS_CURSE_AURA);
        assert!(
            !s.view(axe).has_effect(ghost_ef),
            "Winter's Curse dispels Ghost Scepter"
        );
    }

    // 11. Wisp Spirits retain selected orbit radius after expiry & recast (black-box inner vs default hit!).
    {
        let test_recast_orbit = |narrow_first: bool| {
            let (mut s, [io, near, far]) = ScenarioBuilder::new()
                .arena_defaults()
                .all_vision(true)
                .seats([
                    SeatSpec::radiant(HeroId::WISP)
                        .at(ARENA)
                        .level(19)
                        .max_abilities(),
                    SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
                    SeatSpec::dire(HeroId::SVEN).at(arena_east(2200)),
                ])
                .build();
            if narrow_first {
                s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
                s.advance(ms(400));
                s.hero(io).cast(Ab::WISP_SPIRITS_IN).until_cast();
                s.advance(secs(2.0));
                // Wait past 15s Spirits duration so first Spirits expire completely.
                s.advance(secs(16.0));
                s.hero(io).refresh_hero(true, true);
            }
            // Cast Spirits FIRST while enemies are far away so they settle at target orbit
            // (425u default vs 200u remembered), then move near (200u N) & far (455u S) enemies in
            // (655u apart > 360u Spirit explosion radius so hitting one cannot splash the other).
            s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
            s.advance(secs(2.5));
            let m = s.checkpoint();
            s.hero(near).at(ARENA + Vec2::from_ints(0, 200)).stop();
            s.hero(far).at(ARENA + Vec2::from_ints(0, -455)).stop();
            s.advance(secs(3.0));
            (
                s.events_for(io)
                    .since(m)
                    .damaged(near)
                    .by(Inflictor::Ability(Ab::WISP_SPIRITS))
                    .any(),
                s.events_for(io)
                    .since(m)
                    .damaged(far)
                    .by(Inflictor::Ability(Ab::WISP_SPIRITS))
                    .any(),
            )
        };
        assert_eq!(
            test_recast_orbit(false),
            (false, true),
            "default Spirits hit 455u, miss 200u"
        );
        assert_eq!(
            test_recast_orbit(true),
            (true, false),
            "recast Spirits remember narrowed 200u orbit"
        );
    }

    // 12. Zeus Nimbus strike interval is unchanged by Octarine Core.
    {
        let strikes = |with_oct: bool| {
            let (mut s, [zeus, axe]) = ScenarioBuilder::new()
                .arena_defaults()
                .all_vision(true)
                .seats([
                    SeatSpec::radiant(HeroId::ZEUS)
                        .at(ARENA)
                        .level(19)
                        .max_abilities()
                        .item("item_ultimate_scepter"),
                    SeatSpec::dire(HeroId::AXE)
                        .at(arena_east(250))
                        .level(19)
                        .max_abilities(),
                ])
                .build();
            if with_oct {
                s.hero(zeus).item("item_octarine_core");
            }
            let cloud = s
                .view(zeus)
                .abilities
                .iter()
                .find(|a| bota_core::ability_def(a.id).is_some_and(|d| d.key == "zuus_cloud"))
                .expect("zuus_cloud")
                .id;
            let m = s.checkpoint();
            s.hero(zeus).cast_on(cloud, ARENA).until_cast();
            s.advance(secs(2.2));
            s.events_for(zeus)
                .since(m)
                .damaged(axe)
                .by(Inflictor::Ability(Ab::LIGHTNING_BOLT))
                .count()
        };
        assert_eq!(strikes(false), 1);
        assert_eq!(
            strikes(true),
            1,
            "Octarine Core leaves Nimbus strike interval unchanged"
        );
    }

    // 13. Wisp Tether uses 320 base speed floor with slower Crystal Maiden and Boots.
    {
        let (mut s, [io, cm, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::WISP)
                    .at(ARENA)
                    .learn(Ab::WISP_TETHER, 1)
                    .item("item_boots"),
                SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN).at(arena_east(250)),
                SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
            ])
            .build();
        assert_eq!(s.view(io).move_speed.to_int(), 365);
        s.hero(io)
            .cast_on(Ab::WISP_TETHER, cm)
            .until_effect(cm, Ef::WISP_TETHER_HASTE);
        assert_eq!(s.view(cm).move_speed.to_int(), 296);
        assert_eq!(s.view(io).move_speed.to_int(), 320);
    }

    // Sanity check effect_def lookup used above doesn't warn unused.
    assert!(effect_def(Ef::WISP_TETHER_HASTE).is_some());
}
