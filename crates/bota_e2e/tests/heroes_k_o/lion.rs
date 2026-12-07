//! Lion (`npc_dota_hero_lion`, Dota 7.42a) black-box causal E2E tests.

use bota_core::Talent;
use bota_proto::{
    AbilityId, EffectId, Fixed, HeroId, Inflictor, ItemId, RuneKind, StatusFlags, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, assert_fixed_near, ms, secs,
};

#[test]
fn lion_level_25_scaling_and_ms_talent() {
    let (mut s, [lion, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION).at(ARENA_WEST).level(25),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    let v = s.view(lion);
    assert_eq!(v.max_hp, 1700);
    assert_eq!(v.max_mana, 1311);
    assert_eq!(v.attack_damage_min, 29 + 103);

    s.hero(lion).talent(Talent::MoveSpeed20);
    assert_eq!(s.view(lion).move_speed, Fixed::from_int(310));
}

#[test]
fn earth_spike_line_travel_aoe_stun_no_linkens_cone_and_range_talents() {
    let (mut s, [lion, foe1, foe2, foe_side, foe_far, dispeller]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::EARTH_SPIKE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item(ItemId::LINKENS_SPHERE),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(800, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 220)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1400, 0)),
            SeatSpec::dire(HeroId::ABADDON)
                .at(ARENA_WEST + Vec2::from_ints(400, -250))
                .level(7)
                .learn(AbilityId::APHOTIC_SHIELD, 4)
                .item(ItemId::LOTUS_ORB),
        ])
        .build();
    s.hold_and_disarm_all(
        &[lion, foe1, foe2, foe_side, foe_far, dispeller],
        secs(30.0),
    );

    let (hp1, hp2, hp_side) = (s.view(foe1).hp, s.view(foe2).hp, s.view(foe_side).hp);
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, foe1)
        .until_hit();
    s.wait_for_damage_on(lion, foe2, secs(2.0));

    assert!(s.view(foe1).hp < hp1);
    assert!(s.view(foe2).hp < hp2);
    assert_eq!(
        s.view(foe_side).hp,
        hp_side,
        "side target outside base line width"
    );
    assert!(s.view(foe1).is_stunned());
    assert!(
        s.view(foe1).item_ready(ItemId::LINKENS_SPHERE),
        "Earth Spike ignores Linken's"
    );

    // Basic dispel (allied Lotus Orb) does NOT remove stun; strong dispel (Aphotic Shield) DOES.
    s.hero(dispeller)
        .use_item_on(ItemId::LOTUS_ORB, foe1)
        .until_completed();
    assert!(s.view(foe1).is_stunned());
    s.hero(dispeller)
        .cast_on(AbilityId::APHOTIC_SHIELD, foe1)
        .until_cast();
    assert!(!s.view(foe1).is_stunned());

    // L20 30° cone + L25 +600 range hits both foe_side and foe_far at 1400u.
    s.hero(lion)
        .talent(Talent::EarthSpikeCone)
        .talent(Talent::EarthSpikeRange)
        .refresh();
    let hp_far = s.view(foe_far).hp;
    s.hero(lion)
        .cast_on(
            AbilityId::EARTH_SPIKE,
            ARENA_WEST + Vec2::from_ints(1200, 0),
        )
        .until_damage_on(foe_far);
    assert!(s.view(foe_side).hp < hp_side);
    assert!(s.view(foe_far).hp < hp_far);
}

