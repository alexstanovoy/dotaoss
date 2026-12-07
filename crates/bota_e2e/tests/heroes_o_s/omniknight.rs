//! Omniknight (`npc_dota_hero_omniknight`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, DraftedKit, EffectId as Ef, HeroId, Inflictor,
    ItemId, SlotId, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, assert_duration_approx, ms, secs,
};

const FOE_150: Vec2 = Vec2::from_ints(8150, 5000);
const FOE_180: Vec2 = Vec2::from_ints(8180, 5000);
const FOE_250: Vec2 = Vec2::from_ints(8250, 5000);
const FOE_300: Vec2 = Vec2::from_ints(8300, 5000);

fn self_heal_with_and_without_locket(hero: HeroId, ability: Ab, shard: bool) -> [i32; 2] {
    [false, true].map(|locket| {
        let mut spec = SeatSpec::radiant(hero).at(ARENA_WEST).learn(ability, 1);
        if shard {
            spec = spec.shard();
        }
        if locket {
            spec = spec.item(ItemId::HOLY_LOCKET);
        }
        let (mut s, [caster, _foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                spec,
                SeatSpec::dire(HeroId::PUDGE).at(Vec2::from_ints(9500, 5000)),
            ])
            .build();
        s.hero(caster).set_pools(20, 100);
        let mark = s.checkpoint();
        s.hero(caster).cast_on(ability, caster).until_cast();
        s.advance(ms(500));
        s.healed_on(caster, caster, mark)
    })
}

#[test]
fn holy_locket_amplifies_direct_spell_heals_by_ten_percent() {
    let purification =
        self_heal_with_and_without_locket(HeroId::OMNIKNIGHT, Ab::PURIFICATION, false);
    assert_eq!(purification, [90, 99]);

    // Snapfire Firesnap Cookie heals only with Aghanim's Shard.
    let cookie = self_heal_with_and_without_locket(HeroId::SNAPFIRE, Ab::FIRESNAP_COOKIE, true);
    assert!(cookie[0] > 0);
    assert_eq!(cookie[1], cookie[0] + cookie[0] / 10);
}

#[test]
fn omniknight_l1_stats_match_742_replays() {
    let (mut s, [omni, foe]) = TestServer::arena_duel(HeroId::OMNIKNIGHT, HeroId::PUDGE);
    let st = s.view(omni);
    assert_eq!(st.attributes.strength.to_int(), 22);
    assert_eq!(st.attributes.agility.to_int(), 15);
    assert_eq!(st.attributes.intelligence.to_int(), 18);
    assert_eq!(st.move_speed.to_int(), 310);
    assert_eq!(st.max_hp, 640);
    assert_eq!(st.max_mana, 291);
    // Degen Aura is active at level 1 as an innate.
    s.wait_for_effect(foe, Ef::DEGEN_AURA_EFFECT, secs(1.0));
}

#[test]
fn purification_friendly_only_bkb_pure_damage_shard_recast_and_talents() {
    let (mut s, [omni, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::PURIFICATION, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_180)
                .level(10)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    s.hero(foe).use_item("item_black_king_bar").until_cast();

    // Friendly-only check: casting Purification on an enemy must fail.
    s.hero(omni)
        .try_cast_on(Ab::PURIFICATION, foe)
        .expect_any_rejected();

    // Base L4 cooldown is 12s; L20L talent reduces cooldown to 9s.
    s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
    assert_duration_approx(
        s.view(omni).ability_cooldown_remaining(Ab::PURIFICATION),
        secs(12.0),
        ms(100),
        "base L4 Purification cooldown",
    );
    s.hero(omni)
        .refresh()
        .talent("special_bonus_unique_omniknight_6")
        .talent("special_bonus_unique_omniknight_1");

    // Hurt Omniknight so heal is observable; wait out previous Shard recast first.
    s.advance(secs(3.5));
    s.hero(omni).set_pools(40, 100);
    let self_hp_before = s.view(omni).hp;
    s.hero(foe)
        .refresh()
        .use_item("item_black_king_bar")
        .until_cast();
    let mark = s.checkpoint();
    s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
    assert_duration_approx(
        s.view(omni).ability_cooldown_remaining(Ab::PURIFICATION),
        secs(9.0),
        ms(100),
        "L20L Purification cooldown",
    );

    let healed = s.view(omni).hp - self_hp_before;
    let pure_dmg = s
        .events_for(omni)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::PURIFICATION))
        .kind(DamageKind::Pure)
        .total();
    assert!(
        healed >= 450,
        "Purification L4 + L25R must heal ~460, got {healed}"
    );
    assert!(
        pure_dmg >= 450,
        "Purification Pure AoE damage must pierce BKB and deal ~460, got {pure_dmg}"
    );

    // Shard recast fires after 3.0s at 65% effectiveness (~299 Pure damage).
    let recast_mark = s.checkpoint();
    s.wait_until(secs(3.5), "Shard Purification recast hits foe", |s| {
        s.events_for(omni)
            .since(recast_mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::PURIFICATION))
            .any()
    });
    let recast_dmg = s
        .events_for(omni)
        .since(recast_mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::PURIFICATION))
        .total();
    assert!(
        recast_dmg >= 290,
        "Shard Purification recast must deal 65% Pure damage (~299), got {recast_dmg}"
    );
}

