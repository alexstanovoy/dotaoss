//! End-to-end Ability Draft tests: cross-hero kits, 7.42 talent gold fallback,
//! Scepter/Shard sub-abilities following drafted parents, linked buttons,
//! projected wire slot stability, standalone ultimates, Edda level-5 scaling,
//! Lotus reflection, illusions, Kez Sai actions, and Planar Pocket redirects.

use dotaoss_scenarios::Build as _;
use std::collections::BTreeMap;

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::{
    AD_TALENT_GOLD, HEROES, ability_def, draftable_kit, hero_def, hero_talent_keys,
    scepter_granted_ability, shard_granted_ability, stat_talent, talent_slot_applies_to_abilities,
};
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, Aim, DamageKind, DraftedKit, EffectId as Ef, EventKind, Fixed,
    HeroId, ItemId, Order, RejectReason, SlotId, StatusFlags, TalentSlot, Target, Ticks, Vec2,
    game_limits::MAX_ABILITY_SLOTS,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, SeatedBuilder, TestServer,
};

fn offset(p: Vec2, dx: i32, dy: i32) -> Vec2 {
    p + Vec2::from_ints(dx, dy)
}

fn kit(slot: u8, basics: [Ab; 3], ult: Ab) -> DraftedKit {
    DraftedKit::from_picks(SlotId::new(slot).expect("slot"), basics, ult)
}

fn kit1(slot: u8, ab: Ab) -> DraftedKit {
    DraftedKit::new(SlotId::new(slot).expect("slot"), vec![ab])
}

fn lion_kit(slot: u8) -> DraftedKit {
    kit(
        slot,
        [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
        Ab::FINGER_OF_DEATH,
    )
}

fn ad_arena<const N: usize>(kits: [DraftedKit; N], seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .ability_draft(kits.into())
        .seats(seats)
}

fn ad_solo(basics: [Ab; 3], ult: Ab, rad: Seat, dire: Seat) -> SeatedBuilder<2> {
    ad_arena([kit(0, basics, ult), lion_kit(1)], [rad, dire])
}

fn ad_one(basics: [Ab; 3], ult: Ab, rad: Seat) -> SeatedBuilder<2> {
    ad_solo(basics, ult, rad, Seat::dire(HeroId::AXE).at(ARENA_EAST))
}

fn bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat).ability_bar()
}

fn bar_map(s: &TestServer, seat: SeatHandle) -> BTreeMap<Ab, AbilitySlot> {
    s.view(seat)
        .abilities
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id, AbilitySlot::new(i as u8).expect("slot")))
        .collect()
}

fn learn_slot(s: &mut TestServer, seat: SeatHandle, slot: AbilitySlot) {
    s.hero(seat).order(Order::Learn { slot });
}

fn learn(s: &mut TestServer, seat: SeatHandle, slot: u8) {
    learn_slot(s, seat, AbilitySlot::new(slot).expect("slot"));
}

fn learn_n(s: &mut TestServer, seat: SeatHandle, slot: u8, n: u8) {
    for _ in 0..n {
        learn(s, seat, slot);
    }
}

fn learn_each(s: &mut TestServer, seat: SeatHandle, n: u8) {
    for slot in 0..n {
        learn(s, seat, slot);
    }
}

fn cast_slot(s: &mut TestServer, seat: SeatHandle, slot: AbilitySlot, target: Target) {
    s.hero(seat).order(Order::Cast { slot, target });
}

fn cast_s(s: &mut TestServer, seat: SeatHandle, slot: u8, target: Target) {
    cast_slot(s, seat, AbilitySlot::new(slot).expect("slot"), target);
}

fn toggle_auto_slot(s: &mut TestServer, seat: SeatHandle, slot: AbilitySlot) {
    s.hero(seat).order(Order::ToggleAuto { slot });
}

fn wait_slot(s: &mut TestServer, seat: SeatHandle, slot: usize, want: Ab) {
    s.wait_until(3.s(), "ability slot swaps", |srv| {
        bar(srv, seat)[slot] == want
    });
}

fn assert_cannot_learn(s: &mut TestServer, seat: SeatHandle, slot: AbilitySlot) {
    s.hero(seat)
        .try_order(Order::Learn { slot })
        .expect_rejected(RejectReason::CannotLearn);
}

fn assert_edda_upgrades_drafted_basic(foe_hero: HeroId, foreign_ab: Ab) {
    let mut wyvern_kit = draftable_kit(HeroId::WINTER_WYVERN).expect("wyvern kit");
    let mut foreign_kit = draftable_kit(foe_hero).expect("foreign kit");
    std::mem::swap(&mut wyvern_kit.basics[0], &mut foreign_kit.basics[0]);
    assert_eq!(wyvern_kit.basics[0], foreign_ab);

    let (mut s, [wyv, foe]) = ad_arena(
        [
            kit(0, wyvern_kit.basics, wyvern_kit.ultimate),
            kit(1, foreign_kit.basics, foreign_kit.ultimate),
        ],
        [
            Seat::rad(HeroId::WINTER_WYVERN).at(ARENA_WEST).level(7),
            Seat::dire(foe_hero).at(offset(ARENA_WEST, 350, 0)),
        ],
    )
    .at_game_time(605)
    .build();
    learn_n(&mut s, wyv, 0, 4);
    assert_eq!(s.view(wyv).ability_level(foreign_ab), Some(4));

    s.hero(wyv).consume_edda(foreign_ab);
    s.wait_until(0.5.s(), "Edda raises drafted basic to level 5", |s| {
        s.view(wyv).ability_level(foreign_ab) == Some(5)
    });
    assert_eq!(s.view(wyv).abilities[0].max_level, 5);

    let (armor0, foe_hp0) = (s.view(wyv).armor, s.view(foe).hp);
    if foreign_ab == Ab::BERSERKERS_CALL {
        s.hero(wyv).cast(foreign_ab).until_cast();
        assert!(s.view(wyv).armor >= armor0 + Fixed::from_int(14));
    } else {
        s.hero(wyv).cast_on(foreign_ab, foe).until_cast();
        s.wait_until(2.s(), "level-5 drafted basic damages target", |s| {
            s.view(foe).hp < foe_hp0
        });
    }
}

