// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY the SecurityAgent emulator gives an application, and the requests it
//! refuses around it, end to end over the wire: the id it mints, the name it assigns, the
//! domain it publishes, and the two refusals an application operation answers — a
//! malformed `applicationId` and a create with no role to run as.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots (see
//! `crate::support`), and every minted value is read back through `GetApplication` or
//! `ListApplications` before a case counts, so nothing here passes against a handler that
//! answers a canned body.
//!
//! Each case asserts a RULE over a TABLE of inputs rather than one recorded call: the rows
//! differ along which optional members a create carries, the shape of the rejected id, and
//! which operation of the resource the request reaches — the dimensions each rule
//! generalises over.
//!
//! `crate::application_lifecycle` owns the round trip, the paging and the patch rules;
//! this suite owns the identity's FORM and the refusals.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::{
    application_domain, APPLICATION_DOMAIN_SUFFIX, APPLICATION_ID_PREFIX, APPLICATION_ID_PATTERN,
    APPLICATION_NAME, PROVISIONED_APPLICATION_ID_PREFIX, ROLE_ARN_REQUIRED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{assert_uuid_body, call, call_in, emulator, member, ok};

/// The creates the identity cases span: rows differing along which optional members the
/// request carries, the form of each value and the Region the call is signed for — none of
/// which the identity may depend on
/// (`smithy_query(query="operation",operation="CreateApplication")`: `idcInstanceArn`,
/// `roleArn`, `defaultKmsKeyId`, `tags`, and no name member at all).
///
/// Each role name and tag carries letters a hexadecimal uuid body cannot (`z`, `w`, `x`),
/// so a form assertion below also witnesses that no request text reaches the id.
fn create_rows() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "the required role alone",
            "us-east-1",
            json!({"roleArn": "arn:aws:iam::000000000000:role/zwx-one"}),
        ),
        (
            "every optional member at once",
            "eu-west-1",
            json!({
                "roleArn": "arn:aws:iam::000000000000:role/zwx-two",
                "idcInstanceArn": "arn:aws:sso:::instance/ssoins-zwx",
                "defaultKmsKeyId": "alias/zwx",
                "tags": {"owner": "zwx-team"},
            }),
        ),
        (
            "a KMS key but no Identity Center instance",
            "ap-southeast-2",
            json!({
                "roleArn": "arn:aws:iam::000000000000:role/zwx-three",
                "defaultKmsKeyId": "12345678-1234-1234-1234-123456789012",
            }),
        ),
        (
            "the first request a second time",
            "us-east-1",
            json!({"roleArn": "arn:aws:iam::000000000000:role/zwx-one"}),
        ),
    ]
}

/// `CreateApplication` in `region`, answered by the id it minted.
async fn create_in(
    router: &MultiServiceRouter,
    region: &str,
    request: &Value,
    case: &str,
) -> String {
    let answer = call_in(router, region, "CreateApplication", request).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected CreateApplication in {region} to answer 200, got {} ({}) \
         with {}",
        answer.status, answer.error_code, answer.body
    );
    member(&answer.body, "applicationId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateApplication minted no id: {}", answer.body))
}

/// RULE: an `applicationId` is minted in the application class's own id form — the fixed
/// prefix the class is read by, then a body freshly generated for that one application —
/// so the class is readable off the id, the id depends on nothing the request carried, and
/// every path that reports the application carries that same value.
#[tokio::test]
async fn every_minted_application_id_is_in_the_application_class_form() {
    let router = emulator();
    let mut bodies: BTreeSet<String> = BTreeSet::new();

    for (case, region, request) in create_rows() {
        let id = create_in(&router, region, &request, case).await;
        let body = id.strip_prefix(APPLICATION_ID_PREFIX).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the applicationId to start \
                 {APPLICATION_ID_PREFIX:?}, got {id:?}"
            )
        });
        assert_uuid_body(body, case, "applicationId");

        // The body is this ONE application's: a second create — the same request byte for
        // byte included — is a second application, so no two rows share a body.
        assert!(
            bodies.insert(body.to_string()),
            "case {case:?}: the body {body:?} was already handed to another application, \
             so the id is not freshly generated per resource; the bodies so far are \
             {bodies:?}"
        );

        // The id is the STORE's: the read reports it, and so does the listing.
        let read = ok(
            &router,
            "GetApplication",
            &json!({"applicationId": &id}),
            case,
        )
        .await;
        assert_eq!(
            member(&read, "applicationId").as_deref(),
            Some(id.as_str()),
            "case {case:?}: the application must read back under the id it was minted \
             with: {read}"
        );
        let updated = ok(
            &router,
            "UpdateApplication",
            &json!({"applicationId": &id, "defaultKmsKeyId": "alias/zwx-patched"}),
            case,
        )
        .await;
        assert_eq!(
            member(&updated, "applicationId").as_deref(),
            Some(id.as_str()),
            "case {case:?}: the update must report the id the create minted: {updated}"
        );
    }
}

