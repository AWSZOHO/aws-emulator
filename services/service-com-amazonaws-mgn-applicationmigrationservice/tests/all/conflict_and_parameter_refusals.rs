// SPDX-License-Identifier: CC0-1.0

//! The conditions this service REFUSES, over HTTP: the conflicts a name or a wave
//! membership already claimed, and the parameter bound a query string broke.
//!
//! THE RULES UNDER TEST:
//!
//! * A resource's NAME identifies it within its account, and these creates carry no
//!   idempotency token, so a create under a name the account already holds is the modelled
//!   `ConflictException` (409) — whatever the rest of the request says, the identical
//!   repeat included. An APPLICATION name is compared without regard to case, and its
//!   refusal echoes the name as the request sent it while reporting the application
//!   already holding it in `resourceId`; a CONNECTOR name is compared exactly, and its
//!   refusal states the condition and its own `code`. A connector's SSM INSTANCE
//!   identifies it the same way — one instance runs one connector of an account — and is
//!   the condition stated when a request's name and instance are both taken.
//! * An application belongs to ONE wave, so `AssociateApplications` refuses an application
//!   already in another wave with the same 409, naming the application at fault in
//!   `errors`, and `DisassociateApplications` refuses a (wave, application) pair the wave
//!   does not hold — there is no membership to clear. Either refusal is whole: nothing the
//!   request named is written.
//! * A request member bound to the QUERY STRING whose value falls outside the modelled
//!   `@range` is the service's own modelled `ValidationException` (400) with `reason`
//!   `FIELD_VALIDATION_FAILED`, whose message names the request shape, the member as the
//!   service spells it and the bound broken — not the REST front end's
//!   `BadRequestException`, which is what a BODY member's constraint failure is.
//!
//! Every row drives the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads membership back
//! through this service's own operations. The harness (`Mgn`, `error_code`, the account
//! constants) is the one `application_lifecycle.rs` defines; the membership helpers are
//! `wave_application_membership.rs`'s.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};
use crate::wave_application_membership::{
    associate, create_application, create_wave, membership_conflicts, wave_of,
};

/// The modelled refusal for a request that conflicts with a resource's current state, and
/// its status (`smithy_query(query="shape",shape="ConflictException")`: `errorKind`
/// client, `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The modelled client-input refusal and its status
/// (`smithy_query(query="shape",shape="ValidationException")`: `errorKind` client,
/// `httpError` 400).
const VALIDATION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// The code MGN's REST front end refuses a BODY that fails a modelled member constraint
/// with — the contrast this suite's parameter rows are about. It is not a shape of the
/// model.
const BAD_REQUEST: &str = "BadRequestException";

/// The `ValidationExceptionReason` a refused field carries, in the form this service
/// answers it (see `crate::state::VALIDATION_FIELD_FAILED`).
const REASON_FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// The `maxResults` bounds the model declares for `DescribeVcenterClients`
/// (`smithy_query(query="operation",operation="DescribeVcenterClients")`: `maxResults`
/// targets `MaxResultsType`, `@range` min 1 max 1000, bound with `@httpQuery`).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 1000;

/// A well-formed `ssmInstanceID` (`@length` 19..20, `@pattern`
/// `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`).
const SSM_INSTANCE: &str = "i-0123456789abcdefg";

/// Another well-formed one, so a row can repeat a name with a different instance.
const OTHER_SSM_INSTANCE: &str = "mi-0123456789abcdefg";

/// The names a create is driven under: the class the rule generalises over — a plain name,
/// one at the modelled `@length` maximum, one carrying inner spaces, one that differs from
/// another only in case, and one made only of digits. `ApplicationName`'s `@pattern` is
/// `^[^\s\x00]( *[^\s\x00])*$` with `@length` 1..256.
fn application_names() -> Vec<(&'static str, String)> {
    vec![
        ("a plain name", "billing-app".to_string()),
        ("a name at the modelled maximum length", "a".repeat(256)),
        ("a name carrying inner spaces", "billing app one".to_string()),
        ("a name of digits only", "12345".to_string()),
        ("a single-character name", "x".to_string()),
    ]
}