fn assert_ad_cross_kit_matrix(indices: &[usize]) {
    let pools: Vec<_> = HEROES
        .iter()
        .map(|h| draftable_kit(h.id).expect("draftable kit"))
        .collect();
    assert!(HEROES.len() >= 46);

    for &i in indices {
        let hero_a = HEROES[i % HEROES.len()].id;
        let hero_b = HEROES[(i + 7) % HEROES.len()].id;
        let pool_a = &pools[(i + 1) % pools.len()];
        let pool_b = &pools[(i + 2) % pools.len()];
        let kit_a = kit(0, pool_a.basics, pool_a.ultimate);
        let kit_b = kit(1, pool_b.basics, pool_b.ultimate);

        let (mut s, [a, b]) = ad_arena(
            [kit_a.clone(), kit_b],
            [
                Seat::rad(hero_a)
                    .at(ARENA_WEST)
                    .level(30)
                    .max_abilities()
                    .scepter()
                    .shard()
                    .item(ItemId::MANTA),
                Seat::dire(hero_b)
                    .at(offset(ARENA_WEST, 220, 0))
                    .level(30)
                    .max_abilities(),
            ],
        )
        .immortal_heroes(true)
        .wtf(true)
        .with_replay_parity()
        .build();
        let start_cp = s.checkpoint();
        let b_id = s.entity_of(a, b).expect("b_id");
        let b_pos = s.view(b).pos;

        let snapshot_bar = s.view(a).abilities.clone();
        assert!(snapshot_bar.len() <= MAX_ABILITY_SLOTS);
        for (idx, held) in snapshot_bar.iter().enumerate() {
            let Some(def) = ability_def(held.id) else {
                continue;
            };
            if def.passive || def.innate || held.level.unwrap_or(0) == 0 {
                continue;
            }
            let target = match def.aim {
                Aim::Own | Aim::Building => Target::None,
                Aim::Point | Aim::Tree => Target::Pos(b_pos),
                Aim::Unit => Target::Unit(b_id),
                Aim::Vector => Target::Vector {
                    start: b_pos,
                    end: offset(b_pos, 100, 0),
                },
            };
            let _ = s.step_seat_orders_raw(&[(
                a,
                IssuedOrder::hero(Order::Cast {
                    slot: AbilitySlot::new(idx as u8).expect("slot"),
                    target,
                }),
            )]);
            s.advance(150.ms());
        }

        s.hero(a).reset_hero();
        s.advance(100.ms());
        let reset_bar = s.view(a).ability_bar();
        for (slot_idx, &expected) in kit_a.abilities.iter().enumerate() {
            assert_eq!(
                reset_bar[slot_idx],
                expected,
                "ResetHero preserves slot {slot_idx} for {:?}",
                hero_def(hero_a).map(|d| d.key)
            );
        }
        s.assert_all_replay_parity_since(start_cp);
    }
}

#[test]
fn ad_talent_gold_fallback_vs_applicable_talents_and_unlearn_no_double_award() {
    let kits = [
        lion_kit(0),
        kit(
            1,
            [Ab::BERSERKERS_CALL, Ab::BATTLE_HUNGER, Ab::COUNTER_HELIX],
            Ab::CULLING_BLADE,
        ),
    ];
    let (mut s, [foreign, native]) = ad_arena(
        kits,
        [
            Seat::rad(HeroId::AXE).level(25),
            Seat::dire(HeroId::AXE).level(25),
        ],
    )
    .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(3000))
    .build();

    let foreign_owned = [
        Ab::EARTH_SPIKE,
        Ab::HEX,
        Ab::MANA_DRAIN,
        Ab::FINGER_OF_DEATH,
        Ab::ONE_MAN_ARMY,
    ];
    assert_eq!(AD_TALENT_GOLD, [250, 500, 750, 1250]);

    let mut chosen = [TalentSlot::of::<0>(); 4];
    for tier in 0..4u8 {
        let slot = [
            TalentSlot::new(tier * 2).expect("slot"),
            TalentSlot::new(tier * 2 + 1).expect("slot"),
        ]
        .into_iter()
        .find(|&ts| !talent_slot_applies_to_abilities(HeroId::AXE, ts, &foreign_owned))
        .expect("Axe tier has ability talent");
        chosen[usize::from(tier)] = slot;

        let (fg0, ng0) = (s.player(foreign).gold(), s.player(native).gold());
        s.hero(foreign).talent(slot);
        s.hero(native).talent(slot);
        assert_eq!(
            s.player(foreign).gold() - fg0,
            AD_TALENT_GOLD[usize::from(tier)]
        );
        assert_eq!(s.player(native).gold(), ng0);
    }

    s.hero(foreign).level(30);
    for tier in 0..4u8 {
        let opp = TalentSlot::new(chosen[usize::from(tier)].index() ^ 1).expect("slot");
        let g0 = s.player(foreign).gold();
        s.hero(foreign).talent(opp);
        let want = if !talent_slot_applies_to_abilities(HeroId::AXE, opp, &foreign_owned) {
            AD_TALENT_GOLD[usize::from(tier)]
        } else {
            0
        };
        assert_eq!(s.player(foreign).gold() - g0, want);
    }

    // UnlearnAbilities + re-learning all 8 slots must NOT double-award fallback gold.
    s.hero(foreign).unlearn_abilities();
    let g_unlearn = s.player(foreign).gold();
    for &slot in &chosen {
        s.hero(foreign)
            .talent(slot)
            .talent(TalentSlot::new(slot.index() ^ 1).expect("slot"));
    }
    assert_eq!(s.player(foreign).gold(), g_unlearn);

    // ResetHero clears paid mask so tier 0 pays again.
    s.hero(foreign).reset_hero().level(25);
    let g_reset = s.player(foreign).gold();
    s.hero(foreign).talent(chosen[0]);
    assert_eq!(s.player(foreign).gold() - g_reset, AD_TALENT_GOLD[0]);

    // Generic stat talent on a foreign-kit hero grants +0 fallback gold.
    let (stat_hero, stat_slot) = HEROES
        .iter()
        .find_map(|h| {
            let keys = hero_talent_keys(h.id)?;
            (0..8u8).find_map(|idx| {
                stat_talent(keys[usize::from(idx)])
                    .map(|_| (h.id, TalentSlot::new(idx).expect("slot")))
            })
        })
        .expect("stat talent");
    let (mut ss, [s0, _]) = ad_arena(
        [kit1(0, Ab::EARTH_SPIKE), kit1(1, Ab::HEX)],
        [Seat::rad(stat_hero).level(30), Seat::dire(HeroId::AXE)],
    )
    .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(3000))
    .build();
    let sg0 = ss.player(s0).gold();
    ss.hero(s0).talent(stat_slot);
    assert_eq!(ss.player(s0).gold(), sg0);
}

#[test]
fn ad_backtrack_talent_pays_gold_only_without_time_walk() {
    let (mut s, [with_tw, without_tw]) = ad_solo(
        [Ab::TIME_WALK, Ab::TIME_DILATION, Ab::TIME_LOCK],
        Ab::CHRONOSPHERE,
        Seat::rad(HeroId::FACELESS_VOID).level(25),
        Seat::dire(HeroId::FACELESS_VOID).level(25),
    )
    .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(3000))
    .build();

    let (g0, g1) = (s.player(with_tw).gold(), s.player(without_tw).gold());
    s.hero(with_tw).talent(TalentSlot::of::<7>());
    s.hero(without_tw).talent(TalentSlot::of::<7>());
    assert_eq!(
        (s.player(with_tw).gold(), s.player(without_tw).gold() - g1),
        (g0, AD_TALENT_GOLD[3])
    );
}

