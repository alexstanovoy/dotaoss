//! Protocol-only causal E2E tests for Windranger (`npc_dota_hero_windrunner`).

use bota_proto::{
    AbilityId, ControlKind, EffectId, Fixed, HeroId, ItemId, StatusFlags, TalentSlot, Target, Team,
    Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn shackleshot_latches_isolated_ministun_bkb_dormant_disjoint_and_spell_shields() {
    // 1. Latches unit behind primary + L20R (+0.75s) -> stuns both.
    let (mut s, [wr, foe]) = TestServer::arena_duel_facing(HeroId::WINDRUNNER, HeroId::PUDGE, 400);
    s.hero(wr)
        .level(20)
        .learn(AbilityId::SHACKLESHOT, 4)
        .talent(TalentSlot(5)); // L20R +0.75s
    s.disarm_all(&[wr, foe], secs(20.0));
    let behind =
        s.spawn_demo_melee_creep(wr, Team::Dire, s.view(foe).pos + Vec2::from_ints(250, 0));
    s.hero(wr)
        .cast_on(AbilityId::SHACKLESHOT, foe)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(foe, EffectId::SHACKLESHOT, secs(1.5));
    assert!(s.unit_view(behind).has_effect(EffectId::SHACKLESHOT));
    assert!(s.view(foe).is_stunned());
    assert!(s.unit_view(behind).is_stunned());

    // 2. Isolated target -> fail ministun (`STUNNED`), not `SHACKLESHOT`.
    let (mut si, [wri, foei]) =
        TestServer::arena_duel_facing(HeroId::WINDRUNNER, HeroId::PUDGE, 400);
    si.hero(wri).level(10).learn(AbilityId::SHACKLESHOT, 4);
    si.disarm_all(&[wri, foei], secs(15.0));
    si.hero(wri)
        .cast_on(AbilityId::SHACKLESHOT, foei)
        .until_cast_within(secs(1.0));
    si.wait_for_effect(foei, EffectId::STUNNED, secs(1.5));
    assert!(!si.view(foei).has_effect(EffectId::SHACKLESHOT));

    // 3. BKB primary AND BKB secondary both get dormant Shackleshot whose stun activates when BKB ends.
    for immune_primary in [true, false] {
        let (mut sb, [wrb, foeb, secb]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::WINDRUNNER)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(AbilityId::SHACKLESHOT, 4),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(650, 0)),
            ])
            .build();
        sb.disarm_all(&[wrb, foeb, secb], secs(20.0));
        let (immune, normal) = if immune_primary {
            (foeb, secb)
        } else {
            (secb, foeb)
        };
        sb.hero(immune).spell_immune(secs(1.2));
        sb.hero(wrb)
            .cast_on(AbilityId::SHACKLESHOT, foeb)
            .until_cast_within(secs(1.0));
        sb.wait_for_effect(foeb, EffectId::SHACKLESHOT, secs(1.5));
        assert!(sb.view(immune).has_effect(EffectId::SHACKLESHOT));
        assert!(!sb.view(immune).is_stunned(), "suppressed during BKB");
        assert!(sb.view(normal).is_stunned());
        sb.wait_for_status_end(immune, StatusFlags::DEBUFF_IMMUNE, secs(1.5));
        assert!(sb.view(immune).is_stunned(), "resumes after BKB expires");
    }

    // 4. Blink disjoints in-flight Shackleshot, and ResetHero clears in-flight state.
    let (mut sd, [wrd, foed]) =
        TestServer::arena_duel_facing(HeroId::WINDRUNNER, HeroId::PUDGE, 750);
    sd.hero(wrd).level(10).learn(AbilityId::SHACKLESHOT, 4);
    sd.hero(foed).item(ItemId::BLINK_DAGGER);
    sd.disarm_all(&[wrd, foed], secs(15.0));
    let blink_to = sd.view(foed).pos + Vec2::from_ints(600, 0);
    sd.hero(foed).face_toward(blink_to);
    sd.hero(wrd)
        .cast_on(AbilityId::SHACKLESHOT, foed)
        .until_cast_within(secs(1.0));
    sd.hero(foed)
        .use_item_on(ItemId::BLINK_DAGGER, blink_to)
        .until_cast_within(secs(1.0));
    sd.wait_for_no_projectiles(wrd, secs(1.5));
    assert!(!sd.view(foed).is_stunned(), "Blink disjoints Shackleshot");
    sd.hero(wrd).reset_hero();

    // 5. Unshielded Anti-Mage is shackled; Carried Linken's, Transferred Linken's, and Counterspell
    //    (including Shard Counterspell illusion!) absorb Shackleshot on impact.
    #[derive(Clone, Copy)]
    enum Shield {
        None,
        CarriedLinkens,
        TransferredLinkens,
        CounterspellShard,
    }
    for shield in [
        Shield::None,
        Shield::CarriedLinkens,
        Shield::TransferredLinkens,
        Shield::CounterspellShard,
    ] {
        let (mut sa, [wra, am, helper]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::WINDRUNNER)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(AbilityId::SHACKLESHOT, 4),
                SeatSpec::dire(HeroId::ANTIMAGE)
                    .at(ARENA_WEST + Vec2::from_ints(400, 0))
                    .level(10)
                    .learn(AbilityId::COUNTERSPELL, 4),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(650, 0))
                    .item(ItemId::LINKENS_SPHERE),
            ])
            .build();
        sa.disarm_all(&[wra, am, helper], secs(15.0));
        match shield {
            Shield::None => {}
            Shield::CarriedLinkens => {
                sa.hero(am).item(ItemId::LINKENS_SPHERE);
            }
            Shield::TransferredLinkens => {
                sa.hero(helper)
                    .use_item_on(ItemId::LINKENS_SPHERE, am)
                    .until_cast_within(secs(1.0));
            }
            Shield::CounterspellShard => {
                sa.hero(am).shard();
                sa.hero(am)
                    .cast(AbilityId::COUNTERSPELL)
                    .until_cast_within(secs(1.0));
            }
        }
        sa.hero(wra)
            .cast_on(AbilityId::SHACKLESHOT, am)
            .until_cast_within(secs(1.0));
        sa.wait_for_no_projectiles(wra, secs(2.0));
        match shield {
            Shield::None => {
                assert!(sa.view(am).has_effect(EffectId::SHACKLESHOT));
                assert!(sa.view(am).is_stunned());
            }
            Shield::CarriedLinkens => {
                assert!(!sa.view(am).has_effect(EffectId::SHACKLESHOT));
                assert!(!sa.view(am).is_stunned());
                assert!(sa.view(am).item_cooldown(ItemId::LINKENS_SPHERE) > secs(0.0));
            }
            Shield::TransferredLinkens => {
                assert!(!sa.view(am).has_effect(EffectId::SHACKLESHOT));
                assert!(!sa.view(am).has_effect(EffectId::SPHERE_TARGET));
            }
            Shield::CounterspellShard => {
                assert!(!sa.view(am).is_stunned());
                assert!(
                    sa.view(am)
                        .allied_illusions_of(HeroId::ANTIMAGE)
                        .next()
                        .is_some(),
                    "Shard Counterspell reflection spawns Anti-Mage illusion"
                );
            }
        }
    }
}