/// RULE: an application name identifies the application within its account, so a create
/// under a taken name is the modelled conflict naming the holder — for every shape of
/// name, and whichever members the repeat carries.
#[tokio::test]
async fn a_taken_application_name_is_refused_with_the_conflict_that_names_its_holder() {
    for (case, name) in application_names() {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let (status, created) = mgn
            .call("CreateApplication", &json!({"name": name}))
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: the first create expected 201, got {status} with {created:?}"
        );
        let held = created["applicationID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no applicationID in {created:?}"))
            .to_string();

        // The repeats differ along what else the request carries: nothing, a description,
        // tags, and the account named explicitly. The name alone decides the answer.
        let repeats: Vec<(&str, Value)> = vec![
            ("the identical request", json!({"name": name})),
            (
                "a description of its own",
                json!({"name": name, "description": "a second attempt"}),
            ),
            (
                "tags of its own",
                json!({"name": name, "tags": {"env": "dev"}}),
            ),
            (
                "the served account named explicitly",
                json!({"name": name, "accountID": EMULATOR_ACCOUNT}),
            ),
        ];
        for (repeat, request) in repeats {
            let (status, refused) = mgn.call("CreateApplication", &request).await;
            assert_eq!(
                (status, error_code(&refused)),
                (CONFLICT_STATUS, CONFLICT),
                "case {case:?} / {repeat:?}: expected {CONFLICT_STATUS} {CONFLICT}, got \
                 {status} with {refused:?}"
            );
            assert_eq!(
                (
                    refused["message"].as_str(),
                    refused["resourceId"].as_str(),
                ),
                (
                    Some(format!("Application with name {name} already exists").as_str()),
                    Some(held.as_str()),
                ),
                "case {case:?} / {repeat:?}: the refusal names the name asked for and the \
                 application holding it, got {refused:?}"
            );
        }

        // Nothing was stored by the refused calls.
        let (_, listed) = mgn.call("ListApplications", &json!({})).await;
        assert_eq!(
            listed["items"].as_array().map(Vec::len),
            Some(1),
            "case {case:?}: a refused create must store nothing, got {listed:?}"
        );

        // The recorded case: a name that differs from the stored one only in CASE is the
        // same name, and the refusal echoes the name AS SENT while reporting the
        // application that holds it.
        let recased = if name.to_uppercase() == name {
            name.to_lowercase()
        } else {
            name.to_uppercase()
        };
        if recased != name {
            let (status, refused) = mgn
                .call("CreateApplication", &json!({"name": recased}))
                .await;
            assert_eq!(
                (status, error_code(&refused)),
                (CONFLICT_STATUS, CONFLICT),
                "case {case:?}: a name differing only in case is the same name, got {status} \
                 with {refused:?}"
            );
            assert_eq!(
                (
                    refused["message"].as_str(),
                    refused["resourceId"].as_str(),
                ),
                (
                    Some(format!("Application with name {recased} already exists").as_str()),
                    Some(held.as_str()),
                ),
                "case {case:?}: the refusal echoes the name as sent and names the holder, \
                 got {refused:?}"
            );
        }

        // A name that differs in a character, not only in case, is a free name.
        let (free, other) = (
            "the same name with its last character changed",
            format!("{}z", &name[..name.len() - 1]),
        );
        {
            let (status, created) = mgn
                .call("CreateApplication", &json!({"name": other}))
                .await;
            assert_eq!(
                status, 201,
                "case {case:?} / {free:?}: a free name expected 201, got {status} with \
                 {created:?}"
            );
        }
    }
}

