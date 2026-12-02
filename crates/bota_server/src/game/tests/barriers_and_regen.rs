//! AR-7 regression tests: Dota 7.42 multiplicative restoration amp/reduction
//! stacking and unified single-stage post-`damage_taken_bp` FIFO barrier absorption.

use bota_core::{Buff, ModifierKind, Stat, item_def, mitigate};
use bota_proto::{DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, SlotId, Team, Vec2};

use crate::game::{Modifier, World};

use super::support::{fresh_stack, put_on};

fn spawn_pair() -> (World, crate::game::Entity, crate::game::Entity) {
    let mut world = World::new();
    let r = world.spawn_hero(
        Team::Radiant,
        Vec2::from_ints(0, 0),
        SlotId(0),
        HeroId::SHADOW_FIEND,
    );
    let d = world.spawn_hero(
        Team::Dire,
        Vec2::from_ints(300, 0),
        SlotId(5),
        HeroId::PUDGE,
    );
    world.set_order(r, crate::game::UnitOrder::Stand);
    world.set_order(d, crate::game::UnitOrder::Stand);
    world.refresh_stats();
    (world, r, d)
}

#[test]
fn restoration_amp_and_reduction_stack_multiplicatively() {
    let (mut world, hero, foe) = spawn_pair();

    // +30% restoration amp (HealAmpBuff) + -45% restoration reduction (Spirit Vessel SoulDamage):
    // Multiplicative: 1.30 * 0.55 = 0.715 (7150 bp), NOT additive 100 + 30 - 45 = 85% (8500 bp).
    put_on(
        &mut world,
        hero,
        ModifierKind::HealAmpBuff {
            effect: EffectId::HOLY_LOCKET_BUFF,
            amp_pct: 30,
        },
        300,
    );
    world.put_modifier(
        hero,
        Modifier::new(
            ModifierKind::SoulDamage {
                effect: EffectId::SPIRIT_VESSEL_DAMAGE,
                dps: 0,
                current_hp_pct: 0,
                restoration_cut_pct: 45,
                true_sight_and_vision: false,
                since: world.tick,
                damage_amp_bp: bota_core::rules::NOMINAL_BP,
            },
            Some(foe),
            Some(Inflictor::Item(ItemId::SPIRIT_VESSEL)),
            Some(300),
        ),
    );
    world.refresh_stats();

    let stats = *world.stats.get(hero).expect("stats");
    assert_eq!(
        stats.restoration_bp, 5_500,
        "HealAmpBuff amplifies incoming heals only; restoration_bp reflects the 45% cut (5500 bp)"
    );
    assert_eq!(
        stats.incoming_heal_bp, 13_000,
        "HealAmpBuff +30% must apply on incoming_heal_bp"
    );

    // Verify an actual heal applies both restoration_bp (55%) and incoming_heal_bp (130%) = 71.5%.
    world.stats.get_mut(hero).expect("stats").max_hp = Fixed::from_int(2000);
    world.health.get_mut(hero).expect("hp").hp = Fixed::from_int(100);
    let (restored, _) = world.refill_pools(hero, hero, 1000, 0);
    assert_eq!(restored, 715, "1000 heal at 55% * 130% must restore 715 HP");
}

