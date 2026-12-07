//! Oracle (`npc_dota_hero_oracle`) black-box causal E2E tests.

use bota_core::{POWER_ROTATION, rules};
use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, DraftedKit, EffectId as Ef, Fixed, HeroId, Inflictor,
    ItemId, ObjectiveKind, ObjectiveSet, RuneKind, SlotId, StatusFlags, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, IntoItem, ScenarioBuilder, SeatHandle, SeatSpec, TestServer,
    assert_duration_approx, ms, secs,
};

const ALLY_200: Vec2 = Vec2::from_ints(8200, 5000);
const FOE_150: Vec2 = Vec2::from_ints(8150, 5000);
const FOE_250: Vec2 = Vec2::from_ints(8250, 5000);
const FOE_400: Vec2 = Vec2::from_ints(8400, 5000);
const FOE_FAR: Vec2 = Vec2::from_ints(9500, 5000);

const DECK_CARDS: [Ef; 5] = [
    Ef::ORACLE_DECK_DEATH,
    Ef::ORACLE_DECK_THE_FOOL,
    Ef::ORACLE_DECK_THE_WORLD,
    Ef::ORACLE_DECK_THE_LOVERS,
    Ef::ORACLE_DECK_THE_TOWER,
];

fn current_deck_card(s: &TestServer, oracle: SeatHandle) -> Option<Ef> {
    let view = s.view(oracle);
    DECK_CARDS.into_iter().find(|&c| view.has_effect(c))
}

/// Finds a deterministic match seed where Oracle's Scepter Diviner's Deck draws `want` immediately.
fn oracle_with_card(
    want: Ef,
    with_ally: bool,
) -> (TestServer, SeatHandle, Option<SeatHandle>, SeatHandle) {
    for seed in 1u64..=128 {
        if with_ally {
            let (mut s, [oracle, ally, foe]) = ScenarioBuilder::new()
                .arena_defaults()
                .seed(seed)
                .seats([
                    SeatSpec::radiant(HeroId::ORACLE)
                        .at(ARENA_WEST)
                        .level(12)
                        .scepter(),
                    SeatSpec::radiant(HeroId::SVEN).at(ALLY_200),
                    SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
                ])
                .build();
            s.advance(ms(100));
            if current_deck_card(&s, oracle) == Some(want) {
                return (s, oracle, Some(ally), foe);
            }
        } else {
            let (mut s, [oracle, foe]) = ScenarioBuilder::new()
                .arena_defaults()
                .seed(seed)
                .seats([
                    SeatSpec::radiant(HeroId::ORACLE)
                        .at(ARENA_WEST)
                        .level(12)
                        .scepter(),
                    SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
                ])
                .build();
            s.advance(ms(100));
            if current_deck_card(&s, oracle) == Some(want) {
                return (s, oracle, None, foe);
            }
        }
    }
    panic!("failed to find deterministic seed drawing {want:?}");
}

#[test]
fn oracle_l1_stats_and_prognosticate_innate() {
    let (mut s, [oracle, _foe]) = TestServer::arena_duel(HeroId::ORACLE, HeroId::PUDGE);
    s.advance(ms(100));
    let st = s.view(oracle);
    assert_eq!(st.move_speed, Fixed::from_int(295));
    assert_eq!(st.attack_range, Fixed::from_int(625));
    assert_eq!(st.attributes.strength.to_int(), 20);
    assert_eq!(st.attributes.agility.to_int(), 15);
    assert_eq!(st.attributes.intelligence.to_int(), 26);
    assert!(st.has_effect(Ef::ORACLE_PROGNOSTICATE));
}