/// RULE: the same rule for a connector — a taken connector name is the conflict, stated
/// with the condition's own code, whatever instance or configuration the repeat names.
#[tokio::test]
async fn a_taken_connector_name_is_refused_with_the_conditions_code() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // `ConnectorName`'s `@pattern` is `^[A-Za-z0-9_-]+$`, `@length` 1..256. Each row gets
    // SSM instances of its own, so the name is the only thing a repeat shares.
    for (case, name, instance, instance_suffix) in [
        (
            "a plain name",
            "migration-connector".to_string(),
            "i-0123456789abcdefa",
            "a",
        ),
        (
            "a name at the modelled maximum length",
            "c".repeat(256),
            "i-0123456789abcdefb",
            "b",
        ),
        (
            "a single-character name",
            "c".to_string(),
            "i-0123456789abcdefc",
            "c",
        ),
        (
            "a name of digits and underscores",
            "9_9".to_string(),
            "i-0123456789abcdefd",
            "d",
        ),
    ] {
        let (status, created) = mgn
            .call(
                "CreateConnector",
                &json!({"name": name, "ssmInstanceID": instance}),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: the first create expected 201, got {status} with {created:?}"
        );

        // Each repeat names a FREE instance, so the name is what it conflicts on.
        let repeats: Vec<(&str, Value)> = vec![
            (
                "another SSM instance",
                json!({"name": name, "ssmInstanceID": OTHER_SSM_INSTANCE}),
            ),
            (
                "a command configuration of its own",
                json!({
                    "name": name,
                    "ssmInstanceID": OTHER_SSM_INSTANCE,
                    "ssmCommandConfig": {"s3OutputEnabled": false, "cloudWatchOutputEnabled": true},
                }),
            ),
        ];
        for (repeat, request) in repeats {
            let (status, refused) = mgn.call("CreateConnector", &request).await;
            assert_eq!(
                (status, error_code(&refused)),
                (CONFLICT_STATUS, CONFLICT),
                "case {case:?} / {repeat:?}: expected {CONFLICT_STATUS} {CONFLICT}, got \
                 {status} with {refused:?}"
            );
            assert_eq!(
                (refused["message"].as_str(), refused["code"].as_str()),
                (
                    Some("Connector with the same name already exists."),
                    Some("ConnectorNameAlreadyExists"),
                ),
                "case {case:?} / {repeat:?}: the refusal states the condition and its code, \
                 got {refused:?}"
            );
        }

        // A name that differs only in CASE is another connector: the connector name is
        // compared exactly, unlike an application's. It names an instance of its own, so
        // the name is the only thing that could have refused it.
        let (status, other_case) = mgn
            .call(
                "CreateConnector",
                &json!({
                    "name": name.to_uppercase(),
                    "ssmInstanceID": format!("mi-0123456789abcdef{}", instance_suffix),
                }),
            )
            .await;
        if name.to_uppercase() == name {
            assert_eq!(
                (status, error_code(&other_case)),
                (CONFLICT_STATUS, CONFLICT),
                "case {case:?}: a name with no letters to re-case is the same name, got \
                 {status} with {other_case:?}"
            );
        } else {
            assert_eq!(
                status, 201,
                "case {case:?}: a name differing only in case is another connector, got \
                 {status} with {other_case:?}"
            );
        }
    }

    // Every accepted create is stored, and no refused one is: four names, plus the
    // re-cased variant of each name that has a letter to re-case.
    let (_, listed) = mgn.call("ListConnectors", &json!({})).await;
    assert_eq!(
        listed["items"].as_array().map(Vec::len),
        Some(7),
        "a refused create must store no connector, got {listed:?}"
    );
}

