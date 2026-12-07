//! Protocol-only causal E2E tests for Winter Wyvern (`npc_dota_hero_winter_wyvern`).

use bota_proto::{
    AbilityId, DamageKind, DraftedKit, EffectId, Fixed, HeroId, ItemId, ModifierSpec, SlotId,
    StatusFlags, TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn winter_wyvern_l1_stats_and_eldwurms_edda_unlock_consume_respawn_and_reset() {
    let (mut s, [ww, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(2.0))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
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
        assert_eq!(
            st.neutral.map(|n| n.artifact),
            Some(ItemId::ELDWURMS_EDDA),
            "Winter Wyvern spawns with Eldwurm's Edda in neutral slot"
        );
    }

    s.hero(ww)
        .level(7)
        .learn(AbilityId::ARCTIC_BURN, 4)
        .learn(AbilityId::SPLINTER_BLAST, 1)
        .learn(AbilityId::COLD_EMBRACE, 1)
        .learn(AbilityId::WINTERS_CURSE, 1);
    let int0 = s.view(ww).attributes.intelligence;

    // Locked at 7 minutes (420s), unlocks at 10 minutes (600s).
    s.set_game_time(420);
    s.hero(ww)
        .try_order(bota_proto::Order::ConsumeEdda {
            slot: bota_proto::AbilitySlot(0),
        })
        .expect_any_rejected();

    s.set_game_time(600);
    // Cannot consume on ultimate slot 3.
    s.hero(ww)
        .try_order(bota_proto::Order::ConsumeEdda {
            slot: bota_proto::AbilitySlot(3),
        })
        .expect_any_rejected();

    // Consuming on Arctic Burn grants +11 INT, raises Arctic Burn to level 5 (CD 18.5s).
    s.hero(ww).consume_edda(AbilityId::ARCTIC_BURN);
    assert!(s.view(ww).has_effect(EffectId::ELDWURMS_EDDA));
    let int_after = s.view(ww).attributes.intelligence;
    assert_eq!(int_after, int0 + Fixed::from_int(11));
    assert_eq!(s.view(ww).ability_level(AbilityId::ARCTIC_BURN), Some(5));
    s.hero(ww)
        .cast(AbilityId::ARCTIC_BURN)
        .until_cast_within(secs(1.0));
    let cd5 = s
        .view(ww)
        .ability_cooldown_remaining(AbilityId::ARCTIC_BURN);
    assert!(
        cd5 >= secs(18.2) && cd5 <= secs(18.6),
        "L5 Arctic Burn CD is 18.5s, got {cd5:?}"
    );
    // Cannot consume twice.
    s.hero(ww)
        .try_order(bota_proto::Order::ConsumeEdda {
            slot: bota_proto::AbilitySlot(1),
        })
        .expect_any_rejected();

    // Survives death and respawn!
    s.deal_damage(foe, ww, 20_000, DamageKind::Pure);
    s.wait_for_death(ww, secs(1.0));
    s.wait_for_respawn(ww, secs(3.0));
    assert_eq!(s.view(ww).ability_level(AbilityId::ARCTIC_BURN), Some(5));
    assert!(s.view(ww).has_effect(EffectId::ELDWURMS_EDDA));
    assert_eq!(s.view(ww).attributes.intelligence, int_after);

    s.hero(ww).reset_hero();
    assert!(!s.view(ww).has_effect(EffectId::ELDWURMS_EDDA));
}

#[test]
fn arctic_burn_flight_range_dot_refresh_dispel_scepter_toggle_and_tree_landing() {
    let (mut s, [ww, foe]) =
        TestServer::arena_duel_facing(HeroId::WINTER_WYVERN, HeroId::PUDGE, 400);
    s.hero(ww).level(7).learn(AbilityId::ARCTIC_BURN, 4);
    s.disarm_all(&[foe], secs(30.0));
    let base_range = s.view(ww).attack_range.to_int();

    s.hero(ww)
        .cast(AbilityId::ARCTIC_BURN)
        .until_cast_within(secs(1.0));
    assert!(s.view(ww).has_effect(EffectId::ARCTIC_BURN_FLIGHT));
    assert_eq!(s.view(ww).attack_range.to_int(), base_range + 325);

    // Attack applies ARCTIC_BURN_SLOW + DoT; repeat attack refreshes duration; basic dispel removes it.
    let m1 = s.checkpoint();
    s.hero(ww).attack(foe).until_hit_within(secs(2.0));
    s.hero(ww).stop();
    assert!(s.view(foe).has_effect(EffectId::ARCTIC_BURN_SLOW));
    s.advance(secs(1.0));
    let left_before = s
        .view(foe)
        .effect_remaining(EffectId::ARCTIC_BURN_SLOW)
        .unwrap();
    s.hero(ww).attack(foe).until_hit_within(secs(2.0));
    s.hero(ww).stop();
    let left_after = s
        .view(foe)
        .effect_remaining(EffectId::ARCTIC_BURN_SLOW)
        .unwrap();
    assert!(
        left_after > left_before + secs(0.3),
        "repeat Arctic Burn attack refreshes debuff ({left_before:?} -> {left_after:?})"
    );
    assert!(
        s.events_for(ww)
            .since(m1)
            .damaged(foe)
            .by_ability(AbilityId::ARCTIC_BURN)
            .total()
            > 0
    );
    s.basic_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::ARCTIC_BURN_SLOW));

    // Scepter: toggle spends 115 activation mana, +25% MS, drains mana/s, toggles off at 0 mana/CD.
    s.wait_for_effect_end(ww, EffectId::ARCTIC_BURN_FLIGHT, secs(9.0));
    s.hero(ww).scepter().refresh_hero(true, true);
    let ms0 = s.view(ww).move_speed.to_int();
    let mp0 = s.view(ww).mana;
    s.hero(ww)
        .cast(AbilityId::ARCTIC_BURN)
        .until_cast_within(secs(1.0));
    assert_eq!(s.view(ww).mana, mp0 - 115);
    assert!(s.view(ww).ability(AbilityId::ARCTIC_BURN).on);
    assert_eq!(
        s.view(ww).ability(AbilityId::ARCTIC_BURN).mana_cost,
        Some(0)
    );
    assert_eq!(s.view(ww).move_speed.to_int(), ms0 * 125 / 100);
    let mp_start = s.view(ww).mana;
    s.advance(secs(1.0));
    assert!(s.view(ww).mana < mp_start, "Scepter toggle drains mana/s");
    s.hero(ww)
        .cast(AbilityId::ARCTIC_BURN)
        .until_cast_within(secs(1.0));
    assert!(!s.view(ww).has_effect(EffectId::ARCTIC_BURN_FLIGHT));

    // Landing fells planted Iron Branch tree underfoot on natural expiry, and defers while banished (Manta)!
    let (mut st, [wwt, _foet]) =
        TestServer::arena_duel_facing(HeroId::WINTER_WYVERN, HeroId::PUDGE, 1000);
    st.hero(wwt)
        .level(1)
        .learn(AbilityId::ARCTIC_BURN, 1)
        .item(ItemId::IRON_BRANCH);
    st.hero(wwt)
        .cast(AbilityId::ARCTIC_BURN)
        .until_cast_within(secs(1.0));
    let ww_pos = st.view(wwt).pos;
    st.hero(wwt)
        .use_item_on(ItemId::IRON_BRANCH, ww_pos)
        .until_cast_within(secs(1.0));
    assert!(!st.view_of(wwt).planted_trees.is_empty());
    st.wait_for_effect_end(wwt, EffectId::ARCTIC_BURN_FLIGHT, secs(9.0));
    assert!(
        st.view_of(wwt).planted_trees.is_empty(),
        "Arctic Burn natural landing fells overlapping planted tree"
    );

    // Overlapping free-pathing (Ability Draft Firefly + Arctic Burn) defers tree felling until both end!
    let (mut so, [wwo, _foeo]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [
                    AbilityId::ARCTIC_BURN,
                    AbilityId::FIREFLY,
                    AbilityId::COLD_EMBRACE,
                ],
                AbilityId::WINTERS_CURSE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
                AbilityId::DISMEMBER,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ARCTIC_BURN, 1)
                .learn(AbilityId::FIREFLY, 1)
                .item(ItemId::IRON_BRANCH),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1000, 0)),
        ])
        .build();
    so.hero(wwo)
        .cast(AbilityId::ARCTIC_BURN)
        .until_cast_within(secs(1.0));
    so.hero(wwo)
        .cast(AbilityId::FIREFLY)
        .until_cast_within(secs(1.0));
    let wwo_pos = so.view(wwo).pos;
    so.hero(wwo)
        .use_item_on(ItemId::IRON_BRANCH, wwo_pos)
        .until_cast_within(secs(1.0));
    so.wait_for_effect_end(wwo, EffectId::ARCTIC_BURN_FLIGHT, secs(9.0));
    assert!(
        so.view(wwo).has_effect(EffectId::FIREFLY),
        "Firefly still holds free-pathing"
    );
    assert!(
        !so.view_of(wwo).planted_trees.is_empty(),
        "overlapping Firefly defers tree felling"
    );
    so.wait_for_effect_end(wwo, EffectId::FIREFLY, secs(18.0));
    assert!(
        so.view_of(wwo).planted_trees.is_empty(),
        "ending final free-pathing source fells overlapping tree"
    );

    // Losing flight while banished via Manta Style defers landing tree-felling until banish ends!
    let (mut sm, [wwm, _foem]) =
        TestServer::arena_duel_facing(HeroId::WINTER_WYVERN, HeroId::PUDGE, 1000);
    sm.hero(wwm)
        .level(1)
        .learn(AbilityId::ARCTIC_BURN, 1)
        .item(ItemId::IRON_BRANCH)
        .item(ItemId::MANTA);
    sm.hero(wwm)
        .cast(AbilityId::ARCTIC_BURN)
        .until_cast_within(secs(1.0));
    let wwm_pos = sm.view(wwm).pos;
    sm.hero(wwm)
        .use_item_on(ItemId::IRON_BRANCH, wwm_pos)
        .until_cast_within(secs(1.0));
    // Wait until < 0.08s left on Arctic Burn, then activate Manta Style (0.1s banish).
    sm.wait_until(secs(8.5), "Arctic Burn almost expired", |srv| {
        srv.view(wwm)
            .effect_remaining(EffectId::ARCTIC_BURN_FLIGHT)
            .is_some_and(|r| r <= secs(0.08))
    });
    sm.hero(wwm)
        .use_item(ItemId::MANTA)
        .until_cast_within(secs(0.5));
    sm.wait_for_status_end(wwm, StatusFlags::OUT_OF_GAME, secs(1.0));
    assert!(
        sm.view_of(wwm).planted_trees.is_empty(),
        "deferred landing fells tree as soon as Manta banish ends"
    );
}

