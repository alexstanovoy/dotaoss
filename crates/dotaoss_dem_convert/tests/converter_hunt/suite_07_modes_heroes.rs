//! converter RED parity tests (Ability Draft, complex heroes, item lifecycle, pregame reset).
//!
//! Every test builds a self-contained synthetic Source 2 `.dem` recording, converts it through
//! `dotaoss_dem_convert::convert_reader`, validates full and team-projected views through
//! `ClientSession`, and asserts a specific converter bug against live-server semantics.

use crate::support::{
    AbilitySpec, CLS_ROSHAN, CLS_SPIRIT_BEAR, DOTA_UM_SPECTATOR_UNIT_ORDERS, DeltaEnt, ExtraTick,
    HERO_AXE, HERO_ENIGMA, HERO_KEZ, HERO_LIFE_STEALER, HERO_LINA, HERO_MEEPO, HERO_MORPHLING,
    HERO_QUEEN_OF_PAIN, HERO_SNIPER, HeroSpec, ItemSpec, ModSpec, NpcSpec, ST_ACTIVE_MODIFIERS,
    SVC_UPDATE_STRING_TABLE, SyntheticDemo, TEAM_NEUTRAL, TEAM_RADIANT, Val, convert_and_validate,
    convert_and_validate_full, encode_modifier_removed, encode_order_cast_no_target,
    encode_order_train_ability, s2_pos, update_string_table,
};
use dotadem::Handle;
use dotaoss_proto::{AbilityId, HeroId, ItemId, SlotId};
use dotaoss_replay::meta::MetaRecord;

const ABILITY_DRAFT_MODE: i32 = 18;

// ---------------------------------------------------------------------------
// DC-071: Ability Draft internal/legacy hidden abilities not counted unmapped
// ---------------------------------------------------------------------------

#[test]
fn ability_draft_internal_hidden_abilities_not_counted_unmapped() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.game_mode = ABILITY_DRAFT_MODE;
    demo.give_rad_ability(30, "lina_dragon_slave", 1);
    demo.give_rad_hidden_ability(31, "templar_assassin_meditation_end", 0);
    demo.give_rad_hidden_ability(32, "antimage_counterspell_ally", 0);

    let (_decoded, stats, _) = convert_and_validate_full(demo.build());
    assert_eq!(
        stats.abilities_unmapped, 0,
        "hidden internal Ability Draft sub-abilities must not inflate abilities_unmapped"
    );
}

// ---------------------------------------------------------------------------
// DC-072: read_controllable_unit_kit omits Ability Draft gold talent prefix
// ---------------------------------------------------------------------------

#[test]
fn ability_draft_controllable_unit_ignores_gold_talents() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.game_mode = ABILITY_DRAFT_MODE;
    demo.give_rad_ability(30, "lina_dragon_slave", 1);
    let gold_tal_name = demo.add_entity_name("ad_special_bonus_gold_lvl10_l");
    demo.abilities.push(AbilitySpec::new(31, gold_tal_name, 0));

    let mut bear = NpcSpec::new(20, CLS_SPIRIT_BEAR, TEAM_RADIANT, (100.0, 0.0));
    bear.owner_handle = Handle::new(demo.rad_hero.idx, 1).raw();
    bear.player_id = 0;
    bear.abilities.push(Handle::new(31, 1).raw());
    demo.npcs.push(bear);

    let (_decoded, stats, _) = convert_and_validate_full(demo.build());
    assert_eq!(
        stats.abilities_unmapped, 0,
        "read_controllable_unit_kit must ignore ad_special_bonus_gold_lvl* like read_hero_kit"
    );
}

// ---------------------------------------------------------------------------
// DC-073: TRAIN_ABILITY order targeting Ability Draft gold talent not dropped
// ---------------------------------------------------------------------------

#[test]
fn ability_draft_train_ability_gold_talent_ignored() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.game_mode = ABILITY_DRAFT_MODE;
    demo.give_rad_ability(30, "lina_dragon_slave", 1);
    demo.give_rad_ability(31, "ad_special_bonus_gold_lvl10_l", 0);

    let train_order = encode_order_train_ability(5, demo.rad_hero.idx as i32, 31);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, train_order)],
    });

    let (_decoded, stats, _) = convert_and_validate_full(demo.build());
    assert_eq!(
        stats.orders.total_messages, 1,
        "sanity: TRAIN_ABILITY order message must be observed"
    );
    assert_eq!(
        stats.orders.unmapped_total, 0,
        "TRAIN_ABILITY on ad_special_bonus_gold_lvl* must be ignored like special_bonus_*, not unmapped: {:?}",
        stats.orders.unmapped_detail
    );
}

