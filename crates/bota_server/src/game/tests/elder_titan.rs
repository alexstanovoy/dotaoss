//! Elder Titan (`npc_dota_hero_elder_titan`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot, Target, Team,
    Vec2,
};

use crate::game::{Command, Dispel, DispelPower, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, stats_of,
};

const ECHO_STOMP: u8 = 0;
const ANCESTRAL_SPIRIT: u8 = 1;
const EARTH_SPLITTER: u8 = 5;

fn et_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::ELDER_TITAN, enemy_offset)
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

fn refill(world: &mut crate::game::World, entity: crate::engine::Entity) {
    let st = stats_of(world, entity);
    if let Some(h) = world.health.get_mut(entity) {
        h.hp = st.max_hp;
    }
    if let Some(m) = world.mana.get_mut(entity) {
        m.mana = st.max_mana;
    }
}

#[test]
fn elder_titan_l1_stats_momentum_innate_break_and_l25l_as() {
    let mut fx = et_fixture(250);
    let s_base = stats_of(&fx.world, fx.hero);
    assert_eq!(s_base.move_speed, Fixed::from_int(305));
    assert_eq!(s_base.attack_range, Fixed::from_int(150));

    // Give Boots of Speed (+45 MS) -> Momentum grants bonus armor from bonus MS.
    let armor_no_boots = s_base.armor;
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::BOOTS);
    fx.world.refresh_stats();
    let s_boots = stats_of(&fx.world, fx.hero);
    assert!(
        s_boots.armor > armor_no_boots,
        "Momentum must grant bonus armor from bonus MS"
    );

    // Break suppresses Momentum armor bonus.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).armor,
        armor_no_boots,
        "Break must disable Momentum"
    );
    fx.world
        .dispel(fx.hero, Dispel::Debuffs, DispelPower::Strong);
    fx.world.refresh_stats();

    // L25L talent (+40% bonus MS as attack speed) increases attack speed.
    fx.set_level_and_skills(fx.hero, 25, [4, 4, 4, 1, 1, 3, 1]);
    let as_before = stats_of(&fx.world, fx.hero).attack_speed;
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(6)));
    fx.world.refresh_stats();
    assert!(
        stats_of(&fx.world, fx.hero).attack_speed > as_before,
        "L25L Momentum talent must grant bonus attack speed from bonus MS"
    );

    // L10R talent (special_bonus_cleave_40) cleaves nearby enemies on melee attack.
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(1)));
    let second = fx.spawn_seated(2, Team::Dire, HeroId::SVEN, (220, 0));
    let second_hp = fx.hp(second);
    let hero_pos = fx.pos(fx.hero);
    if let Some(t) = fx.world.transform.get_mut(fx.foe) {
        t.pos = hero_pos + Vec2::from_ints(120, 0);
    }
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
    fx.step(2);
    assert!(
        fx.hp(second) < second_hp,
        "L10R +40% Cleave talent must cleave enemy behind target"
    );
}

#[test]
fn elder_titan_echo_stomp_dual_damage_sleep_wake_and_shard_teleport() {
    let mut fx = et_fixture(200);
    fx.set_level_and_skills(fx.hero, 15, [4, 4, 0, 1, 1, 2, 1]);
    // L10L (+65 stomp damage), L15L (+210 wake damage limit -> 460).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(0)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(2)));
    grant_shard(&mut fx.world, fx.hero);
    refill(&mut fx.world, fx.hero);

    // Shard reduces Echo Stomp cooldown by 2s (11s -> 9s).
    assert_eq!(
        fx.world.ability_cooldown(fx.hero, AbilityId::ECHO_STOMP, 4),
        9 * rules::TICKS_PER_SECOND
    );

    // Place a second enemy near Astral Spirit at +700.
    let hero_pos = fx.pos(fx.hero);
    let spirit_aim = hero_pos + Vec2::from_ints(700, 0);
    let far_foe = fx.spawn_seated(2, Team::Dire, HeroId::SVEN, (700, 0));
    fx.set_level_and_skills(far_foe, 25, [0, 0, 0, 0, 0]);

    fx.cast(0, ANCESTRAL_SPIRIT, Target::Pos(spirit_aim));
    fx.step(15);
    assert!(fx.world.has_active_astral_spirit(fx.hero));

    // Enable Echo Stomp Shard autocast to teleport to Astral Spirit upon stomp completion.
    if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
        book.slots[usize::from(ECHO_STOMP)].auto_cast = true;
    }

    let near_hp = fx.hp(fx.foe);
    let far_hp = fx.hp(far_foe);
    fx.cast(0, ECHO_STOMP, Target::None);
    // Cast point 0.4s (12 ticks) + channel 1.3s (39 ticks) = 51 ticks.
    fx.step(55);

    assert!(
        fx.hp(fx.foe) < near_hp,
        "Echo Stomp around ET deals Physical dmg"
    );
    assert!(
        fx.hp(far_foe) < far_hp,
        "Echo Stomp around Spirit deals Magical dmg"
    );
    assert!(fx.has_effect(fx.foe, EffectId::ECHO_STOMP_SLEEP));
    assert!(fx.has_effect(far_foe, EffectId::ECHO_STOMP_SLEEP));

    // Shard autocast teleported ET to Astral Spirit's position.
    let et_after = fx.pos(fx.hero);
    assert!(
        et_after.x > hero_pos.x + rules::units(500),
        "Shard Echo Stomp autocast must teleport ET to Astral Spirit"
    );

    // After initial 0.2s stun (6 ticks), small hero damage below wake limit (460) does NOT wake;
    // large hero damage exceeding wake limit wakes the sleeping target.
    fx.step(10);
    push_attack_hit(&mut fx.world, fx.hero, far_foe, 100);
    fx.step(2);
    assert!(
        fx.has_effect(far_foe, EffectId::ECHO_STOMP_SLEEP),
        "damage below wake_damage_limit must not wake sleeping target"
    );
    push_attack_hit(&mut fx.world, fx.hero, far_foe, 800);
    fx.step(2);
    assert!(fx.world.alive(far_foe));
    assert!(
        !fx.has_effect(far_foe, EffectId::ECHO_STOMP_SLEEP),
        "hero damage exceeding wake_damage_limit must wake sleeping target"
    );
}

