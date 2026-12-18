// SPDX-License-Identifier: CC0-1.0

//! Paging `GetLicenseRecommendations` ACROSS a change to the inventory its selection is swept
//! from.
//!
//! RULE: a paginated reader whose selected sequence is re-derived from another service's live
//! state on every call resumes at the RESOURCE its `nextToken` names rather than at a POSITION
//! in that sequence — so every resource the selection holds at or after the resumed boundary is
//! reported exactly once, whatever joined or left that state between two pages of one walk, a
//! selection that has shrunk past the position the page stopped at still resumes at its
//! boundary, and a selection that has run past the boundary itself ends the walk with the
//! resources that follow it in the order the reader reports them — an empty last page when none
//! do — rather than refusing a token this service itself minted. Only a value no walk handed
//! out is refused.
//!
//! A position cannot carry that: the sequence is rebuilt per call, so a license leaving it
//! shifts every later position down and the next page steps over one the walk never reported,
//! while one joining ahead of the cursor shifts them up and the next page reports one twice.
//!
//! A license of this account is an Amazon EC2 instance the account RUNS that a CloudWatch
//! Application Insights component watches as a licensed workload, so the change made between two
//! pages is made in the store that OWNS it — Amazon EC2's own instance record, or the
//! application's component list — exactly as a client changing its inventory would.
//!
//! The rows span what the rule generalises over: WHAT changed between the two pages and WHICH
//! store it changed in (nothing, a license already reported stopping in Amazon EC2, a license
//! already reported losing the application that watches it, a license joining behind the page
//! boundary, and a departure and an arrival at once), crossed with the page sizes that put the
//! boundary at a different license and with the two selections a request can take the walk over
//! (every license of the account, and the ones a `resourceArns` list names).
//!
//! Nothing here waits for a span: the analysis an enrollment starts is made due by moving the
//! stored enrollment record back, so every condition holds however fast or loaded the host is.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_applicationinsights_ec2windowsbarleyservice as application_insights;
use service_com_amazonaws_ec2_amazonec2 as ec2;

use crate::harness::{
    call, emulator_with_engine, error_code, instance_arn, make_analysis_due, opt_in,
    record_licensed_instances, LicensedInstanceSpec, BILLING_SQL_SERVER_ENTERPRISE,
    BILLING_SQL_SERVER_STANDARD,
};

/// The sentence this service answers a `nextToken` it cannot resume with
/// (`crate::state::INVALID_NEXT_TOKEN_MESSAGE`), spelled out here rather than imported from the
/// implementation so a wrong wording cannot make this suite pass.
const INVALID_NEXT_TOKEN_MESSAGE: &str = "The value supplied for parameter nextToken is not valid.";

/// The resource group of the Application Insights application that watches every licensed
/// workload this suite records.
const RESOURCE_GROUP: &str = "page-boundary-sql";

/// The licensed instances this suite walks, by instance id and instance type, in the instance-id
/// order this reader reports and pages them in. Their ids sort ahead of every licensed instance
/// the harness starts an emulator with, so the first page of a walk over the whole account holds
/// these and the boundary falls among them.
const WALKED: &[(&str, &str)] = &[
    ("i-0a00000000000a001", "m5.2xlarge"),
    ("i-0a00000000000a003", "m5.xlarge"),
    ("i-0a00000000000a005", "r5.xlarge"),
    ("i-0a00000000000a007", "c5.2xlarge"),
];

/// The license that JOINS the account's inventory mid-walk: its instance id sorts between the
/// first instance of [`WALKED`] — the one the first page reports — and the second, so it joins
/// the selection BEHIND the boundary of every page size below.
const JOINER: (&str, &str) = ("i-0a00000000000a002", "m5.large");

/// One change to the stores the selection is swept from, applied between two pages of one walk.
type Change = fn(&Arc<engine::InMemoryEngine>);

/// The control: the inventory is untouched between the two pages.
fn nothing_changes(_engine: &Arc<engine::InMemoryEngine>) {}

/// A license the walk ALREADY REPORTED stops being one: Amazon EC2 stops the instance, which no
/// longer runs the workload the analysis reads.
fn the_reported_instance_stops(engine: &Arc<engine::InMemoryEngine>) {
    stop_instance(engine, WALKED[0].0);
}

/// The same license leaves through the OTHER store: the application that watched the workload
/// stops naming the instance, so the metric source reports no licensed product on it.
fn the_reported_instance_is_no_longer_watched(engine: &Arc<engine::InMemoryEngine>) {
    stop_watching(engine, WALKED[0].0);
}

