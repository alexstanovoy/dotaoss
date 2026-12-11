//! Oracle (`npc_dota_hero_oracle`) black-box causal E2E tests.

use bota_core::{POWER_ROTATION, rules};
use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, ObjectiveKind, ObjectiveSet,
    RuneKind, StatusFlags, UnitKind,
};
use bota_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, assert_duration_approx, item,
};

use crate::{arena, draft_arena, fx, passive_arena, pt};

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

fn oracle_with_card(want: Ef) -> (TestServer, SeatHandle, SeatHandle, SeatHandle) {
    for seed in 1u64..=128 {
        let (mut s, [oracle, ally, foe]) = TestServer::arena([
            Seat::rad(HeroId::ORACLE).level(12).scepter(),
            Seat::rad(HeroId::SVEN).east(200),
            Seat::dire(HeroId::PUDGE).east(1500),
        ])
        .seed(seed)
        .build();
        s.wait_until(1.s(), "Diviner's Deck draws card", |s| {
            current_deck_card(s, oracle).is_some()
        });
        if current_deck_card(&s, oracle) == Some(want) {
            return (s, oracle, ally, foe);
        }
    }
    panic!("failed to find deterministic seed drawing {want:?}");
}

fn mek_heal(s: &mut TestServer, caster: SeatHandle, target: SeatHandle) -> i32 {
    s.measure(caster, |s| {
        s.hero(caster).use_item("item_mekansm").until_cast();
    })
    .heals()
    .on(target)
    .by(item("item_mekansm"))
    .total()
}

#[test]
fn oracle_l1_stats_and_prognosticate_innate() {
    let (mut s, [oracle, _]) = TestServer::arena_duel(HeroId::ORACLE, HeroId::PUDGE);
    s.wait_effect(oracle, Ef::ORACLE_PROGNOSTICATE);
    let st = s.view(oracle);
    assert_eq!(
        (
            st.move_speed,
            st.attack_range,
            st.attributes.strength.to_int(),
            st.attributes.agility.to_int(),
            st.attributes.intelligence.to_int(),
        ),
        (fx(295), fx(625), 20, 15, 26)
    );
}

#[test]
fn fortunes_end_channels_roots_dispels_enemy_buffs_and_allied_debuffs() {
    let (mut s, [oracle, foe]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(10)
            .learn(Ab::FORTUNES_END, 4),
        Seat::dire(HeroId::NIGHT_STALKER)
            .east(400)
            .level(10)
            .learn(Ab::VOID, 4)
            .item(ItemId::PHASE_BOOTS)
            .no_auto_attack(),
    ]);
    s.hero(foe).use_item(ItemId::PHASE_BOOTS).until_cast();
    s.hero(foe).cast_on(Ab::VOID, oracle).until_cast();
    s.wait_status_end(oracle, StatusFlags::STUNNED);
    s.expect_status(foe, StatusFlags::PHASED);
    s.expect_effect(oracle, Ef::NIGHT_STALKER_VOID);

    let hp_before = s.view(foe).hp;
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, foe)
        .until_effect(foe, Ef::ORACLE_FORTUNES_END);
    assert!(s.view(foe).hp < hp_before);
    s.expect_status(foe, StatusFlags::ROOTED);
    s.expect_no_status(foe, StatusFlags::PHASED);

    // Self-cast: Basic Dispels allied debuff without damaging ally.
    s.hero(oracle).refresh();
    s.hero(foe).refresh().cast_on(Ab::VOID, oracle).until_cast();
    s.wait_status_end(oracle, StatusFlags::STUNNED);
    let self_hp = s.view(oracle).hp;
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, oracle)
        .until_cast();
    s.wait_effect_end(oracle, Ef::NIGHT_STALKER_VOID);
    assert!(s.view(oracle).hp >= self_hp);
}

#[test]
fn fortunes_end_linkens_and_l25r_constant_purge() {
    let (mut s, [oracle, foe]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(25)
            .learn(Ab::FORTUNES_END, 4)
            .talent("special_bonus_unique_oracle_7"),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .items([ItemId::LINKENS_SPHERE, ItemId::PHASE_BOOTS])
            .no_auto_attack(),
    ]);
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.wait_until(4.5.s(), "Linken's spends spell block", |s| {
        !s.view(foe).item_ready(ItemId::LINKENS_SPHERE)
    });
    s.expect_no_effect(foe, Ef::ORACLE_FORTUNES_END);

    s.hero(oracle)
        .refresh_hero(true, true)
        .cast_on(Ab::FORTUNES_END, foe)
        .until_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.hero(foe).use_item(ItemId::PHASE_BOOTS).until_cast();
    s.wait_status_end(foe, StatusFlags::PHASED);
}

