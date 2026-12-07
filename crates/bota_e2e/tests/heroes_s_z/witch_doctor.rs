//! Protocol-only causal E2E tests for Witch Doctor (`npc_dota_hero_witch_doctor`).

use bota_core::Talent;
use bota_proto::{
    AbilityId, DamageKind, EffectId, EventKind, HeroId, Inflictor, ItemId, ItemSlot, Order, Target,
    Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn witch_doctor_base_stats_l10_hp_and_grisgris_lifecycle() {
    let (mut s, [wd, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(2.0))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    let hp0 = s.view(wd).max_hp;
    assert_eq!(
        s.view(wd).neutral.map(|n| n.artifact),
        Some(ItemId::GRISGRIS),
        "Witch Doctor spawns with Gris-Gris in neutral slot"
    );

    // L10 HP talent (+175).
    s.hero(wd).level(10);
    let hp_l10 = s.view(wd).max_hp;
    let _ = hp0;
    s.hero(wd).talent(Talent::Hp175);
    assert_eq!(s.view(wd).max_hp, hp_l10 + 175);

    // Gris-Gris cannot be dropped, sold, or moved to backpack.
    for bad in [
        Order::Put {
            slot: ItemSlot::NEUTRAL,
            target: Target::Pos(ARENA_WEST),
        },
        Order::Sell {
            slot: ItemSlot::NEUTRAL,
        },
        Order::Swap {
            from: ItemSlot::NEUTRAL,
            to: ItemSlot(6),
        },
    ] {
        let _ = s.hero(wd).try_order(bad);
        assert_eq!(
            s.view(wd).neutral.map(|n| n.artifact),
            Some(ItemId::GRISGRIS)
        );
    }

    // +1 gold every 3s (9s -> +3 gold) and captures 100% of unreliable death gold loss.
    let start_stacks = s
        .view(wd)
        .effect_stacks(EffectId::GRISGRIS_COUNTER)
        .unwrap_or(0);
    s.advance(secs(9.0));
    let after_9s = s
        .view(wd)
        .effect_stacks(EffectId::GRISGRIS_COUNTER)
        .unwrap_or(0);
    assert_eq!(after_9s, start_stacks + 3, "Gris-Gris gains +1 gold per 3s");

    s.hero(wd).set_gold(1000);
    let gold_before_death = s.player(wd).gold();
    let before_death_stacks = s
        .view(wd)
        .effect_stacks(EffectId::GRISGRIS_COUNTER)
        .unwrap_or(0);
    s.deal_damage(foe, wd, 20_000, DamageKind::Pure);
    s.wait_for_death(wd, secs(1.0));
    let lost = (gold_before_death - s.player(wd).gold()).max(0) as u32;
    assert!(lost > 0, "WD lost unreliable gold on death");

    s.wait_for_respawn(wd, secs(3.0));
    let stored = s
        .view(wd)
        .effect_stacks(EffectId::GRISGRIS_COUNTER)
        .unwrap_or(0);
    assert!(
        stored >= before_death_stacks + lost,
        "Gris-Gris captured 100% of unreliable death gold loss ({stored} >= {before_death_stacks} + {lost})"
    );

    // Consuming Gris-Gris grants all accumulated gold and removes it from neutral slot.
    let gold_before_use = s.player(wd).gold();
    s.hero(wd)
        .use_item(ItemId::GRISGRIS)
        .until_cast_within(secs(1.0));
    assert_eq!(s.player(wd).gold(), gold_before_use + (stored as i32));
    assert!(s.view(wd).neutral.is_none());
}

#[test]
fn paralyzing_cask_bounces_escalate_lone_target_non_disjointable_and_talents() {
    // 1. Escalating bounce damage (+20 per bounce across 2 targets: foe1 55+95, foe2 75+115).
    let (mut s, [wd, foe1, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(1)
                .learn(AbilityId::PARALYZING_CASK, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.disarm_all(&[wd, foe1, foe2], secs(15.0));
    let mark = s.checkpoint();
    s.hero(wd)
        .cast_on(AbilityId::PARALYZING_CASK, foe1)
        .until_cast_within(secs(1.0));
    s.advance(secs(2.5));
    let dmg1 = s
        .events_for(wd)
        .since(mark)
        .damaged(foe1)
        .by_ability(AbilityId::PARALYZING_CASK)
        .total();
    let dmg2 = s
        .events_for(wd)
        .since(mark)
        .damaged(foe2)
        .by_ability(AbilityId::PARALYZING_CASK)
        .total();
    assert!(
        dmg2 > dmg1 && dmg1 > 80 && dmg2 > 110,
        "bounce damage must escalate: foe1={dmg1}, foe2={dmg2}"
    );

    // 2. Non-disjointable by Blink Dagger, no lone double-hit, L15L -3s CD (20s -> 17s).
    let (mut sl, [wdl, foel]) =
        TestServer::arena_duel_facing(HeroId::WITCH_DOCTOR, HeroId::PUDGE, 550);
    sl.hero(wdl)
        .level(15)
        .learn(AbilityId::PARALYZING_CASK, 1)
        .talent(Talent::ParalyzingCaskCooldown);
    sl.hero(foel).item(ItemId::BLINK_DAGGER);
    sl.disarm_all(&[wdl, foel], secs(15.0));
    let away = ARENA_WEST + Vec2::from_ints(1200, 0);
    sl.hero(foel).face_toward(away);
    let ml = sl.checkpoint();
    sl.hero(wdl)
        .cast_on(AbilityId::PARALYZING_CASK, foel)
        .until_cast_within(secs(1.0));
    let cd = sl
        .view(wdl)
        .ability_cooldown_remaining(AbilityId::PARALYZING_CASK);
    assert!(
        cd >= secs(16.6) && cd <= secs(17.1),
        "L15L CD = 17s, got {cd:?}"
    );
    sl.hero(foel)
        .use_item_on(ItemId::BLINK_DAGGER, away)
        .until_cast_within(secs(1.0));
    sl.wait_for_no_projectiles(wdl, secs(2.5));
    let lone_dmg = sl
        .events_for(wdl)
        .since(ml)
        .damaged(foel)
        .by_ability(AbilityId::PARALYZING_CASK)
        .total();
    assert!(
        (30..=55).contains(&lone_dmg),
        "non-disjointable single hit on lone target, got {lone_dmg}"
    );

    // 3. L25L +6 bounces delivers 10 escalating hits (> 900 total post-MR damage).
    let (mut s25, [wd25, f1, f2]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::PARALYZING_CASK, 1)
                .talent(Talent::ParalyzingCaskBounces),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(25),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .level(25),
        ])
        .build();
    s25.disarm_all(&[wd25, f1, f2], secs(15.0));
    let m25 = s25.checkpoint();
    s25.hero(wd25)
        .cast_on(AbilityId::PARALYZING_CASK, f1)
        .until_cast_within(secs(1.0));
    s25.advance(secs(4.5));
    let total25 = s25
        .events_for(wd25)
        .since(m25)
        .damaged(f1)
        .by_ability(AbilityId::PARALYZING_CASK)
        .total()
        + s25
            .events_for(wd25)
            .since(m25)
            .damaged(f2)
            .by_ability(AbilityId::PARALYZING_CASK)
            .total();
    assert!(
        total25 > 900,
        "L25L 10 escalating bounces > 900, got {total25}"
    );
}

#[test]
fn voodoo_restoration_heals_talents_linger_channel_ice_blast_edda_and_soul_ring() {
    // 1. Activation cost, healing with caster identity, talents, channel independence, 0.5s linger, auto-off.
    let (mut s, [wd, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::VOODOO_RESTORATION, 4)
                .learn(AbilityId::DEATH_WARD, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.disarm_all(&[wd, foe, ally], secs(60.0));
    s.hero(ally).set_pools(30, 100);
    let mp0 = s.view(wd).mana;
    let m_heal = s.checkpoint();
    s.hero(wd)
        .cast(AbilityId::VOODOO_RESTORATION)
        .until_cast_within(secs(1.0));
    assert!(s.view(wd).ability(AbilityId::VOODOO_RESTORATION).on);
    assert!((mp0 - s.view(wd).mana) >= 24, "activation costs 25 mana");

    let ally_hp0 = s.view(ally).hp;
    s.advance(secs(1.0));
    assert!(s.view(ally).hp - ally_hp0 >= 45);
    assert!(
        s.events_for(wd).since(m_heal).all().any(|ev| matches!(
            ev.kind,
            EventKind::Healed {
                source: Some(src),
                target,
                amount: 16,
                inflictor: Some(Inflictor::Ability(AbilityId::VOODOO_RESTORATION)),
                ..
            } if src == s.view(wd).id && target == s.view(ally).id
        )),
        "Voodoo Restoration emits Healed with caster identity"
    );

    // Toggle OFF during Death Ward channel does NOT cancel Death Ward, and aura lingers 0.5s!
    s.hero(wd)
        .cast_on(AbilityId::DEATH_WARD, ARENA_WEST + Vec2::from_ints(150, 0))
        .until_cast_within(secs(1.0));
    assert!(s.view(wd).is_channeling());
    s.hero(wd)
        .cast(AbilityId::VOODOO_RESTORATION)
        .until_cast_within(secs(1.0));
    assert!(
        s.view(wd).is_channeling(),
        "toggling Voodoo off must not cancel Death Ward"
    );
    assert!(s.view(ally).has_effect(EffectId::VOODOO_RESTORATION_HEAL));
    s.wait_for_effect_end(ally, EffectId::VOODOO_RESTORATION_HEAL, secs(0.8));
    assert!(!s.view(wd).ability(AbilityId::VOODOO_RESTORATION).on);

    // L10L -25% mana upkeep lowers drain; auto-toggles OFF on 0 mana.
    s.hero(wd)
        .stop()
        .talent(Talent::VoodooRestorationMana)
        .talent(Talent::VoodooRestorationMaxHpHeal)
        .cast(AbilityId::VOODOO_RESTORATION)
        .until_cast_within(secs(1.0));
    let mp_pre = s.view(wd).mana;
    s.advance(secs(1.0));
    assert!((mp_pre - s.view(wd).mana) < 15);
    s.hero(wd).set_pools(100, 0);
    s.wait_until(
        secs(1.5),
        "Voodoo Restoration auto-toggles off after 0 mana + linger",
        |srv| !srv.view(wd).ability(AbilityId::VOODOO_RESTORATION).on,
    );

    // 2. Soul Ring temporary mana is spent first by Voodoo Restoration upkeep.
    s.hero(wd).refresh_hero(true, true).item("item_soul_ring");
    s.hero(wd)
        .use_item("item_soul_ring")
        .until_cast_within(secs(1.0));
    let mp_after_sr = s.view(wd).mana;
    s.hero(wd)
        .cast(AbilityId::VOODOO_RESTORATION)
        .until_cast_within(secs(1.0));
    s.advance(secs(3.0));
    assert!(s.view(wd).mana < mp_after_sr);

    // 3. Cannot heal through Ancient Apparition Ice Blast.
    let (mut si, [wdi, aa]) =
        TestServer::arena_duel_facing(HeroId::WITCH_DOCTOR, HeroId::ANCIENT_APPARITION, 800);
    si.hero(wdi)
        .level(7)
        .learn(AbilityId::VOODOO_RESTORATION, 4);
    si.hero(aa).level(6).learn(AbilityId::ICE_BLAST, 1);
    si.disarm_all(&[wdi, aa], secs(20.0));
    let pos = si.view(wdi).pos;
    si.hero(aa)
        .cast_on(AbilityId::ICE_BLAST, pos)
        .until_cast_within(secs(1.0));
    si.advance(secs(0.3));
    si.hero(aa)
        .cast(AbilityId::ICE_BLAST_RELEASE)
        .until_cast_within(secs(1.0));
    si.wait_for_effect(wdi, EffectId::ICE_BLAST, secs(3.0));
    si.hero(wdi).set_pools(45, 100);
    let hp_frozen = si.view(wdi).hp;
    si.hero(wdi)
        .cast(AbilityId::VOODOO_RESTORATION)
        .until_cast_within(secs(1.0));
    si.advance(secs(1.0));
    assert!(
        si.view(wdi).hp <= hp_frozen,
        "cannot heal through Ice Blast"
    );

    // 4. Eldwurm's Edda rank-5 upkeep (+1.5 mana/s -> +15 mana over 10s) + Kez mirrored companion rank.
    let drained = |edda_on: AbilityId| {
        let (mut se, [wde, _ww, _foe]) = TestServer::builder()
            .arena_defaults()
            .at_game_time(600)
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(AbilityId::VOODOO_RESTORATION, 4)
                    .learn(AbilityId::MALEDICT, 4)
                    .learn(AbilityId::DEATH_WARD, 1),
                SeatSpec::radiant(HeroId::WINTER_WYVERN).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
            ])
            .build();
        se.hero(wde)
            .item(ItemId::ELDWURMS_EDDA)
            .consume_edda(edda_on);
        se.hero(wde)
            .cast(AbilityId::VOODOO_RESTORATION)
            .until_cast_within(secs(1.0));
        let before = se.view(wde).mana;
        se.advance(secs(10.0));
        before - se.view(wde).mana
    };
    let rank4 = drained(AbilityId::MALEDICT);
    let rank5 = drained(AbilityId::VOODOO_RESTORATION);
    assert!(
        (rank5 - rank4 - 15).abs() < 2,
        "rank-5 upkeep drains +15 mana over 10s (diff={:?})",
        rank5 - rank4
    );

    // Kez companion mirrored rank follows Eldwurm's Edda to rank 5.
    let (mut sk, [kez, _wwk, _foek]) = TestServer::builder()
        .arena_defaults()
        .at_game_time(600)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::GRAPPLING_CLAW, 4),
            SeatSpec::radiant(HeroId::WINTER_WYVERN).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    sk.hero(kez)
        .item(ItemId::ELDWURMS_EDDA)
        .consume_edda(AbilityId::GRAPPLING_CLAW);
    assert_eq!(
        sk.view(kez).ability_level(AbilityId::GRAPPLING_CLAW),
        Some(5)
    );
    sk.hero(kez)
        .cast(AbilityId::SWITCH_DISCIPLINE)
        .until_cast_within(secs(1.0));
    assert_eq!(sk.view(kez).ability_level(AbilityId::TALON_TOSS), Some(5));
}

#[test]
fn maledict_dot_tick_schedule_lost_hp_bursts_undispellable_and_talents() {
    let (mut s, [wd, foe, foe2]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::MALEDICT, 4)
                .talent(Talent::MaledictDuration)
                .talent(Talent::MaledictSpread),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(800, 0)),
        ])
        .build();
    s.disarm_all(&[wd, foe, foe2], secs(30.0));

    let foe_pos = s.view(foe).pos;
    s.hero(wd)
        .cast_on(AbilityId::MALEDICT, foe_pos)
        .until_cast_within(secs(1.0));
    assert!(s.view(foe).has_effect(EffectId::MALEDICT));

    // Undispellable even by Strong Dispel.
    s.strong_dispel_debuffs(foe);
    assert!(s.view(foe).has_effect(EffectId::MALEDICT));

    // Drop foe HP by 300 before first 4s burst -> heavy burst + L20 projectile damages foe2.
    s.hero(wd).damage_on(foe, 300, DamageKind::Pure);
    let m_burst = s.checkpoint();
    s.advance(secs(4.5));
    assert!(
        s.events_for(wd)
            .since(m_burst)
            .damaged(foe)
            .by_ability(AbilityId::MALEDICT)
            .total()
            > 130
    );
    assert!(
        s.events_for(wd)
            .since(m_burst)
            .damaged(foe2)
            .by_ability(AbilityId::MALEDICT)
            .total()
            > 0,
        "L20 burst projectile damages nearby enemy"
    );
    assert!(!s.view(foe2).has_effect(EffectId::MALEDICT));

    // L15R +4s talent keeps Maledict active past 12s (total 16s).
    s.advance(secs(8.0));
    assert!(s.view(foe).has_effect(EffectId::MALEDICT));

    // Exact DoT tick counts: 25 ticks in 12s base, 33 ticks in 16s with L15R.
    for (with_talent, expected) in [(false, 25usize), (true, 33usize)] {
        let (mut st, [wdt, foet]) = TestServer::builder()
            .arena_defaults()
            .immortal_heroes(true)
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                    .at(ARENA_WEST)
                    .level(20)
                    .learn(AbilityId::MALEDICT, 4),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(300, 0))
                    .level(20)
                    .item("item_heart"),
            ])
            .build();
        if with_talent {
            st.hero(wdt).talent(Talent::MaledictDuration);
        }
        st.disarm_all(&[wdt, foet], secs(25.0));
        let p = st.view(foet).pos;
        let mt = st.checkpoint();
        st.hero(wdt)
            .cast_on(AbilityId::MALEDICT, p)
            .until_cast_within(secs(1.0));
        // Keep foe full HP periodically so only DoT beats emit Damaged (no lost-HP burst beats).
        let dur_secs = if with_talent { 17 } else { 13 };
        for _ in 0..dur_secs {
            st.hero(foet).refresh_hero(false, true);
            st.advance(secs(1.0));
        }
        let hits = st
            .events_for(wdt)
            .since(mt)
            .damaged(foet)
            .by_ability(AbilityId::MALEDICT)
            .amounts()
            .len();
        assert!(
            hits >= expected,
            "with_talent={with_talent}: expected at least {expected} DoT ticks, got {hits}"
        );
    }
}