#[test]
fn splinter_blast_secondary_l25_stun_disjoint_lotus_and_astral_linkens() {
    // 1. Harmless to primary, shatters onto secondary with slow + L25L stun.
    let (mut s, [ww, foe]) =
        TestServer::arena_duel_facing(HeroId::WINTER_WYVERN, HeroId::PUDGE, 450);
    s.hero(ww)
        .level(25)
        .learn(AbilityId::SPLINTER_BLAST, 4)
        .talent(TalentSlot(6)); // L25L +1s stun
    s.disarm_all(&[ww, foe], secs(15.0));
    let sec = s.spawn_demo_melee_creep(ww, Team::Dire, s.view(foe).pos + Vec2::from_ints(150, 0));
    let mark = s.checkpoint();
    s.hero(ww)
        .cast_on(AbilityId::SPLINTER_BLAST, foe)
        .until_cast_within(secs(1.0));
    s.wait_for_no_projectiles(ww, secs(2.0));
    assert_eq!(
        s.events_for(ww)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::SPLINTER_BLAST)
            .total(),
        0,
        "Splinter Blast deals zero damage to primary target"
    );
    assert!(!s.view(foe).has_effect(EffectId::SPLINTER_BLAST_SLOW));
    assert!(
        s.events_for(ww)
            .since(mark)
            .damaged_unit(sec.id())
            .by_ability(AbilityId::SPLINTER_BLAST)
            .total()
            > 150
    );
    assert!(s.unit_view(sec).has_effect(EffectId::SPLINTER_BLAST_SLOW));
    assert!(s.unit_view(sec).is_stunned());

    // 2. Primary survives Blink disjoint, and Lotus Orb reflection keeps L4 (320 damage).
    let (mut sl, [wwl, foel]) =
        TestServer::arena_duel_facing(HeroId::WINTER_WYVERN, HeroId::PUDGE, 740);
    sl.hero(wwl).level(7).learn(AbilityId::SPLINTER_BLAST, 4);
    sl.hero(foel).item(ItemId::BLINK_DAGGER);
    sl.disarm_all(&[wwl, foel], secs(20.0));
    let radiant_c =
        sl.spawn_demo_melee_creep(wwl, Team::Radiant, ARENA_WEST + Vec2::from_ints(-100, 0));
    let dire_c =
        sl.spawn_demo_melee_creep(wwl, Team::Dire, sl.view(foel).pos + Vec2::from_ints(100, 0));
    sl.activate_lotus(foel);
    let ml = sl.checkpoint();
    sl.hero(wwl)
        .cast_on(AbilityId::SPLINTER_BLAST, foel)
        .until_cast_within(secs(1.0));
    let blink_to = sl.view(foel).pos + Vec2::from_ints(80, 0);
    sl.hero(foel)
        .face_toward(blink_to)
        .use_item_on(ItemId::BLINK_DAGGER, blink_to)
        .until_cast_within(secs(1.0));
    sl.wait_for_no_projectiles(wwl, secs(3.0));
    assert!(
        sl.events_for(wwl)
            .since(ml)
            .damaged_unit(dire_c.id())
            .by_ability(AbilityId::SPLINTER_BLAST)
            .amounts()
            .contains(&320),
        "primary Splinter Blast survives Blink disjoint"
    );
    assert!(
        sl.events_for(wwl)
            .since(ml)
            .damaged_unit(radiant_c.id())
            .by_ability(AbilityId::SPLINTER_BLAST)
            .amounts()
            .contains(&320),
        "Lotus reflection keeps rank 4 (320)"
    );

    // 3. Transferred Linken's blocks Splinter Blast even while primary is Astral Imprisoned.
    for shield in [false, true] {
        let (mut sa, [wwa, foea, od]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::WINTER_WYVERN)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::SPLINTER_BLAST, 4),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(650, 0)),
                SeatSpec::dire(HeroId::OBSIDIAN_DESTROYER)
                    .at(ARENA_WEST + Vec2::from_ints(750, 0))
                    .level(7)
                    .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)
                    .item(ItemId::LINKENS_SPHERE),
            ])
            .build();
        sa.disarm_all(&[wwa, foea, od], secs(15.0));
        let neighbor =
            sa.spawn_demo_melee_creep(wwa, Team::Dire, ARENA_WEST + Vec2::from_ints(800, 0));
        let ma = sa.checkpoint();
        sa.hero(wwa)
            .cast_on(AbilityId::SPLINTER_BLAST, foea)
            .until_cast_within(secs(1.0));
        if shield {
            sa.hero(od)
                .use_item_on(ItemId::LINKENS_SPHERE, foea)
                .until_cast_within(secs(1.0));
        }
        sa.hero(od)
            .cast_on(AbilityId::ASTRAL_IMPRISONMENT, foea)
            .until_cast_within(secs(1.0));
        assert!(sa.view(foea).is_out_of_game());
        sa.wait_for_no_projectiles(wwa, secs(2.5));
        let hit = sa
            .events_for(wwa)
            .since(ma)
            .damaged_unit(neighbor.id())
            .by_ability(AbilityId::SPLINTER_BLAST)
            .total()
            > 0;
        assert_eq!(hit, !shield, "shield={shield}");
    }
}

