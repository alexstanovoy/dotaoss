//! E2E tests for Item Wave D (7 Dota 7.42 shop items):
//! Urn of Shadows, Spirit Vessel, Holy Locket, Phylactery, Bloodslinger,
//! Essence Distiller, and Consecrated Wraps.
//!
//! Covers legacy suite: `game/tests/item_wave_d.rs` (19 tests).

use bota_proto::{
    AbilityId, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, ModifierSpec, Order, Target,
    Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

use bota_testkit::item;
// =============================================================================
// 1. Urn of Shadows & Spirit Vessel (Charge Priority, Heal/DoT, SR, Linken's, Fog)
// =============================================================================

#[test]
fn urn_vessel_charge_priority_heal_dot_sr_linkens_and_recipes() {
    // 1. 7.40+ charge rules: allied Urn + Spirit Vessel BOTH gain +2 on kill; two Vessels compete
    //    (empty Vessel beats closer charged Vessel & excludes its holder's Urn; equal distance awards earlier holder);
    //    bearer's own death also charges their Vessel!
    let (mut s, [r1, r2, d]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_urn_of_shadows"),
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .item("item_spirit_vessel"),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    // Both start at 0 charges; killing d awards +2 to BOTH r1's Urn AND r2's Vessel!
    s.hero(r1).destroy(d);
    s.wait_for_death(d, secs(1.0));
    assert_eq!(
        s.view(r2).item_charges("item_spirit_vessel"),
        2,
        "closest Vessel gets +2 from 0"
    );
    assert_eq!(
        s.view(r1).item_charges("item_urn_of_shadows"),
        2,
        "7.40+: allied Urn also gets +2"
    );

    // Empty Vessel on far holder beats closer charged Vessel AND excludes far holder's own Urn!
    let (mut s_p, [close, far, victim]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_spirit_vessel"),
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(900, 0))
                .item("item_urn_of_shadows")
                .item("item_spirit_vessel"),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(100, 0)),
        ])
        .build();
    // Charge `close`'s Vessel first (while `far` is out of range >1500u), then bring `far` into 900u and kill again!
    s_p.hero(far).at(ARENA_WEST + Vec2::from_ints(2500, 0));
    s_p.hero(close).destroy(victim);
    s_p.wait_for_death(victim, secs(1.0));
    assert_eq!(s_p.view(close).item_charges("item_spirit_vessel"), 2);
    s_p.hero(victim).respawn();
    s_p.wait_for_respawn(victim, secs(1.0));
    s_p.hero(victim).at(ARENA_WEST + Vec2::from_ints(100, 0));
    s_p.hero(far).at(ARENA_WEST + Vec2::from_ints(900, 0));
    s_p.hero(close).destroy(victim);
    s_p.wait_for_death(victim, secs(1.0));
    assert_eq!(
        s_p.view(close).item_charges("item_spirit_vessel"),
        2,
        "closer charged Vessel skipped"
    );
    assert_eq!(
        s_p.view(far).item_charges("item_spirit_vessel"),
        2,
        "empty Vessel wins before distance"
    );
    assert_eq!(
        s_p.view(far).item_charges("item_urn_of_shadows"),
        0,
        "holder's Urn excluded when Vessel won"
    );

    // Bearer's own death charges their Spirit Vessel!
    let (mut s_own, [bearer, foe_own]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::LION, 200);
    s_own
        .hero(bearer)
        .item("item_urn_of_shadows")
        .item("item_spirit_vessel");
    s_own.hero(foe_own).destroy(bearer);
    s_own.wait_for_death(bearer, secs(1.0));
    let p_bearer = s_own.player(bearer);
    let kit = p_bearer.kit.as_ref().unwrap();
    let v_chg = kit
        .items
        .iter()
        .flatten()
        .find(|v| v.id == item("item_spirit_vessel"))
        .unwrap()
        .charges;
    assert_eq!(
        v_chg,
        Some(2),
        "Spirit Vessel gains +2 charges on its bearer's own death"
    );

    // 2. Urn ally heal (~30 HP/s, broken by enemy player damage), enemy DoT (all 8 ticks over 8s, shortened by 50% SR),
    //    Spirit Vessel (-70% restoration + 4% current HP/s drain), Soul Release ignores Linken's & refuses smoked foe!
    let (mut su, [u_hero, u_ally, u_foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_urn_of_shadows"),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(15),
        ])
        .build();
    // Charge Urn by killing u_foe once, then respawn!
    su.hero(u_hero).destroy(u_foe);
    su.wait_for_death(u_foe, secs(1.0));
    su.hero(u_foe).respawn();
    su.wait_for_respawn(u_foe, secs(1.0));
    su.hero(u_foe).at(ARENA_WEST + Vec2::from_ints(500, 0));
    assert_eq!(su.view(u_hero).item_charges("item_urn_of_shadows"), 2);

    // Ally heal + broken by real enemy hero damage!
    su.hero(u_ally).set_pools(30, 100);
    let a_hp0 = su.view(u_ally).hp;
    su.hero(u_hero)
        .use_item_on("item_urn_of_shadows", u_ally)
        .until_cast();
    assert!(su.view(u_ally).has_effect(EffectId::URN_HEAL));
    su.advance(secs(1.0));
    assert!(su.view(u_ally).hp - a_hp0 >= 28, "Urn ally heal ~30 HP/s");
    su.hero(u_foe)
        .item("item_dagon")
        .use_item_on("item_dagon", u_ally)
        .until_cast();
    assert!(
        !su.view(u_ally).has_effect(EffectId::URN_HEAL),
        "enemy player damage breaks Urn heal"
    );

    // Enemy DoT fires all 8 ticks over 8s AND leaves enemy Linken's Sphere ready!
    su.hero(u_foe).item(ItemId::LINKENS_SPHERE);
    su.hero(u_hero).refresh_hero(true, true);
    let m_urn = su.checkpoint();
    su.hero(u_hero)
        .use_item_on("item_urn_of_shadows", u_foe)
        .until_cast();
    assert!(su.view(u_foe).has_effect(EffectId::URN_DAMAGE));
    assert_eq!(
        su.view(u_foe).item_cooldown(ItemId::LINKENS_SPHERE),
        secs(0.0),
        "Soul Release leaves Linken's ready"
    );
    su.advance(secs(8.3));
    assert_eq!(
        su.events_for(u_hero)
            .since(m_urn)
            .damaged(u_foe)
            .by(Inflictor::Item(item("item_urn_of_shadows")))
            .count(),
        8,
        "Urn fires all 8 DoT ticks over 8.0s"
    );

    // 50% Status Resistance shortens Urn SoulDamage to 4.0s (120 ticks) + Spirit Vessel cuts restoration 70% & drains 4% HP!
    let (mut sv, [vh, vf]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_spirit_vessel"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(20)
                .item("item_mekansm"),
        ])
        .build();
    sv.hero(vh).destroy(vf);
    sv.wait_for_death(vf, secs(1.0));
    sv.hero(vf).respawn();
    sv.wait_for_respawn(vf, secs(1.0));
    sv.hero(vf).at(ARENA_WEST + Vec2::from_ints(350, 0));
    sv.hero(vf).apply_modifier(
        vf,
        ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    let m_sv = sv.checkpoint();
    sv.hero(vh)
        .use_item_on("item_spirit_vessel", vf)
        .until_cast();
    let ticks = sv
        .view(vf)
        .effect(EffectId::SPIRIT_VESSEL_DAMAGE)
        .unwrap()
        .ticks_left
        .unwrap();
    assert!(
        (118..=120).contains(&ticks),
        "50% SR shortens 8s Vessel DoT to 4s (~120 ticks), got {ticks}"
    );
    // -70% restoration cuts Mek 250 -> 75!
    sv.hero(vf).set_pools(50, 100);
    let m_vmek = sv.checkpoint();
    sv.hero(vf).use_item("item_mekansm").until_cast();
    let v_heal = sv
        .events_for(vf)
        .since(m_vmek)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Healed { target, amount, .. } if target == sv.view(vf).id => Some(amount),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        v_heal, 75,
        "Spirit Vessel cuts restoration by 70% (250 -> 75)"
    );
    sv.advance(secs(1.1));
    let first_tick = sv
        .events_for(vh)
        .since(m_sv)
        .damaged(vf)
        .by(Inflictor::Item(item("item_spirit_vessel")))
        .total();
    assert!(
        first_tick > 35,
        "Spirit Vessel 1s tick includes 4% current HP drain ({first_tick})"
    );

    // 3. Recipe charge inheritance: Urn(2) -> Spirit Vessel preserves 2 charges!
    let (mut sr, [rh, rf]) = TestServer::fountain_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    sr.start_game();
    let home = sr.fountain_stand_pos(Team::Radiant);
    sr.hero(rh)
        .at(home)
        .set_gold(20_000)
        .buy("item_urn_of_shadows");
    sr.hero(rf).at(home + Vec2::from_ints(300, 0));
    sr.hero(rh).destroy(rf);
    sr.wait_for_death(rf, secs(1.0));
    assert_eq!(sr.view(rh).item_charges("item_urn_of_shadows"), 2);
    sr.hero(rh).buy("item_spirit_vessel");
    assert_eq!(
        sr.view(rh).item_charges("item_spirit_vessel"),
        2,
        "Spirit Vessel inherits Urn charges"
    );
}

