// SPDX-License-Identifier: CC0-1.0

//! The whole S3 Access Grants chain — the instance, the location registered in it and the grant
//! on that location — created, read, listed and released at the ADDRESS a client builds from the
//! modelled endpoint host prefix, DIALLED over a real socket.
//!
//! # The rule under test
//!
//! **Every account-scoped S3 Control operation carries the modelled endpoint host prefix
//! `{AccountId}.` and binds `AccountId` as both `@httpHeader("x-amz-account-id")` and
//! `@hostLabel` (`@pattern ^\d{12}$`), so a client addresses `<12-digit account id>.<whatever
//! endpoint authority it resolved>` — and this emulator ANSWERS at that address, with the same
//! handlers and the same answers as at the bare authority: the chain is created there, every read
//! of it reports what the creates recorded, each listing applies the scope filter it was given,
//! each release is accepted there, and from then on every read answers that resource's own
//! not-found refusal.**
//!
//! Sources: `smithy_query(query="operation", operation="GetAccessGrantsInstance,
//! GetAccessGrantsLocation,GetAccessGrant,ListAccessGrants,ListAccessGrantsLocations")` — every
//! one of them is bound under `endpoint.hostPrefix` `{AccountId}.` with `AccountId` `@required`,
//! `hostLabel` and `httpHeader: x-amz-account-id`; `GetAccessGrantsInstance` is `GET
//! /v20180820/accessgrantsinstance` (200), `GetAccessGrantsLocation` `GET
//! /v20180820/accessgrantsinstance/location/{AccessGrantsLocationId}` (200), `GetAccessGrant`
//! `GET /v20180820/accessgrantsinstance/grant/{AccessGrantId}` (200), and the two listings `GET
//! /v20180820/accessgrantsinstance/locations` and `.../grants` with their filters in
//! `locationscope` and `grantscope`. An AWS SDK applies that prefix UNCONDITIONALLY — to the
//! public `s3-control.<region>.amazonaws.com` endpoint and to an endpoint URL it was configured
//! with alike — so the authority a client of this emulator dials carries the account ahead of
//! whatever it resolved.
//!
//! # What this suite adds to its siblings
//!
//! [`crate::access_grants_chain_addressing`] and [`crate::access_grants_instance_addressing`]
//! drive this same chain over every endpoint spelling, and
//! [`crate::access_grants_data_plane`] drives the grant scopes — all of them by dispatching a
//! buffered request through the router in process, where the host is a header value the test
//! target wrote. None of them can show the thing a client is stopped by: that the
//! account-prefixed address is one this emulator ANSWERS on. So here the assembled emulator
//! (Amazon S3 beside S3 Control on one engine, the assembly `core/router` performs) is SERVED on
//! a real ephemeral loopback socket and every call is written onto a TCP connection to it as
//! HTTP/1.1 — through the same connection path the sibling
//! [`crate::account_prefixed_address_tag_text`] opens for the tagging surface, rather than a
//! second copy of it, and with the query values escaped by the one encoder the sibling
//! data-plane suite exports ([`crate::access_grants_data_plane::query_escape`]).
//!
//! The rows differ along what the rule generalises over: the authority the modelled prefix sits
//! ahead of (the loopback address and the loopback name with the port, the public endpoint, a
//! named host of an operator's own), whether the authority carries the prefix at all (the bare
//! authority is the control every prefixed answer is compared against), the shape of the S3 path
//! the location is registered at (the default location, a bucket, a bucket and prefix), whether
//! the grant narrows that location at all, and the permission the grant carries.
//!
//! Nothing here waits for a span: the only waits are one connect's and one exchange's own
//! generous deadlines, and nothing asserts how long anything took.

use crate::access_grants_data_plane::query_escape;
use crate::access_point_lifecycle::{xml_escape, ACCOUNT, NO_CONTENT, REGION, XMLNS};
use crate::account_prefixed_address_tag_text::{over_the_socket, served_emulator, Answer};

/// The id every S3 Access Grants instance carries, as `smithy_query(query="doc",
/// shape="AccessGrantsInstanceId")` states it: "The ID of the S3 Access Grants instance. The ID
/// is default." Spelled out here rather than imported from the service, so a change to it has to
/// fail.
const INSTANCE_ID: &str = "default";

