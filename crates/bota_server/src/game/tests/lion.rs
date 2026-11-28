//! Lion (npc_dota_hero_lion) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, NeutralAbility, Talent, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Fixed, HeroId, ItemId, Order, SlotId, Target, Team, Vec2,
};

use crate::game::{Dispel, DispelPower, Entity, Modifier, World, wire_id};

use super::hero_harness::{
    HeroTestFixture, cast_for, give_item, give_spell_block, grant_talent, hero_arena, hp_of,
    order_for, set_level_and_skills as set_lion_level_and_skills, spawn_seated, stats_of,
    step_ticks,
};

const EARTH_SPIKE: u8 = 0;
const HEX: u8 = 1;
const MANA_DRAIN: u8 = 2;
const FINGER_OF_DEATH: u8 = 3;

fn lion_arena(enemy_offset: i32) -> (World, Entity, Entity) {
    hero_arena(HeroId::LION, enemy_offset)
}

fn grant_scepter(world: &mut World, slot: usize) {
    world.seats[slot].upgrades.scepter_blessing = true;
    world.refresh_stats();
}

fn grant_shard(world: &mut World, slot: usize) {
    world.seats[slot].upgrades.shard = true;
    world.refresh_stats();
}

#[test]
fn lion_level_25_scaling_and_ms_talent() {
    let (mut world, lion, _) = lion_arena(500);
    set_lion_level_and_skills(&mut world, lion, 25, [4, 4, 4, 3]);
    let s25 = stats_of(&world, lion);
    assert_eq!(s25.max_hp, Fixed::from_int(1700));
    assert_eq!(s25.max_mana, Fixed::from_int(1311));
    assert_eq!(s25.damage, 29 + 103);

    grant_talent(&mut world, lion, Talent::MoveSpeed20);
    assert_eq!(stats_of(&world, lion).move_speed, Fixed::from_int(310));
}

#[test]
fn earth_spike_line_travel_aoe_stun_no_linkens_cone_and_range_talents() {
    let (mut world, lion, foe1) = lion_arena(400);
    set_lion_level_and_skills(&mut world, lion, 7, [4, 0, 0, 0]);
    let mid = world.pos(lion).expect("lion pos");
    // Second foe further down the line (within 650 + 275 = 925 travel distance)
    let foe2 = spawn_seated(
        &mut world,
        2,
        Team::Dire,
        HeroId::PUDGE,
        mid + Vec2::from_ints(800, 0),
    );
    // Third foe off to the side: outside 140 line width, inside 30° cone at x=600 (140 + 600*0.268 = 300)
    let foe_side = spawn_seated(
        &mut world,
        3,
        Team::Dire,
        HeroId::PUDGE,
        mid + Vec2::from_ints(600, 220),
    );
    // Give foe1 Linken's Spell Block — Earth Spike must NOT trigger it.
    give_spell_block(&mut world, foe1);
    // Keep foe_side stationary at (600, 220) so it does not walk into the 140u line.
    world.put_modifier(
        foe_side,
        Modifier::new(ModifierKind::Rooted, None, None, Some(100)),
    );
    world.refresh_stats();

    let hp1_before = hp_of(&world, foe1);
    let hp2_before = hp_of(&world, foe2);
    let hp_side_before = hp_of(&world, foe_side);

    // Cast Earth Spike via unit target on foe1!
    cast_for(&mut world, 0, EARTH_SPIKE, Target::Unit(wire_id(foe1)));
    // Cast point (0.3s = 9 ticks) + travel (~15 ticks to 800u) + 0.5s air time (15 ticks)
    step_ticks(&mut world, 45);

    assert!(
        hp_of(&world, foe1) < hp1_before,
        "foe1 must take Earth Spike damage"
    );
    assert!(
        hp_of(&world, foe2) < hp2_before,
        "foe2 along the 925u line must be hit"
    );
    assert_eq!(
        hp_of(&world, foe_side),
        hp_side_before,
        "foe_side outside 140 width must not be hit without L20 cone talent"
    );
    assert!(world.held(foe1), "foe1 must be stunned by Earth Spike");
    assert!(
        world
            .abilities
            .get(foe1)
            .expect("book")
            .slots
            .iter()
            .find(|s| s.id == NeutralAbility::SpellBlock.id())
            .expect("spell block")
            .cooldown
            == 0,
        "Earth Spike must NOT trigger Linken's Spell Block"
    );

    // Strong dispel removes Earth Spike stun, basic dispel does not.
    world.dispel(foe1, Dispel::Debuffs, DispelPower::Basic);
    assert!(
        world.held(foe1),
        "basic dispel must not remove Earth Spike stun"
    );
    world.dispel(foe1, Dispel::Debuffs, DispelPower::Strong);
    assert!(
        !world.held(foe1),
        "strong dispel must remove Earth Spike stun"
    );

    // Now test L20 30° cone talent + L25 +600 range talent!
    grant_talent(&mut world, lion, Talent::EarthSpikeCone);
    grant_talent(&mut world, lion, Talent::EarthSpikeRange);
    // Far foe at 1400u (within 1250 + 275 = 1525 travel distance!)
    let foe_far = spawn_seated(
        &mut world,
        4,
        Team::Dire,
        HeroId::PUDGE,
        mid + Vec2::from_ints(1400, 0),
    );
    world.refresh_stats();
    let hp_far_before = hp_of(&world, foe_far);

    // Reset cooldown & mana
    world.abilities.get_mut(lion).expect("book").slots[EARTH_SPIKE as usize].cooldown = 0;
    world.mana.get_mut(lion).expect("mp").mana = Fixed::from_int(1000);

    cast_for(
        &mut world,
        0,
        EARTH_SPIKE,
        Target::Pos(mid + Vec2::from_ints(1200, 0)),
    );
    step_ticks(&mut world, 55);

    assert!(
        hp_of(&world, foe_side) < hp_side_before,
        "L20 30° cone must hit foe_side at (600, 220)"
    );
    assert!(
        hp_of(&world, foe_far) < hp_far_before,
        "L25 +600 range must reach foe_far at 1400u"
    );
}

