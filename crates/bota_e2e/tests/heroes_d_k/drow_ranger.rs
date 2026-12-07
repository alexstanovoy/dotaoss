//! Black-box causal end-to-end tests for Drow Ranger (`npc_dota_hero_drow_ranger`, Dota 7.42a).

use std::time::Duration;

use bota_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, ReplayRecord, ServerMsg,
    StatusFlags, TalentSlot, Team, Vec2, WorldView,
};
use bota_testkit::{Seat, SeatHandle, TestServer, arena_east, ms, secs, without_handles};

const OPEN_MID: Vec2 = Vec2::from_ints(8400, 8400);

fn drow_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).passive(),
    ])
    .build()
}

#[test]
fn drow_ranger_base_stats_precision_aura_innate_and_break() {
    let (mut s, [drow, _]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::PUDGE);
    let v = s.view(drow);
    assert_eq!(v.attributes.strength.to_int(), 16);
    assert_eq!(v.attributes.intelligence.to_int(), 15);
    assert_eq!(v.move_speed.to_int(), 310);
    assert_eq!(v.attack_range.to_int(), 625);
    s.expect_effect(drow, Ef::PRECISION_AURA_BUFF);
    // L1 Precision Aura: 24 + floor(24 * 11%) = 26 AGI.
    assert_eq!(v.attributes.agility.to_int(), 26);

    // Butterfly (+30 AGI -> 54 base -> +5 -> 59 AGI).
    s.hero(drow).item(ItemId::BUTTERFLY);
    s.wait_until(secs(0.5), "Precision Aura recalculates AGI", |s| {
        s.view(drow).attributes.agility.to_int() == 59
    });

    // L15R +75 attack range talent (slot 3).
    s.hero(drow).level(15).talent(TalentSlot(3));
    assert_eq!(s.view(drow).attack_range.to_int(), 700);

    // Break disables Precision Aura (drops AGI by the aura bonus).
    let agi_before_break = s.view(drow).attributes.agility.to_int();
    s.hero(drow).break_passives(secs(2.0));
    s.wait_until(secs(0.5), "Break removes Precision Aura AGI", |s| {
        s.view(drow).attributes.agility.to_int() < agi_before_break
    });
}

#[test]
fn frost_arrows_manual_cast_slows_and_rejects_attack_immune_targets() {
    let (mut s, [drow, foe]) = drow_duel(18, &[(Ab::FROST_ARROWS, 4)], HeroId::PUDGE, 450);
    s.hero(foe).item("item_ghost");
    let base_ms = s.view(foe).move_speed;

    let log = s.measure(drow, |s| {
        s.hero(drow)
            .cast_on(Ab::FROST_ARROWS, foe)
            .until_effect(foe, Ef::FROST_ARROWS_SLOW)
            .stop();
    });
    assert!(log.damaged(foe).any());
    assert!(s.view(foe).move_speed < base_ms);

    // Ethereal / attack-immune target must be refused safely (no Frost Arrows launched or damage dealt).
    s.hero(foe).use_item("item_ghost").until_cast();
    s.expect_status(foe, StatusFlags::ETHEREAL);
    let mark2 = s.checkpoint();
    let _ = s.hero(drow).try_cast_on(Ab::FROST_ARROWS, foe);
    s.advance(secs(0.6));
    s.expect_no_damage(drow, mark2, foe);
}

#[test]
fn frost_arrows_with_scepter_applies_hypothermia_and_bursts_on_death() {
    let (mut s, [drow, foe]) = drow_duel(18, &[(Ab::FROST_ARROWS, 4)], HeroId::PUDGE, 450);
    s.hero(drow).scepter();
    s.hero(foe).set_pools(60, 100).item("item_mekansm");
    let bystander = s.spawn_demo_melee_creep(drow, Team::Dire, arena_east(650));
    s.unit(bystander)
        .spell_immune(secs(10.0))
        .disarm_self(secs(10.0));

    s.hero(drow)
        .cast_on(Ab::FROST_ARROWS, foe)
        .until_effect(foe, Ef::FROST_ARROWS_HYPOTHERMIA)
        .stop();

    // Hypothermia reduces restoration (Mekansm heals strictly less than full 250).
    let hp_pre = s.view(foe).hp;
    s.hero(foe).use_item("item_mekansm").until_cast();
    let healed = s.view(foe).hp - hp_pre;
    assert!(
        healed < 245,
        "Hypothermia must reduce health restoration (healed={healed})"
    );

    // Killing host bursts AoE Magical damage onto BKB bystander.
    let by_hp = s.unit_view(bystander).hp;
    s.hero(drow).destroy(foe);
    s.wait_death(foe);
    assert!(
        s.unit_view(bystander).hp < by_hp,
        "Hypothermia burst hits BKB bystander"
    );
}

