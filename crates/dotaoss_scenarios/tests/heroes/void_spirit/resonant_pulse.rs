//! Void Spirit Resonant Pulse (E) ranks, L10L/L15R, physical-attack-only barrier vs
//! physical spells, Basic dispel, Scepter charges/silence/backpack/death, and BKB scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};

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
    s.observe(bkb_foe).has_effect(Ef::SILENCED).assert_false();
}

#[test]
fn resonant_pulse_ring_follows_void_spirit_after_blink() {
    // Live Dota 7029: Resonant Pulse's expanding ring stays centered on Void Spirit as he moves;
    // casting Resonant Pulse at ARENA_WEST and immediately Blinking 700u east moves the ring with
    // him so it hits far_foe standing at east(950) (250u from landing, 950u > 500u from cast spot).
    let (mut s, [vs, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(18)
            .learn(Ab::RESONANT_PULSE, 4)
            .item(ItemId::BLINK_DAGGER)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(950)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Wait past live Dota's initial 3.0s game-time Blink floor.
    s.advance(3.5.s());
    let m = s.checkpoint();
    s.hero(vs).cast(Ab::RESONANT_PULSE).until_cast();
    s.hero(vs)
        .use_item_on(ItemId::BLINK_DAGGER, dotaoss_testkit::arena_east(700))
        .until_cast();
    s.advance(600.ms());
    // Control: near_foe (120u from cast spot) is hit before Blink (or inside ring).
    s.observe_damage_since(m, near_foe)
        .by_ability(Ab::RESONANT_PULSE)
        .assert_in(Interval::data(
            "Control: near_foe hit by Resonant Pulse (~153)",
            146..=160,
        ));
    // Live Dota 7029: expanding pulse follows Void Spirit to east(700) and hits far_foe at east(950)!
    s.observe_damage_since(m, far_foe)
        .by_ability(Ab::RESONANT_PULSE)
        .assert_in(Interval::data(
            "Resonant Pulse follows Void Spirit to hit far_foe (~153)",
            146..=160,
        ));
}

#[test]
fn resonant_pulse_recast_adds_to_existing_barrier_instead_of_resetting() {
    // Live Dota 7029: casting a 2nd Scepter Resonant Pulse hitting 0 heroes adds its base barrier
    // (+100 at R4) onto the remaining barrier from the 1st cast (hitting 2 heroes: 100 + 2*110 = 320,
    // total 420), rather than wiping the 320 barrier down to 100.
    let (mut s, [vs, foe1, _foe2]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(15)
            .learn(Ab::RESONANT_PULSE, 4)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .items([ItemId::HEART, dotaoss_testkit::item("item_rapier")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .offset(150, 120)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1st cast hits both Lion and Lina -> 100 + 2*110 = 320 physical attack barrier.
    s.hero(vs).cast(Ab::RESONANT_PULSE).until_cast();
    s.advance(600.ms());
    s.observe(vs)
        .has_effect(Ef::RESONANT_PULSE_BARRIER)
        .assert_true();

    // Move away east (> 500u from both enemies on clear arena ground) and cast 2nd Scepter charge
    // hitting 0 heroes: live keeps 320 + 100 = 420 barrier (absorbs one ~255 post-armor Rapier
    // attack with 0 HP lost); resetting to 100 barrier loses ~50..155 HP!
    s.hero(vs).at(dotaoss_testkit::arena_east(800)).hold();
    s.advance(100.ms());
    s.hero(vs).cast(Ab::RESONANT_PULSE).until_cast();
    s.advance(300.ms());
    s.hero(foe1).at(dotaoss_testkit::arena_east(650)).hold();
    s.advance(100.ms());
    let hp0 = s.observe(vs).hp;
    s.hero(foe1).attack(vs);
    s.advance(800.ms());
    s.hero(foe1).hold();
    s.advance(100.ms());
    // Control: barrier was active; with >= 320 stacked barrier, one ~255 post-armor attack loses 0 HP!
    (hp0 - s.observe(vs).hp).assert_in(Interval::data(
        "Stacked Resonant Pulse barrier (420) fully absorbs 1 Rapier attack (~255 post-armor -> 0 HP lost)",
        -15..=0,
    ));
}

/// Two seats, and the Spirit Bear of an enemy Lone Druid put where the test wants it.
fn with_spirit_bear(seats: [Seat; 2], bear_at: i32) -> (TestServer, [SeatHandle; 3], UnitHandle) {
    let [first, second] = seats;
    let druid = Seat::dire(HeroId::LONE_DRUID)
        .level(7)
        .offset(900, 900)
        .passive();
    let (mut s, seats) = TestServer::arena([first, second, druid]).build();
    s.hero(seats[2]).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(seats[2], Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(bear_at)).hold();
    (s, seats, bear)
}

#[test]
#[ignore = "pv3 RED: Resonant Pulse gains no barrier from a Spirit Bear"]
fn resonant_pulse_barrier_grows_from_a_spirit_bear() {
    let (mut s, [void, _, _], bear) = with_spirit_bear(
        [
            Seat::rad(HeroId::VOID_SPIRIT)
                .level(20)
                .learn(Ab::RESONANT_PULSE, 4)
                .passive(),
            Seat::dire(HeroId::AXE).offset(-900, 900).passive(),
        ],
        300,
    );
    let mark = s.checkpoint();
    s.hero(void).cast(Ab::RESONANT_PULSE).until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(mark, bear)
        .by_ability(Ab::RESONANT_PULSE)
        .assert_gt(0);
    // 100 of its own and 110 for the bear.
    assert_eq!(s.view(void).barriers[0].remaining, 210);
}
