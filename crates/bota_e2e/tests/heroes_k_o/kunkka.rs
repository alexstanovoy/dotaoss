//! Kunkka (`npc_dota_hero_kunkka`, Dota 7.42a) black-box causal E2E tests.

use bota_proto::{
    AbilityId, ControlKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, TalentSlot,
    Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn kunkka_l1_stats_and_innate_match_742_vpk_and_replay() {
    let (s, [kunkka, _]) =
        TestServer::arena_duel_held(HeroId::KUNKKA, bota_proto::HeroId::PUDGE, 600);
    let v = s.view(kunkka);
    assert_eq!(v.attributes.strength, Fixed::from_int(24));
    assert_eq!(v.attributes.agility, Fixed::from_int(14));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(18));
    assert_eq!(v.max_hp, 680);
    assert_eq!(v.max_mana, 291);
    assert_eq!(v.attack_damage_min, 54);
    assert_eq!(v.attack_damage_max, 60);
    assert_eq!(v.move_speed, Fixed::from_int(315));
    assert_eq!(v.attack_range, Fixed::from_int(150));
    assert_eq!(
        v.attack_time, 1491,
        "effective attack time: 1.7s BAT / 1.14 AGI AS"
    );
    assert_eq!(v.ability_level(AbilityId::ADMIRALS_RUM), Some(1));
}

#[test]
fn torrent_delays_erupts_for_magical_damage_stun_slow_and_respects_742_bkb() {
    let (mut s, [kunkka, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::TORRENT, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(15)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[kunkka, foe], secs(30.0));

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(kunkka)
        .cast_on(AbilityId::TORRENT, foe_pos)
        .until_cast();
    // 1.6s eruption delay: still not erupted after 0.9s.
    s.advance(secs(0.9));
    assert!(!s.view(foe).has_effect(EffectId::TORRENT_STUN));

    let hp_before = s.view(foe).hp;
    s.wait_for_effect(foe, EffectId::TORRENT_STUN, secs(1.5));
    assert!(s.view(foe).has_effect(EffectId::TORRENT_SLOW));
    s.wait_for_effect_end(foe, EffectId::TORRENT_STUN, secs(3.0));

    let log = s.events_for(kunkka).since(mark);
    log.assert_happens_before(
        "torrent cast",
        |ev| {
            matches!(
                ev,
                EventKind::AbilityCast {
                    ability: AbilityId::TORRENT,
                    ..
                }
            )
        },
        "torrent damage",
        |ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::TORRENT)),
                    ..
                }
            )
        },
    );
    let beats = log
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::TORRENT))
        .amounts();
    assert_eq!(beats, [32; 7]);
    assert!(s.view(foe).hp < hp_before - 200);

    // 7.42 BKB: magical damage still hits (mitigated by 60% Avatar MR), stun & slow do NOT apply.
    s.hero(kunkka).refresh();
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let bkb_hp_before = s.view(foe).hp;
    let bkb_mark = s.checkpoint();
    s.hero(kunkka)
        .cast_on(AbilityId::TORRENT, foe_pos)
        .until_cast();
    s.wait_until(secs(4.5), "7 BKB torrent ticks", |s| {
        s.events_for(kunkka)
            .since(bkb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::TORRENT))
            .count()
            == 7
    });
    assert!(!s.view(foe).has_effect(EffectId::TORRENT_STUN));
    assert!(!s.view(foe).has_effect(EffectId::TORRENT_SLOW));
    assert_eq!(
        s.events_for(kunkka)
            .since(bkb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::TORRENT))
            .amounts(),
        [13; 7]
    );
    assert!(s.view(foe).hp < bkb_hp_before);
}

