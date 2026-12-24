//! What players say in the replay, as lines of the recording.

use crate::valve_heroes::hero_key_from_valve_id;
use dotadem::message::dota::{ChatMessage, ChatWheel};
use dotaoss_core::{MapDef, TextFault, chat_text_fault, hero_by_key};
use dotaoss_proto::limits::MAX_CHAT_BYTES;
use dotaoss_proto::{Audience, Body, CallObjective, HeroId, LaneId, Line, TeamCall, Vec2};

/// The channel of a line typed to everyone in the match.
const CHANNEL_GAME_ALL: u32 = 11;
/// The channel of a line typed to one's own side.
const CHANNEL_GAME_ALLIES: u32 = 12;

/// The lanes, and the numbers the map has them by.
pub(crate) const LANES: [(LaneId, u8); 3] = [
    (LaneId::Top, dotaoss_core::rules::LANE_TOP),
    (LaneId::Mid, dotaoss_core::rules::LANE_MID),
    (LaneId::Bot, dotaoss_core::rules::LANE_BOT),
];

/// The phrases every player has on the chat wheel, by the number the replay tells them with, and
/// whom they are said to. The other numbers are voice lines, which say nothing about the match.
const WHEEL_PHRASES: &[(u32, Audience, &str)] = &[
    (0, Audience::Team, "Okay."),
    (1, Audience::Team, "Careful!"),
    (2, Audience::Team, "Get Back!"),
    (3, Audience::Team, "We need wards."),
    (4, Audience::Team, "Stun now!"),
    (5, Audience::Team, "Help!"),
    (7, Audience::Team, "Well played!"),
    (8, Audience::Team, "Missing!"),
    (12, Audience::Team, "Go!"),
    (13, Audience::Team, "Initiate!"),
    (14, Audience::Team, "Follow me"),
    (15, Audience::Team, "Group up"),
    (16, Audience::Team, "Spread out"),
    (17, Audience::Team, "Split up and farm"),
    (18, Audience::Team, "Attack now!"),
    (19, Audience::Team, "Be right back"),
    (20, Audience::Team, "Dive!"),
    (21, Audience::Team, "On my way"),
    (22, Audience::Team, "Get ready"),
    (23, Audience::Team, "Bait"),
    (24, Audience::Team, "Heal"),
    (25, Audience::Team, "Mana"),
    (26, Audience::Team, "Out of mana"),
    (27, Audience::Team, "Skills on cooldown"),
    (28, Audience::Team, "Ultimate ready"),
    (29, Audience::Team, "Enemy returned"),
    (30, Audience::Team, "All enemy heroes missing!"),
    (31, Audience::Team, "Enemy incoming!"),
    (32, Audience::Team, "Invisible enemy nearby!"),
    (33, Audience::Team, "Enemy has rune"),
    (34, Audience::Team, "Split push"),
    (35, Audience::Team, "Coming to gank"),
    (36, Audience::Team, "Requesting a gank"),
    (37, Audience::Team, "Fight under the tower"),
    (38, Audience::Team, "Deny the tower!"),
    (41, Audience::Team, "We need detection"),
    (42, Audience::Team, "They have detection"),
    (43, Audience::Team, "Buy a Town Portal Scroll"),
    (45, Audience::Team, "Deward please"),
    (46, Audience::Team, "Building Mekansm"),
    (47, Audience::Team, "Building Pipe of Insight"),
    (50, Audience::Team, "Pulling creeps"),
    (52, Audience::Team, "Jungling"),
    (54, Audience::Team, "Affirmative"),
    (55, Audience::Team, "Wait"),
    (56, Audience::Team, "Pause please!"),
    (60, Audience::Team, "Good luck, have fun"),
    (61, Audience::Team, "Nice"),
    (62, Audience::Team, "Thanks!"),
    (63, Audience::Team, "Sorry"),
    (64, Audience::Team, "Don't give up!"),
    (65, Audience::Team, "That just happened"),
    (66, Audience::Team, "Game is hard"),
    (67, Audience::Team, "New meta"),
    (68, Audience::Team, "My bad"),
    (69, Audience::Team, "I immediately regret my decision"),
    (70, Audience::Team, "Relax, you're doing fine"),
    (73, Audience::Team, "Good game"),
    (74, Audience::Team, "Good game, well played"),
    (75, Audience::All, "Good game"),
    (76, Audience::All, "Good game, well played"),
    (77, Audience::Team, "What should I buy?"),
    (78, Audience::Team, "I'm retreating"),
    (79, Audience::Team, "Space created"),
    (80, Audience::Team, "Whoops"),
    (81, Audience::Team, "Destroy the tower, then get back"),
    (82, Audience::Team, "Destroy the barracks, then get back"),
    (83, Audience::Team, "Ward the bottom rune"),
    (84, Audience::Team, "Ward the top rune"),
    (85, Audience::Team, "Zeus Ult Now!"),
    (231, Audience::Team, "Negative"),
    (232, Audience::Team, "Not Yet"),
];

