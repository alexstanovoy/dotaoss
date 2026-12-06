//! Largo (`npc_dota_hero_largo`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot, Target, Team,
};

use crate::game::wire_id;

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, stats_of};
use bota_core::heroes::largo::data::LARGO_AMPHIBIAN_RHAPSODY_V;

const CATCHY_LICK: u8 = 0;
const FROGSTOMP: u8 = 1;
const CROAK_OF_GENIUS: u8 = 2;
const AMPHIBIAN_RHAPSODY: u8 = 3;
const SONG_FIGHT: u8 = 0;
const SONG_DOUBLE_TIME: u8 = 1;
const SONG_GOOD_VIBRATIONS: u8 = 2;

fn largo_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::LARGO, enemy_offset)
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

#[test]
fn largo_l1_stats_and_view_within_max_ability_slots() {
    let fx = largo_fixture(300);
    let st = stats_of(&fx.world, fx.hero);
    assert_eq!(st.move_speed, Fixed::from_int(290));
    assert_eq!(st.attack_range, Fixed::from_int(150));
    assert_eq!(st.attributes.strength, Fixed::from_int(24));
    assert_eq!(st.attributes.agility, Fixed::from_int(14));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(21));

    assert_eq!(
        bar(&fx),
        [
            AbilityId::CATCHY_LICK,
            AbilityId::FROGSTOMP,
            AbilityId::CROAK_OF_GENIUS,
            AbilityId::AMPHIBIAN_RHAPSODY,
        ]
    );
}

#[test]
fn encore_innate_amplifies_friendly_buff_duration_and_shard_repeats_buff() {
    let mut fx = largo_fixture(300);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (150, 0));
    fx.set_level_and_skills(fx.hero, 10, [1, 1, 1, 1]);
    grant_shard(&mut fx.world, fx.hero);
    fx.world.refresh_stats();

    // Base Croak of Genius L1 duration is 15s (450 ticks). At level 10, Encore adds +25% -> 562 ticks.
    fx.cast(0, CROAK_OF_GENIUS, Target::Unit(wire_id(ally)));
    fx.step(10);
    let ally_total = fx
        .world
        .modifiers
        .get(ally)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::LARGO_CROAK_OF_GENIUS_BUFF)
                .map(|h| h.ticks_total)
        })
        .expect("ally should have Croak of Genius");
    // The real 7.42a server gives 18.75 s (15 s + 25%): 562.5 ticks, truncated to 562.
    assert_eq!(
        ally_total,
        Some(562),
        "Encore extends Croak of Genius by 15% + 1% per hero level"
    );
    assert!(
        fx.has_effect(fx.hero, EffectId::LARGO_CROAK_OF_GENIUS_BUFF),
        "Encore Shard should repeat friendly unit-target buff onto Largo"
    );
}

#[test]
fn catchy_lick_pulls_dispels_damages_regen_and_charges_talent() {
    let mut fx = largo_fixture(450);
    fx.set_level_and_skills(fx.hero, 20, [4, 0, 0, 0]);
    fx.world.abilities.get_mut(fx.hero).unwrap().talents = fx
        .world
        .abilities
        .get(fx.hero)
        .unwrap()
        .talents
        .with(TalentSlot(5)); // L20R 2 Catchy Lick Charges

    // Put a basic-dispellable buff on enemy so Catchy Lick dispels it and grants Largo regen.
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::Hastened { pct: 20 },
        fx.foe,
        120,
    );
    let dist_before = fx.pos(fx.foe).x - fx.pos(fx.hero).x;
    fx.cast(0, CATCHY_LICK, Target::Unit(wire_id(fx.foe)));
    let damage = fx.step_hits_of(
        17,
        fx.foe,
        bota_proto::Inflictor::Ability(AbilityId::CATCHY_LICK),
    );

    let dist_after = fx.pos(fx.foe).x - fx.pos(fx.hero).x;
    assert!(
        dist_after < dist_before - Fixed::from_int(200),
        "Catchy Lick should pull enemy toward Largo"
    );
    // Rank-four Catchy Lick deals 340 Magical through 27% resistance.
    assert_eq!(damage, [249]);
    assert!(
        fx.has_effect(fx.hero, EffectId::LARGO_CATCHY_LICK_BUFF),
        "dispelling an enemy buff should grant Catchy Lick HP regen"
    );

    // Second charge can be cast immediately (L20R).
    fx.cast(0, CATCHY_LICK, Target::Unit(wire_id(fx.foe)));
    // The second charge deals the same damage.
    assert_eq!(
        fx.step_hits_of(
            10,
            fx.foe,
            bota_proto::Inflictor::Ability(AbilityId::CATCHY_LICK)
        ),
        [249]
    );
}

