//! End-to-end Ability Draft tests: cross-hero kits, 7.42 talent gold fallback,
//! Scepter/Shard sub-abilities following drafted parents, linked buttons,
//! projected wire slot stability, standalone ultimates, Edda level-5 scaling,
//! Lotus reflection, illusions, Kez Sai actions, and Planar Pocket redirects.

use std::collections::BTreeMap;

use bota_client_core::IssuedOrder;
use bota_core::{
    AD_TALENT_GOLD, HEROES, ability_def, draftable_kit, hero_def, hero_talent_keys,
    scepter_granted_ability, shard_granted_ability, stat_talent, talent_slot_applies_to_abilities,
};
use bota_proto::{
    AbilityId as Ab, AbilitySlot, Aim, DamageKind, DraftedKit, EffectId, EventKind, Fixed, HeroId,
    ItemId, Order, RejectReason, SlotId, TalentSlot, Target, Vec2, game_limits::MAX_ABILITY_SLOTS,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, ms, secs};

fn slot_of_ability(server: &TestServer, seat: SeatHandle, id: Ab) -> AbilitySlot {
    let bar = server.view(seat).ability_bar();
    let pos = bar
        .iter()
        .position(|&a| a == id)
        .unwrap_or_else(|| panic!("ability {id:?} missing from bar: {bar:?}"));
    AbilitySlot(u8::try_from(pos).expect("slot fits u8"))
}

fn bar_map(server: &TestServer, seat: SeatHandle) -> BTreeMap<Ab, AbilitySlot> {
    server
        .view(seat)
        .abilities
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id, AbilitySlot(i as u8)))
        .collect()
}

fn learn_slot(server: &mut TestServer, seat: SeatHandle, slot: AbilitySlot) {
    server.hero(seat).order(Order::Learn { slot });
}

fn cast_slot(server: &mut TestServer, seat: SeatHandle, slot: AbilitySlot, target: Target) {
    server.hero(seat).order(Order::Cast { slot, target });
}

fn toggle_auto_slot(server: &mut TestServer, seat: SeatHandle, slot: AbilitySlot) {
    server.hero(seat).order(Order::ToggleAuto { slot });
}

#[test]
fn ad_talent_gold_fallback_vs_applicable_talents_and_unlearn_no_double_award() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
            Ab::FINGER_OF_DEATH,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::BERSERKERS_CALL, Ab::BATTLE_HUNGER, Ab::COUNTER_HELIX],
            Ab::CULLING_BLADE,
        ),
    ];
    let (mut server, [foreign, native]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 3000)
        .ability_draft(kits)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).level(25),
            SeatSpec::dire(HeroId::AXE).level(25),
        ])
        .build();

    let foreign_owned = [
        Ab::EARTH_SPIKE,
        Ab::HEX,
        Ab::MANA_DRAIN,
        Ab::FINGER_OF_DEATH,
        Ab::ONE_MAN_ARMY,
    ];
    assert_eq!(AD_TALENT_GOLD, [250, 500, 750, 1250]);

    let mut chosen = [TalentSlot(0); 4];
    for tier in 0..4u8 {
        let slot = [TalentSlot(tier * 2), TalentSlot(tier * 2 + 1)]
            .into_iter()
            .find(|&s| !talent_slot_applies_to_abilities(HeroId::AXE, s, &foreign_owned))
            .expect("Axe tier has an ability talent");
        chosen[usize::from(tier)] = slot;

        let fg0 = server.player(foreign).gold();
        server.hero(foreign).talent(slot);
        assert_eq!(
            server.player(foreign).gold() - fg0,
            AD_TALENT_GOLD[usize::from(tier)],
            "tier {tier} unowned ability talent grants fallback gold"
        );

        let ng0 = server.player(native).gold();
        server.hero(native).talent(slot);
        assert_eq!(
            server.player(native).gold(),
            ng0,
            "owned ability talent grants +0 gold"
        );
    }

    // Level 30 unlocks opposite column; unowned opposite talents pay once.
    server.hero(foreign).level(30);
    for tier in 0..4u8 {
        let opp = TalentSlot(chosen[usize::from(tier)].0 ^ 1);
        let g0 = server.player(foreign).gold();
        server.hero(foreign).talent(opp);
        let expected = if !talent_slot_applies_to_abilities(HeroId::AXE, opp, &foreign_owned) {
            AD_TALENT_GOLD[usize::from(tier)]
        } else {
            0
        };
        assert_eq!(server.player(foreign).gold() - g0, expected);
    }

    // UnlearnAbilities + re-learning ALL 8 slots must NOT double-award fallback gold!
    server.hero(foreign).unlearn_abilities();
    let g_unlearn = server.player(foreign).gold();
    for &slot in &chosen {
        server.hero(foreign).talent(slot);
    }
    for tier in 0..4u8 {
        server
            .hero(foreign)
            .talent(TalentSlot(chosen[usize::from(tier)].0 ^ 1));
    }
    assert_eq!(
        server.player(foreign).gold(),
        g_unlearn,
        "UnlearnAbilities must not allow double-dipping AD talent gold"
    );

    // ResetHero resets gold AND clears paid mask so learning tier 0 pays again.
    server.hero(foreign).reset_hero().level(25);
    let g_reset = server.player(foreign).gold();
    server.hero(foreign).talent(chosen[0]);
    assert_eq!(
        server.player(foreign).gold() - g_reset,
        AD_TALENT_GOLD[0],
        "ResetHero clears talent gold paid mask"
    );

    // Generic stat talent on a foreign-kit hero grants +0 fallback gold.
    let (stat_hero, stat_slot) = HEROES
        .iter()
        .find_map(|h| {
            let keys = hero_talent_keys(h.id)?;
            (0..8u8).find_map(|idx| {
                stat_talent(keys[usize::from(idx)]).map(|_| (h.id, TalentSlot(idx)))
            })
        })
        .expect("stat talent");
    let (mut s_srv, [s0, _s1]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 3000)
        .ability_draft(vec![
            DraftedKit::new(SlotId(0), vec![Ab::EARTH_SPIKE]),
            DraftedKit::new(SlotId(1), vec![Ab::HEX]),
        ])
        .seats([
            SeatSpec::radiant(stat_hero).level(30),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    let sg0 = s_srv.player(s0).gold();
    s_srv.hero(s0).talent(stat_slot);
    assert_eq!(s_srv.player(s0).gold(), sg0);
}

#[test]
fn ad_backtrack_talent_pays_gold_only_without_time_walk() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::TIME_WALK, Ab::TIME_DILATION, Ab::TIME_LOCK],
            Ab::CHRONOSPHERE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
            Ab::FINGER_OF_DEATH,
        ),
    ];
    let (mut server, [with_tw, without_tw]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 3000)
        .ability_draft(kits)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID).level(25),
            SeatSpec::dire(HeroId::FACELESS_VOID).level(25),
        ])
        .build();

    let g0 = server.player(with_tw).gold();
    server.hero(with_tw).talent(TalentSlot(7));
    assert_eq!(
        server.player(with_tw).gold(),
        g0,
        "Backtrack talent with Time Walk applies instead of paying gold"
    );

    let g1 = server.player(without_tw).gold();
    server.hero(without_tw).talent(TalentSlot(7));
    assert_eq!(
        server.player(without_tw).gold() - g1,
        AD_TALENT_GOLD[3],
        "Backtrack talent without Time Walk pays tier-4 fallback gold"
    );
}