#[test]
fn restoration_two_reductions_stack_multiplicatively_and_clamp_non_negative() {
    let (mut world, hero, foe) = spawn_pair();

    // -45% (SoulDamage) * -40% (HeartstopperAura) = 0.55 * 0.60 = 0.33 (3300 bp),
    // NOT additive 100 - 45 - 40 = 15% (1500 bp).
    world.put_modifier(
        hero,
        Modifier::new(
            ModifierKind::SoulDamage {
                effect: EffectId::SPIRIT_VESSEL_DAMAGE,
                dps: 0,
                current_hp_pct: 0,
                restoration_cut_pct: 45,
                true_sight_and_vision: false,
                since: world.tick,
                damage_amp_bp: bota_core::rules::NOMINAL_BP,
            },
            Some(foe),
            Some(Inflictor::Item(ItemId::SPIRIT_VESSEL)),
            Some(300),
        ),
    );
    world.put_modifier(
        hero,
        Modifier::new(
            ModifierKind::HeartstopperAura {
                decay_milli_pct: 0,
                scepter_bonus_dps_milli: 0,
                heal_reduction_pct: 40,
                since: world.tick,
            },
            Some(foe),
            None,
            Some(300),
        ),
    );
    world.refresh_stats();

    assert_eq!(
        world.stats.get(hero).expect("stats").restoration_bp,
        3_300,
        "-45% and -40% reductions must yield 33% (3300 bp), not additive 15% (1500 bp)"
    );

    // Holy Locket (+10% outgoing heal) + Sange (+16% restoration) against -67% cut -> 4900 bp.
    let bag = world.inventory.get_mut(hero).expect("bag");
    bag.slots[0] = Some(fresh_stack(ItemId::HOLY_LOCKET, 0));
    bag.slots[1] = Some(fresh_stack(ItemId::SANGE, 0));
    world.refresh_stats();
    let combined = *world.stats.get(hero).expect("stats");
    assert_eq!(
        (combined.outgoing_heal_bp, combined.restoration_bp),
        (11_000, 4_900)
    );

    // Signed addition: +16% Sange - 100% cut = 16% (1600 bp); without Sange clamps to 0.
    let rot = ModifierKind::Rotting {
        level: 1,
        slow_pct: 0,
        regen_cut_pct: 100,
        since: world.tick,
    };
    world.put_modifier(hero, Modifier::new(rot, Some(foe), None, Some(300)));
    world.refresh_stats();
    assert_eq!(world.stats.get(hero).expect("stats").restoration_bp, 1_600);
    world.inventory.get_mut(hero).expect("bag").slots[1] = None;
    world.refresh_stats();
    assert_eq!(world.stats.get(hero).expect("stats").restoration_bp, 0);
}

