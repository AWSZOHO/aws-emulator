// SPDX-License-Identifier: CC0-1.0

//! AD Connector directories — `ConnectDirectory` — driven end to end over HTTP.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: DirectoryService_20150416.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router (the harness is the directory-lifecycle suite's,
//! reached as `crate::directory_lifecycle::<item>`). Nothing a RESPONSE claims is read from
//! the state struct, so an answer that is not computed from persisted state cannot pass.
//!
//! The rules under test, each asserted over a TABLE rather than one recorded call:
//!
//! * a directory's servers sit in two subnets in two different Availability Zones, so a
//!   create whose settings block names fewer than two DISTINCT subnets is refused with
//!   `InvalidParameterException` and stores nothing — asserted over a table of subnet
//!   lists (one subnet, the same subnet twice, two subnets, three subnets, of both widths
//!   the modelled `SubnetId` pattern admits) and over every create of this service that
//!   takes such a block (`ConnectDirectory`, `CreateDirectory`, `CreateMicrosoftAD`);
//! * an accepted connector is reported from the store: its `Type` is `ADConnector`, the
//!   `Size` the request named is echoed, its placement is reported as `ConnectSettings`
//!   (and not as `VpcSettings`), and it leaves the transient `Requested` stage one
//!   transition span later — over a table differing in size, short name, description,
//!   network type and tags;
//! * a connector holds no accounts and no configurable settings of its own, because both
//!   belong to the self-managed directory it connects to: `ResetUserPassword` and
//!   `DescribeSettings` refuse one with `UnsupportedOperationException` while the same
//!   calls reach the business logic for the directory types that do hold them;
//! * client authentication is a listing of the sign-in methods a directory's TYPE supports
//!   with an on/off status, so a fresh directory of the type that offers it reports that
//!   method off from the moment it exists while a directory of a type that offers none
//!   reports no row — asserted over a table of every directory type this service creates —
//!   and the two toggles move that one row's status rather than adding or removing it,
//!   leaving the directory's registered certificates untouched.

use serde_json::{json, Value};

use crate::directory_build_stages::refused_with;
use crate::directory_lifecycle::{
    assert_directory_id, call, call_in_region, descriptions, minimal_create, ok, refused, service,
    string, PASSWORD, PAST_ONE_SPAN,
};
use crate::microsoft_ad::minimal_microsoft_ad;

/// The password of the service account in the self-managed directory. `ConnectPassword`
/// carries a length bound and no pattern, so any non-empty value is one the boundary
/// validator admits.
const CONNECT_PASSWORD: &str = "Sim2Real-Connect-Pw1!";

/// The service account `ConnectSettings$CustomerUserName` names, spelled the way the
/// modelled pattern `^[a-zA-Z0-9._-]+$` admits.
const CUSTOMER_USER_NAME: &str = "ad-connector-svc";

/// The DNS servers of the self-managed directory, as `CustomerDnsIps` names them.
const CUSTOMER_DNS_IPS: [&str; 2] = ["10.7.0.10", "10.7.1.10"];

/// The whole modelled `DirectorySize` catalog
/// (`smithy_query(query="shape",shape="DirectorySize")` answers `["Small", "Large"]`) —
/// the values `ConnectDirectoryRequest$Size` ("The size of the directory", `@required`)
/// admits, each of which a connector must report back.
const SIZE_CATALOG: [&str; 2] = ["Small", "Large"];

/// `ConnectSettings` for `subnet_ids` in one VPC.
pub(crate) fn connect_settings(subnet_ids: &[&str]) -> Value {
    json!({
        "VpcId": "vpc-0a1b2c3d",
        "SubnetIds": subnet_ids,
        "CustomerDnsIps": CUSTOMER_DNS_IPS,
        "CustomerUserName": CUSTOMER_USER_NAME,
    })
}

/// A well-formed `ConnectDirectory` body for `name` with `size` and `subnet_ids`.
pub(crate) fn connect_body(name: &str, size: &str, subnet_ids: &[&str]) -> Value {
    json!({
        "Name": name,
        "Password": CONNECT_PASSWORD,
        "Size": size,
        "ConnectSettings": connect_settings(subnet_ids),
    })
}

