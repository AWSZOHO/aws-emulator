// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the CLIENT CERTIFICATE REVOCATION LIST of a Client VPN endpoint:
//! `ImportClientVpnClientCertificateRevocationList`, which uploads it, and the
//! `ExportClientVpnClientCertificateRevocationList` that reads that upload back.
//!
//! Driven over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`, answered
//! with XML (README.md / OPERATIONS.md "Wire protocol"). ec2Query is selected by the `ec2`
//! signing name in the request's SigV4 credential scope, so every call here carries one.
//!
//! The rules under test:
//!
//! 1. An import uploads ONE client certificate revocation list to the endpoint the request
//!    names and answers `true`; the export reports that exact file back, in the `pending` state
//!    the upload left it in, with the clock owing it `active` a transition span later.
//! 2. "Uploading a client certificate revocation list overwrites the existing client
//!    certificate revocation list": a second import REPLACES the file the endpoint carries
//!    rather than adding a second one.
//! 3. "Uploading a client certificate revocation list resets existing client connections": the
//!    endpoint's active connections are ended by the upload, and another endpoint's are not.
//! 4. An endpoint the account does not hold is refused as an endpoint that does not exist, a
//!    request that carries no endpoint or no file is refused as the parameter it left out, and
//!    a file larger than the store takes is refused and stores nothing.
//! 5. An endpoint that carries no revocation list is REPORTED as one: the export is served,
//!    with neither the file nor a state for a file there is none of.
//! 6. `DryRun` is a question about the CALLER, answered ahead of everything else the request
//!    names, and nothing is written.
//! 7. Deleting the endpoint takes its revocation list with it.
//!
//! Every table row below is a distinct input along what those rules generalise over: the file
//! uploaded (one revoked certificate, several, one carrying characters the wire has to escape,
//! and one exactly as large as the store takes) and — for the refusals — which part of the
//! request cannot be served.

use std::time::{Duration, Instant, SystemTime};

use ec2::ops::types::ClientVpnEndpoint;
use ec2::state::{
    CLIENT_CERTIFICATE_REVOCATION_LIST_STATUS_ACTIVE,
    CLIENT_CERTIFICATE_REVOCATION_LIST_STATUS_PENDING, CLIENT_VPN_CONNECTION_STATUS_ACTIVE,
    CLIENT_VPN_CONNECTION_STATUS_TERMINATING, ClientVpnConnectionSpec,
    ComAmazonawsEc2Amazonec2State as Ec2State, DRY_RUN_OPERATION, DRY_RUN_OPERATION_STATUS,
    INVALID_CLIENT_VPN_ENDPOINT_ID_NOT_FOUND, INVALID_PARAMETER_VALUE,
    MAX_CLIENT_VPN_CERTIFICATE_REVOCATION_LIST_BYTES, MISSING_PARAMETER,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, unescaped};
use super::wire::{child, child_text, document, set_items};

/// The Region every call here is signed for. The Client VPN stores are per account rather
/// than per Region, so the Region only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// The actions this suite drives.
const IMPORT: &str = "ImportClientVpnClientCertificateRevocationList";
const EXPORT: &str = "ExportClientVpnClientCertificateRevocationList";
const DELETE_ENDPOINT: &str = "DeleteClientVpnEndpoint";
const DESCRIBE_CONNECTIONS: &str = "DescribeClientVpnConnections";

/// A well-formed endpoint id this account holds no endpoint for: what the refusal rows name.
const ABSENT_ENDPOINT: &str = "cvpn-endpoint-0123456789abcdef1";

/// The deadline every poll below gives up at, and how often it looks again. Generous: what is
/// waited for is the CONDITION a clock-owed move settles into, so nothing here depends on how
/// fast the host runs — all the deadline bounds is a hang, and the interval is short enough
/// that it costs many looks rather than one.
const POLL_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// One form field.
fn p(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One call of `action` carrying `params`, as `(status, body)`.
async fn call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// Write one Client VPN endpoint, the way `CreateClientVpnEndpoint` would, and answer the
/// `ClientVpnEndpointId` it was minted with.
fn seed_endpoint(engine: &engine::InMemoryEngine, description: &str) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_client_vpn_endpoint(ClientVpnEndpoint {
            description: Some(description.to_string()),
            client_cidr_block: Some("10.100.0.0/22".to_string()),
            ..Default::default()
        })
        .unwrap_or_else(|| panic!("the store must take the Client VPN endpoint {description:?}"))
}