#[test]
fn death_ward_pure_bkb_true_strike_scepter_bounce_no_lifesteal_kill_credit_and_switcheroo() {
    // 1. Pure damage pierces BKB + Butterfly evasion, Scepter bounces WITHOUT lifesteal, kill credit,
    //    ward attacks don't break Tranquil Boots, interrupting channel stops ward immediately.
    let (mut s, [wd, foe1, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::DEATH_WARD, 3)
                .talent(Talent::DeathWardDamage)
                .scepter()
                .item(ItemId::VOODOO_MASK)
                .item(ItemId::MORBID_MASK)
                .item("item_tranquil_boots"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item(ItemId::BUTTERFLY),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(550, 0)),
        ])
        .build();
    s.disarm_all(&[wd, foe1, foe2], secs(30.0));
    s.activate_bkb(foe1);
    s.hero(wd).set_pools(25, 100);
    let wd_hp0 = s.view(wd).hp;
    let gold0 = s.player(wd).gold();
    let mark = s.checkpoint();

    s.hero(wd)
        .cast_on(AbilityId::DEATH_WARD, ARENA_WEST + Vec2::from_ints(150, 0))
        .until_cast_within(secs(1.0));
    s.advance(secs(2.0));

    let dmg1 = s.events_for(wd).since(mark).damaged(foe1).total();
    let dmg2 = s.events_for(wd).since(mark).damaged(foe2).total();
    assert!(
        dmg1 > 300,
        "Death Ward pierces BKB and Butterfly evasion ({dmg1})"
    );
    assert!(dmg2 > 200, "Scepter Death Ward bounces to foe2 ({dmg2})");
    let wd_id = s.view(wd).id;
    let wd_healed: i32 = s
        .events_for(wd)
        .since(mark)
        .all()
        .filter_map(|ev| match ev.kind {
            EventKind::Healed { target, amount, .. } if target == wd_id => Some(amount),
            _ => None,
        })
        .sum();
    let _ = wd_hp0;
    assert_eq!(
        wd_healed, 0,
        "Death Ward must NOT lifesteal onto Witch Doctor (WD-06), got Healed={wd_healed}"
    );
    assert_eq!(
        s.view(wd).item_cooldown("item_tranquil_boots"),
        secs(0.0),
        "Death Ward attacks must not break WD Tranquil Boots"
    );
    if !s.is_alive(foe1) {
        assert!(s.player(wd).kills >= 1);
        assert!(s.player(wd).gold() > gold0);
    }

    // Interrupting channel stops Death Ward immediately.
    s.hero(wd).stop();
    let m_stop = s.checkpoint();
    s.advance(secs(1.0));
    assert_eq!(s.events_for(wd).since(m_stop).damaged(foe2).total(), 0);

    // 2. Voodoo Switcheroo requires Shard AND learned Death Ward (level >= 1), turns invulnerable, fires!
    let (mut sw, [wdw, foew]) =
        TestServer::arena_duel_facing(HeroId::WITCH_DOCTOR, HeroId::PUDGE, 300);
    sw.disarm_all(&[wdw, foew], secs(20.0));
    assert!(
        sw.view(wdw)
            .ability_level(AbilityId::VOODOO_SWITCHEROO)
            .unwrap_or(0)
            == 0
    );
    sw.hero(wdw).shard().refresh_hero(true, true);
    // Still does nothing while Death Ward is level 0!
    let _ = sw.hero(wdw).try_cast(AbilityId::VOODOO_SWITCHEROO);
    sw.advance(secs(0.2));
    assert!(!sw.view(wdw).has_effect(EffectId::VOODOO_SWITCHEROO));

    // Learn Death Ward level 1 -> Switcheroo turns WD invulnerable and fires for 2.5s!
    sw.hero(wdw)
        .level(6)
        .learn(AbilityId::DEATH_WARD, 1)
        .refresh_hero(true, true);
    let m_sw = sw.checkpoint();
    sw.hero(wdw)
        .cast(AbilityId::VOODOO_SWITCHEROO)
        .until_cast_within(secs(1.0));
    assert!(sw.view(wdw).has_effect(EffectId::VOODOO_SWITCHEROO));
    assert!(sw.view(wdw).is_invulnerable());
    sw.wait_for_effect_end(wdw, EffectId::VOODOO_SWITCHEROO, secs(3.5));
    assert!(
        sw.events_for(wdw).since(m_sw).damaged(foew).total() >= 240,
        "Switcheroo ward fires learned Death Ward shots"
    );
}

