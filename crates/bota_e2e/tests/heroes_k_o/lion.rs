//! Lion (`npc_dota_hero_lion`, Dota 7.42a) black-box causal E2E tests.

use bota_core::Talent;
use bota_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, EntityId, Fixed, HeroId, ItemId, RuneKind,
    StatusFlags as Sf, Team, UnitKind,
};
use bota_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, assert_duration_approx,
    assert_fixed_near,
};

use crate::{ab_amounts, arena_facing, arena_passive, dire, passive_vs_pudge, rad};

fn lion_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::LION, lvl, skills, dx)
}

fn real_pudge_id(s: &TestServer, viewer: SeatHandle, foe: SeatHandle) -> EntityId {
    let pos = s.view(foe).pos;
    s.view_of(viewer)
        .units()
        .find(|u| u.hero == Some(HeroId::PUDGE) && u.pos.within(pos, Fixed::from_int(10)))
        .unwrap()
        .id
}

#[test]
fn lion_level_25_scaling_and_ms_talent() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(25),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .build();
    let v = s.view(lion);
    assert_eq!(
        (v.max_hp, v.max_mana, v.attack_damage_min),
        (1700, 1311, 132)
    );

    s.hero(lion).talent(Talent::MoveSpeed20);
    assert_eq!(s.view(lion).move_speed, Fixed::from_int(310));
}

#[test]
fn earth_spike_line_travel_aoe_stun_no_linkens_cone_and_range_talents() {
    let (mut s, [lion, foe1, foe2, foe_side, foe_far, dispeller]) = TestServer::arena([
        rad(HeroId::LION, 25, &[(Ab::EARTH_SPIKE, 4)]),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::PUDGE).east(800),
        Seat::dire(HeroId::PUDGE).offset(600, 220),
        Seat::dire(HeroId::PUDGE).east(1400),
        Seat::dire(HeroId::ABADDON)
            .offset(400, -250)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .item(ItemId::LOTUS_ORB),
    ])
    .passive()
    .build();

    let (hp1, hp2, hp_side) = (s.view(foe1).hp, s.view(foe2).hp, s.view(foe_side).hp);
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe1).until_hit();
    s.wait_for_damage_on(lion, foe2, 2.s());

    assert!(s.view(foe1).hp < hp1 && s.view(foe2).hp < hp2 && s.view(foe_side).hp == hp_side);
    s.expect_status(foe1, Sf::STUNNED);
    assert!(s.view(foe1).item_ready(ItemId::LINKENS_SPHERE));

    // Basic dispel (allied Lotus Orb) does NOT remove stun; strong dispel (Aphotic Shield) DOES.
    s.hero(dispeller)
        .use_item_on(ItemId::LOTUS_ORB, foe1)
        .until_completed();
    s.expect_status(foe1, Sf::STUNNED);
    s.hero(dispeller)
        .cast_on(Ab::APHOTIC_SHIELD, foe1)
        .until_cast();
    s.expect_no_status(foe1, Sf::STUNNED);

    // L20 30° cone + L25 +600 range hits both foe_side and foe_far at 1400u.
    s.hero(lion)
        .talent(Talent::EarthSpikeCone)
        .talent(Talent::EarthSpikeRange)
        .refresh();
    let hp_far = s.view(foe_far).hp;
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, arena_east(1200))
        .until_damage_on(foe_far);
    assert!(s.view(foe_side).hp < hp_side && s.view(foe_far).hp < hp_far);
}

