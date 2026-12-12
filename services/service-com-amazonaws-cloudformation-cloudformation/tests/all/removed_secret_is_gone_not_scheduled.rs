// SPDX-License-Identifier: CC0-1.0

//! What CloudFormation leaves of an `AWS::SecretsManager::Secret` it REMOVES, whichever
//! deployment path removed it, end to end over the wire.
//!
//! RULE: **CloudFormation removes a secret it owns OUTRIGHT — with no recovery window** —
//! whichever path removes it: the deletion of the stack that declares it, an update that drops
//! the declaration, or the cleanup of the declaration a replacement superseded. So once the
//! operation has settled the owning service holds nothing under that secret's identity: a read
//! of it (by the ARN the stack published or by the name it was created under) is refused as a
//! secret that does not exist rather than as one marked for deletion, the secret is not
//! reported even to a caller that asks for the secrets planned for deletion, there is nothing
//! left to restore, and the NAME is free for the next create.
//!
//! The two refusals are what a client reads the outcome off, and they mean opposite things:
//! `ResourceNotFoundException` says the secret is gone, while `InvalidRequestException` ("the
//! secret ... was marked for deletion") says it is still there and recoverable — so a teardown
//! that only SCHEDULED the deletion leaves a verification of it failing, and leaves the name
//! occupied for the redeployment every destroy/deploy loop ends with.
//!
//! [`crate::stack_owned_secret_teardown`] and [`crate::stack_secret_teardown_frees_its_name`]
//! assert the rule for the stack-DELETION path over the name shapes and value forms it
//! generalises over; this suite generalises over the PATH instead — the rows differ along which
//! deployment removes the secret (a stack deletion, an update that drops it, an update that
//! replaces it), along whether the removed declaration stated its own `Name` or was named by
//! CloudFormation, and along whether it stated a `DeletionPolicy` of its own.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_secretsmanager_secretsmanager::state::SECRET_NOT_FOUND_MESSAGE;

use crate::dynamic_references::ssm;
use crate::stack_lifecycle::{
    call, create_stack, describe_stack, member, output_value, router, settled_stack, xml_text,
};
use crate::stack_owned_secret_teardown::{secretsmanager, text, SECRET_NOT_FOUND};

/// The parameter every row's estate carries beside the secret, as the recorded CDK stack does:
/// it is what the template still declares after the update that drops the secret, and what says
/// such an update removed the SECRET and not the rest of the stack.
const PARAMETER_NAME: &str = "/estate/probe-parameter";

/// The parameter's value, which is the declaration's own and travels unchanged.
const PARAMETER_VALUE: &str = "a value the removal of the secret leaves alone";

/// The value a row's secret is created with: this suite is about what a removal LEAVES, so one
/// stated value serves every row.
const SECRET_VALUE: &str = "{\"username\":\"probeadmin\",\"password\":\"a-declared-example\"}";

/// How long a poll waits for the owning service to stop answering for a removed secret —
/// generous, because what it waits for is a CONDITION and not a span: "Secrets Manager performs
/// the actual deletion with an asynchronous background process, so there might be a short delay
/// before the secret is permanently deleted" (`DeleteSecretRequest$ForceDeleteWithoutRecovery`),
/// and a loaded machine may take far longer than that delay to get the reads in.
const GONE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between reads.
const GONE_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// What a row's template declares for the secret.
#[derive(Debug, Clone, Copy)]
enum Declared {
    /// No secret at all: the shape of the template an update DROPS the declaration in.
    NoSecret,
    /// A secret under the `Name` the declaration states.
    Named(&'static str),
    /// A secret the declaration states no `Name` for, so it is created under the name
    /// CloudFormation generated — the shape a CDK-generated secret is declared in.
    Unnamed,
}

/// One row: the estate it deploys, and the deployment that removes the secret from it.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The stack the row is deployed in — its own, so one row's removal cannot be read off
    /// another's store.
    stack: &'static str,
    /// What the first deployment declares.
    first: Declared,
    /// The `DeletionPolicy` the secret declaration states, or `None` where it states none and
    /// so takes CloudFormation's default.
    deletion_policy: Option<&'static str>,
    /// The template the UPDATE that removes the secret deploys, or `None` where the row removes
    /// it by deleting the whole stack.
    then: Option<Declared>,
}

