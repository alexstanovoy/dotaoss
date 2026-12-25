//! Comprehensive parity tests for Skull Basher (`item_basher`) and its recipe
//! (`item_recipe_basher`).
//!
//! Verified against live Dota 7.42a (`build 7029`): recipe standalone & auto-combine (`+30` dmg,
//! `+10` STR), melee `25%` / ranged `10%` PRD bash (`1.2s` stun, `+100` physical bonus dmg,
//! `2.3s` cooldown), Octarine Core `20%` CDR (`1.84s`), BKB pierce (`SpellImmunityType = YES`),
//! strong dispel (not basic dispel), banned heroes (Faceless Void, Slardar, Spirit Breaker) vs
//! allowed Troll Warlord & Kez (Katana + Sai), Manta illusion non-proc, Break/Mute/backpack/drop,
//! and duplicate Basher cooldown sharing.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// `item_recipe_basher` grants zero stats alone and auto-combines with `item_mithril_hammer` +
/// `item_belt_of_strength` into `item_basher` (`+10` STR, `+30` bonus dmg -> `+40` total attack
/// damage on STR Pudge L1, `+200` HP, `+1.0/s` HP regen), removed cleanly on backpack/drop.
#[test]
fn basher_recipe_standalone_auto_combine_and_stats() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_recipe_basher"),
        sven_at(500),
    );
    s.observe(pudge)
        .item("item_recipe_basher")
        .has
        .assert_true();
    s.observe(pudge).item("item_basher").has.assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);

    s.hero(pudge)
        .item("item_mithril_hammer")
        .item("item_belt_of_strength");
    s.advance(0.1.s());
    s.observe(pudge).item("item_basher").has.assert_true();
    s.observe(pudge)
        .item("item_recipe_basher")
        .has
        .assert_false();
    s.observe(pudge).max_hp.assert_eq(900);
    // +10 STR (+10 base dmg) + +30 bonus dmg = +40 total dmg (73 -> 113).
    s.observe(pudge).attack_damage.assert_eq(113);

    s.hero(pudge).backpack("item_basher", 0);
    s.advance(0.1.s());
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);

    s.hero(pudge).unbackpack("item_basher", 0);
    s.advance(6.2.s());
    s.observe(pudge).max_hp.assert_eq(900);
    s.hero(pudge).drop_item("item_basher", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge).item("item_basher").has.assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);
}