#[test]
fn tidebringer_cleaves_adds_bonus_damage_l10_slow_and_respects_break() {
    let (mut s, [kunkka, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::TIDEBRINGER, 4)
                .talent(TalentSlot(0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(kunkka).toggle_auto(AbilityId::TIDEBRINGER);
    let behind = s.spawn_demo_melee_creep(kunkka, Team::Dire, ARENA_WEST + Vec2::from_ints(350, 0));

    let mark = s.checkpoint();
    s.hero(kunkka).attack(foe).until_hit();
    s.hero(kunkka).stop();

    let log = s.events_for(kunkka).since(mark);
    let primary = log.damaged(foe).by_attack().amounts();
    assert_eq!(primary.len(), 1);
    assert!(
        primary[0] >= 180,
        "Tidebringer bonus hit too small: {primary:?}"
    );
    let cleave = log
        .damaged_unit(behind.id())
        .by(Inflictor::Ability(AbilityId::TIDEBRINGER))
        .amounts();
    assert_eq!(cleave.len(), 1, "Tidebringer must cleave creep behind foe");
    assert!(
        (320..=345).contains(&cleave[0]),
        "expected ~327-335 cleave damage, got {cleave:?}"
    );
    assert!(s.view(foe).has_effect(EffectId::TIDEBRINGER_SLOW));
    assert!(!s.view(kunkka).ability_ready(AbilityId::TIDEBRINGER));

    // Break disables Tidebringer even when off cooldown.
    s.hero(kunkka).refresh();
    let behind2 =
        s.spawn_demo_melee_creep(kunkka, Team::Dire, ARENA_WEST + Vec2::from_ints(350, 0));
    s.apply_silver_edge_break(kunkka);
    let break_mark = s.checkpoint();
    s.hero(kunkka).attack(foe).until_hit();
    s.hero(kunkka).stop();
    let break_log = s.events_for(kunkka).since(break_mark);
    assert_eq!(
        break_log
            .damaged_unit(behind2.id())
            .by(Inflictor::Ability(AbilityId::TIDEBRINGER))
            .count(),
        0,
        "Break must suppress Tidebringer cleave"
    );
    assert!(
        s.view(kunkka).ability_ready(AbilityId::TIDEBRINGER),
        "Break must not consume Tidebringer cooldown"
    );
}

#[test]
fn manual_tidebringer_with_autocast_off_hits_after_its_attack_windup() {
    let (mut s, [kunkka, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::TIDEBRINGER, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    assert!(!s.view(kunkka).ability(AbilityId::TIDEBRINGER).on);

    let hp_before = s.view(foe).hp;
    let mark = s.checkpoint();
    s.hero(kunkka).cast_on(AbilityId::TIDEBRINGER, foe);
    // Mid-windup (~100ms): attack has not landed yet and Tidebringer is still ready.
    s.advance(ms(100));
    assert_eq!(s.view(foe).hp, hp_before);
    assert!(s.view(kunkka).ability_ready(AbilityId::TIDEBRINGER));

    s.wait_for_damage_on(kunkka, foe, secs(1.5));
    let dealt = s
        .events_for(kunkka)
        .since(mark)
        .damaged(foe)
        .by_attack()
        .amounts();
    assert_eq!(dealt.len(), 1);
    // L7 Kunkka: 30-36 weapon + 45 STR + 140 bonus = 215..221, minus optional 16 innate block,
    // through Pudge's 13/6 armor (~176..196).
    assert!(
        (175..=197).contains(&dealt[0]),
        "manual Tidebringer hit out of expected range: {dealt:?}"
    );
    assert!(!s.view(kunkka).ability_ready(AbilityId::TIDEBRINGER));
}

#[test]
fn manual_tidebringer_waits_for_the_existing_attack_cooldown() {
    let (mut s, [kunkka, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::TIDEBRINGER, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hold_all(&[kunkka, foe]);
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    // Spend Kunkka's attack cooldown with one plain swing (autocast is OFF).
    s.hero(kunkka).attack(foe).until_hit();
    s.hero(kunkka).stop();
    assert!(s.view(kunkka).ability_ready(AbilityId::TIDEBRINGER));

    // Issue manual Tidebringer immediately: it must wait out the remaining attack cooldown.
    let wait_mark = s.checkpoint();
    let cast_time = s.game_time();
    s.hero(kunkka).cast_on(AbilityId::TIDEBRINGER, foe);
    s.advance(ms(500));
    s.events_for(kunkka)
        .since(wait_mark)
        .damaged(foe)
        .assert_none();
    assert!(s.view(kunkka).ability_ready(AbilityId::TIDEBRINGER));

    s.wait_until(
        secs(3.0),
        "manual Tidebringer fires after attack cooldown",
        |s| !s.view(kunkka).ability_ready(AbilityId::TIDEBRINGER),
    );
    assert!(
        s.game_time() - cast_time >= ms(900),
        "manual Tidebringer fired too early: {:?}",
        s.game_time() - cast_time
    );
}

#[test]
fn evading_manual_tidebringer_does_not_spend_its_cooldown_or_cleave() {
    let (mut s, [kunkka, wr]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::TIDEBRINGER, 4),
            SeatSpec::dire(HeroId::WINDRUNNER)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(7)
                .learn(AbilityId::WINDRUN, 4),
        ])
        .build();
    s.hero(wr).control(wr, ControlKind::Disarm, secs(10.0));
    s.hero(wr).cast(AbilityId::WINDRUN).until_completed();
    let behind = s.spawn_demo_melee_creep(kunkka, Team::Dire, ARENA_WEST + Vec2::from_ints(350, 0));

    let wr_hp = s.view(wr).hp;
    let creep_hp = s.unit_view(behind).hp;
    let mark = s.checkpoint();
    s.hero(kunkka).cast_on(AbilityId::TIDEBRINGER, wr);
    s.wait_until(secs(2.0), "evaded Tidebringer miss event", |s| {
        s.events_for(kunkka)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::Missed { .. }))
            .is_some()
    });
    assert_eq!(s.view(wr).hp, wr_hp);
    assert_eq!(s.unit_view(behind).hp, creep_hp);
    assert!(s.view(kunkka).ability_ready(AbilityId::TIDEBRINGER));
}

#[test]
fn tidebringer_bonus_crits_and_the_primary_attack_pierces_armor_with_l25_left() {
    let measure_crit = |with_talent: bool| -> i32 {
        let mut spec = SeatSpec::radiant(HeroId::KUNKKA)
            .at(ARENA_WEST)
            .level(25)
            .learn(AbilityId::TIDEBRINGER, 4)
            .item(ItemId::DAEDALUS);
        if with_talent {
            spec = spec.talent(TalentSlot(6));
        }
        let (mut s, [kunkka, foe]) = TestServer::builder()
            .arena_defaults()
            .seed(42)
            .facing_each_other()
            .seats([
                spec,
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(120, 0))
                    .level(20)
                    .item("item_assault"),
            ])
            .build();
        s.hold_all(&[kunkka, foe]);
        s.hero(foe).control(foe, ControlKind::Disarm, secs(60.0));
        s.hero(kunkka).toggle_auto(AbilityId::TIDEBRINGER);
        let mut best_crit = 0;
        for _ in 0..12 {
            s.hero(kunkka).refresh();
            s.hero(foe).set_pools(100, 100);
            let mark = s.checkpoint();
            s.hero(kunkka).attack(foe).until_hit();
            s.hero(kunkka).stop();
            for ev in s.events_for(kunkka).since(mark).raw() {
                if let EventKind::Damaged {
                    amount,
                    critical: true,
                    inflictor: None,
                    ..
                } = ev.kind
                {
                    best_crit = best_crit.max(amount);
                }
            }
        }
        best_crit
    };

    let crit_plain = measure_crit(false);
    let crit_pierced = measure_crit(true);
    // Daedalus 225% crit multiplies Kunkka's base + Daedalus + 140 Tidebringer bonus.
    assert!(
        crit_plain > 300,
        "Tidebringer must crit with Daedalus: {crit_plain}"
    );
    assert!(
        crit_pierced > crit_plain + 30,
        "L25L 25% armor pierce must significantly increase primary Tidebringer crit ({crit_plain} vs {crit_pierced})"
    );
}

#[test]
fn x_marks_the_spot_returns_enemy_on_return_cast_and_respects_bkb_and_linkens() {
    let (mut s, [kunkka, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(15),
        ])
        .build();
    s.hold_and_disarm_all(&[kunkka, foe], secs(30.0));

    // Return is hidden until X Marks is active and levels alongside X Marks without spending an extra point.
    assert_eq!(s.view(kunkka).ability_level(AbilityId::KUNKKA_RETURN), None);
    s.hero(kunkka)
        .learn_ability_order(AbilityId::X_MARKS_THE_SPOT);
    assert_eq!(
        s.view(kunkka).ability(AbilityId::TORRENT).learnable,
        Some(false)
    );

    let mark_pos = s.view(foe).pos;
    s.hero(kunkka)
        .cast_on(AbilityId::X_MARKS_THE_SPOT, foe)
        .until_effect(foe, EffectId::X_MARKS_THE_SPOT);
    assert_eq!(
        s.view(kunkka).ability_level(AbilityId::KUNKKA_RETURN),
        Some(1)
    );
    assert_eq!(
        s.view(kunkka).ability(AbilityId::KUNKKA_RETURN).learnable,
        Some(false)
    );

    // Move foe 400u away, then cast Return -> foe snaps back to mark_pos.
    s.hero(foe).at(mark_pos + Vec2::from_ints(400, 0));
    s.hero(kunkka).cast(AbilityId::KUNKKA_RETURN).until_cast();
    s.wait_for_effect_end(foe, EffectId::X_MARKS_THE_SPOT, secs(1.0));
    assert_eq!(s.view(foe).pos, mark_pos);

    // Debuff immunity (BKB) prevents Return from pulling foe back to the mark.
    s.hero(kunkka).refresh();
    s.hero(foe).item("item_black_king_bar");
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let bkb_mark_pos = s.view(foe).pos;
    s.hero(kunkka)
        .cast_on(AbilityId::X_MARKS_THE_SPOT, foe)
        .until_cast();
    let bkb_moved = bkb_mark_pos + Vec2::from_ints(400, 0);
    s.hero(foe).at(bkb_moved).hold();
    if s.view(kunkka)
        .ability_level(AbilityId::KUNKKA_RETURN)
        .is_some()
    {
        s.hero(kunkka).cast(AbilityId::KUNKKA_RETURN).until_cast();
        s.advance(ms(200));
    }
    assert_eq!(
        s.view(foe).pos,
        bkb_moved,
        "BKB must prevent X Marks Return from snapping foe back"
    );

    // Linken's Sphere blocks X Marks the Spot.
    s.wait_for_status_end(foe, bota_proto::StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.hero(foe).at(bkb_mark_pos).hold();
    s.hero(kunkka).refresh();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(kunkka)
        .cast_on(AbilityId::X_MARKS_THE_SPOT, foe)
        .until_cast();
    s.advance(ms(200));
    assert!(!s.view(foe).has_effect(EffectId::X_MARKS_THE_SPOT));
    assert!(!s.view(foe).item_ready(ItemId::LINKENS_SPHERE));
}

#[test]
fn tidal_wave_shard_pushes_and_damages_and_hits_bkb_for_magical_damage() {
    let (mut s, [kunkka, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .level(7)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item("item_black_king_bar"),
        ])
        .build();
    let origin = ARENA_WEST - Vec2::from_ints(400, 0);
    s.hold_and_disarm_all(&[kunkka, foe], secs(20.0));
    s.hero(kunkka).hold().at(origin);
    s.hero(foe).hold().at(origin + Vec2::from_ints(400, 0));

    let foe_start = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(kunkka)
        .cast_on(AbilityId::TIDAL_WAVE, foe_start)
        .until_cast();
    s.hero(kunkka).hold();
    s.wait_for_damage_on(kunkka, foe, secs(3.0));
    s.wait_until(secs(3.0), "Tidal Wave push settles at +600u", |s| {
        s.view(foe).pos.x >= foe_start.x + Fixed::from_int(590)
    });
    assert!(
        s.view(foe)
            .pos
            .within(foe_start + Vec2::from_ints(600, 0), Fixed::from_int(12)),
        "Tidal Wave must knock back ~600u: got {:?} from {:?}",
        s.view(foe).pos,
        foe_start
    );
    assert_eq!(
        s.events_for(kunkka)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::TIDAL_WAVE))
            .amounts(),
        [132]
    );

    // 7.42 BKB: magical damage hits BKB'd enemy, knockback is suppressed.
    s.hero(kunkka).refresh();
    s.hero(foe).hold().at(foe_start);
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    s.hero(foe).hold();
    let bkb_pos = s.view(foe).pos;
    let bkb_mark = s.checkpoint();
    s.hero(kunkka)
        .cast_on(AbilityId::TIDAL_WAVE, bkb_pos)
        .until_cast();
    s.hero(kunkka).hold();
    s.wait_for_damage_on(kunkka, foe, secs(3.0));
    assert!(
        s.events_for(kunkka)
            .since(bkb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::TIDAL_WAVE))
            .total()
            > 0
    );
    assert_eq!(s.view(foe).pos, bkb_pos);
}