const ROWS: &[Row] = &[
    Row {
        // The recorded shape: a CDK-generated secret (no `Name`, no `DeletionPolicy`) whose
        // stack is destroyed.
        case: "a generated secret whose stack is deleted",
        stack: "removed-secret-stack-deletion",
        first: Declared::Unnamed,
        deletion_policy: None,
        then: None,
    },
    Row {
        // The same path with the policy STATED: `Delete` is what the default resolves to, and
        // stating it changes nothing about what the deletion leaves.
        case: "a named secret declared Delete whose stack is deleted",
        stack: "removed-secret-stated-policy",
        first: Declared::Named("removed-secret/stated-policy"),
        deletion_policy: Some("Delete"),
        then: None,
    },
    Row {
        // An UPDATE that drops the declaration: the resource leaves the stack while the stack
        // stays, and the secret is removed just as a deletion of the whole stack removes it.
        case: "a named secret an update drops from the template",
        stack: "removed-secret-dropped",
        first: Declared::Named("removed-secret/dropped"),
        deletion_policy: None,
        then: Some(Declared::NoSecret),
    },
    Row {
        // An update that RENAMES it: the name is part of the secret's identity in the owning
        // service, so the declaration asks for a different secret and the one it superseded is
        // cleaned up.
        case: "a named secret an update replaces with another",
        stack: "removed-secret-replaced",
        first: Declared::Named("removed-secret/replaced"),
        deletion_policy: None,
        then: Some(Declared::Named("removed-secret/replacement")),
    },
];

/// The logical id the secret is declared under, which also names the output its ARN is
/// published as.
const LOGICAL_ID: &str = "Secret";

/// The output key the secret's ARN is published under — "Ref returns the ARN of the secret",
/// which is the handle every Secrets Manager call takes.
const ARN_OUTPUT: &str = "SecretArn";

/// The template of one row's estate: the tagged parameter it always carries, plus the secret
/// `declared` describes.
fn template(declared: Declared, deletion_policy: Option<&str>) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        "Parameter".to_string(),
        json!({
            "Type": "AWS::SSM::Parameter",
            "Properties": {
                "Name": PARAMETER_NAME,
                "Type": "String",
                "Value": PARAMETER_VALUE,
                "Tags": {"Project": "secret-removal-probe"},
            },
        }),
    );
    let mut outputs = serde_json::Map::new();
    let mut properties = serde_json::Map::new();
    match declared {
        Declared::NoSecret => {
            return json!({"Resources": resources, "Outputs": outputs}).to_string();
        }
        Declared::Named(name) => {
            properties.insert("Name".to_string(), json!(name));
        }
        Declared::Unnamed => {}
    }
    properties.insert("SecretString".to_string(), json!(SECRET_VALUE));
    let mut declaration = serde_json::Map::new();
    declaration.insert(
        "Type".to_string(),
        json!("AWS::SecretsManager::Secret"),
    );
    declaration.insert("Properties".to_string(), Value::Object(properties));
    if let Some(policy) = deletion_policy {
        declaration.insert("DeletionPolicy".to_string(), json!(policy));
    }
    resources.insert(LOGICAL_ID.to_string(), Value::Object(declaration));
    outputs.insert(ARN_OUTPUT.to_string(), json!({"Value": {"Ref": LOGICAL_ID}}));
    json!({"Resources": resources, "Outputs": outputs}).to_string()
}

