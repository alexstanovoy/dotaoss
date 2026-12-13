//! What makes a handoff, a seat and a Hello DotaOSS's.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use dotaoss_proto::{ClientMsg, Role, SeatKey};
use radovid_client::proto::{Handoff, RulesetInfo, SeatInfo};

/// The label radovid's rulesets carry for DotaOSS.
pub const GAME: &str = "dotaoss";

/// A bit of the first byte of the `info` a DotaOSS ruleset carries (radovid hands it to clients untouched
/// and reads none of it): the ruleset is Dota's Demo Hero, one player with cheats on the whole map, which
/// a client opens from its own entry and never lists beside the games to search or sit down in. The
/// service operator sets it with the launcher's `--cheats`; later bits are appended.
pub const INFO_DEMO: u8 = 1;

/// Whether `ruleset` is DotaOSS's Demo Hero (see [`INFO_DEMO`]).
pub fn is_demo(ruleset: &RulesetInfo) -> bool {
    ruleset
        .info
        .first()
        .is_some_and(|flags| flags & INFO_DEMO != 0)
}

/// The arguments of `dotaoss_server` that make a match Dota's Demo Hero: its map, cheats on the whole map, no
/// tactical phase, and no wait for a player who never came. The one definition: the service's Demo ruleset
/// (`radovid.example.toml`, checked against it by a test) and a desktop's own game server start the demo
/// with these, each adding only where the server listens, for whom and how long it lingers.
pub fn hero_demo_server_flags() -> Vec<String> {
    [
        "--map",
        dotaoss_core::map_of(dotaoss_core::DEMO_ID).name,
        "--rules",
        dotaoss_proto::RulePreset::HeroDemo.name(),
        "--cheats",
        "--tactical-secs",
        "0",
        "--abandon-unjoined",
    ]
    .map(str::to_owned)
    .into()
}

/// The wire this build speaks, its rules folded in. A ruleset of it, or of
/// an earlier wire this build admits ([`dotaoss_core::ADMITTED_WIRES`]), is
/// played with it; the Hello names the handoff's ([`seat_hello`]).
pub fn fingerprint() -> u64 {
    dotaoss_core::WIRE_FINGERPRINT
}

/// Whether `handoff` is a match of DotaOSS's wire that this build can play.
pub fn check_handoff(handoff: &Handoff) -> std::io::Result<()> {
    if handoff.game != GAME {
        return Err(std::io::Error::other(format!(
            "the match is of the game {:?}, not {GAME:?}",
            handoff.game
        )));
    }
    if !dotaoss_core::admits_wire(handoff.game_fingerprint) {
        return Err(std::io::Error::other(format!(
            "the match speaks wire {:016x} and this client {:016x}",
            handoff.game_fingerprint,
            fingerprint()
        )));
    }
    game_link(handoff).map(|_| ())
}

/// Where a handoff's game link goes.
pub(crate) enum GameLink<'a> {
    /// A `ws://` or `wss://` URL: the service's to secure.
    WebSocket(&'a str),
    /// A plain TCP link, which carries the seat ticket in clear: to this machine only, by number.
    Tcp(SocketAddr),
}

/// The game link of `handoff`, read as [`dotaoss_client::Endpoint::parse`] reads one: anything
/// but `ws://` and `wss://` is plain TCP, with or without `tcp://`.
pub(crate) fn game_link(handoff: &Handoff) -> std::io::Result<GameLink<'_>> {
    let url = handoff.game_url.as_str();
    if url.starts_with("ws://") || url.starts_with("wss://") {
        return Ok(GameLink::WebSocket(url));
    }
    loopback_address(url.strip_prefix("tcp://").unwrap_or(url))
        .map(GameLink::Tcp)
        .ok_or_else(|| {
            std::io::Error::other(format!(
                "the match's game link {url:?} is plain TCP to another machine, which would carry \
                 the seat ticket in clear; plain TCP links are for this machine only"
            ))
        })
}

/// A `host:port` that names a loopback address by number, or `localhost` read as 127.0.0.1 so
/// that no resolver chooses where the ticket goes; the port is 1 to 65535 in decimal digits.
fn loopback_address(address: &str) -> Option<SocketAddr> {
    let (host, port) = address.rsplit_once(':')?;
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let port = port.parse::<u16>().ok().filter(|port| *port != 0)?;
    let ip: IpAddr = if host.eq_ignore_ascii_case("localhost") {
        Ipv4Addr::LOCALHOST.into()
    } else if let Some(v6) = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
    {
        v6.parse::<Ipv6Addr>().ok()?.into()
    } else {
        host.parse::<Ipv4Addr>().ok()?.into()
    };
    ip.is_loopback().then_some(SocketAddr::new(ip, port))
}

/// The caller's own seat among the handoff's.
pub(crate) fn own_seat(handoff: &Handoff) -> Option<&SeatInfo> {
    handoff.seats.iter().find(|seat| seat.slot == handoff.slot)
}

/// The seat key of the handoff: its ticket, which the game server holds too.
pub fn seat_key(handoff: &Handoff) -> SeatKey {
    SeatKey(handoff.ticket.0)
}