#[test]
fn hex_instant_cast_ms_120_controls_illusion_kill_linkens_and_talents() {
    let (mut s, [lion, foe, foe2, dispeller]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::HEX, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item(ItemId::BOOTS),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 200))
                .item(ItemId::LINKENS_SPHERE),
            SeatSpec::dire(HeroId::ABADDON)
                .at(ARENA_WEST + Vec2::from_ints(400, -400))
                .level(7)
                .learn(AbilityId::APHOTIC_SHIELD, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[lion, foe, foe2, dispeller], secs(30.0));
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(325));
    assert_eq!(s.view(dispeller).move_speed, Fixed::from_int(325));

    // Hex overrides base move speed to 120 while preserving flat/pct item bonuses (7.42a):
    // bare Abaddon -> 120; Pudge + Boots (+45) -> 165; + Wind Lace (+15) -> 180; + Yasha (+6%) -> 190.8.
    s.hero(lion).cast_on(AbilityId::HEX, dispeller).until_cast();
    assert_eq!(s.view(dispeller).move_speed, Fixed::from_int(120));
    s.hero(lion).refresh();

    // Instant cast Hex on Pudge + Boots sets MS to 165 (120 + 45), silences/mutes/disarms, does NOT break passives.
    s.hero(lion).cast_on(AbilityId::HEX, foe).until_cast();
    let fv = s.view(foe);
    assert_eq!(fv.move_speed, Fixed::from_int(165));
    assert!(fv.is_silenced() && fv.is_muted() && fv.is_disarmed() && !fv.is_broken());
    s.hero(foe).item("item_wind_lace");
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(180));
    s.hero(foe).item("item_yasha");
    assert_fixed_near(
        s.view(foe).move_speed,
        Fixed::from_ratio(1908, 10),
        Fixed::from_ratio(1, 5),
        "Hex base 120 + Boots 45 + Wind Lace 15 + Yasha 6% = 190.8",
    );
    assert_duration_approx(
        s.view(lion).ability_cooldown_remaining(AbilityId::HEX),
        secs(12.0),
        ms(100),
        "base L4 Hex CD is 12s",
    );

    // L15 -2s Hex CD + L25 +250 AoE Hex destroys Manta illusions and hexes nearby foe2.
    s.wait_for_status_end(foe, StatusFlags::HEXED, secs(5.0));
    s.hero(foe).item(ItemId::MANTA);
    s.hero(foe).use_item(ItemId::MANTA).until_completed();
    s.wait_until(secs(0.5), "Manta illusions appear", |s| {
        s.view(foe).allied_illusions_of(HeroId::PUDGE).count() >= 2
    });
    s.hero(lion)
        .talent(Talent::HexCooldown)
        .talent(Talent::HexAoe)
        .refresh();
    // Manta disguises foe's real hero handle among illusions; pick the Pudge at foe's position in Lion's view.
    let foe_pos = s.view(foe).pos;
    let target_id = s
        .view_of(lion)
        .units()
        .find(|u| u.hero == Some(HeroId::PUDGE) && u.pos.within(foe_pos, Fixed::from_int(10)))
        .expect("foe Pudge visible to Lion")
        .id;
    s.hero(lion).cast_on(AbilityId::HEX, target_id).until_cast();
    assert_duration_approx(
        s.view(lion).ability_cooldown_remaining(AbilityId::HEX),
        secs(10.0),
        ms(100),
        "L15 Hex CD is 10s",
    );
    assert_eq!(
        s.view(foe).allied_illusions_of(HeroId::PUDGE).count(),
        0,
        "Hex kills illusions"
    );
    assert!(s.view(foe2).is_hexed(), "L25 AoE Hex hits nearby foe2");

    // Linken's Sphere blocks primary Hex cast.
    s.hero(dispeller)
        .cast_on(AbilityId::APHOTIC_SHIELD, foe2)
        .until_cast();
    s.hero(lion).refresh();
    s.hero(lion).cast_on(AbilityId::HEX, foe2).until_cast();
    assert!(!s.view(foe2).is_hexed());

    // Haste Rune still overrides Hexed MS to 550.
    s.wait_for_status_end(foe, StatusFlags::HEXED, secs(5.0));
    s.spawn_rune(RuneKind::Haste, ARENA_WEST);
    let rune_pos = s
        .spectator()
        .current()
        .expect("spectator view")
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Haste)
        .expect("Haste rune spawned")
        .pos;
    s.hero(foe).hold().at(rune_pos - Vec2::from_ints(40, 0));
    s.hero(lion)
        .hold()
        .at(rune_pos - Vec2::from_ints(300, 0))
        .refresh();
    let rune = *s.view_of(foe).rune_of_kind(RuneKind::Haste).unwrap();
    s.hero(foe).take(rune.id);
    s.wait_until(secs(2.0), "foe picks up Haste", |s| {
        s.view(foe).move_speed == Fixed::from_int(bota_core::HASTE_RUNE_SPEED)
    });
    s.hero(lion).cast_on(AbilityId::HEX, foe).until_cast();
    assert!(s.view(foe).is_hexed());
    assert_eq!(
        s.view(foe).move_speed,
        Fixed::from_int(bota_core::HASTE_RUNE_SPEED)
    );
}