/// The IAM role every location below is registered with, shaped as the modelled `IAMRoleArn`
/// pattern `^arn:[^:]+:iam::\d{12}:role/` requires.
const LOCATION_ROLE: &str = "arn:aws:iam::123456789012:role/s3-access-grants-location";

/// The grantee every grant below is created for, and its type: `Grantee$GranteeIdentifier`
/// documents the identifier as "the IAM Amazon Resource Name (ARN) of the user or role" when the
/// type is `IAM`, which is one of the modelled `GranteeType` values.
const GRANTEE_IDENTIFIER: &str = "arn:aws:iam::123456789012:role/data-reader";
const GRANTEE_TYPE: &str = "IAM";

/// The default location scope, "the default S3 location s3://"
/// (`CreateAccessGrantsLocationRequest$LocationScope`).
const DEFAULT_LOCATION_SCOPE: &str = "s3://";

/// What `GetAccessGrantsInstance` answers an account that holds no instance in the Region the
/// request was signed for: the status, the `<Code>` and the fixed sentence beside it. Recorded
/// behaviour — the model declares no errors for this operation — and written out here rather
/// than imported from the service, so a change to the wording has to fail. No request value is
/// interpolated into any of the three.
const NO_INSTANCE: (u16, &str, &str) = (
    404,
    "AccessGrantsInstanceNotExistsError",
    "Access Grants Instance does not exist",
);

/// What a read answers for a location id the request's instance holds no registration at. See
/// [`NO_INSTANCE`] for why it is written out.
const NO_LOCATION: (u16, &str, &str) = (
    404,
    "NoSuchAccessGrantsLocationError",
    "The specified access grants location does not exist",
);

/// What a read answers for a grant id the request's instance holds no grant at. See
/// [`NO_INSTANCE`] for why it is written out.
const NO_GRANT: (u16, &str, &str) = (
    404,
    "NoSuchAccessGrantError",
    "The specified access grant does not exist",
);

/// One endpoint spelling the whole chain is driven over, and the chain's own shape there.
struct Row {
    case: &'static str,
    /// Builds the authority the request STATES it was sent to, from the port the emulator was
    /// served on — the prefixed form a client builds from the modelled host prefix, or the bare
    /// one that carries no prefix at all.
    authority: fn(u16) -> String,
    /// The S3 path the location is registered at.
    location_scope: &'static str,
    /// The sub-prefix the grant narrows that scope by, or `None` for a grant that narrows
    /// nothing.
    sub_prefix: Option<&'static str>,
    /// The grant scope the two produce: "The `S3SubPrefix` is appended to the location scope
    /// creating the grant scope" (`AccessGrantsLocationConfiguration$S3SubPrefix`), and a grant
    /// that narrows nothing has the location scope itself.
    grant_scope: &'static str,
    /// The permission the grant carries, one of the modelled `Permission` values.
    permission: &'static str,
}

/// Every address the chain is driven at. The prefixed forms are what an SDK builds against the
/// endpoint it resolved; the bare authority is the control, where the header alone names the
/// account.
const ROWS: [Row; 5] = [
    Row {
        case: "the loopback address with the port, prefixed",
        authority: |port| format!("{ACCOUNT}.127.0.0.1:{port}"),
        // `S3SubPrefix`'s own example: "if the location scope is the default location s3://, the
        // S3SubPrefx can be a <bucket-name>/*, so the full grant scope path would be
        // s3://<bucket-name>/*".
        location_scope: DEFAULT_LOCATION_SCOPE,
        sub_prefix: Some("reports-bucket/*"),
        grant_scope: "s3://reports-bucket/*",
        permission: "READ",
    },
    Row {
        case: "the loopback name with the port, prefixed",
        authority: |port| format!("{ACCOUNT}.localhost:{port}"),
        location_scope: "s3://finance-bucket/",
        sub_prefix: Some("data/*"),
        grant_scope: "s3://finance-bucket/data/*",
        permission: "READ",
    },
    Row {
        case: "the public endpoint, prefixed",
        authority: |_port| format!("{ACCOUNT}.s3-control.{REGION}.amazonaws.com"),
        location_scope: "s3://finance-bucket/quarterly/",
        sub_prefix: Some("2026/*"),
        grant_scope: "s3://finance-bucket/quarterly/2026/*",
        permission: "READWRITE",
    },
    Row {
        case: "a named host of an operator's own, prefixed",
        authority: |port| format!("{ACCOUNT}.emulator.test:{port}"),
        location_scope: "s3://logs-bucket/",
        sub_prefix: None,
        grant_scope: "s3://logs-bucket/",
        permission: "WRITE",
    },
    Row {
        case: "the bare authority, the control",
        authority: |port| format!("127.0.0.1:{port}"),
        location_scope: "s3://audit-bucket/",
        sub_prefix: Some("2026/01/*"),
        grant_scope: "s3://audit-bucket/2026/01/*",
        permission: "READWRITE",
    },
];

