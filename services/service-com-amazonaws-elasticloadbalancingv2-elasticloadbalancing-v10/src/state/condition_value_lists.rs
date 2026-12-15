// SPDX-License-Identifier: CC0-1.0

//! The two value lists one rule-condition configuration carries, and why only one of them
//! may be filled.
//!
//! A condition configuration that matches on strings carries its values twice over, under
//! two members that are read DIFFERENTLY: `Values` holds the literals a request is compared
//! against ("the path patterns to compare against the request URL", wildcards and all) and
//! `RegexValues` holds "the regular expressions to compare against" it. A configuration
//! filling both states two readings of the one thing the condition matches on, which is a
//! request a caller has to correct rather than a rule the service could evaluate — so
//! exactly one of the two lists is filled, and a configuration carrying both is refused
//! where a rule is SET.
//!
//! Three configurations declare the pair — `HostHeaderConfig`, `PathPatternConfig` and
//! `HttpHeaderConfig`
//! (`smithy_query(query="shape",shape="HostHeaderConditionConfig,PathPatternConditionConfig,HttpHeaderConditionConfig")`)
//! — so the rule holds for each of them, named in the refusal by the member the request
//! spells the configuration under.
//!
//! The lists are read through the ONE reading of a condition's two spellings
//! ([`super::reported_condition`]), because the top-level `Values` and `RegexValues` members
//! are the ALTERNATIVE spelling of the configuration's own ("alternatively, to specify
//! multiple host names or multiple path patterns, use `HostHeaderConfig` or
//! `PathPatternConfig`"): a request that spells one list at the top level and the other
//! inside the configuration has filled both lists of that configuration just as surely as
//! one that spells both inside it.
//!
//! One reading serves every operation that sets a rule's conditions, reached from
//! [`super::check_rule_conditions`].

use crate::ops::types::RuleCondition;

/// The `RuleCondition` members that carry a configuration declaring BOTH value lists, in the
/// spelling the request writes them under — which is the spelling a refusal names, since it
/// is what the caller has to correct.
const HOST_HEADER_CONFIG: &str = "HostHeaderConfig";
const PATH_PATTERN_CONFIG: &str = "PathPatternConfig";
const HTTP_HEADER_CONFIG: &str = "HttpHeaderConfig";

/// The refusal a condition configuration filling both of its value lists earns, in Elastic
/// Load Balancing's own wording: fixed text naming the two members one of which the request
/// may fill, with the configuration's own type as its only variable part.
#[must_use]
pub fn exactly_one_condition_value_list_message(config: &str) -> String {
    format!(
        "You must provide exactly one of the following: ['Values' 'RegexValues'] for config \
         of type '{config}'"
    )
}

/// Whether a list the request carried holds anything to match on: an absent member and an
/// empty one both state no values at all ("the value for a condition can't be empty",
/// `RuleCondition`), so neither fills its half of the pair.
fn filled(values: Option<&Vec<String>>) -> bool {
    values.is_some_and(|values| !values.is_empty())
}

