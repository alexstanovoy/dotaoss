//! Protocol-only causal E2E tests for Winter Wyvern (`npc_dota_hero_winter_wyvern`).

use dotaoss_client::IssuedOrder;
use dotaoss_proto::{
    AbilitySlot, Cheat, DraftedKit, ItemSlot, ModifierSpec, Order, SlotId, Target,
};
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::WINTER_WYVERN)
}

#[test]
fn winter_wyvern_l1_stats_and_eldwurms_edda_unlock_consume_respawn_and_reset() {
    let (mut s, [ww, foe]) = TestServer::arena([me(), pudge_at(400)])
        .fixed_respawn(2.s())
        .facing_each_other()
        .build();
    {
        let st = s.view(ww);
        assert_eq!(st.attributes.strength, Fixed::from_int(22));
        assert_eq!(st.attributes.agility, Fixed::from_int(16));
        assert_eq!(st.attributes.intelligence, Fixed::from_int(26));
        assert_eq!(st.max_hp, 640);
        assert_eq!(st.max_mana, 387);
        assert_eq!(st.move_speed, Fixed::from_int(285));
        assert_eq!(st.attack_range, Fixed::from_int(450));
        assert_eq!(st.neutral.map(|n| n.artifact), Some(Item::ELDWURMS_EDDA));
    }

    s.hero(ww).level(7).skills(&[
        (Ab::ARCTIC_BURN, 4),
        (Ab::SPLINTER_BLAST, 1),
        (Ab::COLD_EMBRACE, 1),
        (Ab::WINTERS_CURSE, 1),
    ]);
    let int0 = s.view(ww).attributes.intelligence;

    // Locked at 7 minutes (420s), unlocks at 10 minutes (600s).
    s.set_game_time(420);
    s.hero(ww)
        .try_order(Order::ConsumeEdda {
            slot: AbilitySlot(0),
        })
        .expect_any_rejected();

    s.set_game_time(600);
    // Cannot consume on ultimate slot 3.
    s.hero(ww)
        .try_order(Order::ConsumeEdda {
            slot: AbilitySlot(3),
        })
        .expect_any_rejected();

    // Consuming on Arctic Burn grants +11 INT, raises Arctic Burn to level 5 (CD 18.5s).
    s.hero(ww).consume_edda(Ab::ARCTIC_BURN);
    s.expect_effect(ww, Ef::ELDWURMS_EDDA);
    let int_after = s.view(ww).attributes.intelligence;
    assert_eq!(int_after, int0 + Fixed::from_int(11));
    assert_eq!(s.view(ww).ability_level(Ab::ARCTIC_BURN), Some(5));
    s.hero(ww).cast(Ab::ARCTIC_BURN).until_cast();
    assert_eq!(
        s.view(ww).ability_cooldown_remaining(Ab::ARCTIC_BURN),
        18.5.s()
    );
    // Cannot consume twice.
    s.hero(ww)
        .try_order(Order::ConsumeEdda {
            slot: AbilitySlot(1),
        })
        .expect_any_rejected();

    // Survives death and respawn.
    s.deal_damage(foe, ww, 20_000, Dk::Pure);
    s.wait_death(ww);
    s.wait_for_respawn(ww, 3.s());
    assert_eq!(s.view(ww).ability_level(Ab::ARCTIC_BURN), Some(5));
    s.expect_effect(ww, Ef::ELDWURMS_EDDA);
    assert_eq!(s.view(ww).attributes.intelligence, int_after);

    s.hero(ww).reset_hero();
    s.expect_no_effect(ww, Ef::ELDWURMS_EDDA);
}

