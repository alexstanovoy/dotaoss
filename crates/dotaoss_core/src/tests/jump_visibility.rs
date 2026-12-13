use dotaoss_proto::Vec2;

use crate::visibility::{JumpVisibility, jump_visibility, redact_jump};

const FROM: Vec2 = Vec2::from_ints(100, 200);
const TO: Vec2 = Vec2::from_ints(900, 200);

fn told(
    own: bool,
    seen_before: bool,
    seen_after: bool,
) -> (JumpVisibility, Option<Vec2>, Option<Vec2>) {
    let visibility = jump_visibility(own, seen_before, seen_after);
    let (mut from, mut to) = (Some(FROM), Some(TO));
    redact_jump(&mut from, &mut to, visibility);
    (visibility, from, to)
}

#[test]
fn the_unit_s_own_side_is_told_both_ends_of_a_jump_it_saw_nothing_of() {
    let (visibility, from, to) = told(true, false, false);
    assert!(visibility.deliver);
    assert_eq!((from, to), (Some(FROM), Some(TO)));
}

#[test]
fn a_side_that_saw_the_unit_leave_is_told_where_it_stood_and_not_where_it_went() {
    let (visibility, from, to) = told(false, true, false);
    assert!(visibility.deliver);
    assert_eq!((from, to), (Some(FROM), None));
}

#[test]
fn a_side_that_sees_the_unit_arrive_is_told_where_it_landed_and_not_where_it_stood() {
    let (visibility, from, to) = told(false, false, true);
    assert!(visibility.deliver);
    assert_eq!((from, to), (None, Some(TO)));
}

#[test]
fn a_side_that_saw_the_unit_at_both_ends_is_told_both() {
    let (_, from, to) = told(false, true, true);
    assert_eq!((from, to), (Some(FROM), Some(TO)));
}

#[test]
fn a_side_that_saw_the_unit_at_neither_end_is_not_told_of_the_jump() {
    let (visibility, from, to) = told(false, false, false);
    assert!(!visibility.deliver);
    assert_eq!((from, to), (None, None));
}
