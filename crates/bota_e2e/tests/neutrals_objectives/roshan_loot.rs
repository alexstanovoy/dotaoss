//! Roshan loot drops and physical inventory lifecycle:
//! kill-count drop table (Aegis, Roshan's Banner, Cheese, Refresher Shard — no Blessing),
//! Aegis reincarnation, pickup-anchored 5-minute lifetime & expiry recovery, drop/sell/backpack
//! restrictions, ground Aegis deny, Roshan reclaim of late-picked & unclaimed Aegis,
//! expiry recovery broken by allied player damage but preserved under self-damage,
//! swap-during-errand Aegis protection, illusion Aegis non-recovery, Refresher Shard & Orb
//! shared cooldown + backpack pause, Roshan's Banner level preservation across drop/pickup,
//! shopping during Aegis reincarnation, Cheese ground stack combining, no Watcher capture on
//! Roshan kill, and physical inventory eligibility/illusion guards.

use bota_core::{DOTA_ID, item_by_key, map_of, rules};
use bota_proto::{
    AbilityId, EffectId, EntityId, HeroId, ItemId, ItemSlot, Order, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatHandle, SeatSpec, TestServer, ms, secs};

use super::{kill_roshan, respawn_roshan};

fn roshan_pit_day() -> Vec2 {
    map_of(DOTA_ID).lairs[0].day
}

fn roshan_match(rad_hero: HeroId, dire_hero: HeroId) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(rad_hero).at(roshan_pit_day() + Vec2::from_ints(80, 0)),
            SeatSpec::dire(dire_hero).at(ARENA_WEST),
        ])
        .build();
    s.start_game();
    s.hero(rad).stop();
    s.hero(dire).stop();
    (s, [rad, dire])
}

fn loot_id_for(s: &TestServer, viewer: SeatHandle, item: ItemId) -> Option<EntityId> {
    s.loot_id(viewer, item)
}

fn loot_items_full(s: &TestServer) -> Vec<ItemId> {
    let mut items: Vec<ItemId> = s.full_view().loot.iter().map(|l| l.item).collect();
    items.sort_by_key(|id| id.0);
    items
}

fn item_slot_of(s: &TestServer, seat: SeatHandle, item: ItemId) -> Option<ItemSlot> {
    s.view(seat).slot_of(item)
}

fn stash_has(s: &TestServer, seat: SeatHandle, item: ItemId) -> bool {
    s.player(seat)
        .stash
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .flatten()
        .any(|i| i.id == item)
}

fn pickup_loot(s: &mut TestServer, seat: SeatHandle, item: ItemId) {
    let loot_id = loot_id_for(s, seat, item).expect("loot visible to picker");
    s.hero(seat)
        .try_order(Order::Take {
            target: Target::Unit(loot_id),
        })
        .expect_accepted();
    s.wait_until(secs(3.0), &format!("hero picks up {item:?}"), |s| {
        s.view(seat).has_item(item)
    });
}

#[test]
fn roshans_first_death_leaves_an_aegis_on_the_ground() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = kill_roshan(&mut s, rad);
    let aegis_pos = s
        .view_of(rad)
        .loot
        .iter()
        .find(|l| l.item == ItemId::AEGIS)
        .expect("Aegis on the ground")
        .pos;
    assert!(aegis_pos.within(pit, rules::units(200)));
    assert_eq!(loot_items_full(&s), vec![ItemId::AEGIS]);
}

