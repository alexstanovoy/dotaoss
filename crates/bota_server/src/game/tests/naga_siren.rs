//! Naga Siren (`npc_dota_hero_naga_siren`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, Odds, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, Order,
    SlotId, TalentSlot, Target, Team, Vec2,
};

use crate::game::{
    Command, Dispel, DispelPower, MAX_MIRROR_IMAGE_ILLUSIONS_PER_OWNER, UnitOrder, wire_id,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, stats_of,
};

const MIRROR_IMAGE: u8 = 0;
const ENSNARE: u8 = 1;
const REEL_IN: u8 = 3;
const SONG: u8 = 5;

fn naga_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::NAGA_SIREN, enemy_offset)
}

fn item_by_key(key: &str) -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == key)
        .unwrap_or_else(|| panic!("missing item {key}"))
        .id
}

fn grant_talent_slot(fx: &mut HeroTestFixture, slot: u8) {
    let book = fx.world.abilities.get_mut(fx.hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    fx.world.refresh_stats();
}

fn try_cast(fx: &mut HeroTestFixture, ability: u8, target: Target) -> bool {
    fx.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Cast {
            slot: AbilitySlot(ability),
            target,
        },
        queue: false,
        seq: 0,
    }]);
    fx.world.refused.is_empty()
}

fn set_hp(fx: &mut HeroTestFixture, entity: crate::engine::Entity, hp: i32) {
    if let Some(h) = fx.world.health.get_mut(entity) {
        h.hp = Fixed::from_int(hp);
    }
}

fn dist_units(a: Vec2, b: Vec2) -> i32 {
    let dx = i64::from((a.x - b.x).to_int());
    let dy = i64::from((a.y - b.y).to_int());
    bota_core::isqrt64(dx * dx + dy * dy) as i32
}

#[test]
fn naga_siren_l1_stats_and_eelskin_evasion_and_break() {
    let mut fx = naga_fixture(250);
    let st = stats_of(&fx.world, fx.hero);
    assert_eq!(st.move_speed, Fixed::from_int(330));
    assert_eq!(st.attack_range, Fixed::from_int(150));
    assert_eq!(st.damage, 45);
    assert_eq!(st.damage_spread, 2);

    fx.step(1);
    assert_eq!(stats_of(&fx.world, fx.hero).evasion, Odds::parts(5_100_000));

    // Cast Mirror Image -> 3 illusions spawn nearby -> Eelskin grants evasion.
    fx.set_level_and_skills(fx.hero, 10, [1, 0, 0, 0, 1, 0, 0]);
    fx.cast(0, MIRROR_IMAGE, Target::None);
    fx.step(30);
    let ev_with_illusions = stats_of(&fx.world, fx.hero).evasion;
    assert!(
        fx.has_effect(fx.hero, EffectId::NAGA_EELSKIN) && ev_with_illusions != Odds::NEVER,
        "Eelskin should grant evasion with nearby illusions"
    );

    // L15 Left talent (slot 2) increases Eelskin evasion per Naga (+3%).
    grant_talent_slot(&mut fx, 2);
    fx.step(2);
    let ev_talented = stats_of(&fx.world, fx.hero).evasion;
    assert!(
        ev_talented.beats(ev_with_illusions),
        "L15L talent should raise Eelskin evasion"
    );

    // Break suppresses Eelskin.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.step(2);
    assert!(!fx.has_effect(fx.hero, EffectId::NAGA_EELSKIN));
    fx.world
        .dispel(fx.hero, Dispel::Debuffs, DispelPower::Strong);
    fx.step(2);
    assert!(fx.has_effect(fx.hero, EffectId::NAGA_EELSKIN));
}

