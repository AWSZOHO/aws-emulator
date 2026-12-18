// SPDX-License-Identifier: CC0-1.0

//! Whether a request MEETS the conditions of a custom domain name's routing rule: the base
//! path it arrived under and the header fields it carries.
//!
//! A custom domain name is ONE resource of the account, reached through two control planes,
//! and a `RoutingRule` written against it "conditions" which api stage answers a request made
//! on it — "conditions can contain up to two matchHeaders conditions and one matchBasePaths
//! conditions. API Gateway evaluates header conditions and base path conditions together. You
//! can only use AND between header and base path conditions"
//! (`CreateRoutingRule$Conditions`). The two front doors that read those conditions are in
//! different crates — this service's own REST custom domain name front door
//! ([`super::custom_domain_arrival`]) and the second control plane's, which models the
//! rule operations — so the MATCHING itself is stated once, here, and driven by both: a rule
//! cannot hold at one of the account's addresses and not at the other.
//!
//! What each front door keeps for itself is what its own model words differently: which
//! statements its `RoutingMode` enum admits, and how the selected stage composes the path the
//! api is invoked with. What a condition MEANS is the same on both.
//!
//! Everything here is a PURE reading of a request plus a stored rule: nothing touches state or
//! the clock.
//!
//! What ONE request costs is bounded by what the WRITE admits rather than by the request: a
//! domain name holds a bounded number of rules, each rule carries at most the three conditions
//! its write admits, each condition matches on a bounded number of values of bounded length, a
//! base path is compared in time linear in its own length, and a header glob is translated at
//! most once per request per condition entry — not once per value the client sent — and run
//! under the explicit budgets [`COMPILED_GLOB_LIMIT`] and [`GLOB_DFA_LIMIT`], so neither the
//! fields a client repeats nor the pattern a caller stored can make a request expensive.

/// The request header fields a `matchHeaders` condition is read from.
///
/// Stated as a trait because the request shapes the seams that ask are handed carry their
/// fields in different types — `http::HeaderMap` on a core-owned socket and in a service's
/// `can_handle`, the runtime API's own `Headers` on the serving seams, and a parsed head
/// elsewhere — and the matching below has to be the SAME reading for all of them.
///
/// `Send + Sync`, because an addressing carrying one of these readings is held across the
/// awaits a data plane's serving makes.
pub trait MatchedHeaders: ::std::fmt::Debug + Send + Sync {
    /// Every value the request carries for the field `name`, in the order it sent them. A
    /// field name is compared case-insensitively, as HTTP defines it (RFC 9110 §5.1).
    fn values(&self, name: &str) -> Vec<&str>;
}

impl MatchedHeaders for ::http::HeaderMap {
    fn values(&self, name: &str) -> Vec<&str> {
        let Ok(name) = ::http::header::HeaderName::try_from(name) else {
            return Vec::new();
        };
        self.get_all(&name)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .collect()
    }
}

impl MatchedHeaders for ::aws_smithy_runtime_api::http::Headers {
    fn values(&self, name: &str) -> Vec<&str> {
        self.get_all(name).collect()
    }
}

/// The third shape: the header FIELD LINES of a request head a service parsed off a socket
/// itself, as the occurrence-level map of a field's name to every value it carried, in the
/// order the request sent them. A field the client repeated is one entry per line it sent, so
/// this reading sees every value a condition is matched against.
impl MatchedHeaders for ::std::collections::BTreeMap<String, Vec<String>> {
    fn values(&self, name: &str) -> Vec<&str> {
        self.iter()
            .filter(|(field, _)| field.eq_ignore_ascii_case(name))
            .flat_map(|(_, values)| values.iter().map(String::as_str))
            .collect()
    }
}

/// One entry of a `matchHeaders` condition: the field the entry names and the glob its value
/// is matched against (`RoutingRuleMatchHeaderValue`).
#[derive(Debug, Clone, Copy)]
pub struct HeaderGlob<'a> {
    pub header: &'a str,
    pub value_glob: &'a str,
}

/// One condition of a rule as the matching reads it: exactly one of the two alternatives a
/// condition offers, borrowed out of whichever record form the asking plane stores.
#[derive(Debug, Default)]
pub struct MatchedCondition<'a> {
    /// The base paths of `matchBasePaths`, if this is a base-path condition.
    pub match_base_paths: Option<Vec<&'a str>>,
    /// The entries of `matchHeaders`, if this is a header condition.
    pub match_headers: Option<Vec<HeaderGlob<'a>>>,
}

