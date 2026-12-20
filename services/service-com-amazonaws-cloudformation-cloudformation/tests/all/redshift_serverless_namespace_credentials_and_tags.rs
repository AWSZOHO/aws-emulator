// SPDX-License-Identifier: CC0-1.0

//! The Amazon Redshift Serverless NAMESPACE a stack declares, read back through the service
//! that owns it: the values the type publishes are that service's own, the tags CloudFormation
//! gives the resource are the ones that service lists for it, the admin credentials a declared
//! managed password asks for are a secret AWS Secrets Manager really holds, and deleting the
//! stack takes the namespace — and that secret — away.
//!
//! RULE under test: **a declaration of a resource type Amazon Web Services publishes is
//! DEPLOYED by calling the service that owns the type, so the handle the stack publishes
//! (`Ref`) and the values the type publishes (`Fn::GetAtt`) are read off that service's own
//! answer, the resource carries the tag set CloudFormation gives it (the stack's own `Tags`,
//! the declaration's own, and CloudFormation's three records) in that service's own tag
//! reader, a credential the declaration asks the owning service to manage exists in the
//! service that owns credentials, and the stack's delete removes every one of them — never a
//! template-format error, which is reserved for a type CloudFormation does not publish at
//! all.**
//!
//! The rows differ along what the rule generalises over: whether the declaration asks the
//! service to MANAGE the admin password (asked for, declined, and not stated at all), whether
//! it states the admin user and the first database or leaves both to the service's own
//! defaults, how many tags the stack itself carries (none, one, two) and whether the
//! declaration's own tag collides with one of the stack's.
//!
//! What this suite adds beside [`crate::redshift_serverless_provisioning`] — which pins the
//! workgroup and snapshot estate, its published return values and its refusals — is the part
//! of the namespace that reaches ANOTHER service: the managed credentials secret and the
//! propagated tag set, plus the sentence Amazon Redshift Serverless words a namespace the
//! stack's delete took away with.
//!
//! Every call goes over the wire its service speaks through the one router `harness.rs`
//! builds, so what is asserted is what a client that deploys the template and then calls
//! redshift-serverless and secretsmanager observes. Nothing waits out a span: every stack is
//! polled to its terminal status.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, stack_event_reasons, xml_text,
    REGION, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::{describe_stack, output_value};
use crate::stack_owned_secret_teardown::secretsmanager;
use crate::stack_tag_propagation::{expected_tags, tag_members};

/// The type under test, as a template declares it.
const NAMESPACE: &str = "AWS::RedshiftServerless::Namespace";

/// The logical id every template below declares it under, which is the value CloudFormation's
/// own logical-id record carries onto the resource.
const DECLARED: &str = "Namespace";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT publish with,
/// which no row here may ever see.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The error code Amazon Redshift Serverless — and AWS Secrets Manager — answer for a resource
/// they do not hold.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The status Amazon Redshift Serverless answers a namespace-NAME refusal with: a namespace is
/// addressed by name, which that service refuses with 400 rather than with the error shape's
/// own `@httpError` (`crate::state::provisioner::redshift_serverless` reads the code, never the
/// status, for the same reason).
const NAME_REFUSAL_STATUS: u16 = 400;

/// The signing name and `X-Amz-Target` prefix of Amazon Redshift Serverless, from its model
/// (`smithy_query(query="service_info",
/// model_path="services/service-com-amazonaws-redshiftserverless-redshiftserverless/\
/// smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json")`: `sigv4Name:
/// redshift-serverless`, service shape `RedshiftServerless`, protocol `awsJson1_1`).
const RSS_SIGNING_NAME: &str = "redshift-serverless";
const RSS_TARGET_PREFIX: &str = "RedshiftServerless";

