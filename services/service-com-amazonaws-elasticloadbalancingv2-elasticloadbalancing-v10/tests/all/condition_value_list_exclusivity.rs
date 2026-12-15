// SPDX-License-Identifier: CC0-1.0

//! The two value lists one rule-condition configuration declares are ALTERNATIVES: exactly
//! one of them may be filled.
//!
//! A configuration that matches on strings reads its two lists differently — `Values` holds
//! the literals a request is compared against and `RegexValues` "the regular expressions to
//! compare against" it — so a configuration filling both states two readings of the one thing
//! the condition matches on. Elastic Load Balancing refuses such a request with its own
//! `ValidationError`, naming the configuration type the request spelled, and stores no rule;
//! a configuration filling either list alone is accepted and reported back.
//!
//! The rule is judged wherever a rule's conditions are SET, so every row is driven through
//! `CreateRule` and through the `ModifyRule` that replaces a stored rule's conditions, and
//! after every refusal the listener's rules are read again to prove nothing was stored or
//! changed.
//!
//! The rows differ along what the rule generalises over: WHICH configuration declares the
//! pair (each of the three the model gives both members), which of the two lists the request
//! fills, how many values each holds, and whether the filled list is spelled inside the
//! configuration or under the top-level member that is its alternative spelling.

use crate::listener_rules::{
    add_rule, create_listener, create_load_balancer, create_rule, fixed_response, rules_of, Form,
};
use crate::provisioning_loop::{action, call, create_http_target_group, emulator, members, p, Reply};
use crate::trust_store_lifecycle::message;
use smithy_server_runtime::MultiServiceRouter;

/// The error code this service answers an input its own documented rules refuse with.
const VALIDATION_ERROR: &str = "ValidationError";

/// Which of a condition's two value lists one row fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    /// The literals the request is compared against.
    Values,
    /// The regular expressions it is matched by.
    RegexValues,
    /// Both of them, which is the request under test.
    Both,
}

/// Where one row writes the literals it fills: inside the field's own configuration shape, or
/// under the top-level member the model gives that field as the alternative spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spelling {
    Configured,
    TopLevel,
}

/// One row of the table: the case, the condition field, which lists it fills, how it spells
/// them, and — for a request that must be refused — the configuration type the refusal names.
struct Row {
    case: &'static str,
    field: &'static str,
    fills: List,
    spelling: Spelling,
    refused_as: Option<&'static str>,
}

/// The configuration member of one condition field, as the request spells it — which is also
/// the type name the refusal states. Written test-side from
/// `smithy_query(query="shape",shape="RuleCondition")`'s own member names, so the expectation
/// stays independent of the code under test.
fn config_of(field: &str) -> &'static str {
    match field {
        "host-header" => "HostHeaderConfig",
        "path-pattern" => "PathPatternConfig",
        "http-header" => "HttpHeaderConfig",
        other => panic!("no configuration shape is spelled for the field {other:?}"),
    }
}

/// The refusal a configuration filling both of its value lists earns, as a client reads it.
/// Written test-side so the suite pins the WORDING rather than echoing it.
fn exactly_one_of_message(config: &str) -> String {
    format!(
        "You must provide exactly one of the following: ['Values' 'RegexValues'] for config \
         of type '{config}'"
    )
}

/// Two literals and two expressions that match the same requests, for the `field` under test
/// — so a row filling both lists differs from one filling either only in that it filled both,
/// and every value stays inside the grammar its field brackets its values to.
fn values_of(field: &str) -> ([&'static str; 2], [&'static str; 2]) {
    match field {
        "host-header" => (
            ["shop.example.com", "store.example.com"],
            [r"^shop\.example\.com$", r"^store\.example\.com$"],
        ),
        "path-pattern" => (
            ["/api/items", "/api/orders"],
            ["^/api/items$", "^/api/orders$"],
        ),
        "http-header" => (["v1", "v2"], ["^v[0-9]+$", "^w[0-9]+$"]),
        other => panic!("no values are spelled for the field {other:?}"),
    }
}

/// The request fields of one condition on `field` filling `fills`, with the literals written
/// where `spelling` says. `extra` adds a second value to each list the row fills, so the rule
/// is asserted on lists of more than one entry too.
fn condition(field: &str, fills: List, spelling: Spelling, extra: bool) -> Form {
    let (literals, expressions) = values_of(field);
    let config = config_of(field);
    let mut form = vec![p("Conditions.member.1.Field", field)];
    if field == "http-header" {
        // The header a condition matches ON is named inside the configuration shape whichever
        // list carries the values.
        form.push(p(
            "Conditions.member.1.HttpHeaderConfig.HttpHeaderName",
            "x-version",
        ));
    }
    let entries = if extra { 2 } else { 1 };
    if matches!(fills, List::Values | List::Both) {
        for (position, literal) in literals.iter().take(entries).enumerate() {
            let member = position + 1;
            let key = match spelling {
                Spelling::Configured => {
                    format!("Conditions.member.1.{config}.Values.member.{member}")
                }
                Spelling::TopLevel => format!("Conditions.member.1.Values.member.{member}"),
            };
            form.push(p(&key, literal));
        }
    }
    if matches!(fills, List::RegexValues | List::Both) {
        for (position, expression) in expressions.iter().take(entries).enumerate() {
            let member = position + 1;
            form.push(p(
                &format!("Conditions.member.1.{config}.RegexValues.member.{member}"),
                expression,
            ));
        }
    }
    form
}