#[test]
fn fortunes_end_channels_roots_dispels_enemy_buffs_and_allied_debuffs() {
    let (mut s, [oracle, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::FORTUNES_END, 4),
            SeatSpec::dire(HeroId::NIGHT_STALKER)
                .at(FOE_400)
                .level(10)
                .learn(Ab::VOID, 4)
                .item(ItemId::PHASE_BOOTS),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    // Give foe a Basic-dispellable buff (Phase Boots) and Oracle a Basic-dispellable debuff (Void).
    s.hero(foe).use_item(ItemId::PHASE_BOOTS).until_cast();
    s.hero(foe).cast_on(Ab::VOID, oracle).until_cast();
    s.wait_for_status_end(oracle, StatusFlags::STUNNED, secs(1.0));
    assert!(s.view(foe).is_phased());
    assert!(s.view(oracle).has_effect(Ef::NIGHT_STALKER_VOID));

    // Cast Fortune's End on enemy (full channel -> hit): damages, roots, Basic Dispels enemy buff.
    let hp_before = s.view(foe).hp;
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, foe)
        .until_effect(foe, Ef::ORACLE_FORTUNES_END);
    assert!(
        s.view(foe).hp < hp_before,
        "Fortune's End must deal Magical damage"
    );
    assert!(
        s.view(foe).has_effect(Ef::ORACLE_FORTUNES_END),
        "enemy must be rooted"
    );
    assert!(s.view(foe).is_rooted());
    assert!(
        !s.view(foe).is_phased(),
        "Fortune's End must Basic Dispel enemy buffs"
    );

    // Self-cast Fortune's End: Basic Dispels allied debuff without damaging ally.
    s.hero(oracle).refresh();
    s.hero(foe).refresh().cast_on(Ab::VOID, oracle).until_cast();
    s.wait_for_status_end(oracle, StatusFlags::STUNNED, secs(1.0));
    assert!(s.view(oracle).has_effect(Ef::NIGHT_STALKER_VOID));
    let self_hp = s.view(oracle).hp;
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, oracle)
        .until_cast();
    s.wait_for_channel_end(oracle, secs(3.5));
    s.advance(ms(200));
    assert!(
        !s.view(oracle).has_effect(Ef::NIGHT_STALKER_VOID),
        "ally Fortune's End must dispel debuffs"
    );
    assert!(
        s.view(oracle).hp >= self_hp,
        "ally Fortune's End must not damage ally"
    );
}

#[test]
fn fortunes_end_linkens_and_l25r_constant_purge() {
    let (mut s, [oracle, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::FORTUNES_END, 4)
                .talent("special_bonus_unique_oracle_7"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_400)
                .item(ItemId::LINKENS_SPHERE)
                .item(ItemId::PHASE_BOOTS),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    // Linken's Sphere blocks first Fortune's End and enters cooldown.
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.wait_for_channel_end(oracle, secs(3.5));
    s.advance(ms(600));
    assert!(!s.view(foe).has_effect(Ef::ORACLE_FORTUNES_END));
    assert!(
        !s.view(foe).item_ready(ItemId::LINKENS_SPHERE),
        "Linken's Sphere must spend its spell block"
    );

    // Refresh Oracle only (not foe's Linken's Sphere!); second cast lands and L25R purges buffs.
    s.hero(oracle)
        .refresh_hero(true, true)
        .cast_on(Ab::FORTUNES_END, foe)
        .until_effect(foe, Ef::ORACLE_FORTUNES_END);
    assert!(s.view(foe).has_effect(Ef::ORACLE_FORTUNES_END));
    s.hero(foe).use_item(ItemId::PHASE_BOOTS).until_cast();
    s.advance(ms(150));
    assert!(
        !s.view(foe).is_phased(),
        "L25R constant purge must continuously dispel enemy buffs while rooted"
    );
}

#[test]
fn fates_edict_disarms_enemy_and_grants_100_mr_to_ally() {
    // Reconciled directly against live Dota 7.42a verification in Batch 1.
    let (mut s, [oracle, ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::FATES_EDICT, 4),
            SeatSpec::radiant(HeroId::SVEN).at(ALLY_200),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_400),
        ])
        .build();

    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    assert!(s.view(foe).has_effect(Ef::ORACLE_FATES_EDICT));
    assert!(s.view(foe).is_disarmed(), "Fate's Edict must disarm enemy");
    assert_eq!(s.view(foe).magic_resist_bp(), rules::NOMINAL_BP);

    s.hero(oracle)
        .refresh()
        .cast_on(Ab::FATES_EDICT, ally)
        .until_cast();
    assert!(s.view(ally).has_effect(Ef::ORACLE_FATES_EDICT_RESISTANCE));
    assert!(s.view(ally).is_disarmed());
    assert_eq!(s.view(ally).magic_resist_bp(), rules::NOMINAL_BP);
}

#[test]
fn purifying_flames_non_lethal_on_ally_heals_and_l15l_enemy_amp() {
    let (mut s, [oracle, ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(15)
                .learn(Ab::PURIFYING_FLAMES, 4),
            SeatSpec::radiant(HeroId::SVEN).at(ALLY_200),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_400).level(15),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    // Low-HP ally survives Purifying Flames at >= 1 HP and regenerates above starting HP.
    s.hero(ally).set_pools(10, 100);
    let low_hp = s.view(ally).hp;
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    assert!(
        s.is_alive(ally),
        "Purifying Flames must be non-lethal on allies"
    );
    assert!(s.view(ally).hp >= 1);
    assert!(s.view(ally).has_effect(Ef::ORACLE_PURIFYING_FLAMES));
    s.advance(secs(3.0));
    assert!(
        s.view(ally).hp > low_hp,
        "Purifying Flames HoT must heal ally above starting HP"
    );

    // Compare enemy damage before and after L15L (+25% enemy damage talent).
    s.hero(oracle).refresh();
    let m1 = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    let dmg_base = s
        .events_for(oracle)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::PURIFYING_FLAMES))
        .total();
    assert!(dmg_base > 0);

    s.hero(oracle)
        .talent("special_bonus_unique_oracle_8")
        .refresh();
    let m2 = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    let dmg_talented = s
        .events_for(oracle)
        .since(m2)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::PURIFYING_FLAMES))
        .total();
    assert!(
        dmg_talented > dmg_base,
        "L15L must amplify Purifying Flames enemy damage ({dmg_talented} > {dmg_base})"
    );
}