#[test]
fn mana_drain_enemy_ally_empty_slow_true_sight_illusion_break_and_shard() {
    let (mut s, [lion, ally, foe, foe2]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::MANA_DRAIN, 4),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(0, 300)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item(ItemId::SHADOW_BLADE),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 100)),
        ])
        .build();
    s.hold_and_disarm_all(&[lion, ally, foe, foe2], secs(30.0));
    s.hero(lion).set_pools(100, 10);
    s.hero(foe).set_pools(100, 100);
    let foe_base_ms = s.view(foe).move_speed;
    let lion_mp0 = s.view(lion).mana;

    // 1. Slows enemy -30%, grants True Sight over Shadow Blade, empties mana -> +15% extra slow, breaks >1100u.
    s.hero(lion)
        .cast_on(AbilityId::MANA_DRAIN, foe)
        .until_cast();
    let slowed_ms = s.view(foe).move_speed;
    assert_eq!(slowed_ms, foe_base_ms.mul_ratio(70, 100));

    s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_completed();
    s.advance(ms(200));
    assert!(
        s.entity_of(lion, foe).is_some(),
        "Mana Drain grants True Sight"
    );
    // Capture MS while Shadow Blade (+20% MS) and Mana Drain (-30% MS) are both active with mana > 0.
    let ms_with_mana = s.view(foe).move_speed;

    s.wait_until(secs(3.0), "foe mana emptied", |s| s.view(foe).mana == 0);
    assert!(s.view(lion).mana > lion_mp0 + 80);
    s.wait_until(secs(0.5), "empty mana adds extra slow", |s| {
        s.view(foe).move_speed < ms_with_mana
    });

    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(1200, 0));
    s.advance(ms(100));
    assert!(
        !s.view(lion).is_channeling(),
        "exceeding 1100u breaks Mana Drain"
    );

    // 2. Ally transfer: grants MS bonus and transfers mana from Lion to ally.
    s.hero(lion).refresh();
    s.hero(ally).set_pools(100, 20);
    let ally_ms0 = s.view(ally).move_speed;
    let ally_mp0 = s.view(ally).mana;
    let lion_mp1 = s.view(lion).mana;
    s.hero(lion)
        .cast_on(AbilityId::MANA_DRAIN, ally)
        .until_cast();
    s.advance(secs(1.0));
    assert!(s.view(ally).move_speed > ally_ms0);
    assert!(s.view(ally).mana > ally_mp0 + 40);
    assert!(s.view(lion).mana < lion_mp1 - 30);
    s.hero(lion).stop();

    // 3. Shard: +2 extra enemy targets, +200 break distance (holds at 1200u), Debuff Immunity + 60% MR, destroys illusions.
    s.hero(lion)
        .shard()
        .talent(Talent::ManaDrainSlow)
        .talent(Talent::ManaDrainRate)
        .refresh();
    s.hero(foe)
        .at(ARENA_WEST + Vec2::from_ints(400, 0))
        .refresh()
        .item(ItemId::MANTA);
    s.hero(foe).use_item(ItemId::MANTA).until_completed();
    s.wait_until(
        secs(0.5),
        "Manta illusions appear for Shard Mana Drain",
        |s| s.view(foe).allied_illusions_of(HeroId::PUDGE).count() >= 2,
    );
    let mr0 = s.view(lion).magic_resist_bp();
    let foe2_mp0 = s.view(foe2).mana;
    let foe_pos = s.view(foe).pos;
    let target_id = s
        .view_of(lion)
        .units()
        .find(|u| u.hero == Some(HeroId::PUDGE) && u.pos.within(foe_pos, Fixed::from_int(10)))
        .expect("foe Pudge visible to Lion")
        .id;
    s.hero(lion)
        .cast_on(AbilityId::MANA_DRAIN, target_id)
        .until_cast();
    s.advance(ms(200));
    assert!(s.view(lion).is_debuff_immune());
    assert!(s.view(lion).magic_resist_bp() > mr0);
    assert!(
        s.view(foe).allied_illusions_of(HeroId::PUDGE).count() < 2,
        "destroys tethered illusion"
    );
    // Re-cast Shard Mana Drain once illusions pop so the secondary tether hits foe2.
    s.hero(lion).stop().refresh();
    s.hero(lion)
        .cast_on(AbilityId::MANA_DRAIN, foe)
        .until_cast();
    s.advance(ms(250));
    assert!(
        s.view(foe2).mana < foe2_mp0,
        "Shard tethers nearby enemy foe2"
    );
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(1200, 0));
    s.advance(ms(100));
    assert!(
        s.view(lion).is_channeling(),
        "Shard 1300u break distance holds at 1200u"
    );
}