/// One row: the declaration deployed, and what the published contract owes the namespace it
/// makes.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    namespace_name: &'static str,
    /// `AdminUsername` as declared, or `None` for a declaration that leaves the service its
    /// own default.
    admin_username: Option<&'static str>,
    /// `DbName` as declared, read the same way.
    db_name: Option<&'static str>,
    /// `ManageAdminPassword` as declared — asked for, declined, or not stated at all.
    manage_admin_password: Option<bool>,
    /// The stack's own `Tags`, which CloudFormation propagates onto every resource it creates.
    stack_tags: &'static [(&'static str, &'static str)],
    /// The declaration's own `Tags`.
    declared_tags: &'static [(&'static str, &'static str)],
}

impl Row {
    /// Whether the declaration asks the owning service to manage the admin password, which is
    /// what decides whether the namespace has a credentials secret at all.
    fn manages_the_password(&self) -> bool {
        self.manage_admin_password.unwrap_or(false)
    }
}

const ROWS: &[Row] = &[
    // The reported class: a namespace that names its admin user and first database and asks
    // the service to manage the admin password, deployed by a stack carrying a tag of its own.
    Row {
        case: "a namespace whose admin password the service manages",
        stack_name: "rss-managed-namespace",
        namespace_name: "retail-analytics",
        admin_username: Some("retailadmin"),
        db_name: Some("retail"),
        manage_admin_password: Some(true),
        stack_tags: &[("estate", "retail")],
        declared_tags: &[("tier", "analytics")],
    },
    // The same type with management DECLINED, which has no credentials secret at all, and no
    // tags from either side beyond CloudFormation's own three records.
    Row {
        case: "a namespace that declines managed admin credentials",
        stack_name: "rss-unmanaged-namespace",
        namespace_name: "logistics-warehouse-7",
        admin_username: Some("logisticsadmin"),
        db_name: Some("logistics"),
        manage_admin_password: Some(false),
        stack_tags: &[],
        declared_tags: &[],
    },
    // A declaration that states neither the admin user nor the first database and says nothing
    // about the password at all: all three are the owning service's own defaults, and the stack
    // carries two tags.
    Row {
        case: "a namespace leaving the admin user, the database and the password to the service",
        stack_name: "rss-default-namespace",
        namespace_name: "research-2026",
        admin_username: None,
        db_name: None,
        manage_admin_password: None,
        stack_tags: &[("estate", "research"), ("owner", "platform")],
        declared_tags: &[],
    },
    // A declaration whose own tag COLLIDES with one of the stack's: the declaration wins the
    // key, and CloudFormation's three records are still set over both.
    Row {
        case: "a namespace whose declared tag collides with a stack tag",
        stack_name: "rss-collided-tag-namespace",
        namespace_name: "finance-ledger",
        admin_username: Some("financeadmin"),
        db_name: Some("finance"),
        manage_admin_password: Some(true),
        stack_tags: &[("estate", "finance"), ("tier", "shared")],
        declared_tags: &[("tier", "ledger")],
    },
];

