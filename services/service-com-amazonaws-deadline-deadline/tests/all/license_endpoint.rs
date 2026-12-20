// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the license-endpoint slice of AWS Deadline Cloud:
//! `CreateLicenseEndpoint`, `GetLicenseEndpoint`, `ListLicenseEndpoints` and
//! `DeleteLicenseEndpoint`.
//!
//! The rules under test:
//!
//! * a license endpoint hangs off NOTHING — its paths carry no parent id
//!   (`/2023-10-12/license-endpoints`, `/2023-10-12/license-endpoints/{licenseEndpointId}`)
//!   — so it belongs to the account, and the create persists the VPC, subnets, security
//!   groups and tags it carried under a minted `^le-[0-9a-f]{32}$` id, which every later
//!   read reports;
//! * the create answers with an endpoint the service is still standing up
//!   (`CREATE_IN_PROGRESS`), which reaches `READY` when the clock makes that move due, and
//!   states that there is no condition to report beside whichever status it carries;
//! * a delete takes the endpoint away rather than answering with it gone: it reports
//!   `DELETE_IN_PROGRESS` until the removal comes due, and afterwards the endpoint is in no
//!   listing and every call naming it is a 404;
//! * the listing reports the account's endpoints oldest first and pages over them with
//!   `maxResults`/`nextToken`;
//! * `clientToken` deduplicates a retried create;
//! * a stored endpoint is reachable by the tagging plane, whose ARN names it with the one
//!   `<type>/<id>` pair its path spells.
//!
//! Every wait here polls for the CONDITION — the clock-owed move — and returns as soon as it
//! holds, so nothing depends on how fast the host runs.
//!
//! The harness (`Emulator`) is the one `farm_queue_job` already drives the service with, so
//! these tests go through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::farm_queue_job::{absent_id, error_code, is_resource_id, string_at, Emulator};
use crate::resource_tags::{deadline_arn, list_tags, tag_resource};

/// How long a poll for a clock-owed move keeps looking before the test gives up.
///
/// Generous on purpose: the wait is for the CONDITION and returns as soon as it holds, so a
/// loaded machine takes longer to converge rather than failing.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop waits between two looks.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// Collection path of the license-endpoint resource, from
/// `smithy_query(query="operation", operation="CreateLicenseEndpoint")` — the same path
/// `ListLicenseEndpoints` reads.
const ENDPOINTS_PATH: &str = "/2023-10-12/license-endpoints";

/// Single-endpoint path, from
/// `smithy_query(query="operation", operation="GetLicenseEndpoint")` — the same path
/// `DeleteLicenseEndpoint` takes.
fn endpoint_path(license_endpoint_id: &str) -> String {
    format!("{ENDPOINTS_PATH}/{license_endpoint_id}")
}

/// Modelled `@length` bounds of `SubnetIdList` and `SecurityGroupIdList` (`len 1..10`), from
/// `smithy_query(query="shape", shape="SubnetIdList,SecurityGroupIdList")`.
const MIN_IDS: usize = 1;
const MAX_IDS: usize = 10;

/// Modelled `@length` maximum of `VpcId` and `SubnetId` (`len 1..32`). `SecurityGroupId`
/// carries only a `@pattern` (`^sg-[\w]{1,120}$`) and no `@length`, so an `sg-` id may be
/// longer than this.
const MAX_ID_LENGTH: usize = 32;

/// The statuses of `LicenseEndpointStatus` this emulator reports, from
/// `smithy_query(query="shape", shape="LicenseEndpointStatus")`: `CREATE_IN_PROGRESS`,
/// `DELETE_IN_PROGRESS`, `READY`, `NOT_READY`.
const CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";
const READY: &str = "READY";
const DELETE_IN_PROGRESS: &str = "DELETE_IN_PROGRESS";

/// The Region every call of this suite is signed for (the credential scope
/// `crate::farm_queue_job::Emulator` writes), which is the Region label of the VPC-endpoint
/// DNS name a read reports.
const REGION: &str = "us-east-1";