#[test]
fn ghostship_grants_rum_crashes_for_damage_and_stun_and_scepter_fires_fleet() {
    let (mut s, [kunkka, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::GHOSTSHIP, 3)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(600, 0))
                .level(20),
        ])
        .build();
    s.hold_and_disarm_all(&[kunkka, foe], secs(20.0));

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(kunkka)
        .cast_on(AbilityId::GHOSTSHIP, foe_pos)
        .until_cast();
    s.wait_for_effect(kunkka, EffectId::GHOSTSHIP_RUM_ABSORB, secs(3.0));
    s.wait_until(secs(5.0), "Ghostship crash hits foe", |s| {
        s.events_for(kunkka)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::GHOSTSHIP))
            .amounts()
            .iter()
            .any(|&d| d >= 300)
    });
    assert!(s.view(foe).is_stunned(), "Ghostship crash stuns foe");
    s.wait_until(secs(5.0), "Scepter Ghostship cannonball fleet hits", |s| {
        s.events_for(kunkka)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::GHOSTSHIP))
            .amounts()
            .iter()
            .filter(|&&d| d > 0 && d < 300)
            .count()
            >= 6
    });
    let hits = s
        .events_for(kunkka)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::GHOSTSHIP))
        .amounts();
    assert_eq!(hits.iter().filter(|&&d| d >= 300).count(), 1);
    assert!(hits.iter().filter(|&&d| d > 0 && d < 300).count() >= 6);
}