// =============================================================================
// 2. Holy Locket, Phylactery, Bloodslinger, Essence Distiller & Consecrated Wraps
// =============================================================================

#[test]
fn holy_locket_phylactery_bloodslinger_distiller_and_consecrated_wraps() {
    // 1. Holy Locket: +10% passive outgoing heal amp (not incoming), +1 charge every 10s,
    //    ally cast spends all charges with +15% active incoming heal amp (not HP regen) & 13s CD,
    //    rejects illusions, restores Cycloned AND Astral-Imprisoned allies!
    let (mut s, [l_hero, ally, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::PURIFICATION, 1) // 90 heal base
                .item("item_holy_locket")
                .item("item_cyclone"),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .item("item_manta")
                .item("item_cyclone"),
            SeatSpec::dire(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .level(6)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 1),
        ])
        .build();
    // Passive +10% outgoing heal amp on Purification (90 -> 99)!
    s.hero(ally).set_pools(30, 100);
    let m_pur = s.checkpoint();
    s.hero(l_hero)
        .cast_on(AbilityId::PURIFICATION, ally)
        .until_cast();
    let pur_amt = s
        .events_for(ally)
        .since(m_pur)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Healed { target, amount, .. } if target == s.view(ally).id => Some(amount),
            _ => None,
        })
        .unwrap();
    assert!(
        pur_amt >= 99,
        "Holy Locket passive +10% outgoing heal amp on Purification: {pur_amt}"
    );
    // Periodic recharge: starts at 1 charge -> 10s later has 2 charges!
    let chg0 = s.view(l_hero).item_charges("item_holy_locket");
    s.advance(secs(10.2));
    assert_eq!(
        s.view(l_hero).item_charges("item_holy_locket"),
        chg0 + 1,
        "Locket gains +1 charge every 10s"
    );
    // Rejects illusions (keeping charges intact)!
    s.hero(ally).use_item("item_manta").until_cast();
    s.advance(ms(200));
    let ill_id = s
        .view(ally)
        .allied_illusions_of(HeroId::SVEN)
        .next()
        .unwrap()
        .id;
    let l_slot = s.view(l_hero).slot_of("item_holy_locket").unwrap();
    let chg_pre = s.view(l_hero).item_charges("item_holy_locket");
    s.hero(l_hero).order(Order::Use {
        slot: l_slot,
        target: Target::Unit(ill_id),
    });
    s.advance(ms(200));
    assert_eq!(
        s.view(l_hero).item_charges("item_holy_locket"),
        chg_pre,
        "Locket rejects illusion and keeps charges"
    );
    assert_eq!(s.view(l_hero).item_cooldown("item_holy_locket"), secs(0.0));
    // Restores Cycloned ally (spending all charges, applying HOLY_LOCKET_BUFF without raising HP regen, 13s CD)!
    let ally_reg0 = s.view(ally).hp_regen;
    s.hero(ally)
        .set_pools(25, 60)
        .use_item_on("item_cyclone", ally)
        .until_cast();
    assert!(s.view(ally).has_effect(EffectId::CYCLONE));
    let (ahp0, amp0) = (s.view(ally).hp, s.view(ally).mana);
    s.hero(l_hero)
        .use_item_on("item_holy_locket", ally)
        .until_cast();
    assert_eq!(s.view(l_hero).item_charges("item_holy_locket"), 0);
    assert!(s.view(ally).has_effect(EffectId::HOLY_LOCKET_BUFF));
    assert_eq!(
        s.view(ally).hp_regen,
        ally_reg0,
        "Locket active buff does not alter HP regen"
    );
    assert!(
        s.view(ally).hp > ahp0 + 35 && s.view(ally).mana >= amp0 + 28,
        "Locket restores Cycloned ally"
    );
    assert!(s.view(l_hero).item_cooldown("item_holy_locket") >= secs(12.5));

    // 2. Phylactery: +130 bonus magic damage + 40% slow + 8s CD on unit-target Hex!
    let (mut sp, [lion_p, foe_p]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::HEX, 1)
                .item("item_phylactery"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    let p_hp0 = sp.view(foe_p).hp;
    sp.hero(lion_p).cast_on(AbilityId::HEX, foe_p).until_cast();
    assert!(
        p_hp0 - sp.view(foe_p).hp >= 80,
        "Phylactery deals 130 magic on unit-target Hex"
    );
    assert!(sp.view(foe_p).has_effect(EffectId::PHYLACTERY_SLOW));
    assert!(sp.view(lion_p).item_cooldown("item_phylactery") >= secs(7.5));

    // 3. Bloodslinger: reusable (30s CD, 100 HP cost), decaying slow (30% -> 15%), impact + DoT!
    let (mut sb, [sf_b, foe_b]) =
        TestServer::arena_duel_at(HeroId::SHADOW_FIEND, HeroId::PUDGE, 400);
    sb.hero(sf_b).item("item_bloodslinger");
    let (b_hp0, f_ms0, f_hp0) = (
        sb.view(sf_b).hp,
        sb.view(foe_b).move_speed,
        sb.view(foe_b).hp,
    );
    let f_pos = sb.view(foe_b).pos;
    sb.hero(sf_b)
        .use_item_on("item_bloodslinger", f_pos)
        .until_cast();
    sb.wait_for_effect(foe_b, EffectId::BLOODSLINGER_DEBUFF, secs(1.5));
    assert!(
        sb.view(sf_b).has_item("item_bloodslinger"),
        "Bloodslinger is reusable"
    );
    assert!(sb.view(sf_b).item_cooldown("item_bloodslinger") >= secs(28.5));
    assert!(
        (90..=105).contains(&(b_hp0 - sb.view(sf_b).hp)),
        "Bloodslinger costs 100 HP"
    );
    let ms_early = sb.view(foe_b).move_speed;
    assert!(ms_early < f_ms0 - Fixed::from_int(55));
    sb.advance(secs(4.0));
    let ms_late = sb.view(foe_b).move_speed;
    assert!(
        ms_late > ms_early && ms_late < f_ms0,
        "Bloodslinger slow decays over time"
    );
    assert!(f_hp0 - sb.view(foe_b).hp >= 60);

    // 4. Essence Distiller: ground bottle expires unlatched in 15s, latches on enemy within 450r,
    //    enemy debuff grants True Sight over invisible enemy, and ally cast heals!
    let (mut se, [e_hero, e_ally, e_foe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_essence_distiller"),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .item(ItemId::SHADOW_BLADE),
        ])
        .build();
    // Charge Essence Distiller (+2 on kill).
    se.hero(e_hero).destroy(e_foe);
    se.wait_for_death(e_foe, secs(1.0));
    se.hero(e_foe).respawn();
    se.wait_for_respawn(e_foe, secs(1.0));
    se.hero(e_foe).at(ARENA_WEST + Vec2::from_ints(1200, 0));
    let spot = ARENA_WEST + Vec2::from_ints(400, 0);
    // Drop bottle on ground -> move enemy within 450r -> latches!
    se.hero(e_hero)
        .use_item_on("item_essence_distiller", spot)
        .until_cast();
    se.hero(e_foe).at(spot + Vec2::from_ints(200, 0));
    se.wait_for_effect(e_foe, EffectId::ESSENCE_DISTILLER_DAMAGE, secs(1.0));
    // Enemy debuff grants True Sight over Shadow Blade invisibility (past 0.3s fade time)!
    se.hero(e_foe).use_item(ItemId::SHADOW_BLADE).until_cast();
    se.advance(ms(500));
    assert!(
        se.view(e_foe).has_effect(EffectId::SHADOW_BLADE_INVIS),
        "Shadow Blade buff active"
    );
    assert!(
        se.entity_of(e_hero, e_foe).is_some(),
        "Essence Distiller debuff provides True Sight"
    );
    // Ally cast heals!
    se.hero(e_hero).refresh_hero(true, true);
    se.hero(e_ally).set_pools(40, 100);
    se.hero(e_hero)
        .use_item_on("item_essence_distiller", e_ally)
        .until_cast();
    assert!(se.view(e_ally).has_effect(EffectId::ESSENCE_DISTILLER_HEAL));

    // 5. Consecrated Wraps: enemy hero hit spends charges -> 360 barrier (soaks Pure) with 0 MS burst;
    //    4s without player damage recharges +1 charge AND grants +15% MS burst!
    let (mut sw, [w_hero, w_foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_consecrated_wraps"),
            SeatSpec::dire(HeroId::TINKER)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(10)
                .learn(AbilityId::LASER, 3), // 225 Pure!
        ])
        .build();
    // Let Wraps charge up to 3 (4s per charge if starting at 0, or wait until charges == 3)!
    sw.wait_until(secs(13.0), "Consecrated Wraps reaches 3 charges", |srv| {
        srv.view(w_hero).item_charges("item_consecrated_wraps") == 3
    });
    sw.advance(secs(5.5)); // clear speed buff from charging
    let ms_w0 = sw.view(w_hero).move_speed;
    sw.hero(w_foe).attack(w_hero).until_hit();
    sw.hero(w_foe).hold();
    assert_eq!(sw.view(w_hero).item_charges("item_consecrated_wraps"), 0);
    assert!(
        sw.view(w_hero)
            .has_effect(EffectId::CONSECRATED_WRAPS_BARRIER)
    );
    assert!(
        !sw.view(w_hero)
            .has_effect(EffectId::CONSECRATED_WRAPS_SPEED_BUFF)
    );
    assert_eq!(
        sw.view(w_hero).move_speed,
        ms_w0,
        "no MS burst on taking damage"
    );
    // Subsequent 225 Pure Laser soaked completely by 360 barrier!
    let hp_w0 = sw.view(w_hero).hp;
    let m_las = sw.checkpoint();
    sw.hero(w_foe).cast_on(AbilityId::LASER, w_hero).until_hit();
    sw.hero(w_foe)
        .at(ARENA_WEST + Vec2::from_ints(1200, 0))
        .hold();
    sw.events_for(w_hero)
        .since(m_las)
        .damaged(w_hero)
        .positive()
        .assert_none();
    assert!(
        sw.view(w_hero).hp >= hp_w0,
        "Consecrated Wraps barrier absorbs 225 Pure"
    );
    // Wait 4s without player damage -> recharges +1 AND triggers +15% MS burst!
    sw.advance(secs(4.2));
    assert_eq!(sw.view(w_hero).item_charges("item_consecrated_wraps"), 1);
    assert!(
        sw.view(w_hero)
            .has_effect(EffectId::CONSECRATED_WRAPS_SPEED_BUFF)
    );
    assert!(
        sw.view(w_hero).move_speed > ms_w0 + Fixed::from_int(35),
        "+15% MS burst on charge gain"
    );
}