/// One client connection of `endpoint_id`, written the way the endpoint's own VPN data plane
/// records one, answering the `ConnectionId` it was minted with.
fn seed_connection(engine: &engine::InMemoryEngine, endpoint_id: &str, client_ip: &str) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_client_vpn_connection(ClientVpnConnectionSpec {
            client_vpn_endpoint_id: endpoint_id.to_string(),
            username: None,
            common_name: Some("client.example.com".to_string()),
            client_ip: Some(client_ip.to_string()),
            established_at: Some(SystemTime::now()),
        })
        .and_then(|connection| connection.connection_id)
        .unwrap_or_else(|| panic!("the store must take a connection of {endpoint_id}"))
}

/// The form fields of one import.
fn import_params(endpoint_id: &str, file: Option<&str>) -> Vec<(String, String)> {
    let mut params = vec![p("ClientVpnEndpointId", endpoint_id)];
    if let Some(file) = file {
        params.push(p("CertificateRevocationList", file));
    }
    params
}

/// The one `ClientVpnEndpointId` parameter the export and the endpoint delete carry.
fn endpoint_param(endpoint_id: &str) -> Vec<(String, String)> {
    vec![p("ClientVpnEndpointId", endpoint_id)]
}

/// `params` with the `DryRun` field appended.
fn with_dry_run(mut params: Vec<(String, String)>) -> Vec<(String, String)> {
    params.push(p("DryRun", "true"));
    params
}

/// What the export reports for one endpoint: the file and the state it is in, beside the body
/// they came in.
struct Exported {
    status: u16,
    body: String,
    file: Option<String>,
    state: Option<String>,
}

/// Read the revocation list of `endpoint_id` back through the export.
///
/// The two members are read out of the response by name: the result carries one
/// `certificateRevocationList` and one status `code`, so neither can be confused with a member
/// of something else — and a member the service left out reads as `None` rather than as empty
/// text, which is the difference rule 5 turns on.
async fn export(router: &MultiServiceRouter, endpoint_id: &str) -> Exported {
    let (status, body) = call(router, EXPORT, &endpoint_param(endpoint_id)).await;
    let file = element(&body, "certificateRevocationList").map(|text| unescaped(&text));
    let state = element(&body, "code");
    Exported {
        status,
        body,
        file,
        state,
    }
}

/// A revocation list exactly `bytes` long: a PEM-armoured body padded out to the size the case
/// wants, so the SIZE of the file is the only thing the row varies.
fn list_of_exactly(bytes: usize) -> String {
    let open = "-----BEGIN X509 CRL-----\n";
    let close = "\n-----END X509 CRL-----";
    let padding = bytes.saturating_sub(open.len() + close.len());
    format!("{open}{pad}{close}", pad = "A".repeat(padding))
}

