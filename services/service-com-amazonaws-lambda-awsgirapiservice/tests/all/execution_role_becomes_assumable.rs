// SPDX-License-Identifier: CC0-1.0

//! The execution role a write names is resolved against IAM AT THE MOMENT OF THE WRITE.
//!
//! RULE: an operation that STORES the execution role a function runs as refuses the write with
//! `InvalidParameterValueException` (HTTP 400), persisting nothing, when IAM answers that a
//! role it HOLDS cannot be assumed — the trust policy that stored role carries does not let
//! `lambda.amazonaws.com` perform `sts:AssumeRole` on it — and serves it once IAM answers that
//! it can. The answer is therefore a reading of IAM's records as they stand, not of the
//! request: the SAME create, naming the SAME role, is refused while the document IAM holds
//! withholds this service and served once that document admits it, with the role stored exactly
//! as the request supplied it.
//!
//! What this adds to its siblings: `execution_role_refusal_envelope.rs` and
//! `execution_role_provisioned_out_of_band.rs` drive static tables, each role's document fixed
//! for the whole test. Neither drives ONE request across the change of state that decides it,
//! which is what says the refusal is computed from the records rather than from the shape of
//! the request.
//!
//! The rows differ along what the rule generalises over — the form of the ARN that names a role
//! of this account: at the account root, under a one-segment path, under a nested path, over
//! every character class a role name admits, and in another partition. A role of ANOTHER
//! account is the complement: this emulator's IAM is not the one to ask about it, so it is
//! served with no record of it anywhere and no record is what makes it servable.
//!
//! IAM is mounted BESIDE Lambda on ONE engine, exactly as `core/router/src/lib.rs` mounts them,
//! and each role is created — and its trust policy later replaced — through IAM's own
//! `CreateRole` and `UpdateAssumeRolePolicy`, so what each half of a row reads is the trust
//! document IAM persisted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capacity_provider_operator_role::{
    given_role, given_trust_policy, router_with_iam, trust,
};
use crate::function_lifecycle::{
    create_function, json_call, package_bytes, zip_file, Answer, ACCOUNT,
};

/// The service principal a function's execution role has to admit, and another service's,
/// which grants this service no assume at all.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";
const OTHER_PRINCIPAL: &str = "ec2.amazonaws.com";

/// AWS's refusal of an execution role Lambda cannot assume: fixed text for this error class,
/// carrying nothing of the request or of the state.
const NOT_ASSUMABLE: &str = "The role defined for the function cannot be assumed by Lambda.";

/// The modelled error the refusal is answered as, the status the model pins on it, and the
/// header restJson1 carries an error's shape name in.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
const REFUSAL_STATUS: u16 = 400;
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The error-body member naming whose fault the failure is, and the class AWS words there for a
/// request the caller can fix.
const FAULT_CLASS: &str = "Type";
const USER_FAULT: &str = "User";

/// One row: the ARN a create names, and the name IAM would hold that role under — `None` for an
/// ARN this emulator's IAM cannot be asked about at all.
struct Row {
    case: &'static str,
    role_arn: String,
    held_as: Option<&'static str>,
}

/// The table: every form of ARN that names a role of THIS account, plus the complement.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role at the account root",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/becomes-assumable-root"),
            held_as: Some("becomes-assumable-root"),
        },
        Row {
            case: "a role under a one-segment path",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/service-role/becomes-assumable-path"),
            held_as: Some("becomes-assumable-path"),
        },
        Row {
            case: "a role under a nested path",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/team/platform/becomes-assumable-deep"),
            held_as: Some("becomes-assumable-deep"),
        },
        Row {
            // Every character class the model's `RoleArn` pattern admits in a role name
            // (`smithy_query(query="shape", shape="RoleArn")`).
            case: "a role name holding every admitted character class",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/c_d-7+8=9,0.1@2"),
            held_as: Some("c_d-7+8=9,0.1@2"),
        },
        Row {
            case: "a role of this account in another partition",
            role_arn: format!("arn:aws-us-gov:iam::{ACCOUNT}:role/becomes-assumable-gov"),
            held_as: Some("becomes-assumable-gov"),
        },
        Row {
            case: "a role of another account, which this emulator's IAM is not the one to ask \
                   about",
            role_arn: "arn:aws:iam::123456789012:role/remote-exec".to_string(),
            held_as: None,
        },
    ]
}