#[test]
fn hex_instant_cast_ms_120_controls_illusion_kill_linkens_and_talents() {
    let (mut s, [lion, foe, foe2, dispeller]) = TestServer::arena([
        rad(HeroId::LION, 25, &[(Ab::HEX, 4)]),
        Seat::dire(HeroId::PUDGE).east(400).item(ItemId::BOOTS),
        Seat::dire(HeroId::PUDGE)
            .offset(400, 200)
            .item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::ABADDON)
            .offset(400, -400)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4),
    ])
    .facing_each_other()
    .passive()
    .build();
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(325));
    assert_eq!(s.view(dispeller).move_speed, Fixed::from_int(325));

    // Hex overrides base MS to 120 while preserving flat/pct item bonuses (7.42a):
    // bare Abaddon -> 120; Pudge + Boots (+45) -> 165; + Wind Lace (+15) -> 180; + Yasha (+6%) -> 190.8.
    s.hero(lion).cast_on(Ab::HEX, dispeller).until_cast();
    assert_eq!(s.view(dispeller).move_speed, Fixed::from_int(120));
    s.hero(lion).refresh().cast_on(Ab::HEX, foe).until_cast();
    let fv = s.view(foe);
    assert_eq!(fv.move_speed, Fixed::from_int(165));
    assert!(fv.is_silenced() && fv.is_muted() && fv.is_disarmed() && !fv.is_broken());
    s.hero(foe).item("item_wind_lace");
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(180));
    s.hero(foe).item("item_yasha");
    // Fixed-point arithmetic gives the value exactly.
    assert_fixed_near(
        s.view(foe).move_speed,
        Fixed::from_ratio(1908, 10),
        Fixed::ZERO,
        "190.8 MS",
    );
    assert_duration_approx(
        s.view(lion).ability_cooldown_remaining(Ab::HEX),
        12.s(),
        100.ms(),
        "L4 Hex CD",
    );

    // L15 -2s Hex CD + L25 +250 AoE Hex destroys Manta illusions and hexes nearby foe2.
    s.wait_status_end(foe, Sf::HEXED);
    s.spawn_manta_illusions(foe);
    s.hero(lion)
        .talent(Talent::HexCooldown)
        .talent(Talent::HexAoe)
        .refresh();
    let target_id = real_pudge_id(&s, lion, foe);
    s.hero(lion).cast_on(Ab::HEX, target_id).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(lion).ability_cooldown_remaining(Ab::HEX),
        10.s(),
        0.ms(),
        "L15 Hex CD",
    );
    assert_eq!(s.view(foe).allied_illusions_of(HeroId::PUDGE).count(), 0);
    s.expect_status(foe2, Sf::HEXED);

    // Linken's Sphere blocks primary Hex cast.
    s.hero(dispeller)
        .cast_on(Ab::APHOTIC_SHIELD, foe2)
        .until_cast();
    s.hero(lion).refresh().cast_on(Ab::HEX, foe2).until_cast();
    s.expect_no_status(foe2, Sf::HEXED);

    // Haste Rune still overrides Hexed MS to 550.
    s.wait_status_end(foe, Sf::HEXED);
    s.grant_rune(foe, RuneKind::Haste);
    let haste = Fixed::from_int(bota_core::HASTE_RUNE_SPEED);
    assert_eq!(s.view(foe).move_speed, haste);
    s.hero(lion).refresh().cast_on(Ab::HEX, foe).until_cast();
    s.expect_status(foe, Sf::HEXED);
    assert_eq!(s.view(foe).move_speed, haste);
}