#[test]
fn naga_siren_mirror_image_dispel_split_cap_and_talents() {
    let mut fx = naga_fixture(300);
    fx.set_level_and_skills(fx.hero, 25, [1, 0, 0, 0, 1, 0, 0]);

    super::support::put_from(
        &mut fx.world,
        fx.hero,
        ModifierKind::Slowed { pct: 30 },
        fx.foe,
        90,
    );
    fx.cast(0, MIRROR_IMAGE, Target::None);
    fx.step(14);
    assert!(
        fx.has_effect(fx.hero, EffectId::MIRROR_IMAGE_INVULN),
        "Naga should be invulnerable during split"
    );
    fx.step(20);
    assert!(!fx.has_effect(fx.hero, EffectId::MIRROR_IMAGE_INVULN));

    let illusions: Vec<_> = fx
        .world
        .entities
        .iter()
        .filter(|&e| fx.world.illusion.get(e).is_some_and(|i| i.of == fx.hero))
        .collect();
    assert_eq!(illusions.len(), 3, "base Mirror Image spawns 3 illusions");
    let base_dealt = fx.world.illusion.get(illusions[0]).unwrap().dealt_bp;
    // `outgoing_damage` -75 at rank 1: the images deal 25%.
    assert_eq!(base_dealt, 2500);

    // L15 Right (slot 3) +10% outgoing dmg; L25 Right (slot 7) +1 Mirror Image illusion.
    grant_talent_slot(&mut fx, 3);
    grant_talent_slot(&mut fx, 7);
    fx.world.cheats = true;
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    fx.cast(0, MIRROR_IMAGE, Target::None);
    fx.step(35);

    let illusions2: Vec<_> = fx
        .world
        .entities
        .iter()
        .filter(|&e| fx.world.alive(e) && fx.world.illusion.get(e).is_some_and(|i| i.of == fx.hero))
        .collect();
    assert_eq!(illusions2.len(), 4, "L25R talent spawns 4 illusions");
    assert!(illusions2.len() <= MAX_MIRROR_IMAGE_ILLUSIONS_PER_OWNER);
    let talented_dealt = fx.world.illusion.get(illusions2[0]).unwrap().dealt_bp;
    // The L15 talent's +10% outgoing damage.
    assert_eq!(talented_dealt, 3500);
}