#[test]
fn rain_of_destiny_shard_heals_allies_damages_enemies_and_shifts_heal_amp() {
    let (mut s, [oracle, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(10)
                .shard()
                .item("item_mekansm"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_250)
                .level(10)
                .item("item_mekansm"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    s.hero(oracle).set_pools(30, 100);
    s.hero(foe).set_pools(60, 100);

    let oracle_hp0 = s.view(oracle).hp;
    let foe_hp0 = s.view(foe).hp;
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(oracle, Ef::ORACLE_RAIN_OF_DESTINY, secs(1.0));
    s.wait_for_effect(foe, Ef::ORACLE_RAIN_OF_DESTINY, secs(1.0));
    s.advance(secs(1.5));

    assert!(
        s.view(oracle).hp > oracle_hp0,
        "Rain of Destiny must heal allies"
    );
    assert!(
        s.view(foe).hp < foe_hp0,
        "Rain of Destiny must damage enemies"
    );

    // Verify +15% ally / -15% enemy heal amp via real Mekansm heal (250 base).
    s.hero(oracle).set_pools(30, 100);
    s.hero(foe).set_pools(30, 100);
    let m = s.checkpoint();
    s.hero(oracle).use_item("item_mekansm").until_cast();
    s.hero(foe).use_item("item_mekansm").until_cast();
    let ally_mek = s.healed_on_by(
        oracle,
        oracle,
        Inflictor::Item("item_mekansm".resolve_item()),
        m,
    );
    let enemy_mek = s.healed_on_by(foe, foe, Inflictor::Item("item_mekansm".resolve_item()), m);
    assert!(
        ally_mek > 250 && enemy_mek < 250,
        "Rain of Destiny must amplify ally heal ({ally_mek}) and reduce enemy heal ({enemy_mek})"
    );
}

#[test]
fn diviners_deck_scepter_rotates_tarot_cards_and_card_returns_on_buyback() {
    let (mut s, oracle, _, _foe) = oracle_with_card(Ef::ORACLE_DECK_DEATH, false);
    let first = Ef::ORACLE_DECK_DEATH;
    let left_start = s
        .view(oracle)
        .effect_remaining(first)
        .expect("timed Tarot card");
    assert_duration_approx(
        left_start,
        secs(90.0),
        secs(1.0),
        "Diviner's Deck 90s duration",
    );

    // Death strips card buff; Buyback restores the exact same card with its remaining duration.
    s.hero(oracle).set_gold(10_000).suicide();
    assert!(!s.is_alive(oracle));
    s.advance(secs(1.0));
    s.hero(oracle).buyback();
    s.wait_for_respawn(oracle, secs(1.0));
    assert!(
        s.view(oracle).has_effect(first),
        "drawn Tarot card must return after respawn/buyback"
    );
    let left_after_bb = s
        .view(oracle)
        .effect_remaining(first)
        .expect("remaining time");
    assert!(
        left_after_bb < left_start && left_after_bb > secs(85.0),
        "returned card must preserve remaining duration ({left_after_bb:?})"
    );

    // Wait for card expiry -> deck rotates to a distinct Tarot card.
    s.wait_for_effect_end(oracle, first, secs(95.0));
    let second = current_deck_card(&s, oracle).expect("rotated Tarot card");
    assert_ne!(
        second, first,
        "Diviner's Deck must rotate to a distinct card"
    );
}

#[test]
fn diviners_deck_the_fool_the_world_and_the_lovers_effects() {
    // The Fool: doubles Bounty Rune gold.
    let (mut s_fool, oracle, _, _) = oracle_with_card(Ef::ORACLE_DECK_THE_FOOL, false);
    let rune_pos = ARENA_WEST + Vec2::from_ints(80, 0);
    s_fool.hero(oracle).at(ARENA_WEST);
    let gold0 = s_fool.player(oracle).gold();
    s_fool.spawn_rune(RuneKind::Bounty, rune_pos);
    let rune = *s_fool
        .view_of(oracle)
        .runes
        .iter()
        .filter(|r| r.kind == RuneKind::Bounty)
        .min_by_key(|r| r.pos.distance_squared(rune_pos))
        .expect("spawned bounty rune");
    let expected_base = rune.gold.unwrap_or(40);
    s_fool
        .hero(oracle)
        .at(rune.pos + Vec2::from_ints(-40, 0))
        .take(rune.id);
    s_fool.wait_until(secs(3.0), "Oracle picks up Bounty Rune", |s| {
        s.view_of(oracle).runes.iter().all(|r| r.id != rune.id)
    });
    assert!(
        s_fool.player(oracle).gold() - gold0 >= expected_base * 2 - 2,
        "The Fool must double Bounty Rune gold (got +{}, base={expected_base})",
        s_fool.player(oracle).gold() - gold0
    );

    // The World: grants additional Intelligence-derived magic resistance compared to baseline.
    let (mut s_base, [o_base, _]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(12)
                .item("item_mystic_staff"),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
        ])
        .build();
    s_base.advance(ms(100));
    let base_mr = s_base.view(o_base).magic_resist_bp();
    let (mut s_world, o_world, _, _) = oracle_with_card(Ef::ORACLE_DECK_THE_WORLD, false);
    s_world.hero(o_world).item("item_mystic_staff");
    let world_mr = s_world.view(o_world).magic_resist_bp();
    assert!(
        world_mr > base_mr,
        "The World must grant extra INT-derived magic resistance ({world_mr} > {base_mr})"
    );

    // The Lovers: +40% outgoing heal amp on another hero (not self-restoration).
    let (mut s_lov, o_lov, ally_opt, _) = oracle_with_card(Ef::ORACLE_DECK_THE_LOVERS, true);
    let ally = ally_opt.unwrap();
    s_lov.hero(o_lov).item("item_mekansm");
    s_lov.hero(ally).set_pools(20, 100);
    let m = s_lov.checkpoint();
    s_lov.hero(o_lov).use_item("item_mekansm").until_cast();
    let ally_healed = s_lov.healed_on_by(
        o_lov,
        ally,
        Inflictor::Item("item_mekansm".resolve_item()),
        m,
    );
    // Mekansm heals 250 base; with The Lovers (+40% outgoing) -> 350.
    assert!(
        ally_healed >= 345,
        "The Lovers must amplify outgoing heal to ally by +40% (250 -> 350, got {ally_healed})"
    );
}

#[test]
fn false_promise_strong_dispels_delays_damage_doubles_heals_and_kills_when_net_lethal() {
    let (mut s, [oracle, ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::FALSE_PROMISE, 1)
                .talent("special_bonus_unique_oracle_9"),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ALLY_200)
                .item("item_mekansm"),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_400),
        ])
        .build();
    s.hero(oracle)
        .control(oracle, ControlKind::Disarm, secs(35.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(35.0));
    s.hero(ally).control(ally, ControlKind::Disarm, secs(35.0));

    // Cast range: 800 at L1 -> 900 at L3 (rooted Oracle cannot cast at 880u until L3).
    s.hero(ally).at(ARENA_WEST + Vec2::from_ints(880, 0));
    s.hero(oracle).control(oracle, ControlKind::Root, secs(5.0));
    let _ = s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally);
    s.advance(ms(500));
    assert!(
        !s.view(ally).has_effect(Ef::ORACLE_FALSE_PROMISE),
        "L1 800u must not reach 880u"
    );
    s.hero(oracle).stop().learn(Ab::FALSE_PROMISE, 2);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    assert!(
        s.view(ally).has_effect(Ef::ORACLE_FALSE_PROMISE),
        "L3 900u reaches 880u"
    );
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, secs(12.0));
    s.hero(ally).at(ALLY_200);
    s.hero(oracle).refresh();

    // Strong Dispel removes stun and L10L grants +8 armor.
    s.hero(foe).stun(ally, secs(4.0));
    assert!(s.view(ally).is_stunned());
    let armor0 = s.view(ally).armor;
    s.hero(ally).set_pools(45, 100);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    assert!(s.view(ally).has_effect(Ef::ORACLE_FALSE_PROMISE));
    assert!(
        !s.view(ally).is_stunned(),
        "False Promise must Strong Dispel"
    );
    assert!(s.view(ally).armor >= armor0 + Fixed::from_int(8));

    // Lethal damage + Mekansm heal (275 * 2 = 550 > 450 damage) during False Promise: HP frozen, survives.
    let hp_frozen = s.view(ally).hp;
    s.hero(foe).damage_on(ally, 450, DamageKind::Pure);
    assert!(s.is_alive(ally));
    assert_eq!(
        s.view(ally).hp,
        hp_frozen,
        "damage delayed during False Promise"
    );
    s.hero(ally).use_item("item_mekansm").until_cast();
    assert_eq!(
        s.view(ally).hp,
        hp_frozen,
        "healing delayed during False Promise"
    );
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, secs(12.0));
    assert!(s.is_alive(ally), "2x delayed heal > damage must save ally");
    assert!(s.view(ally).hp > hp_frozen);

    // Lethal net damage with no heal kills on False Promise expiry.
    s.hero(oracle).refresh();
    s.hero(ally).set_pools(30, 100);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(foe)
        .damage_on(ally, 800, DamageKind::Pure)
        .damage_on(ally, 800, DamageKind::Pure);
    assert!(
        s.is_alive(ally),
        "ally survives while False Promise is active"
    );
    s.wait_for_death(ally, secs(12.0));
}