#[test]
fn mana_drain_enemy_ally_empty_slow_true_sight_illusion_break_and_shard() {
    let (mut s, [lion, ally, foe, foe2]) = TestServer::arena([
        rad(HeroId::LION, 15, &[(Ab::MANA_DRAIN, 4)]),
        Seat::rad(HeroId::SVEN).offset(0, 300),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::SHADOW_BLADE),
        Seat::dire(HeroId::PUDGE).offset(500, 100),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(lion).set_pools(100, 10);
    s.hero(foe).set_pools(100, 100);
    let (foe_base_ms, lion_mp0) = (s.view(foe).move_speed, s.view(lion).mana);

    // 1. Slows enemy -30%, grants True Sight over Shadow Blade, empties mana -> +15% extra slow, breaks >1100u.
    s.hero(lion).cast_on(Ab::MANA_DRAIN, foe).until_cast();
    assert_eq!(s.view(foe).move_speed, foe_base_ms.mul_ratio(70, 100));

    s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_completed();
    s.advance(200.ms());
    assert!(s.entity_of(lion, foe).is_some());
    let ms_with_mana = s.view(foe).move_speed;

    s.wait_until(3.s(), "foe mana emptied", |s| s.view(foe).mana == 0);
    assert!(s.view(lion).mana > lion_mp0 + 80);
    s.wait_until(0.5.s(), "empty mana adds extra slow", |s| {
        s.view(foe).move_speed < ms_with_mana
    });

    s.hero(foe).at(arena_east(1200));
    s.advance(100.ms());
    assert!(!s.view(lion).is_channeling());

    // 2. Ally transfer: grants MS bonus and transfers mana from Lion to ally.
    s.hero(lion).refresh();
    s.hero(ally).set_pools(100, 20);
    let (ally_ms0, ally_mp0, lion_mp1) = (
        s.view(ally).move_speed,
        s.view(ally).mana,
        s.view(lion).mana,
    );
    s.hero(lion).cast_on(Ab::MANA_DRAIN, ally).until_cast();
    s.advance(1.s());
    assert!(
        s.view(ally).move_speed > ally_ms0
            && s.view(ally).mana > ally_mp0 + 40
            && s.view(lion).mana < lion_mp1 - 30
    );
    s.hero(lion).stop();

    // 3. Shard: +2 extra enemy targets, +200 break distance (holds at 1200u), Debuff Immunity + 60% MR, destroys illusions.
    s.hero(lion)
        .shard()
        .talent(Talent::ManaDrainSlow)
        .talent(Talent::ManaDrainRate)
        .refresh();
    s.hero(foe).at(arena_east(400)).refresh();
    s.spawn_manta_illusions(foe);
    let (mr0, foe2_mp0) = (s.view(lion).magic_resist_bp(), s.view(foe2).mana);
    let target_id = real_pudge_id(&s, lion, foe);
    s.hero(lion).cast_on(Ab::MANA_DRAIN, target_id).until_cast();
    s.advance(200.ms());
    assert!(s.view(lion).is_debuff_immune() && s.view(lion).magic_resist_bp() > mr0);
    assert!(s.view(foe).allied_illusions_of(HeroId::PUDGE).count() < 2);
    // Re-cast Shard Mana Drain once illusions pop so the secondary tether hits foe2.
    s.hero(lion)
        .stop()
        .refresh()
        .cast_on(Ab::MANA_DRAIN, foe)
        .until_cast();
    s.advance(250.ms());
    assert!(s.view(foe2).mana < foe2_mp0);
    s.hero(foe).at(arena_east(1200));
    s.advance(100.ms());
    assert!(s.view(lion).is_channeling());
}

#[test]
fn finger_of_death_delay_dodge_grace_stacks_scepter_melee_fist_and_alt_cast() {
    let (mut s, [lion, foe, foe_splash, foe_cleave, foe_alt]) = TestServer::arena([
        rad(HeroId::LION, 20, &[(Ab::FINGER_OF_DEATH, 3)]),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::CYCLONE)
            .passive(),
        dire(HeroId::PUDGE, 600, 20, &[]).passive(),
        dire(HeroId::PUDGE, 1200, 20, &[]).passive(),
        Seat::dire(HeroId::PUDGE).offset(0, 400).passive(),
    ])
    .build();

    // 1. 0.25s delay dodged by Eul's invulnerability + Finger Punch melee override active on cast.
    let foe_hp0 = s.view(foe).hp;
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    assert_eq!(s.view(foe).hp, foe_hp0);
    assert_eq!(
        (s.view(lion).attack_range, s.view(lion).move_speed),
        (Fixed::from_int(250), Fixed::from_int(320))
    );
    s.hero(foe)
        .use_item_on(ItemId::CYCLONE, foe)
        .until_completed();
    s.advance(0.4.s());
    assert_eq!(s.view(foe).hp, foe_hp0);
    s.wait_status_end(foe, Sf::INVULNERABLE);

    // 2. Scepter splash + kill stack + melee cleave + L20 +20/kill retroactive punch damage.
    s.hero(lion).scepter().refresh();
    s.hero(foe).set_pools(10, 100);
    let splash_hp0 = s.view(foe_splash).hp;
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, foe)
        .until_death_of(foe);
    assert!(s.view(foe_splash).hp < splash_hp0);
    let stacks = s
        .view(lion)
        .effect_stacks(Ef::LION_FINGER_OF_DEATH_KILL_COUNTER)
        .unwrap_or(0);
    assert_eq!(stacks, 1);

    // Cleave while Finger Punch is active.
    s.hero(foe_splash).at(arena_east(200)).hold();
    s.hero(foe_cleave).at(arena_east(350)).hold();
    let cleave_hp0 = s.view(foe_cleave).hp;
    s.hero(lion).attack(foe_splash).until_hit().stop();
    assert!(s.view(foe_cleave).hp < cleave_hp0);

    // L20 +20/kill retroactively boosts Finger Punch bonus damage.
    let dmg_before = s.view(lion).attack_damage;
    s.hero(lion).talent(Talent::FingerDamagePerKill);
    assert_eq!(s.view(lion).attack_damage - dmg_before, 20 * stacks as i32);

    // 3. Alt-cast (ToggleAuto) disables Finger Punch melee mode.
    s.wait_for_effect_end(lion, Ef::LION_FINGER_PUNCH, 35.s());
    s.hero(lion)
        .toggle_auto(Ab::FINGER_OF_DEATH)
        .refresh()
        .cast_on(Ab::FINGER_OF_DEATH, foe_alt)
        .until_cast();
    assert_eq!(s.view(lion).attack_range, Fixed::from_int(600));
}