// ---------------------------------------------------------------------------
// DC-074: Post-talent non-networked cosmetic click after gold-only AD talents
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: is_post_talent_non_networked_ability_slot ignores ad_special_bonus_gold_lvl talents"]
fn ability_draft_cosmetic_click_after_gold_talents_ignored() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.game_mode = ABILITY_DRAFT_MODE;
    demo.give_rad_ability(30, "lina_dragon_slave", 1);
    demo.give_rad_ability(31, "ad_special_bonus_gold_lvl10_l", 0);
    demo.give_rad_ability(32, "ad_special_bonus_gold_lvl25_r", 0);
    // Slot 3 holds a non-networked seasonal/Dota Plus cosmetic ability handle (no entity created).
    let non_networked_cosmetic_idx = 99u32;
    demo.rad_hero
        .abilities
        .push(Handle::new(non_networked_cosmetic_idx, 1).raw());

    let cosmetic_click = encode_order_cast_no_target(
        5,
        demo.rad_hero.idx as i32,
        non_networked_cosmetic_idx as i32,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, cosmetic_click)],
    });

    let (_decoded, stats, _) = convert_and_validate_full(demo.build());
    assert_eq!(
        stats.orders.total_messages, 1,
        "sanity: CAST_NO_TARGET message must be observed"
    );
    assert_eq!(
        stats.orders.unmapped_total, 0,
        "non-networked cosmetic slot after ad_special_bonus_gold_lvl* must be ignored: {:?}",
        stats.orders.unmapped_detail
    );
}

// ---------------------------------------------------------------------------
// DC-075: Ability Draft hero swap during strategy time duplicates .meta picks
// ---------------------------------------------------------------------------

#[test]
fn ability_draft_hero_swap_does_not_duplicate_meta_draft() {
    // Two Radiant seats (player 0: Queen of Pain, player 2: Enigma) + one Dire seat (player 1: Axe).
    // During STRATEGY_TIME (3), players 0 and 2 swap heroes & drafted ability pools.
    let mut demo = SyntheticDemo::new(HERO_QUEEN_OF_PAIN, HERO_AXE);
    demo.game_mode = ABILITY_DRAFT_MODE;
    demo.initial_game_state = 3; // STRATEGY_TIME
    demo.base_server_tick = 1200; // 40s
    demo.game_start_time = 90.0;

    let enigma_cls = demo.register_hero_class(HERO_ENIGMA);
    let mut rad2 = HeroSpec::new(12, enigma_cls, TEAM_RADIANT, 2);
    rad2.pos = (100.0, 0.0);

    // Abilities for player 0 (slot 0 -> m_vecAbilities[0]) and player 2 (slot 0 -> m_vecAbilities[0]).
    demo.give_rad_ability(30, "queenofpain_blink", 1);
    let malefice_name = demo.add_entity_name("enigma_malefice");
    demo.abilities.push(AbilitySpec::new(31, malefice_name, 1));
    rad2.abilities.push(Handle::new(31, 1).raw());
    let rad2_h = Handle::new(rad2.idx, 1).raw();
    demo.extra_heroes.push(rad2);

    // Register player 2 in CDOTA_PlayerResource (Radiant team_slot 1).
    demo.extra_pr_fields.extend([
        (vec![0, 2, 0], Val::I32(TEAM_RADIANT)),
        (vec![0, 2, 1], Val::I32(2)),
        (vec![1, 2, 0], Val::I32(HERO_ENIGMA.valve_id)),
        (vec![1, 2, 1], Val::U32(rad2_h)),
        (vec![1, 2, 2], Val::I32(1)),
        (vec![1, 2, 3], Val::I32(1)),
        (vec![1, 2, 4], Val::I32(0)),
    ]);

    // Initial AD draft board at STRATEGY_TIME:
    //   body 0: QoP -> player 0, body 1: Axe -> player 1, body 2: Enigma -> player 2
    //   ability 0: player 0, place 0; ability 1: player 2, place 0
    demo.extra_gr_fields.extend([
        (vec![0, 9, 0, 0], Val::I32(HERO_QUEEN_OF_PAIN.valve_id)),
        (vec![0, 9, 0, 1], Val::U32(0 << 1)),
        (vec![0, 9, 1, 0], Val::I32(HERO_AXE.valve_id)),
        (vec![0, 9, 1, 1], Val::U32(1 << 1)),
        (vec![0, 9, 2, 0], Val::I32(HERO_ENIGMA.valve_id)),
        (vec![0, 9, 2, 1], Val::U32(2 << 1)),
        (vec![0, 10, 0, 0], Val::U32(0 << 1)),
        (vec![0, 10, 0, 1], Val::I32(0)),
        (vec![0, 10, 1, 0], Val::U32(2 << 1)),
        (vec![0, 10, 1, 1], Val::I32(0)),
    ]);

    // Still in STRATEGY_TIME: player 0 and player 2 swap heroes & drafted abilities!
    demo.extra_ticks.push(ExtraTick {
        server_tick: 1230,
        ops: vec![
            DeltaEnt::Update(
                1,
                vec![
                    (&[0, 9, 0, 1], Val::U32(2 << 1)),  // QoP now player 2
                    (&[0, 9, 2, 1], Val::U32(0 << 1)),  // Enigma now player 0
                    (&[0, 10, 0, 0], Val::U32(2 << 1)), // pool 0 now player 2
                    (&[0, 10, 1, 0], Val::U32(0 << 1)), // pool 1 now player 0
                ],
            ),
            DeltaEnt::Update(
                2,
                vec![
                    (&[1, 0, 0], Val::I32(HERO_ENIGMA.valve_id)),
                    (&[1, 0, 1], Val::U32(rad2_h)),
                    (&[1, 2, 0], Val::I32(HERO_QUEEN_OF_PAIN.valve_id)),
                    (&[1, 2, 1], Val::U32(Handle::new(10, 1).raw())),
                ],
            ),
        ],
        msgs: vec![],
    });
    // Transition to GAME_IN_PROGRESS past 0:00 horn.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3000,
        ops: vec![DeltaEnt::Update(1, vec![(&[0, 0], Val::I32(5))])],
        msgs: vec![],
    });

    let (_decoded, _stats, meta) = convert_and_validate_full(demo.build());
    let picks: Vec<_> = meta
        .iter()
        .filter(|r| {
            matches!(
                r,
                MetaRecord::DraftStep {
                    kind: dotaoss_replay::meta::DraftStepKind::Pick,
                    ..
                }
            )
        })
        .collect();
    let ab_picks: Vec<_> = meta
        .iter()
        .filter(|r| {
            matches!(
                r,
                MetaRecord::DraftStep {
                    kind: dotaoss_replay::meta::DraftStepKind::AbilityPick,
                    ..
                }
            )
        })
        .collect();

    assert_eq!(
        picks.len(),
        3,
        "swapping heroes in Ability Draft must not duplicate DotaPick entries: {picks:?}"
    );
    assert_eq!(
        ab_picks.len(),
        2,
        "swapping heroes in Ability Draft must not duplicate DotaAbilityPick entries: {ab_picks:?}"
    );
}