#[test]
fn roshan_drops_match_kill_count_at_both_times_of_day_without_a_blessing() {
    let blessing = item_by_key("item_ultimate_scepter_2").expect("blessing");
    for start_night in [false, true] {
        let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        if start_night {
            s.time_of_day(true);
            s.advance(ms(100));
        }

        // Fall 1: Aegis only.
        kill_roshan(&mut s, rad);
        assert_eq!(loot_items_full(&s), vec![ItemId::AEGIS]);
        pickup_loot(&mut s, rad, ItemId::AEGIS);
        respawn_roshan(&mut s);

        // Fall 2: Aegis + Roshan's Banner (level 1).
        kill_roshan(&mut s, rad);
        let mut expected2 = vec![ItemId::AEGIS, ItemId::ROSHANS_BANNER];
        expected2.sort_by_key(|id| id.0);
        assert_eq!(loot_items_full(&s), expected2);
        let banner_l1 = s
            .full_view()
            .loot
            .iter()
            .find(|l| l.item == ItemId::ROSHANS_BANNER)
            .expect("Banner drop")
            .level;
        assert_eq!(banner_l1, 1);
        pickup_loot(&mut s, rad, ItemId::ROSHANS_BANNER);
        respawn_roshan(&mut s);

        // Fall 3: Aegis + Roshan's Banner (level 2) + Cheese + Refresher Shard (no Blessing).
        kill_roshan(&mut s, rad);
        let mut expected3 = vec![
            ItemId::AEGIS,
            ItemId::ROSHANS_BANNER,
            ItemId::CHEESE,
            ItemId::REFRESHER_SHARD,
        ];
        expected3.sort_by_key(|id| id.0);
        assert_eq!(loot_items_full(&s), expected3);
        let banner_l2 = s
            .full_view()
            .loot
            .iter()
            .find(|l| l.item == ItemId::ROSHANS_BANNER)
            .expect("Banner drop on 3rd fall")
            .level;
        assert_eq!(banner_l2, 2);
        assert!(
            !s.full_view().loot.iter().any(|l| l.item == blessing),
            "Aghanim's Blessing is never dropped"
        );
    }
}

#[test]
fn aegis_reincarnates_at_the_death_position_without_rewards_death_counts_or_cooldown_reset() {
    let (mut s, [rad, dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    pickup_loot(&mut s, rad, ItemId::AEGIS);

    // Put Shadowraze on cooldown and move to arena for combat.
    s.hero(rad)
        .at(ARENA_WEST)
        .learn(AbilityId::RAZE_NEAR, 1)
        .stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(200, 0)).stop();
    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(secs(2.0));
    let cd_before = s.view(rad).ability(AbilityId::RAZE_NEAR).cooldown_left;
    assert!(cd_before > 0, "Shadowraze on cooldown before death");

    let dire_gold_before = s.player(dire).gold();
    let dire_xp_before = s.player(dire).xp;
    let death_pos = s.view(rad).pos;
    // Lower Radiant HP and let Dire land the lethal attack.
    s.hero(rad).set_pools(5, 10);
    let mark = s.checkpoint();
    s.hero(dire).attack(rad);
    s.wait_until(secs(4.0), "Aegis reincarnation begins", |s| {
        s.player(rad).is_reincarnating()
    });
    s.hero(dire).stop();
    // No kill bounty/xp/death count while reincarnating (only tiny passive gold < 10g).
    assert!(
        s.player(dire).gold() - dire_gold_before < 10,
        "no kill gold"
    );
    assert_eq!(s.player(dire).xp - dire_xp_before, 0, "no kill xp");
    assert_eq!(s.player(rad).deaths, 0, "no death count");
    assert!(
        !s.events_for(rad).since(mark).deaths().of_seat(rad).any(),
        "no ordinary death event during Aegis reincarnation"
    );

    // Wait 5s reincarnation delay -> returns alive at death_pos with full HP/MP, cooldown NOT reset.
    s.wait_for_respawn(rad, secs(7.0));
    assert!(
        s.view(rad).pos.within(death_pos, rules::units(50)),
        "reincarnated at death position"
    );
    assert!(!s.view(rad).has_item(ItemId::AEGIS), "Aegis consumed");
    assert_eq!(s.view(rad).hp, s.view(rad).max_hp, "full HP after Aegis");
    assert_eq!(
        s.view(rad).mana,
        s.view(rad).max_mana,
        "full mana after Aegis"
    );
    assert!(
        s.view(rad).ability(AbilityId::RAZE_NEAR).cooldown_left > 0,
        "Aegis reincarnation does not reset ability cooldowns"
    );
}

#[test]
fn aegis_lifetime_begins_on_pickup_and_expiry_restores_the_current_pools() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    // Leave Aegis on the ground for 30s — ground time does NOT tick down its 5-minute timer.
    s.advance(secs(30.0));
    assert!(
        loot_id_for(&s, rad, ItemId::AEGIS).is_some(),
        "ground Aegis remains after 30s"
    );
    pickup_loot(&mut s, rad, ItemId::AEGIS);
    let initial_life = s
        .view(rad)
        .item(ItemId::AEGIS)
        .expires_in
        .expect("Aegis exposes expires_in");
    assert!(
        initial_life >= 298 * rules::TICKS_PER_SECOND,
        "full 5-minute lifetime begins on pickup: {initial_life}"
    );

    // Move out of fountain and advance 295s -> Aegis is still held.
    s.hero(rad).at(ARENA_WEST).stop();
    s.advance(secs(295.0));
    assert!(s.view(rad).has_item(ItemId::AEGIS), "still held at 4m55s");
    s.hero(rad).set_pools(20, 20);
    let hp_before = s.view(rad).hp;
    let mana_before = s.view(rad).mana;

    // Advance 6s -> Aegis expires at 5m00s and starts Aegis Regeneration recovery.
    s.advance(secs(6.0));
    assert!(!s.view(rad).has_item(ItemId::AEGIS), "expired after 5m00s");
    assert!(
        s.view(rad).has_effect(EffectId::AEGIS_REGENERATION),
        "Aegis expiry grants recovery buff"
    );
    s.advance(secs(5.5));
    assert!(
        s.view(rad).hp > hp_before + 300,
        "expiry recovery restored HP: before={hp_before}, after={}",
        s.view(rad).hp
    );
    assert!(
        s.view(rad).mana > mana_before + 150,
        "expiry recovery restored mana: before={mana_before}, after={}",
        s.view(rad).mana
    );
}