#[test]
fn repel_friendly_only_no_basic_dispel_debuff_immunity_and_l10r_range() {
    let (mut s, [omni, ally, lina]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::REPEL, 4),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(850, 0)),
            SeatSpec::dire(HeroId::LINA)
                .at(FOE_300)
                .level(7)
                .learn(Ab::DRAGON_SLAVE, 4),
        ])
        .build();

    // Friendly-only: casting Repel on an enemy must fail.
    s.hero(omni)
        .try_cast_on(Ab::REPEL, lina)
        .expect_any_rejected();

    // L10R talent adds +200 cast range (700 -> 900): rooted Omni cannot reach ally at 850u until talent.
    s.hero(omni).control(omni, ControlKind::Root, secs(10.0));
    let _ = s.hero(omni).cast_on(Ab::REPEL, ally);
    s.advance(ms(500));
    assert!(
        !s.view(ally).has_effect(Ef::OMNIKNIGHT_MARTYR),
        "base 700u Repel must not reach rooted target at 850u"
    );
    s.hero(omni)
        .stop()
        .talent("special_bonus_unique_omniknight_2")
        .cast_on(Ab::REPEL, ally)
        .until_cast();
    assert!(
        s.view(ally).has_effect(Ef::OMNIKNIGHT_MARTYR),
        "L10R +200 cast range (900u) must allow Repel on ally at 850u"
    );

    // Apply Lina's Slow Burn basic-dispellable debuff before self Repel.
    s.hero(omni).refresh();
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, omni).until_hit();
    s.wait_for_effect(omni, Ef::LINA_SLOW_BURN, secs(1.0));

    let mr_before = s.view(omni).magic_resist_bp();
    s.hero(omni).cast_on(Ab::REPEL, omni).until_cast();

    assert!(
        s.view(omni).has_effect(Ef::LINA_SLOW_BURN),
        "7.42a: Repel must NOT Basic Dispel existing debuffs"
    );
    assert!(s.view(omni).has_effect(Ef::OMNIKNIGHT_MARTYR));
    assert!(
        s.view(omni).is_debuff_immune(),
        "Repel must grant Debuff Immunity"
    );
    assert!(
        s.view(omni).magic_resist_bp() > mr_before,
        "Repel must grant +60% Magic Resistance"
    );
}

#[test]
fn hammer_of_purity_pure_damage_slow_heal_break_and_talents() {
    let (mut s, [omni, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::HAMMER_OF_PURITY, 4)
                .talent("special_bonus_attack_base_damage_30")
                .talent("special_bonus_unique_omniknight_3")
                .talent("special_bonus_unique_omniknight_4"),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_150).level(15),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    s.hero(omni).set_pools(50, 100);

    let mark = s.checkpoint();
    s.hero(omni).cast_on(Ab::HAMMER_OF_PURITY, foe).until_hit();
    assert_duration_approx(
        s.view(omni)
            .ability_cooldown_remaining(Ab::HAMMER_OF_PURITY),
        secs(3.5),
        ms(150),
        "L15R Hammer of Purity cooldown (4.0s -> 3.5s)",
    );

    let total_dmg = s.events_for(omni).since(mark).damaged(foe).total();
    let pure_dmg = s
        .events_for(omni)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::HAMMER_OF_PURITY))
        .kind(DamageKind::Pure)
        .total();
    assert!(
        total_dmg >= 200,
        "Hammer must deal attack + Pure damage, got {total_dmg}"
    );
    assert!(
        pure_dmg >= 150,
        "Hammer Pure damage must include L25L +75% base dmg, got {pure_dmg}"
    );
    assert!(s.view(foe).has_effect(Ef::HAMMER_OF_PURITY_SLOW));
    assert!(s.view(omni).has_effect(Ef::HAMMER_OF_PURITY_HEAL));

    // Wait for all 4 periodic heal pulses over 4 seconds.
    s.wait_for_effect_end(omni, Ef::HAMMER_OF_PURITY_HEAL, secs(5.0));
    let total_healed = s.healed_on_by(omni, omni, Inflictor::Ability(Ab::HAMMER_OF_PURITY), mark);
    assert!(
        total_healed > 0,
        "Hammer of Purity must heal over 4s (healed={total_healed})"
    );

    // Break suppresses Hammer of Purity manual cast and auto-cast without spending cooldown.
    s.hero(omni).refresh().toggle_auto(Ab::HAMMER_OF_PURITY);
    s.apply_pure_break(omni);
    let break_mark = s.checkpoint();
    let _ = s.hero(omni).try_cast_on(Ab::HAMMER_OF_PURITY, foe);
    s.advance(secs(0.8));
    assert!(
        s.view(omni).ability_ready(Ab::HAMMER_OF_PURITY),
        "Broken Hammer of Purity cast must not consume cooldown"
    );
    s.events_for(omni)
        .since(break_mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::HAMMER_OF_PURITY))
        .assert_none();
    let auto_mark = s.checkpoint();
    s.hero(omni).attack(foe).until_hit();
    s.events_for(omni)
        .since(auto_mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::HAMMER_OF_PURITY))
        .assert_none();
}