#[test]
fn ad_scepter_and_shard_sub_abilities_follow_drafted_parent() {
    let kits = [
        kit(
            0,
            [Ab::CRYSTAL_NOVA, Ab::FLAK_CANNON, Ab::EARTH_SPIKE],
            Ab::VIPER_STRIKE,
        ),
        kit(1, [Ab::SHRAPNEL, Ab::POUNCE, Ab::HEX], Ab::SHADOW_DANCE),
        kit(
            2,
            [Ab::PARALYZING_CASK, Ab::DEATH_PULSE, Ab::FROSTBITE],
            Ab::FREEZING_FIELD,
        ),
    ];
    let (mut s, [axe, sven, lion]) = ad_arena(
        kits,
        [
            Seat::rad(HeroId::AXE).at(ARENA_WEST).level(18),
            Seat::rad(HeroId::SVEN)
                .at(offset(ARENA_WEST, 200, 0))
                .level(18),
            Seat::dire(HeroId::LION)
                .at(offset(ARENA_WEST, 400, 0))
                .level(18),
        ],
    )
    .build();

    assert!(!bar(&s, axe).contains(&Ab::NOSE_DIVE) && !bar(&s, sven).contains(&Ab::DEPTH_SHROUD));
    assert!(
        !bar(&s, lion).contains(&Ab::CRYSTAL_CLONE) && !bar(&s, lion).contains(&Ab::DEATH_SEEKER)
    );

    s.hero(axe).scepter();
    s.hero(sven).shard();
    s.hero(lion).shard();
    assert!(bar(&s, axe).contains(&Ab::NOSE_DIVE) && bar(&s, axe).contains(&Ab::SIDE_GUNNER));
    assert!(bar(&s, sven).contains(&Ab::DEPTH_SHROUD));
    assert!(
        bar(&s, lion).contains(&Ab::CRYSTAL_CLONE) && bar(&s, lion).contains(&Ab::DEATH_SEEKER)
    );

    s.hero(axe)
        .cast_on(Ab::NOSE_DIVE, offset(ARENA_WEST, 150, 0));
    s.hero(sven)
        .cast_on(Ab::DEPTH_SHROUD, offset(ARENA_WEST, 200, 0))
        .until_cast();
    s.hero(lion)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 500, 0))
        .until_cast();
    s.expect_cooldown(sven, Ab::DEPTH_SHROUD);
    s.expect_cooldown(lion, Ab::CRYSTAL_CLONE);

    assert_eq!(
        scepter_granted_ability(Ab::METAMORPHOSIS),
        Some(Ab::TERROR_WAVE)
    );
    assert_eq!(shard_granted_ability(Ab::SUNDER), Some(Ab::DEMON_ZEAL));
    assert_eq!(
        (
            scepter_granted_ability(Ab::CONJURE_IMAGE),
            shard_granted_ability(Ab::CONJURE_IMAGE)
        ),
        (None, None)
    );
}

#[test]
fn ad_shadowraze_link_standalone_ultimates_innates_lotus_and_illusions() {
    let kits = [
        kit(0, [Ab::RAZE_NEAR, Ab::MOON_GLAIVE, Ab::HEX], Ab::ECLIPSE),
        kit(
            1,
            [Ab::BRILLIANCE_AURA, Ab::COUNTER_HELIX, Ab::CORROSIVE_SKIN],
            Ab::REQUIEM,
        ),
        kit(
            2,
            [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY],
            Ab::GODS_STRENGTH,
        ),
    ];
    let (mut s, [sven, pudge, axe]) = ad_arena(
        kits,
        [
            Seat::rad(HeroId::SVEN)
                .at(ARENA_WEST)
                .facing(offset(ARENA_WEST, 200, 0)),
            Seat::dire(HeroId::PUDGE).at(offset(ARENA_WEST, 200, 0)),
            Seat::dire(HeroId::AXE).at(offset(ARENA_WEST, 320, 0)),
        ],
    )
    .build();

    // 1. Shadowraze 3-button link.
    let sven_bar = bar(&s, sven);
    for raze in [Ab::RAZE_NEAR, Ab::RAZE_MID, Ab::RAZE_FAR] {
        assert!(sven_bar.contains(&raze));
    }
    learn(&mut s, sven, 0);
    for raze in [Ab::RAZE_NEAR, Ab::RAZE_MID, Ab::RAZE_FAR] {
        assert_eq!(s.view(sven).ability_level(raze), Some(1));
    }
    let hp0 = s.view(pudge).hp;
    cast_s(&mut s, sven, 0, Target::None);
    s.wait_until(2.s(), "Shadowraze damages Pudge", |s| {
        s.view(pudge).hp < hp0
    });

    // 2. Standalone Eclipse without Lucent Beam fires level-1 Lucent Beams.
    s.hero(sven).level(7);
    learn_n(&mut s, sven, 1, 4);
    learn(&mut s, sven, 2);
    learn(&mut s, sven, 3);
    let hp1 = s.view(pudge).hp;
    cast_s(&mut s, sven, 3, Target::None);
    s.wait_until(2.s(), "standalone Eclipse damages Pudge", |s| {
        s.view(pudge).hp < hp1
    });

    // 3. Standalone Requiem without Necromastery fires base lines & releases on death.
    s.hero(pudge).level(6);
    learn_each(&mut s, pudge, 4);
    s.expect_effect(pudge, Ef::BRILLIANCE_AURA_EFFECT);
    let sven_hp0 = s.view(sven).hp;
    cast_s(&mut s, pudge, 3, Target::None);
    s.wait_until(3.s(), "standalone Requiem damages Sven", |s| {
        s.view(sven).hp < sven_hp0
    });

    s.hero(sven).refresh();
    let pre_death = s.view(sven).hp;
    s.hero(sven).destroy(pudge);
    s.wait_until(2.s(), "Requiem death release damages Sven", |s| {
        s.view(sven).hp < pre_death
    });
    s.hero(pudge).respawn().at(offset(ARENA_WEST, 200, 0));

    // 4. Lotus Orb reflects drafted Lion Hex back onto Sven.
    s.hero(pudge)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, pudge)
        .until_cast();
    s.hero(sven)
        .refresh()
        .cast_on(Ab::HEX, pudge)
        .until_effect(sven, Ef::LION_VOODOO);

    // 5. Manta illusions inherit drafted Moon Glaives and bounce onto secondary enemy.
    s.wait_effect_end(sven, Ef::LION_VOODOO);
    s.hero(sven).item(ItemId::MANTA);
    let ill = s.spawn_manta_illusions(sven)[0];
    let axe_hp0 = s.view(axe).hp;
    s.unit(ill).attack(pudge);
    s.wait_until(3.s(), "illusion Moon Glaives bounce", |s| {
        s.view(axe).hp < axe_hp0
    });
}