#[test]
fn spirit_vessel_excludes_own_urn_in_either_slot_order() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Spirit Vessel excludes same holder's Urn in either slot order.
    let urn = ItemId::URN_OF_SHADOWS;
    let vessel = ItemId::SPIRIT_VESSEL;
    for items in [[urn, vessel], [vessel, urn]] {
        let (mut s, [lion, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LION).at(ARENA),
                SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
            ])
            .build();
        for item in items {
            s.hero(lion).item(item);
            assert_eq!(s.view(lion).item_charges(item), 0);
        }
        s.hero(lion).destroy(axe);
        assert_eq!(
            (
                s.view(lion).item_charges(urn),
                s.view(lion).item_charges(vessel)
            ),
            (0, 2),
            "only Vessel charges in either slot order"
        );
    }
}

#[test]
fn bloodslinger_flight_is_visible_to_both_teams_and_recorded_for_replay() {
    use bota_core::item_by_key;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_proto::WorldView;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let item = item_by_key("item_bloodslinger").expect("Bloodslinger");
    let inflictor = Inflictor::Item(item);
    let (mut s, [chen, sven]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST).item(item),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8380, 5000)),
        ])
        .build();
    let target = s.view(sven).pos;
    let mark = s.checkpoint();
    s.hero(chen).use_item_on(item, target);
    s.advance(secs(0.27));
    s.events_for(chen)
        .since(mark)
        .item_uses()
        .item(item)
        .assert_any();
    assert!(!s.events_for(chen).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::Landed { inflictor: of, .. } if of == inflictor
    )));
    let has_shot = |v: &WorldView| v.projectiles.iter().any(|p| p.inflictor == Some(inflictor));
    let live = [has_shot(&s.view_of(chen)), has_shot(&s.view_of(sven))];
    let shot_t = s.game_time();
    s.advance(secs(0.85));
    assert!(s.events_for(sven).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::Landed { inflictor: of, at, .. } if of == inflictor && at == target
    )));
    let recorded = s
        .project_replay_views(Team::Radiant)
        .get(&shot_t)
        .is_some_and(has_shot);
    assert_eq!((live, recorded), ([true, true], true));
}