#[test]
fn admirals_rum_keeps_the_stronger_ghostship_rum_and_its_remaining_duration() {
    let (mut s, [kunkka, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::GHOSTSHIP, 1),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(18)
                .learn(AbilityId::FINGER_OF_DEATH, 3),
        ])
        .build();
    s.hold_and_disarm_all(&[kunkka, foe], secs(20.0));

    let foe_pos = s.view(foe).pos;
    s.hero(kunkka)
        .cast_on(AbilityId::GHOSTSHIP, foe_pos)
        .until_cast();
    s.wait_for_effect(kunkka, EffectId::GHOSTSHIP_RUM_ABSORB, secs(3.0));
    let rem_before = s
        .view(kunkka)
        .effect_remaining(EffectId::GHOSTSHIP_RUM_ABSORB)
        .expect("Ghostship Rum active");

    // Heavy enemy hero spell drops Kunkka well below 65% HP while Ghostship Rum is active.
    s.hero(foe)
        .cast_on(AbilityId::FINGER_OF_DEATH, kunkka)
        .until_hit();
    assert!(s.view(kunkka).hp < s.view(kunkka).max_hp * 65 / 100);
    assert!(
        s.view(kunkka).ability_ready(AbilityId::ADMIRALS_RUM),
        "stronger Ghostship Rum must leave Admiral's Rum innate off cooldown"
    );
    let rem_after = s
        .view(kunkka)
        .effect_remaining(EffectId::GHOSTSHIP_RUM_ABSORB)
        .expect("Ghostship Rum still active");
    assert!(
        rem_after < rem_before,
        "Admiral's Rum must not overwrite or refresh active Ghostship Rum duration ({rem_before:?} -> {rem_after:?})"
    );
}