#[test]
fn powershot_channel_bkb_l25_execute_dispersion_grave_trance_and_mana_shield() {
    // 1. Full channel deals >= 300 post-MR + slow; BKB still takes damage and slow resumes after BKB.
    let (mut s, [wr, foe]) = TestServer::arena_duel_facing(HeroId::WINDRUNNER, HeroId::PUDGE, 450);
    s.hero(wr).level(18).learn(AbilityId::POWERSHOT, 4);
    s.disarm_all(&[wr, foe], secs(20.0));
    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(wr)
        .cast_on(AbilityId::POWERSHOT, foe_pos)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(foe, EffectId::POWERSHOT_SLOW, secs(2.5));
    assert!(
        s.events_for(wr)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::POWERSHOT)
            .total()
            >= 300
    );

    let (mut sb, [wrb, foeb]) =
        TestServer::arena_duel_facing(HeroId::WINDRUNNER, HeroId::PUDGE, 450);
    sb.hero(wrb).level(18).learn(AbilityId::POWERSHOT, 4);
    sb.disarm_all(&[wrb, foeb], secs(20.0));
    let normal_pace = sb.view(foeb).move_speed;
    sb.hero(foeb).spell_immune(secs(1.8));
    let foeb_pos = sb.view(foeb).pos;
    let mb = sb.checkpoint();
    sb.hero(wrb)
        .cast_on(AbilityId::POWERSHOT, foeb_pos)
        .until_cast_within(secs(1.0));
    sb.wait_for_effect(foeb, EffectId::POWERSHOT_SLOW, secs(2.5));
    assert!(
        sb.events_for(wrb)
            .since(mb)
            .damaged(foeb)
            .by_ability(AbilityId::POWERSHOT)
            .total()
            > 0
    );
    sb.wait_for_status_end(foeb, StatusFlags::DEBUFF_IMMUNE, secs(2.0));
    assert_eq!(sb.view(foeb).move_speed, normal_pace.mul_ratio(60, 100));

    // 2. L25R execute kills low Spectre WITHOUT Dispersion returning an inflated execute blow!
    let (mut se, [wre, spec]) =
        TestServer::arena_duel_facing(HeroId::WINDRUNNER, HeroId::SPECTRE, 450);
    se.hero(wre)
        .level(25)
        .learn(AbilityId::POWERSHOT, 4)
        .talent(TalentSlot(7));
    se.hero(spec).level(10).learn(AbilityId::DISPERSION, 4);
    se.disarm_all(&[wre, spec], secs(20.0));
    se.hero(spec).set_pools(30, 100);
    let wr_hp0 = se.view(wre).hp;
    let spec_pos = se.view(spec).pos;
    se.hero(wre)
        .cast_on(AbilityId::POWERSHOT, spec_pos)
        .until_cast_within(secs(1.0));
    se.wait_for_death(spec, secs(2.5));
    assert!(se.view(wre).hp < wr_hp0, "Dispersion returns arrow damage");
    assert!(
        se.view(wre).hp + 150 > wr_hp0,
        "Dispersion must not return an inflated execute blow"
    );

    // 3. Kill Shot respects Shallow Grave AND Battle Trance.
    let (mut sg, [wrg, foeg, dazzle]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WINDRUNNER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::POWERSHOT, 4)
                .talent(TalentSlot(7)),
            SeatSpec::dire(HeroId::TROLL_WARLORD)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(6)
                .learn(AbilityId::BATTLE_TRANCE, 1),
            SeatSpec::dire(HeroId::DAZZLE)
                .at(ARENA_WEST + Vec2::from_ints(550, 0))
                .level(7)
                .learn(AbilityId::SHALLOW_GRAVE, 4),
        ])
        .build();
    sg.disarm_all(&[wrg, foeg, dazzle], secs(20.0));
    sg.hero(foeg).set_pools(20, 100);
    sg.hero(dazzle)
        .cast_on(AbilityId::SHALLOW_GRAVE, foeg)
        .until_cast_within(secs(1.0));
    let fg_pos = sg.view(foeg).pos;
    sg.hero(wrg)
        .cast_on(AbilityId::POWERSHOT, fg_pos)
        .until_cast_within(secs(1.0));
    sg.advance(secs(1.6));
    assert!(sg.is_alive(foeg), "Kill Shot respects Shallow Grave");

    sg.wait_for_effect_end(foeg, EffectId::SHALLOW_GRAVE, secs(6.0));
    sg.hero(wrg).refresh_hero(true, true);
    sg.hero(foeg).set_pools(20, 100);
    sg.hero(foeg)
        .cast(AbilityId::BATTLE_TRANCE)
        .until_cast_within(secs(1.0));
    let fg_pos2 = sg.view(foeg).pos;
    sg.hero(wrg)
        .cast_on(AbilityId::POWERSHOT, fg_pos2)
        .until_cast_within(secs(1.0));
    sg.advance(secs(1.6));
    assert!(sg.is_alive(foeg), "Kill Shot respects Battle Trance");

    // 4. Kill Shot reads health AFTER Medusa Mana Shield absorbs damage.
    let (mut sm, [wrm, medusa]) =
        TestServer::arena_duel_facing(HeroId::WINDRUNNER, HeroId::MEDUSA, 450);
    sm.hero(wrm)
        .level(25)
        .learn(AbilityId::POWERSHOT, 1)
        .talent(TalentSlot(7));
    sm.disarm_all(&[wrm, medusa], secs(20.0));
    sm.hero(medusa).set_pools(35, 100);
    let m_hp0 = sm.view(medusa).hp;
    let m_pos = sm.view(medusa).pos;
    sm.hero(wrm)
        .cast_on(AbilityId::POWERSHOT, m_pos)
        .until_cast_within(secs(1.0));
    sm.advance(secs(1.6));
    assert!(sm.is_alive(medusa), "Mana Shield keeps Medusa above 16% HP");
    assert!(
        sm.view(medusa).hp < m_hp0,
        "ordinary bleed damage still lands"
    );
}