#[test]
fn hex_instant_cast_ms_120_controls_illusion_kill_linkens_and_talents() {
    let (mut world, lion, foe) = lion_arena(400);
    set_lion_level_and_skills(&mut world, lion, 15, [0, 4, 0, 0]);
    // Give foe Boots (+45 MS) and Sven's passive? Foe is Pudge; give Boots to verify Hex overrides MS to 120.
    give_item(&mut world, foe, SlotId(1), ItemId::BOOTS);
    assert!(stats_of(&world, foe).move_speed > Fixed::from_int(300));

    // Cast Hex — 0.0s cast point (instant on the cast tick!)
    cast_for(&mut world, 0, HEX, Target::Unit(wire_id(foe)));
    assert_eq!(
        stats_of(&world, foe).move_speed,
        Fixed::from_int(120),
        "Hex sets base MS to 120 even with Boots"
    );
    assert!(world.silenced(foe), "Hex silences");
    assert!(world.muted(foe), "Hex mutes items");
    assert!(world.disarmed(foe), "Hex disarms");
    assert!(!world.broken(foe), "Hex does NOT break passives in 7.42");

    // Haste Rune still overrides Hexed MS to 550!
    world.put_modifier(
        foe,
        Modifier::new(ModifierKind::RuneHaste, None, None, Some(30)),
    );
    world.refresh_stats();
    assert_eq!(
        stats_of(&world, foe).move_speed,
        Fixed::from_int(bota_core::HASTE_RUNE_SPEED),
        "Haste still applies while Hexed"
    );

    // L15 -2s Hex Cooldown talent
    assert_eq!(world.ability_cooldown(lion, AbilityId::HEX, 4), 12 * 30);
    grant_talent(&mut world, lion, Talent::HexCooldown);
    assert_eq!(world.ability_cooldown(lion, AbilityId::HEX, 4), 10 * 30);

    // Illusion instant kill + L25 +250 AoE Hex!
    grant_talent(&mut world, lion, Talent::HexAoe);
    let foe_pos = world.pos(foe).expect("pos");
    let illu = world.spawn_hero(
        Team::Dire,
        foe_pos + Vec2::from_ints(150, 0),
        SlotId(1),
        HeroId::PUDGE,
    );
    super::support::put_from(&mut world, illu, ModifierKind::Illusion, foe, 300);
    let foe2 = spawn_seated(
        &mut world,
        2,
        Team::Dire,
        HeroId::PUDGE,
        foe_pos + Vec2::from_ints(0, 200),
    );
    world.refresh_stats();

    world.abilities.get_mut(lion).expect("book").slots[HEX as usize].cooldown = 0;
    world.mana.get_mut(lion).expect("mp").mana = Fixed::from_int(1000);
    cast_for(&mut world, 0, HEX, Target::Unit(wire_id(foe)));
    step_ticks(&mut world, 1);

    assert!(!world.alive(illu), "Hex must instantly destroy illusions");
    assert!(
        world.silenced(foe2),
        "L25 +250 AoE Hex must hex nearby foe2"
    );

    // Linken's blocks Hex on primary target.
    give_spell_block(&mut world, foe2);
    world.dispel(foe2, Dispel::Debuffs, DispelPower::Strong);
    world.abilities.get_mut(lion).expect("book").slots[HEX as usize].cooldown = 0;
    cast_for(&mut world, 0, HEX, Target::Unit(wire_id(foe2)));
    assert!(!world.silenced(foe2), "Linken's must block Hex");
}