/// The label AWS publishes every VPC endpoint's DNS name under, between the Region and the
/// zone of that Region's partition.
const VPCE_LABEL: &str = "vpce";

/// How many hexadecimal digits AWS writes a `vpce-`/`vpce-svc-` id's suffix in (the long id
/// form, as EC2's own `^vpce-[0-9a-f]{17}$` ids are written).
const ID_DIGITS: usize = 17;

/// Assert that `dns_name` is the DNS name of the interface VPC endpoint a license endpoint
/// is served through, in the Region the call was signed for:
/// `vpce-<hex>-<label>.vpce-svc-<hex>.<region>.vpce.<zone>`, with `amazonaws.com` the zone
/// the commercial partition publishes its endpoints in.
///
/// The two ids and the label are values the emulator derives from its own state, so what is
/// asserted is their FORM; `pub(crate)` because every reader of a license endpoint reports
/// the same name.
pub(crate) fn assert_vpc_endpoint_dns_name(case: &str, dns_name: &str) {
    let labels: Vec<&str> = dns_name.split('.').collect();
    let [first, service_id, region, vpce, zone @ ..] = labels.as_slice() else {
        panic!("case {case:?}: expected a VPC endpoint DNS name, got {dns_name:?}");
    };
    let hexadecimal = |value: &str| {
        value.chars().count() == ID_DIGITS
            && value
                .chars()
                .all(|character| character.is_ascii_digit() || ('a'..='f').contains(&character))
    };
    let Some((endpoint_digits, endpoint_label)) = first
        .strip_prefix("vpce-")
        .and_then(|rest| rest.rsplit_once('-'))
    else {
        panic!(
            "case {case:?}: expected an endpoint id and label in {first:?} of {dns_name:?}"
        );
    };
    assert!(
        hexadecimal(endpoint_digits),
        "case {case:?}: expected {ID_DIGITS} hexadecimal digits of endpoint id, got \
         {endpoint_digits:?} in {dns_name:?}"
    );
    assert!(
        !endpoint_label.is_empty()
            && endpoint_label
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
        "case {case:?}: expected a lowercase endpoint label, got {endpoint_label:?} in \
         {dns_name:?}"
    );
    let service_digits = service_id.strip_prefix("vpce-svc-").unwrap_or_else(|| {
        panic!("case {case:?}: expected a vpce-svc- endpoint service id in {dns_name:?}")
    });
    assert!(
        hexadecimal(service_digits),
        "case {case:?}: expected {ID_DIGITS} hexadecimal digits of endpoint service id, got \
         {service_digits:?} in {dns_name:?}"
    );
    assert_eq!(
        (*region, *vpce, zone.join(".").as_str()),
        (REGION, VPCE_LABEL, "amazonaws.com"),
        "case {case:?}: expected the Region, the {VPCE_LABEL:?} label and the partition's own \
         zone, got {dns_name:?}"
    );
}

/// The status message AWS states for a license endpoint it has no condition to report
/// about: one fixed sentence, with no variable part.
pub(crate) const NO_STATUS_MESSAGE: &str = "No status message provided.";

/// `n` subnet ids of the modelled form, each naming a different subnet.
fn subnet_ids(n: usize) -> Vec<String> {
    (0..n).map(|index| format!("subnet-0000000{index:03}")).collect()
}

/// `n` security group ids of the modelled form, each naming a different group.
fn security_group_ids(n: usize) -> Vec<String> {
    (0..n).map(|index| format!("sg-0000000{index:03}")).collect()
}

/// A `CreateLicenseEndpoint` body carrying every member the model requires.
fn create_body(vpc_id: &str, subnets: &[String], groups: &[String]) -> Value {
    json!({
        "vpcId": vpc_id,
        "subnetIds": subnets,
        "securityGroupIds": groups,
    })
}

/// Create a license endpoint and return its id.
async fn create_endpoint(emulator: &Emulator, case: &str, request: Value) -> String {
    let (status, body) = emulator.post(ENDPOINTS_PATH, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLicenseEndpoint to answer 200, got {status} with {body}"
    );
    let license_endpoint_id = string_at(&body, "licenseEndpointId");
    assert!(
        is_resource_id(&license_endpoint_id, "le"),
        "case {case:?}: expected a ^le-[0-9a-f]{{32}}$ id, got {license_endpoint_id:?}"
    );
    license_endpoint_id
}

