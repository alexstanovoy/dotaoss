use super::*;

#[test]
fn shop_bank_is_a_bounded_bijection_of_the_full_catalogue() {
    let bank = shop_bank_items();
    assert!(bank.len() <= SHOP_BANK);
    assert_eq!(bank.len(), SOLD_SHOP_ITEM_COUNT);
    assert!(Catalogue::FULL.sold_items().eq(bank.iter().copied()));
    assert!(bank.windows(2).all(|pair| pair[0] < pair[1]));
    for (index, &item) in bank.iter().enumerate() {
        assert_eq!(shop_bank_index(item), Some(index as u16));
        assert_eq!(shop_bank_item(index as u16), Some(item));
        assert_eq!(item_descriptor(item).unwrap().shop_bank, Some(index as u16));
    }
    for index in bank.len()..SHOP_BANK {
        assert_eq!(shop_bank_item(index as u16), None);
    }
    assert_eq!(shop_bank_item(u16::MAX), None);
}

#[test]
fn item_descriptors_preserve_both_attack_variants() {
    let tier = &NEUTRAL_CRAFTING.tiers[0];
    let artifact = tier.artifact_pools[0].artifacts[0].item;
    let enchantment = tier.enchantments.global[0].item;
    for id in [
        ItemId::VANGUARD,
        ItemId::SKULL_BASHER,
        ItemId::DRAGON_LANCE,
        ItemId::MANTA,
        ItemId::BATTLE_FURY,
        artifact,
        enchantment,
    ] {
        let item = item_descriptor(id).unwrap();
        let def = Catalogue::FULL.item(id).unwrap();
        assert_eq!(item.carried_melee, *def.carried_by(false), "{id:?}");
        assert_eq!(item.carried_ranged, def.ranged, "{id:?}");
        assert_eq!(
            item.carried_ranged.unwrap_or(item.carried_melee),
            *def.carried_by(true),
            "{id:?}"
        );
        assert_eq!(item.carried_levels, def.carried_levels);
        assert_eq!(item.components, def.components);
        assert_eq!(item.stock, def.stock);
    }
    assert_eq!(item_descriptor(artifact).unwrap().neutral_tier, Some(1));
    assert!(
        !item_descriptor(enchantment)
            .unwrap()
            .carried_levels
            .is_empty()
    );
    assert_ne!(
        item_descriptor(ItemId::VANGUARD).unwrap().carried_melee,
        item_descriptor(ItemId::VANGUARD)
            .unwrap()
            .carried_ranged
            .unwrap()
    );
}

#[test]
fn descriptors_cover_the_live_registries() {
    for def in &HEROES {
        assert_eq!(
            hero_descriptor(def.id).unwrap().base_abilities,
            def.abilities
        );
    }
    for def in &ABILITIES {
        assert_eq!(
            ability_descriptor(def.id).map(|row| row.id),
            (!def.retired).then_some(def.id)
        );
    }
    for def in &ITEMS {
        assert_eq!(
            item_descriptor(def.id).map(|row| row.id),
            (!def.retired).then_some(def.id)
        );
        assert_eq!(
            shop_bank_index(def.id).is_some(),
            Catalogue::FULL.sold(def.id).is_some()
        );
    }
    for def in &EFFECTS {
        assert_eq!(
            effect_descriptor(def.id).map(|row| row.id),
            (!def.retired).then_some(def.id)
        );
    }
    for def in &UNIT_KINDS {
        assert_eq!(unit_kind_descriptor(def.kind).kind, def.kind);
    }
}

#[test]
fn digest_covers_every_table_and_nested_item_stats() {
    let hero = hero_descriptor(HeroId::PUDGE).unwrap();
    let ability = ability_descriptor(hero.base_abilities[0]).unwrap();
    let item = item_descriptor(ItemId::VANGUARD).unwrap();
    let effect = effect_descriptor(EffectId::MANTA_PHASE).unwrap();
    let kind = unit_kind_descriptor(UnitKind::Hero);
    let ranged = item.carried_ranged.unwrap();
    assert_digest_changes(
        hero,
        HeroDescriptor {
            hull: hero.hull + 1,
            ..hero
        },
    );
    assert_digest_changes(
        ability,
        AbilityDescriptor {
            point: ability.point + 1,
            ..ability
        },
    );
    assert_digest_changes(
        item,
        ItemDescriptor {
            carried_ranged: Some(Carried {
                damage: ranged.damage + 1,
                ..ranged
            }),
            ..item
        },
    );
    assert_digest_changes(
        effect,
        EffectDescriptor {
            hidden: !effect.hidden,
            ..effect
        },
    );
    assert_digest_changes(
        kind,
        UnitKindDescriptor {
            neutral: !kind.neutral,
            ..kind
        },
    );
    let bank = shop_bank_items();
    assert_digest_changes(bank, &bank[1..]);
    assert_digest_changes(DESCRIPTOR_SCHEMA_VERSION, DESCRIPTOR_SCHEMA_VERSION + 1);
    assert_ne!(descriptor_digest(), 0);
}

fn assert_digest_changes<T: DigestField>(original: T, changed: T) {
    assert_ne!(original.digest(Fnv::NEW).0, changed.digest(Fnv::NEW).0);
}

/// Hand-built kit entries publish the mechanics their build 6997 rows state.
#[test]
fn legacy_kit_descriptors_carry_imported_mechanics() {
    use dotaoss_proto::{AbilityId, DamageKind};
    let described = |id| ability_descriptor(id).expect("a described ability");
    for (id, kind) in [
        (AbilityId::RAZE_NEAR, DamageKind::Magical),
        (AbilityId::CULLING_BLADE, DamageKind::Pure),
        (AbilityId::DEATH_WARD, DamageKind::Pure),
    ] {
        assert_eq!(described(id).damage_kind, Some(kind), "{id:?}");
    }
    for id in [AbilityId::GREAT_CLEAVE, AbilityId::KRAKEN_SHELL] {
        assert!(described(id).breakable, "{id:?}");
    }
    let spike = crate::ability_def(AbilityId::EARTH_SPIKE).expect("Earth Spike");
    assert_eq!(spike.dispel, crate::Dispel::Strong);
}
