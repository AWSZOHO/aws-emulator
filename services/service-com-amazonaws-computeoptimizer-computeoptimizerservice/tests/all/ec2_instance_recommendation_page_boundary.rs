// SPDX-License-Identifier: CC0-1.0

//! Paging `GetEC2InstanceRecommendations` ACROSS a change to the Amazon EC2 inventory its
//! selection is swept from.
//!
//! RULE: a reader whose selection is re-derived from live state on every call and reported in the
//! order of the identifier its page boundary names resumes a walk at the first resource of that
//! selection at or after the identifier its `nextToken` carries — so EVERY token it minted stays
//! resumable: a walk whose boundary resource has left the selection ends with the resources that
//! follow it in that order, which is an empty last page when it holds none, and only a value no
//! walk of this service handed out is refused.
//!
//! A refusal cannot carry that: the resource a token names is one the walk has not reported yet,
//! and the inventory it is swept from can stop holding it between two pages — the instance
//! stopped, went on its way out, or Amazon EC2 no longer holds its record at all — which would
//! leave a client unable to finish a walk this very service started, with instances after that
//! boundary still selected and never reported.
//!
//! The change made between two pages is made in the store that OWNS the instance — Amazon EC2's
//! own instance record — exactly as a client changing its inventory would.
//!
//! The rows span what the rule generalises over: WHAT happened to the boundary instance between
//! the two pages (nothing, it stopped, it went on its way out, its record left Amazon EC2's
//! store, and a departure with an arrival behind the boundary at once), crossed with the page
//! sizes that put the boundary at a different instance and with the two selections a request can
//! take the walk over (every analysed instance of the account, and the ones an `instanceArns`
//! list names).
//!
//! Nothing here waits for a span: the analysis an enrollment starts is made due by moving the
//! stored enrollment record back, so every condition holds however fast or loaded the host is.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2 as ec2;

use crate::harness::{
    call, emulator_with_engine, error_code, instance_arn, make_analysis_due, opt_in,
    record_analysed_instances, AnalysedInstanceSpec,
};

/// The sentence this service answers a `nextToken` it cannot resume with
/// (`crate::state::INVALID_NEXT_TOKEN_MESSAGE`), spelled out here rather than imported from the
/// implementation so a wrong wording cannot make this suite pass.
const INVALID_NEXT_TOKEN_MESSAGE: &str = "The value supplied for parameter nextToken is not valid.";

/// The analysed instances this suite walks, by instance id and instance type, in the instance-id
/// order this reader reports and pages them in.
const WALKED: &[(&str, &str)] = &[
    ("i-0c00000000000c001", "m5.2xlarge"),
    ("i-0c00000000000c003", "m5.xlarge"),
    ("i-0c00000000000c005", "r5.xlarge"),
    ("i-0c00000000000c007", "c5.2xlarge"),
];

/// The instance that JOINS the account's inventory mid-walk: its id sorts between the first
/// instance of [`WALKED`] and the second, so it joins the selection BEHIND the boundary of every
/// page size below.
const JOINER: (&str, &str) = ("i-0c00000000000c002", "m5.large");

/// How the boundary instance leaves the selection between two pages of one walk.
type Departure = fn(&Arc<engine::InMemoryEngine>, &str);

/// The control: Amazon EC2 holds the boundary instance exactly as it did.
fn nothing_happens(_engine: &Arc<engine::InMemoryEngine>, _instance_id: &str) {}

/// The instance is STOPPED: Compute Optimizer analyses the workload an instance runs, so a
/// stopped instance runs none and is no analysed resource.
fn stops(engine: &Arc<engine::InMemoryEngine>, instance_id: &str) {
    set_state(engine, instance_id, ec2::state::InstanceStateName::Stopped);
}

/// The instance is on its WAY OUT, the state a terminating instance passes through.
fn shuts_down(engine: &Arc<engine::InMemoryEngine>, instance_id: &str) {
    set_state(engine, instance_id, ec2::state::InstanceStateName::ShuttingDown);
}