/// A line somebody said, before it is known which seat is theirs.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SaidLine {
    pub player_id: i32,
    pub says: Says,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Says {
    Line(Line),
    /// That an enemy hero left its lane, or is back. Dota names no lane.
    Missing {
        hero: HeroId,
        returned: bool,
    },
}

impl SaidLine {
    /// A typed line, to everyone or to the side.
    pub(crate) fn typed(message: &ChatMessage<'_>) -> Option<Self> {
        let to = match message.channel_type? {
            CHANNEL_GAME_ALL => Audience::All,
            CHANNEL_GAME_ALLIES => Audience::Team,
            _ => return None,
        };
        let text = sayable(&String::from_utf8_lossy(message.message_text?))?;
        Some(Self {
            player_id: message.source_player_id?,
            says: Says::Line(Line {
                to,
                body: Body::Text(text),
            }),
        })
    }

    /// A phrase of the chat wheel: the call it makes, or the words the game shows for it.
    pub(crate) fn picked(message: &ChatWheel) -> Option<Self> {
        Some(Self {
            player_id: message.player_id?,
            says: wheel_phrase(message.chat_message_id?, message.param_hero_id)?,
        })
    }
}

fn wheel_phrase(id: u32, hero: Option<i32>) -> Option<Says> {
    let objective = |kind| TeamCall::Objective { kind, lane: None };
    let missing = |lane| TeamCall::Missing {
        lane,
        hero: None,
        returned: false,
    };
    let call = match id {
        6 => objective(CallObjective::Push),
        9 => missing(LaneId::Top),
        10 => missing(LaneId::Mid),
        11 => missing(LaneId::Bot),
        48 | 49 | 51 => objective(CallObjective::PullOrStack),
        53 => objective(CallObjective::Roshan),
        58 => objective(CallObjective::Rune),
        59 => objective(CallObjective::SmokeGank),
        71 | 72 => {
            return Some(Says::Missing {
                hero: hero_by_key(hero_key_from_valve_id(hero?)?)?,
                returned: id == 72,
            });
        }
        _ => {
            let at = WHEEL_PHRASES
                .binary_search_by_key(&id, |&(phrase, ..)| phrase)
                .ok()?;
            let (_, to, text) = WHEEL_PHRASES[at];
            return Some(Says::Line(Line {
                to,
                body: Body::Text(text.to_owned()),
            }));
        }
    };
    Some(Says::Line(Line {
        to: Audience::Team,
        body: Body::Call(call),
    }))
}

/// The lane whose line runs nearest to `at`.
pub(crate) fn nearest_lane(map: &MapDef, at: Vec2) -> LaneId {
    let distance = |&(_, lane): &(LaneId, u8)| {
        dotaoss_core::lane_polyline(map, lane)
            .windows(2)
            .map(|ends| dotaoss_core::segment_distance_squared(at, ends[0], ends[1]))
            .min()
            .unwrap_or(i64::MAX)
    };
    LANES
        .into_iter()
        .min_by_key(distance)
        .map_or(LaneId::Mid, |(name, _)| name)
}