#[test]
fn admirals_rum_innate_triggers_below_threshold_absorbs_and_delays_non_lethally() {
    let (mut s, [kunkka, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA).at(ARENA_WEST).level(10),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .item(ItemId::DAGON_5),
        ])
        .build();
    s.hold_and_disarm_all(&[kunkka, foe], secs(30.0));

    // Enemy hero spell drops Kunkka below 65% HP -> Admiral's Rum triggers.
    s.hero(foe).use_item_on(ItemId::DAGON_5, kunkka).until_hit();
    assert!(s.view(kunkka).has_effect(EffectId::GHOSTSHIP_RUM_ABSORB));

    // Deal additional damage during Rum Absorb so delayed pool is non-empty, then drop HP to 1%.
    s.hero(foe).refresh();
    s.hero(foe).use_item_on(ItemId::DAGON_5, kunkka).until_hit();
    s.hero(kunkka).set_pools(1, 100);

    s.wait_for_effect(kunkka, EffectId::GHOSTSHIP_RUM_DELAY, secs(6.0));
    s.wait_for_effect_end(kunkka, EffectId::GHOSTSHIP_RUM_DELAY, secs(11.0));
    assert!(s.is_alive(kunkka), "Rum delayed damage must be non-lethal");

    // ResetHero cleans Kunkka Rum state.
    s.hero(kunkka).reset_hero();
    assert!(!s.view(kunkka).has_effect(EffectId::GHOSTSHIP_RUM_ABSORB));
    assert!(!s.view(kunkka).has_effect(EffectId::GHOSTSHIP_RUM_DELAY));
}

