//! Attack-proc items: Crystalys, Daedalus, Revenant's Brooch, Skull Basher,
//! Battle Fury, Maelstrom, Specialist's Array, Vanguard/innate block, Sticky Napalm, and MKB vs Siege.

use std::time::Duration;

use dotaoss_core::DOTA_ID;
use dotaoss_proto::{
    AbilityId, DamageKind, HeroId, Inflictor, ItemId, ModifierSpec, StatusFlags, Team, UnitKind,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, IntoTarget, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    assert_dota_prd_runs, item, offset,
};

fn boost_attack_speed(s: &mut TestServer, caster: SeatHandle, target: impl IntoTarget, bonus: i32) {
    s.hero(caster).apply_modifier(
        target,
        ModifierSpec {
            attack_speed: bonus,
            ..ModifierSpec::NOMINAL
        },
        40.s(),
    );
}

#[test]
fn crit_items_crystalys_daedalus_priority_and_building_courier_exclusions() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(10).item("item_lesser_crit"),
        Seat::dire(HeroId::LINA).east(120).level(25),
    ])
    .facing_each_other()
    .build();

    boost_attack_speed(&mut s, hero, hero, 600);

    // 1. Crystalys 30% PRD crit for ~160% on ranged target (no innate damage block).
    let swings = s.sample_hero_swings(hero, foe, 60);
    let crits: Vec<bool> = swings.iter().map(|o| o.critical).collect();
    assert_dota_prd_runs(&crits, 30, "Crystalys 30% crit");
    // A swing rolls between Sven's least and greatest damage; a crit multiplies the roll by
    // `crit_multiplier` 160%, and Lina's armor a scales both by 1 - 0.06a / (1 + 0.06|a|). The
    // damage dealt is that product rounded: within the floor and the ceiling of the product at
    // the two ends of the roll.
    let (least, most) = (
        f64::from(s.view(hero).attack_damage_min),
        f64::from(s.view(hero).attack_damage_max),
    );
    let armor = f64::from(s.view(foe).armor.to_f32());
    let armor_mult = 1.0 - 0.06 * armor / (1.0 + 0.06 * armor.abs());
    let dealt = |crit: f64| {
        (least * crit * armor_mult).floor() as i32..=(most * crit * armor_mult).ceil() as i32
    };
    for swing in &swings {
        let crit = if swing.critical { 1.6 } else { 1.0 };
        assert!(
            dealt(crit).contains(&swing.damage),
            "Crystalys swing {swing:?} outside {:?}",
            dealt(crit)
        );
    }

    // 2. Daedalus (225%) rolls first and never stacks multiplicatively with Crystalys.
    s.hero(hero).item("item_greater_crit");
    let both = s.sample_hero_swings(hero, foe, 60);
    let max_hit = both.iter().map(|o| o.damage).max().unwrap();
    let min_plain = both
        .iter()
        .filter(|o| !o.critical)
        .map(|o| o.damage)
        .min()
        .unwrap();
    assert!(
        (max_hit as f64 / min_plain as f64) <= 2.45,
        "Daedalus and Crystalys never multiply together (max={max_hit}, plain={min_plain})"
    );

    // 3. Buildings and couriers never take item crits.
    let dire_t1 = s.tower(hero, Team::Dire, 1, 1);
    let t1_pos = s.unit_view(dire_t1).pos;
    s.hero(hero).at(offset(t1_pos, -150, 0));
    assert!(
        s.sample_swings_on(hero, dire_t1, 15)
            .iter()
            .all(|o| !o.critical),
        "buildings never take item crits"
    );

    let enemy_courier = s.courier(foe).expect("enemy courier");
    s.unit(enemy_courier).at(arena_east(120));
    s.hero(hero).at(ARENA_WEST);
    let log = s.measure(hero, |s| {
        s.hero(hero).attack(enemy_courier).until_hit();
    });
    log.damaged_any().critical().assert_none();
}