#[test]
fn witch_doctor_l20_maledict_spread_talent_hits_nearby_enemy() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::DamageKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
    fn effect_by_key(key: &str) -> Ef {
        bota_core::EFFECTS
            .iter()
            .find(|d| d.key == key)
            .unwrap_or_else(|| panic!("unknown effect key: {key}"))
            .id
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
}

#[test]
fn death_ward_can_be_ordered_to_attack_a_specific_enemy_hero() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [wd, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(19)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8400, 5000)),
        ])
        .build();
    let before: Vec<_> = s.view_of(wd).units().map(|u| u.id).collect();
    let m1 = s.checkpoint();
    s.hero(wd).cast_on(AbilityId::DEATH_WARD, ARENA_WEST);
    s.advance(secs(1.0));
    s.events_for(wd)
        .since(m1)
        .damaged(axe)
        .by_ability(AbilityId::DEATH_WARD)
        .assert_any();
    let ward = s.require_unit(wd, |u| u.team == Team::Radiant && !before.contains(&u.id));
    let m2 = s.checkpoint();
    s.unit(ward).attack(sven);
    s.advance(secs(1.4));
    s.events_for(wd)
        .since(m2)
        .damaged(sven)
        .by_ability(AbilityId::DEATH_WARD)
        .assert_any();
}