// ---------------------------------------------------------------------------
// DC-076: record_draft reads end-of-match m_vecAbilities instead of base spell
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: record_draft reads match-end m_vecAbilities slot and records undraftable sub-ability"]
fn ability_draft_meta_records_base_ability_not_end_sub_ability() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_LIFE_STEALER);
    demo.game_mode = ABILITY_DRAFT_MODE;
    demo.initial_game_state = 3; // STRATEGY_TIME
    demo.base_server_tick = 1200;
    demo.game_start_time = 90.0;

    // Radiant Lina drafts life_stealer_infest in AD ultimate place 3 -> hero m_vecAbilities[5].
    for slot in 0..5 {
        demo.give_rad_ability(30 + slot, "generic_hidden", 0);
    }
    let _infest_h = demo.give_rad_ability(35, "life_stealer_infest", 1);
    let consume_name = demo.add_entity_name("life_stealer_consume");
    demo.abilities.push(AbilitySpec::new(36, consume_name, 1));
    let consume_h = Handle::new(36, 1).raw();

    demo.extra_gr_fields.extend([
        (vec![0, 9, 0, 0], Val::I32(HERO_LINA.valve_id)),
        (vec![0, 9, 0, 1], Val::U32(0 << 1)),
        (vec![0, 9, 1, 0], Val::I32(HERO_LIFE_STEALER.valve_id)),
        (vec![0, 9, 1, 1], Val::U32(1 << 1)),
        (vec![0, 10, 0, 0], Val::U32(0 << 1)),
        (vec![0, 10, 0, 1], Val::I32(3)), // ABILITY_PLACES[3] == 5
    ]);

    // Enter GAME_IN_PROGRESS with infest still in m_vecAbilities[5].
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3000,
        ops: vec![DeltaEnt::Update(1, vec![(&[0, 0], Val::I32(5))])],
        msgs: vec![],
    });
    // At match end, Lina is mid-Infest so m_vecAbilities[5] is swapped to life_stealer_consume!
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030,
        ops: vec![DeltaEnt::Update(
            demo.rad_hero.idx,
            vec![(&[28, 5], Val::U32(consume_h))],
        )],
        msgs: vec![],
    });

    let (_decoded, _stats, meta) = convert_and_validate_full(demo.build());
    let picked_ids: Vec<AbilityId> = meta
        .iter()
        .filter_map(|r| match *r {
            MetaRecord::DraftStep {
                kind: dotaoss_replay::meta::DraftStepKind::AbilityPick,
                slot: Some(0),
                ability: Some(ability),
                ..
            } => Some(AbilityId(ability)),
            _ => None,
        })
        .collect();
    assert_eq!(
        picked_ids,
        vec![AbilityId::INFEST],
        "DotaAbilityPick must record the drafted base ability INFEST, not match-end CONSUME"
    );
}

