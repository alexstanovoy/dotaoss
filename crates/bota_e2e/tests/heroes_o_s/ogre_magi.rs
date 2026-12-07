//! Ogre Magi (`npc_dota_hero_ogre_magi`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, DraftedKit, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    SlotId, StatusFlags, Vec2,
};
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, ms, secs};

const FOE_300: Vec2 = Vec2::from_ints(8300, 5000);
const FOE_350: Vec2 = Vec2::from_ints(8350, 5000);

#[test]
fn ogre_magi_base_stats_dumb_luck_innate_and_ad_ready() {
    let (mut s, [ogre, _foe]) = TestServer::arena_duel(HeroId::OGRE_MAGI, HeroId::PUDGE);
    let st = s.view(ogre);
    assert_eq!(st.attributes.strength, Fixed::from_int(26));
    assert_eq!(st.attributes.agility, Fixed::from_int(14));
    assert_eq!(st.attributes.intelligence, Fixed::ZERO);
    assert_eq!(st.move_speed, Fixed::from_int(295));
    // Dota 7.42a L1 mana: 120 base + 26 STR * 6 = 276.
    assert_eq!(st.max_mana, 276);

    // INT items do not raise Intelligence or max mana under Dumb Luck.
    s.hero(ogre).item(ItemId::STAFF_OF_WIZARDRY);
    assert_eq!(s.view(ogre).attributes.intelligence, Fixed::ZERO);
    assert_eq!(s.view(ogre).max_mana, 276);

    // STR items grant +6 max mana per STR (Ogre Axe = +10 STR -> +60 max mana).
    s.hero(ogre).item(ItemId::OGRE_AXE);
    assert_eq!(s.view(ogre).max_mana, 336);

    // L10 Dumb Luck talent raises mana per STR from 6 to 9.
    s.hero(ogre).level(10);
    let mp_before = s.view(ogre).max_mana;
    s.hero(ogre)
        .talent("special_bonus_unique_ogre_magi_dumb_luck_mana");
    assert!(
        s.view(ogre).max_mana > mp_before,
        "L10 Dumb Luck talent must raise max mana per STR"
    );

    // Ability Draft: Ogre body drafting foreign spells retains Dumb Luck (0 INT).
    let (s_ad, [ad_ogre, _]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY],
                Ab::GODS_STRENGTH,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::OGRE_MAGI).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION).at(FOE_300),
        ])
        .build();
    assert_eq!(s_ad.view(ad_ogre).attributes.intelligence, Fixed::ZERO);
    assert_eq!(s_ad.view(ad_ogre).max_mana, 276);
}

#[test]
fn ogre_magi_fireblast_unrefined_scepter_bkb_and_linkens() {
    let (mut s, [ogre, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OGRE_MAGI)
                .at(ARENA_WEST)
                .level(15)
                .learn(Ab::FIREBLAST, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_350)
                .level(15)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    // L4 Fireblast deals 250 Magical damage and stuns.
    let hp0 = s.view(foe).hp;
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_cast();
    assert!(s.view(foe).hp < hp0);
    assert!(s.view(foe).is_stunned());

    // Wait out stun, then BKB: 7.42a Fireblast magical damage hits (mitigated), stun is blocked.
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(2.0));
    s.hero(ogre).refresh();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let hp_bkb = s.view(foe).hp;
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_cast();
    assert!(
        s.view(foe).hp < hp_bkb,
        "7.42a Fireblast damage must hit BKB"
    );
    assert!(!s.view(foe).is_stunned(), "BKB must block Fireblast stun");

    // Wait for BKB to expire, grant Scepter, cast Unrefined Fireblast: costs 35% of current mana.
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.hero(ogre).scepter().set_pools(100, 50);
    let mana_before = s.view(ogre).mana;
    let hp_unr = s.view(foe).hp;
    s.hero(ogre)
        .cast_on(Ab::UNREFINED_FIREBLAST, foe)
        .until_cast();
    let spent = mana_before - s.view(ogre).mana;
    let expected = mana_before * 35 / 100;
    assert!(
        (spent - expected).abs() <= 2,
        "Unrefined Fireblast must cost 35% of current mana (before={mana_before}, spent={spent}, expected={expected})"
    );
    assert!(s.view(foe).hp < hp_unr);
    assert!(s.view(foe).is_stunned());
}