/// The smallest well-formed `ConnectDirectory` body for `name`: the required members at
/// the first `DirectorySize` the model declares, placed across two distinct subnets.
///
/// Shared with the suites that need a directory of this TYPE rather than a connector of
/// their own — client authentication is offered for AD Connector
/// (`state::CLIENT_AUTHENTICATION_DIRECTORY_TYPES`), so the certificate suites register a
/// `ClientCertAuth` certificate with one.
pub(crate) fn minimal_connect(name: &str) -> Value {
    connect_body(name, SIZE_CATALOG[0], &["subnet-0a1b2c3d", "subnet-1a2b3c4d"])
}

/// `ConnectDirectory` with `body`, asserting it was accepted and returning the id.
pub(crate) async fn connect_directory(
    router: &smithy_server_runtime::MultiServiceRouter,
    body: Value,
    case: &str,
) -> String {
    let answer = ok(router, "ConnectDirectory", body, case).await;
    let id = string(&answer, "DirectoryId", case);
    assert_directory_id(&id, case);
    id
}

/// The one description of `directory_id`.
async fn describe_one(
    router: &smithy_server_runtime::MultiServiceRouter,
    directory_id: &str,
    case: &str,
) -> Value {
    let answer = ok(
        router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [directory_id] }),
        case,
    )
    .await;
    let found = descriptions(&answer, case);
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one description of {directory_id}, got {found:?}"
    );
    found[0].clone()
}

/// RULE: a create that places directory servers in a VPC needs two DISTINCT subnets, so
/// that its servers can sit in two Availability Zones; a settings block naming fewer is
/// refused with `InvalidParameterException` and persists nothing.
#[tokio::test]
async fn a_settings_block_naming_fewer_than_two_distinct_subnets_is_refused() {
    let router = service();

    // (case, the subnet list, whether it can carry a directory's servers). The widths are
    // the two the modelled `SubnetId` pattern
    // `^(subnet-[0-9a-f]{8}|subnet-[0-9a-f]{17})$` admits.
    let rows: [(&str, &[&str], bool); 6] = [
        ("one eight-hex subnet", &["subnet-0a1b2c3d"], false),
        (
            "one seventeen-hex subnet",
            &["subnet-0a1b2c3d4e5f67890"],
            false,
        ),
        (
            "the same subnet twice",
            &["subnet-0a1b2c3d", "subnet-0a1b2c3d"],
            false,
        ),
        (
            "two distinct subnets",
            &["subnet-0a1b2c3d", "subnet-1a2b3c4d"],
            true,
        ),
        (
            "two distinct seventeen-hex subnets",
            &["subnet-0a1b2c3d4e5f67890", "subnet-09f8e7d6c5b4a3210"],
            true,
        ),
        (
            "three distinct subnets",
            &["subnet-aaaaaaaa", "subnet-bbbbbbbb", "subnet-cccccccc"],
            true,
        ),
    ];

    for (index, (case, subnets, servable)) in rows.iter().enumerate() {
        // Every create of this service that takes a settings block of subnets, so the
        // rule is one rule rather than one operation's check.
        let connector = connect_body(
            &format!("connector-{index}.example.com"),
            SIZE_CATALOG[0],
            subnets,
        );
        let mut simple = minimal_create(&format!("simple-{index}.example.com"));
        simple["VpcSettings"] = json!({ "VpcId": "vpc-0a1b2c3d", "SubnetIds": subnets });
        let mut managed = minimal_microsoft_ad(&format!("managed-{index}.example.com"));
        managed["VpcSettings"] = json!({ "VpcId": "vpc-0a1b2c3d", "SubnetIds": subnets });

        for (operation, body) in [
            ("ConnectDirectory", connector),
            ("CreateDirectory", simple),
            ("CreateMicrosoftAD", managed),
        ] {
            let row = format!("{operation} with {case}");
            if *servable {
                let answer = ok(&router, operation, body, &row).await;
                let id = string(&answer, "DirectoryId", &row);
                assert_directory_id(&id, &row);
            } else {
                refused(&router, operation, body, "InvalidParameterException", &row).await;
            }
        }
    }

    // Only the servable rows reached the store: three operations times three servable
    // subnet lists.
    let stored = ok(&router, "DescribeDirectories", json!({}), "after the table").await;
    let held = descriptions(&stored, "after the table");
    assert_eq!(
        held.len(),
        9,
        "case \"after the table\": expected only the servable rows to be stored, got {held:?}"
    );
}