// ---------------------------------------------------------------------------
// DC-077: Ability Draft POOF cast range omits AD_POOF_RANGE (2000) override
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: project_cast_ranges omits Ability Draft AD_POOF_RANGE override for POOF"]
fn ability_draft_poof_uses_drafted_cast_range_override() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_MEEPO);
    demo.game_mode = ABILITY_DRAFT_MODE;
    demo.initial_game_state = 3; // STRATEGY_TIME so Draft::observe sees ABILITY_DRAFT
    demo.base_server_tick = 1200;
    demo.game_start_time = 90.0;
    demo.give_rad_ability(30, "meepo_poof", 1);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3000,
        ops: vec![DeltaEnt::Update(1, vec![(&[0, 0], Val::I32(5))])],
        msgs: vec![],
    });

    let decoded = convert_and_validate(demo.build());
    let view = decoded.snapshots.last().expect("snapshot");
    let rad_hero = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Radiant hero");
    let poof = rad_hero
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::POOF)
        .expect("POOF ability");
    assert_eq!(
        poof.range(),
        Some(dotaoss_core::AD_POOF_RANGE),
        "POOF in Ability Draft must project AD_POOF_RANGE ({}), got {:?}",
        dotaoss_core::AD_POOF_RANGE,
        poof.range()
    );
}

// ---------------------------------------------------------------------------
// DC-078: compute_item_sell_price keeps 100% refund window after hero dies
// ---------------------------------------------------------------------------

#[test]
fn item_sell_price_drops_to_half_after_hero_death() {
    // Hero buys Ogre Axe (cost 1000) at t=100.0s (tick 3000), dies at t=102.0s (tick 3060)
    // where Source 2 moves `m_flPurchaseTime` backward to 10s ago (92.0), and remains dead at
    // t=104.0s (tick 3120). Both the exact death tick and subsequent ticks must sell for 50%.
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.base_server_tick = 3000; // 100.0s
    demo.game_start_time = 90.0;
    let axe_name = demo.add_entity_name("item_ogre_axe");
    let mut axe_item = ItemSpec::new(40, axe_name, 0);
    axe_item.purchased_price = 1000;
    axe_item.purchase_time = 100.0;
    axe_item.purchased_while_dead = false;
    demo.items.push(axe_item);
    demo.rad_hero.items.push((0, Handle::new(40, 1).raw()));

    // Tick 3060 (t=102.0s): Lina dies (`m_lifeState = 2`, `m_iHealth = 0`) and Source 2 pushes
    // carried Ogre Axe's `m_flPurchaseTime` back to `now - 10.0` (92.0).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3060,
        ops: vec![
            DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
            ),
            DeltaEnt::Update(40, vec![(&[8], Val::F32(92.0))]),
        ],
        msgs: vec![],
    });
    // Tick 3120 (t=104.0s): Still dead, 4s after original purchase (< 10s grace window).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3120,
        ops: vec![],
        msgs: vec![],
    });

    let decoded = convert_and_validate(demo.build());
    let alive_axe = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Radiant hero on tick 0")
        .items[0]
        .as_ref()
        .copied()
        .expect("Ogre Axe on tick 0");
    assert_eq!(
        alive_axe.sell_price(),
        Some(1000),
        "sanity: fresh Ogre Axe while alive must refund in full"
    );
    for (idx, label) in [(1, "death tick"), (2, "subsequent dead tick")] {
        let player = decoded.snapshots[idx]
            .players
            .iter()
            .find(|p| p.slot == SlotId::of::<0>())
            .expect("Radiant player");
        let item = player.kit().expect("Radiant kit while dead").items[0]
            .as_ref()
            .expect("Ogre Axe in slot 0 while dead");
        assert_eq!(item.id, ItemId::OGRE_AXE);
        assert_eq!(
            item.sell_price(),
            Some(500),
            "dying ends the 10s full-refund window on {label}; Ogre Axe must sell for 50% (500), got {:?}",
            item.sell_price()
        );
    }
}