/// Look at the revocation list of `endpoint_id` AGAIN until the export reports `wanted`, or a
/// deadline far past the service's own transition span passes. Answers the state last seen.
async fn poll_until_list_state(
    case: &str,
    router: &MultiServiceRouter,
    endpoint_id: &str,
    wanted: &str,
) -> Option<String> {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let reported = export(router, endpoint_id).await;
        assert_eq!(
            reported.status, 200,
            "case {case:?}: expected HTTP 200 from {EXPORT}, got {status} with body {body}",
            status = reported.status,
            body = reported.body,
        );
        if reported.state.as_deref() == Some(wanted) || Instant::now() >= deadline {
            return reported.state;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Look for the endpoint AGAIN until the export refuses it as one this account does not hold,
/// or a deadline far past the service's own transition span passes. Answers the error code last
/// seen.
async fn poll_until_endpoint_is_gone(router: &MultiServiceRouter, endpoint_id: &str) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let reported = export(router, endpoint_id).await;
        let code = error_code(&reported.body);
        if code == INVALID_CLIENT_VPN_ENDPOINT_ID_NOT_FOUND || Instant::now() >= deadline {
            return code;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The `status/code` `DescribeClientVpnConnections` reports for `connection_id`.
async fn connection_state(
    case: &str,
    router: &MultiServiceRouter,
    endpoint_id: &str,
    connection_id: &str,
) -> Option<String> {
    let (status, body) = call(
        router,
        DESCRIBE_CONNECTIONS,
        &endpoint_param(endpoint_id),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {DESCRIBE_CONNECTIONS}, got {status} with body \
         {body}"
    );
    let parsed = document(case, &body);
    set_items(parsed.root_element(), "connections")
        .into_iter()
        .find(|item| child_text(*item, "connectionId").as_deref() == Some(connection_id))
        .and_then(|item| child(item, "status").and_then(|status| child_text(status, "code")))
}

/// One row of the upload table: the file the import carries.
struct Row {
    case: &'static str,
    file: String,
}

/// The files rule 1 is asserted over. They differ along every axis it generalises over: one
/// revoked certificate, several, one carrying characters the wire has to escape, and one
/// exactly as large as the store takes.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one revoked certificate",
            file: list_of_exactly(96),
        },
        Row {
            case: "several revoked certificates",
            file: format!(
                "{first}\n{second}",
                first = list_of_exactly(120),
                second = list_of_exactly(160),
            ),
        },
        Row {
            case: "a file carrying characters the wire has to escape",
            file: "-----BEGIN X509 CRL-----\nrevoked: \"a & b\" <c>\n-----END X509 CRL-----"
                .to_string(),
        },
        Row {
            case: "a file exactly as large as the store takes",
            file: list_of_exactly(MAX_CLIENT_VPN_CERTIFICATE_REVOCATION_LIST_BYTES),
        },
    ]
}

/// Rule 1: what an import uploads is what the export reports back — the file itself, and the
/// `pending` state the upload left it in, with the clock owing it `active`.
#[tokio::test]
async fn an_uploaded_revocation_list_is_exported_back_in_the_state_the_import_left_it_in() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = super::ec2_query::emulator();
        let endpoint = seed_endpoint(&engine, case);

        let (status, body) = call(&router, IMPORT, &import_params(&endpoint, Some(&row.file))).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {IMPORT}, got {status} with body {body}"
        );
        assert_eq!(
            element(&body, "return").as_deref(),
            Some("true"),
            "case {case:?}: the import answers true for the upload it performed, got {body}"
        );

        let reported = export(&router, &endpoint).await;
        assert_eq!(
            reported.status, 200,
            "case {case:?}: expected HTTP 200 from {EXPORT}, got {status} with body {body}",
            status = reported.status,
            body = reported.body,
        );
        assert_eq!(
            reported.file.as_deref(),
            Some(row.file.as_str()),
            "case {case:?}: the export reports the file the import uploaded, got {body}",
            body = reported.body,
        );
        assert_eq!(
            reported.state.as_deref(),
            Some(CLIENT_CERTIFICATE_REVOCATION_LIST_STATUS_PENDING),
            "case {case:?}: the uploaded list starts pending, got {body}",
            body = reported.body,
        );

        let settled = poll_until_list_state(
            case,
            &router,
            &endpoint,
            CLIENT_CERTIFICATE_REVOCATION_LIST_STATUS_ACTIVE,
        )
        .await;
        assert_eq!(
            settled.as_deref(),
            Some(CLIENT_CERTIFICATE_REVOCATION_LIST_STATUS_ACTIVE),
            "case {case:?}: the clock owes the uploaded list active, got {settled:?}"
        );
    }
}