#[test]
fn frogstomp_pulses_damage_ministun_slow_bkb_and_l25_talent() {
    let mut fx = largo_fixture(300);
    fx.set_level_and_skills(fx.hero, 25, [0, 4, 0, 0]);
    fx.world.abilities.get_mut(fx.hero).unwrap().talents = fx
        .world
        .abilities
        .get(fx.hero)
        .unwrap()
        .talents
        .with(TalentSlot(1)) // L10R +15 Frogstomp damage
        .with(TalentSlot(6)); // L25L 2x stomps / 0.5x interval

    let foe_pos = fx.pos(fx.foe);
    fx.cast(0, FROGSTOMP, Target::Pos(foe_pos));
    // Rank-four Frogstomp 72 + 15 talent through 27% resistance.
    assert_eq!(
        fx.step_hits_of(
            30,
            fx.foe,
            bota_proto::Inflictor::Ability(AbilityId::FROGSTOMP)
        ),
        [64]
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::LARGO_FROGSTOMP_SLOW),
        "Frogstomp should slow enemy"
    );

    // 7.42 BKB: magical pulse damage still hits BKB'd enemy while slow/stun are suppressed.
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.use_item(1, 0, Target::None);
    fx.step(1);
    // Avatar reduces the pulse by another 60%.
    assert_eq!(
        fx.step_hits_of(
            20,
            fx.foe,
            bota_proto::Inflictor::Ability(AbilityId::FROGSTOMP)
        ),
        [26; 2]
    );
    assert!(
        !fx.world.held(fx.foe),
        "ministun must be suppressed under BKB"
    );
}

#[test]
fn croak_of_genius_reduces_mana_cost_and_reverberates_spell_damage() {
    let mut fx = largo_fixture(300);
    fx.set_level_and_skills(fx.hero, 15, [4, 0, 4, 0]);

    let base_cost = fx
        .world
        .ability_mana_cost(fx.hero, bota_proto::AbilityId::CATCHY_LICK, 4);
    fx.cast(0, CROAK_OF_GENIUS, Target::Unit(wire_id(fx.hero)));
    fx.step(10);
    assert!(fx.has_effect(fx.hero, EffectId::LARGO_CROAK_OF_GENIUS_BUFF));
    let buffed_cost = fx
        .world
        .ability_mana_cost(fx.hero, bota_proto::AbilityId::CATCHY_LICK, 4);
    assert!(
        buffed_cost < base_cost,
        "Croak of Genius should reduce mana cost ({buffed_cost} < {base_cost})"
    );

    // Casting Catchy Lick on foe triggers Croak of Genius reverberation DoT.
    fx.cast(0, CATCHY_LICK, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    assert!(
        fx.has_effect(fx.foe, EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF),
        "spell damage under Croak of Genius should apply reverb debuff"
    );
    // Croak splits 40% of the raw 340 into five Magical beats (27.2/s), mitigated once by 27% MR -> 20.
    assert_eq!(
        fx.step_hits_of(
            35,
            fx.foe,
            bota_proto::Inflictor::Ability(AbilityId::CROAK_OF_GENIUS)
        ),
        [20]
    );
    fx.world.push_spell_hit(
        Some(fx.hero),
        AbilityId::FROGSTOMP,
        fx.foe,
        100,
        bota_proto::DamageKind::Magical,
        rules::NOMINAL_BP,
    );
    fx.step(1);
    let durations: Vec<_> = fx
        .world
        .modifiers
        .get(fx.foe)
        .unwrap()
        .active()
        .filter(|h| h.kind.effect_id() == EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF)
        .map(|h| h.ticks_left.unwrap())
        .collect();
    assert_eq!(durations.len(), 2);
    assert!(durations[0] < durations[1]);
    assert!(fx.world.dispel(
        fx.foe,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic
    ));
    assert!(!fx.has_effect(fx.foe, EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF));
    let events: Vec<_> = (0..32).flat_map(|_| fx.world.step()).collect();
    assert!(
        events.iter().all(|event| !matches!(
            event.kind(),
            bota_proto::EventKind::Damaged {
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::CROAK_OF_GENIUS)),
                ..
            }
        )),
        "basic dispel ends reverb damage"
    );
}

