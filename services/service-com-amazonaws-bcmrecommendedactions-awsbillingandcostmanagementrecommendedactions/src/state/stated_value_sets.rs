// SPDX-License-Identifier: CC0-1.0

//! The value sets a refusal of an ENUMERATED member of this service's input STATES,
//! as rows the workspace's one reader of that rule reads.
//!
//! RULE: a refusal lists an enumerated value set in the order THIS service lists that
//! set in, which is a property of the service's message and not of the order its model
//! declares the values in, and the set a violation names is what decides which listing
//! it gets — so every member targeting one enum, in any binding and at any depth, is
//! stated alike, and a set this service publishes no order for is stated exactly as it
//! was found.
//!
//! Only the DATA is this crate's: which of its enums this service lists in an order of
//! its own, and the listing itself ([`FilterName::VALUE_SET_ORDER`],
//! [`MatchOption::VALUE_SET_ORDER`] in [`super`]). Everything done WITH a row —
//! matching a violation's value set, rebuilding the violation around the service's
//! listing, and handing every other violation back untouched — is
//! [`service_common::validation_message::in_stated_enum_order`], the shared home every
//! service in this tree that lists a set in its own order reads its rows through. The
//! clause, its member path and the requirement's wording keep coming from the one place
//! that writes them.
//!
//! Which values a member ADMITS is a different question and stays with the model: the
//! enum a member targets is what accepts or refuses a value
//! (`FilterName::from_wire` / `MatchOption::from_wire`), and listing a value in a row
//! is not what makes it acceptable.

use service_common::validation_message::StatedEnumValueSets;

use super::{FilterName, MatchOption};

/// `FilterName` as the MODEL declares it — the set a violation of an
/// `ActionFilter$key` names, whichever refusal path found it (the constraint
/// boundary reads it off the schema; this service's own check names
/// [`FilterName::ALL`]).
const FILTER_NAME_DECLARED: [&str; FilterName::ALL.len()] =
    FilterName::wire_values(FilterName::ALL);

/// `FilterName` as this SERVICE lists it ([`FilterName::VALUE_SET_ORDER`]).
const FILTER_NAME_STATED: [&str; FilterName::VALUE_SET_ORDER.len()] =
    FilterName::wire_values(FilterName::VALUE_SET_ORDER);

/// `MatchOption` as the MODEL declares it — the set a violation of an
/// `ActionFilter$matchOption` names.
const MATCH_OPTION_DECLARED: [&str; MatchOption::ALL.len()] =
    MatchOption::wire_values(MatchOption::ALL);

/// `MatchOption` as this SERVICE lists it ([`MatchOption::VALUE_SET_ORDER`]).
const MATCH_OPTION_STATED: [&str; MatchOption::VALUE_SET_ORDER.len()] =
    MatchOption::wire_values(MatchOption::VALUE_SET_ORDER);