#[test]
fn elder_titan_astral_spirit_move_return_buffs_and_scepter_immunity() {
    let mut fx = et_fixture(500);
    fx.set_level_and_skills(fx.hero, 20, [4, 4, 0, 1, 1, 3, 1]);
    // L15R (+3.5% hero MS) and L20R (+30 hero damage -> 110 per hero).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(3)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(5)));
    grant_scepter(&mut fx.world, fx.hero);
    refill(&mut fx.world, fx.hero);

    let hero_pos = fx.pos(fx.hero);
    let start_aim = hero_pos + Vec2::from_ints(200, 0);
    let foe_pos = fx.pos(fx.foe);
    let hp_before = fx.hp(fx.foe);
    let dmg_before = stats_of(&fx.world, fx.hero).damage;
    let ms_before = stats_of(&fx.world, fx.hero).move_speed;

    fx.cast(0, ANCESTRAL_SPIRIT, Target::Pos(start_aim));
    fx.step(15);
    assert!(fx.world.has_active_astral_spirit(fx.hero));

    let spirit = fx.world.astral_spirit_unit(fx.hero).unwrap();
    fx.world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(spirit)),
        order: Order::Move {
            target: Target::Pos(foe_pos),
        },
        seq: 1,
        queue: false,
    }]);
    assert!(fx.world.refused.is_empty());
    fx.step(40);
    assert!(
        fx.hp(fx.foe) < hp_before,
        "Astral Spirit pass-through must deal Magical damage"
    );

    // Recall via Return Spirit -> grants damage, MS%, and Scepter Debuff Immunity!
    fx.cast(0, ANCESTRAL_SPIRIT, Target::None);
    fx.step(40);
    assert!(!fx.world.has_active_astral_spirit(fx.hero));
    assert!(fx.has_effect(fx.hero, EffectId::ANCESTRAL_SPIRIT_BUFF));
    assert!(fx.has_effect(fx.hero, EffectId::ANCESTRAL_SPIRIT_IMMUNITY));
    assert!(fx.world.is_debuff_immune(fx.hero));
    // One hero passed through: level 4 `damage_heroes` 80 + 30 (special_bonus_unique_elder_titan)
    // and `move_pct_heroes` 7 + 3.5 (special_bonus_unique_elder_titan_bonus_spirit_speed).
    assert_eq!(stats_of(&fx.world, fx.hero).damage, dmg_before + 110);
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        ms_before.mul_ratio(1105, 1000)
    );
}