/// The `__type` discriminator of an awsJson error body, without its namespace, or `None` where
/// the answer carries none.
///
/// A poll looks AGAIN at an answer that is not the refusal it waits for, so it reads the code of
/// a body that may still be a 200 answer: this reader reports that rather than failing the case
/// on it ([`crate::stack_owned_secret_teardown::error_code`] is the assertion form, which panics
/// on a body carrying no discriminator).
fn refusal_code(parsed: &Value) -> Option<String> {
    parsed
        .get("__type")
        .and_then(Value::as_str)
        .map(|raw| raw.split('#').next_back().unwrap_or(raw).to_string())
}

/// The `Message` an awsJson refusal carries, under either spelling.
fn refusal_message(parsed: &Value) -> Option<&str> {
    parsed
        .get("Message")
        .or_else(|| parsed.get("message"))
        .and_then(Value::as_str)
}

/// Read `operation` against `secret_id` until the owning service answers for it as a secret that
/// does not exist, and answer the last read. Waits for the CONDITION: each attempt looks again,
/// so the asynchronous removal the delete started is given as long as it needs.
async fn read_until_absent(
    router: &MultiServiceRouter,
    operation: &str,
    secret_id: &str,
) -> (u16, Value) {
    let deadline = Instant::now() + GONE_DEADLINE;
    loop {
        let (status_code, answered) =
            secretsmanager(router, operation, &json!({"SecretId": secret_id})).await;
        let absent = status_code == 400
            && refusal_code(&answered).as_deref() == Some(SECRET_NOT_FOUND);
        if absent || Instant::now() >= deadline {
            return (status_code, answered);
        }
        tokio::time::sleep(GONE_POLL_INTERVAL).await;
    }
}

/// Assert `operation` on `secret_id` is refused as a secret that does not exist, with the one
/// sentence that refusal carries — and so NOT as a secret marked for deletion, which is the
/// other refusal of the same reads and says the opposite about the teardown.
async fn assert_absent(router: &MultiServiceRouter, case: &str, operation: &str, secret_id: &str) {
    let (status_code, answered) = read_until_absent(router, operation, secret_id).await;
    assert_eq!(
        (status_code, refusal_code(&answered)),
        (400, Some(SECRET_NOT_FOUND.to_string())),
        "case {case:?}: expected {operation}({secret_id}) on the removed secret to be refused \
         with 400 {SECRET_NOT_FOUND}, got {status_code} {answered}"
    );
    assert_eq!(
        refusal_message(&answered),
        Some(SECRET_NOT_FOUND_MESSAGE),
        "case {case:?}: expected {operation}({secret_id}) to state that the secret cannot be \
         found, got {answered}"
    );
}

/// Every secret name the owning service reports to a caller that asks for the ones planned for
/// deletion too — the read that tells a secret that is GONE from one that is merely scheduled.
async fn listed_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status_code, listed) = secretsmanager(
        router,
        "ListSecrets",
        &json!({"IncludePlannedDeletion": true}),
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: ListSecrets must answer 200, got {status_code} {listed}"
    );
    listed
        .get("SecretList")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("Name").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Deploy a row's first estate, and answer the ARN the stack published for its secret together
/// with the name the owning service created it under.
async fn deploy(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let (status_code, body) = create_stack(
        router,
        row.stack,
        &template(row.first, row.deletion_policy),
        &[],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {:?}: CreateStack must answer 200, got {status_code} {body}",
        row.case
    );
    let described = settled_stack(router, row.case, row.stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {:?}: expected the deployment to complete, got {described}",
        row.case
    );
    let case = row.case;
    let arn = output_value(&described, ARN_OUTPUT)
        .unwrap_or_else(|| panic!("case {case:?}: the stack published no ARN in {described}"));
    let (status_code, answered) =
        secretsmanager(router, "DescribeSecret", &json!({"SecretId": &arn})).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: expected the owning service to hold the secret the stack created, got \
         {status_code} {answered}"
    );
    assert!(
        answered.get("DeletedDate").is_none(),
        "case {case:?}: expected a secret the stack just created to carry no DeletedDate, got \
         {answered}"
    );
    (arn, text(case, &answered, "/Name"))
}