#[test]
fn ad_scepter_vendetta_burrow_swap_keeps_8_slot_bar_stable() {
    let kits = [
        kit(0, [Ab::RAZE_NEAR, Ab::ENCHANT, Ab::HEX], Ab::VENDETTA),
        kit(
            1,
            [Ab::MEAT_HOOK, Ab::ROT, Ab::COUNTER_HELIX],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s, [p, _]) = ad_arena(
        kits,
        [Seat::rad(HeroId::PUDGE).scepter(), Seat::dire(HeroId::AXE)],
    )
    .build();
    let before = bar(&s, p);
    assert_eq!(before.len(), MAX_ABILITY_SLOTS);
    assert!(
        before.contains(&Ab::LITTLE_FRIENDS)
            && before.contains(&Ab::RAZE_MID)
            && before.contains(&Ab::RAZE_FAR)
    );
    assert!(!before.contains(&Ab::UNBURROW));
    let burrow_slot = s.view(p).ability_slot(Ab::BURROW);
    let idx = usize::from(burrow_slot.index());

    cast_slot(&mut s, p, burrow_slot, Target::None);
    wait_slot(&mut s, p, idx, Ab::UNBURROW);
    let mut expected = before.clone();
    expected[idx] = Ab::UNBURROW;
    assert_eq!(bar(&s, p), expected);

    cast_slot(&mut s, p, burrow_slot, Target::None);
    s.wait_until(3.s(), "Unburrow restores Burrow", |s| bar(s, p) == before);
}

#[test]
fn ad_vendetta_break_with_manual_and_autocast_poison_attack() {
    for autocast in [false, true] {
        let kits = [
            kit(
                0,
                [Ab::POISON_ATTACK, Ab::LIGHTNING_BOLT, Ab::HEX],
                Ab::VENDETTA,
            ),
            kit(
                1,
                [Ab::MEAT_HOOK, Ab::ROT, Ab::COUNTER_HELIX],
                Ab::DISMEMBER,
            ),
        ];
        let (mut s, [sniper, pudge]) = ad_arena(
            kits,
            [
                Seat::rad(HeroId::SNIPER)
                    .at(ARENA_WEST)
                    .level(18)
                    .facing(offset(ARENA_WEST, 500, 0)),
                Seat::dire(HeroId::PUDGE).at(offset(ARENA_WEST, 500, 0)),
            ],
        )
        .build();
        learn(&mut s, sniper, 0);
        learn_n(&mut s, sniper, 3, 3);
        cast_s(&mut s, sniper, 3, Target::None);
        s.wait_effect(sniper, Ef::NYX_VENDETTA);

        if autocast {
            toggle_auto_slot(&mut s, sniper, AbilitySlot::of::<0>());
            s.hero(sniper).attack(pudge);
        } else {
            s.hero(sniper).cast_on(Ab::POISON_ATTACK, pudge);
        }
        s.wait_effect(pudge, Ef::NYX_VENDETTA_BREAK);
        s.expect_effect(pudge, Ef::VIPER_POISON_ATTACK_SLOW);
    }
}

#[test]
fn ad_slark_essence_shift_and_barracuda_decoupled() {
    let (mut s, [axe, slark]) = ad_solo(
        [Ab::DARK_PACT, Ab::POUNCE, Ab::SALTWATER_SHIV],
        Ab::SHADOW_DANCE,
        Seat::rad(HeroId::AXE).at(ARENA_WEST).level(6),
        Seat::dire(HeroId::SLARK)
            .at(offset(ARENA_WEST, 120, 0))
            .level(6),
    )
    .build();
    learn_each(&mut s, axe, 4);
    learn_each(&mut s, slark, 4);
    s.hero(axe).attack(slark).until_hit().stop();
    s.expect_no_effect(axe, Ef::ESSENCE_SHIFT_BUFF);

    s.hero(slark).attack(axe);
    s.wait_effect(slark, Ef::ESSENCE_SHIFT_BUFF);
    s.expect_effect(axe, Ef::ESSENCE_SHIFT_DEBUFF);
}

#[test]
fn ad_edda_upgrades_drafted_targeted_basics_to_level_five() {
    assert_edda_upgrades_drafted_basic(HeroId::SKYWRATH_MAGE, Ab::ARCANE_BOLT);
    assert_edda_upgrades_drafted_basic(HeroId::LION, Ab::EARTH_SPIKE);
}

#[test]
fn ad_edda_upgrades_drafted_berserkers_call_to_level_five() {
    assert_edda_upgrades_drafted_basic(HeroId::AXE, Ab::BERSERKERS_CALL);
}

#[test]
fn ad_compacted_wire_slots_shadow_poison_release_and_cc_blocking() {
    // 1. Mixed Weaver/Shadow Demon compacted wire slots route Crystal Clone, Time Lapse Ally, Geminate.
    let (mut s, [weaver, demon]) = ad_arena(
        [
            kit(
                0,
                [Ab::SHADOW_POISON, Ab::LIGHTNING_BOLT, Ab::FROSTBITE],
                Ab::TIME_LAPSE,
            ),
            kit(
                1,
                [Ab::THE_SWARM, Ab::SHUKUCHI, Ab::GEMINATE_ATTACK],
                Ab::DEMONIC_PURGE,
            ),
        ],
        [
            Seat::rad(HeroId::WEAVER).at(ARENA_WEST).level(18).shard(),
            Seat::dire(HeroId::SHADOW_DEMON).at(ARENA_EAST).level(18),
        ],
    )
    .build();
    learn_n(&mut s, weaver, 0, 4);
    assert_eq!(s.view(weaver).ability_level(Ab::SHADOW_POISON), Some(4));

    s.hero(weaver)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 150, 0))
        .until_cast();
    s.hero(weaver).scepter();
    s.expect_cooldown(weaver, Ab::CRYSTAL_CLONE);

    learn_n(&mut s, weaver, 3, 3);
    s.hero(weaver)
        .cast_on(Ab::TIME_LAPSE_ALLY, weaver)
        .until_cast();
    s.expect_cooldown(weaver, Ab::TIME_LAPSE_ALLY);

    let geminate = s.view(demon).ability_slot(Ab::GEMINATE_ATTACK);
    learn_slot(&mut s, demon, geminate);
    // Dota 7.42a (build 7029): it starts on for whoever learns it, not for Weaver alone.
    let on = |s: &TestServer| s.view(demon).abilities[usize::from(geminate.index())].on;
    assert!(on(&s));
    toggle_auto_slot(&mut s, demon, geminate);
    assert!(!on(&s));
    toggle_auto_slot(&mut s, demon, geminate);
    assert!(on(&s));

    // 2. Drafted Shadow Poison releases into Disruption via ToggleAuto, blocked while Hexed.
    let (mut s2, [caster, target]) = ad_arena(
        [
            kit(
                0,
                [Ab::SHADOW_POISON, Ab::DISRUPTION, Ab::FROSTBITE],
                Ab::TIME_LAPSE,
            ),
            kit(1, [Ab::STORM_BOLT, Ab::HEX, Ab::WARCRY], Ab::GODS_STRENGTH),
        ],
        [
            Seat::rad(HeroId::WEAVER).at(ARENA_WEST).level(18),
            Seat::dire(HeroId::SVEN)
                .at(offset(ARENA_WEST, 200, 0))
                .level(18),
        ],
    )
    .wtf(true)
    .build();
    learn_each(&mut s2, caster, 2);
    learn_each(&mut s2, target, 2);
    s2.hero(caster).cast_on(Ab::DISRUPTION, target).until_cast();
    s2.wait_status(target, StatusFlags::OUT_OF_GAME);
    s2.hero(caster)
        .cast_on(Ab::SHADOW_POISON, offset(ARENA_WEST, 200, 0))
        .until_effect(target, Ef::SHADOW_DEMON_SHADOW_POISON);
    let hp_before = s2.view(target).hp;
    toggle_auto_slot(&mut s2, caster, AbilitySlot::of::<0>());
    s2.wait_effect_end(target, Ef::SHADOW_DEMON_SHADOW_POISON);
    assert!(s2.view(target).hp < hp_before);

    s2.wait_status_end(target, StatusFlags::OUT_OF_GAME);
    s2.hero(caster)
        .cast_on(Ab::SHADOW_POISON, offset(ARENA_WEST, 200, 0))
        .until_effect(target, Ef::SHADOW_DEMON_SHADOW_POISON);
    s2.hero(target)
        .cast_on(Ab::HEX, caster)
        .until_effect(caster, Ef::LION_VOODOO);

    let hp_cc = s2.view(target).hp;
    let s0 = AbilitySlot::of::<0>();
    s2.hero(caster)
        .try_order(Order::ToggleAuto { slot: s0 })
        .expect_rejected(RejectReason::Disabled);
    s2.expect_effect(target, Ef::SHADOW_DEMON_SHADOW_POISON);
    assert_eq!(s2.view(target).hp, hp_cc);

    s2.wait_effect_end(caster, Ef::LION_VOODOO);
    let hp_pre = s2.view(target).hp;
    toggle_auto_slot(&mut s2, caster, s0);
    s2.wait_effect_end(target, Ef::SHADOW_DEMON_SHADOW_POISON);
    assert!(s2.view(target).hp < hp_pre);
}

