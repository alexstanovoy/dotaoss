//! Techies (`npc_dota_hero_techies`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, Order,
    SlotId, TalentSlot, Target, Team, Vec2,
};

use crate::game::{Entity, World, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item_slot, grant_scepter, grant_shard, projected_slot, stats_of,
};

const STICKY_BOMB: u8 = 0;
const REACTIVE_TAZER: u8 = 1;
const BLAST_OFF: u8 = 2;
const MINEFIELD_SIGN: u8 = 3;
const PROXIMITY_MINES: u8 = 4;

fn techies_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::TECHIES, enemy_offset)
}

fn learn_talent_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

#[test]
fn techies_l1_stats_and_mad_passive_mana_regen_break_and_death_barrel() {
    let mut fx = techies_fixture(150);
    let st = stats_of(&fx.world, fx.hero);
    // Replay ground truth: 580 HP, 375 MP, 310 MS, 600 range.
    assert_eq!(st.max_hp, Fixed::from_int(580));
    assert_eq!(st.max_mana, Fixed::from_int(375));
    assert_eq!(st.move_speed, Fixed::from_int(310));
    assert_eq!(st.attack_range, Fixed::from_int(600));

    let regen_normal = st.mana_regen;
    // Break disables M.A.D. passive mana regen.
    fx.world.put_modifier(
        fx.hero,
        crate::game::Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    fx.world.refresh_stats();
    let regen_broken = stats_of(&fx.world, fx.hero).mana_regen;
    assert_eq!(
        regen_normal - regen_broken,
        Fixed::from_ratio(4125, 10000 * 30)
    );

    let enemy_hp_before = fx.hp(fx.foe);
    fx.world.kill_by_hp_removal(fx.foe, fx.hero);
    assert_eq!(mad_fuses(&fx), 1);
    fx.step(50);
    assert!(
        fx.hp(fx.foe) < enemy_hp_before,
        "M.A.D. death barrel must damage nearby enemy ({} < {})",
        fx.hp(fx.foe).to_int(),
        enemy_hp_before.to_int()
    );
}

#[test]
fn techies_sticky_bomb_latch_slow_explosion_talents_and_bkb() {
    let mut fx = techies_fixture(300);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0, 0, 0, 0, 1]);
    fx.set_level_and_skills(fx.foe, 25, [0, 0, 0, 0]);
    learn_talent_slot(&mut fx.world, fx.hero, 5); // L20R: +160 Sticky Bomb Damage
    learn_talent_slot(&mut fx.world, fx.hero, 6); // L25L: 1.5s Stun on Explosion

    let aim = fx.pos(fx.foe) - Vec2::from_ints(210, 0);
    let hp_before = fx.hp(fx.foe);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STICKY_BOMB), Target::Pos(aim),)
    );
    fx.step(42);
    let bomb = &fx.world.techies.sticky_bombs[0];
    assert!(bomb.pos.x > aim.x && bomb.pos.x < fx.pos(fx.foe).x);
    assert!(!fx.has_effect(fx.foe, EffectId::STICKY_BOMB_SLOW));
    fx.step(10);
    assert!(
        fx.has_effect(fx.foe, EffectId::STICKY_BOMB_SLOW),
        "Sticky Bomb should latch and apply primary slow"
    );
    // After 1.5s (45 ticks) countdown, bomb explodes: 320 + 160 = 480 raw Magical + stun + secondary slow.
    fx.step(48);
    let dealt = (hp_before - fx.hp(fx.foe)).to_int();
    assert!(
        dealt >= 300,
        "Sticky Bomb + L20R should deal heavy Magical damage (dealt {dealt})"
    );
    assert!(fx.has_effect(fx.foe, EffectId::STICKY_BOMB_SLOW_SECONDARY));
    assert!(fx.has_effect(fx.foe, EffectId::STUNNED));

    // 7.42 BKB: Magical damage hits through BKB (reduced by +60% MR), stun/slow dormant under BKB.
    let bkb_slot = give_item_slot(&mut fx.world, fx.foe, bkb_id());
    fx.step(50); // Let L25L stun expire so foe can pop BKB.
    fx.world.fill_pools(fx.foe);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(STICKY_BOMB)].cooldown = 0;
    fx.use_item(1, bkb_slot as u8, Target::None);
    fx.step(1);
    assert!(
        fx.world.is_debuff_immune(fx.foe),
        "precondition: BKB must be active"
    );
    let hp_bkb = fx.hp(fx.foe);
    let aim2 = fx.pos(fx.foe);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STICKY_BOMB), Target::Pos(aim2),)
    );
    fx.step(90);
    assert!(
        fx.hp(fx.foe) < hp_bkb,
        "7.42 BKB: Sticky Bomb Magical damage must hit BKB'd enemy"
    );
    assert!(
        !fx.world.controlled(fx.foe, bota_core::Control::Stun),
        "7.42 BKB: Sticky Bomb stun must stay dormant under BKB"
    );
}