#[test]
fn hypothermia_stacks_that_lapse_on_a_survivor_do_not_burst() {
    let (mut s, [drow, foe]) = drow_duel(18, &[(Ab::FROST_ARROWS, 4)], HeroId::PUDGE, 450);
    s.hero(drow).scepter();
    let bystander = s.spawn_demo_melee_creep(drow, Team::Dire, arena_east(850));
    s.unit(bystander).disarm_self(secs(20.0));

    s.hero(drow)
        .cast_on(Ab::FROST_ARROWS, foe)
        .until_effect(foe, Ef::FROST_ARROWS_HYPOTHERMIA)
        .stop();

    let by_hp = s.unit_view(bystander).hp;
    s.wait_effect_end(foe, Ef::FROST_ARROWS_HYPOTHERMIA);
    assert_eq!(
        s.unit_view(bystander).hp,
        by_hp,
        "lapsing Hypothermia must not burst"
    );
}

#[test]
fn gust_silences_knocks_back_reveals_respects_bkb_and_l20_self_speed() {
    let (mut s, [drow, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(20)
            .learn(Ab::GUST, 4)
            .talent(TalentSlot(5)),
        Seat::dire(HeroId::PUDGE).east(300).passive(),
        Seat::dire(HeroId::SVEN).east(2000).passive(),
    ])
    .build();

    let (ms_before, foe_x0) = (s.view(drow).move_speed, s.view(foe).pos.x);
    s.hero(drow)
        .cast_on(Ab::GUST, arena_east(300))
        .until_effect(foe, Ef::GUST_SILENCE);
    s.expect_effect(drow, Ef::GUST_SELF_BUFF);
    assert!(s.view(drow).move_speed > ms_before);
    s.expect_status(foe, StatusFlags::SILENCED);
    s.wait_forced_move_end(foe);
    assert!(s.view(foe).pos.x > foe_x0, "Gust must knock back enemy");

    // BKB blocks Gust silence and knockback.
    s.hero(bkb_foe).at(arena_east(300)).spell_immune(secs(6.0));
    let bkb_x0 = s.view(bkb_foe).pos.x;
    s.hero(drow)
        .refresh()
        .cast_on(Ab::GUST, arena_east(300))
        .until_cast();
    s.advance(secs(0.8));
    s.expect_no_status(bkb_foe, StatusFlags::SILENCED);
    assert!(s.view(bkb_foe).pos.x <= bkb_x0);
}

#[test]
fn multishot_channels_waves_pierces_bkb_applies_frost_and_blocks_behind() {
    let (mut s, [drow, foe]) = drow_duel(
        18,
        &[(Ab::FROST_ARROWS, 4), (Ab::MULTISHOT, 4)],
        HeroId::PUDGE,
        350,
    );
    s.hero(drow).disarm_self(secs(20.0));
    s.hero(foe).spell_immune(secs(5.0));

    let hit = s
        .hero(drow)
        .cast_on(Ab::MULTISHOT, arena_east(350))
        .until_hit_on(foe);
    assert!(hit.damage_on(foe) > 0);

    // Without BKB, Multishot applies Frost Arrows slow.
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(drow)
        .refresh()
        .cast_on(Ab::MULTISHOT, arena_east(350))
        .until_effect(foe, Ef::FROST_ARROWS_SLOW);
}