/// The rows: every configuration declaring the pair, each list alone, both together, both
/// across the two spellings, and lists of more than one value.
const ROWS: &[Row] = &[
    Row {
        case: "a path pattern filling the literals alone",
        field: "path-pattern",
        fills: List::Values,
        spelling: Spelling::Configured,
        refused_as: None,
    },
    Row {
        case: "a path pattern filling the expressions alone",
        field: "path-pattern",
        fills: List::RegexValues,
        spelling: Spelling::Configured,
        refused_as: None,
    },
    Row {
        case: "a path pattern filling both lists",
        field: "path-pattern",
        fills: List::Both,
        spelling: Spelling::Configured,
        refused_as: Some("PathPatternConfig"),
    },
    Row {
        case: "a path pattern filling both lists, the literals spelled at the top level",
        field: "path-pattern",
        fills: List::Both,
        spelling: Spelling::TopLevel,
        refused_as: Some("PathPatternConfig"),
    },
    Row {
        case: "a host header filling the literals alone",
        field: "host-header",
        fills: List::Values,
        spelling: Spelling::Configured,
        refused_as: None,
    },
    Row {
        case: "a host header filling both lists",
        field: "host-header",
        fills: List::Both,
        spelling: Spelling::Configured,
        refused_as: Some("HostHeaderConfig"),
    },
    Row {
        case: "a host header filling both lists, the literals spelled at the top level",
        field: "host-header",
        fills: List::Both,
        spelling: Spelling::TopLevel,
        refused_as: Some("HostHeaderConfig"),
    },
    Row {
        case: "an http header filling the expressions alone",
        field: "http-header",
        fills: List::RegexValues,
        spelling: Spelling::Configured,
        refused_as: None,
    },
    Row {
        case: "an http header filling both lists",
        field: "http-header",
        fills: List::Both,
        spelling: Spelling::Configured,
        refused_as: Some("HttpHeaderConfig"),
    },
];

/// A load balancer, a target group and one HTTP listener on `port`, for a suite that needs
/// somewhere to hang rules.
async fn listener_on(router: &MultiServiceRouter, name: &str, port: i32) -> String {
    let load_balancer = create_load_balancer(router, name).await;
    let group = create_http_target_group(router, &format!("{name}-tg")).await;
    create_listener(router, &load_balancer, &group, port).await
}

/// Replace the conditions of the rule `rule_arn` names with `fields`.
async fn modify_rule(router: &MultiServiceRouter, rule_arn: &str, fields: &Form) -> Reply {
    let mut form = action("ModifyRule");
    form.push(p("RuleArn", rule_arn));
    form.extend(fields.iter().cloned());
    call(router, &form).await
}

/// RULE: a rule-condition configuration fills exactly one of `Values` and `RegexValues`, and
/// one filling both is refused — with this API's own `ValidationError`, naming the
/// configuration type — on the create that first stores a rule's conditions and on the
/// modification that replaces them.
#[tokio::test]
async fn a_condition_configuration_fills_exactly_one_of_its_two_value_lists() {
    let (router, _engine) = emulator();
    let listener = listener_on(&router, "condition-value-lists", 80).await;
    // One rule to MODIFY, so the same clause is asserted on both operations.
    let existing = add_rule(
        &router,
        "the rule a modification replaces the conditions of",
        &listener,
        1,
        &[
            condition("path-pattern", List::Values, Spelling::Configured, false),
            fixed_response("404"),
        ]
        .concat(),
    )
    .await;

    for (index, row) in ROWS.iter().enumerate() {
        // Each row is driven with one value per list and again with two, so the rule is not
        // about the length of either list.
        for extra in [false, true] {
            let case = format!(
                "{} ({} per list)",
                row.case,
                if extra { "two values" } else { "one value" }
            );
            let priority = i32::try_from(index * 2 + usize::from(extra) + 10)
                .expect("a rule priority inside the published range");
            let fields = [
                condition(row.field, row.fills, row.spelling, extra),
                fixed_response("404"),
            ]
            .concat();
            let before = rules_of(&router, &case, &listener).await;

            let created = create_rule(&router, &listener, &priority.to_string(), &fields).await;
            match row.refused_as {
                None => {
                    assert_eq!(
                        created.status, 200,
                        "case {case:?} on CreateRule: expected the condition to be accepted, \
                         got {} {}",
                        created.status, created.body
                    );
                    assert_eq!(
                        members(&created.body, "Rules").len(),
                        1,
                        "case {case:?} on CreateRule: expected the one rule it stored, got {}",
                        created.body
                    );
                }
                Some(config) => {
                    assert_eq!(
                        (
                            created.status,
                            created.error_code(),
                            message(&created)
                        ),
                        (
                            400,
                            VALIDATION_ERROR.to_string(),
                            exactly_one_of_message(config)
                        ),
                        "case {case:?} on CreateRule: expected the exactly-one-of refusal \
                         naming {config}, got {} {}",
                        created.status,
                        created.body
                    );
                    let after = rules_of(&router, &case, &listener).await;
                    assert_eq!(
                        after, before,
                        "case {case:?} on CreateRule: a refused create stores nothing, got \
                         {after:?}"
                    );
                }
            }

            // The same clause on ModifyRule, which replaces a stored rule's conditions.
            let modified = modify_rule(&router, &existing, &fields).await;
            match row.refused_as {
                None => assert_eq!(
                    modified.status, 200,
                    "case {case:?} on ModifyRule: expected the condition to be accepted, got \
                     {} {}",
                    modified.status, modified.body
                ),
                Some(config) => assert_eq!(
                    (
                        modified.status,
                        modified.error_code(),
                        message(&modified)
                    ),
                    (
                        400,
                        VALIDATION_ERROR.to_string(),
                        exactly_one_of_message(config)
                    ),
                    "case {case:?} on ModifyRule: expected the exactly-one-of refusal naming \
                     {config}, got {} {}",
                    modified.status,
                    modified.body
                ),
            }
        }
    }
}