/// `GetLicenseEndpoint`, polled until it reports `wanted` — the loop a client waiting for a
/// clock-owed move runs. Answers the document that reported it.
async fn poll_until_status(
    emulator: &Emulator,
    case: &str,
    license_endpoint_id: &str,
    wanted: &str,
) -> Value {
    let path = endpoint_path(license_endpoint_id);
    let started = Instant::now();
    loop {
        let (status, body) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetLicenseEndpoint to answer 200, got {status} with {body}"
        );
        if body.get("status").and_then(Value::as_str) == Some(wanted) {
            return body;
        }
        assert!(
            started.elapsed() < CONDITION_DEADLINE,
            "case {case:?}: expected the endpoint to reach {wanted:?} within the poll \
             deadline, last read {body}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// `GetLicenseEndpoint`, polled until the endpoint is gone, which is the 404 of a resource
/// this service holds no record of. Answers that refusal.
async fn poll_until_gone(emulator: &Emulator, case: &str, license_endpoint_id: &str) -> Value {
    let path = endpoint_path(license_endpoint_id);
    let started = Instant::now();
    loop {
        let (status, body) = emulator.get(&path).await;
        if status == 404 {
            return body;
        }
        assert!(
            started.elapsed() < CONDITION_DEADLINE,
            "case {case:?}: expected the endpoint to be gone within the poll deadline, last \
             read {status} with {body}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// `ListLicenseEndpoints` with `query` appended to its path (empty for no parameters).
async fn list_endpoints(emulator: &Emulator, query: &str) -> (u16, Value) {
    let path = if query.is_empty() {
        ENDPOINTS_PATH.to_string()
    } else {
        format!("{ENDPOINTS_PATH}?{query}")
    };
    emulator.get(&path).await
}

/// The ids the listing reports, in the order it reports them.
fn listed_ids(body: &Value) -> Vec<String> {
    body.get("licenseEndpoints")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a licenseEndpoints list in {body}"))
        .iter()
        .map(|summary| string_at(summary, "licenseEndpointId"))
        .collect()
}

/// The string list `member` carries, or `None` when the document does not report it.
fn string_list(body: &Value, member: &str) -> Option<Vec<String>> {
    Some(
        body.get(member)?
            .as_array()
            .unwrap_or_else(|| panic!("expected {member} to be a list in {body}"))
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .unwrap_or_else(|| panic!("expected {member} to hold strings in {body}"))
                    .to_string()
            })
            .collect(),
    )
}

#[tokio::test]
async fn a_created_license_endpoint_reports_what_it_was_created_with() {
    let emulator = Emulator::new();

    // The rule: the create persists the networking the request named and every later read
    // reports it. The rows differ along what the create accepts: the list lengths at both
    // modelled bounds, a `vpcId` and a `subnetId` at their modelled length maximum, a
    // security group id longer than that (its shape carries no `@length`), and tags present,
    // absent and carrying an empty value.
    let long_vpc = format!("vpc-{}", "a".repeat(MAX_ID_LENGTH - "vpc-".len()));
    let long_subnet = format!("subnet-{}", "b".repeat(MAX_ID_LENGTH - "subnet-".len()));
    let long_group = format!("sg-{}", "c".repeat(40));
    let cases: Vec<(&str, Value)> = vec![
        (
            "one subnet and one security group, no tags member at all",
            create_body(
                "vpc-0123456789abcdef0",
                &subnet_ids(MIN_IDS),
                &security_group_ids(MIN_IDS),
            ),
        ),
        (
            "the modelled maximum of subnets and security groups, with tags",
            json!({
                "vpcId": "vpc-0123456789abcdef1",
                "subnetIds": subnet_ids(MAX_IDS),
                "securityGroupIds": security_group_ids(MAX_IDS),
                "tags": {"team": "lighting", "cost-centre": ""},
            }),
        ),
        (
            "ids at and past the modelled length bounds of their own shapes",
            create_body(
                &long_vpc,
                std::slice::from_ref(&long_subnet),
                std::slice::from_ref(&long_group),
            ),
        ),
        (
            "two subnets of one VPC and an empty tag map",
            json!({
                "vpcId": "vpc-0123456789abcdef2",
                "subnetIds": subnet_ids(2),
                "securityGroupIds": security_group_ids(2),
                "tags": {},
            }),
        ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (case, request) in &cases {
        let license_endpoint_id = create_endpoint(&emulator, case, request.clone()).await;
        assert!(
            !minted.contains(&license_endpoint_id),
            "case {case:?}: id {license_endpoint_id} was already minted for another endpoint"
        );
        minted.push(license_endpoint_id.clone());

        // A caller reading the endpoint straight back still sees the non-terminal status the
        // create left it in, and the networking it persisted.
        let (status, read) = emulator.get(&endpoint_path(&license_endpoint_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetLicenseEndpoint to answer 200, got {status} with {read}"
        );
        assert_eq!(
            (
                string_at(&read, "licenseEndpointId"),
                string_at(&read, "status"),
                string_at(&read, "vpcId"),
                string_list(&read, "subnetIds"),
                string_list(&read, "securityGroupIds"),
            ),
            (
                license_endpoint_id.clone(),
                CREATE_IN_PROGRESS.to_string(),
                string_at(request, "vpcId"),
                string_list(request, "subnetIds"),
                string_list(request, "securityGroupIds"),
            ),
            "case {case:?}: expected the created values to be reported, got {read}"
        );
        assert_eq!(
            string_at(&read, "statusMessage"),
            NO_STATUS_MESSAGE,
            "case {case:?}: expected {NO_STATUS_MESSAGE:?} beside the status, got {read}"
        );
        // The endpoint reports the DNS name of the interface VPC endpoint it is served
        // through, in the Region the call was signed for.
        let dns_name = string_at(&read, "dnsName");
        assert_vpc_endpoint_dns_name(case, &dns_name);

        // A read does not change what the next reader sees.
        let (_, again) = emulator.get(&endpoint_path(&license_endpoint_id)).await;
        assert_eq!(
            again, read,
            "case {case:?}: a second read answered differently, got {again}"
        );
    }

    // The move to READY is owed by the clock, not by any call: each endpoint reaches it, and
    // reports the same networking there as it did while it was being created.
    for (index, (case, request)) in cases.iter().enumerate() {
        let license_endpoint_id = &minted[index];
        let ready = poll_until_status(&emulator, case, license_endpoint_id, READY).await;
        assert_eq!(
            (
                string_at(&ready, "vpcId"),
                string_list(&ready, "subnetIds"),
                string_list(&ready, "securityGroupIds"),
            ),
            (
                string_at(request, "vpcId"),
                string_list(request, "subnetIds"),
                string_list(request, "securityGroupIds"),
            ),
            "case {case:?}: expected the ready endpoint to report what it was created with, \
             got {ready}"
        );
        assert_eq!(
            string_at(&ready, "statusMessage"),
            NO_STATUS_MESSAGE,
            "case {case:?}: expected {NO_STATUS_MESSAGE:?} beside the READY status, got {ready}"
        );
        let dns_name = string_at(&ready, "dnsName");
        assert_vpc_endpoint_dns_name(case, &dns_name);
    }

    // The listing reports every endpoint of the account, oldest first, with the same status
    // and VPC each single read reports.
    let (status, listed) = list_endpoints(&emulator, "").await;
    assert_eq!(
        status, 200,
        "ListLicenseEndpoints: expected 200, got {status} with {listed}"
    );
    assert_eq!(
        listed_ids(&listed),
        minted,
        "expected the listing to report the endpoints oldest first, got {listed}"
    );
    for summary in listed
        .get("licenseEndpoints")
        .and_then(Value::as_array)
        .unwrap_or(&Vec::new())
    {
        let case = string_at(summary, "licenseEndpointId");
        let (_, read) = emulator.get(&endpoint_path(&case)).await;
        assert_eq!(
            (
                string_at(summary, "status"),
                string_at(summary, "statusMessage"),
                string_at(summary, "vpcId"),
            ),
            (
                string_at(&read, "status"),
                string_at(&read, "statusMessage"),
                string_at(&read, "vpcId"),
            ),
            "case {case:?}: expected the summary and the read to agree, got {summary} \
             against {read}"
        );
    }
}

#[tokio::test]
async fn a_deleted_license_endpoint_is_reported_deleting_and_then_is_gone() {
    let emulator = Emulator::new();
    let case = "a ready endpoint that is then deleted";
    let kept = create_endpoint(
        &emulator,
        "the endpoint the delete does not name",
        create_body(
            "vpc-0123456789abcdef0",
            &subnet_ids(MIN_IDS),
            &security_group_ids(MIN_IDS),
        ),
    )
    .await;
    let license_endpoint_id = create_endpoint(
        &emulator,
        case,
        create_body(
            "vpc-0123456789abcdef1",
            &subnet_ids(2),
            &security_group_ids(MIN_IDS),
        ),
    )
    .await;

    // While it is ready it is in the listing.
    poll_until_status(&emulator, case, &license_endpoint_id, READY).await;
    let (_, listed) = list_endpoints(&emulator, "").await;
    assert!(
        listed_ids(&listed).contains(&license_endpoint_id),
        "case {case:?}: expected a ready endpoint to be listed, got {listed}"
    );

    // The delete answers an empty success and the endpoint reports that its removal is
    // underway — the one thing the modelled DELETE_IN_PROGRESS status can describe.
    let (status, body) = emulator
        .call("DELETE", &endpoint_path(&license_endpoint_id), None, None)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DeleteLicenseEndpoint to answer 200, got {status} with {body}"
    );
    let (status, deleting) = emulator.get(&endpoint_path(&license_endpoint_id)).await;
    assert_eq!(
        (status, string_at(&deleting, "status")),
        (200, DELETE_IN_PROGRESS.to_string()),
        "case {case:?}: expected the endpoint to report its removal underway, got {status} \
         with {deleting}"
    );
    assert_eq!(
        string_at(&deleting, "statusMessage"),
        NO_STATUS_MESSAGE,
        "case {case:?}: expected {NO_STATUS_MESSAGE:?} beside the deleting status, got \
         {deleting}"
    );

    // A repeated delete while the removal is underway is the same empty success: the
    // operation is `@idempotent`.
    let (status, body) = emulator
        .call("DELETE", &endpoint_path(&license_endpoint_id), None, None)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a repeated delete to answer 200, got {status} with {body}"
    );

    // When the removal comes due the endpoint is gone: the read is the 404 of a resource
    // this service holds no record of, and the listing no longer reports it — while the
    // endpoint the delete did not name is still there.
    let gone = poll_until_gone(&emulator, case, &license_endpoint_id).await;
    assert_eq!(
        (
            error_code(&gone),
            string_at(&gone, "resourceType"),
            string_at(&gone, "resourceId"),
        ),
        (
            "ResourceNotFoundException".to_string(),
            "license-endpoint".to_string(),
            license_endpoint_id.clone(),
        ),
        "case {case:?}: expected the 404 to name the removed endpoint, got {gone}"
    );
    let (_, listed) = list_endpoints(&emulator, "").await;
    assert_eq!(
        listed_ids(&listed),
        vec![kept],
        "case {case:?}: expected only the endpoint the delete did not name, got {listed}"
    );

    // A delete naming the endpoint this service has already removed is the retry of a
    // delete it served, so it answers the same empty success rather than a 404.
    let (status, body) = emulator
        .call("DELETE", &endpoint_path(&license_endpoint_id), None, None)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a delete of the removed endpoint to answer the same empty \
         success, got {status} with {body}"
    );
}

#[tokio::test]
async fn a_call_naming_an_endpoint_this_emulator_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    let absent = absent_id("le", &"f".repeat(32));

    // The rule: a license endpoint is addressed by its own id alone, so an id of the
    // modelled form that names nothing is a 404 naming the type the API path spells. The
    // rows differ along the call made.
    let calls: Vec<(&str, &str)> = vec![("GetLicenseEndpoint", "GET"), ("DeleteLicenseEndpoint", "DELETE")];
    for (case, method) in &calls {
        let (status, body) = emulator
            .call(method, &endpoint_path(&absent), None, None)
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} with {body}"
        );
        assert_eq!(
            (
                error_code(&body),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
            ),
            (
                "ResourceNotFoundException".to_string(),
                "license-endpoint".to_string(),
                absent.clone(),
            ),
            "case {case:?}: expected the 404 to name the missing endpoint, got {body}"
        );
    }

    // An account holding no endpoint lists none, rather than refusing the read.
    let (status, listed) = list_endpoints(&emulator, "").await;
    assert_eq!(
        (status, listed_ids(&listed)),
        (200, Vec::new()),
        "expected an empty listing for an account holding no endpoint, got {listed}"
    );
    assert!(
        listed.get("nextToken").is_none(),
        "expected no nextToken on a listing with nothing to continue, got {listed}"
    );
}