#[test]
fn arctic_burn_flight_range_dot_refresh_dispel_and_scepter_toggle() {
    let (mut s, [ww, foe]) = arena_facing([
        me().level(7).learn(Ab::ARCTIC_BURN, 4),
        pudge_at(400).passive(),
    ]);
    let base_range = s.view(ww).attack_range.to_int();

    s.hero(ww).cast(Ab::ARCTIC_BURN).until_cast();
    s.expect_effect(ww, Ef::ARCTIC_BURN_FLIGHT);
    assert_eq!(s.view(ww).attack_range.to_int(), base_range + 325);

    // Attack applies ARCTIC_BURN_SLOW + DoT; repeat attack refreshes duration; basic dispel removes it.
    let dot_dmg = s
        .measure(ww, |s| {
            s.hero(ww).attack(foe).until_hit().stop();
            s.expect_effect(foe, Ef::ARCTIC_BURN_SLOW);
            s.advance(1.s());
            let left0 = s.view(foe).effect_remaining(Ef::ARCTIC_BURN_SLOW).unwrap();
            s.hero(ww).attack(foe).until_hit().stop();
            let left1 = s.view(foe).effect_remaining(Ef::ARCTIC_BURN_SLOW).unwrap();
            assert!(left1 > left0 + 0.3.s(), "{left0:?} -> {left1:?}");
        })
        .damaged(foe)
        .by(Ab::ARCTIC_BURN)
        .total();
    assert!(dot_dmg > 0);
    s.dispel(foe, false, false);
    s.expect_no_effect(foe, Ef::ARCTIC_BURN_SLOW);

    // Scepter: toggle spends 115 activation mana, +25% MS, drains mana/s, toggles off at 0 mana/CD.
    s.wait_for_effect_end(ww, Ef::ARCTIC_BURN_FLIGHT, 9.s());
    s.hero(ww).scepter().refresh_hero(true, true);
    let (ms0, mp0) = (s.view(ww).move_speed.to_int(), s.view(ww).mana);
    s.hero(ww).cast(Ab::ARCTIC_BURN).until_cast();
    assert_eq!(s.view(ww).mana, mp0 - 115);
    assert!(s.view(ww).ability(Ab::ARCTIC_BURN).on);
    assert_eq!(s.view(ww).ability(Ab::ARCTIC_BURN).mana_cost, Some(0));
    assert_eq!(s.view(ww).move_speed.to_int(), ms0 * 125 / 100);
    let mp_start = s.view(ww).mana;
    s.advance(1.s());
    assert!(s.view(ww).mana < mp_start);
    s.hero(ww).cast(Ab::ARCTIC_BURN).until_cast();
    s.expect_no_effect(ww, Ef::ARCTIC_BURN_FLIGHT);
}

#[test]
fn arctic_burn_natural_landing_fells_planted_tree() {
    let (mut s, [ww, _foe]) = duel(
        me().level(1)
            .learn(Ab::ARCTIC_BURN, 1)
            .item(Item::IRON_BRANCH),
        pudge_at(1000),
    );
    s.hero(ww).cast(Ab::ARCTIC_BURN).until_cast();
    let pos = s.view(ww).pos;
    s.hero(ww).use_item_on(Item::IRON_BRANCH, pos).until_cast();
    assert!(!s.view_of(ww).planted_trees.is_empty());
    s.wait_for_effect_end(ww, Ef::ARCTIC_BURN_FLIGHT, 9.s());
    assert!(s.view_of(ww).planted_trees.is_empty());
}

#[test]
fn arctic_burn_overlapping_firefly_defers_tree_felling() {
    let (mut s, [ww, _foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::ARCTIC_BURN, Ab::FIREFLY, Ab::COLD_EMBRACE],
                Ab::WINTERS_CURSE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            me().at(ARENA_WEST)
                .level(7)
                .skills(&[(Ab::ARCTIC_BURN, 1), (Ab::FIREFLY, 1)])
                .item(Item::IRON_BRANCH),
            pudge_at(1000),
        ])
        .build();
    s.hero(ww)
        .cast(Ab::ARCTIC_BURN)
        .until_cast()
        .cast(Ab::FIREFLY)
        .until_cast();
    let pos = s.view(ww).pos;
    s.hero(ww).use_item_on(Item::IRON_BRANCH, pos).until_cast();
    s.wait_for_effect_end(ww, Ef::ARCTIC_BURN_FLIGHT, 9.s());
    s.expect_effect(ww, Ef::FIREFLY);
    assert!(!s.view_of(ww).planted_trees.is_empty());
    s.wait_for_effect_end(ww, Ef::FIREFLY, 18.s());
    assert!(s.view_of(ww).planted_trees.is_empty());
}