#[test]
fn false_promise_shallow_grave_manta_delay_allied_flames_and_ice_blast() {
    // 1. Shallow Grave saves ally at 1 HP on False Promise expiry.
    let (mut s, [oracle, ally, dazzle, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(8)
                .learn(Ab::FALSE_PROMISE, 1),
            SeatSpec::radiant(HeroId::SVEN).at(ALLY_200),
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(Vec2::from_ints(8300, 5000))
                .level(7)
                .learn(Ab::SHALLOW_GRAVE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
        ])
        .build();
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(foe)
        .damage_on(ally, 800, DamageKind::Pure)
        .damage_on(ally, 800, DamageKind::Pure);
    s.advance(secs(6.0));
    s.hero(dazzle).cast_on(Ab::SHALLOW_GRAVE, ally).until_cast();
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, secs(3.0));
    assert!(
        s.is_alive(ally),
        "Shallow Grave must save ally from False Promise"
    );
    assert_eq!(s.view(ally).hp, 1);

    // 2. Hidden/banished target (Manta Style) delays lethal settlement until return.
    let (mut s2, [oracle2, ally2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(8)
                .learn(Ab::FALSE_PROMISE, 1),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ALLY_200)
                .item(ItemId::MANTA),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
        ])
        .build();
    s2.hero(oracle2)
        .cast_on(Ab::FALSE_PROMISE, ally2)
        .until_cast();
    s2.hero(foe2)
        .damage_on(ally2, 800, DamageKind::Pure)
        .damage_on(ally2, 800, DamageKind::Pure);
    // Wait until ~50ms left on False Promise, then trigger Manta split (0.1s banish).
    s2.wait_until(secs(8.0), "False Promise nearly expired", |s| {
        s.view(ally2)
            .effect_remaining(Ef::ORACLE_FALSE_PROMISE)
            .is_some_and(|d| d <= ms(70))
    });
    s2.hero(ally2).use_item(ItemId::MANTA).until_cast();
    s2.wait_for_effect_end(ally2, Ef::ORACLE_FALSE_PROMISE, secs(1.0));
    s2.wait_for_death(ally2, secs(1.0));

    // 3. Delayed allied Purifying Flames damage (even after HoT is dispelled) cannot kill ally.
    let (mut s3, [oracle3, ally3, foe3]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(12)
                .learn(Ab::PURIFYING_FLAMES, 4)
                .learn(Ab::FALSE_PROMISE, 2),
            SeatSpec::radiant(HeroId::SVEN).at(ALLY_200),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_400)
                .item("item_nullifier"),
        ])
        .build();
    s3.hero(foe3).control(foe3, ControlKind::Disarm, secs(15.0));
    s3.hero(ally3).set_pools(10, 100);
    let hp_low = s3.view(ally3).hp;
    s3.hero(oracle3)
        .cast_on(Ab::FALSE_PROMISE, ally3)
        .until_cast();
    s3.hero(oracle3)
        .cast_on(Ab::PURIFYING_FLAMES, ally3)
        .until_cast();
    // Basic dispel ally's Purifying Flames HoT with Nullifier so only allied Flames damage remains.
    s3.hero(foe3)
        .use_item_on("item_nullifier", ally3)
        .until_hit();
    s3.wait_for_effect_end(ally3, Ef::ORACLE_FALSE_PROMISE, secs(12.0));
    assert!(
        s3.is_alive(ally3),
        "delayed allied Flames must remain non-lethal"
    );
    assert!(s3.view(ally3).hp < hp_low);

    // 4. Banked False Promise healing cannot settle through Ancient Apparition Ice Blast.
    let (mut s4, [oracle4, aa]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(8)
                .learn(Ab::FALSE_PROMISE, 1)
                .item("item_mekansm"),
            SeatSpec::dire(HeroId::ANCIENT_APPARITION)
                .at(FOE_400)
                .level(6)
                .learn(Ab::ICE_BLAST, 1),
        ])
        .build();
    s4.hero(aa).control(aa, ControlKind::Disarm, secs(15.0));
    s4.hero(oracle4).set_pools(40, 100);
    let hp_before = s4.view(oracle4).hp;
    s4.hero(oracle4)
        .cast_on(Ab::FALSE_PROMISE, oracle4)
        .until_cast();
    s4.hero(oracle4).use_item("item_mekansm").until_cast();
    // Launch Ice Blast so frostbite is active when False Promise expires.
    s4.advance(secs(4.5));
    s4.hero(aa).cast_on(Ab::ICE_BLAST, ARENA_WEST).until_cast();
    s4.advance(ms(150));
    s4.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s4.wait_for_effect(oracle4, Ef::ICE_BLAST, secs(3.0));
    s4.wait_for_effect_end(oracle4, Ef::ORACLE_FALSE_PROMISE, secs(6.0));
    assert!(
        s4.view(oracle4).hp <= hp_before,
        "Ice Blast must block banked False Promise healing (before={hp_before}, after={})",
        s4.view(oracle4).hp
    );
}

