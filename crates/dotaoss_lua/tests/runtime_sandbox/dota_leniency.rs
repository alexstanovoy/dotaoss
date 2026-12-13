//! Where Dota 2 7.42a accepts an argument the host used to refuse: the null handle, NaN and infinity, lane numbers
//! that are not lanes, ranges that hold no second value. Each test names the result the same Lua got in Dota.
use crate::dota_conformance::assert_body_completes;

#[test]
fn distance_and_estimate_functions_still_raise_for_what_dota_raises_for() {
    // Dota answered "Parameter type mismatch" to each of these.
    assert_body_completes(
        r#"assert(not pcall(GetUnitToUnitDistance, bot, Vector(0, 0, 0)))
        assert(not pcall(GetUnitToUnitDistance, {}, bot))
        assert(not pcall(GetUnitToLocationDistance, bot, nil))
        assert(not pcall(GetUnitToLocationDistance, bot, {1, 2, 3}))
        assert(not pcall(GetUnitToLocationDistance, bot, {x = 1, y = 2, z = 3}))
        assert(not pcall(GetUnitToLocationDistance, Vector(0, 0, 0), Vector(0, 0, 0)))"#,
    );
}

#[test]
fn numeric_arguments_still_raise_for_nil_and_the_dot_call_still_raises() {
    // Dota raised for nil where a number belongs ("Parameter type mismatch") and for a method called with a dot
    // ("IsBot called with 0 arguments - expected 1").
    assert_body_completes(
        r#"assert(not pcall(RemapValClamped, nil, 0.5, 1, 0.25, 0.75))
        assert(not pcall(Clamp, nil, 0, 1))
        assert(not pcall(GetLaneFrontLocation, GetTeam(), nil, 0))
        assert(not pcall(GetLaneFrontAmount, GetTeam(), nil, false))
        assert(not pcall(bot.GetItemInSlot, bot, nil))
        assert(not pcall(bot.Action_MoveToLocation, bot, nil))
        assert(not pcall(bot.IsBot))
        assert(not pcall(bot.GetHealth))
        assert(not pcall(bot:GetAbilityInSlot(0).IsPassive))"#,
    );
}

#[test]
fn level_ability_of_an_unknown_name_is_ignored() {
    assert_body_completes("bot:ActionImmediate_LevelAbility('bogus_ability')");
}

#[test]
fn remap_val_clamped_of_nan_is_the_lower_output() {
    // Dota answered 0.25 for RemapValClamped(nan, 0.5, 1, 0.25, 0.75).
    assert_body_completes("assert(RemapValClamped(0/0, 0.5, 1, 0.25, 0.75) == 0.25)");
}

#[test]
fn remap_val_clamped_clamps_infinite_input_to_the_outputs() {
    assert_body_completes(
        "assert(RemapValClamped(1/0, 0, 1, 10, 20) == 20) assert(RemapValClamped(-1/0, 0, 1, 10, 20) == 10)",
    );
}

#[test]
fn random_int_of_reversed_or_equal_bounds_is_the_lower_bound_every_time() {
    // Source's random stream answers the lower bound when the range holds no second value.
    assert_body_completes(
        "for i = 1, 20 do assert(RandomInt(5, 1) == 5) assert(RandomInt(-2, -2) == -2) assert(RandomInt(1, -9) == 1) end",
    );
}

#[test]
fn random_int_of_an_ordinary_range_stays_inside_it() {
    assert_body_completes(
        "for i = 1, 50 do local r = RandomInt(-3, 4) assert(r >= -3 and r <= 4 and r == math.floor(r)) end",
    );
}

#[test]
fn vector_arithmetic_keeps_infinite_and_nan_components() {
    assert_body_completes(
        "local v = Vector(1, 0, 0) / 0 assert(v.x == math.huge and v.y ~= v.y and v.z ~= v.z) \
         local w = Vector(1, 2, 3) * (0/0) assert(w.x ~= w.x)",
    );
}

#[test]
fn lane_numbers_that_are_not_lanes_give_the_origin_and_no_progress() {
    assert_body_completes(
        r#"for _, lane in ipairs({-1, 0, 4, 99}) do
            local v = GetLaneFrontLocation(GetTeam(), lane, 0)
            assert(v.x == 0 and v.y == 0 and v.z == 0, 'lane ' .. lane)
            assert(GetLaneFrontAmount(GetTeam(), lane, true) == 0)
        end"#,
    );
}

#[test]
fn lane_number_with_a_fraction_reads_the_lane_below_for_amounts_too() {
    assert_body_completes(
        "assert(GetLaneFrontAmount(GetTeam(), 2.9, false) == GetLaneFrontAmount(GetTeam(), LANE_MID, false))",
    );
}

#[test]
fn amount_along_lane_of_a_number_that_is_no_lane_has_no_progress() {
    // Dota: lane 0 answered {amount = 0, distance = 0}; -1, 4 and 99 answered {amount = NaN, distance = 100000}.
    assert_body_completes(
        r#"local zero = GetAmountAlongLane(0, Vector(0, 0, 0))
        assert(zero.amount == 0 and zero.distance == 0)
        for _, lane in ipairs({-1, 4, 99}) do
            local none = GetAmountAlongLane(lane, Vector(0, 0, 0))
            assert(none.amount ~= none.amount and none.distance == 100000, 'lane ' .. lane)
        end"#,
    );
}