/// One call of the Access Grants surface, written onto a connection to the served socket and
/// stating `authority` as the address it was sent to, with the account in the header every
/// operation binds its `AccountId` to.
async fn call(
    case: &str,
    port: u16,
    authority: &str,
    method: &str,
    path: &str,
    body: &str,
) -> Answer {
    over_the_socket(case, port, authority, Some(ACCOUNT), method, path, body).await
}

/// The `<CreateAccessGrantsLocationRequest>` body registering `location_scope`.
fn create_location_body(location_scope: &str) -> String {
    format!(
        "<CreateAccessGrantsLocationRequest xmlns=\"{XMLNS}\">\
         <LocationScope>{}</LocationScope><IAMRoleArn>{}</IAMRoleArn>\
         </CreateAccessGrantsLocationRequest>",
        xml_escape(location_scope),
        xml_escape(LOCATION_ROLE)
    )
}

/// The `<CreateAccessGrantRequest>` body for a grant on `location_id`, narrowed by `sub_prefix`
/// where the row carries one.
fn create_grant_body(location_id: &str, sub_prefix: Option<&str>, permission: &str) -> String {
    let mut body = format!(
        "<CreateAccessGrantRequest xmlns=\"{XMLNS}\">\
         <AccessGrantsLocationId>{}</AccessGrantsLocationId>",
        xml_escape(location_id)
    );
    if let Some(sub_prefix) = sub_prefix {
        body.push_str(&format!(
            "<AccessGrantsLocationConfiguration><S3SubPrefix>{}</S3SubPrefix>\
             </AccessGrantsLocationConfiguration>",
            xml_escape(sub_prefix)
        ));
    }
    body.push_str(&format!(
        "<Grantee><GranteeType>{GRANTEE_TYPE}</GranteeType><GranteeIdentifier>{}\
         </GranteeIdentifier></Grantee><Permission>{permission}</Permission>\
         </CreateAccessGrantRequest>",
        xml_escape(GRANTEE_IDENTIFIER)
    ));
    body
}

/// The one element `answer` reports under `element`, or the empty string — the id or ARN a create
/// answered, which the reads below are addressed by.
fn reported(case: &str, answer: &Answer, element: &str) -> String {
    answer
        .texts(element)
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected <{element}> in the answer, got {} with {}",
                answer.status, answer.body
            )
        })
}

/// Assert `answer` is the not-found refusal `expected` states — status, `<Code>` and the fixed
/// sentence — which is what a read of a released resource answers at every address.
fn assert_refused(case: &str, expected: (u16, &str, &str), answer: &Answer) {
    assert_eq!(
        (answer.status, answer.code(), answer.message()),
        (expected.0, expected.1.to_string(), expected.2.to_string()),
        "case {case:?}: expected the refusal {expected:?}, got {} with {}",
        answer.status,
        answer.body
    );
}

/// Assert `answer` is a success reporting exactly the `element` values `expected` names, in that
/// order: the single resource registered under the scope the listing was given, or none at all
/// for a scope nothing is registered at.
fn assert_lists_exactly(case: &str, answer: &Answer, element: &str, expected: &[&str]) {
    let reported: Vec<String> = answer.texts(element);
    let expected: Vec<String> = expected.iter().map(|value| value.to_string()).collect();
    assert_eq!(
        (answer.status, reported),
        (200, expected.clone()),
        "case {case:?}: expected the listing to report <{element}> {expected:?}, got {} with {}",
        answer.status,
        answer.body
    );
}