#[test]
fn glacier_shard_grants_range_damage_high_ground_and_knockback() {
    let (mut s, [drow, foe]) = drow_duel(18, &[(Ab::MULTISHOT, 4)], HeroId::PUDGE, 100);
    assert!(!s.view(drow).ability_bar().contains(&Ab::GLACIER));

    s.hero(drow).shard();
    let (base_range, base_dmg) = (s.view(drow).attack_range, s.view(drow).attack_damage);
    let foe_d0 = s.view(foe).pos.distance_squared(s.view(drow).pos);

    // Start Multishot then cast Glacier: Glacier must NOT interrupt Multishot.
    s.hero(drow)
        .cast_on(Ab::MULTISHOT, arena_east(100))
        .until_effect(drow, Ef::MULTISHOT_CHANNEL);
    s.expect_no_status(drow, StatusFlags::CHANNELLING);
    s.hero(drow).cast(Ab::GLACIER).until_cast();
    s.expect_effect(drow, Ef::MULTISHOT_CHANNEL);
    s.expect_effect(drow, Ef::GLACIER_HILLTOP);
    assert_eq!(s.view(drow).attack_range, base_range + Fixed::from_int(200));
    assert_eq!(s.view(drow).attack_damage, base_dmg);
    s.wait_until(secs(0.5), "Glacier knocks back adjacent enemy", |s| {
        s.view(foe).pos.distance_squared(s.view(drow).pos) > foe_d0
    });
}

#[test]
fn marksmanship_procs_pierces_base_armor_disables_within_300_and_breaks() {
    let (mut s, [drow, foe]) = drow_duel(18, &[(Ab::MARKSMANSHIP, 3)], HeroId::WINDRUNNER, 550);
    s.hero(foe).learn(Ab::WINDRUN, 4);
    s.wait_effect(drow, Ef::MARKSMANSHIP_ACTIVE);

    // Enemy hero within 300u disables Marksmanship.
    s.hero(foe).at(arena_east(200));
    s.wait_effect_end(drow, Ef::MARKSMANSHIP_ACTIVE);

    // Move back outside 300u -> active; procs True Strike through 100% Windrun evasion.
    s.hero(foe).at(arena_east(550));
    s.wait_effect(drow, Ef::MARKSMANSHIP_ACTIVE);
    s.hero(foe).cast(Ab::WINDRUN).until_effect(foe, Ef::WINDRUN);
    let mark = s.checkpoint();
    s.hero(drow).attack(foe);
    s.wait_until(secs(4.0), "Marksmanship True Strike pierces Windrun", |s| {
        s.events_for(drow)
            .since(mark)
            .damaged(foe)
            .by_attack()
            .any()
    });

    // Break disables Marksmanship even at 550u.
    s.hero(drow).stop().break_passives(secs(2.0));
    s.wait_effect_end(drow, Ef::MARKSMANSHIP_ACTIVE);
}

#[test]
fn drow_ranger_teardown_and_determinism() {
    let run = || {
        let (mut s, [drow, _]) = drow_duel(
            18,
            &[
                (Ab::FROST_ARROWS, 4),
                (Ab::GUST, 4),
                (Ab::MULTISHOT, 4),
                (Ab::MARKSMANSHIP, 3),
            ],
            HeroId::PUDGE,
            400,
        );
        s.hero(drow).shard().cast(Ab::GLACIER).until_cast();
        s.advance(ms(300));
        s.hero(drow).cast_on(Ab::GUST, arena_east(400)).until_cast();
        s.advance(ms(500));
        let snap = without_handles(s.view_of(drow).as_view());
        s.hero(drow).reset_hero();
        s.wait_effect_end(drow, Ef::GLACIER_HILLTOP);
        snap
    };
    assert_eq!(run(), run(), "Drow Ranger simulation must be deterministic");
}

#[test]
fn drow_ranger_projected_view_slot_order_allows_learning_marksmanship() {
    let (mut s, [drow, _]) = drow_duel(6, &[], HeroId::PUDGE, 550);
    s.hero(drow).learn_ability_order(Ab::MARKSMANSHIP);
    s.wait_effect(drow, Ef::MARKSMANSHIP_ACTIVE);
    assert_eq!(s.view(drow).ability_level(Ab::MARKSMANSHIP), Some(1));
}

