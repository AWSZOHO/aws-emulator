// SPDX-License-Identifier: CC0-1.0

//! How long the name a configuration option setting is set ON may be.
//!
//! `ConfigurationOptionSetting$ResourceName` is "a unique resource name for the
//! option setting. Use it for a time-based scaling configuration option", so the
//! value names ONE time-based scaling action of the environment's Auto Scaling
//! group ([`super::NAMESPACE_SCHEDULED_ACTION`]). The service accepts such a name
//! up to [`MAX_SCHEDULED_ACTION_NAME`] characters long — one BELOW the member's
//! modelled `@length` maximum of 256 — and refuses a request that writes a longer
//! one with `InvalidParameterValue`, naming the action the request named.
//!
//! The limit is a statement about the REQUEST, so every operation that WRITES
//! option settings asks it of the list the caller sent, before anything the
//! request names is resolved, and reads the verdict from here: a name no
//! configuration may hold cannot be accepted by one operation and refused by
//! another.
//!
//! The settings a configuration INHERITS are not asked again — each of them was
//! held to this limit by the request that wrote it — and a name this service
//! stamps on a setting of its own ([`super::setting_stack_resource`]) is a stack
//! resource's logical id, bounded by [`super::MAX_STACK_RESOURCE_NAME`].

use super::*;

/// How long the name of a time-based scaling action may be, in characters.
///
/// OBSERVED: the limit the service states when it refuses a longer one
/// ("exceeds maximum allowed length of 255"). It is one below the 256 the model
/// declares for `ResourceName`, so a name of exactly 256 characters is one the
/// boundary validator admits and the service itself does not.
pub const MAX_SCHEDULED_ACTION_NAME: usize = 255;

/// The sentence a request writing a time-based scaling action name longer than
/// [`MAX_SCHEDULED_ACTION_NAME`] is refused with: fixed text around the name the
/// request sent, echoed as it wrote it, and the limit it exceeded.
pub fn scheduled_action_name_too_long_message(resource_name: &str) -> String {
    format!(
        "The scheduled action name {resource_name} exceeds maximum allowed length of \
         {MAX_SCHEDULED_ACTION_NAME}."
    )
}

/// Why the option settings `settings` a request WRITES cannot be accepted — the
/// sentence it is refused with, `InvalidParameterValue` — and `None` where every
/// name they are set on is one the service accepts.
///
/// The settings are read in the order the request listed them and the FIRST
/// name past the limit is the one reported, so a caller is told about the member
/// it sent first rather than about whichever one a reordering happened to put
/// last. A setting carrying no `ResourceName` names no action and so has no name
/// to be held to the limit.
pub fn over_long_scheduled_action_name_refusal(
    settings: &[ConfigurationOptionSetting],
) -> Option<String> {
    settings
        .iter()
        .filter_map(|setting| setting.resource_name.as_deref())
        .find(|resource_name| resource_name.chars().count() > MAX_SCHEDULED_ACTION_NAME)
        .map(scheduled_action_name_too_long_message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A setting on the time-based scaling action named `resource_name`.
    fn scheduled(resource_name: Option<&str>) -> ConfigurationOptionSetting {
        ConfigurationOptionSetting {
            namespace: Some(NAMESPACE_SCHEDULED_ACTION.to_string()),
            option_name: Some("MinSize".to_string()),
            value: Some("1".to_string()),
            resource_name: resource_name.map(str::to_string),
        }
    }

    /// The limit is on the NAME's characters, at the bound, one past it, and for
    /// a name whose characters are not one byte each.
    #[test]
    fn the_scheduled_action_name_limit_is_read_in_characters() {
        let at_bound = "a".repeat(MAX_SCHEDULED_ACTION_NAME);
        let past_bound = "a".repeat(MAX_SCHEDULED_ACTION_NAME + 1);
        // 255 characters of three bytes each: inside the limit, past it in bytes.
        let wide_at_bound = "\u{4e16}".repeat(MAX_SCHEDULED_ACTION_NAME);
        let wide_past_bound = "\u{4e16}".repeat(MAX_SCHEDULED_ACTION_NAME + 1);
        let cases: [(&str, Option<&str>, Option<String>); 5] = [
            ("no resource name", None, None),
            ("at the bound", Some(at_bound.as_str()), None),
            (
                "one past the bound",
                Some(past_bound.as_str()),
                Some(scheduled_action_name_too_long_message(&past_bound)),
            ),
            ("wide characters at the bound", Some(wide_at_bound.as_str()), None),
            (
                "wide characters past the bound",
                Some(wide_past_bound.as_str()),
                Some(scheduled_action_name_too_long_message(&wide_past_bound)),
            ),
        ];
        for (case, resource_name, expected) in cases {
            let actual = over_long_scheduled_action_name_refusal(&[scheduled(resource_name)]);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The first offending setting in the request's own order is the one
    /// reported, whatever position it holds in the list.
    #[test]
    fn the_first_over_long_name_the_request_sent_is_the_one_reported() {
        let first = format!("first-{}", "x".repeat(MAX_SCHEDULED_ACTION_NAME));
        let second = format!("second-{}", "y".repeat(MAX_SCHEDULED_ACTION_NAME));
        let settings = [
            scheduled(None),
            scheduled(Some("short")),
            scheduled(Some(first.as_str())),
            scheduled(Some(second.as_str())),
        ];
        let actual = over_long_scheduled_action_name_refusal(&settings);
        let expected = Some(scheduled_action_name_too_long_message(&first));
        assert_eq!(
            actual, expected,
            "case \"two over-long names\": expected {expected:?}, got {actual:?}"
        );
    }
}