#[test]
fn an_aegis_cannot_be_dropped_sold_or_put_in_a_backpack() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    pickup_loot(&mut s, rad, ItemId::AEGIS);

    // Move near Radiant fountain shop so sell rejection is specifically for Aegis.
    s.hero(rad).at(Vec2::from_ints(2112, 3128)).stop();
    let pos = s.view(rad).pos;
    let slot = item_slot_of(&s, rad, ItemId::AEGIS).expect("Aegis slot");
    s.hero(rad)
        .try_order(Order::Put {
            slot,
            target: Target::Pos(pos + Vec2::from_ints(50, 0)),
        })
        .expect_any_rejected();
    s.hero(rad)
        .try_order(Order::Sell { slot })
        .expect_any_rejected();
    s.hero(rad)
        .try_order(Order::Swap {
            from: slot,
            to: ItemSlot(6),
        })
        .expect_any_rejected();
    assert!(
        s.view(rad).has_item(ItemId::AEGIS),
        "Aegis stays in active inventory"
    );
}

#[test]
fn an_attack_can_deny_a_ground_aegis_without_a_creep_bounty_or_last_hit() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    let aegis_id = loot_id_for(&s, rad, ItemId::AEGIS).expect("ground Aegis");
    let gold_before = s.player(rad).gold();
    let (lh_before, dn_before) = s
        .player(rad)
        .creep_score
        .map_or((0, 0), |c| (c.last_hits, c.denies));
    s.hero(rad)
        .try_order(Order::Attack {
            target: Target::Unit(aegis_id),
        })
        .expect_accepted();
    s.wait_until(secs(4.0), "ground Aegis destroyed by attack", |s| {
        loot_id_for(s, rad, ItemId::AEGIS).is_none()
    });
    assert!(!s.view(rad).has_item(ItemId::AEGIS));
    let (lh_after, dn_after) = s
        .player(rad)
        .creep_score
        .map_or((0, 0), |c| (c.last_hits, c.denies));
    assert_eq!(lh_after, lh_before, "no last hit");
    assert_eq!(dn_after, dn_before, "no creep deny");
    assert!(s.player(rad).gold() - gold_before < 10, "no bounty gold");
}

#[test]
fn a_refresher_shard_resets_abilities_but_preserves_item_cooldowns_and_spends_mana() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    for _ in 0..2 {
        kill_roshan(&mut s, rad);
        respawn_roshan(&mut s);
    }
    kill_roshan(&mut s, rad);
    pickup_loot(&mut s, rad, ItemId::REFRESHER_SHARD);

    s.hero(rad)
        .at(ARENA_WEST)
        .level(6)
        .learn(AbilityId::RAZE_NEAR, 1)
        .item(ItemId::BLINK_DAGGER)
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(secs(2.0));
    s.hero(rad)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(300, 0))
        .until_cast_within(secs(2.0));
    assert!(s.view(rad).ability(AbilityId::RAZE_NEAR).cooldown_left > 0);
    assert!(s.view(rad).item(ItemId::BLINK_DAGGER).cooldown_left > 0);

    let mana_before = s.view(rad).mana;
    s.hero(rad)
        .use_item(ItemId::REFRESHER_SHARD)
        .until_cast_within(secs(2.0));
    assert!(!s.view(rad).has_item(ItemId::REFRESHER_SHARD), "consumed");
    assert_eq!(
        s.view(rad).ability(AbilityId::RAZE_NEAR).cooldown_left,
        0,
        "ability cooldown reset"
    );
    assert!(
        s.view(rad).item(ItemId::BLINK_DAGGER).cooldown_left > 0,
        "7.42a: Refresher Shard preserves item cooldowns"
    );
    assert!(
        s.view(rad).mana < mana_before - 150,
        "Refresher Shard spends 200 mana: before={mana_before}, after={}",
        s.view(rad).mana
    );
}