#[test]
fn naga_siren_ensnare_root_bkb_dormant_scepter_pierce_break_and_linkens() {
    let mut fx = naga_fixture(450);
    fx.set_level_and_skills(fx.hero, 10, [0, 1, 0, 0, 1, 0, 0]);
    fx.step(1);

    // Reel In is a linked sub-ability: cannot be directly leveled via can_raise, but syncs to level 1.
    let book = fx.world.abilities.get(fx.hero).unwrap();
    assert!(!book.can_raise(usize::from(REEL_IN), 10));
    assert_eq!(book.slots[usize::from(REEL_IN)].level, 1);

    // Non-Scepter Ensnare: BKB keeps debuff dormant, activating if BKB ends early.
    give_item(
        &mut fx.world,
        fx.foe,
        SlotId(1),
        item_by_key("item_black_king_bar"),
    );
    fx.cast(0, ENSNARE, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    fx.use_item(1, 0, Target::None);
    fx.step(20);
    assert!(
        fx.has_effect(fx.foe, EffectId::ENSNARE),
        "7.42 BKB: non-Scepter Ensnare attaches dormantly"
    );
    assert!(
        !fx.world.rooted(fx.foe),
        "non-Scepter Ensnare is suppressed while BKB is active"
    );

    // Scepter: +50% cast range, pierces BKB, and applies Break!
    fx.world.cheats = true;
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    grant_scepter(&mut fx.world, fx.hero);
    let range_scepter = fx
        .world
        .ability_cast_range(fx.hero, AbilityId::ENSNARE, 1, false);
    assert_eq!(range_scepter, 750);
    let hero_pos = fx.pos(fx.hero);
    if let Some(tr) = fx.world.transform.get_mut(fx.foe) {
        tr.pos = Vec2 {
            x: hero_pos.x + rules::units(700),
            y: hero_pos.y,
        };
    }
    fx.cast(0, ENSNARE, Target::Unit(wire_id(fx.foe)));
    fx.step(30);
    assert!(fx.world.rooted(fx.foe), "Scepter Ensnare pierces BKB");
    assert!(fx.world.broken(fx.foe), "Scepter Ensnare applies Break");

    // Linken's Sphere blocks Ensnare on impact.
    let mut fx2 = naga_fixture(400);
    fx2.set_level_and_skills(fx2.hero, 6, [0, 1, 0, 0, 1, 0, 0]);
    give_item(
        &mut fx2.world,
        fx2.foe,
        SlotId(1),
        item_by_key("item_sphere"),
    );
    fx2.cast(0, ENSNARE, Target::Unit(wire_id(fx2.foe)));
    fx2.step(25);
    assert!(!fx2.has_effect(fx2.foe, EffectId::ENSNARE));
}

#[test]
fn naga_siren_reel_in_pulls_ensnared_enemy_and_talent_speed() {
    let mut fx = naga_fixture(450);
    fx.set_level_and_skills(fx.hero, 10, [0, 1, 0, 0, 1, 0, 0]);
    fx.step(1);

    // Cannot channel Reel In when no enemy is ensnared.
    let _ = try_cast(&mut fx, REEL_IN, Target::None);
    fx.step(5);
    assert!(!fx.world.is_channelling(fx.hero));

    // Keep both heroes stationary during Ensnare flight so pull distance is measured cleanly.
    super::support::put_from(&mut fx.world, fx.foe, ModifierKind::Rooted, fx.hero, 25);
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Rooted, fx.foe, 20);
    fx.cast(0, ENSNARE, Target::Unit(wire_id(fx.foe)));
    fx.step(19);
    assert!(fx.has_effect(fx.foe, EffectId::ENSNARE));
    let before = fx.pos(fx.foe);
    fx.cast(0, REEL_IN, Target::None);
    fx.step(20);
    let pulled_base = before.x - fx.pos(fx.foe).x;
    // `pull_strength` 200 u/s for the 20 ticks.
    assert!(
        (pulled_base - Fixed::from_ratio(20 * 200, 30)).raw.abs() <= 20,
        "Reel In pulls the ensnared target 200u/s, pulled {pulled_base:?}"
    );

    // L10 Right talent (slot 1) adds +125 pull_strength (325 u/s -> ~216u in 20 ticks).
    let mut fx2 = naga_fixture(500);
    fx2.set_level_and_skills(fx2.hero, 10, [0, 1, 0, 0, 1, 0, 0]);
    grant_talent_slot(&mut fx2, 1);
    fx2.step(1);
    super::support::put_from(&mut fx2.world, fx2.foe, ModifierKind::Rooted, fx2.hero, 25);
    super::support::put_from(&mut fx2.world, fx2.hero, ModifierKind::Rooted, fx2.foe, 22);
    fx2.cast(0, ENSNARE, Target::Unit(wire_id(fx2.foe)));
    fx2.step(21);
    let d0 = fx2.pos(fx2.foe);
    fx2.cast(0, REEL_IN, Target::None);
    fx2.step(20);
    let pulled_talented = d0.x - fx2.pos(fx2.foe).x;
    // 200 + 125 u/s from the L10 talent for the 20 ticks.
    assert!(
        (pulled_talented - Fixed::from_ratio(20 * 325, 30))
            .raw
            .abs()
            <= 20,
        "L10R talent increases Reel In pull speed to 325u/s, pulled {pulled_talented:?}"
    );
}

#[test]
fn naga_siren_rip_tide_illusion_hits_proc_once_at_each_origin_with_bkb() {
    let mut fx = naga_fixture(170);
    fx.set_level_and_skills(fx.hero, 10, [1, 0, 1, 0, 1, 0, 0]);
    let distant = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (900, 0));
    give_item(
        &mut fx.world,
        distant,
        SlotId(2),
        item_by_key("item_black_king_bar"),
    );
    fx.use_item(2, 0, Target::None);
    fx.cast(0, MIRROR_IMAGE, Target::None);
    fx.step(35);
    let illusions = fx.world.naga_siren.illusions.clone();
    move_unit(&mut fx, illusions[0].illusion, (800, 0));
    move_unit(&mut fx, illusions[1].illusion, (120, 0));
    for unit in [
        fx.foe,
        fx.hero,
        distant,
        illusions[0].illusion,
        illusions[1].illusion,
        illusions[2].illusion,
    ] {
        fx.world.set_order(unit, UnitOrder::Stand);
    }
    fx.step(200);
    let hero = fx.hero;
    let foe = fx.foe;
    let armor = stats_of(&fx.world, distant).armor;
    assert!(fx.world.is_debuff_immune(distant));
    for hit in 0..5 {
        push_attack_hit(&mut fx.world, illusions[1 + hit % 2].illusion, foe, 10);
    }
    assert!(!fx.has_effect(foe, EffectId::RIP_TIDE));
    fx.world.hits.push_back(crate::game::Hit {
        attack: true,
        spell: false,
        ..crate::game::Hit::spell(
            Some(hero),
            None,
            foe,
            10,
            DamageKind::Physical,
            rules::NOMINAL_BP,
        )
    });
    let events = fx.world.advance_trusted(&[]);
    // Rank-one Rip Tide 30 Magical through 27% MR, then Avatar’s 60% at the far origin.
    for (victim, expected) in [(foe, 22), (distant, 9)] {
        assert!(fx.has_effect(victim, EffectId::RIP_TIDE));
        let damage: Vec<_> = events
            .iter()
            .filter_map(|event| match event.kind() {
                bota_proto::EventKind::Damaged {
                    target,
                    amount,
                    kind: DamageKind::Magical,
                    inflictor: Some(Inflictor::Ability(AbilityId::RIP_TIDE)),
                    ..
                } if target == wire_id(victim) => Some(amount),
                _ => None,
            })
            .collect();
        assert_eq!(damage, [expected]);
    }
    assert_eq!(stats_of(&fx.world, distant).armor, armor);
    fx.step(45);
    assert!(!fx.world.is_debuff_immune(distant));
    assert!(stats_of(&fx.world, distant).armor < armor);
}

