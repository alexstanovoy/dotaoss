//! Generated replay policy must execute exactly the reviewed source rows.
use dotaoss_core::{UNIT_FACING_CLASSES, UNIT_FACING_SHA256, UNIT_FACING_SOURCE};
use sha2::{Digest, Sha256};

#[test]
fn generated_facing_policy_matches_the_canonical_replay_evidence() {
    assert_eq!(
        Sha256::digest(UNIT_FACING_SOURCE.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>(),
        UNIT_FACING_SHA256
    );
    let rows: Vec<_> = UNIT_FACING_SOURCE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .collect();
    assert_eq!(rows.len(), UNIT_FACING_CLASSES.len());
    for (source, policy) in rows.into_iter().zip(UNIT_FACING_CLASSES) {
        let fields: Vec<_> = source.split('\t').collect();
        assert_eq!(fields[0], format!("{:?}", policy.class));
        assert_eq!(fields[1], format!("{:?}", policy.kind));
        assert_eq!(fields[2], policy.kind_default.to_string());
        assert_eq!(fields[3], policy.native_class);
        assert_eq!(fields[4], policy.base_class);
        assert_eq!(fields[5], policy.map_class.unwrap_or("-"));
        assert_eq!(fields[6], policy.turns_to_target.to_string());
        assert_eq!(fields[7], policy.attack_requires_facing.to_string());
        assert_eq!(fields[8], policy.evidence);
    }
}