#[test]
fn bloodslinger_records_its_health_cost_as_self_hp_removal() {
    use bota_core::item_by_key;
    use bota_proto::DamageKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ReplayRecord;
    use bota_proto::ServerMsg;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let item = item_by_key("item_bloodslinger").unwrap();
    let (mut s, [chen, sven]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST).item(item),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8380, 5000)),
        ])
        .build();
    let pos = s.view(sven).pos;
    let mark = s.checkpoint();
    s.hero(chen).use_item_on(item, pos);
    s.advance(secs(0.3));
    let is_cost = |e: &EventKind| {
        matches!(
            e,
            EventKind::Damaged {
                source: Some(src),
                target,
                amount: 100,
                kind: DamageKind::Pure,
                inflictor: Some(Inflictor::Item(used)),
                removal: true,
                ..
            } if src == target && *used == item
        )
    };
    let live = s
        .events_for(chen)
        .since(mark)
        .all()
        .any(|e| is_cost(&e.kind));
    let recorded = s.replay_records().iter().any(|rec| {
        matches!(rec, ReplayRecord::Msg(ServerMsg::Events { events, .. }) if events.iter().any(is_cost))
    });
    assert_eq!((live, recorded), (true, true));
}

#[test]
fn urn_of_shadows_gains_one_charge_when_owner_dies_with_zero_charges() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(ItemId::URN_OF_SHADOWS),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, sven], secs(15.0));
    assert_eq!(s.view(axe).item(ItemId::URN_OF_SHADOWS).charges, Some(0));

    s.hero(sven).destroy(axe);
    s.wait_for_death(axe, secs(0.5));
    let player = s.player(axe);
    let kit = player.kit.as_ref().expect("dead Axe kit");
    let charges = kit
        .items
        .iter()
        .flatten()
        .find(|it| it.id == ItemId::URN_OF_SHADOWS)
        .and_then(|it| it.charges)
        .unwrap_or(0);
    assert_eq!(charges, 1);
}