#[test]
fn techies_reactive_tazer_ms_retaliation_disarm_and_early_detonate() {
    let mut fx = techies_fixture(150);
    fx.set_level_and_skills(fx.hero, 15, [0, 4, 0, 0, 0, 4, 0, 1]);
    learn_talent_slot(&mut fx.world, fx.hero, 2); // L15L: +25% Reactive Tazer duration & disarm

    let ms_before = stats_of(&fx.world, fx.hero).move_speed;
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(REACTIVE_TAZER),
        Target::Unit(wire_id(fx.hero)),
    ));
    let duration = fx
        .world
        .modifiers
        .get(fx.hero)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == EffectId::REACTIVE_TAZER)
        .unwrap()
        .ticks_left;
    assert_eq!(duration, Some(225));
    assert!(
        (stats_of(&fx.world, fx.hero).move_speed.to_int() - ms_before.to_int() * 130 / 100).abs()
            <= 1
    );

    // Enemy attacks Techies -> takes Magical damage and is disarmed.
    let enemy_hp_before = fx.hp(fx.foe);
    let mut hit = crate::game::Hit::spell(
        Some(fx.foe),
        Some(Inflictor::Ability(AbilityId::HEADSHOT)),
        fx.hero,
        50,
        DamageKind::Physical,
        rules::NOMINAL_BP,
    );
    hit.attack = true;
    hit.spell = false;
    fx.world.hits.push_back(hit);
    fx.step(1);
    assert!(fx.hp(fx.foe) < enemy_hp_before);
    assert!(fx.has_effect(fx.foe, EffectId::REACTIVE_TAZER_DISARMED));
    assert!(fx.world.disarmed(fx.foe));

    // Early detonation via REACTIVE_TAZER_STOP explodes and removes buff.
    let hp_before_det = fx.hp(fx.foe);
    fx.cast_projected(fx.hero, AbilityId::REACTIVE_TAZER_STOP, Target::None);
    fx.step(1);
    assert!(!fx.has_effect(fx.hero, EffectId::REACTIVE_TAZER));
    assert!(fx.hp(fx.foe) < hp_before_det);
}

#[test]
fn techies_blast_off_leap_nonlethal_self_damage_aoe_stun_and_talents() {
    let mut fx = techies_fixture(500);
    fx.set_level_and_skills(fx.hero, 20, [0, 0, 4, 0, 0, 0, 0, 1]);
    learn_talent_slot(&mut fx.world, fx.hero, 3); // L15R: +175 Blast Off! Damage
    learn_talent_slot(&mut fx.world, fx.hero, 4); // L20L: -15s Blast Off! Cooldown

    let dest = fx.pos(fx.foe);
    fx.world.trees.plant(dest + Vec2::from_ints(70, 0), 600);
    fx.world.lay_passability();
    let enemy_hp_before = fx.hp(fx.foe);
    let self_hp_before = fx.hp(fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(BLAST_OFF), Target::Pos(dest),)
    );
    // L20L reduces cooldown from 25s (750t) to 10s (300t).
    let cd = fx.world.abilities.get(fx.hero).unwrap().slots[usize::from(BLAST_OFF)].cooldown;
    assert_eq!(cd, 10 * rules::TICKS_PER_SECOND);

    // Step through 0.75s (23 ticks) leap.
    fx.step(26);
    assert!(fx.world.trees.planted().is_empty());
    assert!(!stats_of(&fx.world, fx.hero).flies);
    assert!(
        fx.world.alive(fx.hero),
        "Blast Off! self-damage is non-lethal"
    );
    assert!(
        fx.hp(fx.hero) < self_hp_before,
        "Blast Off! must deal 20% current HP self-damage"
    );
    assert!(
        (enemy_hp_before - fx.hp(fx.foe)).to_int() >= 450,
        "Blast Off! + L15R should deal heavy Magical damage"
    );
    assert!(fx.has_effect(fx.foe, EffectId::STUNNED));
}

