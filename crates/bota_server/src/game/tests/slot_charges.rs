//! Internal `ItemStack` state-hash invariant for slot recharge timer.
//! Behavioral slot-charge tests live in `crates/bota_e2e/tests/items_shop/`.

use bota_proto::{ItemId, SlotId};

use crate::engine::StateHash;
use crate::game::{Fnv, ItemStack};

#[test]
fn item_stack_recharge_left_only_hashes_when_nonzero() {
    let base = ItemStack::bought(ItemId::HAND_OF_MIDAS, SlotId(0), 0).expect("midas");
    assert_eq!(base.recharge_left, 0);

    let mut nonzero = base;
    nonzero.recharge_left = 42;

    let hash_of = |s: &ItemStack| {
        let mut fnv = Fnv::new();
        s.state_hash(&mut fnv);
        fnv.done()
    };
    assert_ne!(
        hash_of(&base),
        hash_of(&nonzero),
        "nonzero recharge_left must change ItemStack StateHash"
    );
}