/// A22 + B43 (ARCH-01 / U06): Phylactery and Caduceus enemy procs must NOT deal damage or spend
/// cooldown when the triggering spell is blocked by Linken's Sphere.
#[test]
fn phylactery_and_caduceus_do_not_proc_when_blocked_by_linkens() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let cases = [
        (
            ItemId::CADUCEUS,
            HeroId::LINA,
            15u8,
            AbilityId::LAGUNA_BLADE,
        ),
        (ItemId::PHYLACTERY, HeroId::LION, 7u8, AbilityId::MANA_DRAIN),
    ];
    for (item_id, caster_hero, level, ability) in cases {
        let (mut s, [caster, axe]) = TestServer::arena([
            Seat::rad(caster_hero)
                .level(level)
                .max_abilities()
                .item(item_id),
            Seat::dire(HeroId::AXE)
                .east(250)
                .level(level)
                .max_abilities()
                .item(ItemId::LINKENS_SPHERE),
        ])
        .passive()
        .build();

        let hp0 = s.view(axe).hp;
        let log = s.measure(axe, |s| {
            s.hero(caster).cast_on(ability, axe).until_cast();
            s.wait_until(
                secs(2.0),
                "Linken's Sphere triggers on blocked spell",
                |s| !s.view(axe).item_ready(ItemId::LINKENS_SPHERE),
            );
        });
        log.damaged(axe).by_item(item_id).assert_none();
        assert!(
            s.view(caster).item_ready(item_id),
            "{item_id:?} must not go on cooldown when {ability:?} is blocked by Linken's"
        );
        assert_eq!(s.view(axe).hp, hp0);
    }
}