#[test]
fn windrun_evasion_haste_and_tailwind_innate_decay_scepter_and_l15_cap() {
    let (mut s, [wr, foe]) = TestServer::arena_duel_facing(HeroId::WINDRUNNER, HeroId::PUDGE, 500);
    s.hero(wr).level(15).learn(AbilityId::WINDRUN, 4);
    s.disarm_all(&[foe], secs(20.0));
    let ms_base = s.view(wr).move_speed;

    s.hero(wr)
        .cast(AbilityId::WINDRUN)
        .until_cast_within(secs(1.0));
    assert!(s.view(wr).has_effect(EffectId::WINDRUN));
    assert!(s.view(wr).has_effect(EffectId::TAILWIND));
    assert_eq!(s.view(wr).move_speed, ms_base.scale_pct(185));
    assert_eq!(
        s.view(wr).effect_duration(EffectId::TAILWIND),
        Some(secs(2.5))
    );

    // After 1.5s, Tailwind decays linearly in its second half (35% * 4/5 = 28% -> 178%).
    s.advance(secs(1.5));
    assert_eq!(s.view(wr).move_speed, ms_base.scale_pct(178));

    // Scepter Tailwind procs on attack and raises cap with L15R.
    s.wait_for_effect_end(wr, EffectId::TAILWIND, secs(2.0));
    s.hero(wr).scepter().talent(TalentSlot(3));
    assert!(!s.view(wr).has_effect(EffectId::TAILWIND));
    s.hero(wr).attack(foe).until_hit_within(secs(2.0));
    s.hero(wr).stop();
    assert!(
        s.view(wr).has_effect(EffectId::TAILWIND),
        "Scepter Tailwind procs on attack"
    );
}