#[test]
fn roshan_reclaims_a_late_picked_aegis_and_an_unclaimed_ground_aegis() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    // 1. Late-picked Aegis is reclaimed when Roshan respawns and grants recovery buff.
    kill_roshan(&mut s, rad);
    s.set_game_time(420); // 7 minutes later (before 8-11m respawn).
    s.advance(ms(100));
    pickup_loot(&mut s, rad, ItemId::AEGIS);
    assert!(s.view(rad).has_item(ItemId::AEGIS));
    s.hero(rad).at(ARENA_WEST).set_pools(40, 40).stop();
    respawn_roshan(&mut s);
    assert!(
        !s.view(rad).has_item(ItemId::AEGIS),
        "Roshan respawn reclaims late-picked Aegis"
    );
    assert!(
        s.view(rad).has_effect(EffectId::AEGIS_REGENERATION),
        "reclaimed Aegis triggers expiry recovery"
    );

    // 2. Unclaimed ground Aegis is also reclaimed on Roshan respawn.
    kill_roshan(&mut s, rad);
    assert!(
        s.full_view().loot.iter().any(|l| l.item == ItemId::AEGIS),
        "ground Aegis lies in pit"
    );
    respawn_roshan(&mut s);
    assert!(
        !s.full_view().loot.iter().any(|l| l.item == ItemId::AEGIS),
        "unclaimed ground Aegis despawns when Roshan respawns"
    );
}