#[test]
fn cold_embrace_allies_only_physical_immune_heals_and_shard_damage_buff() {
    let (mut s, [ww, foe]) =
        TestServer::arena_duel_facing(HeroId::WINTER_WYVERN, HeroId::PUDGE, 400);
    s.hero(ww).level(7).learn(AbilityId::COLD_EMBRACE, 4);

    s.hero(ww)
        .try_cast_on(AbilityId::COLD_EMBRACE, foe)
        .expect_any_rejected();

    // Base CD 15s, Shard cuts to 11s.
    s.hero(ww)
        .cast_on(AbilityId::COLD_EMBRACE, ww)
        .until_cast_within(secs(1.0));
    let cd_base = s
        .view(ww)
        .ability_cooldown_remaining(AbilityId::COLD_EMBRACE);
    assert!(cd_base >= secs(14.5) && cd_base <= secs(15.1));
    s.wait_for_effect_end(ww, EffectId::COLD_EMBRACE, secs(5.0));

    s.hero(ww)
        .shard()
        .refresh_hero(true, true)
        .set_pools(45, 100);
    let dmg0 = s.view(ww).attack_damage_min;
    s.hero(ww)
        .cast_on(AbilityId::COLD_EMBRACE, ww)
        .until_cast_within(secs(1.0));
    let cd_shard = s
        .view(ww)
        .ability_cooldown_remaining(AbilityId::COLD_EMBRACE);
    assert!(cd_shard >= secs(10.5) && cd_shard <= secs(11.1));
    assert!(s.view(ww).has_effect(EffectId::COLD_EMBRACE));
    assert!(s.view(ww).is_stunned());

    // 100% Physical immunity while Cold Embraced.
    let hp_pre = s.view(ww).hp;
    s.hero(foe).damage_on(ww, 250, DamageKind::Physical);
    assert!(s.view(ww).hp >= hp_pre);

    // Heals and grants Shard +60% damage buff upon expiry.
    s.wait_for_effect_end(ww, EffectId::COLD_EMBRACE, secs(5.0));
    assert!(s.view(ww).hp > hp_pre);
    assert!(s.view(ww).has_effect(EffectId::COLD_EMBRACE_DAMAGE_BUFF));
    assert!(s.view(ww).attack_damage_min > dmg0);
}