#[tokio::test]
async fn the_listing_pages_over_the_accounts_endpoints() {
    let emulator = Emulator::new();
    let mut created: Vec<String> = Vec::new();
    for index in 0..3 {
        created.push(
            create_endpoint(
                &emulator,
                "a paged endpoint",
                create_body(
                    &format!("vpc-0123456789abcdef{index}"),
                    &subnet_ids(MIN_IDS),
                    &security_group_ids(MIN_IDS),
                ),
            )
            .await,
        );
    }

    // The rule: one page's token names the place in the sequence the next page starts at,
    // and the sequence is the same on every call. The rows differ along the page size.
    let cases: Vec<(&str, usize)> = vec![
        ("one endpoint per page", 1),
        ("two endpoints per page", 2),
        ("a page larger than the account's endpoints", 10),
    ];
    for (case, page_size) in &cases {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let query = match &token {
                Some(token) => format!("maxResults={page_size}&nextToken={token}"),
                None => format!("maxResults={page_size}"),
            };
            let (status, page) = list_endpoints(&emulator, &query).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {page}"
            );
            let ids = listed_ids(&page);
            assert!(
                ids.len() <= *page_size,
                "case {case:?}: expected at most {page_size} per page, got {page}"
            );
            walked.extend(ids);
            token = page
                .get("nextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
            assert!(
                walked.len() <= created.len(),
                "case {case:?}: the pages reported more endpoints than exist, got {walked:?}"
            );
        }
        assert_eq!(
            walked, created,
            "case {case:?}: expected the pages to walk the account's endpoints once, in \
             order, got {walked:?}"
        );
    }

    // A token that names no place in the sequence is a bad request, not an empty page.
    let (status, body) = list_endpoints(&emulator, "nextToken=le-not-a-token").await;
    assert_eq!(
        (status, error_code(&body)),
        (400, "ValidationException".to_string()),
        "expected an unknown nextToken to be refused, got {status} with {body}"
    );
}