#[test]
fn reapers_scythe_during_borrowed_time_banks_promise_healing_and_keeps_aeon_ready() {
    let (mut s, [oracle, abaddon, necro]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(8)
                .learn(Ab::FALSE_PROMISE, 1),
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ALLY_200)
                .level(18)
                .learn(Ab::BORROWED_TIME, 3)
                .item(ItemId::AEON_DISK),
            SeatSpec::dire(HeroId::NECROPHOS)
                .at(FOE_400)
                .level(6)
                .learn(Ab::REAPERS_SCYTHE, 1),
        ])
        .build();
    s.hero(necro)
        .control(necro, ControlKind::Disarm, secs(15.0));
    s.hero(abaddon).set_pools(25, 100);

    s.hero(oracle)
        .cast_on(Ab::FALSE_PROMISE, abaddon)
        .until_cast();
    let hp_frozen = s.view(abaddon).hp;
    s.hero(abaddon).cast(Ab::BORROWED_TIME).until_cast();
    s.hero(necro)
        .cast_on(Ab::REAPERS_SCYTHE, abaddon)
        .until_cast();
    s.advance(secs(2.5));

    // Aeon Disk must remain ready (untouched) and HP frozen until False Promise ends -> heals!
    assert!(s.view(abaddon).item_ready(ItemId::AEON_DISK));
    assert_eq!(s.view(abaddon).hp, hp_frozen);
    s.wait_for_effect_end(abaddon, Ef::ORACLE_FALSE_PROMISE, secs(10.0));
    assert!(s.is_alive(abaddon));
    assert!(
        s.view(abaddon).hp > hp_frozen + 100,
        "Reaper's Scythe converted by Borrowed Time must bank healing in False Promise"
    );
}

