//! What the client is told of Slark beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

fn rows(s: &TestServer, seat: SeatHandle, effect: Ef) -> Vec<Option<u32>> {
    s.view(seat)
        .effects
        .iter()
        .filter(|row| row.id == effect)
        .map(|row| row.stacks)
        .collect()
}

#[test]
#[ignore = "pv3 RED: every hit of Essence Shift puts an icon of its own on its victim, live Dota 7029 one that counts: after two hits live tells a count of 2, dotaoss two rows without one"]
fn essence_shift_is_one_icon_with_a_count_on_its_victim() {
    let (mut s, [slark, axe]) = TestServer::arena([
        Seat::rad(HeroId::SLARK).level(12),
        Seat::dire(HeroId::AXE).level(12).east(130),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(slark).attack(axe).until_hit_on(axe);
    s.hero(slark).attack(axe).until_hit_on(axe);
    s.hero(slark).stop();
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::ESSENCE_SHIFT_DEBUFF)
        .assert_true();
    assert_eq!(rows(&s, axe, Ef::ESSENCE_SHIFT_DEBUFF), [Some(2)]);
}

#[test]
#[ignore = "pv3 RED: the agility Essence Shift gives is not told as the one icon of live Dota 7029: after two hits live tells modifier_slark_essence_shift with a count of 2, dotaoss its rows one by one"]
fn the_agility_essence_shift_gives_is_one_icon_with_a_count_on_slark() {
    let (mut s, [slark, axe]) = TestServer::arena([
        Seat::rad(HeroId::SLARK).level(12),
        Seat::dire(HeroId::AXE).level(12).east(130),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(slark).attack(axe).until_hit_on(axe);
    s.hero(slark).attack(axe).until_hit_on(axe);
    s.hero(slark).stop();
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::ESSENCE_SHIFT_DEBUFF)
        .assert_true();
    let shifts: Vec<_> = s
        .view(slark)
        .effects
        .iter()
        .filter_map(|row| Some((dotaoss_core::effect_def(row.id)?.key, row.stacks)))
        .filter(|(key, _)| key.contains("essence_shift"))
        .collect();
    assert_eq!(shifts, [("modifier_slark_essence_shift", Some(2))]);
}

/// Live build 7029: ranked `slark_saltwater_shiv` reports `GetEffectiveCastRange` 200 (150 base +
/// 50 `melee_range_buffer`), whereas dotaoss tells 150.
#[test]
#[ignore = "pv3 RED: Saltwater Shiv told cast range omits melee range buffer (live Dota 7029: 200; dotaoss: 150)"]
fn saltwater_shiv_told_reach_includes_melee_range_buffer() {
    use dotaoss_proto::AbilityId as Ab;

    let (s, [slark, _]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(7)
            .learn(Ab::SALTWATER_SHIV, 4),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();
    // Control: Saltwater Shiv is learned at level 4.
    assert_eq!(s.view(slark).ability(Ab::SALTWATER_SHIV).level, Some(4));
    assert_eq!(s.view(slark).ability(Ab::SALTWATER_SHIV).range(), Some(200));
}

/// Live build 7029: `slark_depth_shroud` tells 400 bare and 600 with Aether Lens (+200).
#[test]
#[ignore = "pv3 RED: Depth Shroud told cast range ignores Aether Lens +200 (live Dota 7029: 600; dotaoss: 400)"]
fn depth_shroud_told_reach_includes_aether_lens() {
    use dotaoss_proto::AbilityId as Ab;

    let (mut s, [slark, _]) = TestServer::arena([
        Seat::rad(HeroId::SLARK).level(12).shard(),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();
    // Control: bare Depth Shroud reach is 400 in both engines.
    assert_eq!(s.view(slark).ability(Ab::DEPTH_SHROUD).range(), Some(400));
    s.hero(slark).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(slark).ability(Ab::DEPTH_SHROUD).range(), Some(600));
}

/// Live build 7029: standing inside Depth Shroud puts `modifier_slark_depth_shroud` on Slark and
/// allied heroes, whereas dotaoss puts `modifier_slark_shadow_dance`.
#[test]
#[ignore = "pv3 RED: Depth Shroud lays modifier_slark_shadow_dance instead of modifier_slark_depth_shroud (live Dota 7029: modifier_slark_depth_shroud; dotaoss: modifier_slark_shadow_dance)"]
fn depth_shroud_lays_its_own_modifier_key_on_heroes_inside() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_testkit::ARENA_WEST;

    let (mut s, [slark, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(18)
            .learn(Ab::SHADOW_DANCE, 3)
            .shard(),
        Seat::rad(HeroId::LION).east(60),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.hero(slark)
        .cast_on(Ab::DEPTH_SHROUD, ARENA_WEST)
        .until_cast();
    s.advance(200.ms());
    // Control: ally inside Depth Shroud has boosted speed (+40% -> 406 MS).
    assert!(s.view(ally).move_speed > dotaoss_proto::Fixed::from_int(350));
    let keys: Vec<&str> = s
        .view(ally)
        .effects
        .iter()
        .filter_map(|e| dotaoss_core::effect_def(e.id).map(|d| d.key))
        .collect();
    assert!(
        keys.contains(&"modifier_slark_depth_shroud"),
        "expected modifier_slark_depth_shroud on ally, got {keys:?}"
    );
}

/// Live build 7029: Saltwater Shiv puts `modifier_slark_saltwater_shiv_effect` on BOTH Slark and
/// the victim; dotaoss lays an invented `modifier_slark_saltwater_shiv_buff` on Slark.
#[test]
#[ignore = "pv3 RED: Saltwater Shiv self buff uses invented modifier_slark_saltwater_shiv_buff (live Dota 7029: modifier_slark_saltwater_shiv_effect; dotaoss: modifier_slark_saltwater_shiv_buff)"]
fn saltwater_shiv_buff_on_slark_uses_live_effect_key() {
    use dotaoss_proto::AbilityId as Ab;

    let (mut s, [slark, axe]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(7)
            .learn(Ab::SALTWATER_SHIV, 4),
        Seat::dire(HeroId::AXE).east(120),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.hero(slark).cast_on(Ab::SALTWATER_SHIV, axe);
    s.advance(600.ms());
    s.hero(slark).hold();
    // Control: victim wears modifier_slark_saltwater_shiv_effect.
    assert!(s.view(axe).has_effect(Ef::SALTWATER_SHIV_DEBUFF));
    let slark_keys: Vec<&str> = s
        .view(slark)
        .effects
        .iter()
        .filter_map(|e| dotaoss_core::effect_def(e.id).map(|d| d.key))
        .filter(|k| k.contains("saltwater_shiv"))
        .collect();
    assert_eq!(slark_keys, ["modifier_slark_saltwater_shiv_effect"]);
}

/// Live build 7029: dying with Essence Shift stacks puts `modifier_slark_essence_shift_permanent_debuff`
/// on the victim; dotaoss reuses `modifier_slark_essence_shift_debuff_counter`.
#[test]
#[ignore = "pv3 RED: permanent Essence Shift victim debuff reuses modifier_slark_essence_shift_debuff_counter (live Dota 7029: modifier_slark_essence_shift_permanent_debuff; dotaoss: modifier_slark_essence_shift_debuff_counter)"]
fn permanent_essence_shift_debuff_uses_its_own_key_on_victim() {
    let (mut s, [slark, axe]) = TestServer::arena([
        Seat::rad(HeroId::SLARK).level(12),
        Seat::dire(HeroId::AXE).level(1).east(120),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.hero(slark).attack(axe).until_hit_on(axe);
    s.hero(slark).stop();
    s.hero(axe).suicide();
    s.wait_death(axe);
    s.hero(axe).respawn();
    s.advance(200.ms());
    // Control: Slark gained 1 permanent Essence Shift stack.
    assert_eq!(
        s.view(slark).effect_stacks(Ef::ESSENCE_SHIFT_PERMANENT),
        Some(1)
    );
    let keys: Vec<&str> = s
        .view(axe)
        .effects
        .iter()
        .filter_map(|e| dotaoss_core::effect_def(e.id).map(|d| d.key))
        .filter(|k| k.contains("essence_shift"))
        .collect();
    assert!(
        keys.contains(&"modifier_slark_essence_shift_permanent_debuff"),
        "expected modifier_slark_essence_shift_permanent_debuff on victim, got {keys:?}"
    );
}

/// Live build 7029: Slark's stat-bearing effects (Saltwater Shiv debuff/buff, Essence Shift buff,
/// and Barracuda passive regen) have tooltip numbers that require `effect_stat` rows.
#[test]
#[ignore = "pv3 RED: Slark stat-bearing effects lack effect_stat tooltip rows (live Dota 7029 has stat values for Saltwater Shiv, Essence Shift buff, and Barracuda regen; dotaoss effect_def.stat: None for all three)"]
fn slark_stat_effects_have_stat_rows_for_their_tooltips() {
    let told = [
        (
            "modifier_slark_saltwater_shiv_effect",
            Ef::SALTWATER_SHIV_DEBUFF,
        ),
        ("modifier_slark_essence_shift_buff", Ef::ESSENCE_SHIFT_BUFF),
        (
            "modifier_slark_shadow_dance_passive_regen",
            Ef::SHADOW_DANCE_PASSIVE_REGEN,
        ),
    ]
    .map(|(key, id)| {
        (
            key,
            dotaoss_core::effect_def(id).is_some_and(|d| d.stat.is_some()),
        )
    });
    assert_eq!(told, told.map(|(k, _)| (k, true)));
}