#[test]
fn single_stage_barriers_absorb_post_damage_taken_bp_identically() {
    let pipe_id = bota_core::ITEMS
        .iter()
        .find(|d| d.key == "item_pipe")
        .expect("item_pipe")
        .id;
    let pipe_def = item_def(pipe_id).expect("pipe def");
    let pipe_barrier_idx = pipe_def
        .modifiers
        .iter()
        .position(|m| m.barrier.is_some())
        .expect("pipe barrier modifier") as u8;

    let incoming_amp_buff = crate::game::StatBuff {
        effect: EffectId::SHADOWRAZE,
        buff: Buff::of(Stat::IncomingDamagePct, [50; 4]),
        undispellable: false,
    };

    // Helper: run a single 200-raw-Magical hit under +50% damage_taken_bp against a 500-HP barrier
    // and return (absorbed_from_barrier, hp_lost).
    let run_trial = |barrier_kind: ModifierKind,
                     read_left: fn(&World, crate::game::Entity) -> i32|
     -> (i32, i32) {
        let (mut world, hero, foe) = spawn_pair();
        world.stats.get_mut(hero).expect("stats").max_hp = Fixed::from_int(2000);
        world.health.get_mut(hero).expect("hp").hp = Fixed::from_int(2000);
        world.put_modifier(hero, incoming_amp_buff.modifier(None, None, Some(300)));
        put_on(&mut world, hero, barrier_kind, 300);
        world.refresh_stats();

        let st = *world.stats.get(hero).expect("stats");
        assert_eq!(st.damage_taken_bp, 15_000, "+50% incoming damage amp");

        let hp_before = world.health.get(hero).expect("hp").hp.to_int();
        let left_before = read_left(&world, hero);
        world.push_hit(Some(foe), hero, 200, DamageKind::Magical, None);
        world.step();

        let hp_after = world.health.get(hero).expect("hp").hp.to_int();
        let left_after = read_left(&world, hero);
        let expected_mitigated = mitigate(200, DamageKind::Magical, st.armor, st.magic_resist_bp)
            * st.damage_taken_bp
            / bota_core::rules::NOMINAL_BP;
        assert_eq!(
            left_before - left_after,
            expected_mitigated,
            "barrier must absorb post-damage_taken_bp mitigated damage ({expected_mitigated})"
        );
        (left_before - left_after, hp_before - hp_after)
    };

    let (pipe_absorbed, pipe_hp_lost) = run_trial(
        ModifierKind::ItemBuff {
            item: pipe_id,
            index: pipe_barrier_idx,
            amount: 500,
            since: 0,
        },
        |w, e| {
            w.modifiers
                .get(e)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        ModifierKind::ItemBuff { amount, .. } => Some(amount),
                        _ => None,
                    })
                })
                .unwrap_or(0)
        },
    );
    let (hero_barrier_absorbed, hero_barrier_hp_lost) = run_trial(
        ModifierKind::Barrier {
            effect: EffectId::RUNE_SHIELD,
            dispel: bota_core::Dispel::Basic,
            kind: bota_core::BarrierKind::Magical,
            remaining: 500,
        },
        |w, e| {
            w.modifiers
                .get(e)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        ModifierKind::Barrier { remaining, .. } => Some(remaining),
                        _ => None,
                    })
                })
                .unwrap_or(0)
        },
    );
    let (rune_absorbed, rune_hp_lost) =
        run_trial(ModifierKind::RuneShield { left: 500 }, |w, e| {
            w.modifiers
                .get(e)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        ModifierKind::RuneShield { left } => Some(left),
                        _ => None,
                    })
                })
                .unwrap_or(0)
        });
    let (glimmer_absorbed, glimmer_hp_lost) = run_trial(
        ModifierKind::ItemInvis {
            effect: EffectId::GLIMMER_CAPE_FADE,
            fade_left: 0,
            move_pct: 0,
            phased: false,
            magic_barrier_left: 500,
            backstab_damage: 0,
            break_ticks: 0,
        },
        |w, e| {
            w.modifiers
                .get(e)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        ModifierKind::ItemInvis {
                            magic_barrier_left, ..
                        } => Some(magic_barrier_left),
                        _ => None,
                    })
                })
                .unwrap_or(0)
        },
    );

    assert_eq!(pipe_hp_lost, 0);
    assert_eq!(hero_barrier_hp_lost, 0);
    assert_eq!(rune_hp_lost, 0);
    assert_eq!(glimmer_hp_lost, 0);
    assert_eq!(
        pipe_absorbed, rune_absorbed,
        "ItemBuff barrier must absorb identically to RuneShield post-damage_taken_bp"
    );
    assert_eq!(
        hero_barrier_absorbed, rune_absorbed,
        "ModifierKind::Barrier must absorb identically to RuneShield post-damage_taken_bp"
    );
    assert_eq!(
        glimmer_absorbed, rune_absorbed,
        "Glimmer Cape magic_barrier_left must absorb identically to RuneShield post-damage_taken_bp"
    );
}