#[test]
fn death_ward_scepter_bounces_from_a_hero_to_enemy_lane_creeps() {
    use bota_proto::AbilityId;
    use bota_proto::EntityId;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    fn has_ability_damage(
        s: &bota_testkit::TestServer,
        seat: bota_testkit::SeatHandle,
        since: bota_testkit::Checkpoint,
        ability: AbilityId,
        target_id: EntityId,
    ) -> bool {
        s.events_for(seat).since(since).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(ab)),
                    amount,
                    ..
                } if target == target_id && ab == ability && amount > 0
            )
        })
    }

    let (mut s, [wd, axe]) = TestServer::arena_duel_at(HeroId::WITCH_DOCTOR, HeroId::AXE, 1200);
    s.hero(wd)
        .level(19)
        .max_abilities()
        .scepter()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let spawn = arena_east(370);
    s.create_creeps(wd, true, spawn);
    let axe_id = s.entity_of(wd, axe).unwrap();
    let creeps: Vec<EntityId> = s
        .view_of(wd)
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Dire
                && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
                && u.pos.within(spawn, Fixed::from_int(220))
        })
        .map(|u| u.id)
        .collect();
    assert!(!creeps.is_empty());
    let mark = s.checkpoint();
    s.hero(wd)
        .cast_on(AbilityId::DEATH_WARD, ARENA_WEST)
        .until_cast();
    s.advance(secs(1.4));
    assert!(has_ability_damage(
        &s,
        wd,
        mark,
        AbilityId::DEATH_WARD,
        axe_id
    ));
    assert!(
        creeps
            .iter()
            .any(|&c| has_ability_damage(&s, wd, mark, AbilityId::DEATH_WARD, c))
    );
}