#[test]
fn reincarnation_preserves_refund_and_disassembly_windows_and_stash_survives_real_death() {
    // Part 1: Reincarnation (Aegis / Wraith King) is not a real death and must preserve both
    // the 10-second full-refund and disassembly windows on carried items.
    {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
        demo.base_server_tick = 3000; // 100.0s
        demo.game_start_time = 90.0;

        let axe_name = demo.add_entity_name("item_ogre_axe");
        let mut axe_item = ItemSpec::new(40, axe_name, 0);
        axe_item.purchased_price = 1000;
        axe_item.purchase_time = 99.0;
        demo.items.push(axe_item);
        demo.rad_hero.items.push((0, Handle::new(40, 1).raw()));

        let lotus_name = demo.add_entity_name("item_lotus_orb");
        let mut lotus = ItemSpec::new(41, lotus_name, 0);
        lotus.purchased_price = 3850;
        lotus.purchase_time = 99.0;
        lotus.disassemblable = true;
        lotus.assembled_time = 99.0;
        demo.items.push(lotus);
        demo.rad_hero.items.push((1, Handle::new(41, 1).raw()));

        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let reinc_cls = demo.add_modifier_name("modifier_reincarnating");
        let mut reinc_mod = ModSpec::new(rad_h, 0, reinc_cls);
        reinc_mod.creation_time = 101.0;
        reinc_mod.duration = 5.0;
        let reinc_blob = reinc_mod.encode();
        let rm_reinc = encode_modifier_removed(rad_h, 0, 2);

        // Tick 3030 (t=101.0s): hero enters reincarnation (`life_state = 2` + modifier_reincarnating).
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3030,
            ops: vec![DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
            )],
            msgs: vec![(
                SVC_UPDATE_STRING_TABLE,
                update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&reinc_blob))]),
            )],
        });
        // Tick 3120 (t=104.0s): hero finishes reincarnating inside the 10s window.
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3120,
            ops: vec![DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![(&[5], Val::I32(0)), (&[6], Val::I32(800))],
            )],
            msgs: vec![(
                SVC_UPDATE_STRING_TABLE,
                update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&rm_reinc))]),
            )],
        });

        let decoded = convert_and_validate(demo.build());
        let kit = decoded.snapshots[1]
            .players
            .iter()
            .find(|p| p.slot == SlotId::of::<0>())
            .and_then(|p| p.kit())
            .expect("reincarnating hero kit");
        assert!(kit.reincarnating, "sanity: kit reports reincarnating=true");
        assert_eq!(
            kit.items[0].and_then(|i| i.sell_price()),
            Some(1000),
            "reincarnation must preserve 100% full refund while reincarnating"
        );
        assert!(
            matches!(
                kit.items[1].and_then(|i| i.disassembly()),
                Some(dotaoss_proto::Disassembly::Window { .. })
            ),
            "reincarnation must preserve disassembly window while reincarnating"
        );

        let revived = decoded.snapshots[2]
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::LINA))
            .expect("reincarnated hero");
        assert_eq!(
            revived.items[0].and_then(|i| i.sell_price()),
            Some(1000),
            "reincarnation must preserve 100% full refund after rising"
        );
        assert!(
            matches!(
                revived.items[1].and_then(|i| i.disassembly()),
                Some(dotaoss_proto::Disassembly::Window { .. })
            ),
            "reincarnation must preserve disassembly window after rising"
        );
    }

    // Part 2: Real death ends the refund window only on items carried on the body, not items
    // sitting untouched in stash that are later claimed after a quick respawn.
    {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
        demo.base_server_tick = 3000; // 100.0s
        demo.game_start_time = 90.0;

        let axe_name = demo.add_entity_name("item_ogre_axe");
        let mut body_axe = ItemSpec::new(40, axe_name, 0);
        body_axe.purchased_price = 1000;
        body_axe.purchase_time = 99.0;
        demo.items.push(body_axe);
        demo.rad_hero.items.push((0, Handle::new(40, 1).raw()));

        let blades_name = demo.add_entity_name("item_blades_of_attack");
        let mut stash_blades = ItemSpec::new(41, blades_name, 0);
        stash_blades.purchased_price = 450;
        stash_blades.purchase_time = 99.0;
        demo.items.push(stash_blades);
        demo.rad_hero.items.push((9, Handle::new(41, 1).raw()));

        // Tick 3030 (t=101.0s): genuine death; Source 2 pushes carried body_axe `m_flPurchaseTime`
        // back to `now - 10.0` (91.0) while leaving stash_blades untouched at 99.0.
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3030,
            ops: vec![
                DeltaEnt::Update(
                    demo.rad_hero.idx,
                    vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
                ),
                DeltaEnt::Update(40, vec![(&[8], Val::F32(91.0))]),
            ],
            msgs: vec![],
        });
        // Tick 3090 (t=103.0s): quick respawn + claim Blades of Attack from stash (slot 9 -> slot 1).
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3090,
            ops: vec![DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![
                    (&[5], Val::I32(0)),
                    (&[6], Val::I32(800)),
                    (&[29, 1], Val::U32(Handle::new(41, 1).raw())),
                    (&[29, 9], Val::U32(u32::MAX)),
                ],
            )],
            msgs: vec![],
        });

        let decoded = convert_and_validate(demo.build());
        let respawned = decoded.snapshots[2]
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::LINA))
            .expect("respawned hero");
        assert_eq!(
            respawned.items[0].and_then(|i| i.sell_price()),
            Some(500),
            "item carried on the body at death must remain at 50% sell price after quick respawn"
        );
        assert_eq!(
            respawned.items[1].and_then(|i| i.sell_price()),
            Some(450),
            "untouched stash item claimed after a quick respawn must retain 100% full refund"
        );
    }
}