#[test]
fn multi_barrier_fifo_ordering_and_damage_type_filtering() {
    let (mut world, hero, foe) = spawn_pair();
    world.stats.get_mut(hero).expect("stats").max_hp = Fixed::from_int(2000);
    world.health.get_mut(hero).expect("hp").hp = Fixed::from_int(2000);

    // Apply in FIFO order:
    // 1. Physical-only Barrier (100)
    // 2. Universal RuneShield (200)
    // 3. Universal ConsecratedBarrier (150)
    put_on(
        &mut world,
        hero,
        ModifierKind::Barrier {
            effect: EffectId::RUNE_SHIELD,
            dispel: bota_core::Dispel::Basic,
            kind: bota_core::BarrierKind::Physical,
            remaining: 100,
        },
        300,
    );
    put_on(
        &mut world,
        hero,
        ModifierKind::RuneShield { left: 200 },
        300,
    );
    put_on(
        &mut world,
        hero,
        ModifierKind::ConsecratedBarrier {
            left: 150,
            stacks: 1,
        },
        300,
    );
    world.refresh_stats();

    let hp_before = world.health.get(hero).expect("hp").hp.to_int();

    // Hit 1: 250 Pure damage -> skips Physical-only Barrier (100 untouched), depletes RuneShield
    // (200 -> 0, removed), and takes remaining 50 off ConsecratedBarrier (150 -> 100).
    world.push_hit(Some(foe), hero, 250, DamageKind::Pure, None);
    world.step();

    assert_eq!(
        world.health.get(hero).expect("hp").hp.to_int(),
        hp_before,
        "HP must be untouched when barriers absorb all 250 Pure damage"
    );
    let mods = world.modifiers.get(hero).expect("mods");
    let phys_left = mods
        .active()
        .find_map(|h| match h.kind {
            ModifierKind::Barrier { remaining, .. } => Some(remaining),
            _ => None,
        })
        .unwrap_or(0);
    let rune_present = mods
        .0
        .iter()
        .any(|h| matches!(h.kind, ModifierKind::RuneShield { .. }));
    let consec_left = mods
        .active()
        .find_map(|h| match h.kind {
            ModifierKind::ConsecratedBarrier { left, .. } => Some(left),
            _ => None,
        })
        .unwrap_or(0);
    assert_eq!(
        phys_left, 100,
        "Physical barrier must ignore Pure damage and stay at 100"
    );
    assert!(
        !rune_present,
        "Depleted RuneShield must be removed cleanly without negative overflow"
    );
    assert_eq!(
        consec_left, 100,
        "ConsecratedBarrier must absorb exact overflow 50 (150 -> 100)"
    );

    // Hit 2: 260 Pure damage -> skips Physical barrier (100), depletes ConsecratedBarrier (100 -> 0),
    // and deals exact 160 overflow damage to hero HP.
    let hp_before_2 = world.health.get(hero).expect("hp").hp.to_int();
    world.push_hit(Some(foe), hero, 260, DamageKind::Pure, None);
    world.step();

    let hp_after_2 = world.health.get(hero).expect("hp").hp.to_int();
    assert_eq!(
        hp_before_2 - hp_after_2,
        160,
        "Overflow after ConsecratedBarrier depletion must be exact 160 HP"
    );
    let consec_present = world
        .modifiers
        .get(hero)
        .expect("mods")
        .0
        .iter()
        .any(|h| matches!(h.kind, ModifierKind::ConsecratedBarrier { .. }));
    assert!(
        !consec_present,
        "Depleted ConsecratedBarrier must be removed cleanly"
    );
}