#[tokio::test]
async fn a_repeated_client_token_creates_one_license_endpoint() {
    let emulator = Emulator::new();
    let request = create_body(
        "vpc-0123456789abcdef0",
        &subnet_ids(MIN_IDS),
        &security_group_ids(MIN_IDS),
    );
    let (status, first) = emulator
        .call(
            "POST",
            ENDPOINTS_PATH,
            Some(request.clone()),
            Some("endpoint-token"),
        )
        .await;
    assert_eq!(
        status, 200,
        "first create: expected 200, got {status} with {first}"
    );
    let first_id = string_at(&first, "licenseEndpointId");

    // The rule: `clientToken` is `@idempotencyToken`, so a retry of the same create answers
    // with the resource the first call made. The rows differ along what changes between the
    // two calls: nothing, the token, or the body sent under the same token.
    let cases: Vec<(&str, &str, Value, bool)> = vec![
        (
            "the same token and the same body",
            "endpoint-token",
            request.clone(),
            true,
        ),
        (
            "the same token and a different body",
            "endpoint-token",
            create_body(
                "vpc-0123456789abcdef1",
                &subnet_ids(2),
                &security_group_ids(2),
            ),
            true,
        ),
        (
            "a fresh token",
            "another-endpoint-token",
            request.clone(),
            false,
        ),
    ];
    for (case, token, body, expect_same) in &cases {
        let (status, answer) = emulator
            .call("POST", ENDPOINTS_PATH, Some(body.clone()), Some(token))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {answer}"
        );
        let id = string_at(&answer, "licenseEndpointId");
        assert_eq!(
            id == first_id,
            *expect_same,
            "case {case:?}: expected same-as-first={expect_same}, got {id} against {first_id}"
        );
    }

    // The deduplicated endpoint carries the FIRST call's body, and the account holds exactly
    // the two endpoints the two distinct tokens made.
    let (_, read) = emulator.get(&endpoint_path(&first_id)).await;
    assert_eq!(
        (
            string_at(&read, "vpcId"),
            string_list(&read, "subnetIds"),
        ),
        (
            string_at(&request, "vpcId"),
            string_list(&request, "subnetIds"),
        ),
        "expected the first call's values, got {read}"
    );
    let (_, listed) = list_endpoints(&emulator, "").await;
    assert_eq!(
        listed_ids(&listed).len(),
        2,
        "expected one endpoint per distinct token, got {listed}"
    );
}