#[test]
fn ad_scepter_and_shard_sub_abilities_follow_drafted_parent() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::FROSTBITE, Ab::FLAK_CANNON, Ab::EARTH_SPIKE],
            Ab::VIPER_STRIKE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::CRYSTAL_NOVA, Ab::POUNCE, Ab::HEX],
            Ab::SHADOW_DANCE,
        ),
        DraftedKit::from_picks(
            SlotId(2),
            [Ab::PARALYZING_CASK, Ab::DEATH_PULSE, Ab::SHRAPNEL],
            Ab::FREEZING_FIELD,
        ),
    ];
    let (mut server, [axe, sven, lion]) = TestServer::builder()
        .no_creeps()
        .ability_draft(kits)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).level(18),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(18),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(18),
        ])
        .build();

    assert!(!server.view(axe).ability_bar().contains(&Ab::NOSE_DIVE));
    assert!(!server.view(sven).ability_bar().contains(&Ab::DEPTH_SHROUD));
    assert!(!server.view(lion).ability_bar().contains(&Ab::CRYSTAL_CLONE));
    assert!(!server.view(lion).ability_bar().contains(&Ab::DEATH_SEEKER));

    server.hero(axe).scepter();
    server.hero(sven).shard();
    server.hero(lion).shard();
    server.advance(ms(100));

    assert!(server.view(axe).ability_bar().contains(&Ab::NOSE_DIVE));
    assert!(server.view(axe).ability_bar().contains(&Ab::SIDE_GUNNER));
    assert!(server.view(sven).ability_bar().contains(&Ab::DEPTH_SHROUD));
    assert!(server.view(lion).ability_bar().contains(&Ab::CRYSTAL_CLONE));
    assert!(server.view(lion).ability_bar().contains(&Ab::DEATH_SEEKER));

    server
        .hero(axe)
        .cast_on(Ab::NOSE_DIVE, ARENA_WEST + Vec2::from_ints(150, 0));
    server
        .hero(sven)
        .cast_on(Ab::DEPTH_SHROUD, ARENA_WEST + Vec2::from_ints(200, 0));
    server
        .hero(lion)
        .cast_on(Ab::CRYSTAL_CLONE, ARENA_WEST + Vec2::from_ints(500, 0));
    server.advance(secs(1.0));
    assert!(
        !server.view(sven).ability_ready(Ab::DEPTH_SHROUD),
        "Sven cast Shard Depth Shroud"
    );
    assert!(
        !server.view(lion).ability_ready(Ab::CRYSTAL_CLONE),
        "Lion cast Shard Crystal Clone"
    );

    assert_eq!(
        scepter_granted_ability(Ab::METAMORPHOSIS),
        Some(Ab::TERROR_WAVE)
    );
    assert_eq!(shard_granted_ability(Ab::SUNDER), Some(Ab::DEMON_ZEAL));
    assert_eq!(scepter_granted_ability(Ab::CONJURE_IMAGE), None);
    assert_eq!(shard_granted_ability(Ab::CONJURE_IMAGE), None);
}

#[test]
fn ad_shadowraze_link_standalone_ultimates_innates_lotus_and_illusions() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::RAZE_NEAR, Ab::MOON_GLAIVE, Ab::HEX],
            Ab::ECLIPSE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::BRILLIANCE_AURA, Ab::COUNTER_HELIX, Ab::CORROSIVE_SKIN],
            Ab::REQUIEM,
        ),
        DraftedKit::from_picks(
            SlotId(2),
            [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY],
            Ab::GODS_STRENGTH,
        ),
    ];
    let (mut server, [sven, pudge, axe]) = TestServer::builder()
        .no_creeps()
        .ability_draft(kits)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .facing(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(320, 0)),
        ])
        .build();

    // 1. Shadowraze 3-button link: 1 learn raises all 3!
    let sven_bar = server.view(sven).ability_bar();
    assert!(sven_bar.contains(&Ab::RAZE_NEAR));
    assert!(sven_bar.contains(&Ab::RAZE_MID));
    assert!(sven_bar.contains(&Ab::RAZE_FAR));
    learn_slot(&mut server, sven, AbilitySlot(0));
    for raze in [Ab::RAZE_NEAR, Ab::RAZE_MID, Ab::RAZE_FAR] {
        assert_eq!(server.view(sven).ability_level(raze), Some(1));
    }

    let pudge_hp0 = server.view(pudge).hp;
    cast_slot(&mut server, sven, AbilitySlot(0), Target::None);
    server.wait_until(secs(2.0), "drafted Shadowraze damages Pudge", |s| {
        s.view(pudge).hp < pudge_hp0
    });

    // 2. Standalone Eclipse without Lucent Beam fires level-1 Lucent Beams!
    server.hero(sven).level(7);
    for _ in 0..4 {
        learn_slot(&mut server, sven, AbilitySlot(1));
    }
    learn_slot(&mut server, sven, AbilitySlot(2));
    learn_slot(&mut server, sven, AbilitySlot(3));
    let pudge_hp1 = server.view(pudge).hp;
    cast_slot(&mut server, sven, AbilitySlot(3), Target::None);
    server.wait_until(secs(2.0), "standalone Eclipse damages Pudge", |s| {
        s.view(pudge).hp < pudge_hp1
    });

    // 3. Standalone Requiem without Necromastery fires base lines AND releases on death!
    server.hero(pudge).level(6);
    for slot in 0..4u8 {
        learn_slot(&mut server, pudge, AbilitySlot(slot));
    }
    assert!(
        server
            .view(pudge)
            .has_effect(EffectId::BRILLIANCE_AURA_EFFECT),
        "Pudge receives drafted Brilliance Aura"
    );
    let sven_hp0 = server.view(sven).hp;
    cast_slot(&mut server, pudge, AbilitySlot(3), Target::None);
    server.wait_until(secs(3.0), "standalone Requiem damages Sven", |s| {
        s.view(sven).hp < sven_hp0
    });

    server.hero(sven).refresh();
    let sven_hp_pre_death = server.view(sven).hp;
    server.hero(sven).destroy(pudge);
    server.wait_until(secs(2.0), "Requiem death release damages Sven", |s| {
        s.view(sven).hp < sven_hp_pre_death
    });
    server.hero(pudge).respawn();
    server.advance(ms(100));
    server.hero(pudge).at(ARENA_WEST + Vec2::from_ints(200, 0));

    // 4. Lotus Orb Echo Shell reflects drafted Lion Hex back onto Sven!
    server.hero(pudge).item(ItemId::LOTUS_ORB);
    server.hero(pudge).use_item_on(ItemId::LOTUS_ORB, pudge);
    server.advance(ms(100));
    server.hero(sven).refresh();
    server.hero(sven).cast_on(Ab::HEX, pudge);
    server.wait_for_effect(sven, EffectId::LION_VOODOO, secs(2.0));

    // 5. Manta illusions inherit drafted Moon Glaives and bounce attacks onto secondary enemy!
    server.wait_for_effect_end(sven, EffectId::LION_VOODOO, secs(5.0));
    server.hero(sven).item(ItemId::MANTA);
    server.hero(sven).use_item(ItemId::MANTA);
    server.advance(ms(300));
    let ill_id = server
        .view(sven)
        .allied_illusions_of(HeroId::SVEN)
        .next()
        .expect("Manta illusion")
        .id;
    let ill = server.unit_handle(sven, ill_id);
    let axe_hp0 = server.view(axe).hp;
    server.unit(ill).attack(pudge);
    server.wait_until(secs(3.0), "illusion Moon Glaives bounce onto Axe", |s| {
        s.view(axe).hp < axe_hp0
    });
}

