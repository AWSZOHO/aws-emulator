// SPDX-License-Identifier: CC0-1.0

//! What a stack reports when the create a REPLACEMENT makes is refused because the secret's
//! name is already held, end to end over the wire each service speaks.
//!
//! RULE under test: **a refusal whose error code says the resource is ALREADY THERE is reported
//! as the exception the provider's SDK raised — the owning service's own sentence followed by
//! that SDK's diagnostic of the call — and CloudFormation files it under the `HandlerErrorCode`
//! that class maps to, `AlreadyExists`**, whichever word the owning service spells the code
//! with (AWS Secrets Manager answers `ResourceExistsException`). The resource that exists is
//! left exactly as it was, and the stack rolls back.
//!
//! Why it matters: `AlreadyExists` is the rename/retry signal deploy tooling, CI gates and
//! operators branch on, and `InvalidRequest` is not — a client that reads the second cannot tell
//! a name collision from a malformed declaration. The SDK diagnostic is the other half: it names
//! the service that refused the call, the status it answered and the id of the call, which is
//! what correlates the stack failure with the underlying Secrets Manager request.
//!
//! The rows differ along what the rule generalises over: WHO holds the colliding name — another
//! resource of the very stack being updated, and a secret created outside any stack at all —
//! since a secret's identity is the ARN that service mints rather than its name, so neither
//! holder is one CloudFormation's own record of the Region can report instead.
//!
//! The sentence is the owning service's own, read from the crate that owns it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use service_com_amazonaws_secretsmanager_secretsmanager::state::secret_already_exists_message;

use crate::refused_resource_sdk_exception::parts;
use crate::secretsmanager_refusal_sdk_diagnostic::assert_diagnostic;
use crate::stack_lifecycle::{
    call, create_stack, member, resource_event_reason, router, settled_stack, xml_text,
};
use crate::stack_owned_secret_teardown::secretsmanager;

/// The logical id of the secret whose replacement collides, and of the one that holds the name
/// inside the stack.
const MOVED: &str = "SecretB";
const HOLDER: &str = "SecretA";

/// The values the two secrets hold, so a surviving secret is identified by what it serves.
const MOVED_VALUE: &str = "the-value-of-the-renamed-secret";
const HELD_VALUE: &str = "the-value-of-the-secret-that-holds-the-name";

/// The attempt count the diagnostic of this provider closes with for a refusal nothing retries:
/// a name already in use cannot clear on its own, so the call that answered it was the one call
/// the provider asked for.
const SINGLE_ATTEMPT: u32 = 1;

/// The HTTP status AWS Secrets Manager answers a name collision with: `ResourceExistsException`
/// is a client error with `@httpError` 400
/// (`smithy_query(query="operation",operation="CreateSecret")`).
const REFUSED_STATUS: u16 = 400;

/// The class a refusal saying the resource is already there is filed under.
const ALREADY_EXISTS: &str = "AlreadyExists";

/// Who holds the name the replacement asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holder {
    /// Another resource of the stack being updated.
    TheSameStack,
    /// A secret a client created outside any stack.
    AClient,
}

/// One row: the estate it deploys and who holds the name its update asks for.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    stack: &'static str,
    holder: Holder,
}

const ROWS: &[Row] = &[
    Row {
        // The recorded shape: two secrets of one stack, the second renamed onto the first.
        case: "a name another resource of the same stack holds",
        stack: "sm-collision-same-stack",
        holder: Holder::TheSameStack,
    },
    Row {
        // The same refusal where the holder is nothing CloudFormation manages at all.
        case: "a name a secret outside any stack holds",
        stack: "sm-collision-a-client",
        holder: Holder::AClient,
    },
];

/// The name the moved secret is created under, before its declaration asks for the held one.
fn moved_name(row: &Row) -> String {
    format!("{}-moved", row.stack)
}

/// The name the collision is on: the one the other resource of the stack holds, or the one the
/// client's own secret does.
fn held_name(row: &Row) -> String {
    format!("{}-held", row.stack)
}