#[test]
fn degen_aura_slow_radius_l20r_talent_and_break() {
    let (mut s, [omni, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(20),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_250),
        ])
        .build();
    s.hero(omni).control(omni, ControlKind::Disarm, secs(15.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    s.wait_for_effect(foe, Ef::DEGEN_AURA_EFFECT, secs(1.0));
    let slowed_ms = s.view(foe).move_speed;

    // Move foe to 420u (outside 325u base radius, inside 475u with L20R talent).
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(420, 0));
    s.wait_for_effect_end(foe, Ef::DEGEN_AURA_EFFECT, secs(2.0));
    assert!(
        s.view(foe).move_speed > slowed_ms,
        "Degen Aura must slow enemy when in radius"
    );

    // Learn L20R (+150 Degen Aura radius -> 475u) -> foe at 420u is slowed again.
    s.hero(omni)
        .talent("special_bonus_unique_omniknight_degen_aura_radius");
    s.wait_for_effect(foe, Ef::DEGEN_AURA_EFFECT, secs(1.0));

    // Break suppresses Degen Aura.
    s.apply_pure_break(omni);
    s.wait_for_effect_end(foe, Ef::DEGEN_AURA_EFFECT, secs(2.0));
}

#[test]
fn guardian_angel_physical_immunity_in_world_scepter_global_and_l15l_cooldown() {
    let (mut s, [omni, far_ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::PURIFICATION, 4)
                .learn(Ab::GUARDIAN_ANGEL, 3),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_300),
        ])
        .build();
    s.hero(omni).control(omni, ControlKind::Disarm, secs(15.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    // Cast Guardian Angel: 80s base CD, applies nearby (not 2000u away), never sets OUT_OF_GAME.
    s.hero(omni).cast(Ab::GUARDIAN_ANGEL).until_cast();
    assert_duration_approx(
        s.view(omni).ability_cooldown_remaining(Ab::GUARDIAN_ANGEL),
        secs(80.0),
        ms(150),
        "L3 Guardian Angel base cooldown",
    );
    assert!(s.view(omni).has_effect(Ef::GUARDIAN_ANGEL));
    assert!(!s.view(omni).is_out_of_game());
    assert!(
        !s.view(far_ally).has_effect(Ef::GUARDIAN_ANGEL),
        "Without Scepter, Guardian Angel must not reach 2000u away"
    );

    // Physical damage is blocked (0), Magical damage still lands.
    let hp_before_phys = s.view(omni).hp;
    s.hero(foe).damage_on(omni, 200, DamageKind::Physical);
    assert_eq!(
        s.view(omni).hp,
        hp_before_phys,
        "Guardian Angel blocks Physical damage"
    );
    s.hero(foe).damage_on(omni, 200, DamageKind::Magical);
    assert!(
        s.view(omni).hp < hp_before_phys,
        "Guardian Angel does not block Magical damage"
    );

    // L15L talent reduces CD from 80s to 60s; Scepter extends globally + +50% heal amp.
    s.hero(omni)
        .scepter()
        .talent("special_bonus_unique_omniknight_7")
        .refresh();
    s.hero(omni).set_pools(40, 100);
    s.hero(omni).cast(Ab::GUARDIAN_ANGEL).until_cast();
    assert_duration_approx(
        s.view(omni).ability_cooldown_remaining(Ab::GUARDIAN_ANGEL),
        secs(60.0),
        ms(150),
        "L15L Guardian Angel cooldown",
    );
    s.wait_for_effect(far_ally, Ef::GUARDIAN_ANGEL, secs(1.0));
    assert!(!s.view(far_ally).is_out_of_game());

    // Verify Scepter +50% heal amplification on Purification (300 base -> 450 under Scepter GA).
    let heal_mark = s.checkpoint();
    s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
    let healed = s.healed_on(omni, omni, heal_mark);
    assert!(
        healed >= 440,
        "Scepter Guardian Angel must grant +50% heal amp (300 -> 450), got {healed}"
    );
}

#[test]
fn resetting_omniknight_clears_pending_shard_purification() {
    let (mut s, [omni, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::PURIFICATION, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_180),
        ])
        .build();

    s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
    s.hero(omni).reset_hero();
    let mark = s.checkpoint();
    s.advance(secs(4.0));
    s.events_for(foe)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::PURIFICATION))
        .assert_none();
}