#[test]
fn ad_slot_stability_eyes_in_the_forest_and_learn_refusals() {
    // 1. Eyes in the Forest casts from standard slot in a full 8-slot bar.
    let (mut s, [axe, _]) = ad_one(
        [Ab::RAZE_NEAR, Ab::DEATH_PULSE, Ab::BERSERKERS_CALL],
        Ab::OVERGROWTH,
        Seat::rad(HeroId::AXE).at(ARENA_WEST),
    )
    .build();
    let before = bar(&s, axe);
    s.hero(axe).shard();
    let after = bar(&s, axe);
    assert_eq!(
        (after.len(), &after[..6]),
        (MAX_ABILITY_SLOTS, &before[..6])
    );
    let tree_at = offset(ARENA_WEST, 90, 0);
    s.plant_tree(axe, tree_at);
    let charges0 = s.view(axe).ability(Ab::EYES_IN_THE_FOREST).charges();
    s.hero(axe)
        .cast_on(Ab::EYES_IN_THE_FOREST, tree_at)
        .until_cast();
    let ab = s.view(axe).ability(Ab::EYES_IN_THE_FOREST);
    assert!(
        !ab.cooldown_left().is_zero()
            || ab.charges() < charges0
            || !ab.charge_restore_left().is_zero()
    );

    // 2. Learn refuses Shard children but raises all 3 Shadowrazes from Raze Far.
    let (mut s2, [axe2, _]) = ad_one(
        [Ab::RAZE_NEAR, Ab::DEATH_PULSE, Ab::BERSERKERS_CALL],
        Ab::NOTHL_PROJECTION,
        Seat::rad(HeroId::AXE).level(20).shard(),
    )
    .build();
    let ds_slot = s2.view(axe2).ability_slot(Ab::DEATH_SEEKER);
    assert_cannot_learn(&mut s2, axe2, ds_slot);
    let far = s2.view(axe2).ability_slot(Ab::RAZE_FAR);
    learn_slot(&mut s2, axe2, far);
    for id in [Ab::RAZE_NEAR, Ab::RAZE_MID, Ab::RAZE_FAR] {
        assert_eq!(s2.view(axe2).ability_level(id), Some(1));
    }
}