#[test]
fn finger_of_death_delay_dodge_grace_stacks_scepter_melee_fist_and_alt_cast() {
    let (mut s, [lion, foe, foe_splash, foe_cleave, foe_alt]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::FINGER_OF_DEATH, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item(ItemId::CYCLONE),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(600, 0))
                .level(20),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(1200, 0))
                .level(20),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(0, 400)),
        ])
        .build();
    s.hold_and_disarm_all(&[foe, foe_splash, foe_cleave, foe_alt], secs(40.0));

    // 1. 0.25s delay dodged by Eul's invulnerability + Finger Punch melee override active on cast.
    let foe_hp0 = s.view(foe).hp;
    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, foe)
        .until_cast();
    assert_eq!(s.view(foe).hp, foe_hp0, "Finger damage delayed by 0.25s");
    assert_eq!(s.view(lion).attack_range, Fixed::from_int(250));
    assert_eq!(s.view(lion).move_speed, Fixed::from_int(320));
    s.hero(foe)
        .use_item_on(ItemId::CYCLONE, foe)
        .until_completed();
    s.advance(secs(0.4));
    assert_eq!(
        s.view(foe).hp,
        foe_hp0,
        "invulnerability dodges Finger of Death"
    );
    s.wait_for_status_end(foe, StatusFlags::INVULNERABLE, secs(3.0));

    // 2. Scepter splash + kill stack + melee cleave + L20 +20/kill retroactive punch damage.
    s.hero(lion).scepter().refresh();
    s.hero(foe).set_pools(10, 100);
    let splash_hp0 = s.view(foe_splash).hp;
    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, foe)
        .until_death_of(foe);
    assert!(s.view(foe_splash).hp < splash_hp0);
    let stacks = s
        .view(lion)
        .effect_stacks(EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER)
        .unwrap_or(0);
    assert_eq!(stacks, 1);

    // Cleave while Finger Punch is active.
    s.hero(foe_splash)
        .at(ARENA_WEST + Vec2::from_ints(200, 0))
        .hold();
    s.hero(foe_cleave)
        .at(ARENA_WEST + Vec2::from_ints(350, 0))
        .hold();
    let cleave_hp0 = s.view(foe_cleave).hp;
    s.hero(lion).attack(foe_splash).until_hit();
    s.hero(lion).stop();
    assert!(s.view(foe_cleave).hp < cleave_hp0);

    // L20 +20/kill retroactively boosts Finger Punch bonus damage.
    let dmg_before = s.view(lion).attack_damage;
    s.hero(lion).talent(Talent::FingerDamagePerKill);
    assert_eq!(s.view(lion).attack_damage - dmg_before, 20 * stacks as i32);

    // 3. Alt-cast (ToggleAuto) disables Finger Punch melee mode.
    s.wait_for_effect_end(lion, EffectId::LION_FINGER_PUNCH, secs(35.0));
    s.hero(lion)
        .toggle_auto(AbilityId::FINGER_OF_DEATH)
        .refresh();
    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, foe_alt)
        .until_cast();
    assert_eq!(
        s.view(lion).attack_range,
        Fixed::from_int(600),
        "alt-cast keeps ranged attacks"
    );
}

