//! Lion (npc_dota_hero_lion) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, NeutralAbility, Talent, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot, Target, Team, Vec2,
};

use crate::game::{
    AbilityState, Command, Dispel, DispelPower, Entity, ItemStack, Level, Modifier, Seat, World,
    wire_id,
};

const EARTH_SPIKE: u8 = 0;
const HEX: u8 = 1;
const MANA_DRAIN: u8 = 2;
const FINGER_OF_DEATH: u8 = 3;

fn spawn_seated(world: &mut World, slot: u8, team: Team, hero: HeroId, at: Vec2) -> Entity {
    let unit = world.spawn_hero(team, at, SlotId(slot), hero);
    let mut seat = Seat::new(SlotId(slot), team, hero, 0, rules::STASH_SLOTS);
    seat.unit = Some(unit);
    world.seats.push(seat);
    unit
}

fn lion_arena(enemy_offset: i32) -> (World, Entity, Entity) {
    let mut world = World::new();
    world.all_vision = true;
    let mid = Vec2::from_ints(9000, 9000);
    let lion = spawn_seated(&mut world, 0, Team::Radiant, HeroId::LION, mid);
    let foe = spawn_seated(
        &mut world,
        1,
        Team::Dire,
        HeroId::PUDGE,
        mid + Vec2::from_ints(enemy_offset, 0),
    );
    world.refresh_stats();
    world.refresh_sight();
    (world, lion, foe)
}

fn order_for(world: &mut World, slot: u8, order: Order) {
    world.advance_trusted(&[Command {
        slot: SlotId(slot),
        unit: None,
        order,
        queue: false,
        seq: 0,
    }]);
    assert!(
        world.refused.is_empty(),
        "order {order:?} refused: {:?}",
        world.refused
    );
}

fn give_item(world: &mut World, unit: Entity, owner: SlotId, item: ItemId) {
    let stack = ItemStack::bought(item, owner, world.tick).expect("valid item");
    let bag = world.inventory.get_mut(unit).expect("inventory");
    let slot = bag
        .slots
        .iter_mut()
        .take(rules::INVENTORY_SLOTS)
        .find(|s| s.is_none())
        .expect("bag space");
    *slot = Some(stack);
    world.refresh_stats();
}

fn set_lion_level_and_skills(world: &mut World, lion: Entity, hero_level: u8, skills: [u8; 4]) {
    world.level.insert(lion, Level(hero_level));
    if let Some(seat) = world.seats.iter_mut().find(|s| s.unit == Some(lion)) {
        seat.level = hero_level;
    }
    if let Some(book) = world.abilities.get_mut(lion) {
        for (i, &lvl) in skills.iter().enumerate() {
            if let Some(slot) = book.slots.get_mut(i) {
                slot.level = lvl;
            }
        }
    }
    world.refresh_stats();
    if let Some(stats) = world.stats.get(lion).copied() {
        if let Some(hp) = world.health.get_mut(lion) {
            hp.hp = stats.max_hp;
        }
        if let Some(mp) = world.mana.get_mut(lion) {
            mp.mana = stats.max_mana;
        }
    }
}

fn grant_talent(world: &mut World, hero: Entity, talent: Talent) {
    let book = world.abilities.get_mut(hero).expect("book");
    let tree = book.tree.expect("talent tree");
    let idx = tree
        .iter()
        .position(|&t| t == talent)
        .expect("talent in hero tree");
    book.talents = book.talents.with(TalentSlot(idx as u8));
    world.refresh_stats();
}

fn grant_scepter(world: &mut World, slot: usize) {
    world.seats[slot].upgrades.scepter_blessing = true;
    world.refresh_stats();
}

fn grant_shard(world: &mut World, slot: usize) {
    world.seats[slot].upgrades.shard = true;
    world.refresh_stats();
}

fn give_spell_block(world: &mut World, unit: Entity) {
    if let Some(book) = world.abilities.get_mut(unit) {
        book.slots.push(AbilityState {
            id: NeutralAbility::SpellBlock.id(),
            level: 1,
            cooldown: 0,
            auto_cast: false,
        });
    }
}

