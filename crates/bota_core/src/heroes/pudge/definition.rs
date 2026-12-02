hero_entry!(
    HERO_DEF,
    &[MEAT_HOOK, ROT, FLESH_HEAP, DISMEMBER, MEAT_SHIELD],
    &[
        gathered(10, "modifier_pudge_innate_graft_flesh"),
        // Burns whoever wears it: the enemies in it and, never to death, its owner.
        EffectDef {
            ignore_status_resistance: true,
            ..debuff(16, "modifier_pudge_rot")
        },
        buff(57, "modifier_pudge_flesh_heap_block"),
        EffectDef {
            strong_dispellable: true,
            ..debuff(58, "modifier_pudge_dismember")
        },
        hidden(100, "modifier_pudge_meat_hook_followthrough"),
        buff(137, "modifier_pudge_swallow_hide"),
    ],
);