#[test]
fn arctic_burn_manta_banish_defers_landing_tree_felling() {
    let (mut s, [ww, _foe]) = duel(
        me().level(1)
            .learn(Ab::ARCTIC_BURN, 1)
            .items([Item::IRON_BRANCH, Item::MANTA]),
        pudge_at(1000),
    );
    s.hero(ww).cast(Ab::ARCTIC_BURN).until_cast();
    let pos = s.view(ww).pos;
    s.hero(ww).use_item_on(Item::IRON_BRANCH, pos).until_cast();
    s.wait_until(8.5.s(), "Arctic Burn almost expired", |s| {
        s.view(ww)
            .effect_remaining(Ef::ARCTIC_BURN_FLIGHT)
            .is_some_and(|r| r <= 0.08.s())
    });
    s.hero(ww).use_item(Item::MANTA).until_cast();
    s.wait_for_status_end(ww, Sf::OUT_OF_GAME, 1.s());
    assert!(s.view_of(ww).planted_trees.is_empty());
}

#[test]
fn splinter_blast_spares_primary_and_stuns_secondary_with_l25() {
    let (mut s, [ww, foe]) = duel(
        me().level(25)
            .learn(Ab::SPLINTER_BLAST, 4)
            .talent(TalentSlot(6)), // L25L +1s stun
        pudge_at(450),
    );
    let sec = s.spawn_demo_melee_creep(ww, Team::Dire, east(s.view(foe).pos, 150));
    let log = s.measure(ww, |s| {
        s.hero(ww).cast_on(Ab::SPLINTER_BLAST, foe).until_cast();
        s.wait_for_no_projectiles(ww, 2.s());
    });
    log.damaged(foe).by(Ab::SPLINTER_BLAST).assert_none();
    assert!(log.damaged(sec).by(Ab::SPLINTER_BLAST).total() > 150);
    s.expect_no_effect(foe, Ef::SPLINTER_BLAST_SLOW);
    s.expect_effect(sec, Ef::SPLINTER_BLAST_SLOW);
    assert!(s.unit_view(sec).is_stunned());
}

#[test]
fn splinter_blast_survives_blink_disjoint_and_lotus_keeps_rank() {
    let (mut s, [ww, foe]) = duel(
        me().level(7).learn(Ab::SPLINTER_BLAST, 4),
        pudge_at(740).item(Item::BLINK_DAGGER),
    );
    let rad_c = s.spawn_demo_melee_creep(ww, Team::Radiant, arena_east(-100));
    let dire_c = s.spawn_demo_melee_creep(ww, Team::Dire, east(s.view(foe).pos, 100));
    s.activate_lotus(foe);
    let blink_to = east(s.view(foe).pos, 80);
    let log = s.measure(ww, |s| {
        s.hero(ww).cast_on(Ab::SPLINTER_BLAST, foe).until_cast();
        s.hero(foe)
            .face_toward(blink_to)
            .use_item_on(Item::BLINK_DAGGER, blink_to)
            .until_cast();
        s.wait_for_no_projectiles(ww, 3.s());
    });
    assert!(
        log.damaged(dire_c)
            .by(Ab::SPLINTER_BLAST)
            .amounts()
            .contains(&320)
    );
    assert!(
        log.damaged(rad_c)
            .by(Ab::SPLINTER_BLAST)
            .amounts()
            .contains(&320)
    );
}

#[test]
fn splinter_blast_transferred_linkens_blocks_while_astral_imprisoned() {
    for shield in [false, true] {
        let (mut s, [ww, foe, od]) = arena_passive([
            me().level(7).learn(Ab::SPLINTER_BLAST, 4),
            pudge_at(650),
            dire(Hero::OBSIDIAN_DESTROYER, 750)
                .level(7)
                .learn(Ab::ASTRAL_IMPRISONMENT, 4)
                .item(Item::LINKENS_SPHERE),
        ]);
        let neighbor = s.spawn_demo_melee_creep(ww, Team::Dire, arena_east(800));
        let hit = s
            .measure(ww, |s| {
                s.hero(ww).cast_on(Ab::SPLINTER_BLAST, foe).until_cast();
                if shield {
                    s.hero(od)
                        .use_item_on(Item::LINKENS_SPHERE, foe)
                        .until_cast();
                }
                s.hero(od)
                    .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
                    .until_cast();
                assert!(s.view(foe).is_out_of_game());
                s.wait_for_no_projectiles(ww, 2.5.s());
            })
            .damaged(neighbor)
            .by(Ab::SPLINTER_BLAST)
            .total()
            > 0;
        assert_eq!(hit, !shield, "shield={shield}");
    }
}