#[test]
fn fortunes_end_dispels_cyclone_in_aoe_lotus_reflect_linkens_and_ad_reset() {
    // 1. Direct targeting of Cycloned unit is rejected; AoE splash dispels Cyclone before damage.
    let (mut s, [oracle, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::FORTUNES_END, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_150)
                .item(ItemId::CYCLONE),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    s.hero(foe).use_item_on(ItemId::CYCLONE, foe).until_cast();
    assert!(s.view(foe).is_invulnerable());
    s.hero(oracle)
        .try_cast_on(Ab::FORTUNES_END, foe)
        .expect_any_rejected();

    let hp_before = s.view(foe).hp;
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, oracle)
        .until_cast();
    s.advance(ms(250));
    s.hero(oracle).stop();
    s.wait_for_effect(foe, Ef::ORACLE_FORTUNES_END, secs(2.0));
    assert!(
        !s.view(foe).is_invulnerable(),
        "AoE Fortune's End must dispel Cyclone"
    );
    assert!(
        s.view(foe).hp < hp_before,
        "dispel happens before damage resolves"
    );

    // 2. Reflected Fortune's End via Lotus Orb spends recipient's Linken's Sphere only.
    let (mut s2, [oracle2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::FORTUNES_END, 4)
                .item(ItemId::LINKENS_SPHERE)
                .item(ItemId::LOTUS_ORB),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_150)
                .item(ItemId::LOTUS_ORB),
        ])
        .build();
    s2.hero(oracle2)
        .use_item_on(ItemId::LOTUS_ORB, oracle2)
        .until_cast();
    s2.hero(foe2)
        .use_item_on(ItemId::LOTUS_ORB, foe2)
        .until_cast();
    s2.hero(oracle2).cast_on(Ab::FORTUNES_END, foe2).until_hit();
    s2.advance(ms(500));
    assert!(!s2.view(oracle2).item_ready(ItemId::LINKENS_SPHERE));
    assert!(s2.view(foe2).has_effect(Ef::ORACLE_FORTUNES_END));
    assert!(!s2.view(oracle2).has_effect(Ef::ORACLE_FORTUNES_END));

    // 3. ResetHero clears Rain of Destiny, False Promise, and Diviner's Deck runtime state.
    let (mut s3, [oracle3, _]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(12)
                .learn(Ab::FALSE_PROMISE, 2)
                .shard()
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_400),
        ])
        .build();
    s3.hero(oracle3)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s3.hero(oracle3)
        .cast_on(Ab::FALSE_PROMISE, oracle3)
        .until_cast();
    assert!(s3.view(oracle3).has_effect(Ef::ORACLE_FALSE_PROMISE));
    s3.hero(oracle3).reset_hero();
    assert!(!s3.view(oracle3).has_effect(Ef::ORACLE_FALSE_PROMISE));
    assert!(!s3.view(oracle3).has_effect(Ef::ORACLE_RAIN_OF_DESTINY));
    assert!(current_deck_card(&s3, oracle3).is_none());

    // 4. Ability Draft: drafted Fate's Edict learns and casts from its projected slot.
    let (mut s4, [hero4, foe4]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::RAZE_NEAR, Ab::FATES_EDICT, Ab::PURIFYING_FLAMES],
                Ab::FALSE_PROMISE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).level(10),
            SeatSpec::dire(HeroId::LION).at(FOE_400),
        ])
        .build();
    s4.hero(hero4).learn_ability_order(Ab::FATES_EDICT);
    s4.hero(hero4).cast_on(Ab::FATES_EDICT, foe4).until_cast();
    assert!(s4.view(foe4).has_effect(Ef::ORACLE_FATES_EDICT));
}