#[test]
fn mana_drain_enemy_ally_empty_slow_true_sight_illusion_break_and_shard() {
    let (mut world, lion, foe) = lion_arena(400);
    set_lion_level_and_skills(&mut world, lion, 15, [0, 0, 4, 0]);
    world.mana.get_mut(lion).expect("mp").mana = Fixed::from_int(50);
    world.mana.get_mut(foe).expect("mp").mana = Fixed::from_int(120);
    // Give foe Invisibility Rune already faded to verify True Sight reveal while drained!
    world.put_modifier(
        foe,
        Modifier {
            kind: ModifierKind::RuneInvisibility,
            source: Some(foe),
            inflictor: None,
            ticks_left: Some(200),
            ticks_total: Some(400),
            breakable: false,
            cached_radius: None,
            allegiance: None,
            pierces_immunity: false,
            move_speed_bp: 0,
            echo_stomp_sleep: None,
            runtime: None,
        },
    );
    // Wait — Mana Drain can't target already-invis units, so cast before invis fades, then verify it reveals!
    world.take_modifier(foe, ModifierKind::RuneInvisibility, Some(foe));
    world.refresh_stats();

    let foe_base_ms = stats_of(&world, foe).move_speed;
    cast_for(&mut world, 0, MANA_DRAIN, Target::Unit(wire_id(foe)));
    // Cast point 0.3s (9 ticks) + 1.0s (30 ticks) = 120 mana drained!
    step_ticks(&mut world, 10);
    // Verify enemy slow (-30% at L4)
    let slowed_ms = stats_of(&world, foe).move_speed;
    assert!(slowed_ms < foe_base_ms, "Mana Drain must slow enemy");

    // Apply faded invisibility while tethered: Mana Drain's True Sight must keep `hides == false`!
    world.put_modifier(
        foe,
        Modifier {
            kind: ModifierKind::RuneInvisibility,
            source: Some(foe),
            inflictor: None,
            ticks_left: Some(200),
            ticks_total: Some(400),
            breakable: false,
            cached_radius: None,
            allegiance: None,
            pierces_immunity: false,
            move_speed_bp: 0,
            echo_stomp_sleep: None,
            runtime: None,
        },
    );
    world.refresh_stats();
    assert!(!stats_of(&world, foe).hides, "Mana Drain grants True Sight");

    // Let drain empty foe's 120 mana (1.0s = 30 ticks) -> Lion gains 120 mana and foe gets extra +15% empty slow!
    step_ticks(&mut world, 35);
    assert_eq!(world.mana.get(foe).expect("mp").mana, Fixed::ZERO);
    assert!(
        world.mana.get(lion).expect("mp").mana >= Fixed::from_int(165),
        "Lion must gain drained mana"
    );
    let empty_slowed_ms = stats_of(&world, foe).move_speed;
    assert!(
        empty_slowed_ms < slowed_ms,
        "Empty mana must apply extra +15% slow (was {slowed_ms:?}, now {empty_slowed_ms:?})"
    );

    // Moving enemy beyond 1100 break distance breaks channel!
    let lion_pos = world.pos(lion).expect("pos");
    world.transform.get_mut(foe).expect("t").pos = lion_pos + Vec2::from_ints(1200, 0);
    step_ticks(&mut world, 2);
    assert!(
        !world.mana_drain.contains(lion),
        "exceeding 1100u must break Mana Drain"
    );

    // Ally transfer (50% mana rate + 50% MS bonus)
    let ally = spawn_seated(
        &mut world,
        2,
        Team::Radiant,
        HeroId::SVEN,
        lion_pos + Vec2::from_ints(300, 0),
    );
    world.refresh_stats();
    world.mana.get_mut(lion).expect("mp").mana = Fixed::from_int(300);
    world.mana.get_mut(ally).expect("mp").mana = Fixed::from_int(50);
    world.abilities.get_mut(lion).expect("book").slots[MANA_DRAIN as usize].cooldown = 0;
    let ally_base_ms = stats_of(&world, ally).move_speed;

    cast_for(&mut world, 0, MANA_DRAIN, Target::Unit(wire_id(ally)));
    step_ticks(&mut world, 40); // cast point + ~1s
    assert!(
        stats_of(&world, ally).move_speed > ally_base_ms,
        "Ally Mana Drain must grant +50% of MS value as bonus MS"
    );
    assert!(
        world.mana.get(ally).expect("mp").mana >= Fixed::from_int(100),
        "Ally Mana Drain must transfer mana from Lion to ally"
    );
    assert!(
        world.mana.get(lion).expect("mp").mana < Fixed::from_int(260),
        "Lion must spend mana when transferring to ally"
    );

    // Shard: +2 extra enemy targets, +200 break distance, Debuff Immunity + 60% MR, plus L10/L15 talents & illusion kill!
    world.cancel_action(lion);
    grant_shard(&mut world, 0);
    grant_talent(&mut world, lion, Talent::ManaDrainSlow);
    grant_talent(&mut world, lion, Talent::ManaDrainRate);
    world.transform.get_mut(foe).expect("t").pos = lion_pos + Vec2::from_ints(400, 0);
    world.mana.get_mut(foe).expect("mp").mana = Fixed::from_int(300);
    let foe2 = spawn_seated(
        &mut world,
        3,
        Team::Dire,
        HeroId::PUDGE,
        lion_pos + Vec2::from_ints(500, 100),
    );
    let illu = world.spawn_hero(
        Team::Dire,
        lion_pos + Vec2::from_ints(500, -100),
        SlotId(1),
        HeroId::PUDGE,
    );
    super::support::put_from(&mut world, illu, ModifierKind::Illusion, foe, 300);
    world.refresh_stats();
    let lion_mr_before = stats_of(&world, lion).magic_resist_bp;
    world.abilities.get_mut(lion).expect("book").slots[MANA_DRAIN as usize].cooldown = 0;

    cast_for(&mut world, 0, MANA_DRAIN, Target::Unit(wire_id(foe)));
    step_ticks(&mut world, 15);
    assert!(
        stats_of(&world, lion).spell_immune,
        "Shard Mana Drain grants Debuff Immunity while channeling"
    );
    assert!(
        stats_of(&world, lion).magic_resist_bp > lion_mr_before,
        "Shard Mana Drain grants +60% magic resist while channeling"
    );
    assert!(
        !world.alive(illu),
        "Mana Drain must destroy tethered enemy illusion"
    );
    assert!(
        world.mana.get(foe2).expect("mp").mana < stats_of(&world, foe2).max_mana,
        "Shard must tether extra nearby enemy foe2"
    );
    // Verify 1200u does NOT break with Shard (1300 break distance)!
    world.transform.get_mut(foe).expect("t").pos = lion_pos + Vec2::from_ints(1200, 0);
    step_ticks(&mut world, 2);
    assert!(
        world.mana_drain.contains(lion),
        "Shard 1300u break distance must hold at 1200u"
    );
}