#[test]
fn omniknight_learn_and_cast_guardian_angel_via_wire_orders() {
    let (mut s, [omni, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(6),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_300),
        ])
        .build();

    s.hero(omni).learn_ability_order(Ab::GUARDIAN_ANGEL);
    assert_eq!(s.view(omni).ability_level(Ab::GUARDIAN_ANGEL), Some(1));
    s.hero(omni).cast(Ab::GUARDIAN_ANGEL).until_cast();
    assert!(s.view(omni).has_effect(Ef::GUARDIAN_ANGEL));
}

#[test]
fn hammer_of_purity_misses_on_evasion_scales_only_white_damage_and_universal_draft() {
    // 1. 100% evasion (Windranger Windrun) prevents Hammer Pure damage, slow, and heal.
    let (mut s, [omni, wr]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::HAMMER_OF_PURITY, 4),
            SeatSpec::dire(HeroId::WINDRUNNER)
                .at(FOE_150)
                .level(7)
                .learn(Ab::WINDRUN, 4),
        ])
        .build();
    s.hero(wr).control(wr, ControlKind::Disarm, secs(6.0));
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let mark = s.checkpoint();
    let _ = s.hero(omni).cast_on(Ab::HAMMER_OF_PURITY, wr);
    s.advance(secs(1.0));
    s.events_for(omni)
        .since(mark)
        .damaged(wr)
        .by(Inflictor::Ability(Ab::HAMMER_OF_PURITY))
        .assert_none();
    assert!(!s.view(wr).has_effect(Ef::HAMMER_OF_PURITY_SLOW));
    assert!(!s.view(omni).has_effect(Ef::HAMMER_OF_PURITY_HEAL));

    // 2. Green bonus damage (Divine Rapier +350 green) must NOT increase Hammer Pure damage.
    let pure_with_rapier = |rapier: bool| {
        let mut spec = SeatSpec::radiant(HeroId::OMNIKNIGHT)
            .at(ARENA_WEST)
            .level(10)
            .learn(Ab::HAMMER_OF_PURITY, 4);
        if rapier {
            spec = spec.item(ItemId::RAPIER);
        }
        let (mut s2, [o, f]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([spec, SeatSpec::dire(HeroId::PUDGE).at(FOE_150).level(15)])
            .build();
        s2.hero(f).control(f, ControlKind::Disarm, secs(5.0));
        let m = s2.checkpoint();
        s2.hero(o).cast_on(Ab::HAMMER_OF_PURITY, f).until_hit();
        s2.events_for(o)
            .since(m)
            .damaged(f)
            .by(Inflictor::Ability(Ab::HAMMER_OF_PURITY))
            .kind(DamageKind::Pure)
            .total()
    };
    let base_pure = pure_with_rapier(false);
    let rapier_pure = pure_with_rapier(true);
    assert_eq!(
        base_pure, rapier_pure,
        "Hammer of Purity must scale only off white base damage (not Rapier green damage)"
    );

    // 3. Universal hero (Dazzle) drafting Hammer of Purity pays universal attribute white damage.
    let (mut s3, [dazzle, foe3]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::PURIFICATION, Ab::REPEL, Ab::HAMMER_OF_PURITY],
                Ab::GUARDIAN_ANGEL,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .learn(Ab::HAMMER_OF_PURITY, 1),
            SeatSpec::dire(HeroId::LION).at(FOE_150),
        ])
        .build();
    assert_eq!(s3.view(dazzle).primary, None);
    let white = s3.view(dazzle).attack_damage_min;
    let m3 = s3.checkpoint();
    s3.hero(dazzle)
        .cast_on(Ab::HAMMER_OF_PURITY, foe3)
        .until_hit();
    let dealt = s3
        .events_for(dazzle)
        .since(m3)
        .damaged(foe3)
        .by(Inflictor::Ability(Ab::HAMMER_OF_PURITY))
        .kind(DamageKind::Pure)
        .total();
    // Rank 1 Hammer KV: bonus_damage + base_damage% of white damage (universal hero attributes included).
    let hammer = bota_core::heroes::omniknight::data::OMNIKNIGHT_HAMMER_OF_PURITY_V;
    let expected = hammer.bonus_damage.at(0).int() + white * hammer.base_damage.at(0).int() / 100;
    assert!(
        (dealt - expected).abs() <= 2,
        "Universal hero drafted Hammer Pure damage={dealt}, expected ~{expected} (white={white})"
    );
}