#[test]
fn techies_proximity_mines_charges_spacing_detonation_and_scepter_sign() {
    let mut fx = techies_fixture(700);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 0, 3, 0, 0, 1]);
    fx.set_level_and_skills(fx.foe, 25, [0, 0, 0, 0]);
    learn_talent_slot(&mut fx.world, fx.hero, 1); // L10R: +1 Proximity Mine max charges (4 total)
    grant_scepter(&mut fx.world, fx.hero);

    // Scepter increases cast range from 450 to 750.
    assert_eq!(
        fx.world
            .ability_cast_range(fx.hero, AbilityId::PROXIMITY_MINES, 3, false),
        750
    );

    let origin = fx.pos(fx.hero);
    let p1 = Vec2::from_ints(origin.x.to_int() + 100, origin.y.to_int());
    let p_too_close = Vec2::from_ints(origin.x.to_int() + 200, origin.y.to_int());
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(PROXIMITY_MINES), Target::Pos(p1),)
    );
    // Spacing < 350u must be rejected.
    fx.step(10);
    assert!(!fx.world.begin_ability(
        fx.hero,
        AbilitySlot(PROXIMITY_MINES),
        Target::Pos(p_too_close),
    ));

    // Plant Minefield Sign at Techies' current position -> mine under sign is invulnerable & +15% damage.
    let sign_pos = fx.pos(fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(MINEFIELD_SIGN), Target::Pos(sign_pos),)
    );
    assert_eq!(fx.world.techies.minefield_signs.len(), 1);

    // Wait for mine to arm (1s = 30 ticks), then move enemy next to mine.
    fx.step(35);
    let mine_unit = fx.world.techies.proximity_mines[0].unit;
    assert!(
        stats_of(&fx.world, mine_unit).invulnerable,
        "Mine under Minefield Sign must be invulnerable"
    );

    let enemy_hp_before = fx.hp(fx.foe);
    fx.world.transform.get_mut(fx.foe).unwrap().pos = p1;
    // Prime for 1s (30 ticks) -> detonates!
    fx.step(35);
    assert!(
        fx.hp(fx.foe) < enemy_hp_before,
        "Armed Proximity Mine must detonate on nearby enemy"
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::PROXIMITY_MINE_BURN),
        "Proximity Mine must apply MR reduction debuff"
    );

    // Moving enemy hero inside triggered Minefield Sign takes Scepter move damage.
    let hp_before_move = fx.hp(fx.foe);
    fx.world.transform.get_mut(fx.foe).unwrap().pos = sign_pos;
    fx.step(2);
    fx.world.transform.get_mut(fx.foe).unwrap().pos =
        Vec2::from_ints(sign_pos.x.to_int() + 250, sign_pos.y.to_int());
    fx.step(2);
    assert!(
        fx.hp(fx.foe) < hp_before_move,
        "Triggered Minefield Sign must damage moving enemy heroes"
    );
}