#[test]
fn finger_of_death_delay_dodge_grace_stacks_scepter_melee_fist_and_alt_cast() {
    let (mut world, lion, foe) = lion_arena(400);
    set_lion_level_and_skills(&mut world, lion, 18, [0, 0, 0, 3]);
    let mid = world.pos(lion).expect("pos");

    // 1. Test 0.25s delay + invuln dodge!
    let foe_hp_before = hp_of(&world, foe);
    cast_for(&mut world, 0, FINGER_OF_DEATH, Target::Unit(wire_id(foe)));
    // After cast point (9 ticks), delay marker is on foe, damage hasn't landed yet!
    step_ticks(&mut world, 10);
    assert_eq!(
        hp_of(&world, foe),
        foe_hp_before,
        "Finger damage must be delayed by 0.25s"
    );
    // Verify built-in melee fist buff is active immediately on cast!
    let s_punch = stats_of(&world, lion);
    assert_eq!(
        s_punch.projectile_speed, None,
        "Finger Punch overrides attack to melee"
    );
    assert_eq!(
        s_punch.attack_range,
        Fixed::from_int(250),
        "Finger Punch range = 250"
    );
    assert_eq!(
        s_punch.move_speed,
        Fixed::from_int(320),
        "Finger Punch grants +30 MS"
    );

    // Make foe invulnerable during delay -> damage is dodged!
    super::support::put_from(&mut world, foe, ModifierKind::Shielded, foe, 20);
    world.refresh_stats();
    step_ticks(&mut world, 10);
    assert_eq!(
        hp_of(&world, foe),
        foe_hp_before,
        "Invulnerability during 0.25s delay must dodge Finger of Death"
    );
    world.take_modifier(foe, ModifierKind::Shielded, Some(foe));

    // 2. Test Scepter (+100 dmg, 325 AoE splash, +10s punch, 50% cleave) + 3s grace period kill stack + L20 +20/kill!
    grant_scepter(&mut world, 0);
    let foe_splash = spawn_seated(
        &mut world,
        2,
        Team::Dire,
        HeroId::PUDGE,
        mid + Vec2::from_ints(600, 0), // 200u from foe, within 325 Scepter splash!
    );
    world.refresh_stats();
    world.health.get_mut(foe).expect("hp").hp = Fixed::from_int(100);
    let splash_hp_before = hp_of(&world, foe_splash);
    world.abilities.get_mut(lion).expect("book").slots[FINGER_OF_DEATH as usize].cooldown = 0;
    world.mana.get_mut(lion).expect("mp").mana = Fixed::from_int(2000);

    cast_for(&mut world, 0, FINGER_OF_DEATH, Target::Unit(wire_id(foe)));
    step_ticks(&mut world, 20);
    assert!(!world.alive(foe), "Finger must kill low-HP foe");
    assert!(
        hp_of(&world, foe_splash) < splash_hp_before,
        "Scepter Finger must splash to foe_splash within 325u"
    );
    let stacks = world
        .modifiers
        .get(lion)
        .expect("mods")
        .count_of(ModifierKind::finger_kills);
    assert_eq!(
        stacks, 1,
        "Killing hero with Finger must grant +1 permanent stack"
    );

    // Test melee cleave while Finger Punch is active!
    let foe_cleave = spawn_seated(
        &mut world,
        3,
        Team::Dire,
        HeroId::PUDGE,
        mid + Vec2::from_ints(350, 0),
    );
    world.transform.get_mut(foe_splash).expect("t").pos = mid + Vec2::from_ints(200, 0);
    world.refresh_stats();
    let cleave_hp_before = hp_of(&world, foe_cleave);
    order_for(
        &mut world,
        0,
        Order::Attack {
            target: Target::Unit(wire_id(foe_splash)),
        },
    );
    step_ticks(&mut world, 25);
    assert!(
        hp_of(&world, foe_cleave) < cleave_hp_before,
        "Empowered melee fist must cleave nearby enemies"
    );

    // Test L20 +20 damage per kill retroactive scaling in punch bonus damage!
    let stacks_now = world
        .modifiers
        .get(lion)
        .expect("mods")
        .count_of(ModifierKind::finger_kills);
    assert!(
        stacks_now >= 1,
        "Lion must retain Finger kill stacks (got {stacks_now})"
    );
    let dmg_before_l20 = stats_of(&world, lion).damage;
    grant_talent(&mut world, lion, Talent::FingerDamagePerKill);
    let dmg_after_l20 = stats_of(&world, lion).damage;
    assert_eq!(
        dmg_after_l20 - dmg_before_l20,
        20 * stacks_now as i32,
        "L20 +20/kill must retroactively boost Finger Punch bonus damage by 20 per stack"
    );

    // 3. Test Order::ToggleAuto disabling melee fist!
    let foe_alt = spawn_seated(
        &mut world,
        4,
        Team::Dire,
        HeroId::PUDGE,
        mid + Vec2::from_ints(400, 0),
    );
    world.take_modifier(
        lion,
        ModifierKind::FingerPunch {
            level: 0,
            cleave_pct: 0,
        },
        Some(lion),
    );
    world.refresh_stats();
    order_for(
        &mut world,
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(FINGER_OF_DEATH),
        },
    );
    assert!(world.ability_auto_cast(lion, AbilityId::FINGER_OF_DEATH));
    world.abilities.get_mut(lion).expect("book").slots[FINGER_OF_DEATH as usize].cooldown = 0;
    world.mana.get_mut(lion).expect("mp").mana = Fixed::from_int(2000);
    cast_for(
        &mut world,
        0,
        FINGER_OF_DEATH,
        Target::Unit(wire_id(foe_alt)),
    );
    step_ticks(&mut world, 15);
    assert_eq!(
        stats_of(&world, lion).projectile_speed,
        Some(Fixed::from_int(900)),
        "Alt-cast toggled ON must disable Finger Punch melee mode"
    );
}