#[test]
fn to_hell_and_back_debuff_amp_and_respawn_spell_amp() {
    let (mut s, [lion, foe1, foe2]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(2.0))
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::HEX, 4)
                .learn(AbilityId::FINGER_OF_DEATH, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(0, 400))
                .item("item_nullifier"),
        ])
        .build();
    s.hold_and_disarm_all(&[lion, foe1, foe2], secs(20.0));

    // 1. Kill foe1 -> To Hell extends Hex duration by +20% (3.2s -> ~3.84s) while foe1 is dead.
    s.hero(foe1).set_pools(10, 100);
    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, foe1)
        .until_death_of(foe1);
    s.hero(lion).cast_on(AbilityId::HEX, foe2).until_cast();
    let hex_dur = s.view(foe2).effect_duration(EffectId::LION_VOODOO).unwrap();
    assert!(
        hex_dur > secs(3.6),
        "To Hell +20% debuff amp extends Hex ({hex_dur:?})"
    );

    // Once foe1 respawns, Hex returns to base 3.2s duration.
    s.wait_for_respawn(foe1, secs(3.0));
    s.wait_for_status_end(foe2, StatusFlags::HEXED, secs(5.0));
    s.hero(lion).refresh();
    s.hero(lion).cast_on(AbilityId::HEX, foe2).until_cast();
    let base_hex = s.view(foe2).effect_duration(EffectId::LION_VOODOO).unwrap();
    assert_duration_approx(
        base_hex,
        secs(3.2),
        ms(60),
        "To Hell ends on victim respawn",
    );

    // 2. Back From Hell: respawn grants buff, basic-dispellable by Nullifier, and cleared on kill.
    s.wait_for_status_end(foe2, StatusFlags::HEXED, secs(4.0));
    s.hero(lion).suicide();
    s.hero(lion).respawn().at(ARENA_WEST);
    assert!(
        s.view(lion)
            .has_effect(EffectId::LION_TO_HELL_AND_BACK_RESPAWN_BUFF)
    );

    s.hero(foe2).use_item_on("item_nullifier", lion).until_hit();
    assert!(
        !s.view(lion)
            .has_effect(EffectId::LION_TO_HELL_AND_BACK_RESPAWN_BUFF)
    );

    s.hero(lion).suicide();
    s.hero(lion).respawn().at(ARENA_WEST).refresh();
    assert!(
        s.view(lion)
            .has_effect(EffectId::LION_TO_HELL_AND_BACK_RESPAWN_BUFF)
    );
    s.hero(foe2).set_pools(10, 100);
    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, foe2)
        .until_death_of(foe2);
    assert!(
        !s.view(lion)
            .has_effect(EffectId::LION_TO_HELL_AND_BACK_RESPAWN_BUFF)
    );
}

#[test]
fn earth_spike_deals_damage_after_half_second_air_time_while_stunning_immediately() {
    let (mut s, [lion, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(1)
                .learn(AbilityId::EARTH_SPIKE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    let max_hp = s.view(foe).max_hp;
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, foe)
        .until_cast();
    s.wait_for_status(foe, StatusFlags::STUNNED, secs(1.5));
    let impact_t = s.game_time();
    assert_eq!(s.view(foe).hp, max_hp, "damage not dealt while airborne");

    s.wait_for_damage_on(lion, foe, secs(1.0));
    assert_duration_approx(
        s.game_time() - impact_t,
        secs(0.5),
        ms(40),
        "0.5s air time before damage",
    );

    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(2.0));
    assert_duration_approx(
        s.game_time() - impact_t,
        secs(1.3),
        ms(40),
        "total L1 stun is 1.3s",
    );
}

#[test]
fn finger_punch_applies_grace_debuff_to_primary_and_cleaved_enemy_heroes() {
    let (mut s, [lion, ally, foe, cleaved, distant]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::FINGER_OF_DEATH, 3),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(250, 200))
                .item(ItemId::DAGON_5),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(180, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(320, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(0, 500)),
        ])
        .build();
    s.hold_and_disarm_all(&[foe, cleaved, distant], secs(20.0));

    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, distant)
        .until_effect(lion, EffectId::LION_FINGER_PUNCH);
    s.hero(lion).attack(foe).until_hit();
    s.hero(lion).stop();

    assert!(s.view(foe).has_effect(EffectId::LION_FINGER_OF_DEATH_DELAY));
    assert!(
        s.view(cleaved)
            .has_effect(EffectId::LION_FINGER_OF_DEATH_DELAY)
    );

    // Ally finishes cleaved hero within 3s grace -> Lion gains a Finger kill stack.
    let stacks0 = s
        .view(lion)
        .effect_stacks(EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER)
        .unwrap_or(0);
    s.hero(cleaved).set_pools(1, 100);
    s.hero(ally)
        .use_item_on(ItemId::DAGON_5, cleaved)
        .until_death_of(cleaved);
    assert_eq!(
        s.view(lion)
            .effect_stacks(EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER),
        Some(stacks0 + 1)
    );
}

#[test]
fn earth_spike_overlapping_casts_within_air_time_both_deal_full_damage() {
    let (mut s, [lion, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::EARTH_SPIKE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(25),
        ])
        .build();
    s.hold_and_disarm_all(&[lion, foe], secs(10.0));
    let mark = s.checkpoint();
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, foe)
        .until_cast();
    s.wait_for_status(foe, StatusFlags::STUNNED, secs(1.5));
    s.hero(lion).refresh();
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, foe)
        .until_cast();
    s.wait_until(secs(2.0), "both Earth Spikes land", |s| {
        s.events_for(lion)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::EARTH_SPIKE))
            .count()
            == 2
    });
    assert!(
        s.events_for(lion)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::EARTH_SPIKE))
            .total()
            > 300
    );
}