#[test]
fn location_along_lane_clamps_the_amount_and_answers_the_origin_for_no_lane() {
    // Dota: an amount of 2 or NaN is the end of the lane, -1 the start, and lanes -1, 0, 4 and 99 the origin.
    assert_body_completes(
        r#"local start, finish = GetLocationAlongLane(LANE_TOP, 0), GetLocationAlongLane(LANE_TOP, 1)
        local past, before, nan = GetLocationAlongLane(LANE_TOP, 2), GetLocationAlongLane(LANE_TOP, -1), GetLocationAlongLane(LANE_TOP, 0/0)
        assert(past.x == finish.x and past.y == finish.y and nan.x == finish.x and nan.y == finish.y)
        assert(before.x == start.x and before.y == start.y)
        for _, lane in ipairs({-1, 0, 4, 99}) do
            local v = GetLocationAlongLane(lane, 0.5)
            assert(v.x == 0 and v.y == 0 and v.z == 0, 'lane ' .. lane)
        end"#,
    );
}

#[test]
fn min_and_max_compare_as_the_engine_does_for_nan_and_infinity() {
    // Dota: Min(nan, 1) == 1, Max(1, nan) is NaN, Max(inf, 1) == inf, Min(inf, 1) == 1, Min(1e40, 1) == 1.
    assert_body_completes(
        "assert(Min(0/0, 1) == 1) local m = Max(1, 0/0) assert(m ~= m) assert(Max(1/0, 1) == 1/0) \
         assert(Min(1/0, 1) == 1) assert(Min(1e40, 1) == 1) assert(Min(3, 5) == 3 and Max(3, 5) == 5)",
    );
}

#[test]
fn min_with_three_arguments_or_text_raises_as_in_dota() {
    // Dota: "Min called with 3 arguments - expected 2"; Min('2', 1) and Min(nil, 1) were "Parameter type mismatch".
    assert_body_completes(
        "local ok, err = pcall(Min, 1, 2, 3) \
         assert(not ok and string.find(tostring(err), 'called with 3 arguments - expected 2', 1, true), tostring(err)) \
         assert(not pcall(Min, '2', 1)) assert(not pcall(Max, nil, 1))",
    );
}

#[test]
fn roll_percentage_of_nan_never_hits_and_of_more_than_a_hundred_always_hits() {
    // Dota: RollPercentage(nan) == false, RollPercentage(150) == true, RollPercentage(nil) raised.
    assert_body_completes(
        "for i = 1, 20 do assert(RollPercentage(0/0) == false) assert(RollPercentage(150) == true) \
         assert(RollPercentage(-5) == false) end assert(not pcall(RollPercentage, nil))",
    );
}

#[test]
fn random_vector_of_a_nan_length_is_all_nan_and_of_nil_raises() {
    // Dota: RandomVector(nan) was (nan, nan, nan); RandomVector(nil) raised.
    assert_body_completes(
        "local v = RandomVector(0/0) assert(v.x ~= v.x and v.y ~= v.y and v.z ~= v.z) \
         assert(not pcall(RandomVector, nil))",
    );
}

#[test]
fn random_int_of_nan_or_of_the_whole_integer_range_is_the_lowest_integer() {
    // Dota: RandomInt(nan, 1) and RandomInt(-2^31, 2^31 - 1) both answered -2147483648; floats truncate.
    assert_body_completes(
        "assert(RandomInt(0/0, 1) == -2147483648) assert(RandomInt(-2147483648, 2147483647) == -2147483648) \
         local r = RandomInt(1.5, 3.5) assert(r >= 1 and r <= 3)",
    );
}

#[test]
fn attack_and_cast_aimed_at_a_plain_table_are_ignored_and_at_text_or_a_vector_raise() {
    // Dota: Action_AttackUnit and Action_UseAbilityOnEntity read a table that is no handle as the null handle; a
    // Vector, text and a number were "Parameter type mismatch".
    assert_body_completes(
        "bot:Action_AttackUnit({}, true) bot:Action_UseAbilityOnEntity(bot:GetAbilityInSlot(0), {}) \
         assert(not pcall(bot.Action_AttackUnit, bot, Vector(0, 0, 0), true)) \
         assert(not pcall(bot.Action_AttackUnit, bot, 'unit', true)) \
         assert(not pcall(bot.Action_UseAbilityOnEntity, bot, bot:GetAbilityInSlot(0), Vector(0, 0, 0)))",
    );
}

/// The text of the one chat line a `Think` of `source` says.
fn said(source: &str) -> String {
    let turn = crate::dota_conformance::think_once(source);
    let [line] = turn.bots[0].chat.as_slice() else {
        panic!("one chat line expected: {:?}", turn.bots[0].chat);
    };
    match &line.body {
        dotaoss_proto::Body::Text(text) => text.clone(),
        other => panic!("a text line expected: {other:?}"),
    }
}

#[test]
fn chat_text_with_control_characters_is_said_without_them() {
    // Dota accepted 'ctl\n\1\2end' without a failure; the transport cannot carry the controls.
    assert_eq!(
        said("function Think() GetBot():ActionImmediate_Chat('ctl\\n\\1\\2end', true) end"),
        "ctlend"
    );
}

#[test]
fn chat_text_ends_at_the_first_nul_byte() {
    // Dota reads the text as a C string: 'nul\0end' says "nul".
    assert_eq!(
        said("function Think() GetBot():ActionImmediate_Chat('nul\\0end', true) end"),
        "nul"
    );
}

#[test]
fn chat_text_past_the_grapheme_limit_is_cut_at_it() {
    assert_eq!(
        said("function Think() GetBot():ActionImmediate_Chat(string.rep('a', 600), true) end")
            .len(),
        dotaoss_proto::MAX_CHAT_GRAPHEMES
    );
}

#[test]
fn chat_text_of_only_padding_says_nothing() {
    let turn = crate::dota_conformance::think_once(
        "function Think() GetBot():ActionImmediate_Chat('   ', true) GetBot():ActionImmediate_Chat('', true) end",
    );
    assert!(turn.bots[0].chat.is_empty(), "{:?}", turn.bots[0].chat);
}