#[test]
fn to_hell_and_back_debuff_amp_and_respawn_spell_amp() {
    let (mut world, lion, foe1) = lion_arena(400);
    set_lion_level_and_skills(&mut world, lion, 18, [0, 4, 0, 3]);
    let mid = world.pos(lion).expect("pos");
    let foe2 = spawn_seated(
        &mut world,
        2,
        Team::Dire,
        HeroId::PUDGE,
        mid + Vec2::from_ints(0, 400),
    );
    world.refresh_stats();

    // 1. Kill foe1 -> Lion gains To Hell (+20% debuff amp) while foe1 is dead!
    world.health.get_mut(foe1).expect("hp").hp = Fixed::from_int(100);
    cast_for(&mut world, 0, FINGER_OF_DEATH, Target::Unit(wire_id(foe1)));
    step_ticks(&mut world, 20);
    assert!(!world.alive(foe1));
    assert_eq!(
        stats_of(&world, lion).debuff_amp_pct,
        20,
        "To Hell must grant +20% debuff duration amp while victim is dead"
    );

    // Cast Hex on foe2 -> base 3.2s (96 ticks) * 1.20 = 115 ticks!
    cast_for(&mut world, 0, HEX, Target::Unit(wire_id(foe2)));
    let hex_ticks = world
        .modifiers
        .get(foe2)
        .expect("mods")
        .active()
        .find_map(|m| matches!(m.kind, ModifierKind::Hexed { .. }).then_some(m.ticks_left?))
        .expect("hex modifier");
    assert!(
        hex_ticks > rules::HEX_DURATION_TICKS[3],
        "To Hell +20% debuff amp must extend Hex duration (base {}, got {hex_ticks})",
        rules::HEX_DURATION_TICKS[3]
    );

    // Respawn foe1 -> To Hell buff expires!
    world.seats[1].respawn_left = 1;
    step_ticks(&mut world, 2);
    assert_eq!(
        stats_of(&world, lion).debuff_amp_pct,
        0,
        "To Hell must expire once killed enemy hero respawns"
    );

    // 2. Back From Hell: when Lion respawns, Lion gets +15% spell amp for 90s, cleared on kill/assist!
    world.seats[0].respawn_left = 1;
    world.raise_fallen_hero(0, mid);
    assert_eq!(
        stats_of(&world, lion).spell_amp_pct,
        15,
        "Back From Hell must grant +15% spell amp on respawn"
    );

    // Back From Hell respawn buff is basic-dispellable (e.g. Nullifier).
    world.dispel(lion, Dispel::Buffs, DispelPower::Basic);
    world.refresh_stats();
    assert_eq!(
        stats_of(&world, lion).spell_amp_pct,
        0,
        "Basic dispel must purge Back From Hell respawn buff"
    );
    assert!(
        !world.modifiers.get(lion).expect("mods").active().any(|m| {
            m.kind.effect_id() == bota_proto::EffectId::LION_TO_HELL_AND_BACK_RESPAWN_BUFF
        }),
        "modifier_lion_to_hell_and_back_respawn_buff must be removed by basic dispel"
    );

    // Re-apply on respawn, then verify getting a kill also clears Back From Hell immediately!
    world.seats[0].respawn_left = 1;
    world.raise_fallen_hero(0, mid);
    assert_eq!(stats_of(&world, lion).spell_amp_pct, 15);

    // Getting a kill clears Back From Hell immediately!
    world.health.get_mut(foe2).expect("hp").hp = Fixed::from_int(100);
    world.abilities.get_mut(lion).expect("book").slots[FINGER_OF_DEATH as usize].cooldown = 0;
    world.mana.get_mut(lion).expect("mp").mana = Fixed::from_int(2000);
    cast_for(&mut world, 0, FINGER_OF_DEATH, Target::Unit(wire_id(foe2)));
    step_ticks(&mut world, 20);
    assert!(!world.alive(foe2));
    assert_eq!(
        stats_of(&world, lion).spell_amp_pct,
        0,
        "Back From Hell must be removed immediately when Lion gets a kill"
    );
}