/// Whether EVERY condition of a rule holds for the request `requested` (its path with no
/// leading separator) carrying `headers`, and — when one of them matched a base path — what
/// the request carries under that base path.
///
/// `Some(None)` is a rule that matched with no base-path condition at all; `None` is a rule
/// that does not match. The conditions are ANDed, which is the one combination the service
/// admits: "API Gateway evaluates header conditions and base path conditions together. You
/// can only use AND between header and base path conditions"
/// (`CreateRoutingRule$Conditions`).
pub fn matched_conditions<'p>(
    conditions: &[MatchedCondition<'_>],
    requested: &'p str,
    headers: &dyn MatchedHeaders,
) -> Option<Option<&'p str>> {
    let mut under_base_path = None;
    for condition in conditions {
        if let Some(base_paths) = &condition.match_base_paths {
            under_base_path = Some(matched_base_path(base_paths, requested)?);
        }
        if let Some(match_headers) = &condition.match_headers {
            if !matched_header(match_headers, headers) {
                return None;
            }
        }
    }
    Some(under_base_path)
}

/// What the request carries under the base path of `any_of` that it begins with, or `None`
/// when it begins with none of them.
///
/// "The string of the case sensitive base path to be matched"
/// (`RoutingRuleMatchBasePaths$AnyOf`): a base path is made of path segments rather than of
/// characters, so it matches on a segment boundary — a request for `/widgets/42` is under the
/// base path `widgets`, and one for `/widgetsmith` is not — and the comparison is exact, with
/// no case folding. The LONGEST of several matching values is the one the request is under,
/// since it is the most specific statement of the base path the request carried.
pub fn matched_base_path<'p>(any_of: &[&str], requested: &'p str) -> Option<&'p str> {
    let mut best: Option<(usize, &'p str)> = None;
    for candidate in any_of {
        let base = candidate.trim_matches('/');
        let under = match base.is_empty() {
            // An empty value is the root of the domain name: every path is under it.
            true => Some(requested),
            false => requested
                .strip_prefix(base)
                .and_then(|rest| match rest.strip_prefix('/') {
                    Some(under) => Some(under),
                    // The path IS the base path, with nothing under it.
                    None if rest.is_empty() => Some(rest),
                    // A longer segment that merely starts with the base path is a different
                    // path.
                    None => None,
                }),
        };
        let Some(under) = under else { continue };
        if best.is_none_or(|(held, _)| held < base.len()) {
            best = Some((base.len(), under));
        }
    }
    best.map(|(_length, under)| under)
}

