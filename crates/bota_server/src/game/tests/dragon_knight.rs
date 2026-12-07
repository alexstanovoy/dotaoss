//! Internal Ability Draft unit test for Dragon Knight (`KEPT_INTERNAL`).
//! All behavioral Dragon Knight tests live in `crates/bota_e2e/tests/heroes_d_k/dragon_knight.rs`.

use bota_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Target};

use super::support::{HeroTestFixture, grant_shard};
use crate::game::wire_id;

#[test]
fn dragon_knight_abilities_work_on_non_dk_body_in_ability_draft() {
    let mut f = HeroTestFixture::new(HeroId::LION, 300);
    f.world.drafted_kits.enabled = true;
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0] = crate::game::AbilityState {
            id: Ab::BREATHE_FIRE,
            level: 4,
            cooldown: 0,
            auto_cast: false,
        };
        book.slots[1] = crate::game::AbilityState {
            id: Ab::DRAGON_TAIL,
            level: 4,
            cooldown: 0,
            auto_cast: false,
        };
        book.slots[2] = crate::game::AbilityState {
            id: Ab::WYRMS_WRATH,
            level: 4,
            cooldown: 0,
            auto_cast: false,
        };
        book.slots[3] = crate::game::AbilityState {
            id: Ab::ELDER_DRAGON_FORM,
            level: 3,
            cooldown: 0,
            auto_cast: false,
        };
    }
    f.world.refresh_stats();
    assert_eq!(f.world.aoe_bonus_of(f.hero), 100);

    // Granting Shard to a non-DK hero who drafted Elder Dragon Form grants Fireball.
    grant_shard(&mut f.world, f.hero);
    assert_eq!(f.world.carried_level(f.hero, Ab::FIREBALL), 1);

    // Elder Dragon Form and ranged Dragon Tail work on Lion's body.
    assert!(f.world.cast_elder_dragon_form(f.hero, 2));
    assert!(f.has_effect(f.hero, Ef::ELDER_DRAGON_FORM));
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, Ab::DRAGON_TAIL, 4, false),
        500
    );
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, Ab::BREATHE_FIRE, 4, false),
        1350
    );
    let hp_before = f.hp(f.foe);
    assert!(
        f.world
            .cast_dragon_tail(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    f.step(15);
    assert!(f.hp(f.foe) < hp_before);
    assert!(f.world.held(f.foe));
}