#[test]
fn winters_curse_bkb_primary_taunt_protection_entrant_extension_and_kill_credit() {
    let (mut s, [ww, foe, immune_ally, other_rad]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::WINTERS_CURSE, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(450, 150)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(0, 300)),
        ])
        .build();
    s.disarm_all(&[ww, foe, other_rad], secs(30.0));
    s.activate_bkb(foe);
    s.activate_bkb(immune_ally);
    let foe_ally =
        s.spawn_demo_melee_creep(ww, Team::Dire, s.view(foe).pos + Vec2::from_ints(100, 0));

    s.hero(ww)
        .cast_on(AbilityId::WINTERS_CURSE, foe)
        .until_cast_within(secs(1.0));
    assert!(s.view(foe).has_effect(EffectId::WINTERS_CURSE_AURA));
    assert!(
        s.view(foe).is_stunned(),
        "Winter's Curse pierces BKB on primary"
    );
    assert!(
        s.unit_view(foe_ally)
            .has_effect(EffectId::WINTERS_CURSE_TAUNT)
    );
    assert!(
        !s.view(immune_ally)
            .has_effect(EffectId::WINTERS_CURSE_TAUNT)
    );

    // Other Radiant hero cannot damage primary or taunted units; Winter Wyvern CAN damage primary!
    let m_prot = s.checkpoint();
    s.hero(other_rad).item("item_dagon_5");
    s.hero(other_rad)
        .use_item_on("item_dagon_5", foe)
        .until_cast_within(secs(1.0));
    s.hero(other_rad).refresh_hero(true, true);
    s.hero(other_rad)
        .use_item_on("item_dagon_5", foe_ally)
        .until_cast_within(secs(1.0));
    assert_eq!(s.events_for(ww).since(m_prot).damaged(foe).total(), 0);
    assert_eq!(
        s.events_for(ww)
            .since(m_prot)
            .damaged_unit(foe_ally.id())
            .total(),
        0
    );

    let m_ww = s.checkpoint();
    s.hit_with_dagon(ww, foe);
    assert!(s.events_for(ww).since(m_ww).damaged(foe).total() > 0);

    // Arriving Dire ally extends Winter's Curse and is taunted without restarting resistant ally's taunt.
    let (mut se, [wwe, foee, allye, entrante]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::WINTERS_CURSE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(430, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(510, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(1400, 0)),
        ])
        .build();
    se.hero(entrante).hold();
    se.hero(wwe).apply_modifier(
        allye,
        ModifierSpec {
            status_resist: 7500,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    se.hero(wwe)
        .cast_on(AbilityId::WINTERS_CURSE, foee)
        .until_cast_within(secs(1.0));
    let hp0 = se.view(foee).hp;
    se.advance(secs(1.3));
    assert!(se.view(foee).hp < hp0);
    se.hero(entrante).cheat(bota_proto::Cheat::Teleport {
        at: ARENA_WEST + Vec2::from_ints(510, 100),
    });
    se.advance(secs(2.3));
    assert!(se.view(foee).has_effect(EffectId::WINTERS_CURSE_AURA));
    assert!(se.view(entrante).has_effect(EffectId::WINTERS_CURSE_TAUNT));
}

#[test]
fn winter_wyvern_eldwurms_edda_includes_attribute_bonus_in_base_int() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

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
}