/// The create body a row makes: a package that resolves, so the ROLE is the only precondition
/// in question.
fn create_body(name: &str, role_arn: &str) -> Value {
    json!({
        "FunctionName": name,
        "Role": role_arn,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    })
}

/// `GetFunctionConfiguration` on `name`.
async fn read_configuration(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("/2015-03-31/functions/{name}/configuration"),
        &Value::Null,
    )
    .await
}

/// Every member of the refusal AWS words for a role this service cannot assume.
fn assert_not_assumable(case: &str, answer: &Answer) {
    let body = String::from_utf8_lossy(&answer.body).to_string();
    assert_eq!(
        answer.status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {} {body}",
        answer.status
    );
    let errortype = answer.header(ERROR_TYPE_HEADER);
    assert_eq!(
        errortype.as_deref(),
        Some(INVALID_PARAMETER),
        "case {case:?}: expected the {ERROR_TYPE_HEADER} header to name {INVALID_PARAMETER:?}, \
         got {errortype:?}: {body}"
    );
    let class = answer.string(FAULT_CLASS);
    assert_eq!(
        class.as_deref(),
        Some(USER_FAULT),
        "case {case:?}: expected the fault class {USER_FAULT:?}, got {class:?}: {body}"
    );
    let message = answer.string("message");
    assert_eq!(
        message.as_deref(),
        Some(NOT_ASSUMABLE),
        "case {case:?}: expected {NOT_ASSUMABLE:?}, got {message:?}"
    );
}

/// Assert that `name` names no function at all: a refused create persisted nothing.
async fn assert_no_function(case: &str, router: &MultiServiceRouter, name: &str) {
    let read = read_configuration(router, name).await;
    assert_eq!(
        read.status,
        404,
        "case {case:?}: a refused create must leave no function behind, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
}

/// Assert that the create was served and the function runs as `role_arn` as supplied.
async fn assert_created_as(case: &str, router: &MultiServiceRouter, name: &str, role_arn: &str) {
    let read = read_configuration(router, name).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected the created function to read back, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    let stored = read.string("Role");
    assert_eq!(
        stored.as_deref(),
        Some(role_arn),
        "case {case:?}: expected the stored role to be {role_arn}, got {stored:?}"
    );
}

/// RULE (above): one create, naming one role, answered by what IAM holds at the moment it is
/// made — refused with the whole modelled envelope and nothing persisted while the document
/// this account's IAM holds for the role withholds this service, and served with the role
/// stored as supplied once that document admits it.
#[tokio::test]
async fn a_create_a_trust_policy_refuses_is_served_once_the_policy_admits_this_service() {
    let (router, _engine) = router_with_iam();

    for (index, row) in rows().iter().enumerate() {
        let name = format!("becomes-assumable-{index}");
        let Some(held_as) = row.held_as else {
            // The complement: nothing is known about another account's role, so the very first
            // create is served.
            let answer = create_function(&router, &create_body(&name, &row.role_arn)).await;
            assert_eq!(
                answer.status,
                201,
                "case {:?}: expected 201 from CreateFunction, got {} {}",
                row.case,
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            assert_created_as(row.case, &router, &name, &row.role_arn).await;
            continue;
        };

        // The client provisions the role, through IAM's own CreateRole, under the name the ARN
        // carries — with a trust policy that names another service, so the stored document
        // withholds the assume this service makes.
        given_role(&router, row.case, held_as, &trust("Allow", OTHER_PRINCIPAL)).await;

        // While that document stands, the create is refused and nothing is created.
        let refused = create_function(&router, &create_body(&name, &row.role_arn)).await;
        assert_not_assumable(row.case, &refused);
        assert_no_function(row.case, &router, &name).await;

        // The client fixes the trust policy, through IAM's own UpdateAssumeRolePolicy.
        given_trust_policy(&router, row.case, held_as, &trust("Allow", LAMBDA_PRINCIPAL)).await;

        // The same create, unchanged, is now served, and the function runs as the ARN the
        // request supplied rather than as the ARN IAM minted.
        let served = create_function(&router, &create_body(&name, &row.role_arn)).await;
        assert_eq!(
            served.status,
            201,
            "case {:?}: expected 201 from CreateFunction once the trust policy admits this \
             service, got {} {}",
            row.case,
            served.status,
            String::from_utf8_lossy(&served.body)
        );
        assert_created_as(row.case, &router, &name, &row.role_arn).await;
    }
}