#[test]
fn to_hell_and_back_debuff_amp_and_respawn_spell_amp() {
    let (mut s, [lion, foe1, foe2]) = TestServer::arena([
        rad(HeroId::LION, 18, &[(Ab::HEX, 4), (Ab::FINGER_OF_DEATH, 3)]),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::dire(HeroId::PUDGE)
            .offset(0, 400)
            .item("item_nullifier"),
    ])
    .fixed_respawn(2.s())
    .passive()
    .build();

    // 1. Kill foe1 -> To Hell extends Hex duration by +20% (3.2s -> ~3.84s) while foe1 is dead.
    s.hero(foe1).set_pools(10, 100);
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, foe1)
        .until_death_of(foe1);
    s.hero(lion).cast_on(Ab::HEX, foe2).until_cast();
    assert!(s.view(foe2).effect_duration(Ef::LION_VOODOO).unwrap() > 3.6.s());

    // Once foe1 respawns, Hex returns to base 3.2s duration.
    s.wait_respawn(foe1);
    s.wait_status_end(foe2, Sf::HEXED);
    s.hero(lion).refresh().cast_on(Ab::HEX, foe2).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(foe2).effect_duration(Ef::LION_VOODOO).unwrap(),
        3.2.s(),
        0.ms(),
        "base Hex",
    );

    // 2. Back From Hell: respawn grants buff, basic-dispellable by Nullifier, and cleared on kill.
    s.wait_status_end(foe2, Sf::HEXED);
    s.hero(lion).suicide().respawn().at(ARENA_WEST);
    s.expect_effect(lion, Ef::LION_TO_HELL_AND_BACK_RESPAWN_BUFF);
    s.hero(foe2).use_item_on("item_nullifier", lion).until_hit();
    s.expect_no_effect(lion, Ef::LION_TO_HELL_AND_BACK_RESPAWN_BUFF);

    s.hero(lion).suicide().respawn().at(ARENA_WEST).refresh();
    s.expect_effect(lion, Ef::LION_TO_HELL_AND_BACK_RESPAWN_BUFF);
    s.hero(foe2).set_pools(10, 100);
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, foe2)
        .until_death_of(foe2);
    s.expect_no_effect(lion, Ef::LION_TO_HELL_AND_BACK_RESPAWN_BUFF);
}