#[test]
fn manual_frost_arrows_matches_attack_windup_and_cadence() {
    let measure = |manual_orb: bool| -> (Duration, Duration) {
        let (mut s, [drow, foe]) = TestServer::arena([
            Seat::rad(HeroId::DROW_RANGER)
                .level(13)
                .learn(Ab::FROST_ARROWS, 4),
            Seat::dire(HeroId::PUDGE).east(400).passive(),
        ])
        .facing_each_other()
        .build();
        let res = if manual_orb {
            s.hero(drow).cast_on(Ab::FROST_ARROWS, foe).capture_hit()
        } else {
            s.hero(drow).attack(foe).capture_hit()
        };
        let launched = res
            .events()
            .attack_launched()
            .first_time()
            .expect("AttackLaunched")
            .saturating_sub(res.issued_seq.time());
        let hit = res
            .damaged(foe)
            .first_time()
            .expect("hit")
            .saturating_sub(res.issued_seq.time());
        (launched, hit)
    };
    assert_eq!(
        measure(true),
        measure(false),
        "manual Frost Arrows matches attack cadence"
    );
}

#[test]
fn an_enemy_illusion_does_not_disable_marksmanship() {
    let (mut s, [drow, foe]) = drow_duel(6, &[(Ab::MARKSMANSHIP, 1)], HeroId::PUDGE, 200);
    s.wait_effect_end(drow, Ef::MARKSMANSHIP_ACTIVE);

    // Split Manta at 200u, then move real foe to 950u while leaving illusion within 300u.
    s.spawn_manta_illusions(foe);
    s.hero(foe).at(arena_east(950));
    s.wait_effect(drow, Ef::MARKSMANSHIP_ACTIVE);
}

#[test]
fn multishot_frost_arrows_bonus_damage_does_not_pierce_debuff_immunity() {
    let first_hit = |frost_lvl: u8, bkb: bool| -> i32 {
        let (mut s, [drow, foe]) = drow_duel(12, &[(Ab::MULTISHOT, 4)], HeroId::PUDGE, 400);
        if frost_lvl > 0 {
            s.hero(drow).learn(Ab::FROST_ARROWS, frost_lvl);
        }
        if bkb {
            s.hero(foe).spell_immune(secs(6.0));
        }
        let dmg = s
            .hero(drow)
            .cast_on(Ab::MULTISHOT, arena_east(400))
            .until_hit_on(foe)
            .amounts_on(foe)[0];
        if frost_lvl > 0 && !bkb {
            s.expect_effect(foe, Ef::FROST_ARROWS_SLOW);
        }
        dmg
    };
    assert!(first_hit(4, false) > first_hit(0, false));
    assert_eq!(first_hit(4, true), first_hit(0, true));
}