#[test]
fn admirals_rum_ignores_allies_lane_creeps_and_hp_removal() {
    let (mut s, [kunkka, ally, necro]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA).at(ARENA_WEST).level(10),
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST + Vec2::from_ints(0, 200))
                .level(7)
                .learn(AbilityId::PURIFYING_FLAMES, 1),
            SeatSpec::dire(HeroId::NECROPHOS)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(7)
                .learn(AbilityId::HEARTSTOPPER_AURA, 4)
                .item(ItemId::DAGON),
        ])
        .build();
    s.hold_and_disarm_all(&[kunkka, ally, necro], secs(20.0));
    s.hero(kunkka).set_pools(50, 100);

    // 1. Allied hero damage (Oracle Purifying Flames) does NOT trigger Admiral's Rum.
    s.hero(ally)
        .cast_on(AbilityId::PURIFYING_FLAMES, kunkka)
        .until_hit();
    assert!(!s.view(kunkka).has_effect(EffectId::GHOSTSHIP_RUM_ABSORB));

    // 2. Enemy HP-removal aura (Necrophos Heartstopper Aura) does NOT trigger Admiral's Rum.
    s.hero(kunkka).set_pools(50, 100);
    s.advance(secs(1.0));
    assert!(!s.view(kunkka).has_effect(EffectId::GHOSTSHIP_RUM_ABSORB));

    // 3. Enemy lane creep attack does NOT trigger Admiral's Rum.
    let creep = s.spawn_demo_melee_creep(kunkka, Team::Dire, ARENA_WEST + Vec2::from_ints(100, 0));
    s.hero(kunkka).set_pools(50, 100);
    s.unit(creep).attack(kunkka).until_hit();
    s.unit(creep).stop();
    assert!(!s.view(kunkka).has_effect(EffectId::GHOSTSHIP_RUM_ABSORB));

    // 4. Enemy hero non-HP-removal damage (Dagon) DOES trigger Admiral's Rum.
    s.hero(kunkka).set_pools(50, 100);
    s.hero(necro).use_item_on(ItemId::DAGON, kunkka).until_hit();
    assert!(s.view(kunkka).has_effect(EffectId::GHOSTSHIP_RUM_ABSORB));
}