#[test]
fn techies_shard_mad_barrel_focused_detonate_and_reset_cleanup() {
    let mut fx = techies_fixture(250);
    fx.set_level_and_skills(fx.hero, 10, [0, 0, 0, 0, 0, 0, 0, 1]);
    grant_shard(&mut fx.world, fx.hero);

    let aim = fx.pos(fx.foe);
    fx.cast_projected(
        fx.hero,
        AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
        Target::Pos(aim),
    );
    fx.step(31);
    assert!(fx.world.has_planted_mad_barrel(fx.hero));

    let barrel = fx.world.techies.mad_barrels[0]
        .unit
        .expect("planted barrel");
    fx.cast_projected(fx.hero, AbilityId::FOCUSED_DETONATE, Target::None);
    assert!(!fx.world.has_planted_mad_barrel(fx.hero));
    assert!(
        fx.world.alive(barrel),
        "arming keeps the barrel in the world"
    );
    let damage = bota_proto::Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION);
    assert!(fx.step_hits_of(44, fx.foe, damage).is_empty());
    assert!(fx.world.alive(barrel));
    // 50 base plus 45% of 663 max mana, through Pudge's 27% magic resistance.
    assert_eq!(fx.step_hits_of(1, fx.foe, damage), [255]);
    assert!(!fx.world.alive(barrel));

    // View ability count stays within MAX_ABILITY_SLOTS = 8.
    let view = fx.world.view_full();
    for u in &view.units {
        assert!(u.abilities.len() <= bota_proto::game_limits::MAX_ABILITY_SLOTS);
    }

    fx.set_level_and_skills(fx.hero, 10, [0, 0, 0, 0, 1, 0, 0, 1]);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[7].cooldown = 0;
    grant_scepter(&mut fx.world, fx.hero);
    let near = fx.pos(fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(PROXIMITY_MINES), Target::Pos(near))
    );
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(MINEFIELD_SIGN), Target::Pos(near))
    );
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(7), Target::Pos(aim))
    );
    assert_eq!(fx.world.techies.proximity_mines.len(), 1);
    assert_eq!(fx.world.techies.minefield_signs.len(), 1);
    assert_eq!(fx.world.techies.mad_barrels.len(), 1);

    // ResetHero cleans up all Techies runtime state.
    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut events);
    assert!(fx.world.techies.proximity_mines.is_empty());
    assert!(fx.world.techies.minefield_signs.is_empty());
    assert!(fx.world.techies.mad_barrels.is_empty());
}

#[test]
fn techies_tazer_teardown_keeps_the_other_casters_buff_until_dispel() {
    let mut fx = techies_fixture(250);
    let second = fx.spawn_seated(2, Team::Radiant, HeroId::TECHIES, (100, 0));
    for caster in [fx.hero, second] {
        fx.set_level_and_skills(caster, 15, [0, 4, 0, 0, 0, 4, 0, 1]);
        assert!(fx.world.begin_ability(
            caster,
            AbilitySlot(REACTIVE_TAZER),
            Target::Unit(wire_id(fx.hero))
        ));
    }
    assert_eq!(fx.world.techies.tazer_trackers.len(), 2);
    fx.world.kill_by_hp_removal(fx.foe, second);
    assert_eq!(fx.world.techies.tazer_trackers.len(), 1);
    assert!(fx.has_effect(fx.hero, EffectId::REACTIVE_TAZER));
    assert_eq!(fx.world.techies.tazer_trackers[0].caster, fx.hero);
    fx.world.dispel(
        fx.hero,
        crate::game::Dispel::Buffs,
        crate::game::DispelPower::Basic,
    );
    assert!(!fx.has_effect(fx.hero, EffectId::REACTIVE_TAZER));
    assert!(fx.world.techies.tazer_trackers.is_empty());
}

#[test]
fn techies_mines_ignore_remote_true_sight_and_become_visible_at_proximity() {
    let mut fx = techies_fixture(650);
    fx.world.all_vision = false;
    fx.set_level_and_skills(fx.hero, 12, [0, 0, 0, 0, 1, 0, 0, 1]);
    give_item_slot(&mut fx.world, fx.foe, ItemId::GEM_OF_TRUE_SIGHT);
    let at = fx.pos(fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(PROXIMITY_MINES), Target::Pos(at))
    );
    fx.step(35);
    let mine = fx.world.techies.proximity_mines[0].unit;
    assert_eq!(stats_of(&fx.world, mine).vision, rules::units(64));
    assert!(!fx.world.shows(Team::Dire, mine));

    fx.world.transform.get_mut(fx.foe).unwrap().pos = at + Vec2::from_ints(400, 0);
    fx.step(2);
    assert!(fx.world.shows(Team::Dire, mine));
}