/// Amazon EC2 no longer holds the instance AT ALL, the state its record reaches once a
/// terminated instance is dropped.
fn leaves_the_inventory(engine: &Arc<engine::InMemoryEngine>, instance_id: &str) {
    let state = ec2::state::service_state(&**engine).expect("the engine bears Amazon EC2's state");
    let mut store = state.lock();
    assert!(
        store.instances.remove(instance_id).is_some(),
        "Amazon EC2 must hold {instance_id} for its record to leave"
    );
}

/// Set the Amazon EC2 state of `instance_id` in the store that owns it.
fn set_state(
    engine: &Arc<engine::InMemoryEngine>,
    instance_id: &str,
    state_name: ec2::state::InstanceStateName,
) {
    let state = ec2::state::service_state(&**engine).expect("the engine bears Amazon EC2's state");
    let mut store = state.lock();
    let record = store
        .instances
        .get_mut(instance_id)
        .unwrap_or_else(|| panic!("Amazon EC2 must hold {instance_id} to move its state"));
    record.state = state_name;
}

/// One row of the table: what happened to the boundary instance between the two pages, and
/// whether an instance joined the inventory behind the boundary at the same time.
struct Change {
    /// What this row varies, for the assertion messages.
    case: &'static str,
    /// What happened to the boundary instance.
    departure: Departure,
    /// Whether [`JOINER`] joined the account's inventory as well.
    joins: bool,
}

/// The changes the swept inventory can undergo mid-walk.
fn changes() -> Vec<Change> {
    vec![
        Change {
            case: "nothing happens to the boundary instance",
            departure: nothing_happens,
            joins: false,
        },
        Change {
            case: "the boundary instance stops",
            departure: stops,
            joins: false,
        },
        Change {
            case: "the boundary instance goes on its way out",
            departure: shuts_down,
            joins: false,
        },
        Change {
            case: "the boundary instance's record leaves Amazon EC2's store",
            departure: leaves_the_inventory,
            joins: false,
        },
        Change {
            case: "the boundary instance stops while another joins behind the boundary",
            departure: stops,
            joins: true,
        },
    ]
}

/// The instances this suite records, each with the utilization its recommendation is computed
/// from, plus the ones `extra` names.
fn walked_instances(extra: &[(&str, &str)]) -> Vec<AnalysedInstanceSpec> {
    WALKED
        .iter()
        .chain(extra)
        .map(|(instance_id, instance_type)| {
            AnalysedInstanceSpec::new(instance_id, instance_type)
                .observing("Cpu", 22.5, 12.0)
                .observing("Memory", 31.0, 20.0)
        })
        .collect()
}

/// An emulator whose account is enrolled, whose analysis is due, and whose Amazon EC2 inventory
/// holds the instances above with their utilization published.
async fn walked_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_engine();
    record_analysed_instances(&engine, &walked_instances(&[]));
    opt_in(&router).await;
    // The instant the analysis an enrollment started comes due is derived from the stored
    // enrollment record, so the fixture moves that record back instead of waiting for the clock.
    make_analysis_due(&engine);
    (router, engine)
}

/// The two selections the walks below are taken over: every analysed instance of the account, and
/// the ones an `instanceArns` list names — the instances this suite records plus the one that
/// joins later, which the account does not run when the token is minted and so selects nothing
/// then.
fn selections() -> Vec<(&'static str, Value)> {
    let named: Vec<String> = WALKED
        .iter()
        .map(|(instance_id, _)| instance_arn(instance_id))
        .chain(std::iter::once(instance_arn(JOINER.0)))
        .collect();
    vec![
        ("every analysed instance", json!({})),
        (
            "the instances instanceArns names",
            json!({"instanceArns": named}),
        ),
    ]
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
    let (status, body) = call(router, "GetEC2InstanceRecommendations", request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {request}, got {status}: {body}"
    );
    body
}

