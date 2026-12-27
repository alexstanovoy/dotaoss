mod tests {
    use crate::game::Modifier;
    use dotaoss_core::{ILLUSION_DEALT_BP, ILLUSION_MELEE_TAKEN_BP, ItemPotency, ModifierKind};
    use dotaoss_proto::Angle;
    use dotaoss_proto::{EffectId, HeroId};

    use crate::game::systems::illusion::*;
    use crate::game::tests::support::HeroTestFixture;

    /// Dota 7.42a (build 7029): a Manta image shows the attributes Slark took for good, and neither
    /// those he took for a while, nor Insatiable Hunger, nor the mana Astral Imprisonment took.
    #[test]
    fn an_illusion_copies_what_lasts_for_good_and_no_effect_with_a_clock() {
        let mut fx = HeroTestFixture::new(HeroId::AXE, 600);
        for (effect, ticks) in [
            (EffectId::DUEL_DAMAGE_BOOST, None),
            (EffectId::METAMORPHOSIS, Some(300)),
            (EffectId::INSATIABLE_HUNGER, Some(300)),
            (EffectId::ASTRAL_MANA_STEAL_BUFF, Some(300)),
        ] {
            let kind = ModifierKind::Marker { effect };
            fx.world
                .put_modifier(fx.hero, Modifier::new(kind, Some(fx.hero), None, ticks));
        }
        let illusion = fx
            .world
            .spawn_illusion(IllusionSpec {
                owner: fx.hero,
                template_unit: fx.hero,
                pos: fx.mid,
                facing: Angle::default(),
                dealt_bp: ILLUSION_DEALT_BP,
                taken_bp: ILLUSION_MELEE_TAKEN_BP,
                item_potency: ItemPotency::ILLUSION,
                inflictor: None,
                lifetime: IllusionLifetime::OnIllusion(600),
                bounty_override: None,
                copy_hp_mana: false,
            })
            .expect("a seated hero has illusions");
        for (effect, shown) in [
            (EffectId::DUEL_DAMAGE_BOOST, true),
            (EffectId::METAMORPHOSIS, true),
            (EffectId::INSATIABLE_HUNGER, false),
            (EffectId::ASTRAL_MANA_STEAL_BUFF, false),
        ] {
            assert!(fx.has_effect(fx.hero, effect), "{effect:?}");
            assert_eq!(fx.has_effect(illusion, effect), shown, "{effect:?}");
        }
    }
}