#[test]
fn techies_drafted_body_can_plant_and_detonate_through_projected_slots() {
    let mut fx = techies_fixture(230);
    fx.world.drafted_kits.enabled = true;
    let kit = bota_proto::DraftedKit::from_picks(
        SlotId(0),
        [
            AbilityId::LASER,
            AbilityId::REACTIVE_TAZER,
            AbilityId::MARCH_OF_THE_MACHINES,
        ],
        AbilityId::REARM,
    );
    let book = crate::game::drafted_hero_kit(HeroId::TECHIES, &kit);
    fx.world.abilities.insert(fx.hero, book);
    grant_shard(&mut fx.world, fx.hero);

    let aim = fx.pos(fx.foe);
    fx.cast_projected(
        fx.hero,
        AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
        Target::Pos(aim),
    );
    fx.step(35);
    assert!(fx.world.has_planted_mad_barrel(fx.hero));
    let barrel = fx.world.techies.mad_barrels[0]
        .unit
        .expect("drafted barrel");
    fx.cast_projected(fx.hero, AbilityId::FOCUSED_DETONATE, Target::None);
    assert!(!fx.world.has_planted_mad_barrel(fx.hero));
    assert!(
        fx.world.alive(barrel),
        "the slot switches before the barrel expires"
    );
    let damage = bota_proto::Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION);
    assert!(fx.step_hits_of(44, fx.foe, damage).is_empty());
    assert_eq!(fx.step_hits_of(1, fx.foe, damage).len(), 1);
    assert!(!fx.world.alive(barrel));
}

#[test]
fn techies_queued_mad_cast_uses_the_projected_slot() {
    let mut fx = techies_fixture(230);
    grant_shard(&mut fx.world, fx.hero);
    let slot = projected_slot(&fx.world, fx.hero, AbilityId::MUTUALLY_ASSURED_DESTRUCTION);
    // The bar shows the Shard's ability after the three abilities Dota shows before it.
    assert_eq!(slot, AbilitySlot(3));
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Hold);
    let order = Order::Cast {
        slot,
        target: Target::Pos(fx.pos(fx.foe)),
    };
    fx.world.check_order(SlotId(0), None, &order, true).unwrap();
    fx.world.advance_trusted(&[crate::game::Command {
        slot: SlotId(0),
        unit: None,
        order,
        queue: true,
        seq: 1,
    }]);
    let view = fx.world.view_full();
    let techies = view
        .units
        .iter()
        .find(|view| view.id == wire_id(fx.hero))
        .unwrap();
    assert_eq!(techies.queue, [order]);
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Idle);
    fx.step(40);
    assert!(fx.world.has_planted_mad_barrel(fx.hero));
}