#[test]
fn stash_item_moved_to_dead_hero_body_keeps_full_refund_and_disassembly() {
    // Items sitting in stash when the hero dies are NOT invalidated by death; moving them from
    // stash onto the dead hero's body on a subsequent dead tick must keep both 100% full refund
    // (unchanged `m_flPurchaseTime`) and `Disassembly::Window`.
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.base_server_tick = 3000; // 100.0s
    demo.game_start_time = 90.0;

    let axe_name = demo.add_entity_name("item_ogre_axe");
    let mut body_axe = ItemSpec::new(40, axe_name, 0);
    body_axe.purchased_price = 1000;
    body_axe.purchase_time = 99.0;
    demo.items.push(body_axe);
    demo.rad_hero.items.push((0, Handle::new(40, 1).raw()));

    let ghost_name = demo.add_entity_name("item_ghost");
    let mut stash_ghost = ItemSpec::new(41, ghost_name, 0);
    stash_ghost.purchased_price = 1500;
    stash_ghost.purchase_time = 99.0;
    demo.items.push(stash_ghost);
    demo.rad_hero.items.push((9, Handle::new(41, 1).raw()));

    let lotus_name = demo.add_entity_name("item_lotus_orb");
    let mut stash_lotus = ItemSpec::new(42, lotus_name, 0);
    stash_lotus.purchased_price = 3850;
    stash_lotus.purchase_time = 99.0;
    stash_lotus.disassemblable = true;
    stash_lotus.assembled_time = 99.0;
    demo.items.push(stash_lotus);
    demo.rad_hero.items.push((10, Handle::new(42, 1).raw()));

    // Tick 3030 (t=101.0s): Lina dies; Source 2 pushes only carried body_axe `m_flPurchaseTime`
    // back to 91.0, leaving stash Ghost Scepter and Lotus Orb untouched at 99.0.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030,
        ops: vec![
            DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
            ),
            DeltaEnt::Update(40, vec![(&[8], Val::F32(91.0))]),
        ],
        msgs: vec![],
    });
    // Tick 3060 (t=102.0s): Still dead; player moves Ghost Scepter (slot 9 -> 1) and Lotus Orb
    // (slot 10 -> 2) onto the dead hero's body without changing their timestamps.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3060,
        ops: vec![DeltaEnt::Update(
            demo.rad_hero.idx,
            vec![
                (&[29, 1], Val::U32(Handle::new(41, 1).raw())),
                (&[29, 2], Val::U32(Handle::new(42, 1).raw())),
                (&[29, 9], Val::U32(u32::MAX)),
                (&[29, 10], Val::U32(u32::MAX)),
            ],
        )],
        msgs: vec![],
    });
    // Tick 3330 (t=111.0s): Still dead, 12s after purchase/assembly (> 10s window expires).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3330,
        ops: vec![],
        msgs: vec![],
    });

    let decoded = convert_and_validate(demo.build());
    let kit_at = |idx: usize| {
        decoded.snapshots[idx]
            .players
            .iter()
            .find(|p| p.slot == SlotId::of::<0>())
            .and_then(|p| p.kit())
            .expect("fallen hero kit")
    };

    let kit_moved = kit_at(2);
    assert_eq!(
        kit_moved.items[0].and_then(|i| i.sell_price()),
        Some(500),
        "control: item carried on body at death must sell for 50%"
    );
    assert_eq!(
        kit_moved.items[1].and_then(|i| i.sell_price()),
        Some(1500),
        "Ghost Scepter moved from stash onto dead hero body must keep 100% full refund (1500)"
    );
    assert_eq!(
        kit_moved.items[2].and_then(|i| i.sell_price()),
        Some(3850),
        "Lotus Orb moved from stash onto dead hero body must keep 100% full refund (3850)"
    );
    assert!(
        matches!(
            kit_moved.items[2].and_then(|i| i.disassembly()),
            Some(dotaoss_proto::Disassembly::Window { .. })
        ),
        "Lotus Orb moved from stash onto dead hero body must keep Disassembly::Window, got {:?}",
        kit_moved.items[2].and_then(|i| i.disassembly())
    );

    let kit_expired = kit_at(3);
    assert_eq!(
        kit_expired.items[1].and_then(|i| i.sell_price()),
        Some(750),
        "Ghost Scepter drops to 50% once the 10-second window naturally expires"
    );
    assert_eq!(
        kit_expired.items[2].and_then(|i| i.disassembly()),
        None,
        "Lotus Orb disassembly window expires naturally after 10 seconds"
    );
}