#[test]
fn earth_spike_deals_damage_after_half_second_air_time_while_stunning_immediately() {
    let mut f = HeroTestFixture::new(HeroId::LION, 400);
    f.set_level_and_skills(f.hero, 1, [1, 0, 0, 0]);
    let max_hp = f.max_hp(f.foe);
    assert_eq!(f.hp(f.foe), max_hp);

    f.cast(0, EARTH_SPIKE, Target::Unit(wire_id(f.foe)));

    // Step until Earth Spike first impacts foe (stun applied immediately).
    let mut impact_tick = None;
    for _ in 0..40 {
        f.step(1);
        if f.world.held(f.foe) {
            impact_tick = Some(f.world.tick);
            break;
        }
    }
    let impact_tick = impact_tick.expect("Earth Spike must stun foe on impact");
    assert_eq!(
        f.hp(f.foe),
        max_hp,
        "damage must NOT be dealt on impact tick (victim is still in 0.5s knock-up)"
    );

    // 14 ticks later (t + 14): still airborne, still full HP, still stunned.
    f.step(rules::EARTH_SPIKE_AIR_TIME_TICKS - 1);
    assert!(f.world.held(f.foe));
    assert_eq!(
        f.hp(f.foe),
        max_hp,
        "damage must not fire before full 0.5s (15-tick) air time completes"
    );

    // Tick t + 15: victim lands -> Earth Spike damage fires!
    f.step(1);
    assert!(
        f.hp(f.foe) < max_hp,
        "Earth Spike damage must fire on landing tick t + 15"
    );

    // Verify total stun duration is exact L1 duration (1.3s = 39 ticks), not stun + 0.5s.
    let mut stun_end_tick = None;
    for _ in 0..50 {
        f.step(1);
        if !f.world.held(f.foe) {
            stun_end_tick = Some(f.world.tick);
            break;
        }
    }
    let stun_end_tick = stun_end_tick.expect("Earth Spike stun must expire");
    assert_eq!(
        stun_end_tick - impact_tick,
        rules::EARTH_SPIKE_STUN_TICKS[0],
        "total stun duration must remain exact L1 1.3s (39 ticks), not stun + 0.5s"
    );
}