#[test]
fn self_cast_croak_of_genius_keeps_its_duration_when_largo_spends_mana() {
    let mut fx = largo_fixture(350);
    fx.set_level_and_skills(fx.hero, 15, [4, 0, 4, 0]);
    fx.cast(0, CROAK_OF_GENIUS, Target::Unit(wire_id(fx.hero)));
    fx.step(10);

    let hero = fx.hero;
    let remaining = |world: &crate::game::World| {
        world
            .modifiers
            .get(hero)
            .unwrap()
            .active()
            .find(|modifier| modifier.kind.effect_id() == EffectId::LARGO_CROAK_OF_GENIUS_BUFF)
            .and_then(|modifier| modifier.ticks_left)
            .expect("Largo's self-cast Croak of Genius")
    };
    let before = remaining(&fx.world);
    let tick_before = fx.world.tick;
    let mana_before = fx.world.mana.get(fx.hero).unwrap().mana;
    fx.cast(0, CATCHY_LICK, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    assert!(fx.world.mana.get(fx.hero).unwrap().mana < mana_before);
    assert_eq!(remaining(&fx.world), before - (fx.world.tick - tick_before));
}

#[test]
fn amphibian_rhapsody_stance_songs_groovin_scepter_and_reset() {
    let mut fx = largo_fixture(250);
    fx.world.cheats = true;
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (120, 0));
    fx.set_level_and_skills(fx.hero, 20, [1, 1, 1, 3]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.world.abilities.get_mut(fx.hero).unwrap().talents = fx
        .world
        .abilities
        .get(fx.hero)
        .unwrap()
        .talents
        .with(TalentSlot(4)); // L20L 50% Groovin' Armor Aura
    fx.world.sync_shard_abilities();
    fx.world.refresh_stats();

    let base_armor = stats_of(&fx.world, fx.hero).armor;
    let base_song_mana =
        fx.world
            .ability_mana_cost(fx.hero, bota_proto::AbilityId::LARGO_SONG_FIGHT_SONG, 3);

    // Toggle Amphibian Rhapsody ON -> disarms Largo.
    fx.cast(0, AMPHIBIAN_RHAPSODY, Target::None);
    fx.step(1);
    assert!(fx.world.is_in_amphibian_rhapsody(fx.hero));
    assert!(fx.world.disarmed(fx.hero));
    assert_eq!(
        bar(&fx),
        [
            AbilityId::LARGO_SONG_FIGHT_SONG,
            AbilityId::LARGO_SONG_DOUBLE_TIME,
            AbilityId::LARGO_SONG_GOOD_VIBRATIONS,
            AbilityId::AMPHIBIAN_RHAPSODY,
        ]
    );

    // Strum Bullbelly Blitz (Fight Song) on beat -> deals damage, grants Groovin' stack + ally buff.
    let events = fx.cast_events((0, SONG_FIGHT, Target::None), 1);
    // Bullbelly Blitz’s 50 Magical through Pudge’s 27% resistance.
    let song = Some(bota_proto::Inflictor::Ability(
        AbilityId::LARGO_SONG_FIGHT_SONG,
    ));
    assert_eq!(
        super::hero_harness::damage_from(&events, fx.hero, fx.foe, song),
        Some(37)
    );
    assert_eq!(fx.world.groovin_stacks(fx.hero), 1);
    assert!(stats_of(&fx.world, fx.hero).armor > base_armor);
    assert!(
        fx.world
            .ability_mana_cost(fx.hero, bota_proto::AbilityId::LARGO_SONG_FIGHT_SONG, 3,)
            < base_song_mana,
        "Groovin' stacks should reduce song mana cost"
    );
    assert!(fx.has_effect(ally, EffectId::LARGO_FIGHT_SONG_BUFF));

    // Attack from buffed ally deals bonus magic damage.
    let hp_before_atk = fx.hp(fx.foe);
    let mut events = super::hero_harness::attack_hit_events(&mut fx.world, ally, fx.foe, 100);
    events.extend(fx.world.step());
    events.extend(fx.world.step());
    assert!(fx.hp(fx.foe) < hp_before_atk - Fixed::from_int(70));
    // The song repeats 30% of the 100 attack, amplified by the on-beat 10%,
    // as Magical damage through Pudge’s 27% resistance.
    let magic: Vec<_> = events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                amount,
                kind: bota_proto::DamageKind::Magical,
                inflictor,
                ..
            } if target == wire_id(fx.foe) && inflictor == song => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(magic, [25]);

    let rank = fx
        .world
        .carried_level(fx.hero, AbilityId::LARGO_SONG_DOUBLE_TIME);
    assert_eq!(rank, 3);
    let book = fx.world.abilities.get(fx.hero).unwrap();
    let cooldown = |id| {
        book.slots
            .iter()
            .find(|slot| slot.id == id)
            .unwrap()
            .cooldown
    };
    assert!(cooldown(AbilityId::LARGO_SONG_FIGHT_SONG) > 0);
    assert_eq!(
        cooldown(AbilityId::LARGO_SONG_FIGHT_SONG),
        cooldown(AbilityId::LARGO_SONG_DOUBLE_TIME)
    );
    fx.step(4);
    // Scepter allows double-strumming a second distinct song (Hotfeet Hustle) on the same beat!
    fx.cast(0, SONG_DOUBLE_TIME, Target::None);
    fx.step(1);
    assert_eq!(
        fx.world.groovin_stacks(fx.hero),
        2,
        "Scepter double-strum should build a 2nd Groovin' stack on the same beat"
    );
    assert!(fx.has_effect(ally, EffectId::LARGO_DOUBLE_TIME_BUFF));
    assert!(fx.has_effect(ally, EffectId::LARGO_GROOVIN_ALLY_ARMOR));

    // Advance to next beat and strum Island Elixir (Good Vibrations) to heal wounded ally.
    fx.world.health.get_mut(ally).unwrap().hp -= Fixed::from_int(200);
    let ally_hp_before = fx.hp(ally);
    fx.step(rules::TICKS_PER_SECOND - 5);
    fx.cast(0, SONG_GOOD_VIBRATIONS, Target::None);
    fx.step(1);
    assert!(
        fx.hp(ally) > ally_hp_before,
        "Island Elixir should heal nearby allied hero"
    );

    // ResetHero cleans up all Largo state.
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut events);
    fx.step(1);
    assert!(
        fx.world.largo.is_empty(),
        "ResetHero must clear all Largo runtime state"
    );
}

