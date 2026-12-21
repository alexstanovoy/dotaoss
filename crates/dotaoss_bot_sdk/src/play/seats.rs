//! Shared `DOTAOSS_SEATS` reservation parsing and diagnostic formatting for bot runners.
//!
//! Grammar matches `dotaoss_server`'s reservation parser identically:
//! `key_hex:team:name[:kind[:v=HEX]]` or `key_hex:name` (comma separated), where `team` is
//! `0` (Radiant) or `1` (Dire) and `kind` is `bot` or `human`. Names may contain colons.

use dotaoss_core::rules;
use dotaoss_proto::{Role, SeatKey, SlotId, Team, limits::MAX_SEATS};

pub const SEATS_ENV_VAR: &str = "DOTAOSS_SEATS";
pub const MAX_SEATS_ENV_BYTES: usize = 4096;
const MAX_TEAM_SEATS: usize = MAX_SEATS / 2;

/// Escapes control characters so script or server diagnostics never inject raw terminal escapes.
pub fn escape_diagnostic(error: &dyn std::error::Error) -> String {
    error.to_string().escape_debug().to_string()
}

/// One parsed entry from `DOTAOSS_SEATS`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatReservation {
    pub slot: SlotId,
    pub team: Team,
    pub name: String,
    pub kind: Option<Role>,
    pub key: SeatKey,
}

/// A resolved bot credential ready to dial and join a seat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCredential {
    pub slot: Option<SlotId>,
    pub team: Team,
    pub name: String,
    pub key: Option<SeatKey>,
}

/// Parses every entry in a `DOTAOSS_SEATS` string using the exact server reservation grammar.
pub fn parse_reservations(text: &str) -> Result<Vec<SeatReservation>, String> {
    if text.len() > MAX_SEATS_ENV_BYTES {
        return Err("DOTAOSS_SEATS exceeds maximum length".to_owned());
    }
    if text.is_empty() {
        return Err("DOTAOSS_SEATS must not be empty".to_owned());
    }
    let mut out = Vec::new();
    for (slot, entry) in text.split(',').enumerate() {
        if slot >= MAX_SEATS {
            return Err("too many seat credentials".to_owned());
        }
        out.push(parse_reservation(slot, entry)?);
    }
    Ok(out)
}

/// Selects bot credentials from a `DOTAOSS_SEATS` value, resolving the target team once.
///
/// - When `requested_slots` is `Some`, every requested slot must exist in `DOTAOSS_SEATS`, must
///   allow bots (`kind != Some(Role::Player)`), and all requested slots must belong to one side
///   (matching `team` if explicitly supplied, otherwise inferring the side from the reservations).
/// - When `requested_slots` is `None`, selects all bot-admissible reservations on
///   `team.unwrap_or(Team::Radiant)`.
pub fn select_bot_credentials(
    text: &str,
    team: Option<Team>,
    requested_slots: Option<&[SlotId]>,
) -> Result<(Team, Vec<BotCredential>), String> {
    let reservations = parse_reservations(text)?;
    let mut resolved_team = team;
    let mut matched = Vec::new();

    if let Some(wanted) = requested_slots {
        if wanted.is_empty() || wanted.len() > MAX_TEAM_SEATS {
            return Err("at most 5 bot seats per team are supported".to_owned());
        }
        for &slot in wanted {
            let Some(seat) = reservations.iter().find(|seat| seat.slot == slot) else {
                return Err(format!(
                    "requested seat {} not found in {SEATS_ENV_VAR}",
                    slot.index()
                ));
            };
            if seat.kind == Some(Role::Player) {
                return Err(format!("requested seat {} is not a bot seat", slot.index()));
            }
            match resolved_team {
                Some(expected) if seat.team != expected => {
                    return Err(format!(
                        "requested seat {} is not on the selected team",
                        slot.index()
                    ));
                }
                None => resolved_team = Some(seat.team),
                Some(_) => {}
            }
            matched.push(BotCredential {
                slot: Some(seat.slot),
                team: seat.team,
                name: seat.name.clone(),
                key: Some(seat.key),
            });
        }
        matched.sort_unstable_by_key(|cred| cred.slot.map_or(u8::MAX, |s| s.index()));
    } else {
        let side = resolved_team.unwrap_or(Team::Radiant);
        resolved_team = Some(side);
        for seat in reservations {
            if seat.team != side || seat.kind == Some(Role::Player) {
                continue;
            }
            matched.push(BotCredential {
                slot: Some(seat.slot),
                team: seat.team,
                name: seat.name,
                key: Some(seat.key),
            });
        }
    }

    if matched.is_empty() {
        return Err("no bot credentials for the selected team".to_owned());
    }
    if matched.len() > MAX_TEAM_SEATS {
        return Err("at most 5 bot seats per team are supported".to_owned());
    }
    let side = resolved_team.unwrap_or(Team::Radiant);
    Ok((side, matched))
}

