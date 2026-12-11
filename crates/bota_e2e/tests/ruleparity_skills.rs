//! Rules of complex abilities, checked with the same recorded assertions in both engines.

use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId as Item, Team, fixed,
};
use bota_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
fn skills_spirit_bear_starts_with_1500_health_and_310_speed() {
    let (mut s, [druid, _]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.observe(bear).max_hp.assert_eq(1500);
    s.observe(bear).max_mana.assert_eq(300);
    s.observe(bear)
        .move_speed
        .assert_near(fixed!(310), fixed!(0.001));
}

#[test]
fn skills_counterspell_reflects_fireblast_without_stunning_antimage() {
    let (mut s, [am, ogre]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .learn(Ab::COUNTERSPELL, 1)
            .passive(),
        Seat::dire(HeroId::OGRE_MAGI)
            .learn(Ab::FIREBLAST, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(ogre).cast_on(Ab::FIREBLAST, am).until_cast();
    s.advance(166.ms());
    s.observe(am).stunned.assert_false();
    s.observe(ogre).stunned.assert_true();
}

#[test]
fn skills_morph_copies_learned_basics_without_the_ultimate() {
    let (mut s, [morph, sven]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(6)
            .learn(Ab::MORPH, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .level(6)
            .learn(Ab::WARCRY, 1)
            .learn(Ab::GODS_STRENGTH, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    s.advance(166.ms());
    s.observe(morph).ability(Ab::WARCRY).level.assert_eq(1);
    s.observe(morph)
        .ability(Ab::GODS_STRENGTH)
        .level
        .assert_eq(0);
}

#[test]
fn skills_spell_steal_grants_the_last_cast_basic_at_the_donors_rank() {
    let (mut s, [rubick, sven]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .learn(Ab::WARCRY, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(sven).cast(Ab::WARCRY).until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, sven).until_cast();
    s.advance(500.ms());
    s.observe(rubick).ability(Ab::WARCRY).level.assert_eq(1);
}

#[test]
fn skills_infest_boosts_allied_movement_until_consume() {
    let (mut s, [naix, ally]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.hero(naix).cast_on(Ab::INFEST, ally).until_cast();
    s.advance(166.ms());
    s.observe(naix).invulnerable.assert_true();
    s.observe(ally)
        .move_speed
        .assert_near(fixed!(373.75), fixed!(0.001));
    s.hero(naix).cast(Ab::CONSUME);
    s.wait_status_end(naix, bota_proto::StatusFlags::INVULNERABLE);
    s.advance(166.ms());
    s.observe(naix).invulnerable.assert_false();
    s.observe(ally)
        .move_speed
        .assert_near(fixed!(325), fixed!(0.001));
}

#[test]
fn skills_stop_cancels_charge_of_darkness() {
    let (mut s, [breaker, target]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .learn(Ab::CHARGE_OF_DARKNESS, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(breaker)
        .cast_on(Ab::CHARGE_OF_DARKNESS, target)
        .until_cast();
    s.advance(166.ms());
    s.observe(breaker)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_true();
    s.hero(breaker).stop();
    s.advance(166.ms());
    s.observe(breaker)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_false();
}

#[test]
fn skills_tempest_double_uses_its_own_copied_black_king_bar() {
    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.observe(double)
        .item("item_black_king_bar")
        .has
        .assert_true();
    s.unit(double).use_item("item_black_king_bar").until_cast();
    s.advance(166.ms());
    s.observe(double).debuff_immune.assert_true();
    s.observe(arc).debuff_immune.assert_false();
}

#[test]
fn skills_culling_blade_executes_through_borrowed_time() {
    let (mut s, [axe, abaddon]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .passive(),
        Seat::dire(HeroId::ABADDON)
            .level(6)
            .learn(Ab::BORROWED_TIME, 1)
            .east(100)
            .passive(),
    ])
    .build();
    s.hero(abaddon).cast(Ab::BORROWED_TIME).until_cast();
    s.set_hp(abaddon, 100);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, abaddon).until_cast();
    s.advance(166.ms());
    s.observe(abaddon).alive.assert_false();
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_near(0.ms(), 0.ms());
}

#[test]
fn skills_holy_persuasion_converts_a_lane_creep_and_applies_its_modifier() {
    let (mut s, [chen, _]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .learn(Ab::HOLY_PERSUASION, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(chen, Team::Dire, arena_east(100));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, creep)
        .until_cast();
    s.advance(166.ms());
    s.observe(creep)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();
}

#[test]
fn skills_chronosphere_freezes_allies_and_exempts_enemy_faceless_void() {
    let (mut s, [void, ally, enemy_void]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(6)
            .learn(Ab::CHRONOSPHERE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(200).passive(),
        Seat::dire(HeroId::FACELESS_VOID).offset(200, 200).passive(),
    ])
    .build();
    s.hero(void)
        .cast_on(Ab::CHRONOSPHERE, arena_east(100))
        .until_cast();
    s.advance(166.ms());
    s.observe(ally).stunned.assert_true();
    s.observe(enemy_void).stunned.assert_false();
    s.observe(void).stunned.assert_false();
}

#[test]
fn skills_duel_mutes_both_and_taunts_only_the_challenged_target() {
    let (mut s, [legion, sven]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(6)
            .learn(Ab::DUEL, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.hero(legion).cast_on(Ab::DUEL, sven).until_cast();
    s.advance(166.ms());
    s.observe(legion).muted.assert_true();
    s.observe(sven).muted.assert_true();
    s.observe(legion).silenced.assert_false();
    s.observe(sven).silenced.assert_true();
    s.observe(sven).taunted.assert_true();
    s.observe(legion).taunted.assert_false();
}

#[test]
fn skills_a_meepo_clones_death_kills_the_main_body() {
    let (mut s, [meepo, sven]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(4)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    s.set_hp(clone, 100);
    s.deal_damage(sven, clone, 1000, DamageKind::Pure);
    s.observe(meepo).alive.assert_false();
}

#[test]
fn skills_false_promise_defers_lethal_damage_until_expiration() {
    let (mut s, [oracle, ally, sven]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(6)
            .learn(Ab::FALSE_PROMISE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(100).passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.set_hp(ally, 100);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.deal_damage(sven, ally, 1000, DamageKind::Pure);
    s.observe(ally).alive.assert_true();
    s.advance(8.s());
    s.observe(ally).alive.assert_false();
}

#[test]
fn skills_borrowed_time_strong_dispels_a_stun_and_expires() {
    let (mut s, [abaddon, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(6)
            .learn(Ab::BORROWED_TIME, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(abaddon).stun(abaddon, 3.s());
    s.hero(abaddon).cast(Ab::BORROWED_TIME).until_cast();
    s.observe(abaddon).stunned.assert_false();
    s.observe(abaddon)
        .has_effect(Ef::BORROWED_TIME)
        .assert_true();
    s.advance(5.s());
    s.observe(abaddon)
        .has_effect(Ef::BORROWED_TIME)
        .assert_false();
}

#[test]
fn skills_supernova_protects_phoenix_and_rebirths_after_six_seconds() {
    let (mut s, [phoenix, _]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    s.advance(166.ms());
    s.observe(phoenix).invulnerable.assert_true();
    s.observe(phoenix).muted.assert_true();
    s.advance(7.s());
    s.observe(phoenix).alive.assert_true();
    s.observe(phoenix).invulnerable.assert_false();
}

#[test]
fn skills_rearm_refreshes_laser_but_keeps_blink_on_cooldown() {
    let (mut s, [tinker, sven]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(6)
            .learn(Ab::LASER, 1)
            .learn(Ab::REARM, 1)
            .item(Item::BLINK_DAGGER)
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.hero(tinker).cast_on(Ab::LASER, sven).until_cast();
    s.hero(tinker)
        .use_item_on(Item::BLINK_DAGGER, arena_east(-200))
        .until_cast();
    s.hero(tinker).cast(Ab::REARM).until_cast();
    s.advance(3.s());
    s.observe(tinker)
        .ability(Ab::LASER)
        .cooldown
        .assert_near(0.ms(), 0.ms());
    s.observe(tinker)
        .item(Item::BLINK_DAGGER)
        .cooldown
        .assert_gt(0.ms());
}

#[test]
fn skills_battle_trance_prevents_death_only_during_the_buff() {
    let (mut s, [troll, sven]) = TestServer::arena([
        Seat::rad(HeroId::TROLL_WARLORD)
            .level(6)
            .learn(Ab::BATTLE_TRANCE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.set_hp(troll, 100);
    s.deal_damage(sven, troll, 1000, DamageKind::Pure);
    s.observe(troll).alive.assert_true();
    s.advance(8.s());
    s.set_hp(troll, 100);
    s.deal_damage(sven, troll, 1000, DamageKind::Pure);
    s.observe(troll).alive.assert_false();
}

#[test]
fn skills_bear_receives_a_scepter_and_starts_its_six_second_cooldown() {
    let (mut s, [druid, _]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(80)).hold();
    s.hero(druid)
        .item("item_ultimate_scepter")
        .put_item("item_ultimate_scepter", bear);
    s.advance(166.ms());
    s.observe(bear)
        .item("item_ultimate_scepter")
        .has
        .assert_true();
    s.observe(bear)
        .item("item_ultimate_scepter")
        .cooldown
        .assert_gt(0.ms());
    s.advance(7.s());
    s.observe(bear)
        .item("item_ultimate_scepter")
        .cooldown
        .assert_near(0.ms(), 0.ms());
}

#[test]
fn skills_bear_stored_spirit_is_invulnerable() {
    let (mut s, [druid, bane]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).passive(),
        Seat::dire(HeroId::BANE)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(80)).hold();
    s.hero(druid)
        .item("item_ultimate_scepter")
        .put_item("item_ultimate_scepter", bear);
    s.advance(7.s());
    s.set_hp(druid, 100);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, druid).until_cast();
    s.advance(166.ms());
    s.observe(druid).alive.assert_true();
    s.observe(druid).invulnerable.assert_true();
}

#[test]
fn skills_extra_counterspell_is_dispellable_as_its_data_defines() {
    let (mut s, [am, _]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .learn(Ab::COUNTERSPELL, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.observe(am).has_effect(Ef::COUNTERSPELL).assert_true();
    s.dispel(am, true, true);
    s.observe(am).has_effect(Ef::COUNTERSPELL).assert_false();
}

#[test]
fn skills_extra_counterspell_shard_illusion_attacks_and_expires() {
    let (mut s, [am, ogre]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .learn(Ab::COUNTERSPELL, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::OGRE_MAGI)
            .learn(Ab::FIREBLAST, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(ogre).cast_on(Ab::FIREBLAST, am).until_cast();
    s.advance(1.s());
    s.observe_damage(ogre).by_attack().assert_gt(0);
    s.advance(5.s());
    let expired = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(expired, ogre)
        .by_attack()
        .assert_eq(0);
}

#[test]
fn skills_extra_morph_ignores_lotus_reflection() {
    let (mut s, [morph, sven]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(7)
            .learn(Ab::MORPH, 1)
            .learn(Ab::WAVEFORM, 4)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .learn(Ab::WARCRY, 1)
            .item("item_lotus_orb")
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    s.advance(500.ms());
    s.observe(morph).ability(Ab::WARCRY).level.assert_eq(1);
    s.observe(sven).ability(Ab::WAVEFORM).level.assert_eq(0);
}

#[test]
fn skills_extra_counterspell_blocks_spell_steal_without_reflecting_it() {
    let (mut s, [rubick, am]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .learn(Ab::FADE_BOLT, 1)
            .passive(),
        Seat::dire(HeroId::ANTIMAGE)
            .learn(Ab::COUNTERSPELL, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(rubick).cast_on(Ab::FADE_BOLT, am).until_cast();
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, am).until_cast();
    s.advance(500.ms());
    s.observe(rubick)
        .ability(Ab::COUNTERSPELL)
        .level
        .assert_eq(0);
    s.observe(am).ability(Ab::FADE_BOLT).level.assert_eq(0);
    s.observe(rubick)
        .ability(Ab::SPELL_STEAL)
        .cooldown
        .assert_gt(0.ms());
}

#[test]
fn skills_extra_spell_steal_keeps_two_spells_only_with_scepter() {
    for has_scepter in [false, true] {
        let rubick_seat = Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive();
        let rubick_seat = if has_scepter {
            rubick_seat.scepter()
        } else {
            rubick_seat
        };
        let (mut s, [rubick, sven, victim]) = TestServer::arena([
            rubick_seat,
            Seat::dire(HeroId::SVEN)
                .level(2)
                .learn(Ab::WARCRY, 1)
                .learn(Ab::STORM_BOLT, 1)
                .east(300)
                .passive(),
            Seat::rad(HeroId::SVEN).east(600).passive(),
        ])
        .build();
        s.hero(sven).cast(Ab::WARCRY).until_cast();
        s.hero(rubick).cast_on(Ab::SPELL_STEAL, sven).until_cast();
        s.advance(500.ms());
        s.observe(rubick).ability(Ab::WARCRY).level.assert_eq(1);
        s.hero(rubick).refresh();
        s.hero(sven).cast_on(Ab::STORM_BOLT, victim).until_cast();
        s.hero(rubick).cast_on(Ab::SPELL_STEAL, sven).until_cast();
        s.advance(500.ms());
        s.observe(rubick).ability(Ab::STORM_BOLT).level.assert_eq(1);
        s.observe(rubick)
            .ability(Ab::WARCRY)
            .level
            .assert_eq(u8::from(has_scepter));
    }
}

#[test]
fn skills_extra_infest_survives_a_strong_buff_dispel() {
    let (mut s, [naix, ally]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.hero(naix).cast_on(Ab::INFEST, ally).until_cast();
    s.dispel(naix, true, true);
    s.observe(naix).invulnerable.assert_true();
    s.observe(ally)
        .move_speed
        .assert_near(fixed!(373.75), fixed!(0.001));
}

#[test]
fn skills_extra_scepter_infest_refuses_a_debuff_immune_enemy() {
    let (mut s, [naix, sven]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(100)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    let _ = s.hero(naix).try_cast_on(Ab::INFEST, sven);
    s.advance(500.ms());
    s.observe(naix)
        .ability(Ab::INFEST)
        .cooldown
        .assert_near(0.ms(), 0.ms());
    s.observe(naix).invulnerable.assert_false();
}

#[test]
fn skills_extra_tempest_double_copies_boots_but_not_bottle() {
    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .item("item_boots")
            .item("item_bottle")
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.observe(double).item("item_boots").has.assert_true();
    s.observe(double).item("item_bottle").has.assert_false();
}

#[test]
fn skills_extra_tempest_double_shard_grants_invisibility_and_haste() {
    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    // Invisibility Rune has a data-defined two-second fade.
    s.advance(3.s());
    s.observe(double).invisible.assert_true();
    s.observe(arc).invisible.assert_false();
    s.observe(double)
        .move_speed
        .assert_near(fixed!(550), fixed!(0.001));
}

#[test]
fn skills_extra_culling_blade_executes_through_battle_trance() {
    let (mut s, [axe, troll]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .passive(),
        Seat::dire(HeroId::TROLL_WARLORD)
            .level(6)
            .learn(Ab::BATTLE_TRANCE, 1)
            .east(100)
            .passive(),
    ])
    .build();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.set_hp(troll, 100);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, troll).until_cast();
    s.advance(166.ms());
    s.observe(troll).alive.assert_false();
}

#[test]
fn skills_extra_false_promise_accepts_a_debuff_immune_ally() {
    let (mut s, [oracle, ally]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(6)
            .learn(Ab::FALSE_PROMISE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN)
            .east(100)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.observe(ally)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_true();
    s.observe(ally).debuff_immune.assert_true();
}

#[test]
fn skills_extra_borrowed_time_survives_a_strong_buff_dispel() {
    let (mut s, [abaddon, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(6)
            .learn(Ab::BORROWED_TIME, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(abaddon).cast(Ab::BORROWED_TIME).until_cast();
    s.dispel(abaddon, true, true);
    s.observe(abaddon)
        .has_effect(Ef::BORROWED_TIME)
        .assert_true();
}

#[test]
fn skills_extra_battle_trance_survives_a_strong_buff_dispel() {
    let (mut s, [troll, _]) = TestServer::arena([
        Seat::rad(HeroId::TROLL_WARLORD)
            .level(6)
            .learn(Ab::BATTLE_TRANCE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.dispel(troll, true, true);
    s.observe(troll).has_effect(Ef::BATTLE_TRANCE).assert_true();
}

#[test]
fn skills_rules_scepter_infest_uses_a_four_second_enemy_host() {
    let (mut s, [naix, sven]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.hero(naix).cast_on(Ab::INFEST, sven).until_cast();
    s.advance(166.ms());
    s.observe(naix).invulnerable.assert_true();
    s.observe(sven).disarmed.assert_false();
    s.advance(5.s());
    s.observe(naix).invulnerable.assert_false();
}

#[test]
fn skills_rules_scepter_supernova_rebirths_an_allied_hero() {
    let (mut s, [phoenix, ally]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .scepter()
            .passive(),
        Seat::rad(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.hero(phoenix).cast_on(Ab::SUPERNOVA, ally).until_cast();
    s.advance(166.ms());
    s.observe(ally).invulnerable.assert_true();
    s.observe(ally).muted.assert_true();
    s.advance(7.s());
    s.observe(ally).alive.assert_true();
    s.observe(ally).invulnerable.assert_false();
}

#[test]
fn skills_rules_chronosphere_radius_talent_reaches_a_six_hundred_unit_target() {
    for with_talent in [false, true] {
        let seat = Seat::rad(HeroId::FACELESS_VOID)
            .level(25)
            .learn(Ab::CHRONOSPHERE, 1)
            .at(bota_proto::Vec2::from_ints(11248, 14948))
            .passive();
        let seat = if with_talent {
            seat.talent("special_bonus_unique_faceless_void_2")
        } else {
            seat
        };
        let (mut s, [void, sven]) = TestServer::arena([
            seat,
            Seat::dire(HeroId::SVEN)
                .at(bota_proto::Vec2::from_ints(11848, 14948))
                .passive(),
        ])
        .build();
        s.hero(void)
            .cast_on(Ab::CHRONOSPHERE, bota_proto::Vec2::from_ints(11248, 14948))
            .until_cast();
        s.advance(166.ms());
        if with_talent {
            s.observe(sven).stunned.assert_true();
        } else {
            s.observe(sven).stunned.assert_false();
        }
    }
}

#[test]
fn skills_rules_rearm_starts_cooldown_during_its_channel_and_stop_prevents_refresh() {
    let (mut s, [tinker, sven]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(6)
            .learn(Ab::LASER, 1)
            .learn(Ab::REARM, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.hero(tinker).cast_on(Ab::LASER, sven).until_cast();
    s.hero(tinker).cast(Ab::REARM).until_cast();
    s.advance(166.ms());
    s.observe(tinker)
        .ability(Ab::REARM)
        .cooldown
        .assert_gt(0.ms());
    s.observe(tinker).stunned.assert_false();
    s.hero(tinker).stop();
    s.advance(3.s());
    s.observe(tinker)
        .ability(Ab::LASER)
        .cooldown
        .assert_gt(0.ms());
}

#[test]
fn skills_rules_meepo_clones_share_dagon_cooldown_with_the_main() {
    let (mut s, [meepo, sven]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(4)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .item("item_dagon")
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    s.observe(clone).item("item_dagon").has.assert_true();
    s.unit(clone).use_item_on("item_dagon", sven).until_cast();
    s.advance(166.ms());
    s.observe(clone)
        .item("item_dagon")
        .cooldown
        .assert_gt(0.ms());
    s.observe(meepo)
        .item("item_dagon")
        .cooldown
        .assert_gt(0.ms());
}

#[test]
fn skills_sun_six_hero_attacks_kill_the_rank_one_egg() {
    let (mut s, [phoenix, sven]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(100)
            .items([
                "item_moon_shard",
                "item_moon_shard",
                "item_moon_shard",
                "item_moon_shard",
                "item_moon_shard",
                "item_moon_shard",
            ])
            .passive(),
    ])
    .build();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    let sun = s.summoned(phoenix, Ab::SUPERNOVA, "npc_dota_phoenix_sun", 0);
    s.observe(sun).alive.assert_true();
    for _ in 0..5 {
        let before = s.observe(sun).hp;
        let _ = s.hero(sven).attack(sun);
        s.wait_health_decrease(sun, before);
        s.hero(sven).stop();
    }
    s.observe(sun).alive.assert_true();
    let before = s.observe(sun).hp;
    let _ = s.hero(sven).attack(sun);
    s.wait_health_decrease(sun, before);
    s.hero(sven).stop();
    s.observe(phoenix).alive.assert_false();
}

/// A normal creep removes one quarter of a pip. From six full pips, health fraction is
/// 23/24. The 0.01 allowance is the live Sun's integer-HP rounding quantum (max HP 100).
#[test]
fn skills_probe_supernova_preserves_quarter_pip_health_in_the_client_view() {
    let (mut s, [phoenix, chen]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .passive(),
        Seat::dire(HeroId::CHEN)
            .learn(Ab::HOLY_PERSUASION, 1)
            .east(600)
            .passive(),
    ])
    .build();
    let creep = s.spawn_demo_neutral_at(chen, bota_core::NeutralKind::Kobold, arena_east(500));
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, creep)
        .until_cast();
    s.unit(creep).hold();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    let sun = s.summoned(phoenix, Ab::SUPERNOVA, "npc_dota_phoenix_sun", 0);
    let before = s.observe(sun).hp;
    let _ = s.unit(creep).attack(sun);
    s.wait_health_decrease(sun, before);
    s.unit(creep).stop();
    s.observe(sun).alive.assert_true();
    s.observe(sun)
        .health_fraction
        .assert_near(bota_proto::Fixed::from_ratio(23, 24), fixed!(0.01));
}

#[test]
fn skills_edges_culling_blade_executes_through_false_promise() {
    let (mut s, [axe, oracle, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .passive(),
        Seat::dire(HeroId::ORACLE)
            .level(6)
            .learn(Ab::FALSE_PROMISE, 1)
            .east(500)
            .passive(),
        Seat::dire(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.set_hp(sven, 100);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, sven).until_cast();
    s.observe(sven)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_true();
    s.hero(axe).cast_on(Ab::CULLING_BLADE, sven).until_cast();
    s.observe(sven).alive.assert_false();
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_near(0.ms(), 0.ms());
}

#[test]
fn skills_edges_stolen_laser_uses_rubicks_scepter() {
    for upgraded in [false, true] {
        let rubick = Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive();
        let (mut s, [rubick, tinker, sven]) = TestServer::arena([
            if upgraded { rubick.scepter() } else { rubick },
            Seat::dire(HeroId::TINKER)
                .level(6)
                .learn(Ab::LASER, 1)
                .east(300)
                .passive(),
            Seat::dire(HeroId::SVEN).east(200).passive(),
        ])
        .build();
        s.hero(tinker).cast_on(Ab::LASER, rubick).until_cast();
        s.hero(rubick).cast_on(Ab::SPELL_STEAL, tinker).until_cast();
        s.advance(1.s());
        s.observe(rubick).ability(Ab::LASER).level.assert_eq(1);
        s.hero(rubick).cast_on(Ab::LASER, sven).until_cast();
        // Scepter Laser reduces maximum health by 9%, truncated to integer HP.
        s.observe(sven)
            .max_hp
            .assert_eq(if upgraded { 618 } else { 680 });
    }
}

#[test]
fn skills_edges_infest_refuses_an_enemy_hero_without_scepter() {
    let (mut s, [naix, sven]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    let _ = s.hero(naix).try_cast_on(Ab::INFEST, sven);
    s.advance(1.s());
    s.observe(naix).invulnerable.assert_false();
    s.observe(naix)
        .ability(Ab::INFEST)
        .cooldown
        .assert_near(0.ms(), 0.ms());
}

#[test]
fn skills_edges_infest_releases_lifestealer_when_the_host_dies() {
    let (mut s, [naix, sven]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let host = s.spawn_demo_neutral_at(naix, bota_core::NeutralKind::Kobold, arena_east(100));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    s.hero(naix).cast_on(Ab::INFEST, host).until_cast();
    s.observe(naix).invulnerable.assert_true();
    s.deal_damage(sven, host, 1000, DamageKind::Pure);
    s.advance(166.ms());
    s.observe(host).alive.assert_false();
    s.observe(naix).alive.assert_true();
    s.observe(naix).invulnerable.assert_false();
}

#[test]
fn skills_edges_tempest_double_survives_the_originals_death() {
    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.hero(arc).suicide();
    s.advance(166.ms());
    s.observe(arc).alive.assert_false();
    s.observe(double).alive.assert_true();
}

#[test]
fn skills_edges_persuaded_creeps_survive_chens_death() {
    let (mut s, [chen, _]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .learn(Ab::HOLY_PERSUASION, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let creep = s.spawn_demo_neutral_at(chen, bota_core::NeutralKind::Kobold, arena_east(100));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, creep)
        .until_cast();
    s.unit(creep).hold();
    s.hero(chen).suicide();
    s.advance(166.ms());
    s.observe(chen).alive.assert_false();
    s.observe(creep).alive.assert_true();
    s.observe(creep)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();
}

#[test]
fn skills_edges_spell_steal_loses_the_stolen_spell_on_death() {
    let (mut s, [rubick, sven]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .learn(Ab::WARCRY, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(sven).cast(Ab::WARCRY).until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, sven).until_cast();
    s.advance(1.s());
    s.observe(rubick).ability(Ab::WARCRY).level.assert_eq(1);
    s.hero(rubick).suicide();
    s.advance(166.ms());
    s.observe(rubick).alive.assert_false();
    s.observe(rubick).ability(Ab::WARCRY).level.assert_eq(0);
}

#[test]
fn skills_edges_morph_toggling_keeps_copied_spell_cooldowns() {
    let (mut s, [morph, sven]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(6)
            .learn(Ab::MORPH, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .learn(Ab::WARCRY, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    s.advance(166.ms());
    s.hero(morph).cast(Ab::WARCRY).until_cast();
    s.observe(morph)
        .ability(Ab::WARCRY)
        .cooldown
        .assert_gt(0.ms());
    s.hero(morph)
        .try_cast(Ab::MORPH_REPLICATE)
        .expect_accepted();
    s.wait_ready(morph, Ab::MORPH_REPLICATE);
    s.hero(morph)
        .try_cast(Ab::MORPH_REPLICATE)
        .expect_accepted();
    s.advance(166.ms());
    s.observe(morph)
        .ability(Ab::WARCRY)
        .cooldown
        .assert_gt(0.ms());
}