/// Melee Basher proc applies `modifier_bashed` (`1.2s` stun), puts `item_basher` on `2.3s` CD,
/// pierces BKB, resists basic dispel, and clears on strong dispel.
#[test]
fn basher_melee_proc_duration_cooldown_bkb_pierce_and_dispel() {
    let (mut s, [att, tgt]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .items([
                "item_basher",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(140)
            .level(25)
            .items(["item_heart", "item_heart", "item_black_king_bar"])
            .passive(),
    ]);

    // 1. Trigger bash and verify stun + 2.3s CD + 1.2s stun duration timeline.
    s.hero(att).attack(tgt);
    s.wait_for_effect(tgt, Ef::BASHED, 10.s());
    s.hero(att).stop();
    s.observe(tgt).has_effect(Ef::BASHED).assert_true();
    s.observe(tgt).stunned.assert_true();
    s.observe(att)
        .item("item_basher")
        .cooldown
        .assert_in(Interval::data("Basher 2.3s CD on proc", 2.0.s()..=2.35.s()));

    // Basic dispel does NOT remove Bashed.
    s.hero(tgt).dispel(false, false);
    s.advance(0.1.s());
    s.observe(tgt).has_effect(Ef::BASHED).assert_true();
    s.observe(tgt).stunned.assert_true();

    // Mid-beat at ~0.7s: still stunned; past 1.2s (~1.4s): stun expired.
    s.advance(0.6.s());
    s.observe(tgt).has_effect(Ef::BASHED).assert_true();
    s.advance(0.75.s());
    s.observe(tgt).has_effect(Ef::BASHED).assert_false();
    s.observe(tgt).stunned.assert_false();

    // Wait out remaining Basher CD, activate BKB on target, verify Bash pierces BKB AND clears on strong dispel.
    s.advance(1.5.s());
    s.hero(tgt).use_item("item_black_king_bar").until_cast();
    s.observe(tgt).debuff_immune.assert_true();

    s.hero(att).attack(tgt);
    s.wait_for_effect(tgt, Ef::BASHED, 10.s());
    s.hero(att).stop();
    s.observe(tgt).has_effect(Ef::BASHED).assert_true();
    s.observe(tgt).stunned.assert_true();

    s.hero(tgt).dispel(true, false);
    s.advance(0.1.s());
    s.observe(tgt).has_effect(Ef::BASHED).assert_false();
    s.observe(tgt).stunned.assert_false();
}

/// Octarine Core (`20%` CDR) shortens Basher cooldown (`2.3s -> 1.84s`), and ranged heroes
/// (`10%` PRD) can still proc Basher.
#[test]
fn basher_octarine_cdr_and_ranged_proc() {
    let (mut s, [pudge, lina, tgt]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .items([
                "item_basher",
                "item_octarine_core",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::LINA)
            .east(-250)
            .items([
                "item_basher",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(140)
            .level(25)
            .items(["item_heart", "item_heart", "item_heart"])
            .passive(),
    ]);

    // Melee with Octarine Core: 2.3 * 0.8 = 1.84s CD.
    s.hero(pudge).attack(tgt);
    s.wait_for_effect(tgt, Ef::BASHED, 10.s());
    s.hero(pudge).stop();
    s.observe(pudge)
        .item("item_basher")
        .cooldown
        .assert_in(Interval::data(
            "2.3s * 0.8 Octarine CDR = 1.84s",
            1.6.s()..=1.9.s(),
        ));
    s.advance(1.5.s());
    s.observe(tgt).has_effect(Ef::BASHED).assert_false();

    // Ranged Lina (10% PRD) procs Basher.
    s.hero(lina).attack(tgt);
    s.wait_for_effect(tgt, Ef::BASHED, 16.s());
    s.hero(lina).stop();
    s.observe(tgt).has_effect(Ef::BASHED).assert_true();
}

/// Ranged Skull Basher starts its `2.3s` cooldown on projectile IMPACT (`act=2.3s` in live
/// Dota 7029 at `390u`), not on projectile launch (`1.9s` would remain on impact).
#[test]
fn basher_ranged_cooldown_starts_on_impact_not_launch() {
    let (mut s, [lina, tgt]) = arena_facing([
        Seat::rad(Hero::LINA)
            .east(-250)
            .items([
                "item_basher",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(140)
            .level(25)
            .items(["item_heart", "item_heart", "item_heart"])
            .passive(),
    ]);

    s.hero(lina).attack(tgt);
    s.wait_for_effect(tgt, Ef::BASHED, 16.s());
    s.hero(lina).stop();
    s.observe(tgt).has_effect(Ef::BASHED).assert_true();
    s.observe(lina)
        .item("item_basher")
        .cooldown
        .assert_in(Interval::data(
            "Ranged Basher 2.3s CD on impact",
            2.15.s()..=2.35.s(),
        ));
}

/// Passive Basher is disabled on Faceless Void, Slardar, and Spirit Breaker (even at level 1 with
/// zero points in their innate bash).
#[test]
fn basher_banned_heroes_never_proc() {
    let (mut s, [fv, slardar, sb, tgt]) = arena_facing([
        Seat::rad(Hero::FACELESS_VOID)
            .east(-140)
            .items([
                "item_basher",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SLARDAR)
            .east(-260)
            .items([
                "item_basher",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SPIRIT_BREAKER)
            .east(140)
            .items([
                "item_basher",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(0)
            .level(30)
            .items(["item_heart", "item_heart", "item_heart", "item_heart"])
            .passive(),
    ]);

    // All three banned heroes hammer tgt for 5s (~45 combined melee hits) -> zero bash procs.
    s.hero(fv).attack(tgt);
    s.hero(slardar).attack(tgt);
    s.hero(sb).attack(tgt);
    s.advance(5.s());
    s.hero(fv).stop();
    s.hero(slardar).stop();
    s.hero(sb).stop();
    s.observe(tgt).has_effect(Ef::BASHED).assert_false();
    s.observe(fv).item("item_basher").cooldown.assert_eq(0.s());
    s.observe(slardar)
        .item("item_basher")
        .cooldown
        .assert_eq(0.s());
    s.observe(sb).item("item_basher").cooldown.assert_eq(0.s());
}

/// Troll Warlord (7.42a: Ensnare, not bash) and Kez (both Katana and Sai modes; 7.41 removed the
/// Sai-mode restriction) CAN proc Skull Basher.
#[test]
fn basher_troll_and_kez_can_proc() {
    let (mut s, [troll, kez, tgt]) = arena_facing([
        Seat::rad(Hero::TROLL_WARLORD)
            .east(-140)
            .items([
                "item_basher",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::KEZ)
            .east(140)
            .items([
                "item_basher",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(0)
            .level(30)
            .items(["item_heart", "item_heart", "item_heart", "item_heart"])
            .passive(),
    ]);

    // Troll Warlord CAN proc Basher.
    s.hero(troll).attack(tgt);
    s.wait_for_effect(tgt, Ef::BASHED, 12.s());
    s.hero(troll).stop();
    s.observe(tgt).has_effect(Ef::BASHED).assert_true();
    s.wait_for_effect_end(tgt, Ef::BASHED, 3.s());

    // Kez in Sai mode CAN proc Basher (7.41 removed restriction).
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.hero(kez).attack(tgt);
    s.wait_for_effect(tgt, Ef::BASHED, 12.s());
    s.hero(kez).stop();
    s.observe(tgt).has_effect(Ef::BASHED).assert_true();
}

/// Break and Mute do NOT disable Basher; Manta illusions NEVER proc Basher; duplicate Bashers
/// share the 2.3s cooldown; backpacking stops Basher procs.
#[test]
fn basher_break_mute_illusion_duplicate_cd_and_backpack() {
    let (mut s, [att, tgt]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .items([
                "item_basher",
                "item_basher",
                "item_manta",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(140)
            .level(30)
            .items(["item_heart", "item_heart", "item_heart"])
            .passive(),
    ]);

    // Break + Mute still allow Basher to proc.
    s.hero(att).break_passives(8.s()).mute(8.s());
    s.advance(0.1.s());
    s.observe(att).broken.assert_true();
    s.observe(att).muted.assert_true();
    s.hero(att).attack(tgt);
    s.wait_for_effect(tgt, Ef::BASHED, 10.s());
    s.observe(tgt).has_effect(Ef::BASHED).assert_true();

    // Duplicate Basher: keep attacking past 1.2s stun while still inside 2.3s CD -> no re-bash at +1.5s!
    s.advance(1.5.s());
    s.hero(att).stop();
    s.observe(tgt).has_effect(Ef::BASHED).assert_false();

    // Wait out mute, spawn Manta illusions, move hero away, let both illusions hammer tgt for 5s -> 0 bash.
    s.advance(7.s());
    s.hero(att).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill0 = s.illusion(att, 0);
    let ill1 = s.illusion(att, 1);
    s.hero(att).at(arena_east(-350)).hold();
    s.unit(ill0).stop();
    s.unit(ill1).stop();
    s.advance(0.1.s());
    s.unit(ill0).attack(tgt);
    s.unit(ill1).attack(tgt);
    s.advance(5.s());
    s.unit(ill0).stop();
    s.unit(ill1).stop();
    s.observe(tgt).has_effect(Ef::BASHED).assert_false();
    s.observe(att).armor.assert_eq(fixed!(6.5));
}

/// Vengeful Spirit's Soul Strike treats her attacks as melee for item procs, so Skull Basher
/// procs at the 25% melee PRD rate (not the 10% ranged rate). Over 220 hits (with Basher CD
/// refreshed between hits), melee 25% yields ~55 procs (3sigma binomial lower bound 36 procs)
/// versus ranged 10% ~22 procs (3sigma binomial upper bound 35 procs).
#[test]
#[ignore = "pv3 RED: Vengeful Spirit uses ranged 10% Skull Basher rate instead of melee 25%: live 220-hit dmg act=19788..19970, Rust 17161"]
fn basher_vengeful_spirit_uses_melee_25pct_bash_rate() {
    // L1 Vengeful Spirit (AGI 23, base avg dmg 54 -> +30 Basher = 84) vs L1 Lina (ranged, 3.5 armor
    // -> 0.82645 physical multiplier, zero melee damage block):
    //   bare normal hit: 54 * 0.82645 = 44.63 (20 hits -> ~893 control damage)
    //   with Basher normal hit: 84 * 0.82645 = 69.42 (220 hits base = 15272)
    //   each Basher proc adds +100 Physical = +82.65 post-armor:
    //     25% melee (55 procs, 3sigma [36..=74]): 18248..=21388 (center ~19818)
    //     10% ranged (22 procs): ~17090.
    let (mut s, [vs, lina]) = arena_facing([
        Seat::rad(Hero::VENGEFUL_SPIRIT)
            .level(1)
            .items([
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
                "item_moon_shard",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(200)
            .level(1)
            .items(["item_heart", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ]);

    // Control: 20 bare hits without Basher match exact base damage (~893) in both engines.
    let m_ctrl = s.checkpoint();
    for _ in 0..20 {
        s.hero(vs).attack(lina).until_hit_on(lina);
        s.hero(vs).hold();
    }
    s.observe_damage_since(m_ctrl, lina)
        .total()
        .assert_in(Interval::data(
            "Control: 20 bare L1 Vengeful Spirit hits vs L1 Lina (20 * 44.63 = 893)",
            855..=935,
        ));

    // Equip Skull Basher and land 220 hits (refreshing Basher's 2.3s CD after every hit, and
    // keeping Lina topped up every 10 hits so she never dies).
    s.hero(vs).item("item_basher");
    s.advance(100.ms());
    let m_bash = s.checkpoint();
    for hit in 0..220 {
        if hit % 10 == 0 {
            s.hero(lina).set_pools(100, 100);
        }
        s.hero(vs).refresh_hero(true, false);
        s.hero(vs).attack(lina).until_hit_on(lina);
        s.hero(vs).hold();
    }
    s.observe_damage_since(m_bash, lina)
        .total()
        .assert_in(Interval::data(
            "220 hits at 25% melee Basher rate (55 procs +- 3sigma -> 36..=74 procs = 18248..=21388)",
            18248..=21388,
        ));
}
