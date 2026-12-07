//! Protocol-only E2E + view-contract + replay-parity tests for death cost, death time,
//! gold split (reliable vs unreliable), item sell-price projection, and death recap.

use bota_core::{DOTA_ID, item_by_key, rules};
use bota_proto::{
    AbilityId, Cheat, DamageKind, HeroId, Inflictor, ItemId, RecapAttacker, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn death_cost_death_time_privacy_and_replay_parity() {
    // 1) Death cost = floor(NW / 40), capped at unreliable gold; reliable gold untouched;
    //    enemy sees neither; spectator and Radiant replay match live.
    let (mut srv, [sf, killer]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .gold(6_000),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();

    let mark = srv.checkpoint();
    assert_eq!(srv.player(sf).death_cost, Some(150), "6000 / 40 = 150");
    assert_eq!(
        srv.player(sf).death_time(),
        Some(secs(12.0)),
        "level 1 death time is 12s"
    );
    // Enemy sees neither; spectator sees own values.
    let foe_row = srv.view_of(killer).seat_player(sf).expect("Radiant row");
    assert_eq!((foe_row.death_cost, foe_row.death_time), (None, None));
    assert_eq!(
        srv.full_view().seat_player(sf).expect("spec").death_cost,
        Some(150)
    );

    // Enemy finishes SF -> loses exact death_cost (150) and enters exact respawn wait (12s).
    srv.hero(killer).destroy(sf);
    srv.wait_for_death(sf, secs(2.0));
    assert_eq!(srv.player(sf).gold(), 5_850, "fall took exact death_cost");
    assert!(
        srv.player(sf).respawn_remaining() >= secs(11.8)
            && srv.player(sf).respawn_remaining() <= secs(12.0),
        "respawn matches told death_time"
    );
    // Fallen hero is told what its NEXT fall would cost (floor(5850 / 40) = 146).
    assert_eq!(srv.player(sf).death_cost, Some(5_850 / 40));

    // Replay parity for both Radiant (told) and Dire (redacted).
    srv.assert_all_replay_parity_since(mark);

    // 2) Death cost never exceeds unreliable gold, and reliable-only purse has 0 death cost.
    let (mut srv2, [sf2, k2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item(item_by_key("item_heart").expect("item_heart")),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    // Heart of Tarrasque NW (~5200) + reliable >= 400 + unreliable 0 -> death_cost = 0!
    srv2.grant_reliable_gold(sf2, 400);
    srv2.set_unreliable_gold(sf2, 0);
    assert_eq!(
        srv2.player(sf2).death_cost,
        Some(0),
        "reliable-only purse has 0 death cost"
    );
    // Now add 50 unreliable gold: NW > 6000 => floor(NW/40) > 150 > 50, capped at 50!
    srv2.set_unreliable_gold(sf2, 50);
    let rel_before = srv2.player(sf2).reliable_gold.unwrap();
    assert_eq!(
        srv2.player(sf2).death_cost,
        Some(50),
        "capped at unreliable gold"
    );
    srv2.hero(k2).destroy(sf2);
    srv2.wait_for_death(sf2, secs(2.0));
    let rel_after = srv2.player(sf2).reliable_gold.unwrap();
    let total_after = srv2.player(sf2).gold();
    assert!(rel_after >= rel_before, "reliable gold protected on death");
    assert_eq!(total_after - rel_after, 0, "only unreliable gold lost");

    // 3) Death time scales by hero level (1->12s, 10->34s, 25->100s, 30->100s).
    for (level, expected_secs) in [(1_u8, 12.0), (10, 34.0), (25, 100.0), (30, 100.0)] {
        let (mut s, [h, k]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND)
                    .at(ARENA_WEST)
                    .level(level),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            ])
            .build();
        assert_eq!(
            s.player(h).death_time(),
            Some(secs(expected_secs)),
            "told death_time for level {level}"
        );
        s.hero(k).destroy(h);
        s.wait_for_death(h, secs(2.0));
        let rem = s.player(h).respawn_remaining();
        assert!(
            rem >= secs(expected_secs - 0.2) && rem <= secs(expected_secs),
            "level {level} respawn={rem:?}, expected {expected_secs}s"
        );
    }

    // 4) Death time includes buyback +25s penalty before the next fall and drops back after.
    let (mut s_bb, [h, k]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .gold(50_000),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s_bb.hero(k).destroy(h);
    s_bb.wait_for_death(h, secs(2.0));
    s_bb.hero(h).buyback();
    s_bb.wait_for_respawn(h, secs(2.0));
    assert_eq!(
        s_bb.player(h).death_time(),
        Some(secs(12.0 + 25.0)),
        "death_time includes 25s buyback penalty"
    );
    s_bb.hero(k).destroy(h);
    s_bb.wait_for_death(h, secs(2.0));
    assert!(s_bb.player(h).respawn_remaining() >= secs(36.5));
    assert_eq!(
        s_bb.player(h).death_time(),
        Some(secs(12.0)),
        "penalty paid with that fall"
    );

    // 5) Fixed respawn match tells fixed respawn duration even with a buyback penalty.
    let (mut s_fix, [h, k]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(5.0))
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .gold(50_000),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s_fix.hero(k).destroy(h);
    s_fix.wait_for_death(h, secs(2.0));
    s_fix.hero(h).buyback();
    s_fix.wait_for_respawn(h, secs(2.0));
    assert_eq!(s_fix.player(h).death_time(), Some(secs(5.0)));
    s_fix.hero(k).destroy(h);
    s_fix.wait_for_death(h, secs(2.0));
    assert!(s_fix.player(h).respawn_remaining() <= secs(5.0));
}

#[test]
fn gold_split_reliable_unreliable_and_sell_price_contract_with_replay_parity() {
    // 1) Gold split across starting gold, cheat gold, passive reliable income, purchase, and death.
    let (mut srv, [sf, killer]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();

    let split = |s: &TestServer| {
        let p = s.player(sf);
        (
            p.gold(),
            p.reliable_gold.expect("own reliable"),
            p.unreliable_gold().expect("own unreliable"),
        )
    };
    let mark = srv.checkpoint();
    assert_eq!(
        split(&srv),
        (rules::STARTING_GOLD, 0, rules::STARTING_GOLD),
        "starting gold is unreliable"
    );

    srv.hero(sf).add_gold(400);
    assert_eq!(
        split(&srv),
        (rules::STARTING_GOLD + 400, 0, rules::STARTING_GOLD + 400),
        "cheat gold is unreliable"
    );

    // Passive income after horn fills reliable gold only.
    srv.start_game();
    srv.advance(secs(20.0));
    let (g1, r1, u1) = split(&srv);
    assert!(r1 > 0, "passive income accrued reliable gold");
    assert_eq!(
        u1,
        rules::STARTING_GOLD + 400,
        "unreliable untouched by passive"
    );
    assert_eq!(g1, r1 + u1);

    // Purchase spends unreliable gold first; sell_price starts at full 500g then halves after 10s!
    // First ensure we are past pregame sell-refund grace by being post-horn.
    srv.hero(sf).buy(ItemId::BOOTS);
    let (_g2, r2, u2) = split(&srv);
    assert!(r2 >= r1, "reliable untouched by Boots purchase");
    assert_eq!(
        u2,
        rules::STARTING_GOLD + 400 - 500,
        "purchase spent unreliable gold first"
    );
    assert_eq!(
        srv.view(sf).item(ItemId::BOOTS).sell_price,
        Some(500),
        "freshly bought Boots show full 500g refund price"
    );
    // Enemy seeing Radiant hero sees the Boots item, but sell_price is redacted (None).
    assert_eq!(
        srv.view_of(killer)
            .seat_hero(sf)
            .expect("Dire sees SF")
            .item(ItemId::BOOTS)
            .sell_price,
        None,
        "enemy must not see sell_price"
    );

    // Advance past 10s refund window -> sell_price halves to 250g.
    srv.advance(secs(10.5));
    assert_eq!(
        srv.view(sf).item(ItemId::BOOTS).sell_price,
        Some(250),
        "after 10s Boots sell_price halves to 250g"
    );

    // Death deducts strictly from unreliable gold.
    let (_g3, r3, u3) = split(&srv);
    let expected_loss = srv.player(sf).death_cost.expect("death cost");
    assert!(expected_loss > 0);
    srv.hero(killer).destroy(sf);
    srv.wait_for_death(sf, secs(2.0));
    let (g4, r4, u4) = split(&srv);
    assert!(r4 >= r3, "reliable gold untouched on death");
    assert_eq!(u4, u3 - expected_loss, "death took unreliable gold alone");
    assert_eq!(g4, r4 + u4);

    // Enemy never sees gold split; live matches replayed team projections on both sides.
    let dire_sees = srv.view_of(killer).seat_player(sf).unwrap();
    assert_eq!(
        (
            dire_sees.gold,
            dire_sees.reliable_gold,
            dire_sees.unreliable_gold()
        ),
        (None, None, None)
    );
    srv.assert_all_replay_parity_since(mark);
}

#[test]
fn death_recap_sources_damage_kinds_maxima_privacy_and_replay_parity() {
    let dagon = item_by_key("item_dagon").expect("item_dagon");
    let (mut srv, [sf, axe, lina]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(0, 350))
                .level(6)
                .learn(AbilityId::DRAGON_SLAVE, 1)
                .learn(AbilityId::LAGUNA_BLADE, 1)
                .item(dagon),
        ])
        .build();

    let alive_max_hp = srv.view(sf).max_hp;
    let alive_max_mana = srv.view(sf).max_mana;
    assert!(srv.player(sf).kit.is_none(), "no kit while alive");

    // 1) Physical attack from Axe, magical Dragon Slave + Dagon + Laguna Blade from Lina,
    //    plus anonymous Cheat::Damage (must NOT appear in recap!).
    let mark = srv.checkpoint();
    srv.hero(sf).damage(50, DamageKind::Pure); // source = None -> excluded from recap
    srv.hero(axe).attack(sf).until_hit();
    srv.hero(axe).stop();
    srv.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, ARENA_WEST)
        .until_hit();
    srv.hero(lina).use_item_on(dagon, sf).until_hit();
    srv.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, sf)
        .until_hit();
    // Finish SF with Axe auto-attacks (physical) if still alive.
    if srv.is_alive(sf) {
        srv.hero(axe).attack(sf).until_death_of(sf);
    }

    let rad_player = srv.player(sf);
    let kit = rad_player.kit.as_ref().expect("fallen hero carries kit");
    assert_eq!((kit.max_hp, kit.max_mana), (alive_max_hp, alive_max_mana));
    let recap = kit.recap.as_ref().expect("fallen hero carries recap");

    // Verify exact damage-kind breakdown and total match actual attributed events (excluding
    // the anonymous 50 pure cheat hit).
    let log = srv.events_for(sf).since(mark);
    let attributed_phys = log
        .damaged(sf)
        .kind(DamageKind::Physical)
        .positive()
        .total();
    let attributed_mag = log.damaged(sf).kind(DamageKind::Magical).positive().total();
    assert_eq!(recap.physical, attributed_phys);
    assert_eq!(recap.magical, attributed_mag);
    assert_eq!(
        recap.pure, 0,
        "anonymous Cheat::Damage must not enter recap"
    );
    assert_eq!(recap.total, attributed_phys + attributed_mag);

    // Lina's row contains Dragon Slave + Dagon + Laguna Blade (or whichever landed before kill).
    let lina_row = recap
        .rows
        .iter()
        .find(|r| r.attacker == RecapAttacker::Hero(HeroId::LINA))
        .expect("Lina row present");
    assert!(
        lina_row
            .entries
            .iter()
            .any(|e| e.source == Inflictor::Ability(AbilityId::DRAGON_SLAVE))
    );
    assert!(
        lina_row
            .entries
            .iter()
            .any(|e| e.source == Inflictor::Item(dagon))
    );
    assert!(
        recap
            .rows
            .iter()
            .any(|r| r.attacker == RecapAttacker::Hero(HeroId::AXE))
    );

    // Enemy seats see NO kit/recap; spectator sees full recap; replay matches live on both teams.
    assert_eq!(srv.view_of(axe).seat_player(sf).unwrap().kit, None);
    assert_eq!(srv.view_of(lina).seat_player(sf).unwrap().kit, None);
    assert_eq!(
        srv.full_view()
            .seat_player(sf)
            .unwrap()
            .kit
            .as_ref()
            .and_then(|k| k.recap.as_ref())
            .map(|r| r.total),
        Some(recap.total)
    );
    srv.assert_all_replay_parity_since(mark);

    // Respawning clears kit and recap.
    srv.hero(sf).respawn();
    srv.wait_for_respawn(sf, secs(2.0));
    assert!(srv.player(sf).kit.is_none(), "recap clears on respawn");
}