#[test]
fn expiry_recovery_is_broken_by_an_allied_players_damage_but_not_self_damage() {
    let (mut s, [pudge, oracle, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(roshan_pit_day() + Vec2::from_ints(80, 0))
                .level(7)
                .max_abilities(),
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(7)
                .max_abilities(),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.start_game();
    kill_roshan(&mut s, pudge);
    pickup_loot(&mut s, pudge, ItemId::AEGIS);
    s.hero(pudge).at(ARENA_WEST).set_pools(60, 100).stop();
    s.hero(oracle).stop();

    // Trigger Aegis expiry recovery via Roshan respawn reclaim.
    respawn_roshan(&mut s);
    assert!(
        s.view(pudge).has_effect(EffectId::AEGIS_REGENERATION),
        "expiry recovery active"
    );

    // Self-damage (Pudge Rot) does NOT break Aegis expiry recovery.
    s.hero(pudge)
        .cast(AbilityId::ROT)
        .until_cast_within(secs(1.0));
    s.advance(ms(500));
    assert!(
        s.view(pudge).has_effect(EffectId::AEGIS_REGENERATION),
        "self-damage preserves Aegis recovery"
    );
    s.hero(pudge)
        .cast(AbilityId::ROT)
        .until_cast_within(secs(1.0));

    // Allied player damage (Oracle Purifying Flames) DOES break Aegis expiry recovery.
    s.hero(oracle)
        .cast_on(AbilityId::PURIFYING_FLAMES, pudge)
        .until_cast_within(secs(2.0));
    s.advance(ms(200));
    assert!(
        !s.view(pudge).has_effect(EffectId::AEGIS_REGENERATION),
        "allied player damage breaks Aegis recovery"
    );
}

#[test]
fn swapping_aegis_into_an_in_flight_item_errand_cannot_drop_or_share_it() {
    for hand_over in [false, true] {
        let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        kill_roshan(&mut s, rad);
        pickup_loot(&mut s, rad, ItemId::AEGIS);
        s.hero(rad).at(ARENA_WEST).item(ItemId::BOOTS).stop();
        let aegis_slot = item_slot_of(&s, rad, ItemId::AEGIS).expect("aegis slot");
        let boots_slot = item_slot_of(&s, rad, ItemId::BOOTS).expect("boots slot");

        let target = if hand_over {
            let courier = s.courier(rad).expect("Radiant courier");
            s.unit(courier)
                .at(ARENA_WEST + Vec2::from_ints(700, 0))
                .stop();
            Target::Unit(s.unit_view(courier).id)
        } else {
            Target::Pos(ARENA_WEST + Vec2::from_ints(700, 0))
        };
        // Issue a distant Put errand on Boots, then swap Aegis into Boots's slot mid-walk.
        s.hero(rad)
            .try_order(Order::Put {
                slot: boots_slot,
                target,
            })
            .expect_accepted();
        s.advance(ms(100));
        s.hero(rad)
            .try_order(Order::Swap {
                from: aegis_slot,
                to: boots_slot,
            })
            .expect_accepted();
        s.advance(secs(4.0));
        assert!(
            s.view(rad).has_item(ItemId::AEGIS),
            "Aegis remains on hero after swap during errand (hand_over={hand_over})"
        );
    }
}

#[test]
fn an_illusion_copy_of_aegis_does_not_grant_expiry_recovery() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    pickup_loot(&mut s, rad, ItemId::AEGIS);
    s.hero(rad).at(ARENA_WEST).item("item_manta").stop();
    s.hero(rad)
        .use_item("item_manta")
        .until_cast_within(secs(2.0));
    s.advance(ms(200));
    let ill = s
        .view(rad)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .next()
        .expect("Manta illusion")
        .id;
    // Reclaim Aegis via Roshan respawn: real hero gets recovery, illusion does NOT.
    respawn_roshan(&mut s);
    assert!(s.view(rad).has_effect(EffectId::AEGIS_REGENERATION));
    let ill_has_recovery = s
        .view_of(rad)
        .unit(ill)
        .expect("illusion alive")
        .effects
        .iter()
        .any(|e| e.id == EffectId::AEGIS_REGENERATION);
    assert!(
        !ill_has_recovery,
        "illusion copy of Aegis never gains expiry recovery"
    );
}

#[test]
fn refresher_copies_share_the_use_cooldown_and_pause_it_in_the_backpack() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    for _ in 0..2 {
        kill_roshan(&mut s, rad);
        respawn_roshan(&mut s);
    }
    kill_roshan(&mut s, rad);
    pickup_loot(&mut s, rad, ItemId::REFRESHER_SHARD);
    let orb = item_by_key("item_refresher").expect("Refresher Orb");
    s.hero(rad)
        .at(ARENA_WEST)
        .item(orb)
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();

    // Use Refresher Shard -> Refresher Orb shares the Refresher cooldown.
    s.hero(rad)
        .use_item(ItemId::REFRESHER_SHARD)
        .until_cast_within(secs(2.0));
    let orb_cd_after_use = s.view(rad).item(orb).cooldown_left;
    assert!(
        orb_cd_after_use >= 170 * rules::TICKS_PER_SECOND,
        "Refresher Orb shares use cooldown with Shard: {orb_cd_after_use}"
    );

    // Move Refresher Orb into backpack (slot 6): cooldown pauses there.
    let orb_slot = item_slot_of(&s, rad, orb).expect("orb slot");
    s.hero(rad)
        .try_order(Order::Swap {
            from: orb_slot,
            to: ItemSlot(6),
        })
        .expect_accepted();
    let cd_in_bp_before = s.view(rad).item(orb).cooldown_left;
    s.advance(secs(3.0));
    let cd_in_bp_after = s.view(rad).item(orb).cooldown_left;
    assert_eq!(
        cd_in_bp_after, cd_in_bp_before,
        "Refresher cooldown pauses in backpack"
    );
}