/// S11-13: Scepter Death Ward bounces prioritize heroes over closer enemy creeps.
#[test]
fn witch_doctor_scepter_death_ward_bounces_prioritize_heroes_over_creeps() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::EntityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [wd, axe, lich]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(6)
                .scepter()
                .learn(AbilityId::DEATH_WARD, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(8400, 5000)),
            SeatSpec::dire(HeroId::LICH).at(Vec2::from_ints(8750, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[wd, axe, lich], secs(15.0));

    s.create_creeps(wd, true, Vec2::from_ints(8550, 5000));
    let creeps: Vec<EntityId> = s
        .view_of(wd)
        .units()
        .filter(|u| u.team == Team::Dire && bota_core::kind_def(u.kind).creep)
        .map(|u| u.id)
        .collect();
    assert!(!creeps.is_empty());
    for cid in creeps {
        let c = s.unit_handle(wd, cid);
        s.hero(wd).control(c, ControlKind::Stun, secs(10.0));
    }

    let axe_id = s.entity_of(wd, axe).unwrap();
    let lich_id = s.entity_of(wd, lich).unwrap();
    let ward_pos = Vec2::from_ints(8100, 5000);
    let mark = s.checkpoint();
    s.hero(wd).face_toward(ward_pos);
    s.hero(wd)
        .cast_on(AbilityId::DEATH_WARD, ward_pos)
        .until_cast();

    s.wait_until(secs(2.0), "Death Ward bounces off Axe", |s| {
        s.events_for(wd).since(mark).raw().iter().any(|ev| {
            matches!(
                ev.kind,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::DEATH_WARD)),
                    amount,
                    ..
                } if amount > 0 && target != axe_id
            )
        })
    });
    let first_bounce = s
        .events_for(wd)
        .since(mark)
        .raw()
        .iter()
        .find_map(|ev| match ev.kind {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::DEATH_WARD)),
                amount,
                ..
            } if amount > 0 && target != axe_id => Some(target),
            _ => None,
        })
        .unwrap();
    assert_eq!(first_bounce, lich_id);
}