/// RULE: a connector's SSM instance identifies it too — one instance runs one connector of
/// an account — and that is the condition a request whose name AND instance are both taken
/// is refused about.
#[tokio::test]
async fn a_taken_ssm_instance_is_refused_ahead_of_the_name() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let (status, first) = mgn
        .call(
            "CreateConnector",
            &json!({"name": "first-connector", "ssmInstanceID": SSM_INSTANCE}),
        )
        .await;
    assert_eq!(status, 201, "the first create expected 201, got {first:?}");

    // (case, the request, the message and the code the refusal states)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "a free name on the taken instance",
            json!({"name": "second-connector", "ssmInstanceID": SSM_INSTANCE}),
            "Connector with the same SSM instance ID already exists.",
            "ConnectorSsmInstanceIdAlreadyExists",
        ),
        (
            "the taken name and the taken instance — the instance is stated",
            json!({"name": "first-connector", "ssmInstanceID": SSM_INSTANCE}),
            "Connector with the same SSM instance ID already exists.",
            "ConnectorSsmInstanceIdAlreadyExists",
        ),
        (
            "the taken name on a free instance",
            json!({"name": "first-connector", "ssmInstanceID": OTHER_SSM_INSTANCE}),
            "Connector with the same name already exists.",
            "ConnectorNameAlreadyExists",
        ),
    ];
    for (case, request, message, code) in rows {
        let (status, refused) = mgn.call("CreateConnector", &request).await;
        assert_eq!(
            (status, error_code(&refused)),
            (CONFLICT_STATUS, CONFLICT),
            "case {case:?}: expected {CONFLICT_STATUS} {CONFLICT}, got {status} with \
             {refused:?}"
        );
        assert_eq!(
            (refused["message"].as_str(), refused["code"].as_str()),
            (Some(message), Some(code)),
            "case {case:?}: expected the refusal {message:?} / {code:?}, got {refused:?}"
        );
    }

    // A free name on a free instance is served, and the refused calls stored nothing.
    let (status, second) = mgn
        .call(
            "CreateConnector",
            &json!({"name": "second-connector", "ssmInstanceID": OTHER_SSM_INSTANCE}),
        )
        .await;
    assert_eq!(
        status, 201,
        "a free name on a free instance expected 201, got {status} with {second:?}"
    );
    let (_, listed) = mgn.call("ListConnectors", &json!({})).await;
    assert_eq!(
        listed["items"].as_array().map(Vec::len),
        Some(2),
        "exactly the two served creates must be stored, got {listed:?}"
    );
}

/// One membership-conflict row: how many applications the call names, which of them is
/// already placed elsewhere, and where in the list it sits.
struct MembershipCase {
    case: &'static str,
    /// How many applications the call names.
    named: usize,
    /// The index, within the named list, of the application that is already in the other
    /// wave (for the association rows) or in no wave (for the disassociation rows).
    offending: usize,
}

/// The class a membership conflict spans: which position in the list the offending
/// application sits at, and how many applications the call names beside it.
fn membership_cases() -> Vec<MembershipCase> {
    vec![
        MembershipCase {
            case: "one application",
            named: 1,
            offending: 0,
        },
        MembershipCase {
            case: "the first of three",
            named: 3,
            offending: 0,
        },
        MembershipCase {
            case: "the last of three",
            named: 3,
            offending: 2,
        },
        MembershipCase {
            case: "the middle of five",
            named: 5,
            offending: 2,
        },
    ]
}

/// RULE: an application belongs to ONE wave, so an association naming one that is already
/// in another wave is refused whole — the refusal names the offending application in
/// `errors`, and no application the call named is placed.
#[tokio::test]
async fn associating_an_application_that_is_already_in_another_wave_is_refused_whole() {
    for MembershipCase {
        case,
        named,
        offending,
    } in membership_cases()
    {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let target = create_wave(&mgn, case, "cutover-wave").await;
        let elsewhere = create_wave(&mgn, case, "other-wave").await;
        let mut ids = Vec::new();
        for index in 0..named {
            ids.push(create_application(&mgn, case, &format!("app-{index}")).await);
        }
        let offender = ids[offending].clone();
        associate(
            &mgn,
            case,
            &json!({"waveID": elsewhere, "applicationIDs": [offender.clone()]}),
        )
        .await;

        let refused = membership_conflicts(
            &mgn,
            case,
            "AssociateApplications",
            &json!({"waveID": target, "applicationIDs": ids}),
        )
        .await;
        assert_eq!(
            refused["message"].as_str(),
            Some("Application is already associated with another wave."),
            "case {case:?}: the refusal states the condition, got {refused:?}"
        );
        assert_eq!(
            (
                refused["errors"][0]["message"].as_str(),
                refused["errors"][0]["code"].as_str(),
                refused["errors"][0]["resourceId"].as_str(),
                refused["errors"][0]["resourceType"].as_str(),
            ),
            (
                Some("ErrorMessages.APPLICATION_ALREADY_ASSOCIATED_WITH_WAVE"),
                Some(""),
                Some(offender.as_str()),
                Some("Application"),
            ),
            "case {case:?}: the refusal's errors name the application at fault, got \
             {refused:?}"
        );

        // Refused whole: the offender keeps the wave it had, and nothing else was placed.
        for (index, id) in ids.iter().enumerate() {
            let expected = if index == offending {
                Some(elsewhere.clone())
            } else {
                None
            };
            assert_eq!(
                wave_of(&mgn, case, id).await,
                expected,
                "case {case:?}: a refused association must leave application {id:?} where it \
                 was"
            );
        }
    }
}