fn move_unit(fx: &mut HeroTestFixture, unit: crate::engine::Entity, (x, y): (i32, i32)) {
    fx.world.transform.get_mut(unit).unwrap().pos = fx.mid + Vec2::from_ints(x, y);
}

#[test]
fn naga_siren_song_of_the_siren_sleep_heal_shard_cancel_and_reset() {
    let mut fx = naga_fixture(400);
    fx.set_level_and_skills(fx.hero, 20, [1, 0, 0, 0, 1, 1, 0]);
    fx.step(1);

    let hero = fx.hero;
    set_hp(&mut fx, hero, 400);
    if let Some(m) = fx.world.mana.get_mut(fx.hero) {
        m.mana = Fixed::from_int(250);
    }
    grant_shard(&mut fx.world, fx.hero);
    fx.cast(0, SONG, Target::None);
    fx.step(35);
    assert!(fx.has_effect(fx.hero, EffectId::SONG_OF_THE_SIREN_AURA));
    assert!(fx.has_effect(fx.foe, EffectId::SONG_OF_THE_SIREN));
    assert!(
        fx.world.held(fx.foe) && stats_of(&fx.world, fx.foe).invulnerable,
        "Song sleeps enemy"
    );

    let hero = fx
        .world
        .view_full()
        .units
        .into_iter()
        .find(|unit| unit.id == wire_id(fx.hero))
        .unwrap();
    assert_eq!(
        hero.abilities[usize::from(SONG)].id,
        AbilityId::SONG_OF_THE_SIREN_CANCEL
    );
    assert!(!hero.abilities[usize::from(SONG)].learnable.unwrap());

    let hp_mid = fx.hp(fx.hero);
    let mp_mid = fx.world.mana.get(fx.hero).unwrap().mana;
    for _ in 0..35 {
        fx.step(1);
        assert!(fx.world.held(fx.foe));
        assert!(stats_of(&fx.world, fx.foe).invulnerable);
    }
    assert!(fx.hp(fx.hero) > hp_mid, "Song heals ally HP");
    assert!(
        fx.world.mana.get(fx.hero).unwrap().mana > mp_mid,
        "Shard Song restores ally mana"
    );

    fx.cast(0, SONG, Target::None);
    fx.step(2);
    assert!(!fx.has_effect(fx.hero, EffectId::SONG_OF_THE_SIREN_AURA));
    assert!(fx.has_effect(fx.foe, EffectId::SONG_OF_THE_SIREN));
    fx.step(10);
    assert!(!fx.has_effect(fx.foe, EffectId::SONG_OF_THE_SIREN));

    let cd_before = fx
        .world
        .ability_cooldown(fx.hero, AbilityId::SONG_OF_THE_SIREN, 1);
    grant_talent_slot(&mut fx, 5);
    let cd_after = fx
        .world
        .ability_cooldown(fx.hero, AbilityId::SONG_OF_THE_SIREN, 1);
    assert_eq!(cd_before - cd_after, 25 * rules::TICKS_PER_SECOND);

    fx.world.cheats = true;
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    fx.cast(0, MIRROR_IMAGE, Target::None);
    fx.step(35);
    assert!(!fx.world.naga_siren.illusions.is_empty());
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    fx.step(2);
    assert!(fx.world.naga_siren.illusions.is_empty());
    assert!(fx.world.naga_siren.splits.is_empty());
}