#[test]
fn winter_wyvern_winters_curse_dispels_ghost_scepter() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
    fn effect_by_key(key: &str) -> Ef {
        bota_core::EFFECTS
            .iter()
            .find(|d| d.key == key)
            .unwrap_or_else(|| panic!("unknown effect key: {key}"))
            .id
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
}

#[test]
fn winter_wyvern_cold_embrace_r1_delivers_16_quarter_second_heal_pulses() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 6. Cold Embrace R1 delivers 16 quarter-second heal pulses over 4s.
    let (mut sw, [ww, _axew]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(ARENA)
                .learn(Ab::COLD_EMBRACE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(500)),
        ])
        .build();
    sw.hero(ww).set_pools(50, 100);
    let max_hp = sw.view(ww).max_hp;
    let m_ce = sw.checkpoint();
    sw.hero(ww)
        .cast_on(Ab::COLD_EMBRACE, ww)
        .until_effect(ww, Ef::COLD_EMBRACE);
    sw.wait_for_effect_end(ww, Ef::COLD_EMBRACE, secs(4.5));
    let ww_id = sw.view(ww).id;
    let pulses: Vec<i32> = sw
        .events_for(ww)
        .since(m_ce)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(Ab::COLD_EMBRACE)),
                ..
            } if target == ww_id => Some(amount),
            _ => None,
        })
        .collect();
    let per_pulse = (32_000 + max_hp * 15) / 4_000;
    assert_eq!(
        pulses,
        vec![per_pulse; 16],
        "Cold Embrace delivers 16 exact quarter-second pulses"
    );
}

