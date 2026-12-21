use crate::support;

use dotaoss_lua::{Limits, MathMode, ScriptKind};

// The platform libm (glibc 2.43) gives 2.7382252731070227 here; the portable algorithms give the same bits on every
// host, so a replay re-fed elsewhere sees the same orders.
const EXPONENT_SCRIPT: &[u8] = br#"
    function Think()
        error(string.format("%.17g", math.exp(1.0073099999999999)), 0)
    end
"#;
const PORTABLE_EXPONENT: &str = "2.7382252731070231";

fn script_exponent(limits: Limits) -> String {
    let (_, sessions) = support::local(&[dotaoss_proto::Team::Radiant, dotaoss_proto::Team::Dire]);
    let mut lua = support::sf_slots_team(dotaoss_proto::Team::Radiant, &[0], limits);
    lua.add_script(
        dotaoss_proto::SlotId::of::<0>(),
        ScriptKind::Takeover,
        "exponent",
        EXPONENT_SCRIPT,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    let [failure] = turn.failures.as_slice() else {
        panic!("expected exactly one failure, got {:?}", turn.failures);
    };
    match &failure.error {
        luagee::Error::Runtime { message, .. } => message.clone(),
        other => panic!("expected the script's own error, got {other:?}"),
    }
}

#[test]
fn script_math_is_bit_identical_under_the_script_limits() {
    assert_eq!(
        script_exponent(dotaoss_lua::SCRIPT_LIMITS),
        PORTABLE_EXPONENT
    );
}

#[test]
fn script_math_stays_deterministic_when_the_embedder_passes_native_math_limits() {
    let native = Limits::DEFAULT.with_math_mode(MathMode::Native);
    assert_eq!(script_exponent(native), PORTABLE_EXPONENT);
}

#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
#[test]
fn native_configuration_with_platform_math_is_refused_at_setup() {
    use dotaoss_lua::native::{NativeConfig, NativeError, NativeTeam};
    let mut config = NativeConfig::new(
        dotaoss_proto::Team::Radiant,
        vec![dotaoss_lua::BotSeat {
            slot: dotaoss_proto::SlotId::of::<0>(),
            hero: dotaoss_proto::HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    );
    config.limits = config.limits.with_math_mode(MathMode::Native);
    match NativeTeam::new(config, dotaoss_lua::ModuleBank::new(Limits::DEFAULT)) {
        Err(NativeError::Setup(message)) => assert_eq!(
            message,
            "native limits may only reduce the script host limits"
        ),
        Err(other) => panic!("expected a setup error, got {other:?}"),
        Ok(_) => panic!("platform math was accepted"),
    }
}