#[test]
fn ad_scepter_vendetta_burrow_swap_and_poison_attack_interactions() {
    // 1. Scepter Vendetta swaps Burrow <-> Unburrow in a full 8-slot bar without shifting slots.
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::RAZE_NEAR, Ab::LIGHTNING_BOLT, Ab::HEX],
            Ab::VENDETTA,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::COUNTER_HELIX],
            Ab::DISMEMBER,
        ),
    ];
    let (mut server, [p, _d]) = TestServer::builder()
        .no_creeps()
        .ability_draft(kits)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).scepter(),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    let before = server.view(p).ability_bar();
    assert_eq!(before.len(), MAX_ABILITY_SLOTS);
    assert!(before.contains(&Ab::NIMBUS));
    assert!(before.contains(&Ab::RAZE_MID));
    assert!(before.contains(&Ab::RAZE_FAR));
    assert!(!before.contains(&Ab::UNBURROW));
    let burrow_slot = slot_of_ability(&server, p, Ab::BURROW);

    cast_slot(&mut server, p, burrow_slot, Target::None);
    server.wait_until(secs(3.0), "Burrow swaps to Unburrow", |s| {
        s.view(p).ability_bar()[usize::from(burrow_slot.0)] == Ab::UNBURROW
    });
    let mut expected = before.clone();
    expected[usize::from(burrow_slot.0)] = Ab::UNBURROW;
    assert_eq!(server.view(p).ability_bar(), expected);

    cast_slot(&mut server, p, burrow_slot, Target::None);
    server.wait_until(secs(3.0), "Unburrow restores Burrow", |s| {
        s.view(p).ability_bar() == before
    });

    // 2. Drafted Vendetta lands break + Poison Attack slow with BOTH manual cast and autocast!
    for autocast in [false, true] {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::POISON_ATTACK, Ab::LIGHTNING_BOLT, Ab::HEX],
                Ab::VENDETTA,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::COUNTER_HELIX],
                Ab::DISMEMBER,
            ),
        ];
        let (mut srv, [sniper, pudge]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SNIPER)
                    .at(ARENA_WEST)
                    .level(18)
                    .facing(ARENA_WEST + Vec2::from_ints(500, 0)),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            ])
            .build();
        learn_slot(&mut srv, sniper, AbilitySlot(0));
        for _ in 0..3 {
            learn_slot(&mut srv, sniper, AbilitySlot(3));
        }
        cast_slot(&mut srv, sniper, AbilitySlot(3), Target::None);
        srv.wait_for_effect(sniper, EffectId::NYX_VENDETTA, secs(1.0));

        if autocast {
            toggle_auto_slot(&mut srv, sniper, AbilitySlot(0));
            srv.hero(sniper).attack(pudge);
        } else {
            srv.hero(sniper).cast_on(Ab::POISON_ATTACK, pudge);
        }
        srv.wait_for_effect(pudge, EffectId::NYX_VENDETTA_BREAK, secs(2.0));
        assert!(
            srv.view(pudge)
                .has_effect(EffectId::VIPER_POISON_ATTACK_SLOW),
            "autocast={autocast}: Poison Attack slow applied alongside Vendetta break"
        );
    }
}

#[test]
fn ad_slark_essence_shift_and_barracuda_decoupled() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::DARK_PACT, Ab::POUNCE, Ab::SALTWATER_SHIV],
            Ab::SHADOW_DANCE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
            Ab::FINGER_OF_DEATH,
        ),
    ];
    let (mut server, [axe, slark]) = TestServer::builder()
        .no_creeps()
        .ability_draft(kits)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).level(6),
            SeatSpec::dire(HeroId::SLARK)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(6),
        ])
        .build();
    for slot in 0..4u8 {
        learn_slot(&mut server, axe, AbilitySlot(slot));
        learn_slot(&mut server, slark, AbilitySlot(slot));
    }

    server.hero(axe).attack(slark).until_hit();
    server.hero(axe).stop();
    assert!(
        !server.view(axe).has_effect(EffectId::ESSENCE_SHIFT_BUFF),
        "non-Slark drafting Shadow Dance does not steal Essence Shift"
    );

    server.hero(slark).attack(axe);
    server.wait_for_effect(slark, EffectId::ESSENCE_SHIFT_BUFF, secs(3.0));
    assert!(server.view(axe).has_effect(EffectId::ESSENCE_SHIFT_DEBUFF));
}