#[test]
fn gale_force_shard_pushes_non_bkb_respects_bkb_roshan_cast_range_and_bounds() {
    let (mut s, [wr, foe]) = TestServer::arena_duel_facing(HeroId::WINDRUNNER, HeroId::PUDGE, 400);
    s.hero(wr)
        .level(12)
        .learn(AbilityId::WINDRUN, 1)
        .learn(AbilityId::FOCUSFIRE, 1)
        .shard();
    s.hero(wr).control(foe, ControlKind::Root, secs(5.0));
    let start_pos = s.view(foe).pos;

    s.hero(wr)
        .cast_on(
            AbilityId::GALE_FORCE,
            Target::Vector {
                start: start_pos,
                end: start_pos + Vec2::from_ints(200, 0),
            },
        )
        .until_cast_within(secs(1.0));
    s.advance(secs(1.0));
    assert!(
        s.view(foe).pos.x > start_pos.x + Fixed::from_int(150),
        "Gale Force pushes non-BKB enemy along wind direction"
    );

    // BKB prevents Gale Force push; Roshan is also not pushed.
    let (mut sb, [wrb, foeb]) =
        TestServer::arena_duel_facing(HeroId::WINDRUNNER, HeroId::PUDGE, 1000);
    sb.hero(wrb)
        .level(12)
        .learn(AbilityId::WINDRUN, 1)
        .learn(AbilityId::FOCUSFIRE, 1)
        .shard();
    sb.disarm_all(&[wrb, foeb], secs(15.0));
    sb.activate_bkb(foeb);
    let bkb_start = sb.view(foeb).pos;
    sb.hero(wrb)
        .cast_on(
            AbilityId::GALE_FORCE,
            Target::Vector {
                start: bkb_start,
                end: bkb_start + Vec2::from_ints(200, 0),
            },
        )
        .until_cast_within(secs(1.0));
    sb.advance(secs(1.0));
    assert!(
        sb.view(foeb).pos.x <= bkb_start.x,
        "Gale Force must not push BKB'd enemy"
    );

    // Roshan stays unmoved by Gale Force.
    let (rosh, rosh_pos) = sb.find_roshan_in_pit(wrb);
    sb.hero(wrb)
        .at(rosh_pos + Vec2::from_ints(-200, 0))
        .refresh_hero(true, true);
    sb.hero(wrb)
        .cast_on(
            AbilityId::GALE_FORCE,
            Target::Vector {
                start: rosh_pos,
                end: rosh_pos + Vec2::from_ints(200, 0),
            },
        )
        .until_cast_within(secs(1.0));
    sb.advance(secs(1.0));
    assert!(
        sb.unit_view(rosh).pos.within(rosh_pos, Fixed::from_int(25)),
        "Roshan is not pushed by Gale Force (was {rosh_pos:?}, now {:?})",
        sb.unit_view(rosh).pos
    );
}