/// The text as a chat line may hold it: without the characters no line may hold, and cut to the
/// longest line. Nothing when nothing is left to say.
fn sayable(text: &str) -> Option<String> {
    let mut text = text.trim().to_owned();
    text.truncate(text.floor_char_boundary(MAX_CHAT_BYTES));
    // Each turn drops a character for good, or ends.
    for _ in 0..=MAX_CHAT_BYTES {
        match chat_text_fault(&text) {
            None => return Some(text),
            Some(TextFault::Empty) => return None,
            Some(TextFault::Forbidden(c)) => text.retain(|other| other != c),
            Some(TextFault::Untrimmed) => text = text.trim().to_owned(),
            Some(TextFault::TooLong | TextFault::TooManyGraphemes | TextFault::Stacked) => {
                text.pop();
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::limits::MAX_CHAT_GRAPHEMES;

    /// A protobuf message of these numbers, and of a last field of text.
    fn message(numbers: &[(u32, u32)], text: Option<(u32, &str)>) -> Vec<u8> {
        fn varint(mut value: u32, bytes: &mut Vec<u8>) {
            while value > 0x7F {
                bytes.push(value as u8 | 0x80);
                value >>= 7;
            }
            bytes.push(value as u8);
        }
        let mut bytes = Vec::new();
        for &(field, value) in numbers {
            varint(field << 3, &mut bytes);
            varint(value, &mut bytes);
        }
        if let Some((field, text)) = text {
            varint(field << 3 | 2, &mut bytes);
            varint(text.len() as u32, &mut bytes);
            bytes.extend(text.as_bytes());
        }
        bytes
    }

    fn typed(channel: u32, text: &str) -> Option<SaidLine> {
        let bytes = message(&[(1, 3), (2, channel)], Some((3, text)));
        SaidLine::typed(&ChatMessage::decode(&bytes).expect("a typed line decodes"))
    }

    fn picked(id: u32, hero: Option<u32>) -> Option<Says> {
        let mut numbers = vec![(1, id), (2, 3)];
        numbers.extend(hero.map(|hero| (4, hero)));
        let bytes = message(&numbers, None);
        SaidLine::picked(&ChatWheel::decode(&bytes).expect("a phrase decodes"))
            .map(|said| said.says)
    }

    fn text_of(said: Option<SaidLine>) -> Option<(Audience, String)> {
        match said?.says {
            Says::Line(Line {
                to,
                body: Body::Text(text),
            }) => Some((to, text)),
            _ => None,
        }
    }

    #[test]
    fn a_typed_line_keeps_its_words_and_whom_it_was_said_to() {
        assert_eq!(
            text_of(typed(11, "урон ток")),
            Some((Audience::All, "урон ток".to_owned()))
        );
        assert_eq!(
            text_of(typed(12, "mid now")),
            Some((Audience::Team, "mid now".to_owned()))
        );
        assert_eq!(typed(1, "hello from another channel"), None);
    }

    #[test]
    fn a_typed_line_is_cut_to_what_a_chat_line_may_hold() {
        let kept = |text| text_of(typed(11, text)).map(|(_, text)| text);
        assert_eq!(kept("  g\u{202E}g\u{7}  "), Some("gg".to_owned()));
        assert_eq!(kept("\u{200B}"), None);
        assert_eq!(kept("   "), None);
        let long = kept(&"я".repeat(1_000)).expect("a long line is cut, not lost");
        assert_eq!(long.chars().count(), MAX_CHAT_GRAPHEMES);
    }

    #[test]
    fn a_wheel_phrase_is_told_as_its_call_or_in_its_words() {
        let line = |to, body| Some(Says::Line(Line { to, body }));
        assert_eq!(
            picked(7, Some(0)),
            line(Audience::Team, Body::Text("Well played!".to_owned()))
        );
        assert_eq!(
            picked(76, Some(0)),
            line(
                Audience::All,
                Body::Text("Good game, well played".to_owned())
            )
        );
        assert_eq!(
            picked(53, None),
            line(
                Audience::Team,
                Body::Call(TeamCall::Objective {
                    kind: CallObjective::Roshan,
                    lane: None,
                })
            )
        );
        assert_eq!(
            picked(71, Some(14)),
            Some(Says::Missing {
                hero: HeroId::PUDGE,
                returned: false,
            })
        );
        // A hero's laugh says nothing about the match.
        assert_eq!(picked(81_001, None), None);
    }

    #[test]
    fn every_wheel_phrase_is_in_order_and_may_be_said() {
        assert!(WHEEL_PHRASES.is_sorted_by(|a, b| a.0 < b.0));
        for (id, _, text) in WHEEL_PHRASES {
            assert_eq!(chat_text_fault(text), None, "phrase {id}");
        }
    }

    #[test]
    fn a_tower_stands_in_its_own_lane() {
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        // The first towers of either side: top, mid and bottom.
        let radiant = [(2_880, 11_072), (7_982, 7_984), (14_076, 2_837)];
        for ((name, number), near) in LANES.into_iter().zip(radiant) {
            assert_eq!(nearest_lane(map, Vec2::from_ints(near.0, near.1)), name);
            for towers in [map.radiant_towers, map.dire_towers] {
                let (.., at) = towers
                    .iter()
                    .find(|&&(lane, tier, _)| lane == number && tier == 1)
                    .expect("each lane has its first tower");
                assert_eq!(nearest_lane(map, *at), name);
            }
        }
    }
}