#[test]
fn a_banner_preserves_its_level_when_picked_up_dropped_and_taken_again() {
    let (mut s, [rad1, rad2, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(roshan_pit_day() + Vec2::from_ints(80, 0)),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.start_game();
    for _ in 0..2 {
        kill_roshan(&mut s, rad1);
        respawn_roshan(&mut s);
    }
    kill_roshan(&mut s, rad1);
    let ground_l2 = s
        .view_of(rad1)
        .loot
        .iter()
        .filter(|l| l.item == ItemId::ROSHANS_BANNER)
        .max_by_key(|l| l.level)
        .copied()
        .expect("L2 Banner on ground");
    assert_eq!(ground_l2.level, 2);

    s.hero(rad1)
        .try_order(Order::Take {
            target: Target::Unit(ground_l2.id),
        })
        .expect_accepted();
    s.wait_until(secs(3.0), "rad1 picks up L2 Banner", |s| {
        s.view(rad1).has_item(ItemId::ROSHANS_BANNER)
    });
    assert_eq!(s.view(rad1).item(ItemId::ROSHANS_BANNER).level, 2);

    s.hero(rad1).at(ARENA_WEST).stop();
    let banner_slot = item_slot_of(&s, rad1, ItemId::ROSHANS_BANNER).expect("banner slot");
    s.hero(rad1)
        .try_order(Order::Put {
            slot: banner_slot,
            target: Target::Pos(ARENA_WEST + Vec2::from_ints(60, 0)),
        })
        .expect_accepted();
    s.wait_until(secs(2.0), "Banner dropped on ground", |s| {
        !s.view(rad1).has_item(ItemId::ROSHANS_BANNER)
            && loot_id_for(s, rad2, ItemId::ROSHANS_BANNER).is_some()
    });
    let redropped_level = s
        .view_of(rad2)
        .loot
        .iter()
        .find(|l| l.item == ItemId::ROSHANS_BANNER)
        .expect("redropped Banner")
        .level;
    assert_eq!(redropped_level, 2, "level preserved on ground after drop");

    pickup_loot(&mut s, rad2, ItemId::ROSHANS_BANNER);
    assert_eq!(
        s.view(rad2).item(ItemId::ROSHANS_BANNER).level,
        2,
        "level preserved after second pickup"
    );
}

#[test]
fn shopping_during_aegis_reincarnation_keeps_the_purchase_in_stash_after_return() {
    let (mut s, [rad, dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    pickup_loot(&mut s, rad, ItemId::AEGIS);
    s.hero(rad)
        .at(ARENA_WEST)
        .add_gold(1000)
        .set_pools(5, 100)
        .stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(180, 0)).stop();

    s.hero(dire).attack(rad);
    s.wait_until(secs(4.0), "Aegis reincarnation begins", |s| {
        s.player(rad).is_reincarnating()
    });
    s.hero(dire).stop();

    s.hero(rad)
        .try_order(Order::Buy {
            item: ItemId::BOOTS,
        })
        .expect_accepted();
    assert!(
        stash_has(&s, rad, ItemId::BOOTS),
        "purchase during reincarnation lands in stash"
    );
    s.wait_for_respawn(rad, secs(7.0));
    assert!(
        stash_has(&s, rad, ItemId::BOOTS),
        "purchase remains in stash after reincarnation away from base"
    );
}

#[test]
fn cheese_from_two_separate_ground_pickups_combines_into_one_charged_stack() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    for _ in 0..2 {
        kill_roshan(&mut s, rad);
        respawn_roshan(&mut s);
    }
    kill_roshan(&mut s, rad);
    pickup_loot(&mut s, rad, ItemId::CHEESE);
    assert_eq!(s.view(rad).item(ItemId::CHEESE).charges, Some(1));

    respawn_roshan(&mut s);
    kill_roshan(&mut s, rad);
    let cheese2 = loot_id_for(&s, rad, ItemId::CHEESE).expect("second ground Cheese");
    s.hero(rad)
        .try_order(Order::Take {
            target: Target::Unit(cheese2),
        })
        .expect_accepted();
    s.wait_until(secs(3.0), "second Cheese combines into 2 charges", |s| {
        s.view(rad).item(ItemId::CHEESE).charges == Some(2)
    });
    let cheese_slots = s
        .view(rad)
        .items
        .iter()
        .flatten()
        .filter(|i| i.id == ItemId::CHEESE)
        .count();
    assert_eq!(cheese_slots, 1, "both Cheeses share one inventory slot");
}

#[test]
fn killing_roshan_does_not_capture_any_watchers_after_734_removed_that_reward() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let watcher_teams_before: Vec<Team> = s
        .full_view()
        .units()
        .filter(|u| u.kind == UnitKind::Watcher)
        .map(|u| u.team)
        .collect();
    assert!(!watcher_teams_before.is_empty(), "map has watchers");
    assert!(
        watcher_teams_before.iter().all(|&t| t == Team::Neutral),
        "watchers start neutral"
    );
    kill_roshan(&mut s, rad);
    s.advance(ms(200));
    assert!(
        s.full_view()
            .units()
            .filter(|u| u.kind == UnitKind::Watcher)
            .all(|w| w.team == Team::Neutral),
        "killing Roshan captures zero watchers"
    );
}

#[test]
fn physical_inventory_aegis_recipient_eligibility_is_enforced_by_direct_pickup_and_by_receipt() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = kill_roshan(&mut s, rad);
    let aegis_id = loot_id_for(&s, rad, ItemId::AEGIS).expect("ground Aegis");

    // 1. Courier cannot pick up ground Aegis.
    let courier = s.courier(rad).expect("Radiant courier");
    s.unit(courier).at(pit + Vec2::from_ints(-60, 0)).stop();
    s.unit(courier)
        .try_order(Order::Take {
            target: Target::Unit(aegis_id),
        })
        .expect_any_rejected();
    assert!(
        loot_id_for(&s, rad, ItemId::AEGIS).is_some(),
        "Aegis stays on ground after courier Take rejection"
    );

    // 2. Illusion cannot pick up ground Aegis.
    s.hero(rad).item("item_manta");
    s.hero(rad)
        .use_item("item_manta")
        .until_cast_within(secs(2.0));
    s.advance(ms(150));
    let ill_id = s
        .view(rad)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .next()
        .expect("Manta illusion")
        .id;
    let ill = s.unit_handle(rad, ill_id);
    s.unit(ill)
        .try_order(Order::Take {
            target: Target::Unit(aegis_id),
        })
        .expect_any_rejected();

    // 3. Hero picks up Aegis and cannot hand it over to courier or illusion via Put.
    pickup_loot(&mut s, rad, ItemId::AEGIS);
    let aegis_slot = item_slot_of(&s, rad, ItemId::AEGIS).expect("aegis slot");
    let courier_id = s.unit_view(courier).id;
    s.hero(rad)
        .try_order(Order::Put {
            slot: aegis_slot,
            target: Target::Unit(courier_id),
        })
        .expect_any_rejected();
    s.hero(rad)
        .try_order(Order::Put {
            slot: aegis_slot,
            target: Target::Unit(ill_id),
        })
        .expect_any_rejected();
    assert!(s.view(rad).has_item(ItemId::AEGIS));
}