#[test]
fn earth_spike_deals_damage_after_half_second_air_time_while_stunning_immediately() {
    let (mut s, [lion, foe]) = arena_facing([
        Seat::rad(HeroId::LION).learn(Ab::EARTH_SPIKE, 1),
        Seat::dire(HeroId::PUDGE).east(400),
    ]);
    let max_hp = s.view(foe).max_hp;
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe).until_cast();
    s.wait_status(foe, Sf::STUNNED);
    let impact_t = s.game_time();
    assert_eq!(s.view(foe).hp, max_hp);

    s.wait_for_damage_on(lion, foe, 1.s());
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(s.game_time() - impact_t, 0.5.s(), 0.ms(), "0.5s air time");
    s.wait_status_end(foe, Sf::STUNNED);
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.game_time() - impact_t,
        1.3.s(),
        0.ms(),
        "total L1 stun is 1.3s",
    );
}

#[test]
fn finger_punch_applies_grace_debuff_to_primary_and_cleaved_enemy_heroes() {
    let (mut s, [lion, ally, foe, cleaved, distant]) = TestServer::arena([
        rad(HeroId::LION, 18, &[(Ab::FINGER_OF_DEATH, 3)]),
        Seat::rad(HeroId::SVEN)
            .offset(250, 200)
            .item(ItemId::DAGON_5),
        Seat::dire(HeroId::PUDGE).east(180).passive(),
        Seat::dire(HeroId::PUDGE).east(320).passive(),
        Seat::dire(HeroId::PUDGE).offset(0, 500).passive(),
    ])
    .build();

    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, distant)
        .until_effect(lion, Ef::LION_FINGER_PUNCH);
    s.hero(lion).attack(foe).until_hit().stop();
    s.expect_effect(foe, Ef::LION_FINGER_OF_DEATH_DELAY);
    s.expect_effect(cleaved, Ef::LION_FINGER_OF_DEATH_DELAY);

    // Ally finishes cleaved hero within 3s grace -> Lion gains a Finger kill stack.
    let stacks0 = s
        .view(lion)
        .effect_stacks(Ef::LION_FINGER_OF_DEATH_KILL_COUNTER)
        .unwrap_or(0);
    s.hero(cleaved).set_pools(1, 100);
    s.hero(ally)
        .use_item_on(ItemId::DAGON_5, cleaved)
        .until_death_of(cleaved);
    assert_eq!(
        s.view(lion)
            .effect_stacks(Ef::LION_FINGER_OF_DEATH_KILL_COUNTER),
        Some(stacks0 + 1)
    );
}

#[test]
fn earth_spike_overlapping_casts_within_air_time_both_deal_full_damage() {
    let (mut s, [lion, foe]) = lion_p(7, &[(Ab::EARTH_SPIKE, 4)], 400);
    s.hero(foe).level(25);
    let mark = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe).until_cast();
    s.wait_status(foe, Sf::STUNNED);
    s.hero(lion)
        .refresh()
        .cast_on(Ab::EARTH_SPIKE, foe)
        .until_cast();
    s.wait_until(2.s(), "both Earth Spikes land", |s| {
        ab_amounts(s, lion, mark, foe, Ab::EARTH_SPIKE).len() == 2
    });
    assert!(s.ability_damage_since(lion, mark, Ab::EARTH_SPIKE, foe) > 300);
}