fn bar(fixture: &HeroTestFixture) -> Vec<AbilityId> {
    fixture
        .world
        .view_full()
        .units
        .iter()
        .find(|view| view.id == wire_id(fixture.hero))
        .unwrap()
        .abilities
        .iter()
        .map(|ability| ability.id)
        .collect()
}

#[test]
fn groovin_caps_at_four_five_and_six_by_ultimate_rank() {
    let fx = largo_fixture(300);
    let caps = [0, 1, 2].map(|rank| {
        fx.world
            .lv_int(fx.hero, &LARGO_AMPHIBIAN_RHAPSODY_V.max_stacks, rank)
    });
    assert_eq!(caps, [4, 5, 6]);
}

#[test]
fn catchy_lick_allied_regen_requires_a_dispel_and_enemy_regen_requires_a_kill() {
    let mut fx = largo_fixture(350);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (200, 0));
    fx.set_level_and_skills(fx.hero, 20, [4, 0, 0, 0]);
    let hero = fx.hero;
    let clear_cd = |world: &mut crate::game::World| {
        world.abilities.get_mut(hero).unwrap().slots[0].cooldown = 0;
    };
    fx.cast(0, CATCHY_LICK, Target::Unit(wire_id(ally)));
    fx.step(17);
    assert!(!fx.has_effect(fx.hero, EffectId::LARGO_CATCHY_LICK_BUFF));
    assert!(fx.pos(ally).x < fx.mid.x + Fixed::from_int(160));

    clear_cd(&mut fx.world);
    fx.world.health.get_mut(fx.foe).unwrap().hp = Fixed::from_int(300);
    fx.cast(0, CATCHY_LICK, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    assert!(fx.hp(fx.foe) > Fixed::ZERO);
    assert!(!fx.has_effect(fx.hero, EffectId::LARGO_CATCHY_LICK_BUFF));

    clear_cd(&mut fx.world);
    fx.world.health.get_mut(fx.foe).unwrap().hp = Fixed::from_int(40);
    fx.cast(0, CATCHY_LICK, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    assert!(fx.has_effect(fx.hero, EffectId::LARGO_CATCHY_LICK_BUFF));
}

#[test]
fn encore_shard_repeats_a_drafted_friendly_buff_to_the_nearest_ally() {
    let mut fx = largo_fixture(450);
    let far = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (300, 0));
    let near = fx.spawn_seated(3, Team::Radiant, HeroId::PUDGE, (120, 0));
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots[0].id = AbilityId::FROST_SHIELD;
    book.slots[0].level = 1;
    grant_shard(&mut fx.world, fx.hero);
    fx.cast(0, 0, Target::Unit(wire_id(fx.hero)));
    fx.step(20);
    assert!(fx.has_effect(near, EffectId::LICH_FROST_SHIELD));
    assert!(!fx.has_effect(far, EffectId::LICH_FROST_SHIELD));
}