#[test]
fn physical_inventory_an_illusion_cannot_turn_copied_inventory_into_ground_items_stash_items_or_sale_proceeds()
 {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad)
        .at(Vec2::from_ints(2112, 3128))
        .item(ItemId::BOOTS)
        .item("item_manta")
        .stop();
    let boots_slot = item_slot_of(&s, rad, ItemId::BOOTS).expect("boots slot");
    s.hero(rad)
        .use_item("item_manta")
        .until_cast_within(secs(2.0));
    s.advance(ms(150));
    let ill_id = s
        .view(rad)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .next()
        .expect("Manta illusion")
        .id;
    let ill = s.unit_handle(rad, ill_id);
    let gold_before = s.player(rad).gold();
    let ill_pos = s.unit_view(ill).pos;

    s.unit(ill)
        .try_order(Order::Put {
            slot: boots_slot,
            target: Target::Pos(ill_pos + Vec2::from_ints(40, 0)),
        })
        .expect_any_rejected();
    s.unit(ill)
        .try_order(Order::Swap {
            from: boots_slot,
            to: ItemSlot(9),
        })
        .expect_any_rejected();
    s.unit(ill)
        .try_order(Order::Sell { slot: boots_slot })
        .expect_any_rejected();
    s.advance(ms(200));
    assert!(s.full_view().loot.is_empty(), "illusion dropped nothing");
    assert!(
        !stash_has(&s, rad, ItemId::BOOTS),
        "illusion stashed nothing"
    );
    assert!(
        s.player(rad).gold() - gold_before < 5,
        "illusion generated no sale gold"
    );
}

#[test]
fn physical_inventory_an_illusion_cannot_receive_a_real_item_or_charge() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad)
        .at(ARENA_WEST)
        .item(ItemId::BOOTS)
        .item("item_manta")
        .stop();
    let boots_slot = item_slot_of(&s, rad, ItemId::BOOTS).expect("boots slot");
    s.hero(rad)
        .use_item("item_manta")
        .until_cast_within(secs(2.0));
    s.advance(ms(150));
    let ill_id = s
        .view(rad)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .next()
        .expect("Manta illusion")
        .id;
    let ill = s.unit_handle(rad, ill_id);

    // Hero cannot Put a real item onto an illusion.
    s.hero(rad)
        .try_order(Order::Put {
            slot: boots_slot,
            target: Target::Unit(ill_id),
        })
        .expect_any_rejected();
    assert!(s.view(rad).has_item(ItemId::BOOTS));

    // Drop Boots on ground: illusion cannot Take it.
    s.hero(rad)
        .try_order(Order::Put {
            slot: boots_slot,
            target: Target::Pos(ARENA_WEST + Vec2::from_ints(50, 0)),
        })
        .expect_accepted();
    s.wait_until(secs(2.0), "Boots on ground", |s| {
        loot_id_for(s, rad, ItemId::BOOTS).is_some()
    });
    let ground_boots = loot_id_for(&s, rad, ItemId::BOOTS).expect("ground Boots");
    s.unit(ill)
        .try_order(Order::Take {
            target: Target::Unit(ground_boots),
        })
        .expect_any_rejected();
    assert!(
        loot_id_for(&s, rad, ItemId::BOOTS).is_some(),
        "real item remains on ground"
    );
}