#[test]
fn earth_spike_strong_dispel_during_air_time_deals_landing_damage_and_ends_stun() {
    let (mut s, [lion, foe, abaddon]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::EARTH_SPIKE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::ABADDON)
                .at(ARENA_WEST + Vec2::from_ints(400, 200))
                .level(7)
                .learn(AbilityId::APHOTIC_SHIELD, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[lion, foe, abaddon], secs(10.0));
    let max_hp = s.view(foe).max_hp;
    let mark = s.checkpoint();
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, foe)
        .until_cast();
    s.wait_for_status(foe, StatusFlags::STUNNED, secs(1.5));
    assert_eq!(s.view(foe).hp, max_hp);

    // Strong dispel ends knock-up early and fires unlanded Earth Spike damage immediately.
    s.hero(abaddon)
        .cast_on(AbilityId::APHOTIC_SHIELD, foe)
        .until_cast();
    assert!(!s.view(foe).is_stunned());
    assert!(
        s.events_for(lion)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::EARTH_SPIKE))
            .any()
    );
}

#[test]
fn hex_and_mana_drain_cast_at_eldwurms_edda_rank() {
    let (mut s1, [lion1, foe1]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::HEX, 4)
                .item(ItemId::ELDWURMS_EDDA),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s1.hold_all(&[lion1, foe1]);
    s1.hero(lion1).consume_edda(AbilityId::HEX);
    s1.hero(lion1).cast_on(AbilityId::HEX, foe1).until_cast();
    assert!(s1.view(foe1).is_hexed());

    let (mut s2, [lion2, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::MANA_DRAIN, 4)
                .item(ItemId::ELDWURMS_EDDA),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s2.hold_all(&[lion2, foe2]);
    s2.hero(lion2).consume_edda(AbilityId::MANA_DRAIN);
    s2.hero(lion2)
        .cast_on(AbilityId::MANA_DRAIN, foe2)
        .until_cast();
    assert!(s2.view(lion2).is_channeling());
}

#[test]
fn lion_finger_punch_does_not_credit_an_unmarked_dagon_kill() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [lion, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_dagon"),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(420, 0))
                .level(18),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(0, -320)),
        ])
        .build();
    s.hold_and_disarm_all(&[lion, axe, sven], secs(15.0));

    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, axe)
        .until_cast();
    s.advance(secs(0.8));
    assert_eq!(s.view(lion).attack_range.to_int(), 250);
    assert!(
        !s.view(lion)
            .has_effect(EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER)
    );

    s.hero(sven).set_pools(10, 100);
    let mark = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon", sven).until_hit();
    s.wait_for_death(sven, secs(0.5));
    s.events_for(lion)
        .since(mark)
        .damaged(sven)
        .by(Inflictor::Item(ItemId::DAGON))
        .assert_any();
    assert!(
        !s.view(lion)
            .has_effect(EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER)
    );
}

#[test]
fn lion_l25_aoe_hex_talent_allows_ground_target_cast() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [lion, axe]) = TestServer::arena_duel_at(HeroId::LION, HeroId::AXE, 300);
    s.hero(lion)
        .level(25)
        .learn(AbilityId::HEX, 1)
        .talent("special_bonus_unique_lion_4");
    s.hero(lion)
        .try_cast_on(AbilityId::HEX, east(ARENA_WEST, 360))
        .expect_accepted();
    s.wait_for_effect(axe, EffectId::LION_VOODOO, secs(0.5));
}

#[test]
fn lion_mana_drain_rejects_zero_mana_melee_creeps() {
    use bota_proto::AbilityId;
    use bota_proto::CreepTier;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [lion, _axe]) = TestServer::arena_duel_at(HeroId::LION, HeroId::AXE, 2000);
    s.hero(lion).learn(AbilityId::MANA_DRAIN, 1);
    let creep = s.spawn_demo_lane_creep(
        lion,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 250),
    );
    assert_eq!(s.unit_view(creep).max_mana, 0);
    let _ = s.hero(lion).try_cast_on(AbilityId::MANA_DRAIN, creep);
    s.advance(secs(0.5));
    assert!(!s.unit_view(creep).has_effect(EffectId::LION_MANA_DRAIN));
    assert_eq!(
        s.view(lion)
            .ability_cooldown_remaining(AbilityId::MANA_DRAIN),
        secs(0.0)
    );
}