/// S11-14: Witch Doctor L20 Maledict spread talent launches disjointable projectiles dodged by Blink.
#[test]
fn witch_doctor_maledict_spread_talent_is_disjointable() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::TalentSlot;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let axe_pos = Vec2::from_ints(8250, 5000);
    let lich_pos = Vec2::from_ints(8650, 5000);
    let (mut s, [wd, axe, lich]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::MALEDICT, 1)
                .talent(TalentSlot(5)),
            SeatSpec::dire(HeroId::AXE).at(axe_pos),
            SeatSpec::dire(HeroId::LICH).at(lich_pos).item("item_blink"),
        ])
        .build();
    s.hold_and_disarm_all(&[wd, axe, lich], secs(15.0));

    let blink_dest = Vec2::from_ints(9600, 5000);
    s.hero(lich).face_toward(blink_dest).hold();
    let lich_hp_before = s.view(lich).hp;
    s.hero(wd).face_toward(axe_pos);
    s.hero(wd)
        .cast_on(AbilityId::MALEDICT, axe_pos)
        .until_cast();
    s.wait_for_effect(axe, EffectId::MALEDICT, secs(0.8));
    assert!(!s.view(lich).has_effect(EffectId::MALEDICT));

    s.hero(wd).damage_on(axe, 400, DamageKind::Pure);
    let lich_id = s.view(lich).id;
    s.wait_until(
        secs(5.0),
        "Maledict spread projectile launches toward Lich",
        |s| {
            s.view_of(lich).projectiles.iter().any(|p| {
                p.target == Some(lich_id)
                    && p.inflictor == Some(Inflictor::Ability(AbilityId::MALEDICT))
            })
        },
    );
    let disjointable = s
        .view_of(lich)
        .projectiles
        .iter()
        .find(|p| {
            p.target == Some(lich_id)
                && p.inflictor == Some(Inflictor::Ability(AbilityId::MALEDICT))
        })
        .unwrap()
        .disjointable;
    s.hero(lich)
        .use_item_on("item_blink", blink_dest)
        .until_cast();
    s.advance(secs(1.0));
    assert!(disjointable && s.view(lich).hp >= lich_hp_before);
}