#[test]
fn fates_edict_disarms_enemy_and_grants_100_mr_to_ally() {
    let (mut s, [oracle, ally, foe]) = arena([
        Seat::rad(HeroId::ORACLE).level(7).learn(Ab::FATES_EDICT, 4),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::PUDGE).east(400),
    ]);
    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    s.expect_effect(foe, Ef::ORACLE_FATES_EDICT);
    s.expect_status(foe, StatusFlags::DISARMED);
    assert_eq!(s.view(foe).magic_resist_bp(), rules::NOMINAL_BP);

    s.hero(oracle)
        .refresh()
        .cast_on(Ab::FATES_EDICT, ally)
        .until_cast();
    s.expect_effect(ally, Ef::ORACLE_FATES_EDICT_RESISTANCE);
    s.expect_status(ally, StatusFlags::DISARMED);
    assert_eq!(s.view(ally).magic_resist_bp(), rules::NOMINAL_BP);
}

#[test]
fn purifying_flames_non_lethal_on_ally_heals_and_l15l_enemy_amp() {
    let (mut s, [oracle, ally, foe]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(15)
            .learn(Ab::PURIFYING_FLAMES, 4),
        Seat::rad(HeroId::SVEN).east(200).pools(10, 100),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .no_auto_attack(),
    ]);
    let low_hp = s.view(ally).hp;
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    assert!(s.is_alive(ally) && s.view(ally).hp >= 1);
    s.expect_effect(ally, Ef::ORACLE_PURIFYING_FLAMES);
    s.wait_until(4.s(), "Flames HoT heals ally above start HP", |s| {
        s.view(ally).hp > low_hp
    });

    let cast_dmg = |s: &mut TestServer| {
        s.hero(oracle)
            .refresh()
            .cast_on(Ab::PURIFYING_FLAMES, foe)
            .capture_cast()
            .damaged(foe)
            .by(Ab::PURIFYING_FLAMES)
            .total()
    };
    let dmg_base = cast_dmg(&mut s);
    s.hero(oracle).talent("special_bonus_unique_oracle_8");
    let dmg_talented = cast_dmg(&mut s);
    assert!(dmg_base > 0 && dmg_talented > dmg_base);
}

#[test]
fn rain_of_destiny_shard_heals_allies_damages_enemies_and_shifts_heal_amp() {
    let (mut s, [oracle, foe]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(10)
            .shard()
            .item("item_mekansm")
            .pools(30, 100),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(10)
            .item("item_mekansm")
            .pools(60, 100)
            .no_auto_attack(),
    ]);
    let (oracle_hp0, foe_hp0) = (s.view(oracle).hp, s.view(foe).hp);
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.wait_effect(oracle, Ef::ORACLE_RAIN_OF_DESTINY);
    s.wait_effect(foe, Ef::ORACLE_RAIN_OF_DESTINY);
    s.advance(1.5.s());
    assert!(s.view(oracle).hp > oracle_hp0 && s.view(foe).hp < foe_hp0);

    s.hero(oracle).set_pools(30, 100);
    s.hero(foe).set_pools(30, 100);
    assert!(mek_heal(&mut s, oracle, oracle) > 250 && mek_heal(&mut s, foe, foe) < 250);
}

#[test]
fn diviners_deck_scepter_rotates_tarot_cards_and_card_returns_on_buyback() {
    let (mut s, oracle, _, _) = oracle_with_card(Ef::ORACLE_DECK_DEATH);
    let first = Ef::ORACLE_DECK_DEATH;
    let left_start = s.view(oracle).effect_remaining(first).unwrap();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(left_start, 90.s(), 0.ms(), "Diviner's Deck 90s");

    s.hero(oracle).set_gold(10_000).suicide();
    assert!(!s.is_alive(oracle));
    s.advance(1.s());
    s.hero(oracle).buyback();
    s.wait_respawn(oracle);
    s.expect_effect(oracle, first);
    let left_after_bb = s.view(oracle).effect_remaining(first).unwrap();
    assert!(left_after_bb < left_start && left_after_bb > 85.s());

    s.wait_for_effect_end(oracle, first, 95.s());
    assert_ne!(current_deck_card(&s, oracle).expect("rotated"), first);
}