#[test]
fn catchy_lick_pulls_a_rune_over_nine_ticks() {
    use bota_proto::{RuneKind, RuneSet, Vec2};
    let mut fx = largo_fixture(900);
    fx.set_level_and_skills(fx.hero, 10, [1, 0, 0, 0]);
    fx.world.runes = RuneSet::of(RuneKind::Haste);
    fx.world.put_rune(RuneKind::Haste, 0);
    let rune = fx
        .world
        .entities
        .iter()
        .find(|&unit| fx.world.rune.contains(unit))
        .unwrap();
    let origin = fx.mid + Vec2::from_ints(300, 0);
    fx.world.transform.get_mut(rune).unwrap().pos = origin;
    fx.world.refresh_sight();
    fx.cast(0, CATCHY_LICK, Target::Unit(wire_id(rune)));
    fx.step(7);
    assert_eq!(fx.world.largo.rune_pulls.len(), 1);
    assert!(fx.pos(rune).x > fx.pos(fx.hero).x);
    fx.step(10);
    assert!(fx.world.largo.rune_pulls.is_empty());
    assert!(fx.pos(rune).within(fx.pos(fx.hero), Fixed::from_int(20)));
}

#[test]
fn blocked_catchy_lick_spends_one_charge_and_echo_spends_none() {
    let mut fx = largo_fixture(400);
    fx.set_level_and_skills(fx.hero, 20, [4, 0, 0, 0]);
    let enabled = fx
        .world
        .abilities
        .get(fx.hero)
        .unwrap()
        .talents
        .with(TalentSlot(5));
    fx.world.abilities.get_mut(fx.hero).unwrap().talents = enabled;
    super::hero_harness::give_spell_block(&mut fx.world, fx.foe);
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LOTUS_ORB);
    fx.use_item_on(1, 0, fx.foe);
    fx.step(2);
    assert!(fx.has_effect(fx.foe, EffectId::LOTUS_ORB_ACTIVE));
    let hp = fx.hp(fx.foe);
    fx.cast(0, CATCHY_LICK, Target::Unit(wire_id(fx.foe)));
    fx.step(8);
    assert_eq!(
        fx.world.remaining_charges(fx.hero, AbilityId::CATCHY_LICK),
        Some(1)
    );
    assert!(
        !fx.world
            .death_prophet
            .charges
            .iter()
            .any(|slot| slot.owner == fx.foe)
    );
    assert_eq!(fx.hp(fx.foe), hp);
}

#[test]
fn shard_encore_ignores_allied_creeps() {
    let mut fx = largo_fixture(450);
    let creep = super::hero_harness::spawn_creep(
        &mut fx.world,
        Team::Radiant,
        fx.mid + bota_proto::Vec2::from_ints(120, 0),
    );
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots[0].id = AbilityId::FROST_SHIELD;
    book.slots[0].level = 1;
    grant_shard(&mut fx.world, fx.hero);
    fx.world.refresh_stats();

    fx.cast(0, 0, Target::Unit(wire_id(creep)));
    fx.step(20);
    assert!(
        fx.has_effect(creep, EffectId::LICH_FROST_SHIELD),
        "allied creep still receives the cast buff"
    );
    assert!(
        !fx.has_effect(fx.hero, EffectId::LICH_FROST_SHIELD),
        "Shard Encore must not duplicate unit-target buffs cast on allied creeps"
    );
}