#[test]
fn ad_edda_upgrades_drafted_basics_to_level_five() {
    for (foe_hero, foreign_ab) in [
        (HeroId::SKYWRATH_MAGE, Ab::ARCANE_BOLT),
        (HeroId::LION, Ab::EARTH_SPIKE),
        (HeroId::AXE, Ab::BERSERKERS_CALL),
    ] {
        let mut wyvern_kit = draftable_kit(HeroId::WINTER_WYVERN).expect("wyvern kit");
        let mut foreign_kit = draftable_kit(foe_hero).expect("foreign kit");
        std::mem::swap(&mut wyvern_kit.basics[0], &mut foreign_kit.basics[0]);
        assert_eq!(wyvern_kit.basics[0], foreign_ab);

        let kits = vec![
            DraftedKit::from_picks(SlotId(0), wyvern_kit.basics, wyvern_kit.ultimate),
            DraftedKit::from_picks(SlotId(1), foreign_kit.basics, foreign_kit.ultimate),
        ];
        let (mut server, [wyv, foe]) = TestServer::builder()
            .no_creeps()
            .at_game_time(605)
            .ability_draft(kits)
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::WINTER_WYVERN)
                    .at(ARENA_WEST)
                    .level(7),
                SeatSpec::dire(foe_hero).at(ARENA_WEST + Vec2::from_ints(350, 0)),
            ])
            .build();
        for _ in 0..4 {
            learn_slot(&mut server, wyv, AbilitySlot(0));
        }
        assert_eq!(server.view(wyv).ability_level(foreign_ab), Some(4));

        server.hero(wyv).consume_edda(foreign_ab);
        server.advance(ms(100));
        assert_eq!(
            server.view(wyv).ability_level(foreign_ab),
            Some(5),
            "Edda upgrades drafted {foreign_ab:?} to level 5"
        );
        assert_eq!(server.view(wyv).abilities[0].max_level, 5);

        let armor0 = server.view(wyv).armor;
        let foe_hp0 = server.view(foe).hp;
        if foreign_ab == Ab::BERSERKERS_CALL {
            server.hero(wyv).cast(foreign_ab).until_cast();
            assert!(
                server.view(wyv).armor >= armor0 + Fixed::from_int(14),
                "level-5 Berserker's Call scales armor bonus cleanly"
            );
        } else {
            server.hero(wyv).cast_on(foreign_ab, foe).until_cast();
            server.wait_until(secs(2.0), "level-5 drafted basic damages target", |s| {
                s.view(foe).hp < foe_hp0
            });
        }
    }
}

#[test]
fn ad_compacted_wire_slots_shadow_poison_release_and_cc_blocking() {
    // 1. Mixed Weaver/Shadow Demon compacted wire slots route Crystal Clone, Time Lapse Ally, and Geminate!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::SHADOW_POISON, Ab::LIGHTNING_BOLT, Ab::FROSTBITE],
                Ab::TIME_LAPSE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::THE_SWARM, Ab::SHUKUCHI, Ab::GEMINATE_ATTACK],
                Ab::DEMONIC_PURGE,
            ),
        ];
        let (mut server, [weaver, demon]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::WEAVER)
                    .at(ARENA_WEST)
                    .level(18)
                    .shard(),
                SeatSpec::dire(HeroId::SHADOW_DEMON)
                    .at(ARENA_EAST)
                    .level(18),
            ])
            .build();
        for _ in 0..4 {
            learn_slot(&mut server, weaver, AbilitySlot(0));
        }
        assert_eq!(
            server.view(weaver).ability_level(Ab::SHADOW_POISON),
            Some(4)
        );

        server
            .hero(weaver)
            .cast_on(Ab::CRYSTAL_CLONE, ARENA_WEST + Vec2::from_ints(150, 0));
        server.hero(weaver).scepter();
        server.advance(secs(1.0));
        assert!(!server.view(weaver).ability_ready(Ab::CRYSTAL_CLONE));

        for _ in 0..3 {
            learn_slot(&mut server, weaver, AbilitySlot(3));
        }
        server.hero(weaver).cast_on(Ab::TIME_LAPSE_ALLY, weaver);
        server.advance(ms(500));
        assert!(!server.view(weaver).ability_ready(Ab::TIME_LAPSE_ALLY));

        let geminate = slot_of_ability(&server, demon, Ab::GEMINATE_ATTACK);
        learn_slot(&mut server, demon, geminate);
        toggle_auto_slot(&mut server, demon, geminate);
        server.advance(ms(100));
        assert!(
            server.view(demon).abilities[usize::from(geminate.0)].on,
            "compacted wire slot routes Geminate autocast toggle"
        );
    }

    // 2. Drafted Shadow Poison releases into Disruption via ToggleAuto, and is blocked while disabled!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::SHADOW_POISON, Ab::DISRUPTION, Ab::FROSTBITE],
                Ab::TIME_LAPSE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::STORM_BOLT, Ab::HEX, Ab::WARCRY],
                Ab::GODS_STRENGTH,
            ),
        ];
        let (mut server, [caster, target]) = TestServer::builder()
            .no_creeps()
            .wtf(true)
            .ability_draft(kits)
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::WEAVER).at(ARENA_WEST).level(18),
                SeatSpec::dire(HeroId::SVEN)
                    .at(ARENA_WEST + Vec2::from_ints(200, 0))
                    .level(18),
            ])
            .build();
        learn_slot(&mut server, caster, AbilitySlot(0));
        learn_slot(&mut server, caster, AbilitySlot(1));
        learn_slot(&mut server, target, AbilitySlot(0));
        learn_slot(&mut server, target, AbilitySlot(1));

        server
            .hero(caster)
            .cast_on(Ab::DISRUPTION, target)
            .until_cast();
        server.wait_for_status(target, bota_proto::StatusFlags::OUT_OF_GAME, secs(1.0));
        server
            .hero(caster)
            .cast_on(Ab::SHADOW_POISON, ARENA_WEST + Vec2::from_ints(200, 0))
            .until_cast();
        server.wait_for_effect(target, EffectId::SHADOW_DEMON_SHADOW_POISON, secs(2.0));
        let hp_before = server.view(target).hp;
        toggle_auto_slot(&mut server, caster, AbilitySlot(0));
        server.advance(ms(100));
        assert!(
            !server
                .view(target)
                .has_effect(EffectId::SHADOW_DEMON_SHADOW_POISON)
        );
        assert!(
            server.view(target).hp < hp_before,
            "Shadow Poison release detonates into Disruption"
        );

        server.advance(secs(3.0));
        server
            .hero(caster)
            .cast_on(Ab::SHADOW_POISON, ARENA_WEST + Vec2::from_ints(200, 0));
        server.advance(ms(400));
        assert!(
            server
                .view(target)
                .has_effect(EffectId::SHADOW_DEMON_SHADOW_POISON)
        );
        server.hero(target).cast_on(Ab::HEX, caster);
        server.wait_for_effect(caster, EffectId::LION_VOODOO, secs(1.0));

        let hp_cc = server.view(target).hp;
        server
            .hero(caster)
            .try_order(Order::ToggleAuto {
                slot: AbilitySlot(0),
            })
            .expect_rejected(RejectReason::Disabled);
        assert!(
            server
                .view(target)
                .has_effect(EffectId::SHADOW_DEMON_SHADOW_POISON)
        );
        assert_eq!(server.view(target).hp, hp_cc);

        server.wait_for_effect_end(caster, EffectId::LION_VOODOO, secs(4.0));
        let hp_pre_release = server.view(target).hp;
        toggle_auto_slot(&mut server, caster, AbilitySlot(0));
        server.advance(ms(100));
        assert!(
            !server
                .view(target)
                .has_effect(EffectId::SHADOW_DEMON_SHADOW_POISON)
        );
        assert!(server.view(target).hp < hp_pre_release);
    }
}