#[test]
fn diviners_deck_the_fool_doubles_bounty_rune_gold() {
    let (mut s, oracle, _, _) = oracle_with_card(Ef::ORACLE_DECK_THE_FOOL);
    // The rune appears at the rune spot nearest the arena; Oracle waits beside it, in sight of it.
    let rune_pos = bota_core::DOTA_RUNE_SPOTS
        .iter()
        .map(|spot| spot.at)
        .min_by_key(|at| at.distance_squared(ARENA_WEST))
        .expect("the Dota map has rune spots");
    s.hero(oracle).at(rune_pos + pt(-80, 0));
    let gold0 = s.player(oracle).gold();
    s.spawn_rune(RuneKind::Bounty, rune_pos);
    let rune = *s
        .view_of(oracle)
        .runes
        .iter()
        .filter(|r| r.kind == RuneKind::Bounty)
        .min_by_key(|r| r.pos.distance_squared(rune_pos))
        .expect("spawned bounty rune");
    s.hero(oracle).at(rune.pos + pt(-40, 0)).take(rune.id);
    s.wait_until(3.s(), "Oracle picks up Bounty Rune", |s| {
        s.view_of(oracle).runes.iter().all(|r| r.id != rune.id)
    });
    assert!(s.player(oracle).gold() - gold0 >= rune.gold.unwrap_or(40) * 2 - 2);
}

#[test]
fn diviners_deck_the_world_grants_extra_int_magic_resist() {
    let (s_base, [o_base, _]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(12)
            .item("item_mystic_staff"),
        Seat::dire(HeroId::PUDGE).east(1500),
    ]);
    let (mut s_world, o_world, _, _) = oracle_with_card(Ef::ORACLE_DECK_THE_WORLD);
    s_world.hero(o_world).item("item_mystic_staff");
    assert!(s_world.view(o_world).magic_resist_bp() > s_base.view(o_base).magic_resist_bp());
}

#[test]
fn diviners_deck_the_lovers_amplifies_outgoing_ally_heal() {
    let (mut s, oracle, ally, _) = oracle_with_card(Ef::ORACLE_DECK_THE_LOVERS);
    s.hero(oracle).item("item_mekansm");
    s.hero(ally).set_pools(20, 100);
    assert!(mek_heal(&mut s, oracle, ally) >= 345);
}

#[test]
fn false_promise_strong_dispels_delays_damage_doubles_heals_and_kills_when_net_lethal() {
    let (mut s, [oracle, ally, foe]) = passive_arena([
        Seat::rad(HeroId::ORACLE)
            .level(18)
            .learn(Ab::FALSE_PROMISE, 1)
            .talent("special_bonus_unique_oracle_9"),
        Seat::rad(HeroId::SVEN).east(880).item("item_mekansm"),
        Seat::dire(HeroId::PUDGE).east(400),
    ]);

    // Cast range: 800 at L1 -> 900 at L3.
    s.hero(oracle).root_self(5.s());
    let _ = s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally);
    s.advance(500.ms());
    s.expect_no_effect(ally, Ef::ORACLE_FALSE_PROMISE);
    s.hero(oracle)
        .stop()
        .learn(Ab::FALSE_PROMISE, 2)
        .cast_on(Ab::FALSE_PROMISE, ally)
        .until_cast();
    s.expect_effect(ally, Ef::ORACLE_FALSE_PROMISE);
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, 12.s());
    s.hero(ally).at(arena_east(200));
    s.hero(oracle).refresh();

    // Strong Dispel removes stun; L10L grants +8 armor; delayed damage + 2x heal saves ally.
    s.hero(foe).stun(ally, 4.s());
    let armor0 = s.view(ally).armor;
    s.hero(ally).set_pools(45, 100);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.expect_effect(ally, Ef::ORACLE_FALSE_PROMISE);
    s.expect_no_status(ally, StatusFlags::STUNNED);
    assert!(s.view(ally).armor >= armor0 + fx(8));

    let hp_frozen = s.view(ally).hp;
    s.hero(foe).damage_on(ally, 450, DamageKind::Pure);
    assert!(s.is_alive(ally) && s.view(ally).hp == hp_frozen);
    s.hero(ally).use_item("item_mekansm").until_cast();
    assert_eq!(s.view(ally).hp, hp_frozen);
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, 12.s());
    assert!(s.is_alive(ally) && s.view(ally).hp > hp_frozen);

    // Lethal net damage with no heal kills on expiry.
    s.hero(oracle).refresh();
    s.hero(ally).set_pools(30, 100);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(foe)
        .damage_on(ally, 800, DamageKind::Pure)
        .damage_on(ally, 800, DamageKind::Pure);
    assert!(s.is_alive(ally));
    s.wait_for_death(ally, 12.s());
}