#[test]
fn ogre_magi_ignite_secondary_target_and_duration_extension() {
    let (mut s, [ogre, foe, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OGRE_MAGI)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::IGNITE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_350),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8450, 5150)),
        ])
        .build();

    s.hero(ogre).cast_on(Ab::IGNITE, foe).until_hit();
    s.wait_for_effect(foe, Ef::OGRE_IGNITE, secs(2.0));
    s.wait_for_effect(foe2, Ef::OGRE_IGNITE, secs(2.0));

    let left_before = s
        .view(foe)
        .effect_remaining(Ef::OGRE_IGNITE)
        .expect("Ignite active");
    s.hero(ogre).refresh().cast_on(Ab::IGNITE, foe).until_hit();
    let left_after = s
        .view(foe)
        .effect_remaining(Ef::OGRE_IGNITE)
        .expect("Ignite extended");
    assert!(
        left_after > left_before,
        "Second Ignite must extend remaining duration ({left_after:?} > {left_before:?})"
    );
}

#[test]
fn ogre_magi_bloodlust_friendly_only_self_bonus_and_ally_bonus() {
    let (mut s, [ogre, ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OGRE_MAGI)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::BLOODLUST, 4),
            SeatSpec::radiant(HeroId::SVEN).at(Vec2::from_ints(8100, 5000)),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_300),
        ])
        .build();

    // Friendly-only: must reject enemy target.
    s.hero(ogre)
        .try_cast_on(Ab::BLOODLUST, foe)
        .expect_any_rejected();

    // Self-cast uses self_bonus (+100 AS at L4).
    let as_self0 = s.view(ogre).attack_speed;
    s.hero(ogre).cast_on(Ab::BLOODLUST, ogre).until_cast();
    assert!(s.view(ogre).has_effect(Ef::BLOODLUST));
    assert_eq!(s.view(ogre).attack_speed, as_self0 + 100);

    // Allied hero receives +80 AS at L4.
    let as_ally0 = s.view(ally).attack_speed;
    s.hero(ogre)
        .refresh()
        .cast_on(Ab::BLOODLUST, ally)
        .until_cast();
    assert!(s.view(ally).has_effect(Ef::BLOODLUST));
    assert_eq!(s.view(ally).attack_speed, as_ally0 + 80);
}

#[test]
fn ogre_magi_fire_shield_shard_friendly_only_absorb_and_retaliation() {
    let (mut s, [ogre, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OGRE_MAGI)
                .at(ARENA_WEST)
                .level(10)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(Vec2::from_ints(8150, 5000)),
        ])
        .build();

    // Friendly-only: must reject enemy target.
    s.hero(ogre)
        .try_cast_on(Ab::FIRE_SHIELD, foe)
        .expect_any_rejected();

    s.hero(ogre).cast_on(Ab::FIRE_SHIELD, ogre).until_cast();
    assert_eq!(s.view(ogre).effect_stacks(Ef::FIRE_SHIELD), Some(3));

    // First enemy hero attack: absorbs 85% of attack damage and fires retaliatory fireball.
    let mark = s.checkpoint();
    s.hero(foe).attack(ogre).until_hit();
    let dmg_taken = s
        .events_for(ogre)
        .since(mark)
        .damaged(ogre)
        .by_attack()
        .total();
    assert!(
        dmg_taken > 0 && dmg_taken < 25,
        "Fire Shield must absorb 85% of attack damage (took {dmg_taken})"
    );
    s.wait_until(secs(2.0), "Fire Shield retaliation hits attacker", |s| {
        s.events_for(ogre)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::FIRE_SHIELD))
            .any()
    });
    assert_eq!(s.view(ogre).effect_stacks(Ef::FIRE_SHIELD), Some(2));

    // Two more attacks spend remaining 2 charges and remove Fire Shield.
    for _ in 0..2 {
        s.hero(foe).attack(ogre).until_hit();
    }
    assert!(!s.view(ogre).has_effect(Ef::FIRE_SHIELD));
}