// ---------------------------------------------------------------------------
// DC-079: Dead-hero kit.sellable_slots marks unsellable items as sellable
// ---------------------------------------------------------------------------

#[test]
fn dead_hero_sellable_slots_excludes_unsellable_items() {
    // Hero dies at t=100.0s (tick 3000) and receives the free death Town Portal Scroll in slot 15
    // (`m_iValuelessCharges = 1`, `m_flPurchaseTime = 100.0`). `compute_item_sell_price` rightly
    // returns `None`, yet `Kit::sellable_slots` sets bit 15 (`1 << 15`).
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.base_server_tick = 3000; // 100.0s
    demo.game_start_time = 90.0;
    demo.rad_hero.life_state = 2;
    demo.rad_hero.hp = 0;

    let tp_name = demo.add_entity_name("item_tpscroll");
    let mut tp = ItemSpec::new(40, tp_name, 0);
    tp.purchased_price = 100;
    tp.purchase_time = 100.0;
    tp.purchased_while_dead = true;
    tp.current_charges = 1;
    tp.valueless_charges = 1;
    demo.items.push(tp);
    demo.rad_hero.items.push((15, Handle::new(40, 1).raw()));

    let decoded = convert_and_validate(demo.build());
    let view = decoded.snapshots.last().expect("snapshot");
    let player = view
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .expect("Radiant player");
    let kit = player.kit().expect("Radiant kit while dead");
    let tp_view = kit
        .town_portal
        .as_ref()
        .expect("free TP scroll in town_portal slot while dead");
    assert_eq!(tp_view.id, ItemId::TOWN_PORTAL_SCROLL);
    assert_eq!(
        tp_view.sell_price(),
        None,
        "sanity: free death TP scroll with valueless_charges must have sell_price == None"
    );
    assert_eq!(
        kit.sellable_slots & (1 << 15),
        0,
        "Kit::sellable_slots must not mark an item with sell_price == None as sellable while dead (got mask {:#x})",
        kit.sellable_slots
    );
}

// ---------------------------------------------------------------------------
// DC-080: Dormant Curio potency scaling omitted from carried_stats cast range
// ---------------------------------------------------------------------------

#[test]
fn dormant_curio_scales_neutral_artifact_cast_range_bonus() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.give_rad_ability(30, "lina_dragon_slave", 1);
    let helm_name = demo.add_entity_name("item_helm_of_the_hivemind");
    let mut helm = ItemSpec::new(40, helm_name, 0);
    // Source 2 signals a Dormant Curio-boosted neutral artifact via m_iLevel > 1 (130% potency).
    helm.level = 2;
    demo.items.push(helm);
    demo.rad_hero.items.push((16, Handle::new(40, 1).raw()));

    let decoded = convert_and_validate(demo.build());
    let view = decoded.snapshots.last().expect("snapshot");
    let lina = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Lina");
    let slave = lina
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::DRAGON_SLAVE)
        .expect("Dragon Slave");
    let base = dotaoss_core::ability_cast_range(AbilityId::DRAGON_SLAVE, 1);
    // Helm of the Hivemind base cast_range = 120; at 130% Curio potency = 156.
    let expected = base + 156;
    assert_eq!(
        slave.range(),
        Some(expected),
        "Dormant Curio-boosted Helm of the Hivemind must grant +156 cast range (expected {expected}, got {:?})",
        slave.range()
    );
}

// ---------------------------------------------------------------------------
// DC-081: Morphling morphed into Sai-stance Kez ignores Sai attack time
// ---------------------------------------------------------------------------