#[test]
fn prognosticate_matches_spawned_power_runes_and_reveals_roshan_timer_to_team() {
    let (mut s, [oracle, foe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_spectator()
        .rule(|r| {
            r.objectives = ObjectiveSet::NONE.with(ObjectiveKind::Roshan);
        })
        .seats([
            SeatSpec::radiant(HeroId::ORACLE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
        ])
        .build();

    // Check predicted power rune side matches real spawns at minutes 6, 8, 10 (Radiant & spectator see it, Dire does not).
    for minute in [6u32, 8, 10] {
        s.set_game_time(minute * 60 - 2);
        let predicted = s.view_of(oracle).predicted_power_rune;
        assert!(
            predicted.is_some(),
            "Oracle team must see power rune prediction"
        );
        assert_eq!(
            s.view_of(foe).predicted_power_rune,
            None,
            "enemy must not see prediction"
        );
        assert_eq!(s.full_view().predicted_power_rune, predicted);

        s.wait_for_game_clock((minute * 60) as i32, secs(4.0));
        s.advance(ms(100));
        let spawned = s
            .full_view()
            .runes
            .iter()
            .find(|r| POWER_ROTATION.has(r.kind))
            .map(|r| r.pos);
        assert_eq!(
            predicted, spawned,
            "Prognosticate must match spawned power rune at min {minute}"
        );
    }

    // Kill Roshan and verify predicted_respawn_at is revealed to Radiant & spectator, hidden from Dire.
    let roshan_pos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan standing")
        .pos;
    s.hero(oracle).at(roshan_pos + Vec2::from_ints(-150, 0));
    let roshan = s.require_unit(oracle, |u| u.kind == UnitKind::Roshan);
    s.hero(oracle).destroy(roshan);
    s.advance(ms(100));
    let rad_pred = s.view_of(oracle).lairs[0].predicted_respawn_at;
    assert!(
        rad_pred.is_some(),
        "Prognosticate must reveal Roshan respawn time to team"
    );
    assert_eq!(s.view_of(foe).lairs[0].predicted_respawn_at, None);
    assert_eq!(s.full_view().lairs[0].predicted_respawn_at, rad_pred);
}

#[test]
fn oracle_fortunes_end_rejects_direct_targeting_of_invulnerable_unit() {
    use bota_proto::{AbilityId, HeroId, Order, StatusFlags, Target, Team, UnitKind};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
    // COMB-20: Oracle Fortune's End rejects direct targeting of invulnerable Cycloned enemy.
    let (mut srv20, [oracle, sven20]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::FORTUNES_END, 4)
                .item(item("item_cyclone")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv20.hero(oracle).use_item_on(item("item_cyclone"), sven20);
    srv20.wait_until(secs(1.0), "Sven cycloned", |s| {
        s.view(sven20).statuses.bits & StatusFlags::INVULNERABLE != 0
    });
    let fe_slot = srv20
        .view(oracle)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::FORTUNES_END)
        .map(|i| bota_proto::AbilitySlot(i as u8))
        .unwrap();
    let sven20_in_oracle_view = srv20
        .find_unit(oracle, |u| u.kind == UnitKind::Hero && u.team == Team::Dire)
        .unwrap();
    let sven20_id = srv20.unit_view(sven20_in_oracle_view).id;
    assert!(
        !srv20
            .hero(oracle)
            .try_order(Order::Cast {
                slot: fe_slot,
                target: Target::Unit(sven20_id),
            })
            .is_accepted(),
        "COMB-20: Oracle Fortune's End rejects direct targeting of invulnerable unit"
    );
}

#[test]
fn oracle_false_promise_settles_damage_after_astral_imprisonment_ends() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [oracle, od]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(13)
                .max_abilities()
                .refresh(),
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(east(ARENA_WEST, 170))
                .level(13)
                .max_abilities()
                .refresh(),
        ])
        .build();
    s.hero(oracle)
        .cast_on(AbilityId::FALSE_PROMISE, od)
        .until_effect(od, EffectId::ORACLE_FALSE_PROMISE);
    let hp = s.view(od).hp;
    s.hero(od).damage(300, DamageKind::Pure);
    assert_eq!(s.view(od).hp, hp);
    let left = s
        .view(od)
        .effect_remaining(EffectId::ORACLE_FALSE_PROMISE)
        .expect("False Promise remaining");
    s.advance(left.saturating_sub(secs(0.9)));
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
        .until_effect(od, EffectId::ASTRAL_IMPRISONMENT_PRISON);
    s.wait_for_effect_end(od, EffectId::ORACLE_FALSE_PROMISE, secs(1.5));
    let hp_banished = s.view(od).hp;
    s.wait_for_effect_end(od, EffectId::ASTRAL_IMPRISONMENT_PRISON, secs(5.0));
    s.advance(ms(100));
    let hp_released = s.view(od).hp;
    assert!(hp_banished == hp && hp_released <= hp - 100);
}