#[test]
fn ad_slot_stability_freezing_field_and_enchantress_shard_scepter() {
    // 1. Scepter Freezing Field Stop overlays slot 3 without shifting other drafted slots.
    let (mut s, [es, _]) = ad_one(
        [Ab::RAZE_NEAR, Ab::DEATH_PULSE, Ab::FROSTBITE],
        Ab::FREEZING_FIELD,
        Seat::rad(HeroId::EMBER_SPIRIT).level(30).shard().scepter(),
    )
    .build();
    learn(&mut s, es, 3);
    let first = bar(&s, es);
    assert_eq!(
        (first.len(), first[3]),
        (MAX_ABILITY_SLOTS, Ab::FREEZING_FIELD)
    );

    cast_s(&mut s, es, 3, Target::None);
    wait_slot(&mut s, es, 3, Ab::FREEZING_FIELD_STOP);
    let active = bar(&s, es);
    assert!(
        (0..MAX_ABILITY_SLOTS)
            .filter(|&i| i != 3)
            .all(|i| active[i] == first[i])
    );
    s.advance(1.1.s());
    cast_s(&mut s, es, 3, Target::None);
    wait_slot(&mut s, es, 3, Ab::FREEZING_FIELD);

    // 2. Drafted Enchantress kit keeps projected slots stable with both Shard & Scepter.
    let (mut s2, [pudge, axe]) = ad_arena(
        [
            kit(
                0,
                [Ab::RAZE_NEAR, Ab::ENCHANT, Ab::ARC_LIGHTNING],
                Ab::UNTOUCHABLE,
            ),
            kit(
                1,
                [Ab::FIRESTORM, Ab::PIT_OF_MALICE, Ab::ATROPHY_AURA],
                Ab::DARK_PORTAL,
            ),
        ],
        [
            Seat::rad(HeroId::PUDGE).at(ARENA_WEST).level(30),
            Seat::dire(HeroId::AXE)
                .at(offset(ARENA_WEST, 280, 0))
                .level(30),
        ],
    )
    .build();
    for slot in 0..3u8 {
        learn_n(&mut s2, pudge, slot, 4);
    }
    learn_n(&mut s2, pudge, 3, 2);
    let parent_slot = bar_map(&s2, pudge)[&Ab::UNTOUCHABLE];

    s2.hero(pudge).shard();
    let shard = bar_map(&s2, pudge);
    assert_eq!(shard[&Ab::BUNNY_HOP], parent_slot);
    assert!(!shard.contains_key(&Ab::LITTLE_FRIENDS));

    s2.hero(pudge).scepter();
    let both = bar_map(&s2, pudge);
    assert_eq!(both.len(), MAX_ABILITY_SLOTS);
    assert!(both.contains_key(&Ab::LITTLE_FRIENDS) && both.contains_key(&Ab::LIGHTNING_HANDS));
    assert_eq!(
        s2.view(pudge).abilities[usize::from(parent_slot.index())].learnable(),
        Some(true)
    );
    learn_slot(&mut s2, pudge, parent_slot);
    assert_eq!(
        s2.view(pudge).abilities[usize::from(parent_slot.index())].learnable(),
        Some(false)
    );
    assert_cannot_learn(&mut s2, pudge, parent_slot);

    let foe = Target::Unit(s2.entity_of(pudge, axe).unwrap());
    for (ab, tgt) in [
        (Ab::ENCHANT, foe),
        (Ab::ARC_LIGHTNING, foe),
        (Ab::LITTLE_FRIENDS, foe),
        (Ab::BUNNY_HOP, Target::None),
    ] {
        cast_slot(&mut s2, pudge, both[&ab], tgt);
        s2.wait_until(1.5.s(), "projected bar ability casts", |s| {
            !s.view(pudge).ability_ready(ab)
        });
    }
}

#[test]
fn ad_slot_stability_sun_ray_and_rollup_active_swaps() {
    let (mut s, [p, _]) = ad_one(
        [Ab::SUN_RAY, Ab::ARC_LIGHTNING, Ab::SHALLOW_GRAVE],
        Ab::GYROSHELL,
        Seat::rad(HeroId::PUDGE).at(ARENA_WEST).level(25),
    )
    .build();
    learn(&mut s, p, 0);
    let start = s.view(p).pos;
    cast_s(&mut s, p, 0, Target::Pos(offset(start, 400, 0)));
    wait_slot(&mut s, p, 0, Ab::SUN_RAY_STOP);
    s.hero(p).move_to(offset(start, 500, 0));
    s.advance(500.ms());
    assert_eq!(s.view(p).pos, start);

    s.hero(p).scepter().shard();
    let cur = bar(&s, p);
    assert!(
        cur[0] == Ab::SUN_RAY_STOP
            && cur.contains(&Ab::LIGHTNING_HANDS)
            && cur.contains(&Ab::ROLLUP)
    );

    cast_s(&mut s, p, 0, Target::None);
    wait_slot(&mut s, p, 0, Ab::SUN_RAY);
    let rollup = s.view(p).ability_slot(Ab::ROLLUP);
    let idx = usize::from(rollup.index());
    cast_slot(&mut s, p, rollup, Target::None);
    wait_slot(&mut s, p, idx, Ab::ROLLUP_STOP);
    cast_slot(&mut s, p, rollup, Target::None);
    wait_slot(&mut s, p, idx, Ab::ROLLUP);
}

#[test]
fn ad_monkey_king_transfiguration_mischief_axes_and_song_cancel() {
    // 1. Monkey King: learning Transfiguration levels Wukong's Command; Mischief & Whirling Axes swap cleanly.
    let (mut s, [mk, _]) = ad_one(
        [Ab::TREE_DANCE, Ab::RAZE_NEAR, Ab::WHIRLING_AXES_RANGED],
        Ab::WUKONGS_COMMAND,
        Seat::rad(HeroId::MONKEY_KING).at(ARENA_WEST).level(18),
    )
    .build();
    learn_each(&mut s, mk, 4);
    let ult = s.view(mk).ability_slot(Ab::WUKONGS_COMMAND);
    cast_slot(&mut s, mk, ult, Target::Pos(ARENA_WEST));
    wait_slot(&mut s, mk, usize::from(ult.index()), Ab::TRANSFIGURATION);
    learn_slot(&mut s, mk, ult);
    s.hero(mk).at(offset(ARENA_WEST, 1200, 0));
    wait_slot(&mut s, mk, usize::from(ult.index()), Ab::WUKONGS_COMMAND);
    assert_eq!(s.view(mk).ability_level(Ab::WUKONGS_COMMAND), Some(2));

    let mischief = s.view(mk).ability_slot(Ab::MISCHIEF);
    cast_slot(&mut s, mk, mischief, Target::None);
    assert_eq!(bar(&s, mk)[usize::from(mischief.index())], Ab::UNTRANSFORM);
    cast_slot(&mut s, mk, mischief, Target::None);
    assert_eq!(bar(&s, mk)[usize::from(mischief.index())], Ab::MISCHIEF);

    let axes = s.view(mk).ability_slot(Ab::WHIRLING_AXES_RANGED);
    toggle_auto_slot(&mut s, mk, axes);
    assert_eq!(
        bar(&s, mk)[usize::from(axes.index())],
        Ab::WHIRLING_AXES_MELEE
    );
    cast_slot(&mut s, mk, axes, Target::None);
    s.wait_until(0.5.s(), "Whirling Axes Melee CD", |s| {
        !s.view(mk).ability_ready(Ab::WHIRLING_AXES_MELEE)
    });

    // 2. Song of the Siren cancel reuses its slot in an 8-ability draft with Reel In & Death Seeker.
    let (mut s2, [p, _]) = ad_one(
        [Ab::RAZE_NEAR, Ab::ENSNARE, Ab::DEATH_PULSE],
        Ab::SONG_OF_THE_SIREN,
        Seat::rad(HeroId::PUDGE).level(30),
    )
    .build();
    learn(&mut s2, p, 1);
    learn(&mut s2, p, 3);
    let initial = bar(&s2, p);
    s2.hero(p).shard();
    let upgraded = bar(&s2, p);
    assert_eq!(
        (upgraded.len(), &upgraded[..initial.len()]),
        (MAX_ABILITY_SLOTS, initial.as_slice())
    );
    assert!(upgraded.contains(&Ab::DEATH_SEEKER));

    cast_s(&mut s2, p, 3, Target::None);
    wait_slot(&mut s2, p, 3, Ab::SONG_OF_THE_SIREN_CANCEL);
    s2.wait_until(1.5.s(), "Song cancel cooldown ready", |s| {
        s.view(p).ability_ready(Ab::SONG_OF_THE_SIREN_CANCEL)
    });
    cast_s(&mut s2, p, 3, Target::None);
    s2.wait_until(1.s(), "Song restored", |s| bar(s, p) == upgraded);
}