#[test]
fn block_of_cheese_regenerates_one_hundred_barrier_per_second() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    fn damage_savory_shield() -> (TestServer, SeatHandle, u32) {
        let (mut s, [axe, sven]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::AXE)
                    .at(ARENA_WEST)
                    .item("item_royale_with_cheese"),
                SeatSpec::dire(HeroId::SVEN)
                    .at(ARENA_EAST)
                    .item("item_dagon"),
            ])
            .build();
        let cap = |srv: &TestServer| {
            srv.view(axe)
                .effect(EffectId::ROYALE_WITH_CHEESE_SHIELD)
                .and_then(|e| e.stacks)
                .expect("Savory Shield capacity")
        };
        s.hero(axe)
            .use_item("item_royale_with_cheese")
            .until_effect(axe, EffectId::ROYALE_WITH_CHEESE_SHIELD);
        assert_eq!(cap(&s), 500);
        let hp = s.view(axe).hp;
        s.hero(sven).use_item_on("item_dagon", axe);
        s.wait_until(secs(1.0), "barrier absorbed Dagon", |srv| cap(srv) < 500);
        assert_eq!(s.view(axe).hp, hp);
        let c = cap(&s);
        (s, axe, c)
    }

    let (mut s, axe, mut before) = damage_savory_shield();
    let cap = |srv: &TestServer| {
        srv.view(axe)
            .effect(EffectId::ROYALE_WITH_CHEESE_SHIELD)
            .and_then(|e| e.stacks)
            .unwrap()
    };
    s.wait_until(secs(6.2), "Savory Shield starts recharging", |srv| {
        cap(srv) > before
    });
    before = cap(&s);
    assert!(before < 400);
    s.advance(secs(1.0));
    assert_eq!(cap(&s) - before, 100);
}

#[test]
fn block_of_cheese_waits_to_recharge_after_an_absorbed_enemy_hit() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    fn damage_savory_shield() -> (TestServer, SeatHandle, u32) {
        let (mut s, [axe, sven]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::AXE)
                    .at(ARENA_WEST)
                    .item("item_royale_with_cheese"),
                SeatSpec::dire(HeroId::SVEN)
                    .at(ARENA_EAST)
                    .item("item_dagon"),
            ])
            .build();
        let cap = |srv: &TestServer| {
            srv.view(axe)
                .effect(EffectId::ROYALE_WITH_CHEESE_SHIELD)
                .and_then(|e| e.stacks)
                .expect("Savory Shield capacity")
        };
        s.hero(axe)
            .use_item("item_royale_with_cheese")
            .until_effect(axe, EffectId::ROYALE_WITH_CHEESE_SHIELD);
        assert_eq!(cap(&s), 500);
        let hp = s.view(axe).hp;
        s.hero(sven).use_item_on("item_dagon", axe);
        s.wait_until(secs(1.0), "barrier absorbed Dagon", |srv| cap(srv) < 500);
        assert_eq!(s.view(axe).hp, hp);
        let c = cap(&s);
        (s, axe, c)
    }

    let (mut s, axe, before) = damage_savory_shield();
    s.advance(secs(1.0));
    let after = s
        .view(axe)
        .effect(EffectId::ROYALE_WITH_CHEESE_SHIELD)
        .and_then(|e| e.stacks)
        .unwrap();
    assert_eq!(after, before);
}

/// I6-B9 (M11): `item_royale_with_cheese` (Block of Cheese) grants a `500` all-damage barrier
/// for 5 minutes.
#[test]
fn royale_with_cheese_grants_500_damage_barrier() {
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .item(ItemId::ROYALE_WITH_CHEESE),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(37)
    .build();

    s.hero(sven)
        .use_item(ItemId::ROYALE_WITH_CHEESE)
        .until_cast();
    let hp_before = s.view(sven).hp;
    s.deal_damage(sven, sven, 300, DamageKind::Pure);
    assert_eq!(
        s.view(sven).hp,
        hp_before,
        "Dota 7.42a: Block of Cheese 500 Savory Shield must absorb 300 Pure damage completely"
    );
}