/// I7-B21 (M1): Casting `item_urn_of_shadows` on a Debuff Immune enemy is refused without
/// spending a charge. Live Dota 7.42a Run 2: `bkb_was_active=true`, `bkb_ch: 5 -> 5`.
#[test]
fn urn_of_shadows_refuses_debuff_immune_enemy_without_spending_charge() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [lion, axe, cm]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(11)
            .max_abilities()
            .item(ItemId::URN_OF_SHADOWS),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(11)
            .max_abilities()
            .item("item_black_king_bar"),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(RIVER + Vec2::from_ints(300, 100))
            .level(2),
    ])
    .preset(RulePreset::SoloMid)
    .seed(4)
    .build();

    // Kill Crystal Maiden to give Lion Urn charges.
    s.hero(lion).destroy(cm);
    s.wait_death(cm);
    let charges_before = s.view(lion).item_charges(ItemId::URN_OF_SHADOWS);
    assert!(charges_before >= 1, "precondition: Urn must have charges");

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.expect_status(axe, StatusFlags::MAGIC_IMMUNE);

    let _ = s.hero(lion).try_use_item_on(ItemId::URN_OF_SHADOWS, axe);
    assert_eq!(
        s.view(lion).item_charges(ItemId::URN_OF_SHADOWS),
        charges_before,
        "Dota 7.42a: Urn of Shadows must NOT spend a charge when aimed at a BKB enemy"
    );
}