/// RULE: the `applicationName` is the SERVICE's, not the caller's — `CreateApplication`
/// takes no name member, so every application of the account reads back the one
/// service-assigned name, whatever the request carried and in whatever order it was
/// created. The domain beside it is that application's own global address: its id, then
/// the service's fixed global suffix, naming no Region.
#[tokio::test]
async fn the_application_name_is_service_assigned_and_the_domain_is_global() {
    let router = emulator();
    let mut ids = Vec::new();

    for (case, region, request) in create_rows() {
        let id = create_in(&router, region, &request, case).await;
        let read = ok(
            &router,
            "GetApplication",
            &json!({"applicationId": &id}),
            case,
        )
        .await;
        assert_eq!(
            member(&read, "applicationName").as_deref(),
            Some(APPLICATION_NAME),
            "case {case:?}: expected the service-assigned applicationName \
             {APPLICATION_NAME:?}, got {read}"
        );
        let domain = member(&read, "domain")
            .unwrap_or_else(|| panic!("case {case:?}: the read carries no domain: {read}"));
        assert_eq!(
            domain,
            format!("{id}.{APPLICATION_DOMAIN_SUFFIX}"),
            "case {case:?}: expected the application's id followed by the service's \
             global suffix, got {domain:?}"
        );
        assert_eq!(
            domain,
            application_domain(&id),
            "case {case:?}: the read's domain must be the one the service derives from \
             the id, got {domain:?}"
        );
        ids.push(id);
    }

    // The listing projects the same two members off the same records, so a client that
    // lists and a client that reads see one name and one domain per application.
    let listed = ok(
        &router,
        "ListApplications",
        &json!({"maxResults": 50}),
        "every summary",
    )
    .await;
    let summaries = listed["applicationSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("ListApplications answered no summaries: {listed}"));
    assert_eq!(
        summaries.len(),
        ids.len(),
        "expected one summary per created application, got {listed}"
    );
    for summary in summaries {
        let id = member(summary, "applicationId")
            .unwrap_or_else(|| panic!("a summary carries no applicationId: {summary}"));
        assert_eq!(
            member(summary, "applicationName").as_deref(),
            Some(APPLICATION_NAME),
            "case {id:?}: expected the service-assigned applicationName \
             {APPLICATION_NAME:?} in the summary, got {summary}"
        );
        assert_eq!(
            member(summary, "domain").as_deref(),
            Some(application_domain(&id).as_str()),
            "case {id:?}: expected the summary's domain to be {:?}, got {summary}",
            application_domain(&id)
        );
    }
}

/// The ids no application can be named by, each with what makes it malformed. The rows
/// span the ways a value misses the grammar the service publishes
/// ([`APPLICATION_ID_PATTERN`]): free text, a body that is not a uuid, a uuid with no
/// class prefix, another class's prefix, the wrong case, a body with a group of the wrong
/// length, extra text around a well-formed id, and the empty value.
fn malformed_ids() -> Vec<String> {
    // A body carrying hexadecimal LETTERS, so the wrong-case row below is a different
    // value from the well-formed one.
    let body = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
    vec![
        "does-not-exist".to_string(),
        // The 32-hex form that carries neither the prefix nor the uuid grouping.
        "e74b9fe8f93bf1510000000000000001".to_string(),
        format!("{APPLICATION_ID_PREFIX}not-a-uuid"),
        body.to_string(),
        format!("as-{body}"),
        format!("{APPLICATION_ID_PREFIX}{}", body.to_uppercase()),
        // A first group one digit short of the eight the layout fixes.
        format!("{APPLICATION_ID_PREFIX}aaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"),
        format!("{APPLICATION_ID_PREFIX}{body}0"),
        format!(" {APPLICATION_ID_PREFIX}{body}"),
        format!("{APPLICATION_ID_PREFIX}{body} "),
        format!(
            "arn:aws:securityagent:us-east-1:000000000000:application/\
             {APPLICATION_ID_PREFIX}{body}"
        ),
        String::new(),
    ]
}

/// RULE: an `applicationId` outside the grammar the service publishes is a BAD REQUEST —
/// HTTP 400 carrying the sentence that names the pattern and the value that missed it —
/// decided from the value alone, ahead of any lookup, so it is never reported as a
/// resource the account is missing. Every operation that takes an `applicationId` applies
/// it, and a value the grammar DOES admit is looked up instead.
#[tokio::test]
async fn a_malformed_application_id_is_refused_before_the_lookup() {
    let router = emulator();
    // A live application, so a refusal is decided on a populated store and cannot be the
    // store simply being empty.
    let live = create_in(
        &router,
        "us-east-1",
        &json!({"roleArn": "arn:aws:iam::000000000000:role/zwx-live"}),
        "the live application",
    )
    .await;

    for id in malformed_ids() {
        for operation in [
            "GetApplication",
            "UpdateApplication",
            "DeleteApplication",
        ] {
            let answer = call(&router, operation, &json!({"applicationId": &id})).await;
            assert_eq!(
                answer.status, 400,
                "case {operation} {id:?}: expected HTTP 400, got {} ({}) with {}",
                answer.status, answer.error_code, answer.body
            );
            assert_eq!(
                member(&answer.body, "message").as_deref(),
                Some(
                    format!(
                        "Application ID must follow pattern {APPLICATION_ID_PATTERN}, got: {id}"
                    )
                    .as_str()
                ),
                "case {operation} {id:?}: expected the refusal to publish the pattern and \
                 the rejected value, got {}",
                answer.body
            );
            // A refused request is not a read of anything and not a delete of anything.
            let still_there = ok(
                &router,
                "GetApplication",
                &json!({"applicationId": &live}),
                "the live application",
            )
            .await;
            assert_eq!(
                member(&still_there, "applicationId").as_deref(),
                Some(live.as_str()),
                "case {operation} {id:?}: a refusal disturbed the store: {still_there}"
            );
        }
    }

    // And a value the grammar admits is a LOOKUP, not a form refusal: both prefixes the
    // service publishes reach the store.
    for prefix in [APPLICATION_ID_PREFIX, PROVISIONED_APPLICATION_ID_PREFIX] {
        let id = format!("{prefix}99999999-8888-4777-8666-555555555555");
        let answer = call(&router, "GetApplication", &json!({"applicationId": &id})).await;
        assert_eq!(
            answer.status, 404,
            "case {id:?}: a well-formed id the store does not hold is a 404, got {} ({}) \
             with {}",
            answer.status, answer.error_code, answer.body
        );
    }
    // The live id is well formed by construction, so it resolves.
    let answer = call(&router, "GetApplication", &json!({"applicationId": &live})).await;
    assert_eq!(
        answer.status, 200,
        "case the live application: expected 200, got {} ({}) with {}",
        answer.status, answer.error_code, answer.body
    );
}

/// RULE: `CreateApplication` refuses a request that names no IAM role for the application
/// to run as — the member is enforced at runtime whether it is absent or empty — with HTTP
/// 400 and the service's own sentence, and stores nothing. A request that names one is
/// created and holds that role.
#[tokio::test]
async fn create_application_requires_a_role_to_run_as() {
    let router = emulator();

    // Rows differ along HOW the role is missing: absent, empty, and absent while other
    // members are supplied — so nothing else in the request can stand in for it.
    let rows: Vec<(&str, Value)> = vec![
        ("no roleArn at all", json!({})),
        ("an empty roleArn", json!({"roleArn": ""})),
        (
            "every other member but no roleArn",
            json!({
                "idcInstanceArn": "arn:aws:sso:::instance/ssoins-zwx",
                "defaultKmsKeyId": "alias/zwx",
                "tags": {"owner": "zwx-team"},
            }),
        ),
        (
            "an empty roleArn beside every other member",
            json!({
                "roleArn": "",
                "idcInstanceArn": "arn:aws:sso:::instance/ssoins-zwx",
                "defaultKmsKeyId": "alias/zwx",
            }),
        ),
    ];

    for (case, request) in rows {
        let answer = call(&router, "CreateApplication", &request).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert!(
            !answer.error_code.is_empty(),
            "case {case:?}: a refusal must name its error type, got {}",
            answer.body
        );
        assert_eq!(
            member(&answer.body, "message").as_deref(),
            Some(ROLE_ARN_REQUIRED),
            "case {case:?}: expected the message {ROLE_ARN_REQUIRED:?}, got {}",
            answer.body
        );

        // Nothing was stored: the refusal created no application.
        let listed = ok(&router, "ListApplications", &json!({}), case).await;
        let summaries = listed["applicationSummaries"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no applicationSummaries: {listed}"));
        assert!(
            summaries.is_empty(),
            "case {case:?}: a refused create must store no application, got {listed}"
        );
    }

    // And a request that names a role is created and holds it.
    let role = "arn:aws:iam::000000000000:role/zwx-accepted";
    let id = create_in(
        &router,
        "us-east-1",
        &json!({"roleArn": role}),
        "a request that names a role",
    )
    .await;
    let read = ok(
        &router,
        "GetApplication",
        &json!({"applicationId": &id}),
        "a request that names a role",
    )
    .await;
    assert_eq!(
        member(&read, "roleArn").as_deref(),
        Some(role),
        "case a request that names a role: expected the stored roleArn {role:?}, got {read}"
    );
}