#[test]
fn shard_encore_duplicates_lotus_orb_on_largo_and_nearest_ally() {
    let mut fx = largo_fixture(500);
    let near = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (140, 0));
    let far = fx.spawn_seated(3, Team::Radiant, HeroId::SVEN, (320, 0));
    grant_shard(&mut fx.world, fx.hero);
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::LOTUS_ORB);
    fx.world.refresh_stats();

    // 1. Cast Lotus Orb on allied hero -> both ally and Largo gain Echo Shell.
    let mana_before = fx.world.mana.get(fx.hero).unwrap().mana;
    let lotus_cost = fx.world.item_mana_cost(fx.hero, ItemId::LOTUS_ORB);
    fx.use_item_on(0, 0, near);
    fx.step(2);
    assert!(fx.has_effect(near, EffectId::LOTUS_ORB_ACTIVE));
    assert!(
        fx.has_effect(fx.hero, EffectId::LOTUS_ORB_ACTIVE),
        "casting Lotus Orb on an allied hero must duplicate Echo Shell onto Largo"
    );
    let spent = (mana_before - fx.world.mana.get(fx.hero).unwrap().mana).to_int();
    assert!(
        spent <= lotus_cost,
        "Encore duplicate must spend no extra mana"
    );

    // 2. Self-cast Lotus Orb -> both Largo and nearest allied hero gain Echo Shell (not far ally).
    fx.step(250);
    super::support::clear_item_cooldown(&mut fx.world, fx.hero, 0);
    super::hero_harness::full_mana(&mut fx.world, fx.hero);
    fx.use_item_on(0, 0, fx.hero);
    fx.step(2);
    assert!(fx.has_effect(fx.hero, EffectId::LOTUS_ORB_ACTIVE));
    assert!(
        fx.has_effect(near, EffectId::LOTUS_ORB_ACTIVE),
        "self-casting Lotus Orb must duplicate Echo Shell onto nearest allied hero"
    );
    assert!(!fx.has_effect(far, EffectId::LOTUS_ORB_ACTIVE));
}

#[test]
fn shard_encore_duplicates_linkens_sphere_spellblock_independently() {
    let mut fx = largo_fixture(900);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (140, 0));
    let foe1 = fx.spawn_seated(3, Team::Dire, HeroId::LION, (350, -80));
    let foe2 = fx.spawn_seated(5, Team::Dire, HeroId::LION, (350, 80));
    fx.set_level_and_skills(foe1, 10, [0, 4, 0, 0]);
    fx.set_level_and_skills(foe2, 10, [0, 4, 0, 0]);
    grant_shard(&mut fx.world, fx.hero);
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::LINKENS_SPHERE);
    fx.world.refresh_stats();

    let has_spellblock = |world: &crate::game::World, u| {
        world.modifiers.get(u).is_some_and(|m| {
            m.active()
                .any(|h| h.kind == bota_core::ModifierKind::SpellBlock)
        })
    };

    fx.use_item_on(0, 0, ally);
    fx.step(2);
    assert!(has_spellblock(&fx.world, ally));
    assert!(
        has_spellblock(&fx.world, fx.hero),
        "transferring Linken's Sphere to an allied hero must also grant Spellblock to Largo"
    );
    assert!(
        fx.world.inventory.get(fx.hero).unwrap().slots[0]
            .as_ref()
            .unwrap()
            .cooldown
            > 0,
        "carried Linken's Sphere must be on cooldown"
    );

    // Enemy 1 casts Hex on ally AND Enemy 2 casts Hex on Largo: BOTH are independently blocked!
    fx.cast(3, 1, Target::Unit(wire_id(ally)));
    fx.cast(5, 1, Target::Unit(wire_id(fx.hero)));
    fx.step(5);
    assert!(
        !fx.world.hexed(ally),
        "ally's transferred Spellblock must block incoming Hex"
    );
    assert!(
        !fx.world.hexed(fx.hero),
        "Largo's Encore-duplicated Spellblock must independently block incoming Hex"
    );
    assert!(!has_spellblock(&fx.world, ally));
    assert!(!has_spellblock(&fx.world, fx.hero));
}