/// Every enum this service states the value set of in an order of its own, keyed by
/// the set the MODEL declares for that enum.
///
/// One row per enum. An enum absent from this table is stated as the violation
/// carried it, because this service publishes no other listing of it.
pub const STATED_ENUM_VALUE_SETS: &StatedEnumValueSets<'static> = &[
    (&FILTER_NAME_DECLARED, &FILTER_NAME_STATED),
    (&MATCH_OPTION_DECLARED, &MATCH_OPTION_STATED),
];

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{json, Value};
    use service_common::validation_message::stated_enum_value_set;
    use smithy_server_runtime::MultiServiceRouter;

    use super::{
        FilterName, MatchOption, FILTER_NAME_DECLARED, FILTER_NAME_STATED, MATCH_OPTION_DECLARED,
        MATCH_OPTION_STATED, STATED_ENUM_VALUE_SETS,
    };

    /// The awsJson1_0 target this service answers.
    const TARGET: &str = "AWSBillingAndCostManagementRecommendedActions.ListRecommendedActions";

    /// A SigV4 `Authorization` header whose credential scope names this service's
    /// signing name — the routing signal the router reads. The signature is not
    /// checked: request authentication is off for these tests.
    const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261029/us-east-1/bcm-recommended-actions/aws4_request, SignedHeaders=host;x-amz-target, Signature=0000000000000000000000000000000000000000000000000000000000000000";

    /// `ListRecommendedActions` with `body` as the payload, through a router holding
    /// this service, reporting the status and the parsed response payload.
    async fn list(body: &Value) -> (u16, Value) {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "bcm-recommended-actions.us-east-1.amazonaws.com")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", TARGET)
            .header("authorization", AUTHORIZATION)
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("build the request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "response body is not JSON ({error}): {}",
                String::from_utf8_lossy(response.body())
            )
        });
        (status, payload)
    }

    /// A value set as a refusal lists one: the members, comma-separated, in brackets.
    fn listed(values: &[&str]) -> String {
        format!("[{}]", values.join(", "))
    }

    /// One enum this service publishes a listing of: the member of `ActionFilter`
    /// that targets it, a value outside it, and the two halves of its row.
    struct Row {
        case: &'static str,
        member: &'static str,
        outside: &'static str,
        declared: &'static [&'static str],
        stated: &'static [&'static str],
    }

    /// Every enum a row of [`STATED_ENUM_VALUE_SETS`] covers, with a value no member
    /// of it spells, so each former home of this rule is driven through the operation.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "ActionFilter$key",
                member: "key",
                outside: "NOT_A_FILTER_KEY",
                declared: &FILTER_NAME_DECLARED,
                stated: &FILTER_NAME_STATED,
            },
            Row {
                case: "ActionFilter$matchOption",
                member: "matchOption",
                outside: "NOT_A_MATCH_OPTION",
                declared: &MATCH_OPTION_DECLARED,
                stated: &MATCH_OPTION_STATED,
            },
        ]
    }

    /// A request whose `index`-th filter carries `value` in `member`, every other
    /// member of it published.
    fn request(member: &str, value: &str, index: usize) -> Value {
        let published = json!({"key": "FEATURE", "matchOption": "EQUALS", "values": ["BUDGETS"]});
        let mut actions: Vec<Value> = vec![published.clone(); index];
        let mut refused = published;
        refused[member] = Value::String(value.to_string());
        actions.push(refused);
        json!({"filter": {"actions": actions}})
    }

    /// RULE: a refusal of a value outside an enumerated member's set lists that set in
    /// the order this service lists it, in BOTH halves of the refusal — one case per
    /// enum a row covers, at two positions in the filter list, so the listing is a
    /// property of the enum and not of where the value was found.
    #[tokio::test]
    async fn an_enum_refusal_lists_the_value_set_in_this_service_s_order() {
        for Row {
            case,
            member,
            outside,
            declared,
            stated,
        } in rows()
        {
            for index in [0_usize, 2] {
                let case = format!("{case} in filter {}", index + 1);
                let (status, body) = list(&request(member, outside, index)).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected 400, got {status} with {body}"
                );
                let path = format!("filter.actions.{}.member.{member}", index + 1);
                let message = body
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| panic!("case {case:?}: a refusal states a message: {body}"));
                let expected = format!(
                    "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
                     Member must satisfy enum value set: {}",
                    listed(stated)
                );
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected message {expected:?}, got {message:?}"
                );

                let entry = body
                    .get("fieldList")
                    .and_then(Value::as_array)
                    .and_then(|fields| {
                        fields
                            .iter()
                            .find(|field| field.get("name").and_then(Value::as_str) == Some(&path))
                            .cloned()
                    })
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected an entry naming {path:?}: {body}")
                    });
                let stated_entry = entry
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| panic!("case {case:?}: entry states no message: {body}"));
                let expected_entry = format!(
                    "Value [redacted] failed to satisfy constraint: Member must satisfy enum value \
                     set: {}",
                    listed(stated)
                );
                assert_eq!(
                    stated_entry, expected_entry,
                    "case {case:?}: expected entry {expected_entry:?}, got {stated_entry:?}"
                );
                // And the listing really is the service's own: the model's declaration
                // order is a DIFFERENT sentence, or the row would pin nothing.
                assert_ne!(
                    listed(stated),
                    listed(declared),
                    "case {case:?}: this service lists the set in an order of its own"
                );
            }
        }
    }

    /// RULE: a row is found by the value SET it names, so the order a violation
    /// happens to carry the declared values in does not decide which listing it gets —
    /// one case per rotation of each declared set, plus its reverse.
    #[test]
    fn a_row_is_found_by_the_value_set_whatever_order_it_arrives_in() {
        for Row {
            case,
            declared,
            stated,
            ..
        } in rows()
        {
            let mut arrivals: Vec<Vec<String>> = (0..declared.len())
                .map(|offset| {
                    declared
                        .iter()
                        .cycle()
                        .skip(offset)
                        .take(declared.len())
                        .map(|value| (*value).to_string())
                        .collect()
                })
                .collect();
            let mut reversed: Vec<String> =
                declared.iter().map(|value| (*value).to_string()).collect();
            reversed.reverse();
            arrivals.push(reversed);

            for arrival in arrivals {
                let found = stated_enum_value_set(&arrival, STATED_ENUM_VALUE_SETS);
                assert_eq!(
                    found,
                    Some(stated),
                    "case {case:?}: the set {arrival:?} is this enum's, so it is stated as \
                     {stated:?}, got {found:?}"
                );
            }
        }
    }

    /// RULE: a value set this service publishes no listing of is left exactly as it
    /// arrived — a set of another service's enum, a subset of a published set, a
    /// superset of one, and one of this service's enums the rows do not cover.
    #[test]
    fn a_value_set_with_no_published_listing_has_no_row() {
        let feature: Vec<String> = super::super::Feature::ALL
            .iter()
            .map(std::string::ToString::to_string)
            .collect();
        let mut subset: Vec<String> = FILTER_NAME_DECLARED
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        subset.pop();
        let mut superset: Vec<String> = FILTER_NAME_DECLARED
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        superset.push("ACCOUNT_ID".to_string());

        // (case, the set a violation names)
        let cases: Vec<(&str, Vec<String>)> = vec![
            (
                "another service's enum",
                vec!["json".to_string(), "csv".to_string()],
            ),
            ("a subset of a published set", subset),
            ("a superset of a published set", superset),
            ("an enum of this service with no row", feature),
            ("no values at all", Vec::new()),
        ];

        for (case, arrival) in cases {
            let found = stated_enum_value_set(&arrival, STATED_ENUM_VALUE_SETS);
            assert!(
                found.is_none(),
                "case {case:?}: {arrival:?} has no published listing, got {found:?}"
            );
        }
    }

    /// RULE: a listing is a RE-ORDERING of the set the model declares — every declared
    /// member appears in it exactly once — so a refusal cannot advertise a value the
    /// member itself refuses, nor omit one it accepts.
    #[test]
    fn every_listing_is_a_re_ordering_of_the_set_the_model_declares() {
        /// One enum's two halves, with the enum's own membership test.
        struct Listing {
            case: &'static str,
            declared: &'static [&'static str],
            stated: &'static [&'static str],
            admits: fn(&str) -> bool,
        }

        let cases = [
            Listing {
                case: "FilterName",
                declared: &FILTER_NAME_DECLARED,
                stated: &FILTER_NAME_STATED,
                admits: |value| FilterName::from_wire(value).is_some(),
            },
            Listing {
                case: "MatchOption",
                declared: &MATCH_OPTION_DECLARED,
                stated: &MATCH_OPTION_STATED,
                admits: |value| MatchOption::from_wire(value).is_some(),
            },
        ];

        for Listing {
            case,
            declared,
            stated,
            admits,
        } in cases
        {
            let mut sorted_declared: Vec<&str> = declared.to_vec();
            sorted_declared.sort_unstable();
            let mut sorted_stated: Vec<&str> = stated.to_vec();
            sorted_stated.sort_unstable();
            assert_eq!(
                sorted_stated, sorted_declared,
                "case {case:?}: expected the declared members {sorted_declared:?}, got \
                 {sorted_stated:?}"
            );
            for value in stated {
                assert!(
                    admits(value),
                    "case {case:?}: a listed value must be one the member admits, got {value:?}"
                );
            }
        }
    }
}