#[test]
fn hp_removal_bypasses_all_barriers() {
    let (mut world, hero, foe) = spawn_pair();
    world.stats.get_mut(hero).expect("stats").max_hp = Fixed::from_int(2000);
    world.health.get_mut(hero).expect("hp").hp = Fixed::from_int(2000);

    let pipe_id = bota_core::ITEMS
        .iter()
        .find(|d| d.key == "item_pipe")
        .expect("item_pipe")
        .id;
    let pipe_barrier_idx = item_def(pipe_id)
        .expect("pipe def")
        .modifiers
        .iter()
        .position(|m| m.barrier.is_some())
        .expect("pipe barrier modifier") as u8;

    put_on(
        &mut world,
        hero,
        ModifierKind::ItemBuff {
            item: pipe_id,
            index: pipe_barrier_idx,
            amount: 300,
            since: 0,
        },
        300,
    );
    put_on(
        &mut world,
        hero,
        ModifierKind::Barrier {
            effect: EffectId::RUNE_SHIELD,
            dispel: bota_core::Dispel::Basic,
            kind: bota_core::BarrierKind::All,
            remaining: 300,
        },
        300,
    );
    put_on(
        &mut world,
        hero,
        ModifierKind::RuneShield { left: 300 },
        300,
    );
    put_on(
        &mut world,
        hero,
        ModifierKind::ItemInvis {
            effect: EffectId::GLIMMER_CAPE_FADE,
            fade_left: 0,
            move_pct: 0,
            phased: false,
            magic_barrier_left: 300,
            backstab_damage: 0,
            break_ticks: 0,
        },
        300,
    );
    world.refresh_stats();

    let hp_before = world.health.get(hero).expect("hp").hp.to_int();
    world.push_hit(Some(foe), hero, 120, DamageKind::Pure, None);
    world.hits.back_mut().expect("hit").removal = true;
    world.step();

    let hp_after = world.health.get(hero).expect("hp").hp.to_int();
    assert_eq!(
        hp_before - hp_after,
        120,
        "HP-removal hit must subtract HP directly bypassing all barriers"
    );

    let mods = world.modifiers.get(hero).expect("mods");
    let pipe_left = mods
        .active()
        .find_map(|h| match h.kind {
            ModifierKind::ItemBuff { amount, .. } => Some(amount),
            _ => None,
        })
        .unwrap_or(0);
    let barrier_left = mods
        .active()
        .find_map(|h| match h.kind {
            ModifierKind::Barrier { remaining, .. } => Some(remaining),
            _ => None,
        })
        .unwrap_or(0);
    let rune_left = mods
        .active()
        .find_map(|h| match h.kind {
            ModifierKind::RuneShield { left } => Some(left),
            _ => None,
        })
        .unwrap_or(0);
    let glimmer_left = mods
        .active()
        .find_map(|h| match h.kind {
            ModifierKind::ItemInvis {
                magic_barrier_left, ..
            } => Some(magic_barrier_left),
            _ => None,
        })
        .unwrap_or(0);
    assert_eq!(pipe_left, 300, "Pipe barrier must remain untouched");
    assert_eq!(barrier_left, 300, "Barrier must remain untouched");
    assert_eq!(rune_left, 300, "RuneShield must remain untouched");
    assert_eq!(glimmer_left, 300, "Glimmer barrier must remain untouched");
}