/// The instance ARN of every recommendation a page reports, in the order it reports them.
fn arns_of(case: &str, body: &Value) -> Vec<String> {
    body["instanceRecommendations"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: instanceRecommendations must be a list, got {body}")
        })
        .iter()
        .map(|recommendation| {
            recommendation["instanceArn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every recommendation names its instance, got {body}")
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

/// A TOKEN THIS SERVICE MINTED ALWAYS RESUMES ITS WALK: the page a `nextToken` resumes reports
/// every instance the selection holds at or after the instance that token named, in order and
/// each one once — whatever became of that instance, and whatever else joined or left the
/// inventory, between the two pages.
#[tokio::test]
async fn a_resumed_walk_reports_the_instances_from_the_boundary_its_token_named() {
    for (selection_case, selection) in selections() {
        for page_size in [1_usize, 2] {
            for change in changes() {
                let case = format!("{selection_case} / maxResults={page_size} / {}", change.case);
                let (router, engine) = walked_emulator().await;

                let everything =
                    arns_of(&case, &read(&router, &case, &selection, None, None).await);
                assert_eq!(
                    everything.len(),
                    WALKED.len(),
                    "case {case:?}: this fixture must report every instance it records for a \
                     resume to be observable, got {everything:?}"
                );
                let first = read(&router, &case, &selection, Some(page_size), None).await;
                assert_eq!(
                    arns_of(&case, &first),
                    everything[..page_size].to_vec(),
                    "case {case:?}: the first page must hold the first {page_size} instance(s), \
                     got {first}"
                );
                let token = token_of(&case, &first);
                // The instance the token named: the first one this walk has NOT reported, and the
                // one the change below is made to.
                let boundary = everything[page_size].clone();
                let boundary_instance = WALKED[page_size].0;

                (change.departure)(&engine, boundary_instance);
                if change.joins {
                    record_analysed_instances(&engine, &walked_instances(&[JOINER]));
                    // The fixture rewrites every record it holds, so the departure is re-applied
                    // to the instance it was made to.
                    (change.departure)(&engine, boundary_instance);
                }

                // The selection as it stands AFTER the change, read unpaged: what the resumed
                // walk must report is every member of it at or after the boundary.
                let after = arns_of(&case, &read(&router, &case, &selection, None, None).await);
                let expected: Vec<String> = after
                    .iter()
                    .filter(|instance_arn| **instance_arn >= boundary)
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
                    "case {case:?}: the resumed walk must report every instance from {boundary:?} \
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
                    "case {case:?}: no instance may be reported twice in one walk, got {walked:?}"
                );
            }
        }
    }
}

/// A WALK THE SELECTION HAS RUN PAST ENDS WITH AN EMPTY LAST PAGE: when the boundary instance and
/// every instance behind it have left the selection, what follows that boundary is nothing, which
/// is reported as the empty final page and no token — not as a refusal of a token this service
/// itself handed out.
///
/// The rows differ in how the instances left, because what the rule turns on is the selection no
/// longer holding them.
#[tokio::test]
async fn a_walk_whose_remainder_emptied_ends_with_an_empty_last_page() {
    let departures: [(&str, Departure); 3] = [
        ("they stop", stops),
        ("they go on their way out", shuts_down),
        ("their records leave Amazon EC2's store", leaves_the_inventory),
    ];

    for (case, depart) in departures {
        let (router, engine) = walked_emulator().await;
        let everything = arns_of(case, &read(&router, case, &json!({}), None, None).await);
        let first = read(&router, case, &json!({}), Some(1), None).await;
        let token = token_of(case, &first);
        assert_eq!(
            arns_of(case, &first),
            everything[..1].to_vec(),
            "case {case:?}: the first page must hold the first instance, got {first}"
        );

        // Everything the walk had not reported leaves the selection.
        for (instance_id, _) in &WALKED[1..] {
            depart(&engine, instance_id);
        }

        let resumed = read(&router, case, &json!({}), Some(1), Some(&token)).await;
        assert_eq!(
            arns_of(case, &resumed),
            Vec::<String>::new(),
            "case {case:?}: nothing follows the boundary, so the last page is empty, got {resumed}"
        );
        assert!(
            resumed["nextToken"].is_null(),
            "case {case:?}: the last page of a walk carries no token, got {resumed}"
        );
    }
}

/// A `nextToken` NO WALK of this reader handed out is still refused, with this service's one
/// sentence for such a value: a token carries the fingerprint of the selection it was minted for,
/// and an instance's ARN is not a token.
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
            "GetEC2InstanceRecommendations",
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
            "case {case:?}: expected the one sentence this service refuses such a value with, got \
             {body}"
        );
        assert!(
            body["instanceRecommendations"].is_null(),
            "case {case:?}: a refused read reports no page at all, got {body}"
        );
    }
}