/// A license JOINS the account's inventory behind the page boundary: a new instance, watched as
/// a licensed workload, whose instance id sorts before the license the resumed page starts at.
fn a_license_joins_behind_the_boundary(engine: &Arc<engine::InMemoryEngine>) {
    record_licensed_instances(
        engine,
        &[LicensedInstanceSpec::new(
            JOINER.0,
            JOINER.1,
            BILLING_SQL_SERVER_STANDARD,
            RESOURCE_GROUP,
        )],
    );
}

/// Both at once: one license leaves and another joins between the two pages.
fn one_leaves_and_one_joins(engine: &Arc<engine::InMemoryEngine>) {
    the_reported_instance_stops(engine);
    a_license_joins_behind_the_boundary(engine);
}

/// Stop the Amazon EC2 instance `instance_id` in the store that owns it, which is what makes it
/// run no analysed workload.
fn stop_instance(engine: &Arc<engine::InMemoryEngine>, instance_id: &str) {
    let state =
        ec2::state::service_state(&**engine).expect("the engine bears Amazon EC2's own state");
    let mut store = state.lock();
    let record = store
        .instances
        .get_mut(instance_id)
        .unwrap_or_else(|| panic!("Amazon EC2 must hold {instance_id} for it to be stopped"));
    record.state = ec2::state::InstanceStateName::Stopped;
}

/// Drop the Application Insights component that watches `instance_id`, the way an application
/// whose resource group no longer holds the instance would.
fn stop_watching(engine: &Arc<engine::InMemoryEngine>, instance_id: &str) {
    let state = application_insights::state::service_state(&**engine)
        .expect("the engine bears Application Insights' own state");
    let mut store = state.lock();
    let component = instance_arn(instance_id);
    let mut dropped = false;
    for application in store.applications.values_mut() {
        dropped |= application.components.remove(&component).is_some();
    }
    assert!(
        dropped,
        "an application must watch {instance_id} for the watch to be dropped"
    );
}

/// The licensed instances this suite records, beside the ones the harness already holds.
fn walked_licenses() -> Vec<LicensedInstanceSpec> {
    WALKED
        .iter()
        .map(|(instance_id, instance_type)| {
            LicensedInstanceSpec::new(
                instance_id,
                instance_type,
                BILLING_SQL_SERVER_ENTERPRISE,
                RESOURCE_GROUP,
            )
        })
        .collect()
}

/// An emulator whose account is enrolled, whose analysis is due, and whose inventory holds the
/// licenses above in the stores that own them.
async fn walked_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_engine();
    record_licensed_instances(&engine, &walked_licenses());
    opt_in(&router).await;
    // The instant the analysis an enrollment started comes due is derived from the stored
    // enrollment record, so the fixture moves that record back instead of waiting for the clock.
    make_analysis_due(&engine);
    (router, engine)
}

/// Read one page, asserting the call was served.
async fn read(
    router: &MultiServiceRouter,
    case: &str,
    selection: &Value,
    max_results: Option<usize>,
    token: Option<&str>,
) -> Value {
    let mut request = selection.clone();
    if let Some(size) = max_results {
        request["maxResults"] = json!(size);
    }
    if let Some(token) = token {
        request["nextToken"] = json!(token);
    }
    let (status, body) = call(router, "GetLicenseRecommendations", request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {request}, got {status}: {body}"
    );
    body
}

/// The resource ARN of every recommendation a page reports, in the order it reports them.
fn arns_of(case: &str, body: &Value) -> Vec<String> {
    body["licenseRecommendations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: licenseRecommendations must be a list, got {body}"))
        .iter()
        .map(|recommendation| {
            recommendation["resourceArn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every recommendation names its resource, got {body}")
                })
                .to_string()
        })
        .collect()
}

/// The `nextToken` a page handed out.
fn token_of(case: &str, body: &Value) -> String {
    body["nextToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a page of a longer sequence must hand out a nextToken, got {body}")
        })
        .to_string()
}

/// The selections the walks below are taken over: every license of the account, and the ones a
/// `resourceArns` list names — the licenses this suite records plus the one that joins later,
/// which the service holds none for when the token is minted and so selects nothing then.
fn selections() -> Vec<(&'static str, Value)> {
    let named: Vec<String> = WALKED
        .iter()
        .map(|(instance_id, _)| instance_arn(instance_id))
        .chain(std::iter::once(instance_arn(JOINER.0)))
        .collect();
    vec![
        ("every license of the account", json!({})),
        ("the licenses resourceArns names", json!({"resourceArns": named})),
    ]
}