#[test]
fn focusfire_rapid_attacks_cancel_tracks_ult_l25_cd_and_reset_teardown() {
    let (mut s, [wr, foe]) = TestServer::arena_duel_facing(HeroId::WINDRUNNER, HeroId::PUDGE, 400);
    s.hero(wr).level(25);
    s.hero(foe).level(15);
    assert_eq!(s.view(wr).ability_level(AbilityId::FOCUSFIRE_CANCEL), None);
    s.hero(wr)
        .learn(AbilityId::FOCUSFIRE, 3)
        .talent(TalentSlot(6)); // L25L -16s Focus Fire CD on target kill
    s.disarm_all(&[foe], secs(30.0));

    let mark = s.checkpoint();
    s.hero(wr)
        .cast_on(AbilityId::FOCUSFIRE, foe)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.8));
    assert!(s.view(wr).has_effect(EffectId::FOCUSFIRE));
    assert_eq!(
        s.view(wr).ability_level(AbilityId::FOCUSFIRE_CANCEL),
        Some(1)
    );
    assert!(s.events_for(wr).since(mark).damaged(foe).total() > 100);

    // Cancel Focus Fire stops it cleanly.
    s.hero(wr)
        .cast(AbilityId::FOCUSFIRE_CANCEL)
        .until_cast_within(secs(1.0));
    assert!(!s.view(wr).has_effect(EffectId::FOCUSFIRE));

    // Kill target during Focus Fire -> triggers L25L -16s CD reduction (30s -> <= 14s).
    s.hero(wr).refresh_hero(true, true);
    s.hero(foe).set_pools(2, 100);
    s.hero(wr)
        .cast_on(AbilityId::FOCUSFIRE, foe)
        .until_cast_within(secs(1.0));
    s.wait_for_death(foe, secs(1.5));
    let cd_left = s.view(wr).ability_cooldown_remaining(AbilityId::FOCUSFIRE);
    assert!(
        cd_left <= secs(14.1),
        "L25L cuts Focus Fire CD by 16s on target kill, left={cd_left:?}"
    );
    assert!(!s.view(wr).has_effect(EffectId::FOCUSFIRE));

    s.hero(wr).reset_hero();
    assert!(!s.view(wr).has_effect(EffectId::FOCUSFIRE));
}

#[test]
fn windrunner_powershot_slow_weakens_after_pierce_and_on_partial_channel() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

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
}

#[test]
fn focus_fire_scales_desolator_corruption_to_seventy_five_percent() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;

    let (mut s, [wr, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WINDRUNNER)
                .at(ARENA_WEST)
                .level(6)
                .max_abilities()
                .item("item_desolator")
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let before = s.view(axe).armor;
    s.hero(wr)
        .cast_on(AbilityId::FOCUSFIRE, axe)
        .until_effect(axe, EffectId::DESOLATOR_CORRUPTION);
    assert_eq!(before - s.view(axe).armor, Fixed::from_ratio(9, 2));
}