/// Rule 2: "Uploading a client certificate revocation list overwrites the existing client
/// certificate revocation list" — the endpoint carries the file the LAST import uploaded, and
/// one endpoint's list is no other endpoint's.
#[tokio::test]
async fn a_second_import_overwrites_the_list_the_endpoint_carries() {
    let (router, engine) = super::ec2_query::emulator();
    let endpoint = seed_endpoint(&engine, "the overwritten endpoint");
    let other = seed_endpoint(&engine, "the endpoint beside it");

    let mut uploaded = rows();
    let last = uploaded
        .pop()
        .expect("the upload table must carry a row to overwrite with");
    for row in &uploaded {
        let case = row.case;
        let (status, body) = call(&router, IMPORT, &import_params(&endpoint, Some(&row.file))).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {IMPORT}, got {status} with body {body}"
        );
        let reported = export(&router, &endpoint).await;
        assert_eq!(
            reported.file.as_deref(),
            Some(row.file.as_str()),
            "case {case:?}: the endpoint carries the file the last import uploaded, got {body}",
            body = reported.body,
        );
    }

    let case = last.case;
    let (status, body) = call(&router, IMPORT, &import_params(&other, Some(&last.file))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {IMPORT}, got {status} with body {body}"
    );
    let reported = export(&router, &other).await;
    assert_eq!(
        reported.file.as_deref(),
        Some(last.file.as_str()),
        "case {case:?}: the second endpoint carries its own file, got {body}",
        body = reported.body,
    );
    let untouched = export(&router, &endpoint).await;
    let held = uploaded
        .last()
        .expect("the first endpoint must have been uploaded to");
    assert_eq!(
        untouched.file.as_deref(),
        Some(held.file.as_str()),
        "case {case:?}: an upload to one endpoint leaves another endpoint's list alone, got \
         {body}",
        body = untouched.body,
    );
}

/// Rule 3: "Uploading a client certificate revocation list resets existing client connections"
/// — the connections the endpoint is carrying are ended by the upload, and another endpoint's
/// are not.
#[tokio::test]
async fn an_import_resets_the_client_connections_of_the_endpoint_it_uploads_to() {
    let case = "two connections on the uploaded endpoint, one on another";
    let (router, engine) = super::ec2_query::emulator();
    let endpoint = seed_endpoint(&engine, "the endpoint whose clients reconnect");
    let other = seed_endpoint(&engine, "the endpoint beside it");
    let first = seed_connection(&engine, &endpoint, "10.100.0.10");
    let second = seed_connection(&engine, &endpoint, "10.100.0.11");
    let elsewhere = seed_connection(&engine, &other, "10.100.0.12");

    let (status, body) = call(
        &router,
        IMPORT,
        &import_params(&endpoint, Some(&list_of_exactly(96))),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {IMPORT}, got {status} with body {body}"
    );

    for connection in [&first, &second] {
        let state = connection_state(case, &router, &endpoint, connection).await;
        assert_eq!(
            state.as_deref(),
            Some(CLIENT_VPN_CONNECTION_STATUS_TERMINATING),
            "case {case:?}: the upload ends {connection}, got {state:?}"
        );
    }
    let untouched = connection_state(case, &router, &other, &elsewhere).await;
    assert_eq!(
        untouched.as_deref(),
        Some(CLIENT_VPN_CONNECTION_STATUS_ACTIVE),
        "case {case:?}: another endpoint's connection is left alone, got {untouched:?}"
    );
}

/// One refusal row: the call made, and the code and status it must be refused with.
struct Refusal {
    case: &'static str,
    action: &'static str,
    params: Vec<(String, String)>,
    code: &'static str,
    status: u16,
}