/// Dota's server (`wsb_per1`): Song of the Siren heals its allies a tenth of its percent a second
/// every third tick, the first the tick after it is cast.
#[test]
fn song_of_the_siren_heals_every_third_tick_from_the_one_after_the_cast() {
    let mut fx = naga_fixture(400);
    fx.set_level_and_skills(fx.hero, 20, [1, 0, 0, 0, 1, 3, 0]);
    fx.step(1);
    let hero = fx.hero;
    set_hp(&mut fx, hero, 300);
    if let Some(m) = fx.world.mana.get_mut(fx.hero) {
        m.mana = Fixed::from_int(500);
    }
    let mut landed = None;
    let mut beats = Vec::new();
    // The cast point is a second, and ten beats are thirty ticks past it (ticks 30 to 59).
    for tick in 0..60u32 {
        let commands = [Command {
            slot: SlotId(0),
            unit: None,
            order: Order::Cast {
                slot: AbilitySlot(SONG),
                target: Target::None,
            },
            queue: false,
            seq: 0,
        }];
        let before = fx.hp(fx.hero);
        fx.world
            .advance_trusted(if tick == 0 { &commands } else { &[] });
        if landed.is_none() && fx.has_effect(fx.hero, EffectId::SONG_OF_THE_SIREN_AURA) {
            landed = Some(tick);
        }
        // A beat is a few points at once; regeneration is a tenth of a point a tick.
        if fx.hp(fx.hero) - before > Fixed::ONE {
            beats.push(tick);
        }
    }
    let landed = landed.expect("the song began");
    let beats: Vec<u32> = beats.iter().map(|tick| tick - landed).collect();
    assert_eq!(beats, [1, 4, 7, 10, 13, 16, 19, 22, 25, 28]);
}

#[test]
fn naga_siren_song_starts_sleep_when_bkb_ends_and_accepts_ensnare_orders() {
    let mut fx = naga_fixture(250);
    fx.set_level_and_skills(fx.hero, 12, [0, 1, 0, 0, 1, 1, 0]);
    give_item(
        &mut fx.world,
        fx.foe,
        SlotId(1),
        item_by_key("item_black_king_bar"),
    );
    fx.use_item(1, 0, Target::None);
    fx.step(190);
    fx.cast(0, SONG, Target::None);
    fx.step(34);
    assert!(fx.world.is_debuff_immune(fx.foe));
    assert!(!fx.world.held(fx.foe));
    fx.step(60);
    assert!(!fx.world.is_debuff_immune(fx.foe));
    assert!(stats_of(&fx.world, fx.foe).song_sleep_only);
    let target = Target::Unit(wire_id(fx.foe));
    let cast = Order::Cast {
        slot: AbilitySlot(ENSNARE),
        target,
    };
    assert!(fx.world.validate_order(SlotId(0), None, &cast).is_ok());
    let view = fx.world.view(Team::Radiant);
    let context = bota_client_core::order_legality::OrderContext::new(
        &view,
        &view.players[0],
        fx.world.map,
        fx.world.rules,
        bota_core::Catalogue::FULL,
        false,
    );
    assert!(matches!(
        context.check(None, cast, false),
        bota_client_core::order_legality::Verdict::Unknown(
            bota_client_core::order_legality::UnknownReason::HostilitySight
        )
    ));
    assert!(try_cast(&mut fx, ENSNARE, target));
    fx.step(20);
    assert!(fx.world.rooted(fx.foe));
    fx.cast(0, SONG, Target::None);
    fx.step(12);
    assert!(!fx.world.held(fx.foe));
    assert!(fx.world.rooted(fx.foe));
}