/// RULE: only an application a wave holds can leave it, so a disassociation naming a pair
/// the wave does not hold is refused whole, naming both ids the request paired — whether
/// the application is in no wave or in another one.
#[tokio::test]
async fn disassociating_a_pair_the_wave_does_not_hold_is_refused_whole() {
    for MembershipCase {
        case,
        named,
        offending,
    } in membership_cases()
    {
        for placed_elsewhere in [false, true] {
            let case = format!(
                "{case} / the offender is {}",
                if placed_elsewhere {
                    "in another wave"
                } else {
                    "in no wave"
                }
            );
            let mgn = Mgn::new();
            mgn.initialize().await;

            let target = create_wave(&mgn, &case, "cutover-wave").await;
            let elsewhere = create_wave(&mgn, &case, "other-wave").await;
            let mut ids = Vec::new();
            for index in 0..named {
                ids.push(create_application(&mgn, &case, &format!("app-{index}")).await);
            }
            let offender = ids[offending].clone();
            // Everything but the offender is in the wave the call names.
            let held: Vec<String> = ids
                .iter()
                .filter(|id| **id != offender)
                .cloned()
                .collect();
            if !held.is_empty() {
                associate(
                    &mgn,
                    &case,
                    &json!({"waveID": target, "applicationIDs": held}),
                )
                .await;
            }
            if placed_elsewhere {
                associate(
                    &mgn,
                    &case,
                    &json!({"waveID": elsewhere, "applicationIDs": [offender.clone()]}),
                )
                .await;
            }

            let refused = membership_conflicts(
                &mgn,
                &case,
                "DisassociateApplications",
                &json!({"waveID": target, "applicationIDs": ids}),
            )
            .await;
            assert_eq!(
                refused["message"].as_str(),
                Some(
                    format!("Application {offender} is not associated with wave {target}.")
                        .as_str()
                ),
                "case {case:?}: the refusal names the pair the request asked for, got \
                 {refused:?}"
            );
            assert!(
                refused.get("errors").is_none_or(Value::is_null),
                "case {case:?}: this refusal carries no errors list, got {refused:?}"
            );

            // Refused whole: every application the call named is where it was.
            for id in &ids {
                let expected = if *id == offender {
                    placed_elsewhere.then(|| elsewhere.clone())
                } else {
                    Some(target.clone())
                };
                assert_eq!(
                    wave_of(&mgn, &case, id).await,
                    expected,
                    "case {case:?}: a refused disassociation must leave application {id:?} \
                     where it was"
                );
            }
        }
    }
}

/// `GET /DescribeVcenterClients` with `query`, answering the status, the
/// `x-amzn-errortype` header and the parsed body.
async fn describe_vcenter_clients(mgn: &Mgn, query: &str) -> (u16, Option<String>, Value) {
    mgn.call_http("GET", &format!("/DescribeVcenterClients{query}"), None)
        .await
}