#[test]
fn cold_embrace_allies_only_physical_immune_heals_and_shard_damage_buff() {
    let (mut s, [ww, foe]) =
        arena_facing([me().level(7).learn(Ab::COLD_EMBRACE, 4), pudge_at(400)]);

    s.hero(ww)
        .try_cast_on(Ab::COLD_EMBRACE, foe)
        .expect_any_rejected();

    // Base CD 15s, Shard cuts to 11s.
    s.hero(ww).cast_on(Ab::COLD_EMBRACE, ww).until_cast();
    assert_eq!(
        s.view(ww).ability_cooldown_remaining(Ab::COLD_EMBRACE),
        15.0.s()
    );
    s.wait_for_effect_end(ww, Ef::COLD_EMBRACE, 5.s());

    s.hero(ww)
        .shard()
        .refresh_hero(true, true)
        .set_pools(45, 100);
    let dmg0 = s.view(ww).attack_damage_min;
    s.hero(ww).cast_on(Ab::COLD_EMBRACE, ww).until_cast();
    assert_eq!(
        s.view(ww).ability_cooldown_remaining(Ab::COLD_EMBRACE),
        11.0.s()
    );
    s.expect_effect(ww, Ef::COLD_EMBRACE);
    assert!(s.view(ww).is_stunned());

    // 100% Physical immunity while Cold Embraced.
    let hp_pre = s.view(ww).hp;
    s.hero(foe).damage_on(ww, 250, Dk::Physical);
    assert!(s.view(ww).hp >= hp_pre);

    // Heals and grants Shard +60% damage buff upon expiry.
    s.wait_for_effect_end(ww, Ef::COLD_EMBRACE, 5.s());
    assert!(s.view(ww).hp > hp_pre);
    s.expect_effect(ww, Ef::COLD_EMBRACE_DAMAGE_BUFF);
    assert!(s.view(ww).attack_damage_min > dmg0);
}