#[test]
fn ad_slot_stability_across_upgrades_overlays_and_full_bars() {
    // 1. Eyes in the Forest casts from a standard slot in a full 8-slot bar!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::RAZE_NEAR, Ab::DEATH_PULSE, Ab::BERSERKERS_CALL],
                Ab::OVERGROWTH,
            ),
            DraftedKit::new(SlotId(1), vec![Ab::HEX]),
        ];
        let (mut server, [axe, _lion]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::LION).at(ARENA_EAST),
            ])
            .build();
        let before = server.view(axe).ability_bar();
        server.hero(axe).shard();
        server.advance(ms(100));
        let after = server.view(axe).ability_bar();
        assert_eq!(after.len(), MAX_ABILITY_SLOTS);
        assert_eq!(&after[..6], &before[..6]);
        let tree_at = ARENA_WEST + Vec2::from_ints(90, 0);
        server.plant_tree(axe, tree_at);
        let charges0 = server.view(axe).ability(Ab::EYES_IN_THE_FOREST).charges;
        server
            .hero(axe)
            .cast_on(Ab::EYES_IN_THE_FOREST, tree_at)
            .until_cast();
        let ab_after = server.view(axe).ability(Ab::EYES_IN_THE_FOREST);
        assert!(
            ab_after.cooldown_left > 0
                || ab_after.charges < charges0
                || ab_after.charge_restore_left > 0,
            "Eyes in the Forest cast spent cooldown or charge"
        );
    }

    // 2. Learn orders refuse Shard/Projection children but raise all 3 Shadowrazes from Raze Far!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::RAZE_NEAR, Ab::DEATH_PULSE, Ab::BERSERKERS_CALL],
                Ab::NOTHL_PROJECTION,
            ),
            DraftedKit::new(SlotId(1), vec![Ab::HEX]),
        ];
        let (mut server, [axe, _lion]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .seats([
                SeatSpec::radiant(HeroId::AXE).level(20).shard(),
                SeatSpec::dire(HeroId::LION),
            ])
            .build();
        let ds_slot = slot_of_ability(&server, axe, Ab::DEATH_SEEKER);
        server
            .hero(axe)
            .try_order(Order::Learn { slot: ds_slot })
            .expect_rejected(RejectReason::CannotLearn);

        let far = slot_of_ability(&server, axe, Ab::RAZE_FAR);
        learn_slot(&mut server, axe, far);
        for id in [Ab::RAZE_NEAR, Ab::RAZE_MID, Ab::RAZE_FAR] {
            assert_eq!(server.view(axe).ability_level(id), Some(1));
        }
    }

    // 3. Freezing Field cancel overlays slot 3 without shifting any other drafted slots!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::RAZE_NEAR, Ab::DEATH_PULSE, Ab::FLAK_CANNON],
                Ab::FREEZING_FIELD,
            ),
            DraftedKit::new(SlotId(1), vec![Ab::HEX]),
        ];
        let (mut server, [es, _axe]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .seats([
                SeatSpec::radiant(HeroId::EMBER_SPIRIT).level(30).shard(),
                SeatSpec::dire(HeroId::AXE),
            ])
            .build();
        learn_slot(&mut server, es, AbilitySlot(3));
        let first = server.view(es).ability_bar();
        assert_eq!(first.len(), MAX_ABILITY_SLOTS);
        assert_eq!(first[3], Ab::FREEZING_FIELD);

        cast_slot(&mut server, es, AbilitySlot(3), Target::None);
        server.wait_until(secs(1.0), "Freezing Field Stop overlays slot 3", |s| {
            s.view(es).ability_bar()[3] == Ab::FREEZING_FIELD_STOP
        });
        let active = server.view(es).ability_bar();
        for i in 0..MAX_ABILITY_SLOTS {
            if i != 3 {
                assert_eq!(active[i], first[i], "slot {i} must not shift");
            }
        }
        cast_slot(&mut server, es, AbilitySlot(3), Target::None);
        server.wait_until(secs(1.0), "Freezing Field restored", |s| {
            s.view(es).ability_bar()[3] == Ab::FREEZING_FIELD
        });
    }

    // 4. Drafted Enchantress kit keeps projected slots stable with both Shard & Scepter!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::RAZE_NEAR, Ab::ENCHANT, Ab::ARC_LIGHTNING],
                Ab::UNTOUCHABLE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::FIRESTORM, Ab::PIT_OF_MALICE, Ab::ATROPHY_AURA],
                Ab::DARK_PORTAL,
            ),
        ];
        let (mut server, [pudge, axe]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST).level(30),
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(280, 0))
                    .level(30),
            ])
            .build();
        for _ in 0..4 {
            learn_slot(&mut server, pudge, AbilitySlot(0));
            learn_slot(&mut server, pudge, AbilitySlot(1));
            learn_slot(&mut server, pudge, AbilitySlot(2));
        }
        learn_slot(&mut server, pudge, AbilitySlot(3));
        learn_slot(&mut server, pudge, AbilitySlot(3));
        let initial = bar_map(&server, pudge);
        let parent_slot = initial[&Ab::UNTOUCHABLE];

        server.hero(pudge).shard();
        server.advance(ms(100));
        let shard = bar_map(&server, pudge);
        assert_eq!(shard[&Ab::BUNNY_HOP], parent_slot);
        assert!(!shard.contains_key(&Ab::LITTLE_FRIENDS));

        server.hero(pudge).scepter();
        server.advance(ms(100));
        let both = bar_map(&server, pudge);
        assert_eq!(both.len(), MAX_ABILITY_SLOTS);
        assert!(both.contains_key(&Ab::LITTLE_FRIENDS));
        assert!(both.contains_key(&Ab::LIGHTNING_HANDS));
        assert_eq!(
            server.view(pudge).abilities[usize::from(parent_slot.0)].learnable,
            Some(true),
            "overlaid parent slot remains learnable while Untouchable is level 2"
        );
        learn_slot(&mut server, pudge, parent_slot);
        assert_eq!(
            server.view(pudge).abilities[usize::from(parent_slot.0)].learnable,
            Some(false),
            "learning overlaid parent slot raises Untouchable to max level 3"
        );
        server
            .hero(pudge)
            .try_order(Order::Learn { slot: parent_slot })
            .expect_rejected(RejectReason::CannotLearn);

        let axe_id = server.entity_of(pudge, axe).expect("axe_id");
        let foe = Target::Unit(axe_id);
        for (ab, tgt) in [
            (Ab::ENCHANT, foe),
            (Ab::ARC_LIGHTNING, foe),
            (Ab::LITTLE_FRIENDS, foe),
            (Ab::BUNNY_HOP, Target::None),
        ] {
            cast_slot(&mut server, pudge, both[&ab], tgt);
            server.advance(secs(1.0));
            assert!(
                !server.view(pudge).ability_ready(ab),
                "{ab:?} cast from projected bar"
            );
        }
    }

    // 5. Drafted Sun Ray + Rollup keep command indices through active swaps and stays in place without move toggle!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::SUN_RAY, Ab::ARC_LIGHTNING, Ab::LIGHTNING_BOLT],
                Ab::GYROSHELL,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ];
        let (mut server, [p, _axe]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST).level(25),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            ])
            .build();
        learn_slot(&mut server, p, AbilitySlot(0));
        let start = server.view(p).pos;
        cast_slot(
            &mut server,
            p,
            AbilitySlot(0),
            Target::Pos(start + Vec2::from_ints(400, 0)),
        );
        server.wait_until(secs(1.0), "Sun Ray Stop swaps in slot 0", |s| {
            s.view(p).ability_bar()[0] == Ab::SUN_RAY_STOP
        });
        server.hero(p).move_to(start + Vec2::from_ints(500, 0));
        server.advance(ms(500));
        assert_eq!(server.view(p).pos, start);

        server.hero(p).scepter().shard();
        server.advance(ms(100));
        assert_eq!(server.view(p).ability_bar()[0], Ab::SUN_RAY_STOP);
        assert!(server.view(p).ability_bar().contains(&Ab::NIMBUS));
        assert!(server.view(p).ability_bar().contains(&Ab::ROLLUP));

        cast_slot(&mut server, p, AbilitySlot(0), Target::None);
        server.wait_until(secs(1.0), "Sun Ray restored", |s| {
            s.view(p).ability_bar()[0] == Ab::SUN_RAY
        });
        let rollup = slot_of_ability(&server, p, Ab::ROLLUP);
        cast_slot(&mut server, p, rollup, Target::None);
        server.wait_until(secs(1.0), "Rollup Stop in place", |s| {
            s.view(p).ability_bar()[usize::from(rollup.0)] == Ab::ROLLUP_STOP
        });
        cast_slot(&mut server, p, rollup, Target::None);
        server.wait_until(secs(1.0), "Rollup restored", |s| {
            s.view(p).ability_bar()[usize::from(rollup.0)] == Ab::ROLLUP
        });
    }
}