/// Whether the request carries a header ANY entry of `any_of` names with a value that entry's
/// glob matches.
///
/// "The header name and header value glob to be matched. The matchHeaders condition is
/// matched if any of the header name and header value globs are matched"
/// (`RoutingRuleMatchHeaders$AnyOf`), so one entry holding is the condition holding. A field
/// the request repeats holds when ANY of its values matches, which is the same reading as a
/// single field value carrying them in a list (RFC 9110 §5.3).
///
/// An entry's glob is translated at most ONCE per request — after the field it names is found
/// in the request, and then tried against every value that field carries — so neither the
/// values a client repeats nor the fields it sends can multiply the translation.
pub fn matched_header(any_of: &[HeaderGlob<'_>], headers: &dyn MatchedHeaders) -> bool {
    any_of.iter().any(|candidate| {
        let values = headers.values(candidate.header);
        if values.is_empty() {
            return false;
        }
        let Some(matcher) = compiled_glob(candidate.value_glob) else {
            // A glob neither the grammar nor the budgets below admit selects nothing, the
            // same answer this tree's other caller-stored patterns give for a pattern that
            // cannot be evaluated: a condition that cannot be evaluated does not hold.
            return false;
        };
        values
            .iter()
            .any(|value| matcher.is_match(value.as_bytes()))
    })
}

/// The glob `pattern` as the expression a field value is matched by, compiled under the
/// budgets below, or `None` for a pattern the grammar or those budgets refuse.
///
/// `RoutingRuleMatchHeaderValue$ValueGlob` is a GLOB over the field's value, so it is read by
/// the maintained glob matcher this tree already matches caller-written globs with rather than
/// by a comparison written here, and it is RUN by the same regular-expression engine under
/// explicit budgets, which is what keeps a stored pattern from deciding what a request costs.
/// A field value is matched as BYTES because that is the alphabet a glob's expression is
/// written over.
fn compiled_glob(pattern: &str) -> Option<::regex::bytes::Regex> {
    let glob = ::globset::GlobBuilder::new(pattern)
        // A header value is not a path: `*` stands for any run of characters in it, separator
        // or not.
        .literal_separator(false)
        .build()
        .ok()?;
    ::regex::bytes::RegexBuilder::new(glob.regex())
        .size_limit(COMPILED_GLOB_LIMIT)
        .dfa_size_limit(GLOB_DFA_LIMIT)
        .build()
        .ok()
}

/// The compiled-program budget one caller-STORED header glob may take, so a glob inside the
/// length its write admits still cannot compile into an arbitrarily large automaton.
const COMPILED_GLOB_LIMIT: usize = 64 * 1024;

/// See [`COMPILED_GLOB_LIMIT`]: the budget for the lazy DFA a match runs through.
const GLOB_DFA_LIMIT: usize = 64 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    /// The fields a row sends.
    fn headers(sent: &[(&str, &str)]) -> ::http::HeaderMap {
        let mut headers = ::http::HeaderMap::new();
        for (name, value) in sent {
            headers.append(
                ::http::header::HeaderName::try_from(*name).expect("the row's field name is one"),
                ::http::HeaderValue::from_str(value).expect("the row's field value is one"),
            );
        }
        headers
    }

    /// A header condition over `any_of`.
    fn header_condition<'a>(any_of: &'a [(&'a str, &'a str)]) -> MatchedCondition<'a> {
        MatchedCondition {
            match_base_paths: None,
            match_headers: Some(
                any_of
                    .iter()
                    .map(|(header, value_glob)| HeaderGlob {
                        header,
                        value_glob,
                    })
                    .collect(),
            ),
        }
    }

    /// A base-path condition over `any_of`.
    fn base_path_condition<'a>(any_of: &'a [&'a str]) -> MatchedCondition<'a> {
        MatchedCondition {
            match_base_paths: Some(any_of.to_vec()),
            match_headers: None,
        }
    }

    /// RULE: a base-path condition holds for a path that begins with any of its values on a
    /// segment boundary, and answers what the request carries under the LONGEST such value.
    #[test]
    fn a_base_path_condition_matches_on_a_segment_boundary() {
        // The rows span what the rule generalises over: the base path with a path under it,
        // with nothing under it, a multi-segment base path, a segment that merely starts with
        // the base path, another case of it, a path the condition does not name, the longer of
        // two matching values, and the empty value that stands for the root.
        let cases: &[(&str, &[&str], &str, Option<&str>)] = &[
            ("a path under the base path", &["widgets"], "widgets/42", Some("42")),
            ("the base path itself", &["widgets"], "widgets", Some("")),
            ("a two-segment base path", &["widgets/eu"], "widgets/eu/42", Some("42")),
            ("a segment that merely starts with it", &["widgets"], "widgetsmith", None),
            ("another case of the base path", &["widgets"], "Widgets", None),
            ("a path the condition does not name", &["widgets"], "gadgets", None),
            (
                "the longer of two matching values",
                &["widgets", "widgets/eu"],
                "widgets/eu/42",
                Some("42"),
            ),
            ("the empty value, which is the root", &[""], "anything/at/all", Some("anything/at/all")),
        ];
        for (case, any_of, requested, expected) in cases {
            let actual = matched_base_path(any_of, requested);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// One row of the header table: the entries a header condition names, the fields the
    /// request sends, and whether the condition holds.
    struct HeaderCase {
        case: &'static str,
        any_of: &'static [(&'static str, &'static str)],
        sent: &'static [(&'static str, &'static str)],
        holds: bool,
    }

    /// RULE: a header condition holds when any of its entries names a field the request
    /// carries whose value that entry's glob matches — the field NAME compared
    /// case-insensitively and the VALUE glob case-sensitively.
    #[test]
    fn a_header_condition_matches_any_of_its_globs() {
        // The rows span what the rule generalises over: an exact value, another case of the
        // field name and of its value, a trailing wildcard, a leading wildcard, a
        // single-character wildcard, a field the request does not carry, a second entry
        // matching where the first does not, one value of a repeated field, and a glob the
        // grammar refuses.
        let cases = [
            HeaderCase {
                case: "an exact value",
                any_of: &[("x-tier", "gold")],
                sent: &[("x-tier", "gold")],
                holds: true,
            },
            HeaderCase {
                case: "another case of the field name",
                any_of: &[("X-Tier", "gold")],
                sent: &[("x-tier", "gold")],
                holds: true,
            },
            HeaderCase {
                case: "another case of the value",
                any_of: &[("x-tier", "gold")],
                sent: &[("x-tier", "GOLD")],
                holds: false,
            },
            HeaderCase {
                case: "a trailing wildcard",
                any_of: &[("x-tier", "go*")],
                sent: &[("x-tier", "gold")],
                holds: true,
            },
            HeaderCase {
                case: "a leading wildcard",
                any_of: &[("x-tier", "*d")],
                sent: &[("x-tier", "gold")],
                holds: true,
            },
            HeaderCase {
                case: "a single-character wildcard",
                any_of: &[("x-tier", "gol?")],
                sent: &[("x-tier", "gold")],
                holds: true,
            },
            HeaderCase {
                case: "a field the request does not carry",
                any_of: &[("x-tier", "gold")],
                sent: &[("x-other", "gold")],
                holds: false,
            },
            HeaderCase {
                case: "a second entry matching where the first does not",
                any_of: &[("x-tier", "silver"), ("x-tier", "gold")],
                sent: &[("x-tier", "gold")],
                holds: true,
            },
            HeaderCase {
                case: "one value of a repeated field",
                any_of: &[("x-tier", "gold")],
                sent: &[("x-tier", "silver"), ("x-tier", "gold")],
                holds: true,
            },
            HeaderCase {
                case: "a glob the grammar refuses",
                any_of: &[("x-tier", "[")],
                sent: &[("x-tier", "[")],
                holds: false,
            },
        ];
        for row in cases {
            let case = row.case;
            let condition = header_condition(row.any_of);
            let sent = headers(row.sent);
            let actual =
                matched_conditions(::std::slice::from_ref(&condition), "anything", &sent).is_some();
            assert_eq!(
                actual, row.holds,
                "case {case:?}: expected the condition to hold: {}, got {actual}",
                row.holds
            );
        }
    }

    /// One row of the AND table: the path the request asks for, the fields it sends, and what
    /// the rule's conditions answer together.
    struct AndCase {
        case: &'static str,
        requested: &'static str,
        sent: &'static [(&'static str, &'static str)],
        answered: Option<Option<&'static str>>,
    }

    /// RULE: the conditions of one rule are ANDed, and a rule with a base-path condition
    /// answers what the request carries under the base path it matched.
    #[test]
    fn the_conditions_of_a_rule_are_anded() {
        let any_of_headers = [("x-tier", "gold")];
        let any_of_paths = ["widgets"];
        // The rows span what the combination generalises over: both kinds holding, each kind
        // holding alone, and neither holding.
        let cases = [
            AndCase {
                case: "both conditions hold",
                requested: "widgets/42",
                sent: &[("x-tier", "gold")],
                answered: Some(Some("42")),
            },
            AndCase {
                case: "only the base path holds",
                requested: "widgets/42",
                sent: &[("x-tier", "silver")],
                answered: None,
            },
            AndCase {
                case: "only the header holds",
                requested: "gadgets/42",
                sent: &[("x-tier", "gold")],
                answered: None,
            },
            AndCase {
                case: "neither holds",
                requested: "gadgets/42",
                sent: &[("x-tier", "silver")],
                answered: None,
            },
        ];
        for row in cases {
            let case = row.case;
            let conditions = [
                base_path_condition(&any_of_paths),
                header_condition(&any_of_headers),
            ];
            let sent = headers(row.sent);
            let actual = matched_conditions(&conditions, row.requested, &sent);
            assert_eq!(
                actual, row.answered,
                "case {case:?}: expected {:?}, got {actual:?}",
                row.answered
            );
        }
    }
}