/// A RESUMED WALK STARTS AT THE LICENCE ITS TOKEN NAMED: the selection is re-derived from the
/// account's live inventory on every call, so a page resumed with a `nextToken` reports exactly
/// the licenses the selection holds at or after the license that token named, in order and each
/// one once — whatever left or joined the inventory between the two pages.
#[tokio::test]
async fn a_resumed_walk_reports_the_licenses_from_the_boundary_its_token_named() {
    let changes: [(&str, Change); 5] = [
        ("nothing changes", nothing_changes),
        ("a reported license stops running", the_reported_instance_stops),
        (
            "a reported license is no longer watched",
            the_reported_instance_is_no_longer_watched,
        ),
        (
            "a license joins behind the boundary",
            a_license_joins_behind_the_boundary,
        ),
        ("one leaves and one joins", one_leaves_and_one_joins),
    ];

    for (selection_case, selection) in selections() {
        for page_size in [1_usize, 2] {
            for (change_case, change) in changes {
                let case =
                    format!("{selection_case} / maxResults={page_size} / {change_case}");
                let (router, engine) = walked_emulator().await;

                let everything = arns_of(&case, &read(&router, &case, &selection, None, None).await);
                assert!(
                    everything.len() > page_size + 1,
                    "case {case:?}: this fixture must hold more licenses than the first page \
                     reports for a resume to be observable, got {everything:?}"
                );
                let first = read(&router, &case, &selection, Some(page_size), None).await;
                assert_eq!(
                    arns_of(&case, &first),
                    everything[..page_size].to_vec(),
                    "case {case:?}: the first page must hold the first {page_size} license(s), \
                     got {first}"
                );
                let token = token_of(&case, &first);
                // The license the resumed page must start at — the one whose position shifts
                // whenever the inventory changes.
                let boundary = everything[page_size].clone();

                change(&engine);

                // The selection as it stands AFTER the change, read unpaged: what follows the
                // boundary is every member of it that sorts at or after that license.
                let after = arns_of(&case, &read(&router, &case, &selection, None, None).await);
                let expected: Vec<String> = after
                    .iter()
                    .filter(|resource_arn| **resource_arn >= boundary)
                    .cloned()
                    .collect();

                let mut rest: Vec<String> = Vec::new();
                let mut next_token = Some(token);
                let mut pages = 1_usize;
                while let Some(resume_at) = next_token.clone() {
                    let body = read(
                        &router,
                        &case,
                        &selection,
                        Some(page_size),
                        Some(&resume_at),
                    )
                    .await;
                    rest.extend(arns_of(&case, &body));
                    next_token = body["nextToken"].as_str().map(ToString::to_string);
                    pages += 1;
                    assert!(
                        pages <= after.len() + 2,
                        "case {case:?}: the walk must terminate, reached {rest:?} in {pages} pages"
                    );
                }

                assert_eq!(
                    rest, expected,
                    "case {case:?}: the resumed walk must report every license from {boundary:?} \
                     on, expected {expected:?}, got {rest:?}"
                );
                let walked: Vec<String> = everything[..page_size]
                    .iter()
                    .cloned()
                    .chain(rest.iter().cloned())
                    .collect();
                let unique: BTreeSet<&String> = walked.iter().collect();
                assert_eq!(
                    unique.len(),
                    walked.len(),
                    "case {case:?}: no license may be reported twice in one walk, got {walked:?}"
                );
            }
        }
    }
}

/// A selection that has SHRUNK past the position the page stopped at still resumes: the boundary
/// is the license the token named, so a walk over a selection that now holds fewer licenses than
/// the page already reported is answered with the licenses from that boundary on, rather than
/// refused with a token this very service minted.
#[tokio::test]
async fn a_selection_shrunk_past_the_position_still_resumes_at_its_boundary() {
    // The rows differ in HOW the license the first page reported left the selection, because
    // what shrinks the selection is the license leaving, not which store it left.
    let departures: [(&str, Change); 2] = [
        ("it stops running", the_reported_instance_stops),
        (
            "its application stops watching it",
            the_reported_instance_is_no_longer_watched,
        ),
    ];

    for (change_case, depart) in departures {
        let case = format!("two named licenses, the reported one leaves: {change_case}");
        let (router, engine) = walked_emulator().await;
        let selection = json!({"resourceArns": [
            instance_arn(WALKED[0].0),
            instance_arn(WALKED[1].0),
        ]});

        let everything = arns_of(&case, &read(&router, &case, &selection, None, None).await);
        assert_eq!(
            everything,
            vec![instance_arn(WALKED[0].0), instance_arn(WALKED[1].0)],
            "case {case:?}: the named licenses must both be reported for the shrink to be \
             observable, got {everything:?}"
        );
        let first = read(&router, &case, &selection, Some(1), None).await;
        let token = token_of(&case, &first);

        depart(&engine);

        let resumed = read(&router, &case, &selection, Some(1), Some(&token)).await;
        assert_eq!(
            arns_of(&case, &resumed),
            vec![instance_arn(WALKED[1].0)],
            "case {case:?}: the resumed page must report the license the token named, got \
             {resumed}"
        );
        assert!(
            resumed["nextToken"].is_null(),
            "case {case:?}: the last page of a walk carries no token, got {resumed}"
        );
    }
}