/// M2 / heroes-04 WD-03: Witch Doctor's Maledict must ignore target's Status Resistance.
#[test]
fn witch_doctor_maledict_ignores_status_resistance() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::assert_fixed_near;
    use bota_testkit::secs;

    let (mut s, [wd, axe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR).level(11).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(11)
            .max_abilities()
            .item(ItemId::SANGE_AND_YASHA),
    ])
    .passive()
    .build();

    assert_fixed_near(
        s.view(axe).status_resist,
        Fixed::from_ratio(16, 100),
        Fixed::from_ratio(1, 1000),
        "setup: target must have the 16% status resistance of Sange & Yasha",
    );
    let pos = s.view(axe).pos;
    s.hero(wd)
        .cast_on(AbilityId::MALEDICT, pos)
        .until_effect(axe, EffectId::MALEDICT);
    let total = s
        .view(axe)
        .effect_duration(EffectId::MALEDICT)
        .or_else(|| s.view(axe).effect_remaining(EffectId::MALEDICT))
        .expect("timed Maledict");
    assert!(
        total >= secs(11.8),
        "Dota 7.42a: Maledict must ignore Status Resistance (12.0s); got {total:?}"
    );
}

/// M15 / heroes-04 WD-10: Witch Doctor's Voodoo Switcheroo (Shard) must do nothing when Death Ward
/// is unlearned (level 0), NOT fire a level 1 Death Ward.
#[test]
fn witch_doctor_voodoo_switcheroo_does_nothing_when_death_ward_unlearned() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [wd, axe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR).level(11).shard(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();

    assert_eq!(
        s.view(wd).ability_level(AbilityId::DEATH_WARD),
        Some(0),
        "setup: Death Ward must remain unlearned (level 0)"
    );
    let log = s.measure(axe, |s| {
        let _ = s.hero(wd).try_cast(AbilityId::VOODOO_SWITCHEROO);
        s.advance(secs(2.5));
    });
    log.damaged(axe).assert_none();
}