/// Remove the row's secret: by the update its `then` names, or by deleting the whole stack.
/// Answers the stack's settled status, which must be the terminal one for that operation.
async fn remove(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    if let Some(then) = row.then {
        let (status_code, body) = call(
            router,
            "UpdateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &template(then, row.deletion_policy)),
            ],
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: UpdateStack must answer 200, got {status_code} {body}"
        );
        let described = settled_stack(router, case, row.stack).await;
        return xml_text(&described, "StackStatus").unwrap_or_default();
    }
    // A completed deletion is no longer reported under the stack's NAME, so the wait is on its
    // id.
    let (status_code, described) = describe_stack(router, row.stack).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DescribeStacks must answer 200 before the teardown, got {status_code} \
         {described}"
    );
    let stack_id = xml_text(&described, "StackId")
        .unwrap_or_else(|| panic!("case {case:?}: the stack must report a StackId, got {described}"));
    let (status_code, body) = call(router, "DeleteStack", &[member("StackName", row.stack)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DeleteStack must answer 200, got {status_code} {body}"
    );
    let described = settled_stack(router, case, &stack_id).await;
    xml_text(&described, "StackStatus").unwrap_or_default()
}

/// RULE: see the module header — a secret CloudFormation removed is gone, not scheduled.
#[tokio::test]
async fn a_secret_cloudformation_removed_is_gone_whichever_path_removed_it() {
    for row in ROWS {
        let case = row.case;
        // A router per row: what one row's removal left is read off its own store.
        let router = router();
        let (arn, name) = deploy(&router, row).await;

        let settled = remove(&router, row).await;
        let expected = if row.then.is_some() {
            "UPDATE_COMPLETE"
        } else {
            "DELETE_COMPLETE"
        };
        assert_eq!(
            settled, expected,
            "case {case:?}: expected the removal to settle as {expected}, got {settled:?}"
        );

        // The secret is GONE, addressed either way it can be addressed: by the ARN the stack
        // published and by the name the owning service created it under.
        for addressed in [arn.as_str(), name.as_str()] {
            for operation in ["GetSecretValue", "DescribeSecret"] {
                assert_absent(&router, case, operation, addressed).await;
            }
        }
        // And there is nothing left to take back out of a deletion: a removal with no recovery
        // window leaves no window to cancel.
        assert_absent(&router, case, "RestoreSecret", &arn).await;

        // Nor is it one of the secrets the account holds — not even to a caller that asks for
        // the ones planned for deletion, which is the read a secret merely SCHEDULED for
        // deletion still appears in.
        let held = listed_names(&router, case).await;
        assert!(
            !held.contains(&name),
            "case {case:?}: expected the removed secret {name:?} to be listed nowhere, not even \
             among the secrets planned for deletion, got {held:?}"
        );

        // The NAME is free again, so the next deployment of the same declaration can take it.
        let (status_code, recreated) = secretsmanager(
            &router,
            "CreateSecret",
            &json!({
                "Name": &name,
                "SecretString": SECRET_VALUE,
                "ClientRequestToken": "00000000-0000-4000-8000-000000000001",
            }),
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: expected the name {name:?} the removal freed to be available again, \
             got {status_code} {recreated}"
        );

        // An update removed the SECRET and nothing else: the parameter the estate declares
        // beside it is still there, with the value its declaration states.
        if row.then.is_some() {
            let (status_code, served) = ssm(
                &router,
                "GetParameter",
                &json!({"Name": PARAMETER_NAME}),
            )
            .await;
            assert_eq!(
                status_code, 200,
                "case {case:?}: expected the parameter beside the removed secret to be left \
                 alone, got {status_code} {served}"
            );
            assert_eq!(
                served
                    .pointer("/Parameter/Value")
                    .and_then(Value::as_str),
                Some(PARAMETER_VALUE),
                "case {case:?}: expected the parameter to keep its declared value, got {served}"
            );
        }
    }
}