#[test]
fn naga_siren_song_keeps_independent_sources_and_death_releases_the_casters_only() {
    let mut fx = naga_fixture(250);
    let other = fx.spawn_seated(2, Team::Radiant, HeroId::NAGA_SIREN, (0, 100));
    for hero in [fx.hero, other] {
        fx.set_level_and_skills(hero, 12, [0, 0, 0, 0, 1, 1, 0]);
    }
    fx.cast(0, SONG, Target::None);
    fx.cast(2, SONG, Target::None);
    fx.step(35);
    let sleepers = |fx: &HeroTestFixture| {
        fx.world
            .modifiers
            .get(fx.foe)
            .unwrap()
            .active()
            .filter(|held| held.kind.effect_id() == EffectId::SONG_OF_THE_SIREN)
            .count()
    };
    assert_eq!(sleepers(&fx), 2);
    fx.world
        .push_hit(Some(fx.foe), fx.hero, 10_000, DamageKind::Pure, None);
    fx.step(1);
    assert!(!fx.world.alive(fx.hero));
    assert_eq!(sleepers(&fx), 2);
    fx.step(12);
    assert_eq!(sleepers(&fx), 1);
    assert!(fx.world.held(fx.foe));
    fx.cast(2, SONG, Target::None);
    fx.step(12);
    assert_eq!(sleepers(&fx), 0);
    assert!(!stats_of(&fx.world, fx.foe).invulnerable);
}

