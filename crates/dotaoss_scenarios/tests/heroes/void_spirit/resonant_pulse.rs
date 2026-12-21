//! Void Spirit Resonant Pulse (E) ranks, L10L/L15R, physical-attack-only barrier vs
//! physical spells, Basic dispel, Scepter charges/silence/backpack/death, and BKB scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

#[test]
fn void_spirit_resonant_pulse_barrier_vs_attack_and_spell_dispel_l10l_scepter_backpack_and_death() {
    // Build 7029 Resonant Pulse:
    //   damage = 60 / 110 / 160 / 210 (+40 L10L -> 250) Magical, CD = 18s, radius = 500, speed = 1200.
    //   Physical attack barrier: absorbs physical attacks (0 HP lost), lets physical spells (Shadow Wave)
    //   straight through (> 0 HP lost), Basic dispellable!
    //   Scepter: 2 charges, 1.75s Silence (Basic dispellable); backpacking Scepter or dying mid-pulse
    //   cancels silence / stops wave before reaching 460u target!
    let (mut s, [vs, dazzle, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(15)
            .learn(Ab::RESONANT_PULSE, 4)
            .talent(TalentSlot::of::<0>()) // L10L +40 dmg -> 250 (~182 vs L1 Lion)
            .talent(TalentSlot::of::<3>()) // L15R +20% barrier
            .item("item_ultimate_scepter")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::DAZZLE)
            .east(150)
            .level(8)
            .learn(Ab::SHADOW_WAVE, 4)
            .items(["item_dagon_5", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(460)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Cast Scepter Resonant Pulse: deals ~182 dmg to far_foe (250 * 0.728), applies 1.75s Silence
    //    (Basic dispellable), and grants PhysicalAttack barrier to Void Spirit!
    let m1 = s.checkpoint();
    s.hero(vs).cast(Ab::RESONANT_PULSE).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m1, far_foe)
        .by_ability(Ab::RESONANT_PULSE)
        .assert_in(Interval::data(
            "R4 + L10L Resonant Pulse 250 Magical (~182)",
            176..=188,
        ));
    s.observe(far_foe).silenced.assert_true();
    s.hero(far_foe).dispel(false, false);
    s.hero(dazzle).dispel(false, false);
    s.observe(far_foe).silenced.assert_false();
    s.observe(vs)
        .has_effect(Ef::RESONANT_PULSE_BARRIER)
        .assert_true();

    // 2. Physical attack is soaked by Resonant Pulse barrier (0 HP lost; do NOT use `.until_hit_on()`
    //    because fully absorbed attacks emit no `entity_hurt` on live Dota!), whereas Dazzle
    //    Shadow Wave (Physical spell) bypasses the attack barrier (> 0 HP lost)!
    let hp_pre_atk = s.observe(vs).hp;
    s.hero(dazzle).attack(vs);
    s.advance(1.2.s());
    s.hero(dazzle).stop();
    (hp_pre_atk - s.observe(vs).hp).assert_in(Interval::data(
        "Resonant Pulse barrier absorbs Dazzle physical attack (no HP drop)",
        -10..=0,
    ));
    let hp_pre_wave = s.observe(vs).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(200.ms());
    (hp_pre_wave - s.observe(vs).hp).assert_in(Interval::data(
        "Shadow Wave Physical spell bypasses Resonant Pulse attack barrier",
        50..=160,
    ));

    // Basic dispel removes Void Spirit's Resonant Pulse barrier immediately.
    s.hero(vs).dispel(false, true);
    s.observe(vs)
        .has_effect(Ef::RESONANT_PULSE_BARRIER)
        .assert_false();

    // 3. Backpacking Scepter immediately after cast (2nd Scepter charge!) cancels Silence on far_foe (460u),
    //    while Magical pulse damage still hits (~182)!
    s.hero(dazzle).dispel(false, false);
    let m_bp = s.checkpoint();
    s.hero(vs).cast(Ab::RESONANT_PULSE).until_cast();
    s.hero(vs).backpack("item_ultimate_scepter", 0);
    s.advance(600.ms());
    s.observe_damage_since(m_bp, far_foe)
        .by_ability(Ab::RESONANT_PULSE)
        .assert_in(Interval::data(
            "Backpacked-Scepter pulse still deals Magical dmg (~182)",
            176..=188,
        ));
    s.observe(far_foe).silenced.assert_false();

    // 4. Killing Void Spirit immediately after casting Resonant Pulse stops the wave before 460u (0 dmg)!
    s.hero(vs).refresh_hero(true, true);
    let m_dead = s.checkpoint();
    s.hero(vs).cast(Ab::RESONANT_PULSE).until_cast();
    s.hero(vs).set_vitals(Some(10), None);
    s.hero(dazzle).use_item_on("item_dagon_5", vs).until_cast();
    s.advance(600.ms());
    s.observe(vs).alive.assert_false();
    s.observe_damage_since(m_dead, far_foe)
        .by_ability(Ab::RESONANT_PULSE)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Scepter Resonant Pulse wrongly applies dormant silence modifier through BKB (live Dota 7029 skips it)"]
fn void_spirit_resonant_pulse_scepter_vs_bkb_reduced_magic_and_no_silence() {
    // Live Dota 7029: Scepter Resonant Pulse hitting a BKB'd enemy deals reduced Magical damage
    // (~62 = 210 * 0.728 * 0.4), does NOT silence, and does NOT apply dormant silence modifier!
    let (mut s, [vs, bkb_foe, plain_foe]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(15)
            .learn(Ab::RESONANT_PULSE, 4)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(0, 200)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(vs).cast(Ab::RESONANT_PULSE).until_cast();
    s.advance(500.ms());
    // Positive controls: plain_foe silenced & took ~153; bkb_foe took ~62 reduced Magic & not silenced!
    s.observe(plain_foe).silenced.assert_true();
    s.observe_damage_since(m, plain_foe)
        .by_ability(Ab::RESONANT_PULSE)
        .assert_in(Interval::data(
            "R4 Resonant Pulse vs plain L1 Lion (~153)",
            148..=158,
        ));
    s.observe(bkb_foe).silenced.assert_false();
    s.observe_damage_since(m, bkb_foe)
        .by_ability(Ab::RESONANT_PULSE)
        .assert_in(Interval::data(
            "R4 Resonant Pulse reduced Magic through BKB (~62)",
            55..=70,
        ));
    s.observe(bkb_foe)
        .has_effect(Ef::RESONANT_PULSE_SILENCE)
        .assert_false();
}