#[test]
fn earth_spike_strong_dispel_during_air_time_deals_landing_damage_and_ends_stun() {
    let (mut s, [lion, foe, abaddon]) = TestServer::arena([
        rad(HeroId::LION, 7, &[(Ab::EARTH_SPIKE, 4)]),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::dire(HeroId::ABADDON)
            .offset(400, 200)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4),
    ])
    .passive()
    .build();
    let (max_hp, mark) = (s.view(foe).max_hp, s.checkpoint());
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe).until_cast();
    s.wait_status(foe, Sf::STUNNED);
    assert_eq!(s.view(foe).hp, max_hp);

    // Strong dispel ends knock-up early and fires unlanded Earth Spike damage immediately.
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.expect_no_status(foe, Sf::STUNNED);
    assert!(!ab_amounts(&s, lion, mark, foe, Ab::EARTH_SPIKE).is_empty());
}

#[test]
fn hex_and_mana_drain_cast_at_eldwurms_edda_rank() {
    for (ab, check) in [
        (
            Ab::HEX,
            (|s: &TestServer, _, f| s.view(f).is_hexed())
                as fn(&TestServer, SeatHandle, SeatHandle) -> bool,
        ),
        (Ab::MANA_DRAIN, |s, l, _| s.view(l).is_channeling()),
    ] {
        let (mut s, [lion, foe]) = arena_facing([
            rad(HeroId::LION, 15, &[(ab, 4)])
                .item(ItemId::ELDWURMS_EDDA)
                .held(),
            Seat::dire(HeroId::PUDGE).east(400).held(),
        ]);
        s.hero(lion).consume_edda(ab).cast_on(ab, foe).until_cast();
        assert!(check(&s, lion, foe));
    }
}

#[test]
fn lion_finger_punch_does_not_credit_an_unmarked_dagon_kill() {
    let (mut s, [lion, axe, sven]) = arena_passive([
        Seat::rad(HeroId::LION)
            .level(18)
            .max_abilities()
            .item(ItemId::DAGON),
        dire(HeroId::AXE, 420, 18, &[]),
        Seat::dire(HeroId::SVEN).offset(0, -320),
    ]);

    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, axe).until_cast();
    s.advance(0.8.s());
    assert_eq!(s.view(lion).attack_range.to_int(), 250);
    s.expect_no_effect(lion, Ef::LION_FINGER_OF_DEATH_KILL_COUNTER);

    s.hero(sven).set_pools(10, 100);
    s.measure(lion, |s| {
        s.hero(lion)
            .use_item_on(ItemId::DAGON, sven)
            .until_death_of(sven);
    })
    .damaged(sven)
    .by_item(ItemId::DAGON)
    .assert_any();
    s.expect_no_effect(lion, Ef::LION_FINGER_OF_DEATH_KILL_COUNTER);
}

#[test]
fn lion_l25_aoe_hex_talent_allows_ground_target_cast() {
    let (mut s, [lion, axe]) = TestServer::arena([
        rad(HeroId::LION, 25, &[(Ab::HEX, 1)]).talent("special_bonus_unique_lion_4"),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .build();
    s.hero(lion)
        .try_cast_on(Ab::HEX, arena_east(360))
        .expect_accepted();
    s.wait_effect(axe, Ef::LION_VOODOO);
}

#[test]
fn lion_mana_drain_rejects_zero_mana_melee_creeps() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).learn(Ab::MANA_DRAIN, 1),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .build();
    let creep = s.spawn_demo_lane_creep(
        lion,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        arena_east(250),
    );
    assert_eq!(s.unit_view(creep).max_mana, 0);
    let _ = s.hero(lion).try_cast_on(Ab::MANA_DRAIN, creep);
    s.advance(0.5.s());
    s.expect_no_effect(creep, Ef::LION_MANA_DRAIN);
    assert_eq!(
        s.view(lion).ability_cooldown_remaining(Ab::MANA_DRAIN),
        0.s()
    );
}