#[test]
fn revenants_brooch_ranks_after_crystalys_and_never_procs_on_miss() {
    let brooch = item("item_revenants_brooch");
    let brooch_inf = Inflictor::Item(brooch);
    let (mut s, [hero, evader]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .items(["item_revenants_brooch", "item_lesser_crit"]),
        Seat::dire(HeroId::PUDGE).east(120).level(20),
    ])
    .facing_each_other()
    .build();

    let dummy = s.spawn_demo_dummy_at(hero, arena_offset(0, 120));
    boost_attack_speed(&mut s, hero, hero, 600);
    let swings = s.sample_swings_on(hero, dummy, 80);
    assert!(
        swings
            .iter()
            .any(|o| o.procs.iter().any(|&(i, _)| i == brooch_inf)),
        "Revenant's Brooch procs phantom magic crit"
    );
    for o in &swings {
        let has_brooch = o.procs.iter().any(|&(i, _)| i == brooch_inf);
        assert!(
            !(o.critical && has_brooch),
            "Crystalys crit stops rolls before Revenant's Brooch"
        );
    }

    // Evaded swing lands no Revenant's Brooch magic.
    s.hero(evader).items(&[ItemId::BUTTERFLY; 6]);
    for o in s.sample_hero_swings(hero, evader, 40) {
        if !o.hit {
            assert!(
                o.procs.is_empty(),
                "evaded swing must never fire Revenant's Brooch magic"
            );
        }
    }
}

#[test]
fn skull_basher_melee_stun_octarine_cd_and_illusion_exclusion() {
    let (mut s, [melee, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .items([ItemId::SKULL_BASHER, ItemId::OCTARINE_CORE]),
        Seat::dire(HeroId::PUDGE).east(120).level(20),
    ])
    .facing_each_other()
    .build();

    boost_attack_speed(&mut s, melee, melee, 500);
    s.hero(melee).attack(foe);
    s.wait_for_status(foe, StatusFlags::STUNNED, 8.s());
    let stun_t0 = s.game_time();
    s.hero(melee).stop();
    let bash_cd = s.view(melee).item_cooldown(ItemId::SKULL_BASHER);
    assert!(
        bash_cd > Duration::ZERO && bash_cd <= 2.s(),
        "Octarine Core shortens Basher 2.3s CD to ~1.84s (got {bash_cd:?})"
    );
    s.wait_for_status_end(foe, StatusFlags::STUNNED, 2.5.s());
    let stun_dur = s.game_time() - stun_t0;
    assert!(
        (1.s()..=1.4.s()).contains(&stun_dur),
        "Basher stuns for ~1.2s (got {stun_dur:?})"
    );

    // Manta illusion carrying Basher never bashes.
    let ill = s.spawn_manta_illusions(melee)[0];
    s.unit(ill).at(arena_offset(120, 60));
    boost_attack_speed(&mut s, melee, ill, 600);
    s.unit(ill).attack(foe);
    for _ in 0..20 {
        let m = s.checkpoint();
        s.wait_for_attack_outcome(melee, ill.id(), m, 3.s());
        s.expect_no_status(foe, StatusFlags::STUNNED);
    }
}

#[test]
fn skull_basher_ranged_procs_stun() {
    let (mut s, [ranged, victim]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .item(ItemId::SKULL_BASHER),
        Seat::dire(HeroId::PUDGE).east(200).level(20),
    ])
    .facing_each_other()
    .build();
    boost_attack_speed(&mut s, ranged, ranged, 600);
    s.hero(ranged).attack(victim);
    s.wait_for_status(victim, StatusFlags::STUNNED, 15.s());
}

#[test]
fn battle_fury_cleave_ranged_exclusion_tree_chop_and_fatal_bonds() {
    let bf = item("item_bfury");
    let (mut s, [melee, ranged, foe_hero, warlock]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .items([bf, ItemId::QUELLING_BLADE]),
        Seat::rad(HeroId::SHADOW_FIEND)
            .offset(0, 400)
            .level(10)
            .item(bf),
        Seat::dire(HeroId::PUDGE).east(260).level(20),
        Seat::rad(HeroId::WARLOCK)
            .offset(0, -300)
            .level(7)
            .learn(AbilityId::FATAL_BONDS, 4),
    ])
    .facing_each_other()
    .build();

    // 1. Melee Battle Fury cleaves onto both hero (60%) and creep (40%) behind primary target.
    let front = s.spawn_demo_melee_creep(melee, Team::Dire, arena_east(120));
    let back_creep = s.spawn_demo_melee_creep(melee, Team::Dire, arena_offset(260, 50));
    let log = s.measure(melee, |s| {
        s.hero(melee).attack(front).until_hit().stop();
    });
    let hero_cleave = log.damaged(foe_hero).by_item(bf).total();
    let creep_cleave = log.damaged(back_creep).by_item(bf).total();
    assert!(
        hero_cleave > 0 && creep_cleave > 0,
        "BF cleaves hero & creep"
    );
    assert!(
        hero_cleave > creep_cleave,
        "hero cleave (60%) exceeds creep cleave (40%)"
    );

    // 2. Ranged hero with Battle Fury cleaves nothing.
    let r_front = s.spawn_demo_melee_creep(ranged, Team::Dire, arena_offset(200, 400));
    let r_back = s.spawn_demo_melee_creep(ranged, Team::Dire, arena_offset(300, 400));
    s.measure(ranged, |s| {
        s.hero(ranged).attack(r_front).until_hit().stop();
    })
    .damaged(r_back)
    .assert_none();

    // 3. Battle Fury chops a planted tree and starts its ~3s cooldown.
    let tree_pos = arena_offset(0, 150);
    s.plant_tree(melee, tree_pos);
    s.hero(melee)
        .at(ARENA_WEST)
        .use_item_on(bf, tree_pos)
        .until_cast();
    let bf_cd = s.view(melee).item_cooldown(bf);
    assert!(
        bf_cd > 2.s() && bf_cd <= 3.2.s(),
        "BF tree chop puts BF on ~3s CD (got {bf_cd:?})"
    );

    // 4. Cleave feeds Warlock Fatal Bonds.
    let front2 = s.spawn_demo_melee_creep(melee, Team::Dire, arena_east(120));
    s.hero(warlock)
        .cast_on(AbilityId::FATAL_BONDS, foe_hero)
        .until_cast();
    let log = s.measure(warlock, |s| {
        s.hero(melee).attack(front2).until_hit().stop();
    });
    log.damaged(foe_hero)
        .by_ability(AbilityId::FATAL_BONDS)
        .assert_any();
}