/// Refuse `condition` when the configuration of its field fills both of its value lists.
///
/// Judged on the condition as a READ reports it, so the top-level spelling of either list
/// counts as the configuration's own ([`super::reported_condition`]) and a field whose
/// configuration declares no `RegexValues` at all — `query-string`, `http-request-method`
/// and `source-ip` — has no pair to break.
pub fn check_condition_value_lists(condition: &RuleCondition) -> Result<(), String> {
    let reported = super::reported_condition(condition);
    let lists = match reported.field.as_deref().unwrap_or_default() {
        "host-header" => reported
            .host_header_config
            .as_ref()
            .map(|config| (HOST_HEADER_CONFIG, &config.values, &config.regex_values)),
        "path-pattern" => reported
            .path_pattern_config
            .as_ref()
            .map(|config| (PATH_PATTERN_CONFIG, &config.values, &config.regex_values)),
        "http-header" => reported
            .http_header_config
            .as_ref()
            .map(|config| (HTTP_HEADER_CONFIG, &config.values, &config.regex_values)),
        _ => None,
    };
    let Some((config, values, regex_values)) = lists else {
        return Ok(());
    };
    if filled(values.as_ref()) && filled(regex_values.as_ref()) {
        return Err(exactly_one_condition_value_list_message(config));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    //! The reading of ONE condition. What a rule request is refused for end to end is pinned
    //! in `tests/all/condition_value_list_exclusivity.rs`.

    use super::*;
    use crate::ops::types::{
        HostHeaderConditionConfig, HttpHeaderConditionConfig, PathPatternConditionConfig,
        QueryStringConditionConfig, QueryStringKeyValuePair,
    };

    /// Where one row of the table writes a list: inside the field's own configuration shape,
    /// or under the top-level member that is its alternative spelling.
    #[derive(Debug, Clone, Copy)]
    enum Spelling {
        Configured,
        TopLevel,
    }

    /// A condition on `field` carrying `values` and `regex_values`, each written where
    /// `spelling` says — an empty slice standing for a list the request did not carry.
    fn condition(
        field: &str,
        spelling: Spelling,
        values: &[&str],
        regex_values: &[&str],
    ) -> RuleCondition {
        let listed = |entries: &[&str]| -> Option<Vec<String>> {
            (!entries.is_empty())
                .then(|| entries.iter().map(|entry| (*entry).to_string()).collect())
        };
        let (configured_values, top_level_values) = match spelling {
            Spelling::Configured => (listed(values), None),
            Spelling::TopLevel => (None, listed(values)),
        };
        let mut condition = RuleCondition {
            field: Some(field.to_string()),
            values: top_level_values,
            regex_values: listed(regex_values),
            ..RuleCondition::default()
        };
        match field {
            "host-header" => {
                condition.host_header_config = Some(HostHeaderConditionConfig {
                    values: configured_values,
                    regex_values: listed(regex_values),
                });
                condition.regex_values = None;
            }
            "path-pattern" => {
                condition.path_pattern_config = Some(PathPatternConditionConfig {
                    values: configured_values,
                    regex_values: listed(regex_values),
                });
                condition.regex_values = None;
            }
            "http-header" => {
                condition.http_header_config = Some(HttpHeaderConditionConfig {
                    http_header_name: Some("x-version".to_string()),
                    values: configured_values,
                    regex_values: listed(regex_values),
                });
                condition.regex_values = None;
            }
            _ => {}
        }
        condition
    }

    /// RULE: a condition configuration fills exactly one of its two value lists, and the
    /// refusal names that configuration's own type.
    #[test]
    fn a_configuration_filling_both_value_lists_is_refused_naming_its_type() {
        // The rows span what the rule generalises over: each configuration declaring the pair
        // (including `HttpHeaderConfig`, which the recorded case did not cite), which of the
        // two lists is filled, how many values each holds, and the configuration carrying
        // neither list.
        let rows: &[(&str, RuleCondition, Option<&str>)] = &[
            (
                "a path pattern with literals alone",
                condition("path-pattern", Spelling::Configured, &["/a"], &[]),
                None,
            ),
            (
                "a path pattern with expressions alone",
                condition("path-pattern", Spelling::Configured, &[], &["^/a$"]),
                None,
            ),
            (
                "a path pattern with both lists",
                condition("path-pattern", Spelling::Configured, &["/a"], &["^/a$"]),
                Some(PATH_PATTERN_CONFIG),
            ),
            (
                "a path pattern with several of each",
                condition(
                    "path-pattern",
                    Spelling::Configured,
                    &["/a", "/b"],
                    &["^/a$", "^/b$"],
                ),
                Some(PATH_PATTERN_CONFIG),
            ),
            (
                "a host header with both lists",
                condition(
                    "host-header",
                    Spelling::Configured,
                    &["shop.example.com"],
                    &[r"^shop\.example\.com$"],
                ),
                Some(HOST_HEADER_CONFIG),
            ),
            (
                "an http header with both lists",
                condition("http-header", Spelling::Configured, &["v1"], &["^v[0-9]+$"]),
                Some(HTTP_HEADER_CONFIG),
            ),
            (
                "a host header with literals at the top level and expressions configured",
                condition(
                    "host-header",
                    Spelling::TopLevel,
                    &["shop.example.com"],
                    &[r"^shop\.example\.com$"],
                ),
                Some(HOST_HEADER_CONFIG),
            ),
            (
                "a path pattern carrying neither list",
                condition("path-pattern", Spelling::Configured, &[], &[]),
                None,
            ),
            (
                "a query string, whose configuration declares no expressions",
                RuleCondition {
                    field: Some("query-string".to_string()),
                    query_string_config: Some(QueryStringConditionConfig {
                        values: Some(vec![QueryStringKeyValuePair {
                            key: Some("page".to_string()),
                            value: Some("1".to_string()),
                        }]),
                    }),
                    ..RuleCondition::default()
                },
                None,
            ),
        ];
        for (case, condition, expected) in rows {
            let answer = check_condition_value_lists(condition);
            let refusal = answer.as_ref().err().cloned();
            assert_eq!(
                refusal,
                expected.map(exactly_one_condition_value_list_message),
                "case {case:?}: expected the refusal for {expected:?}, got {answer:?}"
            );
        }
    }
}