/// Rule 4 and rule 6: every request this surface cannot serve, each refused for the ONE thing
/// that is wrong with it — and nothing is written for any of them.
#[tokio::test]
async fn a_request_this_surface_cannot_serve_is_refused_and_writes_nothing() {
    let over_long = list_of_exactly(MAX_CLIENT_VPN_CERTIFICATE_REVOCATION_LIST_BYTES + 1);
    let (router, engine) = super::ec2_query::emulator();
    let endpoint = seed_endpoint(&engine, "the endpoint the refusals name");

    let refusals = vec![
        Refusal {
            case: "an import naming an endpoint this account does not hold",
            action: IMPORT,
            params: import_params(ABSENT_ENDPOINT, Some(&list_of_exactly(96))),
            code: INVALID_CLIENT_VPN_ENDPOINT_ID_NOT_FOUND,
            status: 400,
        },
        Refusal {
            case: "an export naming an endpoint this account does not hold",
            action: EXPORT,
            params: endpoint_param(ABSENT_ENDPOINT),
            code: INVALID_CLIENT_VPN_ENDPOINT_ID_NOT_FOUND,
            status: 400,
        },
        Refusal {
            case: "an import carrying no endpoint at all",
            action: IMPORT,
            params: import_params("", Some(&list_of_exactly(96))),
            code: MISSING_PARAMETER,
            status: 400,
        },
        Refusal {
            case: "an import carrying no revocation list at all",
            action: IMPORT,
            params: import_params(&endpoint, None),
            code: MISSING_PARAMETER,
            status: 400,
        },
        Refusal {
            case: "an export carrying no endpoint at all",
            action: EXPORT,
            params: endpoint_param(""),
            code: MISSING_PARAMETER,
            status: 400,
        },
        Refusal {
            case: "an import carrying a file one byte larger than the store takes",
            action: IMPORT,
            params: import_params(&endpoint, Some(&over_long)),
            code: INVALID_PARAMETER_VALUE,
            status: 400,
        },
        Refusal {
            case: "a dry run of the import",
            action: IMPORT,
            params: with_dry_run(import_params(&endpoint, Some(&list_of_exactly(96)))),
            code: DRY_RUN_OPERATION,
            status: DRY_RUN_OPERATION_STATUS,
        },
        Refusal {
            case: "a dry run of the export",
            action: EXPORT,
            params: with_dry_run(endpoint_param(&endpoint)),
            code: DRY_RUN_OPERATION,
            status: DRY_RUN_OPERATION_STATUS,
        },
    ];

    for refusal in refusals {
        let case = refusal.case;
        let (status, body) = call(&router, refusal.action, &refusal.params).await;
        assert_eq!(
            status, refusal.status,
            "case {case:?}: expected HTTP {expected} from {action}, got {status} with body \
             {body}",
            expected = refusal.status,
            action = refusal.action,
        );
        assert_eq!(
            error_code(&body),
            refusal.code,
            "case {case:?}: expected the code {expected}, got {body}",
            expected = refusal.code,
        );
        // Nothing any refusal names was written: the endpoint still carries no list at all.
        let reported = export(&router, &endpoint).await;
        assert_eq!(
            reported.file, None,
            "case {case:?}: a refused request uploads nothing, got {body}",
            body = reported.body,
        );
    }
}

/// Rule 5: an endpoint that carries no revocation list is reported as one — the export is
/// served, with neither the file nor a state for a file there is none of.
#[tokio::test]
async fn an_endpoint_that_carries_no_revocation_list_is_reported_as_one() {
    let case = "an endpoint nothing has uploaded to";
    let (router, engine) = super::ec2_query::emulator();
    let endpoint = seed_endpoint(&engine, case);

    let reported = export(&router, &endpoint).await;
    assert_eq!(
        reported.status, 200,
        "case {case:?}: expected HTTP 200 from {EXPORT}, got {status} with body {body}",
        status = reported.status,
        body = reported.body,
    );
    assert_eq!(
        reported.file, None,
        "case {case:?}: an endpoint with no list reports no file, got {body}",
        body = reported.body,
    );
    assert_eq!(
        reported.state, None,
        "case {case:?}: an endpoint with no list reports no state for one, got {body}",
        body = reported.body,
    );
}

/// Rule 7: deleting the endpoint takes its revocation list with it — the list is a file ON the
/// endpoint rather than a resource of its own.
#[tokio::test]
async fn deleting_the_endpoint_takes_its_revocation_list_with_it() {
    let case = "an endpoint deleted after its list was uploaded";
    let (router, engine) = super::ec2_query::emulator();
    let endpoint = seed_endpoint(&engine, case);

    let (status, body) = call(
        &router,
        IMPORT,
        &import_params(&endpoint, Some(&list_of_exactly(128))),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {IMPORT}, got {status} with body {body}"
    );

    let (status, body) = call(&router, DELETE_ENDPOINT, &endpoint_param(&endpoint)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {DELETE_ENDPOINT}, got {status} with body {body}"
    );

    // The endpoint is still reported while it is being taken down, and it carries no list any
    // more: the delete took it off.
    let reported = export(&router, &endpoint).await;
    if reported.status == 200 {
        assert_eq!(
            reported.file, None,
            "case {case:?}: the delete takes the endpoint's list off it, got {body}",
            body = reported.body,
        );
    }

    let code = poll_until_endpoint_is_gone(&router, &endpoint).await;
    assert_eq!(
        code, INVALID_CLIENT_VPN_ENDPOINT_ID_NOT_FOUND,
        "case {case:?}: the deleted endpoint is no endpoint of this account any more, got {code}"
    );
}