#[test]
fn kunkka_admirals_rum_and_return_interrupts_channel() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::ControlKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Hit below 65% HP during Ghostship Rum keeps Admiral's Rum ready; L6 Admiral's Rum adds +9.25% MS.
    let (mut sk, [kunkka, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA)
                .level(6)
                .learn(Ab::GHOSTSHIP, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(110)),
        ])
        .build();
    sk.hero(kunkka)
        .control(kunkka, ControlKind::Disarm, secs(15.0));
    sk.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, ARENA + Vec2::from_ints(0, 650))
        .until_cast();
    sk.wait_until(secs(4.0), "Ghostship grants Rum", |s| {
        s.view(kunkka).effects.iter().any(|e| {
            e.id == Ef::GHOSTSHIP_RUM_ABSORB
                && e.inflictor == Some(Inflictor::Ability(Ab::GHOSTSHIP))
        })
    });
    sk.hero(kunkka).set_pools(66, 100);
    sk.hero(axe).attack(kunkka);
    sk.wait_until(secs(2.0), "Axe drops Kunkka below 65%", |s| {
        s.view(kunkka).hp * 100 < s.view(kunkka).max_hp * 65
    });
    assert_eq!(
        sk.view(kunkka).ability_cooldown_remaining(Ab::ADMIRALS_RUM),
        ms(0)
    );

    let (mut sk2, [k2, axe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA).at(ARENA).level(6),
            SeatSpec::dire(HeroId::AXE).at(arena_east(110)),
        ])
        .build();
    sk2.hero(k2).set_pools(66, 100);
    let base_ms = sk2.view(k2).move_speed;
    sk2.hero(axe2).attack(k2);
    sk2.wait_until(secs(2.0), "Admiral's Rum triggers", |s| {
        s.view(k2).effects.iter().any(|e| {
            e.id == Ef::GHOSTSHIP_RUM_ABSORB
                && e.inflictor == Some(Inflictor::Ability(Ab::ADMIRALS_RUM))
        })
    });
    let expected = base_ms * Fixed::from_ratio(10_925, 10_000);
    assert!((sk2.view(k2).move_speed - expected).abs() < Fixed::from_ratio(1, 100));

    // 4. Kunkka Return interrupts marked Crystal Maiden's Freezing Field channel.
    let (mut sr, [kr, cm]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA)
                .level(6)
                .learn(Ab::X_MARKS_THE_SPOT, 1),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(arena_east(250))
                .level(6)
                .learn(Ab::FREEZING_FIELD, 1),
        ])
        .build();
    let marked = sr.view(cm).pos;
    sr.hero(kr)
        .cast_on(Ab::X_MARKS_THE_SPOT, cm)
        .until_effect(cm, Ef::X_MARKS_THE_SPOT);
    sr.hero(cm).at(Vec2::from_ints(8750, 5000)).stop();
    sr.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    sr.wait_until(secs(1.0), "CM channeling Freezing Field", |s| {
        s.view(cm)
            .channel
            .is_some_and(|c| c.ability == Ab::FREEZING_FIELD)
    });
    sr.hero(kr).cast(Ab::KUNKKA_RETURN).until_cast();
    sr.wait_until(secs(1.0), "Return relocates CM to mark", |s| {
        s.view(cm).pos == marked
    });
    assert!(
        sr.view(cm).channel.is_none(),
        "Return interrupts Freezing Field"
    );
}

#[test]
fn kunkka_admirals_rum_triggers_when_a_tower_hit_crosses_the_threshold() {
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let tower_pos = Vec2::from_ints(10048, 10064);
    let (mut s, [kunkka, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA).at(tower_pos + Vec2::from_ints(-220, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let tower = s.require_unit(kunkka, |u| {
        u.kind == UnitKind::Tower && u.team == Team::Dire && u.pos == tower_pos
    });
    s.hero(kunkka).set_pools(66, 100);
    let mark = s.checkpoint();
    let kunkka_id = s.view(kunkka).id;
    s.wait_until(secs(3.5), "tower hits Kunkka", |srv| {
        srv.events_for(kunkka).since(mark).all().any(|e| matches!(
            e.kind,
            EventKind::Damaged { source: Some(from), target, .. } if from == tower.id() && target == kunkka_id
        ))
    });
    assert!(s.view(kunkka).hp * 100 < s.view(kunkka).max_hp * 65);
    assert!(s.view(kunkka).has_effect(EffectId::GHOSTSHIP_RUM_ABSORB));
}

#[test]
fn kunkka_scepter_ghostship_fires_two_forward_cannonballs() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [kk, axe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::GHOSTSHIP, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(150)),
        ])
        .build();
    s.hero(kk).scepter();
    s.hero(axe)
        .item("item_ward_observer")
        .use_item_on("item_ward_observer", arena_east(100))
        .until_cast();
    s.advance(ms(200));
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(1300));
    let mark = s.checkpoint();
    s.hero(kk)
        .cast_on(AbilityId::GHOSTSHIP, arena_east(600))
        .until_cast();
    s.advance(secs(6.0));
    let hits = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::GHOSTSHIP))
        .count();
    assert_eq!(hits, 4, "2 fleet ships x 2 forward cannonballs = 4 hits");
}

#[test]
fn kunkka_tidal_wave_disarms_without_stunning_spell_or_item_casts() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [kk, axe]) = TestServer::arena_duel_at(HeroId::KUNKKA, HeroId::AXE, 250);
    s.hero(kk).shard();
    s.hero(axe)
        .item("item_black_king_bar")
        .root_self(secs(10.0))
        .at(arena_east(250));
    s.hero(kk)
        .cast_on(AbilityId::TIDAL_WAVE, arena_east(250))
        .until_cast();
    s.wait_for_effect(axe, EffectId::TIDAL_WAVE_KNOCKBACK, secs(1.5));
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    assert!(s.view(axe).has_status(StatusFlags::DEBUFF_IMMUNE));
}