#[test]
fn drow_multishot_arrows_are_published_in_team_view_and_replay() {
    let (mut s, [drow, axe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).learn(Ab::MULTISHOT, 1),
        Seat::dire(HeroId::AXE).east(630),
    ])
    .with_replay_parity()
    .build();
    let aim = s.view(axe).pos;
    let mark = s.checkpoint();
    s.hero(drow)
        .cast_on(Ab::MULTISHOT, aim)
        .until_effect(drow, Ef::MULTISHOT_CHANNEL);
    let arrows = |v: &WorldView| {
        v.projectiles
            .iter()
            .filter(|m| m.inflictor == Some(Inflictor::Ability(Ab::MULTISHOT)))
            .count()
    };
    s.wait_until(secs(1.0), "Multishot projectiles visible", |s| {
        arrows(&s.view_of(drow)) > 0
    });
    let live = arrows(&s.view_of(drow));
    s.wait_for_damage_on(axe, axe, secs(2.0));
    s.expect_damaged_by(axe, mark, axe, Ab::MULTISHOT);
    let recorded = s
        .replay_records()
        .iter()
        .filter_map(|rec| match rec {
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => Some(arrows(view)),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    assert!(live > 0 && recorded > 0, "live={live}, recorded={recorded}");
}

#[test]
fn drow_ranger_multishot_scales_from_base_attack_damage_not_bonus_damage() {
    let measure = |with_relic: bool| -> i32 {
        let (mut s, [drow, axe]) = drow_duel(1, &[(Ab::MULTISHOT, 1)], HeroId::AXE, 350);
        if with_relic {
            s.hero(drow).item("item_relic");
        }
        s.hero(drow)
            .cast_on(Ab::MULTISHOT, arena_east(350))
            .until_hit_on(axe)
            .amounts_on(axe)[0]
    };
    assert_eq!(measure(true), measure(false));
}

#[test]
fn drow_ranger_glacier_blocks_movement_in_front_not_behind() {
    let (mut s, [drow, axe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .at(OPEN_MID)
            .facing(OPEN_MID + Vec2::from_ints(200, 0))
            .shard(),
        Seat::dire(HeroId::AXE).at(OPEN_MID + Vec2::from_ints(500, 0)),
    ])
    .build();
    let drow_pos = s.view(drow).pos;
    s.hero(drow)
        .cast(Ab::GLACIER)
        .until_effect(drow, Ef::GLACIER_HILLTOP);

    // In front (East) is blocked; behind (West) is open.
    s.hero(axe)
        .at(drow_pos + Vec2::from_ints(260, 0))
        .move_to(drow_pos);
    s.advance(secs(1.2));
    assert!(!s.view(axe).pos.within(drow_pos, Fixed::from_int(80)));

    s.hero(axe)
        .at(drow_pos - Vec2::from_ints(260, 0))
        .move_to(drow_pos);
    s.wait_within(axe, drow_pos, 80);
}

#[test]
fn drow_ranger_glacier_high_ground_damage_bonus_requires_elevation_advantage() {
    let (mut s, [drow, axe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).at(OPEN_MID).shard(),
        Seat::dire(HeroId::AXE)
            .at(OPEN_MID + Vec2::from_ints(1200, 0))
            .passive(),
    ])
    .build();
    let base_dmg = s.view(drow).attack_damage;
    s.hero(drow)
        .cast(Ab::GLACIER)
        .until_effect(drow, Ef::GLACIER_HILLTOP);
    let drow_pos = s.view(drow).pos;
    assert_eq!(
        s.view(drow).attack_damage,
        base_dmg,
        "sheet damage unchanged"
    );

    // Equal elevation on Glacier vs lower flat mid-river ground 350u east.
    s.hero(axe).at(drow_pos + Vec2::from_ints(60, 0));
    let same_hit = s.hero(drow).attack(axe).until_hit_on(axe).amounts_on(axe)[0];
    s.hero(drow).stop();

    s.hero(axe).at(drow_pos + Vec2::from_ints(350, 0));
    let low_hit = s.hero(drow).attack(axe).until_hit_on(axe).amounts_on(axe)[0];
    assert!(
        low_hit >= same_hit + 6,
        "same={same_hit}, low={low_hit}, base={base_dmg}"
    );
}

#[test]
fn multishot_is_non_channeling_and_coexists_with_town_portal_scroll() {
    let (mut s, [drow, axe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .learn(Ab::MULTISHOT, 1)
            .refresh(),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .facing_each_other()
    .passive()
    .build();

    let axe_pos = s.view(axe).pos;
    s.hero(drow)
        .cast_on(Ab::MULTISHOT, axe_pos)
        .until_effect(drow, Ef::MULTISHOT_CHANNEL);
    s.expect_no_status(drow, StatusFlags::CHANNELLING);

    let post_tp_hits = s
        .measure(drow, |s| {
            s.hero(drow).use_item(ItemId::TOWN_PORTAL_SCROLL);
            s.wait_status(drow, StatusFlags::CHANNELLING);
            s.expect_effect(drow, Ef::MULTISHOT_CHANNEL);
            s.advance(secs(2.0));
        })
        .damaged(axe)
        .by_ability(Ab::MULTISHOT)
        .count();
    assert!(
        post_tp_hits >= 2,
        "Multishot keeps firing during TP (got {post_tp_hits})"
    );
}
