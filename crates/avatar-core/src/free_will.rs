pub const MIN_SELF_WAKE_INTERVAL_SECS: u64 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakePolicy {
    Never,
    At(u64),
    MissingOrInvalid,
}

pub fn parse_wake_policy(raw: &str) -> WakePolicy {
    let value = raw.trim();
    if value.is_empty() {
        return WakePolicy::MissingOrInvalid;
    }
    if value.eq_ignore_ascii_case("never") {
        return WakePolicy::Never;
    }
    value
        .parse::<u64>()
        .map(WakePolicy::At)
        .unwrap_or(WakePolicy::MissingOrInvalid)
}

pub fn alarm_due(raw: &str, now_unix: u64) -> bool {
    match parse_wake_policy(raw) {
        WakePolicy::At(at) => at <= now_unix,
        WakePolicy::Never | WakePolicy::MissingOrInvalid => false,
    }
}

pub fn alarm_allowed(
    free_will_enabled: bool,
    raw_policy: &str,
    now_unix: u64,
    last_wake_unix: u64,
) -> bool {
    free_will_enabled
        && alarm_due(raw_policy, now_unix)
        && now_unix.saturating_sub(last_wake_unix) >= MIN_SELF_WAKE_INTERVAL_SECS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_policy_values() {
        assert_eq!(parse_wake_policy("never"), WakePolicy::Never);
        assert_eq!(parse_wake_policy("42"), WakePolicy::At(42));
        assert_eq!(parse_wake_policy(""), WakePolicy::MissingOrInvalid);
        assert_eq!(parse_wake_policy("tomorrow"), WakePolicy::MissingOrInvalid);
    }

    #[test]
    fn due_alarm_requires_timestamp_in_past_or_present() {
        assert!(alarm_due("100", 100));
        assert!(alarm_due("99", 100));
        assert!(!alarm_due("101", 100));
        assert!(!alarm_due("never", 100));
    }

    #[test]
    fn free_will_toggle_and_interval_gate_alarm() {
        assert!(alarm_allowed(true, "100", 500, 0));
        assert!(!alarm_allowed(false, "100", 500, 0));
        assert!(!alarm_allowed(true, "100", 500, 400));
    }
}