/// One row of the connector table: how the connector is created, and the members its
/// description must carry.
struct ConnectCase {
    case: &'static str,
    body: Value,
    expect: Vec<(&'static str, Value)>,
}

/// RULE: an accepted AD Connector is reported from what was persisted — its own type, the
/// size the request named, its placement as `ConnectSettings`, and the transient stage its
/// create owes.
#[tokio::test]
async fn a_connected_directory_is_reported_from_persisted_state() {
    let router = service();

    // (case, the body, the members the answer must carry). The rows differ along
    // everything `ConnectDirectory` persists: the size, whether a short name, a
    // description, a network type or tags came with the request.
    let rows: Vec<ConnectCase> = vec![
        ConnectCase {
            case: "minimal, Small",
            body: connect_body(
                "corp.example.com",
                SIZE_CATALOG[0],
                &["subnet-0a1b2c3d", "subnet-1a2b3c4d"],
            ),
            expect: vec![
                ("Name", json!("corp.example.com")),
                ("Size", json!(SIZE_CATALOG[0])),
                ("ShortName", json!(null)),
                ("Description", json!(null)),
                ("NetworkType", json!(null)),
                // An AD Connector has no edition and runs no domain controller of its
                // own: it forwards to the self-managed directory's.
                ("Edition", json!(null)),
                ("DesiredNumberOfDomainControllers", json!(null)),
            ],
        },
        ConnectCase {
            case: "Large with short name, description, network type and tags",
            body: json!({
                "Name": "sales.example.org",
                "Password": CONNECT_PASSWORD,
                "Size": SIZE_CATALOG[1],
                "ShortName": "SALESNB",
                "Description": "Sales connector",
                "NetworkType": "Dual-stack",
                "ConnectSettings": connect_settings(&["subnet-11223344", "subnet-55667788"]),
                "Tags": [{ "Key": "env", "Value": "dev" }],
            }),
            expect: vec![
                ("Name", json!("sales.example.org")),
                ("Size", json!(SIZE_CATALOG[1])),
                ("ShortName", json!("SALESNB")),
                ("Description", json!("Sales connector")),
                ("NetworkType", json!("Dual-stack")),
            ],
        },
    ];

    let mut ids: Vec<String> = Vec::new();
    for row in &rows {
        ids.push(connect_directory(&router, row.body.clone(), row.case).await);
    }
    assert_ne!(
        ids[0], ids[1],
        "case \"two connectors\": expected two distinct ids, got {ids:?}"
    );

    for (row, id) in rows.iter().zip(&ids) {
        let case = row.case;
        let described = describe_one(&router, id, case).await;
        for (member, value) in &row.expect {
            assert_eq!(
                &described[*member], value,
                "case {case:?}: expected {member} to be {value}, got {described}"
            );
        }
        assert_eq!(
            described["Type"],
            json!("ADConnector"),
            "case {case:?}: expected Type ADConnector, got {described}"
        );
        // The placement is reported through the connector member, built from the request's
        // own settings block, and the VPC member a directory this service RUNS reports
        // stays absent.
        let requested = &row.body["ConnectSettings"];
        assert_eq!(
            described["ConnectSettings"]["VpcId"], requested["VpcId"],
            "case {case:?}: expected the requested VpcId in ConnectSettings, got {described}"
        );
        assert_eq!(
            described["ConnectSettings"]["SubnetIds"], requested["SubnetIds"],
            "case {case:?}: expected the requested SubnetIds in ConnectSettings, got {described}"
        );
        assert_eq!(
            described["ConnectSettings"]["CustomerUserName"],
            json!(CUSTOMER_USER_NAME),
            "case {case:?}: expected the requested CustomerUserName, got {described}"
        );
        assert_eq!(
            described["VpcSettings"],
            json!(null),
            "case {case:?}: expected no VpcSettings on an AD Connector, got {described}"
        );
        // The create answers while the connector is still being built, so a caller that
        // describes it immediately sees the transient stage the modelled `DirectoryStage`
        // enum opens with.
        assert_eq!(
            described["Stage"],
            json!("Requested"),
            "case {case:?}: expected the transient Requested stage, got {described}"
        );
    }

    // The stage transition the create owes falls due on its own, with nobody writing.
    tokio::time::sleep(PAST_ONE_SPAN).await;
    for (row, id) in rows.iter().zip(&ids) {
        let case = row.case;
        let described = describe_one(&router, id, case).await;
        assert_eq!(
            described["Stage"],
            json!("Active"),
            "case {case:?}: expected the stage transition to have fallen due, got {described}"
        );
    }
}

/// RULE: the accounts and the configurable settings of an AD Connector belong to the
/// self-managed directory it connects to, so the operations that read or write either
/// refuse it with `UnsupportedOperationException` — while the directory types that DO hold
/// them reach the business logic.
#[tokio::test]
async fn a_connector_holds_neither_accounts_nor_settings_of_its_own() {
    let router = service();

    let connector = connect_directory(
        &router,
        connect_body(
            "connected.example.com",
            SIZE_CATALOG[0],
            &["subnet-0a1b2c3d", "subnet-1a2b3c4d"],
        ),
        "the connector",
    )
    .await;
    // The two types that hold accounts of their own, as the controls.
    let simple = crate::directory_lifecycle::create_directory(
        &router,
        minimal_create("simple.example.com"),
        "the Simple AD control",
    )
    .await;
    let managed = crate::microsoft_ad::create_microsoft_ad(
        &router,
        minimal_microsoft_ad("managed.example.com"),
        "the Managed Microsoft AD control",
    )
    .await;
    tokio::time::sleep(PAST_ONE_SPAN).await;

    for (operation, body) in [
        (
            "ResetUserPassword",
            json!({
                "DirectoryId": &connector,
                "UserName": "someone",
                "NewPassword": PASSWORD,
            }),
        ),
        (
            "DescribeSettings",
            json!({ "DirectoryId": &connector }),
        ),
    ] {
        let case = format!("{operation} on an AD Connector");
        refused(
            &router,
            operation,
            body,
            "UnsupportedOperationException",
            &case,
        )
        .await;
    }

    // The same two calls on the types that hold accounts and settings are decided on
    // their merits instead: the user that does not exist, and the settings that do.
    for directory in [&simple, &managed] {
        let case = format!("ResetUserPassword on {directory}");
        refused(
            &router,
            "ResetUserPassword",
            json!({
                "DirectoryId": directory,
                "UserName": "someone-who-does-not-exist",
                "NewPassword": PASSWORD,
            }),
            "UserDoesNotExistException",
            &case,
        )
        .await;
    }
    let settings = ok(
        &router,
        "DescribeSettings",
        json!({ "DirectoryId": &managed }),
        "DescribeSettings on a Managed Microsoft AD",
    )
    .await;
    assert!(
        !settings["SettingEntries"]
            .as_array()
            .map(Vec::is_empty)
            .unwrap_or(true),
        "case \"DescribeSettings on a Managed Microsoft AD\": expected the settings a \
         Managed Microsoft AD carries, got {settings}"
    );

    // Nothing the three refusals asked for changed the store: the connector is still
    // there, reported the way it was persisted.
    let described = describe_one(&router, &connector, "after the refusals").await;
    assert_eq!(
        described["Type"],
        json!("ADConnector"),
        "case \"after the refusals\": expected the connector untouched, got {described}"
    );

    // The Region a connector is created in is the one the create was signed for, so a
    // read in that Region resolves it — the same reading `RemoveRegion` takes.
    let (status, parsed) = call_in_region(
        &router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [&connector] }),
        "us-east-1",
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a read in the connector's own Region\": expected 200, got {status} with {parsed}"
    );

    // And the scaffold's 501 is gone from both operations: whatever they answer, it is a
    // modelled one.
    for (operation, body) in [
        (
            "ConnectDirectory",
            connect_body(
                "another.example.com",
                SIZE_CATALOG[1],
                &["subnet-0a1b2c3d", "subnet-1a2b3c4d"],
            ),
        ),
        (
            "DescribeSettings",
            json!({ "DirectoryId": &managed }),
        ),
        (
            "ResetUserPassword",
            json!({
                "DirectoryId": &managed,
                "UserName": "Admin",
                "NewPassword": PASSWORD,
            }),
        ),
    ] {
        let (status, parsed) = call(&router, operation, body).await;
        assert_ne!(
            status, 501,
            "case {operation:?}: expected an implemented operation, got {status} with {parsed}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// Client authentication — the alternative sign-in methods a directory offers, which
// `DescribeClientAuthenticationSettings` lists and the two toggles switch.
//
// The cases live in this suite because the directory type that offers client authentication
// is the one this suite creates (`state::CLIENT_AUTHENTICATION_DIRECTORY_TYPES`), so every
// row is driven against a connector this suite's own create minted.
// ---------------------------------------------------------------------------------------

/// The modelled `ClientAuthenticationType` catalog
/// (`smithy_query(query="shape",shape="ClientAuthenticationType")` answers
/// `["SmartCard", "SmartCardOrPassword"]`), and the one the operations that take that member
/// serve: "Currently, only `SmartCard` is supported"
/// (`DescribeClientAuthenticationSettings`'s own documentation).
const SMART_CARD: &str = "SmartCard";
const SMART_CARD_OR_PASSWORD: &str = "SmartCardOrPassword";

/// The values of the modelled `ClientAuthenticationStatus` enum
/// (`smithy_query(query="shape",shape="ClientAuthenticationStatus")` answers
/// `["Enabled", "Disabled"]`).
const AUTHENTICATION_ENABLED: &str = "Enabled";
const AUTHENTICATION_DISABLED: &str = "Disabled";

/// How long a polled state may take to fall due before a case fails: far longer than any
/// span this service publishes, so a loaded machine does not decide the outcome.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// How often such a poll looks again — short against the spans it waits out, so the case
/// returns as soon as the condition holds rather than after a fixed wait.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// The `ClientAuthenticationSettingsInfo` of one listing, which must always be a list.
fn authentication_rows(answer: &Value, case: &str) -> Vec<Value> {
    answer["ClientAuthenticationSettingsInfo"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a ClientAuthenticationSettingsInfo list, got {answer}")
        })
        .clone()
}

/// `DescribeClientAuthenticationSettings` for `directory_id`, narrowed to
/// `authentication_type` when one is given, as the rows it reports.
async fn authentication_settings(
    router: &smithy_server_runtime::MultiServiceRouter,
    directory_id: &str,
    authentication_type: Option<&str>,
    case: &str,
) -> Vec<Value> {
    let mut body = json!({ "DirectoryId": directory_id });
    if let Some(wanted) = authentication_type {
        body["Type"] = json!(wanted);
    }
    let answer = ok(router, "DescribeClientAuthenticationSettings", body, case).await;
    authentication_rows(&answer, case)
}

/// Poll a directory until it reports itself in service, the first wait a client that
/// configures a fresh directory makes. Waits for the CONDITION rather than for a fixed time.
async fn wait_in_service(
    router: &smithy_server_runtime::MultiServiceRouter,
    directory_id: &str,
    case: &str,
) {
    let started = std::time::Instant::now();
    loop {
        let described = describe_one(router, directory_id, case).await;
        let stage = string(&described, "Stage", case);
        if stage == "Active" {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected the directory in service within {POLL_DEADLINE:?}, last \
             observed stage {stage:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// An AD Connector polled until it is in service: the directory client authentication is
/// offered for, ready for the calls that configure it.
async fn connector_in_service(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    case: &str,
) -> String {
    let id = connect_directory(router, minimal_connect(name), case).await;
    wait_in_service(router, &id, case).await;
    id
}

/// Register a certificate that performs client authentication with `directory_id` and poll
/// until the registration is in service, which is what the enable needs of it.
async fn client_certificate_in_service(
    router: &smithy_server_runtime::MultiServiceRouter,
    directory_id: &str,
    case: &str,
) -> String {
    let (pem, _) = crate::certificates::certificate_pem(Some("smartcard-ca.example.com"), (2033, 8, 9));
    let certificate_id = crate::certificates::register(
        router,
        json!({
            "DirectoryId": directory_id,
            "CertificateData": pem,
            "Type": crate::certificates::TYPE_CLIENT_CERT_AUTH,
        }),
        case,
    )
    .await;
    let started = std::time::Instant::now();
    loop {
        let certificate =
            crate::certificates::describe(router, directory_id, &certificate_id, case).await;
        let state = string(&certificate, "State", case);
        if state == "Registered" {
            return certificate_id;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected the registration in service within {POLL_DEADLINE:?}, last \
             observed state {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: `DescribeClientAuthenticationSettings` lists the client authentication types the
/// directory SUPPORTS with an on/off status, not the ones somebody has already switched on —
/// so a directory of a type that offers the method reports it from the moment it exists, off
/// and last updated when the directory was created, while a directory of a type that offers
/// none reports no row at all.
#[tokio::test]
async fn a_fresh_directory_lists_the_client_authentication_types_its_type_supports() {
    let router = service();

    // The rows span every directory type this service creates: the one client
    // authentication is offered for, and the two it is not — so the rule is about the
    // directory TYPE rather than about one create.
    let rows: [(&str, &str, Value, &[&str]); 4] = [
        (
            "an AD Connector",
            "ConnectDirectory",
            minimal_connect("smartcard.connector.example.com"),
            &[SMART_CARD],
        ),
        (
            "an AD Connector at the other size",
            "ConnectDirectory",
            connect_body(
                "smartcard.large.example.com",
                SIZE_CATALOG[1],
                &["subnet-0a1b2c3d", "subnet-1a2b3c4d"],
            ),
            &[SMART_CARD],
        ),
        (
            "a Managed Microsoft AD",
            "CreateMicrosoftAD",
            minimal_microsoft_ad("smartcard.managed.example.com"),
            &[],
        ),
        (
            "a Simple AD",
            "CreateDirectory",
            minimal_create("smartcard.simple.example.com"),
            &[],
        ),
    ];

    for (case, operation, body, supported) in rows {
        let answer = ok(&router, operation, body, case).await;
        let id = string(&answer, "DirectoryId", case);
        let described = describe_one(&router, &id, case).await;
        let launched = described["LaunchTime"].as_f64();

        // Untyped: every type the directory supports, each exactly once.
        let listed = authentication_settings(&router, &id, None, case).await;
        let types: Vec<String> = listed
            .iter()
            .map(|info| string(info, "Type", case))
            .collect();
        assert_eq!(
            types, supported,
            "case {case:?}: expected the untyped listing to report {supported:?}, got {listed:?}"
        );
        for info in &listed {
            assert_eq!(
                info["Status"],
                json!(AUTHENTICATION_DISABLED),
                "case {case:?}: expected a method nothing has switched on to be reported off, \
                 got {info}"
            );
            assert_eq!(
                info["LastUpdatedDateTime"].as_f64(),
                launched,
                "case {case:?}: expected the status to be last updated when the directory was \
                 created ({launched:?}), got {info}"
            );
        }

        // Narrowed to each value of the modelled catalog: the supported type comes back
        // exactly once, and a type the directory does not support comes back not at all.
        for wanted in [SMART_CARD, SMART_CARD_OR_PASSWORD] {
            let case = format!("{case}, narrowed to {wanted}");
            let narrowed = authentication_settings(&router, &id, Some(wanted), &case).await;
            let expected = usize::from(supported.contains(&wanted));
            assert_eq!(
                narrowed.len(),
                expected,
                "case {case:?}: expected {expected} row(s) for {wanted}, got {narrowed:?}"
            );
            for info in &narrowed {
                assert_eq!(
                    info["Type"],
                    json!(wanted),
                    "case {case:?}: expected only the requested type, got {info}"
                );
            }
        }
    }
}

/// RULE: the toggles move the STATUS of a supported client authentication type — they
/// neither add nor remove the row — so the listing reports that one row throughout, its
/// status following the last toggle and its `LastUpdatedDateTime` moving forwards with it,
/// while the certificates the directory holds are left exactly as they were.
#[tokio::test]
async fn the_client_authentication_toggles_move_the_status_of_the_one_supported_row() {
    let router = service();
    let case = "the smart card toggle";
    let connector = connector_in_service(&router, "toggle.connector.example.com", case).await;
    let certificate = client_certificate_in_service(&router, &connector, case).await;

    /// The certificates `ListCertificates` reports for a directory, by `CertificateId`.
    async fn registered(
        router: &smithy_server_runtime::MultiServiceRouter,
        directory_id: &str,
        case: &str,
    ) -> Vec<String> {
        let answer = ok(
            router,
            "ListCertificates",
            json!({ "DirectoryId": directory_id }),
            case,
        )
        .await;
        answer["CertificatesInfo"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a CertificatesInfo list, got {answer}")
            })
            .iter()
            .map(|info| string(info, "CertificateId", case))
            .collect()
    }

    let certificates_before = registered(&router, &connector, case).await;
    assert_eq!(
        certificates_before,
        vec![certificate.clone()],
        "case {case:?}: expected the registered authority to be the one this case registered"
    );

    // (the toggle to call, the status the single row must then report)
    let trajectory: [(&str, &str); 2] = [
        ("EnableClientAuthentication", AUTHENTICATION_ENABLED),
        ("DisableClientAuthentication", AUTHENTICATION_DISABLED),
    ];

    // Where the trajectory starts: the row the fresh connector already reports, off.
    let mut previous = authentication_settings(&router, &connector, Some(SMART_CARD), case).await;
    assert_eq!(
        previous.len(),
        1,
        "case {case:?}: expected the connector to report smart card sign-in once, got {previous:?}"
    );
    assert_eq!(
        previous[0]["Status"],
        json!(AUTHENTICATION_DISABLED),
        "case {case:?}: expected smart card sign-in off before any toggle, got {previous:?}"
    );

    for (operation, expected_status) in trajectory {
        let case = format!("{case}: {operation}");
        let answered = ok(
            &router,
            operation,
            json!({ "DirectoryId": &connector, "Type": SMART_CARD }),
            &case,
        )
        .await;
        assert_eq!(
            answered,
            json!({}),
            "case {case:?}: expected the toggle to report nothing back, got {answered}"
        );

        let listed = authentication_settings(&router, &connector, Some(SMART_CARD), &case).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: expected the row count to stay one, got {listed:?}"
        );
        assert_eq!(
            listed[0]["Status"],
            json!(expected_status),
            "case {case:?}: expected the row to report {expected_status}, got {listed:?}"
        );
        let moved_to = listed[0]["LastUpdatedDateTime"].as_f64();
        let moved_from = previous[0]["LastUpdatedDateTime"].as_f64();
        assert!(
            moved_to >= moved_from,
            "case {case:?}: expected LastUpdatedDateTime to move forwards, got {moved_to:?} \
             after {moved_from:?}"
        );

        // The untyped listing reports the same single row: one projection serves both.
        let unfiltered = authentication_settings(&router, &connector, None, &case).await;
        assert_eq!(
            unfiltered, listed,
            "case {case:?}: expected the untyped listing to report the same row, got {unfiltered:?}"
        );

        // A toggle switches a setting of the directory; it registers and deregisters
        // nothing.
        let certificates_now = registered(&router, &connector, &case).await;
        assert_eq!(
            certificates_now, certificates_before,
            "case {case:?}: expected the registered authorities to be untouched by the toggle"
        );

        previous = listed;
    }
}

/// RULE: a toggle is refused when the status it asks for is the one the type already
/// carries, when the directory's type offers no client authentication at all, and — for the
/// enable — when the directory holds no certificate in service to authenticate a client
/// against; each under the modelled error class and in the sentence that class states.
#[tokio::test]
async fn the_client_authentication_toggles_refuse_what_they_cannot_serve() {
    let router = service();

    // A method that is already off: a fresh connector's, which nothing has switched on.
    let fresh = connector_in_service(&router, "refusals.fresh.example.com", "already off").await;
    refused_with(
        &router,
        "DisableClientAuthentication",
        json!({ "DirectoryId": &fresh, "Type": SMART_CARD }),
        "InvalidClientAuthStatusException",
        "Client authentication is already disabled.",
        "a disable of a method that is already off",
    )
    .await;

    // An enable with nothing to authenticate a client against: the same connector, which
    // holds no certificate.
    refused_with(
        &router,
        "EnableClientAuthentication",
        json!({ "DirectoryId": &fresh, "Type": SMART_CARD }),
        "NoAvailableCertificateException",
        "Client authentication setup could not be completed because at least one valid \
         certificate must be registered in the system.",
        "an enable with no certificate registered",
    )
    .await;

    // A method that is already on: one this case switches on first.
    let configured =
        connector_in_service(&router, "refusals.configured.example.com", "already on").await;
    client_certificate_in_service(&router, &configured, "already on").await;
    ok(
        &router,
        "EnableClientAuthentication",
        json!({ "DirectoryId": &configured, "Type": SMART_CARD }),
        "already on",
    )
    .await;
    refused_with(
        &router,
        "EnableClientAuthentication",
        json!({ "DirectoryId": &configured, "Type": SMART_CARD }),
        "InvalidClientAuthStatusException",
        "Client authentication is already enabled.",
        "an enable of a method that is already on",
    )
    .await;

    // A directory type that offers no client authentication, and — on the connector that
    // does — a type of the modelled catalog it does not support: both ask for a method this
    // service has nothing to switch.
    let managed = ok(
        &router,
        "CreateMicrosoftAD",
        minimal_microsoft_ad("refusals.managed.example.com"),
        "an unsupported directory type",
    )
    .await;
    let managed = string(&managed, "DirectoryId", "an unsupported directory type");
    wait_in_service(&router, &managed, "an unsupported directory type").await;
    for (case, directory_id, authentication_type) in [
        ("a directory type that offers none", &managed, SMART_CARD),
        (
            "a type the directory does not support",
            &fresh,
            SMART_CARD_OR_PASSWORD,
        ),
    ] {
        for operation in ["EnableClientAuthentication", "DisableClientAuthentication"] {
            refused_with(
                &router,
                operation,
                json!({ "DirectoryId": directory_id, "Type": authentication_type }),
                "UnsupportedOperationException",
                "Client authentication operations are not supported for this Directory Type.",
                &format!("{case}: {operation}"),
            )
            .await;
        }
    }

    // An id no directory is stored under is refused before any setting is read or written.
    for operation in ["EnableClientAuthentication", "DisableClientAuthentication"] {
        let (status, parsed) = call(
            &router,
            operation,
            json!({ "DirectoryId": "d-0123456789", "Type": SMART_CARD }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {operation:?}: expected an absent directory to be refused, got {status} with \
             {parsed}"
        );
        assert!(
            parsed["__type"]
                .as_str()
                .unwrap_or_default()
                .contains("DirectoryDoesNotExistException"),
            "case {operation:?}: expected DirectoryDoesNotExistException, got {parsed}"
        );
    }
}