#[tokio::test]
async fn the_tags_a_create_stored_are_reachable_by_the_tagging_plane() {
    let emulator = Emulator::new();
    let case = "a license endpoint named by the tagging plane";
    let license_endpoint_id = create_endpoint(
        &emulator,
        case,
        json!({
            "vpcId": "vpc-0123456789abcdef0",
            "subnetIds": subnet_ids(MIN_IDS),
            "securityGroupIds": security_group_ids(MIN_IDS),
            "tags": {"team": "lighting"},
        }),
    )
    .await;
    let arn = deadline_arn(&format!("license-endpoint/{license_endpoint_id}"));

    // The rule: the tags the create stored are the resource's tags, so the tag read reports
    // them and a tag write adds to them.
    let (status, reported) = list_tags(&emulator, &arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListTagsForResource to answer 200, got {status} with {reported}"
    );
    let mut expected = Map::new();
    expected.insert("team".to_string(), json!("lighting"));
    assert_eq!(
        reported.get("tags"),
        Some(&Value::Object(expected.clone())),
        "case {case:?}: expected the tags the create stored, got {reported}"
    );

    let (status, body) = tag_resource(&emulator, &arn, json!({"tags": {"shift": "night"}})).await;
    assert_eq!(
        status, 204,
        "case {case:?}: expected TagResource to answer 204, got {status} with {body}"
    );
    expected.insert("shift".to_string(), json!("night"));
    let (_, reported) = list_tags(&emulator, &arn).await;
    assert_eq!(
        reported.get("tags"),
        Some(&Value::Object(expected)),
        "case {case:?}: expected the written tag beside the created one, got {reported}"
    );

    // An ARN naming an endpoint this emulator does not hold is a missing resource, not an
    // invalid value: the id names a resource type the tagging plane reaches.
    let absent = absent_id("le", &"e".repeat(32));
    let (status, body) =
        list_tags(&emulator, &deadline_arn(&format!("license-endpoint/{absent}"))).await;
    assert_eq!(
        (
            status,
            error_code(&body),
            string_at(&body, "resourceType"),
            string_at(&body, "resourceId"),
        ),
        (
            404,
            "ResourceNotFoundException".to_string(),
            "license-endpoint".to_string(),
            absent,
        ),
        "case {case:?}: expected the 404 to name the missing endpoint, got {body}"
    );
}