#[test]
fn ad_visage_familiar_upgrade_orders() {
    for shard_first in [true, false] {
        let (mut s, [v, _]) = ad_one(
            [Ab::GRAVEKEEPERS_CLOAK, Ab::GRAVE_CHILL, Ab::FLAK_CANNON],
            Ab::SUMMON_FAMILIARS,
            Seat::rad(HeroId::VISAGE).level(25).max_abilities(),
        )
        .build();
        let initial = bar(&s, v);
        let cmd_slot = s.view(v).ability_slot(Ab::STONE_FORM_SELF_CAST);
        let grant = |s: &mut TestServer, is_shard: bool| {
            if is_shard {
                s.hero(v).shard();
            } else {
                s.hero(v).scepter();
            }
        };
        grant(&mut s, shard_first);
        assert_eq!(&bar(&s, v)[..initial.len()], initial.as_slice());
        grant(&mut s, !shard_first);
        let final_bar = bar(&s, v);
        assert_eq!(
            (final_bar.len(), &final_bar[..initial.len()]),
            (MAX_ABILITY_SLOTS, initial.as_slice())
        );
        assert!(final_bar.contains(&Ab::CLOAK_STONE_FORM) && final_bar.contains(&Ab::SIDE_GUNNER));

        cast_s(&mut s, v, 3, Target::None);
        s.advance(300.ms());
        cast_slot(&mut s, v, cmd_slot, Target::None);
        s.hero(v).cast(Ab::CLOAK_STONE_FORM).until_cast();
        s.expect_cooldown(v, Ab::CLOAK_STONE_FORM);
    }
}

#[test]
fn ad_shadowraze_familiar_8_slot_limit_and_kez_sai_on_foreign_body() {
    let (s, [p, _]) = ad_one(
        [Ab::GRAVEKEEPERS_CLOAK, Ab::GRAVE_CHILL, Ab::RAZE_NEAR],
        Ab::SUMMON_FAMILIARS,
        Seat::rad(HeroId::PUDGE)
            .level(25)
            .max_abilities()
            .shard()
            .scepter(),
    )
    .build();
    let p_bar = bar(&s, p);
    assert_eq!(
        (p_bar.len(), p_bar[7]),
        (MAX_ABILITY_SLOTS, Ab::CLOAK_STONE_FORM)
    );
    assert!(p_bar.contains(&Ab::STONE_FORM_SELF_CAST));

    let (s2, [axe, _]) = ad_one(
        [Ab::ECHO_SLASH, Ab::GRAPPLING_CLAW, Ab::KAZURAI_KATANA],
        Ab::RAPTOR_DANCE,
        Seat::rad(HeroId::AXE).level(18).max_abilities(),
    )
    .build();
    let a_bar = bar(&s2, axe);
    for (id, lvl) in [
        (Ab::FALCON_RUSH, 4u8),
        (Ab::TALON_TOSS, 4),
        (Ab::SHODO_SAI, 4),
        (Ab::RAVENS_VEIL, 3),
    ] {
        assert!(a_bar.contains(&id) && s2.view(axe).ability_level(id) == Some(lvl));
    }
}