#[test]
fn techies_expanded_kit_keeps_unlocked_extras_at_the_wire_limit() {
    let mut fx = techies_fixture(230);
    fx.world.drafted_kits.enabled = true;
    let kit = bota_proto::DraftedKit::from_picks(
        SlotId(0),
        [
            AbilityId::RAZE_NEAR,
            AbilityId::LIGHTNING_BOLT,
            AbilityId::FROSTBITE,
        ],
        AbilityId::REARM,
    );
    fx.world.abilities.insert(
        fx.hero,
        crate::game::drafted_hero_kit(HeroId::TECHIES, &kit),
    );
    fx.set_level_and_skills(fx.hero, 25, [1, 1, 1, 1, 1, 1, 1, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    grant_shard(&mut fx.world, fx.hero);
    let at = fx.pos(fx.hero);
    fx.cast_projected(
        fx.hero,
        AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
        Target::Pos(at),
    );
    fx.step(35);

    for id in [
        AbilityId::RAZE_MID,
        AbilityId::RAZE_FAR,
        AbilityId::NIMBUS,
        AbilityId::CRYSTAL_CLONE,
        AbilityId::KEEN_TELEPORT,
        AbilityId::WARP_GRENADE,
        AbilityId::FOCUSED_DETONATE,
    ] {
        let slot = projected_slot(&fx.world, fx.hero, id);
        let order = Order::Cast {
            slot,
            target: Target::None,
        };
        let Some(Order::Cast { slot: book, .. }) = fx.world.book_order(fx.hero, order) else {
            panic!("missing book slot for {id:?}");
        };
        assert_eq!(fx.world.ability_in(fx.hero, book), id);
    }
}

fn mad_fuses(fx: &HeroTestFixture) -> usize {
    fx.world
        .owned_effects
        .records
        .ground_zones
        .iter()
        .filter(|zone| {
            matches!(
                zone.impact.map(|impact| impact.payload),
                Some(crate::game::GroundImpactPayload::Mad(_))
            )
        })
        .count()
}

#[test]
fn oracle_w23b_mad_skips_aegis_and_reincarnation_and_fires_on_true_death() {
    // 1. Aegis of the Immortal intercepts lethal blow without dropping a M.A.D. barrel;
    //    subsequent true death drops one.
    let mut fx = techies_fixture(150);
    let aegis = bota_core::item_by_key("item_aegis").expect("aegis");
    give_item_slot(&mut fx.world, fx.hero, aegis);
    fx.world.hits.push_back(crate::game::Hit::spell(
        Some(fx.foe),
        None,
        fx.hero,
        5_000,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    fx.step(1);
    assert!(fx.world.seats[0].reincarnating_at.is_some());
    assert!(
        mad_fuses(&fx) == 0,
        "Aegis reincarnation must not trigger M.A.D. death barrel"
    );
    fx.step(155);
    assert!(fx.world.alive(fx.hero));
    fx.world.hits.push_back(crate::game::Hit::spell(
        Some(fx.foe),
        None,
        fx.hero,
        5_000,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    fx.step(1);
    assert_eq!(
        mad_fuses(&fx),
        1,
        "true death after Aegis is consumed must drop one M.A.D. barrel"
    );

    // 2. Wraith King Reincarnation (drafted onto Techies) intercepts lethal blow without
    //    dropping a M.A.D. barrel; subsequent true death while on cooldown drops one.
    let mut ad = HeroTestFixture::draft(
        HeroId::TECHIES,
        [
            AbilityId::STICKY_BOMB,
            AbilityId::REACTIVE_TAZER,
            AbilityId::BLAST_OFF,
        ],
        AbilityId::REINCARNATION,
    );
    ad.set_level_and_skills(ad.hero, 6, [1, 0, 0, 1, 1]);
    ad.world.hits.push_back(crate::game::Hit::spell(
        Some(ad.foe),
        None,
        ad.hero,
        5_000,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    ad.step(1);
    assert!(ad.world.seats[0].reincarnating_at.is_some());
    assert!(
        mad_fuses(&ad) == 0,
        "WK Reincarnation must not trigger M.A.D. death barrel"
    );
    ad.step(130);
    assert!(ad.world.alive(ad.hero));
    ad.world.hits.push_back(crate::game::Hit::spell(
        Some(ad.foe),
        None,
        ad.hero,
        5_000,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    ad.step(1);
    assert_eq!(
        mad_fuses(&ad),
        1,
        "true death while Reincarnation is on cooldown must drop one M.A.D. barrel"
    );
}

#[test]
fn reactive_tazer_can_target_allied_spirit_bear_creep_hero() {
    let mut fx = techies_fixture(400);
    fx.set_level_and_skills(fx.hero, 6, [0, 2, 0, 0, 0, 0, 0, 0]);
    let bear_pos = fx.pos(fx.hero) + Vec2::from_ints(150, 0);
    let bear = fx.world.spawn_unit(
        &bota_core::heroes::lone_druid::SPIRIT_BEAR_UNIT,
        Team::Radiant,
        bear_pos,
    );
    fx.world.hero_body_role.insert(
        bear,
        crate::game::HeroBodyRole::SpiritBear {
            main: fx.hero,
            attack_leash: 1100,
        },
    );
    fx.world.settle();
    assert!(fx.world.is_creep_hero(bear));
    fx.cast(0, REACTIVE_TAZER, Target::Unit(wire_id(bear)));
    fx.step(6);
    assert!(
        fx.has_effect(bear, EffectId::REACTIVE_TAZER),
        "Techies Reactive Tazer must accept allied Spirit Bear (Creep-Hero)"
    );
}