fn step_ticks(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.advance_trusted(&[]);
    }
}

#[test]
fn lion_level_1_and_25_stats_match_dota_742() {
    let (mut world, lion, _) = lion_arena(500);
    let s1 = *world.stats.get(lion).expect("stats");
    assert_eq!(s1.max_hp, Fixed::from_int(560), "L1 HP = 200 + 18*20");
    assert_eq!(s1.max_mana, Fixed::from_int(303), "L1 Mana = 75 + 19*12");
    assert_eq!(s1.move_speed, Fixed::from_int(290), "L1 MS = 290");
    assert_eq!(
        s1.attack_speed,
        Fixed::from_int(115 + 18),
        "L1 AS = BaseAttackSpeed(115) + AGI(18)"
    );
    assert_eq!(s1.damage, 48, "L1 min dmg = 29 + 19 INT");
    assert_eq!(s1.damage + s1.damage_spread, 54, "L1 max dmg = 35 + 19 INT");
    assert_eq!(s1.attack_range, Fixed::from_int(600));
    assert_eq!(s1.projectile_speed, Some(Fixed::from_int(900)));

    set_lion_level_and_skills(&mut world, lion, 25, [4, 4, 4, 3]);
    let s25 = *world.stats.get(lion).expect("stats");
    // STR = 18 + 24*2.4 = 75.6 -> floor 75 -> HP = 200 + 75*20 = 1700
    assert_eq!(s25.max_hp, Fixed::from_int(1700));
    // INT = 19 + 24*3.5 = 103.0 -> Mana = 75 + 103*12 = 1311
    assert_eq!(s25.max_mana, Fixed::from_int(1311));
    assert_eq!(s25.damage, 29 + 103);

    // L10 +20 MS talent
    grant_talent(&mut world, lion, Talent::MoveSpeed20);
    assert_eq!(
        world.stats.get(lion).expect("stats").move_speed,
        Fixed::from_int(310)
    );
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
    world.refresh_stats();

    let hp1_before = world.health.get(foe1).expect("hp").hp;
    let hp2_before = world.health.get(foe2).expect("hp").hp;
    let hp_side_before = world.health.get(foe_side).expect("hp").hp;

    // Cast Earth Spike via unit target on foe1!
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(EARTH_SPIKE),
            target: Target::Unit(wire_id(foe1)),
        },
    );
    // Cast point (0.3s = 9 ticks) + travel (~10 ticks)
    step_ticks(&mut world, 25);

    assert!(
        world.health.get(foe1).expect("hp").hp < hp1_before,
        "foe1 must take Earth Spike damage"
    );
    assert!(
        world.health.get(foe2).expect("hp").hp < hp2_before,
        "foe2 along the 925u line must be hit"
    );
    assert_eq!(
        world.health.get(foe_side).expect("hp").hp,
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
    let hp_far_before = world.health.get(foe_far).expect("hp").hp;

    // Reset cooldown & mana
    world.abilities.get_mut(lion).expect("book").slots[EARTH_SPIKE as usize].cooldown = 0;
    world.mana.get_mut(lion).expect("mp").mana = Fixed::from_int(1000);

    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(EARTH_SPIKE),
            target: Target::Pos(mid + Vec2::from_ints(1200, 0)),
        },
    );
    step_ticks(&mut world, 30);

    assert!(
        world.health.get(foe_side).expect("hp").hp < hp_side_before,
        "L20 30° cone must hit foe_side at (600, 220)"
    );
    assert!(
        world.health.get(foe_far).expect("hp").hp < hp_far_before,
        "L25 +600 range must reach foe_far at 1400u"
    );
}

