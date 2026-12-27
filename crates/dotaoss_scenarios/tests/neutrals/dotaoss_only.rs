//! Neutral creep client-view (`effect_stat`, `dota_key`, told reach) and gameplay parity
//! tests against Dota 7.42a (`build 7029`).

use dotaoss_core::{Laying, NeutralAbility, NeutralKind, ability_def, effect_def, effect_stat};
use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::effect;

#[test]
#[ignore = "pv3 RED: Odobenus Frostmage carries a nonexistent ability key in dotaoss (live Dota 7029: warpine_raider_seed_shot; dotaoss: bota_odobenus_snowball_shot)"]
fn odobenus_frostmage_carries_warpine_raider_seed_shot() {
    // Live Dota 7029 (`npc_units.txt` and `GetAbilityByIndex(0)` on `npc_dota_neutral_odobenus_frostmage`):
    // Ability1 is `"warpine_raider_seed_shot"` (`bota_odobenus_snowball_shot` does not exist in 7029).
    let (mut s, [rad, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).east(-300),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    let mage = s.dominate_neutral(rad, NeutralKind::OdobenusFrostmage, ARENA_WEST);
    let keys: Vec<&str> = s
        .unit_view(mage)
        .abilities
        .iter()
        .filter_map(|ab| ability_def(ab.id).map(|def| def.key))
        .collect();
    // Control: the Frostmage carries an active bouncing-shot ability.
    assert!(
        !keys.is_empty(),
        "control: Odobenus Frostmage has abilities: {keys:?}"
    );
    assert!(
        keys.contains(&"warpine_raider_seed_shot"),
        "expected live 7029 key warpine_raider_seed_shot, got {keys:?}"
    );
}

#[test]
fn odobenus_frostmage_seed_shot_damages_debuff_immune_enemy() {
    // Live Dota 7029 (`FM2_BKB_EXACT`): `warpine_raider_seed_shot` CAN be cast on a BKB'd enemy hero
    // (enters 15 s CD, deals reduced magical damage through BKB while BKB blocks the slow).
    // Kept in `dotaoss_only` because VScript export emits dotaoss's nonexistent
    // `bota_odobenus_snowball_shot` key on live 7029.
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).east(-500),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(14)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let mage = s.dominate_neutral(rad, NeutralKind::OdobenusFrostmage, ARENA_WEST);
    s.advance(100.ms());

    // Control: casting on an un-BKB'd Axe deals magical damage.
    let m_ctrl = s.checkpoint();
    s.unit(mage)
        .cast_on(NeutralAbility::SnowballShot.id(), foe)
        .until_cast();
    s.advance(2.0.s());
    assert!(
        s.events_for(rad)
            .since(m_ctrl)
            .damaged(foe)
            .by_ability(NeutralAbility::SnowballShot.id())
            .total()
            > 0,
        "control: Seed Shot damages non-BKB Axe"
    );

    // Subject: casting on a BKB'd Axe still casts and deals reduced magical damage through BKB.
    s.advance(16.s());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.unit(mage)
        .try_cast_on(NeutralAbility::SnowballShot.id(), foe)
        .allow_rejected();
    s.advance(2.0.s());
    let dealt = s
        .events_for(rad)
        .since(m_bkb)
        .damaged(foe)
        .by_ability(NeutralAbility::SnowballShot.id())
        .total();
    assert!(
        dealt > 0,
        "expected Seed Shot to cast and deal reduced magical damage through BKB (live 7029: 40 across 2 hits), got {dealt}"
    );
}

#[test]
#[ignore = "pv3 RED: Wildkin Tornado's modifier_tornado_tempest_debuff has no effect_stat row: \
            live -15% MS and -15 AS, Rust None"]
fn tornado_tempest_debuff_has_a_stat_row_for_its_slow() {
    let laying = Laying::unbonused(0).with_neutral(dotaoss_core::NeutralAbility::Tempest, 1);
    let stat = effect_stat(Ef(53), &laying);
    assert_eq!(
        stat.map(|s| (s.delta.move_speed_bp, s.delta.attack_speed)),
        Some((-1500, -15)),
        "expected modifier_tornado_tempest_debuff stat row (-15% MS, -15 AS)"
    );
}

#[test]
#[ignore = "pv3 RED: Wildkin Tornado Tempest linearly interpolates DPS from 45 to 15 across \
            150..600u instead of flat 15 DPS outside near_radius: 2s damage at 200u/500u live \
            19/19, Rust 64/32"]