/// One `AWS::SecretsManager::Secret` declaration.
fn secret(name: &str, value: &str) -> Value {
    json!({
        "Type": "AWS::SecretsManager::Secret",
        "Properties": {"Name": name, "SecretString": value},
    })
}

/// The template the row deploys first, and the one its update states: the moved secret's `Name`
/// is the only difference, and `Name` is create-only, so the update asks for a replacement whose
/// create collides.
fn template(row: &Row, moved: &str) -> String {
    let mut resources = serde_json::Map::new();
    if row.holder == Holder::TheSameStack {
        resources.insert(
            HOLDER.to_string(),
            secret(&held_name(row), HELD_VALUE),
        );
    }
    resources.insert(MOVED.to_string(), secret(moved, MOVED_VALUE));
    json!({"Resources": Value::Object(resources)}).to_string()
}

/// `UpdateStack` with a new template body.
async fn update_stack(router: &MultiServiceRouter, stack: &str, body: &str) -> (u16, String) {
    call(
        router,
        "UpdateStack",
        &[member("StackName", stack), member("TemplateBody", body)],
    )
    .await
}

/// The value AWS Secrets Manager serves for `secret_id`, or the empty string where it holds no
/// such secret.
async fn served_value(router: &MultiServiceRouter, secret_id: &str) -> String {
    let (code, answered) =
        secretsmanager(router, "GetSecretValue", &json!({"SecretId": secret_id})).await;
    if code != 200 {
        return String::new();
    }
    answered
        .get("SecretString")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn a_colliding_replacement_create_is_reported_as_already_existing() {
    for row in ROWS {
        let case = row.case;
        // A router of its own per row: what each case is about is its own deployment.
        let router = router();
        let held = held_name(row);

        // Whoever holds the colliding name holds it BEFORE the update: a secret of the stack
        // itself, or one a client created outside any stack.
        if row.holder == Holder::AClient {
            let (code, answered) = secretsmanager(
                &router,
                "CreateSecret",
                &json!({
                    "Name": held,
                    "SecretString": HELD_VALUE,
                    "ClientRequestToken": format!("{held:0<32}"),
                }),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: the colliding name must be taken first, got {code} {answered}"
            );
        }

        let (code, body) =
            create_stack(&router, row.stack, &template(row, &moved_name(row)), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the estate to be created, got {settled}"
        );
        let created =
            crate::harness::physical_resource_id(&router, case, row.stack, MOVED).await;

        // The update asks for the held name, which is create-only: the replacement's create is
        // what the owning service refuses.
        let (code, body) = update_stack(&router, row.stack, &template(row, &held)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200, got {code} {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::UPDATE_ROLLBACK_COMPLETE),
            "case {case:?}: expected the refused replacement to roll the stack back, got \
             {settled}"
        );

        // What the failed resource reports: the owning service's own sentence, the diagnostic
        // of the call its provider's SDK raised, and the class a name already in use falls in.
        let reason =
            resource_event_reason(&router, row.stack, MOVED, resource_status::UPDATE_FAILED).await;
        let (quoted, class) = parts(case, &reason);
        assert_diagnostic(
            case,
            &quoted,
            &secret_already_exists_message(&held),
            REFUSED_STATUS,
            Some(SINGLE_ATTEMPT),
        );
        assert_eq!(
            class, ALREADY_EXISTS,
            "case {case:?}: expected the {ALREADY_EXISTS} class for a name already in use, got \
             {class:?} in {reason:?}"
        );

        // Nothing was taken from either secret: the one the update could not replace is the one
        // it had, and the holder of the name is untouched.
        let after = crate::harness::physical_resource_id(&router, case, row.stack, MOVED).await;
        assert_eq!(
            after, created,
            "case {case:?}: expected the blocked replacement to leave the physical id \
             {created:?}, got {after:?}"
        );
        let value = served_value(&router, &created).await;
        assert_eq!(
            value, MOVED_VALUE,
            "case {case:?}: expected the secret the stack kept to serve its value, got \
             {value:?}"
        );
        let holder_value = served_value(&router, &held).await;
        assert_eq!(
            holder_value, HELD_VALUE,
            "case {case:?}: expected the holder of the name to be untouched, got \
             {holder_value:?}"
        );
    }
}