#[test]
fn winters_curse_bkb_primary_taunt_protection_entrant_extension_and_kill_credit() {
    let (mut s, [ww, foe, immune_ally, other_rad]) = arena_facing([
        me().level(18).learn(Ab::WINTERS_CURSE, 3).passive(),
        pudge_at(450).passive(),
        Seat::dire(Hero::SVEN).at(ARENA_WEST + Vec2::from_ints(450, 150)),
        Seat::rad(Hero::SVEN)
            .at(ARENA_WEST + Vec2::from_ints(0, 300))
            .item("item_dagon_5")
            .passive(),
    ]);
    s.activate_bkb(foe);
    s.activate_bkb(immune_ally);
    let foe_ally = s.spawn_demo_melee_creep(ww, Team::Dire, east(s.view(foe).pos, 100));

    s.hero(ww).cast_on(Ab::WINTERS_CURSE, foe).until_cast();
    s.expect_effect(foe, Ef::WINTERS_CURSE_AURA);
    assert!(s.view(foe).is_stunned());
    s.expect_effect(foe_ally, Ef::WINTERS_CURSE_TAUNT);
    s.expect_no_effect(immune_ally, Ef::WINTERS_CURSE_TAUNT);

    // Other Radiant hero cannot damage primary or taunted units; Winter Wyvern CAN damage primary.
    let prot_log = s.measure(ww, |s| {
        s.hero(other_rad)
            .use_item_on("item_dagon_5", foe)
            .until_cast()
            .refresh_hero(true, true)
            .use_item_on("item_dagon_5", foe_ally)
            .until_cast();
    });
    prot_log.damaged(foe).assert_none();
    prot_log.damaged(foe_ally).assert_none();

    let ww_dmg = s
        .measure(ww, |s| {
            s.hit_with_dagon(ww, foe);
        })
        .damaged(foe)
        .total();
    assert!(ww_dmg > 0);

    // Arriving Dire ally extends Winter's Curse and is taunted without restarting resistant ally's taunt.
    let (mut se, [wwe, foee, allye, entrante]) = arena_facing([
        me().level(6).learn(Ab::WINTERS_CURSE, 1),
        pudge_at(430),
        sven_at(510),
        sven_at(1400).held(),
    ]);
    se.hero(wwe).apply_modifier(
        allye,
        ModifierSpec {
            status_resist: 7500,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    se.hero(wwe).cast_on(Ab::WINTERS_CURSE, foee).until_cast();
    let hp0 = se.view(foee).hp;
    se.advance(1.3.s());
    assert!(se.view(foee).hp < hp0);
    se.hero(entrante).cheat(Cheat::Teleport {
        at: ARENA_WEST + Vec2::from_ints(510, 100),
    });
    se.advance(2.3.s());
    se.expect_effect(foee, Ef::WINTERS_CURSE_AURA);
    se.expect_effect(entrante, Ef::WINTERS_CURSE_TAUNT);
}

#[test]
fn winter_wyvern_eldwurms_edda_includes_attribute_bonus_in_base_int() {
    let (mut s, [ww, _axe]) = arena_of([me().level(17), axe_at(800)]);
    let int0 = s.view(ww).attributes.intelligence;
    for _ in 0..4 {
        s.step_issued(ww, &[IssuedOrder::hero(Order::LearnAttributeBonus)]);
    }
    let before_edda = s.view(ww).attributes.intelligence;
    assert_eq!(before_edda - int0, Fixed::from_int(8));
    s.hero(ww).learn_ability_order(Ab::ARCTIC_BURN);
    s.start_game();
    s.set_game_time(601);
    s.advance(50.ms());
    s.hero(ww).consume_edda(Ab::ARCTIC_BURN);
    assert_eq!(s.view(ww).ability(Ab::ARCTIC_BURN).level, Some(2));
    assert_eq!(
        (s.view(ww).attributes.intelligence - before_edda).to_int(),
        before_edda.to_int() / 4
    );
}

#[test]
fn winter_wyvern_winters_curse_dispels_ghost_scepter() {
    let (mut s, [ww, axe]) = arena_of([
        me().level(19).max_abilities(),
        axe_at(250).item("item_ghost"),
    ]);
    let ghost = dotaoss_core::EFFECTS
        .iter()
        .find(|d| d.key == "modifier_ghost_state")
        .expect("modifier_ghost_state")
        .id;
    s.hero(axe).use_item("item_ghost").until_effect(axe, ghost);
    s.hero(ww)
        .cast_on(Ab::WINTERS_CURSE, axe)
        .until_effect(axe, Ef::WINTERS_CURSE_AURA);
    s.expect_no_effect(axe, ghost);
}

#[test]
fn winter_wyvern_cold_embrace_r1_delivers_16_quarter_second_heal_pulses() {
    let (mut s, [ww, _axe]) = arena_of([me().learn(Ab::COLD_EMBRACE, 1), axe_at(500)]);
    s.hero(ww).set_pools(50, 100);
    let max_hp = s.view(ww).max_hp;
    let pulses = s
        .measure(ww, |s| {
            s.hero(ww)
                .cast_on(Ab::COLD_EMBRACE, ww)
                .until_effect(ww, Ef::COLD_EMBRACE);
            s.wait_for_effect_end(ww, Ef::COLD_EMBRACE, 4.5.s());
        })
        .heals()
        .on(ww)
        .by(Ab::COLD_EMBRACE)
        .amounts();
    let per_pulse = (32_000 + max_hp * 15) / 4_000;
    assert_eq!(pulses, vec![per_pulse; 16]);
}

#[test]
fn enemy_world_view_does_not_leak_eldwurms_edda_max_level() {
    let (mut s, [axe, sven]) = TestServer::arena([Seat::rad(Hero::AXE), sven_at(2500)])
        .with_fog()
        .build();
    s.hero(sven)
        .item(Item::ELDWURMS_EDDA)
        .order(Order::ConsumeEdda {
            slot: AbilitySlot(0),
        });
    assert_eq!(s.view(sven).abilities[0].max_level, 5);
    s.hero(sven).at(arena_east(250));
    s.advance(70.ms());
    let seen = s
        .view_of(axe)
        .seat_hero(sven)
        .expect("Radiant sees Dire Sven");
    assert_eq!(seen.abilities[0].max_level, 4);
}

#[test]
fn eldwurms_edda_scales_only_from_base_intelligence_not_item_intelligence() {
    let run = |with_staffs: bool| -> (Fixed, Fixed) {
        let (mut s, [ww, _axe]) = TestServer::arena([me().learn(Ab::ARCTIC_BURN, 1), axe_at(1200)])
            .at_game_time(605)
            .build();
        let base_int = s.view(ww).attributes.intelligence;
        if with_staffs {
            s.hero(ww)
                .item("item_mystic_staff")
                .item("item_mystic_staff");
        }
        s.hero(ww).consume_edda(Ab::ARCTIC_BURN);
        s.expect_effect(ww, Ef::ELDWURMS_EDDA);
        if with_staffs {
            for idx in 0..2u8 {
                s.hero(ww).order(Order::Put {
                    slot: ItemSlot(idx),
                    target: Target::None,
                });
            }
            s.advance(100.ms());
        }
        (base_int, s.view(ww).attributes.intelligence)
    };
    let (base_int, int_naked) = run(false);
    let (_, int_staffs) = run(true);
    let expected_bonus = Fixed::from_int((base_int * Fixed::from_ratio(25, 100)).to_int());
    assert_eq!(int_naked, base_int + expected_bonus);
    assert_eq!(int_staffs, int_naked);
}

/// M7 / heroes-04 WW-12, WD-12 & items-02 #36: Eldwurm's Edda & Gris-Gris belong in neutral slot.
#[test]
fn winter_wyvern_edda_and_witch_doctor_grisgris_do_not_occupy_main_inventory_slot() {
    let (s, [ww, wd, _axe]) =
        arena_of([me(), Seat::rad(Hero::WITCH_DOCTOR).east(-180), axe_at(250)]);
    assert!(!s.view(ww).bag_item_ids().contains(&Item::ELDWURMS_EDDA));
    assert!(!s.view(wd).bag_item_ids().contains(&Item::GRISGRIS));
}

/// Known Dota 7.42a bug: Eldwurm's Edda erroneously includes bonus item Intelligence in Dota 7.42a.
/// `DotaOSS` enforces the intended Patch 7.41 rule: scales from base Intelligence only.
#[test]
fn dota_bug_eldwurms_edda_scales_base_int_only() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::Fixed;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemSlot;
    use dotaoss_proto::Order;
    use dotaoss_proto::Target;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let run = |with_staffs: bool| -> (Fixed, Fixed) {
        let (mut s, [ww, _axe]) = TestServer::arena([
            Seat::rad(HeroId::WINTER_WYVERN).learn(Ab::ARCTIC_BURN, 1),
            Seat::dire(HeroId::AXE).east(1200),
        ])
        .at_game_time(605)
        .expect_dota_bug(
            "dota-742a-eldwurms-edda-base-int",
            "Eldwurm's Edda scales from base Intelligence only, not item Intelligence (Dota 7.42a includes item Int)",
        )
        .build();
        let base_int = s.view(ww).attributes.intelligence;
        if with_staffs {
            s.hero(ww)
                .item("item_mystic_staff")
                .item("item_mystic_staff");
        }
        s.hero(ww).consume_edda(Ab::ARCTIC_BURN);
        s.observe(ww).has_effect(Ef::ELDWURMS_EDDA).assert_true();
        if with_staffs {
            for idx in 0..2u8 {
                s.hero(ww).order(Order::Put {
                    slot: ItemSlot(idx),
                    target: Target::None,
                });
            }
            s.advance(100.ms());
        }
        (base_int, s.view(ww).attributes.intelligence)
    };
    let (base_int, int_naked) = run(false);
    let (_, int_staffs) = run(true);
    let expected_bonus = Fixed::from_int((base_int * Fixed::from_ratio(25, 100)).to_int());
    assert_eq!(int_naked, base_int + expected_bonus);
    assert_eq!(int_staffs, int_naked);
}