/// The name to announce in the game: the account's nickname in the handoff's
/// seats.
pub fn seat_name(handoff: &Handoff) -> std::io::Result<String> {
    let seat = own_seat(handoff)
        .ok_or_else(|| std::io::Error::other("the handoff lists no seat of the caller"))?;
    Ok(seat.nickname.clone())
}

/// The first message to the game server, for a client that sends its own
/// (the browser's): the handoff's ticket as the key, `role` Player or Bot to
/// sit and Spectator to watch, speaking the server's wire as the handoff names
/// it (this build's, or an earlier one it admits). The client's catalogue
/// follows it, the items it holds on that wire
/// (`dotaoss_client::catalogue_after`).
pub fn seat_hello(handoff: &Handoff, role: Role) -> std::io::Result<ClientMsg> {
    check_handoff(handoff)?;
    Ok(ClientMsg::hello_with_version(
        role,
        seat_name(handoff)?,
        Some(seat_key(handoff)),
        handoff.game_fingerprint,
        own_seat(handoff)
            .filter(|_| role == Role::Bot)
            .and_then(|seat| seat.version.clone()),
    ))
}

#[cfg(test)]
mod version_tests {
    #[test]
    fn version_names_have_the_same_bound_and_validation_on_both_wires() {
        assert_eq!(
            dotaoss_proto::MAX_VERSION_LEN,
            radovid_client::proto::MAX_VERSION_LEN
        );
        let check = |value: &str| {
            assert_eq!(
                dotaoss_proto::valid_version(value),
                radovid_client::proto::valid_version(value),
                "{value:?}"
            )
        };
        for byte in 0..=255u8 {
            check(&format!("a{}b", char::from(byte)));
        }
        for length in 0..=dotaoss_proto::MAX_VERSION_LEN + 1 {
            check(&"x".repeat(length));
        }
        for value in [" leading", "trailing ", "v1, (x:y)", "v1\u{200b}", "v1\n"] {
            check(value);
        }
    }
}

#[cfg(test)]
mod handoff_tests {
    use radovid_client::proto::{Handoff, MatchId, RulesetId, Ticket};

    pub(super) fn handoff(game_url: &str) -> Handoff {
        Handoff {
            match_id: MatchId(1),
            ruleset: RulesetId("solo_mid".to_owned()),
            rated: false,
            game: super::GAME.to_owned(),
            game_url: game_url.to_owned(),
            ticket: Ticket([3; 32]),
            slot: 0,
            team: 0,
            seats: Vec::new(),
            game_fingerprint: super::fingerprint(),
        }
    }

    /// The plain TCP address dialed is the number the handoff was checked for: `localhost` is
    /// 127.0.0.1, never a name a resolver answers for.
    #[test]
    fn a_plain_tcp_link_dials_loopback_by_number() {
        use std::net::SocketAddr;
        let address = |url: &str| match super::game_link(&handoff(url)) {
            Ok(super::GameLink::Tcp(address)) => Some(address),
            _ => None,
        };
        let at = |text: &str| text.parse::<SocketAddr>().ok();
        assert_eq!(address("tcp://LocalHost:7000"), at("127.0.0.1:7000"));
        assert_eq!(address("127.5.6.7:7001"), at("127.5.6.7:7001"));
        assert_eq!(address("tcp://[::1]:7002"), at("[::1]:7002"));
    }

    /// A plain TCP link carries the seat ticket in clear, so only one to this machine is taken;
    /// WebSocket links are the service's to secure.
    #[test]
    fn a_plain_tcp_game_link_is_taken_only_to_this_machine() {
        for url in [
            "tcp://127.0.0.1:7000",
            "127.0.0.1:7000",
            "tcp://[::1]:7000",
            "tcp://localhost:7000",
            "tcp://127.5.6.7:7000",
            "ws://10.0.0.5:7000",
            "wss://game.example.org:7000",
        ] {
            assert!(super::check_handoff(&handoff(url)).is_ok(), "{url}");
        }
        for url in [
            "tcp://10.0.0.5:6379",
            "10.0.0.5:6379",
            "tcp://192.168.1.5:7000",
            "tcp://game.example.org:7000",
            "tcp://[::ffff:127.0.0.1]:7000",
            "tcp://localhost.example.org:7000",
            "tcp://localhost",
            "tcp://localhost:+7000",
            "tcp://localhost:0",
            "tcp://127.0.0.1:0",
            "tcp://127.0.0.1:+7000",
            "tcp://localhost:70000",
            "tcp://[::ffff:7f00:1]:7000",
            "tcp://::1:7000",
            "tcp://user@127.0.0.1:7000",
            "tcp://127.0.0.1:7000/path",
        ] {
            let refused = super::check_handoff(&handoff(url)).expect_err(url);
            assert_eq!(
                refused.to_string(),
                format!(
                    "the match's game link {url:?} is plain TCP to another machine, which would carry \
                     the seat ticket in clear; plain TCP links are for this machine only"
                )
            );
        }
    }
}