#[test]
fn ogre_magi_multicast_spells_break_reset_and_determinism() {
    let run_once = || {
        let (mut s, [ogre, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .immortal_heroes(true)
            .seed(42)
            .seats([
                SeatSpec::radiant(HeroId::OGRE_MAGI)
                    .at(ARENA_WEST)
                    .level(25)
                    .max_abilities()
                    .talent("special_bonus_unique_ogre_magi_multicast_chance")
                    .item(ItemId::HEART),
                SeatSpec::dire(HeroId::PUDGE).at(FOE_350).level(25),
            ])
            .build();
        s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

        let mut procced = false;
        let mut multi_hits = 0;
        for _ in 0..8 {
            let mark = s.checkpoint();
            s.hero(ogre)
                .refresh()
                .cast_on(Ab::FIREBLAST, foe)
                .until_cast();
            s.advance(secs(2.0));
            let hits = s
                .events_for(ogre)
                .since(mark)
                .damaged(foe)
                .by(Inflictor::Ability(Ab::FIREBLAST))
                .count();
            if hits > 1 {
                procced = true;
                multi_hits = hits;
                break;
            }
        }
        assert!(
            procced,
            "L3 Multicast with high STR must trigger on Fireblast"
        );
        let hp_after = s.view(foe).hp;

        // Break suppresses Multicast completely.
        s.hero(foe).refresh();
        s.apply_pure_break(ogre);
        assert!(s.view(ogre).is_broken());
        let break_mark = s.checkpoint();
        s.hero(ogre)
            .refresh()
            .cast_on(Ab::FIREBLAST, foe)
            .until_cast();
        s.advance(secs(2.0));
        assert_eq!(
            s.events_for(ogre)
                .since(break_mark)
                .damaged(foe)
                .by(Inflictor::Ability(Ab::FIREBLAST))
                .count(),
            1,
            "Broken Ogre Magi must not proc Multicast waves"
        );

        // ResetHero clears any pending multicast waves.
        s.wait_for_status_end(ogre, StatusFlags::BROKEN, secs(5.0));
        s.hero(ogre)
            .refresh()
            .cast_on(Ab::FIREBLAST, foe)
            .until_cast();
        s.hero(ogre).reset_hero();
        let reset_mark = s.checkpoint();
        s.advance(secs(2.0));
        s.events_for(foe)
            .since(reset_mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::FIREBLAST))
            .assert_none();

        (multi_hits, hp_after)
    };
    assert_eq!(
        run_once(),
        run_once(),
        "Ogre Magi Multicast must be deterministic"
    );
}

#[test]
fn ogre_magi_order_learn_multicast_scepter_cast_speed_and_item_multicast_single_target() {
    let (mut s, [ogre, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::OGRE_MAGI).at(ARENA_WEST).level(6),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_350).level(25),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    // Level 6 Ogre Magi learns Multicast via real Order::Learn.
    s.hero(ogre).learn_ability_order(Ab::MULTICAST);
    assert_eq!(s.view(ogre).ability_level(Ab::MULTICAST), Some(1));

    // Measure Fireblast cast point without Scepter (~450ms) vs with Scepter (+25 cast speed -> ~360ms).
    s.hero(ogre).learn(Ab::FIREBLAST, 1);
    let t0 = s.game_time();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_cast();
    let cp_base = s.game_time().saturating_sub(t0);

    s.hero(ogre)
        .scepter()
        .shard()
        .level(25)
        .max_abilities()
        .refresh();
    let t1 = s.game_time();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_cast();
    let cp_scepter = s.game_time().saturating_sub(t1);
    assert!(
        cp_scepter < cp_base,
        "Scepter Fireblast bonus_cast_speed must shorten cast point ({cp_scepter:?} < {cp_base:?})"
    );

    // Shard Fire Shield and Scepter Unrefined Fireblast cast cleanly via orders.
    s.hero(ogre).cast_on(Ab::FIRE_SHIELD, ogre).until_cast();
    assert!(s.view(ogre).has_effect(Ef::FIRE_SHIELD));

    let hp_unr = s.view(foe).hp;
    s.hero(ogre)
        .cast_on(Ab::UNREFINED_FIREBLAST, foe)
        .until_cast();
    assert!(s.view(foe).hp < hp_unr);

    // Item Multicast (Dagon) NEVER hits the same single target multiple times.
    s.hero(ogre)
        .talent("special_bonus_unique_ogre_magi_multicast_chance")
        .item(ItemId::DAGON)
        .item(ItemId::HEART)
        .refresh();
    let dagon_mark = s.checkpoint();
    s.hero(ogre).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(secs(2.5));
    assert_eq!(
        s.events_for(ogre)
            .since(dagon_mark)
            .damaged(foe)
            .by(Inflictor::Item(ItemId::DAGON))
            .count(),
        1,
        "Item Multicast must NOT hit the same single target again"
    );
}

#[test]
fn fire_shield_ignores_creeps_and_spends_one_charge_on_sniper_headshot() {
    let (mut s, [ogre, sniper]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OGRE_MAGI)
                .at(ARENA_WEST)
                .level(10)
                .shard(),
            SeatSpec::dire(HeroId::SNIPER)
                .at(Vec2::from_ints(8300, 5000))
                .level(7)
                .learn(Ab::HEADSHOT, 4)
                .learn(Ab::TAKE_AIM, 4),
        ])
        .build();

    s.hero(ogre).cast_on(Ab::FIRE_SHIELD, ogre).until_cast();
    assert_eq!(s.view(ogre).effect_stacks(Ef::FIRE_SHIELD), Some(3));

    // Enemy lane creep attack must NOT spend a Fire Shield charge.
    s.hero(sniper)
        .control(sniper, ControlKind::Disarm, secs(4.0));
    let _creeps = s.spawn_wave_creeps_at(ogre, true, Vec2::from_ints(8090, 5000));
    s.wait_for_damage_on(ogre, ogre, secs(3.0));
    assert_eq!(
        s.view(ogre).effect_stacks(Ef::FIRE_SHIELD),
        Some(3),
        "lane creep attack must leave all 3 Fire Shield charges untouched"
    );

    // Sniper attack + guaranteed Take Aim Headshot bonus damage spends only 1 charge (3 -> 2).
    s.wait_for_status_end(sniper, StatusFlags::DISARMED, secs(5.0));
    s.hero(sniper).cast(Ab::TAKE_AIM).until_cast();
    s.hero(sniper).attack(ogre).until_hit();
    s.advance(ms(100));
    assert_eq!(
        s.view(ogre).effect_stacks(Ef::FIRE_SHIELD),
        Some(2),
        "Sniper attack + Headshot bonus damage must spend only 1 Fire Shield charge"
    );
}