#[test]
fn elder_titan_natural_order_dual_aura_base_armor_and_mr_break_and_talent() {
    let mut fx = et_fixture(250);
    fx.set_level_and_skills(fx.hero, 20, [0, 4, 4, 1, 1, 0, 1]);
    fx.world.refresh_stats();

    let armor_before = stats_of(&fx.world, fx.foe).armor;
    let mr_before = stats_of(&fx.world, fx.foe).magic_resist_bp;
    assert!(armor_before > Fixed::ZERO);
    assert!(mr_before > 0);

    // Without Astral Spirit out, ET carries BOTH base armor (100%) and base MR (100%) auras.
    fx.step(2);
    assert!(fx.has_effect(fx.foe, EffectId::NATURAL_ORDER_ARMOR));
    assert!(fx.has_effect(fx.foe, EffectId::NATURAL_ORDER_MAGIC_RESIST));
    assert_eq!(stats_of(&fx.world, fx.foe).armor, Fixed::ZERO);
    assert_eq!(stats_of(&fx.world, fx.foe).magic_resist_bp, 0);

    // Send Astral Spirit far away: foe near ET still loses base armor, but MR aura moves to Spirit!
    let far = fx.pos(fx.hero) + Vec2::from_ints(900, 0);
    fx.cast(0, ANCESTRAL_SPIRIT, Target::Pos(far));
    fx.step(35);
    assert_eq!(stats_of(&fx.world, fx.foe).armor, Fixed::ZERO);
    assert_eq!(
        stats_of(&fx.world, fx.foe).magic_resist_bp,
        mr_before,
        "base MR aura must move to Astral Spirit when Spirit is active"
    );

    // L20L (+150 radius -> 525) reaches a foe at 450 units.
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(4)));
    let mid_foe = fx.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 0));
    fx.step(2);
    assert!(
        fx.has_effect(mid_foe, EffectId::NATURAL_ORDER_ARMOR),
        "L20L +150 radius must reach foe at 450 units"
    );
}

#[test]
fn elder_titan_earth_splitter_delay_pull_slow_bkb_pierce_and_teardown() {
    let mut fx = et_fixture(500);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 0, 0, 3, 1]);
    // L25R (-60s Earth Splitter cooldown: 90s -> 30s).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(7)));
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, AbilityId::EARTH_SPLITTER, 3),
        30 * rules::TICKS_PER_SECOND
    );
    refill(&mut fx.world, fx.hero);

    // Offset enemy perpendicular to the crack line and activate BKB.
    let hero_pos = fx.pos(fx.hero);
    let aim = hero_pos + Vec2::from_ints(800, 0);
    if let Some(t) = fx.world.transform.get_mut(fx.foe) {
        t.pos = hero_pos + Vec2::from_ints(500, 200);
    }
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.use_item(1, 0, Target::None);
    fx.world.set_order(fx.foe, crate::game::UnitOrder::Stand);
    fx.world.forget_walk(fx.foe);
    let hp_before = fx.hp(fx.foe);

    fx.cast(0, EARTH_SPLITTER, Target::Pos(aim));
    // Cast point 0.4s (12 ticks) + crack_time 2.718s (~82 ticks).
    fx.step(80);
    let before_pull = fx.pos(fx.foe);
    fx.step(20);

    assert!(
        fx.hp(fx.foe) < hp_before - Fixed::from_int(100),
        "Earth Splitter must pierce BKB and deal significant split max-HP damage"
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::EARTH_SPLITTER),
        "Earth Splitter slow must pierce BKB"
    );
    let pulled = fx.pos(fx.foe);
    assert_eq!(
        pulled,
        Vec2 {
            x: before_pull.x,
            y: hero_pos.y
        },
        "pulled onto the crack's line"
    );

    fx.world.abilities.get_mut(fx.hero).unwrap().slots[5].cooldown = 0;
    refill(&mut fx.world, fx.hero);
    fx.cast(0, EARTH_SPLITTER, Target::Pos(aim));
    fx.step(25);
    assert_eq!(fx.world.elder_titan.splitters.len(), 1);
    assert!(
        fx.world
            .fow_viewers
            .iter()
            .any(|viewer| viewer.side == Team::Radiant && viewer.at.x > hero_pos.x)
    );
    fx.world.cheats = true;
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    assert!(fx.world.elder_titan.splitters.is_empty());
    assert!(fx.world.elder_titan.spirits.is_empty());
}

#[test]
fn natural_order_keeps_the_deployed_spirits_aura_during_break() {
    let mut fx = et_fixture(900);
    fx.set_level_and_skills(fx.hero, 20, [0, 4, 4, 1, 1, 0, 1]);
    refill(&mut fx.world, fx.hero);
    let at = fx.pos(fx.foe);
    fx.cast(0, ANCESTRAL_SPIRIT, Target::Pos(at));
    fx.step(15);
    let spirit = fx.world.astral_spirit_unit(fx.hero).unwrap();
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 90);
    fx.step(20);
    assert!(fx.has_modifier(fx.foe, |held| held.source == Some(spirit)
        && held.kind.effect_id() == EffectId::NATURAL_ORDER_MAGIC_RESIST));
    assert_eq!(stats_of(&fx.world, fx.foe).magic_resist_bp, 0);
    assert!(!fx.has_effect(fx.foe, EffectId::NATURAL_ORDER_ARMOR));
}