#[test]
fn false_promise_shallow_grave_saves_at_one_hp() {
    let (mut s, [oracle, ally, dazzle, foe]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(8)
            .learn(Ab::FALSE_PROMISE, 1),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::rad(HeroId::DAZZLE)
            .east(300)
            .level(7)
            .learn(Ab::SHALLOW_GRAVE, 4),
        Seat::dire(HeroId::PUDGE).east(1500),
    ]);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(foe)
        .damage_on(ally, 800, DamageKind::Pure)
        .damage_on(ally, 800, DamageKind::Pure);
    s.advance(6.s());
    s.hero(dazzle).cast_on(Ab::SHALLOW_GRAVE, ally).until_cast();
    s.wait_effect_end(ally, Ef::ORACLE_FALSE_PROMISE);
    assert!(s.is_alive(ally) && s.view(ally).hp == 1);
}

#[test]
fn false_promise_manta_banish_delays_lethal_settlement() {
    let (mut s, [oracle, ally, foe]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(8)
            .learn(Ab::FALSE_PROMISE, 1),
        Seat::rad(HeroId::SVEN).east(200).item(ItemId::MANTA),
        Seat::dire(HeroId::PUDGE).east(1500),
    ]);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(foe)
        .damage_on(ally, 800, DamageKind::Pure)
        .damage_on(ally, 800, DamageKind::Pure);
    s.wait_until(8.s(), "False Promise nearly expired", |s| {
        s.view(ally)
            .effect_remaining(Ef::ORACLE_FALSE_PROMISE)
            .is_some_and(|d| d <= 70.ms())
    });
    s.hero(ally).use_item(ItemId::MANTA).until_cast();
    s.wait_effect_end(ally, Ef::ORACLE_FALSE_PROMISE);
    s.wait_death(ally);
}

#[test]
fn false_promise_delayed_allied_purifying_flames_non_lethal() {
    let (mut s, [oracle, ally, foe]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(12)
            .skills(&[(Ab::PURIFYING_FLAMES, 4), (Ab::FALSE_PROMISE, 2)]),
        Seat::rad(HeroId::SVEN).east(200).pools(10, 100),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item("item_nullifier")
            .no_auto_attack(),
    ]);
    let hp_low = s.view(ally).hp;
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.hero(foe).use_item_on("item_nullifier", ally).until_hit();
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, 12.s());
    assert!(s.is_alive(ally) && s.view(ally).hp < hp_low);
}

#[test]
fn false_promise_ice_blast_blocks_banked_healing() {
    let (mut s, [oracle, aa]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(8)
            .learn(Ab::FALSE_PROMISE, 1)
            .item("item_mekansm")
            .pools(40, 100),
        Seat::dire(HeroId::ANCIENT_APPARITION)
            .east(400)
            .level(6)
            .learn(Ab::ICE_BLAST, 1)
            .no_auto_attack(),
    ]);
    let hp_before = s.view(oracle).hp;
    s.hero(oracle)
        .cast_on(Ab::FALSE_PROMISE, oracle)
        .until_cast();
    s.hero(oracle).use_item("item_mekansm").until_cast();
    s.advance(4.5.s());
    s.hero(aa).cast_on(Ab::ICE_BLAST, ARENA_WEST).until_cast();
    s.advance(150.ms());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.wait_effect(oracle, Ef::ICE_BLAST);
    s.wait_effect_end(oracle, Ef::ORACLE_FALSE_PROMISE);
    assert!(s.view(oracle).hp <= hp_before);
}