#[test]
fn ad_monkey_king_song_cancel_familiar_kez_and_planar_pocket() {
    // 1. Monkey King: learning Transfiguration button levels Wukong's Command; AD buttons cast cleanly!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::TREE_DANCE, Ab::RAZE_NEAR, Ab::WHIRLING_AXES_RANGED],
                Ab::WUKONGS_COMMAND,
            ),
            DraftedKit::new(SlotId(1), vec![Ab::BERSERKERS_CALL]),
        ];
        let (mut server, [mk, _axe]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::MONKEY_KING)
                    .at(ARENA_WEST)
                    .level(18),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            ])
            .build();
        for slot in [0u8, 1, 2, 3] {
            learn_slot(&mut server, mk, AbilitySlot(slot));
        }

        let ult = slot_of_ability(&server, mk, Ab::WUKONGS_COMMAND);
        cast_slot(&mut server, mk, ult, Target::Pos(ARENA_WEST));
        server.wait_until(
            secs(2.0),
            "Transfiguration overlays Wukong's Command",
            |s| s.view(mk).ability_bar()[usize::from(ult.0)] == Ab::TRANSFIGURATION,
        );
        learn_slot(&mut server, mk, ult);
        // Step out of Wukong's Command ring so the ultimate ends and Wukong's Command returns at L2!
        server.hero(mk).at(ARENA_WEST + Vec2::from_ints(1200, 0));
        server.wait_until(
            secs(2.0),
            "Wukong's Command returns after leaving ring",
            |s| s.view(mk).ability_bar()[usize::from(ult.0)] == Ab::WUKONGS_COMMAND,
        );
        assert_eq!(server.view(mk).ability_level(Ab::WUKONGS_COMMAND), Some(2));

        let mischief = slot_of_ability(&server, mk, Ab::MISCHIEF);
        cast_slot(&mut server, mk, mischief, Target::None);
        server.advance(ms(100));
        assert_eq!(
            server.view(mk).ability_bar()[usize::from(mischief.0)],
            Ab::UNTRANSFORM
        );
        cast_slot(&mut server, mk, mischief, Target::None);
        server.advance(ms(100));
        assert_eq!(
            server.view(mk).ability_bar()[usize::from(mischief.0)],
            Ab::MISCHIEF
        );

        let axes = slot_of_ability(&server, mk, Ab::WHIRLING_AXES_RANGED);
        toggle_auto_slot(&mut server, mk, axes);
        server.advance(ms(100));
        assert_eq!(
            server.view(mk).ability_bar()[usize::from(axes.0)],
            Ab::WHIRLING_AXES_MELEE
        );
        cast_slot(&mut server, mk, axes, Target::None);
        server.advance(ms(200));
        assert!(!server.view(mk).ability_ready(Ab::WHIRLING_AXES_MELEE));
    }

    // 2. Song of the Siren cancel reuses its slot in an 8-ability draft with Reel In & Death Seeker!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::RAZE_NEAR, Ab::ENSNARE, Ab::DEATH_PULSE],
                Ab::SONG_OF_THE_SIREN,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ];
        let (mut server, [p, _axe]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .seats([
                SeatSpec::radiant(HeroId::PUDGE).level(30),
                SeatSpec::dire(HeroId::AXE),
            ])
            .build();
        learn_slot(&mut server, p, AbilitySlot(1));
        learn_slot(&mut server, p, AbilitySlot(3));
        let initial = server.view(p).ability_bar();
        server.hero(p).shard();
        server.advance(ms(100));
        let upgraded = server.view(p).ability_bar();
        assert_eq!(upgraded.len(), MAX_ABILITY_SLOTS);
        assert_eq!(&upgraded[..initial.len()], initial.as_slice());
        assert!(upgraded.contains(&Ab::DEATH_SEEKER));

        cast_slot(&mut server, p, AbilitySlot(3), Target::None);
        server.wait_until(secs(2.0), "Song Cancel overlays slot 3", |s| {
            s.view(p).ability_bar()[3] == Ab::SONG_OF_THE_SIREN_CANCEL
        });
        cast_slot(&mut server, p, AbilitySlot(3), Target::None);
        server.wait_until(secs(1.0), "Song restored", |s| {
            s.view(p).ability_bar() == upgraded
        });
    }

    // 3. Visage Familiar command & upgrade slots dispatch in both Shard/Scepter orders!
    for shard_first in [true, false] {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::GRAVEKEEPERS_CLOAK, Ab::GRAVE_CHILL, Ab::LIGHTNING_BOLT],
                Ab::SUMMON_FAMILIARS,
            ),
            DraftedKit::new(SlotId(1), vec![Ab::HEX]),
        ];
        let (mut server, [v, _axe]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .seats([
                SeatSpec::radiant(HeroId::VISAGE).level(25).max_abilities(),
                SeatSpec::dire(HeroId::AXE),
            ])
            .build();
        let initial = server.view(v).ability_bar();
        let cmd_slot = slot_of_ability(&server, v, Ab::STONE_FORM_SELF_CAST);

        if shard_first {
            server.hero(v).shard();
        } else {
            server.hero(v).scepter();
        }
        server.advance(ms(100));
        assert_eq!(
            &server.view(v).ability_bar()[..initial.len()],
            initial.as_slice()
        );

        if shard_first {
            server.hero(v).scepter();
        } else {
            server.hero(v).shard();
        }
        server.advance(ms(100));
        let final_bar = server.view(v).ability_bar();
        assert_eq!(final_bar.len(), MAX_ABILITY_SLOTS);
        assert_eq!(&final_bar[..initial.len()], initial.as_slice());
        assert!(final_bar.contains(&Ab::CLOAK_STONE_FORM));
        assert!(final_bar.contains(&Ab::NIMBUS));

        cast_slot(&mut server, v, AbilitySlot(3), Target::None);
        server.advance(ms(300));
        cast_slot(&mut server, v, cmd_slot, Target::None);
        server.hero(v).cast(Ab::CLOAK_STONE_FORM);
        server.advance(ms(300));
        assert!(!server.view(v).ability_ready(Ab::CLOAK_STONE_FORM));
    }

    // 4. Shadowraze expansion keeps Familiar Stone Form command inside 8-slot wire limit!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::GRAVEKEEPERS_CLOAK, Ab::GRAVE_CHILL, Ab::RAZE_NEAR],
                Ab::SUMMON_FAMILIARS,
            ),
            DraftedKit::new(SlotId(1), vec![Ab::HEX]),
        ];
        let (server, [p, _axe]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .seats([
                SeatSpec::radiant(HeroId::PUDGE)
                    .level(25)
                    .max_abilities()
                    .shard()
                    .scepter(),
                SeatSpec::dire(HeroId::AXE),
            ])
            .build();
        let bar = server.view(p).ability_bar();
        assert_eq!(bar.len(), MAX_ABILITY_SLOTS);
        assert!(bar.contains(&Ab::STONE_FORM_SELF_CAST));
        assert_eq!(bar[7], Ab::CLOAK_STONE_FORM);
    }

    // 5. Kez's Sai actions show on a foreign AD body!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::ECHO_SLASH, Ab::GRAPPLING_CLAW, Ab::KAZURAI_KATANA],
                Ab::RAPTOR_DANCE,
            ),
            DraftedKit::new(SlotId(1), vec![Ab::HEX]),
        ];
        let (server, [axe, _lion]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .seats([
                SeatSpec::radiant(HeroId::AXE).level(18).max_abilities(),
                SeatSpec::dire(HeroId::LION),
            ])
            .build();
        let bar = server.view(axe).ability_bar();
        for (id, lvl) in [
            (Ab::FALCON_RUSH, 4u8),
            (Ab::TALON_TOSS, 4),
            (Ab::SHODO_SAI, 4),
            (Ab::RAVENS_VEIL, 3),
        ] {
            assert!(bar.contains(&id), "Kez Sai action {id:?} must show on Axe");
            assert_eq!(server.view(axe).ability_level(id), Some(lvl));
        }
    }

    // 6. Planar Pocket redirect spends a charge on the original caster (Bloodseeker Scepter Rupture)!
    {
        let (mut server, [bs, sb, sven]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::BLOODSEEKER)
                    .at(ARENA_WEST)
                    .level(12)
                    .learn(Ab::RUPTURE, 2)
                    .scepter(),
                SeatSpec::dire(HeroId::SPIRIT_BREAKER)
                    .at(ARENA_WEST + Vec2::from_ints(350, 0))
                    .level(12)
                    .shard(),
                SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            ])
            .build();

        server.hero(sb).cast_on(Ab::PLANAR_POCKET, sven);
        server.advance(ms(200));

        let charges_before = server.view(bs).ability(Ab::RUPTURE).charges;
        assert!(charges_before > 0, "Scepter Rupture has charge pool");
        server.hero(bs).cast_on(Ab::RUPTURE, sven);
        server.wait_for_effect(sb, EffectId::BLOODSEEKER_RUPTURE, secs(2.0));
        assert!(!server.view(sven).has_effect(EffectId::BLOODSEEKER_RUPTURE));
        let charges_after = server.view(bs).ability(Ab::RUPTURE).charges;
        assert_eq!(charges_after, charges_before - 1);
    }
}