/// A token naming a license the selection NO LONGER HOLDS still resumes the walk this service
/// minted it for: the licenses are reported in instance-id order, so that order places the
/// walk's remainder even once the license the token named has left the analysis, and the read is
/// answered with the licenses that follow it rather than refused with a token this service
/// itself handed out.
///
/// The rows differ in which store the boundary license left through, because what the rule turns
/// on is the selection no longer holding it, not where it went.
#[tokio::test]
async fn a_token_whose_license_left_the_analysis_resumes_after_it() {
    let departures: [(&str, Change); 2] = [
        ("the boundary instance stops running", {
            fn stop(engine: &Arc<engine::InMemoryEngine>) {
                stop_instance(engine, WALKED[1].0);
            }
            stop
        }),
        ("the boundary instance is no longer watched", {
            fn unwatch(engine: &Arc<engine::InMemoryEngine>) {
                stop_watching(engine, WALKED[1].0);
            }
            unwatch
        }),
    ];

    for (case, depart) in departures {
        let (router, engine) = walked_emulator().await;
        let everything = arns_of(case, &read(&router, case, &json!({}), None, None).await);
        assert_eq!(
            everything.first().map(String::as_str),
            Some(instance_arn(WALKED[0].0).as_str()),
            "case {case:?}: this walk must start at {:?}, got {everything:?}",
            WALKED[0].0
        );
        let first = read(&router, case, &json!({}), Some(1), None).await;
        let token = token_of(case, &first);
        // The boundary the token names: the first license the page did NOT report, which is the
        // one that leaves the analysis below.
        let boundary = everything[1].clone();

        depart(&engine);

        // What the rest of the walk must report: the licenses the selection holds after the
        // departure that sort past that boundary, in order and each one once.
        let after = arns_of(case, &read(&router, case, &json!({}), None, None).await);
        let expected: Vec<String> = after
            .iter()
            .filter(|resource_arn| **resource_arn > boundary)
            .cloned()
            .collect();
        let resumed = read(
            &router,
            case,
            &json!({}),
            Some(everything.len()),
            Some(&token),
        )
        .await;
        assert_eq!(
            arns_of(case, &resumed),
            expected,
            "case {case:?}: the walk must end with the licenses after {boundary:?}, expected \
             {expected:?}, got {resumed}"
        );
        assert!(
            resumed["nextToken"].is_null(),
            "case {case:?}: the last page of a walk carries no token, got {resumed}"
        );
    }
}

/// A `nextToken` NO WALK of this service handed out is refused, whatever the inventory holds: a
/// token carries the fingerprint of the selection it was minted for, so a value carrying none
/// names no boundary of any walk and gets this service's one sentence for such a value.
#[tokio::test]
async fn a_token_no_walk_minted_is_refused() {
    let (router, _engine) = walked_emulator().await;

    for (case, token) in [
        ("a value that is not hex", "not-a-token".to_string()),
        ("hex of text no walk encoded", ::hex::encode("not-a-token")),
        (
            "the boundary instance's ARN, carried as the token itself",
            instance_arn(WALKED[1].0),
        ),
    ] {
        let (status, body) = call(
            &router,
            "GetLicenseRecommendations",
            json!({"maxResults": 1, "nextToken": token}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the value to be refused with 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValueException",
            "case {case:?}: expected InvalidParameterValueException, got {body}"
        );
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            INVALID_NEXT_TOKEN_MESSAGE,
            "case {case:?}: expected the one sentence this service refuses such a value with, \
             got {body}"
        );
        assert!(
            body["licenseRecommendations"].is_null(),
            "case {case:?}: a refused read reports no page at all, got {body}"
        );
    }
}