#[test]
fn echo_stomp_draft_without_astral_spirit_fires_both_damage_types() {
    let mut fx = et_fixture(200);
    fx.set_level_and_skills(fx.hero, 20, [4, 0, 4, 0, 0, 0, 1]);
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots
        .retain(|ability| ability.id != AbilityId::ANCESTRAL_SPIRIT);
    refill(&mut fx.world, fx.hero);
    fx.cast(0, ECHO_STOMP, Target::None);
    let damage: Vec<_> = (0..55)
        .flat_map(|_| fx.world.advance_trusted(&[]))
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::ECHO_STOMP)),
                kind,
                ..
            } if target == wire_id(fx.foe) => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(damage.len(), 2);
    assert!(damage.contains(&bota_proto::DamageKind::Magical));
    assert!(damage.contains(&bota_proto::DamageKind::Physical));
    assert!(fx.has_effect(fx.foe, EffectId::NATURAL_ORDER_ARMOR));
    assert!(!fx.has_effect(fx.foe, EffectId::NATURAL_ORDER_MAGIC_RESIST));
}

#[test]
fn undeployed_learned_spirit_supplies_native_magical_stomp() {
    let mut fx = et_fixture(200);
    fx.set_level_and_skills(fx.hero, 20, [4, 4, 4, 1, 1, 0, 1]);
    fx.set_level_and_skills(fx.foe, 20, [0, 0, 0, 0]);
    refill(&mut fx.world, fx.hero);
    refill(&mut fx.world, fx.foe);
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Stand);
    fx.world.set_order(fx.foe, crate::game::UnitOrder::Stand);
    assert!(fx.world.astral_spirit_unit(fx.hero).is_none());

    // 1. Learned Astral Spirit not deployed: Echo Stomp emits both Physical and Magical stomps at ET's body.
    fx.cast(0, ECHO_STOMP, Target::None);
    let damage: Vec<_> = (0..55)
        .flat_map(|_| fx.world.advance_trusted(&[]))
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::ECHO_STOMP)),
                kind,
                ..
            } if target == wire_id(fx.foe) => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(damage.len(), 2, "expected both stomp damage components");
    assert!(damage.contains(&bota_proto::DamageKind::Physical));
    assert!(damage.contains(&bota_proto::DamageKind::Magical));

    // 2. Deploy and return Astral Spirit, then Echo Stomp again: Magical stomp still fires at ET's body.
    let spirit_aim = fx.pos(fx.hero) + Vec2::from_ints(0, 500);
    fx.cast(0, ANCESTRAL_SPIRIT, Target::Pos(spirit_aim));
    fx.step(15);
    assert!(fx.world.astral_spirit_unit(fx.hero).is_some());
    fx.world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Cast {
            slot: bota_proto::AbilitySlot(ANCESTRAL_SPIRIT),
            target: Target::None,
        },
        seq: 1,
        queue: false,
    }]);
    fx.step(60);
    assert!(fx.world.astral_spirit_unit(fx.hero).is_none());

    fx.world.abilities.get_mut(fx.hero).unwrap().slots[0].cooldown = 0;
    refill(&mut fx.world, fx.hero);
    refill(&mut fx.world, fx.foe);
    fx.world.transform.get_mut(fx.foe).unwrap().pos = fx.pos(fx.hero) + Vec2::from_ints(200, 0);
    fx.cast(0, ECHO_STOMP, Target::None);
    let damage_after_return: Vec<_> = (0..55)
        .flat_map(|_| fx.world.advance_trusted(&[]))
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::ECHO_STOMP)),
                kind,
                ..
            } if target == wire_id(fx.foe) => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(damage_after_return.len(), 2);
    assert!(damage_after_return.contains(&bota_proto::DamageKind::Physical));
    assert!(damage_after_return.contains(&bota_proto::DamageKind::Magical));
}

#[test]
fn a_drafted_meepo_clone_carries_its_own_natural_order() {
    let mut f = HeroTestFixture::draft(
        HeroId::AXE,
        [
            AbilityId::ECHO_STOMP,
            AbilityId::ANCESTRAL_SPIRIT,
            AbilityId::NATURAL_ORDER,
        ],
        AbilityId::DIVIDED_WE_STAND,
    );
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    for held in &mut book.slots {
        if matches!(
            held.id,
            AbilityId::NATURAL_ORDER | AbilityId::DIVIDED_WE_STAND
        ) {
            held.level = 1;
        }
    }
    f.step(2);
    let clone = f
        .world
        .linked_members(f.hero)
        .next()
        .expect("a drafted clone");
    assert_eq!(f.world.carried_level(clone, AbilityId::NATURAL_ORDER), 1);
    let foe = f.foe;
    let beside = f.world.pos(foe).unwrap() + Vec2::from_ints(100, 0);
    f.world.transform.get_mut(clone).unwrap().pos = beside;
    f.world.transform.get_mut(f.hero).unwrap().pos = f.mid + Vec2::from_ints(-4000, 0);
    f.world.settle();
    f.step(2);
    assert!(
        f.has_effect(foe, EffectId::NATURAL_ORDER_ARMOR),
        "the clone's own aura strips the foe beside it"
    );
}