#[test]
fn ad_lina_drafted_battle_hunger_and_counter_helix_and_queued_slot_stability() {
    // 1. Lina ticks drafted Battle Hunger & procs drafted Counter Helix (4 attacks -> 160 pure dmg)!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::BATTLE_HUNGER, Ab::COUNTER_HELIX, Ab::BERSERKERS_CALL],
                Ab::CULLING_BLADE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY],
                Ab::GODS_STRENGTH,
            ),
        ];
        let (mut server, [lina, axe]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST).level(10),
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(120, 0))
                    .level(10)
                    .item("item_hyperstone")
                    .item("item_hyperstone"),
            ])
            .build();
        let axe_id = server.entity_of(lina, axe).expect("axe_id");
        learn_slot(&mut server, lina, AbilitySlot(0));
        for _ in 0..4 {
            learn_slot(&mut server, lina, AbilitySlot(1));
        }

        server.hero(lina).cast_on(Ab::BATTLE_HUNGER, axe);
        server.wait_for_effect(axe, EffectId::BATTLE_HUNGER, secs(2.0));

        let axe_hp0 = server.view(axe).hp;
        let cp = server.checkpoint();
        server.hero(axe).attack(lina);
        server.wait_until(secs(5.0), "Counter Helix procs on Lina", |s| {
            s.events_for(lina)
                .since(cp)
                .find(|ev| {
                    matches!(
                        ev,
                        EventKind::Damaged {
                            target,
                            amount,
                            kind: DamageKind::Pure,
                            ..
                        } if *target == axe_id && *amount >= 155
                    )
                })
                .is_some()
        });
        assert!(server.view(axe).hp <= axe_hp0 - 150);
    }

    // 2. Queued cast stays bound across slot changes from upgrade toggle & order delay!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::BRAIN_SAP, Ab::SHADOW_STEP, Ab::NIGHTMARE],
                Ab::HAUNT,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ];
        let (mut server, [pa, axe]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .order_delay(0, ms(100))
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN)
                    .at(ARENA_WEST)
                    .level(30)
                    .max_abilities(),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            ])
            .build();

        server.hero(pa).cast_on(Ab::NIGHTMARE, axe);
        server.wait_for_effect(axe, EffectId::BANE_NIGHTMARE, secs(2.0));

        let end_slot = slot_of_ability(&server, pa, Ab::NIGHTMARE_END);
        server
            .hero(pa)
            .move_to(ARENA_WEST + Vec2::from_ints(0, 150));
        server.hero(pa).order_queued(Order::Cast {
            slot: end_slot,
            target: Target::None,
        });
        server.hero(pa).scepter();
        server.wait_for_effect_end(axe, EffectId::BANE_NIGHTMARE, secs(3.0));
    }

    // 3. Nothl Projection Return replaces its parent and Shard keeps wire slot when Scepter is lost!
    {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::RAZE_NEAR, Ab::METAMORPHOSIS, Ab::BREATHE_FIRE],
                Ab::NOTHL_PROJECTION,
            ),
            DraftedKit::new(SlotId(1), vec![Ab::HEX]),
        ];
        let (mut server, [axe, _lion]) = TestServer::builder()
            .no_creeps()
            .ability_draft(kits)
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::AXE)
                    .at(ARENA_WEST)
                    .level(25)
                    .max_abilities()
                    .scepter()
                    .shard(),
                SeatSpec::dire(HeroId::LION).at(ARENA_EAST),
            ])
            .build();
        cast_slot(
            &mut server,
            axe,
            AbilitySlot(3),
            Target::Pos(ARENA_WEST + Vec2::from_ints(300, 0)),
        );
        server.wait_until(secs(2.0), "Nothl Projection End replaces slot 3", |s| {
            s.view(axe).ability_bar()[3] == Ab::NOTHL_PROJECTION_END
        });
        assert_eq!(
            server.view(axe).ability_bar(),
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
        server.hero(axe).scepter();
        server.advance(ms(100));
        assert!(!server.view(axe).ability_bar().contains(&Ab::TERROR_WAVE));
        assert!(
            server
                .view(axe)
                .ability_bar()
                .contains(&Ab::THROUGH_THE_REALM)
        );

        server.advance(secs(1.6));
        cast_slot(&mut server, axe, AbilitySlot(3), Target::None);
        server.wait_until(secs(2.0), "Nothl Projection restored", |s| {
            s.view(axe).ability_bar()[3] == Ab::NOTHL_PROJECTION
        });
    }
}