#[test]
fn ad_planar_pocket_redirect_spends_original_caster_charge() {
    let (mut s, [bs, sb, sven]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(12)
            .learn(Ab::RUPTURE, 2)
            .scepter(),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .east(350)
            .level(12)
            .shard(),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .build();
    s.hero(sb).cast_on(Ab::PLANAR_POCKET, sven).until_cast();
    let charges0 = s.view(bs).ability(Ab::RUPTURE).charges();
    assert!(charges0 > 0);
    s.hero(bs)
        .cast_on(Ab::RUPTURE, sven)
        .until_effect(sb, Ef::BLOODSEEKER_RUPTURE);
    s.expect_no_effect(sven, Ef::BLOODSEEKER_RUPTURE);
    assert_eq!(s.view(bs).ability(Ab::RUPTURE).charges(), charges0 - 1);
}

#[test]
fn ad_lina_drafted_battle_hunger_and_counter_helix() {
    let (mut s, [lina, axe]) = ad_arena(
        [
            kit(
                0,
                [Ab::BATTLE_HUNGER, Ab::COUNTER_HELIX, Ab::BERSERKERS_CALL],
                Ab::CULLING_BLADE,
            ),
            kit(
                1,
                [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY],
                Ab::GODS_STRENGTH,
            ),
        ],
        [
            Seat::rad(HeroId::LINA).at(ARENA_WEST).level(10),
            Seat::dire(HeroId::AXE)
                .at(offset(ARENA_WEST, 120, 0))
                .level(10)
                .items(["item_hyperstone", "item_hyperstone"]),
        ],
    )
    .build();
    let axe_id = s.entity_of(lina, axe).unwrap();
    learn(&mut s, lina, 0);
    learn_n(&mut s, lina, 1, 4);
    s.hero(lina)
        .cast_on(Ab::BATTLE_HUNGER, axe)
        .until_effect(axe, Ef::BATTLE_HUNGER);

    let axe_hp0 = s.view(axe).hp;
    let cp = s.checkpoint();
    s.hero(axe).attack(lina);
    s.wait_until(5.s(), "Counter Helix procs on Lina", |s| {
        s.events_for(lina).since(cp).find(|ev| {
            matches!(ev, EventKind::Damaged { target, amount, kind: DamageKind::Pure, .. } if *target == axe_id && *amount >= 155)
        }).is_some()
    });
    assert!(s.view(axe).hp <= axe_hp0 - 150);
}

#[test]
fn ad_queued_cast_slot_stability_and_nothl_projection_return() {
    let (mut s, [pa, axe]) = ad_solo(
        [Ab::BRAIN_SAP, Ab::SHADOW_STEP, Ab::NIGHTMARE],
        Ab::HAUNT,
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .at(ARENA_WEST)
            .level(30)
            .max_abilities(),
        Seat::dire(HeroId::AXE).at(offset(ARENA_WEST, 300, 0)),
    )
    .order_delay(0, 100.ms())
    .build();
    s.hero(pa)
        .cast_on(Ab::NIGHTMARE, axe)
        .until_effect(axe, Ef::BANE_NIGHTMARE);
    let end_slot = s.view(pa).ability_slot(Ab::NIGHTMARE_END);
    s.hero(pa).move_to(offset(ARENA_WEST, 0, 150));
    s.hero(pa).order_queued(Order::Cast {
        slot: end_slot,
        target: Target::None,
    });
    s.hero(pa).scepter();
    s.wait_effect_end(axe, Ef::BANE_NIGHTMARE);

    let (mut s2, [axe2, _]) = ad_one(
        [Ab::RAZE_NEAR, Ab::METAMORPHOSIS, Ab::BREATHE_FIRE],
        Ab::NOTHL_PROJECTION,
        Seat::rad(HeroId::AXE)
            .at(ARENA_WEST)
            .level(25)
            .max_abilities()
            .scepter()
            .shard(),
    )
    .build();
    cast_s(&mut s2, axe2, 3, Target::Pos(offset(ARENA_WEST, 300, 0)));
    let soul = s2.summoned(axe2, Ab::NOTHL_PROJECTION, "npc_dota_hero_axe", 0);
    assert_eq!(
        s2.unit_view(soul).ability_bar(),
        vec![
            Ab::RAZE_NEAR,
            Ab::METAMORPHOSIS,
            Ab::BREATHE_FIRE,
            Ab::NOTHL_PROJECTION_END,
            Ab::RAZE_MID,
            Ab::RAZE_FAR,
            Ab::TERROR_WAVE,
            Ab::THROUGH_THE_REALM,
        ]
    );
    assert_eq!(bar(&s2, axe2)[3], Ab::NOTHL_PROJECTION);
    s2.hero(axe2).scepter();
    for bar in [bar(&s2, axe2), s2.unit_view(soul).ability_bar()] {
        assert!(!bar.contains(&Ab::TERROR_WAVE));
        assert!(bar.contains(&Ab::THROUGH_THE_REALM));
    }

    s2.advance(1.6.s());
    s2.unit(soul).order(Order::Cast {
        slot: AbilitySlot::new(3).expect("slot"),
        target: Target::None,
    });
    s2.wait_for_unit_gone(soul, 3.s());
    assert_eq!(bar(&s2, axe2)[3], Ab::NOTHL_PROJECTION);
    assert!(!s2.view(axe2).is_stunned());
}

#[test]
fn ad_cross_kit_matrix_first_half_preserves_innates_replay_parity_and_reset_hero() {
    assert_ad_cross_kit_matrix(&[0, 5, 11, 17]);
}

#[test]
fn ad_cross_kit_matrix_second_half_preserves_innates_replay_parity_and_reset_hero() {
    assert_ad_cross_kit_matrix(&[23, 29, 35, 41]);
}

#[test]
fn ad_drafted_books_with_hidden_innates_keep_exact_admission_parity() {
    // Drafted bodies whose base hero carries hidden innate/companion entries ahead of active
    // slots (Phoenix, Shadow Fiend, Invoker) map every projected HUD slot deterministically on
    // both client and server without needing a hidden-slot Unknown fallback.
    for hero in [HeroId::PHOENIX, HeroId::SHADOW_FIEND, HeroId::INVOKER] {
        let (mut s, [rad, dire]) = ad_solo(
            [Ab::EARTH_SPIKE, Ab::FROST_ARROWS, Ab::MANA_DRAIN],
            Ab::FINGER_OF_DEATH,
            Seat::rad(hero).at(ARENA_WEST).level(18).scepter().shard(),
            Seat::dire(HeroId::AXE)
                .at(offset(ARENA_WEST, 350, 0))
                .level(18),
        )
        .build();
        learn_each(&mut s, rad, 4);
        s.hero(rad).refresh_hero(true, true);
        let foe_id = s.view(dire).id;
        let ids = bar(&s, rad);
        for (idx, ab_id) in ids.into_iter().enumerate() {
            let slot = AbilitySlot::new(idx as u8).expect("slot");
            for target in [
                Target::None,
                Target::Unit(foe_id),
                Target::Pos(offset(ARENA_WEST, 350, 0)),
            ] {
                let order = Order::Cast { slot, target };
                let verdict = s.hero(rad).assert_exact_parity(order);
                assert_ne!(
                    verdict,
                    dotaoss_core::admission::Verdict::Unknown(
                        dotaoss_core::admission::UnknownReason::HiddenState
                    ),
                    "hero {hero:?} slot {idx} ({ab_id:?}) must not fall back to Unknown(HiddenState)",
                );
            }
            let auto_verdict = s.hero(rad).assert_exact_parity(Order::ToggleAuto { slot });
            assert_ne!(
                auto_verdict,
                dotaoss_core::admission::Verdict::Unknown(
                    dotaoss_core::admission::UnknownReason::HiddenState
                ),
                "hero {hero:?} slot {idx} ({ab_id:?}) ToggleAuto must not fall back to Unknown(HiddenState)",
            );
        }
    }
}

/// Largo's innate lengthens the buffs he gives, a drafted Warpath included: each stack holds for
/// the lengthened time, and the buff that bears them never tells more time left than its length.
#[test]
fn ad_warpath_stacks_hold_for_the_time_encore_lengthens_them_to() {
    // `stack_duration` of the first rank: 16 seconds.
    let plain = 16 * dotaoss_core::rules::TICKS_PER_SECOND;
    let (mut s, [largo, _]) = ad_one(
        [Ab::QUILL_SPRAY, Ab::STORM_BOLT, Ab::WARCRY],
        Ab::WARPATH,
        Seat::rad(HeroId::LARGO)
            .level(20)
            .learn(Ab::QUILL_SPRAY, 1)
            .learn(Ab::WARPATH, 1),
    )
    .passive()
    .build();
    s.advance(100.ms());
    let clock = |s: &TestServer| {
        s.view(largo)
            .effect(Ef::BRISTLEBACK_WARPATH)
            .and_then(|effect| effect.time)
            .expect("Largo holds Warpath stacks")
    };
    s.hero(largo).cast(Ab::QUILL_SPRAY).until_cast();
    let first = clock(&s);
    assert!(first.total.count() > plain, "{first:?} against {plain}");
    assert!(first.left <= first.total, "{first:?}");

    s.advance(4.s());
    s.hero(largo).refresh_hero(true, true);
    s.hero(largo).cast(Ab::QUILL_SPRAY).until_cast();
    let second = clock(&s);
    assert_eq!(second.total, first.total);
    assert_eq!(second.left, first.left);
    assert_eq!(
        s.view(largo).effect_stacks(Ef::BRISTLEBACK_WARPATH),
        Some(2)
    );
    s.advance(s.ticks_to_dur(Ticks::new(second.left.count() - 2)));
    assert_eq!(
        s.view(largo).effect_stacks(Ef::BRISTLEBACK_WARPATH),
        Some(1)
    );
    s.advance(s.ticks_to_dur(Ticks::new(3)));
    assert!(!s.view(largo).has_effect(Ef::BRISTLEBACK_WARPATH));
}