#[test]
fn finger_punch_applies_grace_debuff_to_primary_and_cleaved_enemy_heroes() {
    let mut f = HeroTestFixture::new(HeroId::LION, 180);
    f.set_level_and_skills(f.hero, 18, [0, 0, 0, 3]);
    let cleaved = f.spawn_seated(2, Team::Dire, HeroId::PUDGE, (320, 0));
    let ally = f.spawn_seated(3, Team::Radiant, HeroId::SVEN, (250, 200));

    // Cast Finger of Death on an off-side hero to activate Finger Punch without touching foe/cleaved.
    let distant = f.spawn_seated(4, Team::Dire, HeroId::PUDGE, (0, 500));
    f.cast(0, FINGER_OF_DEATH, Target::Unit(wire_id(distant)));
    f.step(15);
    assert!(
        f.has_modifier(f.hero, |m| matches!(
            m.kind,
            ModifierKind::FingerPunch { .. }
        )),
        "Finger Punch must be active"
    );

    // Attack primary foe with Finger Punch while `cleaved` stands in the cleave cone behind.
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(25);

    assert!(
        f.wears(f.foe, ModifierKind::FingerOfDeathGrace),
        "primary hero struck by Finger Punch must receive 3.0s FingerOfDeathGrace"
    );
    assert!(
        f.wears(cleaved, ModifierKind::FingerOfDeathGrace),
        "cleaved enemy hero struck by Finger Punch must receive 3.0s FingerOfDeathGrace"
    );

    // Kill the cleaved hero via ally (non-Lion) damage within 3.0s -> Lion still gains a stack!
    let stacks_before = f
        .world
        .modifiers
        .get(f.hero)
        .map_or(0, |m| m.count_of(ModifierKind::finger_kills));
    f.world.health.get_mut(cleaved).expect("hp").hp = Fixed::from_int(1);
    f.world
        .push_hit(Some(ally), cleaved, 500, bota_proto::DamageKind::Pure, None);
    f.step(2);
    assert!(!f.world.alive(cleaved));
    let stacks_after = f
        .world
        .modifiers
        .get(f.hero)
        .map_or(0, |m| m.count_of(ModifierKind::finger_kills));
    assert_eq!(
        stacks_after,
        stacks_before + 1,
        "Lion must gain a Finger of Death kill stack when a Finger-Punch-cleaved hero dies within 3.0s"
    );
}