#[test]
fn ad_cross_kit_matrix_preserves_innates_replay_parity_and_reset_hero() {
    let pools: Vec<_> = HEROES
        .iter()
        .map(|h| draftable_kit(h.id).expect("draftable kit"))
        .collect();
    assert!(HEROES.len() >= 46);

    for &i in &[0usize, 5, 11, 17, 23, 29, 35, 41] {
        let hero_a = HEROES[i % HEROES.len()].id;
        let hero_b = HEROES[(i + 7) % HEROES.len()].id;
        let pool_a = &pools[(i + 1) % pools.len()];
        let pool_b = &pools[(i + 2) % pools.len()];
        let kit_a = DraftedKit::from_picks(SlotId(0), pool_a.basics, pool_a.ultimate);
        let kit_b = DraftedKit::from_picks(SlotId(1), pool_b.basics, pool_b.ultimate);

        let (mut server, [a, b]) = TestServer::builder()
            .no_creeps()
            .immortal_heroes(true)
            .wtf(true)
            .ability_draft(vec![kit_a.clone(), kit_b])
            .with_replay_parity()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(hero_a)
                    .at(ARENA_WEST)
                    .level(30)
                    .max_abilities()
                    .scepter()
                    .shard()
                    .item(ItemId::MANTA),
                SeatSpec::dire(hero_b)
                    .at(ARENA_WEST + Vec2::from_ints(220, 0))
                    .level(30)
                    .max_abilities(),
            ])
            .build();
        let start_cp = server.checkpoint();
        let b_id = server.entity_of(a, b).expect("b_id");
        let b_pos = server.view(b).pos;

        let snapshot_bar = server.view(a).abilities.clone();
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
                    end: b_pos + Vec2::from_ints(100, 0),
                },
            };
            let _ = server.step_seat_orders_raw(&[(
                a,
                IssuedOrder::hero(Order::Cast {
                    slot: AbilitySlot(idx as u8),
                    target,
                }),
            )]);
            server.advance(ms(150));
        }

        server.hero(a).reset_hero();
        server.advance(ms(100));
        let reset_bar = server.view(a).ability_bar();
        for (slot_idx, &expected) in kit_a.abilities.iter().enumerate() {
            assert_eq!(
                reset_bar[slot_idx],
                expected,
                "ResetHero preserves drafted ability at slot {slot_idx} for {:?}",
                hero_def(hero_a).map(|d| d.key)
            );
        }
        server.assert_all_replay_parity_since(start_cp);
    }
}