fn parse_reservation(slot: usize, entry: &str) -> Result<SeatReservation, String> {
    let (key_hex, rest) = entry
        .split_once(':')
        .ok_or("a seat reservation reads key_hex:team:name or key_hex:name")?;
    let (team, name) = match rest.split_once(':') {
        Some(("0", name)) => (Some(Team::Radiant), name),
        Some(("1", name)) => (Some(Team::Dire), name),
        _ => (None, rest),
    };
    let (has_version, identity) = if team.is_some() {
        strip_reservation_version(name)?
    } else {
        (false, name)
    };
    let (kind, name) = match identity.rsplit_once(':') {
        Some((name, "bot")) if team.is_some() => (Some(Role::Bot), name),
        Some((name, "human")) if team.is_some() => (Some(Role::Player), name),
        _ => (None, identity),
    };
    if has_version && kind.is_none() {
        return Err("a version field needs an explicit reservation kind".to_owned());
    }
    let team = team.unwrap_or(if slot.is_multiple_of(2) {
        Team::Radiant
    } else {
        Team::Dire
    });
    if let Some(fault) = dotaoss_core::name_fault(name) {
        return Err(format!(
            "a seat name takes 1 to {} bytes of text without control, bidi or invisible characters ({fault:?})",
            rules::MAX_ANNOUNCED_NAME_BYTES
        ));
    }
    let key = SeatKey::from_hex(key_hex).ok_or("a seat key must be 64 hex digits")?;
    Ok(SeatReservation {
        slot: SlotId::new(slot as u8).ok_or("seat slot out of range")?,
        team,
        name: name.to_owned(),
        kind,
        key,
    })
}

fn strip_reservation_version(fields: &str) -> Result<(bool, &str), String> {
    let Some((rest, encoded)) = fields.rsplit_once(":v=") else {
        return Ok((false, fields));
    };
    if !matches!(rest.rsplit_once(':'), Some((_, "bot" | "human"))) {
        return Ok((false, fields));
    }
    if encoded == "-" {
        return Ok((false, rest));
    }
    if encoded.len() > dotaoss_proto::MAX_VERSION_LEN * 2 || !encoded.len().is_multiple_of(2) {
        return Err("invalid reserved version".to_owned());
    }
    let bytes: Result<Vec<u8>, _> = encoded
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let pair = std::str::from_utf8(pair).map_err(|_| "invalid reserved version")?;
            u8::from_str_radix(pair, 16).map_err(|_| "invalid reserved version")
        })
        .collect();
    let version = String::from_utf8(bytes?).map_err(|_| "invalid reserved version")?;
    if !dotaoss_proto::valid_version(&version) {
        return Err("invalid reserved version".to_owned());
    }
    Ok((true, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(byte: u8) -> String {
        format!("{byte:02x}").repeat(32)
    }

    #[test]
    fn matches_server_grammar_for_colons_versions_and_shorthand_names() {
        let k0 = key(0x11);
        let k1 = key(0x22);
        let k2 = key(0x33);
        let k3 = key(0x44);
        let k4 = key(0x55);
        // Hex for "v1" is "7631".
        let env = format!(
            "{k0}:0:my:name,{k1}:0:my:name:bot,{k2}:1:tag:bot:v=7631,{k3}:foo:bar,{k4}:0:hum:an:human:v=-"
        );
        let parsed = parse_reservations(&env).expect("valid server reservations");
        assert_eq!(parsed.len(), 5);

        assert_eq!(parsed[0].team, Team::Radiant);
        assert_eq!(parsed[0].name, "my:name");
        assert_eq!(parsed[0].kind, None);

        assert_eq!(parsed[1].team, Team::Radiant);
        assert_eq!(parsed[1].name, "my:name");
        assert_eq!(parsed[1].kind, Some(Role::Bot));

        assert_eq!(parsed[2].team, Team::Dire);
        assert_eq!(parsed[2].name, "tag");
        assert_eq!(parsed[2].kind, Some(Role::Bot));

        // Slot 3 has odd parity -> Dire, name preserves "foo:bar".
        assert_eq!(parsed[3].team, Team::Dire);
        assert_eq!(parsed[3].name, "foo:bar");
        assert_eq!(parsed[3].kind, None);

        assert_eq!(parsed[4].team, Team::Radiant);
        assert_eq!(parsed[4].name, "hum:an");
        assert_eq!(parsed[4].kind, Some(Role::Player));
    }

    #[test]
    fn resolves_team_once_including_non_parity_and_inferred_dire_slots() {
        let k0 = key(0x01);
        let k1 = key(0x02);
        let k2 = key(0x03);
        // Slot 0 reserved as Dire (non-parity); slot 1 reserved as Radiant.
        let env = format!("{k0}:1:dire0:bot,{k1}:0:rad1:bot,{k2}:1:dire2:bot");
        let (team, creds) =
            select_bot_credentials(&env, None, Some(&[SlotId::of::<0>(), SlotId::of::<2>()]))
                .expect("inferred dire team");
        assert_eq!(team, Team::Dire);
        assert_eq!(creds.len(), 2);
        assert_eq!(creds[0].slot, Some(SlotId::of::<0>()));
        assert_eq!(creds[1].slot, Some(SlotId::of::<2>()));

        let (side, one) = select_bot_credentials(&env, None, Some(&[SlotId::of::<1>()]))
            .expect("inferred radiant");
        assert_eq!(side, Team::Radiant);
        assert_eq!(one.len(), 1);

        // Mixing sides in one requested slot list is rejected.
        assert!(
            select_bot_credentials(&env, None, Some(&[SlotId::of::<0>(), SlotId::of::<1>()]))
                .is_err()
        );
    }

    #[test]
    fn invalid_key_and_name_errors_never_leak_secret_material() {
        let secret = "deadbeef_not_hex_secret_material_0123456789";
        let err = parse_reservations(&format!("{secret}:0:bot:bot")).expect_err("bad key");
        assert!(!err.contains(secret));
        let k0 = key(0xaa);
        assert!(parse_reservations(&format!("{k0}:0:bad\x1bname:bot")).is_err());
        let long_name = "x".repeat(rules::MAX_ANNOUNCED_NAME_BYTES + 1);
        assert!(parse_reservations(&format!("{k0}:0:{long_name}:bot")).is_err());
    }
}