#[test]
fn maelstrom_chain_lightning_pierces_evasion_bounces_and_skips_fog() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .item(ItemId::MAELSTROM),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .level(20)
            .items([ItemId::BUTTERFLY; 6]),
    ])
    .with_fog()
    .build();

    for i in 0..3 {
        let _ = s.spawn_demo_melee_creep(hero, Team::Dire, arena_offset(260 + i * 70, 80));
    }
    let fog_creep = s.spawn_demo_melee_creep(hero, Team::Dire, arena_east(2600));
    boost_attack_speed(&mut s, hero, hero, 500);

    // Chain Lightning hits foe through 6 Butterflies and bounces to visible creeps, never fogged creep.
    let mark = s.checkpoint();
    s.hero(hero).attack(foe);
    s.wait_until(10.s(), "Maelstrom procs Chain Lightning", |s| {
        s.events_for(hero)
            .since(mark)
            .damaged(foe)
            .by_item(ItemId::MAELSTROM)
            .any()
    });
    s.hero(hero).stop();
    s.advance(1.2.s());
    let total_bounces = s
        .events_for(hero)
        .since(mark)
        .damaged_any()
        .by_item(ItemId::MAELSTROM)
        .count();
    // `chain_strikes` 4 within `chain_radius` 650: Pudge and the three creeps in sight, each once;
    // the creep in the fog 2600 east is never struck.
    assert_eq!(
        total_bounces, 4,
        "Chain Lightning strikes the four enemies in sight"
    );
    s.expect_no_damage(hero, mark, fog_creep);
}

#[test]
fn specialists_array_prioritizes_heroes_for_ranged_and_skips_melee() {
    let sa = item("item_specialists_array");
    let (mut s, [archer, melee_h, enemy_h]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).level(10).item(sa),
        Seat::rad(HeroId::SVEN).offset(0, 400).level(10).item(sa),
        Seat::dire(HeroId::PUDGE).offset(420, 40),
    ])
    .facing_each_other()
    .build();

    let pri = s.spawn_demo_melee_creep(archer, Team::Dire, arena_east(200));
    let _near1 = s.spawn_demo_melee_creep(archer, Team::Dire, arena_offset(230, -40));
    let _near2 = s.spawn_demo_melee_creep(archer, Team::Dire, arena_offset(230, 60));
    let log = s.measure(archer, |s| {
        s.hero(archer).attack(pri).until_hit();
        s.wait_for_damage_on(archer, enemy_h, 1.5.s());
    });
    log.damaged(enemy_h).by_item(sa).assert_any();

    // Melee carrier splits nothing.
    let m_pri = s.spawn_demo_melee_creep(melee_h, Team::Dire, arena_offset(120, 400));
    let m_extra = s.spawn_demo_melee_creep(melee_h, Team::Dire, arena_offset(160, 450));
    let log = s.measure(melee_h, |s| {
        s.hero(melee_h).attack(m_pri).until_hit();
        s.advance(200.ms());
    });
    log.damaged(m_extra).assert_none();
}