#[test]
fn earth_spike_overlapping_casts_within_air_time_both_deal_full_damage() {
    let mut f = HeroTestFixture::new(HeroId::LION, 400);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0]);
    f.world.level.insert(f.foe, crate::game::Level(25));
    f.world.refresh_stats();
    let max_hp = f.max_hp(f.foe);
    f.world.health.get_mut(f.foe).expect("hp").hp = max_hp;

    // First Earth Spike cast; step until impact tick.
    f.cast(0, EARTH_SPIKE, Target::Unit(wire_id(f.foe)));
    for _ in 0..40 {
        f.step(1);
        if f.world.held(f.foe) {
            break;
        }
    }
    assert!(f.world.held(f.foe));
    assert_eq!(f.hp(f.foe), max_hp);

    // 2 ticks later (well within 15-tick air time), reset cooldown and cast a second Earth Spike.
    f.step(2);
    f.world.abilities.get_mut(f.hero).expect("book").slots[EARTH_SPIKE as usize].cooldown = 0;
    f.world.mana.get_mut(f.hero).expect("mp").mana = Fixed::from_int(1000);
    f.cast(0, EARTH_SPIKE, Target::Unit(wire_id(f.foe)));

    // Step until both spikes have landed.
    f.step(40);
    let total_lost = (max_hp - f.hp(f.foe)).to_int();
    // L4 Earth Spike is 260 magical -> with Pudge's 25% MR (~195 each), two spikes deal ~390 > 260.
    assert!(
        total_lost > 300,
        "overlapping Earth Spikes within 0.5s air time must BOTH deal full landing damage (lost {total_lost})"
    );
}

#[test]
fn earth_spike_strong_dispel_during_air_time_deals_landing_damage_and_ends_stun() {
    let mut f = HeroTestFixture::new(HeroId::LION, 400);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0]);
    let max_hp = f.max_hp(f.foe);

    f.cast(0, EARTH_SPIKE, Target::Unit(wire_id(f.foe)));
    for _ in 0..40 {
        f.step(1);
        if f.world.held(f.foe) {
            break;
        }
    }
    assert!(f.world.held(f.foe));
    assert_eq!(f.hp(f.foe), max_hp, "still airborne before dispel");

    // Strong dispel ends the knock-up early and fires the unlanded Earth Spike damage.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Strong);
    f.step(1);
    assert!(!f.world.held(f.foe), "strong dispel must end stun");
    assert!(
        f.hp(f.foe) < max_hp,
        "strong dispel during 0.5s air time must deal pending landing damage"
    );
}

/// Eldwurm's Edda lifts Hex and Mana Drain to a fifth rank, the zero-based rank `4` their
/// guards admit: both still go out at that rank.
#[test]
fn hex_and_mana_drain_cast_at_eldwurms_edda_rank() {
    let (mut world, lion, foe) = lion_arena(400);
    set_lion_level_and_skills(&mut world, lion, 15, [0, 4, 0, 0]);
    super::hero_harness::consume_edda(&mut world, lion, AbilityId::HEX);
    cast_for(&mut world, 0, HEX, Target::Unit(wire_id(foe)));
    assert!(world.silenced(foe), "Edda's Hex lands");

    let (mut world, lion, foe) = lion_arena(400);
    set_lion_level_and_skills(&mut world, lion, 15, [0, 0, 4, 0]);
    super::hero_harness::consume_edda(&mut world, lion, AbilityId::MANA_DRAIN);
    cast_for(&mut world, 0, MANA_DRAIN, Target::Unit(wire_id(foe)));
    step_ticks(&mut world, 10);
    assert!(world.is_channelling(lion), "Edda's Mana Drain channels");
}
