//! What the client is told about Holy Locket. `observe()` does not see it, so every value below
//! was read off live Dota 7029.

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: nothing tells when the next charge comes: live runs a 10 s clock around the \
            charges, Rust tells the same item 5 s apart"]
fn holy_locket_tells_how_long_its_next_charge_takes() {
    let (mut s, [sven, _]) = duel(
        Seat::rad(Hero::SVEN).item("item_holy_locket"),
        dire(Hero::LINA, 900),
    );
    // Past the refund window, so that only the clock can differ.
    s.advance(12.s());
    let early = *s.view(sven).item("item_holy_locket");
    s.advance(5.s());
    let late = *s.view(sven).item("item_holy_locket");
    // Control: no charge has come between the two.
    assert_eq!((early.charges, late.charges), (Some(2), Some(2)));
    assert_ne!(early, late, "5 s of the clock are gone");
}

#[test]
#[ignore = "pv3 RED: the row of the heal amplification has a key without a name or tooltip: live \
            modifier_holy_locket_active_buff, Rust modifier_item_holy_locket_buff"]
fn holy_locket_amplification_is_told_under_its_own_name() {
    let (mut s, [sven, ally, _]) = arena_passive([
        Seat::rad(Hero::SVEN).item("item_holy_locket"),
        Seat::rad(Hero::LION).east(200),
        dire(Hero::LINA, 900),
    ]);
    s.hero(sven)
        .use_item_on("item_holy_locket", ally)
        .until_cast();
    let row = s.view(ally).effect(Ef::HOLY_LOCKET_BUFF).expect("on");
    // Control: the row lasts its 4 seconds.
    assert_eq!(
        s.view(ally).effect_duration(Ef::HOLY_LOCKET_BUFF),
        Some(4.s())
    );
    assert_eq!(row.id.key(), Some("modifier_holy_locket_active_buff"));
}

#[test]
#[ignore = "pv3 RED: item_def(ItemId::HOLY_LOCKET).charge_restore_ticks is zeroed to 0 instead of stock 300 ticks (10 s); controls Midas=2700 and Consecrated Wraps=120"]
fn holy_locket_item_def_exposes_ten_second_charge_restore_ticks() {
    use dotaoss_core::item_def;
    use dotaoss_proto::ItemId;

    // Positive controls: the other two auto-recharging items keep their stock KV periods.
    assert_eq!(
        item_def(ItemId::HAND_OF_MIDAS)
            .expect("Hand of Midas def")
            .charge_restore_ticks,
        2700
    );
    assert_eq!(
        item_def(ItemId::CONSECRATED_WRAPS)
            .expect("Consecrated Wraps def")
            .charge_restore_ticks,
        120
    );
    // Stock KV `item_holy_locket`: `charge_restore_time = 10` (300 ticks at 30 Hz).
    assert_eq!(
        item_def(ItemId::HOLY_LOCKET)
            .expect("Holy Locket def")
            .charge_restore_ticks,
        300
    );
}