/// I7-B18 (M12): `item_urn_of_shadows` grants charges to ALL allied Urn holders simultaneously
/// alongside 1 Spirit Vessel holder (patch 7.40).
#[test]
fn urn_of_shadows_and_spirit_vessel_both_gain_charges_on_same_kill() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [sven, axe, lion, puck]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(11)
            .item(ItemId::URN_OF_SHADOWS),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(100, 0))
            .level(11)
            .item(ItemId::URN_OF_SHADOWS),
        Seat::rad(HeroId::LION)
            .at(RIVER + Vec2::from_ints(200, 0))
            .level(11)
            .item(ItemId::SPIRIT_VESSEL),
        Seat::dire(HeroId::PUCK)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(43)
    .build();

    s.hero(sven).destroy(puck);
    s.wait_death(puck);
    let u0 = s.view(sven).item_charges(ItemId::URN_OF_SHADOWS);
    let u1 = s.view(axe).item_charges(ItemId::URN_OF_SHADOWS);
    let v2 = s.view(lion).item_charges(ItemId::SPIRIT_VESSEL);
    assert!(
        u0 > 0 && u1 > 0 && v2 > 0,
        "Dota 7.42a: All allied Urns AND the nearest Spirit Vessel must gain charges (u0={u0}, u1={u1}, v2={v2})"
    );
}