#[test]
fn hammer_of_purity_healing_includes_the_physical_attack_against_a_hero() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [omni, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .learn(AbilityId::HAMMER_OF_PURITY, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(180, 0)),
        ])
        .build();
    s.hero(omni).set_pools(20, 100);
    s.disarm_all(&[axe], secs(6.0));
    assert_eq!(
        (
            s.view(omni).attack_damage_min,
            s.view(omni).attack_damage_max
        ),
        (53, 63)
    );
    let axe_armor = s.view(axe).armor;

    let mark = s.checkpoint();
    s.hero(omni)
        .cast_on(AbilityId::HAMMER_OF_PURITY, axe)
        .until_cast_within(secs(1.0));
    s.advance(secs(4.5));

    let omni_id = s.view(omni).id;
    let axe_id = s.entity_of(omni, axe).unwrap();
    let hammer = Some(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY));
    let impact_time = s
        .events_for(omni)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::HAMMER_OF_PURITY)
        .first_time()
        .expect("Hammer pure damage landed");
    let phys_report: i32 = s
        .events_for(omni)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                kind: DamageKind::Physical,
                inflictor: None,
                ..
            } if src == omni_id && target == axe_id && e.time == impact_time => Some(amount),
            _ => None,
        })
        .sum();
    let pure_report = s
        .events_for(omni)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::HAMMER_OF_PURITY)
        .total();
    let heals: Vec<i32> = s
        .events_for(omni)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                inflictor,
                ..
            } if target == omni_id && inflictor == hammer => Some(amount),
            _ => None,
        })
        .collect();
    assert!(phys_report > 0 && pure_report > 0);
    let pure_only_pulse = (30 + 53 * 25 / 100) * 40 / 400;
    let valid_pulses: Vec<i32> = (53..=63)
        .filter(|&roll| {
            let mit = bota_core::mitigate(roll, DamageKind::Physical, axe_armor, 0);
            (mit - phys_report).abs() <= 1 || (mit - (phys_report - 1)).abs() <= 1
        })
        .map(|roll| ((30 + 53 * 25 / 100) + roll) * 40 / 400)
        .collect();
    assert_eq!(
        heals.len(),
        4,
        "Hammer of Purity heals in 4 pulses: {heals:?}"
    );
    assert!(heals.iter().all(|&h| h == heals[0] && h > pure_only_pulse));
    assert!(
        valid_pulses.contains(&heals[0]),
        "each heal pulse {} must match (pure + physical roll) * 40% / 4 in {:?}",
        heals[0],
        valid_pulses
    );
}

/// S09-15: Omniknight Hammer of Purity deals flat bonus pure damage + base attack damage percent.
#[test]
fn omniknight_hammer_of_purity_flat_vs_base_damage_percent() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::TalentSlot;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [omni, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::HAMMER_OF_PURITY, 4)
                .talent(TalentSlot(6)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));
    s.hero(omni).hold();

    // With zero bonus-damage items, attack_damage_min equals base_attack_damage.
    let base_dmg = s.view(omni).attack_damage_min;
    let mark = s.checkpoint();
    s.hero(omni)
        .cast_on(AbilityId::HAMMER_OF_PURITY, axe)
        .until_cast();
    s.wait_until(secs(2.0), "Hammer of Purity Pure damage lands", |s| {
        s.events_for(omni)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY))
            .kind(DamageKind::Pure)
            .any()
    });
    let actual_pure = s
        .events_for(omni)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY))
        .kind(DamageKind::Pure)
        .amounts()[0];
    // L4 KV: 85 flat + (90 + 75 L25 talent) = 165% of base attack damage.
    let expected_pure = 85 + (base_dmg * 165) / 100;
    assert_eq!(
        actual_pure, expected_pure,
        "Hammer of Purity L4 + L25 (base_dmg={base_dmg}) expected {expected_pure} Pure, got {actual_pure}"
    );
}