/// RULE: a query-string parameter outside the range the model declares for it is the
/// service's own modelled `ValidationException`, naming the request shape, the member as
/// the service spells it and the bound it broke — at either bound, for any value past it.
#[tokio::test]
async fn a_query_parameter_outside_its_modelled_range_is_the_modelled_validation_exception() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // (case, the maxResults asked for, the bound its refusal states)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "one past the modelled maximum",
            (MAX_RESULTS_MAX + 1).to_string(),
            format!("must be equal or smaller than {MAX_RESULTS_MAX}"),
        ),
        (
            "far past the modelled maximum",
            "2000000".to_string(),
            format!("must be equal or smaller than {MAX_RESULTS_MAX}"),
        ),
        (
            "the largest value the member's type carries",
            i32::MAX.to_string(),
            format!("must be equal or smaller than {MAX_RESULTS_MAX}"),
        ),
        (
            "one below the modelled minimum",
            (MAX_RESULTS_MIN - 1).to_string(),
            format!("must be equal or greater than {MAX_RESULTS_MIN}"),
        ),
        (
            "a negative value, far below the modelled minimum",
            "-7".to_string(),
            format!("must be equal or greater than {MAX_RESULTS_MIN}"),
        ),
    ];

    for (case, asked, bound) in rows {
        let (status, error_type, refused) =
            describe_vcenter_clients(&mgn, &format!("?maxResults={asked}")).await;
        assert_eq!(
            (status, error_code(&refused)),
            (VALIDATION_STATUS, VALIDATION),
            "case {case:?}: expected {VALIDATION_STATUS} {VALIDATION}, got {status} with \
             {refused:?}"
        );
        assert_eq!(
            error_type.as_deref(),
            Some(VALIDATION),
            "case {case:?}: expected x-amzn-errortype {VALIDATION}, got {error_type:?}"
        );
        assert_eq!(
            refused["__type"].as_str(),
            Some("com.amazon.mgn#ValidationException"),
            "case {case:?}: the body names the error shape this service's wire declares, \
             got {refused:?}"
        );
        assert_eq!(
            refused["reason"].as_str(),
            Some(REASON_FIELD_VALIDATION_FAILED),
            "case {case:?}: the refusal classifies the field validation, got {refused:?}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(
                format!(
                    "Validation Failed for parameter \
                     '<ValidationException(message='DescribeVcenterClientsRequest.max_results \
                     {bound}')>'"
                )
                .as_str()
            ),
            "case {case:?}: the refusal names the request shape, the member and the bound, \
             got {refused:?}"
        );
    }

    // Each published bound, and a value inside them, is NOT this refusal: the parameter
    // reaches the operation, which answers for itself.
    for (case, asked) in [
        ("the modelled minimum", MAX_RESULTS_MIN.to_string()),
        ("the modelled maximum", MAX_RESULTS_MAX.to_string()),
        ("a value inside the range", "25".to_string()),
    ] {
        let (status, _, answered) =
            describe_vcenter_clients(&mgn, &format!("?maxResults={asked}")).await;
        assert_ne!(
            (status, error_code(&answered)),
            (VALIDATION_STATUS, VALIDATION),
            "case {case:?}: a parameter inside the modelled range must reach the operation, \
             got {status} with {answered:?}"
        );
        assert_ne!(
            error_code(&answered),
            BAD_REQUEST,
            "case {case:?}: a parameter inside the modelled range is no front-end refusal, \
             got {status} with {answered:?}"
        );
    }
}

/// RULE: the parameter refusal is for a QUERY-STRING value outside a `@range`, and nothing
/// else: a BODY member that breaks a modelled constraint — the same `maxResults` bound on
/// a listing that carries it in the body — stays MGN's front-end `BadRequestException`.
#[tokio::test]
async fn a_body_constraint_stays_the_front_end_refusal() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // (case, operation, body)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "maxResults past the modelled maximum, carried in the body",
            "ListApplications",
            json!({"maxResults": MAX_RESULTS_MAX + 1}),
        ),
        (
            "maxResults below the modelled minimum, carried in the body",
            "ListWaves",
            json!({"maxResults": MAX_RESULTS_MIN - 1}),
        ),
        (
            "a name outside the modelled pattern, carried in the body",
            "CreateApplication",
            json!({"name": " leading-space"}),
        ),
    ];

    for (case, operation, body) in rows {
        let (status, error_type, refused) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            (status, error_code(&refused)),
            (VALIDATION_STATUS, BAD_REQUEST),
            "case {case:?}: expected {VALIDATION_STATUS} {BAD_REQUEST}, got {status} with \
             {refused:?}"
        );
        assert_eq!(
            error_type.as_deref(),
            Some(BAD_REQUEST),
            "case {case:?}: expected x-amzn-errortype {BAD_REQUEST}, got {error_type:?}"
        );
    }
}