fn wildkin_tornado_tempest_deals_flat_far_damage_outside_near_radius() {
    // Live Dota 7029 (2.0s clean Pudge targets at 100/200/300/500u):
    //   100u (<= 150u near_radius): 71 dmg (45 DPS band)
    //   200u, 300u, 500u (> 150u, <= 600u): 19 / 19 / 19 dmg (flat 15 DPS far band, NOT linear).
    let (mut s, [rad, near_foe, mid_foe, far_foe]) = arena_passive([
        Seat::rad(Hero::AXE).east(-500),
        Seat::dire(Hero::PUDGE)
            .east(100)
            .item("item_vitality_booster"),
        Seat::dire(Hero::PUDGE)
            .east(200)
            .item("item_vitality_booster"),
        Seat::dire(Hero::PUDGE)
            .east(500)
            .item("item_vitality_booster"),
    ]);
    let wildkin = s.dominate_neutral(rad, dotaoss_core::NeutralKind::Wildkin, ARENA_WEST);
    s.unit(wildkin)
        .cast_on(dotaoss_core::NeutralAbility::Tornado.id(), ARENA_WEST)
        .until_cast();
    s.advance(0.2.s());

    let log = s.measure(rad, |s| s.advance(2.0.s()));
    let d_near = log.damaged(near_foe).total();
    let d_mid = log.damaged(mid_foe).total();
    let d_far = log.damaged(far_foe).total();

    // Control: inside 150u near_radius deals the 45 DPS band (~65..74 dmg in 2s).
    assert!(
        (60..=76).contains(&d_near),
        "Control near (100u) expected ~66..71 dmg in 2s, got {d_near}"
    );
    // Live Dota 7029: outside 150u (both 200u and 500u) deals flat 15 DPS (~19..24 dmg in 2s),
    // NOT linear interpolation (dotaoss deals ~61 at 200u and ~32 at 500u).
    assert_eq!(
        d_mid, d_far,
        "200u ({d_mid}) and 500u ({d_far}) must take identical flat 15 DPS far damage (live: 19 and 19)"
    );
    assert!(
        (18..=25).contains(&d_mid),
        "200u outside near_radius expected flat 15 DPS (~19..24 in 2s), got {d_mid}"
    );
}

#[test]
#[ignore = "pv3 RED: dominating a spawned Mud Golem Split strips its 60s timed life \
            (modifier_kill): live keeps modifier_kill after Helm of the Dominator, Rust removes it"]
fn mud_golem_split_dominated_keeps_60s_timed_life() {
    // Live Dota 7029: a Mud Golem Split spawned from killing a Mud Golem keeps `modifier_kill`
    // (60s timed life) even after being dominated with Helm of the Dominator.
    let (mut s, [rad, _dire]) = arena_passive([
        Seat::rad(Hero::AXE).item("item_helm_of_the_dominator"),
        Seat::dire(Hero::LION).east(1200),
    ]);
    let big = s.spawn_demo_neutral_at(rad, dotaoss_core::NeutralKind::MudGolem, arena_east(150));
    s.hero(rad)
        .hit(big, 10_000, dotaoss_proto::DamageKind::Pure);
    let shard = s.wait_spawn(rad, "Mud Golem Split", |u| {
        u.neutral_creep == Some(dotaoss_core::NeutralKind::MudGolemSplit.id())
    });
    // Control: freshly spawned shard has timed life (modifier_kill).
    assert!(
        s.unit_view(shard)
            .effects
            .iter()
            .any(|e| e.id == Ef::TIMED_LIFE),
        "fresh Mud Golem Split must wear modifier_kill"
    );
    s.hero(rad)
        .use_item_on("item_helm_of_the_dominator", shard)
        .until_cast();
    s.advance(200.ms());
    // Live Dota 7029 keeps modifier_kill (60s timed life) after domination.
    assert!(
        s.unit_view(shard)
            .effects
            .iter()
            .any(|e| e.id == Ef::TIMED_LIFE),
        "dominated Mud Golem Split must keep modifier_kill (60s timed life)"
    );
}

#[test]
#[ignore = "pv3 RED: Odobenus Blight debuff has no effect_stat row for the armor cut its tooltip prints (stock: -2/-3/-4/-5 armor; dotaoss: None)"]
fn odobenus_blight_effect_has_the_armor_row_its_tooltip_prints() {
    let id = effect("modifier_odobenus_blight_debuff");
    assert!(effect_def(id).is_some_and(|def| def.stat.is_some()));
}

#[test]
#[ignore = "pv3 RED: Water Bubble (Large) told reach leaves out an Aether Lens (live on Doom Devour: 550 -> 750; dotaoss: 550 -> 550)"]
fn water_bubble_large_told_reach_includes_an_aether_lens() {
    let (mut s, [doom, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(10)
            .shard()
            .learn(Ab::DEVOUR, 4),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .with_spectator()
    .build();
    let frog = s.spawn_demo_neutral_at(doom, NeutralKind::AncientFrogMage, arena_east(120));
    let bubble = NeutralAbility::WaterBubbleLarge.id();
    s.hero(doom).cast_on(Ab::DEVOUR, frog).until_cast();
    s.wait_until(1.s(), "Doom acquires Water Bubble (Large)", |s| {
        s.view(doom).try_ability(bubble).is_some()
    });
    assert_eq!(s.view(doom).ability(bubble).range(), Some(550));
    s.hero(doom).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(doom).ability(bubble).range(), Some(750));
}

/// Stock tooltip for `modifier_black_drake_magic_amplification` prints incoming spell damage
/// amplification (`+5/6/7/9%`) from the effect's stat table.
#[test]
#[ignore = "pv3 RED: modifier_black_drake_magic_amplification has no effect_stat row for its tooltip number (stock: +5/6/7/9% spell amp taken; dotaoss: stat is None)"]
fn black_drake_magic_amplification_has_a_stat_row_for_its_tooltip() {
    let told = ["modifier_black_drake_magic_amplification"].map(|key| {
        (
            key,
            effect_def(effect(key)).is_some_and(|def| def.stat.is_some()),
        )
    });
    assert_eq!(told, told.map(|(key, _)| (key, true)));
}