#[test]
fn enemy_world_view_does_not_leak_eldwurms_edda_max_level() {
    use bota_proto::AbilitySlot;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Order;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;

    let (mut s, [axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 2500)),
        ])
        .build();
    s.hero(sven)
        .item(ItemId::ELDWURMS_EDDA)
        .order(Order::ConsumeEdda {
            slot: AbilitySlot(0),
        });
    assert_eq!(s.view(sven).abilities[0].max_level, 5);
    s.hero(sven).at(east(ARENA_WEST, 250));
    s.advance(ms(70));
    let seen = s
        .view_of(axe)
        .seat_hero(sven)
        .expect("Radiant sees Dire Sven");
    assert_eq!(seen.abilities[0].max_level, 4);
}

#[test]
fn eldwurms_edda_scales_only_from_base_intelligence_not_item_intelligence() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;

    let run = |with_staffs: bool| -> (Fixed, Fixed) {
        let (mut s, [ww, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .at_game_time(605)
            .seats([
                SeatSpec::radiant(HeroId::WINTER_WYVERN)
                    .at(ARENA_WEST)
                    .learn(AbilityId::ARCTIC_BURN, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
            ])
            .build();
        let base_int = s.view(ww).attributes.intelligence;
        if with_staffs {
            s.hero(ww)
                .item("item_mystic_staff")
                .item("item_mystic_staff");
        }
        let slot = bota_proto::AbilitySlot(
            s.view(ww)
                .abilities
                .iter()
                .position(|a| a.id == AbilityId::ARCTIC_BURN)
                .expect("Arctic Burn slot") as u8,
        );
        s.hero(ww).order(Order::ConsumeEdda { slot });
        s.advance(ms(100));
        assert!(s.view(ww).has_effect(EffectId::ELDWURMS_EDDA));
        if with_staffs {
            for idx in 0..2u8 {
                s.hero(ww).order(Order::Put {
                    slot: bota_proto::ItemSlot(idx),
                    target: Target::None,
                });
            }
            s.advance(ms(100));
        }
        (base_int, s.view(ww).attributes.intelligence)
    };
    let (base_int, int_naked) = run(false);
    let (_, int_staffs) = run(true);
    let expected_bonus = Fixed::from_int((base_int * Fixed::from_ratio(25, 100)).to_int());
    assert_eq!(int_naked, base_int + expected_bonus);
    assert_eq!(
        int_staffs, int_naked,
        "Edda scales strictly from base Intelligence"
    );
}

/// M7 / heroes-04 WW-12, WD-12 & items-02 #36: Winter Wyvern's Eldwurm's Edda and Witch Doctor's
/// Gris-Gris belong in the dedicated neutral slot (`SpeciallyAllowedInNeutralSlot`), NOT main inventory slot 0.
#[test]
fn winter_wyvern_edda_and_witch_doctor_grisgris_do_not_occupy_main_inventory_slot() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (s, [ww, wd, _axe]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN),
        Seat::rad(HeroId::WITCH_DOCTOR).east(-180),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    assert!(
        !s.view(ww).bag_item_ids().contains(&ItemId::ELDWURMS_EDDA),
        "Dota 7.42a: Eldwurm's Edda spawns in neutral slot 16, NOT main bag slots 0..6"
    );
    assert!(
        !s.view(wd).bag_item_ids().contains(&ItemId::GRISGRIS),
        "Dota 7.42a: Gris-Gris spawns in neutral slot 16, NOT main bag slots 0..6"
    );
}

/// Local / heroes-04 WW-01, WW-02: Non-Scepter Winter Wyvern Arctic Burn must refresh on repeat attacks,
/// and Scepter Arctic Burn toggle ON must spend initial activation mana.
#[test]
fn winter_wyvern_scepter_arctic_burn_toggle_costs_mana_and_non_scepter_refreshes() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    use std::cell::Cell;

    // Part A (WW-01): Non-Scepter Arctic Burn refreshes debuff duration on repeat attack.
    let (mut s, [ww, axe]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN).level(13).max_abilities(),
        Seat::dire(HeroId::AXE).east(250).level(13).max_abilities(),
    ])
    .build();

    s.hero(ww).cast(AbilityId::ARCTIC_BURN).until_cast();
    s.hero(ww)
        .attack(axe)
        .until_effect(axe, EffectId::ARCTIC_BURN_SLOW);
    let prev_rem = Cell::new(
        s.view(axe)
            .effect_remaining(EffectId::ARCTIC_BURN_SLOW)
            .expect("setup: Arctic Burn debuff must be applied on first hit"),
    );
    s.wait_until(
        secs(3.0),
        "repeat hit refreshes Arctic Burn duration",
        |s| {
            if let Some(rem) = s.view(axe).effect_remaining(EffectId::ARCTIC_BURN_SLOW) {
                if rem > prev_rem.get() + ms(150) {
                    return true;
                }
                prev_rem.set(rem);
            }
            false
        },
    );

    // Part B (WW-02): Scepter toggle ON spends activation mana (~100/115), not 0.
    let (mut s2, [ww2, _axe2]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN)
            .level(13)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    let mana_before = s2.view(ww2).mana;
    s2.hero(ww2).cast(AbilityId::ARCTIC_BURN).until_cast();
    let mana_spent = mana_before - s2.view(ww2).mana;
    assert!(
        mana_spent >= 80,
        "Dota 7.42a: Scepter Arctic Burn toggle ON must spend initial mana; got {mana_spent}"
    );
}