#[test]
fn morphling_morphed_into_sai_kez_applies_sai_attack_time() {
    let build = |with_sai: bool| {
        let mut demo = SyntheticDemo::new(HERO_MORPHLING, HERO_KEZ);
        demo.rad_hero.agility = 30.0;
        demo.give_rad_ability(30, "kez_switch_weapons", 1);
        if with_sai {
            let sai_cls = demo.add_modifier_name("modifier_kez_sai");
            let mut m = ModSpec::new(Handle::new(demo.rad_hero.idx, 1).raw(), 0, sai_cls);
            m.duration = -1.0;
            demo.modifiers.push(m);
        }
        let decoded = convert_and_validate(demo.build());
        let view = decoded.snapshots.last().expect("snapshot");
        view.units
            .iter()
            .find(|u| u.hero == Some(HeroId::MORPHLING))
            .expect("Morphling")
            .attack_time
    };

    let katana_at = build(false);
    let sai_at = build(true);
    assert!(
        sai_at < katana_at,
        "Morphling adopting Kez Sai stance (kez_switch_weapons + modifier_kez_sai) must have faster attack_time than non-Sai ({sai_at:?} vs {katana_at:?})"
    );
}

// ---------------------------------------------------------------------------
// DC-082: reset_pregame_state on hero swap fails to clear roshan_alive_seen
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: reset_pregame_state omits roshan_alive_seen on pregame hero swap"]
fn pregame_hero_swap_clears_roshan_alive_seen() {
    // Tick 1 (PRE_GAME = 4): Radiant Lina stands next to Roshan -> roshan_alive_seen.radiant = true.
    // Tick 2 (PRE_GAME = 4): Radiant swaps hero from Lina to Sniper, back in Radiant fountain
    //                        far from Roshan (reset_pregame_state fires!).
    // Tick 3 (GAME_IN_PROGRESS = 5): Match starts; post-swap Radiant never saw Roshan!
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.initial_game_state = 4; // PRE_GAME
    demo.base_server_tick = 1200; // 40.0s
    demo.game_start_time = 90.0;
    demo.rad_hero.pos = (0.0, 0.0);
    demo.rad_hero.vision = Some((1800, 800));
    demo.dire_hero.pos = (6500.0, 6200.0);

    let sniper_cls = demo.register_hero_class(HERO_SNIPER);
    let mut swapped = HeroSpec::new(12, sniper_cls, TEAM_RADIANT, 0);
    swapped.pos = (-6800.0, -6400.0);
    swapped.vision = Some((1800, 800));

    let mut roshan = NpcSpec::new(25, CLS_ROSHAN, TEAM_NEUTRAL, (150.0, 0.0));
    roshan.hp = 6000;
    roshan.max_hp = 6000;
    demo.npcs.push(roshan);

    let swapped_fields = swapped.fields();
    let swapped_h = Handle::new(swapped.idx, 1).raw();
    let (fx, fy, fvx, fvy) = s2_pos(-6800.0, -6400.0);

    // Tick 1230 (PRE_GAME): Radiant swaps Lina -> Sniper, both heroes back in fountain;
    // hide Roshan from Radiant's m_bNPCVisibleState (clear bit 25).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 1230,
        ops: vec![
            DeltaEnt::Create(swapped.idx, sniper_cls, swapped_fields),
            DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![
                    (&[0, 0], Val::U32(fx)),
                    (&[0, 1], Val::U32(fy)),
                    (&[0, 2], Val::F32(fvx)),
                    (&[0, 3], Val::F32(fvy)),
                ],
            ),
            DeltaEnt::Update(
                2,
                vec![
                    (&[1, 0, 0], Val::I32(HERO_SNIPER.valve_id)),
                    (&[1, 0, 1], Val::U32(swapped_h)),
                ],
            ),
            // Clear Roshan (idx 25) visibility bit in CDOTA_DataRadiant (idx 3)
            DeltaEnt::Update(3, vec![(&[1, 0], Val::U64(0))]),
        ],
        msgs: vec![],
    });
    // Tick 3000 (GAME_IN_PROGRESS): Horn sounds and match starts.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3000,
        ops: vec![DeltaEnt::Update(1, vec![(&[0, 0], Val::I32(5))])],
        msgs: vec![],
    });

    let (decoded, stats, _) = convert_and_validate_full(demo.build());
    assert_eq!(
        stats.pregame_swaps_discarded, 1,
        "sanity: pregame hero swap must trigger reset_pregame_state"
    );
    let view = decoded.snapshots.last().expect("snapshot");
    let lair = view.lairs.first().expect("Roshan lair view");
    assert!(
        !lair.alive_known_by.radiant,
        "reset_pregame_state must clear roshan_alive_seen so pre-swap Roshan sight does not survive hero swap"
    );
}