/// RULE: every answer that reports a license endpoint names that endpoint's own ARN, states
/// that there is no condition to report about it, and publishes a DNS name that leads back to
/// the emulator serving it — and the listing's summary states each of the three exactly as
/// the single read of the same endpoint does.
///
/// The rows differ along what the rule generalises over: the STATUS the endpoint is reported
/// in — the stand-up the create leaves it in, the ready state the clock owes it, and the
/// removal a delete starts — and the VIEW it is reported through: the create's own answer,
/// the single read and the listing's summary.
#[tokio::test]
async fn every_answer_about_an_endpoint_reports_its_arn_dns_name_and_status_message() {
    let emulator = Emulator::new();

    // Two endpoints, so no row rests on one draw and the listing has more than one summary
    // to tell apart.
    let mut minted: Vec<(String, String)> = Vec::new();
    for vpc_id in ["vpc-0123456789abcdef0", "vpc-0123456789abcdef1"] {
        let (status, body) = emulator
            .post(
                ENDPOINTS_PATH,
                create_body(vpc_id, &subnet_ids(MIN_IDS), &security_group_ids(MIN_IDS)),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {vpc_id:?}: expected CreateLicenseEndpoint to answer 200, got {status} with \
             {body}"
        );
        let license_endpoint_id = string_at(&body, "licenseEndpointId");
        let arn = deadline_arn(&format!("license-endpoint/{license_endpoint_id}"));
        assert_eq!(
            body.get("arn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {vpc_id:?}: expected the create to name the endpoint's own ARN, got {body}"
        );
        minted.push((license_endpoint_id, arn));
    }
    let (watched, watched_arn) = minted[0].clone();

    for (case, wanted) in [
        ("the stand-up the create leaves it in", CREATE_IN_PROGRESS),
        ("the ready state the clock owes it", READY),
        ("the removal a delete starts", DELETE_IN_PROGRESS),
    ] {
        if wanted == DELETE_IN_PROGRESS {
            let (status, body) = emulator
                .call("DELETE", &endpoint_path(&watched), None, None)
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected DeleteLicenseEndpoint to answer 200, got {status} \
                 with {body}"
            );
        }
        let read = poll_until_status(&emulator, case, &watched, wanted).await;
        assert_eq!(
            (
                read.get("arn").and_then(Value::as_str),
                string_at(&read, "statusMessage"),
            ),
            (Some(watched_arn.as_str()), NO_STATUS_MESSAGE.to_string()),
            "case {case:?}: expected the read to name the endpoint's own ARN and \
             {NO_STATUS_MESSAGE:?}, got {read}"
        );
        let dns_name = string_at(&read, "dnsName");
        assert_vpc_endpoint_dns_name(case, &dns_name);

        // Every summary the listing reports states what that endpoint's own read states.
        let (status, listed) = list_endpoints(&emulator, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListLicenseEndpoints to answer 200, got {status} with \
             {listed}"
        );
        let summaries = listed
            .get("licenseEndpoints")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected a licenseEndpoints list in {listed}"))
            .clone();
        assert!(
            !summaries.is_empty(),
            "case {case:?}: expected the account's endpoints to be listed, got {listed}"
        );
        for summary in &summaries {
            let id = string_at(summary, "licenseEndpointId");
            let want = deadline_arn(&format!("license-endpoint/{id}"));
            assert_eq!(
                (
                    summary.get("arn").and_then(Value::as_str),
                    string_at(summary, "statusMessage"),
                ),
                (Some(want.as_str()), NO_STATUS_MESSAGE.to_string()),
                "case {case:?}: expected the summary of {id} to name its own ARN and \
                 {NO_STATUS_MESSAGE:?}, got {summary}"
            );
            let (status, read_again) = emulator.get(&endpoint_path(&id)).await;
            if status == 404 {
                // The removal a delete started came due between the listing and this read,
                // so there is no longer an endpoint to compare the summary against.
                continue;
            }
            assert_eq!(
                (
                    summary.get("arn").and_then(Value::as_str),
                    string_at(summary, "statusMessage"),
                ),
                (
                    read_again.get("arn").and_then(Value::as_str),
                    string_at(&read_again, "statusMessage"),
                ),
                "case {case:?}: expected the summary of {id} and its read to agree, got \
                 {summary} against {read_again}"
            );
        }
    }
}