#[test]
fn reapers_scythe_during_borrowed_time_banks_promise_healing_and_keeps_aeon_ready() {
    let (mut s, [oracle, abaddon, necro]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(8)
            .learn(Ab::FALSE_PROMISE, 1),
        Seat::rad(HeroId::ABADDON)
            .east(200)
            .level(18)
            .learn(Ab::BORROWED_TIME, 3)
            .item(ItemId::AEON_DISK)
            .pools(25, 100),
        Seat::dire(HeroId::NECROPHOS)
            .east(400)
            .level(6)
            .learn(Ab::REAPERS_SCYTHE, 1)
            .no_auto_attack(),
    ]);
    s.hero(oracle)
        .cast_on(Ab::FALSE_PROMISE, abaddon)
        .until_cast();
    let hp_frozen = s.view(abaddon).hp;
    s.hero(abaddon).cast(Ab::BORROWED_TIME).until_cast();
    s.hero(necro)
        .cast_on(Ab::REAPERS_SCYTHE, abaddon)
        .until_cast();
    s.advance(2.5.s());
    assert!(s.view(abaddon).item_ready(ItemId::AEON_DISK) && s.view(abaddon).hp == hp_frozen);
    s.wait_effect_end(abaddon, Ef::ORACLE_FALSE_PROMISE);
    assert!(s.is_alive(abaddon) && s.view(abaddon).hp > hp_frozen + 100);
}

#[test]
fn fortunes_end_dispels_cyclone_in_aoe_and_rejects_direct_target() {
    let (mut s, [oracle, foe]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(10)
            .learn(Ab::FORTUNES_END, 4),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .item(ItemId::CYCLONE)
            .no_auto_attack(),
    ]);
    s.hero(foe).use_item_on(ItemId::CYCLONE, foe).until_cast();
    s.expect_status(foe, StatusFlags::INVULNERABLE);
    s.hero(oracle)
        .try_cast_on(Ab::FORTUNES_END, foe)
        .expect_any_rejected();

    let hp_before = s.view(foe).hp;
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, oracle)
        .until_cast();
    s.advance(250.ms());
    s.hero(oracle).stop();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.expect_no_status(foe, StatusFlags::INVULNERABLE);
    assert!(s.view(foe).hp < hp_before);
}

#[test]
fn fortunes_end_lotus_reflect_spends_casters_linkens() {
    let (mut s, [oracle, foe]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(10)
            .learn(Ab::FORTUNES_END, 4)
            .items([ItemId::LINKENS_SPHERE, ItemId::LOTUS_ORB]),
        Seat::dire(HeroId::PUDGE).east(150).item(ItemId::LOTUS_ORB),
    ]);
    s.hero(oracle)
        .use_item_on(ItemId::LOTUS_ORB, oracle)
        .until_cast();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_hit();
    s.wait_until(2.s(), "reflected Fortune's End pops Linken's", |s| {
        !s.view(oracle).item_ready(ItemId::LINKENS_SPHERE)
    });
    s.expect_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.expect_no_effect(oracle, Ef::ORACLE_FORTUNES_END);
}

#[test]
fn oracle_reset_hero_clears_rain_promise_and_deck() {
    let (mut s, [oracle, _]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(12)
            .learn(Ab::FALSE_PROMISE, 2)
            .shard()
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(400),
    ]);
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.hero(oracle)
        .cast_on(Ab::FALSE_PROMISE, oracle)
        .until_cast();
    s.expect_effect(oracle, Ef::ORACLE_FALSE_PROMISE);
    s.hero(oracle).reset_hero();
    s.expect_no_effect(oracle, Ef::ORACLE_FALSE_PROMISE);
    s.expect_no_effect(oracle, Ef::ORACLE_RAIN_OF_DESTINY);
    assert!(current_deck_card(&s, oracle).is_none());
}