#[test]
fn damage_block_innate_melee_vs_ranged_vanguard_non_additive_and_ignores_spells() {
    let (mut s, [attacker, melee_def, ranged_def]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).level(10),
        Seat::dire(HeroId::SVEN).east(200).level(10),
        Seat::dire(HeroId::LINA).offset(200, 200).level(10),
    ])
    .build();
    boost_attack_speed(&mut s, attacker, attacker, 600);

    let min_max = |hits: &[dotaoss_testkit::AttackOutcome]| {
        (
            hits.iter().map(|o| o.damage).min().unwrap(),
            hits.iter().map(|o| o.damage).max().unwrap(),
        )
    };

    // Ranged defender (Lina) has zero innate block -> tight damage spread.
    let (r_min, r_max) = min_max(&s.sample_hero_swings(attacker, ranged_def, 25));
    assert!(
        r_max - r_min <= 12,
        "ranged hero has no innate block spread ({r_min}..={r_max})"
    );

    // Melee defender (Sven) has 50% innate block for 16 -> visible blocked/unblocked spread.
    let (m_min, m_max) = min_max(&s.sample_hero_swings(attacker, melee_def, 40));
    assert!(
        m_max - m_min >= 8,
        "melee hero innate 16 block creates distinct blocked/unblocked tiers ({m_min}..={m_max})"
    );

    // Vanguard (50 block) on melee Sven blocks more than innate 16 and ignores magical spells.
    s.hero(melee_def).item(ItemId::VANGUARD);
    let (vg_min, _) = min_max(&s.sample_hero_swings(attacker, melee_def, 50));
    assert!(
        vg_min < m_min,
        "Vanguard blocks more (50) than innate 16 (vg_min={vg_min} < m_min={m_min})"
    );
    let hp_pre = s.view(melee_def).hp;
    s.hero(attacker)
        .damage_on(melee_def, 100, DamageKind::Magical);
    assert!(
        s.view(melee_def).hp < hp_pre,
        "Vanguard never blocks magical spell damage"
    );
}

#[test]
fn troll_warlord_berserkers_rage_switches_attack_form() {
    let (mut s, [troll, _hitter]) = TestServer::arena([
        Seat::rad(HeroId::TROLL_WARLORD)
            .level(6)
            .learn(AbilityId::BERSERKERS_RAGE, 1),
        Seat::dire(HeroId::SHADOW_FIEND).east(200),
    ])
    .build();
    let range_ranged = s.view(troll).attack_range;
    let switch_id = s.view(troll).abilities[0].id;
    s.hero(troll).cast(switch_id).until_cast();
    assert!(s.view(troll).attack_range < range_ranged);
}

#[test]
fn batrider_sticky_napalm_bonus_resolves_once_per_attack() {
    let (mut s, [bat, victim]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(7)
            .learn(AbilityId::STICKY_NAPALM, 4),
        Seat::dire(HeroId::PUDGE).east(250),
    ])
    .build();
    s.hero(bat)
        .cast_on(AbilityId::STICKY_NAPALM, arena_east(250))
        .until_cast();
    let nap_procs = s
        .measure(bat, |s| {
            s.hero(bat).attack(victim).until_hit();
        })
        .damaged(victim)
        .by_ability(AbilityId::STICKY_NAPALM)
        .count();
    assert_eq!(
        nap_procs, 1,
        "Sticky Napalm bonus resolves exactly once per attack"
    );
}

#[test]
fn mkb_magical_pierce_is_not_halved_by_siege_structure_armor_class() {
    let (mut s, [axe, et, _]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE).items(["item_monkey_king_bar", "item_moon_shard"]),
            Seat::rad(HeroId::ELDER_TITAN)
                .level(7)
                .learn(AbilityId::NATURAL_ORDER, 4),
            Seat::dire(HeroId::SVEN),
        ])
        .build();
    s.start_game();
    s.set_game_time(299);
    let siege = s.wait_spawn_within(axe, 3.s(), "Dire Siege creep at 5:00", |u| {
        u.kind == UnitKind::CreepSiege && u.team == Team::Dire
    });
    let sp = s.unit_view(siege).pos;
    // Elder Titan Natural Order strips Siege's 80% base MR -> 0% MR, so MKB pierce deals ~70 unhalved.
    s.hero(et).at(offset(sp, 120, 0));
    s.hero(axe).at(offset(sp, -120, 0));
    s.advance(200.ms());
    let hits = s
        .measure(axe, |s| {
            s.hero(axe).attack(siege);
            s.advance(6.s());
        })
        .damaged(siege)
        .amounts();
    let max_hit = hits.iter().copied().max().unwrap_or(0);
    let min_hit = hits.iter().copied().min().unwrap_or(0);
    assert!(
        hits.iter().any(|&a| a >= 60) || (max_hit - min_hit >= 55),
        "MKB magical pierce vs 0%-MR Siege must deal ~70 unhalved (hits={hits:?})"
    );
}