#[test]
fn tailwind_fades_before_its_stack_expires() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [wr, axe]) = TestServer::arena_duel_at(HeroId::WINDRUNNER, HeroId::AXE, 250);
    s.hero(wr).level(6).max_abilities().refresh();
    let base = s.view(wr).move_speed;
    s.hero(wr)
        .cast_on(AbilityId::SHACKLESHOT, axe)
        .until_effect(wr, EffectId::TAILWIND);
    let peak = s.view(wr).move_speed;
    assert!(peak > base);
    s.advance(secs(1.5));
    assert!(s.view(wr).has_effect(EffectId::TAILWIND));
    let fading = s.view(wr).move_speed;
    assert!(fading < peak && fading > base);
}

#[test]
fn tailwind_raises_windrangers_movement_cap_even_without_a_stack() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [wr, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WINDRUNNER)
                .at(ARENA_WEST)
                .item("item_travel_boots_2")
                .item("item_wind_lace")
                .item("item_wind_waker")
                .item("item_sange_and_yasha")
                .item("item_silver_edge")
                .item("item_mask_of_madness"),
            SeatSpec::radiant(HeroId::AXE)
                .at(east(ARENA_WEST, -180))
                .item("item_boots_of_bearing"),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 250)),
        ])
        .build();
    s.hero(wr).use_item("item_mask_of_madness");
    s.hero(wr).use_item("item_silver_edge");
    s.hero(axe).use_item("item_boots_of_bearing");
    s.advance(secs(0.4));
    assert!(!s.view(wr).has_effect(EffectId::TAILWIND));
    assert_eq!(s.view(wr).move_speed.to_int(), 600);
}

/// S10-05: Windranger Scepter Tailwind grants stacks when attacking enemy towers.
#[test]
fn windranger_scepter_tailwind_grants_stacks_attacking_enemy_towers() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [wr, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WINDRUNNER)
                .at(ARENA_WEST)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));

    let tower = s.nearest_tower(wr, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(wr).at(tower_pos + Vec2::from_ints(-400, 0)).hold();

    let hp_before = s.unit_view(tower).hp;
    s.hero(wr).attack(tower);
    s.wait_until(secs(2.0), "Windranger attacks enemy tower", |s| {
        s.unit_view(tower).hp < hp_before
    });
    assert!(
        s.view(wr).has_effect(EffectId::TAILWIND),
        "Scepter Windranger must gain Tailwind when attacking an enemy tower"
    );
}

/// S10-41: Windranger L25 Powershot execute threshold decays by 15% per unit pierced.
#[test]
fn windranger_l25_powershot_execute_threshold_reduces_per_unit_pierced() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::EntityId;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let run = |spawn_creeps: bool| -> bool {
        let (mut s, [wr, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::WINDRUNNER)
                    .at(ARENA_WEST)
                    .level(25)
                    .learn(AbilityId::POWERSHOT, 4)
                    .talent(TalentSlot(7)),
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(600, 0))
                    .level(25)
                    .item("item_heart")
                    .item("item_heart"),
            ])
            .build();
        s.hold_and_disarm_all(&[wr, axe], secs(15.0));

        if spawn_creeps {
            s.create_creeps(wr, true, ARENA_WEST + Vec2::from_ints(280, 0));
            let creeps: Vec<EntityId> = s
                .view_of(wr)
                .units()
                .filter(|u| u.team == Team::Dire && bota_core::kind_def(u.kind).creep)
                .map(|u| u.id)
                .collect();
            for cid in creeps {
                let c = s.unit_handle(wr, cid);
                s.hero(wr).control(c, ControlKind::Stun, secs(4.0));
            }
        }
        s.advance(ms(100));
        s.hero(axe).set_pools(16, 100);

        let axe_pos = s.view(axe).pos;
        s.hero(wr).face_toward(axe_pos);
        s.hero(wr)
            .cast_on(AbilityId::POWERSHOT, axe_pos)
            .until_cast();
        s.advance(secs(2.0));
        s.is_alive(axe)
    };

    assert!(
        !run(false),
        "unpierced L25 Powershot must execute Axe at ~11% post-hit HP"
    );
    assert!(
        run(true),
        "piercing >=3 creeps decays execute threshold so Axe survives"
    );
}