#[test]
fn hex_instant_cast_ms_120_controls_illusion_kill_linkens_and_talents() {
    let (mut world, lion, foe) = lion_arena(400);
    set_lion_level_and_skills(&mut world, lion, 15, [0, 4, 0, 0]);
    // Give foe Boots (+45 MS) and Sven's passive? Foe is Pudge; give Boots to verify Hex overrides MS to 120.
    give_item(&mut world, foe, SlotId(1), ItemId::BOOTS);
    assert!(world.stats.get(foe).expect("stats").move_speed > Fixed::from_int(300));

    // Cast Hex — 0.0s cast point (instant on the cast tick!)
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(HEX),
            target: Target::Unit(wire_id(foe)),
        },
    );
    assert_eq!(
        world.stats.get(foe).expect("stats").move_speed,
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
        world.stats.get(foe).expect("stats").move_speed,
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
    world.put_modifier(
        illu,
        Modifier::new(ModifierKind::Illusion, Some(foe), None, Some(300)),
    );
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
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(HEX),
            target: Target::Unit(wire_id(foe)),
        },
    );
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
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(HEX),
            target: Target::Unit(wire_id(foe2)),
        },
    );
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
        },
    );
    // Wait — Mana Drain can't target already-invis units, so cast before invis fades, then verify it reveals!
    world.take_modifier(foe, ModifierKind::RuneInvisibility, Some(foe));
    world.refresh_stats();

    let foe_base_ms = world.stats.get(foe).expect("stats").move_speed;
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(MANA_DRAIN),
            target: Target::Unit(wire_id(foe)),
        },
    );
    // Cast point 0.3s (9 ticks) + 1.0s (30 ticks) = 120 mana drained!
    step_ticks(&mut world, 10);
    // Verify enemy slow (-30% at L4)
    let slowed_ms = world.stats.get(foe).expect("stats").move_speed;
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
        },
    );
    world.refresh_stats();
    assert!(
        !world.stats.get(foe).expect("stats").hides,
        "Mana Drain grants True Sight"
    );

    // Let drain empty foe's 120 mana (1.0s = 30 ticks) -> Lion gains 120 mana and foe gets extra +15% empty slow!
    step_ticks(&mut world, 35);
    assert_eq!(world.mana.get(foe).expect("mp").mana, Fixed::ZERO);
    assert!(
        world.mana.get(lion).expect("mp").mana >= Fixed::from_int(165),
        "Lion must gain drained mana"
    );
    let empty_slowed_ms = world.stats.get(foe).expect("stats").move_speed;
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
    let ally_base_ms = world.stats.get(ally).expect("stats").move_speed;

    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(MANA_DRAIN),
            target: Target::Unit(wire_id(ally)),
        },
    );
    step_ticks(&mut world, 40); // cast point + ~1s
    assert!(
        world.stats.get(ally).expect("stats").move_speed > ally_base_ms,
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
    world.put_modifier(
        illu,
        Modifier::new(ModifierKind::Illusion, Some(foe), None, Some(300)),
    );
    world.refresh_stats();
    let lion_mr_before = world.stats.get(lion).expect("stats").magic_resist_bp;
    world.abilities.get_mut(lion).expect("book").slots[MANA_DRAIN as usize].cooldown = 0;

    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(MANA_DRAIN),
            target: Target::Unit(wire_id(foe)),
        },
    );
    step_ticks(&mut world, 15);
    assert!(
        world.stats.get(lion).expect("stats").spell_immune,
        "Shard Mana Drain grants Debuff Immunity while channeling"
    );
    assert!(
        world.stats.get(lion).expect("stats").magic_resist_bp > lion_mr_before,
        "Shard Mana Drain grants +60% magic resist while channeling"
    );
    assert!(
        !world.alive(illu),
        "Mana Drain must destroy tethered enemy illusion"
    );
    assert!(
        world.mana.get(foe2).expect("mp").mana < world.stats.get(foe2).expect("stats").max_mana,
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
    let foe_hp_before = world.health.get(foe).expect("hp").hp;
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(FINGER_OF_DEATH),
            target: Target::Unit(wire_id(foe)),
        },
    );
    // After cast point (9 ticks), delay marker is on foe, damage hasn't landed yet!
    step_ticks(&mut world, 10);
    assert_eq!(
        world.health.get(foe).expect("hp").hp,
        foe_hp_before,
        "Finger damage must be delayed by 0.25s"
    );
    // Verify built-in melee fist buff is active immediately on cast!
    let s_punch = *world.stats.get(lion).expect("stats");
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
    world.put_modifier(
        foe,
        Modifier::new(ModifierKind::Shielded, Some(foe), None, Some(20)),
    );
    world.refresh_stats();
    step_ticks(&mut world, 10);
    assert_eq!(
        world.health.get(foe).expect("hp").hp,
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
    let splash_hp_before = world.health.get(foe_splash).expect("hp").hp;
    world.abilities.get_mut(lion).expect("book").slots[FINGER_OF_DEATH as usize].cooldown = 0;
    world.mana.get_mut(lion).expect("mp").mana = Fixed::from_int(2000);

    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(FINGER_OF_DEATH),
            target: Target::Unit(wire_id(foe)),
        },
    );
    step_ticks(&mut world, 20);
    assert!(!world.alive(foe), "Finger must kill low-HP foe");
    assert!(
        world.health.get(foe_splash).expect("hp").hp < splash_hp_before,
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
    let cleave_hp_before = world.health.get(foe_cleave).expect("hp").hp;
    order_for(
        &mut world,
        0,
        Order::Attack {
            target: Target::Unit(wire_id(foe_splash)),
        },
    );
    step_ticks(&mut world, 25);
    assert!(
        world.health.get(foe_cleave).expect("hp").hp < cleave_hp_before,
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
    let dmg_before_l20 = world.stats.get(lion).expect("stats").damage;
    grant_talent(&mut world, lion, Talent::FingerDamagePerKill);
    let dmg_after_l20 = world.stats.get(lion).expect("stats").damage;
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
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(FINGER_OF_DEATH),
            target: Target::Unit(wire_id(foe_alt)),
        },
    );
    step_ticks(&mut world, 15);
    assert_eq!(
        world.stats.get(lion).expect("stats").projectile_speed,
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
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(FINGER_OF_DEATH),
            target: Target::Unit(wire_id(foe1)),
        },
    );
    step_ticks(&mut world, 20);
    assert!(!world.alive(foe1));
    assert_eq!(
        world.stats.get(lion).expect("stats").debuff_amp_pct,
        20,
        "To Hell must grant +20% debuff duration amp while victim is dead"
    );

    // Cast Hex on foe2 -> base 3.2s (96 ticks) * 1.20 = 115 ticks!
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(HEX),
            target: Target::Unit(wire_id(foe2)),
        },
    );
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
        world.stats.get(lion).expect("stats").debuff_amp_pct,
        0,
        "To Hell must expire once killed enemy hero respawns"
    );

    // 2. Back From Hell: when Lion respawns, Lion gets +15% spell amp for 90s, cleared on kill/assist!
    world.seats[0].respawn_left = 1;
    world.raise_fallen_hero(0, mid);
    assert_eq!(
        world.stats.get(lion).expect("stats").spell_amp_pct,
        15,
        "Back From Hell must grant +15% spell amp on respawn"
    );

    // Getting a kill clears Back From Hell immediately!
    world.health.get_mut(foe2).expect("hp").hp = Fixed::from_int(100);
    world.abilities.get_mut(lion).expect("book").slots[FINGER_OF_DEATH as usize].cooldown = 0;
    world.mana.get_mut(lion).expect("mp").mana = Fixed::from_int(2000);
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(FINGER_OF_DEATH),
            target: Target::Unit(wire_id(foe2)),
        },
    );
    step_ticks(&mut world, 20);
    assert!(!world.alive(foe2));
    assert_eq!(
        world.stats.get(lion).expect("stats").spell_amp_pct,
        0,
        "Back From Hell must be removed immediately when Lion gets a kill"
    );
}