/// The whole chain at one address: created there, read back there, listed under its own scope
/// there, released there, and refused as missing there afterwards.
async fn drive(row: &Row) {
    // A served emulator of its own per row: the Access Grants instance is a per-account,
    // per-Region singleton, so each row has to start from an account that holds none.
    let (port, _served) = served_emulator().await;
    let authority = (row.authority)(port);
    let case = row.case;

    // 1. The precondition a client bootstrapping Access Grants reads first: the account holds no
    //    instance, stated in the fixed words of that refusal class rather than as an empty
    //    success or as no answer at all.
    let probed = call(case, port, &authority, "GET", "/v20180820/accessgrantsinstance", "").await;
    assert_refused(case, NO_INSTANCE, &probed);

    // 2. The chain, created at that same address.
    let instance = call(
        case,
        port,
        &authority,
        "POST",
        "/v20180820/accessgrantsinstance",
        &format!("<CreateAccessGrantsInstanceRequest xmlns=\"{XMLNS}\"/>"),
    )
    .await;
    assert_eq!(
        (
            instance.status,
            reported(case, &instance, "AccessGrantsInstanceId")
        ),
        (200, INSTANCE_ID.to_string()),
        "case {case:?}: expected the create to record the singleton, got {} with {}",
        instance.status,
        instance.body
    );
    let instance_arn = reported(case, &instance, "AccessGrantsInstanceArn");

    let registered = call(
        case,
        port,
        &authority,
        "POST",
        "/v20180820/accessgrantsinstance/location",
        &create_location_body(row.location_scope),
    )
    .await;
    assert_eq!(
        (registered.status, registered.texts("LocationScope")),
        (200, vec![row.location_scope.to_string()]),
        "case {case:?}: expected the registration to answer its scope, got {} with {}",
        registered.status,
        registered.body
    );
    let location_id = reported(case, &registered, "AccessGrantsLocationId");
    let location_arn = reported(case, &registered, "AccessGrantsLocationArn");

    let granted = call(
        case,
        port,
        &authority,
        "POST",
        "/v20180820/accessgrantsinstance/grant",
        &create_grant_body(&location_id, row.sub_prefix, row.permission),
    )
    .await;
    assert_eq!(
        (
            granted.status,
            granted.texts("GrantScope"),
            granted.texts("Permission")
        ),
        (
            200,
            vec![row.grant_scope.to_string()],
            vec![row.permission.to_string()]
        ),
        "case {case:?}: expected the grant to answer its scope and permission, got {} with {}",
        granted.status,
        granted.body
    );
    let grant_id = reported(case, &granted, "AccessGrantId");
    let grant_arn = reported(case, &granted, "AccessGrantArn");

    // 3. Each resource is the sub-resource of the account's instance in the Region the request
    //    was signed for, so each ARN names that instance and the id the create assigned
    //    (recorded behaviour: `access-grants/<instance id>` with the resource under it).
    let base = format!("arn:aws:s3:{REGION}:{ACCOUNT}:access-grants/{INSTANCE_ID}");
    assert_eq!(
        (
            instance_arn.clone(),
            location_arn.clone(),
            grant_arn.clone()
        ),
        (
            base.clone(),
            format!("{base}/location/{location_id}"),
            format!("{base}/grant/{grant_id}")
        ),
        "case {case:?}: expected the chain's ARNs to name the instance they belong to"
    );

    // 4. Every read of the chain at that address reports what the creates recorded.
    let read_instance =
        call(case, port, &authority, "GET", "/v20180820/accessgrantsinstance", "").await;
    assert_eq!(
        (
            read_instance.status,
            read_instance.texts("AccessGrantsInstanceId"),
            read_instance.texts("AccessGrantsInstanceArn")
        ),
        (
            200,
            vec![INSTANCE_ID.to_string()],
            vec![instance_arn.clone()]
        ),
        "case {case:?}: expected the instance read to report the recorded singleton, got {} with \
         {}",
        read_instance.status,
        read_instance.body
    );

    let read_location = call(
        case,
        port,
        &authority,
        "GET",
        &format!("/v20180820/accessgrantsinstance/location/{location_id}"),
        "",
    )
    .await;
    assert_eq!(
        (
            read_location.status,
            read_location.texts("LocationScope"),
            read_location.texts("IAMRoleArn"),
            read_location.texts("AccessGrantsLocationArn")
        ),
        (
            200,
            vec![row.location_scope.to_string()],
            vec![LOCATION_ROLE.to_string()],
            vec![location_arn.clone()]
        ),
        "case {case:?}: expected the location read to report the registration, got {} with {}",
        read_location.status,
        read_location.body
    );

    let read_grant = call(
        case,
        port,
        &authority,
        "GET",
        &format!("/v20180820/accessgrantsinstance/grant/{grant_id}"),
        "",
    )
    .await;
    assert_eq!(
        (
            read_grant.status,
            read_grant.texts("GranteeType"),
            read_grant.texts("GranteeIdentifier"),
            read_grant.texts("Permission"),
            read_grant.texts("AccessGrantsLocationId"),
            read_grant.texts("S3SubPrefix"),
            read_grant.texts("GrantScope")
        ),
        (
            200,
            vec![GRANTEE_TYPE.to_string()],
            vec![GRANTEE_IDENTIFIER.to_string()],
            vec![row.permission.to_string()],
            vec![location_id.clone()],
            row.sub_prefix
                .map(|prefix| vec![prefix.to_string()])
                .unwrap_or_default(),
            vec![row.grant_scope.to_string()]
        ),
        "case {case:?}: expected the grant read to report the grant that was created, got {} \
         with {}",
        read_grant.status,
        read_grant.body
    );

    // 5. Each listing applies the scope filter it was given: the chain's own scope reports
    //    exactly its one resource, and a scope nothing is registered at reports none rather than
    //    everything.
    let listed_locations = call(
        case,
        port,
        &authority,
        "GET",
        &format!(
            "/v20180820/accessgrantsinstance/locations?locationscope={}",
            query_escape(row.location_scope)
        ),
        "",
    )
    .await;
    assert_lists_exactly(
        case,
        &listed_locations,
        "AccessGrantsLocationId",
        &[&location_id],
    );
    let listed_grants = call(
        case,
        port,
        &authority,
        "GET",
        &format!(
            "/v20180820/accessgrantsinstance/grants?grantscope={}",
            query_escape(row.grant_scope)
        ),
        "",
    )
    .await;
    assert_lists_exactly(case, &listed_grants, "AccessGrantId", &[&grant_id]);

    let unregistered = "s3://no-such-bucket/nothing/*";
    let no_locations = call(
        case,
        port,
        &authority,
        "GET",
        &format!(
            "/v20180820/accessgrantsinstance/locations?locationscope={}",
            query_escape(unregistered)
        ),
        "",
    )
    .await;
    assert_lists_exactly(case, &no_locations, "AccessGrantsLocationId", &[]);
    let no_grants = call(
        case,
        port,
        &authority,
        "GET",
        &format!(
            "/v20180820/accessgrantsinstance/grants?grantscope={}",
            query_escape(unregistered)
        ),
        "",
    )
    .await;
    assert_lists_exactly(case, &no_grants, "AccessGrantId", &[]);

    // 6. The releases are accepted at that address too, innermost first — a location a grant
    //    still references is held back — and each released resource answers its OWN not-found
    //    refusal from then on.
    for (resource, path, missing) in [
        (
            "the grant",
            format!("/v20180820/accessgrantsinstance/grant/{grant_id}"),
            NO_GRANT,
        ),
        (
            "the location",
            format!("/v20180820/accessgrantsinstance/location/{location_id}"),
            NO_LOCATION,
        ),
    ] {
        let released = call(case, port, &authority, "DELETE", &path, "").await;
        assert_eq!(
            released.status, NO_CONTENT,
            "case {case:?}: expected the release of {resource} to answer {NO_CONTENT}, got {} \
             with {}",
            released.status, released.body
        );
        let read = call(case, port, &authority, "GET", &path, "").await;
        assert_refused(&format!("{case} / {resource} released"), missing, &read);
    }

    let released = call(
        case,
        port,
        &authority,
        "DELETE",
        "/v20180820/accessgrantsinstance",
        "",
    )
    .await;
    assert_eq!(
        released.status, NO_CONTENT,
        "case {case:?}: expected the release of the instance to answer {NO_CONTENT}, got {} with \
         {}",
        released.status, released.body
    );
    let after = call(case, port, &authority, "GET", "/v20180820/accessgrantsinstance", "").await;
    assert_refused(&format!("{case} / the instance released"), NO_INSTANCE, &after);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_access_grants_chain_is_served_and_released_at_an_account_prefixed_address() {
    for row in &ROWS {
        drive(row).await;
    }
}