#[test]
fn oracle_rain_of_destiny_published_in_world_view_zones() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;

    let (mut s, [oracle, axe]) = TestServer::arena_duel_at(HeroId::ORACLE, HeroId::AXE, 200);
    s.hero(oracle).item("item_aghanims_shard");
    s.hero(oracle)
        .cast_on(AbilityId::RAIN_OF_DESTINY, east(ARENA_WEST, 200))
        .until_effect(axe, EffectId::ORACLE_RAIN_OF_DESTINY);
    assert!(
        s.view_of(oracle)
            .ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::RAIN_OF_DESTINY)
    );
}

/// H2-204: Oracle `The Lovers` (innate) amplifies ONLY outgoing heals, NOT incoming heals from allies
/// or passive HP regen (live Dota 7.42a confirmed: from_ally=100, self=140, to_ally=140).
#[test]
fn oracle_the_lovers_amplifies_only_outgoing_healing() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::RuneSet;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    use bota_testkit::secs;

    // Find a deterministic seed where Scepter Oracle draws Diviner's Deck card "The Lovers".
    let (mut s, [oracle, sven, _axe]) = (1u64..=80)
        .find_map(|seed| {
            let (mut cand, seats) = TestServer::arena([
                Seat::rad(HeroId::ORACLE).level(10).scepter().pools(40, 100),
                Seat::rad(HeroId::SVEN)
                    .east(150)
                    .level(10)
                    .item("item_mekansm"),
                Seat::dire(HeroId::AXE).east(360),
            ])
            .preset(RulePreset::SoloMid)
            .seed(seed)
            .master_key([seed as u8; 32])
            .rule(|r| r.runes = RuneSet::NONE)
            .immortal_heroes(true)
            .build();
            cand.advance(secs(0.1));
            cand.view(seats[0])
                .has_effect(EffectId::ORACLE_DECK_THE_LOVERS)
                .then_some((cand, seats))
        })
        .expect("found seed where Scepter Oracle draws Diviner's Deck 'The Lovers'");

    let healed = s
        .measure(oracle, |s| {
            s.hero(sven).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(oracle)
        .by(item("item_mekansm"))
        .total();
    // If The Lovers wrongly amplified incoming heals by +40%, Mekansm would heal 350.
    // item_mekansm heal_amount 250.
    assert_eq!(
        healed, 250,
        "Oracle The Lovers wrongly amplified incoming ally Mekansm heal (H2-204)"
    );
}