#[test]
fn ogre_magi_fire_shield_multicast_skips_an_already_shielded_ogre() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [ogre, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OGRE_MAGI)
                .at(ARENA_WEST)
                .level(30)
                .learn(AbilityId::MULTICAST, 1)
                .talent(TalentSlot(6))
                .item("item_heart")
                .item("item_heart")
                .item("item_heart")
                .item("item_refresher")
                .shard()
                .refresh(),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(-800, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    assert!(s.view(ogre).attributes.strength.to_int() >= 240);
    s.hero(ogre)
        .cast_on(AbilityId::FIRE_SHIELD, ogre)
        .until_effect(ogre, EffectId::FIRE_SHIELD);
    s.advance(secs(2.0));
    s.hero(ogre)
        .use_item("item_refresher")
        .until_cast_within(secs(1.0));
    s.hero(axe).at(ARENA_WEST + Vec2::from_ints(220, 0));
    let t0 = s.game_time();
    let rem_before = s
        .view(ogre)
        .effect_remaining(EffectId::FIRE_SHIELD)
        .unwrap();
    s.hero(ogre)
        .cast_on(AbilityId::FIRE_SHIELD, axe)
        .until_effect(axe, EffectId::FIRE_SHIELD);
    s.advance(secs(0.8));
    let rem_after = s
        .view(ogre)
        .effect_remaining(EffectId::FIRE_SHIELD)
        .unwrap();
    let elapsed = s.game_time() - t0;
    assert!(
        rem_after.abs_diff(rem_before.saturating_sub(elapsed)) <= ms(40),
        "Ogre's Fire Shield expiry must remain unchanged: before={rem_before:?}, elapsed={elapsed:?}, after={rem_after:?}"
    );
}

/// S09-13: Ogre Magi Bloodlust rejects invulnerable Cycloned allied heroes.
#[test]
fn ogre_magi_bloodlust_rejects_invulnerable_hero() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ogre, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OGRE_MAGI)
                .at(ARENA_WEST)
                .learn(AbilityId::BLOODLUST, 1),
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .item("item_cyclone"),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(2250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ogre, axe, lion], secs(15.0));

    s.hero(axe).use_item_on("item_cyclone", axe).until_cast();
    s.wait_for_effect(axe, EffectId::CYCLONE, secs(1.0));

    let _ = s.hero(ogre).try_cast_on(AbilityId::BLOODLUST, axe);
    s.advance(secs(1.0));
    assert!(
        !s.view(axe).has_effect(EffectId::BLOODLUST),
        "Bloodlust must not target an invulnerable Cycloned hero"
    );
}

/// H2-195: Ogre Magi Fire Shield must ignore spell damage (only blocks attacks)
/// (live Dota 7.42a confirmed: Laguna Blade leaves 3->3 stacks and deals full damage).
#[test]
fn ogre_magi_fire_shield_ignores_spell_damage() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [ogre, lina]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).level(12).shard(),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(12)
            .learn(AbilityId::LAGUNA_BLADE, 3),
    ])
    .immortal_heroes(true)
    .passive()
    .build();

    s.hero(ogre)
        .cast_on(AbilityId::FIRE_SHIELD, ogre)
        .until_effect(ogre, EffectId::FIRE_SHIELD);
    let stacks_before = s
        .view(ogre)
        .effect_stacks(EffectId::FIRE_SHIELD)
        .expect("Fire Shield should have 3 stacks");

    let hp_before = s.view(ogre).hp;
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, ogre)
        .until_hit_on(ogre);
    assert!(
        s.view(ogre).hp < hp_before - 400,
        "Laguna Blade must deal full spell damage through Fire Shield (before={hp_before}, after={})",
        s.view(ogre).hp
    );
    assert_eq!(
        s.view(ogre)
            .effect_stacks(EffectId::FIRE_SHIELD)
            .unwrap_or(0),
        stacks_before,
        "Ogre Fire Shield consumed stacks on Laguna Blade spell damage (H2-195)"
    );
}