#[test]
fn solar_crest_and_glimmer_keep_buffs_after_barrier_breaks() {
    let (mut world, hero, foe) = spawn_pair();
    world.stats.get_mut(hero).expect("stats").max_hp = Fixed::from_int(3000);
    world.health.get_mut(hero).expect("hp").hp = Fixed::from_int(3000);

    let base_stats = *world.stats.get(hero).expect("base stats");

    let solar_id = bota_core::ITEMS
        .iter()
        .find(|d| d.key == "item_solar_crest")
        .expect("item_solar_crest")
        .id;
    let solar_def = item_def(solar_id).expect("solar crest def");
    let solar_buff_idx = solar_def
        .modifiers
        .iter()
        .position(|m| m.barrier.is_none() && m.delta.is_some())
        .expect("solar crest buff modifier") as u8;
    let solar_barrier_idx = solar_def
        .modifiers
        .iter()
        .position(|m| m.barrier.is_some())
        .expect("solar crest barrier modifier") as u8;

    put_on(
        &mut world,
        hero,
        ModifierKind::ItemBuff {
            item: solar_id,
            index: solar_buff_idx,
            amount: 0,
            since: 0,
        },
        300,
    );
    put_on(
        &mut world,
        hero,
        ModifierKind::ItemBuff {
            item: solar_id,
            index: solar_barrier_idx,
            amount: 50,
            since: 0,
        },
        300,
    );
    put_on(
        &mut world,
        hero,
        ModifierKind::ItemInvis {
            effect: EffectId::GLIMMER_CAPE_FADE,
            fade_left: 0,
            move_pct: 10,
            phased: false,
            magic_barrier_left: 50,
            backstab_damage: 0,
            break_ticks: 0,
        },
        300,
    );
    world.refresh_stats();

    let buffed_stats = *world.stats.get(hero).expect("buffed stats");
    assert!(
        buffed_stats.armor > base_stats.armor
            && buffed_stats.attack_speed > base_stats.attack_speed
            && buffed_stats.move_speed > base_stats.move_speed,
        "Solar Crest must grant Armor, Attack Speed, and Move Speed"
    );
    assert!(buffed_stats.hides, "Glimmer Cape must grant invisibility");

    // Break Solar Crest's 50-HP physical barrier and Glimmer Cape's 50-HP magic barrier.
    world.push_hit(Some(foe), hero, 400, DamageKind::Physical, None);
    world.push_hit(Some(foe), hero, 400, DamageKind::Magical, None);
    world.step();
    world.step();

    let mods = world.modifiers.get(hero).expect("mods");
    let solar_barrier_left = mods.active().find_map(|h| match h.kind {
        ModifierKind::ItemBuff {
            item,
            index,
            amount,
            ..
        } if item == solar_id && index == solar_barrier_idx => Some(amount),
        _ => None,
    });
    assert_eq!(
        solar_barrier_left, None,
        "Solar Crest physical barrier modifier must be removed once depleted"
    );
    assert!(
        mods.active().any(|h| matches!(
            h.kind,
            ModifierKind::ItemBuff { item, index, .. }
                if item == solar_id && index == solar_buff_idx
        )),
        "Solar Crest stat buff modifier must stay active after its barrier breaks"
    );

    let glimmer_barrier = mods.active().find_map(|h| match h.kind {
        ModifierKind::ItemInvis {
            magic_barrier_left, ..
        } => Some(magic_barrier_left),
        _ => None,
    });
    assert_eq!(
        glimmer_barrier,
        Some(0),
        "Glimmer Cape modifier must stay active with magic_barrier_left == 0 after its barrier breaks"
    );

    let after_stats = *world.stats.get(hero).expect("after stats");
    assert_eq!(
        after_stats.armor, buffed_stats.armor,
        "Solar Crest Armor buff must persist after physical barrier breaks"
    );
    assert_eq!(
        after_stats.attack_speed, buffed_stats.attack_speed,
        "Solar Crest Attack Speed buff must persist after physical barrier breaks"
    );
    assert_eq!(
        after_stats.move_speed, buffed_stats.move_speed,
        "Solar Crest Move Speed buff must persist after physical barrier breaks"
    );
    assert!(
        after_stats.hides,
        "Glimmer Cape invisibility must persist after magic barrier breaks"
    );
}

#[test]
fn lifesteal_uses_only_damage_that_reaches_health() {
    use super::hero_harness::{HeroTestFixture, give_item, push_attack_hit};
    use crate::game::Modifier;
    use bota_core::{BarrierKind, Dispel, ModifierKind};
    use bota_proto::{EffectId, Fixed, HeroId, ItemId, SlotId};

    let mut f = HeroTestFixture::new(HeroId::SVEN, 400);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::MORBID_MASK);
    f.world.refresh_stats();
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(100);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::Barrier {
                effect: EffectId::SHIELDED,
                dispel: Dispel::No,
                kind: BarrierKind::All,
                remaining: 120,
            },
            None,
            None,
            Some(90),
        ),
    );
    for damage in [50, 200] {
        let source_hp = f.hp(f.hero);
        let victim_hp = f.hp(f.foe);
        push_attack_hit(&mut f.world, f.hero, f.foe, damage);
        let dealt = (victim_hp - f.hp(f.foe)).to_int();
        let stolen = (f.hp(f.hero) - source_hp).to_int();
        let pct = f.world.stats.get(f.hero).unwrap().lifesteal_pct;
        assert!(
            (stolen - dealt * pct / 100).abs() <= 1,
            "{stolen} stolen from {dealt} damage"
        );
    }
}