#[test]
fn death_recap_ten_second_window_prior_life_illusion_and_lane_creep_killer() {
    // 1) 10-second recap window: blow at 9.5s counts; blow at 10.5s is dropped.
    for (wait, expect_lina) in [(secs(9.0), true), (secs(10.5), false)] {
        let (mut srv, [sf, axe, lina]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
                SeatSpec::dire(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(0, 350)),
            ])
            .build();
        srv.hero(lina).attack(sf).until_hit();
        srv.hero(lina).stop();
        srv.advance(wait);
        srv.hero(sf).set_pools(5, 100);
        srv.hero(axe).attack(sf).until_death_of(sf);
        let p = srv.player(sf);
        let recap = p.kit.as_ref().unwrap().recap.as_ref().unwrap();
        let has_lina = recap
            .rows
            .iter()
            .any(|r| r.attacker == RecapAttacker::Hero(HeroId::LINA));
        assert_eq!(
            has_lina, expect_lina,
            "Lina blow after {wait:?} should be counted={expect_lina}"
        );
    }

    // 2) Blows from the previous life still count if the hero falls again within 10s (via buyback).
    let (mut srv, [sf, axe, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .gold(50_000),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(0, 350)),
        ])
        .build();
    srv.hero(sf).set_pools(5, 100);
    srv.hero(axe).attack(sf).until_death_of(sf);
    srv.hero(sf).buyback();
    srv.wait_for_respawn(sf, secs(2.0));
    srv.hero(sf).at(ARENA_WEST).set_pools(5, 100);
    srv.hero(lina).attack(sf).until_death_of(sf);
    let p = srv.player(sf);
    let recap = p.kit.as_ref().unwrap().recap.as_ref().unwrap();
    assert!(
        recap
            .rows
            .iter()
            .any(|r| r.attacker == RecapAttacker::Hero(HeroId::AXE)),
        "prior-life Axe blow within 10s must remain in second death's recap"
    );
    assert!(
        recap
            .rows
            .iter()
            .any(|r| r.attacker == RecapAttacker::Hero(HeroId::LINA))
    );

    // 3) Illusion of Axe attributes damage and killer to HeroId::AXE.
    let manta = item_by_key("item_manta").expect("item_manta");
    let (mut srv_ill, [sf, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item(manta),
        ])
        .build();
    srv_ill.hero(axe).use_item(manta).until_cast();
    srv_ill.wait_until(secs(1.0), "Manta illusions spawn after split", |s| {
        s.find_unit(axe, |u| u.is_illusion && u.hero == Some(HeroId::AXE))
            .is_some()
    });
    let ill = srv_ill
        .find_unit(axe, |u| u.is_illusion && u.hero == Some(HeroId::AXE))
        .expect("Axe Manta illusion");
    srv_ill.hero(axe).at(ARENA_EAST);
    srv_ill.hero(sf).set_pools(1, 100);
    srv_ill.unit(ill).attack(sf).until_death_of(sf);
    let p_ill = srv_ill.player(sf);
    let recap_ill = p_ill.kit.as_ref().unwrap().recap.as_ref().unwrap();
    assert_eq!(recap_ill.killer.attacker, RecapAttacker::Hero(HeroId::AXE));
    assert!(
        recap_ill
            .rows
            .iter()
            .any(|r| r.attacker == RecapAttacker::Hero(HeroId::AXE) && r.total > 0)
    );

    // 4) Lane creep attacking low-HP hero to death records Creep killer with player: None.
    let (mut srv_cr, [sf, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    srv_cr.hero(sf).cheat(Cheat::CreateCreeps {
        enemy: true,
        at: ARENA_WEST + Vec2::from_ints(90, 0),
    });
    srv_cr.wait_until(secs(2.0), "Dire melee creep spawns", |s| {
        s.find_unit(sf, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Dire
        })
        .is_some()
    });
    let creep = srv_cr
        .find_unit(sf, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Dire
        })
        .expect("Dire creep");
    let creep_pos = srv_cr.unit_view(creep).pos;
    srv_cr
        .hero(sf)
        .at(creep_pos + Vec2::from_ints(70, 0))
        .set_pools(10, 100);
    let mark_cr = srv_cr.checkpoint();
    srv_cr.wait_for_death(sf, secs(10.0));
    let taken = srv_cr
        .events_for(sf)
        .since(mark_cr)
        .damaged(sf)
        .positive()
        .total();
    let p_cr = srv_cr.player(sf);
    let recap_cr = p_cr.kit.as_ref().unwrap().recap.as_ref().unwrap();
    assert_eq!(recap_cr.killer.player, None, "creep killer has no player");
    assert!(
        matches!(
            recap_cr.killer.attacker,
            RecapAttacker::Unit {
                kind: UnitKind::CreepMelee,
                ..
            }
        ),
        "expected lane creep attacker, got {:?}",
        recap_cr.killer.attacker
    );
    assert!(recap_cr.physical >= taken && taken > 0);
    assert_eq!(recap_cr.total, recap_cr.physical);
}