/// One Amazon Redshift Serverless call over the `awsJson1_1` wire its model declares, on the
/// `POST /` every operation of that protocol binds to, signed for that model's own `sigv4Name`
/// in the Region the stack's resources live in.
async fn redshift_serverless(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{RSS_SIGNING_NAME}.{REGION}.amazonaws.com/"))
        .header("host", format!("{RSS_SIGNING_NAME}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{RSS_TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{RSS_SIGNING_NAME}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed Amazon Redshift Serverless request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// That service's own read of one namespace, by the name the stack published.
async fn get_namespace(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    redshift_serverless(router, "GetNamespace", &json!({ "namespaceName": name })).await
}

/// The namespace NAMES that service lists for this account in this Region.
async fn listed_namespace_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, answered) = redshift_serverless(router, "ListNamespaces", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListNamespaces to answer, got {status} with {answered}"
    );
    answered
        .get("namespaces")
        .and_then(Value::as_array)
        .map(|listed| {
            listed
                .iter()
                .filter_map(|namespace| namespace.get("namespaceName").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The tag set that service lists for `arn`, as a map so the suite judges the SET rather than
/// the order the list happens to be in.
async fn listed_tags(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (status, answered) = redshift_serverless(
        router,
        "ListTagsForResource",
        &json!({ "resourceArn": arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the owning service to list the namespace's tags, got {status} \
         with {answered}"
    );
    answered
        .get("tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    let key = tag.get("key").and_then(Value::as_str)?;
                    let value = tag.get("value").and_then(Value::as_str)?;
                    Some((key.to_string(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The error code of one awsJson error envelope, with any namespace prefix dropped.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// The message of one awsJson error envelope.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A required string member of one reported record.
fn reported(case: &str, record: &Value, member_name: &str) -> String {
    record
        .get(member_name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: no {member_name} in the reported namespace {record}")
        })
        .to_string()
}

/// The template one row deploys: the namespace alone, with the outputs that read back the
/// handle and the values the type publishes.
fn namespace_template(row: &Row) -> String {
    let mut properties = serde_json::Map::new();
    properties.insert(
        "NamespaceName".to_string(),
        Value::String(row.namespace_name.to_string()),
    );
    if let Some(admin_username) = row.admin_username {
        properties.insert(
            "AdminUsername".to_string(),
            Value::String(admin_username.to_string()),
        );
    }
    if let Some(db_name) = row.db_name {
        properties.insert("DbName".to_string(), Value::String(db_name.to_string()));
    }
    if let Some(manage) = row.manage_admin_password {
        properties.insert("ManageAdminPassword".to_string(), Value::Bool(manage));
    }
    if !row.declared_tags.is_empty() {
        properties.insert(
            "Tags".to_string(),
            Value::Array(
                row.declared_tags
                    .iter()
                    .map(|(key, value)| json!({ "Key": key, "Value": value }))
                    .collect(),
            ),
        );
    }
    let mut outputs = json!({
        "NamespaceRef": { "Value": { "Ref": DECLARED } },
        "NamespaceId": { "Value": { "Fn::GetAtt": [DECLARED, "Namespace.NamespaceId"] } },
        "NamespaceArn": { "Value": { "Fn::GetAtt": [DECLARED, "Namespace.NamespaceArn"] } },
        "AdminUsername": { "Value": { "Fn::GetAtt": [DECLARED, "Namespace.AdminUsername"] } },
        "DbName": { "Value": { "Fn::GetAtt": [DECLARED, "Namespace.DbName"] } },
    });
    if row.manages_the_password() {
        // Only a namespace whose password the service manages HAS a credentials secret, so
        // only such a row asks for the attribute that reports it.
        outputs
            .as_object_mut()
            .expect("the outputs are an object")
            .insert(
                "AdminPasswordSecretArn".to_string(),
                json!({
                    "Value": { "Fn::GetAtt": [DECLARED, "Namespace.AdminPasswordSecretArn"] }
                }),
            );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": { DECLARED: { "Type": NAMESPACE, "Properties": properties } },
        "Outputs": outputs,
    })
    .to_string()
}

/// Deploy one row and answer the `DescribeStacks` body of the completed stack.
async fn deployed(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let (status, submitted) = create_stack(
        router,
        row.stack_name,
        &namespace_template(row),
        &tag_members(row.stack_tags),
    )
    .await;
    assert!(
        !submitted.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected {NAMESPACE} to be a type a template may declare, got {submitted}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {submitted}"
    );
    let reached = settled_stack_status(case, router, REGION, row.stack_name).await;
    assert_eq!(
        reached, "CREATE_COMPLETE",
        "case {case:?}: expected the create to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(router, REGION, row.stack_name).await
    );
    let (status, described) = describe_stack(router, row.stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {described}"
    );
    described
}

/// The output `key` the described stack reports, or a panic naming the case.
fn published(case: &str, described: &str, key: &str) -> String {
    output_value(described, key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {described}"))
}

#[tokio::test]
async fn a_declared_namespace_is_created_in_the_service_that_owns_it() {
    for row in ROWS {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let described = deployed(&router, row).await;

        // The owning service's own read of the namespace the stack created.
        let (status, answered) = get_namespace(&router, row.namespace_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Redshift Serverless to report the namespace the \
             stack created under {:?}, got {status} with {answered}",
            row.namespace_name
        );
        let namespace = answered
            .get("namespace")
            .cloned()
            .unwrap_or(Value::Null);

        // The handle the stack publishes is the name the namespace was created under, and
        // every value the type publishes is the one that service reported.
        assert_eq!(
            published(case, &described, "NamespaceRef"),
            row.namespace_name,
            "case {case:?}: expected Ref to return the namespace name, got {described}"
        );
        let namespace_id = reported(case, &namespace, "namespaceId");
        let namespace_arn = reported(case, &namespace, "namespaceArn");
        for (key, member_name) in [
            ("NamespaceId", "namespaceId"),
            ("NamespaceArn", "namespaceArn"),
            ("AdminUsername", "adminUsername"),
            ("DbName", "dbName"),
        ] {
            assert_eq!(
                published(case, &described, key),
                reported(case, &namespace, member_name),
                "case {case:?}: expected the {key} the type publishes to be the {member_name} \
                 the owning service reported, got {described} for {namespace}"
            );
        }

        // The ARN that service minted has the form its own resource ARNs take, over the id it
        // minted — the id and the account are per-run values, the SHAPE is the requirement.
        assert_eq!(
            namespace_arn,
            engine::emulator_arn(
                RSS_SIGNING_NAME,
                REGION,
                &format!("namespace/{namespace_id}")
            ),
            "case {case:?}: expected the namespace ARN to name the namespace by the id that \
             service minted, got {namespace_arn:?}"
        );

        // What the declaration STATED reached that service; what it left out is that service's
        // own default rather than an empty value.
        if let Some(admin_username) = row.admin_username {
            assert_eq!(
                reported(case, &namespace, "adminUsername"),
                admin_username,
                "case {case:?}: expected the declared admin user to reach the owning service, \
                 got {namespace}"
            );
        }
        if let Some(db_name) = row.db_name {
            assert_eq!(
                reported(case, &namespace, "dbName"),
                db_name,
                "case {case:?}: expected the declared database name to reach the owning \
                 service, got {namespace}"
            );
        }
        assert!(
            !reported(case, &namespace, "adminUsername").is_empty()
                && !reported(case, &namespace, "dbName").is_empty(),
            "case {case:?}: expected the namespace to name an admin user and a first database \
             whether or not the declaration did, got {namespace}"
        );

        // The namespace is one the account's own listing reports.
        let listed = listed_namespace_names(&router, case).await;
        assert!(
            listed.contains(&row.namespace_name.to_string()),
            "case {case:?}: expected the namespace to be listed under its own name, got \
             {listed:?}"
        );
    }
}

#[tokio::test]
async fn a_declared_namespace_carries_the_tags_cloudformation_gives_it() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let described = deployed(&router, row).await;
        let stack_id = xml_text(&described, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: no StackId in {described}"));
        let namespace_arn = published(case, &described, "NamespaceArn");

        let listed = listed_tags(&router, case, &namespace_arn).await;
        let expected = expected_tags(
            row.stack_tags,
            row.declared_tags,
            row.stack_name,
            &stack_id,
            DECLARED,
        );
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the owning service to list the tag set CloudFormation gave \
             the namespace, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn a_declared_managed_password_is_a_secret_secrets_manager_holds() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let described = deployed(&router, row).await;
        let (status, answered) = get_namespace(&router, row.namespace_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the namespace to be readable, got {status} with {answered}"
        );
        let namespace = answered
            .get("namespace")
            .cloned()
            .unwrap_or(Value::Null);
        let secret_arn = namespace
            .get("adminPasswordSecretArn")
            .and_then(Value::as_str)
            .map(str::to_string);

        let Some(secret_arn) = secret_arn else {
            assert!(
                !row.manages_the_password(),
                "case {case:?}: expected a namespace whose admin password the service manages \
                 to report the secret holding its credentials, got {namespace}"
            );
            continue;
        };
        assert!(
            row.manages_the_password(),
            "case {case:?}: expected a namespace whose password the service does NOT manage to \
             report no credentials secret, got {secret_arn:?}"
        );

        // The ARN has the form a secret's ARN takes, and the type publishes the same value the
        // owning service reported.
        let secret_prefix = engine::emulator_arn("secretsmanager", REGION, "secret:");
        assert!(
            secret_arn.starts_with(&secret_prefix),
            "case {case:?}: expected the credentials secret ARN to name a secret of this \
             account in this Region ({secret_prefix:?}), got {secret_arn:?}"
        );
        assert_eq!(
            published(case, &described, "AdminPasswordSecretArn"),
            secret_arn,
            "case {case:?}: expected the published attribute to be the secret ARN the owning \
             service reported, got {described}"
        );

        // ...and the secret EXISTS in the service that owns secrets, under that ARN.
        let (status, holder) =
            secretsmanager(&router, "DescribeSecret", &json!({ "SecretId": secret_arn })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS Secrets Manager to hold the namespace's credentials \
             secret, got {status} with {holder}"
        );
        assert_eq!(
            holder.get("ARN").and_then(Value::as_str),
            Some(secret_arn.as_str()),
            "case {case:?}: expected the held secret to be the one the namespace reports, got \
             {holder}"
        );
    }
}

#[tokio::test]
async fn deleting_the_stack_takes_the_namespace_and_its_credentials() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let described = deployed(&router, row).await;
        // A deleted stack stops being addressable by NAME, so the teardown is read by the
        // stack's own id.
        let stack_id = xml_text(&described, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: no StackId in {described}"));
        let secret_arn = row
            .manages_the_password()
            .then(|| published(case, &described, "AdminPasswordSecretArn"));

        let (status, deleted) = call(
            &router,
            "DeleteStack",
            &[member("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {deleted}"
        );
        let reached = settled_stack_status(case, &router, REGION, &stack_id).await;
        assert_eq!(
            reached, "DELETE_COMPLETE",
            "case {case:?}: expected the delete to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack_id).await
        );

        // The namespace is gone from the owning service, answered with that service's own
        // sentence for a namespace it does not hold.
        let (status, answered) = get_namespace(&router, row.namespace_name).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (NAME_REFUSAL_STATUS, RESOURCE_NOT_FOUND),
            "case {case:?}: expected the namespace to go with the stack, got {status} with \
             {answered}"
        );
        assert_eq!(
            error_message(&answered),
            format!("Serverless namespace {} not found.", row.namespace_name),
            "case {case:?}: expected that service's own sentence for a namespace it does not \
             hold, got {answered}"
        );
        assert!(
            !listed_namespace_names(&router, case)
                .await
                .contains(&row.namespace_name.to_string()),
            "case {case:?}: expected the deleted namespace to be listed no more"
        );

        // ...and so are the credentials it had the service manage: nothing is left holding a
        // password for a namespace that no longer exists.
        if let Some(secret_arn) = secret_arn {
            let (status, holder) = purged_secret(&router, case, &secret_arn).await;
            assert_eq!(
                (status == 200, error_code(&holder)),
                (false, RESOURCE_NOT_FOUND.to_string()),
                "case {case:?}: expected the namespace's credentials secret to go with it, got \
                 {status} with {holder}"
            );
        }
    }
}

/// Read the credentials secret until the service that owns it holds it no more, or answer the
/// last reading once a generous deadline passes.
///
/// A forced deletion is "performed with an asynchronous background process", so the secret is
/// marked deleted as of the call and removed a short span later: that span is an instant the
/// CLOCK makes due, so what is waited for is the CONDITION rather than a span of wall clock,
/// and every reading before the removal must already report the secret as deleted.
async fn purged_secret(
    router: &MultiServiceRouter,
    case: &str,
    secret_arn: &str,
) -> (u16, Value) {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, holder) =
            secretsmanager(router, "DescribeSecret", &json!({ "SecretId": secret_arn })).await;
        if status != 200 || std::time::Instant::now() >= deadline {
            return (status, holder);
        }
        assert!(
            holder.get("DeletedDate").is_some(),
            "case {case:?}: expected the released credentials secret to be deleted as of the \
             call that released it, got {holder}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}