#[test]
fn naga_siren_lotus_reflects_ensnare_at_impact_without_blocking_it() {
    let mut fx = naga_fixture(450);
    fx.set_level_and_skills(fx.hero, 6, [0, 1, 0, 0, 1, 0, 0]);
    fx.cast(0, ENSNARE, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    assert_eq!(fx.world.naga_siren.nets.len(), 1);
    give_item(
        &mut fx.world,
        fx.foe,
        SlotId(1),
        item_by_key("item_lotus_orb"),
    );
    fx.use_item_on(1, 0, fx.foe);
    fx.step(30);
    assert!(fx.world.rooted(fx.foe));
    assert!(fx.has_modifier(fx.hero, |held| held.source == Some(fx.foe)
        && held.kind.effect_id() == EffectId::ENSNARE));
}

#[test]
fn naga_siren_counterspell_reflects_ensnare_into_debuff_immunity() {
    let mut fx = naga_fixture(800);
    let antimage = fx.spawn_seated(2, Team::Dire, HeroId::ANTIMAGE, (430, 0));
    let counterspell = fx
        .world
        .abilities
        .get(antimage)
        .unwrap()
        .slots
        .iter()
        .position(|slot| slot.id == AbilityId::COUNTERSPELL)
        .unwrap();
    fx.world.abilities.get_mut(antimage).unwrap().slots[counterspell].level = 1;
    fx.set_level_and_skills(fx.hero, 6, [0, 1, 0, 0, 1, 0, 0]);
    give_item(
        &mut fx.world,
        fx.hero,
        SlotId(0),
        item_by_key("item_black_king_bar"),
    );
    fx.cast(0, ENSNARE, Target::Unit(wire_id(antimage)));
    fx.step(10);
    assert_eq!(fx.world.naga_siren.nets.len(), 1);
    fx.cast(2, counterspell as u8, Target::None);
    fx.use_item(0, 0, Target::None);
    fx.step(25);
    assert!(!fx.has_effect(antimage, EffectId::ENSNARE));
    assert!(
        fx.has_modifier(fx.hero, |held| held.source == Some(antimage)
            && held.kind.effect_id() == EffectId::ENSNARE)
    );
    assert!(!fx.world.rooted(fx.hero));
}

#[test]
fn naga_siren_ensnare_disappears_from_enemy_view_when_its_target_enters_fog() {
    let mut fx = naga_fixture(450);
    fx.world.all_vision = false;
    fx.set_level_and_skills(fx.hero, 6, [0, 1, 0, 0, 1, 0, 0]);
    fx.cast(0, ENSNARE, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    let net = |view: bota_proto::WorldView| {
        view.projectiles
            .iter()
            .any(|shot| shot.inflictor == Some(Inflictor::Ability(AbilityId::ENSNARE)))
    };
    assert!(net(fx.world.view(Team::Radiant)));
    let foe = fx.foe;
    move_unit(&mut fx, foe, (3500, 0));
    fx.step(1);
    assert!(!fx.world.shows(Team::Radiant, foe));
    assert!(!net(fx.world.view(Team::Radiant)));
    assert!(net(fx.world.view_full()));
}

#[test]
fn naga_siren_illusion_eelskin_keeps_its_source_private_and_clears_on_death() {
    let mut fx = naga_fixture(180);
    let at = fx.mid + Vec2::from_ints(100, 0);
    let image = super::illusions::stand_in_illusion(&mut fx.world, fx.hero, at);
    fx.step(1);
    let source = |view: bota_proto::WorldView| {
        view.units
            .iter()
            .find(|unit| unit.id == wire_id(image))
            .unwrap()
            .effects
            .iter()
            .find(|held| held.id == EffectId::NAGA_EELSKIN)
            .unwrap()
            .caster
    };
    assert_eq!(source(fx.world.view(Team::Dire)), None);
    assert_eq!(source(fx.world.view(Team::Radiant)), Some(wire_id(fx.hero)));
    fx.world
        .push_hit(Some(fx.foe), fx.hero, 10_000, DamageKind::Pure, None);
    fx.step(1);
    assert!(fx.world.alive(image));
    assert!(!fx.has_effect(image, EffectId::NAGA_EELSKIN));
}

#[test]
fn naga_siren_reincarnation_clears_source_effects_and_in_flight_ensnare() {
    let mut fx = naga_fixture(450);
    fx.set_level_and_skills(fx.hero, 10, [0, 1, 0, 0, 1, 0, 0]);
    let image = super::illusions::stand_in_illusion(
        &mut fx.world,
        fx.hero,
        fx.mid + Vec2::from_ints(0, 100),
    );
    let mut aegis = crate::game::ItemStack::dropped(ItemId::AEGIS).unwrap();
    aegis.owner = SlotId(0);
    fx.world.inventory.get_mut(fx.hero).unwrap().slots[0] = Some(aegis);
    fx.cast(0, ENSNARE, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    assert_eq!(fx.world.naga_siren.nets.len(), 1);
    assert!(fx.has_effect(image, EffectId::NAGA_EELSKIN));
    fx.world
        .push_hit(Some(fx.foe), fx.hero, 10_000, DamageKind::Pure, None);
    fx.step(1);
    assert!(fx.world.seats[0].reincarnating_at.is_some());
    assert!(fx.world.naga_siren.nets.is_empty());
    assert!(!fx.has_effect(image, EffectId::NAGA_EELSKIN));
}

#[test]
fn naga_siren_reel_in_clamps_at_stop_distance_and_ends_the_channel() {
    let mut fx = naga_fixture(160);
    fx.set_level_and_skills(fx.hero, 10, [0, 1, 0, 0, 1, 0, 0]);
    fx.world.set_order(fx.foe, UnitOrder::Stand);
    fx.cast(0, ENSNARE, Target::Unit(wire_id(fx.foe)));
    fx.step(20);
    fx.cast(0, REEL_IN, Target::None);
    fx.step(25);
    assert_eq!(dist_units(fx.pos(fx.hero), fx.pos(fx.foe)), 100);
    assert!(!fx.world.is_channelling(fx.hero));
}

#[test]
fn naga_siren_ensnare_checks_for_invulnerability_again_on_impact() {
    for protection in [ModifierKind::MantaPhase, ModifierKind::Shielded] {
        let mut fx = naga_fixture(450);
        fx.set_level_and_skills(fx.hero, 10, [0, 1, 0, 0, 1, 0, 0]);
        fx.cast(0, ENSNARE, Target::Unit(wire_id(fx.foe)));
        fx.step(10);
        assert_eq!(fx.world.naga_siren.nets.len(), 1);
        super::support::put_from(&mut fx.world, fx.foe, protection, fx.foe, 40);
        fx.step(15);
        assert!(fx.world.naga_siren.nets.is_empty());
        assert!(!fx.has_effect(fx.foe, EffectId::ENSNARE));
    }
}

/// Spawns an enemy Crystal Maiden within Ensnare's cast range and starts her
/// Freezing Field channel.
fn channelling_maiden(fx: &mut HeroTestFixture, avatar: bool) -> crate::engine::Entity {
    let maiden = fx.spawn_seated(2, Team::Dire, HeroId::CRYSTAL_MAIDEN, (480, 0));
    let freezing = fx
        .world
        .abilities
        .get(maiden)
        .unwrap()
        .slots
        .iter()
        .position(|slot| slot.id == AbilityId::FREEZING_FIELD)
        .unwrap();
    fx.set_level_and_skills(fx.hero, 12, [0, 1, 0, 0, 1, 0, 0]);
    fx.set_level_and_skills(maiden, 12, [0, 0, 1, 0, 0, 0, 0, 0]);
    fx.world.abilities.get_mut(maiden).unwrap().slots[freezing].level = 1;
    if avatar {
        give_item(
            &mut fx.world,
            maiden,
            SlotId(2),
            item_by_key("item_black_king_bar"),
        );
        fx.use_item(2, 0, Target::None);
    }
    fx.cast(2, freezing as u8, Target::None);
    fx.step(5);
    assert!(fx.world.is_channelling(maiden));
    maiden
}

#[test]
fn naga_siren_ensnare_roots_a_channeler_and_keeps_the_channel() {
    let mut fx = naga_fixture(800);
    let maiden = channelling_maiden(&mut fx, false);
    fx.cast(0, ENSNARE, Target::Unit(wire_id(maiden)));
    fx.step(26);
    assert!(fx.world.rooted(maiden));
    assert!(
        fx.world.is_channelling(maiden),
        "build 6997: Freezing Field keeps channelling under Ensnare"
    );
}

#[test]
fn naga_siren_scepter_net_roots_a_bkb_channeler_and_keeps_the_channel() {
    let mut fx = naga_fixture(800);
    let maiden = channelling_maiden(&mut fx, true);
    grant_scepter(&mut fx.world, fx.hero);
    fx.cast(0, ENSNARE, Target::Unit(wire_id(maiden)));
    fx.step(26);
    assert!(fx.world.is_debuff_immune(maiden));
    assert!(fx.world.rooted(maiden) && fx.world.broken(maiden));
    assert!(
        fx.world.is_channelling(maiden),
        "build 6997: Freezing Field keeps channelling under Scepter Ensnare"
    );
    assert!(!fx.world.held(maiden));
}

#[test]
fn naga_siren_reel_in_rejects_foreign_nets_and_stops_pull_at_terrain() {
    let mut fx = naga_fixture(450);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::NAGA_SIREN, (0, 100));
    for hero in [fx.hero, ally] {
        fx.set_level_and_skills(hero, 10, [0, 1, 0, 0, 1, 0, 0]);
    }
    fx.world.set_order(fx.foe, UnitOrder::Stand);
    fx.cast(2, ENSNARE, Target::Unit(wire_id(fx.foe)));
    fx.step(24);
    assert!(fx.world.rooted(fx.foe));
    fx.cast(0, REEL_IN, Target::None);
    fx.step(6);
    assert!(!fx.world.is_channelling(fx.hero));

    fx.cast(0, ENSNARE, Target::Unit(wire_id(fx.foe)));
    fx.step(24);
    fx.cast(0, REEL_IN, Target::None);
    fx.step(5);
    assert!(fx.world.is_channelling(fx.hero));
    let from = fx.pos(fx.foe);
    fx.world
        .clearance
        .set_circles(vec![(from - Vec2::from_ints(60, 0), rules::units(30))]);
    fx.step(15);
    assert!(!fx.world.is_channelling(fx.hero));
    assert!(fx.pos(fx.foe).x > from.x - rules::units(30));
}

#[test]
fn naga_siren_reel_in_stops_when_its_target_is_banished() {
    let mut fx = naga_fixture(450);
    fx.set_level_and_skills(fx.hero, 10, [0, 1, 0, 0, 1, 0, 0]);
    fx.world.set_order(fx.foe, UnitOrder::Stand);
    fx.cast(0, ENSNARE, Target::Unit(wire_id(fx.foe)));
    fx.step(24);
    fx.cast(0, REEL_IN, Target::None);
    fx.step(5);
    assert!(fx.world.is_channelling(fx.hero));
    let before = fx.pos(fx.foe);
    super::support::put_from(&mut fx.world, fx.foe, ModifierKind::MantaPhase, fx.foe, 35);
    fx.step(1);
    assert!(fx.world.stats.get(fx.foe).unwrap().out_of_world);
    assert_eq!(fx.pos(fx.foe), before);
    assert!(!fx.world.is_channelling(fx.hero));
}