#[test]
fn oracle_ability_draft_fates_edict_learns_and_casts() {
    let (mut s, [hero, foe]) = draft_arena(
        [
            (
                [Ab::RAZE_NEAR, Ab::FATES_EDICT, Ab::PURIFYING_FLAMES],
                Ab::FALSE_PROMISE,
            ),
            (
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ],
        [
            Seat::rad(HeroId::SVEN).east(0).level(10),
            Seat::dire(HeroId::LION).east(400),
        ],
    );
    s.hero(hero)
        .learn_ability_order(Ab::FATES_EDICT)
        .cast_on(Ab::FATES_EDICT, foe)
        .until_cast();
    s.expect_effect(foe, Ef::ORACLE_FATES_EDICT);
}

#[test]
fn prognosticate_matches_spawned_power_runes_and_reveals_roshan_timer_to_team() {
    let (mut s, [oracle, foe]) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .rule(|r| r.objectives = ObjectiveSet::NONE.with(ObjectiveKind::Roshan))
        .seats([
            Seat::rad(HeroId::ORACLE).at(ARENA_WEST),
            Seat::dire(HeroId::PUDGE).east(1500),
        ])
        .build();

    for minute in [6u32, 8, 10] {
        s.set_game_time(minute * 60 - 2);
        let predicted = s.view_of(oracle).predicted_power_rune;
        assert!(predicted.is_some());
        assert_eq!(s.view_of(foe).predicted_power_rune, None);
        assert_eq!(s.full_view().predicted_power_rune, predicted);

        s.wait_for_game_clock((minute * 60) as i32, 4.s());
        s.wait_until(1.s(), "power rune spawned", |s| {
            s.full_view()
                .runes
                .iter()
                .any(|r| POWER_ROTATION.has(r.kind))
        });
        let spawned = s
            .full_view()
            .runes
            .iter()
            .find(|r| POWER_ROTATION.has(r.kind))
            .map(|r| r.pos);
        assert_eq!(predicted, spawned, "min {minute}");
    }

    let roshan_pos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .unwrap()
        .pos;
    s.hero(oracle).at(roshan_pos + pt(-150, 0));
    let roshan = s.require_unit(oracle, |u| u.kind == UnitKind::Roshan);
    s.hero(oracle).destroy(roshan);
    s.wait_until(1.s(), "Roshan respawn predicted", |s| {
        s.view_of(oracle).lairs[0].predicted_respawn_at.is_some()
    });
    let rad_pred = s.view_of(oracle).lairs[0].predicted_respawn_at;
    assert_eq!(s.view_of(foe).lairs[0].predicted_respawn_at, None);
    assert_eq!(s.full_view().lairs[0].predicted_respawn_at, rad_pred);
}

#[test]
fn oracle_fortunes_end_rejects_direct_targeting_of_invulnerable_unit() {
    let (mut s, [oracle, sven]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(6)
            .learn(Ab::FORTUNES_END, 4)
            .item(ItemId::CYCLONE),
        Seat::dire(HeroId::SVEN),
    ]);
    s.hero(oracle)
        .use_item_on(ItemId::CYCLONE, sven)
        .until_cast();
    s.wait_status(sven, StatusFlags::INVULNERABLE);
    s.hero(oracle)
        .try_cast_on(Ab::FORTUNES_END, sven)
        .expect_any_rejected();
}

#[test]
fn oracle_false_promise_settles_damage_after_astral_imprisonment_ends() {
    let (mut s, [oracle, od]) = arena([
        Seat::rad(HeroId::ORACLE)
            .level(13)
            .max_abilities()
            .refresh(),
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .east(170)
            .level(13)
            .max_abilities()
            .refresh(),
    ]);
    s.hero(oracle)
        .cast_on(Ab::FALSE_PROMISE, od)
        .until_effect(od, Ef::ORACLE_FALSE_PROMISE);
    let hp = s.view(od).hp;
    s.hero(od).damage(300, DamageKind::Pure);
    assert_eq!(s.view(od).hp, hp);
    let left = s
        .view(od)
        .effect_remaining(Ef::ORACLE_FALSE_PROMISE)
        .unwrap();
    s.advance(left.saturating_sub(0.9.s()));
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, od)
        .until_effect(od, Ef::ASTRAL_IMPRISONMENT_PRISON);
    s.wait_effect_end(od, Ef::ORACLE_FALSE_PROMISE);
    assert_eq!(s.view(od).hp, hp);
    s.wait_effect_end(od, Ef::ASTRAL_IMPRISONMENT_PRISON);
    s.wait_until(1.s(), "delayed damage settles after Astral", |s| {
        s.view(od).hp <= hp - 100
    });
}

#[test]
fn oracle_rain_of_destiny_published_in_world_view_zones() {
    let (mut s, [oracle, axe]) = arena([
        Seat::rad(HeroId::ORACLE).shard(),
        Seat::dire(HeroId::AXE).east(200),
    ]);
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, arena_east(200))
        .until_effect(axe, Ef::ORACLE_RAIN_OF_DESTINY);
    assert!(s.ground_zone_count(oracle, Ab::RAIN_OF_DESTINY) > 0);
}

/// H2-204: Oracle `The Lovers` amplifies ONLY outgoing heals, NOT incoming heals from allies.
#[test]
fn oracle_the_lovers_amplifies_only_outgoing_healing() {
    let (mut s, oracle, sven, _) = oracle_with_card(Ef::ORACLE_DECK_THE_LOVERS);
    s.hero(oracle).set_pools(40, 100);
    s.hero(sven).item("item_mekansm");
    assert_eq!(mek_heal(&mut s, sven, oracle), 250);
}
